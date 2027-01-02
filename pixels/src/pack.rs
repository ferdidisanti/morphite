//! Deflate on all cores. A large input is cut into pieces that are compressed at the same time. The pieces become
//! one stream that every program reads.

use libdeflater::{CompressionLvl, Compressor, Decompressor, adler32, crc32};
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

/// The shortest piece. Smaller ones keep more cores busy, but each one costs some bytes.
const PIECE: usize = 1 << 21;
/// A stream repeats bytes from at most 32 KB back. For long pieces, the rest teaches the compressor what the data looks like.
const BEFORE: usize = 1 << 17;

fn one(data: &[u8], level: i32) -> Vec<u8> {
    let mut c = Compressor::new(CompressionLvl::new(level).unwrap_or_default());
    let mut out = vec![0; c.deflate_compress_bound(data.len())];
    let length = c.deflate_compress(data, &mut out).unwrap_or(0);
    out.truncate(length);
    out
}

/// Compresses `data` without a header. `level` goes from 1 to 12.
pub fn deflate(data: &[u8], level: i32) -> Vec<u8> {
    if data.len() < PIECE * 3 / 2 { one(data, level) } else { deflate_all(&cut(data), level) }
}

fn cut(data: &[u8]) -> Vec<&[u8]> {
    let length = if data.len() < PIECE * 3 / 2 { data.len() } else { data.len() / 16 };
    data.chunks(length.clamp(PIECE, 1 << 22)).collect()
}

/// Compresses several pieces into one stream.
pub fn deflate_all(pieces: &[&[u8]], level: i32) -> Vec<u8> {
    deflate_best(pieces, &[level])
}

/// The same with several levels. Each piece gets the one that makes it smallest.
fn deflate_best(pieces: &[&[u8]], levels: &[i32]) -> Vec<u8> {
    let best = |make: &(dyn Fn(i32) -> Vec<u8> + Sync)| levels.par_iter().map(|l| make(*l)).min_by_key(Vec::len).unwrap_or_default();
    let last = pieces.len().saturating_sub(1);
    let pack = |(i, piece): (usize, &&[u8])| {
        let before = if i == 0 { &[][..] } else { pieces[i - 1] };
        let before = &before[before.len().saturating_sub((piece.len() / 16).clamp(1 << 15, BEFORE))..];
        // A stream that this cannot read again is stored as it is. It never happens with a correct compressor.
        best(&|level| {
            after(before, piece, level, i == last)
                .or_else(|| after(&[], piece, level, i == last))
                .unwrap_or_else(|| stored(piece))
        })
    };
    match pieces {
        [] => one(&[], levels[0]),
        [piece] => best(&|level| one(piece, level)),
        _ => pieces.par_iter().enumerate().map(pack).collect::<Vec<_>>().concat(),
    }
}

/// Compresses `piece` so that it can repeat parts of `before`, which the reader already has.
/// Both are compressed together, and then the part of the stream that makes `before` goes away.
fn after(before: &[u8], piece: &[u8], level: i32, last: bool) -> Option<Vec<u8>> {
    let mut all = one(&[before, piece].concat(), level);
    let c = walk(&all, before.len())?;
    let (mut start, mut end) = (c.last, c.end);
    if !before.is_empty() {
        let mut w = Joined::default();
        if c.over > 0 {
            // The bytes of a repeat that began in `before` become a small block of their own.
            w.put(0b010, 3);
            for v in &piece[..c.over] {
                let (code, length) = if *v < 144 { (0x30 + *v as u64, 8) } else { (0x100 + *v as u64, 9) };
                w.put(code.reverse_bits() >> (64 - length), length);
            }
            w.put(0, 7);
        }
        let block = w.at;
        w.copy(&all, c.block, c.codes);
        w.copy(&all, c.from, c.end);
        start = if c.last == c.block { block } else { w.at - (c.end - c.last) };
        end = w.at;
        all = w.out;
    }
    all.truncate(end.div_ceil(8));
    if !last {
        // The last block says that more come, and an empty block fills the last byte.
        all[start / 8] &= !(1 << (start % 8));
        all.resize((end + 3).div_ceil(8), 0);
        all.extend([0, 0, 0xFF, 0xFF]);
    }
    Some(all)
}

