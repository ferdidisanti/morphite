//! The details panel on the right: preview, options, expected result and file details. Also the large preview.

use super::art;
use super::editor::{self, Do};
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::gallery::has_picture;
use super::presets;
use super::compare;
use super::loader::{FULL, LARGE, LEAF, Want};
use super::state::{Expected, less, Full, Group, Hit, Knob, Loaded, Mark, PAGE_GAP, Scroll, State, detent, file_size};
use super::view::*;
use crate::engine::merge::Kind;
use crate::engine::options::{Axis, Control, place_of};
use super::state::quality_place;
use crate::engine::preview::{Facts, Pixels, clock};
use crate::formats::{Family, Fmt, detect};
use crate::settings::{AUTO, Flag, Num, Paint};

const LINE: f32 = 23.0;

/// Asks for the pictures of the selected file that are not loaded yet.
pub fn want_pictures(s: &mut State) {
    let Some(file) = s.files.get(s.selected).cloned() else { return };
    let picture = detect(&file).is_some_and(has_picture);
    let mut wants = vec![];
    if s.sounds() && !s.merge() && s.facts.contains_key(&file) && s.wave.as_ref().is_none_or(|w| w.0 != file) {
        wants.push(Want::Wave(file.clone()));
    }
    if let Some(other) = s.files.get(1).filter(|_| s.paired() && s.sounds()).cloned()
        && s.wave_after.as_ref().is_none_or(|w| w.0 != other)
    {
        wants.push(Want::WaveAfter(other));
    }
    // While the preview plays, its pictures come from the player.
    if s.playing.is_some() {
        return s.wants.splice(0..0, wants).for_each(drop);
    }
    // The preview of a merge comes from its own thread.
    if picture && !s.merge() && s.facts.contains_key(&file) {
        // The cover of a song is the same at every second.
        let place = if s.sounds() { 0.0 } else { s.place() };
        if !s.before.as_ref().is_some_and(|b| b.0 == file && b.1 == place) {
            wants.push(Want::Shot(file, place, false));
        } else if s.need_full && shrunk(&s.before) && !loaded(&s.full[0], &file, place) {
            wants.push(Want::Full(file, place, false));
        }
    }
    if let Some(made) = s.made.get(s.selected).cloned().flatten().filter(|m| !s.facts.contains_key(m)) {
        wants.push(Want::Facts(made));
    }
    if let Some(made) = s.made.get(s.selected).cloned().flatten().filter(|_| s.can_compare()) {
        let place = s.place_after();
        if !s.after.as_ref().is_some_and(|b| b.0 == made && b.1 == place) {
            wants.push(Want::Shot(made, place, true));
        } else if s.need_full && shrunk(&s.after) && !loaded(&s.full[1], &made, place) {
            wants.push(Want::Full(made, place, true));
        }
    }
    s.wants.splice(0..0, wants);
    if let Some(want) = s.want_differences() {
        s.wants.push(want);
    }
}

/// True if the loaded picture has fewer pixels than its file.
pub fn shrunk(b: &Option<Loaded>) -> bool {
    b.as_ref().and_then(|b| b.2.as_ref()).is_some_and(|shot| shot.large.w.max(shot.large.h) >= LARGE)
}

fn loaded(full: &Option<Full>, path: &std::path::Path, place: f64) -> bool {
    full.as_ref().is_some_and(|f| f.0 == path && f.1 == place)
}

/// The sharpest picture that is here. `i` is 0 for before and 1 for after.
pub fn sharpest(s: &State, i: usize, large: bool) -> Option<&Pixels> {
    let b = [&s.before, &s.after][i].as_ref()?;
    let shot = b.2.as_ref()?;
    let full = s.full[i].as_ref().filter(|f| large && f.0 == b.0 && f.1 == b.1).and_then(|f| f.2.as_ref());
    Some(full.unwrap_or(if large { &shot.large } else { &shot.small }))
}

/// What the preview shows: the selected file, or the file that Merge makes.
pub fn preview_name(s: &State) -> String {
    if s.compare() {
        return compare::title(s);
    }
    let path = if s.merge() { s.made.first().cloned().flatten() } else { s.files.get(s.selected).cloned() };
    match (path, s.target) {
        (Some(p), _) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        (None, Some(to)) if s.merge() => format!("{}.{}", s.merge_name(), to.exts[0]),
        _ => "New file".into(),
    }
}

/// The seconds and the pages that the slider of the preview goes through.
fn lengths(s: &State) -> (f64, u32) {
    if s.merge() {
        return s.draft.as_ref().map_or((0.0, 0), |d| (d.seconds, d.pages));
    }
    s.pair_lengths().or(s.current_facts().map(|f| (f.seconds, f.pages))).unwrap_or_default()
}

