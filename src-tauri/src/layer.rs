use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::Manager;

const MANIFEST_NAME: &str = "VkLayer_zyrax_fsr.json";
const LIBRARY_NAME: &str = "libzyrax_fsr.so";
const MANIFEST32_NAME: &str = "VkLayer_zyrax_fsr32.json";
const LIBRARY32_NAME: &str = "libzyrax_fsr32.so";

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerStats {
    pub enabled: bool,
    #[serde(default)]
    pub presents: u64,
    #[serde(default)]
    pub sharpness: f32,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub render_width: u32,
    #[serde(default)]
    pub render_height: u32,
    #[serde(default)]
    pub upscale: bool,
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default)]
    pub format: i32,
    #[serde(default)]
    pub pid: i32,
    #[serde(default)]
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerStatus {
    pub supported: bool,
    pub installed: bool,
    pub installed_for_games: bool,
    pub managed_install: bool,
    pub update_available: bool,
    pub dev_build: bool,
    pub manifest_path: Option<String>,
    pub library_path: Option<String>,
    pub source_dir: Option<String>,
    pub stats_path: String,
    pub stats: Option<LayerStats>,
    pub active: bool,
    pub message: String,
}

fn default_scale() -> f32 {
    1.0
}

/// Create or validate a private directory owned by `uid` and readable only by
/// that user. Used for the `/tmp` fallback so another local user cannot plant
/// a symlink named like the control or stats file.
#[cfg(target_os = "linux")]
fn ensure_private_dir(path: &Path, uid: u32) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

    fn check(path: &Path, uid: u32) -> Result<(), String> {
        let meta =
            fs::symlink_metadata(path).map_err(|e| format!("stat {}: {e}", path.display()))?;
        if !meta.file_type().is_dir() {
            return Err(format!("{} is not a directory", path.display()));
        }
        if meta.uid() != uid {
            return Err(format!("{} is not owned by uid {uid}", path.display()));
        }
        if meta.permissions().mode() & 0o077 != 0 {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("chmod {}: {e}", path.display()))?;
        }
        Ok(())
    }

    match fs::symlink_metadata(path) {
        Ok(_) => check(path, uid),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            match fs::DirBuilder::new().mode(0o700).create(path) {
                Ok(()) => check(path, uid),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => check(path, uid),
                Err(e) => Err(format!("create {}: {e}", path.display())),
            }
        }
        Err(e) => Err(format!("stat {}: {e}", path.display())),
    }
}

/// Directory shared with the Vulkan layer for the control and stats files.
/// Prefer `$XDG_RUNTIME_DIR` (private, per-user, cleaned up on logout); fall
/// back to a private per-user directory under `/tmp` so the layer and the app
/// agree on the same path without exposing it to other local users.
#[cfg(target_os = "linux")]
fn runtime_dir() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return Ok(path);
        }
    }
    // SAFETY: getuid(2) has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    let dir = PathBuf::from(format!("/tmp/zyrax-{uid}"));
    ensure_private_dir(&dir, uid)?;
    Ok(dir)
}

fn stats_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ZYRAX_FSR_STATS") {
        return Some(PathBuf::from(path));
    }
    #[cfg(target_os = "linux")]
    {
        runtime_dir()
            .ok()
            .map(|dir| dir.join("zyrax_fsr_stats.json"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Some(std::env::temp_dir().join("zyrax_fsr_stats.json"))
    }
}

fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();

    if let Some(explicit) = std::env::var_os("ZYRAX_FSR_LAYER_DIR") {
        dirs.push(PathBuf::from(explicit));
    }

    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("vk-layer/build"));
    }

    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().take(5) {
            dirs.push(ancestor.join("vk-layer/build"));
        }
    }

    #[cfg(debug_assertions)]
    if let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() {
        dirs.push(root.join("vk-layer/build"));
    }

    if let Some(data) = dirs::data_dir() {
        dirs.push(data.join("vulkan/implicit_layer.d"));
    }

    if let Some(data) = dirs::data_local_dir() {
        dirs.push(data.join("vulkan/implicit_layer.d"));
    }

    dirs.push(PathBuf::from("/usr/share/vulkan/implicit_layer.d"));
    dirs.push(PathBuf::from("/etc/vulkan/implicit_layer.d"));

    if let Ok(xdg) = std::env::var("XDG_DATA_DIRS") {
        for entry in xdg.split(':').filter(|s| !s.is_empty()) {
            dirs.push(Path::new(entry).join("vulkan/implicit_layer.d"));
        }
    }

    dirs
}

