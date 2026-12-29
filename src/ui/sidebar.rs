use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, SharedString, div, img, px, svg,
};

use crate::models::{Feed, SidebarFilter};
use crate::services::i18n::tr;
use crate::ui::app::ValsRssApp;
use crate::ui::scrollbar::VerticalScrollbar;
use crate::ui::theme::{Theme, TooltipPlacement};

fn render_unread_badge(count: usize, active: bool, theme: Theme) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .min_w(px(24.0))
        .h(px(19.0))
        .px(px(6.0))
        .rounded_full()
        .border_1()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.0))
        .line_height(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_center()
        .when(active, |b| {
            b.bg(theme.active_badge_bg)
                .border_color(theme.active_badge_border)
                .text_color(theme.active_badge_text)
        })
        .when(!active, |b| {
            b.bg(theme.bg_input)
                .border_color(theme.border_glass)
                .text_color(theme.text_muted)
        })
        .child(count.to_string())
}

impl ValsRssApp {
    pub fn render_sidebar(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.language;
        let is_all_active = self.sidebar_filter == SidebarFilter::All;
        let is_fetching = self.is_fetching;

        div()
            .id("sidebar")
            .w(px(self.settings.sidebar_width))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(theme.bg_sidebar)
            .overflow_hidden()
            // Scrollable sidebar body with custom overlay scrollbar
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("sidebar-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.sidebar_scroll_handle)
                            .pt(px(8.0))
                            .pb(px(10.0))
                            .pr(px(4.0))
                            .flex()
                            .flex_col()
                    // 1. All Feeds item (36px height aligned flush with Feed-List tab bar)
                    .child(
                        div()
                            .id("sidebar-all-articles")
                            .mx(px(8.0))
                            .mb(px(2.0))
                            .h(px(36.0))
                            .px(px(12.0))
                            .rounded(px(6.0))
                            .border_1()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .when(is_all_active, |el| {
                                el.bg(theme.bg_active_item)
                                    .border_color(theme.border_active_item)
                                    .text_color(theme.text_main)
                                    .font_weight(FontWeight::MEDIUM)
                            })
                            .when(!is_all_active, |el| {
                                el.border_color(gpui::transparent_black())
                                    .text_color(theme.text_muted)
                                    .hover(|h| {
                                        h.bg(theme.bg_sidebar_hover).text_color(theme.text_main)
                                    })
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.focus_handle.focus(window, cx);
                                this.select_sidebar_filter(SidebarFilter::All, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .min_w_0()
                                    .child(
                                        svg()
                                            .path("icons/folder-open.svg")
                                            .size(px(15.0))
                                            .text_color(if is_all_active {
                                                theme.accent_cyan
                                            } else {
                                                theme.text_muted
                                            })
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .truncate()
                                            .child(tr(lang, "all_articles")),
                                    ),
                            )
                            .when(self.global_counts.unread > 0, |el| {
                                el.child(render_unread_badge(
                                    self.global_counts.unread,
                                    is_all_active,
                                    theme,
                                ))
                            }),
                    )
                    // 2. FEEDS section header
                    .child(
                        div()
                            .px(px(14.0))
                            .pt(px(12.0))
                            .pb(px(5.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_dim)
                                    .child(tr(lang, "feeds_header").to_uppercase()),
                            )
                            .child(
                                div()
                                    .id("sidebar-quick-add-folder")
                                    .relative()
                                    .size(px(22.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_color(theme.text_dim)
                                    .hover(|h| {
                                        h.bg(theme.bg_sidebar_hover).text_color(theme.accent_cyan)
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_create_folder_modal(window, cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/plus.svg")
                                            .size(px(12.0))
                                            .text_color(theme.text_dim),
                                    )
                                    .child(self.tooltip_probe(
                                        "sidebar-quick-add-folder",
                                        tr(lang, "add_folder_tooltip"),
                                        TooltipPlacement::BottomRight,
                                        cx,
                                    )),
                            ),
                    )
                    // 5. Folders + nested feeds
                    .children({
                        let mut folder_els: Vec<AnyElement> = Vec::with_capacity(self.folders.len());
                        for folder in &self.folders {
                            let folder_id = folder.id;
                            let folder_name = folder.name.clone();
                            let folder_unread = folder.unread_count;
                            let expanded = !self.collapsed_folders.contains(&folder_id);
                            let folder_feed_rows: Vec<AnyElement> = if expanded {
                                self.feeds_by_folder
                                    .get(&folder_id)
                                    .map(|indices| {
                                        indices
                                            .iter()
                                            .filter_map(|&idx| self.feeds.get(idx))
                                            .map(|feed| {
                                                self.render_sidebar_feed_row(feed, theme, cx)
                                                    .into_any_element()
                                            })
                                            .collect()
                                    })
                                    .unwrap_or_default()
                            } else {
                                Vec::new()
                            };

                            let el = div()
                                .id(SharedString::from(format!("folder-{folder_id}")))
                                .flex()
                                .flex_col()
                                .my(px(1.5))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("folder-hdr-{folder_id}")))
                                        .group(SharedString::from(format!("folder-grp-{folder_id}")))
                                        .mx(px(8.0))
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .text_color(theme.text_main)
                                        .hover(|h| h.bg(theme.bg_sidebar_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_folder_collapsed(folder_id, cx);
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(7.0))
                                                .min_w_0()
                                                .flex_1()
                                                .child(
                                                    svg()
                                                        .path(if expanded {
                                                            "icons/chevron-down.svg"
                                                        } else {
                                                            "icons/chevron-right.svg"
                                                        })
                                                        .size(px(12.0))
                                                        .text_color(theme.text_dim)
                                                        .flex_shrink_0(),
                                                )
                                                .child(
                                                    svg()
                                                        .path(if expanded {
                                                            "icons/folder-open.svg"
                                                        } else {
                                                            "icons/folder.svg"
                                                        })
                                                        .size(px(14.0))
                                                        .text_color(theme.accent_cyan)
                                                        .flex_shrink_0(),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(13.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .truncate()
                                                        .child(folder_name),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.0))
                                                .flex_shrink_0()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(2.0))
                                                        .opacity(0.0)
                                                        .group_hover(
                                                            SharedString::from(format!(
                                                                "folder-grp-{folder_id}"
                                                            )),
                                                            |s| s.opacity(1.0),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "fld-add-{folder_id}"
                                                                )))
                                                                .relative()
                                                                .p(px(3.0))
                                                                .rounded(px(4.0))
                                                                .cursor_pointer()
                                                                .hover(|h| h.bg(theme.bg_input))
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(
                                                                        move |this, _, window, cx| {
                                                                            cx.stop_propagation();
                                                                            this.open_add_feed_modal(
                                                                                Some(folder_id),
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    ),
                                                                )
                                                                .child(
                                                                    svg()
                                                                        .path("icons/plus.svg")
                                                                        .size(px(12.0))
                                                                        .text_color(theme.text_muted),
                                                                )
                                                                .child(self.tooltip_probe(
                                                                    SharedString::from(format!(
                                                                        "fld-add-{folder_id}"
                                                                    )),
                                                                    tr(lang, "add_feed_tooltip"),
                                                                    TooltipPlacement::BottomRight,
                                                                    cx,
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "fld-ren-{folder_id}"
                                                                )))
                                                                .relative()
                                                                .p(px(3.0))
                                                                .rounded(px(4.0))
                                                                .cursor_pointer()
                                                                .hover(|h| h.bg(theme.bg_input))
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(
                                                                        move |this, _, window, cx| {
                                                                            cx.stop_propagation();
                                                                            this.open_rename_folder_modal(
                                                                                folder_id,
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    ),
                                                                )
                                                                .child(
                                                                    svg()
                                                                        .path("icons/pen.svg")
                                                                        .size(px(11.0))
                                                                        .text_color(theme.text_muted),
                                                                )
                                                                .child(self.tooltip_probe(
                                                                    SharedString::from(format!(
                                                                        "fld-ren-{folder_id}"
                                                                    )),
                                                                    tr(lang, "context_rename_folder"),
                                                                    TooltipPlacement::BottomRight,
                                                                    cx,
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "fld-del-{folder_id}"
                                                                )))
                                                                .relative()
                                                                .p(px(3.0))
                                                                .rounded(px(4.0))
                                                                .cursor_pointer()
                                                                .hover(|h| h.bg(theme.danger_bg))
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            this.request_delete_folder(
                                                                                folder_id,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    ),
                                                                )
                                                                .child(
                                                                    svg()
                                                                        .path("icons/trash.svg")
                                                                        .size(px(11.0))
                                                                        .text_color(theme.danger),
                                                                )
                                                                .child(self.tooltip_probe(
                                                                    SharedString::from(format!(
                                                                        "fld-del-{folder_id}"
                                                                    )),
                                                                    tr(lang, "context_delete_folder"),
                                                                    TooltipPlacement::BottomRight,
                                                                    cx,
                                                                )),
                                                        ),
                                                )
                                                .when(folder_unread > 0, |el| {
                                                    el.child(render_unread_badge(
                                                        folder_unread,
                                                        false,
                                                        theme,
                                                    ))
                                                }),
                                        ),
                                )
                                .when(!folder_feed_rows.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .pl(px(18.0))
                                            .flex()
                                            .flex_col()
                                            .children(folder_feed_rows),
                                    )
                                })
                                .into_any_element();
                            folder_els.push(el);
                        }
                        folder_els
                    })
                    // 6. Ungrouped Feeds
                    .when(!self.ungrouped_feed_indices.is_empty(), |el| {
                        let ungrouped_rows: Vec<AnyElement> = self
                            .ungrouped_feed_indices
                            .iter()
                            .filter_map(|&idx| self.feeds.get(idx))
                            .map(|feed| {
                                self.render_sidebar_feed_row(feed, theme, cx)
                                    .into_any_element()
                            })
                            .collect();
                        el.child(
                            div()
                                .px(px(14.0))
                                .pt(px(12.0))
                                .pb(px(5.0))
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_dim)
                                .child(tr(lang, "ungrouped_header").to_uppercase()),
                        )
                        .children(ungrouped_rows)
                    }),
                    )
                    .child(VerticalScrollbar::for_scroll_handle(
                        &self.sidebar_scroll_handle,
                        &self.sidebar_scrollbar,
                        theme,
                    )),
            )
            // Sidebar Footer
            .child(
                div()
                    .px(px(13.0))
                    .py(px(11.0))
                    .bg(theme.sidebar_footer_bg)
                    .border_t_1()
                    .border_color(theme.border_glass)
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("sidebar-add-feed-btn")
                            .flex_1()
                            .h(px(38.0))
                            .px(px(12.0))
                            .rounded(px(6.0))
                            .bg(theme.add_feed_bg)
                            .border_1()
                            .border_color(theme.add_feed_border)
                            .text_color(theme.add_feed_text)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(7.0))
                            .hover(|h| {
                                h.bg(theme.add_feed_hover_bg)
                                    .text_color(theme.add_feed_hover_text)
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_add_feed_modal(None, window, cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/plus.svg")
                                    .size(px(14.0))
                                    .text_color(theme.add_feed_text),
                            )
                            .child(tr(lang, "add_feed_tooltip")),
                    )
                    .child({
                        let refresh_tooltip = if is_fetching {
                            if !self.fetching_message.is_empty() {
                                SharedString::from(self.fetching_message.clone())
                            } else {
                                SharedString::from(tr(lang, "refreshing"))
                            }
                        } else {
                            SharedString::from(tr(lang, "refresh"))
                        };

                        div()
                            .id("sidebar-refresh-btn")
                            .relative()
                            .size(px(38.0))
                            .flex_shrink_0()
                            .rounded(px(6.0))
                            .bg(theme.refresh_bg)
                            .border_1()
                            .border_color(theme.refresh_border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!is_fetching, |el| {
                                el.cursor_pointer()
                                    .hover(|h| h.bg(theme.refresh_hover_bg))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_feeds(cx);
                                    }))
                            })
                            .when(is_fetching, |el| el.opacity(0.55))
                            .child(
                                svg()
                                    .path("icons/rotate.svg")
                                    .size(px(15.0))
                                    .text_color(theme.refresh_text),
                            )
                            .child(self.tooltip_probe(
                                "sidebar-refresh-btn",
                                refresh_tooltip,
                                TooltipPlacement::TopRight,
                                cx,
                            ))
                    }),
            )
    }

    fn render_sidebar_feed_row(
        &self,
        feed: &Feed,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let feed_id = feed.id;
        let is_active = self.sidebar_filter == SidebarFilter::Feed(feed_id);
        let title = feed.title.clone();
        let unread = feed.unread_count;
        let favicon = feed.favicon_path.clone();

        div()
            .id(SharedString::from(format!("feed-row-{feed_id}")))
            .mx(px(8.0))
            .my(px(1.5))
            .px(px(10.0))
            .py(px(6.5))
            .rounded(px(5.0))
            .border_1()
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .when(is_active, |el| {
                el.bg(theme.bg_active_item)
                    .border_color(theme.border_active_item)
                    .text_color(theme.text_main)
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(!is_active, |el| {
                el.border_color(gpui::transparent_black())
                    .text_color(theme.text_muted)
                    .hover(|h| h.bg(theme.bg_sidebar_hover).text_color(theme.text_main))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_handle.focus(window, cx);
                this.select_sidebar_filter(SidebarFilter::Feed(feed_id), cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .size(px(16.0))
                            .rounded(px(3.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .child(match favicon {
                                Some(path) => img(path).size(px(16.0)).into_any_element(),
                                None => svg()
                                    .path("icons/rss.svg")
                                    .size(px(13.0))
                                    .text_color(theme.accent_cyan)
                                    .into_any_element(),
                            }),
                    )
                    .child(div().text_size(px(13.0)).truncate().child(title)),
            )
            .when(unread > 0, |el| {
                el.child(render_unread_badge(unread, is_active, theme))
            })
    }
}
