use crate::config::{
    resolve_agent_toml_path, save_agent_toml, save_policy_toml, AgentTomlSettings,
    PolicyTomlSettings, DEFAULT_AGENT_TOML_PATH, DEFAULT_DAEMON_EXE_PATH, DEFAULT_TRAY_EXE_PATH,
    ITMS_DATA_DIR,
};
use crate::ipc::{send_pipe_request, AgentControlStatus, ControlRequest};
use crate::logs::{collect_diagnostics, read_latest_logs, DiagnosticsInfo, LogsSnapshot};
use crate::network::{
    download_and_install_rustdesk, download_and_install_tray, download_latest_agent_to_staging,
    test_connection,
};
use crate::system::{
    build_offline_status, cleanup_tray_helper, detect_install_exe_from_scm,
    detect_rustdesk_status, detect_tray_status, launch_tray_non_elevated,
    register_and_start_service, replace_daemon_binary, start_service_local,
    uninstall_service_local, wait_until_service_stopped, RustDeskStatus, TrayStatus,
    MAINTENANCE_LOCK_PATH,
};
use eframe::egui;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Debug)]
pub enum TaskResult {
    TestConnection {
        ok: bool,
        message: String,
    },
    FreshInstallDone {
        ok: bool,
        message: String,
        installed: bool,
    },
    LoginDone {
        ok: bool,
        message: String,
        password: String,
        offline_mode: bool,
        status: Option<AgentControlStatus>,
        rustdesk: Option<RustDeskStatus>,
        tray: Option<TrayStatus>,
    },
    StatusRefreshed {
        status: AgentControlStatus,
        rustdesk: RustDeskStatus,
        tray: TrayStatus,
        offline_mode: bool,
        message: String,
    },
    ActionDone {
        ok: bool,
        message: String,
        status: Option<AgentControlStatus>,
        rustdesk: Option<RustDeskStatus>,
        tray: Option<TrayStatus>,
        offline_mode: Option<bool>,
        uninstalled: bool,
    },
    RustDeskInstallDone {
        ok: bool,
        message: String,
        rustdesk: RustDeskStatus,
    },
    TrayInstallDone {
        ok: bool,
        message: String,
        tray: TrayStatus,
    },
    SettingsSaved {
        ok: bool,
        message: String,
    },
    PolicySaved {
        ok: bool,
        message: String,
    },
    LogsLoaded {
        logs: LogsSnapshot,
        diag: DiagnosticsInfo,
    },
}

fn spawn_bg<F>(ctx: egui::Context, tx: Sender<TaskResult>, task: F)
where
    F: FnOnce() -> TaskResult + Send + 'static,
{
    std::thread::spawn(move || {
        let result = task();
        let _ = tx.send(result);
        ctx.request_repaint();
    });
}

pub fn spawn_test_connection(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    server_url: String,
    agent_key: String,
    os_arch: String,
) {
    spawn_bg(
        ctx,
        tx,
        move || match test_connection(&server_url, &agent_key, &os_arch) {
            Ok(rel) => {
                let ver = rel
                    .version
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| "(no release yet)".to_string());
                let msg = if rel.has_release {
                    format!(
                        "Connection successful! Latest server release ({}): v{}",
                        os_arch, ver
                    )
                } else {
                    format!(
                        "HTTPS connection & Agent Key valid (no {} binary release published yet).",
                        os_arch
                    )
                };
                TaskResult::TestConnection {
                    ok: true,
                    message: msg,
                }
            }
            Err(e) => TaskResult::TestConnection {
                ok: false,
                message: e,
            },
        },
    );
}

