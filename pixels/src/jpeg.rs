//! Writes JPG files on all cores: progressive, with Huffman tables made for each picture.

use crate::jpegopt::{Writer, best_table, code_list};
use rayon::prelude::*;
use std::cell::Cell;
use std::ops::Range;

/// The place of each coded value in its block of 8 by 8.
pub const ORDER: [u8; 64] = [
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
/// The rounded values of 8 by 8 pixels, in the order of the file.
pub type Block = [i16; 64];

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

/// The rows of 8 by 8 numbers become its columns.
#[inline(always)]
fn turned(d: &[[i16; 8]; 8]) -> [[i32; 8]; 8] {
    use std::arch::x86_64::*;
    // Safe, because every 64-bit processor has these instructions, and both types have the same size.
    let rows: [[i16; 8]; 8] = unsafe {
        let mut rows: [__m128i; 8] = std::mem::transmute(*d);
        for _ in 0..3 {
            // Each round puts the numbers of two rows side by side in turn.
            let old = rows;
            for i in 0..4 {
                rows[i * 2] = _mm_unpacklo_epi16(old[i], old[i + 4]);
                rows[i * 2 + 1] = _mm_unpackhi_epi16(old[i], old[i + 4]);
            }
        }
        std::mem::transmute(rows)
    };
    let mut out = [[0; 8]; 8];
    for (o, v) in out.as_flattened_mut().iter_mut().zip(rows.as_flattened()) {
        *o = *v as i32;
    }
    out
}

/// The coded form of the 8 by 8 values at `at`, whose rows are `wide` apart.
#[inline(always)]
fn block(plane: &[i16], at: usize, wide: usize, steps: &Steps) -> Block {
    let mut rows = [[0i16; 8]; 8];
    for (y, row) in rows.iter_mut().enumerate() {
        for (r, v) in row.iter_mut().zip(&plane[at + y * wide..][..8]) {
            *r = v - 128;
        }
    }
    // The first direction goes along the rows, so the rows stand upright for it.
    let mut d = turned(&rows);
    transform(&mut d, true);
    for (r, v) in rows.as_flattened_mut().iter_mut().zip(d.as_flattened()) {
        *r = *v as i16;
    }
    d = turned(&rows);
    transform(&mut d, false);
    let mut flat = [0i16; 64];
    for (i, v) in d.as_flattened().iter().enumerate() {
        let size = ((v.abs() + steps.add[i]) * steps.times[i]) >> 15;
        flat[i] = if *v < 0 { -size } else { size } as i16;
    }
    ORDER.map(|i| flat[i as usize])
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

thread_local! {
    /// Room for the light and the two colors of a strip. It is used again and again, because new memory takes long.
    static PLANES: Cell<[Vec<i16>; 3]> = const { Cell::new([vec![], vec![], vec![]]) };
    /// The same for the blocks of each part in a piece, and for its symbols.
    static BLOCKS: Cell<Vec<Vec<Block>>> = const { Cell::new(vec![]) };
    static TOKENS: Cell<Vec<Token>> = const { Cell::new(vec![]) };
}

impl Picture<'_> {
    /// Adds the blocks of the rows of pixels that belong to one row of the largest blocks.
    #[inline(always)]
    fn strip(&self, index: usize, out: &mut [Vec<Block>]) {
        let share = self.share;
        let wide = self.w.div_ceil(8 * share) * 8 * share;
        let mut planes = PLANES.take();
        planes.iter_mut().take(self.parts).for_each(|p| p.resize(wide * 8 * share, 0));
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
            for plane in planes.iter_mut().take(self.parts) {
                let last = plane[y * wide + self.w - 1];
                plane[y * wide + self.w..(y + 1) * wide].fill(last);
            }
        }
        let (columns, rows) = (self.w.div_ceil(8), self.h.div_ceil(8));
        for (i, out) in out.iter_mut().enumerate() {
            if i == 0 || share == 1 {
                let rows = (rows - index * share).min(share);
                // A closure would not get the instructions of `strip_fast`.
                for b in 0..rows * columns {
                    out.push(block(&planes[i], b / columns * 8 * wide + b % columns * 8, wide, &self.steps[i.min(1)]));
                }
                continue;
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
            for b in 0..columns.div_ceil(2) {
                out.push(block(&small, b * 8, half, &self.steps[1]));
            }
        }
        PLANES.set(planes);
    }

    /// The same code, built for processors that work on 8 values at once.
    #[target_feature(enable = "avx2")]
    fn strip_fast(&self, index: usize, out: &mut [Vec<Block>]) {
        self.strip(index, out)
    }

    /// Adds the blocks of some strips to each part.
    fn blocks(&self, strips: Range<usize>, out: &mut [Vec<Block>]) {
        let fast = is_x86_feature_detected!("avx2");
        // Safe, because the processor has what the fast one needs.
        strips.for_each(|i| if fast { unsafe { self.strip_fast(i, out) } } else { self.strip(i, out) });
    }
}

/// One bit for each value that is not 0 after its lowest `low` bits are gone, for the values `from` up to `to`.
#[inline(always)]
fn mask(values: &Block, low: u8, from: usize, to: usize) -> u64 {
    use std::arch::x86_64::*;
    let mut used = 0;
    for (i, some) in values.as_chunks::<16>().0.iter().enumerate().take(to.div_ceil(16)).skip(from / 16) {
        // Safe, because every 64-bit processor has these instructions, and both loads stay inside the 16 values.
        used |= unsafe {
            let load = |at: usize| {
                let v = _mm_loadu_si128(some.as_ptr().add(at).cast());
                let size = _mm_max_epi16(v, _mm_sub_epi16(_mm_setzero_si128(), v));
                _mm_cmpgt_epi16(_mm_srl_epi16(size, _mm_cvtsi32_si128(low as i32)), _mm_setzero_si128())
            };
            _mm_movemask_epi8(_mm_packs_epi16(load(0), load(8))) as u64
        } << (i * 16);
    }
    used & (u64::MAX >> (64 - to)) & (u64::MAX << from)
}

/// The values that a scan holds, `from` up to `to`, without their `low` lowest bits.
/// A scan with `more` adds one bit to values that an earlier scan left out in part.
#[derive(Clone, Copy)]
struct Scan {
    from: usize,
    to: usize,
    low: u8,
    more: bool,
}

/// A symbol of a scan and the bits that follow it: 16 bits for them, 9 for the symbol, and their number.
type Token = u32;

/// Stands for bits without a symbol.
const RAW: u32 = 256;
/// The most blocks that one symbol can end.
const MOST: u32 = 0x7FFF;

fn token(symbol: u32, size: u32, extra: u32) -> Token {
    size << 25 | symbol << 16 | extra
}

fn symbol(token: Token) -> usize {
    (token >> 16) as usize % 512
}

/// Adds bits without a symbol.
fn raw(out: &mut Vec<Token>, (bits, count): (u64, u32)) {
    for from in (0..count.div_ceil(16)).rev() {
        out.push(token(RAW, (count - from * 16).min(16), (bits >> (from * 16)) as u32 & 0xFFFF));
    }
}

/// Says that this many blocks in a row have no more values.
fn end(count: u32) -> Token {
    let size = count.ilog2();
    token(size << 4, size, count - (1 << size))
}

/// The number of blocks that a symbol ends.
fn ended(token: Token) -> Option<u32> {
    let symbol = symbol(token);
    (symbol % 16 == 0 && symbol < 0xF0).then(|| (1 << (symbol / 16)) + (token & 0xFFFF))
}

/// The symbol for a value, with the count of zeros before it.
#[inline(always)]
fn value(run: u32, v: i16) -> Token {
    let size = 16 - v.unsigned_abs().leading_zeros();
    token(run << 4 | size, size, (v - (v < 0) as i16) as u32 & ((1 << size) - 1))
}

/// Adds the symbols of one scan for some blocks. The first value counts from 0.
fn tokens(out: &mut Vec<Token>, blocks: &[Block], scan: Scan) {
    if scan.from == 0 {
        let mut before = 0;
        for b in blocks {
            out.push(value(0, b[0] - before));
            before = b[0];
        }
        return;
    }
    // The blocks in a row without more values, and the bits that must wait until their number is written.
    let (mut ends, mut held) = (0, vec![]);
    let flush = |out: &mut Vec<Token>, ends: &mut u32, held: &mut Vec<_>| {
        if *ends > 0 {
            out.push(end(std::mem::take(ends)));
            held.drain(..).for_each(|bits| raw(out, bits));
        }
    };
    for b in blocks {
        let mut used = mask(b, scan.low, scan.from, scan.to);
        let old = if scan.more { mask(b, scan.low + 1, scan.from, scan.to) } else { 0 };
        // The end of the last value that is new in this scan.
        let last = 64 - (used & !old).leading_zeros() as usize;
        let (mut next, mut run, mut fix) = (scan.from, 0, (0u64, 0));
        while used != 0 {
            let at = used.trailing_zeros() as usize;
            used &= used - 1;
            run += (at - next) as u32;
            next = at + 1;
            while run > 15 && at < last {
                flush(out, &mut ends, &mut held);
                out.push(token(0xF0, 0, 0));
                raw(out, std::mem::take(&mut fix));
                run -= 16;
            }
            let size = (b[at].unsigned_abs() >> scan.low) as i16;
            if old >> at & 1 == 1 {
                fix = (fix.0 << 1 | (size & 1) as u64, fix.1 + 1);
                continue;
            }
            flush(out, &mut ends, &mut held);
            out.push(value(run, if b[at] < 0 { -size } else { size }));
            raw(out, std::mem::take(&mut fix));
            run = 0;
        }
        if last < scan.to {
            ends += 1;
            if fix.1 > 0 {
                held.push(fix);
            }
            if ends == MOST {
                flush(out, &mut ends, &mut held);
            }
        }
    }
    flush(out, &mut ends, &mut held);
}

/// The places where a scan can begin and end.
const CUTS: [usize; 28] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 17, 19, 21, 23, 25, 28, 32, 36, 40, 45, 50, 56, 64];
const N: usize = CUTS.len();

