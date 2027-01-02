//! Reads the pixels of a JPG on all cores. They are the same as those of libjpeg and of the `image` crate.

use crate::jpeg::{Block, ORDER};
use crate::jpegopt::values;
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// A gray picture has one byte for each pixel, and others have three.
    pub gray: bool,
    pub pixels: Vec<u8>,
}

/// Reads a gray picture, or one with light and color parts. Gives nothing for all other kinds and for damaged files.
/// A progressive file needs all its data for each value, so one core reads it best.
pub fn read(data: &[u8]) -> Option<Picture> {
    let v = values(data)?;
    let c = &v.frame.components;
    let (width, height) = (v.frame.width, v.frame.height);
    let gray = c.len() == 1;
    // The colors have as much detail as the light, or half of it in one or both directions.
    let last = &c[c.len() - 1];
    let share = (c[0].h / last.h, c[0].v / last.v);
    let known = c.len() == 3 && !v.rgb && matches!(share, (1, 1) | (2, 1) | (2, 2)) && (c[1].h, c[1].v) == (last.h, last.v) && c[0].h % last.h + c[0].v % last.v == 0;
    // Very small pictures have other rules at their borders.
    let waits = share.1 == 2;
    ((gray || known) && !(waits && last.v > 1) && width > 16 && height > 16).then_some(())?;
    let parts = c.len();
    let steps: Vec<[i32; 64]> = v.steps.iter().map(|s| s.map(i32::from)).collect();
    let fast = is_x86_feature_detected!("avx2");
    let damaged = AtomicBool::new(false);
    let (line, tall) = (width * parts, 8 * c[0].v);
    let wide = width.div_ceil(8 * share.0) * 8;
    let mut pixels = vec![0; line * height];
    // Colors with half the rows need the rows above and below, so they wait in planes until all are there.
    let mut planes = vec![0; if waits { wide * 8 * height.div_ceil(16) * 2 } else { 0 }];
    let half = planes.len() / 2;
    let (blue, red) = planes.split_at_mut(half);
    let colors: Vec<_> = if waits {
        blue.chunks_mut(wide * 8).zip(red.chunks_mut(wide * 8)).map(|(b, r)| [b, r]).collect()
    } else {
        (0..height.div_ceil(tall)).map(|_| [&mut [][..], &mut [][..]]).collect()
    };
    pixels.par_chunks_mut(line * tall).zip(colors).enumerate().for_each_init(Room::default, |room, (row, (out, colors))| {
        room.blocks.resize(parts, vec![]);
        room.blocks.iter_mut().for_each(|b| b.clear());
        if v.fill(row..row + 1, &mut room.blocks).is_none() {
            return damaged.store(true, Ordering::Relaxed);
        }
        // Safe, because the processor has what the fast one needs.
        if fast { unsafe { strip_fast(room, &steps, width, share, out, colors) } } else { strip(room, &steps, width, share, out, colors) }
    });
    (!damaged.into_inner()).then_some(())?;
    if waits {
        let last = height.div_ceil(2) - 1;
        pixels.par_chunks_mut(line).with_min_len(16).enumerate().for_each_init(Room::default, |room, (y, out)| {
            let own = y / 2;
            let near = if y % 2 == 0 { own.saturating_sub(1) } else { (own + 1).min(last) };
            let rows = [own, near].map(|r| [&blue[r * wide..][..wide], &red[r * wide..][..wide]]);
            // Safe, because the processor has what the fast one needs.
            if fast { unsafe { finish_fast(out, rows, share, &mut room.lines) } } else { finish(out, rows, share, &mut room.lines) }
        });
    }
    Some(Picture { width, height, gray, pixels })
}

/// Memory that is used again and again.
#[derive(Default)]
struct Room {
    blocks: Vec<Vec<Block>>,
    light: Vec<u8>,
    colors: [Vec<u8>; 2],
    lines: [Vec<i16>; 3],
}

