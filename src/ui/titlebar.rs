use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Anchor, Animation, AnimationExt, Context, FontWeight, IntoElement, MouseButton, SharedString,
    Window, WindowControlArea, anchored, deferred, div, ease_out_quint, img, point, px, quadratic,
    svg,
};

use crate::services::i18n::{APP_NAME, tr};
use crate::ui::app::ValsRssApp;
use crate::ui::theme::Theme;
use crate::ui::tooltip::{ActiveTooltip, TooltipPlacement};

/// Renders the root-level element-anchored hover tooltip (cleanly below/above its target icon).
pub fn render_tooltip_overlay(tip: ActiveTooltip, theme: &'static Theme) -> impl IntoElement {
    let (pos, corner) = match tip.placement {
        TooltipPlacement::BottomRight => (
            point(
                tip.bounds.origin.x + tip.bounds.size.width,
                tip.bounds.origin.y + tip.bounds.size.height + px(7.0),
            ),
            Anchor::TopRight,
        ),
        TooltipPlacement::TopRight => (
            point(
                tip.bounds.origin.x + tip.bounds.size.width,
                tip.bounds.origin.y - px(7.0),
            ),
            Anchor::BottomRight,
        ),
    };

    deferred(
        anchored()
            .position(pos)
            .anchor(corner)
            .snap_to_window_with_margin(px(8.0))
            .child(
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(theme.tooltip_bg)
                    .border_1()
                    .border_color(theme.tooltip_border)
                    .shadow_md()
                    .font_family("Inter")
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_main)
                    .whitespace_nowrap()
                    .child(tip.text),
            ),
    )
    .with_priority(95)
}

