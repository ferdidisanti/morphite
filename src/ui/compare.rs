//! Compare: two files of the same kind with a line between them. It makes no file. The second file takes the place
//! that the new file of a conversion has in the preview.

use super::{art, editor};
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::loader::Want;
use super::panel;
use super::state::{Hit, Lens, State, file_size};
use super::view::*;
use crate::engine::differ::{self, Diff, Map};
use crate::engine::preview::{Facts, Pixels, clock};
use crate::formats::{Family, Fmt, detect};
use std::path::{Path, PathBuf};

/// Files of the same kind can be compared.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pair {
    Picture,
    Video,
    Pages,
    Sound,
}

pub fn pair(f: Fmt) -> Option<Pair> {
    match f.family {
        Family::Image => Some(Pair::Picture),
        Family::Video => Some(Pair::Video),
        Family::Pdf => Some(Pair::Pages),
        Family::Audio => Some(Pair::Sound),
        _ => None,
    }
}

pub fn pair_of(path: &Path) -> Option<Pair> {
    detect(path).and_then(pair)
}

/// Why a file stays out.
pub const KINDS: &str = "Compare takes two files of the same kind";

/// The files after new ones arrive, or why they cannot come in. `side` is the place that the user wants to fill,
/// and `alone` is the side of a single old file.
pub fn join(old: &[PathBuf], new: Vec<PathBuf>, side: Option<usize>, alone: usize) -> Result<Vec<PathBuf>, &'static str> {
    let mut all = old.to_vec();
    let [one] = &new[..] else {
        if let (1, Some(first)) = (old.len(), new.iter().find(|f| pair_of(f).is_some())) {
            // Two new files take the place of a single one.
            return Ok(new.iter().filter(|f| pair_of(f) == pair_of(first)).cloned().collect());
        }
        return Ok(new);
    };
    match (all.len(), side) {
        (0, _) => all.push(one.clone()),
        (1, Some(s)) if s == alone => all[0] = one.clone(),
        (1, _) => all.insert(1 - alone, one.clone()),
        // A third file takes the place of the right one.
        (_, s) => all[s.unwrap_or(1)] = one.clone(),
    }
    match &all[..] {
        [a, b] if a == b => Err("This is the same file"),
        [a, b] if pair_of(b).is_none() || pair_of(a).is_none() => Err("This file type cannot be compared"),
        [a, b] if pair_of(a) != pair_of(b) => Err(KINDS),
        _ => Ok(all),
    }
}

impl State {
    pub fn compare(&self) -> bool {
        self.tool == crate::settings::Tool::Compare
    }

    /// Both files are here.
    pub fn paired(&self) -> bool {
        self.compare() && self.files.len() == 2
    }

    /// The picture can be enlarged where it is now.
    pub fn looks(&self) -> bool {
        self.large || self.paired()
    }

    /// The facts of both files, once they are known.
    pub fn pair_facts(&self) -> Option<[&Facts; 2]> {
        if !self.paired() {
            return None;
        }
        Some([self.facts.get(&self.files[0])?, self.facts.get(&self.files[1])?])
    }

    /// The file on the left (0) or on the right (1).
    pub fn on_side(&self, i: usize) -> Option<&PathBuf> {
        match self.files.len() {
            1 => self.files.first().filter(|_| i == self.alone),
            _ => self.files.get(i),
        }
    }

    /// How many files the dialog may return.
    pub fn most_files(&self) -> usize {
        match self.compare() {
            false => usize::MAX,
            true if self.side.is_some() || self.files.len() == 1 => 1,
            true => 2,
        }
    }

    /// The kind that a new file must have to stand next to the one that stays.
    pub fn kind_wanted(&self) -> Option<Pair> {
        let stays = match self.side {
            Some(side) => self.on_side(1 - side),
            None if self.files.len() == 1 => self.files.first(),
            None => None,
        };
        stays.filter(|_| self.compare()).and_then(|f| pair_of(f))
    }

    /// Where the files were compared.
    fn moment(&self) -> Option<Moment> {
        self.paired().then(|| (self.files[0].clone(), self.place(), self.files[1].clone(), self.place_after()))
    }

    /// The differences at the page or second that shows now. Nothing if they are not measured yet.
    fn measured(&self) -> Option<&Option<Diff>> {
        self.eye.diff.as_ref().filter(|d| self.playing.is_none() && Some(&d.0) == self.moment().as_ref()).map(|d| &d.1)
    }

    /// Both pictures, as sharp as they are now.
    fn both_pictures(&self) -> [Option<&Pixels>; 2] {
        if let Some(p) = &self.playing {
            return [p.picture.as_ref(), p.after.as_ref()];
        }
        let is = |loaded: &Option<super::state::Loaded>, i: usize| loaded.as_ref().is_some_and(|b| Some(&b.0) == self.files.get(i));
        [
            panel::sharpest(self, 0, true).filter(|_| is(&self.before, 0)),
            panel::sharpest(self, 1, true).filter(|_| is(&self.after, 1)),
        ]
    }

