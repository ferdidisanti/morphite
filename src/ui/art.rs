//! The drawings that give each tool its own face: the signs, the logo, the start pictures, and the controls that show
//! what they change.

use super::gfx::{Align::*, Canvas, Color, Font::*, Rect, rect};
use super::editor::Dial;
use super::panel;
use super::state::{Hit, Knob, State, detent, file_size};
use super::view::*;
use crate::formats::{Cat, Fmt};
use crate::engine::options::Control;
use crate::settings::{Num, Paint, Tool};
use std::f32::consts::{PI, TAU};

pub const TOOLS: [Tool; 4] = [Tool::Convert, Tool::Compress, Tool::Merge, Tool::Compare];

pub fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Convert => "Convert",
        Tool::Compress => "Compress",
        Tool::Merge => "Merge",
        Tool::Compare => "Compare",
    }
}

/// What the tool does, in a few words.
pub fn tool_about(tool: Tool) -> &'static str {
    match tool {
        Tool::Convert => "Change the format",
        Tool::Compress => "Make files smaller",
        Tool::Merge => "Join and edit files",
        Tool::Compare => "See what differs",
    }
}

pub fn tool_color(s: &State, tool: Tool) -> Color {
    Color::rgb(s.settings.paint(match tool {
        Tool::Convert => Paint::Accent,
        Tool::Compress => Paint::Compress,
        Tool::Merge => Paint::Merge,
        Tool::Compare => Paint::Compare,
    }))
}

/// Each kind of file has its own color, in the menus, on the files and on the start screens.
pub fn category_color(cat: Cat) -> Color {
    Color::rgb(match cat {
        Cat::Image => 0x3FA9F5,
        Cat::Video => 0xF0647A,
        Cat::Audio => 0xF2A33A,
        Cat::Document => 0x7C8CF8,
        Cat::Data => 0x35BFA3,
        Cat::Archive => 0xB48A64,
    })
}

/// A tile in the color of a tool with its sign. `open` is 0 at rest and 1 under the mouse.
pub fn badge(c: &Canvas, r: Rect, tool: Tool, color: Color, open: f32) {
    let u = r.w / 24.0;
    c.shade(r, r.w * 0.28, color.mix(WHITE, 0.16), color.mix(BLACK, 0.16));
    // White fits every color of a tool except the very light ones.
    let ink = if color.brightness() > 0.72 { color.contrast() } else { WHITE };
    sign(c, r, tool, ink, u, open);
}

/// The sign of a tool without its tile.
fn sign(c: &Canvas, r: Rect, tool: Tool, ink: Color, u: f32, open: f32) {
    let at = |x: f32, y: f32, w: f32, h: f32| rect(r.x + x * u, r.y + y * u, w * u, h * u);
    let (full, half) = (ink.alpha(0.96), ink.alpha(0.5));
    match tool {
        // A square becomes a circle.
        Tool::Convert => {
            let d = open * 0.9;
            c.circle(r.x + (14.6 + d) * u, r.y + (14.6 + d) * u, 4.9 * u, half);
            c.fill(at(4.6 - d, 4.6 - d, 9.6, 9.6), 2.2 * u, full);
        }
        // Two plates press a block.
        Tool::Compress => {
            let d = open * 1.5;
            c.fill(at(5.0, 4.2 + d, 14.0, 2.5), 1.25 * u, full);
            c.fill(at(5.0, 17.3 - d, 14.0, 2.5), 1.25 * u, full);
            c.fill(at(7.4 - open * 0.8, 9.0 + d * 0.7, 9.2 + open * 1.6, 6.0 - d * 1.4), 1.5 * u, half);
        }
        // Two pieces fit into each other.
        Tool::Merge => {
            let d = 0.9 - open * 0.9;
            c.fill(at(4.2 - d, 7.0, 8.0, 10.0), 1.8 * u, full);
            c.circle(r.x + (12.6 - d) * u, r.y + 12.0 * u, 2.4 * u, full);
            c.fill(at(12.4 + d, 7.0, 7.4, 10.0), 1.8 * u, half);
        }
        // One thing, seen on two sides of a line.
        Tool::Compare => {
            let (x, y) = (r.x + 12.0 * u, r.y + 12.0 * u);
            c.circle(x, y, 6.6 * u, half);
            let split = (open * 2.6 * u).min(6.0 * u);
            let edge = (split / (6.6 * u)).acos();
            let arc: Vec<_> = (0..=20).map(|i| edge + (TAU - 2.0 * edge) * i as f32 / 20.0).map(|a| (a.cos() * 6.6 * u, a.sin() * 6.6 * u)).collect();
            c.solid(x, y, &arc, full);
            c.fill(rect(x + split - 0.9 * u, r.y + 3.6 * u, 1.8 * u, 16.8 * u), 0.9 * u, full);
        }
    }
}

/// The ground of a landscape. `line` gives the height of the hills, from 0 at the left to 1 at the right.
fn hills(c: &Canvas, r: Rect, radius: f32, line: impl Fn(f32) -> f32, color: Color) {
    let mut points: Vec<(f32, f32)> = (0..=24).map(|i| i as f32 / 24.0).map(|t| (r.w * t, r.h * (1.0 - line(t)))).collect();
    let corner = |points: &mut Vec<(f32, f32)>, x: f32, from: f32| {
        points.extend((0..=5).map(|i| from + PI / 2.0 * i as f32 / 5.0).map(|a| (x + a.cos() * radius, r.h - radius + a.sin() * radius)));
    };
    corner(&mut points, r.w - radius, 0.0);
    corner(&mut points, radius, PI / 2.0);
    c.solid(r.x, r.y, &points, color);
}

/// A picture of hills under the sun.
pub fn scene(c: &Canvas, r: Rect, radius: f32, sky: (Color, Color), ground: (Color, Color)) {
    c.shade(r, radius, sky.0, sky.1);
    c.circle(r.x + r.w * 0.70, r.y + r.h * 0.30, r.h * 0.11, WHITE.alpha(0.9));
    hills(c, r, radius, |t| 0.34 + 0.20 * (t * 4.4 + 0.6).sin(), ground.0);
    hills(c, r, radius, |t| 0.24 + 0.13 * (t * 5.2 + 3.4).sin(), ground.1);
}

