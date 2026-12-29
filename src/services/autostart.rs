use anyhow::Result;

#[cfg(windows)]
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const VALUE_NAME: &str = "ValsRSSReader";

/// Returns whether Val's RSS Reader is currently registered for Windows per-user Autostart.
#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    use windows_registry::CURRENT_USER;

    CURRENT_USER
        .open(RUN_SUBKEY)
        .ok()
        .and_then(|key| key.get_string(VALUE_NAME).ok())
        .is_some_and(|val| !val.trim().is_empty())
}

/// Enables or disables Windows per-user Autostart (`HKCU\...\Run\ValsRSSReader`) without admin rights.
#[cfg(windows)]
pub fn set_autostart_enabled(enabled: bool) -> Result<()> {
    use anyhow::Context;
    use windows_registry::CURRENT_USER;

    if enabled {
        let exe = std::env::current_exe().context("Programmpfad konnte nicht ermittelt werden.")?;
        let exe_str = exe
            .to_str()
            .context("Programmpfad enthält ungültige Zeichen.")?;
        let cmd = format!(r#""{exe_str}""#);
        let key = CURRENT_USER
            .create(RUN_SUBKEY)
            .context("Windows-Autostart konnte nicht in der Registry geöffnet werden.")?;
        key.set_string(VALUE_NAME, &cmd)
            .context("Windows-Autostart konnte nicht gespeichert werden.")?;
    } else if let Ok(key) = CURRENT_USER.create(RUN_SUBKEY) {
        let _ = key.remove_value(VALUE_NAME);
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn is_autostart_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_autostart_enabled(_enabled: bool) -> Result<()> {
    Ok(())
}
