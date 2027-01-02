//! Image Editor: the changes of each file with their history, the frame that chooses a part of the picture, and the options.

use super::gfx::{Canvas, Rect, rect};
use super::film::Film;
use super::state::{Extent, Group, Hit, Knob, State};
use super::studio::{Row, Section};
use super::view::*;
use crate::engine::engines;
use crate::engine::ink::Ink;
use crate::engine::photo::{self, Edit, WHOLE};
use crate::settings::{Num, Settings, Tool};
use std::collections::HashMap;
use std::path::PathBuf;

/// The numbers that a preset holds. The part and the turns belong to one picture only.
pub const PHOTO_NUMS: (Num, Num) = (Num::PhotoExposure, Num::PhotoFade);

/// What a button of the tool does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PhotoDo {
    /// A quarter turn, to the right if true.
    Turn(bool),
    /// Swaps left and right, or top and bottom if true.
    Mirror(bool),
    /// One step back, or forward again if true.
    Undo(bool),
    /// Gives the light and the colors of this file to all others.
    All,
}

/// All steps of a file. `at` is the one on screen.
struct History {
    steps: Vec<Edit>,
    at: usize,
}

const MOST_STEPS: usize = 200;

impl Default for History {
    fn default() -> Self {
        History { steps: vec![Edit::default()], at: 0 }
    }
}

impl History {
    fn now(&self) -> &Edit {
        &self.steps[self.at]
    }

    fn add(&mut self, new: Edit) {
        if *self.now() == new {
            return;
        }
        self.steps.truncate(self.at + 1);
        self.steps.push(new);
        if self.steps.len() > MOST_STEPS {
            self.steps.remove(0);
        }
        self.at = self.steps.len() - 1;
    }
}

/// A side or a corner of the frame that the mouse holds. Both 0 is the frame itself.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Grip {
    side: (i32, i32),
    from: (f32, f32),
    old: [f32; 4],
}

/// The numbers of the selected file are in the settings, where the sliders find them. The others wait here.
#[derive(Default)]
pub struct Photos {
    path: Option<PathBuf>,
    /// The files of Image Editor, and the ones of GIF Maker.
    files: [HashMap<PathBuf, History>; 2],
    pub crop: Crop,
    grip: Option<Grip>,
    /// The quarter turns, the mirror and the angle that the drawings follow now.
    drawn: (i32, i32, i32),
    /// The drawings of the other tools, while one of these two is open.
    pub others: Vec<(PathBuf, Ink)>,
    /// The timeline of Video Editor while GIF Maker is open, and the other way around.
    film: Option<Film>,
    /// The length that ASCII Maker had before GIF Maker opened.
    still: i32,
    /// A drawing changed, so the expected size is old.
    pub fresh: bool,
}

/// The part of the picture that stays: left, top, width and height, from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Crop(pub [f32; 4]);

impl Default for Crop {
    fn default() -> Self {
        Crop(WHOLE)
    }
}

/// The smallest part of a side that the frame can have.
const LEAST: f32 = 0.02;

/// Moves one side or corner of a frame to `(x, y)`. `shape` is its width for a height of 1.
fn pulled(old: [f32; 4], side: (i32, i32), (x, y): (f32, f32), shape: Option<f32>) -> [f32; 4] {
    let [l, t, w, h] = old;
    // The point that stays, and the room from there.
    let fixed = |s: i32, from: f32, long: f32| match s {
        1 => (from, 1.0 - from),
        -1 => (from + long, from + long),
        _ => (from + long / 2.0, 2.0 * (from + long / 2.0).min(1.0 - from - long / 2.0)),
    };
    let ((ax, rx), (ay, ry)) = (fixed(side.0, l, w), fixed(side.1, t, h));
    let mut nw = if side.0 == 0 { w } else { ((x - ax) * side.0 as f32).clamp(LEAST, rx.max(LEAST)) };
    let mut nh = if side.1 == 0 { h } else { ((y - ay) * side.1 as f32).clamp(LEAST, ry.max(LEAST)) };
    if let Some(shape) = shape {
        nw = match side {
            (0, _) => nh * shape,
            (_, 0) => nw,
            _ => nw.max(nh * shape),
        };
        nw = nw.max(LEAST).max(LEAST * shape).min(rx).min(ry * shape);
        nh = nw / shape;
    }
    let start = |s: i32, at: f32, long: f32| match s {
        1 => at,
        -1 => at - long,
        _ => at - long / 2.0,
    };
    let (x, y) = (start(side.0, ax, nw).clamp(0.0, 1.0), start(side.1, ay, nh).clamp(0.0, 1.0));
    [x, y, nw.min(1.0 - x), nh.min(1.0 - y)]
}

/// The largest frame with a shape, around the middle of the old one.
fn shaped([l, t, w, h]: [f32; 4], shape: f32) -> [f32; 4] {
    let (nw, nh) = if shape > 1.0 { (1.0, 1.0 / shape) } else { (shape, 1.0) };
    [(l + w / 2.0 - nw / 2.0).clamp(0.0, 1.0 - nw), (t + h / 2.0 - nh / 2.0).clamp(0.0, 1.0 - nh), nw, nh]
}

