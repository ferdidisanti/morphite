//! The options of Merge in the details panel, and the text fields for a name and for a part of a file.

use super::gfx::{Align::*, Canvas, Font::*, Rect, rect};
use super::panel;
use super::state::{Hit, Knob, State};
use super::view::*;
use crate::engine::media;
use crate::engine::merge::Kind;
use crate::formats::{Family, detect};
use crate::settings::{Flag, Num, Settings};

/// A choice, a slider or a switch among the options.
enum Row {
    Pick(&'static str, Num, &'static [&'static str]),
    Slide(&'static str, Num),
    /// A switch with a line that says what it does, or nothing if the name is enough.
    Switch(&'static str, Flag, &'static str),
    /// A slider whose stops have names: the value, the name and a number that the row does not need.
    Stops(&'static str, Num, &'static [(i32, &'static str, u32)]),
    /// The shape of a video, on a frame that the mouse pulls.
    Shape(&'static str, Num),
    /// The pages on a sheet. The files decide the most.
    Sheet(&'static str, Num),
    /// The place of the page numbers, on a drawing of a page.
    Spots(&'static str, Num),
    /// The orientation of the pages, as cards with a drawing.
    Cards(&'static str, Num, &'static [&'static str]),
}

/// The options that change something for this kind of merge.
fn rows(s: &State, kind: Kind) -> Vec<Row> {
    use Row::*;
    let num = |n| s.settings.num(n);
    let mut list = vec![];
    match kind {
        Kind::Pages => {
            list.push(Cards("Page orientation", Num::MergeTurn, &["Auto", "Portrait", "Landscape"]));
            list.push(Pick("Page size", Num::MergePaper, &["As they are", "Same width", "A4", "Letter", "A3", "A5", "Legal"]));
            list.push(Slide("Margin", Num::MergeMargin));
            list.push(Sheet("Pages on a sheet", Num::MergeSheet));
            list.push(Spots("Page numbers", Num::MergeNumbers));
        }
        Kind::Video => {
            list.push(Stops("Size", Num::MergeFrame, &media::FRAMES));
            list.push(Shape("Shape", Num::MergeShape));
            list.push(Pick("Videos of another shape", Num::MergeFill, &["Bars", "Blur", "Crop"]));
            list.push(Stops("Frame rate", Num::MergeFps, &media::RATES));
            list.push(Pick("Between videos", Num::MergeJoin, &["Cut", "Crossfade", "Black"]));
            if num(Num::MergeJoin) > 0 {
                list.push(Slide("Fade length", Num::MergeCross));
            }
            list.push(Slide("Fade in and out", Num::MergeFade));
            list.push(Slide("Quality if encoded again", Num::MergeQuality));
            list.push(Switch("Chapter for each video", Flag::MergeChapters, ""));
            if !s.settings.on(Flag::MergeMute) {
                list.push(Switch("Same loudness", Flag::MergeLevel, ""));
            }
            list.push(Switch("Remove the sound", Flag::MergeMute, ""));
        }
        Kind::Audio => {
            list.push(Pick("Between files", Num::MergeSoundJoin, &["Nothing", "Crossfade", "Silence"]));
            match num(Num::MergeSoundJoin) {
                0 => {}
                1 => list.push(Slide("Crossfade length", Num::MergeSoundCross)),
                _ => list.push(Slide("Silence length", Num::MergeSoundCross)),
            }
            list.push(Slide("Fade in and out", Num::MergeFade));
            // These formats keep every sample.
            if !s.target.is_some_and(|t| matches!(t.id, "wav" | "aiff" | "flac")) {
                list.push(Pick("Bit rate", Num::MergeSound, &["Best", "256", "192", "128", "96"]));
            }
            // WAV and AIFF have no chapters.
            if !s.target.is_some_and(|t| matches!(t.id, "wav" | "aiff" | "aac")) {
                list.push(Switch("Chapter for each file", Flag::MergeChapters, ""));
            }
            list.push(Switch("Same loudness", Flag::MergeLevel, ""));
            list.push(Switch("Cut silence at both ends", Flag::MergeTrim, ""));
        }
    }
    list
}

/// True if an option on screen has another value than at first.
fn changed(s: &State, kind: Kind) -> bool {
    let first = Settings::default();
    rows(s, kind).iter().any(|row| match row {
        Row::Pick(_, num, _) | Row::Cards(_, num, _) | Row::Stops(_, num, _) | Row::Shape(_, num) | Row::Slide(_, num) | Row::Sheet(_, num) | Row::Spots(_, num) => s.settings.num(*num) != first.num(*num),
        Row::Switch(_, flag, _) => s.settings.on(*flag) != first.on(*flag),
    })
}

/// Sets the options on screen back to their first values. The other kinds of merge keep theirs.
pub fn reset(s: &mut State) {
    let Some(kind) = s.merge_kind() else { return };
    let first = Settings::default();
    // An option can hide others, and they come back into view with it.
    while changed(s, kind) {
        for row in rows(s, kind) {
            match row {
                Row::Pick(_, num, _) | Row::Cards(_, num, _) | Row::Stops(_, num, _) | Row::Shape(_, num) | Row::Slide(_, num) | Row::Sheet(_, num) | Row::Spots(_, num) => s.settings.set_num(num, first.num(num)),
                Row::Switch(_, flag, _) => s.settings.set_flag(flag, first.on(flag)),
            }
        }
    }
}

/// Choices that go on in the next line if they are too wide. Returns the height.
fn wrapped(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, items: &[(&str, bool, Hit)]) -> f32 {
    let (mut from, mut at) = (0, y);
    while from < items.len() {
        let mut to = items.len();
        while to > from + 1 && segments_width(c, &items[from..to]) > w {
            to -= 1;
        }
        segmented(c, hits, x, at, &items[from..to]);
        from = to;
        at += 34.0;
    }
    at - y - 4.0
}

/// Cards next to each other, each with an outline of its page. Returns the height.
fn cards(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, num: Num, now: i32, choices: &[&str]) -> f32 {
    const HIGH: f32 = 74.0;
    let wide = (w - 8.0 * (choices.len() - 1) as f32) / choices.len() as f32;
    let radius = small_radius(c);
    for (i, name) in choices.iter().enumerate() {
        let r = rect(x + i as f32 * (wide + 8.0), y, wide, HIGH);
        let on = now == i as i32;
        let hover = hits.add(r, Hit::Set(num, i as i32));
        c.fill(r, radius, if on { c.t.accent.alpha(0.16) } else { c.t.ink(if hover { 0.09 } else { 0.05 }) });
        c.stroke(r, radius, if on { c.t.accent } else { c.t.ink(0.1) });
        let ink = c.t.ink(if on || hover { TEXT } else { DIM });
        let (mx, my) = (r.x + wide / 2.0, r.y + 27.0);
        let page = |c: &Canvas, x: f32, y: f32, w: f32, h: f32| {
            let r = rect(x - w / 2.0, y - h / 2.0, w, h);
            c.stroke(r, 2.5, ink);
            c.lines(&[(r.x + 5.0, r.y + h - 5.0), (r.x + w - 5.0, r.y + h - 5.0)], 1.0, ink);
        };
        match i {
            1 => page(c, mx, my, 22.0, 30.0),
            2 => page(c, mx, my, 30.0, 22.0),
            // Each page keeps its own way, so both are here.
            _ => {
                page(c, mx - 13.0, my, 18.0, 25.0);
                page(c, mx + 12.0, my + 3.5, 25.0, 18.0);
            }
        }
        c.text(name, rect(r.x, r.y + HIGH - 25.0, wide, 20.0), Regular, 12.0, Center, ink);
    }
    HIGH
}

/// A drawing of a page with the eight places for its number. A click on the chosen one takes the numbers away.
/// Returns the height.
fn spots(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, num: Num, now: i32) -> f32 {
    let page = rect(x + 1.0, y, 100.0, 128.0);
    c.fill(page, 4.0, c.t.ink(0.05));
    c.stroke(page, 4.0, c.t.ink(0.3));
    for i in 0..5 {
        let wide = if i == 4 { 20.0 } else { 38.0 };
        c.fill(rect(page.x + 31.0, page.y + 41.0 + i as f32 * 11.0, wide, 2.0), 1.0, c.t.ink(0.14));
    }
    for value in 1..=8 {
        let third = |column: i32| page.x + column as f32 * page.w / 3.0;
        let r = match value {
            1..=3 => rect(third(value - 1), page.y + page.h - 32.0, page.w / 3.0, 32.0),
            4..=6 => rect(third(value - 4), page.y, page.w / 3.0, 32.0),
            _ => rect(third((value - 7) * 2), page.y + 32.0, page.w / 3.0, page.h - 64.0),
        };
        let on = value == now;
        let hover = hits.add(r, Hit::Set(num, if on { 0 } else { value }));
        let (mx, my) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if on {
            c.circle(mx, my, 10.0, c.t.accent.alpha(1.0));
            c.text("1", rect(mx - 10.0, my - 10.0, 20.0, 20.0), Medium, 11.5, Center, c.t.accent.contrast());
        } else if hover {
            c.circle(mx, my, 10.0, c.t.ink(0.16));
            c.text("1", rect(mx - 10.0, my - 10.0, 20.0, 20.0), Medium, 11.5, Center, c.t.ink(TEXT));
        } else {
            c.circle(mx, my, 3.0, c.t.ink(0.34));
        }
    }
    let at = page.x + page.w + 16.0;
    let room = x + w - at;
    let name = ["Off", "Bottom left", "Bottom middle", "Bottom right", "Top left", "Top middle", "Top right", "Left side", "Right side"][now.clamp(0, 8) as usize];
    c.text(name, rect(at, y, room, 22.0), Regular, 12.5, Left, c.t.ink(TEXT));
    let about = if now == 0 { "Click a dot to put the number there." } else { "Click another dot to move it." };
    let h = c.paragraph_height(about, room, 11.5);
    c.paragraph(about, rect(at, y + 24.0, room, h + 4.0), 11.5, c.t.ink(FAINT + 0.06));
    if now > 0 {
        let wide = c.measure("Turn off", Regular, 12.5) + 26.0;
        button(c, hits, at + wide, y + h + 36.0, "Turn off", Hit::Set(num, 0));
    }
    page.h
}

/// The frame of the new video with the selected video in it, and a card for each shape. Returns the height.
fn shapes(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, num: Num) -> f32 {
    const STAGE: f32 = 132.0;
    const CARD: f32 = 42.0;
    let now = s.settings.num(num);
    let radius = small_radius(c);
    let stage = rect(x, y, w, STAGE);
    let hover = hits.add(stage, Hit::Slide(Knob::Shape));
    let held = s.held.is_some_and(|h| h.0 == Knob::Shape);
    c.fill(stage, radius, c.t.ink(0.045));
    let (mx, my) = (stage.x + stage.w / 2.0, stage.y + stage.h / 2.0);
    let fit = |ratio: f32, w: f32, h: f32| {
        let w = w.min(h * ratio);
        (w, w / ratio)
    };
    let boxed = |(w, h): (f32, f32)| rect((mx - w / 2.0).round(), (my - h / 2.0).round(), w.round(), h.round());
    let own = s.merged_frame().map_or(16.0 / 9.0, |f| f.0.0 as f32 / f.0.1.max(1) as f32);
    let (room_w, room_h) = (stage.w - 32.0, stage.h - 28.0);
    // The other shapes stay visible while the mouse pulls the frame.
    if hover || held {
        for other in &media::SHAPES {
            c.stroke(boxed(fit(other.2.0 as f32 / other.2.1 as f32, room_w, room_h)), 2.0, c.t.ink(0.07));
        }
    }
    let frame = boxed(fit(media::shape_ratio(now).map_or(own, |r| r as f32), room_w, room_h));
    c.fill(frame, 2.0, BLACK);
    let picture = s.files.get(s.selected).and_then(|f| s.thumbs.get(f)).and_then(|t| t.1.as_ref());
    if let Some(p) = picture {
        let turn = s.part(s.selected).1;
        let fill = s.settings.num(Num::MergeFill);
        if fill > 0 && turn == 0 {
            let k = (frame.w / p.w.max(1) as f32).max(frame.h / p.h.max(1) as f32);
            let (pw, ph) = (p.w as f32 * k, p.h as f32 * k);
            c.picture_part(p, rect(mx - pw / 2.0, my - ph / 2.0, pw, ph), frame, frame, 2.0);
            if fill == 1 {
                c.fill(frame, 2.0, BLACK.alpha(0.45));
            }
        }
        if fill != 2 || turn != 0 {
            c.rounded_picture(p, frame, 0.0, turn);
        }
    }
    let line = if hover || held { c.t.accent.alpha(1.0) } else { c.t.ink(0.5) };
    c.stroke(frame, 2.0, line);
    for (gx, gy) in [(frame.x, frame.y), (frame.x + frame.w, frame.y), (frame.x, frame.y + frame.h), (frame.x + frame.w, frame.y + frame.h)] {
        c.circle(gx, gy, 4.5, line);
        c.circle(gx, gy, 3.0, WHITE);
    }
    // The first card has the shape of the first video.
    let first = s.files.first().and_then(|f| s.facts.get(f)).filter(|f| f.ratio > 0.0).map_or(own, |f| if s.part(0).1 % 2 == 0 { f.ratio } else { 1.0 / f.ratio });
    let all = std::iter::once((0, "First", first)).chain(media::SHAPES.iter().map(|m| (m.0, m.1, m.2.0 as f32 / m.2.1 as f32)));
    let step = (w + 4.0) / 6.0;
    for (i, (value, name, ratio)) in all.enumerate() {
        let r = rect(x + (i % 6) as f32 * step, y + STAGE + 6.0 + (i / 6) as f32 * (CARD + 4.0), step - 4.0, CARD);
        let on = value == now;
        let hover = hits.add(r, Hit::Set(num, value));
        c.fill(r, radius.min(6.0), if on { c.t.accent.alpha(0.2) } else { c.t.ink(if hover { 0.1 } else { 0.05 }) });
        if on {
            c.stroke(r, radius.min(6.0), c.t.accent.alpha(1.0));
        }
        let ink = c.t.ink(if on || hover { TEXT } else { DIM });
        let (iw, ih) = fit(ratio, 20.0, 16.0);
        c.stroke(rect(r.x + (r.w - iw) / 2.0, r.y + 13.0 - ih / 2.0, iw, ih), 1.5, ink);
        c.text(name, rect(r.x, r.y + CARD - 19.0, r.w, 16.0), Regular, 10.5, Center, ink);
    }
    STAGE + 6.0 + 2.0 * CARD + 4.0
}

/// The shape for a mouse at this distance from the middle of the frame.
pub fn shape_at(x: f32, y: f32) -> i32 {
    let ratio = (x.abs().max(1.0) / y.abs().max(1.0)) as f64;
    let far = |s: &(i32, &str, (u32, u32))| (ratio / (s.2.0 as f64 / s.2.1 as f64)).ln().abs();
    media::SHAPES.iter().min_by(|a, b| far(a).total_cmp(&far(b))).map_or(0, |s| s.0)
}

/// Draws the part of the selected file and the options. Returns the end.
pub fn options(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32) -> f32 {
    let Some(kind) = s.merge_kind() else { return y };
    let label = |c: &mut Canvas, text: &str, y: f32| c.text(text, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    let line = |c: &mut Canvas, y: f32| c.fill(rect(x - 15.0, y, w + 31.0, 1.0), 0.0, c.t.ink(0.08));

    // Only this file.
    let file = s.files.get(s.selected);
    let format = file.and_then(|f| detect(f));
    let pages = s.current_facts().map_or(0, |f| f.pages);
    let part = kind != Kind::Pages || pages > 1 || format.is_some_and(|f| f.family != Family::Image);
    if part {
        line(c, y);
        let name = file.and_then(|f| f.file_name()).unwrap_or_default().to_string_lossy();
        c.text(&name, rect(x, y + 8.0, w, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
        y += 38.0;
        let (title, hint) = if kind == Kind::Pages { ("Pages", "All, or 1-3, 8") } else { ("Part", "All, or 0:05-1:20") };
        c.text(title, rect(x, y, 60.0, 30.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        field(c, s, hits, rect(x + 60.0, y, w - 60.0, 30.0), s.part(s.selected).0, hint, Knob::Part);
        y += 40.0;
    }

    // All files.
    line(c, y);
    let title = match kind {
        Kind::Pages => "Page options",
        Kind::Video => "Video options",
        Kind::Audio => "Audio options",
    };
    c.text(title, rect(x, y + 8.0, w - 60.0, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
    if changed(s, kind) {
        let r = rect(x + w - 50.0, y + 9.0, 50.0, 24.0);
        let hover = hits.add(r, Hit::ResetMerge);
        c.text("Reset", r, Regular, 12.5, Right, c.t.ink(if hover { TEXT } else { DIM }));
    }
    y += 38.0;
    for row in rows(s, kind) {
        match row {
            Row::Pick(name, num, choices) => {
                label(c, name, y);
                let now = s.settings.num(num);
                let items: Vec<_> = choices.iter().enumerate().map(|(i, t)| (*t, now == i as i32, Hit::Set(num, i as i32))).collect();
                y += 25.0 + wrapped(c, hits, x, y + 25.0, w, &items) + 12.0;
            }
            Row::Cards(name, num, choices) => {
                label(c, name, y);
                y += 26.0 + cards(c, hits, x, y + 26.0, w, num, s.settings.num(num), choices) + 12.0;
            }
            Row::Slide(name, num) => {
                label(c, name, y);
                let range = num.range();
                let value = s.settings.num(num);
                let text = if num == Num::MergeFade && value == 0 { "Off".into() } else { range.show(value) };
                panel::number(c, hits, s, x + w, y - 1.0, &text, Knob::Num(num), false);
                let part = (value - range.min) as f32 / (range.max - range.min) as f32;
                let steps = if range.step > 1 { range.steps() } else { 0 };
                panel::slider(c, hits, s, rect(x + 8.0, y + 32.0, w - 16.0, 4.0), &[part], steps, Knob::Num(num));
                y += 58.0;
            }
            Row::Stops(name, num, stops) => {
                label(c, name, y);
                let value = s.settings.num(num);
                let at = stops.iter().position(|o| o.0 == value).unwrap_or(0);
                // The words get the value that they lead to.
                let more = match s.merged_frame() {
                    Some(((w, h), _)) if num == Num::MergeFrame => format!(", {w} x {h}"),
                    // MPEG-2 has no lower rates.
                    Some((_, fps)) if num == Num::MergeFps && fps < 23.0 && s.target.is_some_and(|t| t.id == "mpg") => ", 30 in MPG".into(),
                    Some((_, fps)) if stops[at].2 == 0 => format!(", {}", (fps * 100.0).round() / 100.0),
                    _ => String::new(),
                };
                c.text(&format!("{}{more}", stops[at].1), rect(x + 80.0, y, w - 80.0, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
                let last = stops.len() - 1;
                panel::slider(c, hits, s, rect(x + 8.0, y + 32.0, w - 16.0, 4.0), &[at as f32 / last as f32], last as i32, Knob::Num(num));
                y += 64.0;
            }
            Row::Shape(name, num) => {
                label(c, name, y);
                let value = s.settings.num(num);
                let text = media::SHAPES.iter().find(|o| o.0 == value).map_or("As the first video", |o| o.1);
                c.text(text, rect(x + 60.0, y, w - 60.0, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
                y += 26.0 + shapes(c, s, hits, x, y + 26.0, w, num) + 14.0;
            }
            Row::Sheet(name, num) => {
                label(c, name, y);
                let (now, stops) = (s.sheet(), s.sheet_stops());
                if stops.len() < 2 {
                    c.text("1", rect(x, y, w, 22.0), Regular, 12.5, Right, c.t.ink(DIM));
                    y += 34.0;
                    continue;
                }
                panel::number(c, hits, s, x + w, y - 1.0, &now.to_string(), Knob::Num(num), false);
                let last = stops.len() - 1;
                let part = stops.iter().position(|n| *n == now).unwrap_or(last) as f32 / last as f32;
                panel::slider(c, hits, s, rect(x + 8.0, y + 32.0, w - 16.0, 4.0), &[part], last as i32, Knob::Num(num));
                y += 64.0;
            }
            Row::Spots(name, num) => {
                label(c, name, y);
                y += 26.0 + spots(c, hits, x, y + 26.0, w, num, s.settings.num(num)) + 14.0;
            }
            Row::Switch(name, flag, about) => {
                c.text(name, rect(x, y, w - 44.0, 26.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
                toggle(c, hits, x + w, y + 3.0, s.settings.on(flag), Hit::Toggle(flag));
                y += if about.is_empty() { 32.0 } else { 26.0 };
                if !about.is_empty() {
                    let h = c.paragraph_height(about, w - 44.0, 11.5);
                    c.paragraph(about, rect(x, y, w - 44.0, h + 4.0), 11.5, c.t.ink(FAINT + 0.06));
                    y += h + 12.0;
                }
            }
        }
    }
    y + 6.0
}

/// A field for text. A click starts to edit it.
pub fn field(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, text: &str, hint: &str, knob: Knob) {
    let edit = s.edit.as_ref().filter(|e| e.knob == knob);
    let radius = small_radius(c);
    let hover = hits.add(r, if edit.is_some() { Hit::Modal } else { Hit::Edit(knob, false) });
    c.fill(r, radius, c.t.ink(if edit.is_some() { 0.08 } else if hover { 0.12 } else { 0.06 }));
    let inner = r.inset(10.0, 0.0);
    let Some(edit) = edit else {
        let (text, ink) = if text.is_empty() { (hint, FAINT) } else { (text, TEXT) };
        return c.text(text, inner, Regular, 12.5, Left, c.t.ink(ink));
    };
    c.stroke(r, radius, c.t.accent);
    let wide = c.measure(&edit.text, Regular, 12.5);
    // A long text shows its end, where the letters appear.
    let left = inner.x - (wide + 2.0 - inner.w).max(0.0);
    c.clip(r.inset(5.0, 0.0));
    let middle = r.y + r.h / 2.0;
    if edit.fresh && !edit.text.is_empty() {
        c.fill(rect(left - 2.0, middle - 9.0, wide + 4.0, 18.0), 2.0, c.t.accent.alpha(0.5));
    } else if s.caret {
        c.fill(rect(left + wide + 0.5, middle - 8.0, 1.2, 16.0), 0.0, c.t.ink(TEXT));
    }
    c.text(&edit.text, rect(left, r.y, wide + 8.0, r.h), Regular, 12.5, Left, c.t.ink(TEXT));
    c.unclip();
}

/// The second line of the bar: the name of the new file.
pub fn name_line(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let title = "Name";
    let from = c.measure(title, Regular, 12.5) + 14.0;
    c.text(title, rect(r.x + 4.0, r.y, from, r.h), Regular, 12.5, Left, c.t.ink(DIM));
    let mut end = r.x + r.w;
    if !s.settings.on(Flag::Panel) {
        end -= button(c, hits, end, r.y + 2.0, "Options", Hit::Toggle(Flag::Panel)) + 10.0;
    }
    if let Some(to) = s.target {
        let ext = format!(".{}", to.exts[0]);
        let w = c.measure(&ext, Regular, 12.5) + 4.0;
        c.text(&ext, rect(end - w, r.y, w, r.h), Regular, 12.5, Left, c.t.ink(DIM));
        end -= w + 6.0;
    }
    let hint = if s.files.is_empty() { "The name of the first file".into() } else { s.merge_name() };
    let x = r.x + 4.0 + from;
    field(c, s, hits, rect(x, r.y + 2.0, (end - x).max(60.0), 30.0), &s.name, &hint, Knob::Name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_finds_the_nearest_shape() {
        let name = |x, y| media::SHAPES.iter().find(|s| s.0 == shape_at(x, y)).unwrap().1;
        assert_eq!([name(160.0, 90.0), name(-90.0, 160.0), name(50.0, -51.0), name(300.0, 0.0), name(0.0, 90.0), name(75.0, 100.0)], ["16:9", "9:16", "1:1", "21:9", "9:16", "3:4"]);
    }
}
