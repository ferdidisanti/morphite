//! Drawing with Direct2D on the CPU. No GPU device is created, which keeps memory use low.
//! A canvas only notes what to draw. Then the window draws the areas that differ from its last picture.

mod list;
mod screen;

use crate::engine::ink::{Matrix, Paint, Part, Seg};
use list::{Area, Image, List, Mark, Step, What};
use screen::Screen;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write;
use std::hash::Hash;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::core::{HSTRING, Result, w};
use windows_numerics::Matrix3x2;

/// Red, green, blue and alpha, each 0 to 1.
#[derive(Clone, Copy, PartialEq)]
pub struct Color(pub f32, pub f32, pub f32, pub f32);

impl Color {
    pub const fn rgb(v: u32) -> Color {
        Color((v >> 16 & 255) as f32 / 255.0, (v >> 8 & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0)
    }

    pub const fn alpha(self, a: f32) -> Color {
        Color(self.0, self.1, self.2, a)
    }

    /// Moves this color towards `to` by `k`, from 0 to 1.
    pub fn mix(self, to: Color, k: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * k;
        Color(m(self.0, to.0), m(self.1, to.1), m(self.2, to.2), self.3)
    }

    /// How bright the color looks, 0 to 1.
    /// The same with the alpha.
    pub fn blend(self, to: Color, k: f32) -> Color {
        self.mix(to, k).alpha(self.3 + (to.3 - self.3) * k)
    }

    pub fn brightness(self) -> f32 {
        0.299 * self.0 + 0.587 * self.1 + 0.114 * self.2
    }

    fn d2d(&self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }

    /// Black or white, whichever is easier to read on this color.
    pub fn contrast(self) -> Color {
        if self.brightness() > 0.55 { Color(0.07, 0.07, 0.09, 1.0) } else { Color(1.0, 0.985, 0.96, 1.0) }
    }
}

/// The colors and shapes that the user chose.
#[derive(Clone, Copy)]
pub struct Theme {
    pub base: Color,
    pub accent: Color,
    pub ink: Color,
    /// Opacity of panels.
    pub panel: f32,
    pub radius: f32,
    pub borders: bool,
}

impl Theme {
    pub fn ink(&self, alpha: f32) -> Color {
        self.ink.alpha(alpha)
    }

    pub fn dark(&self) -> bool {
        self.base.brightness() <= 0.55
    }

    /// A status color, made darker on a light background.
    pub fn status(&self, c: Color) -> Color {
        if self.dark() { c } else { c.mix(Color(0.0, 0.0, 0.0, 1.0), 0.4) }
    }
}

/// A value on its way to another one.
struct Glide {
    now: f32,
    to: f32,
    at: Instant,
    /// The picture that drew it last.
    seen: u32,
}

/// Everything that moves in the windows.
#[derive(Default)]
pub struct Motion {
    glides: HashMap<(isize, u64), Glide>,
    window: isize,
    picture: u32,
    /// Something has not arrived, so the window needs another picture.
    moving: bool,
    /// Everything jumps to its place.
    pub off: bool,
}

/// How long a value needs for about two thirds of its way.
const PACE: f32 = 0.055;

impl Motion {
    fn step(&mut self, key: u64, to: f32) -> f32 {
        let (time, picture, off) = (Instant::now(), self.picture, self.off);
        // What is new stands in its place at once.
        let g = self.glides.entry((self.window, key)).or_insert(Glide { now: to, to, at: time, seen: picture });
        if g.to != to {
            // It starts now, and not when it was drawn last.
            (g.to, g.at) = (to, time);
        } else {
            let part = 1.0 - (-(time - g.at).as_secs_f32() / PACE).exp();
            g.now += (to - g.now) * part;
            g.at = time;
        }
        if off || (g.now - to).abs() < 0.004 {
            g.now = to;
        }
        g.seen = picture;
        self.moving |= g.now != to;
        g.now
    }

    /// Forgets what the last picture of this window did not show.
    fn end(&mut self) {
        let (window, picture) = (self.window, self.picture);
        self.glides.retain(|k, g| k.0 != window || g.seen == picture);
    }
}

/// The font settings.
#[derive(Clone, PartialEq, Default)]
pub struct Look {
    /// Empty for the Windows font.
    pub family: String,
    pub size: f32,
    /// 0 is light, 1 is normal, 2 is strong.
    pub weight: i32,
}

pub use crate::engine::preview::Pixels as Backdrop;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }

    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Regular,
    Medium,
    Icon,
}

