//! The options of Bulk edit in the details panel: one tab for each kind of change.

use super::gfx::{Align::*, Canvas, Font::*, Rect, rect};
use super::merge::{Row, field, row};
use super::panel;
use super::state::{Hit, Knob, Mark, State};
use super::view::*;
use crate::engine::bulk;
use crate::engine::media;
use crate::formats::{Family, detect};
use crate::settings::{Flag, Num, Paint, Settings, Text};
use std::path::{Path, PathBuf};

const TABS: [&str; 5] = ["Crop", "Size", "Mark", "Names", "Save"];
/// The colors that the letters of a watermark can have at once.
const MARK_COLORS: &[u32] = &[0xFFFFFF, 0x000000, 0xEF4444];
/// The parts of a name that Morphite fills in.
const TOKENS: [(&str, &str); 3] = [("Name", "{name}"), ("Number", "{number}"), ("Date", "{date}")];

pub const NUMS: [Num; 18] = [
    Num::BulkTurn,
    Num::BulkMirror,
    Num::BulkShape,
    Num::BulkKeep,
    Num::BulkTrim,
    Num::BulkSizeBy,
    Num::BulkSize,
    Num::BulkPercent,
    Num::BulkMark,
    Num::BulkSpot,
    Num::BulkMarkSize,
    Num::BulkMarkAlpha,
    Num::BulkMarkEdge,
    Num::BulkMarkAngle,
    Num::BulkFormat,
    Num::BulkQuality,
    Num::BulkFirst,
    Num::BulkCase,
];
pub const FLAGS: [Flag; 3] = [Flag::BulkGrow, Flag::BulkTile, Flag::BulkRename];
pub const TEXTS: [Text; 5] = [Text::Mark, Text::Logo, Text::Name, Text::Find, Text::Replace];

/// The names of the files as they will be, and what they were made from.
pub type Named = (Settings, Vec<PathBuf>, Vec<(String, String)>);

/// True if the tab changes something.
fn used(s: &Settings, tab: usize) -> bool {
    let any = |nums: &[Num]| nums.iter().any(|n| s.num(*n) > 0);
    match tab {
        3 => bulk::changes_names(s),
        _ if s.on(Flag::BulkRename) => false,
        0 => any(&[Num::BulkTurn, Num::BulkMirror, Num::BulkShape, Num::BulkTrim]),
        1 => any(&[Num::BulkSizeBy]),
        2 => bulk::marks(s),
        _ => any(&[Num::BulkFormat]) || s.on(Flag::Strip),
    }
}

/// The changes in a few words, in the order in which they happen.
pub fn words(s: &Settings) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    if !s.on(Flag::BulkRename) {
        if s.num(Num::BulkTurn) > 0 {
            all.push(format!("turned {}\u{B0}", s.num(Num::BulkTurn) * 90));
        }
        if s.num(Num::BulkMirror) > 0 {
            all.push("mirrored".into());
        }
        if let Some(shape) = media::SHAPES.iter().find(|m| m.0 == s.num(Num::BulkShape)) {
            all.push(format!("cropped to {}", shape.1));
        } else if s.num(Num::BulkTrim) > 0 {
            all.push("cropped".into());
        }
        let size = s.num(Num::BulkSize);
        match s.num(Num::BulkSizeBy) {
            1 => all.push(format!("{size} px")),
            2 => all.push(format!("{size} px wide")),
            3 => all.push(format!("{size} px high")),
            4 => all.push(format!("{}% size", s.num(Num::BulkPercent))),
            _ => {}
        }
        if bulk::marks(s) {
            all.push("watermark".into());
        }
        if s.num(Num::BulkFormat) > 0 {
            all.push(format!("to {}", FORMATS[s.num(Num::BulkFormat) as usize]));
        }
        if s.on(Flag::Strip) {
            all.push("no metadata".into());
        }
    }
    if bulk::changes_names(s) {
        all.push("new names".into());
    }
    all
}

const FORMATS: [&str; 5] = ["Same", "JPG", "PNG", "WebP", "AVIF"];

