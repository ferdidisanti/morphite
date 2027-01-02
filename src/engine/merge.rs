//! Joins several files into one: pages into a PDF, videos into a video and sounds into an audio file.

use super::effects::{Chosen, EFFECTS};
use super::{Job, Outcome, Plan, Res, err, make_work_dir, media, pages, pdf, place};
use crate::formats::{self, Engines, Family, Fmt};
use crate::settings::{Flag, Num, Settings};
use lopdf::Document;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What the user changed on one clip of a video or on one sound.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Touch {
    /// In percent, from `SPEEDS`. 100 is the clip as it is.
    pub speed: i32,
    /// The change of the volume in tenths of a decibel, up to `LOUDEST`. `SILENT` turns the sound off.
    pub volume: i32,
    /// These three are in percent, and 0 is the clip as it is.
    pub light: i32,
    pub contrast: i32,
    pub vivid: i32,
    pub mirror: bool,
    /// Mirrored upside down.
    pub flip: bool,
    /// The size of the picture in the frame in percent, and its place from -100 to 100.
    pub zoom: i32,
    pub x: i32,
    pub y: i32,
    /// How long the sound fades in and out, in tenths of a second.
    pub rise: i32,
    pub fall: i32,
    /// The color next to the picture, or nothing for the one of the whole video.
    pub bars: Option<u32>,
    /// In semitones.
    pub pitch: i32,
    /// In decibels, from -12 to 12.
    pub bass: i32,
    pub middle: i32,
    pub treble: i32,
    /// Less noise, and quiet parts that come closer to the loud ones. Both go from 0 to 100.
    pub clean: i32,
    pub even: i32,
    /// From the left side (-100) to the right one (100).
    pub pan: i32,
    /// Plays from the end to the start.
    pub back: bool,
    /// One of `EFFECTS`.
    pub effect: Chosen,
    /// One of `LOOKS`, only for videos.
    pub look: Chosen,
}

/// The tones of a sound: the filter, the middle of its range in hertz, and the value.
pub const TONES: [(&str, f64, fn(&Touch) -> i32); 3] = [("bass", 120.0, |t| t.bass), ("equalizer", 1200.0, |t| t.middle), ("treble", 5000.0, |t| t.treble)];

/// A transition from a clip to the next one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Join {
    /// Its place in `JOINS`, and the place of its direction in the list there.
    pub kind: usize,
    pub way: usize,
    /// How long both clips show together, in tenths of a second.
    pub tenths: i32,
}

/// The transitions between sounds: the name, and the curves of FFmpeg for the first and for the second sound.
pub const BLENDS: [(&str, &str, &str); 6] = [
    ("Smooth", "qsin", "qsin"),
    ("Even", "tri", "tri"),
    ("Fade out", "qsin", "nofade"),
    ("Fade in", "nofade", "qsin"),
    ("Dip", "", ""),
    ("Silence", "", ""),
];
/// This one keeps the loudness of a sound that is the same on both sides.
pub const EVEN: usize = 1;
/// In the ones before this place, both sounds play at the same time.
pub const OVERLAPS: usize = 4;
/// The first sound gets silent, and then the second one starts from silence.
pub const DIP: usize = 4;
pub const SILENCE: usize = 5;
/// No transition, also if the option for all files wants one.
pub const PLAIN: usize = 99;
/// The longest transition between sounds in tenths of a second.
pub const LONGEST_BLEND: i32 = 100;

/// The longest transition in tenths of a second.
pub const LONGEST_JOIN: i32 = 50;

