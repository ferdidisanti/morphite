//! Plays a video or a sound in the preview. FFmpeg decodes it, and Windows plays the sound.
//! The sound sets the time, and the pictures follow it. Without sound, a clock does that.

use super::media::{self, What};
use super::preview::Pixels;
use super::process::{self, Group};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::{MMTIME, TIME_SAMPLES};

/// Samples per second of the sound that FFmpeg gives to Windows.
pub const RATE: usize = 48000;
/// One block of sound has 30 milliseconds. A few of them wait at any time.
const BLOCK: usize = RATE * 3 / 100;
const BLOCKS: usize = 6;

/// What to play, and from where to where in seconds.
pub struct Ask {
    pub what: What,
    pub start: f64,
    pub end: f64,
    /// The longest side of the picture in pixels.
    pub limit: u32,
}

/// What the player tells the window.
pub enum Event {
    /// There is a new picture or a new time.
    Tick,
    Ended,
    Failed(String),
}

struct Clock {
    base: f64,
    at: Option<Instant>,
    /// No sound corrects the time anymore.
    free: bool,
}

/// How far the encoder of the result is.
#[derive(Default)]
struct Lead {
    /// Microseconds of the result that exist.
    made: AtomicU64,
    done: AtomicBool,
}

/// The encoder may be this many seconds ahead, and then it waits.
const LEAD: f64 = 20.0;

struct Shared {
    stop: AtomicBool,
    volume: AtomicU32,
    /// The user hears the result and not the original.
    after: AtomicBool,
    /// The film has a sound for the original and another one for the result.
    two_sounds: AtomicBool,
    known: AtomicBool,
    /// The film waits for the encoder.
    waits: AtomicBool,
    clock: Mutex<Clock>,
    picture: Mutex<Option<(Pixels, Option<Pixels>)>>,
    /// The window knows about the picture but has not taken it.
    told: AtomicBool,
    /// The time of the last picture that FFmpeg gave.
    seen: Mutex<Option<f64>>,
    pictures_end: AtomicBool,
    sound_ends: AtomicBool,
    /// The FFmpeg processes. Without their groups they end at once.
    groups: Mutex<Vec<Group>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn now(&self) -> f64 {
        let c = lock(&self.clock);
        let Some(at) = c.at else { return c.base };
        let past = at.elapsed().as_secs_f64();
        // The sound tells its place often. If it waits for something, the time waits too.
        c.base + if c.free { past } else { past.min(0.1) }
    }

    fn set_clock(&self, base: f64, free: bool) {
        *lock(&self.clock) = Clock { base, at: Some(Instant::now()), free };
    }

    fn keep(&self, group: Group) {
        let mut groups = lock(&self.groups);
        if !self.stopped() {
            groups.push(group);
        }
    }

