//! The screens of GIF Maker, ASCII Maker and Image Editor: the live preview, the strip with the user's own picture in every effect
//! or look, and the options.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::merge::{field, swatches};
use super::panel::{self, head, number, precise};
use super::photo::PhotoDo;
use super::state::{Group, Hit, Knob, State};
use super::view::*;
use super::{art, home, presets};
use crate::engine::options::{Control, place_of};
use crate::engine::preview::{Pixels, clock};
use crate::engine::photo;
use crate::engine::studio::{self, Ask, Order, SPEEDS, Shown};
use crate::formats::{Family, Fmt, detect};
use crate::settings::{Flag, Num, Paint, Settings, Tool};
use morphite_pixels::ascii::{PALETTES, Style};
use morphite_pixels::effects::{EFFECTS, FILTERS, Kind};
use std::path::PathBuf;

/// What the two tools show and what the user chose for the open files.
pub struct Studio {
    pub playing: bool,
    /// Shows the file as it is.
    pub original: bool,
    /// The place that the user went to last, from 0 to 1. The number changes each time.
    pub seek: (u32, f64),
    /// The effects of a GIF with several of them, in their order.
    pub effects: Vec<usize>,
    /// The group of effects on the strip. 0 shows all.
    pub kind: usize,
    pub shown: Option<Shown>,
    pub problem: Option<String>,
    /// The file in every effect or look.
    pub samples: Vec<Option<Pixels>>,
    /// Where the strip is, how far it is scrolled, and how far it can go.
    pub strip: Rect,
    pub strip_at: f32,
    pub strip_room: f32,
    /// The longest side of the preview in pixels.
    limit: u32,
}

impl Default for Studio {
    fn default() -> Self {
        Studio {
            playing: true,
            original: false,
            seek: (0, 0.0),
            effects: vec![],
            kind: 0,
            shown: None,
            problem: None,
            samples: vec![],
            strip: Rect::default(),
            strip_at: 0.0,
            strip_room: 0.0,
            limit: 640,
        }
    }
}

impl Studio {
    /// Another file is selected. The chosen effects stay.
    pub fn forget(&mut self) {
        (self.shown, self.problem) = (None, None);
        self.samples.clear();
        self.go_to(0.0);
    }

    pub fn go_to(&mut self, place: f64) {
        self.seek = (self.seek.0.wrapping_add(1), place);
    }
}

/// The widths that the slider stops at.
const WIDTHS: [i32; 23] = [16, 64, 120, 160, 240, 320, 360, 400, 480, 540, 600, 640, 720, 800, 960, 1080, 1280, 1440, 1600, 1920, 2560, 3200, 4096];
/// The longest sides of a new picture in Image Editor. The last one keeps the size.
const SIDES: [i32; 14] = [256, 512, 640, 800, 1080, 1280, 1600, 1920, 2560, 3200, 3840, 5120, 6000, 0];

/// The numbers of the two tools, for their presets and for the button that resets the options.
pub const GIF_NUMS: (Num, Num) = (Num::GifShape, Num::StillLength);
pub const ASCII_NUMS: (Num, Num) = (Num::AsciiStyle, Num::AsciiFilm);
pub const GIF_FLAGS: &[Flag] = &[Flag::GifOutline, Flag::KeepSound];
pub const ASCII_FLAGS: &[Flag] = &[Flag::AsciiMelt, Flag::AsciiKeep, Flag::AsciiLevels, Flag::AsciiInvert, Flag::AsciiTrace, Flag::AsciiAnimate];
pub const GIF_PAINTS: &[Paint] = &[Paint::GifText];
pub const ASCII_PAINTS: &[Paint] = &[Paint::AsciiInk, Paint::AsciiBack];

impl State {
    /// True in the tools with a live preview: GIF Maker, ASCII Maker and Image Editor.
    pub fn studio(&self) -> bool {
        matches!(self.tool, Tool::Gif | Tool::Ascii | Tool::Photo)
    }

    /// The preview of the selected file, once it is there.
    fn stage(&self) -> Option<&Shown> {
        self.studio.shown.as_ref().filter(|s| Some(&s.path) == self.files.get(self.selected))
    }

    /// True if the selected file is a film or an animation.
    pub fn moves(&self) -> bool {
        match self.stage() {
            Some(s) => s.moves,
            None => self.files.get(self.selected).and_then(|f| detect(f)).is_some_and(|f| f.family == Family::Video),
        }
    }

    /// The seconds of the selected file.
    pub fn studio_length(&self) -> f64 {
        self.stage().map_or(0.0, |s| s.long)
    }

    pub fn studio_order(&self) -> Order {
        Order {
            range: self.options.range.filter(|_| self.files.len() == 1),
            effects: self.studio.effects.clone(),
            crop: self.photos.crop.0,
            whole: self.photo() && self.photos.cropping,
            ..Order::new(self.tool, self.settings.clone())
        }
    }

    /// The format of the new file for the selected one.
    pub fn studio_to(&self) -> Option<Fmt> {
        let file = self.files.get(self.selected).or(self.files.first())?;
        Some(if self.photo() { photo::to(&self.settings, file) } else { self.studio_order().to(self.moves()) })
    }

    /// Where the preview is, from 0 to 1.
    pub fn studio_place(&self) -> f64 {
        match self.held {
            Some((Knob::Place, part)) => f64::from(part),
            _ if self.studio.playing => self.stage().map_or(0.0, |s| s.place),
            _ => self.stage().map_or(self.studio.seek.1, |s| s.place),
        }
    }

    /// What the preview has to show now.
    pub fn studio_ask(&self) -> Option<Ask> {
        let path = self.files.get(self.selected)?.clone();
        let held = matches!(self.held, Some((Knob::Place | Knob::Option(Control::Range), _)));
        // The settings cover the preview, and the work needs all of the computer.
        let playing = self.studio.playing && !held && self.page.is_none() && self.running.is_none();
        Some(Ask { path, order: self.studio_order(), limit: self.studio.limit, playing, original: self.studio.original, seek: self.studio.seek })
    }

    /// Where the strip shows the file: at the place that the user went to, or a little after the start.
    pub fn sample_place(&self) -> f64 {
        if self.studio.seek.1 > 0.0 { self.studio.seek.1 } else { 0.35 }
    }

    /// What all pictures of the strip have in common. Only the options that change these pictures are in it.
    pub fn sample_base(&self) -> Order {
        let mut base = Settings::default();
        if self.tool == Tool::Gif {
            for num in [Num::GifShape, Num::GifShift, Num::GifFps, Num::GifSpeed, Num::GifFilter, Num::GifFilterPart, Num::GifStrength, Num::GifKey, Num::GifKeyNear, Num::GifKeySoft] {
                base.set_num(num, self.settings.num(num));
            }
        }
        if self.photo() {
            for num in [Num::PhotoTurn, Num::PhotoMirror, Num::PhotoLevel] {
                base.set_num(num, self.settings.num(num));
            }
        }
        Order { settings: base, effects: vec![], ..self.studio_order() }
    }

