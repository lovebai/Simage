# Simage

<p align="center">
  <img src="assets/simage.png" width="96" height="96" alt="Simage Logo" />
</p>

<p align="center">
  <a href="https://github.com/lovebai/Simage/releases"><img src="https://img.shields.io/github/v/release/lovebai/Simage?style=flat-square&color=2563eb" alt="GitHub Release" /></a>
  <a href="https://github.com/lovebai/Simage/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/lovebai/Simage/release.yml?style=flat-square" alt="Build Status" /></a>
  <a href="https://github.com/lovebai/Simage"><img src="https://img.shields.io/badge/Rust-GPUI%200.3-orange?style=flat-square" alt="Rust + GPUI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MITNC--1.0-green?style=flat-square" alt="MITNC-1.0 License" /></a>
</p>

<p align="center">
  <b>English</b> | <a href="README.zh-CN.md">简体中文</a>
</p>

A fast, modern, GPU-accelerated image viewer for Windows built with **Rust + GPUI 0.3** and inspired by ImageGlass. Supports wide format decoding, bilingual UI (English / Chinese), auto window-fit, true frameless mode, interactive cropping, EXIF inspection, and real-time color picking out of the box.

---

## Features

### Decoding & Performance
- **Wide Format Support**:
  - Standard & Animated: PNG, JPEG, animated GIF, WebP, BMP, ICO, TIFF, TGA, QOI, PNM, HDR, EXR, Farbfeld (with EXIF auto-orientation)
  - Vector: **SVG / SVGZ** (crisp rasterization via `usvg` + `resvg` with cached font database)
  - Next-Gen: **AVIF / HEIC / HEIF / JXR** (native Windows WIC decoders first, with `magick` / `ffmpeg` fallback)
  - Camera RAW: **DNG, CR2, CR3, NEF, ARW, ORF, RW2, PEF, RAF, SRW**, etc. (`rawloader` + WIC)
- **Low Memory & Instant Navigation**:
  - Async background decoding, parallel adjacent-image prefetching, and Explorer-style natural sorting
  - Ultra-fast thumbnails powered by Windows Shell thumbnail cache (`IShellItemImageFactory`) + 4-way parallel outward-spiral loading
  - Single-copy BGRA pixel buffer (zero redundant copies, zero-copy color picking)
  - Byte-budgeted 6-slot / 256 MB image LRU + 64-slot thumbnail LRU with explicit GPU texture eviction (`cx.drop_image`)

### Viewport, Window & Interaction
- **Zoom-to-Cursor & Pan**: Smooth scroll-wheel zoom anchored at the cursor, click-drag pan, double-click Fit ↔ 100%, and **Zoom Lock (`L`)**
- **Canvas Context Menu**: Right-click anywhere on the canvas for quick actions (Copy Image, Copy Path, Save As, Set Wallpaper, Fit / 100% / Window Fit, Rotate, Crop, Color Picker, Frameless, Always on Top, Sort, Settings, Reveal, Delete)
- **Sorting**: Cycle between **Name / Modified / Size** and **Asc / Desc** with automatic persistence
- **Window Fit (`F9`)**: Automatically resizes and centers the window to match the image aspect ratio, including on image switch
- **Frameless Window Fit (`F11` / `F10`)**: Strips the window frame and chrome to display pure imagery fitted to the aspect ratio; drag the image directly to move the window (`Alt+Enter` for native fullscreen)
- **Always on Top (`Ctrl+Shift+T`)**: Keep the viewer pinned above all other windows
- **Set as Desktop Wallpaper (`Ctrl+Shift+W`)**: Apply the current image (including WebP/AVIF/HEIC/SVG/RAW and active rotations/crops) directly as your Windows desktop wallpaper

### Standalone Settings Window & Windows Integration
- **Standalone Settings Window (`Ctrl+,`)**:
  - **General**: Real-time language switching (English / 简体中文), Dark/Light theme toggle (syncing DWM titlebars on both windows), UI visibility toggles, and slideshow interval selector
  - **File Associations & Context Menu (Independent)**: Select specific image formats to associate and apply/remove file associations separately, open Windows Default Apps directly, or independently register/remove the Explorer context menu (`Open with Simage`) — all per-user without Admin privileges (`simage.exe --register` / `--unregister` CLI also supported)
  - **Shortcuts**: Complete keyboard & mouse shortcuts reference (jump straight here with `?` or `F1`)
  - **About & Updates**: Built-in GitHub Releases update checker and quick open/copy for the repository URL