    /// Starts an encoder that writes into `to`. A queue between them lets it work ahead.
    fn feed(self: &Arc<Self>, args: &[String], mut to: impl Write + Send + 'static, start: f64) -> Option<Arc<Lead>> {
        let mut cmd: Command = process::command(process::ffmpeg()?);
        cmd.args(["-hide_banner", "-v", "error", "-nostdin", "-stats_period", "0.1", "-progress", "pipe:2"]).args(args);
        let (mut child, group) = process::feeder(&mut cmd).ok()?;
        self.keep(group);
        let (mut out, told) = (child.stdout.take()?, child.stderr.take()?);
        let lead = Arc::new(Lead::default());
        let (put, take) = mpsc::sync_channel::<Vec<u8>>(1000);
        let l = lead.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(told).lines().map_while(Result::ok) {
                if let Some(time) = line.strip_prefix("out_time_us=").and_then(|t| t.parse().ok()) {
                    l.made.store(time, Ordering::Relaxed);
                }
            }
        });
        let (s, l) = (self.clone(), lead.clone());
        std::thread::spawn(move || {
            let mut bytes = vec![0; 65536];
            while let Ok(n @ 1..) = out.read(&mut bytes) {
                if put.send(bytes[..n].to_vec()).is_err() {
                    break;
                }
                while !s.stopped() && l.made.load(Ordering::Relaxed) as f64 / 1e6 > s.now() - start + LEAD {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            l.done.store(true, Ordering::Relaxed);
        });
        std::thread::spawn(move || {
            while let Ok(bytes) = take.recv() {
                if to.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        Some(lead)
    }

    /// Starts the FFmpeg that decodes, and the one that encodes the result for it.
    fn spawn(self: &Arc<Self>, args: &[String], maker: Option<&[String]>, start: f64) -> Option<(Child, Option<Arc<Lead>>)> {
        let mut cmd: Command = process::command(process::ffmpeg()?);
        cmd.args(["-hide_banner", "-v", "error", "-nostdin"]).args(args);
        if maker.is_some() {
            cmd.stdin(Stdio::piped());
        }
        let (mut child, group) = process::stream(&mut cmd).ok()?;
        self.keep(group);
        let lead = match maker {
            Some(maker) => Some(self.feed(maker, child.stdin.take()?, start)?),
            None => None,
        };
        Some((child, lead))
    }
}

/// Plays until its end, or until this goes away.
pub struct Player(Arc<Shared>);

impl Drop for Player {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
        lock(&self.0.groups).clear();
    }
}

impl Player {
    /// `volume` goes from 0 to 100. With `after`, a comparison starts with the sound of the result.
    pub fn new(ask: Ask, volume: u32, after: bool, tell: impl Fn(Event) + Send + 'static) -> Player {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            volume: AtomicU32::new(volume),
            after: AtomicBool::new(after),
            two_sounds: AtomicBool::new(false),
            known: AtomicBool::new(false),
            waits: AtomicBool::new(false),
            clock: Mutex::new(Clock { base: ask.start, at: None, free: false }),
            picture: Mutex::default(),
            told: AtomicBool::new(false),
            seen: Mutex::default(),
            pictures_end: AtomicBool::new(false),
            sound_ends: AtomicBool::new(false),
            groups: Mutex::default(),
        });
        let player = Player(shared.clone());
        std::thread::spawn(move || {
            let result = play(&shared, &ask, &tell);
            if !shared.stopped() {
                tell(result.map_or_else(Event::Failed, |_| Event::Ended));
            }
            lock(&shared.groups).clear();
        });
        player
    }

    pub fn set_volume(&self, volume: u32) {
        self.0.volume.store(volume, Ordering::Relaxed);
    }

    /// Lets the user hear the result or the original.
    pub fn set_after(&self, after: bool) {
        self.0.after.store(after, Ordering::Relaxed);
    }

    /// True once the player knows what the film has.
    pub fn started(&self) -> bool {
        self.0.known.load(Ordering::Relaxed)
    }

    pub fn two_sounds(&self) -> bool {
        self.0.two_sounds.load(Ordering::Relaxed)
    }

    /// True while the encoder of the result is behind.
    pub fn waits(&self) -> bool {
        self.0.waits.load(Ordering::Relaxed)
    }

    /// The second that plays now.
    pub fn place(&self) -> f64 {
        self.0.now()
    }

    /// The newest picture and the same one of the result, if the window does not have them yet.
    pub fn picture(&self) -> Option<(Pixels, Option<Pixels>)> {
        self.0.told.store(false, Ordering::Relaxed);
        lock(&self.0.picture).take()
    }
}

fn play(s: &Arc<Shared>, ask: &Ask, tell: &dyn Fn(Event)) -> super::Res<()> {
    let film = media::film(&ask.what, ask.start, ask.end, ask.limit, &s.stop)?;
    let has_pictures = film.pictures.is_some();
    let has_sound = film.sound.is_some();
    s.two_sounds.store(film.sound.as_ref().is_some_and(|s| s.both), Ordering::Relaxed);
    s.known.store(true, Ordering::Relaxed);
    let sound = film.sound.map(|part| {
        let (s, start) = (s.clone(), ask.start);
        std::thread::spawn(move || {
            sound(&s, &part, start, has_pictures);
            // The rest of the pictures follows a clock.
            let now = s.now();
            s.set_clock(now, true);
            s.sound_ends.store(true, Ordering::Relaxed);
        })
    });
    if !has_sound {
        s.sound_ends.store(true, Ordering::Relaxed);
    }
    let mut shown = false;
    if let Some(p) = film.pictures {
        shown = pictures(s, &p, ask, has_sound, tell);
        s.pictures_end.store(true, Ordering::Relaxed);
    }
    while !s.stopped() && !s.sound_ends.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(30));
        tell(Event::Tick);
    }
    if let Some(sound) = sound {
        let _ = sound.join();
    }
    if has_pictures && !shown && !s.stopped() { Err("Cannot play this file".into()) } else { Ok(()) }
}

