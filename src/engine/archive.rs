//! Archive conversion with libarchive, which ships with Windows as `archiveint.dll`.
//!
//! `tar.exe` uses the same library but crashes on names outside the Windows code page.
//! The work runs in a second copy of this program, so a damaged archive cannot crash the window.

use super::{Job, Res, pack, process};
use libdeflater::crc32;
use rayon::prelude::*;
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
type WriteTo = unsafe extern "C" fn(Handle, *mut c_void, *const u8, usize) -> isize;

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
    archive_read_support_filter_zstd(Handle) -> c_int;
    archive_read_support_format_raw(Handle) -> c_int;
    archive_read_open_memory(Handle, *const u8, usize) -> c_int;
    archive_read_open_filename_w(Handle, Wide, usize) -> c_int;
    archive_read_next_header(Handle, *mut Handle) -> c_int;
    archive_read_data(Handle, *mut u8, usize) -> isize;
    archive_read_free(Handle) -> c_int;
    archive_filter_bytes(Handle, c_int) -> i64;
    archive_write_new() -> Handle;
    archive_write_set_format_zip(Handle) -> c_int;
    archive_write_set_format_7zip(Handle) -> c_int;
    archive_write_set_format_pax_restricted(Handle) -> c_int;
    archive_write_add_filter_xz(Handle) -> c_int;
    archive_write_add_filter_zstd(Handle) -> c_int;
    archive_write_set_options(Handle, *const c_char) -> c_int;
    archive_write_open_filename_w(Handle, Wide) -> c_int;
    archive_write_open(Handle, *mut c_void, *const c_void, WriteTo, *const c_void) -> c_int;
    archive_write_set_bytes_in_last_block(Handle, c_int) -> c_int;
    archive_write_set_format_raw(Handle) -> c_int;
    archive_write_header(Handle, Handle) -> c_int;
    archive_write_data(Handle, *const u8, usize) -> isize;
    archive_write_close(Handle) -> c_int;
    archive_write_free(Handle) -> c_int;
    archive_error_string(Handle) -> *const c_char;
    archive_entry_new() -> Handle;
    archive_entry_set_filetype(Handle, u32);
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
    unsafe fn writer(&self, to: &str) -> Res<Handle> {
        unsafe {
            let w = (self.archive_write_new)();
            let format = match to {
                "zip" => self.archive_write_set_format_zip,
                "7z" => self.archive_write_set_format_7zip,
                _ => self.archive_write_set_format_pax_restricted,
            };
            self.check(w, format(w))?;
            match to {
                "txz" => self.check(w, (self.archive_write_add_filter_xz)(w))?,
                "tzst" => self.check(w, (self.archive_write_add_filter_zstd)(w))?,
                _ => 0,
            };
            (self.archive_write_set_options)(w, c"hdrcharset=UTF-8".as_ptr());
            Ok(w)
        }
    }

    unsafe fn open_memory(&self, w: Handle, memory: &mut Memory) -> Res<c_int> {
        unsafe {
            (self.archive_write_set_bytes_in_last_block)(w, 1);
            let none = std::ptr::null();
            self.check(w, (self.archive_write_open)(w, memory as *mut Memory as *mut c_void, none, into_memory, none))
        }
    }

    unsafe fn send(&self, w: Handle, mut data: &[u8]) -> Res<()> {
        while !data.is_empty() {
            let n = unsafe { (self.archive_write_data)(w, data.as_ptr(), data.len()) };
            if n <= 0 {
                return Err(unsafe { self.error(w) });
            }
            data = &data[n as usize..];
        }
        Ok(())
    }

    /// Packs data as an XZ or a Zstandard file.
    unsafe fn packed(&self, data: &[u8], xz: bool) -> Res<Vec<u8>> {
        unsafe {
            let w = (self.archive_write_new)();
            self.check(w, (self.archive_write_set_format_raw)(w))?;
            let filter = if xz { self.archive_write_add_filter_xz } else { self.archive_write_add_filter_zstd };
            self.check(w, filter(w))?;
            (self.archive_write_set_options)(w, if xz { c"xz:compression-level=7" } else { c"zstd:compression-level=6" }.as_ptr());
            let mut memory = Memory { data: vec![], room: ROOM };
            self.open_memory(w, &mut memory)?;
            let entry = (self.archive_entry_new)();
            (self.archive_entry_set_filetype)(entry, 0o100000);
            self.check(w, (self.archive_write_header)(w, entry))?;
            (self.archive_entry_free)(entry);
            self.send(w, data)?;
            self.check(w, (self.archive_write_close)(w))?;
            (self.archive_write_free)(w);
            Ok(memory.data)
        }
    }

    /// True if a Zstandard file holds this data.
    unsafe fn holds(&self, packed: &[u8], mut data: &[u8]) -> bool {
        unsafe {
            let r = (self.archive_read_new)();
            (self.archive_read_support_filter_zstd)(r);
            (self.archive_read_support_format_raw)(r);
            let mut entry: Handle = std::ptr::null_mut();
            let mut buffer = vec![0; 1 << 16];
            let mut same = (self.archive_read_open_memory)(r, packed.as_ptr(), packed.len()) == 0 && (self.archive_read_next_header)(r, &mut entry) == 0;
            while same {
                let n = (self.archive_read_data)(r, buffer.as_mut_ptr(), buffer.len());
                if n <= 0 {
                    same = n == 0 && data.is_empty();
                    break;
                }
                let Some(rest) = data.strip_prefix(&buffer[..n as usize]) else {
                    same = false;
                    break;
                };
                data = rest;
            }
            (self.archive_read_free)(r);
            same
        }
    }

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
        let size = std::fs::metadata(src).map_err(|e| e.to_string())?.len();
        // A small 7Z is as fast in one piece, and smaller.
        let side_by_side = match to {
            "zip" | "tgz" | "txz" | "tzst" => true,
            "7z" => size * if src.extension().is_some_and(|e| e.eq_ignore_ascii_case("tar")) { 1 } else { 5 } > BLOCK as u64,
            _ => false,
        };
        let quick = if side_by_side { on_all_cores(&lib, to, src) } else { None };
        let count = match quick {
            Some((count, data)) => {
                std::fs::write(out, data).map_err(|e| e.to_string())?;
                // Each block was already compared with its data.
                if to == "tzst" && count > 0 {
                    return Ok(count);
                }
                count
            }
            None => {
                let w = lib.writer(to)?;
                let options: &[&CStr] = match to {
                    // The next level has a larger dictionary and takes twice the memory. Small archives do not fill it.
                    "7z" if size > 1 << 19 => &[c"7zip:compression-level=7"],
                    "txz" => &[c"xz:threads=0"],
                    "tzst" => &[c"zstd:threads=0", c"zstd:compression-level=6"],
                    _ => &[],
                };
                options.iter().for_each(|o| _ = (lib.archive_write_set_options)(w, o.as_ptr()));
                let wide = HSTRING::from(out);
                lib.check(w, (lib.archive_write_open_filename_w)(w, wide.as_ptr()))?;
                copy(&lib, src, w)?
            }
        };
        if count == 0 {
            return Err("The archive is empty".into());
        }

        let mut entry: Handle = std::ptr::null_mut();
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

