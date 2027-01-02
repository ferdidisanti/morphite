//! Keeps the last picture of each window, and draws only the parts that changed.

use super::list::{Area, Image, List, Mark, Step, What, changes};
use super::{Color, Rect, rect};
use crate::engine::ink::{Paint, geometry, stroke_style};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapLockRead, WICRect};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::Result;
use windows_numerics::{Matrix3x2, Vector2};

/// Changes are drawn in tiles of this size, or in wide ones for large areas. Direct2D copies the whole tile
/// for each picture, so a small one is quicker.
const SMALL: (i32, i32) = (512, 128);
/// The least height of a tile that is as wide as the window.
const WIDE: i32 = 256;
/// More texts than this stay ready only while they are in use.
const TEXTS: usize = 300;
/// Direct2D rounds letters and hard pixels to a place on the screen. This part of a pixel moves them away from
/// the middle between two places, where the rounding would be different in each tile.
const OFF: f32 = 1.0 / 600.0;
/// A tile keeps at most this many pairs of colors.
const SHADES: usize = 64;

/// Pixels that Windows can copy to a window.
struct Pixels {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Pixels {
    fn new(w: i32, h: i32) -> Result<Pixels> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(None, &BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            Ok(Pixels { dc, bitmap, old, bits: bits.cast(), w, h })
        }
    }

    fn all(&self) -> &[u32] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize)
        }
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// A text that is ready to draw.
struct Text {
    layout: IDWriteTextLayout,
    /// Some of it is outside its area, which must stay empty.
    cut: bool,
    /// The picture that drew it last.
    used: u32,
}

/// Direct2D draws straight into the pixels of a tile. A tile of GDI would cost one more copy for each picture.
struct Tile {
    pixels: IWICBitmap,
    w: i32,
    h: i32,
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    /// The colors of the gradients. To make them takes longer than to draw with them.
    shades: RefCell<HashMap<u64, ID2D1GradientStopCollection>>,
}

