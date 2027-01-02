//! The looks and effects of GIF Maker. Each one turns a picture of the animation into another one of the same size.
//! Moving parts end where they began, so that the animation repeats without a jump.

use crate::frame::*;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

/// What an effect knows besides the picture.
pub struct Moment<'a> {
    /// The second of the animation, and how many seconds it has.
    pub t: f32,
    pub long: f32,
    /// The number of the picture.
    pub n: usize,
    /// Pictures per second.
    pub fps: f32,
    /// From 0 to 1. The usual strength is 0.5.
    pub strength: f32,
    /// The picture so many steps before this one. The first one if there are fewer.
    pub back: &'a (dyn Fn(usize) -> Arc<Frame> + Sync),
    pub letters: Letters<'a>,
}

impl Moment<'_> {
    /// The strength for amounts: 1 is usual, 2 is the most.
    fn e(&self) -> f32 {
        self.strength * 2.0
    }

    /// The strength for a mix with the picture as it was: complete at the usual strength.
    fn m(&self) -> f32 {
        self.e().min(1.0)
    }

    /// How often something repeated until now, if it does so about `rate` times per second.
    /// It is a whole number at the end of the animation.
    fn turns(&self, rate: f32) -> f32 {
        (rate * self.long).round().max(1.0) * self.t / self.long.max(0.01)
    }

    fn wave(&self, rate: f32) -> f32 {
        (self.turns(rate) * TAU).sin()
    }

    /// A place that moves in a circle, for noise that comes back to its start.
    fn walk(&self, size: f32) -> (f32, f32) {
        let (s, c) = (self.turns(0.12) * TAU).sin_cos();
        (s * size, c * size)
    }

    /// A number that changes `rate` times per second.
    fn beat(&self, rate: f32) -> i32 {
        (self.t * rate) as i32
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Color,
    Retro,
    Light,
    Motion,
    Art,
    Glitch,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Color, Kind::Retro, Kind::Light, Kind::Motion, Kind::Art, Kind::Glitch];

    pub fn name(self) -> &'static str {
        ["Color", "Retro", "Light", "Motion", "Art", "Glitch"][self as usize]
    }
}

type Work = fn(&Frame, &Moment) -> Frame;

pub struct Effect {
    pub name: &'static str,
    pub kind: Kind,
    work: Work,
}

const fn effect(name: &'static str, kind: Kind, work: Work) -> Effect {
    Effect { name, kind, work }
}

/// The settings file stores the place in this list, so new effects come at the end.
pub const EFFECTS: [Effect; 70] = [
    effect("None", Kind::Color, |f, _| f.clone()),
    effect("Duotone", Kind::Color, duotone),
    effect("Thermal", Kind::Color, thermal),
    effect("X-ray", Kind::Color, xray),
    effect("Infrared", Kind::Color, infrared),
    effect("Solarize", Kind::Color, solarize),
    effect("Posterize", Kind::Color, posterize),
    effect("Color cycle", Kind::Color, color_cycle),
    effect("Opposite colors", Kind::Color, opposite),
    effect("Green spill", Kind::Color, green_spill),
    effect("Vaporwave", Kind::Color, vaporwave),
    effect("Blueprint", Kind::Color, blueprint),
    effect("Cyanotype", Kind::Color, cyanotype),
    effect("Molten metal", Kind::Color, molten),
    effect("VHS", Kind::Retro, vhs),
    effect("8-bit", Kind::Retro, eight_bit),
    effect("Scanlines", Kind::Retro, scanlines),
    effect("Old screen", Kind::Retro, old_screen),
    effect("Phosphor", Kind::Retro, phosphor),
    effect("Night vision", Kind::Retro, night_vision),
    effect("Interlaced", Kind::Retro, interlaced),
    effect("Film grain", Kind::Retro, grain),
    effect("Dust and scratches", Kind::Retro, dust),
    effect("Polaroid", Kind::Retro, polaroid),
    effect("Code rain", Kind::Retro, code_rain),
    effect("Sonar", Kind::Retro, sonar),
    effect("Vector lines", Kind::Retro, vector_lines),
    effect("Glow", Kind::Light, glow),
    effect("Light leak", Kind::Light, light_leak),
    effect("Prism", Kind::Light, prism),
    effect("Skin glow", Kind::Light, skin_glow),
    effect("Solar flare", Kind::Light, solar_flare),
    effect("Aurora", Kind::Light, aurora),
    effect("Nebula", Kind::Light, nebula),
    effect("Rain", Kind::Light, rain),
    effect("Neon rain", Kind::Light, neon_rain),
    effect("Snow", Kind::Light, snow),
    effect("Fog", Kind::Light, fog),
    effect("Embers", Kind::Light, embers),
    effect("Handheld", Kind::Motion, handheld),
    effect("Slow zoom", Kind::Motion, slow_zoom),
    effect("Zoom burst", Kind::Motion, zoom_burst),
    effect("Hyperlapse", Kind::Motion, hyperlapse),
    effect("Trails", Kind::Motion, trails),
    effect("Frozen edges", Kind::Motion, frozen_edges),
    effect("Fisheye", Kind::Motion, fisheye),
    effect("Kaleidoscope", Kind::Motion, kaleidoscope),
    effect("Mirror", Kind::Motion, mirror),
    effect("Four colors", Kind::Motion, four_colors),
    effect("Tilted card", Kind::Motion, tilted_card),
    effect("Round corners", Kind::Motion, round_corners),
    effect("ASCII", Kind::Art, letters),
    effect("Emboss", Kind::Art, emboss),
    effect("Watercolor", Kind::Art, watercolor),
    effect("Paper", Kind::Art, paper),
    effect("Chalk", Kind::Art, chalk),
    effect("Linocut", Kind::Art, linocut),
    effect("Crosshatch", Kind::Art, crosshatch),
    effect("Purple ink", Kind::Art, purple_ink),
    effect("Newsprint", Kind::Art, newsprint),
    effect("Ink wash", Kind::Art, ink_wash),
    effect("Melting pixels", Kind::Glitch, melting),
    effect("Color shake", Kind::Glitch, color_shake),
    effect("Color split", Kind::Glitch, color_split),
    effect("Broken blocks", Kind::Glitch, broken_blocks),
    effect("Shuffled blocks", Kind::Glitch, shuffled_blocks),
    effect("Stutter", Kind::Glitch, stutter),
    effect("Strobe", Kind::Glitch, strobe),
    effect("Broken glass", Kind::Glitch, broken_glass),
    effect("Late slices", Kind::Glitch, late_slices),
];

/// How many pictures back an effect looks at most.
const BACK: usize = 24;

/// How many pictures before the shown one an effect needs, and whether it needs the first one of all.
pub fn needs(effect: usize) -> (usize, bool) {
    match EFFECTS.get(effect).map_or("", |e| e.name) {
        "Interlaced" => (2, false),
        "Phosphor" => (4, false),
        "Broken blocks" => (5, false),
        "Hyperlapse" | "Trails" => (12, false),
        "Stutter" | "Late slices" => (BACK, false),
        "Frozen edges" => (0, true),
        _ => (0, false),
    }
}

pub fn apply(effect: usize, f: &Frame, m: &Moment) -> Frame {
    match EFFECTS.get(effect) {
        Some(e) if effect > 0 && m.strength > 0.0 && f.w > 1 && f.h > 1 => (e.work)(f, m),
        _ => f.clone(),
    }
}

pub const FILTERS: [&str; 9] = ["None", "Gray", "Sepia", "Warm", "Cool", "Vivid", "Cinema", "Vignette", "Invert"];

/// Changes the colors. `strength` goes from 0 to 1.
pub fn filter(filter: usize, f: &Frame, strength: f32) -> Frame {
    if filter == 0 || strength <= 0.0 {
        return f.clone();
    }
    f.each(|x, y, c| {
        let l = luma(c);
        let new = match filter {
            1 => [l; 3],
            2 => [l * 1.07 + 0.03, l * 0.86 + 0.02, l * 0.63],
            3 => [c[0] * 1.12 + 0.02, c[1] * 1.02, c[2] * 0.82],
            4 => [c[0] * 0.84, c[1] * 1.0, c[2] * 1.14 + 0.02],
            5 => saturate(contrast(c, 1.12), 1.5),
            6 => {
                // Dark parts go to teal, light ones to orange.
                let c = contrast(saturate(c, 0.9), 1.15);
                add(c, mix([-0.05, 0.02, 0.07], [0.07, 0.02, -0.06], l))
            }
            7 => times(c, 1.0 - 0.85 * smooth(0.45, 1.15, corner(f, x, y))),
            _ => c.map(|v| 1.0 - v),
        };
        mix(c, new, strength)
    })
}

/// How far a pixel is from the middle: 1 at the edges of the shorter and of the longer side.
fn corner(f: &Frame, x: usize, y: usize) -> f32 {
    let (u, v) = ((x as f32 / f.w as f32 - 0.5) * 2.0, (y as f32 / f.h as f32 - 0.5) * 2.0);
    (u * u + v * v).sqrt()
}

