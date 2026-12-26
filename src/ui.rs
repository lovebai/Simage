use crate::i18n::Strings;
use crate::image_loader::BackdropHint;
use crate::library::format_file_size;
use crate::settings::SettingsTab;
use crate::theme::Theme;
use crate::viewer::{CropAspect, ImageViewer, ZoomMode};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, ExternalPaths, Hsla, IntoElement, MouseButton,
    ObjectFit, Pixels, Point, SharedString, Size, Window, canvas, div, fill, img, prelude::*, px,
    rgba, size, svg,
};

pub const TOOLBAR_HEIGHT: f32 = 44.0;
pub const GALLERY_HEIGHT: f32 = 96.0;
pub const GALLERY_VISIBLE_COUNT: usize = 9;
pub const STATUSBAR_HEIGHT: f32 = 28.0;

/// Compute how many 74px thumbnails (+8px gap, 24px total horizontal padding) fit in `viewport_width`.
pub fn gallery_max_visible(viewport_width: f32) -> usize {
    let avail = (viewport_width - 24.0 + 8.0).max(82.0);
    ((avail / 82.0).floor() as usize).clamp(1, GALLERY_VISIBLE_COUNT)
}

/// Compute the `[start, end)` slice of gallery items centered around `current_idx`,
/// clamped to `[0, total)` so up to `max_count` thumbnails are shown even near list edges.
pub fn gallery_visible_range(current_idx: usize, total: usize, max_count: usize) -> (usize, usize) {
    if total == 0 || max_count == 0 {
        return (0, 0);
    }
    let count = max_count.min(total);
    let half = count / 2;
    let mut start = current_idx.saturating_sub(half);
    let mut end = start + count;
    if end > total {
        end = total;
        start = end.saturating_sub(count);
    }
    (start, end)
}
pub const INFO_PANEL_WIDTH: f32 = 280.0;
pub const CANVAS_FIT_PADDING: f32 = 28.0;

pub fn render_viewer(
    viewer: &mut ImageViewer,
    window: &mut Window,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    if viewer.needs_window_fit {
        viewer.needs_window_fit = false;
        viewer.schedule_window_fit(window, cx);
    }

    let theme = viewer.theme();
    let s = viewer.s();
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
    viewer.last_canvas_origin = Point::new(px(0.0), px(toolbar_h));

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
            el.child(render_toolbar(viewer, theme, s, effective_zoom, cx))
        })
        // 2. Main workspace (Canvas + optional Info drawer)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .relative()
                .child(render_canvas(
                    viewer,
                    theme,
                    s,
                    canvas_size,
                    effective_zoom,
                    cx,
                ))
                .when(viewer.show_info && !viewer.frameless_mode, |el| {
                    el.child(render_info_panel(viewer, theme, s, effective_zoom, cx))
                }),
        )
        // 3. Bottom Thumbnail Gallery
        .when(
            viewer.show_gallery && !viewer.frameless_mode && !viewer.library.is_empty(),
            |el| el.child(render_gallery(viewer, f32::from(vp.width), theme, cx)),
        )
        // 4. Bottom Status Bar
        .when(!viewer.frameless_mode, |el| {
            el.child(render_status_bar(viewer, theme, s, effective_zoom, cx))
        })
        // 5. Window-level Right-Click Context Menu (renders above toolbar/gallery/statusbar)
        .when_some(viewer.context_menu_pos, |el, pos| {
            el.child(render_context_menu(viewer, pos, vp, theme, s, cx))
        })
        // 6. Save Overwrite Confirmation Modal
        .when(viewer.pending_save_confirm.is_some(), |el| {
            el.child(render_save_confirm_overlay(viewer, theme, s, cx))
        })
        // 7. Delete Confirmation Modal
        .when(viewer.pending_delete_confirm, |el| {
            el.child(render_delete_confirm_overlay(viewer, theme, s, cx))
        })
        // 8. Unsaved Edits Close Confirmation Modal
        .when(viewer.pending_close_confirm, |el| {
            el.child(render_close_confirm_overlay(viewer, theme, s, cx))
        })
        // 9. Batch Convert & Resize Export Modal
        .when(viewer.batch_export_open, |el| {
            el.child(render_batch_export_overlay(viewer, theme, s, cx))
        })
        // 10. Inline Filename Rename Modal
        .when(viewer.rename_open, |el| {
            el.child(render_rename_overlay(viewer, theme, s, cx))
        })
        // 11. Built-in Print Preview & Multi-page Print Modal
        .when(viewer.print_preview_open, |el| {
            el.child(render_print_preview_overlay(viewer, theme, s, cx))
        })
        // 12. In-window Settings Modal Overlay
        .when(viewer.settings_modal.open, |el| {
            el.child(crate::settings::render_settings_overlay(
                viewer, vp, theme, s, cx,
            ))
        })
}

struct ToolbarTooltip {
    text: SharedString,
    theme: Theme,
}

impl gpui::Render for ToolbarTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(9.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(self.theme.panel_bg)
            .border_1()
            .border_color(self.theme.border)
            .shadow_md()
            .text_xs()
            .text_color(self.theme.text)
            .child(self.text.clone())
    }
}

