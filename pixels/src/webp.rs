//! Writes WebP files without loss on all cores. The format is VP8L, from RFC 9649.

use rayon::ThreadPool;
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::sync::{LazyLock, Mutex};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Bits in the order of the file, the lowest first.
#[derive(Default)]
struct Bits {
    words: Vec<u32>,
    rest: u64,
    count: u32,
}

impl Bits {
    #[inline(always)]
    fn put(&mut self, value: u32, count: u32) {
        self.rest |= (value as u64) << self.count;
        self.count += count;
        if self.count >= 32 {
            self.words.push(self.rest as u32);
            self.rest >>= 32;
            self.count -= 32;
        }
    }

    fn add(&mut self, other: &Bits) {
        other.words.iter().for_each(|w| self.put(*w, 32));
        self.put(other.rest as u32, other.count);
    }
}

/// A pixel, the number of a pixel in the list of recent colors, or a copy with its length and the code of its distance.
#[derive(Clone, Copy)]
enum Token {
    Pixel(u32),
    Known(u32),
    Copy(u16, u32),
}

// Each group of codes counts its symbols in one list: red, blue, alpha, distances, and then green, lengths and recent colors.
const BLUE: usize = 256;
const ALPHA: usize = 512;
const DISTANCE: usize = 768;
const GREEN: usize = 808;
const LENGTH: usize = GREEN + 256;
const KNOWN: usize = LENGTH + 24;

impl Token {
    /// The number of pixels.
    fn length(&self) -> usize {
        if let Token::Copy(length, _) = self { *length as usize } else { 1 }
    }
}

/// The number of symbols in the list of a group, with `1 << bits` recent colors or none.
fn slots(bits: u32) -> usize {
    if bits > 0 { KNOWN + (1 << bits) } else { KNOWN }
}

/// The five codes of a group in the order of the file, as parts of its list.
fn parts(slots: usize) -> [std::ops::Range<usize>; 5] {
    [GREEN..slots, 0..BLUE, BLUE..ALPHA, ALPHA..DISTANCE, DISTANCE..GREEN]
}

/// The code of a length or a distance, with the number and the value of the bits that follow it.
#[inline(always)]
fn prefix(value: u32) -> (usize, u32, u32) {
    let v = value - 1;
    if v < 4 {
        return (v as usize, 0, 0);
    }
    let more = 30 - v.leading_zeros();
    ((2 * more + (v >> more)) as usize, more, v & ((1 << more) - 1))
}

/// The number of bits that follow the code of a length or a distance.
fn more_bits(code: u32) -> u32 {
    (code / 2).saturating_sub(1)
}

/// Gives the symbols of a token to `f`: the place in the list, and the bits that follow the code.
#[inline(always)]
fn symbols(token: Token, mut f: impl FnMut(usize, u32, u32)) {
    match token {
        Token::Pixel(p) => {
            f(GREEN + (p >> 8 & 255) as usize, 0, 0);
            f((p >> 16 & 255) as usize, 0, 0);
            f(BLUE + (p & 255) as usize, 0, 0);
            f(ALPHA + (p >> 24) as usize, 0, 0);
        }
        Token::Known(n) => f(KNOWN + n as usize, 0, 0),
        Token::Copy(length, distance) => {
            for (first, value) in [(LENGTH, length as u32), (DISTANCE, distance)] {
                let (code, count, more) = prefix(value);
                f(first + code, count, more);
            }
        }
    }
}

/// The place of a color in the list of recent colors, which has `1 << bits` places.
#[inline(always)]
fn place(color: u32, bits: u32) -> u32 {
    color.wrapping_mul(0x1E35A7BD) >> (32 - bits)
}

/// The price of one bit. Prices are whole numbers.
const BIT: f32 = 32.0;

/// The bits of a symbol that occurs `n` times. The other numbers are the count of all symbols and of the most frequent one.
/// No code is shorter than one bit, so a symbol that is more frequent than all others leaves one bit more to them.
#[inline(always)]
fn price(n: u32, total: u32, most: u32) -> f32 {
    match () {
        _ if n == total => 0.0,
        _ if most * 2 <= total => (total as f32 / n as f32).log2(),
        _ if n == most => 1.0,
        _ => 1.0 + ((total - most) as f32 / n as f32).log2(),
    }
}

/// The price of each symbol, from how often it occurs.
fn prices(count: &[u32]) -> Vec<u32> {
    let mut all = vec![0; count.len()];
    for part in parts(count.len()) {
        let (total, most) = count[part.clone()].iter().fold((0, 0), |(t, m), n| (t + n, m.max(*n)));
        let rare = if total == 0 { 6.0 } else { (total as f32).log2() + 2.0 };
        for (to, n) in all[part.clone()].iter_mut().zip(&count[part]) {
            *to = (if *n == 0 { rare } else { price(*n, total, most) } * BIT) as u32;
        }
    }
    all
}

/// A count times its logarithm. Small counts are looked up.
#[inline(always)]
fn times_log(n: u32) -> f32 {
    static SMALL: LazyLock<Vec<f32>> = LazyLock::new(|| (0..4096).map(|n| if n == 0 { 0.0 } else { n as f32 * (n as f32).log2() }).collect());
    SMALL.get(n as usize).copied().unwrap_or_else(|| n as f32 * (n as f32).log2())
}

/// The number of bits that the symbols and their codes take, about.
fn weight(count: &[u32]) -> f32 {
    weight_of(count.len(), |i| count[i])
}

/// The same for the counts that `count` gives. The prices of `price`, added up.
#[inline(always)]
fn weight_of(slots: usize, count: impl Fn(usize) -> u32) -> f32 {
    let part = |range: std::ops::Range<usize>| {
        let (mut total, mut most, mut kinds, mut logs) = (0, 0, 0, 0.0);
        for n in range.map(&count) {
            total += n;
            most = most.max(n);
            kinds += (n > 0) as u32;
            logs += times_log(n);
        }
        let symbols = if most * 2 <= total { times_log(total) - logs } else { total as f32 + times_log(total - most) - (logs - times_log(most)) };
        if kinds < 2 { 4.0 } else { symbols + 20.0 + 6.0 * kinds as f32 }
    };
    let more = |first: usize, end: usize| (first..end).zip(0..).map(|(i, code)| count(i) as f32 * more_bits(code) as f32).sum::<f32>();
    parts(slots).into_iter().map(part).sum::<f32>() + more(LENGTH, KNOWN) + more(DISTANCE, GREEN)
}

/// The code lengths for these counts. No code is longer than `limit` bits.
fn lengths(count: &[u32], limit: u8) -> Vec<u8> {
    let mut least = 1;
    loop {
        // The rarest two join until one is left. Joined ones come out in order, so two queues are enough.
        let mut single: Vec<(u32, usize)> = count.iter().enumerate().filter(|c| *c.1 > 0).map(|(i, n)| ((*n).max(least), i)).collect();
        single.sort_unstable();
        let n = single.len();
        let mut size: Vec<u32> = single.iter().map(|s| s.0).collect();
        let mut above = vec![0; (2 * n).max(1) - 1];
        let (mut a, mut b) = (0, n);
        for new in n..above.len() {
            let mut sum = 0;
            for _ in 0..2 {
                let next = if a < n && (b >= new || size[a] <= size[b]) { &mut a } else { &mut b };
                sum += size[*next];
                above[*next] = new;
                *next += 1;
            }
            size.push(sum);
        }
        let mut depth = vec![0u8; above.len()];
        for i in (0..above.len().saturating_sub(1)).rev() {
            depth[i] = depth[above[i]].saturating_add(1);
        }
        if depth.iter().all(|d| *d <= limit) {
            let mut all = vec![0; count.len()];
            single.iter().zip(depth).for_each(|((_, i), d)| all[*i] = d.max(1));
            return all;
        }
        least *= 2;
    }
}