/// The blurred picture of a window.
struct Frost {
    at: Instant,
    /// The blur and the size of the window.
    key: (f32, i32, i32),
    /// Stands for everything that was behind it.
    from: u64,
    number: u32,
    picture: Backdrop,
}

/// More sizes of texts than this are kept only while they are in use.
const SIZES: usize = 1500;

pub struct Gfx {
    write: IDWriteFactory,
    fonts: HashMap<u64, IDWriteTextFormat>,
    default_family: HSTRING,
    text_family: HSTRING,
    icon_family: HSTRING,
    look: Look,
    /// Counts the changes of the look. Texts from before one do not count as the same.
    looks: u64,
    pub motion: RefCell<Motion>,
    screen: Screen,
    /// The steps of the last picture. Only its memory is used again.
    list: List,
    /// Widths of lines and heights of paragraphs, with the picture that used them last.
    sizes: HashMap<u64, (f32, u32)>,
    /// How high the cards of the options were the last time.
    heights: HashMap<i32, f32>,
    /// Counts the pictures that came from other threads.
    loaded: u64,
    frost: Option<Frost>,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            write.GetSystemFontCollection(&mut fonts, false)?;
            // The first names exist on Windows 11 only.
            let pick = |names: [&str; 2]| {
                let found = fonts.as_ref().is_some_and(|f| {
                    let (mut index, mut exists) = (0, Default::default());
                    f.FindFamilyName(&HSTRING::from(names[0]), &mut index, &mut exists).is_ok() && exists.as_bool()
                });
                HSTRING::from(names[if found { 0 } else { 1 }])
            };
            let text_family = pick(["Segoe UI Variable Text", "Segoe UI"]);
            let icon_family = pick(["Segoe Fluent Icons", "Segoe MDL2 Assets"]);
            let look = Look { size: 1.0, weight: 1, ..Default::default() };
            let default_family = text_family.clone();
            Ok(Gfx {
                write,
                fonts: HashMap::new(),
                default_family,
                text_family,
                icon_family,
                look,
                looks: 0,
                motion: Default::default(),
                screen: Screen::new(d2d)?,
                list: List::default(),
                sizes: HashMap::new(),
                heights: HashMap::new(),
                loaded: 0,
                frost: None,
            })
        }
    }

    pub fn set_look(&mut self, look: Look) {
        if self.look != look {
            self.fonts.clear();
            self.sizes.clear();
            self.screen.forget_texts();
            self.text_family =
                if look.family.is_empty() { self.default_family.clone() } else { HSTRING::from(&look.family) };
            self.look = look;
            self.looks += 1;
        }
    }

    /// The names of all installed fonts, sorted.
    pub fn families(&self) -> Vec<String> {
        let mut names = vec![];
        unsafe {
            let mut fonts = None;
            let _ = self.write.GetSystemFontCollection(&mut fonts, false);
            let Some(fonts) = fonts else { return names };
            for i in 0..fonts.GetFontFamilyCount() {
                let name = || -> Result<String> {
                    let list = fonts.GetFontFamily(i)?.GetFamilyNames()?;
                    let (mut at, mut exists) = (0, Default::default());
                    list.FindLocaleName(w!("en-us"), &mut at, &mut exists)?;
                    let at = if exists.as_bool() { at } else { 0 };
                    let mut text = vec![0; list.GetStringLength(at)? as usize + 1];
                    list.GetString(at, &mut text)?;
                    text.pop();
                    Ok(String::from_utf16_lossy(&text))
                };
                names.extend(name());
            }
        }
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// Call this when a picture arrives. A new one can lie at the same place in the memory as an old one.
    pub fn picture_arrived(&mut self) {
        self.loaded += 1;
    }

    /// Frees the memory of a window that nobody sees.
    pub fn release(&mut self, hwnd: HWND) {
        self.screen.release(hwnd.0 as isize);
    }

    /// `other` is the name of another font. The number stands for everything that the format depends on.
    fn format(&mut self, other: Option<&str>, font: Font, size: f32, align: Align, wrap: bool) -> Result<(IDWriteTextFormat, Mark)> {
        let mut key = Mark::new(self.looks).add((size * 10.0) as u64).text(other.unwrap_or_default());
        (font, align, wrap).hash(&mut key);
        if let Some(f) = self.fonts.get(&key.done()) {
            return Ok((f.clone(), key));
        }
        // The list of all fonts would keep one for each name.
        if self.fonts.len() > 200 {
            self.fonts.clear();
        }
        unsafe {
            let other = other.map(HSTRING::from);
            let family = if font == Font::Icon { &self.icon_family } else { other.as_ref().unwrap_or(&self.text_family) };
            let weight = match (font, self.look.weight) {
                (Font::Icon, _) => 400,
                (Font::Regular, w) => 300 + 100 * w,
                (Font::Medium, w) => 450 + 75 * w,
            };
            let f = self.write.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                if font == Font::Icon { size } else { size * self.look.size },
                w!("en-us"),
            )?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if wrap {
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            } else {
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let dots = self.write.CreateEllipsisTrimmingSign(&f)?;
                let cut = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                f.SetTrimming(&cut, &dots)?;
            }
            self.fonts.insert(key.done(), f.clone());
            Ok((f, key))
        }
    }

    /// The width of one line of text.
    pub fn measure(&mut self, text: &str, font: Font, size: f32) -> f32 {
        self.size_of(text, font, size, None)
    }

    /// The width of a line, or the height of a paragraph that is `wide`.
    fn size_of(&mut self, text: &str, font: Font, size: f32, wide: Option<f32>) -> f32 {
        let Ok((format, key)) = self.format(None, font, size, Align::Left, wide.is_some()) else { return 0.0 };
        let picture = self.motion.get_mut().picture;
        let key = key.nums(&[wide.unwrap_or(-1.0)]).text(text).done();
        if let Some((found, used)) = self.sizes.get_mut(&key) {
            *used = picture;
            return *found;
        }
        let letters: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        let (w, h) = wide.map_or((10000.0, 100.0), |w| (w, 1000.0));
        unsafe {
            if let Ok(layout) = self.write.CreateTextLayout(&letters, &format, w, h) {
                let _ = layout.GetMetrics(&mut m);
            }
        }
        let found = if wide.is_some() { m.height } else { m.widthIncludingTrailingWhitespace };
        self.sizes.insert(key, (found, picture));
        found
    }

    /// Draws the window content off screen, then copies what changed to the window with its transparency.
    /// Returns true if something still moves, so that the window needs another picture soon.
    pub fn paint(&mut self, hwnd: HWND, scale: f32, theme: Theme, draw: impl FnOnce(&mut Canvas)) -> bool {
        let m = self.motion.get_mut();
        (m.window, m.picture, m.moving) = (hwnd.0 as isize, m.picture.wrapping_add(1), false);
        let picture = m.picture;
        let (mut ps, mut client) = (PAINTSTRUCT::default(), RECT::default());
        unsafe {
            BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
        }
        let size = (client.right, client.bottom);
        if size.0 > 0 && size.1 > 0 {
            let all = Area::new(0, 0, size.0, size.1);
            let mut list = std::mem::take(&mut self.list);
            list.clear();
            let (w, h) = (size.0 as f32 / scale, size.1 as f32 / scale);
            let mut canvas = Canvas { gfx: self, list: list.into(), clips: vec![].into(), clip: all.into(), hwnd, size, blind: false, partial: false, w, h, scale, t: theme };
            draw(&mut canvas);
            let list = canvas.list.into_inner();
            // Windows adds the area that it lost itself to the one that `redraw` asks for.
            let lost = ps.rcPaint;
            let lost = if (lost.right, lost.bottom) == (1, 1) { Area::new(0, 0, 0, 0) } else { Area::new(lost.left, lost.top, lost.right, lost.bottom) };
            let _ = self.screen.show(hwnd, size, scale, &list, &self.write, lost);
            self.list = list;
        }
        if self.sizes.len() > SIZES {
            self.sizes.retain(|_, s| s.1 == picture);
        }
        let m = self.motion.get_mut();
        m.end();
        m.moving
    }
}

