//! The expected size of a new video, sound or merge.
//! Work that ends soon is done to its end, so its size is exact. From a longer video, short pieces are encoded. The
//! packets of the original tell how much happens at each place. How much larger or smaller the new video is changes
//! from scene to scene, so every other place takes that from the pieces that are near in time and have a similar size.

use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The length of a piece in seconds.
const PIECE: f64 = 2.0;
/// How many pieces every estimate has, and how many a size limit needs for each quality.
const FEW: usize = 8;
/// How many pieces show how the fast mode of a slow encoder differs from the real one.
const PAIRS: usize = 4;
/// The most pieces of an estimate.
const MANY: usize = 24;
/// Work that ends before this time is done to its end. Slow encoders get the second one.
const SOON: Duration = Duration::from_millis(1100);
const LATER: Duration = Duration::from_millis(2600);
/// After this time, no more pieces start on a slow computer.
const LAST: Duration = Duration::from_secs(8);
/// After this time, the search for a size limit tries no other quality.
const SHORT: Duration = Duration::from_millis(1700);
/// A whole file is only done to its end if that takes less than this.
const QUICK: Duration = Duration::from_secs(3);
/// The longest work for a video of a few seconds, which has no pieces.
const LONGEST: Duration = Duration::from_secs(20);
/// Pieces start a program each, so they take longer than the same seconds in one go.
const SLOWER: f64 = 1.5;
/// The real mode of a slow encoder takes this many times longer than the fast one.
const SLOW: f64 = 5.0;

pub struct Found {
    pub bytes: f64,
    pub exact: bool,
    pub note: Option<String>,
}

/// The length of a piece for this job.
fn piece_length(job: &Job) -> f64 {
    // Many short pieces tell more than a few long ones. AV1 plans many pictures ahead, and a GIF has few of them.
    match job.to.id {
        "gif" => PIECE,
        _ if job.shrinks() && job.settings.num(Num::VideoCodec) == 3 => PIECE,
        "ogv" | "mpg" => PIECE / 4.0,
        _ => PIECE / 2.0,
    }
}

/// Runs `work` with a signal to stop that also comes after the time `most`.
pub fn within<T>(cancel: &AtomicBool, most: Duration, work: impl FnOnce(&AtomicBool) -> T) -> T {
    let start = Instant::now();
    until(&|| cancel.load(Ordering::Relaxed) || start.elapsed() > most, work)
}

/// Runs `work` with a signal to stop that comes when `over` is true.
pub fn until<T>(over: &(dyn Fn() -> bool + Sync), work: impl FnOnce(&AtomicBool) -> T) -> T {
    let (stop, done) = (AtomicBool::new(false), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let clock = scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                if over() {
                    return stop.store(true, Ordering::Relaxed);
                }
                std::thread::park_timeout(Duration::from_millis(15));
            }
        });
        let made = work(&stop);
        done.store(true, Ordering::Relaxed);
        clock.thread().unpark();
        made
    })
}

/// Does the whole work. After `most` it stops, and the part that is done tells the size of the rest.
pub fn whole(job: &Job, most: Duration, work: &dyn Fn(&Job) -> Res<Option<String>>) -> Res<Found> {
    let share = AtomicU32::new(0);
    let progress = |p: f32| share.store(p.to_bits(), Ordering::Relaxed);
    let result = within(job.cancel, most, |stop| {
        work(&Job { stem: job.stem.clone(), work: job.work.clone(), cancel: stop, progress: &progress, ..*job })
    });
    let bytes = made(job) as f64;
    let share = f32::from_bits(share.into_inner()) as f64;
    match result {
        Ok(note) => Ok(Found { bytes, exact: true, note }),
        Err(_) if job.check().is_ok() && share > 0.02 && share < 1.0 && bytes > 0.0 => Ok(Found { bytes: bytes / share, exact: false, note: None }),
        Err(e) => Err(e),
    }
}

struct Packet {
    time: f64,
    size: f64,
    key: bool,
}

#[derive(Default)]
struct Track {
    codec: String,
    packets: Vec<Packet>,
}

/// What is known about an original: its streams and its packets.
type Known = (Probe, Option<Arc<Track>>);

