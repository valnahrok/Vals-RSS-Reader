use gpui::{
    App, Bounds, DispatchPhase, Element, ElementId, Entity, GlobalElementId, Hitbox,
    HitboxBehavior, Hsla, InspectorElementId, LayoutId, MouseDownEvent, MouseMoveEvent, Pixels,
    Position, Rgba, SharedString, Style, Window, px, rgba,
};

use crate::models::ThemeMode;
use crate::ui::app::ValsRssApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooltipPlacement {
    /// Aligned cleanly below the icon (right edge flush with icon, snapped inside window).
    BottomRight,
    /// Aligned cleanly above the icon (for bottom-bar controls like the Settings gear).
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

/// Helper to construct an opaque color from 24-bit RGB hex (e.g. `0x080a0f`).
#[inline]
pub fn hex(rgb: u32) -> Hsla {
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

/// Helper to construct a color with alpha from 24-bit RGB hex + alpha `0.0..=1.0`.
#[inline]
pub fn hexa(rgb: u32, alpha: f32) -> Hsla {
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a: alpha,
    }
    .into()
}

/// Complete color palette for the Light Classic, Sepia Warm, Dark Slate, and Dark Warm themes.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    // Core surfaces
    pub bg_dark: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_list: Hsla,
    pub bg_card: Hsla,
    pub bg_card_hover: Hsla,
    pub bg_card_active: Hsla,
    pub border_card_active: Hsla,
    pub bg_input: Hsla,
    pub border_glass: Hsla,

    // Accents
    pub accent_cyan: Hsla,
    pub star_gold: Hsla,
    pub star_hover_bg: Hsla,
    pub danger: Hsla,
    pub danger_bg: Hsla,
    pub danger_border: Hsla,

    // Typography
    pub text_main: Hsla,
    pub text_muted: Hsla,
    pub text_dim: Hsla,
    pub reader_text: Hsla,
    pub reader_bold: Hsla,

    // Sidebar items & buttons
    pub bg_sidebar_hover: Hsla,
    pub bg_active_item: Hsla,
    pub border_active_item: Hsla,
    pub active_badge_bg: Hsla,
    pub active_badge_border: Hsla,
    pub active_badge_text: Hsla,
    pub sidebar_footer_bg: Hsla,

    // Refresh & Add Feed buttons
    pub refresh_bg: Hsla,
    pub refresh_hover_bg: Hsla,
    pub refresh_border: Hsla,
    pub refresh_text: Hsla,

    pub add_feed_bg: Hsla,
    pub add_feed_hover_bg: Hsla,
    pub add_feed_border: Hsla,
    pub add_feed_text: Hsla,
    pub add_feed_hover_text: Hsla,

    // Tabs (Article list + Settings modal)
    pub tabs_bg: Hsla,
    pub tab_active_bg: Hsla,
    pub tab_active_border: Hsla,
    pub tab_active_text: Hsla,

    // Modals, switches, dropdowns, badges
    pub modal_backdrop: Hsla,
    pub modal_bg: Hsla,
    pub modal_footer_bg: Hsla,
    pub switch_active_bg: Hsla,
    pub folder_badge_bg: Hsla,
    pub folder_badge_border: Hsla,
    pub folder_badge_text: Hsla,
    pub code_bg: Hsla,
    pub quote_bg: Hsla,

    // Floating toast & tooltip
    pub toast_bg: Hsla,
    pub toast_border: Hsla,
    pub tooltip_bg: Hsla,
    pub tooltip_border: Hsla,

    // Custom overlay scrollbars
    pub scrollbar_track_hover: Hsla,
    pub scrollbar_thumb: Hsla,
    pub scrollbar_thumb_hover: Hsla,
    pub scrollbar_thumb_active: Hsla,
}

