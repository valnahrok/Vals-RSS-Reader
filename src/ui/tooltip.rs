use gpui::{
    App, Bounds, DispatchPhase, Element, ElementId, Entity, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, LayoutId, MouseDownEvent, MouseMoveEvent, Pixels, Position,
    SharedString, Style, Window, px,
};

use crate::ui::app::ValsRssApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooltipPlacement {
    /// Aligned cleanly below the icon (right edge flush with icon, snapped inside window).
    BottomRight,
    /// Aligned cleanly above the icon (for bottom-bar controls like the Refresh button).
    TopRight,
}

#[derive(Debug, Clone)]
pub struct ActiveTooltip {
    pub id: SharedString,
    pub text: SharedString,
    pub bounds: Bounds<Pixels>,
    pub placement: TooltipPlacement,
}

/// Invisible zero-layout probe placed inside a `.relative()` icon button to capture its exact
/// screen `Bounds<Pixels>` and drive root-level, element-anchored tooltips (never covering icons).
pub struct TooltipProbe {
    id: SharedString,
    text: SharedString,
    placement: TooltipPlacement,
    app: Entity<ValsRssApp>,
}

impl TooltipProbe {
    pub fn new(
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        placement: TooltipPlacement,
        app: Entity<ValsRssApp>,
    ) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            placement,
            app,
        }
    }
}

impl Element for TooltipProbe {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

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
        style.inset.left = px(0.0).into();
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
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let move_hitbox = hitbox.clone();
        let id = self.id.clone();
        let text = self.text.clone();
        let placement = self.placement;
        let app = self.app.clone();

        window.on_mouse_event(move |_event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let hovered = move_hitbox.is_hovered(window);
            let (is_current, bounds_changed) = {
                let state = app.read(cx);
                (
                    state.is_tooltip_hovered(&id),
                    state.tooltip_bounds_changed(&id, bounds),
                )
            };
            if hovered {
                if !is_current || bounds_changed {
                    app.update(cx, |this, cx| {
                        this.on_tooltip_hover_enter(&id, &text, bounds, placement, cx);
                    });
                }
            } else if is_current {
                app.update(cx, |this, cx| {
                    this.on_tooltip_hover_leave(&id, cx);
                });
            }
        });

        let down_hitbox = hitbox.clone();
        let down_id = self.id.clone();
        let down_app = self.app.clone();
        window.on_mouse_event(move |_event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            if down_hitbox.is_hovered(window) && down_app.read(cx).is_tooltip_hovered(&down_id) {
                down_app.update(cx, |this, cx| {
                    this.on_tooltip_hover_leave(&down_id, cx);
                });
            }
        });
    }
}