/// The sign of the program: a landscape that is another one behind the line.
pub fn logo(c: &Canvas, r: Rect) {
    let radius = r.w * 0.24;
    let middle = r.x + r.w / 2.0;
    let sides = [
        (rect(r.x, r.y, r.w / 2.0, r.h), (0x5A3BE6, 0xC455D8), (0x4C1D8C, 0x33126A)),
        (rect(middle, r.y, r.w / 2.0, r.h), (0xFF6382, 0xFFB765), (0xA02F86, 0x702078)),
    ];
    for (half, sky, ground) in sides {
        c.clip(half);
        c.shade(r, radius, Color::rgb(sky.0), Color::rgb(sky.1));
        c.circle(r.x + r.w * 0.70, r.y + r.h * 0.32, r.w * 0.09, WHITE.alpha(0.92));
        hills(c, r, radius, |t| 0.36 + 0.14 * (t * 5.0 + 0.4).sin(), Color::rgb(ground.0));
        hills(c, r, radius, |t| 0.24 + 0.10 * (t * 5.4 + 3.2).sin(), Color::rgb(ground.1));
        c.unclip();
    }
    c.fill(rect(middle - r.w * 0.025, r.y, r.w * 0.05, r.h), 0.0, WHITE);
    c.circle(middle, r.y + r.h * 0.52, r.w * 0.10, WHITE);
}

/// The points of a card that lies at an angle. `x` and `y` are its middle.
fn card(w: f32, h: f32, radius: f32, turn: f32) -> Vec<(f32, f32)> {
    let (sin, cos) = turn.sin_cos();
    let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
    let mut points = vec![];
    for (i, (sx, sy)) in corners.into_iter().enumerate() {
        for k in 0..=5 {
            let a = PI / 2.0 * (i as f32 + k as f32 / 5.0);
            let (x, y) = (sx * (w / 2.0 - radius) + a.cos() * radius, sy * (h / 2.0 - radius) + a.sin() * radius);
            points.push((x * cos - y * sin, x * sin + y * cos));
        }
    }
    points
}

/// The colors of the picture on the start screens, made from the color of the tool.
fn sky(c: &Canvas) -> ((Color, Color), (Color, Color)) {
    let a = c.t.accent.alpha(1.0);
    ((a.mix(WHITE, 0.10), a.mix(WHITE, 0.55)), (a.mix(BLACK, 0.34), a.mix(BLACK, 0.52)))
}

fn grey_sky(c: &Canvas) -> ((Color, Color), (Color, Color)) {
    let g = c.t.base.mix(c.t.ink, 0.36).alpha(1.0);
    ((g, g.mix(WHITE, 0.24)), (g.mix(BLACK, 0.34), g.mix(BLACK, 0.5)))
}

/// The height of the drawing on a start screen.
pub const HERO: f32 = 132.0;

/// The drawing on the start screen of a tool around the middle `x` and `y`. It moves while the mouse is over the drop area.
pub fn hero(c: &mut Canvas, s: &State, x: f32, y: f32, open: f32) {
    let accent = c.t.accent.alpha(1.0);
    let ground = c.t.base.mix(c.t.ink, 0.10).alpha(1.0);
    let (top, low) = sky(c);
    match s.tool {
        Tool::Convert => {
            let away = 74.0 + open * 8.0;
            let to = s.target.map_or("WEBP".to_string(), |t| t.name.to_string());
            let new = s.target.map_or(accent, |t| category_color(t.cat));
            for (i, (mx, name)) in [(x - away, "PNG".to_string()), (x + away, to)].into_iter().enumerate() {
                let r = rect(mx - 46.0, y - 56.0 - open * 3.0 * i as f32, 92.0, 112.0);
                c.fill(rect(r.x + 3.0, r.y + 6.0, r.w, r.h), 12.0, BLACK.alpha(0.14));
                c.fill(r, 12.0, ground);
                let picture = rect(r.x + 8.0, r.y + 8.0, r.w - 16.0, 66.0);
                let ((a, b), (d, e)) = if i == 0 { grey_sky(c) } else { (top, low) };
                scene(c, picture, 7.0, (a, b), (d, e));
                let label = rect(r.x + 8.0, r.y + 82.0, r.w - 16.0, 22.0);
                c.fill(label, 6.0, if i == 0 { c.t.ink(0.12) } else { new });
                c.text(&name, label, Medium, 12.0, Center, if i == 0 { c.t.ink(TEXT) } else { new.contrast() });
            }
            let size = 17.0 + open * 3.0;
            c.circle(x, y, size + 4.0, c.t.base.alpha(1.0));
            c.circle(x, y, size, accent);
            let d = 6.0 + open;
            c.lines(&[(x - d, y), (x + d, y)], 2.2, accent.contrast());
            c.lines(&[(x + d - 5.0, y - 5.0), (x + d, y), (x + d - 5.0, y + 5.0)], 2.2, accent.contrast());
        }
        Tool::Compress => {
            let k = 0.80 - open * 0.20;
            let (w, h) = (164.0, 96.0);
            let old = rect(x - w / 2.0, y - h / 2.0, w, h);
            c.dashes(old, 12.0, c.t.ink(0.3));
            let r = rect(x - w * k / 2.0, y - h * k / 2.0, w * k, h * k);
            scene(c, r, 10.0, top, low);
            for side in [-1.0f32, 1.0] {
                let edge = y + side * (h * k / 2.0 + 11.0);
                c.fill(rect(x - 48.0, edge - 3.5, 96.0, 7.0), 3.5, accent);
                let (from, to) = (edge + side * 20.0, edge + side * 9.0);
                c.lines(&[(x, from), (x, to)], 2.0, accent);
                c.lines(&[(x - 4.5, to + side * 4.5), (x, to), (x + 4.5, to + side * 4.5)], 2.0, accent);
            }
        }
        Tool::Merge => {
            let gap = 66.0 - open * 30.0;
            let turn = 0.17 * (1.0 - open * 0.6);
            let kinds = [(-1.0f32, Cat::Image), (1.0, Cat::Audio), (0.0, Cat::Video)];
            for (side, cat) in kinds {
                let (mx, my) = (x + side * gap, y + side.abs() * (9.0 - open * 6.0));
                let color = category_color(cat);
                c.solid(mx + 2.0, my + 5.0, &card(80.0, 104.0, 12.0, side * turn), BLACK.alpha(0.16));
                c.solid(mx, my, &card(80.0, 104.0, 12.0, side * turn), color.mix(BLACK, 0.10));
                c.solid(mx, my, &card(74.0, 98.0, 10.0, side * turn), color.mix(WHITE, 0.10));
                c.icon(category_icon(cat), rect(mx - 24.0, my - 24.0, 48.0, 48.0), 26.0, WHITE.alpha(0.95));
            }
        }
        Tool::Compare => {
            let r = rect(x - 92.0, y - 54.0, 184.0, 108.0);
            let at = x + 20.0 - open * 44.0;
            let (old_top, old_low) = grey_sky(c);
            c.clip(rect(r.x, r.y, at - r.x, r.h));
            scene(c, r, 14.0, old_top, old_low);
            c.unclip();
            c.clip(rect(at, r.y, r.x + r.w - at, r.h));
            scene(c, r, 14.0, top, low);
            c.unclip();
            c.fill(rect(at - 1.5, r.y - 6.0, 3.0, r.h + 12.0), 1.5, WHITE);
            c.circle(at, y, 11.0, WHITE);
            let ink = accent.mix(BLACK, 0.25);
            c.lines(&[(at - 2.5, y - 3.5), (at - 6.0, y), (at - 2.5, y + 3.5)], 1.6, ink);
            c.lines(&[(at + 2.5, y - 3.5), (at + 6.0, y), (at + 2.5, y + 3.5)], 1.6, ink);
        }
    }
}