/// Shows each picture at its time. Returns true if there was one.
fn pictures(s: &Arc<Shared>, film: &media::Pictures, ask: &Ask, has_sound: bool, tell: &dyn Fn(Event)) -> bool {
    let ((w, h), fps, start) = (film.size, film.fps, ask.start);
    let begun = Instant::now();
    let Some((mut child, lead)) = s.spawn(&film.args, film.maker.as_deref(), start) else { return false };
    let Some(mut out) = child.stdout.take() else { return false };
    let half = (w * h * 4) as usize;
    let mut bytes = vec![0u8; if film.both { half * 2 } else { half }];
    let mut count = 0u64;
    loop {
        let time = start + count as f64 / fps;
        if let Some(lead) = &lead {
            wait_for(s, lead, time - start, ask.end - start, begun, tell);
        }
        if out.read_exact(&mut bytes).is_err() || s.stopped() {
            break;
        }
        *lock(&s.seen) = Some(time);
        if count == 0 && !has_sound {
            s.set_clock(start, true);
        }
        count += 1;
        let read = |bytes: &[u8]| {
            let pixels = bytes.as_chunks::<4>().0.iter().map(|p| u32::from_le_bytes(*p) | 0xFF00_0000).collect();
            Pixels { w, h, pixels }
        };
        let picture = (read(&bytes[..half]), film.both.then(|| read(&bytes[half..])));
        loop {
            let early = time - s.now();
            if early <= 0.0 || s.stopped() {
                // On a slow computer the clock waits for the pictures.
                if early < -0.1 && !has_sound {
                    s.set_clock(time, true);
                }
                break;
            }
            std::thread::sleep(Duration::from_secs_f64(early.min(0.01)));
        }
        *lock(&s.picture) = Some(picture);
        // The window can lose a message, so now and then it gets another one.
        if !s.told.swap(true, Ordering::Relaxed) || count % 15 == 0 {
            tell(Event::Tick);
        }
    }
    count > 0
}

/// Waits if the encoder has almost nothing left to show. A slow one first gets some seconds of work done,
/// because one long wait is better than many short ones.
fn wait_for(s: &Shared, lead: &Lead, at: f64, length: f64, begun: Instant, tell: &dyn Fn(Event)) {
    let made = || lead.made.load(Ordering::Relaxed) as f64 / 1e6;
    let done = || s.stopped() || lead.done.load(Ordering::Relaxed);
    if done() || made() - at > 0.15 {
        return;
    }
    s.waits.store(true, Ordering::Relaxed);
    loop {
        let fast = made() > begun.elapsed().as_secs_f64() * 1.2;
        let need = if fast { 0.4 } else { 2.5 };
        if done() || made() - at > need || made() > length - 0.1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
        tell(Event::Tick);
    }
    s.waits.store(false, Ordering::Relaxed);
}

/// The strength of the samples. The ear hears half the volume at about a quarter of the strength.
fn strength(volume: u32) -> f32 {
    let v = volume.min(100) as f32 / 100.0;
    v * v
}

