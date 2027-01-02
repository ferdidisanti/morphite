//! The files as pictures. Each one keeps its own shape, and the rows fill the width.

use super::editor;
use super::gfx::{Color, Align::*, Backdrop, Canvas, Font::*, Rect, rect};
use super::loader::Want;
use super::state::{Hit, Knob, Mark, State, file_size};
use super::view::*;
use crate::engine::merge::Kind;
use crate::engine::pages::Layout;
use crate::engine::preview::clock;
use crate::settings::Num;
use crate::formats::{Cat, Family, Fmt, detect};

const GAP: f32 = 12.0;
/// The name and the size below a picture.
const LABEL: f32 = 40.0;
/// A smaller picture is hard to recognize, so more files scroll instead.
const LOW: f32 = 104.0;
const HIGH: f32 = 560.0;

/// Places pictures in rows. `shapes` are width divided by height.
/// The pictures are as large as possible. Returns their places and the height of everything.
pub fn arrange(shapes: &[f32], w: f32, h: f32) -> (Vec<Rect>, f32) {
    let height = |rows: &[(usize, usize, f32)]| rows.iter().map(|r| r.2 + LABEL).sum::<f32>() + GAP * (rows.len().max(1) - 1) as f32;
    let mut size = (h - LABEL).clamp(LOW, HIGH);
    let mut rows = break_rows(shapes, w, size);
    while height(&rows) > h && size > LOW {
        size = (size - 8.0).max(LOW);
        rows = break_rows(shapes, w, size);
    }
    let total = height(&rows);
    let fits = total <= h + 0.5;
    let mut y = if fits { (h - total) / 2.0 } else { 0.0 };
    let mut places = vec![];
    for (from, to, tall) in rows {
        let used = shapes[from..to].iter().sum::<f32>() * tall + GAP * (to - from - 1) as f32;
        let mut x = if fits { (w - used) / 2.0 } else { 0.0 };
        for shape in &shapes[from..to] {
            places.push(rect(x, y, shape * tall, tall));
            x += shape * tall + GAP;
        }
        y += tall + LABEL + GAP;
    }
    (places, total)
}

/// Splits the pictures into rows of about the height `size`. Each row is `(first, end, height)`.
fn break_rows(shapes: &[f32], w: f32, size: f32) -> Vec<(usize, usize, f32)> {
    let tall = |from: usize, to: usize| (w - GAP * (to - from - 1) as f32) / shapes[from..to].iter().sum::<f32>();
    let mut rows = vec![];
    let mut from = 0;
    for i in 0..shapes.len() {
        let with = tall(from, i + 1);
        if with > size {
            continue;
        }
        // The row is full. The last picture stays if that changes the height less than moving it down.
        let without = if i > from { tall(from, i) } else { f32::MAX };
        if size - with > without - size && without < size * 1.4 {
            rows.push((from, i, without));
            from = i;
            if tall(from, i + 1) > size {
                continue;
            }
        }
        rows.push((from, i + 1, tall(from, i + 1)));
        from = i + 1;
    }
    if from < shapes.len() {
        rows.push((from, shapes.len(), size));
    }
    rows
}

/// The page that a file of a merge gets, unless it shares a sheet: the size of the paper, and of the picture on it.
fn paper(s: &State, i: usize) -> Option<((f32, f32), (f32, f32))> {
    if !s.merge() || s.merge_kind() != Some(Kind::Pages) {
        return None;
    }
    let layout = Layout::new(&s.settings);
    if s.sheet() > 1 {
        return None;
    }
    let size = |i: usize| {
        let (w, h) = s.facts.get(s.files.get(i)?)?.page;
        (w > 0.0 && h > 0.0).then_some(if s.part(i).1 % 2 == 1 { (h, w) } else { (w, h) })
    };
    let (w, h) = size(i)?;
    let (pw, ph, k) = layout.paper_for((w, h), size(0).map_or(w, |f| f.0));
    Some(((pw as f32, ph as f32), ((w * k) as f32, (h * k) as f32)))
}

