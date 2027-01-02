//! Reads the personal details that pictures, PDF files and documents carry, such as the author or the location.
//! Files are untrusted, so every read is checked and every size has a limit.

use crate::formats::{Family, Fmt};
use miniz_oxide::inflate::{decompress_to_vec_with_limit, decompress_to_vec_zlib_with_limit};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The most bytes that are read or unpacked for one detail.
const MOST: usize = 4 << 20;

/// The details of a file, as "Author: Ada". Each name is there once, and the first value stays.
#[derive(Default)]
struct Found(Vec<String>);

impl Found {
    fn add(&mut self, name: &str, value: Option<String>) {
        let Some(value) = value else { return };
        let value = value.replace('\0', " ").split_whitespace().collect::<Vec<_>>().join(" ");
        let known = self.0.iter().any(|f| f.strip_prefix(name).is_some_and(|rest| rest.starts_with(": ")));
        if !value.is_empty() && !known {
            self.0.push(format!("{name}: {}", value.chars().take(200).collect::<String>()));
        }
    }
}

/// Reads the details. Returns nothing if Morphite cannot read them in this format. `exif` is the block of a picture,
/// if its decoder found one.
pub fn read(path: &Path, format: Fmt, exif: Option<Vec<u8>>) -> Option<Vec<String>> {
    let mut found = Found::default();
    let file = File::open(path).ok()?;
    match format.family {
        Family::Image if format.id != "svg" => picture(&file, format, exif, &mut found),
        Family::Pdf => pdf(&head(&file, 512 << 20), &mut found),
        Family::Word | Family::Slides | Family::Sheet if !matches!(format.id, "txt" | "html") => {
            match bytes_at(&file, 0, 4)?.as_slice() {
                b"PK\x03\x04" => office(&file, &mut found),
                b"\xD0\xCF\x11\xE0" => old_office(path, &mut found)?,
                _ if format.id == "rtf" => rtf(&head(&file, MOST), &mut found),
                _ => return None,
            }
        }
        _ => return None,
    }
    Some(found.0)
}

/// The EXIF block of a HEIC or AVIF picture.
pub fn heif_exif(path: &Path) -> Option<Vec<u8>> {
    heif_item(&File::open(path).ok()?, b"Exif")
}

fn bytes_at(mut file: &File, at: u64, len: usize) -> Option<Vec<u8>> {
    if len > MOST {
        return None;
    }
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut bytes = vec![0; len];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn head(mut file: &File, most: usize) -> Vec<u8> {
    let mut bytes = vec![];
    let _ = file.seek(SeekFrom::Start(0)).and_then(|_| file.take(most as u64).read_to_end(&mut bytes));
    bytes
}

fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    let first = *what.first()?;
    let mut at = 0;
    while let Some(i) = data.get(at..)?.iter().position(|b| *b == first) {
        if data[at + i..].starts_with(what) {
            return Some(at + i);
        }
        at += i + 1;
    }
    None
}

fn rfind(data: &[u8], what: &[u8]) -> Option<usize> {
    (0..=data.len().checked_sub(what.len())?).rev().find(|i| data[*i..].starts_with(what))
}

/// "2024-05-31T10:20:30+02:00" and "2024:05:31 10:20:30" become "2024-05-31 10:20:30".
fn date(text: String) -> String {
    let text: String = text.trim().chars().take(19).collect();
    let text = text.replacen('T', " ", 1);
    if text.as_bytes().get(4) == Some(&b':') { text.replacen(':', "-", 2) } else { text }
}

// Pictures

