//! The details panel on the right: preview, options, expected result and file details. Also the large preview.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::gallery::has_picture;
use super::loader::{LARGE, Want};
use super::state::{Expected, Full, Hit, Knob, Loaded, MAX_LENS, State, detent, file_size};
use super::view::*;
use crate::engine::options::{Axis, Control, place_of};
use super::state::quality_place;
use crate::engine::preview::{Pixels, clock};
use crate::formats::{Quality, detect};
use crate::settings::{Flag, Num};

const LINE: f32 = 23.0;

/// Asks for the pictures of the selected file that are not loaded yet.
pub fn want_pictures(s: &mut State) {
    let Some(file) = s.files.get(s.selected).cloned() else { return };
    let picture = detect(&file).is_some_and(has_picture);
    let mut wants = vec![];
    if picture && s.facts.contains_key(&file) {
        let place = s.place();
        if !s.before.as_ref().is_some_and(|b| b.0 == file && b.1 == place) {
            wants.push(Want::Shot(file, place, false));
        } else if s.need_full && shrunk(&s.before) && !loaded(&s.full[0], &file, place) {
            wants.push(Want::Full(file, place, false));
        }
    }
    if let Some(made) = s.made.get(s.selected).cloned().flatten().filter(|_| s.can_compare()) {
        let place = s.place_after();
        if !s.after.as_ref().is_some_and(|b| b.0 == made && b.1 == place) {
            wants.push(Want::Shot(made, place, true));
        } else if s.need_full && shrunk(&s.after) && !loaded(&s.full[1], &made, place) {
            wants.push(Want::Full(made, place, true));
        }
    }
    s.wants.splice(0..0, wants);
}

/// True if the loaded picture has fewer pixels than its file.
pub fn shrunk(b: &Option<Loaded>) -> bool {
    b.as_ref().and_then(|b| b.2.as_ref()).is_some_and(|shot| shot.large.w.max(shot.large.h) >= LARGE)
}

fn loaded(full: &Option<Full>, path: &std::path::Path, place: f64) -> bool {
    full.as_ref().is_some_and(|f| f.0 == path && f.1 == place)
}

/// The sharpest picture that is here. `i` is 0 for before and 1 for after.
fn sharpest(s: &State, i: usize, large: bool) -> Option<&Pixels> {
    let b = [&s.before, &s.after][i].as_ref()?;
    let shot = b.2.as_ref()?;
    let full = s.full[i].as_ref().filter(|f| large && f.0 == b.0 && f.1 == b.1).and_then(|f| f.2.as_ref());
    Some(full.unwrap_or(if large { &shot.large } else { &shot.small }))
}

