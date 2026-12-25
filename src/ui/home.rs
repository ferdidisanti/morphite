//! The middle of the window: the start screen of a tool, or the files with their options and the button that starts.

use super::art;
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::state::{Expected, Hit, Knob, MenuKind, QUALITY_STEPS, State, Status, file_size, less, quality_place};
use super::view::*;
use super::{gallery, panel};
use crate::engine::merge::Kind;
use crate::engine::options::{Control, goal_text, place_of};
use crate::formats::{Cat, by_name};
use crate::settings::{Flag, Num, Tool};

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
    let flag = |tool: Tool| match tool {
        Tool::Convert => None,
        Tool::Compress => Some(Flag::Compress),
        Tool::Merge => Some(Flag::Merge),
        Tool::Compare => Some(Flag::Compare),
    };
    art::TOOLS.into_iter().filter(|t| s.tool == *t || flag(*t).is_none_or(|f| s.settings.on(f))).collect()
}

pub fn center(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    strip(c, s, hits, area);
    if s.files.is_empty() {
        return start(c, s, hits, area);
    }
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
        Tool::Merge => if w >= 520.0 { 1 } else { 2 },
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
        Tool::Merge => {
            let end = sentence(c, s, hits, row, "Merge into");
            super::merge::name_line(c, s, hits, rect(next(end + 20.0).x, next(end).y + 3.0, next(end + 20.0).w, 34.0));
        }
        _ => {
            let end = sentence(c, s, hits, row, "to");
            if s.target.is_none() {
                quick(c, s, hits, next(end + 16.0));
            } else if s.bar_options() {
                aim(c, s, hits, next(end + 24.0));
            }
        }
    }

    // Where the files go and the button. It keeps its place at the bottom.
    let mut names = vec!["Original folder".to_string()];
    names.extend(s.folder_names());
    let tag = if w >= 520.0 { 66.0 } else { 0.0 };
    let (places, chips_h) = place_chips(c, &names, w - 28.0 - tag);
    let narrow = w < 560.0;
    let foot_h = 12.0 + chips_h + 10.0 + if narrow { 74.0 } else { 46.0 } + 12.0;
    let foot = rect(x, c.h - foot_h - 14.0, w, foot_h);

    let top = y + bar.h + 10.0;
    let stage = rect(x, top, w, (foot.y - 10.0 - top).max(100.0));
    c.fill(stage, c.t.radius, c.t.base.mix(c.t.ink, 0.03).alpha(c.t.panel));
    c.stroke(stage, c.t.radius, c.t.ink(0.07));
    gallery::gallery(c, s, hits, rect(x + 8.0, top + 10.0, w - 12.0, stage.h - 10.0 - 46.0));
    let line = top + stage.h - 40.0;
    let count = s.files.len();
    let mut end = x + w - 10.0;
    if s.running.is_none() {
        end -= button(c, hits, end, line, "Clear", Hit::ClearFiles) + 8.0;
        end -= button(c, hits, end, line, "Add files", Hit::AddFiles) + 8.0;
        if let Some(name) = editor_name(s) {
            let name = format!("Open the {name}");
            let wide = c.measure(&name, Medium, 12.5) + 28.0;
            let r = rect(end - wide, line, wide, 30.0);
            let hover = hits.add(r, Hit::Large(true));
            let warm = c.ease_on("open editor", hover);
            c.fill(r, small_radius(c), c.t.accent.alpha(0.24 + 0.16 * warm));
            c.text(&name, r, Medium, 12.5, Center, c.t.ink(TEXT));
            end -= wide + 8.0;
        }
    }
    let text = format!("{count} file{}, {}", if count == 1 { "" } else { "s" }, file_size(s.sizes.iter().sum()));
    if c.measure(&text, Regular, 12.5) < end - x - 16.0 {
        c.text(&text, rect(x + 16.0, line, end - x - 16.0, 30.0), Regular, 12.5, Left, c.t.ink(DIM));
    }

    super::view::panel(c, foot, 0.05);
    if tag > 0.0 {
        c.text("Save to", rect(x + 16.0, foot.y + 12.0, tag, 30.0), Regular, 12.5, Left, c.t.ink(DIM));
    }
    folder_chips(c, s, hits, x + 14.0 + tag, foot.y + 12.0, &names, &places);
    // Next to the first line of folders, if there is room.
    let kept = "Your originals stay as they are";
    let used = places.iter().filter(|p| p.y < 1.0).map(|p| p.x + p.w).fold(0.0, f32::max) + x + 14.0 + tag + 20.0;
    if used + c.measure(kept, Regular, 12.0) < x + w - 16.0 {
        c.text(kept, rect(used, foot.y + 12.0, x + w - 16.0 - used, 30.0), Regular, 12.0, Right, c.t.ink(FAINT + 0.06));
    }
    let line = foot.y + 12.0 + chips_h + 10.0;
    finish_line(c, s, hits, rect(x + 14.0, line, w - 28.0, foot.y + foot.h - 12.0 - line), narrow);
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