fn picture(file: &File, format: Fmt, exif: Option<Vec<u8>>, found: &mut Found) {
    let start = bytes_at(file, 0, 16).unwrap_or_default();
    let boxes = start.get(4..8) == Some(b"ftyp");
    match exif.or_else(|| if boxes { heif_item(file, b"Exif") } else { None }) {
        Some(block) => read_exif(&block, found),
        None if boxes && format.id == "raw" => canon(file, found),
        None if start.starts_with(b"FUJIFILM") => {
            // The camera puts a small JPEG with the details into its file.
            let jpeg = bytes_at(file, 84, 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64);
            let part = jpeg.and_then(|at| {
                let length = file.metadata().ok()?.len();
                bytes_at(file, at, length.checked_sub(at)?.min(1 << 16) as usize)
            });
            if let Some((part, at)) = part.and_then(|p| find(&p, b"Exif\0\0").map(|at| (p, at))) {
                read_exif(&part[at..], found);
            }
        }
        // These files are a TIFF as a whole.
        None if matches!(format.id, "raw" | "tiff") => {
            let read = |at: usize, len: usize| bytes_at(file, at as u64, len);
            if let Some(tiff) = Tiff::new(&read) {
                tiff.facts(found);
                let xmp = tiff.main().and_then(|dir| tiff.entry(dir, 700)).and_then(|(at, n)| tiff.get(tiff.long(at)?, n));
                if let Some(text) = xmp {
                    read_xmp(&String::from_utf8_lossy(&text), found);
                }
            }
        }
        None => {}
    }
    if start.starts_with(b"\x89PNG") {
        png_text(file, found);
    }
    // XMP is plain text near the start or the end.
    let length = file.metadata().map_or(0, |m| m.len());
    let first = head(file, MOST / 2);
    let rest = length.saturating_sub(first.len() as u64).min(1 << 20);
    let last = bytes_at(file, length - rest, rest as usize).unwrap_or_default();
    for part in [first, last] {
        if let Some(text) = xmp_in(&part) {
            read_xmp(&text, found);
        }
    }
}

/// A TIFF structure. EXIF has the same one. `read` returns bytes at a place.
struct Tiff<'a> {
    read: &'a dyn Fn(usize, usize) -> Option<Vec<u8>>,
    big: bool,
}

impl<'a> Tiff<'a> {
    fn new(read: &'a dyn Fn(usize, usize) -> Option<Vec<u8>>) -> Option<Tiff<'a>> {
        let order = read(0, 2)?;
        matches!(order.as_slice(), b"II" | b"MM").then(|| Tiff { read, big: order == b"MM" })
    }

    fn get(&self, at: usize, len: usize) -> Option<Vec<u8>> {
        (self.read)(at, len)
    }

    fn short(&self, at: usize) -> Option<usize> {
        let b: [u8; 2] = self.get(at, 2)?.try_into().ok()?;
        Some(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) } as usize)
    }

    fn long(&self, at: usize) -> Option<usize> {
        let b: [u8; 4] = self.get(at, 4)?.try_into().ok()?;
        Some(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) } as usize)
    }

    /// The first directory.
    fn main(&self) -> Option<usize> {
        self.long(4)
    }

    /// The place of a value in the directory at `dir`, with its number of parts.
    fn entry(&self, dir: usize, tag: usize) -> Option<(usize, usize)> {
        let count = self.short(dir)?;
        let at = (0..count).map(|i| dir + 2 + i * 12).find(|at| self.short(*at) == Some(tag))?;
        Some((at + 8, self.long(at + 4)?))
    }

    fn words(&self, dir: usize, tag: usize) -> Option<String> {
        let (at, count) = self.entry(dir, tag)?;
        let at = if count > 4 { self.long(at)? } else { at };
        let bytes = self.get(at, count.min(2000))?;
        let text = String::from_utf8_lossy(&bytes).trim_matches(['\0', ' ']).to_string();
        (!text.is_empty()).then_some(text)
    }

    /// Adds the details from all directories.
    fn facts(&self, found: &mut Found) {
        let Some(main) = self.main() else { return };
        let inner = |tag| self.entry(main, tag).and_then(|(at, _)| self.long(at));
        if let Some(gps) = inner(0x8825) {
            self.gps(gps, found);
        }
        self.camera(main, found);
        if let Some(dir) = inner(0x8769) {
            self.shot(dir, found);
        }
        self.rest(main, found);
    }

    fn gps(&self, dir: usize, found: &mut Found) {
        let degrees = |tag: usize, side: usize| -> Option<f64> {
            let at = self.long(self.entry(dir, tag)?.0)?;
            let part = |i: usize| Some(self.long(at + i * 8)? as f64 / self.long(at + i * 8 + 4)?.max(1) as f64);
            let value = part(0)? + part(1)? / 60.0 + part(2)? / 3600.0;
            Some(if matches!(self.words(dir, side)?.as_str(), "S" | "W") { -value } else { value })
        };
        if let (Some(a), Some(b)) = (degrees(2, 1), degrees(4, 3)) {
            found.add("Location", Some(format!("{a:.4}, {b:.4}")));
        }
    }

    fn camera(&self, dir: usize, found: &mut Found) {
        found.add("Camera", self.words(dir, 0x110).or_else(|| self.words(dir, 0x10F)));
    }

    fn shot(&self, dir: usize, found: &mut Found) {
        found.add("Date", self.words(dir, 0x9003).map(date));
        found.add("Lens", self.words(dir, 0xA434));
        found.add("Owner", self.words(dir, 0xA430));
        found.add("Camera number", self.words(dir, 0xA431));
    }

    fn rest(&self, dir: usize, found: &mut Found) {
        found.add("Date", self.words(dir, 0x132).map(date));
        found.add("Author", self.words(dir, 0x13B));
        found.add("Program", self.words(dir, 0x131));
        found.add("Description", self.words(dir, 0x10E));
        found.add("Copyright", self.words(dir, 0x8298));
    }
}