/// Draws the merged PDF as one long document, as a reader shows it. The large one has a zoom.
pub fn document(c: &mut Canvas, s: &mut State, hits: &mut Hits, view: Rect, large: bool) {
    if !large {
        c.fill(view, small_radius(c), c.t.ink(0.045));
    }
    let Some(d) = s.draft.as_ref().filter(|d| !d.sizes.is_empty()) else { return };
    let inner = if large { view.inset(20.0, 0.0) } else { rect(view.x + 10.0, view.y, view.w - 24.0, view.h) };
    // At 100% every page fits into the large preview, and the next one shows its edge.
    // The bar at the bottom covers the lower edge of the large one.
    let pad = if large && s.editor.top.is_none() { editor::BAR - PAGE_GAP } else { 0.0 };
    let (highest, zoom) = match large {
        true if s.editor.fit_wide => (f32::MAX, s.lens.zoom),
        true => ((view.h - pad - PAGE_GAP) * 0.97, s.lens.zoom),
        false => (f32::MAX, 1.0),
    };
    let widest = d.sizes.iter().fold(1.0f32, |a, p| a.max(p.0));
    // Wider pages look wider, but a small page next to a large photo stays readable.
    let mut y = PAGE_GAP;
    let mut places = vec![];
    for (w, h) in &d.sizes {
        let wide = (inner.w * (w / widest).clamp(0.45, 1.0)).min(highest * w / h.max(1.0)) * zoom;
        let high = wide * h / w.max(1.0);
        places.push((y, wide, high));
        y += high + PAGE_GAP;
    }
    let room = (y + pad - view.h).max(0.0);
    let wide = places.iter().fold(1.0f32, |a, p| a.max(p.1));
    // Pages that are wider than the view move to the side, up to their edge.
    let edge = (view.w / wide / 2.0).min(0.5);
    s.lens.center.0 = if large { s.lens.center.0.clamp(edge, 1.0 - edge) } else { 0.5 };
    let middle = inner.x + inner.w / 2.0 + (0.5 - s.lens.center.0) * wide;
    // The document starts at the selected file.
    let place = s.chosen_place.unwrap_or_else(|| d.starts.get(s.selected).copied().unwrap_or(0.0));
    let goal = (place as usize).min(places.len() - 1);
    let jumped = place.fract() == 0.0;
    let at = places[goal].0 + if jumped { -PAGE_GAP } else { place.fract() as f32 * places[goal].2 };
    let at = at.clamp(0.0, room);
    c.clip(view);
    if large {
        hits.add(view, Hit::Look);
    }
    let edge_ink = if large { preview_ink(c, s) } else { c.t.ink };
    let mut areas = vec![];
    let mut wants = vec![];
    // The page in the middle counts as the current one. Near the ends the line moves to the edge of the view,
    // so the first page counts at the start and the last page at the end.
    let half = (view.h.min(room) / 2.0).max(1.0);
    let line = at + view.h / 2.0 * ((at / half).min(1.0) + 1.0 - ((room - at) / half).min(1.0));
    let mut current = 0;
    for (i, (top, w, h)) in places.iter().enumerate() {
        if if jumped { i == goal } else { *top <= line } {
            current = i;
        }
        if top + h < at || *top > at + view.h {
            continue;
        }
        wants.push(i as u32);
        // Whole pixels keep the text of a page sharp.
        let k = c.scale();
        let whole = |v: f32| (v * k).round() / k;
        let r = rect(whole(middle - w / 2.0), whole(view.y + top - at), *w, *h);
        c.fill(r, 3.0, s.paper_of(i));
        let leaf = s.leaves.get(&(i as u32));
        if large {
            let (x, y) = (r.x.max(view.x), r.y.max(view.y));
            let cut = rect(x, y, (r.x + r.w).min(view.x + view.w) - x, (r.y + r.h).min(view.y + view.h) - y);
            if cut.w < 0.5 || cut.h < 0.5 {
                continue;
            }
            let need = w.max(*h) * k * 0.95;
            if need > LEAF as f32 {
                let limit = [LARGE, FULL / 2].into_iter().find(|l| *l as f32 >= need).unwrap_or(FULL);
                s.sharp_wants.push((i as u32, limit));
            }
            // An older picture with more pixels does not cover a newer one.
            let sharp = s.sharp.get(&(i as u32)).filter(|p| leaf.is_none_or(|l| p.id >= l.id));
            if let Some(leaf) = sharp.or(leaf) {
                c.picture_part(&leaf.picture, r, r, cut, 3.0);
            }
        } else if let Some(leaf) = leaf {
            c.rounded_picture(&leaf.picture, r, 3.0, 0);
        }
        super::editor::inks(c, s, i, r);
        areas.push((i, r));
        c.stroke(r, 3.0, edge_ink.alpha(0.14));
    }
    s.editor.pages = areas;
    // The next page is ready before it comes into view.
    wants.extend(wants.last().map(|p| p + 1).filter(|p| (*p as usize) < places.len()));
    // The large preview has the number at its slider.
    if !large {
        let text = format!("{} of {}", current + 1, places.len());
        let w = c.measure(&text, Medium, 10.5) + 14.0;
        let pill = rect(view.x + 6.0, view.y + view.h - 26.0, w, 20.0);
        c.fill(pill, 5.0, BLACK.alpha(0.62));
        c.text(&text, pill, Medium, 10.5, Center, WHITE.alpha(0.94));
    }
    c.unclip();
    let ink = std::mem::replace(&mut c.t.ink, edge_ink);
    scroll_bar(c, view.inset(0.0, 4.0), y + pad, at);
    c.t.ink = ink;
    s.leaf_wants[0] = wants;
    let pages = places.iter().map(|p| (p.0, p.2)).collect();
    s.scroll = Scroll { area: view, at, room, pages, wide, pad, page: current };
}

/// Draws the loudness of a sound over time. The mouse goes to another place on it.
/// The part that is over has the accent color. In a merge, that is the part of the selected file.
pub fn wave(c: &mut Canvas, s: &State, hits: &mut Hits, view: Rect, all: &[f32], seconds: f64) {
    if seconds <= 0.0 || all.is_empty() {
        return;
    }
    let h = view.h.min(320.0);
    let r = rect(view.x, view.y + (view.h - h) / 2.0, view.w, h);
    c.fill(r, small_radius(c), c.t.ink(0.04));
    // In a merge, a click opens the editor.
    if !s.merge() {
        hits.add(r, Hit::Slide(Knob::Place));
    }
    let inner = r.inset(8.0, 8.0);
    let at = |second: f64| inner.x + inner.w * (second / seconds).clamp(0.0, 1.0) as f32;
    let place = s.place();
    let starts = s.draft.as_ref().filter(|_| s.merge()).map_or(&[][..], |d| &d.starts);
    let (from, to) = if starts.is_empty() {
        (0.0, place)
    } else {
        (starts.get(s.selected).copied().unwrap_or(0.0), starts.get(s.selected + 1).copied().unwrap_or(seconds))
    };
    let count = (inner.w / 3.0).floor().max(1.0) as usize;
    for i in 0..count {
        let part = |i: usize| (i * all.len() / count).min(all.len() - 1);
        let loud = all[part(i)..part(i + 1).max(part(i) + 1).min(all.len())].iter().fold(0.0f32, |a, b| a.max(*b));
        let second = (i as f64 + 0.5) / count as f64 * seconds;
        let h = (loud * inner.h).max(1.5);
        let color = if second >= from && second < to { c.t.accent.alpha(1.0) } else { c.t.ink(0.34) };
        c.fill(rect(inner.x + i as f32 * 3.0, inner.y + (inner.h - h) / 2.0, 2.0, h), 1.0, color);
    }
    for start in starts.iter().skip(1) {
        c.fill(rect(at(*start) - 0.5, r.y + 3.0, 1.0, r.h - 6.0), 0.0, c.t.ink(0.3));
    }
    if place > 0.0 || s.playing.is_some() {
        c.fill(rect(at(place) - 1.0, r.y + 3.0, 2.0, r.h - 6.0), 1.0, c.t.ink(TEXT));
    }
}