/// Gives each pixel a color by its light.
fn by_light(f: &Frame, m: &Moment, colors: &[u32], more: f32) -> Frame {
    let colors: Vec<Rgb> = colors.iter().map(|c| hex(*c)).collect();
    f.each(|_, _, c| mix(c, ramp(&colors, (luma(c) - 0.5) * more + 0.5), m.m()))
}

/// Lines from top to bottom that darken the picture.
fn lines(y: usize, wide: f32, dark: f32) -> f32 {
    1.0 - dark * (0.5 - 0.5 * (y as f32 / wide * TAU).cos())
}

fn duotone(f: &Frame, m: &Moment) -> Frame {
    by_light(f, m, &[0x1B1246, 0x7A2C8F, 0xF2617A, 0xFFE1A8], 0.9 + 0.3 * m.e())
}

fn thermal(f: &Frame, m: &Moment) -> Frame {
    by_light(&f.blur(f.unit() * m.e()), m, &[0x05010F, 0x2A0A7A, 0x9B1B9A, 0xE8433A, 0xFFA71A, 0xFFF26B, 0xFFFFFF], 1.1)
}

fn xray(f: &Frame, m: &Moment) -> Frame {
    let edges = f.edges(f.unit());
    f.each(|x, y, c| {
        let l = (1.0 - luma(c)).powf(1.5) * 0.85 + edges[y * f.w + x] * 0.9 * m.e();
        mix(c, ramp(&[hex(0x02060F), hex(0x1F4E79), hex(0x9CD3EE), hex(0xF6FDFF)], l), m.m())
    })
}

fn infrared(f: &Frame, m: &Moment) -> Frame {
    f.each(|_, _, c| {
        // Plants reflect infrared light, which this film shows as red and pink.
        let plant = ((c[1] - c[0].max(c[2]) * 0.92) * 5.0).clamp(0.0, 1.0);
        let film = [c[1] * 0.35 + c[0] * 0.75, c[2] * 0.4 + c[0] * 0.45, c[2] * 0.75 + c[1] * 0.25];
        let pink = [0.55 + luma(c) * 0.7, luma(c) * 0.42, 0.22 + luma(c) * 0.5];
        mix(c, contrast(mix(film, pink, plant), 1.0 + 0.15 * m.e()), m.m())
    })
}

fn solarize(f: &Frame, m: &Moment) -> Frame {
    let edge = 0.75 - 0.25 * m.e();
    f.each(|_, _, c| mix(c, c.map(|v| if v > edge { (1.0 - v) / (1.0 - edge) } else { v / edge.max(0.05) }), m.m()))
}

fn posterize(f: &Frame, m: &Moment) -> Frame {
    let steps = (8.0 - 3.0 * m.e()).round().max(2.0) - 1.0;
    f.brushed(f.unit() * 1.5).each(|_, _, c| saturate(c.map(|v| (v * steps).round() / steps), 1.25))
}

fn color_cycle(f: &Frame, m: &Moment) -> Frame {
    let turn = m.turns(0.4);
    f.each(|_, _, c| mix(c, turn_hue(saturate(c, 1.0 + 0.4 * m.e()), turn), m.m()))
}

fn opposite(f: &Frame, m: &Moment) -> Frame {
    // The light stays, and the color goes to the other side of the wheel.
    f.each(|_, _, c| mix(c, saturate(turn_hue(c, 0.5), 0.8 + 0.4 * m.e()), m.m()))
}

fn green_spill(f: &Frame, m: &Moment) -> Frame {
    let soft = f.blur(f.unit() * 14.0).edges(f.unit() * 6.0);
    f.each(|x, y, c| {
        let k = (soft[y * f.w + x] * 2.2 + 0.25 + 0.2 * (1.0 - luma(c))).min(1.0) * 0.5 * m.e();
        screen(times(c, 1.0 - 0.15 * m.m()), times([0.1, 1.0, 0.3], k))
    })
}

fn vaporwave(f: &Frame, m: &Moment) -> Frame {
    let soft = f.blur(f.unit() * 8.0);
    let colors = [hex(0x1A0B4B), hex(0x6A1FB0), hex(0xFF4FB4), hex(0xFFB199), hex(0x9EF7FF)];
    f.each(|x, y, c| {
        let glow = part(soft.px[y * f.w + x]);
        let l = contrast(c, 1.2);
        let new = screen(mix(l, ramp(&colors, luma(l) * 0.75 + (1.0 - y as f32 / f.h as f32) * 0.25), 0.72), times(glow, 0.22 * m.e()));
        mix(c, times(new, lines(y, f.unit() * 3.0, 0.16)), m.m())
    })
}

fn blueprint(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let edges = f.blur(u * 0.6).edges(u);
    let grid = |v: usize, step: f32| ((v as f32 / (step * u)).fract() * step * u < u.max(1.0)) as i32 as f32;
    f.each(|x, y, c| {
        let e = smooth(0.12, 0.5, edges[y * f.w + x] * (0.6 + 0.6 * m.e()));
        let line = 0.07 * grid(x, 16.0).max(grid(y, 16.0)) + 0.1 * grid(x, 80.0).max(grid(y, 80.0));
        let sheet = add(mix(hex(0x0B3A78), hex(0x1A5CA8), luma(c) * 0.7), [line; 3]);
        mix(c, mix(sheet, hex(0xEAF4FF), e), m.m())
    })
}

/// The fibers and the soft bumps of a sheet of paper, around 1.
fn sheet(x: usize, y: usize, u: f32, rough: f32) -> f32 {
    let (x, y) = (x as f32 / u, y as f32 / u);
    let bump = clouds(x * 0.35, y * 0.35, 5) - clouds(x * 0.35 + 0.3, y * 0.35 + 0.3, 5);
    1.0 + rough * (bump * 0.9 + (noise(x * 0.9, y * 0.12, 9) - 0.5) * 0.12 + (clouds(x * 0.02, y * 0.02, 3) - 0.5) * 0.16)
}

fn cyanotype(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let colors = [hex(0x07203F), hex(0x0F4C81), hex(0x5F9AC4), hex(0xDCE9EE), hex(0xF7F3E6)];
    f.each(|x, y, c| {
        // The brush leaves an uneven border.
        let side = x.min(f.w - 1 - x).min(y).min(f.h - 1 - y) as f32 / u;
        let bare = 1.0 - smooth(4.0, 9.0, side + clouds(x as f32 / u * 0.2, y as f32 / u * 0.2, 2) * 8.0 - 2.0);
        let new = mix(ramp(&colors, contrast([luma(c); 3], 1.2)[0]), colors[4], bare * m.m());
        mix(c, times(new, sheet(x, y, u, 0.6 * m.e())), m.m())
    })
}

fn molten(f: &Frame, m: &Moment) -> Frame {
    let soft = f.blur(f.unit() * 2.5);
    let slopes = soft.slopes(f.unit() * 1.5);
    let colors = [hex(0x140300), hex(0x5C1200), hex(0xD9480F), hex(0xFFB01F), hex(0xFFF6C8), hex(0xC96A10), hex(0x3A0C00)];
    let turn = m.turns(0.25);
    f.each(|x, y, c| {
        let (a, b) = slopes[y * f.w + x];
        let l = luma(part(soft.px[y * f.w + x]));
        let v = (l * 1.3 + (a - b) * 0.45 * m.e() + turn).rem_euclid(1.0);
        mix(c, screen(ramp(&colors, 1.0 - (2.0 * v - 1.0).abs()), [((a - b) * 0.8 - 0.35).max(0.0); 3]), m.m())
    })
}

fn vhs(f: &Frame, m: &Moment) -> Frame {
    let (u, e, n) = (f.unit(), m.e(), m.beat(15.0));
    let band = m.turns(0.35).fract() * 1.3 - 0.15;
    let split = 2.2 * u * e;
    f.each(|x, y, _| {
        let (px, v) = (x as f32, y as f32 / f.h as f32);
        let near = (1.0 - (v - band).abs() * 14.0).max(0.0);
        let row = (y as f32 / u / 2.0) as i32;
        let jump = (hash((y as f32 / u / 14.0) as i32, n, 1) > 0.965) as i32 as f32 * (hash(n, row / 7, 2) - 0.5) * 40.0;
        let shift = ((hash(row, n, 3) - 0.5) * 1.4 + near * (hash(row, n, 4) - 0.2) * 26.0 + jump) * u * e;
        let at = |dx: f32| f.at(px + shift + dx, y as f32);
        let (own, a, b) = (at(0.0), at(-split), at(split * 1.3));
        // The colors of a tape are softer than its light, and they sit a little to the side.
        let c = [mix(own, a, 0.8)[0], own[1], mix(own, b, 0.8)[2]];
        let dirt = (hash(x as i32, y as i32, n) - 0.5) * 0.12 * e + near * (hash((px / u / 5.0) as i32, row, n) > 0.75) as i32 as f32 * 0.45 * e.min(1.0);
        times(add(saturate(c, 1.2), [dirt; 3]), lines(y, 2.6 * u, 0.2 * e.min(1.4)))
    })
}

