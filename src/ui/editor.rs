//! The large preview of a PDF, a video or a sound: the small pages at the side, the bar with the tools, the options, and what
//! the user draws and writes on the pages.

use super::art;
use super::film::{Cut, Film};
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::cards;
use super::panel;
use super::state::{Hit, Knob, MERGE_PAINTS, State};
use super::view::*;
use crate::engine::ink::{self, Grip, Ink, Kind, Look, Matrix, Point};
use super::state::Group;
use super::photo::PhotoDo;
use crate::engine::photo::WHOLE;
use crate::settings::{AUTO, Flag, Num, Paint, Settings, Tool};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum InkTool {
    /// Chooses a drawing, or moves the document.
    #[default]
    Select,
    Draw(Kind),
    Eraser,
}

const PENS: [Kind; 4] = [Kind::Pen, Kind::Brush, Kind::Nib, Kind::Marker];
/// The groups of the eraser, with the tool whose icon stands for each.
const GROUPS: [(&str, Kind); 4] = [("Pens", Kind::Pen), ("Highlighter", Kind::Marker), ("Shapes", Kind::Box), ("Text", Kind::Text)];
const SHAPES: [Kind; 5] = [Kind::Line, Kind::Arrow, Kind::Box, Kind::Ellipse, Kind::Step];

/// All tools with their keys.
pub const TOOLS: [(InkTool, char); 12] = [
    (InkTool::Select, 'V'),
    (InkTool::Draw(Kind::Pen), 'P'),
    (InkTool::Draw(Kind::Brush), 'B'),
    (InkTool::Draw(Kind::Nib), 'C'),
    (InkTool::Draw(Kind::Marker), 'H'),
    (InkTool::Draw(Kind::Line), 'L'),
    (InkTool::Draw(Kind::Arrow), 'A'),
    (InkTool::Draw(Kind::Box), 'R'),
    (InkTool::Draw(Kind::Ellipse), 'O'),
    (InkTool::Draw(Kind::Step), 'N'),
    (InkTool::Draw(Kind::Text), 'T'),
    (InkTool::Eraser, 'E'),
];

impl InkTool {
    pub fn name(self) -> &'static str {
        match self {
            InkTool::Select => "Select",
            InkTool::Draw(kind) => kind_name(kind),
            InkTool::Eraser => "Eraser",
        }
    }

    /// True if the bar has a button for only this tool.
    fn bar(self) -> bool {
        matches!(self, InkTool::Select | InkTool::Draw(Kind::Text) | InkTool::Eraser)
    }

    fn key(self) -> char {
        TOOLS.iter().find(|t| t.0 == self).map_or(' ', |t| t.1)
    }
}

/// The group of the eraser that a drawing belongs to.
fn group_of(kind: Kind) -> usize {
    match kind {
        Kind::Marker => 1,
        Kind::Text => 3,
        _ if kind.pen() => 0,
        _ => 2,
    }
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Pen => "Pen",
        Kind::Marker => "Highlighter",
        Kind::Brush => "Brush",
        Kind::Nib => "Calligraphy pen",
        Kind::Line => "Line",
        Kind::Arrow => "Arrow",
        Kind::Box => "Rectangle",
        Kind::Ellipse => "Ellipse",
        Kind::Step => "Step",
        Kind::Text => "Text",
    }
}

/// The colors of the options panel, five in a row.
const COLORS: [u32; 20] = [
    0x1A1A1A, 0x5F6368, 0x9AA0A6, 0xDADCE0, 0xFFFFFF, 0xF28B82, 0xFDD663, 0x81C995, 0x78D9EC, 0x8AB4F8, 0xE5484D, 0xFFD60A, 0x30A46C, 0x24C1E0,
    0x0090FF, 0xC5221F, 0xF76B15, 0x188038, 0x8E4EC6, 0x1967D2,
];

/// The smallest and the largest size.
fn size_range(kind: Option<Kind>) -> (f32, f32) {
    match kind {
        Some(Kind::Marker | Kind::Brush | Kind::Nib) => (2.0, 60.0),
        Some(Kind::Text) => (6.0, 144.0),
        Some(Kind::Step) => (12.0, 96.0),
        Some(_) => (0.5, 30.0),
        None => (4.0, 80.0),
    }
}

/// How the next drawing of a kind looks.
#[derive(Clone, PartialEq, Debug)]
struct Style {
    color: u32,
    size: f32,
    round: f32,
    alpha: f32,
    fill: bool,
    /// The pen makes straight lines.
    straight: bool,
    look: Look,
}

impl Style {
    fn new(kind: Kind) -> Style {
        let (color, size) = match kind {
            Kind::Marker => (0xFFD60A, 14.0),
            Kind::Brush | Kind::Nib => (0xE5484D, 8.0),
            Kind::Text => (0x1A1A1A, 14.0),
            Kind::Step => (0xE5484D, 26.0),
            _ => (0xE5484D, 3.0),
        };
        let (round, alpha) = (if kind == Kind::Box { 0.0 } else { 1.0 }, if kind == Kind::Marker { 0.4 } else { 1.0 });
        Style { color, size, round, alpha, fill: false, straight: false, look: Look::default() }
    }

    /// A video needs larger letters and lines than a page, and white is easier to read on it.
    fn on_film(kind: Kind) -> Style {
        let mut style = Style::new(kind);
        match kind {
            Kind::Text => (style.color, style.size, style.look.bold) = (0xFFFFFF, 40.0, true),
            Kind::Step => style.size = 44.0,
            Kind::Marker => style.size = 24.0,
            _ => style.size *= 2.0,
        }
        style
    }

    fn of(ink: &Ink, old: &Style) -> Style {
        Style {
            color: ink.color,
            size: ink.size / ink.unit.max(1e-3),
            round: ink.round,
            alpha: ink.alpha,
            fill: ink.fill,
            straight: old.straight,
            look: if ink.kind == Kind::Text { ink.look.clone() } else { old.look.clone() },
        }
    }

    fn put_on(&self, ink: &mut Ink) {
        let size = self.size * ink.unit;
        (ink.color, ink.round, ink.alpha, ink.fill) = (self.color, self.round, self.alpha, self.fill);
        if ink.kind == Kind::Text {
            ink.look = self.look.clone();
        }
        ink.size = size;
        ink.write();
    }
}

/// In the order of `Kind`, because it is their place in `Editor::styles`.
const KINDS: [Kind; 10] = [Kind::Pen, Kind::Marker, Kind::Brush, Kind::Nib, Kind::Line, Kind::Arrow, Kind::Box, Kind::Ellipse, Kind::Step, Kind::Text];

/// A number of the options that has a slider.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dial {
    Size,
    Round,
    Alpha,
    /// Of a clip of a video.
    Speed,
    Loud,
    Light,
    Contrast,
    Vivid,
    From,
    To,
    /// The size of its picture in the frame and its place, how long its sound fades, and its length.
    Zoom,
    X,
    Y,
    Rise,
    Fall,
    Span,
    /// How long a transition takes.
    Cross,
    /// Of a sound: its pitch, its tones, less noise, even loudness, and its place between left and right.
    Pitch,
    Bass,
    Middle,
    Treble,
    Clean,
    Even,
    Side,
    /// An option of the effect of a sound, and of the one of a picture.
    Tune(usize),
    Look(usize),
    /// Of a drawing on a video: how long it stays and how long it takes to appear.
    Long,
    Fade,
}

/// What a button of the editor does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Tool(InkTool),
    /// The buttons of the bar that take the last pen or the last shape.
    Draw,
    Shapes,
    Color(u32),
    /// Opens the color dialog of Windows.
    Mix,
    /// Removes a color that the user mixed, for the background or for drawings.
    Unmix(u32, bool),
    Straight(bool),
    Fill(bool),
    Bold,
    Italic,
    Under,
    Strike,
    Align(u8),
    Font,
    /// The eraser takes only what it touches.
    Part(bool),
    /// Turns a group of drawings on or off for the eraser.
    Take(usize),
    /// Removes the drawings of this page, or of all pages.
    Clear(bool),
    Undo,
    Redo,
    /// Changes between the whole page and its width.
    Fit,
    /// Shows or hides the small pages and the options.
    Pages,
    Options,
    /// Moves the bar to the top or to the bottom.
    Bar,
    /// For the chosen drawing, or else for the clip. Paste takes the last one that was cut or copied.
    Cut,
    Copy,
    Paste,
    Double,
    Delete,
    /// For a video: divides the drawing or the clip at the current place. The other two also remove what is left or right of it.
    Split,
    CutLeft,
    CutRight,
    TurnClip,
    Mirror,
    Flip,
    /// GIF Maker: the same button while the GIF plays both ways.
    Both,
    /// For a sound: plays it backwards, takes its pauses out, and gives it an effect.
    Back,
    Pauses,
    Effect(usize),
    /// Gives a picture an effect.
    Look(usize),
    /// Takes the changes of a clip in the open tab back, or gives them to all clips.
    PlainClip,
    AllClips,
    /// Opens a tab of the options.
    Tab(usize),
    /// Turns snapping in the timeline on or off.
    Snap,
    /// The timeline shows the whole video.
    WholeFilm,
    /// A drawing shows for the whole video.
    Always(bool),
    /// Shows a shorter (true) or a longer part of the video in the timeline.
    Longer(bool),
    /// For the chosen transition: its direction, its end, and the same one between all clips.
    Way(usize),
    DropJoin,
    AllJoins,
    /// The color of the bars of a clip or of the paper of a page. Without one, it has the color of all the others.
    Own(Option<u32>),
    /// Opens the color dialog of Windows for such a color.
    MixOwn,
    /// Gives the page or the clip a color of its own, or the one of the others again.
    HasOwn(bool),
    /// Turns the page on screen to the right.
    TurnPage,
}

/// What the mouse does while its button is down.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Work {
    Draw,
    /// Moves the chosen drawing. The point is the last place of the mouse.
    Move(Point),
    /// Changes its size. The point is the way from the mouse to the grip.
    Pull(Grip, Point),
    Erase(Point),
    /// Chooses letters.
    Letters,
}

#[derive(Clone, Copy)]
struct Held {
    page: usize,
    put: usize,
    work: Work,
}

/// What a press of the mouse on the document starts.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    /// Moves the document.
    Pan,
    /// Nothing more until the next press.
    Done,
    /// The drawing follows the mouse.
    Held,
}

/// The direction of a cursor with two arrows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Level,
    Upright,
    /// From the upper left to the lower right.
    Down,
    /// From the lower left to the upper right.
    Up,
}

type Inks = Vec<(PathBuf, Ink)>;
/// The pages that have a paper of their own: the file, the page from 0, and the color.
type Papers = Vec<(PathBuf, usize, u32)>;
/// The pages that the user turned on their own: the file, the page from 0, and the quarter turns to the right.
type Turns = Vec<(PathBuf, usize, i32)>;
/// The drawings, the clips, the papers and the turns, as an undo brings them back.
type Step = (Inks, Vec<Cut>, Papers, Turns);

/// A clip, or a drawing with its file and the tool that it was in.
#[derive(Clone)]
pub enum Copied {
    Clip(Cut),
    Ink(PathBuf, Ink, Tool),
}

pub struct Editor {
    pub tool: InkTool,
    /// The pen and the shape on the buttons of the bar.
    pen: Kind,
    shape: Kind,
    styles: [Style; 10],
    /// The looks for videos while a document is open, and the other way around.
    other: [Style; 10],
    on_film: bool,
    /// Image Editor and GIF Maker keep the steps with each file, so none are kept here.
    pub in_photo: bool,
    pub inks: Inks,
    pub papers: Papers,
    pub turns: Turns,
    pub film: Film,
    /// What Ctrl+C took. It stays when the files change.
    pub copied: Option<Copied>,
    /// Where the right-click menu opened: the second of the video or the page. Paste goes there.
    pub spot: Option<f64>,
    past: Vec<Step>,
    next: Vec<Step>,
    /// The text that takes the letters from the keyboard, its caret, and the other end of the chosen letters.
    pub typing: Option<usize>,
    caret: usize,
    anchor: usize,
    /// The chosen drawing.
    pub picked: Option<usize>,
    held: Option<Held>,
    /// Enter ended a menu or a number, so it must not start a new line in the text.
    pub skip_enter: bool,
    /// The last press on a drawing, to find a double-click.
    pressed: Option<(Instant, usize)>,
    /// A slider changes the chosen drawing.
    pub sliding: bool,
    /// The mouse went down next to the pages. If it does not move, the preview closes.
    pub blank: bool,
    /// The eraser takes only what it touches. Its width in points, and the groups that it takes.
    part: bool,
    rubber: f32,
    takes: [bool; 4],
    pub mouse: Point,
    /// The pages show their whole width, not their whole height.
    pub fit_wide: bool,
    /// The pages on screen, from the last paint.
    pub pages: Vec<(usize, Rect)>,
    /// The small pages: their place, how far they are scrolled, and how far they can go.
    pub side: Rect,
    pub side_at: f32,
    pub side_room: f32,
    side_page: usize,
    /// The options at the right: their place, how far they are scrolled, and how far they can go.
    pub options: Rect,
    pub options_at: f32,
    pub options_room: f32,
    /// The left end of the tools while they are in the bar at the top.
    pub top: Option<f32>,
}

impl Default for Editor {
    fn default() -> Self {
        Editor {
            tool: InkTool::Select,
            pen: Kind::Pen,
            shape: Kind::Box,
            styles: KINDS.map(Style::new),
            other: KINDS.map(Style::on_film),
            on_film: false,
            in_photo: false,
            inks: vec![],
            papers: vec![],
            turns: vec![],
            film: Film::default(),
            copied: None,
            spot: None,
            past: vec![],
            next: vec![],
            typing: None,
            caret: 0,
            anchor: 0,
            picked: None,
            held: None,
            skip_enter: false,
            pressed: None,
            sliding: false,
            blank: false,
            part: false,
            rubber: 12.0,
            takes: [true; 4],
            mouse: (0.0, 0.0),
            fit_wide: false,
            pages: vec![],
            side: Rect::default(),
            side_at: 0.0,
            side_room: 0.0,
            side_page: usize::MAX,
            options: Rect::default(),
            options_at: 0.0,
            options_room: 0.0,
            top: None,
        }
    }
}

impl Editor {
    fn step(&self) -> Step {
        (self.inks.clone(), self.film.cuts.clone(), self.papers.clone(), self.turns.clone())
    }

    pub fn save(&mut self) {
        if self.in_photo {
            return;
        }
        self.past.push(self.step());
        self.next.clear();
        if self.past.len() > 200 {
            self.past.remove(0);
        }
    }

    /// Documents and videos keep their own looks for the next drawing.
    fn wear(&mut self, film: bool) {
        if self.on_film != film {
            self.on_film = film;
            std::mem::swap(&mut self.styles, &mut self.other);
        }
    }

    pub fn forget(&mut self) {
        (self.past, self.next, self.typing, self.held, self.picked) = (vec![], vec![], None, None, None);
        (self.film.clip, self.film.joint) = (None, None);
    }

    /// The drawing that the options change.
    pub fn target(&self) -> Option<usize> {
        self.typing.or(self.picked).filter(|i| *i < self.inks.len())
    }

    /// The kind that the options are for.
    fn kind(&self) -> Option<Kind> {
        match (self.target(), self.tool) {
            (Some(i), _) => Some(self.inks[i].1.kind),
            (None, InkTool::Draw(kind)) => Some(kind),
            _ => None,
        }
    }

    fn style(&self) -> Option<&Style> {
        self.kind().map(|k| &self.styles[k as usize])
    }

    /// The options show the look of this drawing.
    pub fn show_style(&mut self, i: usize) {
        if let Some((_, ink)) = self.inks.get(i) {
            let style = &mut self.styles[ink.kind as usize];
            *style = Style::of(ink, style);
        }
    }

    pub fn can_copy(&self) -> Option<String> {
        let (a, b) = self.chosen();
        let text = &self.inks.get(self.typing?)?.1.text;
        (a < b).then(|| text.chars().skip(a).take(b - a).collect())
    }

    /// The chosen letters.
    fn chosen(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
}

/// The end of a line at a multiple of 45 degrees.
fn snap(from: Point, to: Point) -> Point {
    let (x, y) = (to.0 - from.0, to.1 - from.1);
    let step = std::f32::consts::FRAC_PI_4;
    let turn = (y.atan2(x) / step).round() * step;
    let long = x * turn.cos() + y * turn.sin();
    (from.0 + long * turn.cos(), from.1 + long * turn.sin())
}

/// Two corners with equal sides.
fn square(from: Point, to: Point) -> Point {
    let (x, y) = (to.0 - from.0, to.1 - from.1);
    let long = x.abs().max(y.abs());
    (from.0 + long.copysign(x), from.1 + long.copysign(y))
}

impl State {
    /// True while the large preview shows a document that takes drawings.
    pub fn edits(&self) -> bool {
        if self.sketches() {
            return self.large && !self.crops() && !self.studio.original && self.studio.problem.is_none() && self.photo_size().is_some();
        }
        self.large && self.merge() && (self.in_pages() && self.scrolls() || self.film() && self.draft.as_ref().is_some_and(|d| d.problem.is_none() && !d.sizes.is_empty()) || self.tape() && self.draft.as_ref().is_some_and(|d| d.problem.is_none() && !d.loud.is_empty()))
    }

    /// The way from a page of a file to the screen.
    fn way(&self, page: usize, put: usize, r: Rect) -> Option<Matrix> {
        if self.sketches() {
            return Some(ink::on_photo(self.photo_size()?, self.photo_part(), [r.x, r.y, r.w, r.h]));
        }
        let d = self.draft.as_ref()?;
        let k = (r.w / d.sizes.get(page)?.0.max(1.0)) as f64;
        Some(ink::both(d.puts.get(page)?.get(put)?.m, [k, 0.0, 0.0, k, r.x as f64, r.y as f64]))
    }

    /// The part of the picture that is on screen.
    fn photo_part(&self) -> [f32; 4] {
        if self.crops() {
            WHOLE
        } else if self.photo() {
            self.photos.crop.0
        } else {
            // A GIF with another shape shows a part too.
            self.stage().map_or(WHOLE, |s| crate::engine::studio::part(&self.studio_order(), (s.from.0 as u32, s.from.1 as u32)))
        }
    }

    /// How many pages of files are on a page of the new file. A picture counts as one.
    fn put_count(&self, page: usize) -> usize {
        if self.sketches() { 1 } else { self.draft.as_ref().and_then(|d| d.puts.get(page)).map_or(0, Vec::len) }
    }

    fn page_area(&self, page: usize) -> Option<Rect> {
        self.editor.pages.iter().find(|p| p.0 == page).map(|p| p.1)
    }

    /// The page of a file under the mouse. Next to it, the nearest one on the same page of the new file.
    fn put_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let (page, r) = *self.editor.pages.iter().find(|p| p.1.contains(x, y))?;
        if self.sketches() {
            return Some((page, 0));
        }
        let puts = self.draft.as_ref()?.puts.get(page)?;
        let away = |i: usize| {
            let (px, py) = ink::moved(ink::inverse(self.way(page, i, r)?), (x, y));
            let (w, h) = puts[i].size;
            let k = ink::scale_of(puts[i].m) as f32;
            Some((px - px.clamp(0.0, w)).hypot(py - py.clamp(0.0, h)) * k)
        };
        let near = (0..puts.len()).filter_map(|i| Some((i, away(i)?))).min_by(|a, b| a.1.total_cmp(&b.1))?;
        Some((page, near.0))
    }

