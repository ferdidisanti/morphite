//! Image conversion. Uses the `image` crate first, then the Windows codecs, then FFmpeg.

pub use super::files::{Pic, bitmap, decode};
use super::files::{self, drop_opaque_alpha, flatten, frames, gif_frames, is_animated, is_deep, match_light, sniff, to_8bit};
use super::{Job, Res, engines, err, jpeg, media, meta, pack, paint, palette, pdf, process, resize, webp};
use crate::formats::Family;
use crate::settings::Settings;
use image::metadata::Orientation;
use image::{DynamicImage, ImageFormat};
use rayon::prelude::*;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Interface};

pub fn convert(job: &Job) -> Res<Option<String>> {
    if job.to.family == Family::Video {
        return media::convert(job);
    }
    let kind = sniff(job.src);
    let animated = is_animated(job.src, kind);
    if job.shrinks() && animated && !engines().ffmpeg {
        return Err("Animations need FFmpeg".into());
    }
    if animated && job.to.id == "webp" && job.quality() >= 100 && job.options.limit_bytes() == 0 && animated_webp(job, kind)? {
        return Ok(Some("Animation kept".into()));
    }
    let still_gif = job.shrinks() && job.to.id == "gif";
    if (animated || still_gif) && engines().ffmpeg && matches!(job.to.id, "gif" | "webp" | "png" | "avif") {
        return media::animation(job);
    }
    if job.to.id == "pdf" {
        let file = File::create(job.out()).map_err(err("Cannot write the PDF"))?;
        return to_pdf(job, BufWriter::new(file));
    }

    let (mut note, mut reached) = (None, None);
    let total = each_picture(job, job.src, kind, animated, &mut |i, total, pic| {
        let out = if total == 1 { job.out() } else { job.out_part(&number(i + 1, total)) };
        // Windows and FFmpeg return the pixels without the EXIF block. They have turned them already.
        if pic.exif.is_none() && matches!(job.from.id, "heic" | "avif") {
            pic.exif = meta::heif_exif(job.src).map(|mut block| {
                let _ = Orientation::remove_from_exif_chunk(&mut block);
                block
            });
        }
        if job.settings.on(crate::settings::Flag::Strip) {
            pic.exif = None;
        }
        if is_deep(&pic.img) && matches!(job.to.id, "webp" | "avif" | "bmp" | "tga" | "qoi" | "ico" | "gif" | "jpg") {
            note = Some("Reduced to 8 bits per channel".to_string());
        }
        reached = save_fitted(job, pic, &out)?;
        (job.progress)((i + 1) as f32 / total as f32);
        Ok(())
    })?;
    if total > 1 {
        note = Some(format!("{total} frames, one file each"));
    } else if let Some(q) = reached {
        // A size limit picks the quality, so the user learns which one.
        note = Some(note.map_or(format!("Quality {q}"), |n| format!("Quality {q}. {n}")));
    }
    Ok(note)
}

/// Reads the first picture of a file, changes it, and writes it with its color profile and its EXIF block.
/// Returns true if the file has more pictures.
pub fn edit(job: &Job, change: impl FnOnce(DynamicImage) -> DynamicImage) -> Res<bool> {
    let kind = sniff(job.src);
    let mut change = Some(change);
    let mut one = |_: usize, _: usize, pic: &mut Pic| -> Res<()> {
        let Some(change) = change.take() else { return Ok(()) };
        if pic.exif.is_none() && crate::formats::detect(job.src).is_some_and(|f| matches!(f.id, "heic" | "avif")) {
            pic.exif = meta::heif_exif(job.src).map(|mut block| {
                let _ = Orientation::remove_from_exif_chunk(&mut block);
                block
            });
        }
        if job.settings.on(crate::settings::Flag::Strip) {
            pic.exif = None;
        }
        (job.progress)(0.2);
        pic.img = change(match_light(std::mem::take(&mut pic.img), false));
        job.check()?;
        (job.progress)(0.6);
        save_fitted(job, pic, &job.out()).map(|_| ())
    };
    if is_animated(job.src, kind) {
        // The other pictures do not have to be decoded.
        let first = frames(job.src, kind)?.next().ok_or("The file has no pictures")?.map_err(err("Cannot read the image"))?;
        one(0, 1, &mut Pic::new(drop_opaque_alpha(first.into_buffer().into())))?;
        return Ok(true);
    }
    Ok(each_picture(job, job.src, kind, false, &mut one)? > 1)
}

/// Pads page numbers so that files sort in order.
pub fn number(n: usize, total: usize) -> String {
    format!("{n:0width$}", width = total.to_string().len())
}

type OnPicture<'a> = &'a mut dyn FnMut(usize, usize, &mut Pic) -> Res<()>;

/// Calls `f` with every frame or page. Only one picture is in memory at a time.
fn each_picture(job: &Job, src: &Path, kind: Option<ImageFormat>, animated: bool, f: OnPicture) -> Res<usize> {
    if animated {
        let count = if kind == Some(ImageFormat::Gif) { gif_frames(src)? } else { frames(src, kind)?.count() };
        for (i, frame) in frames(src, kind)?.enumerate() {
            job.check()?;
            let buffer = frame.map_err(err("Cannot read the image"))?.into_buffer();
            f(i, count, &mut Pic::new(DynamicImage::ImageRgba8(buffer)))?;
        }
        return Ok(count);
    }
    match crate::formats::detect(src).map_or("", |f| f.id) {
        "svg" => {
            f(0, 1, &mut Pic::new(super::pool(job.settings).install(|| draw_svg(src))?))?;
            return Ok(1);
        }
        "heic" | "raw" => {
            return match wic_decoder(src) {
                Ok(_) => each_wic_frame(job, src, f).or_else(|e| ffmpeg_picture(job, src, f).map_err(|_| e)),
                Err(_) => ffmpeg_picture(job, src, f).map_err(|_| "No codec on this PC can read this photo".into()),
            };
        }
        // The `image` crate reads the first page only.
        "tiff" if wic_frame_count(src).is_ok_and(|n| n > 1) => return each_wic_frame(job, src, f),
        _ => {}
    }
    match decode(src, Some(&|| super::pool(job.settings))) {
        Ok(mut pic) => f(0, 1, &mut pic).map(|_| 1),
        Err(first) => each_wic_frame(job, src, f)
            .or_else(|_| ffmpeg_picture(job, src, f))
            .map_err(|_| format!("Cannot read the image: {first}")),
    }
}

