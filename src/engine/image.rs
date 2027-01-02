//! Image conversion. Uses the `image` crate first, then the Windows codecs, then FFmpeg.

use super::{Job, Res, engines, err, media, pdf, process};
use crate::formats::Family;
use image::codecs::{bmp, gif, hdr, ico, openexr, png, qoi, tga, tiff, webp};
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ExtendedColorType, GenericImageView, ImageDecoder, ImageEncoder, ImageFormat, ImageReader};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::HSTRING;

/// A decoded picture with the metadata that travels with it.
pub struct Pic {
    pub img: DynamicImage,
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
}

impl Pic {
    pub fn new(img: DynamicImage) -> Self {
        Pic { img, icc: None, exif: None }
    }
}

pub fn convert(job: &Job) -> Res<Option<String>> {
    if job.to.family == Family::Video {
        return media::convert(job);
    }
    let kind = sniff(job.src);
    let animated = is_animated(job.src, kind);
    if animated && engines().ffmpeg && matches!(job.to.id, "gif" | "webp" | "png" | "avif") {
        return media::animation(job);
    }
    if job.to.id == "pdf" {
        return to_pdf(job, job.src, &job.out());
    }

    let mut note = None;
    let total = each_picture(job, job.src, kind, animated, &mut |i, total, pic| {
        let out = if total == 1 { job.out() } else { job.out_part(&number(i + 1, total)) };
        if job.settings.on(crate::settings::Flag::Strip) {
            pic.exif = None;
        }
        if is_deep(&pic.img) && matches!(job.to.id, "webp" | "avif" | "bmp" | "tga" | "qoi" | "ico" | "gif" | "jpg") {
            note = Some("Reduced to 8 bits per channel".to_string());
        }
        // The recommended quality tries to stay below the size of the original. The size of a drawing says nothing.
        let room = if job.from.id == "svg" { u64::MAX } else { std::fs::metadata(job.src).map_or(u64::MAX, |m| m.len()) };
        let chosen = save_fitted(job, pic, &out, room / total.max(1) as u64)?;
        note = note.take().or(chosen);
        (job.progress)((i + 1) as f32 / total as f32);
        Ok(())
    })?;
    if total > 1 {
        note = Some(format!("{total} frames, one file each"));
    }
    Ok(note)
}

/// Pads page numbers so that files sort in order.
pub fn number(n: usize, total: usize) -> String {
    format!("{n:0width$}", width = total.to_string().len())
}

/// True for more than 8 bits per channel.
fn is_deep(img: &DynamicImage) -> bool {
    use DynamicImage::*;
    !matches!(img, ImageLuma8(_) | ImageLumaA8(_) | ImageRgb8(_) | ImageRgba8(_))
}

/// Reads the format from the file content, because extensions can be wrong.
fn sniff(path: &Path) -> Option<ImageFormat> {
    ImageReader::open(path).ok()?.with_guessed_format().ok()?.format()
}

fn open(path: &Path) -> Res<BufReader<File>> {
    Ok(BufReader::with_capacity(1 << 18, File::open(path).map_err(err("Cannot open the file"))?))
}

fn is_animated(path: &Path, kind: Option<ImageFormat>) -> bool {
    let Ok(file) = open(path) else { return false };
    match kind {
        Some(ImageFormat::Gif) => {
            gif::GifDecoder::new(file).is_ok_and(|d| d.into_frames().take(2).filter(Result::is_ok).count() > 1)
        }
        Some(ImageFormat::WebP) => webp::WebPDecoder::new(file).is_ok_and(|d| d.has_animation()),
        Some(ImageFormat::Png) => png::PngDecoder::new(file).is_ok_and(|d| d.is_apng().unwrap_or(false)),
        _ => false,
    }
}

type OnPicture<'a> = &'a mut dyn FnMut(usize, usize, &mut Pic) -> Res<()>;

