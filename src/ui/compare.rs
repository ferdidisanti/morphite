//! Compare: two files of the same kind with a line between them. It makes no file. The second file takes the place
//! that the new file of a conversion has in the preview.

use super::editor;
use super::gfx::{Align::*, Canvas, Font::*, Rect, rect};
use super::panel;
use super::state::{Hit, State, file_size};
use super::view::*;
use crate::engine::preview::{Facts, clock};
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

/// The files after new ones arrive, or why they cannot come in. `side` is the place that the user wants to fill.
pub fn join(old: &[PathBuf], new: Vec<PathBuf>, side: Option<usize>) -> Result<Vec<PathBuf>, &'static str> {
    let mut all = old.to_vec();
    let [one] = &new[..] else {
        if let (1, Some(first)) = (old.len(), new.iter().find(|f| pair_of(f).is_some())) {
            // Two new files take the place of a single one.
            return Ok(new.iter().filter(|f| pair_of(f) == pair_of(first)).cloned().collect());
        }
        return Ok(new);
    };
    match side.filter(|s| *s < all.len()) {
        Some(s) => all[s] = one.clone(),
        // A third file takes the place of the second one.
        None if all.len() > 1 => all[1] = one.clone(),
        None => all.push(one.clone()),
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
    let some = !s.files.is_empty();
    // Two pictures side by side deserve all the room.
    let w = (area.w - 48.0).min(if some { 1500.0 } else { 580.0 });
    let x = (area.x + (area.w - w) / 2.0).round();
    let bar = 62.0;
    let fixed = bar + 12.0 + 32.0;
    let room = c.h - TITLE_HEIGHT - fixed - 8.0;
    let title = !some;
    let drop_h = if some { room.max(116.0) } else { (room - 66.0).clamp(116.0, 168.0) };
    let total = fixed + drop_h + if title { 66.0 } else { 0.0 };
    let mut y = ((c.h - total) / 2.0).max(TITLE_HEIGHT).round();
    if title {
        c.text("What should we compare?", rect(x, y, w, 46.0), Regular, 28.0, Center, c.t.ink(TEXT));
        y += 66.0;
    }

    // The sentence: Compare [file] with [file].
    let line = rect(x, y, w, bar);
    super::view::panel(c, line, 0.05);
    let word = |c: &mut Canvas, x: f32, text: &str| {
        let w = c.measure(text, Regular, 15.0);
        c.text(text, rect(x, y + 14.0, w + 4.0, 34.0), Regular, 15.0, Left, c.t.ink(DIM));
        w + 10.0
    };
    let with = c.measure("with", Regular, 15.0) + 20.0;
    let from = x + 18.0 + word(c, x + 18.0, "Compare");
    let each = ((x + w - 62.0 - from - with) / 2.0).max(40.0);
    for i in 0..2 {
        let r = rect(from + i as f32 * (each + with), y + 14.0, each, 34.0);
        if i == 1 {
            word(c, r.x - with + 10.0, "with");
        }
        let file = s.files.get(i);
        let hover = hits.add(r, Hit::Side(i));
        c.fill(r, small_radius(c), c.t.ink(if hover { 0.14 } else { 0.085 }));
        let text = file.map_or("Choose a file".to_string(), |f| name(f));
        c.text(&text, rect(r.x + 12.0, r.y, r.w - 24.0, r.h), Medium, 14.0, Left, c.t.ink(if file.is_some() { TEXT } else { DIM }));
    }
    let go = rect(x + w - 48.0, y + 14.0, 34.0, 34.0);
    let ready = s.paired();
    let hover = hits.add(go, Hit::Swap) && ready;
    let (fill, ink) = match ready {
        true => (if hover { c.t.accent.mix(c.t.ink, 0.15) } else { c.t.accent }, c.t.accent.contrast()),
        false => (c.t.ink(0.10), c.t.ink(FAINT)),
    };
    c.circle(go.x + 17.0, go.y + 17.0, 17.0, fill);
    c.icon(glyph::CONVERT, go, 15.0, ink);
    y += bar + 12.0;

    let drop = rect(x, y, w, drop_h);
    let hover = !some && hits.add(drop, Hit::AddFiles);
    c.fill(drop, c.t.radius, c.t.base.mix(c.t.ink, if hover { 0.08 } else { 0.035 }).alpha(c.t.panel));
    c.dashes(drop, c.t.radius, if hover { c.t.accent } else { c.t.ink(0.24) });
    if some {
        stage(c, s, hits, drop.inset(12.0, 12.0));
    } else {
        invite(c, drop, "Drop two files here", hover);
    }
    status_line(c, s, hits, rect(x, y + drop_h + 6.0, w, 26.0));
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
        panel::shot(c, s, hits, rect(view.x, view.y, half, view.h), false);
        let free = rect(view.x + half + 12.0, view.y, half, view.h);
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
pub fn table(c: &mut Canvas, s: &State, x: f32, mut y: f32, w: f32) -> f32 {
    if s.files.is_empty() {
        c.paragraph("Add two pictures, videos, PDFs or sounds to see them next to each other.", rect(x, y, w, 60.0), 12.5, c.t.ink(FAINT));
        return y + 63.0;
    }
    let rows = rows(s);
    let label = 74.0;
    let each = (w - label - 8.0) / 2.0;
    let place = |i: usize, y: f32| rect(x + label + i as f32 * (each + 8.0), y, each, 22.0);
    for (i, head) in ["Left", "Right"].into_iter().enumerate().take(s.files.len()) {
        c.text(head, place(i, y), Medium, 12.5, Right, c.t.ink(TEXT));
    }
    y += 26.0;
    for (title, values) in rows {
        c.text(title, rect(x, y, label, 22.0), Regular, 12.5, Left, c.t.ink(FAINT + 0.06));
        // What is the same on both sides steps back.
        let same = s.files.len() == 2 && values[0] == values[1];
        // Without room next to each other, the values take two lines.
        let wide = values.iter().any(|v| c.measure(v, Regular, 12.5) > each);
        // The same long value stands there once.
        let lines = if wide && same { 1 } else { s.files.len() };
        for (i, value) in values.iter().enumerate().take(lines) {
            let text = if value.is_empty() { "None" } else { value };
            let ink = c.t.ink(if same || value.is_empty() { DIM } else { TEXT });
            let r = if wide { rect(x + label, y + i as f32 * 19.0, w - label, 22.0) } else { place(i, y) };
            c.text(text, r, Regular, 12.5, Right, ink);
        }
        y += if wide && lines == 2 { 44.0 } else { 23.0 };
    }
    y
}

/// The name of a fact, and its value for both files.
type Row = (&'static str, [String; 2]);

fn rows(s: &State) -> Vec<Row> {
    let mut all: Vec<Row> = vec![("Type", Default::default()), ("Size", Default::default())];
    for (i, file) in s.files.iter().enumerate().take(2) {
        all[0].1[i] = detect(file).map_or(String::new(), |f| f.name.to_string());
        all[1].1[i] = file_size(s.sizes.get(i).copied().unwrap_or(0));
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
        assert_eq!(join(&[], paths(&["a.png"]), None), Ok(paths(&["a.png"])));
        assert_eq!(join(&two[..1], paths(&["c.webp"]), None), Ok(paths(&["a.png", "c.webp"])));
        assert_eq!(join(&two, paths(&["c.webp"]), None), Ok(paths(&["a.png", "c.webp"])));
        assert_eq!(join(&two, paths(&["c.webp"]), Some(0)), Ok(paths(&["c.webp", "b.jpg"])));
        assert_eq!(join(&two, paths(&["c.mp4", "d.mp4"]), Some(0)), Ok(paths(&["c.mp4", "d.mp4"])));
        assert_eq!(join(&two, paths(&["c.mp4"]), None), Err(KINDS));
        assert!(join(&two[..1], paths(&["a.png"]), None).is_err());
        assert!(join(&two[..1], paths(&["a.zip"]), None).is_err());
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
}
