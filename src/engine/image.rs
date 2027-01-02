//! Image conversion. Uses the `image` crate first, then the Windows codecs, then FFmpeg.

use super::{Job, Res, engines, err, jpeg, media, meta, pack, palette, pdf, process, resize};
use crate::formats::Family;
use crate::settings::Settings;
use image::codecs::{bmp, gif, hdr, ico, jpeg::JpegDecoder, openexr, png, qoi, tga, tiff, webp};
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Interface};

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
    if job.shrinks() && animated && !engines().ffmpeg {
        return Err("Animations need FFmpeg".into());
    }
    let still_gif = job.shrinks() && job.to.id == "gif";
    if (animated || still_gif) && engines().ffmpeg && matches!(job.to.id, "gif" | "webp" | "png" | "avif") {
        return media::animation(job);
    }
    if job.to.id == "pdf" {
        return to_pdf(job, job.src, &job.out());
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

/// Counts the frames of a GIF without their pixels.
fn gif_frames(path: &Path) -> Res<usize> {
    let mut options = ::gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    let mut reader = options.read_info(open(path)?).map_err(err("Cannot read the image"))?;
    Ok(std::iter::from_fn(|| reader.next_frame_info().ok()?.map(|_| ())).count())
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

/// Reads a BMP, the format in which FFmpeg and Windows hand over their pictures.
pub fn bitmap(bytes: &[u8]) -> image::ImageResult<DynamicImage> {
    DynamicImage::from_decoder(bmp::BmpDecoder::new(std::io::Cursor::new(bytes))?)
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
            small_photo(path, limit).or_else(own).or_else(windows_codec).or_else(|| media::frame(path, 0.0, limit))?
        }
        Family::Video | Family::Audio => media::frame(path, second, limit)?,
        _ => return None,
    };
    Some(if img.width().max(img.height()) > limit { img.thumbnail(limit, limit) } else { img })
}

/// A large JPG at half its size or less, for the window. Windows then leaves out most of the work.
fn small_photo(path: &Path, limit: u32) -> Option<DynamicImage> {
    let mut reader = JpegDecoder::new(open(path).ok()?).ok()?;
    let (w, h) = reader.dimensions();
    let part = [8, 4, 2].into_iter().find(|n| w.max(h) / n >= limit)?;
    let turn = reader.orientation().ok()?;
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
        pixels.as_chunks_mut::<3>().0.iter_mut().for_each(|p| p.swap(0, 2));
        let mut img: DynamicImage = image::RgbImage::from_raw(w, h, pixels)?.into();
        img.apply_orientation(turn);
        Some(img)
    }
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
        Some((w, h, depth(path).unwrap_or(0), None))
    };
    own().ok().or_else(windows_codec)
}

/// The bits per channel of an AVIF or HEIC picture. Windows does not tell them.
fn depth(path: &Path) -> Option<u16> {
    use std::io::Read;
    let mut start = vec![];
    std::fs::File::open(path).ok()?.take(1 << 18).read_to_end(&mut start).ok()?;
    if start.get(4..8)? != b"ftyp" {
        return None;
    }
    // The name of the box, its version, the number of channels, and the bits of each one.
    let at = start.windows(4).position(|w| w == b"pixi")?;
    start.get(at + 9).map(|b| *b as u16).filter(|b| (1..=16).contains(b))
}