/// A small tile with the name of a format in the color of its kind.
pub fn format_tile(c: &mut Canvas, r: Rect, f: Fmt) {
    let color = category_color(f.cat);
    c.fill(r, r.h * 0.26, color.alpha(0.20));
    let mut size = r.h * 0.38;
    let name: String = f.exts[0].to_uppercase().chars().take(5).collect();
    while size > 6.0 && c.measure(&name, Medium, size) > r.w - 4.0 {
        size -= 0.5;
    }
    c.text(&name, r, Medium, size, Center, c.t.status(color.mix(WHITE, 0.15)));
}

/// What the drawing of a slider shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    /// Bars that rise, for a quality, a volume or a size of the file.
    Rise,
    /// Frames inside each other, for a width.
    Frames,
    /// The places of a ball that flies, for the frames per second.
    Ball,
    /// A wave with coarse or fine steps, for a bit rate.
    Sound,
    /// A hill made of large or small pixels.
    Pixels,
    /// A sound that gets louder at its start and quieter at its end.
    Fade,
    /// The same for only the start or only the end. The handle of the end comes from the right.
    FadeIn,
    FadeOut,
    /// Two pieces with more or less of something between them.
    Gap,
    /// Two pieces that share more or less of their ends.
    Cross,
    /// A page and its margin.
    Margin,
    /// A line that gets thicker.
    Wedge,
    /// Corners from square to round.
    Round,
    /// From clear to solid.
    Clear,
    /// From sharp to soft.
    Blur,
    /// Bars that grow from the middle to both sides, for a number below and above zero.
    Both,
    /// Arrows that come closer together.
    Speed,
    /// From dark to light, from flat to hard, and from grey to colorful.
    Light,
    Contrast,
    Vivid,
    /// Noise that goes away.
    Noise,
    /// Loud and quiet parts that become equal.
    Even,
    /// A piece of time.
    Block,
}

/// The drawing for a slider.
pub fn look_of(s: &State, knob: Knob) -> Look {
    match knob {
        Knob::Option(control) => match control {
            Control::Side => Look::Frames,
            Control::Fps => Look::Ball,
            Control::Kbps => Look::Sound,
            Control::Dpi => Look::Pixels,
            _ => Look::Rise,
        },
        Knob::Num(num) => match num {
            Num::MergeFrame => Look::Frames,
            Num::MergeFps => Look::Ball,
            Num::MergeMargin => Look::Margin,
            Num::MergeFade => Look::Fade,
            Num::MergeSoundCross if s.settings.num(Num::MergeSoundJoin) == 1 => Look::Cross,
            Num::MergeSoundCross => Look::Gap,
            Num::PreviewOpacity | Num::Tint | Num::ImageDim | Num::PanelOpacity | Num::PatternStrength => Look::Clear,
            Num::PreviewBlur => Look::Blur,
            Num::Radius => Look::Round,
            Num::Zoom => Look::Wedge,
            _ => Look::Rise,
        },
        Knob::Dial(dial) => match dial {
            Dial::Size => Look::Wedge,
            Dial::Round => Look::Round,
            Dial::Alpha => Look::Clear,
            Dial::Speed => Look::Speed,
            Dial::Light => Look::Light,
            Dial::Contrast => Look::Contrast,
            Dial::Vivid => Look::Vivid,
            Dial::Zoom => Look::Frames,
            Dial::X | Dial::Y | Dial::Side | Dial::Pitch | Dial::Bass | Dial::Middle | Dial::Treble => Look::Both,
            Dial::Rise => Look::FadeIn,
            Dial::Fall => Look::FadeOut,
            Dial::Fade => Look::Fade,
            Dial::Clean => Look::Noise,
            Dial::Even => Look::Even,
            Dial::Cross => Look::Cross,
            Dial::Long | Dial::Span | Dial::From | Dial::To | Dial::Since(_) | Dial::Lasts(_) => Look::Block,
            Dial::Loud | Dial::Tune(_) | Dial::Look(_) => Look::Rise,
        },
        _ => Look::Rise,
    }
}

/// The height of such a drawing in the options, and of a lower one where many are below each other.
pub const DRAWN: f32 = 48.0;
pub const LOW: f32 = 36.0;