/// The code of each symbol, turned around for the file. A symbol that is alone needs no bits.
fn codes(lengths: &[u8]) -> Vec<(u32, u32)> {
    let alone = lengths.iter().filter(|l| **l > 0).count() < 2;
    let mut next = [0u32; 17];
    for l in 1..16 {
        next[l + 1] = (next[l] + lengths.iter().filter(|x| **x as usize == l).count() as u32) << 1;
    }
    let code = |l: &u8| {
        if *l == 0 || alone {
            return (0, 0);
        }
        let code = next[*l as usize];
        next[*l as usize] += 1;
        (code.reverse_bits() >> (32 - *l as u32), *l as u32)
    };
    lengths.iter().map(code).collect()
}

/// Writes the code lengths of one code. Returns the code.
fn write_code(out: &mut Bits, count: &[u32]) -> Vec<(u32, u32)> {
    let used: Vec<u32> = (0..count.len() as u32).filter(|i| count[*i as usize] > 0).take(3).collect();
    let lengths = lengths(count, 15);
    if used.len() < 3 && used.iter().all(|i| *i < 256) {
        let first = used.first().copied().unwrap_or(0);
        out.put(1 | (used.len() as u32).saturating_sub(1) << 1 | (first > 1) as u32 * 4, 3);
        out.put(first, if first > 1 { 8 } else { 1 });
        used.iter().skip(1).for_each(|i| out.put(*i, 8));
        return codes(&lengths);
    }
    // Runs of the same length: the symbol, and the bits that follow it.
    let mut runs: Vec<(usize, u32, u32)> = vec![];
    let mut before = 8;
    for run in lengths.chunk_by(|a, b| a == b) {
        let (l, mut n) = (run[0], run.len());
        if l > 0 && l != before {
            runs.push((l as usize, 0, 0));
            before = l;
            n -= 1;
        }
        while n > 0 {
            let (symbol, least, most, bits) = match (l, n) {
                (0, 11..) => (18, 11, 138, 7),
                (0, 3..) => (17, 3, 10, 3),
                (1.., 3..) => (16, 3, 6, 2),
                _ => (l as usize, 1, 1, 0),
            };
            let took = n.min(most);
            runs.push((symbol, bits, (took - least) as u32));
            n -= took;
        }
    }
    let mut count = [0; 19];
    runs.iter().for_each(|r| count[r.0] += 1);
    let sizes = self::lengths(&count, 7);
    const ORDER: [usize; 19] = [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    let last = ORDER.iter().rposition(|i| sizes[*i] > 0).unwrap_or(0).max(3) + 1;
    out.put((last as u32 - 4) << 1, 5);
    ORDER[..last].iter().for_each(|i| out.put(sizes[*i] as u32, 3));
    out.put(0, 1);
    let short = codes(&sizes);
    for (symbol, bits, more) in runs {
        out.put(short[symbol].0, short[symbol].1);
        out.put(more, bits);
    }
    codes(&lengths)
}

/// The most pixels that one copy holds, and how far back it reaches.
const LONGEST: usize = 4096;
const FARTHEST: usize = (1 << 20) - 120;
/// The last length of each length code. Between them, a longer copy costs the same.
const ENDS: [usize; 24] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1536, 2048, 3072, 4096];

/// In copies longer than this, the one that started a pixel earlier is the better one.
const LONG: usize = 32;

/// One picture of the file, and how to code it.
struct Layer<'a> {
    px: &'a [u32],
    w: usize,
    /// The number of pixels that one thread codes. They are whole rows of tiles.
    strip: usize,
    /// Tiles of `1 << tile` pixels on a side share a group of codes.
    tile: u32,
    /// The code of each near distance: at `[y][x + 7]` for `x` pixels to the left and `y` rows up.
    near: [[u32; 16]; 8],
}

