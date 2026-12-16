#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod branding;
mod config;
mod crypto;
mod i18n;
mod ipc;
mod logs;
mod network;
mod system;
mod worker;

use eframe::egui;
use std::path::PathBuf;

fn write_error_log(text: &str) -> Option<PathBuf> {
    let path = std::env::temp_dir().join("itms-agent-control-error.log");
    let _ = std::fs::write(&path, text);
    Some(path)
}

#[cfg(windows)]
fn show_error_dialog(title: &str, message: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    let w_title: Vec<u16> = OsStr::new(title)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let w_msg: Vec<u16> = OsStr::new(message)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            w_msg.as_ptr(),
            w_title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error_dialog(title: &str, message: &str) {
    eprintln!("{}: {}", title, message);
}

fn create_dx12_instance() -> eframe::egui_wgpu::wgpu::Instance {
    use eframe::egui_wgpu::wgpu;
    wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::GL,
        backend_options: wgpu::BackendOptions {
            dx12: wgpu::Dx12BackendOptions {
                shader_compiler: wgpu::Dx12Compiler::Fxc,
            },
            ..Default::default()
        },
        ..Default::default()
    })
}

/// Builds a `WgpuSetup::Existing` that explicitly allows software/CPU fallback adapters
/// (e.g. Windows 10/11 Microsoft Basic Render Driver / WARP via DX12), so the GUI runs
/// cleanly on 32-bit VMs and low-spec PCs without hardware OpenGL 2.0+ or DX12 GPUs.
fn create_wgpu_setup_with_warp_fallback() -> Result<eframe::egui_wgpu::WgpuSetup, String> {
    use eframe::egui_wgpu::{wgpu, WgpuSetup, WgpuSetupExisting};

    let instance = create_dx12_instance();

    // 1. Try hardware adapter first
    let hw_adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
    }));

    // 2. If no hardware adapter, explicitly request software fallback (Microsoft Basic Render Driver / WARP)
    let adapter = hw_adapter
        .or_else(|| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
            }))
        })
        .or_else(|| instance.enumerate_adapters(wgpu::Backends::all()).into_iter().next())
        .ok_or_else(|| {
            "No DirectX 12, Vulkan, OpenGL, or WARP software adapter found on this system."
                .to_string()
        })?;

    let limits = adapter.limits();
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("nafistack-agent-control-wgpu"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            memory_hints: wgpu::MemoryHints::MemoryUsage,
        },
        None,
    ))
    .map_err(|e| {
        format!(
            "Failed to create wgpu device ({}): {}",
            adapter.get_info().name,
            e
        )
    })?;

    Ok(WgpuSetup::Existing(WgpuSetupExisting {
        instance,
        adapter,
        device,
        queue,
    }))
}

fn build_native_options(
    renderer: eframe::Renderer,
    wgpu_setup: Option<eframe::egui_wgpu::WgpuSetup>,
) -> eframe::NativeOptions {
    let icon_rgba = branding::render_naficore_logo_rgba(64);
    let viewport = egui::ViewportBuilder::default()
        .with_title(branding::window_title())
        .with_inner_size([680.0, 620.0])
        .with_min_inner_size([580.0, 520.0])
        .with_resizable(true)
        .with_icon(egui::IconData {
            rgba: icon_rgba,
            width: 64,
            height: 64,
        });

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let Some(setup) = wgpu_setup {
        wgpu_options.wgpu_setup = setup;
    }

    eframe::NativeOptions {
        viewport,
        renderer,
        wgpu_options,
        ..Default::default()
    }
}

fn main() {
    // Capture any unexpected panic into %TEMP%\itms-agent-control-error.log + Win32 MessageBoxW
    // so GUI builds (`windows_subsystem = "windows"`) never exit silently.
    std::panic::set_hook(Box::new(|info| {
        let msg = format!(
            "Nafistack Agent Control v{} encountered a fatal error:\n\n{}",
            branding::APP_VERSION,
            info
        );
        let log_note = write_error_log(&msg)
            .map(|p| format!("\n\nLog saved to: {}", p.display()))
            .unwrap_or_default();
        show_error_dialog(
            "Nafistack Agent Control — Startup Error",
            &format!("{}{}", msg, log_note),
        );
    }));

    let use_wgpu = std::env::args()
        .skip(1)
        .any(|a| a.eq_ignore_ascii_case("--renderer=wgpu") || a.eq_ignore_ascii_case("--wgpu"));

    let (renderer, wgpu_setup) = if use_wgpu {
        match create_wgpu_setup_with_warp_fallback() {
            Ok(setup) => (eframe::Renderer::Wgpu, Some(setup)),
            Err(e) => {
                let detail = format!(
                    "Nafistack Agent Control v{} failed to initialize DirectX/WARP fallback renderer.\n\n{}",
                    branding::APP_VERSION,
                    e
                );
                let log_note = write_error_log(&detail)
                    .map(|p| format!("\n\nLog saved to: {}", p.display()))
                    .unwrap_or_default();
                show_error_dialog(
                    "Nafistack Agent Control — Renderer Error",
                    &format!("{}{}", detail, log_note),
                );
                std::process::exit(1);
            }
        }
    } else {
        (eframe::Renderer::Glow, None)
    };

    let run_res = eframe::run_native(
        "Nafistack Agent Control",
        build_native_options(renderer, wgpu_setup),
        Box::new(|cc| Ok(Box::new(app::ItmsControlApp::new(cc)))),
    );

    if let Err(err) = run_res {
        // winit 0.30 does not allow recreating EventLoop in the same process.
        // If OpenGL (`glow`) fails (e.g. Microsoft Basic Display Adapter / OpenGL 1.1 on 32-bit VM),
        // seamlessly re-launch self with `--renderer=wgpu` (DirectX 12 / WARP software rasterizer),
        // inheriting the existing UAC admin token (no second UAC prompt).
        if !use_wgpu {
            if let Ok(exe) = std::env::current_exe() {
                let _ = write_error_log(&format!(
                    "OpenGL (glow) init failed; falling back to wgpu (DX12/WARP):\n{}",
                    err
                ));
                if std::process::Command::new(exe)
                    .arg("--renderer=wgpu")
                    .spawn()
                    .is_ok()
                {
                    return;
                }
            }
        }

        let mode_name = if use_wgpu {
            "DirectX / wgpu (DX12/WARP)"
        } else {
            "OpenGL / glow"
        };
        let detail = format!(
            "Nafistack Agent Control v{} failed to initialize GUI renderer ({}).\n\n{}\n\n\
             Ensure Windows display drivers or DirectX 12 / WARP are available.",
            branding::APP_VERSION,
            mode_name,
            err
        );
        let log_note = write_error_log(&detail)
            .map(|p| format!("\n\nLog saved to: {}", p.display()))
            .unwrap_or_default();
        show_error_dialog(
            "Nafistack Agent Control — Renderer Error",
            &format!("{}{}", detail, log_note),
        );
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wgpu_dx12_warp_fallback_adapter_available() {
        use eframe::egui_wgpu::wgpu;
        let instance = create_dx12_instance();
        let warp = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
        }));
        let adapter = warp.expect(
            "DX12 WARP software adapter (Microsoft Basic Render Driver) must be available",
        );
        let info = adapter.get_info();
        assert_eq!(info.backend, wgpu::Backend::Dx12);
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
    }
}