/// The quality or the size that the new files aim at, with the bars for it.
fn aim(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let by = if s.compress() { Num::CompressBy } else { Num::ConvertBy };
    let size = s.settings.num(by) == 1;
    let items = [("Quality", !size, Hit::Set(by, 0)), ("Max size", size, Hit::Set(by, 1))];
    segmented(c, hits, r.x, r.y + 5.0, &items);
    let x = r.x + segments_width(c, &items) + 14.0;
    let right = r.x + r.w;
    let hint = rect(x, r.y, right - x, r.h);
    let faint = c.t.ink(FAINT + 0.06);
    let reason = if s.compress() {
        (!size && s.all_lossless()).then(|| "Every pixel stays, so the quality has no effect".to_string())
    } else {
        s.bar_reason(if size { Control::Limit } else { Control::Quality }).filter(|_| !s.convert_open())
    };
    if let Some(reason) = reason {
        return c.text(&reason, hint, Regular, 12.5, Left, faint);
    }
    let (part, steps, text, knob) = if size {
        let stops = s.stops(Control::Goal);
        if stops.is_empty() {
            return c.text("Choose the format first", hint, Regular, 12.5, Left, faint);
        }
        (place_of(&stops, s.goal()), stops.len() as i32 - 1, goal_text(s.goal()), Knob::Option(Control::Goal))
    } else if s.compress() {
        let (value, range) = (s.settings.num(Num::Quality), Num::Quality.range());
        ((value - range.min) as f32 / (range.max - range.min) as f32, range.steps(), value.to_string(), Knob::Num(Num::Quality))
    } else {
        let now = s.value(Control::Quality);
        let now = if now == 0 { 100 } else { now };
        (quality_place(now), QUALITY_STEPS, now.to_string(), Knob::Option(Control::Quality))
    };
    let used = panel::number(c, hits, s, right, r.y + 8.0, &text, knob, false);
    let room = rect(x, r.y, (right - used.max(44.0) - 10.0 - x).max(40.0), r.h);
    art::drawn(c, hits, s, room, art::Look::Rise, part, steps, knob);
}

const CHIP: f32 = 30.0;

/// Places the folders in rows. The last one is the plus button.
fn place_chips(c: &mut Canvas, names: &[String], width: f32) -> (Vec<Rect>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut places = vec![];
    for i in 0..=names.len() {
        let w = if i < names.len() { (c.measure(&names[i], Regular, 12.5) + 44.0).min(200.0) } else { CHIP };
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
            c.fill(r, small_radius(c), c.t.ink(if hover { 0.12 } else { 0.05 }));
            c.icon(glyph::ADD, r, 11.0, c.t.ink(if hover { TEXT } else { DIM }));
            continue;
        };
        let selected = match i {
            0 => s.out_dir().is_none(),
            _ => s.out_dir().as_ref() == s.settings.folders.get(i - 1),
        };
        let hover = hits.add(r, Hit::Folder(i));
        let held = s.folder_drag.as_ref().is_some_and(|d| d.moved && d.index == i);
        c.fill(r, small_radius(c), if selected { c.t.accent.alpha(0.26) } else { c.t.ink(if hover { 0.12 } else { 0.05 }) });
        if held {
            c.stroke(r, small_radius(c), c.t.accent);
        }
        let ink = c.t.ink(if selected || hover { TEXT } else { DIM });
        c.icon(glyph::FOLDER, rect(r.x + 9.0, r.y, 18.0, r.h), 13.0, ink);
        c.text(name, rect(r.x + 33.0, r.y, r.w - 41.0, r.h), Regular, 12.5, Left, ink);
    }
}