fn read_exif(data: &[u8], found: &mut Found) {
    // JPEG files put this name in front of the block.
    let data = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
    if let Some(tiff) = Tiff::new(&|at, len| data.get(at..at.checked_add(len)?).map(<[u8]>::to_vec)) {
        tiff.facts(found);
    }
}

/// The boxes between two places of an MP4 or HEIF file: the name, the start of the content and its end.
pub fn boxes(file: &File, mut at: u64, end: u64) -> Vec<([u8; 4], u64, u64)> {
    let mut list = vec![];
    while at + 8 <= end && list.len() < 1000 {
        let Some(b) = bytes_at(file, at, 8) else { break };
        let (mut size, mut start) = (u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64, at + 8);
        if size == 1 {
            let Some(b) = bytes_at(file, start, 8) else { break };
            (size, start) = (b.iter().fold(0, |n, b| n << 8 | *b as u64), start + 8);
        } else if size == 0 {
            size = end - at;
        }
        let stop = at.saturating_add(size).min(end);
        if stop < start {
            break;
        }
        list.push(([b[4], b[5], b[6], b[7]], start, stop));
        at = stop;
    }
    list
}

/// A CR3 file of Canon keeps each directory in a box of its own.
fn canon(file: &File, found: &mut Found) {
    let length = file.metadata().map_or(0, |m| m.len());
    let inside = |list: Vec<([u8; 4], u64, u64)>, name: &[u8; 4], skip: u64| {
        list.into_iter().find(|b| &b.0 == name).map(|b| boxes(file, b.1 + skip, b.2)).unwrap_or_default()
    };
    // The box of the maker starts with a number of 16 bytes.
    let parts = inside(inside(boxes(file, 0, length), b"moov", 0), b"uuid", 16);
    for (name, step) in [(b"CMT4", 0), (b"CMT1", 1), (b"CMT2", 2), (b"CMT1", 3)] {
        let Some(part) = parts.iter().find(|p| &p.0 == name) else { continue };
        let Some(data) = bytes_at(file, part.1, (part.2 - part.1) as usize) else { continue };
        let read = |at: usize, len: usize| data.get(at..at.checked_add(len)?).map(<[u8]>::to_vec);
        let Some(tiff) = Tiff::new(&read) else { continue };
        let Some(dir) = tiff.main() else { continue };
        match step {
            0 => tiff.gps(dir, found),
            1 => tiff.camera(dir, found),
            2 => tiff.shot(dir, found),
            _ => tiff.rest(dir, found),
        }
    }
}

