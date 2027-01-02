//! Drawing with Direct2D on the CPU. No GPU device is created, which keeps memory use low.

use crate::engine::ink::{Matrix, Paint, Part, Seg, geometry, stroke_style};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::core::{HSTRING, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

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

pub struct Gfx {
    d2d: ID2D1Factory,
    write: IDWriteFactory,
    fonts: HashMap<(Font, u32, Align, bool), IDWriteTextFormat>,
    default_family: HSTRING,
    text_family: HSTRING,
    icon_family: HSTRING,
    look: Look,
    round: ID2D1StrokeStyle,
    sharp: ID2D1StrokeStyle,
    dashed: ID2D1StrokeStyle,
    pub motion: RefCell<Motion>,
    /// The last blurred window, with its blur and its size.
    frost: Option<(Instant, (f32, usize, usize), Backdrop)>,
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
            let style = |dash| D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 1.0,
                dashStyle: dash,
                dashOffset: 0.0,
            };
            let (round, sharp) = (stroke_style(&d2d, true)?, stroke_style(&d2d, false)?);
            let dashed = d2d.CreateStrokeStyle(&style(D2D1_DASH_STYLE_CUSTOM), Some(&[4.0, 5.0]))?;
            let look = Look { size: 1.0, weight: 1, ..Default::default() };
            let default_family = text_family.clone();
            Ok(Gfx { d2d, write, fonts: HashMap::new(), default_family, text_family, icon_family, look, round, sharp, dashed, motion: Default::default(), frost: None })
        }
    }

    pub fn set_look(&mut self, look: Look) {
        if self.look != look {
            self.fonts.clear();
            self.text_family =
                if look.family.is_empty() { self.default_family.clone() } else { HSTRING::from(&look.family) };
            self.look = look;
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

    fn format(&mut self, font: Font, size: f32, align: Align, wrap: bool) -> Result<IDWriteTextFormat> {
        let key = (font, (size * 10.0) as u32, align, wrap);
        if let Some(f) = self.fonts.get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let family = if font == Font::Icon { &self.icon_family } else { &self.text_family };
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
            self.fonts.insert(key, f.clone());
            Ok(f)
        }
    }

    /// The width of one line of text.
    pub fn measure(&mut self, text: &str, font: Font, size: f32) -> f32 {
        let Ok(format) = self.format(font, size, Align::Left, false) else { return 0.0 };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if let Ok(layout) = self.write.CreateTextLayout(&wide, &format, 10000.0, 100.0) {
                let _ = layout.GetMetrics(&mut m);
            }
        }
        m.widthIncludingTrailingWhitespace
    }

    /// Draws the window content off screen, then copies it to the window with its transparency.
    /// Returns true if something still moves, so that the window needs another picture soon.
    pub fn paint(&mut self, hwnd: HWND, scale: f32, theme: Theme, draw: impl FnOnce(&mut Canvas)) -> bool {
        let m = self.motion.get_mut();
        (m.window, m.picture, m.moving) = (hwnd.0 as isize, m.picture.wrapping_add(1), false);
        let _ = self.paint_window(hwnd, scale, theme, draw);
        let m = self.motion.get_mut();
        m.end();
        m.moving
    }

    fn paint_window(&mut self, hwnd: HWND, scale: f32, theme: Theme, draw: impl FnOnce(&mut Canvas)) -> Result<()> {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let screen = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
            let result = self.paint_to(screen, client, scale, theme, draw);
            let _ = EndPaint(hwnd, &ps);
            result
        }
    }

    unsafe fn paint_to(&mut self, screen: HDC, r: RECT, scale: f32, theme: Theme, draw: impl FnOnce(&mut Canvas)) -> Result<()> {
        if r.right == 0 || r.bottom == 0 {
            return Ok(());
        }
        unsafe {
            let header = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: r.right,
                biHeight: -r.bottom,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let memory = CreateCompatibleDC(Some(screen));
            let old = SelectObject(memory, bitmap.into());
            let result = self.draw_on(memory, bits.cast(), r, scale, theme, draw);
            let _ = BitBlt(screen, 0, 0, r.right, r.bottom, Some(memory), 0, 0, SRCCOPY);
            SelectObject(memory, old);
            let _ = DeleteDC(memory);
            let _ = DeleteObject(bitmap.into());
            result
        }
    }

    unsafe fn draw_on(&mut self, dc: HDC, bits: *mut u32, r: RECT, scale: f32, theme: Theme, draw: impl FnOnce(&mut Canvas)) -> Result<()> {
        unsafe {
            let target = self.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * scale,
                dpiY: 96.0 * scale,
                ..Default::default()
            })?;
            target.BindDC(dc, &r)?;
            target.BeginDraw();
            // ClearType needs an opaque background.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.Clear(Some(&D2D1_COLOR_F::default()));
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let (w, h) = (r.right as f32 / scale, r.bottom as f32 / scale);
            let mut canvas = Canvas { gfx: self, target, brush, bits, size: (r.right as usize, r.bottom as usize), blind: false, partial: false, w, h, scale, t: theme };
            draw(&mut canvas);
            canvas.target.EndDraw(None, None)
        }
    }
}

