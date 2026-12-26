use anyhow::{Context as _, Result, anyhow};
use fast_image_resize::images::{Image as FirImage, ImageRef as FirImageRef};
use fast_image_resize::{FilterType as FirFilter, PixelType, ResizeAlg, ResizeOptions, Resizer};
use gpui::RenderImage;
use image::{
    AnimationDecoder, Delay, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader, RgbImage,
    RgbaImage, codecs::gif::GifDecoder, codecs::webp::WebPDecoder, imageops::FilterType,
};
use smallvec::SmallVec;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImageTransform {
    /// Clockwise rotation in degrees: 0, 90, 180, 270
    pub rotation: u16,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl ImageTransform {
    pub fn is_identity(&self) -> bool {
        self.rotation == 0 && !self.flip_h && !self.flip_v
    }

    pub fn rotate_right(&mut self) {
        self.rotation = (self.rotation + 90) % 360;
    }

    pub fn rotate_left(&mut self) {
        self.rotation = (self.rotation + 270) % 360;
    }

    pub fn toggle_flip_h(&mut self) {
        self.flip_h = !self.flip_h;
    }

    pub fn toggle_flip_v(&mut self) {
        self.flip_v = !self.flip_v;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ColorAdjustments {
    /// Brightness delta in `-100..=100` (0 = unchanged)
    pub brightness: i16,
    /// Contrast delta in `-100..=100` (0 = unchanged)
    pub contrast: i16,
    /// Saturation delta in `-100..=100` (0 = unchanged)
    pub saturation: i16,
    pub grayscale: bool,
    pub invert: bool,
}

impl ColorAdjustments {
    pub fn is_identity(&self) -> bool {
        self.brightness == 0
            && self.contrast == 0
            && self.saturation == 0
            && !self.grayscale
            && !self.invert
    }

    pub fn apply_to_bgra_in_place(&self, img: &mut RgbaImage) {
        self.apply_channels_in_place(img, true);
    }

    pub fn apply_to_rgba_in_place(&self, img: &mut RgbaImage) {
        self.apply_channels_in_place(img, false);
    }

    fn apply_channels_in_place(&self, img: &mut RgbaImage, is_bgra: bool) {
        if self.is_identity() {
            return;
        }
        let b_delta = self.brightness.clamp(-100, 100) as f32 * 2.55;
        let c_norm = (100.0 + self.contrast.clamp(-100, 100) as f32) / 100.0;
        let c_factor = c_norm * c_norm;
        let s_factor = (100.0 + self.saturation.clamp(-100, 100) as f32) / 100.0;
        let do_b = self.brightness != 0;
        let do_c = self.contrast != 0;
        let do_s = self.saturation != 0 && !self.grayscale;

        let (ri, gi, bi) = if is_bgra { (2, 1, 0) } else { (0, 1, 2) };
        for px in img.as_mut().chunks_exact_mut(4) {
            let mut r = px[ri] as f32;
            let mut g = px[gi] as f32;
            let mut b = px[bi] as f32;

            if do_b {
                r += b_delta;
                g += b_delta;
                b += b_delta;
            }
            if do_c {
                r = (r - 128.0) * c_factor + 128.0;
                g = (g - 128.0) * c_factor + 128.0;
                b = (b - 128.0) * c_factor + 128.0;
            }
            if self.grayscale {
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                r = luma;
                g = luma;
                b = luma;
            } else if do_s {
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                r = luma + (r - luma) * s_factor;
                g = luma + (g - luma) * s_factor;
                b = luma + (b - luma) * s_factor;
            }
            if self.invert {
                r = 255.0 - r.clamp(0.0, 255.0);
                g = 255.0 - g.clamp(0.0, 255.0);
                b = 255.0 - b.clamp(0.0, 255.0);
            }

            px[ri] = r.clamp(0.0, 255.0).round() as u8;
            px[gi] = g.clamp(0.0, 255.0).round() as u8;
            px[bi] = b.clamp(0.0, 255.0).round() as u8;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BackdropHint {
    #[default]
    Auto,
    /// Transparent SVG with dark foreground (e.g. black icons/diagrams) — needs light backdrop.
    Light,
    /// Transparent SVG with bright foreground (e.g. white icons) — needs dark backdrop.
    Dark,
}

#[derive(Debug, Clone)]
pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub format_name: String,
    pub color_type: String,
    pub frame_count: usize,
    pub backdrop_hint: BackdropHint,
}

impl ImageInfo {
    pub fn megapixels(&self) -> f64 {
        (self.width as f64 * self.height as f64) / 1_000_000.0
    }
}

pub fn format_aspect_ratio(width: u32, height: u32) -> String {
    if width == 0 || height == 0 {
        return "-".to_string();
    }
    let g = gcd(width, height);
    let rw = width / g;
    let rh = height / g;
    if rw <= 32 && rh <= 32 {
        format!("{}:{} ({:.2})", rw, rh, width as f64 / height as f64)
    } else {
        format!("{:.2}:1", width as f64 / height as f64)
    }
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a.max(1)
}

/// Maximum long-edge dimension for the viewport display proxy image.
/// Images larger than this are downscaled for low-RAM initial viewing and lazily
/// upgraded to full resolution on deep zoom, crop, color-pick, or export.
pub const DISPLAY_PROXY_MAX_DIM: u32 = 2560;

#[derive(Debug, Clone)]
pub struct DecodedImage {
    /// Original logical image dimensions & metadata (always reflects full-resolution source).
    pub info: ImageInfo,
    /// Actual backing pixel dimensions stored in `render_image`.
    pub render_width: u32,
    pub render_height: u32,
    /// True when `render_image` is a downscaled viewport display proxy.
    pub is_proxy: bool,
    /// Single-copy BGRA GPU-ready image (no duplicate CPU RGBA buffer kept in RAM).
    pub render_image: Arc<RenderImage>,
}

/// Extract a raw BGRA8 copy of frame `frame_index` from a `RenderImage` (no channel swap).
fn render_image_frame_to_bgra(render_image: &RenderImage, frame_index: usize) -> Option<RgbaImage> {
    let bytes = render_image.as_bytes(frame_index)?;
    let sz = render_image.size(frame_index);
    let w = sz.width.0.max(0) as u32;
    let h = sz.height.0.max(0) as u32;
    let needed = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if w == 0 || h == 0 || bytes.len() < needed {
        return None;
    }
    RgbaImage::from_raw(w, h, bytes[..needed].to_vec())
}

/// Extract a single frame from a multi-frame `RenderImage` as a standalone 1-frame `RenderImage`
/// (used when pausing or stepping through animated GIF / WebP frames).
pub fn extract_single_frame_render_image(
    render_image: &RenderImage,
    frame_index: usize,
) -> Option<Arc<RenderImage>> {
    let count = render_image.frame_count();
    if count == 0 {
        return None;
    }
    let idx = frame_index % count;
    let bgra = render_image_frame_to_bgra(render_image, idx)?;
    let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
    frames.push(Frame::from_parts(
        bgra,
        0,
        0,
        Delay::from_numer_denom_ms(100, 1),
    ));
    Some(Arc::new(RenderImage::new(frames)))
}

/// Extract an RGBA8 copy of frame `frame_index` from a BGRA `RenderImage` on demand.
fn render_image_frame_to_rgba(render_image: &RenderImage, frame_index: usize) -> Option<RgbaImage> {
    let mut img = render_image_frame_to_bgra(render_image, frame_index)?;
    rgba_to_bgra_in_place(&mut img);
    Some(img)
}

/// Sample a single pixel `(x, y)` directly from a BGRA `RenderImage` in O(1) with zero allocation.
pub fn sample_bgra_pixel(render_image: &RenderImage, x: u32, y: u32) -> Option<[u8; 4]> {
    let bytes = render_image.as_bytes(0)?;
    let sz = render_image.size(0);
    let w = sz.width.0.max(0) as u32;
    let h = sz.height.0.max(0) as u32;
    if w == 0 || h == 0 || x >= w || y >= h {
        return None;
    }
    let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
    if off + 4 > bytes.len() {
        return None;
    }
    // RenderImage stores BGRA -> return [R, G, B, A]
    Some([bytes[off + 2], bytes[off + 1], bytes[off], bytes[off + 3]])
}

impl DecodedImage {
    pub fn estimated_bytes(&self) -> usize {
        (self.render_width as usize)
            .saturating_mul(self.render_height as usize)
            .saturating_mul(4)
            .saturating_mul(self.info.frame_count.max(1))
    }

    /// Downscale oversized single-frame images to a viewport-sized display proxy while preserving
    /// original logical dimensions in `self.info`.
    pub fn downscale_for_display(self, max_dim: u32) -> Self {
        if self.info.frame_count > 1
            || (self.render_width <= max_dim && self.render_height <= max_dim)
        {
            return self;
        }
        let Some(bytes) = self.render_image.as_bytes(0) else {
            return self;
        };
        let (new_w, new_h) = fit_dimensions_box(self.render_width, self.render_height, max_dim, max_dim);
        let Some(proxy_bgra) =
            simd_resize_u8x4_slice(self.render_width, self.render_height, bytes, new_w, new_h)
        else {
            return self;
        };
        let rw = proxy_bgra.width();
        let rh = proxy_bgra.height();
        let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
        frames.push(Frame::from_parts(
            proxy_bgra,
            0,
            0,
            Delay::from_numer_denom_ms(100, 1),
        ));
        Self {
            info: self.info,
            render_width: rw,
            render_height: rh,
            is_proxy: true,
            render_image: Arc::new(RenderImage::new(frames)),
        }
    }

    pub fn from_single_bgra(bgra: RgbaImage, format_name: String, color_type: String) -> Self {
        let width = bgra.width();
        let height = bgra.height();
        let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
        frames.push(Frame::from_parts(
            bgra,
            0,
            0,
            Delay::from_numer_denom_ms(100, 1),
        ));
        let render_image = Arc::new(RenderImage::new(frames));
        Self {
            info: ImageInfo {
                width,
                height,
                format_name,
                color_type,
                frame_count: 1,
                backdrop_hint: BackdropHint::Auto,
            },
            render_width: width,
            render_height: height,
            is_proxy: false,
            render_image,
        }
    }

    pub fn from_single_rgba(mut rgba: RgbaImage, format_name: String, color_type: String) -> Self {
        rgba_to_bgra_in_place(&mut rgba);
        Self::from_single_bgra(rgba, format_name, color_type)
    }

    /// Logical display dimensions after applying `transform` (always based on original `info`).
    pub fn logical_size_with_transform(&self, transform: ImageTransform) -> (u32, u32) {
        if matches!(transform.rotation, 90 | 270) {
            (self.info.height, self.info.width)
        } else {
            (self.info.width, self.info.height)
        }
    }

    /// Extract & transform the first frame as RGBA8 on demand (used only for Save As).
    pub fn transformed_first_rgba(&self, transform: ImageTransform) -> Option<RgbaImage> {
        let rgba = render_image_frame_to_rgba(&self.render_image, 0)?;
        if transform.is_identity() {
            return Some(rgba);
        }
        Some(transform_image_owned(rgba, transform))
    }

    /// Build a transformed `RenderImage` directly in BGRA space (zero channel swaps, zero extra clone).
    /// Returns `(render_image, logical_width, logical_height)`.
    pub fn with_transform(&self, transform: ImageTransform) -> (Arc<RenderImage>, u32, u32) {
        self.with_transform_and_adjustments(transform, ColorAdjustments::default())
    }

    /// Build a transformed + color-adjusted `RenderImage` directly in BGRA space.
    pub fn with_transform_and_adjustments(
        &self,
        transform: ImageTransform,
        adjustments: ColorAdjustments,
    ) -> (Arc<RenderImage>, u32, u32) {
        let (log_w, log_h) = self.logical_size_with_transform(transform);
        if transform.is_identity() && adjustments.is_identity() {
            return (self.render_image.clone(), log_w, log_h);
        }

        let count = self.render_image.frame_count();
        let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(count);

        for i in 0..count {
            let Some(bgra) = render_image_frame_to_bgra(&self.render_image, i) else {
                continue;
            };
            let delay = self.render_image.delay(i);
            let mut bgra_out = if transform.is_identity() {
                bgra
            } else {
                transform_image_owned(bgra, transform)
            };
            if !adjustments.is_identity() {
                adjustments.apply_to_bgra_in_place(&mut bgra_out);
            }
            frames.push(Frame::from_parts(bgra_out, 0, 0, delay));
        }

        (Arc::new(RenderImage::new(frames)), log_w, log_h)
    }

    /// Create a new cropped `DecodedImage` directly in BGRA space after applying the current transform.
    /// `rect` is in logical image coordinates (`logical_size_with_transform(transform)`).
    pub fn cropped(&self, transform: ImageTransform, rect: CropRect) -> Option<Self> {
        let count = self.render_image.frame_count();
        let (log_w, log_h) = self.logical_size_with_transform(transform);
        let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(count);
        let mut out_w = 0;
        let mut out_h = 0;

        for i in 0..count {
            let bgra = render_image_frame_to_bgra(&self.render_image, i)?;
            let delay = self.render_image.delay(i);
            let base = if transform.is_identity() {
                bgra
            } else {
                transform_image_owned(bgra, transform)
            };
            let sx = (base.width() as f32) / (log_w.max(1) as f32);
            let sy = (base.height() as f32) / (log_h.max(1) as f32);
            let cx = ((rect.x as f32 * sx).round() as u32).min(base.width().saturating_sub(1));
            let cy = ((rect.y as f32 * sy).round() as u32).min(base.height().saturating_sub(1));
            let cw = ((rect.width as f32 * sx).round() as u32)
                .min(base.width().saturating_sub(cx))
                .max(1);
            let ch = ((rect.height as f32 * sy).round() as u32)
                .min(base.height().saturating_sub(cy))
                .max(1);
            let cropped = image::imageops::crop_imm(&base, cx, cy, cw, ch).to_image();
            out_w = cropped.width();
            out_h = cropped.height();
            frames.push(Frame::from_parts(cropped, 0, 0, delay));
        }

        if frames.is_empty() {
            return None;
        }

        let render_image = Arc::new(RenderImage::new(frames));
        let mut info = self.info.clone();
        info.width = out_w;
        info.height = out_h;
        Some(Self {
            info,
            render_width: out_w,
            render_height: out_h,
            is_proxy: false,
            render_image,
        })
    }
}

/// Geometrically transform an owned 4bpp image buffer (works identically for RGBA8 and BGRA8).
fn transform_image_owned(pixels: RgbaImage, transform: ImageTransform) -> RgbaImage {
    let mut img = DynamicImage::ImageRgba8(pixels);
    if transform.flip_h {
        img = img.fliph();
    }
    if transform.flip_v {
        img = img.flipv();
    }
    img = match transform.rotation {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    img.into_rgba8()
}

/// Whether the file extension supports direct raster overwrite via `save_rgba_to_path`.
/// WebP is intentionally excluded because `image` only supports lossless WebP encoding,
/// which would bloat lossy WebP files on overwrite (use Save As instead).
pub fn can_overwrite_format(path: &Path) -> bool {
    let ext = file_ext_lower(path);
    matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "ico" | "qoi" | "tga"
    )
}

/// Ensure a Save As destination path has an image file extension (defaulting to `.png`).
pub fn ensure_save_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_none() {
        path.with_extension("png")
    } else {
        path
    }
}

/// Convert `&RgbaImage` directly to an opaque RGB8 buffer (compositing alpha over white)
/// without cloning the full 4-channel RGBA image first.
fn rgba_ref_to_rgb8(rgba: &RgbaImage) -> image::RgbImage {
    let (w, h) = rgba.dimensions();
    let mut rgb = Vec::with_capacity((w as usize).saturating_mul(h as usize).saturating_mul(3));
    for px in rgba.as_raw().chunks_exact(4) {
        let a = px[3] as u32;
        if a == 255 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        } else {
            let inv_a = 255 - a;
            rgb.push(((px[0] as u32 * a + 255 * inv_a) / 255) as u8);
            rgb.push(((px[1] as u32 * a + 255 * inv_a) / 255) as u8);
            rgb.push(((px[2] as u32 * a + 255 * inv_a) / 255) as u8);
        }
    }
    image::RgbImage::from_raw(w, h, rgb).expect("RGB buffer size matches dimensions")
}

/// Compute proportional ICO target dimensions fitting within 256×256 while preserving aspect ratio.
pub fn compute_ico_target_size(width: u32, height: u32) -> (u32, u32) {
    let max_dim = width.max(height);
    if max_dim <= 256 || width == 0 || height == 0 {
        return (width.max(1), height.max(1));
    }
    let scale = 256.0 / (max_dim as f64);
    let nw = ((width as f64 * scale).round() as u32).clamp(1, 256);
    let nh = ((height as f64 * scale).round() as u32).clamp(1, 256);
    (nw, nh)
}

/// Atomically save an RGBA image to disk (write to temp file in same directory, then rename),
/// inferring format from file extension. Uses JPEG quality 92 to avoid visible degradation.
pub fn save_rgba_to_path(rgba: &RgbaImage, path: &Path) -> Result<()> {
    use std::io::Write as _;

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let unique_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = parent.join(format!(
        ".{}.simage_tmp_{}_{}",
        file_name,
        std::process::id(),
        unique_ns
    ));

    let write_res = (|| -> Result<()> {
        match ext.as_str() {
            "jpg" | "jpeg" => {
                let rgb = rgba_ref_to_rgb8(rgba);
                let file = File::create(&tmp_path)?;
                let mut writer = std::io::BufWriter::new(file);
                let mut encoder =
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 92);
                encoder.encode(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    image::ExtendedColorType::Rgb8,
                )?;
                writer.flush()?;
            }
            "bmp" => {
                let rgb = rgba_ref_to_rgb8(rgba);
                rgb.save_with_format(&tmp_path, ImageFormat::Bmp)?;
            }
            "webp" => {
                rgba.save_with_format(&tmp_path, ImageFormat::WebP)?;
            }
            "tif" | "tiff" => {
                rgba.save_with_format(&tmp_path, ImageFormat::Tiff)?;
            }
            "ico" => {
                if rgba.width() > 256 || rgba.height() > 256 {
                    let (nw, nh) = compute_ico_target_size(rgba.width(), rgba.height());
                    let resized = image::imageops::resize(rgba, nw, nh, FilterType::Lanczos3);
                    resized.save_with_format(&tmp_path, ImageFormat::Ico)?;
                } else {
                    rgba.save_with_format(&tmp_path, ImageFormat::Ico)?;
                }
            }
            "qoi" => {
                rgba.save_with_format(&tmp_path, ImageFormat::Qoi)?;
            }
            "tga" => {
                rgba.save_with_format(&tmp_path, ImageFormat::Tga)?;
            }
            _ => {
                rgba.save_with_format(&tmp_path, ImageFormat::Png)?;
            }
        }
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

/// Fast SIMD-vectorizable RGBA <-> BGRA in-place swizzle for GPUI `RenderImage`.
fn rgba_to_bgra_in_place(img: &mut RgbaImage) {
    let raw = img.as_mut();
    for chunk in raw.chunks_exact_mut(4) {
        let r = chunk[0];
        chunk[0] = chunk[2];
        chunk[2] = r;
    }
}

const RAW_EXTENSIONS: &[&str] = &[
    "dng", "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2", "pef", "raf", "srw",
    "3fr", "rwl", "mrw", "erf", "kdc", "dcr", "iiq", "mos", "mef", "x3f",
];

const HEIF_EXTENSIONS: &[&str] = &["heic", "heif", "hif"];
const WIC_ONLY_EXTENSIONS: &[&str] = &["jxr"];

pub fn is_heif_path(path: &Path) -> bool {
    let ext = file_ext_lower(path);
    HEIF_EXTENSIONS.contains(&ext.as_str())
}

/// Pure-Rust AVIF (AV1) decoder via `zenavif` (`rav1d-safe`), zero external dependencies.
fn decode_avif_builtin(path: &Path) -> Result<DecodedImage> {
    use zenpixels_convert::PixelBufferConvertTypedExt;

    let data = std::fs::read(path)
        .with_context(|| format!("Failed to read AVIF file {}", path.display()))?;
    let decoded = zenavif::decode(&data)
        .map_err(|e| anyhow!("Built-in AVIF decode failed: {}", e))?;
    let rgba_buf = decoded.to_rgba8();
    let width = rgba_buf.width();
    let height = rgba_buf.height();
    let raw_bytes = rgba_buf.copy_to_contiguous_bytes();
    let rgba = RgbaImage::from_raw(width, height, raw_bytes)
        .ok_or_else(|| anyhow!("Failed to construct RgbaImage from AVIF output"))?;

    Ok(DecodedImage::from_single_rgba(
        rgba,
        "AVIF".to_string(),
        "RGBA8 (Built-in AV1)".to_string(),
    ))
}

fn file_ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Compute aspect-ratio-preserving dimensions fitted inside `(max_w, max_h)` (never upscales).
#[inline]
pub fn fit_dimensions_box(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let w = width.max(1);
    let h = height.max(1);
    let mw = max_w.max(1);
    let mh = max_h.max(1);
    if w <= mw && h <= mh {
        return (w, h);
    }
    let scale = (mw as f64 / w as f64).min(mh as f64 / h as f64);
    let nw = ((w as f64 * scale).round() as u32).clamp(1, mw);
    let nh = ((h as f64 * scale).round() as u32).clamp(1, mh);
    (nw, nh)
}

/// SIMD-accelerated (AVX2 / SSE4.1 / NEON) resize for 3-channel RGB8 buffers.
pub fn simd_resize_rgb(src: &RgbImage, new_w: u32, new_h: u32) -> RgbImage {
    let nw = new_w.max(1);
    let nh = new_h.max(1);
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FirFilter::Bilinear));
    if let Ok(src_view) = FirImageRef::new(src.width(), src.height(), src.as_raw(), PixelType::U8x3)
    {
        let mut dst = FirImage::new(nw, nh, PixelType::U8x3);
        let mut resizer = Resizer::new();
        if resizer.resize(&src_view, &mut dst, Some(&opts)).is_ok() {
            if let Some(img) = RgbImage::from_raw(nw, nh, dst.into_vec()) {
                return img;
            }
        }
    }
    image::imageops::resize(src, nw, nh, FilterType::Triangle)
}

/// SIMD-accelerated (AVX2 / SSE4.1 / NEON) resize for 4-channel RGBA8 / BGRA8 slices.
pub fn simd_resize_u8x4_slice(
    width: u32,
    height: u32,
    bytes: &[u8],
    new_w: u32,
    new_h: u32,
) -> Option<RgbaImage> {
    let nw = new_w.max(1);
    let nh = new_h.max(1);
    let needed = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if bytes.len() < needed || width == 0 || height == 0 {
        return None;
    }
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FirFilter::Bilinear));
    if let Ok(src_view) = FirImageRef::new(width, height, &bytes[..needed], PixelType::U8x4) {
        let mut dst = FirImage::new(nw, nh, PixelType::U8x4);
        let mut resizer = Resizer::new();
        if resizer.resize(&src_view, &mut dst, Some(&opts)).is_ok() {
            if let Some(img) = RgbaImage::from_raw(nw, nh, dst.into_vec()) {
                return Some(img);
            }
        }
    }
    let fallback = RgbaImage::from_raw(width, height, bytes[..needed].to_vec())?;
    Some(image::imageops::resize(&fallback, nw, nh, FilterType::Triangle))
}

/// SIMD-accelerated resize for RGBA8 / BGRA8 images.
pub fn simd_resize_rgba(src: &RgbaImage, new_w: u32, new_h: u32) -> RgbaImage {
    simd_resize_u8x4_slice(src.width(), src.height(), src.as_raw(), new_w, new_h)
        .unwrap_or_else(|| image::imageops::resize(src, new_w.max(1), new_h.max(1), FilterType::Triangle))
}

/// Convert opaque RGB8 directly into 4-channel BGRA8 (alpha = 255) without an intermediate RGBA8 copy.
pub fn rgb8_to_bgra8(rgb: &RgbImage) -> RgbaImage {
    let (w, h) = rgb.dimensions();
    let mut bgra = Vec::with_capacity((w as usize).saturating_mul(h as usize).saturating_mul(4));
    for px in rgb.as_raw().chunks_exact(3) {
        bgra.push(px[2]);
        bgra.push(px[1]);
        bgra.push(px[0]);
        bgra.push(255);
    }
    RgbaImage::from_raw(w, h, bgra).expect("BGRA buffer size matches dimensions")
}

/// Decode a JPEG XL (`.jxl`) image via pure-Rust `jxl-oxide`.
fn decode_jxl_file(path: &Path, proxy_max_dim: Option<u32>) -> Result<DecodedImage> {
    let jxl = jxl_oxide::JxlImage::builder()
        .open(path)
        .map_err(|e| anyhow!("JXL open error: {}", e))?;
    let render = jxl
        .render_frame(0)
        .map_err(|e| anyhow!("JXL render error: {}", e))?;
    let fb = render.image_all_channels();
    let orig_w = fb.width() as u32;
    let orig_h = fb.height() as u32;
    let channels = fb.channels();
    let buf = fb.buf();

    let clamp_u8 = |v: f32| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };

    let mut rgba_bytes = Vec::with_capacity((orig_w as usize).saturating_mul(orig_h as usize).saturating_mul(4));
    for chunk in buf.chunks_exact(channels) {
        let r = clamp_u8(chunk[0]);
        let g = clamp_u8(if channels >= 3 { chunk[1] } else { chunk[0] });
        let b = clamp_u8(if channels >= 3 { chunk[2] } else { chunk[0] });
        let a = if channels == 2 {
            clamp_u8(chunk[1])
        } else if channels >= 4 {
            clamp_u8(chunk[3])
        } else {
            255
        };
        rgba_bytes.extend_from_slice(&[r, g, b, a]);
    }
    let rgba = RgbaImage::from_raw(orig_w, orig_h, rgba_bytes)
        .ok_or_else(|| anyhow!("JXL pixel buffer size mismatch"))?;

    let decoded = DecodedImage::from_single_rgba(rgba, "JXL".to_string(), "RGBA8 (jxl-oxide)".to_string());
    Ok(match proxy_max_dim {
        Some(limit) => decoded.downscale_for_display(limit),
        None => decoded,
    })
}

