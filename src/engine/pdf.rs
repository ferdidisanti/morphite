//! Writes pictures into PDF files, and draws PDF pages with the renderer built into Windows.

use super::image::{self, Pic};
use super::{Job, Res, err, jpegopt, pack, paint, process};
use ::image::ColorType;
use ::image::metadata::Orientation;
use libdeflater::{DecompressionError, Decompressor};
use lopdf::{Document, Object, ObjectId, SaveOptions, Stream};
use rayon::prelude::*;
use rustc_hash::{FxBuildHasher, FxHashMap};
use std::borrow::Cow;
use std::hash::BuildHasher;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::core::HSTRING;

/// The BMP encoder of Windows.
const BMP: windows::core::GUID = windows::core::GUID::from_u128(0x69be8bb4_d66d_47c8_865a_ed1589433782);

fn open(pdf: &Path) -> windows::core::Result<PdfDocument> {
    let path = HSTRING::from(pdf.to_string_lossy().replace('/', "\\"));
    let file = StorageFile::GetFileFromPathAsync(&path)?.join()?;
    PdfDocument::LoadFromFileAsync(&file)?.join()
}

/// The number of pages, and the size of the first one in millimeters.
pub fn size(pdf: &Path) -> Option<(u32, (f32, f32))> {
    let doc = open(pdf).ok()?;
    let page = doc.GetPage(0).ok()?.Size().ok()?;
    // Page sizes are in units of 1/96 inch.
    Some((doc.PageCount().ok()?, (page.Width / 96.0 * 25.4, page.Height / 96.0 * 25.4)))
}

/// Draws one page, at most `limit` pixels on a side.
pub fn page_picture(pdf: &Path, page: u32, limit: u32) -> Option<::image::DynamicImage> {
    let doc = open(pdf).ok()?;
    let size = doc.GetPage(page).ok()?.Size().ok()?;
    render(&doc, page, limit as f64 / size.Width.max(size.Height).max(1.0) as f64).ok()
}

/// The chosen pages of a PDF with `total` pages, counted from 0.
fn chosen(range: Option<(f64, f64)>, total: usize) -> std::ops::Range<usize> {
    let (first, last) = range.unwrap_or((1.0, total as f64));
    let first = (first.round().max(1.0) as usize).min(total.max(1));
    first - 1..(last.round().max(1.0) as usize).clamp(first, total.max(first))
}

/// Draws the chosen pages, or all of them.
pub fn render_pages(job: &Job, pdf: &Path) -> Res<Option<String>> {
    let bad = err::<windows::core::Error>("Cannot read the PDF");
    let doc = open(pdf).map_err(&bad)?;
    let total = doc.PageCount().map_err(&bad)? as usize;
    let chosen = chosen(job.options.range, total);
    let count = chosen.len();
    let done = AtomicUsize::new(0);
    let work = |i: usize| -> Res<()> {
        thread_local!(static OWN: std::cell::OnceCell<PdfDocument> = const { std::cell::OnceCell::new() });
        job.check()?;
        let i = chosen.start + i;
        // Each thread needs its own copy, because one document draws one page at a time.
        let img = OWN.with(|own| {
            if own.get().is_none() {
                let _ = own.set(open(pdf).map_err(&bad)?);
            }
            render(own.get().unwrap(), i as u32, job.options.dpi as f64 / 96.0)
        })?;
        let out = if total == 1 { job.out() } else { job.out_part(&image::number(i + 1, total)) };
        image::save_fitted(job, &mut Pic::new(img), &out)?;
        (job.progress)((done.fetch_add(1, Ordering::Relaxed) + 1) as f32 / count as f32);
        Ok(())
    };
    // A page in work needs about 200 MB at 300 DPI. All of them together take a quarter of the free memory at most.
    let page = 200 * (job.options.dpi.max(50) as u64).pow(2) / 300u64.pow(2);
    let workers = job.threads().min((process::free_megabytes() / 4 / page.max(1)) as usize).clamp(1, 4);
    super::side_by_side(workers, count, work)?;
    Ok((count > 1).then(|| format!("{count} pages, one file each")))
}

