//! Modern built-in WYSIWYG print preview & batch multi-page printing module.
//!
//! - Enumerates real system printers asynchronously (`list_printers`).
//! - Computes exact millimeter-accurate paper & image geometry (`compute_preview_layout`).
//! - Composites 150 DPI white-paper pages (`render_print_page_image`) and dispatches
//!   a single multi-page print job via Windows `.NET PrintDocument` with per-page
//!   auto-orientation (`QueryPageSettings`) and zero shell string interpolation.

use crate::i18n::{Language, Strings};
use crate::image_loader::simd_resize_rgba;
use crate::theme::{Theme, ThemeMode};
use crate::viewer::ImageViewer;
use anyhow::{Result, anyhow};
use gpui::{
    Context, CursorStyle, IntoElement, MouseButton, ObjectFit, Pixels, RenderImage, Size, div,
    img, prelude::*, px, rgba,
};
use image::{Rgba, RgbaImage, imageops};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_PRINT_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaperSize {
    #[default]
    A4,
    A3,
    Letter,
}

impl PaperSize {
    pub const ALL: [Self; 3] = [Self::A4, Self::A3, Self::Letter];

    pub const fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::Letter => "Letter",
        }
    }

    pub const fn portrait_mm(self) -> (f32, f32) {
        match self {
            Self::A4 => (210.0, 297.0),
            Self::A3 => (297.0, 420.0),
            Self::Letter => (215.9, 279.4),
        }
    }

    #[cfg(target_os = "windows")]
    pub const fn dotnet_paper_name(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::Letter => "Letter",
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub const fn cups_media(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::Letter => "Letter",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrintOrientation {
    #[default]
    Auto,
    Portrait,
    Landscape,
}

impl PrintOrientation {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Portrait, Self::Landscape];

    pub const fn auto_for_image(width: u32, height: u32) -> Self {
        if width > height {
            Self::Landscape
        } else {
            Self::Portrait
        }
    }

    pub const fn resolve_for_image(self, width: u32, height: u32) -> Self {
        match self {
            Self::Auto => Self::auto_for_image(width, height),
            Self::Portrait => Self::Portrait,
            Self::Landscape => Self::Landscape,
        }
    }

    pub const fn label(self, s: Strings) -> &'static str {
        match self {
            Self::Auto => s.print_orient_auto,
            Self::Portrait => s.print_orient_portrait,
            Self::Landscape => s.print_orient_landscape,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrintFit {
    #[default]
    Contain,
    Cover,
}

impl PrintFit {
    pub const fn label(self, s: Strings) -> &'static str {
        match self {
            Self::Contain => s.print_fit_contain,
            Self::Cover => s.print_fit_cover,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrintMargin {
    #[default]
    Normal,
    Narrow,
    None,
}

impl PrintMargin {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Narrow, Self::None];

    pub const fn label(self, s: Strings) -> &'static str {
        match self {
            Self::Normal => s.print_margin_normal,
            Self::Narrow => s.print_margin_narrow,
            Self::None => s.print_margin_none,
        }
    }

    pub const fn mm(self) -> f32 {
        match self {
            Self::Normal => 12.0,
            Self::Narrow => 6.0,
            Self::None => 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintSettings {
    pub printer: Option<String>,
    pub orientation: PrintOrientation,
    pub paper: PaperSize,
    pub fit: PrintFit,
    pub margin: PrintMargin,
    pub copies: u8,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            printer: None,
            orientation: PrintOrientation::Auto,
            paper: PaperSize::A4,
            fit: PrintFit::Contain,
            margin: PrintMargin::Normal,
            copies: 1,
        }
    }
}

impl PrintSettings {
    pub const fn sheet_mm_for_image(&self, img_w: u32, img_h: u32) -> (f32, f32) {
        let (w, h) = self.paper.portrait_mm();
        match self.orientation.resolve_for_image(img_w, img_h) {
            PrintOrientation::Landscape => (h, w),
            PrintOrientation::Auto | PrintOrientation::Portrait => (w, h),
        }
    }
}

#[derive(Default)]
pub struct PrintDialogState {
    pub open: bool,
    pub settings: PrintSettings,
    pub available_printers: Vec<String>,
    pub printers_loaded: bool,
    pub printers_loading: bool,
    pub selected_indices: BTreeSet<usize>,
    pub show_picker: bool,
    pub preview_cursor: usize,
    pub preview_image: Option<Arc<RenderImage>>,
    pub preview_dims: Option<(u32, u32)>,
    pub preview_gen: u64,
    pub submitting: bool,
}

impl PrintDialogState {
    pub fn ordered_selected_indices(&self, total_files: usize, fallback_idx: usize) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .selected_indices
            .iter()
            .copied()
            .filter(|&i| i < total_files)
            .collect();
        if out.is_empty() && total_files > 0 {
            out.push(fallback_idx.min(total_files - 1));
        }
        out
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PreviewLayout {
    pub sheet_w: f32,
    pub sheet_h: f32,
    pub margin_px: f32,
    pub draw_x: f32,
    pub draw_y: f32,
    pub draw_w: f32,
    pub draw_h: f32,
}

/// Compute aspect-accurate sheet & image geometry inside a preview stage `(box_w, box_h)`.
pub fn compute_preview_layout(
    img_w: u32,
    img_h: u32,
    settings: &PrintSettings,
    box_w: f32,
    box_h: f32,
) -> PreviewLayout {
    let (mm_w, mm_h) = settings.sheet_mm_for_image(img_w, img_h);
    let scale_sheet = (box_w / mm_w).min(box_h / mm_h).max(0.01);
    let sheet_w = mm_w * scale_sheet;
    let sheet_h = mm_h * scale_sheet;
    let margin_px = (settings.margin.mm() * scale_sheet)
        .min(sheet_w * 0.4)
        .min(sheet_h * 0.4);
    let content_w = (sheet_w - margin_px * 2.0).max(1.0);
    let content_h = (sheet_h - margin_px * 2.0).max(1.0);

    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let img_scale = match settings.fit {
        PrintFit::Contain => (content_w / iw).min(content_h / ih),
        PrintFit::Cover => (content_w / iw).max(content_h / ih),
    };
    let draw_w = iw * img_scale;
    let draw_h = ih * img_scale;
    let draw_x = (content_w - draw_w) * 0.5;
    let draw_y = (content_h - draw_h) * 0.5;

    PreviewLayout {
        sheet_w,
        sheet_h,
        margin_px,
        draw_x,
        draw_y,
        draw_w,
        draw_h,
    }
}

/// Composite a 150 DPI white-paper full-page image according to `settings`.
pub fn render_print_page_image(src: &RgbaImage, settings: &PrintSettings) -> RgbaImage {
    const TARGET_DPI: f32 = 150.0;
    const MM_PER_INCH: f32 = 25.4;

    let (mm_w, mm_h) = settings.sheet_mm_for_image(src.width(), src.height());
    let sheet_w = ((mm_w / MM_PER_INCH) * TARGET_DPI).round().max(64.0) as u32;
    let sheet_h = ((mm_h / MM_PER_INCH) * TARGET_DPI).round().max(64.0) as u32;
    let margin_px = ((settings.margin.mm() / MM_PER_INCH) * TARGET_DPI)
        .round()
        .max(0.0) as u32;
    let margin_x = margin_px.min(sheet_w / 3);
    let margin_y = margin_px.min(sheet_h / 3);
    let content_w = sheet_w.saturating_sub(margin_x * 2).max(1);
    let content_h = sheet_h.saturating_sub(margin_y * 2).max(1);

    let mut page = RgbaImage::from_pixel(sheet_w, sheet_h, Rgba([255, 255, 255, 255]));
    let iw = src.width().max(1) as f32;
    let ih = src.height().max(1) as f32;
    let cw = content_w as f32;
    let ch = content_h as f32;

    match settings.fit {
        PrintFit::Contain => {
            let scale = (cw / iw).min(ch / ih);
            let target_w = (iw * scale).round().max(1.0) as u32;
            let target_h = (ih * scale).round().max(1.0) as u32;
            let resized = simd_resize_rgba(src, target_w, target_h);
            let dst_x = margin_x + (content_w.saturating_sub(target_w)) / 2;
            let dst_y = margin_y + (content_h.saturating_sub(target_h)) / 2;
            imageops::overlay(&mut page, &resized, i64::from(dst_x), i64::from(dst_y));
        }
        PrintFit::Cover => {
            let scale = (cw / iw).max(ch / ih);
            let scaled_w = (iw * scale).round().max(cw) as u32;
            let scaled_h = (ih * scale).round().max(ch) as u32;
            let resized = simd_resize_rgba(src, scaled_w, scaled_h);
            let crop_x = (scaled_w.saturating_sub(content_w)) / 2;
            let crop_y = (scaled_h.saturating_sub(content_h)) / 2;
            let cropped = imageops::crop_imm(&resized, crop_x, crop_y, content_w, content_h).to_image();
            imageops::overlay(&mut page, &cropped, i64::from(margin_x), i64::from(margin_y));
        }
    }

    page
}

/// Enumerate installed system printers and default printer name.
pub fn list_printers() -> (Vec<String>, Option<String>) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Add-Type -AssemblyName System.Drawing; [System.Drawing.Printing.PrinterSettings]::InstalledPrinters | ForEach-Object { $_ }; Write-Output '<<<DEFAULT>>>'; (New-Object System.Drawing.Printing.PrinterSettings).PrinterName";
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW);
        let Ok(output) = cmd.output() else {
            return (Vec::new(), None);
        };
        if !output.status.success() {
            return (Vec::new(), None);
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut printers = Vec::new();
        let mut default_printer = None;
        let mut in_default = false;
        for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if line == "<<<DEFAULT>>>" {
                in_default = true;
                continue;
            }
            if in_default {
                if default_printer.is_none() {
                    default_printer = Some(line.to_owned());
                }
            } else {
                printers.push(line.to_owned());
            }
        }
        if default_printer.is_none() {
            default_printer = printers.first().cloned();
        }
        (printers, default_printer)
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let mut printers = Vec::new();
        let mut default_printer = None;
        if let Ok(output) = Command::new("lpstat").arg("-a").output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                for line in text.lines() {
                    if let Some(name) = line.split_whitespace().next() {
                        if !name.is_empty() {
                            printers.push(name.to_owned());
                        }
                    }
                }
            }
        }
        if let Ok(output) = Command::new("lpstat").arg("-d").output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                if let Some(name) = text.split(':').nth(1).map(str::trim) {
                    if !name.is_empty() {
                        default_printer = Some(name.to_owned());
                    }
                }
            }
        }
        if default_printer.is_none() {
            default_printer = printers.first().cloned();
        }
        (printers, default_printer)
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        (Vec::new(), None)
    }
}