/// A frame with another size around the same middle. At an edge of the picture it goes to the other side.
fn around([x, y, w, h]: [f32; 4], (nw, nh): (f32, f32)) -> [f32; 4] {
    let place = |from: f32, old: f32, new: f32| (from + (old - new) / 2.0).clamp(0.0, (1.0 - new).max(0.0));
    [place(x, w, nw), place(y, h, nh), nw, nh]
}

fn sketches(tool: Tool) -> bool {
    matches!(tool, Tool::Photo | Tool::Gif)
}

impl State {
    pub fn photo(&self) -> bool {
        self.tool == Tool::Photo
    }

    /// True in the tools that keep drawings and turns with each file: Image Editor and GIF Maker.
    pub fn sketches(&self) -> bool {
        sketches(self.tool)
    }

    fn histories(&self) -> &HashMap<PathBuf, History> {
        &self.photos.files[usize::from(!self.photo())]
    }

    fn histories_mut(&mut self) -> &mut HashMap<PathBuf, History> {
        let i = usize::from(!self.photo());
        &mut self.photos.files[i]
    }

    /// The changes of the selected file.
    fn photo_edit(&self) -> Edit {
        let mut edit = Edit::of(&self.settings, self.photos.crop.0, self.editor.inks.iter().map(|i| i.1.clone()).collect());
        if !self.photo() {
            edit.parts = self.gif_parts();
            edit.motion = self.settings.num(Num::GifMotion);
            edit.still = self.settings.num(Num::StillLength);
        }
        edit
    }

    fn put_photo(&mut self, edit: &Edit) {
        edit.put(&mut self.settings);
        if self.tool == Tool::Gif {
            self.settings.set_num(Num::GifMotion, edit.motion);
            self.settings.set_num(Num::StillLength, edit.still);
            let path = self.photos.path.clone();
            self.put_gif_parts(path.as_ref(), &edit.parts);
        }
        self.photos.crop = Crop(edit.crop);
        self.photos.drawn = self.photo_turns();
        self.editor.inks = self.photos.path.iter().flat_map(|p| edit.inks.iter().map(|i| (p.clone(), i.clone()))).collect();
        self.editor.forget();
    }

    fn photo_turns(&self) -> (i32, i32, i32) {
        let num = |n| self.settings.num(n);
        (num(Num::PhotoTurn), num(Num::PhotoMirror), num(Num::PhotoLevel))
    }

