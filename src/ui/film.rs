//! The editor of a merged video or sound: its clips, the timeline, and the times of the drawings. GIF Maker has the same timeline.
//! `tape.rs` draws what only a sound has.

use super::editor::{self, Dial, Do, InkTool, Page, Row, Section, dial_text};
use super::merge;
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::loader::Want;
use super::panel;
use super::state::{Group, Hit, Knob, State};
use super::view::*;
use crate::engine::ink::{self, Ink};
use crate::engine::media;
use crate::engine::preview::clock;
use super::tape;
use crate::engine::media::tape as sound;
use crate::engine::effects::{Chosen, EFFECTS, Effect, LOOKS, Tune};
use crate::engine::merge::{BLENDS, Item, JOINS, Join, Kind, LONGEST_BLEND, LONGEST_JOIN, LOUDEST, PLAIN, QUIET, SILENCE, SILENT, SPEEDS, Touch};
use crate::engine::studio::SPEEDS as GIF_SPEEDS;
use crate::settings::{Flag, Num, Tool};
use std::path::PathBuf;

/// A part of a video in the timeline. The same file can have several.
#[derive(Clone, PartialEq, Debug)]
pub struct Cut {
    pub file: PathBuf,
    /// Seconds of the file. The end is infinite for the end of the file.
    pub from: f64,
    pub to: f64,
    /// Quarter turns on top of the ones that the whole file has.
    pub turn: i32,
    pub touch: Touch,
    /// The transition to the next clip. The last clip has none.
    pub join: Option<Join>,
}

impl Cut {
    fn whole(file: PathBuf) -> Cut {
        Cut { file, from: 0.0, to: f64::INFINITY, turn: 0, touch: Touch::default(), join: None }
    }

    fn speed(&self) -> f64 {
        self.touch.speed.max(1) as f64 / 100.0
    }
}

/// Where a clip is in the new video.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Track {
    pub start: f64,
    pub len: f64,
    /// The seconds of its file.
    pub from: f64,
    pub to: f64,
    pub speed: f64,
    /// The seconds that the user chose. A transition between sounds can take some at the ends.
    pub own: (f64, f64),
    /// What a sound has for its transitions, and the one after it.
    pub room: sound::Room,
    pub cross: sound::Cross,
}

/// What the mouse finds in the timeline, and then holds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grab {
    Seek,
    Clip(usize),
    /// The start (false) or the end of a clip.
    Edge(usize, bool),
    /// A drawing with its start and its end.
    Ink(usize, (f64, f64)),
    InkEdge(usize, bool, (f64, f64)),
    /// The effect of a clip, the one of its picture (true) or of its sound, with its start and its end in the clip.
    Effect(usize, bool, (f64, f64)),
    /// The start (false) or the end of that effect.
    EffectEdge(usize, bool, bool, (f64, f64)),
    /// The line that shows the volume of a clip.
    Loud(usize),
    /// The transition between a clip and the next one, or the plus that adds one there.
    Joint(usize),
    /// The start (false) or the end of that transition.
    JointEdge(usize, bool),
}

/// A transition or an effect that the mouse drags from the options to the timeline.
#[derive(Clone, Copy)]
struct Card {
    kind: usize,
    /// For an effect: the one of a picture (true) or of a sound.
    effect: Option<bool>,
    down: (f32, f32),
    at: (f32, f32),
    moved: bool,
}

#[derive(Clone, Copy)]
struct Haul {
    grab: Grab,
    /// Where the mouse went down, and where it is now.
    down: f32,
    at: f32,
    moved: bool,
    /// The height where the mouse went down.
    level: f32,
    /// The start and the end of the clip before, or its volume.
    old: (f64, f64),
    /// Where the clip ended in the new file.
    stop: f64,
    /// The scale and the left end stay while the mouse holds something.
    view: (f64, f64),
}

pub struct Film {
    /// Empty until the user changes a clip. Then every file has at least one.
    pub cuts: Vec<Cut>,
    /// The chosen clip.
    pub clip: Option<usize>,
    /// The chosen transition: the clip before it.
    pub joint: Option<usize>,
    /// The chosen effect: its clip, and true for the one of the picture. It counts while its clip is chosen.
    effect: Option<(usize, bool)>,
    /// The last transition that the user made. The plus adds the same.
    last_join: Join,
    /// The option for the transitions of all sounds when the clips took it over. After a change of it, they take the new one.
    usual: (i32, i32),
    /// What the last action did, for the line above a sound.
    pub note: String,
    card: Option<Card>,
    /// The handle in the picture of an effect that the mouse holds.
    pub grip: usize,
    /// How long the next drawing stays, and how it appears.
    pub long: f64,
    pub fade: f64,
    pub always: bool,
    /// The open tab of the options for a clip, and the one for a drawing.
    pub tab: usize,
    pub ink_tab: usize,
    /// The open tab of the options for the whole video.
    pub whole_tab: usize,
    /// The timeline without its buttons, from the last paint.
    pub area: Rect,
    /// 1 shows the whole video. `left` is the second at the left end.
    pub zoom: f64,
    left: f64,
    haul: Option<Haul>,
}

impl Film {
    pub fn new(always: bool) -> Film {
        Film { always, ..Default::default() }
    }

    /// The clip counts as chosen, and not its effect.
    pub fn drop_choice(&mut self) {
        self.effect = None;
    }
}

impl Default for Film {
    fn default() -> Self {
        Film { cuts: vec![], clip: None, joint: None, effect: None, last_join: Join::default(), usual: (0, 0), note: String::new(), card: None, grip: 0, long: 5.0, fade: 0.0, always: false, tab: 0, ink_tab: 0, whole_tab: 0, area: Rect::default(), zoom: 1.0, left: 0.0, haul: None }
    }
}

/// The shortest clip and the shortest drawing in seconds.
const LEAST: f64 = 0.2;
const HEAD: f32 = 36.0;
const RULER: f32 = 26.0;
const LANE: f32 = 25.0;
const CLIP: f32 = 69.0;
/// The line with the effects of the pictures above the clips, and the one with those of the sounds below them.
const EFFECT: f32 = 23.0;
/// How long an effect lasts that the mouse drops on a clip.
const DROPPED: f64 = 3.0;
/// The parts of a clip above and below its pictures: the name and the sound.
const NAME: f32 = 18.0;
const SOUND: f32 = 20.0;
/// The space for the button at the left of the clips.
const SIDE: f32 = 36.0;
/// The space at both ends of the timeline.
const PAD: f32 = 16.0;
const MOST_ZOOM: f64 = 60.0;

struct Bar {
    ink: usize,
    span: (f64, f64),
    r: Rect,
}

/// The places of everything in the timeline.
struct Strip {
    clip: usize,
    look: bool,
    /// Its start and its end in seconds of the clip.
    span: (f64, f64),
    r: Rect,
}

struct Plan {
    /// Pixels in a second, and the second at the left end.
    k: f64,
    left: f64,
    end: f64,
    bars: Vec<Bar>,
    effects: Vec<Strip>,
    clips: Vec<(Track, Rect)>,
}

impl Plan {
    fn x(&self, area: Rect, t: f64) -> f32 {
        area.x + PAD + ((t - self.left) * self.k) as f32
    }

    fn time(&self, area: Rect, x: f32) -> f64 {
        (x - area.x - PAD) as f64 / self.k + self.left
    }
}

impl State {
    /// True if Merge makes a video.
    pub fn film(&self) -> bool {
        self.merge() && self.merge_kind() == Some(Kind::Video)
    }

    /// True if Merge makes a sound.
    pub fn tape(&self) -> bool {
        self.merge() && self.merge_kind() == Some(Kind::Audio)
    }

    /// True if Merge makes something with a timeline.
    pub fn timed(&self) -> bool {
        self.film() || self.tape()
    }

    pub fn gif(&self) -> bool {
        self.tool == Tool::Gif && !self.files.is_empty()
    }

    /// True in the tools with a timeline.
    pub fn lined(&self) -> bool {
        self.timed() || self.gif()
    }

    /// True if the drawings have a time.
    pub fn moving(&self) -> bool {
        self.film() || self.gif()
    }

    /// The parts of the selected file. All of them have the speed of the GIF.
    fn gif_cuts(&self) -> Vec<Cut> {
        let Some(file) = self.files.get(self.selected) else { return vec![] };
        let mut all: Vec<Cut> = self.editor.film.cuts.iter().filter(|c| c.file == *file && self.moves()).cloned().collect();
        if all.is_empty() {
            all.push(Cut::whole(file.clone()));
        }
        let speed = if self.moves() { GIF_SPEEDS[self.settings.num(Num::GifSpeed) as usize] } else { 1.0 };
        for c in &mut all {
            (c.touch, c.turn, c.join) = (Touch { speed: (speed * 100.0) as i32, ..Default::default() }, 0, None);
        }
        all
    }

    /// The same as seconds of the file. Nothing if the whole file stays.
    pub fn gif_parts(&self) -> Vec<(f64, f64)> {
        let all: Vec<(f64, f64)> = self.editor.film.cuts.iter().map(|c| (c.from, c.to)).collect();
        if all == [(0.0, f64::INFINITY)] { vec![] } else { all }
    }

    pub fn put_gif_parts(&mut self, file: Option<&PathBuf>, parts: &[(f64, f64)]) {
        let Some(file) = file else { return self.editor.film.cuts.clear() };
        self.editor.film.cuts = parts.iter().map(|p| Cut { from: p.0, to: p.1, ..Cut::whole(file.clone()) }).collect();
    }

    /// The pictures of one way through a GIF, and how many there are in a second.
    fn gif_pictures(&self) -> (f64, f64) {
        let fps = self.settings.num(Num::GifFps) as f64 / (self.settings.num(Num::GifSkip) + 1) as f64;
        ((self.tracks().map_or(0.0, |t| t.1) * fps).round().max(1.0), fps)
    }

    /// The second on the timeline for a place of the GIF from 0 to 1. The line goes left while a GIF plays backwards.
    pub fn gif_second(&self, place: f64) -> f64 {
        let end = self.tracks().map_or(0.0, |t| t.1);
        let (count, fps) = self.gif_pictures();
        match self.settings.num(Num::GifMotion) {
            1 => (1.0 - place) * end,
            2 if count > 1.0 => {
                let n = place * (2.0 * count - 2.0);
                (if n < count { n } else { 2.0 * count - 2.0 - n }).max(0.0) / fps
            }
            _ => place * end,
        }
        .min(end)
    }

    fn gif_place(&self, second: f64) -> f64 {
        let end = self.tracks().map_or(0.0, |t| t.1).max(0.01);
        let (count, fps) = self.gif_pictures();
        // At the exact end of a picture the next one shows.
        let second = second.clamp(0.0, (end - 1e-3).max(0.0)) + 1e-4;
        match self.settings.num(Num::GifMotion) {
            1 => 1.0 - second / end,
            2 if count > 1.0 => (second * fps).min(count - 1.0) / (2.0 * count - 2.0),
            _ => second / end,
        }
    }

    /// Forward, backward, both ways, and forward again.
    fn next_motion(&mut self) {
        if self.running.is_some() || !self.moves() {
            return;
        }
        self.finish_text();
        let now = self.place();
        self.settings.set_num(Num::GifMotion, (self.settings.num(Num::GifMotion) + 1) % 3);
        // The same picture stays on screen.
        self.seek(now);
        self.ink_changed();
    }

    /// A picture leaves room at the right, so that the mouse can pull its end further.
    fn film_room(&self, end: f64) -> f64 {
        if self.gif() && !self.moves() { end * 1.5 } else { end }.max(0.1)
    }

    /// The height of a clip in the timeline, and the part of it below the pictures.
    /// The option for the transitions of all sounds.
    fn usual_join(&self) -> (i32, i32) {
        (self.settings.num(Num::MergeSoundJoin), self.settings.num(Num::MergeSoundCross))
    }

    /// The clips of the new file with their transitions. Sounds without one of their own follow the option for all.
    pub fn cuts(&self) -> Vec<Cut> {
        if self.gif() {
            return self.gif_cuts();
        }
        let mut all = self.own_cuts();
        if self.tape() {
            let items: Vec<Item> = all.iter().map(|c| self.item_of(c)).collect();
            for (cut, join) in all.iter_mut().zip(sound::blends(&items, &self.settings)) {
                cut.join = join;
            }
        }
        all
    }

    /// The same with only the transitions that the user chose. They follow the order of the files.
    fn own_cuts(&self) -> Vec<Cut> {
        let place = |c: &Cut| self.files.iter().position(|f| *f == c.file);
        let mut all: Vec<Cut> = self.editor.film.cuts.iter().filter(|c| place(c).is_some()).cloned().collect();
        for file in &self.files {
            if !all.iter().any(|c| c.file == *file) {
                all.push(Cut::whole(file.clone()));
            }
        }
        let mut order: Vec<usize> = vec![];
        for at in all.iter().filter_map(place) {
            if !order.contains(&at) {
                order.push(at);
            }
        }
        // Parts of a file can be between other files. A new order of the files puts them together again.
        if !order.is_sorted() {
            all.sort_by_key(|c| place(c));
        }
        if self.tape() && self.editor.film.usual != self.usual_join() {
            all.iter_mut().for_each(|c| c.join = None);
        }
        if let Some(last) = all.last_mut() {
            last.join = None;
        }
        all
    }

    fn item_of(&self, c: &Cut) -> Item {
        let part = match (c.from, c.to) {
            (0.0, f64::INFINITY) => String::new(),
            (from, f64::INFINITY) => format!("{from:.3}-"),
            (from, to) => format!("{from:.3}-{to:.3}"),
        };
        let turn = if self.tape() { 0 } else { self.parts.get(&c.file).map_or(0, |p| p.1) };
        Item { path: c.file.clone(), part, turn: (turn + c.turn).rem_euclid(4), touch: c.touch, join: c.join, ..Default::default() }
    }

    /// The clips as Merge wants them.
    pub fn film_items(&self) -> Vec<Item> {
        let mut all: Vec<Item> = self.cuts().iter().map(|c| self.item_of(c)).collect();
        if self.tape() && self.settings.num(Num::MergeSoundJoin) != 0 && let Some((_, others)) = all.split_last_mut() {
            // The merge must not add the transitions again that the user removed.
            others.iter_mut().filter(|i| i.join.is_none()).for_each(|i| i.join = Some(Join { kind: PLAIN, ..Default::default() }));
        }
        all
    }

    /// The first clip of a file.
    pub fn first_clip(&self, file: usize) -> usize {
        if !self.timed() {
            return file;
        }
        self.cuts().iter().position(|c| Some(&c.file) == self.files.get(file)).unwrap_or(0)
    }

    /// The seconds of a file. The samples of a sound tell them better than its head.
    pub fn file_seconds(&self, file: &PathBuf) -> Option<f64> {
        if self.gif() {
            if !self.moves() {
                return Some(self.settings.num(Num::StillLength) as f64 / 10.0);
            }
            if self.studio_length() > 0.0 {
                return Some(self.studio_length());
            }
        }
        let wave = self.tapes.get(file).filter(|w| self.tape() && !w.is_empty()).map(|w| w.len() as f64 / sound::FINE as f64);
        wave.or_else(|| self.facts.get(file).map(|f| f.seconds)).filter(|s| *s > 0.0)
    }

    /// Where the clips are in the new file, and its length. Nothing until all files are known. A transition changes
    /// none of it, because it is over the end of a clip and the start of the next one. Only a sound gives a part of
    /// itself, except between the parts of a split.
    pub fn tracks(&self) -> Option<(Vec<Track>, f64)> {
        let (mut all, mut end): (Vec<Track>, f64) = (vec![], 0.0);
        let (tape, trim) = (self.tape(), self.settings.on(Flag::MergeTrim));
        let cuts = self.cuts();
        for c in &cuts {
            let seconds = self.file_seconds(&c.file)?;
            let (mut from, mut to, speed) = (c.from, c.to.min(seconds), c.speed());
            if tape && trim && let Some(ear) = self.ears.get(&c.file) {
                (from, to) = (if from <= 0.0 { ear.0 } else { from }, if c.to.is_infinite() { ear.1 } else { to });
            }
            let len = ((to - from) / speed).max(0.0);
            let whole = self.ears.get(&c.file).filter(|_| tape && trim).map_or((0.0, seconds), |e| (e.0, e.1));
            let (low, high) = ((from - whole.0).max(0.0) / speed, (whole.1 - to).max(0.0) / speed);
            let (before, after) = if c.touch.back { (high, low) } else { (low, high) };
            all.push(Track { start: 0.0, len, from, to, speed, own: (from, to), room: sound::Room { len, before, after }, cross: Default::default() });
        }
        if tape {
            let mut rooms: Vec<_> = all.iter().map(|t| t.room).collect();
            let items: Vec<Item> = cuts.iter().map(|c| self.item_of(c)).collect();
            sound::keep_cut(&items, &mut rooms);
            all.iter_mut().zip(&rooms).for_each(|(t, room)| t.room = *room);
            let cross = sound::crosses(cuts.iter().map(|c| c.join), &rooms);
            for (i, (t, c)) in all.iter_mut().zip(&cuts).enumerate() {
                let [first, last] = sound::losses(&cross, i);
                let (low, high) = if c.touch.back { (last, first) } else { (first, last) };
                (t.from, t.to) = (t.from + low * t.speed, t.to - high * t.speed);
                t.len -= first + last;
                t.cross = cross.get(i).copied().unwrap_or_default();
            }
        }
        for t in &mut all {
            t.start = end;
            end += t.len + t.cross.gap;
        }
        Some((all, end))
    }

    /// The second of the file that a clip plays at a second of the new file.
    fn second_of(&self, i: usize, track: &Track, t: f64) -> f64 {
        let by = (t - track.start) * track.speed;
        if self.cuts()[i].touch.back { track.to - by } else { track.from + by }
    }

    /// The clip that plays at a second of the new video.
    fn clip_at(tracks: &[Track], t: f64) -> usize {
        tracks.iter().rposition(|c| c.start <= t + 1e-6).unwrap_or(0)
    }

    /// The file and its second at a second of the new video. A drawing holds on to these.
    pub fn anchor(&self, t: f64) -> Option<(PathBuf, f64)> {
        let (tracks, _) = self.tracks()?;
        let i = Self::clip_at(&tracks, t);
        let c = tracks.get(i)?;
        let second = self.second_of(i, c, t.max(c.start));
        let cut = &self.cuts()[i];
        Some((cut.file.clone(), if cut.touch.back { second.max(c.from + 1e-3) } else { second.min(c.to - 1e-3) }))
    }

    /// When a drawing shows in the new video. It shows again in each copy of its part.
    pub fn spans(&self, file: &PathBuf, ink: &Ink) -> Vec<(f64, f64)> {
        let Some((tracks, end)) = self.tracks() else { return vec![] };
        if ink.always {
            return vec![(0.0, end)];
        }
        let mine = |(c, t): (Cut, &Track)| {
            // A clip that plays backwards starts with its last second.
            let (inside, past) = if c.touch.back { (ink.from > t.from && ink.from <= t.to + 1e-3, t.to - ink.from) } else { (ink.from >= t.from - 1e-3 && ink.from < t.to, ink.from - t.from) };
            let here = c.file == *file && inside;
            let a = t.start + past.max(0.0) / t.speed;
            here.then(|| (a, (a + ink.long).min(end)))
        };
        self.cuts().into_iter().zip(&tracks).filter_map(mine).collect()
    }

    /// How much of a drawing shows now, from 0 to 1.
    pub fn ink_share(&self, file: &PathBuf, ink: &Ink) -> f32 {
        let at = self.place();
        self.spans(file, ink).into_iter().map(|s| ink::share(ink.fade, s, at)).fold(0.0, f32::max)
    }

    pub fn ink_shows(&self, file: &PathBuf, ink: &Ink) -> bool {
        let at = self.place();
        self.spans(file, ink).iter().any(|s| at >= s.0 - 1e-6 && at < s.1)
    }

    /// Gives a new drawing its time.
    pub fn time_ink(&self, ink: &mut Ink) -> Option<PathBuf> {
        let film = &self.editor.film;
        let (file, from) = self.anchor(self.place())?;
        (ink.from, ink.long, ink.fade, ink.always) = (from, film.long, film.fade, film.always);
        Some(file)
    }

