use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ObjectFit, SharedString, div, img, px, svg,
    uniform_list,
};

use crate::models::ArticleTabFilter;
use crate::services::html_parser::format_relative_pub_date;
use crate::services::i18n::tr;
use crate::ui::app::ValsRssApp;
use crate::ui::scrollbar::VerticalScrollbar;
use crate::ui::theme::Theme;

/// Fixed uniform row height (102px card + 8px vertical spacing) so `uniform_list` knows the exact
/// total scrollable height from Frame 0 — zero scrollbar jumping regardless of list size.
const ARTICLE_ROW_HEIGHT: f32 = 110.0;
const ARTICLE_CARD_HEIGHT: f32 = 102.0;

impl ValsRssApp {
    pub fn render_article_list(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.language;
        let active_tab = self.tab_filter;
        let now_ts = chrono::Utc::now().timestamp();
        let is_empty = self.articles.is_empty() && !self.is_loading_articles;
        let item_count = self.article_list_item_count();

        div()
            .id("article-list")
            .w(px(self.settings.list_width))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(theme.bg_list)
            .overflow_hidden()
            // Header: 3-tab filter bar (54px tall to align flush with Reader top bar)
            .child(
                div()
                    .h(px(54.0))
                    .min_h(px(54.0))
                    .px(px(12.0))
                    .border_b_1()
                    .border_color(theme.border_glass)
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .child(
                        div()
                            .mt(px(1.0))
                            .w_full()
                            .h(px(36.0))
                            .p(px(3.0))
                            .rounded(px(8.0))
                            .bg(theme.tabs_bg)
                            .border_1()
                            .border_color(theme.border_glass)
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(self.render_tab_button(
                                "tab-all",
                                tr(lang, "tab_all"),
                                ArticleTabFilter::All,
                                active_tab == ArticleTabFilter::All,
                                theme,
                                cx,
                            ))
                            .child(self.render_tab_button(
                                "tab-unread",
                                tr(lang, "tab_unread"),
                                ArticleTabFilter::Unread,
                                active_tab == ArticleTabFilter::Unread,
                                theme,
                                cx,
                            ))
                            .child(self.render_tab_button(
                                "tab-starred",
                                tr(lang, "tab_starred"),
                                ArticleTabFilter::Starred,
                                active_tab == ArticleTabFilter::Starred,
                                theme,
                                cx,
                            )),
                    ),
            )
            // Virtualized scrollable cards area (renders only visible viewport + overdraw buffer)
            .child(if is_empty {
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .py(px(48.0))
                    .px(px(20.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.0))
                    .text_color(theme.text_dim)
                    .child(
                        svg()
                            .path("icons/folder-open.svg")
                            .size(px(34.0))
                            .text_color(theme.text_dim),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .child(tr(lang, "no_articles_found")),
                    )
                    .into_any_element()
            } else {
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        uniform_list(
                            "article-uniform-list",
                            item_count,
                            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                                range
                                    .map(|idx| this.render_article_list_item(idx, theme, now_ts, cx))
                                    .collect()
                            }),
                        )
                        .size_full()
                        .py(px(7.0))
                        .track_scroll(&self.article_list_scroll_handle),
                    )
                    .child(VerticalScrollbar::for_uniform_list(
                        &self.article_list_scroll_handle,
                        &self.article_list_scrollbar,
                        theme,
                    ))
                    .into_any_element()
            })
    }

    fn render_article_list_item(
        &self,
        idx: usize,
        theme: Theme,
        now_ts: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.settings.language;

        // Virtual tail slot: "Load more articles" pagination button (uniform row height)
        if idx == self.articles.len() {
            return div()
                .w_full()
                .h(px(ARTICLE_ROW_HEIGHT))
                .pl(px(11.0))
                .pr(px(14.0))
                .flex()
                .items_center()
                .child(
                    div()
                        .id("load-more-articles")
                        .w_full()
                        .py(px(10.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_glass)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|h| h.bg(theme.bg_card_hover).text_color(theme.text_main))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_more_articles(cx);
                        }))
                        .child(tr(lang, "load_more_articles")),
                )
                .into_any_element();
        }

        let Some(art) = self.articles.get(idx) else {
            return div().h(px(ARTICLE_ROW_HEIGHT)).into_any_element();
        };

        let selected_id = self.selected_article.as_ref().map(|a| a.id);
        let is_selected = selected_id == Some(art.id);
        let is_read = art.is_read;
        let is_starred = art.is_starred;
        let feed_title = art.feed_title.clone();
        let relative_date = format_relative_pub_date(art.pub_date, now_ts, lang);
        let title = art.title.clone();
        let snippet = art.snippet.clone();
        let thumb_path = art
            .image_url
            .as_deref()
            .and_then(|u| self.image_cache.get_cached_path(u));
        let has_thumb = art.image_url.is_some();

        div()
            .w_full()
            .h(px(ARTICLE_ROW_HEIGHT))
            .pl(px(11.0))
            .pr(px(14.0))
            .py(px(4.0))
            .child(
                div()
                    .id(SharedString::from(format!("article-card-{}", art.id)))
                    .w_full()
                    .h(px(ARTICLE_CARD_HEIGHT))
                    .px(px(12.0))
                    .py(px(10.0))
                    .rounded(px(8.0))
                    .border_1()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(11.0))
                    .overflow_hidden()
                    .when(is_selected, |el| {
                        el.bg(theme.bg_card_active)
                            .border_color(theme.border_card_active)
                    })
                    .when(!is_selected, |el| {
                        el.bg(theme.bg_card)
                            .border_color(theme.border_glass)
                            .hover(|h| h.bg(theme.bg_card_hover).border_color(theme.text_dim))
                    })
                    .when(is_read && !is_selected, |el| el.opacity(0.75))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.select_article_by_index(idx, cx);
                    }))
                    // Left content
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            // Meta row: unread dot + star + feed name • bold relative age
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .min_w_0()
                                    .when(!is_read, |el| {
                                        el.child(
                                            div()
                                                .size(px(7.0))
                                                .rounded_full()
                                                .bg(theme.accent_cyan)
                                                .flex_shrink_0(),
                                        )
                                    })
                                    .when(is_starred, |el| {
                                        el.child(
                                            svg()
                                                .path("icons/star.svg")
                                                .size(px(11.0))
                                                .text_color(theme.star_gold)
                                                .flex_shrink_0(),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.accent_cyan)
                                            .truncate()
                                            .child(feed_title),
                                    )
                                    .when(!relative_date.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_dim)
                                                .flex_shrink_0()
                                                .child("•"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_muted)
                                                .flex_shrink_0()
                                                .child(relative_date),
                                        )
                                    }),
                            )
                            // Title (up to 2 lines)
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .line_height(px(18.0))
                                    .max_h(px(36.0))
                                    .overflow_hidden()
                                    .font_weight(if is_read {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::BOLD
                                    })
                                    .text_color(if is_read {
                                        theme.text_muted
                                    } else {
                                        theme.text_main
                                    })
                                    .child(title),
                            )
                            // Snippet (1 line)
                            .when(!snippet.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_muted)
                                        .truncate()
                                        .child(snippet),
                                )
                            }),
                    )
                    // Right optional 58x58 thumbnail
                    .when(has_thumb, |el| {
                        el.child(
                            div()
                                .size(px(58.0))
                                .rounded(px(5.0))
                                .bg(theme.bg_input)
                                .border_1()
                                .border_color(theme.border_glass)
                                .flex_shrink_0()
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when_some(thumb_path, |t, path| {
                                    t.child(
                                        img(path)
                                            .size(px(58.0))
                                            .object_fit(ObjectFit::Cover),
                                    )
                                }),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_tab_button(
        &self,
        id: &'static str,
        label: &'static str,
        tab: ArticleTabFilter,
        active: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_1()
            .h_full()
            .px(px(6.0))
            .rounded(px(6.0))
            .border_1()
            .cursor_pointer()
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .flex()
            .items_center()
            .justify_center()
            .when(active, |el| {
                el.bg(theme.tab_active_bg)
                    .border_color(theme.tab_active_border)
                    .text_color(theme.tab_active_text)
            })
            .when(!active, |el| {
                el.border_color(gpui::transparent_black())
                    .text_color(theme.text_muted)
                    .hover(|h| h.text_color(theme.text_main))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_handle.focus(window, cx);
                this.set_tab_filter(tab, cx);
            }))
            .child(label)
    }
}

