use crate::batch_export::{
    BatchExportOptions, ExportFormat, ExportScope, ResizePreset, run_batch_export,
};
use crate::config::AppConfig;
use crate::i18n::{Language, Strings, tr};
use crate::image_loader::{
    ColorAdjustments, CropRect, DecodedImage, ImageLruCache, ImageTransform, ThumbnailLruCache,
    can_overwrite_format, decode_image_file, decode_image_for_display, decode_thumbnail,
    ensure_save_extension, extract_single_frame_render_image, sample_bgra_pixel,
    save_rgba_to_path,
};
use crate::library::{
    ExifInfo, FileMetadataInfo, ImageLibrary, SortBy, SortOrder, read_exif_info,
    reveal_in_file_manager,
};
use crate::print::{self, PrintDialogState};
use crate::settings::{
    APP_VERSION, GITHUB_LATEST_RELEASE_API, SettingsModalState, SettingsTab, UpdateState,
};
use crate::theme::{Theme, ThemeMode};
use crate::win_ext;
use gpui::{
    ClipboardItem, Context, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, RenderImage, ScrollEvent, Size, Task,
    Window, px,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomMode {
    FitToWindow,
    ActualSize,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropAspect {
    Free,
    Square1x1,
    Ratio4x3,
    Ratio16x9,
    Ratio3x2,
}

impl CropAspect {
    pub fn ratio(self) -> Option<f32> {
        match self {
            CropAspect::Free => None,
            CropAspect::Square1x1 => Some(1.0),
            CropAspect::Ratio4x3 => Some(4.0 / 3.0),
            CropAspect::Ratio16x9 => Some(16.0 / 9.0),
            CropAspect::Ratio3x2 => Some(3.0 / 2.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropDragMode {
    /// Drawing a new crop selection rectangle from `crop_anchor_px`.
    Create,
    /// Moving an existing crop selection rectangle while preserving its size.
    Move,
}

/// Adjust an existing `CropRect` to match `aspect` while preserving its center and clamping
/// strictly inside `[0..img_w, 0..img_h]`.
pub fn fit_crop_rect_to_aspect(
    rect: CropRect,
    aspect: CropAspect,
    img_w: u32,
    img_h: u32,
) -> CropRect {
    let Some(ratio) = aspect.ratio() else {
        return rect;
    };
    if img_w == 0 || img_h == 0 {
        return rect;
    }
    let cx = rect.x as f32 + rect.width as f32 * 0.5;
    let cy = rect.y as f32 + rect.height as f32 * 0.5;

    let mut w = rect.width.max(1) as f32;
    let mut h = (w / ratio).max(1.0);
    if h > rect.height as f32 {
        h = rect.height.max(1) as f32;
        w = (h * ratio).max(1.0);
    }

    if w > img_w as f32 {
        w = img_w as f32;
        h = (w / ratio).max(1.0);
    }
    if h > img_h as f32 {
        h = img_h as f32;
        w = (h * ratio).max(1.0);
    }

    let nw = (w.round() as u32).clamp(1, img_w);
    let nh = (h.round() as u32).clamp(1, img_h);
    let nx = (cx - nw as f32 * 0.5)
        .round()
        .clamp(0.0, img_w.saturating_sub(nw) as f32) as u32;
    let ny = (cy - nh as f32 * 0.5)
        .round()
        .clamp(0.0, img_h.saturating_sub(nh) as f32) as u32;

    CropRect {
        x: nx,
        y: ny,
        width: nw,
        height: nh,
    }
}

/// Translate `origin` by `(dx, dy)` in image-pixel coordinates while clamping strictly within
/// `[0..img_w, 0..img_h]` and preserving the selection's width and height.
pub fn move_crop_rect(origin: CropRect, dx: f32, dy: f32, img_w: u32, img_h: u32) -> CropRect {
    let w = origin.width.min(img_w);
    let h = origin.height.min(img_h);
    let max_x = img_w.saturating_sub(w) as f32;
    let max_y = img_h.saturating_sub(h) as f32;
    let x = (origin.x as f32 + dx).round().clamp(0.0, max_x) as u32;
    let y = (origin.y as f32 + dy).round().clamp(0.0, max_y) as u32;
    CropRect {
        x,
        y,
        width: w,
        height: h,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickedColor {
    pub x: u32,
    pub y: u32,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl PickedColor {
    pub fn hex(&self) -> String {
        if self.a < 255 {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        } else {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        }
    }

    pub fn rgb_str(&self) -> String {
        if self.a < 255 {
            format!(
                "rgba({}, {}, {}, {:.2})",
                self.r,
                self.g,
                self.b,
                self.a as f32 / 255.0
            )
        } else {
            format!("rgb({}, {}, {})", self.r, self.g, self.b)
        }
    }

    pub fn hsl_str(&self) -> String {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) * 0.5;
        let d = max - min;
        let (h, s) = if d.abs() < 1e-6 {
            (0.0, 0.0)
        } else {
            let s = d / (1.0 - (2.0 * l - 1.0).abs());
            let mut h = if (max - r).abs() < 1e-6 {
                ((g - b) / d) % 6.0
            } else if (max - g).abs() < 1e-6 {
                (b - r) / d + 2.0
            } else {
                (r - g) / d + 4.0
            };
            h *= 60.0;
            if h < 0.0 {
                h += 360.0;
            }
            (h, s)
        };
        format!(
            "hsl({:.0}, {:.0}%, {:.0}%)",
            h.round(),
            (s * 100.0).round(),
            (l * 100.0).round()
        )
    }

    pub fn gpui_color(&self) -> gpui::Hsla {
        gpui::rgba(
            ((self.r as u32) << 24)
                | ((self.g as u32) << 16)
                | ((self.b as u32) << 8)
                | (self.a as u32),
        )
        .into()
    }
}

pub const GITHUB_REPO_URL: &str = "https://github.com/lovebai/Simage";

#[derive(Debug, Clone)]
pub struct LoadedDisplay {
    #[allow(dead_code)]
    pub path: PathBuf,
    pub decoded: DecodedImage,
    pub render_image: Arc<RenderImage>,
    pub display_width: u32,
    pub display_height: u32,
    pub file_meta: FileMetadataInfo,
    pub exif: Option<ExifInfo>,
    pub is_cropped: bool,
}

pub struct ImageViewer {
    pub focus_handle: FocusHandle,
    pub config: AppConfig,
    pub library: ImageLibrary,
    pub cache: ImageLruCache,
    pub meta_cache: HashMap<PathBuf, (FileMetadataInfo, Option<ExifInfo>)>,
    pub thumbnails: ThumbnailLruCache,
    pub pending_thumbs: HashSet<PathBuf>,

    pub current: Option<LoadedDisplay>,
    pub loading_path: Option<PathBuf>,
    pub error_message: Option<String>,
    pub error_needs_heif_plugin: bool,
    pub installing_heif_plugin: bool,
    pub load_generation: u64,
    /// Last navigation direction (`1` = next, `-1` = prev, `0` = initial open / direct jump).
    pub last_nav_dir: i8,

    // Transform & Viewport
    pub transform: ImageTransform,
    pub color_adjust_mode: bool,
    pub color_adjustments: ColorAdjustments,
    pub zoom_mode: ZoomMode,
    pub zoom_scale: f32,
    pub zoom_locked: bool,
    pub pan_offset: Point<Pixels>,
    pub is_dragging: bool,
    pub drag_origin: Point<Pixels>,
    pub drag_pan_start: Point<Pixels>,
    pub last_canvas_size: Size<Pixels>,
    /// Top-left origin of the canvas in window coordinates (for accurate crop & color-picker hit testing).
    pub last_canvas_origin: Point<Pixels>,

    // Crop mode state
    pub crop_mode: bool,
    pub crop_aspect: CropAspect,
    pub crop_drag_mode: Option<CropDragMode>,
    pub crop_anchor_px: Option<(f32, f32)>,
    pub crop_move_origin: Option<CropRect>,
    pub crop_selection: Option<CropRect>,

    // Color picker mode state
    pub color_picker_mode: bool,
    pub picked_color: Option<PickedColor>,

    // UI Chrome & Window State
    pub language: Language,
    pub theme_mode: ThemeMode,
    pub show_checkerboard: bool,
    pub show_toolbar: bool,
    pub show_gallery: bool,
    pub show_info: bool,
    pub settings_modal: SettingsModalState,
    pub pending_save_confirm: Option<bool>,
    pub pending_delete_confirm: bool,
    pub pending_close_confirm: bool,
    pub batch_export_open: bool,
    pub batch_export_opts: BatchExportOptions,
    pub batch_export_running: bool,
    pub rename_open: bool,
    pub rename_input: String,
    pub rename_ext: String,
    pub print_dialog: PrintDialogState,
    pub force_closing: bool,
    pub context_menu_pos: Option<Point<Pixels>>,
    pub frameless_mode: bool,
    pub window_fit_mode: bool,
    pub pre_frameless_window_fit: bool,
    pub needs_window_fit: bool,
    pub always_on_top: bool,
    pub open_last_file: bool,
    pub remember_window_size: bool,
    pub ignore_hidden_files: bool,

    // Slideshow
    pub slideshow_active: bool,
    pub slideshow_interval_secs: u64,
    pub _slideshow_task: Option<Task<()>>,

    // Animated image (GIF / WebP) playback control
    pub anim_paused: bool,
    pub anim_frame_index: usize,
    pub anim_paused_frame: Option<Arc<RenderImage>>,
    pub anim_generation: u64,
    pub _anim_task: Option<Task<()>>,

    // Transient status toast
    pub toast_message: Option<String>,
    pub toast_generation: u64,

    // Active background tasks
    pub transform_generation: u64,
    pub crop_generation: u64,
    pub fullres_loading_gen: u64,
    pub _load_task: Option<Task<()>>,
    pub _prefetch_task: Option<Task<()>>,
    pub _thumb_task: Option<Task<()>>,
    pub _transform_task: Option<Task<()>>,
    pub _crop_task: Option<Task<()>>,
    pub _fullres_task: Option<Task<()>>,
    pub _idle_trim_task: Option<Task<()>>,
    pub _heif_install_task: Option<Task<()>>,
    pub window_bounds_save_gen: u64,
    pub _window_bounds_save_task: Option<Task<()>>,
}

impl ImageViewer {
    pub fn new(
        initial_path: Option<PathBuf>,
        config: AppConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        win_ext::set_window_icon(window);
        win_ext::set_window_dark_mode(window, config.theme == ThemeMode::Dark);
        if config.always_on_top {
            win_ext::set_always_on_top(window, true);
        }

        let initial_frameless = config.frameless_mode;
        let mut viewer = Self {
            focus_handle,
            language: config.language,
            theme_mode: config.theme,
            show_checkerboard: config.show_checkerboard,
            show_toolbar: config.show_toolbar,
            show_gallery: config.show_gallery,
            show_info: config.show_info,
            always_on_top: config.always_on_top,
            open_last_file: config.open_last_file,
            remember_window_size: config.remember_window_size,
            ignore_hidden_files: config.ignore_hidden_files,
            zoom_locked: config.zoom_locked,
            slideshow_interval_secs: config.slideshow_interval_secs.max(1),
            library: ImageLibrary::new(
                config.sort_by,
                config.sort_order,
                config.ignore_hidden_files,
            ),
            config,
            cache: ImageLruCache::new(3, 64 * 1024 * 1024),
            meta_cache: HashMap::new(),
            thumbnails: ThumbnailLruCache::new(32),
            pending_thumbs: HashSet::new(),
            current: None,
            loading_path: None,
            error_message: None,
            error_needs_heif_plugin: false,
            installing_heif_plugin: false,
            load_generation: 0,
            last_nav_dir: 0,
            transform: ImageTransform::default(),
            color_adjust_mode: false,
            color_adjustments: ColorAdjustments::default(),
            zoom_mode: ZoomMode::FitToWindow,
            zoom_scale: 1.0,
            pan_offset: Point::default(),
            is_dragging: false,
            drag_origin: Point::default(),
            drag_pan_start: Point::default(),
            last_canvas_size: gpui::size(px(1024.0), px(700.0)),
            last_canvas_origin: Point::default(),
            crop_mode: false,
            crop_aspect: CropAspect::Free,
            crop_drag_mode: None,
            crop_anchor_px: None,
            crop_move_origin: None,
            crop_selection: None,
            color_picker_mode: false,
            picked_color: None,
            settings_modal: SettingsModalState::default(),
            pending_save_confirm: None,
            pending_delete_confirm: false,
            pending_close_confirm: false,
            batch_export_open: false,
            batch_export_opts: BatchExportOptions::default(),
            batch_export_running: false,
            rename_open: false,
            rename_input: String::new(),
            rename_ext: String::new(),
            print_dialog: PrintDialogState::default(),
            force_closing: false,
            context_menu_pos: None,
            frameless_mode: initial_frameless,
            window_fit_mode: initial_frameless,
            pre_frameless_window_fit: false,
            needs_window_fit: false,
            slideshow_active: false,
            _slideshow_task: None,
            anim_paused: false,
            anim_frame_index: 0,
            anim_paused_frame: None,
            anim_generation: 0,
            _anim_task: None,
            toast_message: None,
            toast_generation: 0,
            transform_generation: 0,
            crop_generation: 0,
            fullres_loading_gen: 0,
            _load_task: None,
            _prefetch_task: None,
            _thumb_task: None,
            _transform_task: None,
            _crop_task: None,
            _fullres_task: None,
            _idle_trim_task: None,
            _heif_install_task: None,
            window_bounds_save_gen: 0,
            _window_bounds_save_task: None,
        };

        if initial_frameless {
            let raw_hwnd = win_ext::raw_hwnd_from_window(window);
            cx.spawn_in(window, async move |this, cx| {
                // Yield past the initial synchronous poll so SetWindowPos runs outside GPUI's AppCell borrow.
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
                if let Some(hwnd) = raw_hwnd {
                    win_ext::set_hwnd_frameless(hwnd, true);
                }
                let _ = this.update_in(cx, |viewer, window, cx| {
                    if viewer.frameless_mode && viewer.current.is_some() {
                        viewer.schedule_window_fit(window, cx);
                    } else {
                        window.refresh();
                        cx.notify();
                    }
                });
            })
            .detach();
        }

        cx.observe_window_bounds(window, |viewer, window, cx| {
            if viewer.capture_window_size(window) {
                viewer.schedule_window_bounds_save(cx);
            }
        })
        .detach();

        let viewer_weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let mut allow_close = true;
            if let Some(entity) = viewer_weak.upgrade() {
                entity.update(cx, |v, cx| {
                    if v.has_unsaved_edits() && !v.force_closing {
                        if !v.pending_close_confirm {
                            v.pending_close_confirm = true;
                            cx.notify();
                        }
                        allow_close = false;
                        return;
                    }
                    v.persist_config(Some(window));
                });
            }
            if allow_close {
                cx.quit();
            }
            allow_close
        });

        if let Some(path) = initial_path {
            viewer.open_path(&path, Some(window), cx);
        } else if viewer.open_last_file {
            if let Some(last_file) = viewer.config.last_opened_file.clone() {
                if last_file.is_file() {
                    viewer.open_path(&last_file, Some(window), cx);
                }
            } else if let Some(last_dir) = viewer.config.last_opened_dir.clone() {
                if last_dir.is_dir() {
                    viewer.open_path(&last_dir, Some(window), cx);
                }
            }
        }

        viewer
    }

    pub fn s(&self) -> Strings {
        tr(self.language)
    }

    pub fn theme(&self) -> Theme {
        Theme::from_mode(self.theme_mode)
    }

    fn capture_window_size(&mut self, window: &Window) -> bool {
        if !self.remember_window_size
            || self.frameless_mode
            || self.window_fit_mode
            || window.is_fullscreen()
        {
            return false;
        }
        let maximized = window.is_maximized();
        let mut changed = self.config.window_maximized != maximized;
        self.config.window_maximized = maximized;
        if !maximized {
            let vp = window.viewport_size();
            let w = f32::from(vp.width);
            let h = f32::from(vp.height);
            if w >= crate::config::MIN_WINDOW_WIDTH && h >= crate::config::MIN_WINDOW_HEIGHT {
                if (self.config.window_width - w).abs() > 0.5
                    || (self.config.window_height - h).abs() > 0.5
                {
                    self.config.window_width = w;
                    self.config.window_height = h;
                    changed = true;
                }
            }
        }
        changed
    }

    fn schedule_window_bounds_save(&mut self, cx: &mut Context<Self>) {
        self.window_bounds_save_gen = self.window_bounds_save_gen.wrapping_add(1);
        let save_gen = self.window_bounds_save_gen;
        self._window_bounds_save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let _ = this.update(cx, |viewer, _| {
                if viewer.window_bounds_save_gen == save_gen && viewer.remember_window_size {
                    viewer.config.save();
                }
            });
        }));
    }

    pub fn persist_config(&mut self, window: Option<&Window>) {
        self.config.language = self.language;
        self.config.theme = self.theme_mode;
        self.config.show_checkerboard = self.show_checkerboard;
        self.config.show_toolbar = self.show_toolbar;
        self.config.show_gallery = self.show_gallery;
        self.config.show_info = self.show_info;
        self.config.always_on_top = self.always_on_top;
        self.config.frameless_mode = self.frameless_mode;
        self.config.zoom_locked = self.zoom_locked;
        self.config.open_last_file = self.open_last_file;
        self.config.remember_window_size = self.remember_window_size;
        self.config.ignore_hidden_files = self.ignore_hidden_files;
        self.config.sort_by = self.library.sort_by;
        self.config.sort_order = self.library.sort_order;
        self.config.slideshow_interval_secs = self.slideshow_interval_secs;
        if let Some(dir) = &self.library.current_dir {
            self.config.last_opened_dir =
                Some(PathBuf::from(crate::library::clean_display_path(dir)));
        }
        if let Some(cur) = &self.current {
            self.config.last_opened_file =
                Some(PathBuf::from(crate::library::clean_display_path(&cur.path)));
        }
        if let Some(win) = window {
            let _ = self.capture_window_size(win);
        }
        self.config.save();
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_generation = self.toast_generation.wrapping_add(1);
        let toast_gen = self.toast_generation;
        self.toast_message = Some(msg.into());
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2400))
                .await;
            let _ = this.update(cx, |viewer, cx| {
                if viewer.toast_generation == toast_gen {
                    viewer.toast_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self
            .library
            .current_dir
            .clone()
            .or_else(|| self.config.last_opened_dir.clone())
            .map(|d| PathBuf::from(crate::library::clean_display_path(&d)));
        cx.spawn_in(window, async move |this, cx| {
            // Run rfd on a dedicated OS thread with a clean COM STA apartment,
            // isolated from background_executor worker threads that initialize COM MTA (WIC/Shell).
            let picked = cx
                .background_executor()
                .spawn(async move {
                    std::thread::spawn(move || {
                        let mut dialog = rfd::FileDialog::new().add_filter(
                            "Images (PNG, JPG, WebP, GIF, SVG, RAW, AVIF, HEIC...)",
                            crate::library::SUPPORTED_EXTENSIONS,
                        );
                        if let Some(dir) = start_dir {
                            if dir.exists() {
                                dialog = dialog.set_directory(dir);
                            }
                        }
                        dialog.pick_file()
                    })
                    .join()
                    .ok()
                    .flatten()
                })
                .await;

            if let Some(path) = picked {
                let _ = this.update_in(cx, |viewer, window, cx| {
                    viewer.open_path(&path, Some(window), cx);
                });
            }
        })
        .detach();
    }

    pub fn open_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self
            .library
            .current_dir
            .clone()
            .or_else(|| self.config.last_opened_dir.clone())
            .map(|d| PathBuf::from(crate::library::clean_display_path(&d)));
        cx.spawn_in(window, async move |this, cx| {
            // Run rfd on a dedicated OS thread with a clean COM STA apartment.
            let picked = cx
                .background_executor()
                .spawn(async move {
                    std::thread::spawn(move || {
                        let mut dialog = rfd::FileDialog::new();
                        if let Some(dir) = start_dir {
                            if dir.exists() {
                                dialog = dialog.set_directory(dir);
                            }
                        }
                        dialog.pick_folder()
                    })
                    .join()
                    .ok()
                    .flatten()
                })
                .await;

            if let Some(dir) = picked {
                let _ = this.update_in(cx, |viewer, window, cx| {
                    viewer.open_path(&dir, Some(window), cx);
                });
            }
        })
        .detach();
    }

    pub fn has_unsaved_edits(&self) -> bool {
        !self.transform.is_identity()
            || !self.color_adjustments.is_identity()
            || self.current.as_ref().is_some_and(|c| c.is_cropped)
            || (self.crop_mode && self.crop_selection.is_some())
            || self._crop_task.is_some()
    }

    pub fn request_save_overwrite(&mut self, crop_only: bool, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };
        if crop_only && self.crop_selection.is_none() {
            let msg = self.s().toast_crop_empty;
            self.show_toast(msg, cx);
            return;
        }
        if !crop_only && !self.has_unsaved_edits() {
            let msg = self.s().toast_no_unsaved_edits;
            self.show_toast(msg, cx);
            return;
        }
        if !can_overwrite_format(&current.path) || current.decoded.info.frame_count > 1 {
            let msg = self.s().toast_save_unsupported_format;
            self.show_toast(msg, cx);
            return;
        }
        self.pending_save_confirm = Some(crop_only);
        cx.notify();
    }

    pub fn cancel_save_overwrite(&mut self, cx: &mut Context<Self>) {
        if self.pending_save_confirm.take().is_some() {
            cx.notify();
        }
    }

    pub fn confirm_save_overwrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(crop_only) = self.pending_save_confirm.take() else {
            return;
        };
        let Some(current) = &self.current else {
            cx.notify();
            return;
        };
        let target_path = current.path.clone();
        if !can_overwrite_format(&target_path) || current.decoded.info.frame_count > 1 {
            let msg = self.s().toast_save_unsupported_format;
            self.show_toast(msg, cx);
            return;
        }

        let is_proxy_unmodified = current.decoded.is_proxy && !current.is_cropped;
        let transform = self.transform;
        let adjustments = self.color_adjustments;
        let crop_rect = if crop_only {
            let Some(rect) = self.crop_selection else {
                let msg = self.s().toast_crop_empty;
                self.show_toast(msg, cx);
                return;
            };
            Some(rect)
        } else {
            None
        };

        let decoded_opt = (!is_proxy_unmodified).then(|| current.decoded.clone());

        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let save_path = target_path.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let source = if let Some(d) = decoded_opt {
                        d
                    } else {
                        decode_image_file(&save_path)?
                    };
                    let mut rgba_to_save = if let Some(rect) = crop_rect {
                        let cropped = source
                            .cropped(transform, rect)
                            .ok_or_else(|| anyhow::anyhow!("Failed to crop image"))?;
                        cropped
                            .transformed_first_rgba(ImageTransform::default())
                            .ok_or_else(|| anyhow::anyhow!("Empty image"))?
                    } else {
                        source
                            .transformed_first_rgba(transform)
                            .ok_or_else(|| anyhow::anyhow!("Empty image"))?
                    };
                    adjustments.apply_to_rgba_in_place(&mut rgba_to_save);
                    save_rgba_to_path(&rgba_to_save, &save_path)
                })
                .await;
            let _ = this.update_in(cx, |viewer, window, cx| match res {
                Ok(()) => {
                    if let Some(old) = viewer.cache.remove(&target_path) {
                        cx.drop_image(old.render_image, Some(window));
                    }
                    if let Some(old_thumb) = viewer.thumbnails.remove(&target_path) {
                        cx.drop_image(old_thumb, Some(window));
                    }
                    viewer.meta_cache.remove(&target_path);

                    let is_same_current = viewer
                        .current
                        .as_ref()
                        .is_some_and(|c| c.path == target_path);
                    if is_same_current {
                        viewer.crop_mode = false;
                        viewer.reset_crop_selection();
                        viewer.transform.reset();
                        viewer.color_adjustments = ColorAdjustments::default();
                        viewer.color_adjust_mode = false;
                        viewer.load_image(target_path.clone(), Some(window), cx);
                    }

                    let msg = format!(
                        "{}: {}",
                        viewer.s().toast_save_overwritten,
                        target_path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                    );
                    viewer.show_toast(msg, cx);
                }
                Err(e) => {
                    viewer.show_toast(format!("Save failed: {}", e), cx);
                }
            });
        })
        .detach();
    }

    pub fn save_as_dialog(
        &mut self,
        crop_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = &self.current else {
            return;
        };

        let is_proxy_unmodified = current.decoded.is_proxy && !current.is_cropped;
        let source_path = current.path.clone();
        let transform = self.transform;
        let crop_rect = if crop_only {
            let Some(rect) = self.crop_selection else {
                let msg = self.s().toast_crop_empty;
                self.show_toast(msg, cx);
                return;
            };
            Some(rect)
        } else {
            None
        };

        let adjustments = self.color_adjustments;
        let decoded_opt = (!is_proxy_unmodified).then(|| current.decoded.clone());

        let default_name = current
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|stem| {
                if crop_only {
                    format!("{}_cropped.png", stem)
                } else {
                    format!("{}_edited.png", stem)
                }
            })
            .unwrap_or_else(|| "image.png".to_string());
        let start_dir = self
            .library
            .current_dir
            .clone()
            .map(|d| PathBuf::from(crate::library::clean_display_path(&d)));

        cx.spawn_in(window, async move |this, cx| {
            let dest = cx
                .background_executor()
                .spawn(async move {
                    std::thread::spawn(move || {
                        let mut dialog = rfd::FileDialog::new()
                            .set_file_name(&default_name)
                            .add_filter("PNG Image", &["png"])
                            .add_filter("JPEG Image", &["jpg", "jpeg"])
                            .add_filter("WebP Image", &["webp"])
                            .add_filter("BMP Image", &["bmp"])
                            .add_filter("TIFF Image", &["tiff", "tif"])
                            .add_filter("ICO Icon", &["ico"])
                            .add_filter("QOI Image", &["qoi"]);
                        if let Some(dir) = start_dir {
                            if dir.exists() {
                                dialog = dialog.set_directory(dir);
                            }
                        }
                        dialog.save_file()
                    })
                    .join()
                    .ok()
                    .flatten()
                })
                .await;

            if let Some(raw_dest) = dest {
                let dest_path = ensure_save_extension(raw_dest);
                let save_path = dest_path.clone();
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let source = if let Some(d) = decoded_opt {
                            d
                        } else {
                            decode_image_file(&source_path)?
                        };
                        let mut rgba_to_save = if let Some(rect) = crop_rect {
                            let cropped = source
                                .cropped(transform, rect)
                                .ok_or_else(|| anyhow::anyhow!("Failed to crop image"))?;
                            cropped
                                .transformed_first_rgba(ImageTransform::default())
                                .ok_or_else(|| anyhow::anyhow!("Empty image"))?
                        } else {
                            source
                                .transformed_first_rgba(transform)
                                .ok_or_else(|| anyhow::anyhow!("Empty image"))?
                        };
                        adjustments.apply_to_rgba_in_place(&mut rgba_to_save);
                        save_rgba_to_path(&rgba_to_save, &save_path)
                    })
                    .await;
                let _ = this.update(cx, |viewer, cx| match res {
                    Ok(()) => {
                        let msg = format!(
                            "{}: {}",
                            viewer.s().toast_saved,
                            dest_path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                        );
                        viewer.show_toast(msg, cx);
                    }
                    Err(e) => {
                        viewer.show_toast(format!("Save failed: {}", e), cx);
                    }
                });
            }
        })
        .detach();
    }

    pub fn open_path(
        &mut self,
        path: &Path,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let prev_dir = self.library.current_dir.clone();
        if let Some(target) = self.library.open_path(path) {
            self.last_nav_dir = 0;
            if prev_dir != self.library.current_dir {
                for old_thumb in self.thumbnails.drain_all() {
                    cx.drop_image(old_thumb, window.as_deref_mut());
                }
                for evicted in self.cache.retain_only(Some(&target)) {
                    cx.drop_image(evicted.render_image, window.as_deref_mut());
                }
                self.pending_thumbs.clear();
                self.meta_cache.clear();
                win_ext::trim_process_working_set();
            }
            self.persist_config(window.as_deref());
            self.load_image(target, window, cx);
        } else {
            let is_hidden_blocked = self.ignore_hidden_files
                && (crate::library::is_hidden_path(path, None)
                    || path
                        .parent()
                        .is_some_and(|p| crate::library::is_hidden_path(p, None)));
            let msg = if is_hidden_blocked {
                self.s().toast_hidden_ignored
            } else if path.is_dir() {
                self.s().toast_empty_folder
            } else {
                self.s().toast_unsupported
            };
            self.show_toast(msg, cx);
        }
    }

    fn build_loaded_display(
        &self,
        path: PathBuf,
        decoded: DecodedImage,
        file_meta: FileMetadataInfo,
        exif: Option<ExifInfo>,
    ) -> LoadedDisplay {
        let (render_image, w, h) = decoded.with_transform(self.transform);
        LoadedDisplay {
            path,
            decoded,
            render_image,
            display_width: w,
            display_height: h,
            file_meta,
            exif,
            is_cropped: false,
        }
    }

    fn drop_loaded_display(
        &self,
        disp: LoadedDisplay,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if disp.render_image.id != disp.decoded.render_image.id {
            cx.drop_image(disp.render_image, window.as_deref_mut());
        }
        if disp.is_cropped {
            cx.drop_image(disp.decoded.render_image, window);
        }
    }

    pub fn load_image(
        &mut self,
        path: PathBuf,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        self._transform_task = None;
        self._crop_task = None;
        self._fullres_task = None;
        self.error_message = None;
        self.error_needs_heif_plugin = false;
        self.transform.reset();
        self.color_adjustments = ColorAdjustments::default();
        self.color_adjust_mode = false;
        self.pan_offset = Point::default();
        self.reset_crop_selection();
        self.picked_color = None;
        self.pending_save_confirm = None;
        if !self.zoom_locked {
            self.zoom_mode = ZoomMode::FitToWindow;
        }

        if let Some(window) = window.as_deref_mut() {
            let title = path
                .file_name()
                .and_then(|s| s.to_str())
                .map(|n| format!("{} — Simage", n))
                .unwrap_or_else(|| "Simage".to_string());
            window.set_window_title(&title);
        }

        // Fast path: LRU cache hit (ZERO disk I/O on UI thread!)
        if let Some(decoded) = self.cache.get(&path) {
            let (file_meta, exif) = self
                .meta_cache
                .get(&path)
                .cloned()
                .unwrap_or_else(|| (FileMetadataInfo::from_path(&path), None));
            if let Some(prev) = self.current.take() {
                self.drop_loaded_display(prev, window.as_deref_mut(), cx);
            }
            self.current = Some(self.build_loaded_display(path, decoded, file_meta, exif));
            self.reset_animation_state(cx);
            self.loading_path = None;
            self.recompute_fit_zoom();
            if self.window_fit_mode || self.frameless_mode {
                self.needs_window_fit = true;
            }
            self.schedule_prefetch(cx);
            self.schedule_visible_thumbnails(cx);
            if let Some(win) = window {
                self.schedule_idle_memory_trim(win, cx);
            }
            cx.notify();
            return;
        }

        // Async background decode
        self.loading_path = Some(path.clone());
        let load_path = path.clone();
        cx.notify();

        let apply_result = move |viewer: &mut ImageViewer,
                                 mut win: Option<&mut Window>,
                                 cx: &mut Context<ImageViewer>,
                                 result: anyhow::Result<(
            DecodedImage,
            FileMetadataInfo,
            Option<ExifInfo>,
        )>| {
            if viewer.load_generation != generation {
                if let Ok((decoded, _, _)) = result {
                    cx.drop_image(decoded.render_image, win);
                }
                return;
            }
            viewer.loading_path = None;
            match result {
                Ok((decoded, file_meta, exif)) => {
                    let evicted = viewer.cache.insert(load_path.clone(), decoded.clone());
                    let had_evictions = !evicted.is_empty();
                    for item in evicted {
                        cx.drop_image(item.render_image, win.as_deref_mut());
                    }
                    viewer
                        .meta_cache
                        .insert(load_path.clone(), (file_meta.clone(), exif.clone()));
                    if let Some(prev) = viewer.current.take() {
                        viewer.drop_loaded_display(prev, win.as_deref_mut(), cx);
                    }
                    viewer.current = Some(viewer.build_loaded_display(
                        load_path,
                        decoded,
                        file_meta,
                        exif,
                    ));
                    viewer.reset_animation_state(cx);
                    viewer.error_message = None;
                    viewer.error_needs_heif_plugin = false;
                    viewer.recompute_fit_zoom();
                    if viewer.window_fit_mode || viewer.frameless_mode {
                        viewer.needs_window_fit = true;
                    }
                    if had_evictions {
                        win_ext::trim_process_working_set();
                    }
                    viewer.schedule_prefetch(cx);
                    viewer.schedule_visible_thumbnails(cx);
                    if let Some(w) = win.as_deref_mut() {
                        viewer.schedule_idle_memory_trim(w, cx);
                    }
                }
                Err(err) => {
                    if let Some(prev) = viewer.current.take() {
                        viewer.drop_loaded_display(prev, win.as_deref_mut(), cx);
                    }
                    viewer.transform.reset();
                    viewer.crop_mode = false;
                    viewer.reset_crop_selection();
                    viewer.color_picker_mode = false;
                    viewer.picked_color = None;
                    viewer.error_needs_heif_plugin = crate::image_loader::is_heif_path(&load_path)
                        && !crate::heif_codec::plugin_status().is_available();
                    viewer.error_message = Some(format!("{}", err));
                }
            }
            cx.notify();
        };

        let decode_path = path;
        if let Some(win) = window {
            self._load_task = Some(cx.spawn_in(win, async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let decoded = decode_image_for_display(&decode_path)?;
                        let meta = FileMetadataInfo::from_path(&decode_path);
                        let exif = read_exif_info(&decode_path);
                        Ok::<_, anyhow::Error>((decoded, meta, exif))
                    })
                    .await;
                let _ = this.update_in(cx, |viewer, window, cx| {
                    apply_result(viewer, Some(window), cx, result);
                });
            }));
        } else {
            self._load_task = Some(cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let decoded = decode_image_for_display(&decode_path)?;
                        let meta = FileMetadataInfo::from_path(&decode_path);
                        let exif = read_exif_info(&decode_path);
                        Ok::<_, anyhow::Error>((decoded, meta, exif))
                    })
                    .await;
                let _ = this.update(cx, |viewer, cx| {
                    apply_result(viewer, None, cx, result);
                });
            }));
        }
    }

    fn schedule_prefetch(&mut self, cx: &mut Context<Self>) {
        // Skip prefetch on initial single-image open (saves ~2x RAM for quick one-off viewing).
        // After the user starts navigating, prefetch only 1 display proxy in the active direction
        // after a short settle delay.
        let Some(target) = self.library.adjacent_in_direction(self.last_nav_dir) else {
            self._prefetch_task = None;
            return;
        };
        if self.cache.contains(&target) {
            self._prefetch_task = None;
            return;
        }
        let load_gen = self.load_generation;

        self._prefetch_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let p_clone = target.clone();
            let decoded_res = cx
                .background_executor()
                .spawn(async move {
                    let decoded = decode_image_for_display(&p_clone).ok()?;
                    let meta = FileMetadataInfo::from_path(&p_clone);
                    let exif = read_exif_info(&p_clone);
                    Some((p_clone, decoded, meta, exif))
                })
                .await;

            if let Some((path, decoded, meta, exif)) = decoded_res {
                let _ = this.update(cx, |viewer, cx| {
                    if viewer.load_generation != load_gen {
                        cx.drop_image(decoded.render_image, None);
                        return;
                    }
                    viewer.meta_cache.insert(path.clone(), (meta, exif));
                    for evicted in viewer.cache.insert(path, decoded) {
                        cx.drop_image(evicted.render_image, None);
                    }
                });
            }
        }));
    }

    pub fn clear_thumbnails(&mut self, mut window: Option<&mut Window>, cx: &mut Context<Self>) {
        self._thumb_task = None;
        self.pending_thumbs.clear();
        let drained = self.thumbnails.drain_all();
        if !drained.is_empty() {
            for old_thumb in drained {
                cx.drop_image(old_thumb, window.as_deref_mut());
            }
            win_ext::trim_process_working_set();
        }
    }

    /// Reclaim memory when the viewer is idle: drop all prefetched/non-current cached images,
    /// clear hidden thumbnails, and trim the Windows process working set.
    pub fn shrink_memory_for_idle(
        &mut self,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self._prefetch_task = None;
        let keep_path = self.current.as_ref().map(|c| c.path.clone());
        let evicted = self.cache.retain_only(keep_path.as_deref());
        let mut released_any = !evicted.is_empty();
        for item in evicted {
            cx.drop_image(item.render_image, window.as_deref_mut());
        }
        if !self.show_gallery || self.frameless_mode {
            let drained = self.thumbnails.drain_all();
            if !drained.is_empty() {
                released_any = true;
                for old_thumb in drained {
                    cx.drop_image(old_thumb, window.as_deref_mut());
                }
            }
        }
        if released_any {
            win_ext::trim_process_working_set();
        }
    }

    pub fn schedule_idle_memory_trim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gen_id = self.load_generation;
        self._idle_trim_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(25))
                .await;
            let _ = this.update_in(cx, |viewer, window, cx| {
                if viewer.load_generation == gen_id && !viewer.slideshow_active {
                    viewer.shrink_memory_for_idle(Some(window), cx);
                }
            });
        }));
    }

    pub fn schedule_visible_thumbnails(&mut self, cx: &mut Context<Self>) {
        if !self.show_gallery || self.frameless_mode || self.library.is_empty() {
            self._thumb_task = None;
            return;
        }
        let current_idx = self.library.current_index.unwrap_or(0);
        let total = self.library.len();
        let (start, end) =
            crate::ui::gallery_visible_range(current_idx, total, crate::ui::GALLERY_VISIBLE_COUNT);

        // Outward spiral order within the visible 9-item gallery window: closest thumbnails first!
        let mut indices = Vec::with_capacity(end.saturating_sub(start));
        if current_idx >= start && current_idx < end {
            indices.push(current_idx);
        }
        let max_dist = (end.saturating_sub(1).saturating_sub(current_idx))
            .max(current_idx.saturating_sub(start));
        for d in 1..=max_dist {
            if current_idx + d < end {
                indices.push(current_idx + d);
            }
            if current_idx >= d && current_idx - d >= start {
                indices.push(current_idx - d);
            }
        }

        // Clear stale pending markers when replacing the thumbnail task
        self.pending_thumbs.clear();
        let mut to_load = Vec::new();
        for idx in indices {
            let path = &self.library.files[idx];
            if !self.thumbnails.contains_key(path) {
                self.pending_thumbs.insert(path.clone());
                to_load.push(path.clone());
            }
        }

        if to_load.is_empty() {
            self._thumb_task = None;
            return;
        }

        // Cancel any previous stale thumbnail batch by replacing `_thumb_task`,
        // and decode in 4-way parallel micro-batches for instant filmstrip rendering!
        self._thumb_task = Some(cx.spawn(async move |this, cx| {
            for chunk in to_load.chunks(4) {
                let batch_tasks: Vec<_> = chunk
                    .iter()
                    .map(|path| {
                        let p = path.clone();
                        cx.background_executor().spawn(async move {
                            let thumb = decode_thumbnail(&p, 96, 96).ok();
                            (p, thumb)
                        })
                    })
                    .collect();

                let mut batch_results = Vec::with_capacity(batch_tasks.len());
                for t in batch_tasks {
                    batch_results.push(t.await);
                }

                let _ = this.update(cx, |viewer, cx| {
                    let mut changed = false;
                    for (path, thumb) in batch_results {
                        viewer.pending_thumbs.remove(&path);
                        if let Some(img) = thumb {
                            if let Some(evicted) = viewer.thumbnails.insert(path, img) {
                                cx.drop_image(evicted, None);
                            }
                            changed = true;
                        }
                    }
                    if changed {
                        cx.notify();
                    }
                });
            }
        }));
    }

    // --- Navigation ---

    pub fn next_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.next() {
            self.last_nav_dir = 1;
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn prev_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.prev() {
            self.last_nav_dir = -1;
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn first_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.first() {
            self.last_nav_dir = 1;
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn last_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.last() {
            self.last_nav_dir = -1;
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn select_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.current_index == Some(index) && self.current.is_some() {
            return;
        }
        if let Some(path) = self.library.select(index) {
            self.last_nav_dir = 0;
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn install_heif_plugin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.installing_heif_plugin {
            return;
        }
        self.installing_heif_plugin = true;
        let msg = self.s().heif_installing;
        self.show_toast(msg, cx);
        cx.notify();

        self._heif_install_task = Some(cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { crate::heif_codec::install_heif_plugin() })
                .await;

            let _ = this.update_in(cx, |viewer, window, cx| {
                viewer.installing_heif_plugin = false;
                match res {
                    Ok(_) => {
                        viewer.error_needs_heif_plugin = false;
                        let ok_msg = viewer.s().heif_install_ok;
                        viewer.show_toast(ok_msg, cx);
                        if viewer.library.current_path().is_some() {
                            viewer.reload_current(window, cx);
                        }
                    }
                    Err(err) => {
                        viewer.show_toast(format!("{}", err), cx);
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn reload_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.current_path().cloned() {
            if let Some(old) = self.cache.remove(&path) {
                cx.drop_image(old.render_image, Some(window));
            }
            if let Some(old_thumb) = self.thumbnails.remove(&path) {
                cx.drop_image(old_thumb, Some(window));
            }
            self.meta_cache.remove(&path);
            self.load_image(path, Some(window), cx);
            let msg = self.s().toast_reloaded;
            self.show_toast(msg, cx);
        }
    }

    // --- Animated Image Playback (GIF / WebP) ---

    pub fn is_current_animated(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|c| c.render_image.frame_count() > 1)
    }

    pub fn reset_animation_state(&mut self, cx: &mut Context<Self>) {
        self.anim_generation = self.anim_generation.wrapping_add(1);
        self.anim_paused = false;
        self.anim_frame_index = 0;
        if let Some(old) = self.anim_paused_frame.take() {
            cx.drop_image(old, None);
        }
        self._anim_task = None;
        if self.is_current_animated() {
            self.start_animation_ticker(cx);
        }
    }

    fn start_animation_ticker(&mut self, cx: &mut Context<Self>) {
        self.anim_generation = self.anim_generation.wrapping_add(1);
        let anim_gen = self.anim_generation;
        self._anim_task = Some(cx.spawn(async move |this, cx| {
            loop {
                let delay_ms = match this.read_with(cx, |viewer, _| {
                    if viewer.anim_generation != anim_gen || viewer.anim_paused {
                        return None;
                    }
                    let current = viewer.current.as_ref()?;
                    let count = current.render_image.frame_count();
                    if count <= 1 {
                        return None;
                    }
                    let idx = viewer.anim_frame_index % count;
                    let (num, den) = current.render_image.delay(idx).numer_denom_ms();
                    let ms = if den == 0 || num == 0 {
                        100u64
                    } else {
                        (u64::from(num) / u64::from(den)).clamp(16, 10_000)
                    };
                    Some(ms)
                }) {
                    Ok(Some(ms)) => ms,
                    _ => break,
                };

                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;

                let keep_going = this
                    .update(cx, |viewer, cx| {
                        if viewer.anim_generation != anim_gen || viewer.anim_paused {
                            return false;
                        }
                        let Some(current) = &viewer.current else {
                            return false;
                        };
                        let count = current.render_image.frame_count();
                        if count <= 1 {
                            return false;
                        }
                        viewer.anim_frame_index = (viewer.anim_frame_index + 1) % count;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);

                if !keep_going {
                    break;
                }
            }
        }));
    }

    pub fn toggle_animation_playback(&mut self, cx: &mut Context<Self>) {
        if !self.is_current_animated() {
            return;
        }
        if self.anim_paused {
            self.anim_paused = false;
            if let Some(old) = self.anim_paused_frame.take() {
                cx.drop_image(old, None);
            }
            self.start_animation_ticker(cx);
        } else {
            self.anim_paused = true;
            self.anim_generation = self.anim_generation.wrapping_add(1);
            self._anim_task = None;
            self.refresh_paused_animation_frame(cx);
        }
        cx.notify();
    }

    pub fn step_animation_frame(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };
        let count = current.render_image.frame_count();
        if count <= 1 {
            return;
        }
        self.anim_paused = true;
        self.anim_generation = self.anim_generation.wrapping_add(1);
        self._anim_task = None;
        let next = (self.anim_frame_index as isize + delta).rem_euclid(count as isize) as usize;
        self.anim_frame_index = next;
        self.refresh_paused_animation_frame(cx);
        cx.notify();
    }

    fn refresh_paused_animation_frame(&mut self, cx: &mut Context<Self>) {
        if !self.anim_paused {
            return;
        }
        if let Some(old) = self.anim_paused_frame.take() {
            cx.drop_image(old, None);
        }
        if let Some(current) = &self.current {
            if current.render_image.frame_count() > 1 {
                self.anim_paused_frame =
                    extract_single_frame_render_image(&current.render_image, self.anim_frame_index);
            }
        }
    }

    // --- Inline Filename Rename (F2 / Double-click filename) ---

    pub fn open_rename_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };
        let stem = current
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let ext = current
            .path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| format!(".{}", s))
            .unwrap_or_default();
        self.rename_input = stem;
        self.rename_ext = ext;
        self.rename_open = true;
        cx.notify();
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_open = false;
        cx.notify();
    }

    pub fn confirm_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old_path) = self.current.as_ref().map(|c| c.path.clone()) else {
            self.rename_open = false;
            cx.notify();
            return;
        };
        let stem = self.rename_input.trim();
        let invalid = stem.is_empty()
            || stem.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'));
        if invalid {
            let msg = self.s().toast_rename_invalid;
            self.show_toast(msg, cx);
            return;
        }
        let new_name = format!("{}{}", stem, self.rename_ext);
        let Some(parent) = old_path.parent() else {
            return;
        };
        let new_path = parent.join(&new_name);
        if new_path == old_path {
            self.rename_open = false;
            cx.notify();
            return;
        }
        if new_path.exists() {
            let msg = self.s().toast_rename_exists;
            self.show_toast(msg, cx);
            return;
        }
        if let Err(e) = std::fs::rename(&old_path, &new_path) {
            self.show_toast(format!("Rename failed: {}", e), cx);
            return;
        }

        self.rename_open = false;
        if let Some(cached) = self.cache.remove(&old_path) {
            self.cache.insert(new_path.clone(), cached);
        }
        if let Some(thumb) = self.thumbnails.remove(&old_path) {
            self.thumbnails.insert(new_path.clone(), thumb);
        }
        if let Some(meta) = self.meta_cache.remove(&old_path) {
            self.meta_cache.insert(new_path.clone(), meta);
        }
        for f in &mut self.library.files {
            if *f == old_path {
                *f = new_path.clone();
                break;
            }
        }
        if let Some(current) = &mut self.current {
            current.path = new_path.clone();
            current.file_meta = FileMetadataInfo::from_path(&new_path);
        }
        window.set_window_title(&format!("{} — Simage", new_name));
        let msg = format!("{}: {}", self.s().toast_renamed, new_name);
        self.show_toast(msg, cx);
        cx.notify();
    }

    // --- Built-in WYSIWYG Print Preview & Batch Multi-page Print ---

    pub fn open_print_preview(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        let cur_idx = self.library.current_index.unwrap_or(0);
        self.print_dialog.selected_indices.clear();
        if !self.library.is_empty() {
            self.print_dialog.selected_indices.insert(cur_idx);
        }
        self.print_dialog.show_picker = false;
        self.print_dialog.preview_cursor = 0;
        if let Some(old) = self.print_dialog.preview_image.take() {
            cx.drop_image(old, None);
        }
        self.print_dialog.preview_dims = None;
        self.print_dialog.open = true;
        self.context_menu_pos = None;

        if !self.print_dialog.printers_loaded && !self.print_dialog.printers_loading {
            self.print_dialog.printers_loading = true;
            cx.spawn(async move |this, cx| {
                let (printers, default_printer) = cx
                    .background_executor()
                    .spawn(async move { print::list_printers() })
                    .await;
                let _ = this.update(cx, |viewer, cx| {
                    viewer.print_dialog.printers_loading = false;
                    viewer.print_dialog.printers_loaded = true;
                    viewer.print_dialog.available_printers = printers;
                    if viewer.print_dialog.settings.printer.is_none() {
                        viewer.print_dialog.settings.printer = default_printer;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub fn close_print_preview(&mut self, cx: &mut Context<Self>) {
        if !self.print_dialog.submitting {
            self.print_dialog.open = false;
            if let Some(old) = self.print_dialog.preview_image.take() {
                cx.drop_image(old, None);
            }
            self.print_dialog.preview_dims = None;
            cx.notify();
        }
    }

    pub fn print_select_scope_current(&mut self, cx: &mut Context<Self>) {
        let cur_idx = self.library.current_index.unwrap_or(0);
        self.print_dialog.selected_indices.clear();
        if !self.library.is_empty() {
            self.print_dialog.selected_indices.insert(cur_idx);
        }
        self.print_dialog.show_picker = false;
        self.print_dialog.preview_cursor = 0;
        self.refresh_print_preview_page(cx);
    }

    pub fn print_select_scope_all(&mut self, cx: &mut Context<Self>) {
        self.print_dialog.selected_indices.clear();
        for i in 0..self.library.len() {
            self.print_dialog.selected_indices.insert(i);
        }
        self.print_dialog.show_picker = false;
        let cur_idx = self.library.current_index.unwrap_or(0);
        self.print_dialog.preview_cursor = cur_idx.min(self.library.len().saturating_sub(1));
        self.refresh_print_preview_page(cx);
    }

    pub fn print_toggle_custom_picker(&mut self, cx: &mut Context<Self>) {
        self.print_dialog.show_picker = !self.print_dialog.show_picker;
        cx.notify();
    }

    pub fn print_toggle_file_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.print_dialog.selected_indices.contains(&idx) {
            if self.print_dialog.selected_indices.len() > 1 {
                self.print_dialog.selected_indices.remove(&idx);
            }
        } else {
            self.print_dialog.selected_indices.insert(idx);
        }
        let len = self.print_dialog.selected_indices.len().max(1);
        if self.print_dialog.preview_cursor >= len {
            self.print_dialog.preview_cursor = len - 1;
        }
        self.refresh_print_preview_page(cx);
    }

    pub fn step_print_preview(&mut self, delta: isize, cx: &mut Context<Self>) {
        let total = self.library.len();
        let cur_idx = self.library.current_index.unwrap_or(0);
        let selected = self.print_dialog.ordered_selected_indices(total, cur_idx);
        if selected.len() <= 1 {
            return;
        }
        let len = selected.len() as isize;
        let next = (self.print_dialog.preview_cursor as isize + delta).rem_euclid(len) as usize;
        self.print_dialog.preview_cursor = next;
        self.refresh_print_preview_page(cx);
    }

    fn refresh_print_preview_page(&mut self, cx: &mut Context<Self>) {
        self.print_dialog.preview_gen = self.print_dialog.preview_gen.wrapping_add(1);
        let preview_gen = self.print_dialog.preview_gen;
        let total = self.library.len();
        let cur_idx = self.library.current_index.unwrap_or(0);
        let selected = self.print_dialog.ordered_selected_indices(total, cur_idx);
        let target_idx = selected
            .get(
                self.print_dialog
                    .preview_cursor
                    .min(selected.len().saturating_sub(1)),
            )
            .copied()
            .unwrap_or(cur_idx);

        if target_idx == cur_idx {
            if let Some(old) = self.print_dialog.preview_image.take() {
                cx.drop_image(old, None);
            }
            self.print_dialog.preview_dims = None;
            cx.notify();
            return;
        }

        let Some(path) = self.library.files.get(target_idx).cloned() else {
            cx.notify();
            return;
        };
        if let Some(cached) = self.cache.get(&path) {
            if let Some(old) = self.print_dialog.preview_image.take() {
                cx.drop_image(old, None);
            }
            self.print_dialog.preview_dims = Some((cached.info.width, cached.info.height));
            self.print_dialog.preview_image = Some(cached.render_image);
            cx.notify();
            return;
        }

        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { decode_image_for_display(&path) })
                .await;
            let _ = this.update(cx, |viewer, cx| {
                if !viewer.print_dialog.open || viewer.print_dialog.preview_gen != preview_gen {
                    if let Ok(d) = res {
                        cx.drop_image(d.render_image, None);
                    }
                    return;
                }
                if let Ok(decoded) = res {
                    if let Some(old) = viewer.print_dialog.preview_image.take() {
                        cx.drop_image(old, None);
                    }
                    viewer.print_dialog.preview_dims =
                        Some((decoded.info.width, decoded.info.height));
                    viewer.print_dialog.preview_image = Some(decoded.render_image);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn submit_print_job(&mut self, cx: &mut Context<Self>) {
        if self.print_dialog.submitting {
            return;
        }
        let Some(current) = &self.current else {
            return;
        };
        let total = self.library.len();
        let cur_idx = self.library.current_index.unwrap_or(0);
        let selected = self.print_dialog.ordered_selected_indices(total, cur_idx);
        let files: Vec<PathBuf> = if selected.is_empty() {
            vec![current.path.clone()]
        } else {
            selected
                .into_iter()
                .filter_map(|i| self.library.files.get(i).cloned())
                .collect()
        };
        if files.is_empty() {
            return;
        }

        let settings = self.print_dialog.settings.clone();
        let current_path = current.path.clone();
        let transform = self.transform;
        let adjustments = self.color_adjustments;
        let is_cropped = current.is_cropped;
        let current_decoded = if is_cropped {
            Some(current.decoded.clone())
        } else {
            None
        };

        self.print_dialog.submitting = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let mut pages: Vec<image::RgbaImage> = Vec::with_capacity(files.len());
                    for path in &files {
                        let rgba = if *path == current_path {
                            let src = if let Some(ref d) = current_decoded {
                                d.clone()
                            } else {
                                decode_image_file(path)?
                            };
                            let mut r = src
                                .transformed_first_rgba(if is_cropped {
                                    ImageTransform::default()
                                } else {
                                    transform
                                })
                                .ok_or_else(|| anyhow::anyhow!("Empty image"))?;
                            adjustments.apply_to_rgba_in_place(&mut r);
                            r
                        } else {
                            let src = decode_image_file(path)?;
                            src.transformed_first_rgba(ImageTransform::default())
                                .ok_or_else(|| anyhow::anyhow!("Empty image"))?
                        };
                        pages.push(rgba);
                    }
                    print::print_rgba_pages_with_settings(&pages, &settings)
                })
                .await;

            let _ = this.update(cx, |viewer, cx| {
                viewer.print_dialog.submitting = false;
                viewer.print_dialog.open = false;
                if let Some(old) = viewer.print_dialog.preview_image.take() {
                    cx.drop_image(old, None);
                }
                viewer.print_dialog.preview_dims = None;
                match res {
                    Ok(count) => {
                        let printer = viewer
                            .print_dialog
                            .settings
                            .printer
                            .as_deref()
                            .unwrap_or(viewer.s().print_default_printer);
                        let msg = if count > 1 {
                            format!("{} ({} · {})", viewer.s().print_sent_ok, count, printer)
                        } else {
                            format!("{} ({})", viewer.s().print_sent_ok, printer)
                        };
                        viewer.show_toast(msg, cx);
                    }
                    Err(e) => {
                        let prefix = viewer.s().toast_print_failed;
                        viewer.show_toast(format!("{}: {}", prefix, e), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // --- Batch Convert & Resize ---

    pub fn toggle_batch_export(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() && self.library.is_empty() {
            return;
        }
        self.batch_export_open = !self.batch_export_open;
        cx.notify();
    }

    pub fn set_export_scope(&mut self, scope: ExportScope, cx: &mut Context<Self>) {
        self.batch_export_opts.scope = scope;
        cx.notify();
    }

    pub fn set_export_format(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        self.batch_export_opts.format = format;
        cx.notify();
    }

    pub fn set_export_quality(&mut self, quality: u8, cx: &mut Context<Self>) {
        self.batch_export_opts.jpeg_quality = quality.clamp(1, 100);
        cx.notify();
    }

    pub fn set_export_resize(&mut self, resize: ResizePreset, cx: &mut Context<Self>) {
        self.batch_export_opts.resize = resize;
        cx.notify();
    }

    pub fn choose_export_output_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self
            .batch_export_opts
            .output_dir
            .clone()
            .or_else(|| self.library.current_dir.clone())
            .map(|d| PathBuf::from(crate::library::clean_display_path(&d)));
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    std::thread::spawn(move || {
                        let mut dlg = rfd::FileDialog::new();
                        if let Some(dir) = start_dir {
                            dlg = dlg.set_directory(dir);
                        }
                        dlg.pick_folder()
                    })
                    .join()
                    .ok()
                    .flatten()
                })
                .await;
            if let Some(dir) = picked {
                let _ = this.update(cx, |viewer, cx| {
                    viewer.batch_export_opts.output_dir = Some(dir);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn start_batch_export(&mut self, cx: &mut Context<Self>) {
        if self.batch_export_running {
            return;
        }
        let files: Vec<PathBuf> = match self.batch_export_opts.scope {
            ExportScope::Current => self
                .current
                .as_ref()
                .map(|c| vec![c.path.clone()])
                .unwrap_or_default(),
            ExportScope::AllInFolder => self.library.files.clone(),
        };
        if files.is_empty() {
            return;
        }

        let opts = self.batch_export_opts.clone();
        self.batch_export_running = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(async move { run_batch_export(&files, &opts) })
                .await;
            let _ = this.update(cx, |viewer, cx| {
                viewer.batch_export_running = false;
                viewer.batch_export_open = false;
                let msg = if report.failed == 0 {
                    format!("{} ({})", viewer.s().batch_done, report.succeeded)
                } else {
                    format!(
                        "{} ({} ok, {} failed)",
                        viewer.s().batch_done,
                        report.succeeded,
                        report.failed
                    )
                };
                viewer.show_toast(msg, cx);
                cx.notify();
            });
        })
        .detach();
    }

    // --- Light Color Adjustments ---

    pub fn toggle_color_adjust_mode(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.color_adjust_mode = !self.color_adjust_mode;
        if self.color_adjust_mode {
            self.crop_mode = false;
            self.color_picker_mode = false;
        }
        cx.notify();
    }

    pub fn adjust_brightness(&mut self, delta: i16, cx: &mut Context<Self>) {
        self.color_adjustments.brightness =
            (self.color_adjustments.brightness + delta).clamp(-100, 100);
        self.apply_current_transform(cx);
    }

    pub fn adjust_contrast(&mut self, delta: i16, cx: &mut Context<Self>) {
        self.color_adjustments.contrast =
            (self.color_adjustments.contrast + delta).clamp(-100, 100);
        self.apply_current_transform(cx);
    }

    pub fn adjust_saturation(&mut self, delta: i16, cx: &mut Context<Self>) {
        self.color_adjustments.saturation =
            (self.color_adjustments.saturation + delta).clamp(-100, 100);
        self.apply_current_transform(cx);
    }

    pub fn toggle_grayscale(&mut self, cx: &mut Context<Self>) {
        self.color_adjustments.grayscale = !self.color_adjustments.grayscale;
        self.apply_current_transform(cx);
    }

    pub fn toggle_invert(&mut self, cx: &mut Context<Self>) {
        self.color_adjustments.invert = !self.color_adjustments.invert;
        self.apply_current_transform(cx);
    }

    pub fn reset_color_adjustments(&mut self, cx: &mut Context<Self>) {
        if !self.color_adjustments.is_identity() {
            self.color_adjustments = ColorAdjustments::default();
            self.apply_current_transform(cx);
        }
    }

    // --- Transforms & Crop ---

    fn apply_current_transform(&mut self, cx: &mut Context<Self>) {
        self.transform_generation = self.transform_generation.wrapping_add(1);
        let transform_gen = self.transform_generation;
        let load_gen = self.load_generation;
        let transform = self.transform;
        let adjustments = self.color_adjustments;

        let Some(current) = &self.current else {
            return;
        };
        let total_pixels = (current.decoded.render_width as usize)
            .saturating_mul(current.decoded.render_height as usize)
            .saturating_mul(current.decoded.info.frame_count.max(1));

        // Fast path for small single-frame images or identity transform + adjustments
        if (transform.is_identity() && adjustments.is_identity())
            || (current.decoded.info.frame_count <= 1 && total_pixels <= 4_000_000)
        {
            self._transform_task = None;
            if let Some(current) = &mut self.current {
                let old_img = current.render_image.clone();
                let base_id = current.decoded.render_image.id;
                let (render_image, w, h) = current
                    .decoded
                    .with_transform_and_adjustments(transform, adjustments);
                current.render_image = render_image;
                current.display_width = w;
                current.display_height = h;
                if old_img.id != base_id {
                    cx.drop_image(old_img, None);
                }
            }
            self.pan_offset = Point::default();
            self.reset_crop_selection();
            self.recompute_fit_zoom();
            cx.notify();
            return;
        }

        // Background path for large or animated images so UI stays responsive
        let decoded = current.decoded.clone();
        self.pan_offset = Point::default();
        self.reset_crop_selection();
        self._transform_task = Some(cx.spawn(async move |this, cx| {
            let (render_image, w, h) = cx
                .background_executor()
                .spawn(async move {
                    decoded.with_transform_and_adjustments(transform, adjustments)
                })
                .await;
            let _ = this.update(cx, |viewer, cx| {
                if viewer.transform_generation != transform_gen
                    || viewer.load_generation != load_gen
                {
                    cx.drop_image(render_image, None);
                    return;
                }
                if let Some(current) = &mut viewer.current {
                    let old_img = current.render_image.clone();
                    let base_id = current.decoded.render_image.id;
                    current.render_image = render_image;
                    current.display_width = w;
                    current.display_height = h;
                    if old_img.id != base_id {
                        cx.drop_image(old_img, None);
                    }
                }
                viewer.refresh_paused_animation_frame(cx);
                viewer.recompute_fit_zoom();
                cx.notify();
            });
        }));
    }

    pub fn rotate_right(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.transform.rotate_right();
        self.apply_current_transform(cx);
        self.show_toast(format!("{}°", self.transform.rotation), cx);
    }

    pub fn rotate_left(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.transform.rotate_left();
        self.apply_current_transform(cx);
        self.show_toast(format!("{}°", self.transform.rotation), cx);
    }

    pub fn flip_horizontal(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.transform.toggle_flip_h();
        self.apply_current_transform(cx);
        let msg = self.s().toast_flip_h;
        self.show_toast(msg, cx);
    }

    pub fn flip_vertical(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.transform.toggle_flip_v();
        self.apply_current_transform(cx);
        let msg = self.s().toast_flip_v;
        self.show_toast(msg, cx);
    }

    fn reset_crop_selection(&mut self) {
        self.crop_selection = None;
        self.crop_drag_mode = None;
        self.crop_anchor_px = None;
        self.crop_move_origin = None;
    }

    pub fn toggle_crop_mode(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.crop_mode = !self.crop_mode;
        if self.crop_mode {
            self.color_picker_mode = false;
            self.reset_crop_selection();
            self.request_full_res_upgrade(cx);
        } else {
            self.reset_crop_selection();
        }
        cx.notify();
    }

    pub fn set_crop_aspect(&mut self, aspect: CropAspect, cx: &mut Context<Self>) {
        self.crop_aspect = aspect;
        if let (Some(rect), Some(current)) = (self.crop_selection, &self.current) {
            self.crop_selection = Some(fit_crop_rect_to_aspect(
                rect,
                aspect,
                current.display_width,
                current.display_height,
            ));
        }
        cx.notify();
    }

    pub fn apply_crop(&mut self, cx: &mut Context<Self>) {
        let Some(rect) = self.crop_selection else {
            let msg = self.s().toast_crop_empty;
            self.show_toast(msg, cx);
            return;
        };
        let Some(current) = &self.current else {
            return;
        };

        // If still displaying a downscaled proxy, decode full resolution before cropping
        // so we never permanently bake proxy resolution into a cropped image.
        if current.decoded.is_proxy && !current.is_cropped {
            self.crop_generation = self.crop_generation.wrapping_add(1);
            let crop_gen = self.crop_generation;
            let load_gen = self.load_generation;
            let transform_gen = self.transform_generation;
            let path = current.path.clone();
            let meta = current.file_meta.clone();
            let exif = current.exif.clone();
            let transform = self.transform;
            self.crop_mode = false;
            self.reset_crop_selection();
            cx.notify();

            self._crop_task = Some(cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let full = decode_image_file(&path)?;
                        let cropped = full
                            .cropped(transform, rect)
                            .ok_or_else(|| anyhow::anyhow!("Failed to crop full-res image"))?;
                        Ok::<_, anyhow::Error>((path, cropped))
                    })
                    .await;
                let _ = this.update(cx, |viewer, cx| {
                    if viewer.crop_generation == crop_gen {
                        viewer._crop_task = None;
                    }
                    let valid = viewer.load_generation == load_gen
                        && viewer.crop_generation == crop_gen
                        && viewer.transform_generation == transform_gen;
                    match res {
                        Ok((cropped_path, new_decoded)) => {
                            let same_image = viewer
                                .current
                                .as_ref()
                                .is_some_and(|c| c.path == cropped_path);
                            if !valid || !same_image {
                                cx.drop_image(new_decoded.render_image, None);
                                return;
                            }
                            if let Some(prev) = viewer.current.take() {
                                viewer.drop_loaded_display(prev, None, cx);
                            }
                            viewer.transform.reset();
                            viewer.crop_mode = false;
                            viewer.reset_crop_selection();
                            let mut disp = viewer.build_loaded_display(
                                cropped_path,
                                new_decoded,
                                meta,
                                exif,
                            );
                            disp.is_cropped = true;
                            viewer.current = Some(disp);
                            viewer.pan_offset = Point::default();
                            viewer.zoom_mode = ZoomMode::FitToWindow;
                            viewer.recompute_fit_zoom();
                            let msg = viewer.s().toast_crop_applied;
                            viewer.show_toast(msg, cx);
                            cx.notify();
                        }
                        Err(e) => {
                            if valid {
                                viewer.show_toast(format!("Crop failed: {}", e), cx);
                            }
                        }
                    }
                });
            }));
            return;
        }

        let Some(new_decoded) = current.decoded.cropped(self.transform, rect) else {
            return;
        };
        let path = current.path.clone();
        let meta = current.file_meta.clone();
        let exif = current.exif.clone();
        if let Some(prev) = self.current.take() {
            self.drop_loaded_display(prev, None, cx);
        }
        self.transform.reset();
        self.crop_mode = false;
        self.reset_crop_selection();
        let mut disp = self.build_loaded_display(path, new_decoded, meta, exif);
        disp.is_cropped = true;
        self.current = Some(disp);
        self.pan_offset = Point::default();
        self.zoom_mode = ZoomMode::FitToWindow;
        self.recompute_fit_zoom();
        let msg = self.s().toast_crop_applied;
        self.show_toast(msg, cx);
        cx.notify();
    }

    // --- Color Picker ---

    pub fn toggle_color_picker(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.color_picker_mode = !self.color_picker_mode;
        if self.color_picker_mode {
            self.crop_mode = false;
            self.reset_crop_selection();
            self.request_full_res_upgrade(cx);
            let msg = self.s().toast_picker_on;
            self.show_toast(msg, cx);
        } else {
            self.picked_color = None;
            let msg = self.s().toast_picker_off;
            self.show_toast(msg, cx);
        }
        cx.notify();
    }

    pub fn copy_color_text(&mut self, value: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
        let msg = format!("{}: {}", self.s().toast_copied_color, value);
        self.show_toast(msg, cx);
    }

    // --- Coordinate Conversion (Window pos -> Image pixel coords) ---

    pub fn image_display_rect(&self, canvas_size: Size<Pixels>) -> Option<(f32, f32, f32, f32)> {
        let current = self.current.as_ref()?;
        let zoom = self.effective_zoom(canvas_size);
        let disp_w = (current.display_width as f32) * zoom;
        let disp_h = (current.display_height as f32) * zoom;
        let cw = f32::from(canvas_size.width);
        let ch = f32::from(canvas_size.height);
        let left = (cw - disp_w) * 0.5 + f32::from(self.pan_offset.x);
        let top = (ch - disp_h) * 0.5 + f32::from(self.pan_offset.y);
        Some((left, top, disp_w, disp_h))
    }

    fn window_pos_to_image_pixel_unclamped(&self, pos: Point<Pixels>) -> Option<(f32, f32)> {
        let current = self.current.as_ref()?;
        let (left, top, disp_w, disp_h) = self.image_display_rect(self.last_canvas_size)?;
        if disp_w <= 0.0 || disp_h <= 0.0 {
            return None;
        }
        let cx_pos = f32::from(pos.x) - f32::from(self.last_canvas_origin.x);
        let cy_pos = f32::from(pos.y) - f32::from(self.last_canvas_origin.y);
        let rel_x = (cx_pos - left) / disp_w;
        let rel_y = (cy_pos - top) / disp_h;
        Some((
            rel_x * (current.display_width as f32),
            rel_y * (current.display_height as f32),
        ))
    }

    fn window_pos_to_image_pixel(&self, pos: Point<Pixels>, clamp: bool) -> Option<(f32, f32)> {
        let current = self.current.as_ref()?;
        let (left, top, disp_w, disp_h) = self.image_display_rect(self.last_canvas_size)?;
        if disp_w <= 0.0 || disp_h <= 0.0 {
            return None;
        }
        let cx_pos = f32::from(pos.x) - f32::from(self.last_canvas_origin.x);
        let cy_pos = f32::from(pos.y) - f32::from(self.last_canvas_origin.y);
        let rel_x = (cx_pos - left) / disp_w;
        let rel_y = (cy_pos - top) / disp_h;
        if !clamp && (rel_x < 0.0 || rel_x >= 1.0 || rel_y < 0.0 || rel_y >= 1.0) {
            return None;
        }
        let img_x = (rel_x.clamp(0.0, 1.0)) * (current.display_width as f32);
        let img_y = (rel_y.clamp(0.0, 1.0)) * (current.display_height as f32);
        Some((img_x, img_y))
    }

    fn sample_color_at_window_pos(&self, pos: Point<Pixels>) -> Option<PickedColor> {
        let (ix, iy) = self.window_pos_to_image_pixel(pos, false)?;
        let current = self.current.as_ref()?;
        let x = (ix.floor() as u32).min(current.display_width.saturating_sub(1));
        let y = (iy.floor() as u32).min(current.display_height.saturating_sub(1));
        let tex_sz = current.render_image.size(0);
        let tw = tex_sz.width.0.max(1) as u32;
        let th = tex_sz.height.0.max(1) as u32;
        let sx = ((ix / current.display_width.max(1) as f32) * tw as f32)
            .floor()
            .clamp(0.0, (tw - 1) as f32) as u32;
        let sy = ((iy / current.display_height.max(1) as f32) * th as f32)
            .floor()
            .clamp(0.0, (th - 1) as f32) as u32;
        let p = sample_bgra_pixel(&current.render_image, sx, sy)?;
        Some(PickedColor {
            x,
            y,
            r: p[0],
            g: p[1],
            b: p[2],
            a: p[3],
        })
    }

    /// Lazily upgrade a viewport display proxy to full resolution in the background when needed
    /// (deep zoom, 100% view, crop, or color picker).
    pub fn request_full_res_upgrade(&mut self, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };
        if !current.decoded.is_proxy || current.is_cropped {
            return;
        }
        if self.fullres_loading_gen == self.load_generation {
            return;
        }
        self.fullres_loading_gen = self.load_generation;
        let load_gen = self.load_generation;
        let transform_gen = self.transform_generation;
        let path = current.path.clone();
        let transform = self.transform;

        self._fullres_task = Some(cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let full = decode_image_file(&path)?;
                    let (render_image, w, h) = full.with_transform(transform);
                    Ok::<_, anyhow::Error>((full, render_image, w, h))
                })
                .await;

            match res {
                Ok((full, render_image, w, h)) => {
                    let _ = this.update(cx, |viewer, cx| {
                        if viewer.load_generation != load_gen {
                            cx.drop_image(render_image, None);
                            cx.drop_image(full.render_image, None);
                            return;
                        }
                        if let Some(current) = &mut viewer.current {
                            if current.is_cropped {
                                cx.drop_image(render_image, None);
                                cx.drop_image(full.render_image, None);
                                return;
                            }
                            let old_render = current.render_image.clone();
                            let old_base = current.decoded.render_image.clone();
                            let old_in_cache = viewer.cache.contains(&current.path);
                            current.decoded = full;
                            if viewer.transform_generation != transform_gen {
                                // User rotated/flipped while upgrading: discard stale orientation
                                // and re-apply the latest transform to the full-res image.
                                if render_image.id != current.decoded.render_image.id {
                                    cx.drop_image(render_image, None);
                                }
                                if !old_in_cache {
                                    cx.drop_image(old_base, None);
                                }
                                viewer.apply_current_transform(cx);
                                return;
                            }
                            current.render_image = render_image;
                            current.display_width = w;
                            current.display_height = h;
                            if old_render.id != old_base.id {
                                cx.drop_image(old_render, None);
                            }
                            if !old_in_cache {
                                cx.drop_image(old_base, None);
                            }
                            cx.notify();
                        }
                    });
                }
                Err(_) => {
                    let _ = this.update(cx, |viewer, _cx| {
                        if viewer.fullres_loading_gen == load_gen {
                            viewer.fullres_loading_gen = 0;
                        }
                    });
                }
            }
        }));
    }

    fn maybe_upgrade_full_res_for_zoom(&mut self, cx: &mut Context<Self>) {
        let needs_upgrade = if let Some(current) = &self.current {
            if current.decoded.is_proxy && !current.is_cropped {
                let zoom = self.effective_zoom(self.last_canvas_size);
                let disp_w = (current.display_width as f32) * zoom;
                let proxy_w = if matches!(self.transform.rotation, 90 | 270) {
                    current.decoded.render_height as f32
                } else {
                    current.decoded.render_width as f32
                };
                zoom >= 0.99 || disp_w > proxy_w * 1.05
            } else {
                false
            }
        } else {
            false
        };
        if needs_upgrade {
            self.request_full_res_upgrade(cx);
        }
    }

    // --- Zoom, Pan & Window Fit (F9) ---

    pub fn compute_fit_scale(&self, canvas_size: Size<Pixels>) -> f32 {
        let Some(current) = &self.current else {
            return 1.0;
        };
        let img_w = current.display_width.max(1) as f32;
        let img_h = current.display_height.max(1) as f32;
        let pad = if self.frameless_mode {
            0.0
        } else {
            crate::ui::CANVAS_FIT_PADDING
        };
        let avail_w = (f32::from(canvas_size.width) - pad).max(64.0);
        let avail_h = (f32::from(canvas_size.height) - pad).max(64.0);
        let scale = (avail_w / img_w).min(avail_h / img_h);
        scale.min(1.0).max(0.02)
    }

    pub fn recompute_fit_zoom(&mut self) {
        match self.zoom_mode {
            ZoomMode::FitToWindow => {
                self.zoom_scale = self.compute_fit_scale(self.last_canvas_size);
            }
            ZoomMode::ActualSize => {
                self.zoom_scale = 1.0;
            }
            ZoomMode::Custom => {}
        }
    }

    pub fn effective_zoom(&self, canvas_size: Size<Pixels>) -> f32 {
        match self.zoom_mode {
            ZoomMode::FitToWindow => self.compute_fit_scale(canvas_size),
            ZoomMode::ActualSize => 1.0,
            ZoomMode::Custom => self.zoom_scale,
        }
    }

    pub fn set_fit_to_window(&mut self, cx: &mut Context<Self>) {
        self.zoom_mode = ZoomMode::FitToWindow;
        self.pan_offset = Point::default();
        self.recompute_fit_zoom();
        cx.notify();
    }

    pub fn set_actual_size(&mut self, cx: &mut Context<Self>) {
        self.zoom_mode = ZoomMode::ActualSize;
        self.zoom_scale = 1.0;
        self.pan_offset = Point::default();
        self.maybe_upgrade_full_res_for_zoom(cx);
        cx.notify();
    }

    pub fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let center = Point::new(
            self.last_canvas_origin.x + self.last_canvas_size.width * 0.5,
            self.last_canvas_origin.y + self.last_canvas_size.height * 0.5,
        );
        self.zoom_at(factor, center, cx);
    }

    /// Zoom smoothly anchored at the mouse cursor position so the pixel under the cursor stays stationary.
    pub fn zoom_at(&mut self, factor: f32, cursor_window_pos: Point<Pixels>, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        let old_scale = self.effective_zoom(self.last_canvas_size);
        let new_scale = (old_scale * factor).clamp(0.05, 16.0);
        let ratio = new_scale / old_scale.max(0.0001);

        let cw = f32::from(self.last_canvas_size.width);
        let ch = f32::from(self.last_canvas_size.height);
        let rel_x = (f32::from(cursor_window_pos.x) - f32::from(self.last_canvas_origin.x)) - cw * 0.5;
        let rel_y = (f32::from(cursor_window_pos.y) - f32::from(self.last_canvas_origin.y)) - ch * 0.5;

        let old_pan_x = f32::from(self.pan_offset.x);
        let old_pan_y = f32::from(self.pan_offset.y);
        let new_pan_x = rel_x - (rel_x - old_pan_x) * ratio;
        let new_pan_y = rel_y - (rel_y - old_pan_y) * ratio;

        self.zoom_mode = ZoomMode::Custom;
        self.zoom_scale = new_scale;
        self.pan_offset = Point::new(px(new_pan_x), px(new_pan_y));
        self.maybe_upgrade_full_res_for_zoom(cx);
        cx.notify();
    }

    pub fn toggle_zoom_lock(&mut self, cx: &mut Context<Self>) {
        self.zoom_locked = !self.zoom_locked;
        if self.zoom_locked {
            self.zoom_scale = self.effective_zoom(self.last_canvas_size);
            self.zoom_mode = ZoomMode::Custom;
            self.show_toast(
                format!("{} {:.0}%", self.s().badge_locked, self.zoom_scale * 100.0),
                cx,
            );
        } else {
            let msg = self.s().toast_zoom_unlocked;
            self.show_toast(msg, cx);
        }
        self.persist_config(None);
        cx.notify();
    }

    /// Schedule an asynchronous Win32 window resize (outside GPUI's AppCell borrow) so `WM_SIZE`
    /// is processed cleanly by GPUI and the image immediately re-centers and fits the new viewport.
    pub fn schedule_window_fit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };
        let scale_for_fit = match self.zoom_mode {
            ZoomMode::ActualSize => 1.0,
            ZoomMode::Custom => self.zoom_scale,
            ZoomMode::FitToWindow => 1.0,
        };
        let img_w = (current.display_width as f32) * scale_for_fit;
        let img_h = (current.display_height as f32) * scale_for_fit;

        let toolbar_h = if self.show_toolbar && !self.frameless_mode {
            crate::ui::TOOLBAR_HEIGHT
        } else {
            0.0
        };
        let gallery_h = if self.show_gallery && !self.frameless_mode && !self.library.is_empty() {
            crate::ui::GALLERY_HEIGHT
        } else {
            0.0
        };
        let status_h = if !self.frameless_mode {
            crate::ui::STATUSBAR_HEIGHT
        } else {
            0.0
        };
        let info_w = if self.show_info && !self.frameless_mode {
            crate::ui::INFO_PANEL_WIDTH
        } else {
            0.0
        };
        let pad = if self.frameless_mode {
            0.0
        } else {
            crate::ui::CANVAS_FIT_PADDING
        };

        let chrome_w = info_w + pad;
        let chrome_h = toolbar_h + gallery_h + status_h + pad;
        let frameless = self.frameless_mode;

        let Some(raw_hwnd) = win_ext::raw_hwnd_from_window(window) else {
            return;
        };
        let scale = window.scale_factor();
        self.pan_offset = Point::default();

        cx.spawn_in(window, async move |this, cx| {
            // Run SetWindowPos OUTSIDE any cx.update() borrow so WM_SIZE is handled cleanly by GPUI
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            win_ext::fit_hwnd_to_image_size(raw_hwnd, scale, img_w, img_h, chrome_w, chrome_h, frameless);
            cx.background_executor()
                .timer(Duration::from_millis(24))
                .await;
            let _ = this.update_in(cx, |viewer, window, cx| {
                viewer.pan_offset = Point::default();
                viewer.recompute_fit_zoom();
                window.refresh();
                cx.notify();
            });
        })
        .detach();
    }

    /// F9: Toggle Window Fit mode (auto-fits window to image now & on image switch).
    pub fn fit_window_to_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_fit_mode = !self.window_fit_mode;
        if self.window_fit_mode {
            self.zoom_mode = ZoomMode::FitToWindow;
            self.schedule_window_fit(window, cx);
            let msg = self.s().toast_window_fit;
            self.show_toast(msg, cx);
        } else {
            let msg = self.s().toast_window_fit_off;
            self.show_toast(msg, cx);
        }
        cx.notify();
    }

    // --- Window Mode: Frameless (F11), Frameless+WindowFit (F10), Fullscreen (Alt+Enter), Always-on-Top ---

    fn apply_frameless_state(
        &mut self,
        enable: bool,
        enable_window_fit: bool,
        toast_msg: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.frameless_mode = enable;
        self.window_fit_mode = enable_window_fit;
        let is_dark = self.theme_mode == ThemeMode::Dark;
        let raw_hwnd = win_ext::raw_hwnd_from_window(window);
        if enable {
            self.zoom_mode = ZoomMode::FitToWindow;
            self.pan_offset = Point::default();
            self.clear_thumbnails(Some(window), cx);
        } else if self.show_gallery {
            self.schedule_visible_thumbnails(cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
            if let Some(hwnd) = raw_hwnd {
                win_ext::set_hwnd_frameless(hwnd, enable);
                if !enable {
                    win_ext::set_hwnd_dark_mode(hwnd, is_dark);
                }
            }
            if enable {
                let _ = this.update_in(cx, |viewer, window, cx| {
                    viewer.schedule_window_fit(window, cx);
                });
            } else {
                let _ = this.update_in(cx, |viewer, window, cx| {
                    viewer.pan_offset = Point::default();
                    viewer.recompute_fit_zoom();
                    window.refresh();
                    cx.notify();
                });
            }
        })
        .detach();

        self.persist_config(None);
        self.show_toast(toast_msg, cx);
        cx.notify();
    }

    pub fn toggle_frameless(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.frameless_mode {
            self.pre_frameless_window_fit = self.window_fit_mode;
            let msg = self.s().toast_frameless_on;
            self.apply_frameless_state(true, true, msg, window, cx);
        } else {
            let restore_fit = self.pre_frameless_window_fit;
            self.pre_frameless_window_fit = false;
            let msg = self.s().toast_frameless_off;
            self.apply_frameless_state(false, restore_fit, msg, window, cx);
        }
    }

    pub fn toggle_frameless_fit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.frameless_mode && self.window_fit_mode {
            self.pre_frameless_window_fit = false;
            let msg = self.s().toast_frameless_off;
            self.apply_frameless_state(false, false, msg, window, cx);
        } else {
            if !self.frameless_mode {
                self.pre_frameless_window_fit = self.window_fit_mode;
            }
            let msg = self.s().toast_frameless_fit_on;
            self.apply_frameless_state(true, true, msg, window, cx);
        }
    }

    pub fn toggle_always_on_top(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.always_on_top = !self.always_on_top;
        win_ext::set_always_on_top(window, self.always_on_top);
        self.persist_config(Some(window));
        let msg = if self.always_on_top {
            self.s().toast_pinned_on
        } else {
            self.s().toast_pinned_off
        };
        self.show_toast(msg, cx);
        cx.notify();
    }

    // --- File & System Integration Actions ---

    pub fn request_trash_current(&mut self, cx: &mut Context<Self>) {
        if self.library.current_path().is_none() {
            return;
        }
        self.pending_delete_confirm = true;
        cx.notify();
    }

    pub fn cancel_trash(&mut self, cx: &mut Context<Self>) {
        self.pending_delete_confirm = false;
        cx.notify();
    }

    pub fn confirm_trash_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_delete_confirm = false;
        let Some(old_path) = self.library.current_path().cloned() else {
            return;
        };
        match self.library.trash_current() {
            Ok(next_opt) => {
                if let Some(old) = self.cache.remove(&old_path) {
                    cx.drop_image(old.render_image, Some(window));
                }
                if let Some(old_thumb) = self.thumbnails.remove(&old_path) {
                    cx.drop_image(old_thumb, Some(window));
                }
                self.meta_cache.remove(&old_path);
                if let Some(next_path) = next_opt {
                    self.load_image(next_path, Some(window), cx);
                } else {
                    self.load_generation = self.load_generation.wrapping_add(1);
                    self._load_task = None;
                    self._transform_task = None;
                    self._crop_task = None;
                    self._fullres_task = None;
                    self.loading_path = None;
                    self.error_message = None;
                    self.error_needs_heif_plugin = false;
                    self.transform.reset();
                    if let Some(prev) = self.current.take() {
                        self.drop_loaded_display(prev, Some(window), cx);
                    }
                    self.crop_mode = false;
                    self.reset_crop_selection();
                    self.color_picker_mode = false;
                    self.picked_color = None;
                    self.slideshow_active = false;
                    self._slideshow_task = None;
                    self.transform.reset();
                    window.set_window_title("Simage");
                }
                let msg = self.s().toast_trashed;
                self.show_toast(msg, cx);
                cx.notify();
            }
            Err(err) => {
                self.show_toast(format!("Delete failed: {}", err), cx);
            }
        }
    }

    pub fn reveal_current(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.library.current_path() {
            if let Err(err) = reveal_in_file_manager(path) {
                self.show_toast(format!("Failed to reveal file: {}", err), cx);
            }
        }
    }

    pub fn copy_image_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };
        if current.decoded.is_proxy && !current.is_cropped {
            let path = current.path.clone();
            let transform = self.transform;
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let full = decode_image_file(&path)?;
                        let (render_img, _, _) = full.with_transform(transform);
                        let sz = render_img.size(0);
                        let w = sz.width.0.max(0) as u32;
                        let h = sz.height.0.max(0) as u32;
                        let bgra = render_img
                            .as_bytes(0)
                            .ok_or_else(|| anyhow::anyhow!("Empty image"))?;
                        win_ext::copy_bgra_to_clipboard(w, h, bgra)
                    })
                    .await;
                let _ = this.update(cx, |viewer, cx| match res {
                    Ok(()) => {
                        let msg = viewer.s().toast_copied_image;
                        viewer.show_toast(msg, cx);
                    }
                    Err(err) => viewer.show_toast(format!("Copy failed: {}", err), cx),
                });
            })
            .detach();
            return;
        }
        let render_img = current.render_image.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let sz = render_img.size(0);
                    let w = sz.width.0.max(0) as u32;
                    let h = sz.height.0.max(0) as u32;
                    let bgra = render_img
                        .as_bytes(0)
                        .ok_or_else(|| anyhow::anyhow!("Empty image"))?;
                    win_ext::copy_bgra_to_clipboard(w, h, bgra)
                })
                .await;
            let _ = this.update(cx, |viewer, cx| match res {
                Ok(()) => {
                    let msg = viewer.s().toast_copied_image;
                    viewer.show_toast(msg, cx);
                }
                Err(err) => {
                    viewer.show_toast(format!("Copy failed: {}", err), cx);
                }
            });
        })
        .detach();
    }

    /// Print the current image via the native Windows Print Pictures wizard (with Win32 GDI fallback).
    /// Supports all formats (WebP, AVIF, HEIC, SVG, RAW) and active transforms/crops by
    /// exporting a clean temporary PNG when needed.
    pub fn print_current_image(&mut self, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };

        let ext = current
            .path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let doc_name = current.file_meta.file_name.clone();
        let can_use_original = !current.is_cropped
            && self.transform.is_identity()
            && matches!(
                ext.as_str(),
                "jpg" | "jpeg" | "png" | "bmp" | "tif" | "tiff" | "gif"
            );

        if can_use_original {
            let path = current.path.clone();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move { win_ext::print_image_file(&path, &doc_name, None) })
                    .await;
                let _ = this.update(cx, |viewer, cx| match res {
                    Ok(true) => {
                        let msg = viewer.s().toast_print_opened;
                        viewer.show_toast(msg, cx);
                    }
                    Ok(false) => {}
                    Err(e) => {
                        let prefix = viewer.s().toast_print_failed;
                        viewer.show_toast(format!("{}: {}", prefix, e), cx);
                    }
                });
            })
            .detach();
            return;
        }

        let is_proxy_unmodified = current.decoded.is_proxy && !current.is_cropped;
        let path = current.path.clone();
        let transform = self.transform;
        let decoded_opt = (!is_proxy_unmodified).then(|| current.decoded.clone());

        let stem = current
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let safe_stem = if stem.trim().is_empty() {
            "image".to_string()
        } else {
            stem
        };

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let source = if let Some(d) = decoded_opt {
                        d
                    } else {
                        decode_image_file(&path)?
                    };
                    let rgba = source
                        .transformed_first_rgba(transform)
                        .ok_or_else(|| anyhow::anyhow!("Empty image"))?;

                    let print_dir = std::env::temp_dir().join("Simage").join("print");
                    std::fs::create_dir_all(&print_dir)?;
                    if let Ok(entries) = std::fs::read_dir(&print_dir) {
                        for entry in entries.flatten() {
                            let _ = std::fs::remove_file(entry.path());
                        }
                    }
                    let temp_png = print_dir.join(format!("{}.png", safe_stem));
                    save_rgba_to_path(&rgba, &temp_png)?;

                    let fallback = (rgba.width(), rgba.height(), rgba.into_raw());
                    win_ext::print_image_file(&temp_png, &doc_name, Some(fallback))
                })
                .await;
            let _ = this.update(cx, |viewer, cx| match res {
                Ok(true) => {
                    let msg = viewer.s().toast_print_opened;
                    viewer.show_toast(msg, cx);
                }
                Ok(false) => {}
                Err(e) => {
                    let prefix = viewer.s().toast_print_failed;
                    viewer.show_toast(format!("{}: {}", prefix, e), cx);
                }
            });
        })
        .detach();
    }

    /// Set the current image as Windows desktop wallpaper.
    /// Supports all formats (WebP, AVIF, HEIC, SVG, RAW) and active transforms/crops by
    /// exporting to `%APPDATA%\Simage\wallpaper.png` when needed.
    pub fn set_current_as_wallpaper(&mut self, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };
        let ext = current
            .path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let can_use_original = !current.is_cropped
            && self.transform.is_identity()
            && matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp");

        if can_use_original {
            let path = current.path.clone();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move { win_ext::set_desktop_wallpaper(&path) })
                    .await;
                let _ = this.update(cx, |viewer, cx| match res {
                    Ok(()) => {
                        let msg = viewer.s().toast_wallpaper_ok;
                        viewer.show_toast(msg, cx);
                    }
                    Err(e) => viewer.show_toast(format!("Wallpaper failed: {}", e), cx),
                });
            })
            .detach();
            return;
        }

        let is_proxy_unmodified = current.decoded.is_proxy && !current.is_cropped;
        let path = current.path.clone();
        let transform = self.transform;
        let decoded_opt = (!is_proxy_unmodified).then(|| current.decoded.clone());
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let source = if let Some(d) = decoded_opt {
                        d
                    } else {
                        decode_image_file(&path)?
                    };
                    let rgba = source
                        .transformed_first_rgba(transform)
                        .ok_or_else(|| anyhow::anyhow!("Empty image"))?;
                    let dir = dirs::config_dir()
                        .unwrap_or_else(std::env::temp_dir)
                        .join("Simage");
                    std::fs::create_dir_all(&dir)?;
                    let wp_path = dir.join("wallpaper.png");
                    save_rgba_to_path(&rgba, &wp_path)?;
                    win_ext::set_desktop_wallpaper(&wp_path)
                })
                .await;
            let _ = this.update(cx, |viewer, cx| match res {
                Ok(()) => {
                    let msg = viewer.s().toast_wallpaper_ok;
                    viewer.show_toast(msg, cx);
                }
                Err(e) => viewer.show_toast(format!("Wallpaper failed: {}", e), cx),
            });
        })
        .detach();
    }

    pub fn sort_summary(&self) -> String {
        let s = self.s();
        let by = match self.library.sort_by {
            SortBy::Name => s.sort_name,
            SortBy::Modified => s.sort_modified,
            SortBy::Size => s.sort_size,
        };
        let ord = match self.library.sort_order {
            SortOrder::Asc => s.sort_asc,
            SortOrder::Desc => s.sort_desc,
        };
        format!("{} · {}", by, ord)
    }

    pub fn cycle_sort_mode(&mut self, cx: &mut Context<Self>) {
        let (next_by, next_order) = match (self.library.sort_by, self.library.sort_order) {
            (SortBy::Name, SortOrder::Asc) => (SortBy::Name, SortOrder::Desc),
            (SortBy::Name, SortOrder::Desc) => (SortBy::Modified, SortOrder::Desc),
            (SortBy::Modified, SortOrder::Desc) => (SortBy::Modified, SortOrder::Asc),
            (SortBy::Modified, SortOrder::Asc) => (SortBy::Size, SortOrder::Desc),
            (SortBy::Size, SortOrder::Desc) => (SortBy::Size, SortOrder::Asc),
            (SortBy::Size, SortOrder::Asc) => (SortBy::Name, SortOrder::Asc),
        };
        self.library.set_sort(next_by, next_order);
        self.persist_config(None);
        self.schedule_visible_thumbnails(cx);
        let msg = format!("{}: {}", self.s().toast_sort_changed, self.sort_summary());
        self.show_toast(msg, cx);
        cx.notify();
    }

    pub fn open_github_repo(&mut self) {
        win_ext::open_url_in_browser(GITHUB_REPO_URL);
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu_pos.is_some() {
            self.context_menu_pos = None;
            cx.notify();
        }
    }

    pub fn handle_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        self.context_menu_pos = Some(event.position);
        cx.notify();
    }

    pub fn copy_current_path(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.library.current_path() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                crate::library::clean_display_path(path),
            ));
            let msg = self.s().toast_copied_path;
            self.show_toast(msg, cx);
        }
    }

    pub fn open_settings(
        &mut self,
        initial_tab: SettingsTab,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_modal.open && self.settings_modal.active_tab == initial_tab {
            self.settings_modal.open = false;
        } else {
            self.settings_modal.active_tab = initial_tab;
            self.settings_modal.open = true;
            self.context_menu_pos = None;
        }
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_modal.open {
            self.settings_modal.open = false;
            cx.notify();
        }
    }

    pub fn settings_toggle_toolbar(&mut self, cx: &mut Context<Self>) {
        self.show_toolbar = !self.show_toolbar;
        self.persist_config(None);
        cx.notify();
    }

    pub fn toggle_open_last_file(&mut self, cx: &mut Context<Self>) {
        self.open_last_file = !self.open_last_file;
        self.persist_config(None);
        cx.notify();
    }

    pub fn toggle_remember_window_size(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.remember_window_size = !self.remember_window_size;
        self.persist_config(Some(window));
        cx.notify();
    }

    pub fn toggle_ignore_hidden_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ignore_hidden_files = !self.ignore_hidden_files;
        self.library.ignore_hidden_files = self.ignore_hidden_files;
        self.persist_config(Some(window));
        self.refresh_library_after_filter_change(window, cx);
        cx.notify();
    }

    fn refresh_library_after_filter_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.current_dir.is_none() {
            return;
        }
        let prev_path = self.current.as_ref().map(|c| c.path.clone());
        match self.library.rescan_current_dir() {
            Some(target) => {
                for old_thumb in self.thumbnails.drain_all() {
                    cx.drop_image(old_thumb, Some(window));
                }
                self.pending_thumbs.clear();
                if prev_path.as_ref() != Some(&target) {
                    self.load_image(target, Some(window), cx);
                } else {
                    self.schedule_visible_thumbnails(cx);
                }
            }
            None => {
                for old_thumb in self.thumbnails.drain_all() {
                    cx.drop_image(old_thumb, Some(window));
                }
                for evicted in self.cache.retain_only(None) {
                    cx.drop_image(evicted.render_image, Some(window));
                }
                self.pending_thumbs.clear();
                if let Some(old) = self.current.take() {
                    self.drop_loaded_display(old, Some(window), cx);
                }
                self.loading_path = None;
                self.error_message = None;
                self.error_needs_heif_plugin = false;
                self.reset_animation_state(cx);
            }
        }
    }

    pub fn settings_toggle_extension(&mut self, ext: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self
            .config
            .associated_extensions
            .iter()
            .position(|e| e.eq_ignore_ascii_case(ext))
        {
            self.config.associated_extensions.remove(pos);
        } else {
            self.config.associated_extensions.push(ext.to_string());
        }
        self.persist_config(None);
        cx.notify();
    }

    pub fn settings_select_all_extensions(&mut self, cx: &mut Context<Self>) {
        self.config.associated_extensions = crate::config::DEFAULT_ASSOCIATED_EXTENSIONS
            .iter()
            .map(|s| s.to_string())
            .collect();
        self.persist_config(None);
        cx.notify();
    }

    pub fn settings_clear_all_extensions(&mut self, cx: &mut Context<Self>) {
        self.config.associated_extensions.clear();
        self.persist_config(None);
        cx.notify();
    }

    pub fn settings_register_associations(&mut self, cx: &mut Context<Self>) {
        let exts = self.config.associated_extensions.clone();
        let ok_msg = self.s().toast_assoc_ok;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::register_file_associations(&exts) })
                .await;
            let _ = this.update(cx, |viewer, cx| match res {
                Ok(()) => viewer.show_toast(ok_msg, cx),
                Err(e) => viewer.show_toast(format!("Error: {}", e), cx),
            });
        })
        .detach();
    }

    pub fn settings_unregister_associations(&mut self, cx: &mut Context<Self>) {
        let ok_msg = self.s().toast_assoc_removed;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::unregister_file_associations() })
                .await;
            let _ = this.update(cx, |viewer, cx| match res {
                Ok(()) => viewer.show_toast(ok_msg, cx),
                Err(e) => viewer.show_toast(format!("Error: {}", e), cx),
            });
        })
        .detach();
    }

    pub fn settings_register_context_menu(&mut self, cx: &mut Context<Self>) {
        let ok_msg = self.s().toast_ctx_menu_ok;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::register_context_menu() })
                .await;
            let _ = this.update(cx, |viewer, cx| match res {
                Ok(()) => viewer.show_toast(ok_msg, cx),
                Err(e) => viewer.show_toast(format!("Error: {}", e), cx),
            });
        })
        .detach();
    }

    pub fn settings_unregister_context_menu(&mut self, cx: &mut Context<Self>) {
        let ok_msg = self.s().toast_ctx_menu_removed;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::unregister_context_menu() })
                .await;
            let _ = this.update(cx, |viewer, cx| match res {
                Ok(()) => viewer.show_toast(ok_msg, cx),
                Err(e) => viewer.show_toast(format!("Error: {}", e), cx),
            });
        })
        .detach();
    }

    pub fn settings_uninstall_heif_plugin(&mut self, cx: &mut Context<Self>) {
        let ok_msg = self.s().heif_uninstall_ok;
        match crate::heif_codec::uninstall_heif_plugin() {
            Ok(()) => self.show_toast(ok_msg, cx),
            Err(e) => self.show_toast(format!("Error: {}", e), cx),
        }
        cx.notify();
    }

    pub fn settings_check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.settings_modal.update_state = UpdateState::Checking;
        cx.notify();

        self.settings_modal._update_task = Some(cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    win_ext::check_github_latest_release(GITHUB_LATEST_RELEASE_API)
                })
                .await;

            let _ = this.update(cx, |viewer, cx| {
                viewer.settings_modal.update_state = match res {
                    Ok(info) => {
                        if win_ext::is_newer_version(APP_VERSION, &info.tag_name) {
                            UpdateState::UpdateAvailable(info)
                        } else {
                            UpdateState::UpToDate {
                                latest_tag: info.tag_name,
                            }
                        }
                    }
                    Err(e) => UpdateState::Failed(format!("{}", e)),
                };
                cx.notify();
            });
        }));
    }

    pub fn settings_start_silent_upgrade(
        &mut self,
        info: win_ext::ReleaseInfo,
        cx: &mut Context<Self>,
    ) {
        self.settings_modal.update_state = UpdateState::Downloading;
        cx.notify();

        self.settings_modal._update_task = Some(cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::download_and_run_silent_upgrade(&info) })
                .await;

            let _ = this.update(cx, |viewer, cx| {
                viewer.settings_modal.update_state = match res {
                    Ok(()) => UpdateState::Launched,
                    Err(e) => UpdateState::Failed(format!("{}", e)),
                };
                cx.notify();
            });
        }));
    }

    pub fn settings_copy_repo_url(&mut self, cx: &mut Context<Self>) {
        let msg = self.s().settings_copied_url;
        cx.write_to_clipboard(ClipboardItem::new_string(GITHUB_REPO_URL.to_string()));
        self.show_toast(msg, cx);
    }

    fn apply_config(&mut self, cfg: AppConfig, window: &mut Window, cx: &mut Context<Self>) {
        let frameless_changed = self.frameless_mode != cfg.frameless_mode;
        let theme_changed = self.theme_mode != cfg.theme;
        let topmost_changed = self.always_on_top != cfg.always_on_top;
        let hidden_filter_changed = self.ignore_hidden_files != cfg.ignore_hidden_files;

        self.language = cfg.language;
        self.theme_mode = cfg.theme;
        self.show_checkerboard = cfg.show_checkerboard;
        self.show_toolbar = cfg.show_toolbar;
        self.show_gallery = cfg.show_gallery;
        self.show_info = cfg.show_info;
        self.always_on_top = cfg.always_on_top;
        self.frameless_mode = cfg.frameless_mode;
        self.zoom_locked = cfg.zoom_locked;
        self.open_last_file = cfg.open_last_file;
        self.remember_window_size = cfg.remember_window_size;
        self.ignore_hidden_files = cfg.ignore_hidden_files;
        self.slideshow_interval_secs = cfg.slideshow_interval_secs.max(1);
        self.library.sort_by = cfg.sort_by;
        self.library.sort_order = cfg.sort_order;
        self.library.ignore_hidden_files = cfg.ignore_hidden_files;
        self.config = cfg;

        if theme_changed {
            win_ext::set_window_dark_mode(window, self.theme_mode == ThemeMode::Dark);
        }
        if topmost_changed {
            win_ext::set_always_on_top(window, self.always_on_top);
        }
        if frameless_changed {
            if let Some(hwnd) = win_ext::raw_hwnd_from_window(window) {
                win_ext::set_hwnd_frameless(hwnd, self.frameless_mode);
            }
        }
        self.persist_config(Some(window));
        if hidden_filter_changed {
            self.refresh_library_after_filter_change(window, cx);
        }
        cx.notify();
    }

    pub fn settings_backup_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.persist_config(Some(window));
        let cfg = self.config.clone();
        cx.spawn_in(window, async move |this, cx| {
            let dest = cx
                .background_executor()
                .spawn(async move {
                    std::thread::spawn(move || {
                        rfd::FileDialog::new()
                            .set_file_name("simage-config-backup.json")
                            .add_filter("JSON", &["json"])
                            .save_file()
                    })
                    .join()
                    .ok()
                    .flatten()
                })
                .await;
            let Some(path) = dest else {
                return;
            };
            let res = cx
                .background_executor()
                .spawn(async move { cfg.export_to_path(&path) })
                .await;
            let _ = this.update(cx, |viewer, cx| match res {
                Ok(()) => {
                    let msg = viewer.s().toast_config_backup_ok;
                    viewer.show_toast(msg, cx);
                }
                Err(e) => {
                    viewer.show_toast(format!("Backup failed: {}", e), cx);
                }
            });
        })
        .detach();
    }

    pub fn settings_restore_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let src = cx
                .background_executor()
                .spawn(async move {
                    std::thread::spawn(move || {
                        rfd::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .pick_file()
                    })
                    .join()
                    .ok()
                    .flatten()
                })
                .await;
            let Some(path) = src else {
                return;
            };
            let res = cx
                .background_executor()
                .spawn(async move { AppConfig::import_from_path(&path) })
                .await;
            let _ = this.update_in(cx, |viewer, window, cx| match res {
                Ok(cfg) => {
                    viewer.apply_config(cfg, window, cx);
                    let msg = viewer.s().toast_config_restore_ok;
                    viewer.show_toast(msg, cx);
                }
                Err(e) => {
                    viewer.show_toast(format!("Restore failed: {}", e), cx);
                }
            });
        })
        .detach();
    }

    pub fn settings_reset_default_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default_cfg = AppConfig::default();
        self.apply_config(default_cfg, window, cx);
        let msg = self.s().toast_config_reset_ok;
        self.show_toast(msg, cx);
    }

    pub fn request_close_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_unsaved_edits() {
            self.pending_close_confirm = true;
            cx.notify();
            return;
        }
        self.confirm_close_app(window, cx);
    }

    pub fn cancel_close_app(&mut self, cx: &mut Context<Self>) {
        if self.pending_close_confirm {
            self.pending_close_confirm = false;
            cx.notify();
        }
    }

    pub fn confirm_close_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_close_confirm = false;
        self.force_closing = true;
        self.persist_config(Some(window));
        window.remove_window();
        cx.quit();
    }

    // --- Slideshow ---

    fn start_slideshow_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._slideshow_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let interval = this
                    .update(cx, |viewer, _| viewer.slideshow_interval_secs.max(1))
                    .unwrap_or(3);
                cx.background_executor()
                    .timer(Duration::from_secs(interval))
                    .await;
                let keep_going = this
                    .update_in(cx, |viewer, window, cx| {
                        if !viewer.slideshow_active || viewer.library.len() <= 1 {
                            return false;
                        }
                        viewer.next_image(window, cx);
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    pub fn set_slideshow_interval(
        &mut self,
        secs: u64,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.slideshow_interval_secs = secs.max(1);
        self.persist_config(None);
        if self.slideshow_active {
            if let Some(win) = window {
                self.start_slideshow_loop(win, cx);
            }
        }
        cx.notify();
    }

    pub fn toggle_slideshow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.len() <= 1 {
            let msg = self.s().toast_need_two_images;
            self.show_toast(msg, cx);
            return;
        }
        self.slideshow_active = !self.slideshow_active;
        if self.slideshow_active {
            let interval = self.slideshow_interval_secs;
            self.show_toast(format!("{} ({}s)", self.s().slideshow, interval), cx);
            self.start_slideshow_loop(window, cx);
        } else {
            self._slideshow_task = None;
            let msg = self.s().toast_slideshow_stopped;
            self.show_toast(msg, cx);
        }
        cx.notify();
    }

    // --- UI Toggles ---

    pub fn toggle_checkerboard(&mut self, cx: &mut Context<Self>) {
        self.show_checkerboard = !self.show_checkerboard;
        self.persist_config(None);
        cx.notify();
    }

    pub fn toggle_gallery(&mut self, cx: &mut Context<Self>) {
        self.show_gallery = !self.show_gallery;
        if self.show_gallery {
            self.schedule_visible_thumbnails(cx);
        } else {
            self.clear_thumbnails(None, cx);
        }
        self.persist_config(None);
        cx.notify();
    }

    pub fn toggle_info(&mut self, cx: &mut Context<Self>) {
        self.show_info = !self.show_info;
        self.persist_config(None);
        cx.notify();
    }

    pub fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_mode = self.theme_mode.toggle();
        win_ext::set_window_dark_mode(window, self.theme_mode == ThemeMode::Dark);
        self.persist_config(Some(window));
        let label = match self.theme_mode {
            ThemeMode::Dark => self.s().theme_dark,
            ThemeMode::Light => self.s().theme_light,
        };
        self.show_toast(label, cx);
        cx.notify();
    }

    pub fn toggle_language(&mut self, cx: &mut Context<Self>) {
        self.language = self.language.toggle();
        self.persist_config(None);
        let msg = self.s().toast_lang_switched;
        self.show_toast(msg, cx);
        cx.notify();
    }

    // --- Input Handlers ---

    pub fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        let shift = event.keystroke.modifiers.shift;
        let alt = event.keystroke.modifiers.alt;

        // Handle Settings modal Escape / Ctrl+,
        if self.settings_modal.open {
            if key == "escape" || (ctrl && (key == "," || key == "w")) {
                self.close_settings(cx);
            }
            return;
        }

        // Handle inline Rename modal keys first
        if self.rename_open {
            match key {
                "enter" => self.confirm_rename(window, cx),
                "escape" => self.cancel_rename(cx),
                "backspace" => {
                    self.rename_input.pop();
                    cx.notify();
                }
                _ => {
                    if !ctrl && !alt {
                        if let Some(ch) = &event.keystroke.key_char {
                            if !ch.chars().any(|c| c.is_control()) {
                                self.rename_input.push_str(ch);
                                cx.notify();
                            }
                        }
                    }
                }
            }
            return;
        }

        // Handle Print Preview / Batch Export Escape
        if self.print_dialog.open {
            match key {
                "escape" => self.close_print_preview(cx),
                "left" => self.step_print_preview(-1, cx),
                "right" => self.step_print_preview(1, cx),
                _ => {}
            }
            return;
        }
        if self.batch_export_open {
            if key == "escape" && !self.batch_export_running {
                self.toggle_batch_export(cx);
            }
            return;
        }

        // Handle Unsaved Edits Close confirmation modal keys
        if self.pending_close_confirm {
            match key {
                "enter" => self.confirm_close_app(window, cx),
                "escape" => self.cancel_close_app(cx),
                _ => {}
            }
            return;
        }

        // Handle Delete confirmation modal keys first
        if self.pending_delete_confirm {
            match key {
                "enter" => self.confirm_trash_current(window, cx),
                "escape" => self.cancel_trash(cx),
                _ => {}
            }
            return;
        }

        // Handle Save overwrite confirmation modal keys
        if self.pending_save_confirm.is_some() {
            match key {
                "enter" => self.confirm_save_overwrite(window, cx),
                "escape" => self.cancel_save_overwrite(cx),
                _ => {}
            }
            return;
        }

        match (ctrl, shift, alt, key) {
            (true, false, false, ",") => self.open_settings(SettingsTab::General, window, cx),
            (true, false, false, "o") => self.open_file_dialog(window, cx),
            (true, true, false, "o") => self.open_folder_dialog(window, cx),
            (true, false, false, "s") => {
                self.request_save_overwrite(self.crop_mode && self.crop_selection.is_some(), cx)
            }
            (true, true, false, "s") => {
                self.save_as_dialog(self.crop_mode && self.crop_selection.is_some(), window, cx)
            }
            (true, false, false, "p") => self.open_print_preview(cx),
            (false, false, false, "f2") => self.open_rename_dialog(cx),
            (true, true, false, "b") => self.toggle_batch_export(cx),
            (true, true, false, "t") => {
                if cfg!(target_os = "windows") {
                    self.toggle_always_on_top(window, cx);
                }
            }
            (true, true, false, "w") => {
                if cfg!(target_os = "windows") {
                    self.set_current_as_wallpaper(cx);
                }
            }
            (true, false, false, "r") => self.rotate_right(cx),
            (true, false, false, "l") => self.rotate_left(cx),
            (true, false, false, "e") => self.reveal_current(cx),
            (true, false, false, "c") => self.copy_image_to_clipboard(cx),
            (true, true, false, "c") => self.copy_current_path(cx),
            (false, false, true, "enter") => window.toggle_fullscreen(),
            (false, _, false, "right") | (false, _, false, "pagedown") => {
                if !self.crop_mode {
                    self.next_image(window, cx);
                }
            }
            (false, _, false, "space") => {
                if !self.crop_mode {
                    if self.is_current_animated() {
                        self.toggle_animation_playback(cx);
                    } else {
                        self.next_image(window, cx);
                    }
                }
            }
            (false, _, false, "left") | (false, _, false, "backspace") | (false, _, false, "pageup") => {
                if !self.crop_mode {
                    self.prev_image(window, cx);
                }
            }
            (false, _, false, "home") => self.first_image(window, cx),
            (false, _, false, "end") => self.last_image(window, cx),
            (false, _, false, "+")
            | (false, _, false, "=")
            | (true, _, false, "+")
            | (true, _, false, "=") => {
                self.zoom_by(1.25, cx);
            }
            (false, _, false, "-") | (true, _, false, "-") => {
                self.zoom_by(0.8, cx);
            }
            (false, _, false, "0") | (false, _, false, "f") | (true, _, false, "0") => {
                self.set_fit_to_window(cx);
            }
            (false, _, false, "1") | (true, _, false, "1") => {
                self.set_actual_size(cx);
            }
            (false, _, false, "l") => self.toggle_zoom_lock(cx),
            (false, _, false, ".") | (false, _, false, "r") => self.rotate_right(cx),
            (false, _, false, ",") => self.rotate_left(cx),
            (false, _, false, "h") => self.flip_horizontal(cx),
            (false, _, false, "v") => self.flip_vertical(cx),
            (false, _, false, "c") => self.toggle_crop_mode(cx),
            (false, _, false, "k") => self.toggle_color_picker(cx),
            (false, _, false, "e") => self.toggle_color_adjust_mode(cx),
            (false, _, false, "b") => self.toggle_checkerboard(cx),
            (false, _, false, "g") => self.toggle_gallery(cx),
            (false, _, false, "i") => self.toggle_info(cx),
            (false, _, false, "t") => self.toggle_theme(window, cx),
            (false, _, false, "s") | (false, _, false, "f12") => self.toggle_slideshow(window, cx),
            (false, _, false, "f5") => self.reload_current(window, cx),
            (false, _, false, "f9") => {
                if cfg!(target_os = "windows") {
                    self.fit_window_to_image(window, cx);
                }
            }
            (false, _, false, "f10") => {
                if cfg!(target_os = "windows") {
                    self.toggle_frameless_fit(window, cx);
                }
            }
            (false, _, false, "f11") => {
                if cfg!(target_os = "windows") {
                    self.toggle_frameless(window, cx);
                } else {
                    window.toggle_fullscreen();
                }
            }
            (false, _, false, "delete") => self.request_trash_current(cx),
            (false, _, false, "f1") | (false, _, false, "?") => {
                self.open_settings(SettingsTab::Shortcuts, window, cx)
            }
            (false, _, false, "escape") => {
                if self.context_menu_pos.is_some() {
                    self.context_menu_pos = None;
                    cx.notify();
                } else if self.crop_mode {
                    self.crop_mode = false;
                    self.reset_crop_selection();
                    cx.notify();
                } else if self.color_picker_mode {
                    self.color_picker_mode = false;
                    self.picked_color = None;
                    cx.notify();
                } else if self.slideshow_active {
                    self.toggle_slideshow(window, cx);
                } else if window.is_fullscreen() {
                    window.toggle_fullscreen();
                } else {
                    self.request_close_app(window, cx);
                }
            }
            _ => {}
        }
    }

    pub fn has_active_modal(&self) -> bool {
        self.settings_modal.open
            || self.print_dialog.open
            || self.batch_export_open
            || self.rename_open
            || self.pending_save_confirm.is_some()
            || self.pending_delete_confirm
            || self.pending_close_confirm
    }

    pub fn handle_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.current.is_none() || self.has_active_modal() {
            return;
        }
        let delta_y = f32::from(event.delta.pixel_delta(px(28.0)).y);
        if delta_y.abs() < 0.01 {
            return;
        }
        let factor = if delta_y > 0.0 { 1.15 } else { 1.0 / 1.15 };
        self.context_menu_pos = None;
        self.zoom_at(factor, event.position, cx);
    }

    pub fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        if self.context_menu_pos.is_some() {
            self.context_menu_pos = None;
            cx.notify();
        }
        if event.button != MouseButton::Left {
            return;
        }
        if self.current.is_none() {
            if self.frameless_mode {
                win_ext::start_window_drag(window);
            }
            return;
        }

        // Color picker mode: click copies HEX to clipboard
        if self.color_picker_mode {
            if let Some(picked) = self.sample_color_at_window_pos(event.position) {
                self.picked_color = Some(picked);
                self.copy_color_text(picked.hex(), cx);
            }
            return;
        }

        // Crop mode: drag inside an existing selection to move it, or drag outside to create a new one
        if self.crop_mode {
            if let (Some(rect), Some((ix, iy))) = (
                self.crop_selection,
                self.window_pos_to_image_pixel(event.position, false),
            ) {
                let x0 = rect.x as f32;
                let y0 = rect.y as f32;
                let x1 = (rect.x + rect.width) as f32;
                let y1 = (rect.y + rect.height) as f32;
                if ix >= x0 && ix <= x1 && iy >= y0 && iy <= y1 {
                    self.crop_drag_mode = Some(CropDragMode::Move);
                    self.crop_anchor_px = Some((ix, iy));
                    self.crop_move_origin = Some(rect);
                    cx.notify();
                    return;
                }
            }
            if let Some((ix, iy)) = self.window_pos_to_image_pixel(event.position, true) {
                self.crop_drag_mode = Some(CropDragMode::Create);
                self.crop_anchor_px = Some((ix, iy));
                self.crop_move_origin = None;
                self.crop_selection = None;
                cx.notify();
            }
            return;
        }

        if event.click_count >= 2 {
            match self.zoom_mode {
                ZoomMode::FitToWindow => self.set_actual_size(cx),
                _ => self.set_fit_to_window(cx),
            }
            return;
        }

        // In frameless mode at Fit zoom, dragging moves the borderless window smoothly on the desktop
        if self.frameless_mode && self.zoom_mode == ZoomMode::FitToWindow {
            win_ext::start_window_drag(window);
            return;
        }

        self.is_dragging = true;
        self.drag_origin = event.position;
        self.drag_pan_start = self.pan_offset;
        cx.notify();
    }

    pub fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.color_picker_mode {
            let new_color = self.sample_color_at_window_pos(event.position);
            if new_color != self.picked_color {
                self.picked_color = new_color;
                cx.notify();
            }
            return;
        }

        if self.crop_mode {
            match self.crop_drag_mode {
                Some(CropDragMode::Move) => {
                    if let (Some((ax, ay)), Some(origin), Some((bx, by)), Some(current)) = (
                        self.crop_anchor_px,
                        self.crop_move_origin,
                        self.window_pos_to_image_pixel_unclamped(event.position),
                        self.current.as_ref(),
                    ) {
                        let moved = move_crop_rect(
                            origin,
                            bx - ax,
                            by - ay,
                            current.display_width,
                            current.display_height,
                        );
                        if self.crop_selection != Some(moved) {
                            self.crop_selection = Some(moved);
                            cx.notify();
                        }
                    }
                    return;
                }
                Some(CropDragMode::Create) => {
                    if let (Some((ax, ay)), Some((bx, by)), Some(current)) = (
                        self.crop_anchor_px,
                        self.window_pos_to_image_pixel(event.position, true),
                        self.current.as_ref(),
                    ) {
                        let img_w = current.display_width as f32;
                        let img_h = current.display_height as f32;
                        let mut dx = bx - ax;
                        let mut dy = by - ay;
                        if let Some(aspect) = self.crop_aspect.ratio() {
                            let sign_x = if dx < 0.0 { -1.0 } else { 1.0 };
                            let sign_y = if dy < 0.0 { -1.0 } else { 1.0 };
                            let mut abs_w = dx.abs();
                            let mut abs_h = dy.abs();
                            if abs_w / aspect > abs_h {
                                abs_h = abs_w / aspect;
                            } else {
                                abs_w = abs_h * aspect;
                            }
                            let max_w = if sign_x > 0.0 { img_w - ax } else { ax }.max(0.0);
                            let max_h = if sign_y > 0.0 { img_h - ay } else { ay }.max(0.0);
                            if abs_w > max_w {
                                abs_w = max_w;
                                abs_h = abs_w / aspect;
                            }
                            if abs_h > max_h {
                                abs_h = max_h;
                                abs_w = abs_h * aspect;
                            }
                            dx = abs_w * sign_x;
                            dy = abs_h * sign_y;
                        }
                        let x0 = ax.min(ax + dx).clamp(0.0, img_w);
                        let y0 = ay.min(ay + dy).clamp(0.0, img_h);
                        let x1 = ax.max(ax + dx).clamp(0.0, img_w);
                        let y1 = ay.max(ay + dy).clamp(0.0, img_h);
                        let w = (x1 - x0).round() as u32;
                        let h = (y1 - y0).round() as u32;
                        if w >= 2 && h >= 2 {
                            self.crop_selection = Some(CropRect {
                                x: x0.round() as u32,
                                y: y0.round() as u32,
                                width: w,
                                height: h,
                            });
                        }
                        cx.notify();
                    }
                    return;
                }
                None => {}
            }
        }

        if !self.is_dragging {
            return;
        }
        let dx = event.position.x - self.drag_origin.x;
        let dy = event.position.y - self.drag_origin.y;
        self.pan_offset = Point::new(self.drag_pan_start.x + dx, self.drag_pan_start.y + dy);
        cx.notify();
    }

    pub fn handle_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.crop_drag_mode.is_some() {
            self.crop_drag_mode = None;
            self.crop_move_origin = None;
            cx.notify();
        }
        if self.is_dragging {
            self.is_dragging = false;
            cx.notify();
        }
    }
}

