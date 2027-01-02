//! Reads the pixels of a PNG. They are the same as those of the `image` crate, but this takes less time,
//! because it unpacks the whole file at once.

use libdeflater::{Decompressor, crc32};
use std::arch::x86_64::*;
use std::ops::Range;

const ROWS: usize = 4;

pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// 1 is gray, 2 is gray with alpha, 3 is RGB and 4 is RGB with alpha. Each one has 8 bits.
    pub channels: usize,
    pub pixels: Vec<u8>,
}

/// Gives nothing for pictures with a palette, other depths, a clear color or interlaced rows, and for damaged files.
pub fn read(mut data: Vec<u8>) -> Option<Picture> {
    let mut rest = data.strip_prefix(b"\x89PNG\r\n\x1A\n")?;
    let mut form = None;
    let mut parts: Vec<Range<usize>> = vec![];
    loop {
        let length = u32::from_be_bytes(*rest.first_chunk()?) as usize;
        let chunk = rest.get(4..length.checked_add(8)?)?;
        let sum = rest.get(length + 8..length + 12)?;
        let at = data.len() - rest.len() + 8;
        rest = &rest[length + 12..];
        let (name, body) = chunk.split_at(4);
        match name {
            b"IHDR" => {
                let size = |at: usize| Some(u32::from_be_bytes(*body.get(at..)?.first_chunk()?) as usize);
                let channels = match body.get(8..)? {
                    [8, 0, 0, 0, 0] => 1,
                    [8, 4, 0, 0, 0] => 2,
                    [8, 2, 0, 0, 0] => 3,
                    [8, 6, 0, 0, 0] => 4,
                    _ => return None,
                };
                form = Some((size(0)?, size(4)?, channels));
            }
            b"tRNS" => return None,
            b"IDAT" => parts.push(at..at + length),
            b"IEND" => break,
            _ => continue,
        }
        (crc32(chunk).to_be_bytes() == sum).then_some(())?;
    }
    let (width, height, channels) = form?;
    let line = width.checked_mul(channels)?;
    let size = line.checked_add(1)?.checked_mul(height)?;
    let packed: usize = parts.iter().map(|p| p.len()).sum();
    // One byte of a packed stream makes at most 1032 bytes. A header that says more is wrong.
    (size > 0 && packed > 0 && size / 1040 <= packed).then_some(())?;
    // The parts of the stream move next to each other.
    let start = parts[0].start;
    let mut end = start;
    for p in parts {
        data.copy_within(p.clone(), end);
        end += p.len();
    }
    let mut rows = vec![0; size];
    (Decompressor::new().zlib_decompress(&data[start..end], &mut rows).ok()? == size).then_some(())?;
    // Each row moves back over the bytes with the filters.
    let filters: Vec<u8> = rows.chunks(line + 1).map(|r| r[0]).collect();
    let mut y = 0;
    while y < height {
        let count = if y > 0 && filters[y..].starts_with(&[4; ROWS]) { ROWS } else { 1 };
        for y in y..y + count {
            rows.copy_within(y * (line + 1) + 1..(y + 1) * (line + 1), y * line);
        }
        let (above, own) = rows.split_at_mut(y * line);
        let (above, own) = (&above[y.saturating_sub(1) * line..], &mut own[..line * count]);
        match channels {
            1 => undo::<1>(filters[y], own, above)?,
            2 => undo::<2>(filters[y], own, above)?,
            3 => undo::<3>(filters[y], own, above)?,
            _ => undo::<4>(filters[y], own, above)?,
        }
        y += count;
    }
    rows.truncate(line * height);
    Some(Picture { width, height, channels, pixels: rows })
}

