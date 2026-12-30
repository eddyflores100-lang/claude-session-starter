#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod claude_runner;
mod config;
mod instance;
mod logger;
mod scheduler;
mod startup;
mod updater;
mod usage_parser;

use eframe::egui;
use std::time::Duration;

/// Window/taskbar icon, embedded at compile time (the exe icon itself
/// is set separately via build.rs / winresource).
fn load_app_icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.png");
    match image::load_from_memory(bytes) {
        Ok(img) => {
            let img = img.into_rgba8();
            let (width, height) = img.dimensions();
            egui::IconData {
                rgba: img.into_raw(),
                width,
                height,
            }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// A duplicate instance must not construct App (which starts the scheduler).
/// Show a small message window instead, including in the Windows release
/// build where there is no console to display an error.
fn show_startup_message(message: String) -> eframe::Result<()> {
    struct StartupMessage(String);

    impl eframe::App for StartupMessage {
        fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.label(&self.0);
                if ui.button("Close").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([340.0, 120.0])
            .with_resizable(false)
            .with_icon(load_app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Claude Timer Reset",
        options,
        Box::new(|_| Ok(Box::new(StartupMessage(message)))),
    )
}

fn main() -> eframe::Result<()> {
    // Only an updater restart may wait for the preceding process to quit.
    // Hold the guard before cleanup, config migration, or scheduler startup.
    let wait = if std::env::args_os().any(|arg| arg == instance::UPDATE_RESTART_FLAG) {
        Duration::from_secs(5)
    } else {
        Duration::ZERO
    };
    let _instance_lock = match instance::acquire(&config::app_data_dir().join("app.lock"), wait) {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            return show_startup_message(
                "Claude Timer Reset is already running. Open it from the system tray.".into(),
            )
        }
        Err(err) => {
            return show_startup_message(format!("Could not acquire the startup lock: {err}"))
        }
    };

    // Clean up the `<exe>.old` left behind by a previous self-update
    updater::remove_stale_backup();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([400.0, 520.0])
            .with_min_inner_size([320.0, 400.0])
            .with_icon(load_app_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Claude Timer Reset",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