/// Reads an original, with its packets if `need` is true for its streams. The next change of an option asks for the
/// same file, so the last ones stay in memory.
fn known(job: &Job, file: &Path, need: &dyn Fn(&Probe) -> bool) -> Res<(Probe, Arc<Track>)> {
    type Key = (PathBuf, u64, Option<std::time::SystemTime>);
    static LAST: Mutex<Vec<(Key, Known)>> = Mutex::new(vec![]);
    let facts = std::fs::metadata(file).map_err(crate::engine::err("Cannot read the file"))?;
    let key = (file.to_path_buf(), facts.len(), facts.modified().ok());
    let last = || LAST.lock().unwrap_or_else(|e| e.into_inner());
    let old = last().iter().find(|l| l.0 == key).map(|l| l.1.clone());
    match old {
        Some((probe, Some(track))) => return Ok((probe, track)),
        Some((probe, None)) if !need(&probe) => return Ok((probe, Default::default())),
        _ => {}
    }
    // Both start at once. The packets stop if nobody needs them.
    let unused = AtomicBool::new(false);
    let over = || job.cancel.load(Ordering::Relaxed) || unused.load(Ordering::Relaxed);
    let (probe, track) = std::thread::scope(|scope| {
        let track = scope.spawn(|| {
            // Very large files are not read for this.
            if let Some(track) = index(file) {
                return track;
            }
            let read = |stop: &AtomicBool| track(&Job { stem: job.stem.clone(), work: job.work.clone(), cancel: stop, ..*job }, file).unwrap_or_default();
            if facts.len() < 3 << 30 { until(&over, read) } else { Track::default() }
        });
        let probe = probe_file(file);
        unused.store(!probe.as_ref().is_ok_and(need), Ordering::Relaxed);
        (probe, track.join().unwrap_or_default())
    });
    job.check()?;
    let (probe, track) = (probe?, Arc::new(track));
    let mut last = last();
    last.retain(|l| l.0 != key);
    last.truncate(7);
    last.insert(0, (key, (probe.clone(), (!unused.into_inner()).then(|| track.clone()))));
    Ok((probe, track))
}

/// The packets of the video in an MP4 or MOV file, from its index. Only a small part of the file is read.
fn index(path: &Path) -> Option<Track> {
    use crate::engine::meta::boxes;
    use std::io::{Read, Seek, SeekFrom};
    let file = std::fs::File::open(path).ok()?;
    let read = |(from, to): (u64, u64)| -> Option<Vec<u8>> {
        let mut bytes = vec![0; usize::try_from(to - from).ok().filter(|n| *n < 1 << 28)?];
        (&file).seek(SeekFrom::Start(from)).ok()?;
        (&file).read_exact(&mut bytes).ok()?;
        Some(bytes)
    };
    let number = |b: &[u8], at: usize| Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let find = |all: &[([u8; 4], u64, u64)], name: &[u8; 4]| all.iter().find(|b| b.0 == *name).map(|b| (b.1, b.2));
    let inside = |(from, to): (u64, u64)| boxes(&file, from, to);
    let top = inside((0, file.metadata().ok()?.len()));
    // Files in fragments have no full index.
    let movie = Some(inside(find(&top, b"moov")?)).filter(|m| find(m, b"mvex").is_none())?;
    for track in movie.iter().filter(|b| b.0 == *b"trak") {
        let media = inside(find(&inside((track.1, track.2)), b"mdia")?);
        if read(find(&media, b"hdlr")?)?.get(8..12) != Some(b"vide") {
            continue;
        }
        let head = read(find(&media, b"mdhd")?)?;
        let unit = number(&head, if head.first() == Some(&1) { 20 } else { 12 }).filter(|u| *u > 0)? as f64;
        let table = inside(find(&inside(find(&media, b"minf")?), b"stbl")?);
        let sizes = read(find(&table, b"stsz")?)?;
        let (same, count) = (number(&sizes, 4)?, number(&sizes, 8)? as usize);
        if count > 10_000_000 {
            return None;
        }
        // Without this list, every picture is a whole one.
        let keys = find(&table, b"stss").and_then(read);
        let mut packets = Vec::with_capacity(count);
        for i in 0..count {
            let size = if same > 0 { same } else { number(&sizes, 12 + i * 4)? };
            packets.push(Packet { time: 0.0, size: size as f64, key: keys.is_none() });
        }
        for key in keys.iter().flat_map(|k| k.get(8..).unwrap_or_default().chunks_exact(4)) {
            let i = number(key, 0)? as usize;
            packets.get_mut(i.checked_sub(1)?)?.key = true;
        }
        let (mut time, mut i) = (0.0, 0);
        for run in read(find(&table, b"stts")?)?.get(8..)?.chunks_exact(8) {
            let (n, long) = (number(run, 0)? as usize, number(run, 4)? as f64 / unit);
            for p in packets.iter_mut().skip(i).take(n) {
                p.time = time;
                time += long;
            }
            i += n;
        }
        return (count > 0).then_some(Track { codec: String::new(), packets });
    }
    None
}

/// The packets of the video in a file.
fn track(job: &Job, file: &Path) -> Res<Track> {
    let mut cmd = process::command(process::ffmpeg().ok_or("FFmpeg is missing")?);
    cmd.args(["-v", "error"]).args(input(file)).args(["-map", "0:V:0", "-c", "copy", "-f", "framecrc", "-"]);
    let (mut track, mut unit) = (Track::default(), 1.0);
    process::run(job, &mut cmd, |line| {
        if let Some(base) = line.strip_prefix("#tb 0: ") {
            let (a, b) = base.split_once('/').unwrap_or((base, "1"));
            unit = a.parse::<f64>().unwrap_or(1.0) / b.parse::<f64>().unwrap_or(1.0);
        } else if let Some(codec) = line.strip_prefix("#codec_id 0: ") {
            track.codec = codec.trim().into();
        } else if !line.starts_with('#') {
            // The stream, two times, the length, the size and a checksum. Pictures that need others have flags too.
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            if let (Some(Ok(time)), Some(Ok(size))) = (parts.get(1).map(|t| t.parse::<f64>()), parts.get(4).map(|s| s.parse())) {
                track.packets.push(Packet { time: time * unit, size, key: !parts[5..].iter().any(|p| p.starts_with("F=")) });
            }
        }
    })?;
    Ok(track)
}

