//! Writes JPG files on all cores: progressive, with Huffman tables made for each picture.

use super::jpegopt::{Writer, best_table, code_list};
use rayon::prelude::*;

/// The place of each coded value in its block of 8 by 8.
const ORDER: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// How rough each value gets at quality 50, for the light and for the colors. From annex K of the JPG standard.
const ROUGH: [[u32; 64]; 2] = [
    [
        16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62,
        18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
    ],
    [
        17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    ],
];
/// The values that each scan holds. A viewer can show the picture after the first one.
const SCANS: [(usize, usize); 4] = [(0, 1), (1, 21), (21, 42), (42, 64)];

struct Block {
    /// The rounded values in the order of the file.
    values: [i16; 64],
    /// One bit for each value that is not 0, from the lowest.
    used: u64,
}

/// The step of each value, and the numbers that divide by it with a multiplication.
struct Steps {
    step: [u8; 64],
    times: [i32; 64],
    add: [i32; 64],
}

impl Steps {
    fn new(rough: &[u32; 64], quality: u32) -> Steps {
        let quality = quality.clamp(1, 100);
        let scale = if quality < 50 { 5000 / quality } else { 200 - quality * 2 };
        let step = rough.map(|r| ((r * scale + 50) / 100).clamp(1, 255) as u8);
        // The transform gives 8 times the real values.
        let parts = step.map(|s| {
            let s = s as i32 * 8;
            let (times, rest) = ((1 << 15) / s, (1 << 15) % s);
            match rest {
                0 => (times, s / 2),
                _ if rest <= s / 2 => (times, s / 2 + 1),
                _ => (times + 1, s / 2),
            }
        });
        Steps { step, times: parts.map(|p| p.0), add: parts.map(|p| p.1) }
    }
}

/// One direction of the exact integer transform of libjpeg (`jfdctint.c`), for 8 lines at once.
#[inline(always)]
fn transform(d: &mut [[i32; 8]; 8], first: bool) {
    let (up, down) = if first { (2, 11) } else { (0, 15) };
    let round = |v: i32| (v + (1 << (down - 1))) >> down;
    let even = |v: i32| if first { v << up } else { (v + 2) >> 2 };
    for x in 0..8 {
        let v: [i32; 8] = std::array::from_fn(|k| d[k][x]);
        let (a, b, c, e) = (v[0] + v[7], v[1] + v[6], v[2] + v[5], v[3] + v[4]);
        let (t7, t6, t5, t4) = (v[0] - v[7], v[1] - v[6], v[2] - v[5], v[3] - v[4]);
        let (t10, t13, t11, t12) = (a + e, a - e, b + c, b - c);
        d[0][x] = even(t10 + t11);
        d[4][x] = even(t10 - t11);
        let z = (t12 + t13) * 4433;
        d[2][x] = round(z + t13 * 6270);
        d[6][x] = round(z - t12 * 15137);
        let z5 = (t4 + t6 + t5 + t7) * 9633;
        let (z1, z2) = ((t4 + t7) * -7373, (t5 + t6) * -20995);
        let (z3, z4) = ((t4 + t6) * -16069 + z5, (t5 + t7) * -3196 + z5);
        d[7][x] = round(t4 * 2446 + z1 + z3);
        d[5][x] = round(t5 * 16819 + z2 + z4);
        d[3][x] = round(t6 * 25172 + z2 + z3);
        d[1][x] = round(t7 * 12299 + z1 + z4);
    }
}

#[inline(always)]
fn turned(d: &[[i32; 8]; 8]) -> [[i32; 8]; 8] {
    std::array::from_fn(|y| std::array::from_fn(|x| d[x][y]))
}

