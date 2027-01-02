//! Draws the window and the menus. Each function also records which areas can be clicked.

use super::editor::Do;
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::state::{Choice, Confirm, Expected, FOLDER_ACTIONS, Hit, Knob, METHODS, Menu, MenuKind, Phase, Setup, State, Status, Task, ago, file_size, folder_name, less, quality_place, QUALITY_STEPS};
use super::{gallery, panel};
use crate::engine::engines;
use crate::engine::options::{self, goal_text, place_of};
use crate::engine::parts::Part;
use crate::engine::setup::app_dir;
use crate::formats::{Cat, Fmt, Quality, detect, quality};
use crate::keys::{ACTIONS, Action};
use crate::settings::{Flag, Num, Paint, Tool};

/// Glyphs from the icon font that ships with Windows.
pub mod glyph {
    pub const CLOSE: char = '\u{E8BB}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const SETTINGS: char = '\u{E713}';
    pub const CHEVRON: char = '\u{E70D}';
    pub const ADD: char = '\u{E710}';
    pub const CONVERT: char = '\u{E8AB}';
    pub const COMPRESS: char = '\u{E73F}';
    pub const MERGE: char = '\u{E71B}';
    pub const COMPARE: char = '\u{E89A}';
    pub const STOP: char = '\u{E71A}';
    pub const SEARCH: char = '\u{E721}';
    pub const CHECK: char = '\u{E73E}';
    pub const STAR: char = '\u{E734}';
    pub const STAR_FULL: char = '\u{E735}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const REMOVE: char = '\u{E711}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const INFO: char = '\u{E946}';
    pub const UNDO: char = '\u{E7A7}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const WARNING: char = '\u{E7BA}';
    pub const EXPAND: char = '\u{E740}';
    pub const TURN: char = '\u{E7AD}';
    pub const LEFT: char = '\u{E76B}';
    pub const RIGHT: char = '\u{E76C}';
    pub const LESS: char = '\u{E738}';
    pub const PLAY: char = '\u{E768}';
    pub const VOLUME: char = '\u{E767}';
    pub const MUTE: char = '\u{E74F}';
}

pub fn category_icon(cat: Cat) -> char {
    match cat {
        Cat::Image => '\u{E8B9}',
        Cat::Video => '\u{E714}',
        Cat::Audio => '\u{E8D6}',
        Cat::Document => '\u{E8A5}',
        Cat::Data => '\u{E80A}',
        Cat::Archive => '\u{E7B8}',
    }
}

/// How strong text is.
pub const TEXT: f32 = 0.93;
pub const DIM: f32 = 0.62;
pub const FAINT: f32 = 0.42;

pub const WARM: Color = Color(0.95, 0.52, 0.40, 1.0);
const GOLD: Color = Color(0.98, 0.65, 0.15, 1.0);
pub const GREEN: Color = Color(0.45, 0.83, 0.62, 1.0);
pub const BLACK: Color = Color(0.0, 0.0, 0.0, 1.0);
pub const WHITE: Color = Color(1.0, 1.0, 1.0, 1.0);

pub const TITLE_HEIGHT: f32 = 44.0;
pub const MENU_SIZE: (f32, f32) = (600.0, 424.0);
pub const FONT_MENU_SIZE: (f32, f32) = (300.0, 380.0);
pub const FOLDER_MENU_SIZE: (f32, f32) = (176.0, 4.0 * FOLDER_ROW + 12.0);
const FOLDER_ROW: f32 = 32.0;
pub const ROW: f32 = 38.0;
/// The sentence needs this much space between the two sides.
const CENTER: f32 = 370.0;
/// The smallest width of the left sidebar and of the details.
const SIDE_MIN: f32 = 180.0;
const PANEL_MIN: f32 = 248.0;
/// The width that has room for both sides.
pub const BOTH: f32 = SIDE_MIN + PANEL_MIN + CENTER;
const RAIL: f32 = 50.0;
const LIST: f32 = 340.0;
const FOOTER: f32 = 50.0;
const HEADER: f32 = 50.0;

/// The part of a menu that shows the rows.
pub fn list_area(kind: MenuKind) -> Rect {
    if kind == MenuKind::Folder {
        // As high as its rows, so it never scrolls.
        rect(0.0, 0.0, FOLDER_MENU_SIZE.0, FOLDER_ACTIONS.len() as f32 * ROW)
    } else if kind == MenuKind::Track {
        // The menu is as high as its rows.
        rect(0.0, 0.0, 216.0, 20.0 * ROW)
    } else if kind == MenuKind::Preset {
        super::presets::list(super::presets::ROWS)
    } else if kind == MenuKind::Font {
        rect(0.0, HEADER + 6.0, FONT_MENU_SIZE.0, FONT_MENU_SIZE.1 - HEADER - 12.0)
    } else {
        rect(RAIL, HEADER + 6.0, LIST, MENU_SIZE.1 - HEADER - FOOTER - 12.0)
    }
}

pub struct Hits {
    pub areas: Vec<(Rect, Hit)>,
    pub hover: Hit,
    /// Areas outside this range of y cannot be clicked.
    pub range: Option<(f32, f32)>,
}

impl Hits {
    pub fn new(hover: Hit) -> Self {
        Hits { areas: vec![], hover, range: None }
    }

    /// Registers an area and returns whether the mouse is over it.
    pub fn add(&mut self, mut r: Rect, hit: Hit) -> bool {
        if let Some((top, bottom)) = self.range {
            let end = (r.y + r.h).min(bottom);
            r.y = r.y.max(top);
            r.h = end - r.y;
            if r.h <= 0.0 {
                return false;
            }
        }
        self.areas.push((r, hit));
        self.hover == hit
    }
}

fn background(c: &Canvas, s: &State, area: Rect) {
    let base = c.t.base;
    let set = &s.settings;
    c.clip(area);
    let all = rect(0.0, 0.0, c.w, c.h);
    match set.num(Num::Background) {
        2 if s.see_through => c.fill(all, 0.0, base.alpha(set.part(Num::Tint))),
        1 => {
            c.fill(all, 0.0, base);
            if let Some(b) = &s.backdrop {
                c.picture(b, all, set.num(Num::ImageFit));
                c.fill(all, 0.0, base.alpha(set.part(Num::ImageDim)));
            }
        }
        _ => c.fill(all, 0.0, base),
    }
    let pattern = set.num(Num::Pattern);
    if pattern > 0 {
        // Dark lines show up on a picture. On a plain color, light ones do.
        let strength = set.part(Num::PatternStrength);
        let color = if set.num(Num::Background) == 0 { c.t.ink(strength * 0.16) } else { BLACK.alpha(strength * 0.7) };
        c.pattern(all, pattern == 2, color);
    }
    c.unclip();
}

pub fn panel(c: &Canvas, r: Rect, lift: f32) {
    c.fill(r, c.t.radius, c.t.base.mix(c.t.ink, lift).alpha(c.t.panel));
    if c.t.borders {
        c.stroke(r, c.t.radius, c.t.ink(0.11));
    }
}

pub fn small_radius(c: &Canvas) -> f32 {
    (c.t.radius * 0.6).min(8.0)
}

pub fn icon_button(c: &mut Canvas, hits: &mut Hits, r: Rect, icon: char, size: f32, hit: Hit) {
    let hover = hits.add(r, hit);
    if hover {
        c.fill(r, small_radius(c), c.t.ink(0.10));
    }
    c.icon(icon, r, size, c.t.ink(if hover { TEXT } else { DIM }));
}

/// A button with a small drawing of a window and its side panel.
pub fn layout_button(c: &mut Canvas, hits: &mut Hits, r: Rect, right: bool, on: bool, hit: Hit) {
    let hover = hits.add(r, hit);
    if hover {
        c.fill(r, small_radius(c), c.t.ink(0.10));
    }
    let color = c.t.ink(if hover { TEXT } else { DIM });
    let box_ = rect((r.x + r.w / 2.0 - 7.5).round(), (r.y + r.h / 2.0 - 6.5).round(), 15.0, 13.0);
    c.stroke(box_, 3.0, color);
    let x = box_.x + if right { 10.0 } else { 4.0 };
    c.fill(rect(x, box_.y + 1.0, 1.0, 11.0), 0.0, color);
    if on {
        let side = if right { rect(x + 1.0, box_.y + 1.0, 3.0, 11.0) } else { rect(box_.x + 1.0, box_.y + 1.0, 3.0, 11.0) };
        c.fill(side, 0.0, color.alpha(0.35));
    }
}

/// The select box. Returns its area.
fn select_box(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, label: Option<&str>, open: bool, hit: Hit) -> Rect {
    let text = label.unwrap_or("select");
    let width = c.measure(text, Medium, 15.0) + 44.0;
    let r = rect(x, y, width, 34.0);
    let hover = hits.add(r, hit);
    c.fill(r, small_radius(c), c.t.ink(if open { 0.18 } else if hover { 0.14 } else { 0.085 }));
    let ink = c.t.ink(if label.is_some() { TEXT } else { DIM });
    c.text(text, rect(r.x + 12.0, r.y, r.w - 32.0, r.h), Medium, 15.0, Left, ink);
    c.icon(glyph::CHEVRON, rect(r.x + r.w - 28.0, r.y + 1.0, 18.0, r.h), 9.0, c.t.ink(DIM));
    r
}

/// A button with text. Returns its width.
pub fn button(c: &mut Canvas, hits: &mut Hits, right: f32, y: f32, text: &str, hit: Hit) -> f32 {
    let w = (c.measure(text, Regular, 12.5) + 26.0).min(240.0);
    let r = rect(right - w, y, w, 30.0);
    let hover = hits.add(r, hit);
    c.fill(r, small_radius(c), c.t.ink(if hover { 0.14 } else { 0.08 }));
    c.text(text, r.inset(10.0, 0.0), Regular, 12.5, Center, c.t.ink(TEXT));
    w
}

pub fn toggle(c: &mut Canvas, hits: &mut Hits, right: f32, y: f32, on: bool, hit: Hit) {
    let r = rect(right - 36.0, y, 36.0, 20.0);
    let hover = hits.add(r.inset(-6.0, -6.0), hit);
    let color = if on { c.t.accent } else { c.t.ink(if hover { 0.26 } else { 0.18 }) };
    c.fill(r, 10.0, color);
    let knob = if on { c.t.accent.contrast() } else { c.t.ink(0.85) };
    c.circle(r.x + if on { 26.0 } else { 10.0 }, y + 10.0, 7.0, knob);
}

