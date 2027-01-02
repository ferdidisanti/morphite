//! Writes a GIF from solid or clear pictures: finds the best colors, spreads the errors and leaves out what did not change.

use crate::frame::Frame;
use crate::lzw;
use rayon::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dither {
    /// Errors go to the next pixels, with a light pattern (Sierra 2-4A).
    Sierra,
    /// The same with more neighbors (Floyd-Steinberg).
    Floyd,
    /// A regular pattern. It makes smaller files.
    Bayer,
    None,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Colors {
    /// One list of colors for the whole GIF.
    Whole,
    /// Each picture has its own colors.
    Each,
    /// The same colors for every GIF.
    Fixed,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub colors: Colors,
    /// From 2 to 256.
    pub most: usize,
    pub dither: Dither,
    /// Changes up to this difference, from 0 to 255, stay out of the file.
    pub calm: u8,
    /// How often the GIF plays. 0 plays it without an end.
    pub plays: u16,
}

/// Six bits of each color.
const SIDE: usize = 64;
const CELLS: usize = SIDE * SIDE * SIDE;

fn cell(p: [u8; 4]) -> usize {
    (p[0] as usize >> 2) << 12 | (p[1] as usize >> 2) << 6 | p[2] as usize >> 2
}

/// How many pixels have each color.
#[derive(Clone)]
pub struct Count(Vec<[u32; 4]>);

impl Default for Count {
    fn default() -> Self {
        Count(vec![[0; 4]; CELLS])
    }
}

impl Count {
    /// Counts some pixels of a picture. A large one gives enough with fewer of them.
    pub fn add(&mut self, f: &Frame) {
        let step = (f.px.len() / 250_000).max(1);
        for p in f.px.iter().step_by(step).filter(|p| p[3] > 127) {
            let c = &mut self.0[cell(*p)];
            // The sums stay far from their limit, because full cells do not grow.
            if c[3] < 1 << 23 {
                (0..3).for_each(|i| c[i] += p[i] as u32);
                c[3] += 1;
            }
        }
    }

    pub fn join(mut self, other: &Count) -> Count {
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            if a[3] < 1 << 23 && b[3] < 1 << 23 {
                a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
            }
        }
        self
    }
}

/// The eye sees differences in green best.
const EYE: [f32; 3] = [1.0, 1.5, 0.7];

fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2) * EYE[i]).sum()
}

pub struct Palette {
    pub colors: Vec<[u8; 3]>,
    /// The nearest color for each cell.
    near: Vec<u8>,
}

impl Palette {
    /// Finds up to `most` colors for the counted pixels.
    pub fn of(count: &Count, most: usize) -> Palette {
        // Few pixels of a color still count, so that small colored parts keep their color.
        let bins: Vec<([f32; 3], f32)> =
            count.0.iter().filter(|c| c[3] > 0).map(|c| ([0, 1, 2].map(|i| c[i] as f32 / c[3] as f32), (c[3] as f32).powf(0.75))).collect();
        if bins.is_empty() {
            return Palette::from(vec![[0; 3]]);
        }
        struct Part {
            bins: Vec<u32>,
            axis: usize,
            at: f32,
            spread: f32,
        }
        let part = |list: Vec<u32>| {
            let (mut sum, mut square, mut all) = ([0f64; 3], [0f64; 3], 0f64);
            for i in &list {
                let (c, n) = bins[*i as usize];
                all += n as f64;
                for a in 0..3 {
                    sum[a] += (c[a] * n) as f64;
                    square[a] += c[a] as f64 * c[a] as f64 * n as f64;
                }
            }
            let spread = [0, 1, 2].map(|a| ((square[a] - sum[a] * sum[a] / all) as f32 * EYE[a]).max(0.0));
            let axis = (0..3).max_by(|a, b| spread[*a].total_cmp(&spread[*b])).unwrap_or(0);
            Part { axis, at: (sum[axis] / all) as f32, spread: if list.len() < 2 { 0.0 } else { spread[axis] }, bins: list }
        };
        let mut parts = vec![part((0..bins.len() as u32).collect())];
        while parts.len() < most.clamp(2, 256) {
            let Some(i) = (0..parts.len()).max_by(|a, b| parts[*a].spread.total_cmp(&parts[*b].spread)).filter(|i| parts[*i].spread > 0.0) else { break };
            let old = parts.swap_remove(i);
            let (a, b): (Vec<u32>, Vec<u32>) = old.bins.iter().partition(|i| bins[**i as usize].0[old.axis] <= old.at);
            if a.is_empty() || b.is_empty() {
                parts.push(Part { spread: 0.0, ..old });
                continue;
            }
            parts.push(part(a));
            parts.push(part(b));
        }
        let mean = |list: &mut dyn Iterator<Item = usize>| {
            let (mut sum, mut all) = ([0f64; 3], 0f64);
            for i in list {
                let (c, n) = bins[i];
                all += n as f64;
                (0..3).for_each(|a| sum[a] += (c[a] * n) as f64);
            }
            (all > 0.0).then(|| sum.map(|s| (s / all) as f32))
        };
        let mut colors: Vec<[f32; 3]> = parts.iter().filter_map(|p| mean(&mut p.bins.iter().map(|i| *i as usize))).collect();
        // Moves each color to the middle of the pixels that take it.
        for _ in 0..3 {
            let own: Vec<usize> = bins.par_iter().with_min_len(512).map(|b| nearest(&colors, b.0)).collect();
            let mut sums = vec![([0f64; 3], 0f64); colors.len()];
            for ((c, n), i) in bins.iter().zip(own) {
                (0..3).for_each(|a| sums[i].0[a] += (c[a] * n) as f64);
                sums[i].1 += *n as f64;
            }
            for (c, (sum, all)) in colors.iter_mut().zip(sums) {
                if all > 0.0 {
                    *c = sum.map(|s| (s / all) as f32);
                }
            }
        }
        let mut colors: Vec<[u8; 3]> = colors.into_iter().map(|c| c.map(|v| v.round() as u8)).collect();
        colors.sort_unstable_by_key(|c| c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114);
        colors.dedup();
        Palette::from(colors)
    }