    /// The mouse on the page of the file, and the size of one of its points on the screen.
    fn on_page(&self, page: usize, put: usize, at: Point) -> Option<(Point, f32)> {
        let m = self.way(page, put, self.page_area(page)?)?;
        Some((ink::moved(ink::inverse(m), at), ink::scale_of(m).max(1e-6) as f32))
    }

    /// The file and its page.
    fn source_of(&self, page: usize, put: usize) -> Option<(PathBuf, usize)> {
        if self.sketches() {
            return Some((self.files.get(self.selected)?.clone(), 0));
        }
        let d = self.draft.as_ref()?;
        let p = d.puts.get(page)?.get(put)?;
        Some((d.order.get(p.file)?.clone(), p.page))
    }

    /// True if a drawing is on this page. On a video it also needs the right time.
    fn is_on(&self, page: usize, put: usize, (file, ink): &(PathBuf, Ink)) -> bool {
        if self.moving() {
            return self.ink_shows(file, ink);
        }
        self.source_of(page, put).is_some_and(|s| s.0 == *file && s.1 == ink.page)
    }

    /// Where a drawing is on the screen, on the page nearest to the mouse.
    fn place_of(&self, i: usize, (x, y): Point) -> Option<(usize, usize)> {
        let one = self.editor.inks.get(i)?;
        let away = |r: Rect| (x - x.clamp(r.x, r.x + r.w)).hypot(y - y.clamp(r.y, r.y + r.h));
        let all = self.editor.pages.iter().flat_map(|p| (0..self.put_count(p.0)).map(|put| (p.0, put, away(p.1))));
        let own = all.filter(|p| self.is_on(p.0, p.1, one));
        own.min_by(|a, b| a.2.total_cmp(&b.2)).map(|p| (p.0, p.1))
    }

    /// The upper one of the drawings at this place.
    fn ink_at(&self, page: usize, put: usize, at: Point, room: f32) -> Option<usize> {
        self.editor.inks.iter().rposition(|i| i.1.touches(at, room) && self.is_on(page, put, i))
    }

    /// The grip of the chosen drawing under the mouse.
    fn grip_at(&self, mouse: Point) -> Option<(usize, usize, Grip, Point)> {
        let i = self.editor.picked?;
        let (page, put) = self.place_of(i, mouse)?;
        let m = self.way(page, put, self.page_area(page)?)?;
        let near = |p: Point| (p.0 - mouse.0).hypot(p.1 - mouse.1);
        let grips = self.editor.inks[i].1.grips().into_iter().map(|(g, p)| (g, p, near(ink::moved(m, p))));
        // The grips of a small drawing leave room to move it.
        let b = self.editor.inks[i].1.bounds();
        let small = (b[2] - b[0]).max(b[3] - b[1]) * ink::scale_of(m) as f32;
        let reach = (small / 4.0).clamp(4.0, 9.0);
        let (grip, p, _) = grips.filter(|g| g.2 <= reach).min_by(|a, b| a.2.total_cmp(&b.2))?;
        Some((page, put, grip, p))
    }

    /// The chosen drawing, if this place is inside its frame. The inside of an empty box counts too.
    fn picked_at(&self, page: usize, put: usize, at: Point) -> Option<usize> {
        let i = self.editor.picked?;
        let one = self.editor.inks.get(i)?;
        let b = one.1.bounds();
        let here = self.is_on(page, put, one);
        (here && at.0 >= b[0] && at.0 <= b[2] && at.1 >= b[1] && at.1 <= b[3]).then_some(i)
    }

    /// What the mouse can take with the select tool: a grip or a drawing.
    pub fn over_ink(&self) -> bool {
        let (x, y) = self.editor.mouse;
        let found = || {
            let (page, put) = self.put_at(x, y)?;
            let (at, k) = self.on_page(page, put, (x, y))?;
            self.picked_at(page, put, at).or(self.ink_at(page, put, at, 5.0 / k))
        };
        self.grip_at((x, y)).is_some() || found().is_some()
    }