/// The transitions with their directions, each with the name that FFmpeg has for it.
pub const JOINS: [(&str, &[(&str, &str)]); 15] = [
    ("Crossfade", &[("", "fade")]),
    ("Dissolve", &[("", "dissolve")]),
    ("Blur", &[("", "hblur")]),
    ("Black", &[("", "fadeblack")]),
    ("White", &[("", "fadewhite")]),
    ("Zoom", &[("", "zoomin")]),
    ("Slide", &[("Left", "slideleft"), ("Right", "slideright"), ("Up", "slideup"), ("Down", "slidedown")]),
    ("Cover", &[("Left", "coverleft"), ("Right", "coverright"), ("Up", "coverup"), ("Down", "coverdown")]),
    ("Wipe", &[("Left", "wipeleft"), ("Right", "wiperight"), ("Up", "wipeup"), ("Down", "wipedown")]),
    ("Soft wipe", &[("Left", "smoothleft"), ("Right", "smoothright"), ("Up", "smoothup"), ("Down", "smoothdown")]),
    ("Squeeze", &[("Sideways", "squeezev"), ("Up and down", "squeezeh")]),
    ("Split", &[("Sideways", "vertopen"), ("Up and down", "horzopen")]),
    ("Circle", &[("Opens", "circleopen"), ("Closes", "circleclose")]),
    ("Clock", &[("", "radial")]),
    ("Pixels", &[("", "pixelize")]),
];

impl Default for Join {
    fn default() -> Self {
        Join { kind: 0, way: 0, tenths: 10 }
    }
}

impl Join {
    pub fn ways(&self) -> &'static [(&'static str, &'static str)] {
        JOINS[self.kind.min(JOINS.len() - 1)].1
    }

    /// The name of the transition in FFmpeg.
    pub fn filter(&self) -> &'static str {
        let ways = self.ways();
        ways[self.way.min(ways.len() - 1)].1
    }

    /// Reads a type, a length in seconds and a direction, such as "slide:1.5:up".
    pub fn read(text: &str) -> Option<Join> {
        let named = |t: &str| JOINS.iter().position(|j| j.0.to_lowercase() == t);
        Join::from_words(text, named, LONGEST_JOIN)
    }

    /// The same for a transition between sounds. "none" leaves a plain cut.
    pub fn read_sound(text: &str) -> Option<Join> {
        let named = |t: &str| match t {
            "crossfade" => Some(0),
            "none" => Some(PLAIN),
            _ => BLENDS.iter().position(|j| j.0.to_lowercase() == t),
        };
        Join::from_words(text, named, LONGEST_BLEND).filter(|j| j.way == 0)
    }

    fn from_words(text: &str, named: impl Fn(&str) -> Option<usize>, longest: i32) -> Option<Join> {
        let mut parts = text.split(':').map(|p| p.trim().to_lowercase());
        let name = parts.next()?.replace('-', " ");
        let kind = named(&name)?;
        let mut join = Join { kind, ..Default::default() };
        if let Some(long) = parts.next().filter(|p| !p.is_empty()) {
            join.tenths = (long.replace(',', ".").parse::<f64>().ok()? * 10.0).round().clamp(1.0, longest as f64) as i32;
        }
        if let Some(way) = parts.next() {
            join.way = join.ways().iter().position(|w| w.0.to_lowercase() == way.replace('-', " "))?;
        }
        Some(join)
    }
}

/// The slowest and the fastest speed of a clip in percent.
pub const SPEEDS: (i32, i32) = (10, 3000);
/// The quietest volume that still has a sound, -60 decibels.
pub const QUIET: i32 = -600;
pub const SILENT: i32 = QUIET - 1;
pub const LOUDEST: i32 = 200;

