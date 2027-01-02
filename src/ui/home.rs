//! The middle of the window: the start screen of a tool, or the files with their options and the button that starts.

use super::art;
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::state::{duration, Expected, Hit, Knob, MenuKind, State, Status, file_size, less, quality_place, tool_flag};
use super::view::*;
use super::{gallery, panel};
use crate::engine::options::{Control, goal_text, place_of};
use crate::formats::by_name;
use crate::settings::{Num, Tool};

/// The strip at the top: the sign and the name of the open tool. Without the sidebar it has the signs of all tools.
/// Returns where it ends.
pub fn strip(c: &mut Canvas, s: &State, hits: &mut Hits, area: Rect) {
    let light = c.t.accent.alpha(if c.t.dark() { 0.17 } else { 0.13 });
    c.shade(rect(area.x, 0.0, area.w, 150.0), 0.0, light, c.t.accent.alpha(0.0));
    let end = area.x + area.w - if s.details_shown { 8.0 } else { 190.0 };
    let mut x = area.x + 20.0;
    if s.side_w <= 0.0 {
        x = 84.0;
        for tool in shown_tools(s) {
            let on = tool == s.tool;
            if on {
                art::badge(c, rect(x + 3.0, 10.0, 24.0, 24.0), tool, c.t.accent, 0.0);
                let name = art::tool_name(tool);
                let w = c.measure(name, Medium, 14.5) + 4.0;
                c.text(name, rect(x + 35.0, 8.0, w, 28.0), Medium, 14.5, Left, c.t.ink(TEXT));
                x += 35.0 + w + 8.0;
                continue;
            }
            let r = rect(x, 7.0, 30.0, 30.0);
            let open = hits.add(r, Hit::Tool(tool));
            let open = c.ease_on(("strip", tool), open);
            c.fill(r, small_radius(c), c.t.ink(0.10 * open));
            let color = art::tool_color(s, tool).mix(c.t.base, 0.45 * (1.0 - open));
            art::badge(c, rect(x + 5.0, 12.0, 20.0, 20.0), tool, color, open);
            x += 36.0;
        }
        return;
    }
    art::badge(c, rect(x, 10.0, 24.0, 24.0), s.tool, c.t.accent, 0.0);
    let name = art::tool_name(s.tool);
    let w = c.measure(name, Medium, 14.5) + 4.0;
    c.text(name, rect(x + 33.0, 8.0, w, 28.0), Medium, 14.5, Left, c.t.ink(TEXT));
    let from = x + 33.0 + w + 8.0;
    let about = art::tool_about(s.tool);
    if from + c.measure(about, Regular, 12.5) < end {
        c.text(about, rect(from, 9.0, end - from, 28.0), Regular, 12.5, Left, c.t.ink(FAINT + 0.06));
    }
}

/// The tools that the settings let the sidebar show. The open one is always there.
pub fn shown_tools(s: &State) -> Vec<Tool> {
    art::TOOLS.into_iter().filter(|t| s.tool == *t || s.settings.on(tool_flag(*t))).collect()
}

