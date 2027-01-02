//! ASCII Maker: turns a picture into letters, dots, tiles, bricks or particles.

use crate::effects::{bulge, split};
use crate::frame::*;
use rayon::prelude::*;
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    Classic,
    Detailed,
    Shades,
    Tiles,
    Sparse,
    Binary,
    Braille,
    Dots,
    Dither,
    Bricks,
    Particles,
    Film,
    Drift,
    Custom,
}

impl Style {
    pub const ALL: [Style; 14] = [
        Style::Classic,
        Style::Detailed,
        Style::Shades,
        Style::Tiles,
        Style::Sparse,
        Style::Binary,
        Style::Braille,
        Style::Dots,
        Style::Dither,
        Style::Bricks,
        Style::Particles,
        Style::Film,
        Style::Drift,
        Style::Custom,
    ];

    pub fn name(self) -> &'static str {
        ["Classic", "Detailed", "Shades", "Letter tiles", "Sparse", "Binary", "Braille", "Dots", "Dither", "Bricks", "Particles", "Film", "Drift", "Custom"][self as usize]
    }

    /// Letters from a font, in cells that are higher than wide.
    pub fn typed(self) -> bool {
        matches!(self, Style::Classic | Style::Detailed | Style::Sparse | Style::Binary | Style::Custom)
    }

    /// Shapes with a gap, a soft edge and round corners.
    pub fn shaped(self) -> bool {
        matches!(self, Style::Tiles | Style::Dots | Style::Dither | Style::Bricks | Style::Braille)
    }

    /// The picture is cut into cells. The others work with points or with the whole picture.
    pub fn cells(self) -> bool {
        !matches!(self, Style::Particles | Style::Film | Style::Drift)
    }

    /// The result can be saved as text.
    pub fn text(self) -> bool {
        self.typed() || matches!(self, Style::Shades | Style::Tiles | Style::Braille)
    }
}

/// The letters of a style, from few ink to much.
fn chars(look: &Look) -> &str {
    match look.style {
        Style::Classic => " .:-=+*#%@",
        Style::Detailed => " .'`^\",:;Il!i><~+_-?][}{1)(|/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$",
        Style::Sparse => "  .:+#",
        Style::Binary => " 01",
        Style::Shades => " \u{2591}\u{2592}\u{2593}\u{2588}",
        Style::Tiles => "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        _ if look.chars.is_empty() => " .:-=+*#%@",
        _ => &look.chars,
    }
}

/// Every option. Percentages go from 0 to 100.
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub style: Style,
    /// The letters of `Style::Custom`, from few ink to much.
    pub chars: String,
    /// 0 and 1 are regular patterns of 4 and 8 pixels, 2 is noise.
    pub pattern: i32,
    pub columns: i32,
    /// The width of a letter as a part of its height.
    pub spacing: i32,
    pub gap: i32,
    pub soft: i32,
    pub round: i32,

    pub amount: i32,
    pub flow: i32,
    pub splash: i32,
    pub gather: i32,
    pub depth: i32,
    pub melt: bool,

    pub film_grain: i32,
    pub film_glow: i32,
    pub film_blur: i32,
    pub film_fringe: i32,
    pub film_warmth: i32,

    pub drift: i32,
    pub distance: i32,
    /// In degrees.
    pub direction: i32,
    pub shimmer: i32,
    pub pixel: i32,

    /// The letters on tiles: 0 picks black or white, 1 is white, 2 is black.
    pub letter: i32,
    /// How many tiles have the color of the picture. The others are gray.
    pub colored: i32,
    /// How far the letter is from the color of its tile.
    pub opposite: i32,

    pub keep: bool,
    pub visible: i32,
    pub opacity: i32,
    pub fade: i32,
    /// 0 covers, then overlay, soft light, screen and multiply.
    pub blend: i32,

    pub bright: i32,
    pub contrast: i32,
    /// In hundredths.
    pub gamma: i32,
    pub shadows: i32,
    pub rough: i32,
    pub levels: bool,
    pub invert: bool,

    /// 0 is one color, 1 the colors of the picture, 2 a palette.
    pub color: i32,
    pub ink: u32,
    pub palette: i32,
    pub boost: i32,
    /// `None` is clear.
    pub back: Option<u32>,

    pub trace: bool,
    pub trace_strength: i32,
    pub trace_smooth: i32,

    pub animate: bool,
    pub bloom: i32,
    pub lines: i32,
    pub curve: i32,
    pub fringe: i32,
    pub vignette: i32,
    pub grain: i32,
    pub flicker: i32,
    pub twinkle: i32,
}

pub const PALETTES: [(&str, &[u32]); 8] = [
    ("Morphite", &[0x2A1B5E, 0x7C5CFF, 0xC4B5FD, 0xF4F4F7]),
    ("Console", &[0x052E12, 0x16A34A, 0x4ADE80, 0xDCFCE7]),
    ("Amber", &[0x3B1A02, 0xC2620A, 0xFFB020, 0xFFF1C9]),
    ("Glacier", &[0x0B2545, 0x1F7A9E, 0x7FD4E8, 0xF0FBFF]),
    ("Dusk", &[0x231942, 0x9D3C72, 0xF7845B, 0xFFE3B3]),
    ("Electric", &[0x240046, 0x3A0CF5, 0xF72585, 0x4CF0F8]),
    ("Forest", &[0x10241B, 0x2F6B4F, 0xA3B86C, 0xF3F0D7]),
    ("Mono", &[0x2A2A2E, 0x8A8A93, 0xD4D4DA, 0xFFFFFF]),
];

