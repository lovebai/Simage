use crate::i18n::Language;
use crate::library::{SortBy, SortOrder};
use crate::theme::ThemeMode;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const DEFAULT_ASSOCIATED_EXTENSIONS: &[&str] = &[
    ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".ico", ".tif", ".tiff", ".svg", ".avif",
    ".jxl", ".heic", ".heif", ".dng", ".cr2", ".nef", ".arw", ".qoi", ".tga",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: Language,
    pub theme: ThemeMode,
    pub show_checkerboard: bool,
    pub show_toolbar: bool,
    pub show_gallery: bool,
    pub show_info: bool,
    pub always_on_top: bool,
    pub frameless_mode: bool,
    pub zoom_locked: bool,
    pub sort_by: SortBy,
    pub sort_order: SortOrder,
    pub slideshow_interval_secs: u64,
    pub window_width: f32,
    pub window_height: f32,
    pub last_opened_dir: Option<PathBuf>,
    pub associated_extensions: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: Language::detect_system(),
            theme: ThemeMode::Dark,
            show_checkerboard: true,
            show_toolbar: true,
            show_gallery: true,
            show_info: false,
            always_on_top: false,
            frameless_mode: false,
            zoom_locked: false,
            sort_by: SortBy::Name,
            sort_order: SortOrder::Asc,
            slideshow_interval_secs: 3,
            window_width: 1240.0,
            window_height: 820.0,
            last_opened_dir: None,
            associated_extensions: DEFAULT_ASSOCIATED_EXTENSIONS
                .iter()
                .map(|s| s.to_string())
                .collect(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("Simage").join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp_path = path.with_extension(format!("json.tmp_{}", std::process::id()));
            if fs::write(&tmp_path, json).is_ok() {
                if fs::rename(&tmp_path, &path).is_err() {
                    let _ = fs::remove_file(&tmp_path);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AppConfig;

    #[test]
    fn test_frameless_mode_persistence_and_default() {
        let legacy_json = r#"{"always_on_top": true}"#;
        let parsed: AppConfig = serde_json::from_str(legacy_json).unwrap();
        assert!(!parsed.frameless_mode);
        assert!(parsed.always_on_top);

        let mut cfg = AppConfig::default();
        cfg.frameless_mode = true;
        let serialized = serde_json::to_string(&cfg).unwrap();
        let roundtrip: AppConfig = serde_json::from_str(&serialized).unwrap();
        assert!(roundtrip.frameless_mode);
    }
}