impl Render for ImageViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        crate::ui::render_viewer(self, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{PickedColor, move_crop_rect};
    use crate::image_loader::CropRect;

    #[test]
    fn test_move_crop_rect_clamps_to_image_bounds() {
        let origin = CropRect {
            x: 100,
            y: 80,
            width: 200,
            height: 150,
        };
        // Normal interior move
        assert_eq!(
            move_crop_rect(origin, 25.4, -30.2, 800, 600),
            CropRect {
                x: 125,
                y: 50,
                width: 200,
                height: 150,
            }
        );
        // Clamp to top-left
        assert_eq!(
            move_crop_rect(origin, -500.0, -500.0, 800, 600),
            CropRect {
                x: 0,
                y: 0,
                width: 200,
                height: 150,
            }
        );
        // Clamp to bottom-right while preserving exact dimensions
        assert_eq!(
            move_crop_rect(origin, 999.0, 999.0, 800, 600),
            CropRect {
                x: 600,
                y: 450,
                width: 200,
                height: 150,
            }
        );
    }

    #[test]
    fn test_picked_color_formats() {
        let red = PickedColor {
            x: 1,
            y: 2,
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        assert_eq!(red.hex(), "#FF0000");
        assert_eq!(red.rgb_str(), "rgb(255, 0, 0)");
        assert_eq!(red.hsl_str(), "hsl(0, 100%, 50%)");

        let semi = PickedColor {
            x: 0,
            y: 0,
            r: 0,
            g: 128,
            b: 255,
            a: 128,
        };
        assert_eq!(semi.hex(), "#0080FF80");
        assert!(semi.rgb_str().starts_with("rgba(0, 128, 255,"));
    }

    #[test]
    fn test_fit_crop_rect_to_aspect() {
        let rect = CropRect {
            x: 100,
            y: 100,
            width: 400,
            height: 200,
        };
        let square =
            super::fit_crop_rect_to_aspect(rect, super::CropAspect::Square1x1, 1000, 1000);
        assert_eq!(square.width, 200);
        assert_eq!(square.height, 200);
        assert_eq!(square.x, 200);
        assert_eq!(square.y, 100);
    }
}