/// Makes the streams of a document smaller. Every reader gets the same data from them, and the same pixels.
pub fn pack_streams(doc: &mut Document) {
    let filter = |s: &Stream| match s.dict.get(b"Filter") {
        Ok(Object::Name(n)) => n.clone(),
        Ok(Object::Array(a)) if a.len() == 1 => a[0].as_name().unwrap_or(b"?").to_vec(),
        Ok(_) => b"?".to_vec(),
        Err(_) => vec![],
    };
    // Packing again takes long, so documents with much packed data keep it.
    let packed = |s: &Stream| if filter(s) == b"FlateDecode" { s.content.len() } else { 0 };
    let again = doc.objects.values().filter_map(|o| o.as_stream().ok()).map(packed).sum::<usize>() < 16 << 20;
    doc.objects.par_iter_mut().for_each(|(_, object)| {
        let Object::Stream(s) = object else { return };
        if !s.allows_compression {
            return;
        }
        let small = match &filter(s)[..] {
            b"" => Some(pack::zlib(&s.content, strength(s.content.len()))).filter(|p| p.len() + 21 < s.content.len()),
            b"DCTDecode" => jpegopt::optimize(&s.content, false),
            // Streams that start with these bytes already have strong compression.
            b"FlateDecode" if again && !s.content.starts_with(b"\x78\xDA") => unpack(&s.content).map(|d| pack::zlib(&d, strength(d.len()))),
            _ => None,
        };
        if let Some(small) = small.filter(|n| n.len() < s.content.len()) {
            if !s.dict.has(b"Filter") {
                s.dict.set("Filter", "FlateDecode");
            }
            s.set_content(small);
        }
        // Once is enough.
        s.allows_compression = false;
    });
}

fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    let mut size = data.len() * 4 + 1024;
    loop {
        let mut out = vec![0; size];
        match Decompressor::new().zlib_decompress(data, &mut out) {
            Ok(length) => {
                out.truncate(length);
                return Some(out);
            }
            Err(DecompressionError::InsufficientSpace) if size < 1 << 28 => size *= 4,
            Err(_) => return None,
        }
    }
}

/// Keeps one copy of pictures, fonts and other parts that several files have.
pub fn merge_twins(doc: &mut Document) {
    // A font points to its data, so a second round can find more.
    for _ in 0..4 {
        let mut known: FxHashMap<(u64, usize), Vec<ObjectId>> = FxHashMap::default();
        let mut twins: FxHashMap<ObjectId, ObjectId> = FxHashMap::default();
        for (id, object) in &doc.objects {
            let key = match object {
                Object::Stream(s) => (FxBuildHasher.hash_one(&s.content), s.content.len()),
                Object::Dictionary(d) if d.has_type(b"Font") || d.has_type(b"FontDescriptor") => (0, d.len()),
                _ => continue,
            };
            let same = known.entry(key).or_default();
            match same.iter().find(|i| alike(&doc.objects[i], object)) {
                Some(first) => _ = twins.insert(*id, *first),
                None => same.push(*id),
            }
        }
        if twins.is_empty() {
            return;
        }
        doc.objects.retain(|id, _| !twins.contains_key(id));
        doc.objects.par_iter_mut().for_each(|(_, object)| point_to(object, &twins));
    }
}

fn alike(a: &Object, b: &Object) -> bool {
    match (a, b) {
        (Object::Stream(a), Object::Stream(b)) => a.dict == b.dict && a.content == b.content,
        (Object::Dictionary(a), Object::Dictionary(b)) => a == b,
        _ => false,
    }
}

/// Changes the references to parts that are gone.
fn point_to(object: &mut Object, twins: &FxHashMap<ObjectId, ObjectId>) {
    match object {
        Object::Reference(id) => *id = *twins.get(id).unwrap_or(id),
        Object::Array(all) => all.iter_mut().for_each(|o| point_to(o, twins)),
        Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| point_to(o, twins)),
        Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| point_to(o, twins)),
        _ => {}
    }
}

/// Saves a document with its small parts packed together, as PDF allows since version 1.5.
pub fn save(doc: &mut Document, mut out: impl Write) -> io::Result<()> {
    let options = SaveOptions::builder().use_object_streams(true).use_xref_streams(true).compression_level(9).build();
    doc.save_with_options(&mut out, options)?;
    out.flush()
}

