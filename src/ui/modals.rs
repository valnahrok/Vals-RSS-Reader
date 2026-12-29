use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, SharedString, deferred, div, img,
    px, svg,
};

use crate::models::{CleanupInterval, Language, ThemeMode, UpdateInterval};
use crate::services::i18n::{
    APP_NAME, SUPPORT_URL, cleanup_label, format_byte_size, interval_label, tr, tr_fmt,
};
use crate::ui::app::{
    ConfirmAction, FolderModalMode, OpenDropdown, SettingsTab, ValsRssApp,
};
use crate::ui::scrollbar::VerticalScrollbar;
use crate::ui::theme::{Theme, hex, hexa};

impl ValsRssApp {
    pub fn render_modals(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut layers = Vec::new();

        if self.is_add_feed_open {
            layers.push(self.render_add_feed_modal(theme, cx).into_any_element());
        }
        if self.folder_modal_open {
            layers.push(self.render_folder_modal(theme, cx).into_any_element());
        }
        if let Some(action) = &self.confirm_action {
            layers.push(self.render_confirm_modal(action, theme, cx).into_any_element());
        }

        layers
    }

    // =========================================================================
    // 1. Inline Settings View (rendered inside the Reader column)
    // =========================================================================

    pub fn render_settings_view(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .bg(hexa(0x000000, 0.06))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        svg()
                            .path("icons/gear.svg")
                            .size(px(16.0))
                            .text_color(theme.accent_cyan),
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
                            .child(self.render_settings_tab_btn(
                                "stab-general",
                                tr(lang, "settings_options_tab"),
                                SettingsTab::General,
                                active_tab == SettingsTab::General,
                                theme,
                                cx,
                            ))
                            .child(self.render_settings_tab_btn(
                                "stab-feeds",
                                tr(lang, "settings_feeds_tab"),
                                SettingsTab::Feeds,
                                active_tab == SettingsTab::Feeds,
                                theme,
                                cx,
                            ))
                            .child(self.render_settings_tab_btn(
                                "stab-folders",
                                tr(lang, "settings_folders_tab"),
                                SettingsTab::Folders,
                                active_tab == SettingsTab::Folders,
                                theme,
                                cx,
                            ))
                            .child(self.render_settings_tab_btn(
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
                    .child(self.render_settings_about_tab(theme, cx))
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
                                        SettingsTab::General => {
                                            self.render_settings_general_tab(theme, cx).into_any_element()
                                        }
                                        SettingsTab::Feeds => {
                                            self.render_settings_feeds_tab(theme, cx).into_any_element()
                                        }
                                        SettingsTab::Folders => {
                                            self.render_settings_folders_tab(theme, cx).into_any_element()
                                        }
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
                    .child(
                        div()
                            .id("settings-cancel-btn")
                            .px(px(16.0))
                            .py(px(7.5))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border_glass)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .hover(|h| h.bg(theme.bg_card_hover).text_color(theme.text_main))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_settings_view(cx);
                            }))
                            .child(tr(lang, "btn_cancel")),
                    )
                    .child(
                        div()
                            .id("settings-save-btn")
                            .px(px(18.0))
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_settings_view(cx);
                            }))
                            .child(tr(lang, "btn_save")),
                    ),
            )
    }

    fn render_settings_tab_btn(
        &self,
        id: &'static str,
        label: &'static str,
        tab: SettingsTab,
        active: bool,
        theme: Theme,
        cx: &mut Context<Self>,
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
                this.settings_scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
                cx.notify();
            }))
            .child(label)
    }

    fn render_settings_general_tab(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .child(self.render_dropdown(
                        "dd-lang",
                        if lang == Language::De { "Deutsch" } else { "English" },
                        self.open_dropdown == Some(OpenDropdown::Language),
                        OpenDropdown::Language,
                        vec![
                            ("Deutsch".into(), lang == Language::De),
                            ("English".into(), lang == Language::En),
                        ],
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
                            .child(self.render_theme_card(
                                "theme-light",
                                tr(lang, "theme_light"),
                                hex(0xffffff),
                                hexa(0x000000, 0.2),
                                ThemeMode::Light,
                                current_theme == ThemeMode::Light,
                                theme,
                                cx,
                            ))
                            .child(self.render_theme_card(
                                "theme-sepia",
                                tr(lang, "theme_sepia"),
                                hex(0xf5eedc),
                                hex(0xb45309),
                                ThemeMode::Sepia,
                                current_theme == ThemeMode::Sepia,
                                theme,
                                cx,
                            ))
                            .child(self.render_theme_card(
                                "theme-slate",
                                tr(lang, "theme_dark_slate"),
                                hex(0x202024),
                                hex(0x0ea5e9),
                                ThemeMode::DarkSlate,
                                current_theme == ThemeMode::DarkSlate,
                                theme,
                                cx,
                            ))
                            .child(self.render_theme_card(
                                "theme-warm-dark",
                                tr(lang, "theme_dark_warm"),
                                hex(0x171412),
                                hex(0xd99b4e),
                                ThemeMode::DarkWarm,
                                current_theme == ThemeMode::DarkWarm,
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
                        self.render_dropdown(
                            "dd-interval",
                            interval_label(lang, self.settings.update_interval),
                            self.open_dropdown == Some(OpenDropdown::UpdateInterval),
                            OpenDropdown::UpdateInterval,
                            items,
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
                        self.render_dropdown(
                            "dd-cleanup",
                            cleanup_label(lang, self.settings.cleanup_interval),
                            self.open_dropdown == Some(OpenDropdown::CleanupInterval),
                            OpenDropdown::CleanupInterval,
                            items,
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
            .child(self.render_toggle_row(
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
            .child(self.render_toggle_row(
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
            .child(self.render_toggle_row(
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
            .child(self.render_toggle_row(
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
                            .child(
                                div()
                                    .id("btn-opml-import")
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
                                    .hover(|h| {
                                        h.bg(theme.bg_card_hover).text_color(theme.text_main)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.import_opml(cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/file-import.svg")
                                            .size(px(14.0))
                                            .text_color(theme.accent_cyan),
                                    )
                                    .child(tr(lang, "settings_opml_import")),
                            )
                            .child(
                                div()
                                    .id("btn-opml-export")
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
                                    .hover(|h| {
                                        h.bg(theme.bg_card_hover).text_color(theme.text_main)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.export_opml(cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/file-export.svg")
                                            .size(px(14.0))
                                            .text_color(theme.accent_cyan),
                                    )
                                    .child(tr(lang, "settings_opml_export")),
                            ),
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
                                            .text_color(theme.accent_cyan),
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
                            .child(
                                div()
                                    .id("btn-db-import")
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
                                    .hover(|h| {
                                        h.bg(theme.bg_card_hover).text_color(theme.text_main)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.request_import_database(cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/file-import.svg")
                                            .size(px(14.0))
                                            .text_color(theme.accent_cyan),
                                    )
                                    .child(tr(lang, "settings_database_import")),
                            )
                            .child(
                                div()
                                    .id("btn-db-export")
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
                                    .hover(|h| {
                                        h.bg(theme.bg_card_hover).text_color(theme.text_main)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.export_database(cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/file-export.svg")
                                            .size(px(14.0))
                                            .text_color(theme.accent_cyan),
                                    )
                                    .child(tr(lang, "settings_database_export")),
                            )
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
                                            .border_color(hex(0xff6b6b))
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

    #[allow(clippy::too_many_arguments)]
    fn render_theme_card(
        &self,
        id: &'static str,
        title: &'static str,
        preview_bg: gpui::Hsla,
        preview_border: gpui::Hsla,
        mode: ThemeMode,
        active: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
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
            .when(active, |el| {
                el.border_color(theme.accent_cyan)
                    .bg(theme.bg_active_item)
            })
            .when(!active, |el| {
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
                    .bg(preview_bg)
                    .border_1()
                    .border_color(preview_border),
            )
            .child(
                div()
                    .max_w_full()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_main)
                    .truncate()
                    .child(title),
            )
    }

    fn render_toggle_row<F>(
        &self,
        id: &'static str,
        label: &'static str,
        checked: bool,
        theme: Theme,
        cx: &mut Context<Self>,
        on_toggle: F,
    ) -> impl IntoElement
    where
        F: Fn(&mut Self, &mut Context<Self>) + 'static,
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
                            .border_color(theme.accent_cyan)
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
                                theme.accent_cyan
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

    #[allow(clippy::too_many_arguments)]
    fn render_dropdown<F>(
        &self,
        id: &'static str,
        current_label: &str,
        is_open: bool,
        dropdown_key: OpenDropdown,
        options: Vec<(String, bool)>,
        theme: Theme,
        cx: &mut Context<Self>,
        on_select: F,
    ) -> impl IntoElement
    where
        F: Fn(&mut Self, usize, &mut Context<Self>) + Clone + 'static,
    {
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
                        theme.accent_cyan
                    } else {
                        theme.border_glass
                    })
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(13.0))
                    .text_color(theme.text_main)
                    .hover(|h| h.border_color(theme.accent_cyan))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.open_dropdown == Some(dropdown_key) {
                            this.open_dropdown = None;
                        } else {
                            this.open_dropdown = Some(dropdown_key);
                        }
                        cx.notify();
                    }))
                    .child(current_label.to_string())
                    .child(
                        svg()
                            .path("icons/chevron-down.svg")
                            .size(px(13.0))
                            .text_color(if is_open {
                                theme.accent_cyan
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
                            .border_color(theme.accent_cyan)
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

    // --- Tab 2: Feeds Manager ---
    fn render_settings_feeds_tab(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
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
                                                    .text_color(theme.accent_cyan)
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
                                                theme.accent_cyan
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
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("sf-del-{feed_id}")))
                                                .group(SharedString::from(format!(
                                                    "sf-del-grp-{feed_id}"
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
                                                .hover(|h| {
                                                    h.bg(theme.danger).border_color(hex(0xff6b6b))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.request_delete_feed(feed_id, cx);
                                                }))
                                                .child(
                                                    svg()
                                                        .path("icons/trash.svg")
                                                        .size(px(12.0))
                                                        .text_color(theme.text_muted)
                                                        .group_hover(
                                                            SharedString::from(format!(
                                                                "sf-del-grp-{feed_id}"
                                                            )),
                                                            |s| s.text_color(gpui::white()),
                                                        ),
                                                ),
                                        )
                                    }),
                            ),
                    )
                    // Move Feed Folder Drawer
                    .when(is_moving, |el| {
                        el.child(
                            div()
                                .px(px(12.0))
                                .py(px(10.0))
                                .bg(hexa(0x000000, 0.14))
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
    fn render_settings_folders_tab(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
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
                                    .text_color(theme.accent_cyan)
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
                                .child(
                                    div()
                                        .id(SharedString::from(format!("sfo-del-{fid}")))
                                        .group(SharedString::from(format!("sfo-del-grp-{fid}")))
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
                                            h.bg(theme.danger).border_color(hex(0xff6b6b))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.request_delete_folder(fid, cx);
                                        }))
                                        .child(
                                            svg()
                                                .path("icons/trash.svg")
                                                .size(px(12.0))
                                                .text_color(theme.text_muted)
                                                .group_hover(
                                                    SharedString::from(format!(
                                                        "sfo-del-grp-{fid}"
                                                    )),
                                                    |s| s.text_color(gpui::white()),
                                                ),
                                        ),
                                )
                            }),
                    )
            }))
    }

    // --- Tab 4: About / Info ---
    fn render_settings_about_tab(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.language;

        div()
            .py(px(28.0))
            .px(px(16.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(
                img("app/icon-about.png")
                    .size(px(80.0))
                    .mb(px(6.0)),
            )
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
                    .child(tr(lang, "settings_version")),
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
                    .on_click(cx.listener(|this, _, _, _| {
                        this.open_in_browser(SUPPORT_URL);
                    }))
                    .child(tr(lang, "settings_support")),
            )
    }

    // =========================================================================
    // 2. Add Feed Modal
    // =========================================================================

    fn render_add_feed_modal(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.language;
        let is_busy = self.is_adding_feed;
        let selected_folder_label = self
            .add_feed_folder_id
            .and_then(|fid| self.folders.iter().find(|f| f.id == fid))
            .map(|f| f.name.to_string())
            .unwrap_or_else(|| tr(lang, "folder_none").to_string());

        let mut folder_opts = vec![(
            tr(lang, "folder_none").to_string(),
            self.add_feed_folder_id.is_none(),
        )];
        let folder_ids: Vec<Option<i64>> = std::iter::once(None)
            .chain(self.folders.iter().map(|f| Some(f.id)))
            .collect();
        for f in &self.folders {
            folder_opts.push((f.name.to_string(), self.add_feed_folder_id == Some(f.id)));
        }

        div()
            .id("add-feed-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(theme.modal_backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if !this.is_adding_feed {
                        this.is_add_feed_open = false;
                        this.open_dropdown = None;
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .id("add-feed-container")
                    .w(px(480.0))
                    .bg(theme.modal_bg)
                    .border_1()
                    .border_color(theme.border_glass)
                    .rounded(px(12.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.open_dropdown.is_some() {
                                this.open_dropdown = None;
                                cx.notify();
                            }
                            cx.stop_propagation();
                        }),
                    )
                    // Header
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(15.0))
                            .border_b_1()
                            .border_color(theme.border_glass)
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_main)
                            .child(tr(lang, "add_feed_tooltip")),
                    )
                    // Body
                    .child(
                        div()
                            .p(px(20.0))
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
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
                                            .child(tr(lang, "add_feed_url_label")),
                                    )
                                    .child(self.add_feed_url_input.clone()),
                            )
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
                                            .child(tr(lang, "add_feed_custom_title_label")),
                                    )
                                    .child(self.add_feed_title_input.clone()),
                            )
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
                                            .child(tr(lang, "add_feed_folder_label")),
                                    )
                                    .child(self.render_dropdown(
                                        "dd-add-feed-folder",
                                        &selected_folder_label,
                                        self.open_dropdown == Some(OpenDropdown::AddFeedFolder),
                                        OpenDropdown::AddFeedFolder,
                                        folder_opts,
                                        theme,
                                        cx,
                                        move |this, idx, cx| {
                                            if let Some(&fid) = folder_ids.get(idx) {
                                                this.add_feed_folder_id = fid;
                                                cx.notify();
                                            }
                                        },
                                    )),
                            )
                            .when_some(self.add_feed_feedback.clone(), |el, (msg, is_err)| {
                                el.child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(if is_err {
                                            theme.danger
                                        } else {
                                            theme.accent_cyan
                                        })
                                        .child(msg),
                                )
                            }),
                    )
                    // Footer
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(14.0))
                            .bg(theme.modal_footer_bg)
                            .border_t_1()
                            .border_color(theme.border_glass)
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("add-feed-cancel")
                                    .px(px(15.0))
                                    .py(px(7.5))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(theme.border_glass)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_muted)
                                    .cursor_pointer()
                                    .hover(|h| h.bg(theme.bg_card_hover).text_color(theme.text_main))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.is_adding_feed {
                                            this.is_add_feed_open = false;
                                            cx.notify();
                                        }
                                    }))
                                    .child(tr(lang, "btn_cancel")),
                            )
                            .child(
                                div()
                                    .id("add-feed-submit")
                                    .px(px(16.0))
                                    .py(px(7.5))
                                    .rounded(px(6.0))
                                    .bg(theme.add_feed_bg)
                                    .border_1()
                                    .border_color(theme.add_feed_border)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.add_feed_text)
                                    .when(!is_busy, |el| {
                                        el.cursor_pointer()
                                            .hover(|h| {
                                                h.bg(theme.add_feed_hover_bg)
                                                    .text_color(theme.add_feed_hover_text)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.submit_add_feed(cx);
                                            }))
                                    })
                                    .when(is_busy, |el| el.opacity(0.6))
                                    .child(if is_busy {
                                        tr(lang, "add_feed_loading")
                                    } else {
                                        tr(lang, "add_feed_submit_btn")
                                    }),
                            ),
                    ),
            )
    }

    // =========================================================================
    // 3. Folder Create / Rename Modal
    // =========================================================================

    fn render_folder_modal(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.language;
        let (title_key, label_key) = match self.folder_modal_mode {
            FolderModalMode::Create => ("create_folder_title", "create_folder_label"),
            FolderModalMode::Rename(_) => ("rename_folder_title", "rename_folder_label"),
        };

        div()
            .id("folder-modal-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(theme.modal_backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.folder_modal_open = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("folder-modal-container")
                    .w(px(440.0))
                    .bg(theme.modal_bg)
                    .border_1()
                    .border_color(theme.border_glass)
                    .rounded(px(12.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(15.0))
                            .border_b_1()
                            .border_color(theme.border_glass)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_main)
                                    .child(tr(lang, title_key)),
                            )
                            .child(
                                div()
                                    .id("folder-modal-close-x")
                                    .size(px(28.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|h| h.bg(theme.bg_card_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.folder_modal_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/xmark.svg")
                                            .size(px(15.0))
                                            .text_color(theme.text_dim),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .p(px(20.0))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_muted)
                                    .child(tr(lang, label_key)),
                            )
                            .child(self.folder_modal_input.clone()),
                    )
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(14.0))
                            .bg(theme.modal_footer_bg)
                            .border_t_1()
                            .border_color(theme.border_glass)
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("folder-modal-cancel")
                                    .px(px(15.0))
                                    .py(px(7.5))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(theme.border_glass)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_muted)
                                    .cursor_pointer()
                                    .hover(|h| h.bg(theme.bg_card_hover).text_color(theme.text_main))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.folder_modal_open = false;
                                        cx.notify();
                                    }))
                                    .child(tr(lang, "btn_cancel")),
                            )
                            .child(
                                div()
                                    .id("folder-modal-save")
                                    .px(px(16.0))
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.submit_folder_modal(cx);
                                    }))
                                    .child(tr(lang, "btn_save")),
                            ),
                    ),
            )
    }

    // =========================================================================
    // 4. Confirm Dialog Modal (Delete Folder / Feed)
    // =========================================================================

    fn render_confirm_modal(
        &self,
        action: &ConfirmAction,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.settings.language;
        let (title, body, confirm_label, is_destructive) = match action {
            ConfirmAction::DeleteFolder { name, .. } => (
                tr(lang, "delete_folder_title"),
                tr_fmt(lang, "delete_folder_confirm", name),
                tr(lang, "btn_delete"),
                true,
            ),
            ConfirmAction::DeleteFeed { title, .. } => (
                tr(lang, "delete_feed_title"),
                tr_fmt(lang, "delete_feed_confirm", title),
                tr(lang, "btn_delete"),
                true,
            ),
            ConfirmAction::ImportDatabase { filename, .. } => (
                tr(lang, "import_database_title"),
                tr_fmt(lang, "import_database_confirm", filename),
                tr(lang, "btn_import"),
                false,
            ),
            ConfirmAction::ResetDatabase => (
                tr(lang, "delete_database_title"),
                tr(lang, "delete_database_confirm").to_string(),
                tr(lang, "btn_delete"),
                true,
            ),
        };

        div()
            .id("confirm-modal-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(theme.modal_backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.confirm_action = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("confirm-modal-container")
                    .w(px(420.0))
                    .bg(theme.modal_bg)
                    .border_1()
                    .border_color(theme.border_glass)
                    .rounded(px(12.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(15.0))
                            .border_b_1()
                            .border_color(theme.border_glass)
                            .text_size(px(17.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_main)
                            .child(title),
                    )
                    .child(
                        div()
                            .p(px(20.0))
                            .text_size(px(13.5))
                            .line_height(px(21.0))
                            .text_color(theme.text_muted)
                            .child(body),
                    )
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(14.0))
                            .bg(theme.modal_footer_bg)
                            .border_t_1()
                            .border_color(theme.border_glass)
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("confirm-cancel")
                                    .px(px(15.0))
                                    .py(px(7.5))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(theme.border_glass)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_muted)
                                    .cursor_pointer()
                                    .hover(|h| h.bg(theme.bg_card_hover).text_color(theme.text_main))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_action = None;
                                        cx.notify();
                                    }))
                                    .child(tr(lang, "btn_cancel")),
                            )
                            .child(
                                div()
                                    .id("confirm-ok")
                                    .px(px(16.0))
                                    .py(px(7.5))
                                    .rounded(px(6.0))
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .when(is_destructive, |el| {
                                        el.bg(theme.danger)
                                            .text_color(gpui::white())
                                            .hover(|h| h.bg(hex(0xff5e5e)))
                                    })
                                    .when(!is_destructive, |el| {
                                        el.bg(theme.add_feed_bg)
                                            .border_1()
                                            .border_color(theme.add_feed_border)
                                            .text_color(theme.add_feed_text)
                                            .hover(|h| {
                                                h.bg(theme.add_feed_hover_bg)
                                                    .text_color(theme.add_feed_hover_text)
                                            })
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.execute_confirm_action(cx);
                                    }))
                                    .child(confirm_label),
                            ),
                    ),
            )
    }
}

