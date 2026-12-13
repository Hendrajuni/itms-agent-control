use crate::config::{resolve_agent_toml_path, ITMS_DATA_DIR};
use crate::ipc::AgentControlStatus;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const SERVICE_NAME: &str = "ITMSAgentService";
pub const SERVICE_DISPLAY_NAME: &str = "ITMS Endpoint Telemetry Agent";
pub const WATCHDOG_TASK_NAME: &str = "ITMSAgentWatchdog";
pub const MAINTENANCE_LOCK_PATH: &str = r"C:\ProgramData\ITMS\maintenance.lock";
pub const SDDL_UNLOCKED: &str = "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)";

const RUSTDESK_EXE_PATH: &str = r"C:\Program Files\RustDesk\rustdesk.exe";
const RUSTDESK_SERVICE_NAME: &str = "RustDesk";
const RUSTDESK_LOCAL_SERVICE_TOML: &str =
    r"C:\Windows\ServiceProfiles\LocalService\AppData\Roaming\RustDesk\config\RustDesk.toml";

#[derive(Debug, Clone, Default)]
pub struct RustDeskStatus {
    pub installed: bool,
    pub service_state: String,
    pub id: Option<String>,
}

/// Checks whether Windows Service `ITMSAgentService` is registered in SCM.
pub fn is_service_installed() -> bool {
    let Ok(out) = Command::new("sc.exe")
        .args(["query", SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return false;
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    out.status.success() && !stdout.contains("1060")
}

pub fn query_local_service_state() -> String {
    let Ok(out) = Command::new("sc.exe")
        .args(["query", SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return "Unknown".to_string();
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || stdout.contains("1060") {
        return "Not Installed".to_string();
    }
    if stdout.contains("RUNNING") {
        "Running".to_string()
    } else if stdout.contains("START_PENDING") {
        "Starting".to_string()
    } else if stdout.contains("STOP_PENDING") {
        "Stopping".to_string()
    } else {
        "Stopped".to_string()
    }
}

pub fn detect_install_exe_from_scm() -> Option<PathBuf> {
    let out = Command::new("sc.exe")
        .args(["qc", SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        if line.contains("BINARY_PATH_NAME") {
            let val = line.split_once(':')?.1.trim();
            let exe_part = if let Some(rest) = val.strip_prefix('"') {
                rest.split('"').next().unwrap_or("")
            } else {
                val.split_whitespace().next().unwrap_or("")
            };
            if !exe_part.is_empty() {
                return Some(PathBuf::from(exe_part));
            }
        }
    }
    None
}

pub fn query_local_sddl_locked() -> bool {
    let Ok(out) = Command::new("sc.exe")
        .args(["sdshow", SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let upper = String::from_utf8_lossy(&out.stdout).to_uppercase();
    for ace in upper.split('(') {
        if let Some(body) = ace.split(')').next() {
            let parts: Vec<&str> = body.split(';').collect();
            if parts.len() >= 6 && parts[0] == "A" && parts[5].trim() == "BA" {
                let rights = parts[2];
                return !(rights.contains("WP")
                    || rights.contains("DC")
                    || rights.contains("SD")
                    || rights.contains("GA"));
            }
        }
    }
    false
}

pub fn query_local_watchdog_active() -> bool {
    Command::new("schtasks.exe")
        .args(["/Query", "/TN", WATCHDOG_TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn build_offline_status() -> AgentControlStatus {
    let exe_opt = detect_install_exe_from_scm();
    let toml_path = resolve_agent_toml_path(exe_opt.as_deref());
    let server_url = crate::config::load_agent_toml(&toml_path)
        .map(|s| s.server_url)
        .unwrap_or_default();

    let version = exe_opt
        .as_deref()
        .and_then(|exe| {
            Command::new(exe)
                .arg("--version")
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .ok()
        })
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown".to_string());

    AgentControlStatus {
        version,
        service_state: query_local_service_state(),
        sddl_locked: query_local_sddl_locked(),
        watchdog_active: query_local_watchdog_active(),
        maintenance_mode: Path::new(MAINTENANCE_LOCK_PATH).exists(),
        machine_uuid: "(Service Stopped)".to_string(),
        server_url,
        install_path: exe_opt
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "(Not registered in SCM)".to_string()),
    }
}

/// Detects RustDesk installation, service status, and RustDesk ID.
pub fn detect_rustdesk_status() -> RustDeskStatus {
    let exe_path = Path::new(RUSTDESK_EXE_PATH);
    let svc_state = query_rustdesk_service_state();
    let installed = exe_path.exists() || svc_state.is_some();

    if !installed {
        return RustDeskStatus {
            installed: false,
            service_state: "Not Installed".to_string(),
            id: None,
        };
    }

    let id = read_rustdesk_id_from_configs()
        .or_else(|| if exe_path.exists() { fetch_rustdesk_id_via_cli(exe_path) } else { None });

    RustDeskStatus {
        installed: true,
        service_state: svc_state.unwrap_or_else(|| "Installed (No Service)".to_string()),
        id,
    }
}

fn query_rustdesk_service_state() -> Option<String> {
    let out = Command::new("sc.exe")
        .args(["query", RUSTDESK_SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || stdout.contains("1060") {
        return None;
    }
    if stdout.contains("RUNNING") {
        Some("Running".to_string())
    } else {
        Some("Stopped".to_string())
    }
}

fn read_rustdesk_id_from_configs() -> Option<String> {
    let mut candidates = vec![PathBuf::from(RUSTDESK_LOCAL_SERVICE_TOML)];
    if let Ok(appdata) = std::env::var("APPDATA") {
        candidates.push(
            PathBuf::from(appdata)
                .join("RustDesk")
                .join("config")
                .join("RustDesk.toml"),
        );
    }
    for path in candidates {
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(table) = content.parse::<toml::Table>() {
                if let Some(id) = table.get("id").and_then(|v| v.as_str()) {
                    let trimmed = id.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
    }
    None
}

fn fetch_rustdesk_id_via_cli(exe_path: &Path) -> Option<String> {
    let mut child = Command::new(exe_path)
        .arg("--get-id")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            let output = child.wait_with_output().ok()?;
            let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()) {
                Some(id)
            } else {
                None
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// Registers (or updates) `ITMSAgentService` in Windows SCM and starts it.
pub fn register_and_start_service(daemon_exe: &Path) -> Result<(), String> {
    let bin_path_arg = format!("\"{}\" --service", daemon_exe.display());

    if is_service_installed() {
        let out = Command::new("sc.exe")
            .args([
                "config",
                SERVICE_NAME,
                "binPath=",
                &bin_path_arg,
                "start=",
                "auto",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to run sc config: {}", e))?;
        if !out.status.success() {
            return Err(format!(
                "sc config failed: {}",
                String::from_utf8_lossy(&out.stdout).trim()
            ));
        }
    } else {
        let out = Command::new("sc.exe")
            .args([
                "create",
                SERVICE_NAME,
                "binPath=",
                &bin_path_arg,
                "start=",
                "auto",
                "DisplayName=",
                SERVICE_DISPLAY_NAME,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to run sc create: {}", e))?;
        if !out.status.success() {
            return Err(format!(
                "sc create failed: {}",
                String::from_utf8_lossy(&out.stdout).trim()
            ));
        }
    }

    let _ = fs::remove_file(MAINTENANCE_LOCK_PATH);

    let start_out = Command::new("sc.exe")
        .args(["start", SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run sc start: {}", e))?;

    let stdout = String::from_utf8_lossy(&start_out.stdout);
    if !start_out.status.success() && !stdout.contains("1056") {
        return Err(format!("sc start failed: {}", stdout.trim()));
    }

    Ok(())
}

pub fn start_service_local() -> Result<(), String> {
    let _ = fs::remove_file(MAINTENANCE_LOCK_PATH);
    let out = Command::new("sc.exe")
        .args(["start", SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Error sc start: {}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if out.status.success() || stdout.contains("1056") {
        Ok(())
    } else {
        Err(format!("Failed to start service: {}", stdout.trim()))
    }
}

pub fn uninstall_service_local() -> Result<(), String> {
    let _ = Command::new("schtasks.exe")
        .args(["/Delete", "/TN", WATCHDOG_TASK_NAME, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = Command::new("sc.exe")
        .args(["sdset", SERVICE_NAME, SDDL_UNLOCKED])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = Command::new("sc.exe")
        .args(["stop", SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    std::thread::sleep(Duration::from_millis(800));

    let out = Command::new("sc.exe")
        .args(["delete", SERVICE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Error sc delete: {}", e))?;
    let _ = fs::remove_file(MAINTENANCE_LOCK_PATH);

    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "sc delete failed: {}",
            String::from_utf8_lossy(&out.stdout).trim()
        ))
    }
}

pub fn wait_until_service_stopped(timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let state = query_local_service_state();
        if state == "Stopped" || state == "Not Installed" {
            return true;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    false
}

/// Replaces the daemon binary with a `.bak` backup of the previous executable.
pub fn replace_daemon_binary(source_exe: &Path, target_exe: &Path) -> Result<(), String> {
    if !source_exe.exists() {
        return Err(format!(
            "Source file not found: {}",
            source_exe.display()
        ));
    }
    if let Some(parent) = target_exe.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {}", parent.display(), e))?;
    }

    if target_exe.exists() {
        let mut bak_os = target_exe.as_os_str().to_os_string();
        bak_os.push(".bak");
        let bak_path = PathBuf::from(bak_os);
        let _ = fs::remove_file(&bak_path);
        fs::rename(target_exe, &bak_path).map_err(|e| {
            format!(
                "Failed to back up existing binary to {} (ensure service is stopped): {}",
                bak_path.display(),
                e
            )
        })?;
    }

    fs::copy(source_exe, target_exe).map_err(|e| {
        format!(
            "Failed to copy new binary to {}: {}",
            target_exe.display(),
            e
        )
    })?;

    Ok(())
}

pub fn open_itms_folder() {
    let _ = fs::create_dir_all(ITMS_DATA_DIR);
    let _ = Command::new("explorer.exe").arg(ITMS_DATA_DIR).spawn();
}