/// A picture in time.
#[derive(Clone, Copy)]
pub struct Now {
    pub t: f32,
    /// The seconds of the whole animation.
    pub long: f32,
}

impl Now {
    /// The parts of a turn since the start. The end of the animation is a whole number of turns.
    fn turns(&self, rate: f32) -> f32 {
        (rate * self.long).round().max(1.0) * self.t / self.long.max(0.01)
    }

    fn beat(&self, look: &Look, rate: f32) -> i32 {
        if look.animate { (self.t * rate) as i32 } else { 0 }
    }
}

struct Cell {
    /// The color of the letter or shape, and what it lets through.
    ink: Rgb,
    a: f32,
    /// The color of a tile below its letter.
    tile: Rgb,
    /// How much ink the cell gets, from 0 to 1.
    much: f32,
    glyph: usize,
}

/// The columns and rows of the result.
pub fn grid(look: &Look, (w, h): (usize, usize)) -> (usize, usize) {
    let cols = (look.columns.max(4) as usize).min(w.max(4) / 2).max(2);
    let cw = w as f32 / cols as f32;
    let ch = match look.style {
        s if s.typed() => cw / (look.spacing.clamp(30, 100) as f32 / 100.0),
        Style::Shades | Style::Braille => cw * 2.0,
        _ => cw,
    };
    (cols, ((h as f32 / ch).round() as usize).max(1))
}

const BAYER: [u8; 64] = [
    0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19,
    59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
];

/// How much light a place needs to turn on.
fn threshold(look: &Look, x: usize, y: usize, beat: i32) -> f32 {
    match look.pattern {
        // The order of the small pattern is the first quarter of the large one.
        0 => (BAYER[(y & 3) * 8 + (x & 3)] as f32 / 4.0 + 0.5) / 16.0,
        1 => (BAYER[(y & 7) * 8 + (x & 7)] as f32 + 0.5) / 64.0,
        _ => 0.03 + 0.94 * hash(x as i32, y as i32, beat),
    }
}

/// The light of every cell after the tone options.
fn tones(look: &Look, cells: &Frame, beat: i32) -> Vec<f32> {
    let mut light = cells.light();
    if look.levels {
        let mut sorted: Vec<f32> = light.iter().step_by((light.len() / 20_000).max(1)).copied().collect();
        sorted.sort_unstable_by(f32::total_cmp);
        let at = |k: f32| sorted[((sorted.len() - 1) as f32 * k) as usize];
        let (low, high) = (at(0.01), at(0.99));
        // A flat picture must not turn into noise.
        let k = 1.0 / (high - low).max(0.25);
        light.iter_mut().for_each(|l| *l = ((*l - low) * k).clamp(0.0, 1.0));
    }
    let (b, c) = (look.bright as f32 / 100.0, (1.0 + look.contrast as f32 / 100.0).max(0.0));
    let c = if c > 1.0 { 1.0 + (c - 1.0) * 2.0 } else { c };
    let gamma = 100.0 / look.gamma.max(10) as f32;
    let rough = look.rough as f32 / 100.0 * 0.5;
    let w = cells.w;
    for (i, l) in light.iter_mut().enumerate() {
        let v = ((*l + b * 0.6 - 0.5) * c + 0.5).clamp(0.0, 1.0).powf(gamma);
        *l = (v + (hash((i % w) as i32, (i / w) as i32, 900 + beat) - 0.5) * rough).clamp(0.0, 1.0);
    }
    light
}

fn color_of(look: &Look, own: Rgb, l: f32) -> Rgb {
    let c = match look.color {
        0 => return hex(look.ink),
        // Dark letters in the color of the picture would be hard to see, so they get a little more light.
        1 => times(own, 1.0 + 0.25 * (1.0 - l)),
        _ => {
            let stops: Vec<Rgb> = PALETTES[look.palette.clamp(0, PALETTES.len() as i32 - 1) as usize].1.iter().map(|c| hex(*c)).collect();
            ramp(&stops, l)
        }
    };
    saturate(c, 1.0 + look.boost as f32 / 100.0 * if look.boost > 0 { 1.6 } else { 1.0 }).map(|v| v.clamp(0.0, 1.0))
}

fn blend(mode: i32, under: Rgb, ink: Rgb) -> Rgb {
    std::array::from_fn(|i| {
        let (a, b) = (under[i], ink[i]);
        match mode {
            1 if a < 0.5 => 2.0 * a * b,
            1 => 1.0 - 2.0 * (1.0 - a) * (1.0 - b),
            2 if b < 0.5 => a - (1.0 - 2.0 * b) * a * (1.0 - a),
            2 => a + (2.0 * b - 1.0) * (a.sqrt() - a),
            3 => 1.0 - (1.0 - a) * (1.0 - b),
            4 => a * b,
            _ => b,
        }
    })
}