    /// Measures the differences once both pictures are here and the slider rests.
    pub fn want_differences(&self) -> Option<Want> {
        let ready = self.paired() && !self.sounds() && self.playing.is_none() && self.held.is_none();
        let moment = self.moment().filter(|_| ready && self.measured().is_none())?;
        let here = self.before.as_ref().is_some_and(|b| b.0 == moment.0 && b.1 == moment.1) && self.after.as_ref().is_some_and(|b| b.0 == moment.2 && b.1 == moment.3);
        (here && self.both_pictures().iter().all(Option::is_some)).then_some(Want::Diff(moment.0, moment.1, moment.2, moment.3))
    }

    /// Prepares the picture of the differences, if it is open.
    pub fn paint_differences(&mut self, accent: Color) {
        let Some(moment) = self.moment().filter(|_| self.eye.shows) else {
            self.eye.heat = None;
            return;
        };
        let key = (moment, self.eye.strength, accent);
        if self.eye.heat.as_ref().is_some_and(|h| h.0 == key) {
            return;
        }
        let Some(Some(diff)) = self.measured() else { return };
        let heat = paint(&diff.map, STRENGTHS[self.eye.strength], accent);
        // A small copy, so that single pixels stay visible in a small window.
        let mut map = diff.map.half();
        while map.w.max(map.h) > 700 {
            map = map.half();
        }
        let small = paint(&map, STRENGTHS[self.eye.strength], accent);
        self.eye.heat = Some((key, [heat, small]));
    }

    /// The click chooses a point, and a click on the chosen point forgets it.
    pub fn choose_spot(&mut self, (x, y): (f32, f32)) {
        let p = self.lens.place;
        let old = self.eye.spot.map(|(u, v)| (p.x + u * p.w, p.y + v * p.h));
        self.eye.copied = None;
        self.eye.spot = match old {
            Some(old) if (old.0 - x).hypot(old.1 - y) < 8.0 => None,
            _ => Some(((x - p.x) / p.w.max(1.0), (y - p.y) / p.h.max(1.0))),
        };
    }

    /// The point whose colors show, as a part of each picture: the chosen one, or the one under the mouse.
    fn spots(&self, lens: &Lens, over: bool) -> Option<[(f32, f32); 2]> {
        let p = lens.place;
        let mouse = self.editor.mouse;
        let (u, v) = self.eye.spot.or((over && p.w > 0.0).then(|| ((mouse.0 - p.x) / p.w, (mouse.1 - p.y) / p.h)))?;
        let [Some(a), Some(b)] = self.both_pictures() else { return Some([(u, v); 2]) };
        let own = second(a, b, rect(0.0, 0.0, a.w as f32, a.h as f32));
        Some([(u, v), ((u * a.w as f32 - own.x) / own.w, (v * a.h as f32 - own.y) / own.h)])
    }

    fn colors_of(&self, spots: [(f32, f32); 2]) -> [Option<u32>; 2] {
        let both = self.both_pictures();
        let size = |p: &Pixels| (p.w, p.h);
        let grid = match both {
            [Some(a), Some(b)] if differ::same_shape(size(a), size(b)) => (a.w.min(b.w), a.h.min(b.h)),
            _ => (u32::MAX, u32::MAX),
        };
        [0, 1].map(|i| both[i].and_then(|p| differ::color_at(p, spots[i], grid)))
    }

    /// The colors of the chosen point.
    pub fn spot_colors(&self) -> Option<[Option<u32>; 2]> {
        self.spots(&self.lens, false).map(|s| self.colors_of(s))
    }

