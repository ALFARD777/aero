#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod acp;
mod attachment;
mod git;
#[cfg(windows)]
mod https;
mod icon;
mod locale;
mod mcp;
mod model;
mod notify;
mod process;
mod quota;
mod skills;
mod ui;
#[cfg(all(windows, target_arch = "x86_64"))]
mod update;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_drag_and_drop(true)
            .with_inner_size([1080.0, 620.0])
            .with_min_inner_size([680.0, 480.0])
            .with_icon(icon::app_icon()),
        persistence_path: model::Store::data_dir()
            .ok()
            .map(|dir| dir.join("window.ron")),
        ..Default::default()
    };
    eframe::run_native(
        "Aero",
        options,
        Box::new(|cc| Ok(Box::new(ui::Aero::new(cc)))),
    )
}