/// The ground on which the letters stand: a color, nothing, or the picture itself.
fn ground(look: &Look, src: &Frame, (w, h): (usize, usize)) -> Frame {
    let back = look.back.map(hex);
    if !look.keep {
        return Frame::new(w, h, back.map_or([0; 4], |b| solid(b, 255)));
    }
    let (k, back) = (look.visible as f32 / 100.0, back.unwrap_or_default());
    src.resized(w, h).each(|_, _, c| mix(back, c, k))
}

/// True if the ink has to be darker than the ground, as on paper.
fn dark_ink(look: &Look) -> bool {
    !look.keep && look.back.is_some_and(|b| luma(hex(b)) > 0.55)
}

/// The cells with their light, colors and letters.
fn cells(look: &Look, src: &Frame, (cols, rows): (usize, usize), now: Now) -> Vec<Cell> {
    let small = src.resized(cols, rows);
    // Moving noise changes some times per second, and not with every picture.
    let light = tones(look, &small, now.beat(look, 8.0));
    let count = chars(look).chars().count();
    let paper = dark_ink(look);
    let edges = if look.trace && look.style.cells() {
        // Edges need more detail than one value for each cell.
        let soft = src.resized(cols * 2, rows * 2).blur(look.trace_smooth as f32 / 100.0 * 2.5);
        soft.slopes(1.0)
    } else {
        vec![]
    };
    let hide = look.shadows as f32 / 100.0;
    (0..cols * rows)
        .into_par_iter()
        .with_min_len(512)
        .map(|i| {
            let (x, y) = (i % cols, i / cols);
            let (own, l) = (part(small.px[i]), light[i]);
            let clear = small.px[i][3] < 100;
            let mut much = if paper != look.invert { 1.0 - l } else { l };
            if much < hide || clear {
                much = 0.0;
            } else if matches!(look.style, Style::Tiles | Style::Bricks) {
                // The darkest and the lightest tiles stay too.
                much = much.max(0.001);
            }
            let beat = now.beat(look, 6.0);
            let mut glyph = match look.style {
                Style::Tiles => (l * (count - 1) as f32 + hash(x as i32, y as i32, 5) * 3.0) as usize % count,
                Style::Binary if much > 0.0 => 1 + (hash(x as i32, y as i32, 6 + beat) > 0.5) as usize,
                Style::Binary => 0,
                _ => (much * (count - 1) as f32).round() as usize,
            };
            if look.style == Style::Custom && much == 0.0 && hide > 0.0 {
                glyph = usize::MAX;
            }
            let mut ink = color_of(look, own, l);
            let mut a = 1.0;
            if paper && look.color > 0 {
                // Light colors would not show on paper.
                ink = times(ink, 1.0 - 0.45 * l);
            }
            if look.style == Style::Binary {
                a = (much * 1.3 + 0.12).min(1.0) * (much > 0.0) as i32 as f32;
            }
            if !edges.is_empty() {
                let (mut dx, mut dy) = (0.0, 0.0);
                for (ox, oy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (a, b) = edges[(y * 2 + oy) * cols * 2 + x * 2 + ox];
                    (dx, dy) = (dx + a, dy + b);
                }
                let strong = dx.hypot(dy) / 4.0;
                if strong > 1.35 - look.trace_strength as f32 / 100.0 * 1.25 && !clear {
                    much = much.max(0.85);
                    a = 1.0;
                    if look.style.typed() {
                        // The line runs along the edge, so at a right angle to the slope.
                        let turn = (dy.atan2(dx) / TAU * 8.0).round().rem_euclid(4.0) as usize;
                        glyph = count + [1, 2, 0, 3][turn];
                    }
                }
            }
            let mut tile = ink;
            if look.style == Style::Tiles {
                let gray = hash(x as i32, y as i32, 8) * 100.0 >= look.colored as f32;
                if gray {
                    tile = [luma(tile); 3];
                }
                let best = match look.letter {
                    1 => [1.0; 3],
                    2 => [0.04; 3],
                    _ if luma(tile) > 0.5 => [0.04; 3],
                    _ => [1.0; 3],
                };
                ink = mix(tile, best, 0.12 + 0.88 * look.opposite as f32 / 100.0);
            }
            a *= look.opacity as f32 / 100.0 * lerp(1.0, l, look.fade as f32 / 100.0);
            if look.twinkle > 0 {
                let own = hash(x as i32, y as i32, 11);
                let wave = if look.animate { ((now.turns(0.5 + 0.9 * hash(x as i32, y as i32, 12)) + own) * TAU).sin() * 0.5 + 0.5 } else { own };
                a *= 1.0 - look.twinkle as f32 / 100.0 * 0.9 * wave;
            }
            Cell { ink, a, tile, much, glyph }
        })
        .collect()
}

/// How much of a pixel a square with round corners covers. Its middle is at 0, and `r` is half its side.
fn block(x: f32, y: f32, (rx, ry): (f32, f32), round: f32, soft: f32) -> f32 {
    let corner = rx.min(ry) * round;
    let (dx, dy) = ((x.abs() - rx + corner), (y.abs() - ry + corner));
    let away = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - corner;
    (0.5 - away / soft).clamp(0.0, 1.0)
}