/// Turns the differences in a row into pixels again. The first row has nothing `above` it.
/// With filter 4, `row` can also be `ROWS` rows.
fn undo<const N: usize>(filter: u8, row: &mut [u8], above: &[u8]) -> Option<()> {
    let row = row.as_chunks_mut::<N>().0;
    let above = above.as_chunks::<N>().0;
    let none = [[0; N]];
    match (filter, above.is_empty()) {
        (0, _) | (2, true) => {}
        (1, _) | (4, true) => {
            let mut left = [0; N];
            for p in row {
                left = std::array::from_fn(|i| p[i].wrapping_add(left[i]));
                *p = left;
            }
        }
        (2, false) => row.as_flattened_mut().iter_mut().zip(above.as_flattened()).for_each(|(p, a)| *p = p.wrapping_add(*a)),
        (3, _) => {
            let mut left = [0; N];
            for (p, a) in row.iter_mut().zip(above.iter().chain(none.iter().cycle())) {
                left = std::array::from_fn(|i| p[i].wrapping_add(((left[i] as u16 + a[i] as u16) / 2) as u8));
                *p = left;
            }
        }
        (4, false) if row.len() > above.len() => {
            let mut rows = row.chunks_exact_mut(above.len());
            nearest(std::array::from_fn(|_| rows.next().unwrap_or_default()), above);
        }
        (4, false) => {
            // Safe, because every 64 bit processor has SSE2.
            let zero = unsafe { _mm_setzero_si128() };
            let (mut left, mut corner) = (zero, zero);
            for (p, up) in row.iter_mut().zip(above) {
                let up = unsafe { _mm_unpacklo_epi8(_mm_cvtsi32_si128(word(Some(up)) as i32), zero) };
                let new = unsafe { _mm_unpacklo_epi8(_mm_cvtsi32_si128(word(Some(p)) as i32), zero) };
                left = add_nearest(new, left, up, corner);
                corner = up;
                *p = bytes(unsafe { _mm_cvtsi128_si32(_mm_packus_epi16(left, left)) } as u32);
            }
        }
        _ => return None,
    }
    Some(())
}

#[inline(always)]
fn word<const N: usize>(p: Option<&[u8; N]>) -> u32 {
    p.map_or(0, |p| p.iter().rev().fold(0, |all, v| all << 8 | *v as u32))
}

#[inline(always)]
fn bytes<const N: usize>(v: u32) -> [u8; N] {
    std::array::from_fn(|i| (v >> (8 * i)) as u8)
}

/// Adds the pixel to the left, above, or above on the left. The one that is nearest to the slope of the three counts.
/// Each value has 16 bits.
#[inline(always)]
fn add_nearest(new: __m128i, left: __m128i, up: __m128i, corner: __m128i) -> __m128i {
    // Safe, because every 64 bit processor has SSE2.
    unsafe {
        let to_left = _mm_sub_epi16(up, corner);
        let to_up = _mm_sub_epi16(left, corner);
        let to_corner = _mm_add_epi16(to_left, to_up);
        let size = |v| _mm_max_epi16(v, _mm_sub_epi16(_mm_setzero_si128(), v));
        let (to_left, to_up, to_corner) = (size(to_left), size(to_up), size(to_corner));
        let least = _mm_min_epi16(to_corner, _mm_min_epi16(to_left, to_up));
        let pick = |mask, yes, no| _mm_or_si128(_mm_and_si128(mask, yes), _mm_andnot_si128(mask, no));
        let near = pick(_mm_cmpeq_epi16(least, to_left), left, pick(_mm_cmpeq_epi16(least, to_up), up, corner));
        // The high bytes stay 0, because this adds bytes.
        _mm_add_epi8(new, near)
    }
}

/// Undoes filter 4. Each pixel needs the one before it, so a core waits a lot with one row. This does four rows at once,
/// each of them one pixel behind the row above it.
fn nearest<const N: usize>(rows: [&mut [[u8; N]]; ROWS], above: &[[u8; N]]) {
    let mut last = Last::default();
    let length = above.len();
    let [a, b, c, d] = rows;
    for x in (0..length + 3).filter(|x| *x < 3 || *x >= length) {
        if x == length.max(3) {
            // Most pixels, where all four rows have one.
            let four = a[3.min(length)..].iter_mut().zip(b[2.min(length)..].iter_mut()).zip(c[1.min(length)..].iter_mut()).zip(d.iter_mut());
            for ((((a, b), c), d), up) in four.zip(&above[3.min(length)..]) {
                let new = last.step([word(Some(a)), word(Some(b)), word(Some(c)), word(Some(d))], word(Some(up)));
                (*a, *b, *c, *d) = (bytes(new[0]), bytes(new[1]), bytes(new[2]), bytes(new[3]));
            }
        }
        let place = |r: usize| x.wrapping_sub(r);
        let new = last.step([word(a.get(x)), word(b.get(place(1))), word(c.get(place(2))), word(d.get(place(3)))], word(above.get(x)));
        for (r, row) in [&mut *a, &mut *b, &mut *c, &mut *d].into_iter().enumerate() {
            if let Some(p) = row.get_mut(place(r)) {
                *p = bytes(new[r]);
            }
        }
    }
}