    /// One order for each picture on the strip.
    pub fn sample_orders(&self) -> Vec<Order> {
        let base = self.sample_base();
        let with = |settings| Order { settings, ..base.clone() };
        if self.tool == Tool::Gif {
            return (0..EFFECTS.len()).map(|i| with(base.settings.with(&[(Num::GifEffect, i as i32)], &[]))).collect();
        }
        if self.photo() {
            return (0..photo::FILTERS.len()).map(|i| with(base.settings.with(&[(Num::PhotoFilter, i as i32)], &[]))).collect();
        }
        let small = |i| {
            let mut s = studio::with_look(&base.settings, i);
            // The strip is small, so its letters are larger.
            s.set_num(Num::AsciiColumns, (s.num(Num::AsciiColumns) * 2 / 5).max(20));
            with(s)
        };
        (0..studio::LOOKS.len()).map(small).collect()
    }

    /// Several effects can be on.
    fn many(&self) -> bool {
        self.settings.num(Num::GifMany) > 0
    }

    /// The effects or the looks on the strip.
    fn on_strip(&self) -> Vec<usize> {
        if self.tool == Tool::Ascii {
            return (0..studio::LOOKS.len()).collect();
        }
        if self.photo() {
            return (0..photo::FILTERS.len()).collect();
        }
        let kind = self.studio.kind.checked_sub(1).map(|k| Kind::ALL[k]);
        (0..EFFECTS.len()).filter(|i| if *i == 0 { !self.many() } else { kind.is_none_or(|k| EFFECTS[*i].kind == k) }).collect()
    }

    fn sample_on(&self, i: usize) -> bool {
        if self.tool == Tool::Ascii {
            return studio::look(&self.settings) == studio::look(&studio::with_look(&self.settings, i));
        }
        if self.photo() {
            return self.settings.num(Num::PhotoFilter) == i as i32;
        }
        if self.many() { self.studio.effects.contains(&i) } else { self.settings.num(Num::GifEffect) == i as i32 }
    }

    /// A click on a picture of the strip.
    pub fn take_sample(&mut self, i: usize) {
        if self.tool == Tool::Ascii {
            self.settings = studio::with_look(&self.settings, i);
        } else if self.photo() {
            self.settings.set_num(Num::PhotoFilter, i as i32);
        } else if !self.many() {
            self.settings.set_num(Num::GifEffect, i as i32);
        } else if let Some(at) = self.studio.effects.iter().position(|e| *e == i) {
            self.studio.effects.remove(at);
        } else {
            self.studio.effects.push(i);
        }
    }

    /// Chooses all effects of the open group, or none at all.
    pub fn take_all(&mut self, on: bool) {
        if on {
            for i in self.on_strip() {
                if !self.studio.effects.contains(&i) {
                    self.studio.effects.push(i);
                }
            }
        } else {
            self.studio.effects.clear();
        }
    }

    /// The numbers, switches and colors of the open tool.
    fn studio_options(&self) -> ((Num, Num), &'static [Flag], &'static [Paint]) {
        if self.tool == Tool::Gif { (GIF_NUMS, GIF_FLAGS, GIF_PAINTS) } else { (ASCII_NUMS, ASCII_FLAGS, ASCII_PAINTS) }
    }

    pub fn studio_changed(&self) -> bool {
        if self.photo() {
            return self.photo_changed();
        }
        let first = Settings::default();
        let ((a, b), flags, paints) = self.studio_options();
        let texts = self.tool == Tool::Gif && (!self.settings.caption.is_empty() || self.settings.subtitles.is_some());
        self.options.range.is_some()
            || texts
            || !self.settings.num_values(a, b).eq(first.num_values(a, b))
            || flags.iter().any(|f| self.settings.on(*f) != f.first())
            || paints.iter().any(|p| self.settings.paint(*p) != p.first())
    }

    pub fn reset_studio(&mut self) {
        if self.photo() {
            return self.reset_photo();
        }
        let ((a, b), flags, paints) = self.studio_options();
        self.settings.reset_nums(a, b);
        flags.iter().for_each(|f| self.settings.set_flag(*f, f.first()));
        paints.iter().for_each(|p| self.settings.set_paint(*p, p.first()));
        if self.tool == Tool::Gif {
            (self.settings.caption, self.settings.subtitles) = Default::default();
            self.studio.effects.clear();
        }
        self.options.range = None;
    }

    /// The word for what the button makes.
    pub fn studio_verb(&self) -> String {
        let Some(to) = self.studio_to() else { return String::new() };
        if self.photo() {
            return self.photo_verb();
        }
        let n = self.files.len();
        if self.tool == Tool::Gif && self.settings.num(Num::GifMany) == 2 {
            let n = n * self.studio.effects.len().max(1);
            return if n == 1 { "Make the picture".into() } else { format!("Make {n} pictures") };
        }
        match (n, to.id) {
            (1, "txt") => "Save the text".into(),
            (1, _) => format!("Make the {}", to.name),
            (_, _) if self.tool == Tool::Ascii => format!("Make {n} files"),
            _ => format!("Make {n} {} files", to.name),
        }
    }
}

/// The stops of a slider without even steps.
pub fn stops(num: Num) -> Option<Vec<i32>> {
    match num {
        Num::GifWidth => Some(WIDTHS.to_vec()),
        Num::PhotoSide => Some(SIDES.to_vec()),
        _ => None,
    }
}

/// True for the numbers of the three tools.
pub fn owns(num: Num) -> bool {
    num as usize >= Num::GifShape as usize && num != Num::StudioFolded
}

/// The number of a slider in words.
pub fn shown(num: Num, value: i32) -> String {
    match num {
        Num::GifSpeed => format!("{}x", SPEEDS[value as usize]),
        Num::AsciiGamma => format!("{:.2}", value as f32 / 100.0),
        Num::PhotoLevel => format!("{:.1}°", value as f32 / 10.0),
        Num::PhotoSide if value == 0 => "Original".into(),
        // The sign shows the direction.
        _ if num as usize >= Num::PhotoExposure as usize && num.range().min < 0 && value > 0 => format!("+{}", num.range().show(value)),
        Num::GifCalm if value == 0 => "Off".into(),
        Num::GifTimes => format!("{value} times"),
        _ => num.range().show(value),
    }
}

/// The value for a typed number.
pub fn read(num: Num, typed: f64) -> i32 {
    match num {
        Num::GifSpeed => (0..SPEEDS.len()).min_by(|a, b| (SPEEDS[*a] - typed).abs().total_cmp(&(SPEEDS[*b] - typed).abs())).unwrap_or(2) as i32,
        Num::AsciiGamma => (typed.clamp(0.0, 100.0) * 100.0).round() as i32,
        Num::PhotoLevel => (typed.clamp(-100.0, 100.0) * 10.0).round() as i32,
        _ => num.range().read(typed),
    }
}