/// Calls `f` with every frame or page. Only one picture is in memory at a time.
fn each_picture(job: &Job, src: &Path, kind: Option<ImageFormat>, animated: bool, f: OnPicture) -> Res<usize> {
    if animated {
        let count = frames(src, kind)?.count();
        for (i, frame) in frames(src, kind)?.enumerate() {
            job.check()?;
            let buffer = frame.map_err(err("Cannot read the image"))?.into_buffer();
            f(i, count, &mut Pic::new(DynamicImage::ImageRgba8(buffer)))?;
        }
        return Ok(count);
    }
    match crate::formats::detect(src).map_or("", |f| f.id) {
        "svg" => {
            f(0, 1, &mut Pic::new(draw_svg(src)?))?;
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
    match decode(src) {
        Ok(mut pic) => f(0, 1, &mut pic).map(|_| 1),
        Err(first) => each_wic_frame(job, src, f)
            .or_else(|_| ffmpeg_picture(job, src, f))
            .map_err(|_| format!("Cannot read the image: {first}")),
    }
}

fn frames(path: &Path, kind: Option<ImageFormat>) -> Res<image::Frames<'static>> {
    let bad = err("Cannot read the image");
    let file = open(path)?;
    Ok(match kind {
        Some(ImageFormat::Gif) => gif::GifDecoder::new(file).map_err(bad)?.into_frames(),
        Some(ImageFormat::WebP) => webp::WebPDecoder::new(file).map_err(bad)?.into_frames(),
        _ => png::PngDecoder::new(file).and_then(|d| d.apng()).map_err(bad)?.into_frames(),
    })
}

/// Decodes with the `image` crate. The EXIF rotation is applied to the pixels.
pub fn decode(path: &Path) -> image::ImageResult<Pic> {
    let mut reader = ImageReader::open(path)?;
    if reader.format() != Some(ImageFormat::Tga) {
        reader = reader.with_guessed_format()?;
    }
    reader.no_limits();
    let mut decoder = reader.into_decoder()?;
    let mut icc = decoder.icc_profile().ok().flatten();
    let mut exif = decoder.exif_metadata().ok().flatten();
    let orientation = exif
        .as_mut()
        .and_then(|chunk| Orientation::remove_from_exif_chunk(chunk))
        .or_else(|| decoder.orientation().ok())
        .unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    // The decoder turns CMYK into RGB, so a CMYK profile no longer describes the pixels.
    let space: &[u8] = if img.color().has_color() { b"RGB " } else { b"GRAY" };
    if icc.as_ref().is_some_and(|p| p.get(16..20) != Some(space)) {
        icc = None;
    }
    Ok(Pic { img, icc, exif })
}

/// Prepares a picture for the window background: at most `limit` pixels on a side, as 0xAARRGGBB.
pub fn backdrop(path: &Path, limit: (u32, u32), blur: f32) -> Option<(u32, u32, Vec<u32>)> {
    let windows_codec = || {
        let (factory, decoder) = wic_decoder(path).ok()?;
        unsafe { wic_frame(&factory, &decoder, 0) }.ok()
    };
    let img = decode(path).ok().or_else(windows_codec)?.img;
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
        Family::Image if from.id == "svg" => draw_svg(path).ok()?,
        Family::Image => {
            let windows_codec = || {
                let (factory, decoder) = wic_decoder(path).ok()?;
                Some(unsafe { wic_frame(&factory, &decoder, 0) }.ok()?.img)
            };
            let own = || decode(path).ok().map(|p| match_light(p.img, false));
            own().or_else(windows_codec).or_else(|| media::frame(path, 0.0, limit))?
        }
        Family::Video | Family::Audio => media::frame(path, second, limit)?,
        _ => return None,
    };
    Some(if img.width().max(img.height()) > limit { img.thumbnail(limit, limit) } else { img })
}

/// The width and height after rotation, the bits per channel, and the EXIF block.
pub fn header(path: &Path) -> Option<(u32, u32, u16, Option<Vec<u8>>)> {
    let own = || -> image::ImageResult<_> {
        let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
        let (w, h) = decoder.dimensions();
        let color = decoder.color_type();
        let exif = decoder.exif_metadata().ok().flatten();
        let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        use Orientation::*;
        let side = matches!(turn, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH);
        let (w, h) = if side { (h, w) } else { (w, h) };
        Ok((w, h, color.bits_per_pixel() / color.channel_count() as u16, exif))
    };
    let windows_codec = || unsafe {
        let (_, decoder) = wic_decoder(path).ok()?;
        let (mut w, mut h) = (0, 0);
        decoder.GetFrame(0).ok()?.GetSize(&mut w, &mut h).ok()?;
        Some((w, h, 0, None))
    };
    own().ok().or_else(windows_codec)
}

