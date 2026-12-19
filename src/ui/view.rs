//! Draws the window and the menus. Each function also records which areas can be clicked.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, black, rect, white};
use super::state::{Hit, Menu, MenuKind, State, Status};
use crate::engine::engines;
use crate::formats::{Cat, Fmt, Quality, quality};

/// Glyphs from the icon font that ships with Windows.
mod glyph {
    pub const CLOSE: char = '\u{E8BB}';
    pub const MINIMIZE: char = '\u{E921}';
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

const TEXT: Color = white(0.92);
const DIM: Color = white(0.56);
const FAINT: Color = white(0.36);
const ACCENT: Color = Color(0.51, 0.44, 0.97, 1.0);
const WARM: Color = Color(0.91, 0.49, 0.36, 1.0);
const GOLD: Color = Color(0.98, 0.65, 0.15, 1.0);
const GREEN: Color = Color(0.45, 0.83, 0.62, 1.0);

pub const TITLE_HEIGHT: f32 = 40.0;
pub const MENU_SIZE: (f32, f32) = (600.0, 424.0);
pub const SETTINGS_SIZE: (f32, f32) = (348.0, 222.0);
pub const ROW: f32 = 38.0;
const RAIL: f32 = 50.0;
const LIST: f32 = 340.0;
const FOOTER: f32 = 50.0;
const HEADER: f32 = 50.0;

/// The part of the menu that shows the rows.
pub fn list_area() -> Rect {
    rect(RAIL, HEADER + 6.0, LIST, MENU_SIZE.1 - HEADER - FOOTER - 12.0)
}

pub struct Hits {
    pub areas: Vec<(Rect, Hit)>,
    hover: Hit,
}

impl Hits {
    pub fn new(hover: Hit) -> Self {
        Hits { areas: vec![], hover }
    }

