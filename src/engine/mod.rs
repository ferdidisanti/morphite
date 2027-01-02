//! Runs conversions. Each submodule handles one group of formats.

pub mod archive;
pub mod draft;
pub mod effects;
mod image;
pub mod ink;
mod letters;
pub mod media;
pub mod merge;
mod meta;
mod office;
pub mod options;
pub mod pages;
pub mod parts;
mod pdf;
pub mod photo;
pub mod player;
pub mod preview;
mod process;
pub mod setup;
pub mod studio;
mod web;

pub use morphite_pixels::differ;
use morphite_pixels::{data, files, jpeg, jpegopt, lzw, pack, paint, palette, resize, webp};

use crate::formats::{self, Engines, Family, Fmt};
use options::Options;
use crate::settings::{Num, Settings};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub type Res<T> = Result<T, String>;

pub const CANCELLED: &str = "Cancelled";

/// What to do with the files.
#[derive(Clone)]
pub struct Plan {
    /// `None` makes each file smaller and keeps its format.
    pub to: Option<Fmt>,
    pub options: Options,
    pub settings: Settings,
    /// The names that the user typed for some of the new files, without their endings.
    pub names: HashMap<PathBuf, String>,
}

pub struct Outcome {
    /// Empty if the file cannot get smaller. The note then says why.
    pub files: Vec<PathBuf>,
    /// A short fact about the result, for example that a stream was re-encoded.
    pub note: Option<String>,
}

/// One conversion. Engines write into `work`. The results move to `out_dir` when all of them exist.
pub struct Job<'a> {
    pub src: &'a Path,
    pub from: Fmt,
    pub to: Fmt,
    pub stem: String,
    pub work: PathBuf,
    pub settings: &'a Settings,
    pub options: &'a Options,
    pub cancel: &'a AtomicBool,
    pub progress: &'a (dyn Fn(f32) + Sync),
}

impl Job<'_> {
    /// The path for the only output file.
    pub fn out(&self) -> PathBuf {
        self.work.join("out").join(format!("{}.{}", self.stem, self.to.exts[0]))
    }

    /// True if the file only has to get smaller.
    pub fn shrinks(&self) -> bool {
        self.from == self.to
    }

    /// The quality for formats that lose data. 100 keeps everything that the format can keep.
    pub fn quality(&self) -> u32 {
        match self.options.quality {
            0 if self.shrinks() => 95,
            0 => 100,
            q => q,
        }
    }

    /// The path for one of several output files.
    pub fn out_part(&self, part: &str) -> PathBuf {
        self.work.join("out").join(format!("{}-{part}.{}", self.stem, self.to.exts[0]))
    }

    /// A path for an intermediate file.
    pub fn temp(&self, name: &str) -> PathBuf {
        self.work.join(name)
    }

    pub fn check(&self) -> Res<()> {
        if self.cancel.load(Ordering::Relaxed) { Err(CANCELLED.into()) } else { Ok(()) }
    }

    pub fn threads(&self) -> usize {
        threads(self.settings)
    }
}

pub fn threads(settings: &Settings) -> usize {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get());
    if settings.on(crate::settings::Flag::Quiet) { (n / 2).max(1) } else { n }
}

static POOLS: [Mutex<Option<Arc<rayon::ThreadPool>>>; 2] = [const { Mutex::new(None) }; 2];

/// The threads for pictures and tables. They are shared, so that many files at once do not start hundreds of them.
/// Like all work in the background, they leave the window the first turn.
pub fn pool(settings: &Settings) -> Arc<rayon::ThreadPool> {
    let new = || {
        let builder = rayon::ThreadPoolBuilder::new().num_threads(threads(settings));
        Arc::new(builder.start_handler(|_| process::enter_worker_thread()).build().expect("Windows gives no more threads"))
    };
    let mut pool = POOLS[settings.on(crate::settings::Flag::Quiet) as usize].lock().unwrap_or_else(|e| e.into_inner());
    pool.get_or_insert_with(new).clone()
}

/// Ends the threads of `pool` when the last work on them is done, and gives unused memory back to Windows.
/// An open window then stays as small as before the work.
pub fn end_pools() {
    POOLS.iter().for_each(|p| *p.lock().unwrap_or_else(|e| e.into_inner()) = None);
    process::tidy();
}