    /// Moves the drawings along after the picture turned, so that they stay on the same part of it.
    pub fn follow_turns(&mut self) {
        let (old, new) = (self.photos.drawn, self.photo_turns());
        if old == new || !self.sketches() {
            return;
        }
        self.photos.drawn = new;
        if self.editor.inks.is_empty() {
            return;
        }
        let (turned, size) = (new.0 % 2 == 1, self.photo_size());
        let grown = |level: i32| {
            let (w, h) = size.map_or((1000, 1000), |s| if turned { (s.1 as usize, s.0 as usize) } else { (s.0 as usize, s.1 as usize) });
            photo::place(&Settings::default().with(&[(Num::PhotoTurn, new.0), (Num::PhotoLevel, level)], &[]), WHOLE).growth((w, h))
        };
        let (steps, mirrored) = ((new.0 - old.0).rem_euclid(4), old.1 != new.1);
        // The columns of a turn to the right, and the picture as a chain: angle back, mirror back, turns, mirror, angle.
        let turn = |sin: f32, cos: f32| [cos, sin, -sin, cos];
        let mul = |a: [f32; 4], b: [f32; 4]| [a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3]];
        let mirror = |on: i32| if on == 1 { [-1.0, 0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0, 1.0] };
        let quarters = [turn(0.0, 1.0), turn(1.0, 0.0), turn(0.0, -1.0), turn(-1.0, 0.0)][steps as usize];
        let quarter = mul(mirror(new.1), mul(quarters, mirror(old.1)));
        let angle = |level: i32, back: f32| {
            let (sin, cos) = (level as f32 / 10.0 * back).to_radians().sin_cos();
            turn(sin, cos)
        };
        let k = if old.2.abs() == new.2.abs() { 1.0 } else { grown(new.2) / grown(old.2) };
        let all = mul(angle(new.2, 1.0), mul(quarter, angle(old.2, -1.0))).map(|v| v * k);
        // A mirrored picture turns its content the other way. A mirror alone leaves the letters upright.
        let turns = match (mirrored, new.1) {
            (true, _) if steps % 2 == 0 => 0,
            (false, 1) => -steps,
            _ => steps,
        };
        self.editor.inks.iter_mut().for_each(|i| i.1.follow(all, quarter, turns));
    }

    /// Another tool opens. This one leaves its drawings with the files, and takes the ones of the others back.
    pub fn swap_drawings(&mut self, tool: Tool) {
        let (was, will) = (self.sketches(), sketches(tool));
        if self.tool == tool || !was && !will {
            return;
        }
        self.finish_text();
        self.note_photo();
        self.photos.path = None;
        if !was {
            self.photos.others = std::mem::take(&mut self.editor.inks);
        }
        // The next file brings its own changes.
        self.put_photo(&Edit::default());
        if (self.tool == Tool::Gif) != (tool == Tool::Gif) {
            // A GIF is short, so its drawings show all the time at first.
            let new = self.photos.film.take().unwrap_or_else(|| Film::new(tool == Tool::Gif));
            self.photos.film = Some(std::mem::replace(&mut self.editor.film, new));
            if tool == Tool::Gif {
                self.photos.still = self.settings.num(Num::StillLength);
            } else {
                self.settings.set_num(Num::StillLength, self.photos.still);
            }
        }
        if !will {
            self.editor.inks = std::mem::take(&mut self.photos.others);
        }
        self.editor.forget();
        self.editor.tool = super::editor::InkTool::Select;
        self.editor.in_photo = will;
    }

    /// Adds the changes on screen to the history of their file.
    pub fn note_photo(&mut self) {
        if let Some(path) = self.photos.path.clone().filter(|_| self.sketches()) {
            self.follow_turns();
            let now = self.photo_edit();
            self.histories_mut().entry(path).or_default().add(now);
        }
    }

    /// Another file can be selected now. It brings its own changes.
    pub fn follow_photo(&mut self) {
        let path = self.files.get(self.selected).cloned();
        if path == self.photos.path || !self.sketches() {
            return;
        }
        self.finish_text();
        self.note_photo();
        let mut edit = path.as_ref().and_then(|p| self.histories().get(p)).map(|h| h.now().clone()).unwrap_or_default();
        if let Some(path) = path.as_ref().filter(|_| !self.photo()) {
            // The length is one for all pictures. A new one from another file is no step of this one.
            edit.still = self.settings.num(Num::StillLength);
            let history = self.histories_mut().entry(path.clone()).or_default();
            history.steps[history.at].still = edit.still;
        }
        (self.photos.path, self.photos.grip) = (path, None);
        self.put_photo(&edit);
    }

    /// The changes of all files on the list, for the work.
    pub fn photo_edits(&mut self) -> Vec<(PathBuf, Edit)> {
        self.note_photo();
        let edit = |f: &PathBuf| self.histories().get(f).map(|h| h.now().clone()).unwrap_or_default();
        self.files.iter().map(|f| (f.clone(), edit(f))).collect()
    }

    pub fn photo_changed(&self) -> bool {
        // The drawings have their own buttons.
        !self.photo_edit().is_plain()
    }

    pub fn reset_photo(&mut self) {
        Edit::default().put(&mut self.settings);
        self.photos.crop = Crop(WHOLE);
    }

    /// If a step back or forward is possible.
    pub fn photo_steps(&self, again: bool) -> bool {
        let history = self.photos.path.as_ref().and_then(|p| self.histories().get(p));
        history.is_some_and(|h| if again { h.at + 1 < h.steps.len() } else { h.at > 0 })
    }

    /// The size of the selected file after its quarter turns.
    pub fn photo_size(&self) -> Option<(f32, f32)> {
        let (w, h) = self.studio.shown.as_ref().filter(|s| Some(&s.path) == self.files.get(self.selected))?.from;
        Some(if self.settings.num(Num::PhotoTurn) % 2 == 0 { (w as f32, h as f32) } else { (h as f32, w as f32) })
    }

    /// The width that the frame has for a height of 1, both as parts of the picture. `None` leaves the shape free.
    fn photo_shape(&self) -> Option<f32> {
        let i = self.settings.num(Num::PhotoShape);
        if i == 1 {
            return Some(1.0);
        }
        let shape = SHAPES.get(i as usize)?.1?;
        let (w, h) = self.photo_size()?;
        Some(shape * h / w.max(1.0))
    }

    /// The user chose another shape.
    pub fn shape_photo(&mut self) {
        if let Some(shape) = self.photo_shape() {
            self.photos.crop = Crop(shaped(self.photos.crop.0, shape));
        }
    }

    /// Returns true if the picture changed.
    pub fn act_photo(&mut self, what: PhotoDo) -> bool {
        let [x, y, w, h] = self.photos.crop.0;
        let num = |s: &State, n: Num| s.settings.num(n);
        match what {
            PhotoDo::Turn(right) => {
                // A mirrored picture turns the other way below its mirror.
                let step = if right == (num(self, Num::PhotoMirror) == 0) { 1 } else { 3 };
                self.settings.set_num(Num::PhotoTurn, (num(self, Num::PhotoTurn) + step) % 4);
                self.photos.crop = Crop(if right { [1.0 - y - h, x, h, w] } else { [y, 1.0 - x - w, h, w] });
                // The frame lies on its other side now, so its shape is another one of the list or a free one.
                let shape = num(self, Num::PhotoShape) as usize;
                if let Some(k) = SHAPES[shape].1.filter(|k| *k != 1.0 && self.photo()) {
                    let other = SHAPES.iter().position(|s| s.1.is_some_and(|o| (o * k - 1.0).abs() < 0.001));
                    self.settings.set_num(Num::PhotoShape, other.unwrap_or(0) as i32);
                }
            }
            PhotoDo::Mirror(upright) => {
                self.settings.set_num(Num::PhotoMirror, 1 - num(self, Num::PhotoMirror));
                self.settings.set_num(Num::PhotoLevel, -num(self, Num::PhotoLevel));
                if upright {
                    self.settings.set_num(Num::PhotoTurn, (num(self, Num::PhotoTurn) + 2) % 4);
                }
                self.photos.crop = Crop(if upright { [x, 1.0 - y - h, w, h] } else { [1.0 - x - w, y, w, h] });
            }
            PhotoDo::Undo(again) => {
                if !self.photo_steps(again) {
                    return false;
                }
                let Some(path) = self.photos.path.clone() else { return false };
                let Some(history) = self.histories_mut().get_mut(&path) else { return false };
                history.at = if again { history.at + 1 } else { history.at - 1 };
                let edit = history.now().clone();
                self.put_photo(&edit);
            }
            PhotoDo::All => {
                self.note_photo();
                let mine = self.settings.some_nums(PHOTO_NUMS.0, PHOTO_NUMS.1);
                for file in self.files.iter().filter(|f| Some(*f) != self.photos.path.as_ref()) {
                    let history = self.photos.files[0].entry(file.clone()).or_default();
                    let mut set = Settings::default();
                    history.now().put(&mut set);
                    set.put_nums(PHOTO_NUMS.0, &mine);
                    let (crop, inks) = (history.now().crop, history.now().inks.clone());
                    history.add(Edit::of(&set, crop, inks));
                }
            }
        }
        true
    }

    /// The frame on the screen.
    fn frame(&self) -> Rect {
        let (p, [x, y, w, h]) = (self.lens.place, self.photos.crop.0);
        rect(p.x + x * p.w, p.y + y * p.h, w * p.w, h * p.h)
    }

    /// The side or the corner of the frame at a place of the window.
    pub fn crop_grip(&self, (x, y): (f32, f32)) -> Option<(i32, i32)> {
        if let Some(g) = self.photos.grip {
            return Some(g.side);
        }
        const NEAR: f32 = 14.0;
        let r = self.frame();
        if !r.inset(-NEAR, -NEAR).contains(x, y) {
            return None;
        }
        // A small frame keeps a middle that moves it.
        let side = |v: f32, from: f32, long: f32| match () {
            _ if v < from + NEAR.min(long / 4.0) => -1,
            _ if v > from + long - NEAR.min(long / 4.0) => 1,
            _ => 0,
        };
        Some((side(x, r.x, r.w), side(y, r.y, r.h)))
    }

    /// True if a drag from this place moves the enlarged picture and not the frame: next to the frame, or inside it while
    /// it holds the whole picture and has no room to move.
    pub fn crop_pans(&self, at: (f32, f32)) -> bool {
        let [_, _, w, h] = self.photos.crop.0;
        let full = w > 0.999 && h > 0.999;
        self.crops() && self.lens.zoom > 1.0 && self.crop_grip(at).is_none_or(|side| side == (0, 0) && full)
    }

    /// True if the wheel changes the size of the frame at this place.
    pub fn on_crop(&self, (x, y): (f32, f32)) -> bool {
        self.crops() && self.lens.view.contains(x, y) && self.frame().contains(x, y)
    }

    /// Makes the frame larger or smaller around its middle. At an edge of the picture it grows to the other side.
    pub fn size_crop(&mut self, by: f32) {
        let [x, y, w, h] = self.photos.crop.0;
        // A typed size can be smaller than the smallest one of the mouse.
        let by = by.max((LEAST / w.min(h)).min(1.0)).min(1.0 / w.max(h));
        self.photos.crop = Crop(around([x, y, w, h], ((w * by).min(1.0), (h * by).min(1.0))));
    }

    /// The size of the frame: in percent of the largest one, or in pixels of the file.
    pub fn cut(&self, cut: Extent) -> Option<f64> {
        let crop = self.photos.crop.0;
        if cut == Extent::Part {
            return Some(f64::from(crop[2].max(crop[3])) * 100.0);
        }
        let (w, h) = photo::place(&self.settings, crop).size(self.stage()?.from);
        Some(if cut == Extent::Wide { w } else { h } as f64)
    }

    /// Gives the frame another size around its middle. A chosen shape stays.
    pub fn set_cut(&mut self, cut: Extent, value: f64) {
        let old = self.photos.crop.0;
        if cut == Extent::Part {
            return self.size_crop(value as f32 / 100.0 / old[2].max(old[3]));
        }
        let Some(from) = self.stage().map(|n| n.from) else { return };
        let place = photo::place(&self.settings, old);
        let (all, k) = (place.turned(from), place.growth(from));
        // At least one pixel.
        let part = |v: f64, all: usize| (v.max(1.0) as f32 * k / all.max(1) as f32).min(1.0);
        let new = match (cut, self.photo_shape()) {
            (Extent::Wide, None) => (part(value, all.0), old[3]),
            (_, None) => (old[2], part(value, all.1)),
            (Extent::Wide, Some(shape)) => {
                let w = part(value, all.0).min(shape);
                (w, w / shape)
            }
            (_, Some(shape)) => {
                let h = part(value, all.1).min(1.0 / shape);
                (h * shape, h)
            }
        };
        self.photos.crop = Crop(around(old, new));
    }

    /// The mouse holds the slider for the size. The frame keeps the middle that it had at the start.
    pub fn slide_cut(&mut self, part: f32) {
        let old = self.photos.grip.get_or_insert(Grip { side: (0, 0), from: (0.0, 0.0), old: self.photos.crop.0 }).old;
        self.photos.crop = Crop(old);
        self.set_cut(Extent::Part, f64::from((1.0 + 99.0 * part).round()));
    }

    /// The mouse holds the frame and is at this place.
    pub fn drag_crop(&mut self, at: (f32, f32)) {
        let p = self.lens.place;
        let Some(grip) = self.photos.grip.or_else(|| self.crop_grip(at).map(|side| Grip { side, from: at, old: self.photos.crop.0 })) else { return };
        self.photos.grip = Some(grip);
        let (dx, dy) = ((at.0 - grip.from.0) / p.w.max(1.0), (at.1 - grip.from.1) / p.h.max(1.0));
        let [x, y, w, h] = grip.old;
        self.photos.crop = Crop(if grip.side == (0, 0) {
            [(x + dx).clamp(0.0, 1.0 - w), (y + dy).clamp(0.0, 1.0 - h), w, h]
        } else {
            // The distance of the mouse to the side stays, so the first move does not jump.
            let end = |s: i32, from: f32, long: f32, d: f32| if s > 0 { from + long + d } else { from + d };
            pulled(grip.old, grip.side, (end(grip.side.0, x, w, dx), end(grip.side.1, y, h, dy)), self.photo_shape())
        });
    }

    pub fn drop_crop(&mut self) {
        self.photos.grip = None;
    }
}

