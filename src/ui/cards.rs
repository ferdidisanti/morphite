//! The parts that all panels at the right side share: the tabs, the cards that open and close, the tiles and the buttons.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::state::{Group, Hit, State};
use super::view::*;

/// The height of the tabs.
pub const TABS: f32 = 60.0;
/// The space between a card and the edges of its panel.
pub const EDGE: f32 = 12.0;
/// The height of the title of a card.
const HEAD: f32 = 46.0;
/// The space between the edge of a card and its options.
const PAD: f32 = 14.0;
/// The space between two cards.
const GAP: f32 = 8.0;
/// The height of a button and of a choice.
pub const BUTTON: f32 = 32.0;

/// The tabs with the same width, each with a sign above its name.
pub fn tabs(c: &mut Canvas, hits: &mut Hits, r: Rect, names: &[&str], now: usize, hit: impl Fn(usize) -> Hit) {
    let wide = (r.w - 2.0 * EDGE) / names.len() as f32;
    for (i, name) in names.iter().enumerate() {
        let on = i == now;
        let b = rect(r.x + EDGE + i as f32 * wide, r.y, wide, TABS);
        let hover = hits.add(b, hit(i));
        let (warm, lit) = (c.ease_on((name, "tab warm"), hover), c.ease_on((name, "tab"), on));
        let ink = c.t.ink(DIM + (TEXT - DIM) * warm).blend(c.t.accent.mix(c.t.ink, 0.15).alpha(1.0), lit);
        c.icon(tab_icon(name), rect(b.x, r.y + 9.0, wide, 22.0), 17.0, ink);
        let size = 12.0 * ((wide - 4.0) / c.measure(name, Medium, 12.0)).min(1.0);
        c.text(name, rect(b.x - 4.0, r.y + 32.0, wide + 8.0, 18.0), if on { Medium } else { Regular }, size, Center, ink);
        if lit > 0.02 {
            let long = 24.0 * lit;
            c.fill(rect(b.x + (wide - long) / 2.0, r.y + TABS - 5.0, long, 3.0), 1.5, c.t.accent.alpha(lit));
        }
    }
    c.fill(rect(r.x + 1.0, r.y + TABS - 1.0, r.w - 1.0, 1.0), 0.0, c.t.ink(0.08));
}

fn tab_icon(name: &str) -> char {
    match name {
        "Crop" => '\u{E7A8}',
        "Adjust" | "Tone" => '\u{E9E9}',
        "Filters" => '\u{E790}',
        "Effects" => '\u{E945}',
        "Presets" => glyph::STAR,
        "Style" => '\u{E771}',
        "File" => '\u{E74E}',
        "Video" => '\u{E714}',
        "Picture" => '\u{E8B9}',
        "Audio" | "Sound" => glyph::VOLUME,
        "Speed" => '\u{EC4A}',
        "Time" => '\u{E823}',
        "Transitions" => glyph::CONVERT,
        _ => glyph::INFO,
    }
}

fn icon(group: Group) -> char {
    match group {
        Group::Goal => '\u{E8A5}',
        Group::Method => glyph::COMPRESS,
        Group::Picture | Group::Frame | Group::Place => '\u{E8B9}',
        Group::Sound | Group::Loud | Group::Whole => glyph::VOLUME,
        Group::Part | Group::Cut => '\u{E8C6}',
        Group::Pages => '\u{E7C3}',
        Group::Layout => '\u{E80A}',
        Group::Numbers => '\u{E8D2}',
        Group::Transitions | Group::Between | Group::Cross => glyph::CONVERT,
        Group::File | Group::Hidden => '\u{E72E}',
        Group::InkColor | Group::Color | Group::ClipColors | Group::Letters | Group::Colors => '\u{E790}',
        Group::InkLook | Group::Style => '\u{E771}',
        Group::ClipTone | Group::Bass | Group::Tune => '\u{E9E9}',
        Group::ClipVoice | Group::Detail => '\u{E945}',
        Group::Repeat => '\u{E8EE}',
        Group::Key | Group::Erase => '\u{E75C}',
        Group::Smaller => glyph::COMPRESS,
        Group::Trace => '\u{E70F}',
        Group::Below => '\u{E81E}',
        Group::Light | Group::Shade => '\u{E706}',
        Group::Motion | Group::Speed | Group::Rate => '\u{EC4A}',
        Group::Fade | Group::Time => '\u{E823}',
        Group::Pitch => '\u{E8D6}',
        Group::Clean => '\u{E71C}',
        Group::Save => '\u{E74E}',
        Group::Facts => glyph::INFO,
    }
}

