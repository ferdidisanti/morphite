//! Makes a JPG smaller without changing a pixel, like `jpegtran -optimize`.
//! It drops data that the picture does not need and writes the same values as a progressive file.

use crate::jpeg::{Block, write_blocks, write_rows};
use crate::jpegread::{Coded, Decoder};
use rayon::prelude::*;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Returns the smaller file, or nothing if the file uses a kind of JPG that this code does not read.
/// `strip` drops Exif, XMP, IPTC and comments. The turn of the picture stays in any case.
pub fn optimize(data: &[u8], strip: bool) -> Option<Vec<u8>> {
    // A progressive file may already be as small as it gets, or have a form that is too rare to read.
    let kept = pack(data, strip, true, None);
    let new = pack(data, strip, false, None);
    kept.into_iter().chain(new).min_by_key(Vec::len)
}

/// The same without the finest details. A lower quality leaves out more of them, and quality 100 keeps every pixel.
/// The values that stay do not change, so a file that was already made small still gets smaller. A new encoding would
/// only round its values again.
pub fn thin(data: &[u8], strip: bool, quality: u32) -> Option<Vec<u8>> {
    let low = (100 - quality.clamp(10, 100)) as f32 / 90.0;
    // Up to this size, a value goes away. The eye misses the last ones of a block least.
    let least: Block = std::array::from_fn(|k| (low.powf(1.7) * (12.0 * k as f32 / 63.0 + 0.5) + 0.5) as i16);
    if least[63] == 0 { optimize(data, strip) } else { pack(data, strip, false, Some(&least)) }
}

fn leave_out(blocks: &mut [Block], least: &Block) {
    for block in blocks {
        for (v, least) in block.iter_mut().zip(least).skip(1) {
            *v = if v.unsigned_abs() <= *least as u16 { 0 } else { *v };
        }
    }
}

/// With `stay`, the scans of a progressive file stay as they are, and all other files are left alone.
fn pack(data: &[u8], strip: bool, stay: bool, least: Option<&Block>) -> Option<Vec<u8>> {
    if data.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut out = Vec::with_capacity(data.len());
    out.extend([0xFF, 0xD8]);
    let mut at = 2;
    let mut frame: Option<Frame> = None;
    let mut tables: [[Option<Arc<Decoder>>; 4]; 2] = Default::default();
    // Tables before the frame header wait until it says whether the old tables stay.
    let mut early: Vec<&[u8]> = vec![];
    let mut progressive = false;
    let mut interval = 0usize;
    // The lowest bit that is known of each value of a progressive file.
    let mut known: Vec<[u8; 64]> = vec![];
    let mut blocks: Vec<Vec<Block>> = vec![];
    let mut scans: Vec<Coded> = vec![];
    loop {
        if *data.get(at)? != 0xFF {
            return None;
        }
        while *data.get(at)? == 0xFF {
            at += 1;
        }
        let marker = *data.get(at)?;
        at += 1;
        match marker {
            0xD9 if stay => {
                out.extend([0xFF, 0xD9]);
                return Some(out);
            }
            0xD9 if !progressive => return write(out, &frame?, &scans, least),
            0xD9 => {
                // Every part of the picture must have come.
                blocks.iter().all(|b| !b.is_empty()).then_some(())?;
                known.as_flattened().iter().all(|k| *k == 0).then_some(())?;
                if let Some(least) = least {
                    blocks.par_iter_mut().for_each(|b| b.par_chunks_mut(1 << 12).for_each(|b| leave_out(b, least)));
                }
                write_blocks(&mut out, &frame?.components.iter().map(|c| c.id).zip(blocks).collect::<Vec<_>>());
                return Some(out);
            }
            0x01 | 0xD0..=0xD8 => return None,
            _ => {}
        }
        let len = u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]) as usize;
        let segment = data.get(at - 2..at + len)?;
        let body = segment.get(4..)?;
        at += len;
        match marker {
            0xC0 | 0xC1 if stay => return None,
            0xC0..=0xC2 if !stay => {
                progressive = marker == 0xC2;
                // More than 8 bits per value are very rare.
                (frame.is_none() && *body.first()? == 8).then_some(())?;
                let new = Frame::parse(body)?;
                blocks.resize(new.components.len(), vec![]);
                known.resize(new.components.len(), [NONE; 64]);
                frame = Some(new);
                out.extend([0xFF, 0xC2]);
                out.extend(&segment[2..]);
            }
            0xC2 => {
                early.drain(..).for_each(|s| out.extend(s));
                out.extend(segment);
            }
            // Lossless, hierarchical and arithmetic files.
            0xC3 | 0xC5..=0xC7 | 0xC8..=0xCB | 0xCD..=0xCF => return None,
            0xC4 => {
                read_tables(body, &mut tables)?;
                match (&frame, stay) {
                    (None, false) => early.push(segment),
                    (_, true) => out.extend(segment),
                    _ => {}
                }
            }
            0xDD => {
                interval = u16::from_be_bytes([*body.first()?, *body.get(1)?]) as usize;
                if stay {
                    out.extend(segment);
                }
            }
            0xDA => {
                let end = scan_end(data, at)?;
                if stay {
                    out.extend(segment);
                    out.extend(&data[at..end]);
                } else if progressive {
                    let frame = frame.as_ref()?;
                    let scan = Scan::parts(body, frame)?;
                    read_step(&data[at..end], frame, &scan, body.get(body.len().checked_sub(3)?..)?, interval, &tables, &mut blocks, &mut known)?;
                } else {
                    let frame = frame.as_ref()?;
                    scans.push(read(&data[at..end], frame, &Scan::parse(body, frame)?, interval, &tables)?);
                }
                at = end;
            }
            // Another size of the steps in the middle of the picture. It is very rare.
            0xDB if !scans.is_empty() || blocks.iter().any(|b| !b.is_empty()) => return None,
            // DNL gives the height after the picture. It is very rare.
            0xDC => return None,
            0xE0..=0xEF | 0xFE => {
                if let Some(kept) = keep(marker, body, strip) {
                    out.extend(kept);
                }
            }
            _ => out.extend(segment),
        }
    }
}