/// Asks for a new picture of the window. The pixels that are there stay valid.
pub fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), Some(&RECT { left: 0, top: 0, right: 1, bottom: 1 }), false);
    }
}

/// The drawing area of one window. All numbers are in pixels at 100% zoom.
pub struct Canvas<'a> {
    gfx: &'a mut Gfx,
    list: RefCell<List>,
    /// The clips around the one that counts now.
    clips: RefCell<Vec<Area>>,
    clip: Cell<Area>,
    hwnd: HWND,
    /// The size of the window in its own pixels.
    size: (i32, i32),
    /// Nothing that is drawn now will be seen.
    blind: bool,
    /// A part of this picture was hidden, so its pixels are not complete.
    partial: bool,
    pub w: f32,
    pub h: f32,
    scale: f32,
    pub t: Theme,
}

impl Canvas<'_> {
    /// Starts or ends a part that something covers later. Its layout runs, but it costs no time to draw.
    pub fn hide(&mut self, on: bool) {
        if on {
            self.clip(rect(0.0, 0.0, 0.0, 0.0));
        } else {
            self.unclip();
        }
        self.blind = on;
        self.partial = true;
    }

    /// True while the last blurred picture still counts.
    pub fn frosted(&self, blur: f32) -> bool {
        let key = (blur, self.size.0, self.size.1);
        self.gfx.frost.as_ref().is_some_and(|f| f.key == key && f.at.elapsed() < Duration::from_millis(400))
    }

    /// Notes one step. `r` holds everything that it can touch, and `mark` stands for how it looks.
    fn note(&self, r: Rect, mark: Mark, what: impl FnOnce(&mut List) -> What) {
        let (whole, clip) = (Area::around(r, self.scale), self.clip.get());
        let bounds = whole.cut(clip);
        if self.blind || bounds.empty() {
            return;
        }
        let mut list = self.list.borrow_mut();
        let what = what(&mut list);
        list.steps.push(Step { what, bounds, clip, mark: mark.done() });
    }

    /// Starts or ends a part that only finds out how high it is. Returns what was on before.
    pub fn blind(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.blind, on)
    }

    /// How high a part of the window was the last time.
    pub fn height(&self, key: i32) -> Option<f32> {
        self.gfx.heights.get(&key).copied()
    }

    pub fn set_height(&mut self, key: i32, h: f32) {
        self.gfx.heights.insert(key, h);
    }

    /// The value on its way to `to`. The same `key` always means the same thing in this window.
    pub fn ease(&self, key: impl std::fmt::Debug, to: f32) -> f32 {
        let mut hash = Mark::new(0);
        let _ = write!(hash, "{key:?}");
        self.gfx.motion.borrow_mut().step(hash.done(), to)
    }

    /// The same for something that is on or off, from 0 to 1.
    pub fn ease_on(&self, key: impl std::fmt::Debug, on: bool) -> f32 {
        self.ease(key, on as u8 as f32)
    }

    /// Fills an area with a color that becomes another one on the way down.
    pub fn shade(&self, r: Rect, radius: f32, top: Color, bottom: Color) {
        self.note(r, Mark::new(1).rect(r).nums(&[radius]).color(top).color(bottom), |_| What::Shade { shape: r, radius, top, bottom });
    }

    /// A soft light. `w` and `h` are its half width and height.
    pub fn glow(&self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        let at = rect(x, y, w, h);
        self.note(rect(x - w, y - h, w * 2.0, h * 2.0), Mark::new(2).rect(at).color(c), |_| What::Glow { at, color: c });
    }

    /// Fills a drawing. The points are around `x` and `y`.
    pub fn solid(&self, x: f32, y: f32, points: &[(f32, f32)], c: Color) {
        self.polygon(x, y, points, true, Paint::Fill, c);
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        self.note(r, Mark::new(3).rect(r).nums(&[radius]).color(c), |_| What::Fill { shape: r, radius, color: c });
    }

    pub fn stroke(&self, r: Rect, radius: f32, c: Color) {
        self.edge(r, radius, c, false);
    }

    /// A dashed outline.
    pub fn dashes(&self, r: Rect, radius: f32, c: Color) {
        self.edge(r, radius, c, true);
    }

    fn edge(&self, r: Rect, radius: f32, c: Color, dashed: bool) {
        // A line around a shape of no size still has its own width.
        let around = r.inset(-1.0, -1.0);
        self.note(around, Mark::new(4 + dashed as u64).rect(r).nums(&[radius]).color(c), |_| What::Edge { shape: r.inset(0.5, 0.5), radius, color: c, dashed });
    }

    /// Connected lines with round ends.
    pub fn lines(&self, points: &[(f32, f32)], width: f32, c: Color) {
        let mark = points.iter().fold(Mark::new(6).nums(&[width]).color(c), |m, p| m.nums(&[p.0, p.1]));
        self.note(around(points.iter().copied(), width / 2.0), mark, |list| {
            let start = list.points.len();
            list.points.extend(points);
            What::Lines { points: start..list.points.len(), width, color: c }
        });
    }

    /// Draws a part of a drawing after `m` moved it.
    pub fn outline(&self, part: &Part, m: Matrix, c: Color) {
        self.path(&part.segs, part.paint, m, c);
    }

    fn path(&self, segs: &[Seg], paint: Paint, m: Matrix, c: Color) {
        let [m11, m12, m21, m22, dx, dy] = m.map(|v| v as f32);
        let way = Matrix3x2 { M11: m11, M12: m12, M21: m21, M22: m22, M31: dx, M32: dy };
        let (kind, width) = match paint {
            Paint::Fill => (7, 0.0),
            Paint::Even => (8, 0.0),
            Paint::Line(width, round) => (9 + round as u64, width),
        };
        let mark = Mark::new(kind).nums(&[width, m11, m12, m21, m22, dx, dy]).color(c);
        let mark = segs.iter().fold(mark, |mark, seg| match *seg {
            Seg::Move(p) => mark.add(1).nums(&[p.0, p.1]),
            Seg::Line(p) => mark.nums(&[p.0, p.1]),
            Seg::Curve(p, q, r) => mark.add(2).nums(&[p.0, p.1, q.0, q.1, r.0, r.1]),
            Seg::Close => mark.add(3),
        });
        // A curve stays between its points.
        let points = segs.iter().flat_map(|seg| match *seg {
            Seg::Move(p) | Seg::Line(p) => [p, p, p],
            Seg::Curve(p, q, r) => [p, q, r],
            Seg::Close => [match segs[0] { Seg::Move(p) | Seg::Line(p) | Seg::Curve(p, ..) => p, Seg::Close => (0.0, 0.0) }; 3],
        });
        let moved = points.map(|(x, y)| (x * m11 + y * m21 + dx, x * m12 + y * m22 + dy));
        // A sharp corner can go 3 times as far as half the width.
        let far = width * 1.5 * (m11.hypot(m12)).max(m21.hypot(m22));
        self.note(around(moved, far), mark, |list| {
            let start = list.segs.len();
            list.segs.extend(segs);
            What::Outline { segs: start..list.segs.len(), paint, way, color: c }
        });
    }

    fn polygon(&self, x: f32, y: f32, points: &[(f32, f32)], closed: bool, paint: Paint, c: Color) {
        let mut segs = vec![Seg::Move(points[0])];
        segs.extend(points[1..].iter().map(|p| Seg::Line(*p)));
        if closed {
            segs.push(Seg::Close);
        }
        self.path(&segs, paint, [1.0, 0.0, 0.0, 1.0, x as f64, y as f64], c);
    }

    /// A closed or open drawing for a button. The points are around `x` and `y`.
    pub fn sketch(&self, x: f32, y: f32, points: &[(f32, f32)], closed: bool, width: f32, c: Color) {
        self.polygon(x, y, points, closed, Paint::Line(width, true), c);
    }

    /// The edge of a circle.
    pub fn ring(&self, x: f32, y: f32, radius: f32, width: f32, c: Color) {
        let far = radius + width / 2.0;
        self.note(rect(x - far, y - far, far * 2.0, far * 2.0), Mark::new(11).nums(&[x, y, radius, width]).color(c), |_| What::Ring { x, y, radius, width, color: c });
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32, c: Color) {
        self.fill(rect(x - radius, y - radius, radius * 2.0, radius * 2.0), radius, c);
    }

    /// Makes the area see-through again.
    pub fn erase(&self, r: Rect) {
        self.clip(r);
        self.note(r, Mark::new(12), |_| What::Erase);
        self.unclip();
    }

    /// A number for the pixels of a picture. Two different ones rarely lie at the same place in the memory with
    /// the same size, and never without a new picture from another thread between them. Some pixels count too.
    fn image(&self, b: &Backdrop) -> (Image, Mark) {
        let step = (b.pixels.len() / 61).max(1);
        let mark = Mark::new(self.gfx.loaded).add(b.pixels.as_ptr() as u64).add((b.w as u64) << 32 | b.h as u64);
        let mark = b.pixels.iter().step_by(step).fold(mark, |m, p| m.add(*p as u64));
        (Image { w: b.w, h: b.h, pixels: b.pixels.clone() }, mark)
    }

    /// Draws the picture. `fit` is 0 to fill the area, 1 to show the whole picture, 2 to stretch it.
    pub fn picture(&self, b: &Backdrop, area: Rect, fit: i32) {
        self.whole_picture(b, self.image(b).1, area, fit);
    }

    fn whole_picture(&self, b: &Backdrop, mark: Mark, area: Rect, fit: i32) {
        let (w, h) = (b.w as f32, b.h as f32);
        let k = match fit {
            0 => (area.w / w).max(area.h / h),
            _ => (area.w / w).min(area.h / h),
        };
        let place = if fit == 2 {
            area
        } else {
            rect(area.x + (area.w - w * k) / 2.0, area.y + (area.h - h * k) / 2.0, w * k, h * k)
        };
        if full(b) {
            let image = Image { w: b.w, h: b.h, pixels: b.pixels.clone() };
            self.note(place, mark.add(13).rect(place), |_| What::Picture { image, place });
        }
    }

    /// Blurs everything drawn so far. No clip may be active.
    pub fn frost(&mut self, blur: f32) {
        let key = (blur, self.size.0, self.size.1);
        let fresh = self.partial || self.frosted(blur);
        let blur = blur * self.scale;
        // A blurred picture needs few pixels.
        let step = ((blur / 3.0) as usize).clamp(1, 12);
        let from = self.list.get_mut().steps.iter().fold(Mark::new(0), |m, s| m.add(s.mark).area(s.bounds)).done();
        match &mut self.gfx.frost {
            Some(_) if fresh => {}
            // The same window gives the same picture.
            Some(old) if old.key == key && old.from == from => old.at = Instant::now(),
            old => {
                let (list, window) = (self.list.get_mut(), self.hwnd.0 as isize);
                let Ok(pixels) = self.gfx.screen.pixels(window, self.size, self.scale, list, &self.gfx.write) else { return };
                let small = shrink(pixels, self.size.0 as usize, step);
                let picture = soften(small, (blur / step as f32 / 2.0).round().max(1.0) as usize);
                let number = old.as_ref().map_or(0, |f| f.number + 1);
                *old = Some(Frost { at: Instant::now(), key, from, number, picture });
            }
        }
        // It covers everything so far.
        self.list.get_mut().clear();
        let Some(f) = &self.gfx.frost else { return };
        // The last pixels of a row can stand for less than a whole step.
        let k = step as f32 / self.scale;
        let place = rect(0.0, 0.0, f.picture.w as f32 * k, f.picture.h as f32 * k);
        self.whole_picture(&f.picture, Mark::new(14).add(f.number as u64), place, 2);
    }

    /// Draws the part of a picture inside `cut`. The whole picture would fill `place`.
    /// Only the pixels of that part are copied, so a large picture costs no more than a small one.
    pub fn picture_part(&self, b: &Backdrop, place: Rect, shown: Rect, cut: Rect, radius: f32) {
        // Enlarged pixels stay sharp squares, so that small differences are easy to see.
        let sharp = place.w / b.w.max(1) as f32 * self.scale() >= 2.0;
        self.picture_pixels(b, place, shown, cut, radius, sharp);
    }

    /// The same with a choice between sharp squares and soft pixels.
    pub fn picture_pixels(&self, b: &Backdrop, place: Rect, shown: Rect, cut: Rect, radius: f32, sharp: bool) {
        let (kx, ky) = (place.w / b.w.max(1) as f32, place.h / b.h.max(1) as f32);
        self.clip(cut);
        self.brush(b, Matrix3x2 { M11: kx, M12: 0.0, M21: 0.0, M22: ky, M31: place.x, M32: place.y }, shown, radius, sharp);
        self.unclip();
    }

    fn brush(&self, b: &Backdrop, way: Matrix3x2, shape: Rect, radius: f32, sharp: bool) {
        if self.blind || !full(b) {
            return;
        }
        let (image, mark) = self.image(b);
        let mark = mark.add(15 + sharp as u64).nums(&[way.M11, way.M12, way.M21, way.M22, way.M31, way.M32, radius]).rect(shape);
        self.note(shape, mark, |_| What::Brush { image, way, shape, radius, sharp });
    }

    /// Draws a picture with round corners, as large as possible. `turn` counts quarter turns to the right.
    /// Returns its place.
    pub fn rounded_picture(&self, b: &Backdrop, area: Rect, radius: f32, turn: i32) -> Rect {
        let turn = turn.rem_euclid(4);
        let (w, h) = (b.w.max(1) as f32, b.h.max(1) as f32);
        let (w, h) = if turn % 2 == 1 { (h, w) } else { (w, h) };
        let k = (area.w / w).min(area.h / h);
        // No picture is loaded smaller than 160 pixels, so this one has no more pixels. They stay sharp squares.
        let sharp = w.max(h) < 160.0 && k * self.scale() >= 2.0;
        let place = rect(area.x + (area.w - w * k) / 2.0, area.y + (area.h - h * k) / 2.0, w * k, h * k);
        let (right, bottom) = (place.x + place.w, place.y + place.h);
        let [a, b1, c, d, x, y] = match turn {
            1 => [0.0, k, -k, 0.0, right, place.y],
            2 => [-k, 0.0, 0.0, -k, right, bottom],
            3 => [0.0, -k, k, 0.0, place.x, bottom],
            _ => [k, 0.0, 0.0, k, place.x, place.y],
        };
        self.brush(b, Matrix3x2 { M11: a, M12: b1, M21: c, M22: d, M31: x, M32: y }, place, radius, sharp);
        place
    }

    /// Screen pixels per drawing unit.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Draws one line in another font, for the font list.
    pub fn sample(&mut self, text: &str, family: &str, r: Rect, size: f32, c: Color) {
        self.draw_text(text, r, Some(family), Font::Regular, size, Align::Left, false, c);
    }

    pub fn text(&mut self, text: &str, r: Rect, font: Font, size: f32, align: Align, c: Color) {
        self.draw_text(text, r, None, font, size, align, false, c);
    }

    /// The height of a paragraph with this width.
    pub fn paragraph_height(&mut self, text: &str, w: f32, size: f32) -> f32 {
        self.gfx.size_of(text, Font::Regular, size, Some(w))
    }

    /// Draws text that breaks into lines, starting at the top of the area.
    pub fn paragraph(&mut self, text: &str, r: Rect, size: f32, c: Color) {
        self.draw_text(text, r, None, Font::Regular, size, Align::Left, true, c);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(&mut self, text: &str, r: Rect, other: Option<&str>, font: Font, size: f32, align: Align, wrap: bool, c: Color) {
        if self.blind || text.is_empty() {
            return;
        }
        let (mut r, mut align) = (r, align);
        if !wrap && other.is_none() {
            // A line with enough room looks the same in any width, so its layout serves for all of them.
            let wide = self.gfx.measure(text, font, size);
            if wide < r.w && !text.ends_with(' ') {
                let left = match align {
                    Align::Left => 0.0,
                    Align::Center => (r.w - wide) / 2.0,
                    Align::Right => r.w - wide,
                };
                (r.x, r.w, align) = (r.x + left, wide.ceil() + 1.0, Align::Left);
            }
        }
        let Ok((format, key)) = self.gfx.format(other, font, size, align, wrap) else { return };
        let key = key.nums(&[r.w, r.h]).text(text);
        self.note(r, key.add(17).nums(&[r.x, r.y]).color(c), |list| {
            let start = list.text.len();
            list.text.push_str(text);
            What::Text { text: start..list.text.len(), format, key: key.done(), place: r, color: c }
        });
    }

    pub fn icon(&mut self, glyph: char, r: Rect, size: f32, c: Color) {
        self.text(glyph.encode_utf8(&mut [0; 4]), r, Font::Icon, size, Align::Center, c);
    }

    pub fn measure(&mut self, text: &str, font: Font, size: f32) -> f32 {
        self.gfx.measure(text, font, size)
    }

    pub fn clip(&self, r: Rect) {
        let old = self.clip.get();
        self.clips.borrow_mut().push(old);
        self.clip.set(old.cut(Area::clip(r, self.scale)));
    }

    pub fn unclip(&self) {
        if let Some(old) = self.clips.borrow_mut().pop() {
            self.clip.set(old);
        }
    }

    /// Repeats a small tile over the area: lines for `dots == false`, dots otherwise.
    pub fn pattern(&self, r: Rect, dots: bool, c: Color) {
        self.note(r, Mark::new(18 + dots as u64).rect(r).color(c), |_| What::Pattern { area: r, dots, color: c });
    }
}

