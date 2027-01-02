//! Reduces a picture to a few colors, so that its PNG file gets much smaller.

use image::RgbaImage;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Reverse;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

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

/// The colors of a picture with 8 bits per channel and the place of each pixel in that list, if there are at most 256.
/// Colors that are not solid come first, because PNG stores the transparency only up to the last of them.
/// Then light colors come before dark ones. `w` is the width of the picture.
pub fn list(pixels: &[u8], channels: usize, w: usize) -> Option<(Vec<[u8; 4]>, Vec<u8>)> {
    let color = |p: &[u8]| match *p {
        [v] => [v, v, v, 255],
        [v, a] => [v, v, v, a],
        [r, g, b] => [r, g, b, 255],
        _ => [p[0], p[1], p[2], p[3]],
    };
    let part = channels << 16;
    let found = pixels.par_chunks(part).map(|part| {
        let mut found = FxHashSet::default();
        let mut last = None;
        for p in part.chunks_exact(channels) {
            if last != Some(p) {
                last = Some(p);
                if found.insert(color(p)) && found.len() > 256 {
                    return None;
                }
            }
        }
        Some(found)
    });
    let found = found.try_reduce(FxHashSet::default, |mut a, b| {
        a.extend(b);
        (a.len() <= 256).then_some(a)
    })?;
    let mut colors: Vec<_> = found.into_iter().collect();
    colors.sort_by_key(|c| (c[3] == 255, Reverse(c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114), *c));
    // The most common color at the sides gets number 0, which is also the byte before each row.
    let mut sides: FxHashMap<_, usize> = FxHashMap::default();
    for row in pixels.chunks_exact(w * channels) {
        *sides.entry(color(&row[..channels])).or_default() += 1;
        *sides.entry(color(&row[(w - 1) * channels..])).or_default() += 1;
    }
    let first = colors.iter().position(|c| sides.get(c) == sides.values().max()).unwrap_or(0);
    if colors[first][3] < 255 || colors[0][3] == 255 {
        colors[..=first].rotate_right(1);
    }
    let place: FxHashMap<_, _> = colors.iter().enumerate().map(|(i, c)| (*c, i as u8)).collect();
    let mut places = vec![0; pixels.len() / channels];
    places.par_chunks_mut(1 << 16).zip(pixels.par_chunks(part)).for_each(|(places, part)| {
        let mut last = (&part[..channels], place[&color(&part[..channels])]);
        for (to, p) in places.iter_mut().zip(part.chunks_exact(channels)) {
            if p != last.0 {
                last = (p, place[&color(p)]);
            }
            *to = last.1;
        }
    });
    Some((colors, places))
}

/// The same list in an order that puts colors next to each other if their pixels touch often. Such pixels then have
/// close numbers, and the file gets smaller. The most common color is the first one. `w` is the width of the picture, and `far` is how far apart
/// two colors can be that change places at the end.
pub fn neighbors(colors: &[[u8; 4]], places: &[u8], w: usize, far: usize) -> (Vec<[u8; 4]>, Vec<u8>) {
    let n = colors.len();
    let rows = (1 << 18) / w + 1;
    // How often two colors touch, to the side and below.
    let mut touch = (0..places.len().div_ceil(w * rows))
        .into_par_iter()
        .map(|part| {
            let from = part * rows * w;
            let own = &places[from..places.len().min(from + rows * w)];
            let mut touch = vec![0u32; n * n];
            own.chunks(w).for_each(|row| row.windows(2).for_each(|p| touch[p[0] as usize * n + p[1] as usize] += 1));
            let below = &places[(from + w).min(places.len())..];
            own.iter().zip(below).for_each(|(a, b)| touch[*a as usize * n + *b as usize] += 1);
            touch
        })
        .reduce(|| vec![0; n * n], |mut a, b| {
            a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
            a
        });
    for a in 0..n {
        for b in 0..=a {
            let both = touch[a * n + b] + touch[b * n + a];
            (touch[a * n + b], touch[b * n + a]) = (both, both);
        }
    }
    let of = |a: usize, b: usize| touch[a * n + b] as i64;
    // The next color is the one that touches the list most. It goes to the place that adds the least distance.
    let mut left: Vec<(usize, i64)> = (0..n).map(|i| (i, (0..n).filter(|j| *j != i).map(|j| of(i, j)).max().unwrap_or(0))).collect();
    let mut order: Vec<usize> = vec![];
    while let Some(at) = (0..left.len()).max_by_key(|i| (left[*i].1, Reverse(left[*i].0))) {
        let new = left.swap_remove(at).0;
        if order.is_empty() {
            left.iter_mut().for_each(|l| l.1 = 0);
        }
        let (mut best, mut cross) = ((i64::MAX, 0), 0);
        for place in 0..=order.len() {
            let steps = |i: usize| if i < place { place - i } else { i + 1 - place } as i64;
            let cost = cross + order.iter().enumerate().map(|(i, c)| of(new, *c) * steps(i)).sum::<i64>();
            if cost < best.0 {
                best = (cost, place);
            }
            if let Some(moved) = order.get(place) {
                cross += order[place + 1..].iter().map(|c| of(*moved, *c)).sum::<i64>();
                cross -= order[..place].iter().map(|c| of(*moved, *c)).sum::<i64>();
            }
        }
        order.insert(best.1, new);
        left.iter_mut().for_each(|l| l.1 += of(new, l.0));
    }
    // Two colors change places if that makes the distances shorter.
    for _ in 0..20 {
        let mut changed = 0;
        for a in 0..n {
            for b in a + 1..n.min(a + 1 + far) {
                let (one, two) = (order[a], order[b]);
                let more = |(i, c): (usize, &usize)| {
                    if i == a || i == b { 0 } else { (of(one, *c) - of(two, *c)) * (b.abs_diff(i) as i64 - a.abs_diff(i) as i64) }
                };
                if order.iter().enumerate().map(more).sum::<i64>() < 0 {
                    order.swap(a, b);
                    changed += 1;
                }
            }
        }
        if changed < 2 {
            break;
        }
    }
    let common = (0..n).max_by_key(|a| (0..n).map(|b| of(*a, b)).sum::<i64>()).unwrap_or(0);
    let at = order.iter().position(|c| *c == common).unwrap_or(0);
    if at >= n / 2 {
        order.reverse();
        order.rotate_left(n - 1 - at);
    } else {
        order.rotate_left(at);
    }
    // Colors that are not solid stay first.
    order.sort_by_key(|c| colors[*c][3] == 255);
    let mut to = [0u8; 256];
    order.iter().enumerate().for_each(|(i, c)| to[*c] = i as u8);
    (order.iter().map(|c| colors[*c]).collect(), places.par_iter().map(|p| to[*p as usize]).collect())
}

