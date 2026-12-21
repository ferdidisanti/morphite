//! Makes a JPG smaller without changing a pixel, like `jpegtran -optimize`.
//! It drops data that the picture does not need and writes Huffman tables made for this file.

/// Returns the smaller file, or nothing if the file uses a kind of JPG that this code does not read.
/// `strip` drops Exif, XMP, IPTC and comments. The turn of the picture stays in any case.
pub fn optimize(data: &[u8], strip: bool) -> Option<Vec<u8>> {
    if data.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut out = Vec::with_capacity(data.len());
    out.extend([0xFF, 0xD8]);
    let mut at = 2;
    let mut frame: Option<Frame> = None;
    let mut tables: [[Option<Decoder>; 4]; 2] = Default::default();
    // Tables before the frame header wait until it says whether the old tables stay.
    let mut early: Vec<&[u8]> = vec![];
    let mut progressive = false;
    let mut interval = 0usize;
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
            0xD9 => {
                out.extend([0xFF, 0xD9]);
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
            0xC0 | 0xC1 => {
                frame = Some(Frame::parse(body)?);
                out.extend(segment);
            }
            0xC2 => {
                progressive = true;
                early.drain(..).for_each(|s| out.extend(s));
                out.extend(segment);
            }
            // Lossless, hierarchical and arithmetic files.
            0xC3 | 0xC5..=0xC7 | 0xC8..=0xCB | 0xCD..=0xCF => return None,
            0xC4 => {
                read_tables(body, &mut tables)?;
                match (&frame, progressive) {
                    (None, false) => early.push(segment),
                    (_, true) => out.extend(segment),
                    _ => {}
                }
            }
            0xDD => {
                interval = u16::from_be_bytes([*body.first()?, *body.get(1)?]) as usize;
                out.extend(segment);
            }
            0xDA => {
                let end = scan_end(data, at)?;
                if progressive {
                    out.extend(segment);
                    out.extend(&data[at..end]);
                } else {
                    let frame = frame.as_ref()?;
                    let scan = Scan::parse(body, frame)?;
                    rewrite(&data[at..end], frame, &scan, interval, &tables, segment, &mut out)?;
                }
                at = end;
            }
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

/// Guesses the quality that made a JPG, from 1 to 100. It compares the first table of steps with the table of the JPG standard.
pub fn quality(data: &[u8]) -> Option<u32> {
    const STANDARD: [u32; 64] = [
        16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80,
        62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95,
        98, 112, 100, 103, 99,
    ];
    let mut at = 2;
    while *data.get(at)? == 0xFF {
        let marker = *data.get(at + 1)?;
        let len = u16::from_be_bytes([*data.get(at + 2)?, *data.get(at + 3)?]) as usize;
        if marker == 0xDB {
            let body = data.get(at + 4..at + 2 + len)?;
            let wide = body.first()? >> 4 == 1;
            let steps: u32 = if wide {
                body.get(1..129)?.chunks(2).map(|b| u16::from_be_bytes([b[0], b[1]]) as u32).sum()
            } else {
                body.get(1..65)?.iter().map(|b| *b as u32).sum()
            };
            // libjpeg multiplies the standard table by this scale, in percent.
            let scale = steps as f64 * 100.0 / STANDARD.iter().sum::<u32>() as f64;
            let q = if scale <= 100.0 { (200.0 - scale) / 2.0 } else { 5000.0 / scale };
            return Some((q.round() as u32).clamp(1, 100));
        }
        if marker == 0xDA {
            return None;
        }
        at += 2 + len;
    }
    None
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

struct Component {
    id: u8,
    h: usize,
    v: usize,
}

struct Frame {
    width: usize,
    height: usize,
    components: Vec<Component>,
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
                Some(Component { id: c[0], h, v })
            })
            .collect::<Option<Vec<_>>>()?;
        (width > 0 && height > 0 && !components.is_empty()).then_some(Frame { width, height, components })
    }

    fn largest(&self) -> (usize, usize) {
        let h = self.components.iter().map(|c| c.h).max().unwrap_or(1);
        let v = self.components.iter().map(|c| c.v).max().unwrap_or(1);
        (h, v)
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
        let count = *b.first()? as usize;
        let parts = (0..count)
            .map(|i| {
                let p = b.get(1 + i * 2..3 + i * 2)?;
                let index = frame.components.iter().position(|c| c.id == p[0])?;
                let (dc, ac) = ((p[1] >> 4) as usize, (p[1] & 15) as usize);
                (dc < 4 && ac < 4).then_some(Part { index, dc, ac })
            })
            .collect::<Option<Vec<_>>>()?;
        // A sequential scan covers all 64 values of each block at once.
        (b.get(1 + count * 2..4 + count * 2)? == [0, 63, 0] && !parts.is_empty()).then_some(Scan { parts })
    }

    /// The blocks of one unit as (DC table, AC table), and the number of units.
    fn layout(&self, frame: &Frame) -> (Vec<(usize, usize)>, usize) {
        let (hmax, vmax) = frame.largest();
        if let [p] = self.parts.as_slice() {
            let c = &frame.components[p.index];
            let w = (frame.width * c.h).div_ceil(hmax).div_ceil(8);
            let h = (frame.height * c.v).div_ceil(vmax).div_ceil(8);
            return (vec![(p.dc, p.ac)], w * h);
        }
        let units = frame.width.div_ceil(8 * hmax) * frame.height.div_ceil(8 * vmax);
        let mut blocks = vec![];
        for p in &self.parts {
            let c = &frame.components[p.index];
            blocks.extend(std::iter::repeat_n((p.dc, p.ac), c.h * c.v));
        }
        (blocks, units)
    }
}

