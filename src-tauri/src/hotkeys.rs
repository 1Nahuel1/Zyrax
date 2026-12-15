use std::str::FromStr;
use std::sync::Mutex;

use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

use crate::{profiles, runtime};

pub const DEFAULT_HOTKEY: &str = "F11";

/// Last accelerator that was registered successfully, used to restore the
/// previous binding if a new one fails to register.
static LAST_HOTKEY: Mutex<Option<String>> = Mutex::new(None);

pub fn handle_event(app: &AppHandle, _shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state == ShortcutState::Pressed {
        runtime::toggle_overlay(app);
    }
}

fn register(app: &AppHandle, accelerator: &str) -> Result<(), String> {
    let accelerator = accelerator.trim();
    if accelerator.is_empty() {
        return Err("Hotkey cannot be empty".to_string());
    }
    // Parse before unregistering anything: an invalid accelerator must never
    // leave the app without a working hotkey.
    let shortcut = Shortcut::from_str(accelerator)
        .map_err(|e| format!("Invalid hotkey \"{accelerator}\": {e}"))?;

    let shortcuts = app.global_shortcut();
    shortcuts
        .unregister_all()
        .map_err(|e| format!("Could not release the previous hotkey: {e}"))?;

    match shortcuts.register(shortcut) {
        Ok(()) => {
            *LAST_HOTKEY
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = Some(accelerator.to_string());
            Ok(())
        }
        Err(error) => {
            // Restore the previous binding so the user is not left without a
            // hotkey after a rejected change.
            let previous = LAST_HOTKEY
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            if let Some(previous) = previous {
                if let Ok(previous) = Shortcut::from_str(&previous) {
                    let _ = shortcuts.register(previous);
                }
            }
            Err(format!("Could not register \"{accelerator}\": {error}"))
        }
    }
}

pub fn register_from_profiles(app: &AppHandle) {
    let requested = profiles::active_hotkey(app).unwrap_or_else(|| DEFAULT_HOTKEY.to_string());
    if let Err(error) = register(app, &requested) {
        tracing::warn!("{error}; falling back to {DEFAULT_HOTKEY}");
        if let Err(fallback) = register(app, DEFAULT_HOTKEY) {
            tracing::warn!("could not register fallback hotkey: {fallback}");
        }
    }
}

#[tauri::command]
pub fn set_global_hotkey(app: AppHandle, accelerator: String) -> Result<(), String> {
    register(&app, &accelerator)
}
