//! Downloads FFmpeg and LibreOffice when the user asks for it. This is the only code that goes online.
//! Both go to the `programs` folder next to the app, so the uninstaller knows what Morphite added.

use super::{CANCELLED, Res, err, process};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::core::HSTRING;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Ffmpeg,
    LibreOffice,
}

struct Source {
    /// The second address is used if the first one fails.
    urls: &'static [&'static str],
    bytes: u64,
    sha256: &'static str,
    /// Bytes on disk after unpacking.
    unpacked: u64,
}

/// What an installation is doing, and how much of it is done (0 to 1).
pub type Say<'a> = &'a (dyn Fn(&'static str, f32) + Sync);

impl Part {
    pub const ALL: [Part; 2] = [Part::Ffmpeg, Part::LibreOffice];

    pub fn name(self) -> &'static str {
        match self {
            Part::Ffmpeg => "FFmpeg",
            Part::LibreOffice => "LibreOffice",
        }
    }

    /// What does not work without this program.
    pub fn loss(self) -> &'static str {
        match self {
            Part::Ffmpeg => "Without it, video, audio and AVIF files do not convert.",
            Part::LibreOffice => "Without it, Word, Excel and PowerPoint files do not convert.",
        }
    }

    pub fn size(self) -> &'static str {
        match self {
            Part::Ffmpeg => "35 MB download",
            Part::LibreOffice => "359 MB download, 1.6 GB on disk",
        }
    }

    fn source(self) -> Source {
        match self {
            Part::Ffmpeg => Source {
                urls: &["https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.7z"],
                bytes: 36_671_021,
                sha256: "835b9a733445ba7a56a37a26cf7bde84e2f3ce7da2a8ec984276bb2abb1b922c",
                unpacked: 110 << 20,
            },
            Part::LibreOffice => Source {
                urls: &[
                    "https://download.documentfoundation.org/libreoffice/stable/26.8.3/win/x86_64/LibreOffice_26.8.3_Win_x86-64.msi",
                    "https://downloadarchive.documentfoundation.org/libreoffice/old/26.8.3.1/win/x86_64/LibreOffice_26.8.3.1_Win_x86-64.msi",
                ],
                bytes: 376_311_808,
                sha256: "0e6918c273eabbdbbd800ee0dacbbf130a14c13c2e4cec861b06dd59e015bf94",
                unpacked: 1650 << 20,
            },
        }
    }

    fn folder(self, app: &Path) -> PathBuf {
        app.join("programs").join(self.name().to_lowercase())
    }

    /// Bytes on disk.
    pub fn bytes(self) -> u64 {
        self.source().unpacked
    }

    /// True if Morphite downloaded this program into the folder `app`.
    pub fn ours(self, app: &Path) -> bool {
        self.folder(app).is_dir()
    }
}

fn free_space(dir: &Path) -> u64 {
    let mut free = 0;
    unsafe {
        let dir = HSTRING::from(dir);
        let _ = windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&dir, Some(&mut free), None, None);
    }
    free
}

/// Deletes a folder. Programs that just ended can hold files in it for a moment.
fn delete(dir: &Path) -> bool {
    for _ in 0..40 {
        if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

/// A folder for unfinished files. It is deleted at the end.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        delete(&self.0);
        // Goes away only if it is empty.
        let _ = self.0.parent().map(std::fs::remove_dir);
    }
}