/// Draws the selected picture, or says why there is none. With a result, a line divides before and after.
pub fn shot(c: &mut Canvas, s: &mut State, hits: &mut Hits, view: Rect, large: bool) {
    let merge = s.merge();
    let pair = s.paired();
    if pair && s.sounds() {
        return compare::waves(c, s, hits, view);
    }
    if let Some(d) = s.draft.as_ref().filter(|_| merge) {
        if let Some(problem) = &d.problem {
            c.fill(view, small_radius(c), c.t.ink(0.04));
            return c.paragraph(problem, view.inset(14.0, 12.0), if large { 14.0 } else { 12.0 }, c.t.status(WARM));
        }
        if !d.loud.is_empty() {
            return wave(c, s, hits, view, &d.loud, d.seconds);
        }
    }
    if pair {
        s.paint_differences(c.t.accent);
    }
    let mut lens = std::mem::take(&mut s.lens);
    if !large {
        lens.zoom = 1.0;
    }
    // The picture of a merge has no file yet.
    let current = s.before.as_ref().is_some_and(|b| if merge { b.0.as_os_str().is_empty() } else { Some(&b.0) == s.files.get(s.selected) });
    let playing = s.playing.as_ref();
    let compare = playing.map_or_else(|| s.can_compare(), |p| p.compares);
    let now = playing.and_then(|p| p.picture.as_ref()).or_else(|| sharpest(s, 0, large).filter(|_| current));
    let then = match playing {
        Some(p) => p.after.as_ref(),
        None => sharpest(s, 1, large),
    };
    let pictures = [now, then.filter(|_| compare)];
    let Some(first) = pictures[0].or(pictures[1]) else {
        lens.arrange(view, view.w / view.h);
        s.lens = lens;
        return no_picture(c, s, hits, view, large);
    };
    lens.arrange(view, first.w as f32 / first.h.max(1) as f32);
    let (place, shown) = (lens.place, lens.shown);
    let both = pictures.iter().all(Option::is_some);
    let line = (shown.x + shown.w * if both { lens.split } else if pictures[0].is_some() { 1.0 } else { 0.0 }).round();
    let radius = small_radius(c);
    let parts = [rect(shown.x, shown.y, line - shown.x, shown.h), rect(line, shown.y, shown.x + shown.w - line, shown.h)];
    let mut need_full = false;
    // An icon is a square with empty bands around the picture. The square goes past the original, so that both match.
    let side = place.w.max(place.h);
    let square = rect(place.x + (place.w - side) / 2.0, place.y + (place.h - side) / 2.0, side, side);
    let padded = !pair && pictures[0].is_some() && pictures[1].is_some_and(|p| p.w == p.h);
    let mut second = if padded { square } else { place };
    if pair && let [Some(a), Some(b)] = pictures {
        second = compare::second(a, b, place);
    }
    if pair && compare::differences(c, s, hits, &lens, large) {
        s.lens = lens;
        return;
    }
    // The picture with fewer pixels stays soft until the other one is enlarged too. Squares would look worse than it is.
    let most = pictures.iter().flatten().map(|p| p.w).max().unwrap_or(1);
    let sharp = place.w * c.scale() >= most as f32 * 2.0;
    for (picture, (cut, place)) in pictures.into_iter().zip(parts.into_iter().zip([place, second])) {
        let Some(picture) = picture else { continue };
        need_full |= large && place.w * c.scale() > picture.w as f32 * 1.05;
        if cut.w < 0.5 {
            continue;
        }
        if !pair {
            c.picture_part(picture, place, shown, cut, radius);
            continue;
        }
        let (x, y) = (cut.x.max(place.x), cut.y.max(place.y));
        let (w, h) = ((cut.x + cut.w).min(place.x + place.w) - x, (cut.y + cut.h).min(place.y + place.h) - y);
        if w >= 0.5 && h >= 0.5 {
            c.picture_pixels(picture, place, shown, rect(x, y, w, h), radius, sharp);
        }
    }
    if merge && s.in_pages() {
        // A white page needs an edge on a light panel.
        c.stroke(shown, radius, c.t.ink(0.14));
    }
    if merge && s.film() && s.draft.as_ref().is_some_and(|d| !d.sizes.is_empty()) {
        c.clip(shown);
        super::editor::inks(c, s, 0, place);
        c.unclip();
    }
    let only_before = compare && pictures[0].is_some() && pictures[1].is_none();
    if large {
        hits.add(shown, Hit::Look);
    }

    let size = if large { 12.0 } else { 10.5 };
    // It shows the longest text that has room.
    let pill = |c: &mut Canvas, texts: &[String], right: bool, room: f32| {
        let fit = texts.iter().map(|t| (t, c.measure(t, Medium, size) + 14.0)).find(|t| room > t.1 + 12.0);
        if let Some((text, w)) = fit {
            let x = if right { shown.x + shown.w - w - 6.0 } else { shown.x + 6.0 };
            let r = rect(x, shown.y + shown.h - size - 16.0, w, size + 10.0);
            c.fill(r, 5.0, BLACK.alpha(0.62));
            c.text(text, r, Medium, size, Center, WHITE.alpha(0.94));
        }
    };
    let names = if pair { [compare::labels(s, 0), compare::labels(s, 1)] } else { [vec!["Before".into()], vec!["After".into()]] };
    if only_before {
        let text = match s.after.is_some() && playing.is_none() {
            true if pair => compare::missing(s, 1),
            false if pair => "Loading...".into(),
            true => "No preview of the result".into(),
            false => "Making the result...".into(),
        };
        pill(c, &[text], true, shown.w);
    }
    if pair && pictures[0].is_none() {
        let text = if s.before.is_some() { compare::missing(s, 0) } else { "Loading...".into() };
        pill(c, &[text], false, shown.w);
    }
    if both {
        if playing.is_some_and(|p| p.waits) {
            pill(c, &["Making the result...".into()], true, shown.w);
        }
        pill(c, &names[0], false, line - shown.x);
        if !playing.is_some_and(|p| p.waits) {
            pill(c, &names[1], true, shown.x + shown.w - line);
        }
        let grip = if large { 15.0 } else { 11.0 };
        let hover = hits.add(rect(line - grip, shown.y, grip * 2.0, shown.h), Hit::Slide(Knob::Split));
        let held = s.held.is_some_and(|h| h.0 == Knob::Split);
        c.fill(rect(line - 2.0, shown.y, 4.0, shown.h), 0.0, BLACK.alpha(0.28));
        c.fill(rect(line - 1.0, shown.y, 2.0, shown.h), 0.0, WHITE);
        let (x, y) = (line, shown.y + shown.h / 2.0);
        c.circle(x, y, grip + 1.0, BLACK.alpha(0.35));
        c.circle(x, y, if hover || held { grip } else { grip - 1.0 }, WHITE);
        let a = grip * 0.3;
        for side in [-1.0, 1.0] {
            let tip = x + side * grip * 0.62;
            c.lines(&[(tip - side * a, y - a), (tip, y), (tip - side * a, y + a)], 1.5, BLACK.alpha(0.8));
        }
    }
    if pair {
        compare::mark(c, s, hits, &lens);
    }
    s.lens = lens;
    // A chosen point needs the real pixels.
    s.need_full = need_full || pair && s.eye.spot.is_some();
}

fn no_picture(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, large: bool) {
    let file = s.files.get(s.selected);
    // A sound without a cover shows how loud it is.
    if let Some((_, all)) = s.wave.as_ref().filter(|w| !s.merge() && !w.1.is_empty() && s.before.is_some() && Some(&w.0) == file) {
        return wave(c, s, hits, r, all, s.play_length());
    }
    let size = if large { 14.0 } else { 12.0 };
    if s.merge() {
        if !s.in_pages() {
            c.fill(r, small_radius(c), c.t.ink(0.04));
        }
        return c.text("Making the preview...", r, Regular, size, Center, c.t.ink(FAINT));
    }
    if let Some(text) = file.and_then(|f| s.facts.get(f)).and_then(|f| f.text.as_ref()) {
        let inner = r.inset(if large { 24.0 } else { 10.0 }, if large { 20.0 } else { 8.0 });
        c.fill(r, small_radius(c), c.t.ink(0.04));
        c.paragraph(text, inner, if large { 13.0 } else { 9.0 }, c.t.ink(DIM));
        return;
    }
    let waits = file.and_then(|f| detect(f)).is_some_and(has_picture);
    let text = match (waits, &s.before) {
        (true, None) => "Loading...",
        (true, _) => "No preview",
        _ => "No preview for this format",
    };
    c.text(text, r, Regular, size, Center, c.t.ink(FAINT));
}

