//! Dynamic `libheif` DLL loader & on-demand plugin manager for HEIC / HEIF (H.265) decoding.
//!
//! Dual-mode strategy:
//! 1. Bundled mode (Installer): looks for `<exe_dir>\codecs\libheif.dll` (or `heif.dll`)
//!    and `<exe_dir>\libheif.dll` (or `heif.dll`).
//! 2. Portable / on-demand mode: looks for `%APPDATA%\Simage\codecs\libheif.dll` (or `heif.dll`),
//!    and provides one-click download & install from GitHub Releases without requiring
//!    ImageMagick or FFmpeg.

use anyhow::{Context, Result, anyhow};
use image::RgbaImage;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

const HEIF_DLL_CANDIDATES: &[&str] = &["libheif.dll", "heif.dll"];

const SIMAGE_RELEASE_API: &str = "https://api.github.com/repos/lovebai/Simage/releases/latest";
const FALLBACK_HEIF_RELEASE_API: &str =
    "https://api.github.com/repos/pphh77/libheif-Windowsbinary/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeifPluginStatus {
    /// Bundled alongside the executable (installer mode).
    Bundled(PathBuf),
    /// Installed into `%APPDATA%\Simage\codecs\` (portable on-demand mode).
    Installed(PathBuf),
    /// Not found on disk (only Windows WIC / CLI fallback available).
    NotInstalled,
}

impl HeifPluginStatus {
    pub fn is_available(&self) -> bool {
        !matches!(self, Self::NotInstalled)
    }
}

/// Directory where user-installed codec DLLs are stored (`%APPDATA%\Simage\codecs`).
pub fn user_codecs_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Simage").join("codecs"))
}

/// Directory bundled next to `simage.exe` (`<exe_dir>\codecs`).
pub fn bundled_codecs_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("codecs")))
}