/// The content of the first item of a kind in a HEIF file. The EXIF item starts after its own small header.
fn heif_item(file: &File, kind: &[u8; 4]) -> Option<Vec<u8>> {
    let length = file.metadata().ok()?.len();
    let meta = boxes(file, 0, length).into_iter().find(|b| &b.0 == b"meta")?;
    let parts = boxes(file, meta.1 + 4, meta.2);
    let content = |name: &[u8; 4]| {
        let b = parts.iter().find(|b| &b.0 == name)?;
        bytes_at(file, b.1, (b.2 - b.1) as usize)
    };
    let number = |d: &[u8], at: &mut usize, size: usize| -> Option<u64> {
        let b = d.get(*at..at.checked_add(size)?)?;
        *at += size;
        Some(b.iter().fold(0, |n, b| n << 8 | *b as u64))
    };
    // The list of the items and their kinds.
    let list = content(b"iinf")?;
    let mut at = if *list.first()? == 0 { 6 } else { 8 };
    let mut wanted = None;
    while let Some(size) = number(&list, &mut at, 4) {
        let item = list.get(at..at.checked_add((size as usize).checked_sub(4)?)?)?;
        at += item.len();
        if !item.starts_with(b"infe") {
            continue;
        }
        let version = *item.get(4)?;
        let mut p = 8;
        let id = number(item, &mut p, if version >= 3 { 4 } else { 2 })?;
        if version >= 2 && item.get(p + 2..p + 6) == Some(kind) {
            wanted = Some(id);
            break;
        }
    }
    let wanted = wanted?;
    // The places of the items.
    let d = content(b"iloc")?;
    let version = *d.first()?;
    let (a, b) = (*d.get(4)? as usize, *d.get(5)? as usize);
    let (offset, size, base, index) = (a >> 4, a & 15, b >> 4, if version > 0 { b & 15 } else { 0 });
    let mut at = 6;
    let wide = if version < 2 { 2 } else { 4 };
    for _ in 0..number(&d, &mut at, wide)? {
        let id = number(&d, &mut at, wide)?;
        let method = if version > 0 { number(&d, &mut at, 2)? & 15 } else { 0 };
        at += 2;
        let start = number(&d, &mut at, base)?;
        let mut data = vec![];
        for _ in 0..number(&d, &mut at, 2)? {
            at += index;
            let from = start.checked_add(number(&d, &mut at, offset)?)?;
            let len = number(&d, &mut at, size)? as usize;
            if id == wanted && data.len() + len <= MOST {
                // With method 1 the place counts from the start of the box "idat".
                let shift = if method == 1 { parts.iter().find(|b| &b.0 == b"idat")?.1 } else { 0 };
                data.extend(bytes_at(file, from.checked_add(shift)?, len)?);
            }
        }
        if id == wanted {
            let skip = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
            return data.get(skip.checked_add(4)?..).map(<[u8]>::to_vec);
        }
    }
    None
}

fn png_text(file: &File, found: &mut Found) {
    let mut at = 8;
    while let Some(b) = bytes_at(file, at, 8) {
        let len = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
        let kind = &b[4..];
        if matches!(kind, b"tEXt" | b"zTXt" | b"iTXt")
            && let Some((name, value)) = bytes_at(file, at + 8, len).and_then(|d| png_words(kind, &d))
        {
            let name = match name.as_str() {
                "Title" | "Author" | "Description" | "Comment" | "Copyright" => name.as_str(),
                "Software" => "Program",
                // Programs that make pictures with AI write the request here.
                "parameters" | "prompt" => "Prompt",
                "Creation Time" | "date:create" => "Date",
                _ => "",
            };
            if name == "Date" {
                found.add(name, Some(date(value)));
            } else if !name.is_empty() {
                found.add(name, Some(value));
            }
        }
        at += len as u64 + 12;
    }
}

fn png_words(kind: &[u8], data: &[u8]) -> Option<(String, String)> {
    let end = data.iter().position(|b| *b == 0)?;
    let latin = |b: &[u8]| b.iter().map(|b| *b as char).collect::<String>();
    let (name, rest) = (latin(&data[..end]), &data[end + 1..]);
    let unpack = |b: &[u8]| decompress_to_vec_zlib_with_limit(b, MOST).ok();
    let value = match kind {
        b"tEXt" => latin(rest),
        b"zTXt" => latin(&unpack(rest.get(1..)?)?),
        _ => {
            // Two bytes about the compression, then a language and a translated name.
            let mut text = rest.get(2..)?;
            for _ in 0..2 {
                text = &text[text.iter().position(|b| *b == 0)? + 1..];
            }
            let bytes = if rest[0] == 1 { unpack(text)? } else { text.to_vec() };
            String::from_utf8_lossy(&bytes).into_owned()
        }
    };
    Some((name, value))
}

// XMP and other XML

fn xmp_in(data: &[u8]) -> Option<String> {
    let start = find(data, b"<x:xmpmeta")?;
    let end = start + find(&data[start..], b"</x:xmpmeta>")?;
    Some(String::from_utf8_lossy(&data[start..end]).into_owned())
}

fn read_xmp(xml: &str, found: &mut Found) {
    found.add("Title", property(xml, "dc:title"));
    found.add("Author", property(xml, "dc:creator"));
    found.add("Description", property(xml, "dc:description"));
    found.add("Date", property(xml, "xmp:CreateDate").or_else(|| property(xml, "photoshop:DateCreated")).map(date));
    found.add("Program", property(xml, "xmp:CreatorTool"));
    found.add("Copyright", property(xml, "dc:rights"));
}

