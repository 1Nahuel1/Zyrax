use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tauri::Manager;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub game_exe: Option<String>,
    pub upscaler: String,
    pub scale_factor: f32,
    pub sharpness: f32,
    pub frame_generation: bool,
    pub frame_gen_multiplier: u8,
    pub overlay_enabled: bool,
    #[serde(default = "default_true")]
    pub overlay_show_fps: bool,
    #[serde(default = "default_true")]
    pub overlay_show_scale: bool,
    #[serde(default = "default_overlay_position")]
    pub overlay_position: String,
    pub hotkey_toggle: String,
}

fn default_true() -> bool {
    true
}

fn default_overlay_position() -> String {
    "bottom-left".into()
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: "default".into(),
            name: "Default".into(),
            game_exe: None,
            upscaler: "fsr".into(),
            scale_factor: 1.5,
            sharpness: 0.5,
            frame_generation: false,
            frame_gen_multiplier: 2,
            overlay_enabled: true,
            overlay_show_fps: true,
            overlay_show_scale: true,
            overlay_position: "bottom-left".into(),
            hotkey_toggle: "F11".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppData {
    pub profiles: Vec<Profile>,
    pub active_profile_id: Option<String>,
}

fn data_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("no config dir: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir failed: {e}"))?;
    Ok(dir.join("zyrax.json"))
}

fn normalize_position(position: &str) -> &'static str {
    match position.trim().to_ascii_lowercase().as_str() {
        "top-left" => "top-left",
        "top-right" => "top-right",
        "bottom-right" => "bottom-right",
        _ => "bottom-left",
    }
}

/// Repairs values that are no longer valid (frame generation was never
/// implemented, upscalers other than FSR are rejected, ranges are clamped).
/// Returns true when anything changed so callers can persist the repair.
fn sanitize_profile(profile: &mut Profile) -> bool {
    let mut changed = false;

    if profile.frame_generation {
        profile.frame_generation = false;
        changed = true;
    }

    let upscaler = profile.upscaler.trim().to_ascii_lowercase();
    if upscaler != "fsr" {
        profile.upscaler = "fsr".into();
        changed = true;
    } else if upscaler != profile.upscaler {
        profile.upscaler = upscaler;
        changed = true;
    }

    if !profile.scale_factor.is_finite() {
        profile.scale_factor = 1.5;
        changed = true;
    }
    let scale = profile.scale_factor.clamp(1.0, 4.0);
    if (scale - profile.scale_factor).abs() > f32::EPSILON {
        profile.scale_factor = scale;
        changed = true;
    }

    if !profile.sharpness.is_finite() {
        profile.sharpness = 0.5;
        changed = true;
    }
    let sharpness = profile.sharpness.clamp(0.0, 1.0);
    if (sharpness - profile.sharpness).abs() > f32::EPSILON {
        profile.sharpness = sharpness;
        changed = true;
    }

    let position = normalize_position(&profile.overlay_position);
    if position != profile.overlay_position {
        profile.overlay_position = position.into();
        changed = true;
    }

    let hotkey = profile.hotkey_toggle.trim();
    if hotkey.is_empty() {
        profile.hotkey_toggle = "F11".into();
        changed = true;
    } else if hotkey != profile.hotkey_toggle {
        profile.hotkey_toggle = hotkey.into();
        changed = true;
    }

    let name: String = profile.name.trim().chars().take(48).collect();
    if name.is_empty() {
        profile.name = "Profile".into();
        changed = true;
    } else if name != profile.name {
        profile.name = name;
        changed = true;
    }

    changed
}

fn sanitize(data: &mut AppData) -> bool {
    let mut changed = false;
    for profile in &mut data.profiles {
        changed |= sanitize_profile(profile);
    }
    if let Some(id) = data.active_profile_id.as_deref() {
        if !data.profiles.iter().any(|profile| profile.id == id) {
            data.active_profile_id = None;
            changed = true;
        }
    }
    changed
}

/// Keep `active_profile_id` pointing at an existing profile.
///
/// The UI falls back to the first profile when no id is selected, so leaving
/// the backend value as `None` makes both sides disagree: the next
/// `save_profile` returns `activeProfileId: null`, and deleting the profile the
/// UI considers active no longer refreshes the global hotkey.
fn ensure_active_profile(data: &mut AppData) -> bool {
    if let Some(id) = data.active_profile_id.as_deref() {
        if data.profiles.iter().any(|profile| profile.id == id) {
            return false;
        }
    }
    match data.profiles.first() {
        Some(first) if data.active_profile_id.as_deref() != Some(first.id.as_str()) => {
            data.active_profile_id = Some(first.id.clone());
            true
        }
        Some(_) => false,
        None => {
            let changed = data.active_profile_id.is_some();
            data.active_profile_id = None;
            changed
        }
    }
}

/// Reads the config from disk and repairs stale/invalid values in memory.
/// The second value reports whether a repair is worth persisting.
fn read_data(app: &tauri::AppHandle) -> (AppData, bool) {
    let Ok(path) = data_path(app) else {
        return (AppData::default(), false);
    };
    let mut data = match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => AppData::default(),
    };
    let changed = sanitize(&mut data);
    (data, changed)
}