/// Draws the rows of pixels of one row of the largest blocks.
/// If the colors have half the rows, they go to `planes`, and only the first byte of each pixel gets its light.
#[inline(always)]
fn strip(room: &mut Room, steps: &[[i32; 64]], width: usize, share: (usize, usize), out: &mut [u8], planes: [&mut [u8]; 2]) {
    let Room { blocks, light, colors, lines } = room;
    let columns = width.div_ceil(8);
    light.resize(blocks[0].len() * 64, 0);
    for (i, b) in blocks[0].iter().enumerate() {
        restore(b, &steps[0], &mut light[(i / columns * columns * 8 + i % columns) * 8..], columns * 8);
    }
    let light = light.chunks(columns * 8);
    if blocks.len() == 1 {
        return out.chunks_mut(width).zip(light).for_each(|(o, l)| o.copy_from_slice(&l[..width]));
    }
    for (out, light) in out.chunks_mut(width * 3).zip(light) {
        out.as_chunks_mut::<3>().0.iter_mut().zip(light).for_each(|(o, l)| o[0] = *l);
    }
    let wide = width.div_ceil(8 * share.0) * 8;
    let waits = share.1 == 2;
    for (i, plane) in planes.into_iter().enumerate() {
        colors[i].resize(if waits { 0 } else { blocks[i + 1].len() * 64 }, 0);
        let columns = wide / 8;
        let plane = if waits { plane } else { &mut colors[i][..] };
        for (x, b) in blocks[i + 1].iter().enumerate() {
            restore(b, &steps[i + 1], &mut plane[(x / columns * wide + x % columns) * 8..], wide);
        }
    }
    if !waits {
        for (y, out) in out.chunks_mut(width * 3).enumerate() {
            let row = [0, 1].map(|i| &colors[i][y * wide..][..wide]);
            finish(out, [row, row], share, lines);
        }
    }
}

/// The same code, built for processors that work on 8 values at once.
#[target_feature(enable = "avx2")]
fn strip_fast(room: &mut Room, steps: &[[i32; 64]], width: usize, share: (usize, usize), out: &mut [u8], planes: [&mut [u8]; 2]) {
    strip(room, steps, width, share, out, planes)
}

/// Gives a row of pixels its colors. The first byte of each pixel holds the light.
/// `rows` are the row of each color plane that covers this one, and the next nearest.
#[inline(always)]
fn finish(out: &mut [u8], rows: [[&[u8]; 2]; 2], share: (usize, usize), lines: &mut [Vec<i16>; 3]) {
    let out = out.as_chunks_mut::<3>().0;
    let [sums, blue, red] = lines;
    for (i, line) in [&mut *blue, &mut *red].into_iter().enumerate() {
        // The rest of the last blocks is not a part of the picture.
        let used = out.len().div_ceil(share.0);
        let (own, near) = (&rows[0][i][..used], &rows[1][i][..used]);
        line.resize(own.len() * share.0, 0);
        sums.resize(own.len(), 0);
        match share {
            (1, _) => line.iter_mut().zip(own).for_each(|(l, v)| *l = *v as i16),
            (_, 1) => {
                sums.iter_mut().zip(own).for_each(|(s, v)| *s = *v as i16);
                widen::<2>(sums, line, 1, 2);
            }
            _ => {
                sums.iter_mut().zip(own).zip(near).for_each(|((s, a), b)| *s = *a as i16 * 3 + *b as i16);
                widen::<4>(sums, line, 8, 7);
            }
        }
    }
    // The numbers of the standard with 16 bits after the point.
    for ((o, b), r) in out.iter_mut().zip(blue).zip(red) {
        let (y, b, r) = (o[0] as i32, *b as i32 - 128, *r as i32 - 128);
        let all = [y + ((91881 * r + 32768) >> 16), y + ((-22554 * b - 46802 * r + 32768) >> 16), y + ((116130 * b + 32768) >> 16)];
        *o = all.map(|v| v.clamp(0, 255) as u8);
    }
}

/// The same code, built for processors that work on 8 values at once.
#[target_feature(enable = "avx2")]
fn finish_fast(out: &mut [u8], rows: [[&[u8]; 2]; 2], share: (usize, usize), lines: &mut [Vec<i16>; 3]) {
    finish(out, rows, share, lines)
}

/// Makes two values from each one. Each is three parts of its own value and one part of the nearest other one.
#[inline(always)]
fn widen<const DOWN: i32>(from: &[i16], to: &mut [i16], even: i16, odd: i16) {
    let last = from.len() - 1;
    to[0] = (from[0] * 4 + even) >> DOWN;
    to[last * 2 + 1] = (from[last] * 4 + odd) >> DOWN;
    for (to, v) in to[1..].as_chunks_mut::<2>().0.iter_mut().zip(from.array_windows::<2>()) {
        *to = [(v[0] * 3 + v[1] + odd) >> DOWN, (v[1] * 3 + v[0] + even) >> DOWN];
    }
}