/// Draws the main window.
pub fn main_window(c: &mut Canvas, s: &mut State, maximized: bool, hits: &mut Hits) {
    let all = rect(0.0, 0.0, c.w, c.h);
    // Behind a solid preview, or with a blurred picture from a moment ago, nobody sees the window.
    let (part, blur) = (s.settings.num(Num::PreviewOpacity), s.settings.num(Num::PreviewBlur));
    let hidden = s.large && s.page.is_none() && (part >= 100 || blur > 0 && c.frosted(blur as f32));
    if hidden {
        c.hide(true);
    }
    background(c, s, all);
    s.leaf_wants = [vec![], vec![]];
    s.sharp_wants.clear();
    s.scroll.area = Rect::default();
    s.editor.side = Rect::default();
    s.editor.top = None;
    s.editor.pages.clear();
    s.editor.options = Rect::default();

    // Without room for both sides, the details stay.
    let details = s.settings.on(Flag::Panel) && c.w >= PANEL_MIN + CENTER;
    let used = if details { PANEL_MIN } else { 0.0 };
    let left = s.settings.on(Flag::Sidebar) && c.w >= used + SIDE_MIN + CENTER;
    // In a small window both get thinner before one of them goes away. The left one gives way first.
    let room = c.w - CENTER;
    let wish = |num| s.settings.num(num) as f32;
    let panel_w = if details { wish(Num::PanelWidth).min(room - if left { SIDE_MIN } else { 0.0 }).floor().max(PANEL_MIN) } else { 0.0 };
    let side = if left { wish(Num::SideWidth).min(room - panel_w).floor().max(SIDE_MIN) } else { 0.0 };
    let right = c.w - panel_w;
    (s.side_w, s.panel_w, s.details_shown) = (side, panel_w, details);
    let mut noted = s.noted();
    if !details {
        // The note covers other things here, so it shows one program at a time.
        noted.truncate(1);
    }
    let note_h = if noted.is_empty() { 0.0 } else { noted.len() as f32 * NOTE_ITEM + NOTE_END };
    center(c, s, hits, rect(side, 0.0, right - side, c.h));
    s.panel_area = Rect::default();
    if details {
        let covered = if note_h > 0.0 { note_h + 20.0 } else { 0.0 };
        panel::details_panel(c, s, hits, rect(right, 0.0, panel_w, c.h), covered);
    }
    if note_h > 0.0 {
        let w = panel_w.max(288.0) - 20.0;
        note(c, s, hits, &noted, rect(c.w - w - 10.0, c.h - note_h - 10.0, w, note_h));
    }
    sidebar(c, s, hits, side);
    if s.page.is_none() && !s.large {
        for (shown, x, knob) in [(left, side, Knob::Edge(false)), (details, right, Knob::Edge(true))] {
            if shown {
                let hover = hits.add(rect(x - 4.0, TITLE_HEIGHT, 8.0, c.h - TITLE_HEIGHT), Hit::Slide(knob));
                if hover || s.held.is_some_and(|h| h.0 == knob) {
                    c.fill(rect(x - 1.0, 0.0, 2.0, c.h), 0.0, c.t.accent);
                }
            }
        }
    }
    if hidden {
        c.hide(false);
    }
    if s.large && s.page.is_none() {
        panel::large_preview(c, s, hits);
    }
    super::gallery::held_tile(c, s);
    if details || s.looks() || s.compare() {
        panel::want_pictures(s);
    }

    if s.page.is_some() {
        c.fill(all, 0.0, BLACK.alpha(0.5));
        settings_window(c, s, hits);
    }

    let size = if maximized { glyph::RESTORE } else { glyph::MAXIMIZE };
    let ink = c.t.ink;
    let bare = s.editor.top.is_none();
    if s.large && s.page.is_none() && s.editor.options.w == 0.0 && bare {
        c.t.ink = panel::preview_ink(c, s);
    }
    let x = window_buttons(c, hits, &[(glyph::CLOSE, Hit::Close), (size, Hit::Maximize), (glyph::MINIMIZE, Hit::Minimize)]);
    if s.large && s.page.is_none() {
        let mut end = x;
        if s.edits() {
            layout_button(c, hits, rect(x - 44.0, 8.0, 36.0, 28.0), true, s.editor.options.w > 0.0, Hit::Do(Do::Options));
            end -= 40.0;
        }
        // The options have the buttons of the window. This one belongs to the document.
        if s.editor.options.w > 0.0 {
            end = s.editor.options.x;
            if bare {
                c.t.ink = panel::preview_ink(c, s);
            }
        }
        icon_button(c, hits, rect(end - 44.0, 8.0, 36.0, 28.0), glyph::REMOVE, 12.0, Hit::Large(false));
    } else if s.page.is_none() {
        layout_button(c, hits, rect(x - 44.0, 8.0, 36.0, 28.0), true, details, Hit::Toggle(Flag::Panel));
    }
    c.t.ink = ink;
    tip(c, s, hits);
}

/// The name of a button that shows only an icon.
pub fn tip_text(s: &State, hit: Hit) -> Option<String> {
    if let Hit::Off(control) = hit {
        let shown = s.page.is_none() && s.setup.is_none();
        return s.sliders().into_iter().find(|o| shown && o.0 == control)?.1;
    }
    let (text, action) = match hit {
        Hit::Tab(0) => ("Favorites", None),
        Hit::Tab(i) => (Cat::ALL.get(i - 1)?.name(), None),
        Hit::Star(_) => ("Favorite", None),
        Hit::Close => ("Close", None),
        Hit::Minimize => ("Minimize", None),
        Hit::Maximize => ("Maximize or restore", None),
        Hit::Paint(_, color) => return Some(super::editor::color_name(color)),
        // The plus of the settings window also stands for a color that is not in its row.
        Hit::PickPaint(paint) if s.page.is_some() => return Some(format!("Another color, now {}", super::editor::color_name(s.settings.paint(paint)))),
        Hit::PickPaint(_) => ("Add another color", None),
        // The settings window has words next to everything.
        _ if s.page.is_some() || s.setup.is_some() => return None,
        Hit::Settings(_) => ("Settings", Some(Action::Settings)),
        Hit::OpenFolder => ("Open the folder of new files", None),
        Hit::Toggle(Flag::MergeMute) if s.settings.on(Flag::MergeMute) => ("Give the video its sound back", None),
        Hit::Toggle(Flag::MergeMute) => ("Mute the whole video", None),
        Hit::Toggle(Flag::Sidebar) if s.side_w > 0.0 => ("Hide the sidebar", Some(Action::Sidebar)),
        Hit::Toggle(Flag::Sidebar) => ("Show the sidebar", Some(Action::Sidebar)),
        Hit::Toggle(Flag::Panel) if s.details_shown => ("Hide the details", Some(Action::Details)),
        Hit::Toggle(Flag::Panel) => ("Show the details", Some(Action::Details)),
        Hit::AddFolder => ("Add a folder for new files", None),
        Hit::Forget(_) | Hit::RemoveFile(_) => ("Take off the list", None),
        Hit::Start if s.can_start() => (tool_verb(s.tool), Some(Action::Convert)),
        Hit::Turn(_) => ("Turn right", None),
        Hit::Do(what) => return super::editor::tip(s, what),
        Hit::Large(false) => ("Close the preview", None),
        Hit::Play if s.playing.is_some() => ("Stop", Some(Action::Play)),
        Hit::Play => ("Play", Some(Action::Play)),
        Hit::Mute if s.volume() == 0 => ("Turn the sound on", None),
        Hit::Mute => ("Mute", None),
        Hit::Swap if s.paired() => ("Swap both sides", None),
        Hit::Side(_) => ("Choose a file", None),
        Hit::Differences(true) => ("Show only what differs", None),
        Hit::Strength(_) => ("How bright a difference looks", None),
        Hit::CopyColor(_) => ("Copy the color", None),
        Hit::Large(true) if s.compare() => ("Show it larger", Some(Action::Preview).filter(|_| s.play_length() <= 0.0)),
        Hit::Hear(false) if s.compare() => ("Hear the left file", None),
        Hit::Hear(true) if s.compare() => ("Hear the right file", None),
        Hit::Hear(false) => ("Hear the original", None),
        Hit::Hear(true) => ("Hear the result", None),
        Hit::Stop => ("Cancel", Some(Action::Cancel)),
        _ => return None,
    };
    let keys = action.map(|a| s.settings.keys.get(a)).filter(|k| k.key != 0);
    Some(keys.map_or(text.into(), |k| format!("{text}  ({})", k.name())))
}

/// Shows the name of the button under the mouse, or why a slider is off.
fn tip(c: &mut Canvas, s: &State, hits: &Hits) {
    let Some(text) = tip_text(s, hits.hover).filter(|_| s.tip) else { return };
    let Some((r, _)) = hits.areas.iter().rev().find(|a| a.1 == hits.hover).copied() else { return };
    let w = c.measure(&text, Regular, 12.0) + 18.0;
    let below = r.y + r.h + 6.0;
    let (mut x, mut y) = (r.x + (r.w - w) / 2.0, if below + 26.0 > c.h - 4.0 { r.y - 32.0 } else { below });
    if matches!(hits.hover, Hit::Off(_)) {
        // Close to the line of the slider.
        y = if r.y + 80.0 > c.h { r.y - 32.0 } else { r.y + r.h + 4.0 };
    }
    if matches!(hits.hover, Hit::Tab(_)) {
        (x, y) = (r.x + r.w + 6.0, r.y + (r.h - 26.0) / 2.0);
    }
    let box_ = rect(x.clamp(6.0, (c.w - w - 6.0).max(6.0)).round(), y.round(), w.round(), 26.0);
    c.fill(box_, 6.0, c.t.base.mix(c.t.ink, 0.14).alpha(1.0));
    c.stroke(box_, 6.0, c.t.ink(0.16));
    c.text(&text, box_, Regular, 12.0, Center, c.t.ink(TEXT));
}

/// Draws the buttons of the window from right to left. They touch the edges, so that the mouse finds
/// them when it hits the corner of the screen. Returns where they start.
fn window_buttons(c: &mut Canvas, hits: &mut Hits, buttons: &[(char, Hit)]) -> f32 {
    let mut x = c.w;
    for (icon, hit) in buttons {
        x -= 46.0;
        let r = rect(x, 0.0, 46.0, TITLE_HEIGHT);
        let hover = hits.add(r, *hit);
        if hover {
            c.fill(r, 0.0, c.t.ink(0.10));
        }
        c.icon(*icon, r, 10.0, c.t.ink(if hover { TEXT } else { DIM }));
    }
    x
}

const NOTE_ITEM: f32 = 112.0;
const NOTE_END: f32 = 38.0;

/// The note in the corner about programs that are missing.
fn note(c: &mut Canvas, s: &State, hits: &mut Hits, parts: &[Part], r: Rect) {
    hits.add(r, Hit::Modal);
    c.fill(r, c.t.radius, c.t.base.mix(c.t.ink, 0.07));
    c.stroke(r, c.t.radius, c.t.ink(0.16));
    let (x, w) = (r.x + 16.0, r.w - 32.0);
    let mut y = r.y;
    for &part in parts {
        let name = part.name();
        let (title, about) = match &s.tasks[part as usize] {
            Task::Idle => (format!("{name} is missing"), format!("{} {}.", part.loss(), part.size())),
            Task::Working { step, part, .. } => (format!("Installing {name}"), task_text(step, *part)),
            Task::Failed(e) => (format!("{name} is not installed"), format!("{e}.")),
        };
        c.text(&title, rect(x, y + 10.0, w, 22.0), Medium, 13.0, Left, c.t.ink(TEXT));
        c.paragraph(&about, rect(x, y + 32.0, w, 48.0), 12.0, c.t.ink(DIM));
        let (right, line) = (r.x + r.w - 14.0, y + 80.0);
        if let Task::Working { part: done, .. } = &s.tasks[part as usize] {
            progress_bar(c, rect(x, y + 60.0, w, 3.0), *done);
            button(c, hits, right, line, "Cancel", Hit::StopPart(part));
        } else {
            let again = matches!(s.tasks[part as usize], Task::Failed(_));
            let text = if again { "Try again" } else { "Install" };
            let used = main_button(c, hits, right, line, text, true, Hit::InstallPart(part));
            button(c, hits, right - used - 8.0, line, "No", Hit::SkipPart(part));
        }
        y += NOTE_ITEM;
        c.fill(rect(r.x, y + 5.0, r.w, 1.0), 0.0, c.t.ink(0.08));
    }
    let hide = rect(x - 8.0, y + 9.0, c.measure("Don't show again", Regular, 12.0) + 18.0, 26.0);
    let hover = hits.add(hide, Hit::HideNote);
    c.text("Don't show again", hide.inset(8.0, 0.0), Regular, 12.0, Left, c.t.ink(if hover { TEXT } else { DIM }));
}

fn task_text(step: &str, part: f32) -> String {
    if part > 0.0 && step != "Checking" { format!("{step}, {}%", (part * 100.0) as u32) } else { step.into() }
}

fn progress_bar(c: &Canvas, r: Rect, part: f32) {
    c.fill(r, r.h / 2.0, c.t.ink(0.14));
    c.fill(rect(r.x, r.y, r.w * part.clamp(0.0, 1.0), r.h), r.h / 2.0, c.t.accent);
}

/// A button in the accent color. Returns its width.
fn main_button(c: &mut Canvas, hits: &mut Hits, right: f32, y: f32, text: &str, ready: bool, hit: Hit) -> f32 {
    let w = c.measure(text, Medium, 12.5) + 30.0;
    let r = rect(right - w, y, w, 30.0);
    let hover = ready && hits.add(r, hit);
    let fill = match (ready, hover) {
        (false, _) => c.t.ink(0.10),
        (_, true) => c.t.accent.mix(c.t.ink, 0.15),
        _ => c.t.accent,
    };
    c.fill(r, small_radius(c), fill);
    let ink = if ready { c.t.accent.contrast() } else { c.t.ink(FAINT) };
    c.text(text, r, Medium, 12.5, Center, ink);
    w
}

pub const SETUP_WIDTH: f32 = 560.0;
const SETUP_TOP: f32 = 118.0;
const SETUP_ROW: f32 = 74.0;