/// Makes a PDF that another program wrote smaller. The file stays as it is if anything looks wrong.
pub fn tighten(path: &Path) {
    let Ok(old) = std::fs::read(path) else { return };
    let Ok(mut doc) = Document::load_mem(&old) else { return };
    let pages = doc.get_pages().len();
    if doc.is_encrypted() || pages == 0 {
        return;
    }
    // The new file gets its own lists of objects.
    doc.objects.retain(|_, o| !matches!(o.type_name(), Ok(b"XRef" | b"ObjStm")));
    merge_twins(&mut doc);
    pack_streams(&mut doc);
    let mut new = vec![];
    if save(&mut doc, &mut new).is_ok() && new.len() < old.len() && Document::load_mem(&new).is_ok_and(|d| d.get_pages().len() == pages) {
        let _ = std::fs::write(path, new).or_else(|_| std::fs::write(path, old));
    }
}

/// Draws a page. `scale` 1 is 96 DPI.
fn render(doc: &PdfDocument, i: u32, scale: f64) -> Res<::image::DynamicImage> {
    let bytes = draw(doc, i, scale).map_err(err("Cannot read the PDF"))?;
    let img = image::bitmap(&bytes).map_err(err("Cannot draw the page"))?;
    Ok(img.into_rgb8().into())
}