/// The name of an option, its number and its drawing. Returns the height with the space below.
#[allow(clippy::too_many_arguments)]
pub fn named(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, name: &str, text: &str, part: f32, steps: i32, high: f32, knob: Knob) -> f32 {
    let used = panel::number(c, hits, s, x + w, y, text, knob, false);
    c.text(name, rect(x, y, w - used - 6.0, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    drawn(c, hits, s, rect(x, y + 29.0, w, high), look_of(s, knob), part, steps, knob);
    29.0 + high + 13.0
}

/// A drawing that works as a slider. Everything up to the handle has the color of the tool. `r` has the width of the
/// option. The mouse can go anywhere on it.
#[allow(clippy::too_many_arguments)]
pub fn drawn(c: &Canvas, hits: &mut Hits, s: &State, r: Rect, look: Look, part: f32, steps: i32, knob: Knob) {
    let track = r.inset(10.0, 0.0);
    // The mouse finds its place on the track, which is 8 smaller than the area on both sides.
    let hover = hits.add(rect(track.x - 8.0, r.y, track.w + 16.0, r.h), Hit::Slide(knob));
    let held = s.held.filter(|h| h.0 == knob);
    let part = match held {
        Some((_, at)) if steps > 0 => detent(at, steps),
        _ => part,
    };
    let warm = c.ease_on((knob, "warm"), hover || held.is_some());
    // The handle stays under the mouse. A typed number and a reset move it smoothly to its new place.
    let part = part.clamp(0.0, 1.0);
    let part = if held.is_some() { part } else { c.ease((knob, "part"), part) };
    c.fill(r, small_radius(c), c.t.ink(0.045 + 0.025 * warm));
    let at = track.x + track.w * if look == Look::FadeOut { 1.0 - part } else { part };
    let accent = c.t.accent.alpha(1.0);
    let rest = c.t.ink(0.15 + 0.05 * warm);
    let ink = |x: f32| if x <= at + 0.5 { accent.alpha(0.55 + 0.45 * ((x - r.x) / (at - r.x).max(1.0)).clamp(0.0, 1.0)) } else { rest };
    let edge = (r.h * 0.15).min(7.0);
    let (top, low) = (r.y + edge, r.y + r.h - edge);
    let (high, mid) = (low - top, r.y + r.h / 2.0);
    // A row of bars. `f` gives the height of each one, from 0 to 1, and its color.
    let bars = |step: f32, wide: f32, base: bool, f: &dyn Fn(f32, f32) -> (f32, Color)| {
        let n = (track.w / step).floor().max(8.0) as usize;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let x = track.x + track.w * t;
            let (h, color) = f(t, x);
            let h = (h * high).max(2.0);
            c.fill(rect(x - wide / 2.0, if base { low - h } else { mid - h / 2.0 }, wide, h), wide / 2.0, color);
        }
    };
    let wave = |t: f32| ((t * 31.0).sin() * 0.3).abs() + 0.62;
    match look {
        Look::Rise => bars(7.0, 4.0, true, &|t, x| (0.16 + 0.84 * (0.12 * t + 0.88 * t * t), ink(x))),
        Look::Frames => {
            let n = if steps > 0 { steps.clamp(1, 24) } else { 7 };
            let shape = |t: f32| {
                let right = track.x + track.w * t;
                let h = high * (0.24 + 0.76 * t);
                rect(r.x + 5.0, low - h, (right - r.x - 5.0).max(4.0), h)
            };
            for i in 0..=n {
                let f = shape(i as f32 / n as f32);
                if f.x + f.w > at + 1.0 {
                    c.stroke(f, 2.5, c.t.ink(0.13 + 0.05 * warm));
                }
            }
            let f = shape(part);
            c.fill(f, 2.5, accent.alpha(0.24));
            c.stroke(f, 2.5, accent);
        }
        Look::Ball => {
            // More pictures in a second leave less space between two places of the ball.
            let n = (6.0 + part * part * 34.0).round() as usize;
            for i in 0..=n {
                let t = i as f32 / n as f32;
                let hop = (t * 3.0 * PI).sin().abs();
                let x = track.x + track.w * t;
                c.circle(x, low - 4.0 - (high - 8.0) * hop, 3.0, ink(x).alpha(if x <= at { 0.85 } else { 0.22 }));
            }
        }
        Look::Sound | Look::Pixels => {
            let sound = look == Look::Sound;
            let cell = 13.0 - 10.8 * part.sqrt();
            let n = (track.w / cell).ceil() as usize;
            for i in 0..n {
                let x = track.x + i as f32 * cell;
                let t = (i as f32 + 0.5) * cell / track.w;
                let wide = (cell - 0.9).min(track.x + track.w - x).max(0.9);
                if sound {
                    let loud = ((t * 13.0).sin() * 0.55 + (t * 29.0).sin() * 0.25).abs() + 0.16;
                    let h = (high * loud).min(high);
                    c.fill(rect(x, mid - h / 2.0, wide, h), 1.0, ink(x));
                } else {
                    let h = high * (0.45 + 0.42 * (t * 7.0 - 0.6).sin());
                    let h = ((h / cell).round() * cell).max(cell).min(high);
                    c.fill(rect(x, low - h, wide, h), 0.0, ink(x));
                }
            }
        }
        Look::Fade => {
            // The longest fade takes nearly half of the drawing at each end.
            let k = |t: f32| if part > 0.0 { (t.min(1.0 - t) / (part * 0.45)).min(1.0) } else { 1.0 };
            bars(5.0, 3.0, false, &|t, _| (wave(t) * k(t), if k(t) < 1.0 { accent.alpha(0.5 + 0.5 * k(t)) } else { c.t.ink(0.24 + 0.05 * warm) }));
        }
        Look::FadeIn | Look::FadeOut => {
            let near = |t: f32| if look == Look::FadeOut { 1.0 - t } else { t };
            let k = |t: f32| if part > 0.0 { (near(t) / part).min(1.0) } else { 1.0 };
            bars(5.0, 3.0, false, &|t, _| (wave(t) * k(t), if k(t) < 1.0 { accent.alpha(0.5 + 0.5 * k(t)) } else { c.t.ink(0.24 + 0.05 * warm) }));
        }
        Look::Gap => {
            let gap = 5.0 + (track.w * 0.6 - 5.0) * part;
            let middle = track.x + track.w / 2.0;
            for (x, w) in [(track.x, middle - gap / 2.0 - track.x), (middle + gap / 2.0, track.x + track.w - middle - gap / 2.0)] {
                c.fill(rect(x, top + 3.0, w, high - 6.0), 5.0, c.t.ink(0.22 + 0.05 * warm));
            }
            c.fill(rect(middle - gap / 2.0 + 2.0, mid - 1.0, (gap - 4.0).max(1.0), 2.0), 1.0, accent);
        }
        Look::Cross => {
            let half = (4.0 + (track.w * 0.72 - 4.0) * part) / 2.0;
            let (a, b) = (track.x + track.w / 2.0 - half, track.x + track.w / 2.0 + half);
            let (t, l) = (top + 2.0, low - 2.0);
            c.solid(0.0, 0.0, &[(track.x, t), (a, t), (b, l), (track.x, l)], accent.alpha(0.55));
            c.solid(0.0, 0.0, &[(track.x + track.w, t), (b, t), (a, l), (track.x + track.w, l)], c.t.ink(0.32 + 0.06 * warm));
        }
        Look::Margin => {
            let page = rect(track.x, top, track.w, high);
            c.fill(page, 3.0, c.t.ink(0.16));
            c.fill(page.inset(part * track.w * 0.22, part * high * 0.36), 2.0, accent.alpha(0.6));
        }
        Look::Wedge => {
            let line = |to: f32, color: Color| {
                let k = |x: f32| 1.0 + (high / 2.0 - 1.0) * ((x - track.x) / track.w).clamp(0.0, 1.0);
                c.solid(0.0, 0.0, &[(track.x, mid - 1.0), (to, mid - k(to)), (to, mid + k(to)), (track.x, mid + 1.0)], color);
            };
            line(track.x + track.w, rest);
            line(at.max(track.x + 0.5), accent.alpha(0.9));
        }
        Look::Round => {
            let n = (track.w / 34.0).floor().max(3.0) as usize;
            let step = track.w / n as f32;
            let size = (step - 8.0).min(high);
            for i in 0..n {
                let x = track.x + step * (i as f32 + 0.5);
                let t = i as f32 / (n - 1) as f32;
                c.fill(rect(x - size / 2.0, mid - size / 2.0, size, size), size / 2.0 * t, ink(x));
            }
        }
        Look::Clear => {
            let cell = high / 2.0;
            for i in 0..(track.w / cell).ceil() as usize {
                let x = track.x + i as f32 * cell;
                c.fill(rect(x, top + (i % 2) as f32 * cell, cell.min(track.x + track.w - x), cell), 0.0, c.t.ink(0.09));
            }
            bars(4.0, 4.4, true, &|t, x| (1.0, if x <= at + 0.5 { accent.alpha(t) } else { c.t.ink(t * 0.22) }));
        }
        Look::Blur => {
            let n = (track.w / 40.0).floor().max(3.0) as usize;
            let step = track.w / n as f32;
            for i in 0..n {
                let x = track.x + step * (i as f32 + 0.5);
                let soft = i as f32 / (n - 1) as f32;
                let core = high * 0.36 * (1.0 - soft * 0.8);
                let color = ink(x);
                c.glow(x, mid, core + high * 0.42 * soft + 1.0, core + high * 0.42 * soft + 1.0, color);
                c.circle(x, mid, core, color.alpha(color.3 * (1.0 - soft)));
            }
        }
        Look::Both => {
            let zero = track.x + track.w / 2.0;
            let (from, to) = (zero.min(at), zero.max(at));
            bars(7.0, 4.0, false, &|t, x| {
                let far = (t - 0.5).abs() * 2.0;
                (0.14 + 0.86 * far, if x >= from - 0.5 && x <= to + 0.5 { accent.alpha(0.6 + 0.4 * far) } else { rest })
            });
        }
        Look::Speed => {
            let mut x = track.x + 2.0;
            while x < track.x + track.w - 4.0 {
                let t = (x - track.x) / track.w;
                let h = high * (0.24 + 0.22 * t);
                c.lines(&[(x, mid - h), (x + h * 0.6, mid), (x, mid + h)], 2.2, ink(x));
                x += 17.0 - 9.5 * t;
            }
        }
        Look::Light | Look::Contrast | Look::Vivid => {
            let n = (track.w / 7.0).floor() as usize;
            let step = track.w / n as f32;
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32;
                let x = track.x + i as f32 * step;
                let grey = |v: f32| Color(v, v, v, 1.0);
                let color = match look {
                    Look::Light => grey(0.06 + 0.92 * t),
                    Look::Vivid => {
                        let hue = |shift: f32| 0.5 + 0.42 * (TAU * (t * 1.6 + shift)).cos();
                        grey(0.52).mix(Color(hue(0.0), hue(0.67), hue(0.33), 1.0), t)
                    }
                    _ => grey(0.5 + 0.47 * t),
                };
                let h = if look == Look::Contrast { high / 2.0 } else { high };
                c.fill(rect(x, top, step + 0.5, h), 0.0, color);
                if look == Look::Contrast {
                    c.fill(rect(x, mid, step + 0.5, h), 0.0, grey(0.5 - 0.45 * t));
                }
            }
            c.fill(rect(at, r.y, r.x + r.w - at, r.h), 0.0, c.t.base.alpha(0.45));
        }
        Look::Noise => bars(4.0, 2.0, false, &|t, x| {
            let rough = ((x * 12.99).sin() * 437.58).fract().abs();
            (0.12 + (1.0 - t) * rough * 0.85, ink(x))
        }),
        Look::Even => bars(6.0, 3.5, false, &|t, x| {
            let own = 0.2 + 0.8 * (t * 17.0).sin().abs();
            (own + (0.62 - own) * part, ink(x))
        }),
        Look::Block => {
            for i in 0..=(track.w / 14.0) as usize {
                let x = track.x + i as f32 * 14.0;
                c.fill(rect(x, low - if i % 5 == 0 { 9.0 } else { 5.0 }, 1.0, if i % 5 == 0 { 9.0 } else { 5.0 }), 0.0, c.t.ink(0.24));
            }
            c.fill(rect(r.x + 5.0, top, (at - r.x - 5.0).max(3.0), high), 4.0, accent.alpha(0.45));
        }
    }
    // The handle.
    let grip = 1.5 + 0.8 * warm;
    if matches!(look, Look::Light | Look::Contrast | Look::Vivid) {
        c.fill(rect(at - grip - 1.0, r.y + 2.0, grip * 2.0 + 2.0, r.h - 4.0), grip + 1.0, BLACK.alpha(0.6));
    }
    c.fill(rect(at - grip, r.y + 3.0, grip * 2.0, r.h - 6.0), grip, if look == Look::Light { WHITE } else { c.t.ink.alpha(1.0) });
}

