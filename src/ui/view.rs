//! Draws the window and the menus. Each function also records which areas can be clicked.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::state::{Hit, Mark, Menu, MenuKind, State, Status, ago, file_size};
use crate::engine::engines;
use crate::formats::{Cat, Fmt, Quality, detect, quality};
use crate::settings::{Flag, Num, Paint};

/// Glyphs from the icon font that ships with Windows.
pub mod glyph {
    pub const CLOSE: char = '\u{E8BB}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const SETTINGS: char = '\u{E713}';
    pub const CHEVRON: char = '\u{E70D}';
    pub const ADD: char = '\u{E710}';
    pub const UP: char = '\u{E74A}';
    pub const STOP: char = '\u{E71A}';
    pub const SEARCH: char = '\u{E721}';
    pub const CHECK: char = '\u{E73E}';
    pub const STAR: char = '\u{E734}';
    pub const STAR_FULL: char = '\u{E735}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const REMOVE: char = '\u{E711}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const INFO: char = '\u{E946}';
    pub const UNDO: char = '\u{E7A7}';
    pub const WARNING: char = '\u{E7BA}';
}

fn category_icon(cat: Cat) -> char {
    match cat {
        Cat::Image => '\u{E8B9}',
        Cat::Video => '\u{E714}',
        Cat::Audio => '\u{E8D6}',
        Cat::Document => '\u{E8A5}',
        Cat::Data => '\u{E80A}',
        Cat::Archive => '\u{E7B8}',
    }
}

/// How strong text is.
const TEXT: f32 = 0.93;
const DIM: f32 = 0.62;
const FAINT: f32 = 0.42;

const WARM: Color = Color(0.95, 0.52, 0.40, 1.0);
const GOLD: Color = Color(0.98, 0.65, 0.15, 1.0);
const GREEN: Color = Color(0.45, 0.83, 0.62, 1.0);
const BLACK: Color = Color(0.0, 0.0, 0.0, 1.0);

pub const TITLE_HEIGHT: f32 = 44.0;
pub const MENU_SIZE: (f32, f32) = (600.0, 424.0);
pub const FONT_MENU_SIZE: (f32, f32) = (300.0, 380.0);
pub const ROW: f32 = 38.0;
const SIDEBAR: f32 = 216.0;
const PANEL: f32 = 268.0;
const RAIL: f32 = 50.0;
const LIST: f32 = 340.0;
const FOOTER: f32 = 50.0;
const HEADER: f32 = 50.0;
/// Files that fit in the details panel without scrolling.
pub const FILE_ROWS: usize = 6;
pub const FILE_ROW: f32 = 28.0;

/// The part of a menu that shows the rows.
pub fn list_area(kind: MenuKind) -> Rect {
    if kind == MenuKind::Font {
        rect(0.0, HEADER + 6.0, FONT_MENU_SIZE.0, FONT_MENU_SIZE.1 - HEADER - 12.0)
    } else {
        rect(RAIL, HEADER + 6.0, LIST, MENU_SIZE.1 - HEADER - FOOTER - 12.0)
    }
}

pub struct Hits {
    pub areas: Vec<(Rect, Hit)>,
    hover: Hit,
    /// Areas outside this range of y cannot be clicked.
    range: Option<(f32, f32)>,
}

impl Hits {
    pub fn new(hover: Hit) -> Self {
        Hits { areas: vec![], hover, range: None }
    }

    /// Registers an area and returns whether the mouse is over it.
    fn add(&mut self, mut r: Rect, hit: Hit) -> bool {
        if let Some((top, bottom)) = self.range {
            let end = (r.y + r.h).min(bottom);
            r.y = r.y.max(top);
            r.h = end - r.y;
            if r.h <= 0.0 {
                return false;
            }
        }
        self.areas.push((r, hit));
        self.hover == hit
    }
}

fn background(c: &Canvas, s: &State, area: Rect) {
    let base = c.t.base;
    let set = &s.settings;
    c.clip(area);
    let all = rect(0.0, 0.0, c.w, c.h);
    match set.num(Num::Background) {
        2 if s.see_through => c.fill(all, 0.0, base.alpha(set.part(Num::Tint))),
        1 => {
            c.fill(all, 0.0, base);
            if let Some(b) = &s.backdrop {
                c.picture(b, all, set.num(Num::ImageFit));
                c.fill(all, 0.0, base.alpha(set.part(Num::ImageDim)));
            }
        }
        _ => c.fill(all, 0.0, base),
    }
    let pattern = set.num(Num::Pattern);
    if pattern > 0 {
        // Dark lines show up on a picture. On a plain color, light ones do.
        let strength = set.part(Num::PatternStrength);
        let color = if set.num(Num::Background) == 0 { c.t.ink(strength * 0.16) } else { BLACK.alpha(strength * 0.7) };
        c.pattern(all, pattern == 2, color);
    }
    c.unclip();
}

fn panel(c: &Canvas, r: Rect, lift: f32) {
    c.fill(r, c.t.radius, c.t.base.mix(c.t.ink, lift).alpha(c.t.panel));
    if c.t.borders {
        c.stroke(r, c.t.radius, c.t.ink(0.11));
    }
}

fn small_radius(c: &Canvas) -> f32 {
    (c.t.radius * 0.6).min(8.0)
}

fn icon_button(c: &mut Canvas, hits: &mut Hits, r: Rect, icon: char, size: f32, hit: Hit) {
    let hover = hits.add(r, hit);
    if hover {
        c.fill(r, small_radius(c), c.t.ink(0.10));
    }
    c.icon(icon, r, size, c.t.ink(if hover { TEXT } else { DIM }));
}

/// A button with a small drawing of a window and its side panel.
fn layout_button(c: &mut Canvas, hits: &mut Hits, r: Rect, right: bool, on: bool, hit: Hit) {
    let hover = hits.add(r, hit);
    if hover {
        c.fill(r, small_radius(c), c.t.ink(0.10));
    }
    let color = c.t.ink(if hover { TEXT } else { DIM });
    let box_ = rect((r.x + r.w / 2.0 - 7.5).round(), (r.y + r.h / 2.0 - 6.5).round(), 15.0, 13.0);
    c.stroke(box_, 3.0, color);
    let x = box_.x + if right { 10.0 } else { 4.0 };
    c.fill(rect(x, box_.y + 1.0, 1.0, 11.0), 0.0, color);
    if on {
        let side = if right { rect(x + 1.0, box_.y + 1.0, 3.0, 11.0) } else { rect(box_.x + 1.0, box_.y + 1.0, 3.0, 11.0) };
        c.fill(side, 0.0, color.alpha(0.35));
    }
}

