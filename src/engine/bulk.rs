//! Bulk edit: the same changes for many files. It turns, crops, resizes and marks pictures and videos, and it names all kinds of files.

use super::ink::{self, Ink, Kind};
use super::{Edits, Job, Outcome, Plan, Res, dispatch, engines_for, err, image, jpegopt, make_work_dir, media, place};
use crate::formats::{self, Family, Fmt, by_name, split_name};
use crate::settings::{Flag, Num, Settings, Text};
use ::image::imageops::FilterType::Lanczos3;
use ::image::{DynamicImage, ImageBuffer, Pixel, Primitive, Rgba, RgbaImage};
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// The largest side of a new picture.
const MOST: u32 = 30_000;

/// True if the options have a watermark to draw.
pub fn marks(s: &Settings) -> bool {
    match s.num(Num::BulkMark) {
        1 => !s.text(Text::Mark).trim().is_empty(),
        2 => !s.text(Text::Logo).is_empty(),
        _ => false,
    }
}

/// True if a step changes the pixels.
pub fn changes_picture(s: &Settings) -> bool {
    let steps = [Num::BulkTurn, Num::BulkMirror, Num::BulkShape, Num::BulkTrim, Num::BulkSizeBy];
    steps.iter().any(|n| s.num(*n) > 0) || marks(s)
}

/// True if the options give new names.
pub fn changes_names(s: &Settings) -> bool {
    !s.text(Text::Name).trim().is_empty() || !s.text(Text::Find).is_empty() || s.num(Num::BulkCase) > 0
}

/// True if there is something to do.
pub fn active(s: &Settings) -> bool {
    if s.on(Flag::BulkRename) {
        return changes_names(s);
    }
    changes_picture(s) || changes_names(s) || s.num(Num::BulkFormat) > 0 || s.on(Flag::Strip)
}

/// The format of the new file, or nothing if Bulk edit cannot change this kind of file and only copies it.
pub fn target(from: Fmt, s: &Settings) -> Option<Fmt> {
    let e = engines_for(s);
    match from.family {
        Family::Image => {
            let chosen = [None, Some("jpg"), Some("png"), Some("webp"), Some("avif")][s.num(Num::BulkFormat) as usize];
            let to = match chosen {
                Some("avif") if !e.ffmpeg => "png",
                Some(id) => id,
                None if from.writable && (e.ffmpeg || from.id != "avif") => from.id,
                // A photo becomes a photo. A drawing keeps its clear background.
                None if matches!(from.id, "heic" | "raw") => "jpg",
                None => "png",
            };
            by_name(to)
        }
        Family::Video if e.ffmpeg => if from.writable { Some(from) } else { by_name("mp4") },
        _ => None,
    }
}

// Sizes

/// The part of a picture that stays: left, top, width and height.
pub fn crop((w, h): (u32, u32), s: &Settings) -> (u32, u32, u32, u32) {
    let cut = s.num(Num::BulkTrim) as f64 / 100.0;
    let edge = |v: u32| ((v as f64 * cut).round() as u32).min((v - 1) / 2);
    let (left, top) = (edge(w), edge(h));
    let (w, h) = (w - left * 2, h - top * 2);
    let Some(ratio) = media::shape_ratio(s.num(Num::BulkShape)) else { return (left, top, w, h) };
    let side = |v: f64, most: u32| (v.round() as u32).clamp(1, most);
    let (nw, nh) = if w as f64 > h as f64 * ratio { (side(h as f64 * ratio, w), h) } else { (w, side(w as f64 / ratio, h)) };
    let keep = s.num(Num::BulkKeep) as u32;
    (left + (w - nw) * (keep % 3) / 2, top + (h - nh) * (keep / 3) / 2, nw, nh)
}

/// The size after the size option.
pub fn resized((w, h): (u32, u32), s: &Settings) -> (u32, u32) {
    let size = s.num(Num::BulkSize) as f64;
    let factor = match s.num(Num::BulkSizeBy) {
        1 => size / w.max(h) as f64,
        2 => size / w as f64,
        3 => size / h as f64,
        // The user asked for this much, so it can enlarge.
        4 => s.part(Num::BulkPercent) as f64,
        _ => return (w, h),
    };
    if factor > 1.0 && s.num(Num::BulkSizeBy) != 4 && !s.on(Flag::BulkGrow) {
        return (w, h);
    }
    let factor = factor.min(MOST as f64 / w.max(h) as f64);
    let side = |v: u32| ((v as f64 * factor).round() as u32).max(1);
    (side(w), side(h))
}