/// Draws the picture at this size.
pub fn draw(look: &Look, src: &Frame, size: (usize, usize), now: Now, letters: Letters) -> Frame {
    let drawn = match look.style {
        Style::Film => film(look, src, size, now),
        Style::Particles => particles(look, src, size, now),
        Style::Drift => drifting(look, src, size, now),
        _ => typed(look, src, size, now, letters),
    };
    finish(look, drawn, now)
}

fn typed(look: &Look, src: &Frame, (w, h): (usize, usize), now: Now, letters: Letters) -> Frame {
    let mut out = ground(look, src, (w, h));
    let (cols, rows) = grid(look, (w, h));
    // A letter in Braille has two by four dots. A brick is two cells wide.
    let (cx, cy) = match look.style {
        Style::Braille => (cols * 2, rows * 4),
        Style::Bricks => (cols * 2, rows),
        _ => (cols, rows),
    };
    let all = cells(look, src, (cx, cy), now);
    let (cw, ch) = (w as f32 / cx as f32, h as f32 / cy as f32);
    let glyphs = match look.style {
        Style::Tiles => letters(chars(look), cw.round().max(1.0) as usize, ch.round().max(1.0) as usize),
        s if s.typed() => letters(&format!("{}-/|\\", chars(look)), cw.round().max(1.0) as usize, ch.round().max(1.0) as usize),
        _ => Default::default(),
    };
    let (gap, round) = (look.gap as f32 / 100.0, look.round as f32 / 100.0);
    let soft = 1.0 + look.soft as f32 / 100.0 * cw * 0.35;
    let beat = now.beat(look, 8.0);
    out.px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let r = ((y as f32 + 0.5) / ch) as usize;
        let r = r.min(cy - 1);
        let gy = y as f32 + 0.5 - r as f32 * ch;
        for (x, to) in row.iter_mut().enumerate() {
            let c = (((x as f32 + 0.5) / cw) as usize).min(cx - 1);
            let gx = x as f32 + 0.5 - c as f32 * cw;
            let cell = &all[r * cx + c];
            let (px, py) = (gx - cw / 2.0, gy - ch / 2.0);
            let half = (cw / 2.0, ch / 2.0);
            let (mut ink, mut cover) = (cell.ink, 0.0);
            match look.style {
                Style::Shades => {
                    // Four steps of a fine pattern, as on the old text screens.
                    let step = (cw / 8.0).max(1.0);
                    let at = [0.0, 2.0, 3.0, 1.0][((gy / step) as usize & 1) * 2 + ((gx / step) as usize & 1)];
                    let level = (cell.much * 4.0).round();
                    cover = (at < level) as i32 as f32;
                }
                Style::Dots => {
                    let size = cell.much.sqrt() * (1.0 - gap * 0.6) * 1.08;
                    cover = if cell.much > 0.0 { block(px, py, (half.0 * size, half.1 * size), 1.0, soft) } else { 0.0 };
                }
                Style::Dither => {
                    if cell.much > threshold(look, c, r, beat) {
                        cover = block(px, py, (half.0 * (1.0 - gap * 0.7), half.1 * (1.0 - gap * 0.7)), round, if gap > 0.0 || round > 0.0 { soft } else { 0.001 });
                    }
                }
                Style::Braille => {
                    if cell.much > threshold(look, c, r, beat) {
                        // The two columns and four rows of a letter stand closer together than the letters.
                        let near = |i: usize, n: usize, size: f32| ((n as f32 - 1.0) / 2.0 - (i % n) as f32) * size * 0.12;
                        let size = half.0.min(half.1) * (0.82 - gap * 0.45);
                        cover = block(px - near(c, 2, cw), py - near(r, 4, ch) * 0.7, (size, size), 1.0, 1.0 + (soft - 1.0) * 0.5);
                    }
                }
                Style::Tiles => {
                    let size = (half.0 * (1.0 - gap * 0.6), half.1 * (1.0 - gap * 0.6));
                    let on = if cell.much > 0.0 { block(px, py, size, round, soft * 0.8) } else { 0.0 };
                    // The letter is smaller than its tile.
                    let k = 1.0 / 0.72;
                    let (lx, ly) = (px * k + glyphs.w as f32 / 2.0, py * k + glyphs.h as f32 / 2.0);
                    let letter = if lx >= 0.0 && ly >= 0.0 { glyphs.cover(cell.glyph, lx as usize, ly as usize) } else { 0.0 };
                    ink = mix(cell.tile, cell.ink, letter);
                    cover = on;
                }
                Style::Bricks => {
                    // Every second row starts half a brick later.
                    let late = r % 2;
                    let first = (c + late) / 2 * 2;
                    let (a, b) = (first.saturating_sub(late).min(cx - 1), (first + 1).saturating_sub(late).min(cx - 1));
                    let (a, b) = (&all[r * cx + a], &all[r * cx + b]);
                    let bx = x as f32 + 0.5 - (first as f32 + 1.0 - late as f32) * cw;
                    let size = (cw * (1.0 - gap * 0.35), half.1 * (1.0 - gap * 0.6));
                    let much = (a.much + b.much) / 2.0;
                    cover = if much > 0.0 { block(bx, py, size, round * 0.8, soft * 0.6) } else { 0.0 };
                    // Light falls on the upper left edge.
                    let edge = (0.22 * ch).max(1.0);
                    let side = |v: f32, size: f32| (1.0 - (size - v.abs()) / edge).clamp(0.0, 1.0) * -v.signum();
                    let light = (side(py, size.1) * 0.75 + side(bx, size.0) * 0.45).clamp(-1.0, 1.0);
                    let stone = 0.92 + 0.16 * hash(first as i32, r as i32, 15);
                    ink = times(mix(a.ink, b.ink, 0.5), stone * (0.35 + 0.65 * much.max(0.3)));
                    ink = if light > 0.0 { mix(ink, [1.0; 3], light * 0.38) } else { times(ink, 1.0 + light * 0.5) };
                }
                _ => {
                    if cell.glyph != usize::MAX {
                        cover = glyphs.cover(cell.glyph, (gx * glyphs.w as f32 / cw) as usize, (gy * glyphs.h as f32 / ch) as usize);
                    }
                }
            }
            put(to, ink, cover * cell.a, look.blend);
        }
    });
    out
}

