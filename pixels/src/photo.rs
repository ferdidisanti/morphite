//! Image Editor: crops, turns and straightens a picture, and changes its light, its colors and its detail.
//! All steps work with 16 bits per channel, so several changes together leave no visible steps in a sky.

use crate::frame::{Frame, Rgb, add, hash, lerp, luma, mix, noise, smooth, turn_hue};
use rayon::prelude::*;

type Pixel = [u16; 4];

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Photo {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Pixel>,
}

/// Which part of the picture stays, and how it lies.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    /// Quarter turns to the right. The mirror comes after them.
    pub turns: i32,
    pub mirror: bool,
    /// Degrees to the right. The picture grows until it has no empty corners.
    pub angle: f32,
    /// Left, top, width and height, as parts of the turned picture.
    pub crop: [f32; 4],
}

pub const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

impl Default for Place {
    fn default() -> Self {
        Place { turns: 0, mirror: false, angle: 0.0, crop: WHOLE }
    }
}

impl Place {
    /// The size of the picture after the quarter turns.
    pub fn turned(&self, (w, h): (usize, usize)) -> (usize, usize) {
        if self.turns % 2 == 0 { (w, h) } else { (h, w) }
    }

    /// How much the picture grows so that a small turn leaves no empty corner.
    pub fn growth(&self, size: (usize, usize)) -> f32 {
        let (w, h) = self.turned(size);
        let (sin, cos) = self.angle.to_radians().abs().sin_cos();
        let shape = w as f32 / h.max(1) as f32;
        cos + sin * shape.max(1.0 / shape)
    }

    /// The size of the result, with as many pixels as the part has in the file.
    pub fn size(&self, size: (usize, usize)) -> (usize, usize) {
        let (w, h) = self.turned(size);
        let k = self.growth(size);
        let side = |part: f32, all: usize| ((part * all as f32 / k).round() as usize).clamp(1, all.max(1));
        (side(self.crop[2], w), side(self.crop[3], h))
    }
}

/// The changes of the pixels. Most go from -1 to 1, and 0 changes nothing.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Look {
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub warmth: f32,
    pub tint: f32,
    pub vibrance: f32,
    pub saturation: f32,
    /// A part of a full turn around the color wheel.
    pub hue: f32,
    pub clarity: f32,
    pub sharpen: f32,
    pub smooth: f32,
    pub blur: f32,
    /// The place in `FILTERS`, and how much of it shows.
    pub filter: usize,
    pub filter_part: f32,
    pub vignette: f32,
    pub grain: f32,
    /// Light that spreads from the bright parts.
    pub glow: f32,
    pub fade: f32,
}

/// A ready mix of colors.
pub struct Filter {
    pub name: &'static str,
    saturation: f32,
    contrast: f32,
    /// How light black becomes.
    lift: f32,
    gain: Rgb,
    /// Colors that come on top of the dark and of the light parts.
    dark: Rgb,
    light: Rgb,
}

const fn filter(name: &'static str, saturation: f32, contrast: f32, lift: f32, gain: Rgb, dark: Rgb, light: Rgb) -> Filter {
    Filter { name, saturation, contrast, lift, gain, dark, light }
}

const EVEN: Rgb = [1.0; 3];
const NO: Rgb = [0.0; 3];

