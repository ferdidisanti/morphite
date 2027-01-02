//! What the user draws and writes on the pages of a merge. The window and the PDF use the same outlines,
//! so the preview shows exactly what the new file gets.

use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Pen,
    Marker,
    Text,
    Box,
}

/// A piece of an outline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seg {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

/// The outline of a text for a font size of 1.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Letters {
    pub segs: Vec<Seg>,
    pub size: Point,
    /// Where the next letter goes: the upper end of the caret.
    pub caret: Point,
}

/// One drawing on a page of a file. All numbers are points on that page as a reader shows it,
/// from its upper left corner, before the user turned it.
#[derive(Clone, PartialEq, Debug)]
pub struct Ink {
    /// The page of the file, from 0.
    pub page: usize,
    pub kind: Kind,
    /// 0xRRGGBB.
    pub color: u32,
    /// The width of the line, or the size of the font.
    pub size: f32,
    /// The way of the pen, two corners of a box, or the upper left corner of a text.
    pub points: Vec<Point>,
    pub text: String,
    pub letters: Letters,
    /// The quarter turns that the page had when the text was written, so that it reads upright then.
    pub turn: i32,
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

impl Ink {
    pub fn alpha(&self) -> f32 {
        if self.kind == Kind::Marker { 0.4 } else { 1.0 }
    }

    /// Letters are filled. Everything else is a line.
    pub fn filled(&self) -> bool {
        self.kind == Kind::Text
    }

    /// A place in the text, for a font size of 1, as a point of the page.
    pub fn in_text(&self, (x, y): Point) -> Point {
        let from = self.points.first().copied().unwrap_or_default();
        let (x, y) = unturn((x * self.size, y * self.size), self.turn);
        (from.0 + x, from.1 + y)
    }

    pub fn segs(&self) -> Vec<Seg> {
        let p = &self.points;
        let Some(first) = p.first().copied() else { return vec![] };
        let last = p[p.len() - 1];
        match self.kind {
            Kind::Text => {
                let at = |p| self.in_text(p);
                let seg = |s: &Seg| match *s {
                    Seg::Move(p) => Seg::Move(at(p)),
                    Seg::Line(p) => Seg::Line(at(p)),
                    Seg::Curve(a, b, c) => Seg::Curve(at(a), at(b), at(c)),
                    Seg::Close => Seg::Close,
                };
                self.letters.segs.iter().map(seg).collect()
            }
            Kind::Box => vec![Seg::Move(first), Seg::Line((last.0, first.1)), Seg::Line(last), Seg::Line((first.0, last.1)), Seg::Close],
            // A click leaves a dot. The line needs a length for its round ends.
            _ if p.len() == 1 => vec![Seg::Move(first), Seg::Line((first.0 + 0.01, first.1))],
            _ => {
                let mid = |a: Point, b: Point| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                let mut all = vec![Seg::Move(first), Seg::Line(mid(first, p[1]))];
                for w in p.windows(3) {
                    // A curve with one handle, written with two.
                    let (a, h, b) = (mid(w[0], w[1]), w[1], mid(w[1], w[2]));
                    let pull = |e: Point| (e.0 + (h.0 - e.0) * 2.0 / 3.0, e.1 + (h.1 - e.1) * 2.0 / 3.0);
                    all.push(Seg::Curve(pull(a), pull(b), b));
                }
                all.push(Seg::Line(last));
                all
            }
        }
    }