/// Writes all entries of the archive `src` to `w` and closes it. Gives their number.
unsafe fn copy(lib: &Lib, src: &Path, w: Handle) -> Res<usize> {
    unsafe {
        let size = std::fs::metadata(src).map_err(|e| e.to_string())?.len().max(1);
        let r = lib.open(src)?;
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
                lib.send(w, &buffer[..n as usize])?;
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
        Ok(count)
    }
}

// The library packs on one core. For most archives it only puts the entries together in memory,
// and the functions below pack the result on all cores.

/// The most data that stays in memory, in bytes.
const ROOM: usize = 1 << 30;
/// The most data in one block of a 7Z. Larger blocks are a little smaller in total, but keep fewer cores busy.
const BLOCK: usize = 12 << 20;

struct Memory {
    data: Vec<u8>,
    room: usize,
}

unsafe extern "C" fn into_memory(_: Handle, memory: *mut c_void, data: *const u8, length: usize) -> isize {
    unsafe {
        let memory = &mut *(memory as *mut Memory);
        if memory.data.len() + length > memory.room {
            return -1;
        }
        memory.data.extend_from_slice(std::slice::from_raw_parts(data, length));
        length as isize
    }
}

/// The number of entries and the finished archive. Nothing if the usual way has to do it, as for very large archives.
unsafe fn on_all_cores(lib: &Lib, to: &str, src: &Path) -> Option<(usize, Vec<u8>)> {
    unsafe {
        let w = lib.writer(if matches!(to, "txz" | "tzst") { "tar" } else { to }).ok()?;
        let room = ROOM.min((process::free_megabytes() as usize) << 18);
        // The files take at least as much space as the packed ones.
        let size = std::fs::metadata(src).map_or(0, |m| m.len() as usize) + (1 << 16);
        let mut memory = Memory { data: Vec::with_capacity(size.min(room)), room };
        for option in [c"zip:compression=store", c"7zip:compression=store"] {
            (lib.archive_write_set_options)(w, option.as_ptr());
        }
        lib.open_memory(w, &mut memory).ok()?;
        let count = copy(lib, src, w).ok()?;
        let data = memory.data;
        let made = match to {
            "zip" => pack_zip(&data)?,
            "tgz" => gzip(&data),
            "txz" => one_xz(&blocks(lib, &data, true, 14 << 20)?)?,
            // Several files in a row are one file for every program that reads Zstandard.
            "tzst" => blocks(lib, &data, false, (data.len() / 32).clamp(1 << 20, 4 << 20))?.concat(),
            _ => pack_7z(&data, |d| lzma(lib, d))?,
        };
        Some((count, made))
    }
}

