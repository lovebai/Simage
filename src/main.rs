#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod image_loader;
mod library;
mod theme;
mod ui;
mod viewer;

use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};
use gpui_platform::application;
use std::path::PathBuf;
use viewer::ImageViewer;

fn main() {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);

    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1220.0), px(820.0)), cx);

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Simage".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(640.0), px(420.0))),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| ImageViewer::new(initial_path, window, cx)),
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
