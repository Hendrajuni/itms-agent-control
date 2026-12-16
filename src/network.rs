use crate::config::{
    build_latest_release_url, build_rustdesk_installer_url, build_tray_latest_release_url,
    normalize_arch_param, resolve_download_url, DEFAULT_TRAY_EXE_PATH, ITMS_DATA_DIR,
};
use crate::crypto::verify_file_sha256;
use crate::system::{
    launch_tray_non_elevated, register_tray_autostart_hklm, replace_daemon_binary,
    stop_tray_process, CREATE_NO_WINDOW,
};
use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::{copy, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
pub struct LatestReleaseResponse {
    #[serde(default)]
    pub has_release: bool,
    pub version: Option<String>,
    pub sha256: Option<String>,
    pub download_url: Option<String>,
}

/// Validates that a downloaded Windows executable is not an HTML login redirect
/// and starts with the standard PE magic bytes (`MZ`).
pub fn validate_windows_pe_binary(
    path: &Path,
    content_type: Option<&str>,
    label: &str,
) -> Result<(), String> {
    if let Some(ct) = content_type {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("text/html") || lower.contains("application/xhtml") {
            return Err(format!(
                "{} download rejected: server returned HTML ({}) instead of a Windows executable (check backend auth/endpoint).",
                label,
                ct.trim()
            ));
        }
    }

    let mut f =
        File::open(path).map_err(|e| format!("Failed to open downloaded {}: {}", label, e))?;
    let mut magic = [0u8; 2];
    let n = f
        .read(&mut magic)
        .map_err(|e| format!("Failed to read downloaded {} header: {}", label, e))?;
    if n < 2 || &magic != b"MZ" {
        return Err(format!(
            "{} download rejected: file is not a valid Windows executable (missing MZ header).",
            label
        ));
    }

    Ok(())
}

fn build_http_client(timeout_secs: u64) -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("itms-agent-control/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {}", e))
}

fn build_agent_headers(agent_key: &str, os_arch: Option<&str>) -> Result<HeaderMap, String> {
    let key = agent_key.trim();
    if key.is_empty() {
        return Err("Agent Key cannot be empty.".to_string());
    }
    let val = HeaderValue::from_str(key)
        .map_err(|e| format!("Invalid Agent Key format for HTTP header: {}", e))?;
    let mut headers = HeaderMap::new();
    headers.insert("X-ITMS-Agent-Key", val.clone());
    headers.insert("X-ITMS-Agent-Token", val.clone());
    headers.insert("X-Agent-Key", val);
    if let Some(arch) = os_arch {
        let norm = normalize_arch_param(arch);
        if let Ok(arch_val) = HeaderValue::from_str(norm) {
            headers.insert("X-Agent-Arch", arch_val);
        }
    }
    Ok(headers)
}

/// Tests connectivity to `<base_url>/network/api/agent/latest-release/?arch=<os_arch>`
/// with `X-ITMS-Agent-Key` and `X-Agent-Arch` headers.
pub fn test_connection(
    raw_url: &str,
    agent_key: &str,
    os_arch: &str,
) -> Result<LatestReleaseResponse, String> {
    let headers = build_agent_headers(agent_key, Some(os_arch))?;
    let endpoint = build_latest_release_url(raw_url, os_arch)?;
    let client = build_http_client(20)?;

    let resp = client
        .get(&endpoint)
        .headers(headers)
        .send()
        .map_err(|e| format!("Connection to server failed ({}): {}", endpoint, e))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().unwrap_or_default();
        let snippet: String = body.chars().take(180).collect();
        return Err(format!(
            "Server rejected request (HTTP {}): {}",
            status.as_u16(),
            snippet.trim()
        ));
    }

    resp.json::<LatestReleaseResponse>()
        .map_err(|e| format!("Invalid latest-release JSON response: {}", e))
}