/// The page of the merged PDF that stands for a file: where the file starts. Nothing if the file's own picture will do.
fn leaf(s: &State, i: usize) -> Option<(u32, usize)> {
    if !s.merge() || s.merge_kind() != Some(Kind::Pages) {
        return None;
    }
    let file = &s.files[i];
    let format = detect(file)?;
    let several = s.facts.get(file).is_some_and(|f| f.page.0 <= 0.0);
    // The own picture of a PDF has white paper.
    let white = format.family != Family::Pdf || s.file_paper(i) == 0xFF_FFFF;
    if white && s.sheet() <= 1 && has_picture(format) && s.part(i).0.is_empty() && !several && s.first_turn(i) == 0 {
        return None;
    }
    // The order can be new while the preview still has the old one.
    let d = s.draft.as_ref().filter(|d| d.problem.is_none())?;
    let j = d.order.iter().position(|f| f == file)?;
    Some((*d.starts.get(j)? as u32, j))
}

/// Draws the number that the first page of a file gets. The real one is too small to read here.
/// It turns with the page, so its place is the one on the page before the turn.
fn page_number(c: &mut Canvas, s: &State, i: usize, page: Rect, pw: f32, ph: f32) {
    let layout = Layout::new(&s.settings);
    if layout.numbers == 0 {
        return;
    }
    let start = s.draft.as_ref().and_then(|d| d.starts.get(d.order.iter().position(|f| *f == s.files[i])?)).copied();
    let text = format!("{}", start.unwrap_or(i as f64) as usize + 1);
    let turn = s.first_turn(i);
    let (fw, fh) = if turn % 2 == 1 { (ph, pw) } else { (pw, ph) };
    let spot = layout.number_spot((fw as f64, fh as f64), text.len());
    let k = page.w / pw;
    let size = (spot.size as f32 * k).max(9.5);
    let w = c.measure(&text, Medium, size) + 6.0;
    let h = size + 5.0;
    let wide = text.len() as f32 * spot.size as f32 * 0.556;
    let mut at = ((spot.x as f32 + wide / 2.0) / fw, 1.0 - (spot.up as f32 + spot.size as f32 * 0.35) / fh);
    for _ in 0..turn {
        at = (1.0 - at.1, at.0);
    }
    let x = page.x + at.0 * page.w - w / 2.0;
    let y = page.y + at.1 * page.h - h / 2.0;
    let r = rect(x.clamp(page.x + 4.0, page.x + page.w - w - 4.0), y.clamp(page.y + 4.0, page.y + page.h - h - 4.0), w, h);
    let paper = super::gfx::Color::rgb(s.file_paper(i));
    c.fill(r, 3.0, paper.alpha(0.85));
    c.text(&text, r, Medium, size, Center, paper.contrast().alpha(0.85));
}

/// Draws a page of the result for a file. On a shared sheet, the pages of the other files are pale.
fn sheet(c: &Canvas, s: &State, own: usize, b: &Backdrop, r: Rect, radius: f32) -> Rect {
    let page = c.rounded_picture(b, r, radius, 0);
    let cells = s.draft.as_ref().and_then(|d| d.cells.get(own)).filter(|_| s.sheet() > 1);
    if let Some(cells) = cells {
        c.fill(page, radius, WHITE.alpha(0.72));
        for [x, y, w, h] in cells {
            let cell = rect(page.x + x * page.w, page.y + y * page.h, w * page.w, h * page.h);
            c.picture_part(b, page, page, cell, 0.0);
            c.stroke(cell, 1.0, c.t.accent);
        }
    }
    c.stroke(page, radius, c.t.ink(0.14));
    page
}

/// The quarter turns of a file, which only Merge has.
fn turn(s: &State, i: usize) -> i32 {
    if s.merge() && s.merge_kind() != Some(Kind::Audio) { s.part(i).1 } else { 0 }
}

/// Draws the picture of a file as it goes into the new file: turned, and on its paper. Returns its place.
fn picture(c: &mut Canvas, s: &State, i: usize, b: &Backdrop, r: Rect, radius: f32) -> Rect {
    let Some(((pw, ph), (w, h))) = paper(s, i) else { return c.rounded_picture(b, r, radius, turn(s, i)) };
    let k = (r.w / pw).min(r.h / ph);
    let page = rect(r.x + (r.w - pw * k) / 2.0, r.y + (r.h - ph * k) / 2.0, pw * k, ph * k);
    c.fill(page, radius, super::gfx::Color::rgb(s.file_paper(i)));
    let place = rect(page.x + (page.w - w * k) / 2.0, page.y + (page.h - h * k) / 2.0, w * k, h * k);
    let fills = place.w > page.w - 1.0 && place.h > page.h - 1.0;
    c.rounded_picture(b, place, if fills { radius } else { 0.0 }, turn(s, i));
    c.stroke(page, radius, c.t.ink(0.14));
    page_number(c, s, i, page, pw, ph);
    page
}

