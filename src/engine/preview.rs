//! What the window shows about a file before it is converted: pictures, facts and the expected size.

use super::options::{Options, Tool};
use super::{Job, Plan, Res, convert, image, make_work_dir, media, pages};
use crate::formats::{Cat, Family, Fmt, detect};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// A picture for the window, as 0xAARRGGBB with the colors multiplied by alpha.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<u32>,
}

/// Reads a small copy of a picture, a video frame, a PDF page or a cover. `place` is a second or a page.
pub fn picture(path: &Path, limit: u32, place: f64) -> Option<Pixels> {
    let img = image::look(path, limit, place)?.into_rgba8();
    let (w, h) = img.dimensions();
    let pixels = img.pixels().map(|p| {
        let a = p[3] as u32;
        let c = |v: u8| (v as u32 * a + 127) / 255;
        a << 24 | c(p[0]) << 16 | c(p[1]) << 8 | c(p[2])
    });
    Some(Pixels { w, h, pixels: pixels.collect() })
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
    /// The length of video and audio.
    pub seconds: f64,
    /// The number of pages of a PDF.
    pub pages: u32,
    pub rows: Vec<(&'static str, String)>,
    /// Personal details such as the location.
    pub meta: Vec<String>,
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
    let size = |w: u32, h: u32| ("Resolution", format!("{w} x {h}"));
    match format.cat {
        Cat::Image => {
            if let Some((w, h, bits, exif)) = image::header(path) {
                f.ratio = w as f32 / h.max(1) as f32;
                f.rows.push(size(w, h));
                if bits > 0 {
                    f.rows.push(("Color", format!("{bits} bits per channel")));
                }
                f.meta = exif.map(|e| read_exif(&e)).unwrap_or_default();
            }
        }
        Cat::Video | Cat::Audio => {
            if let Some(m) = media::facts(path) {
                f.seconds = m.seconds;
                if let Some((w, h)) = m.size {
                    f.ratio = w as f32 / h.max(1) as f32;
                    f.rows.push(size(w, h));
                }
                f.rows.push(("Length", clock(m.seconds)));
                f.rows.extend(m.rows);
                f.meta = m.meta;
            }
        }
        _ if format.family == Family::Pdf => {
            if let Some((pages, (w, h), meta)) = pages::facts(path) {
                f.ratio = w / h.max(1.0);
                f.pages = pages;
                f.rows.push(("Pages", pages.to_string()));
                f.rows.push(("Page size", format!("{w:.0} x {h:.0} mm")));
                f.meta = meta;
            }
        }
        _ => {}
    }
    f
}

/// Reads the personal details from an EXIF block.
fn read_exif(data: &[u8]) -> Vec<String> {
    let mut found = vec![];
    // JPEG files put this name in front of the block.
    let data = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
    let big = data.starts_with(b"MM");
    let short = |at: usize| -> Option<usize> {
        let b: [u8; 2] = data.get(at..at + 2)?.try_into().ok()?;
        Some(if big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) } as usize)
    };
    let long = |at: usize| -> Option<usize> {
        let b: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
        Some(if big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) } as usize)
    };
    // The place of a value in the directory at `dir`, with its number of parts.
    let entry = |dir: usize, tag: usize| -> Option<(usize, usize)> {
        let count = short(dir)?;
        (0..count).map(|i| dir + 2 + i * 12).find(|at| short(*at) == Some(tag)).and_then(|at| Some((at + 8, long(at + 4)?)))
    };
    let words = |dir: usize, tag: usize| -> Option<String> {
        let (at, count) = entry(dir, tag)?;
        let at = if count > 4 { long(at)? } else { at };
        let text = String::from_utf8_lossy(data.get(at..at.checked_add(count)?)?).trim_matches(['\0', ' ']).to_string();
        (!text.is_empty()).then_some(text)
    };
    let Some(main) = long(4) else { return found };
    let inner = |tag| entry(main, tag).and_then(|(at, _)| long(at));

    if let Some(gps) = inner(0x8825) {
        let degrees = |tag: usize, side: usize| -> Option<f64> {
            let at = long(entry(gps, tag)?.0)?;
            let part = |i: usize| Some(long(at + i * 8)? as f64 / long(at + i * 8 + 4)?.max(1) as f64);
            let value = part(0)? + part(1)? / 60.0 + part(2)? / 3600.0;
            Some(if matches!(words(gps, side)?.as_str(), "S" | "W") { -value } else { value })
        };
        if let (Some(a), Some(b)) = (degrees(2, 1), degrees(4, 3)) {
            found.push(format!("Location: {a:.4}, {b:.4}"));
        }
    }
    if let Some(camera) = words(main, 0x110).or_else(|| words(main, 0x10F)) {
        found.push(format!("Camera: {camera}"));
    }
    if let Some(date) = inner(0x8769).and_then(|dir| words(dir, 0x9003)).or_else(|| words(main, 0x132)) {
        // EXIF writes the day as 2024:05:31.
        found.push(format!("Date: {}", date.replacen(':', "-", 2)));
    }
    found.extend(words(main, 0x13B).map(|a| format!("Author: {a}")));
    found.extend(words(main, 0x131).map(|a| format!("Program: {a}")));
    found
}

/// The expected result of a conversion.
pub struct Guess {
    pub bytes: u64,
    /// The first file as it will look, for images.
    pub after: Option<Pixels>,
}

