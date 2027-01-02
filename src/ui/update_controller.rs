//! Auto-update UI controller for [`ValsRssApp`].
//!
//! Coordinates startup & manual GitHub Release checks, the floating Update Pill,
//! the Release Notes modal, live download progress streaming, and clean SQLite
//! flushing right before handing off to the `/VERYSILENT` Inno Setup installer.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, px};

use crate::services::fetcher::open_external_url;
use crate::services::updater::{
    UpdateError, UpdateInfo, check_for_update, download_update_installer, launch_silent_installer,
};
use crate::ui::app::{UpdateCheckState, UpdateStatus, ValsRssApp};

impl ValsRssApp {
    /// Runs a silent background GitHub Release check 3 seconds after launch so startup
    /// stays instant while still surfacing updates promptly in the Update Pill.
    pub(super) fn spawn_startup_update_check(&self, cx: &mut Context<Self>) {
        let http = Arc::clone(&self.http);
        let rt = Arc::clone(&self.rt);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(3))
                .await;
            let update_opt = rt
                .spawn(async move { check_for_update(&http).await.ok().flatten() })
                .await
                .ok()
                .flatten();

            if let Some(info) = update_opt {
                let _ = this.update(cx, |this, cx| {
                    this.available_update = Some(info.clone());
                    this.update_check_state = UpdateCheckState::UpdateAvailable;
                    if matches!(this.update_status, UpdateStatus::Hidden) {
                        this.show_update_available(info, cx);
                    } else {
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn is_checking_update(&self) -> bool {
        self.update_check_state == UpdateCheckState::Checking
    }

    pub(crate) fn is_update_busy(&self) -> bool {
        matches!(
            self.update_status,
            UpdateStatus::Downloading { .. } | UpdateStatus::Installing { .. }
        )
    }

    pub(crate) fn update_progress_pct(&self) -> Option<u8> {
        match &self.update_status {
            UpdateStatus::Downloading { progress_pct, .. } => Some(*progress_pct),
            UpdateStatus::Installing { .. } => Some(100),
            _ => None,
        }
    }

    fn show_update_available(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if matches!(self.update_status, UpdateStatus::Hidden) {
            self.update_pill_seq += 1;
        }
        self.update_status = UpdateStatus::Available(info);
        cx.notify();
    }

    fn set_update_failed(&mut self, info: UpdateInfo, error: UpdateError, cx: &mut Context<Self>) {
        self.update_status = UpdateStatus::Failed { info, error };
        cx.notify();
    }

    /// Manually checks GitHub Releases for a newer version (triggered from Settings → Update).
    pub fn check_for_updates_manual(&mut self, cx: &mut Context<Self>) {
        if self.is_checking_update() || self.is_update_busy() {
            return;
        }
        self.update_check_state = UpdateCheckState::Checking;
        cx.notify();

        let http = Arc::clone(&self.http);
        let rt = Arc::clone(&self.rt);

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { check_for_update(&http).await })
                .await;

            let _ = this.update(cx, |this, cx| match res {
                Ok(Ok(Some(info))) => {
                    this.available_update = Some(info.clone());
                    this.update_check_state = UpdateCheckState::UpdateAvailable;
                    if !this.is_update_busy() {
                        this.show_update_available(info, cx);
                        return;
                    }
                    cx.notify();
                }
                Ok(Ok(None)) => {
                    this.available_update = None;
                    this.update_check_state = UpdateCheckState::UpToDate;
                    cx.notify();
                }
                Ok(Err(err)) => {
                    this.update_check_state = UpdateCheckState::Error(err);
                    cx.notify();
                }
                Err(_) => {
                    this.update_check_state = UpdateCheckState::Error(UpdateError::CheckFailed);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Hides the floating Update Pill unless a download or installation is currently running.
    pub fn dismiss_update_pill(&mut self, cx: &mut Context<Self>) {
        if !self.is_update_busy() {
            self.update_status = UpdateStatus::Hidden;
            cx.notify();
        }
    }

    /// Opens the scrollable Release Notes modal for the available update.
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

    /// Downloads the verified installer asset with coalesced progress updates, flushes
    /// settings + SQLite WAL, launches `/VERYSILENT` setup, and exits the app cleanly.
    pub fn start_update_install(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if self.is_update_busy() {
            return;
        }

        // Fallback when a release has no direct Windows installer asset attached
        if info.download_url.is_none() {
            open_external_url(&info.release_url);
            return;
        }

        if matches!(self.update_status, UpdateStatus::Hidden) {
            self.update_pill_seq += 1;
        }
        self.update_status = UpdateStatus::Downloading {
            info: info.clone(),
            progress_pct: 3,
        };
        cx.notify();

        let http = Arc::clone(&self.http);
        let rt = Arc::clone(&self.rt);
        let db = self.db.clone();
        let settings_snapshot = self.settings.clone();
        let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<u8>();

        // Drain queued progress ticks so the UI redraws at most once per frame burst
        cx.spawn(async move |this, cx| {
            while let Some(mut pct) = prog_rx.recv().await {
                while let Ok(newer) = prog_rx.try_recv() {
                    pct = newer;
                }
                let ok = this.update(cx, |this, cx| {
                    if let UpdateStatus::Downloading { progress_pct, .. } = &mut this.update_status
                    {
                        let next = (*progress_pct).max(pct);
                        if next != *progress_pct {
                            *progress_pct = next;
                            cx.notify();
                        }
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
}