/// The order in which the pixels of a 4 by 4 square turn on, from 0 to 1.
fn bayer(x: usize, y: usize) -> f32 {
    [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5][(y & 3) * 4 + (x & 3)] as f32 / 16.0
}

fn eight_bit(f: &Frame, m: &Moment) -> Frame {
    let size = (f.unit() * (2.0 + 2.5 * m.e())).max(1.0);
    let (w, h) = (((f.w as f32 / size) as usize).max(2), ((f.h as f32 / size) as usize).max(2));
    let small = f.resized(w, h).each(|x, y, c| {
        let k = (bayer(x, y) - 0.5) / 4.0;
        saturate(c, 1.35).map(|v| ((v + k).clamp(0.0, 1.0) * 4.0).round() / 4.0)
    });
    f.each(|x, y, _| part(small.px[(y * h / f.h) * w + x * w / f.w]))
}

fn scanlines(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let bar = m.turns(0.3).fract();
    f.each(|x, y, c| {
        let _ = x;
        let away = (y as f32 / f.h as f32 - bar).rem_euclid(1.0);
        times(c, lines(y, 3.2 * u, 0.42 * m.e().min(1.8)) * (1.06 + 0.08 * (1.0 - away * 8.0).max(0.0)))
    })
}

/// Bends the picture as the glass of an old screen does. The second value is how dark the edge is.
pub fn bulge(f: &Frame, x: f32, y: f32, k: f32) -> ((f32, f32), f32) {
    let (w, h) = (f.w as f32, f.h as f32);
    let (u, v) = ((x + 0.5) / w * 2.0 - 1.0, (y + 0.5) / h * 2.0 - 1.0);
    let (a, b) = (u * (1.0 + k * v * v), v * (1.0 + k * u * u));
    let side = 1.0 - a.abs().max(b.abs());
    (((a + 1.0) / 2.0 * w - 0.5, (b + 1.0) / 2.0 * h - 0.5), smooth(-0.004, 0.012, side))
}

fn old_screen(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let glow = f.blur(3.0 * u);
    let third = u.max(1.0);
    f.each(|x, y, _| {
        let ((sx, sy), inside) = bulge(f, x as f32, y as f32, 0.09 * m.e());
        // Rows of red, green and blue strips. They do not line up with the lines, and that gives the soft waves.
        let strip = (x as f32 / third) as usize % 3;
        let mask: Rgb = std::array::from_fn(|i| if i == strip { 1.35 } else { 0.8 });
        let wave = 1.0 + 0.06 * m.e() * ((sx * 0.31 / u).sin() * (sy * 0.29 / u + m.turns(0.4) * TAU).sin());
        let c = add(f.at(sx, sy), times(glow.at(sx, sy), 0.3 * m.e()));
        times(multiply(c, mix([1.0; 3], mask, 0.6 * m.m())), inside * wave * lines(sy.max(0.0) as usize, 3.0 * u, 0.3 * m.m()))
    })
}

fn phosphor(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let old = |n: usize| (m.back)(n).light();
    let late: Vec<Vec<f32>> = (1..=4).map(old).collect();
    let lit = f.each(|x, y, c| {
        let i = y * f.w + x;
        let l = late.iter().enumerate().fold(luma(c), |l, (n, o)| l.max(o[i] * 0.72f32.powi(n as i32 + 1)));
        times([0.16, 1.0, 0.36], contrast([l; 3], 1.15)[0].max(0.0))
    });
    let glow = lit.blur(4.0 * u);
    f.each(|x, y, c| {
        let i = y * f.w + x;
        let new = add(part(lit.px[i]), times(part(glow.px[i]), 0.5 * m.e()));
        mix(c, times(add(new, [0.0, 0.03, 0.01]), lines(y, 3.0 * u, 0.35)), m.m())
    })
}

fn night_vision(f: &Frame, m: &Moment) -> Frame {
    let (u, n) = (f.unit(), m.beat(20.0));
    let glow = f.blur(5.0 * u);
    let (w, h) = (f.w as f32, f.h as f32);
    let mut out = f.each(|x, y, c| {
        let i = y * f.w + x;
        let l = luma(c).powf(0.75) * 0.95 + luma(part(glow.px[i])) * 0.35 + (hash(x as i32, y as i32, n) - 0.5) * 0.2 * m.e();
        let round = 1.0 - 0.75 * smooth(0.65, 1.25, corner(f, x, y));
        mix(c, times(ramp(&[hex(0x021005), hex(0x1E8A3C), hex(0xC8FFD0)], l), round * lines(y, 2.6 * u, 0.15)), m.m())
    });
    // The marks of the device.
    let (ink, r, d, s) = (hex(0xB6FFC4), 0.6 * u, w.min(h) * 0.09, w.min(h) * 0.07);
    for (x, y, a, b) in [(d, d, 1.0, 1.0), (w - d, d, -1.0, 1.0), (d, h - d, 1.0, -1.0), (w - d, h - d, -1.0, -1.0)] {
        out.line(x, y, x + s * a, y, r, ink, 0.8, false);
        out.line(x, y, x, y + s * b, r, ink, 0.8, false);
    }
    for (a, b) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        out.line(w / 2.0 + a * s * 0.35, h / 2.0 + b * s * 0.35, w / 2.0 + a * s, h / 2.0 + b * s, r, ink, 0.7, false);
    }
    if m.turns(1.0).fract() < 0.6 {
        out.dot(w - d - s * 0.35, d + s * 0.35, s * 0.13, hex(0xFF4A3D), 1.0, false);
    }
    out
}

fn interlaced(f: &Frame, m: &Moment) -> Frame {
    let old = (m.back)(2);
    let high = f.unit().round().max(1.0) as usize;
    f.each(|x, y, c| {
        if y / high % 2 == 0 {
            return c;
        }
        let late = part(old.px[y * f.w + x]);
        // A picture that does not move shows the comb too.
        let own = f.at(x as f32 + 1.6 * f.unit() * m.e(), y as f32);
        times(mix(c, mix(late, own, 0.4), m.m()), 0.92)
    })
}

fn grain(f: &Frame, m: &Moment) -> Frame {
    let (u, n) = (f.unit().max(1.0), m.beat(24.0));
    f.each(|x, y, c| {
        let (px, py) = (x as f32 / u, y as f32 / u);
        let g = hash(px as i32, py as i32, n) + noise(px * 0.7, py * 0.7, n) - 1.0;
        // Film shows its grain in the middle tones.
        let l = luma(c);
        add(c, [g * 0.17 * m.e() * (0.45 + 2.2 * l * (1.0 - l)); 3])
    })
}

fn dust(f: &Frame, m: &Moment) -> Frame {
    let (u, n, e) = (f.unit(), m.beat(12.0), m.e());
    let (w, h) = (f.w as f32, f.h as f32);
    let shake = (hash(n, 1, 1) - 0.5) * 1.6 * u * e;
    let mut out = f.each(|x, y, _| {
        let c = f.at(x as f32, y as f32 + shake);
        let l = luma(c);
        let old = mix(c, [l * 1.04 + 0.02, l * 0.92 + 0.01, l * 0.74], 0.55 * m.m());
        times(old, (1.0 - 0.35 * smooth(0.6, 1.4, corner(f, x, y))) * (1.0 + (hash(n, 2, 2) - 0.5) * 0.13 * e))
    });
    for i in 0..(14.0 * e) as i32 {
        let r = |k: i32| hash(i, n, k);
        let color = if r(3) > 0.45 { [0.95, 0.93, 0.86] } else { [0.08; 3] };
        let (x, y, long, turn) = (r(4) * w, r(5) * h, r(6) * r(6) * 9.0 * u, r(7) * TAU);
        out.line(x, y, x + turn.cos() * long, y + turn.sin() * long, (0.3 + r(8)) * u * 0.8, color, 0.75, false);
    }
    // Scratches stay at their place for some time.
    for i in 0..(4.0 * e) as i32 {
        let slow = m.beat(2.5);
        if hash(i, slow, 9) > 0.45 {
            let x = hash(i, slow, 10) * w + (hash(i, n, 11) - 0.5) * 2.0 * u;
            out.line(x, 0.0, x + (hash(i, slow, 12) - 0.5) * 6.0 * u, h, 0.25 * u, [0.95, 0.93, 0.88], 0.45, false);
        }
    }
    out
}

fn polaroid(f: &Frame, m: &Moment) -> Frame {
    let short = f.w.min(f.h) as f32;
    let (side, foot) = (short * 0.05, short * 0.17);
    let (w, h) = (f.w as f32 - 2.0 * side, f.h as f32 - side - foot);
    let k = (w / f.w as f32).max(h / f.h as f32);
    let (ox, oy) = ((f.w as f32 - w / k) / 2.0, (f.h as f32 - h / k) / 2.0);
    f.each(|x, y, _| {
        let (px, py) = (x as f32 - side, y as f32 - side);
        if px < 0.0 || py < 0.0 || px >= w || py >= h {
            let near = (-px).max(-py).max(px - w).max(py - h) / f.unit();
            return times([0.965, 0.955, 0.93], sheet(x, y, f.unit(), 0.12) - 0.1 * (1.0 - near / 1.5).max(0.0));
        }
        let c = f.at(px / k + ox, py / k + oy);
        // Old instant film has gray shadows and warm light.
        let new = add(times(saturate(c, 0.82), 0.86), [0.09, 0.075, 0.05]);
        let v = corner(f, x, y);
        times(mix(c, mix(new, [1.0, 0.86, 0.66], 0.1), m.m()), 1.0 - 0.18 * m.e() * smooth(0.5, 1.2, v))
    })
}

