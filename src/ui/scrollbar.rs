use std::sync::Arc;

use gpui::{
    App, Bounds, Corners, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Position, ScrollHandle, Style, UniformListScrollHandle, Window, fill,
    point, px, size,
};
use parking_lot::Mutex;

use crate::ui::theme::Theme;

const SCROLLBAR_HIT_WIDTH: f32 = 12.0;
const TRACK_PAD_Y: f32 = 4.0;
const MIN_THUMB_HEIGHT: f32 = 32.0;

#[derive(Default)]
struct ScrollbarInner {
    hovered: bool,
    dragging: bool,
    drag_grab_offset_y: f32,
}

/// Persistent hover & drag state for a custom vertical scrollbar (zero render churn).
#[derive(Clone, Default)]
pub struct ScrollbarState(Arc<Mutex<ScrollbarInner>>);

/// Sleek, theme-aware custom vertical overlay scrollbar rendered directly as a GPUI `Element`.
/// - Reads live `ScrollHandle` offsets on every paint pass (works identically for `overflow_y_scroll()`
///   and `uniform_list()` via its `base_handle`, staying 100% synced without view re-renders).
/// - Automatically hides when content fits inside the viewport.
/// - Supports smooth thumb dragging, track click-to-jump, and hover expansion.
pub struct VerticalScrollbar {
    handle: ScrollHandle,
    state: ScrollbarState,
    theme: &'static Theme,
}

impl VerticalScrollbar {
    pub fn for_scroll_handle(
        handle: &ScrollHandle,
        state: &ScrollbarState,
        theme: &'static Theme,
    ) -> Self {
        Self {
            handle: handle.clone(),
            state: state.clone(),
            theme,
        }
    }

    pub fn for_uniform_list(
        handle: &UniformListScrollHandle,
        state: &ScrollbarState,
        theme: &'static Theme,
    ) -> Self {
        Self {
            handle: handle.0.borrow().base_handle.clone(),
            state: state.clone(),
            theme,
        }
    }

    fn metrics(&self) -> (f32, f32, f32) {
        let max_y = f32::from(self.handle.max_offset().y).max(0.0);
        let viewport_h = f32::from(self.handle.bounds().size.height).max(1.0);
        let scroll_y = (-f32::from(self.handle.offset().y)).clamp(0.0, max_y);
        (scroll_y, max_y, viewport_h)
    }
}

impl Element for VerticalScrollbar {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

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
        let mut style = Style {
            position: Position::Absolute,
            ..Default::default()
        };
        style.inset.top = px(0.0).into();
        style.inset.right = px(0.0).into();
        style.inset.bottom = px(0.0).into();
        style.size.width = px(SCROLLBAR_HIT_WIDTH).into();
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
        let (_scroll_y, max_y, _viewport_h) = self.metrics();
        if max_y <= 1.0 {
            let mut inner = self.state.0.lock();
            inner.hovered = false;
            inner.dragging = false;
            return None;
        }
        Some(window.insert_hitbox(bounds, HitboxBehavior::Normal))
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let Some(hitbox) = prepaint.clone() else {
            return;
        };

        let (scroll_y, max_y, viewport_h) = self.metrics();
        let track_h = (f32::from(bounds.size.height) - TRACK_PAD_Y * 2.0).max(0.0);
        if max_y <= 1.0 || track_h <= MIN_THUMB_HEIGHT {
            return;
        }

        let content_h = viewport_h + max_y;
        let thumb_h = ((viewport_h / content_h) * track_h).clamp(MIN_THUMB_HEIGHT, track_h);
        let scrollable_track = (track_h - thumb_h).max(1.0);
        let ratio = (scroll_y / max_y).clamp(0.0, 1.0);

        let bounds_x = f32::from(bounds.origin.x);
        let bounds_y = f32::from(bounds.origin.y);
        let bounds_w = f32::from(bounds.size.width);
        let thumb_y = bounds_y + TRACK_PAD_Y + ratio * scrollable_track;

