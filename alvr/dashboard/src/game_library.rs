//! Local game library used to start arbitrary (non-Steam) VR games directly,
//! without involving the Steam client: the dashboard only needs a running
//! SteamVR runtime, the game is spawned as a normal Windows process and picks up
//! the VR session by itself.
//!
//! The list is stored in a JSON sidecar next to the dashboard executable so it
//! survives upgrades (the release archive does not contain it).

use alvr_common::anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const LIBRARY_FILE: &str = "game_library.json";
const MANIFEST_DIR: &str = "vrapps";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalGame {
    pub name: String,
    pub exe: String,
    #[serde(default)]
    pub args: String,
}

fn library_file() -> Option<PathBuf> {
    let mut dir = std::env::current_exe().ok()?;
    dir.pop();
    Some(dir.join(LIBRARY_FILE))
}

pub fn load_games() -> Vec<LocalGame> {
    let Some(file) = library_file() else {
        return Vec::new();
    };
    let Ok(text) = fs::read_to_string(file) else {
        return Vec::new();
    };

    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_games(games: &[LocalGame]) {
    let Some(file) = library_file() else {
        return;
    };

    if let Ok(text) = serde_json::to_string_pretty(games) {
        let _ = fs::write(file, text);
    }
}

/// Parse one SteamVR app manifest into a `LocalGame`. Returns `None` for
/// anything that is not one of our own (`local.*`) binary-launch manifests.
fn game_from_manifest(value: &serde_json::Value) -> Option<LocalGame> {
    let app = value.get("applications")?.get(0)?;

    // Only import our own game manifests, never Steam's bundle.
    let app_key = app.get("app_key")?.as_str()?;
    if !app_key.starts_with("local.") {
        return None;
    }

    let name = app
        .get("strings")?
        .get("en_us")?
        .get("name")?
        .as_str()?;
    let exe = app.get("binary_path_windows")?.as_str()?;
    let args = app
        .get("arguments")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();

    Some(LocalGame {
        name: name.to_owned(),
        exe: exe.to_owned(),
        args,
    })
}

/// Rebuild the local game list from the `.vrmanifest` files already registered
/// in SteamVR's `openvrpaths.vrpath`.
///
/// `game_library.json` and `vrapps/` live next to the dashboard executable, so
/// extracting a newer release into a different folder loses both. The manifest
/// registrations, however, live in the stable `openvrpaths.vrpath` (under
/// `%LOCALAPPDATA%` on Windows) and keep pointing at the games. On startup we
/// read those registrations back so games added in a previous install show up
/// again in the new one.
///
/// Only manifests with an `app_key` starting with `local.` are imported, so the
/// Steam client's own `steamapps.vrmanifest` (hundreds of unrelated apps) is
/// never pulled in. Duplicates are detected by executable path.
pub fn sync_registered_games(local: &[LocalGame]) -> Vec<LocalGame> {
    let Ok(openvr_paths) = alvr_server_io::load_openvr_paths_json() else {
        return Vec::new();
    };

    let app_paths = alvr_server_io::from_openvr_paths(
        openvr_paths.get("apps").unwrap_or(&serde_json::Value::Null),
    );

    let mut synced: Vec<LocalGame> = Vec::new();
    for manifest_path in app_paths {
        let Ok(text) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };

        let Some(game) = game_from_manifest(&value) else {
            continue;
        };

        // Skip anything already in the local list (match by exe path).
        let exe_key = |s: &str| s.trim().trim_matches('"').to_lowercase();
        let duplicate = local
            .iter()
            .any(|g| exe_key(&g.exe) == exe_key(&game.exe))
            || synced
                .iter()
                .any(|g| exe_key(&g.exe) == exe_key(&game.exe));
        if !duplicate {
            synced.push(game);
        }
    }

    synced
}

/// Return the `apps` directory of a SteamVR runtime root. Games added to a
/// custom SteamVR (e.g. via `vr_app.py`) keep their `local.*.vrmanifest` files
/// here, which is the authoritative list for THAT SteamVR copy.
fn steamvr_apps_dir(runtime_root: &Path) -> PathBuf {
    runtime_root.join("apps")
}