/// The coded values of a picture, before they become pixels.
pub struct Values {
    pub frame: Frame,
    /// True if the parts are red, green and blue.
    pub rgb: bool,
    /// The step of each value, for each part of the picture.
    pub steps: Vec<[u16; 64]>,
    scans: Vec<Coded>,
}

impl Values {
    /// Adds the blocks of some rows of the largest blocks to each part.
    pub fn fill(&self, rows: Range<usize>, out: &mut [Vec<Block>]) -> Option<()> {
        self.scans.iter().try_for_each(|s| s.fill(rows.clone(), out))
    }
}

/// Reads a file up to its values, if it is not progressive.
pub fn values(data: &[u8]) -> Option<Values> {
    (data.get(..2)? == [0xFF, 0xD8]).then_some(())?;
    let mut at = 2;
    let mut frame: Option<Frame> = None;
    let mut tables: [[Option<Arc<Decoder>>; 4]; 2] = Default::default();
    let mut steps = [None; 4];
    let (mut jfif, mut adobe) = (false, None);
    let (mut interval, mut scans) = (0, vec![]);
    loop {
        (*data.get(at)? == 0xFF).then_some(())?;
        while *data.get(at)? == 0xFF {
            at += 1;
        }
        let marker = data[at];
        at += 1;
        if marker == 0xD9 {
            break;
        }
        let len = u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]) as usize;
        let mut body = data.get(at + 2..at + len)?;
        at += len;
        match marker {
            0xC0 | 0xC1 => {
                (frame.is_none() && *body.first()? == 8).then_some(())?;
                frame = Some(Frame::parse(body)?);
            }
            0xC4 => read_tables(body, &mut tables)?,
            // Another size of the steps in the middle of the picture is very rare.
            0xDB => while let Some((slot, rest)) = body.split_first() {
                scans.is_empty().then_some(())?;
                let wide = (slot >> 4) as usize + 1;
                let (own, rest) = rest.split_at_checked(64 * wide)?;
                let step = |k: usize| own[k * wide..(k + 1) * wide].iter().fold(0, |v, b| v << 8 | *b as u16);
                *steps.get_mut(*slot as usize & 15).filter(|_| wide <= 2)? = Some(std::array::from_fn(step));
                body = rest;
            },
            0xDD => interval = u16::from_be_bytes([*body.first()?, *body.get(1)?]) as usize,
            0xDA => {
                let (end, frame) = (scan_end(data, at)?, frame.as_ref()?);
                scans.push(read(&data[at..end], frame, &Scan::parse(body, frame)?, interval, &tables)?);
                at = end;
            }
            0xE0 => jfif |= body.starts_with(b"JFIF\0"),
            0xEE if body.starts_with(b"Adobe") => adobe = body.get(11).copied(),
            // Progressive, lossless, hierarchical and arithmetic files, and a height that comes after the picture.
            0x01 | 0xC2..=0xCF | 0xD0..=0xD8 | 0xDC => return None,
            _ => {}
        }
    }
    let frame = frame?;
    whole(&frame, &scans).then_some(())?;
    let ids: Vec<u8> = frame.components.iter().map(|c| c.id).collect();
    let rgb = !jfif && (adobe == Some(0) || adobe.is_none() && ids == *b"RGB");
    let steps = frame.components.iter().map(|c| *steps.get(c.steps)?).collect::<Option<_>>()?;
    Some(Values { frame, rgb, steps, scans })
}

