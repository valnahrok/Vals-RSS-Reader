use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::Timelike;
use futures::stream::{self, StreamExt};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    MouseMoveEvent, MouseUpEvent, Pixels, Render, ScrollHandle, ScrollStrategy, SharedString,
    Subscription, Task, UniformListScrollHandle, Window, div, px,
};

use crate::db::Database;
use crate::models::{
    AppSettings, Article, ArticleTabFilter, CleanupInterval, Feed, Folder, GlobalCounts, Language,
    SidebarFilter, ThemeMode, UpdateInterval,
};
use crate::services::autostart::{is_autostart_enabled, set_autostart_enabled};
use crate::services::fetcher::{
    AddFeedOutcome, build_http_client, download_missing_favicons, fetch_and_add_feed,
    open_external_url, refresh_all_feeds,
};
use crate::services::html_parser::{
    ArticleBlock, extract_all_image_urls, extract_youtube_video_id, format_pub_date,
    format_titlebar_clock, is_youtube_url, parse_article_html,
};
use crate::services::i18n::{tr, tr_fmt};
use crate::services::image_cache::ImageCache;
use crate::services::notifications::notify_new_articles;
use crate::services::opml::{export_to_opml, import_from_opml};
use crate::services::updater::{
    CachedReleaseNote, UpdateError, UpdateInfo, builtin_current_patchnote,
    cleanup_stale_update_installers, download_update_installer, launch_silent_installer,
    load_cached_patchnotes, sync_updates_and_patchnotes,
};
use crate::ui::scrollbar::ScrollbarState;
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme::Theme;
use crate::ui::titlebar::render_tooltip_overlay;
use crate::ui::tooltip::{ActiveTooltip, TooltipPlacement, TooltipProbe};

