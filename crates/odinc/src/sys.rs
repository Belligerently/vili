//! The only module of `odinc` that uses `unsafe`: thin wrappers over macOS libc.
//!
//! Why unsafe is needed here, and why each use is sound:
//! * Resource accounting (`getrusage`, `proc_pid_rusage`, `mach_absolute_time`,
//!   `mach_timebase_info`) has no safe std equivalent. Each call writes into a
//!   zero-initialised, correctly sized `#[repr(C)]` buffer owned by the caller; the
//!   layouts are copied from the macOS SDK headers (`sys/resource.h`, `mach/mach_time.h`).
//! * The OIR interpreter's host must produce output through the *same* C stdio buffer as
//!   a compiled program (so that, e.g., output still buffered when a program traps is
//!   lost in exactly the same way). It therefore calls `snprintf`, `fwrite`, `puts`,
//!   `putchar`, `fflush`, `exit` and `raise`. Every pointer passed is either a live
//!   `CString`/`Vec` owned by the caller for the duration of the call or libc's own
//!   `stdout`; `snprintf` receives exactly one conversion specification together with
//!   the argument types that specification consumes (checked by the caller).
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};

unsafe extern "C" {
    fn getrusage(who: c_int, usage: *mut [i64; 18]) -> c_int;
    fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut [u64; 37]) -> c_int;
    fn getpid() -> c_int;
    fn mach_absolute_time() -> u64;
    fn mach_timebase_info(info: *mut [u32; 2]) -> c_int;
    fn snprintf(buf: *mut c_char, n: usize, fmt: *const c_char, ...) -> c_int;
    fn fwrite(ptr: *const c_void, size: usize, n: usize, stream: *mut c_void) -> usize;
    fn fflush(stream: *mut c_void) -> c_int;
    fn puts(s: *const c_char) -> c_int;
    fn putchar(c: c_int) -> c_int;
    fn exit(code: c_int) -> !;
    fn raise(sig: c_int) -> c_int;
    static __stdoutp: *mut c_void;
}

const RUSAGE_SELF: c_int = 0;
const RUSAGE_CHILDREN: c_int = -1;
const RUSAGE_INFO_V4: c_int = 4;
const SIGTRAP: c_int = 5;

/// Peak resident set size in bytes of this process (`self_`) or of its waited-for children.
pub fn peak_rss(self_: bool) -> u64 {
    let mut u = [0i64; 18];
    // SAFETY: `u` matches `struct rusage` (2 timevals + 14 longs = 18 x 8 bytes).
    let r = unsafe { getrusage(if self_ { RUSAGE_SELF } else { RUSAGE_CHILDREN }, &mut u) };
    if r == 0 { u[4] as u64 } else { 0 }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    pub instructions: u64,
    pub cycles: u64,
    pub proc_start_abstime: u64,
    pub phys_footprint_peak: u64,
}

/// Current resource usage of this process (`RUSAGE_INFO_V4`).
pub fn usage() -> Usage {
    let mut b = [0u64; 37];
    // SAFETY: `b` has the size of `struct rusage_info_v4` (16-byte uuid + 35 u64 fields).
    let r = unsafe { proc_pid_rusage(getpid(), RUSAGE_INFO_V4, &mut b) };
    if r != 0 {
        return Usage::default();
    }
    Usage { proc_start_abstime: b[10], phys_footprint_peak: b[30], instructions: b[31], cycles: b[32] }
}

/// Nanoseconds since the kernel created this process (includes dyld and Rust start-up).
pub fn ns_since_process_start() -> u64 {
    let start = usage().proc_start_abstime;
    let mut tb = [0u32; 2];
    // SAFETY: both functions only read/write their (correctly sized) arguments.
    let now = unsafe {
        mach_timebase_info(&mut tb);
        mach_absolute_time()
    };
    if tb[1] == 0 || start == 0 {
        return 0;
    }
    ((now.saturating_sub(start)) as u128 * tb[0] as u128 / tb[1] as u128) as u64
}

/// One `printf` argument, already converted to the type its conversion consumes.
#[derive(Clone, Copy, Debug)]
pub enum FmtArg<'a> {
    Int(i64),
    Float(f64),
    Str(Option<&'a CStr>),
}

/// Format exactly one conversion specification (`spec`, e.g. `%08llx`) with up to two
/// `*` width/precision arguments, like C `snprintf`.
pub fn format_one(spec: &CStr, stars: &[c_int], arg: FmtArg) -> Vec<u8> {
    let call = |buf: *mut c_char, n: usize| -> c_int {
        let f = spec.as_ptr();
        // SAFETY: `spec` contains exactly `stars.len()` `*` fields followed by one
        // conversion whose C type matches `arg` (checked by the caller); `buf` is
        // either null with n == 0 or valid for `n` bytes.
        unsafe {
            match (stars, arg) {
                ([], FmtArg::Int(v)) => snprintf(buf, n, f, v),
                ([], FmtArg::Float(v)) => snprintf(buf, n, f, v),
                ([], FmtArg::Str(s)) => snprintf(buf, n, f, s.map_or(std::ptr::null(), |s| s.as_ptr())),
                ([a], FmtArg::Int(v)) => snprintf(buf, n, f, *a, v),
                ([a], FmtArg::Float(v)) => snprintf(buf, n, f, *a, v),
                ([a], FmtArg::Str(s)) => snprintf(buf, n, f, *a, s.map_or(std::ptr::null(), |s| s.as_ptr())),
                ([a, b], FmtArg::Int(v)) => snprintf(buf, n, f, *a, *b, v),
                ([a, b], FmtArg::Float(v)) => snprintf(buf, n, f, *a, *b, v),
                ([a, b], FmtArg::Str(s)) => snprintf(buf, n, f, *a, *b, s.map_or(std::ptr::null(), |s| s.as_ptr())),
                _ => -1,
            }
        }
    };
    let len = call(std::ptr::null_mut(), 0);
    if len < 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; len as usize + 1];
    call(buf.as_mut_ptr().cast(), buf.len());
    buf.truncate(len as usize);
    buf
}

/// Append bytes to C `stdout` (buffered exactly like a compiled program's output).
pub fn stdout_write(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    // SAFETY: `bytes` is valid for its length; `__stdoutp` is libc's stdout stream.
    unsafe {
        fwrite(bytes.as_ptr().cast(), 1, bytes.len(), __stdoutp);
    }
}

pub fn c_puts(s: &CStr) -> i32 {
    // SAFETY: `s` is a valid NUL-terminated string.
    unsafe { puts(s.as_ptr()) }
}

pub fn c_putchar(c: i32) -> i32 {
    // SAFETY: plain value argument.
    unsafe { putchar(c) }
}

pub fn c_flush_stdout() {
    // SAFETY: flushing libc's stdout stream.
    unsafe {
        fflush(__stdoutp);
    }
}

/// Terminate like C `exit`: flushes stdio, then exits with `code`.
pub fn c_exit(code: i32) -> ! {
    // SAFETY: terminates the process; no Rust destructors need to run.
    unsafe { exit(code) }
}

/// Terminate with SIGTRAP *without* flushing stdio, as a compiled program does when it
/// executes `brk` on an integer division by zero.
pub fn trap_now() -> ! {
    // SAFETY: raising a signal whose default action terminates the process.
    unsafe {
        raise(SIGTRAP);
    }
    std::process::abort()
}

pub fn cstring(bytes: Vec<u8>) -> CString {
    CString::new(bytes).unwrap_or_else(|e| {
        let n = e.nul_position();
        let mut v = e.into_vec();
        v.truncate(n);
        CString::new(v).unwrap()
    })
}
