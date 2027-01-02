//! What the editor of a merged sound has of its own: the view of the whole sound, its clips with their waves,
//! and the options for tone, effects and pauses.

use super::editor::{self, Dial, Do, Row};
use super::film::{self, Cut, Track};
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::loader::Want;
use super::merge;
use super::panel;
use super::state::{Group, Hit, Knob, State};
use super::view::*;
use crate::engine::media::tape as sound;
use crate::engine::merge::{BLENDS, DIP, EFFECTS, Join, Kind, OVERLAPS, PLAIN, QUIET, SILENCE, Touch};
use crate::engine::player::{BANDS, HERTZ, Meter};
use crate::settings::Flag;

pub const CLIP_TABS: &[&str] = &["Sound", "Tone", "Effects", "Speed"];
pub const WHOLE_TABS: &[&str] = &["Info", "Sound", "Transitions"];

/// The height of a clip, and of the line with its name.
pub const HIGH: f32 = 150.0;
const NAME: f32 = 18.0;
/// The shortest pause that goes away, and the shortest sound that stays, in seconds.
const PAUSE: f64 = 0.6;
const LEAST: f64 = 0.2;
/// A sound that plays backwards must fit into the memory.
const LONGEST_BACK: f64 = 600.0;

impl State {
    pub fn can_reverse(&self) -> bool {
        let track = self.clip_now().and_then(|i| self.tracks()?.0.get(i).copied());
        track.is_some_and(|t| t.to - t.from <= LONGEST_BACK)
    }

    /// True once the timeline knows the loudness of all files.
    pub fn tapes_ready(&self) -> bool {
        self.files.iter().all(|f| self.tapes.get(f).is_some_and(|w| !w.is_empty()))
    }

    /// Takes the pauses out of the chosen sound, or out of all of them.
    pub fn cut_pauses(&mut self) {
        let Some((tracks, before)) = self.tracks().filter(|_| self.running.is_none() && self.tapes_ready()) else { return };
        let (chosen, place) = (self.editor.film.clip, self.place());
        let (mut all, mut count): (Vec<Cut>, usize) = (vec![], 0);
        for (i, (cut, track)) in self.cuts().into_iter().zip(&tracks).enumerate() {
            let found = if chosen.is_none_or(|c| c == i) { sound::pauses(&self.tapes[&cut.file], track.from, track.to, PAUSE) } else { vec![] };
            // What is left between the pauses.
            let (mut parts, mut from) = (vec![], cut.from);
            for (a, b) in &found {
                if a - from.max(track.from) >= LEAST {
                    parts.push((from, *a));
                }
                from = *b;
            }
            if track.to - from >= LEAST {
                parts.push((from, cut.to));
            }
            if found.is_empty() || parts.is_empty() {
                all.push(cut);
                continue;
            }
            count += found.len();
            if cut.touch.back {
                parts.reverse();
            }
            let last = parts.len() - 1;
            for (n, (from, to)) in parts.into_iter().enumerate() {
                let round = |t: f64| if t.is_finite() { (t * 1000.0).round() / 1000.0 } else { t };
                let mut one = Cut { from: round(from), to: round(to), ..cut.clone() };
                if n > 0 {
                    one.touch.rise = 0;
                }
                if n < last {
                    one.touch.fall = 0;
                    // The option for all files puts nothing between the parts of one.
                    one.join = Some(Join { kind: PLAIN, ..Default::default() });
                }
                all.push(one);
            }
        }
        if count == 0 {
            self.editor.film.note = "There is no pause".into();
            return;
        }
        self.set_cuts(all);
        self.editor.film.clip = None;
        let gone = before - self.tracks().map_or(before, |t| t.1);
        self.seek(place);
        self.editor.film.note = format!("{count} pause{} removed, {:.1} s shorter", if count == 1 { "" } else { "s" }, gone);
    }
}