/// Read every `.vrmanifest` in a custom SteamVR's `apps/` folder and rebuild
/// them as games. Unlike [`sync_registered_games`] (which reads the global
/// `openvrpaths.vrpath` apps array), this reads the manifest files that live
/// inside the selected SteamVR installation itself, so games added directly to
/// that SteamVR are discovered too.
///
/// Only our own `local.*` binary-launch manifests are imported; Steam's bundle
/// and unrelated manifests are ignored by [`game_from_manifest`].
pub fn games_from_steamvr_apps(runtime_root: &Path) -> Vec<LocalGame> {
    let apps_dir = steamvr_apps_dir(runtime_root);
    let Ok(entries) = fs::read_dir(&apps_dir) else {
        return Vec::new();
    };

    let mut games = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("vrmanifest") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Some(game) = game_from_manifest(&value) {
            games.push(game);
        }
    }

    // Stable order: sort by file-discovered name so the merged list is
    // deterministic across runs.
    games.sort_by(|a, b| a.name.cmp(&b.name));
    games
}

/// Merge games scanned from a custom SteamVR into the existing local library,
/// deduplicating by executable path (case-insensitive, quotes trimmed).
/// Existing entries keep their position; only genuinely new executables are
/// appended. Returns the merged list and the number of entries added.
pub fn merge_games(local: &[LocalGame], incoming: &[LocalGame]) -> (Vec<LocalGame>, usize) {
    let exe_key = |s: &str| s.trim().trim_matches('"').to_lowercase();
    let mut merged = local.to_vec();
    let mut added = 0;

    for game in incoming {
        let duplicate = merged
            .iter()
            .any(|g| exe_key(&g.exe) == exe_key(&game.exe));
        if !duplicate {
            merged.push(game.clone());
            added += 1;
        }
    }

    (merged, added)
}

fn split_args(args: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut quoted = false;

    for character in args.chars() {
        match character {
            '"' => quoted = !quoted,
            ' ' | '\t' if !quoted => {
                if !current.is_empty() {
                    result.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(character),
        }
    }

    if !current.is_empty() {
        result.push(current);
    }

    result
}

/// Spawns the game in its own directory. Returns the created process id.
pub fn launch_game(game: &LocalGame) -> Result<u32> {
    let exe = strip_verbatim_prefix(
        Path::new(game.exe.trim().trim_matches('"')).to_path_buf(),
    );
    if !exe.is_file() {
        bail!("找不到可执行文件：{}", exe.display());
    }

    let mut command = Command::new(&exe);
    if let Some(parent) = exe.parent() {
        command.current_dir(parent);
    }
    for arg in split_args(&game.args) {
        command.arg(arg);
    }

    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("启动失败：{}", exe.display()))?;

    Ok(child.id())
}

// ---------------------------------------------------------------------------
// SteamVR app manifests
//
// Registering a .vrmanifest makes the game show up inside the SteamVR library
// itself, which is what makes SteamVR usable completely without the Steam
// client. The manifest lives next to the dashboard (so it survives runtime
// changes) and is registered in openvrpaths.vrpath, exactly what `vrpathreg`
// does.
// ---------------------------------------------------------------------------

/// Stable identifier for a local game. ASCII names become a slug, everything
/// else gets a hash suffix so two Chinese names never collide.
pub fn manifest_slug(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;

    for character in name.trim().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
            last_dash = false;
        } else if !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }

    if slug.is_empty() || !name.is_ascii() {
        use std::{
            collections::hash_map::DefaultHasher,
            hash::{Hash, Hasher},
        };
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);

        slug = format!("game-{:08x}", hasher.finish() as u32);
    }

    slug
}

/// Where the manifest for `game` is stored (next to the dashboard executable).
pub fn manifest_path(game: &LocalGame) -> Option<PathBuf> {
    let mut dir = std::env::current_exe().ok()?;
    dir.pop();
    Some(dir.join(MANIFEST_DIR).join(format!(
        "local.{}.vrmanifest",
        manifest_slug(&game.name)
    )))
}

