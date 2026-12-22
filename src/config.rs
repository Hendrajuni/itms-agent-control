use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const ITMS_DATA_DIR: &str = r"C:\ProgramData\ITMS";
pub const DEFAULT_AGENT_TOML_PATH: &str = r"C:\ProgramData\ITMS\agent.toml";
pub const DEFAULT_DAEMON_EXE_PATH: &str = r"C:\ProgramData\ITMS\itms-agents-daemon.exe";
pub const DEFAULT_TRAY_EXE_PATH: &str = r"C:\ProgramData\ITMS\itms-agent-tray.exe";
pub const TELEMETRY_PUSH_SUFFIX: &str = "/network/api/telemetry/push/";
pub const LATEST_RELEASE_SUFFIX: &str = "/network/api/agent/latest-release/";
pub const RUSTDESK_INSTALLER_SUFFIX: &str = "/network/api/remote-support/rustdesk-installer/";
pub const TRAY_LATEST_RELEASE_SUFFIX: &str = "/network/api/agent/tray-latest-release/";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupToken {
    pub url: String,
    pub agent_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTomlSettings {
    pub server_url: String,
    pub agent_key: String,
    pub flusher_interval_secs: u64,
    pub log_level: String,
}

impl Default for AgentTomlSettings {
    fn default() -> Self {
        Self {
            server_url: String::new(),
            agent_key: String::new(),
            flusher_interval_secs: 60,
            log_level: "info".to_string(),
        }
    }
}

pub fn default_blocked_portable_exes() -> Vec<String> {
    vec![
        "powershell.exe".to_string(),
        "powershell_ise.exe".to_string(),
        "pwsh.exe".to_string(),
        "opera.exe".to_string(),
        "brave.exe".to_string(),
        "tor.exe".to_string(),
    ]
}

pub const WU_MODE_DEFAULT: &str = "default";
pub const WU_MODE_MANAGED_MANUAL: &str = "managed_manual";
pub const WU_MODE_FULL_BLOCK: &str = "full_block";

/// Normalizes `windows_update_mode` to one of `"default"`, `"managed_manual"`, or `"full_block"`.
pub fn normalize_windows_update_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "managed_manual" => WU_MODE_MANAGED_MANUAL,
        "full_block" => WU_MODE_FULL_BLOCK,
        _ => WU_MODE_DEFAULT,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyTomlSettings {
    pub enforce_browser_policy: bool,
    pub block_incognito: bool,
    pub block_guest_mode: bool,
    pub block_delete_history: bool,
    pub block_dns_over_https: bool,
    pub block_browser_extensions: bool,
    pub browser_history_interval_secs: u64,
    pub windows_update_mode: String,
    pub block_driver_updates: bool,
    pub enforce_user_lockdown: bool,
    pub blocked_portable_exes: Vec<String>,
}

impl Default for PolicyTomlSettings {
    fn default() -> Self {
        Self {
            enforce_browser_policy: true,
            block_incognito: true,
            block_guest_mode: true,
            block_delete_history: true,
            block_dns_over_https: true,
            block_browser_extensions: true,
            browser_history_interval_secs: 120,
            windows_update_mode: WU_MODE_DEFAULT.to_string(),
            block_driver_updates: false,
            enforce_user_lockdown: false,
            blocked_portable_exes: default_blocked_portable_exes(),
        }
    }
}

/// Parses a newline- or comma-separated list of executable names into a clean,
/// case-insensitively deduplicated `Vec<String>`.
pub fn parse_blocked_exes_input(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen_lower = std::collections::HashSet::new();
    for token in raw.split(|c| c == '\n' || c == '\r' || c == ',') {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if seen_lower.insert(lower) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// Formats `blocked_portable_exes` as one executable per line for UI editing.
pub fn format_blocked_exes_input(exes: &[String]) -> String {
    exes.join("\n")
}

/// Parses a 1-line Base64 JSON setup token: `{"url": "https://...", "agent_key": "..."}`.
/// Supports standard and URL-safe Base64 (with or without `=` padding).
pub fn parse_setup_token(raw: &str) -> Result<SetupToken, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Setup token cannot be empty.".to_string());
    }

    let decoded = STANDARD
        .decode(trimmed)
        .or_else(|_| STANDARD_NO_PAD.decode(trimmed))
        .or_else(|_| URL_SAFE.decode(trimmed))
        .or_else(|_| URL_SAFE_NO_PAD.decode(trimmed))
        .map_err(|e| format!("Invalid Base64 format: {}", e))?;

    let json_str = String::from_utf8(decoded)
        .map_err(|e| format!("Token content is not valid UTF-8: {}", e))?;

    let mut token: SetupToken = serde_json::from_str(&json_str)
        .map_err(|e| format!("Invalid setup token JSON: {}", e))?;

    token.url = token.url.trim().to_string();
    token.agent_key = token.agent_key.trim().to_string();

    if token.url.is_empty() {
        return Err("Setup token 'url' field is empty.".to_string());
    }
    if !token.url.starts_with("http://") && !token.url.starts_with("https://") {
        return Err("Setup token URL must start with http:// or https://.".to_string());
    }
    if token.agent_key.is_empty() {
        return Err("Setup token 'agent_key' field is empty.".to_string());
    }

    Ok(token)
}

/// Extracts the clean base URL (without `/network/api/...` suffix or trailing slash).
pub fn extract_base_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Server URL cannot be empty.".to_string());
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("Server URL must start with http:// or https://.".to_string());
    }

    let without_trailing = trimmed.trim_end_matches('/');
    let stripped = if let Some(idx) = without_trailing.find("/network/api/") {
        &without_trailing[..idx]
    } else {
        without_trailing
    };

    let clean = stripped.trim_end_matches('/');
    if clean == "http:" || clean == "https:" || clean.len() <= "https://".len() {
        return Err("Server URL is incomplete (host not found).".to_string());
    }

    Ok(clean.to_string())
}

