//! Deflate on all cores. A large input is cut into pieces that are compressed at the same time. The pieces become
//! one stream that every program reads.

use libdeflater::{CompressionLvl, Compressor, adler32, crc32};
use rayon::prelude::*;

/// The shortest piece. Smaller ones keep more cores busy, but each one costs some bytes.
const PIECE: usize = 1 << 20;
/// A stream repeats bytes from at most 32 KB back. The rest teaches the compressor what the data looks like.
const BEFORE: usize = 1 << 18;

fn one(data: &[u8], level: i32) -> Vec<u8> {
    let mut c = Compressor::new(CompressionLvl::new(level).unwrap_or_default());
    let mut out = vec![0; c.deflate_compress_bound(data.len())];
    let length = c.deflate_compress(data, &mut out).unwrap_or(0);
    out.truncate(length);
    out
}

/// Compresses `data` without a header. `level` goes from 1 to 12.
pub fn deflate(data: &[u8], level: i32) -> Vec<u8> {
    if data.len() < PIECE * 3 / 2 {
        return one(data, level);
    }
    deflate_all(&data.chunks((data.len() / 16).clamp(PIECE, PIECE * 2)).collect::<Vec<_>>(), level)
}

/// Compresses several pieces into one stream.
pub fn deflate_all(pieces: &[&[u8]], level: i32) -> Vec<u8> {
    let last = pieces.len().saturating_sub(1);
    let pack = |(i, piece): (usize, &&[u8])| {
        let before = if i == 0 { &[][..] } else { pieces[i - 1] };
        let before = &before[before.len().saturating_sub(BEFORE)..];
        // A stream that this cannot read again is stored as it is. It never happens with a correct compressor.
        after(before, piece, level, i == last)
            .or_else(|| after(&[], piece, level, i == last))
            .unwrap_or_else(|| stored(piece))
    };
    match pieces {
        [] => one(&[], level),
        [piece] => one(piece, level),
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

/// The filtered rows of a picture. `step` is the number of bytes of a pixel. Each group of rows gets the filters that
/// compress best in a quick test. A small picture gets a full test of all filters.
pub fn filter_rows(pixels: &[u8], stride: usize, step: usize) -> Vec<u8> {
    let rows = ((1 << 19) / (stride + 1)).max(1);
    let (kinds, level): (&[Option<u8>], _) = if pixels.len() < 1 << 18 {
        (&[Some(0), Some(1), Some(2), Some(3), Some(4), None], 12)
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
        let mut best = usize::MAX;
        for &kind in kinds {
            let lines = tries.chunks_exact_mut(stride + 1).zip(own.chunks_exact(stride)).enumerate();
            match kind {
                Some(kind) => lines.for_each(|(y, (line, row))| {
                    line[0] = kind;
                    filter(kind, row, if y == 0 { &above } else { &own[(y - 1) * stride..][..stride] }, step, &mut line[1..]);
                }),
                None => fewest_pairs(own, &above, stride, step, &mut tries),
            }
            let size = packer.deflate_compress(&tries, &mut room).unwrap_or(usize::MAX - 1);
            // The strong compression gains a little more on the mean than the quick test shows.
            let size = if kind == Some(3) && level == 1 { size - size / 100 } else { size };
            if size < best {
                best = size;
                out.copy_from_slice(&tries);
            }
        }
    });
    out
}

/// Gives each row the filter that leaves the fewest different pairs of bytes.
fn fewest_pairs(pixels: &[u8], above: &[u8], stride: usize, step: usize, out: &mut [u8]) {
    let mut tries = vec![0u8; stride];
    // The number of the last try that had this pair, so that nothing has to be cleared.
    let (mut seen, mut turn) = (vec![0u32; 1 << 16], 0);
    for (y, out) in out.chunks_exact_mut(stride + 1).enumerate() {
        let row = &pixels[y * stride..][..stride];
        let above = if y == 0 { above } else { &pixels[(y - 1) * stride..][..stride] };
        let mut best = usize::MAX;
        for kind in 0..5u8 {
            filter(kind, row, above, step, &mut tries);
            turn += 1;
            let mut count = 0;
            for pair in tries.windows(2) {
                let mark = &mut seen[(pair[0] as usize) << 8 | pair[1] as usize];
                count += (*mark != turn) as usize;
                *mark = turn;
            }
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