/// Decode an image file for low-memory viewport display (downscales oversized images to
/// `DISPLAY_PROXY_MAX_DIM` while preserving original metadata in `info`).
pub fn decode_image_for_display(path: &Path) -> Result<DecodedImage> {
    decode_image_file_with_limit(path, Some(DISPLAY_PROXY_MAX_DIM))
}

/// Decode an image file at full resolution (standard raster, animated GIF/WebP, SVG/SVGZ, JXL, Camera RAW, AVIF, HEIC/HEIF).
pub fn decode_image_file(path: &Path) -> Result<DecodedImage> {
    decode_image_file_with_limit(path, None)
}

fn decode_image_file_with_limit(path: &Path, proxy_max_dim: Option<u32>) -> Result<DecodedImage> {
    let ext = file_ext_lower(path);

    // 1. Vector SVG / SVGZ via resvg + usvg
    if ext == "svg" || ext == "svgz" {
        return decode_svg_file(path, proxy_max_dim.unwrap_or(2048));
    }

    // 1.5. JPEG XL (.jxl) via pure-Rust jxl-oxide
    if ext == "jxl" {
        return decode_jxl_file(path, proxy_max_dim);
    }

    // 2. AVIF (AV1) -> Pure-Rust built-in decoder first, then Windows WIC, then CLI fallback
    if ext == "avif" {
        let decoded = if let Ok(d) = decode_avif_builtin(path) {
            Ok(d)
        } else if let Ok(d) = decode_via_wic(path, "AVIF") {
            Ok(d)
        } else if let Ok(d) = decode_via_external_cli(path, "AVIF") {
            Ok(d)
        } else {
            Err(anyhow!("Failed to decode .avif image."))
        }?;
        return Ok(match proxy_max_dim {
            Some(limit) => decoded.downscale_for_display(limit),
            None => decoded,
        });
    }

    // 3. HEIC / HEIF -> Windows WIC (hardware) -> Dynamic libheif DLL (bundled or user plugin)
    //    -> Built-in AV1 (for AV1-in-HEIF) -> CLI fallback -> Standard image fallback
    if HEIF_EXTENSIONS.contains(&ext.as_str()) {
        let fmt = ext.to_ascii_uppercase();
        let wrap = |d: DecodedImage| match proxy_max_dim {
            Some(limit) => d.downscale_for_display(limit),
            None => d,
        };
        if let Ok(decoded) = decode_via_wic(path, &fmt) {
            return Ok(wrap(decoded));
        }
        let dll_err = match crate::heif_codec::decode_heif_via_dll(path) {
            Ok(rgba) => {
                return Ok(wrap(DecodedImage::from_single_rgba(
                    rgba,
                    fmt,
                    "RGBA8 (libheif)".to_string(),
                )));
            }
            Err(e) => Some(e),
        };
        if let Ok(decoded) = decode_avif_builtin(path) {
            return Ok(wrap(decoded));
        }
        if let Ok(decoded) = decode_via_external_cli(path, &fmt) {
            return Ok(wrap(decoded));
        }
        if let Ok(decoded) = decode_standard_image(path, proxy_max_dim) {
            return Ok(decoded);
        }
        if crate::heif_codec::plugin_status().is_available() {
            if let Some(err) = dll_err {
                return Err(anyhow!(
                    "Failed to decode .{} image (libheif): {:#}",
                    ext,
                    err
                ));
            }
        }
        return Err(anyhow!(
            "Failed to decode .{} image. Install the lightweight HEIC codec plugin (~2MB) or Windows HEIF/HEVC extension.",
            ext
        ));
    }

    // 4. JXR -> Windows WIC native codec, then CLI fallback
    if WIC_ONLY_EXTENSIONS.contains(&ext.as_str()) {
        let fmt = ext.to_ascii_uppercase();
        let wrap = |d: DecodedImage| match proxy_max_dim {
            Some(limit) => d.downscale_for_display(limit),
            None => d,
        };
        if let Ok(decoded) = decode_via_wic(path, &fmt) {
            return Ok(wrap(decoded));
        }
        if let Ok(decoded) = decode_via_external_cli(path, &fmt) {
            return Ok(wrap(decoded));
        }
        return Err(anyhow!("Failed to decode .{} image.", ext));
    }

    // 5. Camera RAW -> try Windows WIC first (if Raw Image Extension installed), then pure-Rust rawloader, then CLI fallback
    if RAW_EXTENSIONS.contains(&ext.as_str()) {
        let fmt = format!("RAW ({})", ext.to_ascii_uppercase());
        let wrap = |d: DecodedImage| match proxy_max_dim {
            Some(limit) => d.downscale_for_display(limit),
            None => d,
        };
        if let Ok(decoded) = decode_via_wic(path, &fmt) {
            return Ok(wrap(decoded));
        }
        if let Ok(decoded) = decode_raw_file(path, &fmt) {
            return Ok(wrap(decoded));
        }
        if let Ok(decoded) = decode_via_external_cli(path, &fmt) {
            return Ok(wrap(decoded));
        }
        return Err(anyhow!("Failed to decode RAW file: {}", path.display()));
    }

    // 6. Standard `image` crate decoding (including animated GIF/WebP + RGB8 fast path + EXIF orientation)
    match decode_standard_image(path, proxy_max_dim) {
        Ok(decoded) => Ok(decoded),
        Err(std_err) => {
            // Fallback to WIC if `image` crate fails (e.g. misnamed HEIC/AVIF file)
            if let Ok(decoded) = decode_via_wic(path, &ext.to_ascii_uppercase()) {
                return Ok(match proxy_max_dim {
                    Some(limit) => decoded.downscale_for_display(limit),
                    None => decoded,
                });
            }
            Err(std_err)
        }
    }
}

