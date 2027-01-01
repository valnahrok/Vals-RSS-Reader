use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, Hsla, IntoElement, MouseButton, SharedString, div, img, px,
    svg,
};

use crate::models::{CleanupInterval, Language, ThemeMode, UpdateInterval};
use crate::services::fetcher::open_external_url;
use crate::services::i18n::{
    APP_NAME, SUPPORT_URL, app_version_label, cleanup_label, format_byte_size, interval_label, tr,
    tr_fmt,
};
use crate::services::updater::{
    CURRENT_VERSION, CachedReleaseNote, format_display_date, format_installer_mb,
    localized_release_notes, parse_semver, strip_inline_markdown,
};
use crate::ui::app::{OpenDropdown, SettingsTab, UpdateCheckState, UpdateStatus, ValsRssApp};
use crate::ui::components::{
    DropdownSpec, render_cancel_button, render_dropdown, render_primary_button,
};
use crate::ui::scrollbar::VerticalScrollbar;
use crate::ui::theme::Theme;

#[derive(Clone, Copy)]
struct ThemeCardSpec {
    id: &'static str,
    title: &'static str,
    mode: ThemeMode,
    active: bool,
}

fn render_settings_tab_btn(
    id: &'static str,
    label: &'static str,
    tab: SettingsTab,
    active: bool,
    theme: &'static Theme,
    cx: &mut Context<ValsRssApp>,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_1()
        .py(px(6.5))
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
        .on_click(cx.listener(move |this, _, _, cx| {
            this.settings_tab = tab;
            this.open_dropdown = None;
            this.settings_scroll_handle
                .set_offset(gpui::point(px(0.0), px(0.0)));
            cx.notify();
        }))
        .child(label)
}

fn render_theme_card(
    spec: ThemeCardSpec,
    theme: &'static Theme,
    cx: &mut Context<ValsRssApp>,
) -> impl IntoElement {
    let preview = Theme::for_mode(spec.mode);
    let mode = spec.mode;

    div()
        .id(spec.id)
        .flex_1()
        .min_w_0()
        .px(px(6.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .when(spec.active, |el| {
            el.border_color(theme.accent).bg(theme.bg_active_item)
        })
        .when(!spec.active, |el| {
            el.border_color(theme.border_glass)
                .bg(theme.bg_input)
                .hover(|h| h.border_color(theme.text_dim))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.update_theme(mode, cx);
        }))
        .child(
            div()
                .w(px(42.0))
                .h(px(24.0))
                .rounded(px(4.0))
                .bg(preview.preview_bg)
                .border_1()
                .border_color(preview.preview_border),
        )
        .child(
            div()
                .max_w_full()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_main)
                .truncate()
                .child(spec.title),
        )
}

fn render_toggle_row<F>(
    id: &'static str,
    label: &'static str,
    checked: bool,
    theme: &'static Theme,
    cx: &mut Context<ValsRssApp>,
    on_toggle: F,
) -> impl IntoElement
where
    F: Fn(&mut ValsRssApp, &mut Context<ValsRssApp>) + 'static,
{
    div()
        .id(id)
        .py(px(2.0))
        .flex()
        .items_center()
        .gap(px(11.0))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            on_toggle(this, cx);
        }))
        .child(
            div()
                .w(px(40.0))
                .h(px(22.0))
                .rounded(px(11.0))
                .border_1()
                .flex_shrink_0()
                .flex()
                .items_center()
                .px(px(3.0))
                .when(checked, |el| {
                    el.bg(theme.switch_active_bg)
                        .border_color(theme.accent)
                        .justify_end()
                })
                .when(!checked, |el| {
                    el.bg(theme.bg_input)
                        .border_color(theme.border_glass)
                        .justify_start()
                })
                .child(
                    div()
                        .size(px(14.0))
                        .rounded_full()
                        .bg(if checked {
                            theme.accent
                        } else {
                            theme.text_muted
                        }),
                ),
        )
        .child(
            div()
                .text_size(px(13.0))
                .text_color(theme.text_main)
                .child(label),
        )
}

fn render_action_tile_btn<F>(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    theme: &'static Theme,
    cx: &mut Context<ValsRssApp>,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&mut ValsRssApp, &mut Context<ValsRssApp>) + 'static,
{
    div()
        .id(id)
        .flex_1()
        .py(px(8.0))
        .rounded(px(6.0))
        .bg(theme.bg_input)
        .border_1()
        .border_color(theme.border_glass)
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.0))
        .hover(|h| h.bg(theme.bg_card_hover).text_color(theme.text_main))
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(this, cx);
        }))
        .child(svg().path(icon).size(px(14.0)).text_color(theme.accent))
        .child(label)
}