/// The encoders of FFmpeg and the names of their formats.
const CODERS: [(&str, &str); 7] = [
    ("libx264", "h264"),
    ("libx265", "hevc"),
    ("libvpx-vp9", "vp9"),
    ("mpeg2video", "mpeg2video"),
    ("wmv2", "wmv2"),
    ("libtheora", "theora"),
    ("libaom-av1", "av1"),
];

/// The bytes per second that the video in a piece would have inside a long video. A piece starts with a whole picture,
/// and a long video has one only after a cut or after a fixed number of pictures.
fn steady(track: &Track, seconds: f64) -> f64 {
    // The last pictures of this encoder are larger, because nothing follows them.
    let cut = if track.codec == "hevc" && track.packets.len() > 20 { 5 } else { 0 };
    let all = &track.packets[..track.packets.len() - cut];
    let sum = |p: &[Packet]| p.iter().map(|p| p.size).sum::<f64>();
    let every = match track.codec.as_str() {
        "mpeg2video" | "wmv2" => 12,
        "vp9" => 128,
        "h264" | "hevc" | "theora" => 250,
        _ => 10_000,
    };
    let n = all.len();
    if n < 2 {
        return sum(all) / seconds;
    }
    let per_picture = if every <= n {
        let whole = n / every * every;
        sum(&all[..whole]) / whole as f64
    } else {
        sum(&all[1..]) / (n - 1) as f64 + if all[0].key { all[0].size / every as f64 } else { 0.0 }
    };
    per_picture * track.packets.len() as f64 / seconds
}

/// A place in the video where a piece can start.
struct Place {
    /// The file of a merge.
    item: usize,
    at: f64,
    /// The seconds that this place stands for.
    long: f64,
    /// The size of the original here.
    weight: f64,
}

/// The places in their order in the video.
struct Places {
    all: Vec<Place>,
    /// The mean size of the original at a place.
    mean: f64,
    /// The size of the original at each place on a scale where a double size is always the same step.
    level: Vec<f64>,
}

impl Places {
    fn new(all: Vec<Place>) -> Places {
        let mean = (all.iter().map(|p| p.weight).sum::<f64>() / all.len().max(1) as f64).max(1.0);
        let level = all.iter().map(|p| (p.weight / mean + 0.1).ln()).collect();
        Places { all, mean, level }
    }

    /// The bytes that a place probably needs. A part of them does not depend on the original.
    fn mass(&self, i: usize) -> f64 {
        self.all[i].weight + self.mean
    }

    /// Places in the middle of parts that need about the same number of bytes. The first `PAIRS` of them are from all
    /// parts of the video.
    fn first(&self, count: usize) -> Vec<usize> {
        let step = (0..self.all.len()).map(|i| self.mass(i)).sum::<f64>() / count as f64;
        let (mut sum, mut found) = (0.0, vec![]);
        for i in 0..self.all.len() {
            sum += self.mass(i);
            if sum >= step * (found.len() as f64 + 0.5) && found.len() < count {
                found.push(i);
            }
        }
        let early = |k: usize| (0..PAIRS).any(|p| (p * 2 + 1) * found.len() / (PAIRS * 2) == k);
        let (a, b): (Vec<_>, Vec<_>) = found.iter().enumerate().partition(|(k, _)| early(*k));
        a.into_iter().chain(b).map(|(_, i)| *i).collect()
    }

    /// How different two places are, in time and in the size of the original.
    fn apart(&self, i: usize, k: usize, count: usize) -> f64 {
        let time = (i as f64 - k as f64) * count as f64 / self.all.len() as f64;
        time.powi(2) + (3.0 * (self.level[i] - self.level[k])).powi(2)
    }

    /// The size of the original, with a part that every place needs.
    fn base(&self, i: usize) -> f64 {
        self.all[i].weight + self.mean * 0.1
    }

    /// The bytes per second at a place: the original there, times how much the pieces near it grew. `known` has the
    /// bytes per second at some places.
    fn rate(&self, i: usize, known: &BTreeMap<usize, f64>) -> f64 {
        let (sum, all) = known.iter().fold((0.0, 0.0), |(sum, all), (k, rate)| {
            let near = 1.0 / (self.apart(i, *k, known.len()) + 0.05);
            (sum + near * rate / self.base(*k), all + near)
        });
        if all > 0.0 { sum / all * self.base(i) } else { 0.0 }
    }

    /// The size of the whole video.
    fn total(&self, known: &BTreeMap<usize, f64>) -> f64 {
        (0..self.all.len()).map(|i| self.rate(i, known) * self.all[i].long).sum()
    }

    /// The place that makes the estimate better: one that needs many bytes and is not like the ones in `used`.
    fn next(&self, used: &[usize]) -> Option<usize> {
        let new = |i: usize| used.iter().map(|k| self.apart(i, *k, used.len())).fold(f64::MAX, f64::min) * self.mass(i);
        (0..self.all.len()).filter(|i| !used.contains(i)).map(|i| (i, new(i))).max_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0)
    }
}

