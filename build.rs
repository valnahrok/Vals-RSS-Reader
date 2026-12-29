fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        let icon_path = std::path::Path::new("assets/icon.ico");
        if icon_path.exists() {
            println!("cargo:rerun-if-changed=assets/icon.ico");
            res.set_icon("assets/icon.ico");
        }
        res.set("ProductName", "Val's RSS Reader");
        res.set("FileDescription", "Val's RSS Reader");
        res.set("OriginalFilename", "vRSS.exe");
        res.set("InternalName", "vRSS");
        res.set("LegalCopyright", "Valnahrok");

        // Work around winresource escaping single quotes as `\'`, which MSVC rc.exe
        // keeps verbatim inside double-quoted RC strings.
        let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let rc_path = out_dir.join("app_res.rc");
        if let Err(err) = res.write_resource_file(&rc_path) {
            println!("cargo:warning=Failed to write Windows resource file: {err}");
        } else if let Ok(rc_content) = std::fs::read_to_string(&rc_path) {
            let fixed = rc_content.replace("\\'", "'");
            if let Err(err) = std::fs::write(&rc_path, fixed) {
                println!("cargo:warning=Failed to update Windows resource file: {err}");
            } else if let Some(rc_str) = rc_path.to_str() {
                res.set_resource_file(rc_str);
            }
        }

        if let Err(err) = res.compile() {
            println!("cargo:warning=Failed to embed Windows resource: {err}");
        }
    }
}

