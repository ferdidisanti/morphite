//! The large preview of a merged PDF: the small pages at the side, the bar with the tools, the options, and what
//! the user draws and writes on the pages.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::panel;
use super::state::{Hit, Knob, State};
use super::view::*;
use crate::engine::ink::{self, Grip, Ink, Kind, Look, Matrix, Point};
use crate::settings::{Flag, Num};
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

const SHAPES: [Kind; 5] = [Kind::Line, Kind::Arrow, Kind::Box, Kind::Ellipse, Kind::Step];

/// All tools with their keys.
pub const TOOLS: [(InkTool, char); 10] = [
    (InkTool::Select, 'V'),
    (InkTool::Draw(Kind::Pen), 'P'),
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

    fn key(self) -> char {
        TOOLS.iter().find(|t| t.0 == self).map_or(' ', |t| t.1)
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Pen => "Pen",
        Kind::Marker => "Highlighter",
        Kind::Line => "Line",
        Kind::Arrow => "Arrow",
        Kind::Box => "Rectangle",
        Kind::Ellipse => "Ellipse",
        Kind::Step => "Step",
        Kind::Text => "Text",
    }
}

/// The colors of the menu.
const NAMED: [(u32, &str); 7] =
    [(0x1A1A1A, "Black"), (0xE5484D, "Red"), (0xF76B15, "Orange"), (0xFFD60A, "Yellow"), (0x30A46C, "Green"), (0x0090FF, "Blue"), (0xFFFFFF, "White")];

/// The colors of the options panel, five in a row.
const COLORS: [u32; 20] = [
    0x1A1A1A, 0x5F6368, 0x9AA0A6, 0xDADCE0, 0xFFFFFF, 0xF28B82, 0xFDD663, 0x81C995, 0x78D9EC, 0x8AB4F8, 0xE5484D, 0xFFD60A, 0x30A46C, 0x24C1E0,
    0x0090FF, 0xC5221F, 0xF76B15, 0x188038, 0x8E4EC6, 0x1967D2,
];

const WIDTHS: [&str; 4] = ["Thin", "Medium", "Thick", "Extra thick"];

/// The four widths of the menu, in points on a page that is as wide as A4.
fn widths(kind: Kind) -> [f32; 4] {
    if kind == Kind::Marker { [8.0, 14.0, 24.0, 36.0] } else { [1.0, 3.0, 6.0, 12.0] }
}

/// The smallest and the largest size.
fn size_range(kind: Option<Kind>) -> (f32, f32) {
    match kind {
        Some(Kind::Marker) => (2.0, 60.0),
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
            Kind::Text => (0x1A1A1A, 14.0),
            Kind::Step => (0xE5484D, 26.0),
            _ => (0xE5484D, 3.0),
        };
        let (round, alpha) = (if kind == Kind::Box { 0.0 } else { 1.0 }, if kind == Kind::Marker { 0.4 } else { 1.0 });
        Style { color, size, round, alpha, fill: false, straight: false, look: Look::default() }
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

const KINDS: [Kind; 8] = [Kind::Pen, Kind::Marker, Kind::Line, Kind::Arrow, Kind::Box, Kind::Ellipse, Kind::Step, Kind::Text];

/// A number of the options that has a slider.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dial {
    Size,
    Round,
    Alpha,
}

/// A menu over the bar.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pop {
    Shapes,
    Colors,
    Style,
}

/// What a button of the editor does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Tool(InkTool),
    Open(Pop),
    Color(u32),
    Width(usize),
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
    Remove,
    Undo,
    Redo,
    /// Changes between the whole page and its width.
    Fit,
    /// Shows or hides the small pages and the options.
    Pages,
    Options,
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

type Inks = Vec<(PathBuf, Ink)>;

pub struct Editor {
    pub tool: InkTool,
    /// The shape on the button of the bar.
    shape: Kind,
    styles: [Style; 8],
    pub open: Option<Pop>,
    pub inks: Inks,
    past: Vec<Inks>,
    next: Vec<Inks>,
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
    sliding: bool,
    /// The mouse went down next to the pages. If it does not move, the preview closes.
    pub blank: bool,
    /// The eraser takes only what it touches. Its width in points.
    part: bool,
    rubber: f32,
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
    /// The options at the right, when they are on screen.
    pub options: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Editor {
            tool: InkTool::Select,
            shape: Kind::Box,
            styles: KINDS.map(Style::new),
            open: None,
            inks: vec![],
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
            rubber: 16.0,
            mouse: (0.0, 0.0),
            fit_wide: false,
            pages: vec![],
            side: Rect::default(),
            side_at: 0.0,
            side_room: 0.0,
            side_page: usize::MAX,
            options: false,
        }
    }
}

impl Editor {
    fn save(&mut self) {
        self.past.push(self.inks.clone());
        self.next.clear();
        if self.past.len() > 200 {
            self.past.remove(0);
        }
    }

    pub fn forget(&mut self) {
        (self.past, self.next, self.typing, self.held, self.picked) = (vec![], vec![], None, None, None);
    }