impl<'a> Layer<'a> {
    fn new(px: &'a [u32], w: usize, tile: u32) -> Layer<'a> {
        let row = w << tile;
        let mut spots: Vec<(i32, i32)> = (0..8).flat_map(|y| (-7..9).map(move |x| (x, y))).filter(|(x, y)| *y > 0 || *x > 0).collect();
        spots.sort_by_key(|(x, y)| (x * x + y * y, x.abs(), *x < 0));
        let mut near = [[0; 16]; 8];
        spots.iter().zip(1..).for_each(|((x, y), code)| near[*y as usize][(x + 7) as usize] = code);
        Layer { px, w, strip: ((1 << 18) / row).max(1) * row, tile, near }
    }

    /// The code of a distance.
    fn distance(&self, back: usize) -> u32 {
        let (x, y) = (back % self.w, back / self.w);
        match () {
            _ if x <= 8 && y < 8 => self.near[y][x + 7],
            _ if x + 7 >= self.w && y < 7 => self.near[y + 1][x + 7 - self.w],
            _ => back as u32 + 120,
        }
    }

    /// The tile of a pixel.
    fn tile_at(&self, i: usize) -> usize {
        ((i / self.w) >> self.tile) * self.w.div_ceil(1 << self.tile) + ((i % self.w) >> self.tile)
    }

    /// How many pixels from `i` on are the same as those `back` pixels before, up to `most`.
    #[inline(always)]
    fn same(&self, i: usize, back: usize, most: usize) -> usize {
        let (a, b) = (&self.px[i..i + most], &self.px[i - back..i - back + most]);
        // Whole blocks compare faster than single pixels.
        let whole = a.chunks_exact(8).zip(b.chunks_exact(8)).take_while(|(a, b)| a == b).count() * 8;
        whole + a[whole..].iter().zip(&b[whole..]).take_while(|(a, b)| a == b).count()
    }

    /// The longest copy that can start at each pixel: how far back it is, and its length.
    fn finds(&self) -> Vec<(u32, u32)> {
        let n = self.px.len();
        // The place before each one that starts with the same three pixels, plus 1.
        let size = n.ilog2().clamp(10, 22);
        let mut keys = vec![0u32; n];
        keys.par_chunks_mut(self.strip).enumerate().for_each(|(s, keys)| {
            let mut run = 0;
            for (i, key) in (s * self.strip..n.saturating_sub(2)).zip(keys) {
                // Inside a run of one color, only runs of the same length are worth a look.
                run = if run > 1 { run - 1 } else { self.px[i..].iter().take(LONGEST).take_while(|p| **p == self.px[i]).count() };
                let (a, b) = if run > 2 { (run as u32, !0) } else { (self.px[i + 1], self.px[i + 2]) };
                *key = self.px[i].wrapping_mul(0x9E3779B1).wrapping_add(a).wrapping_mul(0x85EBCA6B).wrapping_add(b).wrapping_mul(0xC2B2AE35) >> (32 - size);
            }
        });
        // Each thread follows the keys that start with its own bits.
        let before: Vec<AtomicU32> = (0..n).into_par_iter().map(|_| AtomicU32::new(0)).collect();
        let shares = if n > 1 << 16 { 8 } else { 1 };
        (0..shares).into_par_iter().for_each(|share| {
            let mut last = vec![0u32; (1 << size) / shares];
            for (i, key) in keys[..n.saturating_sub(2)].iter().enumerate().filter(|k| *k.1 as usize % shares == share) {
                before[i].store(std::mem::replace(&mut last[*key as usize / shares], i as u32 + 1), Relaxed);
            }
        });
        drop(keys);
        let mut all = vec![(0, 0); n];
        all.par_chunks_mut(self.strip).enumerate().for_each(|(s, found)| {
            let (first, end) = (s * self.strip, s * self.strip + found.len());
            let (mut best, mut idle) = ((0, 0), 0);
            for i in (first..end).rev() {
                let most = (end - i).min(LONGEST);
                // The copy that starts one pixel later may start here too.
                let (mut back, mut length) = best;
                if length > 0 && i >= back && self.px[i] == self.px[i - back] {
                    length = (length + 1).min(most);
                } else {
                    (back, length) = (0, 0);
                }
                let (mut at, mut tries) = (before[i].load(Relaxed) as usize, 0);
                while at > 0 && i + 1 - at <= FARTHEST && tries < 16 >> (idle / 128).min(4) && length < most.min(128) {
                    let from = i + 1 - at;
                    if self.px[i + length] == self.px[i + length - from] {
                        let new = self.same(i, from, most);
                        if new > length {
                            // Where nothing is found for a while, the next pixels get fewer tries.
                            idle = if new > 2 { 0 } else { idle };
                            (back, length) = (from, new);
                        }
                    }
                    at = before[at - 1].load(Relaxed) as usize;
                    tries += 1;
                }
                idle += 1;
                best = (back, length);
                found[i - first] = (back as u32, length as u32);
            }
        });
        all
    }

    /// The cheapest tokens for the pixels of one strip. `known` tells which pixels are in the list of recent colors.
    fn parse(&self, s: usize, finds: &[(u32, u32)], groups: &[Vec<u32>], group: &[u16], known: &[bool], bits: u32) -> Vec<Token> {
        let first = s * self.strip;
        let px = &self.px[first..(first + self.strip).min(self.px.len())];
        let n = px.len();
        let near = [1, self.w, self.w + 1, self.w.max(2) - 1, 2, 2 * self.w];
        // How long a copy from each near place would be.
        let mut runs = vec![[0u16; 6]; n + 1];
        for i in (0..n).rev() {
            for (k, back) in near.into_iter().enumerate() {
                if first + i >= back && px[i] == self.px[first + i - back] {
                    runs[i][k] = (runs[i + 1][k] + 1).min(LONGEST as u16);
                }
            }
        }
        let copy = |group: &[u32], first: usize, value: u32| {
            let (code, more, _) = prefix(value);
            group[first + code] + more * BIT as u32
        };
        // The prices that each group has for the near places and for the lengths.
        let codes = near.map(|b| self.distance(b));
        let sums: Vec<_> = groups.iter().map(|g| (codes.map(|c| copy(g, DISTANCE, c)), ENDS.map(|l| copy(g, LENGTH, l as u32)))).collect();
        let mut price = vec![u32::MAX; n + 1];
        let mut step = vec![(1u32, 0u32); n + 1];
        price[0] = 0;
        let (mut own, mut x) = (0, 0);
        let mut far = (0, 0);
        for i in 0..n {
            // Every strip starts at the first pixel of a row.
            if x & ((1 << self.tile) - 1) == 0 {
                own = group[self.tile_at(first + i)] as usize;
            }
            x = if x + 1 == self.w { 0 } else { x + 1 };
            let (g, (places, ends)) = (&groups[own], &sums[own]);
            let mut pixel = 0;
            let token = if known[first + i] { Token::Known(place(px[i], bits)) } else { Token::Pixel(px[i]) };
            symbols(token, |slot, _, _| pixel += g[slot]);
            let now = price[i];
            let mut go = |length: usize, back: usize, cost: u32| {
                let cost = now.saturating_add(cost);
                if cost < price[i + length] {
                    price[i + length] = cost;
                    step[i + length] = (length as u32, back as u32);
                }
            };
            go(1, 0, pixel);
            let mut reach = |back: usize, most: usize, place: u32| {
                for (l, end) in ENDS.iter().zip(ends).take_while(|e| *e.0 < most) {
                    go(*l, back, place + end);
                }
                go(most, back, place + copy(g, LENGTH, most as u32));
            };
            let mut best = (u32::MAX, 0);
            for k in 0..6 {
                let length = runs[i][k] as usize;
                if length <= best.1 && places[k] >= best.0 {
                    continue;
                }
                if length > best.1 {
                    best = (places[k], length);
                }
                if length > 0 && !(length > LONG && i > 0 && runs[i - 1][k] as usize == length + 1) {
                    reach(near[k], length, places[k]);
                }
            }
            let (back, length) = finds[first + i];
            if length > 2 && length as usize > best.1 && !(length > LONG as u32 && i > 0 && finds[first + i - 1] == (back, length + 1)) {
                if back != far.0 {
                    far = (back, self.distance(back as usize));
                }
                reach(back as usize, length as usize, copy(g, DISTANCE, far.1));
            }
        }
        let mut tokens = vec![];
        let mut i = n;
        while i > 0 {
            let (length, back) = step[i];
            i -= length as usize;
            tokens.push(match back {
                0 if known[first + i] => Token::Known(place(px[i], bits)),
                0 => Token::Pixel(px[i]),
                _ => Token::Copy(length as u16, self.distance(back as usize)),
            });
        }
        tokens.reverse();
        tokens
    }

    /// Which pixels are in a list of recent colors with this many bits.
    fn known(&self, bits: u32) -> Vec<bool> {
        if bits == 0 {
            return vec![false; self.px.len()];
        }
        let mut list = vec![0; 1 << bits];
        self.px.iter().map(|p| std::mem::replace(&mut list[place(*p, bits) as usize], *p) == *p).collect()
    }

    /// The symbols of each tile and how often they occur.
    fn count(&self, tokens: &[Vec<Token>], slots: usize) -> Vec<Vec<(u16, u32)>> {
        let wide = self.w.div_ceil(1 << self.tile);
        let strip = |(s, tokens): (usize, &Vec<Token>)| {
            let rows = self.strip.min(self.px.len() - s * self.strip).div_ceil(self.w << self.tile);
            let mut all = Vec::with_capacity(rows * wide);
            let mut count = vec![0u32; wide * slots];
            // One bit for each place in the lists that is not 0.
            let words = slots.div_ceil(64);
            let mut used = vec![0u64; wide * words];
            let mut tokens = tokens.iter();
            let mut i = s * self.strip;
            for row in 1..=rows {
                let end = s * self.strip + row * (self.w << self.tile);
                let skip = self.tile_at(end - 1) + 1 - wide;
                while i < end.min(self.px.len()) {
                    let Some(t) = tokens.next() else { break };
                    let x = self.tile_at(i) - skip;
                    symbols(*t, |slot, _, _| {
                        count[x * slots + slot] += 1;
                        used[x * words + slot / 64] |= 1 << (slot % 64);
                    });
                    i += t.length();
                }
                for (count, used) in count.chunks_mut(slots).zip(used.chunks_mut(words)) {
                    let mut tile = vec![];
                    for (first, word) in (0..).step_by(64).zip(used) {
                        while *word != 0 {
                            let slot = first + word.trailing_zeros() as usize;
                            tile.push((slot as u16, std::mem::take(&mut count[slot])));
                            *word &= *word - 1;
                        }
                    }
                    all.push(tile);
                }
            }
            all
        };
        tokens.par_iter().enumerate().map(strip).collect::<Vec<_>>().concat()
    }

    /// True if pixels hardly ever repeat, as in a photo. Copies and recent colors do not help there.
    fn rough(&self) -> bool {
        let n = self.px.len();
        if n < 1 << 16 {
            return false;
        }
        let three = |i: usize| [self.px[i], self.px[i + 1], self.px[i + 2]];
        // Three pixels in a row that are the same as those to the left or above.
        let near = (self.w..n - 2).into_par_iter().step_by(7).filter(|i| three(*i) == three(i - 1) || three(*i) == three(i - self.w)).count();
        if near * 7 * 50 > n {
            return false;
        }
        // Eight in a row that come again anywhere, for some places.
        let step = n / 2048;
        let some: FxHashMap<[u32; 3], usize> = (step..n - 8).step_by(step).map(|i| (three(i), i)).collect();
        let mut starts = vec![0u64; 1 << 10];
        let bit = |p: u32| ((p.wrapping_mul(0x9E3779B1) >> 16) as usize / 64, 1u64 << (p.wrapping_mul(0x9E3779B1) >> 16 & 63));
        some.keys().map(|t| bit(t[0])).for_each(|(word, bit)| starts[word] |= bit);
        let found = |i: &usize| {
            let (word, bit) = bit(self.px[*i]);
            starts[word] & bit != 0 && some.get(&three(*i)).is_some_and(|at| at != i && self.px[*at..at + 8] == self.px[*i..i + 8])
        };
        (0..n - 8).into_par_iter().filter(found).count() < 40
    }

    /// True if a list of recent colors makes the picture smaller. That is so if two pixels share their color and differ only
    /// in brightness, as in most pictures that come from AVIF.
    fn known_helps(&self) -> bool {
        let sizes: Vec<f32> = [0, 3, 6, 9].into_par_iter().map(|bits| self.size_with(bits)).collect();
        sizes[1..].iter().any(|s| *s < sizes[0] * 0.998)
    }

    /// About how many bits the picture takes with a list of recent colors and without copies.
    fn size_with(&self, bits: u32) -> f32 {
        let known = self.known(bits);
        let count = |mut all: Vec<u32>, (px, known): (&[u32], &[bool])| {
            for (p, k) in px.iter().zip(known) {
                symbols(if *k { Token::Known(place(*p, bits)) } else { Token::Pixel(*p) }, |slot, _, _| all[slot] += 1);
            }
            all
        };
        let add = |a: Vec<u32>, b: Vec<u32>| a.iter().zip(&b).map(|(a, b)| a + b).collect();
        let new = || vec![0; slots(bits)];
        weight(&self.px.par_chunks(1 << 18).zip(known.par_chunks(1 << 18)).fold(new, count).reduce(new, add))
    }

    /// The symbols of each tile, if every pixel stands for itself.
    fn count_pixels(&self) -> Vec<Vec<(u16, u32)>> {
        let side = 1 << self.tile;
        let row = |rows: &[u32]| -> Vec<Vec<(u16, u32)>> {
            let mut count = vec![0u32; LENGTH];
            let tile = |x: usize| {
                let mut used = [0u64; LENGTH.div_ceil(64)];
                for line in rows.chunks(self.w) {
                    for p in &line[x * side..((x + 1) * side).min(self.w)] {
                        symbols(Token::Pixel(*p), |slot, _, _| {
                            count[slot] += 1;
                            used[slot / 64] |= 1 << (slot % 64);
                        });
                    }
                }
                let mut tile = Vec::with_capacity(used.iter().map(|w| w.count_ones() as usize).sum());
                for (first, mut word) in (0..).step_by(64).zip(used) {
                    while word != 0 {
                        let slot = first + word.trailing_zeros() as usize;
                        tile.push((slot as u16, std::mem::take(&mut count[slot])));
                        word &= word - 1;
                    }
                }
                tile
            };
            (0..self.w.div_ceil(side)).map(tile).collect()
        };
        self.px.par_chunks(self.w * side).map(row).collect::<Vec<_>>().concat()
    }

    /// Writes the picture without copies.
    fn write_pixels(&self, out: &mut Bits) {
        let tiles = self.count_pixels();
        let (_, groups) = gather(&tiles, vec![sum(tiles.iter(), KNOWN)]);
        let (group, groups) = gather(&tiles, groups);
        drop(tiles);
        out.put(0, 1);
        let codes = self.write_codes(out, &group, &groups, KNOWN);
        let wide = self.w.div_ceil(1 << self.tile);
        let piece = |(row, lines): (usize, &[u32])| {
            let mut out = Bits::default();
            for line in lines.chunks(self.w) {
                for (part, g) in line.chunks(1 << self.tile).zip(&group[row * wide..]) {
                    let own = &codes[*g as usize];
                    for p in part {
                        symbols(Token::Pixel(*p), |slot, _, _| out.put(own[slot].0, own[slot].1));
                    }
                }
            }
            out
        };
        let pieces: Vec<Bits> = self.px.par_chunks(self.w << self.tile).enumerate().map(piece).collect();
        pieces.iter().for_each(|p| out.add(p));
    }

    /// Writes which group each tile uses, and the codes of the groups. Returns the codes.
    fn write_codes(&self, out: &mut Bits, group: &[u16], groups: &[Vec<u32>], slots: usize) -> Vec<Vec<(u32, u32)>> {
        out.put((groups.len() > 1) as u32, 1);
        if groups.len() > 1 {
            out.put(self.tile - 2, 3);
            let numbers: Vec<u32> = group.iter().map(|g| 0xFF000000 | (*g as u32) << 8).collect();
            Layer::new(&numbers, self.w.div_ceil(1 << self.tile), 4).look().write(out, false);
        }
        group_codes(out, groups, slots)
    }

    /// The first look at the picture. It finds the copies and the best list of recent colors.
    fn look(self) -> Look<'a> {
        let finds = self.finds();
        // It starts without a list of recent colors, and prices as if there were no copies.
        let mut count = vec![0; KNOWN];
        self.px.iter().for_each(|p| symbols(Token::Pixel(*p), |slot, _, _| count[slot] += 1));
        let mut price = prices(&count);
        price[LENGTH..].iter_mut().enumerate().for_each(|(i, p)| *p = ((4.0 + i as f32 / 3.0) * BIT) as u32);
        price[DISTANCE..GREEN].fill((5.0 * BIT) as u32);
        let group = vec![0; self.tile_at(self.px.len() - 1) + 1];
        let tokens = self.parse_all(&finds, &[price], &group, &self.known(0), 0);
        let try_list = |bits: u32| {
            let mut count = vec![0; slots(bits)];
            let mut list = vec![0; 1 << bits];
            let (mut i, mut at) = (0, 0);
            for (s, t) in tokens.iter().enumerate().step_by(tokens.len().div_ceil(4)).flat_map(|(s, t)| t.iter().map(move |t| (s, t))) {
                if s != at {
                    (at, i) = (s, s * self.strip);
                }
                let length = t.length();
                let mut found = false;
                if bits > 0 {
                    for p in &self.px[i..i + length] {
                        found = std::mem::replace(&mut list[place(*p, bits) as usize], *p) == *p;
                    }
                }
                let t = if length == 1 && found { Token::Known(place(self.px[i], bits)) } else { *t };
                symbols(t, |slot, _, _| count[slot] += 1);
                i += length;
            }
            (weight(&count) as u64, bits, count)
        };
        let (size, bits, count) = (0..11).into_par_iter().map(try_list).min_by_key(|t| (t.0, t.1)).unwrap();
        Look { layer: self, finds, bits, count, group, size }
    }