/// The coded form of the 8 by 8 values at `at`, whose rows are `wide` apart.
#[inline(always)]
fn block(plane: &[i16], at: usize, wide: usize, steps: &Steps) -> Block {
    // The first direction goes along the rows, so the rows stand upright for it.
    let mut d: [[i32; 8]; 8] = [[0; 8]; 8];
    for (y, row) in plane[at..].chunks(wide).take(8).enumerate() {
        for x in 0..8 {
            d[x][y] = row[x] as i32 - 128;
        }
    }
    transform(&mut d, true);
    d = turned(&d);
    transform(&mut d, false);
    let mut flat = [0i16; 64];
    for (i, v) in d.as_flattened().iter().enumerate() {
        let size = ((v.abs() + steps.add[i]) * steps.times[i]) >> 15;
        flat[i] = if *v < 0 { -size } else { size } as i16;
    }
    let values = ORDER.map(|i| flat[i as usize]);
    let used = values.iter().enumerate().fold(0, |u, (i, v)| u | ((*v != 0) as u64) << i);
    Block { values, used }
}

struct Picture<'a> {
    pixels: &'a [u8],
    w: usize,
    h: usize,
    /// 1 for gray, 3 for color.
    parts: usize,
    /// Color values cover this many pixels in each direction.
    share: usize,
    steps: [Steps; 2],
}

type Strip = [Vec<Block>; 3];

impl Picture<'_> {
    /// Codes the rows of pixels that belong to one row of the largest blocks.
    #[inline(always)]
    fn strip(&self, index: usize) -> Strip {
        let share = self.share;
        let wide = self.w.div_ceil(8 * share) * 8 * share;
        let mut planes: [Vec<i16>; 3] = std::array::from_fn(|i| if i < self.parts { vec![0; wide * 8 * share] } else { vec![] });
        for y in 0..8 * share {
            let [light, blue, red] = &mut planes;
            // The last pixel of a row and the last row repeat until the blocks are full.
            let from = (index * 8 * share + y).min(self.h - 1) * self.w * self.parts;
            let line = &self.pixels[from..from + self.w * self.parts];
            let own = y * wide..y * wide + self.w;
            if self.parts == 1 {
                light[own].iter_mut().zip(line).for_each(|(v, p)| *v = *p as i16);
            } else {
                let colors = blue[own.clone()].iter_mut().zip(&mut red[own.clone()]);
                for ((p, l), (b, r)) in line.as_chunks::<3>().0.iter().zip(&mut light[own]).zip(colors) {
                    let p = p.map(|v| v as i32);
                    *l = ((19595 * p[0] + 38470 * p[1] + 7471 * p[2] + 0x7FFF) >> 16) as i16;
                    *b = ((-11059 * p[0] - 21709 * p[1] + 32768 * p[2] + (128 << 16) + 0x7FFF) >> 16) as i16;
                    *r = ((32768 * p[0] - 27439 * p[1] - 5329 * p[2] + (128 << 16) + 0x7FFF) >> 16) as i16;
                }
            }
            for plane in planes.iter_mut().filter(|p| !p.is_empty()) {
                let last = plane[y * wide + self.w - 1];
                plane[y * wide + self.w..(y + 1) * wide].fill(last);
            }
        }
        let (columns, rows) = (self.w.div_ceil(8), self.h.div_ceil(8));
        std::array::from_fn(|i| {
            if i >= self.parts {
                return vec![];
            }
            if i == 0 || share == 1 {
                let rows = (rows - index * share).min(share);
                return (0..rows * columns).map(|b| block(&planes[i], b / columns * 8 * wide + b % columns * 8, wide, &self.steps[i.min(1)])).collect();
            }
            // The mean of four. Every second one rounds the other way.
            let half = wide / 2;
            let mut small = vec![0i16; half * 8];
            for (y, line) in small.chunks_exact_mut(half).enumerate() {
                let (a, b) = planes[i][y * 2 * wide..][..2 * wide].split_at(wide);
                for (x, v) in line.iter_mut().enumerate() {
                    *v = (a[x * 2] + a[x * 2 + 1] + b[x * 2] + b[x * 2 + 1] + 1 + (x & 1) as i16) >> 2;
                }
            }
            (0..columns.div_ceil(2)).map(|b| block(&small, b * 8, half, &self.steps[1])).collect()
        })
    }

    /// The same code, built for processors that work on 8 values at once.
    #[target_feature(enable = "avx2")]
    fn strip_fast(&self, index: usize) -> Strip {
        self.strip(index)
    }
}

