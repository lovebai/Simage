use crate::image_loader::{
    DecodedImage, ImageLruCache, ImageTransform, decode_image_file, decode_thumbnail,
};
use crate::library::{FileMetadataInfo, ImageLibrary, reveal_in_file_manager};
use crate::theme::{Theme, ThemeMode};
use gpui::{
    ClipboardItem, Context, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, RenderImage, ScrollEvent, Size, Task, Window, px,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomMode {
    /// Fit image inside available canvas (never upscaling small images unless zoomed manually, or fit cleanly)
    FitToWindow,
    /// 1:1 original pixel size (100%)
    ActualSize,
    /// User-defined zoom scale
    Custom,
}

#[derive(Debug, Clone)]
pub struct LoadedDisplay {
    #[allow(dead_code)]
    pub path: PathBuf,
    pub decoded: DecodedImage,
    pub render_image: Arc<RenderImage>,
    pub display_width: u32,
    pub display_height: u32,
    pub file_meta: FileMetadataInfo,
}

pub struct ImageViewer {
    pub focus_handle: FocusHandle,
    pub library: ImageLibrary,
    pub cache: ImageLruCache,
    pub thumbnails: HashMap<PathBuf, Arc<RenderImage>>,
    pub pending_thumbs: HashSet<PathBuf>,

    pub current: Option<LoadedDisplay>,
    pub loading_path: Option<PathBuf>,
    pub error_message: Option<String>,
    pub load_generation: u64,

    // Transform & Viewport
    pub transform: ImageTransform,
    pub zoom_mode: ZoomMode,
    pub zoom_scale: f32,
    pub zoom_locked: bool,
    pub pan_offset: Point<Pixels>,
    pub is_dragging: bool,
    pub drag_origin: Point<Pixels>,
    pub drag_pan_start: Point<Pixels>,
    pub last_canvas_size: Size<Pixels>,

    // UI Chrome State (ImageGlass-style)
    pub theme_mode: ThemeMode,
    pub show_checkerboard: bool,
    pub show_toolbar: bool,
    pub show_gallery: bool,
    pub show_info: bool,
    pub show_help: bool,
    pub frameless_mode: bool,

    // Slideshow
    pub slideshow_active: bool,
    pub slideshow_interval_secs: u64,
    pub _slideshow_task: Option<Task<()>>,

    // Transient status toast
    pub toast_message: Option<String>,
    pub toast_generation: u64,

    // Active background load task
    pub _load_task: Option<Task<()>>,
    pub _prefetch_task: Option<Task<()>>,
}

impl ImageViewer {
    pub fn new(initial_path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let mut viewer = Self {
            focus_handle,
            library: ImageLibrary::new(),
            cache: ImageLruCache::new(10),
            thumbnails: HashMap::new(),
            pending_thumbs: HashSet::new(),
            current: None,
            loading_path: None,
            error_message: None,
            load_generation: 0,
            transform: ImageTransform::default(),
            zoom_mode: ZoomMode::FitToWindow,
            zoom_scale: 1.0,
            zoom_locked: false,
            pan_offset: Point::default(),
            is_dragging: false,
            drag_origin: Point::default(),
            drag_pan_start: Point::default(),
            last_canvas_size: gpui::size(px(1024.0), px(700.0)),
            theme_mode: ThemeMode::Dark,
            show_checkerboard: true,
            show_toolbar: true,
            show_gallery: true,
            show_info: false,
            show_help: false,
            frameless_mode: false,
            slideshow_active: false,
            slideshow_interval_secs: 3,
            _slideshow_task: None,
            toast_message: None,
            toast_generation: 0,
            _load_task: None,
            _prefetch_task: None,
        };

        if let Some(path) = initial_path {
            viewer.open_path(&path, Some(window), cx);
        }

        viewer
    }

    pub fn theme(&self) -> Theme {
        Theme::from_mode(self.theme_mode)
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_generation = self.toast_generation.wrapping_add(1);
        let toast_gen = self.toast_generation;
        self.toast_message = Some(msg.into());
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2200))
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
        let start_dir = self.library.current_dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let mut dialog = rfd::FileDialog::new().add_filter(
                        "Images",
                        crate::library::SUPPORTED_EXTENSIONS,
                    );
                    if let Some(dir) = start_dir {
                        dialog = dialog.set_directory(dir);
                    }
                    dialog.pick_file()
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
        let start_dir = self.library.current_dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let mut dialog = rfd::FileDialog::new();
                    if let Some(dir) = start_dir {
                        dialog = dialog.set_directory(dir);
                    }
                    dialog.pick_folder()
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

    pub fn open_path(
        &mut self,
        path: &Path,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let prev_dir = self.library.current_dir.clone();
        if let Some(target) = self.library.open_path(path) {
            if prev_dir != self.library.current_dir {
                self.thumbnails.clear();
                self.pending_thumbs.clear();
            }
            self.load_image(target, window, cx);
        } else {
            self.show_toast("Unsupported file or empty folder", cx);
        }
    }

    pub fn load_image(
        &mut self,
        path: PathBuf,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        self.error_message = None;
        self.transform.reset();
        self.pan_offset = Point::default();
        if !self.zoom_locked {
            self.zoom_mode = ZoomMode::FitToWindow;
        }

        if let Some(window) = window {
            let title = path
                .file_name()
                .and_then(|s| s.to_str())
                .map(|n| format!("{} — Simage", n))
                .unwrap_or_else(|| "Simage".to_string());
            window.set_window_title(&title);
        }

        // Fast path: LRU cache hit
        if let Some(decoded) = self.cache.get(&path) {
            let (render_image, w, h) = decoded.with_transform(self.transform);
            let file_meta = FileMetadataInfo::from_path(&path);
            self.current = Some(LoadedDisplay {
                path: path.clone(),
                decoded,
                render_image,
                display_width: w,
                display_height: h,
                file_meta,
            });
            self.loading_path = None;
            self.recompute_fit_zoom();
            self.schedule_prefetch(cx);
            self.schedule_visible_thumbnails(cx);
            cx.notify();
            return;
        }

        // Async background decode
        self.loading_path = Some(path.clone());
        let load_path = path.clone();
        cx.notify();

        self._load_task = Some(cx.spawn(async move |this, cx| {
            let decode_path = load_path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let decoded = decode_image_file(&decode_path)?;
                    let meta = FileMetadataInfo::from_path(&decode_path);
                    Ok::<_, anyhow::Error>((decoded, meta))
                })
                .await;

            let _ = this.update(cx, |viewer, cx| {
                if viewer.load_generation != generation {
                    return;
                }
                viewer.loading_path = None;
                match result {
                    Ok((decoded, file_meta)) => {
                        let (render_image, w, h) = decoded.with_transform(viewer.transform);
                        viewer.cache.insert(load_path.clone(), decoded.clone());
                        viewer.current = Some(LoadedDisplay {
                            path: load_path,
                            decoded,
                            render_image,
                            display_width: w,
                            display_height: h,
                            file_meta,
                        });
                        viewer.error_message = None;
                        viewer.recompute_fit_zoom();
                        viewer.schedule_prefetch(cx);
                        viewer.schedule_visible_thumbnails(cx);
                    }
                    Err(err) => {
                        viewer.error_message = Some(format!("Failed to load image: {}", err));
                    }
                }
                cx.notify();
            });
        }));
    }

    fn schedule_prefetch(&mut self, cx: &mut Context<Self>) {
        let targets: Vec<PathBuf> = self
            .library
            .adjacent_paths()
            .into_iter()
            .filter(|p| self.cache.get(p).is_none())
            .collect();

        if targets.is_empty() {
            return;
        }

        self._prefetch_task = Some(cx.spawn(async move |this, cx| {
            for path in targets {
                let p_clone = path.clone();
                let decoded = cx
                    .background_executor()
                    .spawn(async move { decode_image_file(&p_clone).ok() })
                    .await;
                if let Some(decoded) = decoded {
                    let _ = this.update(cx, |viewer, _| {
                        viewer.cache.insert(path, decoded);
                    });
                }
            }
        }));
    }

    pub fn schedule_visible_thumbnails(&mut self, cx: &mut Context<Self>) {
        if !self.show_gallery || self.frameless_mode || self.library.is_empty() {
            return;
        }
        let current_idx = self.library.current_index.unwrap_or(0);
        let total = self.library.len();
        let window_radius = 15usize;
        let start = current_idx.saturating_sub(window_radius);
        let end = (current_idx + window_radius + 1).min(total);

        let mut to_load = Vec::new();
        for idx in start..end {
            let path = &self.library.files[idx];
            if !self.thumbnails.contains_key(path) && !self.pending_thumbs.contains(path) {
                self.pending_thumbs.insert(path.clone());
                to_load.push(path.clone());
            }
        }

        if to_load.is_empty() {
            return;
        }

        cx.spawn(async move |this, cx| {
            for path in to_load {
                let p_clone = path.clone();
                let thumb = cx
                    .background_executor()
                    .spawn(async move { decode_thumbnail(&p_clone, 144, 96).ok() })
                    .await;

                let _ = this.update(cx, |viewer, cx| {
                    viewer.pending_thumbs.remove(&path);
                    if let Some(img) = thumb {
                        viewer.thumbnails.insert(path, img);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    // --- Navigation ---

    pub fn next_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.next() {
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn prev_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.prev() {
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn first_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.first() {
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn last_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.last() {
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn select_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.select(index) {
            self.load_image(path, Some(window), cx);
        }
    }

    pub fn reload_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.library.current_path().cloned() {
            self.cache.remove(&path);
            self.thumbnails.remove(&path);
            self.load_image(path, Some(window), cx);
            self.show_toast("Reloaded image", cx);
        }
    }

    // --- Transforms ---

    fn apply_current_transform(&mut self, cx: &mut Context<Self>) {
        if let Some(current) = &mut self.current {
            let (render_image, w, h) = current.decoded.with_transform(self.transform);
            current.render_image = render_image;
            current.display_width = w;
            current.display_height = h;
        }
        self.pan_offset = Point::default();
        self.recompute_fit_zoom();
        cx.notify();
    }

    pub fn rotate_right(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.transform.rotate_right();
        self.apply_current_transform(cx);
        self.show_toast(format!("Rotated {}°", self.transform.rotation), cx);
    }

    pub fn rotate_left(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.transform.rotate_left();
        self.apply_current_transform(cx);
        self.show_toast(format!("Rotated {}°", self.transform.rotation), cx);
    }

    pub fn flip_horizontal(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.transform.toggle_flip_h();
        self.apply_current_transform(cx);
        self.show_toast("Flipped horizontally", cx);
    }

    pub fn flip_vertical(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        self.transform.toggle_flip_v();
        self.apply_current_transform(cx);
        self.show_toast("Flipped vertically", cx);
    }

    // --- Zoom & Pan ---

    pub fn compute_fit_scale(&self, canvas_size: Size<Pixels>) -> f32 {
        let Some(current) = &self.current else {
            return 1.0;
        };
        let img_w = current.display_width.max(1) as f32;
        let img_h = current.display_height.max(1) as f32;
        let pad = 28.0;
        let avail_w = (f32::from(canvas_size.width) - pad).max(64.0);
        let avail_h = (f32::from(canvas_size.height) - pad).max(64.0);
        let scale = (avail_w / img_w).min(avail_h / img_h);
        // Fit down large images, keep small images at 100% by default (classic ImageGlass Auto Zoom)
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
        cx.notify();
    }

    pub fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        let current_scale = self.effective_zoom(self.last_canvas_size);
        let new_scale = (current_scale * factor).clamp(0.05, 16.0);
        self.zoom_mode = ZoomMode::Custom;
        self.zoom_scale = new_scale;
        cx.notify();
    }

    pub fn toggle_zoom_lock(&mut self, cx: &mut Context<Self>) {
        self.zoom_locked = !self.zoom_locked;
        if self.zoom_locked {
            self.zoom_scale = self.effective_zoom(self.last_canvas_size);
            self.zoom_mode = ZoomMode::Custom;
            self.show_toast(
                format!("Zoom locked at {:.0}%", self.zoom_scale * 100.0),
                cx,
            );
        } else {
            self.show_toast("Zoom unlocked", cx);
        }
        cx.notify();
    }

    // --- File Actions ---

    pub fn trash_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old_path) = self.library.current_path().cloned() else {
            return;
        };
        match self.library.trash_current() {
            Ok(next_opt) => {
                self.cache.remove(&old_path);
                self.thumbnails.remove(&old_path);
                if let Some(next_path) = next_opt {
                    self.load_image(next_path, Some(window), cx);
                } else {
                    self.current = None;
                    window.set_window_title("Simage");
                }
                self.show_toast("Moved to Recycle Bin", cx);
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

    pub fn copy_current_path(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.library.current_path() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                path.to_string_lossy().to_string(),
            ));
            self.show_toast("Copied file path to clipboard", cx);
        }
    }

    // --- Slideshow ---

    pub fn toggle_slideshow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.len() <= 1 {
            self.show_toast("Need at least 2 images for slideshow", cx);
            return;
        }
        self.slideshow_active = !self.slideshow_active;
        if self.slideshow_active {
            let interval = self.slideshow_interval_secs;
            self.show_toast(format!("Slideshow started ({}s)", interval), cx);
            self._slideshow_task = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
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
        } else {
            self._slideshow_task = None;
            self.show_toast("Slideshow stopped", cx);
        }
        cx.notify();
    }

    // --- UI Toggles ---

    pub fn toggle_checkerboard(&mut self, cx: &mut Context<Self>) {
        self.show_checkerboard = !self.show_checkerboard;
        cx.notify();
    }

    pub fn toggle_gallery(&mut self, cx: &mut Context<Self>) {
        self.show_gallery = !self.show_gallery;
        if self.show_gallery {
            self.schedule_visible_thumbnails(cx);
        }
        cx.notify();
    }

    pub fn toggle_info(&mut self, cx: &mut Context<Self>) {
        self.show_info = !self.show_info;
        cx.notify();
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme_mode = self.theme_mode.toggle();
        let label = match self.theme_mode {
            ThemeMode::Dark => "Dark theme",
            ThemeMode::Light => "Light theme",
        };
        self.show_toast(label, cx);
        cx.notify();
    }

    pub fn toggle_frameless(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.frameless_mode = !self.frameless_mode;
        window.toggle_fullscreen();
        cx.notify();
    }

    pub fn toggle_help(&mut self, cx: &mut Context<Self>) {
        self.show_help = !self.show_help;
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

        match (ctrl, shift, key) {
            (true, false, "o") => self.open_file_dialog(window, cx),
            (true, true, "o") => self.open_folder_dialog(window, cx),
            (true, false, "r") => self.rotate_right(cx),
            (true, false, "l") => self.rotate_left(cx),
            (true, false, "e") => self.reveal_current(cx),
            (true, true, "c") => self.copy_current_path(cx),
            (false, _, "right") | (false, _, "space") | (false, _, "pagedown") => {
                self.next_image(window, cx);
            }
            (false, _, "left") | (false, _, "backspace") | (false, _, "pageup") => {
                self.prev_image(window, cx);
            }
            (false, _, "home") => self.first_image(window, cx),
            (false, _, "end") => self.last_image(window, cx),
            (false, _, "+") | (false, _, "=") | (true, _, "+") | (true, _, "=") => {
                self.zoom_by(1.25, cx);
            }
            (false, _, "-") | (true, _, "-") => {
                self.zoom_by(0.8, cx);
            }
            (false, _, "0") | (false, _, "f") | (true, _, "0") => {
                self.set_fit_to_window(cx);
            }
            (false, _, "1") | (true, _, "1") => {
                self.set_actual_size(cx);
            }
            (false, _, "l") => self.toggle_zoom_lock(cx),
            (false, _, ".") | (false, _, "r") => self.rotate_right(cx),
            (false, _, ",") => self.rotate_left(cx),
            (false, _, "h") => self.flip_horizontal(cx),
            (false, _, "v") => self.flip_vertical(cx),
            (false, _, "b") => self.toggle_checkerboard(cx),
            (false, _, "g") => self.toggle_gallery(cx),
            (false, _, "i") => self.toggle_info(cx),
            (false, _, "t") => self.toggle_theme(cx),
            (false, _, "s") | (false, _, "f12") => self.toggle_slideshow(window, cx),
            (false, _, "f5") => self.reload_current(window, cx),
            (false, _, "f11") => self.toggle_frameless(window, cx),
            (false, _, "delete") => self.trash_current(window, cx),
            (false, _, "f1") | (false, _, "?") => self.toggle_help(cx),
            (false, _, "escape") => {
                if self.show_help {
                    self.show_help = false;
                    cx.notify();
                } else if self.slideshow_active {
                    self.toggle_slideshow(window, cx);
                } else if self.frameless_mode {
                    self.toggle_frameless(window, cx);
                }
            }
            _ => {}
        }
    }

    pub fn handle_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.current.is_none() {
            return;
        }
        let delta_y = f32::from(event.delta.pixel_delta(px(28.0)).y);
        if delta_y.abs() < 0.01 {
            return;
        }
        let factor = if delta_y > 0.0 { 1.15 } else { 1.0 / 1.15 };
        self.zoom_by(factor, cx);
    }

    pub fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        if event.button != MouseButton::Left || self.current.is_none() {
            return;
        }
        if event.click_count >= 2 {
            // Double-click toggles Fit <-> 100% (ImageGlass convention)
            match self.zoom_mode {
                ZoomMode::FitToWindow => self.set_actual_size(cx),
                _ => self.set_fit_to_window(cx),
            }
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