pub fn zlib(data: &[u8], level: i32) -> Vec<u8> {
    [&[0x78, 0xDA], &deflate(data, level)[..], &adler32(data).to_be_bytes()].concat()
}

/// The same as `zlib` with several levels. Each piece gets the one that makes it smallest.
/// `whole` keeps long data in one piece, which takes longer. With one level, data that stays in one piece is compressed on this thread, so that it holds up no other work.
pub fn zlib_in(pool: &rayon::ThreadPool, data: &[u8], levels: &[i32], whole: bool) -> Vec<u8> {
    match levels {
        [level] if whole || data.len() < PIECE * 3 / 2 => [&[0x78, 0xDA], &one(data, *level)[..], &adler32(data).to_be_bytes()].concat(),
        _ => pool.install(|| [&[0x78, 0xDA], &deflate_best(&if whole { vec![data] } else { cut(data) }, levels)[..], &adler32(data).to_be_bytes()].concat()),
    }
}

fn stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    for part in data.chunks(0xFFFF) {
        let length = part.len() as u16;
        out.push(0);
        out.extend(length.to_le_bytes());
        out.extend((!length).to_le_bytes());
        out.extend(part);
    }
    out
}

/// Bits that become one stream, from the lowest of each byte.
#[derive(Default)]
struct Joined {
    out: Vec<u8>,
    at: usize,
}

impl Joined {
    /// Adds up to 56 bits.
    fn put(&mut self, value: u64, n: usize) {
        self.out.resize((self.at + n).div_ceil(8), 0);
        let from = self.at / 8;
        let bytes = (value << (self.at % 8)).to_le_bytes();
        self.out[from..].iter_mut().zip(bytes).for_each(|(o, b)| *o |= b);
        self.at += n;
    }

    fn copy(&mut self, data: &[u8], from: usize, to: usize) {
        let mut bits = Bits { data, at: from };
        while bits.at < to {
            let n = (to - bits.at).min(56);
            let v = bits.peek() & ((1 << n) - 1);
            bits.at += n;
            self.put(v, n);
        }
    }
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn peek(&self) -> u64 {
        let from = &self.data[(self.at / 8).min(self.data.len())..];
        let mut word = [0; 8];
        let n = from.len().min(8);
        word[..n].copy_from_slice(&from[..n]);
        u64::from_le_bytes(word) >> (self.at % 8)
    }

    fn take(&mut self, n: usize) -> usize {
        let v = self.peek() as usize & ((1 << n) - 1);
        self.at += n;
        v
    }

    fn symbol(&mut self, codes: &Codes) -> Option<usize> {
        let entry = codes.0[self.peek() as usize & (codes.0.len() - 1)];
        self.at += entry as usize & 15;
        (entry > 0 && self.at <= self.data.len() * 8).then_some(entry as usize >> 4)
    }
}

/// The symbol and the length of the code for every value of the next bits.
struct Codes(Vec<u16>);

impl Codes {
    fn new(lengths: &[u8]) -> Codes {
        let most = lengths.iter().copied().max().unwrap_or(0).max(1) as usize;
        let mut table = vec![0; 1 << most];
        let mut code = 0usize;
        for length in 1..=most {
            for (symbol, _) in lengths.iter().enumerate().filter(|l| *l.1 as usize == length) {
                let first = code.reverse_bits() >> (usize::BITS as usize - length);
                table[first..].iter_mut().step_by(1 << length).for_each(|e| *e = (symbol << 4 | length) as u16);
                code += 1;
            }
            code <<= 1;
        }
        Codes(table)
    }
}

/// Places in a stream, in bits. The last block, the end, and what is needed to begin after some bytes.
struct Places {
    last: usize,
    end: usize,
    /// The block with the first code that belongs to the bytes after the skipped ones, where its codes begin, and that code.
    block: usize,
    codes: usize,
    from: usize,
    /// The bytes after the skipped ones that an earlier code makes.
    over: usize,
}

