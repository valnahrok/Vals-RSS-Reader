use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result};
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

use crate::db::{Database, OpmlExportFeed};
use crate::services::fetcher::is_safe_http_url;

/// Flattened feed record extracted from an OPML 2.0 subscription file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpmlFeed {
    pub title: String,
    pub site_url: String,
    pub feed_url: String,
    pub folder_name: Option<String>,
}

/// Writes a single self-closing `<outline type="rss" .../>` entry into an OPML document.
fn write_feed_outline(writer: &mut Writer<Cursor<Vec<u8>>>, feed: &OpmlExportFeed) -> Result<()> {
    let mut feed_el = BytesStart::new("outline");
    feed_el.push_attribute(("type", "rss"));
    feed_el.push_attribute(("text", feed.title.as_str()));
    feed_el.push_attribute(("title", feed.title.as_str()));
    feed_el.push_attribute(("xmlUrl", feed.feed_url.as_str()));
    feed_el.push_attribute(("htmlUrl", feed.site_url.as_str()));
    writer.write_event(Event::Empty(feed_el))?;
    Ok(())
}

/// Exports all folders and feeds to an indented OPML 2.0 XML document.
pub fn export_to_opml(db: &Database, filepath: &Path) -> Result<()> {
    let export = db.get_opml_export_data()?;
    let folders = export.folders;
    let feeds = export.feeds;

    // Partition feeds once by folder_id so writing stays O(F + N)
    let mut by_folder: HashMap<i64, Vec<OpmlExportFeed>> = HashMap::with_capacity(folders.len());
    let mut ungrouped = Vec::new();
    for feed in feeds {
        if let Some(fid) = feed.folder_id {
            by_folder.entry(fid).or_default().push(feed);
        } else {
            ungrouped.push(feed);
        }
    }

    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);
    writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("utf-8"), None)))?;

    let mut opml = BytesStart::new("opml");
    opml.push_attribute(("version", "2.0"));
    writer.write_event(Event::Start(opml))?;

    // <head><title>Val's RSS Reader Subscriptions</title></head>
    writer.write_event(Event::Start(BytesStart::new("head")))?;
    writer.write_event(Event::Start(BytesStart::new("title")))?;
    writer.write_event(Event::Text(BytesText::new("Val's RSS Reader Subscriptions")))?;
    writer.write_event(Event::End(BytesEnd::new("title")))?;
    writer.write_event(Event::End(BytesEnd::new("head")))?;

    writer.write_event(Event::Start(BytesStart::new("body")))?;

    // 1. Folders and their nested feeds
    for (folder_id, folder_name) in &folders {
        let mut folder_el = BytesStart::new("outline");
        folder_el.push_attribute(("text", folder_name.as_str()));
        folder_el.push_attribute(("title", folder_name.as_str()));
        writer.write_event(Event::Start(folder_el))?;

        if let Some(list) = by_folder.get(folder_id) {
            for feed in list {
                write_feed_outline(&mut writer, feed)?;
            }
        }

        writer.write_event(Event::End(BytesEnd::new("outline")))?;
    }

    // 2. Ungrouped top-level feeds
    for feed in &ungrouped {
        write_feed_outline(&mut writer, feed)?;
    }

    writer.write_event(Event::End(BytesEnd::new("body")))?;
    writer.write_event(Event::End(BytesEnd::new("opml")))?;

    let bytes = writer.into_inner().into_inner();
    fs::write(filepath, bytes)
        .with_context(|| format!("Failed to write OPML file to {}", filepath.display()))?;
    Ok(())
}

/// Reads and parses an OPML subscription file into a flat list of safe HTTP(S) feeds.
pub fn import_from_opml(filepath: &Path) -> Result<Vec<OpmlFeed>> {
    let raw = fs::read_to_string(filepath)
        .with_context(|| format!("Failed to read OPML file {}", filepath.display()))?;
    parse_opml_str(&raw)
}