impl Touch {
    /// Sets a value of a sound from words, such as "bass" and "6". Returns false if they mean nothing.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        if key == "effect" {
            let found = Chosen::named(EFFECTS, value);
            self.effect = found.unwrap_or_default();
            return found.is_some();
        }
        let Ok(v) = value.parse::<f64>() else { return false };
        let within = |low: i32, high: i32, k: f64| ((v * k).round() as i32).clamp(low, high);
        match key {
            "speed" => self.speed = within(SPEEDS.0, SPEEDS.1, 100.0),
            "volume" => self.volume = within(SILENT, LOUDEST, 10.0),
            "fade-in" => self.rise = within(0, 600, 10.0),
            "fade-out" => self.fall = within(0, 600, 10.0),
            "pitch" => self.pitch = within(-12, 12, 1.0),
            "bass" => self.bass = within(-12, 12, 1.0),
            "middle" => self.middle = within(-12, 12, 1.0),
            "treble" => self.treble = within(-12, 12, 1.0),
            "noise" => self.clean = within(0, 100, 1.0),
            "even" => self.even = within(0, 100, 1.0),
            "side" => self.pan = within(-100, 100, 1.0),
            "reverse" => self.back = v > 0.0,
            _ => return self.effect.set(EFFECTS, key, v),
        }
        true
    }

    /// What the volume multiplies the sound with.
    pub fn gain(&self) -> f64 {
        if self.volume < QUIET { 0.0 } else { 10f64.powf(self.volume.min(LOUDEST) as f64 / 200.0) }
    }
}

impl Default for Touch {
    fn default() -> Self {
        Touch { speed: 100, volume: 0, light: 0, contrast: 0, vivid: 0, mirror: false, flip: false, zoom: 100, x: 0, y: 0, rise: 0, fall: 0, bars: None, pitch: 0, bass: 0, middle: 0, treble: 0, clean: 0, even: 0, pan: 0, back: false, effect: Chosen::default(), look: Chosen::default() }
    }
}

/// One file of a merge, and what the user wants from it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Item {
    pub path: PathBuf,
    /// Pages such as "1-3, 8", or a time such as "0:05-1:20". Empty uses the whole file.
    pub part: String,
    /// Quarter turns to the right, from 0 to 3. Sounds ignore it.
    pub turn: i32,
    /// For videos and sounds. The same file can be in the list several times, each time with another part.
    pub touch: Touch,
    /// For videos and sounds: the transition to the next item.
    pub join: Option<Join>,
    /// The pages, from 0, that have a paper of their own, with its color.
    pub papers: Vec<(usize, u32)>,
    /// The pages, from 0, that the user turned on their own, with their quarter turns to the right.
    pub turns: Vec<(usize, i32)>,
    /// What the user drew on the pages. The preview leaves this empty, because the window draws it.
    /// For a video, the first item has all drawings, with their times in the new file.
    pub inks: Vec<super::ink::Ink>,
}

impl Item {
    /// The name of the file without its ending.
    pub fn name(&self) -> String {
        formats::split_name(&self.path).0
    }
}

/// The name of the new file without its ending. An empty wish takes the name of the first file.
/// Windows does not allow some characters and names.
pub fn stem(wish: &str, first: &Path, to: Fmt) -> String {
    clean_name(wish, to).unwrap_or_else(|| format!("{}-merged", formats::split_name(first).0))
}

/// The name that the user typed, without its ending and without what Windows does not allow. `None` if nothing is left.
pub fn clean_name(wish: &str, to: Fmt) -> Option<String> {
    let mut name: String = wish.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    name.truncate(name.trim_end().len());
    for ext in to.exts {
        let end = format!(".{ext}");
        if name.to_lowercase().ends_with(&end) {
            name.truncate(name.len() - end.len());
            break;
        }
    }
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return None;
    }
    let device = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered = |d: &str| device.strip_prefix(d).is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()));
    if matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") {
        return Some(format!("_{name}"));
    }
    Some(name.to_string())
}

/// What PDF Maker, Video Editor and Audio Editor make.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// PDFs, pictures and documents become the pages of one PDF.
    Pages,
    Video,
    Audio,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Pages => "pages",
            Kind::Video => "videos",
            Kind::Audio => "audio files",
        }
    }
}

/// The kind of file that this one can be a part of, or nothing.
pub fn kind(f: Fmt, e: &Engines) -> Option<Kind> {
    let pdf = formats::by_name("pdf")?;
    match f.family {
        Family::Pdf => Some(Kind::Pages),
        Family::Video if e.ffmpeg => Some(Kind::Video),
        Family::Audio if e.ffmpeg => Some(Kind::Audio),
        _ if formats::can_convert(f, pdf, e) => Some(Kind::Pages),
        _ => None,
    }
}