    /// The drawings with their times in the new video, for the merge.
    pub fn film_inks(&self) -> Vec<Ink> {
        let one = |(file, ink): &(PathBuf, Ink)| {
            let put = |(a, b): (f64, f64)| Ink { from: a, long: b - a, always: false, ..ink.clone() };
            self.spans(file, ink).into_iter().map(put).collect::<Vec<_>>()
        };
        self.editor.inks.iter().flat_map(one).collect()
    }

    /// True if the user changed a clip or drew something, so that even one file gives a new one.
    pub fn edited(&self) -> bool {
        let clip = |c: &Cut| *c != Cut::whole(c.file.clone());
        let film = &self.editor.film;
        let timed = self.timed();
        !self.editor.inks.is_empty() || !timed && (!(self.editor.papers.is_empty() && self.editor.turns.is_empty()) || self.pdf() && self.new_pdf()) || timed && self.cuts().iter().any(clip) || timed && film.cuts.len() > self.files.len()
            || timed && self.target.is_some_and(|t| crate::engine::merge::changes(&self.settings, t.family))
    }

    /// Goes to a second of the new video.
    pub fn seek(&mut self, t: f64) {
        if self.gif() {
            let place = self.gif_place(t);
            return self.studio.go_to(place);
        }
        let end = self.tracks().map_or(0.0, |t| t.1);
        self.chosen_place = Some((t.clamp(0.0, (end - 0.1).max(0.0)) * 100.0).round() / 100.0);
    }

    /// One frame to the left or to the right.
    pub fn step_frame(&mut self, by: f64) {
        let fps = if self.gif() { self.gif_pictures().1 } else if self.tape() { 20.0 } else { self.merged_frame().map_or(30.0, |f| f.1) };
        // Two decimals are enough to reach each frame of up to 60 in a second.
        self.seek(self.place() + by / fps);
    }

    /// Before a change of the clips: from here on, the list of them counts, and the change can be undone.
    fn cut_now(&mut self) -> bool {
        if self.running.is_some() || !self.lined() {
            return false;
        }
        self.finish_text();
        let (own, mut cuts) = (if self.gif() { vec![] } else { self.own_cuts() }, self.cuts());
        for (cut, own) in cuts.iter_mut().zip(own) {
            // A plain cut that the user wants stays one.
            cut.join = cut.join.or(own.join);
        }
        self.editor.film.usual = self.usual_join();
        self.editor.film.note.clear();
        self.editor.film.cuts = cuts;
        self.editor.save();
        true
    }

    /// Replaces all clips as one step.
    pub fn set_cuts(&mut self, cuts: Vec<Cut>) {
        if self.cut_now() {
            self.editor.film.cuts = cuts;
            self.cut_done();
        }
    }

    /// After a change of the clips.
    fn cut_done(&mut self) {
        self.editor.film.joint = None;
        if let Some(last) = self.editor.film.cuts.last_mut() {
            last.join = None;
        }
        self.match_files();
        self.ink_changed();
    }

    /// Gives the files the order of the clips. One without a clip leaves the list, and an undo brings it back.
    pub fn match_files(&mut self) {
        // The timeline of a GIF has only one file.
        if self.gif() {
            return;
        }
        let mut order: Vec<PathBuf> = vec![];
        for c in &self.editor.film.cuts {
            if !order.contains(&c.file) {
                order.push(c.file.clone());
            }
        }
        if order.is_empty() || order == self.files {
            return;
        }
        let (editor, parts, place) = (std::mem::take(&mut self.editor), self.parts.clone(), self.chosen_place);
        let (selected, name) = (self.files.get(self.selected).cloned(), self.name.clone());
        let scroll = self.files_scroll;
        self.set_files(order);
        self.selected = selected.and_then(|f| self.files.iter().position(|g| *g == f)).unwrap_or(0);
        (self.editor, self.parts, self.chosen_place, self.name, self.files_scroll) = (editor, parts, place, name, scroll);
    }

    /// The clips follow the files after the user opened, removed or sorted some. Otherwise an undo brings old files back.
    pub fn fit_cuts(&mut self) {
        if self.tool == Tool::Gif {
            return;
        }
        let film = &mut self.editor.film;
        film.cuts.retain(|c| self.files.contains(&c.file));
        if !film.cuts.is_empty() {
            self.editor.film.cuts = self.own_cuts();
        }
    }

    /// The chosen clip, or else the one that shows now.
    pub fn clip_now(&self) -> Option<usize> {
        let (tracks, _) = self.tracks()?;
        self.editor.film.clip.filter(|i| *i < tracks.len()).or_else(|| Some(Self::clip_at(&tracks, self.place())))
    }

    /// Where a cut at the current place would go: the clip and the second of its file.
    fn split_place(&self) -> Option<(usize, f64)> {
        let (tracks, _) = self.tracks().filter(|_| self.divides())?;
        let t = self.place();
        let inside = |i: &usize| {
            let c = &tracks[*i];
            t - c.start >= LEAST / 2.0 && c.start + c.len - t >= LEAST / 2.0
        };
        let i = self.editor.film.clip.filter(|i| *i < tracks.len() && inside(i)).or(Some(Self::clip_at(&tracks, t)).filter(inside))?;
        Some((i, self.second_of(i, &tracks[i], t)))
    }

    /// A picture in GIF Maker shows the same all the time, so it has no parts.
    pub fn divides(&self) -> bool {
        !self.gif() || self.moves()
    }

    /// The clip that a split would divide.
    pub fn split_clip(&self) -> Option<usize> {
        self.split_place().map(|p| p.0)
    }

    /// The chosen drawing, its start and its end, if the current place is inside it.
    fn split_ink(&self) -> Option<(usize, (f64, f64))> {
        let i = self.editor.target()?;
        let (file, ink) = self.editor.inks.get(i).filter(|i| !i.1.always)?;
        let t = self.place();
        let inside = |s: &(f64, f64)| t - s.0 >= LEAST / 2.0 && s.1 - t >= LEAST / 2.0;
        self.spans(file, ink).into_iter().find(inside).map(|s| (i, s))
    }

    /// A chosen drawing goes first. Without one, a split divides the clip.
    pub fn can_split(&self) -> bool {
        self.running.is_none() && if self.editor.target().is_some() { self.split_ink().is_some() } else { self.split_place().is_some() }
    }

    /// Divides the chosen drawing, or keeps only the part before (true) or after the current place.
    fn divide_ink(&mut self, keep: Option<bool>) {
        self.finish_text();
        let Some((i, (a, b))) = self.split_ink().filter(|_| self.running.is_none()) else { return };
        let t = self.place();
        let Some((file, from)) = self.anchor(t) else { return };
        self.editor.save();
        let mut right = self.editor.inks[i].1.clone();
        (right.from, right.long) = (from, b - t);
        if keep == Some(false) {
            self.editor.inks[i] = (file, right);
        } else {
            self.editor.inks[i].1.long = t - a;
            if keep.is_none() {
                self.editor.inks.insert(i + 1, (file, right));
                self.editor.picked = Some(i + 1);
            }
        }
        self.ink_changed();
        if keep == Some(true) {
            // The picture still shows the drawing that the options change.
            self.seek(t - 0.05);
        }
    }

    /// Removes the part of the clip before the current place, or after it.
    fn cut_side(&mut self, right: bool) {
        if self.editor.target().is_some() {
            return self.divide_ink(Some(right));
        }
        let Some((i, second)) = self.split_place() else { return };
        let Some(start) = self.tracks().map(|t| t.0[i].start) else { return };
        let t = self.place();
        // Drawings that show at the cut stay for the rest of their time.
        let speed = self.cuts()[i].speed();
        if !self.cut_now() {
            return;
        }
        let second = (second * 1000.0).round() / 1000.0;
        let cut = &mut self.editor.film.cuts[i];
        let (file, back) = (cut.file.clone(), cut.touch.back);
        let old = if back { second..=cut.to } else { cut.from..=second };
        // A clip that plays backwards starts with the end of its part.
        if right != back {
            cut.to = second;
        } else {
            cut.from = second;
        }
        let (a, b) = if right { (0.0, t - start) } else { (t - start, f64::INFINITY) };
        keep_effects(&mut cut.touch, a, b);
        if !right {
            for (_, ink) in self.editor.inks.iter_mut().filter(|k| k.0 == file && !k.1.always && k.1.from != second && old.contains(&k.1.from)) {
                let gone = (second - ink.from).abs() / speed;
                if ink.long - gone >= LEAST {
                    (ink.from, ink.long) = (second, ink.long - gone);
                }
            }
        }
        self.editor.film.clip = Some(i);
        self.cut_done();
        self.seek(if right { t - 0.05 } else { start + 0.01 });
    }

    /// Puts a copied clip between the two clips nearest to a second.
    pub fn paste_clip(&mut self, cut: Cut, at: f64) {
        let Some((tracks, _)) = self.tracks().filter(|_| self.cut_now()) else { return };
        let slot = tracks.iter().take_while(|t| t.start + t.len / 2.0 < at).count();
        self.editor.film.cuts.insert(slot, Cut { join: None, ..cut });
        self.editor.picked = None;
        self.editor.film.clip = Some(slot);
        self.cut_done();
        if let Some((tracks, _)) = self.tracks() {
            self.seek(tracks[slot].start + 0.01);
        }
    }

    /// A right click on the timeline chooses a clip or a drawing. The current place stays.
    pub fn right_film(&mut self, x: f32, y: f32) -> bool {
        let Some(plan) = self.film_plan().filter(|_| self.editor.film.haul.is_none()) else { return false };
        let grab = self.film_grab(x, y);
        self.pick_tool(InkTool::Select);
        (self.editor.film.clip, self.editor.film.effect) = (None, None);
        match grab {
            Grab::Joint(i) if self.cuts()[i].join.is_some() => self.editor.film.joint = Some(i),
            Grab::JointEdge(i, _) => self.editor.film.joint = Some(i),
            Grab::Clip(i) | Grab::Edge(i, _) | Grab::Loud(i) | Grab::Joint(i) => self.editor.film.clip = Some(i),
            Grab::Effect(i, look, _) | Grab::EffectEdge(i, look, ..) => self.pick_effect(i, look),
            Grab::Ink(i, _) | Grab::InkEdge(i, ..) => {
                self.editor.picked = Some(i);
                self.editor.show_style(i);
            }
            Grab::Seek => {}
        }
        self.editor.spot = Some(plan.time(self.editor.film.area, x).clamp(0.0, plan.end));
        true
    }

    fn split(&mut self) {
        if self.editor.target().is_some() {
            return self.divide_ink(None);
        }
        let Some((i, second)) = self.split_place() else { return };
        let Some(start) = self.tracks().map(|t| t.0[i].start) else { return };
        let own = self.place() - start;
        if !self.cut_now() {
            return;
        }
        let second = (second * 1000.0).round() / 1000.0;
        let cuts = &mut self.editor.film.cuts;
        let mut right = cuts[i].clone();
        // The transition stays with the part before the next clip.
        if right.touch.back {
            (cuts[i].from, right.to) = (second, second);
        } else {
            (cuts[i].to, right.from) = (second, second);
        }
        cuts[i].join = None;
        // The fades stay at the outer ends.
        (cuts[i].touch.fall, right.touch.rise) = (0, 0);
        keep_effects(&mut cuts[i].touch, 0.0, own);
        keep_effects(&mut right.touch, own, f64::INFINITY);
        cuts.insert(i + 1, right);
        self.editor.film.clip = Some(i + 1);
        self.cut_done();
    }

    pub fn copy_clip(&mut self) {
        let Some(i) = self.clip_now().filter(|_| self.divides() && self.cut_now()) else { return };
        let one = self.editor.film.cuts[i].clone();
        self.editor.film.cuts[i].join = None;
        self.editor.film.cuts.insert(i + 1, one);
        self.editor.film.clip = Some(i + 1);
        self.cut_done();
        // The picture shows the same place of the copy, which the options change from here on.
        if let Some((tracks, _)) = self.tracks() {
            self.seek(self.place() + tracks[i + 1].start - tracks[i].start);
        }
    }

    pub fn can_drop_clip(&self) -> bool {
        self.running.is_none() && (self.cuts().len() > 1 || self.effect_chosen().is_some())
    }

    pub fn drop_clip(&mut self) {
        if !self.can_drop_clip() {
            return;
        }
        let Some(i) = self.clip_now().filter(|_| self.cut_now()) else { return };
        let place = self.place();
        if let Some((i, look)) = self.effect_chosen() {
            *part_of_effect(&mut self.editor.film.cuts[i], look) = Chosen::default();
            return self.cut_done();
        }
        self.editor.film.cuts.remove(i);
        self.editor.film.clip = None;
        self.cut_done();
        self.seek(place);
    }

    /// Moves a clip in front of the one at `slot`.
    pub fn move_clip(&mut self, i: usize, slot: usize) {
        if slot == i || slot == i + 1 || !self.cut_now() {
            return;
        }
        let to = if slot > i { slot - 1 } else { slot };
        let one = self.editor.film.cuts.remove(i);
        self.editor.film.cuts.insert(to, one);
        self.editor.film.clip = Some(to);
        self.cut_done();
        if let Some((tracks, _)) = self.tracks() {
            self.seek(tracks[to].start + 0.01);
        }
    }

    /// Changes the chosen clip as one step.
    pub fn change_clip(&mut self, change: impl FnOnce(&mut Cut)) {
        let Some(i) = self.clip_now().filter(|_| self.cut_now()) else { return };
        change(&mut self.editor.film.cuts[i]);
        self.cut_done();
    }

    /// The chosen transition with the place of the clip before it.
    pub fn joint_now(&self) -> Option<(usize, Join)> {
        let i = self.editor.film.joint.filter(|_| self.timed())?;
        Some((i, self.cuts().get(i)?.join?))
    }

    /// The start and the end of the transition after a clip, with the cut in the middle.
    fn joint_span(&self, i: usize) -> Option<(f64, f64)> {
        let (tracks, _) = self.tracks()?;
        Some(self.span_of(self.cuts().get(i)?.join, tracks.get(i)?, tracks.get(i + 1)?))
    }

    /// The same for two clips and their transition.
    fn span_of(&self, join: Option<Join>, a: &Track, b: &Track) -> (f64, f64) {
        if self.tape() {
            return (a.start + a.len - a.cross.half, b.start + a.cross.half);
        }
        let half = media::join_length(join, a.len, b.len) / 2.0;
        (b.start - half, b.start + half)
    }

    /// Where the video plays from, so that the chosen transition at the current place shows from its start.
    pub fn joint_start(&self) -> Option<f64> {
        let (a, b) = self.joint_span(self.joint_now()?.0)?;
        (self.place() >= a - 0.02 && self.place() <= b + 0.02).then_some((a - 1.0).max(0.0))
    }

    /// The longest transition after a clip in tenths of a second. It is as long as the shorter clip, so that it
    /// covers at most half of each.
    fn joint_most(&self, i: usize) -> i32 {
        let Some((a, b)) = self.tracks().and_then(|t| Some((*t.0.get(i)?, *t.0.get(i + 1)?))) else { return 1 };
        let tenths = |seconds: f64, most: i32| ((seconds * 10.0 + 1e-6) as i32).clamp(1, most);
        if self.tape() {
            let kind = self.cuts().get(i).and_then(|c| c.join).map_or(0, |j| j.kind);
            return tenths(sound::longest(kind, &a.room, &b.room), LONGEST_BLEND);
        }
        tenths(a.len.min(b.len), LONGEST_JOIN)
    }

    /// Chooses a transition, and the picture shows its middle.
    pub fn pick_joint(&mut self, i: usize) {
        self.pick_tool(InkTool::Select);
        (self.editor.film.clip, self.editor.film.joint) = (None, Some(i));
        self.editor.options_at = 0.0;
        self.show_joint(i);
    }

    fn show_joint(&mut self, i: usize) {
        if let Some((a, b)) = self.joint_span(i) {
            self.seek((a + b) / 2.0);
        }
    }

    /// Gives a cut another transition or none, as one step.
    fn set_join(&mut self, i: usize, join: Option<Join>) {
        if i + 1 >= self.cuts().len() || !self.cut_now() {
            return;
        }
        // Without a word about it, the option for all sounds would put its transition here again.
        let plain = self.tape() && self.settings.num(Num::MergeSoundJoin) != 0;
        self.editor.film.cuts[i].join = join.or(plain.then(|| Join { kind: PLAIN, ..Default::default() }));
        self.cut_done();
        if let Some(join) = join {
            self.editor.film.last_join = join;
            self.pick_joint(i);
        }
    }

    /// Puts a type of transition between a clip and the next one. The length of the old one stays.
    pub fn put_join(&mut self, i: usize, kind: usize) {
        let old = self.cuts().get(i).and_then(|c| c.join).unwrap_or(self.editor.film.last_join);
        let way = if old.kind == kind { old.way } else { 0 };
        self.set_join(i, Some(Join { kind, way, ..old }));
    }