const CODE: &str = "0123456789ABCDEFZ:=*+-<>|#$%&@\u{FF66}\u{FF71}\u{FF73}\u{FF74}\u{FF76}\u{FF77}\u{FF79}\u{FF7B}\u{FF7C}\u{FF7D}\u{FF7E}\u{FF80}\u{FF82}\u{FF83}\u{FF85}\u{FF86}\u{FF87}\u{FF88}\u{FF8A}\u{FF8B}\u{FF8E}\u{FF8F}\u{FF90}\u{FF91}\u{FF92}\u{FF93}\u{FF94}\u{FF95}\u{FF97}\u{FF98}\u{FF9C}";

fn code_rain(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let (cw, ch) = ((6.5 * u).max(4.0) as usize, (10.0 * u).max(6.0) as usize);
    let g = (m.letters)(CODE, cw, ch);
    let rows = f.h.div_ceil(ch) as f32;
    let small = f.resized(f.w.div_ceil(cw), f.h.div_ceil(ch));
    f.each(|x, y, c| {
        let (col, row) = (x / cw, y / ch);
        let long = rows * (0.45 + 0.5 * hash(col as i32, 1, 1));
        let loops = m.turns(0.25 + 0.35 * hash(col as i32, 2, 2)) + hash(col as i32, 3, 3);
        let behind = (loops * (rows + long) - row as f32).rem_euclid(rows + long);
        let light = (1.0 - behind / long).max(0.0);
        let pick = hash(col as i32, row as i32, (m.t * 4.0 + hash(col as i32, row as i32, 7) * 9.0) as i32);
        let cover = g.cover((pick * g.chars.len() as f32) as usize % g.chars.len().max(1), x % cw, y % ch);
        let l = luma(part(small.px[row * small.w + col]));
        let ink = if behind < 1.0 { [0.85, 1.0, 0.9] } else { times([0.1, 1.0, 0.35], light.powf(1.4) * (0.35 + l)) };
        let ground = times([0.05, 0.42, 0.16], luma(c) * 0.75);
        mix(c, add(ground, times(ink, cover * 1.1)), m.m())
    })
}

fn sonar(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let edges = f.blur(u).edges(u);
    let (cx, cy, full) = (f.w as f32 / 2.0, f.h as f32 / 2.0, (f.w as f32).hypot(f.h as f32) / 2.0);
    let sweep = m.turns(0.35);
    f.each(|x, y, c| {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let r = dx.hypot(dy);
        let behind = (sweep - (dy.atan2(dx) / TAU)).rem_euclid(1.0);
        let light = (1.0 - behind * 1.3).max(0.0).powi(2);
        let ring = 1.0 - ((r / full * 5.0).fract() * full / 5.0 / u).min(1.0);
        let cross = (dx.abs().min(dy.abs()) < 0.5 * u.max(1.0)) as i32 as f32;
        let echo = smooth(0.08, 0.5, edges[y * f.w + x]) * (0.25 + 1.1 * light) * m.e().max(0.4);
        let new = times([0.15, 1.0, 0.5], 0.05 + luma(c) * (0.16 + 0.35 * light) + echo + 0.22 * ring.max(cross) + 0.12 * light);
        mix(c, new, m.m())
    })
}

fn vector_lines(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let edges = f.blur(1.2 * u).edges(u);
    let drawn = f.each(|x, y, c| {
        let k = smooth(0.1, 0.32, edges[y * f.w + x]);
        times(mix([0.2, 1.0, 0.75], saturate(c, 2.0), 0.35), k)
    });
    let glow = drawn.blur(3.5 * u);
    f.each(|x, y, c| {
        let i = y * f.w + x;
        mix(c, add(add(part(drawn.px[i]), times(part(glow.px[i]), 0.9 * m.e())), [0.01, 0.02, 0.03]), m.m())
    })
}

fn glow(f: &Frame, m: &Moment) -> Frame {
    let bright = f.each(|_, _, c| times(c, smooth(0.35, 0.9, luma(c))));
    let (near, far) = (bright.blur(5.0 * f.unit()), bright.blur(20.0 * f.unit()));
    f.each(|x, y, c| {
        let i = y * f.w + x;
        screen(c, times(add(part(near.px[i]), part(far.px[i])), 0.55 * m.e()))
    })
}

fn light_leak(f: &Frame, m: &Moment) -> Frame {
    let (a, b) = (m.wave(0.13), m.wave(0.21));
    f.each(|x, y, c| {
        let (u, v) = (x as f32 / f.w as f32, y as f32 / f.h as f32);
        let spot = |cx: f32, cy: f32, r: f32| (1.0 - ((u - cx) / r).hypot((v - cy) / (r * 1.6))).max(0.0).powi(2);
        let one = times([1.0, 0.38, 0.08], spot(-0.05 + 0.1 * a, 0.35 + 0.25 * b, 0.55) * 1.3);
        let two = times([1.0, 0.75, 0.25], spot(1.05 - 0.1 * b, 0.7 + 0.2 * a, 0.42));
        let three = times([0.9, 0.12, 0.4], spot(0.15 + 0.12 * b, 1.05, 0.5) * 0.7);
        screen(c, times(add(add(one, two), three), 0.85 * m.e()))
    })
}

fn prism(f: &Frame, m: &Moment) -> Frame {
    let turn = m.turns(0.15) * TAU;
    let (w, h) = (f.w as f32, f.h as f32);
    const STEPS: usize = 7;
    let far = 13.0 * f.unit() * m.e();
    f.each(|x, y, c| {
        let edge = smooth(0.15, 1.0, ((x as f32 / w - 0.5) * 2.0).hypot((y as f32 / h - 0.5) * 2.0));
        let (mut sum, mut all) = ([0.0; 3], [0.0; 3]);
        for i in 0..STEPS {
            let k = i as f32 / (STEPS - 1) as f32;
            let color = add(hue(k * 0.75), [0.12; 3]);
            let d = (k - 0.5) * 2.0 * far * (0.25 + edge);
            sum = add(sum, multiply(f.at(x as f32 + turn.cos() * d, y as f32 + turn.sin() * d), color));
            all = add(all, color);
        }
        let split = std::array::from_fn(|i| sum[i] / all[i]);
        screen(mix(c, split, m.m()), times(hue(x as f32 / w * 0.6 + y as f32 / h * 0.4 + m.turns(0.15)), 0.16 * m.e() * edge))
    })
}

fn skin_glow(f: &Frame, m: &Moment) -> Frame {
    // Light that goes into skin or wax comes out red and soft.
    let soft = f.each(|_, _, c| times(multiply(c, [1.0, 0.34, 0.2]), smooth(0.2, 0.8, luma(c)))).blur(11.0 * f.unit());
    f.each(|x, y, c| screen(add(c, [0.02 * m.e(), 0.0, 0.0]), times(part(soft.px[y * f.w + x]), 0.8 * m.e())))
}

fn solar_flare(f: &Frame, m: &Moment) -> Frame {
    let (w, h, u) = (f.w as f32, f.h as f32, f.unit());
    let (sx, sy) = (w * (0.72 + 0.16 * m.wave(0.12)), h * (0.24 + 0.05 * m.wave(0.2)));
    let long = w.max(h);
    let beat = 1.0 + 0.1 * m.wave(0.8);
    f.each(|x, y, c| {
        let (dx, dy) = (x as f32 - sx, y as f32 - sy);
        let r = dx.hypot(dy) / long;
        let rays = noise(dy.atan2(dx) * 7.0, 3.0, 4).powi(3) * 0.8;
        let core = 0.012 / (r * r + 0.012) + rays * 0.03 / (r + 0.05);
        let streak = (1.0 - (dy.abs() / (2.2 * u)).min(1.0)) * (1.0 - r * 1.3).max(0.0) * 0.6;
        let mut light = add(times([1.0, 0.72, 0.36], core * beat), times([0.6, 0.75, 1.0], streak));
        // The lens reflects the sun through the middle of the picture.
        for (k, size, color) in [(0.6, 0.035, 0x7CFFB2), (1.25, 0.06, 0xFF9A4A), (1.6, 0.025, 0x6FA8FF), (1.95, 0.09, 0xB06BFF)] {
            let (gx, gy) = (sx + (w / 2.0 - sx) * k, sy + (h / 2.0 - sy) * k);
            let d = (x as f32 - gx).hypot(y as f32 - gy) / long;
            light = add(light, times(hex(color), 0.2 * smooth(size, size * 0.75, d)));
        }
        screen(c, times(light, 0.8 * m.e()))
    })
}