/// The select box. Returns its area.
fn select_box(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, label: Option<&str>, open: bool, hit: Hit) -> Rect {
    let text = label.unwrap_or("select");
    let width = c.measure(text, Medium, 15.0) + 44.0;
    let r = rect(x, y, width, 34.0);
    let hover = hits.add(r, hit);
    c.fill(r, small_radius(c), c.t.ink(if open { 0.18 } else if hover { 0.14 } else { 0.085 }));
    let ink = c.t.ink(if label.is_some() { TEXT } else { DIM });
    c.text(text, rect(r.x + 12.0, r.y, r.w - 32.0, r.h), Medium, 15.0, Left, ink);
    c.icon(glyph::CHEVRON, rect(r.x + r.w - 28.0, r.y + 1.0, 18.0, r.h), 9.0, c.t.ink(DIM));
    r
}

/// A button with text. Returns its width.
fn button(c: &mut Canvas, hits: &mut Hits, right: f32, y: f32, text: &str, hit: Hit) -> f32 {
    let w = (c.measure(text, Regular, 12.5) + 26.0).min(240.0);
    let r = rect(right - w, y, w, 30.0);
    let hover = hits.add(r, hit);
    c.fill(r, small_radius(c), c.t.ink(if hover { 0.14 } else { 0.08 }));
    c.text(text, r.inset(10.0, 0.0), Regular, 12.5, Center, c.t.ink(TEXT));
    w
}

fn toggle(c: &mut Canvas, hits: &mut Hits, right: f32, y: f32, on: bool, hit: Hit) {
    let r = rect(right - 36.0, y, 36.0, 20.0);
    let hover = hits.add(r.inset(-6.0, -6.0), hit);
    let color = if on { c.t.accent } else { c.t.ink(if hover { 0.26 } else { 0.18 }) };
    c.fill(r, 10.0, color);
    let knob = if on { c.t.accent.contrast() } else { c.t.ink(0.85) };
    c.circle(r.x + if on { 26.0 } else { 10.0 }, y + 10.0, 7.0, knob);
}

/// Draws the main window.
pub fn main_window(c: &mut Canvas, s: &mut State, maximized: bool, hits: &mut Hits) {
    let all = rect(0.0, 0.0, c.w, c.h);
    background(c, s, all);

    let side = if s.settings.on(Flag::Sidebar) && c.w >= 620.0 { SIDEBAR } else { 0.0 };
    let details = s.settings.on(Flag::Panel) && c.w >= side + PANEL + 420.0;
    let right = c.w - if details { PANEL + 24.0 } else { 0.0 };
    center(c, s, hits, rect(side, 0.0, right - side, c.h));
    if details {
        details_panel(c, s, hits, rect(c.w - PANEL - 14.0, TITLE_HEIGHT + 4.0, PANEL, c.h - TITLE_HEIGHT - 18.0));
    }
    sidebar(c, s, hits, side);

    if s.page.is_some() {
        c.fill(all, 0.0, BLACK.alpha(0.5));
        settings_window(c, s, hits);
    }

    let mut x = c.w - 44.0;
    for (icon, hit) in [
        (glyph::CLOSE, Hit::Close),
        (if maximized { glyph::RESTORE } else { glyph::MAXIMIZE }, Hit::Maximize),
        (glyph::MINIMIZE, Hit::Minimize),
    ] {
        icon_button(c, hits, rect(x, 8.0, 36.0, 28.0), icon, 10.0, hit);
        x -= 40.0;
    }
    if s.page.is_none() {
        layout_button(c, hits, rect(x - 6.0, 8.0, 36.0, 28.0), true, details, Hit::Toggle(Flag::Panel));
    }
}

fn sidebar(c: &mut Canvas, s: &State, hits: &mut Hits, width: f32) {
    if width > 0.0 {
        let color = c.t.base.mix(if c.t.dark() { BLACK } else { c.t.ink }, if c.t.dark() { 0.25 } else { 0.04 });
        c.fill(rect(0.0, 0.0, width, c.h), 0.0, color.alpha(c.t.panel));
        if c.t.borders {
            c.fill(rect(width - 1.0, 0.0, 1.0, c.h), 0.0, c.t.ink(0.09));
        }
        c.text("Morphite", rect(48.0, 8.0, width - 56.0, 28.0), Medium, 14.0, Left, c.t.ink(TEXT));

        let mut y = 54.0;
        side_row(c, hits, &mut y, width, glyph::ADD, "New conversion", "", TEXT, Hit::New);

        y += 12.0;
        let favorites = s.favorites();
        if !favorites.is_empty() {
            heading(c, "Quick formats", &mut y, width);
        }
        for (i, f) in favorites.iter().enumerate().take(6) {
            let strength = if s.fits(f) { DIM + 0.1 } else { 0.28 };
            let selected = s.target == Some(*f);
            if selected {
                c.fill(rect(8.0, y, width - 16.0, 30.0), small_radius(c), c.t.accent.alpha(0.24));
            }
            let strength = if selected { TEXT } else { strength };
            side_row(c, hits, &mut y, width, category_icon(f.cat), &format!("To {}", f.name), "", strength, Hit::Quick(i));
        }

        y += 12.0;
        heading(c, "Recent", &mut y, width);
        let room = ((c.h - 56.0 - y) / 30.0).max(0.0) as usize;
        if s.recent.is_empty() && room > 0 {
            let hint = rect(16.0, y, width - 28.0, 24.0);
            c.text("Converted files appear here", hint, Regular, 12.0, Left, c.t.ink(FAINT));
        }
        for (i, r) in s.recent.iter().enumerate().take(room) {
            let name = r.path.file_name().unwrap_or_default().to_string_lossy();
            let icon = detect(&r.path).map_or('\u{E8A5}', |f| category_icon(f.cat));
            side_row(c, hits, &mut y, width, icon, &name, &ago(r.time), DIM + 0.1, Hit::Recent(i));
        }
    }
    layout_button(c, hits, rect(8.0, 8.0, 34.0, 28.0), false, width > 0.0, Hit::Toggle(Flag::Sidebar));
    let y = c.h - 42.0;
    icon_button(c, hits, rect(8.0, y, 34.0, 30.0), glyph::SETTINGS, 15.0, Hit::Settings(0));
    if width > 0.0 {
        icon_button(c, hits, rect(48.0, y, 34.0, 30.0), glyph::FOLDER, 15.0, Hit::OpenFolder);
        icon_button(c, hits, rect(88.0, y, 34.0, 30.0), glyph::KEYBOARD, 15.0, Hit::Settings(5));
        icon_button(c, hits, rect(128.0, y, 34.0, 30.0), glyph::INFO, 15.0, Hit::Settings(6));
    }
}

fn heading(c: &mut Canvas, text: &str, y: &mut f32, width: f32) {
    c.text(text, rect(16.0, *y, width - 24.0, 24.0), Regular, 11.5, Left, c.t.ink(FAINT));
    *y += 26.0;
}