/// The bits that each possible scan of one kind takes, by its first and last cut. It counts the symbols in some of the `all` blocks.
#[inline(always)]
fn costs(blocks: &[Block], all: usize, low: u8, more: bool) -> Vec<[f64; N]> {
    // For each start and part: how often each symbol comes if its zeros begin at the start itself,
    // and if they begin after a value in the part that has the number of the start.
    let (mut first, mut later) = (vec![[[0u16; 256]; N]; N], vec![[[0u16; 256]; N]; N]);
    let mut extra = [0; N];
    // For each pair of cuts: the blocks in a row without more values, and how many of these rows have at least 1, 2, 4 and so on.
    let pairs: Vec<(u32, u32)> = (0..N).flat_map(|a| (a + 1..N).map(move |b| ((1 << b) - (1 << a), 1 << b))).collect();
    let (mut rows, mut over) = (vec![0u32; pairs.len()], vec![0u32; pairs.len()]);
    let mut ends = vec![vec![0u32; pairs.len()]; 16];
    let part: [usize; 64] = std::array::from_fn(|i| CUTS.partition_point(|c| *c <= i.max(1)) - 1);
    for b in blocks {
        let old = if more { mask(b, low + 1, 1, 64) } else { 0 };
        let new = mask(b, low, 1, 64) & !old;
        // One bit for each part with a new value, and one for each cut with a new value right before it.
        let (mut filled, mut full) = (0u32, 0u32);
        for (i, c) in CUTS.windows(2).enumerate() {
            let own = u64::MAX >> (64 - c[1]) & u64::MAX << c[0];
            filled |= ((new & own != 0) as u32) << i;
            full |= ((new >> (c[1] - 1) & 1) as u32) << (i + 1);
            // Values that an earlier scan began take one bit.
            extra[i] += (old & own).count_ones();
        }
        let mut most = 0;
        for (((range, tail), row), over) in pairs.iter().zip(&mut rows).zip(&mut over) {
            let stop = if filled & range != 0 { u32::MAX } else { 0 };
            *over = *row & stop;
            *row = (*row & !stop) + (full & tail == 0) as u32;
            most |= *over;
        }
        for (k, ends) in ends.iter_mut().enumerate().take(32 - most.leading_zeros() as usize) {
            for (e, o) in ends.iter_mut().zip(&over) {
                *e += (*o >> k != 0) as u32;
            }
        }
        let (mut left, mut from, mut start) = (new, 1, 0);
        while left != 0 {
            let at = left.trailing_zeros() as usize;
            left &= left - 1;
            let size = 16 - (b[at].unsigned_abs() >> low).leading_zeros();
            extra[part[at]] += size;
            let put = |list: &mut [[u16; 256]; N], from: usize| {
                let run = at - from - (old & ((1 << at) - 1) & u64::MAX << from).count_ones() as usize;
                let list = &mut list[part[at]];
                list[(run % 16) << 4 | size as usize] += 1;
                list[0xF0] += run as u16 / 16;
            };
            if from > 1 {
                put(&mut later[part[from - 1]], from);
            }
            while start <= part[at] {
                put(&mut first[start], CUTS[start]);
                start += 1;
            }
            from = at + 1;
        }
    }
    for (k, ends) in ends.iter_mut().enumerate() {
        ends.iter_mut().zip(&rows).for_each(|(e, o)| *e += (*o >> k != 0) as u32);
    }
    let scale = all as f64 / blocks.len().max(1) as f64;
    let mut costs = vec![[0.0; N]; N];
    let mut inner = [[0u32; 256]; N];
    let mut pair = pairs.len();
    for a in (0..N - 1).rev() {
        let (mut count, mut bits) = ([0u32; 256], 0);
        pair -= N - 1 - a;
        for b in a..N - 1 {
            for i in 0..256 {
                inner[b][i] += later[a][b][i] as u32;
                count[i] += first[a][b][i] as u32 + inner[b][i];
            }
            bits += extra[b];
            let (mut count, mut bits) = (count, bits);
            for i in 0..15 {
                let ends = ends[i][pair + b - a] - ends[i + 1][pair + b - a];
                count[i << 4] += ends;
                bits += i as u32 * ends;
            }
            // A perfect code. The header takes 31 bytes, and one for each symbol.
            let all = count.iter().sum::<u32>() as f64;
            let used = count.iter().filter(|c| **c > 0).map(|c| *c as f64);
            costs[a][b + 1] = used.map(|c| c * (all / c).log2() * scale + 8.0).sum::<f64>() + bits as f64 * scale + 248.0;
        }
    }
    costs
}

