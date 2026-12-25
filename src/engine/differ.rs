//! Measures how much two pictures differ.

use super::image;
use super::preview::{Pixels, pixels};
use rayon::prelude::*;
use std::path::Path;
use std::sync::LazyLock;

/// What the comparison of two pictures found.
#[derive(Debug, PartialEq)]
pub struct Diff {
    /// The size at which the pictures were compared. It is the size of the smaller one.
    pub w: u32,
    pub h: u32,
    /// How many pixels have exactly the same color, and how many an eye can tell apart.
    pub same: u64,
    pub visible: u64,
    /// The largest difference of a color channel, from 0 to 255.
    pub largest: u8,
    /// The difference of each pixel. Large pictures keep the largest one of a few neighbors.
    pub map: Map,
}

#[derive(Debug, PartialEq)]
pub struct Map {
    pub w: u32,
    pub h: u32,
    pub values: Vec<u8>,
}

/// From here on, most people see that two colors next to each other are not the same.
pub const VISIBLE: f32 = 2.3;
/// The longest side of the map.
const MAP: u32 = 3200;

/// Pictures of another shape do not show the same thing at the same place.
pub fn same_shape(a: (u32, u32), b: (u32, u32)) -> bool {
    let ratio = |s: (u32, u32)| s.0 as f32 / s.1.max(1) as f32;
    (ratio(b) / ratio(a) - 1.0).abs() <= 0.012
}

/// Compares two files at a page or a second.
pub fn files(a: (&Path, f64), b: (&Path, f64), limit: u32) -> Option<Diff> {
    let read = |f: (&Path, f64)| image::look(f.0, limit, f.1).map(pixels);
    let (a, b) = rayon::join(|| read(a), || read(b));
    measure(&a?, &b?)
}

pub fn measure(a: &Pixels, b: &Pixels) -> Option<Diff> {
    if a.w == 0 || b.w == 0 || a.h == 0 || b.h == 0 || !same_shape((a.w, a.h), (b.w, b.h)) {
        return None;
    }
    let (w, h) = (a.w.min(b.w), a.h.min(b.h));
    let mut values = vec![0u8; w as usize * h as usize];
    let (same, visible, largest) = values
        .par_chunks_mut(w as usize)
        .enumerate()
        .map(|(y, row)| {
            let (mut same, mut visible, mut largest) = (0u64, 0u64, 0u8);
            for (x, value) in row.iter_mut().enumerate() {
                let (one, two) = (cell(a, x as u32, y as u32, w, h), cell(b, x as u32, y as u32, w, h));
                if one == two {
                    same += 1;
                    continue;
                }
                *value = apart(one, two);
                largest = largest.max(*value);
                visible += (distance(one, two) >= VISIBLE) as u64;
            }
            (same, visible, largest)
        })
        .reduce(|| (0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2.max(b.2)));
    let mut map = Map { w, h, values };
    while map.w.max(map.h) > MAP {
        map = map.half();
    }
    Some(Diff { w, h, same, visible, largest, map })
}

impl Map {
    /// Half the size. The largest value of four stays, so that a single pixel does not get lost.
    pub fn half(&self) -> Map {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let at = |x: u32, y: u32| self.values[(y.min(self.h - 1) * self.w + x.min(self.w - 1)) as usize];
        let four = |x: u32, y: u32| at(x, y).max(at(x + 1, y)).max(at(x, y + 1)).max(at(x + 1, y + 1));
        Map { w, h, values: (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| four(x * 2, y * 2)).collect() }
    }
}

/// The color of a picture at a pixel of a grid with `w` columns and `h` rows.
fn cell(p: &Pixels, x: u32, y: u32, w: u32, h: u32) -> u32 {
    if (p.w, p.h) == (w, h) {
        return p.pixels[(y * w + x) as usize];
    }
    let span = |i: u32, count: u32, size: u32| {
        let from = (i as u64 * size as u64 / count as u64) as u32;
        (from, (((i + 1) as u64 * size as u64 / count as u64) as u32).clamp(from + 1, size.max(from + 1)))
    };
    mean(p, span(x, w, p.w), span(y, h, p.h))
}

