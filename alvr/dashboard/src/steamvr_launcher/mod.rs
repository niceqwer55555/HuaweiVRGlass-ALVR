#[cfg(target_os = "linux")]
mod linux_steamvr;
#[cfg(windows)]
mod windows_steamvr;

use alvr_common::{
    anyhow::{Context, Result},
    debug,
    once_cell::sync::Lazy,
    parking_lot::Mutex,
    warn,
};
use alvr_filesystem as afs;
use serde_json::{self, json};
use std::{
    ffi::OsStr,
    fs,
    marker::PhantomData,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use sysinfo::{ProcessesToUpdate, System};

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);
const DRIVER_KEY: &str = "driver_alvr_server";
const BLOCKED_KEY: &str = "blocked_by_safe_mode";

// A SteamVR runtime may ship its own `drivers/alvr_server` copy. SteamVR loads
// built-in drivers before external ones and, on a name clash, SKIPS the
// external driver entirely (see vrserver.log "Skipping duplicate external
// driver alvr_server ..."). That leaves the server core dead even though the
// freshly built driver is registered. We rename the bundled copy aside so our
// external driver is the one SteamVR actually loads. Renaming (not deleting)
// keeps the change reversible.
const BUNDLED_DRIVER_DIR: &str = "alvr_server";
const BUNDLED_DRIVER_DISABLED_SUFFIX: &str = ".disabled";
const DRIVER_MANIFEST_NAME: &str = "driver.vrdrivermanifest";

/// Result of reconciling a bundled ALVR driver that would shadow our own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundledDriverStatus {
    /// No conflicting bundled driver was found.
    Absent,
    /// A bundled driver was found and renamed aside; contains its old path.
    Disabled(PathBuf),
    /// A bundled driver was found but could not be disabled; contains the error.
    Failed(String),
}

impl BundledDriverStatus {
    pub fn is_healthy(&self) -> bool {
        matches!(self, Self::Absent | Self::Disabled(_))
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Absent => "未发现抢名的内置旧驱动（外置驱动可正常加载）".into(),
            Self::Disabled(path) => format!("已禁用抢名的内置旧驱动：{}", path.display()),
            Self::Failed(err) => format!("禁用内置旧驱动失败：{err}"),
        }
    }
}

/// Look for an ALVR driver bundled inside the configured SteamVR runtime and
/// rename it aside so it cannot shadow the external driver built alongside
/// this dashboard. Safe to call repeatedly: once renamed, subsequent calls
/// report `Absent`.
pub fn reconcile_bundled_alvr_driver() -> BundledDriverStatus {
    #[cfg(windows)]
    {
        let Some(runtime_root) = resolve_steamvr_runtime_root(&manual_steamvr_path()) else {
            return BundledDriverStatus::Absent;
        };

        let bundled_dir = runtime_root.join("drivers").join(BUNDLED_DRIVER_DIR);
        if !bundled_dir.is_dir() {
            return BundledDriverStatus::Absent;
        }

        // Only touch a directory that really is an ALVR driver, not an
        // unrelated folder that happens to share the name.
        let manifest_path = bundled_dir.join(DRIVER_MANIFEST_NAME);
        // driver.vrdrivermanifest has: "name" : "alvr_server" (the directory
        // name, NOT the "driver_alvr_server" vrsettings key).
        let is_alvr_driver = fs::read_to_string(&manifest_path)
            .map(|text| {
                text.contains("\"name\"")
                    && text.contains(&format!("\"{BUNDLED_DRIVER_DIR}\""))
            })
            .unwrap_or(false);
        if !is_alvr_driver {
            return BundledDriverStatus::Absent;
        }

        let disabled_dir = runtime_root
            .join("drivers")
            .join(format!("{BUNDLED_DRIVER_DIR}{BUNDLED_DRIVER_DISABLED_SUFFIX}"));

        // If a previous run already disabled a copy, append a counter instead
        // of deleting anything (keep every rename reversible).
        let mut target = disabled_dir.clone();
        for counter in 1..100 {
            if !target.exists() {
                break;
            }
            target = runtime_root
                .join("drivers")
                .join(format!(
                    "{BUNDLED_DRIVER_DIR}{BUNDLED_DRIVER_DISABLED_SUFFIX}.{counter}"
                ));
        }

        match fs::rename(&bundled_dir, &target) {
            Ok(()) => {
                alvr_common::info!(
                    "Disabled bundled ALVR driver: {} -> {}",
                    bundled_dir.display(),
                    target.display()
                );
                BundledDriverStatus::Disabled(bundled_dir)
            }
            Err(err) => {
                alvr_common::warn!(
                    "Failed to disable bundled ALVR driver {}: {err}",
                    bundled_dir.display()
                );
                BundledDriverStatus::Failed(err.to_string())
            }
        }
    }

    #[cfg(not(windows))]
    {
        BundledDriverStatus::Absent
    }
}