    /// The drawing that the options change.
    fn target(&self) -> Option<usize> {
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
    fn show_style(&mut self, i: usize) {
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
        self.large && self.merge() && self.in_pages() && self.scrolls()
    }

    /// The way from a page of a file to the screen.
    fn way(&self, page: usize, put: usize, r: Rect) -> Option<Matrix> {
        let d = self.draft.as_ref()?;
        let k = (r.w / d.sizes.get(page)?.0.max(1.0)) as f64;
        Some(ink::both(d.puts.get(page)?.get(put)?.m, [k, 0.0, 0.0, k, r.x as f64, r.y as f64]))
    }

    fn page_area(&self, page: usize) -> Option<Rect> {
        self.editor.pages.iter().find(|p| p.0 == page).map(|p| p.1)
    }

    /// The page of a file under the mouse. Next to it, the nearest one on the same page of the new file.
    fn put_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let (page, r) = *self.editor.pages.iter().find(|p| p.1.contains(x, y))?;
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
        let d = self.draft.as_ref()?;
        let p = d.puts.get(page)?.get(put)?;
        Some((d.order.get(p.file)?.clone(), p.page))
    }

    /// Where a drawing is on the screen, on the page nearest to the mouse.
    fn place_of(&self, i: usize, (x, y): Point) -> Option<(usize, usize)> {
        let (file, ink) = self.editor.inks.get(i)?;
        let away = |r: Rect| (x - x.clamp(r.x, r.x + r.w)).hypot(y - y.clamp(r.y, r.y + r.h));
        let puts = |page: usize| self.draft.as_ref().and_then(|d| d.puts.get(page)).map_or(0, Vec::len);
        let all = self.editor.pages.iter().flat_map(|p| (0..puts(p.0)).map(|put| (p.0, put, away(p.1))));
        let own = all.filter(|p| self.source_of(p.0, p.1).is_some_and(|s| s.0 == *file && s.1 == ink.page));
        own.min_by(|a, b| a.2.total_cmp(&b.2)).map(|p| (p.0, p.1))
    }

