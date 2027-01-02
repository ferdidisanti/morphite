//! What the user draws and writes on the pages of a PDF. The window and the PDF use the same outlines,
//! so the preview shows exactly what the new file gets.

use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::{POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{HSTRING, PCWSTR, Result, implement};
use windows_numerics::Vector2;

pub type Point = (f32, f32);
/// Moves a point: x' = a x + c y + e, y' = b x + d y + f.
pub type Matrix = [f64; 6];

/// `first`, then `second`.
pub fn both(first: Matrix, second: Matrix) -> Matrix {
    let [a, b, c, d, e, f] = first;
    let [k, l, m, n, x, y] = second;
    [a * k + b * m, a * l + b * n, c * k + d * m, c * l + d * n, e * k + f * m + x, e * l + f * n + y]
}

pub fn moved(m: Matrix, (x, y): Point) -> Point {
    let (x, y) = (x as f64, y as f64);
    ((m[0] * x + m[2] * y + m[4]) as f32, (m[1] * x + m[3] * y + m[5]) as f32)
}

/// How much a matrix enlarges.
pub fn scale_of(m: Matrix) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

pub fn inverse(m: Matrix) -> Matrix {
    let det = m[0] * m[3] - m[1] * m[2];
    let det = if det.abs() < 1e-12 { 1e-12 } else { det };
    let [a, b, c, d] = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
    [a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Pen,
    Marker,
    /// Thin at both ends and wide between them.
    Brush,
    /// A pen with a slanted tip: thin upward, wide downward.
    Nib,
    Line,
    Arrow,
    Box,
    Ellipse,
    /// A number in a disc. The numbers count up.
    Step,
    Text,
}

impl Kind {
    pub fn pen(self) -> bool {
        matches!(self, Kind::Pen | Kind::Marker | Kind::Brush | Kind::Nib)
    }
}

/// A piece of an outline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seg {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

impl Seg {
    fn map(self, at: impl Fn(Point) -> Point) -> Seg {
        match self {
            Seg::Move(p) => Seg::Move(at(p)),
            Seg::Line(p) => Seg::Line(at(p)),
            Seg::Curve(a, b, c) => Seg::Curve(at(a), at(b), at(c)),
            Seg::Close => Seg::Close,
        }
    }
}

/// How the letters of a text look.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Look {
    /// Empty for Segoe UI.
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
    /// 0 is left, 1 is centered, 2 is right.
    pub align: u8,
}

/// The outline of a text for a font size of 1.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Letters {
    pub segs: Vec<Seg>,
    pub size: Point,
    /// The upper end of the caret before each letter, and after the last one.
    pub stops: Vec<Point>,
    /// The height of a line.
    pub line: f32,
}

/// How a part of a drawing gets its color.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paint {
    Fill,
    /// Parts that overlap an even number of times stay empty.
    Even,
    /// A line of this width. True for round ends and corners.
    Line(f32, bool),
}

pub struct Part {
    pub segs: Vec<Seg>,
    pub paint: Paint,
    pub color: u32,
}

/// Where the mouse takes a chosen drawing to change its size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grip {
    /// The start or the end of a line.
    End(usize),
    /// A corner, clockwise from the upper left one.
    Corner(usize),
    /// The right edge of a text.
    Wide,
}

/// One drawing on a page of a file. All numbers are points on that page as a reader shows it,
/// from its upper left corner, before the user turned it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Ink {
    /// The page of the file, from 0.
    pub page: usize,
    pub kind: Kind,
    /// 0xRRGGBB.
    pub color: u32,
    /// From 0 to 1.
    pub alpha: f32,
    /// The width of the line, the size of the font, or the width of a step.
    pub size: f32,
    /// How round the ends of a line or the corners of a box are, from 0 to 1.
    pub round: f32,
    /// A box or an ellipse without a hole.
    pub fill: bool,
    /// The way of the pen, two corners of a box, the middle of a step, or the upper left corner of a text.
    pub points: Vec<Point>,
    pub text: String,
    pub look: Look,
    /// Where the lines of a text break. True if the text always takes this width.
    pub wide: f32,
    pub fixed: bool,
    pub letters: Letters,
    /// The quarter turns that the page had when the text was written, so that it reads upright then.
    pub turn: i32,
    /// The size of one point as the user sees it, on this page.
    pub unit: f32,
    /// What the eraser left of each part.
    pub cut: Option<Vec<Vec<Seg>>>,
    /// Only on a video: the second of the file where the drawing appears, how many seconds it stays,
    /// and how many it takes to appear and to disappear. The points are around the middle of the picture,
    /// and its shorter side has `SHORT` of them.
    pub from: f64,
    pub long: f64,
    pub fade: f64,
    /// The drawing stays for the whole video.
    pub always: bool,
}

/// The points on the shorter side of a video, as on a page of A4.
pub const SHORT: f64 = 595.0;

/// The way from the points of a drawing to the pixels of a video.
pub fn on_video((w, h): (u32, u32)) -> Matrix {
    let k = w.min(h) as f64 / SHORT;
    [k, 0.0, 0.0, k, w as f64 / 2.0, h as f64 / 2.0]
}

/// The way from the points of a drawing to a part of a picture. The picture has `w` and `h`, the points start in its middle,
/// and `at` is where the part is drawn: left, top, width and height.
pub fn on_photo((w, h): (f32, f32), crop: [f32; 4], at: [f32; 4]) -> Matrix {
    let (wide, high) = layer((w, h));
    let [l, t, cw, ch] = crop.map(f64::from);
    let [x, y, aw, ah] = at.map(f64::from);
    let (kx, ky) = (aw / (cw * wide as f64), ah / (ch * high as f64));
    [kx, 0.0, 0.0, ky, x + (0.5 - l) / cw * aw, y + (0.5 - t) / ch * ah]
}

/// The size of a picture in points. Its shorter side is as wide as A4.
pub fn layer((w, h): (f32, f32)) -> (f32, f32) {
    let k = SHORT as f32 / w.min(h).max(1.0);
    (w * k, h * k)
}

/// How much of a drawing shows at a second, from 0 to 1. It is there from `a` to `b`.
pub fn share(fade: f64, (a, b): (f64, f64), at: f64) -> f32 {
    if at < a || at >= b {
        return 0.0;
    }
    let fade = fade.min((b - a) / 2.0);
    if fade <= 0.0 { 1.0 } else { ((at - a) / fade).min((b - at) / fade).clamp(0.0, 1.0) as f32 }
}

