//! A picture of an animation, and the small tools that all effects share: samples, blurs, noise and soft shapes.
//! All colors are red, green, blue and alpha. Calculations use values from 0 to 1.

use rayon::prelude::*;

pub type Rgb = [f32; 3];

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

pub fn part(p: [u8; 4]) -> Rgb {
    [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
}

pub fn byte(v: f32) -> u8 {
    (v * 255.0 + 0.5) as u8
}

pub fn solid(c: Rgb, a: u8) -> [u8; 4] {
    [byte(c[0]), byte(c[1]), byte(c[2]), a]
}

/// A color such as 0x7C5CFF.
pub const fn hex(c: u32) -> Rgb {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

pub fn luma(c: Rgb) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

pub fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

pub fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    [lerp(a[0], b[0], k), lerp(a[1], b[1], k), lerp(a[2], b[2], k)]
}

pub fn times(a: Rgb, k: f32) -> Rgb {
    a.map(|v| v * k)
}

pub fn add(a: Rgb, b: Rgb) -> Rgb {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn multiply(a: Rgb, b: Rgb) -> Rgb {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

pub fn screen(a: Rgb, b: Rgb) -> Rgb {
    std::array::from_fn(|i| 1.0 - (1.0 - a[i].min(1.0)) * (1.0 - b[i].clamp(0.0, 1.0)))
}

/// 0 below `a`, 1 above `b`, and a soft step between them.
pub fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A color between several ones, by a value from 0 to 1.
pub fn ramp(colors: &[Rgb], v: f32) -> Rgb {
    let at = v.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let i = (at as usize).min(colors.len().saturating_sub(2));
    if colors.len() < 2 { colors[0] } else { mix(colors[i], colors[i + 1], at - i as f32) }
}

/// A number from 0 to 1 that looks random and is always the same for the same place.
pub fn hash(a: i32, b: i32, c: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ (c as u32).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    ((h ^ h >> 15) >> 8) as f32 / 16_777_216.0
}

/// Soft noise from 0 to 1.
pub fn noise(x: f32, y: f32, seed: i32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (s(x - fx), s(y - fy));
    let at = |dx: i32, dy: i32| hash(ix.wrapping_add(dx), iy.wrapping_add(dy), seed);
    lerp(lerp(at(0, 0), at(1, 0), u), lerp(at(0, 1), at(1, 1), u), v)
}

/// Noise with small parts in the large ones, as in clouds.
pub fn clouds(x: f32, y: f32, seed: i32) -> f32 {
    let (mut sum, mut size, mut k) = (0.0, 0.5, 1.0);
    for i in 0..4 {
        sum += noise(x * k, y * k, seed + i) * size;
        size *= 0.5;
        k *= 2.03;
    }
    sum / 0.9375
}

/// Turns the colors around the color wheel. 1 is a full turn.
pub fn turn_hue(c: Rgb, turn: f32) -> Rgb {
    let (s, k) = (turn * std::f32::consts::TAU).sin_cos();
    let q = (1.0 - k) / 3.0;
    let r = s * 0.577_350_3;
    let [a, b, d] = [q + k, q - r, q + r];
    [a * c[0] + b * c[1] + d * c[2], d * c[0] + a * c[1] + b * c[2], b * c[0] + d * c[1] + a * c[2]]
}

/// A full color of the color wheel.
pub fn hue(turn: f32) -> Rgb {
    [0.0, 2.0 / 3.0, 1.0 / 3.0].map(|o| ((turn + o).rem_euclid(1.0) * 6.0 - 3.0).abs() - 1.0).map(|v| v.clamp(0.0, 1.0))
}

pub fn saturate(c: Rgb, k: f32) -> Rgb {
    let l = luma(c);
    c.map(|v| l + (v - l) * k)
}

pub fn contrast(c: Rgb, k: f32) -> Rgb {
    c.map(|v| (v - 0.5) * k + 0.5)
}

impl Frame {
    pub fn new(w: usize, h: usize, color: [u8; 4]) -> Frame {
        Frame { w, h, px: vec![color; w * h] }
    }

    pub fn from_bytes(w: usize, h: usize, bytes: &[u8]) -> Frame {
        Frame { w, h, px: bytes.as_chunks::<4>().0.to_vec() }
    }

    pub fn bytes(&self) -> &[u8] {
        self.px.as_flattened()
    }

    /// How large a detail is on this picture. A preview and a large result then look alike.
    pub fn unit(&self) -> f32 {
        self.w.max(self.h) as f32 / 480.0
    }

    /// The pixel at a place, or the nearest one at the edge.
    pub fn get(&self, x: i32, y: i32) -> [u8; 4] {
        self.px[y.clamp(0, self.h as i32 - 1) as usize * self.w + x.clamp(0, self.w as i32 - 1) as usize]
    }

    /// The color between four pixels.
    pub fn at(&self, x: f32, y: f32) -> Rgb {
        let (fx, fy) = (x.floor(), y.floor());
        let (u, v) = (x - fx, y - fy);
        let (x, y) = (fx as i32, fy as i32);
        let [a, b, c, d] = [self.get(x, y), self.get(x + 1, y), self.get(x, y + 1), self.get(x + 1, y + 1)];
        std::array::from_fn(|i| lerp(lerp(a[i] as f32, b[i] as f32, u), lerp(c[i] as f32, d[i] as f32, u), v) / 255.0)
    }

    /// Gives every pixel a new color from its place and its old color.
    pub fn each(&self, color: impl Fn(usize, usize, Rgb) -> Rgb + Sync) -> Frame {
        let mut px = vec![[0; 4]; self.px.len()];
        px.par_chunks_mut(self.w).zip(self.px.par_chunks(self.w)).enumerate().for_each(|(y, (to, from))| {
            for (x, (to, p)) in to.iter_mut().zip(from).enumerate() {
                *to = solid(color(x, y, part(*p)), p[3]);
            }
        });
        Frame { w: self.w, h: self.h, px }
    }

    /// Takes every pixel from another place.
    pub fn warp(&self, place: impl Fn(f32, f32) -> (f32, f32) + Sync) -> Frame {
        self.each(|x, y, _| {
            let (x, y) = place(x as f32, y as f32);
            self.at(x, y)
        })
    }

    /// Mixes with another picture of the same size.
    pub fn mixed(&self, other: &Frame, k: f32) -> Frame {
        if k >= 1.0 {
            return other.clone();
        }
        let k = (k.max(0.0) * 256.0) as i32;
        let one = |(a, b): (&[u8; 4], &[u8; 4])| std::array::from_fn(|i| (a[i] as i32 + ((b[i] as i32 - a[i] as i32) * k >> 8)) as u8);
        Frame { w: self.w, h: self.h, px: self.px.par_iter().with_min_len(4096).zip(&other.px).map(one).collect() }
    }

    /// The light of every pixel.
    pub fn light(&self) -> Vec<f32> {
        self.px.par_iter().with_min_len(4096).map(|p| luma(part(*p))).collect()
    }

    /// The same picture in another size. A smaller one takes the mean of its pixels.
    pub fn resized(&self, w: usize, h: usize) -> Frame {
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        let (kx, ky) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        let mut px = vec![[0; 4]; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, to) in row.iter_mut().enumerate() {
                if kx <= 1.0 && ky <= 1.0 {
                    let (sx, sy) = ((x as f32 + 0.5) * kx - 0.5, (y as f32 + 0.5) * ky - 0.5);
                    *to = solid(self.at(sx, sy), self.get(sx.round() as i32, sy.round() as i32)[3]);
                    continue;
                }
                let ends = |i: usize, k: f32, most: usize| {
                    let a = (i as f32 * k) as usize;
                    (a.min(most - 1), (((i + 1) as f32 * k).ceil() as usize).clamp(a + 1, most.max(a + 1)).min(most))
                };
                let ((x0, x1), (y0, y1)) = (ends(x, kx, self.w), ends(y, ky, self.h));
                let mut sum = [0u32; 4];
                for sy in y0..y1 {
                    for p in &self.px[sy * self.w + x0..sy * self.w + x1] {
                        sum.iter_mut().zip(p).for_each(|(s, v)| *s += *v as u32);
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)).max(1) as u32;
                *to = sum.map(|s| ((s + n / 2) / n) as u8);
            }
        });
        Frame { w, h, px }
    }

    fn turned(&self) -> Frame {
        let mut px = vec![[0; 4]; self.px.len()];
        px.par_chunks_mut(self.h).enumerate().for_each(|(x, col)| col.iter_mut().enumerate().for_each(|(y, p)| *p = self.px[y * self.w + x]));
        Frame { w: self.h, h: self.w, px }
    }

    /// Works on each column as if it was a row.
    pub fn columns(&self, work: impl Fn(usize, &mut [[u8; 4]]) + Sync) -> Frame {
        let mut t = self.turned();
        let h = t.w;
        t.px.par_chunks_mut(h).enumerate().for_each(|(x, col)| work(x, col));
        t.turned()
    }

    /// A soft picture. `radius` is in pixels.
    pub fn blur(&self, radius: f32) -> Frame {
        if radius < 0.4 {
            return self.clone();
        }
        // A wide blur works on a small copy.
        let less = (radius / 4.0).floor().max(1.0);
        if less > 1.0 {
            let (w, h) = ((self.w as f32 / less).ceil() as usize, (self.h as f32 / less).ceil() as usize);
            return self.resized(w.max(1), h.max(1)).blur(radius / less).resized(self.w, self.h);
        }
        let r = radius.round().max(1.0) as usize;
        let line = |_: usize, line: &mut [[u8; 4]]| {
            for _ in 0..2 {
                let old = line.to_vec();
                let last = old.len() - 1;
                let mut sum = [0u32; 4];
                let put = |sum: &mut [u32; 4], i: usize, plus: bool| {
                    let p = old[i.min(last)];
                    for c in 0..4 {
                        sum[c] = if plus { sum[c] + p[c] as u32 } else { sum[c] - p[c] as u32 };
                    }
                };
                (0..=2 * r).for_each(|i| put(&mut sum, i.saturating_sub(r), true));
                let n = 2 * r as u32 + 1;
                for (i, to) in line.iter_mut().enumerate() {
                    *to = sum.map(|s| ((s + n / 2) / n) as u8);
                    put(&mut sum, i + r + 1, true);
                    put(&mut sum, i.saturating_sub(r), false);
                }
            }
        };
        let mut f = self.clone();
        let w = f.w;
        f.px.par_chunks_mut(w).enumerate().for_each(|(y, row)| line(y, row));
        f.columns(line)
    }

    /// How much the light changes to the right and downward at every pixel, `step` pixels apart.
    pub fn slopes(&self, step: f32) -> Vec<(f32, f32)> {
        let light = self.light();
        let (w, h) = (self.w as i32, self.h as i32);
        let s = (step.round() as i32).max(1);
        let at = |x: i32, y: i32| light[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
        let mut out = vec![(0.0, 0.0); self.px.len()];
        out.par_chunks_mut(self.w).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let (x, y) = (x as i32, y as i32);
                let [a, b, c, d] = [at(x - s, y - s), at(x + s, y - s), at(x - s, y + s), at(x + s, y + s)];
                *o = (b + d + 2.0 * at(x + s, y) - a - c - 2.0 * at(x - s, y), c + d + 2.0 * at(x, y + s) - a - b - 2.0 * at(x, y - s));
            }
        });
        out
    }

    /// How strong the edges are, from 0 to about 1.
    pub fn edges(&self, step: f32) -> Vec<f32> {
        self.slopes(step).into_par_iter().with_min_len(4096).map(|(a, b)| (a * a + b * b).sqrt() / 2.0).collect()
    }

    /// Flat areas with clear borders, as brushes leave them.
    pub fn brushed(&self, radius: f32) -> Frame {
        let r = (radius.round() as usize).clamp(1, 24);
        let (w, h) = (self.w, self.h);
        // Sums over all pixels above and to the left: the colors, their light and its square.
        let mut sums = vec![[0f64; 5]; (w + 1) * (h + 1)];
        sums[w + 1..].par_chunks_mut(w + 1).zip(self.px.par_chunks(w)).for_each(|(to, from)| {
            let mut run = [0f64; 5];
            for (x, p) in from.iter().enumerate() {
                let c = part(*p);
                let l = luma(c);
                [c[0], c[1], c[2], l, l * l].iter().zip(&mut run).for_each(|(v, r)| *r += *v as f64);
                to[x + 1] = run;
            }
        });
        for y in 1..=h {
            let (above, now) = sums.split_at_mut(y * (w + 1));
            above[(y - 1) * (w + 1)..].iter().zip(&mut now[..w + 1]).for_each(|(a, n)| n.iter_mut().zip(a).for_each(|(n, a)| *n += a));
        }
        self.each(|x, y, own| {
            let mut best = (f64::MAX, own);
            for (dx, dy) in [(0, 0), (r, 0), (0, r), (r, r)] {
                let (x0, y0) = ((x + dx).saturating_sub(r), (y + dy).saturating_sub(r));
                let (x1, y1) = ((x + dx + 1).min(w), (y + dy + 1).min(h));
                let n = ((x1 - x0) * (y1 - y0)) as f64;
                let s = |x: usize, y: usize| &sums[y * (w + 1) + x];
                let mean: [f64; 5] = std::array::from_fn(|i| (s(x1, y1)[i] - s(x0, y1)[i] - s(x1, y0)[i] + s(x0, y0)[i]) / n);
                let spread = mean[4] - mean[3] * mean[3];
                if spread < best.0 {
                    best = (spread, [mean[0] as f32, mean[1] as f32, mean[2] as f32]);
                }
            }
            best.1
        })
    }

    /// Puts a soft disc on the picture. With `shine` it adds light, otherwise it covers.
    pub fn dot(&mut self, x: f32, y: f32, r: f32, color: Rgb, a: f32, shine: bool) {
        self.line(x, y, x, y, r, color, a, shine);
    }

    /// Puts a soft line with round ends on the picture. `r` is half its width.
    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, color: Rgb, a: f32, shine: bool) {
        let edge = r + 1.0;
        let from = |v: f32| (v - edge).floor().max(0.0) as usize;
        let to = |v: f32, most: usize| ((v + edge).ceil().max(0.0) as usize).min(most);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let long = dx * dx + dy * dy;
        for y in from(y0.min(y1))..to(y0.max(y1), self.h) {
            for x in from(x0.min(x1))..to(x0.max(x1), self.w) {
                let (px, py) = (x as f32 - x0, y as f32 - y0);
                let t = if long > 0.0 { ((px * dx + py * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
                let k = a * (r + 0.7 - (px - dx * t).hypot(py - dy * t)).clamp(0.0, 1.0);
                if k > 0.0 {
                    let p = &mut self.px[y * self.w + x];
                    let c = part(*p);
                    *p = solid(if shine { add(c, times(color, k)) } else { mix(c, color, k) }, p[3].max(byte(k)));
                }
            }
        }
    }

    /// Lays a picture with alpha over this one. Its upper left corner is at this place.
    pub fn over(&mut self, top: &Frame, x: i32, y: i32, strength: f32) {
        for row in 0..top.h as i32 {
            let ty = y + row;
            if ty < 0 || ty >= self.h as i32 {
                continue;
            }
            let (from, to) = ((-x).clamp(0, top.w as i32), (self.w as i32 - x).clamp(0, top.w as i32));
            for col in from..to {
                let p = top.px[row as usize * top.w + col as usize];
                let a = p[3] as f32 / 255.0 * strength;
                if a > 0.0 {
                    let t = &mut self.px[ty as usize * self.w + (x + col) as usize];
                    let under = t[3] as f32 / 255.0 * (1.0 - a);
                    let all = a + under;
                    let c = std::array::from_fn(|i| (p[i] as f32 * a + t[i] as f32 * under) / all / 255.0);
                    *t = solid(c, byte(all));
                }
            }
        }
    }
}

/// The shapes of some letters, each in a cell of the same size.
#[derive(Default)]
pub struct Glyphs {
    pub w: usize,
    pub h: usize,
    pub chars: Vec<char>,
    /// How much of each pixel a letter covers, one cell after the other.
    pub cover: Vec<u8>,
}

impl Glyphs {
    pub fn cover(&self, glyph: usize, x: usize, y: usize) -> f32 {
        if x >= self.w || y >= self.h { 0.0 } else { self.cover[(glyph * self.h + y) * self.w + x] as f32 / 255.0 }
    }
}

/// Draws letters for a cell with this width and height.
pub type Letters<'a> = &'a (dyn Fn(&str, usize, usize) -> std::sync::Arc<Glyphs> + Sync);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_picture_stays_plain() {
        let f = Frame::new(37, 21, [10, 200, 90, 255]);
        for g in [f.blur(2.0), f.blur(9.0), f.brushed(4.0), f.warp(|x, y| (x + 3.3, y - 2.0)), f.resized(80, 90).resized(37, 21)] {
            assert_eq!((g.w, g.h), (37, 21));
            assert!(g.px.iter().all(|p| p.iter().zip([10, 200, 90, 255]).all(|(a, b)| a.abs_diff(b) < 2)), "{:?}", g.px[0]);
        }
    }

    #[test]
    fn a_full_turn_of_the_hue_changes_nothing() {
        let c = [0.2, 0.5, 0.8];
        assert!(turn_hue(c, 1.0).iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-3));
        assert_eq!(hue(0.0), [1.0, 0.0, 0.0]);
    }
}