/// Puts ink on a pixel.
fn put(to: &mut [u8; 4], ink: Rgb, a: f32, mode: i32) {
    if a <= 0.0 {
        return;
    }
    if to[3] == 0 {
        *to = solid(ink, byte(a));
        return;
    }
    let under = part(*to);
    *to = solid(mix(under, blend(mode, under, ink), a), 255);
}

/// A colored grain of light for each point of the picture that has enough light.
fn particles(look: &Look, src: &Frame, (w, h): (usize, usize), now: Now) -> Frame {
    let mut out = ground(look, src, (w, h));
    let u = w.max(h) as f32 / 480.0;
    let small = src.resized(w.min(480 * src.w / src.w.max(src.h)).max(2), h.min(480 * src.h / src.w.max(src.h)).max(2));
    let light = tones(look, &small, 0);
    let soft = small.blur(6.0);
    let slopes = soft.slopes(4.0);
    let count = (524_288.0 * (look.amount as f32 / 100.0).powi(2)) as usize;
    let paper = dark_ink(look);
    let k = |v: i32| v as f32 / 100.0;
    let (flow, splash, gather, depth) = (k(look.flow), k(look.splash), k(look.gather), k(look.depth));
    let (tx, ty) = if look.animate { ((now.turns(0.12) * TAU).sin(), (now.turns(0.12) * TAU).cos()) } else { (0.0, 1.0) };
    let size = (((w * h) as f32 / count.max(1) as f32).sqrt() * 0.62).clamp(0.45, 9.0 * u);
    type Grain = (f32, f32, f32, Rgb, f32);
    let one = |i: usize| -> Option<Grain> {
        // Even places that do not form lines.
        let (hx, hy) = ((0.5 + i as f64 * 0.754_877_666_246_693).fract() as f32, (0.5 + i as f64 * 0.569_840_290_998_053_3).fract() as f32);
        let r = |s: i32| hash(i as i32, s, 17);
        let (sx, sy) = ((hx * small.w as f32) as usize, (hy * small.h as f32) as usize);
        let at = sy.min(small.h - 1) * small.w + sx.min(small.w - 1);
        let l = light[at];
        let much = if paper != look.invert { 1.0 - l } else { l };
        if much < k(look.shadows).max(0.02) || r(1) > much * 1.5 + 0.08 || small.px[at][3] < 100 {
            return None;
        }
        let (mut x, mut y) = (hx * w as f32, hy * h as f32);
        let bend = 0.011 / u;
        let push = |s: i32| noise(x * bend + tx * 0.7 + 40.0, y * bend + ty * 0.7 + 40.0, s) - 0.5;
        let (fx, fy) = (push(18) * 60.0 * u * flow, push(19) * 60.0 * u * flow);
        // Some grains jump far away, more of them near the edges of things.
        let (gx, gy) = slopes[at];
        let burst = r(2).powi(6) * splash * 150.0 * u;
        let turn = r(3) * TAU;
        x += fx + turn.cos() * burst + gx * gather * 16.0 * u;
        y += fy + turn.sin() * burst + gy * gather * 16.0 * u;
        let mut a = 0.95;
        if look.melt && r(4) < 0.22 {
            let sink = if look.animate { (now.turns(0.25 + 0.25 * r(5)) + r(6)).fract() } else { r(6) };
            y += sink * sink * 70.0 * u;
            a *= 1.0 - sink;
        }
        let near = 1.0 + (r(7) - 0.5) * 1.5 * depth;
        if look.twinkle > 0 {
            let wave = if look.animate { ((now.turns(0.5 + r(8)) + r(9)) * TAU).sin() * 0.5 + 0.5 } else { r(9) };
            a *= 1.0 - k(look.twinkle) * 0.9 * wave;
        }
        let ink = color_of(look, part(small.px[at]), l);
        let ink = if paper { times(ink, 0.75) } else { times(ink, 0.55 + 0.6 * much) };
        Some((x, y, size * near, ink, a * k(look.opacity) * lerp(1.0, l, k(look.fade)) * (1.0 - 0.45 * depth * (1.0 - near).max(0.0))))
    };
    // Each thread draws some rows. The grains go to the rows that they touch.
    let bands = rayon::current_num_threads().clamp(1, 24).min(h);
    let high = h.div_ceil(bands);
    let sorted: Vec<Vec<Vec<Grain>>> = (0..count)
        .into_par_iter()
        .with_min_len(8192)
        .fold(
            || vec![vec![]; bands],
            |mut all, i| {
                if let Some(g) = one(i).filter(|g| g.1 + g.2 + 1.0 > 0.0 && g.1 - g.2 - 1.0 < h as f32) {
                    let band = |y: f32| ((y.max(0.0) as usize) / high).min(bands - 1);
                    (band(g.1 - g.2 - 1.0)..=band(g.1 + g.2 + 1.0)).for_each(|b| all[b].push(g));
                }
                all
            },
        )
        .collect();
    let adds = !paper && !look.keep && look.back.is_some();
    out.px.par_chunks_mut(w * high).enumerate().for_each(|(band, rows)| {
        let count = rows.len() / w;
        for (x, y, r, ink, a) in sorted.iter().flat_map(|s| &s[band]) {
            let (x, y) = (*x - 0.5, *y - 0.5 - (band * high) as f32);
            let edge = r + 0.5;
            for py in (y - edge).ceil().max(0.0) as usize..((y + edge).floor() + 1.0).clamp(0.0, count as f32) as usize {
                for px in (x - edge).ceil().max(0.0) as usize..((x + edge).floor() + 1.0).clamp(0.0, w as f32) as usize {
                    let cover = (r + 0.5 - (px as f32 - x).hypot(py as f32 - y)).clamp(0.0, 1.0) * a;
                    let to = &mut rows[py * w + px];
                    if adds {
                        *to = solid(add(part(*to), times(*ink, cover * 0.8)), 255);
                    } else {
                        put(to, *ink, cover, look.blend);
                    }
                }
            }
        }
    });
    out
}

