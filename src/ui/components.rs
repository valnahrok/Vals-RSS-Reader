use gpui::prelude::*;
use gpui::{
    Context, FontWeight, IntoElement, MouseButton, SharedString, deferred, div, px, svg,
};

use crate::ui::app::{OpenDropdown, ValsRssApp};
use crate::ui::theme::Theme;

/// Configuration for a themed floating dropdown selector.
pub struct DropdownSpec<'a> {
    pub id: &'static str,
    pub current_label: &'a str,
    pub is_open: bool,
    pub key: OpenDropdown,
    pub options: Vec<(String, bool)>,
}

/// Renders a floating dropdown selector whose menu overlays surrounding content cleanly.
pub fn render_dropdown<F>(
    spec: DropdownSpec<'_>,
    theme: &'static Theme,
    cx: &mut Context<ValsRssApp>,
    on_select: F,
) -> impl IntoElement
where
    F: Fn(&mut ValsRssApp, usize, &mut Context<ValsRssApp>) + Clone + 'static,
{
    let DropdownSpec {
        id,
        current_label,
        is_open,
        key,
        options,
    } = spec;

    div()
        .relative()
        .w_full()
        .child(
            div()
                .id(id)
                .w_full()
                .h(px(36.0))
                .px(px(11.0))
                .rounded(px(6.0))
                .bg(theme.bg_input)
                .border_1()
                .border_color(if is_open {
                    theme.accent
                } else {
                    theme.border_glass
                })
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(13.0))
                .text_color(theme.text_main)
                .hover(|h| h.border_color(theme.accent))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.open_dropdown == Some(key) {
                        this.open_dropdown = None;
                    } else {
                        this.open_dropdown = Some(key);
                    }
                    cx.notify();
                }))
                .child(current_label.to_string())
                .child(
                    svg()
                        .path("icons/chevron-down.svg")
                        .size(px(13.0))
                        .text_color(if is_open {
                            theme.accent
                        } else {
                            theme.text_dim
                        }),
                ),
        )
        .when(is_open, |el| {
            el.child(
                deferred(
                    div()
                        .id(SharedString::from(format!("{id}-menu")))
                        .occlude()
                        .absolute()
                        .top(px(40.0))
                        .left_0()
                        .right_0()
                        .w_full()
                        .rounded(px(6.0))
                        .bg(theme.bg_sidebar)
                        .border_1()
                        .border_color(theme.accent)
                        .shadow_lg()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .children(options.into_iter().enumerate().map(|(idx, (opt, active))| {
                            let cb = on_select.clone();
                            div()
                                .id(SharedString::from(format!("{id}-opt-{idx}")))
                                .px(px(11.0))
                                .py(px(7.5))
                                .text_size(px(13.0))
                                .cursor_pointer()
                                .when(active, |o| {
                                    o.bg(theme.tab_active_bg)
                                        .text_color(theme.tab_active_text)
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .when(!active, |o| {
                                    o.text_color(theme.text_muted).hover(|h| {
                                        h.bg(theme.bg_card_hover).text_color(theme.text_main)
                                    })
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_dropdown = None;
                                    cb(this, idx, cx);
                                }))
                                .child(opt)
                        })),
                )
                .with_priority(30),
            )
        })
}

/// Renders a pill unread counter badge centered symmetrically across all themes.
pub fn render_unread_badge(count: usize, active: bool, theme: &'static Theme) -> impl IntoElement {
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

/// Standard secondary (Cancel) button used across dialogs and the inline Settings footer.
pub fn render_cancel_button<F>(
    id: &'static str,
    label: &'static str,
    px_pad: f32,
    theme: &'static Theme,
    cx: &mut Context<ValsRssApp>,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&mut ValsRssApp, &mut Context<ValsRssApp>) + 'static,
{
    div()
        .id(id)
        .px(px(px_pad))
        .py(px(7.5))
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border_glass)
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(|h| h.bg(theme.bg_card_hover).text_color(theme.text_main))
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(this, cx);
        }))
        .child(label)
}

/// Standard translucent primary action button matching the unified accent design.
pub fn render_primary_button<F>(
    id: &'static str,
    label: &'static str,
    px_pad: f32,
    theme: &'static Theme,
    cx: &mut Context<ValsRssApp>,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&mut ValsRssApp, &mut Context<ValsRssApp>) + 'static,
{
    div()
        .id(id)
        .px(px(px_pad))
        .py(px(7.5))
        .rounded(px(6.0))
        .bg(theme.add_feed_bg)
        .border_1()
        .border_color(theme.add_feed_border)
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.add_feed_text)
        .cursor_pointer()
        .hover(|h| {
            h.bg(theme.add_feed_hover_bg)
                .text_color(theme.add_feed_hover_text)
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(this, cx);
        }))
        .child(label)
}

/// Compact, theme-aware download progress bar shared by the floating update pill,
/// the Release Notes modal, and the Settings → Update tab while an update is running.
pub fn render_update_progress_bar(
    progress_pct: u8,
    bar_width: Option<f32>,
    theme: &'static Theme,
) -> impl IntoElement {
    let pct = progress_pct.min(100);
    let fill_ratio = (f32::from(pct) / 100.0).clamp(0.03, 1.0);
    let track = div()
        .h(px(6.0))
        .rounded_full()
        .bg(theme.bg_input)
        .border_1()
        .border_color(theme.border_glass)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(fill_ratio))
                .rounded_full()
                .bg(theme.accent),
        );

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .when(bar_width.is_none(), gpui::Styled::w_full)
        .child(match bar_width {
            Some(w) => track.w(px(w)).flex_shrink_0(),
            None => track.flex_1().min_w(px(80.0)),
        })
        .child(
            div()
                .flex_shrink_0()
                .w(px(34.0))
                .text_right()
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.accent)
                .child(format!("{pct}%")),
        )
}
