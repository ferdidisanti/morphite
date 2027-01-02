//! Draws the window and the menus. Each function also records which areas can be clicked.

use super::photo::PhotoDo;
use super::editor::Do;
use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::state::{Choice, Confirm, FOLDER_ACTIONS, Hit, Knob, METHODS, Menu, MenuKind, Phase, Setup, State, Status, Task, ago, folder_name};
use super::{art, panel};
use crate::engine::engines;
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
    pub const DELETE: char = '\u{E74D}';
    pub const SEND: char = '\u{E724}';
    pub const UPLOAD: char = '\u{E898}';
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
/// The top of the buttons and the words in the title bar, which are 28 high.
pub const TITLE_TOP: f32 = (TITLE_HEIGHT - 28.0) / 2.0;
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
    /// A card has another height than the last time, so the window needs one more picture.
    pub again: bool,
    /// The cards of the panel, from the top.
    pub cards: Vec<super::state::Group>,
    /// How far the title of a card that opens is above the panel, because the card before it closes.
    pub lift: f32,
}

impl Hits {
    pub fn new(hover: Hit) -> Self {
        Hits { areas: vec![], hover, range: None, again: false, cards: vec![], lift: 0.0 }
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

/// The corners of a button with text: both ends are half circles.
pub fn round(r: Rect) -> f32 {
    r.h / 2.0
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
pub fn select_box(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, label: Option<&str>, open: bool, hit: Hit) -> Rect {
    let text = label.unwrap_or(if hit == Hit::Source { "Any format" } else { "Choose" });
    let width = c.measure(text, Medium, 15.0) + 44.0;
    let r = rect(x, y, width, 34.0);
    let hover = hits.add(r, hit);
    c.fill(r, small_radius(c), c.t.ink(if open { 0.18 } else if hover { 0.14 } else { 0.085 }));
    let ink = c.t.ink(if label.is_some() { TEXT } else { DIM });
    c.text(text, rect(r.x + 12.0, r.y, r.w - 32.0, r.h), Medium, 15.0, Left, ink);
    c.icon(glyph::CHEVRON, rect(r.x + r.w - 28.0, r.y + 1.0, 18.0, r.h), 9.0, c.t.ink(DIM));
    r
}

/// A button in one color, with a sign before its text.
pub fn color_button(c: &mut Canvas, r: Rect, icon: Option<char>, text: &str, size: f32, fill: Color, ink: Color) {
    c.fill(r, round(r), fill);
    let Some(icon) = icon else { return c.text(text, r, Medium, size, Center, ink) };
    let wide = c.measure(text, Medium, size) + 2.0;
    let x = r.x + ((r.w - wide - 24.0) / 2.0).max(4.0);
    c.icon(icon, rect(x, r.y, 16.0, r.h), size, ink);
    c.text(text, rect(x + 24.0, r.y, wide, r.h), Medium, size, Left, ink);
}

/// The width of a `list_button`.
pub fn list_width(c: &mut Canvas, text: &str) -> f32 {
    if text.is_empty() { 34.0 } else { c.measure(text, Medium, 12.5) + 33.0 + LIST_END }
}

/// The space between the words of such a button and its right end.
pub const LIST_END: f32 = 13.0;

/// A button for the list of files: a sign, and words if there is room for them.
pub fn list_button(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, icon: char, text: &str, hit: Hit) -> f32 {
    let r = rect(x, y, list_width(c, text), 30.0);
    let hover = hits.add(r, hit);
    if hit == Hit::Modal {
        c.stroke(r, round(r), c.t.ink(0.10));
        let ink = c.t.ink(FAINT);
        c.icon(icon, if text.is_empty() { r } else { rect(r.x + 12.0, r.y, 16.0, r.h) }, 13.0, ink);
        c.text(text, rect(r.x + 33.0, r.y, r.w - 34.0, r.h), Medium, 12.5, Left, ink);
        return r.w;
    }
    let warm = c.ease_on(("list", hit), hover);
    // The one that takes files away warns with its color.
    let away = hit == Hit::ClearFiles;
    let main = matches!(hit, Hit::Options | Hit::Large(_));
    let tint = if away { c.t.status(WARM) } else { c.t.accent.alpha(1.0) };
    c.fill(r, round(r), if main { tint.alpha(0.24 + 0.16 * warm) } else { tint.alpha(0.18 * warm) });
    if !main {
        c.stroke(r, round(r), c.t.ink(0.16).blend(tint.alpha(0.6), warm));
    }
    let ink = c.t.ink(if main { TEXT } else { DIM + (TEXT - DIM) * warm });
    let sign = if main { c.t.ink(TEXT) } else { ink.blend(tint, warm) };
    if text.is_empty() {
        c.icon(icon, r, 13.0, sign);
    } else {
        c.icon(icon, rect(r.x + 12.0, r.y, 16.0, r.h), 13.0, sign);
        c.text(text, rect(r.x + 33.0, r.y, r.w - 34.0, r.h), Medium, 12.5, Left, ink);
    }
    r.w
}

/// A button with text. Returns its width.
pub fn button(c: &mut Canvas, hits: &mut Hits, right: f32, y: f32, text: &str, hit: Hit) -> f32 {
    let w = (c.measure(text, Regular, 12.5) + 26.0).min(240.0);
    let r = rect(right - w, y, w, 30.0);
    let hover = hits.add(r, hit);
    let warm = c.ease_on(("button", hit), hover);
    c.fill(r, round(r), c.t.ink(0.08 + 0.07 * warm));
    c.text(text, r.inset(10.0, 0.0), Regular, 12.5, Center, c.t.ink(TEXT));
    w
}

pub fn toggle(c: &mut Canvas, hits: &mut Hits, right: f32, y: f32, on: bool, hit: Hit) {
    let r = rect(right - 36.0, y, 36.0, 20.0);
    let hover = hits.add(r.inset(-6.0, -6.0), hit);
    let part = c.ease_on(("toggle", hit), on);
    c.fill(r, 10.0, c.t.ink(if hover { 0.26 } else { 0.18 }).blend(c.t.accent, part));
    let knob = WHITE.alpha(0.85 + 0.15 * part);
    c.circle(r.x + 10.0 + 16.0 * part, y + 10.0, if hover { 7.5 } else { 7.0 }, knob);
}

/// The menu of the large preview: the color behind the file, and how much of the window shows through it.
pub fn look_menu(c: &mut Canvas, s: &mut State, hits: &mut Hits, button: Rect) {
    hits.add(rect(0.0, TITLE_HEIGHT, c.w, c.h - TITLE_HEIGHT), Hit::LookMenu(false));
    let mut rows = vec![row("Opacity of the color", "", Control::Slider(Num::PreviewOpacity))];
    // Behind a solid color there is nothing to blur.
    if s.settings.num(Num::PreviewOpacity) < 100 {
        rows.push(row("Blur of the window", "", Control::Slider(Num::PreviewBlur)));
    }
    const LINE: f32 = 50.0;
    let tiles = super::editor::backdrops_height(s);
    let colors = 40.0 + tiles + 14.0;
    let w = (c.w - 24.0).min(420.0);
    let x = (button.x + button.w - w).max(12.0);
    let r = rect(x, TITLE_HEIGHT + 4.0, w, 44.0 + colors + LINE * rows.len() as f32 + 12.0);
    hits.add(r, Hit::Modal);
    for i in 1..=4 {
        let d = i as f32 * 2.0;
        c.fill(rect(r.x - d, r.y - d + 3.0, r.w + d * 2.0, r.h + d * 2.0), c.t.radius + d, BLACK.alpha(0.07));
    }
    c.fill(r, c.t.radius, c.t.base.mix(c.t.ink, 0.035).alpha(1.0));
    c.stroke(r, c.t.radius, c.t.ink(0.14));
    c.text("Large preview", rect(r.x + 16.0, r.y + 6.0, r.w - 60.0, 34.0), Medium, 13.5, Left, c.t.ink(TEXT));
    icon_button(c, hits, rect(r.x + r.w - 40.0, r.y + 8.0, 30.0, 30.0), glyph::REMOVE, 11.0, Hit::LookMenu(false));
    let card = rect(r.x + 12.0, r.y + 44.0, r.w - 24.0, r.h - 56.0);
    c.fill(card, c.t.radius, c.t.ink(0.03));
    if c.t.borders {
        c.stroke(card, c.t.radius, c.t.ink(0.10));
    }
    let (x, w) = (card.x + 14.0, card.w - 28.0);
    c.text("Color behind it", rect(x, card.y + 5.0, w, 30.0), Regular, 13.5, Left, c.t.ink(TEXT));
    super::editor::backdrops(c, s, hits, x, card.y + 40.0, w);
    let mut y = card.y + colors;
    for item in &rows {
        c.fill(rect(card.x, y, card.w, 1.0), 0.0, c.t.ink(0.07));
        setting(c, s, hits, rect(x, y, w, LINE), item);
        y += LINE;
    }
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
    super::home::center(c, s, hits, rect(side, 0.0, right - side, c.h));
    s.panel_area = Rect::default();
    if details {
        let covered = if note_h > 0.0 { note_h + 20.0 } else { 0.0 };
        let area = rect(right, 0.0, panel_w, c.h);
        panel::details_panel(c, s, hits, area, covered);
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
        if !s.compare() {
            layout_button(c, hits, rect(x - 44.0, TITLE_TOP, 36.0, 28.0), true, s.editor.options.w > 0.0, Hit::Do(Do::Options));
            end -= 40.0;
        }
        // The options have the buttons of the window. This one belongs to the document.
        if s.editor.options.w > 0.0 {
            end = s.editor.options.x;
            if bare {
                c.t.ink = panel::preview_ink(c, s);
            }
        }
        // The others have the button that goes back to the files.
        if s.compare() {
            icon_button(c, hits, rect(end - 44.0, TITLE_TOP, 36.0, 28.0), glyph::REMOVE, 12.0, Hit::Large(false));
        }
    } else if s.page.is_none() {
        layout_button(c, hits, rect(x - 44.0, TITLE_TOP, 36.0, 28.0), true, details, Hit::Toggle(Flag::Panel));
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
        Hit::ResetGroup(_) => ("Reset these options", None),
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
        Hit::Reveal => ("Show the last new file in its folder", None),
        Hit::Toggle(Flag::MergeMute) if s.settings.on(Flag::MergeMute) => ("Give the video its sound back", None),
        Hit::Toggle(Flag::MergeMute) => ("Mute the whole video", None),
        Hit::Toggle(Flag::Sidebar) if s.side_w > 0.0 => ("Hide the sidebar", Some(Action::Sidebar)),
        Hit::Toggle(Flag::Sidebar) => ("Show the sidebar", Some(Action::Sidebar)),
        Hit::Toggle(Flag::Panel) if s.details_shown => ("Hide the details", Some(Action::Details)),
        Hit::Toggle(Flag::Panel) => ("Show the details", Some(Action::Details)),
        Hit::AddFiles if !s.files.is_empty() => ("Upload more files to the list", Some(Action::ChooseFiles)),
        Hit::ClearFiles => ("Empty the list. The files stay on your PC", None),
        Hit::Options if s.pdf() => ("Draw and write on the pages, and change all options", None),
        Hit::Options if s.merge() => ("Open the timeline, and change all options", None),
        Hit::Options => ("See before and after, and change all options", None),
        Hit::Photo(PhotoDo::Undo(false)) => ("Undo  (Ctrl+Z)", None),
        Hit::Photo(PhotoDo::Undo(true)) => ("Redo  (Ctrl+Y)", None),
        Hit::LookZoom(0) if s.photo() => ("Show the whole picture", None),
        Hit::Step(-1) => ("Previous file", Some(Action::Previous)),
        Hit::Step(_) => ("Next file", Some(Action::Next)),
        Hit::AddFolder => ("Add a folder for new files", None),
        Hit::Forget(_) | Hit::RemoveFile(_) => ("Take off the list", None),
        Hit::Start if s.can_start() => (tool_verb(s.tool), Some(Action::Convert)),
        Hit::Turn(_) => ("Turn right", None),
        Hit::Do(what) => return super::editor::tip(s, what),
        Hit::Rename(_) | Hit::Edit(Knob::Name, _) => ("Change the name of the new file", None),
        Hit::LookMenu(_) if s.look_menu => ("Close", None),
        Hit::LookMenu(_) => ("Preview settings", None),
        Hit::Large(false) => ("Close the preview", None),
        Hit::Play if s.playing.is_some() || s.studio() && s.studio.playing => ("Stop", Some(Action::Play)),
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
    c.fill(r, round(r), fill);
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
        (Phase::Choose, false) => ("Install Morphite", "It converts, compresses, compares and edits files on this PC."),
        (Phase::Choose, true) => ("Uninstall Morphite", "Choose what to delete. This cannot be undone."),
        (Phase::Working(..), false) => ("Installing Morphite", "Programs are downloaded from their makers and checked."),
        (Phase::Working(..), true) => ("Uninstalling Morphite", ""),
        (Phase::Done, false) => ("Morphite is ready", "You find it in the Start menu."),
        (Phase::Done, true) if setup.on(Choice::Program) => ("Morphite is uninstalled", "The files that you made are still there."),
        (Phase::Done, true) => ("Done", "Morphite itself is still installed."),
        (Phase::Failed(_), false) => ("Morphite is not installed", ""),
        (Phase::Failed(_), true) => ("Some things are still there", ""),
    };
    let accent = c.t.accent;
    c.shade(rect(0.0, 0.0, c.w, SETUP_TOP), 0.0, accent.alpha(0.20), accent.alpha(0.0));
    art::logo(c, rect(x + 2.0, 38.0, 60.0, 60.0));
    let (tx, tw) = (x + 80.0, w - 80.0);
    let top = if about.is_empty() { 51.0 } else { 40.0 };
    c.text(title, rect(tx, top, tw, 34.0), Medium, 22.0, Left, c.t.ink(TEXT));
    c.text(about, rect(tx, 74.0, tw, 22.0), Regular, 13.0, Left, c.t.ink(DIM));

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

fn sidebar(c: &mut Canvas, s: &mut State, hits: &mut Hits, width: f32) {
    if width > 0.0 {
        let color = c.t.base.mix(if c.t.dark() { BLACK } else { c.t.ink }, if c.t.dark() { 0.25 } else { 0.04 });
        c.fill(rect(0.0, 0.0, width, c.h), 0.0, color.alpha(c.t.panel));
        if c.t.borders {
            c.fill(rect(width - 1.0, 0.0, 1.0, c.h), 0.0, c.t.ink(0.09));
        }
        c.text("Morphite", rect(52.0, TITLE_TOP, width - 60.0, 28.0), Medium, 14.5, Left, c.t.ink(TEXT));
        tool_lists(c, s, hits, TITLE_HEIGHT + 12.0, width);
    }
    layout_button(c, hits, rect(8.0, TITLE_TOP, 34.0, 28.0), false, width > 0.0, Hit::Toggle(Flag::Sidebar));
    let y = c.h - 42.0;
    if width > 0.0 {
        icon_button(c, hits, rect(width - 42.0, y, 34.0, 30.0), glyph::FOLDER, 15.0, Hit::OpenFolder);
        let r = rect(8.0, y, (c.measure("Settings", Regular, 13.0) + 48.0).min(width - 56.0), 30.0);
        let hover = hits.add(r, Hit::Settings(0));
        c.fill(r, small_radius(c), c.t.ink(0.10 * c.ease_on("settings", hover)));
        let ink = c.t.ink(if hover { TEXT } else { DIM });
        c.icon(glyph::SETTINGS, rect(r.x, r.y, 34.0, r.h), 15.0, ink);
        c.text("Settings", rect(r.x + 36.0, r.y, r.w - 38.0, r.h), Regular, 13.0, Left, ink);
    } else {
        // Without the sidebar, the button is next to the one that brings it back.
        icon_button(c, hits, rect(44.0, TITLE_TOP, 32.0, 28.0), glyph::SETTINGS, 14.0, Hit::Settings(0));
    }
}

/// The height of a tool in the sidebar.
const TOOL_ROW: f32 = 54.0;
/// The height of the line between two groups of tools.
const SPLIT: f32 = 13.0;

/// Each tool with the files it made last. A list can fold away, and each file can leave it.
fn tool_lists(c: &mut Canvas, s: &mut State, hits: &mut Hits, top: f32, width: f32) {
    let tools: Vec<(Tool, Option<Flag>)> = super::home::shown_tools(s).into_iter().map(|t| (t, super::state::fold_flag(t))).collect();
    let tools = &tools[..];
    let count = |s: &State, tool: Tool| s.recent.iter().filter(|r| r.tool == tool).count();
    // A list stays folded until it has a file.
    let open = |s: &State, tool: Tool, flag: Option<Flag>| flag.is_some_and(|f| !s.settings.on(f)) && count(s, tool) > 0;
    // A line stands between two groups.
    let line = |i: usize| i > 0 && art::tool_group(tools[i].0) != art::tool_group(tools[i - 1].0);
    let rows: f32 = tools.iter().map(|t| TOOL_ROW + 4.0 + if open(s, t.0, t.1) { count(s, t.0) as f32 * 30.0 + 8.0 } else { 0.0 }).sum();
    let content = rows + (0..tools.len()).filter(|i| line(*i)).count() as f32 * SPLIT;
    let list = rect(0.0, top, width, (c.h - 52.0 - top).max(0.0));
    s.side_room = (content - list.h).max(0.0);
    s.side_scroll = s.side_scroll.clamp(0.0, s.side_room);
    c.clip(list);
    hits.range = Some((list.y, list.y + list.h));
    let mut y = top - s.side_scroll;
    for (i, &(tool, flag)) in tools.iter().enumerate() {
        if line(i) {
            c.fill(rect(16.0, (y + SPLIT / 2.0 - 2.5).round(), width - 32.0, 1.0), 0.0, c.t.ink(0.09));
            y += SPLIT;
        }
        let chosen = s.tool == tool;
        let over = matches!(hits.hover, Hit::Tool(t) | Hit::Fold(t) | Hit::ClearTool(t) if t == tool);
        let r = rect(8.0, y, width - 16.0, TOOL_ROW);
        hits.add(r, Hit::Tool(tool));
        let warm = c.ease_on(("tool", tool), over);
        let on = c.ease_on(("chosen", tool), chosen);
        let color = art::tool_color(s, tool);
        c.fill(r, small_radius(c) + 2.0, c.t.ink(0.07 * warm * (1.0 - on)));
        c.fill(r, small_radius(c) + 2.0, color.alpha(0.20 * on));
        c.fill(rect(r.x, r.y + TOOL_ROW / 2.0 - 13.0 * on, 3.0, 26.0 * on), 1.5, color.alpha(on));
        // While files are in work, the other tools wait.
        let waits = !chosen && s.running.is_some();
        let tile = if waits { color.mix(c.t.base, 0.6) } else { color };
        art::badge(c, rect(r.x + 11.0, r.y + 11.0, 32.0, 32.0), tool, tile, warm);
        let fold = rect(width - 38.0, y + 15.0, 24.0, 24.0);
        let clear = rect(fold.x - 26.0, fold.y, 24.0, 24.0);
        let has = count(s, tool) > 0;
        let end = if has && over { clear.x } else if has { fold.x } else { r.x + r.w - 4.0 };
        let left = r.x + 54.0;
        c.text(art::tool_name(tool), rect(left, r.y + 8.0, end - left, 21.0), Medium, 13.5, Left, c.t.ink(if waits { FAINT } else { TEXT }));
        c.text(art::tool_about(tool), rect(left, r.y + 27.0, end - left, 18.0), Regular, 11.5, Left, c.t.ink(if waits { 0.28 } else { FAINT + 0.08 }));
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
        y += TOOL_ROW + 4.0;
        if !open(s, tool, flag) {
            continue;
        }
        for (i, r) in s.recent.iter().enumerate().filter(|r| r.1.tool == tool) {
            let name = r.path.file_name().unwrap_or_default().to_string_lossy();
            let format = detect(&r.path);
            let icon = format.map_or('\u{E8A5}', |f| category_icon(f.cat));
            let tint = format.map(|f| art::category_color(f.cat));
            let cross = rect(width - 36.0, y + 3.0, 24.0, 24.0);
            // The cross takes the place of the time while the mouse is on the row.
            let over = matches!(hits.hover, Hit::Recent(n) | Hit::Forget(n) if n == i);
            let time = if over { String::new() } else { ago(r.time) };
            let row = if over { width - 26.0 } else { width };
            if over {
                c.fill(rect(20.0, y, width - 28.0, 30.0), small_radius(c), c.t.ink(0.07));
            }
            side_row(c, hits, &mut y, 20.0, row, icon, tint, &name, &time, DIM, Hit::Recent(i));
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
    tint: Option<Color>,
    text: &str,
    note: &str,
    strength: f32,
    hit: Hit,
) {
    let r = rect(left, *y, width - 8.0 - left, 30.0);
    if hits.add(r, hit) && !matches!(hit, Hit::Recent(_)) {
        c.fill(r, small_radius(c), c.t.ink(0.07));
    }
    c.icon(icon, rect(r.x + 7.0, r.y, 20.0, r.h), 13.0, tint.unwrap_or(c.t.ink(strength)));
    let note_w = if note.is_empty() { 0.0 } else { c.measure(note, Regular, 11.5) + 8.0 };
    c.text(text, rect(r.x + 34.0, r.y, r.w - 42.0 - note_w, r.h), Regular, 13.0, Left, c.t.ink(strength));
    c.text(note, rect(r.x + r.w - 8.0 - note_w, r.y, note_w, r.h), Regular, 11.5, Right, c.t.ink(FAINT));
    *y += 30.0;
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
        let color = if i == 0 { GOLD } else { art::category_color(Cat::ALL[i - 1]) };
        let on = c.ease_on(("category", i), selected);
        c.fill(r, 7.0, color.alpha(0.20 * on));
        let ink = c.t.ink(if enabled { DIM } else { 0.18 });
        c.icon(icon, r, 16.0, if selected || hover { c.t.status(color) } else { ink });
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
        let tile = rect(r.x + 6.0, r.y + (r.h - 24.0) / 2.0, 24.0, 24.0);
        let color = art::category_color(fmt.cat);
        c.fill(tile, 6.0, color.alpha(0.18));
        c.icon(category_icon(fmt.cat), tile, 12.5, c.t.status(color));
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
        let color = c.t.status(if level == Quality::Lossy { GOLD } else { GREEN });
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
    segments(c, hits, x, y, 30.0, items);
}

/// The same with another height.
pub fn segments(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, h: f32, items: &[(&str, bool, Hit)]) {
    let total = segments_width(c, items);
    let radius = small_radius(c);
    c.fill(rect(x, y, total, h), radius, c.t.ink(0.06));
    let mut at = x;
    for (text, active, hit) in items {
        let w = c.measure(text, Regular, 12.5) + 24.0;
        let r = rect(at, y, w, h);
        let hover = hits.add(r, *hit);
        let on = c.ease_on(("choice", hit), *active);
        pill(c, r, radius, on, hover);
        c.text(text, r, Regular, 12.5, Center, c.t.ink(if *active || hover { TEXT } else { DIM + 0.06 }));
        at += w;
    }
}

/// The ground of the chosen one among some choices. It keeps a small space to the ground of all of them.
pub fn pill(c: &Canvas, r: Rect, radius: f32, on: f32, hover: bool) {
    let r = r.inset(2.5, 2.5);
    let radius = (radius - 2.0).max(0.0);
    if hover && on < 1.0 {
        c.fill(r, radius, c.t.ink(0.06 * (1.0 - on)));
    }
    c.fill(r, radius, c.t.accent.alpha(0.42 * on));
}

/// Choices over the whole width. They go on in the next line if there is no room. Returns the height.
pub fn choices(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, items: &[(&str, bool, Hit)]) -> f32 {
    const PAD: f32 = 16.0;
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
        c.fill(rect(x, at, w, 32.0), radius, c.t.ink(0.06));
        let more = (w - used) / (to - from) as f32;
        let mut left = x;
        for i in from..to {
            let (text, active, hit) = items[i];
            let r = rect(left, at, sizes[i] + more, 32.0);
            let hover = hits.add(r, hit);
            let on = c.ease_on(("choice", hit), active);
            pill(c, r, radius, on, hover);
            c.text(text, r, Regular, 12.5, Center, c.t.ink(if active || hover { TEXT } else { DIM + 0.06 }));
            left += r.w;
        }
        from = to;
        at += 36.0;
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
    /// A small window with parts to click.
    Window,
    /// Small windows in the colors of the backgrounds.
    Themes,
    /// The top of the page of a tool.
    Top(Tool),
    About,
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

/// The first card on the page of a tool. It has no title.
fn hero(tool: Tool) -> (&'static str, Vec<Row>) {
    ("", vec![row("", "", Control::Top(tool))])
}

impl Row {
    fn height(&self) -> f32 {
        match self.control {
            Control::Window => 196.0,
            Control::Themes => 44.0 + 2.0 * (THEME + 8.0) + 8.0,
            Control::Top(_) => 92.0,
            Control::About => 116.0,
            _ => SETTING,
        }
    }
}

/// The height of the title above a group.
fn group_height(title: &str) -> f32 {
    if title.is_empty() { 6.0 } else { GROUP }
}

/// The word on the start button of a tool.
pub fn tool_verb(tool: Tool) -> &'static str {
    art::tool_name(tool)
}

/// The page that shows FFmpeg and LibreOffice.
pub const PROGRAMS: usize = 10;
pub const SHORTCUTS: usize = 11;
const ABOUT: usize = 12;
pub const PAGES: [(char, &str); 13] = [
    ('\u{E9E9}', "General"),
    ('\u{E790}', "Appearance"),
    (glyph::CONVERT, "Convert"),
    (glyph::COMPRESS, "Compress"),
    (glyph::MERGE, "PDF Maker"),
    ('\u{E714}', "GIF Maker"),
    ('\u{E8D2}', "ASCII Maker"),
    ('\u{E7A8}', "Image Editor"),
    ('\u{E714}', "Video Editor"),
    ('\u{E8D6}', "Audio Editor"),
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
                row("Window", "Click a part to show or hide it", Window),
                row("Sidebar", "The tools and the recent files", Toggle(Flag::Sidebar)),
                row("Details panel", "Preview, hidden info, expected size and file details", Toggle(Flag::Panel)),
                row("Show Convert", "The tool that changes the format", Toggle(Flag::Convert)),
                row("Show Compress", "The tool that makes files smaller", Toggle(Flag::Compress)),
                row("Show Compare", "The tool that shows two files next to each other", Toggle(Flag::Compare)),
                row("Show PDF Maker", "The tool that makes one PDF from many files", Toggle(Flag::Pdf)),
                row("Show GIF Maker", "The tool that makes GIFs from videos and pictures", Toggle(Flag::Gif)),
                row("Show ASCII Maker", "The tool that draws pictures with letters", Toggle(Flag::Ascii)),
                row("Show Image Editor", "The tool that crops pictures and changes their colors", Toggle(Flag::Photo)),
                row("Show Video Editor", "The tool that cuts and joins videos", Toggle(Flag::Video)),
                row("Show Audio Editor", "The tool that cuts and joins sounds", Toggle(Flag::Audio)),
                row("Sidebar width", "Or drag its edge. A double-click resets it", Slider(Num::SideWidth)),
                row("Details width", "Or drag its edge. A double-click resets it", Slider(Num::PanelWidth)),
            ]),
            ("When files are ready", vec![
                row("Open the folder", "Show the new file in Explorer", Toggle(Flag::OpenWhenDone)),
                row("Play a sound", "When the work of a tool ends", Toggle(Flag::Sound)),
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
                row("Background", "", Themes),
                row("Convert accent", "The color of Convert", Colors(Paint::Accent, ACCENTS)),
                row("Compress accent", "The color of Compress", Colors(Paint::Compress, ACCENTS)),
                row("Compare accent", "The color of Compare", Colors(Paint::Compare, ACCENTS)),
                row("PDF Maker accent", "The color of PDF Maker", Colors(Paint::Pdf, ACCENTS)),
                row("GIF Maker accent", "The color of GIF Maker", Colors(Paint::Gif, ACCENTS)),
                row("ASCII Maker accent", "The color of ASCII Maker", Colors(Paint::Ascii, ACCENTS)),
                row("Image Editor accent", "The color of Image Editor", Colors(Paint::Photo, ACCENTS)),
                row("Video Editor accent", "The color of Video Editor", Colors(Paint::Video, ACCENTS)),
                row("Audio Editor accent", "The color of Audio Editor", Colors(Paint::Audio, ACCENTS)),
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
            ("Motion", vec![row("Smooth motion", "Buttons and drawings move. It follows Windows if you turned its animations off", Toggle(Flag::Motion))]),
                ("Text", vec![
                    row("Font", "Any font installed on this PC", Button(font, Hit::Fonts)),
                    row("Size", "", Slider(Num::TextSize)),
                    row("Weight", "", Choice(Num::Weight, &["Light", "Normal", "Strong"])),
                ]),
                ("Zoom", vec![row("Interface size", "Changes when you let the slider go", Slider(Num::Zoom))]),
            ]
        }
        2 => vec![
            hero(Tool::Convert),
            ("Formats", vec![
                row("Lossless formats only", "Hides formats that lose data", Toggle(Flag::Lossless)),
            ]),
            ("Start", vec![
                row("Ask for the format", "Open the format menu when you add files", Toggle(Flag::AskTarget)),
                row("Convert at once", "Start as soon as you choose the format", Toggle(Flag::AutoStart)),
            ]),
            ("New files", vec![row("Save converted files to", "", Folder(Tool::Convert))]),
        ],
        3 => vec![
            hero(Tool::Compress),
            ("Compress to", vec![
                row("Aim", "Max file size keeps each file under a limit", Choice(Num::CompressBy, &["Quality", "Max file size"])),
                row("Compression quality", "Lower numbers make smaller files", Slider(Num::Quality)),
            ]),
            ("Method", vec![
                row("JPG", "\"Same pixels\" loses nothing and saves less", Choice(Num::JpgMethod, METHODS[0].choices)),
                row("PNG", "\"Same pixels\" loses nothing and saves less", Choice(Num::PngMethod, METHODS[1].choices)),
                row("WebP", "\"Same pixels\" loses nothing and saves less", Choice(Num::WebpMethod, METHODS[2].choices)),
                row("Video", "AV1 makes the smallest files and takes the longest", Choice(Num::VideoCodec, METHODS[3].choices)),
            ]),
            ("Start", vec![row("Compress at once", "Start as soon as you add files", Toggle(Flag::CompressStart))]),
            ("New files", vec![
                row("Save compressed files to", "", Folder(Tool::Compress)),
                row("Add \"-small\" to the name", "photo.jpg becomes photo-small.jpg", Toggle(Flag::Suffix)),
            ]),
        ],
        4 => vec![
            hero(Tool::Pdf),
            ("New files", vec![row("Save PDFs to", "Without a name of your own, photo.jpg becomes photo-merged.pdf", Folder(Tool::Pdf))]),
        ],
        5 => vec![
            hero(Tool::Gif),
            ("New files", vec![
                row("Format", "MP4 and WebP files are smaller than GIFs", Choice(Num::GifFormat, &["GIF", "MP4", "WebP"])),
                row("Save GIFs to", "", Folder(Tool::Gif)),
            ]),
        ],
        6 => vec![
            hero(Tool::Ascii),
            ("New files", vec![
                row("Films", "The format for videos and for animated pictures", Choice(Num::AsciiFilm, &["MP4", "GIF", "WebP"])),
                row("Save ASCII pictures to", "photo.jpg becomes photo-ascii.png", Folder(Tool::Ascii)),
            ]),
        ],
        7 => vec![
            hero(Tool::Photo),
            ("New files", vec![
                row("Quality", "For JPG, WebP and AVIF. The other formats lose nothing", Slider(Num::PhotoQuality)),
                row("Save edited pictures to", "photo.jpg becomes photo-edited.jpg", Folder(Tool::Photo)),
            ]),
        ],
        8 => vec![
            hero(Tool::Video),
            ("New files", vec![row("Save edited videos to", "Without a name of your own, video.mp4 becomes video-merged.mp4", Folder(Tool::Video))]),
        ],
        9 => vec![
            hero(Tool::Audio),
            ("New files", vec![row("Save edited sounds to", "Without a name of your own, song.mp3 becomes song-merged.mp3", Folder(Tool::Audio))]),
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
                        row("Microsoft Office", "It can replace LibreOffice, see below", Text(office.join(", ")))
                    },
                    row("Microsoft Edge", "Web pages, Markdown and text to PDF", found(e.edge)),
                ]),
                ("Office files", vec![
                    row("Word, Excel and PowerPoint files", office_note(set), Choice(Num::Office, &["LibreOffice", "Microsoft Office"])),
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
                ("Tools", keys(Action::ToolConvert, Action::ToolAudio)),
                ("Files", keys(Action::ChooseFiles, Action::New)),
                ("Format menu", keys(Action::PickRow, Action::NextTab)),
                ("Window", keys(Action::Settings, Action::ZoomReset)),
            ]
        }
        _ => {
            vec![("", vec![
                row("", "", About),
                row("License", "Free and open source. Anyone can read and change the code", Text("MIT".into())),
                row("Design", "Inspired by CapCut (Video Editor), T3 Code (menus), Eagle (file view, GIF Maker) and devault.design (ASCII Maker)", Text("".into())),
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
        (_, false, false) => "Install LibreOffice above first",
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
    ("Background", "colour theme dark light color"),
    ("Convert accent", "colour theme highlight"),
    ("Text", "colour"),
    ("Type", "colour wallpaper picture transparent blur mica"),
    ("Opacity", "transparency"),
    ("Color behind it", "colour background large preview editor"),
    ("Opacity of the color", "transparency background large preview editor"),
    ("Style", "pattern background"),
    ("Smooth motion", "animation animations movement"),
    ("Window", "hide show tools"),
    ("Interface size", "scale bigger smaller"),
    ("Sidebar", "hide show"),
    ("Details panel", "hide show preview"),
    ("Remove metadata", "privacy exif gps"),
    ("Save converted files to", "folder output location destination"),
    ("Compress accent", "colour theme highlight"),
    ("PDF Maker accent", "colour theme highlight"),
    ("GIF Maker accent", "colour theme highlight"),
    ("ASCII Maker accent", "colour theme highlight"),
    ("Image Editor accent", "colour theme highlight"),
    ("Show Image Editor", "hide tool sidebar photo picture crop filter"),
    ("Save edited pictures to", "folder output location destination photo"),
    ("Show GIF Maker", "hide tool sidebar animation effects"),
    ("Show ASCII Maker", "hide tool sidebar art text dots"),
    ("Save GIFs to", "folder output location destination"),
    ("Save ASCII pictures to", "folder output location destination"),
    ("Show PDF Maker", "hide tool sidebar join combine merge"),
    ("Save PDFs to", "folder output location destination merge"),
    ("Video Editor accent", "colour theme highlight"),
    ("Audio Editor accent", "colour theme highlight"),
    ("Show Video Editor", "hide tool sidebar film cut join merge trim timeline transitions"),
    ("Show Audio Editor", "hide tool sidebar sound music cut join merge trim timeline"),
    ("Save edited videos to", "folder output location destination film merge"),
    ("Save edited sounds to", "folder output location destination audio merge"),
    ("Compression quality", "smaller size"),
    ("JPG", "method lossless optimize jpegtran"),
    ("PNG", "method lossless optimize colors"),
    ("WebP", "method lossless"),
    ("Video", "method codec h264 h265 hevc av1"),
    ("Save compressed files to", "folder output location destination"),
    ("Show Convert", "hide tool sidebar"),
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
            y += group_height(group);
            for item in rows {
                let height = item.height();
                let title = item.title.to_lowercase();
                let also = ALSO.iter().find(|a| a.0 == item.title).map_or("", |a| a.1);
                let choices = if let Control::Choice(_, names) = &item.control { names.join(" ") } else { String::new() };
                let all = format!("{title} {name} {group} {} {also} {choices}", item.about).to_lowercase();
                if !title.is_empty() && words.iter().all(|w| all.contains(w)) {
                    let rank = match () {
                        _ if title.starts_with(&query) => 0,
                        _ if words.iter().all(|w| title.contains(w)) => 1,
                        _ => 2,
                    };
                    found.push((rank, Found { page, group, title: item.title, y }));
                }
                y += height;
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
    // Black behind a light window would make it grey.
    let solid = if c.t.dark() { c.t.panel.max(0.86) } else { 1.0 };
    c.fill(r, c.t.radius, c.t.base.mix(c.t.ink, 0.02).alpha(solid));
    c.stroke(r, c.t.radius, c.t.ink(0.14));
    c.fill(rect(r.x + NAV, r.y, 1.0, r.h), 0.0, c.t.ink(0.08));

    find_field(c, s, hits, rect(r.x + 10.0, r.y + 10.0, NAV - 20.0, 32.0));
    let nav = rect(r.x + 1.0, r.y + 54.0, NAV - 1.0, r.h - 58.0);
    if s.find.text.is_empty() {
        let mut y = nav.y;
        let step = ((r.h - 62.0) / PAGES.len() as f32).min(37.0);
        for (i, (icon, name)) in PAGES.iter().enumerate() {
            let item = rect(r.x + 10.0, y, NAV - 20.0, step - 3.0);
            let old = c.t.accent;
            if let Some(tool) = page_tool(i) {
                c.t.accent = art::tool_color(s, tool);
            }
            let ink = nav_item(c, hits, item, i == page, Hit::Settings(i));
            c.t.accent = old;
            match page_tool(i) {
                Some(tool) => art::badge(c, rect(item.x + 8.0, y + (item.h - 20.0) / 2.0, 20.0, 20.0), tool, art::tool_color(s, tool), 0.0),
                None => c.icon(*icon, rect(item.x + 8.0, y, 20.0, item.h), 14.0, ink),
            }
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
    if page != ABOUT && (page != PROGRAMS || !s.settings.on(Flag::ProgramsNote) || s.settings.num(Num::Office) != 0) {
        let text = "Restore defaults";
        let width = c.measure(text, Regular, 12.5) + 40.0;
        let button = rect(r.x + r.w - 50.0 - width, r.y + 11.0, width, 30.0);
        let hover = hits.add(button, Hit::Restore);
        if hover {
            c.fill(button, round(button), c.t.ink(0.10));
        }
        let ink = c.t.ink(if hover { TEXT } else { DIM });
        c.icon(glyph::UNDO, rect(button.x + 8.0, button.y, 18.0, 30.0), 12.0, ink);
        c.text(text, rect(button.x + 30.0, button.y, width - 32.0, 30.0), Regular, 12.5, Left, ink);
    }
    c.fill(rect(r.x + NAV, r.y + 52.0, r.w - NAV, 1.0), 0.0, c.t.ink(0.08));

    let view = rect(r.x + NAV + 1.0, r.y + 53.0, r.w - NAV - 2.0, r.h - 54.0);
    let groups = page_rows(s, page);
    let rows: f32 = groups.iter().flat_map(|g| &g.1).map(Row::height).sum();
    let content = rows + groups.iter().map(|g| group_height(g.0) + 16.0).sum::<f32>() + 12.0;
    // The page of a tool has the color of the tool.
    let old = c.t.accent;
    if let Some(tool) = page_tool(page) {
        c.t.accent = art::tool_color(s, tool);
    }
    s.page_room = (content - view.h).max(0.0);
    s.page_scroll = s.page_scroll.clamp(0.0, s.page_room);
    c.clip(view);
    hits.range = Some((view.y, view.y + view.h));
    let mut y = view.y + 10.0 - s.page_scroll;
    for (title, rows) in groups {
        c.text(title, rect(x, y, inner, 36.0), Medium, 13.5, Left, c.t.ink(TEXT));
        y += group_height(title);
        let card = rect(x, y, inner, rows.iter().map(Row::height).sum());
        c.fill(card, c.t.radius, c.t.ink(0.03));
        if c.t.borders {
            c.stroke(card, c.t.radius, c.t.ink(0.10));
        }
        for (i, item) in rows.iter().enumerate() {
            if i > 0 {
                c.fill(rect(x, y, inner, 1.0), 0.0, c.t.ink(0.07));
            }
            if s.find.mark == Some((title, item.title)) {
                c.fill(rect(x, y, inner, item.height()).inset(4.0, 4.0), small_radius(c), c.t.accent.alpha(0.20));
            }
            setting(c, s, hits, rect(x + 16.0, y, inner - 32.0, item.height()), item);
            y += item.height();
        }
        y += 16.0;
    }
    c.t.accent = old;
    hits.range = None;
    c.unclip();
    scroll_bar(c, view, content, s.page_scroll);
}

fn setting(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect, item: &Row) {
    let right = r.x + r.w;
    let y = r.y + (r.h - 30.0) / 2.0;
    let before = hits.areas.len();
    let edge;
    // The rows about one tool begin with its sign.
    let sign = match item.control {
        Control::Toggle(Flag::Convert) => Some(Tool::Convert),
        Control::Toggle(Flag::Compress) => Some(Tool::Compress),
        Control::Toggle(Flag::Gif) => Some(Tool::Gif),
        Control::Toggle(Flag::Ascii) => Some(Tool::Ascii),
        Control::Toggle(Flag::Photo) => Some(Tool::Photo),
        Control::Toggle(Flag::Pdf) => Some(Tool::Pdf),
        Control::Toggle(Flag::Video) => Some(Tool::Video),
        Control::Toggle(Flag::Audio) => Some(Tool::Audio),
        Control::Toggle(Flag::Compare) => Some(Tool::Compare),
        Control::Colors(Paint::Accent, _) => Some(Tool::Convert),
        Control::Colors(Paint::Compress, _) => Some(Tool::Compress),
        Control::Colors(Paint::Gif, _) => Some(Tool::Gif),
        Control::Colors(Paint::Ascii, _) => Some(Tool::Ascii),
        Control::Colors(Paint::Photo, _) => Some(Tool::Photo),
        Control::Colors(Paint::Pdf, _) => Some(Tool::Pdf),
        Control::Colors(Paint::Video, _) => Some(Tool::Video),
        Control::Colors(Paint::Audio, _) => Some(Tool::Audio),
        Control::Colors(Paint::Compare, _) => Some(Tool::Compare),
        _ => None,
    };
    match &item.control {
        Control::Window => edge = window_map(c, s, hits, r),
        Control::Themes => return themes(c, s, hits, r, item.title),
        Control::Top(tool) => return tool_top(c, s, r, *tool),
        Control::About => return about_top(c, r),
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
            let track = rect(right - 66.0 - w, y - 2.0, w, 34.0);
            let part = (value - range.min) as f32 / (range.max - range.min) as f32;
            let steps = if range.step > 1 { range.steps() } else { 0 };
            let knob = Knob::Num(*num);
            art::drawn(c, hits, s, track, part, steps, knob);
            panel::number(c, hits, s, right, y + 3.0, &range.show(value), Knob::Num(*num), false);
            edge = track.x - 8.0;
        }
        Control::Key(action) => {
            let recording = s.recording == Some(*action);
            let text = if recording { "Press the new keys".into() } else { s.settings.keys.name(*action) };
            let set = s.settings.keys.get(*action).key != 0;
            edge = if set && !recording {
                key_caps(c, hits, right, y + 1.0, &text, Hit::Record(*action))
            } else {
                let w = (c.measure(&text, Medium, 12.0) + 24.0).max(64.0);
                let r = rect(right - w, y + 1.0, w, 28.0);
                let hover = hits.add(r, Hit::Record(*action));
                let radius = small_radius(c);
                if recording {
                    c.fill(r, radius, c.t.accent.alpha(0.3));
                    c.stroke(r, radius, c.t.accent);
                } else {
                    c.dashes(r, radius, c.t.ink(if hover { 0.4 } else { 0.2 }));
                }
                c.text(&text, r, Medium, 12.0, Center, c.t.ink(if recording || hover { TEXT } else { FAINT }));
                r.x
            };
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
    let r = if let Some(tool) = sign {
        let shown = if let Control::Toggle(flag) = &item.control { c.ease_on((flag, "sign"), s.settings.on(*flag)) } else { 1.0 };
        let color = art::tool_color(s, tool);
        art::badge(c, rect(r.x, r.y + (r.h - 26.0) / 2.0, 26.0, 26.0), tool, c.t.ink.mix(c.t.base, 0.7).blend(color, shown), 0.0);
        rect(r.x + 38.0, r.y, r.w - 38.0, r.h)
    } else {
        r
    };
    let w = edge - r.x - 12.0;
    if item.about.is_empty() {
        c.text(item.title, rect(r.x, r.y, w, r.h), Regular, 13.5, Left, c.t.ink(TEXT));
    } else {
        c.text(item.title, rect(r.x, r.y + 8.0, w, 21.0), Regular, 13.5, Left, c.t.ink(TEXT));
        c.text(&item.about, rect(r.x, r.y + 28.0, w, 19.0), Regular, 11.5, Left, c.t.ink(FAINT + 0.06));
    }
}

/// The tool that a page of the settings is about.
fn page_tool(page: usize) -> Option<Tool> {
    [Tool::Convert, Tool::Compress, Tool::Pdf, Tool::Gif, Tool::Ascii, Tool::Photo, Tool::Video, Tool::Audio].get(page.checked_sub(2)?).copied()
}

/// A picture of the window. A click on a part shows or hides it. Returns the left edge.
fn window_map(c: &Canvas, s: &State, hits: &mut Hits, r: Rect) -> f32 {
    let (w, h) = ((r.w * 0.58).min(312.0), r.h - 28.0);
    let all = rect(r.x + r.w - w, r.y + 14.0, w, h);
    let accent = c.t.accent.alpha(1.0);
    let set = &s.settings;
    let part = |hits: &mut Hits, r: Rect, flag: Flag| {
        let hover = hits.add(r, Hit::Toggle(flag));
        let (on, warm) = (c.ease_on((flag, "map"), set.on(flag)), c.ease_on((flag, "map warm"), hover));
        c.fill(r, 6.0, c.t.ink((0.05 + 0.03 * warm) * on).blend(accent.alpha(0.20 + 0.10 * warm), on * 0.8));
        if on < 0.5 {
            c.dashes(r, 6.0, c.t.ink(0.22 + 0.3 * warm));
        }
        on
    };
    c.fill(all, 9.0, c.t.base.alpha(1.0));
    c.stroke(all, 9.0, c.t.ink(0.16));
    let inside = all.inset(7.0, 7.0);
    let side = inside.w * 0.27;
    let (left, right) = (rect(inside.x, inside.y, side, inside.h), rect(inside.x + inside.w - side, inside.y, side, inside.h));
    let shown = part(hits, left, Flag::Sidebar);
    let step = ((inside.h - 16.0) / art::TOOLS.len() as f32).min(32.0);
    let size = (step - 9.0).min(20.0);
    for (i, tool) in art::TOOLS.into_iter().enumerate() {
        let flag = super::state::tool_flag(tool);
        let line = rect(left.x + 3.0, left.y + 8.0 + i as f32 * step, side - 6.0, step);
        let on = set.on(flag);
        let hover = hits.add(line, Hit::Toggle(flag));
        let lit = c.ease_on((i, "map tool"), on) * (0.35 + 0.65 * shown);
        if hover {
            c.fill(line, 5.0, c.t.ink(0.12));
        }
        let color = c.t.ink.mix(c.t.base, 0.75).blend(art::tool_color(s, tool), lit);
        art::badge(c, rect(line.x + 5.0, line.y + (step - size) / 2.0, size, size), tool, color, 0.0);
        c.fill(rect(line.x + size + 11.0, line.y + step / 2.0 - 2.0, (line.w - size - 18.0).max(4.0), 4.0), 2.0, c.t.ink(0.10 + 0.32 * lit));
    }
    let shown = part(hits, right, Flag::Panel);
    let ink = c.t.ink(0.12 + 0.24 * shown);
    c.fill(rect(right.x + 7.0, right.y + 8.0, right.w - 14.0, right.h * 0.32), 4.0, ink);
    for i in 0..4 {
        let y = right.y + right.h * 0.32 + 20.0 + i as f32 * 14.0;
        c.fill(rect(right.x + 7.0, y, (right.w - 14.0) * [0.9, 0.6, 0.8, 0.5][i], 4.0), 2.0, ink);
    }
    let middle = rect(left.x + side + 7.0, inside.y, inside.w - 2.0 * side - 14.0, inside.h);
    c.fill(rect(middle.x, middle.y + 4.0, middle.w, middle.h - 32.0), 6.0, c.t.ink(0.05));
    c.fill(rect(middle.x + middle.w * 0.3, middle.y + middle.h - 18.0, middle.w * 0.7, 14.0), 5.0, accent);
    all.x
}

/// The height of a theme with its name.
const THEME: f32 = 80.0;

/// The backgrounds as small windows. The last one opens the color dialog of Windows.
fn themes(c: &mut Canvas, s: &State, hits: &mut Hits, r: Rect, title: &str) {
    const NAMES: [&str; 8] = ["Night", "Graphite", "Navy", "Forest", "Wine", "Coffee", "Paper", "White"];
    c.text(title, rect(r.x, r.y + 8.0, r.w, 28.0), Regular, 13.5, Left, c.t.ink(TEXT));
    let now = s.settings.paint(Paint::Background);
    let own = !BACKGROUNDS.contains(&now);
    let wide = (r.w + 10.0) / 5.0 - 10.0;
    for i in 0..=BACKGROUNDS.len() {
        let r = rect(r.x + (i % 5) as f32 * (wide + 10.0), r.y + 44.0 + (i / 5) as f32 * (THEME + 8.0), wide, THEME - 22.0);
        let last = i == BACKGROUNDS.len();
        let on = if last { own } else { now == BACKGROUNDS[i] };
        let hit = if last { Hit::PickPaint(Paint::Background) } else { Hit::Paint(Paint::Background, BACKGROUNDS[i]) };
        let hover = hits.add(rect(r.x, r.y, r.w, THEME), hit);
        let (lit, warm) = (c.ease_on((i, "theme"), on), c.ease_on((i, "theme warm"), hover));
        if last && !own {
            c.dashes(r, 8.0, c.t.ink(0.22 + 0.3 * warm));
            c.icon(glyph::ADD, r, 13.0, c.t.ink(DIM + 0.2 * warm));
        } else {
            let color = Color::rgb(if last { now } else { BACKGROUNDS[i] });
            let ink = color.contrast();
            c.fill(r, 8.0, color);
            c.fill(rect(r.x + 5.0, r.y + 5.0, r.w * 0.26, r.h - 10.0), 4.0, ink.alpha(0.10));
            for (k, tool) in art::TOOLS.into_iter().enumerate() {
                c.circle(r.x + 5.0 + r.w * 0.13, r.y + 13.0 + k as f32 * (r.h - 26.0) / (art::TOOLS.len() - 1) as f32, 2.4, art::tool_color(s, tool));
            }
            let x = r.x + r.w * 0.26 + 13.0;
            let room = r.x + r.w - 8.0 - x;
            c.fill(rect(x, r.y + 10.0, room * 0.75, 4.0), 2.0, ink.alpha(0.75));
            c.fill(rect(x, r.y + 19.0, room * 0.5, 4.0), 2.0, ink.alpha(0.30));
            c.fill(rect(x + room * 0.4, r.y + r.h - 17.0, room * 0.6, 9.0), 3.5, c.t.accent.alpha(1.0));
        }
        c.stroke(r, 8.0, c.t.ink(0.14 + 0.16 * warm).blend(c.t.accent.alpha(1.0), lit));
        if on {
            c.stroke(rect(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), 9.0, c.t.accent);
        }
        let name = if last { "Your own" } else { NAMES[i] };
        c.text(name, rect(r.x, r.y + r.h + 2.0, r.w, 18.0), if on { Medium } else { Regular }, 11.5, Center, c.t.ink(if on || hover { TEXT } else { DIM }));
    }
}

/// The sign of a tool with its name, on top of its page.
fn tool_top(c: &mut Canvas, s: &State, r: Rect, tool: Tool) {
    let color = art::tool_color(s, tool);
    c.shade(rect(r.x - 16.0, r.y, r.w + 32.0, r.h), c.t.radius, color.alpha(0.22), color.alpha(0.05));
    art::badge(c, rect(r.x + 4.0, r.y + 22.0, 48.0, 48.0), tool, color, 0.0);
    c.text(art::tool_name(tool), rect(r.x + 68.0, r.y + 21.0, r.w - 68.0, 27.0), Medium, 18.0, Left, c.t.ink(TEXT));
    let about = match tool {
        Tool::Convert => "Turns a file into another format",
        Tool::Compress => "Makes files smaller and keeps their format",
        Tool::Compare => "Shows two files next to each other",
        Tool::Gif => "Makes GIFs from videos and pictures, with effects and text",
        Tool::Ascii => "Draws videos and pictures with letters, dots or tiles",
        Tool::Photo => "Crops and turns pictures, and changes their light and colors",
        Tool::Video => "Cuts videos and joins them into one, with transitions, effects and sound",
        Tool::Audio => "Cuts sounds and joins them into one, with effects and a new voice",
        Tool::Pdf => "Joins PDFs, pictures and documents into one PDF",
    };
    c.text(about, rect(r.x + 68.0, r.y + 47.0, r.w - 68.0, 20.0), Regular, 12.5, Left, c.t.ink(DIM + 0.1));
}

/// The logo with the name and the version.
fn about_top(c: &mut Canvas, r: Rect) {
    let accent = c.t.accent;
    c.shade(rect(r.x - 16.0, r.y, r.w + 32.0, r.h), c.t.radius, accent.alpha(0.20), accent.alpha(0.04));
    art::logo(c, rect(r.x + 4.0, r.y + 24.0, 68.0, 68.0));
    let x = r.x + 92.0;
    c.text("Morphite", rect(x, r.y + 27.0, r.w - 92.0, 34.0), Medium, 24.0, Left, c.t.ink(TEXT));
    c.text(concat!("Version ", env!("CARGO_PKG_VERSION")), rect(x, r.y + 62.0, r.w - 92.0, 22.0), Regular, 13.0, Left, c.t.ink(DIM + 0.1));
}

/// A shortcut as keys next to each other. Returns the left edge.
fn key_caps(c: &mut Canvas, hits: &mut Hits, right: f32, y: f32, text: &str, hit: Hit) -> f32 {
    // The last key can be a plus itself.
    let mut caps: Vec<&str> = vec![];
    let mut rest = text;
    while let Some(at) = rest.find('+').filter(|at| *at > 0 && at + 1 < rest.len()) {
        caps.push(&rest[..at]);
        rest = &rest[at + 1..];
    }
    caps.push(rest);
    let sizes: Vec<f32> = caps.iter().map(|t| (c.measure(t, Medium, 12.0) + 18.0).max(28.0)).collect();
    let total = sizes.iter().sum::<f32>() + 5.0 * (caps.len() - 1) as f32;
    let left = right - total;
    let hover = hits.add(rect(left, y, total, 28.0), hit);
    let warm = c.ease_on((hit, "key"), hover);
    let mut x = left;
    for (cap, w) in caps.iter().zip(sizes) {
        // The key goes down under the mouse.
        let down = warm * 1.5;
        c.fill(rect(x, y + 2.0, w, 26.0), 6.0, c.t.ink(0.16));
        let top = rect(x, y + down, w, 25.0);
        c.fill(top, 6.0, c.t.base.mix(c.t.ink, 0.12 + 0.06 * warm).alpha(1.0));
        c.stroke(top, 6.0, c.t.ink(0.14));
        c.text(cap, top, Medium, 12.0, Center, c.t.ink(DIM + 0.15 + 0.2 * warm));
        x += w + 5.0;
    }
    left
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
        assert_eq!(found("accent"), ["Convert accent", "Compress accent", "Compare accent", "PDF Maker accent", "GIF Maker accent", "ASCII Maker accent", "Image Editor accent", "Video Editor accent", "Audio Editor accent"]);
        // The words can be in the title, the group, the page or the choices.
        assert!(found("color").contains(&"Background"));
        assert!(found("appearance borders").contains(&"Borders"));
        assert!(found("mica").contains(&"Type"));
        assert!(found("exif").contains(&"Remove metadata"));
        // A title that starts with the text comes before one that only has it.
        let side = found("sidebar");
        assert_eq!(side[..2], ["Sidebar", "Sidebar width"]);
        assert!(!found("convert").contains(&""));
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