    /// The seconds that both files have, and the pages of the longer one.
    pub fn pair_lengths(&self) -> Option<(f64, u32)> {
        let [a, b] = self.pair_facts()?;
        // A picture that does not move is the same at every second.
        let seconds = if a.seconds > 0.0 && b.seconds > 0.0 { a.seconds.min(b.seconds) } else { a.seconds.max(b.seconds) };
        Some((seconds, a.pages.max(b.pages)))
    }
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// What stands on a side of the picture, the longest text first.
pub fn labels(s: &State, i: usize) -> Vec<String> {
    let Some(file) = s.files.get(i) else { return vec![] };
    let size = s.facts.get(file).map(|f| f.size).filter(|f| f.0 > 0).map(|(w, h)| format!("{w} x {h}"));
    match size {
        Some(size) => vec![format!("{}, {size}", name(file)), name(file), size],
        None => vec![name(file)],
    }
}

pub fn title(s: &State) -> String {
    s.files.iter().map(|f| name(f)).collect::<Vec<_>>().join(" and ")
}

/// The middle of the window: which files, and the picture with its line.
pub fn center(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    // Two pictures side by side deserve all the room.
    let w = (area.w - 40.0).min(1600.0);
    let x = (area.x + (area.w - w) / 2.0).round();
    let y = TITLE_HEIGHT + 8.0;
    // The two files, with the button that swaps them between.
    let each = (w - 52.0) / 2.0;
    for i in 0..2 {
        let r = rect(x + i as f32 * (each + 52.0), y, each, 48.0);
        let file = s.on_side(i).cloned();
        let hover = hits.add(r, Hit::Side(i));
        let warm = c.ease_on(("side", i), hover);
        super::view::panel(c, r, 0.05 + 0.05 * warm);
        let left = match file.as_ref().and_then(|f| detect(f)) {
            Some(f) if each > 130.0 => {
                art::format_tile(c, rect(r.x + 10.0, r.y + 10.0, 38.0, 28.0), f);
                r.x + 58.0
            }
            _ => r.x + 14.0,
        };
        let room = r.x + r.w - left - 12.0;
        c.text(["Left", "Right"][i], rect(left, r.y + 5.0, room, 17.0), Regular, 11.0, Left, c.t.ink(FAINT + 0.06));
        let text = file.as_ref().map_or("Choose a file".to_string(), |f| name(f));
        c.text(&text, rect(left, r.y + 21.0, room, 21.0), Medium, 13.0, Left, c.t.ink(if file.is_some() { TEXT } else { DIM }));
    }
    let (mx, my) = (x + w / 2.0, y + 24.0);
    let ready = s.paired();
    let hover = hits.add(rect(mx - 18.0, my - 18.0, 36.0, 36.0), Hit::Swap) && ready;
    let warm = c.ease_on("swap", hover);
    let (fill, ink) = if ready { (c.t.accent.mix(c.t.ink, 0.15 * warm), c.t.accent.contrast()) } else { (c.t.ink(0.10), c.t.ink(FAINT)) };
    c.circle(mx, my, 17.0 + warm, fill);
    let d = 6.0 + warm;
    for (up, way) in [(-3.5, 1.0f32), (3.5, -1.0)] {
        c.lines(&[(mx - d, my + up), (mx + d, my + up)], 1.6, ink);
        c.lines(&[(mx + way * (d - 3.0), my + up - 3.0), (mx + way * d, my + up), (mx + way * (d - 3.0), my + up + 3.0)], 1.6, ink);
    }

    let top = y + 58.0;
    let drop = rect(x, top, w, (c.h - 32.0 - top).max(116.0));
    c.fill(drop, c.t.radius, c.t.base.mix(c.t.ink, 0.03).alpha(c.t.panel));
    c.stroke(drop, c.t.radius, c.t.ink(0.07));
    stage(c, s, hits, drop.inset(12.0, 12.0));
    status_line(c, s, hits, rect(x, drop.y + drop.h + 3.0, w, 26.0));
}

/// An empty place that waits for files.
fn invite(c: &mut Canvas, r: Rect, text: &str, hover: bool) {
    let top = r.y + (r.h - 100.0) / 2.0;
    drop_icon(c, r.x + r.w / 2.0, top, if hover { c.t.accent.mix(c.t.ink, 0.35) } else { c.t.ink(DIM) });
    c.text(text, rect(r.x, top + 52.0, r.w, 24.0), Medium, 15.0, Center, c.t.ink(TEXT));
    c.text("or click to choose", rect(r.x, top + 76.0, r.w, 20.0), Regular, 12.5, Center, c.t.ink(FAINT));
}

/// The files themselves and the buttons below them.
fn stage(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    const ROW: f32 = 34.0;
    let view = rect(r.x, r.y, r.w, (r.h - ROW - 10.0).max(40.0));
    if s.paired() {
        // The large preview covers this one, or it shows through.
        let kept = s.large.then(|| std::mem::take(&mut s.lens));
        panel::shot(c, s, hits, view, true);
        if let Some(kept) = kept {
            s.lens = kept;
        }
    } else {
        let half = (view.w - 12.0) / 2.0;
        let place = |side: usize| rect(view.x + side as f32 * (half + 12.0), view.y, half, view.h);
        panel::shot(c, s, hits, place(s.alone), false);
        let free = place(1 - s.alone);
        let hover = hits.add(free, Hit::AddFiles);
        c.fill(free, small_radius(c), c.t.ink(if hover { 0.08 } else { 0.03 }));
        invite(c, free, "Drop the second file here", hover);
    }

    let y = r.y + r.h - ROW;
    let mut end = r.x + r.w;
    end -= button(c, hits, end, y + 2.0, "Clear", Hit::ClearFiles) + 8.0;
    if !s.paired() {
        return;
    }
    let sound = s.sounds();
    if !sound {
        icon_button(c, hits, rect(end - 34.0, y + 2.0, 34.0, 30.0), glyph::EXPAND, 13.0, Hit::Large(true));
        end -= 42.0;
        // In a narrow window the time or page matters more. The mouse wheel still zooms.
        let slides = s.pair_lengths().is_some_and(|(seconds, pages)| seconds > 0.0 || pages > 1);
        if !slides || r.w > 440.0 {
            editor::zoom(c, s, hits, end, y);
            end -= editor::ZOOM + 14.0;
        }
    }
    let mut x = r.x;
    if s.play_length() > 0.0 {
        panel::play_button(c, s, hits, rect(x, y + 3.0, 36.0, 28.0));
        x += 46.0;
        if end - x > 370.0 {
            panel::volume(c, s, hits, end, y + 3.0);
            end -= panel::VOLUME + 10.0;
        }
        if s.compares_sound() && !s.same_sound && end - x > 260.0 {
            let items = panel::hear(s);
            end -= segments_width(c, &items);
            segmented(c, hits, end, y + 2.0, &items);
            end -= 14.0;
        }
    }
    if end - x > 130.0 {
        panel::place_slider(c, s, hits, x, y + 2.0, end - x);
    }
}

/// Two sounds, one above the other, on the same time.
pub fn waves(c: &mut Canvas, s: &State, hits: &mut Hits, view: Rect) {
    let Some((seconds, _)) = s.pair_lengths() else {
        return c.text("Loading...", view, Regular, 13.0, Center, c.t.ink(FAINT));
    };
    let high = ((view.h - 12.0) / 2.0).min(240.0);
    let top = view.y + (view.h - high * 2.0 - 12.0) / 2.0;
    for (i, wave) in [&s.wave, &s.wave_after].into_iter().enumerate() {
        let r = rect(view.x, top + i as f32 * (high + 12.0), view.w, high);
        let heard = s.hear_after == (i == 1);
        let ink = c.t.ink(if heard { TEXT } else { DIM });
        c.text(&labels(s, i)[0], rect(r.x + 2.0, r.y, r.w - 4.0, 22.0), Medium, 12.5, Left, ink);
        let r = rect(r.x, r.y + 24.0, r.w, r.h - 24.0);
        let own = s.facts.get(&s.files[i]).map_or(seconds, |f| f.seconds);
        match wave.as_ref().filter(|w| w.0 == s.files[i]) {
            Some((_, all)) if !all.is_empty() => {
                // The longer one ends where the other one does.
                let part = ((all.len() as f64 * seconds / own.max(0.001)).ceil() as usize).clamp(1, all.len());
                panel::wave(c, s, hits, r, &all[..part], seconds);
            }
            Some(_) => c.text("No preview", r, Regular, 13.0, Center, c.t.ink(FAINT)),
            None => c.text("Loading...", r, Regular, 13.0, Center, c.t.ink(FAINT)),
        }
    }
}

/// The facts of both files next to each other. Returns where they end.
/// The name of a fact has its own line, so that both values have room in a narrow panel.
pub fn table(c: &mut Canvas, s: &State, x: f32, mut y: f32, w: f32) -> f32 {
    if s.files.is_empty() {
        c.paragraph("Add two pictures, videos, PDFs or sounds to see them next to each other.", rect(x, y, w, 60.0), 12.5, c.t.ink(FAINT));
        return y + 63.0;
    }
    if let Some(text) = sentence(s) {
        let high = c.paragraph_height(&text, w - 24.0, 13.0).ceil();
        let r = rect(x, y, w, high + 62.0);
        c.fill(r, small_radius(c), c.t.accent.alpha(0.12));
        c.paragraph(&text, rect(x + 12.0, y + 9.0, w - 24.0, high + 2.0), 13.0, c.t.ink(TEXT));
        // Both sizes as bars.
        let most = s.sizes.iter().take(2).max().copied().unwrap_or(1).max(1) as f32;
        for (i, name) in ["Left", "Right"].into_iter().enumerate() {
            let line = y + high + 17.0 + i as f32 * 19.0;
            c.text(name, rect(x + 12.0, line, 40.0, 16.0), Regular, 11.0, Left, c.t.ink(DIM));
            let bar = rect(x + 50.0, line + 5.0, w - 62.0, 6.0);
            c.fill(bar, 3.0, c.t.ink(0.08));
            let part = c.ease((i, "side size"), s.sizes[i] as f32 / most);
            c.fill(rect(bar.x, bar.y, (bar.w * part).max(6.0), 6.0), 3.0, if i == 0 { c.t.ink(0.4) } else { c.t.accent.alpha(1.0) });
        }
        y += r.h + 12.0;
    }
    let each = (w - 12.0) / 2.0;
    let left = |i: usize| x + i as f32 * (each + 12.0);
    for i in 0..2 {
        c.text(["Left", "Right"][i], rect(left(i), y, each, 22.0), Medium, 12.5, Left, c.t.ink(if s.on_side(i).is_some() { TEXT } else { FAINT }));
    }
    y += 26.0;
    for (title, values) in rows(s) {
        c.text(title, rect(x, y, w, 18.0), Regular, 11.5, Left, c.t.ink(FAINT + 0.06));
        y += 18.0;
        // What is the same on both sides steps back.
        let same = s.paired() && values[0] == values[1];
        let mut high: f32 = 19.0;
        if same && c.measure(&values[0], Regular, 12.5) > each {
            // The same long value stands there once.
            c.text(&values[0], rect(x, y, w, 19.0), Regular, 12.5, Left, c.t.ink(DIM));
        } else {
            for (i, value) in values.iter().enumerate().filter(|v| s.on_side(v.0).is_some()) {
                let text = match value.as_str() {
                    "" if title == "Audio" => "None",
                    "" => "Unknown",
                    text => text,
                };
                let ink = c.t.ink(if same || value.is_empty() { DIM } else { TEXT });
                let tall = if c.measure(text, Regular, 12.5) > each { c.paragraph_height(text, each, 12.5).ceil() } else { 19.0 };
                c.paragraph(text, rect(left(i), y, each, tall + 2.0), 12.5, ink);
                high = high.max(tall);
            }
        }
        y += high + 7.0;
    }
    y
}

/// How two numbers differ, such as "twice as large" or "15% larger". Nothing if they are nearly the same.
fn times(more: f64, less: f64, word: &str) -> Option<String> {
    let part = more / less.max(1e-9);
    match part {
        _ if less <= 0.0 || part < 1.01 => None,
        _ if part < 1.95 => Some(format!("{}% {word}", ((part - 1.0) * 100.0).round())),
        _ if part < 10.0 => Some(format!("{} times {word}", (part * 10.0).round() / 10.0)),
        _ => Some(format!("{} times {word}", part.round())),
    }
}

/// The main differences in one or two sentences.
fn sentence(s: &State) -> Option<String> {
    if !s.paired() {
        return None;
    }
    let sizes = [s.sizes.first().copied()? as f64, s.sizes.get(1).copied()? as f64];
    let of = |i: usize| ["Left", "Right"][i];
    let large = (sizes[1] > sizes[0]) as usize;
    let weight = times(sizes[large], sizes[1 - large], "larger").map(|t| format!("{} is {t}.", of(large)));
    let mut parts = vec![weight.unwrap_or("Both files have about the same size.".into())];
    if let Some([a, b]) = s.pair_facts() {
        let points = [a, b].map(|f| f.size.0 as f64 * f.size.1 as f64);
        let many = (points[1] > points[0]) as usize;
        if points[0] > 0.0 && points[1] > 0.0 {
            parts.push(times(points[many], points[1 - many], "more pixels").map_or("Both have the same number of pixels.".into(), |t| format!("{} has {t}.", of(many))));
        } else if a.pages != b.pages && a.pages.min(b.pages) > 0 {
            parts.push(format!("Left has {} pages and right has {}.", a.pages, b.pages));
        }
    }
    Some(parts.join(" "))
}

/// The name of a fact, and its value for both files.
type Row = (&'static str, [String; 2]);

fn rows(s: &State) -> Vec<Row> {
    let mut all: Vec<Row> = vec![("Type", Default::default()), ("Size", Default::default())];
    for (n, file) in s.files.iter().enumerate().take(2) {
        let i = if s.files.len() == 1 { s.alone } else { n };
        all[0].1[i] = detect(file).map_or(String::new(), |f| f.name.to_string());
        all[1].1[i] = file_size(s.sizes.get(n).copied().unwrap_or(0));
        let Some(facts) = s.facts.get(file) else { continue };
        for (title, value) in &facts.rows {
            let at = all.iter().position(|r| r.0 == *title).unwrap_or_else(|| {
                all.push((title, Default::default()));
                all.len() - 1
            });
            all[at].1[i] = value.clone();
        }
    }
    all
}

/// A page or second of both files.
type Moment = (PathBuf, f64, PathBuf, f64);
/// How often a difference counts in the picture.
const STRENGTHS: [u32; 3] = [4, 16, 64];

/// The colors and the differences of two pictures.
pub struct Eye {
    /// The chosen point, as a part of the left picture.
    pub spot: Option<(f32, f32)>,
    /// The mouse button went down on the picture and has not moved.
    pub taps: bool,
    /// The side whose color was copied last.
    pub copied: Option<usize>,
    pub diff: Option<(Moment, Option<Diff>)>,
    /// The picture shows the differences.
    pub shows: bool,
    pub strength: usize,
    /// That picture in two sizes.
    pub heat: Option<((Moment, usize, Color), [Pixels; 2])>,
}

impl Default for Eye {
    fn default() -> Self {
        Eye { spot: None, taps: false, copied: None, diff: None, shows: false, strength: 1, heat: None }
    }
}

/// Where the second picture stands. With another shape it fits inside the place of the first one.
pub fn second(a: &Pixels, b: &Pixels, place: Rect) -> Rect {
    if differ::same_shape((a.w, a.h), (b.w, b.h)) {
        return place;
    }
    let own = b.w as f32 / b.h.max(1) as f32;
    let w = place.w.min(place.h * own);
    rect(place.x + (place.w - w) / 2.0, place.y + (place.h - w / own) / 2.0, w, w / own)
}

/// Black where both are the same. A difference goes over the accent color to white.
fn paint(map: &Map, strength: u32, accent: Color) -> Pixels {
    let (black, white) = (Color::rgb(0), Color::rgb(0xFF_FFFF));
    let table: Vec<u32> = (0..256u32)
        .map(|v| {
            let k = (v * strength).min(255) as f32 / 255.0;
            let color = if k < 0.5 { black.mix(accent, k * 2.0) } else { accent.mix(white, k * 2.0 - 1.0) };
            let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
            0xFF00_0000 | part(color.0) << 16 | part(color.1) << 8 | part(color.2)
        })
        .collect();
    Pixels { w: map.w, h: map.h, pixels: std::sync::Arc::new(map.values.iter().map(|v| table[*v as usize]).collect()) }
}

/// Shows the differences instead of the pictures. Returns false if that view is closed or not ready.
pub fn differences(c: &mut Canvas, s: &State, hits: &mut Hits, lens: &Lens, large: bool) -> bool {
    let Some(heat) = s.eye.heat.as_ref().filter(|h| s.eye.shows && s.playing.is_none() && Some(&h.0.0) == s.moment().as_ref()) else { return false };
    let wide = lens.place.w * c.scale();
    let picture = &heat.1[(wide < heat.1[0].w as f32 * 0.6) as usize];
    c.picture_pixels(picture, lens.place, lens.shown, lens.shown, small_radius(c), wide >= picture.w as f32 * 2.0);
    // Black on a dark window needs an edge.
    c.stroke(lens.shown, small_radius(c), c.t.ink(0.14));
    if large {
        hits.add(lens.shown, Hit::Look);
    }
    mark(c, s, hits, lens);
    true
}

/// The chosen point on the picture. Without the panel, its colors stand next to it.
pub fn mark(c: &mut Canvas, s: &State, hits: &Hits, lens: &Lens) {
    let Some(spots) = s.spots(lens, hits.hover == Hit::Look) else { return };
    let (x, y) = (lens.place.x + spots[0].0 * lens.place.w, lens.place.y + spots[0].1 * lens.place.h);
    let v = lens.shown;
    if !v.contains(x, y) {
        return;
    }
    if s.eye.spot.is_some() {
        c.ring(x, y, 7.0, 3.5, BLACK.alpha(0.5));
        c.ring(x, y, 7.0, 1.5, WHITE);
    }
    if s.details_shown && !s.large {
        return;
    }
    let colors = s.colors_of(spots);
    let (w, h) = (190.0, 30.0);
    let at = |from: f32, start: f32, room: f32, size: f32| if from + 14.0 + size > start + room { from - 14.0 - size } else { from + 14.0 };
    let r = rect(at(x, v.x, v.w, w).max(v.x), at(y, v.y, v.h, h).max(v.y), w, h);
    c.fill(r, 6.0, BLACK.alpha(0.78));
    for (i, color) in colors.into_iter().enumerate() {
        let left = r.x + 8.0 + i as f32 * 92.0;
        if let Some(color) = color {
            c.fill(rect(left, r.y + 8.0, 14.0, 14.0), 3.0, Color::rgb(solid(color)));
        }
        let text = color.map_or("None".into(), hex);
        c.text(&text, rect(left + 20.0, r.y, 70.0, r.h), Regular, 11.5, Left, WHITE.alpha(0.94));
    }
}

/// The color without its transparency.
fn solid(color: u32) -> u32 {
    let a = color >> 24;
    let part = |shift: u32| ((color >> shift & 255) * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) << shift;
    part(16) | part(8) | part(0)
}

pub fn hex(color: u32) -> String {
    format!("#{:06X}", solid(color))
}

/// How much the eye sees of the difference between two colors.
fn verdict(a: u32, b: u32) -> &'static str {
    match differ::distance(a, b) {
        _ if a == b => "The same color",
        d if d < 1.0 => "Not visible",
        d if d < differ::VISIBLE => "Hardly visible",
        d if d < 10.0 => "Slightly visible",
        _ => "Clearly visible",
    }
}

/// The colors of both files at one point, with the pixels around it. Returns where they end.
pub fn colors(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32) -> f32 {
    c.text("Color at a point", rect(x, y, w, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
    if s.eye.spot.is_some() {
        let r = rect(x + w - 24.0, y + 1.0, 24.0, 24.0);
        icon_button(c, hits, r, glyph::CLOSE, 9.0, Hit::DropSpot);
    }
    y += 32.0;
    let each = (w - 12.0) / 2.0;
    let spots = s.spots(&s.lens, hits.hover == Hit::Look);
    let colors = spots.map_or([None; 2], |p| s.colors_of(p));
    let both = s.both_pictures();
    // Both sides show the same part. One pixel of the smaller picture is 8 wide.
    let fewest = both.iter().flatten().map(|p| p.w).min().unwrap_or(1) as f32;
    let radius = small_radius(c);
    for i in 0..2 {
        let left = x + i as f32 * (each + 12.0);
        let r = rect(left, y, each, 72.0);
        c.fill(r, radius, c.t.ink(0.05));
        if let (Some(p), Some(at), Some(color)) = (both[i], spots.map(|s| s[i]), colors[i]) {
            let mut wide = fewest * 8.0;
            if let [Some(a), Some(b)] = both
                && i == 1
            {
                // A picture of another shape has its own width.
                let place = rect(0.0, 0.0, a.w as f32, a.h as f32);
                wide = fewest * 8.0 * second(a, b, place).w / place.w;
            }
            let high = wide * p.h as f32 / p.w as f32;
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let place = rect(cx - at.0 * wide, cy - at.1 * high, wide, high);
            let (l, t) = (r.x.max(place.x), r.y.max(place.y));
            let cut = rect(l, t, (r.x + r.w).min(place.x + wide) - l, (r.y + r.h).min(place.y + high) - t);
            if cut.w > 0.5 && cut.h > 0.5 {
                c.picture_pixels(p, place, r, cut, radius, true);
            }
            c.ring(cx, cy, 6.0, 3.0, BLACK.alpha(0.45));
            c.ring(cx, cy, 6.0, 1.5, WHITE);
            let row = rect(left, y + 78.0, each, 24.0);
            let hover = s.eye.spot.is_some() && hits.add(row, Hit::CopyColor(i));
            c.fill(rect(left, row.y + 4.0, 16.0, 16.0), 4.0, Color::rgb(solid(color)));
            c.stroke(rect(left, row.y + 4.0, 16.0, 16.0), 4.0, c.t.ink(0.2));
            let text = if hover && s.eye.copied == Some(i) { "Copied".into() } else { hex(color) };
            c.text(&text, rect(left + 23.0, row.y, each - 23.0, 24.0), Medium, 12.5, Left, c.t.ink(TEXT));
            let v = solid(color);
            let parts = format!("{}, {}, {}", v >> 16, v >> 8 & 255, v & 255);
            c.text(&parts, rect(left, y + 101.0, each, 18.0), Regular, 11.5, Left, c.t.ink(DIM));
        } else {
            let text = if spots.is_some() { "Nothing here" } else { "" };
            c.text(text, r, Regular, 11.5, Center, c.t.ink(FAINT));
        }
    }
    // The height stays, so that nothing below moves with the mouse.
    let hint = rect(x, y + 124.0, w, 34.0);
    match colors {
        [Some(a), Some(b)] => {
            fact(c, x, hint.y, w, "Difference", verdict(a, b));
            let n = differ::apart(a, b);
            fact(c, x, hint.y + 22.0, w, "Largest difference", &format!("{n} of 255"));
        }
        _ => c.paragraph("Point at the picture to read its colors. Click to keep a point.", rect(x, y + 82.0, w, 60.0), 12.5, c.t.ink(FAINT)),
    }
    y + 170.0
}

fn fact(c: &mut Canvas, x: f32, y: f32, w: f32, name: &str, value: &str) {
    c.text(name, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(FAINT + 0.06));
    let room = w - c.measure(name, Regular, 12.5) - 10.0;
    c.text(value, rect(x + w - room, y, room, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
}

/// A part of all pixels. Only all of them are 100%, and only none are 0%.
fn percent(part: u64, all: u64) -> String {
    let p = part as f64 * 100.0 / all.max(1) as f64;
    match part {
        0 => "0%".into(),
        _ if part == all => "100%".into(),
        _ if p < 0.1 => "Under 0.1%".into(),
        _ => format!("{:.1}%", p.min(99.9)),
    }
}

/// How much the whole pictures differ, and the buttons for that view. Returns where it ends.
pub fn measured(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32) -> f32 {
    c.text("What differs", rect(x, y, w, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
    y += 32.0;
    let text = match s.measured() {
        Some(Some(d)) => {
            y += choices(c, hits, x, y, w, &[("Line", !s.eye.shows, Hit::Differences(false)), ("Differences", s.eye.shows, Hit::Differences(true))]) + 8.0;
            if s.eye.shows {
                let names = STRENGTHS.map(|k| format!("{k}x"));
                let items: Vec<_> = names.iter().enumerate().map(|(i, n)| (n.as_str(), s.eye.strength == i, Hit::Strength(i))).collect();
                let wide = segments_width(c, &items);
                c.text("Strength", rect(x, y, w - wide, 30.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
                segmented(c, hits, x + w - wide, y, &items);
                y += 38.0;
            }
            let all = d.w as u64 * d.h as u64;
            fact(c, x, y, w, "Exactly the same", &percent(d.same, all));
            fact(c, x, y + 23.0, w, "Visibly different", &percent(d.visible, all));
            fact(c, x, y + 46.0, w, "Largest difference", &format!("{} of 255", d.largest));
            fact(c, x, y + 69.0, w, "Compared at", &format!("{} x {}", d.w, d.h));
            return y + 94.0;
        }
        Some(None) if s.both_pictures().iter().all(Option::is_some) => "The files have different shapes, so only the colors of a point can be compared.",
        Some(None) => "Nothing to compare here.",
        None if s.playing.is_some() => "Stop the video to measure the differences.",
        None if s.after.as_ref().is_some_and(|a| a.2.is_none()) => "Nothing to compare here.",
        None => "Measuring...",
    };
    c.paragraph(text, rect(x, y, w, 54.0), 12.5, c.t.ink(FAINT));
    y + 54.0
}

/// Why one side has no picture.
pub fn missing(s: &State, i: usize) -> String {
    let page = s.place() as u32 + 1;
    let facts = s.files.get(i).and_then(|f| s.facts.get(f));
    match facts {
        Some(f) if f.pages > 0 && page > f.pages => format!("No page {page} here"),
        Some(f) if f.seconds > 0.0 && s.place() > f.seconds => format!("Ends at {}", clock(f.seconds)),
        _ => "No preview".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Tool;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_new_file_finds_its_place() {
        let two = paths(&["a.png", "b.jpg"]);
        assert_eq!(join(&[], paths(&["a.png"]), None, 0), Ok(paths(&["a.png"])));
        assert_eq!(join(&two[..1], paths(&["c.webp"]), None, 0), Ok(paths(&["a.png", "c.webp"])));
        assert_eq!(join(&two, paths(&["c.webp"]), None, 0), Ok(paths(&["a.png", "c.webp"])));
        assert_eq!(join(&two, paths(&["c.webp"]), Some(0), 0), Ok(paths(&["c.webp", "b.jpg"])));
        assert_eq!(join(&two, paths(&["c.mp4", "d.mp4"]), Some(0), 0), Ok(paths(&["c.mp4", "d.mp4"])));
        assert_eq!(join(&two, paths(&["c.mp4"]), None, 0), Err(KINDS));
        // A single file can stand on the right.
        assert_eq!(join(&two[..1], paths(&["c.webp"]), None, 1), Ok(paths(&["c.webp", "a.png"])));
        assert_eq!(join(&two[..1], paths(&["c.webp"]), Some(1), 1), Ok(paths(&["c.webp"])));
        assert_eq!(join(&two[..1], paths(&["c.webp"]), Some(1), 0), Ok(paths(&["a.png", "c.webp"])));
        assert!(join(&two[..1], paths(&["a.png"]), None, 0).is_err());
        assert!(join(&two[..1], paths(&["a.zip"]), None, 0).is_err());
    }

    #[test]
    fn only_two_files_of_one_kind_stay() {
        let mut s = State::new(Default::default());
        s.set_files(paths(&["a.png", "b.pdf", "c.jpg", "d.jpg"]));
        s.set_tool(Tool::Compare);
        assert_eq!(s.files, paths(&["a.png", "c.jpg"]));
        // The second file stands where a new file would.
        assert_eq!(s.made, [Some(PathBuf::from("c.jpg")), None]);
        assert!(s.can_compare() && !s.can_start());
        // The other tools get all files back, and nothing counts as their result.
        s.set_tool(Tool::Convert);
        assert_eq!(s.files.len(), 4);
        assert!(s.made.iter().all(Option::is_none));
    }

    #[test]
    fn facts_stand_side_by_side() {
        let mut s = State::new(Default::default());
        s.set_tool(Tool::Compare);
        s.set_files(paths(&["a.mp4", "b.mkv"]));
        let facts = |rows: &[(&'static str, &str)], seconds| Facts { rows: rows.iter().map(|r| (r.0, r.1.to_string())).collect(), seconds, ..Default::default() };
        s.facts.insert("a.mp4".into(), facts(&[("Video", "H.264")], 9.0));
        s.facts.insert("b.mkv".into(), facts(&[("Video", "AV1"), ("Audio", "Opus")], 7.0));
        let all = rows(&s);
        assert_eq!(all[2..], [("Video", ["H.264".into(), "AV1".into()]), ("Audio", [String::new(), "Opus".into()])]);
        assert_eq!((s.pair_lengths(), s.play_length()), (Some((7.0, 0)), 7.0));
    }

    #[test]
    fn differences_in_words() {
        assert_eq!(times(150.0, 100.0, "larger").unwrap(), "50% larger");
        assert_eq!(times(250.0, 100.0, "larger").unwrap(), "2.5 times larger");
        assert_eq!(times(1604.0, 100.0, "larger").unwrap(), "16 times larger");
        assert!(times(100.5, 100.0, "larger").is_none() && times(5.0, 0.0, "larger").is_none());
    }

    #[test]
    fn each_box_takes_one_file() {
        let mut s = State::new(Default::default());
        s.set_tool(Tool::Compare);
        assert_eq!((s.most_files(), s.kind_wanted()), (2, None));
        s.side = Some(1);
        assert_eq!(s.most_files(), 1);
        s.add_files(paths(&["b.jpg"]));
        // The file stands where the user put it.
        assert_eq!((s.on_side(0), s.on_side(1)), (None, Some(&PathBuf::from("b.jpg"))));
        assert_eq!((s.most_files(), s.kind_wanted()), (1, Some(Pair::Picture)));
        s.add_files(paths(&["a.png"]));
        assert_eq!(s.files, paths(&["a.png", "b.jpg"]));
        assert_eq!((s.most_files(), s.kind_wanted()), (2, None));
    }

    #[test]
    fn colors_and_parts() {
        assert_eq!((hex(0xFF12_ABFF), hex(0x8040_0000), hex(0)), ("#12ABFF".into(), "#800000".into(), "#000000".into()));
        assert_eq!([percent(0, 9), percent(9, 9), percent(1, 10_000), percent(99_999, 100_000)], ["0%", "100%", "Under 0.1%", "99.9%"]);
        assert_eq!((verdict(0xFF80_8080, 0xFF80_8080), verdict(0xFF80_8080, 0xFF81_8080), verdict(0xFF00_0000, 0xFFFF_FFFF)), ("The same color", "Not visible", "Clearly visible"));
    }
}
