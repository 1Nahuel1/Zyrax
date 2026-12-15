use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{Pid, ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningProcess {
    pub pid: u32,
    pub name: String,
    pub exe: Option<String>,
    pub memory_mb: u64,
    pub cpu_usage: f32,
}

const SYSTEM_PROCESS_BLOCKLIST: &[&str] = &[
    "system",
    "system idle process",
    "idle",
    "kernel_task",
    "kthreadd",
    "init",
    "systemd",
    "zyrax",
    "explorer.exe",
    "svchost.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "lsass.exe",
    "services.exe",
    "smss.exe",
    "dwm.exe",
    "conhost.exe",
    "runtimebroker.exe",
    "registry",
    "memory compression",
];

/// Minimum time between refreshes. sysinfo needs two samples separated by at
/// least `MINIMUM_CPU_UPDATE_INTERVAL` to report a meaningful CPU percentage;
/// 500 ms also keeps the polling cheap.
const REFRESH_INTERVAL: Duration = Duration::from_millis(500);

fn is_system_process(name: &str) -> bool {
    let lower = name.to_lowercase();
    SYSTEM_PROCESS_BLOCKLIST
        .iter()
        .any(|b| lower == *b || lower.starts_with("systemd-"))
}

/// sysinfo also lists Linux tasks (threads) as processes, with the thread name
/// as `name` (for example a game's `WSI swapchain` thread). The layer compares
/// the control file PID against `getpid()`, so attaching to a TID never works;
/// only real processes may be offered or attached.
pub(crate) fn is_main_process(process: &sysinfo::Process) -> bool {
    process.thread_kind().is_none()
}

fn running_process(pid: Pid, process: &sysinfo::Process) -> RunningProcess {
    RunningProcess {
        pid: pid.as_u32(),
        name: process.name().to_string_lossy().to_string(),
        exe: process.exe().map(|path| path.to_string_lossy().to_string()),
        memory_mb: process.memory() / (1024 * 1024),
        cpu_usage: process.cpu_usage(),
    }
}

struct SamplerInner {
    sys: System,
    last_refresh: Instant,
}

/// Keeps one `System` alive across calls so CPU usage is measured between two
/// samples instead of being reset on every invocation.
pub struct ProcessSampler {
    inner: Mutex<SamplerInner>,
}

impl Default for ProcessSampler {
    fn default() -> Self {
        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        Self {
            inner: Mutex::new(SamplerInner {
                sys,
                last_refresh: Instant::now(),
            }),
        }
    }
}

impl ProcessSampler {
    /// Runs `f` with the shared `System`, refreshing first when the previous
    /// sample is old enough for a reliable CPU delta.
    fn with_system<T>(&self, f: impl FnOnce(&System) -> T) -> T {
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        if inner.last_refresh.elapsed() >= REFRESH_INTERVAL {
            inner.sys.refresh_processes(ProcessesToUpdate::All, true);
            inner.last_refresh = Instant::now();
        }
        f(&inner.sys)
    }
}

/// Returns processes that are plausible game/application candidates,
/// sorted by memory usage (descending).
#[tauri::command]
pub fn list_processes(sampler: tauri::State<ProcessSampler>) -> Vec<RunningProcess> {
    sampler.with_system(|sys| {
        let mut processes: Vec<RunningProcess> = sys
            .processes()
            .iter()
            .filter_map(|(pid, process)| {
                if !is_main_process(process) {
                    return None;
                }
                let name = process.name().to_string_lossy().to_string();
                if name.is_empty() || is_system_process(&name) {
                    return None;
                }
                Some(running_process(*pid, process))
            })
            .collect();

        processes.sort_by_key(|p| std::cmp::Reverse(p.memory_mb));
        processes.truncate(200);
        processes
    })
}

/// Returns a live refresh of a single process' CPU and memory usage.
#[tauri::command]
pub fn get_process_stats(
    pid: u32,
    sampler: tauri::State<ProcessSampler>,
) -> Option<RunningProcess> {
    sampler.with_system(|sys| {
        let pid = Pid::from_u32(pid);
        sys.process(pid)
            .map(|process| running_process(pid, process))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocklist_matches_system_processes() {
        assert!(is_system_process("systemd"));
        assert!(is_system_process("systemd-logind"));
        assert!(is_system_process("zyrax"));
        assert!(is_system_process("explorer.exe"));
        assert!(!is_system_process("steam"));
        assert!(!is_system_process("vkcube"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn threads_are_not_main_processes() {
        // sysinfo lists Linux tasks as processes; make sure the filter that
        // keeps them out of the game scan and the process picker works.
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let handle = std::thread::Builder::new()
            .name("zyrax-thr-test".into())
            .spawn(move || {
                ready_tx.send(()).unwrap();
                let _ = release_rx.recv();
            })
            .expect("spawn test thread");
        ready_rx.recv().unwrap();

        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::All, true);

        let main = sys
            .process(Pid::from_u32(std::process::id()))
            .expect("own process is listed");
        assert!(is_main_process(main));

        let thread = sys
            .processes()
            .values()
            .find(|p| p.name().to_string_lossy() == "zyrax-thr-test")
            .expect("thread is listed by sysinfo");
        assert!(!is_main_process(thread));

        release_tx.send(()).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn sampler_can_be_queried_repeatedly() {
        let sampler = ProcessSampler::default();
        let first = sampler.with_system(|sys| sys.processes().len());
        let second = sampler.with_system(|sys| sys.processes().len());
        assert!(first > 0);
        assert!(second > 0);
    }
}