fn film(look: &Look, src: &Frame, (w, h): (usize, usize), now: Now) -> Frame {
    let k = |v: i32| v as f32 / 100.0;
    let u = w.max(h) as f32 / 480.0;
    let mut f = src.resized(w, h);
    let light = tones(look, &f, 0);
    f = f.each(|x, y, c| {
        let i = y * w + x;
        let old = luma(c).max(0.02);
        let l = if look.invert { 1.0 - light[i] } else { light[i] };
        match look.color {
            1 => saturate(times(c, l / old), 1.0 + k(look.boost)).map(|v| v.clamp(0.0, 1.0)),
            0 => times(hex(look.ink), l),
            _ => color_of(look, c, l),
        }
    });
    f = f.blur(k(look.film_blur) * 2.4 * u);
    // Bright light goes through the film, comes back from behind, and is red then.
    let glow = f.each(|_, _, c| multiply(times(c, smooth(0.45, 0.95, luma(c))), [1.0, 0.42, 0.22])).blur(14.0 * u);
    f = split(&f, 0.008 * k(look.film_fringe));
    let (warm, beat) = (k(look.film_warmth), now.beat(look, 24.0));
    let size = u.max(1.0);
    f.each(|x, y, c| {
        let i = y * w + x;
        let c = screen(c, times(part(glow.px[i]), 1.1 * k(look.film_glow)));
        let c = [c[0] * (1.0 + 0.1 * warm) + 0.02 * warm, c[1] * (1.0 + 0.015 * warm), c[2] * (1.0 - 0.16 * warm)];
        let (gx, gy) = (x as f32 / size, y as f32 / size);
        let l = luma(c);
        let grain = |s: i32| hash(gx as i32, gy as i32, beat + s) + noise(gx * 0.6, gy * 0.6, beat + s) - 1.0;
        let much = k(look.film_grain) * 0.26 * (0.35 + 2.4 * l * (1.0 - l).max(0.0));
        [c[0] + grain(1) * much, c[1] + grain(2) * much, c[2] + grain(3) * much]
    })
}