/// The slider for pages and time. Returns the used height.
pub fn place_slider(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    let (seconds, pages) = lengths(s);
    if seconds <= 0.2 && pages <= 1 {
        return 0.0;
    }
    let place = s.place();
    let (part, now, end) = if pages > 1 {
        ((place / (pages - 1) as f64).min(1.0), format!("{}", place as u32 + 1), format!("of {pages}"))
    } else {
        (place / seconds, clock(place), format!("of {}", clock(seconds)))
    };
    let end_w = c.measure(&end, Regular, 12.0) + 4.0;
    c.text(&end, rect(x + w - end_w, y, end_w, 30.0), Regular, 12.0, Right, c.t.ink(DIM));
    number(c, hits, s, x + w - end_w - 2.0, y + 3.0, &now, Knob::Place, false);
    let steps = if pages > 1 { pages as i32 - 1 } else { 0 };
    slider(c, hits, s, rect(x + 8.0, y + 13.0, w - end_w - 74.0, 4.0), &[part as f32], steps, Knob::Place);
    34.0
}

/// The button that plays the preview. It has a square while it plays.
pub fn play_button(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let on = s.playing.is_some();
    let hover = hits.add(r, Hit::Play);
    let k = if hover { 1.4 } else { 1.0 };
    c.fill(r, small_radius(c), if on { c.t.accent.alpha(0.28 * k) } else { c.t.ink(0.075 * k) });
    c.icon(if on { glyph::STOP } else { glyph::PLAY }, r, 12.0, c.t.ink(TEXT));
}

