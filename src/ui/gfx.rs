//! Drawing with Direct2D on the CPU. No GPU device is created, which keeps memory use low.

use std::collections::HashMap;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::core::{HSTRING, Result, w};
use windows_numerics::Vector2;

/// Red, green, blue and alpha, each 0 to 1.
#[derive(Clone, Copy)]
pub struct Color(pub f32, pub f32, pub f32, pub f32);

pub const fn white(alpha: f32) -> Color {
    Color(1.0, 0.98, 0.95, alpha)
}

pub const fn black(alpha: f32) -> Color {
    Color(0.0, 0.0, 0.0, alpha)
}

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
    text_family: HSTRING,
    icon_family: HSTRING,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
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
            Ok(Gfx { d2d, write, fonts: HashMap::new(), text_family, icon_family })
        }
    }

    fn format(&mut self, font: Font, size: f32, align: Align, wrap: bool) -> Result<IDWriteTextFormat> {
        let key = (font, (size * 10.0) as u32, align, wrap);
        if let Some(f) = self.fonts.get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let family = if font == Font::Icon { &self.icon_family } else { &self.text_family };
            let weight = if font == Font::Medium { DWRITE_FONT_WEIGHT_MEDIUM } else { DWRITE_FONT_WEIGHT_NORMAL };
            let f = self.write.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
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
    pub fn paint(&mut self, hwnd: HWND, scale: f32, draw: impl FnOnce(&mut Canvas)) -> Result<()> {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let screen = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
            let result = self.paint_to(screen, client, scale, draw);
            let _ = EndPaint(hwnd, &ps);
            result
        }
    }

    unsafe fn paint_to(&mut self, screen: HDC, r: RECT, scale: f32, draw: impl FnOnce(&mut Canvas)) -> Result<()> {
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
            let result = self.draw_on(memory, r, scale, draw);
            let _ = BitBlt(screen, 0, 0, r.right, r.bottom, Some(memory), 0, 0, SRCCOPY);
            SelectObject(memory, old);
            let _ = DeleteDC(memory);
            let _ = DeleteObject(bitmap.into());
            result
        }
    }

    unsafe fn draw_on(&mut self, dc: HDC, r: RECT, scale: f32, draw: impl FnOnce(&mut Canvas)) -> Result<()> {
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
            let mut canvas = Canvas { gfx: self, target, brush, w, h, scale };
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
    pub w: f32,
    pub h: f32,
    scale: f32,
}

impl Canvas<'_> {
    fn paint(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 }) };
        &self.brush
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.FillRoundedRectangle(&shape, self.paint(c)) };
    }

    pub fn stroke(&self, r: Rect, radius: f32, c: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.inset(0.5, 0.5).d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawRoundedRectangle(&shape, self.paint(c), 1.0, None) };
    }

    pub fn text(&mut self, text: &str, r: Rect, font: Font, size: f32, align: Align, c: Color) {
        self.draw_text(text, r, font, size, align, false, c);
    }

    /// Draws text that breaks into lines, starting at the top of the area.
    pub fn paragraph(&mut self, text: &str, r: Rect, size: f32, c: Color) {
        self.draw_text(text, r, Font::Regular, size, Align::Left, true, c);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(&mut self, text: &str, r: Rect, font: Font, size: f32, align: Align, wrap: bool, c: Color) {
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

    /// Fills the area with a vertical gradient.
    pub fn shade(&self, r: Rect, stops: &[(f32, Color)]) {
        let stops: Vec<_> = stops
            .iter()
            .map(|(at, c)| D2D1_GRADIENT_STOP { position: *at, color: D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 } })
            .collect();
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: r.x, Y: r.y },
            endPoint: Vector2 { X: r.x, Y: r.y + r.h },
        };
        unsafe {
            let Ok(list) = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else {
                return;
            };
            if let Ok(brush) = self.target.CreateLinearGradientBrush(&line, None, &list) {
                self.target.FillRectangle(&r.d2d(), &brush);
            }
        }
    }

    /// Draws a fine grid of dark lines that fades out towards the bottom.
    pub fn grid(&self, r: Rect, strength: f32) {
        const SIDE: usize = 4;
        let mut tile = [0u32; SIDE * SIDE];
        for (i, pixel) in tile.iter_mut().enumerate() {
            if i % SIDE == 0 || i / SIDE == 0 {
                *pixel = 0xFF00_0000;
            }
        }
        let size = D2D_SIZE_U { width: SIDE as u32, height: SIDE as u32 };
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
            let Ok(bitmap) = self.target.CreateBitmap(size, data, SIDE as u32 * 4, &properties) else { return };
            let Ok(brush) = self.target.CreateBitmapBrush(&bitmap, Some(&repeat), None) else { return };
            // Bands that match the tile height keep the lines aligned.
            let band = SIDE as f32 * 2.0 / self.scale;
            let count = (r.h / band) as usize;
            for i in 0..count {
                brush.SetOpacity(strength * (1.0 - i as f32 / count as f32));
                self.target.FillRectangle(&rect(r.x, r.y + i as f32 * band, r.w, band).d2d(), &brush);
            }
        }
    }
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

/// Asks Windows to blur what is behind the window, with dark colors and round corners.
/// `menu` is for a window that never gets the focus.
pub fn blur_behind(hwnd: HWND, menu: bool) {
    unsafe {
        let set = |what: DWMWINDOWATTRIBUTE, value: i32| {
            let _ = DwmSetWindowAttribute(hwnd, what, (&raw const value).cast(), 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
        if menu {
            blur_inactive(hwnd);
        } else {
            set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW.0);
        }
        let border = COLORREF(0x0040_3C3A);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const border).cast(), 4);
        let all = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &all);
    }
}

/// Windows turns the normal blur off for windows without the focus. This older call keeps it on.
/// It is not documented, so it is looked up at run time. Without it the menu has a solid color.
unsafe fn blur_inactive(hwnd: HWND) {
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
        let policy = Policy { state: ACRYLIC_BLUR, flags: 0, tint: 0x8A1C_1E20, animation: 0 };
        call(hwnd, &Attribute { id: ACCENT_POLICY, data: &policy, size: size_of::<Policy>() });
    }
}