impl Tile {
    fn new(d2d: &ID2D1Factory, wic: &IWICImagingFactory, w: i32, h: i32) -> Result<Tile> {
        unsafe {
            let pixels = wic.CreateBitmap(w as u32, h as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let target = d2d.CreateWicBitmapRenderTarget(&pixels, &D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: FORMAT,
                // The zoom is in the matrix. That keeps the rounding the same in each tile.
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            // ClearType needs an opaque background.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            Ok(Tile { pixels, w, h, target, brush, shades: Default::default() })
        }
    }

    /// Copies the first pixels to their place in the picture of the window.
    fn copy(&self, to: &Pixels, part: Area) -> Result<()> {
        unsafe {
            let lock = self.pixels.Lock(&WICRect { X: 0, Y: 0, Width: part.w(), Height: part.h() }, WICBitmapLockRead.0 as u32)?;
            let (mut size, mut start) = (0, std::ptr::null_mut());
            lock.GetDataPointer(&mut size, &mut start)?;
            let across = lock.GetStride()? as usize;
            for y in 0..part.h() as usize {
                let row = to.bits.add((part.top as usize + y) * to.w as usize + part.left as usize);
                std::ptr::copy_nonoverlapping(start.add(y * across).cast::<u32>(), row, part.w() as usize);
            }
        }
        Ok(())
    }

    fn stops(&self, from: Color, to: Color) -> Result<ID2D1GradientStopCollection> {
        let key = Mark::new(0).color(from).color(to).done();
        let mut shades = self.shades.borrow_mut();
        if let Some(found) = shades.get(&key) {
            return Ok(found.clone());
        }
        let stop = |position, c: Color| D2D1_GRADIENT_STOP { position, color: c.d2d() };
        let new = unsafe { self.target.CreateGradientStopCollection(&[stop(0.0, from), stop(1.0, to)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)? };
        if shades.len() >= SHADES {
            shades.clear();
        }
        shades.insert(key, new.clone());
        Ok(new)
    }
}

/// Keeps everything that comes next inside these pixels.
fn clip(t: &ID2D1RenderTarget, a: Area, base: &Matrix3x2) {
    let k = base.M11;
    let r = D2D_RECT_F { left: a.left as f32 / k, top: a.top as f32 / k, right: a.right as f32 / k, bottom: a.bottom as f32 / k };
    unsafe { t.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) };
}

/// The last picture of a window.
struct Kept {
    pixels: Pixels,
    scale: f32,
    /// The steps that drew it.
    marks: Vec<(u64, Area)>,
}

const FORMAT: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

pub struct Screen {
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
    round: ID2D1StrokeStyle,
    sharp: ID2D1StrokeStyle,
    dashed: ID2D1StrokeStyle,
    kept: HashMap<isize, Kept>,
    small: Option<Tile>,
    wide: Option<Tile>,
    texts: HashMap<u64, Text>,
    count: u32,
}

impl Screen {
    pub fn new(d2d: ID2D1Factory) -> Result<Screen> {
        let style = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 1.0,
            dashStyle: D2D1_DASH_STYLE_CUSTOM,
            dashOffset: 0.0,
        };
        let (round, sharp) = (stroke_style(&d2d, true)?, stroke_style(&d2d, false)?);
        let dashed = unsafe { d2d.CreateStrokeStyle(&style, Some(&[4.0, 5.0]))? };
        let wic = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
        Ok(Screen { d2d, wic, round, sharp, dashed, kept: HashMap::new(), small: None, wide: None, texts: HashMap::new(), count: 0 })
    }

    /// Frees the memory of a window that nobody sees.
    pub fn release(&mut self, window: isize) {
        self.kept.remove(&window);
        if self.kept.is_empty() {
            (self.small, self.wide) = (None, None);
            self.texts.clear();
        }
    }

    pub fn forget_texts(&mut self) {
        self.texts.clear();
    }

    /// Brings the window to the picture of the list. `lost` is an area that Windows needs again.
    pub fn show(&mut self, hwnd: HWND, size: (i32, i32), scale: f32, list: &List, write: &IDWriteFactory, lost: Area) -> Result<()> {
        let window = hwnd.0 as isize;
        let fresh = self.prepare(window, size, scale)?;
        let Some(mut kept) = self.kept.remove(&window) else { return Ok(()) };
        let all = Area::new(0, 0, size.0, size.1);
        // Before the first picture there are no steps to compare.
        let mut areas = if kept.marks.is_empty() { vec![all] } else { changes(&kept.marks, &list.steps) };
        // An error drops the pixels, so the next picture draws everything.
        self.draw(&kept.pixels, scale, list, write, &areas)?;
        kept.marks = list.marks();
        areas.push(if fresh { all } else { lost });
        unsafe {
            let screen = GetDC(Some(hwnd));
            for a in areas.iter().filter(|a| !a.empty()) {
                let _ = BitBlt(screen, a.left, a.top, a.w(), a.h(), Some(kept.pixels.dc), a.left, a.top, SRCCOPY);
            }
            ReleaseDC(Some(hwnd), screen);
        }
        self.kept.insert(window, kept);
        Ok(())
    }

    /// Draws the list and returns all pixels. The next picture of the window starts from nothing.
    pub fn pixels(&mut self, window: isize, size: (i32, i32), scale: f32, list: &List, write: &IDWriteFactory) -> Result<&[u32]> {
        self.prepare(window, size, scale)?;
        let Some(kept) = self.kept.remove(&window) else { return Ok(&[]) };
        self.draw(&kept.pixels, scale, list, write, &[Area::new(0, 0, size.0, size.1)])?;
        let kept = self.kept.entry(window).or_insert(kept);
        kept.marks.clear();
        Ok(kept.pixels.all())
    }

    /// Makes room for the picture of a window. Returns true if its pixels are new.
    fn prepare(&mut self, window: isize, (w, h): (i32, i32), scale: f32) -> Result<bool> {
        if self.kept.get(&window).is_some_and(|k| (k.pixels.w, k.pixels.h, k.scale) == (w, h, scale)) {
            return Ok(false);
        }
        // The old one goes first, so that both are never there at once.
        self.kept.remove(&window);
        self.kept.insert(window, Kept { pixels: Pixels::new(w, h)?, scale, marks: vec![] });
        Ok(true)
    }

    fn draw(&mut self, to: &Pixels, scale: f32, list: &List, write: &IDWriteFactory, areas: &[Area]) -> Result<()> {
        self.count = self.count.wrapping_add(1);
        unsafe {
            // Windows finishes its copies of these pixels before they change.
            let _ = GdiFlush();
        }
        for area in areas {
            let parts = |all: i32, one: i32| (all + one - 1) / one;
            let high = parts(to.h, (to.h / WIDE).max(1));
            // A wide tile costs about as much as three small ones.
            let few = parts(area.w(), SMALL.0) * parts(area.h(), SMALL.1) <= 3 * parts(area.h(), high);
            let (w, h) = if few { SMALL } else { (to.w, high) };
            let slot = if few { &mut self.small } else { &mut self.wide };
            let tile = match slot.take().filter(|t| (t.w, t.h) == (w, h)) {
                Some(tile) => tile,
                None => Tile::new(&self.d2d, &self.wic, w, h)?,
            };
            for top in (area.top..area.bottom).step_by(h as usize) {
                for left in (area.left..area.right).step_by(w as usize) {
                    let part = Area::new(left, top, (left + w).min(area.right), (top + h).min(area.bottom));
                    self.draw_tile(&tile, to, part, scale, list, write)?;
                }
            }
            *if few { &mut self.small } else { &mut self.wide } = Some(tile);
        }
        if self.texts.len() > TEXTS {
            let count = self.count;
            self.texts.retain(|_, t| t.used == count);
        }
        Ok(())
    }

    fn draw_tile(&mut self, tile: &Tile, to: &Pixels, part: Area, scale: f32, list: &List, write: &IDWriteFactory) -> Result<()> {
        let t = &tile.target;
        let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: -part.left as f32, M32: -part.top as f32 };
        unsafe {
            t.BeginDraw();
            t.SetTransform(&base);
            t.Clear(Some(&D2D1_COLOR_F::default()));
            let mut now = part;
            clip(t, now, &base);
            // Whatever is below something that covers the whole tile stays out.
            let first = list.steps.iter().rposition(|s| s.covers(part, scale)).unwrap_or(0);
            for step in &list.steps[first..] {
                let bounds = step.bounds.cut(part);
                if bounds.empty() {
                    continue;
                }
                let inside = step.clip.cut(part);
                if inside != now {
                    t.PopAxisAlignedClip();
                    clip(t, inside, &base);
                    now = inside;
                }
                // A step that Direct2D refuses leaves the others alone.
                let _ = self.draw_step(tile, step, bounds, &base, list, write);
            }
            t.PopAxisAlignedClip();
            t.EndDraw(None, None)?;
        }
        tile.copy(to, part)
    }