/// The frame with its handles. The parts outside of it are dark.
pub fn frame(c: &mut Canvas, s: &State, hits: &mut Hits) {
    let (p, r) = (s.lens.place, s.frame());
    // A click that just misses a handle must not close the editor.
    let v = s.lens.view;
    let near = |d: f32| {
        // An enlarged picture goes past the view, and the bars around it keep their clicks.
        let (x, y) = ((p.x - d).max(v.x - 16.0), (p.y - d).max(v.y - 16.0).max(TITLE_HEIGHT));
        rect(x, y, (p.x + p.w + d).min(v.x + v.w + 16.0) - x, (p.y + p.h + d).min(v.y + v.h + 16.0) - y)
    };
    hits.add(near(44.0), Hit::Modal);
    hits.add(near(14.0), Hit::Slide(Knob::Crop));
    c.clip(v.inset(-4.0, -4.0));
    let shade = BLACK.alpha(0.58);
    for part in [
        rect(p.x, p.y, p.w, r.y - p.y),
        rect(p.x, r.y + r.h, p.w, p.y + p.h - r.y - r.h),
        rect(p.x, r.y, r.x - p.x, r.h),
        rect(r.x + r.w, r.y, p.x + p.w - r.x - r.w, r.h),
    ] {
        if part.w > 0.0 && part.h > 0.0 {
            c.fill(part, 0.0, shade);
        }
    }
    // More lines help to straighten the picture.
    let turns = s.held.is_some_and(|h| h.0 == Knob::Num(Num::PhotoLevel));
    let parts = if turns { 9 } else { 3 };
    for i in 1..parts {
        let k = i as f32 / parts as f32;
        let ink = WHITE.alpha(if turns { 0.35 } else { 0.28 });
        c.fill(rect(r.x + r.w * k - 0.5, r.y, 1.0, r.h), 0.0, ink);
        c.fill(rect(r.x, r.y + r.h * k - 0.5, r.w, 1.0), 0.0, ink);
    }
    c.stroke(r, 0.0, WHITE.alpha(0.9));
    // The handles lie around the frame, so that they hide nothing of the picture.
    const THICK: f32 = 5.0;
    let long = 24f32.min(r.w / 3.0).min(r.h / 3.0);
    let o = r.inset(-THICK / 2.0, -THICK / 2.0);
    for (x, y, dx, dy) in [(o.x, o.y, 1.0, 1.0), (o.x + o.w, o.y, -1.0, 1.0), (o.x, o.y + o.h, 1.0, -1.0), (o.x + o.w, o.y + o.h, -1.0, -1.0)] {
        c.lines(&[(x + dx * long, y), (x, y), (x, y + dy * long)], THICK, WHITE);
    }
    for (x, y, across) in [(o.x + o.w / 2.0, o.y, true), (o.x + o.w / 2.0, o.y + o.h, true), (o.x, o.y + o.h / 2.0, false), (o.x + o.w, o.y + o.h / 2.0, false)] {
        let (w, h) = if across { (long * 1.4, THICK) } else { (THICK, long * 1.4) };
        c.fill(rect(x - w / 2.0, y - h / 2.0, w, h), THICK / 2.0, WHITE);
    }
    c.unclip();
}