    /// The way in which the grip under the mouse, or the one that it pulls, changes the drawing.
    pub fn pull_way(&self) -> Option<Way> {
        let i = self.editor.picked?;
        let (page, put, grip) = match self.editor.held {
            Some(Held { page, put, work: Work::Pull(grip, _) }) => (page, put, grip),
            Some(_) => return None,
            None => self.grip_at(self.editor.mouse).map(|g| (g.0, g.1, g.2))?,
        };
        let ink = &self.editor.inks.get(i)?.1;
        let m = self.way(page, put, self.page_area(page)?)?;
        let at = ink.grips().into_iter().find(|g| g.0 == grip)?.1;
        let b = ink.bounds();
        // From the part that stays to the grip, as the user sees it on the screen.
        let from = match grip {
            Grip::End(end) => ink.points[1 - end.min(1)],
            Grip::Wide => ink.in_text((0.0, ink.letters.size.1 / 2.0)),
            Grip::Corner(_) => ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0),
        };
        let (from, to) = (ink::moved(m, from), ink::moved(m, at));
        let (x, y) = (to.0 - from.0, to.1 - from.1);
        let slope = if x * y >= 0.0 { Way::Down } else { Way::Up };
        Some(match grip {
            Grip::Corner(_) => slope,
            _ if y.abs() < x.abs() * 0.414 => Way::Level,
            _ if x.abs() < y.abs() * 0.414 => Way::Upright,
            _ => slope,
        })
    }

    pub fn pick_tool(&mut self, tool: InkTool) {
        self.finish_text();
        if self.sketches() && tool != InkTool::Select {
            // The frame and the picture as it was take no drawings.
            self.studio.original = false;
            self.leave_crop();
        }
        let e = &mut self.editor;
        (e.picked, e.tool, e.film.joint) = (None, tool, None);
        match tool {
            InkTool::Draw(kind) if kind.pen() => e.pen = kind,
            InkTool::Draw(kind) if SHAPES.contains(&kind) => e.shape = kind,
            _ => {}
        }
    }

    /// The tool that a button takes.
    pub fn tool_of(&self, what: Do) -> Option<InkTool> {
        match what {
            Do::Tool(tool) => Some(tool),
            Do::Draw => Some(InkTool::Draw(self.editor.pen)),
            Do::Shapes => Some(InkTool::Draw(self.editor.shape)),
            _ => None,
        }
    }

    /// Changes the look of the chosen drawing and of the next ones.
    fn restyle(&mut self, change: impl FnOnce(&mut Style)) {
        let e = &mut self.editor;
        let Some(kind) = e.kind() else { return };
        let i = kind as usize;
        let old = e.styles[i].clone();
        change(&mut e.styles[i]);
        let new = e.styles[i].clone();
        if new == old {
            return;
        }
        // The shapes and the pens share their color. A brush needs more width than a line.
        let line = |k: Kind| !matches!(k, Kind::Marker | Kind::Text);
        let own = |k: Kind| matches!(k, Kind::Step | Kind::Brush | Kind::Nib);
        for other in KINDS.into_iter().filter(|k| line(*k) && line(kind)) {
            let style = &mut e.styles[other as usize];
            style.color = new.color;
            if !own(other) && !own(kind) {
                style.size = new.size;
            }
        }
        let Some(target) = e.target().filter(|_| self.running.is_none()) else { return };
        let single = e.typing.is_none() && !e.sliding;
        if single {
            e.save();
        }
        new.put_on(&mut e.inks[target].1);
        if single {
            self.ink_changed();
        }
    }

    pub fn dial(&self, dial: Dial) -> f32 {
        if let Some(value) = self.film_dial(dial) {
            return value;
        }
        let Some(style) = self.editor.style() else { return self.editor.rubber };
        match dial {
            Dial::Size => style.size,
            Dial::Round => style.round * 100.0,
            _ => style.alpha * 100.0,
        }
    }

    pub fn set_dial(&mut self, dial: Dial, value: f32) {
        if self.set_film_dial(dial, value) {
            return;
        }
        let (low, high) = size_range(self.editor.kind());
        let size = value.clamp(low, high);
        if self.editor.kind().is_none() {
            self.editor.rubber = size;
        }
        self.restyle(|s| match dial {
            Dial::Size => s.size = size,
            Dial::Round => s.round = (value / 100.0).clamp(0.0, 1.0),
            _ => s.alpha = (value / 100.0).clamp(0.05, 1.0),
        });
    }

    /// Where a number is on its slider. Small sizes get more room.
    fn dial_part(&self, dial: Dial) -> f32 {
        if let Some(part) = self.film_dial_part(dial) {
            return part;
        }
        let (low, high) = size_range(self.editor.kind());
        match dial {
            Dial::Size => ((self.dial(dial) - low) / (high - low)).clamp(0.0, 1.0).sqrt(),
            _ => self.dial(dial) / 100.0,
        }
    }

    pub fn slide_dial(&mut self, dial: Dial, part: f32) {
        if !self.editor.sliding {
            if self.clip_dial(dial) {
                self.save_clip();
            }
            self.editor.sliding = true;
            if !self.clip_dial(dial) && self.editor.typing.is_none() && self.editor.picked.is_some() {
                self.editor.save();
            }
        }
        if let Some(value) = self.film_value(dial, part) {
            return self.set_dial(dial, value);
        }
        let (low, high) = size_range(self.editor.kind());
        let value = match dial {
            Dial::Size => low + part * part * (high - low),
            _ => (part * 20.0).round() * 5.0,
        };
        let step = if dial == Dial::Size && value < 10.0 { 0.5 } else { 1.0 };
        self.set_dial(dial, (value / step).round() * step);
    }

    pub fn end_dial(&mut self) {
        let e = &mut self.editor;
        if std::mem::take(&mut e.sliding) && e.typing.is_none() && (e.picked.is_some() || e.film.clip.is_some() || !e.film.cuts.is_empty()) {
            self.ink_changed();
        }
    }

    /// The color of the chosen drawing or of the tool.
    pub fn ink_color(&self) -> Option<u32> {
        self.editor.style().map(|s| s.color)
    }

    /// Uses a color that the user mixed, and keeps it.
    pub fn mix_ink(&mut self, color: u32) {
        if !COLORS.contains(&color) {
            self.settings.add_color(color, false);
        }
        self.act_ink(Do::Color(color));
    }

    /// The colors of the pages of a file that have their own.
    pub fn papers_of(&self, file: &PathBuf) -> Vec<(usize, u32)> {
        self.editor.papers.iter().filter(|p| p.0 == *file).map(|p| (p.1, p.2)).collect()
    }

    /// The pages of the files on a page of the new file.
    fn sources_of(&self, page: usize) -> Vec<(PathBuf, usize)> {
        (0..self.put_count(page)).filter_map(|put| self.source_of(page, put)).collect()
    }

    /// The own color of a page of the new file. On a sheet for several pages, the first one that has a color decides.
    fn own_paper(&self, page: usize) -> Option<u32> {
        if self.editor.papers.is_empty() {
            return None;
        }
        let of = |(file, page): (PathBuf, usize)| self.editor.papers.iter().find(|p| p.0 == file && p.1 == page).map(|p| p.2);
        self.sources_of(page).into_iter().find_map(of)
    }

    pub fn paper_of(&self, page: usize) -> Color {
        self.own_paper(page).map_or(self.paper_color(), Color::rgb)
    }

    /// The first page that a file gives to the merge, from 0.
    fn first_page(&self, i: usize) -> usize {
        let part = self.part(i).0;
        if part.is_empty() { 0 } else { crate::engine::pages::pick(part, 99_999).map_or(0, |p| p[0]) }
    }

    /// The paper of the first page that a file gives to the merge.
    pub fn file_paper(&self, i: usize) -> u32 {
        let own = self.files.get(i).filter(|_| !self.editor.papers.is_empty()).map(|f| self.papers_of(f)).unwrap_or_default();
        let color = if own.is_empty() { None } else { own.iter().find(|p| p.0 == self.first_page(i)).map(|p| p.1) };
        color.unwrap_or(self.settings.paint(Paint::Page))
    }

    /// The pages of a file that the user turned on their own.
    pub fn turns_of(&self, file: &PathBuf) -> Vec<(usize, i32)> {
        self.editor.turns.iter().filter(|t| t.0 == *file).map(|t| (t.1, t.2)).collect()
    }

    /// The quarter turns of the finished page that holds this page of a file.
    fn page_turn(&self, file: &PathBuf, page: usize) -> i32 {
        self.editor.turns.iter().find(|t| t.0 == *file && t.1 == page).map_or(0, |t| t.2)
    }

    /// The same for the first page that a file gives to the merge.
    pub fn first_turn(&self, i: usize) -> i32 {
        match self.files.get(i) {
            Some(file) if !self.editor.turns.is_empty() => self.page_turn(file, self.first_page(i)),
            _ => 0,
        }
    }

    /// Turns the page on screen to the right, with its paper and everything on it.
    /// A sheet for several pages turns as a whole, so all of them get the same turn.
    fn turn_page(&mut self) {
        let pages = self.sources_of(self.scroll.page);
        if self.running.is_some() || self.film() || pages.is_empty() {
            return;
        }
        self.finish_text();
        self.editor.save();
        let next = (self.page_turn(&pages[0].0, pages[0].1) + 1) % 4;
        let turns = &mut self.editor.turns;
        turns.retain(|t| !pages.iter().any(|(file, page)| t.0 == *file && t.1 == *page));
        if next != 0 {
            turns.extend(pages.into_iter().map(|(file, page)| (file, page, next)));
        }
        self.ink_changed();
    }

    /// The own color of the chosen clip or of the page on screen.
    fn own_color(&self) -> Option<u32> {
        if self.film() { self.clip_now().and_then(|i| self.cuts().get(i)?.touch.bars) } else { self.own_paper(self.scroll.page) }
    }

    /// The color that the dialog starts with.
    pub fn own_shown(&self) -> u32 {
        let paint = if self.film() { Paint::Bars } else { Paint::Page };
        self.own_color().unwrap_or(self.settings.paint(paint))
    }

    fn set_own(&mut self, color: Option<u32>) {
        if self.film() {
            return self.change_clip(|c| c.touch.bars = color);
        }
        let pages = self.sources_of(self.scroll.page);
        if self.running.is_some() || pages.is_empty() {
            return;
        }
        self.finish_text();
        self.editor.save();
        self.editor.papers.retain(|p| !pages.iter().any(|q| q.0 == p.0 && q.1 == p.1));
        if let Some(color) = color {
            self.editor.papers.extend(pages.into_iter().map(|(file, page)| (file, page, color)));
        }
        self.ink_changed();
    }

    /// Uses a color that the user mixed for one clip or one page, and keeps it for all backgrounds.
    pub fn mix_own(&mut self, color: u32) {
        if !super::merge::PAPER_COLORS.contains(&color) {
            self.settings.add_color(color, true);
        }
        self.set_own(Some(color));
    }

    /// Sets a background to a color that the user mixed, and keeps it for all backgrounds.
    pub fn mix_backdrop(&mut self, paint: Paint, color: u32) {
        let known = match paint {
            Paint::Page | Paint::Bars => super::merge::PAPER_COLORS,
            _ => PREVIEWS,
        };
        if !known.contains(&color) {
            self.settings.add_color(color, true);
        }
        self.settings.set_paint(paint, color);
    }

    /// Forgets a color that the user mixed. The drawings keep it, but the tools go back to their first color.
    fn unmix(&mut self, color: u32, back: bool) {
        self.settings.own_colors(back).retain(|c| *c != color);
        if back {
            let first = Settings::default();
            for paint in [Paint::Preview, Paint::Page, Paint::Bars] {
                if self.settings.paint(paint) == color && first.paint(paint) != color {
                    self.settings.set_paint(paint, first.paint(paint));
                    if MERGE_PAINTS.contains(&paint) && self.merge() && self.running.is_none() {
                        self.outdate();
                    }
                }
            }
            return;
        }
        let chosen = self.editor.target().map(|i| self.editor.inks[i].1.kind);
        for kind in KINDS.into_iter().filter(|k| Some(*k) != chosen) {
            let style = &mut self.editor.styles[kind as usize];
            if style.color == color {
                style.color = if self.editor.on_film { Style::on_film(kind) } else { Style::new(kind) }.color;
            }
        }
    }

    pub fn set_font(&mut self, font: String) {
        self.restyle(|s| s.look.font = font);
    }

    pub fn text_font(&self) -> &str {
        &self.editor.styles[Kind::Text as usize].look.font
    }

    /// Runs a button. The window does the rest: the menu of the fonts and what the settings keep.
    pub fn act_ink(&mut self, what: Do) {
        if self.act_edit(what) || self.act_film(what) {
            return;
        }
        if let Some(tool) = self.tool_of(what) {
            // A second click on a button of the bar goes back to Select. The panel only chooses.
            let again = tool == self.editor.tool && (tool.bar() || !matches!(what, Do::Tool(_)));
            return self.pick_tool(if again { InkTool::Select } else { tool });
        }
        match what {
            Do::Color(color) => self.restyle(|s| s.color = color),
            Do::Straight(on) => self.restyle(|s| s.straight = on),
            Do::Fill(on) => self.restyle(|s| s.fill = on),
            Do::Bold => self.restyle(|s| s.look.bold = !s.look.bold),
            Do::Italic => self.restyle(|s| s.look.italic = !s.look.italic),
            Do::Under => self.restyle(|s| s.look.under = !s.look.under),
            Do::Strike => self.restyle(|s| s.look.strike = !s.look.strike),
            Do::Align(align) => self.restyle(|s| s.look.align = align),
            Do::Part(on) => self.editor.part = on,
            Do::Take(group) => {
                let takes = &mut self.editor.takes;
                takes[group] = !takes[group];
                // An eraser for nothing is of no use.
                if *takes == [false; 4] {
                    *takes = [true; 4];
                }
            }
            Do::Clear(all) => self.clear_inks(all),
            Do::Undo => self.undo_ink(false),
            Do::Redo => self.undo_ink(true),
            Do::Fit => {
                self.editor.fit_wide = !self.editor.fit_wide && !self.film();
                self.lens.zoom = 1.0;
                self.lens.center.0 = 0.5;
            }
            Do::Unmix(color, back) => self.unmix(color, back),
            Do::Own(color) => self.set_own(color),
            Do::HasOwn(on) => self.set_own(on.then(|| self.own_shown())),
            Do::TurnPage => self.turn_page(),
            Do::Tool(_) | Do::Draw | Do::Shapes | Do::Font | Do::Mix | Do::Pages | Do::Options | Do::Bar => {}
            _ => {}
        }
    }

    /// True if the eraser takes a drawing of the page on screen, or of any page.
    fn clears(&self, all: bool, one: &(PathBuf, Ink)) -> bool {
        let page = if self.film() { 0 } else { self.scroll.page };
        let here = || (0..self.put_count(page)).any(|put| self.is_on(page, put, one));
        self.editor.takes[group_of(one.1.kind)] && (all || here())
    }

    fn can_clear(&self, all: bool) -> bool {
        self.running.is_none() && self.editor.inks.iter().any(|i| self.clears(all, i))
    }

    fn clear_inks(&mut self, all: bool) {
        if !self.can_clear(all) {
            return;
        }
        self.editor.save();
        let kept = self.editor.inks.iter().filter(|i| !self.clears(all, i)).cloned().collect();
        self.editor.inks = kept;
        self.ink_changed();
    }

    /// Undo and redo with their icons, and if they have something to do.
    pub fn steps(&self) -> [(Do, char, bool); 2] {
        let e = &self.editor;
        let (back, again) = if self.sketches() { (self.photo_steps(false) || e.typing.is_some(), self.photo_steps(true)) } else { (!e.past.is_empty(), !e.next.is_empty()) };
        [(Do::Undo, glyph::UNDO, back), (Do::Redo, '\u{E7A6}', again)]
    }

    /// Runs an action for the chosen drawing or clip. Returns false if it is not one.
    fn act_edit(&mut self, what: Do) -> bool {
        match what {
            Do::Copy => self.copy(),
            Do::Cut if self.can_delete() => {
                self.copy();
                self.delete();
            }
            Do::Paste => self.paste(),
            Do::Double => self.double(),
            Do::Delete => self.delete(),
            Do::Cut => {}
            _ => return false,
        }
        true
    }

    fn copy(&mut self) {
        self.finish_text();
        let (e, film) = (&self.editor, self.lined() && self.divides());
        let new = match e.picked.and_then(|i| e.inks.get(i)) {
            Some((file, ink)) => Some(Copied::Ink(file.clone(), ink.clone(), self.tool)),
            None if film => self.clip_now().and_then(|i| self.cuts().get(i).cloned()).map(Copied::Clip),
            None => None,
        };
        if new.is_some() {
            // The clip is what goes away after a cut, not its effect.
            self.editor.film.drop_choice();
            self.editor.copied = new;
        }
    }

    pub fn can_paste(&self) -> bool {
        self.running.is_none()
            && match &self.editor.copied {
                Some(Copied::Clip(cut)) if self.gif() => self.divides() && self.files.get(self.selected) == Some(&cut.file),
                Some(Copied::Clip(cut)) => self.timed() && crate::formats::detect(&cut.file).is_some_and(|f| (f.family == crate::formats::Family::Audio) == self.tape()),
                // The points of a video, a picture and a page have different places.
                Some(Copied::Ink(_, _, tool)) => *tool == self.tool && (!self.sketches() || self.edits()),
                None => false,
            }
    }

    fn paste(&mut self) {
        let spot = self.editor.spot.take();
        if !self.can_paste() {
            return;
        }
        let at = spot.unwrap_or_else(|| self.place());
        match self.editor.copied.clone() {
            Some(Copied::Clip(cut)) => self.paste_clip(cut, at),
            Some(Copied::Ink(_, mut ink, Tool::Photo | Tool::Gif)) => {
                self.finish_text();
                let (Some(file), Some(size)) = (self.files.get(self.selected).cloned(), self.photo_size()) else { return };
                // On another picture it stays in the part that is on screen.
                let ((w, h), [l, t, cw, ch], b) = (ink::layer(size), self.photo_part(), ink.bounds());
                let into = |a: f32, b: f32, from: f32, part: f32, all: f32| {
                    let low = (from - 0.5) * all;
                    ((a + b) / 2.0).clamp(low, low + part * all) - (a + b) / 2.0
                };
                ink.shift(into(b[0], b[2], l, cw, w), into(b[1], b[3], t, ch, h));
                self.add_ink(file, ink);
            }
            Some(Copied::Ink(_, mut ink, Tool::Video | Tool::Audio)) => {
                self.finish_text();
                if let Some((file, from)) = self.anchor(at) {
                    ink.from = from;
                    self.add_ink(file, ink);
                    self.seek(at + 0.01);
                }
            }
            Some(Copied::Ink(file, mut ink, _)) => {
                self.finish_text();
                let Some(d) = &self.draft else { return };
                let puts = d.puts.get(at.max(0.0) as usize).map_or(&[][..], |p| p);
                // On another page it takes the same place, as far as the page is large enough.
                let own = puts.iter().find(|p| p.page == ink.page && d.order.get(p.file) == Some(&file));
                let Some(put) = own.or(puts.first()) else { return };
                let Some(file) = d.order.get(put.file).cloned() else { return };
                let b = ink.bounds();
                let into = |a: f32, b: f32, most: f32| ((a + b) / 2.0).clamp(0.0, most) - (a + b) / 2.0;
                let (x, y) = (into(b[0], b[2], put.size.0), into(b[1], b[3], put.size.1));
                ink.page = put.page;
                ink.shift(x, y);
                self.add_ink(file, ink);
            }
            None => {}
        }
    }

    /// Puts in a copy of a drawing and chooses it. It never covers another copy exactly.
    fn add_ink(&mut self, file: PathBuf, mut ink: Ink) {
        let turn = self.ink_turn(&file, ink.page);
        let same = |s: &State, ink: &Ink| {
            let close = |a: f32, b: f32| (a - b).abs() < 1.0;
            let equal = |o: &[f32; 4]| ink.bounds().iter().zip(o).all(|(a, b)| close(*a, *b));
            let time = |o: &Ink| !s.moving() || o.always || ink.always || (o.from - ink.from).abs() < ink.long.min(o.long);
            s.editor.inks.iter().any(|(f, o)| *f == file && o.page == ink.page && o.kind == ink.kind && equal(&o.bounds()) && time(o))
        };
        let (x, y) = ink::unturn((12.0 * ink.unit, 12.0 * ink.unit), turn);
        while same(self, &ink) {
            ink.shift(x, y);
        }
        self.pick_tool(InkTool::Select);
        self.editor.save();
        self.editor.inks.push((file, ink));
        let last = self.editor.inks.len() - 1;
        self.editor.film.clip = None;
        self.editor.picked = Some(last);
        self.editor.show_style(last);
        self.ink_changed();
    }

    fn double(&mut self) {
        if self.running.is_some() {
            return;
        }
        self.finish_text();
        match self.editor.picked.and_then(|i| self.editor.inks.get(i)).cloned() {
            Some((file, ink)) => self.add_ink(file, ink),
            None if self.lined() => self.copy_clip(),
            None => {}
        }
    }

    /// True if Delete has a drawing or a clip to remove.
    pub fn can_delete(&self) -> bool {
        self.running.is_none() && (self.editor.target().is_some() || self.joint_now().is_some() || self.lined() && self.can_drop_clip())
    }

    fn delete(&mut self) {
        self.finish_text();
        if self.editor.picked.is_some() {
            self.remove_ink();
        } else if self.joint_now().is_some() {
            self.drop_joint();
        } else if self.lined() {
            self.drop_clip();
        }
    }

    /// A right click in the editor chooses what is under the mouse. Returns true if a menu opens.
    pub fn press_right(&mut self, x: f32, y: f32) -> bool {
        if !self.edits() || self.running.is_some() || self.editor.held.is_some() {
            return false;
        }
        self.finish_text();
        self.editor.mouse = (x, y);
        if self.lined() && self.editor.film.area.contains(x, y) {
            return self.right_film(x, y);
        }
        if self.tape() {
            return false;
        }
        let spot = self.put_at(x, y).and_then(|(page, put)| Some((page, put, self.on_page(page, put, (x, y))?)));
        let Some((page, put, (at, k))) = spot else { return false };
        let hit = self.picked_at(page, put, at).or(self.ink_at(page, put, at, 5.0 / k));
        self.pick_tool(InkTool::Select);
        self.editor.film.clip = None;
        self.editor.picked = hit;
        if let Some(i) = hit {
            self.editor.show_style(i);
        }
        self.editor.spot = Some(if self.moving() { self.place() } else { page as f64 });
        true
    }

    /// The rows of the right-click menu: the action, its name, its key, and if it is possible now. Nothing is a line.
    pub fn track_rows(&self) -> Vec<Option<(Do, &'static str, &'static str, bool)>> {
        let e = &self.editor;
        let paste = Some((Do::Paste, "Paste", "Ctrl+V", self.can_paste()));
        if e.picked.is_none() && self.joint_now().is_some() {
            return vec![Some((Do::AllJoins, "Use for all", "", self.cuts().len() > 2)), None, Some((Do::Delete, "Delete", "Delete", self.can_delete()))];
        }
        let clip = e.picked.is_none() && e.film.clip.is_some();
        if e.picked.is_none() && !clip {
            return vec![paste];
        }
        let mut rows = vec![
            Some((Do::Cut, "Cut", "Ctrl+X", self.can_delete())),
            Some((Do::Copy, "Copy", "Ctrl+C", true)),
            paste,
            Some((Do::Double, "Duplicate", "Ctrl+D", true)),
            None,
        ];
        if self.lined() {
            let can = self.can_split() && (!clip || self.split_clip() == e.film.clip);
            rows.extend([Some((Do::Split, "Split", "S", can)), Some((Do::CutLeft, "Delete left", "Q", can)), Some((Do::CutRight, "Delete right", "W", can)), None]);
        }
        rows.push(Some((Do::Delete, "Delete", "Delete", self.can_delete())));
        rows
    }

    pub fn remove_ink(&mut self) {
        if self.running.is_none()
            && let Some(i) = self.editor.picked.take()
        {
            self.editor.save();
            self.editor.inks.remove(i);
            self.ink_changed();
        }
    }

    /// Moves the chosen drawing with the arrow keys. The way is in points on the screen side of the page.
    pub fn nudge_ink(&mut self, x: f32, y: f32) {
        let Some(i) = self.editor.picked.filter(|_| self.running.is_none()) else { return };
        let (file, ink) = &self.editor.inks[i];
        let turn = self.ink_turn(file, ink.page);
        self.editor.save();
        let ink = &mut self.editor.inks[i].1;
        let (x, y) = ink::unturn((x * ink.unit, y * ink.unit), turn);
        ink.shift(x, y);
        self.ink_changed();
    }

    pub fn press_ink(&mut self, x: f32, y: f32, shift: bool) -> Press {
        self.editor.blank = false;
        self.editor.mouse = (x, y);
        if !self.edits() || self.running.is_some() {
            // A picture has no pages. It is the file itself.
            let pages = &self.editor.pages;
            self.editor.blank = if pages.is_empty() { !self.lens.shown.contains(x, y) } else { !pages.iter().any(|p| p.1.contains(x, y)) };
            return Press::Pan;
        }
        if let Some(i) = self.editor.typing {
            if let Some((page, put)) = self.place_of(i, (x, y))
                && let Some((at, k)) = self.on_page(page, put, (x, y))
                && self.editor.inks[i].1.touches(at, 4.0 / k)
            {
                self.put_caret(i, at, shift);
                self.editor.held = Some(Held { page, put, work: Work::Letters });
                return Press::Held;
            }
            self.finish_text();
            return Press::Done;
        }
        if let Some((page, put, grip, p)) = self.grip_at((x, y))
            && let Some((at, _)) = self.on_page(page, put, (x, y))
        {
            self.editor.save();
            self.editor.held = Some(Held { page, put, work: Work::Pull(grip, (p.0 - at.0, p.1 - at.1)) });
            return Press::Held;
        }
        let spot = self.put_at(x, y).and_then(|(page, put)| Some((page, put, self.on_page(page, put, (x, y))?)));
        let Some((page, put, (at, k))) = spot else {
            // The first press next to the pages lets the drawing go. The next one closes the preview.
            self.editor.blank = self.editor.picked.take().is_none();
            return Press::Pan;
        };
        let tool = self.editor.tool;
        let hit = self.ink_at(page, put, at, 5.0 / k);
        let work = match tool {
            InkTool::Select => {
                let Some(i) = self.picked_at(page, put, at).or(hit) else {
                    self.editor.picked = None;
                    return Press::Pan;
                };
                let now = Instant::now();
                let twice = self.editor.pressed.replace((now, i)).is_some_and(|(t, j)| j == i && (now - t).as_millis() < 450);
                if twice && self.editor.inks[i].1.kind == Kind::Text && self.editor.inks[i].1.cut.is_none() {
                    self.edit_text(i, at);
                    return Press::Done;
                }
                self.editor.save();
                self.editor.picked = Some(i);
                self.editor.show_style(i);
                Work::Move(at)
            }
            InkTool::Eraser => {
                self.editor.save();
                Work::Erase(at)
            }
            InkTool::Draw(kind) => {
                if kind == Kind::Text
                    && let Some(i) = hit.filter(|i| self.editor.inks[*i].1.kind == Kind::Text && self.editor.inks[*i].1.cut.is_none())
                {
                    self.edit_text(i, at);
                    return Press::Done;
                }
                let mut new = self.new_ink(kind, page, put, at);
                let found = if self.moving() { self.time_ink(&mut new).map(|f| (f, 0)) } else { self.source_of(page, put) };
                let Some((file, own)) = found else { return Press::Done };
                self.editor.save();
                self.editor.film.clip = None;
                new.page = own;
                self.editor.inks.push((file, new));
                let i = self.editor.inks.len() - 1;
                match kind {
                    Kind::Text => {
                        (self.editor.typing, self.editor.caret, self.editor.anchor) = (Some(i), 0, 0);
                        return Press::Done;
                    }
                    Kind::Step => {
                        self.editor.picked = Some(i);
                        Work::Move(at)
                    }
                    _ => Work::Draw,
                }
            }
        };
        self.editor.held = Some(Held { page, put, work });
        if matches!(work, Work::Erase(_)) {
            self.drag_ink(x, y, shift);
        }
        Press::Held
    }

    fn edit_text(&mut self, i: usize, at: Point) {
        self.editor.save();
        self.editor.picked = None;
        self.editor.typing = Some(i);
        self.editor.show_style(i);
        self.put_caret(i, at, false);
    }

    /// The turn that a drawing needs to stand upright. A video turns its clips and not the drawings.
    fn ink_turn(&self, file: &PathBuf, page: usize) -> i32 {
        if self.film() || self.sketches() { 0 } else { (self.parts.get(file).map_or(0, |p| p.1) + self.page_turn(file, page)) % 4 }
    }

    /// One point of the user on this page: the sizes are for a page that is as wide as A4.
    fn unit(&self, page: usize, put: usize) -> f32 {
        if self.sketches() {
            // The sizes are for the part that stays, so a pen is as thick on a small part as on a whole picture.
            let ((w, h), part) = (ink::layer(self.photo_size().unwrap_or((1.0, 1.0))), self.photo_part());
            return ((w * part[2]).min(h * part[3]) / ink::SHORT as f32).max(1e-3);
        }
        let Some(d) = self.draft.as_ref() else { return 1.0 };
        let (w, h) = d.sizes.get(page).copied().unwrap_or((595.0, 842.0));
        w.min(h) / 595.0 / d.puts.get(page).and_then(|p| p.get(put)).map_or(1.0, |p| ink::scale_of(p.m) as f32).max(1e-6)
    }

    fn new_ink(&self, kind: Kind, page: usize, put: usize, at: Point) -> Ink {
        let e = &self.editor;
        let turn = self.source_of(page, put).map_or(0, |s| self.ink_turn(&s.0, s.1));
        let mut new = Ink { kind, points: vec![at], turn, unit: self.unit(page, put), ..Default::default() };
        if kind == Kind::Step {
            // The next number after the highest one.
            let last = e.inks.iter().filter(|i| i.1.kind == Kind::Step).filter_map(|i| i.1.text.parse::<u32>().ok()).max();
            new.text = (last.unwrap_or(0) + 1).to_string();
        }
        if kind == Kind::Text {
            let size = e.styles[kind as usize].size * new.unit;
            // The letters stand at the height of the mouse.
            let up = ink::unturn((0.0, -0.66 * size), turn);
            new.points[0] = (at.0 + up.0, at.1 + up.1);
            // A long line breaks at the edge of the page.
            let (mut w, mut h) = self.draft.as_ref().and_then(|d| Some(d.puts.get(page)?.get(put)?.size)).unwrap_or((595.0, 842.0));
            if self.film() {
                // The points of a video start in its middle.
                (w, h) = (w / 2.0, h / 2.0);
            }
            if let Some(size) = self.photo_size().filter(|_| self.sketches()) {
                let ((wide, high), part) = (ink::layer(size), self.photo_part());
                (w, h) = ((part[0] + part[2] - 0.5) * wide, (part[1] + part[3] - 0.5) * high);
            }
            let right = ink::unturn((1.0, 0.0), turn);
            let room = match (right.0.round() as i32, right.1.round() as i32) {
                (1, _) => w - at.0,
                (-1, _) => at.0,
                (_, 1) => h - at.1,
                _ => at.1,
            };
            new.wide = (room - 6.0 * new.unit).max(size * 2.0);
        }
        e.styles[kind as usize].put_on(&mut new);
        new
    }

    pub fn drag_ink(&mut self, x: f32, y: f32, shift: bool) {
        self.editor.mouse = (x, y);
        let Some(held) = self.editor.held else { return };
        let Some((at, k)) = self.on_page(held.page, held.put, (x, y)) else { return };
        let straight = self.editor.style().is_some_and(|s| s.straight);
        match held.work {
            Work::Draw => {
                let Some((_, ink)) = self.editor.inks.last_mut() else { return };
                let first = ink.points[0];
                let last = ink.points[ink.points.len() - 1];
                if !ink.kind.pen() || straight || shift {
                    let end = match ink.kind {
                        _ if !shift => at,
                        Kind::Box | Kind::Ellipse => square(first, at),
                        _ => snap(first, at),
                    };
                    ink.points = vec![first, end];
                } else if (at.0 - last.0).hypot(at.1 - last.1) * k >= 1.5 {
                    ink.points.push(at);
                }
            }
            Work::Move(from) => {
                if let Some((_, ink)) = self.editor.picked.and_then(|i| self.editor.inks.get_mut(i)) {
                    ink.shift(at.0 - from.0, at.1 - from.1);
                }
                self.editor.held = Some(Held { work: Work::Move(at), ..held });
            }
            Work::Pull(grip, off) => {
                let Some(i) = self.editor.picked else { return };
                let Some((_, ink)) = self.editor.inks.get_mut(i) else { return };
                let mut to = (at.0 + off.0, at.1 + off.1);
                if shift && let Grip::End(n) = grip {
                    to = snap(ink.points[1 - n.min(1)], to);
                }
                ink.pull(grip, to);
                self.editor.show_style(i);
            }
            Work::Letters => {
                if let Some(i) = self.editor.typing {
                    self.put_caret(i, at, true);
                }
            }
            Work::Erase(from) => {
                // The eraser goes on to other pages.
                let Some((page, put)) = self.put_at(x, y) else { return };
                let Some((at, k)) = self.on_page(page, put, (x, y)) else { return };
                let from = if (page, put) == (held.page, held.put) { from } else { at };
                self.erase(page, put, from, at, k);
                self.editor.held = Some(Held { page, put, work: Work::Erase(at) });
            }
        }
    }

    fn erase(&mut self, page: usize, put: usize, from: Point, to: Point, k: f32) {
        let mut mine: Vec<bool> = self.editor.inks.iter().map(|i| self.editor.takes[group_of(i.1.kind)] && self.is_on(page, put, i)).collect();
        let radius = self.editor.rubber / 2.0 * self.unit(page, put);
        if self.editor.part {
            let mut mine = mine.into_iter();
            self.editor.inks.retain_mut(|(_, i)| !(mine.next() == Some(true) && i.erase(from, to, radius) && i.gone()));
            return;
        }
        // A quick move must not jump over a thin line.
        let steps = ((to.0 - from.0).hypot(to.1 - from.1) * k / 5.0).ceil().clamp(1.0, 400.0) as i32;
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let at = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            // Far away a small eraser still finds a thin line.
            let reach = radius.max(3.0 / k);
            let stay: Vec<bool> = self.editor.inks.iter().zip(&mine).map(|(i, mine)| !(*mine && i.1.touches(at, reach))).collect();
            let mut keep = stay.iter();
            self.editor.inks.retain(|_| *keep.next().unwrap_or(&true));
            let mut keep = stay.iter();
            mine.retain(|_| *keep.next().unwrap_or(&true));
        }
    }

    pub fn drop_ink(&mut self) {
        let Some(held) = self.editor.held.take() else { return };
        if held.work == Work::Letters {
            return;
        }
        if held.work == Work::Draw
            && let Some((_, ink)) = self.editor.inks.last()
            && !ink.kind.pen()
        {
            // A click without a move makes no shape.
            let (a, b) = (ink.points[0], ink.points[ink.points.len() - 1]);
            if (a.0 - b.0).hypot(a.1 - b.1) < 2.0 * ink.unit {
                self.editor.inks.pop();
            }
        }
        if self.editor.tool != InkTool::Select {
            self.editor.picked = None;
        }
        self.ink_changed();
    }

    /// Ends a step. One that changed nothing leaves the history.
    pub fn ink_changed(&mut self) {
        if self.sketches() {
            if self.running.is_none() {
                self.note_photo();
                self.outdate();
                self.photos.fresh = true;
            }
            return;
        }
        if self.editor.past.last() == Some(&self.editor.step()) {
            self.editor.past.pop();
        } else if self.running.is_none() {
            self.outdate();
        }
    }

    /// Ends the text. It stays chosen, so that the mouse can move it.
    pub fn finish_text(&mut self) {
        let e = &mut self.editor;
        let Some(i) = e.typing.take() else { return };
        if e.inks.get(i).is_some_and(|(_, t)| t.text.trim().is_empty()) {
            e.inks.remove(i);
        } else {
            (e.picked, e.tool) = (Some(i), InkTool::Select);
        }
        self.ink_changed();
    }

    /// Puts the caret at the letter next to this place.
    fn put_caret(&mut self, i: usize, at: Point, keep: bool) {
        let e = &mut self.editor;
        let Some((_, ink)) = e.inks.get(i) else { return };
        let (x, y) = ink.of_text(at);
        e.caret = nearest(ink, x, y);
        if !keep {
            e.anchor = e.caret;
        }
    }

    /// Replaces the chosen letters.
    pub fn insert_text(&mut self, new: &str) {
        let e = &mut self.editor;
        let (a, b) = e.chosen();
        let Some((_, ink)) = e.typing.and_then(|i| e.inks.get_mut(i)) else { return };
        let letters: Vec<char> = ink.text.chars().collect();
        let (a, b) = (a.min(letters.len()), b.min(letters.len()));
        ink.text = letters[..a].iter().copied().chain(new.chars()).chain(letters[b..].iter().copied()).collect();
        ink.write();
        e.caret = a + new.chars().count();
        e.anchor = e.caret;
    }

    /// Deletes the chosen letters, or the next one in this direction.
    pub fn delete_text(&mut self, key: Move) {
        let (a, b) = self.editor.chosen();
        if a == b {
            self.move_caret(key, true);
        }
        self.insert_text("");
    }

    pub fn move_caret(&mut self, key: Move, keep: bool) {
        let e = &mut self.editor;
        let Some((_, ink)) = e.typing.and_then(|i| e.inks.get(i)) else { return };
        let text: Vec<char> = ink.text.chars().collect();
        let stops = &ink.letters.stops;
        let now = e.caret.min(text.len());
        let (x, y) = stops.get(now).copied().unwrap_or_default();
        let (a, b) = e.chosen();
        let space = |i: usize| text[i].is_whitespace();
        e.caret = match key {
            Move::Left if a < b && !keep => a,
            Move::Right if a < b && !keep => b,
            Move::Left => now.saturating_sub(1),
            Move::Right => (now + 1).min(text.len()),
            Move::WordLeft => {
                let word = (0..now).rev().find(|i| !space(*i)).unwrap_or(0);
                (0..word).rev().find(|i| space(*i)).map_or(0, |i| i + 1)
            }
            Move::WordRight => {
                let gap = (now..text.len()).find(|i| space(*i)).unwrap_or(text.len());
                (gap..text.len()).find(|i| !space(*i)).unwrap_or(text.len())
            }
            Move::Up if y <= 0.0 => 0,
            Move::Down if y + ink.letters.line * 1.5 > ink.letters.size.1 => text.len(),
            Move::Up => nearest(ink, x, y - ink.letters.line * 0.5),
            Move::Down => nearest(ink, x, y + ink.letters.line * 1.5),
            Move::Home => stops.iter().position(|s| s.1 == y).unwrap_or(0),
            Move::End => stops.iter().rposition(|s| s.1 == y).unwrap_or(text.len()),
            Move::Start => 0,
            Move::Last => text.len(),
        };
        if !keep {
            e.anchor = e.caret;
        }
    }

    pub fn choose_all_text(&mut self) {
        self.move_caret(Move::Start, false);
        self.move_caret(Move::Last, true);
    }

    pub fn undo_ink(&mut self, again: bool) {
        self.finish_text();
        if self.running.is_some() || self.editor.held.is_some() {
            return;
        }
        if self.sketches() {
            if self.act_photo(PhotoDo::Undo(again)) {
                self.outdate();
            }
            return;
        }
        let e = &mut self.editor;
        e.picked = None;
        let (from, to) = if again { (&mut e.next, &mut e.past) } else { (&mut e.past, &mut e.next) };
        if let Some((inks, cuts, papers, turns)) = from.pop() {
            let now = (std::mem::replace(&mut e.inks, inks), std::mem::replace(&mut e.film.cuts, cuts), std::mem::replace(&mut e.papers, papers), std::mem::replace(&mut e.turns, turns));
            to.push(now);
            let place = self.place();
            if self.timed() {
                self.match_files();
            }
            self.outdate();
            if self.timed() {
                self.editor.film.note.clear();
                (self.editor.film.clip, self.editor.film.joint) = (None, None);
                self.seek(place);
            }
        }
    }
}

