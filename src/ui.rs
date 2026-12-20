use crate::library::format_file_size;
use crate::theme::{Theme, ThemeMode};
use crate::viewer::{ImageViewer, ZoomMode};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, ExternalPaths, Hsla, IntoElement, MouseButton,
    ObjectFit, Pixels, Point, SharedString, Size, Window, canvas, div, fill, img, prelude::*, px,
    rgba, size,
};

const TOOLBAR_HEIGHT: f32 = 44.0;
const GALLERY_HEIGHT: f32 = 96.0;
const STATUSBAR_HEIGHT: f32 = 28.0;
const INFO_PANEL_WIDTH: f32 = 280.0;

pub fn render_viewer(
    viewer: &mut ImageViewer,
    window: &mut Window,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let theme = viewer.theme();
    let vp = window.viewport_size();

    let toolbar_h = if viewer.show_toolbar && !viewer.frameless_mode {
        TOOLBAR_HEIGHT
    } else {
        0.0
    };
    let gallery_h =
        if viewer.show_gallery && !viewer.frameless_mode && !viewer.library.is_empty() {
            GALLERY_HEIGHT
        } else {
            0.0
        };
    let status_h = if !viewer.frameless_mode {
        STATUSBAR_HEIGHT
    } else {
        0.0
    };
    let info_w = if viewer.show_info && !viewer.frameless_mode {
        INFO_PANEL_WIDTH
    } else {
        0.0
    };

    let canvas_w = (f32::from(vp.width) - info_w).max(100.0);
    let canvas_h = (f32::from(vp.height) - toolbar_h - gallery_h - status_h).max(100.0);
    let canvas_size = size(px(canvas_w), px(canvas_h));
    viewer.last_canvas_size = canvas_size;

    let effective_zoom = viewer.effective_zoom(canvas_size);

    div()
        .id("simage-root")
        .track_focus(&viewer.focus_handle)
        .focusable()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.canvas_bg)
        .text_color(theme.text)
        .font_family(".SystemUIFont")
        .on_key_down(cx.listener(ImageViewer::handle_key_down))
        .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
            if let Some(first) = paths.paths().first() {
                this.open_path(first, Some(window), cx);
            }
        }))
        // 1. Top Toolbar
        .when(viewer.show_toolbar && !viewer.frameless_mode, |el| {
            el.child(render_toolbar(viewer, theme, effective_zoom, cx))
        })
        // 2. Main workspace (Canvas + optional Info drawer)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .relative()
                .child(render_canvas(viewer, theme, canvas_size, effective_zoom, cx))
                .when(viewer.show_info && !viewer.frameless_mode, |el| {
                    el.child(render_info_panel(viewer, theme, effective_zoom, cx))
                }),
        )
        // 3. Bottom Thumbnail Gallery
        .when(
            viewer.show_gallery && !viewer.frameless_mode && !viewer.library.is_empty(),
            |el| el.child(render_gallery(viewer, theme, cx)),
        )
        // 4. Bottom Status Bar
        .when(!viewer.frameless_mode, |el| {
            el.child(render_status_bar(viewer, theme, effective_zoom))
        })
        // 5. Shortcuts Help Overlay
        .when(viewer.show_help, |el| render_help_overlay(theme, cx).into_any_element().into_any().pipe(|overlay| el.child(overlay)))
}

trait PipeExt: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> PipeExt for T {}

