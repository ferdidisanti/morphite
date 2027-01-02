//! Changes the size of a picture with the Lanczos3 filter, on all cores.
//! The pixels are the same as those of `image::imageops::resize`.

use image::{DynamicImage, ImageBuffer, Pixel};
use rayon::prelude::*;
use std::f32::consts::PI;

/// The part of the old side that one new pixel reads, with the share of each old pixel.
struct Reach {
    start: usize,
    shares: Vec<f32>,
}

fn reaches(old: u32, new: u32) -> Vec<Reach> {
    let sinc = |t: f32| if t == 0.0 { 1.0 } else { (t * PI).sin() / (t * PI) };
    let kernel = |t: f32| if t.abs() < 3.0 { sinc(t) * sinc(t / 3.0) } else { 0.0 };
    let ratio = old as f32 / new as f32;
    let scale = ratio.max(1.0);
    let one = |i: u32| {
        let center = (i as f32 + 0.5) * ratio;
        let start = ((center - 3.0 * scale).floor() as i64).clamp(0, old as i64 - 1);
        let end = ((center + 3.0 * scale).ceil() as i64).clamp(start + 1, old as i64);
        let mut shares: Vec<f32> = (start..end).map(|p| kernel((p as f32 - (center - 0.5)) / scale)).collect();
        let sum = shares.iter().fold(0.0, |a, b| a + b);
        shares.iter_mut().for_each(|s| *s /= sum);
        Reach { start: start as usize, shares }
    };
    (0..new).map(one).collect()
}

trait Value: Copy + Default + Send + Sync {
    fn read(self) -> f32;
    fn write(v: f32) -> Self;
}

macro_rules! value {
    ($t:ty, $write:expr) => {
        impl Value for $t {
            fn read(self) -> f32 {
                self as f32
            }
            fn write(v: f32) -> Self {
                $write(v)
            }
        }
    };
}
// The cast to a whole number also limits the value to its range.
value!(u8, |v: f32| v.round() as u8);
value!(u16, |v: f32| v.round() as u16);
value!(f32, |v: f32| v.clamp(0.0, 1.0));

fn scale<const N: usize, S: Value>(old: &[S], from: (u32, u32), to: (u32, u32)) -> Vec<S> {
    let (columns, rows) = (reaches(from.0, to.0), reaches(from.1, to.1));
    let wide = from.0 as usize * N;
    let mut new = vec![S::default(); to.0 as usize * to.1 as usize * N];
    // Each new row mixes old rows into one, then mixes the pixels of that row.
    new.par_chunks_exact_mut(to.0 as usize * N).zip(rows).for_each_init(
        || vec![0f32; wide],
        |mixed, (out, row)| {
            mixed.fill(0.0);
            for (line, share) in old[row.start * wide..].chunks_exact(wide).zip(&row.shares) {
                mixed.iter_mut().zip(line).for_each(|(m, v)| *m += v.read() * share);
            }
            for (pixel, column) in out.as_chunks_mut::<N>().0.iter_mut().zip(&columns) {
                let mut sum = [0f32; N];
                for (p, share) in mixed.as_chunks::<N>().0[column.start..].iter().zip(&column.shares) {
                    (0..N).for_each(|c| sum[c] += p[c] * share);
                }
                *pixel = sum.map(S::write);
            }
        },
    );
    new
}

fn buffer<P: Pixel>(img: &ImageBuffer<P, Vec<P::Subpixel>>, w: u32, h: u32) -> ImageBuffer<P, Vec<P::Subpixel>>
where
    P::Subpixel: Value,
{
    let (from, to) = (img.dimensions(), (w, h));
    let new = match P::CHANNEL_COUNT {
        1 => scale::<1, _>(img, from, to),
        2 => scale::<2, _>(img, from, to),
        3 => scale::<3, _>(img, from, to),
        _ => scale::<4, _>(img, from, to),
    };
    ImageBuffer::from_raw(w, h, new).unwrap()
}

/// Gives the picture exactly this size.
pub fn exact(img: &DynamicImage, w: u32, h: u32) -> DynamicImage {
    use DynamicImage::*;
    let (w, h) = (w.max(1), h.max(1));
    if (w, h) == (img.width(), img.height()) || img.width() == 0 || img.height() == 0 {
        return img.clone();
    }
    match img {
        ImageLuma8(i) => buffer(i, w, h).into(),
        ImageLumaA8(i) => buffer(i, w, h).into(),
        ImageRgb8(i) => buffer(i, w, h).into(),
        ImageRgba8(i) => buffer(i, w, h).into(),
        ImageLuma16(i) => buffer(i, w, h).into(),
        ImageLumaA16(i) => buffer(i, w, h).into(),
        ImageRgb16(i) => buffer(i, w, h).into(),
        ImageRgba16(i) => buffer(i, w, h).into(),
        ImageRgb32F(i) => buffer(i, w, h).into(),
        ImageRgba32F(i) => buffer(i, w, h).into(),
        _ => img.resize_exact(w, h, image::imageops::FilterType::Lanczos3),
    }
}

/// Makes the longer side `side` pixels long.
pub fn within(img: &DynamicImage, side: u32) -> DynamicImage {
    let ratio = side as f64 / img.width().max(img.height()) as f64;
    let part = |v: u32| (v as f64 * ratio).round() as u32;
    exact(img, part(img.width()), part(img.height()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_pixels_as_the_image_crate() {
        let mut seed = 7u32;
        let noise = image::RgbaImage::from_fn(97, 61, |_, _| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            image::Rgba(seed.to_be_bytes())
        });
        let all = DynamicImage::from(noise);
        let kinds = [all.to_luma8().into(), all.to_luma_alpha8().into(), all.to_rgb8().into(), all.to_rgb16().into(), all.to_rgba32f().into(), all];
        for img in &kinds {
            for (w, h) in [(40, 25), (200, 130), (1, 1), (97, 20), (300, 7)] {
                let right = img.resize_exact(w, h, image::imageops::FilterType::Lanczos3);
                assert_eq!(exact(img, w, h).as_bytes(), right.as_bytes(), "{:?} {w} x {h}", img.color());
            }
            assert_eq!(within(img, 50).as_bytes(), img.resize(50, 50, image::imageops::FilterType::Lanczos3).as_bytes());
        }
    }
}