fn aurora(f: &Frame, m: &Moment) -> Frame {
    let (a, b) = m.walk(0.8);
    f.each(|x, y, c| {
        let (u, v) = (x as f32 / f.w as f32, y as f32 / f.h as f32);
        let mut light = [0.0; 3];
        for (i, color) in [0x35F5A0, 0x2FD6E8, 0xA35BFF].into_iter().enumerate() {
            let s = i as i32;
            let bend = clouds(u * 2.4 + a + s as f32 * 3.0, b, 20 + s);
            let base = 0.2 + 0.42 * bend + 0.07 * i as f32;
            let up = (base - v) / 0.42;
            let shine = if up < 0.0 { (1.0 + up * 9.0).max(0.0) } else { (1.0 - up).max(0.0).powf(1.6) };
            let folds = 0.4 + 0.9 * noise(u * 34.0 + bend * 9.0 + a * 4.0, 0.0, 30 + s);
            light = add(light, times(hex(color), shine * folds));
        }
        screen(times(c, 1.0 - 0.22 * m.m()), times(light, 0.75 * m.e()))
    })
}

fn nebula(f: &Frame, m: &Moment) -> Frame {
    let (a, b) = m.walk(0.5);
    let u = f.unit();
    let k = 3.0 / f.w.max(f.h) as f32;
    f.each(|x, y, c| {
        let (px, py) = (x as f32 * k, y as f32 * k);
        let bend = clouds(px + a, py + b, 41) * 1.8;
        let gas = clouds(px + bend + b, py + bend * 0.7 - a, 42);
        let dust = clouds(px * 1.7 - a, py * 1.7 + bend, 43);
        let light = add(times(hex(0x7A2BFF), smooth(0.35, 0.85, gas)), times(hex(0xFF3D9A), smooth(0.45, 0.9, dust)));
        let light = add(light, times(hex(0x2BB6FF), smooth(0.5, 0.9, 1.0 - gas) * 0.6));
        let (gx, gy) = ((x as f32 / u / 3.0) as i32, (y as f32 / u / 3.0) as i32);
        let star = (hash(gx, gy, 44) > 0.988) as i32 as f32 * (0.55 + 0.45 * (m.turns(0.5) * TAU + hash(gx, gy, 45) * TAU).sin());
        let (fx, fy) = ((x as f32 / u / 3.0).fract() - 0.5, (y as f32 / u / 3.0).fract() - 0.5);
        let star = star * (1.0 - (fx.hypot(fy)) * 2.4).max(0.0);
        screen(times(c, 1.0 - 0.25 * m.m()), times(add(light, [star * 1.5; 3]), 0.75 * m.e()))
    })
}

/// Lines that fall. Each layer is farther away.
fn drops(f: &mut Frame, m: &Moment, count: f32, colors: &[Rgb], thick: f32) {
    let (w, h, u) = (f.w as f32, f.h as f32, f.unit());
    for i in 0..(count * m.e() * (w * h) / (w.max(h) * w.max(h))) as i32 {
        let r = |k: i32| hash(i, k, 77);
        let near = 0.35 + 0.65 * r(1);
        let long = 26.0 * u * near;
        let fall = (m.turns(1.6 * near) + r(2)).fract();
        let y = fall * (h + long * 2.0) - long;
        let x = r(3) * (w + h * 0.2) - y * 0.12;
        f.line(x, y, x - long * 0.12, y + long, thick * u * near, colors[i as usize % colors.len()], 0.5 * near, true);
    }
}

fn rain(f: &Frame, m: &Moment) -> Frame {
    let mut out = f.each(|_, _, c| mix(c, times(add(saturate(c, 0.6), [0.0, 0.02, 0.05]), 0.8), m.m()));
    drops(&mut out, m, 420.0, &[[0.62, 0.7, 0.8]], 0.35);
    out
}

fn neon_rain(f: &Frame, m: &Moment) -> Frame {
    let wet = f.each(|x, y, c| {
        let k = x as f32 / f.w as f32 + 0.2 * (y as f32 / f.h as f32);
        let tint = mix([0.1, 0.75, 1.0], [1.0, 0.15, 0.7], smooth(0.2, 0.95, k));
        mix(c, screen(times(contrast(c, 1.15), 0.72), times(tint, 0.1 + 0.35 * luma(c))), m.m())
    });
    let mut out = glow(&wet, m);
    drops(&mut out, m, 330.0, &[[0.15, 0.9, 1.0], [1.0, 0.2, 0.75], [0.7, 0.5, 1.0]], 0.45);
    out
}

fn snow(f: &Frame, m: &Moment) -> Frame {
    let (w, h, u) = (f.w as f32, f.h as f32, f.unit());
    let mut out = f.each(|_, _, c| mix(c, add(times(saturate(c, 0.8), 0.92), [0.03, 0.04, 0.06]), m.m()));
    for i in 0..(260.0 * m.e() * (w * h) / (w.max(h) * w.max(h))) as i32 {
        let r = |k: i32| hash(i, k, 88);
        let near = r(1) * r(1);
        let size = (0.7 + 2.6 * near) * u;
        let y = (m.turns(0.12 + 0.28 * near) + r(2)).fract() * (h + 4.0 * size) - 2.0 * size;
        let sway = ((m.turns(0.25 + 0.2 * r(4)) + r(5)) * TAU).sin() * (5.0 + 9.0 * near) * u;
        // The nearest flakes are out of focus.
        for (k, a) in [(1.0, 0.45), (0.6, 0.6)] {
            out.dot(r(3) * w + sway, y, size * k, [1.0; 3], a * (1.0 - 0.45 * near), false);
        }
    }
    out
}

fn fog(f: &Frame, m: &Moment) -> Frame {
    let (a, b) = m.walk(0.9);
    let k = 2.6 / f.w.max(f.h) as f32;
    f.each(|x, y, c| {
        let (px, py) = (x as f32 * k, y as f32 * k);
        let thick = clouds(px + a, py * 1.8 + b * 0.4, 51) * 0.6 + clouds(px * 1.9 - a, py * 3.0, 55) * 0.4;
        let low = 0.55 + 0.6 * (y as f32 / f.h as f32);
        mix(saturate(c, 1.0 - 0.25 * m.m()), [0.82, 0.85, 0.88], (smooth(0.2, 0.85, thick) * low * 0.62 * m.e()).min(0.94))
    })
}

fn embers(f: &Frame, m: &Moment) -> Frame {
    let (w, h, u) = (f.w as f32, f.h as f32, f.unit());
    let mut out = f.each(|_, y, c| {
        let low = (y as f32 / h).powi(2);
        screen(mix(c, times(multiply(c, [1.05, 0.9, 0.78]), 0.88), m.m()), times([0.9, 0.28, 0.05], 0.28 * low * m.e()))
    });
    for i in 0..(150.0 * m.e()) as i32 {
        let r = |k: i32| hash(i, k, 99);
        let life = (m.turns(0.18 + 0.3 * r(1)) + r(2)).fract();
        let turn = (m.turns(0.4) + r(4)) * TAU;
        let (x, y) = (r(3) * w + turn.sin() * 14.0 * u * life + life * 20.0 * u, h * (1.05 - life * (0.6 + 0.6 * r(5))));
        let light = (life * PI).sin() * (0.65 + 0.35 * (turn * 5.0).sin());
        let size = (0.4 + 0.9 * r(6)) * u;
        out.dot(x, y, size * 3.2, [1.0, 0.3, 0.05], 0.18 * light, true);
        out.dot(x, y, size, mix([1.0, 0.45, 0.1], [1.0, 0.9, 0.55], light), light, true);
    }
    out
}

/// Turns and enlarges the picture around its middle, and moves it.
fn moved(f: &Frame, zoom: f32, turn: f32, (dx, dy): (f32, f32)) -> Frame {
    let (cx, cy) = (f.w as f32 / 2.0, f.h as f32 / 2.0);
    let (s, c) = turn.sin_cos();
    f.warp(|x, y| {
        let (x, y) = ((x - cx) / zoom, (y - cy) / zoom);
        (x * c - y * s + cx + dx, x * s + y * c + cy + dy)
    })
}

fn handheld(f: &Frame, m: &Moment) -> Frame {
    let k = 5.0 * f.unit() * m.e();
    let sway = |a: f32, b: f32, c: f32| (m.wave(a) + 0.6 * ((m.turns(b) + 0.3) * TAU).sin() + 0.35 * ((m.turns(c) + 0.7) * TAU).sin()) / 1.6;
    let (x, y) = (sway(0.4, 1.1, 2.3) * k, sway(0.5, 0.9, 2.7) * k);
    moved(f, 1.0 + 0.045 * m.e(), sway(0.3, 0.8, 1.9) * 0.012 * m.e(), (x, y))
}