fn toolbar_button(
    id: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    danger: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    let bg = if active {
        theme.accent_soft
    } else {
        rgba(0x00000000).into()
    };
    let text_color = if active {
        theme.accent
    } else if danger {
        theme.danger
    } else {
        theme.text
    };
    let hover_bg = if active {
        theme.accent_soft
    } else {
        theme.surface_hover
    };

    div()
        .id(id)
        .h(px(30.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .text_color(text_color)
        .text_xs()
        .font_weight(gpui::FontWeight::MEDIUM)
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(hover_bg))
        .child(label.into())
}

fn toolbar_divider(theme: Theme) -> impl IntoElement {
    div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(theme.border)
}

fn render_toolbar(
    viewer: &ImageViewer,
    theme: Theme,
    effective_zoom: f32,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let zoom_pct = format!("{:.0}%", effective_zoom * 100.0);
    let theme_label = match viewer.theme_mode {
        ThemeMode::Dark => "Light",
        ThemeMode::Light => "Dark",
    };

    div()
        .h(px(TOOLBAR_HEIGHT))
        .w_full()
        .px(px(10.0))
        .bg(theme.toolbar_bg)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        // Left & Center controls
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(
                    toolbar_button("btn-open", "Open", false, false, theme).on_click(
                        cx.listener(|this, _, window, cx| this.open_file_dialog(window, cx)),
                    ),
                )
                .child(
                    toolbar_button("btn-folder", "Folder", false, false, theme).on_click(
                        cx.listener(|this, _, window, cx| this.open_folder_dialog(window, cx)),
                    ),
                )
                .child(toolbar_divider(theme))
                .child(
                    toolbar_button("btn-prev", "◀", false, false, theme).on_click(
                        cx.listener(|this, _, window, cx| this.prev_image(window, cx)),
                    ),
                )
                .child(
                    toolbar_button("btn-next", "▶", false, false, theme).on_click(
                        cx.listener(|this, _, window, cx| this.next_image(window, cx)),
                    ),
                )
                .child(toolbar_divider(theme))
                .child(
                    toolbar_button("btn-rot-l", "↺", false, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.rotate_left(cx))),
                )
                .child(
                    toolbar_button("btn-rot-r", "↻", false, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.rotate_right(cx))),
                )
                .child(
                    toolbar_button("btn-flip-h", "⇄", viewer.transform.flip_h, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.flip_horizontal(cx))),
                )
                .child(
                    toolbar_button("btn-flip-v", "⇅", viewer.transform.flip_v, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.flip_vertical(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    toolbar_button("btn-zoom-out", "−", false, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.zoom_by(0.8, cx))),
                )
                .child(
                    toolbar_button(
                        "btn-zoom-pct",
                        zoom_pct,
                        viewer.zoom_mode == ZoomMode::ActualSize,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.set_actual_size(cx))),
                )
                .child(
                    toolbar_button("btn-zoom-in", "+", false, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.zoom_by(1.25, cx))),
                )
                .child(
                    toolbar_button(
                        "btn-fit",
                        "Fit",
                        viewer.zoom_mode == ZoomMode::FitToWindow,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.set_fit_to_window(cx))),
                )
                .child(
                    toolbar_button("btn-lock", "Lock", viewer.zoom_locked, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_zoom_lock(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    toolbar_button("btn-checker", "Grid", viewer.show_checkerboard, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_checkerboard(cx))),
                )
                .child(
                    toolbar_button(
                        "btn-slideshow",
                        if viewer.slideshow_active {
                            "Stop"
                        } else {
                            "Slide"
                        },
                        viewer.slideshow_active,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_slideshow(window, cx))),
                ),
        )
        // Right controls
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(
                    toolbar_button("btn-gallery", "Gallery", viewer.show_gallery, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_gallery(cx))),
                )
                .child(
                    toolbar_button("btn-info", "Info", viewer.show_info, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_info(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    toolbar_button("btn-reveal", "Explorer", false, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.reveal_current(cx))),
                )
                .child(
                    toolbar_button("btn-trash", "Delete", false, true, theme).on_click(
                        cx.listener(|this, _, window, cx| this.trash_current(window, cx)),
                    ),
                )
                .child(toolbar_divider(theme))
                .child(
                    toolbar_button("btn-theme", theme_label, false, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))),
                )
                .child(
                    toolbar_button("btn-help", "?", viewer.show_help, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_help(cx))),
                ),
        )
}

