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
        .entry("browser_history_interval_secs".to_string())
        .or_insert(toml::Value::Integer(120));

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
}
