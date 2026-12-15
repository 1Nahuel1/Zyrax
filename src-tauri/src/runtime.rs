use crate::layer;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
#[cfg(target_os = "linux")]
use sysinfo::{Pid, ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum HookState {
    Idle,
    Attaching,
    Active,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub state: HookState,
    pub pid: Option<u32>,
    pub game_name: Option<String>,
    pub upscaler: Option<String>,
    pub scale_factor: f32,
    pub sharpness: f32,
    pub frame_generation: bool,
    pub overlay_enabled: bool,
    pub overlay_show_fps: bool,
    pub overlay_show_scale: bool,
    pub overlay_position: String,
    pub injected_at: Option<u64>,
    pub message: String,
}

impl Default for RuntimeStatus {
    fn default() -> Self {
        Self {
            state: HookState::Idle,
            pid: None,
            game_name: None,
            upscaler: None,
            scale_factor: 1.5,
            sharpness: 0.5,
            frame_generation: false,
            overlay_enabled: false,
            overlay_show_fps: true,
            overlay_show_scale: true,
            overlay_position: "bottom-left".into(),
            injected_at: None,
            message: "Ready. Select a game to attach Zyrax.".into(),
        }
    }
}

pub struct RuntimeState {
    pub status: Mutex<RuntimeStatus>,
}

impl RuntimeState {
    /// Lock the status mutex, recovering from a poisoned mutex instead of
    /// panicking. A panic while holding the lock must not brick the runtime.
    fn lock_status(&self) -> std::sync::MutexGuard<'_, RuntimeStatus> {
        self.status
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            status: Mutex::new(RuntimeStatus::default()),
        }
    }
}

/// Request sent by the frontend when attaching. On non-Linux platforms only
/// `pid` and `game_name` are read (the hook is not implemented), but the full
/// shape is kept so the frontend contract does not change per platform.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachRequest {
    pub pid: u32,
    pub game_name: String,
    pub upscaler: String,
    pub scale_factor: f32,
    pub sharpness: f32,
    pub frame_generation: bool,
    pub overlay_enabled: bool,
    pub overlay_show_fps: bool,
    pub overlay_show_scale: bool,
    pub overlay_position: String,
}

/// Normalize the upscaler name the frontend sends. Only `fsr` is implemented
/// by the Linux Vulkan layer.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn normalize_upscaler(upscaler: &str) -> String {
    upscaler.trim().to_ascii_lowercase()
}

/// Clamp a float setting to a known range, falling back to a safe default when
/// the value is NaN or infinite.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn clamp_finite(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// Map any unknown overlay position to the default `bottom-left`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn normalize_overlay_position(position: &str) -> String {
    match position.to_ascii_lowercase().as_str() {
        "top-left" => "top-left",
        "bottom-right" => "bottom-right",
        "top-right" => "top-right",
        _ => "bottom-left",
    }
    .to_string()
}

#[tauri::command]
pub fn get_runtime_status(state: tauri::State<RuntimeState>) -> RuntimeStatus {
    state.lock_status().clone()
}

