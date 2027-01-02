use std::path::PathBuf;

use gpui::SharedString;

/// Sidebar folder entry with pre-aggregated unread article count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: i64,
    pub name: SharedString,
    pub unread_count: usize,
}

/// Subscribed RSS/Atom/YouTube feed with cached favicon path and unread counter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub id: i64,
    pub title: SharedString,
    pub unread_count: usize,
    pub folder_id: Option<i64>,
    pub favicon_path: Option<PathBuf>,
}

/// Lightweight article metadata loaded into the virtualized article list.
/// Full HTML content is fetched lazily from SQLite only when an article is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub id: i64,
    pub feed_id: i64,
    pub title: SharedString,
    pub link: String,
    pub snippet: SharedString,
    pub author: SharedString,
    pub pub_date: i64,
    pub formatted_date: SharedString,
    pub is_read: bool,
    pub is_starred: bool,
    pub feed_title: SharedString,
    pub image_url: Option<String>,
}

/// Parsed feed entry ready for single-transaction batch insertion into SQLite.
#[derive(Debug, Clone)]
pub struct NewArticle {
    pub feed_id: i64,
    pub guid: String,
    pub title: String,
    pub link: String,
    pub snippet: String,
    pub content: String,
    pub author: String,
    pub pub_date: i64,
    pub image_url: Option<String>,
}

/// Available visual themes (mapped to static `&'static Theme` palettes in `ui::theme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    Light,
    Sepia,
    #[default]
    DarkSlate,
    DarkWarm,
}

impl ThemeMode {
    /// Parses a persisted DB theme value without heap allocations.
    pub fn from_db(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("hell") || trimmed.eq_ignore_ascii_case("light") {
            Self::Light
        } else if trimmed.eq_ignore_ascii_case("sepia") {
            Self::Sepia
        } else if trimmed.eq_ignore_ascii_case("dunkel_warm")
            || trimmed.eq_ignore_ascii_case("dark_warm")
            || trimmed.eq_ignore_ascii_case("espresso")
            || trimmed.eq_ignore_ascii_case("warm")
            || trimmed.eq_ignore_ascii_case("dunkel")
        {
            Self::DarkWarm
        } else {
            // "blau" | "slate" | "dark_slate" and any unknown legacy value default to DarkSlate
            Self::DarkSlate
        }
    }

    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Light => "hell",
            Self::Sepia => "sepia",
            Self::DarkSlate => "blau",
            Self::DarkWarm => "dunkel_warm",
        }
    }
}

/// Supported UI languages (backed by compile-time generated tables from `locales/*.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    De,
    En,
}

impl Language {
    pub fn from_db(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("en") {
            Self::En
        } else {
            Self::De
        }
    }

    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::De => "de",
            Self::En => "en",
        }
    }

    /// Maps a Windows `LANGID` (`GetUserDefaultUILanguage`) to a supported app language:
    /// German locales (`PRIMARYLANGID == 0x07`, e.g. `de-DE`, `de-AT`, `de-CH`) map to German,
    /// while English and all other locales default to English.
    pub const fn from_windows_lang_id(lang_id: u16) -> Self {
        const LANG_GERMAN: u16 = 0x07;
        if (lang_id & 0x03ff) == LANG_GERMAN {
            Self::De
        } else {
            Self::En
        }
    }

    /// Detects the operating system's current UI language for first-launch defaults.
    pub fn detect_system() -> Self {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
            let lang_id = unsafe { GetUserDefaultUILanguage() };
            Self::from_windows_lang_id(lang_id)
        }
        #[cfg(not(windows))]
        {
            for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
                if let Ok(val) = std::env::var(var) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        return if trimmed
                            .get(..2)
                            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("de"))
                        {
                            Self::De
                        } else {
                            Self::En
                        };
                    }
                }
            }
            Self::En
        }
    }
}

/// Background feed refresh schedule persisted in SQLite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateInterval {
    #[default]
    Manual,
    Min15,
    Min30,
    Hour1,
    Hour3,
}