/// Builds the manifest body. `SteamVR` only accepts the official layout: a top
/// level `applications` array, a `source` field and the display name under
/// `strings.en_us.name` (see SteamVR's own `tools.vrmanifest` and the manifest
/// produced by the Steam client).
///
/// `source: external` is required: the SteamVR AppInfoManager skips manifests
/// without it, which is why an otherwise valid manifest never shows up in the
/// in-headset library. Paths are always absolute - SteamVR resolves them
/// relative to the manifest otherwise and rejects an invalid working
/// directory with "Working directory ... is invalid. Skipping".
fn manifest_json(game: &LocalGame, app_key: &str, exe: &Path) -> serde_json::Value {
    let exe_abs = absolute_path(exe);
    let working_dir = exe_abs
        .parent()
        .map(absolute_path)
        .unwrap_or_else(|| exe_abs.clone());

    serde_json::json!({
        "source": "external",
        "applications": [
            {
                "app_key": app_key,
                "launch_type": "binary",
                "binary_path_windows": exe_abs.display().to_string(),
                "arguments": game.args.clone(),
                "working_directory": working_dir.display().to_string(),
                "image_path": "",
                "strings": {
                    "en_us": {
                        "name": game.name,
                    }
                },
            }
        ],
    })
}

/// Strip the Windows verbatim (`\\?\`) prefix that `canonicalize()` produces.
///
/// On Windows, `std::fs::canonicalize()` returns paths in the verbatim namespace
/// (e.g. `\\?\C:\Games\game.exe`). When such a path is written into a SteamVR
/// `.vrmanifest` as `binary_path_windows` / `working_directory`, the game is
/// launched with that prefix, and Unity/SteamVR rewrite it into the malformed
/// `//?/C:/...` action-manifest path. `IVRInput::SetActionManifestPath` then
/// returns 4 (InvalidParam), SteamVR falls back to "legacy input" and every
/// action handle is InvalidHandle — the controllers look "stuck" with no input.
///
/// Stripping the prefix yields an ordinary `C:\...` path, which is exactly what
/// makes the action manifest register successfully. See the Real VR Fishing
/// input investigation (2026-12-12).
fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        // \\?\UNC\server\share\... -> \\server\share\...
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        // \\?\C:\... -> C:\...
        return PathBuf::from(rest);
    }
    path
}

/// Returns an absolute, normalized path without requiring the file to exist.
/// `canonicalize()` is preferred (it also resolves `..` and symlinks), with a
/// `current_dir().join()` fallback for paths that do not exist yet.
///
/// The result is always stripped of the Windows verbatim prefix so it can be
/// safely handed to SteamVR (see `strip_verbatim_prefix`).
fn absolute_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return strip_verbatim_prefix(canonical);
    }
    if path.is_absolute() {
        return strip_verbatim_prefix(path.to_path_buf());
    }
    match std::env::current_dir() {
        Ok(cwd) => strip_verbatim_prefix(cwd.join(path)),
        Err(_) => strip_verbatim_prefix(path.to_path_buf()),
    }
}

/// Writes the SteamVR manifest for `game`. Returns the manifest path.
pub fn write_manifest(game: &LocalGame) -> Result<PathBuf> {
    let exe = Path::new(game.exe.trim().trim_matches('"'));
    if !exe.is_file() {
        bail!("找不到可执行文件：{}", exe.display());
    }

    let mut dir = std::env::current_exe().context("无法确定程序目录")?;
    dir.pop();
    let dir = dir.join(MANIFEST_DIR);
    fs::create_dir_all(&dir).with_context(|| format!("无法创建目录 {}", dir.display()))?;

    let slug = manifest_slug(&game.name);
    let path = dir.join(format!("local.{slug}.vrmanifest"));

    let manifest = manifest_json(game, &format!("local.{slug}"), exe);

    fs::write(&path, serde_json::to_string_pretty(&manifest)?)
        .with_context(|| format!("无法写入 {}", path.display()))?;

    Ok(path)
}

/// Writes (or removes registration of) the manifest and updates
/// openvrpaths.vrpath, so SteamVR lists the game in its own library.
pub fn set_manifest_registered(game: &LocalGame, register: bool) -> Result<PathBuf> {
    if register {
        let path = write_manifest(game)?;
        alvr_server_io::set_app_manifest_registered(&path, true)?;
        Ok(path)
    } else {
        let path = manifest_path(game).context("无法确定程序目录")?;
        alvr_server_io::set_app_manifest_registered(&path, false)?;
        Ok(path)
    }
}