/// How many pieces are encoded side by side, and how many threads each one gets.
fn workers(job: &Job, (w, h): (u32, u32), fps: f64) -> (usize, usize) {
    let threads = job.threads().max(1);
    let all = match job.to.id {
        // These encoders use few threads for one video.
        _ if is_slow(job) => threads * 3 / 5,
        "ogv" | "gif" => threads / 2,
        _ => threads * 2 / 5,
    };
    // Large pictures need much memory, and many pixels per second take long.
    let pixels = w as f64 * h as f64;
    let most = if pixels > 2_500_000.0 { 3 } else if pixels * fps > 45_000_000.0 && !is_slow(job) { 8 } else { 12 };
    let all = all.clamp(1, most);
    (all, (threads * 3 / 2).div_ceil(all).max(2))
}

/// How many pieces an estimate has. It only depends on the video and the computer, not on the time that they take, so
/// the same job always gets the same size.
fn pieces(job: &Job, (w, h): (u32, u32), fps: f64) -> usize {
    // The seconds that the pieces may take, and the seconds that one thread needs for 50 million pixels.
    let (most, one) = match job.to.id {
        _ if is_slow(job) => (1.9, 2.5),
        "mpg" => (1.0, 2.5),
        _ => (1.3, 3.0),
    };
    let work = 0.3 + one * piece_length(job) * (w as f64 * h as f64 * fps / 50_000_000.0);
    ((most * job.threads() as f64 / work) as usize).clamp(FEW, MANY)
}

/// The bytes per second of a piece. Some formats are made in two ways, and the second number is for the other way.
/// An MPG is the smaller one of two files. WebM and AV1 pieces use a fast mode, and some also the real one.
type Rates = (f64, Option<f64>);

/// The pieces that were made in both ways, added up.
#[derive(Default)]
struct Other(f64, f64);

impl Other {
    fn add(&mut self, rates: Rates) {
        if let Some(other) = rates.1 {
            (self.0, self.1) = (self.0 + rates.0, self.1 + other);
        }
    }

    /// The size of the new file as a part of the first way. `smaller` is true if the job keeps the smaller file.
    fn share(&self, smaller: bool) -> f64 {
        let share = if self.0 > 0.0 { self.1 / self.0 } else { 1.0 };
        if smaller { share.min(1.0) } else { share }
    }
}

/// The options for the fast mode of a slow encoder. Its files are larger, by nearly the same part everywhere in a video.
fn fast_mode(args: &[String]) -> Option<Vec<String>> {
    let coder = args.iter().position(|a| a == "libvpx-vp9" || a == "libaom-av1")?;
    let mut fast = args.to_vec();
    let speed = fast.iter().position(|a| a.starts_with("-cpu-used"))?;
    fast[speed + 1] = "8".into();
    match fast.iter().position(|a| a.starts_with("-deadline")) {
        Some(at) => fast[at + 1] = "realtime".into(),
        None => drop(fast.splice(coder + 1..coder + 1, ["-usage".into(), "realtime".into()])),
    }
    Some(fast)
}

/// True if the pieces of this job use the fast mode.
fn is_slow(job: &Job) -> bool {
    job.to.id == "webm" || job.shrinks() && job.settings.num(Num::VideoCodec) == 3
}

/// Encodes `count` pieces. Returns nothing if the whole work would end soon, so that it is better
/// to do that. `rate` gives the bytes per second at a place, and if asked, also those of the other way to make the file.
fn sampled(job: &Job, places: &Places, (workers, count): (usize, usize), start: Instant, rate: &(dyn Fn(&Place, bool) -> Res<Rates> + Sync)) -> Res<Option<f64>> {
    struct Work {
        first: Vec<usize>,
        known: BTreeMap<usize, f64>,
        other: Other,
        /// All places that are done or in work.
        used: Vec<usize>,
        whole: bool,
    }
    let seconds: f64 = places.all.iter().map(|p| p.long).sum();
    let slow = is_slow(job);
    let soon = if slow || job.to.id == "ogv" { LATER } else { SOON };
    // Most pieces are spread evenly. The others go where the video is different from them.
    let mut first = places.first((count * 3 / 4).min(10));
    first.reverse();
    let work = Mutex::new(Work { first, known: BTreeMap::new(), other: Other::default(), used: vec![], whole: false });
    let lock = || work.lock().unwrap_or_else(|e| e.into_inner());
    let from = Instant::now();
    crate::engine::side_by_side(workers, workers, |_| {
        loop {
            let (i, both) = {
                let mut w = lock();
                if w.whole || w.used.len() >= count || start.elapsed() > LAST && w.known.len() >= FEW / 2 {
                    return Ok(());
                }
                let next = w.first.pop().or_else(|| places.next(&w.used));
                let Some(i) = next else { return Ok(()) };
                w.used.push(i);
                (i, if slow { w.used.len() <= PAIRS } else { w.used.len() % 3 == 1 })
            };
            let rates = rate(&places.all[i], both)?;
            let mut w = lock();
            w.other.add(rates);
            w.known.insert(i, rates.0);
            // The seconds of video that the encoder makes in one second.
            let half = (w.used.len() - w.known.len()) / 2;
            let speed = (w.known.len() + half) as f64 * piece_length(job) / from.elapsed().as_secs_f64();
            let left = soon.as_secs_f64() - start.elapsed().as_secs_f64();
            if seconds / speed * if slow { SLOW } else { SLOWER.recip() } < left {
                w.whole = true;
                w.first.clear();
            }
        }
    })?;
    let w = work.into_inner().unwrap_or_else(|e| e.into_inner());
    Ok((!w.whole).then(|| places.total(&w.known) * w.other.share(job.to.id == "mpg")))
}