    /// Colors at even distances.
    pub fn fixed(most: usize) -> Palette {
        let mut steps = [2usize, 2, 2];
        for axis in [1, 0, 2].into_iter().cycle().take(18) {
            let mut more = steps;
            more[axis] += 1;
            if more.iter().product::<usize>() <= most {
                steps = more;
            }
        }
        let value = |i: usize, n: usize| (i * 255 / (n - 1)) as u8;
        let [r, g, b] = steps;
        Palette::from((0..r * g * b).map(|i| [value(i / (g * b), r), value(i / b % g, g), value(i % b, b)]).collect())
    }

    fn from(colors: Vec<[u8; 3]>) -> Palette {
        let floats: Vec<[f32; 3]> = colors.iter().map(|c| c.map(f32::from)).collect();
        let middle = |v: usize| (v * 4) as f32 + 2.0;
        let near = (0..CELLS).into_par_iter().with_min_len(4096).map(|i| nearest(&floats, [middle(i >> 12), middle(i >> 6 & 63), middle(i & 63)]) as u8).collect();
        Palette { colors, near }
    }

    /// Gives each pixel the place of its color. `skip` tells which pixels need none; they get `clear`.
    pub fn draw(&self, f: &Frame, dither: Dither, skip: Option<&[bool]>, clear: u8) -> Vec<u8> {
        let mut out = vec![clear; f.px.len()];
        // The error of the pixels before, in the row and in the next one.
        let (mut now, mut below) = (vec![[0i32; 3]; f.w + 3], vec![[0i32; 3]; f.w + 3]);
        let spread = (640 / (self.colors.len() as f32).cbrt() as i32).max(1);
        for y in 0..f.h {
            for x in 0..f.w {
                let i = y * f.w + x;
                let p = f.px[i];
                if p[3] < 128 || skip.is_some_and(|s| s[i]) {
                    continue;
                }
                let want: [i32; 3] = match dither {
                    Dither::None => [0, 1, 2].map(|c| p[c] as i32),
                    Dither::Bayer => {
                        const ORDER: [i32; 64] = [
                            0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22, 3, 35,
                            11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
                        ];
                        let k = (ORDER[(y & 7) * 8 + (x & 7)] * 2 - 63) * spread / 512;
                        [0, 1, 2].map(|c| (p[c] as i32 + k).clamp(0, 255))
                    }
                    _ => [0, 1, 2].map(|c| (p[c] as i32 + (now[x + 1][c] >> 4)).clamp(0, 255)),
                };
                let own = self.near[cell([want[0] as u8, want[1] as u8, want[2] as u8, 0])];
                out[i] = own;
                let color = self.colors[own as usize];
                let shares: &[(usize, bool, i32)] = match dither {
                    Dither::Floyd => &[(2, false, 7), (0, true, 3), (1, true, 5), (2, true, 1)],
                    Dither::Sierra => &[(2, false, 8), (0, true, 4), (1, true, 4)],
                    _ => &[],
                };
                for (dx, next, share) in shares {
                    let row = if *next { &mut below } else { &mut now };
                    (0..3).for_each(|c| row[x + dx][c] += (want[c] - color[c] as i32) * share);
                }
            }
            std::mem::swap(&mut now, &mut below);
            below.fill([0; 3]);
        }
        out
    }

