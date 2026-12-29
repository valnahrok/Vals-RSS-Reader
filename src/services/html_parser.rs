use std::collections::HashSet;
use std::sync::OnceLock;

use chrono::{DateTime, Datelike, Local, TimeZone, Utc, Weekday};
use chrono_tz::Europe::Berlin;
use regex::Regex;
use ego_tree::NodeRef;
use scraper::{Html, Node};

use crate::models::Language;

/// Structured inline text fragment inside a rich article paragraph or list item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineSpan {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    Link { text: String, href: String },
}

/// Structured content block parsed from HTML for crisp native GPUI rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArticleBlock {
    Heading { level: u8, text: String },
    Paragraph(Vec<InlineSpan>),
    Blockquote(String),
    CodeBlock(String),
    List { ordered: bool, items: Vec<Vec<InlineSpan>> },
    Image { url: String, alt: String },
    Table { headers: Vec<String>, rows: Vec<Vec<String>> },
    HorizontalRule,
}

fn whitespace_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").expect("valid regex"))
}

fn img_tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)<img\b[^>]*>"#).expect("valid regex"))
}

fn img_attr_src_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)(?:^|\s)(?:data-)?src\s*=\s*["']\s*(https?://[^"']+)\s*["']"#)
            .expect("valid regex")
    })
}

fn youtube_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?:youtu\.be/|youtube\.com/(?:watch\?.*v=|embed/|v/|shorts/))([A-Za-z0-9_-]{11})"#)
            .expect("valid regex")
    })
}

/// Strips all HTML tags, script/style blocks, and normalizes whitespace into clean plain text.
pub fn clean_html(raw_html: &str) -> String {
    if raw_html.trim().is_empty() {
        return String::new();
    }
    let doc = Html::parse_fragment(raw_html);
    let mut out = String::with_capacity(raw_html.len().min(4096));
    collect_plain_text(*doc.root_element(), &mut out);
    whitespace_regex().replace_all(out.trim(), " ").into_owned()
}

fn collect_plain_text(node: NodeRef<'_, Node>, out: &mut String) {
    match node.value() {
        Node::Text(t) => {
            out.push_str(&t.text);
        }
        Node::Element(el) => {
            let tag = el.name();
            if matches!(tag, "script" | "style" | "noscript" | "template") {
                return;
            }
            let is_block = matches!(
                tag,
                "p" | "div" | "br" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr" | "blockquote" | "pre"
            );
            if is_block && !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            for child in node.children() {
                collect_plain_text(child, out);
            }
            if is_block && !out.ends_with(' ') {
                out.push(' ');
            }
        }
        _ => {
            for child in node.children() {
                collect_plain_text(child, out);
            }
        }
    }
}

/// Creates a clean word-boundary truncated snippet from plain text.
pub fn create_snippet(plain_text: &str, max_chars: usize) -> String {
    let trimmed = plain_text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let truncated: String = trimmed.chars().take(max_chars).collect();
    if let Some((before_space, _)) = truncated.rsplit_once(' ')
        && !before_space.is_empty()
    {
        return format!("{before_space}...");
    }
    format!("{truncated}...")
}

/// Fast ASCII check to skip regex scanning on HTML fragments that contain no `<img>` tags.
#[inline]
fn contains_img_tag(html: &str) -> bool {
    html.as_bytes()
        .windows(4)
        .any(|w| w[0] == b'<' && w[1].eq_ignore_ascii_case(&b'i') && w[2].eq_ignore_ascii_case(&b'm') && w[3].eq_ignore_ascii_case(&b'g'))
}

/// Extracts the first HTTP/HTTPS `<img src/data-src="...">` URL from HTML content.
pub fn extract_first_image_url(html: &str) -> Option<String> {
    if !contains_img_tag(html) {
        return None;
    }
    for tag in img_tag_regex().find_iter(html) {
        if let Some(cap) = img_attr_src_regex().captures(tag.as_str())
            && let Some(m) = cap.get(1)
        {
            let url = m.as_str().trim().replace("&amp;", "&");
            if !url.is_empty() {
                return Some(url);
            }
        }
    }
    None
}

/// Fast regex extraction of all HTTP/HTTPS `<img src/data-src="...">` URLs for background
/// prefetching and cache cleanup.
pub fn extract_all_image_urls(html: &str) -> Vec<String> {
    if !contains_img_tag(html) {
        return Vec::new();
    }
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for tag in img_tag_regex().find_iter(html) {
        for cap in img_attr_src_regex().captures_iter(tag.as_str()) {
            if let Some(m) = cap.get(1) {
                let url = m.as_str().trim().replace("&amp;", "&");
                if !url.is_empty() && seen.insert(url.clone()) {
                    urls.push(url);
                }
            }
        }
    }
    urls
}