/// The height of the installer or the uninstaller window.
pub fn setup_height(setup: &Setup) -> f32 {
    SETUP_TOP + setup.items.len() as f32 * SETUP_ROW + 70.0
}

/// Draws the installer and the uninstaller.
pub fn setup_window(c: &mut Canvas, s: &State, hits: &mut Hits) {
    let Some(setup) = &s.setup else { return };
    background(c, s, rect(0.0, 0.0, c.w, c.h));
    let (x, w) = (24.0, c.w - 48.0);
    let (title, about) = match (&setup.phase, setup.uninstall) {
        (Phase::Choose, false) => ("Install Morphite", "It converts, compresses, merges and edits files on this PC."),
        (Phase::Choose, true) => ("Uninstall Morphite", "Choose what to delete. This cannot be undone."),
        (Phase::Working(..), false) => ("Installing Morphite", "Programs are downloaded from their makers and checked."),
        (Phase::Working(..), true) => ("Uninstalling Morphite", ""),
        (Phase::Done, false) => ("Morphite is ready", "You find it in the Start menu."),
        (Phase::Done, true) if setup.on(Choice::Program) => ("Morphite is uninstalled", "The files that you made are still there."),
        (Phase::Done, true) => ("Done", "Morphite itself is still installed."),
        (Phase::Failed(_), false) => ("Morphite is not installed", ""),
        (Phase::Failed(_), true) => ("Some things are still there", ""),
    };
    c.text(title, rect(x, 44.0, w, 34.0), Medium, 22.0, Center, c.t.ink(TEXT));
    c.text(about, rect(x, 80.0, w, 22.0), Regular, 13.0, Center, c.t.ink(DIM));

    let card = rect(x, SETUP_TOP, w, c.h - SETUP_TOP - 70.0);
    panel(c, card, 0.05);
    let (left, inner) = (card.x + 18.0, card.w - 36.0);
    let right = card.x + card.w;
    let line = c.h - 50.0;
    match &setup.phase {
        Phase::Choose => {
            for (i, item) in setup.items.iter().enumerate() {
                let y = card.y + i as f32 * SETUP_ROW;
                if i > 0 {
                    c.fill(rect(card.x, y, card.w, 1.0), 0.0, c.t.ink(0.08));
                }
                let mut room = inner;
                if let Some(on) = item.on {
                    toggle(c, hits, right - 18.0, y + 27.0, on, Hit::SetupToggle(i));
                    hits.areas.pop();
                    hits.add(rect(card.x, y, card.w, SETUP_ROW), Hit::SetupToggle(i));
                    room -= 56.0;
                } else if item.choice == Choice::Folder {
                    room -= 16.0 + button(c, hits, right - 18.0, y + 22.0, "Change", Hit::SetupFolder);
                }
                c.text(item.title, rect(left, y + 9.0, room, 22.0), Medium, 13.5, Left, c.t.ink(TEXT));
                c.paragraph(&item.about, rect(left, y + 31.0, room, 36.0), 12.0, c.t.ink(DIM));
            }
            let text = if setup.uninstall { "Uninstall" } else { "Install" };
            let used = main_button(c, hits, right, line, text, setup.ready(), Hit::SetupGo);
            button(c, hits, right - used - 10.0, line, "Cancel", Hit::Close);
        }
        Phase::Working(step, part) => {
            let y = card.y + card.h / 2.0 - 20.0;
            c.text(&task_text(step, *part), rect(left, y, inner, 24.0), Regular, 14.0, Center, c.t.ink(TEXT));
            progress_bar(c, rect(left + 40.0, y + 34.0, inner - 80.0, 4.0), *part);
            let download = !setup.uninstall && !step.starts_with("Copying");
            if download && *step != "Stopping" {
                let hint = "Morphite is in place. You can also add this later in the settings.";
                c.text(hint, rect(left, y + 52.0, inner, 22.0), Regular, 12.0, Center, c.t.ink(FAINT));
                button(c, hits, right, line, "Skip", Hit::SetupStop);
            }
        }
        Phase::Done | Phase::Failed(_) => {
            let failed = if let Phase::Failed(e) = &setup.phase { Some(e) } else { None };
            let mut y = card.y + 16.0;
            for text in failed.into_iter().chain(&setup.problems) {
                c.icon(glyph::WARNING, rect(left, y, 20.0, 20.0), 13.0, c.t.status(WARM));
                c.paragraph(&format!("{text}."), rect(left + 30.0, y + 1.0, inner - 30.0, 54.0), 13.0, c.t.ink(TEXT));
                y += 62.0;
            }
            if failed.is_none() && setup.problems.is_empty() {
                let middle = rect(card.x, card.y, card.w, card.h);
                c.icon(glyph::CHECK, middle, 40.0, c.t.status(GREEN));
            } else if failed.is_none() {
                let hint = "You can add missing programs later in the settings.";
                c.text(hint, rect(left + 30.0, y, inner - 30.0, 22.0), Regular, 12.5, Left, c.t.ink(DIM));
            }
            let next = match (failed, setup.uninstall) {
                (Some(_), _) => Some("Try again"),
                (None, false) => Some("Open Morphite"),
                _ => None,
            };
            if let Some(text) = next {
                let used = main_button(c, hits, right, line, text, true, Hit::SetupGo);
                button(c, hits, right - used - 10.0, line, "Close", Hit::Close);
            } else {
                main_button(c, hits, right, line, "Close", true, Hit::Close);
            }
        }
    }
    window_buttons(c, hits, &[(glyph::CLOSE, Hit::Close), (glyph::MINIMIZE, Hit::Minimize)]);
}

/// Draws the right-click menu of a folder.
pub fn folder_menu(c: &mut Canvas, s: &State, menu: &Menu, hits: &mut Hits) {
    menu_background(c, s);
    for (i, text) in FOLDER_ACTIONS.iter().enumerate() {
        let r = rect(6.0, 6.0 + i as f32 * FOLDER_ROW, c.w - 12.0, FOLDER_ROW);
        let possible = match i {
            1 => s.folder_menu > 0,
            2 => s.folder_menu + 1 < s.settings.folders.len(),
            _ => true,
        };
        hits.add(r, Hit::Row(i));
        if i == menu.selected && possible {
            c.fill(r, 6.0, c.t.ink(0.10));
        }
        let icon = ['\u{E838}', '\u{E72B}', '\u{E72A}', '\u{E74D}'][i];
        let ink = c.t.ink(if possible { TEXT } else { 0.28 });
        c.icon(icon, rect(r.x + 8.0, r.y, 18.0, r.h), 12.0, ink);
        c.text(text, rect(r.x + 36.0, r.y, r.w - 40.0, r.h), Regular, 13.0, Left, ink);
    }
}

/// Places the folders below the drop area in rows. The last one is the plus button.
fn place_chips(c: &mut Canvas, names: &[String], width: f32) -> (Vec<Rect>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut places = vec![];
    for i in 0..=names.len() {
        let w = if i < names.len() { (c.measure(&names[i], Regular, 12.5) + 44.0).min(200.0) } else { CHIP };
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += CHIP + 6.0;
        }
        places.push(rect(x, y, w, CHIP));
        x += w + 6.0;
    }
    (places, y + CHIP)
}

const CHIP: f32 = 30.0;

/// Draws the folders. A click picks one, a right click opens its menu, and dragging moves it.
fn folder_chips(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, names: &[String], places: &[Rect]) {
    for (i, place) in places.iter().enumerate() {
        let r = rect(x + place.x, y + place.y, place.w, place.h);
        let Some(name) = names.get(i) else {
            let hover = hits.add(r, Hit::AddFolder);
            c.fill(r, small_radius(c), c.t.ink(if hover { 0.12 } else { 0.05 }));
            c.icon(glyph::ADD, r, 11.0, c.t.ink(if hover { TEXT } else { DIM }));
            continue;
        };
        let selected = match i {
            0 => s.out_dir().is_none(),
            _ => s.out_dir().as_ref() == s.settings.folders.get(i - 1),
        };
        let hover = hits.add(r, Hit::Folder(i));
        let held = s.folder_drag.as_ref().is_some_and(|d| d.moved && d.index == i);
        c.fill(r, small_radius(c), if selected { c.t.accent.alpha(0.26) } else { c.t.ink(if hover { 0.12 } else { 0.05 }) });
        if held {
            c.stroke(r, small_radius(c), c.t.accent);
        }
        let ink = c.t.ink(if selected || hover { TEXT } else { DIM });
        c.icon(glyph::FOLDER, rect(r.x + 9.0, r.y, 18.0, r.h), 13.0, ink);
        c.text(name, rect(r.x + 33.0, r.y, r.w - 41.0, r.h), Regular, 12.5, Left, ink);
    }
}

fn sidebar(c: &mut Canvas, s: &mut State, hits: &mut Hits, width: f32) {
    if width > 0.0 {
        let color = c.t.base.mix(if c.t.dark() { BLACK } else { c.t.ink }, if c.t.dark() { 0.25 } else { 0.04 });
        c.fill(rect(0.0, 0.0, width, c.h), 0.0, color.alpha(c.t.panel));
        if c.t.borders {
            c.fill(rect(width - 1.0, 0.0, 1.0, c.h), 0.0, c.t.ink(0.09));
        }
        c.text("Morphite", rect(48.0, 8.0, width - 56.0, 28.0), Medium, 14.0, Left, c.t.ink(TEXT));

        let mut y = 54.0;
        let new = match s.tool {
            Tool::Convert => "New conversion",
            Tool::Compress => "New compression",
            Tool::Merge => "New merge",
            Tool::Compare => "New comparison",
        };
        side_row(c, hits, &mut y, 8.0, width, glyph::ADD, new, "", TEXT, Hit::New);
        y += 10.0;
        tool_lists(c, s, hits, y, width);
    }
    layout_button(c, hits, rect(8.0, 8.0, 34.0, 28.0), false, width > 0.0, Hit::Toggle(Flag::Sidebar));
    let y = c.h - 42.0;
    icon_button(c, hits, rect(8.0, y, 34.0, 30.0), glyph::SETTINGS, 15.0, Hit::Settings(0));
    if width > 0.0 {
        icon_button(c, hits, rect(48.0, y, 34.0, 30.0), glyph::FOLDER, 15.0, Hit::OpenFolder);
    }
}

