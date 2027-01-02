//! Archive conversion with libarchive, which ships with Windows as `archiveint.dll`.
//!
//! `tar.exe` uses the same library but crashes on names outside the Windows code page.
//! The work runs in a second copy of this program, so a damaged archive cannot crash the window.

use super::{Job, Res, process};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::Path;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{HSTRING, PCSTR, PWSTR, w};

pub const WORKER_FLAG: &str = "--archive-worker";

pub fn convert(job: &Job) -> Res<Option<String>> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = process::command(program);
    cmd.arg(WORKER_FLAG).arg(job.to.id).arg(job.src).arg(job.out());
    let mut entries = None;
    let mut failure = None;
    let ended = process::run(job, &mut cmd, |line| {
        if let Some(p) = line.strip_prefix("progress ") {
            (job.progress)(p.parse().unwrap_or(0.0));
        } else if let Some(n) = line.strip_prefix("done ") {
            entries = Some(n.to_string());
        } else if let Some(e) = line.strip_prefix("error ") {
            failure = Some(e.to_string());
        }
    });
    match (failure, entries) {
        (Some(e), _) => {
            let lower = e.to_lowercase();
            let locked = lower.contains("passphrase") || lower.contains("encrypt");
            Err(if locked { "The archive has a password".into() } else { e })
        }
        (None, Some(n)) => Ok(Some(format!("{n} {}", if n == "1" { "entry" } else { "entries" }))),
        (None, None) => Err(ended.err().unwrap_or_else(|| "The archive is damaged".into())),
    }
}

/// The entry point of the second process. Arguments: format id, source, target.
pub fn worker(args: &[std::ffi::OsString]) -> bool {
    let [to, src, out] = args else { return false };
    match unsafe { repack(&to.to_string_lossy(), Path::new(src), Path::new(out)) } {
        Ok(n) => println!("done {n}"),
        Err(e) => println!("error {}", e.replace(['\r', '\n'], " ")),
    }
    true
}

type Handle = *mut c_void;
type Wide = *const u16;