    /// The clip before the cut that is nearest to a second.
    fn cut_near(&self, t: f64) -> Option<usize> {
        let (cuts, tracks) = (self.cuts(), self.tracks()?.0);
        let away = |(i, w): (usize, &[Track])| {
            let (a, b) = self.span_of(cuts[i].join, &w[0], &w[1]);
            (i, ((a + b) / 2.0 - t).abs())
        };
        tracks.windows(2).enumerate().map(away).min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0)
    }

    /// The mouse takes a transition in the options.
    pub fn press_card(&mut self, kind: usize, x: f32, y: f32) {
        if self.running.is_none() {
            self.editor.film.card = Some(Card { kind, effect: None, down: (x, y), at: (x, y), moved: false });
        }
    }

    /// The mouse takes an effect in the options.
    pub fn press_effect(&mut self, look: bool, kind: usize, x: f32, y: f32) {
        self.press_card(kind, x, y);
        if let Some(card) = &mut self.editor.film.card {
            card.effect = Some(look);
        }
    }

    /// True while the mouse drags a card.
    pub fn card_moves(&self) -> bool {
        self.editor.film.card.is_some_and(|c| c.moved)
    }

    /// The clip that would get the effect in the hand of the user, with its start and its end in the clip.
    fn effect_spot(&self) -> Option<(usize, f64, f64)> {
        let card = self.editor.film.card.filter(|c| c.moved && c.effect.is_some() && c.kind > 0)?;
        let area = self.editor.film.area;
        if !area.contains(card.at.0, card.at.1) {
            return None;
        }
        let plan = self.film_plan()?;
        let tracks: Vec<Track> = plan.clips.iter().map(|c| c.0).collect();
        let t = plan.time(area, card.at.0);
        let i = Self::clip_at(&tracks, t);
        let track = tracks.get(i)?;
        // Close to the start of the clip it begins there, and at the end it keeps a second.
        let from = (self.snap_time(&plan, t) - track.start).min(track.len - 1.0).max(0.0);
        let from = if from * plan.k < 10.0 { 0.0 } else { from };
        Some((i, from, (from + DROPPED).min(track.len)))
    }

    /// The mouse lets an effect go. A click without a drag gives it to the chosen clip.
    pub fn drop_effect(&mut self) {
        let spot = self.effect_spot();
        let Some(card) = self.editor.film.card.take() else { return };
        let Some(look) = card.effect else { return };
        if !card.moved {
            return self.act_ink(if look { Do::Look(card.kind) } else { Do::Effect(card.kind) });
        }
        if let Some((i, from, to)) = spot
            && self.cut_now()
        {
            *part_of_effect(&mut self.editor.film.cuts[i], look) = Chosen::of(if look { LOOKS } else { EFFECTS }, card.kind);
            self.time_effect(i, look, from, to);
            self.cut_done();
            self.pick_effect(i, look);
            if let Some((tracks, _)) = self.tracks() {
                self.seek(tracks[i].start + from + 0.01);
            }
        }
    }

    /// The effect that the user chose in the timeline.
    fn effect_chosen(&self) -> Option<(usize, bool)> {
        let film = &self.editor.film;
        let (i, look) = film.effect.filter(|e| film.clip == Some(e.0))?;
        let touch = self.cuts().get(i)?.touch;
        (if look { touch.look } else { touch.effect }.kind > 0).then_some((i, look))
    }

    /// Chooses an effect, and the options show it.
    fn pick_effect(&mut self, i: usize, look: bool) {
        self.pick_tool(InkTool::Select);
        let tab = if self.tape() || look { 2 } else { 1 };
        let film = &mut self.editor.film;
        (film.clip, film.joint, film.effect) = (Some(i), None, Some((i, look)));
        if film.tab != tab {
            film.tab = tab;
            self.editor.options_at = 0.0;
        }
        if tab == 1 {
            // The card of the effect opens.
            self.place_cards();
            self.card = Some((Group::ClipVoice, true));
        }
    }

    /// Gives an effect its start and its end in seconds of its clip. At the end of the clip it goes along with it.
    fn time_effect(&mut self, i: usize, look: bool, from: f64, to: f64) {
        let Some(len) = self.tracks().and_then(|t| t.0.get(i).map(|t| t.len)) else { return };
        let Some(cut) = self.editor.film.cuts.get_mut(i) else { return };
        let one = part_of_effect(cut, look);
        let millis = |t: f64| (t * 1000.0).round() as i32;
        one.from = millis(from.max(0.0));
        one.long = if to >= len - 0.04 { 0 } else { millis(to - from.max(0.0)) };
    }

    pub fn drag_card(&mut self, x: f32, y: f32) {
        if let Some(card) = &mut self.editor.film.card {
            card.at = (x, y);
            card.moved |= (x - card.down.0).hypot(y - card.down.1) > 5.0;
        }
    }

    /// The clip before the cut that would get the card.
    fn card_cut(&self) -> Option<usize> {
        let card = self.editor.film.card.filter(|c| c.moved && c.effect.is_none())?;
        let area = self.editor.film.area;
        if !area.contains(card.at.0, card.at.1) {
            return None;
        }
        self.cut_near(self.film_plan()?.time(area, card.at.0))
    }

    /// The mouse lets a transition go. A click without a drag changes the chosen one, or adds one at the nearest cut.
    pub fn drop_card(&mut self) {
        let cut = self.card_cut();
        let Some(card) = self.editor.film.card.take() else { return };
        let click = || self.joint_now().map(|j| j.0).or_else(|| self.cut_near(self.place()));
        if let Some(i) = if card.moved { cut } else { click() } {
            self.put_join(i, card.kind);
        }
    }

    pub fn drop_joint(&mut self) {
        if let Some((i, _)) = self.joint_now() {
            self.set_join(i, None);
        }
    }

    /// Runs a button of the video editor. Returns false if it is not one.
    pub fn act_film(&mut self, what: Do) -> bool {
        let open = tabs(self).0;
        match what {
            Do::Split => self.split(),
            Do::CutLeft => self.cut_side(false),
            Do::CutRight => self.cut_side(true),
            // The mirrors come after the turn. With one of them, a turn to the right is one to the left before it.
            Do::TurnClip => self.change_clip(|c| c.turn = (c.turn + if c.touch.mirror != c.touch.flip { 3 } else { 1 }) % 4),
            Do::Mirror => self.change_clip(|c| c.touch.mirror = !c.touch.mirror),
            Do::Flip => self.change_clip(|c| c.touch.flip = !c.touch.flip),
            Do::Back | Do::Both if self.gif() => self.next_motion(),
            Do::Back => {
                if self.can_reverse() {
                    self.change_clip(|c| c.touch.back = !c.touch.back);
                }
            }
            Do::Effect(i) => self.change_clip(|c| c.touch.effect = other(EFFECTS, i, c.touch.effect)),
            Do::Look(i) => self.change_clip(|c| c.touch.look = other(LOOKS, i, c.touch.look)),
            Do::Pauses => self.cut_pauses(),
            Do::PlainClip => {
                let (tape, tab) = (self.tape(), self.editor.film.tab);
                self.change_clip(|c| give(tape, tab, &Cut::whole(c.file.clone()), c));
            }
            Do::Tab(i) => {
                let film = &mut self.editor.film;
                let tab = match open {
                    CLIP_TABS | tape::CLIP_TABS => &mut film.tab,
                    WHOLE_TABS | tape::WHOLE_TABS => &mut film.whole_tab,
                    _ => &mut film.ink_tab,
                };
                *tab = i;
                self.editor.options_at = 0.0;
            }
            Do::WholeFilm => (self.editor.film.zoom, self.editor.film.left) = (1.0, 0.0),
            Do::AllClips => {
                if let Some(i) = self.clip_now().filter(|_| self.cut_now()) {
                    let one = self.editor.film.cuts[i].clone();
                    let (tape, tab) = (self.tape(), self.editor.film.tab);
                    for c in &mut self.editor.film.cuts {
                        give(tape, tab, &one, c);
                        // A short clip must keep some pictures.
                        let seconds = self.facts.get(&c.file).map_or(0.0, |f| f.seconds);
                        c.touch.speed = c.touch.speed.min(fastest(c.to.min(seconds) - c.from));
                    }
                    self.cut_done();
                }
            }
            Do::Always(on) => {
                self.editor.film.always = on;
                self.change_time(|ink| ink.always = on);
            }
            Do::Way(way) => {
                if let Some((i, join)) = self.joint_now() {
                    self.set_join(i, Some(Join { way, ..join }));
                }
            }
            Do::DropJoin => self.drop_joint(),
            Do::AllJoins => {
                if let Some((i, join)) = self.joint_now().filter(|_| self.cut_now()) {
                    self.editor.film.cuts.iter_mut().for_each(|c| c.join = Some(join));
                    self.cut_done();
                    self.pick_joint(i);
                }
            }
            Do::Longer(on) => self.zoom_film(if on { 1.5 } else { 1.0 / 1.5 }, None),
            _ => return false,
        }
        true
    }

    /// True if the open tab changes the clip.
    pub fn tab_changed(&self) -> bool {
        let Some(cut) = self.clip_now().and_then(|i| self.cuts().get(i).cloned()) else { return false };
        let mut plain = cut.clone();
        give(self.tape(), self.editor.film.tab, &Cut::whole(cut.file.clone()), &mut plain);
        plain != cut
    }

    /// True if the picture of the clip is larger or smaller than the frame, so that it can move.
    fn clip_moves(&self) -> bool {
        let Some(cut) = self.clip_now().and_then(|i| self.cuts().get(i).cloned()) else { return false };
        let t = cut.touch;
        (t.zoom, t.x, t.y) != (100, 0, 0) || self.other_shape(&cut)
    }

    /// True if one color fills a part of the frame next to the clip.
    fn clip_bars(&self) -> bool {
        let Some(cut) = self.clip_now().and_then(|i| self.cuts().get(i).cloned()) else { return false };
        let t = cut.touch;
        match self.settings.num(Num::MergeFill) {
            0 => t.zoom < 100 || (t.x, t.y) != (0, 0) || self.other_shape(&cut),
            2 => t.zoom < 100,
            _ => false,
        }
    }

    fn other_shape(&self, cut: &Cut) -> bool {
        let turn = cut.turn + self.parts.get(&cut.file).map_or(0, |p| p.1);
        let ratio = self.facts.get(&cut.file).map_or(0.0, |f| if turn % 2 == 0 { f.ratio } else { 1.0 / f.ratio.max(0.01) });
        self.merged_frame().is_some_and(|((w, h), _)| (ratio * h as f32 / w.max(1) as f32 - 1.0).abs() >= 0.01)
    }

    /// Changes the time of the chosen drawing as one step.
    pub fn change_time(&mut self, change: impl FnOnce(&mut Ink)) {
        let Some(i) = self.editor.target().filter(|_| self.running.is_none()) else { return };
        let single = self.editor.typing.is_none() && !self.editor.sliding;
        if single {
            self.editor.save();
        }
        change(&mut self.editor.inks[i].1);
        if single {
            self.ink_changed();
        }
    }

    /// The effect of the clip now: the one of its sound, or the one of its picture.
    pub fn effect_now(&self, look: bool) -> Chosen {
        let touch = self.clip_now().and_then(|i| self.cuts().get(i).map(|c| c.touch)).unwrap_or_default();
        if look { touch.look } else { touch.effect }
    }

    /// The option of an effect that a number changes.
    pub fn tune(&self, dial: Dial) -> Option<&'static Tune> {
        match dial {
            Dial::Tune(n) => EFFECTS[self.effect_now(false).kind].tunes.get(n),
            Dial::Look(n) => LOOKS[self.effect_now(true).kind].tunes.get(n),
            _ => None,
        }
    }

    /// True if this number belongs to a clip.
    pub fn clip_dial(&self, dial: Dial) -> bool {
        matches!(dial, Dial::Speed | Dial::Loud | Dial::Light | Dial::Contrast | Dial::Vivid | Dial::From | Dial::To | Dial::Zoom | Dial::X | Dial::Y | Dial::Rise | Dial::Fall | Dial::Span | Dial::Cross | Dial::Pitch | Dial::Bass | Dial::Middle | Dial::Treble | Dial::Clean | Dial::Even | Dial::Side | Dial::Tune(_) | Dial::Look(_))
    }

    pub fn save_clip(&mut self) {
        self.cut_now();
    }

    /// The number of a clip or the time of a drawing, or nothing for the other numbers.
    pub fn film_dial(&self, dial: Dial) -> Option<f32> {
        if dial == Dial::Cross {
            return self.joint_now().map(|(i, j)| j.tenths.min(self.joint_most(i)) as f32 / 10.0);
        }
        if self.clip_dial(dial) {
            let i = self.clip_now()?;
            let (cut, track) = (self.cuts().get(i)?.clone(), *self.tracks()?.0.get(i)?);
            return Some(match dial {
                Dial::Speed => cut.touch.speed as f32,
                Dial::Loud => cut.touch.volume as f32 / 10.0,
                Dial::Light => cut.touch.light as f32,
                Dial::Contrast => cut.touch.contrast as f32,
                Dial::Vivid => cut.touch.vivid as f32,
                Dial::Zoom => cut.touch.zoom as f32,
                Dial::X => cut.touch.x as f32,
                Dial::Y => cut.touch.y as f32,
                Dial::Rise => cut.touch.rise as f32 / 10.0,
                Dial::Fall => cut.touch.fall as f32 / 10.0,
                Dial::Pitch => cut.touch.pitch as f32,
                Dial::Bass => cut.touch.bass as f32,
                Dial::Middle => cut.touch.middle as f32,
                Dial::Treble => cut.touch.treble as f32,
                Dial::Clean => cut.touch.clean as f32,
                Dial::Even => cut.touch.even as f32,
                Dial::Side => cut.touch.pan as f32,
                Dial::Tune(n) => cut.touch.effect.tune[n] as f32 / self.tune(dial)?.scale(),
                Dial::Look(n) => cut.touch.look.tune[n] as f32 / self.tune(dial)?.scale(),
                Dial::Span => track.len as f32,
                Dial::From => track.own.0 as f32,
                _ => track.own.1 as f32,
            });
        }
        let (film, ink) = (&self.editor.film, self.editor.target().map(|i| &self.editor.inks[i].1));
        match dial {
            Dial::Long => Some(ink.map_or(film.long, |i| i.long) as f32),
            Dial::Fade => Some(ink.map_or(film.fade, |i| i.fade) as f32),
            _ => None,
        }
    }

    /// Sets such a number. Returns false for the other ones.
    pub fn set_film_dial(&mut self, dial: Dial, value: f32) -> bool {
        if dial == Dial::Cross {
            let Some((i, join)) = self.joint_now() else { return true };
            let join = Join { tenths: ((value * 10.0).round() as i32).clamp(1, self.joint_most(i)), ..join };
            if !self.editor.sliding {
                self.set_join(i, Some(join));
            } else if let Some(cut) = self.editor.film.cuts.get_mut(i) {
                cut.join = Some(join);
                self.editor.film.last_join = join;
                self.show_joint(i);
            }
            return true;
        }
        if !self.clip_dial(dial) {
            let v = (value as f64 * 100.0).round() / 100.0;
            match dial {
                Dial::Long => {
                    let v = v.clamp(LEAST, 36_000.0);
                    self.editor.film.long = v;
                    self.change_time(|i| i.long = v);
                }
                Dial::Fade => {
                    let v = v.clamp(0.0, 10.0);
                    self.editor.film.fade = v;
                    self.change_time(|i| i.fade = v);
                }
                _ => return false,
            }
            return true;
        }
        let Some((i, track)) = self.clip_now().and_then(|i| Some((i, *self.tracks()?.0.get(i)?))) else { return true };
        let seconds = self.cuts().get(i).and_then(|c| self.file_seconds(&c.file)).unwrap_or(0.0);
        let whole = |low: i32, high: i32| (value.round() as i32).clamp(low, high);
        let second = (value as f64 * 1000.0).round() / 1000.0;
        let tuned = self.tune(dial).map_or(0, |t| ((value * t.scale()).round() as i32).clamp(t.low, t.high));
        let least = LEAST * track.speed.max(1.0);
        let part = track.own.1 - track.own.0;
        let fastest = fastest(part);
        // What the transitions take stays the same.
        let lost = part / track.speed - track.len;
        let change = move |c: &mut Cut| match dial {
            Dial::Speed => c.touch.speed = whole(SPEEDS.0, fastest),
            Dial::Loud => c.touch.volume = ((value * 10.0).round() as i32).clamp(SILENT, LOUDEST),
            Dial::Light => c.touch.light = whole(-100, 100),
            Dial::Contrast => c.touch.contrast = whole(-100, 100),
            Dial::Vivid => c.touch.vivid = whole(-100, 100),
            Dial::Zoom => c.touch.zoom = whole(10, 400),
            Dial::X => c.touch.x = whole(-100, 100),
            Dial::Y => c.touch.y = whole(-100, 100),
            Dial::Rise => c.touch.rise = ((value * 10.0).round() as i32).clamp(0, 600),
            Dial::Fall => c.touch.fall = ((value * 10.0).round() as i32).clamp(0, 600),
            Dial::Pitch => c.touch.pitch = whole(-12, 12),
            Dial::Bass => c.touch.bass = whole(-sound::TONE, sound::TONE),
            Dial::Middle => c.touch.middle = whole(-sound::TONE, sound::TONE),
            Dial::Treble => c.touch.treble = whole(-sound::TONE, sound::TONE),
            Dial::Clean => c.touch.clean = whole(0, 100),
            Dial::Even => c.touch.even = whole(0, 100),
            Dial::Side => c.touch.pan = whole(-100, 100),
            Dial::Tune(n) => c.touch.effect.tune[n] = tuned,
            Dial::Look(n) => c.touch.look.tune[n] = tuned,
            // The speed that gives the clip this length.
            Dial::Span => c.touch.speed = ((part / (value.max(0.01) as f64 + lost) * 100.0).round() as i32).clamp(SPEEDS.0, fastest),
            Dial::From => c.from = second.clamp(0.0, (track.own.1 - least).max(0.0)),
            _ => c.to = if second >= seconds - 0.05 { f64::INFINITY } else { second.max(track.own.0 + least) },
        };
        // With another speed, the preview stays at the same picture of the clip.
        let part = (self.place() - track.start) / track.len.max(1e-3);
        let stay = matches!(dial, Dial::Speed | Dial::Span) && (0.0..1.0).contains(&part);
        if self.editor.sliding {
            if let Some(cut) = self.editor.film.cuts.get_mut(i) {
                change(cut);
            }
        } else {
            self.change_clip(change);
            let back = self.cuts().get(i).is_some_and(|c| c.touch.back);
            if dial == if back { Dial::To } else { Dial::From } {
                self.keep_inks(i, if back { track.own.1 } else { track.own.0 }, second);
            }
        }
        if stay && let Some(new) = self.tracks().and_then(|t| t.0.get(i).copied()) {
            self.seek(new.start + part * new.len);
        }
        true
    }

    /// Where such a number is on its slider, from 0 to 1.
    pub fn film_dial_part(&self, dial: Dial) -> Option<f32> {
        let value = self.film_dial(dial)?;
        Some(match dial {
            Dial::Speed | Dial::Loud => part_of(dial, value),
            // The size as it is stands in the middle.
            Dial::Zoom if value < 100.0 => (value - 10.0) / 180.0,
            Dial::Zoom => 0.5 + (value - 100.0) / 600.0,
            Dial::Rise | Dial::Fall => value / 5.0,
            Dial::Cross => (value - 0.1) / self.cross_room(),
            Dial::Long => ((value - 0.5) / 29.5).max(0.0).sqrt(),
            Dial::Fade => value / 3.0,
            Dial::Pitch | Dial::Bass | Dial::Middle | Dial::Treble => (value + 12.0) / 24.0,
            Dial::Clean | Dial::Even => value / 100.0,
            Dial::Tune(_) | Dial::Look(_) => self.tune(dial).map_or(0.0, |t| t.part(value * t.scale())),
            _ => (value + 100.0) / 200.0,
        }
        .clamp(0.0, 1.0))
    }

    /// The seconds between both ends of the slider for the length of a transition.
    fn cross_room(&self) -> f32 {
        self.joint_now().map_or(1.0, |j| (self.joint_most(j.0) - 1).max(1) as f32 / 10.0)
    }

    /// The number at a place on the slider.
    pub fn film_value(&self, dial: Dial, part: f32) -> Option<f32> {
        let near = |v: f32, step: f32| (v / step).round() * step;
        // The slider stops at its marks.
        if let Some(stop) = stops(dial).iter().find(|s| (part_of(dial, s.0) - part).abs() < 0.02) {
            return Some(stop.0);
        }
        Some(match dial {
            Dial::Speed => match speed_at(part) {
                v if v < 100.0 => near(v, 5.0),
                v if v < 1000.0 => near(v, 10.0),
                v => near(v, 100.0),
            },
            Dial::Loud if part < FLOOR => if part < FLOOR / 2.0 { SILENT as f32 / 10.0 } else { QUIET as f32 / 10.0 },
            Dial::Loud => near((part - FLOOR) / (1.0 - FLOOR) * 80.0 - 60.0, 0.5),
            Dial::Zoom if (part - 0.5).abs() < 0.02 => 100.0,
            Dial::Zoom => near(if part < 0.5 { 10.0 + part * 180.0 } else { 100.0 + (part - 0.5) * 600.0 }, 5.0),
            Dial::Rise | Dial::Fall => near(part * 5.0, 0.1),
            Dial::Cross => near(0.1 + part * self.cross_room(), 0.1),
            Dial::Pitch | Dial::Bass | Dial::Middle | Dial::Treble => near(part * 24.0 - 12.0, 1.0),
            Dial::Clean | Dial::Even => near(part * 100.0, 5.0),
            Dial::Tune(_) | Dial::Look(_) => self.tune(dial).map_or(0.0, |t| t.at(part) as f32 / t.scale()),
            Dial::Light | Dial::Contrast | Dial::Vivid | Dial::X | Dial::Y | Dial::Side => near(part * 200.0 - 100.0, 5.0),
            Dial::Long => near(0.5 + part * part * 29.5, if part < 0.5 { 0.1 } else { 0.5 }),
            Dial::Fade => near(part * 3.0, 0.1),
            _ => return None,
        })
    }

    fn bars(&self, end: f64) -> Vec<(usize, (f64, f64), usize)> {
        let all = self.editor.inks.iter().enumerate();
        let mut all: Vec<_> = all.flat_map(|(i, (f, ink))| self.spans(f, ink).into_iter().map(move |s| (i, (s.0, s.1.min(end))))).collect();
        all.sort_by(|a, b| a.1.0.total_cmp(&b.1.0).then(a.0.cmp(&b.0)));
        // Each one takes the first line that is free at its time.
        let mut free: Vec<f64> = vec![];
        let line = |(i, s): (usize, (f64, f64))| {
            let at = free.iter().position(|f| *f <= s.0 + 1e-6).unwrap_or(free.len());
            if at == free.len() {
                free.push(0.0);
            }
            free[at] = s.1;
            (i, s, at)
        };
        all.into_iter().map(line).collect()
    }

    fn lanes(&self) -> usize {
        self.tracks().map_or(0, |t| self.bars(t.1).iter().map(|b| b.2 + 1).max().unwrap_or(0))
    }

    /// The height of the timeline with its buttons.
    pub fn film_height(&self) -> f32 {
        let more = [true, false].into_iter().filter(|l| self.has_effects(*l)).count() as f32 * EFFECT;
        if self.tape() {
            return HEAD + RULER + 8.0 + tape::HIGH + 20.0 + more;
        }
        HEAD + RULER + self.lanes().clamp(1, 3) as f32 * LANE + 6.0 + CLIP + 12.0 + more
    }

    /// True if a clip has an effect of its picture, or of its sound. A sound has no picture.
    fn has_effects(&self, look: bool) -> bool {
        !(look && self.tape()) && self.cuts().iter().any(|c| if look { c.touch.look } else { c.touch.effect }.kind > 0)
    }

    fn film_plan(&self) -> Option<Plan> {
        let f = &self.editor.film;
        let (tracks, end) = self.tracks()?;
        let fit = (f.area.w - PAD * 2.0).max(1.0) as f64 / self.film_room(end);
        let (k, left) = f.haul.map_or((fit * f.zoom, f.left), |h| h.view);
        let mut plan = Plan { k, left, end, bars: vec![], effects: vec![], clips: vec![] };
        // While the mouse pulls a start, the clip stays where its end is.
        let shift = match f.haul {
            Some(Haul { grab: Grab::Edge(i, false), stop, .. }) => tracks.get(i).map(|t| (i, stop - t.start - t.len)),
            _ => None,
        };
        let count = self.lanes();
        let lane = if count <= 3 { LANE } else { LANE * 3.0 / count as f32 };
        let top = f.area.y + RULER;
        for (ink, span, line) in self.bars(end) {
            let (a, b) = (plan.x(f.area, span.0), plan.x(f.area, span.1));
            plan.bars.push(Bar { ink, span, r: rect(a, top + line as f32 * lane, (b - a).max(4.0), (lane - 2.0).max(2.0)) });
        }
        let (y, high) = if self.tape() { (top + 6.0, tape::HIGH) } else { (top + count.clamp(1, 3) as f32 * LANE + 4.0, CLIP) };
        let y = y + if self.has_effects(true) { EFFECT } else { 0.0 };
        for (i, t) in tracks.iter().enumerate() {
            let more = shift.filter(|s| i >= s.0).map_or(0.0, |s| s.1);
            let (a, b) = (plan.x(f.area, t.start + more), plan.x(f.area, t.start + t.len + more));
            plan.clips.push((*t, rect(a, y, (b - a - 2.0).max(2.0), high)));
        }
        for (i, (cut, (t, r))) in self.cuts().iter().zip(&plan.clips).enumerate() {
            for (look, one, y) in [(true, cut.touch.look, y - EFFECT), (false, cut.touch.effect, y + high + 4.0)] {
                if one.kind == 0 || look && self.tape() {
                    continue;
                }
                let span = one.span(t.len);
                let (a, b) = ((span.0 * plan.k) as f32, (span.1 * plan.k) as f32);
                plan.effects.push(Strip { clip: i, look, span, r: rect(r.x + a, y, (b - a - 2.0).max(4.0), EFFECT - 4.0) });
            }
        }
        Some(plan)
    }

    /// The height of the line that shows the volume of a clip. Without a sound there is no line.
    fn sound_line(&self, cut: &Cut, r: Rect) -> Option<f32> {
        if self.tape() {
            return Some(r.y + r.h - 5.0 - level(cut.touch.volume) * (r.h - NAME - 10.0));
        }
        let sounds = !self.gif() && self.tapes.get(&cut.file).is_some_and(|w| !w.is_empty()) && !self.settings.on(Flag::MergeMute);
        sounds.then(|| r.y + r.h - 3.0 - level(cut.touch.volume) * (SOUND - 6.0))
    }

    /// The part of the timeline that the transition after a clip covers.
    fn joint_strip(&self, plan: &Plan, i: usize, join: Option<Join>) -> Option<Rect> {
        join?;
        let next = plan.clips.get(i + 1)?;
        let (a, b) = self.span_of(join, &plan.clips[i].0, &next.0);
        let (r, wide) = (next.1, ((b - a) * plan.k).max(2.0) as f32);
        if self.tape() {
            // It holds on to the clips, which move while the mouse pulls an end, and which silence keeps apart.
            let (end, next) = (plan.clips[i].1.x + plan.clips[i].1.w, r.x);
            return Some(rect((end + next) / 2.0 - wide / 2.0, r.y + NAME, wide, r.h - NAME));
        }
        Some(rect(r.x - 1.0 - wide / 2.0, r.y, wide, r.h))
    }

    /// The place of the sign for each transition, or of the plus where there is none.
    fn joints(&self, plan: &Plan) -> Vec<(usize, Option<Join>, Rect)> {
        let cuts = self.cuts();
        let one = |(i, w): (usize, &[(Track, Rect)])| {
            let (a, b) = (w[0], w[1]);
            let join = cuts.get(i)?.join;
            let narrow = a.1.w.min(b.1.w);
            if join.is_none() && narrow < 24.0 {
                return None;
            }
            let wide = if join.is_some() { narrow.clamp(8.0, 24.0) } else { 20.0 };
            // In the middle of the small pictures.
            let y = if self.tape() { a.1.y + NAME + (a.1.h - NAME) / 2.0 } else { a.1.y + NAME + (a.1.h - NAME - SOUND) / 2.0 };
            let x = match self.joint_strip(plan, i, join).filter(|_| self.tape()) {
                Some(strip) => strip.x + strip.w / 2.0,
                None => b.1.x - 1.0,
            };
            Some((i, join, rect(x - wide / 2.0, y - 10.0, wide, 20.0)))
        };
        // A GIF has plain cuts.
        plan.clips.windows(2).enumerate().filter(|_| !self.gif()).filter_map(one).collect()
    }

    /// What is under the mouse.
    pub fn film_grab(&self, x: f32, y: f32) -> Grab {
        let Some(plan) = self.film_plan() else { return Grab::Seek };
        if let Some(joint) = self.joints(&plan).into_iter().find(|j| j.2.inset(-1.0, -1.0).contains(x, y)) {
            return Grab::Joint(joint.0);
        }
        let near = |r: Rect| (r.w / 4.0).clamp(2.0, 7.0);
        // A transition takes the mouse on the small pictures. Above and below them are the clips.
        let cuts = self.cuts();
        for (i, r) in cuts.iter().enumerate().filter_map(|(i, c)| Some((i, self.joint_strip(&plan, i, c.join)?))) {
            let (top, low) = if self.tape() { (0.0, 0.0) } else { (NAME, SOUND) };
            if x >= r.x && x < r.x + r.w && y >= r.y + top && y < r.y + r.h - low {
                let e = near(r);
                return match () {
                    _ if x > r.x + r.w - e => Grab::JointEdge(i, true),
                    _ if x < r.x + e => Grab::JointEdge(i, false),
                    _ => Grab::Joint(i),
                };
            }
        }
        for b in plan.bars.iter().rev().filter(|b| b.r.inset(-3.0, 0.0).contains(x, y)) {
            let e = near(b.r);
            return match () {
                _ if x > b.r.x + b.r.w - e => Grab::InkEdge(b.ink, true, b.span),
                _ if x < b.r.x + e => Grab::InkEdge(b.ink, false, b.span),
                _ => Grab::Ink(b.ink, b.span),
            };
        }
        for b in plan.effects.iter().filter(|b| b.r.inset(-3.0, 0.0).contains(x, y)) {
            let e = near(b.r);
            return match () {
                _ if x > b.r.x + b.r.w - e => Grab::EffectEdge(b.clip, b.look, true, b.span),
                _ if x < b.r.x + e => Grab::EffectEdge(b.clip, b.look, false, b.span),
                _ => Grab::Effect(b.clip, b.look, b.span),
            };
        }
        for (i, (_, r)) in plan.clips.iter().enumerate().filter(|c| c.1.1.inset(-1.0, 0.0).contains(x, y)) {
            let e = near(*r);
            return match () {
                _ if x > r.x + r.w - e => Grab::Edge(i, true),
                _ if x < r.x + e => Grab::Edge(i, false),
                _ if self.sound_line(&cuts[i], *r).is_some_and(|l| (l - y).abs() < 5.0) => Grab::Loud(i),
                _ => Grab::Clip(i),
            };
        }
        Grab::Seek
    }

    /// If the mouse can pull something here, the cursor shows it. True means up and down.
    pub fn film_pulls(&self) -> Option<bool> {
        let e = &self.editor;
        let grab = e.film.haul.map_or_else(|| self.film_grab(e.mouse.0, e.mouse.1), |h| h.grab);
        match grab {
            Grab::Edge(..) | Grab::InkEdge(..) | Grab::JointEdge(..) | Grab::EffectEdge(..) => Some(false),
            Grab::Loud(_) => Some(true),
            _ => None,
        }
    }

    /// The mouse goes down on the timeline. Returns true if it moves the current place.
    pub fn press_film(&mut self, x: f32, y: f32) -> bool {
        self.finish_text();
        self.editor.film.note.clear();
        let Some(plan) = self.film_plan() else { return false };
        let grab = if self.running.is_some() { Grab::Seek } else { self.film_grab(x, y) };
        let t = plan.time(self.editor.film.area, x);
        let place = self.place();
        let (mut old, mut stop) = ((0.0, 0.0), 0.0);
        match grab {
            Grab::Seek => {
                // Below the ruler, a click next to everything lets the chosen drawing and the clip go.
                if y > self.editor.film.area.y + RULER {
                    (self.editor.picked, self.editor.film.clip, self.editor.film.joint) = (None, None, None);
                }
                self.seek(t);
            }
            // The plus adds one when the mouse lets it go.
            Grab::Joint(i) => {
                if self.cuts()[i].join.is_some() {
                    self.pick_joint(i);
                }
            }
            Grab::JointEdge(i, _) => {
                self.pick_joint(i);
                old = self.joint_span(i).unwrap_or(old);
                self.cut_now();
            }
            Grab::Clip(i) | Grab::Edge(i, _) | Grab::Loud(i) => {
                self.pick_tool(InkTool::Select);
                (self.editor.film.clip, self.editor.film.effect) = (Some(i), None);
                let track = plan.clips[i].0;
                // The picture shows the clip that the options change.
                if place < track.start || place >= track.start + track.len {
                    self.seek(t.clamp(track.start + 0.01, track.start + track.len - 0.05));
                }
                if matches!(grab, Grab::Edge(..)) && self.cut_now() {
                    (old, stop) = (track.own, track.start + track.len);
                }
                if matches!(grab, Grab::Loud(_)) && self.cut_now() {
                    old.0 = self.editor.film.cuts[i].touch.volume as f64;
                }
            }
            Grab::Effect(i, look, span) | Grab::EffectEdge(i, look, _, span) => {
                self.pick_effect(i, look);
                let start = plan.clips[i].0.start;
                let (a, b) = (start + span.0, start + span.1);
                if place < a || place >= b {
                    self.seek(t.clamp(a + 0.01, (b - 0.01).max(a + 0.01)));
                }
                self.cut_now();
            }
            Grab::Ink(i, span) | Grab::InkEdge(i, _, span) => {
                self.pick_tool(InkTool::Select);
                self.editor.film.clip = None;
                self.editor.picked = Some(i);
                self.editor.show_style(i);
                if place < span.0 || place >= span.1 {
                    self.seek(t.clamp(span.0 + 0.01, (span.1 - 0.01).max(span.0)));
                }
                self.editor.save();
            }
        }
        self.editor.film.haul = Some(Haul { grab, down: x, at: x, moved: false, level: y, old, stop, view: (plan.k, plan.left) });
        grab == Grab::Seek
    }

    /// Where the current place and the drawings snap to: the ends of the clips and of the transitions.
    fn marks(&self, plan: &Plan) -> Vec<f64> {
        let cuts = self.cuts();
        let pairs = plan.clips.windows(2).zip(&cuts).filter(|p| p.1.join.is_some());
        let spans = pairs.map(|(w, c)| self.span_of(c.join, &w[0].0, &w[1].0)).flat_map(|s| [s.0, s.1]);
        plan.clips.iter().map(|c| c.0.start).chain([plan.end]).chain(spans).collect()
    }

    /// A time close to one of the marks or to the current place becomes the same.
    fn snap_time(&self, plan: &Plan, t: f64) -> f64 {
        if !self.settings.on(Flag::EditorSnap) {
            return t;
        }
        let ends = self.marks(plan).into_iter().chain([self.place()]);
        let near = ends.min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()));
        near.filter(|n| (n - t).abs() * plan.k < 6.0).unwrap_or(t)
    }

    pub fn drag_film(&mut self, x: f32, y: f32) {
        let Some(mut haul) = self.editor.film.haul else { return };
        haul.at = x;
        let up = haul.level - y;
        // A plus is over the ends of two clips. A drag there still trims the one that the mouse took.
        if let Grab::Joint(i) = haul.grab
            && (x - haul.down).abs() > 3.0
            && self.cuts().get(i).is_some_and(|c| c.join.is_none())
            && let Some(plan) = self.film_plan()
        {
            let end = haul.down < plan.clips[i + 1].1.x - 1.0;
            let i = if end { i } else { i + 1 };
            self.pick_tool(InkTool::Select);
            if self.cut_now() {
                self.editor.film.clip = Some(i);
                let track = plan.clips[i].0;
                (haul.grab, haul.old, haul.stop) = (Grab::Edge(i, end), track.own, track.start + track.len);
            }
        }
        haul.moved |= if matches!(haul.grab, Grab::Loud(_)) { up.abs() >= 1.0 } else { (x - haul.down).abs() > 3.0 };
        self.editor.film.haul = Some(haul);
        let Some(plan) = self.film_plan() else { return };
        let area = self.editor.film.area;
        let by = (x - haul.down) as f64 / plan.k;
        match haul.grab {
            Grab::Seek => {
                let t = plan.time(area, x);
                // The line stops at the ends of clips, transitions and drawings.
                let effect = |b: &Strip| [b.span.0, b.span.1].map(|t| plan.clips[b.clip].0.start + t);
                let ends = self.marks(&plan).into_iter().chain(plan.bars.iter().flat_map(|b| [b.span.0, b.span.1])).chain(plan.effects.iter().flat_map(effect));
                let near = ends.min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()));
                let snap = near.filter(|n| self.settings.on(Flag::EditorSnap) && (n - t).abs() * plan.k < 5.0);
                self.seek(snap.unwrap_or(t));
            }
            _ if !haul.moved => {}
            Grab::Clip(_) | Grab::Joint(_) => {}
            // Both ends move, because the cut stays in the middle.
            Grab::JointEdge(i, end) => {
                let both = if self.tape() && self.cuts().get(i).is_some_and(|c| c.join.is_some_and(|j| j.kind == SILENCE)) { 1.0 } else { 2.0 };
                let long = haul.old.1 - haul.old.0 + if end { by } else { -by } * both;
                let tenths = ((long * 10.0).round() as i32).clamp(1, self.joint_most(i));
                if let Some(join) = self.editor.film.cuts.get_mut(i).and_then(|c| c.join.as_mut()) {
                    join.tenths = tenths;
                    self.editor.film.last_join = *join;
                }
            }
            Grab::Loud(i) => {
                if let Some(cut) = self.editor.film.cuts.get_mut(i) {
                    cut.touch.volume = pulled(haul.old.0 as f32, up);
                }
            }
            // The end of a picture sets the length of the GIF.
            Grab::Edge(_, end) if !self.divides() => {
                if end {
                    let range = Num::StillLength.range();
                    self.settings.set_num(Num::StillLength, (((haul.old.1 + by) * 10.0).round() as i32).clamp(range.min, range.max));
                }
            }
            Grab::Edge(i, end) => {
                let Some(cut) = self.editor.film.cuts.get(i).cloned() else { return };
                let seconds = self.file_seconds(&cut.file).unwrap_or(0.0);
                // The left end of a sound that plays backwards is the end of its part.
                let (left, end, by) = if cut.touch.back { (!end, !end, -by) } else { (!end, end, by) };
                let (speed, room) = (cut.speed(), 6.0 / plan.k * cut.speed());
                let new = haul.old.0 * !end as i32 as f64 + haul.old.1 * end as i32 as f64 + by * speed;
                let least = LEAST * speed.max(1.0);
                let cut = &mut self.editor.film.cuts[i];
                let new = (new * 100.0).round() / 100.0;
                if end {
                    let new = new.max(haul.old.0 + least);
                    // The whole rest of the file, also if its length is not exact.
                    cut.to = if new > seconds - room { f64::INFINITY } else { new };
                } else {
                    let new = new.min(haul.old.1 - least);
                    cut.from = if new < room { 0.0 } else { new };
                }
                // The picture shows the first or the last frame of the clip.
                if let Some((tracks, _)) = self.tracks() {
                    let t = tracks[i];
                    self.seek(if left { t.start + 0.01 } else { t.start + t.len - 0.06 });
                }
            }
            Grab::Effect(i, look, span) => {
                let Some(mut now) = self.editor.film.clip.filter(|n| *n < self.editor.film.cuts.len()) else { return };
                let tracks: Vec<Track> = plan.clips.iter().map(|c| c.0).collect();
                let aim = Self::clip_at(&tracks, plan.time(area, x));
                // It goes to the clip under the mouse, if that one has no effect of this kind.
                if aim != now && part_of_effect(&mut self.editor.film.cuts[aim], look).kind == 0 {
                    let one = std::mem::take(part_of_effect(&mut self.editor.film.cuts[now], look));
                    *part_of_effect(&mut self.editor.film.cuts[aim], look) = one;
                    now = aim;
                    (self.editor.film.clip, self.editor.film.effect) = (Some(now), Some((now, look)));
                }
                let (home, track) = (tracks[i], tracks[now]);
                let long = span.1 - span.0;
                let whole = long >= home.len - 0.04;
                let start = home.start + span.0 + by;
                let (a, b) = (self.snap_time(&plan, start), self.snap_time(&plan, start + long));
                let a = if a != start { a } else { b - long } - track.start;
                let (a, b) = if whole && now == i {
                    // An effect of the whole clip has no free place, so it starts later or ends earlier.
                    (a.clamp(0.0, (track.len - LEAST).max(0.0)), (a + long).clamp(LEAST.min(track.len), track.len))
                } else if whole {
                    (0.0, track.len)
                } else {
                    let long = long.min(track.len);
                    let a = a.clamp(0.0, track.len - long);
                    (a, a + long)
                };
                self.time_effect(now, look, a, b);
            }
            Grab::EffectEdge(i, look, end, span) => {
                let track = plan.clips[i].0;
                let t = self.snap_time(&plan, track.start + if end { span.1 } else { span.0 } + by) - track.start;
                let t = t.clamp(0.0, track.len);
                let (a, b) = if end { (span.0, t.max(span.0 + LEAST)) } else { (t.min(span.1 - LEAST).max(0.0), span.1) };
                self.time_effect(i, look, a, b);
                // The picture shows the first or the last moment of the effect.
                self.seek(track.start + if end { (b - 0.06).max(a) } else { a + 0.01 });
            }
            Grab::Ink(i, span) => {
                if self.editor.inks[i].1.always {
                    return;
                }
                let long = span.1 - span.0;
                let (a, b) = (self.snap_time(&plan, span.0 + by), self.snap_time(&plan, span.1 + by));
                // The end that found a neighbor decides.
                let a = if a != span.0 + by { a } else { b - long };
                self.set_span(i, a.clamp(0.0, (plan.end - LEAST).max(0.0)), None);
            }
            Grab::InkEdge(i, end, span) => {
                self.editor.inks[i].1.always = false;
                let t = self.snap_time(&plan, if end { span.1 } else { span.0 } + by).clamp(0.0, plan.end);
                let (a, b) = if end { (span.0, t.max(span.0 + LEAST)) } else { (t.min(span.1 - LEAST).max(0.0), span.1) };
                self.set_span(i, a, Some(b - a));
                self.editor.film.always = false;
                self.editor.film.long = b - a;
            }
        }
    }

    /// Puts a drawing at a second of the new video.
    fn set_span(&mut self, i: usize, start: f64, long: Option<f64>) {
        let Some((file, from)) = self.anchor(start) else { return };
        let (own, ink) = &mut self.editor.inks[i];
        (*own, ink.from) = (file, from);
        if let Some(long) = long {
            ink.long = long;
        }
    }

    /// The place in the list where a moved clip lands.
    fn film_slot(&self) -> Option<(usize, usize)> {
        let haul = self.editor.film.haul.filter(|h| h.moved)?;
        let Grab::Clip(i) = haul.grab else { return None };
        let plan = self.film_plan()?;
        let slot = plan.clips.iter().take_while(|c| c.1.x + c.1.w / 2.0 < haul.at).count();
        Some((i, slot))
    }

    /// The mouse lets go of what it held on the timeline.
    pub fn release_film(&mut self) {
        let slot = self.film_slot();
        let Some(haul) = self.editor.film.haul.take() else { return };
        match haul.grab {
            Grab::Seek => {}
            Grab::Joint(i) => {
                if self.cuts().get(i).is_some_and(|c| c.join.is_none()) {
                    self.put_join(i, self.editor.film.last_join.kind);
                }
            }
            Grab::Clip(_) => {
                if let Some((i, slot)) = slot {
                    self.move_clip(i, slot);
                } else if self.tape() && !haul.moved && let Some(plan) = self.film_plan() {
                    // A sound has no picture to look for the place of a cut, so a click in its wave goes there.
                    self.seek(plan.time(self.editor.film.area, haul.down));
                }
            }
            Grab::Edge(..) if !self.divides() => self.ink_changed(),
            Grab::Edge(i, end) => {
                if let Some(cut) = self.editor.film.cuts.get(i).cloned()
                    && !end
                {
                    if cut.touch.back { self.keep_inks(i, haul.old.1, cut.to) } else { self.keep_inks(i, haul.old.0, cut.from) }
                }
                self.cut_done();
            }
            Grab::Loud(_) | Grab::Effect(..) | Grab::EffectEdge(..) => self.cut_done(),
            Grab::JointEdge(i, _) => {
                self.cut_done();
                self.editor.film.joint = Some(i);
            }
            Grab::Ink(..) | Grab::InkEdge(..) => self.ink_changed(),
        }
    }

    /// Drawings at the start of a clip stay when the clip starts later.
    fn keep_inks(&mut self, i: usize, old: f64, new: f64) {
        let film = &self.editor.film;
        let (file, back) = (film.cuts[i].file.clone(), film.cuts[i].touch.back);
        let other: Vec<(f64, f64)> = film.cuts.iter().enumerate().filter(|c| c.0 != i && c.1.file == file).map(|c| (c.1.from, c.1.to)).collect();
        for (f, ink) in &mut self.editor.inks {
            let gone = if back { ink.from <= old && ink.from > new } else { ink.from >= old && ink.from < new };
            if *f == file && gone && !other.iter().any(|o| ink.from >= o.0 && ink.from < o.1) {
                ink.from = new;
            }
        }
    }

    /// Changes how much of the video the timeline shows. The time under `at` stays there, or else the current place.
    pub fn zoom_film(&mut self, by: f64, at: Option<f32>) {
        let Some(plan) = self.film_plan() else { return };
        let area = self.editor.film.area;
        let t = at.map_or_else(|| self.place(), |x| plan.time(area, x));
        let (x, most, room) = (plan.x(area, t), self.most_zoom(), self.film_room(plan.end));
        let film = &mut self.editor.film;
        film.zoom = (film.zoom * by).clamp(1.0, most);
        let k = (area.w - PAD * 2.0).max(1.0) as f64 / room * film.zoom;
        film.left = t - (x - area.x - PAD) as f64 / k;
        self.scroll_film(0.0);
    }

    /// A long sound needs a larger zoom to show single words.
    fn most_zoom(&self) -> f64 {
        let end = self.tracks().filter(|_| self.tape()).map_or(0.0, |t| t.1);
        MOST_ZOOM.max(end * 300.0 / (self.editor.film.area.w as f64).max(100.0))
    }

    /// Sets how much of the video the timeline shows, from all of it (0) to the least (1).
    pub fn show_film(&mut self, part: f32) {
        let zoom = self.most_zoom().powf(part.clamp(0.0, 1.0) as f64);
        self.zoom_film(zoom / self.editor.film.zoom, None);
    }

    pub fn scroll_film(&mut self, by: f32) {
        let Some(plan) = self.film_plan() else { return };
        let room = self.film_room(plan.end);
        let film = &mut self.editor.film;
        let shown = (film.area.w - PAD * 2.0).max(1.0) as f64 / plan.k;
        film.left = (film.left + by as f64 / plan.k).clamp(0.0, (room - shown).max(0.0));
    }
}

