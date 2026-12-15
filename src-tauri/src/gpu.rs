use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub driver: String,
    pub vram_mb: u64,
    pub api_support: Vec<String>,
}

#[allow(dead_code)]
fn vendor_from_name(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.contains("nvidia") || lower.contains("geforce") || lower.contains("quadro") {
        "NVIDIA"
    } else if lower.contains("amd") || lower.contains("radeon") || lower.contains("ati") {
        "AMD"
    } else if lower.contains("intel") {
        "Intel"
    } else {
        "Unknown"
    }
}

/// API surface that Zyrax can actually use on the current platform.
///
/// The GPU vendor does not change which APIs exist: on Linux the bundled
/// Vulkan layer implements FSR 1.0 for every vendor, and DirectX/DLSS are not
/// available at all.
fn apis_for_platform(_vendor: &str, is_linux: bool) -> Vec<String> {
    let mut apis = vec!["Vulkan".to_string(), "OpenGL".to_string()];
    if is_linux {
        apis.push("FSR (Vulkan layer)".into());
    } else {
        apis.push("DirectX 11".into());
        apis.push("DirectX 12".into());
    }
    apis
}

#[cfg(target_os = "linux")]
fn detect_gpus_linux() -> Vec<GpuInfo> {
    use std::fs;
    let mut gpus = Vec::new();
    let drm_path = std::path::Path::new("/sys/class/drm");
    let Ok(entries) = fs::read_dir(drm_path) else {
        return gpus;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let device = entry.path().join("device");
        let read = |file: &str| {
            fs::read_to_string(device.join(file))
                .ok()
                .map(|s| s.trim().to_string())
        };
        let vendor_id = read("vendor").unwrap_or_default();
        let device_id = read("device").unwrap_or_default();
        let driver = fs::read_link(device.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| "unknown".into());

        let vendor = match vendor_id.as_str() {
            "0x10de" => "NVIDIA",
            "0x1002" | "0x1022" => "AMD",
            "0x8086" => "Intel",
            _ => "Unknown",
        }
        .to_string();

        let vram_mb = read("mem_info_vram_total")
            .and_then(|s| s.parse::<u64>().ok())
            .map(|b| b / (1024 * 1024))
            .unwrap_or(0);

        let display = format!("{} GPU [{}:{}]", vendor, vendor_id, device_id);
        gpus.push(GpuInfo {
            name: display,
            vendor: vendor.clone(),
            driver,
            vram_mb,
            api_support: apis_for_platform(&vendor, true),
        });
    }
    gpus
}

/// `AdapterRAM` is a 32-bit byte count. Adapters with 4 GiB or more come back
/// as `u32::MAX`, so treating it literally would claim a 12 GiB card has
/// 4095 MB. Report that sentinel as unknown (0) instead.
fn adapter_ram_to_mb(raw: u64) -> u64 {
    if raw == u32::MAX as u64 {
        0
    } else {
        raw / (1024 * 1024)
    }
}

fn gpu_entry(name: &str, driver: &str, ram_bytes: u64) -> Option<GpuInfo> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let vendor = vendor_from_name(name).to_string();
    Some(GpuInfo {
        name: name.to_string(),
        vendor: vendor.clone(),
        driver: driver.trim().to_string(),
        vram_mb: adapter_ram_to_mb(ram_bytes),
        api_support: apis_for_platform(&vendor, false),
    })
}

/// Parse `wmic path win32_VideoController get
/// Name,AdapterRAM,DriverVersion /format:csv`.
///
/// WMIC writes a blank line, then a header row, then one row per adapter.
/// CSV columns are emitted in alphabetical order with `Node` first (so
/// `Node,AdapterRAM,DriverVersion,Name`), and that order is not guaranteed by
/// the command line. Parse by header name instead of position. Fields are not
/// quoted, so a comma inside a device name would split the row; GPU names do
/// not contain commas.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn parse_wmic_gpu_csv(text: &str) -> Vec<GpuInfo> {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let Some(header) = lines.next() else {
        return Vec::new();
    };
    let columns: Vec<&str> = header.split(',').map(str::trim).collect();
    let find = |wanted: &str| columns.iter().position(|c| c.eq_ignore_ascii_case(wanted));
    let (Some(name_idx), Some(ram_idx), Some(driver_idx)) =
        (find("Name"), find("AdapterRAM"), find("DriverVersion"))
    else {
        return Vec::new();
    };

    let mut gpus = Vec::new();
    for line in lines {
        let cols: Vec<&str> = line.split(',').collect();
        let get = |idx: usize| cols.get(idx).map(|value| value.trim()).unwrap_or("");
        let ram = get(ram_idx).parse::<u64>().unwrap_or(0);
        if let Some(gpu) = gpu_entry(get(name_idx), get(driver_idx), ram) {
            gpus.push(gpu);
        }
    }
    gpus
}

/// Parse the JSON emitted by `Get-CimInstance Win32_VideoController |
/// Select-Object Name,AdapterRAM,DriverVersion | ConvertTo-Json`.
///
/// `ConvertTo-Json` returns a bare object for a single adapter and an array
/// for several, so both shapes are accepted.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn parse_cim_gpu_json(text: &str) -> Vec<GpuInfo> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim()) else {
        return Vec::new();
    };
    let items: Vec<&serde_json::Value> = match &value {
        serde_json::Value::Array(items) => items.iter().collect(),
        serde_json::Value::Object(_) => vec![&value],
        _ => return Vec::new(),
    };

    let mut gpus = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let name = obj.get("Name").and_then(|v| v.as_str()).unwrap_or("");
        let driver = obj
            .get("DriverVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let ram = match obj.get("AdapterRAM") {
            Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0),
            Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
            _ => 0,
        };
        if let Some(gpu) = gpu_entry(name, driver, ram) {
            gpus.push(gpu);
        }
    }
    gpus
}