/// The same code, built for processors that work on 8 values at once.
#[target_feature(enable = "avx2,popcnt")]
fn costs_fast(blocks: &[Block], all: usize, low: u8, more: bool) -> Vec<[f64; N]> {
    costs(blocks, all, low, more)
}

/// About `most` of these blocks, in short rows from everywhere.
fn some(blocks: &[Block], most: usize) -> Vec<Block> {
    blocks.chunks(8).step_by(blocks.len().div_ceil(most.max(1)).max(1)).flatten().copied().collect()
}

/// Finds the scans that take the least space for one part of the picture with `all` blocks, from some of them.
fn plan(blocks: &[Block], all: usize) -> Vec<Scan> {
    let fast = is_x86_feature_detected!("avx2") && is_x86_feature_detected!("popcnt");
    // Safe, because the processor has what the fast one needs.
    let costs = |low, more| if fast { unsafe { costs_fast(blocks, all, low, more) } } else { costs(blocks, all, low, more) };
    let mut firsts = vec![];
    // For each bit that comes later, the best way from each cut to each later one.
    let mut mores: Vec<Vec<Vec<(f64, usize)>>> = vec![];
    let mut next = rayon::join(|| rayon::join(|| costs(0, false), || costs(1, false)), || costs(0, true));
    firsts.push(std::mem::take(&mut next.0.0));
    loop {
        let low = firsts.len();
        firsts.push(next.0.1);
        mores.push((0..N).map(|a| path(a, |a, b| next.1[a][b])).collect());
        // The best number of bits that wait for a later scan, between two cuts.
        let best = |a: usize, b: usize| {
            let cost = |low: usize| (firsts[low][a][b] + mores[..low].iter().map(|m| m[a][b].0).sum::<f64>(), low);
            (0..=low).map(cost).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
        };
        let steps = walk(&path(0, |a, b| best(a, b).0), 0, N - 1);
        if low == 3 || steps.iter().all(|(a, b)| best(*a, *b).1 < low) {
            let mut scans = vec![Scan { from: 0, to: 1, low: 0, more: false }];
            for (a, b) in steps {
                let low = best(a, b).1;
                scans.push(Scan { from: CUTS[a], to: CUTS[b], low: low as u8, more: false });
                for low in 0..low {
                    scans.extend(walk(&mores[low][a], a, b).iter().map(|(a, b)| Scan { from: CUTS[*a], to: CUTS[*b], low: low as u8, more: true }));
                }
            }
            return scans;
        }
        next = rayon::join(|| (vec![], costs(low as u8 + 1, false)), || costs(low as u8, true));
    }
}

