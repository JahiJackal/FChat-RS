#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod bbcode_render;
mod fonts;
mod icons;
mod media;
mod modals;
mod theme;
mod uploader;

use app::HorizonApp;

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../../../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result {
    // Install rustls ring crypto provider for TLS (reqwest + tokio-tungstenite)
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,wgpu=warn,naga=warn")),
        )
        .init();

    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("fchat-rs")
        .with_title("F-Chat RS — Native F-Chat Client")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([760.0, 520.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "F-Chat RS",
        options,
        Box::new(|cc| Ok(Box::new(HorizonApp::new(cc)))),
    )
}