#[tauri::command]
pub fn attach_to_game(state: tauri::State<RuntimeState>, request: AttachRequest) -> RuntimeStatus {
    let mut guard = state.lock_status();

    #[cfg(not(target_os = "linux"))]
    {
        *guard = RuntimeStatus {
            state: HookState::Failed,
            pid: Some(request.pid),
            game_name: Some(request.game_name.clone()),
            message: "The DXGI hook is not implemented; the Zyrax Vulkan layer is Linux-only."
                .to_string(),
            ..Default::default()
        };
        guard.clone()
    }

    #[cfg(target_os = "linux")]
    {
        let upscaler = normalize_upscaler(&request.upscaler);
        if upscaler != "fsr" {
            *guard = RuntimeStatus {
                state: HookState::Failed,
                pid: Some(request.pid),
                game_name: Some(request.game_name),
                message: "Only FSR is implemented by the Linux Vulkan layer. Select FSR."
                    .to_string(),
                ..Default::default()
            };
            return guard.clone();
        }

        // Frame generation is not implemented by the layer. Never attach with it
        // enabled; fall back to FSR only and warn the user.
        let frame_generation_requested = request.frame_generation;
        let frame_generation = false;

        let scale_factor = clamp_finite(request.scale_factor, 1.0, 4.0, 1.5);
        let sharpness = clamp_finite(request.sharpness, 0.0, 1.0, 0.5);
        let overlay_position = normalize_overlay_position(&request.overlay_position);

        // Verify the target is a live process, not one of the Linux tasks
        // sysinfo also reports: the layer matches on `getpid()`, so a TID can
        // never be upscaled.
        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        match sys.process(Pid::from_u32(request.pid)) {
            None => {
                *guard = RuntimeStatus {
                    state: HookState::Failed,
                    pid: None,
                    game_name: None,
                    message: format!("Process {} is no longer running.", request.pid),
                    ..Default::default()
                };
                return guard.clone();
            }
            Some(process) if !crate::processes::is_main_process(process) => {
                *guard = RuntimeStatus {
                    state: HookState::Failed,
                    pid: None,
                    game_name: None,
                    message: format!(
                        "Process {} is a thread, not a process. Select the game itself.",
                        request.pid
                    ),
                    ..Default::default()
                };
                return guard.clone();
            }
            Some(_) => {}
        }

        if !layer::layer_installed_for_games() {
            *guard = RuntimeStatus {
                state: HookState::Failed,
                pid: Some(request.pid),
                game_name: Some(request.game_name),
                message: "Vulkan layer is not installed. Install it in Settings first.".to_string(),
                ..Default::default()
            };
            return guard.clone();
        }

        if let Err(e) = layer::write_layer_control(&layer::LayerControl {
            pid: request.pid,
            enabled: true,
            scale_factor,
            sharpness,
            overlay: request.overlay_enabled,
            overlay_show_fps: request.overlay_show_fps,
            overlay_show_scale: request.overlay_show_scale,
            overlay_position: overlay_position.clone(),
            frame_generation,
        }) {
            *guard = RuntimeStatus {
                state: HookState::Failed,
                pid: Some(request.pid),
                game_name: Some(request.game_name),
                message: format!("Could not activate the layer: {e}"),
                ..Default::default()
            };
            return guard.clone();
        }

        *guard = RuntimeStatus {
            state: HookState::Active,
            pid: Some(request.pid),
            game_name: Some(request.game_name.clone()),
            upscaler: Some(upscaler.clone()),
            scale_factor,
            sharpness,
            frame_generation,
            overlay_enabled: request.overlay_enabled,
            overlay_show_fps: request.overlay_show_fps,
            overlay_show_scale: request.overlay_show_scale,
            overlay_position,
            injected_at: Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            ),
            message: if frame_generation_requested {
                format!(
                "Attached to {}. Upscaler: {}, x{scale_factor:.2}. Frame generation is not implemented; attached with FSR only.",
                request.game_name,
                upscaler.to_uppercase()
            )
            } else {
                format!(
                    "Attached to {}. Upscaler: {}, x{scale_factor:.2}, FrameGen: OFF",
                    request.game_name,
                    upscaler.to_uppercase()
                )
            },
        };
        guard.clone()
    }
}