/// Reads a stream without its bytes. `skip` is the number of bytes to leave out.
fn walk(data: &[u8], skip: usize) -> Option<Places> {
    let mut bits = Bits { data, at: 0 };
    let mut done = 0;
    let mut cut = None;
    loop {
        let start = bits.at;
        let (last, kind) = (bits.take(1) == 1, bits.take(2));
        let (letters, distances) = match kind {
            // The bytes of a plain block cannot move to another bit.
            0 if skip > 0 => return None,
            0 => {
                bits.at = bits.at.next_multiple_of(8);
                let length = bits.take(16);
                bits.at += 16 + length * 8;
                if last {
                    return (bits.at <= data.len() * 8).then_some(Places { last: start, end: bits.at, block: 0, codes: 0, from: 0, over: 0 });
                }
                continue;
            }
            1 => {
                let lengths: Vec<u8> = (0..288).map(|i| match i { 0..144 => 8, 144..256 => 9, 256..280 => 7, _ => 8 }).collect();
                (Codes::new(&lengths), Codes::new(&[5; 30]))
            }
            2 => {
                let (letters, distances, count) = (bits.take(5) + 257, bits.take(5) + 1, bits.take(4) + 4);
                let mut short = [0u8; 19];
                for i in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].into_iter().take(count) {
                    short[i] = bits.take(3) as u8;
                }
                let short = Codes::new(&short);
                let mut lengths = vec![];
                while lengths.len() < letters + distances {
                    let (value, times) = match bits.symbol(&short)? {
                        16 => (*lengths.last()?, 3 + bits.take(2)),
                        17 => (0, 3 + bits.take(3)),
                        18 => (0, 11 + bits.take(7)),
                        n => (n as u8, 1),
                    };
                    lengths.extend(std::iter::repeat_n(value, times));
                }
                (Codes::new(&lengths[..letters]), Codes::new(&lengths[letters..]))
            }
            _ => return None,
        };
        let codes = bits.at;
        loop {
            if cut.is_none() && done >= skip {
                cut = Some((start, codes, bits.at, done - skip));
            }
            match bits.symbol(&letters)? {
                0..256 => done += 1,
                256 => break,
                n => {
                    let extra = match n { 257..265 | 285 => 0, _ => (n - 261) / 4 };
                    let base = match n { 285 => 258, 257..265 => n - 254, _ => ((4 + (n - 261) % 4) << extra) + 3 };
                    done += base + bits.take(extra);
                    let d = bits.symbol(&distances)?;
                    bits.at += (d / 2).saturating_sub(1);
                }
            }
        }
        if last {
            let (block, codes, from, over) = cut?;
            return (bits.at <= data.len() * 8).then_some(Places { last: start, end: bits.at, block, codes, from, over });
        }
    }
}

pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

