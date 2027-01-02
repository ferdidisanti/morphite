//! The right panel: preview, options, expected result and file details. Also the large preview.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::loader::Want;
use super::state::{Expected, Hit, Knob, State, file_size};
use super::view::*;
use crate::engine::options::{Control, Cut};
use crate::engine::preview::clock;
use crate::formats::{Quality, detect};
use crate::settings::Flag;

const LINE: f32 = 23.0;

/// Asks for the pictures of the selected file that are not loaded yet.
pub fn want_pictures(s: &mut State) {
    let Some(file) = s.files.get(s.selected).cloned() else { return };
    let picture = detect(&file).is_some_and(super::gallery::has_picture);
    if picture && s.facts.contains_key(&file) {
        let place = s.place();
        if !s.before.as_ref().is_some_and(|b| b.0 == file && b.1 == place) {
            s.wants.insert(0, Want::Shot(file, place, false));
        }
    }
    if let Some(made) = s.made.get(s.selected).cloned().flatten() {
        let place = s.place_after();
        let known = s.after.as_ref().is_some_and(|b| b.0 == made && b.1 == place);
        if !known && detect(&made).is_some_and(super::gallery::has_picture) {
            s.wants.insert(0, Want::Shot(made, place, true));
        }
    }
}

/// Draws the selected picture, or says why there is none.
fn shot(c: &mut Canvas, s: &State, r: Rect, large: bool) {
    let file = s.files.get(s.selected);
    let current = if s.showing_after() { s.after.as_ref() } else { s.before.as_ref().filter(|b| Some(&b.0) == file) };
    let size = if large { 14.0 } else { 12.0 };
    match current.map(|b| &b.2) {
        Some(Some(shot)) => {
            c.rounded_picture(if large { &shot.large } else { &shot.small }, r, small_radius(c));
        }
        Some(None) => c.text("No preview", r, Regular, size, Center, c.t.ink(FAINT)),
        None => {
            let facts = file.and_then(|f| s.facts.get(f));
            if let Some(text) = facts.and_then(|f| f.text.as_ref()).filter(|_| !s.showing_after()) {
                let inner = r.inset(if large { 24.0 } else { 10.0 }, if large { 20.0 } else { 8.0 });
                c.fill(r, small_radius(c), c.t.ink(0.04));
                c.paragraph(text, inner, if large { 13.0 } else { 9.0 }, c.t.ink(DIM));
            } else {
                let waits = s.showing_after() || file.and_then(|f| detect(f)).is_some_and(super::gallery::has_picture);
                let text = if waits { "Loading..." } else { "No preview for this format" };
                c.text(text, r, Regular, size, Center, c.t.ink(FAINT));
            }
        }
    }
}

/// The buttons before and after, and the slider for pages and time. Returns the used height.
fn shot_controls(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    let mut used = 0.0;
    let facts = s.files.get(s.selected).and_then(|f| s.facts.get(f));
    let (seconds, pages) = facts.map_or((0.0, 0), |f| (if f.ratio > 0.0 { f.seconds } else { 0.0 }, f.pages));
    if seconds > 0.2 || pages > 1 {
        let place = s.place();
        let (part, text) = if pages > 1 {
            (place / (pages - 1) as f64, format!("Page {} of {pages}", place as u32 + 1))
        } else {
            (place / seconds, format!("{} of {}", clock(place), clock(seconds)))
        };
        let text_w = 92.0;
        slider(c, hits, rect(x + 8.0, y + 13.0, w - text_w - 16.0, 4.0), &[part as f32], Knob::Place);
        c.text(&text, rect(x + w - text_w, y, text_w, 30.0), Regular, 11.5, Right, c.t.ink(DIM));
        used += 32.0;
    }
    if s.can_compare() {
        let after = s.showing_after();
        let items = [("Before", !after, Hit::After(false)), ("After", after, Hit::After(true))];
        let wide = segments_width(c, &items);
        segmented(c, hits, (x + (w - wide) / 2.0).round(), y + used + 2.0, &items);
        used += 36.0;
    }
    used
}