/// One direction of the exact integer transform of libjpeg (`jidctint.c`), for 8 lines at once.
#[inline(always)]
fn transform(d: &[[i32; 8]; 8], down: i32, add: i32) -> [[i32; 8]; 8] {
    let mut out = [[0; 8]; 8];
    for x in 0..8 {
        let v: [i32; 8] = std::array::from_fn(|k| d[k][x]);
        let z = (v[2] + v[6]) * 4433;
        let (t2, t3) = (z - v[6] * 15137, z + v[2] * 6270);
        let (t0, t1) = (((v[0] + v[4]) << 13) + add, ((v[0] - v[4]) << 13) + add);
        let (a, b, c, e) = (t0 + t3, t1 + t2, t1 - t2, t0 - t3);
        let z5 = (v[7] + v[3] + v[5] + v[1]) * 9633;
        let (z1, z2) = ((v[7] + v[1]) * -7373, (v[5] + v[3]) * -20995);
        let (z3, z4) = ((v[7] + v[3]) * -16069 + z5, (v[5] + v[1]) * -3196 + z5);
        let (o0, o1) = (v[7] * 2446 + z1 + z3, v[5] * 16819 + z2 + z4);
        let (o2, o3) = (v[3] * 25172 + z2 + z3, v[1] * 12299 + z1 + z4);
        let all = [a + o3, b + o2, c + o1, e + o0, e - o0, c - o1, b - o2, a - o3];
        for (o, v) in out.iter_mut().zip(all) {
            o[x] = v >> down;
        }
    }
    out
}

#[inline(always)]
fn turned(d: &[[i32; 8]; 8]) -> [[i32; 8]; 8] {
    std::array::from_fn(|y| std::array::from_fn(|x| d[x][y]))
}

/// Draws a block of 8 by 8 pixels. The rows of `out` are `wide` apart.
#[inline(always)]
fn restore(b: &Block, step: &[i32; 64], out: &mut [u8], wide: usize) {
    if b[1..].iter().all(|v| *v == 0) {
        let v = ((b[0] as i32 * step[0] + 4 + 1024) >> 3).clamp(0, 255) as u8;
        return out.chunks_mut(wide).take(8).for_each(|o| o[..8].fill(v));
    }
    let mut d = [[0; 8]; 8];
    for ((v, s), at) in b.iter().zip(step).zip(ORDER) {
        d.as_flattened_mut()[at as usize & 63] = *v as i32 * s;
    }
    // 128 is the middle of the light.
    let d = turned(&transform(&turned(&transform(&d, 11, 1 << 10)), 18, (1 << 17) + (128 << 18)));
    for (o, d) in out.chunks_mut(wide).zip(&d) {
        o[..8].copy_from_slice(&d.map(|v| v.clamp(0, 255) as u8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

    #[test]
    fn same_pixels_as_the_other_reader() {
        for (w, h) in [(17, 17), (203, 117), (64, 80), (99, 31), (128, 33), (130, 34)] {
            for sampling in [SamplingFactor::F_1_1, SamplingFactor::F_2_1, SamplingFactor::F_2_2] {
                for (gray, restart) in [(false, 0), (false, 5), (true, 0)] {
                    let parts = if gray { 1 } else { 3 };
                    let px: Vec<u8> = (0..w * h * parts).map(|i| ((i / 7 % 13 * 19) ^ (i / w * 3) ^ (i * i / 977)) as u8).collect();
                    let mut file = vec![];
                    let mut e = Encoder::new(&mut file, 88);
                    e.set_sampling_factor(if gray { SamplingFactor::F_1_1 } else { sampling });
                    e.set_restart_interval(restart);
                    e.encode(&px, w as u16, h as u16, if gray { ColorType::Luma } else { ColorType::Rgb }).unwrap();
                    let other = image::load_from_memory(&file).unwrap();
                    let own = read(&file).unwrap();
                    assert_eq!((own.width, own.height, own.gray), (w, h, gray));
                    assert!(own.pixels == other.as_bytes(), "{w} x {h}, {sampling:?}, {gray} {restart}");
                }
            }
        }
    }
}
