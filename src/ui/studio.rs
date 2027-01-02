//! The screens of GIF Maker, ASCII Maker and Image Editor: the live preview, and the options with the user's own picture in every
//! effect, filter or preset.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::merge::{field, swatches};
use super::cards::{self, title};
use super::panel::{self, number, precise};
use super::photo::PhotoDo;
use super::state::{Extent, Group, Hit, Items, Knob, State};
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

/// What the two tools show and what the user chose for the open files.
pub struct Studio {
    pub playing: bool,
    /// Shows the file as it is.
    pub original: bool,
    /// The place that the user went to last, from 0 to 1. The number changes each time.
    pub seek: (u32, f64),
    /// The same place, until the file plays again.
    pub wait: Option<f64>,
    /// The group of effects in the options. 0 shows all.
    pub kind: usize,
    pub shown: Option<Shown>,
    pub problem: Option<String>,
    /// The file in every effect, filter or preset.
    pub samples: Vec<Option<Pixels>>,
    /// The mouse went down on a film and has not moved, so it plays or stops when the mouse goes up.
    pub taps: bool,
    /// The chosen part of the film on the screen, where a click goes to another moment.
    pub part: Rect,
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
            wait: None,
            kind: 0,
            shown: None,
            problem: None,
            samples: vec![],
            taps: false,
            part: Rect::default(),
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

    pub fn play(&mut self, on: bool) {
        (self.playing, self.wait) = (on, None);
    }

    pub fn go_to(&mut self, place: f64) {
        self.wait = Some(place);
        self.seek = (self.seek.0.wrapping_add(1), place);
    }
}

/// The place of the tab with the frame.
const CROP: usize = 1;

/// The widths that the slider stops at.
const WIDTHS: [i32; 23] = [16, 64, 120, 160, 240, 320, 360, 400, 480, 540, 600, 640, 720, 800, 960, 1080, 1280, 1440, 1600, 1920, 2560, 3200, 4096];
/// The longest sides of a new picture in Image Editor. The last one keeps the size.
const SIDES: [i32; 14] = [256, 512, 640, 800, 1080, 1280, 1600, 1920, 2560, 3200, 3840, 5120, 6000, 0];

/// The numbers of the two tools, for their presets and for the button that resets the options.
pub const GIF_NUMS: (Num, Num) = (Num::GifShape, Num::StillLength);
pub const ASCII_NUMS: (Num, Num) = (Num::AsciiStyle, Num::AsciiFilm);
pub const GIF_FLAGS: &[Flag] = &[Flag::KeepSound];
pub const ASCII_FLAGS: &[Flag] = &[Flag::AsciiMelt, Flag::AsciiKeep, Flag::AsciiLevels, Flag::AsciiInvert, Flag::AsciiTrace, Flag::AsciiAnimate];
pub const GIF_PAINTS: &[Paint] = &[];
pub const ASCII_PAINTS: &[Paint] = &[Paint::AsciiInk, Paint::AsciiBack];

impl State {
    /// True in the tools with a live preview: GIF Maker, ASCII Maker and Image Editor.
    pub fn studio(&self) -> bool {
        matches!(self.tool, Tool::Gif | Tool::Ascii | Tool::Photo)
    }

