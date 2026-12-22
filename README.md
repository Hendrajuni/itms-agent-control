# Nafistack Agent Control

[![Version](https://img.shields.io/badge/version-v1.3.0-blue.svg)](./releases/v1.3.0)
[![Platform](https://img.shields.io/badge/platform-Windows%2032--bit%20%26%2064--bit-0078D6.svg)](#requirements)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20egui-orange.svg)](#build-from-source)
[![License](https://img.shields.io/badge/license-Apache--2.0-green.svg)](#license)

<p align="center">
  <img width="620" alt="Nafistack Agent Control v1.3.0 — Policy & Windows Update Control" src="./assets/screenshot-v1.3.0.jpg" />
</p>

<p align="center">
  <img width="620" alt="Nafistack Agent Control v1.1.0 — Control & Status" src="./assets/screenshot-v1.1.0.jpg" />
</p>

A lightweight, portable, **Universal Windows 32-bit (`i686`)** native GUI (**All-in-One IT Operations Tool**) for deploying, managing, updating, and diagnosing **Nafistack ITMS Pro** endpoints (`ITMSAgentService`, `Nafistack Agent Tray`, and `RustDesk`) — part of the **[Nafistack IT Management Suite](https://www.naficore.web.id/produk/nafistack/)** by **Naficore**.

Built in pure Rust (`eframe 0.31` / `egui`) with **OpenGL (`glow`) + DirectX 12 / WARP software fallback (`wgpu`)**, a single **~6.4 MB** portable binary runs reliably on **Windows 10/11 32-bit and 64-bit** — including low-spec PCs and VMs without hardware GPU drivers — with zero WebView2, .NET, or Node.js dependencies, and **100% Multi-Client Zero Hardcode**.

> **Main Product:** Looking for the full enterprise IT Management, Asset Tracking, Endpoint Telemetry, and Remote Support platform? Visit **[Nafistack by Naficore](https://www.naficore.web.id/produk/nafistack/)**.

---

## What's New in v1.3.0

- **Windows Update Control (Sledgehammer / WUMT Mode) in Tab Policy (`[policy]` in `agent.toml`)**:
  - Extended `[policy]` parser/writer with `windows_update_mode` (`"default"` | `"managed_manual"` | `"full_block"`) and `block_driver_updates` (`true` | `false`), 100% backward-compatible with older `agent.toml` files while preserving all other sections.
  - Added bilingual (`ID | EN`) **Windows Update Control (Sledgehammer / WUMT Mode)** card between *Enterprise Browser Policy* and *OS & Portable App Lockdown*, aligned 1:1 with `itms-pro` IPAM UI and `itms-agents-daemon v0.8.0` (Single Source of Truth — all Registry/Service enforcement remains in the daemon).

## What's New in v1.2.0

- **Tab 4 — Endpoint Policy Manager (`[policy]` in `agent.toml`)**:
  - Dedicated bilingual (`ID | EN`) Policy tab in Admin Control Panel so IT staff can selectively manage endpoint rules without manually editing `agent.toml`.
  - **Enterprise Browser Policy (Chrome, Edge, Firefox)**: Master toggle (`enforce_browser_policy`), granular sub-rules (`block_incognito`, `block_guest_mode`, `block_delete_history`, `block_dns_over_https`, `block_browser_extensions`), and `browser_history_interval_secs` — enabling exceptions such as allowing Incognito mode for specific users.
  - **OS & Portable App Lockdown (Per-User HKU)**: Toggle `enforce_user_lockdown` and edit `blocked_portable_exes` directly from the GUI, with *Reload File*, *Reset Default*, and *Save & Restart Service* (preserving all other `agent.toml` sections).

## What's New in v1.1.0

- **Universal Windows 32-bit Binary (`i686-pc-windows-gnu`)**: One portable `.exe` runs on both Windows 32-bit (`x86`) and 64-bit (`x86_64`) with UAC manifest `processorArchitecture="*"` (`requireAdministrator`).
- **Real Host OS & Architecture Detection**: Uses Win32 `IsWow64Process` + 64-bit Registry view (`KEY_WOW64_64KEY`) to detect the true host OS (`Windows 10/11` build normalization) and architecture (`x86_64` vs `x86`) even under WOW64.
- **Multi-Arch Downloads (`x86_64` & `x86`)**: Automatically passes `?arch=<os_arch>` and `X-Agent-Arch` when downloading `itms-agents-daemon.exe` and `RustDesk`, with strict **PE `MZ` magic-byte**, **HTML redirect rejection**, and **SHA-256 / `X-ITMS-SHA256`** verification.
- **Nafistack Agent Tray Lifecycle**:
  - Optional checkbox in Fresh Install Wizard (default **ON**) to install `C:\ProgramData\ITMS\itms-agent-tray.exe`, register machine-wide autostart in `HKLM\...\Run` (`KEY_WOW64_64KEY`), and launch **non-elevated** via `explorer.exe` token (`CreateProcessWithTokenW`) so the tray icon appears immediately without reboot.
  - Real-time `Agent Tray Helper` status in Tab 1 (`Running` / `Installed (Stopped)` + `▶ Start Tray` / `Not Installed` + `⬇ Install Tray`).
  - Complete cleanup (`taskkill`, HKLM/WOW6432Node/HKCU Run keys, and binary removal) during **Authorized Uninstall**.
- **Naficore Desktop Suite UI & Bilingual (`ID | EN`)**: Unified dark slate header (`#0F172A`), official Naficore icon/logo, persistent `ID | EN` language switcher (`%APPDATA%\ITMS\control_prefs.json`), and clickable Naficore footer.
- **VM & Low-Spec PC Resilience**: Automatic fallback from OpenGL (`glow`) to DirectX 12 / **Microsoft Basic Render Driver (WARP)** (`wgpu` + `Dx12Compiler::Fxc`), plus native Win32 error dialog (`MessageBoxW`) & crash log (`%TEMP%\itms-agent-control-error.log`).

---

## Key Features

### Automatic Dual-Mode Detection on Startup
At launch, `itms-agent-control.exe` queries Windows Service Control Manager (`ITMSAgentService`) and automatically selects the right workflow:

#### Mode A — Fresh Install Wizard *(Agent Not Installed)*
- **Target OS Banner**: Displays real host OS and architecture (`Target OS: Windows 10 Pro 22H2 (64-bit / x86_64)` or `(32-bit / x86)`).
- **Quick Setup Token**: Paste a single-line Base64 JSON token (`{"url": "https://...", "agent_key": "..."}`) to auto-populate Server URL and Agent Key.
- **Connection Test**: Validate HTTPS reachability and agent key authentication (`/network/api/agent/latest-release/?arch=<os_arch>`).
- **Online Install**: Generates `C:\ProgramData\ITMS\agent.toml`, downloads the matching-arch `itms-agents-daemon.exe`, enforces **PE `MZ` + mandatory SHA-256 verification**, and registers & starts `ITMSAgentService`.
- **Offline Install**: Pick a local `itms-agents-daemon.exe` via native Windows file dialog, write `agent.toml`, and register & start the service.
- **Optional RustDesk & Agent Tray Deployment**: Both enabled by default (uncheck Tray for Windows Server/Kiosk).

#### Mode B — Admin Control Panel *(Agent Installed)*
Protected by **Tamper Protection Password** authentication verified directly against `ITMSAgentService` over a SYSTEM/Admin-restricted Named Pipe (`\\.\pipe\ITMSAgentControl`), with safe Offline Maintenance fallback when `maintenance.lock` is active.

- **Tab 1 — Control & Status**
  - Real-time endpoint status card: **OS & Architecture**, **Agent Version & Arch** (e.g. `0.7.3 (x86_64)`), Service State, SDDL DACL Lock, Watchdog Task, **RustDesk Status & ID** (with contextual `⬇ Install RustDesk`), **Agent Tray Helper** (with contextual `⬇ Install Tray` / `▶ Start Tray`), Machine UUID, Server URL, and Install Path.
  - 6 authorized administrative actions: *Stop Service (Maintenance)*, *Restart Service*, *Start & Re-Lock Protection*, *Force OTA Update Now* (multi-arch safe fallback), *Manual Update (.exe)* with `.bak` backup, and *Authorized Uninstall* (also cleans up Agent Tray).
- **Tab 2 — Settings (`agent.toml`)**
  - Multi-client configuration editor for `Server URL`, `Agent Key` (mask/unmask), `Flusher Interval`, and `Log Level` (`info` / `debug` / `warn`), plus Quick Parse Setup Token, *Test Connection*, and *Save & Restart Service*.
- **Tab 3 — Policy (`[policy]`)**
  - Visual editor for granular Enterprise Browser Policy (`enforce_browser_policy`, `block_incognito`, `block_guest_mode`, `block_delete_history`, `block_dns_over_https`, `block_browser_extensions`, `browser_history_interval_secs`), **Windows Update Control** (`windows_update_mode`: `default` / `managed_manual` / `full_block`, `block_driver_updates`), and Per-User OS & Portable App Lockdown (`enforce_user_lockdown`, `blocked_portable_exes`), with *Reload File*, *Reset Default*, and *Save & Restart Service*.
- **Tab 4 — Logs & Diagnostics**
  - Monospace tail viewer (last 100 lines from `C:\ProgramData\ITMS\logs\`) with severity highlighting (`ERROR` / `WARN`), auto-scroll to bottom, SQLite buffer & `security.dat` diagnostics, plus *Refresh*, *Copy Logs*, and *Open Folder*.

---

## Downloads

Pre-built portable Universal Windows 32-bit binaries and checksums are available in [`releases/v1.3.0/`](./releases/v1.3.0) and [`releases/latest/`](./releases/latest):

- `releases/v1.3.0/itms-agent-control-v1.3.0-windows-x86.exe` — Universal Windows 32-bit & 64-bit portable executable
- `releases/latest/itms-agent-control.exe` — Latest portable executable
- `releases/v1.3.0/SHA256SUMS.txt` — Cryptographic SHA-256 verification checksum

### Verify Binary Integrity

```powershell
Get-FileHash .\releases\v1.3.0\itms-agent-control-v1.3.0-windows-x86.exe -Algorithm SHA256
```

Compare the output against [`releases/v1.3.0/SHA256SUMS.txt`](./releases/v1.3.0/SHA256SUMS.txt).

---

## Build from Source

### Requirements
- Windows 10/11
- Rust toolchain with `i686-pc-windows-gnu` target (`rustup target add i686-pc-windows-gnu`) and MinGW-w64 (`i686-w64-mingw32-gcc`, `i686-w64-mingw32-windres`, `i686-w64-mingw32-ar`, e.g. via `w64devkit`)

### Commands

```powershell
# Run unit tests (no elevation required)
cargo test

# Build optimized Universal 32-bit portable release binary (embeds Naficore icon + UAC requireAdministrator manifest)
cargo build --release --target i686-pc-windows-gnu
```

Output binary: `target\i686-pc-windows-gnu\release\itms-agent-control.exe`.

---

## Related Product

**Nafistack Agent Control** is an official companion utility for **[Nafistack](https://www.naficore.web.id/produk/nafistack/)** by **Naficore** — an integrated IT Management & Infrastructure Operations platform.

- Product Website: https://www.naficore.web.id/produk/nafistack/

---

## License

Licensed under the **Apache License 2.0** (see [`LICENSE`](./LICENSE)).
