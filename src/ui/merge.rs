//! The options of Merge in the details panel, and the text fields for a name and for a part of a file.

use super::gfx::{Align::*, Canvas, Font::*, Rect, rect};
use super::panel;
use super::state::{Group, Hit, Knob, State};
use super::view::*;
use crate::engine::media;
use super::editor::{SPOT, dot, mix_spot, own_spot, spot, spot_ring};
use crate::engine::merge::Kind;
use crate::engine::pages::PAPERS;
use crate::formats::{Family, detect};
use crate::settings::{Flag, Num, Paint, Settings};

/// Black, sepia and white, for the paper of a PDF and for the bars of a video. The user mixes the others.
pub const PAPER_COLORS: &[u32] = &[0x000000, 0xF4ECD8, 0xFFFFFF];

/// A choice, a slider or a switch among the options.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    Pick(&'static str, Num, &'static [&'static str]),
    Slide(&'static str, Num),
    Switch(&'static str, Flag),
    /// A slider whose stops have names: the value, the name and a number that the row does not need.
    Stops(&'static str, Num, &'static [(i32, &'static str, u32)]),
    /// The shape of a video, as cards.
    Shape(&'static str, Num),
    /// The size of the pages: from the files, or a paper from a drawing of all of them.
    Paper(&'static str, Num),
    /// A color, with the ones that the row offers.
    Color(&'static str, Paint, &'static [u32]),
    /// The pages on a sheet. The files decide the most.
    Sheet(&'static str, Num),
    /// The orientation of the pages, as cards with a drawing.
    Cards(&'static str, Num, &'static [&'static str]),
}

/// The options that are only in the editor. The editor also has all the ones of the panel.
fn in_editor(kind: Kind) -> (&'static [Num], &'static [Flag]) {
    match kind {
        Kind::Pages => (&[Num::MergeNumbers], &[]),
        Kind::Video => (&[Num::MergeFade], &[Flag::MergeLevel, Flag::MergeMute]),
        Kind::Audio => (&[], &[]),
    }
}

/// The options in the panel that change something for this kind of merge.
fn rows(s: &State, kind: Kind) -> Vec<Row> {
    sections(s, kind).into_iter().flat_map(|g| g.2).collect()
}

/// The same options in the sections of the panel.
pub fn sections(s: &State, kind: Kind) -> Vec<(Group, &'static str, Vec<Row>)> {
    use Row::*;
    let num = |n| s.settings.num(n);
    match kind {
        Kind::Pages => {
            let pages = vec![
                Cards("Orientation", Num::MergeTurn, &["Auto", "Portrait", "Landscape"]),
                Paper("Page size", Num::MergePaper),
                Slide("Margin", Num::MergeMargin),
                Color("Page color", Paint::Page, PAPER_COLORS),
            ];
            let layout = vec![Sheet("Pages on a sheet", Num::MergeSheet)];
            vec![(Group::Pages, "Pages", pages), (Group::Layout, "Layout", layout), (Group::File, "File", vec![])]
        }
        Kind::Video => {
            let mut picture = vec![
                Stops("Size", Num::MergeFrame, &media::FRAMES),
                Shape("Shape", Num::MergeShape),
                Pick("Videos of another shape", Num::MergeFill, &["Bars", "Blur", "Crop"]),
                Stops("Frame rate", Num::MergeFps, &media::RATES),
                Slide("Quality if encoded again", Num::MergeQuality),
            ];
            // Only the bars have a color.
            if num(Num::MergeFill) == 0 {
                picture.insert(3, Color("Color of the bars", Paint::Bars, PAPER_COLORS));
            }
            vec![(Group::Picture, "Picture", picture), (Group::File, "File", vec![Switch("Chapter for each video", Flag::MergeChapters)])]
        }
        Kind::Audio => {
            let is = |list: &[&str]| s.target.is_some_and(|t| list.contains(&t.id));
            let mut sound = vec![];
            // These formats keep every sample.
            if !is(&["wav", "aiff", "flac"]) {
                sound.push(Pick("Bit rate", Num::MergeSound, &["Best", "256", "192", "128", "96"]));
            }
            sound.extend([Switch("Same loudness", Flag::MergeLevel), Switch("Cut silence at both ends", Flag::MergeTrim)]);
            let mut between = vec![Pick("Between files", Num::MergeSoundJoin, &["Nothing", "Crossfade", "Silence"])];
            match num(Num::MergeSoundJoin) {
                0 => {}
                1 => between.push(Slide("Crossfade length", Num::MergeSoundCross)),
                _ => between.push(Slide("Silence length", Num::MergeSoundCross)),
            }
            between.push(Slide("Fade in and out", Num::MergeFade));
            // WAV, AIFF and AAC have no chapters.
            let file = if is(&["wav", "aiff", "aac"]) { vec![] } else { vec![Switch("Chapter for each file", Flag::SoundChapters)] };
            vec![(Group::Sound, "Sound", sound), (Group::Transitions, "Transitions", between), (Group::File, "File", file)]
        }
    }
}

/// What a closed section says about its options.
pub fn inside(s: &State, group: Group, list: &[Row]) -> String {
    let mut words: Vec<String> = vec![];
    for row in list {
        match row {
            Row::Stops(_, Num::MergeFrame, _) => words.extend(s.merged_frame().map(|((w, h), _)| format!("{w} x {h}"))),
            Row::Stops(_, _, stops) => words.extend(stops.iter().find(|o| o.0 == s.settings.num(Num::MergeFps)).filter(|o| o.2 > 0).map(|o| format!("{} fps", o.1))),
            Row::Pick(_, Num::MergeFill, _) | Row::Shape(..) | Row::Cards(..) => {}
            Row::Pick(_, Num::MergeSound, names) => words.push(match names[s.settings.num(Num::MergeSound) as usize] {
                "Best" => "Best".into(),
                rate => format!("{rate} kbps"),
            }),
            Row::Pick(_, num, names) => words.push(names[s.settings.num(*num) as usize].into()),
            Row::Paper(_, num) => words.push(paper_name(s.settings.num(*num)).into()),
            Row::Slide(_, Num::MergeFade) if s.settings.num(Num::MergeFade) > 0 => words.push("fade in and out".into()),
            Row::Sheet(..) if s.sheet() > 1 => words.push(format!("{} on a sheet", s.sheet())),
            Row::Slide(..) | Row::Sheet(..) | Row::Color(..) => {}
            Row::Switch(name, flag) if s.settings.on(*flag) => words.push(match flag {
                Flag::MergeChapters | Flag::SoundChapters => "Chapters".into(),
                _ => name.to_string(),
            }),
            Row::Switch(..) => {}
        }
    }
    if group == Group::File && s.settings.on(Flag::Strip) {
        words.push("metadata removed".into());
    }
    words.join(", ")
}

/// True if an option of the panel or of the editor has another value than at first.
pub fn changed(s: &State, kind: Kind) -> bool {
    let first = Settings::default();
    let (nums, flags) = in_editor(kind);
    if nums.iter().any(|n| s.settings.num(*n) != first.num(*n)) || flags.iter().any(|f| s.settings.on(*f) != first.on(*f)) {
        return true;
    }
    rows(s, kind).iter().any(|row| match row {
        Row::Pick(_, num, _) | Row::Cards(_, num, _) | Row::Stops(_, num, _) | Row::Shape(_, num) | Row::Slide(_, num) | Row::Sheet(_, num) | Row::Paper(_, num) => s.settings.num(*num) != first.num(*num),
        Row::Color(_, paint, _) => s.settings.paint(*paint) != first.paint(*paint),
        Row::Switch(_, flag) => s.settings.on(*flag) != first.on(*flag),
    })
}

/// Sets the options of the panel and of the editor back to their first values. The other kinds of merge keep theirs.
pub fn reset(s: &mut State) {
    let Some(kind) = s.merge_kind() else { return };
    let first = Settings::default();
    let (nums, flags) = in_editor(kind);
    nums.iter().for_each(|n| s.settings.set_num(*n, first.num(*n)));
    flags.iter().for_each(|f| s.settings.set_flag(*f, first.on(*f)));
    // An option can hide others, and they come back into view with it.
    while changed(s, kind) {
        for row in rows(s, kind) {
            match row {
                Row::Pick(_, num, _) | Row::Cards(_, num, _) | Row::Stops(_, num, _) | Row::Shape(_, num) | Row::Slide(_, num) | Row::Sheet(_, num) | Row::Paper(_, num) => s.settings.set_num(num, first.num(num)),
                Row::Color(_, paint, _) => s.settings.set_paint(paint, first.paint(paint)),
                Row::Switch(_, flag) => s.settings.set_flag(flag, first.on(flag)),
            }
        }
    }
}

/// The names of the page sizes, in the order of `Num::MergePaper`.
const PAPER_NAMES: [&str; 8] = ["As they are", "Same width", "A4", "Letter", "A3", "A5", "Legal", "Tabloid"];

pub fn paper_name(value: i32) -> &'static str {
    PAPER_NAMES[value.clamp(0, 7) as usize]
}

/// The space around the papers, and how much of a drawing in full size a point of a paper gets.
const EDGE: f32 = 12.0;
/// The line with the measures under the papers.
const MEASURES: f32 = 30.0;

/// The papers in two groups, the ones from ISO 216 and the American ones, from small to large.
const GROUPS: [[i32; 3]; 2] = [[5, 2, 4], [3, 6, 7]];

/// The size of a paper in points, upright.
fn points(value: i32) -> (f32, f32) {
    let (w, h) = PAPERS[(value - 2) as usize];
    (w as f32, h as f32)
}

/// How large a point is, so that both groups fill the width.
fn point(w: f32) -> f32 {
    let wide: f32 = GROUPS.iter().map(|g| g.iter().map(|v| points(*v).0).fold(0.0, f32::max)).sum();
    ((w - 3.0 * EDGE) / wide).min(0.17)
}

/// The height of the drawing with all papers.
fn stage(w: f32) -> f32 {
    EDGE + points(7).1 * point(w) + MEASURES
}

/// Where each paper is. The papers of a group have their lower left corner in common.
fn paper_places(r: Rect) -> Vec<(i32, Rect)> {
    let k = point(r.w);
    let wide = GROUPS.map(|g| points(g[2]).0.max(points(g[1]).0) * k);
    // A wide panel leaves the same space beside and between the groups.
    let gap = (r.w - wide[0] - wide[1]) / 3.0;
    let mut all = vec![];
    for (i, group) in GROUPS.iter().enumerate() {
        let x = r.x + gap + if i == 1 { wide[0] + gap } else { 0.0 };
        for v in group {
            let (w, h) = points(*v);
            all.push((*v, rect(x, r.y + r.h - MEASURES - h * k, w * k, h * k)));
        }
    }
    all
}

/// The smallest paper under the mouse, or the nearest one.
pub fn paper_at(r: Rect, (x, y): (f32, f32)) -> i32 {
    let away = |p: &Rect| (p.x - x).max(x - p.x - p.w).max(0.0).hypot((p.y - y).max(y - p.y - p.h).max(0.0));
    // The papers of a group come from small to large, and the first of equal ones wins.
    paper_places(r).into_iter().min_by(|a, b| away(&a.1).total_cmp(&away(&b.1))).map_or(2, |p| p.0)
}

/// Draws all papers in their true proportions, each with its name on the part that no smaller one covers.
/// A click takes the paper under the mouse.
fn papers(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, num: Num) {
    let hover = hits.add(r, Hit::Slide(Knob::Paper));
    c.fill(r, small_radius(c), c.t.ink(0.05));
    let now = s.settings.num(num);
    let near = if hover { paper_at(r, s.editor.mouse) } else { now };
    let places = paper_places(r);
    let accent = c.t.accent.alpha(1.0);
    let ground = c.t.base.mix(c.t.ink, 0.05).alpha(1.0);
    // The largest first, so that the smaller ones lie on top.
    for (v, p) in places.iter().rev() {
        let on = *v == now;
        c.fill(*p, 2.5, ground);
        c.fill(*p, 2.5, if on { c.t.accent.alpha(0.3) } else { c.t.ink(if *v == near { 0.16 } else { 0.05 }) });
        c.stroke(*p, 2.5, if on { accent } else { c.t.ink(if *v == near { 0.6 } else { 0.26 }) });
        let ink = c.t.ink(if on || *v == near { TEXT } else { DIM + 0.1 });
        c.text(paper_name(*v), rect(p.x + 6.0, p.y + 2.0, p.w - 8.0, 17.0), if on { Medium } else { Regular }, 11.0, Left, ink);
    }
    // The chosen one shows its whole edge, also where a smaller one covers it.
    let own = places.iter().find(|p| p.0 == now).map_or(r, |p| p.1);
    c.stroke(own, 2.5, accent);
    let margin = s.settings.num(Num::MergeMargin) as f32 * 72.0 / 25.4 * point(r.w);
    if margin > 1.5 && own.w > margin * 2.0 + 4.0 {
        c.dashes(own.inset(margin, margin), 0.0, accent.alpha(0.8));
    }
    // The measures of the paper under the mouse, or of the chosen one, the way it lies.
    let (a, b) = PAPERS[(near - 2) as usize];
    let (a, b) = if s.settings.num(Num::MergeTurn) == 2 { (b, a) } else { (a, b) };
    let inch = |v: f64| format!("{}", (v / 72.0 * 100.0).round() / 100.0);
    let line = rect(r.x + EDGE, r.y + r.h - MEASURES + 5.0, r.w - 2.0 * EDGE, 20.0);
    c.text(&format!("{:.0} x {:.0} mm", a / 72.0 * 25.4, b / 72.0 * 25.4), line, Medium, 11.5, Left, c.t.ink(TEXT));
    c.text(&format!("{} x {} in", inch(a), inch(b)), line, Regular, 11.0, Right, c.t.ink(DIM + 0.1));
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

/// The places of the page numbers, in the order of `Num::MergeNumbers`.
pub const PLACES: [&str; 9] = ["Off", "Bottom left", "Bottom middle", "Bottom right", "Top left", "Top middle", "Top right", "Left side", "Right side"];

/// The height of the drawing for the page numbers.
pub const SPOTS: f32 = 128.0;

/// A drawing of a page with the eight places for its number. A click on the chosen one takes the numbers away.
pub fn spots(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, now: i32) {
    let num = Num::MergeNumbers;
    let page = rect(x + 1.0, y, 100.0, SPOTS);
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
    c.text(PLACES[now.clamp(0, 8) as usize], rect(at, y, room, 22.0), Regular, 12.5, Left, c.t.ink(TEXT));
    let about = if now == 0 { "Click a dot to put the number there." } else { "Click another dot to move it." };
    let h = c.paragraph_height(about, room, 11.5);
    c.paragraph(about, rect(at, y + 24.0, room, h + 4.0), 11.5, c.t.ink(FAINT + 0.06));
    if now > 0 {
        let wide = c.measure("Turn off", Regular, 12.5) + 26.0;
        button(c, hits, at + wide, y + h + 36.0, "Turn off", Hit::Set(num, 0));
    }
}

/// A card for each shape. Returns the height.
fn shapes(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, num: Num) -> f32 {
    const CARD: f32 = 42.0;
    const GAP: f32 = 4.0;
    let now = s.settings.num(num);
    let radius = small_radius(c).min(6.0);
    let fit = |ratio: f32, w: f32, h: f32| {
        let w = w.min(h * ratio);
        (w, w / ratio)
    };
    // The first card has the shape of the first video.
    let first = s.files.first().and_then(|f| s.facts.get(f)).filter(|f| f.ratio > 0.0);
    let first = first.map_or(16.0 / 9.0, |f| if s.part(0).1 % 2 == 0 { f.ratio } else { 1.0 / f.ratio });
    let all = std::iter::once((0, "First", first)).chain(media::SHAPES.iter().map(|m| (m.0, m.1, m.2.0 as f32 / m.2.1 as f32)));
    // Twelve cards fill complete rows with each of these.
    let columns = [12, 6, 4].into_iter().find(|n| (w + GAP) / *n as f32 - GAP >= 34.0).unwrap_or(4);
    let step = (w + GAP) / columns as f32;
    for (i, (value, name, ratio)) in all.enumerate() {
        let r = rect(x + (i % columns) as f32 * step, y + (i / columns) as f32 * (CARD + GAP), step - GAP, CARD);
        let on = value == now;
        let hover = hits.add(r, Hit::Set(num, value));
        c.fill(r, radius, if on { c.t.accent.alpha(0.2) } else { c.t.ink(if hover { 0.1 } else { 0.05 }) });
        if on {
            c.stroke(r, radius, c.t.accent.alpha(1.0));
        }
        let ink = c.t.ink(if on || hover { TEXT } else { DIM });
        let (iw, ih) = fit(ratio, 20.0, 16.0);
        c.stroke(rect(r.x + (r.w - iw) / 2.0, r.y + 13.0 - ih / 2.0, iw, ih), 1.5, ink);
        c.text(name, rect(r.x, r.y + CARD - 19.0, r.w, 16.0), Regular, 10.5, Center, ink);
    }
    12usize.div_ceil(columns) as f32 * (CARD + GAP) - GAP
}

/// Draws the options in their sections. `file` draws what every tool has in the last one. Returns the end.
pub fn options(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32, file: impl Fn(&mut Canvas, &mut Hits, f32) -> f32) -> f32 {
    let Some(kind) = s.merge_kind() else { return y };
    // Only this file.
    let pages = s.part(s.selected).0;
    if kind == Kind::Pages && several(s) && panel::head(c, s, hits, x, &mut y, w, Group::Part, "Selected file", if pages.is_empty() { "All pages" } else { pages }) {
        y = part(c, s, hits, x, y, w);
    }
    for (group, title, list) in sections(s, kind) {
        if !panel::head(c, s, hits, x, &mut y, w, group, title, &inside(s, group, &list)) {
            continue;
        }
        for one in list {
            y = row(c, s, hits, x, y, w, one);
        }
        y = if group == Group::File { file(c, hits, y) } else { y + 4.0 };
    }
    y
}

/// True if the selected file can have more than one page.
pub fn several(s: &State) -> bool {
    let format = s.files.get(s.selected).and_then(|f| detect(f));
    s.current_facts().map_or(0, |f| f.pages) > 1 || format.is_some_and(|f| f.family != Family::Image)
}

/// The pages that the merge takes from the selected file. Returns the end.
pub fn part(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    c.text("Pages", rect(x, y, 60.0, 30.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    field(c, s, hits, rect(x + 60.0, y, w - 60.0, 30.0), s.part(s.selected).0, "All, or 1-3, 8", Knob::Part);
    y + 44.0
}

/// Spots for a color: the ones that the row offers, the ones of the user, and the plus. `auto` is a first spot
/// that gives the color up again. Returns the height.
#[allow(clippy::too_many_arguments)]
pub fn swatches(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, colors: &[u32], auto: Option<Hit>, now: Option<u32>, hit: impl Fn(u32) -> Hit, mix: Hit) -> f32 {
    let mut n = 0;
    let mut next = || {
        n += 1;
        spot(x, y, w, n - 1)
    };
    if let Some(hit) = auto {
        let at = next();
        spot_ring(c, hits, at, now.is_none(), hit);
        c.circle(at.0, at.1, 10.5, c.t.ink(0.14));
        c.text("A", rect(at.0 - 10.0, at.1 - 9.0, 20.0, 18.0), Medium, 11.0, Center, c.t.ink(TEXT));
    }
    for color in colors {
        let at = next();
        spot_ring(c, hits, at, Some(*color) == now, hit(*color));
        dot(c, at.0, at.1, 9.5, *color);
    }
    for color in &s.settings.backdrops {
        own_spot(c, hits, next(), *color, Some(*color) == now, hit(*color), true);
    }
    // A color from a preset or from an older version may be in neither list.
    if let Some(now) = now.filter(|n| !colors.contains(n) && !s.settings.backdrops.contains(n)) {
        let at = next();
        spot_ring(c, hits, at, true, hit(now));
        dot(c, at.0, at.1, 9.5, now);
    }
    mix_spot(c, hits, next(), mix);
    n.div_ceil(5) as f32 * SPOT
}

/// The value of a slider in words.
pub fn shown(num: Num, value: i32) -> String {
    if num == Num::MergeFade && value == 0 { "Off".into() } else { num.range().show(value) }
}

/// Draws one option. Returns the end.
pub fn row(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32, row: Row) -> f32 {
    let label = |c: &mut Canvas, text: &str, y: f32| c.text(text, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    match row {
        Row::Pick(name, num, names) => {
            label(c, name, y);
            let now = s.settings.num(num);
            let items: Vec<_> = names.iter().enumerate().map(|(i, t)| (*t, now == i as i32, Hit::Set(num, i as i32))).collect();
            y += 25.0 + choices(c, hits, x, y + 25.0, w, &items) + 12.0;
        }
        Row::Paper(name, num) => {
            label(c, name, y);
            let now = s.settings.num(num);
            let item = |v: i32| (paper_name(v), now == v, Hit::Set(num, v));
            y += 25.0 + choices(c, hits, x, y + 25.0, w, &[item(0), item(1), ("Paper", now > 1, Hit::Set(num, now.max(2)))]);
            if now > 1 {
                let r = rect(x, y + 8.0, w, stage(w));
                papers(c, s, hits, r, num);
                y += r.h + 8.0;
            }
            y += 14.0;
        }
        Row::Color(name, paint, colors) => {
            label(c, name, y);
            y += 27.0;
            y += swatches(c, s, hits, x, y, w, colors, None, Some(s.settings.paint(paint)), |color| Hit::Paint(paint, color), Hit::PickPaint(paint)) + 12.0;
        }
        Row::Cards(name, num, names) => {
            label(c, name, y);
            y += 26.0 + cards(c, hits, x, y + 26.0, w, num, s.settings.num(num), names) + 12.0;
        }
        Row::Slide(name, num) => {
            label(c, name, y);
            let range = num.range();
            let value = s.settings.num(num);
            let text = shown(num, value);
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
                return y + 34.0;
            }
            panel::number(c, hits, s, x + w, y - 1.0, &now.to_string(), Knob::Num(num), false);
            let last = stops.len() - 1;
            let part = stops.iter().position(|n| *n == now).unwrap_or(last) as f32 / last as f32;
            panel::slider(c, hits, s, rect(x + 8.0, y + 32.0, w - 16.0, 4.0), &[part], last as i32, Knob::Num(num));
            y += 64.0;
        }
        Row::Switch(name, flag) => {
            c.text(name, rect(x, y, w - 44.0, 26.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
            toggle(c, hits, x + w, y + 3.0, s.settings.on(flag), Hit::Toggle(flag));
            y += 32.0;
        }
    }
    y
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

/// How much wider the name in the large preview is than its text.
pub const TITLE_MORE: f32 = 36.0;

/// The name of the new file at the top of the large preview. A click lets the user type another one.
pub fn title(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, room: f32) {
    let name = panel::preview_name(s);
    let ends = s.target.map(|t| format!(".{}", t.exts[0])).unwrap_or_default();
    if let Some(edit) = s.edit.as_ref().filter(|e| e.knob == Knob::Name) {
        // The ending stays, so it is not a part of the field.
        let more = c.measure(&ends, Regular, 12.5) + 6.0;
        let wide = (c.measure(&edit.text, Regular, 12.5) + 26.0).max(140.0).min(room + 8.0 - more).max(40.0);
        field(c, s, hits, rect(x - 8.0, 8.0, wide, 28.0), "", "", Knob::Name);
        return c.text(&ends, rect(x + wide - 4.0, 8.0, more, 28.0), Regular, 12.5, Left, c.t.ink(DIM));
    }
    let wide = (c.measure(&name, Medium, 14.0) + TITLE_MORE).min(room + 8.0);
    let hover = s.running.is_none() && wide > 50.0 && hits.add(rect(x - 8.0, 8.0, wide, 28.0), Hit::Edit(Knob::Name, false));
    if hover {
        c.fill(rect(x - 8.0, 8.0, wide, 28.0), small_radius(c), c.t.ink(0.10));
        c.icon('\u{E70F}', rect(x + wide - 32.0, 8.0, 20.0, 28.0), 11.0, c.t.ink(DIM));
    }
    c.text(&name, rect(x, 8.0, (wide - TITLE_MORE + 2.0).max(0.0), 28.0), Medium, 14.0, Left, c.t.ink(TEXT));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_takes_the_paper_under_it() {
        for w in [200.0, 280.0, 500.0] {
            let r = rect(10.0, 20.0, w, stage(w));
            for (v, p) in paper_places(r) {
                // The upper right corner of a paper is the part that no smaller one covers.
                assert_eq!(paper_at(r, (p.x + p.w - 1.0, p.y + 1.0)), v, "{} at {w}", paper_name(v));
                assert!(p.x >= r.x && p.x + p.w <= r.x + r.w && p.y >= r.y, "{} at {w}", paper_name(v));
            }
        }
    }
}