    /// The picture as the GIF shows it, for the preview.
    pub fn shown(&self, f: &Frame, dither: Dither) -> Frame {
        let places = self.draw(f, dither, None, 0);
        let px = places.iter().zip(&f.px).map(|(i, p)| {
            let [r, g, b] = self.colors[*i as usize];
            if p[3] < 128 { [0; 4] } else { [r, g, b, 255] }
        });
        Frame { w: f.w, h: f.h, px: px.collect() }
    }
}

fn nearest(colors: &[[f32; 3]], c: [f32; 3]) -> usize {
    let mut best = (f32::MAX, 0);
    for (i, o) in colors.iter().enumerate() {
        let d = far(*o, c);
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1
}

/// Writes the pictures one after the other. All of them have the same size.
pub struct Writer {
    out: Vec<u8>,
    w: usize,
    h: usize,
    look: Look,
    palette: Option<Palette>,
    /// Pixels can become clear again, so every picture replaces the whole one before.
    clears: bool,
    /// The last value of each pixel that went into the file.
    held: Vec<[u8; 4]>,
    /// Where the time of the last picture is in the file.
    last: usize,
    /// Hundredths of a second that the pictures before took, and that they should have taken.
    spent: u64,
    wanted: f64,
}

impl Writer {
    /// `count` has the pixels of the whole GIF, if it gets one list of colors.
    pub fn new((w, h): (usize, usize), look: Look, count: Option<&Count>, clears: bool) -> Writer {
        // One place stays free for clear pixels.
        let most = look.most.clamp(2, 256).min(255);
        let palette = match look.colors {
            Colors::Each => None,
            Colors::Fixed => Some(Palette::fixed(most)),
            Colors::Whole => Some(Palette::of(count.unwrap_or(&Count::default()), most)),
        };
        let mut out = b"GIF89a".to_vec();
        out.extend((w as u16).to_le_bytes());
        out.extend((h as u16).to_le_bytes());
        match &palette {
            Some(p) => {
                let bits = bits_for(p.colors.len() + 1);
                out.extend([0x80 | 0x70 | (bits - 1), 0, 0]);
                table(&mut out, &p.colors, bits);
            }
            None => out.extend([0x70, 0, 0]),
        }
        if look.plays != 1 {
            out.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01");
            out.extend(look.plays.saturating_sub(1).to_le_bytes());
            out.push(0);
        }
        Writer { out, w, h, look, palette, clears, held: vec![], last: 0, spent: 0, wanted: 0.0 }
    }

    /// Adds some pictures that each stay for `seconds`.
    pub fn add(&mut self, frames: &[Frame], seconds: f64) {
        // Which pixels stay as they are. Each picture needs the ones before it, so this part runs in order.
        let mut stays: Vec<Option<Vec<bool>>> = vec![];
        for f in frames {
            if self.clears || self.held.is_empty() {
                self.held.clone_from(&f.px);
                stays.push(None);
                continue;
            }
            let calm = self.look.calm;
            let same = |(held, p): (&mut [u8; 4], &[u8; 4])| {
                let same = (0..3).all(|c| held[c].abs_diff(p[c]) <= calm);
                if !same {
                    *held = *p;
                }
                same
            };
            stays.push(Some(self.held.par_iter_mut().with_min_len(8192).zip(&f.px).map(same).collect()));
        }
        let (w, h, look, shared) = (self.w, self.h, self.look, self.palette.as_ref());
        let clears = self.clears;
        let made: Vec<Vec<u8>> = frames
            .par_iter()
            .zip(&stays)
            .map(|(f, stay)| {
                // Only the part that changed goes into the file.
                let (mut x0, mut y0, mut x1, mut y1) = (0, 0, w, h);
                if let Some(stay) = stay {
                    let new = |y: usize| stay[y * w..][..w].iter().any(|s| !s);
                    let Some(first) = (0..h).find(|y| new(*y)) else { return vec![] };
                    (y0, y1) = (first, (0..h).rfind(|y| new(*y)).unwrap_or(first) + 1);
                    let rows = || stay[y0 * w..y1 * w].chunks(w);
                    x0 = rows().filter_map(|r| r.iter().position(|s| !s)).min().unwrap_or(0);
                    x1 = rows().filter_map(|r| r.iter().rposition(|s| !s)).max().unwrap_or(w - 1) + 1;
                }
                let own = shared.is_none().then(|| {
                    let mut count = Count::default();
                    count.add(f);
                    Palette::of(&count, look.most.clamp(2, 256).min(255))
                });
                let palette = own.as_ref().or(shared).expect("one of them is there");
                let clear = palette.colors.len() as u8;
                let places = palette.draw(f, look.dither, stay.as_deref(), clear);
                let cut: Vec<u8> = (y0..y1).flat_map(|y| &places[y * w + x0..y * w + x1]).copied().collect();
                let bits = bits_for(palette.colors.len() + 1);
                // The time comes later, because pictures without a change add theirs to the one before.
                let mut out = vec![0x21, 0xF9, 4, if clears { 9 } else { 5 }, 0, 0, clear, 0, 0x2C];
                for v in [x0, y0, x1 - x0, y1 - y0] {
                    out.extend((v as u16).to_le_bytes());
                }
                match &own {
                    Some(p) => {
                        out.push(0x80 | (bits - 1));
                        table(&mut out, &p.colors, bits);
                    }
                    None => out.push(0),
                }
                out.push(bits);
                let data = [4000, 0].into_iter().map(|patience| lzw::write(bits, &cut, patience)).min_by_key(Vec::len).unwrap_or_default();
                for part in data.chunks(255) {
                    out.push(part.len() as u8);
                    out.extend(part);
                }
                out.push(0);
                out
            })
            .collect();
        for one in made {
            self.wanted += seconds * 100.0;
            let time = (self.wanted.round() as u64).saturating_sub(self.spent).min(65535);
            self.spent += time;
            if one.is_empty() {
                self.last_time(|old| old.saturating_add(time as u16));
                continue;
            }
            let at = self.out.len();
            self.out.extend(one);
            self.out[at + 4..at + 6].copy_from_slice(&(time as u16).to_le_bytes());
            self.last = at + 4;
        }
    }

    fn last_time(&mut self, new: impl Fn(u16) -> u16) {
        if self.last > 0 {
            let old = u16::from_le_bytes([self.out[self.last], self.out[self.last + 1]]);
            self.out[self.last..self.last + 2].copy_from_slice(&new(old).to_le_bytes());
        }
    }

    /// The size of the file until now.
    pub fn len(&self) -> usize {
        self.out.len()
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.out.push(0x3B);
        self.out
    }
}

/// The bits for this many colors. The format has no table with fewer than two bits per color code.
fn bits_for(count: usize) -> u8 {
    (count.next_power_of_two().trailing_zeros() as u8).clamp(2, 8)
}

fn table(out: &mut Vec<u8>, colors: &[[u8; 3]], bits: u8) {
    out.extend(colors.as_flattened());
    out.resize(out.len() + ((1 << bits) - colors.len()) * 3, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moving(n: usize) -> Frame {
        let mut f = Frame::new(120, 80, [30, 60, 120, 255]);
        for y in 20..50 {
            for x in 10 + n * 3..40 + n * 3 {
                f.px[y * 120 + x] = [(x * 2) as u8, (y * 4) as u8, 40, 255];
            }
        }
        f
    }

    fn read(gif: &[u8]) -> Vec<(u16, Vec<u8>)> {
        use image::AnimationDecoder;
        let frames = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(gif)).unwrap().into_frames();
        frames.map(|f| f.unwrap()).map(|f| ((f.delay().numer_denom_ms().0 / 10) as u16, f.into_buffer().into_raw())).collect()
    }

    #[test]
    fn a_gif_comes_back_as_it_was() {
        let frames: Vec<Frame> = (0..9).map(|n| moving(n.min(6))).collect();
        for colors in [Colors::Whole, Colors::Each, Colors::Fixed] {
            for dither in [Dither::Sierra, Dither::Floyd, Dither::Bayer, Dither::None] {
                let look = Look { colors, most: 256, dither, calm: 0, plays: 0 };
                let mut count = Count::default();
                frames.iter().for_each(|f| count.add(f));
                let mut w = Writer::new((120, 80), look, Some(&count), false);
                w.add(&frames[..4], 1.0 / 12.0);
                w.add(&frames[4..], 1.0 / 12.0);
                let back = read(&w.finish());
                // The last pictures are the same, so they are one that stays longer.
                assert_eq!(back.len(), 7);
                assert_eq!(back.iter().map(|b| b.0).sum::<u16>(), 75);
                if colors != Colors::Fixed {
                    let off = |a: &[u8], b: &Frame| a.iter().zip(b.bytes()).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f64 / a.len() as f64;
                    assert!(back.iter().zip(&frames).all(|(a, b)| off(&a.1, b) < 1.5), "{colors:?} {dither:?} {}", off(&back[3].1, &frames[3]));
                }
            }
        }
    }

    #[test]
    fn clear_pixels_stay_clear() {
        let frame = |n: usize| {
            let mut f = moving(n);
            f.px.iter_mut().filter(|p| **p == [30, 60, 120, 255]).for_each(|p| *p = [0; 4]);
            f
        };
        let frames: Vec<Frame> = (0..3).map(frame).collect();
        let mut w = Writer::new((120, 80), Look { colors: Colors::Each, most: 64, dither: Dither::None, calm: 3, plays: 3 }, None, true);
        w.add(&frames, 0.1);
        for (a, b) in read(&w.finish()).iter().zip(&frames) {
            assert!(a.1.as_chunks::<4>().0.iter().zip(&b.px).all(|(a, b)| a[3] == b[3]));
        }
    }
}