fn slow_zoom(f: &Frame, m: &Moment) -> Frame {
    // In and out again, so that the end fits the start.
    let k = 0.5 - 0.5 * (m.t / m.long.max(0.01) * TAU).cos();
    moved(f, 1.0 + 0.35 * m.e() * k, 0.0, (0.0, 0.0))
}

fn zoom_burst(f: &Frame, m: &Moment) -> Frame {
    let beat = (1.0 - m.turns(0.9).fract()).powi(3);
    let (cx, cy) = (f.w as f32 / 2.0, f.h as f32 / 2.0);
    let far = 0.16 * m.e() * (0.3 + beat);
    const STEPS: usize = 14;
    f.each(|x, y, c| {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let mut sum = [0.0; 3];
        for i in 0..STEPS {
            let k = 1.0 - far * (i as f32 + hash(x as i32, y as i32, 1)) / STEPS as f32;
            sum = add(sum, f.at(cx + dx * k, cy + dy * k));
        }
        let away = (dx / cx).hypot(dy / cy).min(1.0);
        times(mix(c, times(sum, 1.0 / STEPS as f32), smooth(0.05, 0.5, away)), 1.0 + 0.25 * beat * m.m())
    })
}

fn hyperlapse(f: &Frame, m: &Moment) -> Frame {
    // Long exposures: the light of the last pictures runs together.
    let many = (2.0 + 5.0 * m.e()) as usize;
    let old: Vec<Arc<Frame>> = (1..=many).map(|n| (m.back)(n)).collect();
    let run = f.each(|x, y, c| {
        let i = y * f.w + x;
        let (mut sum, mut top) = (c, c);
        for o in &old {
            let p = part(o.px[i]);
            sum = add(sum, p);
            top = std::array::from_fn(|k| top[k].max(p[k]));
        }
        saturate(contrast(mix(times(sum, 1.0 / (many + 1) as f32), top, 0.45), 1.1), 1.2)
    });
    let sway = 1.0 + 0.03 * m.e() * (0.5 - 0.5 * (m.turns(0.25) * TAU).cos());
    moved(&run, sway, 0.0, (0.0, 0.0))
}

fn trails(f: &Frame, m: &Moment) -> Frame {
    let keep = 0.72 + 0.13 * m.e();
    let old: Vec<Arc<Frame>> = (1..=6).map(|n| (m.back)(n * 2)).collect();
    f.each(|x, y, c| {
        let i = y * f.w + x;
        old.iter().enumerate().fold(c, |c, (n, o)| {
            let p = times(part(o.px[i]), keep.powi(n as i32 + 1));
            std::array::from_fn(|k| c[k].max(p[k]))
        })
    })
}

fn frozen_edges(f: &Frame, m: &Moment) -> Frame {
    // Only the middle moves. The rest is the first picture.
    let first = (m.back)(usize::MAX);
    let size = 1.15 - 0.4 * m.e();
    f.each(|x, y, c| mix(c, part(first.px[y * f.w + x]), smooth(size * 0.75, size * 1.15, corner(f, x, y))))
}

fn fisheye(f: &Frame, m: &Moment) -> Frame {
    let (cx, cy) = (f.w as f32 / 2.0, f.h as f32 / 2.0);
    let r = cx.min(cy) * 1.12;
    let k = 0.55 * m.e().min(1.7);
    f.each(|x, y, _| {
        let (dx, dy) = ((x as f32 - cx) / r, (y as f32 - cy) / r);
        let d = dx.hypot(dy);
        let bend = (1.0 - k) + k * d * d;
        let dark = 1.0 - 0.92 * smooth(0.93, 1.03, d) * m.m();
        times(f.at(cx + dx * r * bend, cy + dy * r * bend), dark)
    })
}

fn kaleidoscope(f: &Frame, m: &Moment) -> Frame {
    let (cx, cy) = (f.w as f32 / 2.0, f.h as f32 / 2.0);
    let slice = PI / (3.0 + (3.0 * m.e()).round());
    let turn = m.turns(0.08) * TAU;
    f.warp(|x, y| {
        let (dx, dy) = (x - cx, y - cy);
        let a = (dy.atan2(dx) + turn).rem_euclid(2.0 * slice);
        let a = if a > slice { 2.0 * slice - a } else { a } - slice / 2.0 + turn;
        let r = dx.hypot(dy);
        // A place outside the picture comes back inside.
        let fold = |v: f32, size: f32| {
            let v = v.rem_euclid(2.0 * size);
            if v > size { 2.0 * size - v } else { v }
        };
        (fold(cx + r * a.cos(), f.w as f32 - 1.0), fold(cy + r * a.sin(), f.h as f32 - 1.0))
    })
}

fn mirror(f: &Frame, _: &Moment) -> Frame {
    let w = f.w as f32;
    f.warp(|x, y| (if x < w / 2.0 { x } else { w - 1.0 - x }, y))
}

fn four_colors(f: &Frame, m: &Moment) -> Frame {
    let small = f.resized(f.w.div_ceil(2), f.h.div_ceil(2));
    const SETS: [[u32; 3]; 4] = [[0x2B0A3D, 0xFF3D7F, 0xFFE8A3], [0x06283D, 0x1FB5C9, 0xF3FFE3], [0x1D1B4C, 0x6D5BFF, 0xFFD1F0], [0x2B1600, 0xFF8A1F, 0xFFF4C2]];
    f.each(|x, y, _| {
        let c = part(small.px[(y % small.h) * small.w + x % small.w]);
        let set = SETS[(y / small.h) * 2 + x / small.w].map(hex);
        mix(c, ramp(&set, contrast([luma(c); 3], 1.0 + 0.3 * m.e())[0]), m.m())
    })
}

fn tilted_card(f: &Frame, m: &Moment) -> Frame {
    let (w, h) = (f.w as f32, f.h as f32);
    let behind = f.blur(18.0 * f.unit());
    // The picture lies on a table and the camera looks at it from a corner.
    let lift = 0.02 * h * m.wave(0.3);
    let k = 1.0 - 0.18 * m.e().min(1.5);
    let size = 0.92 / (1.0 + 0.35 * m.e().min(1.5));
    let deep = 0.06 * w.min(h);
    let place = |x: f32, y: f32| {
        let (dx, dy) = ((x - w / 2.0) / size, (y - h / 2.0 + lift) / size / k);
        let turn = 0.32 * m.e().min(1.5);
        let (s, c) = turn.sin_cos();
        ((dx * c + dy * s) + w / 2.0, (-dx * s + dy * c) + h / 2.0)
    };
    let inside = |(x, y): (f32, f32)| x >= 0.0 && y >= 0.0 && x < w && y < h;
    f.each(|x, y, _| {
        let (x, y) = (x as f32, y as f32);
        let top = place(x, y);
        if inside(top) {
            return f.at(top.0, top.1);
        }
        // The side of the card is the edge of the picture, only darker.
        for i in 1..=12 {
            let p = place(x, y - deep * i as f32 / 12.0);
            if inside(p) {
                return times(f.at(p.0, p.1), if p.0 > w * 0.985 { 0.38 } else { 0.55 });
            }
        }
        let shade = place(x - deep * 0.6, y - deep * 2.0);
        times(behind.at(x, y), if inside(shade) { 0.28 } else { 0.5 })
    })
}

fn round_corners(f: &Frame, m: &Moment) -> Frame {
    let (w, h) = (f.w as f32, f.h as f32);
    let r = w.min(h) * 0.5 * m.strength;
    let mut out = f.clone();
    for (i, p) in out.px.iter_mut().enumerate() {
        let (x, y) = ((i % f.w) as f32 + 0.5, (i / f.w) as f32 + 0.5);
        let (dx, dy) = ((r - x).max(x - (w - r)).max(0.0), (r - y).max(y - (h - r)).max(0.0));
        p[3] = (p[3] as f32 * (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0)) as u8;
    }
    out
}

fn letters(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let ch = (u * (6.0 + 4.0 * m.e())).max(5.0) as usize;
    let cw = (ch * 11 / 20).max(3);
    let g = (m.letters)(" .:-=+*#%@", cw, ch);
    let (cols, rows) = (f.w.div_ceil(cw), f.h.div_ceil(ch));
    let small = f.resized(cols, rows);
    f.each(|x, y, _| {
        let c = part(small.px[(y / ch) * cols + x / cw]);
        let l = luma(c).powf(0.8);
        let cover = g.cover((l * (g.chars.len() - 1) as f32).round() as usize, x % cw, y % ch);
        add(times(c, 0.1), times(saturate(c, 1.3).map(|v| (v * 1.35 + 0.06).max(0.0)), cover))
    })
}

fn emboss(f: &Frame, m: &Moment) -> Frame {
    let slopes = f.blur(0.6 * f.unit()).slopes(f.unit());
    f.each(|x, y, c| {
        let (a, b) = slopes[y * f.w + x];
        let l = 0.5 + (a + b) * 0.32 * m.e();
        mix(c, mix([l; 3], times(c, l * 2.0), 0.25), m.m())
    })
}

