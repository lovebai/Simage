# Simage v0.2.0

A fast, modern, GPU-accelerated image viewer inspired by **ImageGlass**, built with **Rust** and **GPUI 0.3**.

## Features

- **Wide Format Support**:
  - Standard & animated raster: PNG, JPEG, GIF (animated), WebP, BMP, ICO, TIFF, TGA, QOI, PNM, HDR, EXR, Farbfeld (with automatic EXIF orientation)
  - Vector graphics: **SVG / SVGZ** via `usvg` + `resvg`
  - Next-gen formats: **AVIF / HEIC / HEIF / JXR** via native Windows Imaging Component (WIC) + optional ImageMagick/FFmpeg fallback
  - Camera RAW: **DNG, CR2, CR3, NEF, ARW, ORF, RW2, PEF, RAF, SRW...** via pure-Rust `rawloader` + WIC fallback
- **Viewport & Window Controls**:
  - Smooth scroll-wheel zoom, click-and-drag pan, double-click Fit ↔ 100%, Zoom Lock (`L`)
  - **Window Fit (`F9`)**: automatically resizes & centers the window to tightly fit the image within the current monitor work area
  - **True Frameless Mode (`F11`)**: removes OS titlebar/borders and UI chrome; press `F11` or `Esc` to restore (`Alt+Enter` for OS fullscreen)
  - **Always on Top (`Ctrl+Shift+T`)**: pins window above all other windows
- **Editing & Inspection Tools**:
  - Rotate 90° (`R` / `,`), Flip H/V (`H` / `V`)
  - **Interactive Crop (`C`)** with aspect ratio presets (`Free`, `1:1`, `4:3`, `16:9`, `3:2`), Apply Crop, and Save Cropped As
  - **Save As (`Ctrl+S`)**: export transformed/cropped images to PNG, JPEG, WebP, BMP, TIFF, ICO, QOI
  - **Real-time Color Picker (`K`)**: hover to inspect pixel coordinates, HEX, RGB/RGBA, HSL; click to copy HEX
- **UI & Customization**:
  - Crisp **SVG vector toolbar icons**
  - **Bilingual UI (简体中文 / English)** with one-click toggle (`中 / EN`)
  - Dark & Light themes (`T`), transparency checkerboard (`B`), bottom thumbnail gallery (`G`), right image properties drawer (`I`), slideshow (`S` / `F12`)
  - **Persistent configuration** automatically saved to `%APPDATA%\Simage\config.json`
- **Windows Integration & Packaging**:
  - One-click Explorer right-click menu & file association registration inside Help (`?`) or via `simage.exe --register` / `--unregister`
  - Ready-to-use packaging scripts in `packaging/` (`build_release.ps1`, `register_associations.ps1`, `unregister_associations.ps1`, `Simage.iss` Inno Setup script)

## Build & Package

```powershell
# Debug build
cargo +stable-x86_64-pc-windows-gnu build

# Release build & portable ZIP package (outputs to dist/Simage-v0.2.0-win64.zip)
.\packaging\build_release.ps1

# Register / Unregister Windows Explorer Context Menu & File Associations
.\packaging\register_associations.ps1
.\packaging\unregister_associations.ps1
```