pub fn center(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    strip(c, s, hits, area);
    if s.compare() {
        return super::compare::center(c, s, hits, area);
    }
    let w = (area.w - 40.0).min(1240.0);
    let x = (area.x + (area.w - w) / 2.0).round();
    let y = TITLE_HEIGHT + 8.0;

    // What to do.
    let wide = w >= 740.0;
    let lines = match s.tool {
        Tool::Compress => 1,
        Tool::Pdf | Tool::Video | Tool::Audio => if w >= 520.0 { 1 } else { 2 },
        Tool::Gif | Tool::Ascii | Tool::Photo => 1,
        _ => if wide || !s.bar_options() { 1 } else { 2 },
    };
    let bar = rect(x, y, w, 14.0 + 48.0 * lines as f32);
    super::view::panel(c, bar, 0.05);
    let row = rect(x + 14.0, y + 11.0, w - 28.0, 40.0);
    let next = |from: f32| match lines {
        1 => rect(from, row.y, row.x + row.w - from, row.h),
        _ => rect(row.x, row.y + 48.0, row.w, row.h),
    };
    match s.tool {
        Tool::Compress => {
            s.anchors.0 = row;
            aim(c, s, hits, row);
        }
        Tool::Gif | Tool::Ascii | Tool::Photo => match super::studio::formats(s) {
            Some((num, names)) => {
                let now = s.settings.num(num).min(names.len() as i32 - 1);
                let items: Vec<_> = names.iter().enumerate().map(|(i, n)| (*n, now == i as i32, Hit::Set(num, i as i32))).collect();
                // A small window has no room for the words.
                let words = c.measure("Save as", Regular, 15.0) + 16.0;
                let from = if words + segments_width(c, &items) <= row.w { lead(c, row, "Save as") + 16.0 } else { row.x };
                segmented(c, hits, from, row.y + 5.0, &items);
            }
            None => _ = lead(c, row, "Save one PNG file for each effect"),
        },
        Tool::Pdf | Tool::Video | Tool::Audio => {
            let end = if s.pdf() { lead(c, row, "Make one PDF named") } else { sentence(c, s, hits, row, "Make one") };
            super::merge::name_line(c, s, hits, rect(next(end + 20.0).x, next(end).y + 3.0, next(end + 20.0).w, 34.0));
        }
        _ => {
            let end = sentence(c, s, hits, row, "to");
            // Without files, the box below has these formats.
            if s.target.is_none() && !s.files.is_empty() {
                quick(c, s, hits, next(end + 16.0));
            } else if s.bar_options() {
                aim(c, s, hits, next(end + 24.0));
            }
        }
    }

    let low = foot(c, s, hits, x, w);
    let top = y + bar.h + 10.0;
    let stage = rect(x, top, w, (low - 16.0 - top).max(100.0));
    c.fill(stage, c.t.radius, c.t.base.mix(c.t.ink, 0.03).alpha(c.t.panel));
    c.stroke(stage, c.t.radius, c.t.ink(0.07));
    if s.files.is_empty() {
        start(c, s, hits, rect(x + INSET, top + INSET, w - 2.0 * INSET, stage.h - INSET - 56.0));
    } else {
        gallery::gallery(c, s, hits, rect(x + 8.0, top + 10.0, w - 12.0, stage.h - 10.0 - 56.0));
    }
    let line = top + stage.h - INSET - 30.0;
    list_row(c, s, hits, rect(x + INSET, line, w - 2.0 * INSET, 30.0));
}

/// The row at the bottom: where the files go, what happens, and the button. Returns its upper edge.
pub fn foot(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, w: f32) -> f32 {
    // It is one thin row. A small window can need two.
    let mut names = vec!["Original folder".to_string()];
    names.extend(s.folder_names());
    let mut tag = if w >= 640.0 { 54.0 } else { 0.0 };
    let (go_text, hit, part) = now(s);
    let done = matches!(s.status, Status::Done(_));
    let small = w < 560.0;
    // The button keeps its width while its text changes.
    let mut go_w = (c.measure(&go_text, Medium, 13.0) + 60.0).clamp(if done || small { 132.0 } else { 186.0 }, 300.0);
    let again = if done { 96.0 } else { 0.0 };
    let mut words = words(s, hits);
    let mut said = words.0.as_ref().map_or(0.0, |t| c.measure(&t.0, Medium, 12.5) + if done { 28.0 } else { 0.0 });
    if let Some(time) = words.1.as_ref().filter(|_| done) {
        said += c.measure(time, Medium, 12.5) + 14.0;
    }
    // The folders leave the text some room, and the others go to the next row.
    let row_w = w - 2.0 * INSET;
    let alone = place_chips(c, &names, f32::MAX).0.last().map_or(0.0, |p| p.x + p.w);
    let narrow = small && alone + go_w + again + 12.0 > row_w;
    let folders = if narrow { row_w } else { row_w - go_w - again - if small { 12.0 } else { said.min(150.0) + 24.0 } };
    let (mut places, mut chips_h) = place_chips(c, &names, folders - tag);
    let mut chips_w = places.iter().map(|p| p.x + p.w).fold(0.0, f32::max) + tag;
    // A long message, such as the reason of a problem, gets its own line.
    let mut left = row_w - chips_w - 32.0 - if narrow { 0.0 } else { go_w + again };
    if done && said > left {
        // The files are already in their folder, so the result takes the place of the folders.
        places.clear();
        (left, tag, chips_w, chips_h) = (left + chips_w + 10.0, 0.0, 0.0, CHIP);
    }
    let mut long = said > left;
    if long && matches!(s.status, Status::Idle) {
        // A hint is not worth another row.
        (words, long) = ((None, None), false);
    }
    let extra = if long { 22.0 } else { 0.0 };
    // The button is a little higher than the folders, and both have the same middle.
    let lower = if narrow { 0.0 } else { (GO - CHIP) / 2.0 };
    let foot_h = extra + chips_h + if narrow { GO + GAP } else { 2.0 * lower };
    let foot = rect(x + INSET, c.h - foot_h - 18.0, row_w, foot_h);

    let (at, mut y) = (foot.x, foot.y);
    if long {
        say(c, words, rect(at + 2.0, y - 2.0, row_w - 4.0, 20.0), done);
        y += extra + lower;
    } else {
        y += lower;
        say(c, words, rect(at + chips_w + if places.is_empty() { 6.0 } else { 14.0 }, y, left.max(0.0), CHIP), done);
    }
    if tag > 0.0 {
        c.text("Save to", rect(at + 2.0, y, tag, CHIP), Regular, 12.5, Left, c.t.ink(DIM));
    }
    folder_chips(c, s, hits, at + tag, y, &names, &places);
    let line = foot.y + foot.h - GO;
    if narrow {
        go_w = row_w - if done { again + 6.0 } else { 0.0 };
    }
    let go = rect(foot.x + foot.w - go_w, line, go_w, GO);
    if done {
        // A second button, for the next files.
        let r = rect(go.x - again - 6.0, line, again, GO);
        let hover = hits.add(r, Hit::New);
        c.fill(r, round(r), c.t.ink(if hover { 0.16 } else { 0.08 }));
        c.text("Start over", r, Medium, 12.5, Center, c.t.ink(TEXT));
    }
    go_button(c, s, hits, go, &go_text, hit, part);
    foot.y
}