fn draw(doc: &PdfDocument, i: u32, scale: f64) -> windows::core::Result<Vec<u8>> {
    let page = doc.GetPage(i)?;
    let size = page.Size()?;
    let options = PdfPageRenderOptions::new()?;
    // Plain pixels instead of a PNG that would be read again at once.
    options.SetBitmapEncoderId(BMP)?;
    options.SetDestinationWidth((size.Width as f64 * scale).round() as u32)?;
    options.SetDestinationHeight((size.Height as f64 * scale).round() as u32)?;
    let stream = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
    let len = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(len)?.join()?;
    let mut bytes = vec![0; len as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

/// A small PDF writer. Each page holds one picture at its full resolution.
pub struct Writer<W: Write> {
    w: W,
    pos: usize,
    offsets: Vec<usize>,
    pages: Vec<usize>,
}

struct Jpeg {
    width: u32,
    height: u32,
    channels: u8,
    rotation: u16,
    dpi: f64,
    icc: Vec<u8>,
}

impl<W: Write> Writer<W> {
    pub fn new(w: W) -> io::Result<Self> {
        // Objects 1 and 2 are the catalog and the page tree. They are written at the end.
        let mut s = Writer { w, pos: 0, offsets: vec![0, 0], pages: vec![] };
        s.put(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n")?;
        Ok(s)
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.pos += bytes.len();
        self.w.write_all(bytes)
    }

    fn object(&mut self, body: &str) -> io::Result<usize> {
        self.offsets.push(self.pos);
        let id = self.offsets.len();
        self.put(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes())?;
        Ok(id)
    }

    fn stream(&mut self, dict: &str, data: &[u8]) -> io::Result<usize> {
        self.offsets.push(self.pos);
        let id = self.offsets.len();
        self.put(format!("{id} 0 obj\n<< {dict} /Length {} >>\nstream\n", data.len()).as_bytes())?;
        self.put(data)?;
        self.put(b"\nendstream\nendobj\n")?;
        Ok(id)
    }

    fn flate(&mut self, dict: &str, data: &[u8]) -> io::Result<usize> {
        let packed = pack::zlib(data, strength(data.len()));
        self.stream(&format!("{dict} /Filter /FlateDecode"), &packed)
    }

    fn color_space(&mut self, icc: Option<&[u8]>, channels: u8) -> io::Result<String> {
        let (plain, tag): (_, &[u8]) = if channels == 1 { ("/DeviceGray", b"GRAY") } else { ("/DeviceRGB", b"RGB ") };
        match icc.filter(|p| p.get(16..20) == Some(tag)) {
            Some(p) => {
                let id = self.flate(&format!("/N {channels} /Alternate {plain}"), p)?;
                Ok(format!("[/ICCBased {id} 0 R]"))
            }
            None => Ok(plain.into()),
        }
    }

    fn page(&mut self, image: usize, w: u32, h: u32, dpi: f64, rotation: u16) -> io::Result<()> {
        let (pw, ph) = page_size(w, h, dpi);
        let content = self.stream("", format!("q {pw:.4} 0 0 {ph:.4} 0 0 cm /I Do Q").as_bytes())?;
        let id = self.object(&format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.4} {ph:.4}] /Rotate {rotation} \
             /Resources << /XObject << /I {image} 0 R >> >> /Contents {content} 0 R >>"
        ))?;
        self.pages.push(id);
        Ok(())
    }

    /// Embeds the JPEG with the same pixels. Returns `false` if this kind of JPEG has to be decoded first.
    pub fn jpeg_page(&mut self, mut bytes: Vec<u8>, strip: bool) -> io::Result<bool> {
        let Some(info) = read_jpeg(&bytes) else { return Ok(false) };
        if strip {
            bytes = strip_jpeg(&bytes);
        }
        if let Some(small) = jpegopt::optimize(&bytes, strip).filter(|s| s.len() < bytes.len()) {
            bytes = small;
        }
        let Jpeg { width, height, channels, .. } = info;
        let space = self.color_space((!info.icc.is_empty()).then_some(&info.icc[..]), channels)?;
        let image = self.stream(
            &format!(
                "/Type /XObject /Subtype /Image /Width {width} /Height {height} /BitsPerComponent 8 \
                 /ColorSpace {space} /Filter /DCTDecode"
            ),
            &bytes,
        )?;
        self.page(image, width, height, info.dpi, info.rotation)?;
        Ok(true)
    }

    pub fn picture_page(&mut self, pic: &Pic) -> io::Result<()> {
        let img = &pic.img;
        let (w, h) = (img.width(), img.height());
        let color = img.color();
        let deep = color.bytes_per_pixel() / color.channel_count() > 1;
        let mut mask = None;
        if color.has_alpha() {
            let alpha = if let Some(px) = img.as_rgba8() {
                Plane::plain(paint::alpha(px), 1)
            } else if deep {
                Plane::deep(&img.to_rgba16().pixels().map(|p| p[3]).collect::<Vec<_>>(), 1)
            } else {
                Plane::plain(img.to_rgba8().pixels().map(|p| p[3]).collect::<Vec<_>>(), 1)
            };
            // A picture that is solid everywhere needs no mask.
            if alpha.pixels.par_iter().any(|a| *a != 255) {
                mask = Some(alpha);
            }
        }
        let mut plane = match (deep, color.has_color()) {
            _ if matches!(color, ColorType::L8 | ColorType::Rgb8) => Plane::plain(img.as_bytes(), color.channel_count() as usize),
            (false, true) if let Some(px) = img.as_rgba8() => Plane::plain(paint::keep(px, 4, 3), 3),
            (false, false) => Plane::plain(img.to_luma8().into_raw(), 1),
            (false, true) => Plane::plain(img.to_rgb8().into_raw(), 3),
            (true, false) => Plane::deep(&img.to_luma16(), 1),
            (true, true) => Plane::deep(&img.to_rgb16(), 3),
        };
        let mut space = self.color_space(pic.icc.as_deref(), plane.channels as u8)?;
        if space == "/DeviceRGB" && plane.bytes == 1 && paint::is_gray(&plane.pixels, 1) {
            plane = Plane::plain(paint::keep(&plane.pixels, 3, 1), 1);
            space = "/DeviceGray".into();
        }
        let small = |p: &Plane, space: &str| p.pack(w as usize, space);
        let ((mut dict, pixels), mask) = rayon::join(|| small(&plane, &space), || mask.map(|m| small(&m, "/DeviceGray")));
        let base = format!("/Type /XObject /Subtype /Image /Width {w} /Height {h}");
        if let Some((form, pixels)) = mask {
            dict += &format!(" /SMask {} 0 R", self.stream(&format!("{base} {form}"), &pixels)?);
        }
        let image = self.stream(&format!("{base} {dict}"), &pixels)?;
        self.page(image, w, h, 96.0, 0)
    }

    pub fn finish(mut self) -> io::Result<()> {
        let kids: String = self.pages.iter().map(|p| format!("{p} 0 R ")).collect();
        self.offsets[0] = self.pos;
        self.put(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n")?;
        self.offsets[1] = self.pos;
        let count = self.pages.len();
        self.put(format!("2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {count} >>\nendobj\n").as_bytes())?;
        let start = self.pos;
        let size = self.offsets.len() + 1;
        let mut table = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for o in &self.offsets {
            table += &format!("{o:010} 00000 n \n");
        }
        table += &format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n");
        self.put(table.as_bytes())?;
        self.w.flush()
    }
}

/// The strongest level takes too long for a large input.
fn strength(length: usize) -> i32 {
    if length < 1 << 18 { 12 } else if length < 6 << 20 { 11 } else { 9 }
}

/// The pixels of a picture or of its mask, with 1 or 2 bytes for each value.
struct Plane<'a> {
    pixels: Cow<'a, [u8]>,
    channels: usize,
    bytes: usize,
}

