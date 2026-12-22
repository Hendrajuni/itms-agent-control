use crate::branding::{self, APP_VERSION, NAFISTACK_URL};
use crate::config::{
    extract_base_url, format_blocked_exes_input, load_agent_toml, load_policy_toml,
    normalize_windows_update_mode, parse_blocked_exes_input, parse_setup_token,
    resolve_agent_toml_path, AgentTomlSettings, PolicyTomlSettings, WU_MODE_DEFAULT,
    WU_MODE_FULL_BLOCK, WU_MODE_MANAGED_MANUAL,
};
use crate::i18n::{self, t, ControlPrefs, Lang, TextKey};
use crate::ipc::AgentControlStatus;
use crate::logs::{DiagnosticsInfo, LogSeverity, LogsSnapshot};
use crate::system::{
    build_offline_status, detect_install_exe_from_scm, detect_real_os_info,
    detect_rustdesk_status, detect_tray_status, is_service_installed, open_itms_folder,
    open_url_in_browser, OsArchInfo, RustDeskStatus, TrayStatus,
};
use crate::worker::{
    spawn_install_offline, spawn_install_online, spawn_install_rustdesk_contextual,
    spawn_install_tray_contextual, spawn_ipc_action, spawn_load_logs, spawn_login,
    spawn_manual_update, spawn_ota_update, spawn_refresh_status, spawn_save_policy_and_restart,
    spawn_save_settings_and_restart, spawn_start_tray_contextual, spawn_test_connection,
    TaskResult,
};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use std::sync::mpsc::{self, Receiver, Sender};

const DEFAULT_LOG_TAIL_LINES: usize = 100;