/// Writes an animation as WebP without loss. Returns `false` if the pictures need another size.
fn animated_webp(job: &Job, kind: Option<ImageFormat>) -> Res<bool> {
    let bad = err("Cannot read the image");
    let count = if kind == Some(ImageFormat::Gif) { gif_frames(job.src)? } else { frames(job.src, kind)?.count() };
    let mut all = frames(job.src, kind)?.enumerate().peekable();
    let Some((_, Ok(first))) = all.peek() else { return Ok(false) };
    let (w, h) = first.buffer().dimensions();
    if job.options.fit(w, h, false) != (w, h) || w.max(h) > 16383 {
        return Ok(false);
    }
    let all = all.map(|(i, frame)| {
        job.check()?;
        (job.progress)(i as f32 / count as f32);
        let frame = frame.map_err(&bad)?;
        let (time, part) = frame.delay().numer_denom_ms();
        let time = (time as f32 / part.max(1) as f32).round() as u32;
        // Every program shows a GIF without a time, or with a very short one, at 10 pictures per second.
        let time = if kind == Some(ImageFormat::Gif) && time < 20 { 100 } else { time };
        Ok((frame.into_buffer().into_raw(), time))
    });
    let bytes = webp::animate(&super::pool(job.settings), all, (w as usize, h as usize))?;
    std::fs::write(job.out(), bytes).map_err(err("Cannot write the image"))?;
    Ok(true)
}

/// Prepares a picture for the window background: at most `limit` pixels on a side, as 0xAARRGGBB.
pub fn backdrop(path: &Path, limit: (u32, u32), blur: f32) -> Option<(u32, u32, Vec<u32>)> {
    let windows_codec = || {
        let (factory, decoder) = wic_decoder(path).ok()?;
        unsafe { wic_frame(&factory, &decoder, 0) }.ok()
    };
    let img = decode(path, None).ok().or_else(windows_codec)?.img;
    // A blurred picture has no fine detail, so a small copy looks the same.
    let shrink = if blur >= 8.0 { 3 } else { 1 };
    // The picture covers the screen, so its shorter side decides.
    let k = (limit.0 as f32 / img.width() as f32).max(limit.1 as f32 / img.height() as f32).min(1.0) / shrink as f32;
    let (w, h) = ((img.width() as f32 * k).ceil().max(1.0) as u32, (img.height() as f32 * k).ceil().max(1.0) as u32);
    let mut small = if k < 1.0 { img.thumbnail_exact(w, h) } else { img }.into_rgb8();
    if blur > 0.0 {
        small = image::imageops::fast_blur(&small, blur / shrink as f32);
    }
    let pixels = small.pixels().map(|p| 0xFF00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32);
    Some((small.width(), small.height(), pixels.collect()))
}

/// Reads a picture of any kind, to show it in the window. `second` is the place in a video.
pub fn look(path: &Path, limit: u32, second: f64) -> Option<DynamicImage> {
    let from = crate::formats::detect(path)?;
    let img = match from.family {
        Family::Pdf => pdf::page_picture(path, second as u32, limit)?,
        Family::Image if from.id == "svg" => {
            let img = super::pool(&Settings::default()).install(|| draw_svg(path));
            super::end_pools();
            img.ok()?
        }
        Family::Image => {
            let windows_codec = || {
                let (factory, decoder) = wic_decoder(path).ok()?;
                Some(unsafe { wic_frame(&factory, &decoder, 0) }.ok()?.img)
            };
            let own = || decode(path, None).ok().map(|p| match_light(p.img, false));
            small_photo(path, limit).or_else(own).or_else(windows_codec).or_else(|| media::frame(path, 0.0, limit))?
        }
        Family::Video | Family::Audio => media::frame(path, second, limit)?,
        _ => return None,
    };
    Some(if img.width().max(img.height()) > limit { img.thumbnail(limit, limit) } else { img })
}

/// A large JPG at half its size or less, for the window. Windows then leaves out most of the work.
fn small_photo(path: &Path, limit: u32) -> Option<DynamicImage> {
    let ((w, h), turn) = files::photo_size(path)?;
    let part = [8, 4, 2].into_iter().find(|n| w.max(h) / n >= limit)?;
    let (_, decoder) = wic_decoder(path).ok()?;
    unsafe {
        let frame = decoder.GetFrame(0).ok()?;
        let format = frame.GetPixelFormat().ok()?;
        // A gray or a CMYK photo takes the usual way.
        if format != GUID_WICPixelFormat24bppBGR {
            return None;
        }
        let small: IWICBitmapSourceTransform = frame.cast().ok()?;
        let (mut w, mut h) = (w.div_ceil(part), h.div_ceil(part));
        small.GetClosestSize(&mut w, &mut h).ok()?;
        let mut pixels = vec![0; w as usize * h as usize * 3];
        small.CopyPixels(std::ptr::null(), w, h, &format, WICBitmapTransformRotate0, w * 3, &mut pixels).ok()?;
        paint::swap_ends(&mut pixels);
        let mut img: DynamicImage = image::RgbImage::from_raw(w, h, pixels)?.into();
        img.apply_orientation(turn);
        Some(img)
    }
}

