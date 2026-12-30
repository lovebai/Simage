# Simage

<p align="center">
  <img src="assets/simage.png" width="96" height="96" alt="Simage Logo" />
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9pgzhrfh3ql5"><img src="https://img.shields.io/badge/Microsoft_Store-Download-0078D4?style=flat-square&logo=microsoftstore&logoColor=white" alt="Microsoft Store" /></a>
  <a href="https://github.com/lovebai/Simage/releases"><img src="https://img.shields.io/github/v/release/lovebai/Simage?style=flat-square&color=2563eb" alt="GitHub Release" /></a>
  <a href="https://github.com/lovebai/Simage/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/lovebai/Simage/release.yml?style=flat-square" alt="Build Status" /></a>
  <a href="https://github.com/lovebai/Simage"><img src="https://img.shields.io/badge/Rust-GPUI%200.3-orange?style=flat-square" alt="Rust + GPUI" /></a>
  <a href="https://github.com/lovebai/Simage/releases"><img src="https://img.shields.io/badge/Platform-Windows%20%7C%20macOS%20%7C%20Linux-0078d4?style=flat-square" alt="Windows, macOS & Linux" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-blue?style=flat-square" alt="GPL-3.0 License" /></a>
</p>

<p align="center">
  <b>English</b> | <a href="README.zh-CN.md">简体中文</a>
</p>

**Simage** *(short for **See Image**)* is a fast, modern, GPU-accelerated cross-platform image viewer for **Windows (x64 & ARM64), macOS (ARM64 & x64), and Linux (x64)** built with **Rust + GPUI 0.3**. Supports wide format decoding (AVIF, JPEG XL, HEIC/HEIF, SVG, RAW, animated GIF/WebP), EXIF/GPS/AI prompt inspection, light editing & batch conversion, WYSIWYG multi-page printing, and an integrated dark/light UI out of the box.

<p align="center">
  <img src="docs/assets/screenshot-main.png" alt="Simage Screenshot" width="100%" />
</p>

---

## Features

### Decoding & Performance
- **Wide Format Support**:
  - Standard & Animated: PNG, JPEG, **animated GIF & animated WebP** (with `Space` play/pause, frame stepping, and live frame progress), BMP, ICO, TIFF, TGA, QOI, PNM, HDR, EXR, Farbfeld (with EXIF auto-orientation)
  - Vector: **SVG / SVGZ** (crisp rasterization via `usvg` + `resvg` with cached font database and automatic light/dark backdrop detection for transparent icons)
  - Next-Gen: **AVIF** (built-in pure-Rust `zenavif`), **JPEG XL (`.jxl`)** (built-in pure-Rust `jxl-oxide`), **HEIC / HEIF** (Windows WIC hardware + bundled/on-demand `libheif` codec plugin), **JXR**
  - Camera RAW: **DNG, CR2, CR3, NEF, ARW, ORF, RW2, PEF, RAF, SRW**, etc. (`rawloader` + WIC)
- **SIMD Acceleration & Ultra-Low Memory**:
  - **SIMD resizing** via `fast_image_resize` (AVX2 / SSE4.1 / NEON) and an **opaque RGB8 fast path** (resize in 3bpp → EXIF orient on smaller buffer → direct BGRA8)
  - Viewport display proxy (`2560px`) with automatic full-resolution upgrade on deep zoom, crop, color pick, or save
  - `mimalloc` allocator (MSVC), single-copy BGRA buffer, byte-budgeted image & thumbnail LRU caches with explicit GPU texture eviction (`cx.drop_image`), and idle working-set trimming
  - Windows Shell thumbnail cache (`IShellItemImageFactory`) + parallel outward-spiral loading for instant bottom filmstrip thumbnails