/// The formats of the sentence: "[PNG] to [WEBP]". Returns where it ends.
fn sentence(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect, word: &str) -> f32 {
    let open = |s: &State, kind| s.menu.as_ref().is_some_and(|m| m.kind == kind);
    let mut x = r.x;
    if s.tool == Tool::Convert {
        let source = s.source_label();
        s.anchors.0 = select_box(c, hits, x, r.y + 3.0, source.as_deref(), open(s, MenuKind::Source), Hit::Source);
        x += s.anchors.0.w + 12.0;
    }
    let w = c.measure(word, Regular, 15.0);
    c.text(word, rect(x, r.y + 3.0, w + 4.0, 34.0), Regular, 15.0, Left, c.t.ink(DIM));
    x += w + 12.0;
    s.anchors.1 = select_box(c, hits, x, r.y + 3.0, s.target.map(|t| t.name), open(s, MenuKind::Target), Hit::Target);
    x + s.anchors.1.w
}

/// Words at the start of the bar. Returns where they end.
fn lead(c: &mut Canvas, r: Rect, words: &str) -> f32 {
    let w = c.measure(words, Regular, 15.0);
    c.text(words, rect(r.x, r.y + 3.0, w + 4.0, 34.0), Regular, 15.0, Left, c.t.ink(DIM));
    r.x + w
}

/// The formats that people need most, as long as none is chosen. One click takes one.
fn quick(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let source = s.source();
    let usual = ["jpg", "png", "webp", "pdf", "mp4", "gif", "webm", "mp3", "wav", "flac", "docx", "xlsx", "csv", "zip", "7z"];
    let mut x = r.x;
    for f in usual.iter().filter_map(|id| by_name(id)).filter(|f| s.fits(f) && source != Some(*f)) {
        let w = c.measure(f.name, Medium, 12.5) + 26.0;
        if x + w > r.x + r.w {
            break;
        }
        let b = rect(x, r.y + 5.0, w, 30.0);
        let hit = Hit::Format(f.id);
        let hover = hits.add(b, hit);
        let warm = c.ease_on(("chip", hit), hover);
        let color = art::category_color(f.cat);
        c.fill(b, 15.0, color.alpha(0.18 + 0.22 * warm));
        c.text(f.name, b, Medium, 12.5, Center, c.t.ink(TEXT));
        x += w + 7.0;
    }
}

/// The quality or the size that the new files aim at: the place of the slider, its steps, its value and what it
/// moves. Without an effect, the reason.
pub fn aim_now(s: &State) -> Result<(f32, i32, String, Knob), String> {
    let size = s.settings.num(if s.compress() { Num::CompressBy } else { Num::ConvertBy }) == 1;
    let reason = if s.compress() {
        (!size && s.all_lossless()).then(|| "Every pixel stays, so the quality has no effect".to_string())
    } else {
        s.bar_reason(if size { Control::Limit } else { Control::Quality }).filter(|_| !s.convert_open())
    };
    if let Some(reason) = reason {
        return Err(reason);
    }
    Ok(if size {
        let stops = s.stops(Control::Goal);
        if stops.is_empty() {
            return Err("Choose the format first".into());
        }
        (place_of(&stops, s.goal()), stops.len() as i32 - 1, goal_text(s.goal()), Knob::Option(Control::Goal))
    } else if s.compress() {
        let (value, range) = (s.settings.num(Num::Quality), Num::Quality.range());
        ((value - range.min) as f32 / (range.max - range.min) as f32, 0, value.to_string(), Knob::Num(Num::Quality))
    } else {
        let now = s.value(Control::Quality);
        let now = if now == 0 { 100 } else { now };
        (quality_place(now), 0, now.to_string(), Knob::Option(Control::Quality))
    })
}

