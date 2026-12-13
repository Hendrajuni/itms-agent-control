use crate::config::ITMS_DATA_DIR;
use crate::system::MAINTENANCE_LOCK_PATH;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const BUFFER_DB_PATH: &str = r"C:\ProgramData\ITMS\buffer\telemetry_queue.db";
const SECURITY_DAT_PATH: &str = r"C:\ProgramData\ITMS\security.dat";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogSeverity {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub line: String,
    pub severity: LogSeverity,
}

#[derive(Debug, Clone, Default)]
pub struct LogsSnapshot {
    pub file_path: Option<PathBuf>,
    pub entries: Vec<LogEntry>,
    pub raw_text: String,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct DiagnosticsInfo {
    pub sqlite_status: String,
    pub security_dat_status: String,
    pub maintenance_lock_active: bool,
}

/// Classifies a log line's severity based on standard tracing/log markers.
pub fn classify_log_line(line: &str) -> LogSeverity {
    let upper = line.to_uppercase();
    if upper.contains(" ERROR ")
        || upper.contains("[ERROR]")
        || upper.starts_with("ERROR")
        || upper.contains(" FATAL ")
        || upper.contains("[FATAL]")
        || upper.contains("PANIC")
    {
        LogSeverity::Error
    } else if upper.contains(" WARN ")
        || upper.contains("[WARN]")
        || upper.starts_with("WARN")
        || upper.contains("WARNING")
    {
        LogSeverity::Warn
    } else {
        LogSeverity::Info
    }
}

/// Extracts up to the last `max_lines` lines from a log text and tags severity.
pub fn parse_tail_logs(content: &str, max_lines: usize) -> Vec<LogEntry> {
    if max_lines == 0 {
        return Vec::new();
    }
    let all_lines: Vec<&str> = content.lines().collect();
    let start = all_lines.len().saturating_sub(max_lines);
    all_lines[start..]
        .iter()
        .map(|line| LogEntry {
            line: (*line).to_string(),
            severity: classify_log_line(line),
        })
        .collect()
}

/// Finds the newest `.log` file inside `C:\ProgramData\ITMS\logs\` or `C:\ProgramData\ITMS\`.
pub fn find_latest_log_file() -> Option<PathBuf> {
    let logs_dir = Path::new(ITMS_DATA_DIR).join("logs");
    if let Some(found) = newest_log_in_dir(&logs_dir) {
        return Some(found);
    }
    newest_log_in_dir(Path::new(ITMS_DATA_DIR))
}

fn newest_log_in_dir(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_log = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("log") || e.eq_ignore_ascii_case("txt"))
            .unwrap_or(false);
        if !is_log {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        match &best {
            Some((best_time, _)) if modified <= *best_time => {}
            _ => best = Some((modified, path)),
        }
    }

    best.map(|(_, p)| p)
}

pub fn read_latest_logs(max_lines: usize) -> LogsSnapshot {
    let Some(path) = find_latest_log_file() else {
        return LogsSnapshot {
            file_path: None,
            entries: Vec::new(),
            raw_text: String::new(),
            note: format!(
                "No log files found in {}\\logs\\ or {}\\*.log.",
                ITMS_DATA_DIR, ITMS_DATA_DIR
            ),
        };
    };

    match fs::read_to_string(&path) {
        Ok(content) => {
            let entries = parse_tail_logs(&content, max_lines);
            let raw_text = entries
                .iter()
                .map(|e| e.line.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let count = entries.len();
            LogsSnapshot {
                file_path: Some(path),
                entries,
                raw_text,
                note: format!("Showing last {} lines", count),
            }
        }
        Err(e) => LogsSnapshot {
            file_path: Some(path.clone()),
            entries: Vec::new(),
            raw_text: String::new(),
            note: format!("Failed to read log file {}: {}", path.display(), e),
        },
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn collect_diagnostics() -> DiagnosticsInfo {
    let db_path = Path::new(BUFFER_DB_PATH);
    let sqlite_status = match fs::metadata(db_path) {
        Ok(meta) => format!("Present ({})", format_bytes(meta.len())),
        Err(_) => "Not found".to_string(),
    };

    let sec_path = Path::new(SECURITY_DAT_PATH);
    let security_dat_status = match fs::metadata(sec_path) {
        Ok(meta) => format!("Synced ({})", format_bytes(meta.len())),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            "Present (Locked SYSTEM-only)".to_string()
        }
        Err(_) => "Not found (waiting for heartbeat sync)".to_string(),
    };

    DiagnosticsInfo {
        sqlite_status,
        security_dat_status,
        maintenance_lock_active: Path::new(MAINTENANCE_LOCK_PATH).exists(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_tail_logs_limits_and_classifies() {
        let sample = [
            "2026-12-13T10:00:01Z INFO Starting daemon",
            "2026-12-13T10:00:02Z WARN Retrying connection to server",
            "2026-12-13T10:00:03Z INFO Heartbeat ok",
            "2026-12-13T10:00:04Z ERROR Failed to flush telemetry batch",
            "2026-12-13T10:00:05Z [WARN] High queue utilization",
        ]
        .join("\n");

        let tail = parse_tail_logs(&sample, 3);
        assert_eq!(tail.len(), 3);
        assert_eq!(tail[0].severity, LogSeverity::Info);
        assert!(tail[0].line.contains("Heartbeat ok"));
        assert_eq!(tail[1].severity, LogSeverity::Error);
        assert!(tail[1].line.contains("Failed to flush"));
        assert_eq!(tail[2].severity, LogSeverity::Warn);
        assert!(tail[2].line.contains("High queue"));
    }

    #[test]
    fn test_parse_tail_logs_empty_and_zero() {
        assert!(parse_tail_logs("", 100).is_empty());
        assert!(parse_tail_logs("INFO hello\nERROR boom", 0).is_empty());
    }

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.00 MB");
    }
}