/// The part of a block of extra data that stays, with its marker. Thumbnails and data of other programs go.
fn keep(marker: u8, body: &[u8], strip: bool) -> Option<Vec<u8>> {
    let whole = || {
        let mut v = vec![0xFF, marker];
        v.extend(((body.len() + 2) as u16).to_be_bytes());
        v.extend(body);
        v
    };
    let starts = |tag: &[u8]| body.starts_with(tag);
    match marker {
        0xE0 if starts(b"JFIF\0") => Some(whole()),
        0xE1 if starts(b"Exif\0\0") && !strip => Some(whole()),
        0xE1 if starts(b"Exif\0\0") => {
            let turn = image::metadata::Orientation::from_exif_chunk(&body[6..])?.to_exif();
            (turn > 1).then(|| turn_only(turn))
        }
        0xE1 if starts(b"http://ns.adobe.com/") && !strip => Some(whole()),
        0xE2 if starts(b"ICC_PROFILE\0") => Some(whole()),
        0xED | 0xFE if !strip => Some(whole()),
        // Without this block CMYK and some RGB files show wrong colors.
        0xEE if starts(b"Adobe") => Some(whole()),
        _ => None,
    }
}

/// An Exif block that holds nothing but the turn of the picture.
fn turn_only(turn: u8) -> Vec<u8> {
    let mut tiff = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01".to_vec();
    tiff.extend([0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, turn, 0, 0]);
    tiff.extend([0, 0, 0, 0]);
    let mut v = vec![0xFF, 0xE1];
    v.extend(((tiff.len() + 2) as u16).to_be_bytes());
    v.extend(tiff);
    v
}

/// The place of the next marker after the coded data of a scan. Restart markers belong to the data.
fn scan_end(data: &[u8], mut at: usize) -> Option<usize> {
    loop {
        if *data.get(at)? == 0xFF {
            match *data.get(at + 1)? {
                0x00 | 0xD0..=0xD7 | 0xFF => {}
                _ => return Some(at),
            }
        }
        at += 1;
    }
}

pub struct Component {
    id: u8,
    pub h: usize,
    pub v: usize,
    /// The number of its table of steps.
    steps: usize,
}

pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub components: Vec<Component>,
}