/// The width and height after rotation, the bits per channel, and the EXIF block.
pub fn header(path: &Path) -> Option<(u32, u32, u16, Option<Vec<u8>>)> {
    let windows_codec = || unsafe {
        let (_, decoder) = wic_decoder(path).ok()?;
        let (mut w, mut h) = (0, 0);
        decoder.GetFrame(0).ok()?.GetSize(&mut w, &mut h).ok()?;
        Some((w, h, depth(path).unwrap_or(0), None))
    };
    files::header(path).ok().or_else(windows_codec)
}

/// The number of pixels, without opening the picture with a Windows codec.
pub fn pixels(path: &Path) -> Option<usize> {
    if let Ok((w, h, ..)) = files::header(path) {
        return Some(w as usize * h as usize);
    }
    // The name of the box and its version come before the width and the height. A picture can have several parts.
    let start = start_of_heif(path)?;
    let size = |at: usize| Some(u32::from_be_bytes(start.get(at..at + 4)?.try_into().ok()?) as usize);
    let boxes = start.windows(4).enumerate().filter(|(_, name)| *name == b"ispe");
    boxes.filter_map(|(at, _)| size(at + 8)?.checked_mul(size(at + 12)?)).max()
}

/// The first bytes of an AVIF or HEIC picture.
fn start_of_heif(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut start = vec![];
    std::fs::File::open(path).ok()?.take(1 << 18).read_to_end(&mut start).ok()?;
    (start.get(4..8)? == b"ftyp").then_some(start)
}

/// The bits per channel of an AVIF or HEIC picture. Windows does not tell them.
fn depth(path: &Path) -> Option<u16> {
    let start = start_of_heif(path)?;
    // The name of the box, its version, the number of channels, and the bits of each one.
    let at = start.windows(4).position(|w| w == b"pixi")?;
    start.get(at + 9).map(|b| *b as u16).filter(|b| (1..=16).contains(b))
}

/// The fonts of the PC, in the order in which `load_system_fonts` finds them, but read on all cores.
fn system_fonts() -> resvg::usvg::fontdb::Database {
    fn list(folder: &Path, files: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                list(&path, files);
            } else if path.extension().is_some_and(|e| ["ttf", "ttc", "otf", "otc"].iter().any(|k| e.eq_ignore_ascii_case(k))) {
                files.push(path);
            }
        }
    }
    let mut files = vec![];
    list(&PathBuf::from(std::env::var_os("SYSTEMROOT").unwrap_or("C:\\Windows".into())).join("Fonts"), &mut files);
    if let Some(home) = std::env::var_os("USERPROFILE") {
        for part in ["Local", "Roaming"] {
            list(&Path::new(&home).join("AppData").join(part).join("Microsoft\\Windows\\Fonts"), &mut files);
        }
    }
    let read = |file: &PathBuf| {
        let mut own = resvg::usvg::fontdb::Database::new();
        let _ = own.load_font_file(file);
        own.faces().cloned().collect::<Vec<_>>()
    };
    let faces: Vec<_> = files.par_iter().map(read).collect();
    let mut all = resvg::usvg::fontdb::Database::new();
    faces.into_iter().flatten().for_each(|f| _ = all.push_face_info(f));
    all
}

fn draw_svg(path: &Path) -> Res<DynamicImage> {
    use resvg::{tiny_skia, usvg};
    let data = std::fs::read(path).map_err(err("Cannot open the file"))?;
    let options = usvg::Options { resources_dir: path.parent().map(Path::to_path_buf), ..Default::default() };
    // Reads the fonts of the PC only if a text needs one, because that takes much longer than the drawing.
    let fonts = usvg::FontdbResolver::new(system_fonts);
    let resolvers = usvg::Resolvers { font: &fonts, ..Default::default() };
    let tree = usvg::Tree::from_data(&data, &options, &resolvers).map_err(err("Cannot read the SVG"))?;
    // Small drawings are enlarged so that icons stay sharp.
    let longest = tree.size().width().max(tree.size().height());
    let scale = (2048.0 / longest).max(1.0);
    let (w, h) = (
        (tree.size().width() * scale).round().max(1.0) as u32,
        (tree.size().height() * scale).round().max(1.0) as u32,
    );
    let mut map = tiny_skia::Pixmap::new(w, h).ok_or("The SVG is too large")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut());
    let mut pixels = map.take();
    pixels.as_chunks_mut::<4>().0.par_iter_mut().with_min_len(1 << 12).filter(|p| p[3] < 255).for_each(|p| {
        if let Some(c) = tiny_skia::PremultipliedColorU8::from_rgba(p[0], p[1], p[2], p[3]).map(|c| c.demultiply()) {
            *p = [c.red(), c.green(), c.blue(), c.alpha()];
        }
    });
    Ok(image::RgbaImage::from_raw(w, h, pixels).ok_or("The SVG is too large")?.into())
}

fn wic_decoder(path: &Path) -> windows::core::Result<(IWICImagingFactory, IWICBitmapDecoder)> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder =
            factory.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        Ok((factory, decoder))
    }
}

fn wic_frame_count(path: &Path) -> windows::core::Result<u32> {
    unsafe { wic_decoder(path)?.1.GetFrameCount() }
}

/// Decodes with the codecs built into Windows.
fn each_wic_frame(job: &Job, src: &Path, f: OnPicture) -> Res<usize> {
    let bad = err::<windows::core::Error>("Windows cannot read the image");
    let (factory, decoder) = wic_decoder(src).map_err(&bad)?;
    let count = unsafe { decoder.GetFrameCount() }.map_err(&bad)? as usize;
    for i in 0..count {
        job.check()?;
        let mut pic = unsafe { wic_frame(&factory, &decoder, i as u32) }.map_err(&bad)?;
        f(i, count, &mut pic)?;
    }
    Ok(count)
}