    /// The tokens of all strips.
    fn parse_all(&self, finds: &[(u32, u32)], groups: &[Vec<u32>], group: &[u16], known: &[bool], bits: u32) -> Vec<Vec<Token>> {
        (0..self.px.len().div_ceil(self.strip)).into_par_iter().map(|s| self.parse(s, finds, groups, group, known, bits)).collect()
    }
}

/// What the first look at a picture found out.
struct Look<'a> {
    layer: Layer<'a>,
    finds: Vec<(u32, u32)>,
    /// The size of the list of recent colors, as a power of 2, or 0 for none.
    bits: u32,
    count: Vec<u32>,
    group: Vec<u16>,
    /// The number of bits that the picture takes, about.
    size: u64,
}

impl Look<'_> {
    /// Writes the picture. `grouped` is false for the small pictures inside a file, which have one group of codes.
    fn write(self, out: &mut Bits, grouped: bool) {
        let Look { layer, finds, bits, count, mut group, .. } = self;
        let known = layer.known(bits);
        let slots = slots(bits);
        let (mut groups, mut best) = (vec![count], (f32::MAX, vec![], vec![], vec![]));
        // A third round saves about 0.2%. It is only worth its time in large pictures.
        for _ in 0..if grouped && layer.px.len() > 4_000_000 { 3 } else { 2 } {
            let price: Vec<_> = groups.iter().map(|c| prices(c)).collect();
            let tokens = layer.parse_all(&finds, &price, &group, &known, bits);
            let tiles = layer.count(&tokens, slots);
            if grouped {
                (group, groups) = gather(&tiles, groups);
            } else {
                groups = vec![sum(tiles.iter(), slots)];
            }
            let size = groups.iter().map(|g| weight(g)).sum::<f32>();
            if size < best.0 {
                best = (size, tokens, group.clone(), groups.clone());
            }
        }

        let (_, tokens, group, groups) = best;
        out.put((bits > 0) as u32 | bits << 1, if bits > 0 { 5 } else { 1 });
        let codes = if grouped { layer.write_codes(out, &group, &groups, slots) } else { group_codes(out, &groups, slots) };
        let piece = |(s, tokens): (usize, &Vec<Token>)| {
            let mut out = Bits::default();
            let mut i = s * layer.strip;
            for t in tokens {
                let own = &codes[group[layer.tile_at(i)] as usize];
                symbols(*t, |slot, count, more| {
                    out.put(own[slot].0, own[slot].1);
                    out.put(more, count);
                });
                i += t.length();
            }
            out
        };
        let pieces: Vec<Bits> = tokens.par_iter().enumerate().map(piece).collect();
        pieces.iter().for_each(|p| out.add(p));
    }
}

