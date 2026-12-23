#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod ads;
mod app;
mod audio;
mod backup_modal;
mod bbcode;
mod bbcode_render;
mod bbcode_select;
mod cache;
mod char_select;
mod chat;
mod chat_overlays;
#[cfg(any(debug_assertions, feature = "dev-tools"))]
mod dev_tools;
mod emoji;
mod fonts;
mod friend_modal;
mod guestbook_tab;
mod hover_card;
mod icons;
mod log_viewer_modal;
mod login_view;
mod media;
mod media_ui;
mod modals;
mod search_modal;
mod settings_modal;
mod sidebar_list;
mod spellcheck;
mod status_modal;
mod svg_silhouettes;
mod theme;
mod unit_convert;
mod updater;
mod uploader;
mod user_list;
mod visualize_modal;
mod visualize_presets;
mod visualiser;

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
        .with_app_id("feather")
        .with_title("Feather — Lightweight F-Chat Client")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([760.0, 520.0])
        .with_drag_and_drop(true);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    // winit 0.30 only implements file drag-and-drop on X11/XWayland (not native Wayland).
    // Prefer XWayland when DISPLAY is available so dragging images into conversations works seamlessly.
    #[cfg(target_os = "linux")]
    let event_loop_builder: Option<eframe::EventLoopBuilderHook> =
        if std::env::var_os("FCHAT_FORCE_WAYLAND").is_none()
            && std::env::var_os("DISPLAY").is_some()
        {
            Some(Box::new(|builder| {
                use winit::platform::x11::EventLoopBuilderExtX11;
                builder.with_x11();
            }))
        } else {
            None
        };
    #[cfg(not(target_os = "linux"))]
    let event_loop_builder: Option<eframe::EventLoopBuilderHook> = None;

    let options = eframe::NativeOptions {
        viewport,
        event_loop_builder,
        ..Default::default()
    };

    eframe::run_native(
        "Feather",
        options,
        Box::new(|cc| Ok(Box::new(HorizonApp::new(cc)))),
    )
}