/// Paints drawings on a clear picture, each with its strength. The pixels are red, green, blue and alpha.
pub fn raster(inks: &[(&Ink, f32)], m: Matrix, (w, h): (u32, u32)) -> Result<Vec<u8>> {
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    GEOMETRY.with(|g| unsafe {
        let form = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let props = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, pixelFormat: form, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let target = g.d2d.CreateDCRenderTarget(&props)?;
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let memory = CreateCompatibleDC(None);
        let old = SelectObject(memory, bitmap.into());
        let paint = || -> Result<()> {
            target.BindDC(memory, &RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 })?;
            target.BeginDraw();
            target.Clear(None);
            let [m11, m12, m21, m22, dx, dy] = m.map(|v| v as f32);
            target.SetTransform(&windows_numerics::Matrix3x2 { M11: m11, M12: m12, M21: m21, M22: m22, M31: dx, M32: dy });
            for (ink, strength) in inks {
                for part in ink.parts() {
                    let [r, g_, b] = [16, 8, 0].map(|s| (part.color >> s & 255) as f32 / 255.0);
                    let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F { r, g: g_, b, a: ink.alpha * strength }, None)?;
                    let shape = geometry(&g.d2d, &part.segs, part.paint)?;
                    match part.paint {
                        Paint::Line(w, round) => target.DrawGeometry(&shape, &brush, w, if round { &g.round } else { &g.sharp }),
                        _ => target.FillGeometry(&shape, &brush, None),
                    }
                }
            }
            target.EndDraw(None, None)
        };
        let done = paint();
        let _ = GdiFlush();
        if done.is_ok() {
            // Direct2D multiplied the colors with their alpha, and a PNG wants them as they are.
            let from = std::slice::from_raw_parts(bits.cast::<u8>(), pixels.len());
            super::paint::undo_alpha(from, &mut pixels);
        }
        SelectObject(memory, old);
        let _ = DeleteDC(memory);
        let _ = DeleteObject(bitmap.into());
        done
    })?;
    Ok(pixels)
}

/// Turns a point back by quarter turns to the right.
pub fn unturn((x, y): Point, turn: i32) -> Point {
    match turn.rem_euclid(4) {
        1 => (y, -x),
        2 => (-x, -y),
        3 => (-y, x),
        _ => (x, y),
    }
}

/// Black or white, whichever is easier to read on this color.
fn contrast(color: u32) -> u32 {
    let [r, g, b] = [16, 8, 0].map(|s| (color >> s & 255) as f32);
    if 0.299 * r + 0.587 * g + 0.114 * b > 150.0 { 0x1A1A1A } else { 0xFFFFFF }
}

/// The handle of a curve that makes a quarter of a circle.
const ARC: f32 = 0.5523;