impl Frame {
    fn parse(b: &[u8]) -> Option<Frame> {
        let height = u16::from_be_bytes([*b.get(1)?, *b.get(2)?]) as usize;
        let width = u16::from_be_bytes([*b.get(3)?, *b.get(4)?]) as usize;
        let count = *b.get(5)? as usize;
        let components = (0..count)
            .map(|i| {
                let c = b.get(6 + i * 3..9 + i * 3)?;
                let (h, v) = ((c[1] >> 4) as usize, (c[1] & 15) as usize);
                (1..=4).contains(&h).then_some(())?;
                (1..=4).contains(&v).then_some(())?;
                // The blocks of a single part are always in plain rows.
                let (h, v) = if count == 1 { (1, 1) } else { (h, v) };
                Some(Component { id: c[0], h, v, steps: c[2] as usize })
            })
            .collect::<Option<Vec<_>>>()?;
        (width > 0 && height > 0 && !components.is_empty()).then_some(Frame { width, height, components })
    }

    fn largest(&self) -> (usize, usize) {
        let h = self.components.iter().map(|c| c.h).max().unwrap_or(1);
        let v = self.components.iter().map(|c| c.v).max().unwrap_or(1);
        (h, v)
    }

    /// The number of the largest units along a row and down.
    fn units(&self) -> (usize, usize) {
        let (h, v) = self.largest();
        (self.width.div_ceil(8 * h), self.height.div_ceil(8 * v))
    }
}

/// One component of a scan: its place in the frame and its DC and AC tables.
struct Part {
    index: usize,
    dc: usize,
    ac: usize,
}

struct Scan {
    parts: Vec<Part>,
}

impl Scan {
    fn parse(b: &[u8], frame: &Frame) -> Option<Scan> {
        // A sequential scan covers all 64 values of each block at once.
        b.ends_with(&[0, 63, 0]).then(|| Scan::parts(b, frame))?
    }

    fn parts(b: &[u8], frame: &Frame) -> Option<Scan> {
        let count = *b.first()? as usize;
        let parts = (0..count)
            .map(|i| {
                let p = b.get(1 + i * 2..3 + i * 2)?;
                let index = frame.components.iter().position(|c| c.id == p[0])?;
                let (dc, ac) = ((p[1] >> 4) as usize, (p[1] & 15) as usize);
                (dc < 4 && ac < 4).then_some(Part { index, dc, ac })
            })
            .collect::<Option<Vec<_>>>()?;
        (b.len() == 4 + count * 2 && !parts.is_empty()).then_some(Scan { parts })
    }
}

fn read_tables(mut b: &[u8], tables: &mut [[Option<Arc<Decoder>>; 4]; 2]) -> Option<()> {
    while !b.is_empty() {
        let (class, slot) = ((b[0] >> 4) as usize, (b[0] & 15) as usize);
        let counts = b.get(1..17)?;
        let total: usize = counts.iter().map(|c| *c as usize).sum();
        let values = b.get(17..17 + total)?;
        *tables.get_mut(class)?.get_mut(slot)? = Some(Arc::new(Decoder::new(counts, values)?));
        b = &b[17 + total..];
    }
    Some(())
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    /// The next bits, from the top. Only `left` of them are real, and zeros follow.
    word: u64,
    left: u32,
}

impl Reader<'_> {
    fn code(&mut self, table: &Decoder) -> Option<u8> {
        self.fill();
        let (value, length) = table.find((self.word >> 48) as u32);
        self.skip(length as u32)?;
        (length > 0).then_some(value)
    }

    /// Gets at least 32 bits if there are so many before the next marker.
    fn fill(&mut self) {
        if self.left >= 32 {
            return;
        }
        while self.left <= 56 {
            let Some(b) = self.data.get(self.at) else { return };
            if *b == 0xFF {
                if self.data.get(self.at + 1) != Some(&0) {
                    return;
                }
                self.at += 1;
            }
            self.at += 1;
            self.word |= (*b as u64) << (56 - self.left);
            self.left += 8;
        }
    }

    /// A marker or the end in the middle of a code means that the file is damaged.
    fn skip(&mut self, n: u32) -> Option<()> {
        self.left = self.left.checked_sub(n)?;
        self.word <<= n;
        Some(())
    }

    fn bits(&mut self, n: u8) -> Option<u32> {
        // A code has at most 16 bits, so 16 of the 32 are still there.
        let v = (self.word >> 32) as u32 as u64;
        self.skip(n as u32)?;
        Some((v << n >> 32) as u32)
    }

    /// The next bit, also after many others without a code between them.
    fn bit(&mut self) -> Option<u32> {
        self.fill();
        self.bits(1)
    }

    /// Skips the rest of the byte and a restart marker.
    fn restart(&mut self) -> Option<()> {
        // Whole bytes before the marker would be data that nobody read.
        (self.left < 8).then_some(())?;
        (self.word, self.left) = (0, 0);
        while *self.data.get(self.at)? == 0xFF && *self.data.get(self.at + 1)? == 0xFF {
            self.at += 1;
        }
        (*self.data.get(self.at)? == 0xFF && (0xD0..=0xD7).contains(self.data.get(self.at + 1)?)).then_some(())?;
        self.at += 2;
        Some(())
    }
}

