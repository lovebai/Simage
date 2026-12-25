//! Native Windows window-management & Explorer integration helpers:
//! - Always-on-Top (`HWND_TOPMOST`)
//! - True Frameless Mode (`F11`, toggles Win32 caption & frame)
//! - Window Fit (`F9`, resizes & centers window to match image within monitor work area)
//! - Per-user HKCU Explorer context menu & file association registration (no Admin required)

use anyhow::Result;
use gpui::Window;

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub html_url: String,
    pub summary: String,
}

/// Compare two semver-like version strings (e.g. "0.2.2" vs "v0.3.0").
/// Returns true if `latest` is strictly newer than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches(['v', 'V'])
            .split(['.', '-', '+'])
            .take(3)
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let cur = parse(current);
    let lat = parse(latest);
    let len = cur.len().max(lat.len());
    for i in 0..len {
        let c = *cur.get(i).unwrap_or(&0);
        let l = *lat.get(i).unwrap_or(&0);
        if l > c {
            return true;
        }
        if l < c {
            return false;
        }
    }
    false
}

/// Compute an aspect-ratio-preserving centered destination rectangle `(x, y, w, h)`
/// to fit an image `(img_w, img_h)` inside a printable page `(page_w, page_h)`.
pub fn compute_print_fit_rect(
    img_w: u32,
    img_h: u32,
    page_w: i32,
    page_h: i32,
) -> (i32, i32, i32, i32) {
    if img_w == 0 || img_h == 0 || page_w <= 0 || page_h <= 0 {
        return (0, 0, 0, 0);
    }
    let scale = (page_w as f64 / img_w as f64).min(page_h as f64 / img_h as f64);
    let dst_w = ((img_w as f64 * scale).round() as i32).clamp(1, page_w);
    let dst_h = ((img_h as f64 * scale).round() as i32).clamp(1, page_h);
    let dst_x = (page_w - dst_w) / 2;
    let dst_y = (page_h - dst_h) / 2;
    (dst_x, dst_y, dst_w, dst_h)
}

