//! Browser `wasm32-unknown-unknown` C/C++ runtime shim for vendored Luau.
//!
//! Unifies C/C++ allocations onto Rust's global allocator, initializes Luau's
//! C++ static constructors exactly once (suppressing `wasm-ld` command-export
//! wrappers), and provides deterministic zero-import stubs for WASI/POSIX
//! symbols pulled in by `wasi-sdk`'s `libc.a` / `libc++abi.a`.

use std::alloc::{Layout, alloc, alloc_zeroed, dealloc, realloc as rust_realloc};
use std::ffi::{c_char, c_int, c_void};
use std::sync::Once;

unsafe extern "C" {
    fn __wasm_call_ctors();
}

/// Run C++ `.init_array` constructors exactly once before creating any Luau VM.
pub(crate) fn init_cpp_runtime() {
    static INIT: Once = Once::new();
    INIT.call_once(|| unsafe { __wasm_call_ctors() });
}

const DEFAULT_ALIGN: usize = 16;
const HDR: usize = 16;

#[repr(C)]
struct AllocHeader {
    total: usize,
    align: usize,
    raw_offset: usize,
    _pad: usize,
}

const _: () = assert!(core::mem::size_of::<AllocHeader>() == HDR);

unsafe fn alloc_aligned_impl(size: usize, align: usize, zeroed: bool) -> *mut c_void {
    let align = align.max(DEFAULT_ALIGN);
    if !align.is_power_of_two() {
        return std::ptr::null_mut();
    }
    let Some(hdr_pad) = align.checked_add(size_of::<AllocHeader>() - 1) else {
        return std::ptr::null_mut();
    };
    let offset = (hdr_pad / align) * align;
    let Some(total) = offset.checked_add(size.max(1)) else {
        return std::ptr::null_mut();
    };
    let Ok(layout) = Layout::from_size_align(total, align) else {
        return std::ptr::null_mut();
    };
    let raw = if zeroed {
        unsafe { alloc_zeroed(layout) }
    } else {
        unsafe { alloc(layout) }
    };
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let user = unsafe { raw.add(offset) };
    let hdr = unsafe { user.sub(size_of::<AllocHeader>()).cast::<AllocHeader>() };
    unsafe {
        hdr.write(AllocHeader {
            total,
            align,
            raw_offset: offset,
            _pad: 0,
        });
    }
    user.cast::<c_void>()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    unsafe { alloc_aligned_impl(size, DEFAULT_ALIGN, false) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __libc_malloc(size: usize) -> *mut c_void {
    unsafe { malloc(size) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn calloc(nmemb: usize, size: usize) -> *mut c_void {
    let Some(bytes) = nmemb.checked_mul(size) else {
        return std::ptr::null_mut();
    };
    unsafe { alloc_aligned_impl(bytes, DEFAULT_ALIGN, true) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __libc_calloc(nmemb: usize, size: usize) -> *mut c_void {
    unsafe { calloc(nmemb, size) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn free(ptr: *mut c_void) {
    if ptr.is_null() {
        return;
    }
    let user = ptr.cast::<u8>();
    let hdr = unsafe {
        user.sub(size_of::<AllocHeader>())
            .cast::<AllocHeader>()
            .read()
    };
    let raw = unsafe { user.sub(hdr.raw_offset) };
    if let Ok(layout) = Layout::from_size_align(hdr.total, hdr.align) {
        unsafe { dealloc(raw, layout) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __libc_free(ptr: *mut c_void) {
    unsafe { free(ptr) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn malloc_usable_size(ptr: *mut c_void) -> usize {
    if ptr.is_null() {
        return 0;
    }
    let user = ptr.cast::<u8>();
    let hdr = unsafe {
        user.sub(size_of::<AllocHeader>())
            .cast::<AllocHeader>()
            .read()
    };
    hdr.total.saturating_sub(hdr.raw_offset)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn realloc(ptr: *mut c_void, new_size: usize) -> *mut c_void {
    if ptr.is_null() {
        return unsafe { malloc(new_size) };
    }
    if new_size == 0 {
        unsafe { free(ptr) };
        return std::ptr::null_mut();
    }
    let user = ptr.cast::<u8>();
    let hdr = unsafe {
        user.sub(size_of::<AllocHeader>())
            .cast::<AllocHeader>()
            .read()
    };
    if hdr.align == DEFAULT_ALIGN && hdr.raw_offset == HDR {
        let raw = unsafe { user.sub(HDR) };
        let Some(new_total) = HDR.checked_add(new_size) else {
            return std::ptr::null_mut();
        };
        let Ok(old_layout) = Layout::from_size_align(hdr.total, hdr.align) else {
            return std::ptr::null_mut();
        };
        let next = unsafe { rust_realloc(raw, old_layout, new_total) };
        if next.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            next.cast::<AllocHeader>().write(AllocHeader {
                total: new_total,
                align: DEFAULT_ALIGN,
                raw_offset: HDR,
                _pad: 0,
            });
            return next.add(HDR).cast::<c_void>();
        }
    }
    let next = unsafe { alloc_aligned_impl(new_size, hdr.align, false) };
    if next.is_null() {
        return std::ptr::null_mut();
    }
    let old_size = hdr.total.saturating_sub(hdr.raw_offset);
    let copy_len = old_size.min(new_size);
    unsafe {
        std::ptr::copy_nonoverlapping(user, next.cast::<u8>(), copy_len);
        free(ptr);
    }
    next
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn posix_memalign(
    memptr: *mut *mut c_void,
    alignment: usize,
    size: usize,
) -> c_int {
    if memptr.is_null() || !alignment.is_power_of_two() || alignment < size_of::<*const c_void>() {
        return 22;
    }
    let p = unsafe { alloc_aligned_impl(size, alignment, false) };
    if p.is_null() {
        return 12;
    }
    unsafe { *memptr = p };
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aligned_alloc(alignment: usize, size: usize) -> *mut c_void {
    unsafe { alloc_aligned_impl(size, alignment, false) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memalign(alignment: usize, size: usize) -> *mut c_void {
    unsafe { alloc_aligned_impl(size, alignment, false) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn abort() -> ! {
    core::arch::wasm32::unreachable()
}

/// Stub for C `clock()`.
///
/// Always returns `0` on `wasm32-unknown-unknown` so `os.clock()` cannot leak
/// host wall time or nondeterminism into browser execution. The Luau sandbox
/// instruction budget is strictly interrupt-driven (never clock-driven), and
/// game scripts must use engine ticks instead of `os.clock()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clock() -> i64 {
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __cxa_atexit(
    _func: *const c_void,
    _arg: *mut c_void,
    _dso: *mut c_void,
) -> c_int {
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __stack_chk_fail() -> ! {
    core::arch::wasm32::unreachable()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_proc_exit(_rval: i32) -> ! {
    core::arch::wasm32::unreachable()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_fd_write(
    _fd: i32,
    _iovs: *const c_void,
    _iovs_len: usize,
    nwritten: *mut usize,
) -> u16 {
    if !nwritten.is_null() {
        unsafe { *nwritten = 0 };
    }
    8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_fd_read(
    _fd: i32,
    _iovs: *const c_void,
    _iovs_len: usize,
    nread: *mut usize,
) -> u16 {
    if !nread.is_null() {
        unsafe { *nread = 0 };
    }
    8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_fd_close(_fd: i32) -> u16 {
    8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_fd_seek(_fd: i32, _off: i64, _w: u8, _out: *mut u64) -> u16 {
    8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_fd_fdstat_get(_fd: i32, _out: *mut c_void) -> u16 {
    8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_fd_fdstat_set_flags(_fd: i32, _flags: u16) -> u16 {
    8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_fd_prestat_get(_fd: i32, _out: *mut c_void) -> u16 {
    8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_fd_prestat_dir_name(_fd: i32, _p: *mut c_char, _l: usize) -> u16 {
    8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_environ_sizes_get(c: *mut usize, s: *mut usize) -> u16 {
    if !c.is_null() {
        unsafe { *c = 0 };
    }
    if !s.is_null() {
        unsafe { *s = 0 };
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_environ_get(_e: *mut *mut c_char, _b: *mut c_char) -> u16 {
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_clock_time_get(_id: u32, _prec: u64, out: *mut u64) -> u16 {
    if !out.is_null() {
        unsafe { *out = 0 };
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __wasi_random_get(_buf: *mut u8, _len: usize) -> u16 {
    52
}
