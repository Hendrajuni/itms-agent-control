use crate::config::{
    build_latest_release_url, build_rustdesk_installer_url, resolve_download_url, ITMS_DATA_DIR,
};
use crate::crypto::verify_file_sha256;
use crate::system::CREATE_NO_WINDOW;
use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::copy;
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

fn build_http_client(timeout_secs: u64) -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("itms-agent-control/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {}", e))
}

fn build_agent_headers(agent_key: &str) -> Result<HeaderMap, String> {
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
    Ok(headers)
}

/// Tests connectivity to `<base_url>/network/api/agent/latest-release/` with ITMS agent key headers.
pub fn test_connection(raw_url: &str, agent_key: &str) -> Result<LatestReleaseResponse, String> {
    let headers = build_agent_headers(agent_key)?;
    let endpoint = build_latest_release_url(raw_url)?;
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

/// Downloads the latest `itms-agents-daemon.exe` from the server to a staging path,
/// verifies its mandatory SHA-256 checksum, and returns `(version, staging_path)`.
pub fn download_latest_agent_to_staging(
    raw_url: &str,
    agent_key: &str,
    staging_dir: &Path,
) -> Result<(String, PathBuf), String> {
    let release = test_connection(raw_url, agent_key)?;
    if !release.has_release {
        return Err("Server reported no agent release available yet.".to_string());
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

    let headers = build_agent_headers(agent_key)?;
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

    {
        let mut out_file = File::create(&staging_path)
            .map_err(|e| format!("Failed to create staging file: {}", e))?;
        copy(&mut resp, &mut out_file)
            .map_err(|e| format!("Failed to save downloaded agent: {}", e))?;
    }

    if let Err(e) = verify_file_sha256(&staging_path, &expected_sha) {
        let _ = fs::remove_file(&staging_path);
        return Err(e);
    }

    Ok((version, staging_path))
}

/// Downloads the RustDesk installer from `<base_url>/network/api/remote-support/rustdesk-installer/`
/// with `X-Agent-Key`, verifies `X-ITMS-SHA256` if provided, and executes `--silent-install`.
pub fn download_and_install_rustdesk(raw_url: &str, agent_key: &str) -> Result<String, String> {
    let headers = build_agent_headers(agent_key)?;
    let endpoint = build_rustdesk_installer_url(raw_url)?;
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

    Ok("RustDesk Client installed silently.".to_string())
}
