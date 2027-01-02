//! Reads the values of a normal JPG on all cores. It finds the place of each row first, and gives the values piece by piece.

use crate::jpeg::Block;
use rayon::prelude::*;
use std::ops::Range;
use std::sync::Arc;

/// The number of bits that a code can have in the short list.
const SHORT: usize = 11;

/// Finds the symbol and the length of a code. Length 0 is no code.
pub struct Decoder {
    short: Vec<(u8, u8)>,
    values: Vec<u8>,
    /// For each length, the first 16 bits that are too high for it, and the number that leads from a code to its value.
    long: [(u32, i32); 17],
}

impl Decoder {
    pub fn new(counts: &[u8], values: &[u8]) -> Option<Decoder> {
        let mut short = Vec::with_capacity(1 << SHORT);
        let mut long = [(0, 0); 17];
        let (mut code, mut at) = (0u32, 0);
        for (length, count) in (1..=16).zip(counts.iter().map(|c| *c as usize)) {
            long[length].1 = at as i32 - code as i32;
            if length <= SHORT {
                for value in values.get(at..at + count)? {
                    short.extend(std::iter::repeat_n((*value, length as u8), 1 << (SHORT - length)));
                }
            }
            at += count;
            code += count as u32;
            long[length].0 = code << (16 - length);
            (long[length].0 <= 1 << 16).then_some(())?;
            code <<= 1;
        }
        short.resize(1 << SHORT, (0, 0));
        Some(Decoder { short, values: values.get(..at)?.to_vec(), long })
    }

    /// The code at the top of these 16 bits.
    #[inline(always)]
    pub fn find(&self, bits: u32) -> (u8, u8) {
        let found = self.short[bits as usize >> (16 - SHORT)];
        if found.1 > 0 { found } else { self.find_long(bits) }
    }

    #[inline(never)]
    fn find_long(&self, bits: u32) -> (u8, u8) {
        let length = (SHORT + 1..17).find(|l| bits < self.long[*l].0);
        length.map_or((0, 0), |l| (self.values[((bits >> (16 - l)) as i32 + self.long[l].1) as usize], l as u8))
    }
}

/// The values of one part of the picture in a scan.
pub struct Part {
    /// The place in the frame.
    pub index: usize,
    pub dc: Arc<Decoder>,
    pub ac: Arc<Decoder>,
    /// The blocks in each unit of the scan, along a row and down.
    pub share: (usize, usize),
    /// The blocks in the picture.
    pub size: (usize, usize),
}

/// The place of a unit, in bits, and the first value of the block before it for each part.
#[derive(Clone, Copy, Default)]
struct Mark {
    at: usize,
    first: [i32; 4],
}

/// One scan that covers all values of its parts.
pub struct Coded {
    /// The data without markers and without the 0 after each 0xFF. Some zeros follow at the end.
    data: Vec<u8>,
    pub parts: Vec<Part>,
    units: (usize, usize),
    /// The rows of units for each row of the largest units of the picture.
    rows: usize,
    /// The number of units after which the values start again, and the places where they do.
    interval: usize,
    starts: Vec<usize>,
    /// The start of each row of units.
    marks: Vec<Mark>,
}

/// The value that a number of bits at the top of `word` stand for.
#[inline(always)]
fn value(word: u64, size: u32) -> i32 {
    let v = (word >> 1 >> (63 - size)) as i32;
    // A low value stands for a negative one. A branch here would be wrong half of the time.
    let low = !((word as i64 >> 63) as i32);
    v + (low & (1 - (1 << size)))
}

/// Reads one block from the bit `at`. Gives the change of the first value, and hands the others to `put` with their places.
#[inline(always)]
fn block(data: &[u8], at: &mut usize, part: &Part, mut put: impl FnMut(usize, i16)) -> Option<i32> {
    let load = |at: usize| Some(u64::from_be_bytes(*data.get(at >> 3..)?.first_chunk()?) << (at & 7));
    let mut word = load(*at)?;
    let (size, length) = part.dc.find((word >> 48) as u32);
    (length > 0 && size <= 11).then_some(())?;
    let first = value(word << length, size as u32);
    let mut used = length as u32 + size as u32;
    word <<= used;
    let mut k = 1;
    while k < 64 {
        // The first 57 bits are always real. A symbol with its value has at most 26.
        if used > 31 {
            *at += used as usize;
            word = load(*at)?;
            used = 0;
        }
        let (symbol, length) = part.ac.find((word >> 48) as u32);
        let (run, size) = ((symbol >> 4) as usize, symbol as u32 & 15);
        (length > 0 && size <= 10).then_some(())?;
        used += length as u32 + size;
        if size == 0 && run != 15 {
            break;
        }
        k += run;
        // A progressive file has no longer values.
        (k < 64).then_some(())?;
        word <<= length;
        put(k, value(word, size) as i16);
        word <<= size;
        k += 1;
    }
    *at += used as usize;
    Some(first)
}