/// The places of a video, or of the part that the user chose.
fn places(job: &Job, p: &Probe, track: &Track) -> Places {
    let (start, seconds) = p.part(job);
    let count = ((seconds / PIECE) as usize).max(1);
    let weights = weights(track, start, PIECE, count);
    let long = seconds / count as f64;
    let early = start + (PIECE - piece_length(job)) / 2.0;
    let place = |i: usize| Place { item: 0, at: early + i as f64 * PIECE, long, weight: weights[i] };
    Places::new((0..count).map(place).collect())
}

/// The bytes of the original in `count` parts of the length `long`.
fn weights(track: &Track, start: f64, long: f64, count: usize) -> Vec<f64> {
    let mut sums = vec![0.0; count];
    for p in &track.packets {
        let i = ((p.time - start) / long).floor();
        if i >= 0.0 && (i as usize) < count {
            sums[i as usize] += p.size;
        }
    }
    sums
}

/// The pictures of a video from the list that FFmpeg wrote while it made them.
fn logged(log: &Path, codec: &str) -> Option<Track> {
    let text = std::fs::read_to_string(log).ok()?;
    let _ = std::fs::remove_file(log);
    let size = |line: &str| line.split_once("f_size=")?.1.split_whitespace().next()?.parse::<f64>().ok();
    let packets = text.lines().enumerate().filter_map(|(i, l)| Some(Packet { time: i as f64, size: size(l)?, key: i == 0 || l.ends_with("type= I") }));
    let packets: Vec<_> = packets.collect();
    (!packets.is_empty()).then(|| Track { codec: codec.into(), packets })
}

/// What the file of a piece needs besides its video, in bytes per second: the sound and the container.
/// The head of the file comes only once.
/// `log` is a list of the pictures from FFmpeg. Without it, the file is read again.
fn rate_of(job: &Job, file: &Path, log: Option<(&Path, &str)>, seconds: f64) -> Res<f64> {
    let bytes = std::fs::metadata(file).map_or(0, |m| m.len()) as f64;
    let track = log.and_then(|(log, codec)| logged(log, codec)).or_else(|| track(job, file).ok()).unwrap_or_default();
    let _ = std::fs::remove_file(file);
    if track.packets.is_empty() {
        job.check()?;
        return Ok(bytes / seconds);
    }
    let video: f64 = track.packets.iter().map(|p| p.size).sum();
    let head = match job.to.id {
        "avi" => 6000.0,
        "ogv" | "wmv" => 4500.0,
        _ => 1200.0,
    };
    Ok(steady(&track, seconds) + (bytes - video - head).max(0.0) / seconds)
}