impl<'a> Plane<'a> {
    fn plain(pixels: impl Into<Cow<'a, [u8]>>, channels: usize) -> Self {
        Plane { pixels: pixels.into(), channels, bytes: 1 }
    }

    /// Many pictures with 16 bits only have values that 8 bits can hold.
    fn deep(values: &[u16], channels: usize) -> Self {
        if values.iter().all(|v| v % 257 == 0) {
            return Plane::plain(values.iter().map(|v| *v as u8).collect::<Vec<_>>(), channels);
        }
        Plane { pixels: values.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<_>>().into(), channels, bytes: 2 }
    }

    /// Packs the pixels in their smallest form: few bits, a list of colors, or rows with the filters of PNG.
    /// Also gives the words that tell a reader about the form.
    fn pack(&self, width: usize, space: &str) -> (String, Vec<u8>) {
        let (mut space, mut bits) = (space.to_string(), self.bytes * 8);
        let mut few = None;
        if self.bytes == 1 && self.channels == 1 {
            few = paint::even_shades(&self.pixels);
        } else if self.bytes == 1 && let Some((colors, places)) = paint::few_colors(&self.pixels) {
            let table: String = colors.as_flattened().iter().map(|v| format!("{v:02X}")).collect();
            space = format!("[/Indexed {space} {} <{table}>]", colors.len() - 1);
            few = Some((match colors.len() { 0..=2 => 1, 3..=4 => 2, 5..=16 => 4, _ => 8 }, places));
        }
        let mut parameters = String::new();
        let data = if let Some((small, places)) = few {
            bits = small;
            Cow::Owned(pack_bits(&places, width, small))
        } else {
            let step = self.channels * self.bytes;
            let rows = pack::best_rows(&self.pixels, width * step, step, false, 1).remove(0).1;
            // Drawings can be smaller without a filter.
            if pack::is_mostly(0, &rows, width * step) {
                Cow::Borrowed(&self.pixels[..])
            } else {
                parameters = format!(" /DecodeParms << /Predictor 15 /Colors {} /BitsPerComponent {bits} /Columns {width} >>", self.channels);
                Cow::Owned(rows)
            }
        };
        let form = format!("/BitsPerComponent {bits} /ColorSpace {space} /Filter /FlateDecode{parameters}");
        // Values with 2 bytes need a stronger level.
        (form, pack::zlib(&data, strength(data.len()).max(if self.bytes == 2 { 10 } else { 0 })))
    }
}

/// Puts several values into each byte. Every row starts with a new byte.
fn pack_bits(values: &[u8], width: usize, bits: usize) -> Vec<u8> {
    if bits == 8 {
        return values.to_vec();
    }
    let share = 8 / bits;
    let byte = |part: &[u8]| part.iter().enumerate().fold(0, |byte, (i, v)| byte | v << (8 - bits * (i + 1)));
    values.chunks(width).flat_map(|row| row.chunks(share).map(byte)).collect()
}

/// The size of the page for a picture of `w` by `h` pixels, in points.
fn page_size(w: u32, h: u32, dpi: f64) -> (f64, f64) {
    // PDF readers accept pages up to 14400 points wide.
    let scale = (72.0 / dpi).min(14400.0 / w.max(h).max(1) as f64);
    (w as f64 * scale, h as f64 * scale)
}

/// The size of the page that a picture becomes, as a reader shows it. `size` is the upright size in pixels,
/// and `jpeg` is the start of the file if it is a JPEG.
pub fn picture_size((w, h): (u32, u32), jpeg: Option<&[u8]>) -> (f64, f64) {
    page_size(w, h, jpeg.and_then(read_jpeg).map_or(96.0, |j| j.dpi))
}

