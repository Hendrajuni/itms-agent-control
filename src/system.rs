use crate::config::{resolve_agent_toml_path, DEFAULT_TRAY_EXE_PATH, ITMS_DATA_DIR};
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

pub const TRAY_EXE_NAME: &str = "itms-agent-tray.exe";
pub const TRAY_SINGLE_INSTANCE_MUTEX: &str = r"Local\ITMSAgentTraySingleInstance";
pub const TRAY_AUTOSTART_REG_VALUE: &str = "NafistackAgentTray";
pub const TRAY_LEGACY_REG_VALUE: &str = "ITMSAgentTray";

const RUSTDESK_EXE_PATH: &str = r"C:\Program Files\RustDesk\rustdesk.exe";
const RUSTDESK_EXE_PATH_X86: &str = r"C:\Program Files (x86)\RustDesk\rustdesk.exe";
const RUSTDESK_SERVICE_NAME: &str = "RustDesk";
const RUSTDESK_LOCAL_SERVICE_TOML: &str =
    r"C:\Windows\ServiceProfiles\LocalService\AppData\Roaming\RustDesk\config\RustDesk.toml";

/// Real host Windows OS & architecture information (accurate even when running as 32-bit WOW64).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsArchInfo {
    pub product_name: String,
    pub display_version: String,
    pub build_number: String,
    pub is_64bit: bool,
}

impl OsArchInfo {
    /// Returns the canonical architecture string expected by ITMS Pro APIs (`"x86_64"` or `"x86"`).
    pub fn os_arch_api(&self) -> &'static str {
        if self.is_64bit {
            "x86_64"
        } else {
            "x86"
        }
    }

    /// Formats OS name, version, and host architecture, e.g.:
    /// `Windows 10 Pro 22H2 (64-bit / x86_64)` or `Windows 10 Pro 22H2 (32-bit / x86)`.
    pub fn formatted(&self) -> String {
        let mut s = self.product_name.clone();
        if !self.display_version.is_empty() {
            s.push(' ');
            s.push_str(&self.display_version);
        }
        let arch_label = if self.is_64bit {
            "(64-bit / x86_64)"
        } else {
            "(32-bit / x86)"
        };
        format!("{} {}", s, arch_label)
    }
}

/// Normalizes Windows 10 -> Windows 11 when CurrentBuildNumber >= 22000.
pub fn normalize_windows_product_name(product_name: &str, build_number: &str) -> String {
    let trimmed = product_name.trim();
    if let Ok(build) = build_number.trim().parse::<u32>() {
        if build >= 22000 && trimmed.contains("Windows 10") {
            return trimmed.replace("Windows 10", "Windows 11");
        }
    }
    if trimmed.is_empty() {
        "Windows".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Detects whether the real host Windows OS is 64-bit even when running as a 32-bit (`i686`) binary.
#[cfg(windows)]
pub fn detect_host_is_64bit() -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, IsWow64Process};

    if cfg!(target_arch = "x86_64") {
        return true;
    }

    let mut is_wow64: i32 = 0;
    let ok = unsafe { IsWow64Process(GetCurrentProcess(), &mut is_wow64) };
    if ok != 0 {
        return is_wow64 != 0;
    }

    // Fallback to environment variable `PROCESSOR_ARCHITEW6432`
    std::env::var("PROCESSOR_ARCHITEW6432")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn detect_host_is_64bit() -> bool {
    cfg!(target_arch = "x86_64")
}

/// Detects real host Windows OS version and architecture using `IsWow64Process`
/// and `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` (with `KEY_WOW64_64KEY` on 64-bit OS).
#[cfg(windows)]
pub fn detect_real_os_info() -> OsArchInfo {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        KEY_WOW64_64KEY, REG_SZ,
    };

    let is_64bit = detect_host_is_64bit();
    let mut product_name = String::new();
    let mut display_version = String::new();
    let mut build_number = String::new();

    unsafe {
        let subkey: Vec<u16> = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut hkey: HKEY = std::ptr::null_mut();
        let sam = if is_64bit {
            KEY_READ | KEY_WOW64_64KEY
        } else {
            KEY_READ
        };
        let status = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            0,
            sam,
            &mut hkey,
        );
        if status == 0 {
            let read_reg_sz = |name: &str| -> String {
                let wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
                let mut reg_type: u32 = 0;
                let mut buf = vec![0u16; 256];
                let mut byte_len = (buf.len() * 2) as u32;
                let res = RegQueryValueExW(
                    hkey,
                    wname.as_ptr(),
                    std::ptr::null_mut(),
                    &mut reg_type,
                    buf.as_mut_ptr() as *mut u8,
                    &mut byte_len,
                );
                if res == 0 && reg_type == REG_SZ {
                    let u16_len = (byte_len as usize) / 2;
                    let slice = &buf[..u16_len.min(buf.len())];
                    let trimmed = slice
                        .iter()
                        .take_while(|&&c| c != 0)
                        .copied()
                        .collect::<Vec<u16>>();
                    String::from_utf16_lossy(&trimmed).trim().to_string()
                } else {
                    String::new()
                }
            };

            product_name = read_reg_sz("ProductName");
            display_version = read_reg_sz("DisplayVersion");
            if display_version.is_empty() {
                display_version = read_reg_sz("ReleaseId");
            }
            build_number = read_reg_sz("CurrentBuildNumber");
            let _ = RegCloseKey(hkey);
        }
    }

    let product_name = normalize_windows_product_name(&product_name, &build_number);

    OsArchInfo {
        product_name,
        display_version,
        build_number,
        is_64bit,
    }
}

