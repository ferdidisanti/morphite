//! Image Editor: reads the changes from the settings, draws the preview, and writes the new picture.

use super::ink::{self, Ink};
use super::options::Options;
use super::studio::Order;
use super::{Job, Outcome, Res, engines, err, image, make_work_dir, merge, place as put_file, pool, resize};
use crate::formats::{Fmt, by_name, split_name};
use crate::settings::{Num, Settings, Tool};
use ::image::{DynamicImage, ImageBuffer};
pub use morphite_pixels::photo::{FILTERS, WHOLE};
use morphite_pixels::frame::Frame;
use morphite_pixels::photo::{Look, Photo, Place};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// The numbers that each file has for itself, from the first to the last.
pub const EACH: (Num, Num) = (Num::PhotoTurn, Num::PhotoFade);

/// All changes of one file.
#[derive(Clone, PartialEq, Debug)]
pub struct Edit {
    nums: Vec<i32>,
    pub crop: [f32; 4],
    /// What the user drew, in points from the middle of the turned picture.
    pub inks: Vec<Ink>,
    /// GIF Maker: the seconds of the file that stay, in their new order. Empty is the whole file.
    pub parts: Vec<(f64, f64)>,
    /// GIF Maker: forward, backward or both ways, and the length of a picture that does not move.
    pub motion: i32,
    pub still: i32,
}

impl Default for Edit {
    fn default() -> Self {
        Edit::of(&Settings::default(), WHOLE, vec![])
    }
}

impl Edit {
    pub fn of(s: &Settings, crop: [f32; 4], inks: Vec<Ink>) -> Edit {
        Edit { nums: s.some_nums(EACH.0, EACH.1), crop, inks, parts: vec![], motion: 0, still: Settings::default().num(Num::StillLength) }
    }

    /// True if nothing changed but the drawings.
    pub fn is_plain(&self) -> bool {
        self.crop == WHOLE && self.nums == Settings::default().some_nums(EACH.0, EACH.1)
    }

    pub fn put(&self, s: &mut Settings) {
        s.put_nums(EACH.0, &self.nums);
    }
}

pub fn place(s: &Settings, crop: [f32; 4]) -> Place {
    Place { turns: s.num(Num::PhotoTurn), mirror: s.num(Num::PhotoMirror) == 1, angle: s.num(Num::PhotoLevel) as f32 / 10.0, crop }
}

fn look(s: &Settings) -> Look {
    Look {
        exposure: s.part(Num::PhotoExposure),
        contrast: s.part(Num::PhotoContrast),
        highlights: s.part(Num::PhotoHighlights),
        shadows: s.part(Num::PhotoShadows),
        whites: s.part(Num::PhotoWhites),
        blacks: s.part(Num::PhotoBlacks),
        warmth: s.part(Num::PhotoWarmth),
        tint: s.part(Num::PhotoTint),
        vibrance: s.part(Num::PhotoVibrance),
        saturation: s.part(Num::PhotoSaturation),
        hue: s.num(Num::PhotoHue) as f32 / 360.0,
        clarity: s.part(Num::PhotoClarity),
        sharpen: s.part(Num::PhotoSharpen),
        smooth: s.part(Num::PhotoSmooth),
        blur: s.part(Num::PhotoBlur),
        filter: s.num(Num::PhotoFilter) as usize,
        filter_part: s.part(Num::PhotoFilterPart),
        vignette: s.part(Num::PhotoVignette),
        grain: s.part(Num::PhotoGrain),
        glow: s.part(Num::PhotoGlow),
        fade: s.part(Num::PhotoFade),
    }
}

/// The format of the new picture.
pub fn to(s: &Settings, path: &Path) -> Fmt {
    let id = match s.num(Num::PhotoFormat) {
        1 => "png",
        2 => "jpg",
        3 => "webp",
        4 => "avif",
        _ => match split_name(path).1.map_or("", |f| f.id) {
            id @ ("png" | "jpg" | "webp" | "tiff" | "bmp" | "tga" | "qoi") => id,
            "avif" if engines().ffmpeg => "avif",
            // Morphite cannot write the formats of cameras and phones. Both hold photos.
            "heic" | "raw" | "avif" => "jpg",
            _ => "png",
        },
    };
    by_name(id).expect("the list has these formats")
}

/// The size of the new picture of a file with this size.
pub fn new_size(s: &Settings, crop: [f32; 4], size: (usize, usize)) -> (usize, usize) {
    let (w, h) = place(s, crop).size(size);
    let k = match s.num(Num::PhotoSide) {
        0 => 1.0,
        side => (side as f64 / w.max(h) as f64).min(1.0),
    };
    (((w as f64 * k).round() as usize).max(1), ((h as f64 * k).round() as usize).max(1))
}