pub fn format_manifest_line(landscape: bool, path: &Path) -> String {
    let flag = if landscape { '1' } else { '0' };
    format!("{flag}|{}", path.to_string_lossy())
}

fn make_temp_print_path() -> PathBuf {
    let seq = TEMP_PRINT_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("simage-print-{}-{seq}.png", std::process::id()))
}

fn first_line_error(raw: &str) -> String {
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Print command failed");
    let mut chars = line.chars();
    let truncated: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

/// Composite all RGBA pages at 150 DPI and dispatch a single multi-page print job.
pub fn print_rgba_pages_with_settings(
    pages: &[RgbaImage],
    settings: &PrintSettings,
) -> Result<usize> {
    if pages.is_empty() {
        return Err(anyhow!("No pages to print"));
    }

    let mut prepared: Vec<(PathBuf, bool)> = Vec::with_capacity(pages.len());
    for src in pages {
        let resolved = settings
            .orientation
            .resolve_for_image(src.width(), src.height());
        let landscape = resolved == PrintOrientation::Landscape;
        let composed = render_print_page_image(src, settings);
        let temp_path = make_temp_print_path();
        if let Err(err) = composed.save(&temp_path) {
            for (p, _) in &prepared {
                let _ = std::fs::remove_file(p);
            }
            return Err(anyhow!("Failed to write print temp file: {err}"));
        }
        prepared.push((temp_path, landscape));
    }

    let res = dispatch_prepared_pages(&prepared, settings);
    for (p, _) in &prepared {
        let _ = std::fs::remove_file(p);
    }
    res?;
    Ok(pages.len())
}

#[cfg(target_os = "windows")]
fn dispatch_prepared_pages(pages: &[(PathBuf, bool)], settings: &PrintSettings) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let manifest_path = std::env::temp_dir().join(format!(
        "simage-print-manifest-{}-{}.txt",
        std::process::id(),
        TEMP_PRINT_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let manifest_content = pages
        .iter()
        .map(|(path, landscape)| format_manifest_line(*landscape, path))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&manifest_path, manifest_content.as_bytes())?;

    let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$manifestPath = $env:SIMAGE_PRINT_MANIFEST
$printer = $env:SIMAGE_PRINT_PRINTER
$paperName = $env:SIMAGE_PRINT_PAPER
$copies = [int]$env:SIMAGE_PRINT_COPIES

$lines = [System.IO.File]::ReadAllLines($manifestPath, [System.Text.Encoding]::UTF8) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
$pages = @()
foreach ($line in $lines) {
    $parts = $line.Split('|', 2)
    if ($parts.Length -eq 2) {
        $pages += [PSCustomObject]@{
            Landscape = ($parts[0] -eq '1')
            Path = $parts[1]
        }
    }
}
if ($pages.Count -eq 0) {
    throw "No printable pages"
}

$doc = New-Object System.Drawing.Printing.PrintDocument
$doc.DocumentName = 'Simage'
if (-not [string]::IsNullOrWhiteSpace($printer)) {
    $doc.PrinterSettings.PrinterName = $printer
}
if (-not $doc.PrinterSettings.IsValid) {
    throw "Printer unavailable: $printer"
}
if ($copies -gt 1) {
    $doc.PrinterSettings.Copies = [int16]$copies
}
foreach ($ps in $doc.PrinterSettings.PaperSizes) {
    if ($ps.Kind.ToString() -eq $paperName) {
        $doc.DefaultPageSettings.PaperSize = $ps
        break
    }
}
$doc.DefaultPageSettings.Landscape = $pages[0].Landscape
$doc.DefaultPageSettings.Margins = New-Object System.Drawing.Printing.Margins(0, 0, 0, 0)

$script:pageIdx = 0
$doc.add_QueryPageSettings({
    param($sender, $e)
    if ($script:pageIdx -lt $pages.Count) {
        $e.PageSettings.Landscape = $pages[$script:pageIdx].Landscape
        $e.PageSettings.Margins = New-Object System.Drawing.Printing.Margins(0, 0, 0, 0)
    }
})
$doc.add_PrintPage({
    param($sender, $e)
    $entry = $pages[$script:pageIdx]
    $img = [System.Drawing.Image]::FromFile($entry.Path)
    try {
        $e.Graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $e.Graphics.DrawImage($img, $e.PageBounds)
    } finally {
        $img.Dispose()
    }
    $script:pageIdx++
    $e.HasMorePages = ($script:pageIdx -lt $pages.Count)
})
$doc.Print()
"#;

    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        .env("SIMAGE_PRINT_MANIFEST", &manifest_path)
        .env(
            "SIMAGE_PRINT_PRINTER",
            settings.printer.as_deref().unwrap_or(""),
        )
        .env("SIMAGE_PRINT_PAPER", settings.paper.dotnet_paper_name())
        .env(
            "SIMAGE_PRINT_COPIES",
            settings.copies.clamp(1, 99).to_string(),
        )
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let _ = std::fs::remove_file(&manifest_path);

    let output = output?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = if stderr.trim().is_empty() {
            format!("exit {}", output.status)
        } else {
            first_line_error(&stderr)
        };
        Err(anyhow!("{detail}"))
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn dispatch_prepared_pages(pages: &[(PathBuf, bool)], settings: &PrintSettings) -> Result<()> {
    let mut cmd = Command::new("lp");
    if let Some(ref printer) = settings.printer {
        if !printer.trim().is_empty() {
            cmd.arg("-d").arg(printer);
        }
    }
    cmd.arg("-n").arg(settings.copies.clamp(1, 99).to_string());
    cmd.arg("-o")
        .arg(format!("media={}", settings.paper.cups_media()));
    if settings.orientation == PrintOrientation::Landscape {
        cmd.arg("-o").arg("orientation-requested=4");
    }
    cmd.arg("-o").arg("fit-to-page");
    cmd.arg("--");
    for (p, _) in pages {
        cmd.arg(p);
    }

    match cmd.output() {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = if stderr.trim().is_empty() {
                format!("lp exit {}", output.status)
            } else {
                first_line_error(&stderr)
            };
            #[cfg(target_os = "macos")]
            {
                let mut open_cmd = Command::new("open");
                open_cmd.args(["-a", "Preview"]);
                for (p, _) in pages {
                    open_cmd.arg(p);
                }
                if open_cmd.spawn().is_ok() {
                    return Ok(());
                }
            }
            #[cfg(target_os = "linux")]
            {
                let mut lpr_cmd = Command::new("lpr");
                lpr_cmd.arg("--");
                for (p, _) in pages {
                    lpr_cmd.arg(p);
                }
                if let Ok(out) = lpr_cmd.output() {
                    if out.status.success() {
                        return Ok(());
                    }
                }
            }
            Err(anyhow!("{detail}"))
        }
        Err(err) => Err(anyhow!("Failed to launch CUPS lp: {err}")),
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn dispatch_prepared_pages(_pages: &[(PathBuf, bool)], _settings: &PrintSettings) -> Result<()> {
    Err(anyhow!("Printing is not supported on this platform"))
}

/// Render the modern two-column WYSIWYG Print Preview & Batch Print modal overlay.
pub fn render_print_dialog_overlay(
    viewer: &ImageViewer,
    vp: Size<Pixels>,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let state = &viewer.print_dialog;
    let settings = &state.settings;
    let total_files = viewer.library.len();
    let cur_idx = viewer.library.current_index.unwrap_or(0);
    let selected_indices = state.ordered_selected_indices(total_files, cur_idx);
    let selected_count = selected_indices.len();

    let is_only_current =
        selected_count == 1 && selected_indices.first() == Some(&cur_idx) && !state.show_picker;
    let is_all_selected =
        total_files > 0 && selected_count == total_files && !state.show_picker;
    let is_custom = state.show_picker || (!is_only_current && !is_all_selected);

    let active_preview_idx = selected_indices
        .get(state.preview_cursor.min(selected_count.saturating_sub(1)))
        .copied()
        .unwrap_or(cur_idx);
    let preview_file_name = viewer
        .library
        .files
        .get(active_preview_idx)
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .or_else(|| viewer.current.as_ref().map(|c| c.file_meta.file_name.as_str()))
        .unwrap_or("Image")
        .to_string();

    let (preview_img, img_w, img_h) = if let (Some(img_ref), Some((w, h))) =
        (&state.preview_image, state.preview_dims)
    {
        (Some(img_ref.clone()), w, h)
    } else if let Some(cur) = &viewer.current {
        (
            Some(cur.render_image.clone()),
            cur.display_width,
            cur.display_height,
        )
    } else {
        (None, 1600, 900)
    };

    let dialog_w = (f32::from(vp.width) - 48.0).clamp(560.0, 860.0);
    let dialog_h = (f32::from(vp.height) - 48.0).clamp(420.0, 600.0);
    let stage_box_w = (dialog_w - 340.0).clamp(220.0, 420.0);
    let stage_box_h = (dialog_h - 190.0).clamp(200.0, 340.0);

    let layout = compute_preview_layout(img_w, img_h, settings, stage_box_w, stage_box_h);
    let content_w = (layout.sheet_w - layout.margin_px * 2.0).max(1.0);
    let content_h = (layout.sheet_h - layout.margin_px * 2.0).max(1.0);
    let (mm_w, mm_h) = settings.sheet_mm_for_image(img_w, img_h);
    let resolved_orient = settings.orientation.resolve_for_image(img_w, img_h);
    let orient_desc = if settings.orientation == PrintOrientation::Auto {
        format!("{}·{}", s.print_orient_auto, resolved_orient.label(s))
    } else {
        resolved_orient.label(s).to_string()
    };
    let is_zh = viewer.language == Language::Zh;
    let preview_caption = if is_zh {
        format!(
            "{} · {:.0} × {:.0} mm · {} · {} · {} 份",
            settings.paper.label(),
            mm_w,
            mm_h,
            orient_desc,
            settings.fit.label(s),
            settings.copies
        )
    } else {
        format!(
            "{} · {:.0} × {:.0} mm · {} · {} · {}x",
            settings.paper.label(),
            mm_w,
            mm_h,
            orient_desc,
            settings.fit.label(s),
            settings.copies
        )
    };

    let dialog_title = if selected_count > 1 {
        if is_zh {
            format!("{}（已选 {} / {} 张）", s.print_preview_title, selected_count, total_files)
        } else {
            format!("{} ({} / {} selected)", s.print_preview_title, selected_count, total_files)
        }
    } else {
        format!("{} — {}", preview_file_name, s.print)
    };

    let overlay_bg = match theme.mode {
        ThemeMode::Dark => rgba(0x000000b0),
        ThemeMode::Light => rgba(0x00000055),
    };
    let stage_bg = match theme.mode {
        ThemeMode::Dark => gpui::rgb(0x16181c),
        ThemeMode::Light => gpui::rgb(0xedf0f4),
    };

    let seg = |id: &'static str, label: &'static str, active: bool| {
        div()
            .id(id)
            .flex_1()
            .py(px(5.0))
            .px(px(6.0))
            .rounded(px(6.0))
            .bg(if active { theme.accent_soft } else { theme.surface })
            .border_1()
            .border_color(if active { theme.accent } else { theme.border })
            .text_center()
            .text_xs()
            .font_weight(if active {
                gpui::FontWeight::SEMIBOLD
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(if active { theme.accent } else { theme.text })
            .cursor(CursorStyle::PointingHand)
            .child(label)
    };

    // Printer selector list
    let printer_list_el = if state.available_printers.is_empty() {
        let lbl = settings.printer.clone().unwrap_or_else(|| {
            if state.printers_loading {
                s.print_loading_printers.to_string()
            } else {
                s.print_default_printer.to_string()
            }
        });
        div()
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(6.0))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(theme.text)
            .child(lbl)
            .into_any_element()
    } else {
        div()
            .id("print-printer-list")
            .max_h(px(108.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .children(state.available_printers.iter().enumerate().map(|(idx, name)| {
                let selected = settings.printer.as_deref() == Some(name.as_str());
                let name_owned = name.clone();
                div()
                    .id(("print-printer-row", idx))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(if selected { theme.accent_soft } else { theme.surface })
                    .border_1()
                    .border_color(if selected { theme.accent } else { theme.border })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(if selected { theme.accent } else { theme.text })
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |h| h.bg(theme.surface_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.print_dialog.settings.printer = Some(name_owned.clone());
                        cx.notify();
                    }))
                    .child(div().overflow_hidden().child(name.clone()))
                    .when(selected, |el| el.child("✓"))
            }))
            .into_any_element()
    };

    // Left controls column (scrollable for smaller viewports)
    let left_panel = div()
        .id("print-left-controls")
        .w(px(284.0))
        .flex_shrink_0()
        .h_full()
        .overflow_y_scroll()
        .pr(px(4.0))
        .flex()
        .flex_col()
        .gap(px(11.0))
        // 1. Printer
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(div().text_xs().text_color(theme.text_muted).child(s.print_printer))
                .child(printer_list_el),
        )
        // 2. Scope (Current / All / Custom)
        .when(total_files > 1, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(div().text_xs().text_color(theme.text_muted).child(s.batch_scope))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(5.0))
                            .child(
                                seg("print-scope-cur", s.batch_scope_current, is_only_current)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.print_select_scope_current(cx);
                                    })),
                            )
                            .child(
                                seg("print-scope-all", s.batch_scope_all, is_all_selected)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.print_select_scope_all(cx);
                                    })),
                            )
                            .child(
                                seg("print-scope-custom", s.print_scope_custom, is_custom)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.print_toggle_custom_picker(cx);
                                    })),
                            ),
                    )
                    .when(state.show_picker, |el2| {
                        el2.child(
                            div()
                                .id("print-custom-file-list")
                                .max_h(px(110.0))
                                .overflow_y_scroll()
                                .p(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .children(viewer.library.files.iter().enumerate().map(|(i, p)| {
                                    let checked = state.selected_indices.contains(&i);
                                    let fname = p
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("image")
                                        .to_string();
                                    div()
                                        .id(("print-pick-file", i))
                                        .px(px(6.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .bg(if checked {
                                            theme.accent_soft
                                        } else {
                                            rgba(0x00000000).into()
                                        })
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_xs()
                                        .text_color(if checked {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        })
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.print_toggle_file_index(i, cx);
                                        }))
                                        .child(if checked { "☑" } else { "☐" })
                                        .child(div().overflow_hidden().child(fname))
                                })),
                        )
                    }),
            )
        })
        // 3. Orientation (Auto / Portrait / Landscape)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(s.print_orientation),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(5.0))
                        .children(PrintOrientation::ALL.into_iter().map(|orient| {
                            let id = match orient {
                                PrintOrientation::Auto => "print-orient-auto",
                                PrintOrientation::Portrait => "print-orient-portrait",
                                PrintOrientation::Landscape => "print-orient-landscape",
                            };
                            seg(id, orient.label(s), settings.orientation == orient).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.print_dialog.settings.orientation = orient;
                                    cx.notify();
                                }),
                            )
                        })),
                ),
        )
        // 4. Paper size (A4 / A3 / Letter)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(div().text_xs().text_color(theme.text_muted).child(s.print_paper))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(5.0))
                        .children(PaperSize::ALL.into_iter().map(|paper| {
                            let id = match paper {
                                PaperSize::A4 => "print-paper-a4",
                                PaperSize::A3 => "print-paper-a3",
                                PaperSize::Letter => "print-paper-letter",
                            };
                            seg(id, paper.label(), settings.paper == paper).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.print_dialog.settings.paper = paper;
                                    cx.notify();
                                },
                            ))
                        })),
                ),
        )
        // 5. Fit (Contain / Cover)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(div().text_xs().text_color(theme.text_muted).child(s.print_fit))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(5.0))
                        .child(
                            seg(
                                "print-fit-contain",
                                s.print_fit_contain,
                                settings.fit == PrintFit::Contain,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.print_dialog.settings.fit = PrintFit::Contain;
                                cx.notify();
                            })),
                        )
                        .child(
                            seg(
                                "print-fit-cover",
                                s.print_fit_cover,
                                settings.fit == PrintFit::Cover,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.print_dialog.settings.fit = PrintFit::Cover;
                                cx.notify();
                            })),
                        ),
                ),
        )
        // 6. Margin (Normal / Narrow / None)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(div().text_xs().text_color(theme.text_muted).child(s.print_margin))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(5.0))
                        .children(PrintMargin::ALL.into_iter().map(|m| {
                            let id = match m {
                                PrintMargin::Normal => "print-margin-normal",
                                PrintMargin::Narrow => "print-margin-narrow",
                                PrintMargin::None => "print-margin-none",
                            };
                            seg(id, m.label(s), settings.margin == m).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.print_dialog.settings.margin = m;
                                    cx.notify();
                                },
                            ))
                        })),
                ),
        )
        // 7. Copies (- N +)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(div().text_xs().text_color(theme.text_muted).child(s.print_copies))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("print-copies-dec")
                                .w(px(26.0))
                                .h(px(24.0))
                                .rounded(px(5.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.print_dialog.settings.copies =
                                        this.print_dialog.settings.copies.saturating_sub(1).max(1);
                                    cx.notify();
                                }))
                                .child("-"),
                        )
                        .child(
                            div()
                                .w(px(28.0))
                                .text_center()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(settings.copies.to_string()),
                        )
                        .child(
                            div()
                                .id("print-copies-inc")
                                .w(px(26.0))
                                .h(px(24.0))
                                .rounded(px(5.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.print_dialog.settings.copies =
                                        (this.print_dialog.settings.copies + 1).min(99);
                                    cx.notify();
                                }))
                                .child("+"),
                        ),
                ),
        );

    // Right WYSIWYG white-paper preview stage
    let sheet_preview = div()
        .w(px(layout.sheet_w))
        .h(px(layout.sheet_h))
        .bg(gpui::white())
        .shadow_lg()
        .relative()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left(px(layout.margin_px))
                .top(px(layout.margin_px))
                .w(px(content_w))
                .h(px(content_h))
                .overflow_hidden()
                .when_some(preview_img, |el, rimg| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(layout.draw_x))
                            .top(px(layout.draw_y))
                            .w(px(layout.draw_w))
                            .h(px(layout.draw_h))
                            .child(
                                img(rimg)
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            ),
                    )
                }),
        );

    let page_no = state.preview_cursor.min(selected_count.saturating_sub(1)) + 1;
    let right_panel = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .rounded(px(10.0))
        .bg(stage_bg)
        .border_1()
        .border_color(theme.border)
        .p(px(12.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .child(sheet_preview)
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(preview_caption),
        )
        .when(selected_count > 1, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("print-prev-page")
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(5.0))
                            .bg(theme.panel_bg)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(theme.text)
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step_print_preview(-1, cx);
                            }))
                            .child("‹"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(format!("{page_no} / {selected_count} · {preview_file_name}")),
                    )
                    .child(
                        div()
                            .id("print-next-page")
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(5.0))
                            .bg(theme.panel_bg)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(theme.text)
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step_print_preview(1, cx);
                            }))
                            .child("›"),
                    ),
            )
        });

    let submit_label = if state.submitting {
        s.print_submitting.to_string()
    } else if selected_count > 1 {
        if is_zh {
            format!("{} ({} 页)", s.print_now, selected_count)
        } else {
            format!("{} ({} pages)", s.print_now, selected_count)
        }
    } else {
        s.print_now.to_string()
    };

    let card = div()
        .id("print-dialog-card")
        .w(px(dialog_w))
        .h(px(dialog_h))
        .p(px(18.0))
        .rounded(px(14.0))
        .bg(theme.panel_bg)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        // Header
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(dialog_title),
                )
                .child(
                    div()
                        .id("print-dialog-close")
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |h| h.bg(theme.surface_hover).text_color(theme.text))
                        .on_click(cx.listener(|this, _, _, cx| this.close_print_preview(cx)))
                        .child("✕"),
                ),
        )
        // Body: Two columns
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .gap(px(14.0))
                .child(left_panel)
                .child(right_panel),
        )
        // Footer
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div().when(cfg!(target_os = "windows"), |el| {
                        el.child(
                            div()
                                .id("print-system-wizard")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text_muted)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |h| h.text_color(theme.text))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.print_dialog.open = false;
                                    this.print_current_image(cx);
                                }))
                                .child(s.print_system_wizard),
                        )
                    }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("print-cancel-btn")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_print_preview(cx);
                                }))
                                .child(s.crop_cancel),
                        )
                        .child(
                            div()
                                .id("print-submit-btn")
                                .px(px(18.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.accent)
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.submit_print_job(cx);
                                }))
                                .child(submit_label),
                        ),
                ),
        );

    div()
        .id("print-dialog-backdrop")
        .absolute()
        .inset_0()
        .bg(overlay_bg)
        .flex()
        .items_center()
        .justify_center()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.close_print_preview(cx);
            }),
        )
        .child(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auto_orientation_and_preview_layout() {
        assert_eq!(
            PrintOrientation::auto_for_image(1920, 1080),
            PrintOrientation::Landscape
        );
        assert_eq!(
            PrintOrientation::auto_for_image(1080, 1920),
            PrintOrientation::Portrait
        );
        let settings = PrintSettings::default();
        let layout = compute_preview_layout(1600, 900, &settings, 400.0, 320.0);
        assert!(layout.sheet_w > layout.sheet_h);
        assert!(layout.draw_w <= layout.sheet_w - layout.margin_px * 2.0 + 0.1);
        assert!(layout.draw_h <= layout.sheet_h - layout.margin_px * 2.0 + 0.1);
    }

    #[test]
    fn test_render_print_page_white_paper_and_manifest() {
        let src = RgbaImage::from_pixel(400, 200, Rgba([20, 100, 200, 255]));
        let settings = PrintSettings::default();
        let page = render_print_page_image(&src, &settings);
        assert!(page.width() > page.height());
        assert_eq!(*page.get_pixel(0, 0), Rgba([255, 255, 255, 255]));
        assert_eq!(
            *page.get_pixel(page.width() / 2, page.height() / 2),
            Rgba([20, 100, 200, 255])
        );
        assert_eq!(
            format_manifest_line(true, Path::new(r"C:\tmp\测试.png")),
            r"1|C:\tmp\测试.png"
        );
    }
}