impl ValsRssApp {
    /// Renders the custom 37px titlebar with app identity, centered live clock,
    /// quick toolbar buttons (Mark All Read, Feed Search, Settings), and Windows caption buttons.
    pub fn render_custom_titlebar(
        &self,
        window: &Window,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_maximized = window.is_maximized();
        let lang = self.settings.language;

        div()
            .id("custom-titlebar")
            .w_full()
            .h(px(37.0))
            .min_h(px(37.0))
            .flex_shrink_0()
            .bg(theme.bg_sidebar)
            .border_b_1()
            .border_color(theme.border_glass)
            .flex()
            .items_center()
            .justify_between()
            // Left: App icon & title (fixed 264px balanced against right 264px for exact centering)
            .child(
                div()
                    .id("titlebar-drag-left")
                    .w(px(264.0))
                    .h_full()
                    .flex_shrink_0()
                    .pl(px(12.0))
                    .pr(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(img("app/icon-titlebar.png").size(px(18.0)).flex_shrink_0())
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_main)
                            .truncate()
                            .child(APP_NAME),
                    ),
            )
            // Center: Live abbreviated weekday, date, and time (draggable)
            .child(
                div()
                    .id("titlebar-drag-center")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_muted)
                            .truncate()
                            .child(self.titlebar_clock.clone()),
                    ),
            )
            // Right: Spacer + Mark-all-read, Search & Settings icons + divider + Windows controls (total 264px)
            .child(
                div()
                    .w(px(264.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        div()
                            .id("titlebar-mark-all-read-btn")
                            .relative()
                            .mt(px(1.0))
                            .mr(px(6.0))
                            .size(px(26.0))
                            .flex_shrink_0()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|h| h.bg(theme.bg_sidebar_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mark_all_read(cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/check-double.svg")
                                    .size(px(14.0))
                                    .text_color(theme.text_muted),
                            )
                            .child(Self::tooltip_probe(
                                "titlebar-mark-all-read-btn",
                                tr(lang, "mark_all_read"),
                                TooltipPlacement::BottomRight,
                                cx,
                            )),
                    )
                    .child({
                        let search_active = self.is_search_open || !self.search_query.is_empty();
                        div()
                            .id("titlebar-search-btn")
                            .relative()
                            .mt(px(1.0))
                            .mr(px(6.0))
                            .size(px(26.0))
                            .flex_shrink_0()
                            .rounded(px(6.0))
                            .border_1()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(search_active, |el| {
                                el.bg(theme.bg_active_item)
                                    .border_color(theme.border_active_item)
                            })
                            .when(!search_active, |el| {
                                el.border_color(gpui::transparent_black())
                                    .hover(|h| h.bg(theme.bg_sidebar_hover))
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_search_bar(window, cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/search.svg")
                                    .size(px(13.5))
                                    .text_color(if search_active {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    }),
                            )
                            .child(Self::tooltip_probe(
                                "titlebar-search-btn",
                                tr(lang, "search_tooltip"),
                                TooltipPlacement::BottomRight,
                                cx,
                            ))
                    })
                    .child(
                        div()
                            .id("titlebar-settings-btn")
                            .relative()
                            .mt(px(1.0))
                            .size(px(26.0))
                            .flex_shrink_0()
                            .rounded(px(6.0))
                            .border_1()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(self.is_settings_open, |el| {
                                el.bg(theme.bg_active_item)
                                    .border_color(theme.border_active_item)
                            })
                            .when(!self.is_settings_open, |el| {
                                el.border_color(gpui::transparent_black())
                                    .hover(|h| h.bg(theme.bg_sidebar_hover))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.is_settings_open {
                                    this.cancel_settings_view(cx);
                                } else {
                                    this.open_settings_view(cx);
                                }
                            }))
                            .child(
                                svg()
                                    .path("icons/gear.svg")
                                    .size(px(14.0))
                                    .text_color(if self.is_settings_open {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    }),
                            )
                            .child(Self::tooltip_probe(
                                "titlebar-settings-btn",
                                tr(lang, "settings_title"),
                                TooltipPlacement::BottomRight,
                                cx,
                            )),
                    )
                    // Subtle vertical separator between Settings icon and window controls
                    .child(
                        div()
                            .mt(px(1.0))
                            .mx(px(8.0))
                            .w(px(1.0))
                            .h(px(16.0))
                            .flex_shrink_0()
                            .bg(theme.border_glass),
                    )
                    .child(
                        div()
                            .id("titlebar-min-btn")
                            .w(px(46.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .window_control_area(WindowControlArea::Min)
                            .hover(|h| h.bg(theme.bg_sidebar_hover))
                            .child(
                                svg()
                                    .path("icons/window-minimize.svg")
                                    .size(px(12.0))
                                    .text_color(theme.text_muted),
                            ),
                    )
                    .child(
                        div()
                            .id("titlebar-max-btn")
                            .w(px(46.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .window_control_area(WindowControlArea::Max)
                            .hover(|h| h.bg(theme.bg_sidebar_hover))
                            .child(
                                svg()
                                    .path(if is_maximized {
                                        "icons/window-restore.svg"
                                    } else {
                                        "icons/window-maximize.svg"
                                    })
                                    .size(px(12.0))
                                    .text_color(theme.text_muted),
                            ),
                    )
                    .child(
                        div()
                            .id("titlebar-close-btn")
                            .group("titlebar-close-grp")
                            .w(px(46.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .window_control_area(WindowControlArea::Close)
                            .hover(|h| h.bg(theme.danger))
                            .child(
                                svg()
                                    .path("icons/window-close.svg")
                                    .size(px(12.0))
                                    .text_color(theme.text_muted)
                                    .group_hover("titlebar-close-grp", |s| {
                                        s.text_color(gpui::white())
                                    }),
                            ),
                    ),
            )
    }

    /// Renders the floating Feed Search bar anchored below the titlebar Search icon.
    pub fn render_search_popover(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        deferred(
            div()
                .id("titlebar-search-popover")
                .occlude()
                .absolute()
                .top(px(43.0))
                .right(px(140.0))
                .w(px(310.0))
                .p(px(8.0))
                .rounded(px(8.0))
                .bg(theme.modal_bg)
                .border_1()
                .border_color(theme.tooltip_border)
                .shadow_lg()
                .flex()
                .items_center()
                .gap(px(6.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(div().flex_1().min_w_0().child(self.search_input.clone()))
                .child(
                    div()
                        .id("titlebar-search-clear-btn")
                        .size(px(30.0))
                        .flex_shrink_0()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|h| h.bg(theme.bg_card_hover))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_and_close_search(window, cx);
                        }))
                        .child(
                            svg()
                                .path("icons/xmark.svg")
                                .size(px(14.0))
                                .text_color(theme.text_muted),
                        ),
                ),
        )
        .with_priority(90)
    }

    /// Renders the animated global toast banner sliding cleanly down below the titlebar.
    pub fn render_toast_overlay(&self, msg: String, theme: &'static Theme) -> impl IntoElement {
        let exiting = self.toast_exiting;
        let anim_id = SharedString::from(format!(
            "toast-anim-{}-{}",
            self.toast_seq,
            if exiting { "out" } else { "in" }
        ));
        let anim = if exiting {
            Animation::new(Duration::from_millis(260)).with_easing(quadratic)
        } else {
            Animation::new(Duration::from_millis(280)).with_easing(ease_out_quint())
        };

        deferred(
            div()
                .absolute()
                .top(px(46.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(18.0))
                        .py(px(10.0))
                        .rounded(px(20.0))
                        .bg(theme.toast_bg)
                        .border_1()
                        .border_color(theme.toast_border)
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(13.0))
                        .text_color(theme.text_main)
                        .child(
                            svg()
                                .path("icons/circle-check.svg")
                                .size(px(15.0))
                                .text_color(theme.accent),
                        )
                        .child(msg),
                )
                .with_animation(anim_id, anim, move |el, delta| {
                    let progress = if exiting { 1.0 - delta } else { delta };
                    let y = -48.0 + 94.0 * progress;
                    el.top(px(y)).opacity(progress.clamp(0.0, 1.0))
                }),
        )
        .with_priority(100)
    }
}