pub fn install(part: Part, app: &Path, cancel: &AtomicBool, say: Say) -> Res<()> {
    let source = part.source();
    let target = part.folder(app);
    let programs = app.join("programs");
    let name = part.name();
    say("Downloading", 0.0);
    std::fs::create_dir_all(&programs).map_err(err("Cannot write to the Morphite folder"))?;
    let work = Work(programs.join(format!("{}-new", name.to_lowercase())));
    if !delete(&work.0) {
        return Err(format!("Another copy of Morphite is installing {name}"));
    }
    std::fs::create_dir(&work.0).map_err(err("Cannot write to the Morphite folder"))?;
    // LibreOffice puts a copy of its installer next to the unpacked files.
    let needed = source.bytes * 2 + source.unpacked + (200 << 20);
    if free_space(&programs) < needed {
        return Err(format!("{name} needs {:.1} GB of free space", needed as f64 / (1u64 << 30) as f64));
    }

    let file = work.0.join(if part == Part::Ffmpeg { "ffmpeg.7z" } else { "libreoffice.msi" });
    download(&source, &file, cancel, say)?;
    say("Unpacking", 0.0);
    let out = work.0.join("out");
    std::fs::create_dir(&out).map_err(err("Cannot unpack the download"))?;
    match part {
        Part::Ffmpeg => unpack_ffmpeg(&file, &out, cancel)?,
        Part::LibreOffice => unpack_libreoffice(&file, &out, source.unpacked, cancel, say)?,
    }
    if target.exists() {
        remove(part, app)?;
    }
    // A virus scanner can hold the new files for a moment.
    let mut tries = 0;
    while let Err(e) = std::fs::rename(&out, &target) {
        tries += 1;
        if tries > 40 {
            return Err(format!("Cannot save {name}: {e}"));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

/// Deletes a program that Morphite downloaded.
pub fn remove(part: Part, app: &Path) -> Res<()> {
    let old = part.folder(app);
    if old.exists() {
        // Windows refuses to rename a folder while a program in it runs. So this deletes all files or none.
        let new = old.with_extension("old");
        let moved = (delete(&new) && std::fs::rename(&old, &new).is_ok()).then(|| delete(&new));
        if moved != Some(true) {
            return Err(format!("{} is in use. Close it and try again", part.name()));
        }
    }
    let _ = std::fs::remove_dir(app.join("programs"));
    Ok(())
}

fn system(program: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32").join(program)
}

/// Downloads with the `curl.exe` of Windows and checks the SHA-256 hash.
fn download(source: &Source, file: &Path, cancel: &AtomicBool, say: Say) -> Res<()> {
    let mut problem = String::new();
    for url in source.urls {
        let mut curl = process::command(system("curl.exe"));
        // `-q` ignores a curl configuration file of the user.
        curl.args(["-q", "-fsSL", "--proto", "=https", "--retry", "2", "--connect-timeout", "20"]);
        curl.args(["--speed-limit", "2000", "--speed-time", "60", "-o"]).arg(file).arg(url);
        let part = || std::fs::metadata(file).map_or(0, |m| m.len()) as f32 / source.bytes as f32;
        let (code, text) = process::watch(cancel, &mut curl, || say("Downloading", part().min(1.0)))?;
        problem = match code {
            0 => {
                say("Checking", 1.0);
                if sha256(file, cancel)? == source.sha256 {
                    return Ok(());
                }
                "The download is not the expected file, so it was deleted".into()
            }
            5..=7 => "No internet connection".into(),
            28 => "The download is too slow or stopped".into(),
            _ => format!("The download failed. {}", text.trim().trim_start_matches("curl: ")),
        };
        let _ = std::fs::remove_file(file);
    }
    Err(problem)
}

fn sha256(file: &Path, cancel: &AtomicBool) -> Res<String> {
    use windows::Win32::Security::Cryptography::*;
    let mut file = std::fs::File::open(file).map_err(err("Cannot read the download"))?;
    let mut buffer = vec![0u8; 1 << 20];
    let mut hash = BCRYPT_HASH_HANDLE::default();
    let mut digest = [0u8; 32];
    let result = (|| unsafe {
        BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, None, None, 0).ok().map_err(err("Cannot check the download"))?;
        loop {
            let n = file.read(&mut buffer).map_err(err("Cannot read the download"))?;
            if n == 0 {
                break;
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.to_string());
            }
            BCryptHashData(hash, &buffer[..n], 0).ok().map_err(err("Cannot check the download"))?;
        }
        BCryptFinishHash(hash, &mut digest, 0).ok().map_err(err("Cannot check the download"))
    })();
    unsafe {
        let _ = BCryptDestroyHash(hash);
    }
    result.map(|_| digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn unpack_ffmpeg(file: &Path, out: &Path, cancel: &AtomicBool) -> Res<()> {
    let mut tar = process::command(system("tar.exe"));
    tar.arg("-xf").arg(file).arg("-C").arg(out).args(["--strip-components", "1", "*/bin/ffmpeg.exe", "*/LICENSE"]);
    let (code, text) = process::watch(cancel, &mut tar, || {})?;
    let moved = std::fs::rename(out.join(r"bin\ffmpeg.exe"), out.join("ffmpeg.exe"));
    if code != 0 || moved.is_err() {
        return Err(format!("Cannot unpack FFmpeg. {}", text.trim()));
    }
    let _ = std::fs::remove_dir(out.join("bin"));
    Ok(())
}

/// Copies the files out of the installer. This needs no administrator and changes nothing else on the PC.
fn unpack_libreoffice(file: &Path, out: &Path, size: u64, cancel: &AtomicBool, say: Say) -> Res<()> {
    let mut msi = process::command(system("msiexec.exe"));
    // `msiexec` wants the quotes after the equals sign.
    msi.raw_arg(format!("/a \"{}\" /qn TARGETDIR=\"{}\"", file.display(), out.display()));
    let (before, mut most) = (free_space(out), 0.0f32);
    let code = process::watch(cancel, &mut msi, || {
        most = most.max(before.saturating_sub(free_space(out)) as f32 / size as f32);
        say("Unpacking", most.min(0.99));
    });
    if code.is_err() {
        // The Windows service that unpacks goes on for some seconds and can make folders again.
        say("Stopping", 0.0);
        let mut quiet = 0;
        for _ in 0..60 {
            quiet = if out.exists() { 0 } else { quiet + 1 };
            let _ = std::fs::remove_dir_all(out);
            if quiet == 10 {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    let (code, _) = code?;
    match code {
        0 => {}
        1618 => return Err("Windows is installing another program. Try again when it is done".into()),
        _ => return Err(format!("Cannot unpack LibreOffice (code {code})")),
    }
    if !out.join(r"program\soffice.exe").is_file() {
        return Err("Cannot unpack LibreOffice".into());
    }
    // The normal installer puts these in the Windows folder. LibreOffice finds them here too.
    for (from, to) in [("System64", "program"), ("Fonts", r"share\fonts\truetype")] {
        let to = out.join(to);
        std::fs::create_dir_all(&to).map_err(err("Cannot unpack LibreOffice"))?;
        for entry in std::fs::read_dir(out.join(from)).into_iter().flatten().flatten() {
            let _ = std::fs::rename(entry.path(), to.join(entry.file_name()));
        }
    }
    for unused in ["System64", "System", "Fonts", "help"] {
        let _ = std::fs::remove_dir_all(out.join(unused));
    }
    let _ = std::fs::remove_file(out.join(file.file_name().unwrap_or_default()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_match_the_standard() {
        let file = std::env::temp_dir().join(format!("morphite-hash-{}", std::process::id()));
        std::fs::write(&file, "abc").unwrap();
        let hash = sha256(&file, &AtomicBool::new(false)).unwrap();
        let _ = std::fs::remove_file(&file);
        assert_eq!(hash, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn only_downloaded_programs_are_ours() {
        let app = std::env::temp_dir().join(format!("morphite-parts-{}", std::process::id()));
        std::fs::create_dir_all(app.join("LibreOffice")).unwrap();
        std::fs::create_dir_all(app.join(r"programs\ffmpeg")).unwrap();
        let ours = Part::ALL.map(|p| p.ours(&app));
        remove(Part::Ffmpeg, &app).unwrap();
        remove(Part::LibreOffice, &app).unwrap();
        let left = (app.join("LibreOffice").exists(), app.join("programs").exists());
        std::fs::remove_dir_all(&app).unwrap();
        assert_eq!((ours, left), ([true, false], (true, false)));
    }
}