/// The shape of a tile. Very long pictures get a frame that leaves room for the name.
fn shape(s: &State, i: usize) -> f32 {
    let size = |p: u32| s.draft.as_ref().and_then(|d| d.sizes.get(p as usize)).copied();
    if let Some((w, h)) = leaf(s, i).filter(|l| s.leaves.contains_key(&l.0)).and_then(|l| size(l.0)) {
        return (w / h.max(1.0)).clamp(0.5, 3.4);
    }
    if let Some(((w, h), _)) = paper(s, i) {
        return (w / h).clamp(0.5, 3.4);
    }
    let file = &s.files[i];
    let thumb = s.thumbs.get(file).and_then(|t| t.1.as_ref()).map(|b| b.w as f32 / b.h.max(1) as f32);
    let known = thumb.or_else(|| s.facts.get(file).map(|f| f.ratio).filter(|r| *r > 0.0));
    let usual = || match detect(file).map(|f| f.cat) {
        Some(Cat::Image) => 1.3,
        Some(Cat::Video) => 1.6,
        Some(Cat::Audio | Cat::Archive) => 1.0,
        _ => 0.8,
    };
    let ratio = known.unwrap_or_else(usual);
    (if turn(s, i) % 2 == 1 { 1.0 / ratio } else { ratio }).clamp(0.5, 3.4)
}

/// True if the file can have a picture.
pub fn has_picture(f: Fmt) -> bool {
    matches!(f.family, Family::Image | Family::Video | Family::Audio | Family::Pdf)
}

/// The sizes to load, so that small changes of the window load nothing.
fn load_size(pixels: f32) -> u32 {
    [160, 240, 360, 540, 810].into_iter().find(|s| *s as f32 >= pixels).unwrap_or(1215)
}

pub fn gallery(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let shapes: Vec<f32> = (0..s.files.len()).map(|i| shape(s, i)).collect();
    // Keeps the scroll bar away from the pictures.
    let (places, total) = arrange(&shapes, area.w - 14.0, area.h - 6.0);
    let total = total + 6.0;
    s.files_room = (total - area.h).max(0.0);
    s.files_scroll = s.files_scroll.clamp(0.0, s.files_room);
    if s.show_selected {
        s.show_selected = false;
        if let Some(r) = places.get(s.selected) {
            s.files_scroll = s.files_scroll.clamp((r.y + r.h + LABEL - area.h).max(0.0), r.y.max(0.0)).min(s.files_room);
        }
    }
    s.gallery_area = area;
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    let mut visible = vec![];
    for (i, place) in places.iter().enumerate() {
        let r = rect(area.x + 7.0 + place.x, area.y + 3.0 + place.y - s.files_scroll, place.w, place.h);
        if r.y + r.h + LABEL < area.y || r.y > area.y + area.h {
            continue;
        }
        visible.push(i);
        if let Some((page, _)) = leaf(s, i)
            && !s.leaf_wants[1].contains(&page)
        {
            s.leaf_wants[1].push(page);
        }
        tile(c, s, hits, i, r);
    }
    if s.settings.num(Num::MergeNumbers) > 0 && s.leaf_wants[1].is_empty() {
        // The numbers on the files come from the preview, also while the panel is hidden.
        s.leaf_wants[1].push(0);
    }
    if let Some(drag) = s.tile_drag.as_ref().filter(|d| d.moved) {
        // The held file is faint, and a line shows where it lands.
        let at = |i: usize| places.get(i).map(|p| rect(area.x + 7.0 + p.x, area.y + 3.0 + p.y - s.files_scroll, p.w, p.h));
        if let Some(r) = at(drag.index) {
            c.fill(r, small_radius(c), c.t.base.alpha(0.6));
        }
        if let (Some(_), Some((i, after))) = (drag.slot(), drag.over)
            && let Some(r) = at(i)
        {
            let x = if after { r.x + r.w + GAP / 2.0 } else { r.x - GAP / 2.0 };
            c.fill(rect(x - 2.0, r.y, 4.0, r.h), 2.0, c.t.accent);
        }
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area, total, s.files_scroll);

    let k = c.scale();
    for &i in &visible {
        let file = &s.files[i];
        let need = places[i].w.max(places[i].h) * k;
        let have = s.thumbs.get(file).map(|t| t.0 as f32);
        let good = have.is_some_and(|h| h >= need.min(1215.0) && h <= need * 3.0 || h == load_size(need) as f32);
        if !good && detect(file).is_some_and(has_picture) {
            s.wants.push(Want::Thumb(file.clone(), load_size(need)));
        }
        // A sound without a cover shows its wave. Long or many sounds would keep the PC busy.
        let sound = detect(file).is_some_and(|f| f.cat == Cat::Audio) && s.thumbs.get(file).is_some_and(|t| t.1.is_none());
        let short = s.facts.get(file).is_some_and(|f| f.seconds > 0.0 && f.seconds < 1200.0);
        if sound && short && s.files.len() <= 24 && !s.tapes.contains_key(file) {
            s.wants.push(Want::Tape(file.clone()));
        }
    }
    // Pictures out of sight only use memory.
    if s.thumbs.len() > visible.len() + 120 {
        let keep: Vec<_> = visible.iter().map(|i| s.files[*i].clone()).collect();
        s.thumbs.retain(|p, _| keep.contains(p));
    }
}