/// The same in one row, with the bars for it.
fn aim(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let by = if s.compress() { Num::CompressBy } else { Num::ConvertBy };
    let size = s.settings.num(by) == 1;
    let items = [("Quality", !size, Hit::Set(by, 0)), ("Max file size", size, Hit::Set(by, 1))];
    segmented(c, hits, r.x, r.y + 5.0, &items);
    let x = r.x + segments_width(c, &items) + 14.0;
    let right = r.x + r.w;
    let (part, steps, text, knob) = match aim_now(s) {
        Ok(now) => now,
        Err(reason) => return c.text(&reason, rect(x, r.y, right - x, r.h), Regular, 12.5, Left, c.t.ink(FAINT + 0.06)),
    };
    let used = panel::number(c, hits, s, right, r.y + 8.0, &text, knob, false);
    let room = rect(x, r.y, (right - used.max(44.0) - 10.0 - x).max(40.0), r.h);
    art::drawn(c, hits, s, room, art::Look::Rise, part, steps, knob);
}

/// The space between the edges of the file area and the rows of buttons in it and below it.
const INSET: f32 = 14.0;
/// The height of the folders and of the button, and the space between their rows.
const CHIP: f32 = 30.0;
const GO: f32 = 36.0;
const GAP: f32 = 9.0;

/// Places the folders in rows. The last one is the plus button.
fn place_chips(c: &mut Canvas, names: &[String], width: f32) -> (Vec<Rect>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut places = vec![];
    for i in 0..=names.len() {
        let w = if i < names.len() { (c.measure(&names[i], Regular, 12.5) + 44.0).min(200.0) } else { 30.0 };
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += CHIP + 6.0;
        }
        places.push(rect(x, y, w, CHIP));
        x += w + 6.0;
    }
    (places, y + CHIP)
}

/// Draws the folders. A click picks one, a right click opens its menu, and dragging moves it.
fn folder_chips(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, names: &[String], places: &[Rect]) {
    for (i, place) in places.iter().enumerate() {
        let r = rect(x + place.x, y + place.y, place.w, place.h);
        let Some(name) = names.get(i) else {
            let hover = hits.add(r, Hit::AddFolder);
            c.fill(r, round(r), c.t.ink(if hover { 0.12 } else { 0.05 }));
            c.icon(glyph::ADD, r, 11.0, c.t.ink(if hover { TEXT } else { DIM }));
            continue;
        };
        let selected = match i {
            0 => s.out_dir().is_none(),
            _ => s.out_dir().as_ref() == s.settings.folders.get(i - 1),
        };
        let hover = hits.add(r, Hit::Folder(i));
        let held = s.folder_drag.as_ref().is_some_and(|d| d.moved && d.index == i);
        c.fill(r, round(r), if selected { c.t.accent.alpha(0.26) } else { c.t.ink(if hover { 0.12 } else { 0.05 }) });
        if held {
            c.stroke(r, round(r), c.t.accent);
        }
        let ink = c.t.ink(if selected || hover { TEXT } else { DIM });
        c.icon(glyph::FOLDER, rect(r.x + 9.0, r.y, 18.0, r.h), 13.0, ink);
        c.text(name, rect(r.x + 33.0, r.y, r.w - 41.0, r.h), Regular, 12.5, Left, ink);
    }
}

/// The row below the files: the button that empties the list at the left, and at the right what is in the list,
/// the button for more files and the large preview.
/// A narrow row leaves out the size of the files, and then the words of the small buttons.
fn list_row(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let count = s.files.len();
    let text = if count == 0 { "No files yet".into() } else { format!("{count} file{}, {}", if count == 1 { "" } else { "s" }, file_size(s.sizes.iter().sum())) };
    // A button without files to work on is pale and does nothing.
    let on = |hit: Hit| if count == 0 { Hit::Modal } else { hit };
    let wide = c.measure(&text, Regular, 12.5) + 2.0;
    let mut right = r.x + r.w;
    let mut left = r.x;
    if s.running.is_none() {
        // The options are at the side of the large preview.
        let name = "Preview and options";
        right -= list_width(c, name);
        list_button(c, hits, right, r.y, glyph::EXPAND, name, on(Hit::Options));
        right -= 6.0;
        let mut names = ["Clear list", "Upload"];
        if list_width(c, names[0]) + list_width(c, names[1]) + 12.0 > right - left {
            names = ["", ""];
        }
        left += list_button(c, hits, left, r.y, glyph::DELETE, names[0], on(Hit::ClearFiles)) + 12.0;
        right -= list_width(c, names[1]);
        list_button(c, hits, right, r.y, glyph::UPLOAD, names[1], Hit::AddFiles);
        right -= 14.0;
    }
    if right - left >= wide {
        c.text(&text, rect(right - wide, r.y, wide, r.h), Regular, 12.5, Left, c.t.ink(DIM));
    }
}