/// The number of bits of a value, and the bits that follow its code.
#[inline(always)]
fn bits(v: i16) -> (u32, u32) {
    let size = 16 - v.unsigned_abs().leading_zeros();
    (size, (v - (v < 0) as i16) as u32 & ((1 << size) - 1))
}

/// Gives the symbols of one scan of some blocks to `f`, each with the size and the value of its extra bits.
/// `before` is the first value of the block before them.
#[inline(always)]
fn symbols(blocks: &[Block], (from, to): (usize, usize), mut before: i16, mut f: impl FnMut(u8, u32, u32)) {
    if from == 0 {
        for b in blocks {
            let (size, extra) = bits(b.values[0] - before);
            before = b.values[0];
            f(size as u8, size, extra);
        }
        return;
    }
    let mask = (u64::MAX >> (64 - to)) & (u64::MAX << from);
    for b in blocks {
        let (mut used, mut next) = (b.used & mask, from);
        while used != 0 {
            let at = used.trailing_zeros() as usize;
            used &= used - 1;
            let mut run = at - next;
            while run > 15 {
                f(0xF0, 0, 0);
                run -= 16;
            }
            let (size, extra) = bits(b.values[at]);
            f((run << 4) as u8 | size as u8, size, extra);
            next = at + 1;
        }
        if next < to {
            f(0, 0, 0);
        }
    }
}

/// Coded bits before they go into the file.
#[derive(Default)]
struct Bits {
    words: Vec<u32>,
    rest: u64,
    count: u32,
}

fn segment(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
    out.extend([0xFF, marker]);
    out.extend((body.len() as u16 + 2).to_be_bytes());
    out.extend(body);
}