/// Gives a sound the values that a tab of the options has for another one.
pub fn give(tab: usize, a: &Touch, b: &mut Touch) {
    match tab {
        0 => (b.volume, b.rise, b.fall, b.pan) = (a.volume, a.rise, a.fall, a.pan),
        1 => (b.bass, b.middle, b.treble, b.clean, b.even) = (a.bass, a.middle, a.treble, a.clean, a.even),
        2 => (b.effect, b.pitch) = (a.effect, a.pitch),
        _ => b.speed = a.speed,
    }
}

/// The options of the open tab of a sound.
pub fn clip_tab(tab: usize) -> Vec<Row> {
    let slider = |name, dial| Row::Slider(name, dial);
    let mut rows = match tab {
        0 => vec![slider("Volume", Dial::Loud), slider("Fade in", Dial::Rise), slider("Fade out", Dial::Fall), slider("Left and right", Dial::Side)],
        1 => vec![slider("Bass", Dial::Bass), slider("Middle", Dial::Middle), slider("Treble", Dial::Treble), slider("Less noise", Dial::Clean), slider("Even loudness", Dial::Even)],
        2 => vec![Row::Effects, slider("Pitch in semitones", Dial::Pitch)],
        _ => vec![slider("Speed", Dial::Speed), Row::Ends, Row::Pauses],
    };
    rows.push(Row::Acts);
    rows
}

/// The options of the whole sound in the tabs next to its facts.
pub fn whole_tab(s: &State) -> Vec<Row> {
    let of = |group: Group| merge::sections(s, Kind::Audio).into_iter().filter(move |p| p.0 == group).flat_map(|p| p.2).map(Row::Merge);
    if s.editor.film.whole_tab == 1 {
        return of(Group::Sound).chain([Row::Pauses]).collect();
    }
    let about = if s.cuts().len() > 1 {
        "Drag one between two sounds in the timeline, or click the plus between them."
    } else {
        "A transition goes between two sounds. Split the sound or add another one."
    };
    [Row::Note(about), Row::Joins].into_iter().chain(of(Group::Transitions)).collect()
}

/// The button that takes the pauses out. Returns the height.
pub fn pauses(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    let b = rect(x, y, w, 30.0);
    let can = s.running.is_none() && s.tapes_ready();
    let hover = can && hits.add(b, Hit::Do(Do::Pauses));
    c.fill(b, small_radius(c), c.t.ink(if hover { 0.13 } else { 0.06 }));
    c.text("Take out the pauses", b, Regular, 12.5, Center, c.t.ink(if can { TEXT } else { 0.3 }));
    c.text("Pauses of more than 0.6 seconds go away.", rect(x, y + 33.0, w, 20.0), Regular, 11.5, Left, c.t.ink(FAINT + 0.06));
    53.0
}

/// The effects as cards with a small drawing of a wave. Returns the height.
pub fn effects(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    const GAP: f32 = 8.0;
    let columns = ((w + GAP) / 84.0).floor().clamp(3.0, 5.0) as usize;
    let wide = (w + GAP) / columns as f32 - GAP;
    let high = 44.0;
    let now = s.clip_now().and_then(|i| s.cuts().get(i).map(|c| c.touch.effect)).unwrap_or(0);
    for (i, (name, _)) in EFFECTS.iter().enumerate() {
        let r = rect(x + (i % columns) as f32 * (wide + GAP), y + (i / columns) as f32 * (high + 26.0), wide, high);
        let hover = hits.add(rect(r.x, r.y, r.w, high + 20.0), Hit::Do(Do::Effect(i)));
        let on = now == i;
        c.fill(r, 5.0, if on { c.t.accent.alpha(0.22) } else { c.t.ink(if hover { 0.10 } else { 0.055 }) });
        if on {
            c.stroke(r, 5.0, c.t.accent.alpha(1.0));
        }
        let ink = if on { c.t.accent.mix(c.t.ink, 0.3).alpha(1.0) } else { c.t.ink(if hover { TEXT } else { DIM + 0.1 }) };
        effect_picture(c, i, r.x + r.w / 2.0, r.y + r.h / 2.0, ink);
        c.text(name, rect(r.x - 3.0, r.y + high + 1.0, wide + 6.0, 20.0), Regular, 11.0, Center, c.t.ink(if on || hover { TEXT } else { DIM + 0.1 }));
    }
    EFFECTS.len().div_ceil(columns) as f32 * (high + 26.0)
}