/// Streaming OPML parser using zero-allocation ASCII tag/attribute matching and a folder stack
/// so nested folder outlines resolve cleanly to each feed's immediate parent folder.
pub fn parse_opml_str(xml: &str) -> Result<Vec<OpmlFeed>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut items = Vec::new();
    let mut folder_stack: Vec<Option<String>> = Vec::new();
    let mut in_body = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = e.name();
                let name = tag.as_ref();
                if name.eq_ignore_ascii_case(b"body") {
                    in_body = true;
                } else if in_body && name.eq_ignore_ascii_case(b"outline") {
                    let (xml_url, html_url, title) = extract_outline_attrs(&e);
                    if xml_url.is_empty() {
                        folder_stack.push(if title.is_empty() { None } else { Some(title) });
                    } else {
                        push_opml_feed(&mut items, &folder_stack, xml_url, html_url, title);
                        folder_stack.push(None);
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                if in_body && e.name().as_ref().eq_ignore_ascii_case(b"outline") {
                    let (xml_url, html_url, title) = extract_outline_attrs(&e);
                    if !xml_url.is_empty() {
                        push_opml_feed(&mut items, &folder_stack, xml_url, html_url, title);
                    }
                }
            }
            Ok(Event::End(e)) => {
                let tag = e.name();
                let name = tag.as_ref();
                if name.eq_ignore_ascii_case(b"body") {
                    in_body = false;
                } else if in_body && name.eq_ignore_ascii_case(b"outline") {
                    folder_stack.pop();
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => anyhow::bail!("Ungültiges XML/OPML Format: {e}"),
            _ => {}
        }
    }

    Ok(items)
}

fn push_opml_feed(
    items: &mut Vec<OpmlFeed>,
    folder_stack: &[Option<String>],
    xml_url: String,
    html_url: String,
    title: String,
) {
    // Reject non-HTTP(S) schemes (e.g. file://, javascript:) before touching the database
    if !is_safe_http_url(&xml_url) {
        return;
    }
    let current_folder = folder_stack.iter().rev().find_map(Option::clone);
    let safe_site_url = if is_safe_http_url(&html_url) {
        html_url
    } else {
        String::new()
    };
    items.push(OpmlFeed {
        title: if title.is_empty() {
            "Unbekannter Feed".to_string()
        } else {
            title
        },
        site_url: safe_site_url,
        feed_url: xml_url,
        folder_name: current_folder,
    });
}

fn extract_outline_attrs(e: &BytesStart<'_>) -> (String, String, String) {
    let mut xml_url = String::new();
    let mut html_url = String::new();
    let mut title = String::new();
    let mut text = String::new();

    for attr in e.attributes().flatten() {
        let key = attr.key.as_ref();
        let val = attr
            .unescape_value()
            .map_or_default(|v| v.trim().to_string());
        if val.is_empty() {
            continue;
        }
        if (key.eq_ignore_ascii_case(b"xmlurl") || key.eq_ignore_ascii_case(b"url"))
            && xml_url.is_empty()
        {
            xml_url = val;
        } else if key.eq_ignore_ascii_case(b"htmlurl") && html_url.is_empty() {
            html_url = val;
        } else if key.eq_ignore_ascii_case(b"title") && title.is_empty() {
            title = val;
        } else if key.eq_ignore_ascii_case(b"text") && text.is_empty() {
            text = val;
        }
    }

    let final_title = if title.is_empty() { text } else { title };
    (xml_url, html_url, final_title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_opml_parse_and_scheme_filtering() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <opml version="2.0">
          <head><title>Test</title></head>
          <body>
            <outline text="Tech" title="Tech">
              <outline type="rss" text="Rust" title="Rust" xmlUrl="https://blog.rust-lang.org/feed.xml" htmlUrl="https://blog.rust-lang.org"/>
              <outline type="rss" text="Bad" xmlUrl="file:///etc/passwd"/>
            </outline>
            <outline type="rss" text="News" xmlUrl="https://example.com/rss" htmlUrl="javascript:alert(1)"/>
          </body>
        </opml>"#;

        let feeds = parse_opml_str(xml).unwrap();
        assert_eq!(feeds.len(), 2);
        assert_eq!(feeds[0].title, "Rust");
        assert_eq!(feeds[0].folder_name.as_deref(), Some("Tech"));
        assert_eq!(feeds[1].title, "News");
        assert_eq!(feeds[1].site_url, "");
        assert_eq!(feeds[1].folder_name, None);
    }
}
