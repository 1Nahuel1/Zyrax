use serde::Serialize;
use std::path::{Path, PathBuf};
use sysinfo::{ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedGame {
    pub pid: u32,
    pub name: String,
    pub exe: Option<String>,
    pub launcher: Option<String>,
    pub source: String,
}

/// Known game executables / directories used to heuristically identify games
/// running under Proton/Wine or natively.
const GAME_DIR_HINTS: &[&str] = &[
    "steamapps/common",
    "steam/steamapps",
    "common/steamapps",
    "epic games",
    "gog games",
    "gog galaxy",
    "ea games",
    "ubisoft",
    "battle.net",
    "riot games",
    "games/",
    "prefix/drive_c",
    "compatdata",
];

const LAUNCHERS: &[&str] = &[
    "steam",
    "steam.exe",
    "epicgameslauncher.exe",
    "galaxyclient.exe",
    "eadesktop.exe",
    "battle.net.exe",
    "riotclientservices.exe",
    "heroic",
    "lutris",
    "bottles",
    "proton",
    "wine",
    "wine64",
    "wine-preloader",
    "gamescope",
];

/// Path components that identify a Wine/Proton prefix. Used to classify a
/// Windows game running under Proton even when its launcher is Steam.
const RUNTIME_COMPONENTS: &[&str] = &["compatdata", "pfx", "drive_c", "wine", "wine64", "proton"];

/// Windows/Proton helper processes that live inside the prefix but are not the
/// game itself. Without this filter `drive_c` makes them look like games.
const SYSTEM_PROCESSES: &[&str] = &[
    "explorer.exe",
    "services.exe",
    "winedevice.exe",
    "plugplay.exe",
    "svchost.exe",
    "rpcss.exe",
    "conhost.exe",
    "cmd.exe",
    "start.exe",
    "winemenubuilder.exe",
    "mscorsvw.exe",
    "tabtip.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "gameoverlayui.exe",
    "wineboot.exe",
    "wineserver",
    "wine64-preloader",
    "rundll32.exe",
    "regsvr32.exe",
];

fn path_components<'a>(lower: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    lower
        .split(['/', '\\'])
        .filter(|component| !component.is_empty())
}

fn detect_launcher(exe: &Path) -> Option<String> {
    let lower = exe.to_string_lossy().to_lowercase();
    // Match whole path components, not arbitrary substrings, so a game folder
    // named "steamworld" is not mistaken for a Steam install. Prefer the most
    // specific (longest) match so "steam.exe" wins over "steam".
    let components: Vec<&str> = path_components(&lower).collect();
    LAUNCHERS
        .iter()
        .filter(|launcher| components.iter().any(|component| *component == **launcher))
        .max_by_key(|launcher| launcher.len())
        .map(|launcher| (*launcher).to_string())
}

fn is_wine_runtime(exe: &Path) -> bool {
    let lower = exe.to_string_lossy().to_lowercase();
    let found = path_components(&lower).any(|component| RUNTIME_COMPONENTS.contains(&component));
    found
}

fn is_system_process(name: &str) -> bool {
    let lower = name.to_lowercase();
    SYSTEM_PROCESSES.contains(&lower.as_str())
}

fn looks_like_game(exe: &Path) -> bool {
    // Normalize Windows separators so hints like "games/" also match
    // "C:\Games\Foo\foo.exe".
    let lower = exe.to_string_lossy().to_lowercase().replace('\\', "/");
    GAME_DIR_HINTS.iter().any(|hint| lower.contains(hint))
}

fn is_launcher_or_runtime(name: &str) -> bool {
    let lower = name.to_lowercase();
    LAUNCHERS
        .iter()
        .any(|l| lower == *l || lower.starts_with(&format!("{}.", l)))
}