#[allow(clippy::too_many_arguments)]
fn side_row(
    c: &mut Canvas,
    hits: &mut Hits,
    y: &mut f32,
    width: f32,
    icon: char,
    text: &str,
    note: &str,
    strength: f32,
    hit: Hit,
) {
    let r = rect(8.0, *y, width - 16.0, 30.0);
    if hits.add(r, hit) {
        c.fill(r, small_radius(c), c.t.ink(0.07));
    }
    c.icon(icon, rect(r.x + 7.0, r.y, 20.0, r.h), 13.0, c.t.ink(strength));
    let note_w = if note.is_empty() { 0.0 } else { c.measure(note, Regular, 11.5) + 8.0 };
    c.text(text, rect(r.x + 34.0, r.y, r.w - 42.0 - note_w, r.h), Regular, 13.0, Left, c.t.ink(strength));
    c.text(note, rect(r.x + r.w - 8.0 - note_w, r.y, note_w, r.h), Regular, 11.5, Right, c.t.ink(FAINT));
    *y += 30.0;
}

/// The title, the sentence and the drop area.
fn center(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let w = (area.w - 48.0).min(580.0);
    let x = (area.x + (area.w - w) / 2.0).round();
    let drop_h = 168.0;
    let total = 46.0 + 20.0 + 62.0 + 12.0 + drop_h + 36.0;
    let mut y = ((c.h - total) / 2.0).max(TITLE_HEIGHT).round();
    c.text("What should we convert?", rect(x, y, w, 46.0), Regular, 28.0, Center, c.t.ink(TEXT));
    y += 66.0;

    // The sentence: Convert [select] to [select].
    let line = rect(x, y, w, 62.0);
    panel(c, line, 0.05);
    let word = |c: &mut Canvas, x: f32, text: &str| {
        let w = c.measure(text, Regular, 15.0);
        c.text(text, rect(x, y + 14.0, w + 4.0, 34.0), Regular, 15.0, Left, c.t.ink(DIM));
        x + w + 10.0
    };
    let source = s.source_label();
    let menu_open = |s: &State, kind| s.menu.as_ref().is_some_and(|m| m.kind == kind);
    let at = word(c, x + 18.0, "Convert");
    let r = select_box(c, hits, at, y + 14.0, source.as_deref(), menu_open(s, MenuKind::Source), Hit::Source);
    s.anchors.0 = r;
    let at = word(c, r.x + r.w + 10.0, "to");
    let open = menu_open(s, MenuKind::Target);
    s.anchors.1 = select_box(c, hits, at, y + 14.0, s.target.map(|t| t.name), open, Hit::Target);

    let running = s.running.is_some();
    let ready = running || s.can_start();
    let go = rect(x + w - 48.0, y + 14.0, 34.0, 34.0);
    let hover = hits.add(go, if running { Hit::Stop } else { Hit::Start }) && ready;
    let (fill, ink) = if ready {
        (if hover { c.t.accent.mix(c.t.ink, 0.15) } else { c.t.accent }, c.t.accent.contrast())
    } else {
        (c.t.ink(0.10), c.t.ink(FAINT))
    };
    c.circle(go.x + 17.0, go.y + 17.0, 17.0, fill);
    c.icon(if running { glyph::STOP } else { glyph::UP }, go, 13.0, ink);
    if let Status::Working { progress, .. } = &s.status {
        let track = rect(x + 14.0, y + 59.5, w - 28.0, 2.0);
        c.fill(rect(track.x, track.y, track.w * progress, 2.0), 1.0, c.t.accent);
    }
    y += 74.0;

    // The drop area.
    let drop = rect(x, y, w, drop_h);
    let hover = hits.add(drop, Hit::AddFiles) && !running;
    c.fill(drop, c.t.radius, c.t.base.mix(c.t.ink, if hover { 0.08 } else { 0.035 }).alpha(c.t.panel));
    c.dashes(drop, c.t.radius, if hover { c.t.accent } else { c.t.ink(0.24) });
    let (mid, top) = (x + w / 2.0, y + 34.0);
    if s.files.is_empty() {
        drop_icon(c, mid, top, if hover { c.t.accent.mix(c.t.ink, 0.35) } else { c.t.ink(DIM) });
        c.text("Drop files here", rect(x, top + 52.0, w, 24.0), Medium, 15.0, Center, c.t.ink(TEXT));
        c.text("or click to choose them", rect(x, top + 76.0, w, 20.0), Regular, 12.5, Center, c.t.ink(FAINT));
    } else {
        let icon = s.files.first().and_then(|f| detect(f)).map_or('\u{E8A5}', |f| category_icon(f.cat));
        c.icon(icon, rect(mid - 24.0, top - 4.0, 48.0, 44.0), 30.0, c.t.ink(DIM + 0.1));
        c.text(&s.files_label(), rect(x + 40.0, top + 48.0, w - 80.0, 24.0), Medium, 15.0, Center, c.t.ink(TEXT));
        let size = file_size(s.sizes.iter().sum());
        let hint = if running { size } else { format!("{size}, click or drop to add more") };
        c.text(&hint, rect(x, top + 74.0, w, 20.0), Regular, 12.5, Center, c.t.ink(FAINT));
        if !running {
            icon_button(c, hits, rect(x + w - 38.0, y + 8.0, 30.0, 30.0), glyph::REMOVE, 10.0, Hit::ClearFiles);
        }
    }
    y += drop_h + 8.0;

    // Where files go, and what happened.
    let place = s.folder_label();
    let place_w = c.measure(&place, Regular, 12.5).min(200.0);
    let folder = rect(x, y, place_w + 38.0, 28.0);
    let hover = hits.add(folder, Hit::Settings(4));
    let ink = c.t.ink(if hover { TEXT } else { DIM });
    c.icon(glyph::FOLDER, rect(folder.x + 6.0, y, 18.0, 28.0), 13.0, ink);
    c.text(&place, rect(folder.x + 30.0, y, place_w + 4.0, 28.0), Regular, 12.5, Left, ink);
    let left = folder.x + folder.w + 12.0;
    let status = rect(left, y, x + w - 8.0 - left, 28.0);
    match &s.status {
        Status::Idle => {}
        Status::Working { done, total, progress } => {
            let percent = (progress * 100.0) as u32;
            let text = if *total > 1 { format!("{} of {total}  {percent}%", done + 1) } else { format!("{percent}%") };
            c.text(&text, status, Regular, 12.5, Right, c.t.ink(DIM));
        }
        Status::Done(text) => {
            let hover = hits.add(status, Hit::Reveal);
            let ink = if hover { c.t.ink(TEXT) } else { c.t.status(GREEN) };
            c.text(text, status, Regular, 12.5, Right, ink);
        }
        Status::Failed(text) => c.text(text, status, Regular, 12.5, Right, c.t.status(WARM)),
    }
}

/// An arrow that points down into a tray. `x` is the middle and `y` the top.
fn drop_icon(c: &Canvas, x: f32, y: f32, color: Color) {
    c.lines(&[(x, y), (x, y + 23.0)], 1.8, color);
    c.lines(&[(x - 8.0, y + 15.0), (x, y + 23.0), (x + 8.0, y + 15.0)], 1.8, color);
    let tray = [
        (x - 18.0, y + 22.0),
        (x - 18.0, y + 31.0),
        (x - 17.0, y + 33.5),
        (x - 14.5, y + 34.5),
        (x + 14.5, y + 34.5),
        (x + 17.0, y + 33.5),
        (x + 18.0, y + 31.0),
        (x + 18.0, y + 22.0),
    ];
    c.lines(&tray, 1.8, color);
}

