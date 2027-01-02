//! Image Editor: the changes of each file with their history, the frame that chooses a part of the picture, and the options.

use super::gfx::{Canvas, Rect, rect};
use super::state::{Group, Hit, Knob, State};
use super::studio::{Row, Section};
use super::view::*;
use crate::engine::engines;
use crate::engine::photo::{Edit, FILTERS, WHOLE};
use crate::settings::{Num, Settings, Tool};
use std::collections::HashMap;
use std::path::PathBuf;

/// The numbers that a preset holds. The part and the turns belong to one picture only.
pub const PHOTO_NUMS: (Num, Num) = (Num::PhotoExposure, Num::PhotoFade);

/// What a button of the tool does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PhotoDo {
    /// Shows or hides the frame.
    Crop(bool),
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
    files: HashMap<PathBuf, History>,
    pub crop: Crop,
    /// The frame is on screen.
    pub cropping: bool,
    grip: Option<Grip>,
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

impl State {
    pub fn photo(&self) -> bool {
        self.tool == Tool::Photo
    }

    /// The changes of the selected file.
    fn photo_edit(&self) -> Edit {
        Edit::of(&self.settings, self.photos.crop.0)
    }

    fn put_photo(&mut self, edit: &Edit) {
        edit.put(&mut self.settings);
        self.photos.crop = Crop(edit.crop);
    }

    /// Adds the changes on screen to the history of their file.
    pub fn note_photo(&mut self) {
        if let Some(path) = self.photos.path.clone() {
            let now = self.photo_edit();
            self.photos.files.entry(path).or_default().add(now);
        }
    }

    /// Another file can be selected now. It brings its own changes.
    pub fn follow_photo(&mut self) {
        let path = self.files.get(self.selected).cloned();
        if path == self.photos.path {
            return;
        }
        self.note_photo();
        let edit = path.as_ref().and_then(|p| self.photos.files.get(p)).map(|h| h.now().clone()).unwrap_or_default();
        (self.photos.path, self.photos.cropping, self.photos.grip) = (path, false, None);
        self.put_photo(&edit);
    }

    /// The changes of all files on the list, for the work.
    pub fn photo_edits(&mut self) -> Vec<(PathBuf, Edit)> {
        self.note_photo();
        let edit = |f: &PathBuf| self.photos.files.get(f).map(|h| h.now().clone()).unwrap_or_default();
        self.files.iter().map(|f| (f.clone(), edit(f))).collect()
    }

    pub fn photo_changed(&self) -> bool {
        self.photo_edit() != Edit::default()
    }

    pub fn reset_photo(&mut self) {
        self.photos.cropping = false;
        self.put_photo(&Edit::default());
    }

    /// If a step back or forward is possible.
    pub fn photo_steps(&self, again: bool) -> bool {
        let history = self.photos.path.as_ref().and_then(|p| self.photos.files.get(p));
        history.is_some_and(|h| if again { h.at + 1 < h.steps.len() } else { h.at > 0 })
    }

    /// The size of the selected file after its quarter turns.
    fn photo_size(&self) -> Option<(f32, f32)> {
        let (w, h) = self.studio.shown.as_ref().filter(|s| Some(&s.path) == self.files.get(self.selected))?.from;
        Some(if self.settings.num(Num::PhotoTurn) % 2 == 0 { (w as f32, h as f32) } else { (h as f32, w as f32) })
    }

    /// The width that the frame has for a height of 1, both as parts of the picture. `None` leaves the shape free.
    fn photo_shape(&self) -> Option<f32> {
        let shape = match self.settings.num(Num::PhotoShape) {
            1 => return Some(1.0),
            2 => 1.0,
            3 => 4.0 / 5.0,
            4 => 3.0 / 2.0,
            5 => 16.0 / 9.0,
            6 => 9.0 / 16.0,
            _ => return None,
        };
        let (w, h) = self.photo_size()?;
        Some(shape * h / w.max(1.0))
    }