/// The picture for the window. `small` keeps the smaller copy of the file for the next time.
/// With `whole`, the parts that the crop takes away stay visible.
pub fn preview(own: &Frame, small: &mut Option<Arc<Photo>>, s: &Settings, crop: [f32; 4], whole: bool, limit: u32) -> Frame {
    let place = place(s, if whole { WHOLE } else { crop });
    let (w, h) = place.size((own.w, own.h));
    let k = (limit as f32 / w.max(h) as f32).min(1.0);
    let size = (((own.w as f32 * k).round() as usize).max(1), ((own.h as f32 * k).round() as usize).max(1));
    let from = match small {
        Some(p) if (p.w, p.h) == size => p.clone(),
        _ => small.insert(Arc::new(Photo::from_frame(&own.resized(size.0, size.1)))).clone(),
    };
    let mut look = look(s);
    if whole {
        // The dark corners belong to the part, not to the whole picture.
        look.vignette = 0.0;
    }
    from.placed(&place).looked(&look).frame()
}

fn picture(p: Photo) -> DynamicImage {
    ImageBuffer::from_raw(p.w as u32, p.h as u32, p.px.into_flattened()).map(DynamicImage::ImageRgba16).unwrap_or_default()
}

/// The new picture with all of its pixels, and as many bits per channel as the old one.
fn changed(img: DynamicImage, s: &Settings, crop: [f32; 4]) -> DynamicImage {
    let (place, look) = (place(s, crop), look(s));
    let side = s.num(Num::PhotoSide) as u32;
    let deep = morphite_pixels::files::is_deep(&img);
    let (w, h) = (img.width() as usize, img.height() as usize);
    let less = |img: DynamicImage| if side > 0 && img.width().max(img.height()) > side { resize::within(&img, side) } else { img };
    if place == Place::default() && look.is_none() {
        return less(img);
    }
    let mut p = Photo::from_words(w, h, img.into_rgba16().into_raw());
    if place != Place::default() {
        p = p.placed(&place);
    }
    // The size changes first, so that grain and sharp edges keep their strength.
    if side > 0 && p.w.max(p.h) > side as usize {
        let img = less(picture(p)).into_rgba16();
        p = Photo::from_words(img.width() as usize, img.height() as usize, img.into_raw());
    }
    let p = p.looked(&look);
    let img = if deep {
        picture(p)
    } else {
        let f = p.frame();
        ImageBuffer::from_raw(f.w as u32, f.h as u32, f.px.into_flattened()).map(DynamicImage::ImageRgba8).unwrap_or_default()
    };
    morphite_pixels::files::drop_opaque_alpha(img)
}

/// Paints the drawings on a finished picture. Only the parts that they touch cost time.
pub fn draw(img: DynamicImage, inks: &[Ink], turned: (f32, f32), crop: [f32; 4]) -> Res<DynamicImage> {
    const TILE: (u32, u32) = (4096, 1024);
    let (w, h) = (img.width(), img.height());
    let m = ink::on_photo(turned, crop, [0.0, 0.0, w as f32, h as f32]);
    let k = ink::scale_of(m) as f32;
    // The place of each drawing in pixels, with room for the width of its lines.
    let areas: Vec<[f32; 4]> = inks.iter().map(|i| {
        let ([x0, y0, x1, y1], room) = (i.bounds(), i.size * 4.0 * k + 4.0);
        let ((ax, ay), (bx, by)) = (ink::moved(m, (x0, y0)), ink::moved(m, (x1, y1)));
        [ax - room, ay - room, bx + room, by + room]
    }).collect();
    let deep = morphite_pixels::files::is_deep(&img);
    let mut wide = if deep { Some(img.to_rgba16()) } else { None };
    let mut flat = if deep { None } else { Some(img.into_rgba8()) };
    for top in (0..h).step_by(TILE.1 as usize) {
        for left in (0..w).step_by(TILE.0 as usize) {
            let (tw, th) = (TILE.0.min(w - left), TILE.1.min(h - top));
            let (l, t, r, b) = (left as f32, top as f32, (left + tw) as f32, (top + th) as f32);
            let here: Vec<(&Ink, f32)> = inks.iter().zip(&areas).filter(|(_, a)| a[0] < r && a[2] > l && a[1] < b && a[3] > t).map(|(i, _)| (i, 1.0)).collect();
            if here.is_empty() {
                continue;
            }
            let part = ink::raster(&here, [m[0], m[1], m[2], m[3], m[4] - l as f64, m[5] - t as f64], (tw, th)).map_err(err("Cannot draw on the picture"))?;
            for (i, over) in part.as_chunks::<4>().0.iter().enumerate().filter(|p| p.1[3] > 0) {
                let (x, y) = (left + i as u32 % tw, top + i as u32 / tw);
                if let Some(p) = &mut wide {
                    let own = p.get_pixel_mut(x, y);
                    own.0 = blend(own.0.map(|v| v as f32 / 65535.0), over.map(|v| v as f32 / 255.0)).map(|v| (v * 65535.0).round() as u16);
                }
                if let Some(p) = &mut flat {
                    let own = p.get_pixel_mut(x, y);
                    own.0 = blend(own.0.map(|v| v as f32 / 255.0), over.map(|v| v as f32 / 255.0)).map(|v| (v * 255.0).round() as u8);
                }
            }
        }
    }
    let img = wide.map(DynamicImage::ImageRgba16).or(flat.map(DynamicImage::ImageRgba8)).unwrap_or_default();
    Ok(morphite_pixels::files::drop_opaque_alpha(img))
}

