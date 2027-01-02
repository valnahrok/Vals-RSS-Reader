use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Client;
use reqwest::header::ACCEPT;
use serde::Deserialize;
use url::Url;

use crate::models::Language;
use crate::services::i18n::t;

/// Current application version taken directly from `Cargo.toml` (single source of truth).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/valnahrok/Vals-RSS-Reader/releases/latest";
const GITHUB_RELEASES_PAGE_URL: &str = "https://github.com/valnahrok/Vals-RSS-Reader/releases";
const MAX_RELEASE_JSON_BYTES: usize = 512 * 1024; // 512 KB safety cap for release API JSON
const MAX_INSTALLER_BYTES: usize = 150 * 1024 * 1024; // 150 MB safety cap
const MIN_INSTALLER_BYTES: usize = 512 * 1024; // 512 KB sanity floor for a real installer
const WRITE_BUFFER_BYTES: usize = 256 * 1024; // 256 KB buffered disk writes
const UPDATE_FILE_PREFIX: &str = "vRSS_update_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub release_url: String,
    pub download_url: Option<String>,
    pub installer_size: u64,
    pub release_notes: String,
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
    /// Returns the localized user-facing error message from `locales/*.json`.
    pub const fn message(self, lang: Language) -> &'static str {
        let s = t(lang);
        match self {
            Self::CheckFailed => s.update_check_failed,
            Self::NoInstallerAsset => s.update_err_no_asset,
            Self::UntrustedSource | Self::InvalidInstaller => s.update_err_invalid_file,
            Self::DownloadFailed => s.update_err_download,
            Self::SizeLimitExceeded => s.update_err_size_limit,
            Self::DiskIo => s.update_err_io,
            Self::LaunchCancelled => s.update_err_launch,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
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
    #[serde(default)]
    size: u64,
}

/// Parses a semantic version string (`"v1.2.3"`, `"1.2.3"`, `"1.2"`) into `(major, minor, patch)`.
/// Requires at least `major.minor` so bare numeric tags (e.g. `"2027"`) are ignored.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    if core.is_empty() {
        return None;
    }
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Returns `true` strictly when `latest` represents a newer semantic version than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Strips inline bold (`**`) and inline-code (`` ` ``) markdown markers in a single pass.
pub fn strip_inline_markdown(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '`' {
            continue;
        }
        if ch == '*' && chars.peek() == Some(&'*') {
            chars.next();
            continue;
        }
        out.push(ch);
    }
    out
}

/// Extracts the language-specific section if a release body contains `## Deutsch` / `## English`
/// headings; otherwise returns the full release notes unchanged.
pub fn localized_release_notes(notes: &str, lang: Language) -> String {
    let mut en_lines: Vec<&str> = Vec::new();
    let mut de_lines: Vec<&str> = Vec::new();
    let mut active: Option<Language> = None;

    for line in notes.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            let heading = trimmed.trim_start_matches('#').trim().to_ascii_lowercase();
            if matches!(heading.as_str(), "deutsch" | "german" | "de")
                || heading.starts_with("deutsch ")
                || heading.starts_with("neu in ")
            {
                active = Some(Language::De);
                continue;
            }
            if matches!(heading.as_str(), "english" | "englisch" | "en")
                || heading.starts_with("english ")
                || heading.starts_with("what's new")
            {
                active = Some(Language::En);
                continue;
            }
        }
        match active {
            Some(Language::De) => de_lines.push(line),
            Some(Language::En) => en_lines.push(line),
            None => {}
        }
    }

    if !en_lines.is_empty() && !de_lines.is_empty() {
        let chosen = match lang {
            Language::De => de_lines,
            Language::En => en_lines,
        };
        return chosen.join("\n").trim().to_string();
    }

    notes.trim().to_string()
}

/// Formats a stored ISO date (`YYYY-MM-DD`) according to app language (`DD.MM.YYYY` for DE).
pub fn format_display_date(iso_date: &str, lang: Language) -> String {
    if lang == Language::De {
        let bytes = iso_date.as_bytes();
        if bytes.len() == 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
        {
            return format!(
                "{}.{}.{}",
                &iso_date[8..10],
                &iso_date[5..7],
                &iso_date[0..4]
            );
        }
    }
    iso_date.to_string()
}

/// Formats an installer byte count cleanly in megabytes (e.g. `8,5 MB` / `8.5 MB`).
#[allow(clippy::cast_precision_loss)]
pub fn format_installer_mb(bytes: u64, lang: Language) -> String {
    if bytes == 0 {
        return String::new();
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    let formatted = format!("{mb:.1} MB");
    match lang {
        Language::De => formatted.replace('.', ","),
        Language::En => formatted,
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

fn is_trusted_github_api_url(raw: &str) -> bool {
    Url::parse(raw.trim()).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case("api.github.com"))
    })
}

/// Selects the Windows x64 Inno Setup installer asset (`vRSS_{version}_x64.exe` preferred),
/// rejecting untrusted hosts and assets exceeding `MAX_INSTALLER_BYTES`.
fn select_installer_asset<'a>(assets: &'a [GitHubAsset], version: &str) -> Option<(&'a str, u64)> {
    let is_valid_asset = |a: &GitHubAsset| {
        a.size <= MAX_INSTALLER_BYTES as u64 && is_trusted_github_url(&a.browser_download_url)
    };
    let expected_exact = format!("vrss_{version}_x64.exe");

    // 1. Exact versioned naming convention `vRSS_{version}_x64.exe`
    if let Some(asset) = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&expected_exact) && is_valid_asset(a))
    {
        return Some((asset.browser_download_url.as_str(), asset.size));
    }

    // 2. General versioned naming convention `vRSS_*_x64.exe`
    if let Some(asset) = assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.starts_with("vrss_") && lower.ends_with("_x64.exe") && is_valid_asset(a)
    }) {
        return Some((asset.browser_download_url.as_str(), asset.size));
    }

    // 3. Fallback match: legacy `vRSS-Setup*.exe` or any `*x64*.exe` installer asset
    assets
        .iter()
        .find(|a| {
            let is_exe = Path::new(&a.name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
            let lower = a.name.to_ascii_lowercase();
            is_exe && (lower.contains("setup") || lower.contains("_x64")) && is_valid_asset(a)
        })
        .map(|a| (a.browser_download_url.as_str(), a.size))
}