fn managed_install_dir() -> Result<PathBuf, String> {
    dirs::data_dir()
        .map(|dir| dir.join("vulkan/implicit_layer.d"))
        .ok_or_else(|| "Could not resolve the user data directory".to_string())
}

fn installed_at(dir: &Path) -> bool {
    dir.join(MANIFEST_NAME).is_file() && dir.join(LIBRARY_NAME).is_file()
}

fn installed32_at(dir: &Path) -> bool {
    dir.join(MANIFEST32_NAME).is_file() && dir.join(LIBRARY32_NAME).is_file()
}

fn same_bytes(left: &Path, right: &Path) -> bool {
    match (fs::read(left), fs::read(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn update_available(manifest: &Path, library: &Path) -> bool {
    let Ok(dir) = managed_install_dir() else {
        return false;
    };
    if !installed_at(&dir) {
        return false;
    }
    !same_bytes(manifest, &dir.join(MANIFEST_NAME)) || !same_bytes(library, &dir.join(LIBRARY_NAME))
}

fn update_available32(manifest: &Path, library: &Path) -> bool {
    let Ok(dir) = managed_install_dir() else {
        return false;
    };
    // A bundled 32-bit layer that is not installed yet is an update.
    if !installed32_at(&dir) {
        return true;
    }
    !same_bytes(manifest, &dir.join(MANIFEST32_NAME))
        || !same_bytes(library, &dir.join(LIBRARY32_NAME))
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn copy_if_needed(source: &Path, target: &Path) -> Result<(), String> {
    if source == target {
        return Ok(());
    }
    // Copy to a temporary file in the target directory and rename it over the
    // destination. Overwriting a shared library in place would truncate the
    // file a running game has mapped, which can crash it; rename swaps the
    // directory entry atomically and leaves the old inode mapped. It also
    // means a crash mid-copy never leaves a half-written layer installed.
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "zyrax-layer".to_string());
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = target.with_file_name(format!(".{file_name}.tmp.{}.{nonce}", std::process::id()));
    if let Err(e) = fs::copy(source, &tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("copy {}: {e}", source.display()));
    }
    if let Err(e) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename {}: {e}", target.display()));
    }
    Ok(())
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn copy_pair(
    source_manifest: &Path,
    source_library: &Path,
    target: &Path,
    manifest_name: &str,
    library_name: &str,
) -> Result<(), String> {
    copy_if_needed(source_manifest, &target.join(manifest_name))?;
    copy_if_needed(source_library, &target.join(library_name))
}

/// Remove the managed 32-bit layer when this build does not ship one, so the
/// user install never keeps a stale 32-bit layer next to a newer 64-bit one.
#[cfg(target_os = "linux")]
fn remove_managed_32(target: &Path) -> Result<(), String> {
    for name in [MANIFEST32_NAME, LIBRARY32_NAME] {
        let path = target.join(name);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("remove {}: {e}", path.display())),
        }
    }
    Ok(())
}

fn bundled_layer_dirs(app: &tauri::AppHandle) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(resource_dir) = app.path().resource_dir() {
        dirs.push(resource_dir.join("vk-layer"));
        dirs.push(resource_dir);
    }
    dirs
}

/// Search the given directories for a manifest + library pair, skipping the
/// managed install directory. The install directory must never be treated as a
/// source: otherwise a stale 32-bit layer left there is "found" and copied over
/// itself, so the cleanup branch that removes it can never run.
fn find_layer_in(
    dirs: &[PathBuf],
    managed: Option<&Path>,
    manifest_name: &str,
    library_name: &str,
) -> Option<(PathBuf, PathBuf)> {
    for dir in dirs {
        if let Some(managed) = managed {
            if managed == dir.as_path() {
                continue;
            }
        }
        let manifest = dir.join(manifest_name);
        if manifest.is_file() {
            let library = dir.join(library_name);
            if library.is_file() {
                return Some((manifest, library));
            }
        }
    }
    None
}

fn find_layer_named(
    app: &tauri::AppHandle,
    manifest_name: &str,
    library_name: &str,
) -> Option<(PathBuf, PathBuf)> {
    let mut dirs = Vec::new();
    if let Some(explicit) = std::env::var_os("ZYRAX_FSR_LAYER_DIR") {
        dirs.push(PathBuf::from(explicit));
    }
    dirs.extend(bundled_layer_dirs(app));
    dirs.extend(candidate_dirs());

    let managed = managed_install_dir().ok();
    find_layer_in(&dirs, managed.as_deref(), manifest_name, library_name)
}