/// Visits every remote image URL associated with an article (thumbnail, inline `<img>` tags,
/// and YouTube fallback thumbnail) with minimal heap allocations — ideal for hashing & cache sweeps.
pub fn visit_article_image_urls<F: FnMut(&str)>(
    image_url: Option<&str>,
    content: &str,
    link: &str,
    mut visit: F,
) {
    if let Some(u) = image_url.map(str::trim).filter(|s| !s.is_empty()) {
        visit(u);
    }
    if contains_img_tag(content) {
        for tag in img_tag_regex().find_iter(content) {
            for cap in img_attr_src_regex().captures_iter(tag.as_str()) {
                if let Some(m) = cap.get(1) {
                    let raw = m.as_str().trim();
                    if raw.is_empty() {
                        continue;
                    }
                    if raw.contains("&amp;") {
                        let decoded = raw.replace("&amp;", "&");
                        visit(&decoded);
                    } else {
                        visit(raw);
                    }
                }
            }
        }
    }
    if is_youtube_url(link)
        && let Some(id) = extract_youtube_video_id(link)
    {
        let yt_url = format!("https://img.youtube.com/vi/{id}/hqdefault.jpg");
        visit(&yt_url);
    }
}

/// Collects every remote image URL associated with an article (thumbnail, inline `<img>` tags,
/// and YouTube fallback thumbnail) so prefetching and cache deletion stay in sync.
pub fn collect_article_image_urls(
    image_url: Option<&str>,
    content: &str,
    link: &str,
    out: &mut Vec<String>,
) {
    visit_article_image_urls(image_url, content, link, |url| out.push(url.to_string()));
}

/// Returns true if the URL belongs to YouTube.
pub fn is_youtube_url(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.contains("youtube.com") || lower.contains("youtu.be")
}

