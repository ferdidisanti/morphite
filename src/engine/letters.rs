//! Letters as pixels: the cells of ASCII Maker, and the captions of GIF Maker. Windows draws them, with colored emoji.

use super::paint;
use morphite_pixels::frame::{Frame, Glyphs};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{HSTRING, Result, w};
use windows_numerics::Vector2;

struct Tools {
    d2d: ID2D1Factory,
    write: IDWriteFactory,
}

thread_local! {
    static TOOLS: Tools = Tools::new().expect("Direct2D is a part of Windows");
}

impl Tools {
    fn new() -> Result<Tools> {
        unsafe { Ok(Tools { d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? }) }
    }

    fn format(&self, family: &str, bold: bool, size: f32) -> Result<IDWriteTextFormat> {
        let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        unsafe {
            let f = self.write.CreateTextFormat(&HSTRING::from(family), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            Ok(f)
        }
    }

    /// Lets `draw` paint on a clear picture.
    fn paint(&self, w: usize, h: usize, draw: impl FnOnce(&ID2D1DCRenderTarget) -> Result<()>) -> Result<Frame> {
        let mut out = Frame::new(w, h, [0; 4]);
        unsafe {
            let form = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let props = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, pixelFormat: form, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let target = self.d2d.CreateDCRenderTarget(&props)?;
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
                target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let drawn = draw(&target);
                target.EndDraw(None, None)?;
                drawn
            };
            let done = paint();
            let _ = GdiFlush();
            if done.is_ok() {
                // Direct2D multiplied the colors with their alpha.
                paint::undo_alpha(std::slice::from_raw_parts(bits.cast::<u8>(), w * h * 4), out.px.as_flattened_mut());
            }
            SelectObject(memory, old);
            let _ = DeleteDC(memory);
            let _ = DeleteObject(bitmap.into());
            done?;
        }
        Ok(out)
    }
}

fn color(c: u32, a: f32) -> D2D1_COLOR_F {
    let [r, g, b] = [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0);
    D2D1_COLOR_F { r, g, b, a }
}

/// The fonts of ASCII Maker. Windows has all of them.
pub const MONO: [&str; 3] = ["Consolas", "Courier New", "Cascadia Mono"];
/// The fonts of captions, and which of them are bold.
pub const CAPTIONS: [(&str, bool); 3] = [("Segoe UI", true), ("Impact", false), ("Consolas", true)];

/// How many sizes and styles stay in memory. A preview goes through all presets again and again.
const KEPT: usize = 40;
type Key = (String, usize, usize, usize);
static CELLS: Mutex<Vec<(Key, Arc<Glyphs>)>> = Mutex::new(vec![]);

/// The shapes of these letters, each in a cell with this size.
pub fn cells(text: &str, w: usize, h: usize, font: usize) -> Arc<Glyphs> {
    let key = (text.to_string(), w, h, font);
    let kept = || CELLS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = kept().iter().find(|k| k.0 == key) {
        return found.1.clone();
    }
    let chars: Vec<char> = text.chars().collect();
    let made = TOOLS.with(|t| draw_cells(t, &chars, w, h, MONO[font.min(2)])).unwrap_or_default();
    // Without a picture of a letter, its cell stays empty.
    let cover = if made.is_empty() { vec![0; chars.len() * w * h] } else { made };
    let made = Arc::new(Glyphs { w, h, chars, cover });
    let mut kept = kept();
    kept.push((key, made.clone()));
    if kept.len() > KEPT {
        kept.remove(0);
    }
    made
}