fn render_checkerboard(light: Hsla, dark: Hsla) -> impl IntoElement {
    canvas(
        move |_bounds, _window, _cx| {},
        move |bounds: Bounds<Pixels>, _state, window: &mut Window, _cx| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            // Adaptive tile size so huge zoomed images stay fast
            let min_tile = (w.max(h) / 96.0).max(12.0);
            let tile = min_tile.ceil();

            // Paint base dark background
            window.paint_quad(fill(bounds, dark));

            // Paint alternating light squares
            let cols = (w / tile).ceil() as usize;
            let rows = (h / tile).ceil() as usize;
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);

            for r in 0..rows {
                let y = oy + (r as f32) * tile;
                let cell_h = (oy + h - y).min(tile);
                let start_col = r % 2;
                let mut c = start_col;
                while c < cols {
                    let x = ox + (c as f32) * tile;
                    let cell_w = (ox + w - x).min(tile);
                    let cell_bounds =
                        Bounds::new(Point::new(px(x), px(y)), size(px(cell_w), px(cell_h)));
                    window.paint_quad(fill(cell_bounds, light));
                    c += 2;
                }
            }
        },
    )
    .size_full()
}

fn render_canvas(
    viewer: &ImageViewer,
    theme: Theme,
    canvas_size: Size<Pixels>,
    effective_zoom: f32,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let cursor = if viewer.is_dragging {
        CursorStyle::ClosedHand
    } else if viewer.current.is_some() {
        CursorStyle::OpenHand
    } else {
        CursorStyle::Arrow
    };

    let has_multiple = viewer.library.len() > 1;

    div()
        .id("simage-canvas")
        .flex_1()
        .size_full()
        .relative()
        .overflow_hidden()
        .bg(theme.canvas_bg)
        .cursor(cursor)
        .on_scroll(cx.listener(ImageViewer::handle_scroll_wheel))
        .on_mouse_down(MouseButton::Left, cx.listener(ImageViewer::handle_mouse_down))
        .on_mouse_move(cx.listener(ImageViewer::handle_mouse_move))
        .on_mouse_up(MouseButton::Left, cx.listener(ImageViewer::handle_mouse_up))
        // Main content: Image / Error / Loading / Welcome
        .child(render_canvas_content(
            viewer,
            theme,
            canvas_size,
            effective_zoom,
            cx,
        ))
        // Floating Prev / Next buttons on left/right edges
        .when(has_multiple, |el| {
            el.child(
                div()
                    .id("canvas-prev-btn")
                    .absolute()
                    .left(px(14.0))
                    .top(px((f32::from(canvas_size.height) - 48.0).max(0.0) * 0.5))
                    .w(px(38.0))
                    .h(px(48.0))
                    .rounded(px(8.0))
                    .bg(rgba(0x00000044))
                    .hover(|s| s.bg(rgba(0x00000088)))
                    .text_color(gpui::white())
                    .text_xl()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, window, cx| this.prev_image(window, cx)))
                    .child("‹"),
            )
            .child(
                div()
                    .id("canvas-next-btn")
                    .absolute()
                    .right(px(14.0))
                    .top(px((f32::from(canvas_size.height) - 48.0).max(0.0) * 0.5))
                    .w(px(38.0))
                    .h(px(48.0))
                    .rounded(px(8.0))
                    .bg(rgba(0x00000044))
                    .hover(|s| s.bg(rgba(0x00000088)))
                    .text_color(gpui::white())
                    .text_xl()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, window, cx| this.next_image(window, cx)))
                    .child("›"),
            )
        })
        // Toast notification banner
        .when_some(viewer.toast_message.clone(), |el, msg| {
            el.child(
                div()
                    .absolute()
                    .top(px(16.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(6.0))
                            .rounded(px(999.0))
                            .bg(theme.overlay_bg)
                            .border_1()
                            .border_color(theme.border)
                            .text_color(gpui::white())
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .shadow_md()
                            .child(msg),
                    ),
            )
        })
}

