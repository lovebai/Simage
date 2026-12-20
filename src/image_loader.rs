use anyhow::{Context as _, Result};
use gpui::RenderImage;
use image::{
    AnimationDecoder, Delay, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader,
    RgbaImage, codecs::gif::GifDecoder, imageops::FilterType,
};
use smallvec::SmallVec;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

#[derive(Debug, Clone)]
pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub format_name: String,
    pub color_type: String,
    pub frame_count: usize,
}

impl ImageInfo {
    pub fn megapixels(&self) -> f64 {
        (self.width as f64 * self.height as f64) / 1_000_000.0
    }

    pub fn aspect_ratio_str(&self) -> String {
        if self.width == 0 || self.height == 0 {
            return "-".to_string();
        }
        let g = gcd(self.width, self.height);
        let rw = self.width / g;
        let rh = self.height / g;
        if rw <= 32 && rh <= 32 {
            format!("{}:{} ({:.2})", rw, rh, self.width as f64 / self.height as f64)
        } else {
            format!("{:.2}:1", self.width as f64 / self.height as f64)
        }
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

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub info: ImageInfo,
    /// Original RGBA frames (with EXIF orientation already applied) for fast transform regeneration.
    pub rgba_frames: Arc<Vec<(RgbaImage, Delay)>>,
    /// Ready-to-render BGRA GPU image for the untransformed image.
    pub render_image: Arc<RenderImage>,
}

impl DecodedImage {
    /// Build a transformed `RenderImage` and return `(render_image, display_width, display_height)`.
    pub fn with_transform(&self, transform: ImageTransform) -> (Arc<RenderImage>, u32, u32) {
        if transform.is_identity() {
            return (self.render_image.clone(), self.info.width, self.info.height);
        }

        let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(self.rgba_frames.len());
        let mut out_w = self.info.width;
        let mut out_h = self.info.height;

        for (rgba, delay) in self.rgba_frames.iter() {
            let mut img = DynamicImage::ImageRgba8(rgba.clone());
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
            let mut rgba_out = img.into_rgba8();
            out_w = rgba_out.width();
            out_h = rgba_out.height();
            rgba_to_bgra_in_place(&mut rgba_out);
            frames.push(Frame::from_parts(rgba_out, 0, 0, *delay));
        }

        (Arc::new(RenderImage::new(frames)), out_w, out_h)
    }
}

/// Swap R and B channels in-place because GPUI's `RenderImage` expects BGRA pixel order.
fn rgba_to_bgra_in_place(img: &mut RgbaImage) {
    for pixel in img.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
}

fn build_render_image_from_rgba(rgba_frames: &[(RgbaImage, Delay)]) -> Arc<RenderImage> {
    let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(rgba_frames.len());
    for (rgba, delay) in rgba_frames {
        let mut bgra = rgba.clone();
        rgba_to_bgra_in_place(&mut bgra);
        frames.push(Frame::from_parts(bgra, 0, 0, *delay));
    }
    Arc::new(RenderImage::new(frames))
}

/// Decode an image file (including animated GIFs and EXIF-oriented JPEGs/WebPs/TIFFs).
pub fn decode_image_file(path: &Path) -> Result<DecodedImage> {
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
                let raw_frames = decoder.into_frames().collect_frames();
                if let Ok(gif_frames) = raw_frames {
                    if !gif_frames.is_empty() {
                        let first_buf = gif_frames[0].buffer();
                        let width = first_buf.width();
                        let height = first_buf.height();
                        let frame_count = gif_frames.len();

                        let rgba_frames: Vec<(RgbaImage, Delay)> = gif_frames
                            .into_iter()
                            .map(|f| {
                                let delay = f.delay();
                                let delay = if delay.numer_denom_ms().0 == 0 {
                                    Delay::from_numer_denom_ms(100, 1)
                                } else {
                                    delay
                                };
                                (f.into_buffer(), delay)
                            })
                            .collect();

                        let render_image = build_render_image_from_rgba(&rgba_frames);
                        return Ok(DecodedImage {
                            info: ImageInfo {
                                width,
                                height,
                                format_name,
                                color_type: "RGBA8 (Animated)".to_string(),
                                frame_count,
                            },
                            rgba_frames: Arc::new(rgba_frames),
                            render_image,
                        });
                    }
                }
            }
        }
    }

    // Standard static image path with EXIF orientation support
    let mut decoder = reader
        .into_decoder()
        .with_context(|| format!("Failed to create decoder for {}", path.display()))?;
    let color_type = format!("{:?}", decoder.color_type());
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);

    let mut dyn_img = DynamicImage::from_decoder(decoder)
        .with_context(|| format!("Failed to decode {}", path.display()))?;
    dyn_img.apply_orientation(orientation);

    let rgba = dyn_img.into_rgba8();
    let width = rgba.width();
    let height = rgba.height();
    let rgba_frames = vec![(rgba, Delay::from_numer_denom_ms(100, 1))];
    let render_image = build_render_image_from_rgba(&rgba_frames);

    Ok(DecodedImage {
        info: ImageInfo {
            width,
            height,
            format_name,
            color_type,
            frame_count: 1,
        },
        rgba_frames: Arc::new(rgba_frames),
        render_image,
    })
}

/// Decode a lightweight thumbnail for the bottom gallery strip.
pub fn decode_thumbnail(path: &Path, max_w: u32, max_h: u32) -> Result<Arc<RenderImage>> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut dyn_img = DynamicImage::from_decoder(decoder)?;
    dyn_img.apply_orientation(orientation);

    let thumb = dyn_img.resize(max_w, max_h, FilterType::Triangle);
    let mut bgra = thumb.into_rgba8();
    rgba_to_bgra_in_place(&mut bgra);
    let mut frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(1);
    frames.push(Frame::from_parts(
        bgra,
        0,
        0,
        Delay::from_numer_denom_ms(100, 1),
    ));
    Ok(Arc::new(RenderImage::new(frames)))
}

/// Simple bounded LRU cache for decoded images.
pub struct ImageLruCache {
    capacity: usize,
    entries: HashMap<PathBuf, DecodedImage>,
    order: VecDeque<PathBuf>,
}

impl ImageLruCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn get(&mut self, path: &Path) -> Option<DecodedImage> {
        if let Some(img) = self.entries.get(path).cloned() {
            if let Some(pos) = self.order.iter().position(|p| p == path) {
                self.order.remove(pos);
                self.order.push_back(path.to_path_buf());
            }
            Some(img)
        } else {
            None
        }
    }

    pub fn insert(&mut self, path: PathBuf, image: DecodedImage) {
        if self.entries.contains_key(&path) {
            if let Some(pos) = self.order.iter().position(|p| p == &path) {
                self.order.remove(pos);
            }
            self.order.push_back(path.clone());
            self.entries.insert(path, image);
            return;
        }
        if self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(path.clone());
        self.entries.insert(path, image);
    }

    pub fn remove(&mut self, path: &Path) {
        self.entries.remove(path);
        if let Some(pos) = self.order.iter().position(|p| p == path) {
            self.order.remove(pos);
        }
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}