fn find_dll_in_dir(dir: &Path) -> Option<PathBuf> {
    for name in HEIF_DLL_CANDIDATES {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Inspect whether a `libheif` DLL is available via bundled directory or user plugin directory.
pub fn plugin_status() -> HeifPluginStatus {
    if let Some(dir) = bundled_codecs_dir() {
        if let Some(dll) = find_dll_in_dir(&dir) {
            return HeifPluginStatus::Bundled(dll);
        }
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        if let Some(dll) = find_dll_in_dir(&exe_dir) {
            return HeifPluginStatus::Bundled(dll);
        }
    }
    if let Some(dir) = user_codecs_dir() {
        if let Some(dll) = find_dll_in_dir(&dir) {
            return HeifPluginStatus::Installed(dll);
        }
    }
    HeifPluginStatus::NotInstalled
}

#[repr(C)]
struct HeifError {
    code: c_int,
    subcode: c_int,
    message: *const c_char,
}

impl HeifError {
    fn into_result(self) -> Result<()> {
        if self.code == 0 {
            return Ok(());
        }
        let msg = if self.message.is_null() {
            "unknown libheif error".to_string()
        } else {
            unsafe { CStr::from_ptr(self.message) }
                .to_string_lossy()
                .into_owned()
        };
        Err(anyhow!(
            "libheif error (code {}, subcode {}): {}",
            self.code,
            self.subcode,
            msg
        ))
    }
}

const HEIF_COLORSPACE_RGB: c_int = 1;
const HEIF_CHROMA_INTERLEAVED_RGBA: c_int = 11;
const HEIF_CHANNEL_INTERLEAVED: c_int = 10;

type FnHeifInit = unsafe extern "C" fn(*mut c_void) -> HeifError;
type FnHeifDeinit = unsafe extern "C" fn();
type FnHeifContextAlloc = unsafe extern "C" fn() -> *mut c_void;
type FnHeifContextFree = unsafe extern "C" fn(*mut c_void);
type FnHeifContextReadFromMemory = unsafe extern "C" fn(
    *mut c_void,
    *const c_void,
    usize,
    *const c_void,
) -> HeifError;
type FnHeifContextGetPrimaryHandle =
    unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> HeifError;
type FnHeifImageHandleRelease = unsafe extern "C" fn(*const c_void);
type FnHeifDecodeImage = unsafe extern "C" fn(
    *const c_void,
    *mut *mut c_void,
    c_int,
    c_int,
    *const c_void,
) -> HeifError;
type FnHeifImageGetWidth = unsafe extern "C" fn(*const c_void, c_int) -> c_int;
type FnHeifImageGetHeight = unsafe extern "C" fn(*const c_void, c_int) -> c_int;
type FnHeifImageGetPlaneReadonly =
    unsafe extern "C" fn(*const c_void, c_int, *mut c_int) -> *const u8;
type FnHeifImageRelease = unsafe extern "C" fn(*const c_void);

struct HeifLibrary {
    _lib: libloading::Library,
    has_init: bool,
    heif_deinit: Option<FnHeifDeinit>,
    context_alloc: FnHeifContextAlloc,
    context_free: FnHeifContextFree,
    read_from_memory: FnHeifContextReadFromMemory,
    get_primary_handle: FnHeifContextGetPrimaryHandle,
    handle_release: FnHeifImageHandleRelease,
    decode_image: FnHeifDecodeImage,
    image_get_width: FnHeifImageGetWidth,
    image_get_height: FnHeifImageGetHeight,
    image_get_plane_readonly: FnHeifImageGetPlaneReadonly,
    image_release: FnHeifImageRelease,
}

unsafe impl Send for HeifLibrary {}
unsafe impl Sync for HeifLibrary {}

impl Drop for HeifLibrary {
    fn drop(&mut self) {
        if self.has_init {
            if let Some(deinit) = self.heif_deinit {
                unsafe { deinit() };
            }
        }
    }
}

impl HeifLibrary {
    fn load(path: &Path) -> Result<Self> {
        #[cfg(target_os = "windows")]
        let lib: libloading::Library = {
            // Search the DLL's own `codecs\` directory first so sibling dependencies
            // (`libde265.dll`, `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`)
            // resolve cleanly even on a fresh Windows system without VC++ Redistributable.
            const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x00000100;
            const LOAD_LIBRARY_SEARCH_DEFAULT_DIRS: u32 = 0x00001000;
            const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x00000008;
            unsafe {
                libloading::os::windows::Library::load_with_flags(
                    path,
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                )
                .or_else(|_| {
                    libloading::os::windows::Library::load_with_flags(
                        path,
                        LOAD_WITH_ALTERED_SEARCH_PATH,
                    )
                })
                .map(libloading::Library::from)
                .with_context(|| format!("Failed to load {}", path.display()))?
            }
        };
        #[cfg(not(target_os = "windows"))]
        let lib = unsafe {
            libloading::Library::new(path)
                .with_context(|| format!("Failed to load {}", path.display()))?
        };

        unsafe {
            let context_alloc: FnHeifContextAlloc = *lib.get(b"heif_context_alloc\0")?;
            let context_free: FnHeifContextFree = *lib.get(b"heif_context_free\0")?;
            let read_from_memory: FnHeifContextReadFromMemory = *lib
                .get(b"heif_context_read_from_memory_without_copy\0")
                .or_else(|_| lib.get(b"heif_context_read_from_memory\0"))?;
            let get_primary_handle: FnHeifContextGetPrimaryHandle =
                *lib.get(b"heif_context_get_primary_image_handle\0")?;
            let handle_release: FnHeifImageHandleRelease =
                *lib.get(b"heif_image_handle_release\0")?;
            let decode_image: FnHeifDecodeImage = *lib.get(b"heif_decode_image\0")?;
            let image_get_width: FnHeifImageGetWidth = *lib.get(b"heif_image_get_width\0")?;
            let image_get_height: FnHeifImageGetHeight = *lib.get(b"heif_image_get_height\0")?;
            let image_get_plane_readonly: FnHeifImageGetPlaneReadonly =
                *lib.get(b"heif_image_get_plane_readonly\0")?;
            let image_release: FnHeifImageRelease = *lib.get(b"heif_image_release\0")?;

            let heif_init: Option<FnHeifInit> = lib.get(b"heif_init\0").ok().map(|s| *s);
            let heif_deinit: Option<FnHeifDeinit> = lib.get(b"heif_deinit\0").ok().map(|s| *s);
            let mut has_init = false;
            if let Some(init) = heif_init {
                if init(std::ptr::null_mut()).code == 0 {
                    has_init = true;
                }
            }

            Ok(Self {
                _lib: lib,
                has_init,
                heif_deinit,
                context_alloc,
                context_free,
                read_from_memory,
                get_primary_handle,
                handle_release,
                decode_image,
                image_get_width,
                image_get_height,
                image_get_plane_readonly,
                image_release,
            })
        }
    }

    fn decode_bytes(&self, bytes: &[u8]) -> Result<RgbaImage> {
        struct CtxGuard<'a>(&'a HeifLibrary, *mut c_void);
        impl Drop for CtxGuard<'_> {
            fn drop(&mut self) {
                if !self.1.is_null() {
                    unsafe { (self.0.context_free)(self.1) };
                }
            }
        }
        struct HandleGuard<'a>(&'a HeifLibrary, *mut c_void);
        impl Drop for HandleGuard<'_> {
            fn drop(&mut self) {
                if !self.1.is_null() {
                    unsafe { (self.0.handle_release)(self.1) };
                }
            }
        }
        struct ImgGuard<'a>(&'a HeifLibrary, *mut c_void);
        impl Drop for ImgGuard<'_> {
            fn drop(&mut self) {
                if !self.1.is_null() {
                    unsafe { (self.0.image_release)(self.1) };
                }
            }
        }

        let ctx = unsafe { (self.context_alloc)() };
        if ctx.is_null() {
            return Err(anyhow!("heif_context_alloc returned null"));
        }
        let ctx_guard = CtxGuard(self, ctx);

        unsafe {
            (self.read_from_memory)(
                ctx_guard.1,
                bytes.as_ptr().cast(),
                bytes.len(),
                std::ptr::null(),
            )
            .into_result()?;
        }

        let mut handle: *mut c_void = std::ptr::null_mut();
        unsafe {
            (self.get_primary_handle)(ctx_guard.1, &mut handle).into_result()?;
        }
        if handle.is_null() {
            return Err(anyhow!("libheif primary image handle is null"));
        }
        let handle_guard = HandleGuard(self, handle);

        let mut img: *mut c_void = std::ptr::null_mut();
        unsafe {
            (self.decode_image)(
                handle_guard.1,
                &mut img,
                HEIF_COLORSPACE_RGB,
                HEIF_CHROMA_INTERLEAVED_RGBA,
                std::ptr::null(),
            )
            .into_result()?;
        }
        if img.is_null() {
            return Err(anyhow!("libheif decoded image is null"));
        }
        let img_guard = ImgGuard(self, img);

        let w = unsafe { (self.image_get_width)(img_guard.1, HEIF_CHANNEL_INTERLEAVED) };
        let h = unsafe { (self.image_get_height)(img_guard.1, HEIF_CHANNEL_INTERLEAVED) };
        if w <= 0 || h <= 0 {
            return Err(anyhow!("libheif returned invalid dimensions {}x{}", w, h));
        }
        let width = w as u32;
        let height = h as u32;

        let mut stride: c_int = 0;
        let plane = unsafe {
            (self.image_get_plane_readonly)(img_guard.1, HEIF_CHANNEL_INTERLEAVED, &mut stride)
        };
        if plane.is_null() || stride < (w * 4) {
            return Err(anyhow!("libheif returned invalid RGBA plane/stride"));
        }

        let row_bytes = (width as usize) * 4;
        let stride_usize = stride as usize;
        let mut out = vec![0u8; row_bytes * (height as usize)];
        for y in 0..(height as usize) {
            let src = unsafe { std::slice::from_raw_parts(plane.add(y * stride_usize), row_bytes) };
            let dst = &mut out[y * row_bytes..(y + 1) * row_bytes];
            dst.copy_from_slice(src);
        }

        RgbaImage::from_raw(width, height, out)
            .ok_or_else(|| anyhow!("Failed to build RgbaImage from libheif output"))
    }
}