fn effect_picture(c: &Canvas, effect: usize, x: f32, y: f32, ink: Color) {
    let bars = |list: &[(f32, f32, f32)]| {
        for (at, h, k) in list {
            c.fill(rect(x + at - 1.0, y - h, 2.0, h * 2.0), 1.0, ink.alpha(ink.3 * k));
        }
    };
    match EFFECTS[effect].0 {
        "None" => {
            c.ring(x, y, 8.0, 1.4, ink);
            c.sketch(x, y, &[(-5.6, 5.6), (5.6, -5.6)], false, 1.4, ink);
        }
        // Only the middle of the ranges is left.
        "Phone" => bars(&[(-15.0, 1.0, 0.5), (-10.0, 1.0, 0.5), (-5.0, 9.0, 1.0), (0.0, 12.0, 1.0), (5.0, 9.0, 1.0), (10.0, 1.0, 0.5), (15.0, 1.0, 0.5)]),
        "Radio" => bars(&[(-15.0, 5.0, 1.0), (-10.0, 8.0, 1.0), (-5.0, 8.0, 1.0), (0.0, 8.0, 1.0), (5.0, 8.0, 1.0), (10.0, 8.0, 1.0), (15.0, 5.0, 1.0)]),
        "Muffled" => bars(&[(-15.0, 12.0, 1.0), (-10.0, 11.0, 1.0), (-5.0, 8.0, 1.0), (0.0, 4.0, 1.0), (5.0, 1.5, 0.7), (10.0, 1.0, 0.5), (15.0, 1.0, 0.5)]),
        "Echo" => bars(&[(-15.0, 12.0, 1.0), (-11.0, 8.0, 1.0), (-1.0, 8.0, 0.65), (3.0, 5.0, 0.65), (12.0, 5.0, 0.4), (16.0, 3.0, 0.4)]),
        "Hall" => {
            let one = |i: usize| (-16.0 + i as f32 * 3.2, 12.0 * 0.8f32.powi(i as i32), 1.0 - i as f32 * 0.07);
            bars(&std::array::from_fn::<_, 11, _>(one));
        }
        _ => c.sketch(x, y, &[(-16.0, 7.0), (-16.0, -7.0), (-8.0, -7.0), (-8.0, 7.0), (0.0, 7.0), (0.0, -7.0), (8.0, -7.0), (8.0, 7.0), (16.0, 7.0), (16.0, -7.0)], false, 1.5, ink),
    }
}

/// How loud both sounds are at a part of a transition, from 0 to 1.
fn levels(kind: usize, part: f64) -> (f32, f32) {
    let join = Some(Join { kind, way: 0, tenths: 10 });
    let touch = Touch::default();
    let none = (None, 0.0);
    let (a, b) = match kind {
        k if k < OVERLAPS => (sound::strength(&touch, [none, (join, 1.0)], 9.0 + part, 10.0), sound::strength(&touch, [(join, 1.0), none], part, 10.0)),
        // Each side has half of the time.
        DIP if part < 0.5 => (sound::strength(&touch, [none, (join, 0.0)], 9.5 + part, 10.0), 0.0),
        DIP => (0.0, sound::strength(&touch, [(join, 0.0), none], part - 0.5, 10.0)),
        _ => ((part < 0.25) as u8 as f64, (part > 0.75) as u8 as f64),
    };
    (a as f32, b as f32)
}

