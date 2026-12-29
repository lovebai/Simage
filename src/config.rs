use crate::i18n::Language;
use crate::library::{SortBy, SortOrder};
use crate::theme::ThemeMode;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_WINDOW_WIDTH: f32 = 1240.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 820.0;
pub const MIN_WINDOW_WIDTH: f32 = 480.0;
pub const MIN_WINDOW_HEIGHT: f32 = 320.0;
pub const MAX_WINDOW_WIDTH: f32 = 7680.0;
pub const MAX_WINDOW_HEIGHT: f32 = 4320.0;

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
    pub open_last_file: bool,
    pub remember_window_size: bool,
    pub ignore_hidden_files: bool,
    pub sort_by: SortBy,
    pub sort_order: SortOrder,
    pub slideshow_interval_secs: u64,
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
    pub last_opened_dir: Option<PathBuf>,
    pub last_opened_file: Option<PathBuf>,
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
            open_last_file: false,
            remember_window_size: true,
            ignore_hidden_files: false,
            sort_by: SortBy::Name,
            sort_order: SortOrder::Asc,
            slideshow_interval_secs: 3,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            window_maximized: false,
            last_opened_dir: None,
            last_opened_file: None,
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

    pub fn initial_window_size(&self) -> (f32, f32) {
        if self.remember_window_size {
            let w = if self.window_width.is_finite() {
                self.window_width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH)
            } else {
                DEFAULT_WINDOW_WIDTH
            };
            let h = if self.window_height.is_finite() {
                self.window_height
                    .clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT)
            } else {
                DEFAULT_WINDOW_HEIGHT
            };
            (w, h)
        } else {
            (DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT)
        }
    }

    pub fn initial_window_maximized(&self) -> bool {
        self.remember_window_size && self.window_maximized && !self.frameless_mode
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
        let _ = self.export_to_path(&path);
    }

    pub fn export_to_path(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp_path = path.with_extension(format!("json.tmp_{}", std::process::id()));
        if let Err(e) = fs::write(&tmp_path, json) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e.into());
        }
        if let Err(e) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e.into());
        }
        Ok(())
    }

    pub fn import_from_path(path: &Path) -> anyhow::Result<Self> {
        let content = fs::read_to_string(path)?;
        let parsed: Self = serde_json::from_str(&content)?;
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::AppConfig;
    use std::path::PathBuf;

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

    #[test]
    fn test_config_export_and_import_roundtrip() {
        let tmp = std::env::temp_dir().join(format!(
            "simage_cfg_backup_test_{}.json",
            std::process::id()
        ));
        let mut cfg = AppConfig::default();
        cfg.always_on_top = true;
        cfg.slideshow_interval_secs = 7;
        cfg.zoom_locked = true;
        cfg.open_last_file = true;
        cfg.ignore_hidden_files = true;
        cfg.last_opened_file = Some(PathBuf::from(r"C:\Pictures\demo.png"));

        cfg.export_to_path(&tmp).expect("export config");
        let loaded = AppConfig::import_from_path(&tmp).expect("import config");
        let _ = std::fs::remove_file(&tmp);

        assert!(loaded.always_on_top);
        assert_eq!(loaded.slideshow_interval_secs, 7);
        assert!(loaded.zoom_locked);
        assert!(loaded.open_last_file);
        assert!(loaded.ignore_hidden_files);
        assert_eq!(
            loaded.last_opened_file,
            Some(PathBuf::from(r"C:\Pictures\demo.png"))
        );
    }

    #[test]
    fn test_remember_window_size_toggle_and_bounds() {
        let mut cfg = AppConfig::default();
        assert!(cfg.remember_window_size);
        assert_eq!(
            cfg.initial_window_size(),
            (super::DEFAULT_WINDOW_WIDTH, super::DEFAULT_WINDOW_HEIGHT)
        );
        assert!(!cfg.initial_window_maximized());

        cfg.window_width = 1600.0;
        cfg.window_height = 960.0;
        cfg.window_maximized = true;
        assert_eq!(cfg.initial_window_size(), (1600.0, 960.0));
        assert!(cfg.initial_window_maximized());

        // Frameless mode overrides maximized startup
        cfg.frameless_mode = true;
        assert!(!cfg.initial_window_maximized());
        cfg.frameless_mode = false;

        // Disabling remember_window_size falls back to defaults
        cfg.remember_window_size = false;
        assert_eq!(
            cfg.initial_window_size(),
            (super::DEFAULT_WINDOW_WIDTH, super::DEFAULT_WINDOW_HEIGHT)
        );
        assert!(!cfg.initial_window_maximized());

        // Legacy configs without remember_window_size default to true
        let legacy: AppConfig =
            serde_json::from_str(r#"{"window_width": 900.0, "window_height": 600.0}"#).unwrap();
        assert!(legacy.remember_window_size);
        assert_eq!(legacy.initial_window_size(), (900.0, 600.0));
    }
}