/// Another effect at the same time of the clip.
fn other(list: &[Effect], kind: usize, old: Chosen) -> Chosen {
    if kind == 0 { Chosen::default() } else { Chosen { from: old.from, long: old.long, ..Chosen::of(list, kind) } }
}

/// The highest speed of a clip in percent. At least a tenth of a second stays.
fn fastest(seconds: f64) -> i32 {
    ((seconds * 1000.0) as i32).clamp(100, SPEEDS.1)
}

/// The part of the volume slider between no sound and -60 decibels.
const FLOOR: f32 = 0.15;

/// The marks of a slider with their names. The slider stops at each of them.
pub fn stops(dial: Dial) -> &'static [(f32, &'static str)] {
    match dial {
        Dial::Speed => &[(10.0, "0.1x"), (100.0, "1x"), (200.0, "2x"), (500.0, "5x"), (1000.0, "10x"), (3000.0, "30x")],
        Dial::Loud => &[(SILENT as f32 / 10.0, "-\u{221E}"), (-60.0, "-60"), (0.0, "0"), (20.0, "+20")],
        _ => &[],
    }
}

/// Where a speed or a volume is on its slider, from 0 to 1.
/// The speed is logarithmic, so the usual ones have the most room.
pub fn part_of(dial: Dial, value: f32) -> f32 {
    match dial {
        Dial::Speed => (value / SPEEDS.0 as f32).ln() / (SPEEDS.1 as f32 / SPEEDS.0 as f32).ln(),
        _ if value < -60.0 => 0.0,
        _ => FLOOR + (value + 60.0) / 80.0 * (1.0 - FLOOR),
    }
}