/// The lowest cost from the cut `a` to each cut, and the cut before it on that way.
fn path(a: usize, cost: impl Fn(usize, usize) -> f64) -> Vec<(f64, usize)> {
    let mut list = vec![(0.0, a); a + 1];
    for b in a + 1..N {
        let ways = (a..b).map(|c| (list[c].0 + cost(c, b), c));
        list.push(ways.min_by(|x, y| x.0.total_cmp(&y.0)).unwrap());
    }
    list
}

/// The steps of a path from `a` to `b`.
fn walk(path: &[(f64, usize)], a: usize, mut b: usize) -> Vec<(usize, usize)> {
    let mut steps = vec![];
    while b > a {
        steps.push((path[b].1, b));
        b = path[b].1;
    }
    steps
}

/// The symbols of a piece of the picture, for all scans one after the other, and the place of each scan.
type Piece = (Vec<Token>, Vec<Run>);

/// One scan of a piece.
#[derive(Clone)]
struct Run {
    /// The first symbol. It can change when the pieces join.
    first: Option<Token>,
    /// The place of the others.
    others: Range<usize>,
    /// How often each symbol comes.
    count: [u32; 512],
    /// The number of bits that follow the symbols.
    extra: u32,
    /// The first value of the first block and of the last block.
    ends: (i16, i16),
}

