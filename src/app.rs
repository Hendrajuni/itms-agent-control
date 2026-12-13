use crate::config::{
    extract_base_url, load_agent_toml, parse_setup_token, resolve_agent_toml_path,
    AgentTomlSettings,
};
use crate::ipc::AgentControlStatus;
use crate::logs::{DiagnosticsInfo, LogSeverity, LogsSnapshot};
use crate::system::{
    build_offline_status, detect_install_exe_from_scm, detect_rustdesk_status,
    is_service_installed, open_itms_folder, RustDeskStatus,
};
use crate::worker::{
    spawn_install_offline, spawn_install_online, spawn_install_rustdesk_contextual,
    spawn_ipc_action, spawn_load_logs, spawn_login, spawn_manual_update, spawn_ota_update,
    spawn_refresh_status, spawn_save_settings_and_restart, spawn_test_connection, TaskResult,
};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, Sender};

const DEFAULT_LOG_TAIL_LINES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppMode {
    FreshInstall,
    AdminControl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdminTab {
    Control,
    Settings,
    Logs,
}

pub struct ItmsControlApp {
    mode: AppMode,
    active_tab: AdminTab,

    // Background worker channel
    tx: Sender<TaskResult>,
    rx: Receiver<TaskResult>,
    busy_label: Option<String>,

    // Shared feedback banner
    feedback_msg: String,
    feedback_is_error: bool,

    // Mode A — Fresh Install Wizard state
    install_token_input: String,
    install_server_url: String,
    install_agent_key: String,
    install_show_key: bool,
    install_rustdesk_checked: bool,

    // Mode B — Auth & Control Panel state
    authenticated: bool,
    offline_mode: bool,
    password_input: String,
    show_password: bool,
    active_password: String,
    status: AgentControlStatus,
    rustdesk: RustDeskStatus,
    confirm_uninstall: bool,

    // Mode B — Tab 2 (Settings) state
    settings_loaded: bool,
    settings_token_input: String,
    settings_server_url: String,
    settings_agent_key: String,
    settings_show_key: bool,
    settings_flusher_interval: u64,
    settings_log_level: String,

    // Mode B — Tab 3 (Logs & Diagnostics) state
    logs_loaded: bool,
    logs: LogsSnapshot,
    diag: DiagnosticsInfo,
}

impl Default for ItmsControlApp {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        let installed = is_service_installed();
        let mode = if installed {
            AppMode::AdminControl
        } else {
            AppMode::FreshInstall
        };
        let status = if installed {
            build_offline_status()
        } else {
            AgentControlStatus::default()
        };
        let rustdesk = if installed {
            detect_rustdesk_status()
        } else {
            RustDeskStatus::default()
        };

        Self {
            mode,
            active_tab: AdminTab::Control,
            tx,
            rx,
            busy_label: None,
            feedback_msg: String::new(),
            feedback_is_error: false,

            install_token_input: String::new(),
            install_server_url: String::new(),
            install_agent_key: String::new(),
            install_show_key: false,
            install_rustdesk_checked: true,

            authenticated: false,
            offline_mode: false,
            password_input: String::new(),
            show_password: false,
            active_password: String::new(),
            status,
            rustdesk,
            confirm_uninstall: false,

            settings_loaded: false,
            settings_token_input: String::new(),
            settings_server_url: String::new(),
            settings_agent_key: String::new(),
            settings_show_key: false,
            settings_flusher_interval: 60,
            settings_log_level: "info".to_string(),

            logs_loaded: false,
            logs: LogsSnapshot::default(),
            diag: DiagnosticsInfo::default(),
        }
    }
}

impl ItmsControlApp {
    fn is_busy(&self) -> bool {
        self.busy_label.is_some()
    }

    fn set_feedback(&mut self, ok: bool, msg: impl Into<String>) {
        self.feedback_is_error = !ok;
        self.feedback_msg = msg.into();
    }

    fn load_settings_from_disk(&mut self) {
        let exe_opt = detect_install_exe_from_scm();
        let toml_path = resolve_agent_toml_path(exe_opt.as_deref());
        match load_agent_toml(&toml_path) {
            Ok(cfg) => {
                self.settings_server_url =
                    extract_base_url(&cfg.server_url).unwrap_or(cfg.server_url);
                self.settings_agent_key = cfg.agent_key;
                self.settings_flusher_interval = cfg.flusher_interval_secs.clamp(5, 86_400);
                self.settings_log_level = match cfg.log_level.as_str() {
                    "debug" => "debug".to_string(),
                    "warn" => "warn".to_string(),
                    _ => "info".to_string(),
                };
                self.settings_loaded = true;
            }
            Err(e) => {
                self.settings_loaded = true;
                self.set_feedback(false, e);
            }
        }
    }