/// True if the picture has all its pixels.
fn full(b: &Backdrop) -> bool {
    b.w > 0 && b.h > 0 && b.pixels.len() >= b.w as usize * b.h as usize
}

/// The area that holds all points, with a border of `far`.
fn around(points: impl Iterator<Item = (f32, f32)>, far: f32) -> Rect {
    let (mut a, mut b) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in points {
        (a, b) = ((a.0.min(p.0), a.1.min(p.1)), (b.0.max(p.0), b.1.max(p.1)));
    }
    if a.0 > b.0 { Rect::default() } else { rect(a.0 - far, a.1 - far, b.0 - a.0 + far * 2.0, b.1 - a.1 + far * 2.0) }
}

/// The average color of each square of `step` pixels.
fn shrink(pixels: &[u32], w: usize, step: usize) -> Backdrop {
    let h = pixels.len() / w;
    let (sw, sh) = (w.div_ceil(step), h.div_ceil(step));
    let mut small = Vec::with_capacity(sw * sh);
    for rows in pixels.chunks(w * step) {
        let mut sums = vec![[0u32; 5]; sw];
        for row in rows.chunks(w) {
            for (sum, part) in sums.iter_mut().zip(row.chunks(step)) {
                for p in part {
                    sum[0] += p & 0xFF;
                    sum[1] += p >> 8 & 0xFF;
                    sum[2] += p >> 16 & 0xFF;
                    sum[3] += p >> 24;
                }
                sum[4] += part.len() as u32;
            }
        }
        small.extend(sums.iter().map(|s| s[0] / s[4] | (s[1] / s[4]) << 8 | (s[2] / s[4]) << 16 | (s[3] / s[4]) << 24));
    }
    Backdrop { w: sw as u32, h: sh as u32, pixels: small.into() }
}

