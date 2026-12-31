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
    pub installer_url: Option<String>,
    pub installer_name: Option<String>,
    pub sha256sums_url: Option<String>,
}

/// Pure-Rust FIPS 180-4 SHA-256 digest (returns lowercase 64-char hex string).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{:08x}", word));
    }
    out
}

/// Extract expected SHA-256 hex digest for `filename` from a `SHA256SUMS.txt` file.
pub fn parse_sha256sums_for_file(content: &str, filename: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(filename)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn installer_arch_suffix() -> &'static str {
    #[cfg(target_arch = "aarch64")]
    {
        "win-arm64"
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        "win64"
    }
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
fn to_wide_null_helper(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Returns true if `path` lies inside the ACL-restricted `Program Files\WindowsApps` directory
/// (distinct from `%LOCALAPPDATA%\Microsoft\WindowsApps` execution aliases).
pub(crate) fn is_windows_apps_install_path(path: &std::path::Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    contains_restricted_windows_apps_path(&lower)
}

/// Returns true if a registry value / command line string references the ACL-restricted
/// `Program Files\WindowsApps` package folder (not `%LOCALAPPDATA%\Microsoft\WindowsApps`).
pub(crate) fn contains_restricted_windows_apps_path(text: &str) -> bool {
    let normalized = text.to_ascii_lowercase().replace('/', "\\");
    normalized.contains("\\program files\\windowsapps\\")
}

/// Compute the MSIX AppExecutionAlias path (`%LOCALAPPDATA%\Microsoft\WindowsApps\simage.exe`).
pub(crate) fn msix_execution_alias_path_from_local_app_data(
    local_app_data: &std::path::Path,
) -> std::path::PathBuf {
    local_app_data
        .join("Microsoft")
        .join("WindowsApps")
        .join("simage.exe")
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
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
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
    use windows_core::{BOOL, PCSTR, PCWSTR};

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

    fn query_reg_default_value(key: &str) -> Option<String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let out = Command::new("reg.exe")
            .args(["query", key, "/ve"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    }

    /// Detect whether the current process is running inside an MSIX / Microsoft Store package.
    pub fn is_packaged_msix() -> bool {
        static IS_PACKAGED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *IS_PACKAGED.get_or_init(|| {
            type GetCurrentPackageFullNameFn =
                unsafe extern "system" fn(*mut u32, *mut u16) -> i32;
            const APPMODEL_ERROR_NO_PACKAGE: i32 = 15700;

            unsafe {
                let k32 = super::to_wide_null_helper("kernel32.dll");
                if let Ok(module) = GetModuleHandleW(PCWSTR(k32.as_ptr())) {
                    if let Some(proc_fn) =
                        GetProcAddress(module, PCSTR(c"GetCurrentPackageFullName".as_ptr() as *const u8))
                    {
                        let get_pkg: GetCurrentPackageFullNameFn = std::mem::transmute(proc_fn);
                        let mut len: u32 = 0;
                        let rc = get_pkg(&mut len, std::ptr::null_mut());
                        return rc != APPMODEL_ERROR_NO_PACKAGE;
                    }
                }
            }

            std::env::current_exe()
                .map(|p| super::is_windows_apps_install_path(&p))
                .unwrap_or(false)
        })
    }

    /// Resolve an executable path that external processes (such as Explorer) are allowed to invoke.
    /// For MSIX packages, `C:\Program Files\WindowsApps\...\simage.exe` cannot be launched directly
    /// by Explorer via HKCU shell commands; we must use the MSIX AppExecutionAlias instead.
    fn resolve_external_launch_exe() -> Result<std::path::PathBuf> {
        if is_packaged_msix() {
            if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
                return Ok(super::msix_execution_alias_path_from_local_app_data(
                    Path::new(&local_app_data),
                ));
            }
        }
        Ok(std::env::current_exe()?)
    }

    /// Self-heal any legacy HKCU registry commands that point directly into the ACL-restricted
    /// `Program Files\WindowsApps` directory (which causes "Windows cannot access the specified
    /// device, path, or file" when double-clicking or right-clicking images).
    pub fn cleanup_stale_msix_registry_entries() {
        if !is_packaged_msix() {
            return;
        }

        let has_broken_assoc = [
            r"HKCU\Software\Classes\Simage.Image\shell\open\command",
            r"HKCU\Software\Classes\Applications\simage.exe\shell\open\command",
        ]
        .iter()
        .any(|key| {
            query_reg_default_value(key)
                .map(|val| super::contains_restricted_windows_apps_path(&val))
                .unwrap_or(false)
        });

        if has_broken_assoc {
            let _ = unregister_file_associations();
        }

        let has_broken_ctx = [
            r"HKCU\Software\Classes\SystemFileAssociations\image\shell\Simage\command",
            r"HKCU\Software\Classes\Directory\shell\Simage\command",
        ]
        .iter()
        .any(|key| {
            query_reg_default_value(key)
                .map(|val| super::contains_restricted_windows_apps_path(&val))
                .unwrap_or(false)
        });

        if has_broken_ctx {
            let _ = register_context_menu();
        }
    }

    /// Register per-user HKCU Explorer context menu ("Open with Simage" for images & folders).
    pub fn register_context_menu() -> Result<()> {
        let launch_exe = resolve_external_launch_exe()?;
        let launch_str = launch_exe.to_string_lossy().to_string();
        let open_cmd = format!("\"{}\" \"%1\"", launch_str);

        let icon_exe = std::env::current_exe().unwrap_or(launch_exe);
        let icon_val = format!("\"{}\",0", icon_exe.to_string_lossy());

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
        if is_packaged_msix() {
            // In MSIX / Microsoft Store builds, file associations are declared in Package.appxmanifest.
            // Clean up any stale HKCU overrides that would point into Program Files\WindowsApps.
            let _ = unregister_file_associations();
            return Ok(());
        }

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
        const RELEASES_LATEST_WEB: &str = "https://github.com/lovebai/Simage/releases/latest";

        // 1. Rate-limit-free tag probe via GitHub web redirect (avoids 60 req/hr API 403)
        let redirect_tag = Command::new("curl.exe")
            .args([
                "-sSL",
                "--max-time",
                "10",
                "-o",
                "NUL",
                "-w",
                "%{url_effective}",
                "-A",
                "Simage-UpdateChecker",
                RELEASES_LATEST_WEB,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                let url = String::from_utf8_lossy(&o.stdout).trim().to_string();
                url.rsplit("/tag/").next().map(|s| s.trim_end_matches('/').to_string())
            })
            .filter(|t| !t.is_empty() && !t.contains("releases"));

        let arch = super::installer_arch_suffix();
        let build_from_tag = |tag: String, summary: Option<String>, html_url: Option<String>| {
            let ver = tag.trim_start_matches(['v', 'V']);
            let installer_name = format!("Simage-Setup-{}-{}.exe", ver, arch);
            let base_dl = format!("https://github.com/lovebai/Simage/releases/download/{}", tag);
            super::ReleaseInfo {
                html_url: html_url
                    .unwrap_or_else(|| format!("https://github.com/lovebai/Simage/releases/tag/{}", tag)),
                summary: summary.unwrap_or_else(|| format!("Simage {}", tag)),
                installer_url: Some(format!("{}/{}", base_dl, installer_name)),
                installer_name: Some(installer_name),
                sha256sums_url: Some(format!("{}/SHA256SUMS.txt", base_dl)),
                tag_name: tag,
            }
        };

        // 2. Try REST API for rich summary & exact asset URLs (fall back to redirect tag if rate-limited)
        let api_output = Command::new("curl.exe")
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
            .output();

        if let Ok(output) = api_output {
            if output.status.success() {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&output.stdout) {
                    if let Some(tag_name) = val.get("tag_name").and_then(|v| v.as_str()) {
                        let html_url = val
                            .get("html_url")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        let summary = val
                            .get("name")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .map(|s| s.to_string());
                        let mut info = build_from_tag(tag_name.to_string(), summary, html_url);
                        if let Some(assets) = val.get("assets").and_then(|v| v.as_array()) {
                            let expected_suffix = format!("-{}.exe", arch);
                            for asset in assets {
                                let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
                                let dl = asset
                                    .get("browser_download_url")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                if name.starts_with("Simage-Setup-") && name.ends_with(&expected_suffix) && !dl.is_empty() {
                                    info.installer_name = Some(name.to_string());
                                    info.installer_url = Some(dl.to_string());
                                } else if name.eq_ignore_ascii_case("SHA256SUMS.txt") && !dl.is_empty() {
                                    info.sha256sums_url = Some(dl.to_string());
                                }
                            }
                        }
                        return Ok(info);
                    }
                }
            }
        }

        if let Some(tag) = redirect_tag {
            return Ok(build_from_tag(tag, None, None));
        }

        Err(anyhow!("Unable to reach GitHub Releases"))
    }

    /// Download the Windows installer, verify its SHA-256 against `SHA256SUMS.txt`, and launch
    /// Inno Setup silently to upgrade & restart Simage.
    pub fn download_and_run_silent_upgrade(info: &super::ReleaseInfo) -> Result<()> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let installer_url = info
            .installer_url
            .as_deref()
            .ok_or_else(|| anyhow!("No installer asset available for this architecture"))?;
        let installer_name = info
            .installer_name
            .as_deref()
            .unwrap_or("Simage-Setup.exe");

        let temp_dir = std::env::temp_dir().join("Simage-Update");
        std::fs::create_dir_all(&temp_dir)?;
        let installer_path = temp_dir.join(installer_name);
        let _ = std::fs::remove_file(&installer_path);

        let dl_status = Command::new("curl.exe")
            .args([
                "-fsSL",
                "--max-time",
                "180",
                "-A",
                "Simage-Updater",
                "-o",
            ])
            .arg(&installer_path)
            .arg(installer_url)
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;

        if !dl_status.success() || !installer_path.is_file() {
            let _ = std::fs::remove_file(&installer_path);
            return Err(anyhow!("Failed to download installer ({})", dl_status));
        }

        // Enforce SHA-256 verification against SHA256SUMS.txt when available
        if let Some(sums_url) = info.sha256sums_url.as_deref() {
            let sums_out = Command::new("curl.exe")
                .args(["-fsSL", "--max-time", "20", "-A", "Simage-Updater", sums_url])
                .creation_flags(CREATE_NO_WINDOW)
                .output()?;
            if sums_out.status.success() {
                let sums_text = String::from_utf8_lossy(&sums_out.stdout);
                if let Some(expected) = super::parse_sha256sums_for_file(&sums_text, installer_name) {
                    let bytes = std::fs::read(&installer_path)?;
                    let actual = super::sha256_hex(&bytes);
                    if actual != expected {
                        let _ = std::fs::remove_file(&installer_path);
                        return Err(anyhow!(
                            "SHA-256 mismatch! Expected {}, got {}",
                            &expected[..12],
                            &actual[..12]
                        ));
                    }
                }
            }
        }

        Command::new(&installer_path)
            .args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/CLOSEAPPLICATIONS",
                "/RESTARTAPPLICATIONS",
                "/NORESTART",
            ])
            .spawn()?;

        Ok(())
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
    use anyhow::{Result, anyhow};
    use gpui::Window;
    use std::borrow::Cow;
    use std::process::Command;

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

    pub fn copy_bgra_to_clipboard(width: u32, height: u32, bgra: &[u8]) -> Result<()> {
        let needed = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| anyhow!("Image dimensions overflow"))?;
        if width == 0 || height == 0 || bgra.len() < needed {
            return Err(anyhow!("Invalid image buffer for clipboard"));
        }
        let mut rgba = Vec::with_capacity(needed);
        for px in bgra[..needed].chunks_exact(4) {
            rgba.push(px[2]);
            rgba.push(px[1]);
            rgba.push(px[0]);
            rgba.push(px[3]);
        }
        let mut clipboard = arboard::Clipboard::new()
            .map_err(|e| anyhow!("Clipboard unavailable: {}", e))?;
        clipboard
            .set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: Cow::Owned(rgba),
            })
            .map_err(|e| anyhow!("Failed to copy image: {}", e))
    }

    pub fn extract_shell_thumbnail_bgra(
        _path: &std::path::Path,
        _max_dim: u32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    pub fn set_desktop_wallpaper(_path: &std::path::Path) -> Result<()> {
        Err(anyhow!("Set desktop wallpaper is only supported on Windows"))
    }
    pub fn run_print_helper(_path: &std::path::Path, _doc_name: &str) -> Result<()> {
        Err(anyhow!("Windows print helper is only available on Windows"))
    }
    pub fn print_image_file(
        _path: &std::path::Path,
        _doc_name: &str,
        _fallback_rgba: Option<(u32, u32, Vec<u8>)>,
    ) -> Result<bool> {
        Err(anyhow!("Use built-in print preview on macOS/Linux"))
    }

    pub fn open_url_in_browser(url: &str) {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            let _ = Command::new("open").arg(url).spawn();
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = Command::new("xdg-open").arg(url).spawn();
        }
    }

    pub fn is_packaged_msix() -> bool {
        false
    }
    pub fn cleanup_stale_msix_registry_entries() {}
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

    pub fn check_github_latest_release(repo_api_url: &str) -> Result<super::ReleaseInfo> {
        const RELEASES_LATEST_WEB: &str = "https://github.com/lovebai/Simage/releases/latest";

        let redirect_tag = Command::new("curl")
            .args([
                "-sSL",
                "--max-time",
                "10",
                "-o",
                "/dev/null",
                "-w",
                "%{url_effective}",
                "-A",
                "Simage-UpdateChecker",
                RELEASES_LATEST_WEB,
            ])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                let url = String::from_utf8_lossy(&o.stdout).trim().to_string();
                url.rsplit("/tag/")
                    .next()
                    .map(|s| s.trim_end_matches('/').to_string())
            })
            .filter(|t| !t.is_empty() && !t.contains("releases"));

        if let Ok(output) = Command::new("curl")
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
            .output()
        {
            if output.status.success() {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&output.stdout) {
                    if let Some(tag_name) = val.get("tag_name").and_then(|v| v.as_str()) {
                        let html_url = val
                            .get("html_url")
                            .and_then(|v| v.as_str())
                            .unwrap_or(RELEASES_LATEST_WEB)
                            .to_string();
                        let summary = val
                            .get("name")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(tag_name)
                            .to_string();
                        return Ok(super::ReleaseInfo {
                            tag_name: tag_name.to_string(),
                            html_url,
                            summary,
                            installer_url: None,
                            installer_name: None,
                            sha256sums_url: None,
                        });
                    }
                }
            }
        }

        if let Some(tag) = redirect_tag {
            return Ok(super::ReleaseInfo {
                html_url: format!("https://github.com/lovebai/Simage/releases/tag/{}", tag),
                summary: format!("Simage {}", tag),
                tag_name: tag,
                installer_url: None,
                installer_name: None,
                sha256sums_url: None,
            });
        }

        Err(anyhow!("Unable to reach GitHub Releases"))
    }

    pub fn download_and_run_silent_upgrade(_info: &super::ReleaseInfo) -> Result<()> {
        Err(anyhow!("Silent upgrade is only available on Windows"))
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

pub fn is_packaged_msix() -> bool {
    imp::is_packaged_msix()
}

pub fn cleanup_stale_msix_registry_entries() {
    imp::cleanup_stale_msix_registry_entries();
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

pub fn download_and_run_silent_upgrade(info: &ReleaseInfo) -> Result<()> {
    imp::download_and_run_silent_upgrade(info)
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

    #[test]
    fn test_sha256_and_sums_parser() {
        assert_eq!(
            super::sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            super::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let sums = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  Simage-Setup-0.3.6-win64.exe\n";
        assert_eq!(
            super::parse_sha256sums_for_file(sums, "Simage-Setup-0.3.6-win64.exe").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(
            super::parse_sha256sums_for_file(sums, "other.exe"),
            None
        );
    }

    #[test]
    fn test_msix_path_helpers() {
        use std::path::Path;

        assert!(super::is_windows_apps_install_path(Path::new(
            r"C:\Program Files\WindowsApps\bducds.Simage_0.4.1.0_x64__abc123\simage.exe"
        )));
        assert!(!super::is_windows_apps_install_path(Path::new(
            r"C:\Users\Bai\AppData\Local\Microsoft\WindowsApps\simage.exe"
        )));
        assert!(!super::is_windows_apps_install_path(Path::new(
            r"C:\Program Files\Simage\simage.exe"
        )));

        assert!(super::contains_restricted_windows_apps_path(
            r#"    (Default)    REG_SZ    "C:\Program Files\WindowsApps\bducds.Simage_0.4.1.0_x64__abc\simage.exe" "%1""#
        ));
        assert!(!super::contains_restricted_windows_apps_path(
            r#"    (Default)    REG_SZ    "C:\Users\Bai\AppData\Local\Microsoft\WindowsApps\simage.exe" "%1""#
        ));

        let alias = super::msix_execution_alias_path_from_local_app_data(Path::new(
            r"C:\Users\Bai\AppData\Local",
        ));
        assert_eq!(
            alias,
            Path::new(r"C:\Users\Bai\AppData\Local")
                .join("Microsoft")
                .join("WindowsApps")
                .join("simage.exe")
        );
    }
}
