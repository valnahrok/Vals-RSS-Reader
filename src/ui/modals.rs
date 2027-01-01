use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, IntoElement, MouseButton, div, px, svg};

use crate::services::i18n::{tr, tr_fmt};
use crate::services::updater::{
    CURRENT_VERSION, UpdateInfo, format_installer_mb, localized_release_notes,
};
use crate::ui::app::{ConfirmAction, FolderModalMode, OpenDropdown, UpdateStatus, ValsRssApp};
use crate::ui::components::{
    DropdownSpec, render_cancel_button, render_dropdown, render_primary_button,
};
use crate::ui::scrollbar::VerticalScrollbar;
use crate::ui::settings::render_markdown_note_line;
use crate::ui::theme::Theme;

impl ValsRssApp {
    /// Returns all currently active overlay modal dialogs (Add Feed, Folder, Confirm, Update Notes).
    pub fn render_modals(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut layers = Vec::new();

        if self.is_add_feed_open {
            layers.push(self.render_add_feed_modal(theme, cx).into_any_element());
        }
        if self.folder_modal_open {
            layers.push(self.render_folder_modal(theme, cx).into_any_element());
        }
        if let Some(action) = &self.confirm_action {
            layers.push(
                self.render_confirm_modal(action, theme, cx)
                    .into_any_element(),
            );
        }
        if self.is_update_notes_open
            && let Some(info) = self.modal_update_info()
        {
            layers.push(
                self.render_update_notes_modal(info, theme, cx)
                    .into_any_element(),
            );
        }

        layers
    }

    // =========================================================================
    // 1. Add Feed Modal
    // =========================================================================