impl State {
    /// Makes the new names again after a change.
    pub fn name_files(&mut self) {
        // Only what the names depend on, so that a slider of the watermark does not look at every file again.
        let mut set = Settings::default();
        set.out_dir = self.out_dir().clone();
        [Text::Name, Text::Find, Text::Replace].iter().for_each(|t| set.set_text(*t, self.settings.text(*t).into()));
        [Num::BulkFirst, Num::BulkCase, Num::BulkFormat].iter().for_each(|n| set.set_num(*n, self.settings.num(*n)));
        set.set_flag(Flag::BulkRename, self.settings.on(Flag::BulkRename));
        set.set_num(Num::BulkTurn, bulk::changes_picture(&self.settings) as i32);
        if !self.named.as_ref().is_some_and(|n| n.0 == set && n.1 == self.files) {
            let names = bulk::names(&self.files, &set);
            self.named = Some((set, self.files.clone(), names));
        }
    }

    /// The new name of a file, if it gets another one.
    pub fn new_name(&self, i: usize) -> Option<&str> {
        // After the work the files have their names.
        if !self.bulk() || self.last.is_some() || !bulk::changes_names(&self.settings) {
            return None;
        }
        let name = &self.named.as_ref().filter(|n| n.1 == self.files)?.2.get(i)?.1;
        (Some(name.as_str()) != self.files.get(i)?.file_name()?.to_str()).then_some(name)
    }

    /// True if an option of Bulk edit has another value than at first.
    pub fn bulk_changed(&self) -> bool {
        let (set, first) = (&self.settings, Settings::default());
        NUMS.iter().any(|n| set.num(*n) != first.num(*n))
            || FLAGS.iter().any(|f| set.on(*f) != first.on(*f))
            || TEXTS.iter().any(|t| !set.text(*t).is_empty())
            || set.paint(Paint::Mark) != first.paint(Paint::Mark)
    }

    pub fn reset_bulk(&mut self) {
        let first = Settings::default();
        NUMS.iter().for_each(|n| self.settings.set_num(*n, first.num(*n)));
        FLAGS.iter().for_each(|f| self.settings.set_flag(*f, first.on(*f)));
        TEXTS.iter().for_each(|t| self.settings.set_text(*t, String::new()));
        self.settings.set_paint(Paint::Mark, first.paint(Paint::Mark));
    }

    /// Adds a part to the pattern of the names.
    pub fn add_token(&mut self, token: &str) {
        let old = self.settings.text(Text::Name).to_string();
        // Without a pattern the files keep their names, so the other parts go behind them.
        let old = if old.is_empty() && token != "{name}" { "{name}".into() } else { old };
        let space = if old.is_empty() || old.ends_with([' ', '-', '_']) { "" } else { " " };
        self.settings.set_text(Text::Name, format!("{old}{space}{token}"));
    }

    /// Follows files to their new names. The pictures and the facts stay.
    pub fn follow(&mut self, moved: &[(PathBuf, PathBuf)]) {
        let new = |p: &Path| moved.iter().find(|m| m.0 == p).map(|m| m.1.clone());
        let mut facts = std::mem::take(&mut self.facts);
        let mut thumbs = std::mem::take(&mut self.thumbs);
        for (old, to) in moved {
            // Two files can swap their names, so nothing goes into the maps that are read.
            facts.remove(old).into_iter().for_each(|f| _ = self.facts.insert(to.clone(), f));
            thumbs.remove(old).into_iter().for_each(|t| _ = self.thumbs.insert(to.clone(), t));
        }
        self.facts.extend(facts);
        self.thumbs.extend(thumbs);
        for file in &mut self.files {
            if let Some(to) = new(file) {
                *file = to;
            }
        }
        if let Some(b) = &mut self.before
            && let Some(to) = new(&b.0)
        {
            b.0 = to;
        }
    }
}

/// The right part of the bar: what will happen, and the way to the options if they are hidden.
pub fn summary(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let mut end = r.x + r.w;
    if !s.settings.on(Flag::Panel) {
        end -= button(c, hits, end, r.y + 2.0, "Options", Hit::Toggle(Flag::Panel)) + 10.0;
    }
    let words = words(&s.settings);
    let r = rect(r.x, r.y, (end - r.x).max(0.0), r.h);
    if words.is_empty() {
        return c.text("Choose the changes in the details", r, Regular, 13.0, Right, c.t.ink(FAINT));
    }
    let text = words.join(", ");
    let text = if c.measure(&text, Regular, 13.0) < r.w { text } else { format!("{} changes", words.len()) };
    c.text(&text, r, Regular, 13.0, Right, c.t.ink(DIM + 0.15));
}