/// The size of a new picture for one of `w` x `h` pixels.
pub fn new_size((w, h): (u32, u32), s: &Settings) -> (u32, u32) {
    let (w, h) = if s.num(Num::BulkTurn) % 2 == 1 { (h, w) } else { (w, h) };
    let (_, _, w, h) = crop((w, h), s);
    resized((w, h), s)
}

// The watermark

/// The picture of the watermark, kept for the next file.
fn logo(path: &Path) -> Res<Arc<RgbaImage>> {
    type Kept = (PathBuf, Option<std::time::SystemTime>, Arc<RgbaImage>);
    static LAST: Mutex<Option<Kept>> = Mutex::new(None);
    let time = path.metadata().and_then(|m| m.modified()).ok();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, img)) = last.as_ref().filter(|l| l.0 == path && l.1 == time) {
        return Ok(img.clone());
    }
    let img = image::look(path, 4000, 0.0).ok_or("Cannot read the picture of the watermark")?;
    let img = Arc::new(img.into_rgba8());
    *last = Some((path.into(), time, img.clone()));
    Ok(img)
}

/// The size of a rectangle around a turned one.
fn around((w, h): (f64, f64), angle: f64) -> (f64, f64) {
    let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
    (w * cos + h * sin, w * sin + h * cos)
}

/// One watermark for a picture of this size.
fn stamp((w, h): (u32, u32), s: &Settings) -> Res<RgbaImage> {
    let angle = (s.num(Num::BulkMarkAngle) as f64).to_radians();
    let wide = w as f64 * s.part(Num::BulkMarkSize) as f64;
    let alpha = s.part(Num::BulkMarkAlpha);
    // It never gets larger than the picture.
    let fit = |mw: f64, mh: f64| {
        let k = wide / mw.max(1e-6);
        let (aw, ah) = around((mw * k, mh * k), angle);
        k * (w as f64 / aw.max(1.0)).min(h as f64 / ah.max(1.0)).min(1.0)
    };
    if s.num(Num::BulkMark) == 1 {
        let mut ink = Ink { kind: Kind::Text, size: 1.0, alpha, text: s.text(Text::Mark).trim().into(), color: s.paint(crate::settings::Paint::Mark), points: vec![(0.0, 0.0)], ..Default::default() };
        ink.look.bold = true;
        ink.write();
        let (tw, th) = (ink.letters.size.0 as f64, ink.letters.size.1 as f64);
        let k = fit(tw, th);
        let (sin, cos) = angle.sin_cos();
        let (bw, bh) = around((tw * k, th * k), angle);
        let size = ((bw.ceil() as u32).clamp(1, MOST), (bh.ceil() as u32).clamp(1, MOST));
        // The middle of the text goes to the middle of the picture.
        let (x, y) = (tw / 2.0, th / 2.0);
        let m = [k * cos, k * sin, -k * sin, k * cos, size.0 as f64 / 2.0 - k * (x * cos - y * sin), size.1 as f64 / 2.0 - k * (x * sin + y * cos)];
        let pixels = ink::raster(&[(&ink, 1.0)], m, size).map_err(|e| format!("Cannot draw the watermark: {e}"))?;
        return RgbaImage::from_raw(size.0, size.1, pixels).ok_or("The watermark is too large".into());
    }
    let from = logo(Path::new(s.text(Text::Logo)))?;
    let k = fit(from.width() as f64, from.height() as f64);
    let side = |v: u32| ((v as f64 * k).round() as u32).clamp(1, MOST);
    let mut img = ::image::imageops::resize(&*from, side(from.width()), side(from.height()), Lanczos3);
    for p in img.pixels_mut() {
        p[3] = (p[3] as f32 * alpha).round() as u8;
    }
    Ok(if angle == 0.0 { img } else { turned(&img, angle) })
}

/// Turns a picture around its middle. The new one is large enough for all of it.
fn turned(img: &RgbaImage, angle: f64) -> RgbaImage {
    let (w, h) = (img.width() as f64, img.height() as f64);
    let (bw, bh) = around((w, h), angle);
    let (sin, cos) = angle.sin_cos();
    let at = |x: i64, y: i64| {
        let inside = x >= 0 && y >= 0 && x < img.width() as i64 && y < img.height() as i64;
        if inside { img.get_pixel(x as u32, y as u32).0.map(f64::from) } else { [0.0; 4] }
    };
    RgbaImage::from_fn(bw.ceil().max(1.0) as u32, bh.ceil().max(1.0) as u32, |x, y| {
        let (dx, dy) = (x as f64 + 0.5 - bw.ceil() / 2.0, y as f64 + 0.5 - bh.ceil() / 2.0);
        let (sx, sy) = (dx * cos + dy * sin + w / 2.0 - 0.5, dy * cos - dx * sin + h / 2.0 - 0.5);
        let (x0, y0) = (sx.floor(), sy.floor());
        let (fx, fy) = (sx - x0, sy - y0);
        let mut sum = [0.0; 4];
        for (ox, oy, part) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
            let p = at(x0 as i64 + ox, y0 as i64 + oy);
            // Clear pixels have no color to mix in.
            for i in 0..3 {
                sum[i] += p[i] * p[3] * part;
            }
            sum[3] += p[3] * part;
        }
        let a = sum[3].max(1e-9);
        Rgba([(sum[0] / a).round() as u8, (sum[1] / a).round() as u8, (sum[2] / a).round() as u8, sum[3].round() as u8])
    })
}