/// Each tool with the files it made last. A list can fold away, and each file can leave it.
fn tool_lists(c: &mut Canvas, s: &mut State, hits: &mut Hits, top: f32, width: f32) {
    let shown = |tool: Tool, flag: Flag| s.tool == tool || s.settings.on(flag);
    let tools: Vec<(Tool, char, &str, Option<Flag>)> = [
        (Tool::Convert, glyph::CONVERT, "Convert", true),
        (Tool::Compress, glyph::COMPRESS, "Compress", shown(Tool::Compress, Flag::Compress)),
        (Tool::Merge, glyph::MERGE, "Merge", shown(Tool::Merge, Flag::Merge)),
        (Tool::Compare, glyph::COMPARE, "Compare", shown(Tool::Compare, Flag::Compare)),
    ]
    .into_iter()
    .filter(|t| t.3)
    .map(|(tool, icon, name, _)| (tool, icon, name, super::state::fold_flag(tool)))
    .collect();
    let tools = &tools[..];
    let count = |s: &State, tool: Tool| s.recent.iter().filter(|r| r.tool == tool).count();
    // A list stays folded until it has a file.
    let open = |s: &State, tool: Tool, flag: Option<Flag>| flag.is_some_and(|f| !s.settings.on(f)) && count(s, tool) > 0;
    let content: f32 = tools.iter().map(|t| 32.0 + if open(s, t.0, t.3) { count(s, t.0) as f32 * 30.0 + 8.0 } else { 0.0 }).sum();
    let list = rect(0.0, top, width, (c.h - 52.0 - top).max(0.0));
    s.side_room = (content - list.h).max(0.0);
    s.side_scroll = s.side_scroll.clamp(0.0, s.side_room);
    c.clip(list);
    hits.range = Some((list.y, list.y + list.h));
    let mut y = top - s.side_scroll;
    for &(tool, icon, name, flag) in tools {
        let chosen = s.tool == tool;
        if chosen {
            c.fill(rect(8.0, y, width - 16.0, 30.0), small_radius(c), c.t.accent.alpha(0.26));
        }
        let over = matches!(hits.hover, Hit::Tool(t) | Hit::Fold(t) | Hit::ClearTool(t) if t == tool);
        let fold = rect(width - 38.0, y + 3.0, 24.0, 24.0);
        let clear = rect(fold.x - 26.0, y + 3.0, 24.0, 24.0);
        let has = count(s, tool) > 0;
        let room = if over && has { clear.x + 4.0 } else { fold.x + 4.0 };
        let strength = if chosen { TEXT } else if s.running.is_some() { FAINT } else { DIM + 0.1 };
        side_row(c, hits, &mut y, 8.0, if has { room } else { width }, icon, name, "", strength, Hit::Tool(tool));
        if has {
            let hover = hits.add(fold, Hit::Fold(tool));
            if hover {
                c.fill(fold, 5.0, c.t.ink(0.12));
            }
            let arrow = if open(s, tool, flag) { glyph::CHEVRON } else { glyph::RIGHT };
            c.icon(arrow, fold, 9.0, c.t.ink(if hover { TEXT } else if over { DIM } else { FAINT }));
        }
        if has && over {
            let hover = hits.add(clear, Hit::ClearTool(tool));
            if hover {
                c.fill(clear, 5.0, c.t.ink(0.12));
            }
            c.icon(glyph::REMOVE, clear, 9.0, c.t.ink(if hover { TEXT } else { DIM }));
        }
        y += 2.0;
        if !open(s, tool, flag) {
            continue;
        }
        for (i, r) in s.recent.iter().enumerate().filter(|r| r.1.tool == tool) {
            let name = r.path.file_name().unwrap_or_default().to_string_lossy();
            let icon = detect(&r.path).map_or('\u{E8A5}', |f| category_icon(f.cat));
            let cross = rect(width - 36.0, y + 3.0, 24.0, 24.0);
            // The cross takes the place of the time while the mouse is on the row.
            let over = matches!(hits.hover, Hit::Recent(n) | Hit::Forget(n) if n == i);
            let time = if over { String::new() } else { ago(r.time) };
            let row = if over { width - 26.0 } else { width };
            if over {
                c.fill(rect(20.0, y, width - 28.0, 30.0), small_radius(c), c.t.ink(0.07));
            }
            side_row(c, hits, &mut y, 20.0, row, icon, &name, &time, DIM, Hit::Recent(i));
            let hover = hits.add(cross, Hit::Forget(i));
            if hover {
                c.fill(cross, 5.0, c.t.ink(0.12));
            }
            if over {
                c.icon(glyph::REMOVE, cross, 9.0, c.t.ink(if hover { TEXT } else { DIM }));
            }
        }
        y += 8.0;
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, list, content, s.side_scroll);
}

#[allow(clippy::too_many_arguments)]
fn side_row(
    c: &mut Canvas,
    hits: &mut Hits,
    y: &mut f32,
    left: f32,
    width: f32,
    icon: char,
    text: &str,
    note: &str,
    strength: f32,
    hit: Hit,
) {
    let r = rect(left, *y, width - 8.0 - left, 30.0);
    if hits.add(r, hit) && !matches!(hit, Hit::Recent(_)) {
        c.fill(r, small_radius(c), c.t.ink(0.07));
    }
    c.icon(icon, rect(r.x + 7.0, r.y, 20.0, r.h), 13.0, c.t.ink(strength));
    let note_w = if note.is_empty() { 0.0 } else { c.measure(note, Regular, 11.5) + 8.0 };
    c.text(text, rect(r.x + 34.0, r.y, r.w - 42.0 - note_w, r.h), Regular, 13.0, Left, c.t.ink(strength));
    c.text(note, rect(r.x + r.w - 8.0 - note_w, r.y, note_w, r.h), Regular, 11.5, Right, c.t.ink(FAINT));
    *y += 30.0;
}

/// The title, the sentence and the drop area.
fn center(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    if s.compare() {
        return super::compare::center(c, s, hits, area);
    }
    let some = !s.files.is_empty();
    // Pictures use the space of a large window.
    let w = (area.w - 48.0).min(if some { 900.0 } else { 580.0 });
    let x = (area.x + (area.w - w) / 2.0).round();
    let mut names = vec!["Original folder".to_string()];
    names.extend(s.folder_names());
    let (places, chips_h) = place_chips(c, &names, w);
    // A low window gets a lower drop area.
    let compress = s.compress();
    let bar_h = if compress || s.merge() || s.bar_options() { 110.0 } else { 62.0 };
    let mut rest = 46.0 + 20.0 + bar_h + 12.0 + 12.0 + chips_h + 32.0;
    let mut room = c.h - TITLE_HEIGHT - rest - 8.0;
    // In a low window the files need the place of the title.
    let title = !some || room >= 250.0;
    if !title {
        rest -= 60.0;
        room += 60.0;
    }
    let drop_h = if some { room.clamp(116.0, 900.0) } else { room.clamp(116.0, 168.0) };
    let total = rest + drop_h;
    let mut y = ((c.h - total) / 2.0).max(TITLE_HEIGHT).round();
    if title {
        let question = match s.tool {
            Tool::Convert => "What should we convert?",
            Tool::Compress => "What should we compress?",
            Tool::Merge => "What should we merge?",
            Tool::Compare => "What should we compare?",
        };
        c.text(question, rect(x, y, w, 46.0), Regular, 28.0, Center, c.t.ink(TEXT));
        y += 66.0;
    } else {
        y += 6.0;
    }

    // The sentence: Convert [select] to [select], or Compress [select].
    let line = rect(x, y, w, bar_h);
    panel(c, line, 0.05);
    let word = |c: &mut Canvas, x: f32, text: &str| {
        let w = c.measure(text, Regular, 15.0);
        c.text(text, rect(x, y + 14.0, w + 4.0, 34.0), Regular, 15.0, Left, c.t.ink(DIM));
        x + w + 10.0
    };
    let source = s.source_label();
    let menu_open = |s: &State, kind| s.menu.as_ref().is_some_and(|m| m.kind == kind);
    let at = word(c, x + 18.0, tool_verb(s.tool));
    let r = select_box(c, hits, at, y + 14.0, source.as_deref(), menu_open(s, MenuKind::Source), Hit::Source);
    s.anchors.0 = r;
    if compress {
        let from = r.x + r.w + 10.0;
        shrunk_size(c, s, rect(from, y + 14.0, (x + w - 62.0 - from).max(0.0), 34.0));
        shrink_options(c, s, hits, rect(x + 14.0, y + 62.0, w - 28.0, 34.0));
    } else {
        let at = word(c, r.x + r.w + 10.0, if s.merge() { "into" } else { "to" });
        let open = menu_open(s, MenuKind::Target);
        s.anchors.1 = select_box(c, hits, at, y + 14.0, s.target.map(|t| t.name), open, Hit::Target);
        if s.merge() {
            super::merge::name_line(c, s, hits, rect(x + 14.0, y + 62.0, w - 28.0, 34.0));
        } else if s.bar_options() {
            convert_options(c, s, hits, rect(x + 14.0, y + 62.0, w - 28.0, 34.0));
        }
    }

    let running = s.running.is_some();
    let ready = running || s.can_start();
    let go = rect(x + w - 48.0, y + 14.0, 34.0, 34.0);
    let hover = hits.add(go, if running { Hit::Stop } else { Hit::Start }) && ready;
    let (fill, ink) = if ready {
        (if hover { c.t.accent.mix(c.t.ink, 0.15) } else { c.t.accent }, c.t.accent.contrast())
    } else {
        (c.t.ink(0.10), c.t.ink(FAINT))
    };
    c.circle(go.x + 17.0, go.y + 17.0, 17.0, fill);
    let icon = match s.tool {
        _ if running => glyph::STOP,
        Tool::Convert => glyph::CONVERT,
        Tool::Compress => glyph::COMPRESS,
        Tool::Merge => glyph::MERGE,
        Tool::Compare => glyph::COMPARE,
    };
    c.icon(icon, go, 15.0, ink);
    if let Status::Working { progress, .. } = &s.status {
        let track = rect(x + 14.0, y + bar_h - 2.5, w - 28.0, 2.0);
        c.fill(rect(track.x, track.y, track.w * progress, 2.0), 1.0, c.t.accent);
    }
    y += bar_h + 12.0;

    // The drop area.
    let drop = rect(x, y, w, drop_h);
    // Between the pictures a click would be a mistake, so the button adds more files.
    let hover = !some && hits.add(drop, Hit::AddFiles) && !running;
    c.fill(drop, c.t.radius, c.t.base.mix(c.t.ink, if hover { 0.08 } else { 0.035 }).alpha(c.t.panel));
    c.dashes(drop, c.t.radius, if hover { c.t.accent } else { c.t.ink(0.24) });
    let (mid, top) = (x + w / 2.0, y + (drop_h - 100.0) / 2.0);
    if s.files.is_empty() {
        drop_icon(c, mid, top, if hover { c.t.accent.mix(c.t.ink, 0.35) } else { c.t.ink(DIM) });
        c.text("Drop files here", rect(x, top + 52.0, w, 24.0), Medium, 15.0, Center, c.t.ink(TEXT));
        c.text("or click to choose them", rect(x, top + 76.0, w, 20.0), Regular, 12.5, Center, c.t.ink(FAINT));
    } else {
        gallery::gallery(c, s, hits, rect(x + 8.0, y + 12.0, w - 12.0, drop_h - 12.0 - 46.0));
        let bar = y + drop_h - 38.0;
        let count = s.files.len();
        let size = file_size(s.sizes.iter().sum());
        let text = format!("{count} file{}, {size}", if count == 1 { "" } else { "s" });
        let mut end = x + w - 10.0;
        if !running {
            end -= button(c, hits, end, bar, "Clear", Hit::ClearFiles) + 8.0;
            end -= button(c, hits, end, bar, "Add files", Hit::AddFiles) + 8.0;
        }
        c.text(&text, rect(x + 16.0, bar, end - x - 16.0, 30.0), Regular, 12.5, Left, c.t.ink(DIM));
    }
    y += drop_h + 12.0;

    // Where files go, and what happened.
    folder_chips(c, s, hits, x, y, &names, &places);
    y += chips_h + 6.0;
    status_line(c, s, hits, rect(x, y, w, 26.0));
}

/// What happened, or what the mouse is on.
pub fn status_line(c: &mut Canvas, s: &State, hits: &mut Hits, status: Rect) {
    match &s.status {
        Status::Idle => {
            if let Hit::File(i) = hits.hover {
                let name = s.files.get(i).and_then(|f| f.file_name()).unwrap_or_default().to_string_lossy();
                c.text(&name, status, Regular, 12.5, Center, c.t.ink(FAINT));
            } else if let Hit::Folder(i) = hits.hover {
                let text = match i {
                    0 => "New files go next to the original files".into(),
                    _ => s.settings.folders.get(i - 1).map(|f| f.display().to_string()).unwrap_or_default(),
                };
                c.text(&text, status, Regular, 12.5, Center, c.t.ink(FAINT));
            } else if s.merge() && s.files.len() > 1 {
                c.text("Drag the files to change their order", status, Regular, 12.5, Center, c.t.ink(FAINT));
            }
        }
        Status::Working { done, total, progress } => {
            let percent = (progress * 100.0) as u32;
            let text = if *total > 1 { format!("{} of {total}  {percent}%", done + 1) } else { format!("{percent}%") };
            c.text(&text, status, Regular, 12.5, Center, c.t.ink(DIM));
        }
        Status::Done(text) => {
            let hover = hits.add(status, Hit::Reveal);
            let ink = if hover { c.t.ink(TEXT) } else { c.t.status(GREEN) };
            c.text(text, status, Regular, 12.5, Center, ink);
        }
        Status::Failed(text) => c.text(text, status, Regular, 12.5, Center, c.t.status(WARM)),
    }
}

/// The size of all files, and how small they get.
fn shrunk_size(c: &mut Canvas, s: &State, r: Rect) {
    let before: u64 = s.sizes.iter().sum();
    let after = match (&s.last, s.expected) {
        (Some(last), _) => last.after,
        (_, Expected::About(bytes)) => bytes,
        _ => return,
    };
    if after * 100 >= before * 99 {
        return;
    }
    let small = format!("{} smaller", less(before, after));
    let long = format!("{} to {}, {small}", file_size(before), file_size(after));
    let text = if c.measure(&long, Regular, 13.0) < r.w { long } else { small };
    if c.measure(&text, Regular, 13.0) < r.w {
        c.text(&text, r, Regular, 13.0, Right, c.t.status(GREEN));
    }
}