/// The sign on the wide button.
fn go_sign(s: &State, hit: Hit) -> Option<char> {
    match hit {
        Hit::Start if s.large => Some(glyph::EXPORT),
        Hit::Start => Some(glyph::FORWARD),
        Hit::Reveal => Some(glyph::FOLDER),
        Hit::AddFiles => Some(glyph::UPLOAD),
        _ => None,
    }
}

/// The wide button. `part` is how much of the work is done.
fn go_button(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, text: &str, hit: Hit, part: Option<f32>) {
    let hover = hits.add(r, hit);
    let warm = c.ease_on("go", hover);
    let size = if r.h < 36.0 { 13.0 } else { 14.0 };
    let accent = c.t.accent.alpha(1.0);
    if hit == Hit::Modal {
        c.fill(r, round(r), accent.alpha(0.20));
        return c.text(text, r, Medium, size, Center, c.t.ink(FAINT + 0.1));
    }
    if let Some(part) = part {
        let part = c.ease("done part", part);
        c.fill(r, round(r), accent.alpha(0.24));
        c.clip(rect(r.x, r.y, r.w * part, r.h));
        c.fill(r, round(r), accent);
        c.unclip();
        // The name of the color under the text changes along the way, so the text has a plain ink.
        let ink = if part > 0.5 { accent.contrast() } else { c.t.ink(TEXT) };
        return c.text(if hover { "Cancel" } else { text }, r, Medium, size, Center, ink);
    }
    color_button(c, r, go_sign(s, hit), text, size, accent.mix(WHITE, 0.16 * warm), accent.contrast());
}

/// What the button says, and what it does.
fn order(s: &State) -> (String, Hit) {
    let n = s.files.len();
    let files = format!("{n} file{}", if n == 1 { "" } else { "s" });
    if n == 0 {
        // The button shows what comes, and works as soon as there is a file.
        let text = match s.tool {
            Tool::Convert => s.target.map_or("Convert".into(), |t| format!("Convert to {}", t.name)),
            Tool::Compress => "Compress".into(),
            Tool::Gif => "Make the GIF".into(),
            Tool::Photo => "Save the picture".into(),
            Tool::Pdf => "Make the PDF".into(),
            Tool::Video => "Make the video".into(),
            Tool::Audio => "Make the sound".into(),
            _ => "Make the picture".into(),
        };
        return (text, Hit::Modal);
    }
    match (s.tool, s.target) {
        (Tool::Gif | Tool::Ascii | Tool::Photo, _) => (s.studio_verb(), Hit::Start),
        (Tool::Compress, _) => (format!("Compress {files}"), Hit::Start),
        (_, None) => ("Choose the new format".into(), Hit::Target),
        (Tool::Pdf | Tool::Video | Tool::Audio, Some(to)) if s.can_start() => match n {
            1 => (format!("Make the {}", to.name), Hit::Start),
            _ => (format!("Make one {} from {files}", to.name), Hit::Start),
        },
        (Tool::Pdf | Tool::Video | Tool::Audio, _) => ("Upload another file".into(), Hit::AddFiles),
        (_, Some(to)) => (format!("Convert {files} to {}", to.name), Hit::Start),
    }
}

/// The text, the click and the progress of the button at this moment.
fn now(s: &State) -> (String, Hit, Option<f32>) {
    match &s.status {
        Status::Working { done, total, progress } => {
            let percent = (progress * 100.0) as u32;
            let text = if *total > 1 { format!("File {} of {total}, {percent}%", done + 1) } else { format!("{percent}%") };
            (text, Hit::Stop, Some(*progress))
        }
        Status::Done(_) if !s.results.is_empty() => ("Show in folder".into(), Hit::Reveal, None),
        _ => {
            let (text, hit) = order(s);
            (text, hit, None)
        }
    }
}