#[cfg(not(windows))]
pub fn detect_real_os_info() -> OsArchInfo {
    OsArchInfo {
        product_name: std::env::consts::OS.to_string(),
        display_version: String::new(),
        build_number: String::new(),
        is_64bit: cfg!(target_arch = "x86_64"),
    }
}

/// Opens a URL in the default browser via Win32 `ShellExecuteW`.
#[cfg(windows)]
pub fn open_url_in_browser(url: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let op: Vec<u16> = OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target: Vec<u16> = OsStr::new(url)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_url_in_browser(_url: &str) {}

#[derive(Debug, Clone, Default)]
pub struct RustDeskStatus {
    pub installed: bool,
    pub service_state: String,
    pub id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayStatus {
    pub installed: bool,
    pub running: bool,
}

/// Matches `itms-agent-tray.exe` as well as versioned filenames like `itms-agent-tray-v1.0.0-windows-x86.exe`.
pub fn is_tray_process_name(exe_name: &str) -> bool {
    let lower = exe_name.trim().to_ascii_lowercase();
    lower.starts_with("itms-agent-tray") && lower.ends_with(".exe")
}

/// Checks if the `Local\ITMSAgentTraySingleInstance` Named Mutex exists in the current desktop session.
#[cfg(windows)]
fn is_tray_mutex_active() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenMutexW;
    const SYNCHRONIZE: u32 = 0x0010_0000;

    let wide: Vec<u16> = TRAY_SINGLE_INSTANCE_MUTEX
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let handle = OpenMutexW(SYNCHRONIZE, 0, wide.as_ptr());
        if !handle.is_null() {
            let _ = CloseHandle(handle);
            true
        } else {
            false
        }
    }
}

#[cfg(not(windows))]
fn is_tray_mutex_active() -> bool {
    false
}