fn icon_btn(
    id: &'static str,
    icon_path: &'static str,
    tip: &'static str,
    active: bool,
    danger: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    let bg = if active {
        theme.accent_soft
    } else {
        rgba(0x00000000).into()
    };
    let fg = if active {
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
        .w(px(30.0))
        .h(px(30.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .cursor(CursorStyle::PointingHand)
        .hover(move |st| st.bg(hover_bg))
        .tooltip(move |_window, cx| {
            cx.new(|_| ToolbarTooltip {
                text: SharedString::from(tip),
                theme,
            })
            .into()
        })
        .child(svg().path(icon_path).size(px(15.0)).text_color(fg))
}

fn text_btn(
    id: &'static str,
    label: impl Into<SharedString>,
    tip: &'static str,
    active: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    let bg = if active {
        theme.accent_soft
    } else {
        rgba(0x00000000).into()
    };
    let fg = if active { theme.accent } else { theme.text };
    let hover_bg = if active {
        theme.accent_soft
    } else {
        theme.surface_hover
    };

    div()
        .id(id)
        .h(px(30.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .font_weight(gpui::FontWeight::MEDIUM)
        .cursor(CursorStyle::PointingHand)
        .hover(move |st| st.bg(hover_bg))
        .tooltip(move |_window, cx| {
            cx.new(|_| ToolbarTooltip {
                text: SharedString::from(tip),
                theme,
            })
            .into()
        })
        .child(label.into())
}

fn toolbar_divider(theme: Theme) -> impl IntoElement {
    div().w(px(1.0)).h(px(18.0)).mx(px(3.0)).bg(theme.border)
}

fn render_toolbar(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    effective_zoom: f32,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let zoom_pct = format!("{:.0}%", effective_zoom * 100.0);

    div()
        .id("simage-toolbar")
        .h(px(TOOLBAR_HEIGHT))
        .w_full()
        .px(px(8.0))
        .bg(theme.toolbar_bg)
        .border_b_1()
        .border_color(theme.border)
        .overflow_x_scroll()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        // Left & Center controls
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(
                    icon_btn("btn-open", "icons/open.svg", s.open_image, false, false, theme)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_file_dialog(window, cx)),
                        ),
                )
                .child(
                    icon_btn(
                        "btn-folder",
                        "icons/folder.svg",
                        s.open_folder,
                        false,
                        false,
                        theme,
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_folder_dialog(window, cx)),
                    ),
                )
                .child(
                    icon_btn(
                        "btn-save",
                        "icons/save.svg",
                        s.save,
                        viewer.has_unsaved_edits(),
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.request_save_overwrite(
                            this.crop_mode && this.crop_selection.is_some(),
                            cx,
                        )
                    })),
                )
                .child(
                    icon_btn(
                        "btn-save-as",
                        "icons/save_as.svg",
                        s.save_as,
                        false,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.save_as_dialog(
                            this.crop_mode && this.crop_selection.is_some(),
                            window,
                            cx,
                        )
                    })),
                )
                .child(
                    icon_btn("btn-print", "icons/print.svg", s.print, false, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.open_print_preview(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    icon_btn("btn-prev", "icons/prev.svg", s.prev, false, false, theme).on_click(
                        cx.listener(|this, _, window, cx| this.prev_image(window, cx)),
                    ),
                )
                .child(
                    icon_btn("btn-next", "icons/next.svg", s.next, false, false, theme).on_click(
                        cx.listener(|this, _, window, cx| this.next_image(window, cx)),
                    ),
                )
                .child(
                    icon_btn("btn-sort", "icons/sort.svg", s.sort_label, false, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.cycle_sort_mode(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    icon_btn(
                        "btn-rot-l",
                        "icons/rotate_left.svg",
                        s.rotate_left,
                        false,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.rotate_left(cx))),
                )
                .child(
                    icon_btn(
                        "btn-rot-r",
                        "icons/rotate_right.svg",
                        s.rotate_right,
                        false,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.rotate_right(cx))),
                )
                .child(
                    icon_btn(
                        "btn-flip-h",
                        "icons/flip_h.svg",
                        s.flip_h,
                        viewer.transform.flip_h,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.flip_horizontal(cx))),
                )
                .child(
                    icon_btn(
                        "btn-flip-v",
                        "icons/flip_v.svg",
                        s.flip_v,
                        viewer.transform.flip_v,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.flip_vertical(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    icon_btn(
                        "btn-zoom-out",
                        "icons/zoom_out.svg",
                        s.zoom_out,
                        false,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_by(0.8, cx))),
                )
                .child(
                    text_btn(
                        "btn-zoom-pct",
                        zoom_pct,
                        s.actual_size,
                        viewer.zoom_mode == ZoomMode::ActualSize,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.set_actual_size(cx))),
                )
                .child(
                    icon_btn(
                        "btn-zoom-in",
                        "icons/zoom_in.svg",
                        s.zoom_in,
                        false,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_by(1.25, cx))),
                )
                .child(
                    icon_btn(
                        "btn-fit",
                        "icons/fit.svg",
                        s.fit,
                        viewer.zoom_mode == ZoomMode::FitToWindow,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.set_fit_to_window(cx))),
                )
                .child(
                    icon_btn(
                        "btn-winfit",
                        "icons/window_fit.svg",
                        s.window_fit,
                        viewer.window_fit_mode,
                        false,
                        theme,
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.fit_window_to_image(window, cx)),
                    ),
                )
                .child(
                    icon_btn(
                        "btn-lock",
                        "icons/lock.svg",
                        s.lock_zoom,
                        viewer.zoom_locked,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_zoom_lock(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    icon_btn(
                        "btn-crop",
                        "icons/crop.svg",
                        s.crop,
                        viewer.crop_mode,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_crop_mode(cx))),
                )
                .child(
                    icon_btn(
                        "btn-picker",
                        "icons/pipette.svg",
                        s.color_picker,
                        viewer.color_picker_mode,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_color_picker(cx))),
                )
                .child(
                    icon_btn(
                        "btn-color-adjust",
                        "icons/adjust.svg",
                        s.adjust_title,
                        viewer.color_adjust_mode || !viewer.color_adjustments.is_identity(),
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_color_adjust_mode(cx))),
                )
                .child(
                    icon_btn(
                        "btn-batch-export",
                        "icons/convert.svg",
                        s.batch_title,
                        viewer.batch_export_open,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_batch_export(cx))),
                )
                .child(
                    icon_btn(
                        "btn-checker",
                        "icons/grid.svg",
                        s.checkerboard,
                        viewer.show_checkerboard,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_checkerboard(cx))),
                )
                .child(
                    icon_btn(
                        "btn-slideshow",
                        "icons/play.svg",
                        if viewer.slideshow_active {
                            s.stop_slideshow
                        } else {
                            s.slideshow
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
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(
                    icon_btn(
                        "btn-pin",
                        "icons/pin.svg",
                        s.pin_top,
                        viewer.always_on_top,
                        false,
                        theme,
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.toggle_always_on_top(window, cx)),
                    ),
                )
                .child(
                    icon_btn(
                        "btn-frameless",
                        "icons/frameless.svg",
                        s.frameless,
                        viewer.frameless_mode,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_frameless(window, cx))),
                )
                .child(
                    icon_btn(
                        "btn-gallery",
                        "icons/gallery.svg",
                        s.gallery,
                        viewer.show_gallery,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_gallery(cx))),
                )
                .child(
                    icon_btn(
                        "btn-info",
                        "icons/info.svg",
                        s.info,
                        viewer.show_info,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_info(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    icon_btn(
                        "btn-reveal",
                        "icons/explorer.svg",
                        s.reveal,
                        false,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.reveal_current(cx))),
                )
                .child(
                    icon_btn("btn-trash", "icons/trash.svg", s.delete, false, true, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.request_trash_current(cx))),
                )
                .child(toolbar_divider(theme))
                .child(
                    text_btn(
                        "btn-lang",
                        viewer.language.short_label(),
                        s.switch_lang,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_language(cx))),
                )
                .child(
                    icon_btn(
                        "btn-theme",
                        "icons/sun_moon.svg",
                        s.switch_theme,
                        false,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_theme(window, cx))),
                )
                .child(
                    icon_btn(
                        "btn-settings",
                        "icons/settings.svg",
                        s.settings,
                        false,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_settings(SettingsTab::General, window, cx)
                    })),
                )
                .child(
                    // Subtle mode label hint when Crop or Color Picker is active
                    div().when(viewer.crop_mode || viewer.color_picker_mode, |el| {
                        let txt = if viewer.crop_mode {
                            s.crop
                        } else {
                            s.color_picker
                        };
                        el.ml(px(4.0))
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme.accent_soft)
                            .text_xs()
                            .text_color(theme.accent)
                            .child(txt)
                    }),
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
            let min_tile = (w.max(h) / 96.0).max(12.0);
            let tile = min_tile.ceil();

            window.paint_quad(fill(bounds, dark));

            let cols = (w / tile).ceil() as usize;
            let rows = (h / tile).ceil() as usize;
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);

            for r in 0..rows {
                let y = oy + (r as f32) * tile;
                let cell_h = (oy + h - y).min(tile);
                let mut c = r % 2;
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
    s: Strings,
    canvas_size: Size<Pixels>,
    effective_zoom: f32,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let cursor = if viewer.crop_mode {
        if viewer.crop_drag_mode == Some(crate::viewer::CropDragMode::Move) {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::Crosshair
        }
    } else if viewer.color_picker_mode {
        CursorStyle::Crosshair
    } else if viewer.is_dragging {
        CursorStyle::ClosedHand
    } else if viewer.current.is_some() {
        CursorStyle::OpenHand
    } else {
        CursorStyle::Arrow
    };

    let has_multiple = viewer.library.len() > 1 && !viewer.crop_mode;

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
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(ImageViewer::handle_right_mouse_down),
        )
        .on_mouse_move(cx.listener(ImageViewer::handle_mouse_move))
        .on_mouse_up(MouseButton::Left, cx.listener(ImageViewer::handle_mouse_up))
        // Main content
        .child(render_canvas_content(
            viewer,
            theme,
            s,
            canvas_size,
            effective_zoom,
            cx,
        ))
        // Floating Prev / Next buttons on edges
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
                    .hover(|st| st.bg(rgba(0x00000088)))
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
                    .hover(|st| st.bg(rgba(0x00000088)))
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
        // Floating Color Picker HUD
        .when(viewer.color_picker_mode, |el| {
            el.child(render_color_picker_hud(viewer, theme, s, cx))
        })
        // Floating Color Adjustments HUD
        .when(viewer.color_adjust_mode, |el| {
            el.child(render_color_adjust_hud(viewer, theme, s, cx))
        })
        // Floating Crop Action Bar
        .when(viewer.crop_mode, |el| {
            el.child(render_crop_bar(viewer, theme, s, cx))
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
    s: Strings,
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
                    .max_w(px(520.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.danger)
                            .child(s.error_title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(if viewer.error_needs_heif_plugin {
                                s.error_heif_decode_hint.to_string()
                            } else {
                                err.clone()
                            }),
                    )
                    .when(viewer.error_needs_heif_plugin, |el| {
                        let installing = viewer.installing_heif_plugin;
                        el.child(
                            div()
                                .id("install-heif-plugin-btn")
                                .mt(px(6.0))
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(if installing {
                                    theme.surface
                                } else {
                                    theme.accent
                                })
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(if installing {
                                    theme.text_muted
                                } else {
                                    gpui::white()
                                })
                                .cursor(if installing {
                                    CursorStyle::Arrow
                                } else {
                                    CursorStyle::PointingHand
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.install_heif_plugin(window, cx);
                                }))
                                .child(if installing {
                                    s.heif_installing
                                } else {
                                    s.heif_install_btn
                                }),
                        )
                    }),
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

        let crop_box_ui = if viewer.crop_mode {
            viewer.crop_selection.map(|rect| {
                let scale_x = disp_w / (current.display_width.max(1) as f32);
                let scale_y = disp_h / (current.display_height.max(1) as f32);
                let bx = rect.x as f32 * scale_x;
                let by = rect.y as f32 * scale_y;
                let bw = rect.width as f32 * scale_x;
                let bh = rect.height as f32 * scale_y;
                (bx, by, bw, bh, rect.width, rect.height)
            })
        } else {
            None
        };

        let backdrop_hint = current.decoded.info.backdrop_hint;
        let (checker_light, checker_dark, solid_backdrop): (Hsla, Hsla, Option<Hsla>) =
            match backdrop_hint {
                BackdropHint::Light => (
                    gpui::rgb(0xf8fafc).into(),
                    gpui::rgb(0xe2e8f0).into(),
                    Some(gpui::rgb(0xf8fafc).into()),
                ),
                BackdropHint::Dark => (
                    gpui::rgb(0x2a2e37).into(),
                    gpui::rgb(0x1f2229).into(),
                    Some(gpui::rgb(0x1b1e24).into()),
                ),
                BackdropHint::Auto => (theme.checker_light, theme.checker_dark, None),
            };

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
                        el.child(div().absolute().inset_0().child(render_checkerboard(
                            checker_light,
                            checker_dark,
                        )))
                    })
                    .when(!viewer.show_checkerboard, |el| {
                        el.when_some(solid_backdrop, |el, bg| el.bg(bg))
                    })
                    .child({
                        let display_img = if viewer.anim_paused {
                            viewer
                                .anim_paused_frame
                                .clone()
                                .unwrap_or_else(|| current.render_image.clone())
                        } else {
                            current.render_image.clone()
                        };
                        let img_id = display_img.id.0;
                        img(display_img)
                            .id(("canvas-main-image", img_id))
                            .w(px(disp_w))
                            .h(px(disp_h))
                            .object_fit(ObjectFit::Fill)
                    })
                    // Crop visual mask + selection box
                    .when_some(crop_box_ui, |el, (bx, by, bw, bh, pw, ph)| {
                        let mask = rgba(0x00000088);
                        el
                            // Top mask
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .w(px(disp_w))
                                    .h(px(by.max(0.0)))
                                    .bg(mask),
                            )
                            // Bottom mask
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(by + bh))
                                    .w(px(disp_w))
                                    .h(px((disp_h - by - bh).max(0.0)))
                                    .bg(mask),
                            )
                            // Left mask
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(by))
                                    .w(px(bx.max(0.0)))
                                    .h(px(bh))
                                    .bg(mask),
                            )
                            // Right mask
                            .child(
                                div()
                                    .absolute()
                                    .left(px(bx + bw))
                                    .top(px(by))
                                    .w(px((disp_w - bx - bw).max(0.0)))
                                    .h(px(bh))
                                    .bg(mask),
                            )
                            // Selection frame + size badge (draggable to reposition)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(bx))
                                    .top(px(by))
                                    .w(px(bw))
                                    .h(px(bh))
                                    .border_2()
                                    .border_color(theme.accent)
                                    .cursor(
                                        if viewer.crop_drag_mode
                                            == Some(crate::viewer::CropDragMode::Move)
                                        {
                                            CursorStyle::ClosedHand
                                        } else {
                                            CursorStyle::OpenHand
                                        },
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(4.0))
                                            .left(px(4.0))
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(theme.overlay_bg)
                                            .text_xs()
                                            .text_color(gpui::white())
                                            .child(format!("{} × {} px", pw, ph)),
                                    ),
                            )
                    }),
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
                        .child(s.loading),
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
            .child(s.decoding)
            .into_any_element();
    }

    // Welcome Screen
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(18.0))
        .child(
            div()
                .w(px(500.0))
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
                    img("icons/app_logo.png")
                        .w(px(64.0))
                        .h(px(64.0))
                        .rounded(px(14.0)),
                )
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
                        .child(s.welcome_subtitle),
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
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_file_dialog(window, cx)
                                }))
                                .child(s.welcome_open_image),
                        )
                        .child(
                            div()
                                .id("welcome-open-folder")
                                .px(px(18.0))
                                .py(px(9.0))
                                .rounded(px(8.0))
                                .bg(theme.surface)
                                .hover(move |st| st.bg(theme.surface_hover))
                                .text_color(theme.text)
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .cursor(CursorStyle::PointingHand)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_folder_dialog(window, cx)
                                }))
                                .child(s.welcome_open_folder),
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
                        .child(s.welcome_hint_1)
                        .child(s.welcome_hint_2)
                        .child(
                            div()
                                .id("welcome-github-link")
                                .mt(px(6.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .gap(px(6.0))
                                .text_xs()
                                .text_color(theme.accent)
                                .cursor(CursorStyle::PointingHand)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, _, _| this.open_github_repo()))
                                .child(
                                    svg()
                                        .path("icons/github.svg")
                                        .size(px(14.0))
                                        .text_color(theme.accent),
                                )
                                .child(s.github_repo),
                        ),
                ),
        )
        .into_any_element()
}