/// Encodes a piece of the video, at another quality if there is one, and returns its bytes per second.
/// `both` also makes it in the other way, if there is one.
fn piece(job: &Job, p: &Probe, at: f64, quality: Option<u32>, count: usize, both: bool) -> Res<Rates> {
    // The real mode of a slow encoder gets a short piece, and the fast one gets the same.
    let long = piece_length(job) * if both && is_slow(job) { 0.5 } else { 1.0 };
    let seconds = long.min(p.seconds - at).max(0.1);
    let mut options = *job.options;
    options.range = Some((at, at + seconds));
    // The size limit counts for the whole file.
    (options.limit, options.goal) = (0, 0);
    let stem = format!("piece{:.0}", at * 1000.0);
    let piece = Job { stem, work: job.work.clone(), options: &options, progress: &|_| {}, ..*job };
    let out = piece.out();
    if job.to.family == Family::Video {
        let mut wish = Wish::new(&piece, p);
        if let Some(quality) = quality {
            wish.rate = quality_rate(job, quality);
        }
        let copy: &[Kind] = if wish.kbps == 0 { &[Kind::Audio] } else { &[] };
        let plan = |copy: &[Kind]| {
            // The first number is for reading the video. FFmpeg would start a thread for each core.
            let threads = |n: usize| vec!["-threads".to_string(), n.to_string()];
            let read = if is_slow(job) { threads(2) } else { vec![] };
            [read, video_plan(&piece, p, copy, &wish).0, threads(count)].concat()
        };
        let log = piece.temp(&format!("{}.log", piece.stem));
        let coder = |args: &[String]| args.iter().find_map(|a| CODERS.iter().find(|c| c.0 == a)).map_or("", |c| c.1);
        let make_as = |args: &[String], log: &Path, out: &Path| -> Res<f64> {
            let all = [args, &["-vstats_file".into(), log.to_string_lossy().into_owned()]].concat();
            let mut cmd = process::command(process::ffmpeg().ok_or("FFmpeg is missing")?);
            process::soon(&mut cmd);
            run_with(&piece, seconds, &all, out, cmd)?;
            rate_of(job, out, Some((log, coder(args))), seconds)
        };
        let make = |args: &[String]| make_as(args, &log, &out);
        let mut args = plan(copy);
        // Both ways at the same time.
        let ways = |args: &[String]| -> Res<Rates> {
            let (one, other) = match fast_mode(args) {
                Some(fast) => (fast, Some(args.to_vec())),
                None => (args.to_vec(), plain_mpeg(args)),
            };
            std::thread::scope(|scope| {
                let (log, out) = (log.with_extension("2.log"), out.with_extension(format!("2.{}", job.to.exts[0])));
                let make_as = &make_as;
                let second = other.clone().filter(|_| both).map(|o| scope.spawn(move || make_as(&o, &log, &out)));
                let first = make(&one);
                let second = second.and_then(|s| s.join().ok()?.ok());
                // One way can fail.
                match (first, second, other) {
                    (Ok(a), b, _) => Ok((a, b)),
                    (Err(_), Some(b), _) => Ok((b, Some(b))),
                    (Err(_), None, Some(o)) => make(&o).map(|b| (b, Some(b))),
                    (Err(e), ..) => Err(e),
                }
            })
        };
        let mut result = ways(&args);
        if result.is_err() {
            job.check()?;
            args = plan(&[]);
            result = ways(&args);
        }
        // Without the pictures that would follow, this encoder uses a little less.
        let less = match wish.rate {
            Rate::Quality(_) if coder(&args) == "h264" => 1.05,
            _ => 1.0,
        };
        // The real mode of VP9 plans further ahead than the short piece is long, and also uses a little less.
        let other = if coder(&args) == "vp9" { 1.02 } else { 1.0 };
        return result.map(|r| (r.0 * less, r.1.map(|o| o * other)));
    } else {
        convert(&piece)?;
    }
    rate_of(job, &out, None, seconds).map(|r| (r, None))
}

/// The highest quality of the slider, from 10 to 100, whose file fits the size limit, and the size it is expected to have.
/// Nothing if quality 10 is still too large. After the time `most`, it does not try more qualities.
pub fn quality_for_limit(job: &Job, most: Duration) -> Res<Option<(u32, f64)>> {
    let start = Instant::now();
    let (p, track) = known(job, job.src, &|_| true)?;
    let limit = job.options.limit_bytes() as f64;
    let places = places(job, &p, &track);
    let first = places.first(FEW);
    let (workers, threads) = workers(job, p.size().unwrap_or((1920, 1080)), p.video().and_then(Stream::fps).unwrap_or(30.0));
    let size_at = |quality: u32| -> Res<f64> {
        let rates = crate::engine::side_by_side(workers, first.len(), |i| piece(job, &p, places.all[first[i]].at, Some(quality), threads, i < PAIRS))?;
        let mut other = Other::default();
        rates.iter().for_each(|r| other.add(*r));
        Ok(places.total(&first.iter().copied().zip(rates.iter().map(|r| r.0)).collect()) * other.share(job.to.id == "mpg"))
    };
    // The pieces only estimate the size, so the file needs some room.
    let fits = |size: f64| size <= limit * 0.93;
    let best = job.quality().clamp(10, 100);
    let top = size_at(best)?;
    if fits(top) {
        return Ok(Some((best, top)));
    }
    let bottom = size_at(10)?;
    if !fits(bottom) {
        return Ok(None);
    }
    // The size grows by about the same factor with each step of the quality, which tells where to look.
    let (mut low, mut high) = ((10, bottom), (best, top));
    while high.0 - low.0 > 1 && low.1 < limit * 0.88 {
        let share = (limit * 0.91 / low.1).ln() / (high.1 / low.1).ln();
        let middle = (low.0 as f64 + (high.0 - low.0) as f64 * share).round() as u32;
        let middle = middle.clamp(low.0 + 1, high.0 - 1);
        if start.elapsed() > most {
            return Ok(Some((middle, limit * 0.91)));
        }
        let new = (middle, size_at(middle)?);
        if fits(new.1) { low = new } else { high = new }
    }
    Ok(Some(low))
}