fn mid(a: Point, b: Point) -> Point {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

fn ellipse([x0, y0, x1, y1]: [f32; 4]) -> Vec<Seg> {
    let ((x, y), rx, ry) = (mid((x0, y0), (x1, y1)), (x1 - x0) / 2.0, (y1 - y0) / 2.0);
    let (hx, hy) = (rx * ARC, ry * ARC);
    vec![
        Seg::Move((x1, y)),
        Seg::Curve((x1, y - hy), (x + hx, y0), (x, y0)),
        Seg::Curve((x - hx, y0), (x0, y - hy), (x0, y)),
        Seg::Curve((x0, y + hy), (x - hx, y1), (x, y1)),
        Seg::Curve((x + hx, y1), (x1, y + hy), (x1, y)),
        Seg::Close,
    ]
}

fn rounded([x0, y0, x1, y1]: [f32; 4], r: f32) -> Vec<Seg> {
    if r <= 0.0 {
        return vec![Seg::Move((x0, y0)), Seg::Line((x1, y0)), Seg::Line((x1, y1)), Seg::Line((x0, y1)), Seg::Close];
    }
    let k = r * (1.0 - ARC);
    vec![
        Seg::Move((x0 + r, y0)),
        Seg::Line((x1 - r, y0)),
        Seg::Curve((x1 - k, y0), (x1, y0 + k), (x1, y0 + r)),
        Seg::Line((x1, y1 - r)),
        Seg::Curve((x1, y1 - k), (x1 - k, y1), (x1 - r, y1)),
        Seg::Line((x0 + r, y1)),
        Seg::Curve((x0 + k, y1), (x0, y1 - k), (x0, y1 - r)),
        Seg::Line((x0, y0 + r)),
        Seg::Curve((x0, y0 + k), (x0 + k, y0), (x0 + r, y0)),
        Seg::Close,
    ]
}

/// The outline of a line whose ends are a bit round. It consists of pieces that all run the same way,
/// so together they are one area.
fn solid(line: &[Point], width: f32, round: f32) -> Vec<Seg> {
    let mut all = vec![];
    let (h, r) = (width / 2.0, width / 2.0 * round);
    let shape = |all: &mut Vec<Seg>, p: &[Point]| {
        all.push(Seg::Move(p[0]));
        all.extend(p[1..].iter().map(|p| Seg::Line(*p)));
        all.push(Seg::Close);
    };
    let way = |a: Point, b: Point| {
        let l = (b.0 - a.0).hypot(b.1 - a.1);
        if l < 1e-4 { (1.0, 0.0) } else { ((b.0 - a.0) / l, (b.1 - a.1) / l) }
    };
    // A place next to `p`: `along` in the direction of the line, `side` to its side.
    let at = |p: Point, d: Point, along: f32, side: f32| (p.0 + d.0 * along - d.1 * side, p.1 + d.1 * along + d.0 * side);
    let end = |all: &mut Vec<Seg>, p: Point, d: Point| {
        let k = r * (1.0 - ARC);
        all.extend([
            Seg::Move(at(p, d, 0.0, h)),
            Seg::Line(at(p, d, h - r, h)),
            Seg::Curve(at(p, d, h - k, h), at(p, d, h, h - k), at(p, d, h, h - r)),
            Seg::Line(at(p, d, h, r - h)),
            Seg::Curve(at(p, d, h, k - h), at(p, d, h - k, -h), at(p, d, h - r, -h)),
            Seg::Line(at(p, d, 0.0, -h)),
            Seg::Close,
        ]);
    };
    let last = line.len() - 1;
    for w in line.windows(2) {
        let d = way(w[0], w[1]);
        shape(&mut all, &[at(w[0], d, 0.0, h), at(w[1], d, 0.0, h), at(w[1], d, 0.0, -h), at(w[0], d, 0.0, -h)]);
    }
    for w in line.windows(3) {
        let (a, b) = (way(w[0], w[1]), way(w[1], w[2]));
        if a.0 * b.0 + a.1 * b.1 < 0.99 {
            let p = w[1];
            all.extend(ellipse([p.0 - h, p.1 - h, p.0 + h, p.1 + h]));
        }
    }
    let first = way(line[0], line[last.min(1)]);
    end(&mut all, line[0], (-first.0, -first.1));
    end(&mut all, line[last], way(line[last.saturating_sub(1)], line[last]));
    all
}

/// The outline around all these points.
fn hull(mut all: Vec<Point>) -> Vec<Point> {
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let half = |points: &mut dyn Iterator<Item = Point>| {
        let mut side: Vec<Point> = vec![];
        for p in points {
            while let [.., a, b] = side[..]
                && (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) <= 0.0
            {
                side.pop();
            }
            side.push(p);
        }
        side.pop();
        side
    };
    let mut side = half(&mut all.iter().copied());
    side.extend(half(&mut all.iter().rev().copied()));
    side
}

/// Points along a line that are at most `step` apart, and not much closer.
fn spread(line: &[Point], step: f32) -> Vec<Point> {
    let mut all = vec![line[0]];
    for (i, p) in line.iter().enumerate().skip(1) {
        let from = all[all.len() - 1];
        let long = (p.0 - from.0).hypot(p.1 - from.1);
        if long < step / 3.0 && i + 1 < line.len() {
            continue;
        }
        let count = (long / step).ceil().clamp(1.0, 1000.0);
        all.extend((1..=count as i32).map(|n| (from.0 + (p.0 - from.0) * n as f32 / count, from.1 + (p.1 - from.1) * n as f32 / count)));
    }
    all
}

/// The way of a brush. All pieces run the same way, so together they are one area.
fn brushed(line: &[Point], width: f32) -> Vec<Seg> {
    let far = |a: Point, b: Point| (b.0 - a.0).hypot(b.1 - a.1);
    let whole: f32 = line.windows(2).map(|w| far(w[0], w[1])).sum();
    let line = spread(line, (width * 0.3).max(whole / 600.0));
    let mut at = 0.0;
    let mut dots = vec![(line[0], 0.0)];
    for w in line.windows(2) {
        at += far(w[0], w[1]);
        dots.push((w[1], at));
    }
    // A short line gets less wide at its ends too, but a dot is round.
    let slope = (width * 5.0).min(at * 0.45).max(1e-3);
    let radius = |x: f32| {
        let part = (x.min(at - x) / slope).clamp(0.0, 1.0);
        width / 2.0 * if at < width * 0.1 { 1.0 } else { 0.15 + 0.85 * (part * std::f32::consts::FRAC_PI_2).sin() }
    };
    let mut all = vec![];
    for (p, x) in &dots {
        let r = radius(*x);
        all.extend(ellipse([p.0 - r, p.1 - r, p.0 + r, p.1 + r]));
    }
    for w in dots.windows(2) {
        let ((p, x), (q, y)) = (w[0], w[1]);
        let long = far(p, q).max(1e-4);
        let d = ((q.0 - p.0) / long, (q.1 - p.1) / long);
        let side = |p: Point, r: f32| (p.0 - d.1 * r, p.1 + d.0 * r);
        let (a, b) = (radius(x), radius(y));
        all.extend([Seg::Move(side(p, a)), Seg::Line(side(q, b)), Seg::Line(side(q, -b)), Seg::Line(side(p, -a)), Seg::Close]);
    }
    all
}

/// The way of a slanted tip. All pieces run the same way, so together they are one area.
fn slanted(line: &[Point], width: f32, turn: i32) -> Vec<Seg> {
    let (long, thin) = (width / 2.0, width * 0.07);
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let tip = [(long, thin), (long, -thin), (-long, -thin), (-long, thin)].map(|(x, y)| unturn(((x + y) * k, (y - x) * k), turn));
    // Closer points would only make the file larger.
    let mut line = line.to_vec();
    let end = line[line.len() - 1];
    line.dedup_by(|b, a| (a.0 - b.0).hypot(a.1 - b.1) < width * 0.06);
    if line.len() > 1 {
        line.push(end);
    }
    let mut all = vec![];
    for i in 0..line.len().max(2) - 1 {
        let ends = [line[i], line[(i + 1).min(line.len() - 1)]];
        let area = hull(ends.iter().flat_map(|p| tip.map(|t| (p.0 + t.0, p.1 + t.1))).collect());
        all.push(Seg::Move(area[0]));
        all.extend(area[1..].iter().map(|p| Seg::Line(*p)));
        all.push(Seg::Close);
    }
    all
}

/// The tip of an arrow whose ends are a bit round: from sharp to a half circle. `d` is its direction and
/// `h` is half the width of its lines. It runs the same way as the pieces of `solid`.
fn corner(p: Point, d: Point, h: f32, round: f32) -> Vec<Seg> {
    let (sin, cos) = 0.5f32.sin_cos();
    let at = |x: f32, y: f32| (p.0 + d.0 * x - d.1 * y, p.1 + d.1 * x + d.0 * y);
    // A circle that touches both outer edges.
    let r = h * round;
    let x = (h - r) / sin;
    let pull = 4.0 / 3.0 * ((std::f32::consts::FRAC_PI_2 - 0.5) / 4.0).tan() * r;
    let (a, b) = (x + r * sin, r * cos);
    vec![
        Seg::Move(p),
        Seg::Line(at(h * sin, h * cos)),
        Seg::Line(at(a, b)),
        Seg::Curve(at(a + pull * cos, b - pull * sin), at(x + r, pull), at(x + r, 0.0)),
        Seg::Curve(at(x + r, -pull), at(a + pull * cos, pull * sin - b), at(a, -b)),
        Seg::Line(at(h * sin, -h * cos)),
        Seg::Close,
    ]
}

impl Ink {
    /// A place in the text, for a font size of 1, as a point of the page.
    pub fn in_text(&self, (x, y): Point) -> Point {
        let from = self.points.first().copied().unwrap_or_default();
        let (x, y) = unturn((x * self.size, y * self.size), self.turn);
        (from.0 + x, from.1 + y)
    }

    /// The other way: a point of the page as a place in the text.
    pub fn of_text(&self, at: Point) -> Point {
        let from = self.points.first().copied().unwrap_or_default();
        let (x, y) = unturn((at.0 - from.0, at.1 - from.1), -self.turn);
        (x / self.size.max(1e-3), y / self.size.max(1e-3))
    }

    /// Makes the letters again after the text, the font or the size changed.
    pub fn write(&mut self) {
        self.letters = match self.kind {
            Kind::Text => letters(&self.text, &self.look, self.wide / self.size.max(1e-3), self.fixed),
            Kind::Step => letters(&self.text, &Look { bold: true, ..Default::default() }, 0.0, false),
            _ => Letters::default(),
        };
    }

    /// Two corners around the points: left, top, right, bottom.
    pub fn bounds(&self) -> [f32; 4] {
        let around = |all: &mut dyn Iterator<Item = Point>| {
            all.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)])
        };
        let first = self.points.first().copied().unwrap_or_default();
        if let Some(cut) = &self.cut {
            let ends = cut.iter().flatten().filter_map(|s| match s {
                Seg::Move(p) | Seg::Line(p) | Seg::Curve(_, _, p) => Some(*p),
                Seg::Close => None,
            });
            return around(&mut ends.into_iter());
        }
        match self.kind {
            Kind::Text => around(&mut [self.in_text((0.0, 0.0)), self.in_text(self.letters.size)].into_iter()),
            Kind::Step => [first.0 - self.size / 2.0, first.1 - self.size / 2.0, first.0 + self.size / 2.0, first.1 + self.size / 2.0],
            _ => around(&mut self.points.iter().copied()),
        }
    }

    /// The smooth way of a pen as short lines.
    fn way(&self) -> Vec<Point> {
        let p = &self.points;
        let mut all = vec![p[0]];
        for w in p.windows(3) {
            let (a, h, b) = (mid(w[0], w[1]), w[1], mid(w[1], w[2]));
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let u = 1.0 - t;
                let on = |a: f32, h: f32, b: f32| u * u * a + 2.0 * u * t * h + t * t * b;
                all.push((on(a.0, h.0, b.0), on(a.1, h.1, b.1)));
            }
        }
        all.push(p[p.len() - 1]);
        all.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 1e-3);
        all
    }

    /// What to paint, from the lowest part to the upper one.
    pub fn parts(&self) -> Vec<Part> {
        let p = &self.points;
        let Some(first) = p.first().copied() else { return vec![] };
        let part = |segs, paint| Part { segs, paint, color: self.color };
        if let Some(cut) = &self.cut {
            let colors = [self.color, contrast(self.color)];
            return cut.iter().zip(colors).map(|(s, color)| Part { segs: s.clone(), paint: Paint::Even, color }).collect();
        }
        let last = p[p.len() - 1];
        let line = |points: Vec<Point>, smooth: bool| {
            if self.round > 0.0 && self.round < 1.0 {
                return part(solid(&points, self.size, self.round), Paint::Fill);
            }
            let segs = if !smooth || self.points.len() < 3 {
                // A click leaves a dot. The line needs a length for its ends.
                let end = if points.len() == 1 { vec![(first.0 + 0.01, first.1)] } else { points[1..].to_vec() };
                std::iter::once(Seg::Move(points[0])).chain(end.into_iter().map(Seg::Line)).collect()
            } else {
                let mut all = vec![Seg::Move(first), Seg::Line(mid(first, p[1]))];
                for w in p.windows(3) {
                    // A curve with one handle, written with two.
                    let (a, h, b) = (mid(w[0], w[1]), w[1], mid(w[1], w[2]));
                    let pull = |e: Point| (e.0 + (h.0 - e.0) * 2.0 / 3.0, e.1 + (h.1 - e.1) * 2.0 / 3.0);
                    all.push(Seg::Curve(pull(a), pull(b), b));
                }
                all.push(Seg::Line(last));
                all
            };
            part(segs, Paint::Line(self.size, self.round >= 1.0))
        };
        match self.kind {
            Kind::Text => vec![part(self.letters.segs.iter().map(|s| s.map(|p| self.in_text(p))).collect(), Paint::Fill)],
            Kind::Step => {
                // The number stands in the middle, by its line and not by its shape.
                let k = 0.58 * self.size / if self.text.chars().count() > 2 { 1.4 } else { 1.0 };
                let (w, h) = (self.letters.size.0 * k, self.letters.size.1 * k);
                let place = |p: Point| {
                    let (x, y) = unturn((p.0 * k - w / 2.0, p.1 * k - h / 2.0), self.turn);
                    (first.0 + x, first.1 + y)
                };
                let number = Part { segs: self.letters.segs.iter().map(|s| s.map(place)).collect(), paint: Paint::Fill, color: contrast(self.color) };
                vec![part(ellipse(self.bounds()), Paint::Fill), number]
            }
            Kind::Box | Kind::Ellipse => {
                let b = self.bounds();
                let segs = if self.kind == Kind::Box { rounded(b, self.round * (b[2] - b[0]).min(b[3] - b[1]) / 2.0) } else { ellipse(b) };
                vec![part(segs, if self.fill { Paint::Fill } else { Paint::Line(self.size, false) })]
            }
            Kind::Arrow if p.len() > 1 => {
                let long = (last.0 - first.0).hypot(last.1 - first.1);
                let head = (self.size * 4.0 + 5.0 * self.unit).min(long * 0.6);
                let back = (first.1 - last.1).atan2(first.0 - last.0);
                let tip = |turn: f32| (last.0 + head * (back + turn).cos(), last.1 + head * (back + turn).sin());
                // An end that is not a half circle reaches past its point. The shaft must not stick out of the tip.
                let less = if self.round < 1.0 { (self.size / 2.0).min(long * 0.9) } else { 0.0 };
                let end = (last.0 + less * back.cos(), last.1 + less * back.sin());
                let (mut shaft, mut point) = (line(vec![first, end], false), line(vec![tip(0.5), last, tip(-0.5)], false));
                // One part, so that a see-through arrow is not darker at its tip.
                shaft.segs.append(&mut point.segs);
                if self.round > 0.0 && self.round < 1.0 {
                    shaft.segs.extend(corner(last, (-back.cos(), -back.sin()), self.size / 2.0, self.round));
                }
                vec![shaft]
            }
            Kind::Line | Kind::Arrow => vec![line(p.clone(), false)],
            Kind::Brush => vec![part(brushed(&self.way(), self.size), Paint::Fill)],
            Kind::Nib => vec![part(slanted(&self.way(), self.size, self.turn), Paint::Fill)],
            Kind::Pen | Kind::Marker => vec![line(if self.round > 0.0 && self.round < 1.0 { self.way() } else { p.clone() }, true)],
        }
    }

    /// True if this place touches the drawing. `room` is the distance that still counts.
    pub fn touches(&self, at: Point, room: f32) -> bool {
        let b = self.bounds();
        let far = room + if self.kind == Kind::Arrow { self.size * 5.0 + 6.0 * self.unit } else { self.size };
        if self.points.is_empty() || at.0 < b[0] - far || at.1 < b[1] - far || at.0 > b[2] + far || at.1 > b[3] + far {
            return false;
        }
        if self.kind == Kind::Text && self.cut.is_none() {
            let ((x, y), (w, h), r) = (self.of_text(at), self.letters.size, room / self.size.max(1e-3));
            return x >= -r && y >= -r && x <= w + r && y <= h + r;
        }
        GEOMETRY.with(|g| self.parts().iter().any(|p| g.touches(p, at, room.max(0.01)).unwrap_or(false)))
    }

    /// Takes away what a round eraser covers on its way. Returns whether anything went away.
    pub fn erase(&mut self, from: Point, to: Point, radius: f32) -> bool {
        // Steps shorter than the eraser, so that no drawing between them stays.
        let steps = ((to.0 - from.0).hypot(to.1 - from.1) / radius.max(0.1)).ceil().clamp(1.0, 200.0) as i32;
        let on = |i: i32| (from.0 + (to.0 - from.0) * i as f32 / steps as f32, from.1 + (to.1 - from.1) * i as f32 / steps as f32);
        let whole = self.cut.is_none() && self.kind == Kind::Text;
        if !whole && !(0..=steps).any(|i| self.touches(on(i), radius)) {
            return false;
        }
        let left = GEOMETRY.with(|g| self.parts().iter().map(|p| g.without(p, from, to, radius)).collect::<Result<Vec<_>>>());
        let Ok(left) = left else { return false };
        if whole {
            // The box of a text is larger than its letters.
            let hit = GEOMETRY.with(|g| self.parts().iter().any(|p| (0..=steps).any(|i| g.touches(p, on(i), radius).unwrap_or(false))));
            if !hit {
                return false;
            }
        }
        self.cut = Some(left);
        true
    }

    /// True if the eraser left nothing.
    pub fn gone(&self) -> bool {
        self.cut.as_ref().is_some_and(|c| c.iter().all(Vec::is_empty))
    }

    fn map(&mut self, at: impl Fn(Point) -> Point + Copy) {
        self.points.iter_mut().for_each(|p| *p = at(*p));
        for s in self.cut.iter_mut().flatten().flatten() {
            *s = s.map(at);
        }
    }

    /// Follows a picture that turns, mirrors or grows around its middle. `all` moves the points, `quarter` is the same without
    /// the small turn, and `turns` are the quarter turns to the right. Texts never become mirrored, and boxes stay upright.
    pub fn follow(&mut self, all: [f32; 4], quarter: [f32; 4], turns: i32) {
        let go = |m: [f32; 4], p: Point| (m[0] * p.0 + m[2] * p.1, m[1] * p.0 + m[3] * p.1);
        let b = self.bounds();
        let c = mid((b[0], b[1]), (b[2], b[3]));
        let to = go(all, c);
        let around = |m: [f32; 4]| move |p: Point| {
            let d = go(m, (p.0 - c.0, p.1 - c.1));
            (to.0 + d.0, to.1 + d.1)
        };
        match self.kind {
            Kind::Text | Kind::Step if self.cut.is_none() => {
                self.turn = (self.turn - turns).rem_euclid(4);
                let b = self.bounds();
                let c = mid((b[0], b[1]), (b[2], b[3]));
                self.shift(to.0 - c.0, to.1 - c.1);
            }
            Kind::Text | Kind::Step => {
                let (x, y) = unturn((1.0, 0.0), (-turns).rem_euclid(4));
                self.map(around([x, y, -y, x]));
            }
            Kind::Box | Kind::Ellipse => self.map(around(quarter)),
            _ => self.map(|p| go(all, p)),
        }
    }

    pub fn shift(&mut self, x: f32, y: f32) {
        self.map(|p| (p.0 + x, p.1 + y));
    }

    pub fn grips(&self) -> Vec<(Grip, Point)> {
        let p = &self.points;
        if self.cut.is_none() {
            if self.kind == Kind::Text {
                let (w, h) = self.letters.size;
                // Far from each other, so that both are easy to take at a single line.
                return vec![(Grip::Corner(3), self.in_text((0.0, h))), (Grip::Wide, self.in_text((w, h / 2.0)))];
            }
            if p.len() == 2 && !matches!(self.kind, Kind::Box | Kind::Ellipse) {
                return vec![(Grip::End(0), p[0]), (Grip::End(1), p[1])];
            }
        }
        let [x0, y0, x1, y1] = self.bounds();
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].into_iter().enumerate().map(|(i, p)| (Grip::Corner(i), p)).collect()
    }

    /// Moves a grip to a new place.
    pub fn pull(&mut self, grip: Grip, to: Point) {
        let b = self.bounds();
        match grip {
            Grip::End(i) => {
                if let Some(p) = self.points.get_mut(i) {
                    *p = to;
                }
            }
            Grip::Wide => {
                self.wide = (self.of_text(to).0 * self.size).max(self.size);
                self.fixed = true;
                self.write();
            }
            Grip::Corner(_) if self.kind == Kind::Text && self.cut.is_none() => {
                let k = (self.of_text(to).1 / self.letters.size.1.max(0.1)).max(0.05);
                let size = (self.size * k).clamp(3.0 * self.unit, 400.0 * self.unit);
                self.wide *= size / self.size;
                self.size = size;
                self.write();
            }
            Grip::Corner(_) if self.kind == Kind::Step && self.cut.is_none() => {
                let c = self.points[0];
                self.size = ((to.0 - c.0).abs().max((to.1 - c.1).abs()) * 2.0).clamp(6.0 * self.unit, 400.0 * self.unit);
            }
            Grip::Corner(i) => {
                // The corner on the other side stays.
                let (right, low) = (i == 1 || i == 2, i >= 2);
                let (x, y) = (if right { b[0] } else { b[2] }, if low { b[1] } else { b[3] });
                let least = 2.0 * self.unit;
                let scale = |from: f32, to: f32, stay: f32, up: bool| {
                    let new = if up { (to - stay).max(least) } else { (to - stay).min(-least) };
                    if (from - stay).abs() < 1e-3 { 1.0 } else { new / (from - stay) }
                };
                let kx = scale(if right { b[2] } else { b[0] }, to.0, x, right);
                let ky = scale(if low { b[3] } else { b[1] }, to.1, y, low);
                self.map(|p| (x + (p.0 - x) * kx, y + (p.1 - y) * ky));
            }
        }
    }

    /// The name of the see-through look in a PDF, in percent.
    pub fn percent(&self) -> i32 {
        (self.alpha * 100.0).round().clamp(1.0, 100.0) as i32
    }

    /// The commands that draw this in a PDF. `m` leads from the page of the file to the new page.
    pub fn commands(&self, m: Matrix) -> String {
        let mut t = format!("q {:.6} {:.6} {:.6} {:.6} {:.4} {:.4} cm\n", m[0], m[1], m[2], m[3], m[4], m[5]);
        if self.percent() < 100 {
            t += &format!("/MorphiteInk{} gs\n", self.percent());
        }
        for part in self.parts().iter().filter(|p| !p.segs.is_empty()) {
            let [r, g, b] = [16, 8, 0].map(|s| (part.color >> s & 255) as f32 / 255.0);
            t += &match part.paint {
                Paint::Line(w, round) => format!("{r:.4} {g:.4} {b:.4} RG {w:.4} w {}\n", if round { "1 J 1 j" } else { "2 J 0 j 3 M" }),
                _ => format!("{r:.4} {g:.4} {b:.4} rg\n"),
            };
            for s in &part.segs {
                t += &match s {
                    Seg::Move((x, y)) => format!("{x:.3} {y:.3} m\n"),
                    Seg::Line((x, y)) => format!("{x:.3} {y:.3} l\n"),
                    Seg::Curve(a, b, c) => format!("{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c\n", a.0, a.1, b.0, b.1, c.0, c.1),
                    Seg::Close => "h\n".into(),
                };
            }
            t += match part.paint {
                Paint::Fill => "f\n",
                Paint::Even => "f*\n",
                Paint::Line(..) => "S\n",
            };
        }
        t + "Q\n"
    }
}