fn draw_svg(path: &Path) -> Res<DynamicImage> {
    use resvg::{tiny_skia, usvg};
    let data = std::fs::read(path).map_err(err("Cannot open the file"))?;
    let mut options = usvg::Options { resources_dir: path.parent().map(Path::to_path_buf), ..Default::default() };
    options.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_data(&data, &options).map_err(err("Cannot read the SVG"))?;
    // Small drawings are enlarged so that icons stay sharp.
    let longest = tree.size().width().max(tree.size().height());
    let scale = (2048.0 / longest).max(1.0);
    let (w, h) = (
        (tree.size().width() * scale).round().max(1.0) as u32,
        (tree.size().height() * scale).round().max(1.0) as u32,
    );
    let mut map = tiny_skia::Pixmap::new(w, h).ok_or("The SVG is too large")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut());
    let pixels = map
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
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

fn drop_opaque_alpha(img: DynamicImage) -> DynamicImage {
    match &img {
        DynamicImage::ImageRgba8(b) if b.pixels().all(|p| p[3] == 255) => img.to_rgb8().into(),
        DynamicImage::ImageRgba16(b) if b.pixels().all(|p| p[3] == 65535) => img.to_rgb16().into(),
        _ => img,
    }
}

/// Lets FFmpeg write a PNG, then reads that.
fn ffmpeg_picture(job: &Job, src: &Path, f: OnPicture) -> Res<usize> {
    let png = job.temp("decoded.png");
    let ffmpeg = process::ffmpeg().ok_or("FFmpeg is missing")?;
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-v", "error"]).args(media::input(src)).args(["-frames:v", "1", "-update", "1"]).arg(&png);
    process::run(job, &mut cmd, |_| {})?;
    let mut pic = decode(&png).map_err(err("Cannot read the image"))?;
    pic.img = drop_opaque_alpha(pic.img);
    f(0, 1, &mut pic)?;
    Ok(1)
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// High range files hold linear light. All other formats here hold sRGB values.
fn match_light(img: DynamicImage, want_float: bool) -> DynamicImage {
    let is_float = matches!(img, DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_));
    if is_float == want_float {
        return img;
    }
    let has_alpha = img.color().has_alpha();
    let mut buffer = img.to_rgba32f();
    for p in buffer.pixels_mut() {
        for c in &mut p.0[..3] {
            *c = if want_float { srgb_to_linear(*c) } else { linear_to_srgb(c.clamp(0.0, 1.0)) };
        }
    }
    let float = DynamicImage::ImageRgba32F(buffer);
    match (want_float, has_alpha) {
        (true, true) => float,
        (true, false) => float.to_rgb32f().into(),
        (false, true) => float.to_rgba16().into(),
        (false, false) => float.to_rgb16().into(),
    }
}

/// Puts transparent pixels on white, for formats that have no transparency.
fn flatten(img: DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return img;
    }
    if is_deep(&img) {
        let mut b = img.to_rgba16();
        for p in b.pixels_mut() {
            let a = p[3] as u64;
            for c in &mut p.0[..3] {
                *c = ((*c as u64 * a + 65535 * (65535 - a) + 32767) / 65535) as u16;
            }
        }
        DynamicImage::ImageRgba16(b).to_rgb16().into()
    } else {
        let mut b = img.to_rgba8();
        for p in b.pixels_mut() {
            let a = p[3] as u32;
            for c in &mut p.0[..3] {
                *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
            }
        }
        DynamicImage::ImageRgba8(b).to_rgb8().into()
    }
}

/// Reduces to 8 bits. Gray stays gray when `keep_gray` is set.
fn to_8bit(img: DynamicImage, keep_gray: bool) -> DynamicImage {
    let c = img.color();
    match (c.has_color() || !keep_gray, c.has_alpha()) {
        (false, false) => img.into_luma8().into(),
        (false, true) => img.into_luma_alpha8().into(),
        (true, false) => img.into_rgb8().into(),
        (true, true) => img.into_rgba8().into(),
    }
}