/// The same number as the user types it.
pub fn typed(num: Num, value: i32) -> String {
    match num {
        Num::GifSpeed => SPEEDS[value as usize].to_string(),
        Num::AsciiGamma => format!("{}", value as f32 / 100.0),
        Num::PhotoLevel => format!("{}", value as f32 / 10.0),
        _ => num.range().number(value),
    }
}

/// The middle of the window: the preview with its buttons, the strip, and the button that makes the file.
pub fn center(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let w = (area.w - 40.0).min(1500.0);
    let x = (area.x + (area.w - w) / 2.0).round();
    let top = TITLE_HEIGHT + 8.0;
    let foot = home::foot(c, s, hits, x, w);
    let all = rect(x, top, w, (foot - 16.0 - top).max(160.0));
    c.fill(all, c.t.radius, c.t.base.mix(c.t.ink, 0.03).alpha(c.t.panel));
    c.stroke(all, c.t.radius, c.t.ink(0.07));
    // A low window keeps the preview and leaves the strip out.
    let strip_h = if all.h > 380.0 { STRIP } else { 0.0 };
    let (ix, iw) = (x + 14.0, w - 28.0);
    title_row(c, s, hits, rect(ix, top + 8.0, iw, 32.0));
    let line = top + all.h - strip_h - 44.0;
    let place = rect(ix, top + 46.0, iw, (line - 8.0 - top - 46.0).max(40.0));
    if !s.large || s.settings.num(Num::PreviewOpacity) < 100 {
        view(c, s, hits, place);
    }
    buttons(c, s, hits, rect(ix, line, iw, 34.0), false);
    s.studio.strip = Rect::default();
    if strip_h > 0.0 {
        let y = line + 44.0;
        c.fill(rect(x + 1.0, y, w - 2.0, 1.0), 0.0, c.t.ink(0.07));
        strip(c, s, hits, rect(ix, y + 1.0, iw, STRIP - 1.0));
    }
}

/// The preview over the whole window.
pub fn large(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    hits.add(rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT), Hit::Modal);
    panel::preview_back(c, s);
    let ink = panel::preview_ink(c, s);
    let old = std::mem::replace(&mut c.t.ink, ink);
    super::editor::back(c, hits);
    let left = super::editor::title_at(0.0, false);
    super::merge::title(c, s, hits, rect(left, 8.0, (c.w - 190.0 - left).max(0.0), 28.0), 14.0, false);
    view(c, s, hits, rect(16.0, TITLE_HEIGHT + 4.0, c.w - 32.0, c.h - TITLE_HEIGHT - 58.0));
    let w = (c.w - 32.0).min(900.0);
    buttons(c, s, hits, rect((c.w - w) / 2.0, c.h - 44.0, w, 34.0), true);
    c.t.ink = old;
}

/// The name of the new file, its size, and the arrows to the other files.
fn title_row(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let (mut x, mut end) = (r.x, r.x + r.w);
    if s.files.len() > 1 {
        icon_button(c, hits, rect(x, r.y + 2.0, 26.0, 28.0), glyph::LEFT, 11.0, Hit::Step(-1));
        let text = format!("{} of {}", s.selected + 1, s.files.len());
        let w = c.measure(&text, Regular, 12.5) + 8.0;
        c.text(&text, rect(x + 26.0, r.y, w, r.h), Regular, 12.5, Center, c.t.ink(DIM));
        icon_button(c, hits, rect(x + 26.0 + w, r.y + 2.0, 26.0, 28.0), glyph::RIGHT, 11.0, Hit::Step(1));
        x += 26.0 + w + 26.0 + 10.0;
    }
    let items = [("Result", !s.studio.original, Hit::Original(false)), ("Original", s.studio.original, Hit::Original(true))];
    let wide = segments_width(c, &items);
    segmented(c, hits, end - wide, r.y + 1.0, &items);
    end -= wide + 14.0;
    if let Some(now) = s.stage() {
        let mut text = format!("{} x {}", now.size.0, now.size.1);
        if let Some((w, h)) = now.grid {
            text += &format!(", {w} x {h} cells");
        }
        if now.count > 1 {
            text += &format!(", {} frames", now.count);
        }
        let w = c.measure(&text, Regular, 12.5) + 4.0;
        if end - x > w + 140.0 {
            c.text(&text, rect(end - w, r.y, w, r.h), Regular, 12.5, Right, c.t.ink(DIM));
            end -= w + 14.0;
        }
    }
    super::merge::title(c, s, hits, rect(x + 4.0, r.y + 2.0, (end - x - 4.0).max(0.0), 28.0), 14.0, false);
}

/// The picture as large as possible. A click plays or stops it.
fn view(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    // More pixels than the screen has would only cost time.
    let base = (((r.w.max(r.h) * c.scale()) as u32).div_ceil(128) * 128).clamp(256, 1536);
    s.studio.limit = if s.photo() { ((base as f32 * s.lens.zoom / 256.0).ceil() as u32 * 256).min(3072) } else { base };
    if let Some(problem) = &s.studio.problem {
        return c.text(problem, r, Regular, 13.0, Center, c.t.status(WARM));
    }
    if s.photo() {
        return photo_view(c, s, hits, r);
    }
    let Some(now) = s.stage() else {
        return c.text("Making the preview...", r, Regular, 13.0, Center, c.t.ink(FAINT));
    };
    let (w, h) = (now.picture.w.max(1) as f32, now.picture.h.max(1) as f32);
    let k = (r.w / w).min(r.h / h);
    let place = rect((r.x + (r.w - w * k) / 2.0).round(), (r.y + (r.h - h * k) / 2.0).round(), (w * k).round(), (h * k).round());
    let set = &s.settings;
    if if s.tool == Tool::Gif { set.num(Num::GifKey) > 0 } else { set.num(Num::AsciiBack) == 4 } {
        checks(c, place);
    }
    c.picture_pixels(&now.picture, place, place, place, 6.0, w.max(h) <= 200.0);
    let films = now.count > 1;
    let hover = hits.add(place, if films { Hit::Play } else { Hit::Large(!s.large) });
    if films {
        let warm = c.ease_on("stage", hover || !s.studio.playing);
        if warm > 0.01 {
            let (x, y) = (place.x + place.w / 2.0, place.y + place.h / 2.0);
            c.circle(x, y, 25.0, BLACK.alpha(0.5 * warm));
            c.icon(if s.studio.playing { PAUSE } else { glyph::PLAY }, rect(x - 25.0, y - 25.0, 50.0, 50.0), 18.0, WHITE.alpha(0.95 * warm));
        }
    }
}

