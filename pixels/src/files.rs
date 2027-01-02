//! Reads and writes picture files. The code of the `image` crate for a kind of file is built together with the function
//! that uses it, so that function has to be in this package to be fast.

use crate::{jpegview, paint, pngview, resize};
use image::codecs::{bmp, gif, hdr, ico, jpeg, openexr, png, qoi, tga, tiff, webp};
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, ImageResult};
use rayon::ThreadPool;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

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

fn open(path: &Path) -> std::io::Result<BufReader<File>> {
    Ok(BufReader::with_capacity(1 << 18, File::open(path)?))
}

/// Reads the format from the file content, because extensions can be wrong.
pub fn sniff(path: &Path) -> Option<ImageFormat> {
    ImageReader::open(path).ok()?.with_guessed_format().ok()?.format()
}

/// The width and height of a JPG before it is turned, and how it has to be turned.
pub fn photo_size(path: &Path) -> Option<((u32, u32), Orientation)> {
    let mut reader = jpeg::JpegDecoder::new(open(path).ok()?).ok()?;
    Some((reader.dimensions(), reader.orientation().ok()?))
}

/// The width and height after rotation, the bits per channel, and the EXIF block.
pub fn header(path: &Path) -> ImageResult<(u32, u32, u16, Option<Vec<u8>>)> {
    let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let (w, h) = decoder.dimensions();
    let color = decoder.color_type();
    let exif = decoder.exif_metadata().ok().flatten();
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    use Orientation::*;
    let side = matches!(turn, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH);
    let (w, h) = if side { (h, w) } else { (w, h) };
    Ok((w, h, color.bits_per_pixel() / color.channel_count() as u16, exif))
}

pub fn is_animated(path: &Path, kind: Option<ImageFormat>) -> bool {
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

/// Counts the frames of a GIF without their pixels.
pub fn gif_frames(path: &Path) -> Result<usize, String> {
    let mut options = ::gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    let mut reader = options.read_info(open(path).map_err(|e| format!("Cannot open the file: {e}"))?).map_err(|e| format!("Cannot read the image: {e}"))?;
    Ok(std::iter::from_fn(|| reader.next_frame_info().ok()?.map(|_| ())).count())
}

pub fn frames(path: &Path, kind: Option<ImageFormat>) -> Result<image::Frames<'static>, String> {
    let bad = |e: image::ImageError| format!("Cannot read the image: {e}");
    let file = open(path).map_err(|e| format!("Cannot open the file: {e}"))?;
    Ok(match kind {
        Some(ImageFormat::Gif) => gif::GifDecoder::new(file).map_err(bad)?.into_frames(),
        Some(ImageFormat::WebP) => webp::WebPDecoder::new(file).map_err(bad)?.into_frames(),
        _ => png::PngDecoder::new(file).and_then(|d| d.apng()).map_err(bad)?.into_frames(),
    })
}

/// Reads a BMP, the format in which FFmpeg and Windows hand over their pictures.
pub fn bitmap(bytes: &[u8]) -> ImageResult<DynamicImage> {
    DynamicImage::from_decoder(bmp::BmpDecoder::new(std::io::Cursor::new(bytes))?)
}

/// Reads a picture. The EXIF rotation is applied to the pixels. With `cores`, a JPG is read on all of them.
pub fn decode(path: &Path, cores: Option<&dyn Fn() -> Arc<ThreadPool>>) -> ImageResult<Pic> {
    let mut reader = ImageReader::open(path)?;
    if reader.format() != Some(ImageFormat::Tga) {
        reader = reader.with_guessed_format()?;
    }
    reader.no_limits();
    let quick = cores.filter(|_| reader.format() == Some(ImageFormat::Jpeg)).and_then(|cores| {
        // Many files at once already use all cores.
        static BUSY: AtomicUsize = AtomicUsize::new(0);
        let alone = BUSY.fetch_add(1, Ordering::Relaxed) == 0;
        let read = || jpegview::read(&std::fs::read(path).ok()?);
        let p = if alone { cores().install(read) } else { None };
        BUSY.fetch_sub(1, Ordering::Relaxed);
        let p = p?;
        let (w, h) = (p.width as u32, p.height as u32);
        if p.gray { image::GrayImage::from_raw(w, h, p.pixels).map(Into::into) } else { image::RgbImage::from_raw(w, h, p.pixels).map(DynamicImage::from) }
    });
    let quick = quick.or_else(|| {
        (reader.format() == Some(ImageFormat::Png)).then_some(())?;
        let p = pngview::read(std::fs::read(path).ok()?)?;
        let (w, h) = (p.width as u32, p.height as u32);
        match p.channels {
            1 => image::GrayImage::from_raw(w, h, p.pixels).map(Into::into),
            2 => image::GrayAlphaImage::from_raw(w, h, p.pixels).map(Into::into),
            3 => image::RgbImage::from_raw(w, h, p.pixels).map(Into::into),
            _ => image::RgbaImage::from_raw(w, h, p.pixels).map(Into::into),
        }
    });
    let mut decoder = reader.into_decoder()?;
    let mut icc = decoder.icc_profile().ok().flatten();
    let mut exif = decoder.exif_metadata().ok().flatten();
    let orientation = exif
        .as_mut()
        .and_then(|chunk| Orientation::remove_from_exif_chunk(chunk))
        .or_else(|| decoder.orientation().ok())
        .unwrap_or(Orientation::NoTransforms);
    let mut img = match quick {
        Some(img) => img,
        None => DynamicImage::from_decoder(decoder)?,
    };
    img.apply_orientation(orientation);
    // The decoder turns CMYK into RGB, so a CMYK profile no longer describes the pixels.
    let space: &[u8] = if img.color().has_color() { b"RGB " } else { b"GRAY" };
    if icc.as_ref().is_some_and(|p| p.get(16..20) != Some(space)) {
        icc = None;
    }
    Ok(Pic { img, icc, exif })
}