/// Normalizes a user-entered Server Base URL or Telemetry URL into
/// `<base_url>/network/api/telemetry/push/`.
pub fn normalize_telemetry_url(raw_url: &str) -> Result<String, String> {
    let base = extract_base_url(raw_url)?;
    Ok(format!("{}{}", base, TELEMETRY_PUSH_SUFFIX))
}

/// Normalizes an architecture parameter to `"x86_64"` or `"x86"`.
pub fn normalize_arch_param(arch: &str) -> &'static str {
    let lower = arch.trim().to_lowercase();
    if lower == "x86" || lower == "i686" || lower == "32" || lower == "win32" {
        "x86"
    } else {
        "x86_64"
    }
}

/// Builds `<base_url>/network/api/agent/latest-release/?arch=<os_arch>`.
pub fn build_latest_release_url(raw_url: &str, os_arch: &str) -> Result<String, String> {
    let base = extract_base_url(raw_url)?;
    let arch = normalize_arch_param(os_arch);
    Ok(format!("{}{}?arch={}", base, LATEST_RELEASE_SUFFIX, arch))
}

/// Builds `<base_url>/network/api/remote-support/rustdesk-installer/?arch=<os_arch>`.
pub fn build_rustdesk_installer_url(raw_url: &str, os_arch: &str) -> Result<String, String> {
    let base = extract_base_url(raw_url)?;
    let arch = normalize_arch_param(os_arch);
    Ok(format!(
        "{}{}?arch={}",
        base, RUSTDESK_INSTALLER_SUFFIX, arch
    ))
}

/// Builds `<base_url>/network/api/agent/tray-latest-release/`.
pub fn build_tray_latest_release_url(raw_url: &str) -> Result<String, String> {
    let base = extract_base_url(raw_url)?;
    Ok(format!("{}{}", base, TRAY_LATEST_RELEASE_SUFFIX))
}