/// Three passes with a box, which look like a soft lens.
fn soften(mut b: Backdrop, radius: usize) -> Backdrop {
    // Each pass blurs the rows and swaps rows and columns, so two of them make one of both directions.
    for _ in 0..6 {
        let (w, h) = (b.w as usize, b.h as usize);
        let mut out = vec![0; w * h];
        let size = (2 * radius + 1) as u32;
        for (y, row) in b.pixels.chunks(w).enumerate() {
            let at = |x: isize| row[x.clamp(0, w as isize - 1) as usize].to_le_bytes().map(u32::from);
            let mut sum = [size / 2; 4];
            for x in -(radius as isize)..=radius as isize {
                let p = at(x);
                (0..4).for_each(|i| sum[i] += p[i]);
            }
            for x in 0..w {
                out[x * h + y] = u32::from_le_bytes(sum.map(|s| (s / size) as u8));
                let (new, old) = (at(x as isize + radius as isize + 1), at(x as isize - radius as isize));
                (0..4).for_each(|i| sum[i] = sum[i] + new[i] - old[i]);
            }
        }
        b = Backdrop { w: h as u32, h: w as u32, pixels: out.into() };
    }
    b
}

/// True when "Transparency effects" is on in the Windows settings.
pub fn transparency_on() -> bool {
    use windows::Win32::System::Registry::*;
    let mut value = 0u32;
    let mut size = 4;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
        .is_ok()
            && value != 0
    }
}