- **Embedded Multi-Resolution App Icon**: Crisp `16px–256px` Windows icon across taskbar, titlebar, and `.exe`

### Editing, Color Picker, EXIF & Polish
- **Copy Image to Clipboard (`Ctrl+C`)**: Copies the current (including rotated/cropped) bitmap directly as `CF_DIB` for pasting into chat apps, documents, and editors
- **EXIF Metadata Panel (`I`)**: Displays camera model, lens, focal length, aperture, shutter speed, ISO, and capture date alongside clean wrappable file paths
- **Interactive Crop (`C`) & Save As (`Ctrl+S`)**: Visual mask + pixel dimension badge with `Free / 1:1 / 4:3 / 16:9 / 3:2` aspect presets; export to PNG, JPEG, WebP, BMP, TIFF, ICO, or QOI
- **Real-Time Color Picker (`K`)**: Inspect `(X, Y)`, color swatch, HEX, RGB/RGBA, and HSL on hover; click to copy HEX
- **Vector Icons & Tooltips**: Embedded SVG toolbar icons with localized hover tooltips
- **Safe Delete Confirmation**: Pressing `Delete` prompts for confirmation before moving files to the Recycle Bin
- **Persistent Config**: Automatically saves preferences, custom associated formats, and window size to `%APPDATA%\Simage\config.json`

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+O` / `Ctrl+Shift+O` | Open image / Open folder (drag-and-drop also supported) |
| `Ctrl+C` / `Ctrl+Shift+C` | Copy image to clipboard / Copy full file path |
| `Ctrl+S` | Save As (PNG / JPG / WebP / BMP / TIFF / ICO / QOI) |
| `←` / `→` / `Space` / `Backspace` | Previous / Next image |
| `Home` / `End` | First / Last image |
| `Mouse Wheel` / `+` / `-` | Zoom in / Zoom out |
| `0` or `F` / `1` / `Double-Click` | Fit to window / Actual size 100% / Toggle |
| `F9` | Toggle Window Fit to image |
| `F11` / `F10` / `Alt+Enter` | Frameless Window Fit / Toggle Frameless Fit / Native Fullscreen |
| `Ctrl+Shift+T` | Toggle Always on Top |
| `Ctrl+Shift+W` | Set current image as desktop wallpaper |
| `Esc` | Close overlay / exit mode, or close window |
| `L` | Lock zoom level across images |
| `R` or `.` / `Ctrl+L` or `,` | Rotate clockwise / counter-clockwise 90° |
| `H` / `V` | Flip horizontal / vertical |
| `C` / `K` | Crop mode / Color picker |
| `B` / `G` / `I` | Transparency checkerboard / Thumbnail gallery / Properties panel |
| `T` / `S` or `F12` | Toggle Dark/Light theme / Slideshow |
| `Delete` / `Ctrl+E` / `F5` | Move to Recycle Bin (with confirm) / Reveal in Explorer / Reload |
| `Ctrl+,` | Open standalone Settings window |
| `?` or `F1` | Open Settings window on the Shortcuts tab |

---

## Installation (Scoop)

This repository includes a built-in Scoop Bucket ([bucket/simage.json](bucket/simage.json)) for one-command installation and automatic updates:

```powershell
scoop bucket add simage https://github.com/lovebai/Simage
scoop install simage/simage
```

To register the Windows Explorer context menu and default file associations via CLI:

```powershell
simage --register
```

---

## Build & Package

```powershell
# Development build & run
cargo +stable-x86_64-pc-windows-gnu build
.\target\debug\simage.exe

# Build Release binary & portable ZIP (outputs to dist/Simage-v0.2.2-win64.zip)
.\packaging\build_release.ps1

# Register / Unregister Windows context menu & file associations
.\packaging\register_associations.ps1
.\packaging\unregister_associations.ps1
```

## Automated Releases (GitHub Actions)

Pushing a version tag triggers [.github/workflows/release.yml](.github/workflows/release.yml) on `windows-latest` to build the portable ZIP, Inno Setup installer, and `SHA256SUMS.txt`, publish a GitHub Release, and auto-update `bucket/simage.json`:

```bash
git tag v0.2.2
git push origin v0.2.2
```

> On local Windows machines without the full Windows SDK installed, [.cargo/config.toml](.cargo/config.toml) and [tools/fxc_shim.rs](tools/fxc_shim.rs) compile GPUI D3D11 shaders using the built-in `d3dcompiler_47.dll`.

---

## License

Released under the [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE) ([the-shop/mitnc](https://github.com/the-shop/mitnc)).
