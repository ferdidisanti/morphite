//! Short loops over all pixels of a picture. They are here because the rest of the app is built for size.

use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// A picture for the window, as 0xAARRGGBB with the colors multiplied by alpha.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    /// The window keeps them until it has drawn them.
    pub pixels: Arc<Vec<u32>>,
}

/// Turns BGR into RGB, or the other way.
pub fn swap_ends(pixels: &mut [u8]) {
    pixels.as_chunks_mut::<3>().0.iter_mut().for_each(|p| p.swap(0, 2));
}

/// True if no RGBA pixel lets anything through.
pub fn is_solid(pixels: &[u8]) -> bool {
    pixels.chunks(1 << 14).all(|part| part.as_chunks::<4>().0.iter().fold(255, |all, p| all & p[3]) == 255)
}

/// Puts RGBA pixels on white.
pub fn on_white(pixels: &mut [u8]) {
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
    }
}

/// The same with 16 bits for each value.
pub fn on_white_16(pixels: &mut [u16]) {
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = p[3] as u64;
        for c in &mut p[..3] {
            *c = ((*c as u64 * a + 65535 * (65535 - a) + 32767) / 65535) as u16;
        }
    }
}

/// Direct2D draws BGRA colors that are multiplied with their alpha. This gives RGBA colors as they are.
pub fn undo_alpha(from: &[u8], to: &mut [u8]) {
    for (to, p) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
        let a = p[3] as u32;
        let color = |v: u8| if a == 0 { 0 } else { ((v as u32 * 255 + a / 2) / a).min(255) as u8 };
        *to = [color(p[2]), color(p[1]), color(p[0]), p[3]];
    }
}

/// RGBA pixels in the form that the window draws.
pub fn for_window(pixels: &[u8]) -> Vec<u32> {
    let one = |p: &[u8; 4]| {
        let a = p[3] as u32;
        let c = |v: u8| (v as u32 * a + 127) / 255;
        a << 24 | c(p[0]) << 16 | c(p[1]) << 8 | c(p[2])
    };
    pixels.as_chunks::<4>().0.iter().map(one).collect()
}

/// The pixels of a video in the form that the window draws.
pub fn frame_for_window(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|p| u32::from_le_bytes(*p) | 0xFF00_0000).collect()
}

/// The number of pixels that have the color of the pixel before them.
pub fn repeats(pixels: &[u8], step: usize) -> usize {
    fn count<const N: usize>(pixels: &[u8]) -> usize {
        pixels.as_chunks::<N>().0.windows(2).filter(|p| p[0] == p[1]).count()
    }
    if step == 4 { count::<4>(pixels) } else { count::<3>(pixels) }
}

/// The first `to` bytes of every `from` bytes.
pub fn keep(pixels: &[u8], from: usize, to: usize) -> Vec<u8> {
    let count = pixels.len() / from;
    let mut out = vec![0; count * to];
    out.par_chunks_mut(to << 14).zip(pixels.par_chunks(from << 14)).for_each(|(out, pixels)| match (from, to) {
        (4, 3) => out.as_chunks_mut::<3>().0.iter_mut().zip(pixels.as_chunks::<4>().0).for_each(|(o, p)| *o = [p[0], p[1], p[2]]),
        (3, 1) => out.iter_mut().zip(pixels.as_chunks::<3>().0).for_each(|(o, p)| *o = p[0]),
        _ => out.chunks_exact_mut(to).zip(pixels.chunks_exact(from)).for_each(|(o, p)| o.copy_from_slice(&p[..to])),
    });
    out
}

/// The alpha of RGBA pixels.
pub fn alpha(pixels: &[u8]) -> Vec<u8> {
    let mut out = vec![0; pixels.len() / 4];
    let pixels = pixels.par_chunks(4 << 14);
    out.par_chunks_mut(1 << 14).zip(pixels).for_each(|(out, pixels)| out.iter_mut().zip(pixels.as_chunks::<4>().0).for_each(|(o, p)| *o = p[3]));
    out
}

/// True if the three colors of every pixel are the same. Each color has `deep` bytes.
pub fn is_gray(pixels: &[u8], deep: usize) -> bool {
    pixels.par_chunks(3 * deep << 14).all(|part| match deep {
        1 => part.as_chunks::<3>().0.iter().all(|p| p[0] == p[1] && p[1] == p[2]),
        _ => part.chunks_exact(3 * deep).all(|p| p[..deep] == p[deep..2 * deep] && p[..deep] == p[2 * deep..]),
    })
}

/// If all gray pixels have one of a few even steps, this gives the bits that they need and the number of each step.
pub fn even_shades(pixels: &[u8]) -> Option<(usize, Vec<u8>)> {
    let (bits, gap) = [(1, 255), (2, 85), (4, 17)].into_iter().find(|(_, gap)| pixels.iter().all(|p| p % gap == 0))?;
    Some((bits, pixels.iter().map(|p| p / gap).collect()))
}

/// The colors of an RGB picture and the place of each pixel in them, if there are 256 colors at most.
pub fn few_colors(pixels: &[u8]) -> Option<(Vec<[u8; 3]>, Vec<u8>)> {
    let (mut colors, mut places) = (vec![], Vec::with_capacity(pixels.len() / 3));
    let mut known = FxHashMap::default();
    let mut last = None;
    for p in pixels.as_chunks::<3>().0 {
        let place = match last {
            Some((color, place)) if color == *p => place,
            _ => *known.entry(*p).or_insert_with(|| {
                colors.push(*p);
                colors.len() - 1
            }),
        };
        if place > 255 {
            return None;
        }
        last = Some((*p, place));
        places.push(place as u8);
    }
    Some((colors, places))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_pixels() {
        // More than one piece, with an incomplete one at the end.
        let count = (1 << 14) + 77;
        let rgba: Vec<u8> = (0..count * 4).map(|i| (i * 7 % 251) as u8).collect();
        let one_by_one = |to: usize| rgba.chunks(4).flat_map(|p| p[..to].to_vec()).collect::<Vec<_>>();
        assert!(keep(&rgba, 4, 3) == one_by_one(3) && keep(&rgba, 4, 2) == one_by_one(2));
        assert!(alpha(&rgba) == rgba.iter().skip(3).step_by(4).copied().collect::<Vec<_>>());
        let mut same = vec![9; count * 3];
        assert!(is_gray(&same, 1) && repeats(&same, 3) == count - 1);
        *same.last_mut().unwrap() = 8;
        assert!(!is_gray(&same, 1) && repeats(&same, 3) == count - 2);
        let mut solid = vec![255; count * 4];
        assert!(is_solid(&solid));
        *solid.last_mut().unwrap() = 254;
        assert!(!is_solid(&solid) && !is_solid(&[1, 2, 3, 0]));
    }
}