fn find_layer(app: &tauri::AppHandle) -> Option<(PathBuf, PathBuf)> {
    find_layer_named(app, MANIFEST_NAME, LIBRARY_NAME)
}

fn find_layer32(app: &tauri::AppHandle) -> Option<(PathBuf, PathBuf)> {
    find_layer_named(app, MANIFEST32_NAME, LIBRARY32_NAME)
}

#[cfg(target_os = "linux")]
fn control_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("ZYRAX_FSR_CONTROL") {
        return Ok(PathBuf::from(path));
    }
    Ok(runtime_dir()?.join("zyrax_fsr_control"))
}

/// Control file payload consumed by the Vulkan layer.
///
/// On non-Linux platforms the layer does not exist, so the fields are only
/// constructed (never read). Keep the type available so the rest of the code
/// stays platform-agnostic.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone)]
pub struct LayerControl {
    pub pid: u32,
    pub enabled: bool,
    pub scale_factor: f32,
    pub sharpness: f32,
    pub overlay: bool,
    pub overlay_show_fps: bool,
    pub overlay_show_scale: bool,
    pub overlay_position: String,
    pub frame_generation: bool,
}

/// Write the control file consumed by the Vulkan layer. The layer polls this
/// file and activates only for the matching PID, so attaching works for a game
/// that is already running.
pub fn write_layer_control(control: &LayerControl) -> Result<(), String> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = control;
        Err("The DXGI hook is not implemented; the Zyrax Vulkan layer is Linux-only.".to_string())
    }

    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;

        let path = control_path()?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = path.with_extension(format!("tmp.{}.{nonce}", std::process::id()));
        let scale = control.scale_factor.clamp(1.0, 4.0);
        let sharp = control.sharpness.clamp(0.0, 1.0);
        let position = match control.overlay_position.to_ascii_lowercase().as_str() {
            "top-left" => 1,
            "bottom-right" => 2,
            "top-right" => 3,
            _ => 0,
        };
        let body = format!(
            "version=1\nenabled={}\npid={}\nscale={:.4}\nsharpness={:.4}\noverlay={}\noverlay_fps={}\noverlay_scale={}\noverlay_pos={}\nframe_gen={}\n",
            control.enabled as u8,
            control.pid,
            scale,
            sharp,
            control.overlay as u8,
            control.overlay_show_fps as u8,
            control.overlay_show_scale as u8,
            position,
            control.frame_generation as u8
        );
        let write = (|| -> std::io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            file.write_all(body.as_bytes())?;
            file.sync_all()
        })();
        if let Err(e) = write {
            let _ = fs::remove_file(&tmp);
            return Err(format!("write {}: {e}", tmp.display()));
        }
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("rename {}: {e}", path.display()));
        }
        Ok(())
    }
}

/// True when the layer has been installed in a system/user implicit-layer
/// directory (not merely built in the repository).
pub fn layer_installed_for_games() -> bool {
    candidate_dirs().iter().any(|dir| {
        !dir.ends_with("vk-layer/build")
            && dir.join(MANIFEST_NAME).is_file()
            && dir.join(LIBRARY_NAME).is_file()
    })
}

fn read_stats(path: &Path) -> Option<LayerStats> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// A stats file is "active" when FSR is enabled and it was written within the
/// last few seconds. Uses saturating math so a malformed timestamp can never
/// panic or overflow, and tolerates small clock skew in both directions.
fn stats_are_active(now: i64, stats: &LayerStats) -> bool {
    if !stats.enabled || stats.timestamp == 0 {
        return false;
    }
    now.saturating_sub(stats.timestamp).unsigned_abs() <= 3
}