pub const FILTERS: [Filter; 17] = [
    filter("None", 1.0, 0.0, 0.0, EVEN, NO, NO),
    filter("Vivid", 1.35, 0.25, 0.0, EVEN, NO, NO),
    filter("Warm", 1.05, 0.05, 0.0, [1.06, 1.01, 0.90], NO, [0.02, 0.01, 0.0]),
    filter("Cool", 0.95, 0.05, 0.0, [0.92, 1.0, 1.07], NO, [0.0, 0.01, 0.02]),
    filter("Golden", 1.1, 0.10, 0.02, [1.08, 1.0, 0.82], [0.03, 0.01, 0.0], [0.04, 0.02, -0.04]),
    filter("Cinema", 1.05, 0.25, 0.01, EVEN, [-0.04, 0.02, 0.05], [0.06, 0.01, -0.06]),
    filter("Film", 0.88, 0.20, 0.05, [1.02, 1.0, 0.95], [0.0, 0.02, 0.02], [0.03, 0.02, -0.02]),
    filter("Chrome", 0.78, 0.40, 0.0, [0.98, 1.0, 1.02], [0.0, 0.0, 0.02], NO),
    filter("Matte", 0.85, -0.10, 0.10, EVEN, [0.01, 0.0, 0.02], NO),
    filter("Faded", 0.65, -0.15, 0.14, [1.02, 1.0, 0.96], [0.02, 0.0, 0.04], [0.02, 0.01, -0.02]),
    filter("Rose", 0.95, 0.0, 0.04, [1.05, 0.96, 1.0], [0.03, 0.0, 0.02], [0.03, -0.01, 0.01]),
    filter("Forest", 0.90, 0.10, 0.02, [0.95, 1.03, 0.92], [-0.02, 0.03, 0.0], [0.02, 0.02, -0.03]),
    filter("Dusk", 0.90, 0.12, 0.03, [0.98, 0.94, 1.08], [0.02, -0.01, 0.08], [0.06, 0.0, 0.0]),
    filter("Sepia", 0.0, 0.05, 0.03, EVEN, [0.06, 0.02, -0.03], [0.05, 0.0, -0.13]),
    filter("Mono", 0.0, 0.10, 0.0, EVEN, NO, NO),
    filter("Noir", 0.0, 0.75, 0.0, [0.98, 0.98, 0.98], [-0.03, -0.03, -0.03], NO),
    filter("Silver", 0.0, -0.10, 0.08, EVEN, [0.0, 0.01, 0.03], [0.0, 0.0, 0.01]),
];

fn part(p: Pixel) -> Rgb {
    [p[0] as f32 / 65535.0, p[1] as f32 / 65535.0, p[2] as f32 / 65535.0]
}

fn solid(c: Rgb, a: u16) -> Pixel {
    let v = |v: f32| (v * 65535.0 + 0.5) as u16;
    [v(c[0]), v(c[1]), v(c[2]), a]
}

/// More or less contrast around the middle, from -1 to 1. Black and white stay when it is above 0.
fn curve(v: f32, k: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if k <= 0.0 {
        return 0.5 + (v - 0.5) * (1.0 + 0.7 * k);
    }
    let s = if v < 0.5 { 2.0 * v * v } else { 1.0 - 2.0 * (1.0 - v) * (1.0 - v) };
    lerp(v, s, k)
}

impl Filter {
    fn apply(&self, c: Rgb) -> Rgb {
        let c: Rgb = std::array::from_fn(|i| curve(c[i] * self.gain[i], self.contrast));
        let l = luma(c);
        let (dark, light) = ((1.0 - l) * (1.0 - l), l * l);
        std::array::from_fn(|i| {
            let v = lerp(l, c[i], self.saturation) + self.dark[i] * dark + self.light[i] * light;
            self.lift + v.clamp(0.0, 1.0) * (1.0 - self.lift)
        })
    }
}

impl Look {
    /// True if no pixel changes.
    pub fn is_none(&self) -> bool {
        let filter = if self.filter_part <= 0.0 { 0 } else { self.filter };
        Look { filter, filter_part: 0.0, ..*self } == Look::default() && filter == 0
    }

    fn colors(&self) -> bool {
        !Look { sharpen: 0.0, smooth: 0.0, blur: 0.0, glow: 0.0, ..*self }.is_none()
    }