/// Builds the shape of an outline for Direct2D.
pub fn geometry(d2d: &ID2D1Factory, segs: &[Seg], paint: Paint) -> Result<ID2D1PathGeometry> {
    let at = |p: Point| Vector2 { X: p.0, Y: p.1 };
    unsafe {
        let shape = d2d.CreatePathGeometry()?;
        let sink = shape.Open()?;
        sink.SetFillMode(if paint == Paint::Even { D2D1_FILL_MODE_ALTERNATE } else { D2D1_FILL_MODE_WINDING });
        let begin = if matches!(paint, Paint::Line(..)) { D2D1_FIGURE_BEGIN_HOLLOW } else { D2D1_FIGURE_BEGIN_FILLED };
        let mut open = false;
        for seg in segs {
            match *seg {
                Seg::Move(p) => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    sink.BeginFigure(at(p), begin);
                    open = true;
                }
                Seg::Line(p) if open => sink.AddLine(at(p)),
                Seg::Curve(a, b, c) if open => sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: at(a), point2: at(b), point3: at(c) }),
                Seg::Close if open => {
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    open = false;
                }
                _ => {}
            }
        }
        if open {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close()?;
        Ok(shape)
    }
}

pub fn stroke_style(d2d: &ID2D1Factory, round: bool) -> Result<ID2D1StrokeStyle> {
    let cap = if round { D2D1_CAP_STYLE_ROUND } else { D2D1_CAP_STYLE_SQUARE };
    let style = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: cap,
        endCap: cap,
        dashCap: cap,
        lineJoin: if round { D2D1_LINE_JOIN_ROUND } else { D2D1_LINE_JOIN_MITER_OR_BEVEL },
        miterLimit: 3.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    unsafe { d2d.CreateStrokeStyle(&style, None) }
}