    fn render_add_feed_modal(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.settings.language;
        let is_busy = self.is_adding_feed;
        let selected_folder_label = self
            .add_feed_folder_id
            .and_then(|fid| self.folders.iter().find(|f| f.id == fid))
            .map_or_else(|| tr(lang, "folder_none").to_string(), |f| f.name.to_string());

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
                                    .child(render_dropdown(
                                        DropdownSpec {
                                            id: "dd-add-feed-folder",
                                            current_label: &selected_folder_label,
                                            is_open: self.open_dropdown
                                                == Some(OpenDropdown::AddFeedFolder),
                                            key: OpenDropdown::AddFeedFolder,
                                            options: folder_opts,
                                        },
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
                                            theme.accent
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
                            .child(render_cancel_button(
                                "add-feed-cancel",
                                tr(lang, "btn_cancel"),
                                15.0,
                                theme,
                                cx,
                                |this, cx| {
                                    if !this.is_adding_feed {
                                        this.is_add_feed_open = false;
                                        cx.notify();
                                    }
                                },
                            ))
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
    // 2. Folder Create / Rename Modal
    // =========================================================================

    fn render_folder_modal(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                            .child(render_cancel_button(
                                "folder-modal-cancel",
                                tr(lang, "btn_cancel"),
                                15.0,
                                theme,
                                cx,
                                |this, cx| {
                                    this.folder_modal_open = false;
                                    cx.notify();
                                },
                            ))
                            .child(render_primary_button(
                                "folder-modal-save",
                                tr(lang, "btn_save"),
                                16.0,
                                theme,
                                cx,
                                Self::submit_folder_modal,
                            )),
                    ),
            )
    }

    // =========================================================================
    // 3. Confirm Dialog Modal (Delete Folder / Feed / DB Import / DB Reset)
    // =========================================================================

    fn render_confirm_modal(
        &self,
        action: &ConfirmAction,
        theme: &'static Theme,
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
                            .child(render_cancel_button(
                                "confirm-cancel",
                                tr(lang, "btn_cancel"),
                                15.0,
                                theme,
                                cx,
                                |this, cx| {
                                    this.confirm_action = None;
                                    cx.notify();
                                },
                            ))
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
                                            .hover(|h| h.bg(theme.danger_hover_bg))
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

    // =========================================================================
    // 4. Update Release Notes Modal
    // =========================================================================

    fn render_update_notes_modal(
        &self,
        info: &UpdateInfo,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.settings.language;
        let busy = self.is_update_busy();
        let size_label = format_installer_mb(info.installer_size, lang);
        let version_transition = format!("v{CURRENT_VERSION}  →  v{}", info.version);
        let localized = localized_release_notes(&info.release_notes, lang);
        let lines: Vec<&str> = localized
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();

        let status_banner = match &self.update_status {
            UpdateStatus::Downloading {
                info: dl_info,
                progress_pct,
            } => Some((
                format!(
                    "{} ({progress_pct}%)",
                    tr_fmt(lang, "update_downloading", &dl_info.version)
                ),
                theme.accent,
            )),
            UpdateStatus::Installing { version } => {
                Some((tr_fmt(lang, "update_installing", version), theme.accent))
            }
            UpdateStatus::Failed { error_key, .. } => {
                Some((tr(lang, error_key).to_string(), theme.danger))
            }
            UpdateStatus::Hidden | UpdateStatus::Available(_) => None,
        };

        let install_label = if busy {
            tr_fmt(lang, "update_installing", &info.version)
        } else if info.download_url.is_some() {
            tr(lang, "update_install_restart_btn").to_string()
        } else {
            tr(lang, "update_open_release_btn").to_string()
        };
        let info_for_install = info.clone();

        div()
            .id("update-notes-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(theme.modal_backdrop)
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_update_notes_modal(cx);
                }),
            )
            .child(
                div()
                    .id("update-notes-dialog")
                    .w(px(520.0))
                    .max_w_full()
                    .rounded(px(12.0))
                    .bg(theme.modal_bg)
                    .border_1()
                    .border_color(theme.toast_border)
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Header
                    .child(
                        div()
                            .px(px(20.0))
                            .pt(px(20.0))
                            .pb(px(14.0))
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .size(px(40.0))
                                    .flex_shrink_0()
                                    .rounded(px(10.0))
                                    .bg(theme.tab_active_bg)
                                    .border_1()
                                    .border_color(theme.tab_active_border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/sparkles.svg")
                                            .size(px(18.0))
                                            .text_color(theme.accent),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .text_size(px(16.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme.text_main)
                                            .truncate()
                                            .child(tr_fmt(lang, "update_available", &info.version)),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .px(px(8.5))
                                                    .py(px(2.0))
                                                    .rounded_full()
                                                    .bg(theme.tab_active_bg)
                                                    .border_1()
                                                    .border_color(theme.tab_active_border)
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.tab_active_text)
                                                    .child(version_transition),
                                            )
                                            .when(!size_label.is_empty(), |row| {
                                                row.child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(theme.text_muted)
                                                        .child(size_label),
                                                )
                                            }),
                                    ),
                            ),
                    )
                    // Scrollable Release Notes Body
                    .child(
                        div()
                            .px(px(20.0))
                            .pb(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_muted)
                                    .child(tr(lang, "update_whats_new")),
                            )
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .max_h(px(240.0))
                                    .rounded(px(9.0))
                                    .bg(theme.bg_input)
                                    .border_1()
                                    .border_color(theme.border_glass)
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .id("update-notes-scroll")
                                            .w_full()
                                            .max_h(px(240.0))
                                            .overflow_y_scroll()
                                            .track_scroll(&self.update_notes_scroll_handle)
                                            .p(px(13.0))
                                            .pr(px(18.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(5.0))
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
                                                    .gap(px(5.0))
                                                    .children(lines.into_iter().map(|line| {
                                                        render_markdown_note_line(line, theme)
                                                    }))
                                                    .into_any_element()
                                            }),
                                    )
                                    .child(VerticalScrollbar::for_scroll_handle(
                                        &self.update_notes_scroll_handle,
                                        &self.update_notes_scrollbar,
                                        theme,
                                    )),
                            )
                            .when_some(status_banner, |el, (msg, tone)| {
                                el.child(
                                    div()
                                        .w_full()
                                        .px(px(12.0))
                                        .py(px(8.5))
                                        .rounded(px(7.0))
                                        .bg(tone.opacity(0.12))
                                        .border_1()
                                        .border_color(tone.opacity(0.45))
                                        .text_size(px(12.2))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tone)
                                        .child(msg),
                                )
                            }),
                    )
                    // Footer
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(13.0))
                            .bg(theme.modal_footer_bg)
                            .border_t_1()
                            .border_color(theme.border_glass)
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("update-notes-later-btn")
                                    .px(px(15.0))
                                    .py(px(7.5))
                                    .rounded(px(6.0))
                                    .bg(theme.bg_input)
                                    .border_1()
                                    .border_color(theme.border_glass)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_muted)
                                    .when(!busy, |el| {
                                        el.cursor_pointer()
                                            .hover(|h| {
                                                h.bg(theme.bg_card_hover)
                                                    .text_color(theme.text_main)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.close_update_notes_modal(cx);
                                            }))
                                    })
                                    .when(busy, |el| el.opacity(0.5))
                                    .child(tr(lang, "update_later_btn")),
                            )
                            .child(
                                div()
                                    .id("update-notes-install-btn")
                                    .px(px(16.0))
                                    .py(px(7.5))
                                    .rounded(px(6.0))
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
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.start_update_install(
                                                    info_for_install.clone(),
                                                    cx,
                                                );
                                            }))
                                    })
                                    .when(busy, |el| el.opacity(0.55))
                                    .child(
                                        svg()
                                            .path("icons/download.svg")
                                            .size(px(13.0))
                                            .text_color(theme.add_feed_text),
                                    )
                                    .child(install_label),
                            ),
                    ),
            )
    }
}
