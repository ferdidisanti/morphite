//! The options of Convert and Compress, at the side of the large preview.

use super::gfx::{Align::*, Canvas, Font::*, Rect, rect};
use super::home;
use super::panel::{head, number, precise};
use super::state::{Expected, Group, Hit, Knob, MenuKind, QUALITY_STEPS, State, quality_place};
use super::view::*;
use super::{art, editor};
use crate::engine::options::{Axis, Control, place_of};
use crate::settings::{Num, Tool};

/// Draws the options with the button that starts below them.
pub fn options(c: &mut Canvas, s: &mut State, hits: &mut Hits, all: Rect) {
    editor::panel_title(c, all, art::tool_name(s.tool));
    let mut area = rect(all.x, TITLE_HEIGHT, all.w, all.h - TITLE_HEIGHT);
    let foot = home::export_height(s);
    area.h -= foot;
    home::export(c, s, hits, rect(area.x, area.y + area.h, area.w, foot));
    let at = s.editor.options_at;
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    let mut y = area.y + 12.0 - at;

    if s.files.len() > 1 {
        let text = format!("These options are for all {} files", s.files.len());
        c.text(&text, rect(x, y - 4.0, w, 22.0), Regular, 12.0, Left, c.t.ink(FAINT + 0.08));
        y += 26.0;
    }
    if s.tool == Tool::Convert {
        c.text("New format", rect(x, y, w, 34.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        let open = s.menu.as_ref().is_some_and(|m| m.kind == MenuKind::Target);
        let name = s.target.map(|t| t.name);
        // The bar above the files has the same box, so its width is known.
        s.anchors.1 = select_box(c, hits, x + w - s.anchors.1.w, y, name, open, Hit::Target);
        y += 48.0;
    }
    // Before the format is known, nothing else has a meaning.
    if s.compress() || s.target.is_some() {
        y = aim(c, s, hits, x, y, w);
    }
    y = methods(c, s, hits, x, y, w);
    y = controls(c, s, hits, x, y, w);

    hits.range = None;
    c.unclip();
    s.editor.options = area;
    end_options(c, s, area, y, at);
}

/// Notes how far the options of a panel can scroll, and draws their bar.
/// Only now the height is known. If less is left than before, the window paints again.
pub fn end_options(c: &mut Canvas, s: &mut State, area: Rect, y: f32, at: f32) {
    let long = y + at - area.y + 4.0;
    let e = &mut s.editor;
    e.options_room = (long - area.h).max(0.0);
    e.options_at = at.min(e.options_room);
    s.panel_changed = e.options_at != at;
    scroll_bar(c, area.inset(0.0, 4.0), long, at);
}

/// The quality or the size that the new files aim at, and the size to expect. Returns the end.
fn aim(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32) -> f32 {
    if !s.compress() && !s.bar_options() {
        return y;
    }
    let by = if s.compress() { Num::CompressBy } else { Num::ConvertBy };
    let size = s.settings.num(by) == 1;
    y += choices(c, hits, x, y, w, &[("Quality", !size, Hit::Set(by, 0)), ("Max file size", size, Hit::Set(by, 1))]) + 10.0;
    match home::aim_now(s) {
        Err(reason) => {
            let high = c.paragraph_height(&reason, w, 12.5);
            c.paragraph(&reason, rect(x, y, w, high + 4.0), 12.5, c.t.ink(FAINT + 0.08));
            y += high + 14.0;
        }
        Ok((part, steps, text, knob)) => {
            let name = if size { "Keep each file under" } else { "Quality" };
            c.text(name, rect(x, y + 1.0, w, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
            number(c, hits, s, x + w, y + 1.0, &text, knob, false);
            art::drawn(c, hits, s, rect(x, y + 31.0, w, art::DRAWN), art::Look::Rise, part, steps, knob);
            y += 31.0 + art::DRAWN + 12.0;
        }
    }
    let note = match s.expected {
        Expected::About(_) => home::expected(s).map(|(size, change)| change.map_or(size.clone(), |t| format!("{size}, {t}"))),
        Expected::Working => Some("Estimating the size...".into()),
        _ => None,
    };
    if let Some(note) = note {
        c.text(&note, rect(x, y - 4.0, w, 20.0), Regular, 12.0, Left, c.t.ink(DIM));
        y += 24.0;
    }
    y
}

/// How Compress makes each kind of file smaller. Returns the end.
fn methods(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32) -> f32 {
    let methods = if s.compress() { s.method_rows() } else { vec![] };
    let names: Vec<_> = methods.iter().filter_map(|m| m.picks.iter().find(|p| p.on)).map(|p| p.name).collect();
    if methods.is_empty() || !head(c, s, hits, x, &mut y, w, Group::Method, "Method", &names.join(", ")) {
        return y;
    }
    for m in &methods {
        let Some(now) = m.picks.iter().find(|p| p.on) else { continue };
        c.text(m.name, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        let color = if now.lossless { c.t.status(GREEN) } else { c.t.ink(FAINT + 0.08) };
        if m.picks.len() == 1 {
            // Nothing to choose.
            c.text(now.name, rect(x + 60.0, y, w - 60.0, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
            c.text(&now.note, rect(x, y + 20.0, w, 20.0), Regular, 12.0, Left, color);
            y += 52.0;
            continue;
        }
        let num = if let Hit::Set(num, _) = now.hit { num } else { Num::VideoCodec };
        let kind = |i: usize, name: &str| match name {
            _ if num != Num::VideoCodec => i,
            "H.264" => 0,
            "AV1" => 2,
            _ => 1,
        };
        let items: Vec<_> = m.picks.iter().enumerate().map(|(i, p)| (kind(i, p.name), p.name, p.on, p.hit)).collect();
        y += 26.0;
        y += art::cards(c, hits, x, y, w, num, &items) + 5.0;
        c.text(&now.note, rect(x, y, w, 20.0), Regular, 12.0, Left, color);
        y += 32.0;
    }
    y
}

/// The size, the frame rate, the sound and the part. Returns the end.
fn controls(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32) -> f32 {
    let sliders = s.sliders();
    for (group, title, list) in [
        (Group::Picture, "Picture", &[Control::Side, Control::Fps, Control::Dpi][..]),
        (Group::Sound, "Sound", &[Control::Kbps]),
        (Group::Part, if s.in_pages() { "Pages" } else { "Part" }, &[Control::Range]),
    ] {
        let mine: Vec<_> = sliders.iter().filter(|o| list.contains(&o.0)).collect();
        // A section where nothing works would only take room.
        if mine.iter().all(|o| o.1.is_some()) {
            continue;
        }
        let inside: Vec<_> = mine.iter().filter(|o| o.1.is_none()).map(|o| match (o.0, s.options.range) {
            (Control::Range, None) => "All".into(),
            (Control::Range, Some((a, b))) if s.in_pages() => format!("{a} to {b}"),
            (Control::Range, Some((a, b))) => format!("{} to {}", precise(a), precise(b)),
            (Control::Kbps, _) if !s.compress() && s.value(Control::Kbps) == 0 => "Highest".into(),
            (control, _) => option_text(control, s.value(control)),
        }).collect();
        // "Original, Original" says it twice.
        let inside = if inside.iter().all(|t| *t == inside[0]) { inside[0].clone() } else { inside.join(", ") };
        if !head(c, s, hits, x, &mut y, w, group, title, &inside) {
            continue;
        }
        for (control, reason) in mine {
            y += match reason {
                None => option(c, s, hits, *control, x, y, w),
                Some(_) => off_slider(c, hits, *control, x, y, w),
            };
        }
        y += 2.0;
    }
    y
}

/// The value of an option as the panel shows it.
fn option_text(control: Control, now: u32) -> String {
    match control {
        Control::Kbps if now == 0 => "Auto".into(),
        Control::Limit | Control::Goal if now == 0 => "Off".into(),
        _ if now == 0 => "Original".into(),
        Control::Side => format!("{now} px"),
        Control::Kbps => format!("{now} kbps"),
        Control::Limit => format!("{now} MB"),
        _ => now.to_string(),
    }
}

fn name(control: Control) -> &'static str {
    match control {
        Control::Quality => "Quality",
        Control::Side => "Size",
        Control::Fps => "Frames per second",
        Control::Kbps => "Bit rate",
        Control::Dpi => "Pixels per inch",
        Control::Limit | Control::Goal => "Keep each file under",
        Control::Range => "Part",
    }
}

/// Draws one line for an option that cannot change anything. Its tip says why. Returns the used height.
fn off_slider(c: &mut Canvas, hits: &mut Hits, control: Control, x: f32, y: f32, w: f32) -> f32 {
    let name = name(control);
    let hover = hits.add(rect(x - 4.0, y, w + 8.0, 26.0), Hit::Off(control));
    let color = c.t.ink(if hover { FAINT + 0.06 } else { FAINT - 0.08 });
    c.text(name, rect(x, y + 1.0, w, 24.0), Regular, 12.5, Left, color);
    c.text("Not available", rect(x, y + 1.0, w, 24.0), Regular, 12.0, Right, color);
    34.0
}

/// Draws one option. Returns the used height.
fn option(c: &mut Canvas, s: &State, hits: &mut Hits, control: Control, x: f32, y: f32, w: f32) -> f32 {
    let o = &s.options;
    let knob = Knob::Option(control);
    let label = |c: &mut Canvas, text: &str| c.text(text, rect(x, y + 1.0, w, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    // The size limits the width or the height. The two words work as tabs, so they do not look like the number.
    let axis = |c: &mut Canvas, hits: &mut Hits| {
        let height = s.axis() == Axis::Height;
        c.text("Max", rect(x, y + 1.0, 40.0, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        let mut at = x + c.measure("Max", Regular, 12.5) + 9.0;
        for (i, word) in ["width", "height"].into_iter().enumerate() {
            let on = (i == 1) == height;
            let tw = c.measure(word, Regular, 12.5);
            let r = rect(at - 5.0, y + 1.0, tw + 10.0, 24.0);
            let hover = hits.add(r, Hit::Set(Num::SideBy, i as i32));
            if hover && !on {
                c.fill(r, 5.0, c.t.ink(0.08));
            }
            let color = if on { c.t.ink(TEXT) } else { c.t.ink(if hover { DIM + 0.1 } else { FAINT }) };
            c.text(word, rect(at, y + 1.0, tw + 2.0, 24.0), Regular, 12.5, Left, color);
            if on {
                c.fill(rect(at, y + 23.0, tw, 2.0), 1.0, c.t.accent);
            }
            at += tw + 10.0;
        }
    };
    if control == Control::Range {
        let (first, last) = s.range_ends();
        if last <= first {
            return 0.0;
        }
        let (a, b) = o.range.unwrap_or((first, last));
        let pages = s.in_pages();
        // The title above says what it is: "From 0:05 to 0:20".
        label(c, "From");
        let text = |v: f64| if pages { format!("{v}") } else { precise(v) };
        let used = number(c, hits, s, x + w, y + 1.0, &text(b), knob, true);
        c.text("to", rect(x + w - used - 22.0, y + 1.0, 20.0, 24.0), Regular, 12.0, Center, c.t.ink(FAINT));
        number(c, hits, s, x + w - used - 24.0, y + 1.0, &text(a), knob, false);
        let part = |v: f64| ((v - first) / (last - first)) as f32;
        let sound = s.wave.as_ref().filter(|v| Some(&v.0) == s.files.get(s.selected)).map(|v| &v.1[..]);
        let count = if pages { (last - first) as usize + 1 } else { 0 };
        art::trim(c, hits, s, rect(x, y + 31.0, w, art::DRAWN), [part(a), part(b)], count, sound, knob);
        return 31.0 + art::DRAWN + 14.0;
    }
    let now = s.value(control);
    let name = name(control);
    let text = match control {
        Control::Quality if now == 0 => "100".into(),
        // Compress picks one that fits the sound of the file.
        Control::Kbps if now == 0 && !s.compress() => "Highest".into(),
        _ => option_text(control, now),
    };
    number(c, hits, s, x + w, y + 1.0, &text, knob, false);
    if control == Control::Side {
        axis(c, hits);
    } else {
        label(c, name);
    }
    let stops = s.stops(control);
    let (part, steps) = match stops.len() {
        0 => (quality_place(if now > 0 { now } else { 100 }), if control == Control::Quality { QUALITY_STEPS } else { 0 }),
        n => (place_of(&stops, now), n as i32 - 1),
    };
    let high = art::tall(s, knob, art::DRAWN);
    art::drawn(c, hits, s, rect(x, y + 31.0, w, high), art::look_of(s, knob), part, steps, knob);
    31.0 + high + 14.0
}