/// Computes with outlines, without drawing them.
struct Geometry {
    d2d: ID2D1Factory,
    round: ID2D1StrokeStyle,
    sharp: ID2D1StrokeStyle,
}

thread_local! {
    static GEOMETRY: Geometry = Geometry::new().expect("Direct2D is a part of Windows");
}

/// How far an outline may be from the exact one, in points.
const EXACT: f32 = 0.02;

impl Geometry {
    fn new() -> Result<Geometry> {
        let d2d: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        Ok(Geometry { round: stroke_style(&d2d, true)?, sharp: stroke_style(&d2d, false)?, d2d })
    }

    fn touches(&self, part: &Part, at: Point, room: f32) -> Result<bool> {
        let shape = geometry(&self.d2d, &part.segs, part.paint)?;
        let at = Vector2 { X: at.0, Y: at.1 };
        unsafe {
            Ok(match part.paint {
                Paint::Line(w, _) => shape.StrokeContainsPoint(at, w + room * 2.0, &self.round, None, EXACT)?.as_bool(),
                _ => shape.FillContainsPoint(at, None, EXACT)?.as_bool() || shape.StrokeContainsPoint(at, room * 2.0, &self.round, None, EXACT)?.as_bool(),
            })
        }
    }

    /// The area of a line.
    fn widened(&self, segs: &[Seg], width: f32, round: bool) -> Result<ID2D1PathGeometry> {
        let line = geometry(&self.d2d, segs, Paint::Line(width, round))?;
        unsafe {
            let area = self.d2d.CreatePathGeometry()?;
            let sink = area.Open()?;
            line.Widen(width, if round { &self.round } else { &self.sharp }, None, EXACT, &sink)?;
            sink.Close()?;
            Ok(area)
        }
    }