        let (is_hovered, is_dragging) = {
            let inner = self.state.0.lock();
            (inner.hovered || hitbox.is_hovered(window), inner.dragging)
        };

        // Subtle pill track background on hover / drag
        if is_hovered || is_dragging {
            let track_bounds = Bounds::new(
                point(px(bounds_x + 2.0), px(bounds_y + TRACK_PAD_Y)),
                size(px((bounds_w - 4.0).max(4.0)), px(track_h)),
            );
            window.paint_quad(
                fill(track_bounds, self.theme.scrollbar_track_hover)
                    .corner_radii(Corners::all(px(4.0))),
            );
        }

        // Pill thumb (expands gently from 5px to 7px on hover/drag)
        let (thumb_w, right_inset, thumb_color) = if is_dragging {
            (7.0, 2.5, self.theme.scrollbar_thumb_active)
        } else if is_hovered {
            (7.0, 2.5, self.theme.scrollbar_thumb_hover)
        } else {
            (5.0, 3.0, self.theme.scrollbar_thumb)
        };

        let thumb_bounds = Bounds::new(
            point(px(bounds_x + bounds_w - thumb_w - right_inset), px(thumb_y)),
            size(px(thumb_w), px(thumb_h)),
        );
        window.paint_quad(
            fill(thumb_bounds, thumb_color).corner_radii(Corners::all(px(thumb_w * 0.5))),
        );

        // Register interactive mouse listeners (thumb drag, track jump, hover glow)
        let down_hitbox = hitbox.clone();
        let down_state = self.state.clone();
        let down_handle = self.handle.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            if !down_hitbox.is_hovered(window) {
                return;
            }

            let click_y = f32::from(event.position.y);
            let grab_offset = if click_y >= thumb_y && click_y <= thumb_y + thumb_h {
                click_y - thumb_y
            } else {
                // Track click: jump thumb center directly to click position
                let new_thumb_top =
                    (click_y - thumb_h * 0.5 - (bounds_y + TRACK_PAD_Y)).clamp(0.0, scrollable_track);
                let new_scroll_y = ((new_thumb_top / scrollable_track) * max_y).clamp(0.0, max_y);
                let x = down_handle.offset().x;
                down_handle.set_offset(point(x, px(-new_scroll_y)));
                thumb_h * 0.5
            };

            {
                let mut inner = down_state.0.lock();
                inner.dragging = true;
                inner.hovered = true;
                inner.drag_grab_offset_y = grab_offset;
            }
            cx.stop_propagation();
            window.refresh();
        });

        let move_hitbox = hitbox.clone();
        let move_state = self.state.clone();
        let move_handle = self.handle.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let (dragging, grab_offset, prev_hovered) = {
                let inner = move_state.0.lock();
                (inner.dragging, inner.drag_grab_offset_y, inner.hovered)
            };

            if dragging {
                let mouse_y = f32::from(event.position.y);
                let new_thumb_top =
                    (mouse_y - grab_offset - (bounds_y + TRACK_PAD_Y)).clamp(0.0, scrollable_track);
                let new_scroll_y = ((new_thumb_top / scrollable_track) * max_y).clamp(0.0, max_y);
                let x = move_handle.offset().x;
                move_handle.set_offset(point(x, px(-new_scroll_y)));
                window.refresh();
            } else {
                let now_hovered = move_hitbox.is_hovered(window);
                if now_hovered != prev_hovered {
                    move_state.0.lock().hovered = now_hovered;
                    window.refresh();
                }
            }
        });

        let up_hitbox = hitbox;
        let up_state = self.state.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            let was_dragging = {
                let mut inner = up_state.0.lock();
                if inner.dragging {
                    inner.dragging = false;
                    inner.hovered = up_hitbox.is_hovered(window);
                    true
                } else {
                    false
                }
            };
            if was_dragging {
                cx.stop_propagation();
                window.refresh();
            }
        });
    }
}