/// The formats that a merge of this kind can make. The first one is the usual choice.
pub fn targets(kind: Kind) -> Vec<Fmt> {
    let family = match kind {
        Kind::Pages => return formats::by_name("pdf").into_iter().collect(),
        Kind::Video => Family::Video,
        Kind::Audio => Family::Audio,
    };
    formats::FORMATS.iter().filter(|f| f.family == family && f.writable).collect()
}

/// Joins the files in their order into one file of the format `plan.to`. An empty `name` takes the one of the first file.
pub fn merge(items: &[Item], name: &str, plan: &Plan, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    // Office needs COM on the thread, as in a batch. A bug in a decoder must not take the window down.
    let made = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                super::process::enter_worker_thread();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| merge_here(items, name, plan, cancel, progress)));
                super::office::shutdown();
                result.unwrap_or_else(|_| Err("A file is damaged or not supported".into()))
            })
            .join()
            .unwrap_or_else(|_| Err("A file is damaged or not supported".into()))
    });
    super::end_pools();
    made
}

/// The expected size of the new file, and true if it is exact.
/// Nothing if other programs have to turn the files into pages first.
pub fn size(items: &[Item], plan: &Plan, cancel: &AtomicBool) -> Option<(u64, bool)> {
    let most = std::time::Duration::from_secs(20);
    let light = |i: &Item| formats::detect(&i.path).is_some_and(|f| f.family == Family::Image || f.family == Family::Pdf);
    let found = prepared(items, "", plan, &std::env::temp_dir(), cancel, &|_| {}, |job, items, want| match want {
        Kind::Pages if !items.iter().all(light) => Err("Known when the PDF is ready".into()),
        Kind::Pages => media::sizes::whole(job, most, &|one| join_pages(one, items)),
        Kind::Video => media::sizes::of_merge(job, items),
        Kind::Audio => media::sizes::whole(job, most, &|one| media::tape::merge(one, items)),
    });
    super::end_pools();
    found.ok().map(|f| (f.bytes as u64, f.exact))
}

fn merge_here(items: &[Item], name: &str, plan: &Plan, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    let first = &items.first().ok_or("Add at least two files")?.path;
    let out_dir = plan.settings.out_dir.clone().unwrap_or_else(|| first.parent().unwrap_or(Path::new(".")).to_path_buf());
    // A bare file name has an empty folder, which means the current one.
    let out_dir = if out_dir.as_os_str().is_empty() { PathBuf::from(".") } else { out_dir };
    let out_dir = std::path::absolute(out_dir).map_err(err("Bad path"))?;
    prepared(items, name, plan, &out_dir, cancel, progress, |job, items, want| {
        let note = match want {
            Kind::Pages => join_pages(job, items)?,
            Kind::Video => media::merge_video(job, items, None)?,
            Kind::Audio => media::tape::merge(job, items)?,
        };
        job.check()?;
        let out = job.out();
        if std::fs::metadata(&out).map_or(true, |m| m.len() == 0) {
            return Err("The new file is empty".into());
        }
        Ok(Outcome { files: vec![place(&out, &out_dir)?], note })
    })
}

/// True if an option for the whole video or sound changes even a single file. Transitions need two.
pub fn changes(s: &Settings, to: Family) -> bool {
    let first = Settings::default();
    let (nums, flags): (&[Num], &[Flag]) = match to {
        Family::Video => (&[Num::MergeFrame, Num::MergeShape, Num::MergeFps, Num::MergeQuality, Num::MergeFade], &[Flag::MergeLevel, Flag::MergeMute]),
        Family::Audio => (&[Num::MergeSound, Num::MergeFade], &[Flag::MergeLevel, Flag::MergeTrim]),
        _ => (&[], &[]),
    };
    nums.iter().any(|n| s.num(*n) != first.num(*n)) || flags.iter().any(|f| s.on(*f) != first.on(*f))
}