/// True if the user lets Windows show movement.
pub fn movement_on() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

/// Asks Windows to blur what is behind the window, with dark colors and round corners.
/// `menu` is for a window that never gets the focus.
/// `effect` is 0 for no blur, 1 for acrylic and 2 for Mica. `tint` is the color of the menu blur.
pub fn blur_behind(hwnd: HWND, menu: bool, effect: i32, dark: bool, tint: Color) {
    unsafe {
        let set = |what: DWMWINDOWATTRIBUTE, value: i32| {
            let _ = DwmSetWindowAttribute(hwnd, what, (&raw const value).cast(), 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as i32);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
        if menu {
            blur_inactive(hwnd, effect != 0, tint);
        } else {
            let kind = match effect {
                0 => DWMSBT_NONE,
                1 => DWMSBT_TRANSIENTWINDOW,
                _ => DWMSBT_MAINWINDOW,
            };
            set(DWMWA_SYSTEMBACKDROP_TYPE, kind.0);
            keep_others_drawing(hwnd, effect != 0);
        }
        let border = COLORREF(if dark { 0x0040_3C3A } else { 0x00C8_C4C0 });
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const border).cast(), 4);
        let all = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &all);
    }
}

/// Browsers stop drawing videos when another window covers them, even if that window is see-through.
/// They do not count a window that is marked as not fully opaque, so this marks it as 254 of 255.
unsafe fn keep_others_drawing(hwnd: HWND, see_through: bool) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let layered = WS_EX_LAYERED.0 as isize;
        if see_through {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | layered);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 254, LWA_ALPHA);
        } else if style & layered != 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !layered);
        }
    }
}

/// Windows turns the normal blur off for windows without the focus. This older call keeps it on.
/// It is not documented, so it is looked up at run time. Without it the menu has a solid color.
unsafe fn blur_inactive(hwnd: HWND, on: bool, tint: Color) {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    #[repr(C)]
    struct Policy {
        state: u32,
        flags: u32,
        /// Alpha, blue, green, red.
        tint: u32,
        animation: u32,
    }
    #[repr(C)]
    struct Attribute {
        id: u32,
        data: *const Policy,
        size: usize,
    }
    const ACCENT_POLICY: u32 = 19;
    const ACRYLIC_BLUR: u32 = 4;
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return };
        let Some(found) = GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute")) else { return };
        let call: unsafe extern "system" fn(HWND, *const Attribute) -> i32 = std::mem::transmute(found);
        let byte = |v: f32| (v * 255.0) as u32;
        let tint = 0x8A00_0000 | byte(tint.2) << 16 | byte(tint.1) << 8 | byte(tint.0);
        let policy = Policy { state: if on { ACRYLIC_BLUR } else { 0 }, flags: 0, tint, animation: 0 };
        call(hwnd, &Attribute { id: ACCENT_POLICY, data: &policy, size: size_of::<Policy>() });
    }
}
