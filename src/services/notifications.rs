use std::path::Path;

use crate::models::Language;
use crate::services::i18n::{tr, tr_fmt};

/// Shared Windows `AppUserModelID` used for taskbar grouping and native Windows Toast Notifications.
pub const APP_USER_MODEL_ID: &str = "valnahrok.valsrssreader.gpui.1.0";

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn build_toast_xml(title: &str, body: &str, icon_path: Option<&Path>) -> String {
    let title_esc = xml_escape(title);
    let body_esc = xml_escape(body);
    let image_tag = icon_path
        .and_then(|p| p.to_str())
        .map_or_else(String::new, |s| {
            let uri = format!("file:///{}", s.replace('\\', "/"));
            format!(
                r#"<image placement="appLogoOverride" src="{}"/>"#,
                xml_escape(&uri)
            )
        });

    format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{title_esc}</text><text>{body_esc}</text>{image_tag}</binding></visual></toast>"#
    )
}

/// Sends a native Windows 10/11 Toast Notification announcing newly loaded articles.
/// Must be called off the UI thread (e.g. via `tokio::task::spawn_blocking`).
pub fn notify_new_articles(app_dir: &Path, lang: Language, count: usize) {
    if count == 0 {
        return;
    }
    let title = tr(lang, "win_notify_title");
    let body = if count == 1 {
        tr(lang, "win_notify_body_single").to_string()
    } else {
        tr_fmt(lang, "win_notify_body_multi", &count.to_string())
    };
    send_windows_toast(app_dir, title, &body);
}

#[cfg(windows)]
fn send_windows_toast(app_dir: &Path, title: &str, body: &str) {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::core::HSTRING;
    use windows_registry::CURRENT_USER;

    use crate::services::i18n::APP_NAME;
    use crate::ui::assets::app_icon_160_png;

    /// RAII guard balancing `CoInitializeEx` with `CoUninitialize` on Tokio blocking threads.
    struct ComGuard(bool);

    impl ComGuard {
        fn init_mta() -> Self {
            // `CoInitializeEx` returns S_OK or S_FALSE on success; both require a matching
            // `CoUninitialize`. RPC_E_CHANGED_MODE returns Err and must NOT call `CoUninitialize`.
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            Self(hr.is_ok())
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    static ICON_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    let icon_path = ICON_PATH.get_or_init(|| {
        let icon_file = app_dir.join("app_icon.png");
        let icon_bytes = app_icon_160_png();
        let needs_write = fs::metadata(&icon_file)
            .map_or(true, |m| m.len() != icon_bytes.len() as u64);
        if needs_write {
            let _ = fs::create_dir_all(app_dir);
            let _ = fs::write(&icon_file, icon_bytes);
        }

        // Register AUMID under HKCU so Windows 10/11 Action Center accepts and displays our
        // notifications with the proper app name & icon (even when running portable vRSS.exe).
        let reg_path = format!(r"Software\Classes\AppUserModelId\{APP_USER_MODEL_ID}");
        if let Ok(key) = CURRENT_USER.create(&reg_path) {
            let _ = key.set_string("DisplayName", APP_NAME);
            if let Some(icon_str) = icon_file.to_str() {
                let _ = key.set_string("IconUri", icon_str);
            }
            let _ = key.set_string("IconBackgroundColor", "0");
        }

        icon_file.exists().then_some(icon_file)
    });

    let _com_guard = ComGuard::init_mta();
    let xml = build_toast_xml(title, body, icon_path.as_deref());

    let Ok(xml_doc) = XmlDocument::new() else {
        return;
    };
    if xml_doc.LoadXml(&HSTRING::from(&xml)).is_err() {
        return;
    }
    let Ok(toast) = ToastNotification::CreateToastNotification(&xml_doc) else {
        return;
    };
    let Ok(notifier) =
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))
    else {
        return;
    };
    let _ = notifier.Show(&toast);
}

#[cfg(not(windows))]
fn send_windows_toast(_app_dir: &Path, _title: &str, _body: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_toast_xml_escaping_and_icon_uri() {
        let xml = build_toast_xml(
            "Val's RSS & News",
            "5 neue Artikel <heute>",
            Some(Path::new(r"C:\Users\Test\AppData\ValsRSSReader\app_icon.png")),
        );
        assert!(xml.contains("Val&apos;s RSS &amp; News"));
        assert!(xml.contains("5 neue Artikel &lt;heute&gt;"));
        assert!(xml.contains("file:///C:/Users/Test/AppData/ValsRSSReader/app_icon.png"));
    }
}
