//! The large preview of a merged PDF: the small pages at the side, the bar with the tools, and what the user
//! draws and writes on the pages.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::panel;
use super::state::{Hit, Knob, State};
use super::view::*;
use crate::engine::ink::{self, Ink, Kind, Matrix, Point};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum InkTool {
    /// Moves the document, or a text.
    #[default]
    Hand,
    Draw(Kind),
    Eraser,
}

pub const TOOLS: [InkTool; 6] =
    [InkTool::Hand, InkTool::Draw(Kind::Pen), InkTool::Draw(Kind::Marker), InkTool::Draw(Kind::Text), InkTool::Draw(Kind::Box), InkTool::Eraser];

impl InkTool {
    /// The name, the icon and the key.
    pub fn about(self) -> (&'static str, char, char) {
        match self {
            InkTool::Hand => ("Move", '\u{E7C2}', 'V'),
            InkTool::Draw(Kind::Pen) => ("Pen", '\u{E70F}', 'P'),
            InkTool::Draw(Kind::Marker) => ("Highlighter", '\u{E7E6}', 'H'),
            InkTool::Draw(Kind::Text) => ("Text", '\u{E8D2}', 'T'),
            InkTool::Draw(Kind::Box) => ("Box", '\u{E739}', 'B'),
            InkTool::Eraser => ("Eraser", '\u{E75C}', 'E'),
        }
    }
}

const COLORS: [u32; 7] = [0x1A1A1A, 0xE5484D, 0xF76B15, 0xFFD60A, 0x30A46C, 0x0090FF, 0xFFFFFF];

/// Three sizes in points on a page that is as wide as A4.
fn sizes(kind: Kind) -> [f32; 3] {
    match kind {
        Kind::Pen | Kind::Box => [1.5, 3.0, 6.0],
        Kind::Marker => [8.0, 14.0, 24.0],
        Kind::Text => [12.0, 18.0, 32.0],
    }
}

/// What the mouse does while its button is down.
#[derive(Clone, Copy, PartialEq)]
enum Work {
    Draw,
    /// Moves this drawing. The point is the last place of the mouse.
    Move(usize, Point),
    Erase,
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
    /// The last tool that has a color.
    last: Kind,
    colors: [u32; 4],
    sizes: [usize; 4],
    /// The colors and the sizes are open.
    pub menu: bool,
    pub inks: Inks,
    past: Vec<Inks>,
    next: Vec<Inks>,
    /// The text that takes the letters from the keyboard.
    pub typing: Option<usize>,
    held: Option<Held>,
    /// The pages on screen, from the last paint.
    pub pages: Vec<(usize, Rect)>,
    /// The small pages: their place, how far they are scrolled, and how far they can go.
    pub side: Rect,
    pub side_at: f32,
    pub side_room: f32,
    side_page: usize,
}

impl Default for Editor {
    fn default() -> Self {
        Editor {
            tool: InkTool::Hand,
            last: Kind::Pen,
            colors: [0xE5484D, 0xFFD60A, 0x1A1A1A, 0xE5484D],
            sizes: [1; 4],
            menu: false,
            inks: vec![],
            past: vec![],
            next: vec![],
            typing: None,
            held: None,
            pages: vec![],
            side: Rect::default(),
            side_at: 0.0,
            side_room: 0.0,
            side_page: usize::MAX,
        }
    }
}