    /// Registers an area and returns whether the mouse is over it.
    fn add(&mut self, r: Rect, hit: Hit) -> bool {
        self.areas.push((r, hit));
        self.hover == hit
    }
}

fn background(c: &Canvas, blurred: bool, menu: bool) {
    let all = rect(0.0, 0.0, c.w, c.h);
    if !blurred {
        let (top, bottom) = (Color(0.235, 0.225, 0.21, 1.0), Color(0.075, 0.068, 0.062, 1.0));
        let flat = Color(0.125, 0.118, 0.112, 1.0);
        if menu {
            c.fill(all, 0.0, flat);
        } else {
            c.shade(all, &[(0.0, top), (0.75, bottom), (1.0, bottom)]);
        }
    } else if menu {
        c.fill(all, 0.0, black(0.30));
    } else {
        c.shade(all, &[(0.0, black(0.05)), (1.0, black(0.42))]);
    }
    if !menu {
        c.grid(rect(0.0, 0.0, c.w, c.h * 0.62), 0.24);
    }
}

fn icon_button(c: &mut Canvas, hits: &mut Hits, r: Rect, icon: char, size: f32, hit: Hit) {
    let hover = hits.add(r, hit);
    if hover {
        c.fill(r, 6.0, white(0.09));
    }
    c.icon(icon, r, size, if hover { TEXT } else { DIM });
}

/// The select box. Returns its area.
fn select_box(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, label: Option<&str>, open: bool, hit: Hit) -> Rect {
    let text = label.unwrap_or("select");
    let width = c.measure(text, Medium, 15.0) + 44.0;
    let r = rect(x, y, width, 32.0);
    let hover = hits.add(r, hit);
    c.fill(r, 7.0, white(if open { 0.17 } else if hover { 0.14 } else { 0.085 }));
    c.text(text, rect(r.x + 12.0, r.y, r.w - 34.0, r.h), Medium, 15.0, Left, if label.is_some() { TEXT } else { DIM });
    c.icon(glyph::CHEVRON, rect(r.x + r.w - 28.0, r.y + 1.0, 18.0, r.h), 9.0, DIM);
    r
}

/// Draws the main window.
pub fn main_window(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    background(c, s.blurred, false);

    let mut x = c.w - 42.0;
    for (icon, size, hit) in [
        (glyph::CLOSE, 10.0, Hit::Close),
        (glyph::MINIMIZE, 10.0, Hit::Minimize),
        (glyph::SETTINGS, 14.0, Hit::Settings),
    ] {
        icon_button(c, hits, rect(x, 6.0, 36.0, 28.0), icon, size, hit);
        x -= 38.0;
    }

    let panel_w = (c.w - 80.0).min(560.0);
    let px = ((c.w - panel_w) / 2.0).round();
    let py = (c.h * 0.5 - 40.0).round();
    c.text("What should we convert?", rect(px + 4.0, py - 42.0, panel_w, 28.0), Regular, 19.0, Left, TEXT);

    let panel = rect(px, py, panel_w, 110.0);
    c.fill(panel, 10.0, white(0.055));
    c.stroke(panel, 10.0, white(0.10));

    // The sentence: Convert [select] to [select].
    let y = py + 14.0;
    let word = |c: &mut Canvas, x: f32, text: &str| {
        let w = c.measure(text, Regular, 15.0);
        c.text(text, rect(x, y, w + 4.0, 32.0), Regular, 15.0, Left, DIM);
        x + w + 10.0
    };
    let x = word(c, px + 16.0, "Convert");
    let source = s.source_label();
    let menu_open = |s: &State, kind| s.menu.as_ref().is_some_and(|m| m.kind == kind);
    let open = menu_open(s, MenuKind::Source);
    let r = select_box(c, hits, x, y, source.as_deref(), open, Hit::Source);
    s.anchors.0 = r;
    let x = word(c, r.x + r.w + 10.0, "to");
    let open = menu_open(s, MenuKind::Target);
    s.anchors.1 = select_box(c, hits, x, y, s.target.map(|t| t.name), open, Hit::Target);

    // Files on the left, the start button on the right.
    let y = py + 66.0;
    let running = s.running.is_some();
    icon_button(c, hits, rect(px + 12.0, y, 30.0, 30.0), glyph::ADD, 12.0, Hit::AddFiles);
    let go = rect(px + panel_w - 42.0, y, 30.0, 30.0);
    let room = go.x - (px + 48.0) - 12.0;
    if s.files.is_empty() {
        c.text("Drop files here", rect(px + 48.0, y, room, 30.0), Regular, 13.0, Left, FAINT);
    } else {
        let name = s.files_label();
        let w = (c.measure(&name, Regular, 13.0) + 44.0).min(room);
        let chip = rect(px + 48.0, y, w, 30.0);
        c.fill(chip, 7.0, white(0.07));
        c.text(&name, rect(chip.x + 11.0, y, w - 40.0, 30.0), Regular, 13.0, Left, TEXT);
        if !running {
            let close = rect(chip.x + w - 28.0, y + 3.0, 24.0, 24.0);
            icon_button(c, hits, close, glyph::REMOVE, 9.0, Hit::ClearFiles);
        }
    }
    let ready = running || s.can_start();
    let hover = hits.add(go, if running { Hit::Stop } else { Hit::Start }) && ready;
    c.fill(go, 7.0, white(if hover { 0.95 } else if ready { 0.82 } else { 0.13 }));
    let ink = if ready { black(0.85) } else { FAINT };
    c.icon(if running { glyph::STOP } else { glyph::UP }, go, 12.0, ink);

    // Below the panel: where files go, and what happened.
    let y = py + 120.0;
    let place = s.folder_label();
    let w = c.measure(&place, Regular, 12.5).min(200.0);
    let folder = rect(px + 8.0, y, w + 34.0, 26.0);
    let hover = hits.add(folder, Hit::Folder);
    let color = if hover { TEXT } else { DIM };
    c.icon(glyph::FOLDER, rect(folder.x + 4.0, y, 18.0, 26.0), 13.0, color);
    c.text(&place, rect(folder.x + 28.0, y, w + 4.0, 26.0), Regular, 12.5, Left, color);
    let left = folder.x + folder.w + 16.0;
    let status = rect(left, y, px + panel_w - 8.0 - left, 26.0);
    match &s.status {
        Status::Idle => {}
        Status::Working { done, total, progress } => {
            let percent = (progress * 100.0) as u32;
            let text = if *total > 1 { format!("{} of {total}  {percent}%", done + 1) } else { format!("{percent}%") };
            c.text(&text, status, Regular, 12.5, Right, DIM);
            let track = rect(px + 10.0, py + 108.5, panel_w - 20.0, 1.5);
            c.fill(rect(track.x, track.y, track.w * progress, track.h), 0.75, WARM);
        }
        Status::Done(text) => {
            let hover = hits.add(status, Hit::Reveal);
            c.text(text, status, Regular, 12.5, Right, if hover { TEXT } else { GREEN });
        }
        Status::Failed(text) => c.text(text, status, Regular, 12.5, Right, WARM),
    }
}

/// Draws the format menu.
pub fn format_menu(c: &mut Canvas, s: &State, menu: &Menu, hits: &mut Hits) {
    background(c, s.blurred, true);
    let line = white(0.08);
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
            c.fill(r, 7.0, white(0.07));
        }
        let color = if selected { TEXT } else if enabled { DIM } else { white(0.16) };
        c.icon(icon, r, 16.0, color);
        if selected {
            c.fill(rect(RAIL - 4.0, y + 6.0, 3.0, 24.0), 1.5, ACCENT);
        }
    }
    c.fill(rect(8.0, HEADER, RAIL - 16.0, 1.0), 0.0, line);
    c.fill(rect(RAIL, 0.0, 1.0, bottom), 0.0, line);
    c.fill(rect(right, 0.0, 1.0, bottom), 0.0, line);
    c.fill(rect(0.0, bottom, w, 1.0), 0.0, line);

    // Search.
    let field = rect(RAIL + 14.0, 8.0, LIST - 28.0, 36.0);
    c.icon(glyph::SEARCH, rect(field.x, field.y, 20.0, field.h), 13.0, DIM);
    let text_x = field.x + 27.0;
    let area = rect(text_x, field.y, field.w - 27.0, field.h);
    if menu.query.is_empty() {
        c.text("Search formats...", area, Regular, 14.0, Left, FAINT);
    } else {
        c.text(&menu.query, area, Regular, 14.0, Left, TEXT);
    }
    if s.caret {
        let caret = text_x + c.measure(&menu.query, Regular, 14.0);
        c.fill(rect(caret, field.y + 9.0, 1.2, 18.0), 0.0, TEXT);
    }
    c.fill(rect(field.x, HEADER - 5.0, field.w, 1.0), 0.0, ACCENT);

    // Rows.
    let rows = s.rows(menu);
    let area = list_area();
    let source = s.source();
    c.clip(area);
    for (i, fmt) in rows.iter().enumerate() {
        let y = area.y + i as f32 * ROW - menu.scroll;
        if y + ROW < area.y || y > area.y + area.h {
            continue;
        }
        let r = rect(area.x + 8.0, y + 1.0, area.w - 16.0, ROW - 2.0);
        if i == menu.selected {
            c.fill(r, 7.0, white(0.10));
        }
        c.icon(category_icon(fmt.cat), rect(r.x + 8.0, r.y, 20.0, r.h), 14.0, DIM);
        c.text(fmt.name, rect(r.x + 38.0, r.y, 90.0, r.h), Medium, 14.0, Left, TEXT);
        let name_w = c.measure(fmt.name, Medium, 14.0);
        let chosen = if menu.kind == MenuKind::Source { source } else { s.target };
        if chosen == Some(*fmt) {
            c.icon(glyph::CHECK, rect(r.x + 44.0 + name_w, r.y, 18.0, r.h), 11.0, TEXT);
        }
        let mut x = r.x + r.w - 8.0;
        if i < 9 {
            let badge = rect(x - 44.0, r.y + 7.0, 44.0, 22.0);
            c.fill(badge, 5.0, white(0.07));
            c.text(&format!("Ctrl+{}", i + 1), badge, Regular, 11.5, Center, DIM);
        }
        x -= 72.0;
        let star = rect(x, r.y + 6.0, 24.0, 24.0);
        let favorite = s.is_favorite(fmt);
        if favorite || i == menu.selected {
            let icon = if favorite { glyph::STAR_FULL } else { glyph::STAR };
            c.icon(icon, star, 12.0, if favorite { GOLD } else { FAINT });
        }
        if menu.kind == MenuKind::Target && quality(source, fmt).0 == Quality::Lossy {
            c.text("lossy", rect(x - 48.0, r.y, 44.0, r.h), Regular, 11.5, Right, FAINT);
        }
        // Only the visible part can be clicked.
        let top = r.y.max(area.y);
        let visible = rect(r.x, top, r.w, (r.y + r.h).min(area.y + area.h) - top);
        if visible.h > 0.0 {
            hits.add(visible, Hit::Row(i));
            if favorite || i == menu.selected {
                hits.add(star, Hit::Star(i));
            }
        }
    }
    if rows.is_empty() {
        c.text("Nothing matches", rect(area.x, area.y, area.w, 60.0), Regular, 13.0, Center, FAINT);
    }
    c.unclip();
    let content = rows.len() as f32 * ROW;
    if content > area.h {
        let size = area.h * area.h / content;
        let at = area.y + menu.scroll / content * area.h;
        c.fill(rect(right - 5.0, at, 3.0, size), 1.5, white(0.18));
    }

    details(c, menu, rows.get(menu.selected).copied(), source, rect(right + 16.0, 0.0, w - right - 32.0, bottom));

    // Filter.
    if menu.kind == MenuKind::Target {
        let choices = [("All", false), ("Lossless", true)];
        let x = 12.0;
        segmented(c, hits, x, bottom + 10.0, &choices.map(|(t, v)| (t, s.settings.lossless_only == v, Hit::Lossless(v))));
    }
    let count = format!("{} format{}", rows.len(), if rows.len() == 1 { "" } else { "s" });
    c.text(&count, rect(w - 160.0, bottom, 144.0, FOOTER), Regular, 12.5, Right, DIM);
}