/// The part of a file between two handles: the pages, or the time with its sound. `parts` are from 0 to 1.
#[allow(clippy::too_many_arguments)]
pub fn trim(c: &Canvas, hits: &mut Hits, s: &State, r: Rect, parts: [f32; 2], pages: usize, sound: Option<&[f32]>, knob: Knob) {
    let track = r.inset(10.0, 0.0);
    let hover = hits.add(rect(track.x - 8.0, r.y, track.w + 16.0, r.h), Hit::Slide(knob));
    let warm = c.ease_on((knob, "warm"), hover || s.held.is_some_and(|h| h.0 == knob));
    c.fill(r, small_radius(c), c.t.ink(0.045 + 0.025 * warm));
    let at = parts.map(|p| track.x + track.w * p.clamp(0.0, 1.0));
    let accent = c.t.accent.alpha(1.0);
    let ink = |x: f32| if x >= at[0] - 0.5 && x <= at[1] + 0.5 { accent.alpha(0.85) } else { c.t.ink(0.18) };
    let (mid, high) = (r.y + r.h / 2.0, r.h - 14.0);
    if pages > 1 && track.w / (pages - 1) as f32 >= 7.0 {
        // One small page for each.
        let step = track.w / (pages - 1) as f32;
        let wide = (step - 3.0).min(high * 0.72);
        for i in 0..pages {
            let x = track.x + i as f32 * step;
            c.fill(rect(x - wide / 2.0, mid - high / 2.0, wide, high), 2.0, ink(x));
        }
    } else {
        let n = (track.w / 4.0) as usize;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let x = track.x + track.w * t;
            let loud = match sound {
                Some(all) if !all.is_empty() => {
                    let place = |i: usize| (i * all.len() / (n + 1)).min(all.len() - 1);
                    all[place(i)..=place(i + 1)].iter().fold(0.0f32, |a, b| a.max(*b))
                }
                // A film without a known sound has the same frame everywhere.
                _ => 0.9,
            };
            let h = (loud * high).max(2.0);
            c.fill(rect(x - 1.25, mid - h / 2.0, 2.5, h), 1.0, ink(x));
        }
    }
    c.fill(rect(at[0], r.y + 2.0, at[1] - at[0], 2.0), 1.0, accent);
    c.fill(rect(at[0], r.y + r.h - 4.0, at[1] - at[0], 2.0), 1.0, accent);
    for (i, x) in at.into_iter().enumerate() {
        let x = x + if i == 0 { -5.0 } else { 0.0 };
        c.fill(rect(x, r.y + 2.0, 5.0, r.h - 4.0), 2.5, c.t.ink.alpha(1.0));
        c.fill(rect(x + 2.0, mid - 5.0, 1.0, 10.0), 0.5, c.t.base.alpha(0.7));
    }
}