### Viewport, Window & Interaction
- **Zoom-to-Cursor & Pan**: Smooth scroll-wheel zoom anchored at the cursor, click-drag pan, double-click Fit ↔ 100%, and **Zoom Lock (`L`)**
- **Animated Playback Control**: Press `Space` on animated GIF/WebP to play/pause, step frame-by-frame, and view live frame progress in the status bar
- **Inline Filename Rename (`F2` / Double-Click Status Bar Filename)**: Rename files in place while automatically preserving the original file extension
- **Canvas Context Menu**: Right-click anywhere on the canvas for quick actions (adapts cleanly to compact/small windows)
- **Sorting**: Cycle between **Name / Modified / Size** and **Asc / Desc** with automatic persistence
- **Window Fit (`F9`)** & **Persistent Frameless Mode (`F11`)**: Strip window frame and chrome to display pure imagery fitted to aspect ratio; drag the image directly to move the window; `F11` toggles frameless mode (`Alt+Enter` for native fullscreen)
- **Always on Top (`Ctrl+Shift+T`)** & **Set as Desktop Wallpaper (`Ctrl+Shift+W`)**

### Editing, Batch Export, Printing & Metadata
- **Interactive Crop (`C`)**: Visual mask + pixel dimension badge with `Free / 1:1 / 4:3 / 16:9 / 3:2` aspect presets and draggable crop selection box
- **Light Color Adjustments (`E`)**: Real-time **Brightness, Contrast, Saturation, Grayscale, and Invert** controls integrated into full-resolution Save / Save As
- **Safe Overwrite Save (`Ctrl+S`) & Save As (`Ctrl+Shift+S`)**: Atomic file write with overwrite confirmation dialog; export to PNG, JPEG, WebP, BMP, TIFF, ICO, QOI, or TGA
- **Batch Format Conversion & SIMD Resize (`Ctrl+Shift+B`)**: Convert current image or entire folder to 8 formats (with JPEG quality 75–100%, percentage & max-edge presets, custom output folder, and automatic non-clobber naming)
- **Built-in WYSIWYG Print Preview & Batch Multi-Page Print (`Ctrl+P`)**:
  - Enumerates real installed printers inside the themed dialog
  - Supports **Current / All / Custom** file selection with live `‹ 1 / N ›` page preview
  - Exact millimeter preview for **A4 / A3 / Letter**, **Auto / Portrait / Landscape** per-page orientation, **Contain / Cover**, **Normal / Narrow / None** margins, and **Copies (1–99)**
  - Dispatches a single multi-page print job via `.NET PrintDocument` (plus optional fallback to the classic Windows Print Pictures wizard)
- **EXIF, GPS & AI Generation Metadata (`I`)**:
  - Displays camera, lens, focal length, aperture, shutter speed, ISO, capture date, and **EXIF GPS coordinates with one-click Open in OpenStreetMap**
  - Automatically parses **AI generation prompts & parameters** (Stable Diffusion / Forge / ComfyUI / NovelAI / Midjourney) from PNG `tEXt/zTXt/iTXt`, EXIF, and XMP with **one-click Copy Full Prompt**
- **Real-Time Color Picker (`K`)** & **Copy Image to Clipboard (`Ctrl+C`)**