/// The expected size of a new video or sound.
pub fn of(job: &Job) -> Res<Found> {
    let start = Instant::now();
    let limit = job.options.limit_bytes();
    // Copied pictures need no time.
    let copied = |p: &Probe| {
        let wish = Wish::new(job, p);
        job.to.family == Family::Video && limit == 0 && !video_plan(job, p, wish.copied(), &wish).1.contains(&"video")
    };
    let plain = |p: &Probe| copied(p) || p.part(job).1 <= 4.0 * PIECE || p.video().is_none() || !matches!(job.to.family, Family::Video | Family::Image);
    let (p, track) = known(job, job.src, &|p| !plain(p))?;
    let seconds = p.part(job).1;
    let all = |most| whole(job, most, &convert);
    let small = std::fs::metadata(job.src).is_ok_and(|m| m.len() < 1 << 30);
    let quick = copied(&p);
    if quick && !small && copies(job) {
        let size = std::fs::metadata(job.src).map_or(0, |m| m.len()) as f64;
        return Ok(Found { bytes: size * seconds / p.seconds.max(0.1), exact: false, note: Some("Streams copied, no quality loss".into()) });
    }
    if plain(&p) {
        return all(if seconds <= 4.0 * PIECE { LONGEST } else { QUICK });
    }
    if limit > 0 && job.to.family == Family::Video {
        let (bytes, note) = match quality_for_limit(job, SHORT)? {
            Some((q, bytes)) => (bytes, format!("Quality {q}")),
            None => (limit as f64 * 0.96, "video at".into()),
        };
        return Ok(Found { bytes, exact: false, note: Some(note) });
    }
    let places = places(job, &p, &track);
    let (size, fps) = (p.size().unwrap_or((1920, 1080)), p.video().and_then(Stream::fps).unwrap_or(30.0));
    let (workers, threads) = workers(job, size, fps);
    match sampled(job, &places, (workers, pieces(job, size, fps)), start, &|place, both| piece(job, &p, place.at, None, threads, both))? {
        Some(bytes) => Ok(Found { bytes, exact: false, note: None }),
        None => all(QUICK),
    }
}

/// The same for a video that Merge makes.
pub fn of_merge(job: &Job, items: &[Item]) -> Res<Found> {
    let start = Instant::now();
    let all = |most| whole(job, most, &|one| merge_video(one, items, None));
    let probes = probe_all(items)?;
    let mut clips = clips(items, &probes)?;
    let seconds: f64 = clips.iter().map(|c| c.len).sum();
    let bytes: u64 = items.iter().filter_map(|i| i.path.metadata().ok()).map(|m| m.len()).sum();
    if joins(job, items, &probes, &clips).copies {
        let all = if bytes < 2 << 30 { all(QUICK) } else { Err(String::new()) };
        return all.or_else(|e| job.check().map(|_| Found { bytes: bytes as f64, exact: false, note: None }).map_err(|_| e));
    }
    if seconds <= 4.0 * PIECE {
        return all(LONGEST);
    }
    let mut list = vec![];
    // Many items can be parts of the same file.
    let mut tracks: HashMap<&Path, Arc<Track>> = HashMap::new();
    for (i, clip) in clips.iter().enumerate() {
        let (path, count) = (items[i].path.as_path(), ((clip.len / PIECE) as usize).max(1));
        if !tracks.contains_key(path) {
            tracks.insert(path, known(job, path, &|_| true)?.1);
        }
        for k in 0..count {
            let at = k as f64 * PIECE;
            let (from, to) = (clip.start + at * clip.speed, clip.start + (at + PIECE) * clip.speed);
            let (from, to) = if items[i].touch.back { (probes[i].seconds - to, probes[i].seconds - from) } else { (from, to) };
            let weight = tracks[path].packets.iter().filter(|p| p.time >= from && p.time < to).map(|p| p.size).sum::<f64>() / clip.speed;
            list.push(Place { item: i, at, long: clip.len / count as f64, weight });
        }
    }
    let places = Places::new(list);
    let sizes: Vec<_> = items.iter().zip(&probes).map(|(i, p)| upright(i, p)).collect();
    let size = frame_size(&sizes, job.settings.num(Num::MergeFrame), job.settings.num(Num::MergeShape));
    let rate = |place: &Place, _: bool| {
        let stem = format!("piece{}-{:.0}", place.item, place.at * 1000.0);
        // Pieces run side by side, and each has some files of its own.
        let one = Job { work: job.work.join(&stem), stem, progress: &|_| {}, ..*job };
        std::fs::create_dir_all(one.work.join("out")).map_err(crate::engine::err("Cannot write to the temporary folder"))?;
        merge_video(&one, items, Some((place.item, place.at)))?;
        rate_of(job, &one.out(), None, PIECE.min(clips_len(items, &probes, place.item)?)).map(|r| (r, None))
    };
    // Transitions make the video shorter than its parts.
    let over = widen(&mut clips, items);
    let share = timeline(&clips, &over).1 / seconds.max(0.1);
    // Each piece reads its own files and mixes their sound, so few run side by side.
    match sampled(job, &places, (workers(job, size, 30.0).0.min(4), FEW), start, &rate)? {
        Some(bytes) => Ok(Found { bytes: bytes * share, exact: false, note: None }),
        None => all(QUICK),
    }
}

/// The length of one item in the new video.
fn clips_len(items: &[Item], probes: &[Probe], i: usize) -> Res<f64> {
    Ok(clips(&items[i..=i], &probes[i..=i])?[0].len)
}