/// A drawing of a transition: the first sound is gray, and the next one has the accent color.
pub fn blend_picture(c: &Canvas, kind: usize, r: Rect) {
    let (a, b) = (c.t.base.mix(c.t.ink, 0.42).alpha(1.0), c.t.accent.mix(c.t.base, 0.1).alpha(1.0));
    c.fill(r, 4.0, c.t.base.mix(c.t.ink, 0.12).alpha(1.0));
    let inner = r.inset(6.0, 6.0);
    let count = (inner.w / 3.0).floor().max(4.0) as usize;
    // The ends show each sound alone.
    let bump = [0.55f32, 0.9, 0.7, 1.0, 0.6, 0.85, 0.5];
    for i in 0..count {
        let part = ((i as f64 + 0.5) / count as f64 - 0.12) / 0.76;
        let (one, two) = levels(kind.min(BLENDS.len() - 1), part.clamp(0.0, 1.0));
        let (x, k) = (inner.x + i as f32 * inner.w / count as f32, bump[i % bump.len()]);
        for (level, color) in if one > two { [(one, a), (two, b)] } else { [(two, b), (one, a)] } {
            if level > 0.02 {
                let h = (inner.h * level * k).max(1.5);
                c.fill(rect(x, inner.y + (inner.h - h) / 2.0, 2.0, h), 1.0, color);
            }
        }
    }
}

/// The color of a clip. Files next to each other in the list have different ones.
fn paint(c: &Canvas, s: &State, cut: &Cut) -> Color {
    let file = s.files.iter().position(|f| *f == cut.file).unwrap_or(0);
    c.t.base.mix(c.t.accent, [0.30, 0.20][file % 2]).mix(c.t.ink, [0.0, 0.05][file % 2]).alpha(1.0)
}

pub fn ground(c: &Canvas, s: &State, cuts: &[Cut], i: usize, r: Rect) {
    c.fill(r, 6.0, paint(c, s, &cuts[i]));
    c.fill(rect(r.x, r.y + NAME, r.w, r.h - NAME), 6.0, c.t.base.alpha(0.35));
}

/// The transitions at both ends of a clip, with the seconds that they cover.
fn sides(cuts: &[Cut], clips: &[(Track, Rect)], i: usize) -> [(Option<Join>, f64); 2] {
    let side = |i: usize| (cuts[i].join, sound::overlap(cuts[i].join, clips[i].0.len, clips[i + 1].0.len));
    [if i > 0 { side(i - 1) } else { (None, 0.0) }, if i + 1 < cuts.len() { side(i) } else { (None, 0.0) }]
}