#[cfg(target_os = "windows")]
fn detect_gpus_windows() -> Vec<GpuInfo> {
    use std::process::Command;

    if let Ok(out) = Command::new("wmic")
        .args([
            "path",
            "win32_VideoController",
            "get",
            "Name,AdapterRAM,DriverVersion",
            "/format:csv",
        ])
        .output()
    {
        let gpus = parse_wmic_gpu_csv(&String::from_utf8_lossy(&out.stdout));
        if !gpus.is_empty() {
            return gpus;
        }
    }

    // WMIC is deprecated and removed from recent Windows 11 builds. Fall back
    // to the CIM cmdlet, which exposes the same properties.
    let script = "Get-CimInstance Win32_VideoController | Select-Object Name,AdapterRAM,DriverVersion | ConvertTo-Json -Compress";
    if let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
    {
        return parse_cim_gpu_json(&String::from_utf8_lossy(&out.stdout));
    }

    Vec::new()
}

#[tauri::command]
pub fn detect_gpu() -> Vec<GpuInfo> {
    #[cfg(target_os = "linux")]
    {
        detect_gpus_linux()
    }
    #[cfg(target_os = "windows")]
    {
        detect_gpus_windows()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_apis_do_not_promise_directx_or_dlss() {
        let apis = apis_for_platform("NVIDIA", true);
        assert!(apis.contains(&"Vulkan".to_string()));
        assert!(apis.contains(&"OpenGL".to_string()));
        assert!(apis.contains(&"FSR (Vulkan layer)".to_string()));
        assert!(!apis.iter().any(|api| api.starts_with("DirectX")));
        assert!(!apis.iter().any(|api| api == "DLSS"));
    }

    #[test]
    fn windows_apis_include_directx_but_not_dlss() {
        let apis = apis_for_platform("NVIDIA", false);
        assert!(apis.contains(&"DirectX 11".to_string()));
        assert!(apis.contains(&"DirectX 12".to_string()));
        assert!(!apis.iter().any(|api| api == "DLSS"));
        assert!(!apis.iter().any(|api| api == "FSR (Vulkan layer)"));
    }

    #[test]
    fn wmic_csv_is_parsed_by_header_not_position() {
        // Real WMIC shape: a leading blank line, then Node first and the rest
        // alphabetical. The old code assumed Name,AdapterRAM,DriverVersion.
        let text = "\r\nNode,AdapterRAM,DriverVersion,Name\r\n\
                    DESKTOP,4294967295,31.0.15.3699,NVIDIA GeForce RTX 3080\r\n\
                    DESKTOP,1073741824,31.0.101.4502,Intel(R) UHD Graphics 770\r\n";
        let gpus = parse_wmic_gpu_csv(text);
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].name, "NVIDIA GeForce RTX 3080");
        assert_eq!(gpus[0].vendor, "NVIDIA");
        assert_eq!(gpus[0].driver, "31.0.15.3699");
        // u32::MAX is the ">= 4 GiB" sentinel, not 4095 MB.
        assert_eq!(gpus[0].vram_mb, 0);
        assert_eq!(gpus[1].name, "Intel(R) UHD Graphics 770");
        assert_eq!(gpus[1].vendor, "Intel");
        assert_eq!(gpus[1].vram_mb, 1024);
    }

    #[test]
    fn wmic_csv_accepts_reordered_columns() {
        let text = "Node,Name,DriverVersion,AdapterRAM\n\
                    PC,Radeon RX 6800,30.0.21001.1003,17163091968\n";
        let gpus = parse_wmic_gpu_csv(text);
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].name, "Radeon RX 6800");
        assert_eq!(gpus[0].vendor, "AMD");
        assert_eq!(gpus[0].vram_mb, 16368);
    }

    #[test]
    fn wmic_csv_without_a_header_is_ignored() {
        assert!(parse_wmic_gpu_csv("").is_empty());
        assert!(parse_wmic_gpu_csv("DESKTOP,1024,1.0,GPU").is_empty());
    }

    #[test]
    fn cim_json_handles_array_and_single_object() {
        let array = r#"[
            {"Name":"NVIDIA GeForce RTX 4090","AdapterRAM":4294967295,"DriverVersion":"31.0.15.3699"},
            {"Name":"Intel(R) UHD Graphics","AdapterRAM":"1073741824","DriverVersion":"31.0.101.4502"}
        ]"#;
        let gpus = parse_cim_gpu_json(array);
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].name, "NVIDIA GeForce RTX 4090");
        assert_eq!(gpus[0].vram_mb, 0);
        assert_eq!(gpus[1].vram_mb, 1024);

        let single = r#"{"Name":"AMD Radeon RX 7800 XT","AdapterRAM":17163091968,"DriverVersion":"31.0.24033.1003"}"#;
        let gpus = parse_cim_gpu_json(single);
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].vendor, "AMD");
    }

    #[test]
    fn cim_json_ignores_garbage_and_empty_rows() {
        assert!(parse_cim_gpu_json("").is_empty());
        assert!(parse_cim_gpu_json("not json").is_empty());
        assert!(parse_cim_gpu_json(r#"[{"Name":"","AdapterRAM":1}]"#).is_empty());
    }
}