/// Keeps at most `colors` colors, from 2 to 256. Small errors go to the pixels next to them, so that soft areas stay soft.
/// `spread` is how much of each error moves on, from 0 to 1. Less of it makes a smaller file with harder steps.
/// `exact` finds the nearest color for each pixel. Without it, all pixels that are alike get the color of the first of them.
pub fn reduce(img: &mut RgbaImage, colors: usize, spread: f32, exact: bool) {
    let count = |part: &mut [u8]| {
        let mut found: FxHashMap<u32, Bucket> = FxHashMap::default();
        for p in part.as_chunks_mut::<4>().0 {
            if p[3] == 0 {
                *p = [0; 4];
            }
            let b = found.entry(key(*p)).or_insert(Bucket { count: 0, sum: [0; 4], first: *p, pure: true });
            b.count += 1;
            b.pure &= b.first == *p;
            b.sum.iter_mut().zip(*p).for_each(|(s, v)| *s += v as u64);
        }
        found
    };
    let parts: Vec<_> = img.par_chunks_mut(1 << 22).map(count).collect();
    let mut found: FxHashMap<u32, Bucket> = FxHashMap::default();
    for (key, part) in parts.into_iter().flatten() {
        let b = found.entry(key).or_insert(Bucket { count: 0, sum: [0; 4], ..part });
        b.count += part.count;
        b.pure &= part.pure && b.first == part.first;
        b.sum.iter_mut().zip(part.sum).for_each(|(s, v)| *s += v);
    }
    if found.len() <= colors && found.values().all(|b| b.pure) {
        return;
    }
    let mut buckets: Vec<_> = found.into_iter().collect();
    // The result must not depend on the order in a map.
    buckets.sort_unstable_by_key(|b| b.0);
    let buckets: Vec<Bucket> = buckets.into_iter().map(|b| b.1).collect();
    let mut palette = split(&buckets, colors);
    for _ in 0..if exact { 12 } else { 3 } {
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

    if exact { paint(img, &palette, spread) } else { paint_alike(img, &palette, spread) }
}

/// Gives each pixel a color of the palette, one row after the other. Similar pixels get the color of the first of them.
fn paint_alike(img: &mut RgbaImage, palette: &[[f32; 4]], spread: f32) {
    let w = img.width() as usize;
    let mut known: FxHashMap<u32, u8> = FxHashMap::default();
    let (mut now, mut below) = (vec![[0f32; 3]; w + 2], vec![[0f32; 3]; w + 2]);
    for row in img.chunks_exact_mut(w * 4) {
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate().filter(|p| p.1[3] > 0) {
            let mut want = p.map(f32::from);
            for c in 0..3 {
                want[c] = (want[c] + now[x + 1][c].clamp(-24.0, 24.0)).clamp(0.0, 255.0);
            }
            let i = *known.entry(key(want.map(|v| v as u8))).or_insert_with(|| nearest(palette, want) as u8);
            let got = palette[i as usize];
            for c in 0..3 {
                let off = (want[c] - got[c]) * spread / 16.0;
                now[x + 2][c] += off * 7.0;
                below[x][c] += off * 3.0;
                below[x + 1][c] += off * 5.0;
                below[x + 2][c] += off;
            }
            *p = got.map(|v| v as u8);
        }
        std::mem::swap(&mut now, &mut below);
        below.fill([0.0; 3]);
    }
}

/// The colors of the palette that can be the nearest one for any color with this key.
fn close(palette: &[[f32; 4]], key: u32) -> Vec<u8> {
    let middle = std::array::from_fn(|i| (key >> (18 - i * 6) & 63) as f32 * 4.0 + 2.0);
    let far: Vec<f32> = palette.iter().map(|p| distance(*p, middle).sqrt()).collect();
    // No color with this key is further than this from the middle.
    let reach = distance([2.0; 4], [0.0; 4]).sqrt();
    let most = far.iter().copied().fold(f32::MAX, f32::min) + reach * 2.0;
    (0..palette.len()).filter(|i| far[*i] <= most).map(|i| i as u8).collect()
}

fn nearest_of(palette: &[[f32; 4]], some: &[u8], color: [f32; 4]) -> usize {
    let far = |i: &&u8| distance(palette[**i as usize], color);
    some.iter().min_by(|a, b| far(a).total_cmp(&far(b))).map_or(0, |i| *i as usize)
}

/// Gives each pixel a color of the palette. Several rows are done at once, each one a little behind the row above it.
fn paint(img: &mut RgbaImage, palette: &[[f32; 4]], spread: f32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let threads = rayon::current_num_threads().clamp(1, 8);
    // What each row gives to the next one. A row uses one place after all others are done with it.
    let errors: Vec<Vec<AtomicU32>> = (0..=threads).map(|_| (0..w * 3).map(|_| AtomicU32::new(0)).collect()).collect();
    let done: Vec<AtomicUsize> = (0..h).map(|_| AtomicUsize::new(0)).collect();
    let mut shares: Vec<Vec<(usize, &mut [u8])>> = (0..threads).map(|_| vec![]).collect();
    img.chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| shares[y % threads].push((y, row)));
    let work = |rows: Vec<(usize, &mut [u8])>| {
        let mut known: FxHashMap<u32, Vec<u8>> = FxHashMap::default();
        for (y, row) in rows {
            let (above, below) = (&errors[y % (threads + 1)], &errors[(y + 1) % (threads + 1)]);
            // The errors of this pixel and of the two before it.
            let mut off = [[0f32; 3]; 3];
            for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if x % 64 == 0 {
                    if y > 0 {
                        while done[y - 1].load(Acquire) < (x + 65).min(w) {
                            std::thread::yield_now();
                        }
                    }
                    done[y].store(x.saturating_sub(1), Release);
                }
                off = [[0.0; 3], off[0], off[1]];
                if p[3] > 0 {
                    let mut want = p.map(f32::from);
                    for c in 0..3 {
                        let from = if y > 0 { f32::from_bits(above[x * 3 + c].load(Relaxed)) } else { 0.0 };
                        want[c] = (want[c] + (from + off[1][c] * 7.0).clamp(-24.0, 24.0)).clamp(0.0, 255.0);
                    }
                    let near = known.entry(key(want.map(|v| v as u8))).or_insert_with_key(|key| close(palette, *key));
                    let got = palette[if let [one] = near[..] { one as usize } else { nearest_of(palette, near, want) }];
                    off[0] = std::array::from_fn(|c| (want[c] - got[c]) * spread / 16.0);
                    *p = got.map(|v| v as u8);
                }
                let give = |x: usize, off: &[[f32; 3]; 3]| {
                    for c in 0..3 {
                        below[x * 3 + c].store((off[0][c] * 3.0 + off[1][c] * 5.0 + off[2][c]).to_bits(), Relaxed);
                    }
                };
                if x > 0 {
                    give(x - 1, &off);
                }
                if x + 1 == w {
                    give(x, &[[0.0; 3], off[0], off[1]]);
                }
            }
            done[y].store(w, Release);
        }
    };
    std::thread::scope(|s| shares.into_iter().for_each(|rows| drop(s.spawn(|| work(rows)))));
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
        reduce(&mut img, 64, 0.85, true);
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
        reduce(&mut img, 64, 0.85, true);
        assert!(img == before);
    }
}