/// Writes the codes of all groups and returns them.
fn group_codes(out: &mut Bits, groups: &[Vec<u32>], slots: usize) -> Vec<Vec<(u32, u32)>> {
    let one = |count: &Vec<u32>| {
        let mut all = vec![(0, 0); slots];
        for part in parts(slots) {
            let code = write_code(out, &count[part.clone()]);
            all[part].copy_from_slice(&code);
        }
        all
    };
    groups.iter().map(one).collect()
}

/// The counts of some tiles together.
fn sum<'a>(tiles: impl Iterator<Item = &'a Vec<(u16, u32)>>, slots: usize) -> Vec<u32> {
    let mut all = vec![0; slots];
    tiles.flatten().for_each(|(slot, n)| all[*slot as usize] += n);
    all
}

/// Puts tiles that are alike into one group. Returns the group of each tile, and the counts of each group.
/// `all` are the groups so far. If there is only one, this looks for new ones.
fn gather(tiles: &[Vec<(u16, u32)>], mut all: Vec<Vec<u32>>) -> (Vec<u16>, Vec<Vec<u32>>) {
    let slots = all[0].len();
    let cost = |tile: &[(u16, u32)], price: &[u32]| tile.iter().map(|(slot, n)| price[*slot as usize] as u64 * *n as u64).sum::<u64>();
    let every: Vec<&Vec<(u16, u32)>> = tiles.iter().collect();
    let nearest = |tiles: &[&Vec<(u16, u32)>], price: &[Vec<u32>]| -> Vec<u16> {
        let near = |t: &&Vec<(u16, u32)>| (0..price.len()).min_by_key(|g| cost(t, &price[*g])).unwrap_or(0) as u16;
        tiles.par_iter().map(near).collect()
    };
    let counts = |tiles: &[&Vec<(u16, u32)>], group: &[u16], n: usize| -> Vec<Vec<u32>> {
        let count = |g: usize| sum(tiles.iter().zip(group).filter(|t| *t.1 as usize == g).map(|t| *t.0), slots);
        (0..n).into_par_iter().map(count).filter(|c| c.iter().any(|n| *n > 0)).collect()
    };
    let settle = |tiles: &[&Vec<(u16, u32)>], all: &mut Vec<Vec<u32>>, times: usize| {
        for _ in 0..times {
            let group = nearest(tiles, &all.iter().map(|c| prices(c)).collect::<Vec<_>>());
            *all = counts(tiles, &group, all.len());
        }
    };
    if all.len() > 1 {
        settle(&every, &mut all, 1);
    } else {
        // A new group starts with the tile that loses most in the groups so far. Some of the tiles are enough to find them.
        let step = tiles.len().div_ceil(4000);
        let some: Vec<_> = tiles.iter().step_by(step).collect();
        let alone: Vec<u64> = some.par_iter().map(|t| cost(t, &prices(&sum(std::iter::once(*t), slots)))).collect();
        let mut price = vec![prices(&all[0])];
        let mut best: Vec<u64> = some.par_iter().map(|t| cost(t, &price[0])).collect();
        while price.len() < 48 {
            let loss = |i: usize| best[i].saturating_sub(alone[i]);
            let Some(worst) = (0..some.len()).max_by_key(|i| loss(*i)).filter(|i| loss(*i) > 100 * BIT as u64) else { break };
            let new = prices(&sum(std::iter::once(some[worst]), slots));
            best.par_iter_mut().zip(&some).for_each(|(b, t)| *b = (*b).min(cost(t, &new)));
            price.push(new);
        }
        all = counts(&some, &nearest(&some, &price), price.len());
        settle(&some, &mut all, 3);
        // These tiles stand for all of them.
        all.as_mut_slice().iter_mut().flatten().for_each(|n| *n *= step as u32);
        // Two groups become one if that saves more bits in the codes than it costs in the symbols.
        let joined = |a: &[u32], b: &[u32]| a.iter().zip(b).map(|(a, b)| a + b).collect::<Vec<u32>>();
        let mut own: Vec<f32> = all.iter().map(|c| weight(c)).collect();
        let gain = |all: &[Vec<u32>], own: &[f32], a: usize, b: usize| own[a] + own[b] - weight_of(slots, |i| all[a][i] + all[b][i]);
        let mut gains: Vec<Vec<f32>> = (0..all.len()).into_par_iter().map(|a| (0..a).map(|b| gain(&all, &own, a, b)).collect()).collect();
        loop {
            let pairs = gains.iter().enumerate().flat_map(|(a, row)| row.iter().enumerate().map(move |(b, g)| (*g, a, b)));
            let Some((_, a, b)) = pairs.filter(|p| p.0 > 0.0).max_by(|x, y| x.0.total_cmp(&y.0)) else { break };
            all[b] = joined(&all[a], &all[b]);
            own[b] = weight(&all[b]);
            all.remove(a);
            own.remove(a);
            gains.remove(a);
            gains.iter_mut().skip(a).for_each(|row| {
                row.remove(a);
            });
            let new: Vec<f32> = (0..all.len()).into_par_iter().map(|c| if c == b { 0.0 } else { gain(&all, &own, b, c) }).collect();
            for (c, g) in new.into_iter().enumerate().filter(|(c, _)| *c != b) {
                gains[b.max(c)][b.min(c)] = g;
            }
        }
    }
    let mut group = nearest(&every, &all.iter().map(|c| prices(c)).collect::<Vec<_>>());
    // The groups get their numbers in the order in which the picture uses them.
    let mut order: Vec<u16> = vec![];
    for i in 0..group.len() {
        // A tile that copies cover has no symbols of its own. It stays with the tile before it.
        if tiles[i].is_empty() {
            group[i] = group[i - 1];
            continue;
        }
        let g = &mut group[i];
        let new = order.iter().position(|o| o == g).unwrap_or_else(|| {
            order.push(*g);
            order.len() - 1
        });
        *g = new as u16;
    }
    let all = counts(&every, &group, order.len());
    (group, all)
}

/// The mean of two colors, rounded down.
#[inline(always)]
fn mean(a: u32, b: u32) -> u32 {
    (((a ^ b) & 0xFEFEFEFE) >> 1) + (a & b)
}

/// Takes one color from another, each of the four parts for itself.
#[inline(always)]
fn less(a: u32, b: u32) -> u32 {
    const HALF: u32 = 0x00FF00FF;
    let two = |a: u32, b: u32| ((a & HALF) | !HALF).wrapping_sub(b & HALF) & HALF;
    two(a, b) | two(a >> 8, b >> 8) << 8
}

/// Makes a color from its four parts. `f` gets the number of bits before each part.
#[inline(always)]
fn each(f: impl Fn(i32) -> i32) -> u32 {
    (0..4).fold(0, |all, c| all | (f(c * 8).clamp(0, 255) as u32) << (c * 8))
}

#[inline(always)]
fn part(v: u32, shift: i32) -> i32 {
    (v >> shift & 255) as i32
}

/// What the format expects for a pixel in each of its 14 ways, from the pixels to the left, above, above to the right and above to the left.
#[inline(always)]
fn guess(way: u8, l: u32, t: u32, tr: u32, tl: u32) -> u32 {
    match way {
        0 => 0xFF000000,
        1 => l,
        2 => t,
        3 => tr,
        4 => tl,
        5 => mean(mean(l, tr), t),
        6 => mean(l, tl),
        7 => mean(l, t),
        8 => mean(tl, t),
        9 => mean(t, tr),
        10 => mean(mean(l, tl), mean(t, tr)),
        11 => {
            let far = |a: u32| (0..4).map(|c| (part(a, c * 8) - part(tl, c * 8)).abs()).sum::<i32>();
            if far(t) < far(l) { l } else { t }
        }
        12 => each(|c| part(l, c) + part(t, c) - part(tl, c)),
        _ => {
            let m = mean(l, t);
            each(|c| part(m, c) + (part(m, c) - part(tl, c)) / 2)
        }
    }
}