/// Draws the tabs and the options of the open one. Returns the end.
pub fn options(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32, meta: impl Fn(&mut Canvas, &mut Hits, f32) -> f32) -> f32 {
    let set = &s.settings;
    c.fill(rect(x - 15.0, y, w + 31.0, 1.0), 0.0, c.t.ink(0.08));
    let sizes = TABS.map(|t| c.measure(t, Medium, 13.0));
    let pad = ((w + 12.0 - sizes.iter().sum::<f32>()) / TABS.len() as f32).clamp(6.0, 26.0);
    let mut at = x - 6.0;
    for (i, name) in TABS.into_iter().enumerate() {
        let on = i == s.bulk_tab;
        let b = rect(at, y, sizes[i] + pad, 40.0);
        let hover = hits.add(b, Hit::BulkTab(i));
        let ink = if on { c.t.accent.mix(c.t.ink, 0.12).alpha(1.0) } else { c.t.ink(if hover { TEXT } else { DIM + 0.1 }) };
        c.text(name, b, Medium, 13.0, Center, ink);
        if used(set, i) {
            // A dot marks the tabs that change something.
            c.circle(b.x + b.w - pad / 2.0 + 3.0, b.y + 12.0, 2.2, c.t.accent.alpha(1.0));
        }
        if on {
            c.fill(rect(b.x + pad / 2.0, b.y + 37.5, sizes[i], 2.0), 1.0, c.t.accent.alpha(1.0));
        }
        at += b.w;
    }
    c.fill(rect(x - 15.0, y + 39.5, w + 31.0, 1.0), 0.0, c.t.ink(0.08));
    y += 54.0;
    if set.on(Flag::BulkRename) && s.bulk_tab != 3 {
        y = note(c, "The original files get new names, and nothing else changes. Make copies to use these options too.", x, y, w);
        let end = x + c.measure("Make copies", Regular, 12.5) + 26.0;
        button(c, hits, end, y, "Make copies", Hit::Toggle(Flag::BulkRename));
        return y + 46.0;
    }
    let num = |n| set.num(n);
    let one = |c: &mut Canvas, hits: &mut Hits, y: f32, r: Row| row(c, s, hits, x, y, w, r);
    match s.bulk_tab {
        0 => {
            y = one(c, hits, y, Row::Shape("Crop to", Num::BulkShape));
            if num(Num::BulkShape) > 0 {
                y = nine(c, hits, x, y, w, "Keep", Num::BulkKeep, num(Num::BulkKeep), num(Num::BulkShape));
            }
            y = one(c, hits, y, Row::Slide("Cut from each edge", Num::BulkTrim));
            y = one(c, hits, y, Row::Pick("Turn", Num::BulkTurn, &["Off", "90\u{B0}", "180\u{B0}", "270\u{B0}"]));
            y = one(c, hits, y, Row::Pick("Mirror", Num::BulkMirror, &["Off", "Sideways", "Upside down"]));
        }
        1 => {
            y = one(c, hits, y, Row::Pick("Set the size by", Num::BulkSizeBy, &["Off", "Longest side", "Width", "Height", "Percent"]));
            match num(Num::BulkSizeBy) {
                0 => {}
                4 => y = one(c, hits, y, Row::Slide("Percent", Num::BulkPercent)),
                _ => {
                    y = one(c, hits, y, Row::Slide("Pixels", Num::BulkSize));
                    y = one(c, hits, y, Row::Switch("Enlarge smaller files", Flag::BulkGrow));
                }
            }
        }
        2 => {
            y = one(c, hits, y, Row::Pick("Watermark", Num::BulkMark, &["Off", "Text", "Picture"]));
            let kind = num(Num::BulkMark);
            if kind == 1 {
                field(c, s, hits, rect(x, y, w, 32.0), set.text(Text::Mark), "Your text", Knob::Text(Text::Mark));
                y = one(c, hits, y + 44.0, Row::Color("Color", Paint::Mark, MARK_COLORS));
            } else if kind == 2 {
                let logo = set.text(Text::Logo);
                let name = Path::new(logo).file_name().map_or("Choose a picture".into(), |n| n.to_string_lossy());
                let r = rect(x, y, w, 32.0);
                let hover = hits.add(r, Hit::PickLogo);
                c.fill(r, small_radius(c), c.t.ink(if hover { 0.13 } else { 0.07 }));
                c.text(&name, r.inset(10.0, 0.0), Regular, 12.5, Center, c.t.ink(TEXT));
                y += 44.0;
            }
            if kind > 0 {
                if !set.on(Flag::BulkTile) {
                    y = nine(c, hits, x, y, w, "Place", Num::BulkSpot, num(Num::BulkSpot), 0);
                }
                y = one(c, hits, y, Row::Slide("Width", Num::BulkMarkSize));
                y = one(c, hits, y, Row::Slide("Opacity", Num::BulkMarkAlpha));
                y = one(c, hits, y, Row::Slide("Angle", Num::BulkMarkAngle));
                y = one(c, hits, y, Row::Switch("Repeat over the picture", Flag::BulkTile));
                y = one(c, hits, y, Row::Slide(if set.on(Flag::BulkTile) { "Space between" } else { "Space to the edge" }, Num::BulkMarkEdge));
            }
        }
        3 => y = names(c, s, hits, x, y, w),
        _ => {
            y = one(c, hits, y, Row::Pick("Format of pictures", Num::BulkFormat, &FORMATS));
            y = one(c, hits, y, Row::Slide("Quality", Num::BulkQuality));
            y = note(c, "PNG keeps every pixel at any quality. Videos keep their format.", x, y, w);
            y = meta(c, hits, y);
        }
    }
    y + 2.0
}

