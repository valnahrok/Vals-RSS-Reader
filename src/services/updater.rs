use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Client;
use reqwest::header::ACCEPT;
use serde::Deserialize;
use url::Url;

/// Current application version taken directly from `Cargo.toml` (single source of truth).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/valnahrok/Vals-RSS-Reader/releases/latest";
const GITHUB_RELEASES_PAGE_URL: &str = "https://github.com/valnahrok/Vals-RSS-Reader/releases";
const MAX_RELEASE_JSON_BYTES: usize = 1024 * 1024; // 1 MB safety cap for release API JSON
const MAX_INSTALLER_BYTES: usize = 150 * 1024 * 1024; // 150 MB safety cap
const MIN_INSTALLER_BYTES: usize = 512 * 1024; // 512 KB sanity floor for a real installer
const WRITE_BUFFER_BYTES: usize = 256 * 1024; // 256 KB buffered disk writes
const UPDATE_FILE_PREFIX: &str = "vRSS_update_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub release_url: String,
    pub download_url: Option<String>,
}

/// Typed, localizable errors produced during update checking, downloading, or silent launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    CheckFailed,
    NoInstallerAsset,
    UntrustedSource,
    DownloadFailed,
    SizeLimitExceeded,
    InvalidInstaller,
    DiskIo,
    LaunchCancelled,
}

impl UpdateError {
    /// Returns the `i18n::tr` key for displaying this error cleanly in German or English.
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::CheckFailed => "update_check_failed",
            Self::NoInstallerAsset => "update_err_no_asset",
            Self::UntrustedSource | Self::InvalidInstaller => "update_err_invalid_file",
            Self::DownloadFailed => "update_err_download",
            Self::SizeLimitExceeded => "update_err_size_limit",
            Self::DiskIo => "update_err_io",
            Self::LaunchCancelled => "update_err_launch",
        }
    }
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

/// Parses a semantic version string (`"v1.2.3"`, `"1.2.3"`, `"1.2"`) into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` strictly when `latest` represents a newer semantic version than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Verifies that a URL uses strictly HTTPS on GitHub's official release/asset hosts.
fn is_trusted_github_url(raw: &str) -> bool {
    Url::parse(raw.trim()).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some_and(|host| {
                host.eq_ignore_ascii_case("github.com")
                    || host
                        .len()
                        .checked_sub(b".githubusercontent.com".len())
                        .is_some_and(|pos| {
                            host.as_bytes()[pos..].eq_ignore_ascii_case(b".githubusercontent.com")
                        })
            })
    })
}

/// Selects the Windows x64 Inno Setup installer asset (`vRSS_{version}_x64.exe` preferred).
fn select_installer_url(assets: &[GitHubAsset]) -> Option<&str> {
    // 1. Primary match: exact naming convention `vRSS_{version}_x64.exe`
    if let Some(asset) = assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.starts_with("vrss_")
            && lower.ends_with("_x64.exe")
            && is_trusted_github_url(&a.browser_download_url)
    }) {
        return Some(asset.browser_download_url.as_str());
    }

    // 2. Fallback match: legacy `vRSS-Setup*.exe` or any `*x64*.exe` installer asset
    assets
        .iter()
        .find(|a| {
            let is_exe = Path::new(&a.name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
            let lower = a.name.to_ascii_lowercase();
            is_exe
                && (lower.contains("setup") || lower.contains("_x64"))
                && is_trusted_github_url(&a.browser_download_url)
        })
        .map(|a| a.browser_download_url.as_str())
}