fn watercolor(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let (a, b) = (3.0 * u, 0.045 / u);
    // The paint runs a little over the lines.
    let wet = f.warp(|x, y| (x + (noise(x * b, y * b, 61) - 0.5) * 2.0 * a * m.e(), y + (noise(x * b, y * b, 62) - 0.5) * 2.0 * a * m.e()));
    let flat = wet.brushed((3.2 + 1.8 * m.e()) * u);
    let edges = flat.edges(u);
    f.each(|x, y, c| {
        let i = y * f.w + x;
        let p = part(flat.px[i]);
        let pool = clouds(x as f32 * 0.02 / u, y as f32 * 0.02 / u, 63);
        let light = mix(p, [0.985, 0.975, 0.95], 0.16 + 0.3 * pool * luma(p));
        let new = times(saturate(light, 1.2), (1.0 - 0.45 * edges[i].min(1.0)) * sheet(x, y, u, 0.7));
        mix(c, new, m.m())
    })
}

fn paper(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let fold = |v: f32, at: f32| (1.0 - ((v - at) / (1.6 * u)).abs()).max(0.0) * if v < at { -0.16 } else { 0.12 };
    f.each(|x, y, c| {
        let (px, py) = (x as f32, y as f32);
        let creases = fold(px, f.w as f32 / 3.0) + fold(px, f.w as f32 / 1.5) + fold(py, f.h as f32 / 2.0);
        let printed = mix(add(times(saturate(c, 0.78), 0.86), [0.1, 0.09, 0.06]), [0.9, 0.85, 0.74], 0.12);
        mix(c, times(printed, sheet(x, y, u, 1.2 * m.e()) + creases * m.e()), m.m())
    })
}

fn chalk(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let edges = f.blur(1.2 * u).edges(1.4 * u);
    let n = m.beat(8.0);
    f.each(|x, y, c| {
        let (px, py) = (x as f32 / u, y as f32 / u);
        let board = times([0.12, 0.17, 0.155], 0.8 + 0.5 * clouds(px * 0.012, py * 0.03, 71));
        let rough = hash(px as i32, py as i32, n) * 0.55 + noise(px * 0.8, py * 0.8, 72) * 0.45;
        let line = smooth(0.1, 0.42, edges[y * f.w + x] * (0.6 + 0.6 * m.e())) * smooth(0.18, 0.5, rough + 0.12);
        let fill = smooth(0.45, 1.0, luma(c)) * smooth(0.5, 0.9, noise((px + py) * 0.45, (px - py) * 0.06, 73) * 0.6 + rough * 0.4) * 0.5;
        mix(c, mix(board, mix([0.95, 0.94, 0.9], saturate(c, 1.6), 0.25), (line + fill).min(1.0)), m.m())
    })
}

fn linocut(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let soft = f.blur(1.4 * u);
    let slopes = f.blur(5.0 * u).slopes(2.0 * u);
    f.each(|x, y, c| {
        let i = y * f.w + x;
        let (px, py) = (x as f32 / u, y as f32 / u);
        // The knife follows the shapes.
        let (a, b) = slopes[i];
        let turn = if a.hypot(b) > 0.05 { b.atan2(a) } else { 0.8 };
        let cut = ((px * turn.cos() + py * turn.sin()) * 1.35 + noise(px * 0.1, py * 0.1, 81) * 5.0).sin() * 0.5 + 0.5;
        let l = contrast([luma(part(soft.px[i])); 3], 1.0 + 0.3 * m.e())[0];
        let ink = smooth(-0.06, 0.06, 0.24 + 0.52 * cut - l);
        let worn = 1.0 - 0.35 * smooth(0.62, 0.8, noise(px * 1.1, py * 1.1, 82));
        mix(c, mix([0.94, 0.9, 0.81], [0.09, 0.075, 0.08], ink * worn), m.m())
    })
}

fn crosshatch(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let soft = f.blur(u);
    let edges = soft.edges(u);
    let step = 4.2 - 0.8 * m.e();
    f.each(|x, y, c| {
        let i = y * f.w + x;
        let (px, py) = (x as f32 / u, y as f32 / u);
        let l = luma(part(soft.px[i]));
        let wobble = noise(px * 0.08, py * 0.08, 91) * 2.0;
        let mut ink: f32 = smooth(0.2, 0.55, edges[i]);
        for (k, (a, b)) in [(1.0, 1.0), (1.0, -1.0), (0.05, 1.0), (1.0, 0.05)].into_iter().enumerate() {
            let near = ((px * a + py * b + wobble).rem_euclid(step * 1.4) / (step * 1.4) - 0.5).abs() * step;
            let wide = ((0.8 - 0.2 * k as f32 - l) * 3.0).clamp(0.0, 1.0);
            ink = ink.max(smooth(0.9, 0.35, near / wide.max(0.01)) * wide.min(0.9));
        }
        mix(c, times(mix([0.965, 0.95, 0.91], [0.1, 0.1, 0.16], ink), sheet(x, y, u, 0.3)), m.m())
    })
}

fn purple_ink(f: &Frame, m: &Moment) -> Frame {
    let (u, n) = (f.unit(), m.beat(6.0));
    let (dx, dy) = ((hash(n, 1, 5) - 0.5) * 1.6 * u * m.e(), (hash(n, 2, 5) - 0.5) * 1.6 * u * m.e());
    f.each(|x, y, c| {
        let (px, py) = (x as f32 / u, y as f32 / u);
        let l = luma(f.at(x as f32 + dx, y as f32 + dy));
        let rough = hash(px as i32, py as i32, 6) * 0.35 + clouds(px * 0.09, py * 0.09, 7) * 0.5;
        let ink = smooth(0.12, 0.55, (1.0 - l) - rough * 0.62 + 0.08) * (0.78 + 0.22 * clouds(px * 0.02, py * 0.02, 8));
        mix(c, times(mix([0.95, 0.93, 0.87], [0.36, 0.16, 0.6], ink), sheet(x, y, u, 0.4)), m.m())
    })
}

fn newsprint(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let size = (2.6 + 1.5 * m.e()) * u;
    // The four inks: their angle, how far they miss their place, and what they take from white paper.
    let inks = [(0.26, (1.2, 0.4), [0.95, 0.35, 0.08]), (1.31, (-0.9, 0.9), [0.1, 0.9, 0.4]), (0.0, (0.3, -1.1), [0.02, 0.08, 0.9]), (0.79, (0.0, 0.0), [0.85, 0.85, 0.82])];
    f.each(|x, y, c| {
        let mut out = times([0.95, 0.925, 0.86], sheet(x, y, u, 0.4));
        for (i, (turn, (mx, my), take)) in inks.into_iter().enumerate() {
            let (s, k) = f32::sin_cos(turn);
            let (px, py) = (x as f32 + mx * u * m.e(), y as f32 + my * u * m.e());
            let (a, b) = ((px * k + py * s) / size, (py * k - px * s) / size);
            let (ca, cb) = (a.floor() + 0.5, b.floor() + 0.5);
            let p = f.at((ca * k - cb * s) * size, (ca * s + cb * k) * size);
            let black = (1.0 - p[0].max(p[1]).max(p[2])) * 0.85;
            let much = if i == 3 { black } else { (1.0 - p[i] - black).max(0.0) };
            let r = (much / PI).sqrt() * 1.12;
            let ink = smooth(r + 0.09, r - 0.09, (a - ca).hypot(b - cb)) * (much > 0.02) as i32 as f32;
            out = std::array::from_fn(|n| out[n] * (1.0 - take[n] * ink));
        }
        mix(c, out, m.m())
    })
}

fn ink_wash(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let k = 0.03 / u;
    let wet = f.warp(|x, y| (x + (noise(x * k, y * k, 64) - 0.5) * 9.0 * u, y + (noise(x * k, y * k, 65) - 0.5) * 9.0 * u));
    let flat = wet.brushed((3.0 + 2.5 * m.e()) * u);
    let edges = f.blur(1.5 * u).edges(1.5 * u);
    f.each(|x, y, c| {
        let i = y * f.w + x;
        let l = luma(part(flat.px[i]));
        let water = clouds(x as f32 * 0.016 / u, y as f32 * 0.016 / u, 66);
        let ink = (smooth(0.78, 0.08, l) * (0.62 + 0.5 * water) + smooth(0.3, 0.9, edges[i]) * 0.55).min(1.0);
        mix(c, times(mix([0.955, 0.94, 0.9], [0.1, 0.105, 0.125], ink), sheet(x, y, u, 0.6)), m.m())
    })
}

fn melting(f: &Frame, m: &Moment) -> Frame {
    // Each column sorts its pixels by light, in pieces that start at bright places.
    let edge = 0.62 - 0.22 * m.e() + 0.07 * m.wave(0.4);
    let most = (f.h as f32 * (0.15 + 0.4 * m.e())) as usize;
    let light = |p: &[u8; 4]| p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114;
    f.columns(|x, col| {
        let edge = ((edge + (hash(x as i32, 1, 3) - 0.5) * 0.12) * 255_000.0) as u32;
        let mut y = 0;
        while y < col.len() {
            if light(&col[y]) < edge {
                y += 1;
                continue;
            }
            let most = (most as f32 * (0.4 + 0.6 * hash(x as i32, y as i32 / 40, 4))) as usize + 2;
            let end = (y..col.len()).take(most).find(|i| light(&col[*i]) < edge * 7 / 10).unwrap_or((y + most).min(col.len()));
            col[y..end].sort_unstable_by_key(|p| std::cmp::Reverse(light(p)));
            y = end;
        }
    })
}