/// Extracts the 11-character YouTube video ID if present.
pub fn extract_youtube_video_id(url: &str) -> Option<String> {
    youtube_regex()
        .captures(url)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// Formats the current abbreviated weekday, date, and time for the custom titlebar.
pub fn format_titlebar_clock(lang: Language) -> String {
    match lang {
        Language::De => {
            let now = Utc::now().with_timezone(&Berlin);
            let day = match now.weekday() {
                Weekday::Mon => "Mo",
                Weekday::Tue => "Di",
                Weekday::Wed => "Mi",
                Weekday::Thu => "Do",
                Weekday::Fri => "Fr",
                Weekday::Sat => "Sa",
                Weekday::Sun => "So",
            };
            format!(
                "{day}, {} - {} Uhr",
                now.format("%d.%m.%Y"),
                now.format("%H:%M")
            )
        }
        Language::En => {
            let now = Local::now();
            let day = match now.weekday() {
                Weekday::Mon => "Mon",
                Weekday::Tue => "Tue",
                Weekday::Wed => "Wed",
                Weekday::Thu => "Thu",
                Weekday::Fri => "Fri",
                Weekday::Sat => "Sat",
                Weekday::Sun => "Sun",
            };
            format!(
                "{day}, {} - {}",
                now.format("%m/%d/%Y"),
                now.format("%I:%M %p")
            )
        }
    }
}

/// Formats a Unix timestamp as a relative age for the article list:
/// - `< 1 min`: "gerade eben" / "Just now"
/// - `< 60 min`: "vor X Min." / "X min ago"
/// - `< 24 h`: "vor X Std." / "X hr ago"
/// - `< 7 days`: "vor 1 Tag" / "vor X Tagen" | "1 day ago" / "X days ago"
/// - `>= 7 days`: date only (`DD.MM.YYYY` in De, `MM/DD/YYYY` in En)
pub fn format_relative_pub_date(timestamp: i64, now_ts: i64, lang: Language) -> String {
    if timestamp <= 0 {
        return String::new();
    }
    let diff = now_ts.saturating_sub(timestamp);
    if diff < 60 {
        return match lang {
            Language::De => "gerade eben".to_string(),
            Language::En => "Just now".to_string(),
        };
    }
    if diff < 3_600 {
        let mins = diff / 60;
        return match lang {
            Language::De => format!("vor {mins} Min."),
            Language::En => format!("{mins} min ago"),
        };
    }
    if diff < 86_400 {
        let hours = diff / 3_600;
        return match lang {
            Language::De => format!("vor {hours} Std."),
            Language::En => format!("{hours} hr ago"),
        };
    }
    if diff < 7 * 86_400 {
        let days = diff / 86_400;
        return match lang {
            Language::De => {
                if days == 1 {
                    "vor 1 Tag".to_string()
                } else {
                    format!("vor {days} Tagen")
                }
            }
            Language::En => {
                if days == 1 {
                    "1 day ago".to_string()
                } else {
                    format!("{days} days ago")
                }
            }
        };
    }

    let Some(dt_utc): Option<DateTime<Utc>> = Utc.timestamp_opt(timestamp, 0).single() else {
        return String::new();
    };
    match lang {
        Language::De => dt_utc.with_timezone(&Berlin).format("%d.%m.%Y").to_string(),
        Language::En => dt_utc.with_timezone(&Local).format("%m/%d/%Y").to_string(),
    }
}

/// Formats a Unix timestamp into localized absolute date/time matching the original app:
/// - German (`de`): Europe/Berlin (CET/CEST), `DD.MM.YYYY, HH:MM`
/// - English (`en`): System local timezone, `MM/DD/YYYY, hh:mm AM/PM`
pub fn format_pub_date(timestamp: i64, lang: Language) -> String {
    if timestamp <= 0 {
        return String::new();
    }
    let Some(dt_utc): Option<DateTime<Utc>> = Utc.timestamp_opt(timestamp, 0).single() else {
        return String::new();
    };
    match lang {
        Language::De => dt_utc
            .with_timezone(&Berlin)
            .format("%d.%m.%Y, %H:%M")
            .to_string(),
        Language::En => dt_utc
            .with_timezone(&Local)
            .format("%m/%d/%Y, %I:%M %p")
            .to_string(),
    }
}

/// Parses raw article HTML into structured `ArticleBlock`s for crisp GPUI rendering.
pub fn parse_article_html(raw_html: &str) -> Vec<ArticleBlock> {
    if raw_html.trim().is_empty() {
        return Vec::new();
    }

    let doc = Html::parse_fragment(raw_html);
    let mut blocks = Vec::new();
    let mut inline_buf: Vec<InlineSpan> = Vec::new();

    for child in doc.root_element().children() {
        walk_block_node(child, &mut blocks, &mut inline_buf);
    }
    flush_inline_buf(&mut blocks, &mut inline_buf);

    // Fallback: if HTML yielded no blocks (e.g. plain text), emit as paragraphs
    if blocks.is_empty() {
        let plain = clean_html(raw_html);
        if !plain.is_empty() {
            blocks.push(ArticleBlock::Paragraph(vec![InlineSpan::Text(plain)]));
        }
    }

    blocks
}

fn flush_inline_buf(blocks: &mut Vec<ArticleBlock>, buf: &mut Vec<InlineSpan>) {
    if buf.is_empty() {
        return;
    }
    let normalized = normalize_spans(std::mem::take(buf));
    if !normalized.is_empty() {
        blocks.push(ArticleBlock::Paragraph(normalized));
    }
}

fn normalize_spans(spans: Vec<InlineSpan>) -> Vec<InlineSpan> {
    let mut result: Vec<InlineSpan> = Vec::new();
    for span in spans {
        match span {
            InlineSpan::Text(t) => {
                let cleaned = whitespace_regex().replace_all(&t, " ").into_owned();
                if cleaned.trim().is_empty() && result.is_empty() {
                    continue;
                }
                if let Some(InlineSpan::Text(prev)) = result.last_mut() {
                    if prev.ends_with(' ') && cleaned.starts_with(' ') {
                        prev.push_str(cleaned.trim_start());
                    } else {
                        prev.push_str(&cleaned);
                    }
                } else {
                    result.push(InlineSpan::Text(cleaned));
                }
            }
            InlineSpan::Bold(t) => {
                let cleaned = whitespace_regex().replace_all(&t, " ").into_owned();
                if !cleaned.trim().is_empty() {
                    result.push(InlineSpan::Bold(cleaned));
                }
            }
            InlineSpan::Italic(t) => {
                let cleaned = whitespace_regex().replace_all(&t, " ").into_owned();
                if !cleaned.trim().is_empty() {
                    result.push(InlineSpan::Italic(cleaned));
                }
            }
            InlineSpan::Code(t) => {
                let trimmed = t.trim().to_string();
                if !trimmed.is_empty() {
                    result.push(InlineSpan::Code(trimmed));
                }
            }
            InlineSpan::Link { text, href } => {
                let cleaned = whitespace_regex().replace_all(&text, " ").trim().to_string();
                if !cleaned.is_empty() && !href.trim().is_empty() {
                    result.push(InlineSpan::Link {
                        text: cleaned,
                        href: href.trim().to_string(),
                    });
                }
            }
        }
    }

    // Trim leading/trailing whitespace on outer text spans
    if let Some(InlineSpan::Text(first)) = result.first_mut() {
        *first = first.trim_start().to_string();
    }
    if let Some(InlineSpan::Text(last)) = result.last_mut() {
        *last = last.trim_end().to_string();
    }
    result.retain(|s| !matches!(s, InlineSpan::Text(t) if t.is_empty()));
    result
}

fn walk_block_node(
    node: NodeRef<'_, Node>,
    blocks: &mut Vec<ArticleBlock>,
    inline_buf: &mut Vec<InlineSpan>,
) {
    match node.value() {
        Node::Text(t) => {
            if !t.text.trim().is_empty() || !inline_buf.is_empty() {
                inline_buf.push(InlineSpan::Text(t.text.to_string()));
            }
        }
        Node::Element(el) => {
            let tag = el.name();
            match tag {
                "script" | "style" | "noscript" | "iframe" | "svg" | "form" | "button" => {}
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush_inline_buf(blocks, inline_buf);
                    let mut text = String::new();
                    collect_plain_text(node, &mut text);
                    let cleaned = whitespace_regex().replace_all(text.trim(), " ").into_owned();
                    if !cleaned.is_empty() {
                        let level = tag[1..].parse::<u8>().unwrap_or(2).clamp(1, 4);
                        blocks.push(ArticleBlock::Heading {
                            level,
                            text: cleaned,
                        });
                    }
                }
                "p" => {
                    flush_inline_buf(blocks, inline_buf);
                    let mut spans = Vec::new();
                    collect_inline_or_images(node, blocks, &mut spans);
                    flush_inline_buf(blocks, &mut spans);
                }
                "div" | "section" | "article" | "main" | "header" | "footer" | "figure"
                | "figcaption" => {
                    flush_inline_buf(blocks, inline_buf);
                    let mut local_buf = Vec::new();
                    for child in node.children() {
                        walk_block_node(child, blocks, &mut local_buf);
                    }
                    flush_inline_buf(blocks, &mut local_buf);
                }
                "blockquote" => {
                    flush_inline_buf(blocks, inline_buf);
                    let mut text = String::new();
                    collect_plain_text(node, &mut text);
                    let cleaned = whitespace_regex().replace_all(text.trim(), " ").into_owned();
                    if !cleaned.is_empty() {
                        blocks.push(ArticleBlock::Blockquote(cleaned));
                    }
                }
                "pre" => {
                    flush_inline_buf(blocks, inline_buf);
                    let mut code = String::new();
                    collect_raw_text(node, &mut code);
                    let trimmed = code.trim_matches('\n').to_string();
                    if !trimmed.trim().is_empty() {
                        blocks.push(ArticleBlock::CodeBlock(trimmed));
                    }
                }
                "ul" | "ol" => {
                    flush_inline_buf(blocks, inline_buf);
                    let ordered = tag == "ol";
                    let mut items = Vec::new();
                    for child in node.children() {
                        if let Node::Element(cel) = child.value()
                            && cel.name() == "li"
                        {
                            let mut item_spans = Vec::new();
                            collect_inline_spans(child, &mut item_spans);
                            let norm = normalize_spans(item_spans);
                            if !norm.is_empty() {
                                items.push(norm);
                            }
                        }
                    }
                    if !items.is_empty() {
                        blocks.push(ArticleBlock::List { ordered, items });
                    }
                }
                "img" => {
                    flush_inline_buf(blocks, inline_buf);
                    if let Some(src) = el.attr("src").or_else(|| el.attr("data-src")) {
                        let src = src.trim();
                        if src.starts_with("http://") || src.starts_with("https://") {
                            let alt = el.attr("alt").unwrap_or("").trim().to_string();
                            blocks.push(ArticleBlock::Image {
                                url: src.to_string(),
                                alt,
                            });
                        }
                    }
                }
                "table" => {
                    flush_inline_buf(blocks, inline_buf);
                    let mut headers = Vec::new();
                    let mut rows = Vec::new();
                    collect_table(node, &mut headers, &mut rows);
                    if !headers.is_empty() || !rows.is_empty() {
                        blocks.push(ArticleBlock::Table { headers, rows });
                    }
                }
                "hr" => {
                    flush_inline_buf(blocks, inline_buf);
                    blocks.push(ArticleBlock::HorizontalRule);
                }
                "br" => {
                    flush_inline_buf(blocks, inline_buf);
                }
                _ => {
                    collect_inline_or_images(node, blocks, inline_buf);
                }
            }
        }
        _ => {
            for child in node.children() {
                walk_block_node(child, blocks, inline_buf);
            }
        }
    }
}