### In-Window Settings Modal & Windows Integration
- **In-Window Modal Settings (`Ctrl+,`)** (zero extra OS windows, responsive to window size):
  - **General**: Language (English / 简体中文), Dark/Light theme, UI visibility toggles, **Reopen last viewed image on direct startup**, Frameless mode persistence, Slideshow interval, built-in/plugin Codecs manager, and **Configuration Backup / Restore / Reset to Defaults**
  - **File Associations & Context Menu (Independent)**: Per-user HKCU registration without Admin privileges (`simage.exe --register` / `--unregister` CLI also supported)
  - **Shortcuts**: Complete keyboard & mouse reference (`?` or `F1`)
  - **About & Silent Updates**: Rate-limit-free GitHub release detection, **SHA-256 verification** against `SHA256SUMS.txt`, and **one-click silent Windows upgrade**

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+O` / `Ctrl+Shift+O` | Open image / Open folder (drag-and-drop also supported) |
| `Ctrl+S` / `Ctrl+Shift+S` | Overwrite Save (with confirm) / Save As |
| `Ctrl+P` | Built-in WYSIWYG Print Preview & Batch Print |
| `Ctrl+Shift+B` | Batch Format Conversion & Resize |
| `Ctrl+C` / `Ctrl+Shift+C` | Copy image to clipboard / Copy full file path |
| `F2` / Double-click filename | Rename current file (locks original extension) |
| `←` / `→` / `Backspace` | Previous / Next image |
| `Space` | Play/Pause animated GIF/WebP (or Next image on static images) |
| `Home` / `End` | First / Last image |
| `Mouse Wheel` / `+` / `-` | Zoom in / Zoom out |
| `0` or `F` / `1` / `Double-Click` | Fit to window / Actual size 100% / Toggle |
| `F9` / `F11` / `Alt+Enter` | Window Fit / Frameless Mode / Native Fullscreen |
| `Ctrl+Shift+T` / `Ctrl+Shift+W` | Always on Top / Set as Desktop Wallpaper |
| `Esc` | Close active modal/mode, or close app |
| `L` | Lock zoom level across images |
| `R` or `.` / `Ctrl+L` or `,` | Rotate clockwise / counter-clockwise 90° |
| `H` / `V` | Flip horizontal / vertical |
| `C` / `E` / `K` | Crop mode / Color Adjustments / Color Picker |
| `B` / `G` / `I` | Transparency checkerboard / Thumbnail gallery / Properties & EXIF/AI panel |
| `T` / `S` or `F12` | Toggle Dark/Light theme / Slideshow |
| `Delete` / `Ctrl+E` / `F5` | Move to Recycle Bin (with confirm) / Reveal in Explorer / Reload |
| `Ctrl+,` / `?` or `F1` | Open Settings modal / Shortcuts tab |

---

## Installation

### Microsoft Store (Recommended for Windows)

<a href="https://apps.microsoft.com/detail/9pgzhrfh3ql5">
  <img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get it from Microsoft Store" />
</a>

Install Simage directly from the [Microsoft Store](https://apps.microsoft.com/detail/9pgzhrfh3ql5) for automatic updates on Windows 10 / 11.

### Scoop (Windows x64 & ARM64)

This repository includes a built-in Scoop Bucket ([bucket/simage.json](bucket/simage.json)) supporting both **Windows x64** and **Windows ARM64**:

```powershell
scoop bucket add simage https://github.com/lovebai/Simage
scoop install simage/simage
```

### GitHub Releases (Windows / macOS / Linux)

Download installers (`.exe`, `.dmg`, `.deb`) or portable archives (`.zip`, `.tar.gz`) from [GitHub Releases](https://github.com/lovebai/Simage/releases).

To register the Windows Explorer context menu and default file associations via CLI (for Scoop / portable builds):

```powershell
simage --register
```

---

## Build & Package

```powershell
# Development build & run
cargo +stable-x86_64-pc-windows-gnu build
.\target\debug\simage.exe

# Run unit tests
cargo +stable-x86_64-pc-windows-gnu test

# Build Release binary & portable ZIP
.\packaging\build_release.ps1
```

## Automated Releases (GitHub Actions)

Pushing a version tag triggers [.github/workflows/release.yml](.github/workflows/release.yml) across a full cross-platform matrix (**Windows x64 & ARM64**, **macOS Apple Silicon & Intel**, **Linux x64**) to build installers (`.exe`, `.dmg`, `.deb`), portable archives (`.zip`, `.tar.gz`), and `SHA256SUMS.txt`, publish a GitHub Release, and auto-update `bucket/simage.json`:

```bash
git tag v0.4.0
git push origin v0.4.0
```

> On local Windows machines without the full Windows SDK installed, [.cargo/config.toml](.cargo/config.toml) and [tools/fxc_shim.rs](tools/fxc_shim.rs) compile GPUI D3D11 shaders using the built-in `d3dcompiler_47.dll`.

---

## License

Released under the [GNU General Public License v3.0 (GPL-3.0)](LICENSE).