/// Maximum total uncompressed BGRA byte budget for multi-frame animations (GIF / animated WebP).
/// Oversized animations are scaled proportionally per-frame to avoid multi-hundred-MB RAM spikes.
const ANIMATED_IMAGE_MAX_BYTES: usize = 48 * 1024 * 1024;

fn compute_animation_target_size(width: u32, height: u32, frame_count: usize) -> (u32, u32, bool) {
    if frame_count <= 1 || width == 0 || height == 0 {
        return (width, height, false);
    }
    let total = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4)
        .saturating_mul(frame_count);
    if total <= ANIMATED_IMAGE_MAX_BYTES {
        return (width, height, false);
    }
    let scale = (ANIMATED_IMAGE_MAX_BYTES as f64 / total as f64)
        .sqrt()
        .clamp(0.1, 1.0);
    let tw = ((width as f64 * scale).round() as u32).clamp(64, width);
    let th = ((height as f64 * scale).round() as u32).clamp(64, height);
    (tw, th, tw < width || th < height)
}

fn build_animated_decoded_image(
    raw_frames: Vec<Frame>,
    format_name: String,
    orientation: image::metadata::Orientation,
) -> Option<DecodedImage> {
    if raw_frames.is_empty() {
        return None;
    }

    let first_buf = raw_frames[0].buffer();
    let (orig_w, orig_h) = (first_buf.width(), first_buf.height());
    let (width, height) = if matches!(
        orientation,
        image::metadata::Orientation::Rotate90
            | image::metadata::Orientation::Rotate270
            | image::metadata::Orientation::Rotate90FlipH
            | image::metadata::Orientation::Rotate270FlipH
    ) {
        (orig_h, orig_w)
    } else {
        (orig_w, orig_h)
    };

    let frame_count = raw_frames.len();
    let (target_w, target_h, is_proxy) = compute_animation_target_size(width, height, frame_count);

    let mut bgra_frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(frame_count);
    for f in raw_frames {
        let delay = f.delay();
        let delay = if delay.numer_denom_ms().0 == 0 {
            Delay::from_numer_denom_ms(100, 1)
        } else {
            delay
        };
        let mut buf = f.into_buffer();
        if orientation != image::metadata::Orientation::NoTransforms {
            let mut dyn_img = DynamicImage::ImageRgba8(buf);
            dyn_img.apply_orientation(orientation);
            buf = dyn_img.into_rgba8();
        }
        if is_proxy {
            buf = simd_resize_rgba(&buf, target_w, target_h);
        }
        rgba_to_bgra_in_place(&mut buf);
        bgra_frames.push(Frame::from_parts(buf, 0, 0, delay));
    }

    let render_image = Arc::new(RenderImage::new(bgra_frames));
    Some(DecodedImage {
        info: ImageInfo {
            width,
            height,
            format_name,
            color_type: if frame_count > 1 {
                "RGBA8 (Animated)".to_string()
            } else {
                "RGBA8".to_string()
            },
            frame_count,
            backdrop_hint: BackdropHint::Auto,
        },
        render_width: target_w,
        render_height: target_h,
        is_proxy,
        render_image,
    })
}