fn render_canvas_content(
    viewer: &ImageViewer,
    theme: Theme,
    canvas_size: Size<Pixels>,
    effective_zoom: f32,
    cx: &mut Context<ImageViewer>,
) -> AnyElement {
    if let Some(err) = &viewer.error_message {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .child(
                div()
                    .px(px(24.0))
                    .py(px(18.0))
                    .rounded(px(10.0))
                    .bg(theme.panel_bg)
                    .border_1()
                    .border_color(theme.danger)
                    .max_w(px(480.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.danger)
                            .child("Unable to Display Image"),
                    )
                    .child(div().text_xs().text_color(theme.text_muted).child(err.clone())),
            )
            .into_any_element();
    }

    if let Some(current) = &viewer.current {
        let disp_w = (current.display_width as f32) * effective_zoom;
        let disp_h = (current.display_height as f32) * effective_zoom;

        let cw = f32::from(canvas_size.width);
        let ch = f32::from(canvas_size.height);
        let left = (cw - disp_w) * 0.5 + f32::from(viewer.pan_offset.x);
        let top = (ch - disp_h) * 0.5 + f32::from(viewer.pan_offset.y);

        return div()
            .size_full()
            .relative()
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(disp_w))
                    .h(px(disp_h))
                    .shadow_lg()
                    .when(viewer.show_checkerboard, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .child(render_checkerboard(
                                    theme.checker_light,
                                    theme.checker_dark,
                                )),
                        )
                    })
                    .child(
                        img(current.render_image.clone())
                            .w(px(disp_w))
                            .h(px(disp_h))
                            .object_fit(ObjectFit::Fill),
                    ),
            )
            .when(viewer.loading_path.is_some(), |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(16.0))
                        .right(px(16.0))
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.overlay_bg)
                        .text_color(gpui::white())
                        .text_xs()
                        .child("Loading..."),
                )
            })
            .into_any_element();
    }

    if viewer.loading_path.is_some() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(theme.text_muted)
            .child("Decoding image...")
            .into_any_element();
    }

    // Empty / Welcome Screen
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(18.0))
        .child(
            div()
                .w(px(460.0))
                .p(px(32.0))
                .rounded(px(14.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(16.0))
                .child(
                    div()
                        .text_2xl()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme.text)
                        .child("Simage"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_muted)
                        .text_center()
                        .child("GPU-accelerated image viewer inspired by ImageGlass.\nDrop an image or folder here to start viewing."),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .mt(px(6.0))
                        .child(
                            div()
                                .id("welcome-open-file")
                                .px(px(18.0))
                                .py(px(9.0))
                                .rounded(px(8.0))
                                .bg(theme.accent)
                                .text_color(gpui::white())
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_file_dialog(window, cx)
                                }))
                                .child("Open Image (Ctrl+O)"),
                        )
                        .child(
                            div()
                                .id("welcome-open-folder")
                                .px(px(18.0))
                                .py(px(9.0))
                                .rounded(px(8.0))
                                .bg(theme.surface)
                                .hover(move |s| s.bg(theme.surface_hover))
                                .text_color(theme.text)
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_folder_dialog(window, cx)
                                }))
                                .child("Open Folder"),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .mt(px(8.0))
                        .pt(px(12.0))
                        .border_t_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("← / → / Space: Navigate   •   Scroll / + / −: Zoom   •   Drag: Pan")
                        .child("R / H / V: Rotate & Flip   •   B: Checkerboard   •   G: Gallery   •   ?: Help"),
                ),
        )
        .into_any_element()
}

fn info_row(label: &'static str, value: impl Into<SharedString>, theme: Theme) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .flex_row()
        .justify_between()
        .items_start()
        .gap(px(8.0))
        .py(px(4.0))
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .flex_shrink_0()
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text)
                .text_right()
                .child(value.into()),
        )
}