fn draw_cells(t: &Tools, chars: &[char], w: usize, h: usize, family: &str) -> Result<Vec<u8>> {
    // The letters of these fonts are 0.55 as wide as high.
    let size = (h as f32).min(w as f32 / 0.5).max(1.0);
    let format = t.format(family, false, size)?;
    unsafe {
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
    }
    // One cell below the other, so that the pixels are in the right order.
    let picture = t.paint(w, h * chars.len(), |target| unsafe {
        let brush = target.CreateSolidColorBrush(&color(0xFFFFFF, 1.0), None)?;
        for (i, c) in chars.iter().enumerate() {
            let cell = D2D_RECT_F { left: 0.0, top: (i * h) as f32, right: w as f32, bottom: ((i + 1) * h) as f32 };
            let text: Vec<u16> = c.encode_utf16(&mut [0; 2]).to_vec();
            target.DrawText(&text, &format, &cell, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
        Ok(())
    })?;
    Ok(picture.px.iter().map(|p| p[3]).collect())
}

/// How a caption looks.
#[derive(Clone, PartialEq, Debug)]
pub struct Caption {
    pub text: String,
    /// In pixels.
    pub size: f32,
    pub color: u32,
    /// A place in `CAPTIONS`.
    pub font: usize,
    pub outline: bool,
    /// The lines break here. `None` keeps the text in one line.
    pub wide: Option<f32>,
}

/// Draws a caption. The picture is as large as the text.
pub fn caption(c: &Caption) -> Option<Frame> {
    if c.text.trim().is_empty() {
        return None;
    }
    TOOLS.with(|t| draw_caption(t, c)).ok()
}

fn draw_caption(t: &Tools, c: &Caption) -> Result<Frame> {
    let (family, bold) = CAPTIONS[c.font.min(2)];
    let format = t.format(family, bold, c.size.max(2.0))?;
    let edge = if c.outline { (c.size * 0.065).max(1.0) } else { 0.0 };
    let text: Vec<u16> = c.text.replace("\r\n", "\n").encode_utf16().collect();
    unsafe {
        if c.wide.is_none() {
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        }
        let layout = t.write.CreateTextLayout(&text, &format, c.wide.unwrap_or(16.0).max(16.0), 1e5)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut m)?;
        let (w, h) = ((m.width + 2.0 * edge).ceil() + 4.0, (m.height + 2.0 * edge).ceil() + 2.0);
        let at = Vector2 { X: edge + 2.0 - m.left, Y: edge + 1.0 };
        t.paint(w.clamp(1.0, 16000.0) as usize, h.clamp(1.0, 16000.0) as usize, |target| {
            if edge > 0.0 {
                let dark = target.CreateSolidColorBrush(&color(0x0A0A0C, 1.0), None)?;
                for i in 0..16 {
                    let (s, k) = (i as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
                    target.DrawTextLayout(Vector2 { X: at.X + k * edge, Y: at.Y + s * edge }, &layout, &dark, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            let brush = target.CreateSolidColorBrush(&color(c.color, 1.0), None)?;
            target.DrawTextLayout(at, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_letters_cover_more() {
        let g = cells(" .:-=+*#%@", 11, 22, 0);
        let ink = |i: usize| g.cover[i * 11 * 22..(i + 1) * 11 * 22].iter().map(|v| *v as u32).sum::<u32>();
        assert_eq!(ink(0), 0);
        assert!(ink(1) > 0 && ink(1) < ink(4) && ink(4) < ink(9));
        assert!(Arc::ptr_eq(&g, &cells(" .:-=+*#%@", 11, 22, 0)));
    }

    #[test]
    fn captions_break_and_have_an_edge() {
        let c = Caption { text: "Hello there \u{1F600}".into(), size: 40.0, color: 0xFFFFFF, font: 0, outline: true, wide: None };
        let one = caption(&c).unwrap();
        let two = caption(&Caption { wide: Some(140.0), ..c.clone() }).unwrap();
        assert!(one.w > one.h * 3 && two.h > one.h * 3 / 2, "{} {} {} {}", one.w, one.h, two.w, two.h);
        assert!(one.px.iter().any(|p| p[3] > 250 && p[0] < 20) && one.px.iter().any(|p| *p == [255; 4]));
        // The emoji keeps its colors.
        assert!(one.px.iter().any(|p| p[3] > 250 && p[0] > 200 && p[2] < 120));
        assert!(caption(&Caption { text: " ".into(), ..c }).is_none());
    }
}