/// Downloads the latest `itms-agents-daemon.exe` matching `os_arch` from the server to a staging path,
/// verifies its mandatory SHA-256 checksum (manifest `sha256` and `X-ITMS-SHA256` header if present),
/// and returns `(version, staging_path)`.
pub fn download_latest_agent_to_staging(
    raw_url: &str,
    agent_key: &str,
    os_arch: &str,
    staging_dir: &Path,
) -> Result<(String, PathBuf), String> {
    let release = test_connection(raw_url, agent_key, os_arch)?;
    if !release.has_release {
        return Err(format!(
            "Server reported no agent release available yet for arch '{}'.",
            normalize_arch_param(os_arch)
        ));
    }
    let version = release
        .version
        .clone()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let download_url_raw = release
        .download_url
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| "Server response did not include download_url.".to_string())?;
    let expected_sha = release
        .sha256
        .filter(|h| !h.trim().is_empty())
        .ok_or_else(|| {
            "Server response did not include SHA-256 hash (verification required).".to_string()
        })?;

    let resolved_url = resolve_download_url(raw_url, &download_url_raw);
    fs::create_dir_all(staging_dir)
        .map_err(|e| format!("Failed to create staging directory: {}", e))?;

    let staging_path = staging_dir.join("itms-agents-daemon.exe.download");
    let _ = fs::remove_file(&staging_path);

    let headers = build_agent_headers(agent_key, Some(os_arch))?;
    let client = build_http_client(180)?;
    let mut resp = client
        .get(&resolved_url)
        .headers(headers)
        .send()
        .map_err(|e| format!("Failed to download agent from {}: {}", resolved_url, e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Agent download failed (HTTP {}) from {}",
            resp.status().as_u16(),
            resolved_url
        ));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let header_sha = resp
        .headers()
        .get("X-ITMS-SHA256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    {
        let mut out_file = File::create(&staging_path)
            .map_err(|e| format!("Failed to create staging file: {}", e))?;
        copy(&mut resp, &mut out_file)
            .map_err(|e| format!("Failed to save downloaded agent: {}", e))?;
    }

    if let Err(e) = validate_windows_pe_binary(&staging_path, content_type.as_deref(), "Agent Daemon") {
        let _ = fs::remove_file(&staging_path);
        return Err(e);
    }

    if let Err(e) = verify_file_sha256(&staging_path, &expected_sha) {
        let _ = fs::remove_file(&staging_path);
        return Err(e);
    }
    if let Some(h_sha) = header_sha {
        if let Err(e) = verify_file_sha256(&staging_path, &h_sha) {
            let _ = fs::remove_file(&staging_path);
            return Err(format!("X-ITMS-SHA256 header mismatch: {}", e));
        }
    }

    Ok((version, staging_path))
}