/// The second line of Compress: to a quality or to a size, with the slider for it.
fn shrink_options(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let size = s.by_size();
    let choices = [("Quality", !size, Hit::Set(Num::CompressBy, 0)), ("Max size", size, Hit::Set(Num::CompressBy, 1))];
    segmented(c, hits, r.x, r.y + 2.0, &choices);
    let x = r.x + segments_width(c, &choices) + 22.0;
    let right = r.x + r.w;
    let track = rect(x, r.y + 15.0, (right - 84.0 - x).max(40.0), 4.0);
    if size {
        let goal = options::Control::Goal;
        let stops = s.stops(goal);
        if stops.is_empty() {
            let hint = rect(x, r.y, right - x, r.h);
            return c.text("Add a file to choose its size", hint, Regular, 12.5, Left, c.t.ink(FAINT));
        }
        panel::slider(c, hits, s, track, &[place_of(&stops, s.goal())], stops.len() as i32 - 1, Knob::Option(goal));
        panel::number(c, hits, s, right, r.y + 5.0, &goal_text(s.goal()), Knob::Option(goal), false);
    } else {
        if s.all_lossless() {
            let hint = rect(x, r.y, right - x, r.h);
            return c.text("Every pixel stays, so the quality has no effect", hint, Regular, 12.5, Left, c.t.ink(FAINT));
        }
        let (value, range, knob) = (s.settings.num(Num::Quality), Num::Quality.range(), Knob::Num(Num::Quality));
        let text = value.to_string();
        let part = (value - range.min) as f32 / (range.max - range.min) as f32;
        panel::slider(c, hits, s, track, &[part], range.steps(), knob);
        panel::number(c, hits, s, right, r.y + 5.0, &text, knob, false);
    }
}

/// The second line of Convert: the quality or the size of the new files, with the slider for it.
fn convert_options(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let size = s.settings.num(Num::ConvertBy) == 1;
    let choices = [("Quality", !size, Hit::Set(Num::ConvertBy, 0)), ("Max size", size, Hit::Set(Num::ConvertBy, 1))];
    segmented(c, hits, r.x, r.y + 2.0, &choices);
    let x = r.x + segments_width(c, &choices) + 22.0;
    let right = r.x + r.w;
    let hint = rect(x, r.y, right - x, r.h);
    let control = if size { options::Control::Limit } else { options::Control::Quality };
    if let Some(reason) = s.bar_reason(control).filter(|_| !s.convert_open()) {
        return c.text(&reason, hint, Regular, 12.5, Left, c.t.ink(FAINT));
    }
    let track = rect(x, r.y + 15.0, (right - 84.0 - x).max(40.0), 4.0);
    if size {
        let goal = options::Control::Goal;
        let stops = s.stops(goal);
        if stops.is_empty() {
            let text = if s.files.is_empty() { "Add a file to choose its size" } else { "Choose the format to choose its size" };
            return c.text(text, hint, Regular, 12.5, Left, c.t.ink(FAINT));
        }
        panel::slider(c, hits, s, track, &[place_of(&stops, s.goal())], stops.len() as i32 - 1, Knob::Option(goal));
        panel::number(c, hits, s, right, r.y + 5.0, &goal_text(s.goal()), Knob::Option(goal), false);
    } else {
        let now = s.value(options::Control::Quality);
        let text = if now == 0 { "100".to_string() } else { now.to_string() };
        let knob = Knob::Option(options::Control::Quality);
        panel::slider(c, hits, s, track, &[quality_place(if now > 0 { now } else { 100 })], QUALITY_STEPS, knob);
        panel::number(c, hits, s, right, r.y + 5.0, &text, knob, false);
    }
}

/// An arrow that points down into a tray. `x` is the middle and `y` the top.
pub fn drop_icon(c: &Canvas, x: f32, y: f32, color: Color) {
    c.lines(&[(x, y), (x, y + 23.0)], 1.8, color);
    c.lines(&[(x - 8.0, y + 15.0), (x, y + 23.0), (x + 8.0, y + 15.0)], 1.8, color);
    let tray = [
        (x - 18.0, y + 22.0),
        (x - 18.0, y + 31.0),
        (x - 17.0, y + 33.5),
        (x - 14.5, y + 34.5),
        (x + 14.5, y + 34.5),
        (x + 17.0, y + 33.5),
        (x + 18.0, y + 31.0),
        (x + 18.0, y + 22.0),
    ];
    c.lines(&tray, 1.8, color);
}

pub fn scroll_bar(c: &Canvas, area: Rect, content: f32, scroll: f32) {
    if content > area.h + 0.5 {
        let size = (area.h * area.h / content).max(16.0);
        let at = area.y + scroll / (content - area.h) * (area.h - size);
        c.fill(rect(area.x + area.w - 5.0, at, 3.0, size), 1.5, c.t.ink(0.20));
    }
}

pub fn menu_background(c: &Canvas, s: &State) {
    let all = rect(0.0, 0.0, c.w, c.h);
    let blurred = s.see_through && s.settings.on(Flag::BlurMenus);
    c.fill(all, 0.0, c.t.base.mix(c.t.ink, 0.035).alpha(if blurred { 0.35 } else { 1.0 }));
}

fn search_field(c: &mut Canvas, s: &State, menu: &Menu, field: Rect, hint: &str) {
    c.icon(glyph::SEARCH, rect(field.x, field.y, 20.0, field.h), 13.0, c.t.ink(DIM));
    let area = rect(field.x + 27.0, field.y, field.w - 27.0, field.h);
    if menu.query.is_empty() {
        c.text(hint, area, Regular, 14.0, Left, c.t.ink(FAINT));
    } else {
        c.text(&menu.query, area, Regular, 14.0, Left, c.t.ink(TEXT));
    }
    if s.caret {
        let caret = area.x + c.measure(&menu.query, Regular, 14.0);
        c.fill(rect(caret, field.y + 9.0, 1.2, 18.0), 0.0, c.t.ink(TEXT));
    }
    c.fill(rect(field.x, HEADER - 5.0, field.w, 1.0), 0.0, c.t.accent);
}

/// Draws the list of installed fonts.
pub fn font_menu(c: &mut Canvas, s: &State, menu: &Menu, hits: &mut Hits) {
    menu_background(c, s);
    search_field(c, s, menu, rect(14.0, 8.0, c.w - 28.0, 36.0), "Search fonts...");
    let names = s.font_rows(menu);
    let area = list_area(MenuKind::Font);
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    for (i, name) in names.iter().enumerate() {
        let y = area.y + i as f32 * ROW - menu.scroll;
        if y + ROW < area.y || y > area.y + area.h {
            continue;
        }
        let r = rect(8.0, y + 1.0, area.w - 16.0, ROW - 2.0);
        hits.add(r, Hit::Row(i));
        if i == menu.selected {
            c.fill(r, 7.0, c.t.ink(0.10));
        }
        let text = rect(r.x + 10.0, r.y, r.w - 40.0, r.h);
        if name.is_empty() {
            c.text(if s.font_for_text { "Segoe UI" } else { "Windows default" }, text, Regular, 14.0, Left, c.t.ink(TEXT));
        } else {
            c.sample(name, name, text, 14.0, c.t.ink(TEXT));
        }
        if (if s.font_for_text { s.text_font() } else { s.settings.font.as_str() }) == **name {
            c.icon(glyph::CHECK, rect(r.x + r.w - 26.0, r.y, 18.0, r.h), 11.0, c.t.ink(TEXT));
        }
    }
    if names.is_empty() {
        c.text("Nothing matches", rect(area.x, area.y, area.w, 60.0), Regular, 13.0, Center, c.t.ink(FAINT));
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area, names.len() as f32 * ROW, menu.scroll);
}

/// Draws the format menu.
pub fn format_menu(c: &mut Canvas, s: &State, menu: &Menu, hits: &mut Hits) {
    menu_background(c, s);
    let line = c.t.ink(0.08);
    let (w, h) = (c.w, c.h);
    let bottom = h - FOOTER;
    let right = RAIL + LIST;

    // Categories.
    for (i, icon) in std::iter::once(glyph::STAR_FULL).chain(Cat::ALL.map(category_icon)).enumerate() {
        let y = 7.0 + i as f32 * 46.0 + if i > 0 { 8.0 } else { 0.0 };
        let r = rect(7.0, y, 36.0, 36.0);
        let selected = menu.tab == i && menu.query.is_empty();
        let enabled = !s.rows_of(menu, i).is_empty();
        let hover = enabled && hits.add(r, Hit::Tab(i));
        if hover && !selected {
            c.fill(r, 7.0, c.t.ink(0.07));
        }
        c.icon(icon, r, 16.0, c.t.ink(if selected { TEXT } else if enabled { DIM } else { 0.18 }));
        if selected {
            c.fill(rect(RAIL - 4.0, y + 6.0, 3.0, 24.0), 1.5, c.t.accent);
        }
    }
    c.fill(rect(8.0, HEADER, RAIL - 16.0, 1.0), 0.0, line);
    c.fill(rect(RAIL, 0.0, 1.0, bottom), 0.0, line);
    c.fill(rect(right, 0.0, 1.0, bottom), 0.0, line);
    c.fill(rect(0.0, bottom, w, 1.0), 0.0, line);

    search_field(c, s, menu, rect(RAIL + 14.0, 8.0, LIST - 28.0, 36.0), "Search formats...");

    // Rows.
    let rows = s.rows(menu);
    let area = list_area(menu.kind);
    let source = s.source();
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    for (i, fmt) in rows.iter().enumerate() {
        let y = area.y + i as f32 * ROW - menu.scroll;
        if y + ROW < area.y || y > area.y + area.h {
            continue;
        }
        let r = rect(area.x + 8.0, y + 1.0, area.w - 16.0, ROW - 2.0);
        hits.add(r, Hit::Row(i));
        if i == menu.selected {
            c.fill(r, 7.0, c.t.ink(0.10));
        }
        c.icon(category_icon(fmt.cat), rect(r.x + 8.0, r.y, 20.0, r.h), 14.0, c.t.ink(DIM));
        c.text(fmt.name, rect(r.x + 38.0, r.y, 90.0, r.h), Medium, 14.0, Left, c.t.ink(TEXT));
        let name_w = c.measure(fmt.name, Medium, 14.0);
        let chosen = if menu.kind == MenuKind::Source { source } else { s.target };
        if chosen == Some(*fmt) {
            c.icon(glyph::CHECK, rect(r.x + 44.0 + name_w, r.y, 18.0, r.h), 11.0, c.t.ink(TEXT));
        }
        let mut x = r.x + r.w - 8.0;
        let keys = s.settings.keys.get(Action::PickRow);
        if i < 9 && keys.key != 0 {
            let combo = crate::keys::Combo { key: keys.key + i as u16, ..keys }.name();
            let wide = (c.measure(&combo, Regular, 11.5) + 10.0).clamp(44.0, 66.0);
            let badge = rect(x - wide, r.y + 7.0, wide, 22.0);
            c.fill(badge, 5.0, c.t.ink(0.07));
            c.text(&combo, badge, Regular, 11.5, Center, c.t.ink(DIM));
        }
        x -= 72.0;
        let star = rect(x, r.y + 6.0, 24.0, 24.0);
        let favorite = s.is_favorite(fmt);
        if favorite || i == menu.selected {
            hits.add(star, Hit::Star(i));
            let icon = if favorite { glyph::STAR_FULL } else { glyph::STAR };
            c.icon(icon, star, 12.0, if favorite { c.t.status(GOLD) } else { c.t.ink(FAINT) });
        }
        if menu.kind == MenuKind::Target && quality(source, fmt).0 == Quality::Lossy {
            c.text("lossy", rect(x - 48.0, r.y, 44.0, r.h), Regular, 11.5, Right, c.t.ink(FAINT));
        }
    }
    if rows.is_empty() {
        c.text("Nothing matches", rect(area.x, area.y, area.w, 60.0), Regular, 13.0, Center, c.t.ink(FAINT));
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area, rows.len() as f32 * ROW, menu.scroll);

    details(c, menu, rows.get(menu.selected).copied(), source, rect(right + 16.0, 0.0, w - right - 32.0, bottom));

    // Filter.
    if menu.kind == MenuKind::Target {
        let on = s.settings.on(Flag::Lossless);
        let choices = [("All", !on, Hit::Lossless(false)), ("Lossless", on, Hit::Lossless(true))];
        segmented(c, hits, 12.0, bottom + 10.0, &choices);
    }
    let count = format!("{} format{}", rows.len(), if rows.len() == 1 { "" } else { "s" });
    c.text(&count, rect(w - 160.0, bottom, 144.0, FOOTER), Regular, 12.5, Right, c.t.ink(DIM));
    tip(c, s, hits);
}

