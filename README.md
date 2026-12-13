# ITMS Agent Control

[![Version](https://img.shields.io/badge/version-v1.0.0-blue.svg)](./releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D6.svg)](#requirements)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20egui-orange.svg)](#build-from-source)
[![License](https://img.shields.io/badge/license-Apache--2.0-green.svg)](#license)

<center><img width="407" height="367" alt="image" src="https://github.com/user-attachments/assets/dca00362-cfdd-4862-a0e4-51d7cf84d658" /></center>





A lightweight, portable, native Windows x64 GUI (**All-in-One IT Operations Tool**) for deploying, managing, updating, and diagnosing the **ITMS Endpoint Telemetry Agent** (`ITMSAgentService`) — part of the **[NafiStack IT Management Suite](https://www.naficore.web.id/produk/nafistack/)**.

Built in pure Rust (`eframe`/`egui`), the standalone executable is **~4.6 MB** with zero WebView2, .NET, or Node.js runtime dependencies, and is designed to be **100% Multi-Client Zero Hardcode** (no hardcoded domains, API keys, or credentials).

> **Main Product:** Looking for the full enterprise IT Management, Asset Tracking, Endpoint Telemetry, and Remote Support platform? Visit **[NafiStack by NafiCore](https://www.naficore.web.id/produk/nafistack/)**.

---

## Key Features

### Automatic Dual-Mode Detection on Startup
At launch, `itms-agent-control.exe` queries Windows Service Control Manager (`ITMSAgentService`) and automatically selects the right workflow:

#### Mode A — Fresh Install Wizard *(Agent Not Installed)*
- **Quick Setup Token**: Paste a single-line Base64 JSON token (`{"url": "https://...", "agent_key": "..."}`) to auto-populate the Server URL and Agent Key.
- **Connection Test**: Validate HTTPS reachability and agent key authentication (`/network/api/agent/latest-release/`) before installation.
- **Online Install**: Automatically generates `C:\ProgramData\ITMS\agent.toml`, downloads the latest `itms-agents-daemon.exe`, enforces **mandatory SHA-256 verification**, and registers & starts `ITMSAgentService`.
- **Offline Install**: Pick a local `itms-agents-daemon.exe` via native Windows file dialog, write `agent.toml`, and register & start the service.
- **Optional RustDesk Deployment**: Optionally download and silently install the RustDesk Client (`/network/api/remote-support/rustdesk-installer/` with `X-ITMS-SHA256` verification when provided).

#### Mode B — Admin Control Panel *(Agent Installed)*
Protected by **Tamper Protection Password** authentication verified directly against `ITMSAgentService` over a SYSTEM/Admin-restricted Named Pipe (`\\.\pipe\ITMSAgentControl`), with safe Offline Maintenance fallback when `maintenance.lock` is active.

- **Tab 1 — Control & Status**
  - Real-time endpoint telemetry card: Agent Version, Service State, SDDL DACL Lock, Watchdog Task, **RustDesk Status & ID** (with a contextual *Install RustDesk* button when not installed), Machine UUID, Server URL, and Install Path.
  - 6 authorized administrative actions: *Stop Service (Maintenance)*, *Restart Service*, *Start & Re-Lock Protection*, *Force OTA Update Now* (with safe fallback), *Manual Update (.exe)* with `.bak` backup, and *Authorized Uninstall*.
- **Tab 2 — Settings (`agent.toml`)**
  - Multi-client configuration editor for `Server URL`, `Agent Key` (mask/unmask), `Flusher Interval`, and `Log Level` (`info` / `debug` / `warn`), plus Quick Parse Setup Token, *Test Connection*, and *Save & Restart Service*.
- **Tab 3 — Logs & Diagnostics**
  - Monospace tail viewer (last 100 lines from `C:\ProgramData\ITMS\logs\`) with severity highlighting (`ERROR` / `WARN`), auto-scroll to bottom, SQLite buffer & `security.dat` diagnostics, plus *Refresh*, *Copy Logs*, and *Open Folder*.

---

## Security & Architecture Highlights

- **Zero Hardcode**: Safe to distribute as a single portable tool across multiple client environments.
- **Windows UAC Manifest**: Release binaries embed `requireAdministrator` and run with `windows_subsystem = "windows"` (no console window).
- **Non-Blocking UI**: All network requests, SHA-256 checks, Named Pipe IPC calls, and service operations execute on background threads.
- **Tamper-Resistant IPC**: Communicates exclusively via `\\.\pipe\ITMSAgentControl` without trusting local config edits for password verification.

---

## Downloads

Pre-built portable Windows x64 binaries and checksums are available in [`releases/latest/`](./releases/latest):

- `itms-agent-control.exe` — Standalone portable executable
- `itms-agent-control-v1.0.0-windows-x64.zip` — Packaged release archive
- `SHA256SUMS.txt` — Cryptographic SHA-256 verification checksums

### Verify Binary Integrity

```powershell
Get-FileHash .\releases\latest\itms-agent-control.exe -Algorithm SHA256
```

Compare the output against [`releases/latest/SHA256SUMS.txt`](./releases/latest/SHA256SUMS.txt).

---

## Build from Source

### Requirements
- Windows x64
- Rust toolchain (`x86_64-pc-windows-gnu` with `windres`, or `x86_64-pc-windows-msvc` with Windows SDK)

### Commands

```powershell
# Run unit tests (no elevation required)
cargo test

# Build optimized portable release binary (embeds UAC requireAdministrator manifest)
cargo build --release
```

Output binary: `target\release\itms-agent-control.exe`.

---

## Related Product

**ITMS Agent Control** is an official companion utility for **[NafiStack](https://www.naficore.web.id/produk/nafistack/)** by **NafiCore** — an integrated IT Management & Infrastructure Operations platform.

- Product Website: https://www.naficore.web.id/produk/nafistack/

---

## License

Recommended: **Apache License 2.0** (see `LICENSE` once selected on GitHub).