/// Queries GitHub Releases for a newer stable release than `CURRENT_VERSION`.
/// Returns `Ok(Some(UpdateInfo))` when a newer version is available, or `Ok(None)` if up to date.
pub async fn check_for_update(client: &Client) -> Result<Option<UpdateInfo>, UpdateError> {
    let mut resp = client
        .get(GITHUB_LATEST_RELEASE_URL)
        .header(ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|_| UpdateError::CheckFailed)?;

    // 404 simply means no published GitHub Release exists yet -> treat cleanly as up to date
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }

    if !resp.status().is_success() {
        return Err(UpdateError::CheckFailed);
    }

    if let Some(len) = resp.content_length()
        && len as usize > MAX_RELEASE_JSON_BYTES
    {
        return Err(UpdateError::CheckFailed);
    }

    let mut bytes = Vec::with_capacity(
        resp.content_length()
            .map_or(8 * 1024, |l| (l as usize).min(MAX_RELEASE_JSON_BYTES)),
    );
    while let Some(chunk) = resp.chunk().await.map_err(|_| UpdateError::CheckFailed)? {
        if bytes.len().saturating_add(chunk.len()) > MAX_RELEASE_JSON_BYTES {
            return Err(UpdateError::CheckFailed);
        }
        bytes.extend_from_slice(&chunk);
    }

    let release: GitHubRelease =
        serde_json::from_slice(&bytes).map_err(|_| UpdateError::CheckFailed)?;

    if release.draft || release.prerelease {
        return Ok(None);
    }

    let version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();

    if !is_newer_version(CURRENT_VERSION, &version) {
        return Ok(None);
    }

    let release_url = if is_trusted_github_url(&release.html_url) {
        release.html_url
    } else {
        GITHUB_RELEASES_PAGE_URL.to_string()
    };

    let download_url = select_installer_url(&release.assets).map(str::to_string);

    Ok(Some(UpdateInfo {
        version,
        release_url,
        download_url,
    }))
}

/// Downloads the installer executable into `%TEMP%` with live percentage progress callbacks,
/// strict GitHub redirect validation, chunk-safe PE `MZ` verification, and buffered disk I/O.
pub async fn download_update_installer<F>(
    client: &Client,
    info: &UpdateInfo,
    mut on_progress: F,
) -> Result<PathBuf, UpdateError>
where
    F: FnMut(u8),
{
    let download_url = info
        .download_url
        .as_deref()
        .ok_or(UpdateError::NoInstallerAsset)?;

    if !is_trusted_github_url(download_url) {
        return Err(UpdateError::UntrustedSource);
    }

    let mut resp = client
        .get(download_url)
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .map_err(|_| UpdateError::DownloadFailed)?;

    // Ensure any HTTP redirect stayed strictly on trusted HTTPS GitHub asset hosts
    if !is_trusted_github_url(resp.url().as_str()) {
        return Err(UpdateError::UntrustedSource);
    }

    if !resp.status().is_success() {
        return Err(UpdateError::DownloadFailed);
    }

    let total_bytes = resp.content_length().map(|l| l as usize);
    if let Some(len) = total_bytes
        && len > MAX_INSTALLER_BYTES
    {
        return Err(UpdateError::SizeLimitExceeded);
    }

    let safe_ver: String = info
        .version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect();
    let filename = format!("{UPDATE_FILE_PREFIX}{safe_ver}_x64.exe");
    let target_path = std::env::temp_dir().join(&filename);
    let tmp_path = std::env::temp_dir().join(format!("{filename}.tmp"));

    let mut writer = tokio::task::block_in_place(|| {
        let _ = fs::remove_file(&tmp_path);
        let _ = fs::remove_file(&target_path);
        fs::File::create(&tmp_path)
            .map(|f| BufWriter::with_capacity(WRITE_BUFFER_BYTES, f))
            .map_err(|_| UpdateError::DiskIo)
    })?;

    let mut downloaded: usize = 0;
    let mut last_pct: u8 = 0;
    let mut header_buf = [0u8; 2];
    let mut header_len: usize = 0;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| UpdateError::DownloadFailed)?
    {
        if header_len < 2 {
            let take = (2 - header_len).min(chunk.len());
            header_buf[header_len..header_len + take].copy_from_slice(&chunk[..take]);
            header_len += take;
            if header_len == 2 && &header_buf != b"MZ" {
                drop(writer);
                let _ = fs::remove_file(&tmp_path);
                return Err(UpdateError::InvalidInstaller);
            }
        }

        downloaded = downloaded.saturating_add(chunk.len());
        if downloaded > MAX_INSTALLER_BYTES {
            drop(writer);
            let _ = fs::remove_file(&tmp_path);
            return Err(UpdateError::SizeLimitExceeded);
        }

        let write_ok = tokio::task::block_in_place(|| writer.write_all(&chunk));
        if write_ok.is_err() {
            drop(writer);
            let _ = fs::remove_file(&tmp_path);
            return Err(UpdateError::DiskIo);
        }

        if let Some(total) = total_bytes
            && total > 0
        {
            let pct = ((downloaded.saturating_mul(100)) / total).min(100) as u8;
            if pct != last_pct {
                last_pct = pct;
                on_progress(pct);
            }
        }
    }

    let finalize_res = tokio::task::block_in_place(|| -> Result<(), UpdateError> {
        writer.flush().map_err(|_| UpdateError::DiskIo)?;
        drop(writer);
        if header_len < 2 || &header_buf != b"MZ" || downloaded < MIN_INSTALLER_BYTES {
            let _ = fs::remove_file(&tmp_path);
            return Err(UpdateError::InvalidInstaller);
        }
        fs::rename(&tmp_path, &target_path).map_err(|_| {
            let _ = fs::remove_file(&tmp_path);
            UpdateError::DiskIo
        })
    });
    finalize_res?;

    on_progress(100);
    Ok(target_path)
}