/// Reads codes of a Huffman table.
#[derive(Clone)]
struct Decoder {
    /// The largest code of each length, or -1.
    max: [i32; 17],
    /// The place in `values` of the first code of each length, minus that code.
    offset: [i32; 17],
    values: Vec<u8>,
}

impl Decoder {
    fn new(counts: &[u8], values: Vec<u8>) -> Decoder {
        let (mut max, mut offset) = ([-1; 17], [0; 17]);
        let (mut code, mut k) = (0i32, 0i32);
        for len in 1..=16 {
            let n = counts[len - 1] as i32;
            offset[len] = k - code;
            if n > 0 {
                code += n;
                k += n;
                max[len] = code - 1;
            }
            code <<= 1;
        }
        Decoder { max, offset, values }
    }

    fn read(&self, bits: &mut Reader) -> Option<u8> {
        let mut code = 0i32;
        for len in 1..=16 {
            code = code << 1 | bits.bit()? as i32;
            if code <= self.max[len] {
                return self.values.get((code + self.offset[len]) as usize).copied();
            }
        }
        None
    }
}

fn read_tables(mut b: &[u8], tables: &mut [[Option<Decoder>; 4]; 2]) -> Option<()> {
    while !b.is_empty() {
        let (class, slot) = ((b[0] >> 4) as usize, (b[0] & 15) as usize);
        let counts = b.get(1..17)?;
        let total: usize = counts.iter().map(|c| *c as usize).sum();
        let values = b.get(17..17 + total)?.to_vec();
        *tables.get_mut(class)?.get_mut(slot)? = Some(Decoder::new(counts, values));
        b = &b[17 + total..];
    }
    Some(())
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    byte: u32,
    left: u32,
}

impl Reader<'_> {
    fn bit(&mut self) -> Option<u32> {
        if self.left == 0 {
            let b = *self.data.get(self.at)?;
            self.at += 1;
            if b == 0xFF {
                // A marker in the middle of a block means the file is damaged.
                if *self.data.get(self.at)? != 0 {
                    return None;
                }
                self.at += 1;
            }
            self.byte = b as u32;
            self.left = 8;
        }
        self.left -= 1;
        Some(self.byte >> self.left & 1)
    }

    fn bits(&mut self, n: u8) -> Option<u32> {
        (0..n).try_fold(0, |v, _| Some(v << 1 | self.bit()?))
    }

    /// Skips the rest of the byte and a restart marker.
    fn restart(&mut self) -> Option<()> {
        self.left = 0;
        while *self.data.get(self.at)? == 0xFF && *self.data.get(self.at + 1)? == 0xFF {
            self.at += 1;
        }
        (*self.data.get(self.at)? == 0xFF && (0xD0..=0xD7).contains(self.data.get(self.at + 1)?)).then_some(())?;
        self.at += 2;
        Some(())
    }
}

/// One step of the coded data.
enum Step {
    /// A code of a table, then `size` raw bits with the value `extra`.
    Code { class: usize, slot: usize, symbol: u8, extra: u32, size: u8 },
    Restart,
}