/// The panel on the right: the files, what the conversion does to them, options and free space.
fn details_panel(c: &mut Canvas, s: &State, hits: &mut Hits, area: Rect) {
    let rows = s.files.len().min(FILE_ROWS);
    let files_h = 46.0 + if rows == 0 { 26.0 } else { rows as f32 * FILE_ROW + 8.0 };
    let result_h = if s.last.is_some() { 146.0 } else { 112.0 };
    let options_h = 36.0 * 3.0 + 12.0;
    let disk_h = 46.0;
    let full = files_h + result_h + options_h + disk_h;
    // A low window shows the sections that fit.
    let mut left = area.h;
    let mut h = 0.0;
    let shown = [files_h, result_h, options_h, disk_h].map(|part| {
        let fits = left >= part;
        left -= part;
        h += if fits { part } else { 0.0 };
        fits
    });
    panel(c, rect(area.x, area.y, area.w, h.min(full)), 0.05);
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    let divider = |c: &Canvas, y: f32| c.fill(rect(area.x, y, area.w, 1.0), 0.0, c.t.ink(0.08));
    let mut y = area.y;

    if shown[0] {
        let title = match s.files.len() {
            0 => "Files".into(),
            1 => "1 file".into(),
            n => format!("{n} files"),
        };
        c.text(&title, rect(x, y + 10.0, w, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
        if rows == 0 {
            c.text("Nothing selected yet", rect(x, y + 38.0, w, 22.0), Regular, 12.5, Left, c.t.ink(FAINT));
        } else {
            let total = file_size(s.sizes.iter().sum());
            c.text(&total, rect(x, y + 10.0, w, 26.0), Regular, 12.5, Right, c.t.ink(DIM));
            let list = rect(area.x, y + 42.0, area.w, rows as f32 * FILE_ROW);
            file_list(c, s, hits, list);
        }
        y += files_h;
    }

    if shown[1] {
        divider(c, y);
        let source = s.source_label();
        let title = match (&source, s.target) {
            (Some(a), Some(b)) => format!("{a} to {}", b.name),
            (None, Some(b)) => format!("To {}", b.name),
            _ => "Result".into(),
        };
        c.text(&title, rect(x, y + 10.0, w, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
        let mut line = y + 40.0;
        let mut pair = |c: &mut Canvas, label: &str, value: &str, color: Color| {
            c.text(label, rect(x, line, 70.0, 22.0), Regular, 12.5, Left, c.t.ink(FAINT));
            c.text(value, rect(x + 66.0, line, w - 66.0, 22.0), Regular, 12.5, Right, color);
            line += 24.0;
        };
        if let Some(target) = s.target {
            let (level, how) = quality(s.source(), target);
            let color = c.t.status(if level == Quality::Lossy { WARM } else { GREEN });
            pair(c, "Quality", level.label(), color);
            let ink = c.t.ink(TEXT);
            pair(c, "Method", how, ink);
            if let Some(last) = &s.last {
                pair(c, "Size", &format!("{} to {}", file_size(last.before), file_size(last.after)), ink);
                pair(c, "Time", &format!("{:.1} s", last.seconds), ink);
            }
        } else {
            let hint = rect(x, line, w, 44.0);
            c.paragraph("Choose a target format to see how it affects quality.", hint, 12.5, c.t.ink(FAINT));
        }
        y += result_h;
    }

    if shown[2] {
        divider(c, y);
        let mut line = y + 6.0;
        for (text, flag) in [
            ("Remove metadata", Flag::Strip),
            ("Lossless formats only", Flag::Lossless),
            ("Use less CPU", Flag::Quiet),
        ] {
            c.text(text, rect(x, line, w - 44.0, 36.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
            toggle(c, hits, x + w, line + 8.0, s.settings.on(flag), Hit::Toggle(flag));
            line += 36.0;
        }
        y += options_h;
    }

    if shown[3] {
        divider(c, y);
        let (free, total) = s.disk;
        c.text("Free space", rect(x, y + 12.0, 80.0, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        let used = if total > 0 { 1.0 - free as f32 / total as f32 } else { 0.0 };
        let track = rect(x + 80.0, y + 22.0, 60.0, 3.0);
        c.fill(track, 1.5, c.t.ink(0.16));
        let color = if used > 0.95 { c.t.status(WARM) } else { c.t.ink(DIM) };
        c.fill(rect(track.x, track.y, track.w * used, 3.0), 1.5, color);
        c.text(&file_size(free), rect(x, y + 12.0, w, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
    }
}

fn file_list(c: &mut Canvas, s: &State, hits: &mut Hits, area: Rect) {
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    for (i, file) in s.files.iter().enumerate() {
        let y = area.y + i as f32 * FILE_ROW - s.files_scroll;
        if y + FILE_ROW < area.y || y > area.y + area.h {
            continue;
        }
        let r = rect(area.x + 8.0, y, area.w - 16.0, FILE_ROW);
        let hover = hits.add(r, Hit::File(i));
        let close = rect(r.x + r.w - 26.0, y + 2.0, 24.0, 24.0);
        let removable = s.running.is_none();
        let over_close = removable && hits.add(close, Hit::RemoveFile(i));
        if hover || over_close {
            c.fill(r, small_radius(c), c.t.ink(0.06));
        }
        let (icon, ink) = match s.marks.get(i) {
            Some(Mark::Done) => (glyph::CHECK, c.t.status(GREEN)),
            Some(Mark::Failed) => (glyph::WARNING, c.t.status(WARM)),
            _ => (detect(file).map_or('\u{E8A5}', |f| category_icon(f.cat)), c.t.ink(DIM)),
        };
        c.icon(icon, rect(r.x + 6.0, y, 18.0, FILE_ROW), 12.0, ink);
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        c.text(&name, rect(r.x + 30.0, y, r.w - 102.0, FILE_ROW), Regular, 12.5, Left, c.t.ink(TEXT));
        if (hover || over_close) && removable {
            c.icon(glyph::REMOVE, close, 9.0, c.t.ink(if over_close { TEXT } else { DIM }));
        } else {
            let size = file_size(s.sizes.get(i).copied().unwrap_or(0));
            c.text(&size, rect(r.x + r.w - 72.0, y, 64.0, FILE_ROW), Regular, 11.5, Right, c.t.ink(FAINT));
        }
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area, s.files.len() as f32 * FILE_ROW, s.files_scroll);
}

fn scroll_bar(c: &Canvas, area: Rect, content: f32, scroll: f32) {
    if content > area.h + 0.5 {
        let size = (area.h * area.h / content).max(16.0);
        let at = area.y + scroll / (content - area.h) * (area.h - size);
        c.fill(rect(area.x + area.w - 5.0, at, 3.0, size), 1.5, c.t.ink(0.20));
    }
}

fn menu_background(c: &Canvas, s: &State) {
    let all = rect(0.0, 0.0, c.w, c.h);
    let blurred = s.see_through && s.settings.on(Flag::BlurMenus);
    c.fill(all, 0.0, c.t.base.mix(c.t.ink, 0.035).alpha(if blurred { 0.35 } else { 1.0 }));
}

fn search_field(c: &mut Canvas, s: &State, menu: &Menu, field: Rect, hint: &str) {
    c.icon(glyph::SEARCH, rect(field.x, field.y, 20.0, field.h), 13.0, c.t.ink(DIM));
    let area = rect(field.x + 27.0, field.y, field.w - 27.0, field.h);
    if menu.query.is_empty() {
        c.text(hint, area, Regular, 14.0, Left, c.t.ink(FAINT));
    } else {
        c.text(&menu.query, area, Regular, 14.0, Left, c.t.ink(TEXT));
    }
    if s.caret {
        let caret = area.x + c.measure(&menu.query, Regular, 14.0);
        c.fill(rect(caret, field.y + 9.0, 1.2, 18.0), 0.0, c.t.ink(TEXT));
    }
    c.fill(rect(field.x, HEADER - 5.0, field.w, 1.0), 0.0, c.t.accent);
}

/// Draws the list of installed fonts.
pub fn font_menu(c: &mut Canvas, s: &State, menu: &Menu, hits: &mut Hits) {
    menu_background(c, s);
    search_field(c, s, menu, rect(14.0, 8.0, c.w - 28.0, 36.0), "Search fonts...");
    let names = s.font_rows(menu);
    let area = list_area(MenuKind::Font);
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    for (i, name) in names.iter().enumerate() {
        let y = area.y + i as f32 * ROW - menu.scroll;
        if y + ROW < area.y || y > area.y + area.h {
            continue;
        }
        let r = rect(8.0, y + 1.0, area.w - 16.0, ROW - 2.0);
        hits.add(r, Hit::Row(i));
        if i == menu.selected {
            c.fill(r, 7.0, c.t.ink(0.10));
        }
        let text = rect(r.x + 10.0, r.y, r.w - 40.0, r.h);
        if name.is_empty() {
            c.text("Windows default", text, Regular, 14.0, Left, c.t.ink(TEXT));
        } else {
            c.sample(name, name, text, 14.0, c.t.ink(TEXT));
        }
        if s.settings.font == **name {
            c.icon(glyph::CHECK, rect(r.x + r.w - 26.0, r.y, 18.0, r.h), 11.0, c.t.ink(TEXT));
        }
    }
    if names.is_empty() {
        c.text("Nothing matches", rect(area.x, area.y, area.w, 60.0), Regular, 13.0, Center, c.t.ink(FAINT));
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area, names.len() as f32 * ROW, menu.scroll);
}

/// Draws the format menu.
pub fn format_menu(c: &mut Canvas, s: &State, menu: &Menu, hits: &mut Hits) {
    menu_background(c, s);
    let line = c.t.ink(0.08);
    let (w, h) = (c.w, c.h);
    let bottom = h - FOOTER;
    let right = RAIL + LIST;

    // Categories.
    for (i, icon) in std::iter::once(glyph::STAR_FULL).chain(Cat::ALL.map(category_icon)).enumerate() {
        let y = 7.0 + i as f32 * 46.0 + if i > 0 { 8.0 } else { 0.0 };
        let r = rect(7.0, y, 36.0, 36.0);
        let selected = menu.tab == i && menu.query.is_empty();
        let enabled = !s.rows_of(menu, i).is_empty();
        let hover = enabled && hits.add(r, Hit::Tab(i));
        if hover && !selected {
            c.fill(r, 7.0, c.t.ink(0.07));
        }
        c.icon(icon, r, 16.0, c.t.ink(if selected { TEXT } else if enabled { DIM } else { 0.18 }));
        if selected {
            c.fill(rect(RAIL - 4.0, y + 6.0, 3.0, 24.0), 1.5, c.t.accent);
        }
    }
    c.fill(rect(8.0, HEADER, RAIL - 16.0, 1.0), 0.0, line);
    c.fill(rect(RAIL, 0.0, 1.0, bottom), 0.0, line);
    c.fill(rect(right, 0.0, 1.0, bottom), 0.0, line);
    c.fill(rect(0.0, bottom, w, 1.0), 0.0, line);

    search_field(c, s, menu, rect(RAIL + 14.0, 8.0, LIST - 28.0, 36.0), "Search formats...");

    // Rows.
    let rows = s.rows(menu);
    let area = list_area(menu.kind);
    let source = s.source();
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    for (i, fmt) in rows.iter().enumerate() {
        let y = area.y + i as f32 * ROW - menu.scroll;
        if y + ROW < area.y || y > area.y + area.h {
            continue;
        }
        let r = rect(area.x + 8.0, y + 1.0, area.w - 16.0, ROW - 2.0);
        hits.add(r, Hit::Row(i));
        if i == menu.selected {
            c.fill(r, 7.0, c.t.ink(0.10));
        }
        c.icon(category_icon(fmt.cat), rect(r.x + 8.0, r.y, 20.0, r.h), 14.0, c.t.ink(DIM));
        c.text(fmt.name, rect(r.x + 38.0, r.y, 90.0, r.h), Medium, 14.0, Left, c.t.ink(TEXT));
        let name_w = c.measure(fmt.name, Medium, 14.0);
        let chosen = if menu.kind == MenuKind::Source { source } else { s.target };
        if chosen == Some(*fmt) {
            c.icon(glyph::CHECK, rect(r.x + 44.0 + name_w, r.y, 18.0, r.h), 11.0, c.t.ink(TEXT));
        }
        let mut x = r.x + r.w - 8.0;
        if i < 9 {
            let badge = rect(x - 44.0, r.y + 7.0, 44.0, 22.0);
            c.fill(badge, 5.0, c.t.ink(0.07));
            c.text(&format!("Ctrl+{}", i + 1), badge, Regular, 11.5, Center, c.t.ink(DIM));
        }
        x -= 72.0;
        let star = rect(x, r.y + 6.0, 24.0, 24.0);
        let favorite = s.is_favorite(fmt);
        if favorite || i == menu.selected {
            hits.add(star, Hit::Star(i));
            let icon = if favorite { glyph::STAR_FULL } else { glyph::STAR };
            c.icon(icon, star, 12.0, if favorite { c.t.status(GOLD) } else { c.t.ink(FAINT) });
        }
        if menu.kind == MenuKind::Target && quality(source, fmt).0 == Quality::Lossy {
            c.text("lossy", rect(x - 48.0, r.y, 44.0, r.h), Regular, 11.5, Right, c.t.ink(FAINT));
        }
    }
    if rows.is_empty() {
        c.text("Nothing matches", rect(area.x, area.y, area.w, 60.0), Regular, 13.0, Center, c.t.ink(FAINT));
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area, rows.len() as f32 * ROW, menu.scroll);

    details(c, menu, rows.get(menu.selected).copied(), source, rect(right + 16.0, 0.0, w - right - 32.0, bottom));

    // Filter.
    if menu.kind == MenuKind::Target {
        let on = s.settings.on(Flag::Lossless);
        let choices = [("All", !on, Hit::Lossless(false)), ("Lossless", on, Hit::Lossless(true))];
        segmented(c, hits, 12.0, bottom + 10.0, &choices);
    }
    let count = format!("{} format{}", rows.len(), if rows.len() == 1 { "" } else { "s" });
    c.text(&count, rect(w - 160.0, bottom, 144.0, FOOTER), Regular, 12.5, Right, c.t.ink(DIM));
}

/// The right column: what the highlighted format means for this conversion.
fn details(c: &mut Canvas, menu: &Menu, fmt: Option<Fmt>, source: Option<Fmt>, r: Rect) {
    let target = menu.kind == MenuKind::Target;
    let title = if target { "Result" } else { "Format" };
    c.text(title, rect(r.x, 8.0, r.w, 36.0), Regular, 14.0, Left, c.t.ink(TEXT));
    let Some(fmt) = fmt else { return };
    c.text(fmt.name, rect(r.x, 8.0, r.w, 36.0), Medium, 12.5, Right, c.t.ink(DIM));
    c.fill(rect(r.x, HEADER - 5.0, r.w, 1.0), 0.0, c.t.ink(0.08));
    let mut y = HEADER + 10.0;
    let mut item = |c: &mut Canvas, label: &str, text: &str, color: Color| {
        c.text(label, rect(r.x, y, r.w, 18.0), Regular, 11.5, Left, c.t.ink(FAINT));
        c.paragraph(text, rect(r.x, y + 19.0, r.w, 40.0), 13.0, color);
        y += 62.0;
    };
    let ink = c.t.ink(TEXT);
    item(c, "Type", fmt.desc, ink);
    if target {
        let (level, how) = quality(source, fmt);
        let color = c.t.status(if level == Quality::Lossy { WARM } else { GREEN });
        item(c, "Quality", level.label(), color);
        item(c, "Method", how, ink);
    }
    let names: Vec<String> = fmt.exts.iter().take(if target { 1 } else { 5 }).map(|e| format!(".{e}")).collect();
    item(c, if target { "Saved as" } else { "Opens" }, &names.join("  "), ink);
}

fn segments_width(c: &mut Canvas, items: &[(&str, bool, Hit)]) -> f32 {
    items.iter().map(|(t, ..)| c.measure(t, Regular, 12.5) + 24.0).sum()
}

/// A row of choices where one is active.
fn segmented(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, items: &[(&str, bool, Hit)]) {
    let total = segments_width(c, items);
    let radius = small_radius(c);
    c.fill(rect(x, y, total, 30.0), radius, c.t.ink(0.06));
    let mut at = x;
    for (text, active, hit) in items {
        let w = c.measure(text, Regular, 12.5) + 24.0;
        let r = rect(at, y, w, 30.0);
        let hover = hits.add(r, *hit);
        if *active {
            c.fill(r, radius, c.t.accent.alpha(0.42));
        }
        c.text(text, r, Regular, 12.5, Center, c.t.ink(if *active || hover { TEXT } else { DIM }));
        at += w;
    }
}

/// The right side of a settings row.
enum Control {
    Toggle(Flag),
    Choice(Num, &'static [&'static str]),
    Slider(Num),
    Zoom,
    Colors(Paint, &'static [u32]),
    Folder,
    Button(String, Hit),
    Text(String),
}

struct Row {
    title: &'static str,
    about: &'static str,
    control: Control,
}

fn row(title: &'static str, about: &'static str, control: Control) -> Row {
    Row { title, about, control }
}

pub const PAGES: [(char, &str); 7] = [
    ('\u{E9E9}', "General"),
    ('\u{E790}', "Appearance"),
    ('\u{EB9F}', "Background"),
    ('\u{E8D2}', "Text and zoom"),
    ('\u{E8AB}', "Conversion"),
    (glyph::KEYBOARD, "Shortcuts"),
    (glyph::INFO, "About"),
];

const BACKGROUNDS: &[u32] = &[0x0B0A10, 0x17171B, 0x0C1A2B, 0x0E1F19, 0x26121C, 0x21160F, 0xE8E4DB, 0xFFFFFF];
const ACCENTS: &[u32] = &[0x7C5CFF, 0x3B82F6, 0x14B8A6, 0x22C55E, 0xEAB308, 0xF97316, 0xEF4444, 0xEC4899];
const INKS: &[u32] = &[crate::settings::AUTO, 0xF5F1EA, 0xFFD9A0, 0xA8D8FF, 0xB8F0C8, 0xF3B8D8, 0x1B1B22];

fn page_rows(s: &State, page: usize) -> Vec<(&'static str, Vec<Row>)> {
    use Control::*;
    let set = &s.settings;
    match page {
        0 => vec![
            ("Layout", vec![
                row("Sidebar", "Quick formats and recent files", Toggle(Flag::Sidebar)),
                row("Details panel", "Files, quality, options and free space", Toggle(Flag::Panel)),
            ]),
            ("Conversions", vec![
                row("Start at once", "Convert as soon as you choose the target", Toggle(Flag::AutoStart)),
                row("Open the folder", "Show the new file in Explorer when it is ready", Toggle(Flag::OpenWhenDone)),
                row("Play a sound", "When a conversion ends", Toggle(Flag::Sound)),
            ]),
            ("Recent files", vec![
                row("Remember after closing", "Saves the names on this PC", Toggle(Flag::Remember)),
                row("Recent list", "Removes the list, not the files", Button("Clear".into(), Hit::ClearRecent)),
            ]),
        ],
        1 => vec![
            ("Colors", vec![
                row("Background", "", Colors(Paint::Background, BACKGROUNDS)),
                row("Accent", "", Colors(Paint::Accent, ACCENTS)),
                row("Text", "A is automatic", Colors(Paint::Text, INKS)),
            ]),
            ("Panels", vec![
                row("Opacity", "Lower values show more background", Slider(Num::PanelOpacity)),
                row("Round corners", "", Slider(Num::Radius)),
                row("Borders", "Thin lines around panels", Toggle(Flag::Borders)),
            ]),
            ("Menus", vec![row("Blur behind menus", "Needs Windows transparency effects", Toggle(Flag::BlurMenus))]),
        ],
        2 => {
            let mut main = vec![row("Type", "", Choice(Num::Background, &["Color", "Image", "See-through"]))];
            main.push(row("Color", "", Colors(Paint::Background, BACKGROUNDS)));
            match set.num(Num::Background) {
                1 => {
                    let name = set.image.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                    let label = name.unwrap_or("Choose image".into());
                    main.push(row("Image", "Click to choose a picture", Button(label, Hit::PickImage)));
                    main.push(row("Fit", "", Choice(Num::ImageFit, &["Fill", "Whole", "Stretch"])));
                    main.push(row("Blur", "", Slider(Num::ImageBlur)));
                    main.push(row("Color over image", "Makes text easier to read", Slider(Num::ImageDim)));
                }
                2 => {
                    main.push(row("Effect", "Mica shows the wallpaper only", Choice(Num::Backdrop, &["Blur", "Mica"])));
                    main.push(row("Color strength", "Lower is more transparent", Slider(Num::Tint)));
                    if !s.see_through {
                        main.push(row("Transparency is off", "Turn on Transparency effects in Windows", Text("".into())));
                    }
                }
                _ => {}
            }
            let mut pattern = vec![row("Style", "", Choice(Num::Pattern, &["None", "Grid", "Dots"]))];
            if set.num(Num::Pattern) > 0 {
                pattern.push(row("Strength", "", Slider(Num::PatternStrength)));
            }
            vec![("Background", main), ("Pattern", pattern)]
        }
        3 => {
            let font = if set.font.is_empty() { "Windows default".into() } else { set.font.clone() };
            vec![
                ("Text", vec![
                    row("Font", "Any font installed on this PC", Button(font, Hit::Fonts)),
                    row("Size", "", Slider(Num::TextSize)),
                    row("Weight", "", Choice(Num::Weight, &["Light", "Normal", "Strong"])),
                ]),
                ("Zoom", vec![row("Interface size", "Also Ctrl and + or -", Zoom)]),
            ]
        }
        4 => vec![
            ("Output", vec![
                row("Save to", "", Folder),
                row("Remove metadata", "Location, camera, author and tags", Toggle(Flag::Strip)),
                row("Lossless formats only", "Hides formats that lose data", Toggle(Flag::Lossless)),
            ]),
            ("Documents", vec![row("Word, Excel and PowerPoint files", office_note(set), Choice(Num::Office, &["LibreOffice", "Microsoft Office"]))]),
            ("Speed", vec![row("Use less CPU", "Half of the threads, so other apps stay fast", Toggle(Flag::Quiet))]),
        ],
        5 => {
            let key = |title, keys: &str| row(title, "", Text(keys.into()));
            vec![
                ("Conversion", vec![
                    key("Choose files", "Ctrl+O"),
                    key("Choose the target format", "Ctrl+K"),
                    key("Convert", "Enter"),
                    key("Cancel, or close a menu", "Esc"),
                    key("New conversion", "Ctrl+N"),
                ]),
                ("Format menu", vec![key("Pick a row", "Ctrl+1 to Ctrl+9"), key("Next category", "Tab")]),
                ("Window", vec![
                    key("Settings", "Ctrl+,"),
                    key("Sidebar", "Ctrl+B"),
                    key("Zoom in, out, reset", "Ctrl+Plus, Minus, 0"),
                ]),
            ]
        }
        _ => {
            let e = engines();
            let found = |title, about, ok: bool| row(title, about, Text(if ok { "Found" } else { "Not found" }.into()));
            vec![
                ("Morphite", vec![
                    row("Version", "MIT license", Text(env!("CARGO_PKG_VERSION").into())),
                    row("Privacy", "This program has no network code", Text("Works offline".into())),
                ]),
                ("Programs on this PC", vec![
                    found("FFmpeg", "Video and audio", e.ffmpeg),
                    found("Word", "Documents", e.word),
                    found("Excel", "Workbooks", e.excel),
                    found("PowerPoint", "Slides", e.powerpoint),
                    found("LibreOffice", "Documents, sheets and slides", e.libreoffice),
                    found("Edge", "Web pages and Markdown to PDF", e.edge),
                ]),
            ]
        }
    }
}

/// Says when the chosen program is missing and the other one does the work.
fn office_note(set: &crate::settings::Settings) -> &'static str {
    let e = engines();
    let office = e.word || e.excel || e.powerpoint;
    match (set.num(Num::Office), e.libreoffice, office) {
        (0, false, true) => "LibreOffice is not installed, so Office is used",
        (1, true, false) => "Office is not installed, so LibreOffice is used",
        (_, false, false) => "Install LibreOffice to convert these files",
        (0, ..) => "Open source, made by The Document Foundation",
        _ => "Uses the Office programs on this PC",
    }
}

const NAV: f32 = 184.0;
const SETTING: f32 = 56.0;

fn settings_window(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    let page = s.page.unwrap_or(0);
    let below = rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT);
    hits.add(below, Hit::CloseSettings);
    let (w, h) = ((c.w - 40.0).min(880.0), (below.h - 24.0).min(620.0));
    let r = rect(((c.w - w) / 2.0).round(), (below.y + (below.h - 12.0 - h) / 2.0).round(), w, h);
    hits.add(r, Hit::Modal);
    // Takes the text behind the pop-up away, and keeps the background.
    c.erase(r);
    background(c, s, r);
    c.clip(r);
    c.fill(r, 0.0, BLACK.alpha(0.5));
    c.unclip();
    c.fill(r, c.t.radius, c.t.base.mix(c.t.ink, 0.02).alpha(c.t.panel.max(0.86)));
    c.stroke(r, c.t.radius, c.t.ink(0.14));
    c.fill(rect(r.x + NAV, r.y, 1.0, r.h), 0.0, c.t.ink(0.08));

    c.text("Settings", rect(r.x + 20.0, r.y + 12.0, NAV - 30.0, 30.0), Medium, 15.0, Left, c.t.ink(TEXT));
    let mut y = r.y + 54.0;
    for (i, (icon, name)) in PAGES.iter().enumerate() {
        let item = rect(r.x + 10.0, y, NAV - 20.0, 34.0);
        let hover = hits.add(item, Hit::Settings(i));
        if i == page {
            c.fill(item, small_radius(c), c.t.accent.alpha(0.26));
        } else if hover {
            c.fill(item, small_radius(c), c.t.ink(0.07));
        }
        let ink = c.t.ink(if i == page { TEXT } else { DIM + 0.08 });
        c.icon(*icon, rect(item.x + 8.0, y, 20.0, 34.0), 14.0, ink);
        c.text(name, rect(item.x + 38.0, y, item.w - 42.0, 34.0), Regular, 13.5, Left, ink);
        y += 37.0;
    }

    let (x, inner) = (r.x + NAV + 24.0, r.w - NAV - 48.0);
    c.text(PAGES[page].1, rect(x, r.y + 12.0, 240.0, 30.0), Medium, 15.0, Left, c.t.ink(TEXT));
    icon_button(c, hits, rect(r.x + r.w - 42.0, r.y + 11.0, 32.0, 30.0), glyph::REMOVE, 12.0, Hit::CloseSettings);
    if page < 5 {
        let text = "Restore defaults";
        let width = c.measure(text, Regular, 12.5) + 40.0;
        let button = rect(r.x + r.w - 50.0 - width, r.y + 11.0, width, 30.0);
        let hover = hits.add(button, Hit::Restore);
        if hover {
            c.fill(button, small_radius(c), c.t.ink(0.10));
        }
        let ink = c.t.ink(if hover { TEXT } else { DIM });
        c.icon(glyph::UNDO, rect(button.x + 8.0, button.y, 18.0, 30.0), 12.0, ink);
        c.text(text, rect(button.x + 30.0, button.y, width - 32.0, 30.0), Regular, 12.5, Left, ink);
    }
    c.fill(rect(r.x + NAV, r.y + 52.0, r.w - NAV, 1.0), 0.0, c.t.ink(0.08));

    let view = rect(r.x + NAV + 1.0, r.y + 53.0, r.w - NAV - 2.0, r.h - 54.0);
    let groups = page_rows(s, page);
    let rows: usize = groups.iter().map(|g| g.1.len()).sum();
    let content = rows as f32 * SETTING + groups.len() as f32 * 54.0 + 12.0;
    s.page_room = (content - view.h).max(0.0);
    s.page_scroll = s.page_scroll.clamp(0.0, s.page_room);
    c.clip(view);
    hits.range = Some((view.y, view.y + view.h));
    let mut y = view.y + 10.0 - s.page_scroll;
    for (title, rows) in groups {
        c.text(title, rect(x, y, inner, 36.0), Medium, 13.5, Left, c.t.ink(TEXT));
        y += 38.0;
        let card = rect(x, y, inner, rows.len() as f32 * SETTING);
        c.fill(card, c.t.radius, c.t.ink(0.03));
        if c.t.borders {
            c.stroke(card, c.t.radius, c.t.ink(0.10));
        }
        for (i, item) in rows.iter().enumerate() {
            if i > 0 {
                c.fill(rect(x, y, inner, 1.0), 0.0, c.t.ink(0.07));
            }
            setting(c, s, hits, rect(x + 16.0, y, inner - 32.0, SETTING), item);
            y += SETTING;
        }
        y += 16.0;
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, view, content, s.page_scroll);
}

fn setting(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect, item: &Row) {
    let right = r.x + r.w;
    let y = r.y + (r.h - 30.0) / 2.0;
    let before = hits.areas.len();
    let edge;
    match &item.control {
        Control::Toggle(flag) => {
            toggle(c, hits, right, y + 5.0, s.settings.on(*flag), Hit::Toggle(*flag));
            edge = right - 36.0;
        }
        Control::Choice(num, names) => {
            let now = s.settings.num(*num);
            let items: Vec<_> =
                names.iter().enumerate().map(|(i, n)| (*n, now == i as i32, Hit::Set(*num, i as i32))).collect();
            edge = right - segments_width(c, &items);
            segmented(c, hits, edge, y, &items);
        }
        Control::Slider(num) => {
            let range = num.range();
            let value = s.settings.num(*num);
            let w = (r.w * 0.36).clamp(90.0, 190.0);
            let track = rect(right - 56.0 - w, y + 13.0, w, 4.0);
            let part = (value - range.min) as f32 / (range.max - range.min) as f32;
            let hover = hits.add(rect(track.x - 8.0, y, w + 16.0, 30.0), Hit::Slide(*num));
            c.fill(track, 2.0, c.t.ink(0.16));
            c.fill(rect(track.x, track.y, w * part, 4.0), 2.0, c.t.accent);
            c.circle(track.x + w * part, y + 15.0, if hover { 8.0 } else { 7.0 }, c.t.ink.alpha(1.0));
            let text = format!("{value}{}", range.unit);
            c.text(&text, rect(right - 46.0, y, 46.0, 30.0), Regular, 12.5, Right, c.t.ink(DIM));
            edge = track.x - 8.0;
        }
        Control::Zoom => {
            let now = s.settings.num(Num::Zoom);
            let names = crate::settings::ZOOMS.map(|z| format!("{z}%"));
            let items: Vec<_> = names
                .iter()
                .zip(crate::settings::ZOOMS)
                .map(|(n, z)| (n.as_str(), now == z, Hit::Set(Num::Zoom, z)))
                .collect();
            edge = right - segments_width(c, &items);
            segmented(c, hits, edge, y, &items);
        }
        Control::Colors(paint, list) => {
            let now = s.settings.paint(*paint);
            // The last circle opens the Windows color dialog.
            let custom = !list.contains(&now);
            let mut x = right - 12.0;
            let around = |c: &Canvas, x: f32| {
                c.circle(x, y + 15.0, 13.0, c.t.accent);
                c.circle(x, y + 15.0, 11.0, c.t.base);
            };
            if custom {
                around(c, x);
            }
            let hover = hits.add(rect(x - 13.0, y, 26.0, 30.0), Hit::PickPaint(*paint));
            let fill = if custom { Color::rgb(now) } else { c.t.ink(if hover { 0.2 } else { 0.1 }) };
            c.circle(x, y + 15.0, 9.0, fill);
            let ink = if custom { Color::rgb(now).contrast() } else { c.t.ink(DIM) };
            c.icon(glyph::ADD, rect(x - 9.0, y + 6.0, 18.0, 18.0), 9.0, ink);
            for color in list.iter().rev() {
                x -= 28.0;
                if *color == now {
                    around(c, x);
                }
                hits.add(rect(x - 13.0, y, 26.0, 30.0), Hit::Paint(*paint, *color));
                if *color == crate::settings::AUTO {
                    c.circle(x, y + 15.0, 9.0, c.t.ink(0.14));
                    c.text("A", rect(x - 9.0, y + 6.0, 18.0, 18.0), Medium, 11.0, Center, c.t.ink(TEXT));
                } else {
                    c.circle(x, y + 15.0, 9.5, c.t.ink(0.35));
                    c.circle(x, y + 15.0, 8.5, Color::rgb(*color));
                }
            }
            edge = x - 13.0;
        }
        Control::Folder => {
            let own = s.settings.out_dir.is_some();
            let label = if own { s.folder_label() } else { "Choose".into() };
            let label: String = if label.chars().count() > 22 { label.chars().take(20).chain("...".chars()).collect() } else { label };
            let items = [("Original folder", !own, Hit::SaveBeside), (label.as_str(), own, Hit::SaveFolder)];
            edge = right - segments_width(c, &items);
            segmented(c, hits, edge, y, &items);
        }
        Control::Button(text, hit) => {
            let w = button(c, hits, right, y, text, *hit);
            edge = right - w;
            if *hit == Hit::Fonts {
                s.font_anchor = rect(edge, y, w, 30.0);
            }
        }
        Control::Text(text) => {
            let w = c.measure(text, Regular, 13.0) + 2.0;
            edge = right - w;
            c.text(text, rect(edge, y, w, 30.0), Regular, 13.0, Right, c.t.ink(DIM));
        }
    }
    // A click on the text of a switch works too.
    if let Control::Toggle(flag) = &item.control {
        hits.areas.truncate(before);
        hits.add(rect(r.x - 16.0, r.y, r.w + 32.0, r.h), Hit::Toggle(*flag));
    }
    let w = edge - r.x - 12.0;
    if item.about.is_empty() {
        c.text(item.title, rect(r.x, r.y, w, r.h), Regular, 13.5, Left, c.t.ink(TEXT));
    } else {
        c.text(item.title, rect(r.x, r.y + 8.0, w, 21.0), Regular, 13.5, Left, c.t.ink(TEXT));
        c.text(item.about, rect(r.x, r.y + 28.0, w, 19.0), Regular, 11.5, Left, c.t.ink(FAINT + 0.06));
    }
}
