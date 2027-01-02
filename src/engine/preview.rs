//! What the window shows about a file before it is converted: pictures, facts and the expected size.

use super::differ::{Diff, measure};
pub use super::paint::Pixels;
use super::{Job, Plan, convert, image, make_work_dir, media, meta, paint, pdf};
use crate::formats::{self, Cat, Family, Fmt, detect};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Reads a small copy of a picture, a video frame, a PDF page or a cover. `place` is a second or a page.
pub fn picture(path: &Path, limit: u32, place: f64) -> Option<Pixels> {
    image::look(path, limit, place).map(pixels)
}

pub fn pixels(img: ::image::DynamicImage) -> Pixels {
    let img = img.into_rgba8();
    let (w, h) = img.dimensions();
    Pixels { w, h, pixels: Arc::new(paint::for_window(&img)) }
}

/// True if a page of a PDF holds one picture and nothing else.
pub fn is_picture(pdf: &Path, page: f64) -> bool {
    pdf::is_picture(pdf, page as u32)
}

/// Compares two files at a page or a second.
pub fn difference(a: (&Path, f64), b: (&Path, f64), limit: u32) -> Option<Diff> {
    let (a, b) = rayon::join(|| picture(a.0, limit, a.1), || picture(b.0, limit, b.1));
    measure(&a?, &b?)
}

/// The first lines of a text file.
pub fn text(path: &Path) -> Option<String> {
    use std::io::Read;
    let readable = ["txt", "md", "csv", "tsv", "json", "srt", "vtt", "ass", "html"];
    detect(path).filter(|f| readable.contains(&f.id))?;
    let mut bytes = vec![];
    std::fs::File::open(path).ok()?.take(1500).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let lines = text.trim_start_matches('\u{FEFF}').lines().filter(|l| !l.trim().is_empty());
    let text = lines.take(24).map(|l| l.chars().take(80).collect()).collect::<Vec<String>>().join("\n");
    (!text.is_empty()).then(|| text.replace('\t', "  "))
}