unsafe fn wic_frame(factory: &IWICImagingFactory, decoder: &IWICBitmapDecoder, i: u32) -> windows::core::Result<Pic> {
    unsafe {
        let frame = decoder.GetFrame(i)?;
        let info: IWICPixelFormatInfo =
            windows::core::Interface::cast(&factory.CreateComponentInfo(&frame.GetPixelFormat()?)?)?;
        let channels = info.GetChannelCount()?.max(1);
        let deep = info.GetBitsPerPixel()? / channels > 8;
        let converter = factory.CreateFormatConverter()?;
        let format = if deep { GUID_WICPixelFormat64bppRGBA } else { GUID_WICPixelFormat32bppRGBA };
        converter.Initialize(&frame, &format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (0, 0);
        converter.GetSize(&mut w, &mut h)?;
        let too_big = || windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY);
        let stride = w.checked_mul(if deep { 8 } else { 4 }).ok_or_else(too_big)?;
        // WIC takes buffer sizes as 32-bit numbers, so large images are copied in strips.
        let mut bytes = vec![0u8; stride as usize * h as usize];
        let rows = (64 << 20) / stride.max(1) + 1;
        for (n, strip) in bytes.chunks_mut(stride as usize * rows as usize).enumerate() {
            let rect = WICRect {
                X: 0,
                Y: n as i32 * rows as i32,
                Width: w as i32,
                Height: (strip.len() / stride as usize) as i32,
            };
            converter.CopyPixels(&rect, stride, strip)?;
        }
        let img: DynamicImage = if deep {
            let words = bytes.chunks_exact(2).map(|b| u16::from_ne_bytes([b[0], b[1]])).collect();
            image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_raw(w, h, words).ok_or_else(too_big)?.into()
        } else {
            image::RgbaImage::from_raw(w, h, bytes).ok_or_else(too_big)?.into()
        };
        Ok(Pic { img: drop_opaque_alpha(img), icc: wic_profile(factory, &frame), exif: None })
    }
}