impl Run {
    fn new(tokens: &[Token], from: usize, blocks: &[Block]) -> Run {
        let ends = (blocks.first().map_or(0, |b| b[0]), blocks.last().map_or(0, |b| b[0]));
        let mut run = Run { first: tokens.get(from).copied(), others: tokens.len().min(from + 1)..tokens.len(), count: [0; 512], extra: 0, ends };
        for t in &tokens[from..] {
            run.count[symbol(*t)] += 1;
            run.extra += t >> 25;
        }
        run
    }

    fn change_first(&mut self, new: Token) {
        let old = self.first.replace(new);
        self.remove(old);
        self.count[symbol(new)] += 1;
        self.extra += new >> 25;
    }

    fn remove(&mut self, token: Option<Token>) {
        if let Some(token) = token {
            self.count[symbol(token)] -= 1;
            self.extra -= token >> 25;
        }
    }
}

/// Joins the pieces of a scan where they meet.
fn join(runs: &mut [Run], pieces: &[Piece], scan: Scan) {
    for i in 1..runs.len() {
        let [a, b] = &mut runs[i - 1..=i] else { return };
        let last = pieces[i - 1].0[a.others.clone()].last().copied();
        if scan.from == 0 {
            // The first value of a block is the change from the block before.
            if b.first.is_some() {
                b.change_first(value(0, b.ends.0 - a.ends.1));
            }
        } else if let (Some(x), Some(y)) = (last.or(a.first).and_then(ended), b.first.and_then(ended))
            && x + y <= MOST
        {
            // Blocks without more values on both sides become one row.
            if last.is_some() {
                a.others.end -= 1;
                a.remove(last);
            } else {
                let first = a.first.take();
                a.remove(first);
            }
            b.change_first(end(x + y));
        }
    }
}