// SteamVR path configured by the user in the game-library tab. Kept here so
// every launch entry point uses the same value without threading it through
// the whole UI. Mirrored to a sidecar file next to the executable because
// SteamVR may be launched before the dashboard UI loads its own storage.
pub static MANUAL_STEAMVR_PATH: Lazy<Mutex<String>> = Lazy::new(|| Mutex::new(String::new()));

const STEAMVR_PATH_FILE: &str = "steamvr_path.txt";

fn steamvr_path_file() -> Option<PathBuf> {
    let mut dir = std::env::current_exe().ok()?;
    dir.pop();
    Some(dir.join(STEAMVR_PATH_FILE))
}

pub fn set_manual_steamvr_path(path: impl Into<String>) {
    let path = path.into();
    if let Some(file) = steamvr_path_file() {
        let _ = fs::write(file, &path);
    }
    *MANUAL_STEAMVR_PATH.lock() = path;
}

pub fn load_persisted_steamvr_path() {
    if let Some(file) = steamvr_path_file() {
        if let Ok(text) = fs::read_to_string(file) {
            *MANUAL_STEAMVR_PATH.lock() = text.trim().to_owned();
        }
    }
}

pub fn manual_steamvr_path() -> String {
    MANUAL_STEAMVR_PATH.lock().clone()
}

/// Resolves an arbitrary user-supplied path to a runnable `vrmonitor.exe`
/// (or `steam.exe`) without touching the stored setting.
#[cfg(windows)]
pub fn resolve_steamvr_path(input: &str) -> Option<PathBuf> {
    windows_steamvr::resolve_steamvr_launch_path(input)
}

#[cfg(not(windows))]
pub fn resolve_steamvr_path(_input: &str) -> Option<PathBuf> {
    None
}

/// SteamVR runtime root for the configured path (or the bundled runtime),
/// used to write openvrpaths.vrpath so SteamVR works without the Steam client.
#[cfg(windows)]
pub fn resolve_steamvr_runtime_root(input: &str) -> Option<PathBuf> {
    windows_steamvr::resolve_steamvr_runtime_root(input)
}

#[cfg(not(windows))]
pub fn resolve_steamvr_runtime_root(_input: &str) -> Option<PathBuf> {
    None
}

/// Connection mode label shown in the game-library tab. USB/wired modes were
/// removed; the only supported streaming path is adb + ALVR over WiFi, so this
/// always reports `adb`.
pub fn selected_connection_mode() -> &'static str {
    "adb"
}

/// Makes openvrpaths.vrpath exist and point at the configured SteamVR runtime.
/// Without this file, driver registration fails silently on machines without a
/// Steam client installation.
fn ensure_standalone_openvr_paths() {
    #[cfg(windows)]
    {
        let Some(runtime_root) = resolve_steamvr_runtime_root(&manual_steamvr_path()) else {
            warn!("Standalone config skipped: no SteamVR runtime found");
            return;
        };

        match alvr_server_io::ensure_openvr_paths_file(&runtime_root) {
            Ok(path) => debug!(
                "openvrpaths ready: {} (runtime {})",
                path.display(),
                runtime_root.display()
            ),
            Err(err) => warn!("Failed to prepare openvrpaths.vrpath: {err:?}"),
        }
    }
}

pub fn is_steamvr_running() -> bool {
    System::new_all()
        .processes_by_name(OsStr::new(&afs::exec_fname("vrserver")))
        .count()
        != 0
}

pub fn maybe_kill_steamvr() {
    let mut system = System::new_all();

    #[allow(unused_variables)]
    for process in system.processes_by_name(OsStr::new(&afs::exec_fname("vrmonitor"))) {
        debug!("Killing vrmonitor");

        #[cfg(target_os = "linux")]
        linux_steamvr::terminate_process(process);
        #[cfg(windows)]
        windows_steamvr::kill_process(process.pid().as_u32());

        thread::sleep(Duration::from_secs(1));
    }

    system.refresh_processes(ProcessesToUpdate::All, true);

    #[allow(unused_variables)]
    for process in system.processes_by_name(OsStr::new(&afs::exec_fname("vrserver"))) {
        debug!("Killing vrserver");

        #[cfg(target_os = "linux")]
        linux_steamvr::terminate_process(process);
        #[cfg(windows)]
        windows_steamvr::kill_process(process.pid().as_u32());

        thread::sleep(Duration::from_secs(1));
    }
}