/// Scans running processes and returns likely candidates for games.
#[tauri::command]
pub fn scan_games() -> Vec<DetectedGame> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut games: Vec<DetectedGame> = sys
        .processes()
        .iter()
        .filter_map(|(pid, proc_)| {
            if !crate::processes::is_main_process(proc_) {
                return None;
            }
            let name = proc_.name().to_string_lossy().to_string();
            if name.is_empty() || is_launcher_or_runtime(&name) || is_system_process(&name) {
                return None;
            }
            let exe_path = proc_.exe().map(PathBuf::from);

            let in_game_dir = exe_path.as_deref().map(looks_like_game).unwrap_or(false);
            let launcher = exe_path.as_deref().and_then(detect_launcher);
            // Proton games live inside a compatdata/prefix; classify them by
            // path first, then fall back to the launcher name.
            let is_wine_game = exe_path.as_deref().map(is_wine_runtime).unwrap_or(false)
                || launcher
                    .as_deref()
                    .map(|l| l.contains("wine") || l.contains("proton"))
                    .unwrap_or(false);

            if !in_game_dir && !is_wine_game {
                return None;
            }

            Some(DetectedGame {
                pid: pid.as_u32(),
                name,
                exe: exe_path.map(|p| p.to_string_lossy().to_string()),
                launcher,
                source: if is_wine_game {
                    "proton".to_string()
                } else {
                    "native".to_string()
                },
            })
        })
        .collect();

    games.sort_by(|a, b| a.name.cmp(&b.name));
    games.dedup_by(|a, b| a.pid == b.pid);
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_like_game_detects_known_dirs() {
        assert!(looks_like_game(Path::new(
            "/home/user/.steam/steam/steamapps/common/GameX/game.exe"
        )));
        assert!(looks_like_game(Path::new(
            "C:\\Program Files\\Epic Games\\GameY\\Binaries\\Win64\\GameY.exe"
        )));
        assert!(looks_like_game(Path::new(
            "/home/user/Games/wine/prefix/drive_c/GameZ/game.exe"
        )));
        assert!(looks_like_game(Path::new("C:\\Games\\GameW\\game.exe")));
        assert!(!looks_like_game(Path::new("/usr/bin/glxgears")));
        assert!(!looks_like_game(Path::new("/bin/ls")));
    }

    #[test]
    fn detect_launcher_matches_known_launchers() {
        // Exact basenames and the most specific match win.
        assert_eq!(
            detect_launcher(Path::new("/usr/bin/wine")),
            Some("wine".to_string())
        );
        assert_eq!(
            detect_launcher(Path::new("/usr/bin/wine64")),
            Some("wine64".to_string())
        );
        assert_eq!(
            detect_launcher(Path::new("/usr/bin/wine-preloader")),
            Some("wine-preloader".to_string())
        );
        assert_eq!(
            detect_launcher(Path::new("/usr/bin/steam")),
            Some("steam".to_string())
        );
        assert_eq!(
            detect_launcher(Path::new("C:\\Program Files (x86)\\Steam\\steam.exe")),
            Some("steam.exe".to_string())
        );
        assert_eq!(
            detect_launcher(Path::new("/opt/Heroic/heroic")),
            Some("heroic".to_string())
        );
        // A launcher name in a parent directory is still detected.
        assert_eq!(
            detect_launcher(Path::new(
                "/home/user/.steam/steam/steamapps/common/GameX/game.exe"
            )),
            Some("steam".to_string())
        );
        // Case-insensitive.
        assert_eq!(
            detect_launcher(Path::new("/usr/bin/WINE64")),
            Some("wine64".to_string())
        );
        // Unrelated executables are not launchers.
        assert_eq!(detect_launcher(Path::new("/usr/bin/glxgears")), None);
        assert_eq!(detect_launcher(Path::new("/usr/bin/notepad")), None);
    }

    #[test]
    fn detect_launcher_does_not_match_substrings() {
        // A game folder that merely contains a launcher name is not a launcher.
        assert_eq!(
            detect_launcher(Path::new("/home/user/Games/steamworlddig/game.exe")),
            None
        );
        assert_eq!(
            detect_launcher(Path::new("/home/user/Games/winetasting/game.exe")),
            None
        );
        // But the real launcher component is still detected.
        assert_eq!(
            detect_launcher(Path::new(
                "/home/user/.steam/steam/steamapps/common/GameX/game.exe"
            )),
            Some("steam".to_string())
        );
    }

    #[test]
    fn is_wine_runtime_detects_prefix_paths() {
        assert!(is_wine_runtime(Path::new(
            "/home/user/.steam/steam/steamapps/compatdata/123/pfx/drive_c/Game/game.exe"
        )));
        assert!(is_wine_runtime(Path::new(
            "/home/user/.wine/drive_c/Games/Game/game.exe"
        )));
        assert!(is_wine_runtime(Path::new(
            "/home/user/Games/wine/prefix/drive_c/GameZ/game.exe"
        )));
        assert!(!is_wine_runtime(Path::new(
            "/home/user/Games/winetasting/game.exe"
        )));
        assert!(!is_wine_runtime(Path::new("/usr/bin/glxgears")));
    }

    #[test]
    fn is_system_process_filters_prefix_helpers() {
        assert!(is_system_process("explorer.exe"));
        assert!(is_system_process("Explorer.EXE"));
        assert!(is_system_process("wineboot.exe"));
        assert!(is_system_process("steamwebhelper.exe"));
        assert!(!is_system_process("Game.exe"));
        assert!(!is_system_process("glxgears"));
    }

    #[test]
    fn is_launcher_or_runtime_matches_exact_and_prefixed() {
        assert!(is_launcher_or_runtime("steam"));
        assert!(is_launcher_or_runtime("steam.exe"));
        assert!(is_launcher_or_runtime("wine64"));
        assert!(is_launcher_or_runtime("wine-preloader"));
        assert!(!is_launcher_or_runtime("steamworks")); // substring, not exact/prefixed
        assert!(!is_launcher_or_runtime("glxgears"));
    }
}
