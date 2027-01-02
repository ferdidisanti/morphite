//! Installs and uninstalls Morphite for the current user. Nothing here needs an administrator.
//!
//! The installer is the same file as the program. It installs if its name contains "setup".

use super::parts::{self, Part, Say};
use super::{CANCELLED, Res, err};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, w};

const EXE: &str = "morphite.exe";
const LICENSE: &str = include_str!("../../LICENSE");
const LIBRARIES: &str = "THIRD-PARTY-LICENSES.txt";
const LIBRARIES_TEXT: &str = include_str!(concat!(env!("OUT_DIR"), "/licenses.txt"));
const LIBRARIES_START: &[u8] = b"Morphite contains these Rust libraries.";
const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Morphite");

pub use super::process::{app_dir, enter_worker_thread};

/// What the user chose in the installer.
#[derive(Clone)]
pub struct Install {
    pub app: PathBuf,
    pub desktop: bool,
    pub parts: Vec<Part>,
}

/// What the user chose to delete.
#[derive(Clone)]
pub struct Uninstall {
    pub program: bool,
    pub settings: bool,
    pub parts: Vec<Part>,
}

/// True if this file is the installer.
pub fn is_installer() -> bool {
    std::env::current_exe().is_ok_and(|exe| is_setup_name(&exe))
}

/// Browsers add a number to a second download, as in "morphite-setup (1).exe".
fn is_setup_name(exe: &Path) -> bool {
    exe.file_stem().is_some_and(|name| name.to_string_lossy().to_lowercase().contains("setup"))
}

/// The folder of the installed copy, or else the usual one.
pub fn install_dir() -> PathBuf {
    let usual = || PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\Morphite");
    installed_dir().unwrap_or_else(usual)
}

/// The folder that the installer wrote to the registry.
fn installed_dir() -> Option<PathBuf> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    let data = Some(text.as_mut_ptr().cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, w!("InstallLocation"), RRF_RT_REG_SZ, None, data, Some(&mut size)) }
        .ok()
        .ok()?;
    let length = text.iter().position(|c| *c == 0).filter(|n| *n > 0)?;
    Some(PathBuf::from(String::from_utf16_lossy(&text[..length])))
}

fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// True if a window of the program `exe` is open in another process.
fn is_open(exe: &Path) -> bool {
    let mut window = None;
    unsafe {
        while let Ok(found) = FindWindowExW(None, window, w!("Morphite"), None) {
            window = Some(found);
            let mut id = 0;
            GetWindowThreadProcessId(found, Some(&mut id));
            if id == std::process::id() {
                continue;
            }
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else { continue };
            let mut name = [0u16; 1024];
            let mut length = name.len() as u32;
            let known = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length);
            let _ = CloseHandle(process);
            if known.is_ok() && same(Path::new(&String::from_utf16_lossy(&name[..length as usize])), exe) {
                return true;
            }
        }
    }
    false
}

/// Writes the program and the license texts into the folder.
fn copy_files(app: &Path, exe: &Path) -> Res<()> {
    let bad = err::<std::io::Error>("Cannot write to the folder");
    let own = std::env::current_exe().and_then(std::fs::read).map_err(&bad)?;
    std::fs::create_dir_all(app).map_err(&bad)?;
    let new = app.join("morphite.new");
    let placed = std::fs::write(&new, &own).and_then(|_| std::fs::rename(&new, exe));
    if placed.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    placed.map_err(&bad)?;
    std::fs::write(app.join("LICENSE"), LICENSE).map_err(&bad)?;
    std::fs::write(app.join(LIBRARIES), LIBRARIES_TEXT).map_err(&bad)?;
    Ok(())
}

/// Installs the program, then downloads the chosen programs.
/// Returns what did not work after the program itself was in place.
pub fn install(choice: &Install, cancel: &AtomicBool, say: Say) -> Res<Vec<String>> {
    let app = &choice.app;
    let exe = app.join(EXE);
    if is_open(&exe) {
        return Err("Morphite is open. Close it and try again".into());
    }
    say("Copying Morphite", 0.0);
    copy_files(app, &exe)?;

    let mut problems = vec![];
    for (wanted, folder) in [(true, FOLDERID_Programs), (choice.desktop, FOLDERID_Desktop)] {
        if wanted && let Err(e) = shortcut(&exe, &folder) {
            problems.push(format!("Windows could not make a shortcut: {}", e.message()));
        }
    }
    register(app, &exe);
    for part in &choice.parts {
        let told = |step: &'static str, p: f32| say(step_name(*part, step), p);
        match parts::install(*part, app, cancel, &told) {
            Ok(()) => update_size(app),
            Err(e) if e == CANCELLED => {
                problems.push(format!("{} was skipped", part.name()));
                break;
            }
            Err(e) => problems.push(format!("{} is not installed. {e}", part.name())),
        }
    }
    Ok(problems)
}

/// Names the program together with the step.
fn step_name(part: Part, step: &str) -> &'static str {
    match (part, step) {
        (Part::Ffmpeg, "Downloading") => "Downloading FFmpeg",
        (Part::Ffmpeg, "Checking") => "Checking FFmpeg",
        (Part::Ffmpeg, _) => "Unpacking FFmpeg",
        (_, "Downloading") => "Downloading LibreOffice",
        (_, "Checking") => "Checking LibreOffice",
        (_, "Stopping") => "Stopping",
        _ => "Unpacking LibreOffice",
    }
}