/// The right column: what the highlighted format means for this conversion.
fn details(c: &mut Canvas, menu: &Menu, fmt: Option<Fmt>, source: Option<Fmt>, r: Rect) {
    let target = menu.kind == MenuKind::Target;
    let title = if target { "Result" } else { "Format" };
    c.text(title, rect(r.x, 8.0, r.w, 36.0), Regular, 14.0, Left, c.t.ink(TEXT));
    let Some(fmt) = fmt else { return };
    c.text(fmt.name, rect(r.x, 8.0, r.w, 36.0), Medium, 12.5, Right, c.t.ink(DIM));
    c.fill(rect(r.x, HEADER - 5.0, r.w, 1.0), 0.0, c.t.ink(0.08));
    let mut y = HEADER + 10.0;
    let mut item = |c: &mut Canvas, label: &str, text: &str, color: Color| {
        c.text(label, rect(r.x, y, r.w, 18.0), Regular, 11.5, Left, c.t.ink(FAINT));
        let height = c.paragraph_height(text, r.w, 13.0).ceil();
        c.paragraph(text, rect(r.x, y + 19.0, r.w, height + 4.0), 13.0, color);
        y += 19.0 + height + 14.0;
    };
    let ink = c.t.ink(TEXT);
    item(c, "Name", fmt.desc, ink);
    item(c, "Best for", fmt.best_for, ink);
    if target {
        let (level, how) = quality(source, fmt);
        let color = c.t.status(if level == Quality::Lossy { WARM } else { GREEN });
        item(c, "Quality", level.label(), color);
        item(c, "What happens", how, ink);
    }
    let names: Vec<String> = fmt.exts.iter().take(if target { 1 } else { 5 }).map(|e| format!(".{e}")).collect();
    item(c, if target { "Saved as" } else { "Opens" }, &names.join("  "), ink);
}

pub fn segments_width(c: &mut Canvas, items: &[(&str, bool, Hit)]) -> f32 {
    items.iter().map(|(t, ..)| c.measure(t, Regular, 12.5) + 24.0).sum()
}

/// A row of choices where one is active.
pub fn segmented(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, items: &[(&str, bool, Hit)]) {
    let total = segments_width(c, items);
    let radius = small_radius(c);
    c.fill(rect(x, y, total, 30.0), radius, c.t.ink(0.06));
    let mut at = x;
    for (text, active, hit) in items {
        let w = c.measure(text, Regular, 12.5) + 24.0;
        let r = rect(at, y, w, 30.0);
        let hover = hits.add(r, *hit);
        if *active {
            c.fill(r, radius, c.t.accent.alpha(0.42));
        }
        c.text(text, r, Regular, 12.5, Center, c.t.ink(if *active || hover { TEXT } else { DIM }));
        at += w;
    }
}

/// Choices over the whole width. They go on in the next line if there is no room. Returns the height.
pub fn choices(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, items: &[(&str, bool, Hit)]) -> f32 {
    const PAD: f32 = 12.0;
    let radius = small_radius(c);
    let sizes: Vec<f32> = items.iter().map(|i| c.measure(i.0, Regular, 12.5) + PAD).collect();
    let (mut from, mut at) = (0, y);
    while from < items.len() {
        // As few lines as possible, and each one about as full as the others.
        let left: f32 = sizes[from..].iter().sum();
        let goal = left / (left / w).ceil().max(1.0);
        let (mut to, mut used) = (from, 0.0);
        while to < items.len() && (to == from || used + sizes[to] <= w) && (used < goal - 1.0) {
            used += sizes[to];
            to += 1;
        }
        c.fill(rect(x, at, w, 30.0), radius, c.t.ink(0.06));
        let more = (w - used) / (to - from) as f32;
        let mut left = x;
        for i in from..to {
            let (text, active, hit) = items[i];
            let r = rect(left, at, sizes[i] + more, 30.0);
            let hover = hits.add(r, hit);
            if active {
                c.fill(r, radius, c.t.accent.alpha(0.42));
            }
            c.text(text, r, Regular, 12.5, Center, c.t.ink(if active || hover { TEXT } else { DIM }));
            left += r.w;
        }
        from = to;
        at += 34.0;
    }
    at - y - 4.0
}

/// The right side of a settings row.
enum Control {
    Toggle(Flag),
    Choice(Num, &'static [&'static str]),
    Slider(Num),
    Key(Action),
    Colors(Paint, &'static [u32]),
    Folder(Tool),
    Button(String, Hit),
    Text(String),
    /// Text, then a button.
    Both(String, &'static str, Hit),
}

struct Row {
    title: &'static str,
    about: std::borrow::Cow<'static, str>,
    control: Control,
}

fn row(title: &'static str, about: &'static str, control: Control) -> Row {
    Row { title, about: about.into(), control }
}

/// The word on the start button of a tool.
pub fn tool_verb(tool: Tool) -> &'static str {
    match tool {
        Tool::Convert => "Convert",
        Tool::Compress => "Compress",
        Tool::Merge => "Merge",
        Tool::Compare => "Compare",
    }
}

/// The page that shows FFmpeg and LibreOffice.
pub const PROGRAMS: usize = 5;
const SHORTCUTS: usize = 6;
const ABOUT: usize = 7;
pub const PAGES: [(char, &str); 8] = [
    ('\u{E9E9}', "General"),
    ('\u{E790}', "Appearance"),
    (glyph::CONVERT, "Convert"),
    (glyph::COMPRESS, "Compress"),
    (glyph::MERGE, "Merge"),
    (glyph::DOWNLOAD, "Programs"),
    (glyph::KEYBOARD, "Shortcuts"),
    (glyph::INFO, "About"),
];

const BACKGROUNDS: &[u32] = &[0x0B0A10, 0x17171B, 0x0C1A2B, 0x0E1F19, 0x26121C, 0x21160F, 0xE8E4DB, 0xFFFFFF];
const ACCENTS: &[u32] = &[0x7C5CFF, 0x3B82F6, 0x14B8A6, 0x22C55E, 0xEAB308, 0xF97316, 0xEF4444, 0xEC4899];
/// The colors behind the pages of the large preview.
pub const PREVIEWS: &[u32] = &[crate::settings::AUTO, 0x000000, 0x17171B, 0x0C1A2B, 0x0E1F19, 0x26121C, 0x5F6368, 0xE8E4DB, 0xFFFFFF];
const INKS: &[u32] = &[crate::settings::AUTO, 0xF5F1EA, 0xFFD9A0, 0xA8D8FF, 0xB8F0C8, 0xF3B8D8, 0x1B1B22];

fn page_rows(s: &State, page: usize) -> Vec<(&'static str, Vec<Row>)> {
    use Control::*;
    let set = &s.settings;
    match page {
        0 => vec![
            ("Layout", vec![
                row("Sidebar", "New conversion and recent files", Toggle(Flag::Sidebar)),
                row("Details panel", "Preview, options, expected size and file details", Toggle(Flag::Panel)),
                row("Show Compress", "The tool that makes files smaller", Toggle(Flag::Compress)),
                row("Show Merge", "The tool that joins files into one", Toggle(Flag::Merge)),
                row("Show Compare", "The tool that shows two files next to each other", Toggle(Flag::Compare)),
                row("Sidebar width", "Or drag its edge. A double-click resets it", Slider(Num::SideWidth)),
                row("Details width", "Or drag its edge. A double-click resets it", Slider(Num::PanelWidth)),
            ]),
            ("When files are ready", vec![
                row("Open the folder", "Show the new file in Explorer", Toggle(Flag::OpenWhenDone)),
                row("Play a sound", "When a conversion or compression ends", Toggle(Flag::Sound)),
            ]),
            ("Privacy", vec![row("Remove metadata", "Location, camera, author and tags", Toggle(Flag::Strip))]),
            ("Speed", vec![row("Use less CPU", "Half of the threads, so other apps stay fast", Toggle(Flag::Quiet))]),
            ("Recent files", vec![
                row("Remember after closing", "Saves the names on this PC", Toggle(Flag::Remember)),
                row("Recent list", "Removes the list, not the files", Button("Clear".into(), Hit::ClearRecent)),
            ]),
            ("Reset", {
                let ask = |what, first: &str, again: &str| if s.confirm == Some(what) { again.to_string() } else { first.to_string() };
                let reset = ask(Confirm::Reset, "Reset", "Click again to reset");
                let delete = ask(Confirm::Presets, "Delete all", "Click again to delete");
                let presets = match set.presets.len() {
                    0 => Text("No presets".into()),
                    _ => Button(delete, Hit::DeletePresets),
                };
                let count = match set.presets.len() {
                    0 => "Saved options of the tools".into(),
                    1 => "Deletes 1 preset for good".into(),
                    n => format!("Deletes {n} presets for good").into(),
                };
                vec![
                    row("Reset Morphite", "All settings go back to their defaults. Presets stay", Button(reset, Hit::ResetAll)),
                    Row { title: "Presets", about: count, control: presets },
                ]
            }),
        ],
        1 => {
            let mut main = vec![row("Type", "", Choice(Num::Background, &["Color", "Image", "See-through"]))];
            match set.num(Num::Background) {
                1 => {
                    let name = set.image.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                    let label = name.unwrap_or("Choose image".into());
                    main.push(row("Image", "Click to choose a picture", Button(label, Hit::PickImage)));
                    main.push(row("Fit", "", Choice(Num::ImageFit, &["Fill", "Whole", "Stretch"])));
                    main.push(row("Blur", "", Slider(Num::ImageBlur)));
                    main.push(row("Color over image", "Makes text easier to read", Slider(Num::ImageDim)));
                }
                2 => {
                    main.push(row("Effect", "Mica shows the wallpaper only", Choice(Num::Backdrop, &["Blur", "Mica"])));
                    main.push(row("Color strength", "Lower is more transparent", Slider(Num::Tint)));
                    if !s.see_through {
                        main.push(row("Transparency is off", "Turn on Transparency effects in Windows", Text("".into())));
                    }
                }
                _ => {}
            }
            let mut pattern = vec![row("Style", "", Choice(Num::Pattern, &["None", "Grid", "Dots"]))];
            if set.num(Num::Pattern) > 0 {
                pattern.push(row("Strength", "", Slider(Num::PatternStrength)));
            }
            let mut large = vec![
                row("Color behind it", "A is automatic", Colors(Paint::Preview, PREVIEWS)),
                row("Opacity of the color", "Lower values show the window behind it", Slider(Num::PreviewOpacity)),
            ];
            if set.num(Num::PreviewOpacity) < 100 {
                large.push(row("Blur of the window", "", Slider(Num::PreviewBlur)));
            }
            let font = if set.font.is_empty() { "Windows default".into() } else { set.font.clone() };
            vec![
            ("Colors", vec![
                row("Background", "", Colors(Paint::Background, BACKGROUNDS)),
                row("Convert accent", "The color of Convert", Colors(Paint::Accent, ACCENTS)),
                row("Compress accent", "The color of Compress", Colors(Paint::Compress, ACCENTS)),
                row("Merge accent", "The color of Merge", Colors(Paint::Merge, ACCENTS)),
                row("Compare accent", "The color of Compare", Colors(Paint::Compare, ACCENTS)),
                row("Text", "A is automatic", Colors(Paint::Text, INKS)),
            ]),
            ("Background", main),
            ("Pattern", pattern),
            ("Large preview", large),
            ("Panels", vec![
                row("Opacity", "Lower values show more background", Slider(Num::PanelOpacity)),
                row("Round corners", "", Slider(Num::Radius)),
                row("Borders", "Thin lines around panels", Toggle(Flag::Borders)),
            ]),
            ("Menus", vec![row("Blur behind menus", "Needs Windows transparency effects", Toggle(Flag::BlurMenus))]),
                ("Text", vec![
                    row("Font", "Any font installed on this PC", Button(font, Hit::Fonts)),
                    row("Size", "", Slider(Num::TextSize)),
                    row("Weight", "", Choice(Num::Weight, &["Light", "Normal", "Strong"])),
                ]),
                ("Zoom", vec![row("Interface size", "Changes when you let the slider go", Slider(Num::Zoom))]),
            ]
        }
        2 => vec![
            ("Formats", vec![
                row("Lossless formats only", "Hides formats that lose data", Toggle(Flag::Lossless)),
                row("Word, Excel and PowerPoint files", office_note(set), Choice(Num::Office, &["LibreOffice", "Microsoft Office"])),
            ]),
            ("Start", vec![
                row("Ask for the format", "Open the format menu when you add files", Toggle(Flag::AskTarget)),
                row("Convert at once", "Start as soon as you choose the format", Toggle(Flag::AutoStart)),
            ]),
            ("New files", vec![row("Save converted files to", "", Folder(Tool::Convert))]),
        ],
        3 => vec![
            ("Compress to", vec![
                row("Aim", "Max size keeps each file under a limit", Choice(Num::CompressBy, &["Quality", "Max size"])),
                row("Compression quality", "Lower numbers make smaller files", Slider(Num::Quality)),
            ]),
            ("Method", vec![
                row("JPG", "Optimize keeps every pixel and saves less", Choice(Num::JpgMethod, METHODS[0].choices)),
                row("PNG", "Fewer colors follows the quality", Choice(Num::PngMethod, METHODS[1].choices)),
                row("WebP", "Lossless keeps every pixel", Choice(Num::WebpMethod, METHODS[2].choices)),
                row("Video", "AV1 makes the smallest files and takes the longest", Choice(Num::VideoCodec, METHODS[3].choices)),
            ]),
            ("Start", vec![row("Compress at once", "Start as soon as you add files", Toggle(Flag::CompressStart))]),
            ("New files", vec![
                row("Save compressed files to", "", Folder(Tool::Compress)),
                row("Add \"-small\" to the name", "photo.jpg becomes photo-small.jpg", Toggle(Flag::Suffix)),
            ]),
        ],
        4 => vec![
            ("What it joins", vec![
                row("Pages", "PDFs, pictures and documents become one PDF", Text("PDF".into())),
                row("Videos", "Copied if all videos match, otherwise encoded once", Text("Same format".into())),
                row("Audio", "Copied if all files match, otherwise encoded once", Text("Same format".into())),
            ]),
            ("Order", vec![row("Left to right", "Drag a file, or move the selected one with Alt+Left and Alt+Right", Text("".into()))]),
            ("New files", vec![row("Save merged files to", "Without a name of your own, photo.jpg becomes photo-merged.pdf", Folder(Tool::Merge))]),
        ],
        PROGRAMS => {
            let e = engines();
            let found = |ok: bool| Text(if ok { "Found" } else { "Not found" }.into());
            let office: Vec<&str> =
                [(e.word, "Word"), (e.excel, "Excel"), (e.powerpoint, "PowerPoint")].iter().filter(|o| o.0).map(|o| o.1).collect();
            vec![
                ("Programs that Morphite uses", vec![
                    part_row(s, Part::Ffmpeg, "Video, audio and AVIF", e.ffmpeg),
                    part_row(s, Part::LibreOffice, "Word, Excel and PowerPoint files", e.libreoffice),
                    if office.is_empty() {
                        row("Microsoft Office", "A paid program, so Morphite cannot install it", found(false))
                    } else {
                        row("Microsoft Office", "It can replace LibreOffice, see Convert", Text(office.join(", ")))
                    },
                    row("Microsoft Edge", "Web pages, Markdown and text to PDF", found(e.edge)),
                ]),
                ("Note", vec![row("Tell me what is missing", "A note in the corner of the window", Toggle(Flag::ProgramsNote))]),
                ("Uninstall", vec![row("Uninstall Morphite", "You choose what to delete", Button("Uninstall".into(), Hit::Uninstall))]),
            ]
        }
        SHORTCUTS => {
            let key = |a: Action| {
                let note = s.key_note.as_ref().filter(|n| n.0 == a).map_or(String::new(), |n| n.1.clone());
                Row { title: ACTIONS[a as usize].title, about: note.into(), control: Key(a) }
            };
            let keys = |from: Action, to: Action| ACTIONS[from as usize..=to as usize].iter().map(|a| key(a.action)).collect();
            vec![
                ("Tools", keys(Action::ToolConvert, Action::ToolCompare)),
                ("Files", keys(Action::ChooseFiles, Action::New)),
                ("Format menu", keys(Action::PickRow, Action::NextTab)),
                ("Window", keys(Action::Settings, Action::ZoomReset)),
            ]
        }
        _ => {
            vec![("Morphite", vec![
                row("Version", "MIT license", Text(env!("CARGO_PKG_VERSION").into())),
                row("Design", "Inspired by CapCut (video editor), T3 Code (menus) and Eagle (file view)", Text("".into())),
                row("Privacy", "It goes online only when you click Install for a program", Text("Works offline".into())),
            ])]
        }
    }
}