    /// The names of the tabs in the options, and the open one.
    pub fn studio_tabs(&self) -> (&'static [&'static str], usize) {
        match self.tool {
            Tool::Gif => (&["Effects", "Filters", "Adjust", "File"], self.studio.tabs[0]),
            Tool::Ascii => (&["Presets", "Style", "Adjust", "File"], self.studio.tabs[1]),
            _ => (&["Adjust", "Crop", "Filters", "File"], self.studio.tabs[2]),
        }
    }

    /// Goes from the frame to the options for the colors.
    pub fn leave_crop(&mut self) {
        if self.photo() && self.studio.tabs[2] == CROP {
            self.open_tab(0);
        }
    }

    /// True while the options are for a drawing or for a tool that draws.
    pub fn draws(&self) -> bool {
        self.edits() && !self.merge() && (self.editor.target().is_some() || self.editor.tool != super::editor::InkTool::Select)
    }

    pub fn open_tab(&mut self, i: usize) {
        if self.sketches() {
            self.pick_tool(super::editor::InkTool::Select);
        }
        let tool = match self.tool {
            Tool::Gif => 0,
            Tool::Ascii => 1,
            _ => 2,
        };
        let crops = self.crops();
        self.studio.tabs[tool] = i;
        self.editor.options_at = 0.0;
        if self.crops() {
            self.studio.original = false;
        }
        // The frame starts on the whole picture, and the new part of it has another size.
        if crops != self.crops() {
            self.lens.zoom = 1.0;
        }
    }

    /// True while the frame that chooses a part of the picture is on screen.
    pub fn crops(&self) -> bool {
        self.photo() && self.large && self.studio.tabs[2] == CROP && !self.studio.original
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
            range: self.options.range.filter(|_| self.files.len() == 1 && !self.gif()),
            parts: if self.gif() { self.gif_parts() } else { vec![] },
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
            _ => self.studio.wait.or(self.stage().map(|s| s.place)).unwrap_or(self.studio.seek.1),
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

    /// Where the samples show the file: at the place that the user went to, or a little after the start.
    pub fn sample_place(&self) -> f64 {
        if self.studio.seek.1 > 0.0 { self.studio.seek.1 } else { 0.35 }
    }

    /// What all samples have in common. Only the options that change these pictures are in it.
    pub fn sample_base(&self) -> Order {
        let mut base = Settings::default();
        if self.tool == Tool::Gif {
            for num in [Num::GifShape, Num::GifShift, Num::GifFps, Num::GifSpeed, Num::GifFilter, Num::GifFilterPart, Num::GifStrength, Num::GifKey, Num::GifKeyNear, Num::GifKeySoft] {
                base.set_num(num, self.settings.num(num));
            }
        }
        if self.sketches() {
            for num in [Num::PhotoTurn, Num::PhotoMirror, Num::PhotoLevel] {
                base.set_num(num, self.settings.num(num));
            }
        }
        Order { settings: base, ..self.studio_order() }
    }

    /// True while the open tab has samples.
    pub fn samples_shown(&self) -> bool {
        let tab = self.studio_tabs().1;
        self.studio()
            && self.large
            && self.settings.on(Flag::EditorOptions)
            && match self.tool {
                Tool::Gif => tab < 2,
                Tool::Ascii => tab == 0,
                _ => tab == 2,
            }
    }

    /// One order for each sample. GIF Maker has its effects first and then its filters.
    pub fn sample_orders(&self) -> Vec<Order> {
        let base = self.sample_base();
        let with = |settings| Order { settings, ..base.clone() };
        let each = |num: Num, count: usize| (0..count).map(move |i| (num, i as i32));
        if self.tool == Tool::Gif {
            return each(Num::GifEffect, EFFECTS.len()).chain(each(Num::GifFilter, FILTERS.len())).map(|n| with(base.settings.with(&[n], &[]))).collect();
        }
        if self.photo() {
            return each(Num::PhotoFilter, photo::FILTERS.len()).map(|n| with(base.settings.with(&[n], &[]))).collect();
        }
        let small = |i| {
            let mut s = studio::with_look(&base.settings, i);
            // The sample is small, so its letters are larger.
            s.set_num(Num::AsciiColumns, (s.num(Num::AsciiColumns) * 2 / 5).max(20));
            with(s)
        };
        (0..studio::LOOKS.len()).map(small).collect()
    }

    /// The samples in the open tab.
    fn on_tab(&self) -> Vec<usize> {
        match self.tool {
            Tool::Ascii => (0..studio::LOOKS.len()).collect(),
            Tool::Gif if self.studio_tabs().1 == 1 => (0..FILTERS.len()).map(|i| EFFECTS.len() + i).collect(),
            Tool::Gif => {
                let kind = self.studio.kind.checked_sub(1).map(|k| Kind::ALL[k]);
                (0..EFFECTS.len()).filter(|i| *i == 0 || kind.is_none_or(|k| EFFECTS[*i].kind == k)).collect()
            }
            _ => (0..photo::FILTERS.len()).collect(),
        }
    }

    /// The number that a sample stands for. A preset stands for many.
    fn sample_num(&self, i: usize) -> Option<(Num, i32)> {
        match self.tool {
            Tool::Ascii => None,
            Tool::Gif if i >= EFFECTS.len() => Some((Num::GifFilter, (i - EFFECTS.len()) as i32)),
            Tool::Gif => Some((Num::GifEffect, i as i32)),
            _ => Some((Num::PhotoFilter, i as i32)),
        }
    }

    fn sample_name(&self, i: usize) -> &'static str {
        match self.sample_num(i) {
            None => studio::LOOKS[i].0,
            Some((Num::GifEffect, i)) => EFFECTS[i as usize].name,
            Some((Num::GifFilter, i)) => FILTERS[i as usize],
            Some((_, i)) => photo::FILTERS[i as usize].name,
        }
    }

    fn sample_on(&self, i: usize) -> bool {
        match self.sample_num(i) {
            Some((num, value)) => self.settings.num(num) == value,
            None => studio::look(&self.settings) == studio::look(&studio::with_look(&self.settings, i)),
        }
    }

    /// A click on a sample.
    pub fn take_sample(&mut self, i: usize) {
        match self.sample_num(i) {
            Some((num, value)) => self.settings.set_num(num, value),
            None => self.settings = studio::with_look(&self.settings, i),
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
        self.options.range.is_some()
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
        self.options.range = None;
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
    num as usize >= Num::GifShape as usize
}

/// The number of a slider in words.
pub fn shown(num: Num, value: i32) -> String {
    match num {
        Num::GifSpeed => format!("{}x", SPEEDS[value as usize]),
        Num::AsciiGamma => format!("{:.2}", value as f32 / 100.0),
        Num::PhotoLevel => format!("{}°", value as f32 / 10.0),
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

/// The height of the timeline of GIF Maker. A very low window keeps its room for the picture.
pub fn timeline_height(c: &Canvas, s: &State) -> f32 {
    if s.gif() && s.studio.problem.is_none() && s.settings.on(Flag::EditorPages) && c.h >= 420.0 { s.film_height() } else { 0.0 }
}

/// The editor without its options: the preview, and one row below it.
pub fn editor(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let high = timeline_height(c, s);
    if high > 0.0 {
        super::film::timeline(c, s, hits, rect(area.x, area.y + area.h - high, area.w, high));
    }
    let (low, area) = (super::editor::LOW, rect(area.x, area.y, area.w, area.h - high));
    view(c, s, hits, rect(area.x + EDGE, area.y + EDGE, area.w - 2.0 * EDGE, (area.h - low - 2.0 * EDGE).max(40.0)));
    let bar = rect(area.x, area.y + area.h - low, area.w, low);
    super::editor::low_bar(c, hits, bar);
    player(c, s, hits, rect(bar.x + 10.0, bar.y + (low - 34.0) / 2.0, bar.w - 20.0, 34.0));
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
    if s.sketches() && !s.studio.original {
        s.follow_turns();
        super::editor::inks(c, s, 0, place);
    }
}

/// The picture as large as possible. The wheel makes it larger or smaller, the mouse moves it, and a click plays or stops a film.
fn view(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    let films = s.stage().is_some_and(|n| n.count > 1);
    // More pixels than the screen has would only cost time. A film draws each of them many times per second.
    let base = (((r.w.max(r.h) * c.scale()) as u32).div_ceil(128) * 128).clamp(256, 1536);
    let more = ((base as f32 * s.lens.zoom / 256.0).ceil() as u32 * 256).min(if films { 2048 } else { 3072 });
    s.studio.limit = if s.lens.zoom > 1.0 { more.max(base) } else { base };
    if let Some(problem) = &s.studio.problem {
        return c.text(problem, r, Regular, 13.0, Center, c.t.status(WARM));
    }
    let Some(now) = s.studio.shown.as_ref().filter(|n| Some(&n.path) == s.files.get(s.selected)) else {
        return c.text("Making the preview...", r, Regular, 13.0, Center, c.t.ink(FAINT));
    };
    let (w, h) = (now.picture.w.max(1) as f32, now.picture.h.max(1) as f32);
    let crops = s.crops();
    // The handles of the frame need some room.
    s.lens.arrange(if crops { r.inset(8.0, 8.0) } else { r }, w / h);
    let (place, seen) = (s.lens.place, s.lens.shown);
    if s.see_through() || now.clear {
        checks(c, seen);
    }
    c.picture_pixels(&now.picture, place, seen, seen, if crops { 0.0 } else { 4.0 }, w.max(h) <= 200.0);
    if s.sketches() && !s.studio.original {
        s.follow_turns();
        c.clip(seen);
        super::editor::inks(c, s, 0, place);
        c.unclip();
    }
    if s.edits() {
        // The first click next to the picture lets go of a drawing, and the next one closes the editor.
        hits.add(r, Hit::Look);
        s.editor.pages = vec![(0, place)];
        c.clip(seen.inset(-8.0, -8.0));
        super::editor::marks(c, s);
        c.unclip();
    }
    let hover = hits.add(seen, Hit::Look);
    if crops {
        return super::photo::frame(c, s, hits);
    }
    if films {
        let warm = c.ease_on("stage", hover && s.lens.zoom <= 1.0 || !s.studio.playing);
        if warm > 0.01 {
            let (x, y) = (seen.x + seen.w / 2.0, seen.y + seen.h / 2.0);
            c.circle(x, y, 25.0, BLACK.alpha(0.5 * warm));
            c.icon(if s.studio.playing { PAUSE } else { glyph::PLAY }, rect(x - 25.0, y - 25.0, 50.0, 50.0), 18.0, WHITE.alpha(0.95 * warm));
        }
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

/// The space between the preview and the bars around it.
pub const EDGE: f32 = 8.0;

/// The row below the preview: the other files, the film with its part, the zoom, and the file as it was.
fn player(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    use super::editor::LOW_BUTTON;
    let (mut x, mut end) = (r.x, r.x + r.w);
    s.studio.part = Rect::default();
    let films = s.stage().filter(|n| n.count > 1).map(|n| n.seconds);
    let items = [("Result", !s.studio.original, Hit::Original(false)), ("Original", s.studio.original, Hit::Original(true))];
    let wide = segments_width(c, &items);
    segments(c, hits, end - wide, r.y + 5.0, LOW_BUTTON, &items);
    end -= wide + 12.0;
    let steps = if s.files.len() > 1 { 110.0 } else { 0.0 };
    if end - x > super::editor::ZOOM_FIT + steps + if films.is_some() { 250.0 } else { 0.0 } {
        super::editor::zoom_fit(c, s, hits, end, r.y);
        end -= super::editor::ZOOM_FIT + 14.0;
    }
    // The button that plays is in the middle of a timeline.
    let least = if timeline_height(c, s) > 0.0 { r.x + r.w / 2.0 + 34.0 } else { x + steps + if films.is_some() { 260.0 } else { 0.0 } };
    end -= super::editor::pixels(c, s, end, r.y, end - least);
    if steps > 0.0 && end - x > steps {
        x += super::editor::steps(c, s, hits, x, r.y) + 10.0;
    }
    if timeline_height(c, s) > 0.0 {
        return times(c, s, hits, rect(x, r.y, end - x, r.h), r.x + r.w / 2.0);
    }
    let Some(seconds) = films.filter(|_| end - x > 130.0) else { return };
    let b = rect(x, r.y + 5.0, 40.0, LOW_BUTTON);
    let hover = hits.add(b, Hit::Play);
    if hover {
        c.fill(b, small_radius(c), c.t.ink(0.10));
    }
    c.icon(if s.studio.playing { PAUSE } else { glyph::PLAY }, b, 15.0, c.t.ink(if hover { 1.0 } else { TEXT }));
    x += 46.0;
    let part = s.studio_place();
    if s.tool == Tool::Ascii && s.files.len() == 1 && s.moves() && s.studio_length() > 0.1 && end - x > 210.0 {
        if end - x > 330.0 {
            let now = clock(part * seconds);
            // The widest time keeps its room, so the film stays in its place.
            let w = c.measure(&clock(seconds), Regular, 12.5) + 10.0;
            c.text(&now, rect(x, r.y, w, r.h), Regular, 12.5, Left, c.t.ink(DIM + 0.1));
            x += w;
        }
        return band(c, s, hits, rect(x, r.y + 5.0, end - x, LOW_BUTTON));
    }
    let text = format!("{} / {}", clock(part * seconds), clock(seconds));
    let w = c.measure(&text, Regular, 12.5) + 8.0;
    c.text(&text, rect(end - w, r.y, w, r.h), Regular, 12.5, Right, c.t.ink(DIM));
    panel::slider(c, hits, s, rect(x + 8.0, r.y + 15.0, (end - w - 22.0 - x).max(20.0), 4.0), &[part as f32], 0, Knob::Place);
}

/// Above a timeline: the moment, the length, and the button that plays, in the middle of the window if it has room there.
fn times(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect, middle: f32) {
    use super::editor::LOW_BUTTON;
    let end = s.tracks().map_or(0.0, |t| t.1);
    let now = precise(s.place());
    let mut x = r.x + 4.0 + panel::number_width(c, s, &now, Knob::Place, false).max(54.0);
    number(c, hits, s, x, r.y + 5.0, &now, Knob::Place, false);
    if r.w > 170.0 {
        c.text("/", rect(x + 6.0, r.y, 8.0, r.h), Regular, 12.5, Left, c.t.ink(DIM));
        let all = precise(end);
        if s.divides() {
            c.text(&all, rect(x + 18.0, r.y, 60.0, r.h), Regular, 12.5, Left, c.t.ink(DIM));
            x += 78.0;
        } else {
            // The length of a picture is a choice, so it is a field.
            let knob = Knob::Num(Num::StillLength);
            let w = panel::number_width(c, s, &all, knob, false);
            x += 14.0 + w;
            number(c, hits, s, x, r.y + 5.0, &all, knob, false);
        }
    }
    let b = rect((middle - 20.0).max(x + 8.0), r.y + 5.0, 40.0, LOW_BUTTON);
    if b.x + b.w > r.x + r.w {
        return;
    }
    let hover = hits.add(b, Hit::Play);
    if hover {
        c.fill(b, small_radius(c), c.t.ink(0.10));
    }
    c.icon(if s.studio.playing { PAUSE } else { glyph::PLAY }, b, 15.0, c.t.ink(if hover { 1.0 } else { TEXT }));
}

/// The whole film in small pictures. The mouse pulls the ends of the part that the new file gets, and a click between them goes there.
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
    let part = rect(at[0], track.y, at[1] - at[0], track.h);
    if part.w > 16.0 {
        hits.add(part.inset(4.0, 0.0), Hit::Slide(Knob::Place));
    }
    s.studio.part = part;
    let play = part.x + part.w * s.studio_place() as f32;
    c.fill(rect(play - 1.0, track.y - 2.0, 2.0, track.h + 4.0), 1.0, WHITE);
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
    /// The slider that straightens the picture, with a line for every few degrees.
    Straighten,
    /// The size of the frame, as a part of the picture and in pixels.
    Size,
    /// The shapes of the frame.
    Shapes,
    /// Turns and mirrors the picture.
    Turns,
    /// The groups of the effects.
    Kinds,
    /// The user's own picture in every effect, filter or preset of the tab. The rows above it stay when it scrolls.
    Samples,
}

const INK_COLORS: &[u32] = &[0xF4F4F7, 0x1B1B1F, 0x4ADE80, 0xFFB020, 0x7FD4E8, 0xF472B6];
const GROUND_COLORS: &[u32] = &[0x0D0D12, 0x14213D, 0x3B0A2A, 0x0B3D2E, 0xFFFFFF];
/// The styles in the order of `Style::ALL`.
const STYLES: [&str; 14] = ["Classic", "Detailed", "Shades", "Letter tiles", "Sparse", "Binary", "Braille", "Dots", "Dither", "Bricks", "Particles", "Film", "Drift", "Custom"];

/// A card with options. The text next to the title says what is inside.
pub type Section = (Group, &'static str, String, Vec<Row>);

/// The options of the open tab.
fn page(s: &State) -> (Vec<Row>, Vec<Section>) {
    let tab = s.studio_tabs().1;
    match s.tool {
        Tool::Gif => gif_page(s, tab),
        Tool::Ascii => ascii_page(s, tab),
        _ => super::photo::rows(s, tab),
    }
}

/// The options in a card that a click can set back.
pub fn items(s: &State, group: Group) -> Items {
    let mut to = Items::default();
    for row in page(s).1.into_iter().filter(|p| p.0 == group).flat_map(|p| p.3) {
        match row {
            Row::Slide(_, num) | Row::Pick(_, num, _) | Row::Cards(_, num, _) => to.nums.push(num),
            Row::Palettes => to.nums.push(Num::AsciiPalette),
            Row::Pad(two) => to.nums.extend(two.map(|n| n.1)),
            Row::Curve => to.nums.extend(super::photo::CURVE.map(|n| n.1)),
            Row::Extras(list) => to.nums.extend(list.iter().map(|n| n.1)),
            Row::Color(_, paint, _) => to.paints.push(paint),
            Row::Switch(flag, ..) => to.flags.push(flag),
            _ => {}
        }
    }
    to
}

/// The choice in the first row, such as the format, for a closed card.
pub fn first_choice(s: &State, rows: &[Row]) -> String {
    match rows.first() {
        Some(Row::Pick(_, num, names)) => names[(s.settings.num(*num) as usize).min(names.len() - 1)].into(),
        _ => String::new(),
    }
}

/// The names of the effects that are on, for a closed card.
pub fn extras_on(s: &State, list: &[(&str, Num, i32)]) -> String {
    list.iter().filter(|e| s.settings.num(e.1) != 0).map(|e| e.0).collect::<Vec<_>>().join(", ")
}

fn gif_page(s: &State, tab: usize) -> (Vec<Row>, Vec<Section>) {
    use Row::*;
    let num = |n: Num| s.settings.num(n);
    let to = s.studio_to().map_or("", |t| t.id);
    let (mut rows, mut more) = (vec![], vec![]);
    match tab {
        0 => rows.extend([Kinds, Slide("Strength", Num::GifStrength), Samples]),
        1 => rows.extend([Slide("Strength", Num::GifFilterPart), Samples]),
        2 => {
            // The timeline has the direction, and the length of a picture.
            let mut motion = if s.moves() { vec![Slide("Speed", Num::GifSpeed)] } else { vec![] };
            motion.push(Slide("Frames per second", Num::GifFps));
            let inside = if s.moves() { Num::GifSpeed } else { Num::GifFps };
            more.push((Group::Motion, "Motion", shown(inside, num(inside)), motion));
            const SHAPES: &[&str] = &["Original", "Square", "Portrait", "Landscape"];
            let mut frame = vec![Cards("Shape", Num::GifShape, SHAPES)];
            if num(Num::GifShape) > 0 {
                frame.push(Slide("Position of the part", Num::GifShift));
            }
            frame.push(Slide("Width", Num::GifWidth));
            more.push((Group::Frame, "Shape and size", format!("{}, {}", SHAPES[num(Num::GifShape) as usize], shown(Num::GifWidth, num(Num::GifWidth))), frame));
            if to != "mp4" {
                const LOOPS: &[&str] = &["Forever", "Once", "Several times"];
                let mut repeat = vec![Pick("", Num::GifLoop, LOOPS)];
                if num(Num::GifLoop) == 2 {
                    repeat.push(Slide("How often", Num::GifTimes));
                }
                more.push((Group::Repeat, "Repeat", LOOPS[num(Num::GifLoop) as usize].into(), repeat));
            }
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
            let mut save = vec![Pick("Format", Num::GifFormat, &["GIF", "MP4", "WebP"])];
            if to == "mp4" && s.moves() {
                save.push(Switch(Flag::KeepSound, glyph::VOLUME, "Keep the sound", "Forward, and up to 4x"));
            }
            if to == "gif" {
                save.push(Slide("Colors", Num::GifColors));
            }
            more.push((Group::Save, "New file", first_choice(s, &save), save));
            if to == "gif" {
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
        0 => rows.push(Samples),
        1 => {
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
        2 => {
            let mut color = vec![];
            if style != Style::Film {
                color.push(Pick("Letters", Num::AsciiColor, &["One color", "Original", "Palette"]));
                match num(Num::AsciiColor) {
                    0 => color.push(Color("Color", Paint::AsciiInk, INK_COLORS)),
                    2 => color.push(Palettes),
                    _ => {}
                }
            }
            color.push(Slide("Stronger colors", Num::AsciiBoost));
            color.push(Pick("Background", Num::AsciiBack, &["Dark", "Black", "Paper", "Own color", "Clear"]));
            if num(Num::AsciiBack) == 3 {
                color.push(Color("Background color", Paint::AsciiBack, GROUND_COLORS));
            }
            more.push((Group::Letters, "Color", String::new(), color));
            let mut light = vec![
                Pad([("Brightness", Num::AsciiBright), ("Contrast", Num::AsciiContrast)]),
                Switch(Flag::AsciiLevels, '\u{E9E9}', "Auto levels", "Uses the full range of light"),
                Switch(Flag::AsciiInvert, '\u{E793}', "Invert", ""),
                Slide("Gamma", Num::AsciiGamma),
                Slide("Hide shadows", Num::AsciiShadows),
            ];
            if style.cells() {
                light.push(Slide("Irregular", Num::AsciiRough));
            }
            more.push((Group::Shade, "Light", String::new(), light));
            let mut effects = vec![];
            if !s.moves() {
                effects.push(Switch(Flag::AsciiAnimate, glyph::PLAY, "Animate", "Makes a video of it"));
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
            let inside = extras_on(s, &list);
            effects.push(Extras(list));
            more.push((Group::Detail, "Effects", inside, effects));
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
        _ => {
            let mut save = vec![];
            if moves {
                save.push(Pick("Format", Num::AsciiFilm, &["MP4", "GIF", "WebP"]));
            } else {
                save.push(Pick("Format", Num::AsciiStill, if style.text() { &["PNG", "JPG", "WebP", "Text"] } else { &["PNG", "JPG", "WebP"] }));
            }
            if to != "txt" {
                save.push(Pick("Shorter side", Num::AsciiSize, &["As the file", "720 px", "1080 px", "4K"]));
            }
            if moves {
                if !s.moves() {
                    save.push(Slide("Length", Num::StillLength));
                }
                save.push(Slide("Frames per second", Num::AsciiFps));
            }
            if s.moves() && to == "mp4" {
                save.push(Switch(Flag::KeepSound, glyph::VOLUME, "Keep the sound", ""));
            }
            more.push((Group::Save, "New file", first_choice(s, &save), save));
        }
    }
    (rows, more)
}

/// The formats that the bar above the files offers, with the setting that holds the chosen one.
pub fn formats(s: &State) -> Option<(Num, &'static [&'static str])> {
    Some(match s.tool {
        Tool::Gif => (Num::GifFormat, &["GIF", "MP4", "WebP"]),
        Tool::Ascii if s.moves() || s.settings.on(Flag::AsciiAnimate) => (Num::AsciiFilm, &["MP4", "GIF", "WebP"]),
        Tool::Ascii if Style::ALL[s.settings.num(Num::AsciiStyle) as usize].text() => (Num::AsciiStill, &["PNG", "JPG", "WebP", "Text"]),
        Tool::Ascii => (Num::AsciiStill, &["PNG", "JPG", "WebP"]),
        _ => (Num::PhotoFormat, super::photo::formats()),
    })
}

/// The options at the right side of the editor, with the button that makes the file below them.
pub fn options(c: &mut Canvas, s: &mut State, hits: &mut Hits, all: Rect) {
    let title = if s.draws() { super::editor::drawing_name(s) } else { art::tool_name(s.tool) };
    super::editor::panel_title(c, all, title);
    let mut area = rect(all.x, TITLE_HEIGHT, all.w, all.h - TITLE_HEIGHT);
    let foot = home::export_height(s);
    area.h -= foot;
    home::export(c, s, hits, rect(area.x, area.y + area.h, area.w, foot));
    let (names, now) = s.studio_tabs();
    let draws = s.draws();
    // While the options are for a drawing, a click on any tab goes back to it.
    let now = if draws { usize::MAX } else { now };
    let own = if draws && s.gif() { super::film::tabs(s) } else { (&[][..], 0) };
    if own.0.is_empty() {
        cards::tabs(c, hits, area, names, now, Hit::StudioTab);
    } else {
        // A drawing in a GIF has a time too.
        cards::tabs(c, hits, area, own.0, own.1, |i| Hit::Do(super::editor::Do::Tab(i)));
    }
    (area.y, area.h) = (area.y + cards::TABS, area.h - cards::TABS);
    let at = s.editor.options_at;
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    if draws {
        c.clip(area);
        hits.range = Some((area.y, area.y + area.h));
        let y = super::editor::ink_rows(c, s, hits, area, area.y + 12.0 - at);
        hits.range = None;
        c.unclip();
        s.editor.options = area;
        return super::side::end_options(c, s, hits, area, y, at);
    }
    let (rows, more) = page(s);
    // The strength of an effect stays in view while its samples scroll.
    let fixed = rows.iter().position(|r| matches!(r, Row::Samples)).unwrap_or(0);
    let all = area;
    if fixed > 0 {
        let mut y = area.y + 16.0;
        for item in &rows[..fixed] {
            y += row(c, s, hits, x, y, w, item);
        }
        c.fill(rect(area.x + 1.0, y, area.w - 1.0, 1.0), 0.0, c.t.ink(0.08));
        (area.y, area.h) = (y + 1.0, (area.y + area.h - y - 1.0).max(1.0));
    }
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    let mut y = area.y + if fixed > 0 { 12.0 } else { 16.0 } - at;
    for item in &rows[fixed..] {
        y += row(c, s, hits, x, y, w, item);
    }
    // Cards alone start a little higher than rows.
    y += if rows.is_empty() { -4.0 } else { 4.0 };
    let (left, wide) = (area.x + cards::EDGE, area.w - 2.0 * cards::EDGE);
    for (group, title, inside, rows) in more.iter().filter(|m| !m.3.is_empty()) {
        y = cards::card(c, hits, left, y, wide, cards::about(s, *group, title, inside), |c, hits, x, y, w| rows.iter().fold(y, |y, item| y + row(c, s, hits, x, y, w, item)));
    }
    // The last tab is about the file.
    if now + 1 == names.len() {
        y = panel::hidden_info(c, s, hits, left, y, wide);
    }
    hits.range = None;
    c.unclip();
    s.editor.options = all;
    super::side::end_options(c, s, hits, area, y, at);
}

/// Draws an option. Returns its height with the space below.
fn row(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, item: &Row) -> f32 {
    let label = |c: &mut Canvas, text: &str| cards::label(c, text, x, y, w);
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
            26.0 + art::cards(c, hits, x, y + 26.0, w, *num, &items) + 16.0
        }
        Row::Switch(flag, icon, name, about) => art::switch(c, hits, x, y, w, Some(*icon), name, about, s.settings.on(*flag), Hit::Toggle(*flag)) + 10.0,
        Row::Color(name, paint, colors) => {
            label(c, name);
            27.0 + swatches(c, s, hits, x, y + 27.0, w, colors, s.settings.paint(*paint), |color| Hit::Paint(*paint, color), Hit::PickPaint(*paint)) + 16.0
        }
        Row::Text(name, hint, knob) => {
            label(c, name);
            field(c, s, hits, rect(x, y + 26.0, w, 32.0), &s.settings.letters, hint, *knob);
            26.0 + 32.0 + 16.0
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
        Row::Act(name, hit) => {
            cards::act(c, hits, rect(x, y, w, cards::BUTTON), name, true, *hit);
            cards::BUTTON + 14.0
        }
        Row::Note(text) => {
            cards::note(c, text, x, y, w) + 14.0
        }
        Row::Styles => {
            let now = s.settings.num(Num::AsciiStyle);
            // The tile has room for one word.
            let name = |i: usize| if i == 3 { "Tiles" } else { STYLES[i] };
            let items: Vec<_> = (0..STYLES.len()).map(|i| (name(i), now == i as i32, Hit::Set(Num::AsciiStyle, i as i32))).collect();
            cards::tiles(c, hits, x, y, w, 62.0, &items, |c, i, r, ink, _| art::style_picture(c, i, r, ink)) + 18.0
        }
        Row::Extras(list) => {
            let on = |num: Num| s.settings.num(num) != 0;
            let items: Vec<_> = list.iter().map(|(name, num, first)| (*name, on(*num), Hit::Set(*num, if on(*num) { 0 } else { *first }))).collect();
            let mut used = cards::tiles(c, hits, x, y, w, 56.0, &items, |c, i, r, ink, _| art::extra_picture(c, list[i].1, r, ink)) + 16.0;
            for (name, num, _) in list.iter().filter(|e| on(e.1)) {
                used += slide(c, s, hits, x, y + used, w, name, *num);
            }
            used
        }
        Row::Kinds => {
            let mut items = vec![("All", s.studio.kind == 0, Hit::Kind(0))];
            items.extend(Kind::ALL.iter().enumerate().map(|(i, k)| (k.name(), s.studio.kind == i + 1, Hit::Kind(i + 1))));
            choices(c, hits, x, y, w, &items) + 14.0
        }
        Row::Samples => samples(c, s, hits, x, y, w),
        Row::Pad(nums) => art::two_way(c, s, hits, x, y, w, *nums) + 10.0,
        Row::Curve => art::light_curve(c, s, hits, x, y, w, super::photo::CURVE) + 12.0,
        Row::Straighten => {
            title(c, "Straighten", x, y, w);
            let num = Num::PhotoLevel;
            number(c, hits, s, x + w, y - 1.0, &shown(num, s.settings.num(num)), Knob::Num(num), false);
            art::ruler(c, s, hits, rect(x, y + 32.0, w, 30.0), num);
            32.0 + 30.0 + 24.0
        }
        Row::Turns => {
            title(c, "Rotate", x, y, w);
            let step = w / 4.0;
            for (i, what) in [PhotoDo::Turn(false), PhotoDo::Turn(true), PhotoDo::Mirror(false), PhotoDo::Mirror(true)].into_iter().enumerate() {
                let r = rect(x + i as f32 * step + (step - 44.0) / 2.0, y + 32.0, 44.0, 40.0);
                let hover = hits.add(r, Hit::Photo(what));
                let warm = c.ease_on(("turn", i), hover);
                c.fill(r, small_radius(c), c.t.ink(0.10 * warm));
                art::turn_picture(c, i, r, c.t.ink(DIM + 0.15 + (TEXT - DIM - 0.15) * warm));
            }
            32.0 + 40.0 + 24.0
        }
        Row::Size => {
            title(c, "Crop size", x, y, w);
            let part = s.cut(Extent::Part).unwrap_or(100.0);
            let text = format!("{}%", (part * 10.0).round() / 10.0);
            let knob = Knob::Extent(Extent::Part);
            number(c, hits, s, x + w + 6.0, y - 1.0, &text, knob, false);
            art::drawn(c, hits, s, rect(x, y + 26.0, w, art::SLIDER), (part as f32 - 1.0) / 99.0, 0, knob);
            let (top, wide) = (y + 26.0 + art::SLIDER + 8.0, (w - 8.0) / 2.0);
            for (i, (name, cut)) in [("Width", Extent::Wide), ("Height", Extent::High)].into_iter().enumerate() {
                let r = rect(x + i as f32 * (wide + 8.0), top, wide, 32.0);
                let knob = Knob::Extent(cut);
                let hover = hits.add(r, Hit::Edit(knob, false));
                let warm = c.ease_on((knob, "warm"), hover);
                c.fill(r, small_radius(c), c.t.ink(0.06 + 0.05 * warm));
                c.text(name, rect(r.x + 10.0, r.y, 50.0, r.h), Regular, 12.5, Left, c.t.ink(DIM));
                let Some(now) = s.cut(cut) else { continue };
                number(c, hits, s, r.x + r.w - 4.0, r.y + 4.0, &format!("{now} px"), knob, false);
            }
            (top - y) + 32.0 + 24.0
        }
        Row::Shapes => {
            title(c, "Aspect ratio", x, y, w);
            let now = s.settings.num(Num::PhotoShape) as usize;
            let items: Vec<_> = super::photo::SHAPES.iter().enumerate().map(|(i, shape)| (shape.0, i == now, Hit::Set(Num::PhotoShape, i as i32))).collect();
            34.0 + cards::tiles(c, hits, x, y + 34.0, w, 62.0, &items, |c, i, r, ink, _| art::shape_picture(c, i, r.inset(0.0, 6.0), ink)) + 14.0
        }
    }
}

/// The user's own picture in every effect, filter or preset of the tab. A click takes one. Returns the height.
fn samples(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    const GAP: f32 = 8.0;
    const NAME: f32 = 25.0;
    let columns = ((w + GAP) / 78.0).floor().clamp(2.0, 6.0);
    let wide = (w + GAP) / columns - GAP;
    let high = (wide * 0.68).round();
    let (top, end) = hits.range.unwrap_or((0.0, c.h));
    let list = s.on_tab();
    for (n, i) in list.iter().copied().enumerate() {
        let t = rect(x + (n as f32 % columns) * (wide + GAP), y + (n as f32 / columns).floor() * (high + NAME), wide, high);
        if t.y + high + NAME < top || t.y > end {
            continue;
        }
        let on = s.sample_on(i);
        let hover = hits.add(rect(t.x, t.y, t.w, t.h + 20.0), Hit::Sample(i));
        let (warm, lit) = (c.ease_on(("sample", i, "warm"), hover), c.ease_on(("sample", i), on));
        c.fill(t, 6.0, c.t.ink(0.06));
        if let Some(Some(p)) = s.studio.samples.get(i) {
            let k = (t.w / p.w.max(1) as f32).max(t.h / p.h.max(1) as f32);
            let (w, h) = (p.w as f32 * k, p.h as f32 * k);
            c.picture_pixels(p, rect(t.x + (t.w - w) / 2.0, t.y + (t.h - h) / 2.0, w, h), t, t, 6.0, false);
        }
        c.stroke(t, 6.0, c.t.ink(0.10 + 0.25 * warm).blend(c.t.accent.alpha(1.0), lit));
        if on {
            c.stroke(t.inset(-1.0, -1.0), 7.0, c.t.accent.alpha(1.0));
        }
        let name = s.sample_name(i);
        let font = if on { Medium } else { Regular };
        // A long name gets a little smaller before it loses its end.
        let size = (11.0 * (wide + 4.0) / c.measure(name, font, 11.0)).clamp(9.5, 11.0);
        c.text(name, rect(t.x - 3.0, t.y + t.h + 2.0, t.w + 6.0, 18.0), font, size, Center, c.t.ink(if on || hover { TEXT } else { DIM + 0.1 }));
    }
    list.len().div_ceil(columns as usize) as f32 * (high + NAME) + 4.0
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
    art::named(c, s, hits, x, y, w, name, &shown(num, value), part, steps, Knob::Num(num))
}

/// The place of a slider that rests at its zero while the mouse is less than `near` away from it. Beyond that, the handle
/// follows a little behind, so that no number is skipped, and it reaches both ends.
pub fn hold_zero(part: f32, zero: f32, near: f32) -> f32 {
    let far = part - zero;
    let room = if far < 0.0 { zero } else { 1.0 - zero };
    if far.abs() <= near || room <= near { zero } else { zero + far.signum() * (far.abs() - near) / (room - near) * room }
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
    fn a_slider_rests_at_zero() {
        let at = |part: f32| (hold_zero(part, 0.5, 0.0125) * 900.0).round() as i32 - 450;
        assert_eq!([0.0, 0.488, 0.5, 0.512, 1.0].map(at), [-450, 0, 0, 0, 450]);
        // Small angles are still in reach right next to it.
        assert!((1..=5).contains(&at(0.516)) && (-5..=-1).contains(&at(0.484)));
    }

    #[test]
    fn a_gif_has_one_effect_and_one_filter() {
        let mut s = with(Tool::Gif);
        s.take_sample(5);
        s.take_sample(7);
        s.take_sample(EFFECTS.len() + 2);
        assert_eq!((s.settings.num(Num::GifEffect), s.settings.num(Num::GifFilter)), (7, 2));
        let on: Vec<usize> = (0..s.sample_orders().len()).filter(|i| s.sample_on(*i)).collect();
        assert_eq!((on, s.sample_name(EFFECTS.len() + 2)), (vec![7, EFFECTS.len() + 2], FILTERS[2]));
        s.studio.kind = 2;
        assert!(s.on_tab()[0] == 0 && s.on_tab()[1..].iter().all(|i| EFFECTS[*i].kind == Kind::ALL[1]));
        s.reset_studio();
        assert!(!s.studio_changed());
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
                    s.files = vec![if on == 1 { "a.mp4".into() } else { "a.png".into() }, "b.png".into()];
                    for num in [Num::GifLoop, Num::GifKey, Num::GifShape, Num::GifEffect, Num::GifFormat, Num::AsciiColor, Num::PhotoFormat, Num::PhotoFilter] {
                        s.settings.set_num(num, on.min(num.range().max));
                    }
                    s.settings.set_num(Num::AsciiStyle, look);
                    s.settings.set_num(Num::AsciiBack, on + 1);
                    ASCII_FLAGS.iter().for_each(|f| s.settings.set_flag(*f, on != 0));
                    for tab in 0..s.studio_tabs().0.len() {
                        s.studio.tabs = [tab; 3];
                        let (rows, more) = page(&s);
                        for row in rows.iter().chain(more.iter().flat_map(|m| &m.3)) {
                            match row {
                                Row::Slide(_, n) | Row::Pick(_, n, _) | Row::Cards(_, n, _) => _ = found.insert(*n as usize),
                                Row::Styles => _ = found.insert(Num::AsciiStyle as usize),
                                Row::Palettes => _ = found.insert(Num::AsciiPalette as usize),
                                Row::Straighten => _ = found.insert(Num::PhotoLevel as usize),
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
            // The timeline has the direction of a GIF and the length of a picture.
            let samples = [Num::GifEffect, Num::GifFilter, Num::PhotoFilter, Num::GifMotion, Num::StillLength].map(|n| n as usize);
            let lost: Vec<_> = (a as usize..=b as usize).filter(|n| !found.contains(n) && !samples.contains(n)).collect();
            assert!(lost.is_empty(), "{tool:?} {lost:?}, the first is {}", a as usize);
        }
    }

    #[test]
    fn one_card_is_open_at_a_time() {
        let mut s = State::new(Settings::default());
        s.set_tool(Tool::Photo);
        s.place_cards();
        s.first_card = Some(Group::Light);
        let open = |s: &State| [Group::Light, Group::Color, Group::Detail].map(|g| s.open(g));
        assert_eq!(open(&s), [true, false, false]);
        s.fold_card(Group::Detail);
        assert_eq!(open(&s), [false, false, true]);
        s.fold_card(Group::Detail);
        assert_eq!(open(&s), [false; 3]);
        // Another tab starts with its first card.
        s.open_tab(2);
        s.place_cards();
        assert_eq!(open(&s), [true, false, false]);
    }

    #[test]
    fn a_card_resets_only_its_own_options() {
        let mut s = with(Tool::Photo);
        s.studio.tabs[2] = 0;
        s.settings.set_num(Num::PhotoWarmth, 40);
        s.settings.set_num(Num::PhotoContrast, 20);
        s.settings.set_num(Num::PhotoBlur, 20);
        assert_eq!([Group::Light, Group::Color, Group::Detail, Group::File].map(|g| s.group_changed(g)), [true, true, true, false]);
        s.reset_group(Group::Color);
        assert_eq!([Num::PhotoWarmth, Num::PhotoContrast, Num::PhotoBlur].map(|n| s.settings.num(n)), [0, 20, 20]);
        let mut s = with(Tool::Pdf);
        s.settings.set_num(Num::PdfMargin, 10);
        s.settings.set_num(Num::PdfNumbers, 2);
        s.reset_group(Group::Pages);
        assert_eq!((s.settings.num(Num::PdfMargin), s.settings.num(Num::PdfNumbers), s.group_changed(Group::Numbers)), (0, 2, true));
    }

    #[test]
    fn numbers_read_as_they_show() {
        for num in [Num::GifSpeed, Num::AsciiGamma, Num::PhotoLevel, Num::PhotoHue, Num::StillLength, Num::AsciiBright, Num::GifWidth] {
            for value in [num.range().min, num.range().max] {
                assert_eq!(read(num, typed(num, value).parse().unwrap()), value, "{}", num.range().key);
            }
        }
        assert_eq!((shown(Num::GifSpeed, 3), shown(Num::AsciiGamma, 100)), ("1.5x".into(), "1.00".into()));
    }
}