impl UpdateInterval {
    pub fn from_db(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("15m") {
            Self::Min15
        } else if trimmed.eq_ignore_ascii_case("30m") {
            Self::Min30
        } else if trimmed.eq_ignore_ascii_case("1h") {
            Self::Hour1
        } else if trimmed.eq_ignore_ascii_case("3h") {
            Self::Hour3
        } else {
            Self::Manual
        }
    }

    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Min15 => "15m",
            Self::Min30 => "30m",
            Self::Hour1 => "1h",
            Self::Hour3 => "3h",
        }
    }

    pub const fn as_secs(self) -> Option<u64> {
        match self {
            Self::Manual => None,
            Self::Min15 => Some(15 * 60),
            Self::Min30 => Some(30 * 60),
            Self::Hour1 => Some(60 * 60),
            Self::Hour3 => Some(3 * 60 * 60),
        }
    }
}

/// Automatic retention policy for pruning old unstarred articles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CleanupInterval {
    #[default]
    Never,
    Days3,
    Week1,
    Week2,
    Month1,
}

impl CleanupInterval {
    pub fn from_db(s: &str) -> Self {
        let trimmed = s.trim();
        if trimmed.eq_ignore_ascii_case("3d") {
            Self::Days3
        } else if trimmed.eq_ignore_ascii_case("1w") {
            Self::Week1
        } else if trimmed.eq_ignore_ascii_case("2w") {
            Self::Week2
        } else if trimmed.eq_ignore_ascii_case("1m") {
            Self::Month1
        } else {
            Self::Never
        }
    }

    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Days3 => "3d",
            Self::Week1 => "1w",
            Self::Week2 => "2w",
            Self::Month1 => "1m",
        }
    }

    pub const fn as_days(self) -> Option<i64> {
        match self {
            Self::Never => None,
            Self::Days3 => Some(3),
            Self::Week1 => Some(7),
            Self::Week2 => Some(14),
            Self::Month1 => Some(30),
        }
    }
}

/// Persisted user preferences and window/panel layout geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub language: Language,
    pub update_interval: UpdateInterval,
    pub auto_mark_read: bool,
    pub cleanup_interval: CleanupInterval,
    pub confirm_delete_feed: bool,
    pub desktop_notifications: bool,
    pub sidebar_width: f32,
    pub list_width: f32,
    pub window_width: f32,
    pub window_height: f32,
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::DarkSlate,
            language: Language::detect_system(),
            update_interval: UpdateInterval::Manual,
            auto_mark_read: true,
            cleanup_interval: CleanupInterval::Never,
            confirm_delete_feed: true,
            desktop_notifications: true,
            sidebar_width: 280.0,
            list_width: 380.0,
            window_width: 1280.0,
            window_height: 820.0,
            window_x: None,
            window_y: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArticleTabFilter {
    #[default]
    All,
    Unread,
    Starred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarFilter {
    #[default]
    All,
    Feed(i64),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct GlobalCounts {
    pub unread: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_windows_lang_id_detection() {
        // German locales (de-DE, de-CH, de-AT) -> De
        assert_eq!(Language::from_windows_lang_id(0x0407), Language::De);
        assert_eq!(Language::from_windows_lang_id(0x0807), Language::De);
        assert_eq!(Language::from_windows_lang_id(0x0c07), Language::De);
        // English & international locales (en-US, en-GB, fr-FR) -> En
        assert_eq!(Language::from_windows_lang_id(0x0409), Language::En);
        assert_eq!(Language::from_windows_lang_id(0x0809), Language::En);
        assert_eq!(Language::from_windows_lang_id(0x040c), Language::En);
    }

    #[test]
    fn test_db_enum_roundtrips() {
        for mode in [
            ThemeMode::Light,
            ThemeMode::Sepia,
            ThemeMode::DarkSlate,
            ThemeMode::DarkWarm,
        ] {
            assert_eq!(ThemeMode::from_db(mode.as_db_str()), mode);
        }
        assert_eq!(ThemeMode::from_db("  SEPIA "), ThemeMode::Sepia);
        assert_eq!(ThemeMode::from_db("unknown"), ThemeMode::DarkSlate);

        for interval in [
            UpdateInterval::Manual,
            UpdateInterval::Min15,
            UpdateInterval::Min30,
            UpdateInterval::Hour1,
            UpdateInterval::Hour3,
        ] {
            assert_eq!(UpdateInterval::from_db(interval.as_db_str()), interval);
        }

        for cleanup in [
            CleanupInterval::Never,
            CleanupInterval::Days3,
            CleanupInterval::Week1,
            CleanupInterval::Week2,
            CleanupInterval::Month1,
        ] {
            assert_eq!(CleanupInterval::from_db(cleanup.as_db_str()), cleanup);
        }
    }
}