/// The text of an element or of an attribute.
fn property(xml: &str, name: &str) -> Option<String> {
    let element = || {
        let start = xml.match_indices(&format!("<{name}")).map(|m| m.0 + name.len() + 1).find(|at| {
            xml[*at..].starts_with(['>', ' ', '\n', '\r', '\t'])
        })?;
        let open = start + xml[start..].find('>')? + 1;
        if xml[..open].ends_with("/>") {
            return None;
        }
        let inner = &xml[open..open + xml[open..].find(&format!("</{name}>"))?];
        // A list has one element for each entry.
        let inner = inner.replace("</rdf:li>", "\u{1}");
        let mut text = String::new();
        let mut tag = false;
        for c in inner.chars() {
            match c {
                '<' => tag = true,
                '>' if tag => tag = false,
                _ if !tag => text.push(c),
                _ => {}
            }
        }
        Some(text.split('\u{1}').map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "))
    };
    let attribute = || {
        let key = format!("{name}=\"");
        let at = xml.match_indices(&key).map(|m| m.0).find(|at| xml[..*at].ends_with([' ', '\n', '\r', '\t']))? + key.len();
        Some(xml[at..at + xml[at..].find('"')?].to_string())
    };
    let text = element().or_else(attribute)?;
    let text = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&#39;", "'"), ("&amp;", "&")]
        .iter()
        .fold(text, |t, (from, to)| t.replace(from, to));
    (!text.trim().is_empty()).then_some(text)
}

// Documents

/// Reads one file from a ZIP archive.
fn unzip(file: &File, name: &str) -> Option<String> {
    let length = file.metadata().ok()?.len();
    let tail = length.min(66_000);
    let end = bytes_at(file, length - tail, tail as usize)?;
    let end = &end[rfind(&end, b"PK\x05\x06")?..];
    let number = |d: &[u8], at: usize, size: usize| -> Option<usize> {
        Some(d.get(at..at + size)?.iter().rev().fold(0, |n, b| n << 8 | *b as usize))
    };
    let list = bytes_at(file, number(end, 16, 4)? as u64, number(end, 12, 4)?)?;
    let mut at = 0;
    while list.get(at..at + 4)? == b"PK\x01\x02" {
        let d = &list[at..];
        let (method, size) = (number(d, 10, 2)?, number(d, 20, 4)?);
        let (a, b, c) = (number(d, 28, 2)?, number(d, 30, 2)?, number(d, 32, 2)?);
        if d.get(46..46 + a)? == name.as_bytes() {
            let place = number(d, 42, 4)? as u64;
            let local = bytes_at(file, place, 30)?;
            let data = bytes_at(file, place + 30 + (number(&local, 26, 2)? + number(&local, 28, 2)?) as u64, size)?;
            let data = if method == 8 { decompress_to_vec_with_limit(&data, MOST).ok()? } else { data };
            return Some(String::from_utf8_lossy(&data).into_owned());
        }
        at += 46 + a + b + c;
    }
    None
}

fn office(file: &File, found: &mut Found) {
    if let Some(xml) = unzip(file, "docProps/core.xml") {
        found.add("Author", property(&xml, "dc:creator"));
        found.add("Last changed by", property(&xml, "cp:lastModifiedBy"));
        found.add("Title", property(&xml, "dc:title"));
        found.add("Date", property(&xml, "dcterms:created").map(date));
        found.add("Comment", property(&xml, "dc:description"));
    }
    if let Some(xml) = unzip(file, "docProps/app.xml") {
        found.add("Company", property(&xml, "Company"));
        found.add("Manager", property(&xml, "Manager"));
        found.add("Program", property(&xml, "Application"));
    }
    if let Some(xml) = unzip(file, "meta.xml") {
        found.add("Author", property(&xml, "meta:initial-creator"));
        found.add("Last changed by", property(&xml, "dc:creator"));
        found.add("Title", property(&xml, "dc:title"));
        found.add("Date", property(&xml, "meta:creation-date").map(date));
        found.add("Program", property(&xml, "meta:generator"));
    }
}

/// DOC, XLS and PPT. Windows can read their properties.
fn old_office(path: &Path, found: &mut Found) -> Option<()> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::PropertiesSystem::*;
    use windows::core::{HSTRING, PCWSTR};
    // Windows accepts full paths only.
    let path = HSTRING::from(std::path::absolute(path).ok()?.as_path());
    let store: IPropertyStore = unsafe { SHGetPropertyStoreFromParsingName(&path, None, GPS_DEFAULT) }.ok()?;
    let names = [
        ("Author", "System.Author"),
        ("Last changed by", "System.Document.LastAuthor"),
        ("Title", "System.Title"),
        ("Date", "System.Document.DateCreated"),
        ("Company", "System.Company"),
        ("Comment", "System.Comment"),
        ("Program", "System.ApplicationName"),
    ];
    for (name, key) in names {
        let value = unsafe {
            let mut id = Default::default();
            PSGetPropertyKeyFromName(PCWSTR(HSTRING::from(key).as_ptr()), &mut id).ok().and_then(|_| {
                let text = windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc(&store.GetValue(&id).ok()?).ok()?;
                let value = text.to_string().ok();
                CoTaskMemFree(Some(text.0 as _));
                value
            })
        };
        found.add(name, if name == "Date" { value.map(|v| date(v.replace('/', "-").replacen(':', " ", 1))) } else { value });
    }
    Some(())
}