fn collect_inline_or_images(
    node: NodeRef<'_, Node>,
    blocks: &mut Vec<ArticleBlock>,
    spans: &mut Vec<InlineSpan>,
) {
    match node.value() {
        Node::Text(t) => {
            spans.push(InlineSpan::Text(t.text.to_string()));
        }
        Node::Element(el) => match el.name() {
            "script" | "style" | "noscript" => {}
            "img" => {
                if let Some(src) = el.attr("src").or_else(|| el.attr("data-src")) {
                    let src = src.trim();
                    if src.starts_with("http://") || src.starts_with("https://") {
                        flush_inline_buf(blocks, spans);
                        let alt = el.attr("alt").unwrap_or("").trim().to_string();
                        blocks.push(ArticleBlock::Image {
                            url: src.to_string(),
                            alt,
                        });
                    }
                }
            }
            "br" => {
                flush_inline_buf(blocks, spans);
            }
            "a" => {
                // Check if the anchor wraps an image
                let mut found_img = false;
                for child in node.children() {
                    if let Node::Element(cel) = child.value()
                        && cel.name() == "img"
                    {
                        collect_inline_or_images(child, blocks, spans);
                        found_img = true;
                    }
                }
                let mut text = String::new();
                collect_plain_text(node, &mut text);
                let cleaned = whitespace_regex().replace_all(text.trim(), " ").into_owned();
                if let Some(href) = el.attr("href") {
                    if !cleaned.is_empty()
                        && (href.starts_with("http://") || href.starts_with("https://"))
                    {
                        spans.push(InlineSpan::Link {
                            text: cleaned,
                            href: href.to_string(),
                        });
                    } else if !cleaned.is_empty() && !found_img {
                        spans.push(InlineSpan::Text(cleaned));
                    }
                } else if !cleaned.is_empty() && !found_img {
                    spans.push(InlineSpan::Text(cleaned));
                }
            }
            "strong" | "b" => {
                let mut text = String::new();
                collect_plain_text(node, &mut text);
                if !text.trim().is_empty() {
                    spans.push(InlineSpan::Bold(text));
                }
            }
            "em" | "i" => {
                let mut text = String::new();
                collect_plain_text(node, &mut text);
                if !text.trim().is_empty() {
                    spans.push(InlineSpan::Italic(text));
                }
            }
            "code" => {
                let mut text = String::new();
                collect_raw_text(node, &mut text);
                if !text.trim().is_empty() {
                    spans.push(InlineSpan::Code(text));
                }
            }
            _ => {
                for child in node.children() {
                    collect_inline_or_images(child, blocks, spans);
                }
            }
        },
        _ => {}
    }
}