/// FFmpeg or LibreOffice on the Programs page.
fn part_row(s: &State, part: Part, about: &'static str, found: bool) -> Row {
    let control = match &s.tasks[part as usize] {
        Task::Working { step: step @ "Removing", .. } => Control::Text((*step).into()),
        Task::Working { step, part: done, .. } => Control::Both(task_text(step, *done), "Cancel", Hit::StopPart(part)),
        _ if part.ours(&app_dir()) => {
            let sure = s.confirm == Some(Confirm::Part(part));
            Control::Button(if sure { "Click again to remove" } else { "Remove" }.into(), Hit::RemovePart(part))
        }
        _ if found => Control::Text("Found".into()),
        Task::Failed(_) => Control::Button("Try again".into(), Hit::InstallPart(part)),
        Task::Idle => {
            Control::Both(part.size().into(), "Install", Hit::InstallPart(part))
        }
    };
    let about = if let Task::Failed(e) = &s.tasks[part as usize] { e.clone() } else { about.into() };
    Row { title: part.name(), about: about.into(), control }
}

/// Says when the chosen program is missing and the other one does the work.
fn office_note(set: &crate::settings::Settings) -> &'static str {
    let e = engines();
    let office = e.word || e.excel || e.powerpoint;
    match (set.num(Num::Office), e.libreoffice, office) {
        (0, false, true) => "LibreOffice is not installed, so Office is used",
        (1, true, false) => "Office is not installed, so LibreOffice is used",
        (_, false, false) => "Install LibreOffice on the Programs page first",
        (0, ..) => "Open source, made by The Document Foundation",
        _ => "Uses the Office programs on this PC",
    }
}

const NAV: f32 = 196.0;
const SETTING: f32 = 56.0;
/// The height of a group title on a settings page.
const GROUP: f32 = 38.0;
/// The height of a search result.
pub const FOUND: f32 = 46.0;

/// A settings row that fits the search text.
pub struct Found {
    pub page: usize,
    pub group: &'static str,
    pub title: &'static str,
    /// The distance from the top of the page.
    pub y: f32,
}

/// Other words that people may type for a row.
const ALSO: &[(&str, &str)] = &[
    ("Background", "colour theme dark light"),
    ("Convert accent", "colour theme highlight"),
    ("Text", "colour"),
    ("Type", "colour wallpaper picture transparent blur mica"),
    ("Opacity", "transparency"),
    ("Color behind it", "colour background large preview editor"),
    ("Opacity of the color", "transparency background large preview editor"),
    ("Style", "pattern background"),
    ("Interface size", "scale bigger smaller"),
    ("Sidebar", "hide show"),
    ("Details panel", "hide show preview"),
    ("Remove metadata", "privacy exif gps"),
    ("Save converted files to", "folder output location destination"),
    ("Compress accent", "colour theme highlight"),
    ("Merge accent", "colour theme highlight"),
    ("Show Merge", "hide tool sidebar join combine"),
    ("Pages", "merge join combine pdf"),
    ("Save merged files to", "folder output location destination"),
    ("Compression quality", "smaller size"),
    ("JPG", "method lossless optimize jpegtran"),
    ("PNG", "method lossless optimize colors"),
    ("WebP", "method lossless"),
    ("Video", "method codec h264 h265 hevc av1"),
    ("Save compressed files to", "folder output location destination"),
    ("Show Compress", "hide tool sidebar"),
    ("Use less CPU", "quiet performance threads"),
    ("Play a sound", "notification"),
    ("Recent list", "history"),
    ("Remember after closing", "history recent"),
    ("FFmpeg", "install download"),
    ("LibreOffice", "install download"),
    ("Uninstall Morphite", "delete remove"),
];