const ARTICLE_PAGE_SIZE: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Feeds,
    Folders,
    Update,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenDropdown {
    Language,
    UpdateInterval,
    CleanupInterval,
    AddFeedFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderModalMode {
    Create,
    Rename(i64),
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeleteFolder { id: i64, name: String },
    DeleteFeed { id: i64, title: String },
    ImportDatabase { path: PathBuf, filename: String },
    ResetDatabase,
}

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    Hidden,
    Available(UpdateInfo),
    Downloading { info: UpdateInfo, progress_pct: u8 },
    Installing { version: String },
    Failed { info: UpdateInfo, error_key: &'static str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCheckState {
    Idle,
    Checking,
    UpToDate,
    UpdateAvailable,
    Error(&'static str),
}

#[derive(Debug, Clone, Copy)]
enum ActiveResizer {
    Sidebar { start_x: f32, start_width: f32 },
    ArticleList { start_x: f32, start_width: f32 },
}

pub struct ValsRssApp {
    pub db: Database,
    pub http: Arc<reqwest::Client>,
    pub rt: Arc<tokio::runtime::Runtime>,
    pub image_cache: ImageCache,
    image_notify_tx: tokio::sync::mpsc::UnboundedSender<()>,

    pub focus_handle: FocusHandle,
    pub settings: AppSettings,

    // Data collections
    pub folders: Vec<Folder>,
    pub feeds: Vec<Feed>,
    pub feeds_by_folder: HashMap<i64, Vec<usize>>,
    pub ungrouped_feed_indices: Vec<usize>,
    pub articles: Vec<Article>,
    pub global_counts: GlobalCounts,
    pub collapsed_folders: HashSet<i64>,

    // Filters & selection
    pub sidebar_filter: SidebarFilter,
    pub tab_filter: ArticleTabFilter,
    pub search_query: String,
    pub selected_article: Option<Article>,
    pub selected_article_blocks: Vec<ArticleBlock>,

    // Pagination & sync state
    pub has_more_articles: bool,
    pub is_loading_articles: bool,
    pub article_offset: usize,
    pub is_fetching: bool,
    pub fetching_message: String,

    // Toast notification, anchored hover tooltip, titlebar clock & auto-updater
    pub toast_message: Option<String>,
    pub(crate) toast_exiting: bool,
    pub(crate) toast_seq: u64,
    pub(crate) update_status: UpdateStatus,
    pub(crate) update_pill_seq: u64,
    pub(crate) update_check_state: UpdateCheckState,
    pub(crate) available_update: Option<UpdateInfo>,
    pub(crate) patchnotes: Vec<CachedReleaseNote>,
    pub is_update_notes_open: bool,
    hovered_tooltip_id: Option<SharedString>,
    active_tooltip: Option<ActiveTooltip>,
    tooltip_delay_task: Option<Task<()>>,
    pub(crate) titlebar_clock: SharedString,

    // Settings view (rendered inline in Reader column) + modal state
    pub is_settings_open: bool,
    pub is_search_open: bool,
    pub autostart_enabled: bool,
    autostart_initial: bool,
    settings_backup: Option<AppSettings>,
    pub settings_tab: SettingsTab,
    pub db_size_bytes: u64,
    pub open_dropdown: Option<OpenDropdown>,
    pub editing_feed_id: Option<i64>,
    pub editing_folder_id: Option<i64>,
    pub moving_feed_id: Option<i64>,

    pub is_add_feed_open: bool,
    pub is_adding_feed: bool,
    pub add_feed_folder_id: Option<i64>,
    pub add_feed_feedback: Option<(String, bool)>,

    pub folder_modal_open: bool,
    pub folder_modal_mode: FolderModalMode,

    pub confirm_action: Option<ConfirmAction>,

    // Panel resizer drag state
    active_resizer: Option<ActiveResizer>,

    // Scroll handles, virtualized uniform list & custom overlay scrollbars
    pub sidebar_scroll_handle: ScrollHandle,
    pub sidebar_scrollbar: ScrollbarState,
    pub article_list_scroll_handle: UniformListScrollHandle,
    pub article_list_scrollbar: ScrollbarState,
    pub viewer_scroll_handle: ScrollHandle,
    pub viewer_scrollbar: ScrollbarState,
    pub settings_scroll_handle: ScrollHandle,
    pub settings_scrollbar: ScrollbarState,
    pub update_notes_scroll_handle: ScrollHandle,
    pub update_notes_scrollbar: ScrollbarState,

    // Text inputs
    pub search_input: Entity<TextInput>,
    pub add_feed_url_input: Entity<TextInput>,
    pub add_feed_title_input: Entity<TextInput>,
    pub folder_modal_input: Entity<TextInput>,
    pub settings_new_folder_input: Entity<TextInput>,
    pub inline_edit_input: Entity<TextInput>,

    refresh_timer_task: Option<Task<()>>,
    search_debounce_task: Option<Task<()>>,
    toast_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for ValsRssApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ValsRssApp {
    pub fn new(db: Database, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()
                .expect("Failed to start Tokio runtime"),
        );
        let http = Arc::new(build_http_client());
        let image_cache = ImageCache::new(db.app_dir(), Arc::clone(&http));
        let (image_notify_tx, mut image_notify_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

        // Single long-lived GPUI task coalescing all background image completions (zero task churn)
        cx.spawn(async move |this, cx| {
            while image_notify_rx.recv().await.is_some() {
                while image_notify_rx.try_recv().is_ok() {}
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        let settings = db.settings();
        let lang = settings.language;
        let theme_mode = settings.theme;

        let search_input = cx.new(|cx| {
            TextInput::new(cx, tr(lang, "search_placeholder"), theme_mode)
                .with_leading_icon("icons/search.svg")
        });
        let add_feed_url_input = cx.new(|cx| {
            TextInput::new(cx, "https://example.com/feed.xml", theme_mode)
        });
        let add_feed_title_input = cx.new(|cx| {
            TextInput::new(cx, tr(lang, "add_feed_custom_title_placeholder"), theme_mode)
        });
        let folder_modal_input = cx.new(|cx| {
            TextInput::new(cx, tr(lang, "folder_placeholder"), theme_mode)
        });
        let settings_new_folder_input = cx.new(|cx| {
            TextInput::new(cx, tr(lang, "folder_new_placeholder"), theme_mode)
        });
        let inline_edit_input = cx.new(|cx| {
            TextInput::new(cx, "", theme_mode).with_compact(true)
        });

        let mut subscriptions = Vec::new();

        // Search input debounced live search
        subscriptions.push(cx.subscribe(&search_input, |this, _, event: &TextInputEvent, cx| {
            match event {
                TextInputEvent::Changed(text) => {
                    this.schedule_search(text.clone(), cx);
                }
                TextInputEvent::Submit(text) => {
                    this.search_query.clone_from(text);
                    this.reload_articles(true, cx);
                }
                TextInputEvent::Escape => {
                    this.is_search_open = false;
                    if !this.search_query.is_empty()
                        || !this.search_input.read(cx).value().is_empty()
                    {
                        this.search_input.update(cx, |i, cx| i.set_value("", cx));
                        this.search_query.clear();
                        this.reload_articles(true, cx);
                    } else {
                        cx.notify();
                    }
                }
            }
        }));

        // Add feed inputs Enter -> submit
        subscriptions.push(cx.subscribe(
            &add_feed_url_input,
            |this, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submit(_) => this.submit_add_feed(cx),
                TextInputEvent::Escape if !this.is_adding_feed => {
                    this.is_add_feed_open = false;
                    cx.notify();
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(
            &add_feed_title_input,
            |this, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submit(_) => this.submit_add_feed(cx),
                TextInputEvent::Escape if !this.is_adding_feed => {
                    this.is_add_feed_open = false;
                    cx.notify();
                }
                _ => {}
            },
        ));

        // Folder modal input Enter -> save
        subscriptions.push(cx.subscribe(
            &folder_modal_input,
            |this, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submit(_) => this.submit_folder_modal(cx),
                TextInputEvent::Escape => {
                    this.folder_modal_open = false;
                    cx.notify();
                }
                TextInputEvent::Changed(_) => {}
            },
        ));

        // Settings new folder input Enter -> create
        subscriptions.push(cx.subscribe(
            &settings_new_folder_input,
            |this, _, event: &TextInputEvent, cx| {
                if let TextInputEvent::Submit(_) = event {
                    this.create_folder_from_settings_input(cx);
                }
            },
        ));

        // Inline edit input Enter -> commit, Escape -> cancel
        subscriptions.push(cx.subscribe(
            &inline_edit_input,
            |this, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submit(_) => {
                    if let Some(fid) = this.editing_feed_id {
                        this.commit_inline_feed_rename(fid, cx);
                    } else if let Some(fid) = this.editing_folder_id {
                        this.commit_inline_folder_rename(fid, cx);
                    }
                }
                TextInputEvent::Escape => {
                    this.editing_feed_id = None;
                    this.editing_folder_id = None;
                    cx.notify();
                }
                TextInputEvent::Changed(_) => {}
            },
        ));

        // Save window geometry on close
        let db_for_close = db.clone();
        window.on_window_should_close(cx, move |window, _cx| {
            let bounds = window.bounds();
            let mut saved = db_for_close.settings();
            let win_w: f32 = bounds.size.width.into();
            let win_h: f32 = bounds.size.height.into();
            let win_x: f32 = bounds.origin.x.into();
            let win_y: f32 = bounds.origin.y.into();
            if win_w >= 800.0 && win_h >= 550.0 {
                saved.window_width = win_w;
                saved.window_height = win_h;
            }
            if (-4000.0..=8000.0).contains(&win_x) && (-2000.0..=4000.0).contains(&win_y) {
                saved.window_x = Some(win_x);
                saved.window_y = Some(win_y);
            }
            let _ = db_for_close.save_settings(&saved);
            db_for_close.checkpoint_and_optimize();
            true
        });

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let mut app = Self {
            db,
            http,
            rt,
            image_cache,
            image_notify_tx,
            focus_handle,
            settings,
            folders: Vec::new(),
            feeds: Vec::new(),
            feeds_by_folder: HashMap::new(),
            ungrouped_feed_indices: Vec::new(),
            articles: Vec::new(),
            global_counts: GlobalCounts::default(),
            collapsed_folders: HashSet::new(),
            sidebar_filter: SidebarFilter::All,
            tab_filter: ArticleTabFilter::All,
            search_query: String::new(),
            selected_article: None,
            selected_article_blocks: Vec::new(),
            has_more_articles: false,
            is_loading_articles: false,
            article_offset: 0,
            is_fetching: false,
            fetching_message: String::new(),
            toast_message: None,
            toast_exiting: false,
            toast_seq: 0,
            update_status: UpdateStatus::Hidden,
            update_pill_seq: 0,
            update_check_state: UpdateCheckState::Idle,
            available_update: None,
            patchnotes: vec![builtin_current_patchnote()],
            is_update_notes_open: false,
            hovered_tooltip_id: None,
            active_tooltip: None,
            tooltip_delay_task: None,
            titlebar_clock: SharedString::from(format_titlebar_clock(lang)),
            is_settings_open: false,
            is_search_open: false,
            autostart_enabled: false,
            autostart_initial: false,
            settings_backup: None,
            settings_tab: SettingsTab::General,
            db_size_bytes: 0,
            open_dropdown: None,
            editing_feed_id: None,
            editing_folder_id: None,
            moving_feed_id: None,
            is_add_feed_open: false,
            is_adding_feed: false,
            add_feed_folder_id: None,
            add_feed_feedback: None,
            folder_modal_open: false,
            folder_modal_mode: FolderModalMode::Create,
            confirm_action: None,
            active_resizer: None,
            sidebar_scroll_handle: ScrollHandle::new(),
            sidebar_scrollbar: ScrollbarState::default(),
            article_list_scroll_handle: UniformListScrollHandle::new(),
            article_list_scrollbar: ScrollbarState::default(),
            viewer_scroll_handle: ScrollHandle::new(),
            viewer_scrollbar: ScrollbarState::default(),
            settings_scroll_handle: ScrollHandle::new(),
            settings_scrollbar: ScrollbarState::default(),
            update_notes_scroll_handle: ScrollHandle::new(),
            update_notes_scrollbar: ScrollbarState::default(),
            search_input,
            add_feed_url_input,
            add_feed_title_input,
            folder_modal_input,
            settings_new_folder_input,
            inline_edit_input,
            refresh_timer_task: None,
            search_debounce_task: None,
            toast_task: None,
            _subscriptions: subscriptions,
        };

        // Initial synchronous fast SQLite load
        app.reload_feeds_and_folders();
        app.reload_articles(true, cx);

        // Launch background startup tasks immediately (no artificial startup delay)
        app.spawn_startup_tasks(cx);

        app
    }

    // =========================================================================
    // Startup & Background Scheduler
    // =========================================================================

    fn spawn_startup_tasks(&mut self, cx: &mut Context<Self>) {
        // 1. Cleanup deleted GUIDs, old articles, stale disk image cache + load cached patchnotes + favicons
        let db = self.db.clone();
        let http = Arc::clone(&self.http);
        let rt = Arc::clone(&self.rt);
        let image_cache = self.image_cache.clone();
        cx.spawn(async move |this, cx| {
            let (cleaned, downloaded, cached_notes) = rt
                .spawn(async move {
                    let db_clean = db.clone();
                    let cache_clean = image_cache.clone();
                    let (cleaned, cached_notes) = tokio::task::spawn_blocking(move || {
                        cleanup_stale_update_installers();
                        let notes = load_cached_patchnotes(db_clean.app_dir());
                        let _ = db_clean.cleanup_deleted_guids();
                        let deleted = db_clean
                            .settings()
                            .cleanup_interval
                            .as_days()
                            .and_then(|days| db_clean.cleanup_old_articles(days).ok())
                            .map_or(0, |(count, _)| count);
                        let referenced_hashes = db_clean.get_all_referenced_image_hashes();
                        cache_clean.sync_and_migrate_disk_cache(&referenced_hashes);
                        (deleted, notes)
                    })
                    .await
                    .unwrap_or_else(|_| (0, vec![builtin_current_patchnote()]));
                    let downloaded = download_missing_favicons(http, db).await;
                    (cleaned, downloaded, cached_notes)
                })
                .await
                .unwrap_or_else(|_| (0, 0, vec![builtin_current_patchnote()]));

            let _ = this.update(cx, |this, cx| {
                let mut changed = false;
                if this.update_check_state == UpdateCheckState::Idle && !cached_notes.is_empty() {
                    this.patchnotes = cached_notes;
                    changed = true;
                }
                if cleaned > 0 || downloaded > 0 {
                    this.reload_feeds_and_folders();
                    if cleaned > 0 {
                        this.reload_articles_preserving_active(cx);
                        return;
                    }
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();

        // 2. Immediate background startup auto-refresh (0ms delay if auto-refresh is enabled)
        if self.settings.update_interval != UpdateInterval::Manual {
            self.refresh_feeds_internal(false, cx);
        }

        // 3. Event-driven periodic auto-refresh timer (0 polling wakeups)
        self.reschedule_refresh_timer(cx);

        // 4. Minute-aligned titlebar clock updater (1 wakeup per minute on :00, zero 1s polling)
        cx.spawn(async move |this, cx| {
            loop {
                let secs_to_next_min =
                    60u64.saturating_sub(u64::from(chrono::Utc::now().second())).max(1);
                cx.background_executor()
                    .timer(Duration::from_secs(secs_to_next_min))
                    .await;
                let should_continue = this.update(cx, |this, cx| {
                    this.titlebar_clock =
                        SharedString::from(format_titlebar_clock(this.settings.language));
                    cx.notify();
                });
                if should_continue.is_err() {
                    break;
                }
            }
        })
        .detach();

        // 5. Silent background GitHub Release update & changelog sync (delayed 3s so startup stays instant)
        let http_update = Arc::clone(&self.http);
        let rt_update = Arc::clone(&self.rt);
        let app_dir_update = self.db.app_dir().to_path_buf();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(3))
                .await;
            let outcome_opt = rt_update
                .spawn(async move {
                    sync_updates_and_patchnotes(&http_update, app_dir_update)
                        .await
                        .ok()
                })
                .await
                .ok()
                .flatten();

            if let Some(outcome) = outcome_opt {
                let _ = this.update(cx, |this, cx| {
                    if !outcome.patchnotes.is_empty() {
                        this.patchnotes = outcome.patchnotes;
                    }
                    if let Some(info) = outcome.latest_update {
                        this.available_update = Some(info.clone());
                        this.update_check_state = UpdateCheckState::UpdateAvailable;
                        if matches!(this.update_status, UpdateStatus::Hidden) {
                            this.show_update_available(info, cx);
                            return;
                        }
                    } else if this.update_check_state == UpdateCheckState::Idle {
                        this.available_update = None;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // =========================================================================
    // Auto-Update Check, Download & Silent Install
    // =========================================================================

    pub(crate) fn is_checking_update(&self) -> bool {
        self.update_check_state == UpdateCheckState::Checking
    }

    pub(crate) fn is_update_busy(&self) -> bool {
        matches!(
            self.update_status,
            UpdateStatus::Downloading { .. } | UpdateStatus::Installing { .. }
        )
    }

    fn show_update_available(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if matches!(self.update_status, UpdateStatus::Hidden) {
            self.update_pill_seq += 1;
        }
        self.update_status = UpdateStatus::Available(info);
        cx.notify();
    }

    fn set_update_failed(&mut self, info: UpdateInfo, err: UpdateError, cx: &mut Context<Self>) {
        self.update_status = UpdateStatus::Failed {
            info,
            error_key: err.i18n_key(),
        };
        cx.notify();
    }

    pub fn check_for_updates_manual(&mut self, cx: &mut Context<Self>) {
        if self.is_checking_update() || self.is_update_busy() {
            return;
        }
        self.update_check_state = UpdateCheckState::Checking;
        cx.notify();

        let http = Arc::clone(&self.http);
        let rt = Arc::clone(&self.rt);
        let app_dir = self.db.app_dir().to_path_buf();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { sync_updates_and_patchnotes(&http, app_dir).await })
                .await;

            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(Ok(outcome)) => {
                        if !outcome.patchnotes.is_empty() {
                            this.patchnotes = outcome.patchnotes;
                        }
                        if let Some(info) = outcome.latest_update {
                            this.available_update = Some(info.clone());
                            this.update_check_state = UpdateCheckState::UpdateAvailable;
                            if !this.is_update_busy() {
                                this.show_update_available(info, cx);
                                return;
                            }
                        } else {
                            this.available_update = None;
                            this.update_check_state = UpdateCheckState::UpToDate;
                        }
                        cx.notify();
                    }
                    Ok(Err(err)) => {
                        this.update_check_state = UpdateCheckState::Error(err.i18n_key());
                        cx.notify();
                    }
                    Err(_) => {
                        this.update_check_state =
                            UpdateCheckState::Error(UpdateError::CheckFailed.i18n_key());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn dismiss_update_pill(&mut self, cx: &mut Context<Self>) {
        if !self.is_update_busy() {
            self.update_status = UpdateStatus::Hidden;
            cx.notify();
        }
    }

    pub fn open_update_notes_modal(&mut self, cx: &mut Context<Self>) {
        if self.available_update.is_none()
            && !matches!(
                self.update_status,
                UpdateStatus::Available(_) | UpdateStatus::Failed { .. }
            )
        {
            return;
        }
        self.is_search_open = false;
        self.open_dropdown = None;
        self.clear_active_tooltip(cx);
        self.update_notes_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));
        self.is_update_notes_open = true;
        cx.notify();
    }

    pub fn close_update_notes_modal(&mut self, cx: &mut Context<Self>) {
        if !self.is_update_busy() && self.is_update_notes_open {
            self.is_update_notes_open = false;
            cx.notify();
        }
    }

    pub fn modal_update_info(&self) -> Option<&UpdateInfo> {
        match &self.update_status {
            UpdateStatus::Available(info)
            | UpdateStatus::Downloading { info, .. }
            | UpdateStatus::Failed { info, .. } => Some(info),
            UpdateStatus::Hidden | UpdateStatus::Installing { .. } => {
                self.available_update.as_ref()
            }
        }
    }

    pub fn start_update_install(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if self.is_update_busy() {
            return;
        }

        if info.download_url.is_none() {
            open_external_url(&info.release_url);
            return;
        }

        if matches!(self.update_status, UpdateStatus::Hidden) {
            self.update_pill_seq += 1;
        }
        self.update_status = UpdateStatus::Downloading {
            info: info.clone(),
            progress_pct: 0,
        };
        cx.notify();

        let http = Arc::clone(&self.http);
        let rt = Arc::clone(&self.rt);
        let db = self.db.clone();
        let settings_snapshot = self.settings.clone();
        let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<u8>();

        // Live progress listener updating the Update Pill smoothly
        cx.spawn(async move |this, cx| {
            while let Some(mut pct) = prog_rx.recv().await {
                while let Ok(newer) = prog_rx.try_recv() {
                    pct = newer;
                }
                let ok = this.update(cx, |this, cx| {
                    if let UpdateStatus::Downloading { progress_pct, .. } = &mut this.update_status
                    {
                        *progress_pct = pct;
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        let info_for_dl = info.clone();
        cx.spawn(async move |this, cx| {
            let dl_res = rt
                .spawn(async move {
                    download_update_installer(&http, &info_for_dl, |pct| {
                        let _ = prog_tx.send(pct);
                    })
                    .await
                })
                .await
                .unwrap_or(Err(UpdateError::DownloadFailed));

            let installer_path = match dl_res {
                Ok(path) => path,
                Err(err) => {
                    let _ = this.update(cx, |this, cx| {
                        this.set_update_failed(info, err, cx);
                    });
                    return;
                }
            };

            let version_str = info.version.clone();
            let _ = this.update(cx, |this, cx| {
                this.update_status = UpdateStatus::Installing {
                    version: version_str,
                };
                cx.notify();
            });

            // Persist settings & flush SQLite WAL cleanly before launching /VERYSILENT installer
            let rt_launch = Arc::clone(&rt);
            let launch_res = rt_launch
                .spawn_blocking(move || {
                    let _ = db.save_settings(&settings_snapshot);
                    db.checkpoint_and_optimize();
                    let res = launch_silent_installer(&installer_path);
                    if res.is_err() {
                        let _ = std::fs::remove_file(&installer_path);
                    }
                    res
                })
                .await
                .unwrap_or(Err(UpdateError::LaunchCancelled));

            match launch_res {
                Ok(()) => {
                    let _ = this.update(cx, |_this, cx| {
                        cx.quit();
                    });
                }
                Err(err) => {
                    let _ = this.update(cx, |this, cx| {
                        this.set_update_failed(info, err, cx);
                    });
                }
            }
        })
        .detach();
    }

    /// Schedules (or cancels) the periodic auto-refresh timer without any polling loop.
    /// Replacing `self.refresh_timer_task` drops and immediately cancels any previous timer.
    fn reschedule_refresh_timer(&mut self, cx: &mut Context<Self>) {
        let Some(interval_secs) = self.settings.update_interval.as_secs() else {
            self.refresh_timer_task = None;
            return;
        };

        let interval = Duration::from_secs(interval_secs);
        self.refresh_timer_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let should_continue = this.update(cx, |this, cx| {
                    if !this.is_fetching {
                        this.refresh_feeds_internal(false, cx);
                    }
                });
                if should_continue.is_err() {
                    break;
                }
            }
        }));
    }

    // =========================================================================
    // Toast & Browser Utilities
    // =========================================================================

    pub fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        self.toast_message = Some(msg.into());
        self.toast_exiting = false;
        cx.notify();

        // Replacing `self.toast_task` immediately drops & cancels any previous toast timer
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            // Stay visible (~3.6s including 280ms slide-in) before sliding back up
            cx.background_executor()
                .timer(Duration::from_millis(3600))
                .await;
            let should_continue = this
                .update(cx, |this, cx| {
                    this.toast_exiting = true;
                    cx.notify();
                    true
                })
                .unwrap_or(false);

            if !should_continue {
                return;
            }

            // Wait for 260ms slide-out animation to complete before unmounting
            cx.background_executor()
                .timer(Duration::from_millis(280))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.toast_message = None;
                this.toast_exiting = false;
                cx.notify();
            });
        }));
    }

    // =========================================================================
    // Element-Anchored Hover Tooltips (positioned cleanly below/above icons)
    // =========================================================================

    pub fn tooltip_probe(
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        placement: TooltipPlacement,
        cx: &Context<Self>,
    ) -> TooltipProbe {
        TooltipProbe::new(id, text, placement, cx.entity())
    }

    #[inline]
    pub fn is_tooltip_hovered(&self, id: &SharedString) -> bool {
        self.hovered_tooltip_id.as_ref() == Some(id)
    }

    #[inline]
    pub fn tooltip_bounds_changed(&self, id: &SharedString, bounds: Bounds<Pixels>) -> bool {
        self.active_tooltip
            .as_ref()
            .is_some_and(|active| active.id == *id && active.bounds != bounds)
    }

    pub fn on_tooltip_hover_enter(
        &mut self,
        id: &SharedString,
        text: &SharedString,
        bounds: Bounds<Pixels>,
        placement: TooltipPlacement,
        cx: &mut Context<Self>,
    ) {
        if self.hovered_tooltip_id.as_ref() == Some(id) {
            // Keep anchor bounds fresh if the layout shifted while hovering
            if let Some(active) = &mut self.active_tooltip
                && active.id == *id
                && active.bounds != bounds
            {
                active.bounds = bounds;
                cx.notify();
            }
            return;
        }

        self.hovered_tooltip_id = Some(id.clone());
        let tooltip = ActiveTooltip {
            id: id.clone(),
            text: text.clone(),
            bounds,
            placement,
        };

        // If a tooltip is already visible (sliding across adjacent toolbar icons), switch instantly
        if self.active_tooltip.is_some() {
            self.tooltip_delay_task = None;
            self.active_tooltip = Some(tooltip);
            cx.notify();
            return;
        }

        let target_id = id.clone();
        self.tooltip_delay_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(280))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.hovered_tooltip_id.as_ref() == Some(&target_id) {
                    this.active_tooltip = Some(tooltip);
                    cx.notify();
                }
            });
        }));
    }

    pub fn on_tooltip_hover_leave(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if self.hovered_tooltip_id.as_ref() != Some(id) {
            return;
        }
        self.hovered_tooltip_id = None;
        self.tooltip_delay_task = None;
        if self.active_tooltip.take().is_some() {
            cx.notify();
        }
    }

    pub fn clear_active_tooltip(&mut self, cx: &mut Context<Self>) {
        self.hovered_tooltip_id = None;
        self.tooltip_delay_task = None;
        if self.active_tooltip.take().is_some() {
            cx.notify();
        }
    }

    // =========================================================================
    // Data Reloading & Image Prefetch
    // =========================================================================

    pub fn reload_feeds_and_folders(&mut self) {
        if let Ok(snapshot) = self.db.load_sidebar_snapshot() {
            self.folders = snapshot.folders;
            self.feeds = snapshot.feeds;
            self.global_counts = snapshot.global_counts;
            self.rebuild_sidebar_index();
        }
    }

    fn rebuild_sidebar_index(&mut self) {
        self.feeds_by_folder.clear();
        self.ungrouped_feed_indices.clear();
        for (idx, feed) in self.feeds.iter().enumerate() {
            if let Some(fid) = feed.folder_id {
                self.feeds_by_folder.entry(fid).or_default().push(idx);
            } else {
                self.ungrouped_feed_indices.push(idx);
            }
        }
    }

    /// O(1) in-memory unread counter update for instant UI responsiveness without hitting SQLite.
    fn adjust_unread_count(&mut self, feed_id: i64, delta: isize) {
        if delta == 0 {
            return;
        }
        let mut folder_id = None;
        if let Some(feed) = self.feeds.iter_mut().find(|f| f.id == feed_id) {
            feed.unread_count = feed.unread_count.saturating_add_signed(delta);
            folder_id = feed.folder_id;
        }
        if let Some(fid) = folder_id
            && let Some(folder) = self.folders.iter_mut().find(|f| f.id == fid)
        {
            folder.unread_count = folder.unread_count.saturating_add_signed(delta);
        }
        self.global_counts.unread = self.global_counts.unread.saturating_add_signed(delta);
    }

    pub fn reload_articles(&mut self, reset: bool, cx: &mut Context<Self>) {
        self.reload_articles_inner(reset, false, cx);
    }

    /// Refreshes the article list after a background sync without ever kicking the user
    /// out of the article they are currently reading.
    fn reload_articles_preserving_active(&mut self, cx: &mut Context<Self>) {
        self.reload_articles_inner(true, true, cx);
    }

    fn reload_articles_inner(
        &mut self,
        reset: bool,
        preserve_active_reader: bool,
        cx: &mut Context<Self>,
    ) {
        if reset {
            self.article_offset = 0;
        }
        self.is_loading_articles = true;

        let feed_id = match self.sidebar_filter {
            SidebarFilter::All => None,
            SidebarFilter::Feed(fid) => Some(fid),
        };

        let mut fetched = self
            .db
            .get_articles_metadata(
                feed_id,
                self.tab_filter,
                &self.search_query,
                ARTICLE_PAGE_SIZE,
                self.article_offset,
            )
            .unwrap_or_default();

        self.has_more_articles = fetched.len() == ARTICLE_PAGE_SIZE;

        let batch_start = if reset { 0 } else { self.articles.len() };
        if reset {
            let prev_selected = self.selected_article.clone();
            if let Some(sel) = prev_selected {
                if let Some(updated) = fetched.iter().find(|a| a.id == sel.id).cloned() {
                    self.selected_article = Some(updated);
                } else if preserve_active_reader {
                    // Keep the article the user is actively reading visible in the reader
                    // (and re-insert into the list if it belongs to the current feed filter)
                    let matches_feed = feed_id.is_none_or(|fid| sel.feed_id == fid);
                    if matches_feed && self.tab_filter == ArticleTabFilter::Unread {
                        let insert_pos = fetched
                            .iter()
                            .position(|a| a.pub_date <= sel.pub_date)
                            .unwrap_or(fetched.len());
                        fetched.insert(insert_pos, sel);
                    }
                } else {
                    self.selected_article = None;
                    self.selected_article_blocks.clear();
                }
            }
            self.articles = fetched;
        } else {
            self.articles.extend(fetched);
        }

        self.article_offset = self.articles.len();
        self.is_loading_articles = false;

        if reset && !preserve_active_reader {
            self.article_list_scroll_handle
                .0
                .borrow()
                .base_handle
                .set_offset(gpui::point(px(0.0), px(0.0)));
        }

        // Trigger parallel background thumbnail downloads for the newly loaded batch
        let new_slice = &self.articles[batch_start..];
        let thumb_urls: Vec<String> = new_slice
            .iter()
            .take(50)
            .filter_map(|a| a.image_url.clone())
            .collect();
        self.prefetch_images(thumb_urls, 10);

        // Also lookahead-prefetch inline HTML images for the top 10 newly loaded articles
        let top_ids: Vec<i64> = new_slice.iter().take(10).map(|a| a.id).collect();
        self.prefetch_article_inline_images(top_ids);

        cx.notify();
    }

    pub fn article_list_item_count(&self) -> usize {
        self.articles.len() + usize::from(self.has_more_articles && !self.is_loading_articles)
    }

    pub fn load_more_articles(&mut self, cx: &mut Context<Self>) {
        if !self.has_more_articles || self.is_loading_articles {
            return;
        }
        self.reload_articles(false, cx);
    }

    fn prefetch_images(&self, urls: Vec<String>, concurrency: usize) {
        let mut to_fetch = Vec::new();
        for u in urls {
            if self.image_cache.try_begin_fetch(&u) {
                to_fetch.push(u);
            }
        }
        if !to_fetch.is_empty() {
            self.spawn_image_fetches(to_fetch, concurrency);
        }
    }

    /// Lazily queues missing thumbnail downloads for the currently visible article list range
    /// plus a small lookahead buffer (O(1) in-memory check, zero allocation when already cached).
    pub(crate) fn prefetch_visible_thumbnails(&self, visible_range: std::ops::Range<usize>) {
        if self.articles.is_empty() || visible_range.start >= self.articles.len() {
            return;
        }
        let end = visible_range
            .end
            .saturating_add(16)
            .min(self.articles.len());
        let mut to_fetch = Vec::new();
        for art in &self.articles[visible_range.start..end] {
            if let Some(url) = art.image_url.as_deref()
                && self.image_cache.try_begin_fetch(url)
            {
                to_fetch.push(url.to_string());
            }
        }
        if !to_fetch.is_empty() {
            self.spawn_image_fetches(to_fetch, 10);
        }
    }

    fn spawn_image_fetches(&self, to_fetch: Vec<String>, concurrency: usize) {
        let cache = self.image_cache.clone();
        let rt = Arc::clone(&self.rt);
        let tx = self.image_notify_tx.clone();

        // Run all HTTP image fetches concurrently in Tokio; signals the single central GPUI listener
        rt.spawn(async move {
            stream::iter(to_fetch)
                .for_each_concurrent(concurrency, |url| {
                    let c = cache.clone();
                    let tx = tx.clone();
                    async move {
                        c.fetch_image(url).await;
                        let _ = tx.send(());
                    }
                })
                .await;
        });
    }

    /// Background lookahead prefetcher: extracts inline `<img>` URLs from neighboring articles
    /// off the UI thread and warms the image cache so switching articles shows images at 0ms latency.
    fn prefetch_article_inline_images(&self, article_ids: Vec<i64>) {
        if article_ids.is_empty() {
            return;
        }
        let db = self.db.clone();
        let cache = self.image_cache.clone();
        let rt = Arc::clone(&self.rt);
        let tx = self.image_notify_tx.clone();

        rt.spawn(async move {
            let urls = tokio::task::spawn_blocking(move || {
                let contents = db.get_article_contents_batch(&article_ids);
                let mut urls = Vec::new();
                for html in contents {
                    for u in extract_all_image_urls(&html).into_iter().take(3) {
                        urls.push(u);
                    }
                }
                urls
            })
            .await
            .unwrap_or_default();

            let to_fetch: Vec<String> = urls
                .into_iter()
                .filter(|u| cache.try_begin_fetch(u))
                .collect();

            stream::iter(to_fetch)
                .for_each_concurrent(8, |url| {
                    let c = cache.clone();
                    let tx = tx.clone();
                    async move {
                        c.fetch_image(url).await;
                        let _ = tx.send(());
                    }
                })
                .await;
        });
    }

    fn schedule_search(&mut self, query: String, cx: &mut Context<Self>) {
        // Replacing `self.search_debounce_task` cancels any pending debounce timer immediately
        self.search_debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.search_query = query;
                this.reload_articles(true, cx);
            });
        }));
    }

    // =========================================================================
    // Filters & Article Interactions
    // =========================================================================

    pub fn select_sidebar_filter(&mut self, filter: SidebarFilter, cx: &mut Context<Self>) {
        self.sidebar_filter = filter;
        if filter == SidebarFilter::All {
            self.tab_filter = ArticleTabFilter::All;
        }
        self.reload_articles(true, cx);
        if filter == SidebarFilter::All && !self.articles.is_empty() {
            self.select_article_by_index(0, cx);
        }
    }

    pub fn set_tab_filter(&mut self, tab: ArticleTabFilter, cx: &mut Context<Self>) {
        self.tab_filter = tab;
        self.reload_articles(true, cx);
    }

    pub fn toggle_folder_collapsed(&mut self, folder_id: i64, cx: &mut Context<Self>) {
        if !self.collapsed_folders.remove(&folder_id) {
            self.collapsed_folders.insert(folder_id);
        }
        cx.notify();
    }

    pub fn select_article_by_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(mut article) = self.articles.get(index).cloned() else {
            return;
        };

        let art_id = article.id;

        // In the Unread tab, remove any previously read article(s) only once focus moves to another article
        if self.tab_filter == ArticleTabFilter::Unread {
            let prev_id = self.selected_article.as_ref().map(|a| a.id);
            if prev_id != Some(art_id) {
                self.articles.retain(|a| a.id == art_id || !a.is_read);
                self.article_offset = self.articles.len();
            }
        }

        let content = self
            .db
            .get_article_content(art_id)
            .unwrap_or_default();
        let blocks = parse_article_html(&content);

        // Prefetch any inline images or YouTube thumbnail
        let mut img_urls: Vec<String> = blocks
            .iter()
            .filter_map(|b| match b {
                ArticleBlock::Image { url, .. } => Some(url.clone()),
                _ => None,
            })
            .collect();
        if is_youtube_url(&article.link)
            && let Some(u) = article.image_url.clone().or_else(|| {
                extract_youtube_video_id(&article.link)
                    .map(|id| format!("https://img.youtube.com/vi/{id}/hqdefault.jpg"))
            })
        {
            img_urls.push(u);
        }
        self.prefetch_images(img_urls, 12);

        // Warm inline images of the next 5 (and previous 1) articles in the background
        if let Some(cur_pos) = self.articles.iter().position(|a| a.id == art_id) {
            let mut neighbor_ids = Vec::with_capacity(6);
            for offset in 1..=5 {
                if let Some(next) = self.articles.get(cur_pos + offset) {
                    neighbor_ids.push(next.id);
                }
            }
            if cur_pos > 0
                && let Some(prev) = self.articles.get(cur_pos - 1)
            {
                neighbor_ids.push(prev.id);
            }
            self.prefetch_article_inline_images(neighbor_ids);
        }

        let was_unread = !article.is_read;

        if self.settings.auto_mark_read && was_unread {
            let _ = self.db.set_read_status(art_id, true);
            article.is_read = true;
            if let Some(item) = self.articles.iter_mut().find(|a| a.id == art_id) {
                item.is_read = true;
            }
            self.adjust_unread_count(article.feed_id, -1);
        }

        self.selected_article = Some(article);
        self.selected_article_blocks = blocks;
        self.viewer_scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
        if let Some(final_idx) = self.articles.iter().position(|a| a.id == art_id) {
            self.article_list_scroll_handle
                .scroll_to_item(final_idx, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    pub fn toggle_article_read(&mut self, article_id: i64, is_read: bool, cx: &mut Context<Self>) {
        let mut changed_feed_id = None;
        let _ = self.db.set_read_status(article_id, is_read);
        if let Some(art) = self.articles.iter_mut().find(|a| a.id == article_id)
            && art.is_read != is_read
        {
            changed_feed_id = Some(art.feed_id);
            art.is_read = is_read;
        }
        if let Some(sel) = self.selected_article.as_mut()
            && sel.id == article_id
        {
            if changed_feed_id.is_none() && sel.is_read != is_read {
                changed_feed_id = Some(sel.feed_id);
            }
            sel.is_read = is_read;
        }
        if is_read
            && self.tab_filter == ArticleTabFilter::Unread
            && self.selected_article.as_ref().map(|a| a.id) != Some(article_id)
        {
            self.articles.retain(|a| a.id != article_id);
            self.article_offset = self.articles.len();
        }
        if let Some(fid) = changed_feed_id {
            self.adjust_unread_count(fid, if is_read { -1 } else { 1 });
        }
        cx.notify();
    }

    pub fn toggle_article_starred(
        &mut self,
        article_id: i64,
        is_starred: bool,
        cx: &mut Context<Self>,
    ) {
        let _ = self.db.set_starred_status(article_id, is_starred);
        if let Some(art) = self.articles.iter_mut().find(|a| a.id == article_id) {
            art.is_starred = is_starred;
        }
        if let Some(sel) = self.selected_article.as_mut()
            && sel.id == article_id
        {
            sel.is_starred = is_starred;
        }
        if !is_starred && self.tab_filter == ArticleTabFilter::Starred {
            self.articles.retain(|a| a.id != article_id);
            self.article_offset = self.articles.len();
        }
        cx.notify();
    }

    pub fn delete_article(&mut self, article_id: i64, cx: &mut Context<Self>) {
        let Some(idx) = self.articles.iter().position(|a| a.id == article_id) else {
            return;
        };

        let fallback_idx = if idx + 1 < self.articles.len() {
            Some(idx)
        } else if idx > 0 {
            Some(idx - 1)
        } else {
            None
        };

        // Optimistic UI removal (0ms latency)
        let removed = self.articles.remove(idx);
        self.article_offset = self.articles.len();

        if let Ok(candidate_urls) = self.db.delete_article(article_id) {
            self.purge_deleted_image_urls(&candidate_urls);
        }
        if !removed.is_read {
            self.adjust_unread_count(removed.feed_id, -1);
        }

        if self.selected_article.as_ref().map(|a| a.id) == Some(article_id) {
            if let Some(next_idx) = fallback_idx
                && next_idx < self.articles.len()
            {
                self.select_article_by_index(next_idx, cx);
                return;
            }
            self.selected_article = None;
            self.selected_article_blocks.clear();
        }

        cx.notify();
    }

    pub fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        let feed_id = match self.sidebar_filter {
            SidebarFilter::All => None,
            SidebarFilter::Feed(fid) => Some(fid),
        };
        if self.db.mark_all_read(feed_id).is_ok() {
            self.reload_feeds_and_folders();
            self.reload_articles(true, cx);
            let msg = tr(self.settings.language, "toast_mark_all_read").to_string();
            self.show_toast(msg, cx);
        }
    }

    // =========================================================================
    // Feed Sync & Add Feed
    // =========================================================================

    pub fn refresh_feeds(&mut self, cx: &mut Context<Self>) {
        self.reschedule_refresh_timer(cx);
        self.refresh_feeds_internal(true, cx);
    }

    fn refresh_feeds_internal(&mut self, show_noop_toast: bool, cx: &mut Context<Self>) {
        if self.is_fetching {
            return;
        }
        self.is_fetching = true;
        self.fetching_message = tr(self.settings.language, "refreshing").to_string();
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
                            tr_fmt(lang, "toast_sync_done_new", &outcome.new_articles.to_string());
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
                            this.show_toast(tr(lang, "toast_sync_done_none"), cx);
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
            self.add_feed_feedback = Some((tr(lang, "add_feed_url_required").to_string(), true));
            cx.notify();
            return;
        }
        let custom_title = {
            let t = self.add_feed_title_input.read(cx).value().trim().to_string();
            if t.is_empty() { None } else { Some(t) }
        };
        let folder_id = self.add_feed_folder_id;

        self.is_adding_feed = true;
        self.add_feed_feedback = Some((tr(lang, "add_feed_loading").to_string(), false));
        self.add_feed_url_input.update(cx, |i, cx| i.set_disabled(true, cx));
        self.add_feed_title_input.update(cx, |i, cx| i.set_disabled(true, cx));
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
                this.add_feed_url_input.update(cx, |i, cx| i.set_disabled(false, cx));
                this.add_feed_title_input.update(cx, |i, cx| i.set_disabled(false, cx));

                let lang = this.settings.language;
                match outcome {
                    Ok(Ok(AddFeedOutcome::Added { feed_id, title })) => {
                        this.is_add_feed_open = false;
                        this.add_feed_feedback = None;
                        this.reload_feeds_and_folders();
                        this.select_sidebar_filter(SidebarFilter::Feed(feed_id), cx);
                        let msg = tr_fmt(lang, "toast_feed_added", &title);
                        this.show_toast(msg, cx);
                    }
                    Ok(Ok(AddFeedOutcome::AlreadyExists)) => {
                        this.add_feed_feedback =
                            Some((tr(lang, "err_feed_exists").to_string(), true));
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
        self.folder_modal_input.update(cx, |i, cx| i.set_value("", cx));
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
                    self.show_toast(tr(lang, "toast_folder_created"), cx);
                }
                Ok(None) => {
                    self.show_toast(tr(lang, "duplicate_folder_warning"), cx);
                }
                Err(e) => self.show_toast(format!("{e}"), cx),
            },
            FolderModalMode::Rename(folder_id) => {
                if self.db.rename_folder(folder_id, &name).is_ok() {
                    self.folder_modal_open = false;
                    self.reload_feeds_and_folders();
                    self.show_toast(tr(lang, "toast_folder_renamed"), cx);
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
                self.show_toast(tr(lang, "toast_folder_created"), cx);
            }
            Ok(None) => {
                self.show_toast(tr(lang, "duplicate_folder_warning"), cx);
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
            self.show_toast(tr(self.settings.language, "toast_feed_renamed"), cx);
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
            self.show_toast(tr(self.settings.language, "toast_folder_renamed"), cx);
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
            self.show_toast(tr(self.settings.language, "toast_feed_moved"), cx);
        }
    }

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
                    self.show_toast(tr(self.settings.language, "toast_folder_deleted"), cx);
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

    fn perform_import_database(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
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
                self.show_toast(tr(self.settings.language, "toast_db_imported"), cx);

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
                self.show_toast(tr(self.settings.language, "toast_db_cleared"), cx);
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
            self.show_toast(tr(self.settings.language, "toast_feed_deleted"), cx);
        }
    }

    /// Removes cached images for deleted articles/feeds off the UI thread, preserving any URL
    /// that is still referenced by another remaining article.
    /// Fast-paths to 0 DB queries when none of the candidate images are cached or in-flight.
    fn purge_deleted_image_urls(&self, candidate_urls: &[String]) {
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
    // Settings & OPML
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

        self.show_toast(tr(self.settings.language, "toast_settings_saved"), cx);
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

    fn persist_panel_widths(&mut self, cx: &mut Context<Self>) {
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
        self.search_input
            .update(cx, |i, cx| i.set_placeholder(tr(lang, "search_placeholder"), cx));
        self.add_feed_title_input.update(cx, |i, cx| {
            i.set_placeholder(tr(lang, "add_feed_custom_title_placeholder"), cx);
        });
        self.folder_modal_input
            .update(cx, |i, cx| i.set_placeholder(tr(lang, "folder_placeholder"), cx));
        self.settings_new_folder_input
            .update(cx, |i, cx| i.set_placeholder(tr(lang, "folder_new_placeholder"), cx));
        for art in &mut self.articles {
            art.formatted_date = gpui::SharedString::from(format_pub_date(art.pub_date, lang));
        }
        if let Some(sel) = &mut self.selected_article {
            sel.formatted_date = gpui::SharedString::from(format_pub_date(sel.pub_date, lang));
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
                self.show_toast(tr(lang, "err_opml_empty"), cx);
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
                    let msg = tr_fmt(lang, "toast_opml_imported", &added_count.to_string());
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
                    self.show_toast(tr(lang, "toast_opml_already_exists"), cx);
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
            Ok(()) => self.show_toast(tr(lang, "toast_opml_exported"), cx),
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
            Ok(()) => self.show_toast(tr(lang, "toast_db_exported"), cx),
            Err(err) => self.show_toast(format!("{err}"), cx),
        }
    }

    pub fn toggle_search_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_search_open = !self.is_search_open;
        if self.is_search_open {
            let fh = self.search_input.read(cx).focus_handle(cx);
            fh.focus(window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub fn clear_and_close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_text = !self.search_query.is_empty()
            || !self.search_input.read(cx).value().is_empty();
        self.is_search_open = false;
        self.focus_handle.focus(window, cx);
        if had_text {
            self.search_input.update(cx, |i, cx| i.set_value("", cx));
            self.search_query.clear();
            self.reload_articles(true, cx);
        } else {
            cx.notify();
        }
    }

    // =========================================================================
    // Keyboard Shortcuts & Panel Resizing
    // =========================================================================

    fn handle_root_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;

        if ctrl && (key == "f" || key == "F") {
            if !self.is_search_open {
                self.is_search_open = true;
            }
            let fh = self.search_input.read(cx).focus_handle(cx);
            fh.focus(window, cx);
            cx.notify();
            cx.stop_propagation();
            return;
        }

        if key == "escape" {
            if self.is_update_notes_open {
                self.close_update_notes_modal(cx);
                return;
            }
            if self.confirm_action.is_some() {
                self.confirm_action = None;
                cx.notify();
                return;
            }
            if self.folder_modal_open {
                self.folder_modal_open = false;
                cx.notify();
                return;
            }
            if self.is_add_feed_open && !self.is_adding_feed {
                self.is_add_feed_open = false;
                cx.notify();
                return;
            }
            if self.is_search_open {
                self.is_search_open = false;
                cx.notify();
                return;
            }
            if self.is_settings_open {
                self.cancel_settings_view(cx);
                return;
            }
            return;
        }

        // Ignore navigation shortcuts while any modal is open
        if self.is_update_notes_open
            || self.confirm_action.is_some()
            || self.folder_modal_open
            || self.is_add_feed_open
            || self.is_settings_open
        {
            return;
        }

        match key {
            "delete" => {
                if let Some(sel) = &self.selected_article {
                    let id = sel.id;
                    self.delete_article(id, cx);
                }
            }
            "down" => {
                if self.articles.is_empty() {
                    return;
                }
                let cur = self
                    .selected_article
                    .as_ref()
                    .and_then(|sel| self.articles.iter().position(|a| a.id == sel.id));
                let next = match cur {
                    Some(i) if i + 1 < self.articles.len() => i + 1,
                    Some(i) => i,
                    None => 0,
                };
                self.select_article_by_index(next, cx);
                cx.stop_propagation();
            }
            "up" => {
                if self.articles.is_empty() {
                    return;
                }
                let cur = self
                    .selected_article
                    .as_ref()
                    .and_then(|sel| self.articles.iter().position(|a| a.id == sel.id));
                if let Some(i) = cur
                    && i > 0
                {
                    self.select_article_by_index(i - 1, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(resizer) = self.active_resizer else {
            return;
        };
        let cur_x: f32 = event.position.x.into();
        match resizer {
            ActiveResizer::Sidebar {
                start_x,
                start_width,
            } => {
                self.settings.sidebar_width = (start_width + (cur_x - start_x)).clamp(180.0, 500.0);
                cx.notify();
            }
            ActiveResizer::ArticleList {
                start_x,
                start_width,
            } => {
                self.settings.list_width = (start_width + (cur_x - start_x)).clamp(250.0, 600.0);
                cx.notify();
            }
        }
    }

    fn handle_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_resizer.take().is_some() {
            self.persist_panel_widths(cx);
        }
    }
}

impl Render for ValsRssApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_mode(self.settings.theme);
        let modal_layers = self.render_modals(theme, cx);

        div()
            .id("vals-rss-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_root_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.is_search_open {
                        this.is_search_open = false;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.clear_active_tooltip(cx);
            }))
            .relative()
            .size_full()
            .bg(theme.bg_dark)
            .text_color(theme.text_main)
            .font_family("Inter")
            .font_weight(FontWeight::MEDIUM)
            .flex()
            .flex_col()
            .overflow_hidden()
            // Custom Titlebar
            .child(self.render_custom_titlebar(window, theme, cx))
            // Main 3-column workspace below custom titlebar
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    // Column 1: Sidebar
                    .child(self.render_sidebar(theme, cx))
                    // Resizer 1
                    .child(
                        div()
                            .id("resizer-sidebar")
                            .w(px(4.0))
                            .h_full()
                            .flex_shrink_0()
                            .bg(theme.border_glass)
                            .cursor_col_resize()
                            .hover(|h| h.bg(theme.accent))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &gpui::MouseDownEvent, _, _| {
                                    let x: f32 = event.position.x.into();
                                    this.active_resizer = Some(ActiveResizer::Sidebar {
                                        start_x: x,
                                        start_width: this.settings.sidebar_width,
                                    });
                                }),
                            ),
                    )
                    // Column 2: Article List
                    .child(self.render_article_list(theme, cx))
                    // Resizer 2
                    .child(
                        div()
                            .id("resizer-list")
                            .w(px(4.0))
                            .h_full()
                            .flex_shrink_0()
                            .bg(theme.border_glass)
                            .cursor_col_resize()
                            .hover(|h| h.bg(theme.accent))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &gpui::MouseDownEvent, _, _| {
                                    let x: f32 = event.position.x.into();
                                    this.active_resizer = Some(ActiveResizer::ArticleList {
                                        start_x: x,
                                        start_width: this.settings.list_width,
                                    });
                                }),
                            ),
                    )
                    // Column 3: Inline Settings View or Article Reader
                    .child(if self.is_settings_open {
                        self.render_settings_view(theme, cx).into_any_element()
                    } else {
                        self.render_article_viewer(theme, cx).into_any_element()
                    })
                    // Modals Layer (Add Feed, Folder, Confirm dialogs)
                    .children(modal_layers),
            )
            // Floating Search Bar Popover (drops cleanly right below the Titlebar Search Icon)
            .when(self.is_search_open, |el| {
                el.child(self.render_search_popover(theme, cx))
            })
            // Auto-Update Pill (centered directly beneath custom titlebar; hidden while Release Notes modal is open)
            .when(
                !self.is_update_notes_open && !matches!(self.update_status, UpdateStatus::Hidden),
                |el| el.child(self.render_update_pill(theme, cx)),
            )
            // Element-Anchored Hover Tooltip Overlay (cleanly below/above icon, never on cursor)
            .when_some(self.active_tooltip.clone(), |el, tip| {
                el.child(render_tooltip_overlay(tip, theme))
            })
            // Global Toast Overlay (slides down cleanly under the custom titlebar)
            .when_some(self.toast_message.clone(), |el, msg| {
                el.child(self.render_toast_overlay(msg, theme))
            })
    }
}