/// Converts a few samples in the temporary folder and computes the size of the whole result from them.
/// The first file is always a sample. Returns nothing if the size cannot be known.
pub fn guess(files: &[PathBuf], plan: &Plan, look: u32, cancel: &AtomicBool) -> Option<Guess> {
    let sizes: Vec<u64> = files.iter().map(|f| f.metadata().map_or(0, |m| m.len())).collect();
    let all: u64 = sizes.iter().sum();
    let from = files.first().and_then(|f| detect(f))?;
    let plain = plan.options == Options::default();
    match plan.tool {
        Some(Tool::Merge) => return Some(Guess { bytes: all, after: None }),
        Some(Tool::Split) => {
            let pages = media_or_pages(files.first()?, from)?;
            let part = plan.options.range.map_or(1.0, |(a, b)| ((b - a + 1.0) / pages).clamp(0.0, 1.0));
            return Some(Guess { bytes: (all as f64 * part) as u64, after: None });
        }
        Some(Tool::Join) if plain => return Some(Guess { bytes: all, after: None }),
        _ => {}
    }
    // Large batches are estimated from three files.
    let step = files.len().div_ceil(3).max(1);
    let (mut seen, mut made, mut after) = (0u64, 0f64, None);
    for (i, file) in files.iter().enumerate().step_by(step) {
        let (bytes, picture) = sample(file, plan, if i == 0 { look } else { 0 }, cancel)?;
        seen += sizes[i];
        made += bytes;
        after = after.or(picture);
    }
    let mut bytes = made * all as f64 / seen.max(1) as f64;
    let limit = plan.options.limit_bytes() as f64;
    if limit > 0.0 {
        bytes = bytes.min(limit * if plan.tool == Some(Tool::Join) { 1.0 } else { files.len() as f64 });
    }
    Some(Guess { bytes: bytes as u64, after })
}

fn media_or_pages(file: &Path, from: Fmt) -> Option<f64> {
    if from.family == Family::Pdf { pages::facts(file).map(|f| f.0 as f64) } else { media::length(file) }
}

/// The size of one converted file, and how it looks.
fn sample(file: &Path, plan: &Plan, look: u32, cancel: &AtomicBool) -> Option<(f64, Option<Pixels>)> {
    let from = detect(file)?;
    let size = file.metadata().ok()?.len() as f64;
    if from == plan.to && plan.tool.is_none() {
        return Some((0.0, None));
    }
    let work = make_work_dir(&std::env::temp_dir()).ok()?;
    let mut plan = plan.clone();
    plan.settings.out_dir = Some(work.0.clone());
    if plan.tool == Some(Tool::Join) {
        plan.tool = None;
        if from == plan.to {
            // Joining encodes a video to its own format, which a conversion never does.
            plan.to = crate::formats::by_name(if from.id == "mp4" { "mov" } else { "mp4" })?;
        }
    }
    let one = [file.to_path_buf()];
    let run = |plan: &Plan| -> Option<(f64, Vec<PathBuf>)> {
        let made = convert(&one, plan, cancel, &|_| {}).ok()?.files;
        Some((made.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len() as f64).sum(), made))
    };
    match (from.family, plan.to.family) {
        (Family::Image, Family::Image | Family::Pdf | Family::Video) | (Family::Table, _) => {
            let (bytes, made) = run(&plan)?;
            let after = made.first().filter(|_| look > 0 && plan.to.family == Family::Image);
            Some((bytes, after.and_then(|f| picture(f, look, 0.0))))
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
                    to: plan.to,
                    stem: String::new(),
                    work: work.0.clone(),
                    settings: &plan.settings,
                    options: &options,
                    cancel,
                    progress: &nothing,
                };
                Ok(media::copies(&job))
            };
            if job_copies().unwrap_or(false) {
                return Some((size * seconds / length, None));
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
            Some((bytes / 4.0 * seconds, None))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_location_from_exif() {
        // Little endian: one directory with the camera and the GPS directory.
        let mut d = b"II*\0\x08\0\0\0".to_vec();
        let entry = |d: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: [u8; 4]| {
            d.extend(tag.to_le_bytes());
            d.extend(kind.to_le_bytes());
            d.extend(count.to_le_bytes());
            d.extend(value);
        };
        d.extend(2u16.to_le_bytes());
        entry(&mut d, 0x110, 2, 4, *b"X10\0");
        entry(&mut d, 0x8825, 4, 1, 38u32.to_le_bytes());
        d.extend([0; 4]);
        assert_eq!(d.len(), 38);
        d.extend(4u16.to_le_bytes());
        entry(&mut d, 1, 2, 2, *b"N\0\0\0");
        entry(&mut d, 2, 5, 3, 92u32.to_le_bytes());
        entry(&mut d, 3, 2, 2, *b"W\0\0\0");
        entry(&mut d, 4, 5, 3, 116u32.to_le_bytes());
        d.extend([0; 4]);
        for (a, b) in [(41, 1), (30, 1), (0, 1), (2, 1), (15, 1), (0, 1)] {
            d.extend(u32::to_le_bytes(a));
            d.extend(u32::to_le_bytes(b));
        }
        assert_eq!(read_exif(&d), ["Location: 41.5000, -2.2500", "Camera: X10"]);
        // Broken data must not panic.
        for n in 0..d.len() {
            read_exif(&d[..n]);
        }
    }

    #[test]
    fn clocks_are_short() {
        assert_eq!((clock(75.2), clock(3661.0)), ("1:15".into(), "1:01:01".into()));
    }
}