/// Downloads the RustDesk installer from
/// `<base_url>/network/api/remote-support/rustdesk-installer/?arch=<os_arch>`
/// with `X-ITMS-Agent-Key` & `X-Agent-Arch`, verifies `X-ITMS-SHA256` if provided,
/// and executes `--silent-install`.
pub fn download_and_install_rustdesk(
    raw_url: &str,
    agent_key: &str,
    os_arch: &str,
) -> Result<String, String> {
    let headers = build_agent_headers(agent_key, Some(os_arch))?;
    let endpoint = build_rustdesk_installer_url(raw_url, os_arch)?;
    let client = build_http_client(300)?;

    let mut resp = client
        .get(&endpoint)
        .headers(headers)
        .send()
        .map_err(|e| format!("Failed to download RustDesk installer: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Server failed to serve RustDesk installer (HTTP {}).",
            resp.status().as_u16()
        ));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let expected_sha = resp
        .headers()
        .get("X-ITMS-SHA256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    fs::create_dir_all(ITMS_DATA_DIR)
        .map_err(|e| format!("Failed to create directory {}: {}", ITMS_DATA_DIR, e))?;
    let installer_path = Path::new(ITMS_DATA_DIR).join("rustdesk-installer.exe");
    let _ = fs::remove_file(&installer_path);

    {
        let mut out_file = File::create(&installer_path)
            .map_err(|e| format!("Failed to create RustDesk installer file: {}", e))?;
        copy(&mut resp, &mut out_file)
            .map_err(|e| format!("Failed to save RustDesk installer: {}", e))?;
    }

    if let Err(e) =
        validate_windows_pe_binary(&installer_path, content_type.as_deref(), "RustDesk installer")
    {
        let _ = fs::remove_file(&installer_path);
        return Err(e);
    }

    if let Some(sha) = expected_sha {
        if let Err(e) = verify_file_sha256(&installer_path, &sha) {
            let _ = fs::remove_file(&installer_path);
            return Err(format!("RustDesk installer rejected: {}", e));
        }
    }

    let status = Command::new(&installer_path)
        .arg("--silent-install")
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Failed to launch RustDesk installer: {}", e))?;

    let _ = fs::remove_file(&installer_path);

    if !status.success() {
        return Err(format!(
            "RustDesk installer exited with error code: {:?}",
            status.code()
        ));
    }

    Ok(format!(
        "RustDesk Client ({}) installed silently.",
        normalize_arch_param(os_arch)
    ))
}

/// Downloads `itms-agent-tray.exe` from `<base_url>/network/api/agent/tray-latest-release/`,
/// verifies SHA-256 + `X-ITMS-SHA256`, saves to `C:\ProgramData\ITMS\itms-agent-tray.exe`,
/// registers machine-wide HKLM Run autostart, and launches it **non-elevated** via `explorer.exe` token.
pub fn download_and_install_tray(
    raw_url: &str,
    agent_key: &str,
    is_64bit_os: bool,
) -> Result<String, String> {
    let headers = build_agent_headers(agent_key, None)?;
    let manifest_url = build_tray_latest_release_url(raw_url)?;
    let client = build_http_client(30)?;

    let resp = client
        .get(&manifest_url)
        .headers(headers.clone())
        .send()
        .map_err(|e| format!("Failed to query Agent Tray release ({}): {}", manifest_url, e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Server rejected tray-latest-release request (HTTP {}).",
            resp.status().as_u16()
        ));
    }

    let release = resp
        .json::<LatestReleaseResponse>()
        .map_err(|e| format!("Invalid tray-latest-release JSON response: {}", e))?;

    if !release.has_release {
        return Err("Server reported no Nafistack Agent Tray release available yet.".to_string());
    }

    let version = release
        .version
        .clone()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let download_url_raw = release
        .download_url
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| "Tray release manifest did not include download_url.".to_string())?;
    let expected_sha = release
        .sha256
        .filter(|h| !h.trim().is_empty())
        .ok_or_else(|| {
            "Tray release manifest did not include SHA-256 hash (verification required)."
                .to_string()
        })?;

    let resolved_url = resolve_download_url(raw_url, &download_url_raw);
    fs::create_dir_all(ITMS_DATA_DIR)
        .map_err(|e| format!("Failed to create directory {}: {}", ITMS_DATA_DIR, e))?;

    let staging_path = Path::new(ITMS_DATA_DIR).join("itms-agent-tray.exe.download");
    let _ = fs::remove_file(&staging_path);

    let dl_client = build_http_client(180)?;
    let mut dl_resp = dl_client
        .get(&resolved_url)
        .headers(headers)
        .send()
        .map_err(|e| format!("Failed to download Agent Tray from {}: {}", resolved_url, e))?;

    if !dl_resp.status().is_success() {
        return Err(format!(
            "Agent Tray download failed (HTTP {}) from {}",
            dl_resp.status().as_u16(),
            resolved_url
        ));
    }

    let content_type = dl_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let header_sha = dl_resp
        .headers()
        .get("X-ITMS-SHA256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    {
        let mut out_file = File::create(&staging_path)
            .map_err(|e| format!("Failed to create Tray staging file: {}", e))?;
        copy(&mut dl_resp, &mut out_file)
            .map_err(|e| format!("Failed to save downloaded Agent Tray: {}", e))?;
    }

    if let Err(e) = validate_windows_pe_binary(&staging_path, content_type.as_deref(), "Agent Tray")
    {
        let _ = fs::remove_file(&staging_path);
        return Err(e);
    }

    if let Err(e) = verify_file_sha256(&staging_path, &expected_sha) {
        let _ = fs::remove_file(&staging_path);
        return Err(format!("Agent Tray SHA-256 failed: {}", e));
    }
    if let Some(h_sha) = header_sha {
        if let Err(e) = verify_file_sha256(&staging_path, &h_sha) {
            let _ = fs::remove_file(&staging_path);
            return Err(format!("Agent Tray X-ITMS-SHA256 header mismatch: {}", e));
        }
    }

    // Stop any existing tray instance before swapping the binary
    stop_tray_process();
    std::thread::sleep(Duration::from_millis(300));

    let target_tray = PathBuf::from(DEFAULT_TRAY_EXE_PATH);
    if let Err(e) = replace_daemon_binary(&staging_path, &target_tray) {
        let _ = fs::remove_file(&staging_path);
        return Err(format!("Failed to install Agent Tray binary: {}", e));
    }
    let _ = fs::remove_file(&staging_path);

    register_tray_autostart_hklm(&target_tray, is_64bit_os)?;

    match launch_tray_non_elevated(&target_tray) {
        Ok(()) => Ok(format!(
            "Nafistack Agent Tray v{} installed, autostart registered & launched (non-elevated).",
            version
        )),
        Err(e) => Ok(format!(
            "Nafistack Agent Tray v{} installed & autostart registered (launch note: {}).",
            version, e
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_validate_windows_pe_binary_accepts_mz_and_rejects_html() {
        let dir = std::env::temp_dir().join(format!("itms_pe_check_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);

        let pe_path = dir.join("valid.exe");
        {
            let mut f = File::create(&pe_path).unwrap();
            f.write_all(b"MZ\x90\x00\x03\x00").unwrap();
        }
        assert!(validate_windows_pe_binary(
            &pe_path,
            Some("application/octet-stream"),
            "RustDesk installer"
        )
        .is_ok());

        // Rejects HTML content-type even if file exists
        let err_html = validate_windows_pe_binary(
            &pe_path,
            Some("text/html; charset=utf-8"),
            "RustDesk installer",
        )
        .unwrap_err();
        assert!(err_html.contains("HTML"));

        // Rejects non-MZ payload
        let bad_path = dir.join("login.html");
        {
            let mut f = File::create(&bad_path).unwrap();
            f.write_all(b"<!DOCTYPE html><html>Login</html>").unwrap();
        }
        let err_mz = validate_windows_pe_binary(&bad_path, None, "RustDesk installer").unwrap_err();
        assert!(err_mz.contains("MZ"));

        let _ = fs::remove_dir_all(&dir);
    }
}