fn rtf(data: &[u8], found: &mut Found) {
    let group = |name: &str| {
        let key = format!("{{\\{name} ");
        let at = find(data, key.as_bytes())? + key.len();
        let inner = &data[at..at + find(&data[at..], b"}")?];
        let mut text = String::new();
        let mut i = 0;
        while i < inner.len() {
            // A letter outside ASCII is \'e9 for example.
            let code = inner.get(i + 2..i + 4).filter(|_| inner[i..].starts_with(b"\\'"));
            match code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()) {
                Some(b) => (text, i) = (text + &(b as char).to_string(), i + 4),
                None => (text, i) = (text + &(inner[i] as char).to_string(), i + 1),
            }
        }
        Some(text)
    };
    found.add("Author", group("author"));
    found.add("Last changed by", group("operator"));
    found.add("Title", group("title"));
    found.add("Company", group("*\\company"));
}

// PDF

fn pdf(data: &[u8], found: &mut Found) {
    // The words in a protected file are encrypted.
    let protected = find(data, b"/Encrypt").is_some();
    if !protected && let Some(info) = pdf_info(data) {
        let words = |key: &str| pdf_words(data, &info, key);
        found.add("Author", words("/Author"));
        found.add("Title", words("/Title"));
        found.add("Description", words("/Subject"));
        found.add("Date", words("/CreationDate").map(pdf_date));
        found.add("Program", words("/Creator"));
        found.add("Program", words("/Producer"));
    }
    // The XMP of the document is at the end. Pictures inside can have their own.
    let text = rfind(data, b"<x:xmpmeta").and_then(|at| xmp_in(&data[at..]));
    if let Some(xmp) = text.filter(|x| x.contains("pdf:") || x.contains("application/pdf")) {
        read_xmp(&xmp, found);
        found.add("Program", property(&xmp, "pdf:Producer"));
    }
}

fn skip_space(d: &[u8]) -> &[u8] {
    let n = d.iter().position(|b| !b.is_ascii_whitespace() && *b != 0).unwrap_or(d.len());
    &d[n..]
}

/// Takes a number off the front.
fn take_number(d: &[u8]) -> Option<(usize, &[u8])> {
    let d = skip_space(d);
    let n = d.iter().position(|b| !b.is_ascii_digit()).unwrap_or(d.len());
    let value = std::str::from_utf8(&d[..n]).ok()?.parse().ok()?;
    Some((value, &d[n..]))
}

/// Reads a reference such as "12 0 R" and returns the number of the object.
fn reference(d: &[u8]) -> Option<usize> {
    let (id, rest) = take_number(d)?;
    let (_, rest) = take_number(rest)?;
    skip_space(rest).starts_with(b"R").then_some(id)
}

/// The object with the details of the document.
fn pdf_info(data: &[u8]) -> Option<Vec<u8>> {
    let mut end = data.len();
    while let Some(at) = rfind(&data[..end], b"/Info") {
        if let Some(id) = reference(&data[at + 5..]) {
            return pdf_object(data, id);
        }
        end = at;
    }
    None
}

fn pdf_object(data: &[u8], id: usize) -> Option<Vec<u8>> {
    let key = format!("{id} 0 obj");
    let mut end = data.len();
    while let Some(at) = rfind(&data[..end], key.as_bytes()) {
        if at == 0 || !data[at - 1].is_ascii_digit() {
            let body = &data[at + key.len()..];
            return Some(body[..find(body, b"endobj").unwrap_or(body.len()).min(MOST)].to_vec());
        }
        end = at + key.len() - 1;
    }
    // Newer files pack small objects into streams.
    let mut at = 0;
    while let Some(i) = find(&data[at..], b"/ObjStm") {
        let here = at + i;
        at = here + 7;
        if let Some(object) = packed_object(data, here, id) {
            return Some(object);
        }
    }
    None
}