/// Resolves a potentially relative `download_url` against `server_url` origin.
pub fn resolve_download_url(server_url: &str, download_url: &str) -> String {
    let trimmed = download_url.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if let Some(scheme_idx) = server_url.find("://") {
        let after_scheme = &server_url[scheme_idx + 3..];
        let origin_end = after_scheme
            .find('/')
            .map(|i| scheme_idx + 3 + i)
            .unwrap_or(server_url.len());
        let origin = &server_url[..origin_end];
        if trimmed.starts_with('/') {
            format!("{}{}", origin, trimmed)
        } else {
            format!("{}/{}", origin, trimmed)
        }
    } else {
        trimmed.to_string()
    }
}

/// Generates a valid `agent.toml` string. If `existing_content` is provided and parses
/// as TOML, existing sections (e.g. `[device]`, `[policy]`, `[updater]`, `[security]`)
/// are preserved while updating `[server]` and `[logging]` fields.
pub fn generate_agent_toml(
    settings: &AgentTomlSettings,
    existing_content: Option<&str>,
) -> Result<String, String> {
    let normalized_url = normalize_telemetry_url(&settings.server_url)?;
    let agent_key = settings.agent_key.trim();
    if agent_key.is_empty() {
        return Err("Agent Key cannot be empty.".to_string());
    }
    let interval = settings.flusher_interval_secs.clamp(5, 86_400);
    let log_level = match settings.log_level.trim().to_lowercase().as_str() {
        "debug" => "debug",
        "warn" => "warn",
        "error" => "error",
        _ => "info",
    };

    let mut root: toml::Table = match existing_content {
        Some(content) if !content.trim().is_empty() => content
            .parse::<toml::Table>()
            .map_err(|e| format!("Existing agent.toml is invalid: {}", e))?,
        _ => toml::Table::new(),
    };

    // [server]
    let server_table = root
        .entry("server".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| "Section [server] in agent.toml is not a table.".to_string())?;
    server_table.insert("url".to_string(), toml::Value::String(normalized_url));
    server_table.insert(
        "agent_key".to_string(),
        toml::Value::String(agent_key.to_string()),
    );
    server_table.insert(
        "flusher_interval_secs".to_string(),
        toml::Value::Integer(interval as i64),
    );
    server_table
        .entry("batch_size".to_string())
        .or_insert(toml::Value::Integer(100));
    server_table
        .entry("request_timeout_secs".to_string())
        .or_insert(toml::Value::Integer(15));

    // [tracker]
    let tracker_table = root
        .entry("tracker".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| "Section [tracker] in agent.toml is not a table.".to_string())?;
    tracker_table
        .entry("window_sampling_secs".to_string())
        .or_insert(toml::Value::Integer(3));
    tracker_table
        .entry("idle_threshold_secs".to_string())
        .or_insert(toml::Value::Integer(300));

    // [storage]
    let storage_table = root
        .entry("storage".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| "Section [storage] in agent.toml is not a table.".to_string())?;
    storage_table
        .entry("db_path".to_string())
        .or_insert_with(|| {
            toml::Value::String(r"C:\ProgramData\ITMS\buffer\telemetry_queue.db".to_string())
        });
    storage_table
        .entry("max_db_size_mb".to_string())
        .or_insert(toml::Value::Integer(50));

    // [logging]
    let logging_table = root
        .entry("logging".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| "Section [logging] in agent.toml is not a table.".to_string())?;
    logging_table.insert(
        "level".to_string(),
        toml::Value::String(log_level.to_string()),
    );

    // [policy]
    let policy_table = root
        .entry("policy".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| "Section [policy] in agent.toml is not a table.".to_string())?;
    policy_table
        .entry("enforce_browser_policy".to_string())
        .or_insert(toml::Value::Boolean(true));
    policy_table
        .entry("block_incognito".to_string())
        .or_insert(toml::Value::Boolean(true));
    policy_table
        .entry("block_guest_mode".to_string())
        .or_insert(toml::Value::Boolean(true));
    policy_table
        .entry("block_delete_history".to_string())
        .or_insert(toml::Value::Boolean(true));
    policy_table
        .entry("block_dns_over_https".to_string())
        .or_insert(toml::Value::Boolean(true));
    policy_table
        .entry("block_browser_extensions".to_string())
        .or_insert(toml::Value::Boolean(true));
    policy_table
        .entry("browser_history_interval_secs".to_string())
        .or_insert(toml::Value::Integer(120));
    policy_table
        .entry("windows_update_mode".to_string())
        .or_insert_with(|| toml::Value::String(WU_MODE_DEFAULT.to_string()));
    policy_table
        .entry("block_driver_updates".to_string())
        .or_insert(toml::Value::Boolean(false));
    policy_table
        .entry("enforce_user_lockdown".to_string())
        .or_insert(toml::Value::Boolean(false));
    policy_table
        .entry("blocked_portable_exes".to_string())
        .or_insert_with(|| {
            toml::Value::Array(
                default_blocked_portable_exes()
                    .into_iter()
                    .map(toml::Value::String)
                    .collect(),
            )
        });

    // [updater]
    let updater_table = root
        .entry("updater".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| "Section [updater] in agent.toml is not a table.".to_string())?;
    updater_table
        .entry("enabled".to_string())
        .or_insert(toml::Value::Boolean(true));
    updater_table
        .entry("check_interval_secs".to_string())
        .or_insert(toml::Value::Integer(3600));

    let rendered = toml::to_string_pretty(&root)
        .map_err(|e| format!("Failed to serialize agent.toml: {}", e))?;

    // Validate round-trip TOML syntax
    rendered
        .parse::<toml::Table>()
        .map_err(|e| format!("TOML validation failed: {}", e))?;

    Ok(rendered)
}

