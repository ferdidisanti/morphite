//! Reduces a picture to a few colors, so that its PNG file gets much smaller.

use image::RgbaImage;
use rayon::prelude::*;
use rustc_hash::FxHashMap;

/// Similar colors of a picture, counted together.
struct Bucket {
    count: u32,
    sum: [u64; 4],
    first: [u8; 4],
    /// True if all pixels in it have the same color.
    pure: bool,
}

impl Bucket {
    fn mean(&self) -> [f32; 4] {
        self.sum.map(|s| s as f32 / self.count as f32)
    }
}

/// Pixels with the same key count as one color while the palette is made.
fn key(p: [u8; 4]) -> u32 {
    p.iter().fold(0, |k, v| k << 6 | (v >> 2) as u32)
}

fn distance(a: [f32; 4], b: [f32; 4]) -> f32 {
    // A wrong transparency is easier to see than a wrong color.
    let [r, g, b_, t] = std::array::from_fn(|i| (a[i] - b[i]) * (a[i] - b[i]));
    r * 2.0 + g * 4.0 + b_ + t * 6.0
}

fn nearest(palette: &[[f32; 4]], color: [f32; 4]) -> usize {
    let mut best = (f32::MAX, 0);
    for (i, p) in palette.iter().enumerate() {
        let d = distance(*p, color);
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1
}

/// Splits the colors into groups of similar ones, and takes the middle of each group.
fn split(buckets: &[Bucket], colors: usize) -> Vec<[f32; 4]> {
    // The spread of a group, and the channel and the place to split it.
    let measure = |group: &[usize]| {
        let total: f64 = group.iter().map(|i| buckets[*i].count as f64).sum();
        let mut best = (0.0, 0, 0f32);
        for channel in 0..4 {
            let (mut sum, mut square) = (0f64, 0f64);
            for i in group {
                let (n, v) = (buckets[*i].count as f64, buckets[*i].mean()[channel] as f64);
                sum += n * v;
                square += n * v * v;
            }
            let spread = (square - sum * sum / total) * [2.0, 4.0, 1.0, 6.0][channel];
            if spread > best.0 {
                best = (spread, channel, (sum / total) as f32);
            }
        }
        best
    };
    let all: Vec<usize> = (0..buckets.len()).collect();
    let first = measure(&all);
    let mut groups = vec![(all, first)];
    while groups.len() < colors {
        let Some(widest) = (0..groups.len()).max_by(|a, b| groups[*a].1.0.total_cmp(&groups[*b].1.0)) else { break };
        let (group, (_, channel, at)) = groups.swap_remove(widest);
        let (low, high): (Vec<usize>, Vec<usize>) = group.into_iter().partition(|i| buckets[*i].mean()[channel] <= at);
        if low.is_empty() || high.is_empty() {
            groups.push((if low.is_empty() { high } else { low }, (0.0, 0, 0.0)));
            if groups.iter().all(|g| g.1.0 <= 0.0) {
                break;
            }
            continue;
        }
        for half in [low, high] {
            let m = measure(&half);
            groups.push((half, m));
        }
    }
    groups.iter().map(|(group, _)| middle(buckets, group)).collect()
}

fn middle(buckets: &[Bucket], group: &[usize]) -> [f32; 4] {
    let count: u64 = group.iter().map(|i| buckets[*i].count as u64).sum();
    std::array::from_fn(|c| group.iter().map(|i| buckets[*i].sum[c]).sum::<u64>() as f32 / count.max(1) as f32)
}

/// Keeps at most `colors` colors, from 2 to 256. Small errors go to the pixels next to them, so that soft areas stay soft.
/// `spread` is how much of each error moves on, from 0 to 1. Less of it makes a smaller file with harder steps.
pub fn reduce(img: &mut RgbaImage, colors: usize, spread: f32) {
    let mut found: FxHashMap<u32, Bucket> = FxHashMap::default();
    for p in img.pixels_mut() {
        if p[3] == 0 {
            p.0 = [0; 4];
        }
        let b = found.entry(key(p.0)).or_insert(Bucket { count: 0, sum: [0; 4], first: p.0, pure: true });
        b.count += 1;
        b.pure &= b.first == p.0;
        b.sum.iter_mut().zip(p.0).for_each(|(s, v)| *s += v as u64);
    }
    if found.len() <= colors && found.values().all(|b| b.pure) {
        return;
    }
    let buckets: Vec<Bucket> = found.into_values().collect();
    let mut palette = split(&buckets, colors);
    for _ in 0..3 {
        let mut groups = vec![vec![]; palette.len()];
        let places: Vec<usize> = buckets.par_iter().map(|b| nearest(&palette, b.mean())).collect();
        places.into_iter().enumerate().for_each(|(i, place)| groups[place].push(i));
        for (p, group) in palette.iter_mut().zip(&groups).filter(|g| !g.1.is_empty()) {
            *p = middle(&buckets, group);
        }
    }
    // Large areas of one color keep exactly that color.
    let many = (img.width() as u64 * img.height() as u64 / 200).max(1) as u32;
    let mut plain: Vec<&Bucket> = buckets.iter().filter(|b| b.pure && b.count >= many).collect();
    plain.sort_by_key(|b| b.count);
    for b in plain {
        let color = b.first.map(f32::from);
        let i = nearest(&palette, color);
        palette[i] = color;
    }
    let palette: Vec<[f32; 4]> = palette
        .into_iter()
        .map(|p| p.map(f32::round))
        .map(|[r, g, b, a]| [r, g, b, if a > 250.0 { 255.0 } else if a < 4.0 { 0.0 } else { a }])
        .collect();

    let w = img.width() as usize;
    let mut known: FxHashMap<u32, u8> = FxHashMap::default();
    let (mut now, mut below) = (vec![[0f32; 3]; w + 2], vec![[0f32; 3]; w + 2]);
    for row in img.chunks_exact_mut(w * 4) {
        for x in 0..w {
            let p = &mut row[x * 4..x * 4 + 4];
            if p[3] == 0 {
                continue;
            }
            let want: [f32; 4] = [0, 1, 2, 3].map(|c| {
                if c == 3 { p[3] as f32 } else { (p[c] as f32 + now[x + 1][c].clamp(-24.0, 24.0)).clamp(0.0, 255.0) }
            });
            let exact = want.map(|v| v as u8);
            let i = *known.entry(key(exact)).or_insert_with(|| nearest(&palette, want) as u8);
            let got = palette[i as usize];
            for c in 0..3 {
                let off = (want[c] - got[c]) * spread / 16.0;
                now[x + 2][c] += off * 7.0;
                below[x][c] += off * 3.0;
                below[x + 1][c] += off * 5.0;
                below[x + 2][c] += off;
            }
            p.copy_from_slice(&got.map(|v| v as u8));
        }
        std::mem::swap(&mut now, &mut below);
        below.fill([0.0; 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::collections::HashSet;

    fn colors(img: &RgbaImage) -> usize {
        img.pixels().map(|p| p.0).collect::<HashSet<_>>().len()
    }

    #[test]
    fn keeps_few_colors_and_plain_areas() {
        let mut img = RgbaImage::from_fn(200, 100, |x, y| match x {
            0..60 => Rgba([254, 254, 251, 255]),
            60..80 => Rgba([9, 9, 9, 0]),
            _ => Rgba([x as u8, y as u8 * 2, (x + y) as u8, 255]),
        });
        let before = img.clone();
        reduce(&mut img, 64, 0.85);
        assert!((32..=65).contains(&colors(&img)), "{}", colors(&img));
        assert!((0..60).all(|x| img.get_pixel(x, 50).0 == [254, 254, 251, 255]));
        assert_eq!(img.get_pixel(70, 5)[3], 0);
        let off: u64 = before.pixels().zip(img.pixels()).filter(|p| p.0[3] > 0).map(|(a, b)| a[0].abs_diff(b[0]) as u64).sum();
        assert!(off / 20_000 < 8, "{off}");
    }

    #[test]
    fn a_drawing_with_few_colors_does_not_change() {
        let mut img = RgbaImage::from_fn(64, 64, |x, _| Rgba([x as u8 * 4, 10, 10, 255]));
        let before = img.clone();
        reduce(&mut img, 64, 0.85);
        assert!(img == before);
    }
}