fn sanitize_release_notes(raw: Option<String>) -> String {
    raw.unwrap_or_default()
        .replace("\r\n", "\n")
        .trim()
        .to_string()
}

fn select_update_from_release(release: GitHubRelease, current_version: &str) -> Option<UpdateInfo> {
    if release.draft || release.prerelease {
        return None;
    }

    let (major, minor, patch) = parse_semver(&release.tag_name)?;
    let version = format!("{major}.{minor}.{patch}");

    if !is_newer_version(current_version, &version) {
        return None;
    }

    let release_url = if is_trusted_github_url(&release.html_url) {
        release.html_url
    } else {
        GITHUB_RELEASES_PAGE_URL.to_string()
    };

    let (download_url, installer_size) = match select_installer_asset(&release.assets, &version) {
        Some((url, size)) => (Some(url.to_string()), size),
        None => (None, 0),
    };

    let release_notes = sanitize_release_notes(release.body);

    Some(UpdateInfo {
        version,
        release_url,
        download_url,
        installer_size,
        release_notes,
    })
}

/// Queries GitHub Releases (`releases/latest`) for a newer stable release than `CURRENT_VERSION`.
/// Returns `Ok(Some(UpdateInfo))` when a newer version is available, or `Ok(None)` if up to date.
pub async fn check_for_update(client: &Client) -> Result<Option<UpdateInfo>, UpdateError> {
    let mut resp = client
        .get(GITHUB_LATEST_RELEASE_URL)
        .header(ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|_| UpdateError::CheckFailed)?;

    if !is_trusted_github_api_url(resp.url().as_str()) {
        return Err(UpdateError::UntrustedSource);
    }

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

    Ok(select_update_from_release(release, CURRENT_VERSION))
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
        assert_eq!(parse_semver("2027"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);
    }

    #[test]
    fn test_select_installer_asset_prefers_versioned_x64_and_rejects_untrusted() {
        let assets = vec![
            GitHubAsset {
                name: "vRSS.exe".into(),
                browser_download_url:
                    "https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS.exe"
                        .into(),
                size: 24_000_000,
            },
            GitHubAsset {
                name: "vRSS_1.1.0_x64.exe".into(),
                browser_download_url: "https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS_1.1.0_x64.exe"
                    .into(),
                size: 8_900_000,
            },
        ];

        assert_eq!(
            select_installer_asset(&assets, "1.1.0"),
            Some((
                "https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS_1.1.0_x64.exe",
                8_900_000
            ))
        );

        let untrusted = vec![GitHubAsset {
            name: "vRSS_1.1.0_x64.exe".into(),
            browser_download_url: "https://evil.example/vRSS_1.1.0_x64.exe".into(),
            size: 8_900_000,
        }];
        assert_eq!(select_installer_asset(&untrusted, "1.1.0"), None);

        let oversized = vec![GitHubAsset {
            name: "vRSS_1.1.0_x64.exe".into(),
            browser_download_url: "https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS_1.1.0_x64.exe".into(),
            size: (MAX_INSTALLER_BYTES as u64) + 1,
        }];
        assert_eq!(select_installer_asset(&oversized, "1.1.0"), None);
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

    #[test]
    fn test_select_update_from_release_ignores_prerelease_and_older() {
        let rel = GitHubRelease {
            tag_name: "v1.1.0".into(),
            html_url: "https://github.com/valnahrok/Vals-RSS-Reader/releases/tag/v1.1.0".into(),
            body: Some("## What's New\n- **Fast** `updater`".into()),
            draft: false,
            prerelease: false,
            assets: vec![GitHubAsset {
                name: "vRSS_1.1.0_x64.exe".into(),
                browser_download_url: "https://github.com/valnahrok/Vals-RSS-Reader/releases/download/v1.1.0/vRSS_1.1.0_x64.exe".into(),
                size: 9_100_000,
            }],
        };

        let latest = select_update_from_release(rel, "1.0.9").expect("should detect v1.1.0");
        assert_eq!(latest.version, "1.1.0");
        assert_eq!(latest.installer_size, 9_100_000);
        assert!(latest.release_notes.contains("Fast"));

        let prerelease = GitHubRelease {
            tag_name: "v1.2.0-beta".into(),
            html_url: "https://github.com/valnahrok/Vals-RSS-Reader/releases/tag/v1.2.0-beta".into(),
            body: Some("Beta".into()),
            draft: false,
            prerelease: true,
            assets: vec![],
        };
        assert!(select_update_from_release(prerelease, "1.0.9").is_none());
    }

    #[test]
    fn test_localized_notes_markdown_strip_and_date_format() {
        let bilingual = "## Deutsch\n- Neuer **Updater**\n\n## English\n- New `Updater`";
        assert_eq!(localized_release_notes(bilingual, Language::De), "- Neuer **Updater**");
        assert_eq!(localized_release_notes(bilingual, Language::En), "- New `Updater`");
        assert_eq!(strip_inline_markdown("**Bold** and `code`"), "Bold and code");
        assert_eq!(format_display_date("2027-01-01", Language::De), "01.01.2027");
        assert_eq!(format_display_date("2027-01-01", Language::En), "2027-01-01");
    }
}