fn cached_lib() -> &'static Mutex<Option<Arc<HeifLibrary>>> {
    static LIB: OnceLock<Mutex<Option<Arc<HeifLibrary>>>> = OnceLock::new();
    LIB.get_or_init(|| Mutex::new(None))
}

fn get_or_load_lib() -> Result<Arc<HeifLibrary>> {
    let mut guard = cached_lib()
        .lock()
        .map_err(|_| anyhow!("libheif cache mutex poisoned"))?;
    if let Some(lib) = guard.as_ref() {
        return Ok(lib.clone());
    }
    let dll_path = match plugin_status() {
        HeifPluginStatus::Bundled(p) | HeifPluginStatus::Installed(p) => p,
        HeifPluginStatus::NotInstalled => {
            return Err(anyhow!("HEIF codec plugin (libheif.dll) is not installed"));
        }
    };
    let loaded = Arc::new(HeifLibrary::load(&dll_path)?);
    *guard = Some(loaded.clone());
    Ok(loaded)
}

/// Drop the cached DLL handle so user-installed codec DLLs can be replaced or uninstalled cleanly.
pub fn unload_cached_lib() {
    if let Ok(mut guard) = cached_lib().lock() {
        *guard = None;
    }
}

/// Decode a HEIC / HEIF file using the dynamically loaded `libheif.dll` / `heif.dll`.
pub fn decode_heif_via_dll(path: &Path) -> Result<RgbaImage> {
    let lib = get_or_load_lib()?;
    let bytes = std::fs::read(path)
        .with_context(|| format!("Failed to read HEIF file {}", path.display()))?;
    lib.decode_bytes(&bytes)
}

/// Architecture suffix used in GitHub Release HEIF codec asset names.
pub const fn heif_codec_arch_suffix() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "win-arm64"
    } else {
        "win64"
    }
}

/// Regex pattern matching the primary Simage release asset for the current CPU architecture.
fn primary_heif_asset_regex() -> String {
    format!(r"heif.*codec.*{}\.zip$", heif_codec_arch_suffix())
}