    /// The user chose another shape.
    pub fn shape_photo(&mut self) {
        self.photos.cropping = true;
        if let Some(shape) = self.photo_shape() {
            self.photos.crop = Crop(shaped(self.photos.crop.0, shape));
        }
    }

    /// Returns true if the picture changed.
    pub fn act_photo(&mut self, what: PhotoDo) -> bool {
        let [x, y, w, h] = self.photos.crop.0;
        let num = |s: &State, n: Num| s.settings.num(n);
        match what {
            PhotoDo::Crop(on) => {
                self.photos.cropping = on;
                self.studio.original = false;
                self.lens.zoom = 1.0;
                return false;
            }
            PhotoDo::Turn(right) => {
                // A mirrored picture turns the other way below its mirror.
                let step = if right == (num(self, Num::PhotoMirror) == 0) { 1 } else { 3 };
                self.settings.set_num(Num::PhotoTurn, (num(self, Num::PhotoTurn) + step) % 4);
                self.photos.crop = Crop(if right { [1.0 - y - h, x, h, w] } else { [y, 1.0 - x - w, h, w] });
                // The shapes that are the same in both directions stay.
                self.settings.set_num(Num::PhotoShape, match num(self, Num::PhotoShape) {
                    5 => 6,
                    6 => 5,
                    3 | 4 => 0,
                    other => other,
                });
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
                let Some(history) = self.photos.path.as_ref().and_then(|p| self.photos.files.get_mut(p)) else { return false };
                history.at = if again { history.at + 1 } else { history.at - 1 };
                let edit = history.now().clone();
                self.put_photo(&edit);
            }
            PhotoDo::All => {
                self.note_photo();
                let mine = self.settings.some_nums(PHOTO_NUMS.0, PHOTO_NUMS.1);
                for file in self.files.iter().filter(|f| Some(*f) != self.photos.path.as_ref()) {
                    let history = self.photos.files.entry(file.clone()).or_default();
                    let mut set = Settings::default();
                    history.now().put(&mut set);
                    set.put_nums(PHOTO_NUMS.0, &mine);
                    let crop = history.now().crop;
                    history.add(Edit::of(&set, crop));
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

    /// The word on the button that writes the files.
    pub fn photo_verb(&self) -> String {
        match (self.files.len(), self.studio_to()) {
            (1, Some(to)) => format!("Save as {}", to.name),
            (n, _) => format!("Save {n} pictures"),
        }
    }
}

/// The frame with its handles. The parts outside of it are dark.
pub fn frame(c: &mut Canvas, s: &State, hits: &mut Hits) {
    let (p, r) = (s.lens.place, s.frame());
    hits.add(p.inset(-14.0, -14.0), Hit::Slide(Knob::Crop));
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
    let long = 20f32.min(r.w / 3.0).min(r.h / 3.0);
    for (x, y, dx, dy) in [(r.x, r.y, 1.0, 1.0), (r.x + r.w, r.y, -1.0, 1.0), (r.x, r.y + r.h, 1.0, -1.0), (r.x + r.w, r.y + r.h, -1.0, -1.0)] {
        c.lines(&[(x + dx * long, y), (x, y), (x, y + dy * long)], 3.5, WHITE);
    }
    for (x, y, across) in [(r.x + r.w / 2.0, r.y, true), (r.x + r.w / 2.0, r.y + r.h, true), (r.x, r.y + r.h / 2.0, false), (r.x + r.w, r.y + r.h / 2.0, false)] {
        let (w, h) = if across { (long, 3.5) } else { (3.5, long) };
        c.fill(rect(x - w / 2.0, y - h / 2.0, w, h), 1.75, WHITE);
    }
}

/// The options of the tool. A closed section names what it changes.
pub fn sections(s: &State) -> Vec<Section> {
    use Row::*;
    let num = |n: Num| s.settings.num(n);
    let count = |all: &[Num]| match all.iter().filter(|n| num(**n) != 0).count() {
        0 => String::new(),
        1 => "1 change".into(),
        n => format!("{n} changes"),
    };
    let slides = |all: &[(&'static str, Num)]| all.iter().map(|(name, n)| Slide(name, *n)).collect::<Vec<_>>();
    const SHAPES: &[&str] = &["Free", "Original", "1:1", "4:5", "3:2", "16:9", "9:16"];
    let on = s.photos.cropping;
    let crop = vec![
        Acts("", vec![(if on { "Done" } else { "Choose the part" }, on, Hit::Photo(PhotoDo::Crop(!on)))]),
        Pick("Shape", Num::PhotoShape, SHAPES),
        Slide("Straighten", Num::PhotoLevel),
        Acts("Turn and mirror", vec![
            ("Left", false, Hit::Photo(PhotoDo::Turn(false))),
            ("Right", false, Hit::Photo(PhotoDo::Turn(true))),
            ("Mirror", false, Hit::Photo(PhotoDo::Mirror(false))),
            ("Flip", false, Hit::Photo(PhotoDo::Mirror(true))),
        ]),
    ];
    let light = [("Exposure", Num::PhotoExposure), ("Contrast", Num::PhotoContrast), ("Highlights", Num::PhotoHighlights), ("Shadows", Num::PhotoShadows), ("Whites", Num::PhotoWhites), ("Blacks", Num::PhotoBlacks)];
    let color = [("Warmth", Num::PhotoWarmth), ("Tint", Num::PhotoTint), ("Vibrance", Num::PhotoVibrance), ("Saturation", Num::PhotoSaturation), ("Hue", Num::PhotoHue)];
    let detail = [("Clarity", Num::PhotoClarity), ("Sharpen", Num::PhotoSharpen), ("Remove noise", Num::PhotoSmooth), ("Blur", Num::PhotoBlur)];
    let finish = [("Dark corners", Num::PhotoVignette), ("Grain", Num::PhotoGrain), ("Fade", Num::PhotoFade)];
    let nums = |all: &[(&'static str, Num)]| count(&all.iter().map(|a| a.1).collect::<Vec<_>>());
    let mut rows = vec![(Group::Crop, "Crop and turn", if s.photos.crop.0 == WHOLE { String::new() } else { "Cropped".into() }, crop)];
    if num(Num::PhotoFilter) > 0 {
        rows.push((Group::Filter, "Filter", FILTERS[num(Num::PhotoFilter) as usize].name.into(), vec![Slide("Strength", Num::PhotoFilterPart)]));
    }
    rows.extend([
        (Group::Light, "Light", nums(&light), slides(&light)),
        (Group::Shades, "Color", nums(&color), slides(&color)),
        (Group::Detail, "Detail", nums(&detail), slides(&detail)),
        (Group::Finish, "Effects", nums(&finish), slides(&finish)),
    ]);
    const FORMATS: &[&str] = &["As the file", "PNG", "JPG", "WebP", "AVIF"];
    let to = s.studio_to();
    let mut file = vec![Pick("Format", Num::PhotoFormat, if engines().ffmpeg { FORMATS } else { &FORMATS[..4] })];
    if to.is_some_and(|t| matches!(t.id, "jpg" | "webp" | "avif")) {
        file.push(Slide("Quality", Num::PhotoQuality));
    }
    file.push(Slide("Longest side", Num::PhotoSide));
    rows.push((Group::Output, "New file", to.map_or(String::new(), |t| t.name.into()), file));
    rows
}

/// True if the preview of a file can be enlarged now.
pub fn zooms(s: &State) -> bool {
    s.photo() && !s.photos.cropping && !s.files.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::photo;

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
    fn a_new_start_has_no_old_changes() {
        let mut set = Settings::default();
        set.set_num(Num::PhotoExposure, 50);
        set.set_num(Num::PhotoQuality, 80);
        let s = State::new(set);
        assert_eq!((s.settings.num(Num::PhotoExposure), s.settings.num(Num::PhotoQuality)), (0, 80));
        assert_eq!(FILTERS.len() as i32 - 1, Num::PhotoFilter.range().max);
        assert_eq!(photo::EACH.1, PHOTO_NUMS.1);
    }
}