/// Where a key takes the caret.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    Home,
    End,
    Start,
    Last,
}

/// The place between two letters that is nearest to a point in the text.
fn nearest(ink: &Ink, x: f32, y: f32) -> usize {
    let line = ink.letters.line.max(0.1);
    let row = (y / line).floor().clamp(0.0, (ink.letters.size.1 / line).round() - 1.0);
    let stops = ink.letters.stops.iter().enumerate().filter(|s| ((s.1.1 / line).round() - row).abs() < 0.5);
    stops.min_by(|a, b| (a.1.0 - x).abs().total_cmp(&(b.1.0 - x).abs())).map_or(0, |s| s.0)
}

/// Draws what the user drew on a page of the new file. `r` is the whole page on the screen.
pub fn inks(c: &mut Canvas, s: &State, page: usize, r: Rect) {
    if s.editor.inks.is_empty() || page > 0 && s.moving() {
        return;
    }
    let (film, plays) = (s.moving(), s.playing.is_some() || s.gif() && s.studio.playing);
    c.clip(r);
    for i in 0..s.put_count(page) {
        let Some(m) = s.way(page, i, r) else { continue };
        for (at, one) in s.editor.inks.iter().enumerate().filter(|one| s.is_on(page, i, one.1)) {
            let ink = &one.1;
            // The one that the user works on shows also while it would still appear.
            let share = if !film || !plays && s.editor.target() == Some(at) { 1.0 } else { s.ink_share(&one.0, ink) };
            for part in ink.parts() {
                c.outline(&part, m, Color::rgb(part.color).alpha(ink.alpha * share));
            }
        }
    }
    c.unclip();
}

/// Draws the frame of the chosen drawing, the caret and the way of the eraser over the document.
pub fn marks(c: &mut Canvas, s: &State) {
    let e = &s.editor;
    let accent = c.t.accent.alpha(1.0);
    for &(page, r) in &e.pages {
        for put in 0..s.put_count(page) {
            let Some(m) = s.way(page, put, r) else { continue };
            let Some(one) = e.target().map(|i| &e.inks[i]).filter(|one| s.is_on(page, put, one)) else { continue };
            let ink = &one.1;
            let held = e.held.is_some_and(|h| matches!(h.work, Work::Draw | Work::Move(_)));
            if e.typing.is_some() {
                let (a, b) = e.chosen();
                let stops = &ink.letters.stops;
                let at = |p: Point| ink::moved(m, ink.in_text(p));
                let area = |a: Point, b: Point| {
                    let (p, q) = (at(a), at(b));
                    rect(p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs())
                };
                for i in a..b.min(stops.len().saturating_sub(1)) {
                    let (p, q) = (stops[i], stops[i + 1]);
                    let end = if p.1 == q.1 { q.0 } else { p.0 + 0.25 };
                    c.fill(area(p, (end, p.1 + ink.letters.line)), 0.0, c.t.accent.alpha(0.35));
                }
                let (w, h) = ink.letters.size;
                c.dashes(area((-0.2, -0.05), (w.max(0.3) + 0.2, h + 0.05)), 3.0, accent);
                if s.caret && let Some(p) = stops.get(e.caret) {
                    c.lines(&[at((p.0, p.1 + 0.12)), at((p.0, p.1 + ink.letters.line - 0.12))], 1.5, accent);
                }
            } else if !held || e.tool == InkTool::Select {
                let grips = ink.grips();
                let line = matches!(grips.first(), Some((Grip::End(_), _)));
                if !line {
                    let b = ink.bounds();
                    let (p, q) = (ink::moved(m, (b[0], b[1])), ink::moved(m, (b[2], b[3])));
                    c.stroke(rect(p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs()).inset(-1.0, -1.0), 1.0, accent);
                }
                for (_, p) in grips {
                    let (x, y) = ink::moved(m, p);
                    c.circle(x, y, 5.5, accent);
                    c.circle(x, y, 4.0, WHITE);
                }
            }
        }
    }
    let (x, y) = e.mouse;
    let board = if s.film() || s.sketches() { s.lens.shown } else { s.scroll.area };
    if e.tool == InkTool::Eraser && board.contains(x, y) && !e.side.contains(x, y)
        && let Some((page, put)) = s.put_at(x, y)
        && let Some((_, k)) = s.on_page(page, put, (x, y))
    {
        let radius = e.rubber / 2.0 * s.unit(page, put) * k;
        c.ring(x, y, radius + 1.0, 1.0, WHITE.alpha(0.8));
        c.ring(x, y, radius, 1.2, BLACK.alpha(0.7));
    }
}

/// Draws all pages small, one below the other. A click goes to a page.
fn thumbnails(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let Some(d) = s.draft.as_ref() else { return };
    let sizes = d.sizes.clone();
    const LABEL: f32 = 24.0;
    const GAP: f32 = 10.0;
    let widest = area.w - 44.0;
    let mut y = GAP;
    let mut places = vec![];
    for (w, h) in &sizes {
        let k = (widest / w.max(1.0)).min(widest * 1.45 / h.max(1.0));
        places.push((y, w * k, h * k));
        y += h * k + LABEL + GAP;
    }
    let now = s.scroll.page.min(sizes.len() - 1);
    let e = &mut s.editor;
    e.side = area;
    e.side_room = (y - area.h).max(0.0);
    if e.side_page != now {
        e.side_page = now;
        let (top, _, h) = places[now];
        e.side_at = e.side_at.clamp((top + h + LABEL + GAP - area.h).max(0.0), (top - GAP).max(0.0));
    }
    e.side_at = e.side_at.clamp(0.0, e.side_room);
    let at = e.side_at;
    side_plate(c, hits, rect(area.x, 0.0, area.w, c.h));
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    for (i, (top, w, h)) in places.into_iter().enumerate() {
        let r = rect((area.x + (area.w - w) / 2.0).round(), (area.y + top - at).round(), w, h);
        if r.y + h + LABEL < area.y || r.y > area.y + area.h {
            continue;
        }
        if !s.leaf_wants[1].contains(&(i as u32)) {
            s.leaf_wants[1].push(i as u32);
        }
        let hover = hits.add(rect(area.x + 6.0, r.y - 5.0, area.w - 12.0, h + LABEL + 6.0), Hit::Thumb(i));
        if i == now || hover {
            let edge = if i == now { c.t.accent.alpha(1.0) } else { c.t.ink(0.16) };
            c.fill(rect(r.x - 4.0, r.y - 4.0, w + 8.0, h + 8.0), 6.0, edge);
        }
        c.fill(r, 2.0, s.paper_of(i));
        if let Some(leaf) = s.leaves.get(&(i as u32)) {
            c.rounded_picture(&leaf.small, r, 2.0, 0);
        }
        inks(c, s, i, r);
        c.stroke(r, 2.0, c.t.ink(0.14));
        let ink = c.t.ink(if i == now || hover { TEXT } else { FAINT });
        c.text(&(i + 1).to_string(), rect(area.x, r.y + h + 5.0, area.w, 18.0), Regular, 11.5, Center, ink);
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area.inset(0.0, 4.0), y, at);
}

/// The color of the panels at both sides and of the bar at the top.
pub fn panel_color(c: &Canvas) -> Color {
    c.t.base.mix(c.t.ink, 0.045).alpha(1.0)
}

/// The background of the panels at both sides.
fn side_plate(c: &Canvas, hits: &mut Hits, area: Rect) {
    // Above, the mouse still moves the window.
    hits.add(rect(area.x, TITLE_HEIGHT, area.w, area.h - TITLE_HEIGHT), Hit::Modal);
    c.fill(area, 0.0, panel_color(c));
}

/// The edge between a panel and the document. The mouse drags it.
fn edge(c: &Canvas, s: &State, hits: &mut Hits, x: f32, knob: Knob) {
    // The bar at the top runs over the panels too.
    let y = if s.editor.top.is_some() { TITLE_HEIGHT } else { 0.0 };
    let hover = hits.add(rect(x - 4.0, TITLE_HEIGHT, 8.0, c.h - TITLE_HEIGHT), Hit::Slide(knob));
    if hover || s.held.is_some_and(|h| h.0 == knob) {
        c.fill(rect(x - 1.0, y, 2.0, c.h - y), 0.0, c.t.accent.alpha(1.0));
    } else {
        c.fill(rect(x - 0.5, y, 1.0, c.h - y), 0.0, c.t.ink(0.13));
    }
}

/// The height of the bar with the space around it.
pub const BAR: f32 = 64.0;
const HIGH: f32 = 44.0;
/// The size of a button of the bar.
const BUTTON: f32 = 34.0;
pub const ZOOM: f32 = 104.0;
/// The same with the button that shows the whole picture.
pub const ZOOM_FIT: f32 = ZOOM + 46.0;
/// The height of the bar below a large preview.
pub const LOW: f32 = 30.0;
/// The height of the buttons in it.
pub const LOW_BUTTON: f32 = 24.0;

/// The document with everything around it.
pub fn editor(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    // A press next to a page must reach the document first.
    hits.add(rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT), Hit::Look);
    let wish = |s: &State, num| s.settings.num(num) as f32;
    let high = c.h - TITLE_HEIGHT;
    // In a small window the small pages go first, then the options.
    let options = s.settings.on(Flag::EditorOptions) && c.w >= 640.0;
    let (film, tape) = (s.timed(), s.tape());
    s.editor.wear(film);
    let right = if options { wish(s, Num::OptionsWidth).min(c.w - 400.0) } else { 0.0 };
    let many = s.draft.as_ref().is_some_and(|d| d.pages > 1);
    let shown = s.settings.on(Flag::EditorPages) && many && c.w - right >= 560.0;
    let left = if shown { wish(s, Num::PagesWidth).min(c.w - right - 420.0) } else { 0.0 };
    // At the top the tools share the bar with the title and the buttons at both ends.
    let start = title_at(left, many || film);
    let end = title_end(c, right);
    let title = c.measure(&panel::preview_name(s), Medium, 14.0) + super::merge::TITLE_MORE + 12.0;
    // The title needs room to be read and clicked.
    let least = title.min(150.0);
    // Below a video is its timeline. A very low window keeps its room for the picture.
    let low = if film && s.settings.on(Flag::EditorPages) && c.h >= 420.0 { s.film_height() } else { 0.0 };
    let tools = BarParts::new(c, s, end - start - least, true, low > 0.0);
    s.editor.top = (!tape && s.settings.on(Flag::EditorTop) && tools.w + least <= end - start).then(|| {
        ((left + c.w - right - tools.w) / 2.0).max(start + title).min(end - tools.w).round()
    });
    let below = low + if film { super::film::PLAYER } else { 0.0 };
    let high = high - below;
    if film {
        // A sound takes no drawings, so it has no bar for them.
        let edge = super::studio::EDGE;
        let bar = if s.editor.top.is_some() || tape { edge } else { BAR - 8.0 };
        let stage = rect(edge, TITLE_HEIGHT + edge, c.w - right - 2.0 * edge, (high - edge - bar).max(40.0));
        if tape { super::tape::stage(c, s, hits, stage) } else { panel::shot(c, s, hits, stage, true) }
        if s.edits() && !tape {
            s.editor.pages = vec![(0, s.lens.place)];
        }
        super::film::player(c, s, hits, rect(0.0, c.h - below, c.w - right, below - low));
        if low > 0.0 {
            super::film::timeline(c, s, hits, rect(0.0, c.h - low, c.w - right, low));
        }
    } else {
        panel::document(c, s, hits, rect(left, TITLE_HEIGHT, c.w - left - right, high), true);
    }
    if !tape {
        c.clip(if film { s.lens.shown.inset(-8.0, -8.0) } else { rect(left, TITLE_HEIGHT, c.w - left - right, high) });
        marks(c, s);
        c.unclip();
    }
    if shown {
        thumbnails(c, s, hits, rect(0.0, TITLE_HEIGHT, left, high));
        edge(c, s, hits, left, Knob::Pages);
    }
    if options {
        side_panel(c, s, hits, right);
    }
    if film {
        super::film::dragged_card(c, s);
    }
    if tape {
        return;
    }
    if let Some(x) = s.editor.top {
        c.fill(rect(left, 0.0, c.w - left - right, TITLE_HEIGHT), 0.0, panel_color(c));
        c.fill(rect(0.0, TITLE_HEIGHT - 1.0, c.w, 1.0), 0.0, c.t.ink(0.13));
        return tool_row(c, s, hits, &tools, x, (TITLE_HEIGHT - BUTTON) / 2.0);
    }
    // Without room at the top the bar is at the bottom, and it has no button to move it.
    let parts = BarParts::new(c, s, c.w - right - left - 26.0, !s.settings.on(Flag::EditorTop), low > 0.0);
    let r = rect(((left + c.w - right - parts.w) / 2.0).round() - 5.0, c.h - below - HIGH - if film { 2.0 } else { 10.0 }, parts.w + 10.0, HIGH);
    plate(c, hits, r);
    tool_row(c, s, hits, &parts, r.x + 5.0, r.y + 5.0);
}