/// The choice between the sound of the original and of the result.
pub fn hear(s: &State) -> [(&'static str, bool, Hit); 2] {
    let names = if s.compare() { ["Left", "Right"] } else { ["Before", "After"] };
    [(names[0], !s.hear_after, Hit::Hear(false)), (names[1], s.hear_after, Hit::Hear(true))]
}

/// The loudspeaker and its slider, up to the right edge.
pub fn volume(c: &mut Canvas, s: &State, hits: &mut Hits, right: f32, y: f32) {
    let now = s.volume();
    icon_button(c, hits, rect(right - VOLUME, y, 30.0, 28.0), if now == 0 { glyph::MUTE } else { glyph::VOLUME }, 14.0, Hit::Mute);
    slider(c, hits, s, rect(right - VOLUME + 42.0, y + 12.0, VOLUME - 50.0, 4.0), &[now as f32 / 100.0], 0, Knob::Num(Num::Volume));
}

/// The width of both.
pub const VOLUME: f32 = 116.0;

/// A line with one or two round handles. `parts` are between 0 and 1.
/// With a few steps it shows a mark for each stop, and the handle snaps to them.
#[allow(clippy::too_many_arguments)]
pub fn slider(c: &Canvas, hits: &mut Hits, s: &State, track: Rect, parts: &[f32], steps: i32, knob: Knob) {
    let hover = hits.add(rect(track.x - 8.0, track.y - 13.0, track.w + 16.0, 30.0), Hit::Slide(knob));
    let stops = steps > 0 && track.w / steps as f32 >= 5.0;
    let mut parts = [parts[0], parts.get(1).copied().unwrap_or(-1.0)];
    let held = s.held.filter(|h| h.0 == knob);
    if let Some((_, part)) = held.filter(|_| stops) {
        parts[s.held_end as usize] = detent(part, steps);
    }
    let two = parts[1] >= 0.0;
    c.fill(rect(track.x - KNOB, track.y, track.w + KNOB * 2.0, 4.0), 2.0, c.t.ink(0.16));
    let at = |p: f32| track.x + track.w * p.clamp(0.0, 1.0);
    let (from, to) = if two { (at(parts[0]), at(parts[1])) } else { (track.x - KNOB, at(parts[0])) };
    c.fill(rect(from, track.y, (to - from).max(0.0), 4.0), 2.0, c.t.accent);
    if stops {
        for i in 0..=steps {
            let x = at(i as f32 / steps as f32);
            let here = (x - to).abs() < 1.0 || two && (x - from).abs() < 1.0;
            // The ends of the track show the first and the last place.
            if !here && (i == 0 || i == steps) {
                continue;
            }
            let passed = x >= from && x <= to;
            let color = if here { c.t.ink(TEXT) } else if passed { c.t.accent } else { c.t.ink(0.26) };
            c.fill(rect(x - 0.75, track.y + 12.0, 1.5, if here { 6.0 } else { 4.0 }), 0.75, color);
        }
    }
    for p in parts.iter().filter(|p| **p >= 0.0) {
        c.circle(at(*p), track.y + 2.0, if hover || held.is_some() { KNOB + 1.0 } else { KNOB }, c.t.ink.alpha(1.0));
    }
}

/// The radius of the knob. The track goes this far beyond the first and the last place, so that it starts and ends
/// where the texts and the other options do.
const KNOB: f32 = 7.0;

/// The width of a number that the user can type.
pub fn number_width(c: &mut Canvas, s: &State, text: &str, knob: Knob, end: bool) -> f32 {
    match s.edit.as_ref().filter(|e| e.knob == knob && e.end == end) {
        Some(edit) => (c.measure(&edit.text, Regular, 12.5) + 16.0).max(46.0),
        None => c.measure(text, Regular, 12.5) + 12.0,
    }
}

/// The number of a slider. A click lets the user type another one. Returns its width.
#[allow(clippy::too_many_arguments)]
pub fn number(c: &mut Canvas, hits: &mut Hits, s: &State, right: f32, y: f32, text: &str, knob: Knob, end: bool) -> f32 {
    let w = number_width(c, s, text, knob, end);
    if let Some(edit) = s.edit.as_ref().filter(|e| e.knob == knob && e.end == end) {
        let wide = c.measure(&edit.text, Regular, 12.5);
        let r = rect(right - w, y, w, 24.0);
        hits.add(r, Hit::Modal);
        c.fill(r, 5.0, c.t.ink(0.08));
        c.stroke(r, 5.0, c.t.accent);
        let left = r.x + (w - wide) / 2.0;
        if edit.fresh && !edit.text.is_empty() {
            c.fill(rect(left - 2.0, y + 4.0, wide + 4.0, 16.0), 2.0, c.t.accent.alpha(0.5));
        } else if s.caret {
            c.fill(rect(left + wide + 0.5, y + 5.0, 1.2, 14.0), 0.0, c.t.ink(TEXT));
        }
        c.text(&edit.text, rect(left, y, wide + 6.0, 24.0), Regular, 12.5, Left, c.t.ink(TEXT));
        return w;
    }
    let r = rect(right - w, y, w, 24.0);
    let hover = hits.add(r, Hit::Edit(knob, end));
    c.fill(r, 5.0, c.t.ink(if hover { 0.13 } else { 0.055 }));
    c.text(text, r, Regular, 12.5, Center, c.t.ink(if hover { TEXT } else { DIM + 0.1 }));
    w
}

/// Draws the panel over the whole height of the window. A note can cover its lower end.
pub fn details_panel(c: &mut Canvas, s: &mut State, hits: &mut Hits, all: Rect, covered: f32) {
    s.panel_area = all;
    // The same color and opacity as the boxes in the middle.
    c.fill(all, 0.0, c.t.base.mix(c.t.ink, 0.05).alpha(c.t.panel));
    if c.t.borders {
        c.fill(rect(all.x, all.y, 1.0, all.h), 0.0, c.t.ink(0.11));
    }
    c.text(if s.compare() { "Details" } else { "Options" }, rect(all.x + 16.0, 8.0, 90.0, 28.0), Medium, 14.0, Left, c.t.ink(TEXT));
    let mut area = rect(all.x, TITLE_HEIGHT, all.w, (all.h - TITLE_HEIGHT - covered).max(1.0));
    if presets::has_footer(s) {
        // It keeps its place below everything that scrolls, away from the options.
        area.h = (area.h - presets::FOOTER).max(1.0);
        presets::footer(c, s, hits, rect(area.x, area.y + area.h, area.w, presets::FOOTER));
    }
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    let top = area.y - s.panel_scroll;
    let mut y = top;
    let divider = |c: &Canvas, y: f32| c.fill(rect(area.x + 1.0, y, area.w - 1.0, 1.0), 0.0, c.t.ink(0.08));
    let title = |c: &mut Canvas, text: &str, y: f32| c.text(text, rect(x, y + 8.0, w, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
    let pair = |c: &mut Canvas, y: &mut f32, label: &str, value: &str, color: Color| {
        c.text(label, rect(x, *y, 92.0, 22.0), Regular, 12.5, Left, c.t.ink(FAINT + 0.06));
        c.text(value, rect(x + 74.0, *y, w - 74.0, 22.0), Regular, 12.5, Right, color);
        *y += LINE;
    };
    if s.compare() {
        y = compare::table(c, s, x, y + 6.0, w) + 8.0;
        if s.paired() && !s.sounds() {
            for part in [compare::colors, compare::measured] {
                divider(c, y);
                y = part(c, s, hits, x, y + 8.0, w) + 10.0;
            }
        }
        return finish_panel(c, s, hits, area, top, y);
    }
    let ink = c.t.ink(TEXT);
    let file = s.files.get(s.selected).cloned();
    let facts = file.as_ref().and_then(|f| s.facts.get(f)).cloned();

    // Preview.
    if file.is_some() {
        title(c, &preview_name(s), y);
        y += 38.0;
        let ratio = facts.as_ref().map_or(1.5, |f| if f.ratio > 0.0 { f.ratio } else { 1.5 });
        let first = s.files.first().and_then(|f| s.facts.get(f)).map_or(1.5, |f| if f.ratio > 0.0 { f.ratio } else { 1.5 });
        // A sound with a cover shows the cover, and one without it shows how loud it is.
        let cover = s.before.as_ref().is_some_and(|b| b.2.is_some());
        let h = match s.merge_kind().filter(|_| s.merge()) {
            None if s.sounds() && !cover => 96.0,
            // The same height for every page, so that nothing below moves while an option changes.
            Some(Kind::Pages) => (all.h * 0.44).clamp(220.0, 480.0),
            Some(Kind::Audio) => 96.0,
            // It follows the first file and not the shape, so that nothing below moves while the shape changes.
            Some(Kind::Video) => (w / first).clamp(w / 16.0 * 9.0, 236.0),
            // A wide panel gets a larger picture.
            None => (w / ratio).clamp(90.0, (w * 0.6).clamp(190.0, 260.0)),
        };
        let r = rect(x, y, w, h.round());
        let hover = hits.add(r, Hit::Large(true));
        // The large preview covers this one, or it shows through.
        if !s.large || s.settings.num(Num::PreviewOpacity) < 100 {
            let kept = s.large.then(|| (std::mem::take(&mut s.lens), std::mem::take(&mut s.scroll)));
            if s.merge() && s.in_pages() && s.draft.as_ref().is_none_or(|d| d.problem.is_none()) {
                document(c, s, hits, r, false);
                if s.draft.is_none() {
                    // The first picture has no size yet, so any page will do.
                    s.leaf_wants[0] = vec![0];
                    c.text("Making the preview...", r, Regular, 12.0, Center, c.t.ink(FAINT));
                }
            } else {
                if s.merge() && s.in_pages() {
                    // After an error, the next change tries again.
                    s.leaf_wants[0] = vec![0];
                }
                shot(c, s, hits, r, false);
            }
            if let Some(kept) = kept {
                (s.lens, s.scroll) = kept;
            }
        }
        let seeks = s.sounds() && hits.hover == Hit::Slide(Knob::Place);
        if hover || seeks {
            let spot = rect(r.x + r.w - 32.0, r.y + 6.0, 26.0, 26.0);
            hits.add(spot, Hit::Large(true));
            c.fill(spot, 6.0, BLACK.alpha(0.6));
            c.icon(glyph::EXPAND, spot, 12.0, WHITE.alpha(0.95));
        }
        y += r.h + 6.0;
        // The merged PDF scrolls instead.
        y += if s.merge() && s.in_pages() { 6.0 } else { place_slider(c, s, hits, x, y, w) + 6.0 };
        if s.play_length() > 0.0 {
            play_button(c, s, hits, rect(x, y - 2.0, 44.0, 28.0));
            volume(c, s, hits, x + w, y - 2.0);
            y += 36.0;
            if s.compares_sound() {
                // The line on the picture compares what the user sees, and this what they hear.
                c.text("Listen to", rect(x, y, 70.0, 30.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
                if s.same_sound {
                    c.text("The sound stays the same", rect(x + 62.0, y, w - 62.0, 30.0), Regular, 12.5, Right, c.t.ink(DIM));
                } else {
                    let items = hear(s);
                    let wide = segments_width(c, &items);
                    segmented(c, hits, x + w - wide, y, &items);
                }
                y += 40.0;
            }
        }
    }

    // Methods.
    let methods = if s.compress() { s.method_rows() } else { vec![] };
    let names: Vec<_> = methods.iter().filter_map(|m| m.picks.iter().find(|p| p.on)).map(|p| p.name).collect();
    if !methods.is_empty() && head(c, s, hits, x, &mut y, w, Group::Method, "Method", &names.join(", ")) {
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
    }

    // Options. The bar holds the quality and the size of Convert.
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

    if s.merge() {
        let meta = facts.as_ref().and_then(|f| f.meta.clone());
        y = super::merge::options(c, s, hits, x, y, w, |c, hits, y| metadata(c, s, hits, x, y, w, meta.as_ref()));
    }

    let meta = facts.as_ref().and_then(|f| f.meta.clone());
    if !s.merge() && file.is_some() && head(c, s, hits, x, &mut y, w, Group::File, "Hidden info", &metadata_note(s, meta.as_ref())) {
        y = metadata(c, s, hits, x, y, w, meta.as_ref());
    }

    // The selected file as it is, or as it becomes.
    let Some(format) = file.as_ref().and_then(|f| detect(f)) else {
        if y > top {
            divider(c, y);
            y += 16.0;
        }
        let hint = if s.merge() {
            "Add two or more files to see their order and the file that they make."
        } else if s.compress() {
            "Add a file to see its preview and how small it gets."
        } else {
            "Add a file to see its preview, its options and its details."
        };
        c.paragraph(hint, rect(x, y, w, 60.0), 12.5, c.t.ink(FAINT));
        y += 63.0;
        return finish_panel(c, s, hits, area, top, y);
    };
    if y > top {
        divider(c, y);
    }
    let result = s.show_result;
    let selected = if s.merge() { "Selected file" } else { "Original" };
    choices(c, hits, x, y + 12.0, w, &[(selected, !result, Hit::ShowResult(false)), ("Result", result, Hit::ShowResult(true))]);
    y += 54.0;
    let facts = facts.unwrap_or_default();
    if result && s.merge() {
        y = merge_rows(c, s, x, y, w);
    } else if result {
        y = result_rows(c, s, x, y, w, format, &facts);
    } else {
        pair(c, &mut y, "Type", &format.kind(), ink);
        if let Some(q) = &facts.quality {
            pair(c, &mut y, "Quality", q, ink);
        }
        pair(c, &mut y, "Size", &file_size(s.sizes.get(s.selected).copied().unwrap_or(0)), ink);
        for (label, value) in &facts.rows {
            pair(c, &mut y, label, value, ink);
        }
    }
    y += 8.0;
    finish_panel(c, s, hits, area, top, y);
}

/// The line and the title of a section. A closed one says what is inside. Returns true if it is open.
#[allow(clippy::too_many_arguments)]
pub fn head(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: &mut f32, w: f32, group: Group, title: &str, inside: &str) -> bool {
    let open = s.open(group);
    c.fill(rect(x - 15.0, *y, w + 31.0, 1.0), 0.0, c.t.ink(0.08));
    let hover = hits.add(rect(x - 8.0, *y + 4.0, w + 16.0, 34.0), Hit::Group(group));
    let ink = c.t.ink(if hover { TEXT } else { DIM });
    c.text(title, rect(x, *y + 8.0, w - 20.0, 26.0), Medium, 13.5, Left, c.t.ink(TEXT));
    c.icon(if open { glyph::CHEVRON } else { glyph::RIGHT }, rect(x + w - 12.0, *y + 8.0, 12.0, 26.0), 9.0, ink);
    if !open {
        let from = c.measure(title, Medium, 13.5) + 14.0;
        c.text(inside, rect(x + from, *y + 8.0, (w - from - 20.0).max(0.0), 26.0), Regular, 12.0, Right, c.t.ink(FAINT + 0.06));
    }
    *y += if open { 40.0 } else { 42.0 };
    open
}

/// The switch that removes the metadata, and the metadata of the selected file. What goes away is crossed out.
pub fn metadata(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, mut y: f32, w: f32, meta: Option<&Vec<String>>) -> f32 {
    let strip = s.settings.on(Flag::Strip);
    y += art::switch(c, hits, x, y, w, super::merge::sign(Flag::Strip), "Remove hidden info", "Place, camera, author and tags", strip, Hit::Toggle(Flag::Strip)) + 10.0;
    let gone = c.ease_on("gone", strip);
    let mut at = x;
    for line in meta.into_iter().flatten() {
        let wide = (c.measure(line, Regular, 11.5) + 20.0).min(w);
        if at > x && at + wide > x + w {
            (at, y) = (x, y + 30.0);
        }
        let r = rect(at, y, wide, 24.0);
        c.fill(r, 12.0, c.t.ink(0.09 - 0.05 * gone));
        c.text(line, r.inset(10.0, 0.0), Regular, 11.5, Left, c.t.ink(TEXT - 0.55 * gone));
        c.fill(rect(r.x + 9.0, r.y + 12.0, (r.w - 18.0) * gone, 1.2), 0.0, c.t.status(WARM).alpha(0.9 * gone));
        at += wide + 6.0;
    }
    match meta {
        Some(list) if list.is_empty() => c.text("This file has none", rect(x, y - 2.0, w, 20.0), Regular, 12.0, Left, c.t.ink(FAINT + 0.05)),
        None => return y + 2.0,
        _ => {}
    }
    y + 34.0
}

/// What happens to the metadata, in a few words.
fn metadata_note(s: &State, meta: Option<&Vec<String>>) -> String {
    match meta.map_or(0, Vec::len) {
        _ if s.settings.on(Flag::Strip) => "Removed".into(),
        0 => String::new(),
        1 => "1 entry stays".into(),
        n => format!("{n} entries stay"),
    }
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

/// Ends the drawing of the panel and keeps its scroll position inside its content.
fn finish_panel(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect, top: f32, y: f32) {
    hits.range = None;
    c.unclip();
    let content = (y - top).round();
    s.panel_room = (content - area.h).max(0.0);
    let scroll = s.panel_scroll.min(s.panel_room);
    s.panel_changed = scroll != s.panel_scroll;
    s.panel_scroll = scroll;
    scroll_bar(c, area, content, scroll);
}

/// One line of facts. `extra` is a short change such as "(-40%)" in its own color.
#[allow(clippy::too_many_arguments)]
fn fact(c: &mut Canvas, x: f32, w: f32, y: &mut f32, label: &str, value: &str, color: Color, extra: Option<(String, Color)>) {
    c.text(label, rect(x, *y, 92.0, 22.0), Regular, 12.5, Left, c.t.ink(FAINT + 0.06));
    c.text(value, rect(x + 74.0, *y, w - 74.0, 22.0), Regular, 12.5, Right, color);
    // The change goes before the value, such as "(-56%) 410 KB".
    if let Some((text, tint)) = &extra {
        let right = x + w - c.measure(value, Regular, 12.5) - 5.0;
        let tw = c.measure(text, Regular, 12.5) + 2.0;
        c.text(text, rect(right - tw, *y, tw, 22.0), Regular, 12.5, Right, *tint);
    }
    *y += LINE;
}

/// The change from `before` to `after` in percent, such as "(-40%)", or nothing if they are equal.
/// `smaller_is_good` decides the color.
fn change(c: &Canvas, before: f64, after: f64, smaller_is_good: bool) -> Option<(String, Color)> {
    if before <= 0.0 {
        return None;
    }
    let percent = ((after / before - 1.0) * 100.0).round() as i64;
    if percent == 0 {
        return None;
    }
    let good = (percent < 0) == smaller_is_good;
    let text = if percent < 0 { format!("({percent}%)") } else { format!("(+{percent}%)") };
    Some((text, c.t.status(if good { GREEN } else { WARM })))
}

/// The first number of "2048 x 1158".
fn width_of(value: &str) -> Option<f64> {
    value.split(" x ").next()?.trim().parse().ok()
}

/// The facts of the selected file as it becomes: measured from the new file, or expected from the options.
/// The one file that Merge makes: its name, its length or pages, and how the files join.
fn merge_rows(c: &mut Canvas, s: &State, x: f32, mut y: f32, w: f32) -> f32 {
    let ink = c.t.ink(TEXT);
    let faint = c.t.ink(FAINT);
    let n = s.files.len();
    fact(c, x, w, &mut y, "Place", &format!("{} of {n}", s.selected + 1), ink, None);
    let Some(to) = s.target else {
        c.paragraph("Choose the format of the new file.", rect(x, y, w, 40.0), 12.5, faint);
        return y + 44.0;
    };
    let made = s.made.first().cloned().flatten();
    fact(c, x, w, &mut y, "Type", &to.kind(), ink, None);
    match (s.merge_kind(), s.merged_length()) {
        (Some(Kind::Pages), Some(pages)) => fact(c, x, w, &mut y, "Pages", &format!("{pages}"), ink, None),
        (Some(_), Some(seconds)) if seconds > 0.0 => fact(c, x, w, &mut y, "Length", &clock(seconds), ink, None),
        _ => {}
    }
    match (&made, s.new_sizes.first()) {
        (Some(_), Some(&after)) if after > 0 => fact(c, x, w, &mut y, "Size", &file_size(after), ink, None),
        _ => fact(c, x, w, &mut y, "Size", "After merging", faint, None),
    }
    let how = match (&made, s.merge_kind()) {
        (Some(_), _) => s.notes.first().cloned().unwrap_or_default(),
        (None, Some(Kind::Pages)) => "Text and pictures keep their quality. Pictures and documents become pages first".into(),
        (None, _) => "Copied without loss if all files match and no option changes them. Otherwise encoded once".into(),
    };
    if !how.is_empty() {
        y += 4.0;
        let h = c.paragraph_height(&how, w, 12.0);
        c.paragraph(&how, rect(x, y, w, h + 4.0), 12.0, c.t.ink(DIM));
        y += h + 10.0;
    }
    y
}

fn result_rows(c: &mut Canvas, s: &State, x: f32, mut y: f32, w: f32, from: Fmt, facts: &Facts) -> f32 {
    let ink = c.t.ink(TEXT);
    let Some(to) = s.to() else {
        c.paragraph("Choose a target format to see the result.", rect(x, y, w, 40.0), 12.5, c.t.ink(FAINT));
        return y + 34.0;
    };
    let mark = s.marks.get(s.selected).copied();
    if mark == Some(Mark::Failed) {
        c.paragraph("This file failed. The status line says why.", rect(x, y, w, 40.0), 12.5, c.t.status(WARM));
        return y + 34.0;
    }
    fact(c, x, w, &mut y, "Type", &to.kind(), ink, None);
    if let Some((text, kept)) = s.after_quality() {
        fact(c, x, w, &mut y, "Quality", &text, if kept { c.t.status(GREEN) } else { ink }, None);
    }
    let before = s.sizes.get(s.selected).copied().unwrap_or(0);
    let made = s.made.get(s.selected).cloned().flatten();
    let after = match (mark, &made, &s.guess_first, s.expected) {
        (Some(Mark::Kept), ..) => Some(before),
        (_, Some(_), ..) => s.new_sizes.get(s.selected).copied(),
        (_, _, Some((path, bytes)), Expected::About(_)) if s.files.get(s.selected) == Some(path) => Some(*bytes),
        _ => None,
    };
    let waits = after.is_none() && s.expected != Expected::Working;
    if waits {
        fact(c, x, w, &mut y, "Size", if s.compress() { "After compressing" } else { "After converting" }, c.t.ink(FAINT), None);
    } else {
        y += 4.0;
        y += art::sizes(c, x, y, w, before, after);
        let (text, tint) = match after {
            Some(_) if mark == Some(Mark::Kept) => ("Already small".to_string(), c.t.ink(FAINT + 0.06)),
            Some(bytes) if bytes < before => (format!("{} smaller", less(before, bytes)), c.t.status(GREEN)),
            Some(bytes) if bytes > before => (format!("{} larger", file_size(bytes - before)), c.t.ink(DIM)),
            Some(_) => ("The same size".into(), c.t.ink(DIM)),
            None => ("Calculating...".into(), c.t.ink(FAINT)),
        };
        c.text(&text, rect(x, y - 4.0, w, 20.0), Medium, 12.0, Right, tint);
        y += 24.0;
    }
    let rows: Vec<(&str, String)> = match s.made_facts() {
        Some(m) => m.rows.iter().map(|(l, v)| (*l, v.clone())).collect(),
        None if mark == Some(Mark::Kept) => facts.rows.iter().map(|(l, v)| (*l, v.clone())).collect(),
        None if made.is_none() && from.family == to.family => expected_rows(s, from, to, facts),
        None => vec![],
    };
    for (label, value) in &rows {
        let old = facts.rows.iter().find(|r| r.0 == *label).map(|r| r.1.as_str());
        let extra = match (*label, old) {
            ("Resolution", Some(old)) => width_of(old).zip(width_of(value)).and_then(|(a, b)| change(c, a, b, false)),
            _ => None,
        };
        fact(c, x, w, &mut y, label, value, ink, extra);
    }
    if let Some(last) = &s.last {
        fact(c, x, w, &mut y, "Time", &format!("{:.1} s", last.seconds), ink, None);
    }
    if s.files.len() > 1 {
        let all = s.sizes.iter().sum::<u64>();
        let total = match (&s.last, s.expected) {
            (Some(last), _) => Some((last.before, last.after)),
            (_, Expected::About(bytes)) => Some((all, bytes)),
            _ => None,
        };
        if let Some((all, bytes)) = total {
            let extra = change(c, all as f64, bytes as f64, true);
            fact(c, x, w, &mut y, "All files", &file_size(bytes), ink, extra);
        }
    }
    y
}

/// The facts that the options let us expect before the work starts.
fn expected_rows(s: &State, from: Fmt, to: Fmt, facts: &Facts) -> Vec<(&'static str, String)> {
    let o = s.active_options();
    let video = from.family == Family::Video;
    let mut rows = vec![];
    for (label, value) in &facts.rows {
        let value = match *label {
            "Resolution" if facts.size.0 > 0 => {
                let (w, h) = o.fit(facts.size.0, facts.size.1, video);
                if video && (w, h) != facts.size { format!("{} x {}", w / 2 * 2, h / 2 * 2) } else { format!("{w} x {h}") }
            }
            "Frame rate" if o.fps > 0 && (o.fps as f64) < facts.fps => format!("{} per second", o.fps),
            "Length" => match o.range {
                Some((a, b)) if video || from.family == Family::Audio => clock(b - a),
                _ => value.clone(),
            },
            "Color" if (value.starts_with("16") || value.starts_with("32")) && !matches!(to.id, "png" | "tiff" | "exr") => {
                "8 bits per channel".into()
            }
            "Audio" if s.compress() && video && s.value(Control::Kbps) > 0 => {
                format!("{}, {} kbps", crate::engine::media::audio_codec_name(to.id), s.value(Control::Kbps))
            }
            "Audio" if from.family == Family::Audio && to != from => {
                if o.kbps > 0 { format!("{}, {} kbps", to.name, o.kbps) } else { to.name.into() }
            }
            // The video format of the new file, unless the video is copied.
            "Video" if s.how.as_deref() != Some("Copied") => {
                match s.video_out(to) {
                    Some("H.264") => "H264".into(),
                    Some("H.265") => "HEVC".into(),
                    Some(name) => name.to_uppercase(),
                    None => value.clone(),
                }
            }
            _ => value.clone(),
        };
        rows.push((*label, value));
    }
    rows
}

/// Draws one line for an option that cannot change anything. Its tip says why. Returns the used height.
fn off_slider(c: &mut Canvas, hits: &mut Hits, control: Control, x: f32, y: f32, w: f32) -> f32 {
    let name = match control {
        Control::Quality => "Quality",
        Control::Side => "Size",
        Control::Fps => "Frames per second",
        Control::Kbps => "Bit rate",
        Control::Dpi => "Pixels per inch",
        Control::Limit | Control::Goal => "Keep each file under",
        Control::Range => "Part",
    };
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
    let name = match control {
        Control::Quality => "Quality",
        Control::Side => "Size",
        Control::Fps => "Frames per second",
        Control::Kbps => "Bit rate",
        Control::Dpi => "Pixels per inch",
        _ => "Keep each file under",
    };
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
        0 => (quality_place(if now > 0 { now } else { 100 }), if control == Control::Quality { super::state::QUALITY_STEPS } else { 0 }),
        n => (place_of(&stops, now), n as i32 - 1),
    };
    art::drawn(c, hits, s, rect(x, y + 31.0, w, art::DRAWN), art::look_of(s, knob), part, steps, knob);
    31.0 + art::DRAWN + 14.0
}

/// A size in KB as the user types it: 500 for 500 KB, 2.5 for 2.5 MB.
pub fn goal_number(goal: u32) -> String {
    if goal < 1000 { goal.to_string() } else { (goal as f64 / 1000.0).to_string() }
}

/// Time with tenths, for short parts.
pub fn precise(seconds: f64) -> String {
    let whole = seconds.floor();
    format!("{}.{}", clock(whole), ((seconds - whole) * 10.0) as u32)
}

/// The color behind the large preview.
fn preview_color(c: &Canvas, s: &State) -> Color {
    match s.settings.paint(Paint::Preview) {
        AUTO => c.t.base.mix(BLACK, if c.t.dark() { 0.5 } else { 0.08 }).alpha(1.0),
        color => Color::rgb(color),
    }
}

/// The color of texts and icons on that background.
pub fn preview_ink(c: &Canvas, s: &State) -> Color {
    let part = s.settings.part(Num::PreviewOpacity);
    let seen = c.t.base.mix(preview_color(c, s), part);
    if (seen.contrast().brightness() > 0.5) == (c.t.ink.brightness() > 0.5) { c.t.ink } else { seen.contrast() }
}

/// The background of the large preview. The window shows through it if the user wants that.
fn preview_back(c: &mut Canvas, s: &State) {
    let (all, color) = (rect(0.0, 0.0, c.w, c.h), preview_color(c, s));
    let part = s.settings.part(Num::PreviewOpacity);
    if part < 1.0 {
        let blur = s.settings.num(Num::PreviewBlur);
        if blur > 0 {
            c.frost(blur as f32);
        }
        if blur < 8 {
            // The titles of the window would run through the title of the preview.
            c.fill(rect(0.0, 0.0, c.w, TITLE_HEIGHT), 0.0, c.t.base.alpha(1.0));
        }
    }
    c.fill(all, 0.0, color.alpha(part));
}

/// The selected picture over the whole window, with its zoom.
/// Shows or hides the timeline below a video.
fn timeline_button(c: &Canvas, hits: &mut Hits, r: Rect, on: bool) {
    let hover = hits.add(r, Hit::Do(Do::Pages));
    if hover {
        c.fill(r, small_radius(c), c.t.ink(0.10));
    }
    let color = c.t.ink(if hover { TEXT } else { DIM });
    let frame = rect((r.x + r.w / 2.0 - 7.5).round(), (r.y + r.h / 2.0 - 6.5).round(), 15.0, 13.0);
    c.stroke(frame, 3.0, color);
    c.fill(rect(frame.x + 1.0, frame.y + 8.0, 13.0, 1.0), 0.0, color);
    if on {
        c.fill(rect(frame.x + 1.0, frame.y + 9.0, 13.0, 3.0), 0.0, color.alpha(0.35));
    }
}

pub fn large_preview(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    hits.add(rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT), Hit::Large(false));
    preview_back(c, s);
    let ink = preview_ink(c, s);
    if s.merge() && s.in_pages() {
        // Also after an error, so that the next change tries again.
        s.leaf_wants[0] = vec![0];
    }
    let height = c.h - TITLE_HEIGHT - editor::BAR;
    let film = s.timed() && s.draft.as_ref().is_none_or(|d| d.problem.is_none());
    if film || s.merge() && s.in_pages() && s.draft.as_ref().is_some_and(|d| d.problem.is_none() && d.pages > 0) {
        editor::editor(c, s, hits);
        let side = s.editor.side.w;
        // The bar at the top has the color of the panels, not of the background.
        let ink = if s.editor.top.is_some() { c.t.ink } else { ink };
        let old = c.t.ink;
        let light = c.t.accent.alpha(0.13);
        c.shade(rect(0.0, 0.0, c.w - s.editor.options.w, TITLE_HEIGHT), 0.0, light, light.alpha(0.03));
        c.t.ink = ink;
        editor::back(c, hits);
        c.t.ink = old;
        let many = s.draft.as_ref().is_some_and(|d| d.pages > 1);
        let left = editor::title_at(side, many || film);

        if s.draft.as_ref().is_some_and(|d| d.pages > 1) {
            if side == 0.0 {
                c.t.ink = ink;
            }
            layout_button(c, hits, rect(90.0, 8.0, 36.0, 28.0), false, side > 0.0, Hit::Do(Do::Pages));
        }
        if film {
            c.t.ink = ink;
            timeline_button(c, hits, rect(90.0, 8.0, 36.0, 28.0), s.settings.on(Flag::EditorPages));
        }
        c.t.ink = old;
        // At the right are the tools or the buttons.
        let end = if let Some(x) = s.editor.top {
            x - 12.0
        } else {
            editor::title_end(c, s.editor.options.w)
        };
        if s.editor.options.w == 0.0 {
            super::home::small_export(c, s, hits, rect(c.w - 188.0 - editor::EXPORT, 8.0, editor::EXPORT, 28.0));
        }
        c.t.ink = ink;
        super::merge::title(c, s, hits, left, (end - left).max(0.0));
        c.t.ink = old;
        return;
    }
    if s.merge() {
        let old = std::mem::replace(&mut c.t.ink, ink);
        super::merge::title(c, s, hits, 20.0, c.w - 240.0);
        c.t.ink = old;
    } else {
        c.text(&preview_name(s), rect(20.0, 8.0, c.w - 240.0, 28.0), Medium, 14.0, Left, ink.alpha(TEXT));
    }
    // Compare has both files on screen.
    let steps = s.files.len() > 1 && !s.compare();
    let edge = if steps { 48.0 } else { 24.0 };
    let (seconds, pages) = lengths(s);
    shot(c, s, hits, rect(edge, TITLE_HEIGHT + 4.0, c.w - edge * 2.0, height - 4.0), true);
    editor::short_bar(c, s, hits, pages > 1 || seconds > 0.2);

    if steps {
        let old = std::mem::replace(&mut c.t.ink, ink);
        for (x, icon, step) in [(6.0, glyph::LEFT, -1), (c.w - 42.0, glyph::RIGHT, 1)] {
            icon_button(c, hits, rect(x, c.h / 2.0 - 24.0, 36.0, 48.0), icon, 16.0, Hit::Step(step));
        }
        c.t.ink = old;
    }
}