/// The upper left corners of all copies of a watermark.
fn spots((w, h): (u32, u32), (sw, sh): (u32, u32), s: &Settings) -> Vec<(i64, i64)> {
    let edge = (w.min(h) as f64 * s.part(Num::BulkMarkEdge) as f64).round() as i64;
    let (w, h, sw, sh) = (w as i64, h as i64, sw as i64, sh as i64);
    if !s.on(Flag::BulkTile) {
        let spot = s.num(Num::BulkSpot) as i64;
        // A mark that nearly fills the picture stays inside it.
        let along = |room: i64, third: i64| {
            let edge = edge.min(room / 2).max(0);
            edge + (room - edge * 2) * third / 2
        };
        return vec![(along(w - sw, spot % 3), along(h - sh, spot / 3))];
    }
    let (across, down) = (sw + sw / 3 + edge, sh + (sh / 3).max(sw / 4) + edge);
    let (across, down) = (across.max(8), down.max(8));
    let mut all = vec![];
    // The middle one is in the middle of the picture. Every second line moves by half a step.
    let rows = h / down / 2 + 2;
    let columns = w / across / 2 + 2;
    for row in -rows..=rows {
        for column in -columns..=columns {
            let shift = if row % 2 == 0 { 0 } else { across / 2 };
            let (x, y) = ((w - sw) / 2 + column * across + shift, (h - sh) / 2 + row * down);
            if x + sw > 0 && y + sh > 0 && x < w && y < h {
                all.push((x, y));
            }
        }
    }
    all
}

/// Puts a watermark on a picture whose colors go up to `full`.
fn blend<T: Primitive + Into<f32>>(img: &mut ImageBuffer<Rgba<T>, Vec<T>>, mark: &RgbaImage, (x, y): (i64, i64), full: f32, number: fn(f32) -> T)
where
    Rgba<T>: Pixel<Subpixel = T>,
{
    let (w, h) = (img.width() as i64, img.height() as i64);
    for my in (-y).max(0)..(mark.height() as i64).min(h - y) {
        for mx in (-x).max(0)..(mark.width() as i64).min(w - x) {
            let m = mark.get_pixel(mx as u32, my as u32);
            if m[3] == 0 {
                continue;
            }
            let p = img.get_pixel_mut((x + mx) as u32, (y + my) as u32);
            let (over, under) = (m[3] as f32 / 255.0, p.0[3].into() / full);
            let all = over + under * (1.0 - over);
            for i in 0..3 {
                let old: f32 = p.0[i].into();
                let new = (m[i] as f32 / 255.0 * full * over + old * under * (1.0 - over)) / all;
                p.0[i] = number(new.round());
            }
            p.0[3] = number((all * full).round());
        }
    }
}

fn mark(img: DynamicImage, s: &Settings) -> Res<DynamicImage> {
    let size = (img.width(), img.height());
    let mark = stamp(size, s)?;
    let spots = spots(size, mark.dimensions(), s);
    // The colors of the watermark are not linear light.
    let img = image::match_light(img, false);
    let clear = img.color().has_alpha();
    if img.color().bytes_per_pixel() / img.color().channel_count() > 1 {
        let mut b = img.into_rgba16();
        spots.iter().for_each(|at| blend(&mut b, &mark, *at, 65535.0, |v| v as u16));
        let img = DynamicImage::ImageRgba16(b);
        return Ok(if clear { img } else { img.into_rgb16().into() });
    }
    let mut b = img.into_rgba8();
    spots.iter().for_each(|at| blend(&mut b, &mark, *at, 255.0, |v| v as u8));
    let img = DynamicImage::ImageRgba8(b);
    Ok(if clear { img } else { img.into_rgb8().into() })
}

// Pictures and videos