fn draw_svg(path: &Path) -> Res<DynamicImage> {
    use resvg::{tiny_skia, usvg};
    let data = std::fs::read(path).map_err(err("Cannot open the file"))?;
    let mut options = usvg::Options { resources_dir: path.parent().map(Path::to_path_buf), ..Default::default() };
    // Reading all fonts of the PC takes much longer than the drawing.
    let plain = data.starts_with(&[0x1F, 0x8B]).then(|| usvg::decompress_svgz(&data).ok()).flatten();
    if plain.as_deref().unwrap_or(&data).windows(5).any(|w| w == b"<text" || w == b":text") {
        options.fontdb_mut().load_system_fonts();
    }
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

/// Makes a JPG smaller without changing a pixel. A file that this cannot help stays as it is.
pub fn optimize_jpeg(job: &Job) -> Res<Option<String>> {
    let data = std::fs::read(job.src).map_err(err("Cannot open the file"))?;
    let bytes = super::jpegopt::optimize(&data, job.settings.on(crate::settings::Flag::Strip)).unwrap_or(data);
    std::fs::write(job.out(), bytes).map_err(err("Cannot write the image"))?;
    Ok(Some("Same pixels, smaller tables".into()))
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
    // FFmpeg writes smaller WebP files.
    if to == "avif" || (to == "webp" && (quality < 100 || engines().ffmpeg)) {
        let raw = job.temp(&format!("{}.raw", out.file_stem().unwrap_or_default().to_string_lossy()));
        let img = to_8bit(img, false);
        let (size, has_alpha) = ((img.width(), img.height()), img.color().has_alpha());
        std::fs::write(&raw, img.as_bytes()).map_err(err("Cannot write the image"))?;
        drop(img);
        let input = media::raw_input(&raw, size, has_alpha);
        if to == "webp" {
            media::still_webp(job, input, has_alpha, quality, out)?;
            return finish_webp(out, pic, size, has_alpha).map_err(err("Cannot write the image"));
        }
        let quality = if job.shrinks() { media::smaller(quality) } else { quality };
        return media::still_avif(job, input, has_alpha, quality, out);
    }

    if to == "jpg" {
        return write_jpeg(job.settings, &to_8bit(flatten(img), true), pic, quality, fine(job, quality), out);
    }
    let img = if to == "png" && quality < 100 && job.shrinks() {
        let mut few = to_8bit(img, false).into_rgba8();
        super::pool(job.settings).install(|| palette::reduce(&mut few, media::color_count(quality) as usize, media::color_spread(quality)));
        few.into()
    } else {
        img
    };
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
fn write_jpeg(settings: &Settings, img: &DynamicImage, pic: &Pic, quality: u32, fine: bool, out: &Path) -> Res<()> {
    let (Ok(w), Ok(h)) = (u16::try_from(img.width()), u16::try_from(img.height())) else {
        return Err("JPG allows at most 65535 pixels per side".into());
    };
    // Half the color detail saves little in photos, and it harms drawings more than a lower quality does.
    let bytes = super::pool(settings).install(|| jpeg::write(img.as_bytes(), !img.color().has_color(), (w, h), quality, fine, pic.exif.as_deref(), pic.icc.as_deref()));
    std::fs::write(out, bytes).map_err(err("Cannot write the image"))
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
    // A very large picture would take many seconds.
    let (level, deflate) = match img.width() as u64 * img.height() as u64 {
        30_000_001.. => (0, 5),
        0..8_000_000 if job.shrinks() => (3, 11),
        _ => (1, 10),
    };
    let pool = super::pool(job.settings);
    if level < 3 && let Some(done) = pool.install(|| photo_png(img, pic, deflate)) {
        return Some(done);
    }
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
    // This finds the best form with quick tries. The strong compression comes after it, on all cores.
    let mut options = Options::from_preset(level);
    options.deflater = oxipng::Deflater::Libdeflater { compression: 5 };
    pool.install(|| {
        let quick = raw.create_optimized_png(&options).ok()?;
        if deflate == 5 { Some(quick) } else { pack::repack_png(&quick, deflate).or(Some(quick)) }
    })
}

/// A PNG of a photo with full color. Pictures that fit in a smaller form, such as a palette or gray, get nothing.
fn photo_png(img: &DynamicImage, pic: &Pic, deflate: i32) -> Option<Vec<u8>> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let step = match img {
        DynamicImage::ImageRgb8(_) => 3,
        DynamicImage::ImageRgba8(b) if b.pixels().any(|p| p[3] != 255) => 4,
        _ => return None,
    };
    let pixels = img.as_bytes();
    if w * h < 500_000 || pixels.chunks_exact(step).all(|p| p[0] == p[1] && p[1] == p[2]) {
        return None;
    }
    let mut colors = std::collections::HashSet::new();
    if !pixels.chunks_exact(step).any(|p| colors.insert(p) && colors.len() > 256) {
        return None;
    }
    let rows = pack::filter_rows(pixels, w * step, step);
    let mut plain = Vec::with_capacity(rows.len());
    pixels.chunks_exact(w * step).for_each(|row| {
        plain.push(0);
        plain.extend_from_slice(row);
    });
    // Drawings can be smaller without a filter.
    let best = if pack::deflate(&plain, 2).len() < pack::deflate(&rows, 2).len() { plain } else { rows };
    let mut out = pack::PNG.to_vec();
    let mut head = [(w as u32).to_be_bytes(), (h as u32).to_be_bytes()].concat();
    head.extend([8, if step == 3 { 2 } else { 6 }, 0, 0, 0]);
    pack::png_chunk(&mut out, b"IHDR", &head);
    if let Some(icc) = &pic.icc {
        pack::png_chunk(&mut out, b"iCCP", &[&b"icc\0\0"[..], &pack::zlib(icc, 11)].concat());
    }
    if let Some(exif) = &pic.exif {
        pack::png_chunk(&mut out, b"eXIf", exif);
    }
    pack::png_chunk(&mut out, b"IDAT", &pack::zlib(&best, deflate));
    pack::png_chunk(&mut out, b"IEND", &[]);
    Some(out)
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
    let square = square.into();
    let mut sizes: Vec<u32> = [256, 128, 64, 48, 32, 24, 16].into_iter().filter(|s| *s < side).collect();
    if side <= 256 {
        sizes.insert(0, side);
    }
    let frames = sizes
        .iter()
        .map(|&s| ico::IcoFrame::as_png(resize::exact(&square, s, s).as_bytes(), s, s, ExtendedColorType::Rgba8))
        .collect::<image::ImageResult<Vec<_>>>()?;
    ico::IcoEncoder::new(w).encode_images(&frames)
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

/// A small JPEG copy of a picture on white, with its size.
pub fn small_jpeg(path: &Path, limit: u32) -> Option<(Vec<u8>, u32, u32)> {
    let img = flatten(to_8bit(look(path, limit, 0.0)?, false)).to_rgb8();
    let (w, h) = img.dimensions();
    let size = (w.try_into().ok()?, h.try_into().ok()?);
    let bytes = super::pool(&Settings::default()).install(|| jpeg::write(&img, false, size, 92, true, None, None));
    super::end_pools();
    Some((bytes, w, h))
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