fn render_color_adjust_hud(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let adj = viewer.color_adjustments;
    let stepper = |id_prefix: &'static str,
                   label: &'static str,
                   val: i16,
                   on_minus: Box<dyn Fn(&mut ImageViewer, &gpui::ClickEvent, &mut Window, &mut Context<ImageViewer>)>,
                   on_plus: Box<dyn Fn(&mut ImageViewer, &gpui::ClickEvent, &mut Window, &mut Context<ImageViewer>)>| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(div().text_xs().text_color(theme.text_muted).child(label))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id((id_prefix, 0u32))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded(px(4.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(theme.text)
                            .cursor(CursorStyle::PointingHand)
                            .hover(|h| h.bg(theme.surface_hover))
                            .on_click(cx.listener(move |this, ev, win, cx| on_minus(this, ev, win, cx)))
                            .child("-"),
                    )
                    .child(
                        div()
                            .w(px(36.0))
                            .text_center()
                            .text_xs()
                            .text_color(if val != 0 { theme.accent } else { theme.text })
                            .child(format!("{:+}", val)),
                    )
                    .child(
                        div()
                            .id((id_prefix, 1u32))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded(px(4.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(theme.text)
                            .cursor(CursorStyle::PointingHand)
                            .hover(|h| h.bg(theme.surface_hover))
                            .on_click(cx.listener(move |this, ev, win, cx| on_plus(this, ev, win, cx)))
                            .child("+"),
                    ),
            )
    };

    div()
        .absolute()
        .top(px(14.0))
        .right(px(14.0))
        .w(px(230.0))
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(theme.panel_bg)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(s.adjust_title),
                )
                .child(
                    div()
                        .id("adjust-close-btn")
                        .px(px(4.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|h| h.text_color(theme.text))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_color_adjust_mode(cx)))
                        .child("✕"),
                ),
        )
        .child(stepper(
            "adj-bright",
            s.adjust_brightness,
            adj.brightness,
            Box::new(|this, _, _, cx| this.adjust_brightness(-10, cx)),
            Box::new(|this, _, _, cx| this.adjust_brightness(10, cx)),
        ))
        .child(stepper(
            "adj-contrast",
            s.adjust_contrast,
            adj.contrast,
            Box::new(|this, _, _, cx| this.adjust_contrast(-10, cx)),
            Box::new(|this, _, _, cx| this.adjust_contrast(10, cx)),
        ))
        .child(stepper(
            "adj-sat",
            s.adjust_saturation,
            adj.saturation,
            Box::new(|this, _, _, cx| this.adjust_saturation(-10, cx)),
            Box::new(|this, _, _, cx| this.adjust_saturation(10, cx)),
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .pt(px(2.0))
                .child(
                    div()
                        .id("adj-grayscale")
                        .flex_1()
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(if adj.grayscale { theme.accent_soft } else { theme.surface })
                        .border_1()
                        .border_color(if adj.grayscale { theme.accent } else { theme.border })
                        .text_center()
                        .text_xs()
                        .text_color(if adj.grayscale { theme.accent } else { theme.text })
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_grayscale(cx)))
                        .child(s.adjust_grayscale),
                )
                .child(
                    div()
                        .id("adj-invert")
                        .flex_1()
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(if adj.invert { theme.accent_soft } else { theme.surface })
                        .border_1()
                        .border_color(if adj.invert { theme.accent } else { theme.border })
                        .text_center()
                        .text_xs()
                        .text_color(if adj.invert { theme.accent } else { theme.text })
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_invert(cx)))
                        .child(s.adjust_invert),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .pt(px(2.0))
                .child(
                    div()
                        .id("adj-reset")
                        .flex_1()
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_center()
                        .text_xs()
                        .text_color(theme.text)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|h| h.bg(theme.surface_hover))
                        .on_click(cx.listener(|this, _, _, cx| this.reset_color_adjustments(cx)))
                        .child(s.adjust_reset),
                )
                .child(
                    div()
                        .id("adj-save-as")
                        .flex_1()
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.accent)
                        .text_center()
                        .text_xs()
                        .text_color(gpui::white())
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_as_dialog(false, window, cx)
                        }))
                        .child(s.save_as),
                ),
        )
}

