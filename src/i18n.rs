//! Multi-language dictionary (Indonesian `ID` & English `EN`) and preference persistence.
//! Preferences are stored at `%APPDATA%\ITMS\control_prefs.json` (fallback `C:\ProgramData\ITMS\control_prefs.json`).

use crate::config::ITMS_DATA_DIR;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Id,
    En,
}

impl Lang {
    #[allow(dead_code)]
    pub fn code(self) -> &'static str {
        match self {
            Lang::Id => "id",
            Lang::En => "en",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlPrefs {
    #[serde(default)]
    pub lang: Lang,
}

impl Default for ControlPrefs {
    fn default() -> Self {
        Self { lang: Lang::Id }
    }
}

/// Returns `%APPDATA%\ITMS\control_prefs.json` or falls back to `C:\ProgramData\ITMS\control_prefs.json`.
pub fn default_prefs_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("ITMS").join("control_prefs.json");
    }
    PathBuf::from(ITMS_DATA_DIR).join("control_prefs.json")
}

pub fn load_prefs_from(path: &Path) -> ControlPrefs {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_prefs_to(path: &Path, prefs: &ControlPrefs) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(prefs).unwrap_or_else(|_| r#"{"lang":"id"}"#.into());
    std::fs::write(path, json)
}

pub fn load_prefs() -> ControlPrefs {
    load_prefs_from(&default_prefs_path())
}

pub fn save_prefs(prefs: &ControlPrefs) {
    let _ = save_prefs_to(&default_prefs_path(), prefs);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKey {
    // Header & Footer
    AppTitle,
    AppSubtitle,
    LogoutBtn,
    FooterPoweredBy,

    // Mode A — Fresh Install Wizard
    ModeATitle,
    ModeAServiceNotInstalled,
    TargetOsLabel,
    Step1Title,
    Step1Hint,
    ParseTokenBtn,
    TokenParsedMsg,
    Step2Title,
    ServerBaseUrlLabel,
    AgentKeyLabel,
    AgentKeyPlaceholder,
    ShowHideKeyTooltip,
    TestConnectionBtn,
    AutoNormalizedHint,
    CheckboxInstallRustDesk,
    CheckboxInstallTray,
    InstallOnlineBtn,
    InstallOfflineBtn,
    SelectDaemonExeTitle,

    // Mode B — Login
    LoginTitle,
    LoginDesc,
    LoginPasswordPlaceholder,
    ShowHidePasswordTooltip,
    LoginSubmitBtn,
    LoginPasswordEmpty,

    // Mode B — Tabs
    TabControl,
    TabSettings,
    TabPolicy,
    TabLogs,

    // Mode B — Tab 1 (Control & Status)
    StatusCardTitle,
    OfflineMaintenanceTag,
    RefreshBtn,
    OsArchLabel,
    AgentVersionLabel,
    ServiceStatusLabel,
    SddlLockLabel,
    SddlLockedValue,
    SddlUnlockedValue,
    WatchdogTaskLabel,
    WatchdogPausedValue,
    WatchdogActiveValue,
    WatchdogInactiveValue,
    RustDeskStatusLabel,
    RustDeskIdUnavailable,
    NotInstalledLabel,
    InstallRustDeskBtn,
    TrayHelperLabel,
    TrayRunningValue,
    TrayStoppedValue,
    InstallTrayBtn,
    StartTrayBtn,
    MachineUuidLabel,
    ServerUrlLabel,
    InstallPathLabel,

    AdminActionsTitle,
    ActionStopMaintenance,
    ActionRestartService,
    ActionStartRelock,
    ActionForceOta,
    ActionManualUpdate,
    ActionAuthorizedUninstall,
    SelectNewDaemonExeTitle,
    UninstallConfirmPrompt,
    UninstallConfirmYes,
    CancelBtn,

    // Mode B — Tab 2 (Settings)
    SettingsQuickTokenTitle,
    SettingsQuickTokenPlaceholder,
    SettingsTokenParsedMsg,
    SettingsConfigTitle,
    ReloadFileBtn,
    SettingsReloadedMsg,
    FlusherIntervalLabel,
    LogLevelLabel,
    SaveAndRestartBtn,

    // Mode B — Tab 4 (Policy)
    PolicyBrowserGroupTitle,
    PolicyEnforceBrowserLabel,
    PolicyEnforceBrowserHint,
    PolicyBlockIncognitoLabel,
    PolicyBlockGuestModeLabel,
    PolicyBlockDeleteHistoryLabel,
    PolicyBlockDohLabel,
    PolicyBlockExtensionsLabel,
    PolicyHistoryIntervalLabel,
    PolicyWuGroupTitle,
    PolicyWuGroupHint,
    PolicyWuModeDefaultLabel,
    PolicyWuModeDefaultHint,
    PolicyWuModeManualLabel,
    PolicyWuModeManualHint,
    PolicyWuModeFullBlockLabel,
    PolicyWuModeFullBlockHint,
    PolicyWuBlockDriverLabel,
    PolicyWuBlockDriverHint,
    PolicyLockdownGroupTitle,
    PolicyEnforceLockdownLabel,
    PolicyEnforceLockdownHint,
    PolicyBlockedExesLabel,
    PolicyBlockedExesHint,
    PolicyResetDefaultBtn,
    PolicyResetDefaultMsg,
    PolicyReloadedMsg,
    PolicyBrowserRestartNote,

    // Mode B — Tab 3 (Logs & Diagnostics)
    DiagSqliteLabel,
    DiagSecurityCacheLabel,
    DiagMaintenanceLockLabel,
    DiagActiveValue,
    DiagInactiveValue,
    DiagActiveLogLabel,
    NotFoundLabel,
    CopyLogsBtn,
    LogsCopiedMsg,
    OpenFolderBtn,
    LinesSuffix,

    // Busy messages
    BusyTestingConn,
    BusyInstallOnline,
    BusyInstallOffline,
    BusyVerifyingPassword,
    BusyRefreshingStatus,
    BusyStoppingService,
    BusyRestartingService,
    BusyStartRelock,
    BusyOtaUpdate,
    BusyManualUpdate,
    BusyUninstalling,
    BusyInstallingRustDesk,
    BusyInstallingTray,
    BusyStartingTray,
    BusySavingSettings,
    BusySavingPolicy,
    BusyLoadingLogs,
}

impl TextKey {
    #[allow(dead_code)]
    pub const ALL: &'static [TextKey] = &[
        TextKey::AppTitle,
        TextKey::AppSubtitle,
        TextKey::LogoutBtn,
        TextKey::FooterPoweredBy,
        TextKey::ModeATitle,
        TextKey::ModeAServiceNotInstalled,
        TextKey::TargetOsLabel,
        TextKey::Step1Title,
        TextKey::Step1Hint,
        TextKey::ParseTokenBtn,
        TextKey::TokenParsedMsg,
        TextKey::Step2Title,
        TextKey::ServerBaseUrlLabel,
        TextKey::AgentKeyLabel,
        TextKey::AgentKeyPlaceholder,
        TextKey::ShowHideKeyTooltip,
        TextKey::TestConnectionBtn,
        TextKey::AutoNormalizedHint,
        TextKey::CheckboxInstallRustDesk,
        TextKey::CheckboxInstallTray,
        TextKey::InstallOnlineBtn,
        TextKey::InstallOfflineBtn,
        TextKey::SelectDaemonExeTitle,
        TextKey::LoginTitle,
        TextKey::LoginDesc,
        TextKey::LoginPasswordPlaceholder,
        TextKey::ShowHidePasswordTooltip,
        TextKey::LoginSubmitBtn,
        TextKey::LoginPasswordEmpty,
        TextKey::TabControl,
        TextKey::TabSettings,
        TextKey::TabPolicy,
        TextKey::TabLogs,
        TextKey::StatusCardTitle,
        TextKey::OfflineMaintenanceTag,
        TextKey::RefreshBtn,
        TextKey::OsArchLabel,
        TextKey::AgentVersionLabel,
        TextKey::ServiceStatusLabel,
        TextKey::SddlLockLabel,
        TextKey::SddlLockedValue,
        TextKey::SddlUnlockedValue,
        TextKey::WatchdogTaskLabel,
        TextKey::WatchdogPausedValue,
        TextKey::WatchdogActiveValue,
        TextKey::WatchdogInactiveValue,
        TextKey::RustDeskStatusLabel,
        TextKey::RustDeskIdUnavailable,
        TextKey::NotInstalledLabel,
        TextKey::InstallRustDeskBtn,
        TextKey::TrayHelperLabel,
        TextKey::TrayRunningValue,
        TextKey::TrayStoppedValue,
        TextKey::InstallTrayBtn,
        TextKey::StartTrayBtn,
        TextKey::MachineUuidLabel,
        TextKey::ServerUrlLabel,
        TextKey::InstallPathLabel,
        TextKey::AdminActionsTitle,
        TextKey::ActionStopMaintenance,
        TextKey::ActionRestartService,
        TextKey::ActionStartRelock,
        TextKey::ActionForceOta,
        TextKey::ActionManualUpdate,
        TextKey::ActionAuthorizedUninstall,
        TextKey::SelectNewDaemonExeTitle,
        TextKey::UninstallConfirmPrompt,
        TextKey::UninstallConfirmYes,
        TextKey::CancelBtn,
        TextKey::SettingsQuickTokenTitle,
        TextKey::SettingsQuickTokenPlaceholder,
        TextKey::SettingsTokenParsedMsg,
        TextKey::SettingsConfigTitle,
        TextKey::ReloadFileBtn,
        TextKey::SettingsReloadedMsg,
        TextKey::FlusherIntervalLabel,
        TextKey::LogLevelLabel,
        TextKey::SaveAndRestartBtn,
        TextKey::PolicyBrowserGroupTitle,
        TextKey::PolicyEnforceBrowserLabel,
        TextKey::PolicyEnforceBrowserHint,
        TextKey::PolicyBlockIncognitoLabel,
        TextKey::PolicyBlockGuestModeLabel,
        TextKey::PolicyBlockDeleteHistoryLabel,
        TextKey::PolicyBlockDohLabel,
        TextKey::PolicyBlockExtensionsLabel,
        TextKey::PolicyHistoryIntervalLabel,
        TextKey::PolicyWuGroupTitle,
        TextKey::PolicyWuGroupHint,
        TextKey::PolicyWuModeDefaultLabel,
        TextKey::PolicyWuModeDefaultHint,
        TextKey::PolicyWuModeManualLabel,
        TextKey::PolicyWuModeManualHint,
        TextKey::PolicyWuModeFullBlockLabel,
        TextKey::PolicyWuModeFullBlockHint,
        TextKey::PolicyWuBlockDriverLabel,
        TextKey::PolicyWuBlockDriverHint,
        TextKey::PolicyLockdownGroupTitle,
        TextKey::PolicyEnforceLockdownLabel,
        TextKey::PolicyEnforceLockdownHint,
        TextKey::PolicyBlockedExesLabel,
        TextKey::PolicyBlockedExesHint,
        TextKey::PolicyResetDefaultBtn,
        TextKey::PolicyResetDefaultMsg,
        TextKey::PolicyReloadedMsg,
        TextKey::PolicyBrowserRestartNote,
        TextKey::DiagSqliteLabel,
        TextKey::DiagSecurityCacheLabel,
        TextKey::DiagMaintenanceLockLabel,
        TextKey::DiagActiveValue,
        TextKey::DiagInactiveValue,
        TextKey::DiagActiveLogLabel,
        TextKey::NotFoundLabel,
        TextKey::CopyLogsBtn,
        TextKey::LogsCopiedMsg,
        TextKey::OpenFolderBtn,
        TextKey::LinesSuffix,
        TextKey::BusyTestingConn,
        TextKey::BusyInstallOnline,
        TextKey::BusyInstallOffline,
        TextKey::BusyVerifyingPassword,
        TextKey::BusyRefreshingStatus,
        TextKey::BusyStoppingService,
        TextKey::BusyRestartingService,
        TextKey::BusyStartRelock,
        TextKey::BusyOtaUpdate,
        TextKey::BusyManualUpdate,
        TextKey::BusyUninstalling,
        TextKey::BusyInstallingRustDesk,
        TextKey::BusyInstallingTray,
        TextKey::BusyStartingTray,
        TextKey::BusySavingSettings,
        TextKey::BusySavingPolicy,
        TextKey::BusyLoadingLogs,
    ];
}

pub fn t(lang: Lang, key: TextKey) -> &'static str {
    match (lang, key) {
        // Header & Footer
        (Lang::Id, TextKey::AppTitle) => "Nafistack Agent Control",
        (Lang::En, TextKey::AppTitle) => "Nafistack Agent Control",

        (Lang::Id, TextKey::AppSubtitle) => "All-in-One IT Ops (Administrator)",
        (Lang::En, TextKey::AppSubtitle) => "All-in-One IT Ops (Administrator)",

        (Lang::Id, TextKey::LogoutBtn) => "🔒 Keluar",
        (Lang::En, TextKey::LogoutBtn) => "🔒 Logout",

        (Lang::Id, TextKey::FooterPoweredBy) => "Powered by Naficore • Nafistack ITMS v1.3.0",
        (Lang::En, TextKey::FooterPoweredBy) => "Powered by Naficore • Nafistack ITMS v1.3.0",

        // Mode A
        (Lang::Id, TextKey::ModeATitle) => "Mode A — Wizard Instalasi Baru",
        (Lang::En, TextKey::ModeATitle) => "Mode A — Fresh Install Wizard",

        (Lang::Id, TextKey::ModeAServiceNotInstalled) => "ITMSAgentService belum terpasang",
        (Lang::En, TextKey::ModeAServiceNotInstalled) => "ITMSAgentService not installed",

        (Lang::Id, TextKey::TargetOsLabel) => "Target OS",
        (Lang::En, TextKey::TargetOsLabel) => "Target OS",

        (Lang::Id, TextKey::Step1Title) => "1. Quick Setup Token (Opsional)",
        (Lang::En, TextKey::Step1Title) => "1. Quick Setup Token (Optional)",

        (Lang::Id, TextKey::Step1Hint) => {
            "Tempel 1 baris token Base64 JSON dari dashboard ITMS untuk mengisi Server URL & Agent Key otomatis:"
        }
        (Lang::En, TextKey::Step1Hint) => {
            "Paste a 1-line Base64 JSON token from the ITMS dashboard to auto-fill Server URL & Agent Key:"
        }

        (Lang::Id, TextKey::ParseTokenBtn) => "Parse Token",
        (Lang::En, TextKey::ParseTokenBtn) => "Parse Token",

        (Lang::Id, TextKey::TokenParsedMsg) => {
            "Setup Token berhasil di-parse ke Server URL & Agent Key."
        }
        (Lang::En, TextKey::TokenParsedMsg) => "Setup Token parsed into Server URL & Agent Key.",

        (Lang::Id, TextKey::Step2Title) => "2. Konfigurasi Server ITMS",
        (Lang::En, TextKey::Step2Title) => "2. ITMS Server Configuration",

        (Lang::Id, TextKey::ServerBaseUrlLabel) => "Server Base URL:",
        (Lang::En, TextKey::ServerBaseUrlLabel) => "Server Base URL:",

        (Lang::Id, TextKey::AgentKeyLabel) => "Agent Key:",
        (Lang::En, TextKey::AgentKeyLabel) => "Agent Key:",

        (Lang::Id, TextKey::AgentKeyPlaceholder) => "Masukkan Agent Key...",
        (Lang::En, TextKey::AgentKeyPlaceholder) => "Enter Agent Key...",

        (Lang::Id, TextKey::ShowHideKeyTooltip) => "Tampilkan / sembunyikan Agent Key",
        (Lang::En, TextKey::ShowHideKeyTooltip) => "Show / hide Agent Key",

        (Lang::Id, TextKey::TestConnectionBtn) => "🔌 Uji Koneksi",
        (Lang::En, TextKey::TestConnectionBtn) => "🔌 Test Connection",

        (Lang::Id, TextKey::AutoNormalizedHint) => {
            "Otomatis dinormalisasi ke /network/api/telemetry/push/"
        }
        (Lang::En, TextKey::AutoNormalizedHint) => {
            "Auto-normalized to /network/api/telemetry/push/"
        }

        (Lang::Id, TextKey::CheckboxInstallRustDesk) => {
            "Sekaligus install & konfigurasi RustDesk Client"
        }
        (Lang::En, TextKey::CheckboxInstallRustDesk) => {
            "Also install & configure RustDesk Client"
        }

        (Lang::Id, TextKey::CheckboxInstallTray) => {
            "Sekaligus install Nafistack Agent Tray (\"Call IT\" & Quick Fix)"
        }
        (Lang::En, TextKey::CheckboxInstallTray) => {
            "Also install Nafistack Agent Tray (\"Call IT\" & Quick Fix)"
        }

        (Lang::Id, TextKey::InstallOnlineBtn) => "🚀 Install Online (Unduh dari Server)",
        (Lang::En, TextKey::InstallOnlineBtn) => "🚀 Install Online (Download from Server)",

        (Lang::Id, TextKey::InstallOfflineBtn) => "📂 Install Offline (Pilih .exe Lokal)",
        (Lang::En, TextKey::InstallOfflineBtn) => "📂 Install Offline (Select Local .exe)",

        (Lang::Id, TextKey::SelectDaemonExeTitle) => "Pilih itms-agents-daemon.exe",
        (Lang::En, TextKey::SelectDaemonExeTitle) => "Select itms-agents-daemon.exe",

        // Mode B — Login
        (Lang::Id, TextKey::LoginTitle) => "🔐 Login Tamper Protection",
        (Lang::En, TextKey::LoginTitle) => "🔐 Tamper Protection Login",

        (Lang::Id, TextKey::LoginDesc) => {
            "Masukkan Tamper Protection Password (diverifikasi ke ITMSAgentService via Named Pipe IPC):"
        }
        (Lang::En, TextKey::LoginDesc) => {
            "Enter the Tamper Protection Password (verified against ITMSAgentService via Named Pipe IPC):"
        }

        (Lang::Id, TextKey::LoginPasswordPlaceholder) => "Tamper Protection Password...",
        (Lang::En, TextKey::LoginPasswordPlaceholder) => "Tamper Protection Password...",

        (Lang::Id, TextKey::ShowHidePasswordTooltip) => "Tampilkan / sembunyikan password",
        (Lang::En, TextKey::ShowHidePasswordTooltip) => "Show / hide password",

        (Lang::Id, TextKey::LoginSubmitBtn) => "🔓 Buka Control Panel",
        (Lang::En, TextKey::LoginSubmitBtn) => "🔓 Open Control Panel",

        (Lang::Id, TextKey::LoginPasswordEmpty) => {
            "Masukkan Tamper Protection Password terlebih dahulu."
        }
        (Lang::En, TextKey::LoginPasswordEmpty) => {
            "Please enter the Tamper Protection Password first."
        }

        // Mode B — Tabs
        (Lang::Id, TextKey::TabControl) => "📊 Kontrol & Status",
        (Lang::En, TextKey::TabControl) => "📊 Control & Status",

        (Lang::Id, TextKey::TabSettings) => "⚙ Pengaturan",
        (Lang::En, TextKey::TabSettings) => "⚙ Settings",

        (Lang::Id, TextKey::TabPolicy) => "🛡 Kebijakan",
        (Lang::En, TextKey::TabPolicy) => "🛡 Policy",

        (Lang::Id, TextKey::TabLogs) => "📜 Log & Diagnostik",
        (Lang::En, TextKey::TabLogs) => "📜 Logs & Diagnostics",

        // Mode B — Tab 1
        (Lang::Id, TextKey::StatusCardTitle) => "📊 Status Endpoint Real-Time",
        (Lang::En, TextKey::StatusCardTitle) => "📊 Real-Time Endpoint Status",

        (Lang::Id, TextKey::OfflineMaintenanceTag) => "(Maintenance Offline)",
        (Lang::En, TextKey::OfflineMaintenanceTag) => "(Offline Maintenance)",

        (Lang::Id, TextKey::RefreshBtn) => "🔄 Segarkan",
        (Lang::En, TextKey::RefreshBtn) => "🔄 Refresh",

        (Lang::Id, TextKey::OsArchLabel) => "OS & Architecture:",
        (Lang::En, TextKey::OsArchLabel) => "OS & Architecture:",

        (Lang::Id, TextKey::AgentVersionLabel) => "Agent Version:",
        (Lang::En, TextKey::AgentVersionLabel) => "Agent Version:",

        (Lang::Id, TextKey::ServiceStatusLabel) => "Status Layanan:",
        (Lang::En, TextKey::ServiceStatusLabel) => "Service Status:",

        (Lang::Id, TextKey::SddlLockLabel) => "SDDL DACL Lock:",
        (Lang::En, TextKey::SddlLockLabel) => "SDDL DACL Lock:",

        (Lang::Id, TextKey::SddlLockedValue) => "TERKUNCI (Enterprise)",
        (Lang::En, TextKey::SddlLockedValue) => "LOCKED (Enterprise)",

        (Lang::Id, TextKey::SddlUnlockedValue) => "TERBUKA (Maintenance)",
        (Lang::En, TextKey::SddlUnlockedValue) => "UNLOCKED (Maintenance)",

        (Lang::Id, TextKey::WatchdogTaskLabel) => "Watchdog Task:",
        (Lang::En, TextKey::WatchdogTaskLabel) => "Watchdog Task:",

        (Lang::Id, TextKey::WatchdogPausedValue) => "DIJEDA (maintenance.lock)",
        (Lang::En, TextKey::WatchdogPausedValue) => "PAUSED (maintenance.lock)",

        (Lang::Id, TextKey::WatchdogActiveValue) => "AKTIF (SYSTEM, 5m + OnStart)",
        (Lang::En, TextKey::WatchdogActiveValue) => "ACTIVE (SYSTEM, 5m + OnStart)",

        (Lang::Id, TextKey::WatchdogInactiveValue) => "TIDAK AKTIF",
        (Lang::En, TextKey::WatchdogInactiveValue) => "INACTIVE",

        (Lang::Id, TextKey::RustDeskStatusLabel) => "Status RustDesk & ID:",
        (Lang::En, TextKey::RustDeskStatusLabel) => "RustDesk Status & ID:",

        (Lang::Id, TextKey::RustDeskIdUnavailable) => "(ID belum tersedia)",
        (Lang::En, TextKey::RustDeskIdUnavailable) => "(ID not available yet)",

        (Lang::Id, TextKey::NotInstalledLabel) => "Belum Terpasang",
        (Lang::En, TextKey::NotInstalledLabel) => "Not Installed",

        (Lang::Id, TextKey::InstallRustDeskBtn) => "⬇ Install RustDesk",
        (Lang::En, TextKey::InstallRustDeskBtn) => "⬇ Install RustDesk",

        (Lang::Id, TextKey::TrayHelperLabel) => "Agent Tray Helper:",
        (Lang::En, TextKey::TrayHelperLabel) => "Agent Tray Helper:",

        (Lang::Id, TextKey::TrayRunningValue) => "Running",
        (Lang::En, TextKey::TrayRunningValue) => "Running",

        (Lang::Id, TextKey::TrayStoppedValue) => "Installed (Stopped)",
        (Lang::En, TextKey::TrayStoppedValue) => "Installed (Stopped)",

        (Lang::Id, TextKey::InstallTrayBtn) => "⬇ Install Tray",
        (Lang::En, TextKey::InstallTrayBtn) => "⬇ Install Tray",

        (Lang::Id, TextKey::StartTrayBtn) => "▶ Jalankan Tray",
        (Lang::En, TextKey::StartTrayBtn) => "▶ Start Tray",

        (Lang::Id, TextKey::MachineUuidLabel) => "Machine UUID:",
        (Lang::En, TextKey::MachineUuidLabel) => "Machine UUID:",

        (Lang::Id, TextKey::ServerUrlLabel) => "Server URL:",
        (Lang::En, TextKey::ServerUrlLabel) => "Server URL:",

        (Lang::Id, TextKey::InstallPathLabel) => "Lokasi Instalasi:",
        (Lang::En, TextKey::InstallPathLabel) => "Install Path:",

        (Lang::Id, TextKey::AdminActionsTitle) => "⚡ Aksi Admin Terotorisasi",
        (Lang::En, TextKey::AdminActionsTitle) => "⚡ Authorized Admin Actions",

        (Lang::Id, TextKey::ActionStopMaintenance) => "⏹ Hentikan Layanan (Maintenance)",
        (Lang::En, TextKey::ActionStopMaintenance) => "⏹ Stop Service (Maintenance)",

        (Lang::Id, TextKey::ActionRestartService) => "🔄 Restart Layanan",
        (Lang::En, TextKey::ActionRestartService) => "🔄 Restart Service",

        (Lang::Id, TextKey::ActionStartRelock) => "🔒 Jalankan & Kunci Proteksi",
        (Lang::En, TextKey::ActionStartRelock) => "🔒 Start & Re-Lock Protection",

        (Lang::Id, TextKey::ActionForceOta) => "⚡ Paksa Update OTA Sekarang",
        (Lang::En, TextKey::ActionForceOta) => "⚡ Force OTA Update Now",

        (Lang::Id, TextKey::ActionManualUpdate) => "📂 Update Manual (.exe)",
        (Lang::En, TextKey::ActionManualUpdate) => "📂 Manual Update (.exe)",

        (Lang::Id, TextKey::ActionAuthorizedUninstall) => "🗑 Authorized Uninstall",
        (Lang::En, TextKey::ActionAuthorizedUninstall) => "🗑 Authorized Uninstall",

        (Lang::Id, TextKey::SelectNewDaemonExeTitle) => "Pilih itms-agents-daemon.exe terbaru",
        (Lang::En, TextKey::SelectNewDaemonExeTitle) => "Select new itms-agents-daemon.exe",

        (Lang::Id, TextKey::UninstallConfirmPrompt) => {
            "Konfirmasi: Hapus Watchdog, buka SDDL, hapus ITMSAgentService & bersihkan Agent Tray?"
        }
        (Lang::En, TextKey::UninstallConfirmPrompt) => {
            "Confirm: Remove Watchdog Task, unlock SDDL, delete ITMSAgentService & clean up Agent Tray?"
        }

        (Lang::Id, TextKey::UninstallConfirmYes) => "Ya, Uninstall Sekarang",
        (Lang::En, TextKey::UninstallConfirmYes) => "Yes, Uninstall Now",

        (Lang::Id, TextKey::CancelBtn) => "Batal",
        (Lang::En, TextKey::CancelBtn) => "Cancel",

        // Mode B — Tab 2
        (Lang::Id, TextKey::SettingsQuickTokenTitle) => "Quick Parse Setup Token",
        (Lang::En, TextKey::SettingsQuickTokenTitle) => "Quick Parse Setup Token",

        (Lang::Id, TextKey::SettingsQuickTokenPlaceholder) => {
            "Tempel Base64 Setup Token untuk pindah server/klien..."
        }
        (Lang::En, TextKey::SettingsQuickTokenPlaceholder) => {
            "Paste Base64 Setup Token to switch server/client..."
        }

        (Lang::Id, TextKey::SettingsTokenParsedMsg) => {
            "Setup Token di-parse. Klik 'Simpan & Restart Layanan' untuk menerapkan."
        }
        (Lang::En, TextKey::SettingsTokenParsedMsg) => {
            "Setup Token parsed. Click 'Save & Restart Service' to apply."
        }

        (Lang::Id, TextKey::SettingsConfigTitle) => "⚙ Konfigurasi agent.toml",
        (Lang::En, TextKey::SettingsConfigTitle) => "⚙ agent.toml Configuration",

        (Lang::Id, TextKey::ReloadFileBtn) => "↻ Muat Ulang File",
        (Lang::En, TextKey::ReloadFileBtn) => "↻ Reload File",

        (Lang::Id, TextKey::SettingsReloadedMsg) => "Konfigurasi dimuat ulang dari agent.toml.",
        (Lang::En, TextKey::SettingsReloadedMsg) => "Configuration reloaded from agent.toml.",

        (Lang::Id, TextKey::FlusherIntervalLabel) => "Interval Flusher (detik):",
        (Lang::En, TextKey::FlusherIntervalLabel) => "Flusher Interval (sec):",

        (Lang::Id, TextKey::LogLevelLabel) => "Level Log:",
        (Lang::En, TextKey::LogLevelLabel) => "Log Level:",

        (Lang::Id, TextKey::SaveAndRestartBtn) => "💾 Simpan & Restart Layanan",
        (Lang::En, TextKey::SaveAndRestartBtn) => "💾 Save & Restart Service",

        // Mode B — Tab 4 (Policy)
        (Lang::Id, TextKey::PolicyBrowserGroupTitle) => {
            "🌐 Kebijakan Browser Enterprise (Chrome, Edge, Firefox)"
        }
        (Lang::En, TextKey::PolicyBrowserGroupTitle) => {
            "🌐 Enterprise Browser Policy (Chrome, Edge, Firefox)"
        }

        (Lang::Id, TextKey::PolicyEnforceBrowserLabel) => {
            "Terapkan Kebijakan Browser (enforce_browser_policy)"
        }
        (Lang::En, TextKey::PolicyEnforceBrowserLabel) => {
            "Enforce Browser Policy (enforce_browser_policy)"
        }

        (Lang::Id, TextKey::PolicyEnforceBrowserHint) => {
            "Sakelar utama untuk kebijakan HKLM browser. Matikan sub-aturan tertentu (mis. Incognito) untuk pengecualian user."
        }
        (Lang::En, TextKey::PolicyEnforceBrowserHint) => {
            "Master switch for HKLM browser policies. Uncheck specific sub-rules (e.g. Incognito) to grant user exceptions."
        }

        (Lang::Id, TextKey::PolicyBlockIncognitoLabel) => {
            "Blokir Mode Incognito / InPrivate / Private Browsing (block_incognito)"
        }
        (Lang::En, TextKey::PolicyBlockIncognitoLabel) => {
            "Block Incognito / InPrivate / Private Browsing (block_incognito)"
        }

        (Lang::Id, TextKey::PolicyBlockGuestModeLabel) => {
            "Blokir Guest Mode Browser (block_guest_mode)"
        }
        (Lang::En, TextKey::PolicyBlockGuestModeLabel) => {
            "Block Browser Guest Mode (block_guest_mode)"
        }

        (Lang::Id, TextKey::PolicyBlockDeleteHistoryLabel) => {
            "Blokir Hapus Riwayat Browser (block_delete_history)"
        }
        (Lang::En, TextKey::PolicyBlockDeleteHistoryLabel) => {
            "Block Deleting Browser History (block_delete_history)"
        }

        (Lang::Id, TextKey::PolicyBlockDohLabel) => {
            "Blokir DNS-over-HTTPS / DoH (block_dns_over_https)"
        }
        (Lang::En, TextKey::PolicyBlockDohLabel) => {
            "Block DNS-over-HTTPS / DoH (block_dns_over_https)"
        }

        (Lang::Id, TextKey::PolicyBlockExtensionsLabel) => {
            "Blokir Instalasi Ekstensi Browser (block_browser_extensions)"
        }
        (Lang::En, TextKey::PolicyBlockExtensionsLabel) => {
            "Block Browser Extensions Installation (block_browser_extensions)"
        }

        (Lang::Id, TextKey::PolicyHistoryIntervalLabel) => {
            "Interval Pengambilan Riwayat Browser (detik):"
        }
        (Lang::En, TextKey::PolicyHistoryIntervalLabel) => {
            "Browser History Collection Interval (sec):"
        }

        (Lang::Id, TextKey::PolicyWuGroupTitle) => {
            "🔄 Kontrol Windows Update (Mode Sledgehammer / WUMT)"
        }
        (Lang::En, TextKey::PolicyWuGroupTitle) => {
            "🔄 Windows Update Control (Sledgehammer / WUMT Mode)"
        }

        (Lang::Id, TextKey::PolicyWuGroupHint) => {
            "Pilih kebijakan Windows Update endpoint. Penerapan Registry & Service ditangani otomatis oleh ITMSAgentService."
        }
        (Lang::En, TextKey::PolicyWuGroupHint) => {
            "Select the endpoint Windows Update policy. Registry & Service enforcement is handled automatically by ITMSAgentService."
        }

        (Lang::Id, TextKey::PolicyWuModeDefaultLabel) => "OS Default (default)",
        (Lang::En, TextKey::PolicyWuModeDefaultLabel) => "OS Default (default)",

        (Lang::Id, TextKey::PolicyWuModeDefaultHint) => {
            "Biarkan perilaku Windows Update bawaan OS tanpa intervensi."
        }
        (Lang::En, TextKey::PolicyWuModeDefaultHint) => {
            "Keep native OS Windows Update behavior with no intervention."
        }

        (Lang::Id, TextKey::PolicyWuModeManualLabel) => "Managed Manual (WUMT) (managed_manual)",
        (Lang::En, TextKey::PolicyWuModeManualLabel) => "Managed Manual (WUMT) (managed_manual)",

        (Lang::Id, TextKey::PolicyWuModeManualHint) => {
            "Blokir auto-download/reboot tak terduga; update tetap bisa diunduh manual via WUMT atau Settings."
        }
        (Lang::En, TextKey::PolicyWuModeManualHint) => {
            "Prevent unexpected auto-downloads/reboots; updates remain manually installable via WUMT or Settings."
        }

        (Lang::Id, TextKey::PolicyWuModeFullBlockLabel) => "Full Block (full_block)",
        (Lang::En, TextKey::PolicyWuModeFullBlockLabel) => "Full Block (full_block)",

        (Lang::Id, TextKey::PolicyWuModeFullBlockHint) => {
            "Blokir penuh Windows Update (service & kebijakan) untuk endpoint produksi/kiosk terkunci."
        }
        (Lang::En, TextKey::PolicyWuModeFullBlockHint) => {
            "Fully block Windows Update (service & policies) for locked production/kiosk endpoints."
        }

        (Lang::Id, TextKey::PolicyWuBlockDriverLabel) => {
            "Blokir Update Driver Otomatis (block_driver_updates)"
        }
        (Lang::En, TextKey::PolicyWuBlockDriverLabel) => {
            "Block Driver Updates (block_driver_updates)"
        }

        (Lang::Id, TextKey::PolicyWuBlockDriverHint) => {
            "Cegah Windows Update menimpa driver perangkat keras secara otomatis."
        }
        (Lang::En, TextKey::PolicyWuBlockDriverHint) => {
            "Prevent Windows Update from automatically overwriting hardware drivers."
        }

        (Lang::Id, TextKey::PolicyLockdownGroupTitle) => {
            "🔒 Lockdown OS & Aplikasi Portable (Per-User HKU)"
        }
        (Lang::En, TextKey::PolicyLockdownGroupTitle) => {
            "🔒 OS & Portable App Lockdown (Per-User HKU)"
        }

        (Lang::Id, TextKey::PolicyEnforceLockdownLabel) => {
            "Aktifkan Lockdown User (enforce_user_lockdown)"
        }
        (Lang::En, TextKey::PolicyEnforceLockdownLabel) => {
            "Enable User Lockdown (enforce_user_lockdown)"
        }

        (Lang::Id, TextKey::PolicyEnforceLockdownHint) => {
            "Memblokir Registry Editor, CMD interaktif (script .bat sistem tetap berjalan), dan daftar .exe portable di bawah."
        }
        (Lang::En, TextKey::PolicyEnforceLockdownHint) => {
            "Blocks Registry Editor, interactive CMD (system .bat scripts remain allowed), and the portable .exe list below."
        }

        (Lang::Id, TextKey::PolicyBlockedExesLabel) => {
            "Daftar Aplikasi Portable Diblokir (blocked_portable_exes):"
        }
        (Lang::En, TextKey::PolicyBlockedExesLabel) => {
            "Blocked Portable Executables (blocked_portable_exes):"
        }

        (Lang::Id, TextKey::PolicyBlockedExesHint) => {
            "Satu nama file .exe per baris atau dipisah koma (contoh: powershell.exe, tor.exe)."
        }
        (Lang::En, TextKey::PolicyBlockedExesHint) => {
            "One .exe filename per line or comma-separated (e.g., powershell.exe, tor.exe)."
        }

        (Lang::Id, TextKey::PolicyResetDefaultBtn) => "↺ Reset Default",
        (Lang::En, TextKey::PolicyResetDefaultBtn) => "↺ Reset Default",

        (Lang::Id, TextKey::PolicyResetDefaultMsg) => {
            "Kebijakan direset ke default (belum disimpan). Klik 'Simpan & Restart Layanan' untuk menerapkan."
        }
        (Lang::En, TextKey::PolicyResetDefaultMsg) => {
            "Policy reset to defaults (unsaved). Click 'Save & Restart Service' to apply."
        }

        (Lang::Id, TextKey::PolicyReloadedMsg) => "Kebijakan dimuat ulang dari agent.toml.",
        (Lang::En, TextKey::PolicyReloadedMsg) => "Policy reloaded from agent.toml.",

        (Lang::Id, TextKey::PolicyBrowserRestartNote) => {
            "Catatan: Perubahan kebijakan browser berlaku setelah user me-restart browser (Chrome/Edge/Firefox)."
        }
        (Lang::En, TextKey::PolicyBrowserRestartNote) => {
            "Note: Browser policy changes take effect after the user restarts their browser (Chrome/Edge/Firefox)."
        }

        // Mode B — Tab 3
        (Lang::Id, TextKey::DiagSqliteLabel) => "Buffer SQLite:",
        (Lang::En, TextKey::DiagSqliteLabel) => "SQLite Buffer:",

        (Lang::Id, TextKey::DiagSecurityCacheLabel) => "Cache Keamanan (security.dat):",
        (Lang::En, TextKey::DiagSecurityCacheLabel) => "Security Cache (security.dat):",

        (Lang::Id, TextKey::DiagMaintenanceLockLabel) => "Maintenance Lock:",
        (Lang::En, TextKey::DiagMaintenanceLockLabel) => "Maintenance Lock:",

        (Lang::Id, TextKey::DiagActiveValue) => "AKTIF (maintenance.lock)",
        (Lang::En, TextKey::DiagActiveValue) => "ACTIVE (maintenance.lock)",

        (Lang::Id, TextKey::DiagInactiveValue) => "Tidak Aktif",
        (Lang::En, TextKey::DiagInactiveValue) => "Inactive",

        (Lang::Id, TextKey::DiagActiveLogLabel) => "File Log Aktif:",
        (Lang::En, TextKey::DiagActiveLogLabel) => "Active Log File:",

        (Lang::Id, TextKey::NotFoundLabel) => "(Tidak ditemukan)",
        (Lang::En, TextKey::NotFoundLabel) => "(Not found)",

        (Lang::Id, TextKey::CopyLogsBtn) => "📋 Salin Log",
        (Lang::En, TextKey::CopyLogsBtn) => "📋 Copy Logs",

        (Lang::Id, TextKey::LogsCopiedMsg) => "Log berhasil disalin ke clipboard.",
        (Lang::En, TextKey::LogsCopiedMsg) => "Logs copied to clipboard.",

        (Lang::Id, TextKey::OpenFolderBtn) => "📁 Buka Folder",
        (Lang::En, TextKey::OpenFolderBtn) => "📁 Open Folder",

        (Lang::Id, TextKey::LinesSuffix) => "baris",
        (Lang::En, TextKey::LinesSuffix) => "lines",

        // Busy messages
        (Lang::Id, TextKey::BusyTestingConn) => "Menguji koneksi HTTPS ke server ITMS...",
        (Lang::En, TextKey::BusyTestingConn) => "Testing HTTPS connection to ITMS server...",

        (Lang::Id, TextKey::BusyInstallOnline) => {
            "Mengunduh agent, verifikasi SHA-256 & memasang ITMSAgentService..."
        }
        (Lang::En, TextKey::BusyInstallOnline) => {
            "Downloading agent, verifying SHA-256 & installing ITMSAgentService..."
        }

        (Lang::Id, TextKey::BusyInstallOffline) => {
            "Menyalin binary lokal & mendaftarkan ITMSAgentService..."
        }
        (Lang::En, TextKey::BusyInstallOffline) => {
            "Copying local binary & registering ITMSAgentService..."
        }

        (Lang::Id, TextKey::BusyVerifyingPassword) => {
            "Memverifikasi password ke ITMSAgentService..."
        }
        (Lang::En, TextKey::BusyVerifyingPassword) => {
            "Verifying password with ITMSAgentService..."
        }

        (Lang::Id, TextKey::BusyRefreshingStatus) => "Menyegarkan status endpoint...",
        (Lang::En, TextKey::BusyRefreshingStatus) => "Refreshing endpoint status...",

        (Lang::Id, TextKey::BusyStoppingService) => {
            "Menghentikan layanan (Mode Maintenance)..."
        }
        (Lang::En, TextKey::BusyStoppingService) => "Stopping service (Maintenance Mode)...",

        (Lang::Id, TextKey::BusyRestartingService) => "Menjadwalkan restart ITMSAgentService...",
        (Lang::En, TextKey::BusyRestartingService) => "Scheduling ITMSAgentService restart...",

        (Lang::Id, TextKey::BusyStartRelock) => {
            "Menjalankan layanan & mengunci ulang SDDL/Watchdog..."
        }
        (Lang::En, TextKey::BusyStartRelock) => {
            "Starting service & re-locking SDDL/Watchdog..."
        }

        (Lang::Id, TextKey::BusyOtaUpdate) => "Memeriksa & menerapkan Update OTA...",
        (Lang::En, TextKey::BusyOtaUpdate) => "Checking & applying OTA Update...",

        (Lang::Id, TextKey::BusyManualUpdate) => {
            "Menghentikan layanan, membuat backup .bak & mengganti binary..."
        }
        (Lang::En, TextKey::BusyManualUpdate) => {
            "Stopping service, creating .bak backup & replacing binary..."
        }

        (Lang::Id, TextKey::BusyUninstalling) => {
            "Menjalankan Authorized Uninstall & membersihkan Agent Tray..."
        }
        (Lang::En, TextKey::BusyUninstalling) => {
            "Running Authorized Uninstall & cleaning up Agent Tray..."
        }

        (Lang::Id, TextKey::BusyInstallingRustDesk) => {
            "Mengunduh & memasang RustDesk Client..."
        }
        (Lang::En, TextKey::BusyInstallingRustDesk) => {
            "Downloading & installing RustDesk Client..."
        }

        (Lang::Id, TextKey::BusyInstallingTray) => {
            "Mengunduh & memasang Nafistack Agent Tray..."
        }
        (Lang::En, TextKey::BusyInstallingTray) => {
            "Downloading & installing Nafistack Agent Tray..."
        }

        (Lang::Id, TextKey::BusyStartingTray) => "Menjalankan Nafistack Agent Tray...",
        (Lang::En, TextKey::BusyStartingTray) => "Starting Nafistack Agent Tray...",

        (Lang::Id, TextKey::BusySavingSettings) => "Menyimpan agent.toml & me-restart layanan...",
        (Lang::En, TextKey::BusySavingSettings) => "Saving agent.toml & restarting service...",

        (Lang::Id, TextKey::BusySavingPolicy) => {
            "Menyimpan kebijakan [policy] ke agent.toml & me-restart layanan..."
        }
        (Lang::En, TextKey::BusySavingPolicy) => {
            "Saving [policy] to agent.toml & restarting service..."
        }

        (Lang::Id, TextKey::BusyLoadingLogs) => "Memuat log terbaru & diagnostik...",
        (Lang::En, TextKey::BusyLoadingLogs) => "Loading latest logs & diagnostics...",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_i18n_keys_non_empty_for_id_and_en() {
        for &key in TextKey::ALL {
            let id_val = t(Lang::Id, key);
            let en_val = t(Lang::En, key);
            assert!(
                !id_val.trim().is_empty(),
                "Indonesian translation for {:?} must not be empty",
                key
            );
            assert!(
                !en_val.trim().is_empty(),
                "English translation for {:?} must not be empty",
                key
            );
        }
    }

    #[test]
    fn test_prefs_save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "itms_control_prefs_test_{}",
            std::process::id()
        ));
        let path = dir.join("control_prefs.json");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(load_prefs_from(&path).lang, Lang::Id);

        save_prefs_to(&path, &ControlPrefs { lang: Lang::En }).unwrap();
        let loaded = load_prefs_from(&path);
        assert_eq!(loaded.lang, Lang::En);
        assert_eq!(loaded.lang.code(), "en");

        save_prefs_to(&path, &ControlPrefs { lang: Lang::Id }).unwrap();
        let loaded_id = load_prefs_from(&path);
        assert_eq!(loaded_id.lang, Lang::Id);
        assert_eq!(loaded_id.lang.code(), "id");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
