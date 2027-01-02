use crate::models::{CleanupInterval, Language, UpdateInterval};
use crate::services::updater::CURRENT_VERSION;

include!(concat!(env!("OUT_DIR"), "/i18n_generated.rs"));

pub const APP_NAME: &str = "Val's RSS Reader";
pub const SUPPORT_URL: &str = "https://ko-fi.com/valnahrok";

/// Zero-allocation compile-time static locale table backed by `locales/*.json`.
#[inline]
pub const fn t(lang: Language) -> &'static Strings {
    strings(lang)
}

/// Replaces `{0}` cleanly in a localized template string.
#[inline]
pub fn fmt0(template: &str, arg0: &str) -> String {
    template.replace("{0}", arg0)
}

pub fn app_version_label() -> String {
    format!("Version {CURRENT_VERSION}")
}

pub fn format_byte_size(bytes: u64, lang: Language) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    let formatted = if bytes < 1024 {
        format!("{bytes} B")
    } else if (bytes as f64) < MB {
        format!("{:.1} KB", bytes as f64 / KB)
    } else if (bytes as f64) < GB {
        format!("{:.2} MB", bytes as f64 / MB)
    } else {
        format!("{:.2} GB", bytes as f64 / GB)
    };

    match lang {
        Language::De => formatted.replace('.', ","),
        Language::En => formatted,
    }
}

pub fn interval_label(lang: Language, interval: UpdateInterval) -> &'static str {
    let s = t(lang);
    match interval {
        UpdateInterval::Manual => s.interval_manual,
        UpdateInterval::Min15 => s.interval_15m,
        UpdateInterval::Min30 => s.interval_30m,
        UpdateInterval::Hour1 => s.interval_1h,
        UpdateInterval::Hour3 => s.interval_3h,
    }
}

pub fn cleanup_label(lang: Language, cleanup: CleanupInterval) -> &'static str {
    let s = t(lang);
    match cleanup {
        CleanupInterval::Never => s.cleanup_never,
        CleanupInterval::Days3 => s.cleanup_3d,
        CleanupInterval::Week1 => s.cleanup_1w,
        CleanupInterval::Week2 => s.cleanup_2w,
        CleanupInterval::Month1 => s.cleanup_1m,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn locale_json_files_have_matching_keys_and_bounded_patchnotes() {
        let en_raw = include_str!("../../locales/en.json");
        let de_raw = include_str!("../../locales/de.json");
        let en: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(en_raw).expect("valid en.json");
        let de: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(de_raw).expect("valid de.json");

        let en_keys: BTreeSet<&str> = en.keys().map(String::as_str).collect();
        let de_keys: BTreeSet<&str> = de.keys().map(String::as_str).collect();
        assert_eq!(en_keys, de_keys, "en.json and de.json keys must match 1:1");

        for (k, v) in &en {
            if k == "patchnotes" {
                continue;
            }
            let s = v.as_str().expect("string value in en.json");
            assert!(!s.trim().is_empty(), "empty value in en.json for key {k}");
        }
        for (k, v) in &de {
            if k == "patchnotes" {
                continue;
            }
            let s = v.as_str().expect("string value in de.json");
            assert!(!s.trim().is_empty(), "empty value in de.json for key {k}");
        }

        let en_notes = patchnotes(Language::En);
        let de_notes = patchnotes(Language::De);
        assert!(!en_notes.is_empty() && en_notes.len() <= 5);
        assert_eq!(en_notes.len(), de_notes.len());
        for (e, d) in en_notes.iter().zip(de_notes.iter()) {
            assert_eq!(e.tag, d.tag);
            assert!(!e.items.is_empty() && !d.items.is_empty());
        }
    }
}