/// The options at the right side of the large preview. The mouse drags their edge.
pub fn side_panel(c: &mut Canvas, s: &mut State, hits: &mut Hits, w: f32) {
    let area = rect(c.w - w, 0.0, w, c.h);
    side_plate(c, hits, area);
    match () {
        _ if s.merge() => options_panel(c, s, hits, area),
        _ if s.studio() => super::studio::options(c, s, hits, area),
        _ => super::side::options(c, s, hits, area),
    }
    edge(c, s, hits, area.x, Knob::Options);
}

/// The width of the button that goes back.
pub const BACK: f32 = 40.0;

/// Where the name of the file starts: after the button that goes back, the one that shows the small pages, and the sign.
pub fn title_at(pages: f32, button: bool) -> f32 {
    let from = BACK + if button { 58.0 } else { 18.0 };
    if pages > 0.0 { (pages + 12.0).max(from) } else { from }
}

/// Where the room for the name ends. Without the options, the button that makes the file is at the top.
pub fn title_end(c: &Canvas, options: f32) -> f32 {
    // Between them is the button of the menu.
    if options > 0.0 { c.w - options - 56.0 } else { c.w - 192.0 - EXPORT - 52.0 }
}

/// The width of that button.
pub const EXPORT: f32 = 104.0;

/// The button that goes back to the files.
pub fn back(c: &mut Canvas, hits: &mut Hits) {
    let r = rect(8.0, TITLE_TOP, BACK, 28.0);
    let hover = hits.add(r, Hit::Large(false));
    let warm = c.ease_on("back", hover);
    c.fill(r, round(r), c.t.ink(0.07 + 0.08 * warm));
    let ink = c.t.ink(DIM + (TEXT - DIM) * warm);
    let x = r.x + (r.w - 5.0) / 2.0 - 1.0 - 2.0 * warm;
    c.lines(&[(x + 5.0, r.y + 9.0), (x, r.y + 14.0), (x + 5.0, r.y + 19.0)], 1.6, ink);
}

fn plate(c: &Canvas, hits: &mut Hits, r: Rect) {
    hits.add(r, Hit::Modal);
    // A soft shadow lifts the plate from a white page.
    for i in 1..=4 {
        let d = i as f32 * 1.5;
        c.fill(rect(r.x - d, r.y - d + 2.0, r.w + d * 2.0, r.h + d * 2.0), 12.0 + d, BLACK.alpha(0.07));
    }
    c.fill(r, 12.0, c.t.base.mix(c.t.ink, 0.085).alpha(1.0));
    c.stroke(r, 12.0, c.t.ink(0.13));
}

/// The background of a button and the strength of its icon.
fn press(c: &Canvas, hits: &mut Hits, r: Rect, on: bool, what: Do) -> Color {
    let hover = hits.add(r, Hit::Do(what));
    if on {
        c.fill(r, 8.0, c.t.accent.alpha(0.24));
    } else if hover {
        c.fill(r, 8.0, c.t.ink(0.10));
    }
    if on { c.t.accent.mix(c.t.ink, 0.35).alpha(1.0) } else { c.t.ink(if hover { TEXT } else { DIM + 0.12 }) }
}

