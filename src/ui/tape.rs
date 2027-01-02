//! What the editor of a merged sound has of its own: the view of the whole sound, its clips with their waves,
//! and the options for tone, effects and pauses.

use super::editor::{self, Dial, Do, Page, Row, Section};
use super::film::{self, Cut, Track};
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::loader::Want;
use super::merge;
use super::panel;
use super::state::{Group, Hit, Knob, State};
use super::view::*;
use crate::engine::media::tape as sound;
use crate::engine::merge::{BLENDS, DIP, Join, Kind, PLAIN, SILENCE, Touch};
use crate::engine::effects::{Chosen, EFFECTS, LOOKS};
use crate::engine::player::{BANDS, HERTZ, Meter};
use crate::settings::Flag;

pub const CLIP_TABS: &[&str] = &["Sound", "Tone", "Effects", "Speed"];
pub const WHOLE_TABS: &[&str] = &["Sound", "Transitions", "Info"];

/// The height of a clip, and of the line with its name.
pub const HIGH: f32 = 150.0;
const NAME: f32 = 18.0;
/// The shortest pause that goes away, and the shortest sound that stays, in seconds.
const PAUSE: f64 = 0.6;
const LEAST: f64 = 0.2;
/// The sound of a clip that plays backwards must fit into the memory.
const LONGEST_BACK: f64 = 600.0;

impl State {
    pub fn can_reverse(&self) -> bool {
        let track = self.clip_now().and_then(|i| self.tracks()?.0.get(i).copied());
        track.is_some_and(|t| t.to - t.from <= LONGEST_BACK)
    }

    /// True once the timeline knows the loudness of all files.
    pub fn tapes_ready(&self) -> bool {
        let known = |f: &std::path::PathBuf| self.tapes.get(f);
        // A video can be without sound.
        self.files.iter().all(|f| known(f).is_some_and(|w| self.film() || !w.is_empty())) && self.files.iter().any(|f| known(f).is_some_and(|w| !w.is_empty()))
    }