/// A small drawing for a choice in the settings of a tool.
fn choice(c: &mut Canvas, num: Num, i: usize, r: Rect, ink: Color, accent: Color) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let soft = ink.alpha(ink.3 * 0.4);
    let page = |x: f32, y: f32, w: f32, h: f32, color: Color| c.fill(rect(x - w / 2.0, y - h / 2.0, w, h), 2.0, color);
    match (num, i) {
        // The orientation of the pages.
        (Num::MergeTurn, 1) => page(x, y, 21.0, 29.0, accent),
        (Num::MergeTurn, 2) => page(x, y, 29.0, 21.0, accent),
        (Num::MergeTurn, _) => {
            page(x - 13.0, y, 18.0, 25.0, accent);
            page(x + 11.0, y + 3.5, 25.0, 18.0, soft);
        }
        // The size of the pages.
        (Num::MergePaper, 0) => {
            page(x - 17.0, y + 4.0, 11.0, 15.0, soft);
            page(x, y, 17.0, 23.0, accent);
            page(x + 18.0, y + 6.0, 14.0, 11.0, soft);
        }
        (Num::MergePaper, 1) => {
            page(x, y - 8.5, 24.0, 11.0, accent);
            page(x, y + 6.5, 24.0, 15.0, soft);
        }
        (Num::MergePaper, _) => {
            c.stroke(rect(x - 10.5, y - 14.5, 21.0, 29.0), 2.0, ink);
            page(x, y, 13.0, 13.0, accent);
        }
        // Videos of another shape.
        (Num::MergeFill, way) => {
            let f = rect(x - 21.0, y - 12.0, 42.0, 24.0);
            c.fill(f, 3.0, if way == 0 { BLACK.alpha(0.75) } else { accent.alpha(if way == 1 { 0.32 } else { 1.0 }) });
            if way == 2 {
                c.dashes(rect(f.x, y - 17.0, f.w, 34.0), 3.0, ink);
            } else {
                c.fill(rect(x - 7.0, f.y, 14.0, f.h), 1.0, accent);
            }
            c.stroke(f, 3.0, soft);
        }
        // What is between two sounds.
        (Num::MergeSoundJoin, way) => {
            let (top, low) = (y - 10.0, y + 10.0);
            let half = [0.5, 9.0, -6.0][way.min(2)];
            if way == 1 {
                c.solid(0.0, 0.0, &[(x - 23.0, top), (x - half, top), (x + half, low), (x - 23.0, low)], accent.alpha(0.8));
                c.solid(0.0, 0.0, &[(x + 23.0, top), (x + half, top), (x - half, low), (x + 23.0, low)], ink.alpha(ink.3 * 0.5));
            } else {
                let gap = if way == 0 { 1.0 } else { 9.0 };
                c.fill(rect(x - 23.0, top, 23.0 - gap, 20.0), 3.0, accent.alpha(0.8));
                c.fill(rect(x + gap, top, 23.0 - gap, 20.0), 3.0, soft);
            }
        }
        // The bit rate of a sound: fewer steps for fewer bits.
        (Num::MergeSound, i) => {
            let n = [17, 12, 9, 6, 4][i.min(4)];
            let wide = (r.w - 12.0).min(40.0);
            for k in 0..n {
                let t = (k as f32 + 0.5) / n as f32;
                let h = 5.0 + 19.0 * (t * 7.0).sin().abs();
                let step = wide / n as f32;
                c.fill(rect(x - wide / 2.0 + k as f32 * step, y - h / 2.0, (step - 0.8).max(1.0), h), 0.8, accent);
            }
        }
        // Several pages on a sheet.
        (Num::MergeSheet, n) => {
            let (cols, rows) = grid(n);
            let (w, h) = (22.0, 30.0);
            c.stroke(rect(x - w / 2.0 - 1.5, y - h / 2.0 - 1.5, w + 3.0, h + 3.0), 2.5, soft);
            let (cw, ch) = (w / cols as f32, h / rows as f32);
            for k in 0..n {
                let (cx, cy) = ((k % cols) as f32, (k / cols) as f32);
                c.fill(rect(x - w / 2.0 + cx * cw + 0.8, y - h / 2.0 + cy * ch + 0.8, cw - 1.6, ch - 1.6), 1.0, accent);
            }
        }
        // How a picture gets smaller: every pixel stays, or it has fewer colors.
        (Num::JpgMethod | Num::PngMethod | Num::WebpMethod, 1) => {
            for k in 0..15 {
                let on = [0, 2, 6, 8, 10, 12, 14].contains(&k);
                c.fill(rect(x - 17.5 + (k % 5) as f32 * 7.0, y - 10.5 + (k / 5) as f32 * 7.0, 6.2, 6.2), 1.0, if on { accent } else { soft });
            }
        }
        (Num::PngMethod, _) => {
            for (k, color) in [accent, accent.mix(WHITE, 0.4), accent.mix(BLACK, 0.4), soft].into_iter().enumerate() {
                c.circle(x - 16.0 + k as f32 * 10.6, y, 7.5, color);
            }
        }
        (Num::JpgMethod | Num::WebpMethod, _) => {
            c.dashes(rect(x - 21.0, y - 14.0, 42.0, 28.0), 3.0, soft.alpha(ink.3 * 0.7));
            c.fill(rect(x - 12.0, y - 8.0, 24.0, 16.0), 3.0, accent);
        }
        // How large a video gets with each of its formats.
        (Num::VideoCodec, k) => {
            let size = [1.0, 0.68, 0.5][k.min(2)];
            let f = rect(x - 21.0, y - 13.0, 42.0, 26.0);
            c.dashes(f, 3.0, soft.alpha(ink.3 * 0.7));
            let own = rect(x - 21.0 * size, y - 13.0 * size, 42.0 * size, 26.0 * size);
            c.fill(own, 3.0, accent);
            let d = 5.5 * size.sqrt();
            c.solid(x, y, &[(-d * 0.7, -d), (d, 0.0), (-d * 0.7, d)], accent.contrast());
        }
        _ => {}
    }
}

