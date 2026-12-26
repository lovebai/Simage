//! Batch format conversion and SIMD-accelerated resize export.

use crate::image_loader::{
    ImageTransform, decode_image_file, save_rgba_to_path, simd_resize_rgba,
};
use anyhow::Result;
use image::codecs::jpeg::JpegEncoder;
use image::{RgbImage, RgbaImage};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExportScope {
    #[default]
    Current,
    AllInFolder,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExportFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
    Bmp,
    Tiff,
    Ico,
    Qoi,
    Tga,
}

impl ExportFormat {
    pub const ALL: &'static [Self] = &[
        Self::Png,
        Self::Jpeg,
        Self::Webp,
        Self::Bmp,
        Self::Tiff,
        Self::Ico,
        Self::Qoi,
        Self::Tga,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Ico => "ICO",
            Self::Qoi => "QOI",
            Self::Tga => "TGA",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Ico => "ico",
            Self::Qoi => "qoi",
            Self::Tga => "tga",
        }
    }

    pub const fn supports_quality(self) -> bool {
        matches!(self, Self::Jpeg)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ResizePreset {
    #[default]
    Original,
    Percent(u32),
    MaxEdge(u32),
}

impl ResizePreset {
    pub const ALL: &'static [Self] = &[
        Self::Original,
        Self::Percent(75),
        Self::Percent(50),
        Self::Percent(25),
        Self::MaxEdge(3840),
        Self::MaxEdge(1920),
        Self::MaxEdge(1080),
    ];

    pub const fn label(self, zh: bool) -> &'static str {
        match self {
            Self::Original => {
                if zh {
                    "原尺寸"
                } else {
                    "Original"
                }
            }
            Self::Percent(75) => "75%",
            Self::Percent(50) => "50%",
            Self::Percent(25) => "25%",
            Self::MaxEdge(3840) => "≤3840",
            Self::MaxEdge(1920) => "≤1920",
            Self::MaxEdge(1080) => "≤1080",
            Self::Percent(_) => "%",
            Self::MaxEdge(_) => "Max",
        }
    }

    pub fn target_dimensions(self, src_w: u32, src_h: u32) -> (u32, u32) {
        let w = src_w.max(1);
        let h = src_h.max(1);
        match self {
            Self::Original => (w, h),
            Self::Percent(pct) => {
                let s = (pct.clamp(1, 200) as f64) / 100.0;
                (
                    ((w as f64 * s).round() as u32).max(1),
                    ((h as f64 * s).round() as u32).max(1),
                )
            }
            Self::MaxEdge(limit) => {
                let lim = limit.max(1);
                let longest = w.max(h);
                if longest <= lim {
                    return (w, h);
                }
                let s = lim as f64 / longest as f64;
                (
                    ((w as f64 * s).round() as u32).max(1),
                    ((h as f64 * s).round() as u32).max(1),
                )
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct BatchExportOptions {
    pub scope: ExportScope,
    pub format: ExportFormat,
    pub jpeg_quality: u8,
    pub resize: ResizePreset,
    pub output_dir: Option<PathBuf>,
}

impl Default for BatchExportOptions {
    fn default() -> Self {
        Self {
            scope: ExportScope::Current,
            format: ExportFormat::Png,
            jpeg_quality: 90,
            resize: ResizePreset::Original,
            output_dir: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BatchExportReport {
    pub succeeded: usize,
    pub failed: usize,
}

/// Produce a non-clobbering destination path inside `dir` (appends `_1`, `_2`, ... if needed).
pub fn unique_non_clobber_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{}.{}", stem, ext));
    if !first.exists() {
        return first;
    }
    for i in 1u32..10_000 {
        let candidate = dir.join(format!("{}_{}.{}", stem, i, ext));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{}_{}.{}", stem, std::process::id(), ext))
}

fn save_jpeg_with_quality(rgba: &RgbaImage, dest: &Path, quality: u8) -> Result<()> {
    let (w, h) = rgba.dimensions();
    let mut rgb = Vec::with_capacity((w as usize).saturating_mul(h as usize).saturating_mul(3));
    for px in rgba.as_raw().chunks_exact(4) {
        let a = px[3] as u32;
        if a == 255 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        } else {
            let inv = 255 - a;
            rgb.push(((px[0] as u32 * a + 255 * inv) / 255) as u8);
            rgb.push(((px[1] as u32 * a + 255 * inv) / 255) as u8);
            rgb.push(((px[2] as u32 * a + 255 * inv) / 255) as u8);
        }
    }
    let rgb_img = RgbImage::from_raw(w, h, rgb)
        .ok_or_else(|| anyhow::anyhow!("RGB buffer size mismatch"))?;

    let tmp_path = dest.with_extension(format!("jpg.tmp_{}", std::process::id()));
    let write_res = (|| -> Result<()> {
        let file = File::create(&tmp_path)?;
        let mut writer = BufWriter::new(file);
        let mut enc = JpegEncoder::new_with_quality(&mut writer, quality.clamp(1, 100));
        enc.encode_image(&rgb_img)?;
        std::io::Write::flush(&mut writer)?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp_path, dest) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    Ok(())
}

/// Convert and optionally resize every file in `files` according to `opts`.
pub fn run_batch_export(files: &[PathBuf], opts: &BatchExportOptions) -> BatchExportReport {
    let mut report = BatchExportReport::default();
    if let Some(ref out_dir) = opts.output_dir {
        let _ = std::fs::create_dir_all(out_dir);
    }

    for src in files {
        let res = (|| -> Result<()> {
            let decoded = decode_image_file(src)?;
            let mut rgba = decoded
                .transformed_first_rgba(ImageTransform::default())
                .ok_or_else(|| anyhow::anyhow!("Empty image"))?;
            let (tw, th) = opts.resize.target_dimensions(rgba.width(), rgba.height());
            if tw != rgba.width() || th != rgba.height() {
                rgba = simd_resize_rgba(&rgba, tw, th);
            }
            let target_dir = opts
                .output_dir
                .as_deref()
                .or_else(|| src.parent())
                .unwrap_or_else(|| Path::new("."));
            let stem = src
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("image");
            let dest = unique_non_clobber_path(target_dir, stem, opts.format.extension());
            if opts.format == ExportFormat::Jpeg {
                save_jpeg_with_quality(&rgba, &dest, opts.jpeg_quality)
            } else {
                save_rgba_to_path(&rgba, &dest)
            }
        })();

        if res.is_ok() {
            report.succeeded += 1;
        } else {
            report.failed += 1;
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resize_preset_dimensions() {
        assert_eq!(ResizePreset::Original.target_dimensions(4000, 2000), (4000, 2000));
        assert_eq!(ResizePreset::Percent(50).target_dimensions(4000, 2000), (2000, 1000));
        assert_eq!(ResizePreset::MaxEdge(1920).target_dimensions(3840, 2160), (1920, 1080));
        // Never upscales MaxEdge
        assert_eq!(ResizePreset::MaxEdge(1920).target_dimensions(800, 600), (800, 600));
    }

    #[test]
    fn test_batch_export_non_clobber_and_resize() {
        let dir = std::env::temp_dir().join(format!("simage_batch_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let src = dir.join("sample.png");
        let img = RgbaImage::from_pixel(400, 200, image::Rgba([20, 120, 220, 255]));
        save_rgba_to_path(&img, &src).unwrap();

        let opts = BatchExportOptions {
            scope: ExportScope::Current,
            format: ExportFormat::Jpeg,
            jpeg_quality: 85,
            resize: ResizePreset::Percent(50),
            output_dir: Some(dir.clone()),
        };

        let r1 = run_batch_export(&[src.clone()], &opts);
        assert_eq!(r1.succeeded, 1);
        assert_eq!(r1.failed, 0);
        let out1 = dir.join("sample.jpg");
        assert!(out1.is_file());
        let d1 = decode_image_file(&out1).unwrap();
        assert_eq!((d1.info.width, d1.info.height), (200, 100));

        // Second run must NOT overwrite sample.jpg; should create sample_1.jpg
        let r2 = run_batch_export(&[src], &opts);
        assert_eq!(r2.succeeded, 1);
        assert!(dir.join("sample_1.jpg").is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