/// Launches the downloaded Inno Setup installer in `/VERYSILENT` mode via Windows `ShellExecuteW`
/// so UAC elevation is requested cleanly and the updated app relaunches automatically afterwards.
#[cfg(windows)]
pub fn launch_silent_installer(installer_path: &Path) -> Result<(), UpdateError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn to_wide_null(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    let operation = to_wide_null(std::ffi::OsStr::new("open"));
    let file = to_wide_null(installer_path.as_os_str());
    let params = to_wide_null(std::ffi::OsStr::new(
        "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-",
    ));

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };

    // Per Win32 documentation, ShellExecuteW returns a value > 32 on success
    if (result as isize) <= 32 {
        return Err(UpdateError::LaunchCancelled);
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn launch_silent_installer(_installer_path: &Path) -> Result<(), UpdateError> {
    Err(UpdateError::LaunchCancelled)
}

/// Removes leftover `vRSS_update_*_x64.exe` files from `%TEMP%` after a completed auto-update.
pub fn cleanup_stale_update_installers() {
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(name_str) = name.to_str()
            && name_str.starts_with(UPDATE_FILE_PREFIX)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_version("1.0.0", "1.0.1"));
        assert!(is_newer_version("1.0.0", "v1.1.0"));
        assert!(is_newer_version("1.2.3", "2.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("1.2.0", "1.1.9"));
        assert!(!is_newer_version("1.0.0", "invalid"));
    }

    #[test]
    fn test_select_installer_url_prefers_versioned_x64_and_rejects_untrusted() {
        let assets = vec![
            GitHubAsset {
                name: "vRSS.exe".into(),
                browser_download_url:
                    "https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS.exe"
                        .into(),
            },
            GitHubAsset {
                name: "vRSS_1.1.0_x64.exe".into(),
                browser_download_url: "https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS_1.1.0_x64.exe"
                    .into(),
            },
        ];

        assert_eq!(
            select_installer_url(&assets),
            Some("https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS_1.1.0_x64.exe")
        );

        let untrusted = vec![GitHubAsset {
            name: "vRSS_1.1.0_x64.exe".into(),
            browser_download_url: "https://evil.example/vRSS_1.1.0_x64.exe".into(),
        }];
        assert_eq!(select_installer_url(&untrusted), None);
    }

    #[test]
    fn test_trusted_github_url_validation() {
        assert!(is_trusted_github_url(
            "https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS_1.1.0_x64.exe"
        ));
        assert!(is_trusted_github_url(
            "https://objects.githubusercontent.com/github-production-release-asset/12345"
        ));
        assert!(is_trusted_github_url(
            "https://release-assets.githubusercontent.com/github-production/asset"
        ));
        assert!(!is_trusted_github_url(
            "http://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS_1.1.0_x64.exe"
        ));
        assert!(!is_trusted_github_url("https://notgithub.com/file.exe"));
        assert!(!is_trusted_github_url("https://evil.example/vRSS_1.1.0_x64.exe"));
    }
}