/// The speed at a place on its slider.
fn speed_at(part: f32) -> f32 {
    SPEEDS.0 as f32 * (SPEEDS.1 as f32 / SPEEDS.0 as f32).powf(part.clamp(0.0, 1.0))
}

/// A volume in words, from tenths of a decibel.
pub fn decibels(volume: i32) -> String {
    match volume {
        v if v < QUIET => "-\u{221E} dB".into(),
        v if v > 0 => format!("+{} dB", v as f32 / 10.0),
        v => format!("{} dB", v as f32 / 10.0),
    }
}

/// How high the line of a volume is in the timeline, from 0 to 1. Above the unchanged volume a third is left.
fn level(volume: i32) -> f32 {
    match volume {
        v if v < QUIET => 0.0,
        v if v < 0 => (v + 600) as f32 / 900.0,
        v => (2.0 + v as f32 / 200.0) / 3.0,
    }
}

/// The volume after the mouse pulled the line up by some pixels. The first ones count one decibel each,
/// and the next ones more, so that the lower end is in reach.
fn pulled(old: f32, up: f32) -> i32 {
    let far = up.abs();
    let by = (far.min(10.0) + (far - 10.0).max(0.0) * 2.5) * up.signum();
    match old.max(QUIET as f32) + by * 10.0 {
        v if v.abs() < 10.0 => 0,
        v if v < QUIET as f32 - 15.0 => SILENT,
        v => ((v / 5.0).round() as i32 * 5).clamp(QUIET, LOUDEST),
    }
}

/// Gives a clip the values that a tab of the options has for another one.
fn give(tape: bool, tab: usize, from: &Cut, to: &mut Cut) {
    let (a, b) = (from.touch, &mut to.touch);
    match tab {
        _ if tape => tape::give(tab, &a, b),
        0 => {
            (b.zoom, b.x, b.y, b.mirror, b.flip, b.bars) = (a.zoom, a.x, a.y, a.mirror, a.flip, a.bars);
            (b.light, b.contrast, b.vivid) = (a.light, a.contrast, a.vivid);
            to.turn = from.turn;
        }
        // Everything that a sound has in its tabs before the speed.
        1 => (0..3).for_each(|t| tape::give(t, &a, b)),
        2 => b.look = a.look,
        _ => b.speed = a.speed,
    }
}

/// The distance between two times of the ruler, so that their texts have room.
fn step_of(k: f64) -> f64 {
    [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0].into_iter().find(|s| s * k >= 62.0).unwrap_or(3600.0)
}

/// How many small pictures a file gets.
fn stills(seconds: f64) -> u32 {
    (seconds / 1.5).ceil().clamp(1.0, 40.0) as u32
}

/// The height of the small pictures in pixels.
pub const STILL: u32 = 96;

/// The height of the bar below the picture.
pub const PLAYER: f32 = editor::LOW;

/// The bar below the picture: the time, the button that plays, the sound and the zoom of the picture.
pub fn player(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    let tape = s.tape();
    let y = r.y + (r.h - 30.0) / 2.0;
    editor::low_bar(c, hits, r);
    let middle = r.x + r.w / 2.0;
    let from = times(c, s, hits, r.x + 10.0, middle - 26.0, y - 2.0);
    editor::summary(c, s, r.x + 14.0, y - 2.0, from - r.x - 14.0);
    let b = rect(middle - 20.0, y + 3.0, 40.0, editor::LOW_BUTTON);
    let hover = hits.add(b, Hit::Play);
    if hover {
        c.fill(b, small_radius(c), c.t.ink(0.10));
    }
    c.icon(if s.playing.is_some() { glyph::STOP } else { glyph::PLAY }, b, 15.0, c.t.ink(if hover { 1.0 } else { TEXT }));
    let mut right = r.x + r.w - 12.0;
    // The loudness is next to the button. A sound has no picture to enlarge.
    if !tape && right - middle - 34.0 > editor::ZOOM_FIT + 50.0 {
        editor::zoom_fit(c, s, hits, right, y - 2.0);
        right -= editor::ZOOM_FIT + 10.0;
    }
    let left = middle + 28.0;
    if right - left > panel::VOLUME {
        panel::volume(c, s, hits, left + panel::VOLUME, y + 1.0);
    } else {
        icon_button(c, hits, rect(left, y + 1.0, 30.0, 28.0), if s.volume() == 0 { glyph::MUTE } else { glyph::VOLUME }, 14.0, Hit::Mute);
    }
}

/// The moment and the length of a timeline, which end at `right`, left of the button that plays. Without room from `left` on,
/// only the moment. Returns where they start. The row is 34 high.
pub fn times(c: &mut Canvas, s: &State, hits: &mut Hits, left: f32, right: f32, y: f32) -> f32 {
    let now = panel::precise(s.place());
    let all = panel::precise(s.tracks().map_or(0.0, |t| t.1));
    let wide = panel::number_width(c, s, &now, Knob::Place, false).max(54.0);
    // The length of a picture in GIF Maker is a choice, so it is a field.
    let knob = Knob::Num(Num::StillLength);
    let fixed = !s.gif() || s.divides();
    let long = if fixed { c.measure(&all, Regular, 12.5) + 2.0 } else { panel::number_width(c, s, &all, knob, false) };
    let gap = if fixed { 18.0 } else { 14.0 };
    let mut x = right - wide - gap - long;
    let whole = x >= left;
    if !whole {
        x = (right - wide).max(left);
    }
    panel::number(c, hits, s, x + wide, y + 5.0, &now, Knob::Place, false);
    if whole {
        let at = x + wide;
        c.text("/", rect(at + 5.0, y, 8.0, 34.0), Regular, 12.5, Left, c.t.ink(DIM));
        if fixed {
            c.text(&all, rect(at + gap, y, long, 34.0), Regular, 12.5, Left, c.t.ink(DIM));
        } else {
            panel::number(c, hits, s, right, y + 5.0, &all, knob, false);
        }
    }
    x
}

const CLIP_TABS: &[&str] = &["Video", "Audio", "Effects", "Speed"];
const WHOLE_TABS: &[&str] = &["Picture", "Sound", "Transitions", "Info"];

/// The tabs of the options for the chosen clip or drawing or for the whole video, and which one is open.
pub fn tabs(s: &State) -> (&'static [&'static str], usize) {
    let e = &s.editor;
    match (e.target(), e.tool) {
        (Some(_), _) | (_, InkTool::Draw(_)) => (&["Style", "Time"], e.film.ink_tab),
        (None, InkTool::Select) if e.film.clip.is_some_and(|i| i < s.cuts().len()) => (if s.tape() { tape::CLIP_TABS } else { CLIP_TABS }, e.film.tab),
        // A chosen transition has all its options in one list.
        (None, InkTool::Select) if s.joint_now().is_some() => (&[], 0),
        (None, InkTool::Select) if s.tape() => (tape::WHOLE_TABS, e.film.whole_tab.min(2)),
        (None, InkTool::Select) => (WHOLE_TABS, e.film.whole_tab),
        _ => (&[], 0),
    }
}

/// The effect of the sound of a clip, or the one of its picture.
fn part_of_effect(c: &mut Cut, look: bool) -> &mut Chosen {
    if look { &mut c.touch.look } else { &mut c.touch.effect }
}

/// Leaves of both effects what they do between two seconds of the clip.
pub fn keep_effects(touch: &mut Touch, a: f64, b: f64) {
    let millis = |t: f64| (t * 1000.0).round() as i32;
    touch.effect = touch.effect.piece(millis(a), millis(b));
    touch.look = touch.look.piece(millis(a), millis(b));
}

/// What the options say about the time of an effect.
pub const PULL: &str = "Drag an effect to a clip. In the timeline, move its bar or pull its ends.";

/// The options of the open tab of a clip.
pub fn clip_page(s: &State) -> Page {
    if s.tape() {
        return tape::clip_page(s);
    }
    let touch = s.clip_now().and_then(|i| s.cuts().get(i).map(|c| c.touch)).unwrap_or_default();
    // It only tells that something in the section is not as it was.
    let changed = |list: &[i32]| if list.iter().any(|v| *v != 0) { "Changed".to_string() } else { String::new() };
    let slider = |name, dial| Row::Slider(name, dial);
    let mut page = Page { last: vec![Row::Acts], ..Default::default() };
    page.cards = match s.editor.film.tab {
        0 => {
            let mut rows = vec![slider("Size", Dial::Zoom)];
            // A picture that fills the frame exactly has no other place.
            if s.clip_moves() {
                rows.push(Row::Spot);
            }
            if s.clip_bars() {
                rows.push(Row::OwnColor("Own color for these bars"));
            }
            let colors = vec![slider("Brightness", Dial::Light), slider("Contrast", Dial::Contrast), slider("Color strength", Dial::Vivid)];
            // Turn and mirror are above the timeline.
            vec![Section::new(Group::Place, "Size and place", dial_text(s, Dial::Zoom), rows), Section::new(Group::ClipColors, "Colors", changed(&[touch.light, touch.contrast, touch.vivid]), colors)]
        }
        1 => {
            let mut cards = tape::loud(s);
            let tone = changed(&[touch.bass, touch.middle, touch.treble, touch.clean, touch.even]);
            let effect = if touch.effect.kind > 0 { EFFECTS[touch.effect.kind].name.into() } else { changed(&[touch.pitch]) };
            cards.push(Section::new(Group::ClipTone, "Tone", tone, tape::tone_rows()));
            cards.push(Section::new(Group::ClipVoice, "Sound effect", effect, tape::voice_rows(s)));
            cards
        }
        2 => {
            page.first = vec![Row::Effects(true)];
            let one = &LOOKS[s.effect_now(true).kind];
            if s.effect_now(true).kind > 0 {
                page.first.push(Row::Note(PULL));
            }
            let tunes: Vec<_> = one.tunes.iter().enumerate().map(|(i, t)| slider(t.name, Dial::Look(i))).collect();
            if tunes.is_empty() { vec![] } else { vec![Section::new(Group::Tune, one.name, String::new(), tunes)] }
        }
        _ => tape::speed(s),
    };
    page
}

/// The options of the whole video.
pub fn whole_page(s: &State) -> Page {
    if info_open(s) {
        let kind = if s.tape() { Kind::Audio } else { Kind::Video };
        let (facts, note) = facts(s);
        let chapters = merge::sections(s, kind).into_iter().filter(|p| p.0 == Group::File).flat_map(|p| p.2).map(Row::Merge);
        let rows = facts.into_iter().chain(chapters).collect();
        return Page { cards: vec![Section::new(Group::Facts, if s.tape() { "New sound" } else { "New video" }, String::new(), rows)], last: vec![Row::Note(note)], ..Default::default() };
    }
    if s.tape() {
        return tape::whole_page(s);
    }
    match s.editor.film.whole_tab {
        0 => Page { cards: editor::detail_sections(s, Kind::Video, &[Group::Picture, Group::Rate]), ..Default::default() },
        1 => {
            let mute = Row::Switch("Remove the sound", "The video is silent.", Flag::MergeMute);
            let level = Row::Switch("Same loudness", "All clips play equally loud.", Flag::MergeLevel);
            let rows = if s.settings.on(Flag::MergeMute) { vec![mute] } else { vec![level, mute, Row::Pauses] };
            Page { cards: vec![Section::new(Group::Whole, "Whole video", String::new(), rows)], ..Default::default() }
        }
        _ => {
            let about = if s.cuts().len() > 1 {
                "Drag one between two clips in the timeline, or click the plus between them."
            } else {
                "A transition goes between two clips. Split the video or add another one."
            };
            let fade = vec![Row::Number("Fade in and out", Num::MergeFade)];
            Page { first: vec![Row::Joins, Row::Note(about)], cards: vec![Section::new(Group::Fade, "Start and end", merge::shown(Num::MergeFade, s.settings.num(Num::MergeFade)), fade)], last: vec![] }
        }
    }
}

/// True if the open tab has the facts of the whole video or sound. It is the last one.
pub fn info_open(s: &State) -> bool {
    let (names, open) = tabs(s);
    names.get(open) == Some(&"Info")
}

/// The options of the chosen transition.
pub fn joint_page(s: &State) -> Page {
    let Some((_, join)) = s.joint_now() else { return Page::default() };
    let mut rows = vec![Row::Slider("Length", Dial::Cross)];
    if !s.tape() && join.ways().len() > 1 {
        rows.push(Row::Ways);
    }
    Page { first: vec![Row::Joins], cards: vec![Section::new(Group::Cross, "This transition", editor::dial_text(s, Dial::Cross), rows)], last: vec![Row::JoinActs] }
}

/// The types of transitions as cards. The mouse can drag one to the timeline. Returns the height.
pub fn joins(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    const GAP: f32 = 8.0;
    let columns = ((w + GAP) / 92.0).floor().clamp(3.0, 5.0) as usize;
    let wide = (w + GAP) / columns as f32 - GAP;
    let high = (wide * 0.58).round();
    let step = high + 26.0;
    let now = s.joint_now().map(|j| j.1.kind);
    let can = s.cuts().len() > 1 && s.running.is_none();
    let tape = s.tape();
    let names: Vec<&str> = if tape { BLENDS.iter().map(|b| b.0).collect() } else { JOINS.iter().map(|j| j.0).collect() };
    for (i, name) in names.iter().enumerate() {
        let r = rect(x + (i % columns) as f32 * (wide + GAP), y + (i / columns) as f32 * step, wide, high);
        let hover = can && hits.add(rect(r.x, r.y, r.w, high + 20.0), Hit::Slide(Knob::Join(i)));
        let on = now == Some(i);
        if tape { tape::blend_picture(c, i, r) } else { join_picture(c, i, r) }
        if on {
            c.stroke(r.inset(-1.5, -1.5), 5.0, c.t.accent.alpha(1.0));
            c.stroke(r.inset(-1.0, -1.0), 5.0, c.t.accent.alpha(1.0));
        } else if hover {
            c.stroke(r.inset(-0.5, -0.5), 4.0, c.t.ink(0.6));
        }
        if !can {
            c.fill(r, 4.0, editor::panel_color(c).alpha(0.6));
        }
        let ink = c.t.ink(if !can { 0.3 } else if on || hover { TEXT } else { DIM + 0.1 });
        c.text(name, rect(r.x - 3.0, r.y + high + 1.0, wide + 6.0, 20.0), Regular, 11.0, Center, ink);
    }
    names.len().div_ceil(columns) as f32 * step
}