/// The picture of Image Editor. The wheel makes it larger, and the mouse moves it.
fn photo_view(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    let Some(now) = s.studio.shown.as_ref().filter(|n| Some(&n.path) == s.files.get(s.selected)) else {
        return c.text("Making the preview...", r, Regular, 13.0, Center, c.t.ink(FAINT));
    };
    let (w, h) = (now.picture.w.max(1) as f32, now.picture.h.max(1) as f32);
    let crops = s.photos.cropping && !s.studio.original;
    // The handles of the frame need some room.
    s.lens.arrange(if crops { r.inset(12.0, 12.0) } else { r }, w / h);
    let (place, seen) = (s.lens.place, s.lens.shown);
    if now.clear {
        checks(c, seen);
    }
    c.picture_pixels(&now.picture, place, seen, seen, if crops { 0.0 } else { 6.0 }, w.max(h) <= 200.0);
    if crops {
        super::photo::frame(c, s, hits);
    } else {
        hits.add(seen, Hit::Look);
    }
}

const PAUSE: char = '\u{E769}';

/// The squares that stand for a clear ground.
fn checks(c: &Canvas, r: Rect) {
    const CELL: f32 = 12.0;
    c.clip(r);
    c.fill(r, 0.0, Color::rgb(0xB8B8BE));
    for row in 0..(r.h / CELL).ceil() as i32 {
        for column in 0..(r.w / CELL / 2.0).ceil() as i32 {
            let x = r.x + (column * 2 + row % 2) as f32 * CELL;
            c.fill(rect(x, r.y + row as f32 * CELL, CELL, CELL), 0.0, Color::rgb(0xE6E6EA));
        }
    }
    c.unclip();
}

/// The buttons for the files, and the place in the film.
fn buttons(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, large: bool) {
    let (mut x, mut end) = (r.x, r.x + r.w);
    if !large {
        let names = if r.w > 620.0 { ["Clear list", "Add files", "Maximize"] } else { ["", "", ""] };
        end -= list_width(c, names[2]);
        list_button(c, hits, end, r.y + 2.0, glyph::EXPAND, names[2], Hit::Large(true));
        end -= 14.0;
        if s.running.is_none() {
            x += list_button(c, hits, x, r.y + 2.0, glyph::DELETE, names[0], Hit::ClearFiles) + 6.0;
            x += list_button(c, hits, x, r.y + 2.0, glyph::ADD, names[1], Hit::AddFiles) + 14.0;
        }
    }
    if s.photo() {
        let crops = s.photos.cropping;
        // A small window has the frame and the steps only.
        let small = end - x <= 250.0;
        let name = if small { "" } else if crops { "Done" } else { "Crop" };
        if end - x > 104.0 {
            // The buttons for the picture are in the middle.
            let zoom = format!("{}%", (s.lens.zoom * 100.0).round());
            let wide = list_width(c, name) + 6.0 + 68.0 + if small { 0.0 } else { 14.0 + 100.0 };
            let mut at = ((x + end - wide) / 2.0).max(x);
            at += list_button(c, hits, at, r.y + 2.0, if crops { glyph::CHECK } else { '\u{E7A8}' }, name, Hit::Photo(PhotoDo::Crop(!crops))) + 6.0;
            for (icon, again) in [('\u{E7A7}', false), ('\u{E7A6}', true)] {
                let b = rect(at, r.y + 2.0, 32.0, 30.0);
                if s.photo_steps(again) && s.running.is_none() {
                    icon_button(c, hits, b, icon, 13.0, Hit::Photo(PhotoDo::Undo(again)));
                } else {
                    c.icon(icon, b, 13.0, c.t.ink(0.2));
                }
                at += 34.0;
            }
            if !crops && !small {
                at += 14.0;
                icon_button(c, hits, rect(at, r.y + 2.0, 28.0, 30.0), '\u{E738}', 11.0, Hit::LookZoom(-1));
                let b = rect(at + 28.0, r.y + 2.0, 44.0, 30.0);
                let hover = hits.add(b, Hit::LookZoom(0));
                c.text(&zoom, b, Regular, 12.5, Center, c.t.ink(if hover { TEXT } else { DIM }));
                icon_button(c, hits, rect(at + 72.0, r.y + 2.0, 28.0, 30.0), glyph::ADD, 11.0, Hit::LookZoom(1));
            }
        }
        return;
    }
    let Some(now) = s.stage().filter(|n| n.count > 1 && end - x > 150.0) else { return };
    let b = rect(x, r.y + 3.0, 36.0, 28.0);
    let hover = hits.add(b, Hit::Play);
    let k = if hover { 1.4 } else { 1.0 };
    c.fill(b, small_radius(c), if s.studio.playing { c.t.accent.alpha(0.28 * k) } else { c.t.ink(0.075 * k) });
    c.icon(if s.studio.playing { PAUSE } else { glyph::PLAY }, b, 12.0, c.t.ink(TEXT));
    x += 52.0;
    let part = s.studio_place();
    let text = format!("{} of {}", clock(part * now.seconds), clock(now.seconds));
    let w = c.measure(&text, Regular, 12.0) + 8.0;
    c.text(&text, rect(end - w, r.y, w, r.h), Regular, 12.0, Right, c.t.ink(DIM));
    panel::slider(c, hits, s, rect(x, r.y + 15.0, (end - w - 14.0 - x).max(20.0), 4.0), &[part as f32], 0, Knob::Place);
}

/// The height of the strip, and the size of its pictures.
const STRIP: f32 = 142.0;
const TILE: (f32, f32) = (98.0, 64.0);
const GAP: f32 = 8.0;