/// How many pages are next to each other and below each other.
fn grid(n: usize) -> (usize, usize) {
    let mut cols = (n as f32).sqrt().floor().max(1.0) as usize;
    while cols > 1 && !n.is_multiple_of(cols) {
        cols -= 1;
    }
    (cols, n.div_ceil(cols))
}

/// Cards next to each other, each with a drawing of what it does. Returns the height. `items` have the number of the
/// drawing, the name, whether the card is on, and what a click does.
pub fn cards(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, num: Num, items: &[(usize, &str, bool, Hit)]) -> f32 {
    const HIGH: f32 = 72.0;
    const GAP: f32 = 7.0;
    let widest = items.iter().map(|i| c.measure(i.1, Regular, 11.5) + 10.0).fold(46.0f32, f32::max);
    let columns = (((w + GAP) / (widest + GAP)).floor() as usize).clamp(1, items.len().max(1));
    // Five cards look better as three and two than as four and one.
    let columns = if columns < items.len() { items.len().div_ceil(items.len().div_ceil(columns)) } else { columns };
    let wide = (w + GAP) / columns as f32 - GAP;
    let radius = small_radius(c);
    let accent = c.t.accent.alpha(1.0);
    for (i, (kind, name, on, hit)) in items.iter().enumerate() {
        let r = rect(x + (i % columns) as f32 * (wide + GAP), y + (i / columns) as f32 * (HIGH + GAP), wide, HIGH);
        let hover = hits.add(r, *hit);
        let (warm, lit) = (c.ease_on((hit, "warm"), hover), c.ease_on((hit, "on"), *on));
        c.fill(r, radius, c.t.ink(0.05 + 0.05 * warm).blend(accent.alpha(0.18), lit));
        c.stroke(r, radius, c.t.ink(0.08 + 0.08 * warm).blend(accent, lit));
        let ink = c.t.ink(DIM + (TEXT - DIM) * warm.max(lit));
        let drawing = rect(r.x, r.y + 4.0 - 1.5 * warm, r.w, HIGH - 27.0);
        choice(c, num, *kind, drawing, ink, c.t.ink(0.5 + 0.2 * warm).blend(accent, lit));
        c.text(name, rect(r.x + 2.0, r.y + HIGH - 24.0, r.w - 4.0, 19.0), if *on { Medium } else { Regular }, 11.5, Center, ink);
    }
    items.len().div_ceil(columns) as f32 * (HIGH + GAP) - GAP
}

/// A switch over the whole width, with its sign. The mouse can click anywhere on it. Returns the height.
#[allow(clippy::too_many_arguments)]
pub fn switch(c: &mut Canvas, hits: &mut Hits, x: f32, y: f32, w: f32, icon: char, name: &str, about: &str, on: bool, hit: Hit) -> f32 {
    let high = if about.is_empty() { 40.0 } else { 54.0 };
    let r = rect(x, y, w, high);
    let hover = hits.add(r, hit);
    let (warm, lit) = (c.ease_on((hit, "warm"), hover), c.ease_on((hit, "on"), on));
    let accent = c.t.accent.alpha(1.0);
    c.fill(r, small_radius(c), c.t.ink(0.05 + 0.04 * warm).blend(accent.alpha(0.14), lit));
    c.icon(icon, rect(x + 8.0, y, 26.0, high), 14.0, c.t.ink(DIM).blend(accent.mix(c.t.ink, 0.25), lit));
    let room = w - 40.0 - 54.0;
    let top = if about.is_empty() { y } else { y + 7.0 };
    c.text(name, rect(x + 42.0, top, room, if about.is_empty() { high } else { 21.0 }), Regular, 12.5, Left, c.t.ink(TEXT));
    if !about.is_empty() {
        c.text(about, rect(x + 42.0, y + 27.0, room, 18.0), Regular, 11.0, Left, c.t.ink(FAINT + 0.08));
    }
    toggle(c, hits, x + w - 10.0, y + (high - 20.0) / 2.0, on, hit);
    high
}

/// The size of the drawing for the tones, without the numbers below it.
const TONES: f32 = 112.0;