/// Reads all codes of a scan and gives them to `f` in order.
fn walk(data: &[u8], frame: &Frame, scan: &Scan, interval: usize, tables: &[[Option<Decoder>; 4]; 2], f: &mut dyn FnMut(Step)) -> Option<()> {
    let (blocks, units) = scan.layout(frame);
    let mut bits = Reader { data, at: 0, byte: 0, left: 0 };
    for unit in 0..units {
        if interval > 0 && unit > 0 && unit % interval == 0 {
            bits.restart()?;
            f(Step::Restart);
        }
        for &(dc, ac) in &blocks {
            let symbol = tables[0][dc].as_ref()?.read(&mut bits)?;
            let size = symbol & 15;
            f(Step::Code { class: 0, slot: dc, symbol, extra: bits.bits(size)?, size });
            let mut k = 1;
            let table = tables[1][ac].as_ref()?;
            while k < 64 {
                let symbol = table.read(&mut bits)?;
                let (run, size) = ((symbol >> 4) as usize, symbol & 15);
                f(Step::Code { class: 1, slot: ac, symbol, extra: bits.bits(size)?, size });
                if size == 0 && run != 15 {
                    break;
                }
                k += run + 1;
            }
            (k <= 64).then_some(())?;
        }
    }
    Some(())
}

/// Writes a scan again with tables made for its codes: first the tables, then the header, then the data.
fn rewrite(
    data: &[u8],
    frame: &Frame,
    scan: &Scan,
    interval: usize,
    tables: &[[Option<Decoder>; 4]; 2],
    header: &[u8],
    out: &mut Vec<u8>,
) -> Option<()> {
    let mut counts = vec![[0u64; 256]; 8];
    walk(data, frame, scan, interval, tables, &mut |step| {
        if let Step::Code { class, slot, symbol, .. } = step {
            counts[class * 4 + slot][symbol as usize] += 1;
        }
    })?;
    let mut codes = vec![[(0u32, 0u8); 256]; 8];
    let mut dht = vec![];
    for (i, count) in counts.iter().enumerate().filter(|c| c.1.iter().any(|n| *n > 0)) {
        let (lengths, values) = best_table(count);
        dht.push((i / 4 * 16 + i % 4) as u8);
        dht.extend(lengths);
        dht.extend(&values);
        codes[i] = code_list(&lengths, &values);
    }
    out.extend([0xFF, 0xC4]);
    out.extend(((dht.len() + 2) as u16).to_be_bytes());
    out.extend(dht);
    out.extend(header);
    let mut w = Writer { out, acc: 0, n: 0 };
    let mut next = 0u8;
    walk(data, frame, scan, interval, tables, &mut |step| match step {
        Step::Code { class, slot, symbol, extra, size } => {
            let (code, len) = codes[class * 4 + slot][symbol as usize];
            w.put(code, len as u32);
            w.put(extra, size as u32);
        }
        Step::Restart => {
            w.flush();
            w.out.extend([0xFF, 0xD0 + next]);
            next = (next + 1) % 8;
        }
    })?;
    w.flush();
    Some(())
}

/// The shortest Huffman table for these counts, as JPG stores it: the number of codes of each length, then the values.
/// Follows section K.2 of the JPG standard. No code is longer than 16 bits, and no code is all ones.
fn best_table(count: &[u64; 256]) -> ([u8; 16], Vec<u8>) {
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
fn code_list(lengths: &[u8; 16], values: &[u8]) -> [(u32, u8); 256] {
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

struct Writer<'a> {
    out: &'a mut Vec<u8>,
    acc: u64,
    n: u32,
}

impl Writer<'_> {
    fn put(&mut self, code: u32, len: u32) {
        self.acc = self.acc << len | code as u64 & ((1u64 << len) - 1);
        self.n += len;
        while self.n >= 8 {
            self.n -= 8;
            let b = (self.acc >> self.n) as u8;
            self.out.push(b);
            if b == 0xFF {
                self.out.push(0);
            }
        }
        self.acc &= (1u64 << self.n) - 1;
    }

    /// Fills the last byte with ones.
    fn flush(&mut self) {
        if self.n > 0 {
            let rest = 8 - self.n;
            self.put((1 << rest) - 1, rest);
        }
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
    fn progressive_files_only_lose_extras() {
        let before = jpeg(80, 60, true, SamplingFactor::F_2_2, 0);
        let after = optimize(&before, false).unwrap();
        assert!(after.len() < before.len());
        assert_eq!(pixels(&after), pixels(&before));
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
    fn the_quality_can_be_read_back() {
        for q in [30u8, 75, 92] {
            let mut out = vec![];
            Encoder::new(&mut out, q).encode(&picture(16, 16), 16, 16, ColorType::Rgb).unwrap();
            let found = quality(&out).unwrap() as i32;
            assert!((found - q as i32).abs() <= 2, "{q} {found}");
        }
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