fn decode_standard_image(path: &Path, proxy_max_dim: Option<u32>) -> Result<DecodedImage> {
    let reader = ImageReader::open(path)
        .with_context(|| format!("Failed to open {}", path.display()))?
        .with_guessed_format()
        .with_context(|| format!("Failed to guess format for {}", path.display()))?;

    let format = reader.format();
    let format_name = format
        .map(|f| format!("{:?}", f).to_uppercase())
        .unwrap_or_else(|| {
            path.extension()
                .and_then(|s| s.to_str())
                .unwrap_or("UNKNOWN")
                .to_ascii_uppercase()
        });

    // Animated GIF path
    if format == Some(ImageFormat::Gif) {
        if let Ok(file) = File::open(path) {
            if let Ok(decoder) = GifDecoder::new(BufReader::new(file)) {
                if let Ok(gif_frames) = decoder.into_frames().collect_frames() {
                    if let Some(decoded) = build_animated_decoded_image(
                        gif_frames,
                        format_name.clone(),
                        image::metadata::Orientation::NoTransforms,
                    ) {
                        return Ok(decoded);
                    }
                }
            }
        }
    }

    // Animated WebP path
    if format == Some(ImageFormat::WebP) {
        if let Ok(file) = File::open(path) {
            if let Ok(mut decoder) = WebPDecoder::new(BufReader::new(file)) {
                if decoder.has_animation() {
                    let orientation = decoder
                        .orientation()
                        .unwrap_or(image::metadata::Orientation::NoTransforms);
                    if let Ok(webp_frames) = decoder.into_frames().collect_frames() {
                        if let Some(decoded) = build_animated_decoded_image(
                            webp_frames,
                            format_name.clone(),
                            orientation,
                        ) {
                            return Ok(decoded);
                        }
                    }
                }
            }
        }
    }

    // Standard static image with EXIF orientation support
    let mut decoder = reader
        .into_decoder()
        .with_context(|| format!("Failed to create decoder for {}", path.display()))?;
    let color_type = format!("{:?}", decoder.color_type());
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);

    let dyn_img = DynamicImage::from_decoder(decoder)
        .with_context(|| format!("Failed to decode {}", path.display()))?;

    let swaps_dims = matches!(
        orientation,
        image::metadata::Orientation::Rotate90
            | image::metadata::Orientation::Rotate270
            | image::metadata::Orientation::Rotate90FlipH
            | image::metadata::Orientation::Rotate270FlipH
    );
    let (raw_w, raw_h) = (dyn_img.width(), dyn_img.height());
    let (orig_w, orig_h) = if swaps_dims {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };

    // Fast path for opaque RGB8 photos (JPEG / opaque PNG):
    // SIMD-resize U8x3 first -> apply EXIF orientation on smaller buffer -> convert directly to BGRA8.
    if let DynamicImage::ImageRgb8(rgb) = dyn_img {
        let (work_rgb, is_proxy) = match proxy_max_dim {
            Some(limit) if raw_w.max(raw_h) > limit.max(1) => {
                let (nw, nh) = fit_dimensions_box(raw_w, raw_h, limit, limit);
                let resized = simd_resize_rgb(&rgb, nw, nh);
                drop(rgb);
                (resized, true)
            }
            _ => (rgb, false),
        };
        let oriented = if orientation != image::metadata::Orientation::NoTransforms {
            let mut d = DynamicImage::ImageRgb8(work_rgb);
            d.apply_orientation(orientation);
            d.into_rgb8()
        } else {
            work_rgb
        };
        let (rw, rh) = oriented.dimensions();
        let bgra = rgb8_to_bgra8(&oriented);
        let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
        frames.push(Frame::from_parts(
            bgra,
            0,
            0,
            Delay::from_numer_denom_ms(100, 1),
        ));
        return Ok(DecodedImage {
            info: ImageInfo {
                width: orig_w,
                height: orig_h,
                format_name,
                color_type,
                frame_count: 1,
                backdrop_hint: BackdropHint::Auto,
            },
            render_width: rw,
            render_height: rh,
            is_proxy,
            render_image: Arc::new(RenderImage::new(frames)),
        });
    }

    // Alpha / other color types: SIMD-resize RGBA8 before EXIF orientation when proxy is requested.
    let rgba = dyn_img.into_rgba8();
    let (work_rgba, is_proxy) = match proxy_max_dim {
        Some(limit) if raw_w.max(raw_h) > limit.max(1) => {
            let (nw, nh) = fit_dimensions_box(raw_w, raw_h, limit, limit);
            let resized = simd_resize_rgba(&rgba, nw, nh);
            drop(rgba);
            (resized, true)
        }
        _ => (rgba, false),
    };
    let mut oriented = if orientation != image::metadata::Orientation::NoTransforms {
        let mut d = DynamicImage::ImageRgba8(work_rgba);
        d.apply_orientation(orientation);
        d.into_rgba8()
    } else {
        work_rgba
    };
    let (rw, rh) = oriented.dimensions();
    rgba_to_bgra_in_place(&mut oriented);
    let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
    frames.push(Frame::from_parts(
        oriented,
        0,
        0,
        Delay::from_numer_denom_ms(100, 1),
    ));
    Ok(DecodedImage {
        info: ImageInfo {
            width: orig_w,
            height: orig_h,
            format_name,
            color_type,
            frame_count: 1,
            backdrop_hint: BackdropHint::Auto,
        },
        render_width: rw,
        render_height: rh,
        is_proxy,
        render_image: Arc::new(RenderImage::new(frames)),
    })
}