/// Splits the header of a JPEG into `(marker, start, end)` segments. `start` points at the 0xFF byte.
fn jpeg_segments(b: &[u8]) -> Vec<(u8, usize, usize)> {
    let mut segments = vec![];
    let mut i = 2;
    while i + 4 <= b.len() && b[i] == 0xFF {
        let marker = b[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        let end = i + 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if end > b.len() || end < i + 4 {
            break;
        }
        segments.push((marker, i, end));
        if marker == 0xDA {
            break;
        }
        i = end;
    }
    segments
}

fn read_jpeg(b: &[u8]) -> Option<Jpeg> {
    if b.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut info = Jpeg { width: 0, height: 0, channels: 0, rotation: 0, dpi: 96.0, icc: vec![] };
    let mut icc_parts = vec![];
    for (marker, start, end) in jpeg_segments(b) {
        let d = &b[start + 4..end];
        match marker {
            0xC0..=0xC2 => {
                if *d.first()? != 8 {
                    return None;
                }
                info.height = u16::from_be_bytes([*d.get(1)?, *d.get(2)?]) as u32;
                info.width = u16::from_be_bytes([*d.get(3)?, *d.get(4)?]) as u32;
                info.channels = *d.get(5)?;
            }
            0xE0 if d.starts_with(b"JFIF\0") && d.len() >= 12 => {
                let x = u16::from_be_bytes([d[8], d[9]]) as f64;
                let y = u16::from_be_bytes([d[10], d[11]]) as f64;
                let dpi = if d[7] == 2 { x * 2.54 } else { x };
                if matches!(d[7], 1 | 2) && x == y && dpi >= 36.0 {
                    info.dpi = dpi;
                }
            }
            0xE1 if d.starts_with(b"Exif\0\0") => {
                info.rotation = match Orientation::from_exif_chunk(&d[6..]) {
                    None | Some(Orientation::NoTransforms) => 0,
                    Some(Orientation::Rotate90) => 90,
                    Some(Orientation::Rotate180) => 180,
                    Some(Orientation::Rotate270) => 270,
                    // A page cannot be mirrored with /Rotate.
                    Some(_) => return None,
                };
            }
            0xE2 if d.starts_with(b"ICC_PROFILE\0") && d.len() > 14 => icc_parts.push((d[12], &d[14..])),
            _ => {}
        }
    }
    icc_parts.sort_by_key(|p| p.0);
    info.icc = icc_parts.iter().flat_map(|p| p.1).copied().collect();
    // CMYK files differ in how they store ink values, so they are decoded instead.
    (matches!(info.channels, 1 | 3) && info.width > 0 && info.height > 0).then_some(info)
}

/// Removes EXIF, XMP, IPTC and comments. The compressed pixels do not change.
fn strip_jpeg(b: &[u8]) -> Vec<u8> {
    let mut out = b[..2].to_vec();
    let mut rest = 2;
    for (marker, start, end) in jpeg_segments(b) {
        if marker == 0xDA {
            rest = start;
            break;
        }
        if !matches!(marker, 0xE1 | 0xED | 0xFE) {
            out.extend_from_slice(&b[start..end]);
        }
        rest = end;
    }
    out.extend_from_slice(&b[rest..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_ranges_stay_inside_the_file() {
        assert_eq!(chosen(None, 5), 0..5);
        assert_eq!(chosen(Some((2.0, 3.0)), 5), 1..3);
        assert_eq!(chosen(Some((4.0, 99.0)), 5), 3..5);
        assert_eq!(chosen(Some((9.0, 2.0)), 5), 4..5);
    }

    /// Reads the values of a picture in a PDF, and of its mask, as 16 bits.
    fn values(doc: &Document, s: &Stream) -> (Vec<u16>, Option<Vec<u16>>) {
        let number = |key: &[u8]| s.dict.get(key).unwrap().as_i64().unwrap() as usize;
        let (width, bits) = (number(b"Width"), number(b"BitsPerComponent"));
        let space = s.dict.get(b"ColorSpace").unwrap();
        let table = space.as_array().ok().map(|a| a[3].as_str().unwrap().to_vec());
        let channels = if table.is_some() || space.as_name().is_ok_and(|n| n == b"DeviceGray") { 1 } else { 3 };
        let data = s.decompressed_content().unwrap();
        let most = (1u32 << bits) - 1;
        let mut out = vec![];
        for row in data.chunks((width * channels * bits).div_ceil(8)) {
            for i in 0..width * channels {
                let byte = row[i * bits / 8] as u32;
                let v = if bits == 16 { byte << 8 | row[i * 2 + 1] as u32 } else { byte >> (8 - bits - i * bits % 8) & most };
                match &table {
                    Some(t) => out.extend(t[v as usize * 3..][..3].iter().map(|v| *v as u16 * 257)),
                    // Gray counts for all three colors.
                    None => out.extend(std::iter::repeat_n((v * (65535 / most)) as u16, if channels == 1 { 3 } else { 1 })),
                }
            }
        }
        let mask = s.dict.get(b"SMask").ok().map(|m| values(doc, doc.get_object(m.as_reference().unwrap()).unwrap().as_stream().unwrap()).0);
        (out, mask)
    }

    #[test]
    fn pictures_in_every_form_keep_their_pixels() {
        use ::image::{DynamicImage, ImageBuffer, Luma, LumaA, Rgb, Rgba};
        let (w, h) = (37, 21);
        let n = |x: u32, y: u32| x * 31 + y * y * 7 + x * y;
        let pictures: [(DynamicImage, i64); 9] = [
            (ImageBuffer::from_fn(w, h, |x, y| Luma([(n(x, y) % 2 * 255) as u8])).into(), 1),
            (ImageBuffer::from_fn(w, h, |x, y| Luma([(n(x, y) % 16 * 17) as u8])).into(), 4),
            (ImageBuffer::from_fn(w, h, |x, y| Luma([n(x, y) as u8])).into(), 8),
            (ImageBuffer::from_fn(w, h, |x, y| Rgb([(n(x, y) % 4) as u8, 9, 200])).into(), 2),
            (ImageBuffer::from_fn(w, h, |x, y| Rgb([(n(x, y) % 200) as u8, 9, 200])).into(), 8),
            (ImageBuffer::from_fn(w, h, |x, y| Rgb([x as u8, y as u8, n(x, y) as u8])).into(), 8),
            (ImageBuffer::from_fn(w, h, |x, y| Rgba([n(x, y) as u8, x as u8, y as u8, (x % 2 * 255) as u8])).into(), 8),
            (ImageBuffer::from_fn(w, h, |x, y| Rgb([(n(x, y) * 91) as u16, x as u16 * 900, 65535 - y as u16])).into(), 16),
            (ImageBuffer::from_fn(w, h, |x, y| LumaA([n(x, y) as u16 % 256 * 257, y as u16 * 1000])).into(), 8),
        ];
        for (i, (img, bits)) in pictures.into_iter().enumerate() {
            let mut file = vec![];
            let mut writer = Writer::new(&mut file).unwrap();
            writer.picture_page(&Pic::new(img.clone())).unwrap();
            writer.finish().unwrap();
            let doc = Document::load_mem(&file).unwrap();
            let picture = doc.objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.dict.has(b"Subtype")).last().unwrap();
            let (pixels, mask) = values(&doc, picture);
            assert_eq!(picture.dict.get(b"BitsPerComponent").unwrap().as_i64().unwrap(), bits, "{i}");
            assert!(pixels == img.to_rgb16().into_raw(), "{i}");
            let alpha: Vec<u16> = img.to_rgba16().pixels().flat_map(|p| [p[3]; 3]).collect();
            assert!(mask.map_or(!img.color().has_alpha(), |m| m == alpha), "{i}");
        }
    }

    #[test]
    fn smaller_streams_have_the_same_data() {
        let text = "0 0 m 10 10 l S\n".repeat(200).into_bytes();
        let weak = miniz_oxide::deflate::compress_to_vec_zlib(&text, 1);
        let mut doc = Document::with_version("1.4");
        let plain = doc.add_object(Stream::new(lopdf::dictionary! {}, text.clone()));
        let packed = doc.add_object(Stream::new(lopdf::dictionary! { "Filter" => vec!["FlateDecode".into()] }, weak.clone()));
        let broken = doc.add_object(Stream::new(lopdf::dictionary! { "Filter" => "FlateDecode" }, weak[..20].to_vec()));
        let twin = doc.add_object(Stream::new(lopdf::dictionary! {}, text.clone()));
        let list = doc.add_object(vec![Object::Reference(plain), Object::Reference(twin)]);
        merge_twins(&mut doc);
        pack_streams(&mut doc);
        assert_eq!(doc.objects[&list], Object::Array(vec![plain.into(), plain.into()]));
        assert!(!doc.objects.contains_key(&twin));
        let mut file = vec![];
        save(&mut doc, &mut file).unwrap();
        let doc = Document::load_mem(&file).unwrap();
        let read = |id| doc.objects[&id].as_stream().unwrap();
        assert!(read(plain).decompressed_content().unwrap() == text && read(packed).decompressed_content().unwrap() == text);
        assert!(read(packed).content.len() < weak.len());
        assert_eq!(read(broken).content, weak[..20]);
    }
}
