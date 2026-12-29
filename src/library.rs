use anyhow::Result;
use chrono::{DateTime, Local};
use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortBy {
    #[default]
    Name,
    Modified,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortOrder {
    #[default]
    Asc,
    Desc,
}

const MAX_DECOMPRESSED_TEXT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct GpsInfo {
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_m: Option<f64>,
}

impl GpsInfo {
    pub fn formatted_coords(&self) -> String {
        let lat_dir = if self.latitude >= 0.0 { 'N' } else { 'S' };
        let lon_dir = if self.longitude >= 0.0 { 'E' } else { 'W' };
        let base = format!(
            "{:.5}° {}, {:.5}° {}",
            self.latitude.abs(),
            lat_dir,
            self.longitude.abs(),
            lon_dir
        );
        if let Some(alt) = self.altitude_m {
            format!("{} ({:.1}m)", base, alt)
        } else {
            base
        }
    }

    pub fn map_url(&self) -> String {
        format!(
            "https://www.openstreetmap.org/?mlat={:.6}&mlon={:.6}#map=16/{:.6}/{:.6}",
            self.latitude, self.longitude, self.latitude, self.longitude
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiMetadata {
    pub source: String,
    pub prompt: Option<String>,
    pub negative_prompt: Option<String>,
    pub params: Option<String>,
}

impl AiMetadata {
    pub fn full_copy_text(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ref p) = self.prompt {
            parts.push(p.clone());
        }
        if let Some(ref neg) = self.negative_prompt {
            parts.push(format!("Negative prompt: {}", neg));
        }
        if let Some(ref params) = self.params {
            parts.push(params.clone());
        }
        parts.join("\n")
    }
}

#[derive(Debug, Clone, Default)]
pub struct ExifInfo {
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub focal_length: Option<String>,
    pub aperture: Option<String>,
    pub shutter_speed: Option<String>,
    pub iso: Option<String>,
    pub date_taken: Option<String>,
    pub gps: Option<GpsInfo>,
    pub ai: Option<AiMetadata>,
}

impl ExifInfo {
    pub fn is_empty(&self) -> bool {
        self.camera.is_none()
            && self.lens.is_none()
            && self.focal_length.is_none()
            && self.aperture.is_none()
            && self.shutter_speed.is_none()
            && self.iso.is_none()
            && self.date_taken.is_none()
            && self.gps.is_none()
            && self.ai.is_none()
    }
}

pub fn read_exif_info(path: &Path) -> Option<ExifInfo> {
    let mut info = ExifInfo::default();

    if let Ok(file) = fs::File::open(path) {
        let mut reader = BufReader::new(file);
        if let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) {
            let field_str = |tag: exif::Tag| -> Option<String> {
                exif.get_field(tag, exif::In::PRIMARY)
                    .map(|f| f.display_value().with_unit(&exif).to_string())
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .filter(|s| !s.is_empty())
            };

            let make = field_str(exif::Tag::Make);
            let model = field_str(exif::Tag::Model);
            info.camera = match (make, model) {
                (Some(mk), Some(md)) => {
                    if md.to_ascii_lowercase().starts_with(&mk.to_ascii_lowercase()) {
                        Some(md)
                    } else {
                        Some(format!("{} {}", mk, md))
                    }
                }
                (None, Some(md)) => Some(md),
                (Some(mk), None) => Some(mk),
                (None, None) => None,
            };

            info.lens = field_str(exif::Tag::LensModel);
            info.focal_length = field_str(exif::Tag::FocalLength);
            info.aperture = field_str(exif::Tag::FNumber);
            info.shutter_speed = field_str(exif::Tag::ExposureTime);
            info.iso = field_str(exif::Tag::PhotographicSensitivity).map(|v| format!("ISO {}", v));
            info.date_taken =
                field_str(exif::Tag::DateTimeOriginal).or_else(|| field_str(exif::Tag::DateTime));
            info.gps = extract_gps(&exif);
            let exif_software = field_str(exif::Tag::Software);
            info.ai = extract_exif_ai_metadata(&exif, exif_software.as_deref());
        }
    }

    // Parse PNG tEXt / zTXt / iTXt or XMP AI metadata (capped to files <= 64 MiB for safety)
    if info.ai.is_none() {
        let file_len = fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
        if file_len <= 64 * 1024 * 1024 {
            if let Ok(bytes) = fs::read(path) {
                if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    info.ai = parse_png_ai_metadata(&bytes);
                }
                if info.ai.is_none() {
                    info.ai = parse_xmp_ai_metadata(&bytes);
                }
            }
        }
    }

    if info.is_empty() { None } else { Some(info) }
}

fn extract_gps(exif: &exif::Exif) -> Option<GpsInfo> {
    let exif_rationals = |tag: exif::Tag| -> Option<[f64; 3]> {
        let field = exif.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Rational(ref list) = field.value else {
            return None;
        };
        if list.len() < 3 {
            return None;
        }
        let mut out = [0.0f64; 3];
        for (dst, r) in out.iter_mut().zip(list.iter().take(3)) {
            if r.denom == 0 {
                return None;
            }
            *dst = f64::from(r.num) / f64::from(r.denom);
        }
        Some(out)
    };

    let field_text = |tag: exif::Tag| -> String {
        exif.get_field(tag, exif::In::PRIMARY)
            .map(|f| f.display_value().to_string().trim().trim_matches('"').to_string())
            .unwrap_or_default()
    };

    let lat_dms = exif_rationals(exif::Tag::GPSLatitude)?;
    let lon_dms = exif_rationals(exif::Tag::GPSLongitude)?;
    let mut lat = lat_dms[0] + lat_dms[1] / 60.0 + lat_dms[2] / 3600.0;
    let mut lon = lon_dms[0] + lon_dms[1] / 60.0 + lon_dms[2] / 3600.0;

    if field_text(exif::Tag::GPSLatitudeRef).to_ascii_uppercase().starts_with('S') {
        lat = -lat;
    }
    if field_text(exif::Tag::GPSLongitudeRef).to_ascii_uppercase().starts_with('W') {
        lon = -lon;
    }
    if !lat.is_finite() || !lon.is_finite() || lat.abs() > 90.0 || lon.abs() > 180.0 {
        return None;
    }

    let altitude_m = exif
        .get_field(exif::Tag::GPSAltitude, exif::In::PRIMARY)
        .and_then(|f| match &f.value {
            exif::Value::Rational(v) => v.first().and_then(|r| {
                if r.denom == 0 {
                    None
                } else {
                    Some(f64::from(r.num) / f64::from(r.denom))
                }
            }),
            _ => None,
        })
        .map(|alt| {
            let below = exif
                .get_field(exif::Tag::GPSAltitudeRef, exif::In::PRIMARY)
                .and_then(|f| match &f.value {
                    exif::Value::Byte(v) => v.first().copied(),
                    _ => f.value.get_uint(0).map(|x| x as u8),
                })
                .is_some_and(|r| r == 1);
            if below { -alt } else { alt }
        });

    Some(GpsInfo {
        latitude: lat,
        longitude: lon,
        altitude_m,
    })
}

fn inflate_zlib_capped(compressed: &[u8]) -> Option<Vec<u8>> {
    let decoder = ZlibDecoder::new(compressed);
    let mut out = Vec::new();
    decoder
        .take(MAX_DECOMPRESSED_TEXT_BYTES)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

pub fn parse_png_ai_metadata(bytes: &[u8]) -> Option<AiMetadata> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 8 || &bytes[..8] != PNG_SIG {
        return None;
    }

    let mut texts: Vec<(String, String)> = Vec::new();
    let mut pos = 8usize;
    while pos.saturating_add(12) <= bytes.len() {
        let len =
            u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize;
        let chunk_type = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len)?;
        let next_pos = data_end.checked_add(4)?;
        if next_pos > bytes.len() {
            break;
        }
        let data = &bytes[data_start..data_end];
        if chunk_type == b"tEXt" {
            if let Some(nul) = data.iter().position(|&b| b == 0) {
                let kw = String::from_utf8_lossy(&data[..nul]).into_owned();
                let txt = String::from_utf8_lossy(&data[nul + 1..]).trim().to_owned();
                if !kw.is_empty() && !txt.is_empty() {
                    texts.push((kw, txt));
                }
            }
        } else if chunk_type == b"zTXt" {
            if let Some(nul) = data.iter().position(|&b| b == 0) {
                let kw = String::from_utf8_lossy(&data[..nul]).into_owned();
                if let Some(rest) = data.get(nul + 1..) {
                    if rest.first() == Some(&0) {
                        if let Some(inflated) = rest.get(1..).and_then(inflate_zlib_capped) {
                            let txt = String::from_utf8_lossy(&inflated).trim().to_owned();
                            if !kw.is_empty() && !txt.is_empty() {
                                texts.push((kw, txt));
                            }
                        }
                    }
                }
            }
        } else if chunk_type == b"iTXt" {
            if let Some(kw_end) = data.iter().position(|&b| b == 0) {
                let kw = String::from_utf8_lossy(&data[..kw_end]).into_owned();
                if let Some(rest) = data.get(kw_end + 1..) {
                    if rest.len() >= 2 {
                        let comp_flag = rest[0];
                        let comp_method = rest[1];
                        if let Some(after_flags) = rest.get(2..) {
                            if let Some(lang_end) = after_flags.iter().position(|&b| b == 0) {
                                if let Some(after_lang) = after_flags.get(lang_end + 1..) {
                                    if let Some(trans_end) = after_lang.iter().position(|&b| b == 0) {
                                        if let Some(text_bytes) = after_lang.get(trans_end + 1..) {
                                            let decoded = if comp_flag == 1 && comp_method == 0 {
                                                inflate_zlib_capped(text_bytes)
                                            } else if comp_flag == 0 {
                                                Some(text_bytes.to_vec())
                                            } else {
                                                None
                                            };
                                            if let Some(buf) = decoded {
                                                let txt = String::from_utf8_lossy(&buf).trim().to_owned();
                                                if !kw.is_empty() && !txt.is_empty() {
                                                    texts.push((kw, txt));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else if chunk_type == b"IEND" {
            break;
        }
        pos = next_pos;
    }

    interpret_ai_texts(&texts)
}

fn decode_exif_user_comment(value: &exif::Value) -> Option<String> {
    let bytes = match value {
        exif::Value::Undefined(b, _) | exif::Value::Byte(b) => b.as_slice(),
        exif::Value::Ascii(list) => list.first()?.as_slice(),
        _ => return None,
    };
    if bytes.len() < 8 {
        let s = String::from_utf8_lossy(bytes).trim().to_owned();
        return (!s.is_empty()).then_some(s);
    }
    let text = if bytes.starts_with(b"UNICODE\0") {
        let payload = &bytes[8..];
        let mut units = Vec::with_capacity(payload.len() / 2);
        // Detect UTF-16BE vs UTF-16LE heuristic
        let be_zeros = payload.chunks_exact(2).take(16).filter(|c| c[0] == 0).count();
        let le_zeros = payload.chunks_exact(2).take(16).filter(|c| c[1] == 0).count();
        for c in payload.chunks_exact(2) {
            let u = if be_zeros >= le_zeros {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            };
            if u != 0 {
                units.push(u);
            }
        }
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(b"ASCII\0\0\0") {
        String::from_utf8_lossy(&bytes[8..]).into_owned()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    let trimmed = text.trim_matches(['\0', ' ', '\r', '\n']).to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn extract_exif_ai_metadata(exif: &exif::Exif, software: Option<&str>) -> Option<AiMetadata> {
    let mut texts = Vec::new();
    if let Some(sw) = software {
        texts.push(("Software".to_owned(), sw.to_owned()));
    }
    if let Some(field) = exif.get_field(exif::Tag::UserComment, exif::In::PRIMARY) {
        if let Some(comment) = decode_exif_user_comment(&field.value) {
            texts.push(("UserComment".to_owned(), comment));
        }
    }
    if let Some(field) = exif.get_field(exif::Tag::ImageDescription, exif::In::PRIMARY) {
        let desc = field.display_value().to_string().trim().trim_matches('"').to_owned();
        if !desc.is_empty() {
            texts.push(("Description".to_owned(), desc));
        }
    }
    interpret_ai_texts(&texts)
}

fn parse_xmp_ai_metadata(bytes: &[u8]) -> Option<AiMetadata> {
    let start_marker = b"<dc:description>";
    let end_marker = b"</dc:description>";
    let start = bytes.windows(start_marker.len()).position(|w| w == start_marker)?;
    let rest = &bytes[start + start_marker.len()..];
    let end = rest.windows(end_marker.len()).position(|w| w == end_marker)?;
    let snippet = String::from_utf8_lossy(&rest[..end]);
    let li_start = snippet.find("<rdf:li")?;
    let content_start = snippet[li_start..].find('>')? + li_start + 1;
    let content_end = snippet[content_start..].find("</rdf:li>")? + content_start;
    let desc = snippet[content_start..content_end]
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_owned();
    if desc.is_empty() {
        return None;
    }
    interpret_ai_texts(&[("Description".to_owned(), desc)])
}

fn parse_a1111_parameters(raw: &str, source: &str) -> Option<AiMetadata> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let has_sd_markers = text.contains("Steps:")
        || text.contains("Negative prompt:")
        || text.contains("Sampler:")
        || text.contains("CFG scale:");
    if !has_sd_markers {
        return None;
    }

    let (before_neg, after_neg) = if let Some(idx) = text.find("Negative prompt:") {
        (text[..idx].trim(), Some(text[idx + "Negative prompt:".len()..].trim()))
    } else {
        (text, None)
    };

    let split_params = |s: &str| -> (Option<String>, Option<String>) {
        if let Some(idx) = s.find("\nSteps:") {
            let head = s[..idx].trim();
            let tail = s[idx + 1..].trim();
            (
                (!head.is_empty()).then(|| head.to_owned()),
                (!tail.is_empty()).then(|| tail.to_owned()),
            )
        } else if s.starts_with("Steps:") {
            (None, Some(s.to_owned()))
        } else {
            ((!s.is_empty()).then(|| s.to_owned()), None)
        }
    };

    let (prompt, negative_prompt, params) = if let Some(neg_and_params) = after_neg {
        let (neg, params) = split_params(neg_and_params);
        (
            (!before_neg.is_empty()).then(|| before_neg.to_owned()),
            neg,
            params,
        )
    } else {
        let (p, params) = split_params(before_neg);
        (p, None, params)
    };

    Some(AiMetadata {
        source: source.to_owned(),
        prompt,
        negative_prompt,
        params,
    })
}

fn parse_comfyui_prompt_json(raw: &str) -> Option<AiMetadata> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let obj = val.as_object()?;
    let mut prompts: Vec<String> = Vec::new();
    let mut sampler_parts: Vec<String> = Vec::new();

    for node in obj.values() {
        let class_type = node.get("class_type").and_then(|v| v.as_str()).unwrap_or("");
        let Some(inputs) = node.get("inputs").and_then(|v| v.as_object()) else {
            continue;
        };
        if class_type.contains("CLIPTextEncode") {
            if let Some(txt) = inputs.get("text").and_then(|v| v.as_str()) {
                let t = txt.trim();
                if !t.is_empty() && !prompts.iter().any(|p| p == t) {
                    prompts.push(t.to_owned());
                }
            }
        } else if class_type.contains("KSampler") {
            for (k, label) in [
                ("steps", "Steps"),
                ("cfg", "CFG"),
                ("sampler_name", "Sampler"),
                ("scheduler", "Scheduler"),
                ("seed", "Seed"),
            ] {
                if let Some(v) = inputs.get(k) {
                    if !v.is_array() {
                        let s = v.to_string().trim_matches('"').to_owned();
                        sampler_parts.push(format!("{}: {}", label, s));
                    }
                }
            }
        } else if class_type.contains("CheckpointLoader") {
            if let Some(ckpt) = inputs.get("ckpt_name").and_then(|v| v.as_str()) {
                sampler_parts.push(format!("Model: {}", ckpt));
            }
        }
    }

    if prompts.is_empty() && sampler_parts.is_empty() {
        return None;
    }

    let prompt = prompts.first().cloned();
    let negative_prompt = prompts.get(1).cloned();
    let params = (!sampler_parts.is_empty()).then(|| sampler_parts.join(", "));
    Some(AiMetadata {
        source: "ComfyUI".to_owned(),
        prompt,
        negative_prompt,
        params,
    })
}

fn interpret_ai_texts(texts: &[(String, String)]) -> Option<AiMetadata> {
    let find_ci = |key: &str| -> Option<&str> {
        texts
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    };

    // 1. Stable Diffusion / A1111 / Forge `parameters` or `UserComment`
    if let Some(params) = find_ci("parameters").or_else(|| find_ci("UserComment")) {
        if let Some(ai) = parse_a1111_parameters(params, "Stable Diffusion") {
            return Some(ai);
        }
    }

    // 2. ComfyUI `prompt` JSON
    if let Some(comfy) = find_ci("prompt") {
        if let Some(ai) = parse_comfyui_prompt_json(comfy) {
            return Some(ai);
        }
    }

    // 3. NovelAI (`Software: NovelAI`, `Description`, `Comment`)
    if find_ci("Software").is_some_and(|s| s.to_ascii_lowercase().contains("novelai")) {
        let prompt = find_ci("Description").map(|s| s.to_owned());
        let mut neg = None;
        let mut param_parts = Vec::new();
        if let Some(comment) = find_ci("Comment") {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(comment) {
                if let Some(uc) = v.get("uc").and_then(|x| x.as_str()) {
                    if !uc.trim().is_empty() {
                        neg = Some(uc.trim().to_owned());
                    }
                }
                for (k, label) in [
                    ("steps", "Steps"),
                    ("sampler", "Sampler"),
                    ("scale", "CFG"),
                    ("seed", "Seed"),
                ] {
                    if let Some(x) = v.get(k) {
                        param_parts.push(format!("{}: {}", label, x.to_string().trim_matches('"')));
                    }
                }
            }
        }
        return Some(AiMetadata {
            source: "NovelAI".to_owned(),
            prompt,
            negative_prompt: neg,
            params: (!param_parts.is_empty()).then(|| param_parts.join(", ")),
        });
    }

    // 4. Midjourney (`Description` containing `--ar` / `--v` / `Job ID:`)
    if let Some(desc) = find_ci("Description") {
        if desc.contains("Job ID:") || desc.contains("--v ") || desc.contains("--ar ") {
            return Some(AiMetadata {
                source: "Midjourney".to_owned(),
                prompt: Some(desc.to_owned()),
                negative_prompt: None,
                params: None,
            });
        }
    }

    None
}

/// Supported image file extensions (lowercase).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    // Standard & modern raster
    "png", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "bmp", "dib", "ico", "tif", "tiff",
    "tga", "qoi", "pbm", "pgm", "ppm", "pam", "pnm", "hdr", "exr", "ff",
    // Vector
    "svg", "svgz",
    // Next-gen compressed (Built-in / WIC / CLI fallback)
    "avif", "jxl", "heic", "heif", "hif", "jxr",
    // Camera RAW (rawloader + WIC fallback)
    "dng", "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2", "pef", "raf", "srw",
    "3fr", "rwl", "mrw", "erf", "kdc", "dcr", "iiq", "mos", "mef", "x3f",
];

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            SUPPORTED_EXTENSIONS
                .iter()
                .any(|s| s.eq_ignore_ascii_case(ext))
        })
        .unwrap_or(false)
}

/// Strip Windows verbatim `\\?\` prefix so paths display and copy cleanly.
pub fn clean_display_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.into_owned()
    }
}

#[derive(Debug, Clone)]
pub struct FileMetadataInfo {
    pub file_name: String,
    pub folder_path: String,
    #[allow(dead_code)]
    pub full_path: String,
    pub file_size_bytes: u64,
    pub modified_str: String,
    #[allow(dead_code)]
    pub extension: String,
}

impl FileMetadataInfo {
    pub fn from_path(path: &Path) -> Self {
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_string();
        let full_path = clean_display_path(path);
        let folder_path = path
            .parent()
            .map(clean_display_path)
            .unwrap_or_else(|| "-".to_string());
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_uppercase();

        let (file_size_bytes, modified_str) = match fs::metadata(path) {
            Ok(meta) => {
                let modified = meta
                    .modified()
                    .ok()
                    .map(|t| {
                        let dt: DateTime<Local> = t.into();
                        dt.format("%Y-%m-%d %H:%M:%S").to_string()
                    })
                    .unwrap_or_else(|| "-".to_string());
                (meta.len(), modified)
            }
            Err(_) => (0, "-".to_string()),
        };

        Self {
            file_name,
            folder_path,
            full_path,
            file_size_bytes,
            modified_str,
            extension,
        }
    }
}

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// Returns `true` if `path` has the OS hidden attribute (Windows `FILE_ATTRIBUTE_HIDDEN`)
/// or follows the Unix dot-file convention on non-Windows platforms.
pub fn is_hidden_path(path: &Path, meta: Option<&fs::Metadata>) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        if let Some(m) = meta {
            return (m.file_attributes() & FILE_ATTRIBUTE_HIDDEN) != 0;
        }
        fs::metadata(path)
            .map(|m| (m.file_attributes() & FILE_ATTRIBUTE_HIDDEN) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = meta;
        path.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|name| name.starts_with('.') && name != "." && name != "..")
    }
}

#[derive(Debug, Default, Clone)]
pub struct ImageLibrary {
    pub files: Vec<PathBuf>,
    pub current_index: Option<usize>,
    pub current_dir: Option<PathBuf>,
    pub sort_by: SortBy,
    pub sort_order: SortOrder,
    pub ignore_hidden_files: bool,
}

impl ImageLibrary {
    pub fn new(sort_by: SortBy, sort_order: SortOrder, ignore_hidden_files: bool) -> Self {
        Self {
            sort_by,
            sort_order,
            ignore_hidden_files,
            ..Default::default()
        }
    }

    pub fn set_sort(&mut self, sort_by: SortBy, sort_order: SortOrder) {
        let current = self.current_path().cloned();
        self.sort_by = sort_by;
        self.sort_order = sort_order;
        self.sort_files();
        if let Some(cur) = current {
            self.current_index = self.files.iter().position(|p| p == &cur).or(self.current_index);
        }
    }

    fn sort_files(&mut self) {
        let sort_by = self.sort_by;
        let desc = self.sort_order == SortOrder::Desc;

        // Pre-fetch metadata once for O(n) metadata syscalls during sort
        let mut keyed: Vec<(PathBuf, SystemTime, u64)> = self
            .files
            .drain(..)
            .map(|p| {
                let (mtime, size) = match sort_by {
                    SortBy::Name => (SystemTime::UNIX_EPOCH, 0),
                    _ => fs::metadata(&p)
                        .map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()))
                        .unwrap_or((SystemTime::UNIX_EPOCH, 0)),
                };
                (p, mtime, size)
            })
            .collect();

        keyed.sort_by(|a, b| {
            let ord = match sort_by {
                SortBy::Name => {
                    let an = a.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    let bn = b.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    natord::compare_ignore_case(an, bn)
                }
                SortBy::Modified => a.1.cmp(&b.1).then_with(|| {
                    let an = a.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    let bn = b.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    natord::compare_ignore_case(an, bn)
                }),
                SortBy::Size => a.2.cmp(&b.2).then_with(|| {
                    let an = a.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    let bn = b.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    natord::compare_ignore_case(an, bn)
                }),
            };
            if desc { ord.reverse() } else { ord }
        });

        self.files = keyed.into_iter().map(|(p, _, _)| p).collect();
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn current_path(&self) -> Option<&PathBuf> {
        self.current_index.and_then(|idx| self.files.get(idx))
    }

    /// Open a single file or a directory, scanning all sibling images with natural sorting.
    pub fn open_path(&mut self, path: &Path) -> Option<PathBuf> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if canonical.is_dir() {
            if self.ignore_hidden_files && is_hidden_path(&canonical, None) {
                return None;
            }
            self.scan_directory(&canonical, None)
        } else if canonical.is_file() {
            if !is_supported_image(&canonical) {
                return None;
            }
            if self.ignore_hidden_files && is_hidden_path(&canonical, None) {
                return None;
            }
            let dir = canonical.parent()?.to_path_buf();
            if self.ignore_hidden_files && is_hidden_path(&dir, None) {
                return None;
            }
            self.scan_directory(&dir, Some(&canonical))
        } else {
            None
        }
    }

    /// Re-scan the currently opened directory (e.g. after toggling `ignore_hidden_files`),
    /// preserving the active image when still visible or clearing the library if nothing remains.
    pub fn rescan_current_dir(&mut self) -> Option<PathBuf> {
        let dir = self.current_dir.clone()?;
        let prev_current = self.current_path().cloned();
        if self.ignore_hidden_files && is_hidden_path(&dir, None) {
            self.files.clear();
            self.current_index = None;
            return None;
        }
        if let Some(target) = self.scan_directory(&dir, prev_current.as_deref()) {
            Some(target)
        } else {
            self.files.clear();
            self.current_index = None;
            None
        }
    }

    fn scan_directory(&mut self, dir: &Path, target_file: Option<&Path>) -> Option<PathBuf> {
        if self.ignore_hidden_files && is_hidden_path(dir, None) {
            return None;
        }
        let sort_by = self.sort_by;
        let desc = self.sort_order == SortOrder::Desc;
        let ignore_hidden = self.ignore_hidden_files;

        // Collect entries and reuse DirEntry::metadata() (avoids redundant stat syscalls on Windows)
        let mut keyed: Vec<(PathBuf, SystemTime, u64)> = fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok())
            .filter_map(|entry| {
                let path = entry.path();
                if !is_supported_image(&path) {
                    return None;
                }
                let meta = entry.metadata().ok()?;
                if !meta.is_file() {
                    return None;
                }
                if ignore_hidden && is_hidden_path(&path, Some(&meta)) {
                    return None;
                }
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let size = meta.len();
                Some((path, mtime, size))
            })
            .collect();

        keyed.sort_by(|a, b| {
            let ord = match sort_by {
                SortBy::Name => {
                    let an = a.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    let bn = b.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    natord::compare_ignore_case(an, bn)
                }
                SortBy::Modified => a.1.cmp(&b.1).then_with(|| {
                    let an = a.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    let bn = b.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    natord::compare_ignore_case(an, bn)
                }),
                SortBy::Size => a.2.cmp(&b.2).then_with(|| {
                    let an = a.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    let bn = b.0.file_name().and_then(|s| s.to_str()).unwrap_or_default();
                    natord::compare_ignore_case(an, bn)
                }),
            };
            if desc { ord.reverse() } else { ord }
        });

        if keyed.is_empty() {
            return None;
        }

        self.current_dir = Some(dir.to_path_buf());
        self.files = keyed.into_iter().map(|(p, _, _)| p).collect();

        // All entries are in the same directory; match by filename in O(N) without O(N) canonicalize syscalls
        let index = if let Some(target) = target_file {
            let target_name = target.file_name();
            self.files
                .iter()
                .position(|p| match (p.file_name(), target_name) {
                    (Some(a), Some(b)) => {
                        #[cfg(target_os = "windows")]
                        {
                            a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
                        }
                        #[cfg(not(target_os = "windows"))]
                        {
                            a == b
                        }
                    }
                    _ => p == target,
                })
                .unwrap_or(0)
        } else {
            0
        };

        self.current_index = Some(index);
        self.files.get(index).cloned()
    }

    pub fn next(&mut self) -> Option<PathBuf> {
        if self.files.is_empty() {
            return None;
        }
        let idx = self.current_index.unwrap_or(0);
        let next_idx = (idx + 1) % self.files.len();
        self.current_index = Some(next_idx);
        self.files.get(next_idx).cloned()
    }

    pub fn prev(&mut self) -> Option<PathBuf> {
        if self.files.is_empty() {
            return None;
        }
        let idx = self.current_index.unwrap_or(0);
        let prev_idx = if idx == 0 {
            self.files.len() - 1
        } else {
            idx - 1
        };
        self.current_index = Some(prev_idx);
        self.files.get(prev_idx).cloned()
    }

    pub fn first(&mut self) -> Option<PathBuf> {
        if self.files.is_empty() {
            return None;
        }
        self.current_index = Some(0);
        self.files.first().cloned()
    }

    pub fn last(&mut self) -> Option<PathBuf> {
        if self.files.is_empty() {
            return None;
        }
        let last_idx = self.files.len() - 1;
        self.current_index = Some(last_idx);
        self.files.last().cloned()
    }

    pub fn select(&mut self, index: usize) -> Option<PathBuf> {
        if index < self.files.len() {
            self.current_index = Some(index);
            self.files.get(index).cloned()
        } else {
            None
        }
    }

    /// Return the single next image in the given navigation direction (`dir > 0` for next, `dir < 0` for prev).
    pub fn adjacent_in_direction(&self, dir: i8) -> Option<PathBuf> {
        if self.files.len() <= 1 || dir == 0 {
            return None;
        }
        let idx = self.current_index?;
        let target_idx = if dir > 0 {
            (idx + 1) % self.files.len()
        } else if idx == 0 {
            self.files.len() - 1
        } else {
            idx - 1
        };
        if target_idx == idx {
            None
        } else {
            self.files.get(target_idx).cloned()
        }
    }

    /// Move the currently active file to the OS Recycle Bin and advance to the next available file.
    pub fn trash_current(&mut self) -> Result<Option<PathBuf>> {
        let Some(idx) = self.current_index else {
            return Ok(None);
        };
        let path = self.files[idx].clone();
        trash::delete(&path)?;
        self.files.remove(idx);

        if self.files.is_empty() {
            self.current_index = None;
            return Ok(None);
        }

        let next_idx = idx.min(self.files.len() - 1);
        self.current_index = Some(next_idx);
        Ok(self.files.get(next_idx).cloned())
    }
}

/// Reveal the given file in Windows Explorer (or system file manager).
pub fn reveal_in_file_manager(path: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let clean = clean_display_path(path);
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", clean))
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()?;
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(parent) = path.parent() {
            std::process::Command::new("xdg-open").arg(parent).spawn()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{clean_display_path, format_file_size, is_supported_image};
    use std::path::Path;

    #[test]
    fn test_clean_display_path() {
        assert_eq!(
            clean_display_path(Path::new(r"\\?\C:\Users\Test\a.png")),
            r"C:\Users\Test\a.png"
        );
        assert_eq!(
            clean_display_path(Path::new(r"\\?\UNC\server\share\a.png")),
            r"\\server\share\a.png"
        );
        assert_eq!(
            clean_display_path(Path::new(r"C:\Users\Test\a.png")),
            r"C:\Users\Test\a.png"
        );
    }

    #[test]
    fn test_format_file_size() {
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(2048), "2.0 KB");
        assert_eq!(format_file_size(5 * 1024 * 1024), "5.00 MB");
    }

    #[test]
    fn test_is_supported_image() {
        assert!(is_supported_image(Path::new("photo.PNG")));
        assert!(is_supported_image(Path::new("shot.heic")));
        assert!(is_supported_image(Path::new("next.jxl")));
        assert!(is_supported_image(Path::new("raw.CR2")));
        assert!(!is_supported_image(Path::new("notes.txt")));
        assert!(!is_supported_image(Path::new("no_ext")));
    }

    #[test]
    fn test_gps_info_format_and_map_url() {
        let gps = super::GpsInfo {
            latitude: 39.9042,
            longitude: 116.4074,
            altitude_m: Some(43.5),
        };
        assert_eq!(gps.formatted_coords(), "39.90420° N, 116.40740° E (43.5m)");
        assert!(gps.map_url().contains("mlat=39.904200&mlon=116.407400"));
    }

    #[test]
    fn test_parse_png_ai_metadata_sd_and_comfyui() {
        let build_png_text = |kw: &str, text: &str| -> Vec<u8> {
            let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
            let mut data = kw.as_bytes().to_vec();
            data.push(0);
            data.extend_from_slice(text.as_bytes());
            png.extend_from_slice(&(data.len() as u32).to_be_bytes());
            png.extend_from_slice(b"tEXt");
            png.extend_from_slice(&data);
            png.extend_from_slice(&[0u8; 4]); // dummy CRC
            png
        };

        let sd_png = build_png_text(
            "parameters",
            "masterpiece, alpine sunrise\nNegative prompt: blurry, lowres\nSteps: 28, Sampler: Euler a, CFG scale: 7",
        );
        let ai = super::parse_png_ai_metadata(&sd_png).expect("SD metadata parsed");
        assert_eq!(ai.source, "Stable Diffusion");
        assert_eq!(ai.prompt.as_deref(), Some("masterpiece, alpine sunrise"));
        assert_eq!(ai.negative_prompt.as_deref(), Some("blurry, lowres"));
        assert_eq!(
            ai.params.as_deref(),
            Some("Steps: 28, Sampler: Euler a, CFG scale: 7")
        );

        let comfy_json = r#"{"1":{"class_type":"CLIPTextEncode","inputs":{"text":"cyberpunk city"}},"2":{"class_type":"CLIPTextEncode","inputs":{"text":"ugly"}},"3":{"class_type":"KSampler","inputs":{"steps":20,"cfg":6.5,"sampler_name":"euler"}}}"#;
        let comfy_png = build_png_text("prompt", comfy_json);
        let comfy = super::parse_png_ai_metadata(&comfy_png).expect("ComfyUI metadata parsed");
        assert_eq!(comfy.source, "ComfyUI");
        assert!(comfy.prompt.is_some());
        assert!(comfy.params.as_deref().unwrap_or("").contains("Steps: 20"));
    }

    #[test]
    fn test_ignore_hidden_files_and_folders() {
        let base = std::env::temp_dir().join(format!(
            "simage_hidden_filter_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let visible_img = base.join("visible.png");
        let hidden_img = base.join(if cfg!(target_os = "windows") {
            "secret.png"
        } else {
            ".secret.png"
        });
        let hidden_dir = base.join(if cfg!(target_os = "windows") {
            "hidden_folder"
        } else {
            ".hidden_folder"
        });
        let img_in_hidden_dir = hidden_dir.join("inside.png");

        std::fs::create_dir_all(&hidden_dir).unwrap();
        std::fs::write(&visible_img, b"fake").unwrap();
        std::fs::write(&hidden_img, b"fake").unwrap();
        std::fs::write(&img_in_hidden_dir, b"fake").unwrap();

        #[cfg(target_os = "windows")]
        {
            let status1 = std::process::Command::new("attrib")
                .arg("+H")
                .arg(&hidden_img)
                .status()
                .expect("attrib +H hidden file");
            assert!(status1.success());
            let status2 = std::process::Command::new("attrib")
                .arg("+H")
                .arg(&hidden_dir)
                .status()
                .expect("attrib +H hidden dir");
            assert!(status2.success());
        }

        // When ignore_hidden_files is false, both files and hidden folder are accessible
        let mut lib_all = super::ImageLibrary::new(super::SortBy::Name, super::SortOrder::Asc, false);
        assert!(lib_all.open_path(&base).is_some());
        assert_eq!(lib_all.len(), 2);
        assert!(lib_all.open_path(&hidden_dir).is_some());

        // When ignore_hidden_files is true, hidden file & hidden folder are excluded
        let mut lib_filtered = super::ImageLibrary::new(super::SortBy::Name, super::SortOrder::Asc, true);
        let opened = lib_filtered.open_path(&base).expect("visible image opened");
        assert_eq!(opened.file_name().unwrap(), "visible.png");
        assert_eq!(lib_filtered.len(), 1);
        assert!(lib_filtered.open_path(&hidden_img).is_none());
        assert!(lib_filtered.open_path(&hidden_dir).is_none());
        assert!(lib_filtered.open_path(&img_in_hidden_dir).is_none());

        // Rescanning after toggling filter on/off updates the file list
        lib_filtered.ignore_hidden_files = false;
        assert!(lib_filtered.rescan_current_dir().is_some());
        assert_eq!(lib_filtered.len(), 2);

        lib_filtered.ignore_hidden_files = true;
        assert!(lib_filtered.rescan_current_dir().is_some());
        assert_eq!(lib_filtered.len(), 1);

        let _ = std::fs::remove_dir_all(&base);
    }
}
