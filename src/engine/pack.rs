//! Deflate on all cores. A large input is cut into pieces that are compressed at the same time. The pieces become
//! one stream that every program reads.

use libdeflater::{CompressionLvl, Compressor, Decompressor, adler32, crc32};
use rayon::prelude::*;

/// A piece this long loses less than 0.5% to the cut.
const PIECE: usize = 1 << 20;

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
    deflate_all(&data.chunks(PIECE).collect::<Vec<_>>(), level)
}

/// Compresses several pieces into one stream.
pub fn deflate_all(pieces: &[&[u8]], level: i32) -> Vec<u8> {
    if let [piece] = pieces {
        return one(piece, level);
    }
    let last = pieces.len() - 1;
    let packed: Vec<Vec<u8>> = pieces
        .par_iter()
        .enumerate()
        .map(|(i, piece)| {
            let mut out = one(piece, level);
            // A stream that this cannot read again is stored as it is. It never happens with a correct compressor.
            if i < last && open_end(&mut out).is_none() {
                out = stored(piece);
            }
            out
        })
        .collect();
    packed.concat()
}

pub fn zlib(data: &[u8], level: i32) -> Vec<u8> {
    let mut out = vec![0x78, 0xDA];
    out.extend(deflate(data, level));
    out.extend(adler32(data).to_be_bytes());
    out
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

/// Lets another stream follow: the last block says that more come, and an empty block fills the last byte.
fn open_end(out: &mut Vec<u8>) -> Option<()> {
    let (last, end) = last_block(out)?;
    out[last / 8] &= !(1 << (last % 8));
    out.resize((end + 3).div_ceil(8), 0);
    out.extend([0, 0, 0xFF, 0xFF]);
    Some(())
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

/// The places in bits of the last block and of the end of the stream.
fn last_block(data: &[u8]) -> Option<(usize, usize)> {
    let mut bits = Bits { data, at: 0 };
    loop {
        let start = bits.at;
        let (last, kind) = (bits.take(1) == 1, bits.take(2));
        let (letters, distances) = match kind {
            0 => {
                bits.at = bits.at.next_multiple_of(8);
                let length = bits.take(16);
                bits.at += 16 + length * 8;
                if last {
                    return (bits.at <= data.len() * 8).then_some((start, bits.at));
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
        loop {
            match bits.symbol(&letters)? {
                0..256 => {}
                256 => break,
                n => {
                    bits.at += match n { 257..265 | 285 => 0, _ => (n - 261) / 4 };
                    let d = bits.symbol(&distances)?;
                    bits.at += (d / 2).saturating_sub(1);
                }
            }
        }
        if last {
            return (bits.at <= data.len() * 8).then_some((start, bits.at));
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

/// Compresses the pixels of a PNG again on all cores. Everything else stays.
pub fn repack_png(png: &[u8], level: i32) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?) as usize);
    let (w, h, depth) = (word(16)?, word(20)?, *png.get(24)? as usize);
    // Interlaced pictures have other rows.
    (png.starts_with(PNG) && *png.get(28)? == 0).then_some(())?;
    let channels = match *png.get(25)? { 2 => 3, 4 => 2, 6 => 4, _ => 1 };
    let (mut out, mut pixels, mut at) = (PNG.to_vec(), vec![], 8);
    while at < png.len() {
        let whole = png.get(at..at + word(at)? + 12)?;
        let (name, body) = (&whole[4..8], &whole[8..whole.len() - 4]);
        if name == b"IDAT" {
            pixels.extend_from_slice(body);
        } else {
            if name == b"IEND" {
                let mut raw = vec![0; h * ((w * channels * depth).div_ceil(8) + 1)];
                let length = Decompressor::new().zlib_decompress(&pixels, &mut raw).ok()?;
                (length == raw.len()).then_some(())?;
                png_chunk(&mut out, b"IDAT", &zlib(&raw, level));
            }
            out.extend_from_slice(whole);
        }
        at += whole.len();
    }
    Some(out)
}

/// The filtered rows of a picture with 8 bits per channel. Each row gets the filter that leaves the fewest different
/// pairs of bytes. That is the best quick guess for photos.
pub fn filter_rows(pixels: &[u8], stride: usize, step: usize) -> Vec<u8> {
    let rows = pixels.len() / stride;
    let mut out = vec![0; rows * (stride + 1)];
    const ROWS: usize = 32;
    out.par_chunks_mut((stride + 1) * ROWS).enumerate().for_each(|(part, out)| {
        let zero = vec![0u8; stride];
        let mut tries = vec![0u8; stride];
        // The number of the last try that had this pair, so that nothing has to be cleared.
        let (mut seen, mut turn) = (vec![0u32; 1 << 16], 0);
        for (i, out) in out.chunks_exact_mut(stride + 1).enumerate() {
            let y = part * ROWS + i;
            let row = &pixels[y * stride..][..stride];
            let above = if y == 0 { &zero[..] } else { &pixels[(y - 1) * stride..][..stride] };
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
    });
    out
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
        for (n, mask) in [(0, 0), (10, 3), (PIECE * 2, 0), (PIECE * 3 + 1, 7), (PIECE * 4 + 77, 255), (PIECE * 5 - 3, 31)] {
            let data = noise(n, mask);
            for level in [1, 5, 10] {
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