/// The height that the button needs below the options of an editor, with what happened above it.
pub fn export_height(s: &State) -> f32 {
    match s.status {
        Status::Done(_) if s.took.is_some() => 106.0,
        Status::Done(_) | Status::Failed(_) => 88.0,
        _ => 66.0,
    }
}

/// The button that makes the file, below the options of an editor.
pub fn export(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    c.fill(rect(r.x + 1.0, r.y, r.w - 1.0, 1.0), 0.0, c.t.ink(0.10));
    let (text, color) = match &s.status {
        Status::Done(text) => (text.clone(), GREEN),
        Status::Failed(text) => (text.clone(), WARM),
        _ => (String::new(), GREEN),
    };
    c.text(&text, rect(r.x + 14.0, r.y + 8.0, r.w - 28.0, 20.0), Regular, 12.0, Center, c.t.status(color));
    if let Some(time) = time(s) {
        c.text(&time, rect(r.x + 14.0, r.y + 26.0, r.w - 28.0, 20.0), Regular, 12.0, Center, c.t.ink(DIM));
    }
    let (mut text, hit, part) = now(s);
    let mut go = rect(r.x + 14.0, r.y + r.h - 54.0, r.w - 28.0, 42.0);
    if hit == Hit::Reveal && !s.merge() {
        // The next files. An editor may still hold work, so it has no such button.
        let r = rect(go.x, go.y, 92.0, go.h);
        let hover = hits.add(r, Hit::New);
        c.fill(r, round(r), c.t.ink(if hover { 0.16 } else { 0.08 }));
        c.text("Start over", r, Medium, 13.0, Center, c.t.ink(TEXT));
        (go.x, go.w) = (go.x + 98.0, go.w - 98.0);
    }
    if hit == Hit::AddFiles && !s.files.is_empty() {
        // One file as it is would only become a copy.
        c.fill(go, round(go), c.t.ink(0.06));
        return c.text("Nothing has changed yet", go, Medium, 13.0, Center, c.t.ink(DIM));
    }
    if s.studio() && hit == Hit::Start {
        text = s.studio_export();
    } else if let Some(to) = s.target.filter(|_| hit == Hit::Start) {
        text = format!("Export as {}", to.name);
    }
    go_button(c, s, hits, go, &text, hit, part);
}

/// The same button at the top, for an editor without its options.
pub fn small_export(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let (text, hit, part) = now(s);
    let text = match hit {
        Hit::Start => "Export",
        Hit::Reveal => "Show file",
        Hit::AddFiles => "Upload",
        _ => &text,
    };
    go_button(c, s, hits, r, text, hit, part);
}

/// Writes what happens or happened. The second text needs room for all of it.
/// After a job it is the time, which always shows. A long result gets shorter for it.
fn say(c: &mut Canvas, words: Words, r: Rect, done: bool) {
    let (Some((first, color)), second) = words else { return };
    let color = color.map_or(c.t.ink(TEXT), |k| c.t.status(k));
    let mut x = r.x;
    if done {
        let shown = c.ease_on("done", true);
        c.circle(x + 9.0, r.y + r.h / 2.0, 9.0 * shown, color.alpha(0.22));
        c.icon(glyph::CHECK, rect(x, r.y, 18.0, r.h), 9.5, color);
        x += 26.0;
    }
    let mut wide = c.measure(&first, Medium, 12.5) + 2.0;
    if let Some(time) = second.as_ref().filter(|_| done) {
        let own = c.measure(time, Medium, 12.5) + 2.0;
        wide = wide.min(r.x + r.w - x - 10.0 - own).max(0.0);
        c.text(&first, rect(x, r.y, wide, r.h), Medium, 12.5, Left, color);
        return c.text(time, rect(x + wide + 10.0, r.y, own, r.h), Medium, 12.5, Left, c.t.ink(DIM));
    }
    c.text(&first, rect(x, r.y, r.x + r.w - x, r.h), Medium, 12.5, Left, color);
    if let Some(second) = second {
        x += wide + 10.0;
        if x + c.measure(&second, Regular, 12.0) <= r.x + r.w {
            c.text(&second, rect(x, r.y, r.x + r.w - x, r.h), Regular, 12.0, Left, c.t.ink(DIM));
        }
    }
}

/// How long the finished job took.
fn time(s: &State) -> Option<String> {
    let took = s.took.filter(|_| matches!(s.status, Status::Done(_)))?;
    Some(format!("Done in {}", duration(took)))
}

type Words = (Option<(String, Option<Color>)>, Option<String>);