/// The name of a sound and its wave, with the volume, the fades and the transitions in it.
pub fn clip(c: &mut Canvas, s: &mut State, cuts: &[Cut], clips: &[(Track, Rect)], i: usize, view: Rect) {
    let (cut, (track, r)) = (&cuts[i], clips[i]);
    let t = cut.touch;
    let wave = s.tapes.get(&cut.file).cloned();
    if wave.is_none() {
        s.wants.push(Want::Tape(cut.file.clone()));
    }
    let area = rect(r.x, r.y + NAME, r.w, r.h - NAME);
    let middle = area.y + area.h / 2.0;
    if let Some(all) = wave.filter(|w| !w.is_empty()) {
        let ends = sides(cuts, clips, i);
        let level = if s.settings.on(Flag::MergeLevel) { s.ears.get(&cut.file).map_or(0.0, |e| e.2) } else { 0.0 };
        let gain = (t.gain() * 10f64.powf(level / 20.0)) as f32;
        let k = track.len / r.w.max(1.0) as f64;
        let soft = c.t.accent.mix(c.t.ink, 0.25);
        let half = area.h / 2.0 - 6.0;
        // The columns hold on to the clip, so that the wave does not flicker when the timeline scrolls.
        let mut x = r.x + ((view.x - r.x).max(0.0) / 2.0).floor() * 2.0;
        while x < (r.x + r.w - 1.0).min(view.x + view.w) {
            let own = (x - r.x) as f64 * k;
            let second = |own: f64| if t.back { track.to - own * track.speed } else { track.from + own * track.speed };
            let (a, b) = (second(own), second(own + 2.0 * k));
            let [peak, mean] = sound::loud_between(&all, a.min(b), a.max(b));
            let gain = gain * sound::strength(&t, ends, own + k, track.len) as f32;
            let most = peak * gain;
            let tall = |v: f32| (v.min(1.0) * half).max(0.5);
            c.fill(rect(x, middle - tall(most), 1.5, tall(most) * 2.0), 0.0, if most > 1.0 { c.t.status(WARM).alpha(0.9) } else { soft.alpha(0.55) });
            c.fill(rect(x, middle - tall(mean * gain), 1.5, tall(mean * gain) * 2.0), 0.0, soft.mix(c.t.ink, 0.45).alpha(0.95));
            x += 2.0;
        }
    } else {
        c.fill(rect(r.x, middle - 0.5, r.w, 1.0), 0.0, c.t.ink(0.3));
    }
    let mut words = vec![film::file_name(cut), panel::precise(track.len + 1e-6)];
    if t.speed != 100 {
        words.push(format!("{}x", t.speed as f64 / 100.0));
    }
    if t.volume != 0 {
        words.push(if t.volume < QUIET { "Muted".into() } else { film::decibels(t.volume) });
    }
    if t.back {
        words.push("Backwards".into());
    }
    if t.effect > 0 {
        words.push(EFFECTS[t.effect].0.into());
    }
    // A transition covers the end of the name.
    let shared = |i: usize| (clips[i].0.start + clips[i].0.len - clips[i + 1].0.start).max(0.0);
    let before = if i > 0 { shared(i - 1) } else { 0.0 };
    let left = (r.x + (before / track.len.max(1e-3)) as f32 * r.w).max(view.x) + 9.0;
    let next = if i + 1 < clips.len() { shared(i) } else { 0.0 };
    let end = r.x + r.w - (next / track.len.max(1e-3)) as f32 * r.w;
    let room = end.min(view.x + view.w) - left - 9.0;
    while words.len() > 1 && c.measure(&words.join("   "), Medium, 10.5) > room {
        words.pop();
    }
    if room > 16.0 {
        c.text(&words.join("   "), rect(left, r.y, room, NAME), Medium, 10.5, Left, c.t.ink(0.92));
    }
}

/// The place of a transition in the timeline, with the way that both volumes go.
pub fn crossing(c: &Canvas, join: Option<Join>, r: Rect, view: Rect, strong: bool) {
    let Some(kind) = join.map(|j| j.kind) else { return };
    let r = rect(r.x, r.y + NAME, r.w, r.h - NAME);
    c.fill(r, 4.0, c.t.ink(if strong { 0.13 } else { 0.07 }));
    if kind == SILENCE {
        let y = r.y + r.h / 2.0;
        return c.dashes(rect(r.x + 3.0, y, (r.w - 6.0).max(1.0), 0.5), 0.0, c.t.ink(0.5));
    }
    let count = (r.w / 3.0).clamp(8.0, 60.0) as usize;
    let place = |i: usize| i as f32 / count as f32;
    for side in 0..2 {
        let point = |i: usize| {
            let both = levels(kind, place(i) as f64);
            let level = if side == 0 { both.0 } else { both.1 };
            (r.x + place(i) * r.w, r.y + r.h - 5.0 - level * (r.h - 10.0))
        };
        let points: Vec<_> = (0..=count).map(point).filter(|p| p.0 >= view.x - 4.0 && p.0 <= view.x + view.w + 4.0).collect();
        c.lines(&points, 3.4, c.t.base.alpha(0.6));
        c.lines(&points, 1.6, c.t.ink(if strong { 1.0 } else { 0.85 }));
    }
}