/// Draws the file that the mouse holds, small and next to the mouse.
pub fn held_tile(c: &mut Canvas, s: &State) {
    let Some(drag) = s.tile_drag.as_ref().filter(|d| d.moved) else { return };
    let Some(file) = s.files.get(drag.index) else { return };
    let ratio = shape(s, drag.index);
    let (w, h) = if ratio > 1.0 { (110.0, 110.0 / ratio) } else { (110.0 * ratio, 110.0) };
    let r = rect(drag.at.0 + 10.0, drag.at.1 + 10.0, w, h);
    let radius = small_radius(c);
    c.fill(rect(r.x - 3.0, r.y - 3.0, w + 6.0, h + 6.0), radius + 3.0, c.t.accent);
    c.fill(r, radius, c.t.base);
    if let Some(b) = s.thumbs.get(file).and_then(|t| t.1.as_ref()) {
        picture(c, s, drag.index, b, r, radius);
    } else {
        let icon = detect(file).map_or('\u{E8A5}', |f| category_icon(f.cat));
        c.icon(icon, r, 26.0, c.t.ink(DIM));
    }
}

/// The loudness of a sound from its start to its end.
fn sound_wave(c: &Canvas, wave: &[[f32; 2]], r: Rect, color: Color) {
    let area = r.inset((r.w * 0.09).max(8.0), r.h * 0.24);
    let count = (area.w / 5.0).floor().max(4.0) as usize;
    let loud = |i: usize| {
        let part = |i: usize| i * wave.len() / count;
        wave[part(i)..part(i + 1).max(part(i) + 1).min(wave.len())].iter().fold(0.0f32, |a, b| a.max(b[0]))
    };
    let all: Vec<f32> = (0..count).map(loud).collect();
    let most = all.iter().fold(0.05f32, |a, b| a.max(*b));
    for (i, loud) in all.iter().enumerate() {
        let h = (loud / most * area.h).max(3.0);
        c.fill(rect(area.x + i as f32 * area.w / count as f32, area.y + (area.h - h) / 2.0, 3.0, h), 1.5, color.alpha(0.9));
    }
}