/// The differences between a part of a row and what the format expects there.
#[inline(always)]
fn differences(px: &[u32], w: usize, from: usize, way: u8, out: &mut [u32]) {
    let n = out.len();
    let (own, left, above) = (&px[from..from + n], &px[from - 1..from - 1 + n], &px[from - w - 1..from - w + n + 1]);
    macro_rules! ways {
        ($($n:literal)*) => {
            match way {
                $($n => for i in 0..n {
                    out[i] = less(own[i], guess($n, left[i], above[i + 1], above[i + 2], above[i]));
                },)*
                _ => {}
            }
        };
    }
    ways!(0 1 2 3 4 5 6 7 8 9 10 11 12 13)
}

/// The prices of the values of blue, green, red and alpha.
type Prices = [[u32; 256]; 4];
/// The same for four kinds of places, 16 bits for each of them.
type Four = [[u64; 256]; 4];

/// The side of the tiles that share a way to guess, and the same as a power of 2.
const SIDE: usize = 1 << GUESS;
const GUESS: u32 = 3;

/// Finds the way to guess for each tile in a row of tiles, and the kind of place that it is. Writes the differences to `out`.
#[inline(always)]
fn guess_row(px: &[u32], w: usize, y: usize, price: &Four, change: &[u32; 14], out: &mut [u32]) -> Vec<(u8, u8)> {
    let top = y * SIDE;
    let lines = out.len() / w;
    let mut before = 0;
    let tile = |x: usize| {
        // The first row and the first column have fixed ways.
        let (x0, x1) = ((x * SIDE).max(1), ((x + 1) * SIDE).min(w));
        let mut best = (u32::MAX, 0, 0);
        for way in 0..14 {
            let mut sum = [if way == before { 0 } else { change[way as usize] }; 4];
            for line in (y == 0) as usize..lines {
                let mut new = [0; SIDE];
                let new = &mut new[..x1.saturating_sub(x0)];
                differences(px, w, (top + line) * w + x0, way, new);
                let all: u64 = new.iter().map(|v| (0..4).map(|c| price[c][(v >> (c * 8) & 255) as usize]).sum::<u64>()).sum();
                sum.iter_mut().enumerate().for_each(|(k, sum)| *sum += (all >> (k * 16)) as u32 & 0xFFFF);
            }
            best = (0..4).fold(best, |b, k| b.min((sum[k], way, k as u8)));
        }
        before = best.1;
        for line in (y == 0) as usize..lines {
            differences(px, w, (top + line) * w + x0, before, &mut out[line * w + x0..line * w + x1.max(x0)]);
        }
        (best.1, best.2)
    };
    let ways = (0..w.div_ceil(SIDE)).map(tile).collect();
    for line in 0..lines {
        let i = (top + line) * w;
        out[line * w] = less(px[i], if i == 0 { 0xFF000000 } else { px[i - w] });
    }
    if y == 0 {
        (1..w).for_each(|x| out[x] = less(px[x], px[x - 1]));
    }
    ways
}

/// The same code, built for processors that work on 8 pixels at once.
#[target_feature(enable = "avx2")]
fn guess_row_fast(px: &[u32], w: usize, y: usize, price: &Four, change: &[u32; 14], out: &mut [u32]) -> Vec<(u8, u8)> {
    guess_row(px, w, y, price, change, out)
}

/// Replaces the pixels by the differences to what their neighbors suggest. Returns the way of each tile.
fn guessed(px: &[u32], w: usize) -> (Vec<u32>, Vec<u32>) {
    // Calm and rough places have their own prices. At first a small difference is just cheaper than a large one.
    let start = |calm: f32| -> Prices {
        let price = |v: usize| {
            let v = (v as i8).unsigned_abs() as f32 / calm;
            (((calm * (1.0 + v)).log2() + 1.0 + v) * BIT) as u32
        };
        [std::array::from_fn(price); 4]
    };
    let mut price = [0.7, 3.0, 10.0, 40.0].map(start);
    let mut out = vec![0; px.len()];
    let mut ways: Vec<(u8, u8)> = vec![];
    let mut change = [4 * BIT as u32; 14];
    let fast = is_x86_feature_detected!("avx2");
    for round in 0..2 {
        // A part of the rows is enough for the prices.
        let step = if round == 0 && px.len() > 1 << 20 { 4 } else { 1 };
        let four: Four = std::array::from_fn(|c| std::array::from_fn(|v| (0..4).fold(0, |all, k| all | (price[k][c][v].min(2000) as u64) << (k * 16))));
        // Safe, because the processor has what the fast one needs.
        let row = |(y, out): (usize, &mut [u32])| if fast { unsafe { guess_row_fast(px, w, y, &four, &change, out) } } else { guess_row(px, w, y, &four, &change, out) };
        let done: Vec<_> = out.par_chunks_mut(w * SIDE).step_by(step).enumerate().map(|(i, out)| row((i * step, out))).collect();
        ways = done.concat();
        let own = |k: usize| channel_prices(out.par_chunks(w * SIDE).step_by(step).zip(&done).flat_map_iter(|(lines, ways)| lines.chunks(w).flat_map(move |line| line.chunks(SIDE).zip(ways)).filter(move |t| t.1.1 as usize == k).map(|t| t.0)));
        price = [0, 1, 2, 3].map(own);
        let mut n = [1u32; 14];
        ways.iter().for_each(|w| n[w.0 as usize] += 1);
        change = n.map(|n| ((ways.len() as f32 / n as f32).log2() * BIT) as u32);
    }
    (out, ways.iter().map(|w| 0xFF000000 | (w.0 as u32) << 8).collect())
}

/// The prices of the values of blue, green, red and alpha in these pixels.
fn channel_prices<'a>(px: impl ParallelIterator<Item = &'a [u32]>) -> Prices {
    let count = |mut all: Vec<[u32; 256]>, part: &[u32]| {
        part.iter().for_each(|p| (0..4).for_each(|c| all[c][(p >> (c * 8) & 255) as usize] += 1));
        all
    };
    let new = || vec![[0; 256]; 4];
    let add = |mut a: Vec<[u32; 256]>, b: Vec<[u32; 256]>| {
        a.as_flattened_mut().iter_mut().zip(b.as_flattened()).for_each(|(a, b)| *a += b);
        a
    };
    let all = px.fold(new, count).reduce(new, add);
    let total = all[0].iter().sum::<u32>() as f32;
    // A value that did not occur has a price too.
    std::array::from_fn(|c| all[c].map(|n| (((total + 64.0) / (n as f32 + 0.25)).log2() * BIT) as u32))
}

/// The size of the tiles that share their mix of colors, as a power of 2.
const MIX: u32 = 5;

/// The part of one color in another. `times` is in steps of 1/32.
#[inline(always)]
fn mixed(times: i8, value: u32) -> u32 {
    ((times as i32 * (value as u8 as i8) as i32) >> 5) as u32
}

/// Red without the part of green in it. Only the lowest 8 bits count.
#[inline(always)]
fn new_red(v: [i8; 3], p: u32) -> u32 {
    (p >> 16).wrapping_sub(mixed(v[0], p >> 8))
}

/// Blue without the parts of green and red in it.
#[inline(always)]
fn new_blue(v: [i8; 3], p: u32) -> u32 {
    p.wrapping_sub(mixed(v[1], p >> 8)).wrapping_sub(mixed(v[2], p >> 16))
}

