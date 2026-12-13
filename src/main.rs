#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod config;
mod crypto;
mod ipc;
mod logs;
mod network;
mod system;
mod worker;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([640.0, 560.0])
            .with_min_inner_size([560.0, 480.0])
            .with_resizable(true),
        ..Default::default()
    };

    eframe::run_native(
        "ITMS Agent Control v1.0.0",
        options,
        Box::new(|_cc| Ok(Box::new(app::ItmsControlApp::default()))),
    )
}
