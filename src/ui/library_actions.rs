//! Library management, feed sync, settings lifecycle, OPML, and database actions
//! for [`ValsRssApp`].
//!
//! Split out of `app.rs` so core layout/navigation stays separated from CRUD flows,
//! confirmation dialogs, and background sync/import/export operations.

use std::path::Path;
use std::sync::Arc;

use gpui::{Context, Focusable, SharedString, Window, px};

use crate::models::{
    ArticleTabFilter, CleanupInterval, Language, SidebarFilter, ThemeMode, UpdateInterval,
};
use crate::services::autostart::{is_autostart_enabled, set_autostart_enabled};
use crate::services::fetcher::{
    AddFeedOutcome, download_missing_favicons, fetch_and_add_feed, refresh_all_feeds,
};
use crate::services::html_parser::{format_pub_date, format_titlebar_clock};
use crate::services::i18n::{fmt0, t};
use crate::services::image_cache::ImageCache;
use crate::services::notifications::notify_new_articles;
use crate::services::opml::{export_to_opml, import_from_opml};
use crate::ui::app::{
    ConfirmAction, FolderModalMode, SettingsTab, UpdateCheckState, ValsRssApp,
};

impl ValsRssApp {
    // =========================================================================
    // Feed Sync & Add Feed
    // =========================================================================

    /// Triggers a manual feed refresh and resets the periodic auto-refresh timer so
    /// the next scheduled sync starts a full interval from now.
    pub fn refresh_feeds(&mut self, cx: &mut Context<Self>) {
        self.reschedule_refresh_timer(cx);
        self.refresh_feeds_internal(true, cx);
    }