/// Draws the selected picture, or says why there is none. With a result, a line divides before and after.
fn shot(c: &mut Canvas, s: &mut State, hits: &mut Hits, view: Rect, large: bool) {
    let mut lens = std::mem::take(&mut s.lens);
    if !large {
        lens.zoom = 1.0;
    }
    let current = s.before.as_ref().map(|b| &b.0) == s.files.get(s.selected);
    let compare = s.can_compare();
    let pictures = [sharpest(s, 0, large).filter(|_| current), sharpest(s, 1, large).filter(|_| compare)];
    let Some(first) = pictures[0].or(pictures[1]) else {
        lens.arrange(view, view.w / view.h);
        s.lens = lens;
        return no_picture(c, s, view, large);
    };
    lens.arrange(view, first.w as f32 / first.h.max(1) as f32);
    let (place, shown) = (lens.place, lens.shown);
    let both = pictures.iter().all(Option::is_some);
    let line = (shown.x + shown.w * if both { lens.split } else if pictures[0].is_some() { 1.0 } else { 0.0 }).round();
    let radius = small_radius(c);
    let parts = [rect(shown.x, shown.y, line - shown.x, shown.h), rect(line, shown.y, shown.x + shown.w - line, shown.h)];
    let mut need_full = false;
    // An icon is a square with empty bands around the picture. The square goes past the original, so that both match.
    let side = place.w.max(place.h);
    let square = rect(place.x + (place.w - side) / 2.0, place.y + (place.h - side) / 2.0, side, side);
    let padded = pictures[0].is_some() && pictures[1].is_some_and(|p| p.w == p.h);
    for (picture, (cut, place)) in pictures.into_iter().zip(parts.into_iter().zip([place, if padded { square } else { place }])) {
        let Some(picture) = picture else { continue };
        need_full |= large && place.w * c.scale() > picture.w as f32 * 1.05;
        if cut.w >= 0.5 {
            c.picture_part(picture, place, shown, cut, radius);
        }
    }
    let only_before = compare && pictures[0].is_some() && pictures[1].is_none();
    s.need_full = need_full;
    if large {
        hits.add(shown, Hit::Look);
    }

    let size = if large { 12.0 } else { 10.5 };
    let pill = |c: &mut Canvas, text: &str, right: bool, room: f32| {
        let w = c.measure(text, Medium, size) + 14.0;
        if room > w + 12.0 {
            let x = if right { shown.x + shown.w - w - 6.0 } else { shown.x + 6.0 };
            let r = rect(x, shown.y + shown.h - size - 16.0, w, size + 10.0);
            c.fill(r, 5.0, BLACK.alpha(0.62));
            c.text(text, r, Medium, size, Center, WHITE.alpha(0.94));
        }
    };
    if only_before {
        let text = if s.after.is_some() { "No preview of the result" } else { "Making the result..." };
        pill(c, text, true, shown.w);
    }
    if both {
        pill(c, "Before", false, line - shown.x);
        pill(c, "After", true, shown.x + shown.w - line);
        let grip = if large { 15.0 } else { 11.0 };
        let hover = hits.add(rect(line - grip, shown.y, grip * 2.0, shown.h), Hit::Slide(Knob::Split));
        let held = s.held.is_some_and(|h| h.0 == Knob::Split);
        c.fill(rect(line - 2.0, shown.y, 4.0, shown.h), 0.0, BLACK.alpha(0.28));
        c.fill(rect(line - 1.0, shown.y, 2.0, shown.h), 0.0, WHITE);
        let (x, y) = (line, shown.y + shown.h / 2.0);
        c.circle(x, y, grip + 1.0, BLACK.alpha(0.35));
        c.circle(x, y, if hover || held { grip } else { grip - 1.0 }, WHITE);
        let a = grip * 0.3;
        for side in [-1.0, 1.0] {
            let tip = x + side * grip * 0.62;
            c.lines(&[(tip - side * a, y - a), (tip, y), (tip - side * a, y + a)], 1.5, BLACK.alpha(0.8));
        }
    }
    s.lens = lens;
}

fn no_picture(c: &mut Canvas, s: &State, r: Rect, large: bool) {
    let file = s.files.get(s.selected);
    let size = if large { 14.0 } else { 12.0 };
    if let Some(text) = file.and_then(|f| s.facts.get(f)).and_then(|f| f.text.as_ref()) {
        let inner = r.inset(if large { 24.0 } else { 10.0 }, if large { 20.0 } else { 8.0 });
        c.fill(r, small_radius(c), c.t.ink(0.04));
        c.paragraph(text, inner, if large { 13.0 } else { 9.0 }, c.t.ink(DIM));
        return;
    }
    let waits = file.and_then(|f| detect(f)).is_some_and(has_picture);
    let text = match (waits, &s.before) {
        (true, None) => "Loading...",
        (true, _) => "No preview",
        _ => "No preview for this format",
    };
    c.text(text, r, Regular, size, Center, c.t.ink(FAINT));
}