impl Editor {
    fn save(&mut self) {
        self.past.push(self.inks.clone());
        self.next.clear();
        if self.past.len() > 100 {
            self.past.remove(0);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn forget(&mut self) {
        (self.past, self.next, self.typing, self.held) = (vec![], vec![], None, None);
    }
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
    fn on_page(&self, page: usize, put: usize, (x, y): Point) -> Option<(Point, f32)> {
        let m = self.way(page, put, self.page_area(page)?)?;
        Some((ink::moved(ink::inverse(m), (x, y)), ink::scale_of(m).max(1e-6) as f32))
    }

    /// The file and its page.
    fn source_of(&self, page: usize, put: usize) -> Option<(PathBuf, usize)> {
        let d = self.draft.as_ref()?;
        let p = d.puts.get(page)?.get(put)?;
        Some((d.order.get(p.file)?.clone(), p.page))
    }

    /// The upper one of the drawings at this place.
    fn ink_at(&self, page: usize, put: usize, at: Point, k: f32, kind: Option<Kind>) -> Option<usize> {
        let (file, own) = self.source_of(page, put)?;
        self.editor.inks.iter().rposition(|(f, i)| *f == file && i.page == own && kind.is_none_or(|k| k == i.kind) && i.touches(at, 6.0 / k))
    }

    pub fn pick_tool(&mut self, tool: InkTool) {
        self.finish_text();
        self.editor.menu = false;
        self.editor.tool = tool;
        if let InkTool::Draw(kind) = tool {
            self.editor.last = kind;
        }
    }

    pub fn set_ink_color(&mut self, color: u32) {
        let e = &mut self.editor;
        e.colors[e.last as usize] = color;
        if let Some((_, ink)) = e.typing.and_then(|i| e.inks.get_mut(i)) {
            ink.color = color;
        }
    }

    pub fn set_ink_size(&mut self, size: usize) {
        let e = &mut self.editor;
        let all = sizes(e.last);
        let k = all[size.min(2)] / all[e.sizes[e.last as usize]];
        e.sizes[e.last as usize] = size.min(2);
        if let Some((_, ink)) = e.typing.and_then(|i| e.inks.get_mut(i)) {
            ink.size *= k;
        }
    }

    pub fn press_ink(&mut self, x: f32, y: f32) -> Press {
        self.editor.menu = false;
        let typing = self.editor.typing.is_some();
        self.finish_text();
        if !self.edits() || self.running.is_some() {
            return Press::Pan;
        }
        let tool = self.editor.tool;
        // The first press next to a text only ends it.
        if typing && tool == InkTool::Draw(Kind::Text) {
            return Press::Done;
        }
        let spot = self.put_at(x, y).and_then(|(page, put)| Some((page, put, self.on_page(page, put, (x, y))?)));
        let Some((page, put, (at, k))) = spot else {
            return if tool == InkTool::Hand { Press::Pan } else { Press::Done };
        };
        let text = self.ink_at(page, put, at, k, Some(Kind::Text));
        let work = match tool {
            InkTool::Hand => {
                let Some(i) = text else { return Press::Pan };
                self.editor.save();
                Work::Move(i, at)
            }
            InkTool::Eraser => {
                self.editor.save();
                Work::Erase
            }
            InkTool::Draw(kind) => {
                self.editor.save();
                if let (Kind::Text, Some(i)) = (kind, text) {
                    self.editor.typing = Some(i);
                    return Press::Done;
                }
                let Some((file, own)) = self.source_of(page, put) else { return Press::Done };
                let d = self.draft.as_ref();
                let (w, h) = d.and_then(|d| d.sizes.get(page)).copied().unwrap_or((595.0, 842.0));
                let grown = d.map_or(1.0, |d| ink::scale_of(d.puts[page][put].m) as f32).max(1e-6);
                let e = &mut self.editor;
                let size = sizes(kind)[e.sizes[kind as usize]] * w.min(h) / 595.0 / grown;
                let turn = self.parts.get(&file).map_or(0, |p| p.1);
                let mut new = Ink { page: own, kind, color: e.colors[kind as usize], size, points: vec![at], text: String::new(), letters: Default::default(), turn };
                if kind == Kind::Text {
                    // The letters stand at the height of the mouse.
                    let up = ink::unturn((0.0, -0.66 * size), turn);
                    new.points[0] = (at.0 + up.0, at.1 + up.1);
                    new.letters = ink::letters("");
                }
                e.inks.push((file, new));
                if kind == Kind::Text {
                    e.typing = Some(e.inks.len() - 1);
                    return Press::Done;
                }
                Work::Draw
            }
        };
        self.editor.held = Some(Held { page, put, work });
        self.drag_ink(x, y);
        Press::Held
    }

    pub fn drag_ink(&mut self, x: f32, y: f32) {
        let Some(held) = self.editor.held else { return };
        let Some((at, k)) = self.on_page(held.page, held.put, (x, y)) else { return };
        match held.work {
            Work::Draw => {
                let Some((_, ink)) = self.editor.inks.last_mut() else { return };
                let last = ink.points[ink.points.len() - 1];
                if ink.kind == Kind::Box {
                    ink.points.truncate(1);
                    ink.points.push(at);
                } else if (at.0 - last.0).hypot(at.1 - last.1) * k >= 1.5 {
                    ink.points.push(at);
                }
            }
            Work::Move(i, from) => {
                if let Some((_, ink)) = self.editor.inks.get_mut(i) {
                    ink.points[0] = (ink.points[0].0 + at.0 - from.0, ink.points[0].1 + at.1 - from.1);
                }
                self.editor.held = Some(Held { work: Work::Move(i, at), ..held });
            }
            Work::Erase => {
                // The eraser goes on to other pages.
                let Some((page, put)) = self.put_at(x, y) else { return };
                let Some((at, k)) = self.on_page(page, put, (x, y)) else { return };
                while let Some(i) = self.ink_at(page, put, at, k, None) {
                    self.editor.inks.remove(i);
                }
            }
        }
    }

    pub fn drop_ink(&mut self) {
        let Some(held) = self.editor.held.take() else { return };
        let small = |i: &Ink| i.kind == Kind::Box && i.touches(i.points[0], 0.0) && {
            let (a, b) = (i.points[0], i.points[i.points.len() - 1]);
            (a.0 - b.0).abs().max((a.1 - b.1).abs()) < i.size
        };
        if held.work == Work::Draw && self.editor.inks.last().is_some_and(|i| small(&i.1)) {
            self.editor.inks.pop();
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

    pub fn finish_text(&mut self) {
        let Some(i) = self.editor.typing.take() else { return };
        if self.editor.inks.get(i).is_some_and(|(_, t)| t.text.trim().is_empty()) {
            self.editor.inks.remove(i);
        }
        self.ink_changed();
    }

    pub fn type_text(&mut self, change: impl FnOnce(&mut String)) {
        if let Some((_, ink)) = self.editor.typing.and_then(|i| self.editor.inks.get_mut(i)) {
            change(&mut ink.text);
            ink.letters = ink::letters(&ink.text);
        }
    }

    pub fn undo_ink(&mut self, again: bool) {
        self.finish_text();
        if self.running.is_some() || self.editor.held.is_some() {
            return;
        }
        let e = &mut self.editor;
        let (from, to) = if again { (&mut e.next, &mut e.past) } else { (&mut e.past, &mut e.next) };
        if let Some(inks) = from.pop() {
            to.push(std::mem::replace(&mut e.inks, inks));
            self.outdate();
        }
    }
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
        for (n, (f, ink)) in s.editor.inks.iter().enumerate() {
            if *f != file || ink.page != own {
                continue;
            }
            let k = ink::scale_of(m) as f32;
            let width = (!ink.filled()).then_some(ink.size * k);
            c.outline(&ink.segs(), m, width, Color::rgb(ink.color).alpha(ink.alpha()));
            if s.large && s.editor.typing == Some(n) {
                let at = |x: f32, y: f32| ink::moved(m, ink.in_text((x, y)));
                let (w, h) = ink.letters.size;
                let (a, b) = (at(-0.15, -0.05), at(w.max(0.3) + 0.15, h + 0.05));
                let box_ = rect(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
                c.dashes(box_, 3.0, c.t.accent.alpha(1.0));
                if s.caret {
                    let (x, y) = ink.letters.caret;
                    c.lines(&[at(x + 0.03, y + 0.2), at(x + 0.03, y + 1.15)], 1.4, Color::rgb(ink.color));
                }
            }
        }
    }
    c.unclip();
}

/// The width of the small pages at the side.
pub const SIDE: f32 = 128.0;

/// Draws all pages small, one below the other. A click goes to a page.
pub fn thumbnails(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let Some(d) = s.draft.as_ref() else { return };
    let sizes = d.sizes.clone();
    const LABEL: f32 = 24.0;
    let mut y = 6.0;
    let mut places = vec![];
    for (w, h) in &sizes {
        let k = (88.0 / w.max(1.0)).min(116.0 / h.max(1.0));
        places.push((y, w * k, h * k));
        y += h * k + LABEL + 6.0;
    }
    let now = s.scroll.page.min(sizes.len() - 1);
    let e = &mut s.editor;
    e.side = area;
    e.side_room = (y - area.h).max(0.0);
    if e.side_page != now {
        e.side_page = now;
        let (top, _, h) = places[now];
        e.side_at = e.side_at.clamp((top + h + LABEL + 6.0 - area.h).max(0.0), (top - 6.0).max(0.0));
    }
    e.side_at = e.side_at.clamp(0.0, e.side_room);
    let at = e.side_at;
    hits.add(area, Hit::Modal);
    c.fill(area, 0.0, c.t.ink(0.035));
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
        let hover = hits.add(rect(area.x, r.y - 3.0, area.w, h + LABEL + 6.0), Hit::Thumb(i));
        c.fill(r, 2.0, WHITE);
        if let Some(leaf) = s.leaves.get(&(i as u32)) {
            c.rounded_picture(&leaf.small, r, 2.0, 0);
        }
        inks(c, s, i, r);
        c.stroke(r, 2.0, c.t.ink(0.14));
        if i == now {
            c.stroke(rect(r.x - 3.0, r.y - 3.0, w + 6.0, h + 6.0), 5.0, c.t.accent);
            c.stroke(rect(r.x - 2.0, r.y - 2.0, w + 4.0, h + 4.0), 4.0, c.t.accent);
        }
        let ink = c.t.ink(if i == now || hover { TEXT } else { FAINT });
        c.text(&(i + 1).to_string(), rect(area.x, r.y + h + 3.0, area.w, 18.0), Regular, 11.0, Center, ink);
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area.inset(0.0, 4.0), y, at);
}

/// The height of the bar with the space around it.
pub const BAR: f32 = 56.0;
const HIGH: f32 = 40.0;
const ZOOM: f32 = 156.0;

fn plate(c: &Canvas, hits: &mut Hits, r: Rect) {
    hits.add(r, Hit::Modal);
    c.fill(r, 10.0, c.t.base.mix(c.t.ink, 0.09).alpha(1.0));
    c.stroke(r, 10.0, c.t.ink(0.12));
}

/// Less, the zoom in percent, more, and "Fit".
fn zoom(c: &mut Canvas, s: &State, hits: &mut Hits, right: f32, y: f32) {
    let zoom = s.lens.zoom;
    let fit = rect(right - 40.0, y, 40.0, 28.0);
    let hover = hits.add(fit, Hit::LookZoom(0));
    if hover {
        c.fill(fit, small_radius(c), c.t.ink(0.10));
    }
    c.text("Fit", fit, Regular, 12.5, Center, c.t.ink(if zoom > 1.0 || hover { TEXT } else { DIM }));
    let plus = fit.x - 30.0;
    icon_button(c, hits, rect(plus, y, 28.0, 28.0), glyph::ADD, 11.0, Hit::LookZoom(1));
    panel::number(c, hits, s, plus - 2.0, y + 2.0, &format!("{}%", (zoom * 100.0).round()), Knob::Zoom, false);
    icon_button(c, hits, rect(right - ZOOM, y, 28.0, 28.0), glyph::LESS, 11.0, Hit::LookZoom(-1));
}

/// The bar for one picture or a video: the place, if there is more than one, and the zoom.
pub fn short_bar(c: &mut Canvas, s: &State, hits: &mut Hits, moves: bool) {
    let w = if moves { (c.w - 24.0).min(600.0) } else { ZOOM + 16.0 };
    let r = rect(((c.w - w) / 2.0).round(), c.h - HIGH - 8.0, w, HIGH);
    plate(c, hits, r);
    let y = r.y + 6.0;
    if moves {
        panel::place_slider(c, s, hits, r.x + 12.0, y - 1.0, w - ZOOM - 42.0);
        c.fill(rect(r.x + w - ZOOM - 19.0, y + 5.0, 1.0, 18.0), 0.0, c.t.ink(0.14));
    }
    zoom(c, s, hits, r.x + w - 8.0, y);
}

/// The bar for a document: the tools, the color, undo, the page and the zoom.
pub fn bar(c: &mut Canvas, s: &State, hits: &mut Hits) {
    let pages = s.draft.as_ref().map_or(0, |d| d.pages);
    let of = format!("of {pages}");
    let of_w = c.measure(&of, Regular, 12.5);
    let now = (s.scroll.page + 1).to_string();
    let page_w = c.measure(&pages.to_string(), Regular, 12.5) + 14.0 + 6.0 + of_w;
    let line = 13.0;
    let w = 8.0 + TOOLS.len() as f32 * 32.0 + line + 32.0 + 32.0 + line + page_w + line + ZOOM + 8.0;
    let r = rect(((c.w - w) / 2.0).round(), c.h - HIGH - 8.0, w, HIGH);
    plate(c, hits, r);
    let (mut x, y) = (r.x + 8.0, r.y + 6.0);
    let e = &s.editor;
    let split = |c: &Canvas, x: f32| c.fill(rect(x + 6.0, y + 5.0, 1.0, 18.0), 0.0, c.t.ink(0.14));
    for tool in TOOLS {
        let b = rect(x + 1.0, y, 30.0, 28.0);
        let hover = hits.add(b, Hit::Ink(tool));
        let on = e.tool == tool;
        if on || hover {
            c.fill(b, small_radius(c), if on { c.t.accent.alpha(0.3) } else { c.t.ink(0.10) });
        }
        c.icon(tool.about().1, b, 14.0, c.t.ink(if on || hover { TEXT } else { DIM }));
        x += 32.0;
    }
    split(c, x);
    x += line;
    let color = rect(x + 1.0, y, 30.0, 28.0);
    let hover = hits.add(color, Hit::InkMenu);
    if hover || e.menu {
        c.fill(color, small_radius(c), c.t.ink(0.10));
    }
    dot(c, x + 16.0, y + 14.0, 7.0, e.colors[e.last as usize]);
    x += 32.0;
    let undo = rect(x + 1.0, y, 30.0, 28.0);
    if e.can_undo() {
        icon_button(c, hits, undo, glyph::UNDO, 13.0, Hit::InkUndo);
    } else {
        c.icon(glyph::UNDO, undo, 13.0, c.t.ink(0.22));
    }
    x += 32.0;
    split(c, x);
    x += line;
    let end = x + page_w;
    c.text(&of, rect(end - of_w, y, of_w + 4.0, 28.0), Regular, 12.5, Left, c.t.ink(DIM));
    panel::number(c, hits, s, end - of_w - 6.0, y + 2.0, &now, Knob::Place, false);
    split(c, end);
    zoom(c, s, hits, r.x + w - 8.0, y);

    if e.menu {
        let w = 12.0 + COLORS.len() as f32 * 26.0 + line + 3.0 * 28.0;
        let r = rect((color.x + 15.0 - w / 2.0).clamp(8.0, c.w - w - 8.0).round(), r.y - HIGH - 6.0, w, HIGH);
        plate(c, hits, r);
        let (mut x, y) = (r.x + 6.0, r.y + 20.0);
        for value in COLORS {
            let hover = hits.add(rect(x, r.y + 6.0, 26.0, 28.0), Hit::InkColor(value));
            let on = e.colors[e.last as usize] == value;
            if on || hover {
                c.circle(x + 13.0, y, 11.0, if on { c.t.accent.alpha(1.0) } else { c.t.ink(0.2) });
                c.circle(x + 13.0, y, 9.0, c.t.base.mix(c.t.ink, 0.09).alpha(1.0));
            }
            dot(c, x + 13.0, y, 7.0, value);
            x += 26.0;
        }
        c.fill(rect(x + 6.0, y - 9.0, 1.0, 18.0), 0.0, c.t.ink(0.14));
        x += line;
        for i in 0..3 {
            let b = rect(x, r.y + 6.0, 28.0, 28.0);
            let hover = hits.add(b, Hit::InkSize(i));
            let on = e.sizes[e.last as usize] == i;
            if on || hover {
                c.fill(b, small_radius(c), if on { c.t.accent.alpha(0.3) } else { c.t.ink(0.10) });
            }
            let ink = c.t.ink(if on || hover { TEXT } else { DIM });
            if e.last == Kind::Text {
                c.text("A", b, Medium, [10.5, 14.0, 18.0][i], Center, ink);
            } else {
                c.circle(x + 14.0, y, [2.0, 3.5, 5.5][i], ink);
            }
            x += 28.0;
        }
    }
}

/// A color as a round spot. The edge keeps black and white visible on every theme.
fn dot(c: &Canvas, x: f32, y: f32, radius: f32, color: u32) {
    c.circle(x, y, radius + 1.0, c.t.ink(0.4));
    c.circle(x, y, radius, Color::rgb(color));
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
        assert_eq!(s.press_ink(from.0, from.1), Press::Held);
        s.drag_ink(to.0, to.1);
        s.drop_ink();
    }

    #[test]
    fn a_line_belongs_to_the_page_under_it() {
        let mut s = open();
        assert!(s.edits());
        assert_eq!(s.press_ink(30.0, 30.0), Press::Pan);
        s.pick_tool(InkTool::Draw(Kind::Pen));
        stroke(&mut s, (30.0, 440.0), (50.0, 480.0));
        let (file, ink) = &s.editor.inks[0];
        assert_eq!((file.to_str().unwrap(), ink.page, &ink.points[..]), ("b.pdf", 0, &[(10.0, 10.0), (20.0, 30.0)][..]));
        // Outside of the pages nothing starts.
        assert_eq!(s.press_ink(350.0, 30.0), Press::Done);
        s.undo_ink(false);
        assert!(s.editor.inks.is_empty() && !s.editor.can_undo());
        s.undo_ink(true);
        assert_eq!(s.editor.inks.len(), 1);
        s.pick_tool(InkTool::Eraser);
        stroke(&mut s, (100.0, 700.0), (120.0, 700.0));
        assert_eq!((s.editor.inks.len(), s.editor.past.len()), (1, 1));
        stroke(&mut s, (40.0, 700.0), (40.0, 460.0));
        assert!(s.editor.inks.is_empty());
        s.undo_ink(false);
        assert_eq!(s.editor.inks.len(), 1);
    }

    #[test]
    fn texts_can_change_and_move() {
        let mut s = open();
        s.pick_tool(InkTool::Draw(Kind::Text));
        assert_eq!(s.press_ink(50.0, 50.0), Press::Done);
        // A text without letters leaves nothing.
        s.finish_text();
        assert!(s.editor.inks.is_empty() && !s.editor.can_undo());
        s.press_ink(50.0, 50.0);
        s.type_text(|t| t.push_str("Hi"));
        // The next press ends the text and starts no other one.
        assert_eq!(s.press_ink(150.0, 300.0), Press::Done);
        assert_eq!((s.editor.inks.len(), s.editor.typing), (1, None));
        s.press_ink(52.0, 50.0);
        assert_eq!(s.editor.typing, Some(0));
        s.type_text(|t| t.push('!'));
        s.pick_tool(InkTool::Hand);
        let before = s.editor.inks[0].1.points[0];
        stroke(&mut s, (52.0, 50.0), (72.0, 90.0));
        let (ink, after) = (&s.editor.inks[0].1, s.editor.inks[0].1.points[0]);
        assert_eq!(ink.text, "Hi!");
        assert!((after.0 - before.0 - 10.0).abs() < 0.01 && (after.1 - before.1 - 20.0).abs() < 0.01);
    }
}