/// The size that the new files will have, and what changes.
pub fn expected(s: &State) -> Option<(String, Option<String>)> {
    let Expected::About(after) = s.expected else { return None };
    let before: u64 = s.sizes.iter().sum();
    let change = if after * 100 < before * 99 {
        Some(format!("{} smaller than now", less(before, after)))
    } else if after * 100 > before * 101 {
        Some(format!("{} now", file_size(before)))
    } else {
        None
    };
    (!s.merge() && after > 0).then(|| (s.about(after), change))
}

/// The text next to the button: a problem, a result, what the mouse is on, or what to expect.
fn words(s: &State, hits: &Hits) -> Words {
    let say = |text: String| (Some((text, None)), None);
    match &s.status {
        Status::Failed(text) => return (Some((text.clone(), Some(WARM))), None),
        Status::Done(text) => return (Some((text.clone(), Some(GREEN))), time(s)),
        Status::Working { .. } => return say(match s.tool {
            Tool::Compress => "Compressing".into(),
            Tool::Pdf => "Making the PDF".into(),
            Tool::Gif | Tool::Ascii => "Drawing the pictures".into(),
            Tool::Photo => "Saving the pictures".into(),
            Tool::Video => "Making the video".into(),
            Tool::Audio => "Making the sound".into(),
            _ => "Converting".into(),
        }),
        Status::Idle => {}
    }
    if let Hit::Folder(i) = hits.hover {
        return say(match i {
            0 => "New files go next to the originals, which stay as they are".into(),
            _ => s.settings.folders.get(i - 1).map(|f| f.display().to_string()).unwrap_or_default(),
        });
    }
    match s.expected {
        Expected::About(_) if let Some((size, change)) = expected(s) => (Some((size, None)), change),
        Expected::Working if !s.merge() => say("Estimating the size...".into()),
        _ if s.merge() && s.files.len() > 1 => say("Drag the files to change their order".into()),
        _ => (None, None),
    }
}

/// The place of the files while there are none: the drawing of the tool, what it can do, and the button that takes files.
pub fn start(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    let Rect { x, y, w, h } = r;
    let compare = s.compare();
    // In Compare, a click takes two files. The buttons for one side come on top.
    let over = hits.add(r, Hit::AddFiles) || compare && matches!(hits.hover, Hit::Side(_));
    let open = c.ease_on(("start", s.tool), over);
    let accent = c.t.accent.alpha(1.0);
    c.shade(r, c.t.radius, accent.alpha(0.07 + 0.05 * open), accent.alpha(0.02 + 0.03 * open));
    c.dashes(r, c.t.radius, c.t.ink(0.20).blend(accent, open));

    // A low window leaves out the drawing, and then the examples.
    let (text_h, button_h, extra_h) = (78.0, 44.0 + 18.0, if matches!(s.tool, Tool::Convert | Tool::Compress) { 74.0 } else { 0.0 });
    let mut room = h - 28.0 - text_h - button_h;
    let extra = extra_h > 0.0 && room >= extra_h;
    if extra {
        room -= extra_h;
    }
    let drawing = room >= art::HERO + 34.0;
    let total = text_h + button_h + if extra { extra_h } else { 0.0 } + if drawing { art::HERO + 30.0 } else { 0.0 };
    let mut at = y + (h - total) / 2.0;
    let mid = x + w / 2.0;
    if drawing {
        let light = 0.16 + 0.08 * open;
        c.glow(mid, at + art::HERO / 2.0, 240.0, 120.0, accent.alpha(light));
        art::hero(c, s, mid, at + art::HERO / 2.0, open);
        at += art::HERO + 30.0;
    }
    let to = s.target.filter(|_| s.tool == Tool::Convert);
    let (title, about) = match s.tool {
        Tool::Convert => match to {
            Some(to) => (format!("Drop files to make them {}", to.name), "The new files go next to the original ones"),
            None => ("Drop files to convert them".into(), "Pictures, videos, sounds, documents, data and archives"),
        },
        Tool::Compress => ("Drop files to make them smaller".into(), "Pictures, videos, sounds and PDFs. They keep their format"),
        Tool::Gif => ("Drop videos or pictures to make GIFs".into(), "With 69 effects, 8 filters, clear backgrounds and a live preview"),
        Tool::Ascii => ("Drop files to draw them with letters".into(), "Letters, dots, tiles or particles, with 20 presets and a live preview"),
        Tool::Photo => ("Drop pictures to edit them".into(), "Crop, turn, change light and colors, and put on a filter. The original stays as it is"),
        Tool::Pdf => ("Drop files to make one PDF".into(), "PDFs, pictures and documents. Then put them in order, draw and write on the pages"),
        Tool::Video => ("Drop videos to edit them".into(), "Cut, join and change them in a timeline, with transitions, effects and sound"),
        Tool::Audio => ("Drop sounds to edit them".into(), "Cut and join them in a timeline, change their tone and voice, and put on effects"),
        Tool::Compare => ("Drop two files to compare them".into(), "Pictures, videos, PDFs or sounds, next to each other"),
    };
    let size = if w < 480.0 { 19.0 } else { 25.0 };
    c.text(&title, rect(x + 8.0, at, w - 16.0, 36.0), Medium, size, Center, c.t.ink(TEXT));
    c.text(about, rect(x + 12.0, at + 38.0, w - 24.0, 22.0), Regular, 13.0, Center, c.t.ink(DIM));
    at += text_h;
    let press = |c: &mut Canvas, r: Rect, text: &str, warm: f32| {
        color_button(c, r, Some(glyph::UPLOAD), text, 14.0, accent.mix(WHITE, 0.16 * warm), accent.contrast());
    };
    if compare {
        let each = ((w - 60.0) / 2.0).min(170.0);
        for i in 0..2 {
            let r = rect(mid + if i == 0 { -each - 8.0 } else { 8.0 }, at, each, 44.0);
            let hover = hits.add(r, Hit::Side(i));
            let warm = c.ease_on(("side", i), hover);
            press(c, r, ["Left file", "Right file"][i], warm);
        }
        return;
    }
    press(c, rect(mid - 85.0, at, 170.0, 44.0), "Upload files", open);
    at += button_h;
    if extra {
        examples(c, s, hits, rect(x + 20.0, at, w - 40.0, extra_h));
    }
}