    /// The upper one of the drawings at this place.
    fn ink_at(&self, page: usize, put: usize, at: Point, room: f32) -> Option<usize> {
        let (file, own) = self.source_of(page, put)?;
        self.editor.inks.iter().rposition(|(f, i)| *f == file && i.page == own && i.touches(at, room))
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

    /// What the mouse can take with the select tool: a grip or a drawing.
    pub fn over_ink(&self) -> bool {
        let (x, y) = self.editor.mouse;
        let found = || {
            let (page, put) = self.put_at(x, y)?;
            let (at, k) = self.on_page(page, put, (x, y))?;
            self.ink_at(page, put, at, 5.0 / k)
        };
        self.grip_at((x, y)).is_some() || found().is_some()
    }

    pub fn pick_tool(&mut self, tool: InkTool) {
        self.finish_text();
        let e = &mut self.editor;
        (e.open, e.picked, e.tool) = (None, None, tool);
        if let InkTool::Draw(kind) = tool
            && SHAPES.contains(&kind)
        {
            e.shape = kind;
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
        // The shapes and the pen share their color and width.
        let line = |k: Kind| !matches!(k, Kind::Marker | Kind::Text);
        for other in KINDS.into_iter().filter(|k| line(*k) && line(kind)) {
            let style = &mut e.styles[other as usize];
            style.color = new.color;
            if other != Kind::Step && kind != Kind::Step {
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
        let Some(style) = self.editor.style() else { return self.editor.rubber };
        match dial {
            Dial::Size => style.size,
            Dial::Round => style.round * 100.0,
            Dial::Alpha => style.alpha * 100.0,
        }
    }

    pub fn set_dial(&mut self, dial: Dial, value: f32) {
        let (low, high) = size_range(self.editor.kind());
        let size = value.clamp(low, high);
        if self.editor.kind().is_none() {
            self.editor.rubber = size;
        }
        self.restyle(|s| match dial {
            Dial::Size => s.size = size,
            Dial::Round => s.round = (value / 100.0).clamp(0.0, 1.0),
            Dial::Alpha => s.alpha = (value / 100.0).clamp(0.05, 1.0),
        });
    }

    /// Where a number is on its slider. Small sizes get more room.
    fn dial_part(&self, dial: Dial) -> f32 {
        let (low, high) = size_range(self.editor.kind());
        match dial {
            Dial::Size => ((self.dial(dial) - low) / (high - low)).clamp(0.0, 1.0).sqrt(),
            _ => self.dial(dial) / 100.0,
        }
    }

    pub fn slide_dial(&mut self, dial: Dial, part: f32) {
        if !self.editor.sliding {
            self.editor.sliding = true;
            if self.editor.typing.is_none() && self.editor.picked.is_some() {
                self.editor.save();
            }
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
        if std::mem::take(&mut e.sliding) && e.typing.is_none() && e.picked.is_some() {
            self.ink_changed();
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
        match what {
            Do::Tool(tool) => self.pick_tool(tool),
            Do::Open(pop) => {
                let open = self.editor.open.replace(pop);
                if open == Some(pop) {
                    self.editor.open = None;
                }
                // The button of the shapes also takes the last shape.
                if pop == Pop::Shapes && self.editor.open.is_some() {
                    self.pick_tool(InkTool::Draw(self.editor.shape));
                    self.editor.open = Some(pop);
                }
            }
            Do::Color(color) => {
                self.restyle(|s| s.color = color);
                self.editor.open = None;
            }
            Do::Width(i) => {
                let size = self.editor.kind().map_or(3.0, |k| widths(k)[i.min(3)]);
                self.set_dial(Dial::Size, size);
            }
            Do::Straight(on) => self.restyle(|s| s.straight = on),
            Do::Fill(on) => self.restyle(|s| s.fill = on),
            Do::Bold => self.restyle(|s| s.look.bold = !s.look.bold),
            Do::Italic => self.restyle(|s| s.look.italic = !s.look.italic),
            Do::Under => self.restyle(|s| s.look.under = !s.look.under),
            Do::Strike => self.restyle(|s| s.look.strike = !s.look.strike),
            Do::Align(align) => self.restyle(|s| s.look.align = align),
            Do::Part(on) => self.editor.part = on,
            Do::Remove => self.remove_ink(),
            Do::Undo => self.undo_ink(false),
            Do::Redo => self.undo_ink(true),
            Do::Fit => {
                self.editor.fit_wide = !self.editor.fit_wide;
                self.lens.zoom = 1.0;
                self.lens.center.0 = 0.5;
            }
            Do::Font | Do::Pages | Do::Options => {}
        }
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
        let turn = self.parts.get(&self.editor.inks[i].0).map_or(0, |p| p.1);
        self.editor.save();
        let ink = &mut self.editor.inks[i].1;
        let (x, y) = ink::unturn((x * ink.unit, y * ink.unit), turn);
        ink.shift(x, y);
        self.ink_changed();
    }

    pub fn press_ink(&mut self, x: f32, y: f32, shift: bool) -> Press {
        self.editor.blank = false;
        self.editor.mouse = (x, y);
        // The first press next to a menu closes it.
        if self.editor.open.take().is_some() {
            return Press::Done;
        }
        if !self.edits() || self.running.is_some() {
            self.editor.blank = !self.editor.pages.iter().any(|p| p.1.contains(x, y));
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
                // The inside of the chosen box counts too.
                let inside = |i: &usize| {
                    let (file, ink) = &self.editor.inks[*i];
                    let b = ink.bounds();
                    let here = self.source_of(page, put).is_some_and(|s| s.0 == *file && s.1 == ink.page);
                    here && at.0 >= b[0] && at.0 <= b[2] && at.1 >= b[1] && at.1 <= b[3]
                };
                let Some(i) = self.editor.picked.filter(inside).or(hit) else {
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
                let Some((file, own)) = self.source_of(page, put) else { return Press::Done };
                self.editor.save();
                let mut new = self.new_ink(kind, page, put, at);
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

    /// One point of the user on this page: the sizes are for a page that is as wide as A4.
    fn unit(&self, page: usize, put: usize) -> f32 {
        let Some(d) = self.draft.as_ref() else { return 1.0 };
        let (w, h) = d.sizes.get(page).copied().unwrap_or((595.0, 842.0));
        w.min(h) / 595.0 / d.puts.get(page).and_then(|p| p.get(put)).map_or(1.0, |p| ink::scale_of(p.m) as f32).max(1e-6)
    }

    fn new_ink(&self, kind: Kind, page: usize, put: usize, at: Point) -> Ink {
        let e = &self.editor;
        let file = self.source_of(page, put).map(|s| s.0);
        let turn = file.and_then(|f| self.parts.get(&f)).map_or(0, |p| p.1);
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
            let (w, h) = self.draft.as_ref().and_then(|d| Some(d.puts.get(page)?.get(put)?.size)).unwrap_or((595.0, 842.0));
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
        let Some((file, own)) = self.source_of(page, put) else { return };
        let radius = self.editor.rubber / 2.0 * self.unit(page, put);
        if self.editor.part {
            self.editor.inks.retain_mut(|(f, i)| {
                let here = *f == file && i.page == own;
                !(here && i.erase(from, to, radius) && i.gone())
            });
            return;
        }
        // A quick move must not jump over a thin line.
        let steps = ((to.0 - from.0).hypot(to.1 - from.1) * k / 5.0).ceil().clamp(1.0, 400.0) as i32;
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let at = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            while let Some(i) = self.ink_at(page, put, at, 5.0 / k) {
                self.editor.inks.remove(i);
            }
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
    fn ink_changed(&mut self) {
        if self.editor.past.last() == Some(&self.editor.inks) {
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
        let e = &mut self.editor;
        e.picked = None;
        let (from, to) = if again { (&mut e.next, &mut e.past) } else { (&mut e.past, &mut e.next) };
        if let Some(inks) = from.pop() {
            to.push(std::mem::replace(&mut e.inks, inks));
            self.outdate();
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
    if s.editor.inks.is_empty() {
        return;
    }
    let Some(puts) = s.draft.as_ref().and_then(|d| d.puts.get(page)) else { return };
    c.clip(r);
    for i in 0..puts.len() {
        let (Some((file, own)), Some(m)) = (s.source_of(page, i), s.way(page, i, r)) else { continue };
        for (_, ink) in s.editor.inks.iter().filter(|(f, ink)| *f == file && ink.page == own) {
            for part in ink.parts() {
                c.outline(&part, m, Color::rgb(part.color).alpha(ink.alpha));
            }
        }
    }
    c.unclip();
}

/// Draws the frame of the chosen drawing, the caret and the way of the eraser over the document.
fn marks(c: &mut Canvas, s: &State) {
    let e = &s.editor;
    let accent = c.t.accent.alpha(1.0);
    for &(page, r) in &e.pages {
        let puts = s.draft.as_ref().and_then(|d| d.puts.get(page)).map_or(0, Vec::len);
        for put in 0..puts {
            let (Some(source), Some(m)) = (s.source_of(page, put), s.way(page, put, r)) else { continue };
            let Some((file, ink)) = e.target().map(|i| &e.inks[i]) else { continue };
            if source != (file.clone(), ink.page) {
                continue;
            }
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
    if e.tool == InkTool::Eraser && e.part && s.scroll.area.contains(x, y) && !e.side.contains(x, y)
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
    side_plate(c, hits, area);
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
        c.fill(r, 2.0, WHITE);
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

/// The background of the panels at both sides.
fn side_plate(c: &Canvas, hits: &mut Hits, area: Rect) {
    hits.add(area, Hit::Modal);
    c.fill(area, 0.0, c.t.base.mix(c.t.ink, 0.045).alpha(1.0));
}

/// The edge between a panel and the document. The mouse drags it.
fn edge(c: &Canvas, s: &State, hits: &mut Hits, x: f32, knob: Knob) {
    let hover = hits.add(rect(x - 4.0, TITLE_HEIGHT, 8.0, c.h - TITLE_HEIGHT), Hit::Slide(knob));
    if hover || s.held.is_some_and(|h| h.0 == knob) {
        c.fill(rect(x - 1.0, TITLE_HEIGHT, 2.0, c.h - TITLE_HEIGHT), 0.0, c.t.accent.alpha(1.0));
    } else {
        c.fill(rect(x - 0.5, TITLE_HEIGHT, 1.0, c.h - TITLE_HEIGHT), 0.0, c.t.ink(0.13));
    }
}

/// The height of the bar with the space around it.
pub const BAR: f32 = 64.0;
const HIGH: f32 = 44.0;
/// The size of a button of the bar.
const BUTTON: f32 = 34.0;
const ZOOM: f32 = 116.0;

/// The document with everything around it.
pub fn editor(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    // A press next to a page must reach the document first.
    hits.add(rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT), Hit::Look);
    let wish = |s: &State, num| s.settings.num(num) as f32;
    let high = c.h - TITLE_HEIGHT;
    // In a small window the small pages go first, then the options.
    let options = s.settings.on(Flag::EditorOptions) && c.w >= 640.0;
    let right = if options { wish(s, Num::PanelWidth).min(c.w - 400.0) } else { 0.0 };
    let many = s.draft.as_ref().is_some_and(|d| d.pages > 1);
    let shown = s.settings.on(Flag::EditorPages) && many && c.w - right >= 560.0;
    let left = if shown { wish(s, Num::PagesWidth).min(c.w - right - 420.0) } else { 0.0 };
    s.editor.options = options;
    panel::document(c, s, hits, rect(left, TITLE_HEIGHT, c.w - left - right, high), true);
    c.clip(rect(left, TITLE_HEIGHT, c.w - left - right, high));
    marks(c, s);
    c.unclip();
    if shown {
        thumbnails(c, s, hits, rect(0.0, TITLE_HEIGHT, left, high));
        edge(c, s, hits, left, Knob::Pages);
    }
    if options {
        let area = rect(c.w - right, TITLE_HEIGHT, right, high);
        side_plate(c, hits, area);
        options_panel(c, s, hits, area);
        edge(c, s, hits, area.x, Knob::Edge(true));
    }
    c.fill(rect(0.0, TITLE_HEIGHT - 1.0, c.w, 1.0), 0.0, c.t.ink(0.10));
    bar(c, s, hits, left, c.w - right);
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

/// Less, the zoom in percent and more. Returns nothing, because its width is fixed.
fn zoom(c: &mut Canvas, s: &State, hits: &mut Hits, right: f32, y: f32) {
    let b = |x: f32| rect(x, y + 3.0, 28.0, 28.0);
    icon_button(c, hits, b(right - 28.0), glyph::ADD, 11.0, Hit::LookZoom(1));
    panel::number(c, hits, s, right - 32.0, y + 5.0, &format!("{}%", s.shown_zoom().round()), Knob::Zoom, false);
    icon_button(c, hits, b(right - ZOOM), glyph::LESS, 11.0, Hit::LookZoom(-1));
}

/// The bar for one picture or a video: the place, if there is more than one, and the zoom.
pub fn short_bar(c: &mut Canvas, s: &State, hits: &mut Hits, moves: bool) {
    let zooms = ZOOM + 46.0;
    let w = if moves { (c.w - 24.0).min(620.0) } else { zooms + 16.0 };
    let r = rect(((c.w - w) / 2.0).round(), c.h - HIGH - 10.0, w, HIGH);
    plate(c, hits, r);
    let y = r.y + 5.0;
    if moves {
        panel::place_slider(c, s, hits, r.x + 12.0, y + 2.0, w - zooms - 42.0);
        c.fill(rect(r.x + w - zooms - 19.0, y + 8.0, 1.0, 18.0), 0.0, c.t.ink(0.14));
    }
    let fit = rect(r.x + w - 50.0, y + 3.0, 42.0, 28.0);
    let hover = hits.add(fit, Hit::LookZoom(0));
    if hover {
        c.fill(fit, 8.0, c.t.ink(0.10));
    }
    c.text("Fit", fit, Regular, 12.5, Center, c.t.ink(if s.lens.zoom > 1.0 || hover { TEXT } else { DIM }));
    zoom(c, s, hits, fit.x - 4.0, y);
}

/// The bar for a document, in the middle between `left` and `right`.
fn bar(c: &mut Canvas, s: &mut State, hits: &mut Hits, left: f32, right: f32) {
    let pages = s.draft.as_ref().map_or(0, |d| d.pages);
    let of = format!("/ {pages}");
    let of_w = c.measure(&of, Regular, 12.5);
    let page_w = c.measure(&pages.to_string(), Regular, 12.5).max(12.0) + 18.0 + of_w;
    let line = 13.0;
    let options = s.editor.options;
    let looks = if options { 0.0 } else { BUTTON * 2.0 + line };
    let base = 10.0 + BUTTON * 6.0 + line + looks + BUTTON * 2.0;
    let room = right - left - 16.0;
    // Without room the page goes first, then the zoom. Ctrl and the mouse wheel still work.
    let (with_page, with_zoom) = (line + page_w, line + ZOOM + BUTTON + 2.0);
    let shows_page = base + with_zoom + with_page <= room;
    let shows_zoom = base + with_zoom <= room;
    let w = base + if shows_page { with_page } else { 0.0 } + if shows_zoom { with_zoom } else { 0.0 };
    let r = rect(((left + right - w) / 2.0).round(), c.h - HIGH - 10.0, w, HIGH);
    plate(c, hits, r);
    let (mut x, y) = (r.x + 5.0, r.y + 5.0);
    let split = |c: &Canvas, x: &mut f32| {
        c.fill(rect(*x + 6.0, y + 8.0, 1.0, 18.0), 0.0, c.t.ink(0.14));
        *x += 13.0;
    };
    let slot = |x: &mut f32| {
        *x += BUTTON;
        rect(*x - BUTTON + 1.0, y + 1.0, BUTTON - 2.0, BUTTON - 2.0)
    };
    let tool = s.editor.tool;
    let mut shapes = Rect::default();
    for one in [InkTool::Select, InkTool::Draw(Kind::Pen), InkTool::Draw(Kind::Marker), InkTool::Draw(s.editor.shape), InkTool::Draw(Kind::Text), InkTool::Eraser] {
        let b = slot(&mut x);
        let shape = matches!(one, InkTool::Draw(k) if SHAPES.contains(&k));
        let what = if shape && !options { Do::Open(Pop::Shapes) } else { Do::Tool(one) };
        let ink = press(c, hits, b, tool == one, what);
        tool_icon(c, one, b, ink);
        if shape {
            shapes = b;
            // A small corner tells that there are more shapes.
            let (x, y) = (b.x + b.w - 4.0, b.y + b.h - 4.0);
            c.sketch(x, y, &[(-3.0, 0.0), (0.0, -3.0), (0.0, 0.0)], true, 0.8, ink.alpha(0.7));
        }
    }
    split(c, &mut x);
    let (mut colors, mut style) = (Rect::default(), Rect::default());
    if !options {
        colors = slot(&mut x);
        let look = s.editor.style().map(|l| l.color);
        let open = s.editor.open;
        if let Some(color) = look {
            press(c, hits, colors, false, Do::Open(Pop::Colors));
            if open == Some(Pop::Colors) {
                c.fill(colors, 8.0, c.t.ink(0.14));
            }
            let (x, y) = middle(colors);
            dot(c, x, y, 8.0, color);
        } else {
            let (x, y) = middle(colors);
            c.ring(x, y, 7.5, 1.4, c.t.ink(0.2));
        }
        style = slot(&mut x);
        let can = s.editor.kind().is_some() || tool == InkTool::Eraser;
        let ink = if can { press(c, hits, style, false, Do::Open(Pop::Style)) } else { c.t.ink(0.2) };
        if open == Some(Pop::Style) && can {
            c.fill(style, 8.0, c.t.ink(0.14));
        }
        let (mx, my) = middle(style);
        match s.editor.kind() {
            Some(Kind::Text) => c.text("Aa", style, Medium, 14.0, Center, ink),
            Some(kind) if kind != Kind::Step => {
                let i = widths(kind).iter().rposition(|w| *w <= s.dial(Dial::Size) + 0.01).unwrap_or(0);
                let h = [2.0, 4.0, 7.0, 11.0][i];
                c.fill(rect(mx - 9.0, my - h / 2.0, 18.0, h), h / 2.0 * s.dial(Dial::Round) / 100.0, ink);
            }
            _ => c.icon('\u{E9E9}', style, 15.0, ink),
        }
        split(c, &mut x);
    }
    for (what, icon, can) in [(Do::Undo, glyph::UNDO, !s.editor.past.is_empty()), (Do::Redo, '\u{E7A6}', !s.editor.next.is_empty())] {
        let b = slot(&mut x);
        // A text that has just begun counts as a step too.
        let ink = if can { press(c, hits, b, false, what) } else { c.t.ink(0.2) };
        c.icon(icon, b, 14.0, ink);
    }
    if shows_page {
        split(c, &mut x);
        let end = x + page_w;
        c.text(&of, rect(end - of_w, y, of_w + 4.0, BUTTON), Regular, 12.5, Left, c.t.ink(DIM));
        panel::number(c, hits, s, end - of_w - 5.0, y + 5.0, &(s.scroll.page + 1).to_string(), Knob::Place, false);
        x = end;
    }
    if shows_zoom {
        split(c, &mut x);
        zoom(c, s, hits, x + ZOOM, y);
        x += ZOOM + 2.0;
        let b = slot(&mut x);
        let ink = press(c, hits, b, false, Do::Fit);
        fit_icon(c, b, !s.editor.fit_wide, ink);
    }

    let pop = |w: f32, h: f32, over: Rect| rect((over.x + over.w / 2.0 - w / 2.0).clamp(8.0, c.w - w - 8.0).round(), (r.y - h - 8.0).max(TITLE_HEIGHT), w, h);
    match s.editor.open {
        Some(Pop::Shapes) => {
            let area = pop(190.0, SHAPES.len() as f32 * ROW_HIGH + 12.0, shapes);
            plate(c, hits, area);
            for (i, kind) in SHAPES.into_iter().enumerate() {
                let one = InkTool::Draw(kind);
                let row = rect(area.x + 6.0, area.y + 6.0 + i as f32 * ROW_HIGH, area.w - 12.0, ROW_HIGH);
                let ink = list_row(c, hits, row, kind_name(kind), tool == one, Do::Tool(one));
                tool_icon(c, one, rect(row.x + 4.0, row.y, 28.0, row.h), ink);
                c.text(&one.key().to_string(), rect(row.x + row.w - 48.0, row.y, 18.0, row.h), Regular, 11.5, Center, c.t.ink(FAINT));
            }
        }
        Some(Pop::Colors) if s.editor.kind().is_some() => {
            let area = pop(172.0, NAMED.len() as f32 * ROW_HIGH + 12.0, colors);
            plate(c, hits, area);
            let now = s.editor.style().map_or(0, |l| l.color);
            for (i, (color, name)) in NAMED.into_iter().enumerate() {
                let row = rect(area.x + 6.0, area.y + 6.0 + i as f32 * ROW_HIGH, area.w - 12.0, ROW_HIGH);
                list_row(c, hits, row, name, now == color, Do::Color(color));
                dot(c, row.x + 18.0, row.y + row.h / 2.0, 8.0, color);
            }
        }
        Some(Pop::Style) => {
            let rows = option_rows(s, true);
            if rows.is_empty() {
                return;
            }
            let high = rows.iter().map(Row::height).sum::<f32>() + 16.0;
            let area = pop(236.0, high, style);
            plate(c, hits, area);
            draw_rows(c, s, hits, &rows, rect(area.x + 14.0, area.y + 8.0, area.w - 28.0, high));
        }
        _ => {}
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

const ROW_HIGH: f32 = 32.0;

/// A row of a menu with room for an icon at the left, and a check at the active one.
fn list_row(c: &mut Canvas, hits: &mut Hits, r: Rect, name: &str, on: bool, what: Do) -> Color {
    let hover = hits.add(r, Hit::Do(what));
    if hover {
        c.fill(r, 7.0, c.t.ink(0.09));
    }
    c.text(name, rect(r.x + 38.0, r.y, r.w - 60.0, r.h), Regular, 13.0, Left, c.t.ink(TEXT));
    if on {
        c.icon(glyph::CHECK, rect(r.x + r.w - 28.0, r.y, 24.0, r.h), 12.0, c.t.accent.alpha(1.0));
    }
    c.t.ink(TEXT)
}

/// A color as a round spot. The edge keeps black and white visible on every theme.
fn dot(c: &Canvas, x: f32, y: f32, radius: f32, color: u32) {
    c.circle(x, y, radius + 1.0, c.t.ink(0.4));
    c.circle(x, y, radius, Color::rgb(color));
}

/// A part of the options.
#[derive(Clone, PartialEq, Debug)]
enum Row {
    Shapes,
    Colors,
    /// The four widths with their names.
    Widths,
    Slider(&'static str, Dial),
    /// Two choices next to each other.
    Pair(&'static str, [(&'static str, bool, Do); 2]),
    Font,
    /// Bold, italic, underline and strikethrough, then the sides.
    Letters,
    Remove,
    Note(&'static str),
    Gap,
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Shapes => 48.0,
            Row::Colors => 4.0 * 34.0 + 30.0,
            Row::Widths => 4.0 * ROW_HIGH,
            Row::Slider(..) => 54.0,
            Row::Pair(..) => 62.0,
            Row::Font => 62.0,
            Row::Letters => 44.0,
            Row::Remove => 40.0,
            Row::Note(_) => 74.0,
            Row::Gap => 13.0,
        }
    }
}

/// The options of the chosen drawing or of the tool. The menu of the bar has its own button for the color.
fn option_rows(s: &State, menu: bool) -> Vec<Row> {
    let e = &s.editor;
    let Some(kind) = e.kind() else {
        if e.tool != InkTool::Eraser {
            return if menu { vec![] } else { vec![Row::Note("Click a drawing or a text to change it. Drag it to another place, or pull its corners.")] };
        }
        let pair = Row::Pair("Erases", [("Whole drawing", !e.part, Do::Part(false)), ("Only a part", e.part, Do::Part(true))]);
        return if e.part { vec![pair, Row::Slider("Eraser size", Dial::Size)] } else { vec![pair] };
    };
    let style = &e.styles[kind as usize];
    let cut = e.target().is_some_and(|i| e.inks[i].1.cut.is_some());
    let mut rows = vec![];
    if !menu {
        if matches!(e.tool, InkTool::Draw(k) if SHAPES.contains(&k)) {
            rows.push(Row::Shapes);
        }
        rows.push(Row::Colors);
    }
    // What the eraser cut keeps its outline. Only the color still changes.
    if !cut {
        match kind {
            Kind::Text => rows.extend([Row::Font, Row::Letters, Row::Slider("Text size", Dial::Size)]),
            Kind::Step => rows.push(Row::Slider("Size", Dial::Size)),
            _ if menu => rows.extend([Row::Widths, Row::Gap]),
            _ => rows.push(Row::Slider("Thickness", Dial::Size)),
        }
        if kind.pen() && e.target().is_none() {
            rows.push(Row::Pair("Line", [("By hand", !style.straight, Do::Straight(false)), ("Straight", style.straight, Do::Straight(true))]));
        }
        if matches!(kind, Kind::Box | Kind::Ellipse) {
            rows.push(Row::Pair("Inside", [("Empty", !style.fill, Do::Fill(false)), ("Filled", style.fill, Do::Fill(true))]));
        }
        match kind {
            Kind::Pen | Kind::Marker | Kind::Line | Kind::Arrow => rows.push(Row::Slider("Round ends", Dial::Round)),
            Kind::Box => rows.push(Row::Slider("Round corners", Dial::Round)),
            _ => {}
        }
    }
    rows.push(Row::Slider("Opacity", Dial::Alpha));
    if e.picked.is_some() && !menu {
        rows.push(Row::Remove);
    }
    rows
}

fn draw_rows(c: &mut Canvas, s: &mut State, hits: &mut Hits, rows: &[Row], area: Rect) {
    let (x, w) = (area.x, area.w);
    let mut y = area.y;
    let label = |c: &mut Canvas, text: &str, y: f32| c.text(text, rect(x, y, w, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.08));
    for row in rows {
        match row {
            Row::Shapes => {
                let step = w / SHAPES.len() as f32;
                for (i, kind) in SHAPES.into_iter().enumerate() {
                    let one = InkTool::Draw(kind);
                    let b = rect(x + i as f32 * step + (step - 36.0) / 2.0, y + 4.0, 36.0, 36.0);
                    let ink = press(c, hits, b, s.editor.tool == one, Do::Tool(one));
                    tool_icon(c, one, b, ink);
                }
            }
            Row::Colors => {
                label(c, "Color", y);
                let now = s.editor.style().map_or(0, |l| l.color);
                let step = (w / 5.0).min(44.0);
                for (i, color) in COLORS.into_iter().enumerate() {
                    let b = rect(x + (i % 5) as f32 * step, y + 26.0 + (i / 5) as f32 * 34.0, step.min(34.0), 34.0);
                    let hover = hits.add(b, Hit::Do(Do::Color(color)));
                    let (cx, cy) = (b.x + 14.0, b.y + 17.0);
                    if color == now {
                        c.ring(cx, cy, 13.5, 2.0, c.t.accent.alpha(1.0));
                    } else if hover {
                        c.ring(cx, cy, 13.0, 1.5, c.t.ink(0.35));
                    }
                    dot(c, cx, cy, 9.5, color);
                }
            }
            Row::Widths => {
                let kind = s.editor.kind().unwrap_or_default();
                let round = s.dial(Dial::Round) / 100.0;
                for (i, name) in WIDTHS.into_iter().enumerate() {
                    let r = rect(x - 8.0, y + i as f32 * ROW_HIGH, w + 16.0, ROW_HIGH);
                    let on = (widths(kind)[i] - s.dial(Dial::Size)).abs() < 0.01;
                    let ink = list_row(c, hits, r, name, on, Do::Width(i));
                    let h = [2.0, 4.0, 8.0, 13.0][i];
                    c.fill(rect(r.x + 8.0, r.y + (r.h - h) / 2.0, 20.0, h), h / 2.0 * round, ink);
                }
            }
            Row::Slider(name, dial) => {
                label(c, name, y);
                let value = s.dial(*dial);
                let text = if *dial == Dial::Size { format!("{} pt", (value * 10.0).round() / 10.0) } else { format!("{}%", value.round()) };
                panel::number(c, hits, s, x + w, y, &text, Knob::Dial(*dial), false);
                panel::slider(c, hits, s, rect(x + 7.0, y + 34.0, w - 14.0, 4.0), &[s.dial_part(*dial)], 0, Knob::Dial(*dial));
            }
            Row::Pair(name, items) => {
                label(c, name, y);
                let half = w / 2.0;
                c.fill(rect(x, y + 24.0, w, 30.0), 8.0, c.t.ink(0.06));
                for (i, (text, on, what)) in items.iter().enumerate() {
                    let b = rect(x + i as f32 * half, y + 24.0, half, 30.0);
                    let hover = hits.add(b, Hit::Do(*what));
                    if *on {
                        c.fill(b, 8.0, c.t.accent.alpha(0.42));
                    }
                    c.text(text, b, Regular, 12.5, Center, c.t.ink(if *on || hover { TEXT } else { DIM }));
                }
            }
            Row::Font => {
                label(c, "Font", y);
                let b = rect(x, y + 24.0, w, 30.0);
                let hover = hits.add(b, Hit::Do(Do::Font));
                c.fill(b, 8.0, c.t.ink(if hover { 0.12 } else { 0.06 }));
                let name = Some(s.text_font()).filter(|f| !f.is_empty()).unwrap_or("Segoe UI").to_string();
                c.sample(&name, &name, rect(b.x + 10.0, b.y, b.w - 38.0, b.h), 13.0, c.t.ink(TEXT));
                c.icon(glyph::CHEVRON, rect(b.x + b.w - 28.0, b.y, 24.0, b.h), 10.0, c.t.ink(DIM));
                s.font_anchor = b;
            }
            Row::Letters => {
                let look = s.editor.styles[Kind::Text as usize].look.clone();
                let step = ((w - 8.0) / 7.0).min(34.0);
                let icons = [('\u{E8DD}', look.bold, Do::Bold), ('\u{E8DB}', look.italic, Do::Italic), ('\u{E8DC}', look.under, Do::Under), ('\u{EDE0}', look.strike, Do::Strike)];
                for (i, (icon, on, what)) in icons.into_iter().enumerate() {
                    let b = rect(x + i as f32 * step, y + 5.0, step - 2.0, 30.0);
                    let ink = press(c, hits, b, on, what);
                    c.icon(icon, b, 14.0, ink);
                }
                for i in 0..3u8 {
                    let b = rect(x + w - (3 - i) as f32 * step, y + 5.0, step - 2.0, 30.0);
                    let ink = press(c, hits, b, look.align == i, Do::Align(i));
                    let icon = ['\u{E8E4}', '\u{E8E3}', '\u{E8E2}'][i as usize];
                    c.icon(icon, b, 14.0, ink);
                }
            }
            Row::Remove => {
                let b = rect(x, y + 6.0, w, 30.0);
                let hover = hits.add(b, Hit::Do(Do::Remove));
                c.fill(b, 8.0, c.t.ink(if hover { 0.12 } else { 0.06 }));
                c.text("Delete", b, Regular, 12.5, Center, if hover { c.t.status(WARM) } else { c.t.ink(TEXT) });
            }
            Row::Note(text) => c.paragraph(text, rect(x, y + 4.0, w, 70.0), 12.5, c.t.ink(DIM)),
            Row::Gap => c.fill(rect(x - 8.0, y + 6.0, w + 16.0, 1.0), 0.0, c.t.ink(0.10)),
        }
        y += row.height();
    }
}

/// The options at the right side of the document.
fn options_panel(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let e = &s.editor;
    let name = match (e.target(), e.tool) {
        (Some(i), _) => kind_name(e.inks[i].1.kind),
        (None, InkTool::Draw(k)) if SHAPES.contains(&k) => "Shapes",
        (None, tool) => tool.name(),
    };
    let (x, w) = (area.x + 18.0, area.w - 36.0);
    c.clip(area);
    c.text(name, rect(x, area.y + 12.0, w, 26.0), Medium, 14.0, Left, c.t.ink(TEXT));
    let rows = option_rows(s, false);
    draw_rows(c, s, hits, &rows, rect(x, area.y + 46.0, w, area.h));
    c.unclip();
}

pub fn tip(s: &State, what: Do) -> Option<String> {
    let text = match what {
        Do::Tool(tool) => return Some(format!("{}  ({})", tool.name(), tool.key())),
        Do::Open(Pop::Shapes) => "Shapes",
        Do::Open(Pop::Colors) => "Color",
        Do::Open(Pop::Style) if s.editor.kind() == Some(Kind::Text) => "Font and size",
        Do::Open(Pop::Style) => "Thickness and more",
        Do::Bold => "Bold  (Ctrl+B)",
        Do::Italic => "Italic  (Ctrl+I)",
        Do::Under => "Underline  (Ctrl+U)",
        Do::Strike => "Strikethrough",
        Do::Align(0) => "Left",
        Do::Align(1) => "Center",
        Do::Align(_) => "Right",
        Do::Remove => "Delete  (Delete)",
        Do::Undo => "Undo  (Ctrl+Z)",
        Do::Redo => "Redo  (Ctrl+Y)",
        Do::Fit if s.editor.fit_wide => "Fit to the page",
        Do::Fit => "Fit to the width",
        Do::Pages if s.settings.on(Flag::EditorPages) => "Hide the pages",
        Do::Pages => "Show the pages",
        Do::Options if s.settings.on(Flag::EditorOptions) => "Put the options in the bar",
        Do::Options => "Open the options in a side panel",
        _ => return None,
    };
    Some(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::pages::Put;
    use crate::settings::Settings;
    use crate::ui::state::Draft;

    /// Two files on two pages of 100 by 200 points. On the screen they are twice as large.
    fn open() -> State {
        let mut s = State::new(Settings::default());
        s.tool = crate::settings::Tool::Merge;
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
        // A corner changes the size.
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