/// What the title of a card needs to know.
pub struct Head<'a> {
    group: Group,
    title: &'a str,
    inside: &'a str,
    picked: Option<(Group, bool)>,
    changed: bool,
}

/// `inside` is what a closed card says about its options.
pub fn about<'a>(s: &State, group: Group, title: &'a str, inside: &'a str) -> Head<'a> {
    Head { group, title, inside, picked: s.card, changed: s.group_changed(group) }
}

/// A group of options on its own ground. `rows` draws them from a place on and returns the end. A click on the title opens
/// or closes the card and closes the others, and the button next to it sets the options back. Returns the end with the space below.
pub fn card(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, head: Head, mut rows: impl FnMut(&mut Canvas, &mut Hits, f32, f32, f32) -> f32) -> f32 {
    let Head { group, title, inside, picked, changed } = head;
    let folds = group.folds();
    let open = !folds || picked.map_or(hits.cards.is_empty(), |(one, open)| open && one == group);
    if folds {
        hits.cards.push(group);
    }
    let (left, wide, top) = (x + PAD, w - 2.0 * PAD, y + HEAD);
    // The ground comes first, so it uses the height from the last time. A new card finds out without drawing.
    let known = match c.height(group as i32) {
        Some(h) => h,
        None if open => {
            let was = c.blind(true);
            let h = rows(c, &mut Hits::new(Hit::None), left, 0.0, wide);
            c.blind(was);
            c.set_height(group as i32, h);
            h
        }
        None => 0.0,
    };
    let shown = c.ease((group, "card"), if open { known } else { 0.0 }).round();
    if let Some((from, _)) = hits.range.filter(|r| open && known - shown > 0.5 && y < r.0) {
        hits.lift = from - y;
    }
    let ground = rect(x, y, w, HEAD + shown);
    let radius = small_radius(c).max(c.t.radius.min(8.0));
    c.fill(ground, radius, c.t.ink(0.045));
    if c.t.borders {
        c.stroke(ground, radius, c.t.ink(0.07));
    }
    let hover = folds && hits.add(rect(x, y, w, HEAD), Hit::Group(group));
    let warm = c.ease_on((group, "head"), hover);
    if warm > 0.01 {
        c.fill(rect(x, y, w, HEAD), radius, c.t.ink(0.045 * warm));
    }
    c.icon(icon(group), rect(x + PAD - 2.0, y, 20.0, HEAD), 15.0, c.t.ink(DIM + 0.15 + 0.15 * warm));
    c.text(title, rect(x + PAD + 28.0, y, wide - 28.0, HEAD), Medium, 13.5, Left, c.t.ink(TEXT));
    let mut right = x + w - PAD;
    if folds {
        c.icon(if open { '\u{E70E}' } else { glyph::CHEVRON }, rect(right - 12.0, y, 12.0, HEAD), 10.0, c.t.ink(DIM + 0.2 * warm));
        right -= 24.0;
    }
    if changed {
        let b = rect(right - 24.0, y + (HEAD - 28.0) / 2.0, 28.0, 28.0);
        icon_button(c, hits, b, glyph::UNDO, 12.0, Hit::ResetGroup(group));
        right -= 32.0;
    }
    if !open {
        let from = x + PAD + 28.0 + c.measure(title, Medium, 13.5) + 14.0;
        c.text(inside, rect(from, y, (right - from).max(0.0), HEAD), Regular, 12.0, Right, c.t.ink(FAINT + 0.1));
    }
    if shown > 0.5 {
        let range = hits.range;
        let (from, to) = range.unwrap_or((0.0, c.h));
        hits.range = Some((from.max(top), to.min(top + shown)));
        c.clip(rect(x, top, w, shown));
        let h = rows(c, hits, left, top, wide) - top;
        c.unclip();
        hits.range = range;
        if (h - known).abs() > 0.5 {
            c.set_height(group as i32, h);
            hits.again = true;
        }
    }
    y + HEAD + shown + GAP
}

/// Notes the first card. If the card that the user clicked is gone, the first one opens again.
pub fn settle(s: &mut State, hits: &mut Hits) {
    let cards = std::mem::take(&mut hits.cards);
    s.first_card = cards.first().copied();
    if s.first_card.is_some() && s.card.is_some_and(|(one, _)| !cards.contains(&one)) {
        s.card = None;
        hits.again = true;
    }
}