/// Declares a struct that holds functions of `archiveint.dll` and a loader that finds them all.
macro_rules! library {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Lib { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }
        impl Lib {
            unsafe fn load() -> Res<Lib> {
                unsafe {
                    let dll = LoadLibraryExW(w!("archiveint.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                        .map_err(|_| "This Windows version has no archive library")?;
                    Ok(Lib { $($name: {
                        let symbol = concat!(stringify!($name), "\0");
                        let found = GetProcAddress(dll, PCSTR(symbol.as_ptr()));
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(
                            found.ok_or("This Windows version has an older archive library")?)
                    },)* })
                }
            }
        }
    };
}

library! {
    archive_read_new() -> Handle;
    archive_read_support_filter_all(Handle) -> c_int;
    archive_read_support_format_all(Handle) -> c_int;
    archive_read_open_filename_w(Handle, Wide, usize) -> c_int;
    archive_read_next_header(Handle, *mut Handle) -> c_int;
    archive_read_data(Handle, *mut u8, usize) -> isize;
    archive_read_free(Handle) -> c_int;
    archive_filter_bytes(Handle, c_int) -> i64;
    archive_write_new() -> Handle;
    archive_write_set_format_zip(Handle) -> c_int;
    archive_write_set_format_7zip(Handle) -> c_int;
    archive_write_set_format_pax_restricted(Handle) -> c_int;
    archive_write_add_filter_gzip(Handle) -> c_int;
    archive_write_add_filter_xz(Handle) -> c_int;
    archive_write_add_filter_zstd(Handle) -> c_int;
    archive_write_set_options(Handle, *const c_char) -> c_int;
    archive_write_open_filename_w(Handle, Wide) -> c_int;
    archive_write_header(Handle, Handle) -> c_int;
    archive_write_data(Handle, *const u8, usize) -> isize;
    archive_write_close(Handle) -> c_int;
    archive_write_free(Handle) -> c_int;
    archive_error_string(Handle) -> *const c_char;
    archive_entry_clone(Handle) -> Handle;
    archive_entry_free(Handle);
    archive_entry_pathname_w(Handle) -> Wide;
    archive_entry_copy_pathname_w(Handle, Wide);
    archive_entry_symlink_w(Handle) -> Wide;
    archive_entry_copy_symlink_w(Handle, Wide);
    archive_entry_hardlink_w(Handle) -> Wide;
    archive_entry_copy_hardlink_w(Handle, Wide);
}

const END: c_int = 1;
/// Results below this one are errors. This one is a warning.
const WARN: c_int = -20;

impl Lib {
    unsafe fn error(&self, a: Handle) -> String {
        unsafe {
            let text = (self.archive_error_string)(a);
            if text.is_null() {
                "The archive is damaged".into()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            }
        }
    }

    unsafe fn check(&self, a: Handle, code: c_int) -> Res<c_int> {
        if code < WARN { Err(unsafe { self.error(a) }) } else { Ok(code) }
    }

    unsafe fn open(&self, path: &Path) -> Res<Handle> {
        unsafe {
            let r = (self.archive_read_new)();
            (self.archive_read_support_filter_all)(r);
            (self.archive_read_support_format_all)(r);
            let wide = HSTRING::from(path);
            self.check(r, (self.archive_read_open_filename_w)(r, wide.as_ptr(), 1 << 18))?;
            Ok(r)
        }
    }
}

unsafe fn repack(to: &str, src: &Path, out: &Path) -> Res<usize> {
    unsafe {
        let lib = Lib::load()?;
        let size = std::fs::metadata(src).map_err(|e| e.to_string())?.len().max(1);
        let r = lib.open(src)?;
        let w = (lib.archive_write_new)();
        lib.check(
            w,
            match to {
                "zip" => (lib.archive_write_set_format_zip)(w),
                "7z" => (lib.archive_write_set_format_7zip)(w),
                _ => (lib.archive_write_set_format_pax_restricted)(w),
            },
        )?;
        match to {
            "tgz" => lib.check(w, (lib.archive_write_add_filter_gzip)(w))?,
            "txz" => lib.check(w, (lib.archive_write_add_filter_xz)(w))?,
            "tzst" => lib.check(w, (lib.archive_write_add_filter_zstd)(w))?,
            _ => 0,
        };
        // Each format knows only some of these options, so failures are normal.
        for option in [c"hdrcharset=UTF-8", c"xz:threads=0", c"zstd:threads=0"] {
            (lib.archive_write_set_options)(w, option.as_ptr());
        }
        let wide = HSTRING::from(out);
        lib.check(w, (lib.archive_write_open_filename_w)(w, wide.as_ptr()))?;

        let mut count = 0;
        let mut shown = 0;
        let mut buffer = vec![0u8; 1 << 18];
        let mut entry: Handle = std::ptr::null_mut();
        while lib.check(r, (lib.archive_read_next_header)(r, &mut entry))? != END {
            let copy = (lib.archive_entry_clone)(entry);
            let name = (lib.archive_entry_pathname_w)(entry);
            if name.is_null() {
                return Err("The archive has a file name that cannot be read".into());
            }
            // Setting the wide name drops the one in the old code page.
            (lib.archive_entry_copy_pathname_w)(copy, name);
            let link = (lib.archive_entry_symlink_w)(entry);
            if !link.is_null() {
                (lib.archive_entry_copy_symlink_w)(copy, link);
            }
            let link = (lib.archive_entry_hardlink_w)(entry);
            if !link.is_null() {
                (lib.archive_entry_copy_hardlink_w)(copy, link);
            }
            if (lib.archive_write_header)(w, copy) < WARN {
                let name = PWSTR(name as *mut u16).to_string().unwrap_or_default();
                return Err(format!("{name}: {}", lib.error(w)));
            }
            (lib.archive_entry_free)(copy);
            loop {
                let n = (lib.archive_read_data)(r, buffer.as_mut_ptr(), buffer.len());
                if n < 0 {
                    return Err(lib.error(r));
                }
                if n == 0 {
                    break;
                }
                let mut sent = 0;
                while sent < n as usize {
                    let m = (lib.archive_write_data)(w, buffer.as_ptr().add(sent), n as usize - sent);
                    if m <= 0 {
                        return Err(lib.error(w));
                    }
                    sent += m as usize;
                }
                let percent = (lib.archive_filter_bytes)(r, -1) as u64 * 100 / size;
                if percent > shown {
                    shown = percent;
                    println!("progress {}", percent as f32 / 100.0);
                }
            }
            count += 1;
        }
        lib.check(w, (lib.archive_write_close)(w))?;
        (lib.archive_write_free)(w);
        (lib.archive_read_free)(r);
        if count == 0 {
            return Err("The archive is empty".into());
        }

        let check = lib.open(out)?;
        let mut written = 0;
        while lib.check(check, (lib.archive_read_next_header)(check, &mut entry))? != END {
            written += 1;
        }
        if written != count {
            return Err(format!("Only {written} of {count} entries could be copied"));
        }
        Ok(count)
    }
}