fn render_batch_export_overlay(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    use crate::batch_export::{ExportFormat, ExportScope, ResizePreset};

    let opts = &viewer.batch_export_opts;
    let is_zh = viewer.language == crate::i18n::Language::Zh;
    let total_in_folder = viewer.library.len();
    let out_dir_text = opts
        .output_dir
        .as_ref()
        .map(|p| crate::library::clean_display_path(p))
        .unwrap_or_else(|| s.batch_output_same.to_string());
    let running = viewer.batch_export_running;

    div()
        .id("batch-export-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .w(px(460.0))
                .p(px(18.0))
                .rounded(px(12.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(s.batch_title),
                        )
                        .child(
                            div()
                                .id("batch-close-x")
                                .px(px(6.0))
                                .text_xs()
                                .text_color(theme.text_muted)
                                .cursor(CursorStyle::PointingHand)
                                .hover(|h| h.text_color(theme.text))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if !this.batch_export_running {
                                        this.toggle_batch_export(cx);
                                    }
                                }))
                                .child("✕"),
                        ),
                )
                // Scope
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_xs().text_color(theme.text_muted).child(s.batch_scope))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("batch-scope-cur")
                                        .flex_1()
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(if opts.scope == ExportScope::Current {
                                            theme.accent_soft
                                        } else {
                                            theme.surface
                                        })
                                        .border_1()
                                        .border_color(if opts.scope == ExportScope::Current {
                                            theme.accent
                                        } else {
                                            theme.border
                                        })
                                        .text_center()
                                        .text_xs()
                                        .text_color(if opts.scope == ExportScope::Current {
                                            theme.accent
                                        } else {
                                            theme.text
                                        })
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_export_scope(ExportScope::Current, cx);
                                        }))
                                        .child(s.batch_scope_current),
                                )
                                .child(
                                    div()
                                        .id("batch-scope-all")
                                        .flex_1()
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(if opts.scope == ExportScope::AllInFolder {
                                            theme.accent_soft
                                        } else {
                                            theme.surface
                                        })
                                        .border_1()
                                        .border_color(if opts.scope == ExportScope::AllInFolder {
                                            theme.accent
                                        } else {
                                            theme.border
                                        })
                                        .text_center()
                                        .text_xs()
                                        .text_color(if opts.scope == ExportScope::AllInFolder {
                                            theme.accent
                                        } else {
                                            theme.text
                                        })
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_export_scope(ExportScope::AllInFolder, cx);
                                        }))
                                        .child(format!("{} ({})", s.batch_scope_all, total_in_folder)),
                                ),
                        ),
                )
                // Format
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_xs().text_color(theme.text_muted).child(s.batch_format))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(ExportFormat::ALL.iter().copied().enumerate().map(
                                    |(idx, fmt)| {
                                        let active = opts.format == fmt;
                                        div()
                                            .id(("batch-fmt", idx))
                                            .px(px(10.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(if active { theme.accent_soft } else { theme.surface })
                                            .border_1()
                                            .border_color(if active { theme.accent } else { theme.border })
                                            .text_xs()
                                            .text_color(if active { theme.accent } else { theme.text })
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_export_format(fmt, cx);
                                            }))
                                            .child(fmt.label())
                                    },
                                )),
                        ),
                )
                // JPEG Quality (conditional)
                .when(opts.format.supports_quality(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(div().text_xs().text_color(theme.text_muted).child(s.batch_quality))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(6.0))
                                    .children([75u8, 85, 90, 95, 100].into_iter().map(|q| {
                                        let active = opts.jpeg_quality == q;
                                        div()
                                            .id(("batch-qual", q as usize))
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .bg(if active { theme.accent_soft } else { theme.surface })
                                            .border_1()
                                            .border_color(if active { theme.accent } else { theme.border })
                                            .text_xs()
                                            .text_color(if active { theme.accent } else { theme.text })
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_export_quality(q, cx);
                                            }))
                                            .child(format!("{}%", q))
                                    })),
                            ),
                    )
                })
                // Resize preset
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_xs().text_color(theme.text_muted).child(s.batch_resize))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(ResizePreset::ALL.iter().copied().enumerate().map(
                                    |(idx, preset)| {
                                        let active = opts.resize == preset;
                                        div()
                                            .id(("batch-resize", idx))
                                            .px(px(9.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .bg(if active { theme.accent_soft } else { theme.surface })
                                            .border_1()
                                            .border_color(if active { theme.accent } else { theme.border })
                                            .text_xs()
                                            .text_color(if active { theme.accent } else { theme.text })
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_export_resize(preset, cx);
                                            }))
                                            .child(preset.label(is_zh))
                                    },
                                )),
                        ),
                )
                // Output folder
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_xs().text_color(theme.text_muted).child(s.batch_output_dir))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .px(px(8.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(theme.surface)
                                        .border_1()
                                        .border_color(theme.border)
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .overflow_hidden()
                                        .child(out_dir_text),
                                )
                                .child(
                                    div()
                                        .id("batch-choose-dir")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(theme.surface)
                                        .border_1()
                                        .border_color(theme.border)
                                        .text_xs()
                                        .text_color(theme.text)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(|h| h.bg(theme.surface_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.choose_export_output_dir(window, cx);
                                        }))
                                        .child(s.batch_choose_dir),
                                ),
                        ),
                )
                // Footer actions
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .pt(px(4.0))
                        .child(
                            div()
                                .id("batch-cancel")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if !this.batch_export_running {
                                        this.toggle_batch_export(cx);
                                    }
                                }))
                                .child(s.crop_cancel),
                        )
                        .child(
                            div()
                                .id("batch-run")
                                .px(px(16.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.accent)
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_batch_export(cx);
                                }))
                                .child(if running { s.batch_running } else { s.batch_start }),
                        ),
                ),
        )
}