    /// The new light of every value of one channel.
    fn table(&self, gain: f32) -> Vec<f32> {
        let light = 2f32.powf(self.exposure * 2.0);
        (0..=u16::MAX).into_par_iter().with_min_len(4096).map(|v| {
            let v = v as f32 / 65535.0;
            let mut v = v;
            if light != 1.0 || gain != 1.0 {
                let linear = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
                // More light comes closer to white and does not cut it off.
                let lit = if light > 1.0 { 1.0 - (1.0 - linear).powf(light) } else { linear * light };
                let lit = (lit * gain).min(1.0);
                v = if lit <= 0.0031308 { lit * 12.92 } else { 1.055 * lit.powf(1.0 / 2.4) - 0.055 };
            }
            v += 0.25 * self.blacks * (1.0 - v).powi(4) + 0.25 * self.whites * v.powi(4);
            v = if self.contrast == 0.0 { v.clamp(0.0, 1.0) } else { curve(v, self.contrast) };
            lerp(v, 0.12 + v * 0.82, self.fade)
        }).collect()
    }
}

/// The light of the surroundings of each place, as a small picture.
struct Soft {
    w: usize,
    h: usize,
    light: Vec<f32>,
}

impl Soft {
    fn of(p: &Photo) -> Soft {
        const SIDE: f32 = 192.0;
        let k = (SIDE / p.w.max(p.h) as f32).min(1.0);
        let (w, h) = (((p.w as f32 * k).round() as usize).max(1), ((p.h as f32 * k).round() as usize).max(1));
        let mut light = vec![0.0; w * h];
        light.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let (y0, y1) = (y * p.h / h, ((y + 1) * p.h / h).max(y * p.h / h + 1));
            for (x, to) in row.iter_mut().enumerate() {
                let (x0, x1) = (x * p.w / w, ((x + 1) * p.w / w).max(x * p.w / w + 1));
                let sum: f32 = (y0..y1).map(|y| p.px[y * p.w + x0..y * p.w + x1].iter().map(|p| luma(part(*p))).sum::<f32>()).sum();
                *to = sum / ((x1 - x0) * (y1 - y0)) as f32;
            }
        });
        for _ in 0..2 {
            for across in [true, false] {
                let old = light.clone();
                let r = 3i32;
                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        let at = |d: i32| if across { old[y as usize * w + (x + d).clamp(0, w as i32 - 1) as usize] } else { old[(y + d).clamp(0, h as i32 - 1) as usize * w + x as usize] };
                        light[y as usize * w + x as usize] = (-r..=r).map(at).sum::<f32>() / (2 * r + 1) as f32;
                    }
                }
            }
        }
        Soft { w, h, light }
    }

    /// The light at a place from 0 to 1.
    fn at(&self, u: f32, v: f32) -> f32 {
        let (x, y) = ((u * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (v * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (a, b) = (x - x0 as f32, y - y0 as f32);
        let l = |x: usize, y: usize| self.light[y * self.w + x];
        lerp(lerp(l(x0, y0), l(x1, y0), a), lerp(l(x0, y1), l(x1, y1), a), b)
    }
}

/// Makes a color lighter or darker without cutting off the light parts.
fn lit(c: Rgb, k: f32) -> Rgb {
    if k > 1.0 { c.map(|v| v * k / (1.0 + v * (k - 1.0))) } else { c.map(|v| v * k) }
}

impl Photo {
    pub fn from_frame(f: &Frame) -> Photo {
        Photo { w: f.w, h: f.h, px: f.px.par_iter().with_min_len(4096).map(|p| p.map(|v| v as u16 * 257)).collect() }
    }

    pub fn from_words(w: usize, h: usize, words: Vec<u16>) -> Photo {
        Photo { w, h, px: words.as_chunks::<4>().0.to_vec() }
    }

    /// The same picture with 8 bits per channel.
    pub fn frame(&self) -> Frame {
        Frame { w: self.w, h: self.h, px: self.px.par_iter().with_min_len(4096).map(|p| p.map(|v| ((v as u32 + 128) / 257) as u8)).collect() }
    }

    fn unit(&self) -> f32 {
        self.w.max(self.h) as f32
    }

    /// Crops, turns and straightens. Without straightening, every pixel keeps its value.
    pub fn placed(&self, p: &Place) -> Photo {
        let own = (self.w, self.h);
        let (tw, th) = p.turned(own);
        let (w, h) = p.size(own);
        // From a pixel of the turned picture to one of the file.
        let back = |x: f32, y: f32| {
            let x = if p.mirror { tw as f32 - 1.0 - x } else { x };
            match p.turns.rem_euclid(4) {
                0 => (x, y),
                1 => (y, tw as f32 - 1.0 - x),
                2 => (tw as f32 - 1.0 - x, th as f32 - 1.0 - y),
                _ => (th as f32 - 1.0 - y, x),
            }
        };
        let mut px = vec![[0; 4]; w * h];
        if p.angle == 0.0 {
            let (left, top) = (((p.crop[0] * tw as f32).round() as usize).min(tw - w), ((p.crop[1] * th as f32).round() as usize).min(th - h));
            px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
                for (x, to) in row.iter_mut().enumerate() {
                    let (sx, sy) = back((x + left) as f32, (y + top) as f32);
                    *to = self.px[sy as usize * self.w + sx as usize];
                }
            });
            return Photo { w, h, px };
        }
        let k = p.growth(own);
        let (sin, cos) = p.angle.to_radians().sin_cos();
        let (mx, my) = (tw as f32 / 2.0, th as f32 / 2.0);
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, to) in row.iter_mut().enumerate() {
                let fx = (p.crop[0] + (x as f32 + 0.5) / w as f32 * p.crop[2]) * tw as f32 - mx;
                let fy = (p.crop[1] + (y as f32 + 0.5) / h as f32 * p.crop[3]) * th as f32 - my;
                let (sx, sy) = back((fx * cos + fy * sin) / k + mx - 0.5, (fy * cos - fx * sin) / k + my - 0.5);
                *to = self.between(sx, sy);
            }
        });
        Photo { w, h, px }
    }

    /// The color between 16 pixels. It stays sharper than one between 4.
    fn between(&self, x: f32, y: f32) -> Pixel {
        let (x0, y0) = (x.floor(), y.floor());
        let weights = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
        };
        let (wx, wy) = (weights(x - x0), weights(y - y0));
        let mut sum = [0f32; 4];
        for (j, b) in wy.iter().enumerate() {
            let row = (y0 as i32 + j as i32 - 1).clamp(0, self.h as i32 - 1) as usize * self.w;
            for (i, a) in wx.iter().enumerate() {
                let p = self.px[row + (x0 as i32 + i as i32 - 1).clamp(0, self.w as i32 - 1) as usize];
                // A clear pixel has no color to give.
                let k = a * b * p[3] as f32;
                (0..3).for_each(|c| sum[c] += p[c] as f32 * k);
                sum[3] += k;
            }
        }
        if sum[3] < 1.0 {
            return [0; 4];
        }
        let a = sum[3];
        [sum[0] / a, sum[1] / a, sum[2] / a, a].map(|v| v.clamp(0.0, 65535.0).round() as u16)
    }

    /// A soft picture. `spread` is in pixels.
    fn soft(&self, spread: f32) -> Photo {
        let reach = (spread * 2.6).ceil().max(1.0) as i32;
        let raw: Vec<f32> = (-reach..=reach).map(|d| (-(d * d) as f32 / (2.0 * spread * spread)).exp()).collect();
        let all: f32 = raw.iter().sum();
        let weights: Vec<f32> = raw.iter().map(|v| v / all).collect();
        let done = |sum: [f32; 4]| if sum[3] < 1.0 { [0; 4] } else { [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3]].map(|v| (v + 0.5) as u16) };
        let put = |sum: &mut [f32; 4], p: Pixel, k: f32| {
            let a = p[3] as f32 * k;
            sum[0] += p[0] as f32 * a;
            sum[1] += p[1] as f32 * a;
            sum[2] += p[2] as f32 * a;
            sum[3] += a;
        };
        let (w, h) = (self.w, self.h);
        let mut half = vec![[0; 4]; w * h];
        half.par_chunks_mut(w).zip(self.px.par_chunks(w)).for_each(|(to, from)| {
            for (x, to) in to.iter_mut().enumerate() {
                let mut sum = [0.0; 4];
                for (i, k) in weights.iter().enumerate() {
                    put(&mut sum, from[(x as i32 + i as i32 - reach).clamp(0, w as i32 - 1) as usize], *k);
                }
                *to = done(sum);
            }
        });
        let mut px = vec![[0; 4]; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, to)| {
            let mut sums = vec![[0.0; 4]; w];
            for (i, k) in weights.iter().enumerate() {
                let from = (y as i32 + i as i32 - reach).clamp(0, h as i32 - 1) as usize * w;
                sums.iter_mut().zip(&half[from..from + w]).for_each(|(s, p)| put(s, *p, *k));
            }
            to.iter_mut().zip(sums).for_each(|(t, s)| *t = done(s));
        });
        Photo { w, h, px }
    }

    /// The mean of squares of `n` by `n` pixels.
    fn shrunk(&self, n: usize) -> Photo {
        let (w, h) = (self.w.div_ceil(n), self.h.div_ceil(n));
        let mut px = vec![[0; 4]; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, to) in row.iter_mut().enumerate() {
                let mut sum = [0u64; 4];
                for y in y * n..((y + 1) * n).min(self.h) {
                    for p in &self.px[y * self.w + x * n..y * self.w + ((x + 1) * n).min(self.w)] {
                        let a = p[3] as u64;
                        (0..3).for_each(|i| sum[i] += p[i] as u64 * a);
                        sum[3] += a;
                    }
                }
                let count = (((x + 1) * n).min(self.w) - x * n) * (((y + 1) * n).min(self.h) - y * n);
                if sum[3] > 0 {
                    *to = [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3] / count as u64].map(|v| v as u16);
                }
            }
        });
        Photo { w, h, px }
    }

    fn blurred(&self, spread: f32) -> Photo {
        // A wide blur works on a small copy, which looks the same.
        let n = ((spread / 3.0) as usize).max(1);
        if n == 1 {
            return self.soft(spread);
        }
        let small = self.shrunk(n).soft(spread / n as f32);
        let mut px = vec![[0; 4]; self.px.len()];
        px.par_chunks_mut(self.w).enumerate().for_each(|(y, row)| {
            for (x, to) in row.iter_mut().enumerate() {
                *to = small.between((x as f32 + 0.5) / n as f32 - 0.5, (y as f32 + 0.5) / n as f32 - 0.5);
            }
        });
        Photo { w: self.w, h: self.h, px }
    }

    /// Takes the noise out of flat areas and leaves the edges.
    fn calmed(&self, strength: f32) -> Photo {
        let step = (self.unit() / 3000.0).round().max(1.0) as i32;
        let near = (0.03 + 0.12 * strength) * 65535.0 * 3.0;
        let mut px = vec![[0; 4]; self.px.len()];
        px.par_chunks_mut(self.w).enumerate().for_each(|(y, row)| {
            for (x, to) in row.iter_mut().enumerate() {
                let own = self.px[y * self.w + x];
                let (mut sum, mut all) = ([0f32; 3], 0f32);
                for dy in -2..=2 {
                    let from = (y as i32 + dy * step).clamp(0, self.h as i32 - 1) as usize * self.w;
                    for dx in -2..=2 {
                        let p = self.px[from + (x as i32 + dx * step).clamp(0, self.w as i32 - 1) as usize];
                        let off = (p[0].abs_diff(own[0]) as f32 + p[1].abs_diff(own[1]) as f32 + p[2].abs_diff(own[2]) as f32) / near;
                        let k = (1.0 - off * off).max(0.0) * p[3] as f32;
                        (0..3).for_each(|i| sum[i] += p[i] as f32 * k);
                        all += k;
                    }
                }
                *to = if all > 0.0 { [(sum[0] / all) as u16, (sum[1] / all) as u16, (sum[2] / all) as u16, own[3]] } else { own };
            }
        });
        Photo { w: self.w, h: self.h, px }
    }

    /// Makes edges clearer. Only the light changes, so that no colored lines appear.
    fn sharpened(mut self, strength: f32) -> Photo {
        let soft = self.soft((self.unit() / 3000.0).max(0.7));
        self.px.par_iter_mut().with_min_len(4096).zip(&soft.px).for_each(|(p, s)| {
            let c = part(*p);
            let d = (luma(c) - luma(part(*s))) * strength * 2.0;
            *p = solid(c.map(|v| (v + d).clamp(0.0, 1.0)), p[3]);
        });
        self
    }

    /// Spreads light from the bright parts. It only adds light, so nothing gets darker.
    fn glowing(mut self, strength: f32) -> Photo {
        let px = self.px.par_iter().with_min_len(4096).map(|p| {
            let c = part(*p);
            let k = smooth(0.4, 0.95, luma(c));
            solid(c.map(|v| v * k), p[3])
        });
        let light = Photo { w: self.w, h: self.h, px: px.collect() }.blurred((0.018 * self.unit()).max(0.5));
        self.px.par_iter_mut().with_min_len(4096).zip(&light.px).for_each(|(p, l)| {
            let (c, l) = (part(*p), part(*l));
            *p = solid(std::array::from_fn(|i| 1.0 - (1.0 - c[i]) * (1.0 - l[i] * strength)), p[3]);
        });
        self
    }

    /// Gives the picture its new look.
    pub fn looked(mut self, look: &Look) -> Photo {
        if look.smooth > 0.0 {
            self = self.calmed(look.smooth);
        }
        if look.blur > 0.0 {
            self = self.blurred((look.blur * look.blur * 0.03 * self.unit()).max(0.3));
        }
        if look.sharpen > 0.0 {
            self = self.sharpened(look.sharpen);
        }
        if look.glow > 0.0 {
            self = self.glowing(look.glow);
        }
        if !look.colors() {
            return self;
        }
        // The three colors of light get stronger or weaker, and the light as a whole stays.
        let gain = [1.0 + 0.35 * look.warmth + 0.12 * look.tint, 1.0 - 0.18 * look.tint, 1.0 - 0.35 * look.warmth + 0.12 * look.tint];
        let even = if look.warmth == 0.0 && look.tint == 0.0 { 1.0 } else { 0.2126 * gain[0] + 0.7152 * gain[1] + 0.0722 * gain[2] };
        let tables = gain.map(|g| look.table(g / even));
        let local = look.highlights != 0.0 || look.shadows != 0.0 || look.clarity != 0.0;
        let around = local.then(|| Soft::of(&self));
        let filter = (look.filter > 0 && look.filter_part > 0.0).then(|| &FILTERS[look.filter.min(FILTERS.len() - 1)]);
        let (w, h, unit) = (self.w, self.h, self.unit());
        let grain = (unit / 1400.0).max(1.0);
        self.px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let v = (y as f32 + 0.5) / h as f32;
            for (x, p) in row.iter_mut().enumerate() {
                let u = (x as f32 + 0.5) / w as f32;
                let own = part(*p);
                let mut c: Rgb = std::array::from_fn(|i| tables[i][p[i] as usize]);
                if let Some(around) = &around {
                    let near = around.at(u, v);
                    // The surroundings decide, so the detail in a dark or light part stays. At an edge between
                    // both, a pixel decides for itself. Otherwise a bright line would follow the edge.
                    let l = luma(own);
                    let base = lerp(near, l, smooth(0.0, 0.06, (l - near).abs()));
                    let new = tables[1][(base.clamp(0.0, 1.0) * 65535.0) as usize];
                    let light = 1.1 * look.shadows * (1.0 - smooth(0.0, 0.7, new)) + 0.42 * look.highlights * smooth(0.35, 1.0, new);
                    if light != 0.0 {
                        c = lit(c, 2f32.powf(light));
                    }
                    if look.clarity != 0.0 {
                        let l = luma(c);
                        let d = (luma(own) - near) * look.clarity * 2.4 * l * (1.0 - l);
                        c = c.map(|v| v + d);
                    }
                }
                if look.hue != 0.0 {
                    c = turn_hue(c, look.hue);
                }
                if look.saturation != 0.0 || look.vibrance != 0.0 {
                    let l = luma(c);
                    let span = c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
                    // Vibrance leaves colors that are strong already.
                    let k = (1.0 + look.saturation) * (1.0 + look.vibrance * (1.0 - span.clamp(0.0, 1.0)).powi(2));
                    c = c.map(|v| l + (v - l) * k);
                }
                if let Some(f) = filter {
                    let c0 = c.map(|v| v.clamp(0.0, 1.0));
                    c = mix(c0, f.apply(c0), look.filter_part);
                }
                if look.vignette != 0.0 {
                    let far = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt() / 0.7071;
                    let k = smooth(0.35, 1.05, far) * look.vignette.abs();
                    c = if look.vignette > 0.0 { c.map(|v| v * (1.0 - 0.85 * k)) } else { c.map(|v| lerp(v, 1.0, 0.85 * k)) };
                }
                if look.grain > 0.0 {
                    let (gx, gy) = (x as f32 / grain, y as f32 / grain);
                    let n = if grain <= 1.0 { hash(x as i32, y as i32, 7) } else { noise(gx, gy, 7) } - 0.5;
                    let l = luma(c).clamp(0.0, 1.0);
                    c = add(c, [n * look.grain * (0.10 + 0.5 * l * (1.0 - l)); 3]);
                }
                *p = solid(c.map(|v| v.clamp(0.0, 1.0)), p[3]);
            }
        });
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(w: usize, h: usize) -> Photo {
        let px = (0..w * h).map(|i| [(i % w * 1000) as u16, (i / w * 1300) as u16, (i * 37) as u16, 65535]).collect();
        Photo { w, h, px }
    }

    #[test]
    fn nothing_changes_without_a_wish() {
        let p = scene(31, 20);
        assert_eq!(p.placed(&Place::default()), p);
        assert_eq!(p.clone().looked(&Look { filter_part: 1.0, ..Default::default() }), p);
        assert_eq!(p.clone().looked(&Look { filter: 5, filter_part: 0.0, ..Default::default() }), p);
        let f = p.frame();
        assert_eq!(Photo::from_frame(&f).frame(), f);
    }

    #[test]
    fn turns_and_mirrors_move_every_pixel() {
        let p = scene(5, 3);
        let turned = |turns, mirror| p.placed(&Place { turns, mirror, ..Default::default() });
        let one = turned(1, false);
        assert_eq!((one.w, one.h), (3, 5));
        // The lower left corner comes to the upper left, and the upper left one to the upper right.
        assert_eq!((one.px[0], one.px[2]), (p.px[10], p.px[0]));
        assert_eq!(one.placed(&Place { turns: 1, ..Default::default() }), turned(2, false));
        assert_eq!(one.placed(&Place { turns: 2, ..Default::default() }), turned(3, false));
        assert_eq!(one.placed(&Place { turns: 3, ..Default::default() }), p);
        assert_eq!(turned(0, true).px[..5], [p.px[4], p.px[3], p.px[2], p.px[1], p.px[0]]);
        assert_eq!(one.placed(&Place { mirror: true, ..Default::default() }), turned(1, true));
    }

    #[test]
    fn a_crop_copies_its_part() {
        let p = scene(10, 8);
        let c = p.placed(&Place { crop: [0.2, 0.25, 0.5, 0.5], ..Default::default() });
        assert_eq!((c.w, c.h, c.px[0]), (5, 4, p.px[2 * 10 + 2]));
    }

    #[test]
    fn straightening_leaves_no_empty_corner() {
        let p = Photo { w: 60, h: 40, px: vec![[9000, 30000, 50000, 65535]; 2400] };
        for angle in [-45.0, -3.0, 12.5, 45.0] {
            let s = p.placed(&Place { angle, ..Default::default() });
            assert!(s.w < 60 && s.h < 40 && s.px.iter().all(|c| c.iter().zip(p.px[0]).all(|(a, b)| a.abs_diff(b) < 3)), "{angle}");
        }
        // To the right means that the upper edge goes down on the right side.
        let mut line = Photo { w: 61, h: 61, px: vec![[0, 0, 0, 65535]; 61 * 61] };
        (0..61).for_each(|x| line.px[30 * 61 + x] = [65535; 4]);
        let s = line.placed(&Place { angle: 10.0, ..Default::default() });
        let row = |x: usize| (0..s.h).max_by_key(|y| s.px[y * s.w + x][0]).unwrap();
        assert!(row(s.w - 1) > row(0));
    }

    #[test]
    fn the_light_goes_the_right_way() {
        let p = scene(60, 40);
        let sum = |p: &Photo| p.px.iter().map(|p| luma(part(*p)) as f64).sum::<f64>();
        let old = sum(&p);
        type Set = fn(&mut Look, f32);
        let sets: [Set; 6] = [|l, v| l.exposure = v, |l, v| l.highlights = v, |l, v| l.shadows = v, |l, v| l.whites = v, |l, v| l.blacks = v, |l, v| l.vignette = -v];
        for (i, set) in sets.into_iter().enumerate() {
            let with = |v| {
                let mut l = Look::default();
                set(&mut l, v);
                sum(&p.clone().looked(&l))
            };
            assert!(with(0.6) > old && with(-0.6) < old, "{i}");
        }
        let gray = p.clone().looked(&Look { saturation: -1.0, ..Default::default() });
        assert!(gray.px.iter().all(|p| p[0].abs_diff(p[1]) < 3 && p[1].abs_diff(p[2]) < 3));
        let warm = Photo { w: 1, h: 1, px: vec![[30000, 30000, 30000, 65535]] }.looked(&Look { warmth: 0.5, ..Default::default() });
        assert!(warm.px[0][0] > 30000 && warm.px[0][2] < 30000);
        // A lighter place stays lighter, however strong the change is.
        let steps = Photo { w: 256, h: 1, px: (0..256u16).map(|v| [v * 257, v * 257, v * 257, 65535]).collect() };
        for look in [Look { highlights: -1.0, ..Default::default() }, Look { shadows: 1.0, ..Default::default() }, Look { highlights: -1.0, shadows: 1.0, ..Default::default() }] {
            let p = steps.clone().looked(&look);
            assert!(p.px.windows(2).all(|p| p[1][0] as i32 - p[0][0] as i32 > -200), "{look:?}");
        }
    }

    #[test]
    fn a_glow_spreads_from_bright_parts_only() {
        let mut p = Photo { w: 80, h: 60, px: vec![[9000, 9000, 9000, 65535]; 4800] };
        let glow = Look { glow: 1.0, ..Default::default() };
        assert_eq!(p.clone().looked(&glow), p);
        (0..4800).filter(|i| (35..45).contains(&(i % 80)) && (25..35).contains(&(i / 80))).for_each(|i| p.px[i] = [65535; 4]);
        let s = p.clone().looked(&glow);
        assert!(s.px[30 * 80 + 46][0] > 12000 && s.px[0][0].abs_diff(9000) < 3);
        assert!(s.px.iter().zip(&p.px).all(|(a, b)| a[0].saturating_add(1) >= b[0]));
    }

    #[test]
    fn soft_steps_keep_a_plain_picture_and_clear_pixels() {
        let p = Photo { w: 50, h: 30, px: vec![[20000, 30000, 40000, 65535]; 1500] };
        let s = p.clone().looked(&Look { smooth: 1.0, blur: 1.0, sharpen: 1.0, ..Default::default() });
        assert!(s.px.iter().all(|c| c.iter().zip(p.px[0]).all(|(a, b)| a.abs_diff(b) < 6)), "{:?}", s.px[0]);
        // A clear pixel with another color leaves no trace in its neighbors.
        let mut p = p;
        p.px[700] = [65535, 0, 0, 0];
        let s = p.soft(1.0);
        assert!(s.px.iter().all(|c| c[0].abs_diff(20000) < 6));
    }
}