/// Places pieces next to each other in the middle. The ones without room stay away.
fn middle(widths: &[f32], gap: f32, r: Rect) -> Vec<f32> {
    let mut n = widths.len();
    let used = |n: usize| widths[..n].iter().sum::<f32>() + gap * n.saturating_sub(1) as f32;
    while n > 0 && used(n) > r.w {
        n -= 1;
    }
    let mut x = r.x + (r.w - used(n)) / 2.0;
    widths[..n].iter().map(|w| { let at = x; x += w + gap; at }).collect()
}

/// The formats, the limits or the kinds of files that people need most.
fn examples(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    let label = |c: &mut Canvas, text: &str| c.text(text, rect(r.x, r.y + 4.0, r.w, 20.0), Regular, 12.0, Center, c.t.ink(FAINT + 0.05));
    let y = r.y + 32.0;
    let mut chips: Vec<(String, bool, Color, Hit)> = vec![];
    let accent = c.t.accent.alpha(1.0);
    match s.tool {
        Tool::Convert => {
            label(c, "Choose the new format now or later");
            let usual = ["jpg", "png", "webp", "pdf", "mp4", "mp3"];
            let now = s.target;
            chips.extend(usual.iter().filter_map(|id| by_name(id)).map(|f| (f.name.to_string(), now == Some(f), art::category_color(f.cat), Hit::Format(f.id))));
            let other = now.filter(|f| !usual.contains(&f.id));
            chips.push((other.map_or("More...".into(), |f| f.name.into()), other.is_some(), other.map_or(accent, |f| art::category_color(f.cat)), Hit::Target));
        }
        Tool::Compress => {
            label(c, "How small?");
            let by_size = s.by_size();
            for (name, goal) in [("Good quality", 0), ("Under 20 MB, for email", 20_000), ("Under 10 MB, for Discord", 10_000)] {
                chips.push((name.into(), if goal == 0 { !by_size } else { by_size && s.wish == goal }, accent, Hit::Wish(goal)));
            }
        }
        _ => {}
    }
    let widths: Vec<f32> = chips.iter().map(|k| c.measure(&k.0, Medium, 12.5) + 26.0).collect();
    for ((x, w), (name, on, color, hit)) in middle(&widths, 8.0, r).into_iter().zip(&widths).zip(chips) {
        let r = rect(x, y, *w, 32.0);
        let hover = hits.add(r, hit);
        let warm = c.ease_on(("chip", hit), hover);
        c.fill(r, 16.0, if on { color.alpha(0.9) } else { c.t.ink(0.07).blend(color.alpha(0.34), warm) });
        c.text(&name, r, Medium, 12.5, Center, if on { color.contrast() } else { c.t.ink(DIM + 0.3 * warm + 0.05) });
        if hit == Hit::Target {
            s.anchors.1 = r;
        }
    }
}