/// The curve of the low, middle and high tones. The mouse pulls its three handles. Returns the height.
pub fn tones(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    let r = rect(x, y, w, TONES);
    let hover = hits.add(r, Hit::Slide(Knob::Tones));
    let warm = c.ease_on("tones", hover);
    c.fill(r, small_radius(c), c.t.ink(0.045 + 0.02 * warm));
    let accent = c.t.accent.alpha(1.0);
    let zero = y + TONES / 2.0;
    let dials = [(Dial::Bass, "Bass"), (Dial::Middle, "Middle"), (Dial::Treble, "Treble")];
    // While the mouse holds a handle, it is where the mouse is.
    let held = s.held.is_some_and(|h| h.0 == Knob::Tones);
    let parts = dials.map(|d| s.film_dial_part(d.0).unwrap_or(0.5));
    let parts = [0, 1, 2].map(|i| if held { parts[i] } else { c.ease((dials[i].1, "tone"), parts[i]) });
    let high = |t: f32| {
        // Each handle lifts its own range, and the ranges flow into each other.
        let bell = |i: usize| (-((t - tone_place(i)) * 4.6).powi(2)).exp();
        let all: f32 = (0..3).map(|i| (parts[i] - 0.5) * bell(i)).sum();
        zero - all.clamp(-0.5, 0.5) * (TONES - 22.0)
    };
    let n = (w / 5.0) as usize;
    for i in 1..n {
        let t = i as f32 / n as f32;
        let own = high(t);
        let (a, b) = (own.min(zero), own.max(zero));
        c.fill(rect(x + w * t - 1.5, a, 3.0, (b - a).max(2.0)), 1.5, accent.alpha(0.42));
    }
    c.fill(rect(x + 8.0, zero - 0.5, w - 16.0, 1.0), 0.0, c.t.ink(0.2));
    let line: Vec<_> = (0..=60).map(|i| i as f32 / 60.0).map(|t| (x + 6.0 + (w - 12.0) * t, high(t))).collect();
    c.lines(&line, 2.0, accent);
    for (i, (dial, name)) in dials.into_iter().enumerate() {
        let t = tone_place(i);
        c.circle(x + w * t, high(t), 6.5 + warm, c.t.ink.alpha(1.0));
        c.circle(x + w * t, high(t), 3.0, accent);
        let middle = x + w * t;
        c.text(name, rect(middle - 40.0, y + TONES + 5.0, 80.0, 18.0), Regular, 12.0, Center, c.t.ink(DIM + 0.1));
        let text = super::editor::dial_text(s, dial);
        let wide = panel::number_width(c, s, &text, Knob::Dial(dial), false);
        panel::number(c, hits, s, middle + wide / 2.0, y + TONES + 24.0, &text, Knob::Dial(dial), false);
    }
    TONES + 62.0
}

/// Where the handle of a tone is, from the left.
pub fn tone_place(i: usize) -> f32 {
    [0.18, 0.5, 0.82][i.min(2)]
}

/// The place of a picture in the frame. The mouse pulls it. Returns the height.
pub fn spot(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32) -> f32 {
    let shape = s.merged_frame().map_or(16.0 / 9.0, |((w, h), _)| w as f32 / h.max(1) as f32);
    let high = 116.0;
    let wide = (high * shape).min(w);
    let r = rect(x + (w - wide) / 2.0, y, wide, (wide / shape).min(high));
    c.fill(rect(x, y, w, high), small_radius(c), c.t.ink(0.03));
    let r = rect(r.x, y + (high - r.h) / 2.0, r.w, r.h);
    let hover = hits.add(r, Hit::Slide(Knob::Spot));
    let warm = c.ease_on("spot", hover);
    let accent = c.t.accent.alpha(1.0);
    c.fill(r, 4.0, c.t.ink(0.07 + 0.03 * warm));
    let part = |dial| s.film_dial_part(dial).unwrap_or(0.5);
    let (mx, my) = (r.x + r.w * part(Dial::X), r.y + r.h * part(Dial::Y));
    c.clip(r);
    let own = rect(mx - r.w * 0.26, my - r.h * 0.26, r.w * 0.52, r.h * 0.52);
    c.fill(own, 3.0, accent.alpha(0.35));
    c.stroke(own, 3.0, accent);
    c.unclip();
    // The lines help to find the middle.
    c.fill(rect(r.x + r.w / 2.0 - 0.5, r.y, 1.0, r.h), 0.0, c.t.ink(0.16));
    c.fill(rect(r.x, r.y + r.h / 2.0 - 0.5, r.w, 1.0), 0.0, c.t.ink(0.16));
    c.stroke(r, 4.0, c.t.ink(0.3));
    c.circle(mx, my, 6.0 + warm, c.t.ink.alpha(1.0));
    for (i, (name, dial)) in [("Left and right", Dial::X), ("Up and down", Dial::Y)].into_iter().enumerate() {
        let y = y + high + 9.0 + i as f32 * 28.0;
        c.text(name, rect(x, y, w, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        panel::number(c, hits, s, x + w, y, &super::editor::dial_text(s, dial), Knob::Dial(dial), false);
    }
    high + 76.0
}

/// Two bars: how large the file is and how large the new one is. Returns the height.
pub fn sizes(c: &mut Canvas, x: f32, y: f32, w: f32, before: u64, after: Option<u64>) -> f32 {
    let accent = c.t.accent.alpha(1.0);
    let most = before.max(after.unwrap_or(0)).max(1) as f32;
    let rows = [("Now", Some(before), c.t.ink(0.30)), ("New", after, accent)];
    for (i, (name, bytes, color)) in rows.into_iter().enumerate() {
        let y = y + i as f32 * 25.0;
        c.text(name, rect(x, y, 40.0, 20.0), Regular, 12.0, Left, c.t.ink(DIM));
        let track = rect(x + 38.0, y + 6.0, w - 38.0 - 66.0, 8.0);
        c.fill(track, 4.0, c.t.ink(0.07));
        let part = c.ease(("size", i), bytes.map_or(0.0, |b| b as f32 / most));
        c.fill(rect(track.x, track.y, (track.w * part).max(if bytes.is_some() { 8.0 } else { 0.0 }), 8.0), 4.0, color);
        let text = bytes.map_or("...".into(), file_size);
        c.text(&text, rect(x + w - 64.0, y, 64.0, 20.0), if i == 1 { Medium } else { Regular }, 12.0, Right, c.t.ink(if bytes.is_some() { TEXT } else { FAINT }));
    }
    54.0
}