fn shared_svg_fontdb() -> Arc<usvg::fontdb::Database> {
    static FONTDB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTDB
        .get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            Arc::new(db)
        })
        .clone()
}

fn compute_svg_backdrop_hint(rgba: &RgbaImage) -> BackdropHint {
    let total_pixels = (rgba.width() as usize).saturating_mul(rgba.height() as usize);
    if total_pixels == 0 {
        return BackdropHint::Auto;
    }
    let step = (total_pixels / 16_384).max(1);
    let raw = rgba.as_raw();
    let mut sampled = 0usize;
    let mut transparent = 0usize;
    let mut fg_count = 0usize;
    let mut luma_sum = 0.0f64;

    let mut idx = 0usize;
    while idx < total_pixels {
        let off = idx * 4;
        let r = raw[off] as f64;
        let g = raw[off + 1] as f64;
        let b = raw[off + 2] as f64;
        let a = raw[off + 3];
        sampled += 1;
        if a < 240 {
            transparent += 1;
        }
        if a >= 32 {
            fg_count += 1;
            luma_sum += 0.299 * r + 0.587 * g + 0.114 * b;
        }
        idx += step;
    }

    if sampled == 0 || fg_count == 0 {
        return BackdropHint::Auto;
    }
    let transparent_ratio = (transparent as f64) / (sampled as f64);
    if transparent_ratio < 0.05 {
        return BackdropHint::Auto;
    }
    let avg_luma = luma_sum / (fg_count as f64);
    if avg_luma < 128.0 {
        BackdropHint::Light
    } else if avg_luma > 180.0 {
        BackdropHint::Dark
    } else {
        BackdropHint::Auto
    }
}

/// Rasterize SVG / SVGZ cleanly using `usvg` + `resvg` with a process-wide cached font database.
fn decode_svg_file(path: &Path, max_dim: u32) -> Result<DecodedImage> {
    let data = std::fs::read(path)?;
    let mut opt = usvg::Options::default();
    opt.resources_dir = path.parent().map(|p| p.to_path_buf());
    opt.fontdb = shared_svg_fontdb();

    let tree = usvg::Tree::from_data(&data, &opt)
        .map_err(|e| anyhow!("SVG parse error: {}", e))?;

    let svg_size = tree.size();
    let orig_w = svg_size.width().max(1.0);
    let orig_h = svg_size.height().max(1.0);

    // Upscale tiny icons / downscale huge SVGs cleanly
    let long_edge = orig_w.max(orig_h);
    let target_long = if long_edge < 512.0 {
        1024.0_f32.min(max_dim as f32)
    } else {
        long_edge.min(max_dim as f32)
    };
    let scale = target_long / long_edge;
    let out_w = ((orig_w * scale).round() as u32).max(1);
    let out_h = ((orig_h * scale).round() as u32).max(1);

    let mut pixmap = resvg::tiny_skia::Pixmap::new(out_w, out_h)
        .ok_or_else(|| anyhow!("Failed to allocate SVG pixmap"))?;

    let transform = resvg::tiny_skia::Transform::from_scale(
        out_w as f32 / orig_w,
        out_h as f32 / orig_h,
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny-skia uses premultiplied RGBA; un-premultiply for clean RgbaImage
    let mut raw = pixmap.take();
    for px in raw.chunks_exact_mut(4) {
        let a = px[3] as f32 / 255.0;
        if a > 0.0 && px[3] < 255 {
            px[0] = ((px[0] as f32 / a).min(255.0)) as u8;
            px[1] = ((px[1] as f32 / a).min(255.0)) as u8;
            px[2] = ((px[2] as f32 / a).min(255.0)) as u8;
        }
    }

    let rgba = RgbaImage::from_raw(out_w, out_h, raw)
        .ok_or_else(|| anyhow!("Invalid SVG buffer size"))?;
    let backdrop_hint = compute_svg_backdrop_hint(&rgba);

    let mut decoded = DecodedImage::from_single_rgba(
        rgba,
        "SVG".to_string(),
        "Vector RGBA8".to_string(),
    );
    decoded.info.backdrop_hint = backdrop_hint;
    Ok(decoded)
}

/// Pure-Rust Camera RAW decoding via `rawloader` with fast half-size Bayer demosaic + sRGB gamma.
fn decode_raw_file(path: &Path, format_name: &str) -> Result<DecodedImage> {
    let raw = rawloader::decode_file(path).map_err(|e| anyhow!("rawloader error: {}", e))?;
    let w = raw.width;
    let h = raw.height;
    if w < 4 || h < 4 {
        return Err(anyhow!("RAW image dimensions too small"));
    }

    let data_u16: Vec<u16> = match raw.data {
        rawloader::RawImageData::Integer(v) => v,
        rawloader::RawImageData::Float(v) => v
            .into_iter()
            .map(|f| (f.clamp(0.0, 1.0) * 65535.0) as u16)
            .collect(),
    };

    // Per-channel black/white levels (fall back to channel 0 if a channel has 0 range)
    let black_for = |ch: usize| -> f32 { raw.blacklevels[ch.min(3)] as f32 };
    let range_for = |ch: usize| -> f32 {
        let b = black_for(ch);
        let w_lvl = raw.whitelevels[ch.min(3)] as f32;
        let fallback_w = raw.whitelevels[0] as f32;
        (if w_lvl > b { w_lvl } else { fallback_w } - b).max(1.0)
    };

    // Active sensor area crop ([top, right, bottom, left] in rawloader)
    let crop_top = raw.crops[0];
    let crop_right = raw.crops[1];
    let crop_bottom = raw.crops[2];
    let crop_left = raw.crops[3];
    let (start_x, start_y, active_w, active_h) =
        if crop_left.saturating_add(crop_right).saturating_add(4) <= w
            && crop_top.saturating_add(crop_bottom).saturating_add(4) <= h
        {
            (
                crop_left,
                crop_top,
                w - crop_left - crop_right,
                h - crop_top - crop_bottom,
            )
        } else {
            (0, 0, w, h)
        };

    // White balance multipliers normalized
    let wb = raw.wb_coeffs;
    let wb_r = if wb[0] > 0.0 && wb[0].is_finite() { wb[0] } else { 1.0 };
    let wb_g = if wb[1] > 0.0 && wb[1].is_finite() { wb[1] } else { 1.0 };
    let wb_b = if wb[2] > 0.0 && wb[2].is_finite() { wb[2] } else { 1.0 };
    let wb_min = wb_r.min(wb_g).min(wb_b).max(0.0001);
    let wb_r = wb_r / wb_min;
    let wb_g = wb_g / wb_min;
    let wb_b = wb_b / wb_min;

    let mut rgba = if raw.cpp == 3 && data_u16.len() >= w * h * 3 {
        // Linear RGB RAW (e.g. some DNGs)
        let mut out = RgbaImage::new(active_w as u32, active_h as u32);
        let (br, rr) = (black_for(0), range_for(0));
        let (bg, rg) = (black_for(1), range_for(1));
        let (bb, rb) = (black_for(2), range_for(2));
        for y in 0..active_h {
            let sy = start_y + y;
            for x in 0..active_w {
                let sx = start_x + x;
                let idx = (sy * w + sx) * 3;
                let r = linear_to_srgb(((data_u16[idx] as f32 - br) / rr) * wb_r);
                let g = linear_to_srgb(((data_u16[idx + 1] as f32 - bg) / rg) * wb_g);
                let b = linear_to_srgb(((data_u16[idx + 2] as f32 - bb) / rb) * wb_b);
                out.put_pixel(x as u32, y as u32, image::Rgba([r, g, b, 255]));
            }
        }
        out
    } else {
        // Half-size 2x2 Bayer demosaic (fast, crisp, zero zipper artifacts)
        let out_w = (active_w / 2).max(1);
        let out_h = (active_h / 2).max(1);
        let mut out = RgbaImage::new(out_w as u32, out_h as u32);
        let cfa = &raw.cfa;

        for y in 0..out_h {
            let sy = start_y + y * 2;
            for x in 0..out_w {
                let sx = start_x + x * 2;
                let mut r_sum = 0.0f32;
                let mut g_sum = 0.0f32;
                let mut b_sum = 0.0f32;
                let mut r_cnt = 0.0f32;
                let mut g_cnt = 0.0f32;
                let mut b_cnt = 0.0f32;

                for dy in 0..2 {
                    for dx in 0..2 {
                        let py = sy + dy;
                        let px = sx + dx;
                        let px_idx = py * w + px;
                        if px_idx >= data_u16.len() {
                            continue;
                        }
                        let color = cfa.color_at(py, px);
                        let ch = color.min(3);
                        let val = ((data_u16[px_idx] as f32 - black_for(ch)) / range_for(ch)).max(0.0);
                        match color {
                            0 => {
                                r_sum += val;
                                r_cnt += 1.0;
                            }
                            2 => {
                                b_sum += val;
                                b_cnt += 1.0;
                            }
                            _ => {
                                g_sum += val;
                                g_cnt += 1.0;
                            }
                        }
                    }
                }

                let r = if r_cnt > 0.0 { (r_sum / r_cnt) * wb_r } else { 0.0 };
                let g = if g_cnt > 0.0 { (g_sum / g_cnt) * wb_g } else { 0.0 };
                let b = if b_cnt > 0.0 { (b_sum / b_cnt) * wb_b } else { 0.0 };

                out.put_pixel(
                    x as u32,
                    y as u32,
                    image::Rgba([
                        linear_to_srgb(r),
                        linear_to_srgb(g),
                        linear_to_srgb(b),
                        255,
                    ]),
                );
            }
        }
        out
    };

    let orientation = read_exif_orientation(path);
    if orientation != image::metadata::Orientation::NoTransforms {
        let mut dyn_img = DynamicImage::ImageRgba8(rgba);
        dyn_img.apply_orientation(orientation);
        rgba = dyn_img.into_rgba8();
    }

    let color_label = if raw.cpp == 3 {
        "RAW Linear RGB"
    } else {
        "RAW Bayer Demosaic"
    };
    Ok(DecodedImage::from_single_rgba(
        rgba,
        format_name.to_string(),
        color_label.to_string(),
    ))
}

#[inline]
fn linear_to_srgb(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn read_exif_orientation(path: &Path) -> image::metadata::Orientation {
    let Ok(file) = File::open(path) else {
        return image::metadata::Orientation::NoTransforms;
    };
    let mut reader = BufReader::new(file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return image::metadata::Orientation::NoTransforms;
    };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .and_then(|v| u8::try_from(v).ok())
        .and_then(image::metadata::Orientation::from_exif)
        .unwrap_or(image::metadata::Orientation::NoTransforms)
}

/// Native Windows Imaging Component (WIC) decoder — supports HEIC, HEIF, AVIF, RAW, JXR via OS codecs.
#[cfg(target_os = "windows")]
fn decode_via_wic(path: &Path, format_name: &str) -> Result<DecodedImage> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows_core::PCWSTR;

    let wide_path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let bgra = unsafe {
        crate::win_ext::ensure_com_initialized();
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(wide_path.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let mut width = 0u32;
        let mut height = 0u32;
        frame.GetSize(&mut width, &mut height)?;
        if width == 0 || height == 0 {
            return Err(anyhow!("WIC returned zero dimensions"));
        }

        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;

        let stride = width
            .checked_mul(4)
            .ok_or_else(|| anyhow!("Image stride overflow"))?;
        let buf_len = (stride as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| anyhow!("Image buffer overflow"))?;
        let mut pixels = vec![0u8; buf_len];
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels)?;

        RgbaImage::from_raw(width, height, pixels)
            .ok_or_else(|| anyhow!("Failed to construct RgbaImage from WIC buffer"))?
    };

    let orientation = read_exif_orientation(path);
    let bgra = if orientation != image::metadata::Orientation::NoTransforms {
        let mut dyn_img = DynamicImage::ImageRgba8(bgra);
        dyn_img.apply_orientation(orientation);
        dyn_img.into_rgba8()
    } else {
        bgra
    };

    Ok(DecodedImage::from_single_bgra(
        bgra,
        format_name.to_string(),
        "BGRA8 (WIC)".to_string(),
    ))
}

#[cfg(not(target_os = "windows"))]
fn decode_via_wic(_path: &Path, _format_name: &str) -> Result<DecodedImage> {
    Err(anyhow!("WIC is only available on Windows"))
}

fn has_external_cli(bin: &str) -> bool {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "windows")]
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let mut cmd = Command::new(bin);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.status().is_ok()
}