/// Takes away the part of red that follows green, and the part of blue that follows green and red. Returns the parts of each tile.
fn unmixed(px: &mut [u32], w: usize) -> Vec<u32> {
    let price = channel_prices(px.par_chunks(1 << 16));
    let side = 1 << MIX;
    let row = |row: &mut [u32]| -> Vec<u32> {
        let mut before = [0i8; 3];
        let tile = |x: usize| {
            let own: Vec<u32> = row.chunks(w).flat_map(|line| line[x * side..((x + 1) * side).min(w)].iter().copied()).collect();
            // The price of all reds or of all blues.
            let cost = |v: [i8; 3], red: bool| {
                let value = |p: &u32| if red { price[2][(new_red(v, *p) & 255) as usize] } else { price[0][(new_blue(v, *p) & 255) as usize] };
                let changes = v.iter().zip(before).filter(|(v, b)| **v != *b).count() as u32;
                own.iter().map(value).sum::<u32>() + changes * 5 * BIT as u32
            };
            let mut v = [0i8; 3];
            for parts in [0..1, 1..3] {
                let red = parts.start == 0;
                let mut best = cost(v, red);
                for step in [16i8, 8, 4, 2, 1] {
                    for (k, step) in parts.clone().flat_map(|k| [(k, step), (k, -step)]) {
                        let mut new = v;
                        new[k] = new[k].saturating_add(step);
                        let c = cost(new, red);
                        if c < best {
                            (best, v) = (c, new);
                        }
                    }
                }
            }
            before = v;
            v
        };
        let all: Vec<[i8; 3]> = (0..w.div_ceil(side)).map(tile).collect();
        for line in row.chunks_mut(w) {
            for (part, v) in line.chunks_mut(side).zip(&all) {
                for p in part {
                    *p = *p & 0xFF00FF00 | (new_red(*v, *p) & 255) << 16 | new_blue(*v, *p) & 255;
                }
            }
        }
        all.iter().map(|v| 0xFF000000 | (v[2] as u8 as u32) << 16 | (v[1] as u8 as u32) << 8 | v[0] as u8 as u32).collect()
    };
    px.par_chunks_mut(w * side).map(row).collect::<Vec<_>>().concat()
}

/// The size of the tiles that share codes, as a power of 2, from `least` up. A large picture has larger ones.
fn tile_size(w: usize, h: usize, least: u32) -> u32 {
    (least..9).find(|t| w.div_ceil(1 << t) * h.div_ceil(1 << t) <= 60000).unwrap_or(9)
}

/// A picture in the form in which it is written: what stands before it in the file, its pixels, and how many are in a row.
type Form = (Box<dyn Fn() -> Bits + Send + Sync>, Vec<u32>, usize);

/// The picture as differences between neighbors.
fn smooth(px: &[u32], w: usize) -> Form {
    let plain: Vec<u32> = px.par_iter().map(|p| no_green(*p)).collect();
    let (mut px, ways) = guessed(&plain, w);
    drop(plain);
    let mix = unmixed(&mut px, w);
    let head = move || {
        let mut out = Bits::default();
        out.put(1 | 2 << 1, 3);
        out.put(1 | (GUESS - 2) << 3, 6);
        Layer::new(&ways, w.div_ceil(SIDE), 4).look().write(&mut out, false);
        out.put(1 | 1 << 1 | (MIX - 2) << 3, 6);
        Layer::new(&mix, w.div_ceil(1 << MIX), 4).look().write(&mut out, false);
        out.put(0, 1);
        out
    };
    (Box::new(head), px, w)
}

/// Takes green away from red and blue, because all three often change together.
fn no_green(p: u32) -> u32 {
    let g = p >> 8 & 255;
    p & 0xFF00FF00 | ((p >> 16).wrapping_sub(g) & 255) << 16 | p.wrapping_sub(g) & 255
}

/// The picture with its own colors.
fn flat(px: &[u32], w: usize) -> Form {
    let head = || {
        let mut out = Bits::default();
        out.put(1 | 2 << 1, 3);
        out.put(0, 1);
        out
    };
    (Box::new(head), px.par_iter().map(|p| no_green(*p)).collect(), w)
}

/// The picture as numbers of its colors, of which there are at most 256.
fn numbered(px: &[u32], w: usize, colors: &[u32]) -> Form {
    let steps: Vec<u32> = (0..colors.len()).map(|i| less(colors[i], if i == 0 { 0 } else { colors[i - 1] })).collect();
    // Few colors need less than 8 bits, so several pixels share one number.
    let (share, bits) = match colors.len() {
        ..=2 => (8, 1),
        ..=4 => (4, 2),
        ..=16 => (2, 4),
        _ => (1, 8),
    };
    let number = |p: &u32| colors.binary_search(p).unwrap() as u32;
    let line = |line: &[u32]| line.chunks(share).map(|c| 0xFF000000 | c.iter().rev().fold(0, |all, p| all << bits | number(p)) << 8).collect::<Vec<_>>();
    let px = px.par_chunks(w).map(line).collect::<Vec<_>>().concat();
    let w = w.div_ceil(share);
    let head = move || {
        let mut out = Bits::default();
        out.put(1 | 3 << 1 | (steps.len() as u32 - 1) << 3, 11);
        Layer::new(&steps, steps.len(), 4).look().write(&mut out, false);
        out.put(0, 1);
        out
    };
    (Box::new(head), px, w)
}

/// Makes a WebP from pixels with 8 bits for red, green and blue, and for alpha if there is one.
pub fn write(pool: &ThreadPool, pixels: &[u8], alpha: bool, size: (usize, usize)) -> Vec<u8> {
    // A large picture needs much memory, so only one of them is written at a time.
    static LARGE: Mutex<()> = Mutex::new(());
    let _one = (size.0 * size.1 > 8_000_000).then(|| LARGE.lock().unwrap_or_else(|e| e.into_inner()));
    pool.install(|| file(pixels, alpha, size))
}

fn file(pixels: &[u8], alpha: bool, (w, h): (usize, usize)) -> Vec<u8> {
    let color = |p: &[u8]| if alpha && p[3] == 0 { 0 } else { u32::from_be_bytes([if alpha { p[3] } else { 255 }, p[0], p[1], p[2]]) };
    let px: Vec<u32> = pixels.par_chunks_exact(if alpha { 4 } else { 3 }).map(color).collect();
    let mut colors = std::collections::BTreeSet::new();
    let mut last = None;
    for p in &px {
        if last != Some(p) && colors.insert(*p) && colors.len() > 256 {
            break;
        }
        last = Some(p);
    }
    let colors: Vec<u32> = colors.into_iter().collect();
    let same = px.windows(2).filter(|p| p[0] == p[1]).count() as f32 / px.len() as f32;
    let mut tries: Vec<Box<dyn Fn() -> Form + Sync>> = vec![];
    if colors.len() <= 256 {
        tries.push(Box::new(|| numbered(&px, w, &colors)));
    } else if same > 0.3 {
        tries.push(Box::new(|| flat(&px, w)));
    }
    if colors.len() > 32 {
        tries.push(Box::new(|| smooth(&px, w)));
    }
    let forms: Vec<_> = tries.par_iter().map(|f| f()).collect();
    drop(tries);
    drop(px);
    // A band in the middle tells which form is smaller.
    let band = |px: &[u32], w: usize| -> u64 {
        let rows = (h / 6).max(256).min(h);
        Layer::new(&px[(h - rows) / 2 * w..][..rows * w], w, 3).look().size
    };
    let sizes: Vec<u64> = if forms.len() > 1 { forms.par_iter().map(|(_, px, w)| band(px, *w)).collect() } else { vec![0] };
    let least = *sizes.iter().min().unwrap();
    // The first look is not exact, so two that are close are both written.
    let made = forms.into_par_iter().zip(sizes).filter(|f| f.1 <= least * 6 / 5).map(|((head, px, w), _)| {
        let picture = || {
            let (mut out, layer) = (Bits::default(), Layer::new(&px, w, tile_size(w, h, 4)));
            if layer.rough() && !layer.known_helps() {
                Layer::new(&px, w, tile_size(w, h, 3)).write_pixels(&mut out);
                return out;
            }
            layer.look().write(&mut out, true);
            out
        };
        let (mut out, picture) = rayon::join(head, picture);
        out.add(&picture);
        out
    });
    let best = made.min_by_key(|b| b.words.len()).unwrap();
    let mut out = Bits::default();
    out.put(0x2F, 8);
    out.put(w as u32 - 1 | (h as u32 - 1) << 14 | (alpha as u32) << 28, 32);
    out.add(&best);
    out.put(0, 31);
    let body: Vec<u8> = out.words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut file = b"RIFF\0\0\0\0WEBPVP8L".to_vec();
    file[4..8].copy_from_slice(&(body.len() as u32 + 12).to_le_bytes());
    file.extend((body.len() as u32).to_le_bytes());
    file.extend(body);
    file
}