fn render_danger_icon_btn<F>(
    id: SharedString,
    group_id: SharedString,
    theme: &'static Theme,
    cx: &mut Context<ValsRssApp>,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&mut ValsRssApp, &mut Context<ValsRssApp>) + 'static,
{
    div()
        .id(id)
        .group(group_id.clone())
        .size(px(28.0))
        .rounded(px(4.0))
        .bg(theme.bg_input)
        .border_1()
        .border_color(theme.border_glass)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .hover(|h| {
            h.bg(theme.danger)
                .border_color(theme.danger_hover_border)
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(this, cx);
        }))
        .child(
            svg()
                .path("icons/trash.svg")
                .size(px(12.0))
                .text_color(theme.text_muted)
                .group_hover(group_id, |s| s.text_color(gpui::white())),
        )
}

impl ValsRssApp {
    /// Renders the inline Settings view inside the Reader column.
    pub fn render_settings_view(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.settings.language;
        let active_tab = self.settings_tab;

        div()
            .id("settings-reader-view")
            .flex_1()
            .min_w(px(320.0))
            .h_full()
            .bg(theme.bg_dark)
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.open_dropdown.is_some() {
                        this.open_dropdown = None;
                        cx.notify();
                    }
                }),
            )
            // Top Header (matches Reader top bar height)
            .child(
                div()
                    .h(px(54.0))
                    .min_h(px(54.0))
                    .px(px(24.0))
                    .border_b_1()
                    .border_color(theme.border_glass)
                    .bg(theme.header_tint)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        svg()
                            .path("icons/gear.svg")
                            .size(px(16.0))
                            .text_color(theme.accent),
                    )
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_main)
                            .child(tr(lang, "settings_title")),
                    ),
            )
            // Full-width Tab Bar cleanly below header
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(24.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(theme.border_glass)
                    .child(
                        div()
                            .w_full()
                            .p(px(3.0))
                            .rounded(px(8.0))
                            .bg(theme.tabs_bg)
                            .border_1()
                            .border_color(theme.border_glass)
                            .flex()
                            .gap(px(3.0))
                            .child(render_settings_tab_btn(
                                "stab-general",
                                tr(lang, "settings_options_tab"),
                                SettingsTab::General,
                                active_tab == SettingsTab::General,
                                theme,
                                cx,
                            ))
                            .child(render_settings_tab_btn(
                                "stab-feeds",
                                tr(lang, "settings_feeds_tab"),
                                SettingsTab::Feeds,
                                active_tab == SettingsTab::Feeds,
                                theme,
                                cx,
                            ))
                            .child(render_settings_tab_btn(
                                "stab-folders",
                                tr(lang, "settings_folders_tab"),
                                SettingsTab::Folders,
                                active_tab == SettingsTab::Folders,
                                theme,
                                cx,
                            ))
                            .child(render_settings_tab_btn(
                                "stab-update",
                                tr(lang, "settings_update_tab"),
                                SettingsTab::Update,
                                active_tab == SettingsTab::Update,
                                theme,
                                cx,
                            ))
                            .child(render_settings_tab_btn(
                                "stab-about",
                                tr(lang, "settings_info_tab"),
                                SettingsTab::About,
                                active_tab == SettingsTab::About,
                                theme,
                                cx,
                            )),
                    ),
            )
            // Scrollable Settings Body (Info tab centered both horizontally & vertically)
            .child(if active_tab == SettingsTab::About {
                div()
                    .id("settings-about-body")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(px(28.0))
                    .py(px(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(self.render_settings_about_tab(theme))
                    .into_any_element()
            } else {
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("settings-reader-body")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.settings_scroll_handle)
                            .px(px(28.0))
                            .py(px(22.0))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(640.0))
                                    .mx_auto()
                                    .flex_shrink_0()
                                    .child(match active_tab {
                                        SettingsTab::General => self
                                            .render_settings_general_tab(theme, cx)
                                            .into_any_element(),
                                        SettingsTab::Feeds => self
                                            .render_settings_feeds_tab(theme, cx)
                                            .into_any_element(),
                                        SettingsTab::Folders => self
                                            .render_settings_folders_tab(theme, cx)
                                            .into_any_element(),
                                        SettingsTab::Update => self
                                            .render_settings_update_tab(theme, cx)
                                            .into_any_element(),
                                        SettingsTab::About => unreachable!(),
                                    }),
                            ),
                    )
                    .child(VerticalScrollbar::for_scroll_handle(
                        &self.settings_scroll_handle,
                        &self.settings_scrollbar,
                        theme,
                    ))
                    .into_any_element()
            })
            // Sticky Footer with Cancel & Save buttons
            .child(
                div()
                    .px(px(24.0))
                    .py(px(14.0))
                    .bg(theme.modal_footer_bg)
                    .border_t_1()
                    .border_color(theme.border_glass)
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(10.0))
                    .child(render_cancel_button(
                        "settings-cancel-btn",
                        tr(lang, "btn_cancel"),
                        16.0,
                        theme,
                        cx,
                        Self::cancel_settings_view,
                    ))
                    .child(render_primary_button(
                        "settings-save-btn",
                        tr(lang, "btn_save"),
                        18.0,
                        theme,
                        cx,
                        Self::save_settings_view,
                    )),
            )
    }

    fn render_settings_general_tab(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.settings.language;
        let current_theme = self.settings.theme;

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            // 1. Language selector
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(tr(lang, "settings_language")),
                    )
                    .child(render_dropdown(
                        DropdownSpec {
                            id: "dd-lang",
                            current_label: if lang == Language::De {
                                "Deutsch"
                            } else {
                                "English"
                            },
                            is_open: self.open_dropdown == Some(OpenDropdown::Language),
                            key: OpenDropdown::Language,
                            options: vec![
                                ("Deutsch".into(), lang == Language::De),
                                ("English".into(), lang == Language::En),
                            ],
                        },
                        theme,
                        cx,
                        |this, idx, cx| {
                            let new_lang = if idx == 0 { Language::De } else { Language::En };
                            this.update_language(new_lang, cx);
                        },
                    )),
            )
            // 2. Theme 4-card preview selector
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(tr(lang, "settings_theme")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(render_theme_card(
                                ThemeCardSpec {
                                    id: "theme-light",
                                    title: tr(lang, "theme_light"),
                                    mode: ThemeMode::Light,
                                    active: current_theme == ThemeMode::Light,
                                },
                                theme,
                                cx,
                            ))
                            .child(render_theme_card(
                                ThemeCardSpec {
                                    id: "theme-sepia",
                                    title: tr(lang, "theme_sepia"),
                                    mode: ThemeMode::Sepia,
                                    active: current_theme == ThemeMode::Sepia,
                                },
                                theme,
                                cx,
                            ))
                            .child(render_theme_card(
                                ThemeCardSpec {
                                    id: "theme-slate",
                                    title: tr(lang, "theme_dark_slate"),
                                    mode: ThemeMode::DarkSlate,
                                    active: current_theme == ThemeMode::DarkSlate,
                                },
                                theme,
                                cx,
                            ))
                            .child(render_theme_card(
                                ThemeCardSpec {
                                    id: "theme-warm-dark",
                                    title: tr(lang, "theme_dark_warm"),
                                    mode: ThemeMode::DarkWarm,
                                    active: current_theme == ThemeMode::DarkWarm,
                                },
                                theme,
                                cx,
                            )),
                    ),
            )
            // 3. Refresh interval dropdown
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(tr(lang, "settings_update_interval")),
                    )
                    .child({
                        let opts = [
                            UpdateInterval::Manual,
                            UpdateInterval::Min15,
                            UpdateInterval::Min30,
                            UpdateInterval::Hour1,
                            UpdateInterval::Hour3,
                        ];
                        let items = opts
                            .iter()
                            .map(|&v| {
                                (
                                    interval_label(lang, v).to_string(),
                                    self.settings.update_interval == v,
                                )
                            })
                            .collect();
                        render_dropdown(
                            DropdownSpec {
                                id: "dd-interval",
                                current_label: interval_label(lang, self.settings.update_interval),
                                is_open: self.open_dropdown == Some(OpenDropdown::UpdateInterval),
                                key: OpenDropdown::UpdateInterval,
                                options: items,
                            },
                            theme,
                            cx,
                            move |this, idx, cx| {
                                if let Some(&v) = opts.get(idx) {
                                    this.update_refresh_interval(v, cx);
                                }
                            },
                        )
                    }),
            )
            // 4. Cleanup interval dropdown
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(tr(lang, "settings_cleanup_interval")),
                    )
                    .child({
                        let opts = [
                            CleanupInterval::Never,
                            CleanupInterval::Days3,
                            CleanupInterval::Week1,
                            CleanupInterval::Week2,
                            CleanupInterval::Month1,
                        ];
                        let items = opts
                            .iter()
                            .map(|&v| {
                                (
                                    cleanup_label(lang, v).to_string(),
                                    self.settings.cleanup_interval == v,
                                )
                            })
                            .collect();
                        render_dropdown(
                            DropdownSpec {
                                id: "dd-cleanup",
                                current_label: cleanup_label(lang, self.settings.cleanup_interval),
                                is_open: self.open_dropdown == Some(OpenDropdown::CleanupInterval),
                                key: OpenDropdown::CleanupInterval,
                                options: items,
                            },
                            theme,
                            cx,
                            move |this, idx, cx| {
                                if let Some(&v) = opts.get(idx) {
                                    this.update_cleanup_interval(v, cx);
                                }
                            },
                        )
                    }),
            )
            // 5. Toggle switches
            .child(render_toggle_row(
                "toggle-auto-read",
                tr(lang, "settings_auto_mark_read"),
                self.settings.auto_mark_read,
                theme,
                cx,
                |this, cx| {
                    this.settings.auto_mark_read = !this.settings.auto_mark_read;
                    cx.notify();
                },
            ))
            .child(render_toggle_row(
                "toggle-confirm-delete",
                tr(lang, "settings_confirm_delete_feed"),
                self.settings.confirm_delete_feed,
                theme,
                cx,
                |this, cx| {
                    this.settings.confirm_delete_feed = !this.settings.confirm_delete_feed;
                    cx.notify();
                },
            ))
            .child(render_toggle_row(
                "toggle-desktop-notifications",
                tr(lang, "settings_desktop_notifications"),
                self.settings.desktop_notifications,
                theme,
                cx,
                |this, cx| {
                    this.settings.desktop_notifications = !this.settings.desktop_notifications;
                    cx.notify();
                },
            ))
            .child(render_toggle_row(
                "toggle-autostart",
                tr(lang, "settings_autostart"),
                self.autostart_enabled,
                theme,
                cx,
                |this, cx| {
                    this.autostart_enabled = !this.autostart_enabled;
                    cx.notify();
                },
            ))
            // 6. OPML Import / Export buttons
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(tr(lang, "settings_opml_title")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(render_action_tile_btn(
                                "btn-opml-import",
                                "icons/file-import.svg",
                                tr(lang, "settings_opml_import"),
                                theme,
                                cx,
                                Self::import_opml,
                            ))
                            .child(render_action_tile_btn(
                                "btn-opml-export",
                                "icons/file-export.svg",
                                tr(lang, "settings_opml_export"),
                                theme,
                                cx,
                                Self::export_opml,
                            )),
                    ),
            )
            // 7. Database size + Import / Export / Delete buttons
            .child(
                div()
                    .mt(px(6.0))
                    .pt(px(16.0))
                    .border_t_1()
                    .border_color(theme.border_glass)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_muted)
                                    .child(tr(lang, "settings_database_title")),
                            )
                            .child(
                                div()
                                    .px(px(9.0))
                                    .py(px(3.0))
                                    .rounded(px(10.0))
                                    .bg(theme.bg_input)
                                    .border_1()
                                    .border_color(theme.border_glass)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        svg()
                                            .path("icons/database.svg")
                                            .size(px(12.0))
                                            .text_color(theme.accent),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text_main)
                                            .child(format_byte_size(self.db_size_bytes, lang)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(render_action_tile_btn(
                                "btn-db-import",
                                "icons/file-import.svg",
                                tr(lang, "settings_database_import"),
                                theme,
                                cx,
                                Self::request_import_database,
                            ))
                            .child(render_action_tile_btn(
                                "btn-db-export",
                                "icons/file-export.svg",
                                tr(lang, "settings_database_export"),
                                theme,
                                cx,
                                Self::export_database,
                            ))
                            .child(
                                div()
                                    .id("btn-db-delete")
                                    .group("btn-db-delete-grp")
                                    .flex_1()
                                    .py(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(theme.danger_bg)
                                    .border_1()
                                    .border_color(theme.danger_border)
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.danger)
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(7.0))
                                    .hover(|h| {
                                        h.bg(theme.danger)
                                            .border_color(theme.danger_hover_border)
                                            .text_color(gpui::white())
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.request_clear_database(cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/trash.svg")
                                            .size(px(14.0))
                                            .text_color(theme.danger)
                                            .group_hover("btn-db-delete-grp", |s| {
                                                s.text_color(gpui::white())
                                            }),
                                    )
                                    .child(tr(lang, "settings_database_delete")),
                            ),
                    ),
            )
    }

    // --- Tab 2: Feeds Manager ---
    fn render_settings_feeds_tab(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.settings.language;

        if self.feeds.is_empty() {
            return div()
                .py(px(40.0))
                .flex()
                .justify_center()
                .text_size(px(13.5))
                .text_color(theme.text_dim)
                .child(tr(lang, "no_feeds_message"))
                .into_any_element();
        }

        div()
            .flex()
            .flex_col()
            .children(self.feeds.iter().map(|feed| {
                let feed_id = feed.id;
                let feed_title = feed.title.clone();
                let feed_folder_id = feed.folder_id;
                let favicon = feed.favicon_path.clone();
                let is_editing = self.editing_feed_id == Some(feed_id);
                let is_moving = self.moving_feed_id == Some(feed_id);
                let folder_name = feed_folder_id.and_then(|fid| {
                    self.folders
                        .iter()
                        .find(|f| f.id == fid)
                        .map(|f| f.name.clone())
                });

                div()
                    .border_b_1()
                    .border_color(theme.border_glass)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .py(px(9.0))
                            .px(px(4.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .size(px(16.0))
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(match favicon {
                                                Some(p) => img(p).size(px(16.0)).into_any_element(),
                                                None => svg()
                                                    .path("icons/rss.svg")
                                                    .size(px(13.0))
                                                    .text_color(theme.accent)
                                                    .into_any_element(),
                                            }),
                                    )
                                    .child(if is_editing {
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(self.inline_edit_input.clone())
                                            .into_any_element()
                                    } else {
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(7.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .text_color(theme.text_main)
                                                    .truncate()
                                                    .child(feed_title.clone()),
                                            )
                                            .when_some(folder_name, |el, fname| {
                                                el.child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(theme.folder_badge_bg)
                                                        .border_1()
                                                        .border_color(theme.folder_badge_border)
                                                        .text_size(px(11.0))
                                                        .text_color(theme.folder_badge_text)
                                                        .child(fname),
                                                )
                                            })
                                            .into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .flex_shrink_0()
                                    // Move to folder button
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("sf-move-{feed_id}")))
                                            .size(px(28.0))
                                            .rounded(px(4.0))
                                            .bg(if is_moving {
                                                theme.tab_active_bg
                                            } else {
                                                theme.bg_input
                                            })
                                            .border_1()
                                            .border_color(if is_moving {
                                                theme.accent
                                            } else {
                                                theme.border_glass
                                            })
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .hover(|h| h.bg(theme.bg_card_hover))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.moving_feed_id =
                                                    if this.moving_feed_id == Some(feed_id) {
                                                        None
                                                    } else {
                                                        Some(feed_id)
                                                    };
                                                cx.notify();
                                            }))
                                            .child(
                                                svg()
                                                    .path("icons/folder-tree.svg")
                                                    .size(px(13.0))
                                                    .text_color(theme.text_muted),
                                            ),
                                    )
                                    .when(is_editing, |el| {
                                        el.child(
                                            div()
                                                .id(SharedString::from(format!("sf-save-{feed_id}")))
                                                .size(px(28.0))
                                                .rounded(px(4.0))
                                                .bg(theme.add_feed_bg)
                                                .border_1()
                                                .border_color(theme.add_feed_border)
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .hover(|h| h.bg(theme.add_feed_hover_bg))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.commit_inline_feed_rename(feed_id, cx);
                                                }))
                                                .child(
                                                    svg()
                                                        .path("icons/check.svg")
                                                        .size(px(13.0))
                                                        .text_color(theme.add_feed_text),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "sf-cancel-{feed_id}"
                                                )))
                                                .size(px(28.0))
                                                .rounded(px(4.0))
                                                .bg(theme.bg_input)
                                                .border_1()
                                                .border_color(theme.border_glass)
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .hover(|h| h.bg(theme.bg_card_hover))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.editing_feed_id = None;
                                                    cx.notify();
                                                }))
                                                .child(
                                                    svg()
                                                        .path("icons/xmark.svg")
                                                        .size(px(13.0))
                                                        .text_color(theme.text_muted),
                                                ),
                                        )
                                    })
                                    .when(!is_editing, |el| {
                                        let title_for_edit = feed_title.clone();
                                        el.child(
                                            div()
                                                .id(SharedString::from(format!("sf-edit-{feed_id}")))
                                                .size(px(28.0))
                                                .rounded(px(4.0))
                                                .bg(theme.bg_input)
                                                .border_1()
                                                .border_color(theme.border_glass)
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .hover(|h| h.bg(theme.bg_card_hover))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.start_inline_feed_rename(
                                                            feed_id,
                                                            &title_for_edit,
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                                .child(
                                                    svg()
                                                        .path("icons/pen.svg")
                                                        .size(px(12.0))
                                                        .text_color(theme.text_muted),
                                                ),
                                        )
                                        .child(render_danger_icon_btn(
                                            SharedString::from(format!("sf-del-{feed_id}")),
                                            SharedString::from(format!("sf-del-grp-{feed_id}")),
                                            theme,
                                            cx,
                                            move |this, cx| this.request_delete_feed(feed_id, cx),
                                        ))
                                    }),
                            ),
                    )
                    // Move Feed Folder Drawer
                    .when(is_moving, |el| {
                        el.child(
                            div()
                                .px(px(12.0))
                                .py(px(10.0))
                                .bg(theme.drawer_tint)
                                .border_t_1()
                                .border_color(theme.border_glass)
                                .flex()
                                .flex_col()
                                .gap(px(7.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_dim)
                                        .child(tr(lang, "settings_move_folder_label")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "mv-{feed_id}-none"
                                                )))
                                                .px(px(10.0))
                                                .py(px(4.0))
                                                .rounded(px(14.0))
                                                .border_1()
                                                .text_size(px(12.0))
                                                .cursor_pointer()
                                                .when(feed_folder_id.is_none(), |p| {
                                                    p.bg(theme.add_feed_bg)
                                                        .border_color(theme.add_feed_border)
                                                        .text_color(theme.add_feed_text)
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                })
                                                .when(feed_folder_id.is_some(), |p| {
                                                    p.bg(theme.bg_input)
                                                        .border_color(theme.border_glass)
                                                        .text_color(theme.text_muted)
                                                        .hover(|h| h.text_color(theme.text_main))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.move_feed_to_folder(feed_id, None, cx);
                                                    this.moving_feed_id = None;
                                                }))
                                                .child(tr(lang, "folder_none")),
                                        )
                                        .children(self.folders.iter().map(|fold| {
                                            let target_fid = fold.id;
                                            let is_cur = feed_folder_id == Some(target_fid);
                                            div()
                                                .id(SharedString::from(format!(
                                                    "mv-{feed_id}-f-{target_fid}"
                                                )))
                                                .px(px(10.0))
                                                .py(px(4.0))
                                                .rounded(px(14.0))
                                                .border_1()
                                                .text_size(px(12.0))
                                                .cursor_pointer()
                                                .when(is_cur, |p| {
                                                    p.bg(theme.add_feed_bg)
                                                        .border_color(theme.add_feed_border)
                                                        .text_color(theme.add_feed_text)
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                })
                                                .when(!is_cur, |p| {
                                                    p.bg(theme.bg_input)
                                                        .border_color(theme.border_glass)
                                                        .text_color(theme.text_muted)
                                                        .hover(|h| h.text_color(theme.text_main))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.move_feed_to_folder(
                                                        feed_id,
                                                        Some(target_fid),
                                                        cx,
                                                    );
                                                    this.moving_feed_id = None;
                                                }))
                                                .child(fold.name.clone())
                                        })),
                                ),
                        )
                    })
            }))
            .into_any_element()
    }

    // --- Tab 3: Folders Manager ---
    fn render_settings_folders_tab(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.settings.language;

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            // Inline folder creator
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.settings_new_folder_input.clone()),
                    )
                    .child(
                        div()
                            .id("settings-create-folder-btn")
                            .group("settings-create-folder-btn-grp")
                            .h(px(36.0))
                            .px(px(14.0))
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
                            .gap(px(6.0))
                            .hover(|h| {
                                h.bg(theme.add_feed_hover_bg)
                                    .text_color(theme.add_feed_hover_text)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.create_folder_from_settings_input(cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/plus.svg")
                                    .size(px(13.0))
                                    .text_color(theme.add_feed_text)
                                    .group_hover("settings-create-folder-btn-grp", |s| {
                                        s.text_color(theme.add_feed_hover_text)
                                    }),
                            )
                            .child(tr(lang, "folder_create_btn")),
                    ),
            )
            // Folders list
            .when(self.folders.is_empty(), |el| {
                el.child(
                    div()
                        .py(px(36.0))
                        .flex()
                        .justify_center()
                        .text_size(px(13.5))
                        .text_color(theme.text_dim)
                        .child(tr(lang, "no_folders_message")),
                )
            })
            .children(self.folders.iter().map(|folder| {
                let fid = folder.id;
                let fname = folder.name.clone();
                let is_editing = self.editing_folder_id == Some(fid);

                div()
                    .py(px(9.0))
                    .px(px(4.0))
                    .border_b_1()
                    .border_color(theme.border_glass)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(if is_editing {
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.inline_edit_input.clone())
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .child(
                                svg()
                                    .path("icons/folder.svg")
                                    .size(px(14.0))
                                    .text_color(theme.accent)
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .text_color(theme.text_main)
                                    .truncate()
                                    .child(fname.clone()),
                            )
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .flex_shrink_0()
                            .when(is_editing, |el| {
                                el.child(
                                    div()
                                        .id(SharedString::from(format!("sfo-save-{fid}")))
                                        .size(px(28.0))
                                        .rounded(px(4.0))
                                        .bg(theme.add_feed_bg)
                                        .border_1()
                                        .border_color(theme.add_feed_border)
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|h| h.bg(theme.add_feed_hover_bg))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.commit_inline_folder_rename(fid, cx);
                                        }))
                                        .child(
                                            svg()
                                                .path("icons/check.svg")
                                                .size(px(13.0))
                                                .text_color(theme.add_feed_text),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("sfo-cancel-{fid}")))
                                        .size(px(28.0))
                                        .rounded(px(4.0))
                                        .bg(theme.bg_input)
                                        .border_1()
                                        .border_color(theme.border_glass)
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|h| h.bg(theme.bg_card_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.editing_folder_id = None;
                                            cx.notify();
                                        }))
                                        .child(
                                            svg()
                                                .path("icons/xmark.svg")
                                                .size(px(13.0))
                                                .text_color(theme.text_muted),
                                        ),
                                )
                            })
                            .when(!is_editing, |el| {
                                let name_for_edit = fname.clone();
                                el.child(
                                    div()
                                        .id(SharedString::from(format!("sfo-edit-{fid}")))
                                        .size(px(28.0))
                                        .rounded(px(4.0))
                                        .bg(theme.bg_input)
                                        .border_1()
                                        .border_color(theme.border_glass)
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|h| h.bg(theme.bg_card_hover))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.start_inline_folder_rename(
                                                fid,
                                                &name_for_edit,
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child(
                                            svg()
                                                .path("icons/pen.svg")
                                                .size(px(12.0))
                                                .text_color(theme.text_muted),
                                        ),
                                )
                                .child(render_danger_icon_btn(
                                    SharedString::from(format!("sfo-del-{fid}")),
                                    SharedString::from(format!("sfo-del-grp-{fid}")),
                                    theme,
                                    cx,
                                    move |this, cx| this.request_delete_folder(fid, cx),
                                ))
                            }),
                    )
            }))
    }

    // --- Tab 4: Update & Changelog History ---
    fn update_tab_status_banner(&self, theme: &'static Theme) -> Option<(String, Hsla)> {
        let lang = self.settings.language;
        match &self.update_status {
            UpdateStatus::Downloading { info, progress_pct } => {
                return Some((
                    format!(
                        "{} ({progress_pct}%)",
                        tr_fmt(lang, "update_downloading", &info.version)
                    ),
                    theme.accent,
                ));
            }
            UpdateStatus::Installing { version } => {
                return Some((tr_fmt(lang, "update_installing", version), theme.accent));
            }
            UpdateStatus::Failed { error_key, .. } => {
                return Some((tr(lang, error_key).to_string(), theme.danger));
            }
            UpdateStatus::Hidden | UpdateStatus::Available(_) => {}
        }

        match self.update_check_state {
            UpdateCheckState::Checking => {
                Some((tr(lang, "update_checking").to_string(), theme.accent))
            }
            UpdateCheckState::UpToDate => Some((
                tr_fmt(lang, "update_up_to_date_ver", CURRENT_VERSION),
                theme.status_done,
            )),
            UpdateCheckState::Idle | UpdateCheckState::UpdateAvailable => {
                self.available_update.as_ref().map(|rel| {
                    let size_lbl = format_installer_mb(rel.installer_size, lang);
                    let base = tr_fmt(lang, "update_available", &rel.version);
                    let msg = if size_lbl.is_empty() {
                        base
                    } else {
                        format!("{base} • {size_lbl}")
                    };
                    (msg, theme.accent)
                })
            }
            UpdateCheckState::Error(err_key) => Some((tr(lang, err_key).to_string(), theme.danger)),
        }
    }

    fn render_settings_update_tab(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.settings.language;
        let is_checking = self.is_checking_update();
        let is_downloading = self.is_update_busy();
        let busy = is_checking || is_downloading;
        let status_banner = self.update_tab_status_banner(theme);
        let current_semver = parse_semver(CURRENT_VERSION);

        div()
            .pb(px(10.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            // Card 1: App Update Check & Install
            .child(
                div()
                    .w_full()
                    .p(px(18.0))
                    .rounded(px(10.0))
                    .bg(theme.bg_input)
                    .border_1()
                    .border_color(theme.border_glass)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.0))
                                    .child(
                                        svg()
                                            .path("icons/sparkles.svg")
                                            .size(px(16.0))
                                            .text_color(theme.accent),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme.text_main)
                                            .child(tr(lang, "update_tab_title")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(3.5))
                                    .rounded_full()
                                    .bg(theme.tab_active_bg)
                                    .border_1()
                                    .border_color(theme.tab_active_border)
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.tab_active_text)
                                    .child(format!(
                                        "{} v{CURRENT_VERSION}",
                                        tr(lang, "update_installed_lbl")
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.6))
                            .text_color(theme.text_muted)
                            .child(tr(lang, "update_tab_desc")),
                    )
                    .child(div().w_full().h(px(1.0)).bg(theme.border_glass))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("btn-check-app-update")
                                    .px(px(16.0))
                                    .py(px(8.0))
                                    .rounded(px(7.0))
                                    .bg(theme.add_feed_bg)
                                    .border_1()
                                    .border_color(theme.add_feed_border)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.add_feed_text)
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .when(!busy, |el| {
                                        el.cursor_pointer()
                                            .hover(|h| {
                                                h.bg(theme.add_feed_hover_bg)
                                                    .text_color(theme.add_feed_hover_text)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.check_for_updates_manual(cx);
                                            }))
                                    })
                                    .when(busy, |el| el.opacity(0.55))
                                    .child(
                                        svg()
                                            .path("icons/rotate.svg")
                                            .size(px(13.0))
                                            .text_color(theme.add_feed_text),
                                    )
                                    .child(if is_checking {
                                        tr(lang, "update_checking")
                                    } else {
                                        tr(lang, "update_check_btn")
                                    }),
                            )
                            .when_some(self.available_update.as_ref(), |row, info| {
                                let info_for_click = info.clone();
                                let label = if is_downloading {
                                    tr_fmt(lang, "update_installing", &info.version)
                                } else if info.download_url.is_some() {
                                    tr(lang, "update_install_restart_btn").to_string()
                                } else {
                                    tr(lang, "update_open_release_btn").to_string()
                                };
                                row.child(
                                    div()
                                        .id("btn-install-app-update")
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .rounded(px(7.0))
                                        .bg(theme.status_done.opacity(0.14))
                                        .border_1()
                                        .border_color(theme.status_done.opacity(0.55))
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.status_done)
                                        .flex()
                                        .items_center()
                                        .gap(px(7.0))
                                        .when(!busy, |el| {
                                            el.cursor_pointer()
                                                .hover(|h| {
                                                    h.bg(theme.status_done.opacity(0.24))
                                                        .border_color(theme.status_done)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.start_update_install(
                                                        info_for_click.clone(),
                                                        cx,
                                                    );
                                                }))
                                        })
                                        .when(busy, |el| el.opacity(0.55))
                                        .child(
                                            svg()
                                                .path("icons/download.svg")
                                                .size(px(13.0))
                                                .text_color(theme.status_done),
                                        )
                                        .child(label),
                                )
                            }),
                    )
                    .when_some(status_banner, |d, (msg, tone)| {
                        d.child(
                            div()
                                .w_full()
                                .px(px(12.0))
                                .py(px(8.5))
                                .rounded(px(7.0))
                                .bg(tone.opacity(0.12))
                                .border_1()
                                .border_color(tone.opacity(0.45))
                                .text_size(px(12.4))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tone)
                                .child(msg),
                        )
                    }),
            )
            // Card 2: Saved Patchnotes / Changelog History
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(tr(lang, "update_patchnotes_title")),
                    )
                    .children(
                        self.patchnotes
                            .iter()
                            .map(|entry| render_patchnote_card(entry, current_semver, lang, theme)),
                    ),
            )
    }

    // --- Tab 5: About / Info ---
    fn render_settings_about_tab(&self, theme: &'static Theme) -> impl IntoElement {
        let lang = self.settings.language;

        div()
            .py(px(28.0))
            .px(px(16.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(img("app/icon-about.png").size(px(80.0)).mb(px(6.0)))
            .child(
                div()
                    .text_size(px(22.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_main)
                    .child(APP_NAME),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(theme.text_muted)
                    .child(app_version_label()),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(theme.text_muted)
                    .child(tr(lang, "settings_author")),
            )
            .child(
                div()
                    .id("about-support-btn")
                    .mt(px(16.0))
                    .px(px(20.0))
                    .py(px(9.0))
                    .rounded(px(20.0))
                    .bg(theme.danger_bg)
                    .border_1()
                    .border_color(theme.danger_border)
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.danger)
                    .cursor_pointer()
                    .hover(|h| h.bg(theme.danger).text_color(gpui::white()))
                    .on_click(|_, _, _| {
                        open_external_url(SUPPORT_URL);
                    })
                    .child(tr(lang, "settings_support")),
            )
    }
}

pub(crate) fn render_markdown_note_line(line: &str, theme: &'static Theme) -> AnyElement {
    if let Some(heading) = line
        .strip_prefix("### ")
        .or_else(|| line.strip_prefix("## "))
        .or_else(|| line.strip_prefix("# "))
    {
        return div()
            .pt(px(3.0))
            .text_size(px(12.2))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_main)
            .child(strip_inline_markdown(heading.trim()))
            .into_any_element();
    }

    if let Some(bullet) = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("• "))
    {
        return div()
            .flex()
            .items_start()
            .gap(px(8.0))
            .child(
                div()
                    .mt(px(6.0))
                    .size(px(4.5))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(theme.accent),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child(strip_inline_markdown(bullet.trim())),
            )
            .into_any_element();
    }

    div()
        .text_size(px(12.0))
        .text_color(theme.text_muted)
        .child(strip_inline_markdown(line))
        .into_any_element()
}