/// Checks the files and calls `work` with a job that has a folder for temporary files in `dir`.
fn prepared<T>(
    items: &[Item],
    name: &str,
    plan: &Plan,
    dir: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(f32) + Sync),
    work: impl FnOnce(&Job, &[Item], Kind) -> Res<T>,
) -> Res<T> {
    let to = plan.to.ok_or("Choose the format of the new file")?;
    // One file is enough if the user changed something on it.
    // A single picture or document still becomes a PDF.
    if items.is_empty() || to.id != "pdf" && items.len() == 1 && items[0] == (Item { path: items[0].path.clone(), ..Default::default() }) && !changes(&plan.settings, to.family) {
        return Err("Add at least two files".into());
    }
    let whole = |i: &Item| Ok(Item { path: std::path::absolute(&i.path).map_err(err("Bad path"))?, ..i.clone() });
    let items = items.iter().map(whole).collect::<Res<Vec<_>>>()?;
    if let Some(i) = items.iter().find(|i| !i.path.is_file()) {
        return Err(format!("{} was not found", file_name(&i.path)));
    }
    let first = &items[0].path;
    let settings = &plan.settings;
    let e = super::engines_for(settings);
    let from = formats::detect(first).ok_or("Unknown file type")?;
    let want = kind(to, &e).filter(|k| targets(*k).contains(&to)).ok_or_else(|| format!("These tools cannot make {}", to.name))?;
    for i in &items {
        let fits = formats::detect(&i.path).and_then(|f| kind(f, &e)) == Some(want);
        if !fits {
            return Err(format!("{} cannot join {}", file_name(&i.path), want.name()));
        }
    }
    let folder = make_work_dir(dir)?;
    let options = super::Options::default();
    let job = Job {
        src: first,
        from,
        to,
        stem: stem(name, first, to),
        work: folder.0.clone(),
        settings,
        options: &options,
        cancel,
        progress,
    };
    work(&job, &items, want)
}