/// The parts of the light from dark to bright, in the order of the handles.
pub const CURVE: [(&str, Num); 5] = [("Blacks", Num::PhotoBlacks), ("Shadows", Num::PhotoShadows), ("Exposure", Num::PhotoExposure), ("Highlights", Num::PhotoHighlights), ("Whites", Num::PhotoWhites)];

/// The shapes of the frame, each with its width for a height of 1. The first is free, and the second is the one of the file.
pub const SHAPES: [(&str, Option<f32>); 15] = [
    ("Freeform", None),
    ("Original", None),
    ("Square", Some(1.0)),
    ("9:16", Some(9.0 / 16.0)),
    ("16:9", Some(16.0 / 9.0)),
    ("4:5", Some(4.0 / 5.0)),
    ("5:4", Some(5.0 / 4.0)),
    ("3:4", Some(3.0 / 4.0)),
    ("4:3", Some(4.0 / 3.0)),
    ("2:3", Some(2.0 / 3.0)),
    ("3:2", Some(3.0 / 2.0)),
    ("5:7", Some(5.0 / 7.0)),
    ("7:5", Some(7.0 / 5.0)),
    ("1:2", Some(1.0 / 2.0)),
    ("2:1", Some(2.0)),
];

/// The formats of the new file. AVIF needs FFmpeg.
pub fn formats() -> &'static [&'static str] {
    const FORMATS: &[&str] = &["As the file", "PNG", "JPG", "WebP", "AVIF"];
    if engines().ffmpeg { FORMATS } else { &FORMATS[..4] }
}