/// A drawing of a transition halfway: the first clip is gray, and the next one has the accent color.
fn join_picture(c: &Canvas, kind: usize, r: Rect) {
    let (a, b) = (c.t.base.mix(c.t.ink, 0.3).alpha(1.0), c.t.accent.mix(c.t.base, 0.1).alpha(1.0));
    let part = |x: f32, y: f32, w: f32, h: f32| rect(r.x + x * r.w, r.y + y * r.h, w * r.w, h * r.h);
    let arrow = |x: f32, ink: Color| {
        let (x, y) = (r.x + x * r.w, r.y + r.h / 2.0);
        c.sketch(x, y, &[(8.0, 0.0), (-7.0, 0.0)], false, 1.5, ink);
        c.sketch(x, y, &[(-2.5, -4.5), (-7.0, 0.0), (-2.5, 4.5)], false, 1.5, ink);
    };
    // Stripes from one color to the other.
    let blend = |from: f32, to: f32| {
        for i in 0..12 {
            let k = (i as f32 + 0.5) / 12.0;
            let w = (to - from) / 12.0;
            c.fill(part(from + i as f32 * w, 0.0, w + 0.006, 1.0), 0.0, a.mix(b, k));
        }
    };
    c.clip(r);
    c.fill(r, 0.0, a);
    match JOINS[kind].0 {
        "Crossfade" => blend(0.0, 1.0),
        "Dissolve" => {
            let (n, m) = (14, 8);
            for i in 0..n * m {
                // The same spots each time, more of them at the right.
                let (x, y) = (i % n, i / n);
                if (x * 7 + y * 11 + x * y * 5) % n <= x {
                    c.fill(part(x as f32 / n as f32, y as f32 / m as f32, 1.0 / n as f32, 1.0 / m as f32), 0.0, b);
                }
            }
        }
        "Blur" => {
            for i in 0..7 {
                let from = [0.45, 0.2, 0.6, 0.1, 0.35, 0.15, 0.5][i];
                for k in 0..5 {
                    c.fill(part(from + k as f32 * 0.09, i as f32 / 7.0, 1.0, 1.0 / 7.0 + 0.01), 0.0, b.alpha(0.36));
                }
            }
        }
        name @ ("Black" | "White") => {
            let middle = if name == "Black" { BLACK } else { WHITE };
            c.fill(part(0.7, 0.0, 0.3, 1.0), 0.0, b);
            c.fill(part(0.2, 0.0, 0.6, 1.0), 0.0, middle.alpha(0.5));
            c.fill(part(0.3, 0.0, 0.4, 1.0), 0.0, middle);
        }
        "Zoom" => {
            for (i, k) in [0.12, 0.24, 0.36].into_iter().enumerate() {
                c.fill(part(k, k, 1.0 - 2.0 * k, 1.0 - 2.0 * k), 2.0, a.mix(b, [0.25, 0.55, 1.0][i]));
            }
        }
        "Slide" => {
            c.fill(part(0.5, 0.0, 0.5, 1.0), 0.0, b);
            arrow(0.25, c.t.base.alpha(0.9));
            arrow(0.75, c.t.base.alpha(0.9));
        }
        "Cover" => {
            for i in 1..=4 {
                c.fill(part(0.4 - i as f32 * 0.02, 0.0, 0.3, 1.0), 0.0, BLACK.alpha(0.12));
            }
            c.fill(part(0.4, 0.0, 0.6, 1.0), 0.0, b);
            arrow(0.7, c.t.base.alpha(0.9));
        }
        "Wipe" => {
            c.fill(part(0.5, 0.0, 0.5, 1.0), 0.0, b);
            c.fill(rect(r.x + r.w / 2.0 - 0.75, r.y, 1.5, r.h), 0.0, c.t.base.alpha(0.9));
        }
        "Soft wipe" => {
            c.fill(part(0.65, 0.0, 0.35, 1.0), 0.0, b);
            blend(0.35, 0.65);
        }
        "Squeeze" => {
            c.fill(r, 0.0, b);
            c.fill(part(0.34, 0.0, 0.32, 1.0), 0.0, a);
        }
        "Split" => {
            c.fill(part(0.3, 0.0, 0.4, 1.0), 0.0, b);
            let line = c.t.base.alpha(0.9);
            c.fill(rect(r.x + r.w * 0.3 - 0.75, r.y, 1.5, r.h), 0.0, line);
            c.fill(rect(r.x + r.w * 0.7 - 0.75, r.y, 1.5, r.h), 0.0, line);
        }
        "Circle" => c.circle(r.x + r.w / 2.0, r.y + r.h / 2.0, r.h * 0.34, b),
        "Clock" => {
            // The hand is at a quarter past.
            c.fill(part(0.5, 0.0, 0.5, 0.5), 0.0, b);
            let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            c.sketch(x, y, &[(0.0, -r.h / 2.0), (0.0, 0.0), (r.w / 2.0, 0.0)], false, 1.5, c.t.base.alpha(0.9));
        }
        _ => {
            for i in 0..24 {
                let (x, y) = (i % 6, i / 6);
                let k = [0.1, 0.5, 0.2, 0.8, 0.6, 1.0, 0.4, 0.0, 0.7, 0.3, 1.0, 0.7][(i * 5 + y) % 12];
                c.fill(part(x as f32 / 6.0, y as f32 / 4.0, 1.0 / 6.0 + 0.01, 0.26), 0.0, a.mix(b, k));
            }
        }
    }
    c.unclip();
}

/// The transition or the effect that the mouse drags.
pub fn dragged_card(c: &mut Canvas, s: &State) {
    let Some(card) = s.editor.film.card.filter(|c| c.moved) else { return };
    let r = rect(card.at.0 - 34.0, card.at.1 - 20.0, 68.0, 40.0);
    if let Some(look) = card.effect {
        if card.kind > 0 {
            tape::effect_tile(c, look, card.kind, r);
        }
        return;
    }
    if s.tape() { tape::blend_picture(c, card.kind, r) } else { join_picture(c, card.kind, r) }
    c.stroke(r, 3.0, c.t.ink(0.9));
}

/// The sign of a transition: two triangles that touch.
fn joint_sign(c: &Canvas, x: f32, y: f32, k: f32, width: f32, ink: Color) {
    c.sketch(x, y, &[(-8.0 * k, -5.0), (0.0, 0.0), (-8.0 * k, 5.0)], true, width, ink);
    c.sketch(x, y, &[(8.0 * k, -5.0), (0.0, 0.0), (8.0 * k, 5.0)], true, width, ink);
}

/// The light ground of a transition with slanted lines, so that the clips below it stay visible.
fn covered(c: &Canvas, r: Rect, view: Rect, strength: f32) {
    const STEP: f32 = 5.0;
    let (from, to) = (r.x.max(view.x), (r.x + r.w).min(view.x + view.w));
    if to <= from {
        return;
    }
    c.fill(r, 4.0, c.t.ink(strength * 0.8));
    c.clip(rect(from, r.y, to - from, r.h));
    // The lines hold on to the strip, so that they do not move when the timeline scrolls.
    let first = ((from - r.x - r.h) / STEP).floor() as i32;
    let last = ((to - r.x) / STEP).ceil() as i32;
    let segs = (first..=last).flat_map(|i| {
        let x = r.x + i as f32 * STEP;
        [ink::Seg::Move((x, r.y + r.h)), ink::Seg::Line((x + r.h, r.y))]
    });
    let part = ink::Part { segs: segs.collect(), paint: ink::Paint::Line(1.0, false), color: 0 };
    c.outline(&part, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], c.t.base.alpha(0.3));
    c.unclip();
}

/// What the options say about the new video while nothing is chosen, and what a click on a clip does.
fn facts(s: &State) -> (Vec<Row>, &'static str) {
    let mut rows = vec![Row::Fact(if s.tape() { "Sounds" } else { "Clips" }, s.cuts().len().to_string())];
    if let Some((_, end)) = s.tracks() {
        rows.push(Row::Fact("Length", panel::precise(end)));
    }
    if s.tape() {
        return (rows, "Click a sound to change its volume, its tone and its speed. Esc comes back here.");
    }
    if let Some(((w, h), fps)) = s.merged_frame() {
        rows.push(Row::Fact("Size", format!("{w} x {h}")));
        rows.push(Row::Fact("Frame rate", format!("{} fps", (fps * 100.0).round() / 100.0)));
    }
    (rows, "Click a clip to change its picture, its sound and its speed. Esc comes back here.")
}

/// Draws the timeline with its buttons.
pub fn timeline(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    hits.add(area, Hit::Modal);
    c.fill(area, 0.0, editor::panel_color(c));
    c.fill(rect(area.x, area.y, area.w, 1.0), 0.0, c.t.ink(0.13));
    head(c, s, hits, rect(area.x, area.y, area.w, HEAD));
    c.fill(rect(area.x, area.y + HEAD - 1.0, area.w, 1.0), 0.0, c.t.ink(0.07));
    let tape = s.tape();
    let side = if tape || s.gif() { 0.0 } else { SIDE };
    let body = rect(area.x + side, area.y + HEAD, area.w - side, area.h - HEAD);
    s.editor.film.area = body;
    if s.editor.film.haul.is_none() {
        s.scroll_film(0.0);
    }
    let Some(plan) = s.film_plan() else {
        let text = if s.gif() { "Reading the file..." } else if s.tape() { "Reading the sounds..." } else { "Reading the videos..." };
        return c.text(text, body, Regular, 12.5, Center, c.t.ink(FAINT));
    };
    if (s.playing.is_some() || s.gif() && s.studio.playing) && s.editor.film.zoom > 1.0 {
        // The timeline follows the video.
        let x = plan.x(body, s.place());
        if x > body.x + body.w - 30.0 || x < body.x {
            s.scroll_film(x - body.x - 60.0);
        }
    }
    // The sound of all clips.
    if let Some((_, r)) = plan.clips.first().filter(|_| side > 0.0) {
        let mute = s.settings.on(Flag::MergeMute);
        let b = rect(area.x + 10.0, r.y + r.h / 2.0 - 14.0, 28.0, 28.0);
        let hover = hits.add(b, Hit::Toggle(Flag::MergeMute));
        if hover {
            c.fill(b, small_radius(c), c.t.ink(0.10));
        }
        c.icon(if mute { glyph::MUTE } else { glyph::VOLUME }, b, 13.0, if mute { c.t.accent.alpha(1.0) } else { c.t.ink(if hover { TEXT } else { DIM }) });
    }
    let over = hits.add(body, Hit::Slide(Knob::Track));
    let (mx, my) = s.editor.mouse;
    let haul = s.editor.film.haul;
    let under = match haul {
        Some(h) => Some(h.grab),
        None if over => Some(s.film_grab(mx, my)),
        None => None,
    };
    c.clip(body);
    // The ruler, with four short lines between two times.
    let step = step_of(plan.k);
    let mut n = (plan.left / step * 5.0).floor().max(0.0) as i64;
    while n as f64 * step / 5.0 <= plan.end + 1e-6 {
        let t = n as f64 * step / 5.0;
        let x = plan.x(body, t);
        if x > body.x + body.w {
            break;
        }
        let long = n % 5 == 0;
        c.fill(rect(x, body.y + 4.0, 1.0, if long { 10.0 } else { 4.0 }), 0.0, c.t.ink(if long { 0.26 } else { 0.16 }));
        // The last text must not be cut in half.
        if long && x + 34.0 < body.x + body.w {
            let text = if step < 1.0 { panel::precise(t + 1e-6) } else { clock(t) };
            c.text(&text, rect(x + 5.0, body.y + 3.0, 60.0, 16.0), Regular, 10.5, Left, c.t.ink(FAINT));
        }
        n += 1;
    }
    // The drawings.
    let frame = c.t.ink(0.95);
    for b in &plan.bars {
        let (_, one) = &s.editor.inks[b.ink];
        let on = s.editor.target() == Some(b.ink);
        let hover = matches!(under, Some(Grab::Ink(i, _) | Grab::InkEdge(i, ..)) if i == b.ink);
        let paint = Color::rgb(one.color);
        let radius = (b.r.h / 4.0).min(5.0);
        let back = c.t.base.mix(paint, if hover || on { 0.62 } else { 0.48 }).alpha(1.0);
        c.fill(b.r, radius, back);
        if !on {
            c.stroke(b.r, radius, c.t.ink(0.2));
        }
        if b.r.h > 14.0 {
            let name = if one.text.trim().is_empty() || one.kind == ink::Kind::Step { editor::kind_name(one.kind).into() } else { one.text.replace('\n', " ") };
            // The name stays in view while the bar is longer than the timeline.
            let x = b.r.x.max(body.x) + 10.0;
            c.text(&name, rect(x, b.r.y, (b.r.x + b.r.w - x - 8.0).max(0.0), b.r.h), Regular, 11.0, Left, back.contrast());
        }
        if on {
            chosen(c, b.r, radius, frame);
        }
    }
    // The clips.
    let cuts = s.cuts();
    let slot = s.film_slot();
    let effect = s.effect_chosen();
    for (i, (track, r)) in plan.clips.iter().enumerate() {
        if r.x > body.x + body.w || r.x + r.w < body.x {
            continue;
        }
        if tape {
            tape::clip(c, s, &cuts, &plan.clips, i, body);
        } else {
            clip(c, s, &cuts[i], track, *r, body);
        }
        if let Some(y) = s.sound_line(&cuts[i], *r) {
            c.fill(rect(r.x + 1.0, y - 0.6, r.w - 2.0, 1.2), 0.0, c.t.ink(0.85));
        }
        if slot.is_some_and(|s| s.0 == i) {
            c.fill(*r, 6.0, c.t.base.alpha(0.6));
        }
        if s.editor.film.clip == Some(i) && effect.is_none() {
            chosen(c, *r, 6.0, frame);
        } else if matches!(under, Some(Grab::Clip(j) | Grab::Edge(j, _) | Grab::Loud(j)) if j == i) {
            c.stroke(*r, 6.0, c.t.ink(0.5));
        }
    }
    // The effects, above and below their clips.
    for b in &plan.effects {
        let one = if b.look { cuts[b.clip].touch.look } else { cuts[b.clip].touch.effect };
        let on = effect == Some((b.clip, b.look));
        let hover = matches!(under, Some(Grab::Effect(i, look, _) | Grab::EffectEdge(i, look, ..)) if (i, look) == (b.clip, b.look));
        let back = c.t.base.mix(c.t.accent, if hover || on { 0.78 } else { 0.6 }).alpha(1.0);
        c.fill(b.r, 4.0, back);
        let x = b.r.x.max(body.x) + 10.0;
        let room = (b.r.x + b.r.w).min(body.x + body.w) - x - 8.0;
        let name = if b.look { LOOKS[one.kind].name } else { EFFECTS[one.kind].name };
        let long = format!("{name}   {}", panel::precise(b.span.1 - b.span.0 + 1e-6));
        let text = if c.measure(&long, Medium, 10.5) <= room { &long[..] } else { name };
        if room > 12.0 {
            c.text(text, rect(x, b.r.y, room, b.r.h), Medium, 10.5, Left, back.contrast());
        }
        if on {
            chosen(c, b.r, 4.0, frame);
        }
    }
    // The place for the effect in the hand of the user.
    if let Some((i, from, to)) = s.effect_spot() {
        let r = plan.clips[i].1;
        let spot = rect(r.x + (from * plan.k) as f32, r.y, (((to - from) * plan.k) as f32 - 2.0).max(4.0), r.h);
        c.fill(spot, 5.0, c.t.accent.alpha(0.4));
        c.stroke(spot, 5.0, c.t.accent.alpha(1.0));
    }
    // The transitions. A light strip with lines covers the end of one clip and the start of the next one.
    let target = s.card_cut();
    for (i, join, r) in s.joints(&plan) {
        let clip = plan.clips[i].1;
        let on = s.editor.film.joint == Some(i) && join.is_some();
        let hover = matches!(under, Some(Grab::Joint(j) | Grab::JointEdge(j, _)) if j == i);
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if let Some(strip) = s.joint_strip(&plan, i, join) {
            if tape {
                tape::crossing(c, join, strip, body, hover || on);
            } else {
                covered(c, strip, body, if hover || on { 0.5 } else { 0.38 });
            }
            if on {
                chosen(c, strip, 4.0, frame);
            } else if !tape || hover {
                c.stroke(strip, 4.0, c.t.ink(if hover { 0.8 } else { 0.45 }));
            }
            if tape {
                continue;
            }
            let k = r.w / 24.0;
            // The dark lines behind the sign keep it visible on every picture.
            joint_sign(c, x, y, k, 4.0, c.t.base.alpha(0.75));
            joint_sign(c, x, y, k, 1.8, frame);
            continue;
        }
        // The plus shows up when the mouse comes near.
        let near = over && haul.is_none() && s.running.is_none() && (mx - x).abs() < 26.0 && my > clip.y && my < clip.y + clip.h;
        if near {
            c.circle(x, y, 11.0, c.t.base.alpha(0.85));
            c.circle(x, y, 10.0, if hover { c.t.accent.alpha(1.0) } else { frame });
            c.icon(glyph::ADD, rect(x - 9.0, y - 9.0, 18.0, 18.0), 9.0, if hover { c.t.accent.contrast() } else { frame.contrast() });
        }
    }
    // The cut that gets the transition in the hand of the user, also between very short clips.
    if let Some(i) = target
        && let Some((_, b)) = plan.clips.get(i + 1)
    {
        let accent = c.t.accent.alpha(1.0);
        let (x, y) = (b.x - 1.0, b.y + if tape { b.h / 2.0 } else { NAME + (CLIP - NAME - SOUND) / 2.0 });
        c.fill(rect(x - 1.5, b.y - 3.0, 3.0, b.h + 6.0), 1.5, accent);
        c.circle(x, y, 12.0, accent);
        c.icon(glyph::ADD, rect(x - 9.0, y - 9.0, 18.0, 18.0), 10.0, accent.contrast());
    }
    // The line of the volume under the mouse, with its value.
    if let Some(Grab::Loud(i)) = under
        && let Some((_, r)) = plan.clips.get(i)
        && let Some(y) = s.sound_line(&cuts[i], *r)
    {
        c.fill(rect(r.x + 1.0, y - 1.0, r.w - 2.0, 2.0), 0.0, c.t.ink(1.0));
        let text = decibels(cuts[i].touch.volume);
        let wide = c.measure(&text, Medium, 11.0) + 14.0;
        let b = rect((mx + 12.0).min(body.x + body.w - wide - 6.0), y - 27.0, wide, 20.0);
        c.fill(b, 5.0, c.t.base.alpha(0.92));
        c.stroke(b, 5.0, c.t.ink(0.25));
        c.text(&text, b, Medium, 11.0, Center, c.t.ink(TEXT));
    }
    if let Some((i, slot)) = slot {
        let accent = c.t.accent.alpha(1.0);
        let x = match plan.clips.get(slot) {
            Some(next) => next.1.x - 1.5,
            None => plan.clips.last().map_or(0.0, |l| l.1.x + l.1.w + 0.5),
        };
        let r = plan.clips[i].1;
        c.fill(rect(x - 1.5, r.y - 3.0, 3.0, r.h + 6.0), 1.5, accent);
        let wide = r.w.min(120.0);
        let ghost = rect(mx - wide / 2.0, r.y + 6.0, wide, r.h - 12.0);
        c.fill(ghost, 6.0, c.t.accent.alpha(0.5));
        c.text(&file_name(&cuts[i]), ghost.inset(8.0, 0.0), Medium, 11.0, Center, WHITE);
    }
    // The current place: a thin line with an open handle on the ruler.
    let x = plan.x(body, s.place());
    let ink = c.t.ink(TEXT);
    c.fill(rect(x - 0.5, body.y + 16.0, 1.0, body.h - 24.0), 0.0, ink);
    let handle = [(-5.0, 2.0), (5.0, 2.0), (5.0, 11.0), (0.0, 16.0), (-5.0, 11.0)];
    c.fill(rect(x - 5.0, body.y + 2.0, 10.0, 9.0), 1.0, editor::panel_color(c));
    c.sketch(x, body.y, &handle, true, 1.5, ink);
    c.unclip();
}

