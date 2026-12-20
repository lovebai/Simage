//! Native Windows window-management & Explorer integration helpers:
//! - Always-on-Top (`HWND_TOPMOST`)
//! - True Frameless Mode (`F11`, toggles Win32 caption & frame)
//! - Window Fit (`F9`, resizes & centers window to match image within monitor work area)
//! - Per-user HKCU Explorer context menu & file association registration (no Admin required)

use anyhow::Result;
use gpui::Window;

#[cfg(target_os = "windows")]
mod imp {
    use anyhow::{Result, anyhow};
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    use std::process::Command;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, HTCAPTION, HWND_NOTOPMOST,
        HWND_TOPMOST, ICON_BIG, ICON_SMALL, IMAGE_ICON, IsZoomed, LR_DEFAULTSIZE, LR_SHARED,
        LoadImageW, SW_RESTORE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_NCLBUTTONDOWN,
        WM_SETICON, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
    };
    use windows_core::{BOOL, PCWSTR};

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
        let status = Command::new("reg.exe").args(args).status()?;
        if status.success() {
            Ok(())
        } else {
            Err(anyhow!("reg.exe exited with {:?}", status.code()))
        }
    }

    /// Register per-user HKCU Explorer context menu + file associations (no UAC needed).
    pub fn register_windows_integration() -> Result<()> {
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

        // 3. Context menu for all image files + directories
        for key in [
            r"HKCU\Software\Classes\SystemFileAssociations\image\shell\Simage",
            r"HKCU\Software\Classes\Directory\shell\Simage",
        ] {
            run_reg(&["add", key, "/ve", "/d", "Open with Simage", "/f"])?;
            run_reg(&["add", key, "/v", "Icon", "/d", &icon_val, "/f"])?;
            let cmd_key = format!(r"{}\command", key);
            run_reg(&["add", &cmd_key, "/ve", "/d", &open_cmd, "/f"])?;
        }

        // 4. OpenWithProgids + Capabilities for Windows Default Apps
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

        let assoc_exts = [
            ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".ico", ".tif", ".tiff", ".svg",
            ".avif", ".heic", ".heif", ".dng", ".cr2", ".nef", ".arw", ".qoi", ".tga",
        ];
        let fa_key = format!(r"{}\FileAssociations", cap_base);
        for ext in assoc_exts {
            let owp_key = format!(r"HKCU\Software\Classes\{}\OpenWithProgids", ext);
            let _ = run_reg(&["add", &owp_key, "/v", "Simage.Image", "/t", "REG_NONE", "/f"]);
            let _ = run_reg(&["add", &fa_key, "/v", ext, "/d", "Simage.Image", "/f"]);
        }

        Ok(())
    }

    /// Remove per-user HKCU Explorer context menu & file associations.
    pub fn unregister_windows_integration() -> Result<()> {
        for key in [
            r"HKCU\Software\Classes\Simage.Image",
            r"HKCU\Software\Classes\Applications\simage.exe",
            r"HKCU\Software\Classes\SystemFileAssociations\image\shell\Simage",
            r"HKCU\Software\Classes\Directory\shell\Simage",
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
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use anyhow::Result;
    use gpui::Window;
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
    pub fn register_windows_integration() -> Result<()> {
        Ok(())
    }
    pub fn unregister_windows_integration() -> Result<()> {
        Ok(())
    }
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

pub fn register_windows_integration() -> Result<()> {
    imp::register_windows_integration()
}

pub fn unregister_windows_integration() -> Result<()> {
    imp::unregister_windows_integration()
}