    pub(super) fn refresh_feeds_internal(&mut self, show_noop_toast: bool, cx: &mut Context<Self>) {
        if self.is_fetching {
            return;
        }
        self.is_fetching = true;
        self.fetching_message = t(self.settings.language).refreshing.to_string();
        cx.notify();

        let client = Arc::clone(&self.http);
        let db = self.db.clone();
        let image_cache = self.image_cache.clone();
        let rt = Arc::clone(&self.rt);

        cx.spawn(async move |this, cx| {
            let result = rt
                .spawn(async move { refresh_all_feeds(client, db, image_cache).await })
                .await;

            let _ = this.update(cx, |this, cx| {
                this.is_fetching = false;
                this.fetching_message.clear();

                let lang = this.settings.language;
                match result {
                    Ok(Ok(outcome)) if outcome.new_articles > 0 => {
                        this.reload_feeds_and_folders();
                        this.reload_articles_preserving_active(cx);
                        if this.is_settings_open {
                            this.db_size_bytes = this.db.database_size_bytes();
                        }
                        let msg =
                            fmt0(t(lang).toast_sync_done_new, &outcome.new_articles.to_string());
                        this.show_toast(msg, cx);

                        // Send native Windows Toast Notification on automatic/timer syncs when enabled
                        if !show_noop_toast && this.settings.desktop_notifications {
                            let app_dir = this.db.app_dir().to_path_buf();
                            let count = outcome.new_articles;
                            this.rt.spawn_blocking(move || {
                                notify_new_articles(&app_dir, lang, count);
                            });
                        }
                    }
                    Ok(Ok(outcome)) => {
                        if outcome.cleaned_articles > 0 {
                            this.reload_feeds_and_folders();
                            this.reload_articles_preserving_active(cx);
                        }
                        if show_noop_toast {
                            this.show_toast(t(lang).toast_sync_done_none, cx);
                        } else if outcome.cleaned_articles == 0 {
                            cx.notify();
                        }
                    }
                    Ok(Err(err)) => {
                        this.show_toast(format!("Fehler: {err}"), cx);
                    }
                    Err(err) => {
                        this.show_toast(format!("Fehler: {err}"), cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn open_add_feed_modal(
        &mut self,
        preselected_folder: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_feed_folder_id = preselected_folder;
        self.add_feed_feedback = None;
        self.is_adding_feed = false;
        self.is_search_open = false;
        self.open_dropdown = None;
        self.clear_active_tooltip(cx);
        self.add_feed_url_input.update(cx, |i, cx| {
            i.set_value("", cx);
            i.set_disabled(false, cx);
        });
        self.add_feed_title_input.update(cx, |i, cx| {
            i.set_value("", cx);
            i.set_disabled(false, cx);
        });
        self.is_add_feed_open = true;
        let fh = self.add_feed_url_input.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub fn submit_add_feed(&mut self, cx: &mut Context<Self>) {
        if self.is_adding_feed {
            return;
        }
        let lang = self.settings.language;
        let url = self.add_feed_url_input.read(cx).value().trim().to_string();
        if url.is_empty() {
            self.add_feed_feedback = Some((t(lang).add_feed_url_required.to_string(), true));
            cx.notify();
            return;
        }
        let custom_title = {
            let title = self.add_feed_title_input.read(cx).value().trim().to_string();
            if title.is_empty() { None } else { Some(title) }
        };
        let folder_id = self.add_feed_folder_id;

        self.is_adding_feed = true;
        self.add_feed_feedback = Some((t(lang).add_feed_loading.to_string(), false));
        self.add_feed_url_input
            .update(cx, |i, cx| i.set_disabled(true, cx));
        self.add_feed_title_input
            .update(cx, |i, cx| i.set_disabled(true, cx));
        cx.notify();

        let client = Arc::clone(&self.http);
        let db = self.db.clone();
        let rt = Arc::clone(&self.rt);

        cx.spawn(async move |this, cx| {
            let outcome = rt
                .spawn(async move {
                    fetch_and_add_feed(&client, &db, &url, folder_id, custom_title).await
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                this.is_adding_feed = false;
                this.add_feed_url_input
                    .update(cx, |i, cx| i.set_disabled(false, cx));
                this.add_feed_title_input
                    .update(cx, |i, cx| i.set_disabled(false, cx));

                let lang = this.settings.language;
                match outcome {
                    Ok(Ok(AddFeedOutcome::Added { feed_id, title })) => {
                        this.is_add_feed_open = false;
                        this.add_feed_feedback = None;
                        this.reload_feeds_and_folders();
                        this.select_sidebar_filter(SidebarFilter::Feed(feed_id), cx);
                        let msg = fmt0(t(lang).toast_feed_added, &title);
                        this.show_toast(msg, cx);
                    }
                    Ok(Ok(AddFeedOutcome::AlreadyExists)) => {
                        this.add_feed_feedback = Some((t(lang).err_feed_exists.to_string(), true));
                        cx.notify();
                    }
                    Ok(Err(err)) => {
                        this.add_feed_feedback = Some((err.to_string(), true));
                        cx.notify();
                    }
                    Err(err) => {
                        this.add_feed_feedback = Some((err.to_string(), true));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    // =========================================================================
    // Folders & Feeds Management
    // =========================================================================

    pub fn open_create_folder_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_modal_mode = FolderModalMode::Create;
        self.is_search_open = false;
        self.clear_active_tooltip(cx);
        self.folder_modal_input
            .update(cx, |i, cx| i.set_value("", cx));
        self.folder_modal_open = true;
        let fh = self.folder_modal_input.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub fn open_rename_folder_modal(
        &mut self,
        folder_id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.folders.iter().find(|f| f.id == folder_id) else {
            return;
        };
        let initial = folder.name.to_string();
        self.folder_modal_mode = FolderModalMode::Rename(folder_id);
        self.is_search_open = false;
        self.clear_active_tooltip(cx);
        self.folder_modal_input.update(cx, |i, cx| {
            i.set_value(initial, cx);
            i.select_all(cx);
        });
        self.folder_modal_open = true;
        let fh = self.folder_modal_input.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub fn submit_folder_modal(&mut self, cx: &mut Context<Self>) {
        let name = self.folder_modal_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let lang = self.settings.language;
        match self.folder_modal_mode {
            FolderModalMode::Create => match self.db.add_folder_unique(&name) {
                Ok(Some(_)) => {
                    self.folder_modal_open = false;
                    self.reload_feeds_and_folders();
                    self.show_toast(t(lang).toast_folder_created, cx);
                }
                Ok(None) => {
                    self.show_toast(t(lang).duplicate_folder_warning, cx);
                }
                Err(e) => self.show_toast(format!("{e}"), cx),
            },
            FolderModalMode::Rename(folder_id) => {
                if self.db.rename_folder(folder_id, &name).is_ok() {
                    self.folder_modal_open = false;
                    self.reload_feeds_and_folders();
                    self.show_toast(t(lang).toast_folder_renamed, cx);
                }
            }
        }
    }

    pub fn create_folder_from_settings_input(&mut self, cx: &mut Context<Self>) {
        let name = self
            .settings_new_folder_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if name.is_empty() {
            return;
        }
        let lang = self.settings.language;
        match self.db.add_folder_unique(&name) {
            Ok(Some(_)) => {
                self.settings_new_folder_input
                    .update(cx, |i, cx| i.set_value("", cx));
                self.reload_feeds_and_folders();
                self.show_toast(t(lang).toast_folder_created, cx);
            }
            Ok(None) => {
                self.show_toast(t(lang).duplicate_folder_warning, cx);
            }
            Err(e) => self.show_toast(format!("{e}"), cx),
        }
    }

    pub fn start_inline_feed_rename(
        &mut self,
        feed_id: i64,
        current_title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_folder_id = None;
        self.editing_feed_id = Some(feed_id);
        let title = current_title.to_string();
        self.inline_edit_input.update(cx, |i, cx| {
            i.set_value(title, cx);
            i.select_all(cx);
        });
        let fh = self.inline_edit_input.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub fn commit_inline_feed_rename(&mut self, feed_id: i64, cx: &mut Context<Self>) {
        let new_title = self.inline_edit_input.read(cx).value().trim().to_string();
        self.editing_feed_id = None;
        if !new_title.is_empty() && self.db.rename_feed(feed_id, &new_title).is_ok() {
            self.reload_feeds_and_folders();
            self.reload_articles(true, cx);
            self.show_toast(t(self.settings.language).toast_feed_renamed, cx);
        } else {
            cx.notify();
        }
    }

    pub fn start_inline_folder_rename(
        &mut self,
        folder_id: i64,
        current_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_feed_id = None;
        self.editing_folder_id = Some(folder_id);
        let name = current_name.to_string();
        self.inline_edit_input.update(cx, |i, cx| {
            i.set_value(name, cx);
            i.select_all(cx);
        });
        let fh = self.inline_edit_input.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        cx.notify();
    }

    pub fn commit_inline_folder_rename(&mut self, folder_id: i64, cx: &mut Context<Self>) {
        let new_name = self.inline_edit_input.read(cx).value().trim().to_string();
        self.editing_folder_id = None;
        if !new_name.is_empty() && self.db.rename_folder(folder_id, &new_name).is_ok() {
            self.reload_feeds_and_folders();
            self.show_toast(t(self.settings.language).toast_folder_renamed, cx);
        } else {
            cx.notify();
        }
    }

    pub fn move_feed_to_folder(
        &mut self,
        feed_id: i64,
        folder_id: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        if self.db.update_feed_folder(feed_id, folder_id).is_ok() {
            self.reload_feeds_and_folders();
            self.show_toast(t(self.settings.language).toast_feed_moved, cx);
        }
    }

    // =========================================================================
    // Destructive Actions & Database Import / Export / Reset
    // =========================================================================

    pub fn request_delete_folder(&mut self, folder_id: i64, cx: &mut Context<Self>) {
        if let Some(folder) = self.folders.iter().find(|f| f.id == folder_id) {
            self.confirm_action = Some(ConfirmAction::DeleteFolder {
                id: folder_id,
                name: folder.name.to_string(),
            });
            cx.notify();
        }
    }

    pub fn request_delete_feed(&mut self, feed_id: i64, cx: &mut Context<Self>) {
        if let Some(feed) = self.feeds.iter().find(|f| f.id == feed_id) {
            if self.settings.confirm_delete_feed {
                self.confirm_action = Some(ConfirmAction::DeleteFeed {
                    id: feed_id,
                    title: feed.title.to_string(),
                });
                cx.notify();
            } else {
                self.perform_delete_feed(feed_id, cx);
            }
        }
    }

    pub fn request_clear_database(&mut self, cx: &mut Context<Self>) {
        self.confirm_action = Some(ConfirmAction::ResetDatabase);
        cx.notify();
    }

    pub fn request_import_database(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("SQLite", &["db", "sqlite", "sqlite3"])
            .pick_file()
        else {
            return;
        };

        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("database.db")
            .to_string();

        self.confirm_action = Some(ConfirmAction::ImportDatabase { path, filename });
        cx.notify();
    }

    pub fn execute_confirm_action(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.confirm_action.take() else {
            return;
        };
        match action {
            ConfirmAction::DeleteFolder { id, .. } => {
                if self.db.delete_folder(id).is_ok() {
                    self.collapsed_folders.remove(&id);
                    self.reload_feeds_and_folders();
                    if self.is_settings_open {
                        self.db_size_bytes = self.db.database_size_bytes();
                    }
                    self.show_toast(t(self.settings.language).toast_folder_deleted, cx);
                }
            }
            ConfirmAction::DeleteFeed { id, .. } => {
                self.perform_delete_feed(id, cx);
            }
            ConfirmAction::ImportDatabase { path, .. } => {
                self.perform_import_database(&path, cx);
            }
            ConfirmAction::ResetDatabase => {
                self.perform_clear_database(cx);
            }
        }
    }

    /// Resets transient navigation, search, selection, and inline-edit state after a
    /// full database replacement or wipe.
    fn reset_workspace_view_state(&mut self, cx: &mut Context<Self>) {
        self.collapsed_folders.clear();
        self.sidebar_filter = SidebarFilter::All;
        self.tab_filter = ArticleTabFilter::All;
        self.search_query.clear();
        self.search_input.update(cx, |i, cx| i.set_value("", cx));
        self.selected_article = None;
        self.selected_article_blocks.clear();
        self.editing_feed_id = None;
        self.editing_folder_id = None;
        self.moving_feed_id = None;

        self.reload_feeds_and_folders();
        self.reload_articles(true, cx);
        self.db_size_bytes = self.db.database_size_bytes();
    }

    fn perform_import_database(&mut self, path: &Path, cx: &mut Context<Self>) {
        match self.db.import_database(path) {
            Ok(()) => {
                let imported_settings = self.db.settings();
                let prev_theme = self.settings.theme;
                let prev_lang = self.settings.language;
                let cur_sidebar = self.settings.sidebar_width;
                let cur_list = self.settings.list_width;

                self.settings = imported_settings;
                self.settings.sidebar_width = cur_sidebar;
                self.settings.list_width = cur_list;
                if self.is_settings_open {
                    self.settings_backup = Some(self.settings.clone());
                }

                if self.settings.theme != prev_theme {
                    self.apply_theme_to_inputs(self.settings.theme, cx);
                }
                if self.settings.language != prev_lang {
                    self.apply_language_to_ui(self.settings.language, cx);
                }
                self.reschedule_refresh_timer(cx);

                self.reset_workspace_view_state(cx);
                self.show_toast(t(self.settings.language).toast_db_imported, cx);

                // Clean up stale images & fetch missing favicons for imported feeds in background
                let db = self.db.clone();
                let http = Arc::clone(&self.http);
                let cache = self.image_cache.clone();
                let rt = Arc::clone(&self.rt);
                cx.spawn(async move |this, cx| {
                    let downloaded = rt
                        .spawn(async move {
                            let db_ref = db.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                let hashes = db_ref.get_all_referenced_image_hashes();
                                cache.sync_and_migrate_disk_cache(&hashes);
                            })
                            .await;
                            download_missing_favicons(http, db).await
                        })
                        .await
                        .unwrap_or(0);
                    if downloaded > 0 {
                        let _ = this.update(cx, |this, cx| {
                            this.reload_feeds_and_folders();
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            Err(err) => {
                self.show_toast(format!("{err}"), cx);
            }
        }
    }

    fn perform_clear_database(&mut self, cx: &mut Context<Self>) {
        match self.db.clear_database() {
            Ok(()) => {
                let cache = self.image_cache.clone();
                self.rt.spawn_blocking(move || {
                    cache.clear_all();
                });

                self.reset_workspace_view_state(cx);
                self.show_toast(t(self.settings.language).toast_db_cleared, cx);
            }
            Err(err) => {
                self.show_toast(format!("{err}"), cx);
            }
        }
    }

    fn perform_delete_feed(&mut self, feed_id: i64, cx: &mut Context<Self>) {
        let next_filter = if self.sidebar_filter == SidebarFilter::Feed(feed_id) {
            let idx = self.feeds.iter().position(|f| f.id == feed_id);
            match idx {
                Some(i) if i + 1 < self.feeds.len() => SidebarFilter::Feed(self.feeds[i + 1].id),
                Some(i) if i > 0 => SidebarFilter::Feed(self.feeds[i - 1].id),
                _ => SidebarFilter::All,
            }
        } else {
            self.sidebar_filter
        };

        if let Ok(candidate_urls) = self.db.delete_feed(feed_id) {
            self.purge_deleted_image_urls(&candidate_urls);
            self.sidebar_filter = next_filter;
            self.reload_feeds_and_folders();
            self.reload_articles(true, cx);
            if !self.articles.is_empty() {
                self.select_article_by_index(0, cx);
            }
            if self.is_settings_open {
                self.db_size_bytes = self.db.database_size_bytes();
            }
            self.show_toast(t(self.settings.language).toast_feed_deleted, cx);
        }
    }

    /// Removes cached images for deleted articles/feeds off the UI thread, preserving any URL
    /// that is still referenced by another remaining article.
    /// Fast-paths to 0 DB queries when none of the candidate images are cached or in-flight.
    pub(super) fn purge_deleted_image_urls(&self, candidate_urls: &[String]) {
        if candidate_urls.is_empty() {
            return;
        }
        let candidate_hashes = ImageCache::hash_urls(candidate_urls);
        if !self.image_cache.has_any_hash(&candidate_hashes) {
            return;
        }
        let db = self.db.clone();
        let cache = self.image_cache.clone();
        self.rt.spawn_blocking(move || {
            let unreferenced = db.filter_unreferenced_hashes(candidate_hashes);
            cache.remove_hashes(&unreferenced);
        });
    }

    // =========================================================================
    // Settings Lifecycle & OPML Import / Export
    // =========================================================================

    pub fn open_settings_view(&mut self, cx: &mut Context<Self>) {
        if !self.is_settings_open {
            self.settings_backup = Some(self.settings.clone());
            self.settings_tab = SettingsTab::General;
            self.settings_scroll_handle
                .set_offset(gpui::point(px(0.0), px(0.0)));
            let live_autostart = is_autostart_enabled();
            self.autostart_enabled = live_autostart;
            self.autostart_initial = live_autostart;
            if matches!(
                self.update_check_state,
                UpdateCheckState::UpToDate | UpdateCheckState::Error(_)
            ) {
                self.update_check_state = UpdateCheckState::Idle;
            }
        }
        self.open_dropdown = None;
        self.is_search_open = false;
        self.clear_active_tooltip(cx);
        self.editing_feed_id = None;
        self.editing_folder_id = None;
        self.moving_feed_id = None;
        self.db_size_bytes = self.db.database_size_bytes();
        self.is_settings_open = true;
        cx.notify();
    }

    pub fn save_settings_view(&mut self, cx: &mut Context<Self>) {
        self.settings_backup = None;
        self.is_settings_open = false;
        self.open_dropdown = None;
        self.editing_feed_id = None;
        self.editing_folder_id = None;
        self.moving_feed_id = None;

        let _ = self.db.save_settings(&self.settings);
        self.reschedule_refresh_timer(cx);

        if self.autostart_enabled != self.autostart_initial {
            if let Err(err) = set_autostart_enabled(self.autostart_enabled) {
                self.autostart_enabled = self.autostart_initial;
                self.show_toast(format!("{err}"), cx);
                return;
            }
            self.autostart_initial = self.autostart_enabled;
        }

        if let Some(days) = self.settings.cleanup_interval.as_days()
            && let Ok((deleted, expired_urls)) = self.db.cleanup_old_articles(days)
            && deleted > 0
        {
            self.purge_deleted_image_urls(&expired_urls);
            self.reload_feeds_and_folders();
            self.reload_articles(true, cx);
        }

        self.show_toast(t(self.settings.language).toast_settings_saved, cx);
    }

    pub fn cancel_settings_view(&mut self, cx: &mut Context<Self>) {
        if let Some(backup) = self.settings_backup.take() {
            let cur_sidebar = self.settings.sidebar_width;
            let cur_list = self.settings.list_width;
            let theme_changed = self.settings.theme != backup.theme;
            let lang_changed = self.settings.language != backup.language;

            self.settings = backup;
            self.settings.sidebar_width = cur_sidebar;
            self.settings.list_width = cur_list;

            if theme_changed {
                self.apply_theme_to_inputs(self.settings.theme, cx);
            }
            if lang_changed {
                self.apply_language_to_ui(self.settings.language, cx);
            }
        }
        self.autostart_enabled = self.autostart_initial;
        self.is_settings_open = false;
        self.open_dropdown = None;
        self.editing_feed_id = None;
        self.editing_folder_id = None;
        self.moving_feed_id = None;
        cx.notify();
    }

    pub(super) fn persist_panel_widths(&mut self, cx: &mut Context<Self>) {
        if let Some(backup) = &mut self.settings_backup {
            // While Settings view is open with unsaved edits, persist only the panel widths
            backup.sidebar_width = self.settings.sidebar_width;
            backup.list_width = self.settings.list_width;
            let _ = self.db.save_settings(backup);
        } else {
            let _ = self.db.save_settings(&self.settings);
        }
        cx.notify();
    }

    fn apply_theme_to_inputs(&self, mode: ThemeMode, cx: &mut Context<Self>) {
        for input in [
            &self.search_input,
            &self.add_feed_url_input,
            &self.add_feed_title_input,
            &self.folder_modal_input,
            &self.settings_new_folder_input,
            &self.inline_edit_input,
        ] {
            input.update(cx, |i, cx| i.set_theme(mode, cx));
        }
    }

    fn apply_language_to_ui(&mut self, lang: Language, cx: &mut Context<Self>) {
        let s = t(lang);
        self.search_input
            .update(cx, |i, cx| i.set_placeholder(s.search_placeholder, cx));
        self.add_feed_title_input.update(cx, |i, cx| {
            i.set_placeholder(s.add_feed_custom_title_placeholder, cx);
        });
        self.folder_modal_input
            .update(cx, |i, cx| i.set_placeholder(s.folder_placeholder, cx));
        self.settings_new_folder_input
            .update(cx, |i, cx| i.set_placeholder(s.folder_new_placeholder, cx));
        for art in &mut self.articles {
            art.formatted_date = SharedString::from(format_pub_date(art.pub_date, lang));
        }
        if let Some(sel) = &mut self.selected_article {
            sel.formatted_date = SharedString::from(format_pub_date(sel.pub_date, lang));
        }
        self.titlebar_clock = SharedString::from(format_titlebar_clock(lang));
    }

    pub fn update_theme(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.settings.theme = mode;
        self.apply_theme_to_inputs(mode, cx);
        cx.notify();
    }

    pub fn update_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.settings.language = lang;
        self.apply_language_to_ui(lang, cx);
        cx.notify();
    }

    pub fn update_refresh_interval(&mut self, interval: UpdateInterval, cx: &mut Context<Self>) {
        self.settings.update_interval = interval;
        cx.notify();
    }

    pub fn update_cleanup_interval(&mut self, interval: CleanupInterval, cx: &mut Context<Self>) {
        self.settings.cleanup_interval = interval;
        cx.notify();
    }

    pub fn import_opml(&mut self, cx: &mut Context<Self>) {
        let lang = self.settings.language;
        let Some(path) = rfd::FileDialog::new()
            .add_filter("OPML-Feeds", &["opml", "xml"])
            .pick_file()
        else {
            return;
        };

        match import_from_opml(&path) {
            Ok(items) if items.is_empty() => {
                self.show_toast(t(lang).err_opml_empty, cx);
            }
            Ok(items) => {
                let added_count = self.db.import_opml_feeds(&items).unwrap_or(0);
                self.reload_feeds_and_folders();
                if added_count > 0 {
                    if self.is_settings_open {
                        self.settings_backup = None;
                        self.is_settings_open = false;
                        let _ = self.db.save_settings(&self.settings);
                        if self.autostart_enabled != self.autostart_initial
                            && set_autostart_enabled(self.autostart_enabled).is_ok()
                        {
                            self.autostart_initial = self.autostart_enabled;
                        }
                        self.reschedule_refresh_timer(cx);
                    }
                    let msg = fmt0(t(lang).toast_opml_imported, &added_count.to_string());
                    self.show_toast(msg, cx);
                    self.refresh_feeds(cx);

                    // Download favicons for newly imported feeds in the background
                    let http = Arc::clone(&self.http);
                    let db = self.db.clone();
                    let rt = Arc::clone(&self.rt);
                    cx.spawn(async move |this, cx| {
                        let downloaded = rt
                            .spawn(async move { download_missing_favicons(http, db).await })
                            .await
                            .unwrap_or(0);
                        if downloaded > 0 {
                            let _ = this.update(cx, |this, cx| {
                                this.reload_feeds_and_folders();
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                } else {
                    self.show_toast(t(lang).toast_opml_already_exists, cx);
                }
            }
            Err(err) => {
                self.show_toast(format!("{err}"), cx);
            }
        }
    }

    pub fn export_opml(&mut self, cx: &mut Context<Self>) {
        let lang = self.settings.language;
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("subscriptions.opml")
            .add_filter("OPML-Feeds", &["opml"])
            .save_file()
        else {
            return;
        };

        match export_to_opml(&self.db, &path) {
            Ok(()) => self.show_toast(t(lang).toast_opml_exported, cx),
            Err(err) => self.show_toast(format!("{err}"), cx),
        }
    }

    pub fn export_database(&mut self, cx: &mut Context<Self>) {
        let lang = self.settings.language;
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("vals_rss_reader.db")
            .add_filter("SQLite", &["db", "sqlite", "sqlite3"])
            .save_file()
        else {
            return;
        };

        match self.db.export_database(&path) {
            Ok(()) => self.show_toast(t(lang).toast_db_exported, cx),
            Err(err) => self.show_toast(format!("{err}"), cx),
        }
    }
}