fn packed_object(data: &[u8], at: usize, id: usize) -> Option<Vec<u8>> {
    let start = at.saturating_sub(2000);
    let start = start + rfind(&data[start..at], b" obj")?;
    let body = start + find(&data[start..], b"stream")?;
    let dict = &data[start..body];
    let value = |key: &[u8]| take_number(&dict[find(dict, key)? + key.len()..]).map(|v| v.0);
    let (count, first) = (value(b"/N")?, value(b"/First")?);
    let packed = &data[body + 6..];
    let packed = packed.strip_prefix(b"\r\n").or(packed.strip_prefix(b"\n")).unwrap_or(packed);
    let packed = &packed[..find(packed, b"endstream")?];
    let plain = if find(dict, b"/FlateDecode").is_some() {
        decompress_to_vec_zlib_with_limit(packed, MOST * 4).ok()?
    } else {
        packed.to_vec()
    };
    // The stream starts with pairs: the number of an object and its place.
    let mut head = plain.get(..first)?;
    let mut places = vec![];
    for _ in 0..count {
        let (n, rest) = take_number(head)?;
        let (place, rest) = take_number(rest)?;
        places.push((n, place));
        head = rest;
    }
    let i = places.iter().position(|p| p.0 == id)?;
    let from = first + places[i].1;
    let to = places.get(i + 1).map_or(plain.len(), |p| first + p.1);
    plain.get(from..to).map(<[u8]>::to_vec)
}

/// The words after a key in an object.
fn pdf_words(data: &[u8], object: &[u8], key: &str) -> Option<String> {
    let mut at = 0;
    let value = loop {
        at += find(&object[at..], key.as_bytes())? + key.len();
        // "/Creator" must not match "/CreatorTool".
        if !object.get(at)?.is_ascii_alphanumeric() {
            break skip_space(&object[at..]);
        }
    };
    if let Some(id) = reference(value) {
        return pdf_string(skip_space(&pdf_object(data, id)?));
    }
    pdf_string(value)
}