/// Download and install the prebuilt Windows `libheif` codec DLL bundle matching the current CPU
/// architecture into `%APPDATA%\Simage\codecs\`.
#[cfg(target_os = "windows")]
pub fn install_heif_plugin() -> Result<PathBuf> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let codecs_dir =
        user_codecs_dir().ok_or_else(|| anyhow!("Unable to resolve %APPDATA% directory"))?;
    std::fs::create_dir_all(&codecs_dir)?;
    unload_cached_lib();

    let dest_dir_str = codecs_dir.to_string_lossy().replace('\'', "''");
    let primary_regex = primary_heif_asset_regex();
    let arch_label = if cfg!(target_arch = "aarch64") {
        "Windows ARM64"
    } else {
        "Windows x64"
    };
    let fallback_block = if cfg!(target_arch = "aarch64") {
        String::new()
    } else {
        format!(
            r#"
if (-not $downloadUrl) {{
    $rel2 = Invoke-RestMethod -Uri '{fallback_api}' -Headers $headers -TimeoutSec 15
    $asset2 = $rel2.assets | Where-Object {{ $_.name -match 'win.*(64|x64).*\.zip$' -or $_.name -match '\.zip$' }} | Select-Object -First 1
    if ($asset2) {{ $downloadUrl = $asset2.browser_download_url }}
}}"#,
            fallback_api = FALLBACK_HEIF_RELEASE_API,
        )
    };
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$headers = @{{ 'User-Agent' = 'Simage-Codec-Installer' }}
$downloadUrl = $null

try {{
    $rel = Invoke-RestMethod -Uri '{primary_api}' -Headers $headers -TimeoutSec 15
    $asset = $rel.assets | Where-Object {{ $_.name -match '{primary_regex}' }} | Select-Object -First 1
    if ($asset) {{ $downloadUrl = $asset.browser_download_url }}
}} catch {{}}
{fallback_block}

if (-not $downloadUrl) {{
    throw 'No prebuilt {arch_label} HEIF codec archive found in releases.'
}}

$tmpRoot = Join-Path $env:TEMP ('simage-heif-' + [guid]::NewGuid().ToString('N'))
$zipFile = Join-Path $tmpRoot 'heif-codec.zip'
$extractDir = Join-Path $tmpRoot 'extract'
New-Item -ItemType Directory -Path $extractDir -Force | Out-Null
try {{
    Invoke-WebRequest -Uri $downloadUrl -OutFile $zipFile -Headers $headers -TimeoutSec 60
    Expand-Archive -Path $zipFile -DestinationPath $extractDir -Force
    $dlls = Get-ChildItem -Path $extractDir -Recurse -Filter '*.dll' -File
    if (-not $dlls) {{
        throw 'Downloaded archive did not contain any DLL files.'
    }}
    $dest = '{dest_dir}'
    New-Item -ItemType Directory -Path $dest -Force | Out-Null
    foreach ($dll in $dlls) {{
        Copy-Item -Path $dll.FullName -Destination (Join-Path $dest $dll.Name) -Force
    }}
}} finally {{
    Remove-Item -Path $tmpRoot -Recurse -Force -ErrorAction SilentlyContinue
}}
"#,
        primary_api = SIMAGE_RELEASE_API,
        primary_regex = primary_regex,
        fallback_block = fallback_block,
        arch_label = arch_label,
        dest_dir = dest_dir_str,
    );

    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("Failed to launch PowerShell to download HEIF plugin")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(anyhow!(
            "HEIF plugin download failed: {}",
            if stderr.is_empty() {
                "network or extraction error".to_string()
            } else {
                stderr
            }
        ));
    }

    let dll_path = find_dll_in_dir(&codecs_dir)
        .ok_or_else(|| anyhow!("Downloaded archive did not contain libheif.dll or heif.dll"))?;

    // Validate the newly installed DLL loads cleanly right away
    let _ = get_or_load_lib()?;
    Ok(dll_path)
}

#[cfg(not(target_os = "windows"))]
pub fn install_heif_plugin() -> Result<PathBuf> {
    Err(anyhow!(
        "Automatic HEIF plugin installation is currently only supported on Windows"
    ))
}

/// Remove user-installed HEIF codec DLLs from `%APPDATA%\Simage\codecs\`.
pub fn uninstall_heif_plugin() -> Result<()> {
    unload_cached_lib();
    if let Some(dir) = user_codecs_dir() {
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_heif_plugin_status_does_not_panic() {
        let status = plugin_status();
        let _ = status.is_available();
    }

    #[test]
    fn test_heif_codec_arch_suffix_and_regex() {
        let suffix = heif_codec_arch_suffix();
        if cfg!(target_arch = "aarch64") {
            assert_eq!(suffix, "win-arm64");
        } else {
            assert_eq!(suffix, "win64");
        }
        assert_eq!(
            primary_heif_asset_regex(),
            format!(r"heif.*codec.*{}\.zip$", suffix)
        );
    }
}