    /// True if this place touches the drawing. `room` is the distance that still counts.
    pub fn touches(&self, at: Point, room: f32) -> bool {
        let near = |a: Point, b: Point| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((at.0 - a.0) * dx + (at.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
            (at.0 - a.0 - dx * t).hypot(at.1 - a.1 - dy * t) <= self.size / 2.0 + room
        };
        let Some(first) = self.points.first().copied() else { return false };
        match self.kind {
            Kind::Text => {
                let (x, y) = unturn((at.0 - first.0, at.1 - first.1), -self.turn);
                let (w, h) = (self.letters.size.0 * self.size, self.letters.size.1 * self.size);
                x >= -room && y >= -room && x <= w + room && y <= h + room
            }
            Kind::Box => {
                let last = self.points[self.points.len() - 1];
                let corners = [first, (last.0, first.1), last, (first.0, last.1), first];
                corners.windows(2).any(|w| near(w[0], w[1]))
            }
            _ if self.points.len() == 1 => near(first, first),
            _ => self.points.windows(2).any(|w| near(w[0], w[1])),
        }
    }

    /// The commands that draw this in a PDF. `m` leads from the page of the file to the new page.
    pub fn commands(&self, m: Matrix) -> String {
        let [r, g, b] = [16, 8, 0].map(|s| (self.color >> s & 255) as f32 / 255.0);
        let mut t = format!("q {:.6} {:.6} {:.6} {:.6} {:.4} {:.4} cm\n", m[0], m[1], m[2], m[3], m[4], m[5]);
        if self.kind == Kind::Marker {
            t += "/MorphiteMarker gs\n";
        }
        t += &if self.filled() { format!("{r:.4} {g:.4} {b:.4} rg\n") } else { format!("{r:.4} {g:.4} {b:.4} RG {:.4} w 1 J 1 j\n", self.size) };
        for s in self.segs() {
            t += &match s {
                Seg::Move((x, y)) => format!("{x:.3} {y:.3} m\n"),
                Seg::Line((x, y)) => format!("{x:.3} {y:.3} l\n"),
                Seg::Curve(a, b, c) => format!("{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c\n", a.0, a.1, b.0, b.1, c.0, c.1),
                Seg::Close => "h\n".into(),
            };
        }
        t + if self.filled() { "f Q\n" } else { "S Q\n" }
    }
}

/// The pixels of one font size while Windows makes the outlines.
const EM: i32 = 1000;

/// Turns a text into outlines with the Windows font. Windows takes letters that the font lacks from other fonts.
pub fn letters(text: &str) -> Letters {
    let k = 1.0 / EM as f32;
    let mut made = Letters::default();
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = CreateFontW(-EM, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, DEFAULT_QUALITY, 0, w!("Segoe UI"));
        let old = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        let mut metrics = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut metrics);
        let high = metrics.tmHeight.max(EM);
        for (i, line) in text.split('\n').enumerate() {
            let wide: Vec<u16> = line.encode_utf16().collect();
            let mut size = Default::default();
            let top = i as i32 * high;
            if !wide.is_empty() {
                let _ = GetTextExtentPoint32W(dc, &wide, &mut size);
                let _ = BeginPath(dc);
                let _ = TextOutW(dc, 0, top, &wide);
                let _ = EndPath(dc);
                let count = GetPath(dc, None, None, 0).max(0) as usize;
                let (mut points, mut kinds) = (vec![Default::default(); count], vec![0u8; count]);
                if count > 0 && GetPath(dc, Some(points.as_mut_ptr()), Some(kinds.as_mut_ptr()), count as i32) == count as i32 {
                    let at = |i: usize| points.get(i).map_or((0.0, 0.0), |p: &windows::Win32::Foundation::POINT| (p.x as f32 * k, p.y as f32 * k));
                    let mut i = 0;
                    while i < count {
                        match kinds[i] & !1 {
                            // The names of these numbers in Windows are PT_MOVETO and PT_BEZIERTO.
                            6 => made.segs.push(Seg::Move(at(i))),
                            4 => {
                                made.segs.push(Seg::Curve(at(i), at(i + 1), at(i + 2)));
                                i += 2;
                            }
                            _ => made.segs.push(Seg::Line(at(i))),
                        }
                        if kinds.get(i).is_some_and(|k| k & 1 == 1) {
                            made.segs.push(Seg::Close);
                        }
                        i += 1;
                    }
                }
                let _ = AbortPath(dc);
            }
            made.caret = (size.cx as f32 * k, top as f32 * k);
            made.size = (made.size.0.max(made.caret.0), (top + high) as f32 * k);
        }
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
    }
    made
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

    #[test]
    fn text_becomes_outlines() {
        let (one, two) = (letters("Año"), letters("Año\nAño 日本"));
        assert!(one.segs.iter().filter(|s| matches!(s, Seg::Move(_))).count() >= 5, "{one:?}");
        assert!(one.size.0 > 1.0 && one.size.0 < 2.5 && two.size.1 > one.size.1 * 1.9 && two.caret.0 > one.caret.0 + 1.0);
        let high = one.segs.iter().filter_map(|s| if let Seg::Move(p) = s { Some(p.1) } else { None }).fold(0.0f32, f32::max);
        assert!(high < one.size.1 && letters("").segs.is_empty() && letters("").size.1 > 1.0);
    }

    #[test]
    fn the_eraser_finds_drawings() {
        let ink = |kind, points: &[Point]| Ink { page: 0, kind, color: 0, size: 2.0, points: points.to_vec(), text: String::new(), letters: Letters { size: (10.0, 1.0), ..Default::default() }, turn: 0 };
        assert!(ink(Kind::Pen, &[(0.0, 0.0), (10.0, 0.0)]).touches((5.0, 2.0), 1.5));
        assert!(!ink(Kind::Pen, &[(0.0, 0.0), (10.0, 0.0)]).touches((5.0, 4.0), 1.5));
        assert!(!ink(Kind::Box, &[(0.0, 0.0), (50.0, 50.0)]).touches((25.0, 25.0), 1.0));
        assert!(ink(Kind::Text, &[(5.0, 5.0)]).touches((20.0, 6.0), 0.0));
        // On a page that was turned to the right, the text runs up on the page of the file.
        assert!(Ink { turn: 1, ..ink(Kind::Text, &[(50.0, 50.0)]) }.touches((51.0, 35.0), 0.0));
    }
}