/// The whole new sound with its ranges and its two levels, above the timeline.
pub fn stage(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    let Some(d) = s.draft.as_ref().filter(|d| !d.loud.is_empty()) else {
        return c.text("Listening to the sounds...", r, Regular, 14.0, Center, c.t.ink(FAINT));
    };
    let meter = s.playing.as_ref().map_or_else(Meter::default, |p| p.meter.clone());
    let plate = editor::panel_color(c);
    c.fill(r, 10.0, plate);
    c.stroke(r, 10.0, c.t.ink(0.10));
    let r = r.inset(16.0, 14.0);
    let side = if r.w > 420.0 { 58.0 } else { 0.0 };
    let main = rect(r.x, r.y, r.w - side - if side > 0.0 { 18.0 } else { 0.0 }, r.h);
    let low = if r.h > 170.0 { (r.h * 0.36).min(190.0) } else { 0.0 };
    let top = rect(main.x, main.y, main.w, main.h - low - if low > 0.0 { 16.0 } else { 0.0 });
    let seconds = s.play_length().max(0.01);
    overview(c, s, hits, top, &d.loud, seconds);
    if low > 0.0 {
        spectrum(c, &meter, rect(main.x, main.y + main.h - low, main.w, low));
    }
    if side > 0.0 {
        levels_view(c, &meter, rect(r.x + r.w - side, r.y, side, r.h));
    }
}

/// The loudness of the whole sound. A click or a drag goes to that moment.
fn overview(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, all: &[f32], seconds: f64) {
    let hover = hits.add(r, Hit::Slide(Knob::Place));
    let (place, middle) = (s.place(), r.y + r.h / 2.0);
    let count = (r.w / 3.0).floor().max(1.0) as usize;
    let step = r.w / count as f32;
    let at = |t: f64| r.x + (t / seconds).clamp(0.0, 1.0) as f32 * r.w;
    // The chosen sound has a ground of its own.
    let tracks = s.tracks().map(|t| t.0).unwrap_or_default();
    if let Some(t) = s.editor.film.clip.and_then(|i| tracks.get(i)) {
        c.fill(rect(at(t.start), r.y, (at(t.start + t.len) - at(t.start)).max(2.0), r.h), 5.0, c.t.ink(0.055));
    }
    for i in 0..count {
        let part = |i: usize| i * all.len() / count;
        let loud = all[part(i)..part(i + 1).max(part(i) + 1).min(all.len())].iter().fold(0.0f32, |a, b| a.max(*b));
        let over = (i as f64 + 0.5) / count as f64 * seconds < place;
        let h = (loud * (r.h - 4.0)).max(2.0);
        c.fill(rect(r.x + i as f32 * step, middle - h / 2.0, 2.0, h), 1.0, if over { c.t.accent.alpha(1.0) } else { c.t.ink(0.30) });
    }
    for t in tracks.iter().skip(1) {
        if tracks.len() < 60 {
            c.fill(rect(at(t.start) - 0.5, r.y, 1.0, r.h), 0.0, c.t.ink(0.16));
        }
    }
    let x = at(place);
    c.fill(rect(x - 1.0, r.y - 2.0, 2.0, r.h + 4.0), 1.0, c.t.ink(TEXT));
    let mouse = s.editor.mouse;
    if hover && r.contains(mouse.0, mouse.1) {
        c.fill(rect(mouse.0 - 0.5, r.y, 1.0, r.h), 0.0, c.t.ink(0.45));
        let text = panel::precise(((mouse.0 - r.x) / r.w) as f64 * seconds + 1e-6);
        let wide = c.measure(&text, Medium, 11.0) + 14.0;
        let b = rect((mouse.0 + 8.0).min(r.x + r.w - wide), r.y + 2.0, wide, 20.0);
        c.fill(b, 5.0, c.t.base.alpha(0.92));
        c.text(&text, b, Medium, 11.0, Center, c.t.ink(TEXT));
    }
}