/// One scan with its header and its own Huffman table. `index` is its place in the pieces.
fn write_scan(id: u8, scan: Scan, index: usize, pieces: &[Piece]) -> Vec<u8> {
    let mut runs: Vec<Run> = pieces.iter().map(|p| p.1[index].clone()).collect();
    join(&mut runs, pieces, scan);
    let count = std::array::from_fn(|i| runs.iter().map(|r| r.count[i] as u64).sum());
    let mut out = vec![];
    let mut codes = [(0, 0); 512];
    // A scan can have bits without any symbol.
    if count.iter().any(|c| *c > 0) {
        let (lengths, values) = best_table(&count);
        segment(&mut out, 0xC4, &[&[((scan.from > 0) as u8) << 4][..], &lengths, &values].concat());
        codes[..256].copy_from_slice(&code_list(&lengths, &values));
    }
    let level = scan.low | if scan.more { (scan.low + 1) << 4 } else { 0 };
    segment(&mut out, 0xDA, &[1, id, 0, scan.from as u8, scan.to as u8 - 1, level]);
    // The number of bits before each piece says at which bit of a byte it starts.
    let (mut starts, mut bits) = (vec![], 0);
    for r in &runs {
        starts.push(bits);
        bits = (bits + r.extra + r.count.iter().zip(&codes).map(|(n, c)| n * c.1 as u32).sum::<u32>()) % 8;
    }
    let code = |i: usize| {
        let mut bytes = Vec::with_capacity(runs[i].others.len());
        let mut w = Writer::new(&mut bytes);
        w.put(0, starts[i]);
        for t in runs[i].first.iter().chain(&pieces[i].0[runs[i].others.clone()]) {
            let (code, length) = codes[symbol(*t)];
            let size = t >> 25;
            w.put(code << size | t & 0xFFFF, length as u32 + size);
        }
        let rest = w.rest();
        (bytes, rest)
    };
    let coded: Vec<(Vec<u8>, u8)> = (0..runs.len()).into_par_iter().map(code).collect();
    out.reserve(coded.iter().map(|c| c.0.len() + 2).sum());
    // Two pieces share the byte where they meet.
    let mut shared = 0;
    for (bytes, rest) in coded {
        let Some((first, others)) = bytes.split_first() else {
            shared |= rest;
            continue;
        };
        out.push(first | shared);
        if first | shared == 0xFF && *first != 0xFF {
            out.push(0);
        }
        out.extend(others);
        shared = rest;
    }
    if bits > 0 {
        // Ones fill the last byte.
        let last = shared | 0xFF >> bits;
        out.push(last);
        if last == 0xFF {
            out.push(0);
        }
    }
    out
}

/// The number of each part of the picture in the file, with its scans.
type Plans = Vec<(u8, Vec<Scan>)>;

/// Writes all scans of a progressive picture, and the end of the file.
/// `fill` adds the blocks of one of `count` pieces to each part.
fn write_scans(out: &mut Vec<u8>, plans: &Plans, count: usize, fill: impl Fn(usize, &mut [Vec<Block>]) + Sync) {
    let code = |i: usize| -> Piece {
        let (mut list, mut runs) = (TOKENS.take(), vec![]);
        list.clear();
        let mut parts = BLOCKS.take();
        parts.resize(plans.len(), vec![]);
        parts.iter_mut().for_each(|p| p.clear());
        fill(i, &mut parts);
        for ((_, scans), blocks) in plans.iter().zip(&parts) {
            for scan in scans {
                let from = list.len();
                tokens(&mut list, blocks, *scan);
                runs.push(Run::new(&list, from, blocks));
            }
        }
        let tokens = list.clone();
        TOKENS.set(list);
        BLOCKS.set(parts);
        (tokens, runs)
    };
    let pieces: Vec<Piece> = (0..count).into_par_iter().map(code).collect();
    let mut jobs: Vec<_> = plans.iter().flat_map(|(id, scans)| scans.iter().map(|s| (*id, *s))).enumerate().collect();
    // The rough picture comes first, and the finest bits come last.
    jobs.sort_by_key(|(_, (_, s))| (s.from > 0, s.more, std::cmp::Reverse(s.low)));
    let scans: Vec<Vec<u8>> = jobs.into_par_iter().map(|(index, (id, scan))| write_scan(id, scan, index, &pieces)).collect();
    out.reserve(scans.iter().map(Vec::len).sum::<usize>() + 2);
    scans.iter().for_each(|s| out.extend(s));
    out.extend([0xFF, 0xD9]);
}