/// Packs blocks of the same size, with `most` bytes at most, side by side. Each becomes an XZ or a Zstandard file.
fn blocks(lib: &Lib, data: &[u8], xz: bool, most: usize) -> Option<Vec<Vec<u8>>> {
    // Each block needs about 200 MB.
    let workers = (process::free_megabytes() / 4 / 200).clamp(1, 16) as usize;
    let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().ok()?;
    let size = data.len().div_ceil(data.len().div_ceil(most).max(1));
    let pack = |b: &[u8]| unsafe { lib.packed(b, xz).ok().filter(|p| xz || lib.holds(p, b)) };
    pool.install(|| data.par_chunks(size).map(pack).collect())
}

/// Packs data as LZMA2. Also gives the byte for the size of the dictionary.
fn lzma(lib: &Lib, data: &[u8]) -> Option<(Vec<u8>, u8)> {
    let blocks = blocks(lib, data, true, BLOCK)?.iter().map(|b| blocks_of_xz(b)).collect::<Option<Vec<_>>>()?;
    let mut all = vec![];
    // A zero ends the data.
    blocks.iter().for_each(|b| all.extend(&b.0[..b.0.len() - 1]));
    all.push(0);
    Some((all, blocks[0].1))
}

/// The strongest level takes too long for a large archive.
fn strength(length: usize) -> i32 {
    if length < 4 << 20 { 12 } else { 10 }
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 2, 0xFF];
    let pieces: Vec<_> = data.chunks(4 << 20).collect();
    // The other compressor in the program makes longer blocks. That is better for data that mostly repeats.
    let repeats = pack::deflate(&data[..data.len().min(1 << 20)], 1).len() * 50 < data.len().min(1 << 20);
    let packed = if repeats { long_blocks(&pieces) } else { None };
    let packed = packed.unwrap_or_else(|| pack::deflate_all(&pieces, strength(data.len())));
    out.extend(packed);
    out.extend(crc32(data).to_le_bytes());
    out.extend((data.len() as u32).to_le_bytes());
    out
}

/// Packs pieces into one stream with few blocks.
fn long_blocks(pieces: &[&[u8]]) -> Option<Vec<u8>> {
    use miniz_oxide::deflate::{core::*, stream};
    use miniz_oxide::{DataFormat, MZFlush};
    let pack = |(i, piece): (usize, &&[u8])| {
        let mut c = CompressorOxide::default();
        c.set_format_and_level(DataFormat::Raw, 6);
        let mut out = vec![0; piece.len() / 2 + 1024];
        let end = if i + 1 == pieces.len() { MZFlush::Finish } else { MZFlush::Sync };
        let done = stream::deflate(&mut c, piece, &mut out, end);
        out.truncate(done.bytes_written);
        // A full buffer means that the data did not repeat after all.
        (done.bytes_consumed == piece.len() && done.bytes_written < piece.len() / 2).then_some(out)
    };
    Some(pieces.par_iter().enumerate().map(pack).collect::<Option<Vec<_>>>()?.concat())
}