/// Checks whether any Nafistack Agent Tray process is currently running (via Named Mutex or Toolhelp32).
#[cfg(windows)]
pub fn is_tray_running() -> bool {
    if is_tray_mutex_active() {
        return true;
    }

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        let mut found = false;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if is_tray_process_name(&name) {
                    found = true;
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

#[cfg(not(windows))]
pub fn is_tray_running() -> bool {
    false
}

/// Detects whether `C:\ProgramData\ITMS\itms-agent-tray.exe` is installed and running.
pub fn detect_tray_status() -> TrayStatus {
    let installed = Path::new(DEFAULT_TRAY_EXE_PATH).exists();
    let running = is_tray_running();
    TrayStatus { installed, running }
}

/// Registers `NafistackAgentTray` machine-wide in `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run`
/// using `KEY_WOW64_64KEY` on 64-bit Windows so it is visible to the native 64-bit Windows shell.
#[cfg(windows)]
pub fn register_tray_autostart_hklm(tray_exe: &Path, is_64bit_os: bool) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY,
        KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let subkey: Vec<u16> = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let val_name: Vec<u16> = TRAY_AUTOSTART_REG_VALUE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_str = format!("\"{}\" --minimized", tray_exe.display());
    let wide_val: Vec<u16> = OsStr::new(&value_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let sam = if is_64bit_os {
        KEY_WRITE | KEY_WOW64_64KEY
    } else {
        KEY_WRITE
    };

    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            sam,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        );
        if status != 0 {
            return Err(format!(
                "Failed to open HKLM Run registry key (Win32 error {})",
                status
            ));
        }

        let set_res = RegSetValueExW(
            hkey,
            val_name.as_ptr(),
            0,
            REG_SZ,
            wide_val.as_ptr() as *const u8,
            (wide_val.len() * 2) as u32,
        );
        let _ = RegCloseKey(hkey);

        if set_res != 0 {
            return Err(format!(
                "Failed to write {} autostart value (Win32 error {})",
                TRAY_AUTOSTART_REG_VALUE, set_res
            ));
        }
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn register_tray_autostart_hklm(_tray_exe: &Path, _is_64bit_os: bool) -> Result<(), String> {
    Ok(())
}

/// Finds the PID of the interactive desktop shell (`explorer.exe`).
#[cfg(windows)]
fn find_shell_explorer_pid() -> Option<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

    unsafe {
        let hwnd = GetShellWindow();
        if !hwnd.is_null() {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 {
                return Some(pid);
            }
        }

        // Fallback: enumerate processes to find explorer.exe
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found_pid = None;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("explorer.exe") {
                    found_pid = Some(entry.th32ProcessID);
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        found_pid
    }
}

/// Launches `itms-agent-tray.exe --minimized` **non-elevated** using the desktop user's
/// `explorer.exe` primary token (`CreateProcessWithTokenW`), so the system tray icon appears
/// immediately in the logged-in user's session without UAC elevation or reboot.
#[cfg(windows)]
pub fn launch_tray_non_elevated(tray_exe: &Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
    use windows_sys::Win32::Security::{
        DuplicateTokenEx, SecurityImpersonation, TokenPrimary, TOKEN_ADJUST_DEFAULT,
        TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        CreateProcessWithTokenW, OpenProcess, OpenProcessToken, PROCESS_INFORMATION,
        PROCESS_QUERY_INFORMATION, STARTUPINFOW,
    };

    let explorer_pid = find_shell_explorer_pid()
        .ok_or_else(|| "Desktop shell (explorer.exe) not found for non-elevated launch.".to_string())?;

    let exe_wide: Vec<u16> = OsStr::new(tray_exe)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let cmd_str = format!("\"{}\" --minimized", tray_exe.display());
    let mut cmd_wide: Vec<u16> = OsStr::new(&cmd_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let work_dir: Vec<u16> = tray_exe
        .parent()
        .map(|p| OsStr::new(p).encode_wide().chain(std::iter::once(0)).collect())
        .unwrap_or_else(|| {
            OsStr::new(ITMS_DATA_DIR)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        });

    unsafe {
        let h_proc = OpenProcess(PROCESS_QUERY_INFORMATION, 0, explorer_pid);
        if h_proc.is_null() {
            return Err(format!(
                "OpenProcess(explorer.exe) failed (Win32 error {})",
                GetLastError()
            ));
        }

        let mut h_token: HANDLE = std::ptr::null_mut();
        let tok_ok = OpenProcessToken(h_proc, TOKEN_DUPLICATE, &mut h_token);
        let _ = CloseHandle(h_proc);
        if tok_ok == 0 || h_token.is_null() {
            return Err(format!(
                "OpenProcessToken(explorer.exe) failed (Win32 error {})",
                GetLastError()
            ));
        }

        let mut h_primary: HANDLE = std::ptr::null_mut();
        let dup_access = TOKEN_ASSIGN_PRIMARY
            | TOKEN_DUPLICATE
            | TOKEN_QUERY
            | TOKEN_ADJUST_DEFAULT
            | TOKEN_ADJUST_SESSIONID;
        let dup_ok = DuplicateTokenEx(
            h_token,
            dup_access,
            std::ptr::null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut h_primary,
        );
        let _ = CloseHandle(h_token);
        if dup_ok == 0 || h_primary.is_null() {
            return Err(format!(
                "DuplicateTokenEx failed (Win32 error {})",
                GetLastError()
            ));
        }

        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();

        let created = CreateProcessWithTokenW(
            h_primary,
            0,
            exe_wide.as_ptr(),
            cmd_wide.as_mut_ptr(),
            0,
            std::ptr::null(),
            work_dir.as_ptr(),
            &si,
            &mut pi,
        );
        let err = GetLastError();
        let _ = CloseHandle(h_primary);

        if created == 0 {
            return Err(format!(
                "CreateProcessWithTokenW failed (Win32 error {})",
                err
            ));
        }

        if !pi.hThread.is_null() {
            let _ = CloseHandle(pi.hThread);
        }
        if !pi.hProcess.is_null() {
            let _ = CloseHandle(pi.hProcess);
        }
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn launch_tray_non_elevated(_tray_exe: &Path) -> Result<(), String> {
    Ok(())
}

/// Stops any running `itms-agent-tray.exe` process cleanly via `taskkill`.
pub fn stop_tray_process() {
    let _ = Command::new("taskkill.exe")
        .args(["/F", "/IM", TRAY_EXE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

/// Completely removes Nafistack Agent Tray during Authorized Uninstall:
/// 1. Kills `itms-agent-tray.exe`
/// 2. Deletes `NafistackAgentTray` and `ITMSAgentTray` from HKLM (64-bit & WOW6432Node) and HKCU Run keys
/// 3. Deletes `C:\ProgramData\ITMS\itms-agent-tray.exe`
pub fn cleanup_tray_helper() {
    stop_tray_process();
    remove_tray_autostart_entries();

    let tray_path = Path::new(DEFAULT_TRAY_EXE_PATH);
    if tray_path.exists() {
        for _ in 0..5 {
            if fs::remove_file(tray_path).is_ok() || !tray_path.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

#[cfg(windows)]
fn remove_tray_autostart_entries() {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_SET_VALUE, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };

    let subkey: Vec<u16> = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let val_names: Vec<Vec<u16>> = [TRAY_AUTOSTART_REG_VALUE, TRAY_LEGACY_REG_VALUE]
        .iter()
        .map(|s| s.encode_utf16().chain(std::iter::once(0)).collect())
        .collect();

    let targets: [(HKEY, u32); 3] = [
        (HKEY_LOCAL_MACHINE, KEY_SET_VALUE | KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_SET_VALUE | KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, KEY_SET_VALUE),
    ];

    unsafe {
        for (root, sam) in targets {
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(root, subkey.as_ptr(), 0, sam, &mut hkey) == 0 {
                for name in &val_names {
                    let _ = RegDeleteValueW(hkey, name.as_ptr());
                }
                let _ = RegCloseKey(hkey);
            }
        }
    }
}

#[cfg(not(windows))]
fn remove_tray_autostart_entries() {}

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
        agent_arch: String::new(),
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
    let exe_path = if Path::new(RUSTDESK_EXE_PATH).exists() {
        Path::new(RUSTDESK_EXE_PATH)
    } else {
        Path::new(RUSTDESK_EXE_PATH_X86)
    };
    let svc_state = query_rustdesk_service_state();
    let installed = exe_path.exists() || svc_state.is_some();

    if !installed {
        return RustDeskStatus {
            installed: false,
            service_state: "Not Installed".to_string(),
            id: None,
        };
    }

    let id = read_rustdesk_id_from_configs().or_else(|| {
        if exe_path.exists() {
            fetch_rustdesk_id_via_cli(exe_path)
        } else {
            None
        }
    });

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

    // Always clean up Agent Tray helper as part of Authorized Uninstall
    cleanup_tray_helper();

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

/// Replaces a target executable with a `.bak` backup of the previous file.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_real_os_info_and_arch_api() {
        let info = detect_real_os_info();
        assert!(!info.product_name.trim().is_empty());
        let api_arch = info.os_arch_api();
        assert!(api_arch == "x86_64" || api_arch == "x86");
        let formatted = info.formatted();
        assert!(
            formatted.contains("(64-bit / x86_64)") || formatted.contains("(32-bit / x86)"),
            "Unexpected formatted OS string: {}",
            formatted
        );
    }

    #[test]
    fn test_normalize_windows_product_name_win11_vs_win10() {
        assert_eq!(
            normalize_windows_product_name("Windows 10 Pro", "22631"),
            "Windows 11 Pro"
        );
        assert_eq!(
            normalize_windows_product_name("Windows 10 Enterprise", "19045"),
            "Windows 10 Enterprise"
        );
        assert_eq!(normalize_windows_product_name("", ""), "Windows");
    }

    #[test]
    fn test_os_arch_info_formatting() {
        let win10_x86 = OsArchInfo {
            product_name: "Windows 10 Pro".to_string(),
            display_version: "22H2".to_string(),
            build_number: "19045".to_string(),
            is_64bit: false,
        };
        assert_eq!(win10_x86.os_arch_api(), "x86");
        assert_eq!(win10_x86.formatted(), "Windows 10 Pro 22H2 (32-bit / x86)");

        let win11_x64 = OsArchInfo {
            product_name: "Windows 11 Pro".to_string(),
            display_version: "23H2".to_string(),
            build_number: "22631".to_string(),
            is_64bit: true,
        };
        assert_eq!(win11_x64.os_arch_api(), "x86_64");
        assert_eq!(
            win11_x64.formatted(),
            "Windows 11 Pro 23H2 (64-bit / x86_64)"
        );
    }

    #[test]
    fn test_is_tray_process_name_matching() {
        assert!(is_tray_process_name("itms-agent-tray.exe"));
        assert!(is_tray_process_name("ITMS-AGENT-TRAY.EXE"));
        assert!(is_tray_process_name("itms-agent-tray-v1.0.0-windows-x86.exe"));
        assert!(!is_tray_process_name("itms-agent-control.exe"));
        assert!(!is_tray_process_name("itms-agents-daemon.exe"));
        assert!(!is_tray_process_name("explorer.exe"));
    }
}