/// A color over another one. The last value of both is how solid they are.
pub fn blend(own: [f32; 4], over: [f32; 4]) -> [f32; 4] {
    let a = over[3] + own[3] * (1.0 - over[3]);
    let mix = |i: usize| (over[i] * over[3] + own[i] * own[3] * (1.0 - over[3])) / a.max(1e-6);
    [mix(0), mix(1), mix(2), a]
}

/// Writes the new picture of a file next to it, or into the folder of the tool.
pub fn make(path: &Path, order: &Order, name: Option<&String>, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    let mut settings = order.settings.clone();
    let mut crop = order.crop;
    let mut inks = &[][..];
    if let Some((_, edit)) = order.edits.iter().find(|e| e.0 == path) {
        edit.put(&mut settings);
        crop = edit.crop;
        inks = &edit.inks;
    }
    let to = to(&settings, path);
    let (own, from) = split_name(path);
    let stem = name.and_then(|n| merge::clean_name(n, to)).unwrap_or_else(|| format!("{own}-edited"));
    let out_dir: PathBuf = settings.dir(Tool::Photo).clone().unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).to_path_buf());
    let work = make_work_dir(&out_dir)?;
    settings.out_dir = None;
    let quality = if matches!(to.id, "jpg" | "webp" | "avif") { settings.num(Num::PhotoQuality) as u32 } else { 100 };
    let options = Options { quality, ..Default::default() };
    // A job with the same format on both sides would compress the picture, and this one must not lose colors.
    let from = from.filter(|f| *f != to).unwrap_or_else(|| by_name(if to.id == "bmp" { "tga" } else { "bmp" }).expect("the list has both"));
    let job = Job { src: path, from, to, stem, work: work.0.clone(), settings: &settings, options: &options, cancel, progress };
    let failed = std::sync::Mutex::new(None);
    let more = image::edit(&job, |img| {
        let (w, h) = place(&settings, crop).turned((img.width() as usize, img.height() as usize));
        let img = pool(&settings).install(|| changed(img, &settings, crop));
        if inks.is_empty() {
            return img;
        }
        draw(img, inks, (w as f32, h as f32), crop).unwrap_or_else(|e| {
            *failed.lock().unwrap() = Some(e);
            DynamicImage::default()
        })
    });
    if let Some(e) = failed.into_inner().unwrap() {
        return Err(e);
    }
    let more = more?;
    job.check()?;
    let made = job.out();
    if made.metadata().map_err(err("Cannot read the result"))?.len() == 0 {
        return Err("The new file is empty".into());
    }
    let note = more.then(|| "The file has several pictures. This is the first one".to_string());
    Ok(Outcome { files: vec![put_file(&made, &out_dir)?], note })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Event, studio};
    use std::sync::Mutex;

    fn make_one(path: &Path, set: &[(Num, i32)], crop: [f32; 4]) -> PathBuf {
        let order = Order { crop, ..Order::new(Tool::Photo, Settings::default().with(set, &[])) };
        let made = Mutex::new(None);
        studio::make_all(&[path.to_path_buf()], &order, &Default::default(), &AtomicBool::new(false), &|e| {
            if let Event::Done(_, r) = e {
                *made.lock().unwrap() = Some(r.map(|o| o.files));
            }
        });
        made.into_inner().unwrap().unwrap().unwrap().remove(0)
    }

    #[test]
    fn a_picture_keeps_what_the_user_did_not_change() {
        let dir = std::env::temp_dir().join(format!("morphite-photo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        let own = ::image::ImageBuffer::from_fn(64, 48, |x, y| ::image::Rgb([(x * 1000) as u16, (y * 1300) as u16, 777]));
        own.save(&path).unwrap();
        // 16 bits stay 16 bits, and a turn moves pixels without a change.
        let turned = make_one(&path, &[(Num::PhotoTurn, 1)], WHOLE);
        assert_eq!(turned.file_name().unwrap(), "a-edited.png");
        let img = ::image::open(&turned).unwrap();
        assert_eq!((img.width(), img.height(), img.color()), (48, 64, ::image::ColorType::Rgb16));
        assert_eq!(img.to_rgb16().get_pixel(47, 0), own.get_pixel(0, 0));
        // The size before the job is the one of the real file, and the folder stays as it was.
        let count = || std::fs::read_dir(&dir).unwrap().count();
        let before = count();
        let order = Order::new(Tool::Photo, Settings::default().with(&[(Num::PhotoTurn, 1)], &[]));
        assert_eq!(studio::size(&path, &order, &AtomicBool::new(false)), Some(turned.metadata().unwrap().len()));
        assert_eq!((studio::size(&path, &order, &AtomicBool::new(true)), count()), (None, before));
        // The name is taken, so the next file gets another one.
        let small = make_one(&path, &[(Num::PhotoSide, 16), (Num::PhotoFormat, 2), (Num::PhotoExposure, 30)], [0.5, 0.0, 0.5, 0.5]);
        let img = ::image::open(&small).unwrap();
        assert_eq!((small.extension().unwrap().to_str(), img.width(), img.height()), (Some("jpg"), 16, 12));
        assert_eq!(new_size(&Settings::default().with(&[(Num::PhotoSide, 16)], &[]), [0.5, 0.0, 0.5, 0.5], (64, 48)), (16, 12));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drawings_are_in_the_new_picture() {
        use crate::engine::ink::Kind;
        let dir = std::env::temp_dir().join(format!("morphite-photo-ink-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // One with 16 bits and one with 8. The box is filled and lies in the middle of the left half.
        let box_ = Ink { kind: Kind::Box, points: vec![(-300.0, -100.0), (-100.0, 100.0)], color: 0xFF0000, alpha: 1.0, size: 2.0, fill: true, unit: 1.0, ..Default::default() };
        for deep in [true, false] {
            let path = dir.join(format!("{deep}.png"));
            if deep {
                ::image::ImageBuffer::from_pixel(1200, 595, ::image::Rgb([1000u16, 2000, 3000])).save(&path).unwrap();
            } else {
                ::image::ImageBuffer::from_pixel(1200, 595, ::image::Rgb([10u8, 20, 30])).save(&path).unwrap();
            }
            for crop in [WHOLE, [0.25, 0.0, 0.5, 1.0]] {
                let edit = Edit::of(&Settings::default(), crop, vec![box_.clone()]);
                let order = Order { edits: vec![(path.clone(), edit)], ..Order::new(Tool::Photo, Settings::default()) };
                let made = make(&path, &order, None, &AtomicBool::new(false), &|_| {}).unwrap().files.remove(0);
                let img = ::image::open(&made).unwrap();
                assert_eq!(morphite_pixels::files::is_deep(&img), deep);
                let img = img.to_rgb8();
                let left = (crop[0] * 1200.0) as i32;
                let at = |x: i32, y: i32| img.get_pixel((x - left) as u32, y as u32).0;
                assert_eq!((at(400, 297), at(495, 210), at(520, 297), at(400, 180)), ([255, 0, 0], [255, 0, 0], at(520, 20), at(520, 20)));
                assert!(at(520, 297)[0] < 12);
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_preview_looks_like_the_result() {
        let own = Frame { w: 400, h: 300, px: (0..120_000).map(|i| [(i % 400 * 255 / 400) as u8, (i / 400 * 255 / 300) as u8, 90, 255]).collect() };
        let s = Settings::default().with(&[(Num::PhotoShadows, 60), (Num::PhotoWarmth, 40), (Num::PhotoFilter, 5), (Num::PhotoVignette, 50), (Num::PhotoLevel, 40)], &[]);
        let crop = [0.1, 0.2, 0.6, 0.5];
        let small = preview(&own, &mut None, &s, crop, false, 100);
        let large = preview(&own, &mut None, &s, crop, false, 4000);
        assert_eq!(small.w, 100);
        let large = large.resized(small.w, small.h);
        let off: u64 = small.px.iter().zip(&large.px).map(|(a, b)| (0..3).map(|i| a[i].abs_diff(b[i]) as u64).sum::<u64>()).sum();
        assert!(off / (small.px.len() as u64 * 3) < 4, "{off}");
    }
}