/// Makes an animation without loss. `frames` gives the red, green, blue and alpha of each picture, and its time in milliseconds.
pub fn animate(pool: &ThreadPool, mut frames: impl Iterator<Item = Result<(Vec<u8>, u32), String>>, (w, h): (usize, usize)) -> Result<Vec<u8>, String> {
    // Some pictures at a time, so that a long animation does not fill the memory.
    let batch = ((256 << 20) / (w * h * 4)).clamp(1, 32);
    let mut before: Option<Vec<u8>> = None;
    let mut made: Vec<(Vec<u8>, u32)> = vec![];
    loop {
        let some = frames.by_ref().take(batch).collect::<Result<Vec<_>, String>>()?;
        if some.is_empty() {
            break;
        }
        let work = |i: usize| frame(if i == 0 { before.as_deref() } else { Some(&some[i - 1].0) }, &some[i].0, w, h);
        let new: Vec<_> = pool.install(|| (0..some.len()).into_par_iter().map(work).collect());
        for (new, (_, time)) in new.into_iter().zip(&some) {
            match new {
                Some(new) => made.push((new, *time)),
                // The picture did not change, so the one before it stays longer.
                None => _ = made.last_mut().map(|m| m.1 += time),
            }
        }
        before = some.into_iter().last().map(|f| f.0);
    }
    let mut file = b"RIFF\0\0\0\0WEBPVP8X\x0A\0\0\0\x12\0\0\0".to_vec();
    file.extend(&(w as u32 - 1).to_le_bytes()[..3]);
    file.extend(&(h as u32 - 1).to_le_bytes()[..3]);
    // A clear background, and no end of the repeats.
    file.extend(b"ANIM\x06\0\0\0\0\0\0\0\0\0");
    for (mut new, time) in made {
        new[12..15].copy_from_slice(&time.min(0xFF_FFFF).to_le_bytes()[..3]);
        file.extend(b"ANMF");
        file.extend((new.len() as u32).to_le_bytes());
        file.extend(new);
    }
    let length = u32::try_from(file.len() - 8).map_err(|_| "The animation is too large for WebP")?;
    file[4..8].copy_from_slice(&length.to_le_bytes());
    Ok(file)
}

/// One picture of an animation: its place, room for its time, and the pixels that changed since the picture before.
fn frame(before: Option<&[u8]>, now: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    let now = now.as_chunks::<4>().0;
    let same = |a: &[u8; 4], b: &[u8; 4]| a == b || a[3] == 0 && b[3] == 0;
    let old = before.map(|b| b.as_chunks::<4>().0);
    let (mut x0, mut y0, mut x1, mut y1) = (0, 0, w, h);
    if let Some(old) = old {
        let row = |y: usize| old[y * w..][..w].iter().zip(&now[y * w..][..w]);
        let changed: Vec<usize> = (0..h).filter(|y| row(*y).any(|(a, b)| !same(a, b))).collect();
        (y0, y1) = (*changed.first()?, changed.last()? + 1);
        x0 = changed.iter().filter_map(|y| row(*y).position(|(a, b)| !same(a, b))).min()?;
        x1 = changed.iter().filter_map(|y| row(*y).rposition(|(a, b)| !same(a, b))).max()? + 1;
        // The format only has even places.
        (x0, y0) = (x0 & !1, y0 & !1);
    }
    let size = (x1 - x0, y1 - y0);
    let places = || (y0..y1).flat_map(|y| y * w + x0..y * w + x1);
    let whole: Vec<u8> = places().flat_map(|i| now[i]).collect();
    let solid = whole.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let plain = || if solid { file(&whole.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>(), false, size) } else { file(&whole, true, size) };
    // Pixels that did not change can be clear, so that the picture before shows there. A new pixel must then be solid.
    let clear = || {
        let old = old?;
        let kept = places().filter(|i| same(&old[*i], &now[*i])).count();
        let fits = kept * 20 > size.0 * size.1 && places().all(|i| now[i][3] == 255 || same(&old[i], &now[i]));
        fits.then(|| file(&places().flat_map(|i| if same(&old[i], &now[i]) { [0; 4] } else { now[i] }).collect::<Vec<_>>(), true, size))
    };
    let (plain, clear) = rayon::join(plain, clear);
    let (data, mode) = match clear {
        Some(clear) if clear.len() < plain.len() => (clear, 0),
        // This picture replaces what is there.
        _ => (plain, 2),
    };
    let numbers = [x0 / 2, y0 / 2, size.0 - 1, size.1 - 1, 0];
    let mut out: Vec<u8> = numbers.iter().flat_map(|n| (*n as u32).to_le_bytes().into_iter().take(3)).collect();
    out.push(mode);
    out.extend(&data[12..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animations_come_back() {
        use image::AnimationDecoder;
        let (w, h) = (61, 43);
        for clear in [false, true] {
            let picture = |n: usize| -> Vec<u8> {
                let pixel = |i: usize| {
                    let (x, y) = (i % w, i / w);
                    let inside = x > 7 + n && x < 20 + n * 3 && y > n * 5 && y < n * 5 + 12;
                    let alpha = if clear && !inside && (x + n) % 5 == 0 { 0 } else { 255 };
                    if inside { [(x * n) as u8, 200, (y * 3) as u8, alpha] } else { [(x * y) as u8, y as u8, 9, alpha] }
                };
                (0..w * h).flat_map(pixel).collect()
            };
            // The fourth picture is the same as the third.
            let all: Vec<Vec<u8>> = [0, 1, 2, 2, 5].map(picture).to_vec();
            let file = animate(&rayon::ThreadPoolBuilder::new().build().unwrap(), all.iter().map(|p| Ok((p.clone(), 40))), (w, h)).unwrap();
            let decoder = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(file)).unwrap();
            let read: Vec<_> = decoder.into_frames().map(|f| f.unwrap()).collect();
            assert_eq!(read.iter().map(|f| f.delay().numer_denom_ms().0).collect::<Vec<_>>(), [40, 40, 80, 40]);
            for (frame, right) in read.iter().zip([0, 1, 2, 4]) {
                let (a, b) = (frame.buffer().as_raw().as_chunks::<4>().0, all[right].as_chunks::<4>().0);
                assert!(a.iter().zip(b).all(|(a, b)| a == b || a[3] == 0 && b[3] == 0), "{right} {clear}");
            }
        }
    }

    #[test]
    fn every_pixel_comes_back() {
        let mut seed = 7u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        for (w, h) in [(1, 1), (1, 9), (9, 1), (7, 5), (130, 61), (300, 200)] {
            for colors in [1, 2, 3, 16, 17, 200, 0] {
                for alpha in [false, true] {
                    let list: Vec<[u8; 4]> = (0..colors).map(|_| std::array::from_fn(|_| random() as u8)).collect();
                    let mut pixels: Vec<u8> = vec![];
                    let mut last = [0; 4];
                    for i in 0..w * h {
                        // Runs, soft changes and noise.
                        last = match random() % 9 {
                            0 if colors > 0 => list[random() as usize % colors],
                            1 if colors == 0 => std::array::from_fn(|_| random() as u8),
                            2..5 if colors == 0 => last.map(|v| v.wrapping_add(i as u8 & 3)),
                            _ => last,
                        };
                        pixels.extend(&last[..if alpha { 4 } else { 3 }]);
                    }
                    let img = image::load_from_memory(&file(&pixels, alpha, (w, h))).unwrap();
                    let same = if alpha {
                        img.to_rgba8().as_chunks::<4>().0.iter().zip(pixels.as_chunks::<4>().0).all(|(a, b)| a == b || a[3] == 0 && b[3] == 0)
                    } else {
                        img.to_rgb8().as_raw() == &pixels
                    };
                    assert!(same, "{w} x {h}, {colors} colors, alpha {alpha}");
                }
            }
        }
    }
}