/// The title above options that have no card.
pub fn title(c: &mut Canvas, text: &str, x: f32, y: f32, w: f32) {
    c.text(text, rect(x, y, w, 22.0), Medium, 13.5, Left, c.t.ink(TEXT));
}

/// The name above an option in a card.
pub fn label(c: &mut Canvas, text: &str, x: f32, y: f32, w: f32) {
    c.text(text, rect(x, y, w, 24.0), Regular, 12.5, Left, c.t.ink(TEXT - 0.12));
}

/// A line that explains something. Returns its height.
pub fn note(c: &mut Canvas, text: &str, x: f32, y: f32, w: f32) -> f32 {
    let h = c.paragraph_height(text, w, 12.0);
    c.paragraph(text, rect(x, y, w, h + 4.0), 12.0, c.t.ink(FAINT + 0.12));
    h
}

/// A button with its words in the middle.
pub fn act(c: &mut Canvas, hits: &mut Hits, r: Rect, text: &str, can: bool, hit: Hit) {
    let hover = can && hits.add(r, hit);
    let warm = c.ease_on(("act", hit), hover);
    c.fill(r, small_radius(c), c.t.ink(if can { 0.075 + 0.065 * warm } else { 0.04 }));
    c.text(text, r, Regular, 12.5, Center, c.t.ink(if can { TEXT } else { 0.3 }));
}

/// Tiles next to each other, each with a drawing above its name. `least` is the smallest width of a tile, and `draw` gets
/// the number of the tile, the room for its drawing and the color. Returns the height.
#[allow(clippy::too_many_arguments)]
pub fn tiles(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, least: f32, items: &[(&str, bool, Hit)], mut draw: impl FnMut(&mut Canvas, usize, Rect, Color, bool)) -> f32 {
    const GAP: f32 = 4.0;
    const HIGH: f32 = 68.0;
    let columns = columns(items.len(), ((w + GAP) / (least + GAP)).floor() as usize);
    let wide = (w + GAP) / columns as f32 - GAP;
    let radius = small_radius(c);
    let accent = c.t.accent.alpha(1.0);
    for (i, (name, on, hit)) in items.iter().enumerate() {
        let r = rect(x + (i % columns) as f32 * (wide + GAP), y + (i / columns) as f32 * (HIGH + GAP), wide, HIGH);
        let hover = hits.add(r, *hit);
        let (warm, lit) = (c.ease_on((name, i, "warm"), hover), c.ease_on((name, i, "on"), *on));
        c.fill(r, radius, c.t.ink(0.035 + 0.055 * warm).blend(accent.alpha(0.16), lit));
        if lit > 0.02 {
            c.stroke(r, radius, accent.alpha(lit));
        }
        let ink = c.t.ink(DIM + 0.12 + 0.2 * warm).blend(c.t.ink(TEXT), lit);
        // Two words that need more room are two lines.
        let lines: Vec<&str> = if c.measure(name, Regular, 11.0) > wide - 2.0 { name.splitn(2, ' ').collect() } else { vec![name] };
        let up = if lines.len() > 1 { 5.0 } else { 0.0 };
        let room = rect(r.x, r.y + 5.0 - up, r.w, 40.0);
        c.clip(r);
        draw(c, i, room, ink, *on);
        c.unclip();
        for (k, line) in lines.iter().enumerate() {
            c.text(line, rect(r.x - 2.0, r.y + 46.0 - up * 1.8 + k as f32 * 13.0, r.w + 4.0, 16.0), Regular, 11.0, Center, ink);
        }
    }
    items.len().div_ceil(columns) as f32 * (HIGH + GAP) - GAP
}

/// How many tiles stand in a row: as few rows as possible, and the last one as full as possible.
fn columns(count: usize, most: usize) -> usize {
    let most = most.clamp(2, 7);
    if count <= most {
        return count.max(1);
    }
    let free = |n: usize| (n - count % n) % n;
    (most.saturating_sub(1).max(2)..=most).rev().min_by_key(|n| (count.div_ceil(*n), free(*n))).unwrap_or(most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_row_is_nearly_full() {
        assert_eq!([(3, 4), (5, 4), (14, 4), (22, 4), (12, 4), (7, 4), (8, 5)].map(|(n, most)| columns(n, most)), [3, 3, 4, 4, 4, 4, 4]);
    }
}