/// The size of a part of the picture, in blocks.
fn blocks_of(c: &Component, frame: &Frame) -> (usize, usize) {
    let (hmax, vmax) = frame.largest();
    ((frame.width * c.h).div_ceil(hmax).div_ceil(8), (frame.height * c.v).div_ceil(vmax).div_ceil(8))
}

/// Reads a scan that holds all values of its parts.
fn read(data: &[u8], frame: &Frame, scan: &Scan, interval: usize, tables: &[[Option<Arc<Decoder>>; 4]; 2]) -> Option<Coded> {
    let units = frame.units();
    let alone = scan.parts.len() == 1;
    let mut parts = vec![];
    for p in &scan.parts {
        let c = &frame.components[p.index];
        let size = blocks_of(c, frame);
        // A damaged header can ask for much more than the file holds.
        (size.0 * size.1 <= data.len() * 8).then_some(())?;
        let share = if alone { (1, 1) } else { (c.h, c.v) };
        parts.push(crate::jpegread::Part { index: p.index, dc: tables[0][p.dc].clone()?, ac: tables[1][p.ac].clone()?, share, size });
    }
    let own = if alone { parts[0].size } else { units };
    let rows = if alone { frame.components[scan.parts[0].index].v } else { 1 };
    Coded::new(data, parts, own, rows, interval)
}

/// True if every part of the picture comes once.
fn whole(frame: &Frame, scans: &[Coded]) -> bool {
    (0..frame.components.len()).all(|i| scans.iter().flat_map(|s| &s.parts).filter(|p| p.index == i).count() == 1)
}

/// Writes the values of these scans as a progressive file.
fn write(mut out: Vec<u8>, frame: &Frame, scans: &[Coded], least: Option<&Block>) -> Option<Vec<u8>> {
    whole(frame, scans).then_some(())?;
    let parts: Vec<_> = frame.components.iter().map(|c| (c.id, blocks_of(c, frame))).map(|(id, size)| (id, size.0 * size.1)).collect();
    let damaged = AtomicBool::new(false);
    write_rows(&mut out, &parts, frame.units().1, |rows, out| {
        let old: Vec<usize> = out.iter().map(Vec::len).collect();
        if scans.iter().any(|s| s.fill(rows.clone(), out).is_none()) {
            damaged.store(true, Ordering::Relaxed);
        }
        if let Some(least) = least {
            out.iter_mut().zip(old).for_each(|(blocks, old)| leave_out(&mut blocks[old..], least));
        }
    });
    (!damaged.into_inner()).then_some(out)
}

/// No bit of a value is known yet.
const NONE: u8 = 255;