/// Does all steps on a picture. `real` is the size of the file, if `img` is a smaller copy of it.
fn all_steps(mut img: DynamicImage, real: Option<(u32, u32)>, s: &Settings) -> Res<DynamicImage> {
    img = match s.num(Num::BulkTurn) {
        1 => img.rotate90(),
        2 => img.rotate180(),
        3 => img.rotate270(),
        _ => img,
    };
    img = match s.num(Num::BulkMirror) {
        1 => img.fliph(),
        2 => img.flipv(),
        _ => img,
    };
    let (x, y, w, h) = crop((img.width(), img.height()), s);
    if (w, h) != (img.width(), img.height()) {
        img = img.crop_imm(x, y, w, h);
    }
    let size = match real {
        // The preview has no more pixels than the new file, and none that it would have to make up.
        Some(real) => {
            let new = new_size(real, s);
            if new.0 < w { new } else { (w, h) }
        }
        None => resized((w, h), s),
    };
    if size != (w, h) {
        img = img.resize_exact(size.0, size.1, Lanczos3);
    }
    if marks(s) { mark(img, s) } else { Ok(img) }
}

pub fn picture(pic: &mut image::Pic, s: &Settings) -> Res<()> {
    pic.img = all_steps(std::mem::take(&mut pic.img), None, s)?;
    // A watermark can bring color into a gray picture, and then its gray profile is wrong.
    if pic.img.color().has_color() && pic.icc.as_ref().is_some_and(|p| p.get(16..20) == Some(b"GRAY")) {
        pic.icc = None;
    }
    Ok(())
}

/// How the selected file will look. The picture of the file stays in memory, so that a slider gets an answer at once.
pub fn look(path: &Path, limit: u32, second: f64, s: &Settings) -> Option<DynamicImage> {
    type Kept = (PathBuf, f64, (u32, u32), DynamicImage);
    static LAST: Mutex<Option<Kept>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if !last.as_ref().is_some_and(|l| l.0 == path && l.1 == second) {
        let img = image::look(path, limit, second)?;
        let real = match formats::detect(path)?.family {
            Family::Video => media::facts(path).and_then(|f| f.size),
            _ => image::header(path).map(|h| (h.0, h.1)),
        };
        *last = Some((path.into(), second, real.unwrap_or((img.width(), img.height())), img));
    }
    let (_, _, real, img) = last.as_ref()?;
    let (real, img) = (*real, img.clone());
    drop(last);
    if s.on(Flag::BulkRename) { Some(img) } else { all_steps(img, Some(real), s).ok() }
}

/// The same steps as filters for FFmpeg. The watermark becomes a picture in the work folder.
fn filter(job: &Job, s: &Settings) -> Res<String> {
    if !changes_picture(s) {
        return Ok(String::new());
    }
    let mut size = media::facts(job.src).and_then(|f| f.size).ok_or("The file has no pictures")?;
    let video = job.to.family == Family::Video;
    let mut list: Vec<String> = match s.num(Num::BulkTurn) {
        1 => vec!["transpose=clock".into()],
        2 => vec!["hflip".into(), "vflip".into()],
        3 => vec!["transpose=cclock".into()],
        _ => vec![],
    };
    if s.num(Num::BulkTurn) % 2 == 1 {
        size = (size.1, size.0);
    }
    match s.num(Num::BulkMirror) {
        1 => list.push("hflip".into()),
        2 => list.push("vflip".into()),
        _ => {}
    }
    // Most videos store two pixels together, so their sides are even.
    let even = |v: u32| if video { (v / 2 * 2).max(2) } else { v };
    let (x, y, w, h) = crop(size, s);
    let cut = (even(w), even(h));
    if cut != size {
        list.push(format!("crop={}:{}:{x}:{y}", cut.0, cut.1));
    }
    let new = resized((w, h), s);
    let new = (even(new.0), even(new.1));
    if new != cut {
        list.push(format!("scale={}:{}:flags=lanczos,setsar=1", new.0, new.1));
    }
    if !marks(s) {
        return Ok(list.join(","));
    }
    let mark = stamp(new, s)?;
    let mut layer = RgbaImage::new(new.0, new.1);
    spots(new, mark.dimensions(), s).iter().for_each(|at| blend(&mut layer, &mark, *at, 255.0, |v| v as u8));
    layer.save(job.temp(MARK)).map_err(err("Cannot write the watermark"))?;
    if list.is_empty() {
        list.push("null".into());
    }
    let steps = list.join(",");
    Ok(if video {
        let (matrix, deep) = media::color_of(job.src, new.1);
        let (form, over) = if deep { ("yuva420p10le", "yuv420p10") } else { ("yuva420p", "yuv420") };
        format!("{steps}[steps];movie={MARK},scale=out_color_matrix={matrix}:out_range=tv,format={form}[mark];[steps][mark]overlay=format={over}")
    } else {
        format!("{steps},format=rgba[steps];movie={MARK},format=rgba[mark];[steps][mark]overlay=format=rgb,format=rgba")
    })
}