    /// The part without the way of the eraser.
    fn without(&self, part: &Part, from: Point, to: Point, radius: f32) -> Result<Vec<Seg>> {
        if part.segs.is_empty() {
            return Ok(vec![]);
        }
        let area = match part.paint {
            Paint::Line(w, round) => self.widened(&part.segs, w, round)?,
            paint => geometry(&self.d2d, &part.segs, paint)?,
        };
        let to = if from == to { (to.0 + 0.01, to.1) } else { to };
        let eraser = self.widened(&[Seg::Move(from), Seg::Line(to)], radius * 2.0, true)?;
        let list = Rc::new(RefCell::new(vec![]));
        let sink: ID2D1SimplifiedGeometrySink = Collect(list.clone()).into();
        unsafe { area.CombineWithGeometry(&eraser, D2D1_COMBINE_MODE_EXCLUDE, None, EXACT, &sink)? };
        Ok(list.take())
    }
}

/// Receives an outline from Direct2D.
#[implement(ID2D1SimplifiedGeometrySink)]
struct Collect(Rc<RefCell<Vec<Seg>>>);

impl ID2D1SimplifiedGeometrySink_Impl for Collect_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, start: &Vector2, _: D2D1_FIGURE_BEGIN) {
        self.0.borrow_mut().push(Seg::Move((start.X, start.Y)));
    }
    fn AddLines(&self, points: *const Vector2, count: u32) {
        let points = unsafe { std::slice::from_raw_parts(points, count as usize) };
        self.0.borrow_mut().extend(points.iter().map(|p| Seg::Line((p.X, p.Y))));
    }
    fn AddBeziers(&self, curves: *const D2D1_BEZIER_SEGMENT, count: u32) {
        let curves = unsafe { std::slice::from_raw_parts(curves, count as usize) };
        let at = |p: Vector2| (p.X, p.Y);
        self.0.borrow_mut().extend(curves.iter().map(|c| Seg::Curve(at(c.point1), at(c.point2), at(c.point3))));
    }
    fn EndFigure(&self, _: D2D1_FIGURE_END) {
        self.0.borrow_mut().push(Seg::Close);
    }
    fn Close(&self) -> Result<()> {
        Ok(())
    }
}

/// The pixels of one font size while Windows makes the outlines.
const EM: i32 = 1000;

unsafe fn font(look: &Look) -> HFONT {
    let name = HSTRING::from(if look.font.is_empty() { "Segoe UI" } else { &look.font });
    let weight = if look.bold { 700 } else { 400 };
    unsafe { CreateFontW(-EM, 0, 0, 0, weight, look.italic as u32, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, DEFAULT_QUALITY, 0, &name) }
}

/// True if Windows can make outlines with this font. Otherwise it would take another one.
pub fn has_font(name: &str) -> bool {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = font(&Look { font: name.into(), ..Default::default() });
        let old = SelectObject(dc, font.into());
        let mut face = [0u16; 64];
        let n = GetTextFaceW(dc, Some(&mut face)).max(0) as usize;
        let same = String::from_utf16_lossy(&face[..n.min(64)]).trim_end_matches('\0').eq_ignore_ascii_case(name);
        // Fonts made of pixels have no outlines.
        let outlines = GetOutlineTextMetricsW(dc, 0, None) > 0;
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
        same && outlines
    }
}

/// Splits a line where it gets wider than `most`. `x` is the place before each letter and after the last one.
fn wrap(line: &[char], x: &[i32], most: i32) -> Vec<(usize, usize)> {
    let mut rows = vec![];
    let mut from = 0;
    while most > 0 && x[line.len()] - x[from] > most {
        let fits = (from + 1..=line.len()).take_while(|i| x[*i] - x[from] <= most).last().unwrap_or(from + 1);
        // The space at the end of a row may stand over the edge.
        let space = (from + 1..=fits.min(line.len() - 1)).rev().find(|i| line[*i] == ' ').map(|i| i + 1);
        let to = space.unwrap_or(fits);
        if to >= line.len() {
            break;
        }
        rows.push((from, to));
        from = to;
    }
    rows.push((from, line.len()));
    rows
}