fn render_info_panel(
    viewer: &ImageViewer,
    theme: Theme,
    effective_zoom: f32,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    div()
        .w(px(INFO_PANEL_WIDTH))
        .h_full()
        .bg(theme.panel_bg)
        .border_l_1()
        .border_color(theme.border)
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .pb(px(8.0))
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Image Properties"),
                )
                .child(
                    div()
                        .id("close-info-btn")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .hover(move |s| s.bg(theme.surface_hover))
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_info(cx)))
                        .child("✕"),
                ),
        )
        .child(match &viewer.current {
            Some(current) => {
                let info = &current.decoded.info;
                let meta = &current.file_meta;
                let transform_desc = format!(
                    "{}°{}{}",
                    viewer.transform.rotation,
                    if viewer.transform.flip_h { " · FlipH" } else { "" },
                    if viewer.transform.flip_v { " · FlipV" } else { "" },
                );

                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(info_row("File", meta.file_name.clone(), theme))
                    .child(info_row("Format", info.format_name.clone(), theme))
                    .child(info_row(
                        "Dimensions",
                        format!("{} × {} px", info.width, info.height),
                        theme,
                    ))
                    .child(info_row(
                        "Megapixels",
                        format!("{:.2} MP", info.megapixels()),
                        theme,
                    ))
                    .child(info_row("Aspect Ratio", info.aspect_ratio_str(), theme))
                    .child(info_row("Color", info.color_type.clone(), theme))
                    .child(info_row("Frames", info.frame_count.to_string(), theme))
                    .child(info_row(
                        "File Size",
                        format_file_size(meta.file_size_bytes),
                        theme,
                    ))
                    .child(info_row("Modified", meta.modified_str.clone(), theme))
                    .child(div().h(px(1.0)).my(px(6.0)).bg(theme.border))
                    .child(info_row(
                        "Zoom",
                        format!("{:.0}%", effective_zoom * 100.0),
                        theme,
                    ))
                    .child(info_row("Transform", transform_desc, theme))
                    .child(div().h(px(1.0)).my(px(6.0)).bg(theme.border))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child("Path"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text)
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(theme.surface)
                            .child(meta.full_path.clone()),
                    )
                    .child(
                        div()
                            .id("copy-path-btn")
                            .mt(px(6.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(theme.surface)
                            .hover(move |s| s.bg(theme.surface_hover))
                            .text_xs()
                            .text_center()
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_current_path(cx)))
                            .child("Copy Full Path (Ctrl+Shift+C)"),
                    )
                    .into_any_element()
            }
            None => div()
                .text_xs()
                .text_color(theme.text_muted)
                .child("No image loaded.")
                .into_any_element(),
        })
}

fn render_gallery(
    viewer: &ImageViewer,
    theme: Theme,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let total = viewer.library.len();
    let current_idx = viewer.library.current_index.unwrap_or(0);
    // Render a centered window of thumbnails around the active image for smooth performance even in 10k-image folders
    let radius = 14usize;
    let start = current_idx.saturating_sub(radius);
    let end = (current_idx + radius + 1).min(total);

    div()
        .id("simage-gallery")
        .h(px(GALLERY_HEIGHT))
        .w_full()
        .px(px(12.0))
        .bg(theme.panel_bg)
        .border_t_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .overflow_hidden()
        .children((start..end).map(|idx| {
            let path = &viewer.library.files[idx];
            let is_active = Some(idx) == viewer.library.current_index;
            let thumb = viewer.thumbnails.get(path).cloned();
            let file_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();

            div()
                .id(("gallery-item", idx))
                .w(px(74.0))
                .h(px(74.0))
                .rounded(px(7.0))
                .p(px(3.0))
                .bg(if is_active {
                    theme.accent_soft
                } else {
                    theme.surface
                })
                .border_2()
                .border_color(if is_active {
                    theme.accent
                } else {
                    theme.border
                })
                .hover(move |s| s.border_color(theme.accent))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_index(idx, window, cx);
                }))
                .child(match thumb {
                    Some(render_img) => img(render_img)
                        .size_full()
                        .rounded(px(4.0))
                        .object_fit(ObjectFit::Cover)
                        .into_any_element(),
                    None => div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .overflow_hidden()
                        .child(file_name.chars().take(6).collect::<String>())
                        .into_any_element(),
                })
        }))
}