fn short(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn long(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Packs the files of a ZIP that only stores them. Names, times and everything else stay.
fn pack_zip(zip: &[u8]) -> Option<Vec<u8>> {
    let end = zip.len().checked_sub(22)?;
    (zip[end..].starts_with(b"PK\x05\x06")).then_some(())?;
    let (count, mut at) = (short(zip, end + 10)?, long(zip, end + 16)?);
    // Archives with more than this use the 64 bit form.
    (count < 0xFFFF && at < 0xFFFF_FFFF).then_some(())?;
    let mut entries = vec![];
    for _ in 0..count {
        let length = 46 + short(zip, at + 28)? + short(zip, at + 30)? + short(zip, at + 32)?;
        let entry = zip.get(at..at + length)?;
        (entry.starts_with(b"PK\x01\x02") && short(entry, 10)? == 0).then_some(())?;
        let start = long(entry, 42)?;
        let head = zip.get(start..start + 30 + short(zip, start + 26)? + short(zip, start + 28)?)?;
        let from = start + head.len();
        entries.push((entry, head, zip.get(from..from + long(entry, 24)?)?));
        at += length;
    }
    let level = strength(zip.len());
    let packed: Vec<_> = entries.par_iter().map(|e| Some(pack::deflate(e.2, level)).filter(|p| p.len() < e.2.len())).collect();
    let (mut out, mut directory) = (vec![], vec![]);
    for ((entry, head, data), packed) in entries.into_iter().zip(packed) {
        let mut entry = entry.to_vec();
        entry[42..46].copy_from_slice(&(out.len() as u32).to_le_bytes());
        // The sizes are known now, so they stand before the data and not after it.
        entry[8] &= !8;
        if let Some(packed) = &packed {
            (entry[6], entry[10]) = (20, 8);
            entry[20..24].copy_from_slice(&(packed.len() as u32).to_le_bytes());
        }
        out.extend(b"PK\x03\x04");
        out.extend(&entry[6..30]);
        let names = 30 + short(head, 26)?;
        // The 64 bit sizes have no use in a small archive.
        let extra = without_large_sizes(&head[names..])?;
        out.extend((extra.len() as u16).to_le_bytes());
        out.extend(&head[30..names]);
        out.extend(extra);
        out.extend(packed.as_deref().unwrap_or(data));
        directory.extend(entry);
    }
    let start = out.len();
    out.extend(&directory);
    let mut tail = zip[end..].to_vec();
    tail[12..16].copy_from_slice(&(directory.len() as u32).to_le_bytes());
    tail[16..20].copy_from_slice(&(start as u32).to_le_bytes());
    out.extend(tail);
    Some(out)
}

fn without_large_sizes(mut extra: &[u8]) -> Option<Vec<u8>> {
    let mut kept = vec![];
    while !extra.is_empty() {
        let (part, rest) = extra.split_at_checked(4 + short(extra, 2)?)?;
        if short(part, 0)? != 1 {
            kept.extend(part);
        }
        extra = rest;
    }
    Some(kept)
}

/// A number as 7Z stores it: the first byte says how many bytes follow.
fn number(n: usize) -> Vec<u8> {
    for more in 0..8 {
        if n < 1 << (7 * (more + 1)) {
            let mask = !(0xFFu16 >> more) as u8;
            let mut out = vec![mask | (n >> (8 * more)) as u8];
            out.extend(&n.to_le_bytes()[..more]);
            return out;
        }
    }
    [&[0xFF][..], &n.to_le_bytes()].concat()
}

/// Reads such a number, and moves on to the next one.
fn next_number(b: &mut &[u8]) -> Option<usize> {
    let first = *b.split_off_first()?;
    let more = first.leading_ones() as usize;
    let mut bytes = [0; 8];
    bytes[..more].copy_from_slice(b.split_off(..more)?);
    // The first byte has the highest bits.
    let high = if more < 7 { (first as usize & (0x7F >> more)) << (8 * more) } else { 0 };
    Some(usize::from_le_bytes(bytes) | high)
}

/// Packs the data of a 7Z that only stores it. `lzma` gives LZMA2 data and the byte for the size of its dictionary.
fn pack_7z(plain: &[u8], lzma: impl Fn(&[u8]) -> Option<(Vec<u8>, u8)>) -> Option<Vec<u8>> {
    let length = long(plain, 12)? + (long(plain, 16)? << 32);
    let (data, header) = plain.get(32..)?.split_at_checked(length)?;
    // The header first describes the files as they are stored: each one is a piece of its own.
    let mut rest = header.strip_prefix(&[1, 4, 6, 0])?;
    let count = next_number(&mut rest)?;
    (rest.split_off_first() == Some(&9)).then_some(())?;
    let start = rest;
    let sizes = (0..count).map(|_| next_number(&mut rest)).collect::<Option<Vec<_>>>()?;
    let same_sizes = &start[..start.len() - rest.len()];
    let stored = [&[0, 7, 11][..], &number(count), &[0], &[1, 1, 0].repeat(count), &[12], same_sizes, &[0, 8]].concat();
    let sums_and_names = rest.strip_prefix(&stored[..])?;
    // Now all files are one piece. The checksums and the names stay.
    let mut files = [&[12][..], &number(data.len()), &[0, 8]].concat();
    if count > 1 {
        files.extend([&[13][..], &number(count), &[9]].concat());
        sizes[..count - 1].iter().for_each(|s| files.extend(number(*s)));
    }
    let describe = |at: usize, length: usize, dictionary: u8| {
        [&[6][..], &number(at), &[1, 9], &number(length), &[0, 7, 11, 1, 0, 1, 0x21, 0x21, 1, dictionary]].concat()
    };
    let (packed, dictionary) = lzma(data)?;
    let header = [&[1, 4][..], &describe(0, packed.len(), dictionary), &files, sums_and_names].concat();
    let (small, dictionary) = lzma(&header)?;
    let end = [
        &[0x17][..],
        &describe(packed.len(), small.len(), dictionary),
        &[12],
        &number(header.len()),
        &[10, 1],
        &crc32(&header).to_le_bytes(),
        &[0, 0],
    ]
    .concat();
    let place = [
        &((packed.len() + small.len()) as u64).to_le_bytes()[..],
        &(end.len() as u64).to_le_bytes(),
        &crc32(&end).to_le_bytes(),
    ]
    .concat();
    Some([&plain[..8], &crc32(&place).to_le_bytes(), &place, &packed, &small, &end].concat())
}

/// The packed size and the real size of each block in an XZ file.
fn sizes_of_xz(xz: &[u8]) -> Option<Vec<(usize, usize)>> {
    let mut index = xz.get(xz.len().checked_sub(12 + (long(xz, xz.len() - 8)? + 1) * 4)?..)?;
    let mut next = || {
        let mut n = 0;
        for shift in 0..9 {
            let b = *index.split_off_first()?;
            n |= (b as usize & 127) << (7 * shift);
            if b < 128 {
                return Some(n);
            }
        }
        None
    };
    (next()? == 0).then_some(())?;
    (0..next()?).map(|_| Some((next()?, next()?))).collect()
}

/// Joins XZ files into one with all their blocks.
fn one_xz(files: &[Vec<u8>]) -> Option<Vec<u8>> {
    let mut out = files.first()?.get(..12)?.to_vec();
    let mut sizes = vec![];
    for file in files {
        // All files say the same about their checksums.
        file.starts_with(&out[..12]).then_some(())?;
        let own = sizes_of_xz(file)?;
        out.extend(file.get(12..12 + own.iter().map(|s| s.0.next_multiple_of(4)).sum::<usize>())?);
        sizes.extend(own);
    }
    let mut index = vec![0];
    let numbers = std::iter::once(sizes.len()).chain(sizes.iter().flat_map(|s| [s.0, s.1]));
    for mut n in numbers {
        while n > 127 {
            index.push(n as u8 | 128);
            n >>= 7;
        }
        index.push(n as u8);
    }
    index.resize(index.len().next_multiple_of(4), 0);
    index.extend(crc32(&index).to_le_bytes());
    let end = [&(index.len() as u32 / 4 - 1).to_le_bytes()[..], &out[6..8]].concat();
    out.extend(index);
    out.extend(crc32(&end).to_le_bytes());
    out.extend(end);
    out.extend(b"YZ");
    Some(out)
}

/// Takes the LZMA2 data out of an XZ file and joins its blocks.
fn blocks_of_xz(xz: &[u8]) -> Option<(Vec<u8>, u8)> {
    let check = match *xz.get(7)? { 0 => 0, 1 => 4, 4 => 8, 10 => 32, _ => return None };
    let (mut at, mut out, mut dictionary) = (12, vec![], 0);
    for (length, _) in sizes_of_xz(xz)? {
        let block = xz.get(at..at + length)?;
        let head = (block[0] as usize + 1) * 4;
        // The only filter is LZMA2. Its number, the length and the size of the dictionary come before the zeros and the CRC.
        let end = block[..head - 4].iter().rposition(|b| *b == 0x21)?;
        dictionary = dictionary.max(*block.get(end + 2)?);
        let (last, data) = block.get(head..length - check)?.split_last()?;
        (*last == 0).then_some(())?;
        out.extend(data);
        at += length.next_multiple_of(4);
    }
    out.push(0);
    Some((out, dictionary))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_7z() {
        for n in [0, 127, 128, 0x3FFF, 0x4000, 0xAB_CDEF, 0x1234_5678, 1 << 34, 1 << 47, 1 << 55, 1 << 60] {
            let bytes = [number(n), vec![7]].concat();
            let mut rest = &bytes[..];
            assert_eq!((next_number(&mut rest), rest), (Some(n), &[7][..]), "{n}");
        }
    }

    /// Writes files with these contents, packs them, and reads them again with the library.
    fn round_trip(to: &str, files: &[&[u8]]) -> Vec<Vec<u8>> {
        let dir = std::env::temp_dir().join(format!("morphite-archive-{to}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, out) = (dir.join("a.zip"), dir.join("b"));
        unsafe {
            let lib = Lib::load().unwrap();
            let w = lib.writer("zip").unwrap();
            lib.check(w, (lib.archive_write_open_filename_w)(w, HSTRING::from(src.as_path()).as_ptr())).unwrap();
            for (i, data) in files.iter().enumerate() {
                let entry = (lib.archive_entry_new)();
                (lib.archive_entry_set_filetype)(entry, 0o100000);
                (lib.archive_entry_copy_pathname_w)(entry, HSTRING::from(format!("á{i}.txt")).as_ptr());
                lib.check(w, (lib.archive_write_header)(w, entry)).unwrap();
                lib.send(w, data).unwrap();
            }
            lib.check(w, (lib.archive_write_close)(w)).unwrap();
            let (count, made) = on_all_cores(&lib, to, &src).unwrap();
            assert_eq!(count, files.len());
            std::fs::write(&out, made).unwrap();
            let r = lib.open(&out).unwrap();
            let (mut entry, mut all) = (std::ptr::null_mut(), vec![]);
            while lib.check(r, (lib.archive_read_next_header)(r, &mut entry)).unwrap() != END {
                assert_eq!(PWSTR((lib.archive_entry_pathname_w)(entry) as *mut u16).to_string().unwrap(), format!("á{}.txt", all.len()));
                let mut data = vec![0; 1 << 24];
                let mut length = 0;
                loop {
                    let n = (lib.archive_read_data)(r, data[length..].as_mut_ptr(), data.len() - length);
                    assert!(n >= 0, "{}", lib.error(r));
                    if n == 0 {
                        break;
                    }
                    length += n as usize;
                }
                data.truncate(length);
                all.push(data);
            }
            (lib.archive_read_free)(r);
            let _ = std::fs::remove_dir_all(&dir);
            all
        }
    }

    #[test]
    fn packed_archives_keep_every_file() {
        let long = "The same line again. ".repeat(20_000).into_bytes();
        // More than one block.
        let large: Vec<u8> = (0..3_000_000u32).flat_map(|i| (i / 3).to_le_bytes()).collect();
        for to in ["zip", "7z", "tgz", "txz", "tzst"] {
            // A 7Z has its empty files at the end.
            for files in [&[&long[..], b"x", &long[..777], &large, b""][..], &[b"one"]] {
                assert!(round_trip(to, files) == files, "{to}");
            }
        }
    }
}
