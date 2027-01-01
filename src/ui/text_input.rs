use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, Corners, DispatchPhase, Element, ElementId,
    Entity, EventEmitter, FocusHandle, Focusable, GlobalElementId, InspectorElementId,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Render, ShapedLine, SharedString, Style, TextAlign, TextRun, Window, div, fill, point, px,
    size, svg,
};

use crate::models::ThemeMode;
use crate::ui::theme::Theme;

#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Changed(String),
    Submit(String),
    Escape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    Word,
    Punct,
}

fn classify_char(ch: char) -> CharClass {
    if ch.is_whitespace() {
        CharClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

fn clamp_to_char_boundary(text: &str, idx: usize) -> usize {
    let mut i = idx.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn prev_char_boundary(text: &str, idx: usize) -> usize {
    let idx = clamp_to_char_boundary(text, idx);
    if idx == 0 {
        return 0;
    }
    let mut i = idx - 1;
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_char_boundary(text: &str, idx: usize) -> usize {
    let idx = clamp_to_char_boundary(text, idx);
    if idx >= text.len() {
        return text.len();
    }
    let mut i = idx + 1;
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// Computes the byte index of the previous word/segment boundary (Ctrl+Left / Ctrl+Backspace).
fn prev_word_boundary(text: &str, idx: usize) -> usize {
    let mut i = clamp_to_char_boundary(text, idx);
    // 1. Skip any whitespace immediately before the cursor
    while i > 0 {
        let prev = prev_char_boundary(text, i);
        let ch = text[prev..i].chars().next().unwrap_or(' ');
        if classify_char(ch) != CharClass::Whitespace {
            break;
        }
        i = prev;
    }
    if i == 0 {
        return 0;
    }
    // 2. Skip contiguous characters of the same class (Word or Punct)
    let first_prev = prev_char_boundary(text, i);
    let target_class = classify_char(text[first_prev..i].chars().next().unwrap_or(' '));
    i = first_prev;
    while i > 0 {
        let prev = prev_char_boundary(text, i);
        let ch = text[prev..i].chars().next().unwrap_or(' ');
        if classify_char(ch) != target_class {
            break;
        }
        i = prev;
    }
    i
}

/// Computes the byte index of the next word/segment boundary (Ctrl+Right / Ctrl+Delete).
fn next_word_boundary(text: &str, idx: usize) -> usize {
    let mut i = clamp_to_char_boundary(text, idx);
    if i >= text.len() {
        return text.len();
    }
    let first_ch = text[i..].chars().next().unwrap_or(' ');
    let start_class = classify_char(first_ch);

    // 1. Skip contiguous characters of the starting class
    while i < text.len() {
        let ch = text[i..].chars().next().unwrap_or(' ');
        if classify_char(ch) != start_class {
            break;
        }
        i = next_char_boundary(text, i);
    }

    // 2. If we started on non-whitespace, also skip trailing whitespace (Windows standard Ctrl+Right)
    if start_class != CharClass::Whitespace {
        while i < text.len() {
            let ch = text[i..].chars().next().unwrap_or(' ');
            if classify_char(ch) != CharClass::Whitespace {
                break;
            }
            i = next_char_boundary(text, i);
        }
    }
    i
}

/// Returns the byte range of the word/token under `idx` for double-click selection.
fn word_range_at(text: &str, idx: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let idx = clamp_to_char_boundary(text, idx);
    let probe_start = if idx < text.len() {
        idx
    } else {
        prev_char_boundary(text, idx)
    };
    let target_class = classify_char(text[probe_start..].chars().next().unwrap_or(' '));

    let mut start = probe_start;
    while start > 0 {
        let prev = prev_char_boundary(text, start);
        let ch = text[prev..start].chars().next().unwrap_or(' ');
        if classify_char(ch) != target_class {
            break;
        }
        start = prev;
    }

    let mut end = next_char_boundary(text, probe_start);
    while end < text.len() {
        let ch = text[end..].chars().next().unwrap_or(' ');
        if classify_char(ch) != target_class {
            break;
        }
        end = next_char_boundary(text, end);
    }

    start..end
}

#[derive(Default)]
struct TextLayoutState {
    shaped_line: Option<ShapedLine>,
    bounds: Bounds<Pixels>,
    scroll_offset_x: f32,
}

/// Native GPUI single-line text input supporting UTF-8 typing, mouse click/drag selection,
/// double-click word selection, triple-click line selection, Shift+Arrow / Ctrl+Arrow word
/// navigation, Ctrl+Backspace/Delete word deletion, Ctrl+A/C/V/X clipboard editing, and
/// automatic horizontal scrolling for long URLs.
pub struct TextInput {
    focus_handle: FocusHandle,
    value: String,
    cursor_byte: usize,
    anchor_byte: usize,
    is_dragging: bool,
    placeholder: SharedString,
    leading_icon: Option<&'static str>,
    theme_mode: ThemeMode,
    disabled: bool,
    compact: bool,
    layout_state: Rc<RefCell<TextLayoutState>>,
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
            anchor_byte: 0,
            is_dragging: false,
            placeholder: placeholder.into(),
            leading_icon: None,
            theme_mode,
            disabled: false,
            compact: false,
            layout_state: Rc::new(RefCell::new(TextLayoutState::default())),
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
            if disabled {
                self.is_dragging = false;
            }
            cx.notify();
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn set_value(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.value = text.into();
        self.cursor_byte = self.value.len();
        self.anchor_byte = self.value.len();
        self.is_dragging = false;
        self.layout_state.borrow_mut().scroll_offset_x = 0.0;
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.anchor_byte = 0;
        self.cursor_byte = self.value.len();
        self.is_dragging = false;
        cx.notify();
    }

    fn selected_range(&self) -> Option<Range<usize>> {
        let a = clamp_to_char_boundary(&self.value, self.anchor_byte);
        let b = clamp_to_char_boundary(&self.value, self.cursor_byte);
        if a == b {
            None
        } else {
            Some(a.min(b)..a.max(b))
        }
    }

    fn move_cursor(&mut self, new_pos: usize, keep_anchor: bool) {
        let clamped = clamp_to_char_boundary(&self.value, new_pos);
        self.cursor_byte = clamped;
        if !keep_anchor {
            self.anchor_byte = clamped;
        }
    }

    fn delete_selected_range(&mut self) -> bool {
        let Some(range) = self.selected_range() else {
            return false;
        };
        self.value.drain(range.clone());
        self.cursor_byte = range.start;
        self.anchor_byte = range.start;
        true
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
        self.delete_selected_range();
        let pos = clamp_to_char_boundary(&self.value, self.cursor_byte);
        self.value.insert_str(pos, &clean);
        let new_pos = pos + clean.len();
        self.cursor_byte = new_pos;
        self.anchor_byte = new_pos;
        let val = self.value.clone();
        cx.emit(TextInputEvent::Changed(val));
        cx.notify();
    }

    fn index_for_mouse_x(&self, position_x: Pixels) -> usize {
        if self.value.is_empty() {
            return 0;
        }
        let state = self.layout_state.borrow();
        let Some(shaped) = state.shaped_line.as_ref() else {
            return self.value.len();
        };
        let local_x = position_x - state.bounds.origin.x + px(state.scroll_offset_x);
        if local_x <= px(0.0) {
            return 0;
        }
        clamp_to_char_boundary(&self.value, shaped.closest_index_for_x(local_x))
    }

    fn handle_drag_move(&mut self, position_x: Pixels, cx: &mut Context<Self>) {
        if !self.is_dragging || self.disabled {
            return;
        }
        let idx = self.index_for_mouse_x(position_x);
        if idx != self.cursor_byte {
            self.cursor_byte = idx;
            cx.notify();
        }
    }

    fn handle_drag_end(&mut self) {
        self.is_dragging = false;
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
        let shift = ks.modifiers.shift;

        if ctrl {
            match ks.key.as_str() {
                "a" | "A" => {
                    self.select_all(cx);
                    cx.stop_propagation();
                    return;
                }
                "c" | "C" => {
                    if let Some(range) = self.selected_range() {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            self.value[range].to_string(),
                        ));
                    }
                    cx.stop_propagation();
                    return;
                }
                "x" | "X" => {
                    if let Some(range) = self.selected_range() {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            self.value[range.clone()].to_string(),
                        ));
                        self.value.drain(range.clone());
                        self.cursor_byte = range.start;
                        self.anchor_byte = range.start;
                        let val = self.value.clone();
                        cx.emit(TextInputEvent::Changed(val));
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
                let changed = if self.delete_selected_range() {
                    true
                } else if self.cursor_byte > 0 {
                    let target = if ctrl {
                        prev_word_boundary(&self.value, self.cursor_byte)
                    } else {
                        prev_char_boundary(&self.value, self.cursor_byte)
                    };
                    self.value.drain(target..self.cursor_byte);
                    self.cursor_byte = target;
                    self.anchor_byte = target;
                    true
                } else {
                    false
                };
                if changed {
                    let val = self.value.clone();
                    cx.emit(TextInputEvent::Changed(val));
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "delete" => {
                let changed = if self.delete_selected_range() {
                    true
                } else if self.cursor_byte < self.value.len() {
                    let target = if ctrl {
                        next_word_boundary(&self.value, self.cursor_byte)
                    } else {
                        next_char_boundary(&self.value, self.cursor_byte)
                    };
                    self.value.drain(self.cursor_byte..target);
                    self.anchor_byte = self.cursor_byte;
                    true
                } else {
                    false
                };
                if changed {
                    let val = self.value.clone();
                    cx.emit(TextInputEvent::Changed(val));
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "left" => {
                if !shift && !ctrl && let Some(range) = self.selected_range() {
                    self.move_cursor(range.start, false);
                } else {
                    let target = if ctrl {
                        prev_word_boundary(&self.value, self.cursor_byte)
                    } else {
                        prev_char_boundary(&self.value, self.cursor_byte)
                    };
                    self.move_cursor(target, shift);
                }
                cx.notify();
                cx.stop_propagation();
            }
            "right" => {
                if !shift && !ctrl && let Some(range) = self.selected_range() {
                    self.move_cursor(range.end, false);
                } else {
                    let target = if ctrl {
                        next_word_boundary(&self.value, self.cursor_byte)
                    } else {
                        next_char_boundary(&self.value, self.cursor_byte)
                    };
                    self.move_cursor(target, shift);
                }
                cx.notify();
                cx.stop_propagation();
            }
            "home" => {
                self.move_cursor(0, shift);
                cx.notify();
                cx.stop_propagation();
            }
            "end" => {
                let len = self.value.len();
                self.move_cursor(len, shift);
                cx.notify();
                cx.stop_propagation();
            }
            _ => {
                if !ctrl && !ks.modifiers.alt {
                    if let Some(ch) = &ks.key_char {
                        if !ch.is_empty() && !ch.chars().all(char::is_control) {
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
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        self.focus_handle.focus(window, cx);
        let idx = self.index_for_mouse_x(event.position.x);

        match event.click_count {
            0 | 1 => {
                self.move_cursor(idx, event.modifiers.shift);
                self.is_dragging = true;
            }
            2 => {
                let range = word_range_at(&self.value, idx);
                self.anchor_byte = range.start;
                self.cursor_byte = range.end;
                self.is_dragging = false;
            }
            _ => {
                self.anchor_byte = 0;
                self.cursor_byte = self.value.len();
                self.is_dragging = false;
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}

struct TextFieldElement {
    entity: Entity<TextInput>,
    value: SharedString,
    placeholder: SharedString,
    cursor_byte: usize,
    selection: Option<Range<usize>>,
    is_focused: bool,
    is_disabled: bool,
    is_dragging: bool,
    font_size: Pixels,
    theme: &'static Theme,
    layout_state: Rc<RefCell<TextLayoutState>>,
}

struct TextFieldPrepaint {
    shaped: ShapedLine,
    scroll_offset_x: f32,
    is_empty: bool,
}

impl Element for TextFieldElement {
    type RequestLayoutState = ();
    type PrepaintState = TextFieldPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.0).into();
        style.size.height = gpui::relative(1.0).into();
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let font = window.text_style().font();
        let is_empty = self.value.is_empty();

        let (display_text, runs) = if is_empty {
            let run = TextRun {
                len: self.placeholder.len(),
                font,
                color: self.theme.text_dim,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            (self.placeholder.clone(), vec![run])
        } else if self.is_focused
            && let Some(sel) = &self.selection
        {
            let mut runs = Vec::with_capacity(3);
            if sel.start > 0 {
                runs.push(TextRun {
                    len: sel.start,
                    font: font.clone(),
                    color: self.theme.text_main,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                });
            }
            runs.push(TextRun {
                len: sel.end - sel.start,
                font: font.clone(),
                color: self.theme.active_badge_text,
                background_color: None,
                underline: None,
                strikethrough: None,
            });
            if sel.end < self.value.len() {
                runs.push(TextRun {
                    len: self.value.len() - sel.end,
                    font,
                    color: self.theme.text_main,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                });
            }
            (self.value.clone(), runs)
        } else {
            let run = TextRun {
                len: self.value.len(),
                font,
                color: self.theme.text_main,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            (self.value.clone(), vec![run])
        };

        let shaped = window
            .text_system()
            .shape_line(display_text, self.font_size, &runs, None);

        // Keep the active caret scrolled inside the visible field viewport
        let mut state = self.layout_state.borrow_mut();
        let viewport_w = f32::from(bounds.size.width).max(1.0);
        let mut scroll_x = if is_empty { 0.0 } else { state.scroll_offset_x };

        if !is_empty {
            let caret_x = f32::from(shaped.x_for_index(self.cursor_byte));
            let text_w = f32::from(shaped.width());
            let max_scroll = (text_w - viewport_w + 4.0).max(0.0);

            if caret_x < scroll_x {
                scroll_x = caret_x;
            } else if caret_x > scroll_x + viewport_w - 2.0 {
                scroll_x = caret_x - (viewport_w - 2.0);
            }
            scroll_x = scroll_x.clamp(0.0, max_scroll);
        }

        state.bounds = bounds;
        state.scroll_offset_x = scroll_x;
        state.shaped_line = (!is_empty).then(|| shaped.clone());

        TextFieldPrepaint {
            shaped,
            scroll_offset_x: scroll_x,
            is_empty,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let line_height = px((f32::from(self.font_size) * 1.35).round());
        let text_y = bounds.origin.y + (bounds.size.height - line_height) * 0.5;
        let text_origin = point(bounds.origin.x - px(prepaint.scroll_offset_x), text_y);

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            // 1. Selection highlight quad behind text
            if self.is_focused
                && !prepaint.is_empty
                && let Some(sel) = &self.selection
            {
                let x0 = f32::from(prepaint.shaped.x_for_index(sel.start))
                    - prepaint.scroll_offset_x;
                let x1 =
                    f32::from(prepaint.shaped.x_for_index(sel.end)) - prepaint.scroll_offset_x;
                let sel_w = (x1 - x0).max(2.0);
                let sel_bounds = Bounds::new(
                    point(bounds.origin.x + px(x0), text_y),
                    size(px(sel_w), line_height),
                );
                window.paint_quad(
                    fill(sel_bounds, self.theme.active_badge_bg)
                        .corner_radii(Corners::all(px(3.0))),
                );
            }

            // 2. Shaped text or placeholder
            let _ = prepaint.shaped.paint(
                text_origin,
                line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );

            // 3. Crisp text caret when focused and interactive
            if self.is_focused && !self.is_disabled {
                let caret_x = if prepaint.is_empty {
                    0.0
                } else {
                    f32::from(prepaint.shaped.x_for_index(self.cursor_byte))
                        - prepaint.scroll_offset_x
                };
                let caret_h = px(15.0);
                let caret_y = bounds.origin.y + (bounds.size.height - caret_h) * 0.5;
                let caret_bounds = Bounds::new(
                    point(bounds.origin.x + px(caret_x), caret_y),
                    size(px(1.5), caret_h),
                );
                window.paint_quad(fill(caret_bounds, self.theme.accent));
            }
        });

        // 4. Global mouse move & release listeners while drag-selecting (works outside field bounds)
        if self.is_dragging {
            let move_entity = self.entity.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                move_entity.update(cx, |this, cx| {
                    this.handle_drag_move(event.position.x, cx);
                });
            });

            let up_entity = self.entity.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                    return;
                }
                up_entity.update(cx, |this, _| {
                    this.handle_drag_end();
                });
            });
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_mode(self.theme_mode);
        let is_focused = self.focus_handle.is_focused(window);
        if !is_focused && self.is_dragging {
            self.is_dragging = false;
        }

        let border_color = if is_focused {
            theme.accent
        } else {
            theme.border_glass
        };

        let height = if self.compact { px(30.0) } else { px(36.0) };
        let font_size = if self.compact { px(13.0) } else { px(13.5) };
        let cursor_pos = clamp_to_char_boundary(&self.value, self.cursor_byte);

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
                    .h_full()
                    .text_size(font_size)
                    .overflow_hidden()
                    .child(TextFieldElement {
                        entity: cx.entity(),
                        value: SharedString::from(self.value.clone()),
                        placeholder: self.placeholder.clone(),
                        cursor_byte: cursor_pos,
                        selection: self.selected_range(),
                        is_focused,
                        is_disabled: self.disabled,
                        is_dragging: self.is_dragging,
                        font_size,
                        theme,
                        layout_state: Rc::clone(&self.layout_state),
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_utf8_char_boundaries() {
        let s = "Äpfel & Öl";
        let end = s.len();
        let p1 = prev_char_boundary(s, end);
        assert_eq!(&s[p1..end], "l");
        let p2 = prev_char_boundary(s, p1);
        assert_eq!(&s[p2..p1], "Ö");
        assert_eq!(next_char_boundary(s, 0), "Ä".len());
    }

    #[test]
    fn test_word_navigation_prose_and_url() {
        let prose = "Hallo Welt Rust";
        assert_eq!(next_word_boundary(prose, 0), 6); // "Welt"
        assert_eq!(next_word_boundary(prose, 6), 11); // "Rust"
        assert_eq!(next_word_boundary(prose, 11), prose.len());
        assert_eq!(prev_word_boundary(prose, prose.len()), 11);
        assert_eq!(prev_word_boundary(prose, 11), 6);
        assert_eq!(prev_word_boundary(prose, 6), 0);

        let url = "https://blog.rust-lang.org/feed.xml";
        let after_https = next_word_boundary(url, 0);
        assert_eq!(&url[..after_https], "https");
        let after_sep = next_word_boundary(url, after_https);
        assert_eq!(&url[after_https..after_sep], "://");
        let after_blog = next_word_boundary(url, after_sep);
        assert_eq!(&url[after_sep..after_blog], "blog");

        let back_xml = prev_word_boundary(url, url.len());
        assert_eq!(&url[back_xml..], "xml");
    }

    #[test]
    fn test_double_click_word_range() {
        let s = "https://example.com/news";
        let r_example = word_range_at(s, 10); // inside "example"
        assert_eq!(&s[r_example], "example");

        let r_sep = word_range_at(s, 6); // inside "://"
        assert_eq!(&s[r_sep], "://");

        let r_end = word_range_at(s, s.len()); // at end -> "news"
        assert_eq!(&s[r_end], "news");
    }
}