    /// Takes the pauses out of the chosen sound, or out of all of them.
    pub fn cut_pauses(&mut self) {
        let Some((tracks, before)) = self.tracks().filter(|_| self.running.is_none() && self.tapes_ready()) else { return };
        let (chosen, place) = (self.editor.film.clip, self.place());
        let (mut all, mut count): (Vec<Cut>, usize) = (vec![], 0);
        for (i, (cut, track)) in self.cuts().into_iter().zip(&tracks).enumerate() {
            // The pictures of a clip that plays backwards take too much work for many small parts.
            let (wave, whole) = (&self.tapes[&cut.file], self.film() && cut.touch.back);
            let found = if chosen.is_none_or(|c| c == i) && !wave.is_empty() && !whole { sound::pauses(wave, track.from, track.to, PAUSE) } else { vec![] };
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
                // Each part keeps what the effects do in its time.
                let own = |t: f64| (if cut.touch.back { track.to - t } else { t - track.from }) / track.speed;
                let (a, b) = if cut.touch.back { (own(to), own(from)) } else { (own(from), own(to)) };
                film::keep_effects(&mut one.touch, a.max(0.0), if n == last { f64::INFINITY } else { b });
                if n > 0 {
                    one.touch.rise = 0;
                }
                if n < last {
                    one.touch.fall = 0;
                    // The option for all sounds puts nothing between the parts of one.
                    one.join = self.tape().then(|| Join { kind: PLAIN, ..Default::default() });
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
pub fn clip_page(s: &State) -> Page {
    let slider = |name, dial| Row::Slider(name, dial);
    let mut page = Page { last: vec![Row::Acts], ..Default::default() };
    page.cards = match s.editor.film.tab {
        0 => loud(s),
        1 => vec![
            Section::new(Group::Bass, "Tone", String::new(), vec![Row::Tones]),
            Section::new(Group::Clean, "Cleaner sound", String::new(), vec![slider("Less noise", Dial::Clean), slider("Even loudness", Dial::Even)]),
        ],
        2 => {
            page.first = vec![Row::Effects(false)];
            let one = &EFFECTS[s.effect_now(false).kind];
            if s.effect_now(false).kind > 0 {
                page.first.push(Row::Note(film::PULL));
            }
            let mut cards = vec![];
            if !one.tunes.is_empty() {
                cards.push(Section::new(Group::Tune, one.name, String::new(), tune_rows(s)));
            }
            cards.push(Section::new(Group::Pitch, "Pitch", editor::dial_text(s, Dial::Pitch), vec![slider("Semitones", Dial::Pitch)]));
            cards
        }
        _ => speed(s),
    };
    page
}

/// The volume of a clip, and how its sound starts and ends.
pub fn loud(s: &State) -> Vec<Section> {
    let slider = |name, dial| Row::Slider(name, dial);
    let fades = [Dial::Rise, Dial::Fall].map(|d| editor::dial_text(s, d)).join(", ");
    vec![
        Section::new(Group::Loud, "Volume", editor::dial_text(s, Dial::Loud), vec![slider("Volume", Dial::Loud), slider("Left and right", Dial::Side)]),
        Section::new(Group::Fade, "Fade", fades, vec![slider("Fade in", Dial::Rise), slider("Fade out", Dial::Fall)]),
    ]
}

pub fn speed(s: &State) -> Vec<Section> {
    vec![
        Section::new(Group::Speed, "Speed", editor::dial_text(s, Dial::Speed), vec![Row::Slider("Speed", Dial::Speed)]),
        Section::new(Group::Cut, "Length", editor::dial_text(s, Dial::Span), vec![Row::Ends, Row::Pauses]),
    ]
}

pub fn tone_rows() -> Vec<Row> {
    vec![Row::Tones, Row::Slider("Less noise", Dial::Clean), Row::Slider("Even loudness", Dial::Even)]
}

fn tune_rows(s: &State) -> Vec<Row> {
    let tunes = EFFECTS[s.effect_now(false).kind].tunes;
    if tunes.is_empty() {
        return vec![];
    }
    [Row::Pad].into_iter().chain(tunes.iter().enumerate().map(|(i, t)| Row::Slider(t.name, Dial::Tune(i)))).collect()
}

/// The effects of the sound of a video with the options of the chosen one, and its pitch.
pub fn voice_rows(s: &State) -> Vec<Row> {
    let mut rows = vec![Row::Effects(false)];
    if s.effect_now(false).kind > 0 {
        rows.push(Row::Note(film::PULL));
    }
    rows.extend(tune_rows(s));
    rows.push(Row::Slider("Pitch in semitones", Dial::Pitch));
    rows
}

/// The options of the whole sound in the tabs next to its facts.
pub fn whole_page(s: &State) -> Page {
    let of = |group: Group| merge::sections(s, Kind::Audio).into_iter().filter(move |p| p.0 == group).flat_map(|p| p.2).map(Row::Merge);
    if s.editor.film.whole_tab == 0 {
        return Page { cards: vec![Section::new(Group::Whole, "Whole sound", String::new(), of(Group::Sound).chain([Row::Pauses]).collect())], ..Default::default() };
    }
    let about = if s.cuts().len() > 1 {
        "Drag one between two sounds in the timeline, or click the plus between them."
    } else {
        "A transition goes between two sounds. Split the sound or add another one."
    };
    Page { first: vec![Row::Joins, Row::Note(about)], cards: vec![Section::new(Group::Between, "Between all sounds", String::new(), of(Group::Transitions).collect())], last: vec![] }
}

/// The button that takes the pauses out. Returns the height.
pub fn pauses(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    let can = s.running.is_none() && s.tapes_ready();
    super::cards::act(c, hits, rect(x, y, w, super::cards::BUTTON), "Take out the pauses", can, Hit::Do(Do::Pauses));
    super::cards::note(c, "Pauses of more than 0.6 seconds go away.", x, y + 38.0, w);
    56.0
}

/// The effects as cards with a small drawing. Returns the height.
pub fn effects(c: &mut Canvas, s: &State, hits: &mut Hits, look: bool, x: f32, y: f32, w: f32) -> f32 {
    let now = s.effect_now(look).kind;
    let list = if look { LOOKS } else { EFFECTS };
    let items: Vec<_> = list.iter().enumerate().map(|(i, e)| (e.name, now == i, Hit::Slide(Knob::Effect(look, i)))).collect();
    super::cards::tiles(c, hits, x, y, w, 62.0, &items, |c, i, r, ink, _| {
        let (mx, my) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if look { look_picture(c, i, mx, my, ink) } else { effect_picture(c, i, mx, my, ink) }
    })
}

/// The card of an effect while the mouse drags it.
pub fn effect_tile(c: &Canvas, look: bool, kind: usize, r: Rect) {
    c.fill(r, 5.0, c.t.base.mix(c.t.accent, 0.4).alpha(0.95));
    c.stroke(r, 5.0, c.t.ink(0.9));
    let (x, y, ink) = (r.x + r.w / 2.0, r.y + r.h / 2.0, c.t.ink(TEXT));
    if look { look_picture(c, kind, x, y, ink) } else { effect_picture(c, kind, x, y, ink) }
}

fn effect_picture(c: &Canvas, effect: usize, x: f32, y: f32, ink: Color) {
    let bars = |list: &[(f32, f32, f32)]| {
        for (at, h, k) in list {
            c.fill(rect(x + at - 1.0, y - h, 2.0, h * 2.0), 1.0, ink.alpha(ink.3 * k));
        }
    };
    match EFFECTS[effect].name {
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
        "Rotate" => {
            // A head, and a sound that goes around it.
            c.circle(x, y, 4.5, ink);
            let round = |i: i32| (15.0 * (i as f32 * 0.1).sin(), -10.0 * (i as f32 * 0.1).cos());
            c.sketch(x, y, &(4..=52).map(round).collect::<Vec<_>>(), false, 1.4, ink);
            c.sketch(x, y, &[(-17.5, -7.5), (-12.5, -5.5), (-12.0, -11.0)], false, 1.4, ink);
        }
        _ => c.sketch(x, y, &[(-16.0, 7.0), (-16.0, -7.0), (-8.0, -7.0), (-8.0, 7.0), (0.0, 7.0), (0.0, -7.0), (8.0, -7.0), (8.0, 7.0), (16.0, 7.0), (16.0, -7.0)], false, 1.5, ink),
    }
}

/// The effects of a picture on a small frame.
fn look_picture(c: &Canvas, look: usize, x: f32, y: f32, ink: Color) {
    let r = rect(x - 18.0, y - 12.0, 36.0, 24.0);
    let soft = |k: f32| ink.alpha(ink.3 * k);
    // The same spots each time.
    let spots = |count: i32, k: f32| {
        for i in 0..count {
            let (a, b) = ((i * 37 % 97) as f32 / 97.0, (i * 53 % 89) as f32 / 89.0);
            c.fill(rect(r.x + 2.0 + a * (r.w - 5.0), r.y + 2.0 + b * (r.h - 5.0), 1.4, 1.4), 0.0, soft(k));
        }
    };
    match LOOKS[look].name {
        "None" => effect_picture(c, 0, x, y, ink),
        "Blur" => (0..5).for_each(|i| c.circle(x, y, 11.0 - i as f32 * 2.0, soft(0.22))),
        "Glow" => {
            c.circle(x, y, 4.5, ink);
            (0..3).for_each(|i| c.circle(x, y, 7.0 + i as f32 * 2.5, soft(0.18)));
        }
        "Vignette" => {
            c.fill(r, 3.0, soft(0.75));
            (0..4).for_each(|i| c.stroke(r.inset(0.75 + i as f32 * 1.5, 0.75 + i as f32 * 1.5), 3.0, c.t.base.alpha(0.8 - i as f32 * 0.18)));
            c.stroke(r, 3.0, ink);
        }
        "Grain" => {
            c.stroke(r, 3.0, ink);
            spots(44, 0.8);
        }
        "Old film" => {
            c.stroke(r, 2.0, ink);
            for i in 0..6 {
                for side in [r.y + 2.5, r.y + r.h - 5.5] {
                    c.fill(rect(r.x + 3.0 + i as f32 * 5.6, side, 3.0, 3.0), 0.5, ink);
                }
            }
        }
        "VHS" => {
            for (i, (by, wide)) in [(0.0, 34.0), (3.0, 30.0), (-3.0, 30.0), (1.0, 34.0), (0.0, 34.0)].into_iter().enumerate() {
                c.fill(rect(x - wide / 2.0 + by, y - 11.0 + i as f32 * 4.8, wide, 2.4), 0.5, soft(if i % 2 == 0 { 1.0 } else { 0.55 }));
            }
        }
        "Pixels" => {
            for i in 0..15 {
                let k = [0.9, 0.35, 0.6, 0.2, 0.75, 0.45, 1.0, 0.3, 0.8, 0.5, 0.25, 0.7, 0.4, 0.95, 0.55][i as usize];
                c.fill(rect(x - 17.5 + (i % 5) as f32 * 7.0, y - 10.5 + (i / 5) as f32 * 7.0, 7.0, 7.0), 0.0, soft(k));
            }
        }
        _ => {
            let r = r.inset(4.0, 3.0);
            c.stroke(rect(r.x - 3.0, r.y - 2.0, r.w, r.h), 2.0, soft(0.35));
            c.stroke(rect(r.x + 3.0, r.y + 2.0, r.w, r.h), 2.0, soft(0.35));
            c.stroke(r, 2.0, ink);
        }
    }
}

/// The height of the picture of an effect.
const PAD: f32 = 104.0;

/// What a handle in that picture changes from side to side.
#[derive(Clone, Copy)]
enum Side {
    /// An option from its lowest to its highest value.
    Own(usize),
    /// An option on the scale of all tones.
    Tone(usize),
    /// An option on a line of 1.7 seconds.
    Time(usize),
}

impl Side {
    fn option(self) -> usize {
        match self {
            Side::Own(n) | Side::Tone(n) | Side::Time(n) => n,
        }
    }

    fn place(self, one: &Chosen) -> f32 {
        let n = self.option();
        let value = one.tune[n] as f32;
        match self {
            Side::Own(_) => EFFECTS[one.kind].tunes[n].part(value),
            Side::Tone(_) => (value / HERTZ.0).ln() / (HERTZ.1 / HERTZ.0).ln(),
            Side::Time(_) => value / 1700.0,
        }
    }

    fn value(self, one: &Chosen, x: f32) -> i32 {
        let tune = &EFFECTS[one.kind].tunes[self.option()];
        match self {
            Side::Own(_) => tune.at(x),
            Side::Tone(_) => tune.near(HERTZ.0 * (HERTZ.1 / HERTZ.0).powf(x)),
            Side::Time(_) => tune.near(x * 1700.0),
        }
    }
}

/// The handles of an effect: what each one changes from side to side, and the option that goes up and down.
fn grips(one: &Chosen) -> Vec<(Side, usize)> {
    match EFFECTS[one.kind].name {
        "Phone" | "Radio" => vec![(Side::Tone(0), 2), (Side::Tone(1), 2)],
        "Muffled" => vec![(Side::Tone(0), 1)],
        "Echo" => vec![(Side::Time(0), 1)],
        "None" => vec![],
        _ => vec![(Side::Own(0), 1)],
    }
}

/// How high the lowest share is in the picture and what the highest one adds, so that the handle stays inside.
fn heights(one: &Chosen) -> (f32, f32) {
    // A band is there also without its third option.
    if matches!(EFFECTS[one.kind].name, "Phone" | "Radio") { (0.5, 0.45) } else { (0.1, 0.85) }
}

impl State {
    /// The mouse takes the nearest handle.
    pub fn press_pad(&mut self, r: Rect, x: f32, y: f32) {
        let (one, r) = (self.effect_now(false), r.inset(10.0, 8.0));
        let (low, tall) = heights(&one);
        let away = |(side, up): &(Side, usize)| {
            let at = (r.x + side.place(&one) * r.w, r.y + r.h * (1.0 - low - tall * one.tune[*up] as f32 / 100.0));
            // The handles of a band have the same height, so the place between them counts.
            (at.0 - x).hypot((at.1 - y) * 0.5)
        };
        let all: Vec<f32> = grips(&one).iter().map(away).collect();
        self.editor.film.grip = (0..all.len()).min_by(|a, b| all[*a].total_cmp(&all[*b])).unwrap_or(0);
    }

    /// The mouse takes the nearest handle of the curve.
    pub fn press_tones(&mut self, r: Rect, x: f32) {
        let away = |i: &usize| (r.x + r.w * super::art::tone_place(*i) - x).abs();
        self.editor.film.grip = (0..3).min_by(|a, b| away(a).total_cmp(&away(b))).unwrap_or(0);
    }

    pub fn drag_tones(&mut self, r: Rect, y: f32) {
        let dial = [Dial::Bass, Dial::Middle, Dial::Treble][self.editor.film.grip.min(2)];
        self.slide_dial(dial, (1.0 - (y - r.y - 11.0) / (r.h - 22.0)).clamp(0.0, 1.0));
    }

    /// Moves a picture in its frame.
    pub fn drag_spot(&mut self, r: Rect, x: f32, y: f32) {
        self.slide_dial(Dial::X, ((x - r.x) / r.w).clamp(0.0, 1.0));
        self.slide_dial(Dial::Y, ((y - r.y) / r.h).clamp(0.0, 1.0));
    }

    pub fn drag_pad(&mut self, r: Rect, x: f32, y: f32) {
        let (one, r) = (self.effect_now(false), r.inset(10.0, 8.0));
        let Some((side, up)) = grips(&one).get(self.editor.film.grip).copied() else { return };
        let (low, tall) = heights(&one);
        let high = (1.0 - (y - r.y) / r.h - low) / tall;
        let value = side.value(&one, ((x - r.x) / r.w).clamp(0.0, 1.0));
        self.slide_dial(Dial::Tune(up), high.clamp(0.0, 1.0));
        let scale = EFFECTS[one.kind].tunes[side.option()].scale();
        self.set_dial(Dial::Tune(side.option()), value as f32 / scale);
    }
}

/// What the chosen effect does to a sound. The mouse pulls its handles. Returns the height.
pub fn pad(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    let r = rect(x, y, w, PAD);
    let hover = hits.add(r, Hit::Slide(Knob::Pad));
    c.fill(r, small_radius(c), c.t.ink(if hover { 0.075 } else { 0.055 }));
    let one = s.effect_now(false);
    let r = r.inset(10.0, 8.0);
    let (bright, pale) = (c.t.accent.alpha(0.9), c.t.ink(0.16));
    let share = |n: usize| one.tune[n] as f32 / 100.0;
    let (low, tall) = heights(&one);
    let height = |k: f32| (low + tall * k) * r.h;
    let bar = |at: f32, h: f32, ink: Color| {
        if (0.0..=1.0).contains(&at) && h > 0.5 {
            c.fill(rect(r.x + at * r.w - 1.0, r.y + r.h - h, 2.0, h), 1.0, ink);
        }
    };
    let bump = [0.86f32, 1.0, 0.92, 0.78, 0.97, 0.88, 1.0, 0.82];
    let count = (r.w / 4.0) as usize;
    match EFFECTS[one.kind].name {
        name @ ("Phone" | "Radio" | "Muffled") => {
            let place = |n: usize| HERTZ.0.max(one.tune[n] as f32);
            let steep = if name == "Radio" { 4 } else { 8 };
            for i in 0..count {
                let at = (i as f32 + 0.5) / count as f32;
                let tone = HERTZ.0 * (HERTZ.1 / HERTZ.0).powf(at);
                let below = |high: f32| 1.0 / (1.0 + (tone / high).powi(steep)).sqrt();
                let (level, most) = if name == "Muffled" {
                    (1.0 - share(1) + share(1) * below(place(0)), 0.9)
                } else {
                    (below(place(1)) / (1.0 + (place(0) / tone).powi(steep)).sqrt(), share(2))
                };
                bar(at, height(most) * bump[i % 8], pale);
                bar(at, height(most) * bump[i % 8] * level, bright);
            }
        }
        "Echo" => {
            // Each sound is a short group of bars.
            let group = |at: f32, h: f32, ink: Color| (0..5).for_each(|i| bar(at + i as f32 * 4.0 / r.w, h * [1.0, 0.75, 0.85, 0.5, 0.3][i], ink));
            group(0.004, r.h * 0.95, c.t.ink(0.5));
            for i in (1..=one.tune[2]).rev() {
                let h = if i == 1 { height(share(1)) } else { r.h * 0.95 * share(1).powi(i) };
                group(one.tune[0] as f32 * i as f32 / 1700.0, h, bright.alpha(0.95 - 0.08 * i as f32));
            }
        }
        "Hall" => {
            let long = 0.12 + 0.5 * share(0);
            for i in 0..count {
                let at = (i as f32 + 0.5) / count as f32;
                bar(at, height(share(1)) * (-at / long).exp() * bump[i * 5 % 8], bright);
            }
            bar(0.004, r.h * 0.95, c.t.ink(0.6));
        }
        name => {
            // The left and the right side of a round, or the sharp steps of a robot.
            let (at, middle) = (grips(&one)[0].0.place(&one), r.y + r.h / 2.0);
            let round = name == "Rotate";
            let long = if round { 0.10 + 0.9 * at } else { 0.22 - 0.17 * at };
            let line = |turn: f32, ink: Color| {
                let wave = |i: usize| {
                    let k = i as f32 / 160.0;
                    let v = ((k / long + turn) * std::f32::consts::TAU).sin();
                    // A share of the plain wave stays without the full strength.
                    let v = if round { v * share(1) } else { v * (1.0 - share(1)) + v.signum() * share(1) };
                    (r.x + k * r.w, middle - v * r.h * 0.42)
                };
                c.lines(&(0..=160).map(wave).collect::<Vec<_>>(), 1.6, ink);
            };
            if round {
                line(0.5, c.t.ink(0.35));
            }
            line(0.0, bright);
        }
    }
    let held = s.held.is_some_and(|h| h.0 == Knob::Pad);
    for (i, (side, up)) in grips(&one).into_iter().enumerate() {
        let (x, y) = (r.x + side.place(&one) * r.w, r.y + r.h - height(share(up)));
        let on = held && s.editor.film.grip == i;
        super::art::knob_at(c, x, y, on as u8 as f32);
    }
    PAD
}

/// How loud both sounds are at a part of a transition, from 0 to 1.
fn levels(kind: usize, part: f64) -> (f32, f32) {
    let join = Some(Join { kind, way: 0, tenths: 10 });
    let touch = Touch::default();
    let none = (None, 0.0);
    let (a, b) = match kind {
        // The cut is in the middle.
        k if k <= DIP => (sound::strength(&touch, [none, (join, 1.0)], 9.5 + part, 10.0), sound::strength(&touch, [(join, 1.0), none], part - 0.5, 10.0)),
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

fn ground(c: &Canvas, s: &State, cuts: &[Cut], i: usize, r: Rect) {
    c.fill(r, 6.0, paint(c, s, &cuts[i]));
    c.fill(rect(r.x, r.y + NAME, r.w, r.h - NAME), 6.0, c.t.base.alpha(0.35));
}

/// The transitions at both ends of a clip, with the seconds that they cover.
fn sides(cuts: &[Cut], clips: &[(Track, Rect)], i: usize) -> [(Option<Join>, f64); 2] {
    let side = |i: usize| (cuts[i].join, clips[i].0.cross.half * 2.0);
    [if i > 0 { side(i - 1) } else { (None, 0.0) }, if i + 1 < cuts.len() { side(i) } else { (None, 0.0) }]
}

/// The name of a sound and its wave, with the volume, the fades and the transitions in it.
pub fn clip(c: &mut Canvas, s: &mut State, cuts: &[Cut], clips: &[(Track, Rect)], i: usize, view: Rect) {
    let (cut, (track, r)) = (&cuts[i], clips[i]);
    let t = cut.touch;
    ground(c, s, cuts, i, r);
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
    film::label(c, cut, &t, track.len, if t.back { "Backwards" } else { "" }, r, view);
}

/// The place of a transition in the timeline, with the way that both volumes go.
pub fn crossing(c: &Canvas, join: Option<Join>, r: Rect, view: Rect, strong: bool) {
    let Some(kind) = join.map(|j| j.kind) else { return };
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
    // A click between the parts of the plate must not close the preview.
    hits.add(r, Hit::Modal);
    c.fill(r, 10.0, plate);
    c.stroke(r, 10.0, c.t.ink(0.10));
    let r = r.inset(16.0, 14.0);
    let side = if r.w > 420.0 { 58.0 } else { 0.0 };
    let main = rect(r.x, r.y, r.w - side - if side > 0.0 { 18.0 } else { 0.0 }, r.h);
    // The ranges only show while something plays. Until then the sound has all the room.
    let plays = c.ease_on("ranges", s.playing.is_some());
    let low = if r.h > 170.0 { (r.h * 0.36).min(190.0) * plays } else { 0.0 };
    let top = rect(main.x, main.y, main.w, main.h - low - 16.0 * plays);
    let seconds = s.play_length().max(0.01);
    overview(c, s, hits, top, &d.loud, seconds);
    if low > 40.0 {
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
        s.tool = Tool::Audio;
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
        assert_eq!(starts(&s), [0.0, 7.0]);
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
        assert_eq!(starts(&s), [0.0, 5.0, 7.5]);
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
        let from = Touch { volume: 30, pan: -20, bass: 4, clean: 50, effect: Chosen::of(EFFECTS, 2), pitch: 3, speed: 150, ..Default::default() };
        let mut to = Touch::default();
        give(1, &from, &mut to);
        assert_eq!((to.bass, to.clean, to.volume, to.effect.kind, to.speed), (4, 50, 0, 0, 100));
        (0..CLIP_TABS.len()).for_each(|t| give(t, &from, &mut to));
        assert_eq!(to, from);
    }
}
