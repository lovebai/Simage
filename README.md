# Simage

A fast, modern, GPU-accelerated image viewer inspired by **ImageGlass**, built with **Rust** and **GPUI 0.3**.

## Features (v0.1.0)

- **Multi-format decoding**: PNG, JPEG, GIF (including animated GIF playback), WebP, BMP, ICO, TIFF, TGA, QOI, PNM, HDR, EXR, Farbfeld — with automatic EXIF orientation handling.
- **Fast folder browsing**: Natural filename sorting (Explorer-style), async background decoding, LRU image cache, and adjacent image prefetching.
- **Viewport & Zoom**: Mouse wheel zoom, click-and-drag panning, double-click Fit ↔ 100% toggle, Fit to Window, Actual Size (1:1), and Zoom Lock across images.
- **Image Transforms**: Rotate left/right 90°, flip horizontal/vertical.
- **ImageGlass-inspired UI**:
  - Top toolbar with Dark / Light themes
  - Transparency checkerboard toggle (`B`)
  - Bottom thumbnail gallery strip (`G`)
  - Right image properties drawer (`I`)
  - Fullscreen frameless mode (`F11`)
  - Slideshow mode (`S` / `F12`)
  - Drag & drop files/folders onto the window, or pass a path on the command line
  - Safe delete to OS Recycle Bin (`Delete`) & Reveal in Explorer (`Ctrl+E`)

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+O` / `Ctrl+Shift+O` | Open image / Open folder |
| `←` / `→` / `Space` / `Backspace` | Previous / Next image |
| `Home` / `End` | First / Last image |
| `Mouse Wheel` / `+` / `-` | Zoom in / Zoom out |
| `0` / `F` | Fit to window |
| `1` | Actual size (100%) |
| `Double-Click` | Toggle Fit ↔ 100% |
| `L` | Lock zoom across images |
| `R` / `.` | Rotate clockwise 90° |
| `Ctrl+L` / `,` | Rotate counter-clockwise 90° |
| `H` / `V` | Flip horizontal / vertical |
| `B` | Toggle transparency checkerboard |
| `G` | Toggle bottom thumbnail gallery |
| `I` | Toggle right image properties panel |
| `T` | Toggle Dark / Light theme |
| `S` / `F12` | Toggle slideshow |
| `F11` | Toggle fullscreen frameless mode |
| `F5` | Reload current image |
| `Delete` | Move to Recycle Bin |
| `Ctrl+E` | Reveal in Explorer |
| `Ctrl+Shift+C` | Copy full path |
| `F1` / `?` | Toggle shortcuts help |

## Build & Run

```powershell
# Debug build
cargo +stable-x86_64-pc-windows-gnu build

# Run (optionally pass an image or folder path)
.\target\debug\simage.exe
.\target\debug\simage.exe "C:\path\to\photo.png"

# Release build (optimized, no console window)
cargo +stable-x86_64-pc-windows-gnu build --release
```

> Note: If the Windows SDK (`fxc.exe`) is not installed, `tools/fxc_shim.rs` provides a lightweight wrapper around Windows' built-in `d3dcompiler_47.dll`, configured automatically via `.cargo/config.toml`.
