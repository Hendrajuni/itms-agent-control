use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::{Read, Write};

pub const CONTROL_PIPE_NAME: &str = r"\\.\pipe\ITMSAgentControl";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlRequest {
    pub action: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentControlStatus {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub agent_arch: String,
    #[serde(default)]
    pub service_state: String,
    #[serde(default)]
    pub sddl_locked: bool,
    #[serde(default)]
    pub watchdog_active: bool,
    #[serde(default)]
    pub maintenance_mode: bool,
    #[serde(default)]
    pub machine_uuid: String,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub install_path: String,
}

impl AgentControlStatus {
    /// Formats `version` with `agent_arch` when present, e.g. `"0.7.0 (x86_64)"` or `"0.7.0 (x86)"`.
    pub fn formatted_version_with_arch(&self) -> String {
        let ver = self.version.trim();
        let arch = self.agent_arch.trim();
        if ver.is_empty() {
            if arch.is_empty() {
                "Unknown".to_string()
            } else {
                format!("Unknown ({})", arch)
            }
        } else if arch.is_empty() {
            ver.to_string()
        } else {
            format!("{} ({})", ver, arch)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlResponse {
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub locked_until_secs: u64,
    #[serde(default)]
    pub status: Option<AgentControlStatus>,
}

/// Sends a JSON request to Named Pipe `\\.\pipe\ITMSAgentControl` and parses the JSON response.
pub fn send_pipe_request(req: &ControlRequest) -> Result<ControlResponse, String> {
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .open(CONTROL_PIPE_NAME)
        .map_err(|e| {
            format!(
                "Unable to connect to Named Pipe ({}): {}",
                CONTROL_PIPE_NAME, e
            )
        })?;

    let payload = serde_json::to_string(req).map_err(|e| e.to_string())?;
    pipe.write_all(payload.as_bytes())
        .map_err(|e| format!("Failed to send request to pipe: {}", e))?;
    pipe.flush().ok();

    let mut buf = vec![0u8; 8192];
    let n = pipe
        .read(&mut buf)
        .map_err(|e| format!("Failed to read response from pipe: {}", e))?;
    if n == 0 {
        return Err("Empty response from daemon".to_string());
    }
    serde_json::from_slice::<ControlResponse>(&buf[..n])
        .map_err(|e| format!("Failed to parse daemon JSON response: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ipc_status_with_agent_arch() {
        let json = r#"{
            "ok": true,
            "message": "OK",
            "status": {
                "version": "0.7.0",
                "agent_arch": "x86_64",
                "service_state": "Running",
                "sddl_locked": true,
                "watchdog_active": true,
                "maintenance_mode": false,
                "machine_uuid": "uuid-1234",
                "server_url": "https://itms.example.org/network/api/telemetry/push/",
                "install_path": "C:\\ProgramData\\ITMS\\itms-agents-daemon.exe"
            }
        }"#;
        let resp: ControlResponse = serde_json::from_str(json).expect("parse IPC status");
        assert!(resp.ok);
        let st = resp.status.expect("status present");
        assert_eq!(st.version, "0.7.0");
        assert_eq!(st.agent_arch, "x86_64");
        assert_eq!(st.formatted_version_with_arch(), "0.7.0 (x86_64)");
    }

    #[test]
    fn test_parse_ipc_status_x86_and_legacy_missing_arch() {
        let json_x86 = r#"{
            "ok": true,
            "message": "OK",
            "status": {
                "version": "0.7.0",
                "agent_arch": "x86",
                "service_state": "Running"
            }
        }"#;
        let resp_x86: ControlResponse = serde_json::from_str(json_x86).unwrap();
        assert_eq!(
            resp_x86.status.unwrap().formatted_version_with_arch(),
            "0.7.0 (x86)"
        );

        let json_legacy = r#"{
            "ok": true,
            "message": "OK",
            "status": {
                "version": "0.6.0",
                "service_state": "Running"
            }
        }"#;
        let resp_legacy: ControlResponse = serde_json::from_str(json_legacy).unwrap();
        let st = resp_legacy.status.unwrap();
        assert!(st.agent_arch.is_empty());
        assert_eq!(st.formatted_version_with_arch(), "0.6.0");
    }
}
