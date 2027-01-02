//! Finds and runs helper programs. They run hidden, at low priority, and end when the app ends.

use super::{Job, Res, err};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;

pub fn enter_worker_thread() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// Gives the free parts of the heaps back to Windows.
pub fn tidy() {
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    // The version of the request, and no flags.
    let ask = [1u32, 0];
    let _ = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some(&raw const ask as _), size_of_val(&ask)) };
}

/// The memory that no program uses now.
pub fn free_megabytes() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut now = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let known = unsafe { GlobalMemoryStatusEx(&mut now) }.is_ok();
    if known { now.ullAvailPhys >> 20 } else { 1024 }
}

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_default()
}

/// The folder of this program.
pub fn app_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf())).unwrap_or_default()
}

/// The FFmpeg to use. The result is kept, because some conversions ask for it once per file.
pub fn ffmpeg() -> Option<PathBuf> {
    static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if !last.as_ref().is_some_and(|p| p.is_file()) {
        *last = find_ffmpeg(&app_dir());
    }
    last.clone()
}

/// The FFmpeg that Morphite downloaded, then one in the folder `app`, then one on PATH, then one from winget.
pub fn find_ffmpeg(app: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    [app.join(r"programs\ffmpeg"), app.to_path_buf()]
        .into_iter()
        .chain(std::env::split_paths(&path))
        // A program that winget just installed is not on the PATH of programs that already run.
        .chain([env_dir("LOCALAPPDATA").join(r"Microsoft\WinGet\Links")])
        .filter(|p| p.is_absolute())
        .map(|d| d.join("ffmpeg.exe"))
        .find(|p| p.is_file())
}

pub fn edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .map(|v| env_dir(v).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|p| p.is_file())
}

pub fn libreoffice() -> Option<PathBuf> {
    find_libreoffice(&app_dir())
}

/// The LibreOffice that Morphite downloaded, then a `LibreOffice` folder in `app`, then the installed one.
pub fn find_libreoffice(app: &Path) -> Option<PathBuf> {
    let beside = [app.join(r"programs\LibreOffice\program"), app.join(r"LibreOffice\program")];
    let usual = ["ProgramFiles", "ProgramFiles(x86)"].iter().map(|v| env_dir(v).join(r"LibreOffice\program"));
    beside.into_iter().chain(registered_libreoffice()).chain(usual).map(|d| d.join("soffice.exe")).find(|p| p.is_file())
}

/// The folder that the LibreOffice installer wrote to the registry.
fn registered_libreoffice() -> Option<PathBuf> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let mut text = [0u16; 512];
    let mut size = size_of_val(&text) as u32;
    let key = windows::core::w!(r"SOFTWARE\LibreOffice\UNO\InstallPath");
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, None, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) }
        .ok()
        .ok()?;
    let length = text.iter().position(|c| *c == 0)?;
    Some(PathBuf::from(String::from_utf16_lossy(&text[..length])))
}

pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}

/// For work that ends in a few seconds while the user waits. Otherwise a busy program could hold it up for long.
pub fn soon(c: &mut Command) {
    c.creation_flags(CREATE_NO_WINDOW.0);
}

/// A Windows job object. Closing it ends every process inside, also when this app crashes.
pub struct Group(HANDLE);

// Any thread may close a handle.
unsafe impl Send for Group {}

impl Drop for Group {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn spawn(cmd: &mut Command) -> Res<(Child, Group)> {
    unsafe {
        let group = Group(CreateJobObjectW(None, None).map_err(err("Cannot start the helper program"))?);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&info) as u32;
        let _ = SetInformationJobObject(group.0, JobObjectExtendedLimitInformation, &info as *const _ as _, size);
        let child = cmd.spawn().map_err(err("Cannot start the helper program"))?;
        let _ = AssignProcessToJobObject(group.0, HANDLE(child.as_raw_handle()));
        Ok((child, group))
    }
}

/// Starts a program that writes to standard output while something else reads it. It ends with its group.
pub fn stream(cmd: &mut Command) -> Res<(Child, Group)> {
    // The user waits for each picture, so this one is not in the background.
    spawn(cmd.stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0))
}

/// Starts a program that another one reads from. It tells its progress on standard error.
pub fn feeder(cmd: &mut Command) -> Res<(Child, Group)> {
    // The user waits for it, and the estimate of the size can wait.
    spawn(cmd.creation_flags(CREATE_NO_WINDOW.0))
}

/// Starts a program that reads from standard input and works in the background. It ends with its group.
pub fn sink(cmd: &mut Command) -> Res<(Child, Group)> {
    spawn(cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()))
}

/// Starts a program that reads questions from standard input and writes answers to standard output.
pub fn talk(cmd: &mut Command) -> Res<(Child, Group)> {
    // The user waits for the answers.
    spawn(cmd.stdin(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0))
}

/// Waits until the program ends, but not longer than this many milliseconds.
fn wait(child: &Child, most: u32) {
    unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), most) };
}

/// Runs a program to the end and calls `tick` four times per second. Returns the exit code and standard error.
pub fn watch(cancel: &AtomicBool, cmd: &mut Command, mut tick: impl FnMut()) -> Res<(i32, String)> {
    let (mut child, _group) = spawn(cmd.stdout(Stdio::null()))?;
    let mut turn = 0;
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            let mut text = String::new();
            if let Some(mut errors) = child.stderr.take() {
                let _ = errors.read_to_string(&mut text);
            }
            return Ok((status.code().unwrap_or(-1), text));
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(super::CANCELLED.into());
        }
        if turn % 10 == 0 {
            tick();
        }
        turn += 1;
        wait(&child, 25);
    }
}

/// Runs a program that ends soon, and returns what it wrote to standard output and standard error.
pub fn output(cmd: &mut Command) -> Option<(Vec<u8>, String)> {
    let (mut child, _group) = spawn(cmd).ok()?;
    let mut stdout = child.stdout.take()?;
    let mut stderr = child.stderr.take()?;
    std::thread::scope(|scope| {
        let errors = scope.spawn(move || {
            let mut bytes = vec![];
            let _ = stderr.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let mut bytes = vec![];
        let _ = stdout.read_to_end(&mut bytes);
        let _ = child.wait();
        Some((bytes, errors.join().unwrap_or_default()))
    })
}

/// Starts a program that hands its work to other processes, and waits until `done` returns true.
/// All of those processes end when this returns.
pub fn run_until(job: &Job, cmd: &mut Command, done: impl Fn() -> bool) -> Res<()> {
    let (_child, _group) = spawn(cmd.stdout(Stdio::null()).stderr(Stdio::null()))?;
    let start = Instant::now();
    while !done() {
        job.check()?;
        if start.elapsed() > Duration::from_secs(120) {
            return Err("The helper program took too long".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// Runs a program to the end. Calls `on_line` for each line of standard output.
/// Returns standard error as text.
pub fn run(job: &Job, cmd: &mut Command, mut on_line: impl FnMut(&str) + Send) -> Res<String> {
    let (mut child, _group) = spawn(cmd)?;
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    std::thread::scope(|scope| {
        let errors = scope.spawn(move || {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        });
        scope.spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = Vec::new();
            while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                on_line(String::from_utf8_lossy(&line).trim_end());
                line.clear();
            }
        });
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(e) => return Err(e.to_string()),
            }
            if job.check().is_err() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(super::CANCELLED.into());
            }
            wait(&child, 15);
        };
        let text = errors.join().unwrap_or_default();
        if status.success() {
            Ok(text)
        } else {
            let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("The helper program failed");
            Err(last.trim().to_string())
        }
    })
}