/// Reads one scan of a progressive file: some values of each block, or one more bit of them.
#[allow(clippy::too_many_arguments)]
fn read_step(data: &[u8], frame: &Frame, scan: &Scan, range: &[u8], interval: usize, tables: &[[Option<Arc<Decoder>>; 4]; 2], out: &mut [Vec<Block>], known: &mut [[u8; 64]]) -> Option<()> {
    let (first, last, high, low) = (range[0] as usize, range[1] as usize, range[2] >> 4, range[2] & 15);
    let alone = scan.parts.len() == 1;
    (first <= last && last < 64 && low < 14 && if first == 0 { last == 0 } else { alone }).then_some(())?;
    let mut units = frame.units();
    let mut parts = vec![];
    for p in &scan.parts {
        let c = &frame.components[p.index];
        let size = blocks_of(c, frame);
        // Each scan has to go on where the one before it stopped.
        for k in &mut known[p.index][first..=last] {
            (*k == if high == 0 { NONE } else { high } && (high == 0 || low + 1 == high)).then_some(())?;
            *k = low;
        }
        // Even a scan without any value has some bytes for each long run of empty blocks.
        (size.0 * size.1 <= (data.len() + 1) << 15).then_some(())?;
        out[p.index].resize(size.0 * size.1, [0; 64]);
        if alone {
            units = size;
        }
        parts.push((p, if alone { (1, 1) } else { (c.h, c.v) }, size, 0i32));
    }
    let mut bits = Reader { data, at: 0, word: 0, left: 0 };
    let value = |extra: u32, size: u8| if size > 0 && extra >> (size - 1) == 0 { extra as i32 - (1 << size) + 1 } else { extra as i32 };
    // The number of blocks that follow without a new value.
    let mut empty = 0u32;
    for unit in 0..units.0 * units.1 {
        if interval > 0 && unit > 0 && unit % interval == 0 {
            bits.restart()?;
            parts.iter_mut().for_each(|p| p.3 = 0);
            empty = 0;
        }
        for (part, (h, v), size, before) in &mut parts {
            for i in 0..*h * *v {
                let (x, y) = (unit % units.0 * *h + i % *h, unit / units.0 * *v + i / *h);
                let mut outside = [0; 64];
                let inside = x < size.0 && y < size.1;
                let block = if inside { &mut out[part.index][y * size.0 + x] } else { &mut outside };
                if first == 0 {
                    if high > 0 {
                        block[0] |= (bits.bit()? as i16) << low;
                        continue;
                    }
                    let length = bits.code(tables[0][part.dc].as_ref()?)?;
                    (length <= 11).then_some(())?;
                    *before += value(bits.bits(length)?, length);
                    (before.abs() << low < 1 << 14).then_some(())?;
                    block[0] = (*before << low) as i16;
                    continue;
                }
                let table = tables[1][part.ac].as_ref()?;
                let mut k = first;
                // One more bit for a value that is not 0.
                let refine = |v: &mut i16, bits: &mut Reader| -> Option<()> {
                    if bits.bit()? == 1 && *v & (1 << low) == 0 {
                        *v += if *v < 0 { -1 } else { 1 } << low;
                    }
                    Some(())
                };
                while empty == 0 && k <= last {
                    let symbol = bits.code(table)?;
                    let (mut run, length) = (symbol >> 4, symbol & 15);
                    if length == 0 && run < 15 {
                        empty = (1 << run) + bits.bits(run)?;
                        break;
                    }
                    if high == 0 {
                        k += run as usize;
                        (k <= last && length <= 10).then_some(())?;
                        block[k] = (value(bits.bits(length)?, length) << low).try_into().ok()?;
                        k += 1;
                        continue;
                    }
                    (length < 2).then_some(())?;
                    let new = if length == 0 { 0 } else if bits.bit()? == 1 { 1 << low } else { -1 << low };
                    // The run counts only the values that are still 0.
                    loop {
                        let v = block.get_mut(k).filter(|_| k <= last)?;
                        k += 1;
                        if *v != 0 {
                            refine(v, &mut bits)?;
                        } else if run == 0 {
                            *v = new;
                            break;
                        } else {
                            run -= 1;
                        }
                    }
                }
                if empty > 0 {
                    empty -= 1;
                    if high > 0 {
                        for v in block[k..=last].iter_mut().filter(|v| **v != 0) {
                            refine(v, &mut bits)?;
                        }
                    }
                }
            }
        }
    }
    Some(())
}