/// The slider for pages and time. Returns the used height.
fn place_slider(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    let facts = s.files.get(s.selected).and_then(|f| s.facts.get(f));
    let (seconds, pages) = facts.map_or((0.0, 0), |f| (if f.ratio > 0.0 { f.seconds } else { 0.0 }, f.pages));
    if seconds <= 0.2 && pages <= 1 {
        return 0.0;
    }
    let place = s.place();
    let (part, now, end) = if pages > 1 {
        (place / (pages - 1) as f64, format!("{}", place as u32 + 1), format!("of {pages}"))
    } else {
        (place / seconds, clock(place), format!("of {}", clock(seconds)))
    };
    let end_w = c.measure(&end, Regular, 12.0) + 4.0;
    c.text(&end, rect(x + w - end_w, y, end_w, 30.0), Regular, 12.0, Right, c.t.ink(DIM));
    number(c, hits, s, x + w - end_w - 2.0, y + 3.0, &now, Knob::Place, false);
    let steps = if pages > 1 { pages as i32 - 1 } else { 0 };
    slider(c, hits, s, rect(x + 8.0, y + 13.0, w - end_w - 74.0, 4.0), &[part as f32], steps, Knob::Place);
    34.0
}

/// A line with one or two round handles. `parts` are between 0 and 1.
/// With a few steps it shows a mark for each stop, and the handle snaps to them.
#[allow(clippy::too_many_arguments)]
pub fn slider(c: &Canvas, hits: &mut Hits, s: &State, track: Rect, parts: &[f32], steps: i32, knob: Knob) {
    let hover = hits.add(rect(track.x - 8.0, track.y - 13.0, track.w + 16.0, 30.0), Hit::Slide(knob));
    let stops = steps > 0 && track.w / steps as f32 >= 5.0;
    let mut parts = [parts[0], parts.get(1).copied().unwrap_or(-1.0)];
    let held = s.held.filter(|h| h.0 == knob);
    if let Some((_, part)) = held.filter(|_| stops) {
        parts[s.held_end as usize] = detent(part, steps);
    }
    let two = parts[1] >= 0.0;
    c.fill(track, 2.0, c.t.ink(0.16));
    let at = |p: f32| track.x + track.w * p.clamp(0.0, 1.0);
    let (from, to) = if two { (at(parts[0]), at(parts[1])) } else { (track.x, at(parts[0])) };
    c.fill(rect(from, track.y, (to - from).max(0.0), 4.0), 2.0, c.t.accent);
    if stops {
        for i in 0..=steps {
            let x = at(i as f32 / steps as f32);
            let here = (x - to).abs() < 1.0 || two && (x - from).abs() < 1.0;
            let passed = x >= from && x <= to;
            let color = if here { c.t.ink(TEXT) } else if passed { c.t.accent } else { c.t.ink(0.26) };
            c.fill(rect(x - 0.75, track.y + 12.0, 1.5, if here { 6.0 } else { 4.0 }), 0.75, color);
        }
    }
    for p in parts.iter().filter(|p| **p >= 0.0) {
        c.circle(at(*p), track.y + 2.0, if hover || held.is_some() { 8.0 } else { 7.0 }, c.t.ink.alpha(1.0));
    }
}

/// The number of a slider. A click lets the user type another one. Returns its width.
#[allow(clippy::too_many_arguments)]
pub fn number(c: &mut Canvas, hits: &mut Hits, s: &State, right: f32, y: f32, text: &str, knob: Knob, end: bool) -> f32 {
    if let Some(edit) = s.edit.as_ref().filter(|e| e.knob == knob && e.end == end) {
        let wide = c.measure(&edit.text, Regular, 12.5);
        let w = (wide + 16.0).max(46.0);
        let r = rect(right - w, y, w, 24.0);
        hits.add(r, Hit::Modal);
        c.fill(r, 5.0, c.t.ink(0.08));
        c.stroke(r, 5.0, c.t.accent);
        let left = r.x + (w - wide) / 2.0;
        if edit.fresh && !edit.text.is_empty() {
            c.fill(rect(left - 2.0, y + 4.0, wide + 4.0, 16.0), 2.0, c.t.accent.alpha(0.5));
        } else if s.caret {
            c.fill(rect(left + wide + 0.5, y + 5.0, 1.2, 14.0), 0.0, c.t.ink(TEXT));
        }
        c.text(&edit.text, rect(left, y, wide + 6.0, 24.0), Regular, 12.5, Left, c.t.ink(TEXT));
        return w;
    }
    let w = c.measure(text, Regular, 12.5) + 12.0;
    let r = rect(right - w, y, w, 24.0);
    let hover = hits.add(r, Hit::Edit(knob, end));
    c.fill(r, 5.0, c.t.ink(if hover { 0.13 } else { 0.055 }));
    c.text(text, r, Regular, 12.5, Center, c.t.ink(if hover { TEXT } else { DIM + 0.1 }));
    w
}

