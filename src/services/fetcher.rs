use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures::stream::{self, StreamExt};
use reqwest::header::{ACCEPT, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, USER_AGENT};
use reqwest::{Client, Response, StatusCode};
use url::Url;

use crate::db::{Database, FeedSyncMeta, FeedSyncResult};
use crate::models::NewArticle;
use crate::services::html_parser::{clean_html, create_snippet, extract_first_image_url};
use crate::services::image_cache::ImageCache;

const APP_USER_AGENT: &str = "Val's RSS Reader/1.0 (Mozilla/5.0 compatible)";
const MAX_FEED_BYTES: usize = 10 * 1024 * 1024; // 10 MB safety cap for RSS/Atom XML
const MAX_FAVICON_BYTES: usize = 1024 * 1024; // 1 MB safety cap for favicons

pub fn build_http_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(8))
        .connect_timeout(Duration::from_secs(4))
        .pool_idle_timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(16)
        .tcp_keepalive(Duration::from_secs(30))
        .tcp_nodelay(true)
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent(APP_USER_AGENT)
        .build()
        .expect("Failed to construct HTTP client")
}

/// Streams a `reqwest::Response` into a `Vec<u8>` with a strict byte ceiling to prevent OOM.
async fn read_response_capped(mut resp: Response, max_bytes: usize) -> Result<Vec<u8>> {
    if let Some(len) = resp.content_length()
        && len as usize > max_bytes
    {
        anyhow::bail!("Antwort überschreitet Größenlimit ({len} Bytes).");
    }
    let cap = resp
        .content_length()
        .map_or(32 * 1024, |l| (l as usize).min(max_bytes));
    let mut buf = Vec::with_capacity(cap);
    while let Some(chunk) = resp.chunk().await? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            anyhow::bail!("Antwort überschreitet Größenlimit.");
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Returns `true` only if `raw` parses as a valid `http://` or `https://` URL with a host.
pub fn is_safe_http_url(raw: &str) -> bool {
    Url::parse(raw.trim()).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

/// Validates and normalizes a user-entered feed URL, allowing only `http://` and `https://`.
pub fn normalize_http_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("URL darf nicht leer sein.");
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = Url::parse(&candidate).map_err(|_| anyhow::anyhow!("Ungültige URL."))?;
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.has_host() {
        anyhow::bail!("Nur http:// und https:// URLs werden unterstützt.");
    }
    Ok(parsed.into())
}

/// Opens an external link in the system browser only if it is a valid `http://` or `https://` URL.
pub fn open_external_url(url: &str) {
    let trimmed = url.trim();
    if is_safe_http_url(trimmed) {
        let _ = open::that(trimmed);
    }
}

#[derive(Debug, Clone)]
pub enum AddFeedOutcome {
    Added { feed_id: i64, title: String },
    AlreadyExists,
}

/// Validates, fetches, parses, and adds a new RSS/Atom/JSON feed + its initial articles & favicon.
pub async fn fetch_and_add_feed(
    client: &Client,
    db: &Database,
    raw_url: &str,
    folder_id: Option<i64>,
    custom_title: Option<String>,
) -> Result<AddFeedOutcome> {
    let url = normalize_http_url(raw_url)?;

    let response = client
        .get(&url)
        .header(
            ACCEPT,
            "application/rss+xml, application/atom+xml, application/xml, text/xml, */*",
        )
        .send()
        .await
        .with_context(|| format!("Netzwerkfehler beim Laden von {url}"))?;

    if !response.status().is_success() {
        anyhow::bail!("HTTP Fehler: {}", response.status().as_u16());
    }

    let etag = response
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let modified = response
        .headers()
        .get(LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let bytes = read_response_capped(response, MAX_FEED_BYTES).await?;
    let db_for_write = db.clone();
    let url_for_write = url.clone();
    let outcome = tokio::task::spawn_blocking(move || -> Result<Option<(i64, String, String)>> {
        let parsed = feed_rs::parser::parse(&bytes[..])
            .map_err(|_| anyhow::anyhow!("Ungültiges RSS/Atom Format."))?;

        let feed_title = custom_title
            .filter(|t| !t.trim().is_empty())
            .map(|t| t.trim().to_string())
            .or_else(|| parsed.title.as_ref().map(|t| t.content.trim().to_string()))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Unbekannter Feed".to_string());

        let site_url = parsed
            .links
            .first()
            .filter(|l| is_safe_http_url(&l.href))
            .map_or_else(|| url_for_write.clone(), |l| l.href.clone());

        let Some(feed_id) =
            db_for_write.add_feed_if_new(&feed_title, &site_url, &url_for_write, folder_id)?
        else {
            return Ok(None);
        };

        let articles = extract_articles_from_feed(feed_id, &parsed);
        let now_str = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let headers_changed = etag.is_some() || modified.is_some();
        let _ = db_for_write.commit_sync_batch(vec![FeedSyncResult {
            feed_id,
            etag,
            modified,
            headers_changed,
            last_updated: now_str,
            articles,
        }]);

        Ok(Some((feed_id, feed_title, site_url)))
    })
    .await??;

    let Some((feed_id, feed_title, site_url)) = outcome else {
        return Ok(AddFeedOutcome::AlreadyExists);
    };

    // Download favicon best-effort
    let _ = download_single_favicon(client, &db.favicons_dir(), feed_id, &site_url, &url).await;

    Ok(AddFeedOutcome::Added {
        feed_id,
        title: feed_title,
    })
}

pub struct SyncOutcome {
    pub new_articles: usize,
    pub cleaned_articles: usize,
}

/// Concurrently refreshes all subscribed feeds (up to 16 in parallel) using `ETag` /
/// `If-Modified-Since` caching, parsing XML off the SQLite lock, and committing all changes
/// in a single fast transaction.
pub async fn refresh_all_feeds(
    client: Arc<Client>,
    db: Database,
    image_cache: ImageCache,
) -> Result<SyncOutcome> {
    let db_for_read = db.clone();
    let feeds = tokio::task::spawn_blocking(move || db_for_read.get_feeds_for_sync()).await??;
    if feeds.is_empty() {
        return Ok(SyncOutcome {
            new_articles: 0,
            cleaned_articles: 0,
        });
    }

    let results: Vec<FeedSyncResult> = stream::iter(feeds)
        .map(|feed| {
            let client = Arc::clone(&client);
            async move { fetch_single_feed(&client, &feed).await.ok().flatten() }
        })
        .buffer_unordered(16)
        .filter_map(|opt| async move { opt })
        .collect()
        .await;

    // Commit all fetched feeds + headers in one SQLite transaction off the async reactor
    let db_for_write = db.clone();
    let outcome = tokio::task::spawn_blocking(move || -> Result<SyncOutcome> {
        let new_articles = db_for_write.commit_sync_batch(results)?;
        let mut cleaned_articles = 0usize;
        if let Some(days) = db_for_write.settings().cleanup_interval.as_days()
            && let Ok((deleted, expired_urls)) = db_for_write.cleanup_old_articles(days)
        {
            cleaned_articles = deleted;
            if !expired_urls.is_empty() {
                let candidate_hashes = ImageCache::hash_urls(&expired_urls);
                if image_cache.has_any_hash(&candidate_hashes) {
                    let unreferenced = db_for_write.filter_unreferenced_hashes(candidate_hashes);
                    image_cache.remove_hashes(&unreferenced);
                }
            }
        }
        Ok(SyncOutcome {
            new_articles,
            cleaned_articles,
        })
    })
    .await??;

    Ok(outcome)
}

async fn fetch_single_feed(client: &Client, feed: &FeedSyncMeta) -> Result<Option<FeedSyncResult>> {
    if !is_safe_http_url(&feed.feed_url) {
        return Ok(None);
    }

    let mut req = client.get(&feed.feed_url).header(
        ACCEPT,
        "application/rss+xml, application/atom+xml, application/xml, text/xml, */*",
    );

    if let Some(etag) = feed.etag.as_deref().filter(|s| !s.is_empty()) {
        req = req.header(IF_NONE_MATCH, etag);
    }
    if let Some(modified) = feed.modified.as_deref().filter(|s| !s.is_empty()) {
        req = req.header(IF_MODIFIED_SINCE, modified);
    }

    let resp = req.send().await?;

    // 304 Not Modified: skip entirely so unchanged feeds trigger literally 0 bytes of SQLite writes
    if resp.status() == StatusCode::NOT_MODIFIED {
        return Ok(None);
    }

    if !resp.status().is_success() {
        anyhow::bail!("HTTP {}", resp.status().as_u16());
    }

    let now_str = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let new_etag = resp
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let new_modified = resp
        .headers()
        .get(LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let headers_changed = new_etag != feed.etag || new_modified != feed.modified;

    let bytes = read_response_capped(resp, MAX_FEED_BYTES).await?;
    let feed_id = feed.id;
    let articles = tokio::task::spawn_blocking(move || -> Result<Vec<NewArticle>> {
        let parsed = feed_rs::parser::parse(&bytes[..])?;
        Ok(extract_articles_from_feed(feed_id, &parsed))
    })
    .await??;

    Ok(Some(FeedSyncResult {
        feed_id,
        etag: new_etag,
        modified: new_modified,
        headers_changed,
        last_updated: now_str,
        articles,
    }))
}

fn extract_articles_from_feed(feed_id: i64, parsed: &feed_rs::model::Feed) -> Vec<NewArticle> {
    let now_ts = chrono::Utc::now().timestamp();
    let mut out = Vec::with_capacity(parsed.entries.len());

    for entry in &parsed.entries {
        let link = entry
            .links
            .first()
            .filter(|l| is_safe_http_url(&l.href))
            .map_or_default(|l| l.href.clone());

        let guid = if !entry.id.trim().is_empty() {
            entry.id.clone()
        } else if !link.is_empty() {
            link.clone()
        } else {
            continue;
        };

        let title = entry
            .title
            .as_ref()
            .map(|t| clean_html(&t.content))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Ohne Titel".to_string());

        let content = entry
            .content
            .as_ref()
            .and_then(|c| c.body.clone())
            .filter(|b| !b.trim().is_empty())
            .or_else(|| entry.summary.as_ref().map(|s| s.content.clone()))
            .or_else(|| {
                entry
                    .media
                    .first()
                    .and_then(|m| m.description.as_ref().map(|d| d.content.clone()))
            })
            .unwrap_or_default();

        let snippet = create_snippet(&clean_html(&content), 160);

        let author = entry
            .authors
            .first()
            .map_or_default(|a| a.name.clone());

        let pub_date = entry
            .published
            .or(entry.updated)
            .map_or(now_ts, |dt| dt.timestamp());

        // Extract thumbnail image URL: media:thumbnail -> media:content -> image enclosure -> HTML <img>
        let mut image_url: Option<String> = None;
        for media in &entry.media {
            if let Some(thumb) = media
                .thumbnails
                .first()
                .filter(|t| is_safe_http_url(&t.image.uri))
            {
                image_url = Some(thumb.image.uri.clone());
                break;
            }
            for mc in &media.content {
                if let Some(url) = &mc.url {
                    let url_str = url.as_str();
                    let is_img = is_safe_http_url(url_str)
                        && (mc
                            .content_type
                            .as_ref()
                            .is_some_and(|ct| ct.ty().as_str() == "image")
                            || url_looks_like_image(url_str));
                    if is_img {
                        image_url = Some(url.to_string());
                        break;
                    }
                }
            }
            if image_url.is_some() {
                break;
            }
        }
        if image_url.is_none() {
            for link_item in &entry.links {
                let is_enclosure_img = is_safe_http_url(&link_item.href)
                    && (link_item
                        .media_type
                        .as_deref()
                        .is_some_and(|m| m.starts_with("image/"))
                        || url_looks_like_image(&link_item.href));
                if is_enclosure_img {
                    image_url = Some(link_item.href.clone());
                    break;
                }
            }
        }
        if image_url.is_none() && !content.is_empty() {
            image_url = extract_first_image_url(&content);
        }

        out.push(NewArticle {
            feed_id,
            guid,
            title,
            link,
            snippet,
            content,
            author,
            pub_date,
            image_url,
        });
    }

    out
}

fn url_looks_like_image(u: &str) -> bool {
    let path = u.split(['?', '#']).next().unwrap_or(u);
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("jpg")
                || ext.eq_ignore_ascii_case("jpeg")
                || ext.eq_ignore_ascii_case("png")
                || ext.eq_ignore_ascii_case("gif")
                || ext.eq_ignore_ascii_case("webp")
        })
}

/// Downloads a feed's 32x32 favicon PNG to `favicons_dir/{feed_id}.png` using fast header validation.
pub async fn download_single_favicon(
    client: &Client,
    favicons_dir: &Path,
    feed_id: i64,
    site_url: &str,
    feed_url: &str,
) -> Result<bool> {
    let domain = Url::parse(site_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .or_else(|| {
            Url::parse(feed_url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
        });

    let Some(domain) = domain else {
        return Ok(false);
    };

    let favicon_url = format!("https://www.google.com/s2/favicons?domain={domain}&sz=32");
    let resp = client
        .get(&favicon_url)
        .header(USER_AGENT, "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .timeout(Duration::from_secs(6))
        .send()
        .await?;

    if !resp.status().is_success() {
        return Ok(false);
    }

    let bytes = read_response_capped(resp, MAX_FAVICON_BYTES).await?;
    if bytes.is_empty() {
        return Ok(false);
    }

    let dir = favicons_dir.to_path_buf();
    let saved = tokio::task::spawn_blocking(move || -> bool {
        if image::guess_format(&bytes).is_err() {
            return false;
        }
        let _ = fs::create_dir_all(&dir);
        let target = dir.join(format!("{feed_id}.png"));
        let tmp = dir.join(format!("{feed_id}.png.tmp"));
        if fs::write(&tmp, &bytes).is_ok() {
            if fs::rename(&tmp, &target).is_err() {
                let _ = fs::remove_file(&tmp);
                return fs::write(&target, &bytes).is_ok();
            }
            return true;
        }
        false
    })
    .await
    .unwrap_or(false);

    Ok(saved)
}

/// Downloads missing favicons for all feeds concurrently (max 8 workers).
pub async fn download_missing_favicons(client: Arc<Client>, db: Database) -> usize {
    let favicons_dir = db.favicons_dir();
    let missing = tokio::task::spawn_blocking(move || db.get_feeds_missing_favicons())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();

    if missing.is_empty() {
        return 0;
    }

    let downloaded: Vec<bool> = stream::iter(missing)
        .map(|(id, site_url, feed_url)| {
            let client = Arc::clone(&client);
            let dir = favicons_dir.clone();
            async move {
                download_single_favicon(&client, &dir, id, &site_url, &feed_url)
                    .await
                    .unwrap_or(false)
            }
        })
        .buffer_unordered(8)
        .collect()
        .await;

    downloaded.into_iter().filter(|&ok| ok).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_validation_and_image_detection() {
        assert_eq!(
            normalize_http_url("example.com/rss.xml").unwrap(),
            "https://example.com/rss.xml"
        );
        assert!(normalize_http_url("https://news.ycombinator.com/rss").is_ok());
        assert!(normalize_http_url("http://example.com/feed").is_ok());
        assert!(normalize_http_url("file:///C:/Windows/win.ini").is_err());
        assert!(normalize_http_url("javascript:alert(1)").is_err());
        assert!(normalize_http_url("   ").is_err());

        assert!(is_safe_http_url("https://example.com/a.jpg"));
        assert!(!is_safe_http_url("file:///etc/passwd"));
        assert!(!is_safe_http_url("data:image/png;base64,abc"));

        assert!(url_looks_like_image("https://cdn.example.com/photo.WEBP?w=600"));
        assert!(url_looks_like_image("https://cdn.example.com/pic.JPG#hero"));
        assert!(!url_looks_like_image("https://cdn.example.com/article.html"));
    }
}
