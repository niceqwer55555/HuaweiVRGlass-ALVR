#[cfg(windows)]
fn main() {
    let mut resource = winres::WindowsResource::new();

    // winres normally discovers rc.exe through the registry (reg.exe). In
    // sandboxed / reduced environments that lookup is unavailable, so prefer
    // an explicit SDK bin directory. Derive it from LIB (which the toolchain
    // scripts set) so no drive letter or SDK version is hardcoded.
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("ALVR_RC_TOOLKIT") {
        candidates.push(std::path::PathBuf::from(dir));
    }
    if let Ok(lib) = std::env::var("LIB") {
        for entry in lib.split(';') {
            let p = std::path::Path::new(entry);
            // <SDK>\Lib\<version>\um\x64 -> <SDK>\bin\<version>\x64
            let is_um_x64 = p.file_name().and_then(|s| s.to_str()) == Some("x64")
                && p.parent()
                    .and_then(|u| u.file_name())
                    .and_then(|s| s.to_str())
                    == Some("um");
            if !is_um_x64 {
                continue;
            }
            if let (Some(version_dir), Some(sdk_root)) =
                (p.parent().and_then(|u| u.parent()), p.parent().and_then(|u| u.parent()).and_then(|v| v.parent()).and_then(|l| l.parent()))
            {
                if let (Some(version), Some(root)) = (
                    version_dir.file_name(),
                    sdk_root.file_name().and_then(|s| s.to_str()),
                ) {
                    let _ = root;
                    candidates.push(sdk_root.join("bin").join(version).join("x64"));
                }
            }
        }
    }

    for candidate in candidates {
        if candidate.join("rc.exe").is_file() {
            resource.set_toolkit_path(candidate.to_string_lossy().as_ref());
            break;
        }
    }

    resource.set_icon("resources/dashboard.ico");
    resource.compile().unwrap();
}

#[cfg(not(windows))]
fn main() {}