/// A line with one or two round handles. `parts` are between 0 and 1.
pub fn slider(c: &Canvas, hits: &mut Hits, track: Rect, parts: &[f32], knob: Knob) {
    let hover = hits.add(rect(track.x - 8.0, track.y - 13.0, track.w + 16.0, 30.0), Hit::Slide(knob));
    c.fill(track, 2.0, c.t.ink(0.16));
    let at = |p: f32| track.x + track.w * p.clamp(0.0, 1.0);
    let (from, to) = if let [a, b] = parts { (at(*a), at(*b)) } else { (track.x, at(parts[0])) };
    c.fill(rect(from, track.y, to - from, 4.0), 2.0, c.t.accent);
    for p in parts {
        c.circle(at(*p), track.y + 2.0, if hover { 8.0 } else { 7.0 }, c.t.ink.alpha(1.0));
    }
}

/// Small buttons in rows, where one is active. Returns the used height.
fn choices(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, items: &[(String, bool, Hit)]) -> f32 {
    let (mut left, mut top) = (0.0, 0.0);
    for (text, active, hit) in items {
        let wide = c.measure(text, Regular, 12.0) + 18.0;
        if left > 0.0 && left + wide > w + 0.5 {
            left = 0.0;
            top += 32.0;
        }
        let r = rect(x + left, y + top, wide, 27.0);
        let hover = hits.add(r, *hit);
        c.fill(r, small_radius(c), if *active { c.t.accent.alpha(0.42) } else { c.t.ink(if hover { 0.12 } else { 0.06 }) });
        c.text(text, r, Regular, 12.0, Center, c.t.ink(if *active || hover { TEXT } else { DIM }));
        left += wide + 5.0;
    }
    top + 32.0
}