/// Optional graceful fallback using ImageMagick (`magick`) or `ffmpeg` if installed on the system.
fn decode_via_external_cli(path: &Path, format_name: &str) -> Result<DecodedImage> {
    use std::process::Command;

    static HAS_MAGICK: OnceLock<bool> = OnceLock::new();
    static HAS_FFMPEG: OnceLock<bool> = OnceLock::new();

    #[cfg(target_os = "windows")]
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    // On macOS, use built-in `sips` (ImageIO) for native zero-dependency HEIC / RAW decoding
    #[cfg(target_os = "macos")]
    {
        let tmp_png = std::env::temp_dir().join(format!(
            "simage_sips_{}_{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        if let Ok(status) = Command::new("sips")
            .args(["-s", "format", "png"])
            .arg(path)
            .arg("--out")
            .arg(&tmp_png)
            .status()
        {
            if status.success() && tmp_png.is_file() {
                let loaded = std::fs::read(&tmp_png)
                    .ok()
                    .and_then(|b| image::load_from_memory_with_format(&b, ImageFormat::Png).ok());
                let _ = std::fs::remove_file(&tmp_png);
                if let Some(dyn_img) = loaded {
                    return Ok(DecodedImage::from_single_rgba(
                        dyn_img.into_rgba8(),
                        format_name.to_string(),
                        "RGBA8 (macOS sips)".to_string(),
                    ));
                }
            }
        }
        let _ = std::fs::remove_file(&tmp_png);
    }

    // Try ImageMagick `magick` (probed once per process)
    if *HAS_MAGICK.get_or_init(|| has_external_cli("magick")) {
        let mut magick_cmd = Command::new("magick");
        magick_cmd.arg(path).arg("-auto-orient").arg("png:-");
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            magick_cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(output) = magick_cmd.output() {
            if output.status.success() && !output.stdout.is_empty() {
                if let Ok(dyn_img) =
                    image::load_from_memory_with_format(&output.stdout, ImageFormat::Png)
                {
                    return Ok(DecodedImage::from_single_rgba(
                        dyn_img.into_rgba8(),
                        format_name.to_string(),
                        "RGBA8 (ImageMagick)".to_string(),
                    ));
                }
            }
        }
    }

    // Try `ffmpeg` (probed once per process)
    if *HAS_FFMPEG.get_or_init(|| has_external_cli("ffmpeg")) {
        let mut ffmpeg_cmd = Command::new("ffmpeg");
        ffmpeg_cmd
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            ffmpeg_cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(output) = ffmpeg_cmd.output() {
            if output.status.success() && !output.stdout.is_empty() {
                if let Ok(dyn_img) =
                    image::load_from_memory_with_format(&output.stdout, ImageFormat::Png)
                {
                    return Ok(DecodedImage::from_single_rgba(
                        dyn_img.into_rgba8(),
                        format_name.to_string(),
                        "RGBA8 (FFmpeg)".to_string(),
                    ));
                }
            }
        }
    }

    Err(anyhow!("External CLI decoder unavailable"))
}

/// Decode a lightweight thumbnail for the bottom gallery strip.
/// Uses Windows Shell Thumbnail Cache first (<1ms per image!), falling back to fast Rust decode.
pub fn decode_thumbnail(path: &Path, max_w: u32, max_h: u32) -> Result<Arc<RenderImage>> {
    if let Some((w, h, bgra_bytes)) =
        crate::win_ext::extract_shell_thumbnail_bgra(path, max_w.max(max_h))
    {
        if let Some(buf) = RgbaImage::from_raw(w, h, bgra_bytes) {
            // Windows Shell cache often returns oversized bitmaps (e.g. 256x256 or 512x512).
            // Downscale to the target filmstrip thumbnail bounds to keep GPU atlas & RAM tiny.
            let final_buf = if w > max_w || h > max_h {
                let (nw, nh) = fit_dimensions_box(w, h, max_w, max_h);
                simd_resize_rgba(&buf, nw, nh)
            } else {
                buf
            };
            let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
            frames.push(Frame::from_parts(
                final_buf,
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            ));
            return Ok(Arc::new(RenderImage::new(frames)));
        }
    }

    let ext = file_ext_lower(path);
    if ext == "svg" || ext == "svgz" {
        let decoded = decode_svg_file(path, max_w.max(max_h))?;
        return Ok(decoded.render_image);
    }

    if ext == "avif"
        || ext == "jxl"
        || HEIF_EXTENSIONS.contains(&ext.as_str())
        || WIC_ONLY_EXTENSIONS.contains(&ext.as_str())
        || RAW_EXTENSIONS.contains(&ext.as_str())
    {
        let decoded = decode_image_file_with_limit(path, Some(max_w.max(max_h)))?;
        let bytes = decoded
            .render_image
            .as_bytes(0)
            .ok_or_else(|| anyhow!("Empty image"))?;
        let (nw, nh) = fit_dimensions_box(decoded.render_width, decoded.render_height, max_w, max_h);
        let bgra = simd_resize_u8x4_slice(decoded.render_width, decoded.render_height, bytes, nw, nh)
            .ok_or_else(|| anyhow!("Failed to resize thumbnail"))?;
        let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
        frames.push(Frame::from_parts(
            bgra,
            0,
            0,
            Delay::from_numer_denom_ms(100, 1),
        ));
        return Ok(Arc::new(RenderImage::new(frames)));
    }

    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let dyn_img = DynamicImage::from_decoder(decoder)?;
    let (raw_w, raw_h) = (dyn_img.width(), dyn_img.height());
    let (nw, nh) = fit_dimensions_box(raw_w, raw_h, max_w, max_h);

    let bgra = if let DynamicImage::ImageRgb8(rgb) = dyn_img {
        let resized = simd_resize_rgb(&rgb, nw, nh);
        let oriented = if orientation != image::metadata::Orientation::NoTransforms {
            let mut d = DynamicImage::ImageRgb8(resized);
            d.apply_orientation(orientation);
            d.into_rgb8()
        } else {
            resized
        };
        rgb8_to_bgra8(&oriented)
    } else {
        let rgba = dyn_img.into_rgba8();
        let resized = simd_resize_rgba(&rgba, nw, nh);
        let mut oriented = if orientation != image::metadata::Orientation::NoTransforms {
            let mut d = DynamicImage::ImageRgba8(resized);
            d.apply_orientation(orientation);
            d.into_rgba8()
        } else {
            resized
        };
        rgba_to_bgra_in_place(&mut oriented);
        oriented
    };
    let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
    frames.push(Frame::from_parts(
        bgra,
        0,
        0,
        Delay::from_numer_denom_ms(100, 1),
    ));
    Ok(Arc::new(RenderImage::new(frames)))
}

/// Bounded LRU cache for decoded images with both item count and total memory byte budget.
pub struct ImageLruCache {
    capacity: usize,
    max_bytes: usize,
    total_bytes: usize,
    entries: HashMap<PathBuf, (DecodedImage, usize)>,
    order: VecDeque<PathBuf>,
}

impl ImageLruCache {
    pub fn new(capacity: usize, max_bytes: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            max_bytes: max_bytes.max(16 * 1024 * 1024),
            total_bytes: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.entries.contains_key(path)
    }

    pub fn get(&mut self, path: &Path) -> Option<DecodedImage> {
        if let Some((img, _)) = self.entries.get(path).cloned() {
            if let Some(pos) = self.order.iter().position(|p| p == path) {
                self.order.remove(pos);
                self.order.push_back(path.to_path_buf());
            }
            Some(img)
        } else {
            None
        }
    }

    pub fn insert(&mut self, path: PathBuf, image: DecodedImage) -> Vec<DecodedImage> {
        let mut evicted = Vec::new();
        let bytes = image.estimated_bytes();

        if let Some((old_img, old_bytes)) = self.entries.insert(path.clone(), (image, bytes)) {
            self.total_bytes = self.total_bytes.saturating_sub(old_bytes) + bytes;
            if let Some(pos) = self.order.iter().position(|p| p == &path) {
                self.order.remove(pos);
            }
            self.order.push_back(path);
            evicted.push(old_img);
        } else {
            self.total_bytes += bytes;
            self.order.push_back(path);
        }

        // Evict oldest entries while over capacity or over memory budget (always keep at least 1)
        while self.entries.len() > 1
            && (self.entries.len() > self.capacity || self.total_bytes > self.max_bytes)
        {
            if let Some(oldest) = self.order.pop_front() {
                if let Some((old_img, old_bytes)) = self.entries.remove(&oldest) {
                    self.total_bytes = self.total_bytes.saturating_sub(old_bytes);
                    evicted.push(old_img);
                }
            } else {
                break;
            }
        }

        evicted
    }

    pub fn remove(&mut self, path: &Path) -> Option<DecodedImage> {
        if let Some(pos) = self.order.iter().position(|p| p == path) {
            self.order.remove(pos);
        }
        self.entries.remove(path).map(|(img, bytes)| {
            self.total_bytes = self.total_bytes.saturating_sub(bytes);
            img
        })
    }

    /// Evict every cached image except `keep` (used during idle / background memory trimming).
    pub fn retain_only(&mut self, keep: Option<&Path>) -> Vec<DecodedImage> {
        let mut evicted = Vec::new();
        let mut new_order = VecDeque::new();
        for p in self.order.drain(..) {
            if keep.is_some_and(|k| k == p.as_path()) {
                new_order.push_back(p);
            } else if let Some((img, bytes)) = self.entries.remove(&p) {
                self.total_bytes = self.total_bytes.saturating_sub(bytes);
                evicted.push(img);
            }
        }
        self.order = new_order;
        evicted
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) -> Vec<DecodedImage> {
        self.order.clear();
        self.total_bytes = 0;
        self.entries.drain().map(|(_, (v, _))| v).collect()
    }
}

/// Bounded LRU cache for gallery thumbnails so huge folders never leak RAM or GPU textures.
pub struct ThumbnailLruCache {
    capacity: usize,
    entries: HashMap<PathBuf, Arc<RenderImage>>,
    order: VecDeque<PathBuf>,
}

impl ThumbnailLruCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn contains_key(&self, path: &Path) -> bool {
        self.entries.contains_key(path)
    }

    pub fn peek(&self, path: &Path) -> Option<Arc<RenderImage>> {
        self.entries.get(path).cloned()
    }

    #[allow(dead_code)]
    pub fn get(&mut self, path: &Path) -> Option<Arc<RenderImage>> {
        let thumb = self.entries.get(path)?.clone();
        if let Some(pos) = self.order.iter().position(|p| p == path) {
            self.order.remove(pos);
            self.order.push_back(path.to_path_buf());
        }
        Some(thumb)
    }

    pub fn insert(&mut self, path: PathBuf, thumb: Arc<RenderImage>) -> Option<Arc<RenderImage>> {
        if let Some(old) = self.entries.insert(path.clone(), thumb) {
            if let Some(pos) = self.order.iter().position(|p| p == &path) {
                self.order.remove(pos);
            }
            self.order.push_back(path);
            return Some(old);
        }
        let mut evicted = None;
        if self.entries.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                evicted = self.entries.remove(&oldest);
            }
        }
        self.order.push_back(path);
        evicted
    }

    pub fn remove(&mut self, path: &Path) -> Option<Arc<RenderImage>> {
        if let Some(pos) = self.order.iter().position(|p| p == path) {
            self.order.remove(pos);
        }
        self.entries.remove(path)
    }

    pub fn drain_all(&mut self) -> Vec<Arc<RenderImage>> {
        self.order.clear();
        self.entries.drain().map(|(_, v)| v).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_image(w: u32, h: u32) -> DecodedImage {
        let mut rgba = RgbaImage::new(w, h);
        rgba.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        DecodedImage::from_single_rgba(rgba, "PNG".into(), "Rgba8".into())
    }

    #[test]
    fn test_svg_backdrop_hint() {
        // Transparent canvas with black foreground icon -> Light backdrop
        let mut dark_icon = RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 0]));
        for y in 16..48 {
            for x in 16..48 {
                dark_icon.put_pixel(x, y, image::Rgba([15, 15, 15, 255]));
            }
        }
        assert_eq!(
            super::compute_svg_backdrop_hint(&dark_icon),
            super::BackdropHint::Light
        );

        // Transparent canvas with white foreground icon -> Dark backdrop
        let mut white_icon = RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 0]));
        for y in 16..48 {
            for x in 16..48 {
                white_icon.put_pixel(x, y, image::Rgba([250, 250, 250, 255]));
            }
        }
        assert_eq!(
            super::compute_svg_backdrop_hint(&white_icon),
            super::BackdropHint::Dark
        );

        // Opaque SVG -> Auto
        let opaque = RgbaImage::from_pixel(64, 64, image::Rgba([20, 20, 20, 255]));
        assert_eq!(
            super::compute_svg_backdrop_hint(&opaque),
            super::BackdropHint::Auto
        );
    }

    #[test]
    fn test_animated_image_frame_budget() {
        let (w, h, scaled) = super::compute_animation_target_size(400, 300, 20);
        assert!(!scaled);
        assert_eq!((w, h), (400, 300));

        // 200 frames of 1000x1000 would be 800 MB; must be scaled under budget
        let (sw, sh, is_scaled) = super::compute_animation_target_size(1000, 1000, 200);
        assert!(is_scaled);
        assert!(sw < 1000 && sh < 1000);
        assert!(
            (sw as usize) * (sh as usize) * 4 * 200
                <= super::ANIMATED_IMAGE_MAX_BYTES + 2 * 1024 * 1024
        );
    }

    /// Helper: build a valid lossless animated WebP byte stream from `(RgbaImage, duration_ms)` frames.
    fn build_test_animated_webp(frames: &[(RgbaImage, u32)]) -> Vec<u8> {
        let width = frames[0].0.width();
        let height = frames[0].0.height();
        let mut body = Vec::new();

        // VP8X chunk (10 bytes payload): flags = Animation (0x02) | Alpha (0x10)
        body.extend_from_slice(b"VP8X");
        body.extend_from_slice(&10u32.to_le_bytes());
        body.push(0x12); // Alpha + Animation
        body.extend_from_slice(&[0u8; 3]);
        let w_m1 = (width - 1).to_le_bytes();
        let h_m1 = (height - 1).to_le_bytes();
        body.extend_from_slice(&w_m1[..3]);
        body.extend_from_slice(&h_m1[..3]);

        // ANIM chunk (6 bytes payload): BGRA background + loop_count (0 = infinite)
        body.extend_from_slice(b"ANIM");
        body.extend_from_slice(&6u32.to_le_bytes());
        body.extend_from_slice(&[0u8; 4]);
        body.extend_from_slice(&0u16.to_le_bytes());

        // ANMF chunks
        for (img, duration_ms) in frames {
            let mut single_webp = Vec::new();
            image::codecs::webp::WebPEncoder::new_lossless(&mut single_webp)
                .encode(
                    img.as_raw(),
                    img.width(),
                    img.height(),
                    image::ExtendedColorType::Rgba8,
                )
                .expect("encode lossless webp frame");
            // Single lossless WebP starts with "RIFF" (4) + size (4) + "WEBP" (4) + "VP8L" chunk
            assert_eq!(&single_webp[0..4], b"RIFF");
            assert_eq!(&single_webp[8..12], b"WEBP");
            let vp8l_chunk = &single_webp[12..];

            let mut anmf_payload = Vec::new();
            anmf_payload.extend_from_slice(&[0u8; 3]); // frame_x / 2 = 0
            anmf_payload.extend_from_slice(&[0u8; 3]); // frame_y / 2 = 0
            let fw_m1 = (img.width() - 1).to_le_bytes();
            let fh_m1 = (img.height() - 1).to_le_bytes();
            anmf_payload.extend_from_slice(&fw_m1[..3]);
            anmf_payload.extend_from_slice(&fh_m1[..3]);
            let dur = duration_ms.to_le_bytes();
            anmf_payload.extend_from_slice(&dur[..3]);
            anmf_payload.push(0x03); // no alpha blend + dispose to background
            anmf_payload.extend_from_slice(vp8l_chunk);

            body.extend_from_slice(b"ANMF");
            body.extend_from_slice(&(anmf_payload.len() as u32).to_le_bytes());
            body.extend_from_slice(&anmf_payload);
            if anmf_payload.len() % 2 == 1 {
                body.push(0);
            }
        }

        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&((4 + body.len()) as u32).to_le_bytes());
        out.extend_from_slice(b"WEBP");
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn test_decode_animated_webp() {
        let f0 = RgbaImage::from_pixel(4, 2, image::Rgba([255, 0, 0, 255]));
        let f1 = RgbaImage::from_pixel(4, 2, image::Rgba([0, 0, 255, 255]));
        let webp_bytes = build_test_animated_webp(&[(f0, 80), (f1, 0)]);

        let tmp_path = std::env::temp_dir().join(format!(
            "simage_test_anim_{}.webp",
            std::process::id()
        ));
        std::fs::write(&tmp_path, &webp_bytes).expect("write test animated webp");

        let decoded = decode_image_for_display(&tmp_path).expect("decode animated webp");
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(decoded.info.format_name, "WEBP");
        assert_eq!(decoded.info.width, 4);
        assert_eq!(decoded.info.height, 2);
        assert_eq!(decoded.info.frame_count, 2);
        assert_eq!(decoded.info.color_type, "RGBA8 (Animated)");
        assert_eq!(decoded.render_image.frame_count(), 2);
        assert_eq!(decoded.render_image.delay(0).numer_denom_ms(), (80, 1));
        // 0ms delay is normalized to 100ms
        assert_eq!(decoded.render_image.delay(1).numer_denom_ms(), (100, 1));

        // Verify BGRA pixel values on both frames
        assert_eq!(
            sample_bgra_pixel(&decoded.render_image, 0, 0),
            Some([255, 0, 0, 255])
        );
        let f1_bytes = decoded.render_image.as_bytes(1).expect("frame 1 bytes");
        assert_eq!(&f1_bytes[0..4], &[255, 0, 0, 255]); // BGRA for RGBA [0, 0, 255, 255]

        // Transforming an animated WebP preserves all frames
        let mut t = ImageTransform::default();
        t.rotate_right();
        let (rotated, rw, rh) = decoded.with_transform(t);
        assert_eq!((rw, rh), (2, 4));
        assert_eq!(rotated.frame_count(), 2);
    }

    #[test]
    fn test_decode_static_webp() {
        let img = RgbaImage::from_pixel(4, 2, image::Rgba([0, 255, 0, 255]));
        let tmp_path = std::env::temp_dir().join(format!(
            "simage_test_static_{}.webp",
            std::process::id()
        ));
        save_rgba_to_path(&img, &tmp_path).expect("save static webp");

        let decoded = decode_image_for_display(&tmp_path).expect("decode static webp");
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(decoded.info.format_name, "WEBP");
        assert_eq!(decoded.info.frame_count, 1);
        assert_ne!(decoded.info.color_type, "RGBA8 (Animated)");
        assert_eq!(decoded.render_image.frame_count(), 1);
        assert_eq!(
            sample_bgra_pixel(&decoded.render_image, 0, 0),
            Some([0, 255, 0, 255])
        );
    }

    #[test]
    fn test_display_proxy_downscale_preserves_metadata() {
        let img = RgbaImage::from_pixel(4000, 2000, image::Rgba([10, 20, 30, 255]));
        let decoded = DecodedImage::from_single_rgba(img, "PNG".into(), "RGBA8".into());
        assert!(!decoded.is_proxy);
        assert_eq!(decoded.estimated_bytes(), 4000 * 2000 * 4);

        let proxy = decoded.downscale_for_display(1000);
        assert!(proxy.is_proxy);
        // Logical metadata preserves original dimensions
        assert_eq!(proxy.info.width, 4000);
        assert_eq!(proxy.info.height, 2000);
        // Backing render buffer is downscaled
        assert_eq!(proxy.render_width, 1000);
        assert_eq!(proxy.render_height, 500);
        assert_eq!(proxy.estimated_bytes(), 1000 * 500 * 4);
    }

    #[test]
    fn test_can_overwrite_format() {
        assert!(super::can_overwrite_format(Path::new("a.png")));
        assert!(super::can_overwrite_format(Path::new("photo.JPG")));
        assert!(!super::can_overwrite_format(Path::new("pic.webp")));
        assert!(!super::can_overwrite_format(Path::new("icon.svg")));
        assert!(!super::can_overwrite_format(Path::new("anim.gif")));
        assert!(!super::can_overwrite_format(Path::new("raw.dng")));
        assert!(!super::can_overwrite_format(Path::new("photo.heic")));
    }

    #[test]
    fn test_ensure_save_extension() {
        assert_eq!(
            super::ensure_save_extension(PathBuf::from("output")),
            PathBuf::from("output.png")
        );
        assert_eq!(
            super::ensure_save_extension(PathBuf::from("photo.jpg")),
            PathBuf::from("photo.jpg")
        );
    }

    #[test]
    fn test_compute_ico_target_size_preserves_aspect_ratio() {
        assert_eq!(super::compute_ico_target_size(1000, 500), (256, 128));
        assert_eq!(super::compute_ico_target_size(512, 128), (256, 64));
        assert_eq!(super::compute_ico_target_size(128, 512), (64, 256));
        assert_eq!(super::compute_ico_target_size(64, 32), (64, 32));
    }

    #[test]
    fn test_save_rgba_to_path_atomic_jpeg_and_ico() {
        let img = RgbaImage::from_pixel(400, 200, image::Rgba([200, 100, 50, 255]));
        let jpg_path = std::env::temp_dir().join(format!(
            "simage_test_atomic_{}.jpg",
            std::process::id()
        ));
        save_rgba_to_path(&img, &jpg_path).expect("save jpeg");
        // Overwrite existing file atomically
        save_rgba_to_path(&img, &jpg_path).expect("overwrite jpeg");
        let decoded_jpg = decode_image_file(&jpg_path).expect("decode saved jpeg");
        let _ = std::fs::remove_file(&jpg_path);
        assert_eq!((decoded_jpg.info.width, decoded_jpg.info.height), (400, 200));

        let ico_path = std::env::temp_dir().join(format!(
            "simage_test_aspect_{}.ico",
            std::process::id()
        ));
        save_rgba_to_path(&img, &ico_path).expect("save ico");
        let decoded_ico = decode_image_file(&ico_path).expect("decode saved ico");
        let _ = std::fs::remove_file(&ico_path);
        assert_eq!((decoded_ico.info.width, decoded_ico.info.height), (256, 128));
    }

    #[test]
    fn test_image_transform_cycles() {
        let mut t = ImageTransform::default();
        assert!(t.is_identity());
        t.rotate_right();
        assert_eq!(t.rotation, 90);
        t.rotate_left();
        assert_eq!(t.rotation, 0);
        t.toggle_flip_h();
        assert!(!t.is_identity());
        t.reset();
        assert!(t.is_identity());
    }

    #[test]
    fn test_format_aspect_ratio() {
        assert_eq!(format_aspect_ratio(1920, 1080), "16:9 (1.78)");
        assert_eq!(format_aspect_ratio(1080, 1920), "9:16 (0.56)");
        assert_eq!(format_aspect_ratio(0, 100), "-");
    }

    #[test]
    fn test_with_transform_rotates_and_preserves_bgra() {
        let img = dummy_image(4, 2);
        let mut t = ImageTransform::default();
        t.rotate_right();
        let (rotated, w, h) = img.with_transform(t);
        assert_eq!((w, h), (2, 4));
        // Original (0,0) red pixel moves to top-right (1,0) after 90° CW rotation
        assert_eq!(sample_bgra_pixel(&rotated, 1, 0), Some([255, 0, 0, 255]));
    }

    #[test]
    fn test_thumbnail_lru_promotes_accessed_entry() {
        let mut cache = ThumbnailLruCache::new(2);
        let p1 = PathBuf::from("a.png");
        let p2 = PathBuf::from("b.png");
        let p3 = PathBuf::from("c.png");
        cache.insert(p1.clone(), dummy_image(2, 2).render_image);
        cache.insert(p2.clone(), dummy_image(2, 2).render_image);
        // Access p1 so p2 becomes least-recently-used
        assert!(cache.get(&p1).is_some());
        cache.insert(p3.clone(), dummy_image(2, 2).render_image);
        assert!(cache.contains_key(&p1));
        assert!(!cache.contains_key(&p2));
        assert!(cache.contains_key(&p3));
    }

    #[test]
    fn test_image_lru_capacity_eviction() {
        let mut cache = ImageLruCache::new(2, 64 * 1024 * 1024);
        let p1 = PathBuf::from("1.png");
        let p2 = PathBuf::from("2.png");
        let p3 = PathBuf::from("3.png");
        assert!(cache.insert(p1.clone(), dummy_image(4, 4)).is_empty());
        assert!(cache.insert(p2.clone(), dummy_image(4, 4)).is_empty());
        assert!(cache.get(&p1).is_some());
        let evicted = cache.insert(p3.clone(), dummy_image(4, 4));
        assert_eq!(evicted.len(), 1);
        assert!(cache.contains(&p1));
        assert!(!cache.contains(&p2));
        assert!(cache.contains(&p3));
    }

    #[test]
    fn test_simd_resize_and_rgb8_to_bgra8() {
        assert_eq!(fit_dimensions_box(4000, 2000, 2560, 2560), (2560, 1280));
        assert_eq!(fit_dimensions_box(100, 50, 2560, 2560), (100, 50));

        let rgb = RgbImage::from_pixel(64, 32, image::Rgb([10, 20, 30]));
        let resized_rgb = simd_resize_rgb(&rgb, 16, 8);
        assert_eq!(resized_rgb.dimensions(), (16, 8));
        assert_eq!(resized_rgb.get_pixel(8, 4).0, [10, 20, 30]);

        let bgra = rgb8_to_bgra8(&resized_rgb);
        assert_eq!(bgra.dimensions(), (16, 8));
        // BGRA stores [B, G, R, A]
        assert_eq!(bgra.get_pixel(8, 4).0, [30, 20, 10, 255]);

        let rgba = RgbaImage::from_pixel(64, 32, image::Rgba([40, 50, 60, 200]));
        let resized_rgba = simd_resize_rgba(&rgba, 16, 8);
        assert_eq!(resized_rgba.dimensions(), (16, 8));
        let px = resized_rgba.get_pixel(8, 4).0;
        assert!((px[0] as i16 - 40).abs() <= 1);
        assert!((px[1] as i16 - 50).abs() <= 1);
        assert!((px[2] as i16 - 60).abs() <= 1);
        assert_eq!(px[3], 200);
    }

    #[test]
    fn test_color_adjustments_invert_and_grayscale() {
        let mut rgba = RgbaImage::from_pixel(2, 2, image::Rgba([200, 100, 50, 255]));
        let inv = ColorAdjustments {
            invert: true,
            ..Default::default()
        };
        inv.apply_to_rgba_in_place(&mut rgba);
        assert_eq!(rgba.get_pixel(0, 0).0, [55, 155, 205, 255]);

        let mut rgba2 = RgbaImage::from_pixel(2, 2, image::Rgba([200, 100, 50, 255]));
        let gray = ColorAdjustments {
            grayscale: true,
            ..Default::default()
        };
        gray.apply_to_rgba_in_place(&mut rgba2);
        let p = rgba2.get_pixel(0, 0).0;
        assert_eq!(p[0], p[1]);
        assert_eq!(p[1], p[2]);
        assert_eq!(p[3], 255);
    }
}