/// The right column: what the highlighted format means for this conversion.
fn details(c: &mut Canvas, menu: &Menu, fmt: Option<Fmt>, source: Option<Fmt>, r: Rect) {
    let target = menu.kind == MenuKind::Target;
    c.text(if target { "Result" } else { "Format" }, rect(r.x, 8.0, r.w, 36.0), Regular, 14.0, Left, TEXT);
    let Some(fmt) = fmt else { return };
    c.text(fmt.name, rect(r.x, 8.0, r.w, 36.0), Medium, 12.5, Right, DIM);
    c.fill(rect(r.x, HEADER - 5.0, r.w, 1.0), 0.0, white(0.08));
    let mut y = HEADER + 10.0;
    let mut item = |c: &mut Canvas, label: &str, text: &str, color: Color| {
        c.text(label, rect(r.x, y, r.w, 18.0), Regular, 11.5, Left, FAINT);
        c.paragraph(text, rect(r.x, y + 19.0, r.w, 40.0), 13.0, color);
        y += 62.0;
    };
    item(c, "Type", fmt.desc, TEXT);
    if target {
        let (level, how) = quality(source, fmt);
        item(c, "Quality", level.label(), if level == Quality::Lossy { WARM } else { GREEN });
        item(c, "Method", how, TEXT);
    }
    let names: Vec<String> = fmt.exts.iter().take(if target { 1 } else { 5 }).map(|e| format!(".{e}")).collect();
    item(c, if target { "Saved as" } else { "Opens" }, &names.join("  "), TEXT);
}