pub fn file_name(cut: &Cut) -> String {
    cut.file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// The frame around the chosen thing. The mouse can pull its thick ends.
fn chosen(c: &Canvas, r: Rect, radius: f32, ink: Color) {
    c.stroke(r.inset(0.5, 0.5), radius, ink);
    c.stroke(r.inset(1.2, 1.2), radius - 1.0, ink);
    if r.w < 16.0 || r.h < 8.0 {
        return;
    }
    let h = (r.h * 0.4).min(22.0);
    for x in [r.x, r.x + r.w - 6.0] {
        c.fill(rect(x, r.y + 1.0, 6.0, r.h - 2.0), radius.min(3.0), ink);
        c.fill(rect(x + 2.25, r.y + (r.h - h) / 2.0, 1.5, h), 0.7, ink.contrast().alpha(0.6));
    }
}

/// The name and the length of a clip, small pictures along it, and how loud it is.
fn clip(c: &mut Canvas, s: &mut State, cut: &Cut, track: &Track, r: Rect, view: Rect) {
    let facts = s.facts.get(&cut.file).map_or((0.0, 0.0), |f| (f.seconds, f.ratio));
    let (seconds, ratio) = (facts.0.max(0.1), if facts.1 > 0.0 { facts.1 } else { 1.7 });
    let paint = c.t.base.mix(c.t.accent, 0.34).alpha(1.0);
    c.fill(r, 6.0, paint);
    let gif = s.gif();
    let film = rect(r.x, r.y + NAME, r.w, r.h - NAME - if gif { 5.0 } else { SOUND });
    let count = stills(seconds);
    let wide = (film.h * ratio).max(8.0);
    let second = |x: f32| {
        let by = ((x - r.x) / r.w.max(1.0)) as f64 * (track.to - track.from);
        if cut.touch.back { track.to - by } else { track.from + by }
    };
    let mut x = r.x + ((view.x - r.x).max(0.0) / wide).floor() * wide;
    while x < (r.x + r.w).min(view.x + view.w) {
        let n = ((second(x + wide / 2.0).clamp(0.0, seconds) / seconds * count as f64) as u32).min(count - 1);
        let key = (cut.file.clone(), n);
        if !s.divides() {
            // A picture shows itself all along.
            if let Some(b) = s.thumbs.get(&cut.file).and_then(|t| t.1.as_ref()) {
                let left = x.max(view.x);
                let part = rect(left, film.y, (x + wide).min(r.x + r.w).min(view.x + view.w) - left, film.h);
                c.picture_part(b, rect(x, film.y, wide, film.h), film, part, 0.0);
            }
            x += wide;
            continue;
        }
        match s.stills.get(&key) {
            Some(Some(b)) => {
                let place = rect(x, film.y, wide, film.h);
                let left = x.max(view.x);
                let part = rect(left, film.y, (x + wide).min(r.x + r.w).min(view.x + view.w) - left, film.h);
                c.picture_part(b, place, film, part, 0.0);
            }
            Some(None) => {}
            None => s.wants.push(Want::Still(cut.file.clone(), n, ((n as f64 + 0.5) / count as f64 * seconds * 1000.0) as u32)),
        }
        x += wide;
    }
    let t = cut.touch;
    if gif {
        let way = ["", "Backwards", "Both ways"][s.settings.num(Num::GifMotion) as usize];
        return label(c, cut, &t, track.len, way, r, view);
    }
    // The loudness, with its fades.
    match s.tapes.get(&cut.file) {
        Some(all) if !all.is_empty() => {
            let volume = if s.settings.on(Flag::MergeMute) { 0.0 } else { t.gain() as f32 * level(0) };
            let (rise, fall) = (t.rise as f32 / 10.0, t.fall as f32 / 10.0);
            let low = r.y + r.h - 3.0;
            let mut x = r.x.max(view.x);
            while x < (r.x + r.w - 2.0).min(view.x + view.w) {
                let (a, b) = (second(x), second(x + 2.0));
                let loud = sound::loud_between(all, a.min(b), a.max(b))[0];
                let own = (x - r.x) / r.w.max(1.0) * track.len as f32;
                let part = |now: f32, long: f32| if long > 0.0 { (now / long).min(1.0) } else { 1.0 };
                let h = (loud * volume * part(own, rise) * part(track.len as f32 - own, fall)).min(1.0) * (SOUND - 6.0);
                c.fill(rect(x, low - h.max(1.0), 1.5, h.max(1.0)), 0.0, c.t.ink(0.45));
                x += 2.0;
            }
        }
        Some(_) => {}
        None => s.wants.push(Want::Tape(cut.file.clone())),
    }
    label(c, cut, &t, track.len, if t.back { "Backwards" } else { "" }, r, view);
}

/// Writes the name of a clip, its length and its changes above it.
pub fn label(c: &mut Canvas, cut: &Cut, t: &Touch, long: f64, way: &str, r: Rect, view: Rect) {
    let mut words = vec![file_name(cut), panel::precise(long + 1e-6)];
    if t.speed != 100 {
        words.push(format!("{}x", t.speed as f64 / 100.0));
    }
    if t.volume != 0 {
        words.push(if t.volume < QUIET { "Muted".into() } else { decibels(t.volume) });
    }
    if !way.is_empty() {
        words.push(way.into());
    }
    let left = r.x.max(view.x) + 9.0;
    let room = (r.x + r.w).min(view.x + view.w) - left - 9.0;
    // Without room for everything, the name stays.
    while words.len() > 1 && c.measure(&words.join("   "), Medium, 10.5) > room {
        words.pop();
    }
    if room > 16.0 {
        c.text(&words.join("   "), rect(left, r.y, room, NAME), Medium, 10.5, Left, c.t.ink(0.92));
    }
}

/// Draws the picture of an action into the middle of `r`.
pub fn action_icon(c: &mut Canvas, what: Do, r: Rect, ink: Color) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let line = |points: &[(f32, f32)]| c.sketch(x, y, points, false, 1.4, ink);
    let icon = match what {
        Do::Split | Do::CutLeft | Do::CutRight => {
            line(&[(0.0, -7.0), (0.0, 7.0)]);
            for (side, gone) in [(-1.0, what == Do::CutLeft), (1.0, what == Do::CutRight)] {
                if gone {
                    // Dots where the part goes away.
                    for (a, b) in [((3.2, -4.6), (4.4, -4.6)), ((7.0, -4.6), (7.0, -3.4)), ((7.0, -0.8), (7.0, 0.8)), ((7.0, 3.4), (7.0, 4.6)), ((3.2, 4.6), (4.4, 4.6))] {
                        line(&[(side * a.0, a.1), (side * b.0, b.1)]);
                    }
                } else {
                    line(&[(side * 3.0, -4.6), (side * 7.0, -4.6), (side * 7.0, 4.6), (side * 3.0, 4.6)]);
                }
            }
            return;
        }
        Do::Double => {
            // A clip with a plus next to it.
            c.sketch(x, y, &[(-7.0, -5.0), (-1.0, -5.0), (-1.0, 5.0), (-7.0, 5.0)], true, 1.4, ink);
            line(&[(2.0, 0.0), (8.0, 0.0)]);
            return line(&[(5.0, -3.0), (5.0, 3.0)]);
        }
        Do::Mirror => {
            line(&[(0.0, -7.0), (0.0, -4.2)]);
            line(&[(0.0, -1.4), (0.0, 1.4)]);
            line(&[(0.0, 4.2), (0.0, 7.0)]);
            c.sketch(x, y, &[(-2.8, -4.5), (-2.8, 4.5), (-7.5, 4.5)], true, 1.4, ink);
            return c.sketch(x, y, &[(2.8, -4.5), (2.8, 4.5), (7.5, 4.5)], true, 1.4, ink);
        }
        Do::Flip => {
            line(&[(-7.0, 0.0), (-4.2, 0.0)]);
            line(&[(-1.4, 0.0), (1.4, 0.0)]);
            line(&[(4.2, 0.0), (7.0, 0.0)]);
            c.sketch(x, y, &[(-4.5, -2.8), (4.5, -2.8), (4.5, -7.5)], true, 1.4, ink);
            return c.sketch(x, y, &[(-4.5, 2.8), (4.5, 2.8), (4.5, 7.5)], true, 1.4, ink);
        }
        Do::Snap => {
            // A magnet.
            line(&[(-5.5, -6.0), (-5.5, 0.5), (-4.0, 4.0), (0.0, 5.8), (4.0, 4.0), (5.5, 0.5), (5.5, -6.0), (2.0, -6.0), (2.0, 0.3), (0.0, 2.2), (-2.0, 0.3), (-2.0, -6.0), (-5.5, -6.0)]);
            line(&[(-5.5, -2.8), (-2.0, -2.8)]);
            return line(&[(2.0, -2.8), (5.5, -2.8)]);
        }
        Do::WholeFilm => {
            line(&[(-7.5, -5.0), (-7.5, 5.0)]);
            line(&[(7.5, -5.0), (7.5, 5.0)]);
            line(&[(-4.8, 0.0), (4.8, 0.0)]);
            line(&[(-2.4, -2.6), (-5.0, 0.0), (-2.4, 2.6)]);
            return line(&[(2.4, -2.6), (5.0, 0.0), (2.4, 2.6)]);
        }
        Do::Both => {
            // Bars that get higher to both sides, and an arrow with two ends.
            for (x, h) in [(-6.0, 6.0), (-2.0, 3.4), (2.0, 3.4), (6.0, 6.0)] {
                line(&[(x, -h), (x, h * 0.35)]);
            }
            line(&[(-6.5, 5.5), (6.5, 5.5)]);
            line(&[(-3.8, 3.0), (-6.5, 5.5), (-3.8, 8.0)]);
            return line(&[(3.8, 3.0), (6.5, 5.5), (3.8, 8.0)]);
        }
        Do::Back => {
            // Bars that get higher, and an arrow to the left.
            for (i, h) in [6.0, 4.6, 3.2, 1.8].into_iter().enumerate() {
                line(&[(-6.0 + i as f32 * 4.0, -h), (-6.0 + i as f32 * 4.0, h * 0.35)]);
            }
            line(&[(7.0, 5.5), (-6.5, 5.5)]);
            return line(&[(-3.8, 3.0), (-6.5, 5.5), (-3.8, 8.0)]);
        }
        Do::Pauses => {
            // Two sounds that move together over a gap.
            for (x, h) in [(-7.5, 3.0), (-5.0, 5.5), (5.0, 5.5), (7.5, 3.0)] {
                line(&[(x, -h), (x, h)]);
            }
            line(&[(-2.4, -2.2), (-0.4, 0.0), (-2.4, 2.2)]);
            return line(&[(2.6, -2.2), (0.6, 0.0), (2.6, 2.2)]);
        }
        Do::AllJoins => return joint_sign(c, x, y, 0.9, 1.4, ink),
        Do::TurnClip | Do::TurnPage => '\u{E7AD}',
        Do::Cut => '\u{E8C6}',
        Do::Copy => '\u{E8C8}',
        Do::Paste => '\u{E77F}',
        _ => '\u{E74D}',
    };
    c.icon(icon, r, 13.0, ink);
}