/// The same for the blocks of each part and its number in the file.
pub fn write_blocks(out: &mut Vec<u8>, blocks: &[(u8, Vec<Block>)]) {
    let count = blocks.iter().map(|b| b.1.len()).max().unwrap_or(0).div_ceil(PIECE).max(1);
    let plans = blocks.par_iter().map(|(id, b)| (*id, plan(&some(b, SAMPLE), b.len()))).collect();
    let fill = |i: usize, parts: &mut [Vec<Block>]| {
        for (part, (_, b)) in parts.iter_mut().zip(blocks) {
            part.extend(b.chunks(b.len().div_ceil(count).max(1)).nth(i).unwrap_or_default());
        }
    };
    write_scans(out, &plans, count, fill);
}

/// The same for parts with a number in the file and a count of blocks, when `fill` can add the blocks of some rows.
pub fn write_rows(out: &mut Vec<u8>, parts: &[(u8, usize)], rows: usize, fill: impl Fn(Range<usize>, &mut [Vec<Block>]) + Sync) {
    let step = rows.div_ceil(32);
    let few = |i: usize| -> Vec<Vec<Block>> {
        let mut all = vec![vec![]; parts.len()];
        fill(i..i + 1, &mut all);
        all.iter().map(|b| some(b, SAMPLE * step / rows)).collect()
    };
    let few: Vec<_> = (0..rows).into_par_iter().step_by(step).map(few).collect();
    // Both colors get the same scans.
    let color = parts.len() == 3 && parts[1].1 == parts[2].1;
    let plan = |i: usize| {
        let own = few.iter().flat_map(|s| if color && i == 1 { &s[1..] } else { &s[i..=i] });
        plan(&own.flat_map(|b| &b[if color && i == 1 { b.len() / 2 } else { 0 }..]).copied().collect::<Vec<_>>(), parts[i].1)
    };
    let mut list: Vec<Vec<Scan>> = (0..if color { 2 } else { parts.len() }).into_par_iter().map(plan).collect();
    if color {
        list.push(list[1].clone());
    }
    let plans = parts.iter().map(|p| p.0).zip(list).collect();
    let largest = parts.iter().map(|p| p.1).max().unwrap_or(0);
    let each = (PIECE * rows / largest.max(1)).max(1);
    write_scans(out, &plans, rows.div_ceil(each), |i, parts| fill(i * each..rows.min((i + 1) * each), parts));
}