fn render_rename_overlay(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    div()
        .id("rename-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .w(px(400.0))
                .p(px(18.0))
                .rounded(px(12.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(s.rename_title),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex_1()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.accent)
                                .text_xs()
                                .text_color(theme.text)
                                .child(format!("{}|", viewer.rename_input)),
                        )
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(viewer.rename_ext.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("rename-cancel")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_rename(cx)))
                                .child(s.crop_cancel),
                        )
                        .child(
                            div()
                                .id("rename-confirm")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.accent)
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.confirm_rename(window, cx);
                                }))
                                .child(s.rename_ok),
                        ),
                ),
        )
}

fn render_print_preview_overlay(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let total_in_folder = viewer.library.len();
    let print_all = viewer.print_all_in_folder;
    let fit_cover = viewer.print_fit_cover;
    let margin_idx = viewer.print_margin_idx;
    let running = viewer.print_running;
    let paper_pad = match margin_idx {
        1 => px(8.0),
        2 => px(0.0),
        _ => px(16.0),
    };
    let preview_img = viewer.current.as_ref().map(|c| c.render_image.clone());

    div()
        .id("print-preview-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .w(px(580.0))
                .p(px(18.0))
                .rounded(px(12.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(s.print_preview_title),
                        )
                        .child(
                            div()
                                .id("print-preview-close")
                                .px(px(6.0))
                                .text_xs()
                                .text_color(theme.text_muted)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_print_preview(cx);
                                }))
                                .child("✕"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(16.0))
                        // Left: Controls
                        .child(
                            div()
                                .w(px(260.0))
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                // Scope
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(div().text_xs().text_color(theme.text_muted).child(s.batch_scope))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .id("print-scope-cur")
                                                        .flex_1()
                                                        .py(px(5.0))
                                                        .rounded(px(6.0))
                                                        .bg(if !print_all { theme.accent_soft } else { theme.surface })
                                                        .border_1()
                                                        .border_color(if !print_all { theme.accent } else { theme.border })
                                                        .text_center()
                                                        .text_xs()
                                                        .text_color(if !print_all { theme.accent } else { theme.text })
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.print_all_in_folder = false;
                                                            cx.notify();
                                                        }))
                                                        .child(s.batch_scope_current),
                                                )
                                                .child(
                                                    div()
                                                        .id("print-scope-all")
                                                        .flex_1()
                                                        .py(px(5.0))
                                                        .rounded(px(6.0))
                                                        .bg(if print_all { theme.accent_soft } else { theme.surface })
                                                        .border_1()
                                                        .border_color(if print_all { theme.accent } else { theme.border })
                                                        .text_center()
                                                        .text_xs()
                                                        .text_color(if print_all { theme.accent } else { theme.text })
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.print_all_in_folder = true;
                                                            cx.notify();
                                                        }))
                                                        .child(format!("{} ({})", s.batch_scope_all, total_in_folder)),
                                                ),
                                        ),
                                )
                                // Fit mode
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(div().text_xs().text_color(theme.text_muted).child(s.print_fit))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .id("print-fit-contain")
                                                        .flex_1()
                                                        .py(px(5.0))
                                                        .rounded(px(6.0))
                                                        .bg(if !fit_cover { theme.accent_soft } else { theme.surface })
                                                        .border_1()
                                                        .border_color(if !fit_cover { theme.accent } else { theme.border })
                                                        .text_center()
                                                        .text_xs()
                                                        .text_color(if !fit_cover { theme.accent } else { theme.text })
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.print_fit_cover = false;
                                                            cx.notify();
                                                        }))
                                                        .child(s.print_fit_contain),
                                                )
                                                .child(
                                                    div()
                                                        .id("print-fit-cover")
                                                        .flex_1()
                                                        .py(px(5.0))
                                                        .rounded(px(6.0))
                                                        .bg(if fit_cover { theme.accent_soft } else { theme.surface })
                                                        .border_1()
                                                        .border_color(if fit_cover { theme.accent } else { theme.border })
                                                        .text_center()
                                                        .text_xs()
                                                        .text_color(if fit_cover { theme.accent } else { theme.text })
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.print_fit_cover = true;
                                                            cx.notify();
                                                        }))
                                                        .child(s.print_fit_cover),
                                                ),
                                        ),
                                )
                                // Margin
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(div().text_xs().text_color(theme.text_muted).child(s.print_margin))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(6.0))
                                                .children(
                                                    [
                                                        (0u8, s.print_margin_normal),
                                                        (1u8, s.print_margin_narrow),
                                                        (2u8, s.print_margin_none),
                                                    ]
                                                    .into_iter()
                                                    .map(|(idx, lbl)| {
                                                        let active = margin_idx == idx;
                                                        div()
                                                            .id(("print-margin", idx as usize))
                                                            .flex_1()
                                                            .py(px(5.0))
                                                            .rounded(px(6.0))
                                                            .bg(if active { theme.accent_soft } else { theme.surface })
                                                            .border_1()
                                                            .border_color(if active { theme.accent } else { theme.border })
                                                            .text_center()
                                                            .text_xs()
                                                            .text_color(if active { theme.accent } else { theme.text })
                                                            .cursor(CursorStyle::PointingHand)
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.print_margin_idx = idx;
                                                                cx.notify();
                                                            }))
                                                            .child(lbl)
                                                    }),
                                                ),
                                        ),
                                ),
                        )
                        // Right: Live A4 Paper Preview
                        .child(
                            div()
                                .flex_1()
                                .h(px(280.0))
                                .rounded(px(8.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .w(px(184.0))
                                        .h(px(260.0))
                                        .bg(gpui::white())
                                        .shadow_md()
                                        .p(paper_pad)
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .when_some(preview_img, |el, rimg| {
                                            el.child(
                                                img(rimg)
                                                    .size_full()
                                                    .object_fit(if fit_cover {
                                                        ObjectFit::Cover
                                                    } else {
                                                        ObjectFit::Contain
                                                    }),
                                            )
                                        }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .pt(px(4.0))
                        .child(
                            div()
                                .id("print-system-wizard")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text_muted)
                                .cursor(CursorStyle::PointingHand)
                                .hover(|h| h.text_color(theme.text))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.print_preview_open = false;
                                    this.print_current_image(cx);
                                }))
                                .child(s.print_system_wizard),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("print-preview-cancel")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(theme.surface)
                                        .border_1()
                                        .border_color(theme.border)
                                        .text_xs()
                                        .text_color(theme.text)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_print_preview(cx);
                                        }))
                                        .child(s.crop_cancel),
                                )
                                .child(
                                    div()
                                        .id("print-preview-run")
                                        .px(px(16.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(theme.accent)
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(gpui::white())
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.execute_print_preview(cx);
                                        }))
                                        .child(if running { s.loading } else { s.print_now }),
                                ),
                        ),
                ),
        )
}

fn render_crop_bar(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let ratios = [
        (CropAspect::Free, s.crop_free),
        (CropAspect::Square1x1, "1:1"),
        (CropAspect::Ratio4x3, "4:3"),
        (CropAspect::Ratio16x9, "16:9"),
        (CropAspect::Ratio3x2, "3:2"),
    ];

    div()
        .absolute()
        .bottom(px(18.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(14.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().text_xs().text_color(theme.text_muted).child(
                    match viewer.crop_selection {
                        Some(r) => format!("{} × {}", r.width, r.height),
                        None => s.crop_hint.to_string(),
                    },
                ))
                .child(toolbar_divider(theme))
                .children(ratios.into_iter().enumerate().map(|(i, (aspect, label))| {
                    let active = viewer.crop_aspect == aspect;
                    div()
                        .id(("crop-ratio", i))
                        .px(px(7.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(if active {
                            theme.accent_soft
                        } else {
                            theme.surface
                        })
                        .text_color(if active { theme.accent } else { theme.text })
                        .text_xs()
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_crop_aspect(aspect, cx);
                        }))
                        .child(label)
                }))
                .child(toolbar_divider(theme))
                .child(
                    div()
                        .id("crop-apply-btn")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.accent)
                        .text_color(gpui::white())
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| this.apply_crop(cx)))
                        .child(s.crop_apply),
                )
                .child(
                    div()
                        .id("crop-overwrite-btn")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.surface)
                        .hover(move |st| st.bg(theme.surface_hover))
                        .text_color(theme.text)
                        .text_xs()
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_save_overwrite(true, cx)
                        }))
                        .child(s.save),
                )
                .child(
                    div()
                        .id("crop-save-btn")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.surface)
                        .hover(move |st| st.bg(theme.surface_hover))
                        .text_color(theme.text)
                        .text_xs()
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_as_dialog(true, window, cx)
                        }))
                        .child(s.crop_save_as),
                )
                .child(
                    div()
                        .id("crop-cancel-btn")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.surface)
                        .hover(move |st| st.bg(theme.surface_hover))
                        .text_color(theme.text_muted)
                        .text_xs()
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_crop_mode(cx)))
                        .child(s.crop_cancel),
                ),
        )
}

