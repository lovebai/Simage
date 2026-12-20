//! Minimal `fxc.exe` compatible wrapper around Windows' built-in `d3dcompiler_47.dll`
//! (`D3DCompileFromFile`), used to compile GPUI's D3D11 HLSL shaders when the full
//! Windows SDK is not installed.

use std::ffi::{CString, OsStr, c_void};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::process;
use std::ptr;

#[repr(C)]
struct ID3DBlobVtbl {
    query_interface: unsafe extern "system" fn(*mut ID3DBlob, *const c_void, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut ID3DBlob) -> u32,
    release: unsafe extern "system" fn(*mut ID3DBlob) -> u32,
    get_buffer_pointer: unsafe extern "system" fn(*mut ID3DBlob) -> *const u8,
    get_buffer_size: unsafe extern "system" fn(*mut ID3DBlob) -> usize,
}

#[repr(C)]
struct ID3DBlob {
    vtbl: *const ID3DBlobVtbl,
}

type D3DCompileFromFileFn = unsafe extern "system" fn(
    p_file_name: *const u16,
    p_defines: *const c_void,
    p_include: *const c_void,
    p_entrypoint: *const u8,
    p_target: *const u8,
    flags1: u32,
    flags2: u32,
    pp_code: *mut *mut ID3DBlob,
    pp_error_msgs: *mut *mut ID3DBlob,
) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
}

const D3DCOMPILE_DEBUG: u32 = 1 << 0;
const D3DCOMPILE_SKIP_OPTIMIZATION: u32 = 1 << 2;
const D3DCOMPILE_OPTIMIZATION_LEVEL3: u32 = 1 << 15;
const D3D_COMPILE_STANDARD_FILE_INCLUDE: *const c_void = 1usize as *const c_void;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut target = String::new();
    let mut entry = String::new();
    let mut output = PathBuf::new();
    let mut input = PathBuf::new();
    let mut flags1: u32 = 0;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "/nologo" => {}
            "/T" => {
                i += 1;
                target = args[i].clone();
            }
            "/E" => {
                i += 1;
                entry = args[i].clone();
            }
            "/Fo" => {
                i += 1;
                output = PathBuf::from(&args[i]);
            }
            "/Od" => flags1 |= D3DCOMPILE_SKIP_OPTIMIZATION,
            "/Zi" => flags1 |= D3DCOMPILE_DEBUG,
            "/O3" => flags1 |= D3DCOMPILE_OPTIMIZATION_LEVEL3,
            other if !other.starts_with('/') => {
                input = PathBuf::from(other);
            }
            _ => {}
        }
        i += 1;
    }

    if target.is_empty() || entry.is_empty() || output.as_os_str().is_empty() || input.as_os_str().is_empty() {
        eprintln!("fxc_shim: missing required arguments (/T, /E, /Fo, input)");
        process::exit(1);
    }

    let wide_input: Vec<u16> = OsStr::new(&input)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let c_entry = CString::new(entry).unwrap();
    let c_target = CString::new(target).unwrap();

    unsafe {
        let dll = LoadLibraryA(b"d3dcompiler_47.dll\0".as_ptr());
        if dll.is_null() {
            eprintln!("fxc_shim: failed to load d3dcompiler_47.dll");
            process::exit(1);
        }
        let proc = GetProcAddress(dll, b"D3DCompileFromFile\0".as_ptr());
        if proc.is_null() {
            eprintln!("fxc_shim: failed to resolve D3DCompileFromFile");
            process::exit(1);
        }
        let compile_fn: D3DCompileFromFileFn = std::mem::transmute(proc);

        let mut code_blob: *mut ID3DBlob = ptr::null_mut();
        let mut err_blob: *mut ID3DBlob = ptr::null_mut();

        let hr = compile_fn(
            wide_input.as_ptr(),
            ptr::null(),
            D3D_COMPILE_STANDARD_FILE_INCLUDE,
            c_entry.as_ptr() as *const u8,
            c_target.as_ptr() as *const u8,
            flags1,
            0,
            &mut code_blob,
            &mut err_blob,
        );

        if !err_blob.is_null() {
            let vtbl = &*(*err_blob).vtbl;
            let ptr = (vtbl.get_buffer_pointer)(err_blob);
            let len = (vtbl.get_buffer_size)(err_blob);
            let bytes = std::slice::from_raw_parts(ptr, len);
            eprintln!("{}", String::from_utf8_lossy(bytes));
            (vtbl.release)(err_blob);
        }

        if hr < 0 || code_blob.is_null() {
            eprintln!("fxc_shim: D3DCompileFromFile failed with HRESULT 0x{:08X}", hr as u32);
            process::exit(1);
        }

        let vtbl = &*(*code_blob).vtbl;
        let ptr = (vtbl.get_buffer_pointer)(code_blob);
        let len = (vtbl.get_buffer_size)(code_blob);
        let bytes = std::slice::from_raw_parts(ptr, len);
        if let Err(e) = fs::write(&output, bytes) {
            eprintln!("fxc_shim: failed to write {}: {}", output.display(), e);
            (vtbl.release)(code_blob);
            process::exit(1);
        }
        (vtbl.release)(code_blob);
    }
}