fn color_shake(f: &Frame, m: &Moment) -> Frame {
    let n = m.beat(14.0);
    let far = 9.0 * f.unit() * m.e();
    let off = |k: i32| ((hash(n, k, 21) - 0.5) * far, (hash(n, k, 22) - 0.5) * far);
    let (r, g, b) = (off(1), off(2), off(3));
    f.each(|x, y, _| {
        let at = |(dx, dy): (f32, f32), i: usize| f.at(x as f32 + dx, y as f32 + dy)[i];
        [at(r, 0), at((g.0 * 0.25, g.1 * 0.25), 1), at(b, 2)]
    })
}

/// Moves red outward and blue inward from the middle.
pub fn split(f: &Frame, far: f32) -> Frame {
    let (cx, cy) = (f.w as f32 / 2.0, f.h as f32 / 2.0);
    f.each(|x, y, c| {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let at = |k: f32| f.at(cx + dx * k, cy + dy * k);
        [at(1.0 - far)[0], c[1], at(1.0 + far)[2]]
    })
}

fn color_split(f: &Frame, m: &Moment) -> Frame {
    split(f, 0.018 * m.e() * (1.0 + 0.35 * m.wave(0.5)))
}

fn broken_blocks(f: &Frame, m: &Moment) -> Frame {
    let size = (16.0 * f.unit()).max(4.0);
    let n = m.beat(6.0);
    let old = (m.back)(5);
    let small = f.resized((f.w as f32 / size * 4.0).ceil() as usize, (f.h as f32 / size * 4.0).ceil() as usize);
    f.each(|x, y, c| {
        let (bx, by) = ((x as f32 / size) as i32, (y as f32 / size) as i32);
        let broken = hash(bx, by, n) * 0.6 + noise(bx as f32 * 0.35, by as f32 * 0.5, n / 2) * 0.55;
        let edge = 0.78 - 0.17 * m.e();
        if broken < edge {
            return c;
        }
        let r = |k: i32| hash(bx + k, by, n);
        let steps = 6.0;
        match (r(7) * 4.0) as i32 {
            // The block shows an older place, only a few colors, or one flat color.
            0 | 1 => part(old.get(x as i32 + ((r(1) - 0.5) * 6.0 * size) as i32, y as i32 + ((r(2) - 0.5) * 2.0 * size) as i32)),
            2 => small.get((x as f32 / size * 4.0) as i32, (y as f32 / size * 4.0) as i32).map(|v| (v as f32 / 255.0 * steps).round() / steps)[..3].try_into().unwrap_or(c),
            _ => {
                let flat = f.at((bx as f32 + 0.5) * size, (by as f32 + 0.5) * size);
                [flat[0] * 0.6, flat[1].max(0.35 * r(3)), flat[2] * (0.7 + r(4))]
            }
        }
    })
}

fn shuffled_blocks(f: &Frame, m: &Moment) -> Frame {
    let size = (22.0 * f.unit()).max(4.0);
    let n = m.beat(5.0);
    f.each(|x, y, c| {
        let (bx, by) = ((x as f32 / size) as i32, (y as f32 / size) as i32);
        if hash(bx, by, n + 31) > 0.3 * m.e() {
            return c;
        }
        let jump = |k: i32| ((hash(bx, by, n + k) - 0.5) * 9.0).round() * size;
        let (sx, sy) = (x as f32 + jump(32), y as f32 + jump(33));
        part(f.get(sx.rem_euclid(f.w as f32) as i32, sy.rem_euclid(f.h as f32) as i32))
    })
}

fn stutter(f: &Frame, m: &Moment) -> Frame {
    // Holds a picture for some time: about 5 pictures per second at the usual strength.
    let hold = (m.fps / (9.0 - 4.0 * m.e()).max(1.5)).round().max(1.0) as usize;
    match m.n % hold {
        0 => f.clone(),
        late => (*(m.back)(late.min(BACK))).clone(),
    }
}

fn strobe(f: &Frame, m: &Moment) -> Frame {
    let on = m.turns(3.0).fract() < 0.5;
    f.each(|_, _, c| if on { screen(contrast(c, 1.0 + 0.4 * m.e()), [0.12 * m.e(); 3]) } else { times(c, 1.0 - 0.45 * m.e().min(2.0)) })
}

fn broken_glass(f: &Frame, m: &Moment) -> Frame {
    let u = f.unit();
    let (hx, hy) = (f.w as f32 * 0.56, f.h as f32 * 0.44);
    // The cracks run away from one point, so the pieces are small there.
    let long = f.w.max(f.h) as f32;
    f.each(|x, y, _| {
        let (dx, dy) = (x as f32 - hx, y as f32 - hy);
        let (a, r) = ((dy.atan2(dx) / TAU + 0.5) * 11.0, ((dx.hypot(dy) / long) * 9.0 + 0.05).powf(0.62) * 2.6);
        let (mut near, mut second, mut own) = (f32::MAX, f32::MAX, (0, 0));
        for ia in -1..=1 {
            for ir in -1..=1 {
                let (ca, cr) = (a.floor() as i32 + ia, r.floor() as i32 + ir);
                let wrap = ca.rem_euclid(11);
                let (pa, pr) = (ca as f32 + hash(wrap, cr, 1), cr as f32 + hash(wrap, cr, 2));
                let d = (a - pa).hypot(r - pr);
                if d < near {
                    (near, second, own) = (d, near, (wrap, cr));
                } else if d < second {
                    second = d;
                }
            }
        }
        let k = |s: i32| hash(own.0, own.1, s) - 0.5;
        let far = 30.0 * u * m.e();
        let c = f.at(x as f32 + k(3) * far, y as f32 + k(4) * far);
        let crack = smooth(0.07, 0.0, second - near) * m.m();
        let shine = 1.0 + k(5) * 0.35 * m.e();
        mix(times(c, shine), if k(6) > 0.0 { [0.92, 0.97, 1.0] } else { [0.1, 0.12, 0.15] }, crack * 0.75)
    })
}

fn late_slices(f: &Frame, m: &Moment) -> Frame {
    // Each strip shows an earlier moment than the one before.
    const SLICES: usize = 10;
    let step = 0.6 + 1.2 * m.e();
    let old: Vec<Arc<Frame>> = (0..SLICES).map(|i| (m.back)(((i as f32 * step) as usize).min(BACK))).collect();
    f.each(|x, y, _| {
        let i = x * SLICES / f.w;
        let edge = (x * SLICES % f.w) < SLICES * f.unit().max(1.0) as usize && i > 0;
        // A picture that does not move gets steps of its own.
        let sy = y as f32 + ((i as f32 * 0.7 + m.turns(0.4) * TAU).sin()) * 5.0 * f.unit() * m.e();
        times(old[i].at(x as f32, sy), if edge { 0.6 } else { 1.0 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(n: usize) -> Frame {
        let mut f = Frame::new(97, 61, [0, 0, 0, 255]);
        for (i, p) in f.px.iter_mut().enumerate() {
            let (x, y) = (i % 97, i / 97);
            *p = [(x * 2 + n * 9) as u8, (y * 4) as u8, ((x / 8 + y / 8) % 2 * 200) as u8, 255];
        }
        f
    }

    #[test]
    fn every_effect_works_at_every_moment() {
        let letters = |t: &str, w: usize, h: usize| {
            let chars: Vec<char> = t.chars().collect();
            Arc::new(Glyphs { w, h, cover: (0..chars.len() * w * h).map(|i| (i % 251) as u8).collect(), chars })
        };
        for (i, e) in EFFECTS.iter().enumerate() {
            let mut changes = 0;
            for strength in [0.1, 0.5, 1.0] {
                for n in [0usize, 7, 23] {
                    let back = |k: usize| {
                        let (most, first) = needs(i);
                        assert!(k <= most || first && k == usize::MAX, "{} looks {k} back", e.name);
                        Arc::new(picture(n.saturating_sub(k)))
                    };
                    let m = Moment { t: n as f32 / 12.0, long: 2.0, n, fps: 12.0, strength, back: &back, letters: &letters };
                    let (from, to) = (picture(n), apply(i, &picture(n), &m));
                    assert_eq!((to.w, to.h, to.px.len()), (97, 61, 97 * 61), "{}", e.name);
                    changes += (to != from) as usize;
                }
            }
            assert!((changes > 2) == (i > 0), "{} changes {changes} pictures", e.name);
            assert!(EFFECTS.iter().filter(|o| o.name == e.name).count() == 1);
        }
        for i in 0..FILTERS.len() {
            assert!((filter(i, &picture(1), 1.0) == picture(1)) == (i == 0));
        }
    }
}
