//! Pictures of a video from the end to the start. Turning them around takes memory, so small parts of the video
//! go one after the other, the last one first, through a pipe into the FFmpeg that makes the new video.

use super::*;
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_OUTBOUND};
use windows::Win32::System::Pipes::*;
use windows::core::HSTRING;

/// The most bytes of pictures in one part.
const ROOM: usize = 300 << 20;

#[derive(Clone, Debug)]
pub struct Rewind {
    path: PathBuf,
    pipe: String,
    size: (u32, u32),
    /// Pictures in a second of the file.
    rate: f64,
    pixels: &'static str,
    /// The second of the file where the first picture ends, and how many pictures there are.
    end: f64,
    count: u64,
}

impl Rewind {
    pub fn new(path: &Path, size: (u32, u32), rate: f64, pixels: &'static str, end: f64, seconds: f64) -> Rewind {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let pipe = format!(r"\\.\pipe\morphite-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        // A picture that is only partly inside belongs to what the user cut away, except at the start of the file.
        let all = seconds.min(end) * rate;
        let count = if end - seconds > 1e-3 { (all + 0.01).floor() } else { (all - 0.01).ceil() }.max(1.0) as u64;
        let even = |v: u32| (v + v % 2).max(2);
        Rewind { path: path.into(), pipe, size: (even(size.0), even(size.1)), rate, pixels, end, count }
    }

    /// The options that read the pipe.
    pub fn input(&self) -> Vec<String> {
        let (w, h) = self.size;
        let mut a = strings(&["-f", "rawvideo", "-pixel_format", self.pixels, "-video_size", &format!("{w}x{h}"), "-framerate", &format!("{:.6}", self.rate)]);
        a.extend(["-i".into(), self.pipe.clone()]);
        a
    }

    fn frame(&self) -> usize {
        let deep = if self.pixels.contains("p10") { 2 } else { 1 };
        self.size.0 as usize * self.size.1 as usize * 3 / 2 * deep
    }

    /// Opens the pipe, and fills it as soon as something reads it.
    pub fn start(self) -> Res<Running> {
        let name = HSTRING::from(&self.pipe);
        let handle = unsafe { CreateNamedPipeW(&name, PIPE_ACCESS_OUTBOUND, PIPE_TYPE_BYTE | PIPE_WAIT, 1, 1 << 20, 0, 0, None) };
        if handle == INVALID_HANDLE_VALUE {
            return Err("Cannot open a pipe for the pictures".into());
        }
        let mut to = unsafe { File::from_raw_handle(handle.0) };
        let stop = Arc::new(AtomicBool::new(false));
        let running = Running { stop: stop.clone(), pipe: self.pipe.clone() };
        std::thread::spawn(move || {
            // An error here can mean that the reader was faster, and then the writing works.
            let _ = unsafe { ConnectNamedPipe(HANDLE(to.as_raw_handle()), None) };
            if !stop.load(Ordering::Relaxed) {
                self.fill(&mut to, &stop);
                // What the reader has not taken yet stays until the pipe closes.
                let _ = unsafe { FlushFileBuffers(HANDLE(to.as_raw_handle())) };
            }
        });
        Ok(running)
    }

    /// The parts in the order of the new video: the first picture and the number of them. The first parts are
    /// short, so that the preview starts fast.
    fn parts(&self) -> Vec<(u64, u64)> {
        let most = (ROOM / self.frame()).clamp(12, 150) as u64;
        let (mut all, mut at, mut seconds) = (vec![], 0, 0.5);
        while at < self.count {
            let n = ((seconds * self.rate) as u64).clamp(1, most).min(self.count - at);
            all.push((at, n));
            at += n;
            seconds = f64::min(seconds * 2.0, 8.0);
        }
        all
    }

    fn command(&self, from: f64, seconds: f64, filter: &str) -> Option<std::process::Command> {
        let mut cmd = process::command(process::ffmpeg()?);
        cmd.args(["-v", "error", "-nostdin", "-ss", &format!("{from:.4}"), "-t", &format!("{seconds:.4}")]).args(input(&self.path));
        let (w, h) = self.size;
        cmd.args(["-map", "0:v:0", "-vf", &format!("fps={:.6}:start_time=0,{filter}scale={w}:{h}:out_range=tv,format={}", self.rate, self.pixels)]);
        cmd.args(["-fps_mode", "passthrough", "-f", "rawvideo", "-"]);
        Some(cmd)
    }

    /// Starts to read a part. It gives exactly `n` pictures, or none if the file has none there.
    fn read(&self, (at, n): (u64, u64)) -> Option<(std::process::Child, process::Group)> {
        // A little earlier, so that rounding does not lose the first picture.
        let from = (self.end - (at + n) as f64 / self.rate - 0.002).max(0.0);
        let filter = format!("tpad=stop=-1:stop_mode=clone,trim=end_frame={n},reverse,");
        process::stream(&mut self.command(from, (n as f64 + 0.4) / self.rate, &filter)?).ok()
    }

    /// The last picture before a part. Some files have more sound than pictures.
    fn last_before(&self, (at, n): (u64, u64)) -> Option<Vec<u8>> {
        let to = self.end - at as f64 / self.rate;
        [1.0, 10.0, 60.0].into_iter().find_map(|back| {
            let from = (to - n as f64 / self.rate - back).max(0.0);
            let bytes = process::output(&mut self.command(from, to - from, "reverse,trim=end_frame=1,")?)?.0;
            (bytes.len() == self.frame()).then_some(bytes)
        })
    }

    fn fill(&self, to: &mut File, stop: &AtomicBool) -> Option<()> {
        let parts = self.parts();
        // The next part gets ready while the one before it goes out.
        let mut next = self.read(parts[0]);
        let mut bytes = vec![0; self.frame()];
        for (i, part) in parts.iter().enumerate() {
            let mut now = next.take();
            next = parts.get(i + 1).and_then(|p| self.read(*p));
            let mut out = now.as_mut().and_then(|c| c.0.stdout.take());
            let mut empty = true;
            for _ in 0..part.1 {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                // Without a picture, the one before shows again.
                if out.as_mut().is_some_and(|o| o.read_exact(&mut bytes).is_ok()) {
                    empty = false;
                } else {
                    out = None;
                    if empty && let Some(last) = self.last_before(*part) {
                        bytes = last;
                    }
                    empty = false;
                }
                to.write_all(&bytes).ok()?;
            }
        }
        Some(())
    }
}

/// Fills the pipe until this goes away.
pub struct Running {
    stop: Arc<AtomicBool>,
    pipe: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // If nothing read the pipe, its thread still waits for that.
        let _ = File::open(&self.pipe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_cover_all_pictures() {
        let one = Rewind::new(Path::new("a"), (1921, 1080), 30.0, "yuv420p", 100.0, 90.0);
        assert_eq!((one.size, one.count), ((1922, 1080), 2700));
        let parts = one.parts();
        assert_eq!((parts[0], parts[1]), ((0, 15), (15, 30)));
        assert_eq!(parts.iter().map(|p| p.1).sum::<u64>(), 2700);
        assert!(parts.iter().all(|p| p.1 as usize * one.frame() <= ROOM));
        // A file cannot give more than it has.
        assert_eq!(Rewind::new(Path::new("a"), (2, 2), 10.0, "yuv420p", 2.0, 5.0).count, 20);
    }
}