#[derive(Clone, Default)]
pub struct Facts {
    /// Width divided by height, or 0 if the file has no picture.
    pub ratio: f32,
    /// Width and height in pixels, or 0.
    pub size: (u32, u32),
    /// Frames per second, or 0.
    pub fps: f64,
    /// The length of video and audio.
    pub seconds: f64,
    /// The number of pages of a PDF.
    pub pages: u32,
    /// The size in points of the page that this file has or becomes, or 0.
    pub page: (f64, f64),
    pub rows: Vec<(&'static str, String)>,
    /// How much of the original the file keeps, "Original" for pictures, video and sound. Nothing for documents.
    pub quality: Option<String>,
    /// Personal details such as the location, or nothing if Morphite cannot read them in this format.
    pub meta: Option<Vec<String>>,
    pub text: Option<String>,
}

/// 75 becomes "1:15".
pub fn clock(seconds: f64) -> String {
    let s = seconds.round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn facts(path: &Path) -> Facts {
    let mut f = Facts { text: text(path), ..Default::default() };
    let Some(format) = detect(path) else { return f };
    let mut block = None;
    let size = |w: u32, h: u32| ("Resolution", format!("{w} x {h}"));
    match format.cat {
        Cat::Image => {
            if let Some((w, h, bits, exif)) = image::header(path) {
                f.ratio = w as f32 / h.max(1) as f32;
                f.size = (w, h);
                f.page = image::page_size(path).unwrap_or_default();
                f.rows.push(size(w, h));
                if bits > 0 {
                    f.rows.push(("Color", format!("{bits} bits per channel")));
                }
                block = exif;
            }
        }
        Cat::Video | Cat::Audio => {
            if let Some(m) = media::facts(path) {
                f.seconds = m.seconds;
                f.fps = m.fps;
                if let Some((w, h)) = m.size {
                    f.ratio = w as f32 / h.max(1) as f32;
                    f.size = (w, h);
                    f.rows.push(size(w, h));
                }
                f.rows.push(("Length", clock(m.seconds)));
                f.rows.extend(m.rows);
                f.meta = Some(m.meta);
            }
        }
        _ if format.family == Family::Pdf => {
            if let Some((pages, (w, h))) = pdf::size(path) {
                f.ratio = w / h.max(1.0);
                f.pages = pages;
                f.page = (w as f64 / 25.4 * 72.0, h as f64 / 25.4 * 72.0);
                f.rows.push(("Pages", pages.to_string()));
                f.rows.push(("Page size", format!("{w:.0} x {h:.0} mm")));
            }
        }
        _ => {}
    }
    if !matches!(format.cat, Cat::Video | Cat::Audio) {
        f.meta = meta::read(path, format, block);
    }
    // The file as it is, before any work.
    f.quality = (matches!(format.cat, Cat::Video | Cat::Audio) || format.cat == Cat::Image && format.id != "svg").then(|| "Original".into());
    f
}

/// The expected result of a conversion.
#[derive(Default)]
pub struct Guess {
    pub bytes: u64,
    /// The whole work was done, so the size is not an estimate.
    pub exact: bool,
    /// The size is final, and the picture of the first file follows.
    pub more: bool,
    /// The first file as it will look, for images.
    pub after: Option<Pixels>,
    /// What happens to the first video or sound file: "Copied" or "Encoded again".
    pub how: Option<String>,
    /// The expected size of the first file alone.
    pub first: u64,
    /// The quality that a size limit leads to for the first file, such as "62".
    pub reached: Option<String>,
}

/// After this time, the other files of a batch are estimated from the finished ones, if there are at least three.
/// The other pages of a PDF are estimated from the first ones if all of them would take longer.
const SOON: Duration = Duration::from_millis(1300);
/// A batch that is done to its end by this time gets its exact size.
const WHOLE: Duration = Duration::from_millis(3000);
/// The longest work for an archive.
const LONG: Duration = Duration::from_secs(6);
/// An estimate of a batch is good enough if it is probably this close to the real size.
const CLOSE: f64 = 0.002;

/// The finished samples of the last options. A change of the selected file, more files or the way back to an older
/// option need no work again.
type Done = std::collections::HashMap<(PathBuf, u64, Option<std::time::SystemTime>), Sample>;
static DONE: Mutex<Vec<(Plan, Done)>> = Mutex::new(vec![]);

/// The samples for these options.
fn kept<T>(plan: &Plan, work: impl FnOnce(&mut Done) -> T) -> T {
    let mut all = lock(&DONE);
    let same = |p: &Plan| p.to == plan.to && p.options == plan.options && p.settings == plan.settings;
    match all.iter().position(|(p, _)| same(p)) {
        Some(i) => all[..=i].rotate_right(1),
        None => {
            all.truncate(7);
            all.insert(0, (plan.clone(), Done::default()));
        }
    }
    work(&mut all[0].1)
}

/// Converts the files in the temporary folder and adds up their sizes. In a large batch, some files stand for the others.
/// The first file always counts. `tell` gets the size if the picture of the first file takes longer.
/// Returns nothing if the size cannot be known.
pub fn guess(files: &[PathBuf], plan: &Plan, look: u32, cancel: &AtomicBool, tell: &(dyn Fn(Guess) + Sync)) -> Option<Guess> {
    let sizes: Vec<u64> = files.iter().map(|f| f.metadata().map_or(0, |m| m.len())).collect();
    let limit = plan.options.limit_bytes() as f64;
    let kinds: Vec<_> = files.iter().map(|f| detect(f)).collect();
    // The size of a PDF counts all its pages, and the limit is for each page.
    let within = |i: usize, bytes: f64| if limit > 0.0 && kinds[i].is_some_and(|f| f.family != Family::Pdf) { bytes.min(limit) } else { bytes };
    let start = Instant::now();
    let total = |done: &[Option<f64>]| -> f64 {
        let ratio = |kind: Option<Fmt>| {
            let same = |i: &usize| kind.is_none() || kinds[*i] == kind;
            let (made, seen) = (0..files.len()).filter(same).filter_map(|i| Some((done[i]?, sizes[i]))).fold((0.0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
            (seen > 0).then(|| made / seen as f64)
        };
        let rest = |i: usize| within(i, sizes[i] as f64 * ratio(kinds[i]).or_else(|| ratio(None)).unwrap_or(1.0));
        (0..files.len()).map(|i| done[i].unwrap_or_else(|| rest(i))).sum()
    };
    // The first file and one of each other kind come first, then files from all parts of the list.
    let mut order: Vec<usize> = (0..files.len()).filter(|i| kinds[..*i].iter().all(|k| *k != kinds[*i])).collect();
    let mut step = files.len().next_power_of_two() / 2;
    while step > 0 {
        order.extend((step..files.len()).step_by(step * 2));
        step /= 2;
    }
    let mut seen = vec![false; files.len()];
    order.retain(|i| !std::mem::replace(&mut seen[*i], true));
    let light = |f: &Option<Fmt>| f.is_some_and(|f| matches!(f.family, Family::Image | Family::Table));
    let avif = kinds.iter().flatten().any(|f| plan.to.unwrap_or(*f).id == "avif");
    // FFmpeg makes an AVIF with threads of its own, and one without loss keeps all cores busy.
    let most = match avif {
        true if plan.options.quality < 100 => 3,
        true => 1,
        false => 8,
    };
    let workers = if kinds.iter().all(light) { super::threads(&plan.settings).clamp(1, most) } else { 1 };
    let facts = |i: usize| (files[i].clone(), sizes[i], files[i].metadata().ok().and_then(|m| m.modified().ok()));
    // The size of each finished file, and what else is known about the first one.
    let found = Mutex::new((vec![None; files.len()], Guess { exact: true, ..Default::default() }));
    let add = |i: usize, made: Sample, picture: Option<Pixels>| {
        let mut found = lock(&found);
        found.0[i] = Some(within(i, made.bytes));
        let Guess { exact, first, after, how, reached, .. } = &mut found.1;
        *exact &= made.exact;
        if i == 0 {
            (*first, *after, *how) = (within(0, made.bytes) as u64, picture, made.how);
            *reached = made.note.as_deref().and_then(super::reached);
        }
    };
    let known: Vec<_> = kept(plan, |done| (0..files.len()).map(|i| done.get(&facts(i)).cloned()).collect());
    // The picture of the first file is not kept.
    let mut picture_only = false;
    for (i, made) in known.into_iter().enumerate().filter_map(|(i, m)| Some((i, m?))) {
        picture_only |= i == 0 && made.pictured;
        order.retain(|o| *o != i || i == 0 && made.pictured);
        add(i, made, None);
    }
    // A small batch starts at once. In a large one, the first files have all cores for themselves.
    let least = if order.len() <= workers { order.len() } else { 3 };
    let longest = Mutex::new(Duration::ZERO);
    // The files that this run finished, and the time that they took together.
    let pace = Mutex::new((0, Duration::ZERO));
    // When all files will probably be done.
    let whole = || {
        let (done, took) = *lock(&pace);
        let rounds = (order.len() - done).div_ceil(workers) as u32;
        start.elapsed() + took / (done as u32).max(1) * rounds
    };
    let work = |files_now: &[usize], cancel: &AtomicBool| {
        super::side_by_side(workers, files_now.len(), |n| {
            let i = files_now[n];
            let begin = start.elapsed();
            // No file starts that would take too long. One slow file is enough.
            let late = if order[..least].contains(&i) { begin > SOON * 2 } else { begin + *lock(&longest) > SOON && whole() > WHOLE };
            if cancel.load(Ordering::Relaxed) || i != 0 && late {
                return Ok(());
            }
            let early = |made: &Sample| {
                if i == 0 && files.len() == 1 {
                    let bytes = within(0, made.bytes) as u64;
                    tell(Guess { bytes, exact: made.exact, first: bytes, more: true, ..Default::default() });
                }
            };
            let look = if i == 0 { look } else { 0 };
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sample(&files[i], plan, look, cancel, &early))).unwrap_or(None);
            super::office::shutdown();
            let used = start.elapsed() - begin;
            let mut longest = lock(&longest);
            *longest = used.max(*longest);
            drop(longest);
            let mut pace = lock(&pace);
            *pace = (pace.0 + 1, pace.1 + used);
            drop(pace);
            let Some((made, picture)) = made else { return if i == 0 { Err(String::new()) } else { Ok(()) } };
            if !cancel.load(Ordering::Relaxed) {
                kept(plan, |done| done.insert(facts(i), made.clone()));
            }
            add(i, made, picture);
            Ok(())
        })
    };
    // How far the estimate may be from the real size, as a part of it: from the differences between files of a kind.
    let doubt = || {
        let done = lock(&found).0.clone();
        let mut spread = 0.0;
        for kind in kinds.iter().enumerate().filter(|(i, k)| !kinds[..*i].contains(k)).map(|(_, k)| k) {
            let all: Vec<usize> = (0..files.len()).filter(|i| kinds[*i] == *kind).collect();
            let seen: Vec<(f64, f64)> = all.iter().filter_map(|i| Some((done[*i]?, sizes[*i] as f64))).collect();
            let (n, all) = (seen.len() as f64, all.len() as f64);
            if n == all {
                continue;
            }
            if n < 3.0 {
                return f64::MAX;
            }
            let ratio = seen.iter().map(|s| s.0).sum::<f64>() / seen.iter().map(|s| s.1).sum::<f64>().max(1.0);
            let square = seen.iter().map(|s| (s.0 - s.1 * ratio).powi(2)).sum::<f64>() / (n - 1.0);
            // A few files can be alike by chance.
            spread += all * (all - n) / n * square * if n < 6.0 { 16.0 } else { 1.0 };
        }
        spread.sqrt() / total(&done).max(1.0)
    };
    if picture_only && order.len() == 1 {
        // Every size is known.
        let (done, one) = &*lock(&found);
        tell(Guess { bytes: total(done) as u64, more: true, exact: one.exact, first: one.first, how: one.how.clone(), reached: one.reached.clone(), ..Default::default() });
    }
    let over = || {
        let (used, whole) = (start.elapsed(), whole());
        // All files are better than most of them, if there is time.
        cancel.load(Ordering::Relaxed) || whole > WHOLE && used > SOON || whole > SOON && doubt() < CLOSE
    };
    let made = work(&order[..least], cancel).and_then(|_| media::sizes::until(&over, |stop| work(&order[least..], stop)));
    super::end_pools();
    made.ok().filter(|_| !cancel.load(Ordering::Relaxed))?;
    let (done, guess) = found.into_inner().unwrap_or_else(|e| e.into_inner());
    let exact = guess.exact && done.iter().all(|d| d.is_some());
    Some(Guess { bytes: total(&done) as u64, exact, ..guess })
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|e| e.into_inner())
}

/// The first frame of a video part, or a page of a PDF, as it will look. The options hold the part or the page.
pub fn part_look(file: &Path, plan: &Plan, look: u32, cancel: &AtomicBool) -> Option<Guess> {
    let work = make_work_dir(&std::env::temp_dir()).ok()?;
    let mut plan = plan.clone();
    plan.settings.out_dir = Some(work.0.clone());
    let made = convert(file, &plan, cancel, &|_| {}).ok()?.files;
    let after = picture(made.first()?, look, 0.0);
    Some(Guess { after, ..Default::default() })
}

/// What one file becomes.
#[derive(Clone)]
struct Sample {
    bytes: f64,
    exact: bool,
    /// Its picture can be shown.
    pictured: bool,
    how: Option<String>,
    note: Option<String>,
}

/// The size of one converted file, and how it looks. `tell` gets the size before the picture is ready.
fn sample(file: &Path, plan: &Plan, look: u32, cancel: &AtomicBool, tell: &dyn Fn(&Sample)) -> Option<(Sample, Option<Pixels>)> {
    let from = detect(file)?;
    let size = file.metadata().ok()?.len() as f64;
    let mut found = Sample { bytes: 0.0, exact: true, pictured: false, how: None, note: None };
    let mut after = None;
    if plan.to == Some(from) {
        return Some((found, None));
    }
    let to = plan.to.unwrap_or(from);
    let programs = super::engines_for(&plan.settings);
    if !(if plan.to.is_some() { formats::can_convert(from, to, &programs) } else { formats::can_shrink(from, &programs) }) {
        return None;
    }
    let work = make_work_dir(&std::env::temp_dir()).ok()?;
    let mut plan = plan.clone();
    plan.settings.out_dir = Some(work.0.clone());
    let run = |plan: &Plan, cancel: &AtomicBool| -> Option<(f64, Vec<PathBuf>, Option<String>)> {
        let super::Outcome { files: made, note } = convert(file, plan, cancel, &|_| {}).ok()?;
        // A file that cannot get smaller stays as it is.
        let bytes = if made.is_empty() { size } else { made.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len() as f64).sum() };
        Some((bytes, made, note))
    };
    match (from.family, to.family) {
        (Family::Image, Family::Image | Family::Pdf | Family::Video) | (Family::Table, _) => {
            let (bytes, made, _) = run(&plan, cancel)?;
            (found.bytes, found.pictured) = (bytes, matches!(to.family, Family::Image | Family::Pdf));
            if look > 0 && found.pictured {
                tell(&found);
                after = picture(made.first().map_or(file, PathBuf::as_path), look, 0.0);
            }
        }
        (Family::Archive, Family::Archive) => found.bytes = media::sizes::within(cancel, LONG, |stop| run(&plan, stop))?.0,
        (Family::Markdown, _) if to.id == "html" => found.bytes = run(&plan, cancel)?.0,
        (Family::Pdf, Family::Image) => {
            let (first, last) = plan.options.range.unwrap_or((1.0, pdf::size(file)?.0 as f64));
            let count = last - first + 1.0;
            let mut parts = |all: &[(f64, f64)]| -> Option<f64> {
                let mut bytes = 0.0;
                for part in all {
                    plan.options.range = Some(*part);
                    bytes += run(&plan, cancel)?.0;
                }
                Some(bytes)
            };
            if count > 8.0 {
                // Two pages from each of three places.
                let start = Instant::now();
                let places = [0.1, 0.5, 0.9].map(|p| (first + (count - 2.0) * p).floor());
                found.bytes = parts(&places.map(|p| (p, p + 1.0)))? * count / 6.0;
                found.exact = start.elapsed().as_secs_f64() * (1.0 + count / 6.0) < SOON.as_secs_f64();
            }
            if found.exact {
                found.bytes = parts(&[(first, last)])?;
            }
        }
        (Family::Video | Family::Audio | Family::Subtitle, _) => {
            let mut options = plan.options;
            if plan.to.is_none() {
                if options.limit_bytes() as f64 >= size && options.side == 0 && options.fps == 0 {
                    return Some((Sample { bytes: size, ..found }, None));
                }
                if from.family == Family::Audio {
                    options.kbps = if options.limit_bytes() > 0 { 0 } else { super::options::sound_rate(options.quality) };
                }
            }
            let job = Job { src: file, from, to, stem: "size".into(), work: work.0.clone(), settings: &plan.settings, options: &options, cancel, progress: &|_| {} };
            // A file that cannot get smaller stays as it is.
            let most = if plan.to.is_none() { size } else { f64::MAX };
            let made = media::sizes::of(&job).ok()?;
            found.how = match &made.note {
                Some(n) if n.contains("no quality loss") => Some("Copied".into()),
                _ if to.family == Family::Video => Some("Encoded again".into()),
                _ => None,
            };
            (found.bytes, found.exact, found.note) = (made.bytes.min(most), made.exact, made.note);
        }
        _ => return None,
    }
    Some((found, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares the expected sizes with the real ones. `SIZES` has one job per line: `convert|mpg|75|file|file`, with
    /// `compress` or `merge` instead of `convert`, and with a size in KB such as `under900` instead of the quality.
    #[test]
    #[ignore = "needs FFmpeg and files"]
    fn expected_sizes() {
        let jobs = std::fs::read_to_string(std::env::var("SIZES").unwrap()).unwrap();
        let cancel = AtomicBool::new(false);
        for line in jobs.lines().filter(|l| !l.trim().is_empty()) {
            let parts: Vec<&str> = line.trim().split('|').collect();
            let files: Vec<PathBuf> = parts[3..].iter().map(PathBuf::from).collect();
            let mut settings = crate::settings::Settings::default();
            let mut options = super::super::Options::default();
            match parts[2].strip_prefix("under") {
                Some(goal) => (options.quality, options.goal) = (75, goal.parse().unwrap()),
                None => options.quality = parts[2].parse().unwrap(),
            }
            settings.set_num(crate::settings::Num::MergeQuality, options.quality as i32);
            let to = crate::formats::by_name(parts[1]).filter(|_| parts[0] != "compress");
            let work = make_work_dir(&std::env::temp_dir()).unwrap();
            let mut plan = Plan { to, options, settings, names: Default::default() };
            let start = Instant::now();
            let early = std::sync::Mutex::new(vec![]);
            let note = |bytes: u64| early.lock().unwrap().push((bytes, start.elapsed().as_secs_f64()));
            let items: Vec<_> = files.iter().map(|f| super::super::merge::Item { path: f.clone(), ..Default::default() }).collect();
            let found = if parts[0] == "merge" {
                super::super::merge::size(&items, &plan, &cancel)
            } else {
                guess(&files, &plan, 0, &cancel, &|g| note(g.bytes)).map(|g| (g.bytes, g.exact))
            };
            let used = start.elapsed().as_secs_f64();
            plan.settings.out_dir = Some(work.0.clone());
            let start = Instant::now();
            let size = |f: &Path| f.metadata().map_or(0, |m| m.len());
            let sum = |made: super::super::Res<super::super::Outcome>, old: u64| made.inspect_err(|e| println!("{e}")).map_or(0, |o| if o.files.is_empty() { old } else { o.files.iter().map(|f| size(f)).sum() });
            let real: u64 = if parts[0] == "merge" {
                sum(super::super::merge::merge(&items, "", &plan, &cancel, &|_| {}), 0)
            } else {
                files.iter().map(|f| sum(convert(f, &plan, &cancel, &|_| {}), size(f))).sum()
            };
            let off = |b: u64| format!("{:+.1}%", (b as f64 / real.max(1) as f64 - 1.0) * 100.0);
            let first = early.lock().unwrap().first().map(|(b, t)| format!("first {} after {t:.1} s, ", off(*b))).unwrap_or_default();
            let found = found.map_or("unknown".into(), |(b, exact)| format!("{b} {}{}", off(b), if exact { " exact" } else { "" }));
            println!("{:8} {:5} {:9} real {real:>10} in {:5.1} s | {first}then {found} after {used:.1} s | {} {}", parts[0], parts[1], parts[2], start.elapsed().as_secs_f64(), files.len(), files[0].file_name().unwrap().to_string_lossy());
        }
    }

    #[test]
    fn clocks_are_short() {
        assert_eq!((clock(75.2), clock(3661.0)), ("1:15".into(), "1:01:01".into()));
    }
}