impl Coded {
    /// Checks all data of a scan and finds its rows of units. `rows` of them belong to one row of the largest units.
    pub fn new(raw: &[u8], parts: Vec<Part>, units: (usize, usize), rows: usize, interval: usize) -> Option<Coded> {
        (parts.len() <= 4).then_some(())?;
        let mut data = Vec::with_capacity(raw.len() + 16);
        let mut starts = vec![0];
        let mut rest = raw;
        while let Some(n) = rest.iter().position(|b| *b == 0xFF) {
            data.extend(&rest[..n]);
            match rest.get(n + 1)? {
                0 => data.push(0xFF),
                0xFF => {
                    rest = &rest[n + 1..];
                    continue;
                }
                // The marker at which the values start again.
                _ => starts.push(data.len() * 8),
            }
            rest = &rest[n + 2..];
        }
        data.extend(rest);
        let end = data.len() * 8;
        data.extend([0; 16]);
        let count = units.0 * units.1;
        let mut coded = Coded { data, parts, units, rows, interval, starts, marks: vec![] };
        if interval == 0 {
            (coded.starts.len() == 1).then_some(())?;
            coded.marks = coded.find_rows(end, count)?;
            return Some(coded);
        }
        (coded.starts.len() == count.div_ceil(interval)).then_some(())?;
        let part = |i: usize| -> Option<Vec<Mark>> {
            let (mut mark, mut marks) = (Mark { at: coded.starts[i], ..Mark::default() }, vec![]);
            for unit in i * interval..count.min((i + 1) * interval) {
                if unit % units.0 == 0 {
                    marks.push(mark);
                }
                coded.skip(&mut mark)?;
            }
            // Whole bytes before the marker would be data that nobody read.
            let end = coded.starts.get(i + 1).copied().unwrap_or(end);
            (mark.at <= end && (i + 1 == coded.starts.len() || mark.at + 8 > end)).then_some(marks)
        };
        coded.marks = (0..coded.starts.len()).into_par_iter().map(part).collect::<Option<Vec<_>>>()?.concat();
        Some(coded)
    }

    /// Goes to the next unit.
    #[inline(always)]
    fn skip(&self, mark: &mut Mark) -> Option<()> {
        let mut at = mark.at;
        for (p, first) in self.parts.iter().zip(&mut mark.first) {
            for _ in 0..p.share.0 * p.share.1 {
                *first += block(&self.data, &mut at, p, |_, _| {})?;
            }
        }
        mark.at = at;
        Some(())
    }

    /// Finds the start of each row in data without markers. Reading can begin anywhere:
    /// after some wrong codes it meets the real ones, and stays with them.
    fn find_rows(&self, end: usize, count: usize) -> Option<Vec<Mark>> {
        let each = (end / 8).div_ceil(rayon::current_num_threads() * 2).max(1 << 15) * 8;
        let guess = |i: usize| {
            let (mut mark, stop) = (Mark { at: i * each, ..Mark::default() }, ((i + 1) * each).min(end));
            let mut marks = vec![mark];
            while mark.at < stop {
                if self.skip(&mut mark).is_some() {
                    marks.push(mark);
                } else if marks.len() > 64 {
                    // These are most likely real units, and the data ends or is damaged.
                    break;
                } else {
                    mark = Mark { at: (marks[marks.len() - 1].at / 8 + 1) * 8, ..Mark::default() };
                    marks = vec![mark];
                }
            }
            marks
        };
        let guesses: Vec<Vec<Mark>> = (0..end.div_ceil(each)).into_par_iter().map(guess).collect();
        let (mut rows, mut now, mut done) = (vec![], Mark::default(), 0);
        for (i, marks) in guesses.iter().enumerate() {
            while done < count && now.at < (i + 1) * each {
                if let Ok(from) = marks.binary_search_by_key(&now.at, |m| m.at)
                    && from + 1 < marks.len()
                {
                    // The units from here on are real. Their first values count from the start of the guess.
                    let more: [i32; 4] = std::array::from_fn(|k| now.first[k] - marks[from].first[k]);
                    let real = |m: &Mark| Mark { at: m.at, first: std::array::from_fn(|k| m.first[k] + more[k]) };
                    let last = (marks.len() - 1).min(from + count - done);
                    let first = from + done.next_multiple_of(self.units.0) - done;
                    rows.extend(marks[..last].iter().skip(first).step_by(self.units.0).map(real));
                    done += last - from;
                    now = real(&marks[last]);
                    continue;
                }
                if done % self.units.0 == 0 {
                    rows.push(now);
                }
                self.skip(&mut now)?;
                done += 1;
            }
        }
        (done == count && now.at <= end).then_some(rows)
    }

    /// Adds the blocks of some rows of the largest units to each part.
    pub fn fill(&self, rows: Range<usize>, out: &mut [Vec<Block>]) -> Option<()> {
        let (from, to) = ((rows.start * self.rows).min(self.units.1), (rows.end * self.rows).min(self.units.1));
        let mut bases = [0; 4];
        for (p, base) in self.parts.iter().zip(&mut bases) {
            let (out, down) = (&mut out[p.index], |row: usize| (row * p.share.1).min(p.size.1));
            *base = out.len();
            out.resize(out.len() + (down(to) - down(from)) * p.size.0, [0; 64]);
        }
        for row in from..to {
            let mut mark = self.marks[row];
            for column in 0..self.units.0 {
                let unit = row * self.units.0 + column;
                if self.interval > 0 && unit % self.interval == 0 {
                    mark = Mark { at: self.starts[unit / self.interval], ..Mark::default() };
                }
                for ((p, first), base) in self.parts.iter().zip(&mut mark.first).zip(bases) {
                    let (h, v) = p.share;
                    for i in 0..h * v {
                        let (x, y) = (column * h + i % h, row * v + i / h);
                        // Blocks outside of the picture only fill the last unit.
                        let mut outside = [0; 64];
                        let inside = x < p.size.0 && y < p.size.1;
                        let b = if inside { &mut out[p.index][base + (y - from * v) * p.size.0 + x] } else { &mut outside };
                        *first += block(&self.data, &mut mark.at, p, |k, v| b[k & 63] = v)?;
                        (first.abs() < 1 << 14).then_some(())?;
                        b[0] = *first as i16;
                    }
                }
            }
        }
        Some(())
    }
}