/// Reads "(words)" or "<hex>".
fn pdf_string(d: &[u8]) -> Option<String> {
    let mut bytes = vec![];
    if d.first()? == &b'<' {
        let hex: Vec<u8> = d[1..].iter().take_while(|b| **b != b'>').filter(|b| b.is_ascii_hexdigit()).copied().collect();
        bytes.extend(hex.chunks(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()));
    } else if d.first()? == &b'(' {
        let (mut i, mut depth) = (1, 1);
        while let Some(b) = d.get(i) {
            i += 1;
            match b {
                b'\\' => {
                    let c = *d.get(i)?;
                    i += 1;
                    match c {
                        b'n' => bytes.push(b'\n'),
                        b'r' => bytes.push(b'\r'),
                        b't' => bytes.push(b'\t'),
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut value = (c - b'0') as u32;
                            for _ in 0..2 {
                                let Some(c @ b'0'..=b'7') = d.get(i) else { break };
                                value = value * 8 + (c - b'0') as u32;
                                i += 1;
                            }
                            bytes.push(value as u8);
                        }
                        c => bytes.push(c),
                    }
                    continue;
                }
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
            bytes.push(*b);
        }
    } else {
        return None;
    }
    Some(if let Some(wide) = bytes.strip_prefix(b"\xFE\xFF") {
        String::from_utf16_lossy(&wide.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else if let Some(text) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        String::from_utf8_lossy(text).into_owned()
    } else {
        bytes.iter().map(|b| *b as char).collect()
    })
}

/// "D:20240531102030+02'00'" becomes "2024-05-31 10:20:30".
fn pdf_date(text: String) -> String {
    let digits: String = text.trim_start_matches("D:").chars().take_while(char::is_ascii_digit).collect();
    match digits.len() {
        14 => format!(
            "{}-{}-{} {}:{}:{}",
            &digits[..4], &digits[4..6], &digits[6..8], &digits[8..10], &digits[10..12], &digits[12..]
        ),
        8..14 => format!("{}-{}-{}", &digits[..4], &digits[4..6], &digits[6..8]),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exif(data: &[u8]) -> Vec<String> {
        let mut found = Found::default();
        read_exif(data, &mut found);
        found.0
    }

    fn pdf_facts(data: &[u8]) -> Vec<String> {
        let mut found = Found::default();
        pdf(data, &mut found);
        found.0
    }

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
        assert_eq!(exif(&d), ["Location: 41.5000, -2.2500", "Camera: X10"]);
        // Broken data must not panic.
        for n in 0..d.len() {
            exif(&d[..n]);
        }
    }

    #[test]
    fn reads_xmp_elements_and_attributes() {
        let xml = r#"<x:xmpmeta><rdf:Description xmp:CreatorTool="Paint &amp; Co" xmp:CreateDate="2024-05-31T10:20:30+02:00">
            <dc:creator><rdf:Seq><rdf:li>Ada</rdf:li><rdf:li>Bob</rdf:li></rdf:Seq></dc:creator><dc:title/>"#;
        let mut found = Found::default();
        read_xmp(xml, &mut found);
        assert_eq!(found.0, ["Author: Ada, Bob", "Date: 2024-05-31 10:20:30", "Program: Paint & Co"]);
    }

    #[test]
    fn reads_the_details_of_a_pdf() {
        let plain = b"%PDF-1.4\n15 0 obj <</Title(no)>> endobj\n5 0 obj\n<</Author (A\\(d\\)a \\351) /Title <FEFF00480069>\
            /CreationDate (D:20240531102030Z)>>\nendobj\ntrailer <</Root 1 0 R /Info 5 0 R>>";
        assert_eq!(pdf_facts(plain), ["Author: A(d)a \u{e9}", "Title: Hi", "Date: 2024-05-31 10:20:30"]);

        let body = b"4 0 7 12 <</Type/X>> <</Author(Ada)/CreatorTool(no)>>";
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(body, 6);
        let mut d = b"%PDF-1.5\n9 0 obj <</Type/ObjStm/N 2/First 9/Filter/FlateDecode>>stream\n".to_vec();
        d.extend(packed);
        d.extend(b"\nendstream endobj\n10 0 obj <</Type/XRef/Info 7 0 R>>stream");
        assert_eq!(pdf_facts(&d), ["Author: Ada"]);
        for n in 0..d.len() {
            pdf_facts(&d[..n]);
        }
        d.extend(b" /Encrypt 3 0 R");
        assert_eq!(pdf_facts(&d), [""; 0]);
    }

    #[test]
    fn reads_the_text_of_a_png() {
        assert_eq!(png_words(b"tEXt", b"Author\0Ada"), Some(("Author".into(), "Ada".into())));
        assert_eq!(png_words(b"iTXt", b"Title\0\0\0en\0\0Hi"), Some(("Title".into(), "Hi".into())));
        assert_eq!(png_words(b"iTXt", b"Title\0"), None);
    }

    /// Damaged files must give nothing instead of a panic.
    #[test]
    fn damaged_files_are_safe() {
        let box_ = |name: &[u8], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], name, body].concat();
        let infe = box_(b"infe", b"\x02\0\0\0\0\x01\0\0Exif\0");
        let iinf = box_(b"iinf", &[&b"\0\0\0\0\0\x01"[..], &infe].concat());
        // One item at the place 24 of the file, 10 bytes long.
        let iloc = box_(b"iloc", b"\0\0\0\0\x44\0\0\x01\0\x01\0\0\0\x01\0\0\0\x18\0\0\0\x0A");
        let meta = box_(b"meta", &[&[0; 4][..], &iinf, &iloc].concat());
        let whole = [box_(b"ftyp", b"heic\0\0\0\0"), box_(b"mdat", b"\0\0\0\0II*\0\x08\0"), meta].concat();
        let path = std::env::temp_dir().join(format!("morphite-test-{}.heic", std::process::id()));
        for n in 0..whole.len() {
            std::fs::write(&path, &whole[..n]).unwrap();
            let file = File::open(&path).unwrap();
            for name in ["heic", "raw", "png", "docx", "pdf"] {
                read(&path, crate::formats::by_name(if name == "raw" { "cr3" } else { name }).unwrap(), None);
            }
            heif_item(&file, b"Exif");
        }
        std::fs::write(&path, &whole).unwrap();
        assert!(heif_exif(&path).is_some_and(|b| b.len() == 6));
        std::fs::remove_file(path).unwrap();
    }
}
