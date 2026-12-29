use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontStyle, FontWeight, HighlightStyle, InteractiveText, IntoElement,
    ObjectFit, SharedString, StyledText, UnderlineStyle, div, img, px, rgba, svg,
};

use crate::services::html_parser::{
    ArticleBlock, InlineSpan, extract_youtube_video_id, is_youtube_url,
};
use crate::services::i18n::tr;
use crate::services::image_cache::ImageState;
use crate::ui::app::ValsRssApp;
use crate::ui::scrollbar::VerticalScrollbar;
use crate::ui::theme::{Theme, TooltipPlacement, hex, hexa};

impl ValsRssApp {
    pub fn render_article_viewer(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.language;

        let Some(article) = self.selected_article.as_ref() else {
            return div()
                .id("article-viewer-empty")
                .flex_1()
                .min_w(px(320.0))
                .h_full()
                .bg(theme.bg_dark)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(14.0))
                .text_color(theme.text_dim)
                .child(
                    svg()
                        .path("icons/newspaper.svg")
                        .size(px(46.0))
                        .text_color(theme.text_dim)
                        .opacity(0.5),
                )
                .child(
                    div()
                        .text_size(px(14.5))
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr(lang, "placeholder_select_article")),
                )
                .into_any_element();
        };

        let art_id = article.id;
        let art_is_read = article.is_read;
        let art_is_starred = article.is_starred;
        let art_link = article.link.clone();
        let art_link_yt = article.link.clone();
        let pub_date = article.formatted_date.clone();
        let is_yt = is_youtube_url(&article.link);

        let yt_thumb_url = if is_yt {
            article.image_url.clone().or_else(|| {
                extract_youtube_video_id(&article.link)
                    .map(|id| format!("https://img.youtube.com/vi/{id}/hqdefault.jpg"))
            })
        } else {
            None
        };
        let yt_thumb_path = yt_thumb_url
            .as_deref()
            .and_then(|u| self.image_cache.get_cached_path(u));

        div()
            .id("article-viewer")
            .flex_1()
            .min_w(px(320.0))
            .h_full()
            .bg(theme.bg_dark)
            .flex()
            .flex_col()
            .overflow_hidden()
            // Top bar
            .child(
                div()
                    .h(px(54.0))
                    .min_h(px(54.0))
                    .px(px(20.0))
                    .border_b_1()
                    .border_color(theme.border_glass)
                    .bg(hexa(0x000000, 0.06))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .flex_1()
                            .text_size(px(13.0))
                            .text_color(theme.text_muted)
                            .child(
                                div()
                                    .text_color(theme.accent_cyan)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(article.feed_title.clone()),
                            )
                            .child("•")
                            .child(div().flex_shrink_0().child(pub_date)),
                    )
                    // Action buttons: Delete, Star, Read/Unread, Browser
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .flex_shrink_0()
                            // Delete button (with extra right margin like original CSS)
                            .child(
                                div()
                                    .id("viewer-btn-delete")
                                    .group("viewer-btn-delete-grp")
                                    .relative()
                                    .mr(px(10.0))
                                    .size(px(34.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|h| {
                                        h.bg(theme.danger).border_color(hex(0xff6b6b))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_article(art_id, cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/trash.svg")
                                            .size(px(15.0))
                                            .text_color(theme.text_muted)
                                            .group_hover("viewer-btn-delete-grp", |s| {
                                                s.text_color(gpui::white())
                                            }),
                                    )
                                    .child(self.tooltip_probe(
                                        "viewer-btn-delete",
                                        tr(lang, "tooltip_delete"),
                                        TooltipPlacement::BottomRight,
                                        cx,
                                    )),
                            )
                            // Star toggle
                            .child(
                                div()
                                    .id("viewer-btn-star")
                                    .group("viewer-btn-star-grp")
                                    .relative()
                                    .size(px(34.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|h| {
                                        h.bg(theme.star_hover_bg)
                                            .border_color(theme.star_gold)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_article_starred(art_id, !art_is_starred, cx);
                                    }))
                                    .child(
                                        svg()
                                            .path(if art_is_starred {
                                                "icons/star.svg"
                                            } else {
                                                "icons/star-outline.svg"
                                            })
                                            .size(px(15.0))
                                            .text_color(if art_is_starred {
                                                theme.star_gold
                                            } else {
                                                theme.text_muted
                                            })
                                            .group_hover("viewer-btn-star-grp", |s| {
                                                s.text_color(theme.star_gold)
                                            }),
                                    )
                                    .child(self.tooltip_probe(
                                        "viewer-btn-star",
                                        if art_is_starred {
                                            tr(lang, "tooltip_star_remove")
                                        } else {
                                            tr(lang, "tooltip_star_add")
                                        },
                                        TooltipPlacement::BottomRight,
                                        cx,
                                    )),
                            )
                            // Read/Unread toggle
                            .child(
                                div()
                                    .id("viewer-btn-read")
                                    .relative()
                                    .size(px(34.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|h| h.bg(theme.bg_card_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_article_read(art_id, !art_is_read, cx);
                                    }))
                                    .child(
                                        svg()
                                            .path(if art_is_read {
                                                "icons/envelope.svg"
                                            } else {
                                                "icons/envelope-open.svg"
                                            })
                                            .size(px(15.0))
                                            .text_color(theme.text_muted),
                                    )
                                    .child(self.tooltip_probe(
                                        "viewer-btn-read",
                                        if art_is_read {
                                            tr(lang, "tooltip_unread_mark")
                                        } else {
                                            tr(lang, "tooltip_read_mark")
                                        },
                                        TooltipPlacement::BottomRight,
                                        cx,
                                    )),
                            )
                            // Open in Browser
                            .child(
                                div()
                                    .id("viewer-btn-browser")
                                    .relative()
                                    .size(px(34.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|h| h.bg(theme.bg_card_hover))
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        this.open_in_browser(&art_link);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/globe.svg")
                                            .size(px(15.0))
                                            .text_color(theme.text_muted),
                                    )
                                    .child(self.tooltip_probe(
                                        "viewer-btn-browser",
                                        tr(lang, "tooltip_browser"),
                                        TooltipPlacement::BottomRight,
                                        cx,
                                    )),
                            ),
                    ),
            )
            // Scrollable reader content with custom overlay scrollbar
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("viewer-body")
                            .size_full()
                            .overflow_y_scroll()
                            .overflow_x_hidden()
                            .track_scroll(&self.viewer_scroll_handle)
                            .px(px(28.0))
                            .py(px(24.0))
                            .flex()
                            .flex_col()
                            .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(760.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .pb(px(48.0))
                            // Article Title
                            .child(
                                div()
                                    .mb(px(14.0))
                                    .text_size(px(26.0))
                                    .line_height(px(35.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.reader_bold)
                                    .child(article.title.clone()),
                            )
                            // Optional Author row
                            .when(!article.author.trim().is_empty(), |el| {
                                el.child(
                                    div()
                                        .mb(px(20.0))
                                        .pb(px(14.0))
                                        .border_b_1()
                                        .border_color(theme.border_glass)
                                        .text_size(px(13.0))
                                        .text_color(theme.text_dim)
                                        .child(article.author.clone()),
                                )
                            })
                            .when(article.author.trim().is_empty(), |el| {
                                el.child(
                                    div()
                                        .mb(px(20.0))
                                        .h(px(1.0))
                                        .w_full()
                                        .bg(theme.border_glass),
                                )
                            })
                            // YouTube Card Mode
                            .when(is_yt, |el| {
                                el.child(
                                    div()
                                        .id("youtube-player-card")
                                        .group("yt-card")
                                        .w_full()
                                        .max_w(px(560.0))
                                        .mx_auto()
                                        .my(px(12.0))
                                        .h(px(315.0))
                                        .rounded(px(12.0))
                                        .overflow_hidden()
                                        .bg(hex(0x000000))
                                        .border_1()
                                        .border_color(theme.border_glass)
                                        .cursor_pointer()
                                        .relative()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_click(cx.listener(move |this, _, _, _| {
                                            this.open_in_browser(&art_link_yt);
                                        }))
                                        .when_some(yt_thumb_path, |card, path| {
                                            card.child(
                                                img(path)
                                                    .size_full()
                                                    .object_fit(ObjectFit::Cover),
                                            )
                                        })
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .bg(rgba(0x00000045))
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .justify_center()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .size(px(62.0))
                                                        .rounded_full()
                                                        .bg(rgba(0x000000b8))
                                                        .group_hover("yt-card", |s| {
                                                            s.bg(hex(0xff0000))
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            svg()
                                                                .path("icons/play.svg")
                                                                .size(px(24.0))
                                                                .ml(px(3.0))
                                                                .text_color(gpui::white()),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(12.0))
                                                        .py(px(4.0))
                                                        .rounded(px(14.0))
                                                        .bg(rgba(0x00000099))
                                                        .text_size(px(12.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(gpui::white())
                                                        .child(tr(lang, "youtube_watch_btn")),
                                                ),
                                        ),
                                )
                            })
                            // Standard Rich HTML Content Mode
                            .when(!is_yt, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(14.0))
                                        .children(
                                            self.selected_article_blocks
                                                .iter()
                                                .enumerate()
                                                .filter_map(|(i, block)| {
                                                    self.render_article_block(i, block, theme, cx)
                                                }),
                                        ),
                                )
                            }),
                    ),
                    )
                    .child(VerticalScrollbar::for_scroll_handle(
                        &self.viewer_scroll_handle,
                        &self.viewer_scrollbar,
                        theme,
                    )),
            )
            .into_any_element()
    }

    fn render_article_block(
        &self,
        idx: usize,
        block: &ArticleBlock,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let el = match block {
            ArticleBlock::Heading { level, text } => {
                let size = match level {
                    1 => px(22.0),
                    2 => px(19.0),
                    3 => px(17.0),
                    _ => px(15.5),
                };
                div()
                    .mt(px(10.0))
                    .text_size(size)
                    .line_height(size * 1.35)
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.reader_bold)
                    .child(text.clone())
                    .into_any_element()
            }
            ArticleBlock::Paragraph(spans) => {
                self.render_inline_spans(idx, spans, theme, cx)
            }
            ArticleBlock::Blockquote(text) => div()
                .my(px(4.0))
                .pl(px(16.0))
                .pr(px(14.0))
                .py(px(10.0))
                .border_l_4()
                .border_color(theme.accent_cyan)
                .bg(theme.quote_bg)
                .rounded_r(px(6.0))
                .text_size(px(15.0))
                .line_height(px(24.0))
                .italic()
                .text_color(theme.text_muted)
                .child(text.clone())
                .into_any_element(),
            ArticleBlock::CodeBlock(code) => div()
                .my(px(4.0))
                .p(px(14.0))
                .rounded(px(8.0))
                .bg(theme.code_bg)
                .border_1()
                .border_color(theme.border_glass)
                .text_size(px(13.5))
                .line_height(px(20.0))
                .font_family("Consolas")
                .text_color(theme.text_main)
                .child(code.clone())
                .into_any_element(),
            ArticleBlock::List { ordered, items } => div()
                .pl(px(14.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(items.iter().enumerate().map(|(li_idx, spans)| {
                    let bullet = if *ordered {
                        format!("{}.", li_idx + 1)
                    } else {
                        "•".to_string()
                    };
                    div()
                        .flex()
                        .items_start()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .line_height(px(25.0))
                                .text_color(theme.accent_cyan)
                                .font_weight(FontWeight::SEMIBOLD)
                                .flex_shrink_0()
                                .child(bullet),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(self.render_inline_spans(
                                    idx * 1000 + li_idx,
                                    spans,
                                    theme,
                                    cx,
                                )),
                        )
                }))
                .into_any_element(),
            ArticleBlock::Image { url, alt } => match self.image_cache.get_state(url) {
                ImageState::Ready(cached)
                    if is_reader_image_high_quality(cached.width, cached.height) =>
                {
                    let (disp_w, disp_h) = compute_article_image_size(cached.width, cached.height);
                    div()
                        .w_full()
                        .my(px(8.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .w(px(disp_w))
                                .h(px(disp_h))
                                .rounded(px(8.0))
                                .overflow_hidden()
                                .border_1()
                                .border_color(theme.border_glass)
                                .child(
                                    img(cached.path)
                                        .w(px(disp_w))
                                        .h(px(disp_h))
                                        .object_fit(ObjectFit::Cover),
                                ),
                        )
                        .when(!alt.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme.text_dim)
                                    .child(alt.clone()),
                            )
                        })
                        .into_any_element()
                }
                _ => return None,
            },
            ArticleBlock::Table { headers, rows } => div()
                .w_full()
                .my(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border_glass)
                .overflow_hidden()
                .flex()
                .flex_col()
                .when(!headers.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .bg(theme.quote_bg)
                            .border_b_1()
                            .border_color(theme.border_glass)
                            .children(headers.iter().map(|h| {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_main)
                                    .child(h.clone())
                            })),
                    )
                })
                .children(rows.iter().map(|row| {
                    div()
                        .flex()
                        .border_b_1()
                        .border_color(theme.border_glass)
                        .children(row.iter().map(|cell| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(10.0))
                                .py(px(7.0))
                                .text_size(px(13.5))
                                .text_color(theme.text_muted)
                                .child(cell.clone())
                        }))
                }))
                .into_any_element(),
            ArticleBlock::HorizontalRule => div()
                .w_full()
                .h(px(1.0))
                .my(px(8.0))
                .bg(theme.border_glass)
                .into_any_element(),
        };
        Some(el)
    }

    fn render_inline_spans(
        &self,
        block_idx: usize,
        spans: &[InlineSpan],
        theme: Theme,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut full_text = String::new();
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut link_ranges: Vec<Range<usize>> = Vec::new();
        let mut link_urls: Vec<String> = Vec::new();

        for span in spans {
            let text = match span {
                InlineSpan::Text(t)
                | InlineSpan::Bold(t)
                | InlineSpan::Italic(t)
                | InlineSpan::Code(t)
                | InlineSpan::Link { text: t, .. } => t.as_str(),
            };
            if text.is_empty() {
                continue;
            }

            // Insert a single space between adjacent spans when appropriate (avoid space before punctuation)
            if !full_text.is_empty() {
                let prev_ch = full_text.chars().last().unwrap_or(' ');
                let next_ch = text.chars().next().unwrap_or(' ');
                let needs_space = !prev_ch.is_whitespace()
                    && !matches!(prev_ch, '(' | '[' | '{' | '„' | '«' | '»' | '/' | '-')
                    && !next_ch.is_whitespace()
                    && !matches!(
                        next_ch,
                        '.' | ',' | '!' | '?' | ':' | ';' | ')' | ']' | '}' | '“' | '»'
                    );
                if needs_space {
                    full_text.push(' ');
                }
            }

            let start = full_text.len();
            full_text.push_str(text);
            let end = full_text.len();

            match span {
                InlineSpan::Text(_) => {}
                InlineSpan::Bold(_) => {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            color: Some(theme.reader_bold),
                            font_weight: Some(FontWeight::BOLD),
                            ..Default::default()
                        },
                    ));
                }
                InlineSpan::Italic(_) => {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            font_style: Some(FontStyle::Italic),
                            ..Default::default()
                        },
                    ));
                }
                InlineSpan::Code(_) => {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            color: Some(theme.accent_cyan),
                            background_color: Some(theme.code_bg),
                            ..Default::default()
                        },
                    ));
                }
                InlineSpan::Link { href, .. } => {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            color: Some(theme.accent_cyan),
                            underline: Some(UnderlineStyle {
                                thickness: px(1.0),
                                color: Some(theme.accent_cyan.opacity(0.55)),
                                wavy: false,
                            }),
                            ..Default::default()
                        },
                    ));
                    link_ranges.push(start..end);
                    link_urls.push(href.clone());
                }
            }
        }

        let styled = if highlights.is_empty() {
            StyledText::new(full_text)
        } else {
            StyledText::new(full_text).with_highlights(highlights)
        };

        let content: AnyElement = if link_ranges.is_empty() {
            styled.into_any_element()
        } else {
            InteractiveText::new(
                SharedString::from(format!("art-rich-{block_idx}")),
                styled,
            )
            .on_click(link_ranges, move |range_idx, _window, _cx| {
                if let Some(url) = link_urls.get(range_idx) {
                    let trimmed = url.trim();
                    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                        let _ = open::that(trimmed);
                    }
                }
            })
            .into_any_element()
        };

        div()
            .w_full()
            .min_w_0()
            .text_size(px(15.5))
            .line_height(px(26.0))
            .text_color(theme.reader_text)
            .child(content)
            .into_any_element()
    }
}