unsafe fn wic_profile(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<Vec<u8>> {
    unsafe {
        let mut contexts = [Some(factory.CreateColorContext().ok()?)];
        let mut n = 0;
        frame.GetColorContexts(&mut contexts, &mut n).ok()?;
        let context = contexts[0].as_ref().filter(|_| n > 0)?;
        if context.GetType().ok()? != WICColorContextProfile {
            return None;
        }
        let mut len = 0;
        let _ = context.GetProfileBytes(&mut [], &mut len);
        let mut profile = vec![0; len as usize];
        context.GetProfileBytes(&mut profile, &mut len).ok()?;
        (profile.get(16..20) == Some(b"RGB ")).then_some(profile)
    }
}

/// Lets FFmpeg write a PNG, then reads that.
fn ffmpeg_picture(job: &Job, src: &Path, f: OnPicture) -> Res<usize> {
    let png = job.temp("decoded.png");
    let ffmpeg = process::ffmpeg().ok_or("FFmpeg is missing")?;
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-v", "error"]).args(media::input(src)).args(["-frames:v", "1", "-update", "1"]).arg(&png);
    process::run(job, &mut cmd, |_| {})?;
    let mut pic = decode(&png, None).map_err(err("Cannot read the image"))?;
    pic.img = drop_opaque_alpha(pic.img);
    f(0, 1, &mut pic)?;
    Ok(1)
}

/// Makes a JPG smaller without changing a pixel. A file that this cannot help stays as it is.
pub fn optimize_jpeg(job: &Job) -> Res<Option<String>> {
    let data = std::fs::read(job.src).map_err(err("Cannot open the file"))?;
    let strip = job.settings.on(crate::settings::Flag::Strip);
    let small = super::pool(job.settings).install(|| super::jpegopt::optimize(&data, strip));
    let bytes = small.filter(|s| strip || s.len() < data.len()).unwrap_or(data);
    std::fs::write(job.out(), bytes).map_err(err("Cannot write the image"))?;
    Ok(Some("Same pixels, packed better".into()))
}

/// Puts a JPG without the finest details in place of the new one if it is smaller. It is, if the original was already small.
pub fn thinner_jpeg(job: &Job) -> Res<()> {
    let data = std::fs::read(job.src).map_err(err("Cannot open the file"))?;
    let strip = job.settings.on(crate::settings::Flag::Strip);
    let small = super::pool(job.settings).install(|| super::jpegopt::thin(&data, strip, job.quality()));
    let now = std::fs::metadata(job.out()).map_or(u64::MAX, |m| m.len());
    match small.filter(|s| (s.len() as u64) < now) {
        Some(bytes) => std::fs::write(job.out(), bytes).map_err(err("Cannot write the image")),
        None => Ok(()),
    }
}

/// Writes one picture with the size and the limit from the options.
/// Returns the quality that a size limit led to, for formats that have one.
pub fn save_fitted(job: &Job, pic: &mut Pic, out: &Path) -> Res<Option<u32>> {
    let (w, h) = job.options.fit(pic.img.width(), pic.img.height(), false);
    if (w, h) != (pic.img.width(), pic.img.height()) {
        pic.img = super::pool(job.settings).install(|| resize::exact(&pic.img, w, h));
    }
    let limit = job.options.limit_bytes();
    let lossy = matches!(job.to.id, "jpg" | "webp" | "avif") || (job.shrinks() && job.to.id == "png");
    if limit == 0 {
        return save_as(job, pic, out, start_quality(job)).map(|_| None);
    }
    // Several tries at once find the quality in fewer rounds. Large pictures need much memory for each one.
    let tries = if pic.img.width() as u64 * pic.img.height() as u64 > 12_000_000 { 3 } else { 6 }.min(job.threads()) as u32;
    if job.to.id == "jpg" {
        // All tries read the same pixels.
        pic.img = to_8bit(flatten(match_light(std::mem::take(&mut pic.img), false)), true);
    }
    let first = &*pic;
    let folder = job.temp("tries");
    std::fs::create_dir_all(&folder).map_err(err("Cannot write the image"))?;
    let file = |quality: u32| folder.join(format!("{}-{quality}.{}", out.file_stem().unwrap_or_default().to_string_lossy(), job.to.id));
    // Writes the picture once for each quality, and returns the sizes.
    let write = |qualities: &[u32], img: &DynamicImage| -> Res<Vec<u64>> {
        let one = |quality: u32| {
            job.check()?;
            let path = file(quality);
            if job.to.id == "jpg" {
                write_jpeg(job.settings, img, first, quality, fine(job, quality), &path)?;
            } else {
                let mut copy = Pic { img: img.clone(), icc: first.icc.clone(), exif: first.exif.clone() };
                save_as(job, &mut copy, &path, quality)?;
            }
            Ok(std::fs::metadata(&path).map_or(0, |m| m.len()))
        };
        super::side_by_side(qualities.len(), qualities.len(), |i| one(qualities[i]))
    };
    let keep = |quality: u32| {
        std::fs::rename(file(quality), out).map_err(err("Cannot write the image"))?;
        Ok(lossy.then_some(quality))
    };
    let best = start_quality(job);
    // The highest quality from `low`, which fits, up to `high`, which does not.
    let highest = |mut low: u32, mut high: u32, img: &DynamicImage| -> Res<Option<u32>> {
        while high > low + 1 {
            let count = tries.min(high - low - 1);
            let steps: Vec<u32> = (1..=count).map(|i| low + (high - low) * i / (count + 1)).collect();
            let sizes = write(&steps, img)?;
            for (step, size) in steps.into_iter().zip(sizes) {
                if size > limit {
                    high = step;
                    break;
                }
                low = step;
            }
        }
        keep(low)
    };
    let mut quality = best;
    let mut size = write(&[quality], &first.img)?[0];
    if size <= limit {
        return keep(quality);
    }
    // Lower quality comes first, down to a level that still looks fine. Then the picture gets smaller.
    if lossy {
        quality = 40;
        size = write(&[quality], &first.img)?[0];
        if size <= limit {
            return highest(quality, best.max(quality + 1), &first.img);
        }
    }
    let mut side = first.img.width().max(first.img.height());
    for _ in 0..12 {
        side = ((side as f64 * (limit as f64 / size.max(1) as f64).sqrt().min(1.0) * 0.96) as u32).max(1);
        let small = super::pool(job.settings).install(|| resize::within(&first.img, side));
        size = write(&[quality], &small)?[0];
        if size <= limit {
            // A file that is much smaller than the limit can keep more detail.
            if !lossy || size >= limit * 3 / 4 {
                return keep(quality);
            }
            return if write(&[best], &small)?[0] <= limit { keep(best) } else { highest(quality, best.max(quality + 1), &small) };
        }
    }
    Err(format!("Cannot make this picture smaller than {}", job.options.limit_text()))
}

/// Photos from a camera hold half the color detail, so keeping all of it would waste space.
fn fine(job: &Job, quality: u32) -> bool {
    quality >= if job.shrinks() { 90 } else { 60 }
}

/// The quality to begin with.
fn start_quality(job: &Job) -> u32 {
    match job.options.quality {
        // A size limit needs a lower quality anyway.
        0 if job.shrinks() && job.to.id == "png" => 100,
        0 if job.to.id == "jpg" && job.options.limit_bytes() > 0 => 92,
        _ => job.quality(),
    }
}

/// Writes one picture. Takes the pixels out of `pic`.
fn save_as(job: &Job, pic: &mut Pic, out: &Path, quality: u32) -> Res<()> {
    let bad = err::<image::ImageError>("Cannot write the image");
    let to = job.to.id;
    let img = match_light(std::mem::take(&mut pic.img), matches!(to, "exr" | "hdr"));

    if to == "webp" && (img.width() > 16383 || img.height() > 16383) {
        return Err("WebP allows at most 16383 pixels per side".into());
    }
    if to == "webp" && quality >= 100 {
        let img = to_8bit(img, false);
        let (size, has_alpha) = ((img.width(), img.height()), img.color().has_alpha());
        let bytes = webp::write(&super::pool(job.settings), img.as_bytes(), has_alpha, (size.0 as usize, size.1 as usize));
        std::fs::write(out, &bytes).map_err(err("Cannot write the image"))?;
        // The other writer is slower, and better only in small pictures and in simple drawings.
        let count = size.0 as usize * size.1 as usize;
        if engines().ffmpeg && (count < 300_000 || bytes.len() < count / 10) {
            let raw = job.temp(&format!("{}.raw", out.file_stem().unwrap_or_default().to_string_lossy()));
            std::fs::write(&raw, img.as_bytes()).map_err(err("Cannot write the image"))?;
            media::smaller_webp(job, media::raw_input(&raw, size, has_alpha), out)?;
            let _ = std::fs::remove_file(&raw);
        }
        return finish_webp(out, pic, size, has_alpha).map_err(err("Cannot write the image"));
    }
    if to == "avif" || to == "webp" {
        let raw = job.temp(&format!("{}.raw", out.file_stem().unwrap_or_default().to_string_lossy()));
        let img = to_8bit(img, false);
        let (size, has_alpha) = ((img.width(), img.height()), img.color().has_alpha());
        std::fs::write(&raw, img.as_bytes()).map_err(err("Cannot write the image"))?;
        let input = media::raw_input(&raw, size, has_alpha);
        if to == "webp" {
            drop(img);
            media::still_webp(job, input, has_alpha, quality, out)?;
            return finish_webp(out, pic, size, has_alpha).map_err(err("Cannot write the image"));
        }
        drop(img);
        let quality = if job.shrinks() { media::smaller_avif(quality) } else { quality };
        return media::still_avif(job, input, has_alpha, quality, size.0 as usize * size.1 as usize, out);
    }

    if to == "jpg" {
        return write_jpeg(job.settings, &to_8bit(flatten(img), true), pic, quality, fine(job, quality), out);
    }
    let img = if to == "png" && quality < 100 && job.shrinks() {
        let mut few = to_8bit(img, false).into_rgba8();
        let (colors, spread) = (media::color_count(quality) as usize, media::color_spread(quality));
        // The same color for all similar pixels is a little less exact, but smaller in some drawings.
        let mut simple = few.clone();
        super::pool(job.settings).install(|| rayon::join(|| palette::reduce(&mut few, colors, spread, true), || palette::reduce(&mut simple, colors, spread, false)));
        // Own threads, because the shared ones are only for short steps.
        let (a, b) = std::thread::scope(|s| {
            let other = s.spawn(|| small_png(job, simple.into(), pic));
            (small_png(job, few.into(), pic), other.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
        });
        return std::fs::write(out, if b.len() < a.len() { b } else { a }).map_err(err("Cannot write the image"));
    } else {
        img
    };
    if to == "png"
        && img.color().bytes_per_pixel() / img.color().channel_count() < 4
    {
        let bytes = small_png(job, img, pic);
        return std::fs::write(out, bytes).map_err(err("Cannot write the image"));
    }
    let mut w = BufWriter::with_capacity(1 << 18, File::create(out).map_err(err("Cannot write the image"))?);
    files::write(img, pic, to, &mut w).ok_or("Unknown image format")?.map_err(bad)?;
    w.flush().map_err(err("Cannot write the image"))
}

/// Adds the color profile and EXIF to a WebP file.
fn finish_webp(path: &Path, pic: &Pic, size: (u32, u32), alpha: bool) -> std::io::Result<()> {
    if pic.icc.is_none() && pic.exif.is_none() {
        return Ok(());
    }
    let old = std::fs::read(path)?;
    let mut chunks = vec![];
    let mut at = 12;
    while at + 8 <= old.len() {
        let length = u32::from_le_bytes([old[at + 4], old[at + 5], old[at + 6], old[at + 7]]) as usize;
        let end = (at + 8 + length).min(old.len());
        if &old[at..at + 4] != b"VP8X" {
            chunks.push((&old[at..at + 4], &old[at + 8..end]));
        }
        at = end + length % 2;
    }
    let (icc, exif) = (pic.icc.as_deref(), pic.exif.as_deref());
    let flags = (icc.is_some() as u8) << 5 | (alpha as u8) << 4 | (exif.is_some() as u8) << 3;
    let mut head = vec![flags, 0, 0, 0];
    head.extend_from_slice(&(size.0 - 1).to_le_bytes()[..3]);
    head.extend_from_slice(&(size.1 - 1).to_le_bytes()[..3]);
    let mut all: Vec<(&[u8], &[u8])> = vec![(b"VP8X", &head)];
    all.extend(icc.map(|p| (&b"ICCP"[..], p)));
    all.extend(chunks);
    all.extend(exif.map(|e| (&b"EXIF"[..], e)));
    let mut new = b"RIFF\0\0\0\0WEBP".to_vec();
    for (name, data) in all {
        new.extend_from_slice(name);
        new.extend_from_slice(&(data.len() as u32).to_le_bytes());
        new.extend_from_slice(data);
        new.resize(new.len() + data.len() % 2, 0);
    }
    let length = new.len() as u32 - 8;
    new[4..8].copy_from_slice(&length.to_le_bytes());
    std::fs::write(path, new)
}

/// Writes a JPG with Huffman tables made for this picture. They make the file smaller without any loss.
fn write_jpeg(settings: &Settings, img: &DynamicImage, pic: &Pic, quality: u32, fine: bool, out: &Path) -> Res<()> {
    let (Ok(w), Ok(h)) = (u16::try_from(img.width()), u16::try_from(img.height())) else {
        return Err("JPG allows at most 65535 pixels per side".into());
    };
    // Half the color detail saves little in photos, and it harms drawings more than a lower quality does.
    let bytes = super::pool(settings).install(|| jpeg::write(img.as_bytes(), !img.color().has_color(), (w, h), quality, fine, pic.exif.as_deref(), pic.icc.as_deref()));
    std::fs::write(out, bytes).map_err(err("Cannot write the image"))
}

/// A PNG with the same pixels in fewer bytes: without a channel that says nothing, or with a palette if there are few colors.
fn small_png(job: &Job, img: DynamicImage, pic: &Pic) -> Vec<u8> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut channels = img.color().channel_count() as usize;
    let mut deep = img.color().bytes_per_pixel() as usize / channels;
    let mut pixels = img.into_bytes();
    // Only short steps go to the shared threads. A thread that waits there takes other work, and a whole picture would hold it up.
    let pool = super::pool(job.settings);
    (pixels, channels, deep) = pool.install(|| {
        if deep == 2 && pixels.par_chunks_exact(2).all(|v| v[0] == v[1]) {
            pixels = pixels.par_chunks_exact(2).map(|v| v[0]).collect();
            deep = 1;
        } else if deep == 2 {
            // PNG stores the high byte first.
            pixels.par_chunks_exact_mut(2).for_each(|v| v.swap(0, 1));
        }
        let solid = || pixels.par_chunks_exact(channels * deep).all(|p| p[(channels - 1) * deep..].iter().all(|v| *v == 255));
        if channels % 2 == 0 && if channels * deep == 4 { paint::is_solid(&pixels) } else { solid() } {
            pixels = paint::keep(&pixels, channels * deep, (channels - 1) * deep);
            channels -= 1;
        }
        // A color profile belongs to color pixels.
        if channels == 3 && pic.icc.is_none() && paint::is_gray(&pixels, deep) {
            pixels = paint::keep(&pixels, 3 * deep, deep);
            channels = 1;
        }
        (pixels, channels, deep)
    });
    // The filtered rows of one form of the picture. A large picture gets one try only.
    let form = |kind: u8, bits: usize, pixels: &[u8]| {
        let most = if job.shrinks() { 3 } else if pixels.len() < 3 << 19 { 2 } else { 1 };
        let samples = match kind { 2 => 3, 4 => 2, 6 => 4, _ => 1 };
        pool.install(|| pack::best_rows(pixels, (w * samples * bits).div_ceil(8), (samples * bits).div_ceil(8), kind == 3, most))
    };
    let whole = |kind: u8, bits: usize, colors: &[[u8; 4]], (quick, rows): &(usize, Vec<u8>)| {
        let mut out = pack::PNG.to_vec();
        let head = [&(w as u32).to_be_bytes()[..], &(h as u32).to_be_bytes(), &[bits as u8, kind, 0, 0, 0]].concat();
        pack::png_chunk(&mut out, b"IHDR", &head);
        if let Some(icc) = &pic.icc {
            pack::png_chunk(&mut out, b"iCCP", &[&b"icc\0\0"[..], &pack::zlib(icc, 12)].concat());
        }
        if kind == 3 {
            pack::png_chunk(&mut out, b"PLTE", &colors.iter().flat_map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>());
            let clear: Vec<u8> = colors.iter().map(|c| c[3]).take_while(|a| *a != 255).collect();
            if !clear.is_empty() {
                pack::png_chunk(&mut out, b"tRNS", &clear);
            }
        }
        if let Some(exif) = &pic.exif {
            pack::png_chunk(&mut out, b"eXIf", exif);
        }
        // The highest level does not always give the smallest file, so a file that the user wants small gets several.
        // Others do too if few of their bytes repeat, which the quick test shows. Level 9 is often better for them.
        // Level 11 pays off for palettes and for long data, which is cut into pieces.
        let long = rows.len() > 9 << 19;
        let levels: &[i32] = if job.shrinks() {
            &[9, 10, 11, 12]
        } else if deep == 2 {
            &[9, 10, 11]
        } else {
            match (long || kind == 3, kind != 3 && *quick > rows.len() / 100 * 54) {
                (false, false) => &[10],
                (false, true) => &[9, 10],
                (true, true) => &[9, 11],
                (true, false) => &[11],
            }
        };
        let mut packed = pack::zlib_in(&pool, rows, levels, !long || deep == 2 && rows.len() < 32 << 20);
        // A drawing that gets this small takes little time, so all levels get a try.
        if !job.shrinks() && packed.len() < rows.len() / 30 {
            packed = pack::zlib_in(&pool, rows, &[9, 10, 11, 12], false);
        }
        pack::png_chunk(&mut out, b"IDAT", &packed);
        pack::png_chunk(&mut out, b"IEND", &[]);
        out
    };
    // A palette holds colors, so gray pixels with their own profile keep their form.
    let few = (deep == 1 && !(channels < 3 && pic.icc.is_some())).then(|| pool.install(|| palette::list(&pixels, channels, w))).flatten();
    let smallest = |(kind, bits, tries): &(u8, usize, Vec<(usize, Vec<u8>)>), colors: &[[u8; 4]]| {
        tries.iter().map(|rows| whole(*kind, *bits, colors, rows)).min_by_key(Vec::len).unwrap_or_default()
    };
    let plain = || ([0, 4, 2, 6][channels - 1], deep * 8, form([0, 4, 2, 6][channels - 1], deep * 8, &pixels));
    let Some((colors, places)) = few else { return smallest(&plain(), &[]) };
    let small = job.shrinks() || w * h < 1 << 16;
    let mut lists = vec![(colors, places)];
    if lists[0].0.len() > 2 {
        let other = pool.install(|| palette::neighbors(&lists[0].0, &lists[0].1, w, if small { 50 } else { 1 }));
        // Only a picture that the user wants small, or a very small one, gets the full test of both orders.
        if small { lists.push(other) } else { lists = vec![other] }
    }
    let forms_of = |i: usize, (colors, places): &(Vec<[u8; 4]>, Vec<u8>)| {
        let mut forms = vec![(3, 8, form(3, 8, places))];
        // Small pictures can be smaller without a palette, and fewer bits are not always better.
        if i == 0 && (channels == 1 || w * h < 1 << 16) {
            forms.push(plain());
        }
        if colors.len() <= 16 {
            let bits = match colors.len() { 0..=2 => 1, 3..=4 => 2, _ => 4 };
            let joined: Vec<u8> = places
                .chunks(w)
                .flat_map(|row| row.chunks(8 / bits).map(|p| p.iter().enumerate().fold(0, |byte, (i, v)| byte | v << (8 - bits * (i + 1)))))
                .collect();
            forms.push((3, bits, form(3, bits, &joined)));
        }
        // A quick test finds the best form.
        if !small && forms.len() > 1 {
            let sizes: Vec<usize> = forms.iter().map(|f| pool.install(|| pack::deflate(&f.2[0].1, 5)).len()).collect();
            let best = (0..forms.len()).min_by_key(|i| sizes[*i]).unwrap_or(0);
            forms = vec![forms.swap_remove(best)];
        }
        forms
    };
    let mut all: Vec<_> = lists.iter().enumerate().flat_map(|(i, list)| forms_of(i, list).into_iter().map(|f| (&list.0[..], f))).collect();
    // The highest levels take long for a large picture, so only the forms that are close in a quick test get them.
    if job.shrinks() && all.len() > 1 && w * h > 1 << 18 {
        let sizes: Vec<usize> = all.iter().map(|(_, f)| f.2.iter().map(|t| pool.install(|| pack::deflate(&t.1, 9)).len()).min().unwrap_or(usize::MAX)).collect();
        let close = sizes.iter().min().map_or(0, |s| s + s / 33);
        let mut sizes = sizes.into_iter();
        all.retain(|_| sizes.next().is_some_and(|s| s <= close));
    }
    std::thread::scope(|s| {
        let made: Vec<_> = all.iter().map(|(colors, form)| s.spawn(|| smallest(form, colors))).collect();
        made.into_iter().map(|m| m.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).min_by_key(Vec::len).unwrap_or_default()
    })
}

/// The size in points of the page that a picture becomes, or nothing if it becomes several pages or its size is unknown.
pub fn page_size(path: &Path) -> Option<(f64, f64)> {
    use std::io::Read;
    let kind = sniff(path);
    // An icon holds one picture in several sizes, and the largest one becomes the page.
    if is_animated(path, kind) || kind == Some(ImageFormat::Tiff) && wic_frame_count(path).is_ok_and(|n| n > 1) {
        return None;
    }
    let (w, h, ..) = header(path)?;
    let mut start = vec![];
    if kind == Some(ImageFormat::Jpeg) {
        // The header can hold a small picture and a color profile.
        File::open(path).ok()?.take(1 << 20).read_to_end(&mut start).ok()?;
    }
    Some(pdf::picture_size((w, h), Some(&start[..]).filter(|s| !s.is_empty())))
}

/// A JPEG copy of a picture on white, with its size. If it is much smaller than `limit`, each pixel becomes a square of
/// several pixels, so that the PDF renderer does not blur it.
pub fn small_jpeg(path: &Path, limit: u32) -> Option<(Vec<u8>, u32, u32)> {
    let mut img = flatten(to_8bit(look(path, limit, 0.0)?, false)).to_rgb8();
    let times = limit / img.width().max(img.height()).max(1);
    if times > 1 {
        img = image::imageops::resize(&img, img.width() * times, img.height() * times, image::imageops::FilterType::Nearest);
    }
    let (w, h) = img.dimensions();
    let size = (w.try_into().ok()?, h.try_into().ok()?);
    let bytes = super::pool(&Settings::default()).install(|| jpeg::write(&img, false, size, 92, true, None, None));
    super::end_pools();
    Some((bytes, w, h))
}

/// Writes the pictures of a file into a new PDF, one per page.
pub fn to_pdf(job: &Job, out: impl Write + Send) -> Res<Option<String>> {
    let src = job.src;
    let kind = sniff(src);
    let animated = is_animated(src, kind);
    let write = err::<std::io::Error>("Cannot write the PDF");
    let mut doc = pdf::Writer::new(out).map_err(&write)?;
    if kind == Some(ImageFormat::Jpeg) {
        let bytes = std::fs::read(src).map_err(err("Cannot open the file"))?;
        let strip = job.settings.on(crate::settings::Flag::Strip);
        if super::pool(job.settings).install(|| doc.jpeg_page(bytes, strip)).map_err(&write)? {
            doc.finish().map_err(&write)?;
            return Ok(Some("Same pixels as the JPG".into()));
        }
    }
    let total = each_picture(job, src, kind, animated, &mut |i, total, pic| {
        pic.img = match_light(std::mem::take(&mut pic.img), false);
        super::pool(job.settings).install(|| doc.picture_page(pic)).map_err(&write)?;
        (job.progress)((i + 1) as f32 / total as f32);
        Ok(())
    })?;
    doc.finish().map_err(&write)?;
    Ok((total > 1).then(|| format!("{total} pages")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_round_trip_is_exact_at_8_bits() {
        let img: DynamicImage =
            image::RgbImage::from_fn(256, 1, |x, _| image::Rgb([x as u8, 255 - x as u8, (x * 7 % 256) as u8])).into();
        let back = match_light(match_light(img.clone(), true), false);
        assert_eq!(back.to_rgb8(), img.to_rgb8());
    }

    #[test]
    fn svg_shows_shapes_and_text() {
        let file = std::env::temp_dir().join(format!("morphite-svg-{}.svg", std::process::id()));
        std::fs::write(
            &file,
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50"><rect width="50" height="50" fill="#f00" fill-opacity=".5"/><text x="55" y="40" font-size="40" font-family="Arial" fill="#00f">A</text></svg>"##,
        )
        .unwrap();
        let img = draw_svg(&file).unwrap().to_rgba8();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(img.dimensions(), (2048, 1024));
        assert_eq!(img.get_pixel(500, 500).0, [255, 0, 0, 128]);
        assert_eq!(img.get_pixel(2040, 10).0[3], 0);
        // A letter without a font would leave this half empty.
        let blue = img.enumerate_pixels().filter(|(x, _, p)| *x > 1024 && p.0 == [0, 0, 255, 255]).count();
        assert!(blue > 20_000, "{blue} blue pixels");
    }

    #[test]
    fn transparent_becomes_white() {
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([9, 9, 9, 0]));
        assert_eq!(flatten(img.into()).to_rgb8().get_pixel(0, 0).0, [255; 3]);
    }
}