// Naficore Desktop Suite palette
const COLOR_NAVY: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A); // #0F172A
const COLOR_SLATE_800: Color32 = Color32::from_rgb(0x1E, 0x29, 0x3B);
const COLOR_SLATE_500: Color32 = Color32::from_rgb(0x64, 0x74, 0x8B);
const COLOR_SLATE_400: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);
const COLOR_SLATE_200: Color32 = Color32::from_rgb(0xE2, 0xE8, 0xF0);
const COLOR_SLATE_100: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
const COLOR_SLATE_50: Color32 = Color32::from_rgb(0xF8, 0xFA, 0xFC);
const COLOR_EMERALD: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81); // #10B981
const COLOR_EMERALD_DARK: Color32 = Color32::from_rgb(0x05, 0x96, 0x69);
const COLOR_AMBER: Color32 = Color32::from_rgb(0xD9, 0x77, 0x06);
const COLOR_RED: Color32 = Color32::from_rgb(0xDC, 0x26, 0x26);
const COLOR_BLUE: Color32 = Color32::from_rgb(0x25, 0x63, 0xEB);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppMode {
    FreshInstall,
    AdminControl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdminTab {
    Control,
    Settings,
    Policy,
    Logs,
}

pub struct ItmsControlApp {
    lang: Lang,
    os_info: OsArchInfo,
    logo_texture: Option<egui::TextureHandle>,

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
    install_tray_checked: bool,

    // Mode B — Auth & Control Panel state
    authenticated: bool,
    offline_mode: bool,
    password_input: String,
    show_password: bool,
    active_password: String,
    status: AgentControlStatus,
    rustdesk: RustDeskStatus,
    tray: TrayStatus,
    confirm_uninstall: bool,

    // Mode B — Tab 2 (Settings) state
    settings_loaded: bool,
    settings_token_input: String,
    settings_server_url: String,
    settings_agent_key: String,
    settings_show_key: bool,
    settings_flusher_interval: u64,
    settings_log_level: String,

    // Mode B — Tab 4 (Policy) state
    policy_loaded: bool,
    policy_enforce_browser: bool,
    policy_block_incognito: bool,
    policy_block_guest_mode: bool,
    policy_block_delete_history: bool,
    policy_block_doh: bool,
    policy_block_extensions: bool,
    policy_history_interval: u64,
    policy_windows_update_mode: String,
    policy_block_driver_updates: bool,
    policy_enforce_user_lockdown: bool,
    policy_blocked_exes_text: String,

    // Mode B — Tab 3 (Logs & Diagnostics) state
    logs_loaded: bool,
    logs: LogsSnapshot,
    diag: DiagnosticsInfo,
}

impl ItmsControlApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_visuals(&cc.egui_ctx);

        let prefs = i18n::load_prefs();
        let lang = prefs.lang;
        let os_info = detect_real_os_info();

        let logo_rgba = branding::render_naficore_logo_rgba(64);
        let logo_img = egui::ColorImage::from_rgba_unmultiplied([64, 64], &logo_rgba);
        let logo_texture = Some(cc.egui_ctx.load_texture(
            "naficore_logo",
            logo_img,
            egui::TextureOptions::LINEAR,
        ));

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
        let tray = detect_tray_status();
        let default_policy = PolicyTomlSettings::default();

        Self {
            lang,
            os_info,
            logo_texture,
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
            install_tray_checked: true,

            authenticated: false,
            offline_mode: false,
            password_input: String::new(),
            show_password: false,
            active_password: String::new(),
            status,
            rustdesk,
            tray,
            confirm_uninstall: false,

            settings_loaded: false,
            settings_token_input: String::new(),
            settings_server_url: String::new(),
            settings_agent_key: String::new(),
            settings_show_key: false,
            settings_flusher_interval: 60,
            settings_log_level: "info".to_string(),

            policy_loaded: false,
            policy_enforce_browser: default_policy.enforce_browser_policy,
            policy_block_incognito: default_policy.block_incognito,
            policy_block_guest_mode: default_policy.block_guest_mode,
            policy_block_delete_history: default_policy.block_delete_history,
            policy_block_doh: default_policy.block_dns_over_https,
            policy_block_extensions: default_policy.block_browser_extensions,
            policy_history_interval: default_policy.browser_history_interval_secs,
            policy_windows_update_mode: default_policy.windows_update_mode,
            policy_block_driver_updates: default_policy.block_driver_updates,
            policy_enforce_user_lockdown: default_policy.enforce_user_lockdown,
            policy_blocked_exes_text: format_blocked_exes_input(
                &default_policy.blocked_portable_exes,
            ),

            logs_loaded: false,
            logs: LogsSnapshot::default(),
            diag: DiagnosticsInfo::default(),
        }
    }

    fn set_language(&mut self, lang: Lang) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        i18n::save_prefs(&ControlPrefs { lang });
    }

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

    fn apply_policy_to_form(&mut self, cfg: PolicyTomlSettings) {
        self.policy_enforce_browser = cfg.enforce_browser_policy;
        self.policy_block_incognito = cfg.block_incognito;
        self.policy_block_guest_mode = cfg.block_guest_mode;
        self.policy_block_delete_history = cfg.block_delete_history;
        self.policy_block_doh = cfg.block_dns_over_https;
        self.policy_block_extensions = cfg.block_browser_extensions;
        self.policy_history_interval = cfg.browser_history_interval_secs.clamp(10, 86_400);
        self.policy_windows_update_mode =
            normalize_windows_update_mode(&cfg.windows_update_mode).to_string();
        self.policy_block_driver_updates = cfg.block_driver_updates;
        self.policy_enforce_user_lockdown = cfg.enforce_user_lockdown;
        self.policy_blocked_exes_text = format_blocked_exes_input(&cfg.blocked_portable_exes);
    }

    fn load_policy_from_disk(&mut self) {
        let exe_opt = detect_install_exe_from_scm();
        let toml_path = resolve_agent_toml_path(exe_opt.as_deref());
        match load_policy_toml(&toml_path) {
            Ok(cfg) => {
                self.apply_policy_to_form(cfg);
                self.policy_loaded = true;
            }
            Err(e) => {
                self.policy_loaded = true;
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
                        self.tray = detect_tray_status();
                        self.settings_loaded = false;
                        self.policy_loaded = false;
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
                    tray,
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
                        if let Some(tr) = tray {
                            self.tray = tr;
                        }
                        self.active_tab = AdminTab::Control;
                    }
                }
                TaskResult::StatusRefreshed {
                    status,
                    rustdesk,
                    tray,
                    offline_mode,
                    message,
                } => {
                    self.status = status;
                    self.rustdesk = rustdesk;
                    self.tray = tray;
                    self.offline_mode = offline_mode;
                    self.set_feedback(true, message);
                }
                TaskResult::ActionDone {
                    ok,
                    message,
                    status,
                    rustdesk,
                    tray,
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
                    if let Some(tr) = tray {
                        self.tray = tr;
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
                TaskResult::TrayInstallDone { ok, message, tray } => {
                    self.tray = tray;
                    self.set_feedback(ok, message);
                }
                TaskResult::SettingsSaved { ok, message } => {
                    self.set_feedback(ok, message);
                }
                TaskResult::PolicySaved { ok, message } => {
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
    // HEADER & FOOTER (NAFICORE DESKTOP SUITE)
    // =========================================================================
    fn render_header(&mut self, ui: &mut egui::Ui) {
        let busy = self.is_busy();
        egui::Frame::NONE
            .fill(COLOR_NAVY)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.logo_texture {
                        ui.add(egui::Image::new((tex.id(), Vec2::splat(34.0))));
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} v{}",
                                t(self.lang, TextKey::AppTitle),
                                APP_VERSION
                            ))
                            .strong()
                            .size(15.5)
                            .color(COLOR_SLATE_50),
                        );
                        ui.label(
                            RichText::new(t(self.lang, TextKey::AppSubtitle))
                                .size(11.5)
                                .color(COLOR_SLATE_400),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Logout button (Mode B authenticated)
                        if self.mode == AppMode::AdminControl && self.authenticated {
                            let logout_btn = egui::Button::new(
                                RichText::new(t(self.lang, TextKey::LogoutBtn))
                                    .size(11.5)
                                    .strong()
                                    .color(COLOR_SLATE_50),
                            )
                            .fill(COLOR_SLATE_800)
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x33, 0x41, 0x55)))
                            .corner_radius(CornerRadius::same(5));
                            if ui.add_enabled(!busy, logout_btn).clicked() {
                                self.authenticated = false;
                                self.active_password.clear();
                                self.confirm_uninstall = false;
                                self.feedback_msg.clear();
                            }
                            ui.add_space(6.0);
                        }

                        // Language toggle: ID | EN
                        let en_active = self.lang == Lang::En;
                        let en_btn = egui::Button::new(
                            RichText::new("EN")
                                .size(11.5)
                                .strong()
                                .color(if en_active {
                                    COLOR_NAVY
                                } else {
                                    Color32::from_rgb(0xCB, 0xD5, 0xE1)
                                }),
                        )
                        .fill(if en_active {
                            COLOR_EMERALD
                        } else {
                            COLOR_SLATE_800
                        })
                        .corner_radius(CornerRadius::same(5));
                        if ui.add(en_btn).clicked() {
                            self.set_language(Lang::En);
                        }

                        let id_active = self.lang == Lang::Id;
                        let id_btn = egui::Button::new(
                            RichText::new("ID")
                                .size(11.5)
                                .strong()
                                .color(if id_active {
                                    COLOR_NAVY
                                } else {
                                    Color32::from_rgb(0xCB, 0xD5, 0xE1)
                                }),
                        )
                        .fill(if id_active {
                            COLOR_EMERALD
                        } else {
                            COLOR_SLATE_800
                        })
                        .corner_radius(CornerRadius::same(5));
                        if ui.add(id_btn).clicked() {
                            self.set_language(Lang::Id);
                        }
                    });
                });
            });
    }

    fn render_footer(&self, ui: &mut egui::Ui) {
        egui::Frame::NONE
            .fill(COLOR_SLATE_100)
            .stroke(Stroke::new(1.0_f32, COLOR_SLATE_200))
            .inner_margin(egui::Margin::symmetric(14, 7))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let link = ui
                        .add(
                            egui::Label::new(
                                RichText::new(t(self.lang, TextKey::FooterPoweredBy))
                                    .size(11.5)
                                    .color(Color32::from_rgb(0x47, 0x55, 0x69)),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(NAFISTACK_URL);
                    if link.clicked() {
                        open_url_in_browser(NAFISTACK_URL);
                    }
                });
            });
    }

    // =========================================================================
    // MODE A — FRESH INSTALL WIZARD
    // =========================================================================
    fn render_fresh_install(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("✨ {}", t(self.lang, TextKey::ModeATitle)))
                    .strong()
                    .size(14.0)
                    .color(COLOR_NAVY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(t(self.lang, TextKey::ModeAServiceNotInstalled))
                        .small()
                        .strong()
                        .color(COLOR_AMBER),
                );
            });
        });
        ui.add_space(6.0);

        // Target OS & Architecture Info Banner
        egui::Frame::NONE
            .fill(Color32::from_rgb(0xEC, 0xFD, 0xF5))
            .stroke(Stroke::new(1.0_f32, COLOR_EMERALD))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("💻 {}:", t(self.lang, TextKey::TargetOsLabel)))
                            .strong()
                            .size(12.5)
                            .color(Color32::from_rgb(0x06, 0x5F, 0x46)),
                    );
                    ui.label(
                        RichText::new(self.os_info.formatted())
                            .strong()
                            .size(12.5)
                            .color(COLOR_NAVY),
                    );
                });
            });

        ui.add_space(8.0);

        // 1. Quick Setup Token
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(t(self.lang, TextKey::Step1Title))
                    .strong()
                    .color(COLOR_NAVY),
            );
            ui.label(
                RichText::new(t(self.lang, TextKey::Step1Hint))
                    .small()
                    .color(COLOR_SLATE_500),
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
                    .add_enabled(
                        !busy,
                        egui::Button::new(t(self.lang, TextKey::ParseTokenBtn))
                            .min_size(Vec2::new(96.0, 24.0)),
                    )
                    .clicked()
                {
                    match parse_setup_token(&self.install_token_input) {
                        Ok(tok) => {
                            self.install_server_url =
                                extract_base_url(&tok.url).unwrap_or(tok.url);
                            self.install_agent_key = tok.agent_key;
                            self.set_feedback(true, t(self.lang, TextKey::TokenParsedMsg));
                        }
                        Err(e) => self.set_feedback(false, e),
                    }
                }
            });
        });

        ui.add_space(8.0);

        // 2. Manual Server Config + Test Connection
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(t(self.lang, TextKey::Step2Title))
                    .strong()
                    .color(COLOR_NAVY),
            );
            ui.add_space(6.0);

            egui::Grid::new("install_form_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(t(self.lang, TextKey::ServerBaseUrlLabel));
                    ui.add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut self.install_server_url)
                            .hint_text("https://itms.yourdomain.com")
                            .desired_width(ui.available_width()),
                    );
                    ui.end_row();

                    ui.label(t(self.lang, TextKey::AgentKeyLabel));
                    ui.horizontal(|ui| {
                        let key_w = (ui.available_width() - 40.0).max(140.0);
                        ui.add_enabled(
                            !busy,
                            egui::TextEdit::singleline(&mut self.install_agent_key)
                                .password(!self.install_show_key)
                                .hint_text(t(self.lang, TextKey::AgentKeyPlaceholder))
                                .desired_width(key_w),
                        );
                        if ui
                            .button(if self.install_show_key { "🙈" } else { "👁" })
                            .on_hover_text(t(self.lang, TextKey::ShowHideKeyTooltip))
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
                        egui::Button::new(t(self.lang, TextKey::TestConnectionBtn))
                            .min_size(Vec2::new(150.0, 28.0)),
                    )
                    .clicked()
                {
                    self.busy_label = Some(t(self.lang, TextKey::BusyTestingConn).to_string());
                    self.feedback_msg.clear();
                    spawn_test_connection(
                        ctx.clone(),
                        self.tx.clone(),
                        self.install_server_url.clone(),
                        self.install_agent_key.clone(),
                        self.os_info.os_arch_api().to_string(),
                    );
                }
                ui.label(
                    RichText::new(t(self.lang, TextKey::AutoNormalizedHint))
                        .small()
                        .color(COLOR_SLATE_500),
                );
            });
        });

        ui.add_space(8.0);

        // 3. Optional RustDesk + Agent Tray checkboxes & Install Actions
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.add_enabled(
                !busy,
                egui::Checkbox::new(
                    &mut self.install_rustdesk_checked,
                    t(self.lang, TextKey::CheckboxInstallRustDesk),
                ),
            );
            ui.add_space(4.0);
            ui.add_enabled(
                !busy,
                egui::Checkbox::new(
                    &mut self.install_tray_checked,
                    t(self.lang, TextKey::CheckboxInstallTray),
                ),
            );
            ui.add_space(10.0);

            let btn_w = ((ui.available_width() - 10.0) / 2.0).max(200.0);
            ui.horizontal(|ui| {
                let online_btn = egui::Button::new(
                    RichText::new(t(self.lang, TextKey::InstallOnlineBtn))
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(if !busy {
                    COLOR_EMERALD
                } else {
                    COLOR_SLATE_400
                })
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(btn_w, 38.0));

                if ui.add_enabled(!busy, online_btn).clicked() {
                    self.busy_label = Some(t(self.lang, TextKey::BusyInstallOnline).to_string());
                    self.feedback_msg.clear();
                    spawn_install_online(
                        ctx.clone(),
                        self.tx.clone(),
                        self.install_server_url.clone(),
                        self.install_agent_key.clone(),
                        self.os_info.os_arch_api().to_string(),
                        self.os_info.is_64bit,
                        self.install_rustdesk_checked,
                        self.install_tray_checked,
                    );
                }

                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(t(self.lang, TextKey::InstallOfflineBtn))
                            .min_size(Vec2::new(btn_w, 38.0)),
                    )
                    .clicked()
                {
                    if let Some(selected_exe) = rfd::FileDialog::new()
                        .set_title(t(self.lang, TextKey::SelectDaemonExeTitle))
                        .add_filter("Windows Executable", &["exe"])
                        .pick_file()
                    {
                        self.busy_label =
                            Some(t(self.lang, TextKey::BusyInstallOffline).to_string());
                        self.feedback_msg.clear();
                        spawn_install_offline(
                            ctx.clone(),
                            self.tx.clone(),
                            selected_exe,
                            self.install_server_url.clone(),
                            self.install_agent_key.clone(),
                            self.os_info.os_arch_api().to_string(),
                            self.os_info.is_64bit,
                            self.install_rustdesk_checked,
                            self.install_tray_checked,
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

        // Top Navigation Tabs (Navy #0F172A active accent)
        ui.horizontal(|ui| {
            let tabs = [
                (AdminTab::Control, t(self.lang, TextKey::TabControl)),
                (AdminTab::Settings, t(self.lang, TextKey::TabSettings)),
                (AdminTab::Policy, t(self.lang, TextKey::TabPolicy)),
                (AdminTab::Logs, t(self.lang, TextKey::TabLogs)),
            ];
            for (tab, label) in tabs {
                let active = self.active_tab == tab;
                let btn = egui::Button::new(
                    RichText::new(label)
                        .strong()
                        .size(12.5)
                        .color(if active { Color32::WHITE } else { COLOR_NAVY }),
                )
                .fill(if active { COLOR_NAVY } else { COLOR_SLATE_100 })
                .stroke(Stroke::new(
                    1.0_f32,
                    if active { COLOR_NAVY } else { COLOR_SLATE_200 },
                ))
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(112.0, 30.0));

                if ui.add(btn).clicked() {
                    self.active_tab = tab;
                    if tab == AdminTab::Settings && !self.settings_loaded {
                        self.load_settings_from_disk();
                    }
                    if tab == AdminTab::Policy && !self.policy_loaded {
                        self.load_policy_from_disk();
                    }
                    if tab == AdminTab::Logs && !self.logs_loaded && !busy {
                        self.busy_label = Some(t(self.lang, TextKey::BusyLoadingLogs).to_string());
                        spawn_load_logs(ctx.clone(), self.tx.clone(), DEFAULT_LOG_TAIL_LINES);
                    }
                }
            }
        });

        ui.add_space(8.0);

        match self.active_tab {
            AdminTab::Control => self.render_tab_control(ctx, ui),
            AdminTab::Settings => self.render_tab_settings(ctx, ui),
            AdminTab::Policy => self.render_tab_policy(ctx, ui),
            AdminTab::Logs => self.render_tab_logs(ctx, ui),
        }
    }

    fn render_login_screen(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();
        ui.add_space(12.0);
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(t(self.lang, TextKey::LoginTitle))
                    .strong()
                    .size(16.0)
                    .color(COLOR_NAVY),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(t(self.lang, TextKey::LoginDesc))
                    .size(12.5)
                    .color(COLOR_SLATE_500),
            );
            ui.add_space(10.0);

            let mut submit_now = false;
            ui.horizontal(|ui| {
                let input_w = (ui.available_width() - 40.0).max(160.0);
                let resp = ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut self.password_input)
                        .password(!self.show_password)
                        .hint_text(t(self.lang, TextKey::LoginPasswordPlaceholder))
                        .desired_width(input_w),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit_now = true;
                }
                if ui
                    .button(if self.show_password { "🙈" } else { "👁" })
                    .on_hover_text(t(self.lang, TextKey::ShowHidePasswordTooltip))
                    .clicked()
                {
                    self.show_password = !self.show_password;
                }
            });

            ui.add_space(12.0);
            let login_btn = egui::Button::new(
                RichText::new(t(self.lang, TextKey::LoginSubmitBtn))
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(COLOR_NAVY)
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(190.0, 36.0));
            if ui.add_enabled(!busy, login_btn).clicked() {
                submit_now = true;
            }

            if submit_now && !busy {
                if self.password_input.is_empty() {
                    self.set_feedback(false, t(self.lang, TextKey::LoginPasswordEmpty));
                } else {
                    self.busy_label =
                        Some(t(self.lang, TextKey::BusyVerifyingPassword).to_string());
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
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(self.lang, TextKey::StatusCardTitle))
                        .strong()
                        .size(13.5)
                        .color(COLOR_NAVY),
                );
                if self.offline_mode {
                    ui.label(
                        RichText::new(t(self.lang, TextKey::OfflineMaintenanceTag))
                            .small()
                            .strong()
                            .color(COLOR_AMBER),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new(t(self.lang, TextKey::RefreshBtn)))
                        .clicked()
                    {
                        self.busy_label =
                            Some(t(self.lang, TextKey::BusyRefreshingStatus).to_string());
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
                    ui.label(
                        RichText::new(t(self.lang, TextKey::OsArchLabel)).color(COLOR_SLATE_500),
                    );
                    ui.strong(self.os_info.formatted());
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::AgentVersionLabel))
                            .color(COLOR_SLATE_500),
                    );
                    ui.strong(self.status.formatted_version_with_arch());
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::ServiceStatusLabel))
                            .color(COLOR_SLATE_500),
                    );
                    let svc_color = if self.status.service_state == "Running" {
                        COLOR_EMERALD_DARK
                    } else {
                        COLOR_RED
                    };
                    ui.label(RichText::new(&self.status.service_state).strong().color(svc_color));
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::SddlLockLabel)).color(COLOR_SLATE_500),
                    );
                    if self.status.sddl_locked {
                        ui.label(
                            RichText::new(t(self.lang, TextKey::SddlLockedValue))
                                .strong()
                                .color(COLOR_EMERALD_DARK),
                        );
                    } else {
                        ui.label(
                            RichText::new(t(self.lang, TextKey::SddlUnlockedValue))
                                .strong()
                                .color(COLOR_AMBER),
                        );
                    }
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::WatchdogTaskLabel))
                            .color(COLOR_SLATE_500),
                    );
                    let wd_text = if self.status.maintenance_mode {
                        t(self.lang, TextKey::WatchdogPausedValue)
                    } else if self.status.watchdog_active {
                        t(self.lang, TextKey::WatchdogActiveValue)
                    } else {
                        t(self.lang, TextKey::WatchdogInactiveValue)
                    };
                    ui.label(wd_text);
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::RustDeskStatusLabel))
                            .color(COLOR_SLATE_500),
                    );
                    ui.horizontal(|ui| {
                        if self.rustdesk.installed {
                            let rd_color = if self.rustdesk.service_state == "Running" {
                                COLOR_EMERALD_DARK
                            } else {
                                COLOR_AMBER
                            };
                            let id_str = self
                                .rustdesk
                                .id
                                .as_deref()
                                .unwrap_or(t(self.lang, TextKey::RustDeskIdUnavailable));
                            ui.label(
                                RichText::new(format!(
                                    "{} • ID: {}",
                                    self.rustdesk.service_state, id_str
                                ))
                                .strong()
                                .color(rd_color),
                            );
                        } else {
                            ui.label(
                                RichText::new(t(self.lang, TextKey::NotInstalledLabel))
                                    .strong()
                                    .color(COLOR_AMBER),
                            );
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(t(self.lang, TextKey::InstallRustDeskBtn))
                                        .small(),
                                )
                                .clicked()
                            {
                                self.busy_label = Some(
                                    t(self.lang, TextKey::BusyInstallingRustDesk).to_string(),
                                );
                                self.feedback_msg.clear();
                                spawn_install_rustdesk_contextual(
                                    ctx.clone(),
                                    self.tx.clone(),
                                    self.active_password.clone(),
                                    self.os_info.os_arch_api().to_string(),
                                );
                            }
                        }
                    });
                    ui.end_row();

                    // Agent Tray Helper status row
                    ui.label(
                        RichText::new(t(self.lang, TextKey::TrayHelperLabel))
                            .color(COLOR_SLATE_500),
                    );
                    ui.horizontal(|ui| {
                        if self.tray.running {
                            ui.label(
                                RichText::new(t(self.lang, TextKey::TrayRunningValue))
                                    .strong()
                                    .color(COLOR_EMERALD_DARK),
                            );
                        } else if self.tray.installed {
                            ui.label(
                                RichText::new(t(self.lang, TextKey::TrayStoppedValue))
                                    .strong()
                                    .color(COLOR_AMBER),
                            );
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(t(self.lang, TextKey::StartTrayBtn)).small(),
                                )
                                .clicked()
                            {
                                self.busy_label =
                                    Some(t(self.lang, TextKey::BusyStartingTray).to_string());
                                self.feedback_msg.clear();
                                spawn_start_tray_contextual(ctx.clone(), self.tx.clone());
                            }
                        } else {
                            ui.label(
                                RichText::new(t(self.lang, TextKey::NotInstalledLabel))
                                    .strong()
                                    .color(COLOR_AMBER),
                            );
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(t(self.lang, TextKey::InstallTrayBtn))
                                        .small(),
                                )
                                .clicked()
                            {
                                self.busy_label =
                                    Some(t(self.lang, TextKey::BusyInstallingTray).to_string());
                                self.feedback_msg.clear();
                                spawn_install_tray_contextual(
                                    ctx.clone(),
                                    self.tx.clone(),
                                    self.os_info.is_64bit,
                                );
                            }
                        }
                    });
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::MachineUuidLabel))
                            .color(COLOR_SLATE_500),
                    );
                    ui.monospace(&self.status.machine_uuid);
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::ServerUrlLabel)).color(COLOR_SLATE_500),
                    );
                    ui.label(&self.status.server_url);
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::InstallPathLabel))
                            .color(COLOR_SLATE_500),
                    );
                    ui.small(&self.status.install_path);
                    ui.end_row();
                });
        });

        ui.add_space(8.0);

        // 2x3 Uniform Action Button Grid
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(t(self.lang, TextKey::AdminActionsTitle))
                    .strong()
                    .size(13.5)
                    .color(COLOR_NAVY),
            );
            ui.add_space(6.0);

            let btn_w = ((ui.available_width() - 10.0) / 2.0).max(200.0);
            let btn_size = Vec2::new(btn_w, 34.0);

            egui::Grid::new("admin_actions_grid")
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    // Row 1
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(t(self.lang, TextKey::ActionStopMaintenance))
                                .min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label =
                            Some(t(self.lang, TextKey::BusyStoppingService).to_string());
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
                            egui::Button::new(t(self.lang, TextKey::ActionRestartService))
                                .min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label =
                            Some(t(self.lang, TextKey::BusyRestartingService).to_string());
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
                            egui::Button::new(t(self.lang, TextKey::ActionStartRelock))
                                .min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label = Some(t(self.lang, TextKey::BusyStartRelock).to_string());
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
                            egui::Button::new(t(self.lang, TextKey::ActionForceOta))
                                .min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        self.busy_label = Some(t(self.lang, TextKey::BusyOtaUpdate).to_string());
                        spawn_ota_update(
                            ctx.clone(),
                            self.tx.clone(),
                            self.active_password.clone(),
                            self.os_info.os_arch_api().to_string(),
                        );
                    }
                    ui.end_row();

                    // Row 3
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(t(self.lang, TextKey::ActionManualUpdate))
                                .min_size(btn_size),
                        )
                        .clicked()
                    {
                        self.confirm_uninstall = false;
                        if let Some(selected_exe) = rfd::FileDialog::new()
                            .set_title(t(self.lang, TextKey::SelectNewDaemonExeTitle))
                            .add_filter("Windows Executable", &["exe"])
                            .pick_file()
                        {
                            self.busy_label =
                                Some(t(self.lang, TextKey::BusyManualUpdate).to_string());
                            spawn_manual_update(
                                ctx.clone(),
                                self.tx.clone(),
                                selected_exe,
                                self.active_password.clone(),
                            );
                        }
                    }

                    let uninstall_btn = egui::Button::new(
                        RichText::new(t(self.lang, TextKey::ActionAuthorizedUninstall))
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(if !busy { COLOR_RED } else { COLOR_SLATE_400 })
                    .corner_radius(CornerRadius::same(6))
                    .min_size(btn_size);

                    if ui.add_enabled(!busy, uninstall_btn).clicked() {
                        self.confirm_uninstall = true;
                    }
                    ui.end_row();
                });

            if self.confirm_uninstall {
                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    RichText::new(t(self.lang, TextKey::UninstallConfirmPrompt))
                        .strong()
                        .color(COLOR_RED),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let yes_btn = egui::Button::new(
                        RichText::new(t(self.lang, TextKey::UninstallConfirmYes))
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(COLOR_RED);
                    if ui.add_enabled(!busy, yes_btn).clicked() {
                        self.confirm_uninstall = false;
                        self.busy_label = Some(t(self.lang, TextKey::BusyUninstalling).to_string());
                        spawn_ipc_action(
                            ctx.clone(),
                            self.tx.clone(),
                            "uninstall".to_string(),
                            self.active_password.clone(),
                        );
                    }
                    if ui.button(t(self.lang, TextKey::CancelBtn)).clicked() {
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
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(t(self.lang, TextKey::SettingsQuickTokenTitle))
                    .strong()
                    .color(COLOR_NAVY),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let token_w = (ui.available_width() - 108.0).max(160.0);
                ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut self.settings_token_input)
                        .hint_text(t(self.lang, TextKey::SettingsQuickTokenPlaceholder))
                        .desired_width(token_w),
                );
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(t(self.lang, TextKey::ParseTokenBtn))
                            .min_size(Vec2::new(96.0, 24.0)),
                    )
                    .clicked()
                {
                    match parse_setup_token(&self.settings_token_input) {
                        Ok(tok) => {
                            self.settings_server_url =
                                extract_base_url(&tok.url).unwrap_or(tok.url);
                            self.settings_agent_key = tok.agent_key;
                            self.set_feedback(true, t(self.lang, TextKey::SettingsTokenParsedMsg));
                        }
                        Err(e) => self.set_feedback(false, e),
                    }
                }
            });
        });

        ui.add_space(8.0);

        // agent.toml fields
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(self.lang, TextKey::SettingsConfigTitle))
                        .strong()
                        .color(COLOR_NAVY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(t(self.lang, TextKey::ReloadFileBtn)).small(),
                        )
                        .clicked()
                    {
                        self.load_settings_from_disk();
                        self.set_feedback(true, t(self.lang, TextKey::SettingsReloadedMsg));
                    }
                });
            });
            ui.separator();

            egui::Grid::new("settings_form_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(t(self.lang, TextKey::ServerUrlLabel));
                    ui.add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut self.settings_server_url)
                            .hint_text("https://itms.yourdomain.com")
                            .desired_width(ui.available_width()),
                    );
                    ui.end_row();

                    ui.label(t(self.lang, TextKey::AgentKeyLabel));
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
                            .on_hover_text(t(self.lang, TextKey::ShowHideKeyTooltip))
                            .clicked()
                        {
                            self.settings_show_key = !self.settings_show_key;
                        }
                    });
                    ui.end_row();

                    ui.label(t(self.lang, TextKey::FlusherIntervalLabel));
                    ui.add_enabled(
                        !busy,
                        egui::DragValue::new(&mut self.settings_flusher_interval)
                            .range(5..=86_400)
                            .suffix(" s"),
                    );
                    ui.end_row();

                    ui.label(t(self.lang, TextKey::LogLevelLabel));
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
                        egui::Button::new(t(self.lang, TextKey::TestConnectionBtn))
                            .min_size(Vec2::new(btn_w, 34.0)),
                    )
                    .clicked()
                {
                    self.busy_label = Some(t(self.lang, TextKey::BusyTestingConn).to_string());
                    self.feedback_msg.clear();
                    spawn_test_connection(
                        ctx.clone(),
                        self.tx.clone(),
                        self.settings_server_url.clone(),
                        self.settings_agent_key.clone(),
                        self.os_info.os_arch_api().to_string(),
                    );
                }

                let save_btn = egui::Button::new(
                    RichText::new(t(self.lang, TextKey::SaveAndRestartBtn))
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(if !busy { COLOR_EMERALD } else { COLOR_SLATE_400 })
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(btn_w, 34.0));

                if ui.add_enabled(!busy, save_btn).clicked() {
                    let new_settings = AgentTomlSettings {
                        server_url: self.settings_server_url.clone(),
                        agent_key: self.settings_agent_key.clone(),
                        flusher_interval_secs: self.settings_flusher_interval,
                        log_level: self.settings_log_level.clone(),
                    };
                    self.busy_label = Some(t(self.lang, TextKey::BusySavingSettings).to_string());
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
    // TAB 4: POLICY ([policy] — ENDPOINT RULES)
    // -------------------------------------------------------------------------
    fn render_tab_policy(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();

        // Card 1: Enterprise Browser Policy
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(self.lang, TextKey::PolicyBrowserGroupTitle))
                        .strong()
                        .color(COLOR_NAVY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(t(self.lang, TextKey::ReloadFileBtn)).small(),
                        )
                        .clicked()
                    {
                        self.load_policy_from_disk();
                        self.set_feedback(true, t(self.lang, TextKey::PolicyReloadedMsg));
                    }
                });
            });
            ui.separator();

            ui.add_enabled(
                !busy,
                egui::Checkbox::new(
                    &mut self.policy_enforce_browser,
                    RichText::new(t(self.lang, TextKey::PolicyEnforceBrowserLabel)).strong(),
                ),
            );
            ui.label(
                RichText::new(t(self.lang, TextKey::PolicyEnforceBrowserHint))
                    .small()
                    .color(COLOR_SLATE_500),
            );
            ui.add_space(6.0);

            let sub_enabled = !busy && self.policy_enforce_browser;
            ui.indent("browser_policy_subrules", |ui| {
                ui.add_enabled(
                    sub_enabled,
                    egui::Checkbox::new(
                        &mut self.policy_block_incognito,
                        t(self.lang, TextKey::PolicyBlockIncognitoLabel),
                    ),
                );
                ui.add_enabled(
                    sub_enabled,
                    egui::Checkbox::new(
                        &mut self.policy_block_guest_mode,
                        t(self.lang, TextKey::PolicyBlockGuestModeLabel),
                    ),
                );
                ui.add_enabled(
                    sub_enabled,
                    egui::Checkbox::new(
                        &mut self.policy_block_delete_history,
                        t(self.lang, TextKey::PolicyBlockDeleteHistoryLabel),
                    ),
                );
                ui.add_enabled(
                    sub_enabled,
                    egui::Checkbox::new(
                        &mut self.policy_block_doh,
                        t(self.lang, TextKey::PolicyBlockDohLabel),
                    ),
                );
                ui.add_enabled(
                    sub_enabled,
                    egui::Checkbox::new(
                        &mut self.policy_block_extensions,
                        t(self.lang, TextKey::PolicyBlockExtensionsLabel),
                    ),
                );
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t(self.lang, TextKey::PolicyHistoryIntervalLabel));
                ui.add_enabled(
                    !busy,
                    egui::DragValue::new(&mut self.policy_history_interval)
                        .range(10..=86_400)
                        .suffix(" s"),
                );
            });
        });

        ui.add_space(8.0);

        // Card 2: Windows Update Control (Sledgehammer / WUMT Mode)
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(t(self.lang, TextKey::PolicyWuGroupTitle))
                    .strong()
                    .color(COLOR_NAVY),
            );
            ui.separator();

            ui.label(
                RichText::new(t(self.lang, TextKey::PolicyWuGroupHint))
                    .small()
                    .color(COLOR_SLATE_500),
            );
            ui.add_space(6.0);

            ui.add_enabled_ui(!busy, |ui| {
                ui.radio_value(
                    &mut self.policy_windows_update_mode,
                    WU_MODE_DEFAULT.to_string(),
                    RichText::new(t(self.lang, TextKey::PolicyWuModeDefaultLabel)).strong(),
                );
                ui.indent("wu_mode_default_hint", |ui| {
                    ui.label(
                        RichText::new(t(self.lang, TextKey::PolicyWuModeDefaultHint))
                            .small()
                            .color(COLOR_SLATE_500),
                    );
                });
                ui.add_space(3.0);

                ui.radio_value(
                    &mut self.policy_windows_update_mode,
                    WU_MODE_MANAGED_MANUAL.to_string(),
                    RichText::new(t(self.lang, TextKey::PolicyWuModeManualLabel)).strong(),
                );
                ui.indent("wu_mode_manual_hint", |ui| {
                    ui.label(
                        RichText::new(t(self.lang, TextKey::PolicyWuModeManualHint))
                            .small()
                            .color(COLOR_SLATE_500),
                    );
                });
                ui.add_space(3.0);

                ui.radio_value(
                    &mut self.policy_windows_update_mode,
                    WU_MODE_FULL_BLOCK.to_string(),
                    RichText::new(t(self.lang, TextKey::PolicyWuModeFullBlockLabel)).strong(),
                );
                ui.indent("wu_mode_full_block_hint", |ui| {
                    ui.label(
                        RichText::new(t(self.lang, TextKey::PolicyWuModeFullBlockHint))
                            .small()
                            .color(COLOR_SLATE_500),
                    );
                });
            });

            ui.add_space(8.0);
            ui.add_enabled(
                !busy,
                egui::Checkbox::new(
                    &mut self.policy_block_driver_updates,
                    RichText::new(t(self.lang, TextKey::PolicyWuBlockDriverLabel)).strong(),
                ),
            );
            ui.label(
                RichText::new(t(self.lang, TextKey::PolicyWuBlockDriverHint))
                    .small()
                    .color(COLOR_SLATE_500),
            );
        });

        ui.add_space(8.0);

        // Card 3: OS & Portable App Lockdown
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(t(self.lang, TextKey::PolicyLockdownGroupTitle))
                    .strong()
                    .color(COLOR_NAVY),
            );
            ui.separator();

            ui.add_enabled(
                !busy,
                egui::Checkbox::new(
                    &mut self.policy_enforce_user_lockdown,
                    RichText::new(t(self.lang, TextKey::PolicyEnforceLockdownLabel)).strong(),
                ),
            );
            ui.label(
                RichText::new(t(self.lang, TextKey::PolicyEnforceLockdownHint))
                    .small()
                    .color(COLOR_SLATE_500),
            );
            ui.add_space(6.0);

            ui.label(t(self.lang, TextKey::PolicyBlockedExesLabel));
            ui.add_enabled(
                !busy,
                egui::TextEdit::multiline(&mut self.policy_blocked_exes_text)
                    .desired_rows(3)
                    .desired_width(ui.available_width())
                    .font(egui::TextStyle::Monospace),
            );
            ui.label(
                RichText::new(t(self.lang, TextKey::PolicyBlockedExesHint))
                    .small()
                    .color(COLOR_SLATE_500),
            );
        });

        ui.add_space(8.0);

        // Action Buttons
        let btn_w = ((ui.available_width() - 10.0) / 2.0).max(180.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(t(self.lang, TextKey::PolicyResetDefaultBtn))
                        .min_size(Vec2::new(btn_w, 34.0)),
                )
                .clicked()
            {
                self.apply_policy_to_form(PolicyTomlSettings::default());
                self.set_feedback(true, t(self.lang, TextKey::PolicyResetDefaultMsg));
            }

            let save_btn = egui::Button::new(
                RichText::new(t(self.lang, TextKey::SaveAndRestartBtn))
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(if !busy { COLOR_EMERALD } else { COLOR_SLATE_400 })
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(btn_w, 34.0));

            if ui.add_enabled(!busy, save_btn).clicked() {
                let new_policy = PolicyTomlSettings {
                    enforce_browser_policy: self.policy_enforce_browser,
                    block_incognito: self.policy_block_incognito,
                    block_guest_mode: self.policy_block_guest_mode,
                    block_delete_history: self.policy_block_delete_history,
                    block_dns_over_https: self.policy_block_doh,
                    block_browser_extensions: self.policy_block_extensions,
                    browser_history_interval_secs: self.policy_history_interval,
                    windows_update_mode: normalize_windows_update_mode(
                        &self.policy_windows_update_mode,
                    )
                    .to_string(),
                    block_driver_updates: self.policy_block_driver_updates,
                    enforce_user_lockdown: self.policy_enforce_user_lockdown,
                    blocked_portable_exes: parse_blocked_exes_input(
                        &self.policy_blocked_exes_text,
                    ),
                };
                self.busy_label = Some(t(self.lang, TextKey::BusySavingPolicy).to_string());
                self.feedback_msg.clear();
                spawn_save_policy_and_restart(
                    ctx.clone(),
                    self.tx.clone(),
                    new_policy,
                    self.active_password.clone(),
                );
            }
        });

        ui.add_space(4.0);
        ui.label(
            RichText::new(t(self.lang, TextKey::PolicyBrowserRestartNote))
                .small()
                .color(COLOR_SLATE_500),
        );
    }

    // -------------------------------------------------------------------------
    // TAB 3: LOGS & DIAGNOSTICS
    // -------------------------------------------------------------------------
    fn render_tab_logs(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let busy = self.is_busy();

        // Diagnostics strip
        card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::Grid::new("diag_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(t(self.lang, TextKey::DiagSqliteLabel))
                            .color(COLOR_SLATE_500),
                    );
                    ui.monospace(&self.diag.sqlite_status);
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::DiagSecurityCacheLabel))
                            .color(COLOR_SLATE_500),
                    );
                    ui.monospace(&self.diag.security_dat_status);
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::DiagMaintenanceLockLabel))
                            .color(COLOR_SLATE_500),
                    );
                    ui.label(if self.diag.maintenance_lock_active {
                        t(self.lang, TextKey::DiagActiveValue)
                    } else {
                        t(self.lang, TextKey::DiagInactiveValue)
                    });
                    ui.end_row();

                    ui.label(
                        RichText::new(t(self.lang, TextKey::DiagActiveLogLabel))
                            .color(COLOR_SLATE_500),
                    );
                    let log_label = self
                        .logs
                        .file_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| t(self.lang, TextKey::NotFoundLabel).to_string());
                    ui.small(log_label);
                    ui.end_row();
                });
        });

        ui.add_space(6.0);

        // 3 Compact Action Buttons
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(t(self.lang, TextKey::RefreshBtn))
                        .min_size(Vec2::new(100.0, 28.0)),
                )
                .clicked()
            {
                self.busy_label = Some(t(self.lang, TextKey::BusyLoadingLogs).to_string());
                spawn_load_logs(ctx.clone(), self.tx.clone(), DEFAULT_LOG_TAIL_LINES);
            }
            if ui
                .add_enabled(
                    !self.logs.raw_text.is_empty(),
                    egui::Button::new(t(self.lang, TextKey::CopyLogsBtn))
                        .min_size(Vec2::new(110.0, 28.0)),
                )
                .clicked()
            {
                ctx.copy_text(self.logs.raw_text.clone());
                self.set_feedback(true, t(self.lang, TextKey::LogsCopiedMsg));
            }
            if ui
                .add(
                    egui::Button::new(t(self.lang, TextKey::OpenFolderBtn))
                        .min_size(Vec2::new(120.0, 28.0)),
                )
                .clicked()
            {
                open_itms_folder();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.logs.entries.is_empty() {
                    ui.small(format!(
                        "{} {}",
                        self.logs.entries.len(),
                        t(self.lang, TextKey::LinesSuffix)
                    ));
                }
            });
        });

        ui.add_space(6.0);

        // Monospace Log Viewer with dark terminal canvas
        let avail_h = (ui.available_height() - 42.0).max(160.0);
        egui::Frame::NONE
            .fill(COLOR_NAVY)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .max_height(avail_h)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.logs.entries.is_empty() {
                            ui.label(
                                RichText::new(&self.logs.note)
                                    .monospace()
                                    .color(COLOR_SLATE_400),
                            );
                        } else {
                            for entry in &self.logs.entries {
                                let color = match entry.severity {
                                    LogSeverity::Error => Color32::from_rgb(248, 113, 113),
                                    LogSeverity::Warn => Color32::from_rgb(251, 191, 36),
                                    LogSeverity::Info => Color32::from_rgb(226, 232, 240),
                                };
                                ui.label(
                                    RichText::new(&entry.line)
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

        egui::TopBottomPanel::top("header_panel")
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                self.render_header(ui);
            });

        egui::TopBottomPanel::bottom("footer_panel")
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                self.render_footer(ui);
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(COLOR_SLATE_50)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    match self.mode {
                        AppMode::FreshInstall => self.render_fresh_install(ctx, ui),
                        AppMode::AdminControl => self.render_admin_control(ctx, ui),
                    }

                    // Busy spinner / feedback banner
                    ui.add_space(10.0);
                    if let Some(ref label) = self.busy_label {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(label).strong().color(COLOR_BLUE));
                        });
                    } else if !self.feedback_msg.is_empty() {
                        let color = if self.feedback_is_error {
                            COLOR_RED
                        } else {
                            COLOR_EMERALD_DARK
                        };
                        ui.label(RichText::new(&self.feedback_msg).strong().color(color));
                    }
                });
            });
    }
}

fn configure_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    ctx.set_visuals(visuals);
}

fn card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, COLOR_SLATE_200))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(12))
}