/// The clip that stands for a piece of the item, from the second `at` on.
pub(super) fn part_of(clip: &Clip, at: f64) -> Clip {
    let len = PIECE.min(clip.len - at).max(0.1);
    Clip { start: clip.start + at * clip.speed, cut: true, len, rise: 0.0, fall: 0.0, wait: 0.0, rest: 0.0, gain: 0.0, ..clip.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_take_their_size_from_similar_ones() {
        let places = |weights: &[f64]| Places::new(weights.iter().map(|w| Place { item: 0, at: 0.0, long: 2.0, weight: *w }).collect());
        // The new video always has half the size.
        let same = places(&[1000.0; 10]);
        assert_eq!(same.total(&BTreeMap::from([(2, 500.0), (7, 500.0)])).round(), 10_000.0);
        // In the second half it has the double size.
        let two = same.total(&BTreeMap::from([(1, 500.0), (3, 500.0), (6, 2000.0), (8, 2000.0)]));
        assert!((two / 25_000.0 - 1.0).abs() < 0.1, "{two}");
        // The first places are from all parts, and the next ones are far from them or have another size.
        let mut first = same.first(5);
        assert_eq!(first, [0, 2, 6, 8, 4]);
        first.sort();
        assert_eq!(same.first(20).len(), 10);
        let loud = places(&[100.0, 100.0, 100.0, 5000.0, 100.0, 100.0]);
        assert_eq!(loud.next(&[0, 5]), Some(3));
        assert_eq!(loud.next(&[0, 1, 2, 3, 4, 5]), None);
        assert_eq!(places(&[]).total(&BTreeMap::new()), 0.0);
    }

    #[test]
    fn slow_encoders_have_a_fast_mode() {
        let args = |t: &str| t.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(fast_mode(&args("-c:v:0 libvpx-vp9 -deadline:v:0 good -cpu-used:v:0 4")), Some(args("-c:v:0 libvpx-vp9 -deadline:v:0 realtime -cpu-used:v:0 8")));
        assert_eq!(fast_mode(&args("-c:v libaom-av1 -cpu-used 6")), Some(args("-c:v libaom-av1 -usage realtime -cpu-used 8")));
        assert_eq!(fast_mode(&args("-c:v libx264 -preset fast")), None);
    }

    #[test]
    fn the_smaller_way_to_make_a_file_counts() {
        let mut other = Other::default();
        assert_eq!(other.share(true), 1.0);
        [(100.0, Some(80.0)), (300.0, Some(200.0)), (900.0, None)].into_iter().for_each(|r| other.add(r));
        assert_eq!(other.share(true), 0.7);
        other.add((100.0, Some(900.0)));
        assert_eq!((other.share(true), other.share(false)), (1.0, 2.36));
    }

    #[test]
    fn reads_the_index_of_an_mp4() {
        fn atom(name: &str, inside: &[&[u8]]) -> Vec<u8> {
            let inside = inside.concat();
            [&(inside.len() as u32 + 8).to_be_bytes()[..], name.as_bytes(), &inside].concat()
        }
        let numbers = |n: &[u32]| n.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<u8>>();
        // Three pictures of 40 ms, and the first and the third are whole ones.
        let table = atom("stbl", &[
            &atom("stts", &[&numbers(&[0, 1, 3, 40])]),
            &atom("stss", &[&numbers(&[0, 2, 1, 3])]),
            &atom("stsz", &[&numbers(&[0, 0, 3, 900, 20, 700])]),
        ]);
        let track = |kind: &[u8]| {
            let kind = atom("hdlr", &[&numbers(&[0, 0]), kind, &numbers(&[0, 0, 0])]);
            atom("trak", &[&atom("mdia", &[&atom("mdhd", &[&numbers(&[0, 0, 0, 1000, 120])]), &kind, &atom("minf", &[&table])])])
        };
        let path = std::env::temp_dir().join(format!("morphite-index-{}.mp4", std::process::id()));
        let read = |bytes: Vec<u8>| {
            std::fs::write(&path, bytes).unwrap();
            index(&path).map(|t| t.packets.iter().map(|p| ((p.time * 1000.0).round(), p.size, p.key)).collect::<Vec<_>>())
        };
        let found = read([atom("ftyp", &[b"isom"]), atom("moov", &[&track(b"soun"), &track(b"vide")])].concat());
        assert_eq!(found, Some(vec![(0.0, 900.0, true), (40.0, 20.0, false), (80.0, 700.0, true)]));
        // Files in fragments, files without a video and other files have none.
        assert_eq!(read(atom("moov", &[&track(b"vide"), &atom("mvex", &[])])), None);
        assert_eq!(read(atom("moov", &[&track(b"soun")])), None);
        assert_eq!(read(b"no video".to_vec()), None);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn whole_pictures_count_as_often_as_in_a_long_video() {
        let packets = |n: usize| (0..n).map(|i| Packet { time: i as f64, size: if i % 12 == 0 { 130.0 } else { 10.0 }, key: i % 12 == 0 }).collect();
        // 12 pictures need 240 bytes, also if the piece ends with a whole picture.
        assert_eq!(steady(&Track { codec: "mpeg2video".into(), packets: packets(25) }, 1.0), 500.0);
        assert_eq!(steady(&Track { codec: "h264".into(), packets: packets(12) }, 1.0).round(), 126.0);
        assert_eq!(steady(&Track::default(), 1.0), 0.0);
    }
}