/// Finds settings by their title, text, group, page and choices. Titles that fit come first.
pub fn find_rows(s: &State) -> Vec<Found> {
    let query = s.find.text.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return vec![];
    }
    let mut found = vec![];
    for (page, (_, name)) in PAGES.iter().enumerate() {
        let mut y = 10.0;
        for (group, rows) in page_rows(s, page) {
            y += GROUP;
            for item in rows {
                let title = item.title.to_lowercase();
                let also = ALSO.iter().find(|a| a.0 == item.title).map_or("", |a| a.1);
                let choices = if let Control::Choice(_, names) = &item.control { names.join(" ") } else { String::new() };
                let all = format!("{title} {name} {group} {} {also} {choices}", item.about).to_lowercase();
                if words.iter().all(|w| all.contains(w)) {
                    let rank = match () {
                        _ if title.starts_with(&query) => 0,
                        _ if words.iter().all(|w| title.contains(w)) => 1,
                        _ => 2,
                    };
                    found.push((rank, Found { page, group, title: item.title, y }));
                }
                y += SETTING;
            }
            y += 16.0;
        }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

/// The background of a line in the left part of the settings. Returns the color of its text.
fn nav_item(c: &mut Canvas, hits: &mut Hits, r: Rect, chosen: bool, hit: Hit) -> Color {
    let hover = hits.add(r, hit);
    if chosen {
        c.fill(r, small_radius(c), c.t.accent.alpha(0.26));
    } else if hover {
        c.fill(r, small_radius(c), c.t.ink(0.07));
    }
    c.t.ink(if chosen { TEXT } else { DIM + 0.08 })
}

fn find_field(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect) {
    let hover = hits.add(r, Hit::Find);
    c.fill(r, small_radius(c), c.t.ink(if hover || s.find.on { 0.10 } else { 0.06 }));
    c.icon(glyph::SEARCH, rect(r.x + 8.0, r.y, 20.0, r.h), 12.5, c.t.ink(DIM));
    let area = rect(r.x + 36.0, r.y, r.w - 64.0, r.h);
    let text = &s.find.text;
    let used = c.measure(text, Regular, 13.5);
    // A long text shows its end.
    let shift = (used + 2.0 - area.w).max(0.0);
    c.clip(area);
    if text.is_empty() {
        c.text("Search settings", area, Regular, 13.0, Left, c.t.ink(FAINT));
    } else {
        c.text(text, rect(area.x - shift, area.y, used + 4.0, area.h), Regular, 13.5, Left, c.t.ink(TEXT));
    }
    if s.find.on && s.caret && s.edit.is_none() && s.menu.is_none() {
        c.fill(rect(area.x + used - shift, area.y + 8.0, 1.2, 16.0), 0.0, c.t.ink(TEXT));
    }
    c.unclip();
    if !text.is_empty() {
        icon_button(c, hits, rect(r.x + r.w - 28.0, r.y + 4.0, 24.0, 24.0), glyph::REMOVE, 10.0, Hit::FindClear);
    }
}

/// The search results, in the place of the page names.
fn found_list(c: &mut Canvas, s: &mut State, hits: &mut Hits, area: Rect) {
    let found = find_rows(s);
    if found.is_empty() {
        let line = rect(area.x + 17.0, area.y, area.w - 34.0, 34.0);
        return c.text("Nothing found", line, Regular, 13.0, Left, c.t.ink(FAINT));
    }
    let content = found.len() as f32 * FOUND;
    s.find.height = area.h;
    s.find.scroll = s.find.scroll.clamp(0.0, (content - area.h).max(0.0));
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    for (i, f) in found.iter().enumerate() {
        let item = rect(area.x + 9.0, area.y + i as f32 * FOUND - s.find.scroll, area.w - 19.0, FOUND - 3.0);
        if item.y + item.h < area.y || item.y > area.y + area.h {
            continue;
        }
        let ink = nav_item(c, hits, item, i == s.find.selected, Hit::Found(i));
        let (x, w) = (item.x + 36.0, item.w - 42.0);
        c.icon(PAGES[f.page].0, rect(item.x + 8.0, item.y + 3.0, 20.0, 20.0), 13.5, ink);
        c.text(f.title, rect(x, item.y + 3.0, w, 20.0), Regular, 13.0, Left, c.t.ink(TEXT));
        c.text(PAGES[f.page].1, rect(x, item.y + 21.0, w, 17.0), Regular, 11.0, Left, c.t.ink(DIM));
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, area, content, s.find.scroll);
}

fn settings_window(c: &mut Canvas, s: &mut State, hits: &mut Hits) {
    let page = s.page.unwrap_or(0);
    let below = rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT);
    hits.add(below, Hit::CloseSettings);
    let (w, h) = ((c.w - 40.0).min(880.0), (c.h - TITLE_HEIGHT * 2.0).min(620.0));
    let r = rect(((c.w - w) / 2.0).round(), ((c.h - h) / 2.0).round(), w, h);
    hits.add(r, Hit::Modal);
    // Takes the text behind the pop-up away, and keeps the background.
    c.erase(r);
    background(c, s, r);
    c.clip(r);
    c.fill(r, 0.0, BLACK.alpha(0.5));
    c.unclip();
    c.fill(r, c.t.radius, c.t.base.mix(c.t.ink, 0.02).alpha(c.t.panel.max(0.86)));
    c.stroke(r, c.t.radius, c.t.ink(0.14));
    c.fill(rect(r.x + NAV, r.y, 1.0, r.h), 0.0, c.t.ink(0.08));

    find_field(c, s, hits, rect(r.x + 10.0, r.y + 10.0, NAV - 20.0, 32.0));
    let nav = rect(r.x + 1.0, r.y + 54.0, NAV - 1.0, r.h - 58.0);
    if s.find.text.is_empty() {
        let mut y = nav.y;
        let step = ((r.h - 62.0) / PAGES.len() as f32).min(37.0);
        for (i, (icon, name)) in PAGES.iter().enumerate() {
            let item = rect(r.x + 10.0, y, NAV - 20.0, step - 3.0);
            let ink = nav_item(c, hits, item, i == page, Hit::Settings(i));
            c.icon(*icon, rect(item.x + 8.0, y, 20.0, item.h), 14.0, ink);
            c.text(name, rect(item.x + 38.0, y, item.w - 42.0, item.h), Regular, 13.5, Left, ink);
            y += step;
        }
    } else {
        found_list(c, s, hits, nav);
    }

    let (x, inner) = (r.x + NAV + 24.0, r.w - NAV - 48.0);
    let mut at = x;
    for (text, ink) in [("Settings", DIM), ("/", FAINT), (PAGES[page].1, TEXT)] {
        let w = c.measure(text, Medium, 14.0) + 2.0;
        c.text(text, rect(at, r.y + 12.0, w, 30.0), Medium, 14.0, Left, c.t.ink(ink));
        at += w + 8.0;
    }
    icon_button(c, hits, rect(r.x + r.w - 42.0, r.y + 11.0, 32.0, 30.0), glyph::REMOVE, 12.0, Hit::CloseSettings);
    if page != ABOUT && (page != PROGRAMS || !s.settings.on(Flag::ProgramsNote)) {
        let text = "Restore defaults";
        let width = c.measure(text, Regular, 12.5) + 40.0;
        let button = rect(r.x + r.w - 50.0 - width, r.y + 11.0, width, 30.0);
        let hover = hits.add(button, Hit::Restore);
        if hover {
            c.fill(button, small_radius(c), c.t.ink(0.10));
        }
        let ink = c.t.ink(if hover { TEXT } else { DIM });
        c.icon(glyph::UNDO, rect(button.x + 8.0, button.y, 18.0, 30.0), 12.0, ink);
        c.text(text, rect(button.x + 30.0, button.y, width - 32.0, 30.0), Regular, 12.5, Left, ink);
    }
    c.fill(rect(r.x + NAV, r.y + 52.0, r.w - NAV, 1.0), 0.0, c.t.ink(0.08));

    let view = rect(r.x + NAV + 1.0, r.y + 53.0, r.w - NAV - 2.0, r.h - 54.0);
    let groups = page_rows(s, page);
    let rows: usize = groups.iter().map(|g| g.1.len()).sum();
    let content = rows as f32 * SETTING + groups.len() as f32 * (GROUP + 16.0) + 12.0;
    s.page_room = (content - view.h).max(0.0);
    s.page_scroll = s.page_scroll.clamp(0.0, s.page_room);
    c.clip(view);
    hits.range = Some((view.y, view.y + view.h));
    let mut y = view.y + 10.0 - s.page_scroll;
    for (title, rows) in groups {
        c.text(title, rect(x, y, inner, 36.0), Medium, 13.5, Left, c.t.ink(TEXT));
        y += GROUP;
        let card = rect(x, y, inner, rows.len() as f32 * SETTING);
        c.fill(card, c.t.radius, c.t.ink(0.03));
        if c.t.borders {
            c.stroke(card, c.t.radius, c.t.ink(0.10));
        }
        for (i, item) in rows.iter().enumerate() {
            if i > 0 {
                c.fill(rect(x, y, inner, 1.0), 0.0, c.t.ink(0.07));
            }
            if s.find.mark == Some((title, item.title)) {
                c.fill(rect(x, y, inner, SETTING).inset(4.0, 4.0), small_radius(c), c.t.accent.alpha(0.20));
            }
            setting(c, s, hits, rect(x + 16.0, y, inner - 32.0, SETTING), item);
            y += SETTING;
        }
        y += 16.0;
    }
    hits.range = None;
    c.unclip();
    scroll_bar(c, view, content, s.page_scroll);
}

fn setting(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect, item: &Row) {
    let right = r.x + r.w;
    let y = r.y + (r.h - 30.0) / 2.0;
    let before = hits.areas.len();
    let edge;
    match &item.control {
        Control::Toggle(flag) => {
            toggle(c, hits, right, y + 5.0, s.settings.on(*flag), Hit::Toggle(*flag));
            edge = right - 36.0;
        }
        Control::Choice(num, names) => {
            let now = s.settings.num(*num);
            let items: Vec<_> =
                names.iter().enumerate().map(|(i, n)| (*n, now == i as i32, Hit::Set(*num, i as i32))).collect();
            edge = right - segments_width(c, &items);
            segmented(c, hits, edge, y, &items);
        }
        Control::Slider(num) => {
            let range = num.range();
            let value = s.next_zoom.filter(|_| *num == Num::Zoom).unwrap_or(s.settings.num(*num));
            let w = (r.w * 0.36).clamp(90.0, 190.0);
            let track = rect(right - 66.0 - w, y + 13.0, w, 4.0);
            let part = (value - range.min) as f32 / (range.max - range.min) as f32;
            let steps = if range.step > 1 { range.steps() } else { 0 };
            panel::slider(c, hits, s, track, &[part], steps, Knob::Num(*num));
            panel::number(c, hits, s, right, y + 3.0, &range.show(value), Knob::Num(*num), false);
            edge = track.x - 8.0;
        }
        Control::Key(action) => {
            let recording = s.recording == Some(*action);
            let text = if recording { "Press the new keys".into() } else { s.settings.keys.name(*action) };
            let w = (c.measure(&text, Medium, 12.0) + 24.0).max(64.0);
            edge = right - w;
            let r = rect(edge, y + 1.0, w, 28.0);
            let hover = hits.add(r, Hit::Record(*action));
            let fill = if recording { c.t.accent.alpha(0.3) } else { c.t.ink(if hover { 0.14 } else { 0.07 }) };
            c.fill(r, small_radius(c), fill);
            if recording {
                c.stroke(r, small_radius(c), c.t.accent);
            }
            let set = s.settings.keys.get(*action).key != 0;
            let ink = c.t.ink(if recording || hover { TEXT } else if set { DIM + 0.12 } else { FAINT });
            c.text(&text, r, Medium, 12.0, Center, ink);
        }
        Control::Colors(paint, list) => {
            use super::editor::{auto_tile, color_tile, mix_tile};
            let now = s.settings.paint(*paint);
            // A color that is not in the list gets its own tile. The last tile opens the color dialog of Windows.
            let custom = !list.contains(&now);
            const STEP: f32 = 32.0;
            let count = list.len() + custom as usize + 1;
            edge = right - STEP * count as f32 + 6.0;
            let tile = |i: usize| rect(edge + i as f32 * STEP, y + 3.0, STEP - 6.0, 24.0);
            for (i, color) in list.iter().enumerate() {
                let hit = Hit::Paint(*paint, *color);
                if *color == crate::settings::AUTO {
                    auto_tile(c, hits, tile(i), *color == now, hit);
                } else {
                    color_tile(c, hits, tile(i), *color, *color == now, hit);
                }
            }
            if custom {
                color_tile(c, hits, tile(list.len()), now, true, Hit::Paint(*paint, now));
            }
            mix_tile(c, hits, tile(count - 1), Hit::PickPaint(*paint));
        }
        Control::Folder(tool) => {
            let dir = s.settings.dir(*tool);
            let own = dir.is_some();
            let label = dir.as_ref().map_or("Choose".into(), |d| folder_name(d));
            let label: String = if label.chars().count() > 22 { label.chars().take(20).chain("...".chars()).collect() } else { label };
            let items = [("Original folder", !own, Hit::SaveBeside(*tool)), (label.as_str(), own, Hit::SaveFolder(*tool))];
            edge = right - segments_width(c, &items);
            segmented(c, hits, edge, y, &items);
        }
        Control::Button(text, hit) => {
            let w = button(c, hits, right, y, text, *hit);
            edge = right - w;
            if *hit == Hit::Fonts {
                s.font_anchor = rect(edge, y, w, 30.0);
            }
        }
        Control::Both(text, label, hit) => {
            let used = button(c, hits, right, y, label, *hit);
            let w = c.measure(text, Regular, 12.5) + 2.0;
            edge = right - used - 12.0 - w;
            c.text(text, rect(edge, y, w, 30.0), Regular, 12.5, Right, c.t.ink(DIM));
        }
        Control::Text(text) => {
            let w = c.measure(text, Regular, 13.0) + 2.0;
            edge = right - w;
            c.text(text, rect(edge, y, w, 30.0), Regular, 13.0, Right, c.t.ink(DIM));
        }
    }
    // A click on the text of a switch works too.
    if let Control::Toggle(flag) = &item.control {
        hits.areas.truncate(before);
        hits.add(rect(r.x - 16.0, r.y, r.w + 32.0, r.h), Hit::Toggle(*flag));
    }
    let w = edge - r.x - 12.0;
    if item.about.is_empty() {
        c.text(item.title, rect(r.x, r.y, w, r.h), Regular, 13.5, Left, c.t.ink(TEXT));
    } else {
        c.text(item.title, rect(r.x, r.y + 8.0, w, 21.0), Regular, 13.5, Left, c.t.ink(TEXT));
        c.text(&item.about, rect(r.x, r.y + 28.0, w, 19.0), Regular, 11.5, Left, c.t.ink(FAINT + 0.06));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn found(text: &str) -> Vec<&'static str> {
        let mut s = State::new(Settings::default());
        s.find.text = text.into();
        find_rows(&s).iter().map(|f| f.title).collect()
    }

    #[test]
    fn settings_search() {
        assert!(found("").is_empty() && found("  ").is_empty() && found("qqq").is_empty());
        assert_eq!(found("remove meta"), ["Remove metadata"]);
        assert_eq!(found("accent"), ["Convert accent", "Compress accent", "Merge accent", "Compare accent"]);
        // The words can be in the title, the group, the page or the choices.
        assert!(found("color").contains(&"Background"));
        assert!(found("appearance borders").contains(&"Borders"));
        assert!(found("mica").contains(&"Type"));
        assert!(found("exif").contains(&"Remove metadata"));
        // A title that starts with the text comes before one that only has it.
        let side = found("sidebar");
        assert_eq!(side[..2], ["Sidebar", "Sidebar width"]);
    }

    #[test]
    fn extra_words_belong_to_a_row() {
        let s = State::new(Settings::default());
        let titles: Vec<_> = (0..PAGES.len()).flat_map(|p| page_rows(&s, p)).flat_map(|g| g.1).map(|r| r.title).collect();
        for (title, _) in ALSO {
            assert!(titles.contains(title), "{title}");
        }
    }
}