fn tile(c: &mut Canvas, s: &State, hits: &mut Hits, i: usize, r: Rect) {
    let file = &s.files[i];
    let format = detect(file);
    let whole = rect(r.x, r.y, r.w, r.h + LABEL);
    let hover = hits.add(whole, Hit::File(i));
    let cross = rect(r.x + r.w - 28.0, r.y + 4.0, 24.0, 24.0);
    let over_cross = s.running.is_none() && hits.add(cross, Hit::RemoveFile(i));
    // Merge can turn each page or video. The mouse drags a file to another place.
    let turns = s.merge() && s.running.is_none() && s.merge_kind() != Some(Kind::Audio);
    let button = rect(r.x + r.w - 56.0, r.y + 4.0, 24.0, 24.0);
    let over_turn = turns && hits.add(button, Hit::Turn(i));
    let radius = small_radius(c);

    let facts = s.facts.get(file);
    let page = leaf(s, i).and_then(|(p, own)| Some((&s.leaves.get(&p)?.picture, own)));
    if let Some((b, own)) = page {
        let page = sheet(c, s, own, b, r, radius);
        if let Some((n, _)) = leaf(s, i) {
            editor::inks(c, s, n as usize, page);
        }
        if let Some((w, h)) = leaf(s, i).and_then(|(p, _)| s.draft.as_ref()?.sizes.get(p as usize)).copied() {
            page_number(c, s, i, page, w, h);
        }
    } else if let Some(b) = s.thumbs.get(file).and_then(|t| t.1.as_ref()) {
        let shown = picture(c, s, i, b, r, radius);
        // The first page of the file, on its page of the new one.
        if let Some(d) = s.draft.as_ref()
            && let Some(n) = d.order.iter().position(|f| f == file).and_then(|j| d.starts.get(j))
        {
            editor::inks(c, s, *n as usize, shown);
        }
        if shown.w < r.w - 1.0 || shown.h < r.h - 1.0 {
            c.stroke(r, radius, c.t.ink(0.08));
        }
    } else {
        c.fill(r, radius, c.t.ink(0.06));
        if let Some(text) = facts.and_then(|f| f.text.as_ref()) {
            let size = (r.h / 18.0).clamp(6.5, 12.0);
            c.paragraph(text, rect(r.x + 10.0, r.y + 30.0, r.w - 14.0, r.h - 34.0), size, c.t.ink(DIM));
        } else {
            let color = format.map_or(c.t.ink(FAINT), |f| c.t.status(super::art::category_color(f.cat)));
            c.shade(r, radius, color.alpha(0.16), color.alpha(0.04));
            match s.tapes.get(file).filter(|w| !w.is_empty()) {
                Some(wave) => sound_wave(c, wave, r, color),
                None => {
                    let icon = format.map_or('\u{E8A5}', |f| category_icon(f.cat));
                    c.icon(icon, r, (r.h * 0.26).clamp(22.0, 64.0), color.alpha(0.75));
                }
            }
        }
    }
    if i == s.selected {
        // Two lines, so that the mark shows on any picture.
        c.stroke(rect(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0), radius + 2.0, c.t.accent);
        c.stroke(rect(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), radius + 1.0, c.t.accent);
    }

    let name = format.map_or("", |f| f.name);
    let badge = if s.merge() { format!("{}  {name}", i + 1) } else { name.to_string() };
    let w = c.measure(&badge, Medium, 10.5) + 12.0;
    if w < r.w - 8.0 {
        // A page number can stand in the corner of the label.
        let low = s.merge_kind() == Some(Kind::Pages) && s.merge() && s.settings.num(Num::MergeNumbers) == 4;
        let place = rect(r.x + 5.0, if low { r.y + r.h - 23.0 } else { r.y + 5.0 }, w, 18.0);
        c.fill(place, 4.0, BLACK.alpha(0.58));
        c.text(&badge, place, Medium, 10.5, Center, WHITE.alpha(0.92));
    }
    let label = rect(r.x - 2.0, r.y + r.h + 2.0, r.w + 4.0, 20.0);
    let renames = !s.merge() && s.running.is_none();
    let over_name = renames && hits.add(label, Hit::Rename(i));
    let any = hover || over_cross || over_turn || over_name;
    if any && s.running.is_none() {
        c.circle(cross.x + 12.0, cross.y + 12.0, 11.0, BLACK.alpha(if over_cross { 0.85 } else { 0.6 }));
        c.icon(glyph::REMOVE, cross, 9.0, WHITE.alpha(0.95));
    }
    if any && turns {
        c.circle(button.x + 12.0, button.y + 12.0, 11.0, BLACK.alpha(if over_turn { 0.85 } else { 0.6 }));
        c.icon(glyph::TURN, button, 11.0, WHITE.alpha(0.95));
    }
    let (icon, color) = match s.marks.get(i) {
        Some(Mark::Done) => (glyph::CHECK, GREEN),
        Some(Mark::Kept) => (glyph::LESS, WHITE),
        Some(Mark::Failed) => (glyph::WARNING, WARM),
        _ => (' ', WHITE),
    };
    if icon != ' ' {
        let (x, y) = (r.x + r.w - 16.0, r.y + r.h - 16.0);
        c.circle(x, y, 11.0, BLACK.alpha(0.75));
        c.icon(icon, rect(x - 11.0, y - 11.0, 22.0, 22.0), 11.0, color);
    }

    let typed = s.edit.as_ref().is_some_and(|e| e.knob == Knob::Name && !e.end) && i == s.selected && !s.merge() && !s.large;
    let ink = c.t.ink(if any || i == s.selected { TEXT } else { DIM + 0.16 });
    if typed {
        super::merge::field(c, s, hits, rect(label.x, label.y - 1.0, label.w, 23.0), "", "", Knob::Name);
    } else if over_name {
        // The pencil shows that a click changes the name.
        c.fill(label, 5.0, c.t.ink(0.12));
        c.icon('\u{E70F}', rect(label.x + label.w - 20.0, label.y, 16.0, label.h), 10.0, c.t.ink(DIM));
        c.text(&s.shown_name(i), rect(label.x + 6.0, label.y, label.w - 28.0, label.h), Regular, 12.0, Left, ink);
    } else {
        c.text(&s.shown_name(i), rect(label.x, label.y + 1.0, label.w, 18.0), Regular, 12.0, Center, ink);
    }
    let mut about = file_size(s.sizes.get(i).copied().unwrap_or(0));
    if s.compress() && s.made.get(i).is_some_and(Option::is_some) {
        let (old, new) = (s.sizes.get(i).copied().unwrap_or(0), s.new_sizes[i]);
        about += &format!(" to {}", file_size(new));
        if old > new {
            // The bar is the old file, and its bright part is the new one.
            let bar = rect(r.x + 8.0, r.y + r.h - 12.0, r.w - 44.0, 5.0);
            c.fill(rect(bar.x - 2.0, bar.y - 2.0, bar.w + 4.0, bar.h + 4.0), 4.5, BLACK.alpha(0.55));
            c.fill(bar, 2.5, WHITE.alpha(0.28));
            let part = c.ease((file, "new size"), new as f32 / old as f32);
            c.fill(rect(bar.x, bar.y, (bar.w * part).max(5.0), bar.h), 2.5, c.t.accent.alpha(1.0));
        }
    } else if s.marks.get(i) == Some(&Mark::Kept) {
        about += ", already small";
    } else if let Some(f) = facts {
        if f.seconds > 0.0 {
            about += &format!(", {}", clock(f.seconds));
        } else if f.pages > 0 {
            about += &format!(", {} page{}", f.pages, if f.pages == 1 { "" } else { "s" });
        }
    }
    if s.merge() {
        let (part, turn) = s.part(i);
        if !part.is_empty() {
            about = format!("{}: {part}", if s.merge_kind() == Some(Kind::Pages) { "Pages" } else { "Part" });
        }
        if turn > 0 && s.merge_kind() != Some(Kind::Audio) {
            about += &format!(", turned {}\u{B0}", turn * 90);
        }
    }
    c.text(&about, rect(r.x - 2.0, r.y + r.h + 19.0, r.w + 4.0, 16.0), Regular, 11.0, Center, c.t.ink(FAINT + 0.05));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fewer_files_are_larger() {
        let first = |n: usize| arrange(&vec![1.5; n], 550.0, 360.0).0[0].h;
        assert!(first(1) > first(2) && first(2) > first(4) && first(4) >= first(8));
        assert!(first(1) <= 360.0 - LABEL);
    }

    #[test]
    fn many_files_scroll_and_stay_large_enough() {
        let shapes: Vec<f32> = (0..300).map(|i| [0.5, 1.0, 1.5, 3.4][i % 4]).collect();
        let (places, total) = arrange(&shapes, 550.0, 360.0);
        assert!(total > 2000.0);
        assert!(places.iter().all(|r| r.h >= LOW * 0.75 && r.x >= -0.1 && r.x + r.w <= 550.5), "{places:?}");
    }

    #[test]
    fn pictures_never_overlap() {
        for n in 1..40 {
            let shapes: Vec<f32> = (0..n).map(|i| 0.5 + (i * 37 % 20) as f32 / 6.6).collect();
            let (places, _) = arrange(&shapes, 400.0 + n as f32 * 9.0, 300.0);
            assert_eq!(places.len(), n);
            for p in places.windows(2) {
                assert!(p[1].x >= p[0].x + p[0].w + GAP - 0.1 || p[1].y >= p[0].y + p[0].h + LABEL, "{p:?}");
            }
        }
    }
}