fn collect_inline_spans(node: NodeRef<'_, Node>, spans: &mut Vec<InlineSpan>) {
    match node.value() {
        Node::Text(t) => spans.push(InlineSpan::Text(t.text.to_string())),
        Node::Element(el) => match el.name() {
            "script" | "style" | "noscript" | "img" => {}
            "a" => {
                let mut text = String::new();
                collect_plain_text(node, &mut text);
                let cleaned = whitespace_regex().replace_all(text.trim(), " ").into_owned();
                if let Some(href) = el.attr("href")
                    && !cleaned.is_empty()
                    && (href.starts_with("http://") || href.starts_with("https://"))
                {
                    spans.push(InlineSpan::Link {
                        text: cleaned,
                        href: href.to_string(),
                    });
                    return;
                }
                if !cleaned.is_empty() {
                    spans.push(InlineSpan::Text(cleaned));
                }
            }
            "strong" | "b" => {
                let mut text = String::new();
                collect_plain_text(node, &mut text);
                if !text.trim().is_empty() {
                    spans.push(InlineSpan::Bold(text));
                }
            }
            "em" | "i" => {
                let mut text = String::new();
                collect_plain_text(node, &mut text);
                if !text.trim().is_empty() {
                    spans.push(InlineSpan::Italic(text));
                }
            }
            "code" => {
                let mut text = String::new();
                collect_raw_text(node, &mut text);
                if !text.trim().is_empty() {
                    spans.push(InlineSpan::Code(text));
                }
            }
            _ => {
                for child in node.children() {
                    collect_inline_spans(child, spans);
                }
            }
        },
        _ => {}
    }
}