/// The ranges of what plays now, from low to high.
fn spectrum(c: &mut Canvas, meter: &Meter, r: Rect) {
    let bars = rect(r.x, r.y, r.w, r.h - 18.0);
    c.fill(rect(r.x, r.y - 8.0, r.w, 1.0), 0.0, c.t.ink(0.08));
    let step = bars.w / BANDS as f32;
    for (i, level) in meter.bands.iter().enumerate() {
        let h = (level * bars.h).max(2.0);
        let color = c.t.accent.mix(c.t.ink, 0.35 * i as f32 / BANDS as f32);
        c.fill(rect(bars.x + i as f32 * step, bars.y + bars.h - h, (step - 2.0).max(1.0), h), 1.5, color.alpha(if *level > 0.0 { 0.35 + 0.6 * level } else { 0.25 }));
    }
    for (hertz, name) in [(60.0f32, "60 Hz"), (250.0, "250"), (1000.0, "1k"), (4000.0, "4k"), (12000.0, "12k")] {
        let x = bars.x + (hertz / HERTZ.0).ln() / (HERTZ.1 / HERTZ.0).ln() * bars.w;
        c.text(name, rect(x - 30.0, r.y + r.h - 16.0, 60.0, 16.0), Regular, 10.5, Center, c.t.ink(FAINT));
    }
}

/// The decibels at the lower end of the two levels.
const DEEP: f32 = 60.0;