fn render_color_picker_hud(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    div()
        .absolute()
        .top(px(14.0))
        .left(px(14.0))
        .w(px(260.0))
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(theme.panel_bg)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(s.picker_title),
                )
                .child(
                    div()
                        .id("picker-close")
                        .px(px(5.0))
                        .rounded(px(4.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .hover(move |st| st.bg(theme.surface_hover))
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_color_picker(cx)))
                        .child("✕"),
                ),
        )
        .child(match viewer.picked_color {
            Some(c) => {
                let hex = c.hex();
                let rgb_s = c.rgb_str();
                let hsl_s = c.hsl_str();
                let hex_copy = hex.clone();
                let rgb_copy = rgb_s.clone();
                let hsl_copy = hsl_s.clone();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w(px(42.0))
                                    .h(px(42.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(c.gpui_color()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child(hex),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .child(format!("X: {}  Y: {}", c.x, c.y)),
                                    ),
                            ),
                    )
                    .child(div().text_xs().text_color(theme.text).child(rgb_s))
                    .child(div().text_xs().text_color(theme.text_muted).child(hsl_s))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .mt(px(2.0))
                            .child(
                                div()
                                    .id("copy-hex-btn")
                                    .flex_1()
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .bg(theme.surface)
                                    .hover(move |st| st.bg(theme.surface_hover))
                                    .text_xs()
                                    .text_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.copy_color_text(hex_copy.clone(), cx);
                                    }))
                                    .child(s.picker_copy_hex),
                            )
                            .child(
                                div()
                                    .id("copy-rgb-btn")
                                    .flex_1()
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .bg(theme.surface)
                                    .hover(move |st| st.bg(theme.surface_hover))
                                    .text_xs()
                                    .text_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.copy_color_text(rgb_copy.clone(), cx);
                                    }))
                                    .child(s.picker_copy_rgb),
                            )
                            .child(
                                div()
                                    .id("copy-hsl-btn")
                                    .flex_1()
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .bg(theme.surface)
                                    .hover(move |st| st.bg(theme.surface_hover))
                                    .text_xs()
                                    .text_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.copy_color_text(hsl_copy.clone(), cx);
                                    }))
                                    .child(s.picker_copy_hsl),
                            ),
                    )
                    .into_any_element()
            }
            None => div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(s.picker_hint)
                .into_any_element(),
        })
}

/// Insert zero-width spaces after path separators so long Windows paths wrap cleanly at folder boundaries.
fn wrappable_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 16);
    for ch in path.chars() {
        out.push(ch);
        if ch == '\\' || ch == '/' {
            out.push('\u{200B}');
        }
    }
    out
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
                .min_w_0()
                .flex_1()
                .text_xs()
                .text_color(theme.text)
                .text_right()
                .overflow_hidden()
                .child(value.into()),
        )
}

fn render_info_panel(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    effective_zoom: f32,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    div()
        .id("simage-info-panel")
        .w(px(INFO_PANEL_WIDTH))
        .h_full()
        .overflow_y_scroll()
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
                        .child(s.info_title),
                )
                .child(
                    div()
                        .id("close-info-btn")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .hover(move |st| st.bg(theme.surface_hover))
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
                    if viewer.transform.flip_h {
                        " · FlipH"
                    } else {
                        ""
                    },
                    if viewer.transform.flip_v {
                        " · FlipV"
                    } else {
                        ""
                    },
                );

                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(info_row(s.info_file, meta.file_name.clone(), theme))
                    .child(info_row(s.info_format, info.format_name.clone(), theme))
                    .child(info_row(
                        s.info_dimensions,
                        format!("{} × {} px", current.display_width, current.display_height),
                        theme,
                    ))
                    .child(info_row(
                        s.info_megapixels,
                        format!("{:.2} MP", info.megapixels()),
                        theme,
                    ))
                    .child(info_row(
                        s.info_aspect_ratio,
                        crate::image_loader::format_aspect_ratio(
                            current.display_width,
                            current.display_height,
                        ),
                        theme,
                    ))
                    .child(info_row(s.info_color, info.color_type.clone(), theme))
                    .child(info_row(s.info_frames, info.frame_count.to_string(), theme))
                    .child(info_row(
                        s.info_file_size,
                        format_file_size(meta.file_size_bytes),
                        theme,
                    ))
                    .child(info_row(s.info_modified, meta.modified_str.clone(), theme))
                    .child(div().h(px(1.0)).my(px(6.0)).bg(theme.border))
                    .child(info_row(
                        s.info_zoom,
                        format!("{:.0}%", effective_zoom * 100.0),
                        theme,
                    ))
                    .child(info_row(s.info_transform, transform_desc, theme))
                    .when_some(current.exif.clone(), |el, exif| {
                        el.child(div().h(px(1.0)).my(px(6.0)).bg(theme.border))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .pb(px(2.0))
                                    .child(s.exif_title),
                            )
                            .when_some(exif.camera, |e, v| e.child(info_row(s.exif_camera, v, theme)))
                            .when_some(exif.lens, |e, v| e.child(info_row(s.exif_lens, v, theme)))
                            .when_some(exif.focal_length, |e, v| {
                                e.child(info_row(s.exif_focal, v, theme))
                            })
                            .when_some(exif.aperture, |e, v| {
                                e.child(info_row(s.exif_aperture, v, theme))
                            })
                            .when_some(exif.shutter_speed, |e, v| {
                                e.child(info_row(s.exif_shutter, v, theme))
                            })
                            .when_some(exif.iso, |e, v| e.child(info_row(s.exif_iso, v, theme)))
                            .when_some(exif.date_taken, |e, v| {
                                e.child(info_row(s.exif_date, v, theme))
                            })
                            .when_some(exif.gps, |e, gps| {
                                let coords = gps.formatted_coords();
                                let map_url = gps.map_url();
                                e.child(info_row(s.exif_gps, coords, theme)).child(
                                    div()
                                        .flex()
                                        .justify_end()
                                        .pb(px(2.0))
                                        .child(
                                            div()
                                                .id("info-open-gps-map")
                                                .text_xs()
                                                .text_color(theme.accent)
                                                .cursor(CursorStyle::PointingHand)
                                                .on_click(move |_, _, _| {
                                                    crate::win_ext::open_url_in_browser(&map_url);
                                                })
                                                .child(s.exif_open_map),
                                        ),
                                )
                            })
                            .when_some(exif.ai, |e, ai| {
                                let copy_text = ai.full_copy_text();
                                let toast_msg = s.toast_copied_prompt;
                                e.child(div().h(px(1.0)).my(px(6.0)).bg(theme.border))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .justify_between()
                                            .items_center()
                                            .pb(px(2.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(theme.text)
                                                    .child(s.ai_title),
                                            )
                                            .child(
                                                div()
                                                    .id("info-copy-ai-prompt")
                                                    .text_xs()
                                                    .text_color(theme.accent)
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        cx.write_to_clipboard(
                                                            gpui::ClipboardItem::new_string(
                                                                copy_text.clone(),
                                                            ),
                                                        );
                                                        this.show_toast(toast_msg, cx);
                                                    }))
                                                    .child(s.ai_copy_prompt),
                                            ),
                                    )
                                    .child(info_row(s.ai_source, ai.source, theme))
                                    .when_some(ai.prompt, |el2, p| {
                                        el2.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .pt(px(2.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.text_muted)
                                                        .child(s.ai_prompt),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .p(px(6.0))
                                                        .rounded(px(6.0))
                                                        .bg(theme.surface)
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .text_xs()
                                                        .text_color(theme.text)
                                                        .child(p),
                                                ),
                                        )
                                    })
                                    .when_some(ai.negative_prompt, |el2, neg| {
                                        el2.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .pt(px(2.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.text_muted)
                                                        .child(s.ai_negative_prompt),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .p(px(6.0))
                                                        .rounded(px(6.0))
                                                        .bg(theme.surface)
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .text_xs()
                                                        .text_color(theme.text_muted)
                                                        .child(neg),
                                                ),
                                        )
                                    })
                                    .when_some(ai.params, |el2, params| {
                                        el2.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .pt(px(2.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.text_muted)
                                                        .child(s.ai_params),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .p(px(6.0))
                                                        .rounded(px(6.0))
                                                        .bg(theme.surface)
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .text_xs()
                                                        .text_color(theme.text_muted)
                                                        .child(params),
                                                ),
                                        )
                                    })
                            })
                    })
                    .child(div().h(px(1.0)).my(px(6.0)).bg(theme.border))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .child(div().text_xs().text_color(theme.text_muted).child(s.info_path))
                            .child(
                                div()
                                    .id("info-reveal-link")
                                    .text_xs()
                                    .text_color(theme.accent)
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.reveal_current(cx)),
                                    )
                                    .child(s.reveal),
                            ),
                    )
                    .child(
                        div()
                            .id("info-path-card")
                            .w_full()
                            .mt(px(4.0))
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .hover(move |st| st.bg(theme.surface_hover))
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_current_path(cx)))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .w_full()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .overflow_hidden()
                                    .child(wrappable_path(&meta.folder_path)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .overflow_hidden()
                                    .child(wrappable_path(&meta.file_name)),
                            ),
                    )
                    .child(
                        div()
                            .id("copy-path-btn")
                            .mt(px(6.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(theme.surface)
                            .hover(move |st| st.bg(theme.surface_hover))
                            .text_xs()
                            .text_center()
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_current_path(cx)))
                            .child(s.copy_full_path),
                    )
                    .into_any_element()
            }
            None => div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(s.no_image_loaded)
                .into_any_element(),
        })
}