/// Square pixels that the wind carries away.
fn drifting(look: &Look, src: &Frame, (w, h): (usize, usize), now: Now) -> Frame {
    let k = |v: i32| v as f32 / 100.0;
    let mut out = ground(look, src, (w, h));
    let (cols, rows) = grid(look, (w, h));
    let all = cells(look, src, (cols, rows), now);
    let (cw, ch) = (w as f32 / cols as f32, h as f32 / rows as f32);
    let (s, c) = (look.direction as f32).to_radians().sin_cos();
    let far = w.max(h) as f32 * 0.55 * k(look.distance);
    let place = |i: usize| {
        let (x, y) = ((i % cols) as i32, (i / cols) as i32);
        let cell = &all[i];
        // Whole areas leave together, and single pixels before them.
        let calm = noise(x as f32 * 0.07 + 9.0, y as f32 * 0.07 + 9.0, 25);
        let own = hash(x, y, 26);
        let goes = smooth(1.0 - k(look.drift) * 1.1, 1.25 - k(look.drift) * 0.7, calm * 0.6 + own * 0.45);
        let time = if look.animate { (now.turns(0.25 + 0.2 * hash(x, y, 27)) + own).fract() } else { own };
        let way = goes * far * time * (0.35 + 0.65 * hash(x, y, 28));
        let side = (noise(x as f32 * 0.2 + time * 2.0, y as f32 * 0.2, 29) - 0.5) * way * 0.5;
        let shine = if look.animate { ((now.turns(0.8) + own) * TAU).sin() * 0.5 + 0.5 } else { hash(x, y, 30) };
        let a = cell.a * (1.0 - goes * time * 0.85) * (1.0 - k(look.shimmer) * 0.55 * shine);
        let size = (1.0 - goes * time * 0.5) * k(look.pixel);
        ((x as f32 + 0.5) * cw + c * way - s * side, (y as f32 + 0.5) * ch + s * way + c * side, size, a)
    };
    let spots: Vec<_> = (0..all.len()).into_par_iter().with_min_len(1024).map(place).collect();
    for (cell, (x, y, size, a)) in all.iter().zip(spots).filter(|p| p.0.much > 0.0) {
        let (rx, ry) = (cw / 2.0 * size, ch / 2.0 * size);
        let ends = |v: f32, r: f32, most: usize| ((v - r).round().clamp(0.0, most as f32) as usize, ((v + r).round().max((v - r).round() + 1.0)).clamp(0.0, most as f32) as usize);
        let ((x0, x1), (y0, y1)) = (ends(x, rx, w), ends(y, ry, h));
        for row in y0..y1 {
            for p in &mut out.px[row * w + x0..row * w + x1.max(x0)] {
                put(p, times(cell.ink, 0.45 + 0.55 * cell.much), a, look.blend);
            }
        }
    }
    out
}

/// The effects over the finished picture.
fn finish(look: &Look, mut f: Frame, now: Now) -> Frame {
    let k = |v: i32| v as f32 / 100.0;
    let u = f.unit();
    if look.bloom > 0 && !dark_ink(look) {
        // On a clear ground the light needs alpha too.
        let glow = f.each(|x, y, c| times(c, f.px[y * f.w + x][3] as f32 / 255.0));
        // Light is soft, so half the size is enough for a large picture.
        let less = if u >= 0.4 { 2 } else { 1 };
        let glow = if less == 1 { glow } else { glow.resized(f.w.div_ceil(less), f.h.div_ceil(less)) };
        let u = u / less as f32;
        let (near, far) = (glow.blur(2.5 * u), glow.blur(10.0 * u));
        let both = near.each(|x, y, c| times(add(c, part(far.px[y * far.w + x])), 0.75 * k(look.bloom)));
        let both = if less == 1 { both } else { both.resized(f.w, f.h) };
        let clear = look.back.is_none() && !look.keep;
        f.px.par_iter_mut().with_min_len(4096).enumerate().for_each(|(i, p)| {
            let light = part(both.px[i]);
            if !clear {
                *p = solid(screen(part(*p), light), p[3]);
            } else if p[3] < 255 {
                let most = light[0].max(light[1]).max(light[2]);
                let a = p[3] as f32 / 255.0;
                let all = a + most.min(1.0) * (1.0 - a);
                if all > 0.004 {
                    *p = solid(mix(times(light, 1.0 / most.max(0.004)), part(*p), a / all), byte(all));
                }
            }
        });
    }
    if look.fringe > 0 {
        f = split(&f, 0.02 * k(look.fringe));
    }
    if look.curve > 0 {
        let flat = f.clone();
        let amount = 0.22 * k(look.curve);
        f = flat.each(|x, y, _| {
            let ((sx, sy), inside) = bulge(&flat, x as f32, y as f32, amount);
            times(flat.at(sx, sy), inside)
        });
    }
    if look.lines + look.vignette + look.grain + look.flicker == 0 {
        return f;
    }
    let beat = now.beat(look, 24.0);
    let shake = if look.animate { 1.0 - k(look.flicker) * 0.35 * hash(beat, 1, 31) } else { 1.0 };
    let (w, h) = (f.w as f32, f.h as f32);
    let paper = dark_ink(look);
    f.each(|x, y, c| {
        let lines = if look.lines > 0 { 1.0 - 0.6 * k(look.lines) * (0.5 - 0.5 * (y as f32 / (3.0 * u) * TAU).cos()) } else { 1.0 };
        let (a, b) = ((x as f32 / w - 0.5) * 2.0, (y as f32 / h - 0.5) * 2.0);
        let dark = k(look.vignette) * if paper { 0.45 } else { 0.9 };
        let edge = 1.0 - dark * smooth(0.5, 1.45, a.hypot(b));
        let c = times(c, lines * edge * shake);
        if look.grain == 0 {
            return c;
        }
        let grain = (hash((x as f32 / u.max(1.0)) as i32, (y as f32 / u.max(1.0)) as i32, 50 + beat) - 0.5) * 0.4 * k(look.grain);
        add(c, [grain; 3])
    })
}