/// Makes a JPG from pixels with 8 bits for gray, or for red, green and blue. `fine` keeps all the color detail.
pub fn write(pixels: &[u8], gray: bool, (w, h): (u16, u16), quality: u32, fine: bool, exif: Option<&[u8]>, icc: Option<&[u8]>) -> Vec<u8> {
    let share = if gray || fine { 1 } else { 2 };
    let steps = [0, 1].map(|i| Steps::new(&ROUGH[i], quality));
    let p = Picture { pixels, w: w as usize, h: h as usize, parts: if gray { 1 } else { 3 }, share, steps };
    let fast = is_x86_feature_detected!("avx2");
    // Safe, because the processor has what the fast one needs.
    let strip = |i| if fast { unsafe { p.strip_fast(i) } } else { p.strip(i) };
    let strips: Vec<Strip> = (0..p.h.div_ceil(8 * share)).into_par_iter().map(strip).collect();
    let before = |strip: usize, part: usize| strip.checked_sub(1).and_then(|s| strips[s][part].last()).map_or(0, |b| b.values[0]);

    let mut out = vec![0xFF, 0xD8];
    segment(&mut out, 0xE0, b"JFIF\0\x01\x02\0\0\x01\0\x01\0\0");
    // A block that is too long for JPG is left out.
    if let Some(exif) = exif.filter(|e| e.len() <= 65527) {
        segment(&mut out, 0xE1, &[b"Exif\0\0", exif].concat());
    }
    let icc: Vec<&[u8]> = icc.unwrap_or_default().chunks(65519).collect();
    for (i, part) in icc.iter().enumerate().filter(|_| icc.len() < 255) {
        segment(&mut out, 0xE2, &[&b"ICC_PROFILE\0"[..], &[i as u8 + 1, icc.len() as u8], *part].concat());
    }
    let mut frame = vec![8];
    frame.extend([h.to_be_bytes(), w.to_be_bytes()].concat());
    frame.push(p.parts as u8);
    for i in 0..p.parts as u8 {
        frame.extend([i, if i == 0 { share as u8 * 0x11 } else { 0x11 }, i.min(1)]);
    }
    segment(&mut out, 0xC2, &frame);
    for (i, s) in p.steps.iter().enumerate() {
        segment(&mut out, 0xDB, &[&[i as u8][..], &ORDER.map(|o| s.step[o as usize])].concat());
    }

    // The light has its own two tables, and both colors share the others.
    let mut codes = vec![];
    for table in 0..p.parts.min(2) {
        let parts = if table == 0 { 0..1 } else { 1..3 };
        for (class, scans) in [&SCANS[..1], &SCANS[1..]].into_iter().enumerate() {
            let count = |(i, strip): (usize, &Strip)| {
                let mut count = [0u64; 256];
                for part in parts.clone() {
                    scans.iter().for_each(|s| symbols(&strip[part], *s, before(i, part), |symbol, _, _| count[symbol as usize] += 1));
                }
                count
            };
            let all = strips.par_iter().enumerate().map(count).reduce(|| [0; 256], |a, b| std::array::from_fn(|i| a[i] + b[i]));
            let (lengths, values) = best_table(&all);
            segment(&mut out, 0xC4, &[&[(class << 4 | table) as u8][..], &lengths, &values].concat());
            codes.push(code_list(&lengths, &values));
        }
    }

    let jobs: Vec<_> = SCANS.iter().flat_map(|s| (0..p.parts).map(move |part| (*s, part))).collect();
    let code = |&(scan, part): &((usize, usize), usize)| {
        let codes = &codes[part.min(1) * 2 + (scan.0 > 0) as usize];
        let piece = |(i, strip): (usize, &Strip)| {
            let mut b = Bits::default();
            symbols(&strip[part], scan, before(i, part), |symbol, size, extra| {
                let (code, length) = codes[symbol as usize];
                b.rest = b.rest << (length as u32 + size) | (code << size | extra) as u64;
                b.count += length as u32 + size;
                if b.count >= 32 {
                    b.count -= 32;
                    b.words.push((b.rest >> b.count) as u32);
                }
            });
            b
        };
        let pieces: Vec<Bits> = strips.par_iter().enumerate().map(piece).collect();
        let mut out = vec![];
        let table = part.min(1) as u8 * 0x11;
        segment(&mut out, 0xDA, &[1, part as u8, table, scan.0 as u8, scan.1 as u8 - 1, 0]);
        let mut w = Writer::new(&mut out);
        for b in pieces {
            b.words.iter().for_each(|word| w.put(*word, 32));
            w.put(b.rest as u32, b.count);
        }
        w.flush();
        out
    };
    let scans: Vec<Vec<u8>> = jobs.par_iter().map(code).collect();
    out.extend(scans.concat());
    out.extend([0xFF, 0xD9]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_encoder::{ChromaSubsamplingMethod, ColorType, Encoder, SamplingFactor};

    #[test]
    fn same_file_as_the_other_encoder() {
        let mut seed = 7u32;
        for (w, h, quality, fine, gray) in [(64, 48, 90, true, false), (97, 61, 75, false, false), (1, 1, 100, false, false), (33, 17, 40, true, true), (130, 9, 100, true, false), (17, 40, 5, false, false)] {
            let noise = |i: usize| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (i / 7 % 256) as u8 ^ (seed >> 27) as u8
            };
            let pixels: Vec<u8> = (0..w * h * if gray { 1 } else { 3 }).map(noise).collect();
            let size = (w as u16, h as u16);
            let mut right = vec![];
            let mut e = Encoder::new(&mut right, quality as u8);
            e.set_optimized_huffman_tables(true);
            e.set_progressive(true);
            e.set_sampling_factor(if fine { SamplingFactor::F_1_1 } else { SamplingFactor::F_2_2 });
            e.set_chroma_subsampling_method(ChromaSubsamplingMethod::Average);
            e.add_app_segment(1, b"Exif\0\0abc".to_vec()).unwrap();
            e.add_icc_profile(&[5; 70000]).unwrap();
            e.encode(&pixels, size.0, size.1, if gray { ColorType::Luma } else { ColorType::Rgb }).unwrap();
            assert!(write(&pixels, gray, size, quality, fine, Some(b"abc"), Some(&[5; 70000])) == right, "{w} x {h}");
        }
    }
}