/// Reads `AgentTomlSettings` from a TOML string.
pub fn parse_agent_toml(content: &str) -> Result<AgentTomlSettings, String> {
    let table: toml::Table = content
        .parse()
        .map_err(|e| format!("Failed to parse agent.toml: {}", e))?;

    let server = table.get("server").and_then(|v| v.as_table());
    let server_url = server
        .and_then(|t| t.get("url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let agent_key = server
        .and_then(|t| t.get("agent_key"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let flusher_interval_secs = server
        .and_then(|t| t.get("flusher_interval_secs"))
        .and_then(|v| v.as_integer())
        .and_then(|i| u64::try_from(i).ok())
        .unwrap_or(60);

    let log_level = table
        .get("logging")
        .and_then(|v| v.as_table())
        .and_then(|t| t.get("level"))
        .and_then(|v| v.as_str())
        .unwrap_or("info")
        .trim()
        .to_lowercase();

    Ok(AgentTomlSettings {
        server_url,
        agent_key,
        flusher_interval_secs,
        log_level,
    })
}

/// Finds the active `agent.toml` path (checking `C:\ProgramData\ITMS\agent.toml` first,
/// then next to the SCM-registered daemon executable).
pub fn resolve_agent_toml_path(install_exe: Option<&Path>) -> PathBuf {
    let progdata = PathBuf::from(DEFAULT_AGENT_TOML_PATH);
    if progdata.exists() {
        return progdata;
    }
    if let Some(exe) = install_exe {
        if let Some(dir) = exe.parent() {
            let c1 = dir.join("config").join("agent.toml");
            if c1.exists() {
                return c1;
            }
            let c2 = dir.join("agent.toml");
            if c2.exists() {
                return c2;
            }
        }
    }
    progdata
}

pub fn load_agent_toml(path: &Path) -> Result<AgentTomlSettings, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    parse_agent_toml(&content)
}

pub fn save_agent_toml(path: &Path, settings: &AgentTomlSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {}", parent.display(), e))?;
    }
    let existing = fs::read_to_string(path).ok();
    let rendered = generate_agent_toml(settings, existing.as_deref())?;
    fs::write(path, rendered)
        .map_err(|e| format!("Failed to write {}: {}", path.display(), e))?;
    Ok(())
}

/// Parses `[policy]` from an `agent.toml` string, applying backward-compatible defaults
/// when older config files omit newly introduced granular fields.
pub fn parse_policy_toml(content: &str) -> Result<PolicyTomlSettings, String> {
    let table: toml::Table = content
        .parse()
        .map_err(|e| format!("Failed to parse agent.toml: {}", e))?;

    let defaults = PolicyTomlSettings::default();
    let Some(policy) = table.get("policy").and_then(|v| v.as_table()) else {
        return Ok(defaults);
    };

    let get_bool = |key: &str, default_val: bool| -> bool {
        policy
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(default_val)
    };

    let browser_history_interval_secs = policy
        .get("browser_history_interval_secs")
        .and_then(|v| v.as_integer())
        .and_then(|i| u64::try_from(i).ok())
        .map(|v| v.clamp(10, 86_400))
        .unwrap_or(defaults.browser_history_interval_secs);

    let windows_update_mode = policy
        .get("windows_update_mode")
        .and_then(|v| v.as_str())
        .map(normalize_windows_update_mode)
        .unwrap_or(WU_MODE_DEFAULT)
        .to_string();

    let blocked_portable_exes = match policy.get("blocked_portable_exes").and_then(|v| v.as_array())
    {
        Some(arr) => arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        None => defaults.blocked_portable_exes,
    };

    Ok(PolicyTomlSettings {
        enforce_browser_policy: get_bool(
            "enforce_browser_policy",
            defaults.enforce_browser_policy,
        ),
        block_incognito: get_bool("block_incognito", defaults.block_incognito),
        block_guest_mode: get_bool("block_guest_mode", defaults.block_guest_mode),
        block_delete_history: get_bool("block_delete_history", defaults.block_delete_history),
        block_dns_over_https: get_bool("block_dns_over_https", defaults.block_dns_over_https),
        block_browser_extensions: get_bool(
            "block_browser_extensions",
            defaults.block_browser_extensions,
        ),
        browser_history_interval_secs,
        windows_update_mode,
        block_driver_updates: get_bool("block_driver_updates", defaults.block_driver_updates),
        enforce_user_lockdown: get_bool("enforce_user_lockdown", defaults.enforce_user_lockdown),
        blocked_portable_exes,
    })
}

/// Updates only the `[policy]` section of an existing `agent.toml` while preserving all
/// other sections (`[server]`, `[tracker]`, `[storage]`, `[logging]`, `[updater]`, `[device]`, `[security]`).
pub fn apply_policy_to_toml(
    policy: &PolicyTomlSettings,
    existing_content: Option<&str>,
) -> Result<String, String> {
    let mut root: toml::Table = match existing_content {
        Some(content) if !content.trim().is_empty() => content
            .parse::<toml::Table>()
            .map_err(|e| format!("Existing agent.toml is invalid: {}", e))?,
        _ => toml::Table::new(),
    };

    let policy_table = root
        .entry("policy".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| "Section [policy] in agent.toml is not a table.".to_string())?;

    let interval = policy.browser_history_interval_secs.clamp(10, 86_400);
    policy_table.insert(
        "enforce_browser_policy".to_string(),
        toml::Value::Boolean(policy.enforce_browser_policy),
    );
    policy_table.insert(
        "block_incognito".to_string(),
        toml::Value::Boolean(policy.block_incognito),
    );
    policy_table.insert(
        "block_guest_mode".to_string(),
        toml::Value::Boolean(policy.block_guest_mode),
    );
    policy_table.insert(
        "block_delete_history".to_string(),
        toml::Value::Boolean(policy.block_delete_history),
    );
    policy_table.insert(
        "block_dns_over_https".to_string(),
        toml::Value::Boolean(policy.block_dns_over_https),
    );
    policy_table.insert(
        "block_browser_extensions".to_string(),
        toml::Value::Boolean(policy.block_browser_extensions),
    );
    policy_table.insert(
        "browser_history_interval_secs".to_string(),
        toml::Value::Integer(interval as i64),
    );
    policy_table.insert(
        "windows_update_mode".to_string(),
        toml::Value::String(normalize_windows_update_mode(&policy.windows_update_mode).to_string()),
    );
    policy_table.insert(
        "block_driver_updates".to_string(),
        toml::Value::Boolean(policy.block_driver_updates),
    );
    policy_table.insert(
        "enforce_user_lockdown".to_string(),
        toml::Value::Boolean(policy.enforce_user_lockdown),
    );
    policy_table.insert(
        "blocked_portable_exes".to_string(),
        toml::Value::Array(
            policy
                .blocked_portable_exes
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| toml::Value::String(s.to_string()))
                .collect(),
        ),
    );

    let rendered = toml::to_string_pretty(&root)
        .map_err(|e| format!("Failed to serialize agent.toml: {}", e))?;

    rendered
        .parse::<toml::Table>()
        .map_err(|e| format!("TOML validation failed: {}", e))?;

    Ok(rendered)
}

pub fn load_policy_toml(path: &Path) -> Result<PolicyTomlSettings, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    parse_policy_toml(&content)
}