/// The options of a tab: what has no card, and the cards.
pub fn rows(s: &State, tab: usize) -> (Vec<Row>, Vec<Section>) {
    use Row::*;
    match tab {
        1 => (vec![Size, Straighten, Turns, Shapes], vec![]),
        0 => {
            let color = vec![
                Pad([("Warmth", Num::PhotoWarmth), ("Tint", Num::PhotoTint)]),
                Slide("Vibrance", Num::PhotoVibrance),
                Slide("Saturation", Num::PhotoSaturation),
                Slide("Hue", Num::PhotoHue),
            ];
            let effects = vec![
                ("Clarity", Num::PhotoClarity, 35),
                ("Sharpen", Num::PhotoSharpen, 40),
                ("Less noise", Num::PhotoSmooth, 40),
                ("Blur", Num::PhotoBlur, 20),
                ("Dark edges", Num::PhotoVignette, 40),
                ("Glow", Num::PhotoGlow, 50),
                ("Grain", Num::PhotoGrain, 30),
                ("Fade", Num::PhotoFade, 30),
            ];
            let inside = super::studio::extras_on(s, &effects);
            let cards = vec![
                (Group::Color, "Color", String::new(), color),
                (Group::Light, "Light", String::new(), vec![Curve, Slide("Contrast", Num::PhotoContrast)]),
                (Group::Detail, "Effects", inside, vec![Extras(effects)]),
            ];
            (vec![], cards)
        }
        2 => (vec![Slide("Strength", Num::PhotoFilterPart), Samples], vec![]),
        _ => {
            let mut save = vec![Pick("Format", Num::PhotoFormat, formats())];
            if s.studio_to().is_some_and(|t| matches!(t.id, "jpg" | "webp" | "avif")) {
                save.push(Slide("Quality", Num::PhotoQuality));
            }
            save.push(Slide("Longest side", Num::PhotoSide));
            if s.files.len() > 1 {
                save.push(Act(format!("Use this light and color on all {} files", s.files.len()), Hit::Photo(PhotoDo::All)));
            }
            (vec![], vec![(Group::Save, "New file", super::studio::first_choice(s, &save), save)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::photo;
    use crate::ui::state::file_size;

    fn with(files: &[&str]) -> State {
        let mut s = State::new(Settings::default());
        s.set_tool(Tool::Photo);
        s.set_files(files.iter().map(PathBuf::from).collect());
        s
    }

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn each_file_has_its_own_changes() {
        let mut s = with(&["a.png", "b.png"]);
        s.settings.set_num(Num::PhotoExposure, 40);
        s.photos.crop = Crop([0.0, 0.0, 0.5, 0.5]);
        s.select(1);
        assert!(!s.photo_changed());
        s.settings.set_num(Num::PhotoTurn, 1);
        s.select(0);
        assert_eq!((s.settings.num(Num::PhotoExposure), s.settings.num(Num::PhotoTurn), s.photos.crop.0[2]), (40, 0, 0.5));
        s.act_photo(PhotoDo::All);
        s.select(1);
        // The light goes to the other file, and the part does not.
        assert_eq!((s.settings.num(Num::PhotoExposure), s.settings.num(Num::PhotoTurn), s.photos.crop.0), (40, 1, WHOLE));
        assert_eq!(s.photo_edits().len(), 2);
        // Another tool leaves the changes alone.
        s.set_tool(Tool::Convert);
        s.set_tool(Tool::Photo);
        s.select(1);
        assert_eq!(s.settings.num(Num::PhotoTurn), 1);
    }

    #[test]
    fn gif_maker_has_its_own_drawings() {
        use crate::engine::ink::Kind;
        let mut s = with(&["a.png", "b.png"]);
        let line = |s: &mut State, x: f32| {
            let ink = Ink { kind: Kind::Line, points: vec![(x, 0.0), (9.0, 9.0)], size: 4.0, unit: 1.0, ..Default::default() };
            s.editor.inks.push((s.files[s.selected].clone(), ink));
            s.note_photo();
        };
        line(&mut s, 1.0);
        s.settings.set_num(Num::PhotoExposure, 40);
        s.set_tool(Tool::Gif);
        assert!(s.editor.inks.is_empty() && s.settings.num(Num::PhotoExposure) == 0);
        line(&mut s, 2.0);
        s.act_photo(PhotoDo::Turn(true));
        s.note_photo();
        s.select(1);
        assert!(s.editor.inks.is_empty() && s.settings.num(Num::PhotoTurn) == 0);
        s.set_tool(Tool::Pdf);
        assert!(s.editor.inks.is_empty() && s.settings.num(Num::PhotoTurn) == 0);
        s.set_tool(Tool::Photo);
        assert_eq!((s.editor.inks[0].1.points[0].0, s.settings.num(Num::PhotoExposure), s.settings.num(Num::PhotoTurn)), (1.0, 40, 0));
        s.set_tool(Tool::Gif);
        assert_eq!((s.editor.inks.len(), s.settings.num(Num::PhotoTurn)), (1, 1));
        s.act_photo(PhotoDo::Undo(false));
        s.act_photo(PhotoDo::Undo(false));
        assert!(s.editor.inks.is_empty() && !s.photo_steps(false) && s.photo_steps(true));
    }

    #[test]
    fn drawings_stay_with_their_picture() {
        use crate::engine::ink::Kind;
        let mut s = with(&["a.png", "b.png"]);
        let draw = |s: &mut State, points: Vec<(f32, f32)>, kind| {
            let mut ink = Ink { kind, points, size: 20.0, unit: 1.0, wide: 200.0, text: "Hi".into(), ..Default::default() };
            ink.write();
            let path = s.files[s.selected].clone();
            s.editor.inks.push((path, ink));
            s.ink_changed();
        };
        draw(&mut s, vec![(10.0, 20.0), (50.0, 30.0)], Kind::Arrow);
        draw(&mut s, vec![(100.0, -40.0)], Kind::Text);
        let old: Vec<Ink> = s.editor.inks.iter().map(|i| i.1.clone()).collect();
        s.act_photo(PhotoDo::Turn(true));
        s.note_photo();
        assert_eq!(s.editor.inks[0].1.points, [(-20.0, 10.0), (-30.0, 50.0)]);
        // The letters turn with the picture, and a mirror leaves them readable.
        assert_eq!(s.editor.inks[1].1.turn, 3);
        s.act_photo(PhotoDo::Mirror(false));
        s.note_photo();
        assert_eq!((s.editor.inks[0].1.points[1], s.editor.inks[1].1.turn), ((30.0, 50.0), 3));
        s.settings.set_num(Num::PhotoLevel, 80);
        s.note_photo();
        assert!((s.editor.inks[0].1.points[1].0 - 30.0).abs() > 1.0);
        // Reset turns the picture back, and the drawings are where they were.
        s.reset_photo();
        s.note_photo();
        for (one, old) in s.editor.inks.iter().zip(&old) {
            assert!(one.1.points.iter().zip(&old.points).all(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) < 0.05), "{:?} {:?}", one.1.points, old.points);
            assert_eq!(one.1.turn, old.turn);
        }
        assert!(!s.photo_changed());
        // The other file has none, and the other tools do not see them.
        s.select(1);
        assert!(s.editor.inks.is_empty());
        s.set_tool(Tool::Pdf);
        assert!(s.editor.inks.is_empty());
        s.editor.inks.push((s.files[1].clone(), old[0].clone()));
        s.set_tool(Tool::Photo);
        assert_eq!((s.selected, s.editor.inks.len()), (0, 2));
        assert_eq!(s.photo_edits()[0].1.inks.len(), 2);
        assert!(s.photo_edits()[1].1.inks.is_empty());
        // Undo takes them away one by one.
        for _ in 0..6 {
            s.undo_ink(false);
        }
        assert_eq!(s.editor.inks.len(), 0);
        s.undo_ink(true);
        assert_eq!(s.editor.inks.len(), 1);
        s.set_tool(Tool::Pdf);
        assert_eq!((s.editor.inks.len(), s.editor.inks[0].0.clone()), (1, s.files[1].clone()));
    }

    #[test]
    fn a_turn_finds_the_other_shape() {
        let mut s = with(&["a.png"]);
        let turned = |s: &mut State, shape: i32| {
            s.settings.set_num(Num::PhotoShape, shape);
            s.act_photo(PhotoDo::Turn(true));
            SHAPES[s.settings.num(Num::PhotoShape) as usize].0
        };
        // Freeform, original and square stay.
        assert_eq!([0, 1, 2, 3, 4, 5, 13, 14].map(|i| turned(&mut s, i)), ["Freeform", "Original", "Square", "16:9", "9:16", "5:4", "2:1", "1:2"]);
        assert_eq!(Num::PhotoShape.range().max as usize, SHAPES.len() - 1);
    }

    #[test]
    fn the_wheel_sizes_the_frame_around_its_middle() {
        let mut s = with(&["a.png"]);
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
        s.photos.crop = Crop([0.4, 0.3, 0.2, 0.4]);
        s.size_crop(1.5);
        assert!(near(s.photos.crop.0, [0.35, 0.2, 0.3, 0.6]));
        s.size_crop(1.0 / 1.5);
        assert!(near(s.photos.crop.0, [0.4, 0.3, 0.2, 0.4]));
        // The shape stays, and the frame stays in the picture.
        s.size_crop(100.0);
        assert!(near(s.photos.crop.0, [0.25, 0.0, 0.5, 1.0]));
        s.size_crop(0.0001);
        assert!(near(s.photos.crop.0, [0.49, 0.48, 0.02, 0.04]));
        s.photos.crop = Crop([0.0, 0.0, 0.5, 0.5]);
        s.size_crop(2.0);
        assert!(near(s.photos.crop.0, [0.0, 0.0, 1.0, 1.0]));
    }

    #[test]
    fn steps_go_back_and_forward() {
        let mut s = with(&["a.png"]);
        for v in [10, 20, 30] {
            s.settings.set_num(Num::PhotoContrast, v);
            s.note_photo();
        }
        s.act_photo(PhotoDo::Undo(false));
        s.act_photo(PhotoDo::Undo(false));
        assert_eq!(s.settings.num(Num::PhotoContrast), 10);
        s.act_photo(PhotoDo::Undo(true));
        assert_eq!(s.settings.num(Num::PhotoContrast), 20);
        s.settings.set_num(Num::PhotoContrast, 5);
        s.note_photo();
        assert!(!s.photo_steps(true) && s.photo_steps(false));
    }

    #[test]
    fn turns_bring_the_frame_along() {
        let mut s = with(&["a.png"]);
        let start = [0.1, 0.2, 0.3, 0.4];
        s.photos.crop = Crop(start);
        s.act_photo(PhotoDo::Turn(true));
        assert!(close(s.photos.crop.0, [0.4, 0.1, 0.4, 0.3]), "{:?}", s.photos.crop);
        s.act_photo(PhotoDo::Mirror(false));
        s.act_photo(PhotoDo::Turn(false));
        s.act_photo(PhotoDo::Mirror(true));
        // Right, mirror, left and flip end where they began.
        assert_eq!((s.settings.num(Num::PhotoTurn), s.settings.num(Num::PhotoMirror)), (0, 0));
        assert!(close(s.photos.crop.0, start), "{:?}", s.photos.crop);
    }

    #[test]
    fn the_frame_stays_inside_and_keeps_its_shape() {
        let old = [0.2, 0.2, 0.4, 0.4];
        assert!(close(pulled(old, (1, 0), (0.9, 0.0), None), [0.2, 0.2, 0.7, 0.4]));
        assert!(close(pulled(old, (-1, -1), (-3.0, 0.1), None), [0.0, 0.1, 0.6, 0.5]));
        for side in [(1, 1), (-1, 1), (0, 1), (1, 0), (0, -1), (-1, -1)] {
            for to in [(-1.0, 2.0), (0.5, 0.5), (0.95, 0.9), (2.0, -1.0)] {
                for shape in [0.5, 1.0, 1.7] {
                    let base = shaped(old, shape);
                    let [x, y, w, h] = pulled(base, side, to, Some(shape));
                    assert!(x >= 0.0 && y >= 0.0 && x + w <= 1.0001 && y + h <= 1.0001 && w > 0.0 && (w / h - shape).abs() < 0.01, "{side:?} {to:?} {shape} {:?}", (x, y, w, h));
                }
            }
        }
    }

    #[test]
    fn a_typed_size_keeps_the_middle_of_the_frame() {
        let mut s = with(&["a.png"]);
        let picture = crate::engine::preview::Pixels { w: 1, h: 1, pixels: vec![0; 4].into() };
        let size = (4001, 3000);
        s.studio.shown = Some(crate::engine::studio::Shown { path: "a.png".into(), picture, place: 0.0, seconds: 0.0, count: 1, moves: false, long: 0.0, size, grid: None, from: size, clear: false });
        let now = |s: &State| [Extent::Part, Extent::Wide, Extent::High].map(|e| s.cut(e).unwrap().round() as i32);
        assert_eq!(now(&s), [100, 4001, 3000]);
        s.set_cut(Extent::Part, 50.0);
        assert!(close(s.photos.crop.0, [0.25, 0.25, 0.5, 0.5]));
        for (wide, high) in [(1234, 777), (1, 1), (4001, 2999), (333, 3000)] {
            s.set_cut(Extent::Wide, wide.into());
            s.set_cut(Extent::High, high.into());
            let [x, y, w, h] = s.photos.crop.0;
            assert_eq!(now(&s)[1..], [wide, high]);
            assert!((x + w / 2.0 - 0.5).abs() < 1e-4 && (y + h / 2.0 - 0.5).abs() < 1e-4);
        }
        // Too large becomes the whole picture, and a chosen shape stays.
        s.set_cut(Extent::Wide, 1e6);
        assert_eq!(s.summary(true), [Some("PNG".into()), Some("4001 x 3000".into()), None]);
        s.guess_first = Some(("a.png".into(), 2000));
        assert_eq!(s.summary(true)[2], Some(file_size(2000)));
        s.settings.set_num(Num::PhotoShape, 2);
        s.shape_photo();
        s.set_cut(Extent::High, 1000.0);
        assert_eq!(now(&s)[1..], [1000, 1000]);
        s.set_cut(Extent::Wide, 9000.0);
        assert_eq!(now(&s), [100, 3000, 3000]);
        // The slider measures from the frame at its start, so a way back ends there.
        s.photos.crop = Crop([0.0, 0.0, 0.3, 0.4]);
        s.settings.set_num(Num::PhotoShape, 0);
        s.slide_cut(1.0);
        s.slide_cut(39.0 / 99.0);
        assert!(close(s.photos.crop.0, [0.0, 0.0, 0.3, 0.4]));
        // A straight picture has fewer pixels, and the numbers follow.
        s.drop_crop();
        s.settings.set_num(Num::PhotoLevel, 100);
        s.set_cut(Extent::Wide, 800.0);
        assert_eq!(now(&s)[1], 800);
    }

    #[test]
    fn a_new_start_has_no_old_changes() {
        let mut set = Settings::default();
        set.set_num(Num::PhotoExposure, 50);
        set.set_num(Num::PhotoQuality, 80);
        let s = State::new(set);
        assert_eq!((s.settings.num(Num::PhotoExposure), s.settings.num(Num::PhotoQuality)), (0, 80));
        assert_eq!(photo::FILTERS.len() as i32 - 1, Num::PhotoFilter.range().max);
        assert_eq!(photo::EACH.1, PHOTO_NUMS.1);
    }
}
