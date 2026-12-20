use gpui::{Hsla, rgb, rgba};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct Theme {
    pub mode: ThemeMode,
    pub canvas_bg: Hsla,
    pub toolbar_bg: Hsla,
    pub panel_bg: Hsla,
    pub surface: Hsla,
    pub surface_hover: Hsla,
    pub surface_active: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub danger: Hsla,
    pub checker_light: Hsla,
    pub checker_dark: Hsla,
    pub overlay_bg: Hsla,
}

impl Theme {
    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    /// ImageGlass Kobe Dark inspired palette
    pub fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            canvas_bg: rgb(0x16181d).into(),
            toolbar_bg: rgb(0x1e2128).into(),
            panel_bg: rgb(0x1b1e24).into(),
            surface: rgb(0x262a33).into(),
            surface_hover: rgb(0x313642).into(),
            surface_active: rgb(0x3a4150).into(),
            border: rgb(0x2f3440).into(),
            text: rgb(0xeceff4).into(),
            text_muted: rgb(0x9aa4b2).into(),
            accent: rgb(0x3b82f6).into(),
            accent_soft: rgba(0x3b82f633).into(),
            danger: rgb(0xef4444).into(),
            checker_light: rgb(0x2a2e37).into(),
            checker_dark: rgb(0x1f2229).into(),
            overlay_bg: rgba(0x0f1116cc).into(),
        }
    }

    pub fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            canvas_bg: rgb(0xf1f3f7).into(),
            toolbar_bg: rgb(0xffffff).into(),
            panel_bg: rgb(0xf8f9fb).into(),
            surface: rgb(0xebedf2).into(),
            surface_hover: rgb(0xdde1ea).into(),
            surface_active: rgb(0xcfd5e2).into(),
            border: rgb(0xd9dde6).into(),
            text: rgb(0x181c24).into(),
            text_muted: rgb(0x5c6678).into(),
            accent: rgb(0x2563eb).into(),
            accent_soft: rgba(0x2563eb26).into(),
            danger: rgb(0xdc2626).into(),
            checker_light: rgb(0xe5e7eb).into(),
            checker_dark: rgb(0xcbd5e1).into(),
            overlay_bg: rgba(0x111827aa).into(),
        }
    }
}