    fn poll_worker_results(&mut self) {
        while let Ok(res) = self.rx.try_recv() {
            self.busy_label = None;
            match res {
                TaskResult::TestConnection { ok, message } => {
                    self.set_feedback(ok, message);
                }
                TaskResult::FreshInstallDone {
                    ok,
                    message,
                    installed,
                } => {
                    self.set_feedback(ok, message);
                    if installed {
                        self.mode = AppMode::AdminControl;
                        self.authenticated = false;
                        self.status = build_offline_status();
                        self.rustdesk = detect_rustdesk_status();
                        self.settings_loaded = false;
                        self.logs_loaded = false;
                    }
                }
                TaskResult::LoginDone {
                    ok,
                    message,
                    password,
                    offline_mode,
                    status,
                    rustdesk,
                } => {
                    self.set_feedback(ok, message);
                    if ok {
                        self.authenticated = true;
                        self.offline_mode = offline_mode;
                        self.active_password = password;
                        self.password_input.clear();
                        if let Some(st) = status {
                            self.status = st;
                        }
                        if let Some(rd) = rustdesk {
                            self.rustdesk = rd;
                        }
                        self.active_tab = AdminTab::Control;
                    }
                }
                TaskResult::StatusRefreshed {
                    status,
                    rustdesk,
                    offline_mode,
                    message,
                } => {
                    self.status = status;
                    self.rustdesk = rustdesk;
                    self.offline_mode = offline_mode;
                    self.set_feedback(true, message);
                }
                TaskResult::ActionDone {
                    ok,
                    message,
                    status,
                    rustdesk,
                    offline_mode,
                    uninstalled,
                } => {
                    self.set_feedback(ok, message);
                    if let Some(st) = status {
                        self.status = st;
                    }
                    if let Some(rd) = rustdesk {
                        self.rustdesk = rd;
                    }
                    if let Some(off) = offline_mode {
                        self.offline_mode = off;
                    }
                    if uninstalled {
                        self.authenticated = false;
                        self.active_password.clear();
                        self.confirm_uninstall = false;
                        self.mode = AppMode::FreshInstall;
                    }
                }
                TaskResult::RustDeskInstallDone {
                    ok,
                    message,
                    rustdesk,
                } => {
                    self.rustdesk = rustdesk;
                    self.set_feedback(ok, message);
                }
                TaskResult::SettingsSaved { ok, message } => {
                    self.set_feedback(ok, message);
                }
                TaskResult::LogsLoaded { logs, diag } => {
                    self.logs = logs;
                    self.diag = diag;
                    self.logs_loaded = true;
                }
            }
        }
    }