fn label(c: &mut Canvas, text: &str, x: f32, y: f32, w: f32) {
    c.text(text, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
}

/// A name with its value at the right. Returns the end.
fn fact(c: &mut Canvas, x: f32, y: f32, w: f32, name: &str, value: &str) -> f32 {
    label(c, name, x, y, w);
    c.text(value, rect(x + 70.0, y, w - 70.0, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
    y + 24.0
}

fn note(c: &mut Canvas, text: &str, x: f32, y: f32, w: f32) -> f32 {
    let h = c.paragraph_height(text, w, 12.0);
    c.paragraph(text, rect(x, y, w, h + 4.0), 12.0, c.t.ink(FAINT + 0.08));
    y + h + 14.0
}

/// The size of the selected file now and later.
pub fn sizes_of(s: &State) -> Option<((u32, u32), (u32, u32))> {
    let file = s.files.get(s.selected)?;
    let from = s.current_facts()?.size;
    let to = detect(file).and_then(|f| bulk::target(f, &s.settings))?;
    if from.0 == 0 {
        return None;
    }
    if s.settings.on(Flag::BulkRename) || !bulk::changes_picture(&s.settings) {
        return Some((from, from));
    }
    let new = bulk::new_size(from, &s.settings);
    let even = |v: u32| if to.family == Family::Video { (v / 2 * 2).max(2) } else { v };
    Some((from, (even(new.0), even(new.1))))
}

const PLACES: [&str; 9] = ["Top left", "Top", "Top right", "Left", "Middle", "Right", "Bottom left", "Bottom", "Bottom right"];

/// A drawing of a picture with nine places. With a shape, it shows the part that a crop keeps. Returns the end.
#[allow(clippy::too_many_arguments)]
fn nine(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, name: &str, num: Num, now: i32, shape: i32) -> f32 {
    label(c, name, x, y, w);
    c.text(PLACES[now.clamp(0, 8) as usize], rect(x + 60.0, y, w - 60.0, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
    let page = rect(x + 1.0, y + 28.0, w - 2.0, 96.0);
    c.fill(page, 4.0, c.t.ink(0.05));
    c.stroke(page, 4.0, c.t.ink(0.2));
    if let Some(ratio) = media::shape_ratio(shape) {
        // As large as it can be inside the drawing.
        let ratio = ratio as f32;
        let (iw, ih) = if page.w > page.h * ratio { (page.h * ratio, page.h) } else { (page.w, page.w / ratio) };
        let part = rect(page.x + (page.w - iw) * (now % 3) as f32 / 2.0, page.y + (page.h - ih) * (now / 3) as f32 / 2.0, iw, ih);
        c.fill(part, 4.0, c.t.accent.alpha(0.16));
        c.stroke(part, 4.0, c.t.accent.alpha(0.8));
    }
    for value in 0..9 {
        let r = rect(page.x + (value % 3) as f32 * page.w / 3.0, page.y + (value / 3) as f32 * page.h / 3.0, page.w / 3.0, page.h / 3.0);
        let hover = hits.add(r, Hit::Set(num, value));
        // The outer dots stay near the edge, as the thing that they stand for.
        let along = |third: i32, from: f32, room: f32| from + 16.0 + (room - 32.0) * third as f32 / 2.0;
        let (mx, my) = (along(value % 3, page.x, page.w), along(value / 3, page.y, page.h));
        if value == now {
            c.circle(mx, my, 6.0, c.t.accent.alpha(1.0));
        } else {
            c.circle(mx, my, if hover { 5.0 } else { 3.0 }, c.t.ink(if hover { 0.7 } else { 0.34 }));
        }
    }
    y + 138.0
}

/// The tab with the names.
fn names(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32) -> f32 {
    let set = &s.settings;
    label(c, "New name", x, y, w);
    field(c, s, hits, rect(x, y + 26.0, w, 32.0), set.text(Text::Name), "As it is", Knob::Text(Text::Name));
    y += 66.0;
    let step = (w - 12.0) / 3.0;
    for (i, (name, token)) in TOKENS.into_iter().enumerate() {
        let r = rect(x + i as f32 * (step + 6.0), y, step, 28.0);
        let hover = hits.add(r, Hit::Token(token));
        c.fill(r, small_radius(c), c.t.ink(if hover { 0.13 } else { 0.06 }));
        let wide = c.measure(name, Regular, 12.0) + 15.0;
        c.icon(glyph::ADD, rect(r.x + (r.w - wide) / 2.0, r.y, 10.0, r.h), 9.0, c.t.ink(DIM));
        c.text(name, rect(r.x + (r.w - wide) / 2.0 + 15.0, r.y, wide, r.h), Regular, 12.0, Left, c.t.ink(TEXT));
    }
    y += 40.0;
    if set.text(Text::Name).contains("{number}") {
        label(c, "First number", x, y + 1.0, w);
        panel::number(c, hits, s, x + w, y, &set.num(Num::BulkFirst).to_string(), Knob::Num(Num::BulkFirst), false);
        y += 34.0;
    }
    for (name, hint, text) in [("Find", "Text in the name", Text::Find), ("Replace", "Nothing", Text::Replace)] {
        // Without a text to find there is nothing to replace.
        if text == Text::Replace && set.text(Text::Find).is_empty() {
            continue;
        }
        c.text(name, rect(x, y, 62.0, 32.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        field(c, s, hits, rect(x + 62.0, y, w - 62.0, 32.0), set.text(text), hint, Knob::Text(text));
        y += 40.0;
    }
    y = row(c, s, hits, x, y + 2.0, w, Row::Pick("Letters", Num::BulkCase, &["As they are", "small", "LARGE"]));
    y = row(c, s, hits, x, y, w, Row::Switch("Rename the original files", Flag::BulkRename));
    let about = if set.on(Flag::BulkRename) { "The files themselves get the new names. You can undo it." } else { "The original files stay. The new names are for copies." };
    y = note(c, about, x, y, w);
    if !s.renamed.is_empty() {
        let end = x + c.measure("Undo the new names", Regular, 12.5) + 26.0;
        button(c, hits, end, y, "Undo the new names", Hit::UndoRename);
        y += 44.0;
    }
    // The selected file and the ones around it.
    let count = s.files.len();
    let first = s.selected.saturating_sub(2).min(count.saturating_sub(5));
    if (0..count).any(|i| s.new_name(i).is_some()) {
        c.text("Result", rect(x, y, w, 22.0), Medium, 12.5, Left, c.t.ink(TEXT));
        y += 26.0;
        for i in first..count.min(first + 5) {
            let old = s.files[i].file_name().unwrap_or_default().to_string_lossy();
            let ink = c.t.ink(if i == s.selected { TEXT } else { DIM + 0.1 });
            c.text(s.new_name(i).unwrap_or(&old), rect(x, y, w, 19.0), if i == s.selected { Medium } else { Regular }, 12.0, Left, ink);
            y += 19.0;
        }
        if count > 5 {
            c.text(&format!("{count} files in all"), rect(x, y, w, 19.0), Regular, 11.5, Left, c.t.ink(FAINT));
            y += 19.0;
        }
        y += 8.0;
    }
    y
}

/// The facts of the new file. Returns the end.
pub fn result(c: &mut Canvas, s: &State, x: f32, mut y: f32, w: f32) -> f32 {
    let Some(file) = s.files.get(s.selected) else { return y };
    if s.marks.get(s.selected) == Some(&Mark::Failed) {
        return note(c, "This file failed. The status line says why.", x, y, w);
    }
    let made = s.made.get(s.selected).cloned().flatten();
    let old = file.file_name().unwrap_or_default().to_string_lossy();
    let name = match &made {
        Some(made) => made.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        None => s.named.as_ref().filter(|n| n.1 == s.files && bulk::active(&s.settings)).and_then(|n| n.2.get(s.selected)).map_or(old.into_owned(), |n| n.1.clone()),
    };
    y = fact(c, x, y, w, "Name", &name);
    let from = detect(file);
    let to = if s.settings.on(Flag::BulkRename) { from } else { from.and_then(|f| bulk::target(f, &s.settings)).or(from) };
    if let Some(to) = to {
        y = fact(c, x, y, w, "Type", &to.kind());
    }
    if let Some((_, (w1, h1))) = sizes_of(s) {
        y = fact(c, x, y, w, "Resolution", &format!("{w1} x {h1}"));
    }
    match s.new_sizes.get(s.selected) {
        Some(size) if made.is_some() && *size > 0 => fact(c, x, y, w, "Size", &super::state::file_size(*size)),
        _ => y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Tool;

    fn with(files: &[&str]) -> State {
        let mut s = State::new(Settings::default());
        s.tool = Tool::Bulk;
        s.set_files(files.iter().map(|f| f.into()).collect());
        s
    }

    #[test]
    fn it_starts_only_with_something_to_do() {
        let mut s = with(&["C:/x/a.jpg", "C:/x/notes.xyz"]);
        assert_eq!(s.files.len(), 2);
        assert!(!s.can_start() && !s.bulk_changed());
        s.settings.set_num(Num::BulkSizeBy, 2);
        assert!(s.can_start() && s.bulk_changed() && used(&s.settings, 1));
        s.settings.set_flag(Flag::BulkRename, true);
        assert!(!s.can_start());
        s.settings.set_text(Text::Name, "x".into());
        assert!(s.can_start());
        s.reset_options();
        assert!(!s.can_start() && !s.bulk_changed());
        // The other tools still take only what they know.
        s.set_tool(Tool::Convert);
        assert_eq!((s.files.len(), s.left_out.len()), (1, 1));
    }

    #[test]
    fn tokens_go_behind_the_name() {
        let mut s = with(&["C:/x/a.jpg", "C:/x/b.jpg"]);
        s.add_token("{number}");
        assert_eq!(s.settings.text(Text::Name), "{name} {number}");
        s.name_files();
        assert_eq!((s.new_name(0), s.new_name(1)), (Some("a 1.jpg"), Some("b 2.jpg")));
        s.settings.set_text(Text::Name, "trip-".into());
        s.add_token("{number}");
        assert_eq!(s.settings.text(Text::Name), "trip-{number}");
    }

    #[test]
    fn the_list_follows_swapped_names() {
        let mut s = with(&["C:/x/a.jpg", "C:/x/b.jpg"]);
        let [a, b] = ["C:/x/a.jpg", "C:/x/b.jpg"].map(PathBuf::from);
        for (path, seconds) in [(&a, 1.0), (&b, 2.0)] {
            s.facts.insert(path.clone(), crate::engine::preview::Facts { seconds, ..Default::default() });
        }
        s.follow(&[(a.clone(), b.clone()), (b.clone(), a.clone())]);
        assert_eq!(s.files, [b.clone(), a.clone()]);
        assert_eq!((s.facts[&a].seconds, s.facts[&b].seconds), (2.0, 1.0));
    }
}