/// The number of blocks that the cache of one core holds.
const PIECE: usize = 1 << 12;
/// The number of blocks that show which scans fit the picture.
const SAMPLE: usize = 1 << 11;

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

    let strips = p.h.div_ceil(8 * share);
    // Some blocks of a few strips show which scans fit this picture. Both colors get the same scans.
    let step = strips.div_ceil(16);
    let few = |i: usize| {
        let mut all = vec![vec![]; p.parts];
        p.blocks(i..i + 1, &mut all);
        all.iter().zip([1, 2, 2]).map(|(b, part)| some(b, SAMPLE * step / strips / part)).collect()
    };
    let few: Vec<Vec<Vec<Block>>> = (0..strips).into_par_iter().step_by(step).map(few).collect();
    let part = |parts: Range<usize>, share: usize| {
        let blocks: Vec<Block> = few.iter().flat_map(|s| s[parts.clone()].concat()).collect();
        plan(&blocks, p.w.div_ceil(8 * share) * p.h.div_ceil(8 * share))
    };
    let mut plans = vec![];
    if gray {
        plans.push((0, part(0..1, 1)));
    } else {
        let (light, color) = rayon::join(|| part(0..1, 1), || part(1..3, share));
        plans.extend([(0, light), (1, color.clone()), (2, color)]);
    }
    // Each piece makes its blocks and codes them while they are in the cache.
    let each = (PIECE / (p.w.div_ceil(8) * share)).max(1);
    let fill = |i: usize, parts: &mut [Vec<Block>]| p.blocks(i * each..strips.min((i + 1) * each), parts);
    write_scans(&mut out, &plans, strips.div_ceil(each), fill);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_encoder::{ChromaSubsamplingMethod, ColorType, Encoder, SamplingFactor};

    fn pixels(file: &[u8]) -> Vec<u8> {
        image::load_from_memory(file).unwrap().into_bytes()
    }

    #[test]
    fn same_pixels_as_the_other_encoder() {
        let mut seed = 7u32;
        for (w, h, quality, fine, gray) in [
            (64, 48, 90, true, false),
            (97, 61, 75, false, false),
            (1, 1, 100, false, false),
            (33, 17, 40, true, true),
            (130, 9, 100, true, false),
            (17, 40, 5, false, false),
            // Many pieces, and rows of empty blocks that go over their ends.
            (1500, 900, 80, false, false),
            (2100, 1300, 30, false, true),
        ] {
            let noise = |i: usize| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                // Every second part of a large picture is plain.
                if w > 1000 && i / 500_000 % 2 == 1 { 77 } else { (i / 7 % 256) as u8 ^ (seed >> 27) as u8 }
            };
            let source: Vec<u8> = (0..w * h * if gray { 1 } else { 3 }).map(noise).collect();
            let size = (w as u16, h as u16);
            let mut right = vec![];
            let mut e = Encoder::new(&mut right, quality as u8);
            e.set_optimized_huffman_tables(true);
            e.set_progressive(true);
            e.set_sampling_factor(if fine { SamplingFactor::F_1_1 } else { SamplingFactor::F_2_2 });
            e.set_chroma_subsampling_method(ChromaSubsamplingMethod::Average);
            e.add_app_segment(1, b"Exif\0\0abc".to_vec()).unwrap();
            e.add_icc_profile(&[5; 70000]).unwrap();
            e.encode(&source, size.0, size.1, if gray { ColorType::Luma } else { ColorType::Rgb }).unwrap();
            let own = write(&source, gray, size, quality, fine, Some(b"abc"), Some(&[5; 70000]));
            assert!(pixels(&own) == pixels(&right), "{w} x {h}");
            // Everything before the first Huffman table is the same.
            let start = right.windows(2).position(|m| m == [0xFF, 0xC4]).unwrap();
            assert!(own[..start] == right[..start], "{w} x {h}");
            assert!(w < 200 || own.len() < right.len(), "{} {}", own.len(), right.len());
        }
    }

    #[test]
    fn long_rows_of_empty_blocks() {
        // More empty blocks than one symbol can end, with a few values between them.
        let mut blocks = vec![[0i16; 64]; 100_000];
        blocks[40_000][63] = -100;
        blocks[99_999][5] = 100;
        blocks[70_000][0] = 900;
        let mut file = vec![0xFF, 0xD8];
        segment(&mut file, 0xDB, &[&[0u8][..], &[1; 64]].concat());
        segment(&mut file, 0xC2, &[8, 0x03, 0xE8, 0x19, 0x00, 1, 1, 0x11, 0]);
        write_blocks(&mut file, &[(1, blocks)]);
        let img = image::load_from_memory(&file).unwrap().into_luma8();
        for y in 0..125 {
            for x in 0..800 {
                let plain = (0..64).all(|i| img.get_pixel(x * 8 + i % 8, y * 8 + i / 8)[0] == 128);
                assert!(plain != [40_000, 70_000, 99_999].contains(&(y * 800 + x)), "{x} {y}");
            }
        }
    }
}