/// The file with the watermark. FFmpeg runs in the work folder, so the filter needs no path.
pub const MARK: &str = "mark.png";

/// Removes the metadata from a WebP file and leaves its pictures alone.
fn strip_webp(data: &[u8]) -> Option<Vec<u8>> {
    if data.get(..4)? != b"RIFF" || data.get(8..12)? != b"WEBP" {
        return None;
    }
    let mut new = data[..12].to_vec();
    let mut at = 12;
    while at + 8 <= data.len() {
        let length = u32::from_le_bytes(data[at + 4..at + 8].try_into().ok()?) as usize;
        let end = (at + 8 + length + length % 2).min(data.len());
        if !matches!(&data[at..at + 4], b"EXIF" | b"XMP ") {
            let from = new.len();
            new.extend_from_slice(&data[at..end]);
            if &data[at..at + 4] == b"VP8X" && length >= 10 {
                // The two bits say that Exif and XMP follow.
                new[from + 8] &= !0b1100;
            }
        }
        at = end;
    }
    let length = new.len() as u32 - 8;
    new[4..8].copy_from_slice(&length.to_le_bytes());
    Some(new)
}

/// Makes the new file for one file. `stem` is its new name without the ending.
pub fn edit(file: &Path, stem: &str, plan: &Plan, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    let s = &plan.settings;
    let src = &std::path::absolute(file).map_err(err("Bad path"))?;
    if !src.is_file() {
        return Err("File not found".into());
    }
    let (old, from) = split_name(src);
    let home = src.parent().unwrap_or(Path::new("."));
    let out_dir = s.out_dir.clone().unwrap_or_else(|| home.to_path_buf());
    let to = from.and_then(|f| target(f, s));
    let pixels = to.is_some() && (changes_picture(s) || to != from);
    let strip = to.is_some() && s.on(Flag::Strip);
    if !pixels && !strip && !changes_names(s) {
        return Ok(Outcome { files: vec![], note: Some("Only pictures and videos change".into()) });
    }
    let work = make_work_dir(&out_dir)?;
    // What a file without other changes becomes.
    let copy = |bytes: Option<Vec<u8>>| -> Res<Outcome> {
        let name = format!("{stem}{}", ending(src, &old));
        let new = work.0.join("out").join(name);
        match bytes {
            Some(bytes) => std::fs::write(&new, bytes),
            None => std::fs::copy(src, &new).map(|_| ()),
        }
        .map_err(err("Cannot write the new file"))?;
        Ok(Outcome { files: vec![place(&new, &out_dir)?], note: None })
    };
    let (Some(from), Some(to)) = (from, to) else { return copy(None) };
    let mut options = super::options::Options { quality: s.num(Num::BulkQuality) as u32, ..Default::default() };
    if !pixels {
        let bytes = || std::fs::read(src).map_err(err("Cannot open the file"));
        match from.id {
            _ if !strip => return copy(None),
            // These have no metadata.
            "gif" | "bmp" | "ico" | "tga" | "qoi" | "ppm" | "hdr" => return copy(None),
            "jpg" => if let Some(new) = jpegopt::optimize(&bytes()?, true) { return copy(Some(new)) },
            "webp" => if let Some(new) = strip_webp(&bytes()?) { return copy(Some(new)) },
            _ => {}
        }
        if from.family == Family::Video {
            // The streams stay as they are.
            options.quality = 100;
        }
    }
    let nothing = Edits::default();
    let mut job = Job { src, from, to, stem: stem.into(), work: work.0.clone(), settings: s, options: &options, edits: Some(&nothing), cancel, progress };
    job.check()?;
    let edits = Edits { filter: if from.family == Family::Video || image::moves(src) { filter(&job, s)? } else { String::new() } };
    job.edits = Some(&edits);
    let note = dispatch(&job)?;
    job.check()?;
    let mut made: Vec<PathBuf> = std::fs::read_dir(job.work.join("out")).map_err(err("Cannot read the result"))?.filter_map(|e| Some(e.ok()?.path())).collect();
    made.sort();
    if made.is_empty() || made.iter().any(|p| p.metadata().map_or(true, |m| m.len() == 0)) {
        return Err("The converter wrote no data".into());
    }
    Ok(Outcome { files: made.iter().map(|p| place(p, &out_dir)).collect::<Res<_>>()?, note })
}

// Names

/// The end of a file name with its dot, as the file has it.
fn ending(path: &Path, stem: &str) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.get(stem.len()..).unwrap_or_default().to_string()
}