fn render_status_bar(
    viewer: &ImageViewer,
    theme: Theme,
    effective_zoom: f32,
) -> impl IntoElement {
    let left_items: Vec<String> = match &viewer.current {
        Some(current) => {
            let idx_str = viewer
                .library
                .current_index
                .map(|i| format!("{} / {}", i + 1, viewer.library.len()))
                .unwrap_or_else(|| "1 / 1".to_string());
            vec![
                idx_str,
                current.file_meta.file_name.clone(),
                format!("{} × {}", current.display_width, current.display_height),
                current.decoded.info.format_name.clone(),
                format_file_size(current.file_meta.file_size_bytes),
            ]
        }
        None => vec!["Ready — Drop an image or press Ctrl+O".to_string()],
    };

    let mode_label = match viewer.zoom_mode {
        ZoomMode::FitToWindow => "Fit",
        ZoomMode::ActualSize => "1:1",
        ZoomMode::Custom => "Custom",
    };

    div()
        .h(px(STATUSBAR_HEIGHT))
        .w_full()
        .px(px(12.0))
        .bg(theme.toolbar_bg)
        .border_t_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .text_xs()
        .text_color(theme.text_muted)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .children(left_items.into_iter().enumerate().map(|(i, text)| {
                    let color = if i == 1 { theme.text } else { theme.text_muted };
                    div().text_color(color).child(text)
                })),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .when(!viewer.transform.is_identity(), |el| {
                    el.child(
                        div()
                            .text_color(theme.accent)
                            .child(format!("{}°", viewer.transform.rotation)),
                    )
                })
                .when(viewer.slideshow_active, |el| {
                    el.child(div().text_color(theme.accent).child("SLIDESHOW"))
                })
                .when(viewer.zoom_locked, |el| {
                    el.child(div().text_color(theme.accent).child("LOCKED"))
                })
                .child(div().child(mode_label))
                .child(
                    div()
                        .text_color(theme.text)
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(format!("{:.0}%", effective_zoom * 100.0)),
                ),
        )
}

fn render_help_overlay(theme: Theme, cx: &mut Context<ImageViewer>) -> impl IntoElement {
    let shortcuts = [
        ("Ctrl + O / Ctrl + Shift + O", "Open image / Open folder"),
        ("← / → / Space / Backspace", "Previous / Next image"),
        ("Home / End", "First / Last image"),
        ("Mouse Wheel / + / −", "Zoom in / Zoom out"),
        ("0 or F / 1 / Double-Click", "Fit to window / 100% / Toggle"),
        ("L", "Lock zoom across images"),
        ("R or . / Ctrl+L or ,", "Rotate clockwise / counter-clockwise"),
        ("H / V", "Flip horizontal / vertical"),
        ("B", "Toggle transparency checkerboard"),
        ("G / I", "Toggle gallery strip / Info panel"),
        ("T", "Toggle Dark / Light theme"),
        ("S or F12", "Start / Stop slideshow"),
        ("F11", "Toggle fullscreen frameless mode"),
        ("F5", "Reload current image"),
        ("Delete / Ctrl + E", "Move to Recycle Bin / Reveal in Explorer"),
        ("F1 or ? / Esc", "Toggle help / Close overlay"),
    ];

    div()
        .id("help-backdrop")
        .absolute()
        .inset_0()
        .bg(theme.overlay_bg)
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _, _, cx| this.toggle_help(cx)))
        .child(
            div()
                .w(px(500.0))
                .p(px(22.0))
                .rounded(px(12.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .pb(px(8.0))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .text_base()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("Simage Keyboard Shortcuts"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("Press Esc or click outside to close"),
                        ),
                )
                .children(shortcuts.into_iter().map(|(keys, desc)| {
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .py(px(2.0))
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme.surface)
                                .text_xs()
                                .text_color(theme.accent)
                                .child(keys),
                        )
                        .child(div().text_xs().text_color(theme.text).child(desc))
                })),
        )
}