fn unblock_alvr_driver() -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }

    let path = alvr_server_io::steamvr_settings_file_path()?;
    let text = fs::read_to_string(&path).with_context(|| format!("Failed to read {path:?}"))?;
    let new_text = unblock_alvr_driver_within_vrsettings(text.as_str())
        .with_context(|| "Failed to rewrite .vrsettings.")?;
    fs::write(&path, new_text)
        .with_context(|| "Failed to write .vrsettings back after changing it.")?;
    Ok(())
}

// Reads and writes back steamvr.vrsettings in order to
// ensure the ALVR driver is not blocked (safe mode).
fn unblock_alvr_driver_within_vrsettings(text: &str) -> Result<String> {
    let mut settings = serde_json::from_str::<serde_json::Value>(text)?;
    let values = settings
        .as_object_mut()
        .with_context(|| "Failed to parse .vrsettings.")?;
    let blocked = values
        .get(DRIVER_KEY)
        .and_then(|driver| driver.get(BLOCKED_KEY))
        .and_then(|blocked| blocked.as_bool())
        .unwrap_or(false);

    if blocked {
        debug!("Unblocking ALVR driver in SteamVR.");
        if !values.contains_key(DRIVER_KEY) {
            values.insert(DRIVER_KEY.into(), json!({}));
        }
        let driver = settings[DRIVER_KEY]
            .as_object_mut()
            .with_context(|| "Did not find ALVR key in settings.")?;
        driver.insert(BLOCKED_KEY.into(), json!(false)); // overwrites if present
    } else {
        debug!("ALVR is not blocked in SteamVR.");
    }

    Ok(serde_json::to_string_pretty(&settings)?)
}

pub struct Launcher {
    _phantom: PhantomData<()>,
}

impl Launcher {
    pub fn launch_steamvr(&self) {
        #[cfg(target_os = "linux")]
        linux_steamvr::linux_hardware_checks();

        // Must run before driver registration and before SteamVR starts: it
        // creates/repairs openvrpaths.vrpath for standalone (no Steam) setups.
        ensure_standalone_openvr_paths();

        // A bundled alvr_server copy inside the SteamVR runtime would win the
        // name clash and make SteamVR skip our external driver (server core
        // never starts). Disable it right before registration/launch.
        reconcile_bundled_alvr_driver();

        let alvr_driver_dir = crate::get_filesystem_layout().openvr_driver_root_dir;

        // Make sure to unregister any other ALVR driver because it would cause a socket conflict
        let other_alvr_dirs = alvr_server_io::get_registered_drivers()
            .unwrap_or_default()
            .into_iter()
            .filter(|path| {
                path.to_string_lossy().to_lowercase().contains("alvr") && *path != alvr_driver_dir
            })
            .collect::<Vec<_>>();
        alvr_server_io::driver_registration(&other_alvr_dirs, false).ok();

        alvr_server_io::driver_registration(&[alvr_driver_dir], true).ok();

        if let Err(err) = unblock_alvr_driver() {
            warn!("Failed to unblock ALVR driver: {:?}", err);
        }

        #[cfg(target_os = "linux")]
        {
            let vrcompositor_wrap_result = linux_steamvr::maybe_wrap_vrcompositor_launcher();
            alvr_common::show_err(linux_steamvr::maybe_wrap_vrcompositor_launcher());
            if vrcompositor_wrap_result.is_err() {
                return;
            }
        }

        if !is_steamvr_running() {
            debug!("SteamVR is dead. Launching...");

            #[cfg(windows)]
            windows_steamvr::start_steamvr(&manual_steamvr_path());

            #[cfg(target_os = "linux")]
            linux_steamvr::start_steamvr();
        }
    }

    pub fn ensure_steamvr_shutdown(&self) {
        debug!("Waiting for SteamVR to shutdown...");
        let start_time = Instant::now();
        while start_time.elapsed() < SHUTDOWN_TIMEOUT && is_steamvr_running() {
            thread::sleep(Duration::from_millis(500));
        }

        maybe_kill_steamvr();
    }

    pub fn restart_steamvr(&self) {
        self.ensure_steamvr_shutdown();
        self.launch_steamvr();
    }
}

// Singleton with exclusive access
pub static LAUNCHER: Lazy<Mutex<Launcher>> = Lazy::new(|| {
    Mutex::new(Launcher {
        _phantom: PhantomData,
    })
});
