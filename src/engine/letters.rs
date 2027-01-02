//! Letters as pixels: the cells of ASCII Maker. Windows draws them.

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
}