pub fn drop_opaque_alpha(img: DynamicImage) -> DynamicImage {
    match &img {
        DynamicImage::ImageRgba8(b) if paint::is_solid(b) => img.to_rgb8().into(),
        DynamicImage::ImageRgba16(b) if b.pixels().all(|p| p[3] == 65535) => img.to_rgb16().into(),
        _ => img,
    }
}

/// True for more than 8 bits per channel.
pub fn is_deep(img: &DynamicImage) -> bool {
    use DynamicImage::*;
    !matches!(img, ImageLuma8(_) | ImageLumaA8(_) | ImageRgb8(_) | ImageRgba8(_))
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// High range files hold linear light. All other formats here hold sRGB values.
pub fn match_light(img: DynamicImage, want_float: bool) -> DynamicImage {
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
pub fn flatten(img: DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return img;
    }
    if is_deep(&img) {
        let mut b = img.to_rgba16();
        paint::on_white_16(&mut b);
        DynamicImage::ImageRgba16(b).to_rgb16().into()
    } else {
        let mut b = img.to_rgba8();
        paint::on_white(&mut b);
        DynamicImage::ImageRgba8(b).to_rgb8().into()
    }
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

/// Reduces to 8 bits. Gray stays gray when `keep_gray` is set.
pub fn to_8bit(img: DynamicImage, keep_gray: bool) -> DynamicImage {
    let c = img.color();
    match (c.has_color() || !keep_gray, c.has_alpha()) {
        (false, false) => img.into_luma8().into(),
        (false, true) => img.into_luma_alpha8().into(),
        (true, false) => img.into_rgb8().into(),
        (true, true) => img.into_rgba8().into(),
    }
}

/// Writes a picture in the format with this name, or gives nothing if there is no such format.
pub fn write(img: DynamicImage, pic: &Pic, to: &str, w: &mut BufWriter<File>) -> Option<ImageResult<()>> {
    Some(match to {
        "png" => img.write_with_encoder(png_encoder(&mut *w, pic, png::CompressionType::Default)),
        "tiff" => {
            // This encoder has no gray plus alpha type.
            let img = match img {
                DynamicImage::ImageLumaA8(_) => img.to_rgba8().into(),
                DynamicImage::ImageLumaA16(_) => img.to_rgba16().into(),
                other => other,
            };
            let mut e = tiff::TiffEncoder::new(&mut *w);
            attach(&mut e, pic);
            img.write_with_encoder(e)
        }
        "bmp" => to_8bit(img, false).write_with_encoder(bmp::BmpEncoder::new(&mut *w)),
        "gif" => {
            let frame = image::Frame::new(to_8bit(img, false).to_rgba8());
            gif::GifEncoder::new_with_speed(&mut *w, 1).encode_frame(frame)
        }
        "ico" => save_icon(img, &mut *w),
        "tga" => to_8bit(img, true).write_with_encoder(tga::TgaEncoder::new(&mut *w)),
        "qoi" => to_8bit(img, false).write_with_encoder(qoi::QoiEncoder::new(&mut *w)),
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
        "hdr" => flatten_float(img).write_with_encoder(hdr::HdrEncoder::new(&mut *w)),
        "exr" => img.write_with_encoder(openexr::OpenExrEncoder::new(&mut *w)),
        _ => return None,
    })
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
fn save_icon(img: DynamicImage, w: &mut impl Write) -> ImageResult<()> {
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
        .collect::<ImageResult<Vec<_>>>()?;
    ico::IcoEncoder::new(w).encode_images(&frames)
}