/// A row of choices where one is active. Returns its width.
fn segmented(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, items: &[(&str, bool, Hit)]) -> f32 {
    let widths: Vec<f32> = items.iter().map(|(t, ..)| c.measure(t, Regular, 12.5) + 24.0).collect();
    let total: f32 = widths.iter().sum();
    c.fill(rect(x, y, total, 30.0), 7.0, white(0.06));
    let mut at = x;
    for ((text, active, hit), w) in items.iter().zip(&widths) {
        let r = rect(at, y, *w, 30.0);
        let hover = hits.add(r, *hit);
        if *active {
            c.fill(r, 7.0, white(0.12));
        }
        c.text(text, r, Regular, 12.5, Center, if *active || hover { TEXT } else { DIM });
        at += w;
    }
    total
}

pub fn settings_menu(c: &mut Canvas, s: &State, hits: &mut Hits) {
    background(c, s.blurred, true);
    let set = &s.settings;
    let own_folder = set.out_dir.is_some();
    let rows: [(&str, [(&str, bool, Hit); 2]); 3] = [
        ("Save to", [("Original folder", !own_folder, Hit::SaveBeside), ("Choose", own_folder, Hit::SaveFolder)]),
        ("Speed", [("Full", !set.quiet, Hit::Quiet(false)), ("Quiet", set.quiet, Hit::Quiet(true))]),
        ("Metadata", [("Keep", !set.strip_metadata, Hit::Strip(false)), ("Remove", set.strip_metadata, Hit::Strip(true))]),
    ];
    let mut y = 14.0;
    for (label, items) in rows {
        c.text(label, rect(18.0, y, 100.0, 30.0), Regular, 13.5, Left, TEXT);
        let width: f32 = items.iter().map(|(t, ..)| c.measure(t, Regular, 12.5) + 24.0).sum();
        segmented(c, hits, c.w - 16.0 - width, y, &items);
        y += 44.0;
    }
    c.fill(rect(0.0, y + 2.0, c.w, 1.0), 0.0, white(0.08));
    y += 14.0;
    c.text("Found on this PC", rect(18.0, y, 200.0, 18.0), Regular, 11.5, Left, FAINT);
    let e = engines();
    let mut x = 18.0;
    for (name, found) in [
        ("FFmpeg", e.ffmpeg),
        ("Word", e.word),
        ("Excel", e.excel),
        ("PowerPoint", e.powerpoint),
        ("Edge", e.edge),
    ] {
        let w = c.measure(name, Regular, 12.5);
        c.text(name, rect(x, y + 20.0, w + 4.0, 22.0), Regular, 12.5, Left, if found { TEXT } else { white(0.2) });
        x += w + 14.0;
    }
}