/// The letters of the picture as text, one line for each row.
pub fn text(look: &Look, src: &Frame, size: (usize, usize)) -> String {
    let (cols, rows) = grid(look, size);
    let now = Now { t: 0.0, long: 1.0 };
    let mut out = String::new();
    if look.style == Style::Braille {
        let all = cells(look, src, (cols * 2, rows * 4), now);
        for y in 0..rows {
            let letter = |x: usize| {
                let bit = |(dx, dy): (usize, usize), n: u32| ((all[(y * 4 + dy) * cols * 2 + x * 2 + dx].much > threshold(look, x * 2 + dx, y * 4 + dy, 0)) as u32) << n;
                let places = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)];
                char::from_u32(0x2800 + places.into_iter().zip(0..).map(|(p, n)| bit(p, n)).sum::<u32>()).unwrap_or(' ')
            };
            out.extend((0..cols).map(letter));
            out += "\r\n";
        }
        return out;
    }
    let all = cells(look, src, (cols, rows), now);
    let letters: Vec<char> = chars(look).chars().chain("-/|\\".chars()).collect();
    for row in all.chunks(cols) {
        let line: String = row.iter().map(|c| if look.style == Style::Tiles && c.much == 0.0 { ' ' } else { letters.get(c.glyph).copied().unwrap_or(' ') }).collect();
        out += line.trim_end();
        out += "\r\n";
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::Arc;

    pub fn plain(style: Style) -> Look {
        Look {
            style,
            chars: String::new(),
            pattern: 1,
            columns: 40,
            spacing: 50,
            gap: 30,
            soft: 20,
            round: 0,
            amount: 20,
            flow: 35,
            splash: 55,
            gather: 70,
            depth: 50,
            melt: true,
            film_grain: 45,
            film_glow: 50,
            film_blur: 30,
            film_fringe: 35,
            film_warmth: 55,
            drift: 55,
            distance: 55,
            direction: 152,
            shimmer: 60,
            pixel: 84,
            letter: 0,
            colored: 100,
            opposite: 100,
            keep: false,
            visible: 100,
            opacity: 100,
            fade: 0,
            blend: 0,
            bright: 0,
            contrast: 0,
            gamma: 100,
            shadows: 6,
            rough: 0,
            levels: true,
            invert: false,
            color: 2,
            ink: 0xF4F4F7,
            palette: 0,
            boost: 25,
            back: Some(0x0D0D12),
            trace: true,
            trace_strength: 55,
            trace_smooth: 40,
            animate: true,
            bloom: 22,
            lines: 20,
            curve: 10,
            fringe: 10,
            vignette: 18,
            grain: 10,
            flicker: 10,
            twinkle: 10,
        }
    }

    #[test]
    fn every_style_draws_on_every_ground() {
        let mut src = Frame::new(160, 90, [0, 0, 0, 255]);
        for (i, p) in src.px.iter_mut().enumerate() {
            *p = [(i % 160) as u8, (i / 160 * 2) as u8, 120, 255];
        }
        let letters = |t: &str, w: usize, h: usize| {
            let chars: Vec<char> = t.chars().collect();
            Arc::new(Glyphs { w, h, cover: (0..chars.len() * w * h).map(|i| if i % w < w / 3 { 255 } else { 0 }).collect(), chars })
        };
        for style in Style::ALL {
            for (back, keep) in [(Some(0x0D0D12), false), (Some(0xF4F1EA), false), (None, false), (None, true)] {
                for blend in 0..5 {
                    let look = Look { back, keep, blend, bloom: if back.is_none() { 0 } else { 22 }, ..plain(style) };
                    let f = draw(&look, &src, (320, 180), Now { t: 0.4, long: 2.0 }, &letters);
                    assert_eq!(f.px.len(), 320 * 180);
                    let first = f.px[0];
                    assert!(f.px.iter().any(|p| *p != first), "{style:?} {back:?} is empty");
                    if back.is_none() && !keep && !matches!(style, Style::Film) {
                        assert!(f.px.iter().any(|p| p[3] < 40), "{style:?} is not clear");
                    }
                }
            }
            let lines = text(&plain(style), &src, (320, 180));
            let (cols, rows) = grid(&plain(style), (320, 180));
            assert!(!style.text() || lines.lines().count() == rows && lines.lines().all(|l| l.chars().count() <= cols));
        }
    }

    #[test]
    fn a_smooth_ramp_gives_letters_with_more_and_more_ink() {
        let mut src = Frame::new(100, 10, [0, 0, 0, 255]);
        src.px.iter_mut().enumerate().for_each(|(i, p)| *p = [(i % 100 * 255 / 99) as u8; 4]);
        src.px.iter_mut().for_each(|p| p[3] = 255);
        let look = Look { trace: false, shadows: 0, columns: 20, ..plain(Style::Classic) };
        let lines = text(&look, &src, (400, 40));
        let places: Vec<usize> = lines.lines().next().unwrap().chars().map(|c| chars(&look).find(c).unwrap()).collect();
        assert!(places.is_sorted() && *places.last().unwrap() == 9, "{lines}");
        let paper = text(&Look { back: Some(0xFFFFFF), ..look.clone() }, &src, (400, 40));
        assert!(paper.starts_with('@'));
    }
}