/// The shortest Huffman table for these counts, as JPG stores it: the number of codes of each length, then the values.
/// Follows section K.2 of the JPG standard. No code is longer than 16 bits, and no code is all ones.
pub fn best_table(count: &[u64; 256]) -> ([u8; 16], Vec<u8>) {
    let mut freq = [0u64; 257];
    freq[..256].copy_from_slice(count);
    // One extra symbol keeps every real code from being all ones.
    freq[256] = 1;
    let mut size = [0usize; 257];
    let mut other = [usize::MAX; 257];
    loop {
        let mut c1 = usize::MAX;
        let mut c2 = usize::MAX;
        for i in 0..257 {
            if freq[i] == 0 {
                continue;
            }
            if c1 == usize::MAX || freq[i] <= freq[c1] {
                c2 = c1;
                c1 = i;
            } else if c2 == usize::MAX || freq[i] <= freq[c2] {
                c2 = i;
            }
        }
        if c2 == usize::MAX {
            break;
        }
        // The two rarest symbols join. Every symbol in both groups gets one bit longer.
        freq[c1] += freq[c2];
        freq[c2] = 0;
        size[c1] += 1;
        let mut i = c1;
        while other[i] != usize::MAX {
            i = other[i];
            size[i] += 1;
        }
        other[i] = c2;
        size[c2] += 1;
        let mut j = c2;
        while other[j] != usize::MAX {
            j = other[j];
            size[j] += 1;
        }
    }
    let mut bits = [0usize; 64];
    for s in size.iter().filter(|s| **s > 0) {
        bits[*s] += 1;
    }
    // Codes longer than 16 bits move up. Two of them become one code of the next shorter length.
    for i in (17..64).rev() {
        while bits[i] > 0 {
            let mut j = i - 2;
            while bits[j] == 0 {
                j -= 1;
            }
            bits[i] -= 2;
            bits[i - 1] += 1;
            bits[j + 1] += 2;
            bits[j] -= 1;
        }
    }
    // The extra symbol had the longest code. It goes away.
    let mut i = 16;
    while bits[i] == 0 {
        i -= 1;
    }
    bits[i] -= 1;
    let mut lengths = [0u8; 16];
    for (l, b) in lengths.iter_mut().zip(&bits[1..17]) {
        *l = *b as u8;
    }
    let mut values = vec![];
    for len in 1..64 {
        values.extend((0..256).filter(|s| size[*s] == len).map(|s| s as u8));
    }
    values.truncate(lengths.iter().map(|l| *l as usize).sum());
    (lengths, values)
}

/// The code and its length for each symbol.
pub fn code_list(lengths: &[u8; 16], values: &[u8]) -> [(u32, u8); 256] {
    let mut list = [(0u32, 0u8); 256];
    let (mut code, mut k) = (0u32, 0usize);
    for len in 1..=16u8 {
        for _ in 0..lengths[len as usize - 1] {
            list[values[k] as usize] = (code, len);
            code += 1;
            k += 1;
        }
        code <<= 1;
    }
    list
}

pub struct Writer<'a> {
    out: &'a mut Vec<u8>,
    acc: u64,
    n: u32,
}

impl<'a> Writer<'a> {
    pub fn new(out: &'a mut Vec<u8>) -> Self {
        Writer { out, acc: 0, n: 0 }
    }

    /// Adds at most 32 bits.
    #[inline(always)]
    pub fn put(&mut self, code: u32, len: u32) {
        self.acc = self.acc << len | code as u64;
        self.n += len;
        if self.n >= 32 {
            self.n -= 32;
            self.add((self.acc >> self.n) as u32);
        }
    }

    fn add(&mut self, word: u32) {
        // Most groups of 4 bytes have no 0xFF, which needs a 0 after it.
        if word & !word.wrapping_add(0x0101_0101) & 0x8080_8080 == 0 {
            return self.out.extend(word.to_be_bytes());
        }
        for b in word.to_be_bytes() {
            self.out.push(b);
            if b == 0xFF {
                self.out.push(0);
            }
        }
    }