/// Does `count` pieces of work on up to `workers` threads, and gives the results in order.
/// The first error stops the pieces that did not start yet.
fn side_by_side<T: Send>(workers: usize, count: usize, work: impl Fn(usize) -> Res<T> + Sync) -> Res<Vec<T>> {
    let next = AtomicUsize::new(0);
    let run = || {
        process::enter_worker_thread();
        let mut done = vec![];
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= count {
                return Ok(done);
            }
            done.push((i, work(i).inspect_err(|_| next.store(count, Ordering::Relaxed))?));
        }
    };
    let parts = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..workers.min(count)).map(|_| scope.spawn(run)).collect();
        let ends = threads.into_iter().map(|t| t.join().unwrap_or_else(|_| Err("The file is damaged or not supported".into())));
        ends.collect::<Res<Vec<_>>>()
    })?;
    let mut all: Vec<_> = (0..count).map(|_| None).collect();
    parts.into_iter().flatten().for_each(|(i, t)| all[i] = Some(t));
    Ok(all.into_iter().flatten().collect())
}

pub fn err<E: std::fmt::Display>(what: &str) -> impl Fn(E) -> String + '_ {
    move |e| format!("{what}: {e}")
}

static FOUND: RwLock<Option<Engines>> = RwLock::new(None);

/// The programs on this PC, from the last search.
pub fn engines() -> Engines {
    let found = *FOUND.read().unwrap_or_else(|e| e.into_inner());
    found.unwrap_or_else(refresh_engines)
}

/// Searches again. Programs can come and go while the app is open.
pub fn refresh_engines() -> Engines {
    let found = find_engines(&process::app_dir());
    *FOUND.write().unwrap_or_else(|e| e.into_inner()) = Some(found);
    found
}

/// The programs that a Morphite in the folder `app` can use.
pub fn find_engines(app: &Path) -> Engines {
    Engines {
        ffmpeg: process::find_ffmpeg(app).is_some(),
        word: office::installed("Word.Application"),
        excel: office::installed("Excel.Application"),
        powerpoint: office::installed("PowerPoint.Application"),
        libreoffice: process::find_libreoffice(app).is_some(),
        edge: process::edge().is_some(),
    }
}

/// The programs to use, with the user's choice between LibreOffice and Microsoft Office.
pub fn engines_for(settings: &Settings) -> Engines {
    #[cfg(test)]
    if VIDEO_TEST.get() {
        return Engines { ffmpeg: true, ..Default::default() };
    }
    engines().prefer(settings.num(Num::Office) == 1)
}

