#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(all(target_os = "windows", target_env = "msvc"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod batch_export;
mod config;
mod heif_codec;
mod i18n;
mod icons;
mod image_loader;
mod library;
mod print;
mod settings;
mod theme;
mod ui;
mod viewer;
mod win_ext;

use config::AppConfig;
use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};
use gpui_platform::application;
use icons::SimageAssets;
use std::path::PathBuf;
use viewer::ImageViewer;

fn main() {
    let arg1 = std::env::args_os().nth(1);
    if let Some(ref flag) = arg1 {
        if flag == "--register" {
            let _ = win_ext::register_windows_integration();
            return;
        }
        if flag == "--unregister" {
            let _ = win_ext::unregister_windows_integration();
            return;
        }
        if flag == "--print-file" {
            if let Some(file_arg) = std::env::args_os().nth(2) {
                let path = PathBuf::from(file_arg);
                let doc_name = std::env::args_os()
                    .nth(3)
                    .and_then(|s| s.into_string().ok())
                    .unwrap_or_else(|| {
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Simage")
                            .to_string()
                    });
                let _ = win_ext::run_print_helper(&path, &doc_name);
            }
            return;
        }
    }

    let initial_path = arg1.map(PathBuf::from);

    if win_ext::is_packaged_msix() {
        std::thread::spawn(|| {
            win_ext::cleanup_stale_msix_registry_entries();
        });
    }

    let config = AppConfig::load();
    let (win_w, win_h) = config.initial_window_size();
    let start_maximized = config.initial_window_maximized();

    application()
        .with_assets(SimageAssets)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(win_w), px(win_h)), cx);
            let window_bounds = if start_maximized {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            };

            cx.open_window(
                WindowOptions {
                    window_bounds: Some(window_bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Simage".into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(
                        px(config::MIN_WINDOW_WIDTH),
                        px(config::MIN_WINDOW_HEIGHT),
                    )),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| ImageViewer::new(initial_path, config, window, cx)),
            )
            .detach_and_log_err(cx);

            cx.activate(true);
        });
}