pub fn png_chunk(out: &mut Vec<u8>, name: &[u8; 4], body: &[u8]) {
    out.extend((body.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(name);
    out.extend(body);
    out.extend(crc32(&out[start..]).to_be_bytes());
}

/// Packs the frames of an animated PNG again on all cores. The rows must not have filters yet.
pub fn animated_png(png: &[u8]) -> Option<Vec<u8>> {
    let mut rest = png.strip_prefix(PNG)?;
    // The name and the content of each chunk. A frame has one chunk with all its data.
    let mut chunks: Vec<([u8; 4], Vec<u8>)> = vec![];
    while !rest.is_empty() {
        let length = u32::from_be_bytes(*rest.first_chunk()?) as usize;
        let name = rest.get(4..8)?.try_into().ok()?;
        let mut body = rest.get(8..8 + length)?;
        rest = rest.get(12 + length..)?;
        if &name == b"fdAT" {
            // The number comes back at the end.
            body = body.get(4..)?;
        }
        match chunks.last_mut() {
            Some(last) if last.0 == name && matches!(&name, b"fdAT" | b"IDAT") => last.1.extend(body),
            _ => chunks.push((name, body.to_vec())),
        }
    }
    let head = &chunks.first().filter(|c| &c.0 == b"IHDR" && c.1.len() == 13)?.1;
    let (depth, plain) = (head[8] as usize, head[12] == 0);
    let bits = depth * match head[9] { 2 => 3, 4 => 2, 6 => 4, _ => 1 };
    plain.then_some(())?;
    // The sizes stand before the data of each frame.
    let number = |b: &[u8], at: usize| u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
    let mut size = (number(head, 0), number(head, 4));
    let mut frame = |(name, body): &([u8; 4], Vec<u8>)| {
        if name == b"fcTL" && body.len() == 26 {
            size = (number(body, 4), number(body, 8));
        }
        size
    };
    let sizes: Vec<_> = chunks.iter().map(&mut frame).collect();
    let work = |((name, body), (w, h)): (&mut ([u8; 4], Vec<u8>), (usize, usize))| {
        if !matches!(&*name, b"fdAT" | b"IDAT") {
            return Some(());
        }
        let stride = (w * bits).div_ceil(8);
        let mut rows = vec![0; (stride + 1) * h];
        let length = Decompressor::new().zlib_decompress(body, &mut rows).ok()?;
        (stride > 0 && length == rows.len() && rows.iter().step_by(stride + 1).all(|f| *f == 0)).then_some(())?;
        let pixels: Vec<u8> = rows.chunks_exact(stride + 1).flat_map(|r| &r[1..]).copied().collect();
        *body = zlib(&filter_rows(&pixels, stride, bits.div_ceil(8), false), 12);
        Some(())
    };
    chunks.par_iter_mut().zip(sizes).map(work).collect::<Option<()>>()?;
    let mut out = PNG.to_vec();
    let mut number = 0u32;
    for (name, mut body) in chunks {
        if &name == b"fdAT" {
            body.splice(..0, number.to_be_bytes());
        } else if &name == b"fcTL" {
            body[..4].copy_from_slice(&number.to_be_bytes());
        }
        number += matches!(&name, b"fdAT" | b"fcTL") as u32;
        png_chunk(&mut out, &name, &body);
    }
    Some(out)
}

/// The filtered rows that compress best, with their size in a quick test. If several are close, up to `most` of them are
/// given, the best one first. With 1, a second one comes only if it is almost the same.
/// They come from a choice for groups of rows, from two kinds of choices for each row, and from no filter at all.
/// The second choice for each row is slow, so a large picture goes without it.
pub fn best_rows(pixels: &[u8], stride: usize, step: usize, few: bool, most: usize) -> Vec<(usize, Vec<u8>)> {
    let (groups, size, by_row) = filter_groups(pixels, stride, step, few);
    if few || pixels.len() < 1 << 18 || by_row && most < 3 {
        return vec![(size, groups)];
    }
    let rows = ((1 << 17) / stride).max(1);
    let length = groups.len();
    let each = |choose: &(dyn Fn(&[u8], &[u8], &mut [u8]) + Sync)| {
        let mut all = vec![0; length];
        all.par_chunks_mut((stride + 1) * rows).enumerate().for_each(|(part, out)| {
            let from = part * rows * stride;
            let own = &pixels[from..][..out.len() / (stride + 1) * stride];
            let above = if part == 0 { vec![0; stride] } else { pixels[from - stride..from].to_vec() };
            choose(own, &above, out);
        });
        all
    };
    let pairs = each(&|own, above, out| fewest_pairs(own, above, stride, step, out));
    let slow = (most > 2 && pixels.len() < 8 << 20).then(|| each(&|own, above, out| best_tries(own, above, stride, step, out)));
    // The groups have shown if some rows are better without a filter.
    let bare = most > 2 || groups.chunks_exact(stride + 1).any(|row| row[0] == 0);
    let none = || each(&|own, _, out| out.chunks_exact_mut(stride + 1).zip(own.chunks_exact(stride)).for_each(|(out, row)| out[1..].copy_from_slice(row)));
    // One filter for the whole picture is best for some enlarged or repeated pictures.
    let whole = |kind: u8| {
        each(&|own, above, out| {
            for (y, (out, row)) in out.chunks_exact_mut(stride + 1).zip(own.chunks_exact(stride)).enumerate() {
                out[0] = kind;
                filter(kind, row, if y == 0 { above } else { &own[(y - 1) * stride..][..stride] }, step, &mut out[1..]);
            }
        })
    };
    let others = [1, 2, 4].map(|kind| slow.is_some().then(|| whole(kind)));
    let mut all: Vec<(usize, Vec<u8>)> = [Some(groups), Some(pairs), slow, bare.then(none)].into_iter().chain(others).collect::<Vec<_>>().into_par_iter().flatten().map(|rows| (deflate(&rows, if most > 2 { 6 } else { 1 }).len(), rows)).collect();
    all.sort_by_key(|a| a.0);
    all.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    // The quick test cannot tell which of two is better if they are almost the same.
    let close = all[0].0 + all[0].0 / if most == 1 { 2000 } else { 40 };
    all.into_iter().take_while(|a| a.0 <= close).take(most.max(2)).collect()
}

/// Gives each row the filter that compresses best after the three rows before it.
fn best_tries(pixels: &[u8], above: &[u8], stride: usize, step: usize, out: &mut [u8]) {
    let mut packer = Compressor::new(CompressionLvl::new(1).unwrap_or_default());
    let line = stride + 1;
    let mut tries = vec![0; line * 4];
    let mut room = vec![0; packer.deflate_compress_bound(tries.len())];
    for y in 0..out.len() / line {
        let before = y.min(3) * line;
        tries[..before].copy_from_slice(&out[y * line - before..y * line]);
        let above = if y == 0 { above } else { &pixels[(y - 1) * stride..][..stride] };
        let mut best = usize::MAX;
        for kind in 0..5u8 {
            tries[before] = kind;
            filter(kind, &pixels[y * stride..][..stride], above, step, &mut tries[before + 1..before + line]);
            let size = packer.deflate_compress(&tries[..before + line], &mut room).unwrap_or(usize::MAX - 1);
            if size < best {
                best = size;
                out[y * line..][..line].copy_from_slice(&tries[before..before + line]);
            }
        }
    }
}

/// The filtered rows of a picture. `step` is the number of bytes of a pixel. Each group of rows gets the filters that
/// compress best in a quick test. A small picture gets a full test of all filters. `few` is for a picture with a palette.
pub fn filter_rows(pixels: &[u8], stride: usize, step: usize, few: bool) -> Vec<u8> {
    filter_groups(pixels, stride, step, few).0
}

/// The same rows, with their compressed size in the quick test. The last value is true if every group got a choice for each row.
fn filter_groups(pixels: &[u8], stride: usize, step: usize, few: bool) -> (Vec<u8>, usize, bool) {
    let (total, each) = (AtomicUsize::new(0), AtomicBool::new(true));
    let rows = ((1 << 19) / (stride + 1)).max(1);
    let (kinds, level): (&[Option<u8>], _) = if pixels.len() < 1 << 18 {
        (&[Some(0), Some(1), Some(2), Some(3), Some(4), None], 12)
    } else if few {
        // The numbers of a palette say nothing about each other.
        (&[Some(0)], 1)
    } else {
        // No filter for drawings, the mean for photos, and a choice for each row for all others.
        (&[Some(0), Some(3), None], 1)
    };
    let mut out = vec![0; pixels.len() / stride * (stride + 1)];
    out.par_chunks_mut((stride + 1) * rows).enumerate().for_each(|(part, out)| {
        let from = part * rows * stride;
        let own = &pixels[from..][..out.len() / (stride + 1) * stride];
        let above = if part == 0 { vec![0; stride] } else { pixels[from - stride..from].to_vec() };
        let mut packer = Compressor::new(CompressionLvl::new(level).unwrap_or_default());
        let mut room = vec![0; packer.deflate_compress_bound(out.len())];
        let mut tries = vec![0; out.len()];
        if kinds.len() == 1 {
            return out.chunks_exact_mut(stride + 1).zip(own.chunks_exact(stride)).for_each(|(o, row)| o[1..].copy_from_slice(row));
        }
        let write = |kind: Option<u8>, out: &mut [u8]| {
            let lines = out.chunks_exact_mut(stride + 1).zip(own.chunks_exact(stride)).enumerate();
            match kind {
                Some(kind) => lines.for_each(|(y, (line, row))| {
                    line[0] = kind;
                    filter(kind, row, if y == 0 { &above } else { &own[(y - 1) * stride..][..stride] }, step, &mut line[1..]);
                }),
                None => fewest_pairs(own, &above, stride, step, out),
            }
        };
        let line = stride + 1;
        // A few rows are enough to see that this is a photo. Drawings change too much for that.
        for some in [out.len() / line / 8 * line, out.len()] {
            if some == 0 || level > 1 && some < out.len() {
                continue;
            }
            let mut best = (usize::MAX, None);
            for &kind in kinds {
                write(kind, &mut tries[..some]);
                let size = packer.deflate_compress(&tries[..some], &mut room).unwrap_or(usize::MAX - 1);
                // The strong compression gains a little more on the mean than the quick test shows.
                let size = if kind == Some(3) && level == 1 { size - size / 100 } else { size };
                if size < best.0 {
                    best = (size, kind);
                    if some == out.len() {
                        out.copy_from_slice(&tries);
                    }
                }
            }
            if some < out.len() && best.1 == Some(3) && best.0 > some / 3 {
                total.fetch_add(best.0 * 8, Relaxed);
                each.store(false, Relaxed);
                return write(best.1, out);
            }
            if some == out.len() {
                total.fetch_add(best.0, Relaxed);
                each.fetch_and(best.1.is_none(), Relaxed);
            }
        }
    });
    (out, total.into_inner(), each.into_inner())
}

/// True if most rows have this filter. Photos mostly have number 3, and some drawings are smaller without one.
pub fn is_mostly(filter: u8, rows: &[u8], stride: usize) -> bool {
    let kinds = rows.iter().step_by(stride + 1);
    kinds.clone().filter(|k| **k == filter).count() * 2 > kinds.count()
}

/// Gives each row the filter that leaves the fewest different pairs of bytes.
fn fewest_pairs(pixels: &[u8], above: &[u8], stride: usize, step: usize, out: &mut [u8]) {
    let mut tries = vec![0u8; stride];
    // The number of the last try that had this pair, so that it is cleared only now and then.
    let (mut seen, mut turn) = (vec![0u8; 1 << 16], 0);
    for (y, out) in out.chunks_exact_mut(stride + 1).enumerate() {
        let row = &pixels[y * stride..][..stride];
        let above = if y == 0 { above } else { &pixels[(y - 1) * stride..][..stride] };
        let mut best = usize::MAX;
        for kind in 0..5u8 {
            filter(kind, row, above, step, &mut tries);
            if turn == u8::MAX {
                seen.fill(0);
                turn = 0;
            }
            turn += 1;
            // The byte before the row, which is the number of the filter, makes a pair too.
            seen[u16::from_le_bytes([kind, tries[0]]) as usize] = turn;
            tries.array_windows::<2>().for_each(|p| seen[u16::from_le_bytes(*p) as usize] = turn);
            let count = seen.as_chunks::<128>().0.iter().map(|s| s.iter().map(|m| (*m == turn) as u8).sum::<u8>() as usize).sum::<usize>();
            if count < best {
                best = count;
                out[0] = kind;
                out[1..].copy_from_slice(&tries);
            }
        }
    }
}

fn filter(kind: u8, row: &[u8], above: &[u8], step: usize, out: &mut [u8]) {
    let step = step.min(row.len());
    // The first pixel has nothing at its left.
    for i in 0..step {
        out[i] = row[i].wrapping_sub(match kind { 2 | 4 => above[i], 3 => above[i] / 2, _ => 0 });
    }
    let (left, corner, now, up) = (&row[..row.len() - step], &above[..row.len() - step], &row[step..], &above[step..]);
    let out = &mut out[step..];
    let all = out.iter_mut().zip(now).zip(left).zip(up).zip(corner).map(|((((o, x), a), b), c)| (o, *x, *a, *b, *c));
    match kind {
        0 => out.copy_from_slice(now),
        1 => all.for_each(|(o, x, a, ..)| *o = x.wrapping_sub(a)),
        2 => all.for_each(|(o, x, _, b, _)| *o = x.wrapping_sub(b)),
        3 => all.for_each(|(o, x, a, b, _)| *o = x.wrapping_sub(((a as u16 + b as u16) / 2) as u8)),
        _ => all.for_each(|(o, x, a, b, c)| {
            let (ai, bi, ci) = (a as i16, b as i16, c as i16);
            let (pa, pb, pc) = ((bi - ci).abs(), (ai - ci).abs(), (ai + bi - 2 * ci).abs());
            *o = x.wrapping_sub(if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c });
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animations_keep_their_pixels() {
        use image::AnimationDecoder;
        let frames = [(40u32, 30u32, 0u32), (17, 9, 5), (40, 30, 0)];
        let mut png = PNG.to_vec();
        png_chunk(&mut png, b"IHDR", &[&40u32.to_be_bytes()[..], &30u32.to_be_bytes(), &[8, 2, 0, 0, 0]].concat());
        png_chunk(&mut png, b"acTL", &[0, 0, 0, 3, 0, 0, 0, 0]);
        let mut n = 0u32;
        for (i, (w, h, at)) in frames.into_iter().enumerate() {
            let place: Vec<u8> = [n, w, h, at, at].iter().flat_map(|v| v.to_be_bytes()).collect();
            png_chunk(&mut png, b"fcTL", &[&place[..], &[0, 1, 0, 10, 0, 0]].concat());
            n += 1;
            let rows: Vec<u8> = (0..h).flat_map(|y| std::iter::once(0).chain((0..w * 3).map(move |x| (x * 5 + y * 3 + i as u32 * 40) as u8))).collect();
            let data = zlib(&rows, 1);
            // The data of a frame may be in several chunks.
            for part in data.chunks(data.len() / 2 + 1) {
                if i == 0 {
                    png_chunk(&mut png, b"IDAT", part);
                } else {
                    png_chunk(&mut png, b"fdAT", &[&n.to_be_bytes()[..], part].concat());
                    n += 1;
                }
            }
        }
        png_chunk(&mut png, b"IEND", &[]);
        let read = |png: &[u8]| -> Vec<Vec<u8>> {
            let decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(png.to_vec())).unwrap().apng().unwrap();
            decoder.into_frames().map(|f| f.unwrap().into_buffer().into_raw()).collect()
        };
        let small = animated_png(&png).unwrap();
        assert!(small.len() < png.len());
        assert_eq!(read(&small).len(), 3);
        assert!(read(&small) == read(&png));
    }
    use libdeflater::Decompressor;

    fn noise(n: usize, mask: u32) -> Vec<u8> {
        let mut s = 7u32;
        (0..n)
            .map(|i| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((s >> 24 & mask) + (i as u32 >> 9)) as u8
            })
            .collect()
    }

    #[test]
    fn joined_pieces_are_one_stream() {
        // Different masks lead to stored, fixed and dynamic blocks, and every length of the last byte.
        for (n, mask) in [(0, 0), (10, 3), (PIECE * 2, 0), (PIECE * 3 + 1, 7), (PIECE * 4 + 77, 255), (PIECE * 5 - 3, 31), (PIECE * 3, 1)] {
            let data = noise(n, mask);
            for level in [1, 6, 11] {
                let packed = zlib(&data, level);
                let mut back = vec![1; n];
                assert_eq!(Decompressor::new().zlib_decompress(&packed, &mut back).unwrap(), n);
                assert!(back == data, "{n} {mask} {level}");
                // The other reader in the program agrees.
                assert!(miniz_oxide::inflate::decompress_to_vec_zlib(&packed).unwrap() == data);
            }
        }
    }

    #[test]
    fn plain_blocks_can_follow_each_other() {
        let data = noise(200_000, 255);
        let packed = [stored(&data), one(b"end", 5)].concat();
        assert!(miniz_oxide::inflate::decompress_to_vec(&packed).unwrap() == [&data[..], b"end"].concat());
    }
}