/// Makes the picture smaller, so that its longer side has at most `side` pixels.
pub fn shrink(img: DynamicImage, side: u32) -> DynamicImage {
    if side == 0 || img.width().max(img.height()) <= side {
        return img;
    }
    img.resize(side, side, image::imageops::FilterType::Lanczos3)
}

/// The score to reach, on the scale of SSIMULACRA 2: 70 is high, 80 is very high and 90 is visually lossless.
const GOOD: f64 = 80.0;
/// A file that is larger than the original may go down to this score.
const FAIR: f64 = 70.0;

/// Up to 16 pieces from all over the picture, side by side. Transparent parts become white.
fn pieces(img: &DynamicImage) -> image::RgbImage {
    const SIDE: u32 = 128;
    let (w, h) = img.dimensions();
    if w <= SIDE * 4 && h <= SIDE * 4 {
        return flatten(to_8bit(img.clone(), false)).into_rgb8();
    }
    let (across, down) = ((w / SIDE).clamp(1, 4), (h / SIDE).clamp(1, 4));
    let (tile_w, tile_h) = (SIDE.min(w), SIDE.min(h));
    let mut all = image::RgbImage::new(across * tile_w, down * tile_h);
    for (row, column) in (0..down).flat_map(|r| (0..across).map(move |c| (r, c))) {
        // The middle of each part of the picture.
        let x = (w as u64 * (2 * column + 1) as u64 / (2 * across) as u64) as u32;
        let y = (h as u64 * (2 * row + 1) as u64 / (2 * down) as u64) as u32;
        let (x, y) = (x.saturating_sub(tile_w / 2).min(w - tile_w), y.saturating_sub(tile_h / 2).min(h - tile_h));
        let piece = flatten(to_8bit(img.crop_imm(x, y, tile_w, tile_h), false)).into_rgb8();
        image::imageops::replace(&mut all, &piece, (column * tile_w) as i64, (row * tile_h) as i64);
    }
    all
}

/// How close two pictures look to a person. 100 is equal.
fn score(a: &image::RgbImage, b: &image::RgbImage) -> Option<f64> {
    use ssimulacra2::{ColorPrimaries, Rgb, TransferCharacteristic, compute_frame_ssimulacra2};
    let picture = |i: &image::RgbImage| {
        let data = i.pixels().map(|p| p.0.map(|v| v as f32 / 255.0)).collect();
        let (w, h) = (i.width() as usize, i.height() as usize);
        Rgb::new(data, w, h, TransferCharacteristic::SRGB, ColorPrimaries::BT709).ok()
    };
    if a.dimensions() != b.dimensions() {
        return None;
    }
    compute_frame_ssimulacra2(picture(a)?, picture(b)?).ok()
}

/// Finds out how a picture looks at each quality, with pieces of it.
struct Trial<'a> {
    job: &'a Job<'a>,
    pieces: image::RgbImage,
    png: std::path::PathBuf,
    /// Quality, score and bytes.
    known: Vec<(u32, f64, u64)>,
}