/// Draws the panel over the whole height of the window. A note can cover its lower end.
pub fn details_panel(c: &mut Canvas, s: &mut State, hits: &mut Hits, all: Rect, covered: f32) {
    s.panel_area = all;
    // The same color and opacity as the boxes in the middle.
    c.fill(all, 0.0, c.t.base.mix(c.t.ink, 0.05).alpha(c.t.panel));
    if c.t.borders {
        c.fill(rect(all.x, all.y, 1.0, all.h), 0.0, c.t.ink(0.11));
    }
    c.text("Details", rect(all.x + 16.0, 8.0, 90.0, 28.0), Medium, 14.0, Left, c.t.ink(TEXT));
    let area = rect(all.x, TITLE_HEIGHT, all.w, (all.h - TITLE_HEIGHT - covered).max(1.0));
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    let top = area.y - s.panel_scroll;
    let mut y = top;
    let divider = |c: &Canvas, y: f32| c.fill(rect(area.x + 1.0, y, area.w - 1.0, 1.0), 0.0, c.t.ink(0.08));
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
        // The large preview covers this one.
        if !s.large {
            shot(c, s, hits, r, false);
        }
        if hover {
            let spot = rect(r.x + r.w - 32.0, r.y + 6.0, 26.0, 26.0);
            c.fill(spot, 6.0, BLACK.alpha(0.6));
            c.icon(glyph::EXPAND, spot, 12.0, WHITE.alpha(0.95));
        }
        y += r.h + 6.0;
        y += place_slider(c, s, hits, x, y, w) + 6.0;
    }

    // Methods.
    let methods = if s.compress() { s.methods() } else { vec![] };
    if !methods.is_empty() {
        divider(c, y);
        title(c, "Method", y);
        y += 38.0;
        for m in methods {
            let now = (s.settings.num(m.num).max(0) as usize).min(m.choices.len() - 1);
            c.text(m.name, rect(x, y, 60.0, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
            let color = if m.lossless(now) { c.t.status(GREEN) } else { c.t.ink(FAINT + 0.06) };
            c.text(m.notes[now], rect(x + 44.0, y, w - 44.0, 22.0), Regular, 12.0, Right, color);
            y += 26.0;
            let items: Vec<_> = m.choices.iter().enumerate().map(|(i, n)| (*n, i == now, Hit::Set(m.num, i as i32))).collect();
            segmented(c, hits, x, y, &items);
            y += 42.0;
        }
    }

    // Options.
    let sliders = s.sliders();
    if !sliders.is_empty() {
        divider(c, y);
        let name = if s.compress() { "More options".into() } else { format!("{} options", s.target.map_or("", |t| t.name)) };
        title(c, &name, y);
        y += 38.0;
        for (control, reason) in sliders {
            y += match reason {
                None => option(c, s, hits, control, x, y, w),
                Some(_) => off_slider(c, hits, control, x, y, w),
            };
        }
        y += 4.0;
    }

    // Result.
    if y > top {
        divider(c, y);
        title(c, "Result", y);
    } else {
        y -= 34.0;
    }
    y += 38.0;
    if let Some((level, how)) = s.verdict() {
        let color = c.t.status(if level == Quality::Lossy { WARM } else { GREEN });
        pair(c, &mut y, "Quality", level.label(), color);
        if !how.is_empty() {
            pair(c, &mut y, "Settings", &how, ink);
        }
        if let Some(last) = &s.last {
            let change = format!("{} to {}", file_size(last.before), file_size(last.after));
            pair(c, &mut y, "Size", &change, ink);
            pair(c, &mut y, "Time", &format!("{:.1} s", last.seconds), ink);
        } else if !s.files.is_empty() {
            let text = match s.expected {
                Expected::Working => "Calculating...".into(),
                Expected::Unknown => if s.compress() { "After compressing" } else { "After converting" }.into(),
                Expected::About(bytes) => {
                    let all = s.sizes.iter().sum::<u64>().max(1);
                    if s.compress() && bytes * 100 >= all * 99 {
                        "Already small".into()
                    } else if s.compress() {
                        format!("About {}, {} smaller", file_size(bytes), super::state::less(all, bytes))
                    } else {
                        format!("About {} ({}%)", file_size(bytes), (bytes as f64 / all as f64 * 100.0).round())
                    }
                }
            };
            let strong = matches!(s.expected, Expected::About(_));
            let color = c.t.ink(if strong { TEXT } else { FAINT });
            pair(c, &mut y, "Expected", &text, color);
        }
    } else {
        let hint = if s.compress() {
            "Add a file to see its preview and how small it gets."
        } else if file.is_some() {
            "Choose a target format to see its options, its quality and the expected size."
        } else {
            "Add a file to see its preview, its options and its details."
        };
        c.paragraph(hint, rect(x, y, w, 60.0), 12.5, c.t.ink(FAINT));
        y += 54.0;
    }
    y += 9.0;

    // Details.
    if let Some(format) = file.as_ref().and_then(|f| detect(f)) {
        divider(c, y);
        title(c, "Details", y);
        y += 38.0;
        pair(c, &mut y, "Type", &format.kind(), ink);
        pair(c, &mut y, "Size", &file_size(s.sizes.get(s.selected).copied().unwrap_or(0)), ink);
        let facts = facts.unwrap_or_default();
        let searched = facts.meta.is_some();
        for (label, value) in &facts.rows {
            pair(c, &mut y, label, value, ink);
        }
        y += 9.0;
        divider(c, y);
        let strip = s.settings.on(Flag::Strip);
        c.text("Remove metadata", rect(x, y + 4.0, w - 44.0, 36.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        toggle(c, hits, x + w, y + 12.0, strip, Hit::Toggle(Flag::Strip));
        y += 42.0;
        let meta = facts.meta.unwrap_or_default();
        if !meta.is_empty() {
            for line in &meta {
                let icon = if strip { glyph::REMOVE } else { glyph::INFO };
                c.icon(icon, rect(x, y, 14.0, 20.0), 9.5, c.t.ink(FAINT));
                let color = if strip { c.t.ink(FAINT) } else { c.t.ink(DIM + 0.1) };
                c.text(line, rect(x + 20.0, y, w - 20.0, 20.0), Regular, 12.0, Left, color);
                y += 20.0;
            }
            y += 8.0;
        } else if searched {
            c.text("None found in this file", rect(x, y - 6.0, w, 18.0), Regular, 12.0, Left, c.t.ink(FAINT));
            y += 20.0;
        }
    }

    hits.range = None;
    c.unclip();
    let content = (y - top).round();
    s.panel_room = (content - area.h).max(0.0);
    let scroll = s.panel_scroll.min(s.panel_room);
    s.panel_changed = scroll != s.panel_scroll;
    s.panel_scroll = scroll;
    scroll_bar(c, area, content, scroll);
}

/// Draws a slider that is turned off, without a number and without stops. Returns the used height.
fn off_slider(c: &mut Canvas, hits: &mut Hits, control: Control, x: f32, y: f32, w: f32) -> f32 {
    let name = match control {
        Control::Quality => "Quality",
        Control::Side => "Size",
        Control::Fps => "Frames per second",
        Control::Kbps => "Bit rate",
        Control::Dpi => "Pixels per inch",
        Control::Limit | Control::Goal => "Keep each file under",
        Control::Range => "Part",
    };
    let hover = hits.add(rect(x - 4.0, y, w + 8.0, 54.0), Hit::Off(control));
    let color = c.t.ink(if hover { FAINT + 0.06 } else { FAINT - 0.08 });
    c.text(name, rect(x, y + 1.0, w, 24.0), Regular, 12.5, Left, color);
    c.text("Not available", rect(x, y + 1.0, w, 24.0), Regular, 12.0, Right, color);
    let track = rect(x + 8.0, y + 38.0, w - 16.0, 4.0);
    c.fill(track, 2.0, c.t.ink(0.08));
    c.circle(track.x + track.w, track.y + 2.0, 6.0, c.t.base.mix(c.t.ink, 0.24).alpha(1.0));
    62.0
}

/// Draws one option. Returns the used height.
fn option(c: &mut Canvas, s: &State, hits: &mut Hits, control: Control, x: f32, y: f32, w: f32) -> f32 {
    let o = &s.options;
    let track = rect(x + 8.0, y + 38.0, w - 16.0, 4.0);
    let knob = Knob::Option(control);
    let label = |c: &mut Canvas, text: &str| c.text(text, rect(x, y + 1.0, w, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    // The size limits the width or the height, as the user chooses.
    let axis = |c: &mut Canvas, hits: &mut Hits, room: f32| {
        let height = s.axis() == Axis::Height;
        let names = |a, b| [(a, !height, Hit::Set(Num::SideBy, 0)), (b, height, Hit::Set(Num::SideBy, 1))];
        let long = names("Max width", "Max height");
        if segments_width(c, &long) <= room {
            return segmented(c, hits, x, y - 2.0, &long);
        }
        c.text("Max", rect(x, y + 1.0, 40.0, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        let left = x + c.measure("Max", Regular, 12.5) + 8.0;
        segmented(c, hits, left, y - 2.0, &names("Width", "Height"));
    };
    if control == Control::Range {
        let (first, last) = s.range_ends();
        if last <= first {
            return 0.0;
        }
        let (a, b) = o.range.unwrap_or((first, last));
        let pages = s.in_pages();
        label(c, if pages { "Pages" } else { "Part" });
        let text = |v: f64| if pages { format!("{v}") } else { precise(v) };
        let used = number(c, hits, s, x + w, y + 1.0, &text(b), knob, true);
        c.text("to", rect(x + w - used - 22.0, y + 1.0, 20.0, 24.0), Regular, 12.0, Center, c.t.ink(FAINT));
        number(c, hits, s, x + w - used - 24.0, y + 1.0, &text(a), knob, false);
        let part = |v: f64| ((v - first) / (last - first)) as f32;
        let steps = if pages { (last - first) as i32 } else { 0 };
        slider(c, hits, s, track, &[part(a), part(b)], steps, knob);
        return 64.0;
    }
    let now = s.value(control);
    let (name, zero) = match control {
        Control::Quality => ("Quality", "Highest"),
        Control::Side => ("Size", "Original"),
        Control::Fps => ("Frames per second", "Original"),
        Control::Kbps => ("Bit rate", "Highest"),
        Control::Dpi => ("Pixels per inch", ""),
        _ => ("Keep each file under", "Off"),
    };
    let text = match control {
        _ if now == 0 => zero.into(),
        Control::Side => format!("{now} px"),
        Control::Kbps => format!("{now} kbps"),
        Control::Limit => format!("{now} MB"),
        _ => now.to_string(),
    };
    let used = number(c, hits, s, x + w, y + 1.0, &text, knob, false);
    if control == Control::Side {
        axis(c, hits, w - used - 10.0);
    } else {
        label(c, name);
    }
    let stops = s.stops(control);
    if stops.is_empty() {
        slider(c, hits, s, track, &[quality_place(if now > 0 { now } else { 100 })], 0, knob);
        return 62.0;
    }
    slider(c, hits, s, track, &[place_of(&stops, now)], stops.len() as i32 - 1, knob);
    70.0
}

/// A size in KB as the user types it: 500 for 500 KB, 2.5 for 2.5 MB.
pub fn goal_number(goal: u32) -> String {
    if goal < 1000 { goal.to_string() } else { (goal as f64 / 1000.0).to_string() }
}

/// Time with tenths, for short parts.
pub fn precise(seconds: f64) -> String {
    let whole = seconds.floor();
    format!("{}.{}", clock(whole), ((seconds - whole) * 10.0) as u32)
}

/// The selected picture over the whole window, with its zoom.
pub fn large_preview(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    let all = rect(0.0, 0.0, c.w, c.h);
    hits.add(rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT), Hit::Large(false));
    c.fill(all, 0.0, c.t.base.mix(BLACK, if c.t.dark() { 0.5 } else { 0.08 }).alpha(1.0));
    let name = s.files.get(s.selected).and_then(|f| f.file_name()).unwrap_or_default().to_string_lossy().into_owned();
    c.text(&name, rect(20.0, 8.0, c.w - 240.0, 28.0), Medium, 14.0, Left, c.t.ink(TEXT));
    let edge = if s.files.len() > 1 { 48.0 } else { 24.0 };
    let w = (c.w - 48.0).min(440.0);
    let x = ((c.w - w) / 2.0).round();
    let facts = s.files.get(s.selected).and_then(|f| s.facts.get(f));
    let moves = facts.is_some_and(|f| f.pages > 1 || f.seconds > 0.2 && f.ratio > 0.0);
    let height = 12.0 + if moves { 68.0 } else { 34.0 };
    let bar = rect(x, c.h - height, w, height);
    shot(c, s, hits, rect(edge, TITLE_HEIGHT + 4.0, c.w - edge * 2.0, bar.y - TITLE_HEIGHT - 14.0), true);
    hits.add(bar, Hit::Modal);
    let used = place_slider(c, s, hits, x, bar.y, w);

    // The zoom.
    let y = bar.y + used;
    let zoom = s.lens.zoom;
    let fit = rect(x + w - 44.0, y + 1.0, 44.0, 28.0);
    let hover = hits.add(fit, Hit::LookZoom(0));
    c.fill(fit, small_radius(c), c.t.ink(if hover { 0.14 } else { 0.07 }));
    c.text("Fit", fit, Regular, 12.5, Center, c.t.ink(if zoom > 1.0 || hover { TEXT } else { DIM }));
    number(c, hits, s, fit.x - 8.0, y + 3.0, &format!("{}%", (zoom * 100.0).round()), Knob::Zoom, false);
    let plus = fit.x - 8.0 - 56.0 - 28.0;
    icon_button(c, hits, rect(x, y + 1.0, 28.0, 28.0), glyph::LESS, 11.0, Hit::LookZoom(-1));
    icon_button(c, hits, rect(plus, y + 1.0, 28.0, 28.0), glyph::ADD, 11.0, Hit::LookZoom(1));
    let track = rect(x + 42.0, y + 13.0, plus - x - 56.0, 4.0);
    slider(c, hits, s, track, &[zoom.ln() / MAX_LENS.ln()], 0, Knob::Zoom);

    if s.files.len() > 1 {
        for (x, icon, step) in [(6.0, glyph::LEFT, -1), (c.w - 42.0, glyph::RIGHT, 1)] {
            icon_button(c, hits, rect(x, c.h / 2.0 - 24.0, 36.0, 48.0), icon, 16.0, Hit::Step(step));
        }
    }
}