#[cfg(test)]
thread_local! {
    /// The tests run without FFmpeg. With this, the window takes videos as if it was there.
    pub static VIDEO_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Removes the work folder on every exit path.
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        // A program that just exited can hold its files for a moment.
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

fn make_work_dir(out_dir: &Path) -> Res<WorkDir> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = out_dir.join(format!(".morphite-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(dir.join("out")).map_err(err("Cannot write to the output folder"))?;
    Ok(WorkDir(dir))
}

/// Moves `from` into `dir` without replacing an existing file.
fn place(from: &Path, dir: &Path) -> Res<PathBuf> {
    let (stem, fmt) = formats::split_name(from);
    let name = from.file_name().unwrap().to_string_lossy().into_owned();
    let ext = if fmt.is_some() { &name[stem.len()..] } else { "" };
    for n in 0..10_000 {
        let target = dir.join(if n == 0 { name.clone() } else { format!("{stem} ({n}){ext}") });
        // `create_new` reserves the name, so two workers cannot pick the same one.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(_) => {
                return match std::fs::rename(from, &target) {
                    Ok(()) => Ok(target),
                    Err(e) => {
                        let _ = std::fs::remove_file(&target);
                        Err(format!("Cannot save the result: {e}"))
                    }
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Cannot save the result: {e}")),
        }
    }
    Err("Too many files with the same name".into())
}

/// Converts one file.
fn convert(file: &Path, plan: &Plan, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    let settings = &plan.settings;
    let src = &std::path::absolute(file).map_err(err("Bad path"))?;
    if !src.is_file() {
        return Err("File not found".into());
    }
    let (mut stem, from) = formats::split_name(src);
    let from = from.ok_or("Unknown file type")?;
    let (to, mut options) = (plan.to.unwrap_or(from), plan.options);
    let before = src.metadata().map_or(0, |m| m.len());
    let kept = |note: String| Ok(Outcome { files: vec![], note: Some(note) });
    if plan.to.is_some() {
        if !formats::can_convert(from, to, &engines_for(settings)) {
            return Err(format!("{} cannot become {}", from.name, to.name));
        }
    } else {
        if !formats::can_shrink(from, &engines_for(settings)) {
            return Err(format!("{} files cannot get smaller in their own format", from.name));
        }
        let limit = options.limit_bytes();
        if limit > 0 && before <= limit && options.side == 0 && options.fps == 0 {
            return kept(format!("Already under {}", options.limit_text()));
        }
        if from.family == Family::Audio {
            options.kbps = if limit > 0 { 0 } else { options::sound_rate(options.quality) };
        }
        if settings.on(crate::settings::Flag::Suffix) {
            stem += "-small";
        }
        // A method that keeps every pixel ignores the quality. A size limit always needs a lossy one.
        if limit == 0 && lossless_method(settings, from) {
            options.quality = 100;
        }
    }
    if let Some(name) = plan.names.get(file).and_then(|n| merge::clean_name(n, to)) {
        stem = name;
    }
    let options = &options;
    let out_dir = settings.out_dir.clone().unwrap_or_else(|| src.parent().unwrap_or(Path::new(".")).to_path_buf());
    let work = make_work_dir(&out_dir)?;
    let job = Job { src, from, to, stem, work: work.0.clone(), settings, options, cancel, progress };
    job.check()?;
    let note = if job.shrinks() && from.id == "jpg" && options.quality == 100 && options.side == 0 && lossless_method(settings, from) {
        image::optimize_jpeg(&job)?
    } else {
        let note = dispatch(&job)?;
        if job.shrinks() && from.id == "jpg" && limit_free(options) {
            image::thinner_jpeg(&job)?;
        }
        note
    };
    job.check()?;

    let mut made: Vec<PathBuf> = std::fs::read_dir(job.work.join("out"))
        .map_err(err("Cannot read the result"))?
        .filter_map(|e| Some(e.ok()?.path()))
        .collect();
    made.sort();
    if made.is_empty() || made.iter().any(|p| std::fs::metadata(p).map_or(true, |m| m.len() == 0)) {
        return Err("The converter wrote no data".into());
    }
    if job.shrinks() && made.iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum::<u64>() >= before {
        return kept("Already small".into());
    }
    let files = made.iter().map(|p| place(p, &out_dir)).collect::<Res<Vec<_>>>()?;
    Ok(Outcome { files, note })
}

/// True if the picture keeps its size in pixels and may have any size in bytes.
fn limit_free(options: &Options) -> bool {
    options.side == 0 && options.limit_bytes() == 0
}

/// The quality or the bit rate that a size limit led to, read from the note of a result, such as "62" or "2.1 Mbps".
pub fn reached(note: &str) -> Option<String> {
    if let Some(rest) = note.strip_prefix("Quality ") {
        return Some(rest.split('.').next()?.to_string());
    }
    // Below quality 10 the bit rate goes down instead.
    note.contains("video at ").then(|| "below 10".to_string())
}

/// True if Compress keeps every pixel of this format.
pub fn lossless_method(settings: &Settings, from: Fmt) -> bool {
    let num = match from.id {
        "jpg" => Num::JpgMethod,
        "png" => Num::PngMethod,
        "webp" => Num::WebpMethod,
        _ => return false,
    };
    settings.num(num) == 1
}

fn dispatch(job: &Job) -> Res<Option<String>> {
    use Family::*;
    let e = engines_for(job.settings);
    match (job.from.family, job.to.family) {
        (Image, Image | Pdf | Video) => image::convert(job),
        (Pdf, Image) => pdf::render_pages(job, job.src),
        (Pdf, Word) => {
            // Word refuses a file that was open during a crash or a cancel. A new name avoids that.
            let copy = job.temp("source.pdf");
            std::fs::copy(job.src, &copy).map_err(err("Cannot open the file"))?;
            document(job, &copy, &job.out())
        }
        (Word | Markdown | Slides | Sheet, Pdf) => {
            let note = to_pdf(job, &job.out())?;
            pool(job.settings).install(|| pdf::tighten(&job.out()));
            Ok(note)
        }
        (Word | Markdown | Slides, Image) => {
            let pdf = job.temp("pages.pdf");
            to_pdf(job, &pdf)?;
            pdf::render_pages(job, &pdf)
        }
        (Markdown, Word) if job.to.id == "html" => web::markdown_file(job, &job.out(), false),
        (Markdown, Word) => {
            let html = job.temp("page.html");
            web::markdown_file(job, &html, true)?;
            document(job, &html, &job.out())
        }
        (Word, Word) => {
            if job.from.id == "html" {
                let html = job.temp("page.html");
                web::offline_copy(job, &html)?;
                document(job, &html, &job.out())
            } else {
                document(job, job.src, &job.out())
            }
        }
        (Sheet, Sheet) if e.excel => office::excel(job, &job.out()),
        (Slides, Slides) if e.powerpoint => office::powerpoint(job, &job.out()),
        (Sheet, Sheet) | (Slides, Slides) => office::libreoffice(job, job.src, &job.out()),
        (Sheet, Table) => {
            let sheets = if e.excel { office::excel_to_csv(job)? } else { office::libreoffice_to_csv(job)? };
            for (name, csv) in &sheets {
                let out = if sheets.len() == 1 { job.out() } else { job.out_part(name) };
                data::convert(|| pool(job.settings), csv, "csv", job.to.id, &out)?;
            }
            Ok((sheets.len() > 1).then(|| format!("{} sheets, one file each", sheets.len())))
        }
        (Table, Table | Sheet) => data::convert(|| pool(job.settings), job.src, job.from.id, job.to.id, &job.out()).map(|_| None),
        (Archive, Archive) => archive::convert(job),
        (Video, _) | (Audio, _) | (Subtitle, _) => media::convert(job),
        _ => Err(format!("{} cannot become {}", job.from.name, job.to.name)),
    }
}

/// Starts LibreOffice in the background if one of these files needs it. Without a target, they become a PDF.
pub fn warm_office(files: &[PathBuf], to: Option<Fmt>, settings: &Settings) {
    let e = engines_for(settings);
    let pdf = to.is_none_or(|t| t.family == Family::Pdf);
    let needs = |file: &PathBuf| match formats::detect(file) {
        Some(f) if matches!(f.id, "md" | "html" | "txt") => !e.word && to.is_none_or(|t| t.family == Family::Word) && !(pdf && e.edge),
        Some(f) => match f.family {
            Family::Word => !e.word,
            Family::Sheet => !e.excel,
            Family::Slides => !e.powerpoint,
            Family::Pdf => !e.word && to.is_some_and(|t| t.family == Family::Word),
            _ => false,
        },
        None => false,
    };
    if e.libreoffice && files.iter().any(needs) {
        office::warm();
    }
}

pub fn close_office() {
    office::close();
}

/// Converts a text document with the program that the user chose.
fn document(job: &Job, src: &Path, out: &Path) -> Res<Option<String>> {
    if engines_for(job.settings).word { office::word(job, src, out) } else { office::libreoffice(job, src, out) }
}

fn to_pdf(job: &Job, out: &Path) -> Res<Option<String>> {
    let e = engines_for(job.settings);
    match job.from.family {
        Family::Markdown | Family::Word if matches!(job.from.id, "md" | "html" | "txt") && e.edge => {
            web::print_pdf(job, out)
        }
        Family::Markdown => {
            let html = job.temp("page.html");
            web::markdown_file(job, &html, true)?;
            document(job, &html, out)
        }
        Family::Word if e.word => office::word(job, job.src, out),
        Family::Slides if e.powerpoint => office::powerpoint(job, out),
        Family::Sheet if e.excel => office::excel(job, out),
        _ => office::libreoffice(job, job.src, out),
    }
}

pub use image::backdrop;

pub enum Event {
    /// Progress of the whole batch, 0 to 1.
    Progress(f32),
    Done(usize, Res<Outcome>),
}

/// Converts all files. Images run in parallel. FFmpeg already uses all threads, so other files run one by one.
pub fn run_batch(
    files: &[PathBuf],
    plan: &Plan,
    cancel: &AtomicBool,
    on_event: &(dyn Fn(Event) + Sync),
) {
    let count = files.len();
    let parallel = files.iter().all(|f| {
        formats::detect(f).is_some_and(|f| {
            (f.family == Family::Image || f.family == Family::Table) && plan.to.unwrap_or(f).id != "avif"
        })
    });
    // Decoded photos are large, so the cap also limits memory. A small PNG is packed on one thread, so more of them fit
    // at one time: up to 20 that hold `ROOM` pixels together. Large ones count for 1 part in 8.
    let most = if plan.to.is_some_and(|to| to.id == "png") { 20 } else { 8 };
    const ROOM: usize = 60_000_000;
    let used = (Mutex::new(0), std::sync::Condvar::new());
    let weight = |i: usize| image::pixels(&files[i]).map_or(ROOM / 8, |n| n.clamp(ROOM / 20, ROOM / 8));
    let workers = if parallel { threads(&plan.settings).min(count).clamp(1, most) } else { 1 };
    let next = AtomicUsize::new(0);
    let shares = Mutex::new(vec![0f32; count]);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                process::enter_worker_thread();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        break;
                    }
                    let own = if workers > 8 { weight(i) } else { 0 };
                    *used.1.wait_while(used.0.lock().unwrap(), |n| *n + own > ROOM).unwrap() += own;
                    let report = |p: f32| {
                        let total = {
                            let mut s = shares.lock().unwrap();
                            s[i] = p.clamp(0.0, 1.0);
                            s.iter().sum::<f32>() / s.len() as f32
                        };
                        on_event(Event::Progress(total));
                    };
                    // A bug in a decoder must not take the window down.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        convert(&files[i], plan, cancel, &report)
                    }))
                    .unwrap_or_else(|_| Err("The file is damaged or not supported".into()));
                    *used.0.lock().unwrap() -= own;
                    used.1.notify_all();
                    report(1.0);
                    on_event(Event::Done(i, result));
                }
                office::shutdown();
            });
        }
    });
    end_pools();
}
