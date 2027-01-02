//! What the window shows about a file before it is converted: pictures, facts and the expected size.

use super::{Job, Plan, Res, convert, image, make_work_dir, media, meta, pdf};
use crate::formats::{Cat, Family, Fmt, detect};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A picture for the window, as 0xAARRGGBB with the colors multiplied by alpha.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    /// The window keeps them until it has drawn them.
    pub pixels: Arc<Vec<u32>>,
}

/// Reads a small copy of a picture, a video frame, a PDF page or a cover. `place` is a second or a page.
pub fn picture(path: &Path, limit: u32, place: f64) -> Option<Pixels> {
    image::look(path, limit, place).map(pixels)
}

pub fn pixels(img: ::image::DynamicImage) -> Pixels {
    let img = img.into_rgba8();
    let (w, h) = img.dimensions();
    let pixels = img.pixels().map(|p| {
        let a = p[3] as u32;
        let c = |v: u8| (v as u32 * a + 127) / 255;
        a << 24 | c(p[0]) << 16 | c(p[1]) << 8 | c(p[2])
    });
    Pixels { w, h, pixels: Arc::new(pixels.collect()) }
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
pub struct Guess {
    pub bytes: u64,
    /// The first file as it will look, for images.
    pub after: Option<Pixels>,
    /// What happens to the first video or sound file: "Copied" or "Encoded again".
    pub how: Option<String>,
    /// The expected size of the first file alone.
    pub first: u64,
    /// The quality that a size limit leads to for the first file, such as "62".
    pub reached: Option<String>,
}

/// Converts a few samples in the temporary folder and computes the size of the whole result from them.
/// The first file is always a sample. Returns nothing if the size cannot be known.
pub fn guess(files: &[PathBuf], plan: &Plan, look: u32, cancel: &AtomicBool) -> Option<Guess> {
    let sizes: Vec<u64> = files.iter().map(|f| f.metadata().map_or(0, |m| m.len())).collect();
    let all: u64 = sizes.iter().sum();
    // Large batches are estimated from three files.
    let step = files.len().div_ceil(3).max(1);
    let (mut seen, mut made, mut after, mut how, mut first, mut reached) = (0u64, 0f64, None, None, 0u64, None);
    for (i, file) in files.iter().enumerate().step_by(step) {
        let mut note = None;
        let (bytes, picture) = sample(file, plan, if i == 0 { look } else { 0 }, cancel, &mut how, &mut note)?;
        if i == 0 {
            reached = note.as_deref().and_then(super::reached);
        }
        seen += sizes[i];
        made += bytes;
        if i == 0 {
            let limit = plan.options.limit_bytes();
            first = if limit > 0 { (bytes as u64).min(limit) } else { bytes as u64 };
        }
        after = after.or(picture);
    }
    let mut bytes = made * all as f64 / seen.max(1) as f64;
    let limit = plan.options.limit_bytes() as f64;
    // The size of a PDF counts all its pages, and the limit is for each page.
    if limit > 0.0 && detect(&files[0]).is_some_and(|f| f.family != Family::Pdf) {
        bytes = bytes.min(limit * files.len() as f64);
    }
    Some(Guess { bytes: bytes as u64, after, how, first, reached })
}

/// The first frame of a video part as it will look. The options hold the part, a second or so.
pub fn video_frame(file: &Path, plan: &Plan, look: u32, cancel: &AtomicBool) -> Option<Guess> {
    let work = make_work_dir(&std::env::temp_dir()).ok()?;
    let mut plan = plan.clone();
    plan.settings.out_dir = Some(work.0.clone());
    let made = convert(file, &plan, cancel, &|_| {}).ok()?.files;
    let after = picture(made.first()?, look, 0.0);
    Some(Guess { bytes: 0, after, how: None, first: 0, reached: None })
}

fn media_or_pages(file: &Path, from: Fmt) -> Option<f64> {
    if from.family == Family::Pdf { pdf::size(file).map(|f| f.0 as f64) } else { media::length(file) }
}

fn sample(file: &Path, plan: &Plan, look: u32, cancel: &AtomicBool, how: &mut Option<String>, last: &mut Option<String>) -> Option<(f64, Option<Pixels>)> {
    let made = sample_here(file, plan, look, cancel, how, last);
    super::end_pools();
    made
}

/// The size of one converted file, and how it looks. Sets `how` once, for video and sound, and `last` to the note.
fn sample_here(
    file: &Path,
    plan: &Plan,
    look: u32,
    cancel: &AtomicBool,
    how: &mut Option<String>,
    last: &mut Option<String>,
) -> Option<(f64, Option<Pixels>)> {
    let from = detect(file)?;
    let size = file.metadata().ok()?.len() as f64;
    if plan.to == Some(from) {
        return Some((0.0, None));
    }
    let to = plan.to.unwrap_or(from);
    let work = make_work_dir(&std::env::temp_dir()).ok()?;
    let mut plan = plan.clone();
    plan.settings.out_dir = Some(work.0.clone());
    let mut run = |plan: &Plan| -> Option<(f64, Vec<PathBuf>)> {
        let super::Outcome { files: made, note } = convert(file, plan, cancel, &|_| {}).ok()?;
        last.clone_from(&note);
        if made.is_empty() {
            return Some((size, made));
        }
        if how.is_none() {
            *how = note.and_then(|n| match to.family {
                _ if n.contains("no quality loss") => Some("Copied".into()),
                Family::Video => Some("Encoded again".into()),
                _ => None,
            });
        }
        Some((made.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len() as f64).sum(), made))
    };
    match (from.family, to.family) {
        (Family::Image, Family::Image | Family::Pdf | Family::Video) | (Family::Table, _) => {
            let (bytes, made) = run(&plan)?;
            // A file that cannot get smaller stays as it is.
            let after = made.first().map_or(file, PathBuf::as_path);
            let shown = look > 0 && to.family == Family::Image;
            Some((bytes, shown.then(|| picture(after, look, 0.0)).flatten()))
        }
        (Family::Pdf, Family::Image) => {
            let pages = media_or_pages(file, from)?;
            let (first, last) = plan.options.range.unwrap_or((1.0, pages));
            let end = last.min(first + 1.0);
            plan.options.range = Some((first, end));
            let (bytes, _) = run(&plan)?;
            Some((bytes * (last - first + 1.0) / (end - first + 1.0), None))
        }
        (Family::Video | Family::Audio, _) => {
            let length = media::length(file).filter(|s| *s > 0.0)?;
            let (start, end) = plan.options.range.unwrap_or((0.0, length));
            let seconds = (end.min(length) - start).max(0.1);
            let job_copies = || -> Res<bool> {
                let (nothing, options) = (|_| {}, plan.options);
                let job = Job {
                    src: file,
                    from,
                    to,
                    stem: String::new(),
                    work: work.0.clone(),
                    settings: &plan.settings,
                    options: &options,
                    cancel,
                    progress: &nothing,
                };
                Ok(media::copies(&job))
            };
            // A size limit picks a quality, found from pieces of the video.
            if plan.options.limit_bytes() > 0 {
                let (nothing, options) = (|_| {}, plan.options);
                let job = Job {
                    src: file,
                    from,
                    to,
                    stem: String::new(),
                    work: work.0.clone(),
                    settings: &plan.settings,
                    options: &options,
                    cancel,
                    progress: &nothing,
                };
                let limit = plan.options.limit_bytes() as f64;
                return match media::quality_for_limit(&job).ok()? {
                    Some((q, bytes)) => {
                        *last = Some(format!("Quality {q}"));
                        Some((bytes.min(limit), None))
                    }
                    None => {
                        *last = Some("video at".into());
                        Some((limit, None))
                    }
                };
            }
            if job_copies().unwrap_or(false) {
                how.get_or_insert("Copied".into());
                return Some((size * seconds / length, None));
            }
            if plan.to.is_none() && plan.options.goal > 0 {
                return Some((size.min(plan.options.limit_bytes() as f64), None));
            }
            // The limit is applied to the total later.
            plan.options.limit = 0;
            if seconds <= 8.0 {
                return Some((run(&plan)?.0, None));
            }
            let mut bytes = 0.0;
            for place in [0.2, 0.7] {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let at = start + seconds * place;
                plan.options.range = Some((at, at + 2.0));
                bytes += run(&plan)?.0;
            }
            let bytes = bytes / 4.0 * seconds;
            Some((if plan.to.is_none() { bytes.min(size) } else { bytes }, None))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_are_short() {
        assert_eq!((clock(75.2), clock(3661.0)), ("1:15".into(), "1:01:01".into()));
    }
}