    /// Writes all whole bytes, and gives the bits that are left at the top of a byte.
    pub fn rest(self) -> u8 {
        let mut n = self.n;
        while n >= 8 {
            n -= 8;
            let b = (self.acc >> n) as u8;
            self.out.push(b);
            if b == 0xFF {
                self.out.push(0);
            }
        }
        (self.acc << (8 - n)) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

    fn picture(w: u16, h: u16) -> Vec<u8> {
        let mut px = vec![];
        for y in 0..h as u32 {
            for x in 0..w as u32 {
                let n = (x * 7 + y * 13) ^ (x * y);
                px.extend([(x * 3) as u8, (y * 5) as u8, n as u8]);
            }
        }
        px
    }

    fn jpeg(w: u16, h: u16, progressive: bool, sampling: SamplingFactor, restart: u16) -> Vec<u8> {
        let mut out = vec![];
        let mut e = Encoder::new(&mut out, 85);
        e.set_progressive(progressive);
        e.set_sampling_factor(sampling);
        e.set_restart_interval(restart);
        e.add_app_segment(12, b"Ducky junk".to_vec()).unwrap();
        e.add_app_segment(1, b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta/>".to_vec()).unwrap();
        e.add_app_segment(1, [b"Exif\0\0".as_slice(), b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0"].concat()).unwrap();
        e.encode(&picture(w, h), w, h, ColorType::Rgb).unwrap();
        out
    }

    fn pixels(data: &[u8]) -> Vec<u8> {
        image::load_from_memory(data).unwrap().into_rgb8().into_raw()
    }

    #[test]
    fn every_pixel_stays() {
        for (w, h, sampling, restart) in [
            (203, 117, SamplingFactor::F_2_2, 0),
            (64, 64, SamplingFactor::F_1_1, 3),
            (99, 31, SamplingFactor::F_2_1, 7),
        ] {
            let before = jpeg(w, h, false, sampling, restart);
            let after = optimize(&before, false).unwrap();
            assert!(after.len() < before.len(), "{} {}", after.len(), before.len());
            assert_eq!(pixels(&after), pixels(&before), "{w} x {h}");
        }
    }

    #[test]
    fn progressive_files_keep_their_pixels() {
        for (w, h, sampling, restart) in [(80, 60, SamplingFactor::F_2_2, 0), (203, 117, SamplingFactor::F_2_1, 5), (9, 300, SamplingFactor::F_1_1, 0)] {
            let before = jpeg(w, h, true, sampling, restart);
            let kept = pack(&before, false, true, None).unwrap();
            let after = pack(&before, false, false, None).unwrap();
            assert!(after.len() < kept.len() && kept.len() < before.len(), "{} {}", after.len(), kept.len());
            assert_eq!(pixels(&after), pixels(&before));
            // The own files, which also add bits one by one, read the same again.
            assert!(pack(&after, false, false, None).unwrap() == after);
        }
    }

    #[test]
    fn a_lower_quality_is_always_smaller() {
        for progressive in [false, true] {
            let before = jpeg(203, 117, progressive, SamplingFactor::F_2_2, 0);
            assert_eq!(pixels(&thin(&before, false, 100).unwrap()), pixels(&before));
            let sizes = [100, 80, 60, 40, 10].map(|q| thin(&before, false, q).unwrap().len());
            assert!(sizes.windows(2).all(|s| s[1] < s[0]), "{sizes:?}");
        }
    }

    #[test]
    fn stripping_keeps_the_turn() {
        let before = jpeg(40, 30, false, SamplingFactor::F_2_2, 0);
        let kept = optimize(&before, false).unwrap();
        let stripped = optimize(&before, true).unwrap();
        let has = |data: &[u8], tag: &[u8]| data.windows(tag.len()).any(|w| w == tag);
        assert!(has(&kept, b"xmpmeta") && !has(&stripped, b"xmpmeta"));
        assert!(!has(&kept, b"Ducky") && !has(&stripped, b"Ducky"));
        let exif = stripped.windows(6).position(|w| w == b"Exif\0\0").unwrap();
        let turn = image::metadata::Orientation::from_exif_chunk(&stripped[exif + 6..]).unwrap();
        assert_eq!(turn.to_exif(), 6);
    }

    #[test]
    fn damaged_files_are_left_alone() {
        let mut data = jpeg(64, 64, false, SamplingFactor::F_2_2, 0);
        let len = data.len();
        data.truncate(len / 2);
        assert!(optimize(&data, false).is_none());
        assert!(optimize(b"not a picture", false).is_none());
    }
}