#[tauri::command]
pub fn detach_from_game(state: tauri::State<RuntimeState>) -> RuntimeStatus {
    let mut guard = state.lock_status();
    if let Some(pid) = guard.pid {
        #[cfg(target_os = "linux")]
        {
            if let Err(e) = layer::write_layer_control(&layer::LayerControl {
                pid,
                enabled: false,
                scale_factor: guard.scale_factor,
                sharpness: guard.sharpness,
                overlay: guard.overlay_enabled,
                overlay_show_fps: guard.overlay_show_fps,
                overlay_show_scale: guard.overlay_show_scale,
                overlay_position: guard.overlay_position.clone(),
                frame_generation: guard.frame_generation,
            }) {
                // The game is still upscaled. Keep the attached state so the
                // UI can retry instead of claiming the hooks were released.
                guard.message = format!("Could not detach: {e}");
                return guard.clone();
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = pid;
        }
    }
    *guard = RuntimeStatus {
        message: "Detached. Hooks released.".into(),
        ..Default::default()
    };
    guard.clone()
}

#[tauri::command]
pub fn set_overlay_enabled(state: tauri::State<RuntimeState>, enabled: bool) -> RuntimeStatus {
    let mut guard = state.lock_status();
    guard.overlay_enabled = enabled;
    if guard.state == HookState::Active {
        if let Some(pid) = guard.pid {
            if let Err(e) = layer::write_layer_control(&layer::LayerControl {
                pid,
                enabled: true,
                scale_factor: guard.scale_factor,
                sharpness: guard.sharpness,
                overlay: enabled,
                overlay_show_fps: guard.overlay_show_fps,
                overlay_show_scale: guard.overlay_show_scale,
                overlay_position: guard.overlay_position.clone(),
                frame_generation: guard.frame_generation,
            }) {
                // The layer never saw the change; keep the old flag so the UI
                // and the profile do not claim an overlay state that is not
                // actually active.
                guard.overlay_enabled = !enabled;
                guard.message = format!("Overlay toggle failed: {e}");
                return guard.clone();
            }
        }
    }
    guard.clone()
}

/// Write a neutral control file so a stale attach from a previous run cannot
/// keep FSR enabled for a recycled PID.
pub(crate) fn reset_control() {
    let _ = layer::write_layer_control(&layer::LayerControl {
        pid: 0,
        enabled: false,
        scale_factor: 1.5,
        sharpness: 0.5,
        overlay: false,
        overlay_show_fps: true,
        overlay_show_scale: true,
        overlay_position: "bottom-left".into(),
        frame_generation: false,
    });
}

/// Disable FSR for the attached process when the app is exiting.
pub(crate) fn shutdown(app: &tauri::AppHandle) {
    use tauri::Manager;

    let state = app.state::<RuntimeState>();
    let guard = state
        .status
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let _ = layer::write_layer_control(&layer::LayerControl {
        pid: guard.pid.unwrap_or(0),
        enabled: false,
        scale_factor: guard.scale_factor,
        sharpness: guard.sharpness,
        overlay: guard.overlay_enabled,
        overlay_show_fps: guard.overlay_show_fps,
        overlay_show_scale: guard.overlay_show_scale,
        overlay_position: guard.overlay_position.clone(),
        frame_generation: false,
    });
}

pub(crate) fn toggle_overlay(app: &tauri::AppHandle) {
    use tauri::{Emitter, Manager};

    let state = app.state::<RuntimeState>();
    let mut guard = state.lock_status();
    if guard.state != HookState::Active {
        guard.message = "Hotkey pressed, but no game is attached.".into();
        let status = guard.clone();
        drop(guard);
        let _ = app.emit("runtime-status", status);
        return;
    }

    let enabled = !guard.overlay_enabled;
    guard.overlay_enabled = enabled;
    if let Some(pid) = guard.pid {
        match layer::write_layer_control(&layer::LayerControl {
            pid,
            enabled: true,
            scale_factor: guard.scale_factor,
            sharpness: guard.sharpness,
            overlay: enabled,
            overlay_show_fps: guard.overlay_show_fps,
            overlay_show_scale: guard.overlay_show_scale,
            overlay_position: guard.overlay_position.clone(),
            frame_generation: guard.frame_generation,
        }) {
            Ok(()) => {
                guard.message = format!("Overlay toggled {}.", if enabled { "on" } else { "off" })
            }
            Err(e) => {
                // Revert so the emitted status matches what the layer is doing.
                guard.overlay_enabled = !enabled;
                guard.message = format!("Overlay toggle failed: {e}");
            }
        }
    }
    let status = guard.clone();
    drop(guard);
    let _ = app.emit("runtime-status", status);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upscaler_is_trimmed_and_lowercased() {
        assert_eq!(normalize_upscaler("  FSR "), "fsr");
        assert_eq!(normalize_upscaler("Fsr"), "fsr");
        assert_eq!(normalize_upscaler("dlss"), "dlss");
    }

    #[test]
    fn scale_and_sharpness_are_clamped() {
        assert_eq!(clamp_finite(1.5, 1.0, 4.0, 1.5), 1.5);
        assert_eq!(clamp_finite(0.5, 1.0, 4.0, 1.5), 1.0);
        assert_eq!(clamp_finite(9.0, 1.0, 4.0, 1.5), 4.0);
        assert_eq!(clamp_finite(f32::NAN, 1.0, 4.0, 1.5), 1.5);
        assert_eq!(clamp_finite(f32::INFINITY, 0.0, 1.0, 0.5), 0.5);
        assert_eq!(clamp_finite(-1.0, 0.0, 1.0, 0.5), 0.0);
    }

    #[test]
    fn overlay_position_normalizes_and_defaults() {
        assert_eq!(normalize_overlay_position("TOP-LEFT"), "top-left");
        assert_eq!(normalize_overlay_position("bottom-right"), "bottom-right");
        assert_eq!(normalize_overlay_position("Top-Right"), "top-right");
        assert_eq!(normalize_overlay_position("bottom-left"), "bottom-left");
        assert_eq!(normalize_overlay_position("center"), "bottom-left");
    }

    #[test]
    fn runtime_status_defaults_are_safe() {
        let status = RuntimeStatus::default();
        assert_eq!(status.state, HookState::Idle);
        assert_eq!(status.scale_factor, 1.5);
        assert_eq!(status.sharpness, 0.5);
        assert!(!status.frame_generation);
        assert_eq!(status.overlay_position, "bottom-left");
    }

    #[test]
    fn runtime_status_serializes_camel_case() {
        let json = serde_json::to_value(RuntimeStatus::default()).unwrap();
        assert_eq!(json["scaleFactor"], 1.5);
        assert_eq!(json["frameGeneration"], false);
        assert_eq!(json["state"], "idle");
    }
}