#[tauri::command]
pub fn get_layer_status(app: tauri::AppHandle) -> LayerStatus {
    let supported = cfg!(target_os = "linux");
    let stats_file = stats_path();
    let stats = stats_file.as_deref().and_then(read_stats);
    let active = stats
        .as_ref()
        .map(|s| stats_are_active(now_unix(), s))
        .unwrap_or(false);
    let installed_for_games = supported && layer_installed_for_games();
    let managed_install = supported
        && managed_install_dir()
            .map(|dir| installed_at(&dir))
            .unwrap_or(false);
    let found = if supported { find_layer(&app) } else { None };
    let found32 = if supported { find_layer32(&app) } else { None };
    // A stale 32-bit pair in the managed install is not a bundled source; it
    // still counts as an update so the user gets a button to clean it up.
    let stale_managed_32 = supported
        && found32.is_none()
        && managed_install_dir()
            .map(|dir| installed32_at(&dir))
            .unwrap_or(false);
    let update_available = found
        .as_ref()
        .map(|(manifest, library)| update_available(manifest, library))
        .unwrap_or(false)
        || found32
            .as_ref()
            .map(|(manifest, library)| update_available32(manifest, library))
            .unwrap_or(false)
        || stale_managed_32;

    let (installed, dev_build, manifest_path, library_path, source_dir, message) = if !supported {
        (
            false,
            false,
            None,
            None,
            None,
            "The Vulkan FSR layer is Linux-only. Windows DXGI is not implemented in this build.",
        )
    } else {
        match found {
            Some((manifest, library)) => {
                let dir = manifest.parent().map(Path::to_path_buf);
                let dev = dir
                    .as_ref()
                    .map(|d| d.ends_with("vk-layer/build"))
                    .unwrap_or(false);
                let message = if update_available {
                    "A newer bundled layer is available. Update the user install."
                } else if installed_for_games {
                    "Layer installed. Attach a running Vulkan game from the dashboard."
                } else if dev {
                    "Layer compiled in the repository. Install it for this user to enable it."
                } else {
                    "Layer bundled with Zyrax. Install it for this user to enable it."
                };
                (
                    true,
                    dev,
                    Some(manifest.to_string_lossy().to_string()),
                    Some(library.to_string_lossy().to_string()),
                    dir.map(|d| d.to_string_lossy().to_string()),
                    message,
                )
            }
            None => (
                false,
                false,
                None,
                None,
                None,
                "Layer not found. Reinstall Zyrax or build it with vk-layer/build.sh.",
            ),
        }
    };

    LayerStatus {
        supported,
        installed,
        installed_for_games,
        managed_install,
        update_available,
        dev_build,
        manifest_path,
        library_path,
        source_dir,
        stats_path: stats_file
            .as_ref()
            .map(|path| path.to_string_lossy().to_string())
            .unwrap_or_default(),
        stats,
        active,
        message: message.to_string(),
    }
}

#[tauri::command]
pub fn install_layer(app: tauri::AppHandle) -> Result<LayerStatus, String> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Err(
            "The Vulkan FSR layer is Linux-only; there is nothing to install on this platform."
                .to_string(),
        )
    }

    #[cfg(target_os = "linux")]
    {
        let (manifest, library) = find_layer(&app).ok_or_else(|| {
            "No layer found. Reinstall Zyrax or build it with vk-layer/build.sh.".to_string()
        })?;

        let target = managed_install_dir()?;

        fs::create_dir_all(&target).map_err(|e| format!("create {}: {e}", target.display()))?;

        copy_pair(&manifest, &library, &target, MANIFEST_NAME, LIBRARY_NAME)?;
        if let Some((manifest32, library32)) = find_layer32(&app) {
            copy_pair(
                &manifest32,
                &library32,
                &target,
                MANIFEST32_NAME,
                LIBRARY32_NAME,
            )?;
        } else {
            remove_managed_32(&target)?;
        }

        Ok(get_layer_status(app))
    }
}