/// Turns a text into outlines. Windows takes letters that the font lacks from other fonts.
/// `wide` is where the lines break, or 0. With `fixed`, the text takes this width even if it needs less.
pub fn letters(text: &str, look: &Look, wide: f32, fixed: bool) -> Letters {
    let k = 1.0 / EM as f32;
    let mut made = Letters::default();
    let most = (wide * EM as f32) as i32;
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = font(look);
        let old = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        let mut metrics = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut metrics);
        let high = metrics.tmHeight.max(EM);
        // Each row: its letters, their places, and whether the user ended it.
        let mut rows: Vec<(Vec<char>, Vec<i32>, bool)> = vec![];
        for line in text.split('\n') {
            let chars: Vec<char> = line.chars().take(8000).collect();
            let units: Vec<u16> = line.encode_utf16().take(8000).collect();
            let (mut ends, mut size) = (vec![0i32; units.len()], SIZE::default());
            if !units.is_empty() {
                let _ = GetTextExtentExPointW(dc, PCWSTR(units.as_ptr()), units.len() as i32, 0, None, Some(ends.as_mut_ptr()), &mut size);
            }
            let (mut x, mut unit) = (vec![0], 0);
            for c in &chars {
                unit += c.len_utf16();
                x.push(ends.get(unit - 1).copied().unwrap_or(size.cx));
            }
            let parts = wrap(&chars, &x, most);
            let last = parts.len() - 1;
            for (i, (a, b)) in parts.into_iter().enumerate() {
                rows.push((chars[a..b].to_vec(), x[a..=b].iter().map(|v| v - x[a]).collect(), i == last));
            }
        }
        let width = |r: &(Vec<char>, Vec<i32>, bool)| {
            let end = if r.2 { r.0.len() } else { r.0.iter().rposition(|c| *c != ' ').map_or(0, |i| i + 1) };
            r.1[end]
        };
        let widest = rows.iter().map(&width).max().unwrap_or(0);
        let block = if fixed && most > 0 { most } else { widest };
        let mut bars = vec![];
        for (i, row) in rows.iter().enumerate() {
            let top = i as i32 * high;
            let left = (block - width(row)) * look.align.min(2) as i32 / 2;
            let count = row.0.len() + row.2 as usize;
            made.stops.extend(row.1[..count].iter().map(|x| ((left + x) as f32 * k, top as f32 * k)));
            let units: Vec<u16> = row.0.iter().collect::<String>().encode_utf16().collect();
            if units.is_empty() {
                continue;
            }
            let _ = BeginPath(dc);
            let _ = TextOutW(dc, left, top, &units);
            let _ = EndPath(dc);
            read_path(dc, &mut made.segs);
            let _ = AbortPath(dc);
            bars.push((left as f32 * k, (left + width(row)) as f32 * k, top + metrics.tmAscent));
        }
        // GDI draws these lines, but it leaves them out of the outlines.
        let size = GetOutlineTextMetricsW(dc, 0, None);
        let mut buffer = vec![0u64; size as usize / 8 + 1];
        let lines = if size as usize >= size_of::<OUTLINETEXTMETRICW>() && GetOutlineTextMetricsW(dc, size, Some(buffer.as_mut_ptr().cast())) > 0 {
            let m = &*buffer.as_ptr().cast::<OUTLINETEXTMETRICW>();
            [(m.otmsUnderscorePosition, m.otmsUnderscoreSize), (m.otmsStrikeoutPosition, m.otmsStrikeoutSize as i32)]
        } else {
            [(-100, 60), (260, 60)]
        };
        // They run the same way as the letters, so that they join them.
        let back = area(&made.segs) < 0.0;
        for (x0, x1, base) in bars {
            for ((place, thick), on) in lines.iter().zip([look.under, look.strike]) {
                if on && x1 > x0 {
                    let (y0, y1) = ((base - place) as f32 * k, (base - place + (*thick).max(30)) as f32 * k);
                    let mut p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
                    if back {
                        p.reverse();
                    }
                    made.segs.extend([Seg::Move(p[0]), Seg::Line(p[1]), Seg::Line(p[2]), Seg::Line(p[3]), Seg::Close]);
                }
            }
        }
        made.line = high as f32 * k;
        made.size = (block as f32 * k, rows.len() as f32 * made.line);
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
    }
    made
}

/// The area of an outline. The sign tells which way it runs.
fn area(segs: &[Seg]) -> f32 {
    let (mut sum, mut first, mut last) = (0.0, (0.0, 0.0), (0.0, 0.0));
    for s in segs {
        let next = match *s {
            Seg::Move(p) => {
                (first, last) = (p, p);
                continue;
            }
            Seg::Line(p) | Seg::Curve(_, _, p) => p,
            Seg::Close => first,
        };
        sum += last.0 * next.1 - next.0 * last.1;
        last = next;
    }
    sum
}