/// The tools of the timeline. The left ones change the clips, and the right ones change the view.
fn head(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    let y = r.y + 3.0;
    let small = r.w < 560.0;
    let w = if small { 28.0 } else { 33.0 };
    let idle = s.running.is_none();
    let split = s.can_split();
    let clip = idle && s.editor.target().is_none() && s.clip_now().is_some();
    let mirror = s.clip_now().and_then(|i| s.cuts().get(i).map(|c| (c.touch.mirror, c.touch.flip))).unwrap_or_default();
    let mut x = r.x + 9.0;
    let line = |c: &Canvas, x: &mut f32| {
        c.fill(rect(*x + 5.0, y + 7.0, 1.0, 16.0), 0.0, c.t.ink(0.14));
        *x += 11.0;
    };
    let button = |c: &mut Canvas, hits: &mut Hits, x: f32, what: Do, icon: Option<char>, can: bool, on: bool| {
        let b = rect(x, y, w - 1.0, 30.0);
        // The name also shows while the button has nothing to do.
        let hover = hits.add(b, Hit::Do(what)) && can;
        if hover {
            c.fill(b, small_radius(c), c.t.ink(0.10));
        }
        let ink = if !can { c.t.ink(0.25) } else if on { c.t.accent.mix(c.t.ink, 0.12).alpha(1.0) } else { c.t.ink(if hover { TEXT } else { DIM + 0.14 }) };
        match icon {
            Some(icon) => c.icon(icon, b, 13.5, ink),
            None => action_icon(c, what, b, ink),
        }
    };
    for (what, icon, can) in s.steps() {
        button(c, hits, x, what, Some(icon), can && idle, false);
        x += w;
    }
    line(c, &mut x);
    for (what, can) in [(Do::Split, split), (Do::CutLeft, split), (Do::CutRight, split), (Do::Delete, s.can_delete())] {
        button(c, hits, x, what, None, can, false);
        x += w;
    }
    line(c, &mut x);
    let back = clip && s.clip_now().and_then(|i| s.cuts().get(i).map(|c| c.touch.back)).unwrap_or_default();
    let tools = if s.gif() {
        let (parts, way) = (idle && s.divides(), s.settings.num(Num::GifMotion));
        vec![(Do::Double, parts || idle && s.editor.target().is_some(), false), (Do::TurnPage, idle, false), (Do::Mirror, idle, false), (Do::Flip, idle, false), (if way == 2 { Do::Both } else { Do::Back }, parts, way > 0)]
    } else if s.tape() {
        vec![(Do::Double, idle, false), (Do::Back, clip && s.can_reverse(), back), (Do::Pauses, idle && s.tapes_ready(), false)]
    } else {
        vec![(Do::Double, idle, false), (Do::TurnClip, clip, false), (Do::Mirror, clip, clip && mirror.0), (Do::Flip, clip, clip && mirror.1), (Do::Back, clip && s.can_reverse(), back)]
    };
    for (what, can, on) in tools {
        if r.x + r.w - x < w * 3.0 {
            break;
        }
        button(c, hits, x, what, None, can, on);
        x += w;
    }
    if !s.editor.film.note.is_empty() {
        let room = r.x + r.w - 9.0 - x - w * 4.0 - 120.0;
        if room > 60.0 {
            c.text(&s.editor.film.note, rect(x + 8.0, y, room, 30.0), Regular, 12.0, Left, c.t.ink(DIM + 0.1));
        }
    }
    let mut right = r.x + r.w - 9.0;
    // In a narrow window the mouse wheel changes the zoom.
    let long = if right - x > w * 4.0 + 110.0 { 96.0 } else { 0.0 };
    if right - x > w * 4.0 + 10.0 {
        right -= w;
        button(c, hits, right, Do::Longer(true), Some(glyph::ADD), true, false);
        if long > 0.0 {
            let part = (s.editor.film.zoom.ln() / s.most_zoom().ln()) as f32;
            panel::slider(c, hits, s, rect(right - long + 8.0, y + 13.0, long - 16.0, 4.0), &[part], 0, Knob::TrackZoom);
            right -= long;
        }
        right -= w;
        button(c, hits, right, Do::Longer(false), Some(glyph::LESS), true, false);
    }
    if right - x > w * 2.0 {
        right -= w;
        button(c, hits, right, Do::WholeFilm, None, s.editor.film.zoom > 1.0, false);
        right -= w;
        button(c, hits, right, Do::Snap, None, true, s.settings.on(Flag::EditorSnap));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::VIDEO_TEST;
    use crate::engine::preview::Facts;
    use crate::settings::{Settings, Tool};

    /// a.mp4 with 8 seconds and b.mp4 with 6 seconds. A second is 10 pixels wide.
    fn open() -> State {
        VIDEO_TEST.set(true);
        let mut s = State::new(Settings::default());
        s.tool = Tool::Video;
        s.set_files(vec!["a.mp4".into(), "b.mp4".into()]);
        for (file, seconds) in [("a.mp4", 8.0), ("b.mp4", 6.0)] {
            s.facts.insert(file.into(), Facts { seconds, ratio: 1.5, ..Default::default() });
        }
        s.editor.film.area = rect(0.0, 0.0, 140.0 + PAD * 2.0, 200.0);
        s
    }

    fn names(s: &State) -> String {
        s.cuts().iter().map(|c| c.file.to_string_lossy()[..1].to_string()).collect()
    }

    fn starts(s: &State) -> Vec<f64> {
        s.tracks().unwrap().0.iter().map(|t| (t.start * 100.0).round() / 100.0).collect()
    }

    fn draw(s: &mut State, at: f64) {
        s.seek(at);
        let mut ink = Ink::default();
        let file = s.time_ink(&mut ink).unwrap();
        s.editor.inks.push((file, ink));
    }

    /// GIF Maker with a film of 10 seconds.
    fn gif() -> State {
        let mut s = State::new(Settings::default());
        s.set_tool(Tool::Gif);
        s.set_files(vec!["a.mp4".into()]);
        s.facts.insert("a.mp4".into(), Facts { seconds: 10.0, ratio: 1.5, ..Default::default() });
        s.studio.play(false);
        s.editor.film.area = rect(0.0, 0.0, 1032.0, 200.0);
        s
    }

    #[test]
    fn a_gif_has_parts() {
        let mut s = gif();
        s.seek(4.0);
        assert!((s.place() - 4.0).abs() < 0.01 && s.can_split());
        s.act_film(Do::Split);
        s.seek(6.0);
        s.act_film(Do::CutRight);
        assert_eq!(s.gif_parts(), [(0.0, 4.0), (4.0, 6.0)]);
        s.move_clip(1, 0);
        assert_eq!(s.gif_parts(), [(4.0, 6.0), (0.0, 4.0)]);
        s.copy_clip();
        assert_eq!((s.gif_parts().len(), s.studio_order().parts.len()), (3, 3));
        s.drop_clip();
        s.undo_ink(false);
        s.undo_ink(false);
        s.undo_ink(false);
        assert_eq!(s.gif_parts(), [(0.0, 4.0), (4.0, 6.0)]);
        // Video Editor has its own clips, and these come back.
        s.set_tool(Tool::Video);
        assert_eq!(s.cuts().len(), 1);
        s.set_tool(Tool::Gif);
        assert_eq!(s.gif_parts().len(), 2);
        assert_eq!(s.photo_edits()[0].1.parts.len(), 2);
    }

    #[test]
    fn a_gif_plays_both_ways() {
        let mut s = gif();
        s.seek(3.0);
        for way in [1, 2, 0] {
            s.act_film(Do::Back);
            assert_eq!(s.settings.num(Num::GifMotion), way);
            assert!((s.place() - 3.0).abs() < 0.02, "{way} {}", s.place());
        }
        s.act_film(Do::Back);
        // The line starts at the right end.
        assert!(s.gif_second(0.0) == 10.0 && s.gif_second(1.0) == 0.0);
        s.undo_ink(false);
        assert_eq!(s.settings.num(Num::GifMotion), 0);
        s.settings.set_num(Num::GifMotion, 2);
        assert!((s.gif_second(0.5) - 10.0).abs() < 0.1 && s.gif_second(1.0) == 0.0);
    }

    #[test]
    fn drawings_in_a_gif_have_a_time() {
        let mut s = gif();
        s.seek(2.0);
        let mut one = Ink { points: vec![(0.0, 0.0)], ..Default::default() };
        let file = s.time_ink(&mut one).unwrap();
        assert!(one.always);
        s.editor.inks.push((file, one));
        s.editor.picked = Some(0);
        s.act_film(Do::Always(false));
        let span = |s: &State| s.spans(&"a.mp4".into(), &s.editor.inks[0].1).iter().map(|x| (x.0.round(), x.1.round())).collect::<Vec<_>>();
        assert_eq!(span(&s), [(2.0, 7.0)]);
        s.settings.set_num(Num::GifSpeed, 4);
        assert_eq!(s.tracks().unwrap().1, 5.0);
        println!("{:?}", s.spans(&"a.mp4".into(), &s.editor.inks[0].1));
        // At twice the speed, the same moment comes after one second.
        assert_eq!(span(&s), [(1.0, 5.0)]);
    }

    #[test]
    fn the_end_of_a_picture_sets_the_length() {
        let mut s = gif();
        s.set_files(vec!["a.png".into(), "b.png".into()]);
        assert_eq!((s.tracks().unwrap().1, s.can_split(), s.can_delete()), (3.0, false, false));
        let r = s.film_plan().unwrap().clips[0].1;
        s.press_film(r.x + r.w - 2.0, r.y + 30.0);
        s.drag_film(r.x + r.w - 2.0 + r.w / 3.0, r.y + 30.0);
        s.release_film();
        assert_eq!(s.settings.num(Num::StillLength), 40);
        // It is the same for the other picture, and there it is no step to undo.
        s.select(1);
        assert_eq!((s.settings.num(Num::StillLength), s.photo_steps(false)), (40, false));
        s.select(0);
        s.undo_ink(false);
        assert_eq!(s.settings.num(Num::StillLength), 30);
    }

    #[test]
    fn splits_moves_and_undoes() {
        let mut s = open();
        assert!(s.film() && !s.edited());
        s.seek(3.0);
        s.act_film(Do::Split);
        assert_eq!((names(&s), starts(&s)), ("aab".into(), vec![0.0, 3.0, 8.0]));
        // A second split at the same place would make an empty clip.
        assert!(!s.can_split());
        s.move_clip(2, 0);
        assert_eq!((names(&s), starts(&s)), ("baa".into(), vec![0.0, 6.0, 9.0]));
        assert_eq!(s.files, [PathBuf::from("b.mp4"), "a.mp4".into()]);
        s.move_clip(0, 2);
        assert_eq!(names(&s), "aba");
        for expected in ["baa", "aab", "ab"] {
            s.undo_ink(false);
            assert_eq!(names(&s), expected);
        }
        s.undo_ink(true);
        assert_eq!(names(&s), "aab");
    }

    #[test]
    fn the_whole_video_has_its_own_tabs() {
        let mut s = open();
        s.act_film(Do::Tab(2));
        assert_eq!((tabs(&s), whole_page(&s).cards.len()), ((WHOLE_TABS, 2), 1));
        assert!(!info_open(&s));
        s.act_film(Do::Tab(3));
        assert!(info_open(&s));
        s.act_film(Do::Tab(2));
        // A clip keeps its own open tab.
        s.editor.film.clip = Some(0);
        s.act_film(Do::Tab(1));
        assert_eq!(tabs(&s), (CLIP_TABS, 1));
        s.editor.film.clip = None;
        assert_eq!(tabs(&s), (WHOLE_TABS, 2));
    }

    #[test]
    fn deletes_one_side() {
        let mut s = open();
        draw(&mut s, 2.0);
        s.seek(3.0);
        s.act_ink(Do::CutLeft);
        assert_eq!((names(&s), starts(&s)), ("ab".into(), vec![0.0, 5.0]));
        // The drawing showed from 2 to 7, so it has four seconds left.
        assert_eq!((s.film_inks()[0].from, s.film_inks()[0].long), (0.0, 4.0));
        s.undo_ink(false);
        s.seek(3.0);
        s.act_ink(Do::CutRight);
        assert_eq!((starts(&s), s.film_items()[0].part.as_str()), (vec![0.0, 3.0], "0.000-3.000"));
        s.undo_ink(false);
        assert!(s.film_items()[0].part.is_empty());
    }

    #[test]
    fn copies_and_pastes() {
        let mut s = open();
        s.editor.film.clip = Some(0);
        s.act_ink(Do::Copy);
        s.seek(13.0);
        s.act_ink(Do::Paste);
        assert_eq!((names(&s), s.editor.film.clip), ("aba".into(), Some(2)));
        // Cut takes the file off the list, and paste brings it back.
        s.editor.film.clip = Some(1);
        s.act_ink(Do::Cut);
        assert_eq!((names(&s), s.files.len()), ("aa".into(), 1));
        s.editor.spot = Some(0.0);
        s.act_ink(Do::Paste);
        assert_eq!((names(&s), s.files.len()), ("baa".into(), 2));
    }

    #[test]
    fn a_chosen_drawing_goes_before_the_clip() {
        let mut s = open();
        draw(&mut s, 1.0);
        s.editor.picked = Some(0);
        s.seek(3.0);
        s.act_ink(Do::Split);
        assert_eq!(names(&s), "ab");
        assert_eq!(s.film_inks().iter().map(|i| (i.from, i.long)).collect::<Vec<_>>(), [(1.0, 2.0), (3.0, 3.0)]);
        s.act_ink(Do::Copy);
        s.act_ink(Do::Delete);
        assert_eq!((s.editor.inks.len(), names(&s)), (1, "ab".into()));
        s.seek(9.0);
        s.act_ink(Do::Paste);
        assert_eq!((s.editor.inks[1].0.to_str(), s.film_inks()[1].from), (Some("b.mp4"), 9.0));
        // Where the place is not inside the drawing, nothing happens to the clip either.
        s.seek(2.0);
        s.act_ink(Do::CutLeft);
        assert_eq!(starts(&s), [0.0, 8.0]);
    }

    #[test]
    fn the_right_click_menu() {
        let mut s = open();
        s.seek(3.0);
        let y = RULER + LANE + 20.0;
        let can = |s: &State, what: Do| s.track_rows().into_iter().flatten().find(|r| r.0 == what).map(|r| r.3);
        assert!(s.right_film(PAD + 40.0, y));
        assert_eq!((s.editor.film.clip, can(&s, Do::Split), can(&s, Do::Paste)), (Some(0), Some(true), Some(false)));
        // The line is not on this clip.
        s.right_film(PAD + 110.0, y);
        assert_eq!((s.editor.film.clip, can(&s, Do::Split), can(&s, Do::Cut)), (Some(1), Some(false), Some(true)));
        s.right_film(PAD + 40.0, 5.0);
        assert_eq!((s.track_rows().len(), s.place()), (1, 3.0));
    }

    #[test]
    fn a_file_without_clips_comes_back() {
        let mut s = open();
        s.editor.film.clip = Some(1);
        s.drop_clip();
        assert_eq!((names(&s), s.files.len()), ("a".into(), 1));
        assert!(!s.can_drop_clip());
        s.undo_ink(false);
        assert_eq!((names(&s), s.files.len()), ("ab".into(), 2));
    }

    #[test]
    fn a_split_keeps_the_transition_at_its_end() {
        let mut s = open();
        s.set_join(0, Join::read("slide:2:up"));
        // The clips keep their length, and the transition is over the cut between them.
        assert_eq!((starts(&s), s.tracks().unwrap().1, s.joint_span(0)), (vec![0.0, 8.0], 14.0, Some((7.0, 9.0))));
        s.seek(3.0);
        s.act_film(Do::Split);
        let joins = |s: &State| s.cuts().iter().map(|c| c.join.map_or("-", |j| j.filter())).collect::<Vec<_>>();
        assert_eq!((joins(&s), starts(&s)), (vec!["-", "slideup", "-"], vec![0.0, 3.0, 8.0]));
        // The last clip has none, and an undo brings it back.
        s.editor.film.clip = Some(2);
        s.act_ink(Do::Delete);
        assert_eq!(joins(&s), ["-", "-"]);
        s.undo_ink(false);
        assert_eq!(joins(&s), ["-", "slideup", "-"]);
        // Two parts of the same video can have one too.
        s.put_join(0, 0);
        s.act_film(Do::AllJoins);
        assert_eq!((joins(&s), s.film_items()[2].join), (vec!["fade", "fade", "-"], None));
        s.act_ink(Do::Delete);
        assert_eq!((joins(&s), s.editor.film.joint), (vec!["-", "fade", "-"], None));
    }

    #[test]
    fn the_plus_and_the_cards_add_transitions() {
        let mut s = open();
        let y = RULER + LANE + 4.0 + NAME + (CLIP - NAME - SOUND) / 2.0;
        let cut = PAD + 80.0;
        assert_eq!((s.film_grab(cut, y), s.film_grab(cut - 4.0, y + 20.0)), (Grab::Joint(0), Grab::Edge(0, true)));
        // A drag from the plus trims the clip.
        s.press_film(cut - 4.0, y);
        s.drag_film(cut - 24.0, y);
        s.release_film();
        assert_eq!((starts(&s), s.cuts()[0].join), (vec![0.0, 6.0], None));
        s.undo_ink(false);
        s.press_film(cut, y);
        s.release_film();
        assert_eq!((s.joint_now(), s.place(), tabs(&s).0.len()), (Some((0, Join::default())), 8.0, 0));
        // A click on a card changes the chosen one, and its length stays.
        s.set_film_dial(Dial::Cross, 2.0);
        s.press_card(6, 300.0, 300.0);
        s.drop_card();
        s.act_film(Do::Way(2));
        assert_eq!(s.joint_now().map(|j| (j.1.filter(), j.1.tenths)), Some(("slideup", 20)));
        assert_eq!((s.joint_most(0), s.film_dial_part(Dial::Cross).map(|p| (p * 100.0).round())), (50, Some(39.0)));
        assert_eq!(s.joint_start(), Some(6.0));
        s.act_film(Do::DropJoin);
        assert_eq!((s.cuts()[0].join, s.joint_now()), (None, None));
        // Next to the timeline a card does nothing.
        for (to, kind) in [((90.0, 400.0), None), ((20.0, y), Some(3))] {
            s.press_card(3, 300.0, 300.0);
            s.drag_card(to.0, to.1);
            s.drop_card();
            assert_eq!(s.joint_now().map(|j| j.1.kind), kind);
        }
        // The transition is over the end of the first clip and the start of the next one. Its ends change its length.
        assert_eq!((s.film_grab(cut, y), s.film_grab(cut - 9.5, y), s.film_grab(cut - 5.0, y + 25.0)), (Grab::Joint(0), Grab::Joint(0), Grab::Edge(0, true)));
        s.set_film_dial(Dial::Cross, 4.0);
        assert_eq!((s.film_grab(cut + 18.0, y), s.film_grab(cut - 12.0, y)), (Grab::JointEdge(0, true), Grab::Joint(0)));
        s.press_film(cut + 18.0, y);
        s.drag_film(cut + 13.0, y);
        s.release_film();
        assert_eq!(s.joint_now().map(|j| j.1.tenths), Some(30));
        s.undo_ink(false);
        assert_eq!(s.cuts()[0].join.map(|j| j.tenths), Some(40));
        // The line snaps to the cut and to both ends of the transition.
        for (x, at) in [(cut - 23.0, 6.0), (cut + 2.0, 8.0), (cut + 17.0, 10.0), (cut + 30.0, 11.0)] {
            s.press_film(PAD, 5.0);
            s.drag_film(x, 5.0);
            s.release_film();
            assert_eq!(s.place(), at);
        }
    }

    #[test]
    fn drawings_follow_their_clip() {
        let mut s = open();
        draw(&mut s, 9.0);
        assert_eq!((s.editor.inks[0].0.to_str(), s.film_inks()[0].from), (Some("b.mp4"), 9.0));
        s.move_clip(1, 0);
        assert_eq!(s.film_inks()[0].from, 1.0);
        s.editor.film.clip = Some(0);
        assert!(s.set_film_dial(Dial::Speed, 200.0));
        assert_eq!((s.film_inks()[0].from, s.film_inks()[0].long), (0.5, 5.0));
        // A copy of the clip shows the drawing again.
        s.act_ink(Do::Double);
        assert_eq!(s.film_inks().iter().map(|i| i.from).collect::<Vec<_>>(), [0.5, 3.5]);
        s.editor.inks[0].1.always = true;
        assert_eq!(s.film_inks().iter().map(|i| (i.from, i.long)).collect::<Vec<_>>(), [(0.0, 14.0)]);
    }

    #[test]
    fn a_clip_plays_backwards() {
        let mut s = open();
        s.editor.film.clip = Some(1);
        s.act_film(Do::Back);
        // The second clip starts with its last second, 6.
        draw(&mut s, 9.0);
        assert_eq!((s.editor.inks[0].1.from, s.film_inks()[0].from), (5.0, 9.0));
        s.seek(10.0);
        s.act_film(Do::Split);
        assert_eq!(s.cuts().iter().map(|c| (c.from, c.to)).collect::<Vec<_>>(), [(0.0, f64::INFINITY), (4.0, f64::INFINITY), (0.0, 4.0)]);
        assert_eq!(s.film_inks().len(), 1);
        // A drawing at the start stays when the start goes away.
        s.editor.film.clip = Some(1);
        s.seek(9.5);
        s.act_film(Do::CutLeft);
        assert_eq!((s.cuts()[1].to, s.film_inks()[0].from), (4.5, 8.0));
        // The options of the sound are in one tab with its effects.
        s.set_film_dial(Dial::Bass, 5.0);
        s.act_film(Do::Effect(4));
        s.act_film(Do::Look(6));
        s.set_film_dial(Dial::Look(1), 80.0);
        s.act_film(Do::Tab(1));
        s.act_film(Do::PlainClip);
        let touch = s.cuts()[1].touch;
        assert_eq!((touch.bass, touch.effect.kind, touch.look.kind, touch.look.tune[1], touch.back), (0, 0, 6, 80, true));
    }

    #[test]
    fn a_video_loses_its_pauses() {
        let mut s = open();
        let loud = |i: usize| if (400..800).contains(&i) { [0.0; 2] } else { [0.5, 0.3] };
        s.tapes.insert("a.mp4".into(), std::sync::Arc::new((0..1600).map(loud).collect()));
        assert!(!s.tapes_ready());
        // The other file has no sound.
        s.tapes.insert("b.mp4".into(), Default::default());
        s.act_film(Do::Pauses);
        assert_eq!((s.cuts().len(), s.cuts()[0].join), (3, None));
        assert!(s.editor.film.note.starts_with("1 pause removed"));
    }

    #[test]
    fn the_mouse_pulls_the_volume() {
        let mut s = open();
        let clip = rect(0.0, RULER + LANE + 4.0, 0.0, CLIP);
        assert_eq!(s.sound_line(&s.cuts()[0], clip), None);
        s.tapes.insert("a.mp4".into(), std::sync::Arc::new(vec![[0.5, 0.3]; 1600]));
        let y = s.sound_line(&s.cuts()[0], clip).unwrap();
        assert_eq!((s.film_grab(PAD + 40.0, y), s.film_grab(PAD + 40.0, y - 12.0)), (Grab::Loud(0), Grab::Clip(0)));
        let pull = |s: &mut State, y: f32, by: f32| {
            s.press_film(PAD + 40.0, y);
            s.drag_film(PAD + 40.0, y - by);
            s.release_film();
            s.cuts()[0].touch.volume
        };
        assert_eq!(pull(&mut s, y, 6.0), 60);
        assert!(s.sound_line(&s.cuts()[0], clip).unwrap() < y);
        s.undo_ink(false);
        assert_eq!((pull(&mut s, y, 0.0), s.edited()), (0, false));
        assert_eq!(pull(&mut s, y, -40.0), SILENT);
        let y = s.sound_line(&s.cuts()[0], clip).unwrap();
        assert_eq!(pull(&mut s, y, 4.0), -560);
        let y = s.sound_line(&s.cuts()[0], clip).unwrap();
        assert_eq!(pull(&mut s, y, 90.0), LOUDEST);
    }

    #[test]
    fn a_mirrored_clip_turns_right() {
        let mut s = open();
        s.editor.film.clip = Some(0);
        s.act_film(Do::Flip);
        s.act_film(Do::TurnClip);
        assert_eq!((s.cuts()[0].touch.flip, s.cuts()[0].turn), (true, 3));
        s.act_film(Do::Mirror);
        s.act_film(Do::TurnClip);
        assert_eq!(s.cuts()[0].turn, 0);
        s.act_film(Do::PlainClip);
        assert_eq!(s.cuts()[0].touch, Touch::default());
    }

    #[test]
    fn an_effect_has_a_time() {
        let mut s = open();
        s.editor.film.clip = Some(0);
        s.act_film(Do::Look(6));
        s.time_effect(0, true, 1.0, 4.0);
        let look = |s: &State, i: usize| (s.cuts()[i].touch.look.kind, s.cuts()[i].touch.look.from, s.cuts()[i].touch.look.long);
        assert_eq!(look(&s, 0), (6, 1000, 3000));
        // Another effect keeps the time, and a split divides it.
        s.act_film(Do::Look(1));
        s.seek(2.0);
        s.act_film(Do::Split);
        assert_eq!((look(&s, 0), look(&s, 1)), ((1, 1000, 0), (1, 0, 2000)));
        // To the end of the clip it goes along with it.
        s.time_effect(1, true, 0.0, 500.0);
        assert_eq!(look(&s, 1), (1, 0, 0));
        s.act_film(Do::Look(0));
        assert_eq!(s.cuts()[1].touch, Touch::default());
    }

    #[test]
    fn the_mouse_moves_an_effect() {
        let mut s = open();
        s.settings.set_flag(Flag::EditorSnap, false);
        s.editor.film.clip = Some(0);
        s.act_film(Do::Look(6));
        let look = |s: &State, i: usize| (s.cuts()[i].touch.look.kind, s.cuts()[i].touch.look.from, s.cuts()[i].touch.look.long);
        let y = RULER + LANE + 4.0 + 8.0;
        let pull = |s: &mut State, a: f32, b: f32| {
            s.press_film(PAD + a, y);
            s.drag_film(PAD + b, y);
            s.release_film();
        };
        // Its end goes to 3 seconds, then all of it moves by 2, and then its start by 1.
        pull(&mut s, 77.0, 27.0);
        assert_eq!(look(&s, 0), (6, 0, 3000));
        pull(&mut s, 15.0, 35.0);
        assert_eq!(look(&s, 0), (6, 2000, 3000));
        pull(&mut s, 21.0, 31.0);
        assert_eq!(look(&s, 0), (6, 3000, 2000));
        // It stops at the end of its clip, and it can go to the next one, which starts at 8 seconds.
        pull(&mut s, 40.0, 75.0);
        assert_eq!(look(&s, 0), (6, 6000, 0));
        pull(&mut s, 70.0, 100.0);
        assert_eq!((look(&s, 0), look(&s, 1)), ((0, 0, 0), (6, 1000, 2000)));
        s.undo_ink(false);
        assert_eq!((look(&s, 0), look(&s, 1).0), ((6, 6000, 0), 0));
        // Delete takes the effect and not the clip.
        s.press_film(PAD + 70.0, y);
        s.release_film();
        s.drop_clip();
        assert_eq!((look(&s, 0).0, s.cuts().len()), (0, 2));
        // A card lands where the mouse lets it go.
        s.press_effect(false, 4, 0.0, 900.0);
        s.drag_card(PAD + 100.0, 60.0);
        s.drop_effect();
        let one = s.cuts()[1].touch.effect;
        assert_eq!((one.kind, one.from, one.long, s.editor.film.tab), (4, 2000, 3000, 1));
    }

    #[test]
    fn an_undo_brings_no_old_files_back() {
        let mut s = open();
        s.act_film(Do::Look(6));
        s.set_files(vec!["c.mp4".into()]);
        assert!(s.editor.film.cuts.is_empty());
        s.facts.insert("c.mp4".into(), Facts { seconds: 5.0, ratio: 1.5, ..Default::default() });
        s.editor.save();
        draw(&mut s, 1.0);
        s.undo_ink(false);
        assert_eq!((s.files.clone(), s.editor.inks.len()), (vec![PathBuf::from("c.mp4")], 0));
        // A file that came later stays too.
        s.act_film(Do::Look(6));
        s.add_files(vec!["d.mp4".into()]);
        s.editor.save();
        s.editor.inks.push(("c.mp4".into(), Ink::default()));
        s.undo_ink(false);
        assert_eq!((s.files.len(), s.editor.film.cuts.len(), s.editor.inks.len()), (2, 2, 0));
    }

    #[test]
    fn sliders_stop_at_their_marks() {
        let mut s = open();
        s.editor.film.clip = Some(0);
        for dial in [Dial::Speed, Dial::Loud] {
            for (value, _) in stops(dial) {
                let part = part_of(dial, *value);
                assert_eq!(s.film_value(dial, part + 0.01), Some(*value));
                s.set_film_dial(dial, *value);
                assert!((s.film_dial_part(dial).unwrap() - part).abs() < 1e-3, "{value}");
            }
        }
        // Twice the speed is the same way everywhere.
        let part = |v| part_of(Dial::Speed, v);
        assert!((part(200.0) - part(100.0) - part(1000.0) + part(500.0)).abs() < 1e-5);
        assert!((part(100.0) - 0.4037).abs() < 1e-3 && (speed_at(part(141.0)) - 141.0).abs() < 0.01);
        assert_eq!((decibels(SILENT), decibels(65), decibels(-600)), ("-\u{221E} dB".into(), "+6.5 dB".into(), "-60 dB".into()));
        assert_eq!((fastest(1.0), fastest(8.0)), (1000, 3000));
        // The preview keeps its picture.
        s.set_film_dial(Dial::Speed, 100.0);
        s.seek(4.0);
        s.set_film_dial(Dial::Speed, 400.0);
        assert_eq!(s.place(), 1.0);
    }

    #[test]
    fn the_mouse_trims_a_clip() {
        let mut s = open();
        let y = RULER + LANE + 20.0;
        assert_eq!(s.film_grab(PAD + 40.0, y), Grab::Clip(0));
        assert_eq!(s.film_grab(PAD + 77.0, y), Grab::Edge(0, true));
        assert_eq!(s.film_grab(PAD + 40.0, 5.0), Grab::Seek);
        s.press_film(PAD + 77.0, y);
        s.drag_film(PAD + 57.0, y);
        s.release_film();
        assert_eq!(starts(&s), [0.0, 6.0]);
        assert_eq!(s.film_items()[0].part, "0.000-6.000");
        // A click alone changes nothing.
        let steps = s.film_items();
        s.press_film(PAD + 30.0, y);
        s.release_film();
        assert_eq!(s.film_items(), steps);
        s.undo_ink(false);
        assert_eq!((starts(&s), s.edited()), (vec![0.0, 8.0], false));
    }
}
