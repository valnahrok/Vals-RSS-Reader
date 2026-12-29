use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    MouseDownEvent, Render, SharedString, Window, div, px, svg,
};

use crate::models::ThemeMode;
use crate::ui::theme::Theme;

#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Changed(String),
    Submit(String),
    Escape,
}

/// Native GPUI single-line text input supporting UTF-8 typing, cursor movement,
/// Ctrl+A/C/V/X clipboard editing, placeholder, and optional leading icon.
pub struct TextInput {
    focus_handle: FocusHandle,
    value: String,
    cursor_byte: usize,
    select_all: bool,
    placeholder: SharedString,
    leading_icon: Option<&'static str>,
    theme_mode: ThemeMode,
    disabled: bool,
    compact: bool,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        theme_mode: ThemeMode,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            value: String::new(),
            cursor_byte: 0,
            select_all: false,
            placeholder: placeholder.into(),
            leading_icon: None,
            theme_mode,
            disabled: false,
            compact: false,
        }
    }

    pub fn with_leading_icon(mut self, icon: &'static str) -> Self {
        self.leading_icon = Some(icon);
        self
    }

    pub fn with_compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn set_theme(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        if self.theme_mode != mode {
            self.theme_mode = mode;
            cx.notify();
        }
    }

    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = text.into();
        cx.notify();
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        if self.disabled != disabled {
            self.disabled = disabled;
            cx.notify();
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn set_value(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.value = text.into();
        self.cursor_byte = self.value.len();
        self.select_all = false;
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        if !self.value.is_empty() {
            self.select_all = true;
            self.cursor_byte = self.value.len();
            cx.notify();
        }
    }

    fn prev_char_boundary(&self, idx: usize) -> usize {
        if idx == 0 {
            return 0;
        }
        let mut i = idx.saturating_sub(1).min(self.value.len());
        while i > 0 && !self.value.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    fn next_char_boundary(&self, idx: usize) -> usize {
        if idx >= self.value.len() {
            return self.value.len();
        }
        let mut i = idx + 1;
        while i < self.value.len() && !self.value.is_char_boundary(i) {
            i += 1;
        }
        i
    }

    fn insert_str(&mut self, s: &str, cx: &mut Context<Self>) {
        if self.disabled || s.is_empty() {
            return;
        }
        // Strip newlines for single-line input
        let clean: String = s.chars().filter(|&c| c != '\r' && c != '\n').collect();
        if clean.is_empty() {
            return;
        }
        if self.select_all {
            self.value.clear();
            self.cursor_byte = 0;
            self.select_all = false;
        }
        self.cursor_byte = self.cursor_byte.min(self.value.len());
        self.value.insert_str(self.cursor_byte, &clean);
        self.cursor_byte += clean.len();
        let val = self.value.clone();
        cx.emit(TextInputEvent::Changed(val));
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }

        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;

        if ctrl {
            match ks.key.as_str() {
                "a" | "A" => {
                    if !self.value.is_empty() {
                        self.select_all = true;
                        self.cursor_byte = self.value.len();
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                "c" | "C" => {
                    if !self.value.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(self.value.clone()));
                    }
                    cx.stop_propagation();
                    return;
                }
                "x" | "X" => {
                    if !self.value.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(self.value.clone()));
                        self.value.clear();
                        self.cursor_byte = 0;
                        self.select_all = false;
                        cx.emit(TextInputEvent::Changed(String::new()));
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                "v" | "V" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        self.insert_str(&text, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        match ks.key.as_str() {
            "enter" => {
                let val = self.value.clone();
                cx.emit(TextInputEvent::Submit(val));
                cx.stop_propagation();
            }
            "escape" => {
                cx.emit(TextInputEvent::Escape);
                cx.stop_propagation();
            }
            "backspace" => {
                if self.select_all {
                    self.value.clear();
                    self.cursor_byte = 0;
                    self.select_all = false;
                    cx.emit(TextInputEvent::Changed(String::new()));
                    cx.notify();
                } else if self.cursor_byte > 0 {
                    let prev = self.prev_char_boundary(self.cursor_byte);
                    self.value.drain(prev..self.cursor_byte);
                    self.cursor_byte = prev;
                    let val = self.value.clone();
                    cx.emit(TextInputEvent::Changed(val));
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "delete" => {
                if self.select_all {
                    self.value.clear();
                    self.cursor_byte = 0;
                    self.select_all = false;
                    cx.emit(TextInputEvent::Changed(String::new()));
                    cx.notify();
                } else if self.cursor_byte < self.value.len() {
                    let next = self.next_char_boundary(self.cursor_byte);
                    self.value.drain(self.cursor_byte..next);
                    let val = self.value.clone();
                    cx.emit(TextInputEvent::Changed(val));
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "left" => {
                self.select_all = false;
                self.cursor_byte = self.prev_char_boundary(self.cursor_byte);
                cx.notify();
                cx.stop_propagation();
            }
            "right" => {
                self.select_all = false;
                self.cursor_byte = self.next_char_boundary(self.cursor_byte);
                cx.notify();
                cx.stop_propagation();
            }
            "home" => {
                self.select_all = false;
                self.cursor_byte = 0;
                cx.notify();
                cx.stop_propagation();
            }
            "end" => {
                self.select_all = false;
                self.cursor_byte = self.value.len();
                cx.notify();
                cx.stop_propagation();
            }
            _ => {
                if !ctrl && !ks.modifiers.alt {
                    if let Some(ch) = &ks.key_char {
                        if !ch.is_empty() && !ch.chars().all(|c| c.is_control()) {
                            self.insert_str(ch, cx);
                            cx.stop_propagation();
                        }
                    } else if ks.key == "space" {
                        self.insert_str(" ", cx);
                        cx.stop_propagation();
                    }
                }
            }
        }
    }

    fn handle_mouse_down(
        &mut self,
        _event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.disabled {
            self.focus_handle.focus(window, cx);
            self.select_all = false;
            self.cursor_byte = self.value.len();
            cx.notify();
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::from_mode(self.theme_mode);
        let is_focused = self.focus_handle.is_focused(window);

        let border_color = if is_focused {
            theme.accent_cyan
        } else {
            theme.border_glass
        };

        let height = if self.compact { px(30.0) } else { px(36.0) };
        let font_size = if self.compact { px(13.0) } else { px(13.5) };

        let cursor_pos = self.cursor_byte.min(self.value.len());
        let (before, after) = self.value.split_at(cursor_pos);

        div()
            .id("text-input")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .w_full()
            .h(height)
            .px(px(10.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .bg(theme.bg_input)
            .border_1()
            .border_color(border_color)
            .rounded(px(6.0))
            .cursor_text()
            .overflow_hidden()
            .when(self.disabled, |el| el.opacity(0.6))
            .when_some(self.leading_icon, |el, icon| {
                el.child(
                    svg()
                        .path(icon)
                        .size(px(14.0))
                        .text_color(theme.text_dim)
                        .flex_shrink_0(),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .text_size(font_size)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(if self.value.is_empty() {
                        div()
                            .flex()
                            .items_center()
                            .when(is_focused, |el| {
                                el.child(
                                    div()
                                        .w(px(1.5))
                                        .h(px(15.0))
                                        .bg(theme.accent_cyan)
                                        .mr(px(1.0)),
                                )
                            })
                            .child(
                                div()
                                    .text_color(theme.text_dim)
                                    .child(self.placeholder.clone()),
                            )
                            .into_any_element()
                    } else if self.select_all && is_focused {
                        div()
                            .px(px(2.0))
                            .rounded(px(3.0))
                            .bg(theme.active_badge_bg)
                            .text_color(theme.active_badge_text)
                            .child(self.value.clone())
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .items_center()
                            .text_color(theme.text_main)
                            .child(before.to_string())
                            .when(is_focused, |el| {
                                el.child(div().w(px(1.5)).h(px(15.0)).bg(theme.accent_cyan))
                            })
                            .child(after.to_string())
                            .into_any_element()
                    }),
            )
    }
}
