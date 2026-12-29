use std::path::PathBuf;

use gpui::SharedString;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: i64,
    pub name: SharedString,
    pub unread_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub id: i64,
    pub title: SharedString,
    pub unread_count: usize,
    pub folder_id: Option<i64>,
    pub favicon_path: Option<PathBuf>,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    Light,
    Sepia,
    #[default]
    DarkSlate,
    DarkWarm,
}

impl ThemeMode {
    pub fn from_db(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "hell" | "light" => Self::Light,
            "sepia" => Self::Sepia,
            "dunkel_warm" | "dark_warm" | "espresso" | "warm" | "dunkel" => Self::DarkWarm,
            // "blau" | "slate" | "dark_slate" and any unknown legacy value default to DarkSlate
            _ => Self::DarkSlate,
        }
    }

    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Light => "hell",
            Self::Sepia => "sepia",
            Self::DarkSlate => "blau",
            Self::DarkWarm => "dunkel_warm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    De,
    En,
}

impl Language {
    pub fn from_db(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "en" => Self::En,
            _ => Self::De,
        }
    }

    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::De => "de",
            Self::En => "en",
        }
    }

    /// Maps a Windows `LANGID` (`GetUserDefaultUILanguage`) to a supported app language:
    /// German locales (`PRIMARYLANGID == 0x07`, e.g. `de-DE`, `de-AT`, `de-CH`) map to German,
    /// while English and all other locales default to English.
    pub fn from_windows_lang_id(lang_id: u16) -> Self {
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
                        if trimmed
                            .get(..2)
                            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("de"))
                        {
                            return Self::De;
                        }
                        return Self::En;
                    }
                }
            }
            Self::En
        }
    }
}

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
        match s.trim().to_lowercase().as_str() {
            "15m" => Self::Min15,
            "30m" => Self::Min30,
            "1h" => Self::Hour1,
            "3h" => Self::Hour3,
            _ => Self::Manual,
        }
    }

    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Min15 => "15m",
            Self::Min30 => "30m",
            Self::Hour1 => "1h",
            Self::Hour3 => "3h",
        }
    }

    pub fn as_secs(self) -> Option<u64> {
        match self {
            Self::Manual => None,
            Self::Min15 => Some(15 * 60),
            Self::Min30 => Some(30 * 60),
            Self::Hour1 => Some(60 * 60),
            Self::Hour3 => Some(3 * 60 * 60),
        }
    }
}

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
        match s.trim().to_lowercase().as_str() {
            "3d" => Self::Days3,
            "1w" => Self::Week1,
            "2w" => Self::Week2,
            "1m" => Self::Month1,
            _ => Self::Never,
        }
    }

    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Days3 => "3d",
            Self::Week1 => "1w",
            Self::Week2 => "2w",
            Self::Month1 => "1m",
        }
    }

    pub fn as_days(self) -> Option<i64> {
        match self {
            Self::Never => None,
            Self::Days3 => Some(3),
            Self::Week1 => Some(7),
            Self::Week2 => Some(14),
            Self::Month1 => Some(30),
        }
    }
}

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
}

