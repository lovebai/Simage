use anyhow::Result;
use chrono::{DateTime, Local};
use std::fs;
use std::path::{Path, PathBuf};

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
}

impl ImageLibrary {
    pub fn new() -> Self {
        Self::default()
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
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_supported_image(p))
            .collect();

        entries.sort_by(|a, b| {
            let a_name = a
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            let b_name = b
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            natord::compare_ignore_case(a_name, b_name)
        });

        self.current_dir = Some(dir.to_path_buf());
        self.files = entries;

        if self.files.is_empty() {
            self.current_index = None;
            return None;
        }

        let index = if let Some(target) = target_file {
            let target_canon = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
            self.files
                .iter()
                .position(|p| {
                    let p_canon = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                    p_canon == target_canon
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
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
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