fn file_name(f: &Path) -> String {
    f.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Turns every file into a PDF if it is not one, then joins the pages.
fn join_pages(job: &Job, items: &[Item]) -> Res<Option<String>> {
    let to = formats::by_name("pdf").unwrap();
    let done = AtomicUsize::new(0);
    let source = |i: usize| {
        job.check()?;
        let (item, f) = (&items[i], &items[i].path);
        let from = formats::detect(f).ok_or("Unknown file type")?;
        let doc = if from == to {
            Document::load(f)
        } else {
            let work = job.work.join(format!("part{i}"));
            std::fs::create_dir_all(work.join("out")).map_err(err("Cannot write to the output folder"))?;
            let options = super::Options::default();
            let report = |p: f32| if items.len() == 1 { (job.progress)(p * 0.8) };
            let part = Job { src: f, from, to, stem: "part".into(), work: work.clone(), settings: job.settings, options: &options, cancel: job.cancel, progress: &report };
            if from.family == Family::Image {
                let mut made = vec![];
                super::image::to_pdf(&part, &mut made)?;
                Document::load_mem(&made)
            } else {
                super::dispatch(&part)?;
                Document::load(part.out())
            }
        };
        let mut doc = doc.map_err(|e| format!("Cannot read {}: {e}", file_name(f)))?;
        if doc.is_encrypted() {
            return Err(format!("{} is protected with a password", file_name(f)));
        }
        if from.family == Family::Image {
            // The page that was just made is already as small as it gets.
            doc.objects.values_mut().filter_map(|o| o.as_stream_mut().ok()).for_each(|s| s.allows_compression = false);
        } else if item.part.is_empty() {
            super::pool(job.settings).install(|| pdf::pack_streams(&mut doc));
        }
        (job.progress)((done.fetch_add(1, Ordering::Relaxed) + 1) as f32 / items.len() as f32 * 0.9);
        Ok(pages::Source { doc, name: item.name(), part: item.part.clone(), turn: item.turn, inks: item.inks.clone(), papers: item.papers.clone(), turns: item.turns.clone() })
    };
    // Only pictures and PDFs go side by side. The programs that turn other files into PDFs use the whole computer.
    let light = |i: &usize| formats::detect(&items[*i].path).is_some_and(|f| f == to || f.family == Family::Image);
    let (mut order, rest): (Vec<usize>, Vec<usize>) = (0..items.len()).partition(light);
    // A decoded picture needs much memory, but a JPG mostly goes in as it is.
    let small = order.iter().all(|i| formats::detect(&items[*i].path).is_some_and(|f| f == to || f.id == "jpg"));
    let mut sources = if small {
        super::pool(job.settings).install(|| order.par_iter().map(|i| source(*i)).collect::<Res<Vec<_>>>())?
    } else {
        super::side_by_side(job.threads().min(6), order.len(), |i| source(order[i]))?
    };
    for i in rest {
        sources.push(source(i)?);
        order.push(i);
    }
    let mut sources: Vec<_> = order.into_iter().zip(sources).collect();
    sources.sort_by_key(|(i, _)| *i);
    let sources = sources.into_iter().map(|(_, s)| s).collect();
    let pages::Joined { mut doc, pages: total, .. } = pages::join(sources, &pages::Layout::new(job.settings))?;
    super::pool(job.settings).install(|| {
        pdf::merge_twins(&mut doc);
        pdf::pack_streams(&mut doc);
    });
    let mut save = || pdf::save(&mut doc, std::io::BufWriter::new(std::fs::File::create(job.out())?));
    save().map_err(err::<std::io::Error>("Cannot save the PDF"))?;
    (job.progress)(1.0);
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    Ok(Some(format!("{total} page{} from {} file{}", plural(total), items.len(), plural(items.len()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let name = |wish| stem(wish, Path::new("C:/a/photo.jpg"), formats::by_name("pdf").unwrap());
        assert_eq!(name(""), "photo-merged");
        assert_eq!(name(" .. "), "photo-merged");
        assert_eq!(name(" Trip 1/2: Rome?.PDF "), "Trip 12 Rome");
        assert_eq!(name("v1.2"), "v1.2");
        assert_eq!(name("con"), "_con");
        assert_eq!(name("Com1.x"), "_Com1.x");
    }

    #[test]
    fn transitions_from_words() {
        let read = |t| Join::read(t).map(|j| (j.filter(), j.tenths));
        assert_eq!(read("crossfade"), Some(("fade", 10)));
        assert_eq!(read("Slide:1.5:up"), Some(("slideup", 15)));
        assert_eq!(read("soft-wipe::down"), Some(("smoothdown", 10)));
        assert_eq!(read("squeeze:99:up-and-down"), Some(("squeezeh", 50)));
        let sound = |t| Join::read_sound(t).map(|j| (j.kind, j.tenths));
        assert_eq!([sound("silence:2"), sound("fade-out"), sound("crossfade:99"), sound("none"), sound("slide")], [Some((SILENCE, 20)), Some((2, 10)), Some((0, 100)), Some((PLAIN, 10)), None]);
        assert_eq!((read("spin"), read("slide:x"), read("black:1:up")), (None, None, None));
    }

    #[test]
    fn kinds_and_targets() {
        let e = Engines { ffmpeg: true, ..Default::default() };
        let f = |n| formats::by_name(n).unwrap();
        assert_eq!(kind(f("jpg"), &e), Some(Kind::Pages));
        assert_eq!(kind(f("mkv"), &e), Some(Kind::Video));
        assert_eq!(kind(f("flac"), &e), Some(Kind::Audio));
        assert_eq!(kind(f("zip"), &e), None);
        assert_eq!(targets(Kind::Pages), [f("pdf")]);
        assert!(targets(Kind::Video).contains(&f("webm")) && !targets(Kind::Audio).contains(&f("mp4")));
    }
}