impl Theme {
    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Sepia => Self::sepia(),
            ThemeMode::DarkSlate => Self::dark_slate(),
            ThemeMode::DarkWarm => Self::dark_warm(),
        }
    }

    /// Warm charcoal-espresso night-reader theme with gentle amber-gold accents and zero blue glare.
    pub fn dark_warm() -> Self {
        Self {
            bg_dark: hex(0x171412),
            bg_sidebar: hex(0x110f0d),
            bg_list: hex(0x141210),
            bg_card: hex(0x1e1a17),
            bg_card_hover: hex(0x27221d),
            bg_card_active: hex(0x1e1a17),
            border_card_active: hex(0xd99b4e),
            bg_input: hex(0x1c1815),
            border_glass: hexa(0xf5e6d3, 0.085),

            accent_cyan: hex(0xd99b4e),
            star_gold: hex(0xeab308),
            star_hover_bg: hexa(0xeab308, 0.28),
            danger: hex(0xe05246),
            danger_bg: hexa(0xe05246, 0.14),
            danger_border: hexa(0xe05246, 0.35),

            text_main: hex(0xede6dc),
            text_muted: hex(0xa3978a),
            text_dim: hex(0x746a60),
            reader_text: hex(0xc6bdb0),
            reader_bold: hex(0xebe2d5),

            bg_sidebar_hover: hexa(0xf5e6d3, 0.065),
            bg_active_item: hexa(0xd99b4e, 0.075),
            border_active_item: hexa(0xd99b4e, 0.44),
            active_badge_bg: hexa(0xd99b4e, 0.18),
            active_badge_border: hexa(0xd99b4e, 0.40),
            active_badge_text: hex(0xf0d2a8),
            sidebar_footer_bg: hexa(0x000000, 0.18),

            refresh_bg: hexa(0xd99b4e, 0.10),
            refresh_hover_bg: hexa(0xd99b4e, 0.19),
            refresh_border: hexa(0xd99b4e, 0.30),
            refresh_text: hex(0xe2a85c),

            add_feed_bg: hexa(0xd99b4e, 0.10),
            add_feed_hover_bg: hexa(0xd99b4e, 0.19),
            add_feed_border: hexa(0xd99b4e, 0.30),
            add_feed_text: hex(0xe2a85c),
            add_feed_hover_text: hex(0xe2a85c),

            tabs_bg: hex(0x110f0d),
            tab_active_bg: hexa(0xd99b4e, 0.14),
            tab_active_border: hexa(0xd99b4e, 0.36),
            tab_active_text: hex(0xe5ad64),

            modal_backdrop: rgba(0x090706c0).into(),
            modal_bg: hex(0x1b1714),
            modal_footer_bg: hex(0x14110f),
            switch_active_bg: hexa(0xd99b4e, 0.24),
            folder_badge_bg: hexa(0xd99b4e, 0.12),
            folder_badge_border: hexa(0xd99b4e, 0.28),
            folder_badge_text: hex(0xe2a85c),
            code_bg: hexa(0x000000, 0.36),
            quote_bg: hexa(0xf5e6d3, 0.035),

            toast_bg: hexa(0x14110f, 0.96),
            toast_border: hexa(0xd99b4e, 0.45),
            tooltip_bg: hexa(0x161310, 0.97),
            tooltip_border: hexa(0xd99b4e, 0.45),

            scrollbar_track_hover: hexa(0xf5e6d3, 0.04),
            scrollbar_thumb: hexa(0xa3978a, 0.26),
            scrollbar_thumb_hover: hexa(0xd99b4e, 0.56),
            scrollbar_thumb_active: hexa(0xd99b4e, 0.84),
        }
    }

    pub fn light() -> Self {
        Self {
            bg_dark: hex(0xf8fafc),
            bg_sidebar: hex(0xffffff),
            bg_list: hex(0xf8fafc),
            bg_card: hex(0xffffff),
            bg_card_hover: hex(0xf1f5f9),
            bg_card_active: hex(0xffffff),
            border_card_active: hex(0x0ea5e9),
            bg_input: hex(0xf1f5f9),
            border_glass: hexa(0x000000, 0.10),

            accent_cyan: hex(0x0284c7),
            star_gold: hex(0xeab308),
            star_hover_bg: hexa(0xeab308, 0.26),
            danger: hex(0xef4444),
            danger_bg: hexa(0xef4444, 0.10),
            danger_border: hexa(0xef4444, 0.30),

            text_main: hex(0x0f172a),
            text_muted: hex(0x475569),
            text_dim: hex(0x64748b),
            reader_text: hex(0x334155),
            reader_bold: hex(0x020617),

            bg_sidebar_hover: hex(0xe2e8f0),
            bg_active_item: hexa(0x0ea5e9, 0.065),
            border_active_item: hexa(0x0ea5e9, 0.45),
            active_badge_bg: hexa(0x0284c7, 0.14),
            active_badge_border: hexa(0x0284c7, 0.30),
            active_badge_text: hex(0x075985),
            sidebar_footer_bg: hex(0xf1f5f9),

            refresh_bg: hexa(0x0ea5e9, 0.10),
            refresh_hover_bg: hexa(0x0ea5e9, 0.20),
            refresh_border: hexa(0x0ea5e9, 0.32),
            refresh_text: hex(0x0284c7),

            add_feed_bg: hexa(0x0ea5e9, 0.10),
            add_feed_hover_bg: hexa(0x0ea5e9, 0.20),
            add_feed_border: hexa(0x0ea5e9, 0.32),
            add_feed_text: hex(0x0284c7),
            add_feed_hover_text: hex(0x0284c7),

            tabs_bg: hex(0xe2e8f0),
            tab_active_bg: hex(0xffffff),
            tab_active_border: hexa(0x0ea5e9, 0.40),
            tab_active_text: hex(0x0284c7),

            modal_backdrop: rgba(0x0f172a70).into(),
            modal_bg: hex(0xffffff),
            modal_footer_bg: hex(0xf1f5f9),
            switch_active_bg: hexa(0x0ea5e9, 0.22),
            folder_badge_bg: hexa(0x0ea5e9, 0.12),
            folder_badge_border: hexa(0x0ea5e9, 0.30),
            folder_badge_text: hex(0x0284c7),
            code_bg: hex(0xf1f5f9),
            quote_bg: hex(0xf1f5f9),

            toast_bg: hexa(0xffffff, 0.96),
            toast_border: hexa(0x0ea5e9, 0.45),
            tooltip_bg: hexa(0xffffff, 0.98),
            tooltip_border: hexa(0x0ea5e9, 0.45),

            scrollbar_track_hover: hexa(0x0f172a, 0.045),
            scrollbar_thumb: hexa(0x64748b, 0.28),
            scrollbar_thumb_hover: hexa(0x0284c7, 0.52),
            scrollbar_thumb_active: hexa(0x0284c7, 0.78),
        }
    }

    pub fn dark_slate() -> Self {
        Self {
            bg_dark: hex(0x202024),
            bg_sidebar: hex(0x16161a),
            bg_list: hex(0x1a1a1f),
            bg_card: hex(0x26262b),
            bg_card_hover: hex(0x2d2d33),
            bg_card_active: hex(0x323238),
            border_card_active: hex(0x0ea5e9),
            bg_input: hex(0x1a1a1f),
            border_glass: hex(0x2a2a2f),

            accent_cyan: hex(0x38bdf8),
            star_gold: hex(0xffd214),
            star_hover_bg: hexa(0xffd214, 0.30),
            danger: hex(0xef4444),
            danger_bg: hexa(0xef4444, 0.14),
            danger_border: hexa(0xef4444, 0.35),

            text_main: hex(0xe4e4eb),
            text_muted: hex(0xa0a0a5),
            text_dim: hex(0x6e6e73),
            reader_text: hex(0xbcbcc4),
            reader_bold: hex(0xe4e4eb),

            bg_sidebar_hover: hexa(0xffffff, 0.075),
            bg_active_item: hexa(0x0ea5e9, 0.08),
            border_active_item: hexa(0x0ea5e9, 0.50),
            active_badge_bg: hexa(0x38a3d8, 0.22),
            active_badge_border: hexa(0x38a3d8, 0.44),
            active_badge_text: hex(0xb8e2f8),
            sidebar_footer_bg: hexa(0x000000, 0.16),

            refresh_bg: hexa(0x0ea5e9, 0.09),
            refresh_hover_bg: hexa(0x0ea5e9, 0.18),
            refresh_border: hexa(0x0ea5e9, 0.28),
            refresh_text: hex(0x38bdf8),

            add_feed_bg: hexa(0x0ea5e9, 0.09),
            add_feed_hover_bg: hexa(0x0ea5e9, 0.18),
            add_feed_border: hexa(0x0ea5e9, 0.28),
            add_feed_text: hex(0x38bdf8),
            add_feed_hover_text: hex(0x38bdf8),

            tabs_bg: hex(0x16161a),
            tab_active_bg: hexa(0x0ea5e9, 0.14),
            tab_active_border: hexa(0x0ea5e9, 0.35),
            tab_active_text: hex(0x38bdf8),

            modal_backdrop: rgba(0x08080cb8).into(),
            modal_bg: hex(0x222227),
            modal_footer_bg: hex(0x19191e),
            switch_active_bg: hexa(0x0ea5e9, 0.24),
            folder_badge_bg: hexa(0x0ea5e9, 0.12),
            folder_badge_border: hexa(0x0ea5e9, 0.28),
            folder_badge_text: hex(0x38bdf8),
            code_bg: hexa(0x000000, 0.38),
            quote_bg: hexa(0xffffff, 0.04),

            toast_bg: hexa(0x16161a, 0.94),
            toast_border: hexa(0x0ea5e9, 0.45),
            tooltip_bg: hexa(0x1a1a1f, 0.96),
            tooltip_border: hexa(0x0ea5e9, 0.45),

            scrollbar_track_hover: hexa(0xffffff, 0.04),
            scrollbar_thumb: hexa(0xa0a0a5, 0.26),
            scrollbar_thumb_hover: hexa(0x38a3d8, 0.58),
            scrollbar_thumb_active: hexa(0x38a3d8, 0.85),
        }
    }

    pub fn sepia() -> Self {
        Self {
            bg_dark: hex(0xf5eedc),
            bg_sidebar: hex(0xece2ca),
            bg_list: hex(0xf1e8d2),
            bg_card: hex(0xfaf4e6),
            bg_card_hover: hex(0xefe6d0),
            bg_card_active: hex(0xfaf4e6),
            border_card_active: hex(0xb45309),
            bg_input: hex(0xebe1c9),
            border_glass: hexa(0x5c4024, 0.14),

            accent_cyan: hex(0xb45309),
            star_gold: hex(0xca8a04),
            star_hover_bg: hexa(0xca8a04, 0.24),
            danger: hex(0xc23b2b),
            danger_bg: hexa(0xc23b2b, 0.10),
            danger_border: hexa(0xc23b2b, 0.30),

            text_main: hex(0x2c2218),
            text_muted: hex(0x61513e),
            text_dim: hex(0x8a7760),
            reader_text: hex(0x463829),
            reader_bold: hex(0x1c140c),

            bg_sidebar_hover: hex(0xdfd1b2),
            bg_active_item: hexa(0xb45309, 0.08),
            border_active_item: hexa(0xb45309, 0.42),
            active_badge_bg: hexa(0xb45309, 0.14),
            active_badge_border: hexa(0xb45309, 0.30),
            active_badge_text: hex(0x78350f),
            sidebar_footer_bg: hex(0xe4d8bc),

            refresh_bg: hexa(0xb45309, 0.10),
            refresh_hover_bg: hexa(0xb45309, 0.20),
            refresh_border: hexa(0xb45309, 0.32),
            refresh_text: hex(0x92400e),

            add_feed_bg: hexa(0xb45309, 0.10),
            add_feed_hover_bg: hexa(0xb45309, 0.20),
            add_feed_border: hexa(0xb45309, 0.32),
            add_feed_text: hex(0x92400e),
            add_feed_hover_text: hex(0x92400e),

            tabs_bg: hex(0xe4d9be),
            tab_active_bg: hex(0xfaf4e6),
            tab_active_border: hexa(0xb45309, 0.40),
            tab_active_text: hex(0x92400e),

            modal_backdrop: rgba(0x2c221878).into(),
            modal_bg: hex(0xf7f0df),
            modal_footer_bg: hex(0xece2ca),
            switch_active_bg: hexa(0xb45309, 0.22),
            folder_badge_bg: hexa(0xb45309, 0.10),
            folder_badge_border: hexa(0xb45309, 0.28),
            folder_badge_text: hex(0x92400e),
            code_bg: hex(0xe9dfc7),
            quote_bg: hex(0xeee4cd),

            toast_bg: hexa(0xfaf4e6, 0.97),
            toast_border: hexa(0xb45309, 0.45),
            tooltip_bg: hexa(0xfaf4e6, 0.98),
            tooltip_border: hexa(0xb45309, 0.45),

            scrollbar_track_hover: hexa(0x5c4024, 0.055),
            scrollbar_thumb: hexa(0x8a7760, 0.30),
            scrollbar_thumb_hover: hexa(0xb45309, 0.52),
            scrollbar_thumb_active: hexa(0xb45309, 0.78),
        }
    }
}