/// The day of the last change, such as "2026-12-23".
fn day(path: &Path) -> String {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    let time = path.metadata().map_or(0, |m| m.last_write_time());
    let time = FILETIME { dwLowDateTime: time as u32, dwHighDateTime: (time >> 32) as u32 };
    let mut local = time;
    let _ = unsafe { FileTimeToLocalFileTime(&time, &mut local) };
    let ticks = (local.dwHighDateTime as u64) << 32 | local.dwLowDateTime as u64;
    date((ticks / 864_000_000_000) as i64)
}

/// A day as text, from the days since 1601.
fn date(days: i64) -> String {
    // Years from March to February have their leap day at the end.
    let days = days + 584_694;
    let era = days.div_euclid(146_097);
    let in_era = days.rem_euclid(146_097);
    let year = (in_era - in_era / 1460 + in_era / 36_524 - in_era / 146_096) / 365;
    let in_year = in_era - (365 * year + year / 4 - year / 100);
    let month = (5 * in_year + 2) / 153;
    let day = in_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    format!("{:04}-{month:02}-{day:02}", year + era * 400 + (month <= 2) as i64)
}

/// Without the letters that Windows does not allow in a name.
fn clean(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    name.trim().trim_end_matches(['.', ' ']).to_string()
}

/// The new name of one file without its ending. `number` already has its zeros.
fn new_stem(path: &Path, old: &str, number: &str, s: &Settings) -> String {
    let pattern = s.text(Text::Name).trim();
    let mut name = if pattern.is_empty() { old.to_string() } else {
        // In one pass, so that a file called "{date}" stays harmless.
        let mut name = String::new();
        let mut rest = pattern;
        while let Some(i) = rest.find('{') {
            name += &rest[..i];
            rest = &rest[i..];
            let words: [(&str, &dyn Fn() -> String); 3] = [("{name}", &|| old.into()), ("{number}", &|| number.into()), ("{date}", &|| day(path))];
            match words.iter().find(|w| rest.starts_with(w.0)) {
                Some((word, value)) => {
                    name += &value();
                    rest = &rest[word.len()..];
                }
                None => {
                    name.push('{');
                    rest = &rest[1..];
                }
            }
        }
        name + rest
    };
    let find = s.text(Text::Find);
    if !find.is_empty() {
        name = name.replace(find, s.text(Text::Replace));
    }
    name = match s.num(Num::BulkCase) {
        1 => name.to_lowercase(),
        2 => name.to_uppercase(),
        _ => name,
    };
    let name = clean(&name);
    if name.is_empty() { old.into() } else { name }
}

/// The new name of each file, without and with its ending. No name comes twice in a folder.
pub fn names(files: &[PathBuf], s: &Settings) -> Vec<(String, String)> {
    let rename = s.on(Flag::BulkRename);
    let first = s.num(Num::BulkFirst) as usize;
    let digits = (first + files.len().saturating_sub(1)).to_string().len();
    // The same file can be written with other slashes.
    let key = |p: &Path| std::path::absolute(p).unwrap_or(p.into()).to_string_lossy().to_lowercase();
    let own: HashSet<String> = files.iter().map(|f| key(f)).collect();
    let mut used = HashSet::new();
    files.iter().enumerate().map(|(i, file)| {
        let (old, from) = split_name(file);
        let home = file.parent().unwrap_or(Path::new("")).to_path_buf();
        let dir = if rename { home } else { s.out_dir.clone().unwrap_or(home) };
        let end = match from.and_then(|f| target(f, s).map(|t| (f, t))) {
            Some((f, t)) if !rename && (f != t || changes_picture(s)) => format!(".{}", t.exts[0]),
            _ => ending(file, &old),
        };
        let mut stem = new_stem(file, &old, &format!("{:0digits$}", first + i), s);
        if !rename && key(&dir.join(format!("{stem}{end}"))) == key(file) {
            stem += "-edited";
        }
        // Another file has this name already.
        let taken = |stem: &str| {
            let path = dir.join(format!("{stem}{end}"));
            used.contains(&key(&path)) || !own.contains(&key(&path)) && path.exists() || !rename && own.contains(&key(&path))
        };
        let mut free = stem.clone();
        for n in 1..10_000 {
            if !taken(&free) {
                break;
            }
            free = format!("{stem} ({n})");
        }
        used.insert(key(&dir.join(format!("{free}{end}"))));
        let name = format!("{free}{end}");
        (free, name)
    }).collect()
}

/// Gives a file another name in the same folder. It never replaces a file.
fn shift(from: &Path, to: &Path) -> Res<()> {
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::core::HSTRING;
    // `std::fs::rename` would replace a file that has the name.
    unsafe { MoveFileExW(&HSTRING::from(from), &HSTRING::from(to), MOVE_FILE_FLAGS(0)) }.map_err(|e| format!("Cannot rename {}: {}", from.file_name().unwrap_or_default().to_string_lossy(), e.message()))
}