fn collect_raw_text(node: NodeRef<'_, Node>, out: &mut String) {
    match node.value() {
        Node::Text(t) => out.push_str(&t.text),
        Node::Element(el) if el.name() == "br" => out.push('\n'),
        _ => {
            for child in node.children() {
                collect_raw_text(child, out);
            }
        }
    }
}

fn collect_table(
    node: NodeRef<'_, Node>,
    headers: &mut Vec<String>,
    rows: &mut Vec<Vec<String>>,
) {
    for child in node.children() {
        if let Node::Element(el) = child.value() {
            match el.name() {
                "thead" | "tbody" | "tfoot" => collect_table(child, headers, rows),
                "tr" => {
                    let mut row_cells = Vec::new();
                    let mut is_header_row = false;
                    for cell in child.children() {
                        if let Node::Element(cel) = cell.value()
                            && (cel.name() == "th" || cel.name() == "td")
                        {
                            if cel.name() == "th" {
                                is_header_row = true;
                            }
                            let mut text = String::new();
                            collect_plain_text(cell, &mut text);
                            row_cells.push(
                                whitespace_regex()
                                    .replace_all(text.trim(), " ")
                                    .into_owned(),
                            );
                        }
                    }
                    if !row_cells.is_empty() {
                        if is_header_row && headers.is_empty() {
                            *headers = row_cells;
                        } else {
                            rows.push(row_cells);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_html_and_snippet() {
        let html = "<div><script>alert(1)</script><p>Hello <b>World</b> &amp; Rust!</p></div>";
        assert_eq!(clean_html(html), "Hello World & Rust!");
        assert_eq!(create_snippet("One two three four five", 10), "One two...");
    }

    #[test]
    fn test_youtube_id_extraction() {
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
            Some("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/dQw4w9WgXcQ?t=10"),
            Some("dQw4w9WgXcQ".into())
        );
    }

    #[test]
    fn test_parse_rich_blocks() {
        let html = r#"<h2>Title</h2><p>Read <a href="https://example.com">this</a> now.</p><blockquote>Quote text</blockquote>"#;
        let blocks = parse_article_html(html);
        assert_eq!(blocks.len(), 3);
        assert!(matches!(&blocks[0], ArticleBlock::Heading { level: 2, text } if text == "Title"));
        assert!(matches!(&blocks[1], ArticleBlock::Paragraph(_)));
        assert!(matches!(&blocks[2], ArticleBlock::Blockquote(q) if q == "Quote text"));
    }

    #[test]
    fn test_collect_article_image_urls() {
        let html = r#"<p><img src="https://cdn.example.com/a.jpg?w=1&amp;h=2" data-src="https://cdn.example.com/b.png"></p>"#;
        let mut urls = Vec::new();
        collect_article_image_urls(
            Some("https://cdn.example.com/thumb.jpg"),
            html,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            &mut urls,
        );
        assert!(urls.contains(&"https://cdn.example.com/thumb.jpg".to_string()));
        assert!(urls.contains(&"https://cdn.example.com/a.jpg?w=1&h=2".to_string()));
        assert!(urls.contains(&"https://cdn.example.com/b.png".to_string()));
        assert!(urls.contains(&"https://img.youtube.com/vi/dQw4w9WgXcQ/hqdefault.jpg".to_string()));
    }

    #[test]
    fn test_format_relative_pub_date() {
        let now = 1_766_660_000i64; // 2025-12-25
        assert_eq!(format_relative_pub_date(now - 20, now, Language::De), "gerade eben");
        assert_eq!(format_relative_pub_date(now - 12 * 60, now, Language::De), "vor 12 Min.");
        assert_eq!(format_relative_pub_date(now - 5 * 3600, now, Language::De), "vor 5 Std.");
        assert_eq!(format_relative_pub_date(now - 86_400, now, Language::De), "vor 1 Tag");
        assert_eq!(format_relative_pub_date(now - 4 * 86_400, now, Language::De), "vor 4 Tagen");
        // >= 7 days -> date only (no time)
        let old = format_relative_pub_date(now - 10 * 86_400, now, Language::De);
        assert_eq!(old.len(), 10);
        assert!(!old.contains(':'));
    }
}