/// The mean color of a part of a picture.
fn mean(p: &Pixels, (left, right): (u32, u32), (top, bottom): (u32, u32)) -> u32 {
    let mut sum = [0u64; 4];
    for y in top..bottom {
        for color in &p.pixels[(y * p.w + left) as usize..(y * p.w + right) as usize] {
            (0..4).for_each(|i| sum[i] += (color >> (i * 8) & 255) as u64);
        }
    }
    let count = ((right - left) as u64 * (bottom - top) as u64).max(1);
    (0..4).fold(0, |all, i| all | (((sum[i] + count / 2) / count) as u32) << (i * 8))
}

/// The color at a point from 0 to 1. `grid` is the size of the smaller picture, so that both show the same area.
pub fn color_at(p: &Pixels, (u, v): (f32, f32), grid: (u32, u32)) -> Option<u32> {
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) || p.pixels.is_empty() {
        return None;
    }
    let (w, h) = (grid.0.clamp(1, p.w), grid.1.clamp(1, p.h));
    Some(cell(p, ((u * w as f32) as u32).min(w - 1), ((v * h as f32) as u32).min(h - 1), w, h))
}

/// The largest difference of a channel, from 0 to 255.
pub fn apart(a: u32, b: u32) -> u8 {
    (0..4).map(|i| (a >> (i * 8) & 255).abs_diff(b >> (i * 8) & 255)).max().unwrap_or(0) as u8
}

/// How far apart two colors are for the eye (CIE 1976).
pub fn distance(a: u32, b: u32) -> f32 {
    let (one, two) = (lab(a), lab(b));
    let color = (0..3).map(|i| (one[i] - two[i]).powi(2)).sum::<f32>().sqrt();
    // A change from clear to solid counts too.
    color.max((a >> 24).abs_diff(b >> 24) as f32 / 2.55)
}

fn lab(color: u32) -> [f32; 3] {
    static LIGHT: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|i| {
            let v = i as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        })
    });
    let [r, g, b] = [16, 8, 0].map(|shift| LIGHT[(color >> shift & 255) as usize]);
    let curve = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let x = curve((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
    let y = curve(0.2126 * r + 0.7152 * g + 0.0722 * b);
    let z = curve((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: u32, h: u32, color: u32) -> Pixels {
        Pixels { w, h, pixels: vec![color; (w * h) as usize].into() }
    }

    #[test]
    fn counts_pixels() {
        let a = plain(4, 2, 0xFF80_8080);
        let mut b = plain(4, 2, 0xFF80_8080);
        assert_eq!(measure(&a, &b).map(|d| (d.same, d.visible, d.largest)), Some((8, 0, 0)));
        std::sync::Arc::make_mut(&mut b.pixels)[1] = 0xFF81_8080;
        std::sync::Arc::make_mut(&mut b.pixels)[6] = 0xFFFF_8080;
        let d = measure(&a, &b).unwrap();
        assert_eq!((d.same, d.visible, d.largest), (6, 1, 127));
        assert_eq!(d.map.values, [0, 1, 0, 0, 0, 0, 127, 0]);
        assert_eq!(d.map.half().values, [1, 127]);
    }

    #[test]
    fn sizes_can_differ_but_not_shapes() {
        let mut large = plain(8, 4, 0xFF00_0000);
        // Two of four pixels make half the light.
        std::sync::Arc::make_mut(&mut large.pixels)[0] = 0xFF64_6464;
        std::sync::Arc::make_mut(&mut large.pixels)[1] = 0xFF64_6464;
        let d = measure(&large, &plain(4, 2, 0xFF00_0000)).unwrap();
        assert_eq!((d.w, d.h, d.same, d.largest), (4, 2, 7, 50));
        assert!(measure(&large, &plain(4, 4, 0)).is_none());
        assert_eq!(color_at(&large, (0.05, 0.05), (4, 2)), Some(0xFF32_3232));
        assert_eq!(color_at(&large, (1.2, 0.5), (4, 2)), None);
    }

    #[test]
    fn distances() {
        assert_eq!(distance(0xFF12_3456, 0xFF12_3456), 0.0);
        assert!((distance(0xFF00_0000, 0xFFFF_FFFF) - 100.0).abs() < 0.1);
        assert!(distance(0xFF80_8080, 0xFF81_8080) < VISIBLE);
    }
}