/// Renames files. Two files can swap their names. The result has the path of each file afterwards, or what went wrong.
pub fn rename(pairs: &[(PathBuf, PathBuf)]) -> Vec<Res<PathBuf>> {
    let mut now: Vec<PathBuf> = pairs.iter().map(|p| p.0.clone()).collect();
    let mut done: Vec<Option<Res<PathBuf>>> = pairs.iter().map(|p| (p.0 == p.1).then(|| Ok(p.1.clone()))).collect();
    let same = |a: &Path, b: &Path| a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase();
    while done.iter().any(Option::is_none) {
        let mut moved = false;
        for i in 0..pairs.len() {
            let to = &pairs[i].1;
            // A new case of the letters is still the same file.
            if done[i].is_none() && (same(&now[i], to) || !to.exists()) {
                done[i] = Some(shift(&now[i], to).map(|_| to.clone()));
                moved = true;
            }
        }
        if moved {
            continue;
        }
        // Every name that is left belongs to another file. If that one waits too, a name in between frees it.
        let Some(i) = done.iter().position(Option::is_none) else { break };
        let waits = (0..pairs.len()).any(|j| j != i && done[j].is_none() && same(&now[j], &pairs[i].1));
        let between = now[i].with_file_name(format!(".morphite-{}-{i}", std::process::id()));
        done[i] = match waits.then(|| shift(&now[i], &between)) {
            Some(Ok(())) => {
                now[i] = between;
                None
            }
            Some(Err(e)) => Some(Err(e)),
            None => Some(Err(format!("{} exists already", pairs[i].1.file_name().unwrap_or_default().to_string_lossy()))),
        };
    }
    // A file that got the name in between and could not get its new one goes back.
    done.into_iter().enumerate().map(|(i, d)| {
        let d = d.unwrap_or_else(|| Err("Cannot rename the file".into()));
        if d.is_err() && now[i] != pairs[i].0 {
            let _ = shift(&now[i], &pairs[i].0);
        }
        d
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(set: &[(Num, i32)]) -> Settings {
        let mut s = Settings::default();
        set.iter().for_each(|(n, v)| s.set_num(*n, *v));
        s
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("morphite-bulk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_crop_keeps_the_chosen_part() {
        let s = with(&[(Num::BulkShape, 3), (Num::BulkKeep, 3)]);
        assert_eq!(crop((400, 200), &s), (0, 0, 200, 200));
        let s = with(&[(Num::BulkShape, 3), (Num::BulkKeep, 5), (Num::BulkTrim, 10)]);
        assert_eq!(crop((400, 200), &s), (200, 20, 160, 160));
        assert_eq!(crop((1, 1), &with(&[(Num::BulkTrim, 45), (Num::BulkShape, 5)])), (0, 0, 1, 1));
    }

    #[test]
    fn sizes_follow_the_chosen_side() {
        let size = |by, px| resized((400, 200), &with(&[(Num::BulkSizeBy, by), (Num::BulkSize, px), (Num::BulkPercent, 200)]));
        assert_eq!((size(0, 100), size(1, 100), size(2, 200), size(3, 100)), ((400, 200), (100, 50), (200, 100), (200, 100)));
        // Only a percentage makes a picture larger, unless the switch is on.
        assert_eq!((size(1, 800), size(4, 20)), ((400, 200), (800, 400)));
        let mut s = with(&[(Num::BulkSizeBy, 1), (Num::BulkSize, 800)]);
        s.set_flag(Flag::BulkGrow, true);
        assert_eq!(resized((400, 200), &s), (800, 400));
        assert_eq!(new_size((400, 200), &with(&[(Num::BulkTurn, 1), (Num::BulkSizeBy, 2), (Num::BulkSize, 100)])), (100, 200));
    }

    #[test]
    fn a_watermark_goes_where_it_should() {
        let mut s = with(&[(Num::BulkMark, 1), (Num::BulkSpot, 8), (Num::BulkMarkAlpha, 100)]);
        s.set_text(Text::Mark, "MMM".into());
        let black = || DynamicImage::ImageRgb8(::image::RgbImage::new(400, 200));
        let light = |img: &DynamicImage, x: std::ops::Range<u32>, y: std::ops::Range<u32>| {
            let img = img.to_rgb8();
            y.flat_map(|y| x.clone().map(move |x| (x, y))).any(|(x, y)| img.get_pixel(x, y)[0] > 200)
        };
        let img = all_steps(black(), None, &s).unwrap();
        assert!(!img.color().has_alpha());
        assert!(light(&img, 280..400, 120..200) && !light(&img, 0..280, 0..200) && !light(&img, 0..400, 0..120));
        s.set_num(Num::BulkSpot, 0);
        let img = all_steps(black(), None, &s).unwrap();
        assert!(light(&img, 0..120, 0..80) && !light(&img, 130..400, 0..200));
        s.set_flag(Flag::BulkTile, true);
        s.set_num(Num::BulkMarkAngle, -30);
        let img = all_steps(black(), None, &s).unwrap();
        assert!([0..200, 200..400].into_iter().all(|x| light(&img, x.clone(), 0..100) && light(&img, x, 100..200)));
        // 16 bits stay 16 bits.
        let deep = all_steps(DynamicImage::ImageRgb16(ImageBuffer::new(300, 300)), None, &s).unwrap();
        assert_eq!(deep.color(), ::image::ColorType::Rgb16);
    }

    #[test]
    fn a_clear_picture_takes_the_color_of_the_mark() {
        let mut img = RgbaImage::new(2, 1);
        blend(&mut img, &RgbaImage::from_pixel(1, 1, Rgba([200, 100, 0, 128])), (0, 0), 255.0, |v| v as u8);
        assert_eq!((img.get_pixel(0, 0).0, img.get_pixel(1, 0).0), ([200, 100, 0, 128], [0; 4]));
    }

    #[test]
    fn days_have_dates() {
        assert_eq!([date(0), date(59), date(145_731), date(155_547)], ["1601-01-01", "1601-03-01", "2000-01-01", "2026-11-16"]);
    }

    #[test]
    fn names_follow_the_pattern() {
        let dir = folder("names");
        let files: Vec<PathBuf> = ["A.jpg", "b.PNG", "c.tar.gz"].iter().map(|n| dir.join(n)).collect();
        files.iter().for_each(|f| std::fs::write(f, "x").unwrap());
        let all = |s: &Settings| names(&files, s).into_iter().map(|n| n.1).collect::<Vec<_>>();
        let mut s = Settings::default();
        // A copy next to the file cannot have its name.
        assert_eq!(all(&s), ["A-edited.jpg", "b-edited.PNG", "c-edited.tar.gz"]);
        s.set_text(Text::Name, "Trip: {number} {name}{x}".into());
        s.set_num(Num::BulkFirst, 9);
        assert_eq!(all(&s), ["Trip 09 A{x}.jpg", "Trip 10 b{x}.PNG", "Trip 11 c{x}.tar.gz"]);
        s.set_text(Text::Name, "same".into());
        std::fs::write(dir.join("same.jpg"), "x").unwrap();
        assert_eq!(all(&s), ["same (1).jpg", "same.PNG", "same.tar.gz"]);
        s.set_text(Text::Name, String::new());
        s.set_flag(Flag::BulkRename, true);
        s.set_num(Num::BulkCase, 2);
        assert_eq!(all(&s), ["A.jpg", "B.PNG", "C.tar.gz"]);
        s.set_text(Text::Find, "A".into());
        s.set_text(Text::Replace, "b".into());
        assert_eq!(all(&s)[0], "B.jpg");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_can_swap_names_and_none_gets_lost() {
        let dir = folder("rename");
        let at = |n: &str| dir.join(n);
        for n in ["a.txt", "b.txt", "c.txt", "stays.txt"] {
            std::fs::write(at(n), n).unwrap();
        }
        let read = |n: &str| std::fs::read_to_string(at(n)).unwrap();
        let pairs = [(at("a.txt"), at("b.txt")), (at("b.txt"), at("a.txt")), (at("c.txt"), at("C.txt"))];
        assert!(rename(&pairs).iter().all(Result::is_ok));
        assert_eq!((read("a.txt"), read("b.txt"), read("C.txt")), ("b.txt".into(), "a.txt".into(), "c.txt".into()));
        let back: Vec<_> = pairs.iter().map(|p| (p.1.clone(), p.0.clone())).collect();
        assert!(rename(&back).iter().all(Result::is_ok) && read("a.txt") == "a.txt");
        // A strange file keeps its name and its content.
        let done = rename(&[(at("a.txt"), at("stays.txt")), (at("b.txt"), at("d.txt"))]);
        assert!(done[0].is_err() && done[1].is_ok() && read("stays.txt") == "stays.txt" && read("a.txt") == "a.txt");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_webp_loses_only_its_metadata() {
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
        webp.extend([0b0001_1100, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        webp.extend(b"VP8 \x02\0\0\0abEXIF\x03\0\0\0xyz\0XMP \x02\0\0\0no");
        let new = strip_webp(&webp).unwrap();
        assert!(new.ends_with(b"VP8 \x02\0\0\0ab") && new[20] == 0b0001_0000);
        assert_eq!(u32::from_le_bytes(new[4..8].try_into().unwrap()) as usize, new.len() - 8);
    }
}