/// The left and the right side in decibels.
fn levels_view(c: &mut Canvas, meter: &Meter, r: Rect) {
    let bars = rect(r.x, r.y, r.w, r.h - 18.0);
    let place = |db: f32| bars.y + bars.h * (-db / DEEP).clamp(0.0, 1.0);
    for db in [0.0, -6.0, -12.0, -24.0, -40.0, -60.0] {
        let y = place(db);
        c.text(&format!("{db}"), rect(r.x + 32.0, y - 8.0, r.w - 32.0, 16.0), Regular, 10.0, Right, c.t.ink(FAINT));
    }
    for (i, name) in ["L", "R"].into_iter().enumerate() {
        let b = rect(bars.x + i as f32 * 15.0, bars.y, 11.0, bars.h);
        c.fill(b, 3.0, c.t.ink(0.07));
        let level = meter.sides[i];
        let db = 20.0 * level.max(1e-6).log10();
        if db > -DEEP {
            let y = place(db);
            // Close to the most, the color warns.
            let color = if db > -1.0 { c.t.status(WARM) } else { c.t.accent };
            c.fill(rect(b.x, y, b.w, b.y + b.h - y), 3.0, color.alpha(1.0));
        }
        c.text(name, rect(b.x - 4.0, r.y + r.h - 16.0, b.w + 8.0, 16.0), Regular, 10.5, Center, c.t.ink(FAINT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::preview::Facts;
    use crate::settings::{Num, Settings, Tool};
    use std::sync::Arc;

    /// a.wav with 8 seconds and b.wav with 6 seconds. From 2 to 4 seconds, a.wav is silent.
    fn open() -> State {
        crate::engine::VIDEO_TEST.set(true);
        let mut s = State::new(Settings::default());
        s.tool = Tool::Merge;
        s.set_files(vec!["a.wav".into(), "b.wav".into()]);
        for (file, seconds) in [("a.wav", 8.0), ("b.wav", 6.0)] {
            s.facts.insert(file.into(), Facts { seconds, ..Default::default() });
            let fine = sound::FINE as f64;
            let loud = |i: usize| if file == "a.wav" && (2.0..4.0).contains(&(i as f64 / fine)) { [0.0; 2] } else { [0.5, 0.3] };
            s.tapes.insert(file.into(), Arc::new((0..(seconds * fine) as usize).map(loud).collect()));
        }
        s.editor.film.area = rect(0.0, 0.0, 600.0, 200.0);
        s
    }

    fn starts(s: &State) -> Vec<f64> {
        s.tracks().unwrap().0.iter().map(|t| (t.start * 100.0).round() / 100.0).collect()
    }

    #[test]
    fn transitions_change_the_length() {
        let mut s = open();
        assert!(s.tape() && s.timed() && !s.film() && !s.edited());
        for (kind, length) in [(0, 13.0), (DIP, 14.0), (SILENCE, 15.0)] {
            s.put_join(0, kind);
            assert_eq!(s.merged_length(), Some(length));
        }
        s.drop_joint();
        assert_eq!((starts(&s), s.merged_length()), (vec![0.0, 8.0], Some(14.0)));
    }

    #[test]
    fn the_option_for_all_sounds_works_after_an_edit() {
        let mut s = open();
        s.settings.set_num(Num::MergeSoundCross, 20);
        s.settings.set_num(Num::MergeSoundJoin, 1);
        assert_eq!(starts(&s), [0.0, 6.0]);
        // Without its transition, a cut stays plain, also in the merge.
        s.pick_joint(0);
        s.drop_joint();
        assert_eq!((starts(&s), s.merge_items()[0].join.map(|j| j.kind)), (vec![0.0, 8.0], Some(PLAIN)));
        // A new choice for all replaces it.
        s.settings.set_num(Num::MergeSoundJoin, 2);
        assert_eq!(starts(&s), [0.0, 10.0]);
    }

    #[test]
    fn the_parts_of_a_sound_have_no_transition() {
        let mut s = open();
        s.settings.set_num(Num::MergeSoundCross, 10);
        s.settings.set_num(Num::MergeSoundJoin, 1);
        s.seek(5.0);
        s.act_film(Do::Split);
        assert_eq!(starts(&s), [0.0, 5.0, 7.0]);
    }

    #[test]
    fn a_sound_that_plays_backwards_splits_at_the_line() {
        let mut s = open();
        s.editor.film.clip = Some(0);
        s.act_film(Do::Back);
        s.seek(3.0);
        s.act_film(Do::Split);
        let parts: Vec<_> = s.tracks().unwrap().0.iter().map(|t| (t.start, t.from, t.to)).collect();
        assert_eq!(parts, [(0.0, 5.0, 8.0), (3.0, 0.0, 5.0), (8.0, 0.0, 6.0)]);
        // Delete left takes the start of what the user hears, which is the end of the part.
        s.editor.film.clip = Some(1);
        s.seek(4.0);
        s.act_film(Do::CutLeft);
        assert_eq!(s.tracks().unwrap().0[1].to, 4.0);
    }

    #[test]
    fn pauses_go_away_and_come_back() {
        let mut s = open();
        s.act_film(Do::Pauses);
        let (tracks, end) = s.tracks().unwrap();
        assert_eq!(tracks.len(), 3);
        assert!((12.0..12.5).contains(&end), "{end}");
        assert!(s.editor.film.note.starts_with("1 pause removed"));
        // No pause is left.
        s.act_film(Do::Pauses);
        assert_eq!((s.cuts().len(), s.editor.film.note.as_str()), (3, "There is no pause"));
        s.undo_ink(false);
        assert_eq!((s.cuts().len(), s.edited()), (2, false));
    }

    #[test]
    fn each_tab_gives_its_own_values() {
        let from = Touch { volume: 30, pan: -20, bass: 4, clean: 50, effect: 2, pitch: 3, speed: 150, ..Default::default() };
        let mut to = Touch::default();
        give(1, &from, &mut to);
        assert_eq!((to.bass, to.clean, to.volume, to.effect, to.speed), (4, 50, 0, 0, 100));
        (0..CLIP_TABS.len()).for_each(|t| give(t, &from, &mut to));
        assert_eq!(to, from);
    }
}