/// Plays the sound that FFmpeg gives. Returns at its end, or if Windows has no speakers.
fn sound(s: &Arc<Shared>, film: &media::Sound, start: f64, has_pictures: bool) {
    let Some(mut out) = s.spawn(&film.args, film.maker.as_deref(), start).and_then(|mut c| c.0.stdout.take()) else { return };
    let channels = if film.both { 4 } else { 2 };
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: RATE as u32 * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // Both have their first part before anything starts.
    let mut bytes = vec![0u8; BLOCK * channels * 2];
    let mut length = fill(&mut out, &mut bytes);
    let ready = |time: f64| {
        !has_pictures || s.pictures_end.load(Ordering::Relaxed) || lock(&s.seen).is_some_and(|seen| time <= seen + 0.3)
    };
    while !ready(start) && !s.stopped() {
        std::thread::sleep(Duration::from_millis(5));
    }
    if length == 0 || s.stopped() {
        return;
    }
    let size = size_of::<WAVEHDR>() as u32;
    unsafe {
        let mut device = HWAVEOUT::default();
        if waveOutOpen(Some(&mut device), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) != 0 {
            return;
        }
        // Windows keeps the addresses of these until the end.
        let mut samples = vec![vec![0i16; BLOCK * 2]; BLOCKS];
        let mut heads = vec![WAVEHDR::default(); BLOCKS];
        for (head, data) in heads.iter_mut().zip(&mut samples) {
            head.lpData = windows::core::PSTR(data.as_mut_ptr().cast());
            head.dwBufferLength = (BLOCK * 4) as u32;
            waveOutPrepareHeader(device, head, size);
            head.dwFlags |= WHDR_DONE;
        }
        let heads = heads.as_mut_ptr();
        let mut next = 0;
        let mut written = 0usize;
        let mut started = false;
        while !s.stopped() {
            if started {
                let mut time = MMTIME { wType: TIME_SAMPLES, ..Default::default() };
                waveOutGetPosition(device, &mut time, size_of::<MMTIME>() as u32);
                let played = if time.wType == TIME_SAMPLES { time.u.sample } else { time.u.cb / 4 } as usize;
                s.set_clock(start + played.min(written) as f64 / RATE as f64, false);
                if length == 0 && played >= written {
                    break;
                }
            }
            let head = heads.add(next % BLOCKS);
            let free = std::ptr::read_volatile(&raw const (*head).dwFlags) & WHDR_DONE != 0;
            if length == 0 || !free || !ready(start + written as f64 / RATE as f64) {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let k = strength(s.volume.load(Ordering::Relaxed));
            bytes[length..].fill(0);
            let data = &mut samples[next % BLOCKS];
            // The two sounds run side by side, so the change between them needs no wait.
            let first = if film.both && s.after.load(Ordering::Relaxed) { 2 } else { 0 };
            for (to, from) in data.as_chunks_mut::<2>().0.iter_mut().zip(bytes.as_chunks::<2>().0.chunks(channels)) {
                *to = [0, 1].map(|i| (i16::from_le_bytes(from[first + i]) as f32 * k) as i16);
            }
            (*head).dwFlags &= !WHDR_DONE;
            if waveOutWrite(device, head, size) != 0 {
                break;
            }
            if !started {
                s.set_clock(start, false);
                started = true;
            }
            written += BLOCK;
            next += 1;
            length = fill(&mut out, &mut bytes);
        }
        waveOutReset(device);
        for i in 0..BLOCKS {
            waveOutUnprepareHeader(device, heads.add(i), size);
        }
        waveOutClose(device);
    }
}

/// Reads until `to` is full or the stream ends. Returns the number of bytes.
fn fill(from: &mut impl Read, to: &mut [u8]) -> usize {
    let mut at = 0;
    while at < to.len() {
        match from.read(&mut to[at..]) {
            Ok(n) if n > 0 => at += n,
            _ => break,
        }
    }
    at / 4 * 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_ends_at_the_original() {
        assert_eq!((strength(0), strength(50), strength(100), strength(200)), (0.0, 0.25, 1.0, 1.0));
    }

    #[test]
    fn fills_from_short_reads() {
        struct Drops(usize);
        impl Read for Drops {
            fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.min(3).min(to.len());
                self.0 -= n;
                Ok(n)
            }
        }
        assert_eq!(fill(&mut Drops(100), &mut [0; 16]), 16);
        assert_eq!(fill(&mut Drops(10), &mut [0; 16]), 8);
    }
}