#[cfg(target_os = "windows")]
mod imp {
    use anyhow::{Result, anyhow};
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::process::Command;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, LPARAM, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GetDIBits, GetDeviceCaps, GetMonitorInfoW, GetObjectW, HALFTONE,
        HGDIOBJ, HORZRES, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, SRCCOPY,
        SetBrushOrgEx, SetStretchBltMode, StretchDIBits, VERTRES,
    };
    use windows::Win32::Storage::Xps::{DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GetProcessHeap, GlobalAlloc, GlobalLock, GlobalUnlock, HEAP_FLAGS,
        HeapCompact, SETPROCESSWORKINGSETSIZEEX_FLAGS, SetProcessWorkingSetSizeEx,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::Win32::UI::Controls::Dialogs::{
        PD_NOPAGENUMS, PD_NOSELECTION, PD_RETURNDC, PRINTDLGW, PrintDlgW,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SEE_MASK_CLASSNAME, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC,
        SHCreateItemFromParsingName, SHELLEXECUTEINFOW, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY,
        ShellExecuteExW, ShellExecuteW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, HTCAPTION, HWND_NOTOPMOST,
        HWND_TOPMOST, ICON_BIG, ICON_SMALL, IMAGE_ICON, IsZoomed, LR_DEFAULTSIZE, LR_SHARED,
        LoadImageW, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SW_RESTORE,
        SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW,
        WM_NCLBUTTONDOWN, WM_SETICON, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
        WS_THICKFRAME,
    };
    use windows_core::{BOOL, PCWSTR};

    struct ComGuard {
        initialized: bool,
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.initialized {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    thread_local! {
        static COM_GUARD: ComGuard = unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            ComGuard {
                initialized: hr.is_ok(),
            }
        };
    }

    pub fn ensure_com_initialized() {
        COM_GUARD.with(|_| {});
    }

    /// Compact the Windows process heap and gently trim unused physical pages from the working set.
    pub fn trim_process_working_set() {
        unsafe {
            if let Ok(heap) = GetProcessHeap() {
                let _ = HeapCompact(heap, HEAP_FLAGS(0));
            }
            let _ = SetProcessWorkingSetSizeEx(
                GetCurrentProcess(),
                usize::MAX,
                usize::MAX,
                SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
            );
        }
    }

    fn hwnd_from_window(window: &Window) -> Option<HWND> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(win32) => {
                let raw = win32.hwnd.get() as *mut c_void;
                Some(HWND(raw))
            }
            _ => None,
        }
    }

    /// Apply the embedded resource ID `1` icon (`assets/simage.ico`) to the window titlebar & taskbar.
    pub fn set_window_icon(window: &Window) {
        let Some(hwnd) = hwnd_from_window(window) else {
            return;
        };
        unsafe {
            let Ok(hinst) = GetModuleHandleW(None) else {
                return;
            };
            let res_id = PCWSTR(1usize as *const u16);
            if let Ok(icon_big) = LoadImageW(
                Some(hinst.into()),
                res_id,
                IMAGE_ICON,
                48,
                48,
                LR_SHARED,
            ) {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_BIG as usize)),
                    Some(LPARAM(icon_big.0 as isize)),
                );
            }
            if let Ok(icon_small) = LoadImageW(
                Some(hinst.into()),
                res_id,
                IMAGE_ICON,
                16,
                16,
                LR_SHARED | LR_DEFAULTSIZE,
            ) {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(icon_small.0 as isize)),
                );
            }
        }
    }

    pub fn raw_hwnd_from_window(window: &Window) -> Option<isize> {
        hwnd_from_window(window).map(|h| h.0 as isize)
    }

    pub fn set_hwnd_dark_mode(raw_hwnd: isize, dark: bool) {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let value = BOOL::from(dark);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const value).cast(),
                std::mem::size_of::<BOOL>() as u32,
            );
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn set_window_dark_mode(window: &Window, dark: bool) {
        if let Some(raw) = raw_hwnd_from_window(window) {
            set_hwnd_dark_mode(raw, dark);
        }
    }

    pub fn start_window_drag(window: &Window) {
        let Some(hwnd) = hwnd_from_window(window) else {
            return;
        };
        unsafe {
            let _ = ReleaseCapture();
            let _ = SendMessageW(
                hwnd,
                WM_NCLBUTTONDOWN,
                Some(WPARAM(HTCAPTION as usize)),
                Some(LPARAM(0)),
            );
        }
    }

    pub fn set_always_on_top(window: &Window, topmost: bool) {
        let Some(hwnd) = hwnd_from_window(window) else {
            return;
        };
        let insert_after = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(insert_after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn set_hwnd_frameless(raw_hwnd: isize, frameless: bool) {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let chrome_mask = (WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0
            | WS_SYSMENU.0) as isize;
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = if frameless {
                style & !chrome_mask
            } else {
                style | chrome_mask
            };
            SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn fit_hwnd_to_image_size(
        raw_hwnd: isize,
        scale: f32,
        img_w: f32,
        img_h: f32,
        chrome_w: f32,
        chrome_h: f32,
        frameless: bool,
    ) {
        let hwnd = HWND(raw_hwnd as *mut c_void);

        unsafe {
            if IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }

            let mut win_rect = RECT::default();
            let mut cli_rect = RECT::default();
            if GetWindowRect(hwnd, &mut win_rect).is_err()
                || GetClientRect(hwnd, &mut cli_rect).is_err()
            {
                return;
            }

            let (nc_w, nc_h) = if frameless {
                (0, 0)
            } else {
                (
                    (win_rect.right - win_rect.left) - (cli_rect.right - cli_rect.left),
                    (win_rect.bottom - win_rect.top) - (cli_rect.bottom - cli_rect.top),
                )
            };

            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let work = if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                mi.rcWork
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                }
            };

            let max_w = ((work.right - work.left) as f32 * 0.94) as i32;
            let max_h = ((work.bottom - work.top) as f32 * 0.94) as i32;
            let min_w = if frameless {
                (160.0 * scale) as i32
            } else {
                (480.0 * scale) as i32
            };
            let min_h = if frameless {
                (120.0 * scale) as i32
            } else {
                (320.0 * scale) as i32
            };

            let chrome_w_px = (chrome_w * scale).round() as i32;
            let chrome_h_px = (chrome_h * scale).round() as i32;
            let avail_img_w = (max_w - nc_w - chrome_w_px).max(64) as f32;
            let avail_img_h = (max_h - nc_h - chrome_h_px).max(64) as f32;

            let mut fit_img_w = img_w * scale;
            let mut fit_img_h = img_h * scale;
            if fit_img_w > avail_img_w || fit_img_h > avail_img_h {
                let ratio = (avail_img_w / fit_img_w.max(1.0))
                    .min(avail_img_h / fit_img_h.max(1.0));
                fit_img_w *= ratio;
                fit_img_h *= ratio;
            }

            let new_w = (fit_img_w.round() as i32 + chrome_w_px + nc_w).clamp(min_w, max_w);
            let new_h = (fit_img_h.round() as i32 + chrome_h_px + nc_h).clamp(min_h, max_h);

            let cur_cx = (win_rect.left + win_rect.right) / 2;
            let cur_cy = (win_rect.top + win_rect.bottom) / 2;
            let mut new_x = cur_cx - new_w / 2;
            let mut new_y = cur_cy - new_h / 2;
            new_x = new_x.clamp(work.left, (work.right - new_w).max(work.left));
            new_y = new_y.clamp(work.top, (work.bottom - new_h).max(work.top));

            let _ = SetWindowPos(
                hwnd,
                None,
                new_x,
                new_y,
                new_w,
                new_h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    fn run_reg(args: &[&str]) -> Result<()> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let status = Command::new("reg.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(anyhow!("reg.exe exited with {:?}", status.code()))
        }
    }

    /// Register per-user HKCU Explorer context menu ("Open with Simage" for images & folders).
    pub fn register_context_menu() -> Result<()> {
        let exe = std::env::current_exe()?;
        let exe_str = exe.to_string_lossy().to_string();
        let open_cmd = format!("\"{}\" \"%1\"", exe_str);
        let icon_val = format!("\"{}\",0", exe_str);

        for key in [
            r"HKCU\Software\Classes\SystemFileAssociations\image\shell\Simage",
            r"HKCU\Software\Classes\Directory\shell\Simage",
        ] {
            run_reg(&["add", key, "/ve", "/d", "Open with Simage", "/f"])?;
            run_reg(&["add", key, "/v", "Icon", "/d", &icon_val, "/f"])?;
            let cmd_key = format!(r"{}\command", key);
            run_reg(&["add", &cmd_key, "/ve", "/d", &open_cmd, "/f"])?;
        }
        Ok(())
    }

    /// Remove per-user HKCU Explorer context menu entries.
    pub fn unregister_context_menu() -> Result<()> {
        for key in [
            r"HKCU\Software\Classes\SystemFileAssociations\image\shell\Simage",
            r"HKCU\Software\Classes\Directory\shell\Simage",
        ] {
            let _ = run_reg(&["delete", key, "/f"]);
        }
        Ok(())
    }

    /// Register per-user HKCU file associations (ProgID, OpenWithProgids, Default Apps Capabilities) for selected extensions.
    pub fn register_file_associations(exts: &[String]) -> Result<()> {
        let exe = std::env::current_exe()?;
        let exe_str = exe.to_string_lossy().to_string();
        let open_cmd = format!("\"{}\" \"%1\"", exe_str);
        let icon_val = format!("\"{}\",0", exe_str);

        // 1. ProgID: HKCU\Software\Classes\Simage.Image
        run_reg(&[
            "add",
            r"HKCU\Software\Classes\Simage.Image",
            "/ve",
            "/d",
            "Simage Image",
            "/f",
        ])?;
        run_reg(&[
            "add",
            r"HKCU\Software\Classes\Simage.Image\DefaultIcon",
            "/ve",
            "/d",
            &icon_val,
            "/f",
        ])?;
        run_reg(&[
            "add",
            r"HKCU\Software\Classes\Simage.Image\shell\open\command",
            "/ve",
            "/d",
            &open_cmd,
            "/f",
        ])?;

        // 2. Application entry in HKCU\Software\Classes\Applications\simage.exe
        run_reg(&[
            "add",
            r"HKCU\Software\Classes\Applications\simage.exe",
            "/v",
            "FriendlyAppName",
            "/d",
            "Simage",
            "/f",
        ])?;
        run_reg(&[
            "add",
            r"HKCU\Software\Classes\Applications\simage.exe\shell\open\command",
            "/ve",
            "/d",
            &open_cmd,
            "/f",
        ])?;

        // 3. OpenWithProgids + Capabilities for Windows Default Apps
        let cap_base = r"HKCU\Software\Simage\Capabilities";
        run_reg(&[
            "add",
            cap_base,
            "/v",
            "ApplicationName",
            "/d",
            "Simage",
            "/f",
        ])?;
        run_reg(&[
            "add",
            cap_base,
            "/v",
            "ApplicationDescription",
            "/d",
            "Fast GPU-accelerated image viewer inspired by ImageGlass",
            "/f",
        ])?;
        run_reg(&[
            "add",
            r"HKCU\Software\RegisteredApplications",
            "/v",
            "Simage",
            "/d",
            r"Software\Simage\Capabilities",
            "/f",
        ])?;

        // Clear previous FileAssociations & OpenWithProgids before writing the selected set
        let fa_key = format!(r"{}\FileAssociations", cap_base);
        let _ = run_reg(&["delete", &fa_key, "/f"]);
        for default_ext in crate::config::DEFAULT_ASSOCIATED_EXTENSIONS {
            let owp_key = format!(r"HKCU\Software\Classes\{}\OpenWithProgids", default_ext);
            let _ = run_reg(&["delete", &owp_key, "/v", "Simage.Image", "/f"]);
        }

        for raw_ext in exts {
            let ext = if raw_ext.starts_with('.') {
                raw_ext.to_ascii_lowercase()
            } else {
                format!(".{}", raw_ext.to_ascii_lowercase())
            };
            let owp_key = format!(r"HKCU\Software\Classes\{}\OpenWithProgids", ext);
            let _ = run_reg(&["add", &owp_key, "/v", "Simage.Image", "/t", "REG_NONE", "/f"]);
            let _ = run_reg(&["add", &fa_key, "/v", &ext, "/d", "Simage.Image", "/f"]);
        }

        Ok(())
    }

    /// Remove per-user HKCU file association entries.
    pub fn unregister_file_associations() -> Result<()> {
        for default_ext in crate::config::DEFAULT_ASSOCIATED_EXTENSIONS {
            let owp_key = format!(r"HKCU\Software\Classes\{}\OpenWithProgids", default_ext);
            let _ = run_reg(&["delete", &owp_key, "/v", "Simage.Image", "/f"]);
        }
        for key in [
            r"HKCU\Software\Classes\Simage.Image",
            r"HKCU\Software\Classes\Applications\simage.exe",
            r"HKCU\Software\Simage",
        ] {
            let _ = run_reg(&["delete", key, "/f"]);
        }
        let _ = run_reg(&[
            "delete",
            r"HKCU\Software\RegisteredApplications",
            "/v",
            "Simage",
            "/f",
        ]);
        Ok(())
    }

    /// Register both context menu and default file associations (used by `--register`).
    pub fn register_windows_integration() -> Result<()> {
        register_context_menu()?;
        let exts: Vec<String> = crate::config::DEFAULT_ASSOCIATED_EXTENSIONS
            .iter()
            .map(|s| s.to_string())
            .collect();
        register_file_associations(&exts)
    }

    pub fn open_windows_default_apps() {
        let _ = Command::new("explorer").arg("ms-settings:defaultapps").spawn();
    }

    pub fn check_github_latest_release(repo_api_url: &str) -> Result<super::ReleaseInfo> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let output = Command::new("curl.exe")
            .args([
                "-fsSL",
                "--max-time",
                "12",
                "-H",
                "Accept: application/vnd.github+json",
                "-H",
                "User-Agent: Simage-UpdateChecker",
                repo_api_url,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(anyhow!(if stderr.is_empty() {
                format!("HTTP request failed ({})", output.status)
            } else {
                stderr
            }));
        }

        let val: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        let tag_name = val
            .get("tag_name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing tag_name in GitHub API response"))?
            .to_string();
        let html_url = val
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or("https://github.com/lovebai/Simage/releases")
            .to_string();
        let summary = val
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(&tag_name)
            .to_string();

        Ok(super::ReleaseInfo {
            tag_name,
            html_url,
            summary,
        })
    }

    /// Copy a 32-bit BGRA image directly to the Windows clipboard as `CF_DIB` (universal bottom-up 32bpp).
    pub fn copy_bgra_to_clipboard(width: u32, height: u32, bgra: &[u8]) -> Result<()> {
        const CF_DIB: u32 = 8;
        let pixel_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| anyhow!("Image dimensions overflow"))?;
        if width == 0 || height == 0 || bgra.len() < pixel_bytes {
            return Err(anyhow!("Invalid image buffer for clipboard"));
        }

        let header = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: height as i32,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: pixel_bytes as u32,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };

        let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
        let total_size = header_size + pixel_bytes;

        unsafe {
            let hmem = GlobalAlloc(GMEM_MOVEABLE, total_size)?;
            let ptr = GlobalLock(hmem) as *mut u8;
            if ptr.is_null() {
                let _ = GlobalFree(Some(hmem));
                return Err(anyhow!("GlobalLock failed"));
            }

            std::ptr::copy_nonoverlapping(
                (&header as *const BITMAPINFOHEADER).cast::<u8>(),
                ptr,
                header_size,
            );

            let stride = (width as usize) * 4;
            let dst_pixels = ptr.add(header_size);
            for y in 0..(height as usize) {
                let src_row = bgra.as_ptr().add((height as usize - 1 - y) * stride);
                let dst_row = dst_pixels.add(y * stride);
                std::ptr::copy_nonoverlapping(src_row, dst_row, stride);
            }
            let _ = GlobalUnlock(hmem);

            if OpenClipboard(None).is_err() {
                let _ = GlobalFree(Some(hmem));
                return Err(anyhow!("Failed to open Windows clipboard"));
            }
            let _ = EmptyClipboard();
            let set_res = SetClipboardData(CF_DIB, Some(HANDLE(hmem.0)));
            let _ = CloseClipboard();
            if set_res.is_err() {
                let _ = GlobalFree(Some(hmem));
                return Err(anyhow!("SetClipboardData failed"));
            }
        }
        Ok(())
    }

    /// Ultra-fast OS-cached thumbnail extraction via Windows Shell (`IShellItemImageFactory`).
    /// Returns top-down 32bpp BGRA bytes directly ready for GPUI `RenderImage` in < 1ms when cached.
    pub fn extract_shell_thumbnail_bgra(path: &Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            ensure_com_initialized();
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
            let hbmp = factory
                .GetImage(
                    SIZE {
                        cx: max_dim as i32,
                        cy: max_dim as i32,
                    },
                    SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK,
                )
                .ok()?;

            let mut bm = BITMAP::default();
            let got = GetObjectW(
                HGDIOBJ(hbmp.0),
                std::mem::size_of::<BITMAP>() as i32,
                Some((&mut bm as *mut BITMAP).cast()),
            );
            if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
                let _ = DeleteObject(HGDIOBJ(hbmp.0));
                return None;
            }

            let w = bm.bmWidth as u32;
            let h = bm.bmHeight as u32;
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    // Negative height = top-down BGRA directly matching GPUI RenderImage
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            let hdc = CreateCompatibleDC(None);
            let lines = GetDIBits(
                hdc,
                hbmp,
                0,
                h,
                Some(bgra.as_mut_ptr().cast()),
                &mut bi,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(hdc);
            let _ = DeleteObject(HGDIOBJ(hbmp.0));

            if lines == 0 {
                return None;
            }

            // Windows Shell bitmaps for opaque JPEGs/BMPs often leave alpha byte as 0; normalize to 255
            let all_alpha_zero = bgra.chunks_exact(4).all(|px| px[3] == 0);
            if all_alpha_zero {
                for px in bgra.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }

            Some((w, h, bgra))
        }
    }

    /// Set the Windows desktop wallpaper to `path` (standard BMP/JPG/PNG file).
    pub fn set_desktop_wallpaper(path: &Path) -> Result<()> {
        let clean = crate::library::clean_display_path(path);
        let wide: Vec<u16> = std::ffi::OsStr::new(&clean)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(wide.as_ptr() as *mut c_void),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )?;
        }
        Ok(())
    }

    /// Open the native Windows Print Pictures wizard (`SystemFileAssociations\image\shell\print`)
    /// via `ShellExecuteExW` with `SEE_MASK_CLASSNAME | SEE_MASK_NOASYNC`.
    /// Using `SEE_MASK_CLASSNAME` bypasses custom file-extension ProgIDs (such as Simage itself),
    /// and `SEE_MASK_NOASYNC` keeps the STA apartment alive until the wizard finishes.
    fn open_windows_print_photos_wizard(path: &Path) -> Result<()> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let clean = crate::library::clean_display_path(&canonical);
        let wide_file: Vec<u16> = std::ffi::OsStr::new(&clean)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let wide_verb: Vec<u16> = "print\0".encode_utf16().collect();
        let wide_class: Vec<u16> = "SystemFileAssociations\\image\0".encode_utf16().collect();

        unsafe {
            let co_init =
                CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
            let mut sei = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_CLASSNAME | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                lpVerb: PCWSTR(wide_verb.as_ptr()),
                lpFile: PCWSTR(wide_file.as_ptr()),
                lpClass: PCWSTR(wide_class.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let res = ShellExecuteExW(&mut sei);
            if co_init {
                CoUninitialize();
            }
            res?;
            Ok(())
        }
    }

    /// Fallback: print an RGBA8 image via Win32 `PrintDlgW` + GDI `StretchDIBits`.
    /// Returns `Ok(true)` if printed, `Ok(false)` if cancelled by user.
    fn print_rgba_via_gdi_dialog(
        width: u32,
        height: u32,
        rgba: &[u8],
        doc_name: &str,
    ) -> Result<bool> {
        let needed = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| anyhow!("Image dimensions overflow"))?;
        if width == 0 || height == 0 || rgba.len() < needed {
            return Err(anyhow!("Invalid image buffer for GDI print"));
        }

        // Convert RGBA -> BGRA composited over white paper background
        let mut bgra = vec![0u8; needed];
        for (src, dst) in rgba[..needed]
            .chunks_exact(4)
            .zip(bgra.chunks_exact_mut(4))
        {
            let a = src[3] as u32;
            let inv_a = 255 - a;
            let r = ((src[0] as u32 * a + 255 * inv_a) / 255) as u8;
            let g = ((src[1] as u32 * a + 255 * inv_a) / 255) as u8;
            let b = ((src[2] as u32 * a + 255 * inv_a) / 255) as u8;
            dst[0] = b;
            dst[1] = g;
            dst[2] = r;
            dst[3] = 255;
        }

        let wide_doc: Vec<u16> = std::ffi::OsStr::new(doc_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mut pd = PRINTDLGW {
                lStructSize: std::mem::size_of::<PRINTDLGW>() as u32,
                Flags: PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION,
                ..Default::default()
            };

            if !PrintDlgW(&mut pd).as_bool() {
                return Ok(false);
            }

            let hdc = pd.hDC;
            if hdc.is_invalid() {
                return Err(anyhow!("PrintDlgW returned invalid device context"));
            }

            let print_res = (|| -> Result<()> {
                let page_w = GetDeviceCaps(Some(hdc), HORZRES);
                let page_h = GetDeviceCaps(Some(hdc), VERTRES);
                let (dst_x, dst_y, dst_w, dst_h) =
                    super::compute_print_fit_rect(width, height, page_w, page_h);
                if dst_w <= 0 || dst_h <= 0 {
                    return Err(anyhow!("Printer reported zero printable page size"));
                }

                let doc_info = DOCINFOW {
                    cbSize: std::mem::size_of::<DOCINFOW>() as i32,
                    lpszDocName: PCWSTR(wide_doc.as_ptr()),
                    ..Default::default()
                };

                if StartDocW(hdc, &doc_info) <= 0 {
                    return Err(anyhow!("StartDocW failed"));
                }
                if StartPage(hdc) <= 0 {
                    let _ = EndDoc(hdc);
                    return Err(anyhow!("StartPage failed"));
                }

                let _ = SetStretchBltMode(hdc, HALFTONE);
                let _ = SetBrushOrgEx(hdc, 0, 0, None);

                let bi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: width as i32,
                        // Negative height = top-down DIB
                        biHeight: -(height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };

                let lines = StretchDIBits(
                    hdc,
                    dst_x,
                    dst_y,
                    dst_w,
                    dst_h,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    Some(bgra.as_ptr().cast()),
                    &bi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );

                let _ = EndPage(hdc);
                let _ = EndDoc(hdc);

                if lines <= 0 {
                    return Err(anyhow!("StretchDIBits failed"));
                }
                Ok(())
            })();

            let _ = DeleteDC(hdc);
            if !pd.hDevMode.is_invalid() {
                let _ = GlobalFree(Some(pd.hDevMode));
            }
            if !pd.hDevNames.is_invalid() {
                let _ = GlobalFree(Some(pd.hDevNames));
            }

            print_res.map(|()| true)
        }
    }

    /// Entry point for the isolated `simage --print-file <path> [doc_name]` helper process.
    /// Running `photowiz.dll` (and v4 XPS drivers like Microsoft Print to PDF) in a dedicated
    /// process without GPUI / Direct3D prevents COM/modal-dialog deadlocks in the main viewer.
    pub fn run_print_helper(path: &Path, doc_name: &str) -> Result<()> {
        if open_windows_print_photos_wizard(path).is_ok() {
            return Ok(());
        }
        let img = image::open(path)?.into_rgba8();
        let _ = print_rgba_via_gdi_dialog(img.width(), img.height(), img.as_raw(), doc_name)?;
        Ok(())
    }

    /// Print an image file by spawning an isolated `simage --print-file` helper process so
    /// `photowiz.dll` and v4 XPS drivers (such as Microsoft Print to PDF) never deadlock with
    /// Simage's GPUI window or COM apartments.
    pub fn print_image_file(
        path: &Path,
        doc_name: &str,
        fallback_rgba: Option<(u32, u32, Vec<u8>)>,
    ) -> Result<bool> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let clean = crate::library::clean_display_path(&canonical);

        if let Ok(exe) = std::env::current_exe() {
            if Command::new(exe)
                .arg("--print-file")
                .arg(&clean)
                .arg(doc_name)
                .spawn()
                .is_ok()
            {
                return Ok(true);
            }
        }

        // Last-resort in-process fallback if spawning the helper process failed
        let path_owned = canonical;
        let doc_owned = doc_name.to_string();
        std::thread::spawn(move || -> Result<bool> {
            let (w, h, rgba) = if let Some(buf) = fallback_rgba {
                buf
            } else {
                let img = image::open(&path_owned)?.into_rgba8();
                (img.width(), img.height(), img.into_raw())
            };
            print_rgba_via_gdi_dialog(w, h, &rgba, &doc_owned)
        })
        .join()
        .map_err(|_| anyhow!("Print thread panicked"))?
    }

    pub fn open_url_in_browser(url: &str) {
        let wide_verb: Vec<u16> = "open\0".encode_utf16().collect();
        let wide_url: Vec<u16> = std::ffi::OsStr::new(url)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = ShellExecuteW(
                None,
                PCWSTR(wide_verb.as_ptr()),
                PCWSTR(wide_url.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            );
        }
    }

    /// Remove per-user HKCU Explorer context menu & file associations (used by `--unregister`).
    pub fn unregister_windows_integration() -> Result<()> {
        unregister_context_menu()?;
        unregister_file_associations()
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use anyhow::Result;
    use gpui::Window;
    pub fn ensure_com_initialized() {}
    pub fn raw_hwnd_from_window(_window: &Window) -> Option<isize> {
        None
    }
    pub fn set_window_icon(_window: &Window) {}
    pub fn set_hwnd_dark_mode(_raw_hwnd: isize, _dark: bool) {}
    pub fn set_window_dark_mode(_window: &Window, _dark: bool) {}
    pub fn start_window_drag(_window: &Window) {}
    pub fn set_always_on_top(_window: &Window, _topmost: bool) {}
    pub fn set_hwnd_frameless(_raw_hwnd: isize, _frameless: bool) {}
    pub fn fit_hwnd_to_image_size(
        _raw_hwnd: isize,
        _scale: f32,
        _img_w: f32,
        _img_h: f32,
        _chrome_w: f32,
        _chrome_h: f32,
        _frameless: bool,
    ) {
    }
    pub fn copy_bgra_to_clipboard(_width: u32, _height: u32, _bgra: &[u8]) -> Result<()> {
        Ok(())
    }
    pub fn extract_shell_thumbnail_bgra(
        _path: &std::path::Path,
        _max_dim: u32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    pub fn set_desktop_wallpaper(_path: &std::path::Path) -> Result<()> {
        Ok(())
    }
    pub fn run_print_helper(_path: &std::path::Path, _doc_name: &str) -> Result<()> {
        Err(anyhow::anyhow!("Printing is only implemented on Windows"))
    }
    pub fn print_image_file(
        _path: &std::path::Path,
        _doc_name: &str,
        _fallback_rgba: Option<(u32, u32, Vec<u8>)>,
    ) -> Result<bool> {
        Err(anyhow::anyhow!("Printing is only implemented on Windows"))
    }
    pub fn open_url_in_browser(_url: &str) {}
    pub fn open_windows_default_apps() {}
    pub fn register_context_menu() -> Result<()> {
        Ok(())
    }
    pub fn unregister_context_menu() -> Result<()> {
        Ok(())
    }
    pub fn register_file_associations(_exts: &[String]) -> Result<()> {
        Ok(())
    }
    pub fn unregister_file_associations() -> Result<()> {
        Ok(())
    }
    pub fn register_windows_integration() -> Result<()> {
        Ok(())
    }
    pub fn unregister_windows_integration() -> Result<()> {
        Ok(())
    }
    pub fn check_github_latest_release(_repo_api_url: &str) -> Result<super::ReleaseInfo> {
        Err(anyhow::anyhow!("Not implemented on this platform"))
    }
    pub fn trim_process_working_set() {}
}

pub fn ensure_com_initialized() {
    imp::ensure_com_initialized();
}

pub fn trim_process_working_set() {
    imp::trim_process_working_set();
}

pub fn raw_hwnd_from_window(window: &Window) -> Option<isize> {
    imp::raw_hwnd_from_window(window)
}

pub fn set_window_icon(window: &Window) {
    imp::set_window_icon(window);
}

pub fn set_hwnd_dark_mode(raw_hwnd: isize, dark: bool) {
    imp::set_hwnd_dark_mode(raw_hwnd, dark);
}

pub fn set_window_dark_mode(window: &Window, dark: bool) {
    imp::set_window_dark_mode(window, dark);
}

pub fn start_window_drag(window: &Window) {
    imp::start_window_drag(window);
}

pub fn set_always_on_top(window: &Window, topmost: bool) {
    imp::set_always_on_top(window, topmost);
}

pub fn set_hwnd_frameless(raw_hwnd: isize, frameless: bool) {
    imp::set_hwnd_frameless(raw_hwnd, frameless);
}

pub fn fit_hwnd_to_image_size(
    raw_hwnd: isize,
    scale: f32,
    img_w: f32,
    img_h: f32,
    chrome_w: f32,
    chrome_h: f32,
    frameless: bool,
) {
    imp::fit_hwnd_to_image_size(
        raw_hwnd, scale, img_w, img_h, chrome_w, chrome_h, frameless,
    );
}

pub fn copy_bgra_to_clipboard(width: u32, height: u32, bgra: &[u8]) -> Result<()> {
    imp::copy_bgra_to_clipboard(width, height, bgra)
}

pub fn extract_shell_thumbnail_bgra(path: &std::path::Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    imp::extract_shell_thumbnail_bgra(path, max_dim)
}

pub fn set_desktop_wallpaper(path: &std::path::Path) -> Result<()> {
    imp::set_desktop_wallpaper(path)
}

pub fn run_print_helper(path: &std::path::Path, doc_name: &str) -> Result<()> {
    imp::run_print_helper(path, doc_name)
}

pub fn print_image_file(
    path: &std::path::Path,
    doc_name: &str,
    fallback_rgba: Option<(u32, u32, Vec<u8>)>,
) -> Result<bool> {
    imp::print_image_file(path, doc_name, fallback_rgba)
}

pub fn open_url_in_browser(url: &str) {
    imp::open_url_in_browser(url);
}

pub fn open_windows_default_apps() {
    imp::open_windows_default_apps();
}

pub fn register_context_menu() -> Result<()> {
    imp::register_context_menu()
}

pub fn unregister_context_menu() -> Result<()> {
    imp::unregister_context_menu()
}

pub fn register_file_associations(exts: &[String]) -> Result<()> {
    imp::register_file_associations(exts)
}

pub fn unregister_file_associations() -> Result<()> {
    imp::unregister_file_associations()
}

pub fn register_windows_integration() -> Result<()> {
    imp::register_windows_integration()
}

pub fn unregister_windows_integration() -> Result<()> {
    imp::unregister_windows_integration()
}

pub fn check_github_latest_release(repo_api_url: &str) -> Result<ReleaseInfo> {
    imp::check_github_latest_release(repo_api_url)
}

#[cfg(test)]
mod tests {
    use super::{compute_print_fit_rect, is_newer_version};

    #[test]
    fn test_is_newer_version() {
        assert!(is_newer_version("0.2.0", "v0.3.0"));
        assert!(is_newer_version("0.3.0", "0.3.1"));
        assert!(is_newer_version("0.3.0", "V1.0.0"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
        assert!(!is_newer_version("0.3.1", "0.3.0"));
        assert!(!is_newer_version("1.0.0", "0.9.9"));
    }

    #[test]
    fn test_compute_print_fit_rect() {
        // Landscape image on portrait A4-like page (2000 x 3000)
        assert_eq!(compute_print_fit_rect(1000, 500, 2000, 3000), (0, 1000, 2000, 1000));
        // Portrait image on landscape page (3000 x 2000)
        assert_eq!(compute_print_fit_rect(500, 1000, 3000, 2000), (1000, 0, 1000, 2000));
        // Invalid dimensions
        assert_eq!(compute_print_fit_rect(0, 100, 2000, 3000), (0, 0, 0, 0));
        assert_eq!(compute_print_fit_rect(100, 100, 0, 3000), (0, 0, 0, 0));
    }
}