/// The drawing area of one window. All numbers are in pixels at 100% zoom.
pub struct Canvas<'a> {
    gfx: &'a mut Gfx,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    /// The pixels of the window and their number.
    bits: *mut u32,
    size: (usize, usize),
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
        self.gfx.frost.as_ref().is_some_and(|f| f.1 == key && f.0.elapsed() < Duration::from_millis(400))
    }

    fn paint(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 }) };
        &self.brush
    }

    /// The value on its way to `to`. The same `key` always means the same thing in this window.
    pub fn ease(&self, key: impl std::fmt::Debug, to: f32) -> f32 {
        let mut hash = DefaultHasher::new();
        format!("{key:?}").hash(&mut hash);
        self.gfx.motion.borrow_mut().step(hash.finish(), to)
    }

    /// The same for something that is on or off, from 0 to 1.
    pub fn ease_on(&self, key: impl std::fmt::Debug, on: bool) -> f32 {
        self.ease(key, on as u8 as f32)
    }

    /// Fills an area with a color that becomes another one on the way down.
    pub fn shade(&self, r: Rect, radius: f32, top: Color, bottom: Color) {
        let ends = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.x, Y: r.y }, endPoint: Vector2 { X: r.x, Y: r.y + r.h } };
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe {
            let brush = self.stops(top, bottom).and_then(|s| self.target.CreateLinearGradientBrush(&ends, None, &s));
            if let Ok(brush) = brush {
                self.target.FillRoundedRectangle(&shape, &brush);
            }
        }
    }

    /// A soft light. `w` and `h` are its half width and height.
    pub fn glow(&self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        let round = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { X: x, Y: y }, gradientOriginOffset: Vector2::default(), radiusX: w, radiusY: h };
        unsafe {
            let brush = self.stops(c, c.alpha(0.0)).and_then(|s| self.target.CreateRadialGradientBrush(&round, None, &s));
            if let Ok(brush) = brush {
                self.target.FillRectangle(&rect(x - w, y - h, w * 2.0, h * 2.0).d2d(), &brush);
            }
        }
    }

    fn stops(&self, from: Color, to: Color) -> Result<ID2D1GradientStopCollection> {
        let stop = |position, c: Color| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 } };
        unsafe { self.target.CreateGradientStopCollection(&[stop(0.0, from), stop(1.0, to)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    /// Fills a drawing. The points are around `x` and `y`.
    pub fn solid(&self, x: f32, y: f32, points: &[(f32, f32)], c: Color) {
        let mut segs = vec![Seg::Move(points[0])];
        segs.extend(points[1..].iter().map(|p| Seg::Line(*p)));
        segs.push(Seg::Close);
        self.outline(&Part { segs, paint: Paint::Fill, color: 0 }, [1.0, 0.0, 0.0, 1.0, x as f64, y as f64], c);
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.FillRoundedRectangle(&shape, self.paint(c)) };
    }

    pub fn stroke(&self, r: Rect, radius: f32, c: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.inset(0.5, 0.5).d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawRoundedRectangle(&shape, self.paint(c), 1.0, None) };
    }

    /// A dashed outline.
    pub fn dashes(&self, r: Rect, radius: f32, c: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.inset(0.5, 0.5).d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawRoundedRectangle(&shape, self.paint(c), 1.0, &self.gfx.dashed) };
    }

    /// Connected lines with round ends.
    pub fn lines(&self, points: &[(f32, f32)], width: f32, c: Color) {
        let point = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        for p in points.windows(2) {
            unsafe { self.target.DrawLine(point(p[0]), point(p[1]), self.paint(c), width, &self.gfx.round) };
        }
    }

    /// Draws a part of a drawing after `m` moved it.
    pub fn outline(&self, part: &Part, m: Matrix, c: Color) {
        if self.blind {
            return;
        }
        let draw = || -> Result<()> {
            let shape = geometry(&self.gfx.d2d, &part.segs, part.paint)?;
            let [m11, m12, m21, m22, dx, dy] = m.map(|v| v as f32);
            unsafe {
                // The brush keeps its color, so only the shape moves.
                let mut old = Matrix3x2::identity();
                self.target.GetTransform(&mut old);
                self.target.SetTransform(&(Matrix3x2 { M11: m11, M12: m12, M21: m21, M22: m22, M31: dx, M32: dy } * old));
                match part.paint {
                    Paint::Line(w, round) => self.target.DrawGeometry(&shape, self.paint(c), w, if round { &self.gfx.round } else { &self.gfx.sharp }),
                    _ => self.target.FillGeometry(&shape, self.paint(c), None),
                }
                self.target.SetTransform(&old);
            }
            Ok(())
        };
        let _ = draw();
    }

    /// A closed or open drawing for a button. The points are around `x` and `y`.
    pub fn sketch(&self, x: f32, y: f32, points: &[(f32, f32)], closed: bool, width: f32, c: Color) {
        let mut segs = vec![Seg::Move(points[0])];
        segs.extend(points[1..].iter().map(|p| Seg::Line(*p)));
        if closed {
            segs.push(Seg::Close);
        }
        let paint = Paint::Line(width, true);
        self.outline(&Part { segs, paint, color: 0 }, [1.0, 0.0, 0.0, 1.0, x as f64, y as f64], c);
    }

    /// The edge of a circle.
    pub fn ring(&self, x: f32, y: f32, radius: f32, width: f32, c: Color) {
        let shape = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawEllipse(&shape, self.paint(c), width, None) };
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32, c: Color) {
        self.fill(rect(x - radius, y - radius, radius * 2.0, radius * 2.0), radius, c);
    }

    /// Makes the area see-through again.
    pub fn erase(&self, r: Rect) {
        self.clip(r);
        unsafe { self.target.Clear(Some(&D2D1_COLOR_F::default())) };
        self.unclip();
    }

    /// Draws the picture. `fit` is 0 to fill the area, 1 to show the whole picture, 2 to stretch it.
    pub fn picture(&self, b: &Backdrop, area: Rect, fit: i32) {
        if self.blind {
            return;
        }
        let size = D2D_SIZE_U { width: b.w, height: b.h };
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let properties = D2D1_BITMAP_PROPERTIES { pixelFormat: format, dpiX: 96.0, dpiY: 96.0 };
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
        unsafe {
            let data = Some(b.pixels.as_ptr().cast());
            let Ok(bitmap) = self.target.CreateBitmap(size, data, b.w * 4, &properties) else { return };
            let smooth = D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
            self.target.DrawBitmap(&bitmap, Some(&place.d2d()), 1.0, smooth, None);
        }
    }

    /// Blurs everything drawn so far. No clip may be active.
    pub fn frost(&mut self, blur: f32) {
        let (w, h) = self.size;
        let key = (blur, w, h);
        let fresh = self.partial || self.frosted(blur);
        let blur = blur * self.scale;
        // A blurred picture needs few pixels.
        let step = ((blur / 3.0) as usize).clamp(1, 12);
        // The last pixels of a row can stand for less than a whole step.
        let k = step as f32 / self.scale;
        let place = |b: &Backdrop| rect(0.0, 0.0, b.w as f32 * k, b.h as f32 * k);
        if fresh && let Some(old) = &self.gfx.frost {
            return self.picture(&old.2, place(&old.2), 2);
        }
        let small = unsafe {
            // The pixels are complete only after the end of the drawing.
            if self.target.EndDraw(None, None).is_err() {
                self.target.BeginDraw();
                return;
            }
            let _ = GdiFlush();
            let small = shrink(std::slice::from_raw_parts(self.bits, w * h), w, step);
            self.target.BeginDraw();
            self.target.Clear(Some(&D2D1_COLOR_F::default()));
            small
        };
        let small = soften(small, (blur / step as f32 / 2.0).round().max(1.0) as usize);
        self.picture(&small, place(&small), 2);
        self.gfx.frost = Some((Instant::now(), key, small));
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
        if self.blind {
            return;
        }
        let (kx, ky) = (place.w / b.w.max(1) as f32, place.h / b.h.max(1) as f32);
        let first = |at: f32, start: f32, k: f32, max: u32| ((((at - start) / k).floor() - 1.0).max(0.0) as u32).min(max - 1);
        let last = |at: f32, start: f32, k: f32, max: u32| ((((at - start) / k).ceil() + 1.0).max(1.0) as u32).min(max);
        let (x, y) = (first(cut.x, place.x, kx, b.w), first(cut.y, place.y, ky, b.h));
        let right = last(cut.x + cut.w, place.x, kx, b.w).max(x + 1);
        let bottom = last(cut.y + cut.h, place.y, ky, b.h).max(y + 1);
        let size = D2D_SIZE_U { width: right - x, height: bottom - y };
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let properties = D2D1_BITMAP_PROPERTIES { pixelFormat: format, dpiX: 96.0, dpiY: 96.0 };
        let edge = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: if sharp { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR },
        };
        let (left, top) = (place.x + x as f32 * kx, place.y + y as f32 * ky);
        let transform = Matrix3x2 { M11: kx, M12: 0.0, M21: 0.0, M22: ky, M31: left, M32: top };
        let shape = D2D1_ROUNDED_RECT { rect: shown.d2d(), radiusX: radius, radiusY: radius };
        self.clip(cut);
        unsafe {
            let data = Some(b.pixels[(y * b.w + x) as usize..].as_ptr().cast());
            if let Ok(bitmap) = self.target.CreateBitmap(size, data, b.w * 4, &properties)
                && let Ok(brush) = self.target.CreateBitmapBrush(
                    &bitmap,
                    Some(&edge),
                    Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform }),
                )
            {
                self.target.FillRoundedRectangle(&shape, &brush);
            }
        }
        self.unclip();
    }

    /// Draws a picture with round corners, as large as possible. `turn` counts quarter turns to the right.
    /// Returns its place.
    pub fn rounded_picture(&self, b: &Backdrop, area: Rect, radius: f32, turn: i32) -> Rect {
        let turn = turn.rem_euclid(4);
        let (w, h) = (b.w.max(1) as f32, b.h.max(1) as f32);
        let (w, h) = if turn % 2 == 1 { (h, w) } else { (w, h) };
        let k = (area.w / w).min(area.h / h);
        let place = rect(area.x + (area.w - w * k) / 2.0, area.y + (area.h - h * k) / 2.0, w * k, h * k);
        if self.blind {
            return place;
        }
        let size = D2D_SIZE_U { width: b.w, height: b.h };
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let properties = D2D1_BITMAP_PROPERTIES { pixelFormat: format, dpiX: 96.0, dpiY: 96.0 };
        let edge = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
        };
        let (right, bottom) = (place.x + place.w, place.y + place.h);
        let [a, b1, c, d, x, y] = match turn {
            1 => [0.0, k, -k, 0.0, right, place.y],
            2 => [-k, 0.0, 0.0, -k, right, bottom],
            3 => [0.0, -k, k, 0.0, place.x, bottom],
            _ => [k, 0.0, 0.0, k, place.x, place.y],
        };
        let transform = Matrix3x2 { M11: a, M12: b1, M21: c, M22: d, M31: x, M32: y };
        let shape = D2D1_ROUNDED_RECT { rect: place.d2d(), radiusX: radius, radiusY: radius };
        unsafe {
            let data = Some(b.pixels.as_ptr().cast());
            if let Ok(bitmap) = self.target.CreateBitmap(size, data, b.w * 4, &properties)
                && let Ok(brush) = self.target.CreateBitmapBrush(
                    &bitmap,
                    Some(&edge),
                    Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform }),
                )
            {
                self.target.FillRoundedRectangle(&shape, &brush);
            }
        }
        place
    }

    /// Screen pixels per drawing unit.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Draws one line in another font, for the font list.
    pub fn sample(&mut self, text: &str, family: &str, r: Rect, size: f32, c: Color) {
        let usual = std::mem::replace(&mut self.gfx.text_family, HSTRING::from(family));
        let fonts = std::mem::take(&mut self.gfx.fonts);
        self.text(text, r, Font::Regular, size, Align::Left, c);
        self.gfx.fonts = fonts;
        self.gfx.text_family = usual;
    }

    pub fn text(&mut self, text: &str, r: Rect, font: Font, size: f32, align: Align, c: Color) {
        self.draw_text(text, r, font, size, align, false, c);
    }

    /// Draws text that breaks into lines, starting at the top of the area.
    /// The height of a paragraph with this width.
    pub fn paragraph_height(&mut self, text: &str, w: f32, size: f32) -> f32 {
        let Ok(format) = self.gfx.format(Font::Regular, size, Align::Left, true) else { return 0.0 };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if let Ok(layout) = self.gfx.write.CreateTextLayout(&wide, &format, w, 1000.0) {
                let _ = layout.GetMetrics(&mut m);
            }
        }
        m.height
    }

    pub fn paragraph(&mut self, text: &str, r: Rect, size: f32, c: Color) {
        self.draw_text(text, r, Font::Regular, size, Align::Left, true, c);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(&mut self, text: &str, r: Rect, font: Font, size: f32, align: Align, wrap: bool, c: Color) {
        if self.blind {
            return;
        }
        let Ok(format) = self.gfx.format(font, size, align, wrap) else { return };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.target.DrawText(
                &wide,
                &format,
                &r.d2d(),
                self.paint(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            )
        };
    }

    pub fn icon(&mut self, glyph: char, r: Rect, size: f32, c: Color) {
        self.text(glyph.encode_utf8(&mut [0; 4]), r, Font::Icon, size, Align::Center, c);
    }

    pub fn measure(&mut self, text: &str, font: Font, size: f32) -> f32 {
        self.gfx.measure(text, font, size)
    }

    pub fn clip(&self, r: Rect) {
        unsafe { self.target.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
    }

    pub fn unclip(&self) {
        unsafe { self.target.PopAxisAlignedClip() };
    }

    /// Repeats a small tile over the area: lines for `dots == false`, dots otherwise.
    pub fn pattern(&self, r: Rect, dots: bool, c: Color) {
        if self.blind {
            return;
        }
        let side = if dots { (9.0 * self.scale) as usize } else { (4.0 * self.scale) as usize }.max(3);
        let dot = (1.3 * self.scale).round().max(1.0) as usize;
        let byte = |v: f32| (v * c.3 * 255.0) as u32;
        let color = ((c.3 * 255.0) as u32) << 24 | byte(c.0) << 16 | byte(c.1) << 8 | byte(c.2);
        let mut tile = vec![0u32; side * side];
        for (i, pixel) in tile.iter_mut().enumerate() {
            let (x, y) = (i % side, i / side);
            if if dots { x < dot && y < dot } else { x == 0 || y == 0 } {
                *pixel = color;
            }
        }
        let size = D2D_SIZE_U { width: side as u32, height: side as u32 };
        let dpi = 96.0 * self.scale;
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let properties = D2D1_BITMAP_PROPERTIES { pixelFormat: format, dpiX: dpi, dpiY: dpi };
        let repeat = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_WRAP,
            extendModeY: D2D1_EXTEND_MODE_WRAP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
        };
        unsafe {
            let data = Some(tile.as_ptr().cast());
            let Ok(bitmap) = self.target.CreateBitmap(size, data, side as u32 * 4, &properties) else { return };
            let Ok(brush) = self.target.CreateBitmapBrush(&bitmap, Some(&repeat), None) else { return };
            self.target.FillRectangle(&r.d2d(), &brush);
        }
    }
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
    Backdrop { w: sw as u32, h: sh as u32, pixels: small }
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
        b = Backdrop { w: h as u32, h: w as u32, pixels: out };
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