pub(crate) fn load(app: &tauri::AppHandle) -> AppData {
    read_data(app).0
}

fn save(app: &tauri::AppHandle, data: &AppData) -> Result<(), String> {
    let path = data_path(app)?;
    let raw = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    // Write to a temporary file in the same directory and rename it over the
    // final path, so a crash mid-write cannot leave a truncated config.
    let tmp = path.with_file_name(format!("zyrax.json.tmp.{}", std::process::id()));
    fs::write(&tmp, raw).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|e| format!("rename {}: {e}", path.display()))
}

pub(crate) fn active_hotkey(app: &tauri::AppHandle) -> Option<String> {
    let data = load(app);
    let active = data
        .active_profile_id
        .as_deref()
        .and_then(|id| data.profiles.iter().find(|p| p.id == id))
        .or_else(|| data.profiles.first())?;
    Some(active.hotkey_toggle.clone())
}

#[tauri::command]
pub fn get_profiles(app: tauri::AppHandle) -> AppData {
    let (mut data, mut changed) = read_data(&app);
    if data.profiles.is_empty() {
        data.profiles.push(Profile::default());
        changed = true;
    }
    changed |= ensure_active_profile(&mut data);
    if changed {
        let _ = save(&app, &data);
    }
    data
}

#[tauri::command]
pub fn save_profile(app: tauri::AppHandle, mut profile: Profile) -> Result<AppData, String> {
    if profile.id.trim().is_empty() {
        return Err("Profile id cannot be empty".to_string());
    }
    sanitize_profile(&mut profile);
    let mut data = load(&app);
    match data.profiles.iter_mut().find(|p| p.id == profile.id) {
        Some(existing) => *existing = profile,
        None => data.profiles.push(profile),
    }
    ensure_active_profile(&mut data);
    save(&app, &data)?;
    Ok(data)
}

#[tauri::command]
pub fn delete_profile(app: tauri::AppHandle, id: String) -> Result<AppData, String> {
    let mut data = load(&app);
    data.profiles.retain(|p| p.id != id);
    ensure_active_profile(&mut data);
    save(&app, &data)?;
    Ok(data)
}

#[tauri::command]
pub fn set_active_profile(app: tauri::AppHandle, id: Option<String>) -> Result<AppData, String> {
    let mut data = load(&app);
    data.active_profile_id = id;
    ensure_active_profile(&mut data);
    save(&app, &data)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_repairs_unsupported_values() {
        let mut profile = Profile {
            name: "  ".into(),
            upscaler: "dlss".into(),
            scale_factor: 9.0,
            sharpness: -1.0,
            frame_generation: true,
            overlay_position: "middle".into(),
            hotkey_toggle: "  ".into(),
            ..Profile::default()
        };

        assert!(sanitize_profile(&mut profile));
        assert_eq!(profile.name, "Profile");
        assert_eq!(profile.upscaler, "fsr");
        assert_eq!(profile.scale_factor, 4.0);
        assert_eq!(profile.sharpness, 0.0);
        assert!(!profile.frame_generation);
        assert_eq!(profile.overlay_position, "bottom-left");
        assert_eq!(profile.hotkey_toggle, "F11");
    }

    #[test]
    fn sanitize_trims_and_caps_profile_names() {
        let mut padded = Profile {
            name: "  My Game  ".into(),
            ..Profile::default()
        };
        assert!(sanitize_profile(&mut padded));
        assert_eq!(padded.name, "My Game");

        let mut long = Profile {
            name: "x".repeat(80),
            ..Profile::default()
        };
        assert!(sanitize_profile(&mut long));
        assert_eq!(long.name, "x".repeat(48));
    }

    #[test]
    fn sanitize_leaves_a_valid_profile_untouched() {
        let mut profile = Profile::default();
        assert!(!sanitize_profile(&mut profile));
        assert!(!profile.frame_generation);
    }

    #[test]
    fn sanitize_clears_a_dangling_active_profile() {
        let mut data = AppData {
            profiles: vec![Profile::default()],
            active_profile_id: Some("missing".into()),
        };
        assert!(sanitize(&mut data));
        assert!(data.active_profile_id.is_none());
    }

    #[test]
    fn ensure_active_profile_selects_the_first_profile() {
        let mut data = AppData {
            profiles: vec![Profile::default()],
            active_profile_id: None,
        };
        assert!(ensure_active_profile(&mut data));
        assert_eq!(data.active_profile_id.as_deref(), Some("default"));
        // Idempotent once a valid profile is selected.
        assert!(!ensure_active_profile(&mut data));
    }

    #[test]
    fn ensure_active_profile_replaces_a_dangling_id() {
        let mut data = AppData {
            profiles: vec![Profile::default()],
            active_profile_id: Some("missing".into()),
        };
        assert!(ensure_active_profile(&mut data));
        assert_eq!(data.active_profile_id.as_deref(), Some("default"));
    }

    #[test]
    fn ensure_active_profile_clears_the_id_without_profiles() {
        let mut data = AppData {
            profiles: Vec::new(),
            active_profile_id: Some("default".into()),
        };
        assert!(ensure_active_profile(&mut data));
        assert!(data.active_profile_id.is_none());
        // Nothing to select and nothing changed.
        assert!(!ensure_active_profile(&mut data));
    }
}