pub fn save_policy_toml(path: &Path, policy: &PolicyTomlSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {}", parent.display(), e))?;
    }
    let existing = fs::read_to_string(path).ok();
    let rendered = apply_policy_to_toml(policy, existing.as_deref())?;
    fs::write(path, rendered)
        .map_err(|e| format!("Failed to write {}: {}", path.display(), e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_setup_token_standard_base64() {
        let json = r#"{"url":"https://itms.example.org","agent_key":"k-abc-123"}"#;
        let b64 = STANDARD.encode(json);
        let parsed = parse_setup_token(&b64).expect("should parse valid token");
        assert_eq!(parsed.url, "https://itms.example.org");
        assert_eq!(parsed.agent_key, "k-abc-123");
    }

    #[test]
    fn test_parse_setup_token_url_safe_no_pad() {
        let json = r#"{"url": "https://itms.client.local:8443/", "agent_key": "key_999"}"#;
        let b64 = URL_SAFE_NO_PAD.encode(json);
        let parsed = parse_setup_token(&format!("  {} \n", b64)).expect("should parse");
        assert_eq!(parsed.url, "https://itms.client.local:8443/");
        assert_eq!(parsed.agent_key, "key_999");
    }

    #[test]
    fn test_parse_setup_token_rejects_invalid_inputs() {
        assert!(parse_setup_token("").is_err());
        assert!(parse_setup_token("not-base64!!!").is_err());
        let missing_key = STANDARD.encode(r#"{"url":"https://itms.example.org","agent_key":""}"#);
        assert!(parse_setup_token(&missing_key).is_err());
        let bad_scheme = STANDARD.encode(r#"{"url":"ftp://itms.example.org","agent_key":"abc"}"#);
        assert!(parse_setup_token(&bad_scheme).is_err());
    }

    #[test]
    fn test_url_normalization_and_multi_arch_endpoints() {
        assert_eq!(
            normalize_telemetry_url("https://itms.domainklien.com").unwrap(),
            "https://itms.domainklien.com/network/api/telemetry/push/"
        );
        assert_eq!(
            normalize_telemetry_url("https://itms.domainklien.com/").unwrap(),
            "https://itms.domainklien.com/network/api/telemetry/push/"
        );
        assert_eq!(
            normalize_telemetry_url("https://itms.domainklien.com/network/api/telemetry/push/")
                .unwrap(),
            "https://itms.domainklien.com/network/api/telemetry/push/"
        );
        assert_eq!(
            build_latest_release_url(
                "https://itms.domainklien.com/network/api/telemetry/push/",
                "x86_64"
            )
            .unwrap(),
            "https://itms.domainklien.com/network/api/agent/latest-release/?arch=x86_64"
        );
        assert_eq!(
            build_latest_release_url("https://itms.domainklien.com", "x86").unwrap(),
            "https://itms.domainklien.com/network/api/agent/latest-release/?arch=x86"
        );
        assert_eq!(
            build_rustdesk_installer_url("https://itms.domainklien.com", "x86_64").unwrap(),
            "https://itms.domainklien.com/network/api/remote-support/rustdesk-installer/?arch=x86_64"
        );
        assert_eq!(
            build_rustdesk_installer_url("https://itms.domainklien.com", "x86").unwrap(),
            "https://itms.domainklien.com/network/api/remote-support/rustdesk-installer/?arch=x86"
        );
        assert_eq!(
            build_tray_latest_release_url("https://itms.domainklien.com/network/api/telemetry/push/")
                .unwrap(),
            "https://itms.domainklien.com/network/api/agent/tray-latest-release/"
        );
        assert_eq!(
            resolve_download_url(
                "https://itms.domainklien.com/network/api/telemetry/push/",
                "/network/api/agent/tray-download/1.0.0/"
            ),
            "https://itms.domainklien.com/network/api/agent/tray-download/1.0.0/"
        );
    }

    #[test]
    fn test_generate_and_parse_agent_toml_preserves_custom_sections() {
        let existing = r#"
[server]
url = "https://old.example.com/network/api/telemetry/push/"
agent_key = "old-key"
batch_size = 250

[device]
override_hostname = "LAB-PC-01"
"#;
        let settings = AgentTomlSettings {
            server_url: "https://new.example.com".to_string(),
            agent_key: "new-secret-key".to_string(),
            flusher_interval_secs: 30,
            log_level: "debug".to_string(),
        };

        let out = generate_agent_toml(&settings, Some(existing)).expect("generate toml");
        let parsed = parse_agent_toml(&out).expect("parse generated toml");
        assert_eq!(
            parsed.server_url,
            "https://new.example.com/network/api/telemetry/push/"
        );
        assert_eq!(parsed.agent_key, "new-secret-key");
        assert_eq!(parsed.flusher_interval_secs, 30);
        assert_eq!(parsed.log_level, "debug");

        let tbl: toml::Table = out.parse().unwrap();
        assert_eq!(tbl["server"]["batch_size"].as_integer(), Some(250));
        assert_eq!(
            tbl["device"]["override_hostname"].as_str(),
            Some("LAB-PC-01")
        );
    }

    #[test]
    fn test_parse_policy_toml_backward_compatible_defaults() {
        let legacy = r#"
[server]
url = "https://itms.example.com/network/api/telemetry/push/"
agent_key = "k-1"

[policy]
enforce_browser_policy = true
browser_history_interval_secs = 90
"#;
        let parsed = parse_policy_toml(legacy).expect("parse legacy policy");
        assert!(parsed.enforce_browser_policy);
        assert!(parsed.block_incognito);
        assert!(parsed.block_guest_mode);
        assert!(parsed.block_delete_history);
        assert!(parsed.block_dns_over_https);
        assert!(parsed.block_browser_extensions);
        assert_eq!(parsed.browser_history_interval_secs, 90);
        assert_eq!(parsed.windows_update_mode, WU_MODE_DEFAULT);
        assert!(!parsed.block_driver_updates);
        assert!(!parsed.enforce_user_lockdown);
        assert!(parsed
            .blocked_portable_exes
            .contains(&"powershell.exe".to_string()));
    }

    #[test]
    fn test_apply_policy_to_toml_preserves_other_sections_and_roundtrips() {
        let existing = r#"
[server]
url = "https://itms.example.com/network/api/telemetry/push/"
agent_key = "secret-key"

[agent]
heartbeat_secs = 30

[eventlog]
enabled = true

[device]
override_hostname = "FINANCE-PC-02"
"#;
        let policy = PolicyTomlSettings {
            enforce_browser_policy: true,
            block_incognito: false,
            block_guest_mode: true,
            block_delete_history: true,
            block_dns_over_https: false,
            block_browser_extensions: false,
            browser_history_interval_secs: 180,
            windows_update_mode: WU_MODE_MANAGED_MANUAL.to_string(),
            block_driver_updates: true,
            enforce_user_lockdown: true,
            blocked_portable_exes: vec!["powershell.exe".to_string(), "tor.exe".to_string()],
        };

        let out = apply_policy_to_toml(&policy, Some(existing)).expect("apply policy");
        let parsed = parse_policy_toml(&out).expect("roundtrip policy");
        assert_eq!(parsed, policy);

        let tbl: toml::Table = out.parse().unwrap();
        assert_eq!(tbl["server"]["agent_key"].as_str(), Some("secret-key"));
        assert_eq!(tbl["agent"]["heartbeat_secs"].as_integer(), Some(30));
        assert_eq!(tbl["eventlog"]["enabled"].as_bool(), Some(true));
        assert_eq!(
            tbl["device"]["override_hostname"].as_str(),
            Some("FINANCE-PC-02")
        );
        assert_eq!(
            tbl["policy"]["windows_update_mode"].as_str(),
            Some("managed_manual")
        );
        assert_eq!(tbl["policy"]["block_driver_updates"].as_bool(), Some(true));
    }

    #[test]
    fn test_windows_update_policy_modes_and_fallback() {
        for mode in [WU_MODE_DEFAULT, WU_MODE_MANAGED_MANUAL, WU_MODE_FULL_BLOCK] {
            let policy = PolicyTomlSettings {
                windows_update_mode: mode.to_string(),
                block_driver_updates: mode != WU_MODE_DEFAULT,
                ..Default::default()
            };
            let rendered = apply_policy_to_toml(&policy, None).expect("apply wu policy");
            let parsed = parse_policy_toml(&rendered).expect("parse wu policy");
            assert_eq!(parsed.windows_update_mode, mode);
            assert_eq!(parsed.block_driver_updates, mode != WU_MODE_DEFAULT);
        }

        // Unknown / invalid value falls back safely to "default"
        let unknown = r#"
[policy]
windows_update_mode = "invalid_mode"
block_driver_updates = true
"#;
        let parsed = parse_policy_toml(unknown).expect("parse unknown wu mode");
        assert_eq!(parsed.windows_update_mode, WU_MODE_DEFAULT);
        assert!(parsed.block_driver_updates);

        // Missing [policy] section altogether returns defaults
        let empty = r#"
[server]
url = "https://itms.example.com/network/api/telemetry/push/"
"#;
        let parsed_empty = parse_policy_toml(empty).expect("parse without policy section");
        assert_eq!(parsed_empty.windows_update_mode, WU_MODE_DEFAULT);
        assert!(!parsed_empty.block_driver_updates);
    }

    #[test]
    fn test_parse_blocked_exes_input_handles_newlines_commas_and_dedup() {
        let raw = " powershell.exe , tor.exe \nPOWERSHELL.EXE\n\n brave.exe , ";
        let parsed = parse_blocked_exes_input(raw);
        assert_eq!(
            parsed,
            vec![
                "powershell.exe".to_string(),
                "tor.exe".to_string(),
                "brave.exe".to_string()
            ]
        );
        assert_eq!(
            format_blocked_exes_input(&parsed),
            "powershell.exe\ntor.exe\nbrave.exe"
        );
    }
}