#[tauri::command]
pub fn uninstall_layer(app: tauri::AppHandle) -> Result<LayerStatus, String> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Err(
            "The Vulkan FSR layer is Linux-only; there is nothing to uninstall on this platform."
                .to_string(),
        )
    }

    #[cfg(target_os = "linux")]
    {
        let target = managed_install_dir()?;
        let mut removed = false;
        for name in [MANIFEST_NAME, LIBRARY_NAME, MANIFEST32_NAME, LIBRARY32_NAME] {
            let path = target.join(name);
            if path.is_file() {
                fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
                removed = true;
            }
        }
        if !removed {
            return Err(format!("Layer is not installed in {}", target.display()));
        }
        Ok(get_layer_status(app))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn writes_control_file_for_the_layer() {
        let dir = std::env::temp_dir().join(format!("zyrax-control-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("control");
        std::env::set_var("ZYRAX_FSR_CONTROL", &path);

        write_layer_control(&LayerControl {
            pid: 4242,
            enabled: true,
            scale_factor: 1.75,
            sharpness: 0.65,
            overlay: true,
            overlay_show_fps: true,
            overlay_show_scale: false,
            overlay_position: "top-right".into(),
            frame_generation: false,
        })
        .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let body = fs::read_to_string(&path).unwrap();
        assert!(body.contains("enabled=1"));
        assert!(body.contains("pid=4242"));
        assert!(body.contains("scale=1.7500"));
        assert!(body.contains("sharpness=0.6500"));
        assert!(body.contains("overlay=1"));
        assert!(body.contains("overlay_fps=1"));
        assert!(body.contains("overlay_scale=0"));
        assert!(body.contains("overlay_pos=3"));
        assert!(body.contains("frame_gen=0"));

        write_layer_control(&LayerControl {
            pid: 4242,
            enabled: false,
            scale_factor: 1.0,
            sharpness: 0.0,
            overlay: false,
            overlay_show_fps: true,
            overlay_show_scale: true,
            overlay_position: "bottom-left".into(),
            frame_generation: false,
        })
        .unwrap();
        let body = fs::read_to_string(&path).unwrap();
        assert!(body.contains("enabled=0"));

        std::env::remove_var("ZYRAX_FSR_CONTROL");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn private_fallback_dir_is_locked_down() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let uid = unsafe { libc::getuid() };
        let base = std::env::temp_dir().join(format!("zyrax-private-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let dir = base.join("zyrax-1000");
        ensure_private_dir(&dir, uid).unwrap();
        let mode = fs::symlink_metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);

        // Loosen the permissions: the next call must tighten them again.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        ensure_private_dir(&dir, uid).unwrap();
        let mode = fs::symlink_metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);

        // A symlink planted in place of the directory is refused.
        let link = base.join("link");
        symlink(&dir, &link).unwrap();
        let err = ensure_private_dir(&link, uid).unwrap_err();
        assert!(err.contains("not a directory"), "unexpected error: {err}");

        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn parses_stats_written_by_the_layer() {
        let dir = std::env::temp_dir().join(format!("zyrax-layer-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stats.json");
        fs::write(
            &path,
            r#"{"enabled":true,"presents":787,"sharpness":0.800,"width":939,"height":1016,"renderWidth":626,"renderHeight":677,"upscale":true,"scale":1.500,"format":97,"pid":123,"timestamp":1700000000}"#,
        )
        .unwrap();

        let stats = read_stats(&path).expect("stats should parse");
        assert!(stats.enabled);
        assert_eq!(stats.presents, 787);
        assert!((stats.sharpness - 0.8).abs() < 1e-6);
        assert_eq!((stats.width, stats.height), (939, 1016));
        assert_eq!((stats.render_width, stats.render_height), (626, 677));
        assert!(stats.upscale);
        assert!((stats.scale - 1.5).abs() < 1e-6);
        assert_eq!(stats.format, 97);
        assert_eq!(stats.pid, 123);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn copies_both_layer_architectures() {
        let base = std::env::temp_dir().join(format!("zyrax-copy-test-{}", std::process::id()));
        let src = base.join("src");
        let dst = base.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        for (name, body) in [
            (MANIFEST_NAME, b"m64".as_slice()),
            (LIBRARY_NAME, b"l64".as_slice()),
            (MANIFEST32_NAME, b"m32".as_slice()),
            (LIBRARY32_NAME, b"l32".as_slice()),
        ] {
            fs::write(src.join(name), body).unwrap();
        }

        copy_pair(
            &src.join(MANIFEST_NAME),
            &src.join(LIBRARY_NAME),
            &dst,
            MANIFEST_NAME,
            LIBRARY_NAME,
        )
        .unwrap();
        copy_pair(
            &src.join(MANIFEST32_NAME),
            &src.join(LIBRARY32_NAME),
            &dst,
            MANIFEST32_NAME,
            LIBRARY32_NAME,
        )
        .unwrap();

        assert_eq!(fs::read(dst.join(MANIFEST_NAME)).unwrap(), b"m64");
        assert_eq!(fs::read(dst.join(LIBRARY_NAME)).unwrap(), b"l64");
        assert_eq!(fs::read(dst.join(MANIFEST32_NAME)).unwrap(), b"m32");
        assert_eq!(fs::read(dst.join(LIBRARY32_NAME)).unwrap(), b"l32");

        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn copy_replaces_atomically_and_leaves_no_temps() {
        let base = std::env::temp_dir().join(format!("zyrax-atomic-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src = base.join("src");
        let dst = base.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        let source = src.join(LIBRARY_NAME);
        let target = dst.join(LIBRARY_NAME);
        fs::write(&source, b"new-bytes").unwrap();
        fs::write(&target, b"old-bytes").unwrap();

        copy_if_needed(&source, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new-bytes");
        let leftovers = || -> Vec<String> {
            fs::read_dir(&dst)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().to_string())
                .filter(|name| name != LIBRARY_NAME)
                .collect()
        };
        assert!(
            leftovers().is_empty(),
            "temporary files left behind: {:?}",
            leftovers()
        );

        // A failed copy leaves the installed layer untouched and no temp file.
        fs::remove_file(&source).unwrap();
        assert!(copy_if_needed(&source, &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"new-bytes");
        assert!(
            leftovers().is_empty(),
            "temporary files left behind: {:?}",
            leftovers()
        );

        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn layer_sources_skip_the_managed_install_dir() {
        let base = std::env::temp_dir().join(format!("zyrax-source-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let managed = base.join("managed");
        let source = base.join("source");
        fs::create_dir_all(&managed).unwrap();
        fs::create_dir_all(&source).unwrap();

        // The install dir has both architectures; the bundled source only the
        // 64-bit pair (as when the 32-bit toolchain is unavailable).
        for (dir, names) in [
            (
                &managed,
                vec![MANIFEST_NAME, LIBRARY_NAME, MANIFEST32_NAME, LIBRARY32_NAME],
            ),
            (&source, vec![MANIFEST_NAME, LIBRARY_NAME]),
        ] {
            for name in names {
                fs::write(dir.join(name), b"layer").unwrap();
            }
        }

        let dirs = vec![managed.clone(), source.clone()];
        let managed_opt = Some(managed.as_path());

        // The 64-bit pair comes from the bundled source, not the install dir.
        let (manifest, _) = find_layer_in(&dirs, managed_opt, MANIFEST_NAME, LIBRARY_NAME).unwrap();
        assert_eq!(manifest, source.join(MANIFEST_NAME));

        // The stale 32-bit pair in the install dir is not a source.
        assert!(find_layer_in(&dirs, managed_opt, MANIFEST32_NAME, LIBRARY32_NAME).is_none());
        // Without the exclusion it would be found, which was the bug.
        assert!(find_layer_in(&dirs, None, MANIFEST32_NAME, LIBRARY32_NAME).is_some());

        fs::remove_dir_all(&base).ok();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn removes_stale_32_bit_layer_only() {
        let dir = std::env::temp_dir().join(format!("zyrax-stale32-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (name, body) in [
            (MANIFEST_NAME, b"m64".as_slice()),
            (LIBRARY_NAME, b"l64".as_slice()),
            (MANIFEST32_NAME, b"m32".as_slice()),
            (LIBRARY32_NAME, b"l32".as_slice()),
            ("unrelated.txt", b"keep".as_slice()),
        ] {
            fs::write(dir.join(name), body).unwrap();
        }

        remove_managed_32(&dir).unwrap();
        assert!(!dir.join(MANIFEST32_NAME).exists());
        assert!(!dir.join(LIBRARY32_NAME).exists());
        assert!(dir.join(MANIFEST_NAME).exists());
        assert!(dir.join(LIBRARY_NAME).exists());
        assert!(dir.join("unrelated.txt").exists());

        // Calling it again on an already clean directory is not an error.
        remove_managed_32(&dir).unwrap();

        fs::remove_dir_all(&dir).ok();
    }

    fn sample_stats(enabled: bool, timestamp: i64) -> LayerStats {
        LayerStats {
            enabled,
            presents: 1,
            sharpness: 0.5,
            width: 100,
            height: 100,
            render_width: 50,
            render_height: 50,
            upscale: true,
            scale: 1.5,
            format: 44,
            pid: 1,
            timestamp,
        }
    }

    #[test]
    fn stats_are_active_only_when_recent_and_enabled() {
        let now = 1_000;
        assert!(stats_are_active(now, &sample_stats(true, now)));
        assert!(stats_are_active(now, &sample_stats(true, now - 3)));
        assert!(!stats_are_active(now, &sample_stats(true, now - 4)));
        // Small clock skew into the future is tolerated.
        assert!(stats_are_active(now, &sample_stats(true, now + 3)));
        assert!(!stats_are_active(now, &sample_stats(true, now + 4)));
        assert!(!stats_are_active(now, &sample_stats(false, now)));
        assert!(!stats_are_active(now, &sample_stats(true, 0)));
        // Malformed extremes must not panic or overflow.
        assert!(!stats_are_active(now, &sample_stats(true, i64::MIN)));
        assert!(!stats_are_active(now, &sample_stats(true, i64::MAX)));
    }
}
