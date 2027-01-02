//! Writes pictures into PDF files, and draws PDF pages with the renderer built into Windows.

use super::image::{self, Pic};
use super::{Job, Res, err};
use ::image::metadata::Orientation;
use std::io::{self, Write};
use std::path::Path;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::core::HSTRING;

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
    let png = render(&doc, page, limit as f64 / size.Width.max(size.Height).max(1.0) as f64).ok()?;
    ::image::load_from_memory(&png).ok()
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
    for (done, i) in chosen.enumerate() {
        job.check()?;
        let png = render(&doc, i as u32, job.options.dpi as f64 / 96.0).map_err(&bad)?;
        let out = if total == 1 { job.out() } else { job.out_part(&image::number(i + 1, total)) };
        let limit = job.options.limit_bytes();
        if job.to.id == "png" && (limit == 0 || png.len() as u64 <= limit) {
            std::fs::write(&out, png).map_err(err("Cannot write the image"))?;
        } else {
            let img = ::image::load_from_memory(&png).map_err(err("Cannot draw the page"))?;
            let _ = image::save_fitted(job, &mut Pic::new(img.to_rgb8().into()), &out)?;
        }
        (job.progress)((done + 1) as f32 / count as f32);
    }
    Ok((count > 1).then(|| format!("{count} pages, one file each")))
}

/// Draws a page. `scale` 1 is 96 DPI.
fn render(doc: &PdfDocument, i: u32, scale: f64) -> windows::core::Result<Vec<u8>> {
    let page = doc.GetPage(i)?;
    let size = page.Size()?;
    let options = PdfPageRenderOptions::new()?;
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
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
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

    /// Embeds the JPEG bytes as they are. Returns `false` if this kind of JPEG has to be decoded first.
    pub fn jpeg_page(&mut self, mut bytes: Vec<u8>, strip: bool) -> io::Result<bool> {
        let Some(info) = read_jpeg(&bytes) else { return Ok(false) };
        if strip {
            bytes = strip_jpeg(&bytes);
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
        let bits = if deep { 16 } else { 8 };
        let channels = if color.has_color() { 3 } else { 1 };
        let big_endian = |v: Vec<u16>| v.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        let pixels = match (deep, channels) {
            (false, 1) => img.to_luma8().into_raw(),
            (false, _) => img.to_rgb8().into_raw(),
            (true, 1) => big_endian(img.to_luma16().into_raw()),
            (true, _) => big_endian(img.to_rgb16().into_raw()),
        };
        let base = format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /BitsPerComponent {bits}");
        let mut mask = String::new();
        if color.has_alpha() {
            let alpha = if deep {
                big_endian(img.to_rgba16().pixels().map(|p| p[3]).collect())
            } else {
                img.to_rgba8().pixels().map(|p| p[3]).collect()
            };
            let id = self.flate(&format!("{base} /ColorSpace /DeviceGray"), &alpha)?;
            mask = format!("/SMask {id} 0 R");
        }
        let space = self.color_space(pic.icc.as_deref(), channels)?;
        let image = self.flate(&format!("{base} /ColorSpace {space} {mask}"), &pixels)?;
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
}