fn render_gallery(
    viewer: &mut ImageViewer,
    viewport_width: f32,
    theme: Theme,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let total = viewer.library.len();
    let current_idx = viewer.library.current_index.unwrap_or(0);
    let max_visible = gallery_max_visible(viewport_width);
    let (start, end) = gallery_visible_range(current_idx, total, max_visible);

    let items: Vec<_> = (start..end)
        .map(|idx| {
            let path = viewer.library.files[idx].clone();
            let is_active = Some(idx) == viewer.library.current_index;
            let thumb = viewer.thumbnails.peek(&path);
            let file_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            (idx, is_active, thumb, file_name)
        })
        .collect();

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
        .children(items.into_iter().map(|(idx, is_active, thumb, file_name)| {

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
                .hover(move |st| st.border_color(theme.accent))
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
    s: Strings,
    effective_zoom: f32,
    cx: &mut Context<ImageViewer>,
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
        None => vec![s.ready_status.to_string()],
    };

    let mode_label = match viewer.zoom_mode {
        ZoomMode::FitToWindow => s.fit,
        ZoomMode::ActualSize => s.actual_size,
        ZoomMode::Custom => s.custom_zoom,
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
                    if i == 1 && viewer.current.is_some() {
                        div()
                            .id("status-filename-rename")
                            .text_color(theme.text)
                            .cursor(CursorStyle::PointingHand)
                            .hover(|h| h.text_color(theme.accent))
                            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                                if ev.click_count() >= 2 {
                                    this.open_rename_dialog(cx);
                                }
                            }))
                            .child(text)
                            .into_any_element()
                    } else {
                        div()
                            .text_color(theme.text_muted)
                            .child(text)
                            .into_any_element()
                    }
                })),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .when(viewer.is_current_animated(), |el| {
                    let total_frames = viewer
                        .current
                        .as_ref()
                        .map(|c| c.render_image.frame_count())
                        .unwrap_or(1);
                    let cur_frame = (viewer.anim_frame_index % total_frames.max(1)) + 1;
                    let paused = viewer.anim_paused;
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .id("anim-prev-frame")
                                    .px(px(3.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_color(theme.text_muted)
                                    .hover(|h| h.text_color(theme.text))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.step_animation_frame(-1, cx);
                                    }))
                                    .child("◀"),
                            )
                            .child(
                                div()
                                    .id("anim-toggle-play")
                                    .px(px(4.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_color(theme.accent)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_animation_playback(cx);
                                    }))
                                    .child(if paused { "▶" } else { "⏸" }),
                            )
                            .child(
                                div()
                                    .id("anim-next-frame")
                                    .px(px(3.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_color(theme.text_muted)
                                    .hover(|h| h.text_color(theme.text))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.step_animation_frame(1, cx);
                                    }))
                                    .child("▶"),
                            )
                            .child(
                                div()
                                    .pl(px(2.0))
                                    .text_color(theme.text)
                                    .child(format!("{} / {}", cur_frame, total_frames)),
                            ),
                    )
                })
                .when(!viewer.transform.is_identity(), |el| {
                    el.child(
                        div()
                            .text_color(theme.accent)
                            .child(format!("{}°", viewer.transform.rotation)),
                    )
                })
                .when(viewer.window_fit_mode, |el| {
                    el.child(div().text_color(theme.accent).child(s.badge_win_fit))
                })
                .when(viewer.always_on_top, |el| {
                    el.child(div().text_color(theme.accent).child(s.badge_pinned))
                })
                .when(viewer.slideshow_active, |el| {
                    el.child(div().text_color(theme.accent).child(s.badge_slideshow))
                })
                .when(viewer.zoom_locked, |el| {
                    el.child(div().text_color(theme.accent).child(s.badge_locked))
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

fn render_save_confirm_overlay(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let file_name = viewer
        .current
        .as_ref()
        .and_then(|c| c.path.file_name())
        .and_then(|n| n.to_str())
        .map(|n| n.to_string())
        .unwrap_or_default();

    div()
        .id("save-confirm-backdrop")
        .absolute()
        .inset_0()
        .bg(theme.overlay_bg)
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _, _, cx| this.cancel_save_overwrite(cx)))
        .child(
            div()
                .w(px(400.0))
                .p(px(22.0))
                .rounded(px(12.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_base()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child(s.save_confirm_title),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text)
                        .child(s.save_confirm_desc),
                )
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(theme.surface)
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(file_name),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("save-cancel-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .hover(move |st| st.bg(theme.surface_hover))
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_save_overwrite(cx)
                                }))
                                .child(s.save_confirm_cancel),
                        )
                        .child(
                            div()
                                .id("save-ok-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(theme.accent)
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.confirm_save_overwrite(window, cx)
                                }))
                                .child(s.save_confirm_ok),
                        ),
                ),
        )
}

fn render_delete_confirm_overlay(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let file_name = viewer
        .library
        .current_path()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|n| n.to_string())
        .or_else(|| {
            viewer
                .current
                .as_ref()
                .map(|c| c.file_meta.file_name.clone())
        })
        .unwrap_or_default();

    div()
        .id("delete-confirm-backdrop")
        .absolute()
        .inset_0()
        .bg(theme.overlay_bg)
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _, _, cx| this.cancel_trash(cx)))
        .child(
            div()
                .w(px(400.0))
                .p(px(22.0))
                .rounded(px(12.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_base()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.danger)
                        .child(s.delete_confirm_title),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text)
                        .child(s.delete_confirm_desc),
                )
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(theme.surface)
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(file_name),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("delete-cancel-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .hover(move |st| st.bg(theme.surface_hover))
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_trash(cx)))
                                .child(s.delete_confirm_cancel),
                        )
                        .child(
                            div()
                                .id("delete-ok-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(theme.danger)
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.confirm_trash_current(window, cx)
                                }))
                                .child(s.delete_confirm_ok),
                        ),
                ),
        )
}