const MIN_READER_IMAGE_WIDTH: u32 = 480;
const MIN_READER_IMAGE_HEIGHT: u32 = 240;
const MIN_READER_IMAGE_PIXELS: u64 = 120_000;

/// Filters out low-resolution teaser thumbnails (e.g. 150x84 / 320x180 / 400x225 feed previews)
/// from the Reader view so only crisp, high-quality images appear in articles.
/// Small thumbnails continue to display cleanly in the 58x58 Article List slot.
fn is_reader_image_high_quality(nat_w: u32, nat_h: u32) -> bool {
    let pixels = (nat_w as u64).saturating_mul(nat_h as u64);
    nat_w >= MIN_READER_IMAGE_WIDTH
        && nat_h >= MIN_READER_IMAGE_HEIGHT
        && pixels >= MIN_READER_IMAGE_PIXELS
}

/// Computes crisp display dimensions for an article image within the 720x480 reader column.
/// Never upscales beyond 1:1 native pixels (avoiding blurry zoomed thumbnails) and cleanly
/// downscales oversized images while preserving exact aspect ratio.
fn compute_article_image_size(nat_w: u32, nat_h: u32) -> (f32, f32) {
    let mut w = nat_w.max(1) as f32;
    let mut h = nat_h.max(1) as f32;

    const MAX_W: f32 = 720.0;
    const MAX_H: f32 = 480.0;

    if w > MAX_W {
        let scale = MAX_W / w;
        w *= scale;
        h *= scale;
    }

    if h > MAX_H {
        let scale = MAX_H / h;
        w *= scale;
        h *= scale;
    }

    (w.round().max(32.0), h.round().max(32.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reader_image_quality_filter_and_no_upscale() {
        // Low-res feed teaser thumbnails (e.g. GameStar 150x84, 320x180, 400x225) are rejected
        assert!(!is_reader_image_high_quality(150, 84));
        assert!(!is_reader_image_high_quality(320, 180));
        assert!(!is_reader_image_high_quality(400, 225));
        assert!(!is_reader_image_high_quality(720, 120));

        // Crisp hero images (e.g. Mein-MMO 720x405, 1200x675) are accepted
        assert!(is_reader_image_high_quality(720, 405));
        assert!(is_reader_image_high_quality(1200, 675));
        assert!(is_reader_image_high_quality(480, 270));

        // Never upscales smaller accepted images; cleanly downscales large images
        assert_eq!(compute_article_image_size(500, 280), (500.0, 280.0));
        assert_eq!(compute_article_image_size(1200, 675), (720.0, 405.0));
    }
}