/// The user's own picture in every effect or look. A click takes one.
fn strip(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    let mut end = r.x + r.w;
    if s.tool == Tool::Gif {
        if s.many() {
            // The buttons for several effects.
            for (text, hit) in [("Clear", Hit::Effects(false)), ("Choose all", Hit::Effects(true))] {
                end -= button(c, hits, end, r.y + 9.0, text, hit) + 6.0;
            }
            let text = format!("{} chosen", s.studio.effects.len());
            let w = c.measure(&text, Regular, 12.5) + 8.0;
            c.text(&text, rect(end - w, r.y + 9.0, w, 30.0), Regular, 12.5, Right, c.t.ink(DIM));
            end -= w + 10.0;
        }
        let mut items = vec![("All", s.studio.kind == 0, Hit::Kind(0))];
        items.extend(Kind::ALL.iter().enumerate().map(|(i, k)| (k.name(), s.studio.kind == i + 1, Hit::Kind(i + 1))));
        while items.len() > 1 && segments_width(c, &items) > end - r.x {
            items.pop();
        }
        segmented(c, hits, r.x, r.y + 9.0, &items);
    } else {
        let (title, about) = if s.photo() { ("Filters", "Your sliders work together with the filter") } else { ("Looks", "A click sets all options of a look") };
        c.text(title, rect(r.x + 2.0, r.y + 8.0, 80.0, 30.0), Medium, 13.5, Left, c.t.ink(TEXT));
        c.text(about, rect(r.x + 60.0, r.y + 8.0, r.w - 60.0, 30.0), Regular, 12.0, Left, c.t.ink(FAINT + 0.06));
    }
    let area = rect(r.x - 4.0, r.y + 44.0, r.w + 8.0, TILE.1 + 24.0);
    let list = s.on_strip();
    let content = list.len() as f32 * (TILE.0 + GAP) - GAP + 8.0;
    s.studio.strip = area;
    s.studio.strip_room = (content - area.w).max(0.0);
    s.studio.strip_at = s.studio.strip_at.clamp(0.0, s.studio.strip_room);
    c.clip(area);
    for (n, i) in list.into_iter().enumerate() {
        let t = rect(area.x + 4.0 + n as f32 * (TILE.0 + GAP) - s.studio.strip_at, area.y + 3.0, TILE.0, TILE.1);
        if t.x + t.w < area.x || t.x > area.x + area.w {
            continue;
        }
        let name = match s.tool {
            Tool::Ascii => studio::LOOKS[i].0,
            Tool::Photo => photo::FILTERS[i].name,
            _ => EFFECTS[i].name,
        };
        let on = s.sample_on(i);
        // A tile at the edge only reacts where it is visible.
        let left = t.x.max(area.x);
        let hover = hits.add(rect(left, t.y, (t.x + t.w).min(area.x + area.w) - left, t.h + 20.0), Hit::Sample(i));
        let (warm, lit) = (c.ease_on(("sample", i, "warm"), hover), c.ease_on(("sample", i), on));
        c.fill(t, 7.0, c.t.ink(0.06));
        if let Some(Some(p)) = s.studio.samples.get(i) {
            let k = (t.w / p.w.max(1) as f32).max(t.h / p.h.max(1) as f32);
            let (w, h) = (p.w as f32 * k, p.h as f32 * k);
            c.picture_pixels(p, rect(t.x + (t.w - w) / 2.0, t.y + (t.h - h) / 2.0, w, h), t, t, 7.0, false);
        }
        c.stroke(t, 7.0, c.t.ink(0.10 + 0.25 * warm).blend(c.t.accent.alpha(1.0), lit));
        if on {
            c.stroke(t.inset(-1.0, -1.0), 8.0, c.t.accent.alpha(1.0));
            // The place among several effects.
            if s.many() && s.tool == Tool::Gif
                && let Some(at) = s.studio.effects.iter().position(|e| *e == i)
            {
                c.circle(t.x + 13.0, t.y + 13.0, 9.0, c.t.accent.alpha(1.0));
                c.text(&(at + 1).to_string(), rect(t.x + 1.0, t.y + 3.0, 24.0, 20.0), Medium, 11.0, Center, c.t.accent.contrast());
            }
        }
        c.text(name, rect(t.x - 2.0, t.y + t.h + 2.0, t.w + 4.0, 18.0), if on { Medium } else { Regular }, 11.5, Center, c.t.ink(if on || hover { TEXT } else { DIM }));
    }
    c.unclip();
    if s.studio.strip_room > 0.0 {
        let part = area.w / content;
        let at = area.x + s.studio.strip_at / content * area.w;
        c.fill(rect(at, area.y + area.h + 1.0, area.w * part, 3.0), 1.5, c.t.ink(0.16));
    }
}

