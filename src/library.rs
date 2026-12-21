use anyhow::Result;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::BufReader;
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

#[derive(Debug, Clone, Default)]
pub struct ExifInfo {
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub focal_length: Option<String>,
    pub aperture: Option<String>,
    pub shutter_speed: Option<String>,
    pub iso: Option<String>,
    pub date_taken: Option<String>,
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
    }
}

pub fn read_exif_info(path: &Path) -> Option<ExifInfo> {
    let file = fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let exif = exif::Reader::new().read_from_container(&mut reader).ok()?;

    let field_str = |tag: exif::Tag| -> Option<String> {
        exif.get_field(tag, exif::In::PRIMARY)
            .map(|f| f.display_value().with_unit(&exif).to_string())
            .map(|s| s.trim().trim_matches('"').to_string())
            .filter(|s| !s.is_empty())
    };

    let make = field_str(exif::Tag::Make);
    let model = field_str(exif::Tag::Model);
    let camera = match (make, model) {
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

    let info = ExifInfo {
        camera,
        lens: field_str(exif::Tag::LensModel),
        focal_length: field_str(exif::Tag::FocalLength),
        aperture: field_str(exif::Tag::FNumber),
        shutter_speed: field_str(exif::Tag::ExposureTime),
        iso: field_str(exif::Tag::PhotographicSensitivity).map(|v| format!("ISO {}", v)),
        date_taken: field_str(exif::Tag::DateTimeOriginal).or_else(|| field_str(exif::Tag::DateTime)),
    };

    if info.is_empty() { None } else { Some(info) }
}

/// Supported image file extensions (lowercase).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    // Standard & modern raster
    "png", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "bmp", "dib", "ico", "tif", "tiff",
    "tga", "qoi", "pbm", "pgm", "ppm", "pam", "pnm", "hdr", "exr", "ff",
    // Vector
    "svg", "svgz",
    // Next-gen compressed (WIC / CLI fallback)
    "avif", "heic", "heif", "hif", "jxr",
    // Camera RAW (rawloader + WIC fallback)
    "dng", "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2", "pef", "raf", "srw",
    "3fr", "rwl", "mrw", "erf", "kdc", "dcr", "iiq", "mos", "mef", "x3f",
];

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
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

#[derive(Debug, Default, Clone)]
pub struct ImageLibrary {
    pub files: Vec<PathBuf>,
    pub current_index: Option<usize>,
    pub current_dir: Option<PathBuf>,
    pub sort_by: SortBy,
    pub sort_order: SortOrder,
}

impl ImageLibrary {
    pub fn new(sort_by: SortBy, sort_order: SortOrder) -> Self {
        Self {
            sort_by,
            sort_order,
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
            self.scan_directory(&canonical, None)
        } else if canonical.is_file() {
            if !is_supported_image(&canonical) {
                return None;
            }
            let dir = canonical.parent()?.to_path_buf();
            self.scan_directory(&dir, Some(&canonical))
        } else {
            None
        }
    }

    fn scan_directory(&mut self, dir: &Path, target_file: Option<&Path>) -> Option<PathBuf> {
        let sort_by = self.sort_by;
        let desc = self.sort_order == SortOrder::Desc;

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

        self.current_dir = Some(dir.to_path_buf());
        self.files = keyed.into_iter().map(|(p, _, _)| p).collect();

        if self.files.is_empty() {
            self.current_index = None;
            return None;
        }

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

    /// Paths to prefetch around the current index (next and previous).
    pub fn adjacent_paths(&self) -> Vec<PathBuf> {
        let Some(idx) = self.current_index else {
            return Vec::new();
        };
        if self.files.len() <= 1 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(2);
        let next_idx = (idx + 1) % self.files.len();
        out.push(self.files[next_idx].clone());
        if self.files.len() > 2 {
            let prev_idx = if idx == 0 {
                self.files.len() - 1
            } else {
                idx - 1
            };
            out.push(self.files[prev_idx].clone());
        }
        out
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
        assert!(is_supported_image(Path::new("raw.CR2")));
        assert!(!is_supported_image(Path::new("notes.txt")));
        assert!(!is_supported_image(Path::new("no_ext")));
    }
}