/// The wide button. `part` is how much of the work is done.
fn go_button(c: &mut Canvas, hits: &mut Hits, r: Rect, text: &str, hit: Hit, part: Option<f32>) {
    let hover = hits.add(r, hit);
    let warm = c.ease_on("go", hover);
    let radius = small_radius(c) + 2.0;
    let accent = c.t.accent.alpha(1.0);
    if let Some(part) = part {
        let part = c.ease("done part", part);
        c.fill(r, radius, accent.alpha(0.24));
        c.clip(rect(r.x, r.y, r.w * part, r.h));
        c.shade(r, radius, accent.mix(WHITE, 0.10), accent.mix(BLACK, 0.10));
        c.unclip();
        // The name of the color under the text changes along the way, so the text has a plain ink.
        let ink = if part > 0.5 { accent.contrast() } else { c.t.ink(TEXT) };
        return c.text(if hover { "Cancel" } else { text }, r, Medium, 14.0, Center, ink);
    }
    c.shade(r, radius, accent.mix(WHITE, 0.10 + 0.10 * warm), accent.mix(BLACK, 0.12 - 0.10 * warm));
    c.text(text, r, Medium, 14.0, Center, accent.contrast());
}

/// What the button says, and what it does.
fn order(s: &State) -> (String, Hit) {
    let n = s.files.len();
    let files = format!("{n} file{}", if n == 1 { "" } else { "s" });
    match (s.tool, s.target) {
        (Tool::Compress, _) => (format!("Compress {files}"), Hit::Start),
        (_, None) => ("Choose the new format".into(), Hit::Target),
        (Tool::Merge, Some(to)) if s.can_start() => match n {
            1 => (format!("Save as {}", to.name), Hit::Start),
            _ => (format!("Merge {files} into one {}", to.name), Hit::Start),
        },
        (Tool::Merge, _) => ("Add another file".into(), Hit::AddFiles),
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
    if matches!(s.status, Status::Done(_) | Status::Failed(_)) { 88.0 } else { 66.0 }
}

/// The button that makes the file, below the options of an editor.
pub fn export(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    c.fill(rect(r.x + 1.0, r.y, r.w - 1.0, 1.0), 0.0, c.t.ink(0.10));
    let (text, color) = match &s.status {
        Status::Done(text) => (text.as_str(), GREEN),
        Status::Failed(text) => (text.as_str(), WARM),
        _ => ("", GREEN),
    };
    c.text(text, rect(r.x + 14.0, r.y + 8.0, r.w - 28.0, 20.0), Regular, 12.0, Center, c.t.status(color));
    let (mut text, hit, part) = now(s);
    let go = rect(r.x + 14.0, r.y + r.h - 54.0, r.w - 28.0, 42.0);
    if hit == Hit::AddFiles && !s.files.is_empty() {
        // One file as it is would only become a copy.
        c.fill(go, small_radius(c) + 2.0, c.t.ink(0.06));
        return c.text("Nothing has changed yet", go, Medium, 13.0, Center, c.t.ink(DIM));
    }
    if let Some(to) = s.target.filter(|_| hit == Hit::Start) {
        text = format!("Export as {}", to.name);
    }
    go_button(c, hits, go, &text, hit, part);
}

/// The same button at the top, for an editor without its options.
pub fn small_export(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let (text, hit, part) = now(s);
    let text = match hit {
        Hit::Start => "Export",
        Hit::Reveal => "Show file",
        Hit::AddFiles => "Add files",
        _ => &text,
    };
    go_button(c, hits, r, text, hit, part);
}

/// What happens or happened, and the button for the next step.
fn finish_line(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, narrow: bool) {
    let done = matches!(s.status, Status::Done(_));
    let (text, hit, part) = now(s);
    let need = c.measure(&text, Medium, 14.0) + 48.0;
    let mut go = rect(r.x, r.y + r.h - 46.0, r.w, 46.0);
    if !narrow {
        // It keeps its width while the text changes.
        let w = need.max(250.0).min(r.w * 0.6);
        go = rect(r.x + r.w - w, r.y, w, 46.0);
    }
    let mut left = rect(r.x + 4.0, r.y, if narrow { r.w - 8.0 } else { go.x - r.x - 20.0 }, if narrow { 24.0 } else { 46.0 });
    if done {
        // A second button, for the next files.
        let w = 104.0;
        let again = if narrow {
            go.w -= w + 8.0;
            rect(go.x + go.w + 8.0, go.y, w, 46.0)
        } else {
            left.w -= w + 8.0;
            rect(go.x - w - 8.0, go.y, w, 46.0)
        };
        let hover = hits.add(again, Hit::New);
        c.fill(again, small_radius(c) + 2.0, c.t.ink(if hover { 0.16 } else { 0.08 }));
        c.text("Start over", again, Medium, 13.0, Center, c.t.ink(TEXT));
    }
    go_button(c, hits, go, &text, hit, part);

    let (first, second) = words(s, hits);
    let Some((first, color)) = first else { return };
    let color = color.map_or(c.t.ink(TEXT), |k| c.t.status(k));
    if done {
        let shown = c.ease_on("done", true);
        c.circle(left.x + 11.0, left.y + left.h / 2.0, 11.0 * shown, color.alpha(0.22));
        c.icon(glyph::CHECK, rect(left.x, left.y, 22.0, left.h), 11.0, color);
        left = rect(left.x + 32.0, left.y, left.w - 32.0, left.h);
    }
    match second.filter(|_| !narrow) {
        Some(second) => {
            c.text(&first, rect(left.x, left.y + 3.0, left.w, 21.0), Medium, 13.5, Left, color);
            c.text(&second, rect(left.x, left.y + 23.0, left.w, 19.0), Regular, 12.0, Left, c.t.ink(DIM));
        }
        None if narrow || c.measure(&first, Medium, 13.0) <= left.w => c.text(&first, left, Medium, 13.0, Left, color),
        None => {
            let h = c.paragraph_height(&first, left.w, 12.5).min(left.h);
            c.paragraph(&first, rect(left.x, left.y + (left.h - h) / 2.0, left.w, h + 2.0), 12.5, color);
        }
    }
}

type Words = (Option<(String, Option<Color>)>, Option<String>);

/// The text next to the button: a problem, a result, what the mouse is on, or what to expect.
fn words(s: &State, hits: &Hits) -> Words {
    let say = |text: String| (Some((text, None)), None);
    match &s.status {
        Status::Failed(text) => return (Some((text.clone(), Some(WARM))), None),
        Status::Done(text) => return (Some((text.clone(), Some(GREEN))), None),
        Status::Working { .. } => return say(match s.tool {
            Tool::Compress => "Compressing".into(),
            Tool::Merge => "Merging".into(),
            _ => "Converting".into(),
        }),
        Status::Idle => {}
    }
    if let Hit::Folder(i) = hits.hover {
        return say(match i {
            0 => "New files go next to the original files".into(),
            _ => s.settings.folders.get(i - 1).map(|f| f.display().to_string()).unwrap_or_default(),
        });
    }
    let before: u64 = s.sizes.iter().sum();
    match s.expected {
        Expected::About(after) if !s.merge() && after > 0 => {
            let change = if after * 100 < before * 99 {
                Some(format!("{} smaller than now", less(before, after)))
            } else if after * 100 > before * 101 {
                Some(format!("{} now", file_size(before)))
            } else {
                None
            };
            (Some((format!("About {}", file_size(after)), None)), change)
        }
        Expected::Working if !s.merge() => say("Estimating the size...".into()),
        _ if s.merge() && s.files.len() > 1 => say("Drag the files to change their order".into()),
        _ => (None, None),
    }
}

/// The start screen: one large place for files, with the drawing of the tool and what it can do.
fn start(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let w = (area.w - 48.0).min(880.0);
    let h = (c.h - TITLE_HEIGHT - 34.0).min(580.0);
    let x = (area.x + (area.w - w) / 2.0).round();
    let y = (TITLE_HEIGHT + 6.0 + (c.h - TITLE_HEIGHT - 28.0 - h) / 2.0).round();
    let r = rect(x, y, w, h);
    let compare = s.compare();
    let mut over = hits.add(r, if compare { Hit::Side(0) } else { Hit::AddFiles });
    let mut right = false;
    if compare {
        // Each half waits for its own file.
        right = hits.add(rect(x + w / 2.0, y, w / 2.0, h), Hit::Side(1));
        over |= right;
    }
    let open = c.ease_on(("start", s.tool), over);
    let accent = c.t.accent.alpha(1.0);
    c.shade(r, c.t.radius + 4.0, accent.alpha(0.07 + 0.05 * open), accent.alpha(0.02 + 0.03 * open));
    c.dashes(r, c.t.radius + 4.0, c.t.ink(0.24).blend(accent, open));

    let failed = if let Status::Failed(text) = &s.status { Some(text.clone()) } else { None };
    // A low window leaves out the drawing, and then the examples.
    let (text_h, button_h, extra_h) = (78.0, 44.0 + 18.0, if compare { 0.0 } else { 74.0 });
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
        Tool::Merge => ("Drop files to make them one".into(), "Then put them in order, or open the editor to cut, draw and mix"),
        Tool::Compare => ("Drop two files to compare them".into(), "Pictures, videos, PDFs or sounds, next to each other"),
    };
    let size = if w < 480.0 { 19.0 } else { 25.0 };
    c.text(&title, rect(x + 8.0, at, w - 16.0, 36.0), Medium, size, Center, c.t.ink(TEXT));
    let (about, color) = match &failed {
        Some(text) => (text.as_str(), c.t.status(WARM)),
        None => (about, c.t.ink(DIM)),
    };
    c.text(about, rect(x + 12.0, at + 38.0, w - 24.0, 22.0), Regular, 13.0, Center, color);
    at += text_h;
    let press = |c: &mut Canvas, r: Rect, text: &str, warm: f32| {
        c.shade(r, small_radius(c) + 2.0, accent.mix(WHITE, 0.10 + 0.08 * warm), accent.mix(BLACK, 0.12 - 0.08 * warm));
        c.text(text, r, Medium, 14.0, Center, accent.contrast());
    };
    if compare {
        let each = ((w - 60.0) / 2.0).min(170.0);
        for i in 0..2 {
            let warm = c.ease_on(("side", i), over && right == (i == 1));
            let r = rect(mid + if i == 0 { -each - 8.0 } else { 8.0 }, at, each, 44.0);
            press(c, r, ["Left file", "Right file"][i], warm);
        }
        return;
    }
    press(c, rect(mid - 85.0, at, 170.0, 44.0), "Choose files", open);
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
        _ => {
            label(c, "Or open one file in an editor");
            for (name, kind, cat) in [("Edit a PDF", Kind::Pages, Cat::Document), ("Edit a video", Kind::Video, Cat::Video), ("Edit a sound", Kind::Audio, Cat::Audio)] {
                chips.push((name.into(), false, art::category_color(cat), Hit::Editor(kind)));
            }
        }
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

/// The editor that Merge has for these files.
pub fn editor_name(s: &State) -> Option<&'static str> {
    if !s.merge() {
        return None;
    }
    s.merge_kind().map(|k| match k {
        Kind::Pages => "PDF editor",
        Kind::Video => "Video editor",
        Kind::Audio => "Audio editor",
    })
}