fn render_release_pill_badge(
    label: impl Into<SharedString>,
    bg: Hsla,
    border: Hsla,
    text: Hsla,
    font_size: f32,
    weight: FontWeight,
) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .px(px(7.5))
        .py(px(2.0))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(font_size))
        .font_weight(weight)
        .text_color(text)
        .child(label.into())
}

fn render_patchnote_card(
    entry: &CachedReleaseNote,
    current_semver: Option<(u64, u64, u64)>,
    lang: Language,
    theme: &'static Theme,
) -> impl IntoElement {
    let entry_semver = parse_semver(&entry.tag_name);
    let is_current = current_semver.is_some() && entry_semver == current_semver;
    let is_newer = matches!((current_semver, entry_semver), (Some(cur), Some(cand)) if cand > cur);
    let localized = localized_release_notes(&entry.body, lang);
    let lines: Vec<&str> = localized
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();

    div()
        .w_full()
        .p(px(14.0))
        .rounded(px(10.0))
        .bg(theme.bg_input)
        .border_1()
        .border_color(if is_newer {
            theme.tab_active_border
        } else {
            theme.border_glass
        })
        .flex()
        .flex_col()
        .gap(px(8.0))
        // Release Header
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(render_release_pill_badge(
                            entry.tag_name.clone(),
                            theme.tab_active_bg,
                            theme.tab_active_border,
                            theme.tab_active_text,
                            11.0,
                            FontWeight::BOLD,
                        ))
                        .when(is_current, |row| {
                            row.child(render_release_pill_badge(
                                tr(lang, "update_badge_current"),
                                theme.status_done.opacity(0.16),
                                theme.status_done.opacity(0.45),
                                theme.status_done,
                                10.0,
                                FontWeight::SEMIBOLD,
                            ))
                        })
                        .when(is_newer, |row| {
                            row.child(render_release_pill_badge(
                                tr(lang, "update_badge_new"),
                                theme.tab_active_bg,
                                theme.accent,
                                theme.accent,
                                10.0,
                                FontWeight::SEMIBOLD,
                            ))
                        })
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_main)
                                .truncate()
                                .child(entry.name.clone()),
                        ),
                )
                .when(!entry.published_at.is_empty(), |row| {
                    row.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .text_color(theme.text_dim)
                            .child(format_display_date(&entry.published_at, lang)),
                    )
                }),
        )
        // Release Patchnotes Lines
        .child(if lines.is_empty() {
            div()
                .text_size(px(12.0))
                .text_color(theme.text_muted)
                .child(tr(lang, "update_no_notes"))
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(4.5))
                .children(
                    lines
                        .into_iter()
                        .map(|line| render_markdown_note_line(line, theme)),
                )
                .into_any_element()
        })
}