pub fn spawn_install_online(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    server_url: String,
    agent_key: String,
    os_arch: String,
    is_64bit_os: bool,
    install_rustdesk: bool,
    install_tray: bool,
) {
    spawn_bg(ctx, tx, move || {
        let settings = AgentTomlSettings {
            server_url: server_url.clone(),
            agent_key: agent_key.clone(),
            ..Default::default()
        };

        if let Err(e) = fs::create_dir_all(ITMS_DATA_DIR) {
            return TaskResult::FreshInstallDone {
                ok: false,
                message: format!("Failed to create directory {}: {}", ITMS_DATA_DIR, e),
                installed: false,
            };
        }

        if let Err(e) = save_agent_toml(Path::new(DEFAULT_AGENT_TOML_PATH), &settings) {
            return TaskResult::FreshInstallDone {
                ok: false,
                message: e,
                installed: false,
            };
        }

        let (version, staging_exe) = match download_latest_agent_to_staging(
            &server_url,
            &agent_key,
            &os_arch,
            Path::new(ITMS_DATA_DIR),
        ) {
            Ok(v) => v,
            Err(e) => {
                return TaskResult::FreshInstallDone {
                    ok: false,
                    message: e,
                    installed: false,
                }
            }
        };

        let target_exe = PathBuf::from(DEFAULT_DAEMON_EXE_PATH);
        if let Err(e) = replace_daemon_binary(&staging_exe, &target_exe) {
            let _ = fs::remove_file(&staging_exe);
            return TaskResult::FreshInstallDone {
                ok: false,
                message: e,
                installed: false,
            };
        }
        let _ = fs::remove_file(&staging_exe);

        if let Err(e) = register_and_start_service(&target_exe) {
            return TaskResult::FreshInstallDone {
                ok: false,
                message: e,
                installed: false,
            };
        }

        let mut summary = format!(
            "Online installation succeeded! ITMS Agent v{} ({}) installed & service running.",
            version, os_arch
        );

        if install_rustdesk {
            match download_and_install_rustdesk(&server_url, &agent_key, &os_arch) {
                Ok(_) => summary.push_str(" RustDesk Client installed."),
                Err(e) => {
                    summary.push_str(&format!(" (RustDesk warning: {})", e));
                }
            }
        }

        if install_tray {
            match download_and_install_tray(&server_url, &agent_key, is_64bit_os) {
                Ok(_) => summary.push_str(" Nafistack Agent Tray installed & launched."),
                Err(e) => {
                    summary.push_str(&format!(" (Agent Tray warning: {})", e));
                }
            }
        }

        TaskResult::FreshInstallDone {
            ok: true,
            message: summary,
            installed: true,
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_install_offline(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    local_exe: PathBuf,
    server_url: String,
    agent_key: String,
    os_arch: String,
    is_64bit_os: bool,
    install_rustdesk: bool,
    install_tray: bool,
) {
    spawn_bg(ctx, tx, move || {
        let settings = AgentTomlSettings {
            server_url: server_url.clone(),
            agent_key: agent_key.clone(),
            ..Default::default()
        };

        if let Err(e) = fs::create_dir_all(ITMS_DATA_DIR) {
            return TaskResult::FreshInstallDone {
                ok: false,
                message: format!("Failed to create directory {}: {}", ITMS_DATA_DIR, e),
                installed: false,
            };
        }

        if let Err(e) = save_agent_toml(Path::new(DEFAULT_AGENT_TOML_PATH), &settings) {
            return TaskResult::FreshInstallDone {
                ok: false,
                message: e,
                installed: false,
            };
        }

        let target_exe = PathBuf::from(DEFAULT_DAEMON_EXE_PATH);
        if let Err(e) = replace_daemon_binary(&local_exe, &target_exe) {
            return TaskResult::FreshInstallDone {
                ok: false,
                message: e,
                installed: false,
            };
        }

        if let Err(e) = register_and_start_service(&target_exe) {
            return TaskResult::FreshInstallDone {
                ok: false,
                message: e,
                installed: false,
            };
        }

        let mut summary =
            "Offline installation succeeded! ITMSAgentService registered & running.".to_string();

        if install_rustdesk {
            match download_and_install_rustdesk(&server_url, &agent_key, &os_arch) {
                Ok(_) => summary.push_str(" RustDesk Client installed."),
                Err(e) => summary.push_str(&format!(" (RustDesk warning: {})", e)),
            }
        }

        if install_tray {
            match download_and_install_tray(&server_url, &agent_key, is_64bit_os) {
                Ok(_) => summary.push_str(" Nafistack Agent Tray installed & launched."),
                Err(e) => summary.push_str(&format!(" (Agent Tray warning: {})", e)),
            }
        }

        TaskResult::FreshInstallDone {
            ok: true,
            message: summary,
            installed: true,
        }
    });
}

pub fn spawn_login(ctx: egui::Context, tx: Sender<TaskResult>, password: String) {
    spawn_bg(ctx, tx, move || {
        let req = ControlRequest {
            action: "auth".to_string(),
            password: password.clone(),
        };

        match send_pipe_request(&req) {
            Ok(resp) => {
                if resp.ok {
                    let status = resp.status.unwrap_or_else(build_offline_status);
                    let rustdesk = detect_rustdesk_status();
                    let tray = detect_tray_status();
                    TaskResult::LoginDone {
                        ok: true,
                        message: "Connected to ITMSAgentService via Named Pipe.".to_string(),
                        password,
                        offline_mode: false,
                        status: Some(status),
                        rustdesk: Some(rustdesk),
                        tray: Some(tray),
                    }
                } else {
                    TaskResult::LoginDone {
                        ok: false,
                        message: resp.message,
                        password: String::new(),
                        offline_mode: false,
                        status: None,
                        rustdesk: None,
                        tray: None,
                    }
                }
            }
            Err(_) => {
                if Path::new(MAINTENANCE_LOCK_PATH).exists() {
                    let status = build_offline_status();
                    let rustdesk = detect_rustdesk_status();
                    let tray = detect_tray_status();
                    TaskResult::LoginDone {
                        ok: true,
                        message: "Offline Maintenance Mode (Service Stopped). Click 'Start & Re-Lock Protection' to resume.".to_string(),
                        password,
                        offline_mode: true,
                        status: Some(status),
                        rustdesk: Some(rustdesk),
                        tray: Some(tray),
                    }
                } else {
                    TaskResult::LoginDone {
                        ok: false,
                        message: "Unable to connect to Named Pipe ITMSAgentControl (ensure ITMSAgentService is running).".to_string(),
                        password: String::new(),
                        offline_mode: false,
                        status: None,
                        rustdesk: None,
                        tray: None,
                    }
                }
            }
        }
    });
}

pub fn spawn_refresh_status(ctx: egui::Context, tx: Sender<TaskResult>, password: String) {
    spawn_bg(ctx, tx, move || {
        let req = ControlRequest {
            action: "status".to_string(),
            password,
        };
        let rustdesk = detect_rustdesk_status();
        let tray = detect_tray_status();
        match send_pipe_request(&req) {
            Ok(resp) if resp.ok => TaskResult::StatusRefreshed {
                status: resp.status.unwrap_or_else(build_offline_status),
                rustdesk,
                tray,
                offline_mode: false,
                message: "Status refreshed (Live Named Pipe).".to_string(),
            },
            _ => TaskResult::StatusRefreshed {
                status: build_offline_status(),
                rustdesk,
                tray,
                offline_mode: true,
                message: "Status refreshed (Service Offline / Stopped).".to_string(),
            },
        }
    });
}

pub fn spawn_ipc_action(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    action: String,
    password: String,
) {
    spawn_bg(ctx, tx, move || {
        let req = ControlRequest {
            action: action.clone(),
            password: password.clone(),
        };

        match send_pipe_request(&req) {
            Ok(resp) => {
                if action == "stop_maintenance" {
                    let _ = wait_until_service_stopped(Duration::from_secs(5));
                    return TaskResult::ActionDone {
                        ok: resp.ok,
                        message: resp.message,
                        status: Some(build_offline_status()),
                        rustdesk: Some(detect_rustdesk_status()),
                        tray: Some(detect_tray_status()),
                        offline_mode: Some(true),
                        uninstalled: false,
                    };
                }
                if action == "uninstall" && resp.ok {
                    // Clean up Nafistack Agent Tray (kill process, remove HKLM/HKCU Run keys, delete exe)
                    cleanup_tray_helper();
                    std::thread::sleep(Duration::from_secs(2));
                    return TaskResult::ActionDone {
                        ok: true,
                        message: format!("{} (Agent Tray helper removed)", resp.message),
                        status: Some(build_offline_status()),
                        rustdesk: Some(detect_rustdesk_status()),
                        tray: Some(detect_tray_status()),
                        offline_mode: Some(true),
                        uninstalled: true,
                    };
                }
                TaskResult::ActionDone {
                    ok: resp.ok,
                    message: resp.message,
                    status: resp.status,
                    rustdesk: Some(detect_rustdesk_status()),
                    tray: Some(detect_tray_status()),
                    offline_mode: Some(false),
                    uninstalled: false,
                }
            }
            Err(_) => match action.as_str() {
                "start_relock" => match start_service_local() {
                    Ok(()) => {
                        std::thread::sleep(Duration::from_secs(2));
                        let st_req = ControlRequest {
                            action: "status".to_string(),
                            password,
                        };
                        let (st, offline) = match send_pipe_request(&st_req) {
                            Ok(r) if r.ok => (r.status.unwrap_or_else(build_offline_status), false),
                            _ => (build_offline_status(), true),
                        };
                        TaskResult::ActionDone {
                            ok: true,
                            message: "Service started & Enterprise protection (SDDL + Watchdog) re-locked.".to_string(),
                            status: Some(st),
                            rustdesk: Some(detect_rustdesk_status()),
                            tray: Some(detect_tray_status()),
                            offline_mode: Some(offline),
                            uninstalled: false,
                        }
                    }
                    Err(e) => TaskResult::ActionDone {
                        ok: false,
                        message: e,
                        status: Some(build_offline_status()),
                        rustdesk: None,
                        tray: Some(detect_tray_status()),
                        offline_mode: Some(true),
                        uninstalled: false,
                    },
                },
                "uninstall" => match uninstall_service_local() {
                    Ok(()) => TaskResult::ActionDone {
                        ok: true,
                        message: "Authorized Uninstall completed: Watchdog, Windows Service & Agent Tray removed.".to_string(),
                        status: Some(build_offline_status()),
                        rustdesk: None,
                        tray: Some(detect_tray_status()),
                        offline_mode: Some(true),
                        uninstalled: true,
                    },
                    Err(e) => TaskResult::ActionDone {
                        ok: false,
                        message: e,
                        status: Some(build_offline_status()),
                        rustdesk: None,
                        tray: Some(detect_tray_status()),
                        offline_mode: Some(true),
                        uninstalled: false,
                    },
                },
                _ => TaskResult::ActionDone {
                    ok: false,
                    message: "Service is stopped (Named Pipe inactive). Use 'Start & Re-Lock Protection' first.".to_string(),
                    status: Some(build_offline_status()),
                    rustdesk: None,
                    tray: Some(detect_tray_status()),
                    offline_mode: Some(true),
                    uninstalled: false,
                },
            },
        }
    });
}

/// Triggers OTA update via IPC `force_update`; if the installed daemon does not yet support
/// `force_update`, falls back cleanly to: stop_maintenance -> download latest-release?arch=<os_arch> + SHA-256 -> swap -> start_relock.
pub fn spawn_ota_update(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    password: String,
    os_arch: String,
) {
    spawn_bg(ctx, tx, move || {
        let req = ControlRequest {
            action: "force_update".to_string(),
            password: password.clone(),
        };
        if let Ok(resp) = send_pipe_request(&req) {
            if resp.ok {
                return TaskResult::ActionDone {
                    ok: true,
                    message: resp.message,
                    status: resp.status,
                    rustdesk: Some(detect_rustdesk_status()),
                    tray: Some(detect_tray_status()),
                    offline_mode: Some(false),
                    uninstalled: false,
                };
            }
            let lower = resp.message.to_lowercase();
            if !lower.contains("tidak dikenal") && !lower.contains("unknown") {
                return TaskResult::ActionDone {
                    ok: false,
                    message: resp.message,
                    status: resp.status,
                    rustdesk: None,
                    tray: None,
                    offline_mode: None,
                    uninstalled: false,
                };
            }
        }

        // Fallback OTA via Control Tool directly
        let exe_opt = detect_install_exe_from_scm();
        let target_exe = exe_opt
            .clone()
            .unwrap_or_else(|| PathBuf::from(DEFAULT_DAEMON_EXE_PATH));
        let toml_path = resolve_agent_toml_path(exe_opt.as_deref());
        let cfg = match crate::config::load_agent_toml(&toml_path) {
            Ok(c) => c,
            Err(e) => {
                return TaskResult::ActionDone {
                    ok: false,
                    message: format!("OTA fallback failed to read {}: {}", toml_path.display(), e),
                    status: None,
                    rustdesk: None,
                    tray: None,
                    offline_mode: None,
                    uninstalled: false,
                }
            }
        };

        let (version, staging_exe) = match download_latest_agent_to_staging(
            &cfg.server_url,
            &cfg.agent_key,
            &os_arch,
            Path::new(ITMS_DATA_DIR),
        ) {
            Ok(v) => v,
            Err(e) => {
                return TaskResult::ActionDone {
                    ok: false,
                    message: format!("OTA fallback failed to download latest release: {}", e),
                    status: None,
                    rustdesk: None,
                    tray: None,
                    offline_mode: None,
                    uninstalled: false,
                }
            }
        };

        let _ = send_pipe_request(&ControlRequest {
            action: "stop_maintenance".to_string(),
            password: password.clone(),
        });
        let _ = wait_until_service_stopped(Duration::from_secs(8));

        if let Err(e) = replace_daemon_binary(&staging_exe, &target_exe) {
            let _ = fs::remove_file(&staging_exe);
            let _ = start_service_local();
            return TaskResult::ActionDone {
                ok: false,
                message: format!("OTA fallback failed to replace binary: {}", e),
                status: Some(build_offline_status()),
                rustdesk: None,
                tray: None,
                offline_mode: Some(true),
                uninstalled: false,
            };
        }
        let _ = fs::remove_file(&staging_exe);

        if let Err(e) = start_service_local() {
            return TaskResult::ActionDone {
                ok: false,
                message: format!(
                    "Binary updated to v{}, but failed to start service: {}",
                    version, e
                ),
                status: Some(build_offline_status()),
                rustdesk: None,
                tray: None,
                offline_mode: Some(true),
                uninstalled: false,
            };
        }

        std::thread::sleep(Duration::from_secs(2));
        let (st, offline) = match send_pipe_request(&ControlRequest {
            action: "status".to_string(),
            password,
        }) {
            Ok(r) if r.ok => (r.status.unwrap_or_else(build_offline_status), false),
            _ => (build_offline_status(), true),
        };

        TaskResult::ActionDone {
            ok: true,
            message: format!(
                "OTA Update completed (safe fallback)! Agent updated to v{} ({}) & service running.",
                version, os_arch
            ),
            status: Some(st),
            rustdesk: Some(detect_rustdesk_status()),
            tray: Some(detect_tray_status()),
            offline_mode: Some(offline),
            uninstalled: false,
        }
    });
}

/// Performs manual binary update: IPC `stop_maintenance` -> backup `.bak` & replace -> `start_relock` / `sc start`.
pub fn spawn_manual_update(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    source_exe: PathBuf,
    password: String,
) {
    spawn_bg(ctx, tx, move || {
        let target_exe = detect_install_exe_from_scm()
            .unwrap_or_else(|| PathBuf::from(DEFAULT_DAEMON_EXE_PATH));

        let _ = send_pipe_request(&ControlRequest {
            action: "stop_maintenance".to_string(),
            password: password.clone(),
        });
        let _ = wait_until_service_stopped(Duration::from_secs(8));

        if let Err(e) = replace_daemon_binary(&source_exe, &target_exe) {
            let _ = start_service_local();
            return TaskResult::ActionDone {
                ok: false,
                message: e,
                status: Some(build_offline_status()),
                rustdesk: None,
                tray: None,
                offline_mode: Some(true),
                uninstalled: false,
            };
        }

        if let Err(e) = start_service_local() {
            return TaskResult::ActionDone {
                ok: false,
                message: format!("Binary replaced, but failed to start service: {}", e),
                status: Some(build_offline_status()),
                rustdesk: None,
                tray: None,
                offline_mode: Some(true),
                uninstalled: false,
            };
        }

        std::thread::sleep(Duration::from_secs(2));
        let _ = send_pipe_request(&ControlRequest {
            action: "start_relock".to_string(),
            password: password.clone(),
        });

        let (st, offline) = match send_pipe_request(&ControlRequest {
            action: "status".to_string(),
            password,
        }) {
            Ok(r) if r.ok => (r.status.unwrap_or_else(build_offline_status), false),
            _ => (build_offline_status(), true),
        };

        TaskResult::ActionDone {
            ok: true,
            message: format!(
                "Manual Update succeeded! Binary replaced (.bak backup created) & service active at {}.",
                target_exe.display()
            ),
            status: Some(st),
            rustdesk: Some(detect_rustdesk_status()),
            tray: Some(detect_tray_status()),
            offline_mode: Some(offline),
            uninstalled: false,
        }
    });
}

/// Installs RustDesk via IPC `install_rustdesk` or falls back to direct multi-arch download + `--silent-install`.
pub fn spawn_install_rustdesk_contextual(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    password: String,
    os_arch: String,
) {
    spawn_bg(ctx, tx, move || {
        if let Ok(resp) = send_pipe_request(&ControlRequest {
            action: "install_rustdesk".to_string(),
            password,
        }) {
            if resp.ok {
                return TaskResult::RustDeskInstallDone {
                    ok: true,
                    message: resp.message,
                    rustdesk: detect_rustdesk_status(),
                };
            }
        }

        let exe_opt = detect_install_exe_from_scm();
        let toml_path = resolve_agent_toml_path(exe_opt.as_deref());
        let cfg = match crate::config::load_agent_toml(&toml_path) {
            Ok(c) => c,
            Err(e) => {
                return TaskResult::RustDeskInstallDone {
                    ok: false,
                    message: format!("Failed to read server config for RustDesk: {}", e),
                    rustdesk: detect_rustdesk_status(),
                }
            }
        };

        match download_and_install_rustdesk(&cfg.server_url, &cfg.agent_key, &os_arch) {
            Ok(msg) => TaskResult::RustDeskInstallDone {
                ok: true,
                message: msg,
                rustdesk: detect_rustdesk_status(),
            },
            Err(e) => TaskResult::RustDeskInstallDone {
                ok: false,
                message: e,
                rustdesk: detect_rustdesk_status(),
            },
        }
    });
}

/// Downloads & installs Nafistack Agent Tray from `tray-latest-release`, registers HKLM autostart,
/// and launches it non-elevated.
pub fn spawn_install_tray_contextual(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    is_64bit_os: bool,
) {
    spawn_bg(ctx, tx, move || {
        let exe_opt = detect_install_exe_from_scm();
        let toml_path = resolve_agent_toml_path(exe_opt.as_deref());
        let cfg = match crate::config::load_agent_toml(&toml_path) {
            Ok(c) => c,
            Err(e) => {
                return TaskResult::TrayInstallDone {
                    ok: false,
                    message: format!("Failed to read server config for Agent Tray: {}", e),
                    tray: detect_tray_status(),
                }
            }
        };

        match download_and_install_tray(&cfg.server_url, &cfg.agent_key, is_64bit_os) {
            Ok(msg) => {
                std::thread::sleep(Duration::from_millis(600));
                TaskResult::TrayInstallDone {
                    ok: true,
                    message: msg,
                    tray: detect_tray_status(),
                }
            }
            Err(e) => TaskResult::TrayInstallDone {
                ok: false,
                message: e,
                tray: detect_tray_status(),
            },
        }
    });
}

/// Starts an already-installed `C:\ProgramData\ITMS\itms-agent-tray.exe` non-elevated.
pub fn spawn_start_tray_contextual(ctx: egui::Context, tx: Sender<TaskResult>) {
    spawn_bg(ctx, tx, move || {
        let tray_path = Path::new(DEFAULT_TRAY_EXE_PATH);
        if !tray_path.exists() {
            return TaskResult::TrayInstallDone {
                ok: false,
                message: format!("Agent Tray executable not found at {}", tray_path.display()),
                tray: detect_tray_status(),
            };
        }
        match launch_tray_non_elevated(tray_path) {
            Ok(()) => {
                std::thread::sleep(Duration::from_millis(600));
                TaskResult::TrayInstallDone {
                    ok: true,
                    message: "Nafistack Agent Tray launched (non-elevated).".to_string(),
                    tray: detect_tray_status(),
                }
            }
            Err(e) => TaskResult::TrayInstallDone {
                ok: false,
                message: format!("Failed to start Agent Tray: {}", e),
                tray: detect_tray_status(),
            },
        }
    });
}

pub fn spawn_save_settings_and_restart(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    settings: AgentTomlSettings,
    password: String,
) {
    spawn_bg(ctx, tx, move || {
        let exe_opt = detect_install_exe_from_scm();
        let toml_path = resolve_agent_toml_path(exe_opt.as_deref());

        if let Err(e) = save_agent_toml(&toml_path, &settings) {
            return TaskResult::SettingsSaved {
                ok: false,
                message: e,
            };
        }

        let req = ControlRequest {
            action: "restart".to_string(),
            password,
        };
        match send_pipe_request(&req) {
            Ok(resp) if resp.ok => TaskResult::SettingsSaved {
                ok: true,
                message: format!(
                    "agent.toml saved to {} & service restart scheduled.",
                    toml_path.display()
                ),
            },
            Ok(resp) => TaskResult::SettingsSaved {
                ok: false,
                message: format!(
                    "agent.toml saved, but IPC restart was rejected: {}",
                    resp.message
                ),
            },
            Err(_) => {
                let _ = start_service_local();
                TaskResult::SettingsSaved {
                    ok: true,
                    message: format!(
                        "agent.toml saved to {} (service started locally).",
                        toml_path.display()
                    ),
                }
            }
        }
    });
}

pub fn spawn_save_policy_and_restart(
    ctx: egui::Context,
    tx: Sender<TaskResult>,
    policy: PolicyTomlSettings,
    password: String,
) {
    spawn_bg(ctx, tx, move || {
        let exe_opt = detect_install_exe_from_scm();
        let toml_path = resolve_agent_toml_path(exe_opt.as_deref());

        if let Err(e) = save_policy_toml(&toml_path, &policy) {
            return TaskResult::PolicySaved {
                ok: false,
                message: e,
            };
        }

        let req = ControlRequest {
            action: "restart".to_string(),
            password,
        };
        match send_pipe_request(&req) {
            Ok(resp) if resp.ok => TaskResult::PolicySaved {
                ok: true,
                message: format!(
                    "Policy saved to {} & service restart scheduled.",
                    toml_path.display()
                ),
            },
            Ok(resp) => TaskResult::PolicySaved {
                ok: false,
                message: format!(
                    "Policy saved to {}, but IPC restart was rejected: {}",
                    toml_path.display(),
                    resp.message
                ),
            },
            Err(_) => {
                let _ = start_service_local();
                TaskResult::PolicySaved {
                    ok: true,
                    message: format!(
                        "Policy saved to {} (service started locally).",
                        toml_path.display()
                    ),
                }
            }
        }
    });
}

pub fn spawn_load_logs(ctx: egui::Context, tx: Sender<TaskResult>, max_lines: usize) {
    spawn_bg(ctx, tx, move || TaskResult::LogsLoaded {
        logs: read_latest_logs(max_lines),
        diag: collect_diagnostics(),
    });
}