pub fn details_panel(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let h = s.panel_h.clamp(60.0, area.h);
    let area = rect(area.x, area.y, area.w, h);
    s.panel_area = area;
    panel(c, area, 0.05);
    let view = area.inset(1.0, 1.0);
    c.clip(view);
    hits.range = Some((view.y, view.y + view.h));
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    let top = area.y - s.panel_scroll;
    let mut y = top;
    let divider = |c: &Canvas, y: f32| c.fill(rect(area.x, y, area.w, 1.0), 0.0, c.t.ink(0.08));
    let title = |c: &mut Canvas, text: &str, y: f32| c.text(text, rect(x, y + 8.0, w, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
    let pair = |c: &mut Canvas, y: &mut f32, label: &str, value: &str, color: Color| {
        c.text(label, rect(x, *y, 92.0, 22.0), Regular, 12.5, Left, c.t.ink(FAINT + 0.06));
        c.text(value, rect(x + 74.0, *y, w - 74.0, 22.0), Regular, 12.5, Right, color);
        *y += LINE;
    };
    let ink = c.t.ink(TEXT);
    let file = s.files.get(s.selected).cloned();
    let facts = file.as_ref().and_then(|f| s.facts.get(f)).cloned();

    // Preview.
    if let Some(file) = &file {
        title(c, &file.file_name().unwrap_or_default().to_string_lossy(), y);
        y += 38.0;
        let ratio = facts.as_ref().map_or(1.5, |f| if f.ratio > 0.0 { f.ratio } else { 1.5 });
        let r = rect(x, y, w, (w / ratio).clamp(90.0, 190.0).round());
        let hover = hits.add(r, Hit::Large(true));
        shot(c, s, r, false);
        if hover {
            let spot = rect(r.x + r.w - 32.0, r.y + 6.0, 26.0, 26.0);
            c.fill(spot, 6.0, BLACK.alpha(0.6));
            c.icon(glyph::EXPAND, spot, 12.0, WHITE.alpha(0.95));
        }
        y += r.h + 6.0;
        y += shot_controls(c, s, hits, x, y, w) + 6.0;
    }

    // Options.
    let controls = s.controls();
    if let Some(target) = s.target.filter(|_| !controls.is_empty()) {
        divider(c, y);
        title(c, if s.tool.is_some() { "Options".into() } else { format!("{} options", target.name) }.as_str(), y);
        y += 38.0;
        for control in controls {
            y += option(c, s, hits, control, x, y, w);
        }
        y += 4.0;
    }

    // Result.
    if y > top {
        divider(c, y);
    }
    title(c, "Result", y);
    y += 38.0;
    if let Some((level, how)) = s.verdict() {
        let color = c.t.status(if level == Quality::Lossy { WARM } else { GREEN });
        pair(c, &mut y, "Quality", level.label(), color);
        pair(c, &mut y, "Method", &how, ink);
        if let Some(last) = &s.last {
            let change = format!("{} to {}", file_size(last.before), file_size(last.after));
            pair(c, &mut y, "Size", &change, ink);
            pair(c, &mut y, "Time", &format!("{:.1} s", last.seconds), ink);
        } else if !s.files.is_empty() {
            let text = match s.expected {
                Expected::Working => "Calculating...".into(),
                Expected::Unknown => "After converting".into(),
                Expected::About(bytes) => {
                    let all = s.sizes.iter().sum::<u64>().max(1);
                    format!("About {} ({}%)", file_size(bytes), (bytes as f64 / all as f64 * 100.0).round())
                }
            };
            let strong = matches!(s.expected, Expected::About(_));
            let color = c.t.ink(if strong { TEXT } else { FAINT });
            pair(c, &mut y, "Expected", &text, color);
        }
    } else {
        let hint = "Choose a target format to see its options, its quality and the expected size.";
        c.paragraph(hint, rect(x, y, w, 60.0), 12.5, c.t.ink(FAINT));
        y += 54.0;
    }
    y += 9.0;

    // Details.
    if let (Some(file), Some(format)) = (&file, file.as_ref().and_then(|f| detect(f))) {
        divider(c, y);
        title(c, "Details", y);
        y += 38.0;
        pair(c, &mut y, "Type", format.desc, ink);
        pair(c, &mut y, "Size", &file_size(s.sizes.get(s.selected).copied().unwrap_or(0)), ink);
        let facts = facts.unwrap_or_default();
        for (label, value) in &facts.rows {
            pair(c, &mut y, label, value, ink);
        }
        y += 9.0;
        divider(c, y);
        let strip = s.settings.on(Flag::Strip);
        c.text("Remove metadata", rect(x, y + 4.0, w - 44.0, 36.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        toggle(c, hits, x + w, y + 12.0, strip, Hit::Toggle(Flag::Strip));
        y += 42.0;
        if !facts.meta.is_empty() {
            for line in &facts.meta {
                let icon = if strip { glyph::REMOVE } else { glyph::INFO };
                c.icon(icon, rect(x, y, 14.0, 20.0), 9.5, c.t.ink(FAINT));
                let color = if strip { c.t.ink(FAINT) } else { c.t.ink(DIM + 0.1) };
                c.text(line, rect(x + 20.0, y, w - 20.0, 20.0), Regular, 12.0, Left, color);
                y += 20.0;
            }
            y += 8.0;
        } else if s.facts.contains_key(file) {
            c.text("None found in this file", rect(x, y - 6.0, w, 18.0), Regular, 12.0, Left, c.t.ink(FAINT));
            y += 20.0;
        }
    }

    divider(c, y);
    let (free, total) = s.disk;
    c.text("Free space", rect(x, y + 11.0, 80.0, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    let used = if total > 0 { 1.0 - free as f32 / total as f32 } else { 0.0 };
    let track = rect(x + 80.0, y + 21.0, 60.0, 3.0);
    c.fill(track, 1.5, c.t.ink(0.16));
    let color = if used > 0.95 { c.t.status(WARM) } else { c.t.ink(DIM) };
    c.fill(rect(track.x, track.y, track.w * used, 3.0), 1.5, color);
    c.text(&file_size(free), rect(x, y + 11.0, w, 22.0), Regular, 12.5, Right, ink);
    y += 44.0;

    hits.range = None;
    c.unclip();
    // The next paint uses this height.
    let content = (y - top).round();
    s.panel_changed = content != s.panel_h;
    s.panel_h = content;
    s.panel_room = (content - area.h).max(0.0);
    let scroll = s.panel_scroll.min(s.panel_room);
    s.panel_changed |= scroll != s.panel_scroll;
    s.panel_scroll = scroll;
    scroll_bar(c, area, content, scroll);
}

/// Draws one option. Returns the used height.
fn option(c: &mut Canvas, s: &State, hits: &mut Hits, control: Control, x: f32, y: f32, w: f32) -> f32 {
    let o = &s.options;
    let Some(to) = s.target else { return 0.0 };
    let label = |c: &mut Canvas, text: &str, value: &str| {
        c.text(text, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        c.text(value, rect(x, y, w, 22.0), Regular, 12.5, Right, c.t.ink(DIM));
    };
    match control {
        Control::Quality => {
            let best = match to.id {
                "webp" | "avif" => "Lossless",
                _ => "Highest",
            };
            let text = if o.quality == 100 { best.into() } else { o.quality.to_string() };
            label(c, "Quality", &text);
            slider(c, hits, rect(x + 8.0, y + 36.0, w - 16.0, 4.0), &[(o.quality - 10) as f32 / 90.0], Knob::Quality);
            return 58.0;
        }
        Control::Range => {
            let (first, last) = s.range_ends();
            let (a, b) = o.range.unwrap_or((first, last));
            if last <= first {
                return 0.0;
            }
            let pages = s.in_pages();
            let text = match (o.range, pages) {
                (None, true) => "All".into(),
                (None, false) => "Whole file".into(),
                (_, true) if a == b => format!("{a}"),
                (_, true) => format!("{a} to {b}"),
                _ => format!("{} to {}", precise(a), precise(b)),
            };
            label(c, if pages { "Pages" } else { "Part" }, &text);
            let part = |v: f64| ((v - first) / (last - first)) as f32;
            slider(c, hits, rect(x + 8.0, y + 36.0, w - 16.0, 4.0), &[part(a), part(b)], Knob::Range);
            return 58.0;
        }
        _ => {}
    }
    let (name, now) = match control {
        Control::Side if to.cat == crate::formats::Cat::Image && to.id != "gif" => ("Longest side", o.side),
        Control::Side => ("Size", o.side),
        Control::Fps => ("Frames per second", o.fps),
        Control::Kbps => ("Bit rate (kbps)", o.kbps),
        Control::Dpi => ("Pixels per inch", o.dpi),
        Control::Cut => ("Save", (o.cut == Cut::Range) as u32),
        _ => ("Keep each file under", o.limit),
    };
    label(c, name, "");
    let text = |v: u32| match (control, v) {
        (Control::Cut, 0) => "Every page".into(),
        (Control::Cut, _) => "Some pages".into(),
        (Control::Limit, 0) => "Off".into(),
        (Control::Limit, v) => format!("{v} MB"),
        (Control::Side, 0) => "Original".into(),
        (Control::Side, v) if name == "Size" => format!("{v}p"),
        (_, 0) if control == Control::Kbps => "Highest".into(),
        (_, 0) => "Original".into(),
        (_, v) => v.to_string(),
    };
    let items: Vec<_> = control.values(to).iter().map(|v| (text(*v), *v == now, Hit::Option(control, *v))).collect();
    24.0 + choices(c, hits, x, y + 24.0, w, &items) + 4.0
}

/// Time with tenths, for short parts.
fn precise(seconds: f64) -> String {
    let whole = seconds.floor();
    format!("{}.{}", clock(whole), ((seconds - whole) * 10.0) as u32)
}

/// The selected picture over the whole window.
pub fn large_preview(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    let all = rect(0.0, 0.0, c.w, c.h);
    hits.add(rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT), Hit::Large(false));
    c.fill(all, 0.0, c.t.base.mix(BLACK, 0.5).alpha(1.0));
    let name = s.files.get(s.selected).and_then(|f| f.file_name()).unwrap_or_default().to_string_lossy().into_owned();
    c.text(&name, rect(20.0, 8.0, c.w - 240.0, 28.0), Medium, 14.0, Left, c.t.ink(TEXT));
    shot(c, s, rect(24.0, TITLE_HEIGHT + 4.0, c.w - 48.0, c.h - TITLE_HEIGHT - 88.0), true);
    let w = (c.w - 48.0).min(420.0);
    let place = rect((c.w - w) / 2.0, c.h - 76.0, w, 76.0);
    hits.add(place, Hit::Modal);
    shot_controls(c, s, hits, place.x, place.y, w);
    if s.files.len() > 1 {
        for (x, icon, step) in [(6.0, glyph::LEFT, -1), (c.w - 42.0, glyph::RIGHT, 1)] {
            icon_button(c, hits, rect(x, c.h / 2.0 - 24.0, 36.0, 48.0), icon, 16.0, Hit::Step(step));
        }
    }
}