unsafe fn read_path(dc: HDC, segs: &mut Vec<Seg>) {
    let k = 1.0 / EM as f32;
    let count = unsafe { GetPath(dc, None, None, 0) }.max(0) as usize;
    let (mut points, mut kinds) = (vec![POINT::default(); count], vec![0u8; count]);
    if count == 0 || unsafe { GetPath(dc, Some(points.as_mut_ptr()), Some(kinds.as_mut_ptr()), count as i32) } != count as i32 {
        return;
    }
    let at = |i: usize| points.get(i).map_or((0.0, 0.0), |p| (p.x as f32 * k, p.y as f32 * k));
    let mut i = 0;
    while i < count {
        match kinds[i] & !1 {
            // The names of these numbers in Windows are PT_MOVETO and PT_BEZIERTO.
            6 => segs.push(Seg::Move(at(i))),
            4 => {
                segs.push(Seg::Curve(at(i), at(i + 1), at(i + 2)));
                i += 2;
            }
            _ => segs.push(Seg::Line(at(i))),
        }
        if kinds.get(i).is_some_and(|k| k & 1 == 1) {
            segs.push(Seg::Close);
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrices() {
        let m = both([0.0, 2.0, -2.0, 0.0, 5.0, 7.0], [1.0, 0.0, 0.0, -1.0, 0.0, 100.0]);
        let p = moved(m, (3.0, 4.0));
        assert_eq!(p, (-3.0, 87.0));
        let back = moved(inverse(m), p);
        assert!((back.0 - 3.0).abs() < 1e-4 && (back.1 - 4.0).abs() < 1e-4 && (scale_of(m) - 2.0).abs() < 1e-9);
    }

    fn plain(text: &str) -> Letters {
        letters(text, &Look::default(), 0.0, false)
    }

    #[test]
    fn text_becomes_outlines() {
        let (one, two) = (plain("Año"), plain("Año\nAño 日本"));
        assert!(one.segs.iter().filter(|s| matches!(s, Seg::Move(_))).count() >= 5, "{one:?}");
        assert!(one.size.0 > 1.0 && one.size.0 < 2.5 && two.size.1 > one.size.1 * 1.9);
        assert_eq!((one.stops.len(), two.stops.len()), (4, 11));
        // The line break belongs to the first line.
        assert!(two.stops[3].1 == 0.0 && two.stops[4] == (0.0, two.line));
        let empty = plain("");
        assert!(empty.segs.is_empty() && empty.size.1 > 1.0 && empty.stops == [(0.0, 0.0)]);
        // An emoji is one letter with two units.
        assert_eq!(plain("a😀b").stops.len(), 4);
    }

    #[test]
    fn styles_and_lines() {
        let look = Look { under: true, strike: true, ..Default::default() };
        let (a, b) = (plain("Hello"), letters("Hello", &look, 0.0, false));
        assert_eq!(b.segs.len(), a.segs.len() + 10);
        assert_eq!(area(&a.segs) < 0.0, area(&b.segs[a.segs.len()..]) < 0.0);
        assert!(letters("Hello", &Look { bold: true, ..Default::default() }, 0.0, false).size.0 > a.size.0);
        let text = "one two three four";
        let rows = letters(text, &Look { align: 2, ..Default::default() }, 4.0, true);
        assert!(rows.size.1 > rows.line * 1.5 && rows.size.0 == 4.0 && rows.stops.len() == text.len() + 1, "{:?}", rows.size);
        // The end of each row is at the right edge.
        assert!((rows.stops.last().unwrap().0 - 4.0).abs() < 0.01 && rows.stops[0].0 > 0.0);
        // A word without a space breaks anywhere, and a narrow text still ends.
        assert!(letters("abcdefghijkl", &look, 0.1, true).size.1 > 11.0);
        assert!(has_font("Arial") && !has_font("No such font"));
    }

    fn ink(kind: Kind, points: &[Point]) -> Ink {
        Ink { kind, size: 2.0, round: 1.0, alpha: 1.0, unit: 1.0, points: points.to_vec(), ..Default::default() }
    }

    #[test]
    fn the_eraser_finds_drawings() {
        assert!(ink(Kind::Pen, &[(0.0, 0.0), (10.0, 0.0)]).touches((5.0, 2.0), 1.5));
        assert!(!ink(Kind::Pen, &[(0.0, 0.0), (10.0, 0.0)]).touches((5.0, 4.0), 1.5));
        let mut b = ink(Kind::Box, &[(50.0, 50.0), (0.0, 0.0)]);
        assert!(!b.touches((25.0, 25.0), 1.0) && b.touches((50.0, 25.0), 1.0));
        b.fill = true;
        assert!(b.touches((25.0, 25.0), 1.0));
        assert!(ink(Kind::Ellipse, &[(0.0, 0.0), (50.0, 50.0)]).touches((25.0, 0.0), 1.0));
        assert!(!ink(Kind::Ellipse, &[(0.0, 0.0), (50.0, 50.0)]).touches((2.0, 2.0), 1.0));
        assert!(ink(Kind::Step, &[(10.0, 10.0)]).touches((10.5, 10.0), 0.1));
        // On a page that was turned to the right, the text runs up on the page of the file.
        let mut t = Ink { turn: 1, size: 20.0, text: "Text".into(), ..ink(Kind::Text, &[(50.0, 50.0)]) };
        t.write();
        assert!(t.touches((55.0, 35.0), 0.0) && !t.touches((55.0, 55.0), 0.0));
    }

    #[test]
    fn the_eraser_cuts() {
        for round in [0.0, 0.5, 1.0] {
            let mut line = Ink { round, ..ink(Kind::Line, &[(0.0, 0.0), (100.0, 0.0)]) };
            assert!(!line.erase((50.0, 20.0), (60.0, 20.0), 5.0) && line.cut.is_none());
            assert!(line.erase((50.0, -20.0), (50.0, 20.0), 5.0));
            assert!(line.touches((40.0, 0.0), 0.1) && !line.touches((50.0, 0.0), 0.1) && line.touches((60.0, 0.0), 0.1), "{round}");
            line.shift(0.0, 100.0);
            assert!(line.touches((40.0, 100.0), 0.1) && !line.gone());
            line.erase((-10.0, 100.0), (110.0, 100.0), 5.0);
            assert!(line.gone());
        }
        let mut t = Ink { size: 20.0, text: "OO".into(), ..ink(Kind::Text, &[(0.0, 0.0)]) };
        t.write();
        // The middle of a letter is empty, so nothing goes away there.
        let (w, h) = (t.letters.size.0 * 20.0, t.letters.size.1 * 20.0);
        assert!(!t.erase((w * 0.25, h * 0.55), (w * 0.25, h * 0.55), 0.5));
        assert!(t.erase((0.0, h * 0.55), (w / 2.0, h * 0.55), 3.0));
        // The hole of the other letter stays a hole.
        assert!(!t.touches((w * 0.75, h * 0.55), 0.5) && t.commands([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).contains("f*"));
    }

    #[test]
    fn arrows_end_in_one_tip() {
        for round in [0.0, 0.02, 0.1, 0.5, 0.9] {
            let a = Ink { size: 10.0, round, ..ink(Kind::Arrow, &[(0.0, 0.0), (100.0, 0.0)]) };
            // The corners of the shaft stay inside, and the tip is there.
            assert!(!a.touches((103.0, 4.7), 0.01) && !a.touches((103.0, -4.7), 0.01), "{round}");
            assert!(a.touches((104.5, 0.0), 0.01) && a.touches((99.0, 4.0), 0.01), "{round}");
        }
    }

    #[test]
    fn grips_change_the_size() {
        let mut b = ink(Kind::Box, &[(10.0, 10.0), (30.0, 40.0)]);
        b.pull(Grip::Corner(0), (0.0, 20.0));
        assert_eq!(b.bounds(), [0.0, 20.0, 30.0, 40.0]);
        // A corner does not pass the other side.
        b.pull(Grip::Corner(2), (-50.0, 90.0));
        assert_eq!(b.bounds(), [0.0, 20.0, 2.0, 90.0]);
        let mut t = Ink { size: 10.0, wide: 500.0, text: "some words here".into(), ..ink(Kind::Text, &[(0.0, 0.0)]) };
        t.write();
        let (w, h) = (t.letters.size.0 * 10.0, t.letters.size.1 * 10.0);
        t.pull(Grip::Corner(3), (0.0, h * 2.0));
        assert!((t.size - 20.0).abs() < 0.1 && t.letters.size.1 == t.letters.line);
        t.pull(Grip::Wide, (w, 0.0));
        assert!(t.fixed && t.letters.size.1 > t.letters.line * 1.5);
        let mut a = ink(Kind::Arrow, &[(0.0, 0.0), (10.0, 0.0)]);
        a.pull(Grip::End(1), (5.0, 5.0));
        assert_eq!((a.points[1], a.parts().len()), ((5.0, 5.0), 1));
    }

    #[test]
    fn brush_and_slanted_pen() {
        let make = |kind, points: &[Point]| Ink { kind, points: points.to_vec(), size: 10.0, round: 1.0, alpha: 1.0, unit: 1.0, ..Default::default() };
        // The brush is wide in the middle and thin at its ends.
        let brush = make(Kind::Brush, &[(0.0, 0.0), (100.0, 0.0)]);
        assert!(brush.touches((50.0, 4.8), 0.01) && !brush.touches((50.0, 5.2), 0.01));
        assert!(brush.touches((1.0, 0.5), 0.01) && !brush.touches((1.0, 3.0), 0.01));
        // The tip of the other pen is thin upward to the right and wide downward to the right.
        let (up, down) = (make(Kind::Nib, &[(0.0, 100.0), (100.0, 0.0)]), make(Kind::Nib, &[(0.0, 0.0), (100.0, 100.0)]));
        assert!(!up.touches((52.0, 52.0), 0.01) && down.touches((52.0, 48.0), 0.01));
        // A click leaves a spot, and a way back over itself has no holes.
        for kind in [Kind::Brush, Kind::Nib] {
            assert!(make(kind, &[(5.0, 5.0)]).touches((5.0, 5.0), 0.01));
            let mut back = make(kind, &[(0.0, 0.0), (60.0, 0.0), (0.0, 1.0), (60.0, 2.0)]);
            assert!((10..50).all(|x| back.touches((x as f32, 1.0), 0.01)));
            assert!(back.erase((30.0, -20.0), (30.0, 20.0), 3.0) && !back.touches((30.0, 1.0), 0.01) && back.touches((20.0, 1.0), 0.01));
        }
    }
}