fn middle(r: Rect) -> Point {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn tool_icon(c: &mut Canvas, tool: InkTool, r: Rect, ink: Color) {
    let (x, y) = middle(r);
    match tool {
        InkTool::Select => c.sketch(x, y, &[(-6.0, -6.5), (7.0, -1.5), (1.2, 1.2), (-1.8, 7.0)], true, 1.5, ink),
        InkTool::Draw(Kind::Pen) => c.icon('\u{E70F}', r, 15.0, ink),
        InkTool::Draw(Kind::Marker) => c.icon('\u{E7E6}', r, 15.0, ink),
        InkTool::Draw(Kind::Brush) => c.icon('\u{E771}', r, 15.0, ink),
        InkTool::Draw(Kind::Nib) => c.icon('\u{EDFB}', r, 15.0, ink),
        InkTool::Eraser => c.icon('\u{E75C}', r, 15.0, ink),
        InkTool::Draw(Kind::Text) => {
            c.sketch(x, y, &[(-5.5, -3.5), (-5.5, -6.0), (5.5, -6.0), (5.5, -3.5)], false, 1.5, ink);
            c.sketch(x, y, &[(0.0, -6.0), (0.0, 6.5)], false, 1.5, ink);
            c.sketch(x, y, &[(-2.2, 6.5), (2.2, 6.5)], false, 1.5, ink);
        }
        InkTool::Draw(Kind::Line) => c.sketch(x, y, &[(-6.0, 6.0), (6.0, -6.0)], false, 1.6, ink),
        InkTool::Draw(Kind::Arrow) => {
            c.sketch(x, y, &[(-6.0, 6.0), (6.0, -6.0)], false, 1.6, ink);
            c.sketch(x, y, &[(-1.5, -6.0), (6.0, -6.0), (6.0, 1.5)], false, 1.6, ink);
        }
        InkTool::Draw(Kind::Box) => c.sketch(x, y, &[(-6.5, -6.0), (6.5, -6.0), (6.5, 6.0), (-6.5, 6.0)], true, 1.6, ink),
        InkTool::Draw(Kind::Ellipse) => c.ring(x, y, 6.8, 1.5, ink),
        InkTool::Draw(Kind::Step) => {
            c.ring(x, y, 7.2, 1.5, ink);
            c.sketch(x, y, &[(-1.7, -2.0), (0.3, -3.4), (0.3, 3.4)], false, 1.4, ink);
        }
    }
}

/// Less, the zoom in percent and more, in the middle of a place with a fixed width.
pub fn zoom(c: &mut Canvas, s: &State, hits: &mut Hits, right: f32, y: f32) {
    const SIDE: f32 = 24.0;
    let text = format!("{}%", s.shown_zoom().round());
    let w = panel::number_width(c, s, &text, Knob::Zoom, false);
    let x = right - ZOOM / 2.0 - w / 2.0;
    let b = |x: f32| rect(x, y + 5.0, SIDE, SIDE);
    if s.scrolls() || s.lens.zoom > 1.0 {
        icon_button(c, hits, b(x - SIDE), glyph::LESS, 10.0, Hit::LookZoom(-1));
    } else {
        // Only a document can get smaller than the window.
        hits.add(b(x - SIDE), Hit::Modal);
        c.icon(glyph::LESS, b(x - SIDE), 10.0, c.t.ink(0.2));
    }
    panel::number(c, hits, s, x + w, y + 5.0, &text, Knob::Zoom, false);
    icon_button(c, hits, b(x + w), glyph::ADD, 10.0, Hit::LookZoom(1));
}

/// The zoom with the button that shows the whole picture.
pub fn zoom_fit(c: &mut Canvas, s: &State, hits: &mut Hits, right: f32, y: f32) {
    let fit = rect(right - 42.0, y + 5.0, 42.0, LOW_BUTTON);
    let hover = hits.add(fit, Hit::LookZoom(0));
    if hover {
        c.fill(fit, small_radius(c), c.t.ink(0.10));
    }
    c.text("Fit", fit, Regular, 12.5, Center, c.t.ink(if (s.lens.zoom - 1.0).abs() > 0.001 || hover { TEXT } else { DIM }));
    zoom(c, s, hits, fit.x - 4.0, y);
}

/// The format, the width and the height, and the size of the file, with a line between them. A narrow bar leaves out what
/// matters less. Returns the width with the space next to it.
pub fn summary(c: &mut Canvas, s: &State, x: f32, y: f32, room: f32) -> f32 {
    const SIGN: f32 = 21.0;
    const BETWEEN: f32 = 21.0;
    const SIGNS: [Option<char>; 3] = [None, Some('\u{E799}'), Some('\u{E74E}')];
    for (both, first, last) in [(true, 0, 3), (false, 0, 3), (false, 1, 3), (false, 1, 2)] {
        let parts: Vec<_> = s.summary(both).into_iter().zip(SIGNS).take(last).skip(first).filter_map(|(text, sign)| Some((text?, sign))).collect();
        let wide: Vec<f32> = parts.iter().map(|(text, sign)| c.measure(text, Regular, 12.5) + 2.0 + if sign.is_some() { SIGN } else { 0.0 }).collect();
        let all = wide.iter().sum::<f32>() + BETWEEN * wide.len().saturating_sub(1) as f32;
        if parts.is_empty() || all + 16.0 > room {
            continue;
        }
        let mut at = x;
        for (i, ((text, sign), w)) in parts.iter().zip(wide).enumerate() {
            if i > 0 {
                c.fill(rect(at + BETWEEN / 2.0 - 1.0, y + 10.0, 1.0, 14.0), 0.0, c.t.ink(0.14));
                at += BETWEEN;
            }
            let mut left = at;
            if let Some(sign) = sign {
                c.icon(*sign, rect(at, y, 14.0, 34.0), 13.0, c.t.ink(DIM));
                left += SIGN;
            }
            c.text(text, rect(left, y, at + w - left, 34.0), Regular, 12.5, Left, c.t.ink(DIM + 0.14));
            at += w;
        }
        return all + 16.0;
    }
    0.0
}

/// The width of the buttons for the other files.
pub fn steps_width(c: &mut Canvas, s: &State) -> f32 {
    c.measure(&format!("{} of {}", s.selected + 1, s.files.len()), Regular, 12.5) + 60.0
}

/// The same buttons in the middle of a bar `r`, and what the bar says about the file between `x` and them.
pub fn summary_and_steps(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, x: f32, end: f32, y: f32) {
    let mut free = end;
    if s.files.len() > 1 && !s.compare() {
        let w = steps_width(c, s);
        if end - x >= w {
            free = (r.x + (r.w - w) / 2.0).min(end - w).max(x);
            steps(c, s, hits, free, y);
        }
    }
    summary(c, s, x, y, free - x);
}

/// The buttons for the other files, with the number of this one. Returns the width.
pub fn steps(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32) -> f32 {
    let text = format!("{} of {}", s.selected + 1, s.files.len());
    let w = c.measure(&text, Regular, 12.5) + 8.0;
    icon_button(c, hits, rect(x, y + 5.0, 26.0, LOW_BUTTON), glyph::LEFT, 11.0, Hit::Step(-1));
    c.text(&text, rect(x + 26.0, y, w, 34.0), Regular, 12.5, Center, c.t.ink(DIM));
    icon_button(c, hits, rect(x + 26.0 + w, y + 5.0, 26.0, LOW_BUTTON), glyph::RIGHT, 11.0, Hit::Step(1));
    w + 52.0
}

/// The ground of the bar below a large preview.
pub fn low_bar(c: &Canvas, hits: &mut Hits, r: Rect) {
    // A click next to a button must not close the preview.
    hits.add(r, Hit::Modal);
    c.fill(r, 0.0, panel_color(c));
    c.fill(rect(r.x, r.y, r.w, 1.0), 0.0, c.t.ink(0.10));
}

/// The bar for the preview of Convert, Compress and Compare: the other files, the place in a video or a document, and the zoom.
pub fn short_bar(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, moves: bool) {
    low_bar(c, hits, r);
    // The row is 34 high around the middle of the bar.
    let y = r.y + (r.h - 34.0) / 2.0;
    let (mut x, mut end) = (r.x + 10.0, r.x + r.w - 10.0);
    let plays = moves && s.play_length() > 0.0;
    // A sound has nothing to enlarge.
    if !(plays && s.sounds()) && end - x > ZOOM_FIT + if moves { 180.0 } else { 0.0 } {
        zoom_fit(c, s, hits, end, y);
        end -= ZOOM_FIT + 14.0;
    }
    // Compare has both files on screen, with the size next to each name.
    if !moves {
        if !s.compare() {
            summary_and_steps(c, s, hits, r, x + 4.0, end, y);
        }
        return;
    }
    if !s.compare() {
        let many = if s.files.len() > 1 { steps_width(c, s) + 12.0 } else { 0.0 };
        let w = summary(c, s, x + 4.0, y, end - x - many - 220.0 - if plays { panel::VOLUME } else { 0.0 });
        x += if w > 0.0 { w + 4.0 } else { 0.0 };
        if many > 0.0 && end - x > many + 130.0 {
            x += steps(c, s, hits, x, y) + 12.0;
        }
    }
    if plays {
        panel::play_button(c, s, hits, rect(x, y + 5.0, 36.0, LOW_BUTTON));
        x += 44.0;
        if end - x > panel::VOLUME + 180.0 {
            panel::volume(c, s, hits, end, y + 3.0);
            end -= panel::VOLUME + 10.0;
        }
        if s.compares_sound() && !s.same_sound && end - x > 320.0 {
            let items = panel::hear(s);
            end -= segments_width(c, &items);
            segments(c, hits, end, y + 5.0, LOW_BUTTON, &items);
            end -= 12.0;
        }
    }
    panel::place_slider(c, s, hits, x, y + 2.0, end - x);
}

/// The width of a line between buttons.
const LINE: f32 = 13.0;

/// What the bar for a document shows, and its width.
pub struct BarParts {
    of: String,
    of_w: f32,
    page_w: f32,
    page: bool,
    zoom: bool,
    /// A video has undo and redo above its timeline, and its zoom below the picture.
    undo: bool,
    /// Turns a page or a picture. The clips of a video have their own.
    turn: bool,
    /// Fits a document to the window.
    fit: bool,
    switch: bool,
    pub w: f32,
}

impl BarParts {
    pub fn new(c: &mut Canvas, s: &State, room: f32, switch: bool, timeline: bool) -> Self {
        let pages = s.draft.as_ref().map_or(0, |d| d.pages);
        let of = format!("/ {pages}");
        let of_w = c.measure(&of, Regular, 12.5);
        let page_w = c.measure(&pages.to_string(), Regular, 12.5).max(12.0) + 18.0 + of_w;
        // Without room the page goes first, then the zoom. Ctrl and the mouse wheel still work.
        let (undo, turn) = (!timeline, !s.film() && !(s.gif() && timeline));
        let fit = turn && !s.sketches();
        let mut w = BUTTON * 5.0 + if undo { LINE + BUTTON * 2.0 } else { 0.0 };
        w += if turn { BUTTON + LINE } else { 0.0 } + if fit || switch { LINE } else { 0.0 } + BUTTON * (fit as u8 + switch as u8) as f32;
        let (with_page, with_zoom) = (page_w + 14.0 + LINE, ZOOM + LINE);
        // A picture has its zoom in the bar below it.
        let zoom = fit && !s.sketches() && w + with_zoom <= room;
        let page = !s.film() && !s.sketches() && w + with_zoom + with_page <= room;
        w += if zoom { with_zoom } else { 0.0 } + if page { with_page } else { 0.0 };
        BarParts { of, of_w, page_w, page, zoom, undo, turn, fit, switch, w }
    }
}

/// The buttons of the bar for a document.
pub fn tool_row(c: &mut Canvas, s: &mut State, hits: &mut Hits, parts: &BarParts, mut x: f32, y: f32) {
    let split = |c: &Canvas, x: &mut f32| {
        c.fill(rect(*x + 6.0, y + 8.0, 1.0, 18.0), 0.0, c.t.ink(0.14));
        *x += LINE;
    };
    let slot = |x: &mut f32| {
        *x += BUTTON;
        rect(*x - BUTTON + 1.0, y + 1.0, BUTTON - 2.0, BUTTON - 2.0)
    };
    if parts.page {
        x += 8.0;
        let (end, of_w) = (x + parts.page_w, parts.of_w);
        c.text(&parts.of, rect(end - of_w, y, of_w + 4.0, BUTTON), Regular, 12.5, Left, c.t.ink(DIM));
        panel::number(c, hits, s, end - of_w - 5.0, y + 5.0, &(s.scroll.page + 1).to_string(), Knob::Place, false);
        x = end + 6.0;
        split(c, &mut x);
    }
    if parts.zoom {
        x += ZOOM;
        zoom(c, s, hits, x, y);
        split(c, &mut x);
    }
    if parts.turn {
        let b = slot(&mut x);
        let ink = press(c, hits, b, false, Do::TurnPage);
        c.icon('\u{E7AD}', b, 14.0, ink);
        split(c, &mut x);
    }
    for what in [Do::Tool(InkTool::Select), Do::Tool(InkTool::Draw(Kind::Text)), Do::Draw, Do::Shapes, Do::Tool(InkTool::Eraser)] {
        let b = slot(&mut x);
        let Some(one) = s.tool_of(what) else { continue };
        let ink = press(c, hits, b, s.editor.tool == one, what);
        tool_icon(c, one, b, ink);
    }
    if parts.undo {
        split(c, &mut x);
        for (what, icon, can) in s.steps() {
            let b = slot(&mut x);
            // A text that has just begun counts as a step too.
            let ink = if can { press(c, hits, b, false, what) } else { c.t.ink(0.2) };
            c.icon(icon, b, 14.0, ink);
        }
    }
    if parts.fit || parts.switch {
        split(c, &mut x);
    }
    if parts.fit {
        let b = slot(&mut x);
        let ink = press(c, hits, b, false, Do::Fit);
        fit_icon(c, b, !s.editor.fit_wide, ink);
    }
    if parts.switch {
        let b = slot(&mut x);
        let ink = press(c, hits, b, false, Do::Bar);
        // A window with the bar at the side where the button moves it.
        let (mx, my) = middle(b);
        let frame = rect((mx - 7.5).round(), (my - 6.5).round(), 15.0, 13.0);
        c.stroke(frame, 3.0, ink);
        let strip = if s.editor.top.is_some() { frame.y + 8.0 } else { frame.y + 2.0 };
        c.fill(rect(frame.x + 2.0, strip, 11.0, 3.0), 1.0, ink);
    }
}

/// A page with arrows to the sides, or up and down. It shows what the button does.
fn fit_icon(c: &Canvas, r: Rect, wide: bool, ink: Color) {
    let (x, y) = middle(r);
    let turn = |p: (f32, f32)| if wide { p } else { (p.1, p.0) };
    c.sketch(x, y, &[(-7.5, -6.5), (-7.5, 6.5)].map(turn), false, 1.5, ink);
    c.sketch(x, y, &[(7.5, -6.5), (7.5, 6.5)].map(turn), false, 1.5, ink);
    c.sketch(x, y, &[(-4.8, 0.0), (4.8, 0.0)].map(turn), false, 1.4, ink);
    c.sketch(x, y, &[(-2.4, -2.4), (-4.8, 0.0), (-2.4, 2.4)].map(turn), false, 1.4, ink);
    c.sketch(x, y, &[(2.4, -2.4), (4.8, 0.0), (2.4, 2.4)].map(turn), false, 1.4, ink);
}

/// The height of a color tile and the space between two of them.
const TILE: f32 = 26.0;
const TILE_GAP: f32 = 6.0;

/// Rows of five, so that the tiles have the same size everywhere. Six still share one row.
fn tiles_in_row(count: usize) -> usize {
    if count == 6 { 6 } else { 5 }
}

fn tiles_height(count: usize) -> f32 {
    count.div_ceil(tiles_in_row(count)) as f32 * (TILE + TILE_GAP) - TILE_GAP
}

/// The places of some color tiles, and the height of all of them.
pub fn color_tiles(x: f32, y: f32, w: f32, count: usize) -> (Vec<Rect>, f32) {
    let columns = tiles_in_row(count);
    let wide = (w - TILE_GAP * (columns - 1) as f32) / columns as f32;
    let one = |i: usize| rect(x + (i % columns) as f32 * (wide + TILE_GAP), y + (i / columns) as f32 * (TILE + TILE_GAP), wide, TILE);
    ((0..count).map(one).collect(), tiles_height(count))
}

/// Two lines around a tile, with a small space between them and the color.
fn tile_ring(c: &Canvas, r: Rect, ink: Color) {
    for out in [2.0, 2.6] {
        c.stroke(rect(r.x - out, r.y - out, r.w + 2.0 * out, r.h + 2.0 * out), tile_radius(c) + out, ink);
    }
}

fn tile_radius(c: &Canvas) -> f32 {
    small_radius(c).min(6.0)
}

/// A tile that is filled with its color. The chosen one has a check mark and a ring. Returns true under the mouse.
pub fn color_tile(c: &mut Canvas, hits: &mut Hits, r: Rect, color: u32, on: bool, hit: Hit) -> bool {
    let hover = hits.add(r, hit);
    let color = Color::rgb(color);
    c.fill(r, tile_radius(c), color);
    // The edge keeps black and white visible on every theme.
    c.stroke(r, tile_radius(c), c.t.ink(0.2));
    if on {
        tile_ring(c, r, c.t.accent);
        c.icon(glyph::CHECK, r, 12.0, color.contrast());
    } else if hover {
        tile_ring(c, r, c.t.ink(0.35));
    }
    hover
}

/// A tile without a color of its own. Returns its ink.
fn plain_tile(c: &Canvas, hits: &mut Hits, r: Rect, on: bool, hit: Hit) -> Color {
    let hover = hits.add(r, hit);
    c.fill(r, tile_radius(c), c.t.ink(if hover { 0.13 } else { 0.07 }));
    if on {
        tile_ring(c, r, c.t.accent);
    }
    c.t.ink(if on || hover { TEXT } else { DIM + 0.1 })
}

/// The color that Morphite chooses itself.
pub fn auto_tile(c: &mut Canvas, hits: &mut Hits, r: Rect, on: bool, hit: Hit) {
    let ink = plain_tile(c, hits, r, on, hit);
    c.text("A", r, Medium, 13.0, Center, ink);
}

/// The plus that opens the color dialog of Windows.
pub fn mix_tile(c: &mut Canvas, hits: &mut Hits, r: Rect, hit: Hit) {
    let ink = plain_tile(c, hits, r, false, hit);
    c.icon(glyph::ADD, r, 11.0, ink);
}

/// A color that the user mixed. Under the mouse it shows a small button that removes it.
/// `back` is true for the colors of backgrounds and false for the ones of drawings.
pub fn own_tile(c: &mut Canvas, hits: &mut Hits, r: Rect, color: u32, on: bool, hit: Hit, back: bool) {
    let hover = color_tile(c, hits, r, color, on, hit);
    let (bx, by) = (r.x + r.w - 2.0, r.y + 2.0);
    let over = hits.add(rect(bx - 7.0, by - 7.0, 14.0, 14.0), Hit::Do(Do::Unmix(color, back)));
    if hover || over {
        c.circle(bx, by, 7.5, panel_color(c));
        c.circle(bx, by, 6.5, c.t.ink(if over { 0.9 } else { 0.6 }));
        c.icon(glyph::REMOVE, rect(bx - 6.5, by - 6.5, 13.0, 13.0), 6.5, panel_color(c));
    }
}

/// A part of the options.
#[derive(Clone, PartialEq, Debug)]
pub enum Row {
    /// The pens or the shapes next to each other.
    Kinds(&'static [Kind]),
    /// The drawing as it will look.
    Sample(Kind),
    /// The colors and how many boxes they need.
    Colors(usize),
    Slider(&'static str, Dial),
    Number(&'static str, Num),
    /// Two choices next to each other.
    Pair(&'static str, [(&'static str, bool, Do); 2]),
    /// The groups of drawings that the eraser takes.
    Takes,
    /// Two buttons that remove many drawings at once.
    Clear,
    Font,
    /// The length, the start and the end of a clip.
    Ends,
    /// An option of the whole new file.
    Merge(super::merge::Row),
    /// The pages of the file on screen, with its name.
    Part(String),
    /// The color of all pages, and below it the one that only the page on screen has.
    PageColor,
    /// A switch for a color that only this page or this clip has, and the color.
    OwnColor(&'static str),
    /// The effects of a sound (false) or of a picture, and the picture of the chosen one that the mouse can change.
    Effects(bool),
    Pad,
    /// The curve of the tones, and the place of a clip in the frame.
    Tones,
    Spot,
    /// The button that takes the pauses out.
    Pauses,
    /// The types of transitions, the directions of the chosen one, and its two buttons.
    Joins,
    Ways,
    JoinActs,
    /// The place of the page numbers, on a drawing of a page.
    Numbers,
    /// A switch with a line about it.
    Switch(&'static str, &'static str, Flag),
    Fact(&'static str, String),
    /// Takes the changes of a clip back, or gives them to all clips.
    Acts,
    /// Bold, italic, underline and strikethrough, then the sides.
    Letters,
    Note(&'static str),
}

/// The height of the picture that shows how a drawing will look.
const SAMPLE: f32 = 76.0;

impl Row {
    /// The height with the space below. The rows with nothing here give their own height when they are drawn.
    fn height(&self) -> f32 {
        const LABEL: f32 = 26.0;
        const SPACE: f32 = 16.0;
        match self {
            Row::Merge(_) | Row::Part(_) | Row::PageColor | Row::OwnColor(_) | Row::Joins | Row::Effects(_) | Row::Pad | Row::Tones | Row::Spot | Row::Pauses | Row::Ways | Row::Note(_) | Row::Slider(..) | Row::Number(..) => 0.0,
            Row::Kinds(_) => 36.0 + SPACE,
            Row::Sample(_) => SAMPLE + SPACE,
            Row::Colors(count) => tiles_height(*count) + SPACE,
            Row::Pair(..) | Row::Takes | Row::Clear | Row::Font => LABEL + cards::BUTTON + SPACE,
            Row::Letters | Row::Acts | Row::JoinActs => cards::BUTTON + SPACE,
            Row::Ends => 32.0 * 3.0 + 12.0,
            Row::Numbers => super::merge::SPOTS + SPACE,
            Row::Switch(..) => 44.0 + 10.0,
            Row::Fact(..) => 30.0,
        }
    }
}

/// A card of the options with its title and what it says while it is closed.
pub struct Section {
    group: Group,
    title: &'static str,
    inside: String,
    rows: Vec<Row>,
}

impl Section {
    pub fn new(group: Group, title: &'static str, inside: String, rows: Vec<Row>) -> Self {
        Section { group, title, inside, rows }
    }
}

/// All options that the panel shows: some without a card at the top and at the end, and the cards between them.
#[derive(Default)]
pub struct Page {
    pub first: Vec<Row>,
    pub cards: Vec<Section>,
    pub last: Vec<Row>,
}

/// The options in a card that a click can set back. The ones of a clip have their own button.
pub fn items(s: &State, group: Group) -> super::state::Items {
    let mut to = super::state::Items::default();
    for row in option_page(s).cards.into_iter().filter(|p| p.group == group).flat_map(|p| p.rows) {
        match row {
            Row::Merge(one) => super::merge::give_items(one, &mut to),
            Row::PageColor => to.paints.push(Paint::Page),
            Row::Number(_, num) => to.nums.push(num),
            Row::Numbers => to.nums.push(Num::PdfNumbers),
            Row::Switch(_, _, flag) => to.flags.push(flag),
            _ => {}
        }
    }
    to
}

/// The sections that the details have, with their rows for the editor.
pub fn detail_sections(s: &State, kind: crate::engine::merge::Kind, groups: &[Group]) -> Vec<Section> {
    let own = |row| if matches!(row, super::merge::Row::Color(_, Paint::Page, _)) { Row::PageColor } else { Row::Merge(row) };
    let one = |(group, title, list): (Group, &'static str, Vec<super::merge::Row>)| {
        let inside = super::merge::inside(s, group, &list);
        let rows: Vec<Row> = list.into_iter().map(own).collect();
        Section { group, title, inside, rows }
    };
    super::merge::sections(s, kind).into_iter().filter(|p| groups.contains(&p.0)).map(one).collect()
}

pub fn color_name(color: u32) -> String {
    if color == AUTO { "Auto".into() } else { format!("#{color:06X}") }
}

/// The value of a slider for a drawing.
pub fn dial_text(s: &State, dial: Dial) -> String {
    let value = s.dial(dial);
    match dial {
        Dial::Speed => return format!("{}x", value / 100.0),
        Dial::Loud => return super::film::decibels((value * 10.0).round() as i32),
        Dial::Bass | Dial::Middle | Dial::Treble => return format!("{}{value} dB", if value > 0.0 { "+" } else { "" }),
        Dial::Side if value != 0.0 => return format!("{} {}", value.abs(), if value < 0.0 { "left" } else { "right" }),
        Dial::Side => return "Middle".into(),
        Dial::Tune(_) | Dial::Look(_) => return s.tune(dial).map_or(String::new(), |t| t.text((value * t.scale()).round() as i32)),
        Dial::Light | Dial::Contrast | Dial::Vivid | Dial::X | Dial::Y | Dial::Pitch if value > 0.0 => return format!("+{value}"),
        Dial::Light | Dial::Contrast | Dial::Vivid | Dial::X | Dial::Y | Dial::Pitch => return format!("{value}"),
        Dial::Long | Dial::Fade | Dial::Rise | Dial::Fall | Dial::Cross => return format!("{} s", (value * 10.0).round() / 10.0),
        Dial::From | Dial::To | Dial::Span => return panel::precise(value as f64 + 1e-4),
        _ => {}
    }
    if dial == Dial::Size { format!("{} pt", (value * 10.0).round() / 10.0) } else { format!("{}%", value.round()) }
}

/// The options of the chosen drawing or of the tool.
fn option_page(s: &State) -> Page {
    let e = &s.editor;
    let Some(kind) = e.kind() else {
        if e.tool != InkTool::Eraser {
            if s.timed() && e.film.clip.is_some() {
                return super::film::clip_page(s);
            }
            if s.joint_now().is_some() {
                return super::film::joint_page(s);
            }
            if s.timed() {
                return super::film::whole_page(s);
            }
            let place = super::merge::PLACES[s.settings.num(Num::PdfNumbers).clamp(0, 8) as usize];
            let mut cards = vec![];
            if super::merge::several(s) {
                let pages = s.part(s.selected).0;
                let name = s.files.get(s.selected).and_then(|f| f.file_name()).unwrap_or_default().to_string_lossy().into_owned();
                cards.push(Section::new(Group::Part, "Selected file", if pages.is_empty() { "All pages".into() } else { pages.into() }, vec![Row::Part(name)]));
            }
            cards.extend(detail_sections(s, crate::engine::merge::Kind::Pages, &[Group::Pages, Group::Layout]));
            cards.push(Section::new(Group::Numbers, "Page numbers", place.into(), vec![Row::Numbers]));
            return Page { cards, ..Default::default() };
        }
        let pair = Row::Pair("Erases", [("Whole drawing", !e.part, Do::Part(false)), ("Only a part", e.part, Do::Part(true))]);
        let rows = vec![pair, Row::Slider("Size", Dial::Size), Row::Takes, Row::Clear];
        return Page { cards: vec![Section::new(Group::Erase, "Eraser", dial_text(s, Dial::Size), rows)], ..Default::default() };
    };
    let one = |group, title, rows| Page { cards: vec![Section::new(group, title, String::new(), rows)], ..Default::default() };
    if s.moving() && e.film.ink_tab == 1 {
        let always = e.target().map_or(e.film.always, |i| e.inks[i].1.always);
        let mut rows = vec![Row::Pair("Shows", [("For a time", !always, Do::Always(false)), (if s.gif() { "Whole GIF" } else { "Whole video" }, always, Do::Always(true))])];
        if !always {
            rows.push(Row::Slider("Length", Dial::Long));
        }
        rows.push(Row::Slider("Fade in and out", Dial::Fade));
        return one(Group::Time, "Time on screen", rows);
    }
    let style = &e.styles[kind as usize];
    let cut = e.target().is_some_and(|i| e.inks[i].1.cut.is_some());
    let mut first = vec![];
    match e.tool {
        InkTool::Draw(k) if k.pen() => first.push(Row::Kinds(&PENS)),
        InkTool::Draw(k) if SHAPES.contains(&k) => first.push(Row::Kinds(&SHAPES)),
        _ => {}
    }
    let mut look = vec![];
    // What the eraser cut keeps its outline. Only the color still changes.
    if !cut {
        first.push(Row::Sample(kind));
        match kind {
            Kind::Text => look.extend([Row::Font, Row::Letters, Row::Slider("Size", Dial::Size)]),
            Kind::Step => look.push(Row::Slider("Size", Dial::Size)),
            _ => look.push(Row::Slider("Thickness", Dial::Size)),
        }
    }
    look.push(Row::Slider("Opacity", Dial::Alpha));
    if !cut {
        match kind {
            Kind::Pen | Kind::Marker | Kind::Line | Kind::Arrow => look.push(Row::Slider("Round ends", Dial::Round)),
            Kind::Box => look.push(Row::Slider("Round corners", Dial::Round)),
            _ => {}
        }
        if kind.pen() && e.target().is_none() {
            look.push(Row::Pair("Line", [("By hand", !style.straight, Do::Straight(false)), ("Straight", style.straight, Do::Straight(true))]));
        }
        if matches!(kind, Kind::Box | Kind::Ellipse) {
            look.push(Row::Pair("Inside", [("Empty", !style.fill, Do::Fill(false)), ("Filled", style.fill, Do::Fill(true))]));
        }
    }
    let colors = vec![Row::Colors(COLORS.len() + s.settings.mixed.len() + 1)];
    let inside = if cut { dial_text(s, Dial::Alpha) } else { format!("{}, {}", dial_text(s, Dial::Size), dial_text(s, Dial::Alpha)) };
    let cards = vec![
        Section::new(Group::InkColor, "Color", color_name(style.color), colors),
        Section::new(Group::InkLook, "Style", inside, look),
    ];
    Page { first, cards, last: vec![] }
}

/// Shows on a piece of paper how the next drawing will look. A color under the mouse shows here too.
fn sample(c: &mut Canvas, s: &State, hits: &Hits, kind: Kind, r: Rect) {
    let style = &s.editor.styles[kind as usize];
    // White letters need a dark ground, as on a video.
    let dark = Color::rgb(style.color).brightness() > 0.75 && (s.film() || s.sketches());
    c.fill(r, small_radius(c), if dark { Color::rgb(0x3A3A42) } else { WHITE });
    c.stroke(r, small_radius(c), c.t.ink(0.16));
    let (x, y) = middle(r);
    let mut one = Ink { kind, unit: 1.0, ..Default::default() };
    let wide = (r.w / 2.0 - 34.0).min(110.0);
    one.points = match kind {
        Kind::Text => {
            one.text = "Text".into();
            vec![(0.0, 0.0)]
        }
        Kind::Step => {
            one.text = "1".into();
            vec![(x, y)]
        }
        Kind::Box | Kind::Ellipse => vec![(x - 46.0, y - 20.0), (x + 46.0, y + 20.0)],
        _ if !kind.pen() || style.straight => vec![(x - wide, y + 12.0), (x + wide, y - 12.0)],
        _ => (0..=32).map(|i| i as f32 / 32.0).map(|t| (x - wide + 2.0 * wide * t, y - 17.0 * (t * std::f32::consts::TAU).sin())).collect(),
    };
    style.put_on(&mut one);
    // A very large one would only fill the paper.
    let most = match kind {
        Kind::Text => 44.0,
        Kind::Step => 58.0,
        Kind::Marker | Kind::Brush | Kind::Nib => 32.0,
        _ => 18.0,
    };
    if one.size > most {
        one.size = most;
        one.write();
    }
    if kind == Kind::Text {
        one.points[0] = (x - one.letters.size.0 * one.size / 2.0, y - one.letters.size.1 * one.size / 2.0);
    }
    if let Hit::Do(Do::Color(color)) = hits.hover {
        one.color = color;
    }
    c.clip(r.inset(1.0, 1.0));
    for part in one.parts() {
        c.outline(&part, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], Color::rgb(part.color).alpha(one.alpha));
    }
    c.unclip();
}

/// The height of the tiles with the colors behind the large preview.
pub fn backdrops_height(s: &State) -> f32 {
    tiles_height(PREVIEWS.len() + s.settings.backdrops.len() + 1)
}

/// The colors behind the large preview: the usual ones, the own ones, and a tile that adds one.
pub fn backdrops(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) {
    let now = s.settings.paint(Paint::Preview);
    let count = PREVIEWS.len() + s.settings.backdrops.len() + 1;
    let (all, _) = color_tiles(x, y, w, count);
    for (color, r) in PREVIEWS.iter().zip(&all) {
        let (on, hit) = (*color == now, Hit::Paint(Paint::Preview, *color));
        if *color == AUTO {
            auto_tile(c, hits, *r, on, hit);
        } else {
            color_tile(c, hits, *r, *color, on, hit);
        }
    }
    for (color, r) in s.settings.backdrops.iter().zip(&all[PREVIEWS.len()..]) {
        own_tile(c, hits, *r, *color, *color == now, Hit::Paint(Paint::Preview, *color), true);
    }
    mix_tile(c, hits, all[count - 1], Hit::PickPaint(Paint::Preview));
}

/// Draws the rows from `y` on. Returns the end.
fn draw_rows(c: &mut Canvas, s: &mut State, hits: &mut Hits, rows: &[Row], x: f32, mut y: f32, w: f32) -> f32 {
    let label = |c: &mut Canvas, text: &str, y: f32| cards::label(c, text, x, y, w);
    for row in rows {
        match row {
            Row::Kinds(kinds) => {
                let step = w / kinds.len() as f32;
                c.fill(rect(x, y, w, 36.0), small_radius(c), c.t.ink(0.06));
                for (i, kind) in kinds.iter().enumerate() {
                    let one = InkTool::Draw(*kind);
                    let b = rect(x + i as f32 * step, y, step, 36.0);
                    let hover = hits.add(b, Hit::Do(Do::Tool(one)));
                    let on = s.editor.tool == one;
                    let radius = small_radius(c);
                    pill(c, b, radius, on as u8 as f32, hover);
                    tool_icon(c, one, b, c.t.ink(if on || hover { TEXT } else { DIM + 0.1 }));
                }
            }
            Row::Sample(kind) => sample(c, s, hits, *kind, rect(x, y, w, SAMPLE)),
            Row::Colors(count) => {
                let now = s.editor.style().map_or(0, |l| l.color);
                let (all, _) = color_tiles(x, y, w, *count);
                for (color, r) in COLORS.into_iter().zip(&all) {
                    color_tile(c, hits, *r, color, color == now, Hit::Do(Do::Color(color)));
                }
                for (color, r) in s.settings.mixed.iter().zip(&all[COLORS.len()..]) {
                    own_tile(c, hits, *r, *color, *color == now, Hit::Do(Do::Color(*color)), false);
                }
                mix_tile(c, hits, all[count - 1], Hit::Do(Do::Mix));
            }
            Row::Number(name, num) => {
                let (range, value) = (num.range(), s.settings.num(*num));
                let part = (value - range.min) as f32 / (range.max - range.min) as f32;
                y += art::named(c, s, hits, x, y, w, name, &super::merge::shown(*num, value), part, 0, Knob::Num(*num));
            }
            Row::Slider(name, dial) => {
                let track = rect(x + art::END, y + 22.0 + art::SLIDER, w - art::END * 2.0, 4.0);
                let part = s.dial_part(*dial);
                for (value, name) in super::film::stops(*dial) {
                    let at = super::film::part_of(*dial, *value);
                    let mark = track.x + track.w * at;
                    let here = (at - part).abs() < 0.004;
                    c.fill(rect(mark - 0.75, track.y + 2.0, 1.5, 4.0), 0.75, c.t.ink(if here { TEXT } else { 0.3 }));
                    c.text(name, rect(mark - 20.0, track.y + 6.0, 40.0, 14.0), Regular, 10.0, Center, c.t.ink(if here { TEXT } else { FAINT }));
                }
                y += art::named(c, s, hits, x, y, w, name, &dial_text(s, *dial), part, 0, Knob::Dial(*dial));
                if !super::film::stops(*dial).is_empty() {
                    y += 12.0;
                }
            }
            Row::Pair(name, items) => {
                label(c, name, y);
                choices(c, hits, x, y + 26.0, w, &items.map(|(text, on, what)| (text, on, Hit::Do(what))));
            }
            Row::Merge(one) => y = super::merge::row(c, s, hits, x, y, w, *one),
            Row::Part(name) => {
                c.text(name, rect(x, y, w, 22.0), Regular, 12.5, Left, c.t.ink(DIM));
                y = super::merge::part(c, s, hits, x, y + 28.0, w);
            }
            Row::PageColor => {
                let row = super::merge::Row::Color("Page color", Paint::Page, super::merge::PAPER_COLORS);
                y = super::merge::row(c, s, hits, x, y, w, row);
                if s.draft.as_ref().is_some_and(|d| d.pages > 1) || s.own_color().is_some() {
                    y = draw_rows(c, s, hits, &[Row::OwnColor("Own color for this page")], x, y, w);
                }
            }
            Row::OwnColor(name) => {
                let own = s.own_color();
                cards::label(c, name, x, y, w - 46.0);
                toggle(c, hits, x + w, y + 2.0, own.is_some(), Hit::Do(Do::HasOwn(own.is_none())));
                y += 34.0;
                if let Some(now) = own {
                    y += super::merge::swatches(c, s, hits, x, y, w, super::merge::PAPER_COLORS, now, |color| Hit::Do(Do::Own(Some(color))), Hit::Do(Do::MixOwn)) + 16.0;
                }
            }
            Row::Joins => y += super::film::joins(c, s, hits, x, y, w) + 6.0,
            Row::Effects(look) => y += super::tape::effects(c, s, hits, *look, x, y, w) + 14.0,
            Row::Pad => y += super::tape::pad(c, s, hits, x, y, w) + 14.0,
            Row::Tones => y += art::tones(c, s, hits, x, y, w),
            Row::Spot => y += art::spot(c, s, hits, x, y, w),
            Row::Pauses => y += super::tape::pauses(c, s, hits, x, y, w) + 14.0,
            Row::Ways => {
                label(c, "Direction", y);
                let Some((_, join)) = s.joint_now() else { continue };
                let items: Vec<_> = join.ways().iter().enumerate().map(|(i, way)| (way.0, i == join.way, Hit::Do(Do::Way(i)))).collect();
                y += 26.0 + choices(c, hits, x, y + 26.0, w, &items) + 16.0;
            }
            Row::Numbers => super::merge::spots(c, hits, x, y, w, s.settings.num(Num::PdfNumbers)),
            Row::Takes => {
                label(c, "Works on", y);
                // Each one is a switch of its own, so they do not touch.
                let step = (w + 6.0) / GROUPS.len() as f32;
                for (i, (_, kind)) in GROUPS.iter().enumerate() {
                    let b = rect(x + i as f32 * step, y + 26.0, step - 6.0, cards::BUTTON);
                    let hover = hits.add(b, Hit::Do(Do::Take(i)));
                    let on = s.editor.takes[i];
                    c.fill(b, small_radius(c), if on { c.t.accent.alpha(0.42) } else { c.t.ink(if hover { 0.13 } else { 0.06 }) });
                    tool_icon(c, InkTool::Draw(*kind), b, c.t.ink(if on || hover { TEXT } else { DIM + 0.1 }));
                }
            }
            Row::Clear => {
                label(c, "Clear", y);
                let wide = (w - 8.0) / 2.0;
                let names = if s.gif() { ["Shown now", "Whole GIF"] } else if s.sketches() { ["This picture", ""] } else if s.film() { ["Shown now", "Whole video"] } else { ["This page", "All pages"] };
                for (i, (text, all)) in [(names[0], false), (names[1], true)].into_iter().filter(|n| !n.0.is_empty()).enumerate() {
                    let b = rect(x + i as f32 * (wide + 8.0), y + 26.0, wide, cards::BUTTON);
                    cards::act(c, hits, b, text, s.can_clear(all), Hit::Do(Do::Clear(all)));
                }
            }
            Row::Font => {
                label(c, "Font", y);
                let b = rect(x, y + 26.0, w, cards::BUTTON);
                let hover = hits.add(b, Hit::Do(Do::Font));
                c.fill(b, small_radius(c), c.t.ink(if hover { 0.12 } else { 0.06 }));
                let name = Some(s.text_font()).filter(|f| !f.is_empty()).unwrap_or("Segoe UI").to_string();
                c.sample(&name, &name, rect(b.x + 10.0, b.y, b.w - 38.0, b.h), 13.0, c.t.ink(TEXT));
                c.icon(glyph::CHEVRON, rect(b.x + b.w - 28.0, b.y, 24.0, b.h), 10.0, c.t.ink(DIM));
                s.font_anchor = b;
            }
            Row::Letters => {
                let look = s.editor.styles[Kind::Text as usize].look.clone();
                // Two groups with the same buttons as the other choices.
                let step = (w - 10.0) / 7.0;
                let buttons = [
                    ('\u{E8DD}', look.bold, Do::Bold),
                    ('\u{E8DB}', look.italic, Do::Italic),
                    ('\u{E8DC}', look.under, Do::Under),
                    ('\u{EDE0}', look.strike, Do::Strike),
                    ('\u{E8E4}', look.align == 0, Do::Align(0)),
                    ('\u{E8E3}', look.align == 1, Do::Align(1)),
                    ('\u{E8E2}', look.align == 2, Do::Align(2)),
                ];
                c.fill(rect(x, y, step * 4.0, cards::BUTTON), small_radius(c), c.t.ink(0.06));
                c.fill(rect(x + step * 4.0 + 10.0, y, step * 3.0, cards::BUTTON), small_radius(c), c.t.ink(0.06));
                for (i, (icon, on, what)) in buttons.into_iter().enumerate() {
                    let b = rect(x + i as f32 * step + if i > 3 { 10.0 } else { 0.0 }, y, step, cards::BUTTON);
                    let hover = hits.add(b, Hit::Do(what));
                    let radius = small_radius(c);
                    pill(c, b, radius, on as u8 as f32, hover);
                    c.icon(icon, b, 14.0, c.t.ink(if on || hover { TEXT } else { DIM + 0.1 }));
                }
            }
            Row::Ends => {
                for (i, (name, dial)) in [("Length", Dial::Span), ("Start in the file", Dial::From), ("End in the file", Dial::To)].into_iter().enumerate() {
                    let y = y + i as f32 * 32.0;
                    label(c, name, y);
                    panel::number(c, hits, s, x + w + 6.0, y, &dial_text(s, dial), Knob::Dial(dial), false);
                }
            }
            Row::Acts | Row::JoinActs => {
                let items = match row {
                    Row::Acts => [("Reset", s.tab_changed(), Do::PlainClip), ("Use for all", s.cuts().len() > 1, Do::AllClips)],
                    _ => [("Remove", true, Do::DropJoin), ("Use for all", s.cuts().len() > 2, Do::AllJoins)],
                };
                let wide = (w - 8.0) / 2.0;
                for (i, (text, can, what)) in items.into_iter().enumerate() {
                    cards::act(c, hits, rect(x + i as f32 * (wide + 8.0), y, wide, cards::BUTTON), text, can, Hit::Do(what));
                }
            }
            Row::Switch(name, about, flag) => {
                art::switch(c, hits, x, y, w, Some(super::merge::sign(*flag)), name, about, s.settings.on(*flag), Hit::Toggle(*flag));
            }
            Row::Fact(name, value) => {
                label(c, name, y);
                c.text(value, rect(x, y, w, 22.0), Regular, 12.5, Right, c.t.ink(TEXT));
            }
            Row::Note(text) => {
                y += cards::note(c, text, x, y, w) + 16.0;
            }
        }
        y += row.height();
    }
    y
}

/// What the options for a drawing are about.
pub fn drawing_name(s: &State) -> &'static str {
    let e = &s.editor;
    if e.tool == InkTool::Eraser { "Eraser" } else { one_name(e) }
}

/// The name of the chosen drawing.
fn one_name(e: &Editor) -> &'static str {
    e.kind().map_or("", kind_name)
}

/// The title of the options, next to the buttons of the window.
pub fn panel_title(c: &mut Canvas, all: Rect, title: &str) {
    // A narrow panel has room for one word. A long one gets smaller before it reaches the buttons.
    let room = all.w - 190.0;
    let title = if c.measure(title, Medium, 14.0) > room { title.trim_end_matches(" editor").trim_end_matches(" Editor").trim_end_matches(" Maker") } else { title };
    let size = 14.0 * (room / c.measure(title, Medium, 14.0)).min(1.0);
    c.text(title, rect(all.x + 16.0, TITLE_TOP, room.max(130.0), 28.0), Medium, size, Left, c.t.ink(TEXT));
}

/// The bar with the drawing tools for a picture or a GIF. At the top it shares the room with the title, and without room there it floats
/// over the lower end of the picture. `end` is where the room at the top ends, and `low` the lower end of the picture.
pub fn photo_bar(c: &mut Canvas, s: &mut State, hits: &mut Hits, start: f32, end: f32, low: f32) {
    let timeline = super::studio::timeline_height(c, s) > 0.0;
    // On a picture the first text is larger than on a page, as on a video.
    s.editor.wear(true);
    let title = c.measure(&panel::preview_name(s), Medium, 14.0) + super::merge::TITLE_MORE + 12.0;
    let least = title.min(150.0);
    let tools = BarParts::new(c, s, end - start - least, true, timeline);
    let room = c.w - s.editor.options.w;
    s.editor.top = (s.settings.on(Flag::EditorTop) && tools.w + least <= end - start).then(|| ((room - tools.w) / 2.0).max(start + title).min(end - tools.w).round());
    if let Some(x) = s.editor.top {
        return tool_row(c, s, hits, &tools, x, (TITLE_HEIGHT - BUTTON) / 2.0);
    }
    let parts = BarParts::new(c, s, room - 26.0, !s.settings.on(Flag::EditorTop), timeline);
    let r = rect(((room - parts.w) / 2.0).round() - 5.0, low - HIGH - 6.0, parts.w + 10.0, HIGH);
    plate(c, hits, r);
    tool_row(c, s, hits, &parts, r.x + 5.0, r.y + 5.0);
}

/// The options of a drawing or of a tool that draws, in the panel of Image Editor. Returns the end.
pub fn ink_rows(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect, y: f32) -> f32 {
    draw_page(c, s, hits, area, y, &option_page(s))
}

/// Draws the options from `y` on. The cards are a little wider than the rows without one. Returns the end.
fn draw_page(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect, mut y: f32, page: &Page) -> f32 {
    let (x, w) = (area.x + 16.0, area.w - 32.0);
    if !page.first.is_empty() {
        y = draw_rows(c, s, hits, &page.first, x, y + 4.0, w);
    }
    for part in &page.cards {
        let head = cards::about(s, part.group, part.title, &part.inside);
        y = cards::card(c, hits, area.x + cards::EDGE, y, area.w - 2.0 * cards::EDGE, head, |c, hits, x, y, w| draw_rows(c, s, hits, &part.rows, x, y, w));
    }
    if !page.last.is_empty() {
        y = draw_rows(c, s, hits, &page.last, x, y + 8.0, w);
    }
    y
}

/// The options at the right side of the document, over the whole height of the window like the details.
fn options_panel(c: &mut Canvas, s: &mut State, hits: &mut Hits, all: Rect) {
    let e = &s.editor;
    let clip = e.film.clip.filter(|i| s.timed() && *i < s.cuts().len()).map(|i| format!("{} {}", if s.tape() { "Sound" } else { "Clip" }, i + 1));
    let film = s.timed();
    let title = match (e.kind(), e.tool, &clip) {
        (Some(_), ..) | (_, InkTool::Eraser, _) => drawing_name(s),
        (.., Some(name)) => name,
        _ if s.joint_now().is_some() => "Transition",
        _ => art::tool_name(s.tool),
    };
    panel_title(c, all, title);
    let mut area = rect(all.x, TITLE_HEIGHT, all.w, all.h - TITLE_HEIGHT);
    // The button that makes the file has its own place below everything that scrolls.
    let foot = super::home::export_height(s);
    area.h -= foot;
    super::home::export(c, s, hits, rect(area.x, area.y + area.h, area.w, foot));
    let tabs = if film { super::film::tabs(s) } else { (&[][..], 0) };
    if !tabs.0.is_empty() {
        cards::tabs(c, hits, area, tabs.0, tabs.1, |i| Hit::Do(Do::Tab(i)));
        (area.y, area.h) = (area.y + cards::TABS, area.h - cards::TABS);
    }
    // The options of a file are for the one on screen, unless the user types them now.
    if !film
        && s.edit.is_none()
        && let Some(i) = s.source_of(s.scroll.page, 0).and_then(|(file, _)| s.files.iter().position(|f| *f == file))
    {
        s.selected = i;
    }
    let page = option_page(s);
    let e = &mut s.editor;
    e.options = area;
    let at = e.options_at;
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    let mut y = draw_page(c, s, hits, area, area.y + 12.0 - at, &page);
    let e = &s.editor;
    if e.kind().is_none() && e.tool == InkTool::Select && (!film || super::film::info_open(s)) {
        y = panel::hidden_info(c, s, hits, area.x + cards::EDGE, y, area.w - 2.0 * cards::EDGE);
    }
    hits.range = None;
    c.unclip();
    super::side::end_options(c, s, hits, area, y, at);
}

const TRACK_ROW: f32 = 30.0;
const TRACK_LINE: f32 = 9.0;

/// The size of the right-click menu.
pub fn track_menu_size(s: &State) -> (f32, f32) {
    (216.0, 12.0 + s.track_rows().iter().map(|r| if r.is_some() { TRACK_ROW } else { TRACK_LINE }).sum::<f32>())
}

pub fn track_menu(c: &mut Canvas, s: &State, chosen: usize, hits: &mut Hits) {
    menu_background(c, s);
    let mut y = 6.0;
    for (i, row) in s.track_rows().iter().enumerate() {
        let Some((what, name, key, can)) = *row else {
            c.fill(rect(12.0, y + 4.0, c.w - 24.0, 1.0), 0.0, c.t.ink(0.10));
            y += TRACK_LINE;
            continue;
        };
        let r = rect(6.0, y, c.w - 12.0, TRACK_ROW);
        hits.add(r, Hit::Row(i));
        if i == chosen && can {
            c.fill(r, 6.0, c.t.ink(0.10));
        }
        let ink = c.t.ink(if can { TEXT } else { 0.28 });
        super::film::action_icon(c, what, rect(r.x + 5.0, r.y, 24.0, r.h), ink);
        c.text(name, rect(r.x + 36.0, r.y, r.w - 40.0, r.h), Regular, 13.0, Left, ink);
        c.text(key, rect(r.x + 36.0, r.y, r.w - 46.0, r.h), Regular, 12.0, Right, c.t.ink(if can { FAINT } else { 0.2 }));
        y += TRACK_ROW;
    }
}

pub fn tip(s: &State, what: Do) -> Option<String> {
    let text = match what {
        Do::Tool(InkTool::Draw(Kind::Text) | InkTool::Eraser) | Do::Draw | Do::Shapes if s.tool_of(what) == Some(s.editor.tool) => "Back to Select  (V)",
        Do::Take(i) if s.editor.takes[i] => return Some(format!("{}: on", GROUPS[i].0)),
        Do::Take(i) => return Some(format!("{}: off", GROUPS[i].0)),
        Do::Draw => "Draw",
        Do::Shapes => "Shapes",
        Do::Tool(tool) => return Some(format!("{}  ({})", tool.name(), tool.key())),
        Do::Color(color) => return Some(color_name(color)),
        Do::Mix => "Add another color",
        Do::Unmix(..) => "Remove this color",
        Do::Bar if s.editor.top.is_some() => "Move the bar to the bottom",
        Do::Bar => "Move the bar to the top",
        Do::Bold => "Bold  (Ctrl+B)",
        Do::Italic => "Italic  (Ctrl+I)",
        Do::Under => "Underline  (Ctrl+U)",
        Do::Strike => "Strikethrough",
        Do::Align(0) => "Left",
        Do::Align(1) => "Center",
        Do::Align(_) => "Right",
        Do::Undo => "Undo  (Ctrl+Z)",
        Do::Redo => "Redo  (Ctrl+Y)",
        Do::Split => "Split  (S)",
        Do::CutLeft => "Delete left  (Q)",
        Do::CutRight => "Delete right  (W)",
        Do::Double => "Duplicate  (Ctrl+D)",
        Do::Delete => "Delete  (Delete)",
        Do::Back if s.gif() && s.settings.num(Num::GifMotion) == 0 => "Play backwards",
        Do::Back if s.gif() => "Play both ways",
        Do::Both => "Play forward",
        Do::Back if s.can_reverse() => "Play backwards",
        Do::Back => "Only clips of up to 10 minutes can play backwards",
        Do::Pauses => "Take out the pauses",
        Do::PlainClip => "Take back the changes of this tab",
        Do::AllClips => "Give all clips the values of this tab",
        Do::TurnClip => "Turn right",
        Do::TurnPage if s.sketches() => "Turn right",
        Do::TurnPage => "Turn this page right",
        Do::Mirror => "Mirror",
        Do::Flip => "Mirror upside down",
        Do::Snap if s.settings.on(Flag::EditorSnap) => "Snapping: on  (N)",
        Do::Snap => "Snapping: off  (N)",
        Do::WholeFilm if s.tape() => "Show the whole sound  (Shift+Z)",
        Do::WholeFilm if s.gif() => "Show the whole GIF  (Shift+Z)",
        Do::WholeFilm => "Show the whole video  (Shift+Z)",
        Do::DropJoin => "Leave a plain cut here",
        Do::AllJoins => "Put this transition between all clips",
        Do::Own(Some(color)) => return Some(color_name(color)),
        Do::MixOwn => "Add another color",
        Do::Longer(true) => "Zoom in  (Ctrl and mouse wheel)",
        Do::Longer(false) => "Zoom out  (Ctrl and mouse wheel)",
        Do::Pages if s.lined() && s.settings.on(Flag::EditorPages) => "Hide the timeline",
        Do::Pages if s.lined() => "Show the timeline",
        Do::Fit if s.film() => "Fit to the window",
        Do::Fit if s.editor.fit_wide => "Fit to the page",
        Do::Fit => "Fit to the width",
        Do::Pages if s.settings.on(Flag::EditorPages) => "Hide the pages",
        Do::Pages => "Show the pages",
        Do::Options if s.settings.on(Flag::EditorOptions) => "Hide the options",
        Do::Options => "Show the options",
        _ => return None,
    };
    Some(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Tool;
    use crate::engine::pages::Put;
    use crate::settings::Settings;
    use crate::ui::state::Draft;

    /// Two files on two pages of 100 by 200 points. On the screen they are twice as large.
    fn open() -> State {
        let mut s = State::new(Settings::default());
        s.tool = crate::settings::Tool::Pdf;
        s.set_files(vec!["a.pdf".into(), "b.pdf".into()]);
        let put = |file| vec![Put { file, page: 0, m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], size: (100.0, 200.0) }];
        s.draft = Some(Draft { pages: 2, starts: vec![0.0, 1.0], order: s.files.clone(), sizes: vec![(100.0, 200.0); 2], puts: vec![put(0), put(1)], ..Default::default() });
        s.large = true;
        s.scroll.area = rect(0.0, 0.0, 400.0, 900.0);
        s.editor.pages = vec![(0, rect(10.0, 10.0, 200.0, 400.0)), (1, rect(10.0, 420.0, 200.0, 400.0))];
        s
    }

    fn stroke(s: &mut State, from: Point, to: Point) {
        assert_eq!(s.press_ink(from.0, from.1, false), Press::Held);
        s.drag_ink(to.0, to.1, false);
        s.drop_ink();
    }

    #[test]
    fn a_line_belongs_to_the_page_under_it() {
        let mut s = open();
        assert!(s.edits());
        assert_eq!(s.press_ink(30.0, 30.0, false), Press::Pan);
        assert!(!s.editor.blank);
        s.pick_tool(InkTool::Draw(Kind::Pen));
        stroke(&mut s, (30.0, 440.0), (50.0, 480.0));
        let (file, ink) = &s.editor.inks[0];
        assert_eq!((file.to_str().unwrap(), ink.page, &ink.points[..]), ("b.pdf", 0, &[(10.0, 10.0), (20.0, 30.0)][..]));
        // Next to the pages nothing starts, and the preview may close.
        assert_eq!(s.press_ink(350.0, 30.0, false), Press::Pan);
        assert!(s.editor.blank);
        // Without the editor, only a press next to the picture may close the preview.
        s.tool = Tool::Convert;
        let pages = std::mem::take(&mut s.editor.pages);
        s.lens.shown = rect(100.0, 100.0, 200.0, 100.0);
        assert!(!s.edits() && s.press_ink(150.0, 150.0, false) == Press::Pan && !s.editor.blank);
        assert!(s.press_ink(50.0, 150.0, false) == Press::Pan && s.editor.blank);
        (s.editor.pages, s.tool, s.lens.shown) = (pages, Tool::Pdf, Rect::default());
        s.undo_ink(false);
        assert!(s.editor.inks.is_empty() && s.editor.past.is_empty());
        s.undo_ink(true);
        assert_eq!(s.editor.inks.len(), 1);
        s.pick_tool(InkTool::Eraser);
        stroke(&mut s, (100.0, 700.0), (120.0, 700.0));
        assert_eq!((s.editor.inks.len(), s.editor.past.len()), (1, 1));
        // A quick move over the line still finds it.
        stroke(&mut s, (20.0, 700.0), (45.0, 430.0));
        assert!(s.editor.inks.is_empty());
        s.undo_ink(false);
        assert_eq!(s.editor.inks.len(), 1);
    }

    #[test]
    fn the_eraser_can_take_a_part() {
        let mut s = open();
        s.pick_tool(InkTool::Draw(Kind::Line));
        stroke(&mut s, (30.0, 100.0), (190.0, 100.0));
        s.pick_tool(InkTool::Eraser);
        s.act_ink(Do::Part(true));
        stroke(&mut s, (110.0, 80.0), (110.0, 120.0));
        let ink = &s.editor.inks[0].1;
        assert!(ink.touches((20.0, 45.0), 0.5) && !ink.touches((50.0, 45.0), 0.5) && ink.touches((80.0, 45.0), 0.5));
        // Over the whole line nothing is left.
        stroke(&mut s, (20.0, 100.0), (200.0, 100.0));
        assert!(s.editor.inks.is_empty());
        s.undo_ink(false);
        s.undo_ink(false);
        assert!(s.editor.inks[0].1.cut.is_none());
    }

    #[test]
    fn the_eraser_takes_only_the_groups_that_are_on() {
        let mut s = open();
        for (kind, y) in [(Kind::Pen, 100.0), (Kind::Marker, 160.0), (Kind::Line, 220.0), (Kind::Line, 500.0)] {
            s.pick_tool(InkTool::Draw(kind));
            stroke(&mut s, (30.0, y), (190.0, y));
        }
        s.pick_tool(InkTool::Eraser);
        s.act_ink(Do::Take(1));
        stroke(&mut s, (110.0, 80.0), (110.0, 180.0));
        let kinds = |s: &State| s.editor.inks.iter().map(|i| i.1.kind).collect::<Vec<_>>();
        assert_eq!(kinds(&s), [Kind::Marker, Kind::Line, Kind::Line]);
        // The page on screen, then all pages. The highlighter stays.
        s.act_ink(Do::Clear(false));
        assert_eq!(kinds(&s), [Kind::Marker, Kind::Line]);
        assert!(!s.can_clear(false) && s.can_clear(true));
        s.act_ink(Do::Clear(true));
        assert_eq!(kinds(&s), [Kind::Marker]);
        s.undo_ink(false);
        assert_eq!(s.editor.inks.len(), 2);
        // The last group that goes off turns all on.
        for i in [0, 2, 3] {
            s.act_ink(Do::Take(i));
        }
        assert_eq!(s.editor.takes, [true; 4]);
    }

    #[test]
    fn a_second_click_goes_back_to_select() {
        let mut s = open();
        for what in [Do::Draw, Do::Shapes, Do::Tool(InkTool::Draw(Kind::Text)), Do::Tool(InkTool::Eraser)] {
            s.act_ink(what);
            assert_eq!(Some(s.editor.tool), s.tool_of(what));
            s.act_ink(what);
            assert_eq!(s.editor.tool, InkTool::Select);
        }
        // The panel only chooses.
        for _ in 0..2 {
            s.act_ink(Do::Tool(InkTool::Draw(Kind::Nib)));
            assert_eq!(s.editor.tool, InkTool::Draw(Kind::Nib));
        }
    }

    #[test]
    fn straight_lines_and_shapes() {
        let mut s = open();
        s.pick_tool(InkTool::Draw(Kind::Marker));
        s.act_ink(Do::Straight(true));
        s.press_ink(30.0, 30.0, false);
        for (x, y) in [(60.0, 80.0), (90.0, 40.0), (150.0, 36.0)] {
            s.drag_ink(x, y, false);
        }
        assert_eq!(s.editor.inks[0].1.points, [(10.0, 10.0), (70.0, 13.0)]);
        // Shift makes it level.
        s.drag_ink(150.0, 36.0, true);
        s.drop_ink();
        assert!((s.editor.inks[0].1.points[1].1 - 10.0).abs() < 1e-3);
        s.pick_tool(InkTool::Draw(Kind::Box));
        // A click makes no box.
        stroke(&mut s, (30.0, 200.0), (30.5, 200.0));
        assert_eq!(s.editor.inks.len(), 1);
        s.pick_tool(InkTool::Draw(Kind::Step));
        for y in [100.0, 150.0, 200.0] {
            stroke(&mut s, (50.0, y), (50.0, y));
        }
        let texts: Vec<&str> = s.editor.inks[1..].iter().map(|i| i.1.text.as_str()).collect();
        assert_eq!((texts, s.editor.past.len()), (vec!["1", "2", "3"], 4));
    }

    #[test]
    fn the_bar_remembers_the_last_pen_and_shape() {
        let mut s = open();
        s.act_ink(Do::Draw);
        assert_eq!(s.editor.tool, InkTool::Draw(Kind::Pen));
        s.act_ink(Do::Tool(InkTool::Draw(Kind::Nib)));
        s.act_ink(Do::Tool(InkTool::Draw(Kind::Ellipse)));
        s.act_ink(Do::Draw);
        assert_eq!(s.editor.tool, InkTool::Draw(Kind::Nib));
        s.act_ink(Do::Shapes);
        assert_eq!(s.editor.tool, InkTool::Draw(Kind::Ellipse));
        // Each kind finds its own style.
        for (i, kind) in KINDS.into_iter().enumerate() {
            assert_eq!(kind as usize, i);
        }
        // A thicker pen makes the shapes thicker, but not the brush.
        s.act_ink(Do::Tool(InkTool::Draw(Kind::Pen)));
        s.set_dial(Dial::Size, 9.0);
        s.act_ink(Do::Color(0x123456));
        assert_eq!([Kind::Box, Kind::Brush].map(|k| (s.editor.styles[k as usize].size, s.editor.styles[k as usize].color)), [(9.0, 0x123456), (8.0, 0x123456)]);
    }

    #[test]
    fn a_chosen_drawing_changes() {
        let mut s = open();
        s.pick_tool(InkTool::Draw(Kind::Box));
        stroke(&mut s, (50.0, 50.0), (110.0, 90.0));
        s.pick_tool(InkTool::Select);
        // The edge of the box moves it, and then its inside does too.
        stroke(&mut s, (80.0, 50.0), (90.0, 60.0));
        stroke(&mut s, (90.0, 80.0), (100.0, 90.0));
        assert_eq!(s.editor.inks[0].1.bounds(), [30.0, 30.0, 60.0, 50.0]);
        let steps = s.editor.past.len();
        s.act_ink(Do::Color(0x0090FF));
        s.act_ink(Do::Fill(true));
        assert!(s.editor.inks[0].1.fill && s.editor.inks[0].1.color == 0x0090FF && s.editor.past.len() == steps + 2);
        // One drag of a slider is one step.
        for part in [0.3, 0.5, 0.8] {
            s.slide_dial(Dial::Round, part);
        }
        s.end_dial();
        assert!(s.editor.past.len() == steps + 3 && s.editor.inks[0].1.round == 0.8);
        // A corner changes the size, and the cursor says so before and while it moves.
        s.editor.mouse = (130.0, 110.0);
        assert_eq!(s.pull_way(), Some(Way::Down));
        s.editor.mouse = (130.0, 70.0);
        assert_eq!(s.pull_way(), Some(Way::Up));
        s.editor.mouse = (100.0, 90.0);
        assert!(s.pull_way().is_none() && s.over_ink());
        s.press_ink(130.0, 110.0, false);
        s.editor.mouse = (300.0, 300.0);
        assert_eq!(s.pull_way(), Some(Way::Down));
        s.drop_ink();
        stroke(&mut s, (130.0, 110.0), (150.0, 150.0));
        assert_eq!(s.editor.inks[0].1.bounds(), [30.0, 30.0, 70.0, 70.0]);
        // The first press next to the pages lets it go.
        s.press_ink(350.0, 30.0, false);
        assert!(!s.editor.blank && s.editor.picked.is_none());
        stroke(&mut s, (100.0, 100.0), (100.0, 100.0));
        s.remove_ink();
        assert!(s.editor.inks.is_empty());
    }

    #[test]
    fn mixed_colors_stay() {
        let mut s = open();
        s.pick_tool(InkTool::Draw(Kind::Marker));
        for color in (1..=10).chain([5, COLORS[0], 7]) {
            s.mix_ink(color);
            assert_eq!(s.ink_color(), Some(color));
        }
        // The newest is the last one, and the oldest went away.
        assert_eq!(s.settings.mixed, [2, 3, 4, 5, 6, 7, 8, 9, 10]);
        s.act_ink(Do::Unmix(7, false));
        assert_eq!(s.settings.mixed, [2, 3, 4, 5, 6, 8, 9, 10]);
        assert_eq!(s.ink_color(), Some(Style::new(Kind::Marker).color));
    }

    #[test]
    fn a_removed_color_stays_in_drawings() {
        let mut s = open();
        s.pick_tool(InkTool::Draw(Kind::Box));
        s.mix_ink(0x123456);
        stroke(&mut s, (30.0, 30.0), (90.0, 90.0));
        s.act_ink(Do::Unmix(0x123456, false));
        assert_eq!(s.editor.inks[0].1.color, 0x123456);
    }

    #[test]
    fn backgrounds_come_and_go() {
        let mut s = open();
        s.mix_backdrop(Paint::Preview, 0x123456);
        s.mix_backdrop(Paint::Preview, PREVIEWS[1]);
        s.mix_backdrop(Paint::Preview, 0x654321);
        assert_eq!(s.settings.backdrops, [0x123456, 0x654321]);
        s.act_ink(Do::Unmix(0x123456, true));
        assert_eq!(s.settings.paint(Paint::Preview), 0x654321);
        s.act_ink(Do::Unmix(0x654321, true));
        assert!(s.settings.backdrops.is_empty() && s.settings.paint(Paint::Preview) == AUTO);
    }

    #[test]
    fn one_page_turns() {
        let mut s = open();
        s.scroll.page = 1;
        s.act_ink(Do::TurnPage);
        assert_eq!((s.merge_items()[0].turns.len(), s.merge_items()[1].turns.clone(), s.edited()), (0, vec![(0, 1)], true));
        // New drawings stand upright on it, together with the turn of the file.
        s.parts.entry("b.pdf".into()).or_default().1 = 1;
        assert_eq!((s.first_turn(0), s.first_turn(1), s.new_ink(Kind::Line, 1, 0, (0.0, 0.0)).turn), (0, 1, 2));
        s.undo_ink(false);
        assert_eq!((s.editor.turns.len(), s.first_turn(1)), (0, 0));
        s.undo_ink(true);
        for _ in 0..3 {
            s.act_ink(Do::TurnPage);
        }
        assert!(s.editor.turns.is_empty());
    }

    #[test]
    fn a_page_can_have_its_own_paper() {
        let mut s = open();
        s.scroll.page = 1;
        s.act_ink(Do::Own(Some(0x112233)));
        let papers = |s: &State| [0, 1].map(|i| (s.own_paper(i), s.file_paper(i)));
        assert_eq!(papers(&s), [(None, 0xFFFFFF), (Some(0x112233), 0x112233)]);
        assert_eq!((s.merge_items()[1].papers.clone(), s.edited()), (vec![(0, 0x112233)], true));
        // The color of all pages leaves it alone.
        s.settings.set_paint(Paint::Page, 0);
        assert_eq!(papers(&s), [(None, 0), (Some(0x112233), 0x112233)]);
        s.act_ink(Do::HasOwn(false));
        assert!(s.editor.papers.is_empty());
        // The switch starts with the color of the others, and later that color changes alone.
        s.act_ink(Do::HasOwn(true));
        s.settings.set_paint(Paint::Page, 7);
        assert_eq!(papers(&s), [(None, 7), (Some(0), 0)]);
        s.act_ink(Do::HasOwn(false));
        // On a shared sheet, all its pages get the color. A file takes its colors along when it leaves.
        let d = s.draft.as_mut().unwrap();
        let other = d.puts.remove(1);
        d.puts[0].extend(other);
        s.scroll.page = 0;
        s.act_ink(Do::Own(Some(5)));
        assert_eq!(s.editor.papers.len(), 2);
        s.set_files(vec!["b.pdf".into()]);
        assert_eq!(s.editor.papers.len(), 1);
    }

    #[test]
    fn texts_can_change_and_move() {
        let mut s = open();
        s.pick_tool(InkTool::Draw(Kind::Text));
        assert_eq!(s.press_ink(50.0, 50.0, false), Press::Done);
        // A text without letters leaves nothing.
        s.finish_text();
        assert!(s.editor.inks.is_empty() && s.editor.past.is_empty());
        s.set_dial(Dial::Size, 90.0);
        s.press_ink(50.0, 50.0, false);
        s.insert_text("Hi you");
        s.move_caret(Move::WordLeft, false);
        s.insert_text("to ");
        assert_eq!((s.editor.inks[0].1.text.as_str(), s.editor.caret), ("Hi to you", 6));
        s.move_caret(Move::Home, true);
        assert_eq!(s.editor.can_copy().as_deref(), Some("Hi to "));
        s.delete_text(Move::Left);
        s.delete_text(Move::Right);
        assert_eq!(s.editor.inks[0].1.text, "ou");
        s.act_ink(Do::Bold);
        assert!(s.editor.inks[0].1.look.bold);
        // The next press ends the text and starts no other one. The text stays chosen.
        assert_eq!(s.press_ink(150.0, 300.0, false), Press::Done);
        assert_eq!((s.editor.inks.len(), s.editor.typing, s.editor.picked, s.editor.past.len()), (1, None, Some(0), 1));
        let before = s.editor.inks[0].1.points[0];
        stroke(&mut s, (62.0, 50.0), (82.0, 90.0));
        let after = s.editor.inks[0].1.points[0];
        assert!((after.0 - before.0 - 10.0).abs() < 0.01 && (after.1 - before.1 - 20.0).abs() < 0.01);
        // A double-click changes the letters.
        s.press_ink(82.0, 90.0, false);
        assert_eq!(s.editor.typing, Some(0));
        s.choose_all_text();
        s.insert_text("");
        s.finish_text();
        assert!(s.editor.inks.is_empty());
    }

    #[test]
    fn long_texts_stay_on_the_page() {
        let mut s = open();
        s.pick_tool(InkTool::Draw(Kind::Text));
        s.press_ink(110.0, 50.0, false);
        s.insert_text("a long text that needs more than one line on this page");
        let b = s.editor.inks[0].1.bounds();
        assert!(b[2] <= 100.0 && b[3] > 22.0, "{b:?}");
        let first = s.editor.caret;
        s.move_caret(Move::Up, false);
        assert!(s.editor.caret < first);
        s.move_caret(Move::Down, false);
        assert!(s.editor.caret > first - 6);
    }
}