    // =========================================================================
    // MODE A — FRESH INSTALL WIZARD
    // =========================================================================
    fn render_fresh_install(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();

        ui.horizontal(|ui| {
            ui.strong("✨ Mode A — Fresh Install Wizard");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new("ITMSAgentService not installed")
                        .small()
                        .color(egui::Color32::from_rgb(245, 158, 11)),
                );
            });
        });
        ui.add_space(6.0);

        // 1. Quick Setup Token
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("1. Quick Setup Token (Optional)");
            ui.label(
                egui::RichText::new(
                    "Paste a 1-line Base64 JSON token from the ITMS dashboard to auto-fill Server URL & Agent Key:",
                )
                .small()
                .weak(),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let token_w = (ui.available_width() - 108.0).max(160.0);
                ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut self.install_token_input)
                        .hint_text("eyJ1cmwiOiJodHRwczovLy4uLiIsImFnZW50X2tleSI6Ii4uLiJ9")
                        .desired_width(token_w),
                );
                if ui
                    .add_enabled(!busy, egui::Button::new("Parse Token").min_size(egui::vec2(96.0, 24.0)))
                    .clicked()
                {
                    match parse_setup_token(&self.install_token_input) {
                        Ok(tok) => {
                            self.install_server_url =
                                extract_base_url(&tok.url).unwrap_or(tok.url);
                            self.install_agent_key = tok.agent_key;
                            self.set_feedback(
                                true,
                                "Setup Token parsed into Server URL & Agent Key.",
                            );
                        }
                        Err(e) => self.set_feedback(false, e),
                    }
                }
            });
        });

        ui.add_space(8.0);

        // 2. Manual Server Config + Test Connection
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("2. ITMS Server Configuration");
            ui.add_space(6.0);

            egui::Grid::new("install_form_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Server Base URL:");
                    ui.add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut self.install_server_url)
                            .hint_text("https://itms.yourdomain.com")
                            .desired_width(ui.available_width()),
                    );
                    ui.end_row();

                    ui.label("Agent Key:");
                    ui.horizontal(|ui| {
                        let key_w = (ui.available_width() - 40.0).max(140.0);
                        ui.add_enabled(
                            !busy,
                            egui::TextEdit::singleline(&mut self.install_agent_key)
                                .password(!self.install_show_key)
                                .hint_text("Enter Agent Key...")
                                .desired_width(key_w),
                        );
                        if ui
                            .button(if self.install_show_key { "🙈" } else { "👁" })
                            .on_hover_text("Show / hide Agent Key")
                            .clicked()
                        {
                            self.install_show_key = !self.install_show_key;
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("🔌 Test Connection").min_size(egui::vec2(155.0, 28.0)),
                    )
                    .clicked()
                {
                    self.busy_label = Some("Testing HTTPS connection to ITMS server...".to_string());
                    self.feedback_msg.clear();
                    spawn_test_connection(
                        ctx.clone(),
                        self.tx.clone(),
                        self.install_server_url.clone(),
                        self.install_agent_key.clone(),
                    );
                }
                ui.label(
                    egui::RichText::new("Auto-normalized to /network/api/telemetry/push/")
                        .small()
                        .weak(),
                );
            });
        });

        ui.add_space(8.0);

        // 3. Optional RustDesk checkbox + 4. Install Actions
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.add_enabled(
                !busy,
                egui::Checkbox::new(
                    &mut self.install_rustdesk_checked,
                    "Also install & configure RustDesk Client",
                ),
            );
            ui.add_space(10.0);

            let btn_w = ((ui.available_width() - 10.0) / 2.0).max(200.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("🚀 Install Online (Download from Server)")
                            .min_size(egui::vec2(btn_w, 38.0)),
                    )
                    .clicked()
                {
                    self.busy_label = Some(
                        "Downloading agent, verifying SHA-256 & installing ITMSAgentService..."
                            .to_string(),
                    );
                    self.feedback_msg.clear();
                    spawn_install_online(
                        ctx.clone(),
                        self.tx.clone(),
                        self.install_server_url.clone(),
                        self.install_agent_key.clone(),
                        self.install_rustdesk_checked,
                    );
                }

                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("📂 Install Offline (Select Local .exe)")
                            .min_size(egui::vec2(btn_w, 38.0)),
                    )
                    .clicked()
                {
                    if let Some(selected_exe) = rfd::FileDialog::new()
                        .set_title("Select itms-agents-daemon.exe")
                        .add_filter("Windows Executable", &["exe"])
                        .pick_file()
                    {
                        self.busy_label = Some(
                            "Copying local binary & registering ITMSAgentService...".to_string(),
                        );
                        self.feedback_msg.clear();
                        spawn_install_offline(
                            ctx.clone(),
                            self.tx.clone(),
                            selected_exe,
                            self.install_server_url.clone(),
                            self.install_agent_key.clone(),
                            self.install_rustdesk_checked,
                        );
                    }
                }
            });
        });
    }

    // =========================================================================
    // MODE B — ADMIN CONTROL PANEL
    // =========================================================================
    fn render_admin_control(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        if !self.authenticated {
            self.render_login_screen(ctx, ui);
            return;
        }

        let busy = self.is_busy();

        // Top Navigation Tabs + Logout
        ui.horizontal(|ui| {
            if ui
                .selectable_label(self.active_tab == AdminTab::Control, "📊 Control & Status")
                .clicked()
            {
                self.active_tab = AdminTab::Control;
            }
            if ui
                .selectable_label(self.active_tab == AdminTab::Settings, "⚙ Settings")
                .clicked()
            {
                self.active_tab = AdminTab::Settings;
                if !self.settings_loaded {
                    self.load_settings_from_disk();
                }
            }
            if ui
                .selectable_label(self.active_tab == AdminTab::Logs, "📜 Logs & Diagnostics")
                .clicked()
            {
                self.active_tab = AdminTab::Logs;
                if !self.logs_loaded && !busy {
                    self.busy_label = Some("Loading latest logs & diagnostics...".to_string());
                    spawn_load_logs(ctx.clone(), self.tx.clone(), DEFAULT_LOG_TAIL_LINES);
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!busy, egui::Button::new("🔒 Logout")).clicked() {
                    self.authenticated = false;
                    self.active_password.clear();
                    self.confirm_uninstall = false;
                    self.feedback_msg.clear();
                }
            });
        });

        ui.separator();
        ui.add_space(4.0);

        match self.active_tab {
            AdminTab::Control => self.render_tab_control(ctx, ui),
            AdminTab::Settings => self.render_tab_settings(ctx, ui),
            AdminTab::Logs => self.render_tab_logs(ctx, ui),
        }
    }

    fn render_login_screen(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();
        ui.add_space(12.0);
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.heading("🔐 Tamper Protection Login");
            ui.add_space(4.0);
            ui.label("Enter the Tamper Protection Password (verified against ITMSAgentService via Named Pipe IPC):");
            ui.add_space(8.0);

            let mut submit_now = false;
            ui.horizontal(|ui| {
                let input_w = (ui.available_width() - 40.0).max(160.0);
                let resp = ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut self.password_input)
                        .password(!self.show_password)
                        .hint_text("Tamper Protection Password...")
                        .desired_width(input_w),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit_now = true;
                }
                if ui
                    .button(if self.show_password { "🙈" } else { "👁" })
                    .on_hover_text("Show / hide password")
                    .clicked()
                {
                    self.show_password = !self.show_password;
                }
            });

            ui.add_space(10.0);
            if ui
                .add_enabled(!busy, egui::Button::new("🔓 Open Control Panel").min_size(egui::vec2(180.0, 34.0)))
                .clicked()
            {
                submit_now = true;
            }

            if submit_now && !busy {
                if self.password_input.is_empty() {
                    self.set_feedback(false, "Please enter the Tamper Protection Password first.");
                } else {
                    self.busy_label = Some("Verifying password with ITMSAgentService...".to_string());
                    self.feedback_msg.clear();
                    spawn_login(ctx.clone(), self.tx.clone(), self.password_input.clone());
                }
            }
        });
    }

    // -------------------------------------------------------------------------
    // TAB 1: CONTROL & STATUS
    // -------------------------------------------------------------------------
    fn render_tab_control(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();

        // Status Card
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("📊 Real-Time Endpoint Status");
                if self.offline_mode {
                    ui.label(
                        egui::RichText::new("(Offline Maintenance)")
                            .small()
                            .color(egui::Color32::from_rgb(245, 158, 11)),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("🔄 Refresh"))
                        .clicked()
                    {
                        self.busy_label = Some("Refreshing endpoint status...".to_string());
                        spawn_refresh_status(
                            ctx.clone(),
                            self.tx.clone(),
                            self.active_password.clone(),
                        );
                    }
                });
            });
            ui.separator();

            egui::Grid::new("control_status_grid")
                .num_columns(2)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    ui.label("Agent Version:");
                    ui.strong(&self.status.version);
                    ui.end_row();

                    ui.label("Service Status:");
                    let svc_color = if self.status.service_state == "Running" {
                        egui::Color32::from_rgb(34, 197, 94)
                    } else {
                        egui::Color32::from_rgb(239, 68, 68)
                    };
                    ui.colored_label(svc_color, &self.status.service_state);
                    ui.end_row();

                    ui.label("SDDL DACL Lock:");
                    if self.status.sddl_locked {
                        ui.colored_label(
                            egui::Color32::from_rgb(34, 197, 94),
                            "LOCKED (Enterprise)",
                        );
                    } else {
                        ui.colored_label(
                            egui::Color32::from_rgb(245, 158, 11),
                            "UNLOCKED (Maintenance)",
                        );
                    }
                    ui.end_row();

                    ui.label("Watchdog Task:");
                    let wd_text = if self.status.maintenance_mode {
                        "PAUSED (maintenance.lock)"
                    } else if self.status.watchdog_active {
                        "ACTIVE (SYSTEM, 5m + OnStart)"
                    } else {
                        "INACTIVE"
                    };
                    ui.label(wd_text);
                    ui.end_row();

                    ui.label("RustDesk Status & ID:");
                    ui.horizontal(|ui| {
                        if self.rustdesk.installed {
                            let rd_color = if self.rustdesk.service_state == "Running" {
                                egui::Color32::from_rgb(34, 197, 94)
                            } else {
                                egui::Color32::from_rgb(245, 158, 11)
                            };
                            let id_str = self
                                .rustdesk
                                .id
                                .as_deref()
                                .unwrap_or("(ID not available yet)");
                            ui.colored_label(
                                rd_color,
                                format!("{} • ID: {}", self.rustdesk.service_state, id_str),
                            );
                        } else {
                            ui.colored_label(
                                egui::Color32::from_rgb(245, 158, 11),
                                "Not Installed",
                            );
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new("⬇ Install RustDesk").small(),
                                )
                                .clicked()
                            {
                                self.busy_label = Some(
                                    "Downloading & installing RustDesk Client...".to_string(),
                                );
                                self.feedback_msg.clear();
                                spawn_install_rustdesk_contextual(
                                    ctx.clone(),
                                    self.tx.clone(),
                                    self.active_password.clone(),
                                );
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Machine UUID:");
                    ui.monospace(&self.status.machine_uuid);
                    ui.end_row();

                    ui.label("Server URL:");
                    ui.label(&self.status.server_url);
                    ui.end_row();

                    ui.label("Install Path:");
                    ui.small(&self.status.install_path);
                    ui.end_row();
                });
        });

        ui.add_space(8.0);

        // 2x3 Uniform Action Button Grid
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("⚡ Authorized Admin Actions");
            ui.add_space(6.0);

            let btn_w = ((ui.available_width() - 10.0) / 2.0).max(200.0);
            let btn_size = egui::vec2(btn_w, 34.0);

            egui::Grid::new("admin_actions_grid")
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    // Row 1
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new("⏹ Stop Service (Maintenance)").min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label = Some("Stopping service (Maintenance Mode)...".to_string());
                        spawn_ipc_action(
                            ctx.clone(),
                            self.tx.clone(),
                            "stop_maintenance".to_string(),
                            self.active_password.clone(),
                        );
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new("🔄 Restart Service").min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label = Some("Scheduling ITMSAgentService restart...".to_string());
                        spawn_ipc_action(
                            ctx.clone(),
                            self.tx.clone(),
                            "restart".to_string(),
                            self.active_password.clone(),
                        );
                    }
                    ui.end_row();

                    // Row 2
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new("🔒 Start & Re-Lock Protection").min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label = Some("Starting service & re-locking SDDL/Watchdog...".to_string());
                        spawn_ipc_action(
                            ctx.clone(),
                            self.tx.clone(),
                            "start_relock".to_string(),
                            self.active_password.clone(),
                        );
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new("⚡ Force OTA Update Now").min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label = Some("Checking & applying OTA Update...".to_string());
                        spawn_ota_update(
                            ctx.clone(),
                            self.tx.clone(),
                            self.active_password.clone(),
                        );
                    }
                    ui.end_row();

                    // Row 3
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new("📂 Manual Update (.exe)").min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        if let Some(selected_exe) = rfd::FileDialog::new()
                            .set_title("Select new itms-agents-daemon.exe")
                            .add_filter("Windows Executable", &["exe"])
                            .pick_file()
                        {
                            self.busy_label = Some(
                                "Stopping service, creating .bak backup & replacing binary..."
                                    .to_string(),
                            );
                            spawn_manual_update(
                                ctx.clone(),
                                self.tx.clone(),
                                selected_exe,
                                self.active_password.clone(),
                            );
                        }
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                egui::RichText::new("🗑 Authorized Uninstall")
                                    .color(egui::Color32::from_rgb(239, 68, 68)),
                            )
                            .min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = true;
                    }
                    ui.end_row();
                });

            if self.confirm_uninstall {
                ui.add_space(8.0);
                ui.separator();
                ui.colored_label(
                    egui::Color32::from_rgb(239, 68, 68),
                    "Confirm: Remove Watchdog Task, unlock SDDL, stop & delete ITMSAgentService?",
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                egui::RichText::new("Yes, Uninstall Now")
                                    .color(egui::Color32::from_rgb(239, 68, 68)),
                            ),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label = Some("Running Authorized Uninstall...".to_string());
                        spawn_ipc_action(
                            ctx.clone(),
                            self.tx.clone(),
                            "uninstall".to_string(),
                            self.active_password.clone(),
                        );
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_uninstall = false;
                    }
                });
            }
        });
    }

    // -------------------------------------------------------------------------
    // TAB 2: SETTINGS (agent.toml — MULTI-KLIEN)
    // -------------------------------------------------------------------------
    fn render_tab_settings(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();

        // Quick Parse Setup Token
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Quick Parse Setup Token");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let token_w = (ui.available_width() - 108.0).max(160.0);
                ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut self.settings_token_input)
                        .hint_text("Paste Base64 Setup Token to switch server/client...")
                        .desired_width(token_w),
                );
                if ui
                    .add_enabled(!busy, egui::Button::new("Parse Token").min_size(egui::vec2(96.0, 24.0)))
                    .clicked()
                {
                    match parse_setup_token(&self.settings_token_input) {
                        Ok(tok) => {
                            self.settings_server_url =
                                extract_base_url(&tok.url).unwrap_or(tok.url);
                            self.settings_agent_key = tok.agent_key;
                            self.set_feedback(
                                true,
                                "Setup Token parsed. Click 'Save & Restart Service' to apply.",
                            );
                        }
                        Err(e) => self.set_feedback(false, e),
                    }
                }
            });
        });

        ui.add_space(8.0);

        // agent.toml fields
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("⚙ agent.toml Configuration");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("↻ Reload File").small())
                        .clicked()
                    {
                        self.load_settings_from_disk();
                        self.set_feedback(true, "Configuration reloaded from agent.toml.");
                    }
                });
            });
            ui.separator();

            egui::Grid::new("settings_form_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Server URL:");
                    ui.add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut self.settings_server_url)
                            .hint_text("https://itms.yourdomain.com")
                            .desired_width(ui.available_width()),
                    );
                    ui.end_row();

                    ui.label("Agent Key:");
                    ui.horizontal(|ui| {
                        let key_w = (ui.available_width() - 40.0).max(140.0);
                        ui.add_enabled(
                            !busy,
                            egui::TextEdit::singleline(&mut self.settings_agent_key)
                                .password(!self.settings_show_key)
                                .desired_width(key_w),
                        );
                        if ui
                            .button(if self.settings_show_key { "🙈" } else { "👁" })
                            .on_hover_text("Show / hide Agent Key")
                            .clicked()
                        {
                            self.settings_show_key = !self.settings_show_key;
                        }
                    });
                    ui.end_row();

                    ui.label("Flusher Interval (sec):");
                    ui.add_enabled(
                        !busy,
                        egui::DragValue::new(&mut self.settings_flusher_interval)
                            .range(5..=86_400)
                            .suffix(" s"),
                    );
                    ui.end_row();

                    ui.label("Log Level:");
                    ui.add_enabled_ui(!busy, |ui| {
                        egui::ComboBox::from_id_salt("log_level_combo")
                            .selected_text(&self.settings_log_level)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.settings_log_level,
                                    "info".to_string(),
                                    "info",
                                );
                                ui.selectable_value(
                                    &mut self.settings_log_level,
                                    "debug".to_string(),
                                    "debug",
                                );
                                ui.selectable_value(
                                    &mut self.settings_log_level,
                                    "warn".to_string(),
                                    "warn",
                                );
                            });
                    });
                    ui.end_row();
                });

            ui.add_space(12.0);
            let btn_w = ((ui.available_width() - 10.0) / 2.0).max(180.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("🔌 Test Connection").min_size(egui::vec2(btn_w, 34.0)),
                    )
                    .clicked()
                {
                    self.busy_label = Some("Testing HTTPS connection & Agent Key...".to_string());
                    self.feedback_msg.clear();
                    spawn_test_connection(
                        ctx.clone(),
                        self.tx.clone(),
                        self.settings_server_url.clone(),
                        self.settings_agent_key.clone(),
                    );
                }

                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("💾 Save & Restart Service").min_size(egui::vec2(btn_w, 34.0)),
                    )
                    .clicked()
                {
                    let new_settings = AgentTomlSettings {
                        server_url: self.settings_server_url.clone(),
                        agent_key: self.settings_agent_key.clone(),
                        flusher_interval_secs: self.settings_flusher_interval,
                        log_level: self.settings_log_level.clone(),
                    };
                    self.busy_label =
                        Some("Saving agent.toml & restarting service...".to_string());
                    self.feedback_msg.clear();
                    spawn_save_settings_and_restart(
                        ctx.clone(),
                        self.tx.clone(),
                        new_settings,
                        self.active_password.clone(),
                    );
                }
            });
        });
    }

    // -------------------------------------------------------------------------
    // TAB 3: LOGS & DIAGNOSTICS
    // -------------------------------------------------------------------------
    fn render_tab_logs(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();

        // Diagnostics strip
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            egui::Grid::new("diag_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label("SQLite Buffer:");
                    ui.monospace(&self.diag.sqlite_status);
                    ui.end_row();

                    ui.label("Security Cache (security.dat):");
                    ui.monospace(&self.diag.security_dat_status);
                    ui.end_row();

                    ui.label("Maintenance Lock:");
                    ui.label(if self.diag.maintenance_lock_active {
                        "ACTIVE (maintenance.lock)"
                    } else {
                        "Inactive"
                    });
                    ui.end_row();

                    ui.label("Active Log File:");
                    let log_label = self
                        .logs
                        .file_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "(Not found)".to_string());
                    ui.small(log_label);
                    ui.end_row();
                });
        });

        ui.add_space(6.0);

        // 3 Compact Action Buttons
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("🔄 Refresh").min_size(egui::vec2(100.0, 28.0)))
                .clicked()
            {
                self.busy_label = Some("Loading latest logs...".to_string());
                spawn_load_logs(ctx.clone(), self.tx.clone(), DEFAULT_LOG_TAIL_LINES);
            }
            if ui
                .add_enabled(
                    !self.logs.raw_text.is_empty(),
                    egui::Button::new("📋 Copy Logs").min_size(egui::vec2(110.0, 28.0)),
                )
                .clicked()
            {
                ctx.copy_text(self.logs.raw_text.clone());
                self.set_feedback(true, "Logs copied to clipboard.");
            }
            if ui
                .add(egui::Button::new("📁 Open Folder").min_size(egui::vec2(120.0, 28.0)))
                .clicked()
            {
                open_itms_folder();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.logs.entries.is_empty() {
                    ui.small(format!("{} lines", self.logs.entries.len()));
                }
            });
        });

        ui.add_space(6.0);

        // Monospace Log Viewer with auto-scroll to bottom
        let avail_h = (ui.available_height() - 42.0).max(160.0);
        egui::Frame::dark_canvas(ui.style())
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .max_height(avail_h)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.logs.entries.is_empty() {
                            ui.label(
                                egui::RichText::new(&self.logs.note)
                                    .monospace()
                                    .weak(),
                            );
                        } else {
                            for entry in &self.logs.entries {
                                let color = match entry.severity {
                                    LogSeverity::Error => egui::Color32::from_rgb(248, 113, 113),
                                    LogSeverity::Warn => egui::Color32::from_rgb(251, 191, 36),
                                    LogSeverity::Info => egui::Color32::from_rgb(226, 232, 240),
                                };
                                ui.label(
                                    egui::RichText::new(&entry.line)
                                        .monospace()
                                        .size(11.5)
                                        .color(color),
                                );
                            }
                        }
                    });
            });
    }
}

impl eframe::App for ItmsControlApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker_results();

        egui::CentralPanel::default().show(ctx, |ui| {
            // Header
            ui.horizontal(|ui| {
                ui.heading("ITMS Agent Control");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "v{} • All-in-One IT Ops (Administrator)",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .small()
                        .weak(),
                    );
                });
            });
            ui.separator();
            ui.add_space(4.0);

            match self.mode {
                AppMode::FreshInstall => self.render_fresh_install(ctx, ui),
                AppMode::AdminControl => self.render_admin_control(ctx, ui),
            }

            // Busy spinner / feedback footer
            ui.add_space(8.0);
            if let Some(ref label) = self.busy_label {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new(label)
                            .color(egui::Color32::from_rgb(96, 165, 250)),
                    );
                });
            } else if !self.feedback_msg.is_empty() {
                let color = if self.feedback_is_error {
                    egui::Color32::from_rgb(239, 68, 68)
                } else {
                    egui::Color32::from_rgb(34, 197, 94)
                };
                ui.colored_label(color, &self.feedback_msg);
            }
        });
    }
}