fn shortcut_file(folder: &GUID) -> windows::core::Result<PathBuf> {
    unsafe {
        let text = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None)?;
        let path = text.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        Ok(path?.join("Morphite.lnk"))
    }
}

fn shortcut(exe: &Path, folder: &GUID) -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe))?;
        link.SetDescription(w!("Converts, compresses and compares files on this PC, and makes GIFs, ASCII pictures and PDFs"))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut_file(folder)?.as_path()), true)
    }
}

fn set_text(name: PCWSTR, text: impl Into<HSTRING>) {
    let text: HSTRING = text.into();
    let bytes = (text.len() as u32 + 1) * 2;
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, REG_SZ.0, Some(text.as_ptr().cast()), bytes);
    }
}

fn set_number(name: PCWSTR, number: u32) {
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, REG_DWORD.0, Some((&raw const number).cast()), 4);
    }
}

/// Adds Morphite to the list of apps in the Windows settings.
fn register(app: &Path, exe: &Path) {
    set_text(w!("DisplayName"), "Morphite");
    set_text(w!("DisplayVersion"), env!("CARGO_PKG_VERSION"));
    set_text(w!("Publisher"), "Morphite contributors");
    set_text(w!("URLInfoAbout"), env!("CARGO_PKG_REPOSITORY"));
    set_text(w!("DisplayIcon"), exe);
    set_text(w!("InstallLocation"), app);
    set_text(w!("UninstallString"), format!("\"{}\" --uninstall", exe.display()));
    set_number(w!("NoModify"), 1);
    set_number(w!("NoRepair"), 1);
    update_size(app);
}

/// Writes the size that the Windows settings show. Does nothing for a portable copy.
pub fn update_size(app: &Path) {
    if installed_dir().is_some_and(|d| same(&d, app)) {
        let exe = std::fs::metadata(app.join(EXE)).map_or(0, |m| m.len());
        let parts: u64 = Part::ALL.iter().filter(|p| p.ours(app)).map(|p| p.bytes()).sum();
        set_number(w!("EstimatedSize"), ((exe + parts) / 1024) as u32);
    }
}

/// Deletes what the user chose. The program file itself stays until `delete_program`.
pub fn uninstall(choice: &Uninstall, say: &dyn Fn(&'static str)) -> Res<()> {
    let app = app_dir();
    if std::env::current_exe().is_ok_and(|exe| is_open(&exe)) {
        return Err("Another Morphite window is open. Close it and try again".into());
    }
    for part in &choice.parts {
        say(if *part == Part::Ffmpeg { "Deleting FFmpeg" } else { "Deleting LibreOffice" });
        parts::remove(*part, &app)?;
    }
    if !choice.program {
        update_size(&app);
    }
    if choice.settings {
        say("Deleting settings");
        // Only files that Morphite makes. Folders go away when they are empty.
        let dir = |var| PathBuf::from(std::env::var_os(var).unwrap_or_default()).join("Morphite");
        let (settings, cache) = (dir("APPDATA"), dir("LOCALAPPDATA"));
        for file in ["settings.txt", "recent.txt"] {
            let _ = std::fs::remove_file(settings.join(file));
        }
        let _ = std::fs::remove_dir_all(cache.join("libreoffice"));
        let _ = std::fs::remove_dir(settings);
        let _ = std::fs::remove_dir(cache);
    }
    if choice.program {
        say("Deleting Morphite");
        if installed_dir().is_some_and(|d| same(&d, &app)) {
            for folder in [FOLDERID_Programs, FOLDERID_Desktop] {
                if let Ok(file) = shortcut_file(&folder) {
                    let _ = std::fs::remove_file(file);
                }
            }
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
            }
        }
        // Another program can have files with these names, so the text must match.
        for (name, start) in [("LICENSE", LICENSE.as_bytes()), (LIBRARIES, LIBRARIES_START)] {
            let file = app.join(name);
            if std::fs::read(&file).is_ok_and(|t| t.starts_with(start)) {
                let _ = std::fs::remove_file(file);
            }
        }
    }
    Ok(())
}

/// Takes the program file out of its folder, and deletes the folder if nothing else is in it. Returns the file if the
/// user has to delete it.
///
/// Windows does not delete a running program, but it can move one. The file goes to the temporary folder, which Windows
/// cleans.
pub fn delete_program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = app_dir();
    let away = std::env::temp_dir().join(format!("morphite-uninstalled-{}.exe", std::process::id()));
    // A folder cannot be deleted while a program works in it.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    // This fails if the folder is on another drive.
    if std::fs::rename(&exe, away).is_err() {
        return Some(exe);
    }
    let _ = std::fs::remove_dir(dir);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_makes_the_installer() {
        for (name, setup) in [("morphite-1.0.0-setup.exe", true), ("Morphite-Setup (1).exe", true), ("morphite.exe", false)] {
            assert_eq!(is_setup_name(&Path::new("C:/setup").join(name)), setup, "{name}");
        }
    }

    #[test]
    fn installing_twice_keeps_one_copy() {
        let app = std::env::temp_dir().join(format!("morphite-test-{}", std::process::id()));
        let exe = app.join(EXE);
        copy_files(&app, &exe).unwrap();
        copy_files(&app, &exe).unwrap();
        let own = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        assert!(std::fs::read(&exe).unwrap() == own);
        assert!(std::fs::read(app.join(LIBRARIES)).unwrap().starts_with(LIBRARIES_START));
        assert_eq!(std::fs::read_dir(&app).unwrap().count(), 3);
        std::fs::remove_dir_all(app).unwrap();
    }
}