/// An option.
pub enum Row {
    Slide(&'static str, Num),
    /// One of a few names.
    Pick(&'static str, Num, &'static [&'static str]),
    Cards(&'static str, Num, &'static [&'static str]),
    Switch(Flag, char, &'static str, &'static str),
    Color(&'static str, Paint, &'static [u32]),
    /// The part of the file.
    Range,
    /// A text field with its hint.
    Text(&'static str, &'static str, Knob),
    Subtitles,
    Palettes,
    Note(&'static str),
    /// Buttons next to each other, with a name above them.
    Acts(&'static str, Vec<(&'static str, bool, Hit)>),
}

const TEXT_COLORS: &[u32] = &[0xFFFFFF, 0x000000, 0xFFE14D, 0xFF5A5F, 0x4DD0FF];
const INK_COLORS: &[u32] = &[0xF4F4F7, 0x1B1B1F, 0x4ADE80, 0xFFB020, 0x7FD4E8, 0xF472B6];
const GROUND_COLORS: &[u32] = &[0x0D0D12, 0x14213D, 0x3B0A2A, 0x0B3D2E, 0xFFFFFF];
/// The styles in the order of `Style::ALL`.
const STYLES: [&str; 14] = ["Classic", "Detailed", "Shades", "Letter tiles", "Sparse", "Binary", "Braille", "Dots", "Dither", "Bricks", "Particles", "Film", "Drift", "Custom"];

pub type Section = (Group, &'static str, String, Vec<Row>);

/// The options that have an effect now, in their sections. A closed section shows the text next to its title.
fn sections(s: &State) -> Vec<Section> {
    use Row::*;
    if s.photo() {
        return super::photo::sections(s);
    }
    let set = &s.settings;
    let num = |n: Num| set.num(n);
    let moves = s.moves();
    let part = || match (s.files.len(), s.options.range) {
        (1, Some((a, b))) => format!("{} to {}", precise(a), precise(b)),
        _ => "All".into(),
    };
    let time = |also: bool| match moves {
        true if s.files.len() > 1 => Some((Group::Part, "Part", part(), vec![Note("A part can be chosen for one file at a time")])),
        true => Some((Group::Part, "Part", part(), vec![Range])),
        false => also.then(|| (Group::Part, "Length", shown(Num::StillLength, num(Num::StillLength)), vec![Slide("Seconds", Num::StillLength)])),
    };
    let to = s.studio_to().map_or("", |t| t.id);
    if s.tool == Tool::Gif {
        let stills = num(Num::GifMany) == 2;
        let mut size = vec![Cards("Shape", Num::GifShape, &["Original", "Square", "Portrait", "Landscape"])];
        if num(Num::GifShape) > 0 {
            size.push(Slide("Position of the part", Num::GifShift));
        }
        size.push(Slide("Width", Num::GifWidth));
        let mut rows = vec![];
        rows.extend(time(true).filter(|_| !stills));
        rows.push((Group::Size, "Size", format!("{} px", num(Num::GifWidth)), size));
        if !stills {
            let mut motion = vec![
                Slide("Frames per second", Num::GifFps),
                Pick("Leave out frames", Num::GifSkip, &["None", "Every 2nd", "2 of 3"]),
            ];
            if moves {
                motion.push(Slide("Speed", Num::GifSpeed));
                motion.push(Cards("Direction", Num::GifMotion, &["Forward", "Backward", "Both ways"]));
            }
            if to != "mp4" {
                motion.push(Pick("Play it", Num::GifLoop, &["Forever", "Once", "Several times"]));
                if num(Num::GifLoop) == 2 {
                    motion.push(Slide("How often", Num::GifTimes));
                }
            }
            rows.push((Group::Motion, "Motion", format!("{} fps, {}", num(Num::GifFps), shown(Num::GifSpeed, num(Num::GifSpeed))), motion));
        }
        let mut look = vec![Pick("Use", Num::GifMany, &["One effect", "Several in one file", "One picture each"])];
        let effect = match num(Num::GifMany) {
            0 => EFFECTS[num(Num::GifEffect) as usize].name.to_string(),
            _ => format!("{} effects", s.studio.effects.len()),
        };
        if num(Num::GifMany) > 0 && s.studio.effects.is_empty() {
            look.push(Note("Choose the effects below the preview. They play in the order of your clicks."));
        }
        if num(Num::GifMany) == 1 {
            look.push(Slide("Time for each effect", Num::GifEach));
        }
        if num(Num::GifEffect) > 0 || num(Num::GifMany) > 0 {
            look.push(Slide("Strength", Num::GifStrength));
        }
        look.push(Pick("Filter", Num::GifFilter, &FILTERS));
        if num(Num::GifFilter) > 0 {
            look.push(Slide("Strength of the filter", Num::GifFilterPart));
        }
        rows.push((Group::Effects, "Effects", effect, look));
        let mut text = vec![Text("Caption", "Write something", Knob::Caption)];
        if !set.caption.is_empty() || s.edit.as_ref().is_some_and(|e| e.knob == Knob::Caption) {
            text.extend([
                Slide("Size", Num::GifTextSize),
                Pick("Font", Num::GifTextFont, &["Bold", "Impact", "Typewriter"]),
                Pick("Place", Num::GifTextPlace, &["Top", "Middle", "Bottom"]),
                Pick("Motion", Num::GifTextMove, &["Still", "Runs", "Rises", "Fades", "Blinks"]),
                Color("Color", Paint::GifText, TEXT_COLORS),
                Switch(Flag::GifOutline, '\u{E8D2}', "Dark edge", "Keeps the text easy to read"),
            ]);
        }
        if moves {
            text.push(Subtitles);
        }
        rows.push((Group::Text, "Text", set.caption.clone(), text));
        const KEYS: &[&str] = &["Off", "Green", "Blue", "Magenta", "White"];
        let mut key = vec![Pick("Color that becomes clear", Num::GifKey, KEYS)];
        if num(Num::GifKey) > 0 {
            key.extend([Slide("Similar colors", Num::GifKeyNear), Slide("Soft edge", Num::GifKeySoft)]);
            if to == "mp4" {
                key.push(Note("An MP4 cannot be clear, so the background becomes black."));
            }
        }
        rows.push((Group::Key, "Clear background", KEYS[num(Num::GifKey) as usize].into(), key));
        if to == "gif" {
            rows.push((Group::Colors, "Colors", num(Num::GifColors).to_string(), vec![
                Slide("Most colors", Num::GifColors),
                Pick("Choose them for", Num::GifPalette, &["Whole GIF", "Each frame", "Fixed"]),
                Pick("Dots between colors", Num::GifDither, &["Fine", "Soft", "Pattern", "None"]),
                Slide("Ignore small changes", Num::GifCalm),
            ]));
        }
        if !stills {
            let mut file = vec![Pick("Format", Num::GifFormat, &["GIF", "MP4", "WebP"])];
            if to == "mp4" && moves {
                file.push(Switch(Flag::KeepSound, glyph::VOLUME, "Keep the sound", "Forward, up to 4x, and with one effect"));
            }
            rows.push((Group::Output, "New file", to.to_uppercase(), file));
        }
        return rows;
    }

    let style = Style::ALL[num(Num::AsciiStyle) as usize];
    let animate = set.on(Flag::AsciiAnimate);
    let mut rows = vec![];
    let mut look = vec![Pick("", Num::AsciiStyle, &STYLES)];
    match style {
        Style::Dither => look.push(Pick("Pattern", Num::AsciiPattern, &["Fine", "Large", "Noise"])),
        Style::Custom => look.push(Text("Letters, from light to dark", " .:-=+*#%@", Knob::Letters)),
        _ => {}
    }
    if style != Style::Film {
        look.push(Slide("Columns", Num::AsciiColumns));
    }
    if style.typed() || style == Style::Tiles {
        look.push(Pick("Font", Num::AsciiFont, &["Consolas", "Courier", "Cascadia"]));
    }
    if style.typed() {
        look.push(Slide("Width of a letter", Num::AsciiSpacing));
    }
    if style.shaped() {
        look.extend([Slide("Gap", Num::AsciiGap), Slide("Soft edges", Num::AsciiSoft)]);
        // Dots are always round.
        if !matches!(style, Style::Dots | Style::Braille) {
            look.push(Slide("Round corners", Num::AsciiRound));
        }
    }
    match style {
        Style::Tiles => look.extend([
            Pick("Color of the letters", Num::AsciiLetter, &["Auto", "White", "Black"]),
            Slide("Tiles in color", Num::AsciiColored),
            Slide("Contrast of the letters", Num::AsciiOpposite),
        ]),
        Style::Particles => look.extend([
            Slide("Amount", Num::AsciiAmount),
            Slide("Flow", Num::AsciiFlow),
            Slide("Splash", Num::AsciiSplash),
            Slide("Gather", Num::AsciiGather),
            Slide("Depth", Num::AsciiDepth),
            Switch(Flag::AsciiMelt, '\u{E74B}', "Melt", "Some particles sink"),
        ]),
        Style::Film => look.extend([
            Slide("Film grain", Num::AsciiFilmGrain),
            Slide("Glow", Num::AsciiFilmGlow),
            Slide("Blur", Num::AsciiFilmBlur),
            Slide("Color fringe", Num::AsciiFilmFringe),
            Slide("Warmth", Num::AsciiFilmWarmth),
        ]),
        Style::Drift => look.extend([
            Slide("Amount", Num::AsciiDrift),
            Slide("Distance", Num::AsciiDistance),
            Slide("Direction", Num::AsciiDirection),
            Slide("Shimmer", Num::AsciiShimmer),
            Slide("Pixel size", Num::AsciiPixel),
        ]),
        _ => {}
    }
    rows.push((Group::Style, "Style", STYLES[style as usize].into(), look));

    const COLORS: &[&str] = &["One color", "Original", "Palette"];
    const GROUNDS: &[&str] = &["Dark", "Black", "Paper", "Own color", "Clear"];
    let mut color = vec![];
    if style != Style::Film {
        color.push(Pick("", Num::AsciiColor, COLORS));
        match num(Num::AsciiColor) {
            0 => color.push(Color("Color", Paint::AsciiInk, INK_COLORS)),
            2 => color.push(Palettes),
            _ => {}
        }
    }
    color.push(Slide("Stronger colors", Num::AsciiBoost));
    color.push(Pick("Background", Num::AsciiBack, GROUNDS));
    if num(Num::AsciiBack) == 3 {
        color.push(Color("Background color", Paint::AsciiBack, GROUND_COLORS));
    }
    rows.push((Group::Ink, "Color", COLORS[num(Num::AsciiColor) as usize].into(), color));

    let mut tone = vec![
        Slide("Brightness", Num::AsciiBright),
        Slide("Contrast", Num::AsciiContrast),
        Slide("Gamma", Num::AsciiGamma),
        Slide("Hide shadows", Num::AsciiShadows),
    ];
    if style.cells() {
        tone.push(Slide("Irregular", Num::AsciiRough));
    }
    tone.push(Switch(Flag::AsciiLevels, '\u{E9E9}', "Auto levels", "Uses the full range of light"));
    tone.push(Switch(Flag::AsciiInvert, '\u{E793}', "Invert", ""));
    rows.push((Group::Tone, "Light", String::new(), tone));

    if style != Style::Film {
        let mut keep = vec![Switch(Flag::AsciiKeep, '\u{E8B9}', "Keep the picture below", "")];
        if set.on(Flag::AsciiKeep) {
            keep.push(Slide("Picture", Num::AsciiVisible));
            keep.push(Pick("Mix", Num::AsciiBlend, &["Normal", "Overlay", "Soft light", "Screen", "Multiply"]));
        }
        keep.extend([Slide("Letters", Num::AsciiOpacity), Slide("Fade in shadows", Num::AsciiFade)]);
        rows.push((Group::Below, "On the picture", if set.on(Flag::AsciiKeep) { "On" } else { "Off" }.into(), keep));
    }
    if style.typed() || matches!(style, Style::Tiles | Style::Bricks | Style::Dots | Style::Shades) {
        let mut trace = vec![Switch(Flag::AsciiTrace, '\u{E7A8}', "Follow the edges", "Lines trace the shapes")];
        if set.on(Flag::AsciiTrace) {
            trace.extend([Slide("Strength", Num::AsciiEdges), Slide("Smooth", Num::AsciiSmooth)]);
        }
        rows.push((Group::Trace, "Edges", if set.on(Flag::AsciiTrace) { "On" } else { "Off" }.into(), trace));
    }
    let mut extra = vec![Switch(Flag::AsciiAnimate, glyph::PLAY, "Animate", "A picture becomes a video")];
    extra.extend([
        Slide("Glow", Num::AsciiBloom),
        Slide("Scan lines", Num::AsciiLines),
        Slide("Curved screen", Num::AsciiCurve),
        Slide("Color fringe", Num::AsciiFringe),
        Slide("Dark corners", Num::AsciiVignette),
        Slide("Grain", Num::AsciiGrain),
    ]);
    if animate || moves {
        extra.extend([Slide("Flicker", Num::AsciiFlicker), Slide("Twinkle", Num::AsciiTwinkle)]);
    }
    rows.push((Group::Extra, "Effects", if animate { "Animated" } else { "" }.into(), extra));
    rows.extend(time(animate));
    let mut file = vec![];
    if moves || animate {
        file.push(Pick("Format", Num::AsciiFilm, &["MP4", "GIF", "WebP"]));
    } else {
        file.push(Pick("Format", Num::AsciiStill, if style.text() { &["PNG", "JPG", "WebP", "Text"] } else { &["PNG", "JPG", "WebP"] }));
    }
    if to != "txt" {
        file.push(Pick("Shorter side", Num::AsciiSize, &["As the file", "720 px", "1080 px", "4K"]));
    }
    if moves || animate {
        file.push(Slide("Frames per second", Num::AsciiFps));
    }
    if moves && to == "mp4" {
        file.push(Switch(Flag::KeepSound, glyph::VOLUME, "Keep the sound", ""));
    }
    rows.push((Group::Output, "New file", to.to_uppercase(), file));
    rows
}

/// The options at the right side of the window, with the presets below them.
pub fn options(c: &mut Canvas, s: &mut State, hits: &mut Hits, all: Rect, covered: f32) {
    s.panel_area = all;
    c.fill(all, 0.0, c.t.base.mix(c.t.ink, 0.05).alpha(c.t.panel));
    if c.t.borders {
        c.fill(rect(all.x, all.y, 1.0, all.h), 0.0, c.t.ink(0.11));
    }
    c.text("Options", rect(all.x + 16.0, 8.0, 90.0, 28.0), Medium, 14.0, Left, c.t.ink(TEXT));
    let mut area = rect(all.x, TITLE_HEIGHT, all.w, (all.h - TITLE_HEIGHT - covered).max(1.0));
    if presets::has_footer(s) {
        area.h = (area.h - presets::FOOTER).max(1.0);
        presets::footer(c, s, hits, rect(area.x, area.y + area.h, area.w, presets::FOOTER));
    }
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    let top = area.y - s.panel_scroll;
    let mut y = top;
    if s.files.len() > 1 && s.photo() {
        c.text("The changes are for the open picture", rect(x, y + 6.0, w, 22.0), Regular, 12.0, Left, c.t.ink(FAINT + 0.08));
        y += 34.0;
        let all = format!("Use light and colors on all {} files", s.files.len());
        y += choices(c, hits, x, y, w, &[(&all, false, Hit::Photo(PhotoDo::All))]) + 8.0;
    } else if s.files.len() > 1 {
        let text = format!("These options are for all {} files", s.files.len());
        c.text(&text, rect(x, y + 6.0, w, 22.0), Regular, 12.0, Left, c.t.ink(FAINT + 0.08));
        y += 36.0;
    }
    for (group, title, inside, rows) in sections(s) {
        if head(c, s, hits, x, &mut y, w, group, title, &inside) {
            for item in rows {
                y += row(c, s, hits, x, y, w, &item);
            }
        }
    }
    panel::finish_panel(c, s, hits, area, top, y);
}

/// Draws an option. Returns its height with the space below.
fn row(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, item: &Row) -> f32 {
    let label = |c: &mut Canvas, text: &str| c.text(text, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    match item {
        Row::Slide(name, num) => {
            let (range, value) = (num.range(), s.settings.num(*num));
            let (part, steps) = match stops(*num) {
                Some(list) => {
                    let list: Vec<u32> = list.into_iter().map(|v| v as u32).collect();
                    (place_of(&list, value as u32), 0)
                }
                None => ((value - range.min) as f32 / (range.max - range.min) as f32, if range.steps() <= 12 { range.steps() } else { 0 }),
            };
            // Many options are below each other, so their drawings are low.
            art::named(c, s, hits, x, y, w, name, &shown(*num, value), part, steps, art::LOW, Knob::Num(*num))
        }
        Row::Pick(name, num, names) => {
            let now = s.settings.num(*num).min(names.len() as i32 - 1);
            let items: Vec<_> = names.iter().enumerate().map(|(i, n)| (*n, now == i as i32, Hit::Set(*num, i as i32))).collect();
            let from = if name.is_empty() { 0.0 } else { 26.0 };
            label(c, name);
            from + choices(c, hits, x, y + from, w, &items) + 14.0
        }
        Row::Cards(name, num, names) => {
            label(c, name);
            let now = s.settings.num(*num);
            let items: Vec<_> = names.iter().enumerate().map(|(i, t)| (i, *t, now == i as i32, Hit::Set(*num, i as i32))).collect();
            26.0 + art::cards(c, hits, x, y + 26.0, w, *num, &items) + 13.0
        }
        Row::Switch(flag, icon, name, about) => art::switch(c, hits, x, y, w, *icon, name, about, s.settings.on(*flag), Hit::Toggle(*flag)) + 10.0,
        Row::Color(name, paint, colors) => {
            label(c, name);
            27.0 + swatches(c, s, hits, x, y + 27.0, w, colors, s.settings.paint(*paint), |color| Hit::Paint(*paint, color), Hit::PickPaint(*paint)) + 12.0
        }
        Row::Range => {
            let last = s.studio_length();
            if last <= 0.1 {
                return 0.0;
            }
            let knob = Knob::Option(Control::Range);
            let (a, b) = s.options.range.unwrap_or((0.0, last));
            c.text("From", rect(x, y + 1.0, w, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
            let used = number(c, hits, s, x + w, y + 1.0, &precise(b), knob, true);
            c.text("to", rect(x + w - used - 22.0, y + 1.0, 20.0, 24.0), Regular, 12.0, Center, c.t.ink(FAINT));
            number(c, hits, s, x + w - used - 24.0, y + 1.0, &precise(a), knob, false);
            art::trim(c, hits, s, rect(x, y + 31.0, w, art::DRAWN), [(a / last) as f32, (b / last) as f32], 0, None, knob);
            31.0 + art::DRAWN + 14.0
        }
        Row::Text(name, hint, knob) => {
            label(c, name);
            let text = if *knob == Knob::Caption { &s.settings.caption } else { &s.settings.letters };
            field(c, s, hits, rect(x, y + 26.0, w, 32.0), text, hint, *knob);
            26.0 + 32.0 + 14.0
        }
        Row::Subtitles => {
            label(c, "Subtitles");
            let name = s.settings.subtitles.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            let r = rect(x, y + 26.0, w, 32.0);
            let hover = hits.add(r, Hit::PickLines);
            c.fill(r, small_radius(c), c.t.ink(if hover { 0.12 } else { 0.06 }));
            let ink = c.t.ink(if name.is_some() { TEXT } else { DIM });
            c.text(name.as_deref().unwrap_or("Choose an SRT, VTT or ASS file"), rect(r.x + 10.0, r.y, r.w - if name.is_some() { 44.0 } else { 20.0 }, r.h), Regular, 12.5, Left, ink);
            if name.is_some() {
                icon_button(c, hits, rect(r.x + r.w - 32.0, r.y + 1.0, 30.0, 30.0), glyph::REMOVE, 10.0, Hit::DropLines);
            }
            26.0 + 32.0 + 14.0
        }
        Row::Palettes => {
            let now = s.settings.num(Num::AsciiPalette) as usize;
            label(c, "Palette");
            c.text(PALETTES[now].0, rect(x, y, w, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
            let wide = (w - 3.0 * 7.0) / 4.0;
            for (i, (_, colors)) in PALETTES.iter().enumerate() {
                let r = rect(x + (i % 4) as f32 * (wide + 7.0), y + 27.0 + (i / 4) as f32 * 35.0, wide, 28.0);
                let hit = Hit::Set(Num::AsciiPalette, i as i32);
                let hover = hits.add(r, hit);
                // The ends stay round.
                for (k, color) in colors.iter().enumerate() {
                    let part = r.w / colors.len() as f32;
                    c.clip(rect(r.x + k as f32 * part, r.y, part + 0.5, r.h));
                    c.fill(r, 6.0, Color::rgb(*color));
                    c.unclip();
                }
                if i == now || hover {
                    c.stroke(r.inset(-2.0, -2.0), 8.0, if i == now { c.t.accent.alpha(1.0) } else { c.t.ink(0.4) });
                }
            }
            27.0 + 2.0 * 35.0 + 8.0
        }
        Row::Acts(name, items) => {
            let from = if name.is_empty() { 0.0 } else { 26.0 };
            label(c, name);
            from + choices(c, hits, x, y + from, w, items) + 14.0
        }
        Row::Note(text) => {
            let h = c.paragraph_height(text, w, 12.0);
            c.paragraph(text, rect(x, y, w, h + 4.0), 12.0, c.t.ink(FAINT + 0.08));
            h + 14.0
        }
    }
}

/// The subtitles among dropped files, and the other files.
pub fn part_lines(files: Vec<PathBuf>) -> (Option<PathBuf>, Vec<PathBuf>) {
    let lines = |f: &PathBuf| f.extension().is_some_and(|e| ["srt", "vtt", "ass"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    let (mut subtitles, other): (Vec<_>, Vec<_>) = files.into_iter().partition(lines);
    (subtitles.pop(), other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(tool: Tool) -> State {
        let mut s = State::new(Settings::default());
        s.set_tool(tool);
        s.set_files(vec!["a.png".into()]);
        s
    }

    #[test]
    fn the_strip_chooses_one_or_several_effects() {
        let mut s = with(Tool::Gif);
        s.take_sample(5);
        s.take_sample(7);
        assert_eq!(s.settings.num(Num::GifEffect), 7);
        s.settings.set_num(Num::GifMany, 1);
        [3, 9, 3, 4].into_iter().for_each(|i| s.take_sample(i));
        assert_eq!(s.studio.effects, [9, 4]);
        s.studio.kind = 2;
        s.take_all(true);
        assert!(s.studio.effects.starts_with(&[9, 4]) && s.studio.effects[2..].iter().all(|i| EFFECTS[*i].kind == Kind::ALL[1]));
        s.reset_studio();
        assert!(s.studio.effects.is_empty() && !s.studio_changed());
    }

    #[test]
    fn a_look_sets_everything_and_shows_as_chosen() {
        let mut s = with(Tool::Ascii);
        for i in 0..studio::LOOKS.len() {
            s.take_sample(i);
            assert_eq!((0..studio::LOOKS.len()).filter(|k| s.sample_on(*k)).collect::<Vec<_>>(), [i]);
        }
        assert_eq!(STYLES, Style::ALL.map(Style::name));
        assert_eq!(s.sample_orders().len(), 20);
    }

    #[test]
    fn numbers_read_as_they_show() {
        for num in [Num::GifSpeed, Num::AsciiGamma, Num::PhotoLevel, Num::PhotoHue, Num::StillLength, Num::GifEach, Num::AsciiBright, Num::GifWidth] {
            for value in [num.range().min, num.range().max] {
                assert_eq!(read(num, typed(num, value).parse().unwrap()), value, "{}", num.range().key);
            }
        }
        assert_eq!((shown(Num::GifSpeed, 3), shown(Num::AsciiGamma, 100)), ("1.5x".into(), "1.00".into()));
    }

    #[test]
    fn subtitles_are_no_files() {
        let (lines, files) = part_lines(vec!["a.mp4".into(), "b.SRT".into()]);
        assert_eq!((lines, files), (Some("b.SRT".into()), vec!["a.mp4".into()]));
    }
}