fn render_close_confirm_overlay(
    _viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    div()
        .id("close-confirm-backdrop")
        .absolute()
        .inset_0()
        .bg(theme.overlay_bg)
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _, _, cx| this.cancel_close_app(cx)))
        .child(
            div()
                .w(px(400.0))
                .p(px(22.0))
                .rounded(px(12.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_base()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(s.close_confirm_title),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(s.close_confirm_desc),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("close-confirm-cancel")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .hover(move |st| st.bg(theme.surface_hover))
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_close_app(cx)))
                                .child(s.close_confirm_cancel),
                        )
                        .child(
                            div()
                                .id("close-confirm-discard")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.danger)
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.confirm_close_app(window, cx);
                                }))
                                .child(s.close_confirm_discard),
                        ),
                ),
        )
}

fn ctx_menu_item(
    id: &'static str,
    label: impl Into<SharedString>,
    danger: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .w_full()
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(5.0))
        .text_xs()
        .text_color(if danger { theme.danger } else { theme.text })
        .hover(move |st| st.bg(theme.surface_hover))
        .cursor(CursorStyle::PointingHand)
        .child(label.into())
}

fn ctx_menu_sep(theme: Theme) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .w_full()
        .h(px(1.0))
        .my(px(4.0))
        .bg(theme.border)
}

fn render_context_menu(
    viewer: &ImageViewer,
    pos: Point<Pixels>,
    viewport_size: Size<Pixels>,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let has_img = viewer.current.is_some();
    let vw = f32::from(viewport_size.width);
    let vh = f32::from(viewport_size.height);

    // On short windows with enough horizontal space, switch to a compact 2-column menu
    // so every action stays visible without scrolling.
    let two_column = has_img && vh < 560.0 && vw >= 440.0;
    let menu_w = if two_column {
        420.0_f32.min((vw - 12.0).max(260.0))
    } else {
        220.0_f32.min((vw - 12.0).max(140.0))
    };
    let estimated_h: f32 = if !has_img {
        136.0
    } else if two_column {
        280.0
    } else {
        530.0
    };
    let max_h = (vh - 12.0).max(80.0);
    let effective_h = estimated_h.min(max_h);
    let left = f32::from(pos.x).min((vw - menu_w - 6.0).max(4.0)).max(4.0);
    let top = f32::from(pos.y)
        .min((vh - effective_h - 6.0).max(4.0))
        .max(4.0);

    let col_left = div()
        .when(two_column, |el| el.flex_1().min_w_0())
        .when(!two_column, |el| el.flex_shrink_0().w_full())
        .flex()
        .flex_col()
        .when(has_img, |el| {
            el.child(
                ctx_menu_item("ctx-copy-img", s.copy_image, false, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.copy_image_to_clipboard(cx);
                    },
                )),
            )
            .child(
                ctx_menu_item("ctx-copy-path", s.copy_full_path, false, theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.copy_current_path(cx);
                    }),
                ),
            )
            .child(
                ctx_menu_item("ctx-save", s.save, false, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.request_save_overwrite(
                            this.crop_mode && this.crop_selection.is_some(),
                            cx,
                        );
                    },
                )),
            )
            .child(
                ctx_menu_item("ctx-save-as", s.save_as, false, theme).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.close_context_menu(cx);
                        this.save_as_dialog(
                            this.crop_mode && this.crop_selection.is_some(),
                            window,
                            cx,
                        );
                    },
                )),
            )
            .child(
                ctx_menu_item("ctx-print", s.print, false, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.print_current_image(cx);
                    },
                )),
            )
            .child(
                ctx_menu_item("ctx-wallpaper", s.set_wallpaper, false, theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.set_current_as_wallpaper(cx);
                    }),
                ),
            )
            .child(ctx_menu_sep(theme))
            .child(
                ctx_menu_item("ctx-fit", s.fit, false, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.set_fit_to_window(cx);
                    },
                )),
            )
            .child(
                ctx_menu_item("ctx-actual", s.actual_size, false, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.set_actual_size(cx);
                    },
                )),
            )
            .child(
                ctx_menu_item("ctx-winfit", s.window_fit, false, theme).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.close_context_menu(cx);
                        this.fit_window_to_image(window, cx);
                    },
                )),
            )
        });

    let col_right = div()
        .when(two_column, |el| el.flex_1().min_w_0())
        .when(!two_column, |el| el.flex_shrink_0().w_full())
        .flex()
        .flex_col()
        .when(has_img, |el| {
            el.child(
                ctx_menu_item("ctx-rot-r", s.rotate_right, false, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.rotate_right(cx);
                    },
                )),
            )
            .child(
                ctx_menu_item("ctx-crop", s.crop, false, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.toggle_crop_mode(cx);
                    },
                )),
            )
            .child(
                ctx_menu_item("ctx-picker", s.color_picker, false, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_context_menu(cx);
                        this.toggle_color_picker(cx);
                    },
                )),
            )
            .child(ctx_menu_sep(theme))
        })
        .child(
            ctx_menu_item("ctx-frameless", s.frameless, false, theme).on_click(cx.listener(
                |this, _, window, cx| {
                    this.close_context_menu(cx);
                    this.toggle_frameless(window, cx);
                },
            )),
        )
        .child(
            ctx_menu_item("ctx-pin", s.pin_top, false, theme).on_click(cx.listener(
                |this, _, window, cx| {
                    this.close_context_menu(cx);
                    this.toggle_always_on_top(window, cx);
                },
            )),
        )
        .child(
            ctx_menu_item(
                "ctx-sort",
                format!("{} ({})", s.sort_label, viewer.sort_summary()),
                false,
                theme,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_context_menu(cx);
                this.cycle_sort_mode(cx);
            })),
        )
        .child(
            ctx_menu_item("ctx-settings", s.settings, false, theme).on_click(cx.listener(
                |this, _, window, cx| {
                    this.close_context_menu(cx);
                    this.open_settings(SettingsTab::General, window, cx);
                },
            )),
        )
        .when(has_img, |el| {
            el.child(ctx_menu_sep(theme))
                .child(
                    ctx_menu_item("ctx-reveal", s.reveal, false, theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.close_context_menu(cx);
                            this.reveal_current(cx);
                        },
                    )),
                )
                .child(
                    ctx_menu_item("ctx-delete", s.delete, true, theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.close_context_menu(cx);
                            this.request_trash_current(cx);
                        },
                    )),
                )
        });

    div()
        .id("ctx-menu-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.close_context_menu(cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event, window, cx| this.handle_right_mouse_down(event, window, cx)),
        )
        .child(
            div()
                .id("canvas-context-menu")
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(menu_w))
                .max_h(px(max_h))
                .overflow_y_scroll()
                .p(px(5.0))
                .rounded(px(8.0))
                .bg(theme.panel_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .when(two_column, |el| el.flex_row().gap(px(6.0)))
                .when(!two_column, |el| el.flex_col())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .when(has_img, |el| {
                    el.child(col_left).when(two_column, |el| {
                        el.child(div().w(px(1.0)).flex_shrink_0().bg(theme.border))
                    })
                    .when(!two_column, |el| el.child(ctx_menu_sep(theme)))
                })
                .child(col_right),
        )
}

#[cfg(test)]
mod tests {
    use super::{GALLERY_VISIBLE_COUNT, gallery_max_visible, gallery_visible_range};

    #[test]
    fn test_gallery_max_visible_adapts_to_width() {
        assert_eq!(gallery_max_visible(1200.0), GALLERY_VISIBLE_COUNT);
        assert_eq!(gallery_max_visible(480.0), 5);
        assert_eq!(gallery_max_visible(200.0), 2);
        assert_eq!(gallery_max_visible(50.0), 1);
    }

    #[test]
    fn test_gallery_visible_range() {
        assert_eq!(gallery_visible_range(0, 20, 5), (0, 5));
        assert_eq!(gallery_visible_range(10, 20, 5), (8, 13));
        assert_eq!(gallery_visible_range(19, 20, 5), (15, 20));
    }
}