/// Registers the game's manifest with ONE specific SteamVR installation using
/// its own `vrcmd.exe --appmanifest` (the CLI wrapper for
/// `IVRApplications::AddApplicationManifest`). This is what makes a custom
/// SteamVR path pick the game up without touching the Steam client.
///
/// `runtime_root` must be the SteamVR runtime root (the folder containing
/// `bin/win64/vrmonitor.exe`). Everything else is derived from it, so no drive
/// letter or install location is baked in. Registration needs a running
/// vrserver with a headset ready; callers should start SteamVR first and treat
/// a failure as non-fatal (openvrpaths still lists the game on next launch).
pub fn register_with_steamvr(runtime_root: &Path, game: &LocalGame) -> Result<()> {
    let vrcmd = runtime_root.join("bin").join("win64").join("vrcmd.exe");
    if !vrcmd.is_file() {
        bail!("该 SteamVR 目录下找不到 vrcmd.exe：{}", vrcmd.display());
    }

    let path = write_manifest(game)?;

    let output = Command::new(&vrcmd)
        .arg("--appmanifest")
        .arg(&path)
        .output()
        .with_context(|| format!("无法执行 {}", vrcmd.display()))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let detail = format!("{}{}", stdout, stderr);
        bail!(
            "SteamVR 注册失败（需先启动 SteamVR 并连好头显）：{}",
            detail.trim()
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        game_from_manifest, games_from_steamvr_apps, manifest_json, manifest_slug, merge_games,
        split_args, strip_verbatim_prefix, LocalGame,
    };
    use std::{fs, path::{Path, PathBuf}};

    #[test]
    fn parses_our_game_manifest() {
        let game = LocalGame {
            name: "节奏光剑".into(),
            exe: r"D:\Games\Beat Saber\Beat Saber.exe".into(),
            args: "-vr -windowed".into(),
        };
        let value = manifest_json(&game, "local.game-1234", Path::new(&game.exe));
        let parsed = game_from_manifest(&value).expect("should parse our manifest");
        assert_eq!(parsed.name, game.name);
        assert_eq!(parsed.args, game.args);
        assert!(parsed.exe.ends_with("Beat Saber.exe"));
    }

    #[test]
    fn ignores_non_local_manifests() {
        // Steam's own bundle uses non-`local.` app keys and must not be imported.
        let value = serde_json::json!({
            "applications": [{
                "app_key": "steam.app.1234560",
                "binary_path_windows": r"C:\Program Files\Steam\steam.exe",
                "arguments": "",
                "strings": { "en_us": { "name": "Some Steam Game" } }
            }]
        });
        assert!(game_from_manifest(&value).is_none());
    }

    #[test]
    fn splits_quoted_arguments() {
        assert_eq!(
            split_args(r#"-vr -path "C:\My Games\x" -windowed"#),
            vec!["-vr", "-path", r"C:\My Games\x", "-windowed"]
        );
    }

    #[test]
    fn handles_empty_arguments() {
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn slugs_ascii_names() {
        assert_eq!(manifest_slug(" Half-Life 2 VR "), "half-life-2-vr");
        assert_eq!(manifest_slug("My_Game (VR)"), "my-game-vr");
    }

    #[test]
    fn slugs_non_ascii_names_are_unique() {
        let a = manifest_slug("节奏光剑");
        let b = manifest_slug("Beat Saber 中文版");
        assert!(a.starts_with("game-"));
        assert!(b.starts_with("game-"));
        assert_ne!(a, b);
        assert_eq!(manifest_slug("节奏光剑"), a);
    }

    #[test]
    fn strips_verbatim_drive_prefix() {
        // canonicalize() on Windows yields \\?\C:\... — must become C:\...
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"\\?\C:\My Games\game.exe")),
            PathBuf::from(r"C:\My Games\game.exe")
        );
    }

    #[test]
    fn strips_verbatim_unc_prefix() {
        // \\?\UNC\server\share\... -> \\server\share\...
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"\\?\UNC\nas\vr\game.exe")),
            PathBuf::from(r"\\nas\vr\game.exe")
        );
    }

    #[test]
    fn leaves_ordinary_paths_untouched() {
        let ordinary = PathBuf::from(r"D:\game\VR\Beat Saber.exe");
        assert_eq!(strip_verbatim_prefix(ordinary.clone()), ordinary);
    }

    #[test]
    fn manifest_uses_official_applications_layout() {
        let game = LocalGame {
            name: "Beat Saber".into(),
            exe: r"D:\game\VR\Beat Saber.exe".into(),
            args: String::new(),
        };

        let value = manifest_json(&game, "local.beat-saber", Path::new(&game.exe));

        let app = &value["applications"][0];
        assert_eq!(value["source"], "external", "SteamVR skips manifests without source");
        assert_eq!(app["app_key"], "local.beat-saber");
        assert_eq!(app["launch_type"], "binary");
        assert_eq!(
            app["strings"]["en_us"]["name"], "Beat Saber",
            "display name must live under strings.en_us.name"
        );
        assert!(value["name"].is_null());
    }

    fn write_manifest_file(dir: &Path, file: &str, name: &str, exe: &str, args: &str) {
        let value = serde_json::json!({
            "source": "external",
            "applications": [{
                "app_key": format!("local.{}", manifest_slug(name)),
                "launch_type": "binary",
                "binary_path_windows": exe,
                "arguments": args,
                "strings": { "en_us": { "name": name } }
            }]
        });
        fs::write(dir.join(file), serde_json::to_string_pretty(&value).unwrap()).unwrap();
    }

    #[test]
    fn scans_custom_steamvr_apps_directory() {
        let tmp = std::env::temp_dir().join(format!("alvr_apps_test_{}", std::process::id()));
        let apps = tmp.join("apps");
        fs::create_dir_all(&apps).unwrap();

        write_manifest_file(
            &apps,
            "local.beat-saber.vrmanifest",
            "节奏光剑",
            r"D:\Games\Beat Saber\BeatSaber.exe",
            "-vr",
        );
        write_manifest_file(
            &apps,
            "local.half-life.vrmanifest",
            "Half-Life 2 VR",
            r"D:\Games\HL2\hl2.exe",
            "",
        );
        // Non-manifest file must be ignored.
        fs::write(apps.join("readme.txt"), "not a manifest").unwrap();
        // A Steam-bundle manifest (non-local app key) must be ignored.
        let steam = serde_json::json!({"applications": [{
            "app_key": "steam.app.1234560",
            "binary_path_windows": r"C:\Steam\steam.exe",
            "strings": {"en_us": {"name": "Steam Game"}}
        }]});
        fs::write(
            apps.join("steamapps.vrmanifest"),
            serde_json::to_string_pretty(&steam).unwrap(),
        )
        .unwrap();

        let games = games_from_steamvr_apps(&tmp);
        assert_eq!(games.len(), 2, "only our two local.* manifests should be imported");
        assert!(games.iter().any(|g| g.name == "节奏光剑" && g.args == "-vr"));
        assert!(games.iter().any(|g| g.name == "Half-Life 2 VR"));
        // Sorted by name for deterministic output.
        assert_eq!(games[0].name, "Half-Life 2 VR");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn missing_apps_directory_yields_no_games() {
        let tmp = std::env::temp_dir().join(format!("alvr_apps_missing_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        assert!(games_from_steamvr_apps(&tmp).is_empty());
    }

    #[test]
    fn merge_dedupes_by_exe_and_counts_new() {
        let existing = vec![LocalGame {
            name: "已存在".into(),
            exe: r"d:\games\a.exe".into(),
            args: String::new(),
        }];
        let incoming = vec![
            LocalGame {
                // Same exe as existing but different case/quotes -> deduped.
                name: "重复".into(),
                exe: r#"D:\Games\a.exe"#.into(),
                args: "-x".into(),
            },
            LocalGame {
                name: "新游戏".into(),
                exe: r"D:\Games\b.exe".into(),
                args: String::new(),
            },
        ];

        let (merged, added) = merge_games(&existing, &incoming);
        assert_eq!(added, 1);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "已存在");
        assert_eq!(merged[1].name, "新游戏");
    }
}