    fn draw_step(&mut self, tile: &Tile, step: &Step, bounds: Area, base: &Matrix3x2, list: &List, write: &IDWriteFactory) -> Result<()> {
        let t = &tile.target;
        let paint = |c: &Color| {
            unsafe { tile.brush.SetColor(&c.d2d()) };
            &tile.brush
        };
        let round = |r: &Rect, radius: f32| D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        let point = |x, y| Vector2 { X: x, Y: y };
        let off = OFF / base.M11;
        let zoom = Matrix3x2 { M31: 0.0, M32: 0.0, ..*base };
        unsafe {
            match &step.what {
                What::Fill { shape, radius, color } => t.FillRoundedRectangle(&round(shape, *radius), paint(color)),
                What::Edge { shape, radius, color, dashed: false } => t.DrawRoundedRectangle(&round(shape, *radius), paint(color), 1.0, None),
                What::Edge { shape, radius, color, .. } => t.DrawRoundedRectangle(&round(shape, *radius), paint(color), 1.0, &self.dashed),
                What::Shade { shape, radius, top, bottom } => {
                    let ends = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: point(shape.x, shape.y), endPoint: point(shape.x, shape.y + shape.h) };
                    let brush = t.CreateLinearGradientBrush(&ends, None, &tile.stops(*top, *bottom)?)?;
                    t.FillRoundedRectangle(&round(shape, *radius), &brush);
                }
                What::Glow { at, color } => {
                    let light = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: point(at.x, at.y), gradientOriginOffset: Vector2::default(), radiusX: at.w, radiusY: at.h };
                    let brush = t.CreateRadialGradientBrush(&light, None, &tile.stops(*color, color.alpha(0.0))?)?;
                    t.FillRectangle(&rect(at.x - at.w, at.y - at.h, at.w * 2.0, at.h * 2.0).d2d(), &brush);
                }
                What::Ring { x, y, radius, width, color } => {
                    t.DrawEllipse(&D2D1_ELLIPSE { point: point(*x, *y), radiusX: *radius, radiusY: *radius }, paint(color), *width, None);
                }
                What::Lines { points, width, color } => {
                    let brush = paint(color);
                    for p in list.points[points.clone()].windows(2) {
                        t.DrawLine(point(p[0].0, p[0].1), point(p[1].0, p[1].1), brush, *width, &self.round);
                    }
                }
                What::Outline { segs, paint: kind, way, color } => {
                    let shape = geometry(&self.d2d, &list.segs[segs.clone()], *kind)?;
                    // The brush keeps its color, so only the shape moves.
                    t.SetTransform(&(*way * *base));
                    match kind {
                        Paint::Line(w, soft) => t.DrawGeometry(&shape, paint(color), *w, if *soft { &self.round } else { &self.sharp }),
                        _ => t.FillGeometry(&shape, paint(color), None),
                    }
                    t.SetTransform(base);
                }
                What::Text { text, format, key, place, color } => {
                    if !self.texts.contains_key(key) {
                        let letters: Vec<u16> = list.text[text.clone()].encode_utf16().collect();
                        let layout = write.CreateTextLayout(&letters, format, place.w.max(0.0), place.h.max(0.0))?;
                        let over = layout.GetOverhangMetrics()?;
                        let cut = [over.left, over.top, over.right, over.bottom].iter().any(|v| *v > 0.0);
                        self.texts.insert(*key, Text { layout, cut, used: 0 });
                    }
                    let Some(ready) = self.texts.get_mut(key) else { return Ok(()) };
                    ready.used = self.count;
                    // A clip between two pixels takes longer than the text itself.
                    let options = if ready.cut { D2D1_DRAW_TEXT_OPTIONS_CLIP } else { D2D1_DRAW_TEXT_OPTIONS_NONE };
                    t.DrawTextLayout(point(place.x + off, place.y + off), &ready.layout, paint(color), options);
                }
                What::Brush { image, way, shape, radius, sharp } => {
                    let (bitmap, x, y) = Self::part(t, image, bounds, *way * zoom)?;
                    let edge = D2D1_BITMAP_BRUSH_PROPERTIES {
                        extendModeX: D2D1_EXTEND_MODE_CLAMP,
                        extendModeY: D2D1_EXTEND_MODE_CLAMP,
                        interpolationMode: if *sharp { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR },
                    };
                    let mut transform = Matrix3x2::translation(x as f32, y as f32) * *way;
                    if *sharp {
                        (transform.M31, transform.M32) = (transform.M31 + off, transform.M32 + off);
                    }
                    let brush = t.CreateBitmapBrush(&bitmap, Some(&edge), Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform }))?;
                    let all = Area::around(*shape, base.M11);
                    let inner = Area::around(shape.inset(*radius, *radius), base.M11);
                    if *radius <= 0.0 {
                        t.FillRectangle(&shape.d2d(), &brush);
                    } else if inner.empty() || shape.w < radius * 2.0 || shape.h < radius * 2.0 {
                        t.FillRoundedRectangle(&round(shape, *radius), &brush);
                    } else {
                        // Direct2D places the pixels of a picture less exactly in a round shape, and a bit different in
                        // each tile. So only the corners are round shapes.
                        let xs = [all.left, inner.left, inner.right, all.right];
                        let ys = [all.top, inner.top, inner.bottom, all.bottom];
                        for (i, y) in ys.windows(2).enumerate() {
                            for (j, x) in xs.windows(2).enumerate() {
                                let part = Area::new(x[0], y[0], x[1], y[1]).cut(bounds);
                                if part.empty() {
                                    continue;
                                }
                                clip(t, part, base);
                                if i != 1 && j != 1 {
                                    t.FillRoundedRectangle(&round(shape, *radius), &brush);
                                } else {
                                    t.FillRectangle(&shape.d2d(), &brush);
                                }
                                t.PopAxisAlignedClip();
                            }
                        }
                    }
                }
                What::Picture { image, place } => {
                    let (kx, ky) = (place.w / image.w as f32, place.h / image.h as f32);
                    let way = Matrix3x2 { M11: kx, M12: 0.0, M21: 0.0, M22: ky, M31: place.x, M32: place.y };
                    let (bitmap, x, y) = Self::part(t, image, bounds, way * zoom)?;
                    let size = bitmap.GetPixelSize();
                    let place = rect(place.x + x as f32 * kx, place.y + y as f32 * ky, size.width as f32 * kx, size.height as f32 * ky);
                    t.DrawBitmap(&bitmap, Some(&place.d2d()), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
                What::Pattern { area, dots, color } => {
                    let scale = base.M11;
                    let side = if *dots { (9.0 * scale) as usize } else { (4.0 * scale) as usize }.max(3);
                    let dot = (1.3 * scale).round().max(1.0) as usize;
                    let byte = |v: f32| (v * color.3 * 255.0) as u32;
                    let value = ((color.3 * 255.0) as u32) << 24 | byte(color.0) << 16 | byte(color.1) << 8 | byte(color.2);
                    let on = |x: usize, y: usize| if *dots { x < dot && y < dot } else { x == 0 || y == 0 };
                    let pixels: Vec<u32> = (0..side * side).map(|i| if on(i % side, i / side) { value } else { 0 }).collect();
                    let dpi = 96.0 * scale;
                    let properties = D2D1_BITMAP_PROPERTIES { pixelFormat: FORMAT, dpiX: dpi, dpiY: dpi };
                    let size = D2D_SIZE_U { width: side as u32, height: side as u32 };
                    let bitmap = t.CreateBitmap(size, Some(pixels.as_ptr().cast()), side as u32 * 4, &properties)?;
                    let repeat = D2D1_BITMAP_BRUSH_PROPERTIES {
                        extendModeX: D2D1_EXTEND_MODE_WRAP,
                        extendModeY: D2D1_EXTEND_MODE_WRAP,
                        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    };
                    t.FillRectangle(&area.d2d(), &t.CreateBitmapBrush(&bitmap, Some(&repeat), None)?);
                }
                What::Erase => t.Clear(Some(&D2D1_COLOR_F::default())),
            }
        }
        Ok(())
    }

    /// Copies the pixels of a picture that these pixels of the window need, and says where they start.
    /// `way` goes from the pixels of the picture to the ones of the window.
    fn part(t: &ID2D1RenderTarget, image: &Image, bounds: Area, way: Matrix3x2) -> Result<(ID2D1Bitmap, u32, u32)> {
        // The way has no slant, so two corners are enough.
        let det = way.M11 * way.M22 - way.M12 * way.M21;
        let back = |x: i32, y: i32| {
            let (x, y) = (x as f32 - way.M31, y as f32 - way.M32);
            ((x * way.M22 - y * way.M21) / det, (y * way.M11 - x * way.M12) / det)
        };
        let (a, b) = (back(bounds.left, bounds.top), back(bounds.right, bounds.bottom));
        // Soft pixels mix with the next ones.
        let first = |a: f32, b: f32, max: u32| ((a.min(b).floor() - 2.0).max(0.0) as u32).min(max - 1);
        let last = |a: f32, b: f32, max: u32| ((a.max(b).ceil() + 2.0).max(1.0) as u32).min(max);
        let (x, y) = (first(a.0, b.0, image.w), first(a.1, b.1, image.h));
        let size = D2D_SIZE_U { width: last(a.0, b.0, image.w).max(x + 1) - x, height: last(a.1, b.1, image.h).max(y + 1) - y };
        let properties = D2D1_BITMAP_PROPERTIES { pixelFormat: FORMAT, dpiX: 96.0, dpiY: 96.0 };
        // `Canvas` made sure that the picture has all its pixels.
        let start = unsafe { image.pixels.as_ptr().add(y as usize * image.w as usize + x as usize) };
        Ok((unsafe { t.CreateBitmap(size, Some(start.cast()), image.w * 4, &properties)? }, x, y))
    }
}
