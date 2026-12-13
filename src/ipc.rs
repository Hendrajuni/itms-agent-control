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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentControlStatus {
    #[serde(default)]
    pub version: String,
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