/// The last pixels of four rows, and the ones above them. Each value has 16 bits.
struct Last {
    left: [__m128i; 2],
    corner: [__m128i; 2],
}

impl Default for Last {
    fn default() -> Self {
        // Safe, because every 64 bit processor has SSE2.
        let zero = unsafe { _mm_setzero_si128() };
        Last { left: [zero; 2], corner: [zero; 2] }
    }
}

impl Last {
    /// Takes the next difference of each row and the pixel above the first row, and gives the pixels.
    #[inline(always)]
    fn step(&mut self, new: [u32; 4], above: u32) -> [u32; 4] {
        // Safe, because every 64 bit processor has SSE2.
        unsafe {
            let zero = _mm_setzero_si128();
            let new = _mm_set_epi32(new[3] as i32, new[2] as i32, new[1] as i32, new[0] as i32);
            let [first, second] = self.left;
            // The row above is one pixel ahead, so its last pixel is the one above this one.
            let above = _mm_unpacklo_epi8(_mm_cvtsi32_si128(above as i32), zero);
            let middle = _mm_castpd_si128(_mm_shuffle_pd::<1>(_mm_castsi128_pd(first), _mm_castsi128_pd(second)));
            let up = [_mm_unpacklo_epi64(above, first), middle];
            self.left = [add_nearest(_mm_unpacklo_epi8(new, zero), first, up[0], self.corner[0]), add_nearest(_mm_unpackhi_epi8(new, zero), second, up[1], self.corner[1])];
            self.corner = up;
            let all = _mm_packus_epi16(self.left[0], self.left[1]);
            let (low, high) = (_mm_cvtsi128_si64(all) as u64, _mm_cvtsi128_si64(_mm_unpackhi_epi64(all, all)) as u64);
            [low as u32, (low >> 32) as u32, high as u32, (high >> 32) as u32]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ExtendedColorType::{L8, La8, Rgb8, Rgba8};
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::{ImageEncoder, ImageFormat};

    #[test]
    fn same_pixels_as_the_image_crate() {
        let mut seed = 7u32;
        for (channels, color) in [(1, L8), (2, La8), (3, Rgb8), (4, Rgba8)] {
            for filter in [FilterType::NoFilter, FilterType::Sub, FilterType::Up, FilterType::Avg, FilterType::Paeth, FilterType::Adaptive] {
                for (w, h) in [(1, 1), (5, 3), (67, 41)] {
                    let pixels: Vec<u8> = (0..w * h * channels)
                        .map(|i| {
                            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                            (i as u32 / 9 + (seed >> 24) % 60) as u8
                        })
                        .collect();
                    let mut file = vec![];
                    PngEncoder::new_with_quality(&mut file, CompressionType::Fast, filter).write_image(&pixels, w as u32, h as u32, color).unwrap();
                    let own = read(file.clone()).unwrap();
                    assert_eq!((own.width, own.height, own.channels), (w, h, channels));
                    assert!(own.pixels == pixels);
                    assert!(image::load_from_memory_with_format(&file, ImageFormat::Png).unwrap().as_bytes() == pixels);
                    let middle = file.len() / 2;
                    file[middle] ^= 4;
                    assert!(read(file.clone()).is_none_or(|p| p.pixels == pixels));
                    assert!(read(file[..middle].to_vec()).is_none());
                }
            }
        }
    }
}