impl<'a> Trial<'a> {
    /// Returns nothing if the picture is too small to measure.
    fn new(job: &'a Job, img: &DynamicImage) -> Option<Trial<'a>> {
        let pieces = pieces(img);
        if pieces.width() < 16 || pieces.height() < 16 {
            return None;
        }
        let png = job.temp("pieces.png");
        if job.to.id != "jpg" {
            let file = BufWriter::new(File::create(&png).ok()?);
            let encoder = png::PngEncoder::new_with_quality(file, png::CompressionType::Fast, png::FilterType::Adaptive);
            pieces.write_with_encoder(encoder).ok()?;
        }
        Some(Trial { job, pieces, png, known: vec![] })
    }

    /// The score and the bytes at a quality.
    fn at(&mut self, quality: u32) -> Res<(f64, u64)> {
        if let Some(k) = self.known.iter().find(|k| k.0 == quality) {
            return Ok((k.1, k.2));
        }
        self.job.check()?;
        let to = self.job.to;
        let out = self.job.temp(&format!("trial.{}", to.exts[0]));
        match to.id {
            "jpg" => write_jpeg(&self.pieces.clone().into(), &Pic::new(DynamicImage::new_rgb8(1, 1)), quality, &out)?,
            "webp" => media::still_webp(self.job, &self.png, false, quality, &out)?,
            _ => media::still_avif(self.job, &self.png, false, quality, &out)?,
        }
        let bytes = std::fs::metadata(&out).map_or(0, |m| m.len());
        let back = if to.id == "avif" {
            let png = self.job.temp("trial.png");
            media::to_png(self.job, &out, &png)?;
            image::open(&png)
        } else {
            image::open(&out)
        };
        let back = back.map_err(err("Cannot read the image"))?.into_rgb8();
        let score = score(&self.pieces, &back).ok_or("Cannot measure the picture")?;
        self.known.push((quality, score, bytes));
        Ok((score, bytes))
    }

    /// The lowest quality that reaches `goal`, or the highest one that makes sense.
    fn find(&mut self, goal: f64) -> Res<u32> {
        let (mut low, mut high) = if self.job.to.id == "avif" { (40, 95) } else { (60, 95) };
        while high - low > 2 {
            let middle = (low + high) / 2;
            if self.at(middle)?.0 >= goal { high = middle } else { low = middle }
        }
        Ok(high)
    }
}

/// The quality for pages and for pictures that are too small to measure.
fn usual_quality(to: &str) -> u32 {
    if to == "avif" { 75 } else { 90 }
}

/// Writes the smallest file that still looks the same at normal size. A result above `room` bytes may lose a little
/// more. Returns the quality.
fn save_recommended(job: &Job, pic: &mut Pic, out: &Path, room: u64) -> Res<String> {
    let mut trial = Trial::new(job, &pic.img);
    let mut quality = match &mut trial {
        Some(t) => t.find(GOOD)?,
        None => usual_quality(job.to.id),
    };
    if job.to.id == "webp"
        && let Some(t) = &mut trial
    {
        // Drawings and screenshots are often smaller without any loss. Lossy WebP also has too few colors for some.
        let (reached, lossy) = t.at(quality)?;
        if reached < FAIR || t.at(100)?.1 <= lossy {
            quality = 100;
        }
    }
    let mut first = Pic { img: pic.img.clone(), icc: pic.icc.clone(), exif: pic.exif.clone() };
    save_as(job, pic, out, quality)?;
    let size = std::fs::metadata(out).map_or(0, |m| m.len());
    if size > room
        && quality < 100
        && let Some(t) = &mut trial
    {
        let lower = t.find(FAIR)?;
        if lower < quality {
            quality = lower;
            save_as(job, &mut first, out, quality)?;
        }
    }
    Ok(if quality == 100 { "Lossless".into() } else { format!("Quality {quality}") })
}

/// Writes one picture with the size and the limit from the options. Returns the quality, if it was chosen here.
fn save_fitted(job: &Job, pic: &mut Pic, out: &Path, room: u64) -> Res<Option<String>> {
    pic.img = shrink(std::mem::take(&mut pic.img), job.options.side);
    let limit = job.options.limit_bytes();
    let lossy = matches!(job.to.id, "jpg" | "webp" | "avif");
    if limit == 0 {
        if lossy && job.options.quality == 0 && job.recommended() && (job.to.id == "jpg" || engines().ffmpeg) {
            return save_recommended(job, pic, out, room).map(Some);
        }
        return save(job, pic, out).map(|_| None);
    }
    let first = Pic { img: pic.img.clone(), icc: pic.icc.clone(), exif: pic.exif.clone() };
    let write = |quality: u32, side: u32| -> Res<u64> {
        job.check()?;
        let img = shrink(first.img.clone(), side);
        let mut copy = Pic { img, icc: first.icc.clone(), exif: first.exif.clone() };
        save_as(job, &mut copy, out, quality)?;
        Ok(std::fs::metadata(out).map_or(0, |m| m.len()))
    };
    let mut quality = start_quality(job);
    let mut size = write(quality, 0)?;
    if size <= limit {
        return Ok(None);
    }
    // Lower quality comes first, down to a level that still looks fine. Then the picture gets smaller.
    if lossy {
        let (mut low, mut high) = (40, quality.max(41));
        size = write(low, 0)?;
        quality = low;
        if size <= limit {
            while high - low > 2 {
                let middle = (low + high) / 2;
                if write(middle, 0)? <= limit { low = middle } else { high = middle }
            }
            return write(low, 0).map(|_| None);
        }
    }
    let mut side = first.img.width().max(first.img.height());
    for _ in 0..12 {
        side = (side as f64 * (limit as f64 / size.max(1) as f64).sqrt().min(1.0) * 0.96) as u32;
        size = write(quality, side.max(1))?;
        if size <= limit {
            return Ok(None);
        }
    }
    Err(format!("Cannot make this picture smaller than {} MB", job.options.limit))
}

/// The quality to begin with.
fn start_quality(job: &Job) -> u32 {
    match job.options.quality {
        // A size limit needs a lower quality anyway.
        0 if job.to.id == "jpg" && job.options.limit > 0 => 92,
        0 if job.recommended() => usual_quality(job.to.id),
        0 => 100,
        q => q,
    }
}

/// Writes one picture. Takes the pixels out of `pic`.
pub fn save(job: &Job, pic: &mut Pic, out: &Path) -> Res<()> {
    save_as(job, pic, out, start_quality(job))
}

fn save_as(job: &Job, pic: &mut Pic, out: &Path, quality: u32) -> Res<()> {
    let bad = err::<image::ImageError>("Cannot write the image");
    let to = job.to.id;
    let img = match_light(std::mem::take(&mut pic.img), matches!(to, "exr" | "hdr"));

    if to == "webp" && (img.width() > 16383 || img.height() > 16383) {
        return Err("WebP allows at most 16383 pixels per side".into());
    }
    // FFmpeg writes smaller WebP files.
    if to == "avif" || (to == "webp" && (quality < 100 || engines().ffmpeg)) {
        let png = job.temp("picture.png");
        let file = BufWriter::new(File::create(&png).map_err(err("Cannot write the image"))?);
        let img = to_8bit(img, false);
        let has_alpha = img.color().has_alpha();
        img.write_with_encoder(png_encoder(file, pic, png::CompressionType::Fast)).map_err(bad)?;
        if to == "webp" {
            media::still_webp(job, &png, has_alpha, quality, out)?;
            return finish_webp(out, pic, (img.width(), img.height()), has_alpha).map_err(err("Cannot write the image"));
        }
        return media::still_avif(job, &png, has_alpha, quality, out);
    }

    if to == "jpg" {
        return write_jpeg(&to_8bit(flatten(img), true), pic, quality, out);
    }
    if to == "png"
        && let Some(bytes) = small_png(job, &img, pic)
    {
        return std::fs::write(out, bytes).map_err(err("Cannot write the image"));
    }
    let mut w = BufWriter::with_capacity(1 << 18, File::create(out).map_err(err("Cannot write the image"))?);
    match to {
        "png" => img.write_with_encoder(png_encoder(&mut w, pic, png::CompressionType::Default)),
        "webp" => {
            let mut e = webp::WebPEncoder::new_lossless(&mut w);
            attach(&mut e, pic);
            to_8bit(img, false).write_with_encoder(e)
        }
        "tiff" => {
            // This encoder has no gray plus alpha type.
            let img = match img {
                DynamicImage::ImageLumaA8(_) => img.to_rgba8().into(),
                DynamicImage::ImageLumaA16(_) => img.to_rgba16().into(),
                other => other,
            };
            let mut e = tiff::TiffEncoder::new(&mut w);
            attach(&mut e, pic);
            img.write_with_encoder(e)
        }
        "bmp" => to_8bit(img, false).write_with_encoder(bmp::BmpEncoder::new(&mut w)),
        "gif" => {
            let frame = image::Frame::new(to_8bit(img, false).to_rgba8());
            gif::GifEncoder::new_with_speed(&mut w, 1).encode_frame(frame)
        }
        "ico" => save_icon(img, &mut w),
        "tga" => to_8bit(img, true).write_with_encoder(tga::TgaEncoder::new(&mut w)),
        "qoi" => to_8bit(img, false).write_with_encoder(qoi::QoiEncoder::new(&mut w)),
        "ppm" => {
            let img = flatten(img);
            let (max, pixels) = if is_deep(&img) {
                (65535, img.to_rgb16().into_raw().iter().flat_map(|v| v.to_be_bytes()).collect())
            } else {
                (255, img.to_rgb8().into_raw())
            };
            let header = format!("P6\n{} {}\n{max}\n", img.width(), img.height());
            w.write_all(header.as_bytes()).and_then(|_| w.write_all(&pixels)).map_err(image::ImageError::IoError)
        }
        "hdr" => flatten_float(img).write_with_encoder(hdr::HdrEncoder::new(&mut w)),
        "exr" => img.write_with_encoder(openexr::OpenExrEncoder::new(&mut w)),
        _ => return Err("Unknown image format".into()),
    }
    .map_err(bad)?;
    w.flush().map_err(err("Cannot write the image"))
}

/// Adds the color profile and EXIF to a WebP file that FFmpeg wrote.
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

/// Radiance files have no transparency. White is 1.0 in linear light.
fn flatten_float(img: DynamicImage) -> DynamicImage {
    let mut b = img.to_rgba32f();
    for p in b.pixels_mut() {
        let a = p[3];
        for c in &mut p.0[..3] {
            *c = *c * a + (1.0 - a);
        }
    }
    DynamicImage::ImageRgba32F(b).to_rgb32f().into()
}

/// Writes a JPG with Huffman tables made for this picture. They make the file smaller without any loss.
fn write_jpeg(img: &DynamicImage, pic: &Pic, quality: u32, out: &Path) -> Res<()> {
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    let bad = err::<jpeg_encoder::EncodingError>("Cannot write the image");
    let (Ok(w), Ok(h)) = (u16::try_from(img.width()), u16::try_from(img.height())) else {
        return Err("JPG allows at most 65535 pixels per side".into());
    };
    let mut file = BufWriter::with_capacity(1 << 18, File::create(out).map_err(err("Cannot write the image"))?);
    let mut e = Encoder::new(&mut file, quality as u8);
    e.set_optimized_huffman_tables(true);
    e.set_progressive(true);
    // Half the color detail saves little in photos, and it harms drawings more than a lower quality does.
    e.set_sampling_factor(if quality >= 60 { SamplingFactor::F_1_1 } else { SamplingFactor::F_2_2 });
    if let Some(exif) = &pic.exif {
        // A block that is too long for JPG is left out.
        let _ = e.add_app_segment(1, [b"Exif\0\0", exif.as_slice()].concat());
    }
    if let Some(icc) = &pic.icc {
        let _ = e.add_icc_profile(icc);
    }
    let kind = if img.color().has_color() { ColorType::Rgb } else { ColorType::Luma };
    e.encode(img.as_bytes(), w, h, kind).map_err(bad)?;
    file.flush().map_err(err("Cannot write the image"))
}

/// A PNG with the same pixels in fewer bytes: a palette if there are few colors, and the best filter.
fn small_png(job: &Job, img: &DynamicImage, pic: &Pic) -> Option<Vec<u8>> {
    use oxipng::{BitDepth, ColorType, Options, RawImage};
    let (gray, color) = (
        ColorType::Grayscale { transparent_shade: None },
        ColorType::RGB { transparent_color: None },
    );
    let (kind, deep) = match img {
        DynamicImage::ImageLuma8(_) => (gray, false),
        DynamicImage::ImageLumaA8(_) => (ColorType::GrayscaleAlpha, false),
        DynamicImage::ImageRgb8(_) => (color, false),
        DynamicImage::ImageRgba8(_) => (ColorType::RGBA, false),
        DynamicImage::ImageLuma16(_) => (gray, true),
        DynamicImage::ImageLumaA16(_) => (ColorType::GrayscaleAlpha, true),
        DynamicImage::ImageRgb16(_) => (color, true),
        DynamicImage::ImageRgba16(_) => (ColorType::RGBA, true),
        _ => return None,
    };
    let mut bytes = img.as_bytes().to_vec();
    if deep {
        // PNG stores the high byte first.
        bytes.chunks_exact_mut(2).for_each(|b| b.swap(0, 1));
    }
    let depth = if deep { BitDepth::Sixteen } else { BitDepth::Eight };
    let mut raw = RawImage::new(img.width(), img.height(), kind, depth, bytes).ok()?;
    if let Some(icc) = &pic.icc {
        raw.add_icc_profile(icc);
    }
    if let Some(exif) = &pic.exif {
        raw.add_png_chunk(*b"eXIf", exif.clone());
    }
    // A very large picture would take many seconds.
    let level = if img.width() as u64 * img.height() as u64 > 30_000_000 { 0 } else { 1 };
    let pool = rayon::ThreadPoolBuilder::new().num_threads(job.threads()).build().ok()?;
    pool.install(|| raw.create_optimized_png(&Options::from_preset(level))).ok()
}

fn png_encoder<W: Write>(w: W, pic: &Pic, level: png::CompressionType) -> png::PngEncoder<W> {
    let mut e = png::PngEncoder::new_with_quality(w, level, png::FilterType::Adaptive);
    attach(&mut e, pic);
    e
}

/// Copies the color profile and EXIF when the format has a place for them.
fn attach(e: &mut impl ImageEncoder, pic: &Pic) {
    if let Some(icc) = &pic.icc {
        let _ = e.set_icc_profile(icc.clone());
    }
    if let Some(exif) = &pic.exif {
        let _ = e.set_exif_metadata(exif.clone());
    }
}

/// Writes one icon file with every usual size up to the size of the picture.
fn save_icon(img: DynamicImage, w: &mut impl Write) -> image::ImageResult<()> {
    let img = to_8bit(img, false).to_rgba8();
    let side = img.width().max(img.height());
    let mut square = image::RgbaImage::new(side, side);
    let (dx, dy) = ((side - img.width()) / 2, (side - img.height()) / 2);
    image::imageops::replace(&mut square, &img, dx as i64, dy as i64);
    let mut sizes: Vec<u32> = [256, 128, 64, 48, 32, 24, 16].into_iter().filter(|s| *s < side).collect();
    if side <= 256 {
        sizes.insert(0, side);
    }
    let frames = sizes
        .iter()
        .map(|&s| {
            let filter = image::imageops::FilterType::Lanczos3;
            let scaled = if s == side { square.clone() } else { image::imageops::resize(&square, s, s, filter) };
            ico::IcoFrame::as_png(&scaled, s, s, ExtendedColorType::Rgba8)
        })
        .collect::<image::ImageResult<Vec<_>>>()?;
    ico::IcoEncoder::new(w).encode_images(&frames)
}

/// Writes the pictures of a file into a new PDF, one per page.
pub fn to_pdf(job: &Job, src: &Path, out: &Path) -> Res<Option<String>> {
    let kind = sniff(src);
    let animated = is_animated(src, kind);
    let write = err::<std::io::Error>("Cannot write the PDF");
    let file = BufWriter::new(File::create(out).map_err(&write)?);
    let mut doc = pdf::Writer::new(file).map_err(&write)?;
    if kind == Some(ImageFormat::Jpeg) {
        let bytes = std::fs::read(src).map_err(err("Cannot open the file"))?;
        if doc.jpeg_page(bytes, job.settings.on(crate::settings::Flag::Strip)).map_err(&write)? {
            doc.finish().map_err(&write)?;
            return Ok(Some("Original JPEG data, unchanged".into()));
        }
    }
    let total = each_picture(job, src, kind, animated, &mut |i, total, pic| {
        pic.img = match_light(std::mem::take(&mut pic.img), false);
        doc.picture_page(pic).map_err(&write)?;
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
    fn transparent_becomes_white() {
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([9, 9, 9, 0]));
        assert_eq!(flatten(img.into()).to_rgb8().get_pixel(0, 0).0, [255; 3]);
    }
}
