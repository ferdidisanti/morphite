//! The expected size of a new video, sound or merge.
//! Work that ends soon is done to its end, so its size is exact. From a longer video, short pieces are encoded. The
//! packets of the original tell how much happens at each place: a place between two pieces is expected to need a
//! size between theirs.

use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// The length of a piece in seconds.
const PIECE: f64 = 2.0;
/// How many pieces a size limit needs for each quality, and the most for one estimate.
const FEW: usize = 6;
const MANY: usize = 64;
/// After this time, no more pieces are encoded.
const SHORT: Duration = Duration::from_millis(2500);
/// A whole file is only done to its end if that takes less than this.
const QUICK: Duration = Duration::from_secs(3);
/// The longest work for a video of a few seconds, which has no pieces.
const LONGEST: Duration = Duration::from_secs(20);
/// Pieces start a program each, so they take longer than the same seconds in one go.
const SLOWER: f64 = 1.5;

pub struct Found {
    pub bytes: f64,
    pub exact: bool,
    pub note: Option<String>,
}

/// WebM takes much longer than the others, so its pieces are shorter.
fn piece_length(job: &Job) -> f64 {
    if job.to.id == "webm" { PIECE / 2.0 } else { PIECE }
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

/// The bytes per second that the video in a piece would have inside a long video. A piece starts with a whole picture,
/// and a long video has one only after a cut or after a fixed number of pictures.
fn steady(track: &Track, seconds: f64) -> f64 {
    let all = &track.packets;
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
    per_picture * n as f64 / seconds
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

/// Places that are sorted by the size of the original. A piece can stand for its neighbors.
struct Places(Vec<Place>);

impl Places {
    fn new(mut places: Vec<Place>) -> Places {
        places.sort_by(|a, b| a.weight.total_cmp(&b.weight));
        Places(places)
    }

    /// Places from the smallest to the largest original.
    fn spread(&self, count: usize) -> Vec<usize> {
        let last = self.0.len() - 1;
        let mut all: Vec<usize> = (0..count).map(|i| i * last / (count - 1)).collect();
        all.dedup();
        all
    }

    /// Places in the middle of parts with the same length.
    fn middles(&self, count: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..count).map(|i| (i * 2 + 1) * self.0.len() / (count * 2)).collect();
        all.dedup();
        all
    }

    /// The size of the whole video. `known` has the bytes per second at some places.
    fn total(&self, known: &BTreeMap<usize, f64>) -> f64 {
        let part = |(i, place): (usize, &Place)| {
            let (a, b) = (known.range(..=i).next_back(), known.range(i..).next());
            let (Some((a, low)), Some((b, high))) = (a.or(b), b.or(a)) else { return 0.0 };
            let share = if a == b { 0.0 } else { (i - a) as f64 / (b - a) as f64 };
            (low + (high - low) * share) * place.long
        };
        self.0.iter().enumerate().map(part).sum()
    }

    /// The places that make the estimate better: in the middle of long gaps between different sizes.
    fn next(&self, known: &BTreeMap<usize, f64>, count: usize) -> Vec<usize> {
        let pairs = known.iter().zip(known.iter().skip(1));
        let mut gaps: Vec<(f64, usize)> = pairs
            .filter(|(a, b)| b.0 - a.0 > 1)
            .map(|(a, b)| ((b.0 - a.0 - 1) as f64 * ((b.1 - a.1).abs() + 0.1 * (a.1 + b.1)), (a.0 + b.0) / 2))
            .collect();
        // The ends have a neighbor on one side only.
        let last = self.0.len() - 1;
        if let (Some((a, low)), Some((b, high))) = (known.first_key_value(), known.last_key_value()) {
            gaps.extend([(*a as f64 * low, 0), ((last - b) as f64 * high, last)].into_iter().filter(|g| g.0 > 0.0));
        }
        gaps.sort_by(|a, b| b.0.total_cmp(&a.0));
        gaps.into_iter().take(count).map(|g| g.1).collect()
    }
}

/// Encodes pieces until the estimate is good. Returns nothing if the whole work would end soon, so that it is better
/// to do that. `rate` gives the bytes per second at a place.
fn sampled(job: &Job, places: &Places, size: (u32, u32), rate: &(dyn Fn(&Place) -> Res<f64> + Sync), tell: &dyn Fn(f64)) -> Res<Option<f64>> {
    // The encoders use several threads each, and large pictures need much memory.
    let workers = if size.0 as u64 * size.1 as u64 > 2_500_000 { 2 } else { 4 }.min(job.threads().div_ceil(4));
    let (start, mut known, mut next) = (Instant::now(), BTreeMap::new(), places.middles(workers.max(3)));
    loop {
        let rates = crate::engine::side_by_side(workers, next.len(), |i| rate(&places.0[next[i]]))?;
        let first = known.is_empty();
        known.extend(next.iter().copied().zip(rates));
        let total = places.total(&known);
        tell(total);
        let used = start.elapsed();
        let seconds: f64 = places.0.iter().map(|p| p.long).sum();
        if first && used.as_secs_f64() * seconds / (known.len() as f64 * piece_length(job)) / SLOWER < QUICK.as_secs_f64() {
            return Ok(None);
        }
        next = places.next(&known, workers);
        if next.is_empty() || known.len() >= MANY || used > SHORT {
            return Ok(Some(total));
        }
    }
}

/// The places of a video, or of the part that the user chose.
fn places(job: &Job, p: &Probe) -> Places {
    let (start, seconds) = p.part(job);
    let count = ((seconds / PIECE) as usize).max(1);
    let weights = weights(job, job.src, start, PIECE, count);
    let long = seconds / count as f64;
    Places::new((0..count).map(|i| Place { item: 0, at: start + i as f64 * PIECE, long, weight: weights[i] }).collect())
}

/// The bytes of the original in `count` parts of the length `long`. Very large files are not read for this.
fn weights(job: &Job, file: &Path, start: f64, long: f64, count: usize) -> Vec<f64> {
    let mut sums = vec![0.0; count];
    if std::fs::metadata(file).is_ok_and(|m| m.len() < 3 << 30) {
        for p in track(job, file).unwrap_or_default().packets {
            let i = ((p.time - start) / long).floor();
            if i >= 0.0 && (i as usize) < count {
                sums[i as usize] += p.size;
            }
        }
    }
    sums
}

/// What the file of a piece needs besides its video, in bytes per second: the sound and the container.
/// The head of the file comes only once.
fn rate_of(job: &Job, file: &Path, seconds: f64) -> Res<f64> {
    let bytes = std::fs::metadata(file).map_or(0, |m| m.len()) as f64;
    let track = track(job, file).unwrap_or_default();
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
fn piece(job: &Job, p: &Probe, at: f64, quality: Option<u32>) -> Res<f64> {
    let seconds = piece_length(job).min(p.seconds - at).max(0.1);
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
        let (args, _, _) = video_plan(&piece, p, copy, &wish);
        if run(&piece, seconds, &args, &out).is_err() {
            job.check()?;
            let (args, _, _) = video_plan(&piece, p, &[], &wish);
            run(&piece, seconds, &args, &out)?;
        }
    } else {
        convert(&piece)?;
    }
    rate_of(job, &out, seconds)
}

/// The highest quality of the slider, from 10 to 100, whose file fits the size limit, and the size it is expected to have.
/// Nothing if quality 10 is still too large. After the time `most`, it does not try more qualities.
pub fn quality_for_limit(job: &Job, most: Duration, tell: &dyn Fn(f64)) -> Res<Option<(u32, f64)>> {
    let start = Instant::now();
    let p = probe(job)?;
    let limit = job.options.limit_bytes() as f64;
    let places = places(job, &p);
    let first = places.spread(FEW);
    let workers = if p.size().is_some_and(|(w, h)| w as u64 * h as u64 > 2_500_000) { 2 } else { 3 }.min(job.threads().div_ceil(4));
    let size_at = |quality: u32| -> Res<f64> {
        let rates = crate::engine::side_by_side(workers, first.len(), |i| piece(job, &p, places.0[first[i]].at, Some(quality)))?;
        Ok(places.total(&first.iter().copied().zip(rates).collect()))
    };
    // The pieces only estimate the size, so the file needs some room.
    let fits = |size: f64| size <= limit * 0.93;
    let best = job.quality().clamp(10, 100);
    let top = size_at(best)?;
    if fits(top) {
        return Ok(Some((best, top)));
    }
    tell(limit * 0.9);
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

/// The expected size of a new video or sound. `tell` gets the first estimates.
pub fn of(job: &Job, tell: &dyn Fn(f64)) -> Res<Found> {
    let p = probe(job)?;
    let seconds = p.part(job).1;
    let all = |most| whole(job, most, &convert);
    let small = std::fs::metadata(job.src).is_ok_and(|m| m.len() < 1 << 30);
    let wish = Wish::new(job, &p);
    let limit = job.options.limit_bytes();
    // Copied pictures need no time.
    let quick = job.to.family == Family::Video && limit == 0 && !video_plan(job, &p, wish.copied(), &wish).1.contains(&"video");
    if quick && !small && copies(job) {
        let size = std::fs::metadata(job.src).map_or(0, |m| m.len()) as f64;
        return Ok(Found { bytes: size * seconds / p.seconds.max(0.1), exact: false, note: Some("Streams copied, no quality loss".into()) });
    }
    if quick || seconds <= 4.0 * PIECE || p.video().is_none() || !matches!(job.to.family, Family::Video | Family::Image) {
        return all(if seconds <= 4.0 * PIECE { LONGEST } else { QUICK });
    }
    if limit > 0 && job.to.family == Family::Video {
        let (bytes, note) = match quality_for_limit(job, SHORT, tell)? {
            Some((q, bytes)) => (bytes, format!("Quality {q}")),
            None => (limit as f64 * 0.96, "video at".into()),
        };
        return Ok(Found { bytes, exact: false, note: Some(note) });
    }
    let places = places(job, &p);
    let size = p.size().unwrap_or((1920, 1080));
    let last = std::cell::Cell::new(0.0);
    let keep = |bytes: f64| {
        last.set(bytes);
        tell(bytes);
    };
    let about = sampled(job, &places, size, &|place| piece(job, &p, place.at, None), &keep)?;
    about.map_or_else(|| exactly(all(QUICK), last.get(), job), |bytes| Ok(Found { bytes, exact: false, note: None }))
}

/// The size of the finished work, or the estimate from the pieces if it did not end.
fn exactly(all: Res<Found>, about: f64, job: &Job) -> Res<Found> {
    match all {
        Ok(f) if f.exact => Ok(f),
        _ if job.check().is_ok() && about > 0.0 => Ok(Found { bytes: about, exact: false, note: None }),
        other => other,
    }
}

/// The same for a video that Merge makes.
pub fn of_merge(job: &Job, items: &[Item], tell: &dyn Fn(f64)) -> Res<Found> {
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
    let mut tracks: HashMap<&Path, Track> = HashMap::new();
    for (i, clip) in clips.iter().enumerate() {
        let (path, count) = (items[i].path.as_path(), ((clip.len / PIECE) as usize).max(1));
        if !tracks.contains_key(path) {
            tracks.insert(path, if bytes < 3 << 30 { track(job, path).unwrap_or_default() } else { Track::default() });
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
    let rate = |place: &Place| {
        let stem = format!("piece{}-{:.0}", place.item, place.at * 1000.0);
        // Pieces run side by side, and each has some files of its own.
        let one = Job { work: job.work.join(&stem), stem, progress: &|_| {}, ..*job };
        std::fs::create_dir_all(one.work.join("out")).map_err(crate::engine::err("Cannot write to the temporary folder"))?;
        merge_video(&one, items, Some((place.item, place.at)))?;
        rate_of(job, &one.out(), PIECE.min(clips_len(items, &probes, place.item)?))
    };
    // Transitions make the video shorter than its parts.
    let over = widen(&mut clips, items);
    let share = timeline(&clips, &over).1 / seconds.max(0.1);
    let last = std::cell::Cell::new(0.0);
    let keep = |bytes: f64| {
        last.set(bytes * share);
        tell(bytes * share);
    };
    let about = sampled(job, &places, size, &rate, &keep)?;
    about.map_or_else(|| exactly(all(QUICK), last.get(), job), |bytes| Ok(Found { bytes: bytes * share, exact: false, note: None }))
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
    fn places_between_pieces() {
        let place = |weight| Place { item: 0, at: 0.0, long: 2.0, weight };
        let places = Places::new([5.0, 1.0, 3.0, 2.0, 4.0].map(place).into());
        assert_eq!(places.0.iter().map(|p| p.weight).collect::<Vec<_>>(), [1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!((places.spread(6), places.spread(3)), (vec![0, 1, 2, 3, 4], vec![0, 2, 4]));
        let known = BTreeMap::from([(0, 10.0), (4, 50.0)]);
        assert_eq!(places.total(&known), 2.0 * (10.0 + 20.0 + 30.0 + 40.0 + 50.0));
        assert_eq!(places.next(&known, 4), [2]);
        assert!(Places::new(places.0.into_iter().take(2).collect()).next(&BTreeMap::from([(0, 1.0), (1, 1.0)]), 4).is_empty());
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
