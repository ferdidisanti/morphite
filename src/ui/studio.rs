//! The screens of GIF Maker, ASCII Maker and Image Editor: the live preview, the strip with the user's own picture in every effect
//! or look, and the options.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::merge::{field, swatches};
use super::panel::{self, head, number, precise};
use super::photo::PhotoDo;
use super::state::{Group, Hit, Knob, State};
use super::view::*;
use super::{art, home};
use super::loader::Want;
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
    /// The open tab of the options, for each of the three tools.
    pub tabs: [usize; 3],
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
            tabs: [0; 3],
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

/// The place of the tab with the frame.
const CROP: usize = 3;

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

    /// The names of the tabs in the options, and the open one.
    pub fn studio_tabs(&self) -> (&'static [&'static str], usize) {
        match self.tool {
            Tool::Gif => (&["Effects", "Text", "Motion", "Picture", "File"], self.studio.tabs[0]),
            Tool::Ascii => (&["Style", "Color", "Light", "Effects", "File"], self.studio.tabs[1]),
            _ => (&["Light", "Color", "Effects", "Crop", "File"], self.studio.tabs[2]),
        }
    }

    pub fn open_tab(&mut self, i: usize) {
        let tool = match self.tool {
            Tool::Gif => 0,
            Tool::Ascii => 1,
            _ => 2,
        };
        self.studio.tabs[tool] = i;
        self.editor.options_at = 0.0;
        if self.crops() {
            self.studio.original = false;
        }
        // The frame needs the whole picture.
        self.lens.zoom = 1.0;
    }

    /// True while the frame that chooses a part of the picture is on screen.
    pub fn crops(&self) -> bool {
        self.photo() && self.large && self.studio.tabs[2] == CROP && !self.studio.original
    }

    /// GIF Maker makes one picture for each effect.
    fn stills(&self) -> bool {
        self.tool == Tool::Gif && self.settings.num(Num::GifMany) == 2
    }

    /// The new file has clear parts.
    fn see_through(&self) -> bool {
        match self.tool {
            Tool::Gif => self.settings.num(Num::GifKey) > 0,
            Tool::Ascii => self.settings.num(Num::AsciiBack) == 4,
            _ => false,
        }
    }

    /// The preview of the selected file, once it is there.
    pub fn stage(&self) -> Option<&Shown> {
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
            whole: self.crops(),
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
        let playing = self.studio.playing && self.large && !held && self.page.is_none() && self.running.is_none();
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

    /// The words on the same button in the editor.
    pub fn studio_export(&self) -> String {
        match self.studio_to() {
            Some(to) if self.files.len() == 1 && !self.stills() => format!("Export as {}", to.name),
            Some(_) if self.stills() => self.studio_verb(),
            _ => format!("Export {} files", self.files.len()),
        }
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

/// The editor without its options: the preview, the row below it, the part of the film and the strip.
pub fn editor(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    // A low window keeps the picture. The strip goes first, then the part.
    let strip_h = if s.settings.on(Flag::EditorPages) && area.h > 470.0 && !s.crops() { STRIP } else { 0.0 };
    let band_h = if s.moves() && s.files.len() == 1 && s.studio_length() > 0.1 && !s.stills() && area.h > 330.0 { BAND } else { 0.0 };
    let low = PLAYER + band_h + strip_h;
    view(c, s, hits, rect(area.x + 24.0, area.y + 14.0, area.w - 48.0, (area.h - low - 24.0).max(40.0)));
    let mut y = area.y + area.h - low;
    // A click next to a button must not close the editor.
    hits.add(rect(area.x, y, area.w, low), Hit::Modal);
    c.fill(rect(area.x, y, area.w, low), 0.0, c.t.base.mix(c.t.ink, 0.05).alpha(1.0));
    c.fill(rect(area.x, y, area.w, 1.0), 0.0, c.t.ink(0.10));
    player(c, s, hits, rect(area.x + 14.0, y + 6.0, area.w - 28.0, 34.0));
    y += PLAYER;
    if band_h > 0.0 {
        band(c, s, hits, rect(area.x + 14.0, y, area.w - 28.0, band_h - 8.0));
        y += band_h;
    }
    s.studio.strip = Rect::default();
    if strip_h > 0.0 {
        c.fill(rect(area.x, y, area.w, 1.0), 0.0, c.t.ink(0.07));
        strip(c, s, hits, rect(area.x + 14.0, y + 1.0, area.w - 28.0, STRIP - 1.0));
    }
}

/// The small picture in the details. A click opens the editor.
pub fn small(c: &mut Canvas, s: &mut State, r: Rect) {
    s.studio.limit = 640;
    if let Some(problem) = &s.studio.problem {
        return c.text(problem, r, Regular, 12.0, Center, c.t.status(WARM));
    }
    let Some(now) = s.stage() else {
        return c.text("Making the preview...", r, Regular, 12.0, Center, c.t.ink(FAINT));
    };
    let (w, h) = (now.picture.w.max(1) as f32, now.picture.h.max(1) as f32);
    let k = (r.w / w).min(r.h / h);
    let place = rect(r.x + (r.w - w * k) / 2.0, r.y + (r.h - h * k) / 2.0, w * k, h * k);
    if s.see_through() || now.clear {
        checks(c, place);
    }
    c.picture_pixels(&now.picture, place, place, place, small_radius(c), w.max(h) <= 200.0);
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
    if s.see_through() {
        checks(c, place);
    }
    c.picture_pixels(&now.picture, place, place, place, 6.0, w.max(h) <= 200.0);
    let films = now.count > 1;
    let hover = hits.add(place, if films { Hit::Play } else { Hit::Modal });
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
    let crops = s.crops();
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

/// The height of the row below the preview, and of the part of the film.
const PLAYER: f32 = 46.0;
const BAND: f32 = 54.0;

/// The row below the preview: the steps back or the film, the other files, the zoom, and the file as it was.
fn player(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let (mut x, mut end) = (r.x, r.x + r.w);
    let items = [("Result", !s.studio.original, Hit::Original(false)), ("Original", s.studio.original, Hit::Original(true))];
    let wide = segments_width(c, &items);
    segmented(c, hits, end - wide, r.y + 2.0, &items);
    end -= wide + 14.0;
    if s.photo() {
        if end - x > 90.0 {
            for (icon, again) in [('\u{E7A7}', false), ('\u{E7A6}', true)] {
                let b = rect(x, r.y + 2.0, 32.0, 30.0);
                if s.photo_steps(again) && s.running.is_none() {
                    icon_button(c, hits, b, icon, 13.0, Hit::Photo(PhotoDo::Undo(again)));
                } else {
                    c.icon(icon, b, 13.0, c.t.ink(0.2));
                }
                x += 34.0;
            }
            x += 8.0;
        }
        if !s.crops() && end - x > super::editor::ZOOM + 20.0 {
            super::editor::zoom(c, s, hits, end, r.y);
            end -= super::editor::ZOOM + 12.0;
        }
    }
    if s.files.len() > 1 && end - x > 130.0 {
        let text = format!("{} of {}", s.selected + 1, s.files.len());
        let w = c.measure(&text, Regular, 12.5) + 8.0;
        // The film needs the middle, so the files are at the right there.
        let at = if s.photo() { (r.x + (r.w - w) / 2.0 - 26.0).clamp(x, end - w - 52.0) } else { end - w - 52.0 };
        icon_button(c, hits, rect(at, r.y + 3.0, 26.0, 28.0), glyph::LEFT, 11.0, Hit::Step(-1));
        c.text(&text, rect(at + 26.0, r.y, w, r.h), Regular, 12.5, Center, c.t.ink(DIM));
        icon_button(c, hits, rect(at + 26.0 + w, r.y + 3.0, 26.0, 28.0), glyph::RIGHT, 11.0, Hit::Step(1));
        end = at - 12.0;
    }
    if s.photo() {
        return;
    }
    let Some(now) = s.stage().filter(|n| n.count > 1 && end - x > 170.0) else { return };
    let b = rect(x, r.y + 2.0, 40.0, 30.0);
    let hover = hits.add(b, Hit::Play);
    if hover {
        c.fill(b, small_radius(c), c.t.ink(0.10));
    }
    c.icon(if s.studio.playing { PAUSE } else { glyph::PLAY }, b, 15.0, c.t.ink(if hover { 1.0 } else { TEXT }));
    x += 54.0;
    let part = s.studio_place();
    let text = format!("{} / {}", clock(part * now.seconds), clock(now.seconds));
    let w = c.measure(&text, Regular, 12.5) + 8.0;
    c.text(&text, rect(end - w, r.y, w, r.h), Regular, 12.5, Right, c.t.ink(DIM));
    panel::slider(c, hits, s, rect(x, r.y + 15.0, (end - w - 14.0 - x).max(20.0), 4.0), &[part as f32], 0, Knob::Place);
}

/// The whole film in small pictures. The mouse pulls the ends of the part that the new file gets.
fn band(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    const COUNT: u32 = 14;
    let last = s.studio_length();
    let knob = Knob::Option(Control::Range);
    let (a, b) = s.options.range.unwrap_or((0.0, last));
    let y = r.y + (r.h - 24.0) / 2.0;
    let side = panel::number_width(c, s, &precise(last), knob, true).max(54.0);
    number(c, hits, s, r.x + side, y, &precise(a), knob, false);
    number(c, hits, s, r.x + r.w, y, &precise(b), knob, true);
    let track = rect(r.x + side + 18.0, r.y, (r.w - 2.0 * side - 36.0).max(20.0), r.h);
    let hover = hits.add(rect(track.x - 8.0, r.y, track.w + 16.0, r.h), Hit::Slide(knob));
    let warm = c.ease_on((knob, "warm"), hover || s.held.is_some_and(|h| h.0 == knob));
    c.fill(track, 5.0, c.t.ink(0.08));
    let Some(path) = s.files.get(s.selected).cloned() else { return };
    let wide = track.w / COUNT as f32;
    for n in 0..COUNT {
        // Video Editor numbers its own pictures from 0.
        let key = (path.clone(), 100_000 + n);
        match s.stills.get(&key) {
            Some(Some(p)) => {
                let t = rect(track.x + n as f32 * wide, track.y, wide, track.h);
                let k = (t.w / p.w.max(1) as f32).max(t.h / p.h.max(1) as f32);
                let (w, h) = (p.w as f32 * k, p.h as f32 * k);
                c.picture_part(p, rect(t.x + (t.w - w) / 2.0, t.y + (t.h - h) / 2.0, w, h), track, t, 5.0);
            }
            Some(None) => {}
            None => s.wants.push(Want::Still(path.clone(), 100_000 + n, ((n as f64 + 0.5) / COUNT as f64 * last * 1000.0) as u32)),
        }
    }
    let at = [a, b].map(|t| track.x + track.w * (t / last).clamp(0.0, 1.0) as f32);
    let shade = c.t.base.mix(BLACK, 0.5).alpha(0.72);
    c.fill(rect(track.x, track.y, at[0] - track.x, track.h), 0.0, shade);
    c.fill(rect(at[1], track.y, track.x + track.w - at[1], track.h), 0.0, shade);
    let accent = c.t.accent.alpha(1.0);
    c.stroke(rect(at[0], track.y, at[1] - at[0], track.h), 5.0, accent);
    for (x, icon) in [(at[0] - 9.0, glyph::LEFT), (at[1], glyph::RIGHT)] {
        let grip = rect(x, track.y - warm, 9.0, track.h + 2.0 * warm);
        c.fill(grip, 3.0, accent);
        c.icon(icon, grip, 7.0, accent.contrast());
    }
    let play = track.x + track.w * (a + (b - a) * s.studio_place()).max(0.0) as f32 / last as f32;
    c.fill(rect(play - 1.0, track.y - 2.0, 2.0, track.h + 4.0), 1.0, WHITE);
}

/// What the pictures on the strip are.
pub fn strip_name(s: &State) -> &'static str {
    match s.tool {
        Tool::Ascii => "looks",
        Tool::Photo => "filters",
        _ => "effects",
    }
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
    /// A text field with its hint.
    Text(&'static str, &'static str, Knob),
    Subtitles,
    Palettes,
    Note(&'static str),
    /// A button over the whole width.
    Act(String, Hit),
    /// The styles of ASCII Maker with their drawings.
    Styles,
    /// Two numbers in one field: the first from left to right, and the second from the bottom to the top.
    Pad([(&'static str, Num); 2]),
    /// The five parts of the light from dark to bright, as handles on one line.
    Curve,
    /// Effects that a click turns on, each with the number that it gets then. The ones that are on have a slider.
    Extras(Vec<(&'static str, Num, i32)>),
    /// The shapes of the frame.
    Shapes,
    /// Turns and mirrors the picture.
    Turns,
}

const TEXT_COLORS: &[u32] = &[0xFFFFFF, 0x000000, 0xFFE14D, 0xFF5A5F, 0x4DD0FF];
const INK_COLORS: &[u32] = &[0xF4F4F7, 0x1B1B1F, 0x4ADE80, 0xFFB020, 0x7FD4E8, 0xF472B6];
const GROUND_COLORS: &[u32] = &[0x0D0D12, 0x14213D, 0x3B0A2A, 0x0B3D2E, 0xFFFFFF];
/// The styles in the order of `Style::ALL`.
const STYLES: [&str; 14] = ["Classic", "Detailed", "Shades", "Letter tiles", "Sparse", "Binary", "Braille", "Dots", "Dither", "Bricks", "Particles", "Film", "Drift", "Custom"];

/// The options that few people need. They are closed at first, and the text next to the title says what is inside.
type Section = (Group, &'static str, String, Vec<Row>);

/// The options of the open tab.
fn page(s: &State) -> (Vec<Row>, Vec<Section>) {
    let tab = s.studio_tabs().1;
    match s.tool {
        Tool::Gif => gif_page(s, tab),
        Tool::Ascii => ascii_page(s, tab),
        _ => (super::photo::rows(s, tab), vec![]),
    }
}

fn gif_page(s: &State, tab: usize) -> (Vec<Row>, Vec<Section>) {
    use Row::*;
    let set = &s.settings;
    let num = |n: Num| set.num(n);
    let to = s.studio_to().map_or("", |t| t.id);
    let (mut rows, mut more) = (vec![], vec![]);
    match tab {
        0 => {
            rows.push(Cards("Effects in a file", Num::GifMany, &["One", "In a row", "A file each"]));
            if num(Num::GifMany) > 0 && s.studio.effects.is_empty() {
                rows.push(Note("Choose the effects below the preview. They play in the order of your clicks."));
            }
            if num(Num::GifMany) == 1 {
                rows.push(Slide("Time for each effect", Num::GifEach));
            }
            if num(Num::GifEffect) > 0 || num(Num::GifMany) > 0 {
                rows.push(Slide("Strength", Num::GifStrength));
            } else {
                rows.push(Note("Choose an effect below the preview. The strip shows your own file in each one."));
            }
            let mut filter = vec![Pick("", Num::GifFilter, &FILTERS)];
            if num(Num::GifFilter) > 0 {
                filter.push(Slide("Strength of the filter", Num::GifFilterPart));
            }
            more.push((Group::Filter, "Color filter", FILTERS[num(Num::GifFilter) as usize].into(), filter));
        }
        1 => {
            rows.push(Text("Caption", "Write something", Knob::Caption));
            if !set.caption.is_empty() || s.edit.as_ref().is_some_and(|e| e.knob == Knob::Caption) {
                rows.extend([
                    Slide("Size", Num::GifTextSize),
                    Pick("Place", Num::GifTextPlace, &["Top", "Middle", "Bottom"]),
                    Cards("Motion", Num::GifTextMove, &["Still", "Runs", "Rises", "Fades", "Blinks"]),
                    Color("Color", Paint::GifText, TEXT_COLORS),
                ]);
                const FONTS: &[&str] = &["Bold", "Impact", "Typewriter"];
                more.push((Group::Font, "Font", FONTS[num(Num::GifTextFont) as usize].into(), vec![
                    Pick("", Num::GifTextFont, FONTS),
                    Switch(Flag::GifOutline, '\u{E8D2}', "Dark edge", "Keeps the text easy to read"),
                ]));
            }
            if s.moves() {
                rows.push(Subtitles);
            }
        }
        2 if s.stills() => rows.push(Note("With one file for each effect, the new files are pictures. They have no motion.")),
        2 => {
            if s.moves() {
                rows.push(Slide("Speed", Num::GifSpeed));
                rows.push(Cards("Direction", Num::GifMotion, &["Forward", "Backward", "Both ways"]));
            } else {
                rows.push(Slide("Length", Num::StillLength));
            }
            rows.push(Slide("Frames per second", Num::GifFps));
            if to != "mp4" {
                const LOOPS: &[&str] = &["Forever", "Once", "Several times"];
                let mut repeat = vec![Pick("", Num::GifLoop, LOOPS)];
                if num(Num::GifLoop) == 2 {
                    repeat.push(Slide("How often", Num::GifTimes));
                }
                more.push((Group::Repeat, "Repeat", LOOPS[num(Num::GifLoop) as usize].into(), repeat));
            }
        }
        3 => {
            rows.push(Cards("Shape", Num::GifShape, &["Original", "Square", "Portrait", "Landscape"]));
            if num(Num::GifShape) > 0 {
                rows.push(Slide("Position of the part", Num::GifShift));
            }
            rows.push(Slide("Width", Num::GifWidth));
            const KEYS: &[&str] = &["Off", "Green", "Blue", "Magenta", "White"];
            let mut key = vec![Pick("Color that becomes clear", Num::GifKey, KEYS)];
            if num(Num::GifKey) > 0 {
                key.extend([Slide("Similar colors", Num::GifKeyNear), Slide("Soft edge", Num::GifKeySoft)]);
                if to == "mp4" {
                    key.push(Note("An MP4 cannot be clear, so the background becomes black."));
                }
            }
            more.push((Group::Key, "Clear background", KEYS[num(Num::GifKey) as usize].into(), key));
        }
        _ => {
            if s.stills() {
                rows.push(Note("Each effect gives one PNG file."));
            } else {
                rows.push(Pick("Format", Num::GifFormat, &["GIF", "MP4", "WebP"]));
            }
            if to == "mp4" && s.moves() {
                rows.push(Switch(Flag::KeepSound, glyph::VOLUME, "Keep the sound", "Forward, up to 4x, and with one effect"));
            }
            if to == "gif" {
                rows.push(Slide("Colors", Num::GifColors));
                more.push((Group::Colors, "How colors mix", String::new(), vec![
                    Pick("Choose the colors for", Num::GifPalette, &["Whole GIF", "Each frame", "Fixed"]),
                    Pick("Dots between colors", Num::GifDither, &["Fine", "Soft", "Pattern", "None"]),
                ]));
                more.push((Group::Smaller, "Make it smaller", String::new(), vec![
                    Pick("Leave out frames", Num::GifSkip, &["None", "Every 2nd", "2 of 3"]),
                    Slide("Ignore small changes", Num::GifCalm),
                ]));
            }
        }
    }
    (rows, more)
}

fn ascii_page(s: &State, tab: usize) -> (Vec<Row>, Vec<Section>) {
    use Row::*;
    let set = &s.settings;
    let num = |n: Num| set.num(n);
    let to = s.studio_to().map_or("", |t| t.id);
    let style = Style::ALL[num(Num::AsciiStyle) as usize];
    let moves = s.moves() || set.on(Flag::AsciiAnimate);
    let (mut rows, mut more) = (vec![], vec![]);
    match tab {
        0 => {
            rows.push(Styles);
            match style {
                Style::Dither => rows.push(Pick("Pattern", Num::AsciiPattern, &["Fine", "Large", "Noise"])),
                Style::Custom => rows.push(Text("Letters, from light to dark", " .:-=+*#%@", Knob::Letters)),
                _ => {}
            }
            if style != Style::Film {
                rows.push(Slide("Columns", Num::AsciiColumns));
            }
            let mut fine = vec![];
            if style.typed() || style == Style::Tiles {
                fine.push(Pick("Font", Num::AsciiFont, &["Consolas", "Courier", "Cascadia"]));
            }
            if style.typed() {
                fine.push(Slide("Width of a letter", Num::AsciiSpacing));
            }
            if style.shaped() {
                fine.extend([Slide("Gap", Num::AsciiGap), Slide("Soft edges", Num::AsciiSoft)]);
                // Dots are always round.
                if !matches!(style, Style::Dots | Style::Braille) {
                    fine.push(Slide("Round corners", Num::AsciiRound));
                }
            }
            match style {
                Style::Tiles => fine.extend([
                    Pick("Color of the letters", Num::AsciiLetter, &["Auto", "White", "Black"]),
                    Slide("Tiles in color", Num::AsciiColored),
                    Slide("Contrast of the letters", Num::AsciiOpposite),
                ]),
                Style::Particles => fine.extend([
                    Slide("Amount", Num::AsciiAmount),
                    Slide("Flow", Num::AsciiFlow),
                    Slide("Splash", Num::AsciiSplash),
                    Slide("Gather", Num::AsciiGather),
                    Slide("Depth", Num::AsciiDepth),
                    Switch(Flag::AsciiMelt, '\u{E74B}', "Melt", "Some particles sink"),
                ]),
                Style::Film => fine.extend([
                    Slide("Film grain", Num::AsciiFilmGrain),
                    Slide("Glow", Num::AsciiFilmGlow),
                    Slide("Blur", Num::AsciiFilmBlur),
                    Slide("Color fringe", Num::AsciiFilmFringe),
                    Slide("Warmth", Num::AsciiFilmWarmth),
                ]),
                Style::Drift => fine.extend([
                    Slide("Amount", Num::AsciiDrift),
                    Slide("Distance", Num::AsciiDistance),
                    Slide("Direction", Num::AsciiDirection),
                    Slide("Shimmer", Num::AsciiShimmer),
                    Slide("Pixel size", Num::AsciiPixel),
                ]),
                _ => {}
            }
            more.push((Group::Style, "Fine settings", STYLES[style as usize].into(), fine));
            if style.typed() || matches!(style, Style::Tiles | Style::Bricks | Style::Dots | Style::Shades) {
                let mut trace = vec![Switch(Flag::AsciiTrace, '\u{E7A8}', "Follow the edges", "Lines trace the shapes")];
                if set.on(Flag::AsciiTrace) {
                    trace.extend([Slide("Strength", Num::AsciiEdges), Slide("Smooth", Num::AsciiSmooth)]);
                }
                more.push((Group::Trace, "Edges", if set.on(Flag::AsciiTrace) { "On" } else { "Off" }.into(), trace));
            }
        }
        1 => {
            if style != Style::Film {
                rows.push(Pick("Letters", Num::AsciiColor, &["One color", "Original", "Palette"]));
                match num(Num::AsciiColor) {
                    0 => rows.push(Color("Color", Paint::AsciiInk, INK_COLORS)),
                    2 => rows.push(Palettes),
                    _ => {}
                }
            }
            rows.push(Slide("Stronger colors", Num::AsciiBoost));
            rows.push(Pick("Background", Num::AsciiBack, &["Dark", "Black", "Paper", "Own color", "Clear"]));
            if num(Num::AsciiBack) == 3 {
                rows.push(Color("Background color", Paint::AsciiBack, GROUND_COLORS));
            }
            if style != Style::Film {
                let mut keep = vec![Switch(Flag::AsciiKeep, '\u{E8B9}', "Keep the picture below", "")];
                if set.on(Flag::AsciiKeep) {
                    keep.push(Slide("Picture", Num::AsciiVisible));
                    keep.push(Pick("Mix", Num::AsciiBlend, &["Normal", "Overlay", "Soft light", "Screen", "Multiply"]));
                }
                keep.extend([Slide("Letters", Num::AsciiOpacity), Slide("Fade in shadows", Num::AsciiFade)]);
                more.push((Group::Below, "On the picture", if set.on(Flag::AsciiKeep) { "On" } else { "Off" }.into(), keep));
            }
        }
        2 => {
            rows.push(Pad([("Brightness", Num::AsciiBright), ("Contrast", Num::AsciiContrast)]));
            rows.push(Switch(Flag::AsciiLevels, '\u{E9E9}', "Auto levels", "Uses the full range of light"));
            rows.push(Switch(Flag::AsciiInvert, '\u{E793}', "Invert", ""));
            let mut tone = vec![Slide("Gamma", Num::AsciiGamma), Slide("Hide shadows", Num::AsciiShadows)];
            if style.cells() {
                tone.push(Slide("Irregular", Num::AsciiRough));
            }
            more.push((Group::Tone, "Fine settings", String::new(), tone));
        }
        3 => {
            if !s.moves() {
                rows.push(Switch(Flag::AsciiAnimate, glyph::PLAY, "Animate", "Makes a video of it"));
            }
            let mut list = vec![
                ("Glow", Num::AsciiBloom, 40),
                ("Scan lines", Num::AsciiLines, 50),
                ("Old screen", Num::AsciiCurve, 50),
                ("Color fringe", Num::AsciiFringe, 40),
                ("Dark corners", Num::AsciiVignette, 45),
                ("Grain", Num::AsciiGrain, 35),
            ];
            if moves {
                list.extend([("Flicker", Num::AsciiFlicker, 40), ("Twinkle", Num::AsciiTwinkle, 50)]);
            }
            rows.push(Extras(list));
        }
        _ => {
            if moves {
                rows.push(Pick("Format", Num::AsciiFilm, &["MP4", "GIF", "WebP"]));
            } else {
                rows.push(Pick("Format", Num::AsciiStill, if style.text() { &["PNG", "JPG", "WebP", "Text"] } else { &["PNG", "JPG", "WebP"] }));
            }
            if to != "txt" {
                rows.push(Pick("Shorter side", Num::AsciiSize, &["As the file", "720 px", "1080 px", "4K"]));
            }
            if moves {
                if !s.moves() {
                    rows.push(Slide("Length", Num::StillLength));
                }
                rows.push(Slide("Frames per second", Num::AsciiFps));
            }
            if s.moves() && to == "mp4" {
                rows.push(Switch(Flag::KeepSound, glyph::VOLUME, "Keep the sound", ""));
            }
        }
    }
    (rows, more)
}

/// The formats that the bar above the files offers, with the setting that holds the chosen one.
pub fn formats(s: &State) -> Option<(Num, &'static [&'static str])> {
    Some(match s.tool {
        Tool::Gif if s.stills() => return None,
        Tool::Gif => (Num::GifFormat, &["GIF", "MP4", "WebP"]),
        Tool::Ascii if s.moves() || s.settings.on(Flag::AsciiAnimate) => (Num::AsciiFilm, &["MP4", "GIF", "WebP"]),
        Tool::Ascii if Style::ALL[s.settings.num(Num::AsciiStyle) as usize].text() => (Num::AsciiStill, &["PNG", "JPG", "WebP", "Text"]),
        Tool::Ascii => (Num::AsciiStill, &["PNG", "JPG", "WebP"]),
        _ => (Num::PhotoFormat, super::photo::formats()),
    })
}

/// The options at the right side of the editor, with the button that makes the file below them.
pub fn options(c: &mut Canvas, s: &mut State, hits: &mut Hits, all: Rect) {
    super::editor::panel_title(c, all, art::tool_name(s.tool));
    let mut area = rect(all.x, TITLE_HEIGHT, all.w, all.h - TITLE_HEIGHT);
    let foot = home::export_height(s);
    area.h -= foot;
    home::export(c, s, hits, rect(area.x, area.y + area.h, area.w, foot));
    let (names, now) = s.studio_tabs();
    super::editor::tab_row(c, hits, rect(area.x, area.y, area.w, 40.0), names, now, Hit::StudioTab);
    (area.y, area.h) = (area.y + 40.0, area.h - 40.0);
    let at = s.editor.options_at;
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    let mut y = area.y + 16.0 - at;
    let (rows, more) = page(s);
    for item in &rows {
        y += row(c, s, hits, x, y, w, item);
    }
    y += 4.0;
    for (group, title, inside, rows) in &more {
        if rows.is_empty() {
            continue;
        }
        if head(c, s, hits, x, &mut y, w, *group, title, inside) {
            for item in rows {
                y += row(c, s, hits, x, y, w, item);
            }
        }
    }
    hits.range = None;
    c.unclip();
    s.editor.options = area;
    super::side::end_options(c, s, area, y, at);
}

/// Draws an option. Returns its height with the space below.
fn row(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, item: &Row) -> f32 {
    let label = |c: &mut Canvas, text: &str| c.text(text, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    match item {
        Row::Slide(name, num) => slide(c, s, hits, x, y, w, name, *num),
        Row::Pick(name, num, names) => {
            let now = s.settings.num(*num).min(names.len() as i32 - 1);
            let items: Vec<_> = names.iter().enumerate().map(|(i, n)| (*n, now == i as i32, Hit::Set(*num, i as i32))).collect();
            let from = if name.is_empty() { 0.0 } else { 26.0 };
            label(c, name);
            from + choices(c, hits, x, y + from, w, &items) + 16.0
        }
        Row::Cards(name, num, names) => {
            label(c, name);
            let now = s.settings.num(*num);
            let items: Vec<_> = names.iter().enumerate().map(|(i, t)| (i, *t, now == i as i32, Hit::Set(*num, i as i32))).collect();
            26.0 + art::cards(c, hits, x, y + 26.0, w, *num, &items) + 15.0
        }
        Row::Switch(flag, icon, name, about) => art::switch(c, hits, x, y, w, *icon, name, about, s.settings.on(*flag), Hit::Toggle(*flag)) + 10.0,
        Row::Color(name, paint, colors) => {
            label(c, name);
            27.0 + swatches(c, s, hits, x, y + 27.0, w, colors, s.settings.paint(*paint), |color| Hit::Paint(*paint, color), Hit::PickPaint(*paint)) + 14.0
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
            27.0 + 2.0 * 35.0 + 10.0
        }
        Row::Act(name, hit) => choices(c, hits, x, y, w, &[(name.as_str(), false, *hit)]) + 14.0,
        Row::Note(text) => {
            let h = c.paragraph_height(text, w, 12.0);
            c.paragraph(text, rect(x, y, w, h + 4.0), 12.0, c.t.ink(FAINT + 0.08));
            h + 14.0
        }
        Row::Styles => {
            let now = s.settings.num(Num::AsciiStyle);
            // The tile has room for one word.
            let name = |i: usize| if i == 3 { "Tiles" } else { STYLES[i] };
            let items: Vec<_> = (0..STYLES.len()).map(|i| (name(i), now == i as i32, Hit::Set(Num::AsciiStyle, i as i32))).collect();
            tiles(c, hits, x, y, w, &items, |c, i, r, ink| art::style_picture(c, i, r, ink)) + 8.0
        }
        Row::Extras(list) => {
            let on = |num: Num| s.settings.num(num) != 0;
            let items: Vec<_> = list.iter().map(|(name, num, first)| (*name, on(*num), Hit::Set(*num, if on(*num) { 0 } else { *first }))).collect();
            let mut used = tiles(c, hits, x, y, w, &items, |c, i, r, ink| art::extra_picture(c, list[i].1, r, ink)) + 10.0;
            for (name, num, _) in list.iter().filter(|e| on(e.1)) {
                used += slide(c, s, hits, x, y + used, w, name, *num);
            }
            used
        }
        Row::Pad(nums) => art::two_way(c, s, hits, x, y, w, *nums) + 12.0,
        Row::Curve => art::light_curve(c, s, hits, x, y, w, super::photo::CURVE) + 12.0,
        Row::Shapes => {
            label(c, "Shape");
            let now = s.settings.num(Num::PhotoShape);
            let items: Vec<_> = super::photo::SHAPES.iter().enumerate().map(|(i, p)| (p.0, now == i as i32, Hit::Set(Num::PhotoShape, i as i32))).collect();
            26.0 + tiles(c, hits, x, y + 26.0, w, &items, |c, i, r, ink| {
                let (mx, my) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                match super::photo::SHAPES[i].1 {
                    // The frame that the user pulls to any shape.
                    None if i == 0 => c.dashes(rect(mx - 12.0, my - 9.0, 24.0, 18.0), 2.0, ink),
                    None => c.icon('\u{E8B9}', r, 15.0, ink),
                    Some(k) => {
                        let (w, h) = if k > 1.0 { (24.0, 24.0 / k) } else { (22.0 * k, 22.0) };
                        c.stroke(rect(mx - w / 2.0, my - h / 2.0, w, h), 2.0, ink);
                    }
                }
            }) + 10.0
        }
        Row::Turns => {
            label(c, "Turn and mirror");
            let items = [("Left", PhotoDo::Turn(false)), ("Right", PhotoDo::Turn(true)), ("Mirror", PhotoDo::Mirror(false)), ("Flip", PhotoDo::Mirror(true))].map(|(name, what)| (name, false, Hit::Photo(what)));
            26.0 + tiles(c, hits, x, y + 26.0, w, &items, |c, i, r, ink| art::turn_picture(c, i, r, ink)) + 10.0
        }
    }
}

/// A slider with its name and its number.
#[allow(clippy::too_many_arguments)]
fn slide(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, name: &str, num: Num) -> f32 {
    let (range, value) = (num.range(), s.settings.num(num));
    let (part, steps) = match stops(num) {
        Some(list) => {
            let list: Vec<u32> = list.into_iter().map(|v| v as u32).collect();
            (place_of(&list, value as u32), 0)
        }
        None => ((value - range.min) as f32 / (range.max - range.min) as f32, if range.steps() <= 12 { range.steps() } else { 0 }),
    };
    art::named(c, s, hits, x, y, w, name, &shown(num, value), part, steps, art::LOW, Knob::Num(num)) + 3.0
}

/// Four small tiles in a row, each with a drawing and its name below. Returns the height.
fn tiles(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, items: &[(&str, bool, Hit)], draw: impl Fn(&mut Canvas, usize, Rect, Color)) -> f32 {
    const GAP: f32 = 7.0;
    const HIGH: f32 = 40.0;
    let columns = ((w + GAP) / 62.0).floor().clamp(3.0, 7.0) as usize;
    // One tile alone in the last row looks lost.
    let columns = if items.len() % columns == 1 { columns + 1 } else { columns };
    let wide = (w + GAP) / columns as f32 - GAP;
    for (i, (name, on, hit)) in items.iter().enumerate() {
        let r = rect(x + (i % columns) as f32 * (wide + GAP), y + (i / columns) as f32 * (HIGH + 25.0), wide, HIGH);
        let hover = hits.add(rect(r.x, r.y, r.w, HIGH + 19.0), *hit);
        let (warm, lit) = (c.ease_on((hit, "warm"), hover), c.ease_on((name, "on"), *on));
        let accent = c.t.accent.alpha(1.0);
        c.fill(r, 6.0, c.t.ink(0.055 + 0.05 * warm).blend(accent.alpha(0.20), lit));
        if *on {
            c.stroke(r, 6.0, accent);
        }
        let ink = c.t.ink(DIM + 0.1 + 0.25 * warm).blend(accent.mix(c.t.ink, 0.3).alpha(1.0), lit);
        c.clip(r);
        draw(c, i, r, ink);
        c.unclip();
        c.text(name, rect(r.x - 4.0, r.y + HIGH + 1.0, wide + 8.0, 18.0), if *on { Medium } else { Regular }, 11.0, Center, c.t.ink(if *on || hover { TEXT } else { DIM + 0.1 }));
    }
    items.len().div_ceil(columns) as f32 * (HIGH + 25.0)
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
    fn the_tabs_hold_every_option_once() {
        for (tool, (a, b)) in [(Tool::Gif, GIF_NUMS), (Tool::Ascii, ASCII_NUMS), (Tool::Photo, (Num::PhotoShape, Num::PhotoSide))] {
            let mut s = with(tool);
            let mut found = std::collections::HashSet::new();
            // Some options only show with others, so this tries the values of the first ones too.
            for look in 0..Style::ALL.len() as i32 {
                for on in [0, 1, 2, 3] {
                    s.settings.caption = "a".into();
                    s.files = vec![if on == 1 { "a.mp4".into() } else { "a.png".into() }, "b.png".into()];
                    for num in [Num::GifFilter, Num::GifLoop, Num::GifKey, Num::GifShape, Num::GifEffect, Num::GifFormat, Num::AsciiColor, Num::PhotoFormat, Num::PhotoFilter] {
                        s.settings.set_num(num, on.min(num.range().max));
                    }
                    // One file for each effect has no motion.
                    s.settings.set_num(Num::GifMany, on % 2);
                    s.settings.set_num(Num::AsciiStyle, look);
                    s.settings.set_num(Num::AsciiBack, on + 1);
                    ASCII_FLAGS.iter().for_each(|f| s.settings.set_flag(*f, on != 0));
                    for tab in 0..5 {
                        s.studio.tabs = [tab; 3];
                        let (rows, more) = page(&s);
                        for row in rows.iter().chain(more.iter().flat_map(|m| &m.3)) {
                            match row {
                                Row::Slide(_, n) | Row::Pick(_, n, _) | Row::Cards(_, n, _) => _ = found.insert(*n as usize),
                                Row::Styles => _ = found.insert(Num::AsciiStyle as usize),
                                Row::Palettes => _ = found.insert(Num::AsciiPalette as usize),
                                Row::Shapes => _ = found.insert(Num::PhotoShape as usize),
                                Row::Pad(two) => two.iter().for_each(|n| _ = found.insert(n.1 as usize)),
                                Row::Curve => super::super::photo::CURVE.iter().for_each(|n| _ = found.insert(n.1 as usize)),
                                Row::Extras(list) => list.iter().for_each(|n| _ = found.insert(n.1 as usize)),
                                _ => {}
                            }
                        }
                    }
                }
            }
            let strip = [Num::GifEffect as usize, Num::PhotoFilter as usize];
            let lost: Vec<_> = (a as usize..=b as usize).filter(|n| !found.contains(n) && !strip.contains(n)).collect();
            assert!(lost.is_empty(), "{tool:?} {lost:?}, the first is {}", a as usize);
        }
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
