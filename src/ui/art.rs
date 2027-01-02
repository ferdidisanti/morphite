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

pub const TOOLS: [Tool; 9] = [Tool::Convert, Tool::Compress, Tool::Compare, Tool::Pdf, Tool::Gif, Tool::Ascii, Tool::Photo, Tool::Video, Tool::Audio];

/// The group of a tool in the sidebar: the ones that take files as they are, the makers, and the editors.
pub fn tool_group(tool: Tool) -> usize {
    match tool {
        Tool::Convert | Tool::Compress | Tool::Compare => 0,
        Tool::Pdf | Tool::Gif | Tool::Ascii => 1,
        Tool::Photo | Tool::Video | Tool::Audio => 2,
    }
}

pub fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Convert => "Convert",
        Tool::Compress => "Compress",
        Tool::Compare => "Compare",
        Tool::Gif => "GIF Maker",
        Tool::Ascii => "ASCII Maker",
        Tool::Photo => "Image Editor",
        Tool::Video => "Video Editor",
        Tool::Audio => "Audio Editor",
        Tool::Pdf => "PDF Maker",
    }
}

/// What the tool does, in a few words.
pub fn tool_about(tool: Tool) -> &'static str {
    match tool {
        Tool::Convert => "Change the format",
        Tool::Compress => "Make files smaller",
        Tool::Compare => "See what differs",
        Tool::Gif => "Films and pictures in motion",
        Tool::Ascii => "Pictures made of letters",
        Tool::Photo => "Crop, light and colors",
        Tool::Video => "Cut, join and effects",
        Tool::Audio => "Cut, mix and effects",
        Tool::Pdf => "Join and draw on pages",
    }
}

pub fn tool_color(s: &State, tool: Tool) -> Color {
    Color::rgb(s.settings.paint(match tool {
        Tool::Convert => Paint::Accent,
        Tool::Compress => Paint::Compress,
        Tool::Compare => Paint::Compare,
        Tool::Gif => Paint::Gif,
        Tool::Ascii => Paint::Ascii,
        Tool::Photo => Paint::Photo,
        Tool::Video => Paint::Video,
        Tool::Audio => Paint::Audio,
        Tool::Pdf => Paint::Pdf,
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
    sign(c, r, tool, ink, color.alpha(1.0), u, open);
}

/// The sign of a tool on its tile, which has the color `tile`.
fn sign(c: &Canvas, r: Rect, tool: Tool, ink: Color, tile: Color, u: f32, open: f32) {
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
        Tool::Pdf => {
            let d = 0.9 - open * 0.9;
            c.fill(at(4.2 - d, 7.0, 8.0, 10.0), 1.8 * u, full);
            c.circle(r.x + (12.6 - d) * u, r.y + 12.0 * u, 2.4 * u, full);
            c.fill(at(12.4 + d, 7.0, 7.4, 10.0), 1.8 * u, half);
        }
        // Two frames, and the front one plays.
        Tool::Gif => {
            let d = open * 1.2;
            c.fill(at(7.4 + d, 4.6 - d * 0.5, 12.0, 10.6), 2.2 * u, half);
            c.fill(at(4.4 - d * 0.4, 8.4 + d * 0.3, 12.8, 11.2), 2.4 * u, full);
            let (x, y) = (r.x + (10.4 - d * 0.4) * u, r.y + (14.0 + d * 0.3) * u);
            c.solid(x, y, &[(-1.8 * u, -2.7 * u), (2.8 * u, 0.0), (-1.8 * u, 2.7 * u)], tile);
        }
        // Two sliders with their handles.
        Tool::Photo => {
            for (y, from, to) in [(8.6, 9.0, 15.0), (15.4, 15.0, 9.0)] {
                let x = from + (to - from) * open;
                c.fill(at(4.4, y - 0.95, 15.2, 1.9), 0.95 * u, half);
                c.circle(r.x + x * u, r.y + y * u, 3.7 * u, tile);
                c.circle(r.x + x * u, r.y + y * u, 2.8 * u, full);
            }
        }
        // A strip of film above another one, with the line that shows the place.
        Tool::Video => {
            let d = open * 1.6;
            c.fill(at(3.8 - d * 0.5, 6.4, 9.6, 5.0), 1.5 * u, full);
            c.fill(at(14.6 - d * 0.5, 6.4, 5.6 + d * 0.5, 5.0), 1.5 * u, half);
            c.fill(at(3.8, 12.8, 5.6 + d, 5.0), 1.5 * u, half);
            c.fill(at(10.6 + d, 12.8, 9.6 - d, 5.0), 1.5 * u, full);
            c.fill(at(11.0 + d - 1.9, 3.4, 3.8, 17.2), 1.9 * u, tile);
            c.fill(at(11.0 + d - 0.95, 4.0, 1.9, 16.0), 0.95 * u, full);
        }
        // The bars of a sound.
        Tool::Audio => {
            for (i, (h, up)) in [(4.6, 9.0), (10.4, 6.0), (15.0, 9.4), (8.2, 13.6), (4.0, 7.6)].into_iter().enumerate() {
                let h: f32 = h + (up - h) * open;
                c.fill(at(4.2 + i as f32 * 3.4, 12.0 - h / 2.0, 2.0, h), 1.0 * u, if i % 2 == 1 { half } else { full });
            }
        }
        // A grid of dots that grow towards one corner.
        Tool::Ascii => {
            for i in 0..16 {
                let (column, row) = ((i % 4) as f32, (i / 4) as f32);
                let k = (column + row) / 6.0;
                let size = (0.75 + 1.15 * if open > 0.0 { k + (1.0 - 2.0 * k) * open * 0.6 } else { k }) * u;
                c.circle(r.x + (5.7 + column * 4.2) * u, r.y + (5.7 + row * 4.2) * u, size, if k < 0.4 { half } else { full });
            }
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
        Tool::Pdf => {
            let gap = 66.0 - open * 30.0;
            let turn = 0.17 * (1.0 - open * 0.6);
            let kinds = [(-1.0f32, Cat::Image), (1.0, Cat::Document), (0.0, Cat::Data)];
            for (side, cat) in kinds {
                let (mx, my) = (x + side * gap, y + side.abs() * (9.0 - open * 6.0));
                if side == 0.0 {
                    // The PDF that the others become.
                    let r = rect(mx - 43.0, my - 57.0, 86.0, 114.0);
                    c.fill(rect(r.x + 2.0, r.y + 6.0, r.w, r.h), 10.0, BLACK.alpha(0.2));
                    c.fill(r, 10.0, WHITE);
                    let (top, low) = sky(c);
                    scene(c, rect(r.x + 10.0, r.y + 11.0, r.w - 20.0, 38.0), 5.0, top, low);
                    for i in 0..3 {
                        c.fill(rect(r.x + 10.0, r.y + 58.0 + i as f32 * 8.0, [66.0, 58.0, 40.0][i], 3.0), 1.5, BLACK.alpha(0.2));
                    }
                    let label = rect(r.x + 10.0, r.y + 86.0, r.w - 20.0, 19.0);
                    c.fill(label, 5.0, accent);
                    c.text("PDF", label, Medium, 11.5, Center, accent.contrast());
                    continue;
                }
                let color = category_color(cat);
                c.solid(mx + 2.0, my + 5.0, &card(80.0, 104.0, 12.0, side * turn), BLACK.alpha(0.16));
                c.solid(mx, my, &card(80.0, 104.0, 12.0, side * turn), color.mix(BLACK, 0.10));
                c.solid(mx, my, &card(74.0, 98.0, 10.0, side * turn), color.mix(WHITE, 0.10));
                c.icon(category_icon(cat), rect(mx - 24.0, my - 24.0, 48.0, 48.0), 26.0, WHITE.alpha(0.95));
            }
        }
        Tool::Gif => {
            // Frames of one film. The sun moves across them, and the fan opens under the mouse.
            for i in 0..4 {
                let k = i as f32 - 1.5;
                let (w, h) = (112.0, 78.0);
                let r = rect(x + k * (34.0 + open * 9.0) - w / 2.0, y - k * 6.0 - h / 2.0, w, h);
                c.fill(rect(r.x - 4.0, r.y - 1.0, w + 8.0, h + 8.0), 12.0, BLACK.alpha(0.16));
                c.fill(rect(r.x - 4.0, r.y - 4.0, w + 8.0, h + 8.0), 12.0, ground);
                let shade = |color: Color| color.mix(BLACK, 0.30 - 0.10 * i as f32);
                c.shade(r, 8.0, shade(top.0), shade(top.1));
                let t = 0.12 + 0.20 * i as f32;
                c.circle(r.x + w * t, r.y + h * (0.62 - 0.42 * (t * PI).sin()), 6.5, WHITE.alpha(0.92));
                hills(c, r, 8.0, |t| 0.34 + 0.20 * (t * 4.4 + 0.6).sin(), shade(low.0));
                hills(c, r, 8.0, |t| 0.24 + 0.13 * (t * 5.2 + 3.4).sin(), shade(low.1));
            }
            let (px, py) = (x + 51.0 + open * 13.0, y - 9.0);
            c.circle(px, py, 17.0 + open * 2.0, WHITE.alpha(0.95));
            c.solid(px + 1.5, py, &[(-5.0, -7.5), (7.5, 0.0), (-5.0, 7.5)], accent.mix(BLACK, 0.12));
        }
        Tool::Ascii => {
            // A landscape that turns into letters from the left to the right.
            let r = rect(x - 100.0, y - 58.0, 200.0, 116.0);
            let at = r.x + r.w * (0.42 - open * 0.22);
            c.fill(r, 14.0, c.t.base.mix(BLACK, 0.4).alpha(1.0));
            c.clip(rect(r.x, r.y, at - r.x, r.h));
            scene(c, r, 14.0, top, low);
            c.unclip();
            c.clip(rect(at, r.y, r.x + r.w - at, r.h));
            let (across, down) = (25, 12);
            let cell = (r.w / across as f32, (r.h - 6.0) / down as f32);
            for row in 0..down {
                for column in 0..across {
                    let (u, v) = ((column as f32 + 0.5) / across as f32, (row as f32 + 0.5) / down as f32);
                    if r.x + u * r.w < at - cell.0 {
                        continue;
                    }
                    let up = 1.0 - v;
                    let sun = ((u - 0.70) * 1.72).hypot(v - 0.30) < 0.13;
                    let (mark, color) = match () {
                        _ if sun => ("@", WHITE),
                        _ if up < 0.24 + 0.13 * (u * 5.2 + 3.4).sin() => ("#", accent.mix(BLACK, 0.25)),
                        _ if up < 0.34 + 0.20 * (u * 4.4 + 0.6).sin() => ("+", accent),
                        _ if (row + column) % 2 == 0 => (":", accent.mix(WHITE, 0.45).alpha(0.75)),
                        _ => (".", accent.mix(WHITE, 0.45).alpha(0.6)),
                    };
                    c.text(mark, rect(r.x + column as f32 * cell.0 - 2.0, r.y + 3.0 + row as f32 * cell.1 - 3.0, cell.0 + 4.0, cell.1 + 6.0), Medium, 10.5, Center, color);
                }
            }
            c.unclip();
            c.fill(rect(at - 1.0, r.y - 4.0, 2.0, r.h + 8.0), 1.0, WHITE.alpha(0.9));
        }
        Tool::Video => {
            // A film above its timeline. The line that shows the place moves along the clips.
            let r = rect(x - 74.0, y - 66.0, 148.0, 84.0);
            c.fill(rect(r.x + 2.0, r.y + 5.0, r.w, r.h), 11.0, BLACK.alpha(0.16));
            scene(c, r, 11.0, top, low);
            let (px, py) = (x, r.y + r.h / 2.0);
            c.circle(px, py, 15.0 + open * 2.0, WHITE.alpha(0.95));
            c.solid(px + 1.5, py, &[(-4.5, -6.5), (6.5, 0.0), (-4.5, 6.5)], accent.mix(BLACK, 0.3));
            let gap = 3.0 + open * 5.0;
            let mut left = x - 116.0;
            for (i, wide) in [70.0, 96.0, 60.0].into_iter().enumerate() {
                let clip = rect(left, y + 32.0, wide - gap, 32.0);
                c.fill(clip, 7.0, accent.mix(BLACK, 0.12 + 0.12 * i as f32));
                c.clip(clip.inset(3.0, 3.0));
                for k in 0..3 {
                    let small = rect(clip.x + 3.0 + k as f32 * 38.0, clip.y + 3.0, 36.0, 26.0);
                    scene(c, small, 4.0, (top.0.mix(BLACK, 0.12 * i as f32), top.1), low);
                }
                c.unclip();
                left += wide + 3.0;
            }
            let at = x - 30.0 + open * 70.0;
            c.fill(rect(at - 1.25, y + 25.0, 2.5, 46.0), 1.25, WHITE);
            c.circle(at, y + 26.0, 5.0, WHITE);
        }
        Tool::Audio => {
            // The bars of a sound. The part before the line has the color of the tool.
            let count = 44;
            let at = 0.42 + open * 0.24;
            for i in 0..count {
                let t = i as f32 / (count - 1) as f32;
                let loud = (t * PI).sin().powf(0.6) * (0.30 + 0.70 * ((t * 23.0).sin() * (t * 9.0 + 1.0).cos()).abs());
                let h = 8.0 + loud * (88.0 + open * 12.0);
                c.fill(rect(x - 132.0 + t * 260.0, y - h / 2.0, 3.6, h), 1.8, if t < at { accent } else { c.t.ink(0.22) });
            }
            let line = x - 132.0 + at * 260.0;
            c.fill(rect(line - 1.25, y - 58.0, 2.5, 116.0), 1.25, WHITE);
            c.circle(line, y - 58.0, 5.0, WHITE);
        }
        Tool::Photo => {
            // A picture in a frame. Outside of the frame it has no colors.
            let r = rect(x - 104.0, y - 60.0, 208.0, 120.0);
            let (old_top, old_low) = grey_sky(c);
            scene(c, r, 12.0, old_top, old_low);
            let f = r.inset(26.0 - open * 10.0, 16.0 - open * 6.0);
            c.clip(f);
            scene(c, r, 12.0, top, low);
            c.unclip();
            for i in 1..3 {
                let k = i as f32 / 3.0;
                c.fill(rect(f.x + f.w * k - 0.5, f.y, 1.0, f.h), 0.0, WHITE.alpha(0.35));
                c.fill(rect(f.x, f.y + f.h * k - 0.5, f.w, 1.0), 0.0, WHITE.alpha(0.35));
            }
            c.stroke(f, 0.0, WHITE.alpha(0.8));
            for (x, y, dx, dy) in [(f.x, f.y, 1.0, 1.0), (f.x + f.w, f.y, -1.0, 1.0), (f.x, f.y + f.h, 1.0, -1.0), (f.x + f.w, f.y + f.h, -1.0, -1.0)] {
                c.lines(&[(x + dx * 16.0, y), (x, y), (x, y + dy * 16.0)], 3.5, WHITE);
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
    /// A plain line with a round handle, for every number that needs no drawing.
    Soft,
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
    /// A line that gets thicker.
    Wedge,
    /// From clear to solid.
    Clear,
    /// From sharp to soft.
    Blur,
    /// Bars that grow from the middle to both sides, for a number below and above zero.
    Both,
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
            Control::Side | Control::Fps => Look::Soft,
            Control::Kbps => Look::Sound,
            Control::Dpi => Look::Pixels,
            _ => Look::Rise,
        },
        Knob::Num(num) => match num {
            Num::MergeFrame | Num::MergeQuality | Num::MergeFps | Num::PdfMargin | Num::PdfSheet | Num::Radius => Look::Soft,
            Num::MergeFade => Look::Fade,
            Num::MergeSoundCross if s.settings.num(Num::MergeSoundJoin) == 1 => Look::Cross,
            Num::MergeSoundCross => Look::Gap,
            Num::PreviewOpacity | Num::Tint | Num::ImageDim | Num::PanelOpacity | Num::PatternStrength => Look::Clear,
            Num::PreviewBlur => Look::Blur,
            Num::Zoom => Look::Wedge,
            // The tools with many options have plain lines.
            _ if num as usize >= Num::GifShape as usize => Look::Soft,
            _ => Look::Rise,
        },
        Knob::Dial(dial) => match dial {
            Dial::Size => Look::Wedge,
            Dial::Round | Dial::Speed | Dial::Zoom | Dial::Tune(_) | Dial::Look(_) => Look::Soft,
            Dial::Alpha => Look::Clear,
            Dial::Light => Look::Light,
            Dial::Contrast => Look::Contrast,
            Dial::Vivid => Look::Vivid,
            Dial::X | Dial::Y | Dial::Side | Dial::Pitch | Dial::Bass | Dial::Middle | Dial::Treble => Look::Both,
            Dial::Rise => Look::FadeIn,
            Dial::Fall => Look::FadeOut,
            Dial::Fade => Look::Fade,
            Dial::Clean => Look::Noise,
            Dial::Even => Look::Even,
            Dial::Cross => Look::Cross,
            Dial::Long | Dial::Span | Dial::From | Dial::To => Look::Block,
            Dial::Loud => Look::Rise,
        },
        _ => Look::Rise,
    }
}

/// The height of such a drawing in the options, and of a lower one where many are below each other.
pub const DRAWN: f32 = 48.0;
pub const LOW: f32 = 36.0;
/// The height of a plain line.
pub const SOFT: f32 = 22.0;

/// The space between the ends of a slider and the ends of the way that its handle goes.
pub fn end(look: Look) -> f32 {
    if look == Look::Soft { 5.0 } else { 10.0 }
}

/// The height of the slider for a number: `high` for a drawing, and less for a plain line.
pub fn tall(s: &State, knob: Knob, high: f32) -> f32 {
    if look_of(s, knob) == Look::Soft { SOFT } else { high }
}

/// The name of an option, its number and its drawing. Returns the height with the space below.
#[allow(clippy::too_many_arguments)]
pub fn named(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, name: &str, text: &str, part: f32, steps: i32, high: f32, knob: Knob) -> f32 {
    let used = panel::number(c, hits, s, x + w, y, text, knob, false);
    c.text(name, rect(x, y, w - used - 6.0, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
    let high = tall(s, knob, high);
    drawn(c, hits, s, rect(x, y + 29.0, w, high), look_of(s, knob), part, steps, knob);
    29.0 + high + 13.0
}

/// A drawing that works as a slider. Everything up to the handle has the color of the tool. `r` has the width of the
/// option. The mouse can go anywhere on it.
#[allow(clippy::too_many_arguments)]
pub fn drawn(c: &Canvas, hits: &mut Hits, s: &State, r: Rect, look: Look, part: f32, steps: i32, knob: Knob) {
    let track = r.inset(end(look), 0.0);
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
    if look == Look::Soft {
        // A number that goes both ways has its zero inside of the line.
        let zero = match knob {
            Knob::Num(num) if super::studio::owns(num) && num.range().min < 0 => Some(num.range()),
            _ => None,
        };
        return soft(c, r, track.x + track.w * part, zero.map(|z| track.x + track.w * -z.min as f32 / (z.max - z.min) as f32), warm);
    }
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
        Look::Soft => {}
        Look::Rise => bars(7.0, 4.0, true, &|t, x| (0.16 + 0.84 * (0.12 * t + 0.88 * t * t), ink(x))),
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
        Look::Wedge => {
            let line = |to: f32, color: Color| {
                let k = |x: f32| 1.0 + (high / 2.0 - 1.0) * ((x - track.x) / track.w).clamp(0.0, 1.0);
                c.solid(0.0, 0.0, &[(track.x, mid - 1.0), (to, mid - k(to)), (to, mid + k(to)), (track.x, mid + 1.0)], color);
            };
            line(track.x + track.w, rest);
            line(at.max(track.x + 0.5), accent.alpha(0.9));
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

/// A line with a handle at `at` and a small space on both sides of it. The color starts at `zero`, or at the left end.
fn soft(c: &Canvas, r: Rect, at: f32, zero: Option<f32>, warm: f32) {
    let mid = r.y + r.h / 2.0;
    let line = rect(r.x, mid - 4.0, r.w, 8.0);
    let half = 5.0 + 0.5 * warm;
    let gap = half + 3.0;
    let (on, off) = (c.t.accent.alpha(1.0), c.t.ink(0.13 + 0.05 * warm));
    let left = zero.map_or(r.x, |z| z.min(at - gap));
    let right = zero.map_or(at + gap, |z| z.max(at + gap));
    for (from, to, color) in [(r.x, left, off), (left, at - gap, on), (at + gap, right, on), (right, r.x + r.w, off)] {
        if to - from > 0.5 {
            // The line is round at its own ends and straight next to the handle.
            c.clip(rect(from, line.y, to - from, line.h));
            c.fill(line, 4.0, color);
            c.unclip();
        }
    }
    c.fill(rect(at - half, mid - 9.0 - 0.5 * warm, half * 2.0, 18.0 + warm), half, c.t.ink.alpha(1.0));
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
        // The shape of a GIF.
        (Num::GifShape, 0) => c.dashes(rect(x - 15.0, y - 11.0, 30.0, 22.0), 2.5, accent),
        (Num::GifShape, 1) => page(x, y, 24.0, 24.0, accent),
        (Num::GifShape, 2) => page(x, y, 17.0, 30.0, accent),
        (Num::GifShape, _) => page(x, y, 35.0, 20.0, accent),
        // The way that a film plays.
        (Num::GifMotion, _) => {
            for (on, side) in [(i != 1, 1.0), (i != 0, -1.0)] {
                if on {
                    let y = y + if i == 2 { -6.0 * side } else { 0.0 };
                    c.lines(&[(x - 14.0, y), (x + 14.0, y)], 2.0, accent);
                    c.lines(&[(x + side * 8.5, y - 5.0), (x + side * 14.0, y), (x + side * 8.5, y + 5.0)], 2.0, accent);
                }
            }
        }
        // The orientation of the pages.
        (Num::PdfTurn, 1) => page(x, y, 21.0, 29.0, accent),
        (Num::PdfTurn, 2) => page(x, y, 29.0, 21.0, accent),
        (Num::PdfTurn, _) => {
            page(x - 13.0, y, 18.0, 25.0, accent);
            page(x + 11.0, y + 3.5, 25.0, 18.0, soft);
        }
        // The size of the pages.
        (Num::PdfPaper, 0) => {
            page(x - 17.0, y + 4.0, 11.0, 15.0, soft);
            page(x, y, 17.0, 23.0, accent);
            page(x + 18.0, y + 6.0, 14.0, 11.0, soft);
        }
        (Num::PdfPaper, 1) => {
            page(x, y - 8.5, 24.0, 11.0, accent);
            page(x, y + 6.5, 24.0, 15.0, soft);
        }
        (Num::PdfPaper, _) => {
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

/// Two bars: how large the file is and how large the new one is. `all` is for the whole list. Returns the height.
pub fn sizes(c: &mut Canvas, x: f32, y: f32, w: f32, before: u64, after: Option<u64>, all: bool) -> f32 {
    let accent = c.t.accent.alpha(1.0);
    let most = before.max(after.unwrap_or(0)).max(1) as f32;
    let rows = [("Now", Some(before).filter(|b| *b > 0), c.t.ink(0.30)), ("New", after, accent)];
    for (i, (name, bytes, color)) in rows.into_iter().enumerate() {
        let y = y + i as f32 * 25.0;
        c.text(name, rect(x, y, 40.0, 20.0), Regular, 12.0, Left, c.t.ink(DIM));
        let track = rect(x + 38.0, y + 6.0, w - 38.0 - 66.0, 8.0);
        c.fill(track, 4.0, c.t.ink(0.07));
        let part = c.ease(("size", i, all), bytes.map_or(0.0, |b| b as f32 / most));
        c.fill(rect(track.x, track.y, (track.w * part).max(if bytes.is_some() { 8.0 } else { 0.0 }), 8.0), 4.0, color);
        let text = bytes.map_or("...".into(), file_size);
        c.text(&text, rect(x + w - 64.0, y, 64.0, 20.0), if i == 1 { Medium } else { Regular }, 12.0, Right, c.t.ink(if bytes.is_some() { TEXT } else { FAINT }));
    }
    54.0
}

/// Stands for the preview while there is no file: a picture before and after, or a sound.
pub fn example(c: &mut Canvas, s: &State, r: Rect) {
    let radius = small_radius(c);
    if s.tool == Tool::Audio {
        c.fill(r, radius, c.t.ink(0.045));
        let n = (r.w / 6.0) as usize;
        for i in 0..n {
            let t = i as f32 / n as f32;
            let high = r.h * (0.12 + 0.55 * ((t * 19.0).sin() * (t * 47.0).cos()).abs() * (t * std::f32::consts::PI).sin());
            c.fill(rect(r.x + 3.0 + i as f32 * 6.0, r.y + (r.h - high) / 2.0, 3.0, high), 1.5, c.t.accent.alpha(0.45));
        }
        return;
    }
    let line = (r.x + r.w / 2.0).round();
    let sides = [(rect(r.x, r.y, line - r.x, r.h), grey_sky(c)), (rect(line, r.y, r.x + r.w - line, r.h), sky(c))];
    for (side, (top, low)) in sides {
        c.clip(side);
        scene(c, r, radius, top, low);
        c.unclip();
    }
    c.fill(r, radius, c.t.base.alpha(0.35));
    c.fill(rect(line - 1.0, r.y, 2.0, r.h), 0.0, WHITE.alpha(0.6));
}

/// The two numbers of a field: from left to right, and from the bottom to the top. The mouse pulls the handle.
pub fn two_way(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, nums: [(&str, Num); 2]) -> f32 {
    const HIGH: f32 = 138.0;
    let r = rect(x, y, w, HIGH);
    let knob = Knob::Both(nums[0].1, nums[1].1);
    let held = s.held.is_some_and(|h| h.0 == knob);
    let hover = hits.add(r, Hit::Slide(knob));
    let warm = c.ease_on((knob, "warm"), hover || held);
    // The ground shows what each corner does.
    let radius = small_radius(c);
    match nums[0].1 {
        Num::PhotoWarmth => {
            let n = (w / 4.0) as usize;
            c.fill(r, radius, c.t.base.mix(c.t.ink, 0.06).alpha(1.0));
            c.clip(r);
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32;
                let side = if t < 0.5 { Color::rgb(0x3B82F6) } else { Color::rgb(0xF59E0B) };
                let part = rect(x + w * i as f32 / n as f32, y, w / n as f32 + 0.5, HIGH);
                let k = (t - 0.5).abs() * 0.75;
                // The columns overlap a little, so their colors are solid.
                let ground = c.t.base.mix(c.t.ink, 0.06);
                c.shade(part, 0.0, ground.mix(side.mix(Color::rgb(0xD946EF), 0.45), k + 0.10).alpha(1.0), ground.mix(side.mix(Color::rgb(0x22C55E), 0.45), k + 0.10).alpha(1.0));
            }
            c.unclip();
        }
        _ => {
            c.fill(r, radius, c.t.ink(0.05));
            // Bars from dark to light. Above, the steps between them are hard, and below they are soft.
            let n = 12;
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32;
                let step = rect(x + 8.0 + (w - 16.0) * i as f32 / n as f32, y + 8.0, (w - 16.0) / n as f32 - 2.0, HIGH - 16.0);
                c.shade(step, 3.0, c.t.ink(if t < 0.5 { 0.02 } else { 0.30 }), c.t.ink(0.06 + 0.12 * t));
            }
        }
    }
    c.fill(rect(x + w / 2.0 - 0.5, y + 6.0, 1.0, HIGH - 12.0), 0.0, c.t.ink(0.22));
    c.fill(rect(x + 6.0, y + HIGH / 2.0 - 0.5, w - 12.0, 1.0), 0.0, c.t.ink(0.22));
    let part = |c: &mut Canvas, num: Num| {
        let range = num.range();
        let part = (s.settings.num(num) - range.min) as f32 / (range.max - range.min) as f32;
        if held { part } else { c.ease((num, "way"), part) }
    };
    let (px, py) = (part(c, nums[0].1), part(c, nums[1].1));
    let (mx, my) = (x + PAD_EDGE + (w - 2.0 * PAD_EDGE) * px, y + HIGH - PAD_EDGE - (HIGH - 2.0 * PAD_EDGE) * py);
    c.circle(mx, my + 1.0, 10.0 + warm, BLACK.alpha(0.35));
    c.circle(mx, my, 9.0 + warm, WHITE);
    c.circle(mx, my, 5.0, c.t.accent.alpha(1.0));
    for (i, (name, num)) in nums.into_iter().enumerate() {
        let y = y + HIGH + 9.0 + i as f32 * 28.0;
        c.text(name, rect(x, y, w, 24.0), Regular, 12.5, Left, c.t.ink(DIM + 0.15));
        panel::number(c, hits, s, x + w, y, &super::studio::shown(num, s.settings.num(num)), Knob::Num(num), false);
    }
    HIGH + 68.0
}

/// The space between the edge of such a field and the ends of its numbers.
pub const PAD_EDGE: f32 = 12.0;

/// Five handles on one line, from the darkest parts of a picture to the brightest. The mouse pulls each of them up or down.
pub fn light_curve(c: &mut Canvas, s: &State, hits: &mut Hits, x: f32, y: f32, w: f32, nums: [(&str, Num); 5]) -> f32 {
    const HIGH: f32 = 138.0;
    let r = rect(x, y, w, HIGH);
    c.fill(r, small_radius(c), c.t.ink(0.045));
    let wide = w / 5.0;
    // The ground goes from dark to bright, like the parts of the picture.
    for i in 0..5 {
        c.fill(rect(x + wide * i as f32 + 2.0, y + HIGH - 7.0, wide - 4.0, 4.0), 2.0, c.t.ink(0.06 + 0.17 * i as f32));
    }
    let zero = y + HIGH / 2.0;
    let mut points = [(0.0f32, 0.0f32); 5];
    let mut warms = [0.0f32; 5];
    for (i, (_, num)) in nums.into_iter().enumerate() {
        let column = rect(x + wide * i as f32, y, wide, HIGH);
        let knob = Knob::Lift(num);
        let held = s.held.is_some_and(|h| h.0 == knob);
        let hover = hits.add(column, Hit::Slide(knob));
        warms[i] = c.ease_on((knob, "warm"), hover || held);
        c.fill(column.inset(1.0, 1.0), 5.0, c.t.ink(0.05 * warms[i]));
        let range = num.range();
        let part = (s.settings.num(num) - range.min) as f32 / (range.max - range.min) as f32;
        let part = if held { part } else { c.ease((num, "lift"), part) };
        points[i] = (column.x + wide / 2.0, y + HIGH - PAD_EDGE - (HIGH - 2.0 * PAD_EDGE) * part);
    }
    c.fill(rect(x + 6.0, zero - 0.5, w - 12.0, 1.0), 0.0, c.t.ink(0.2));
    // A soft line through all handles.
    let high = |t: f32| {
        let i = (t.floor() as i32).clamp(0, 3);
        let k = t - i as f32;
        let p = |i: i32| points[i.clamp(0, 4) as usize].1;
        let (a, b, d, e) = (p(i - 1), p(i), p(i + 1), p(i + 2));
        let v = b + 0.5 * k * (d - a + k * (2.0 * a - 5.0 * b + 4.0 * d - e + k * (3.0 * (b - d) + e - a)));
        v.clamp(y + 4.0, y + HIGH - 4.0)
    };
    let accent = c.t.accent.alpha(1.0);
    let line: Vec<_> = (0..=64).map(|i| i as f32 / 64.0).map(|t| (points[0].0 + (points[4].0 - points[0].0) * t, high(t * 4.0))).collect();
    for &(px, py) in &line {
        c.fill(rect(px - 1.0, py.min(zero), 2.0, (py - zero).abs()), 0.0, accent.alpha(0.20));
    }
    c.lines(&line, 2.0, accent);
    for (i, (name, num)) in nums.into_iter().enumerate() {
        let (px, py) = points[i];
        c.circle(px, py, 7.0 + warms[i], c.t.ink.alpha(1.0));
        c.circle(px, py, 3.2, accent);
        // In a narrow panel the longest name gets smaller.
        let size = 10.5 * ((wide - 3.0) / c.measure(name, Regular, 10.5)).min(1.0);
        c.text(name, rect(px - wide / 2.0 - 6.0, y + HIGH + 4.0, wide + 12.0, 18.0), Regular, size, Center, c.t.ink(DIM + 0.1 + 0.2 * warms[i]));
        let text = super::studio::shown(num, s.settings.num(num));
        let used = panel::number_width(c, s, &text, Knob::Num(num), false);
        panel::number(c, hits, s, px + used / 2.0, y + HIGH + 22.0, &text, Knob::Num(num), false);
    }
    HIGH + 54.0
}

/// A small drawing of a style of ASCII Maker.
pub fn style_picture(c: &mut Canvas, style: usize, r: Rect, ink: Color) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let soft = |k: f32| ink.alpha(ink.3 * k);
    let letters = |c: &mut Canvas, lines: [&str; 3]| {
        for (i, line) in lines.into_iter().enumerate() {
            c.text(line, rect(r.x - 4.0, y - 17.0 + i as f32 * 9.5, r.w + 8.0, 15.0), Medium, 9.5, Center, soft(0.55 + 0.22 * i as f32));
        }
    };
    let grid = |f: &dyn Fn(i32, i32, f32, f32)| {
        for row in 0..4 {
            for column in 0..6 {
                f(column, row, x - 17.5 + column as f32 * 7.0, y - 10.5 + row as f32 * 7.0);
            }
        }
    };
    match style {
        0 => letters(c, [". : - =", "+ * # %", "% @ @ #"]),
        1 => letters(c, ["; r x n", "Z O b k", "$ B W &"]),
        2 => {
            for i in 0..4 {
                c.fill(rect(x - 18.0 + i as f32 * 9.0, y - 11.0, 9.2, 22.0), 0.0, soft(0.2 + 0.26 * i as f32));
            }
        }
        3 => {
            for (i, letter) in ["A", "S", "C"].into_iter().enumerate() {
                let t = rect(x - 20.0 + i as f32 * 14.0, y - 6.5, 12.5, 13.0);
                c.fill(t, 2.5, soft(0.35 + 0.3 * i as f32));
                c.text(letter, t.inset(-3.0, -2.0), Medium, 9.5, Center, c.t.base.alpha(1.0));
            }
        }
        4 => letters(c, [".     '", "  +   .", "'   *  "]),
        5 => letters(c, ["0 1 1 0", "1 0 0 1", "0 1 0 1"]),
        6 => grid(&|a, b, px, py| if (a * 5 + b * 3) % 7 != 0 { c.circle(px + if a % 2 == 0 { 1.2 } else { -1.2 }, py, 1.4, ink) }),
        7 => grid(&|a, _, px, py| c.circle(px, py, 0.8 + a as f32 * 0.5, ink)),
        8 => grid(&|a, b, px, py| if (a + b) % 2 == 0 || a > 3 && b % 2 == 0 { c.fill(rect(px - 3.5, py - 3.5, 7.0, 7.0), 0.0, ink) }),
        9 => {
            for row in 0..3 {
                for k in 0..3 {
                    let from = x - 20.0 + k as f32 * 14.0 - if row % 2 == 0 { 0.0 } else { 5.0 };
                    c.fill(rect(from, y - 12.0 + row as f32 * 8.5, 12.5, 7.0), 1.5, soft(0.45 + 0.18 * ((k + row) % 3) as f32));
                }
            }
        }
        10 => {
            for i in 0..26 {
                let (a, b) = ((i * 37 % 97) as f32 / 97.0, (i * 53 % 89) as f32 / 89.0);
                c.circle(x - 19.0 + a * 38.0, y - 13.0 + b * 26.0, 0.8 + (i % 3) as f32 * 0.6, soft(0.5 + 0.25 * (i % 3) as f32));
            }
        }
        11 => {
            c.fill(rect(x - 18.0, y - 12.0, 36.0, 24.0), 2.5, soft(0.28));
            for i in 0..5 {
                for side in [y - 10.0, y + 7.0] {
                    c.fill(rect(x - 15.5 + i as f32 * 7.0, side, 3.0, 3.0), 0.8, ink);
                }
            }
        }
        12 => grid(&|a, b, px, py| if a < 3 || (a * 3 + b * 5) % 4 == 0 { c.fill(rect(px - 2.5 + (a * b % 3) as f32, py - 2.5, 4.6, 4.6), 0.0, soft(1.0 - a as f32 * 0.13)) }),
        _ => c.text("A z", r, Medium, 14.0, Center, ink),
    }
}

/// A small drawing of an effect that ASCII Maker or Image Editor puts on a picture.
pub fn extra_picture(c: &mut Canvas, num: Num, r: Rect, ink: Color) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let soft = |k: f32| ink.alpha(ink.3 * k);
    let f = rect(x - 18.0, y - 12.0, 36.0, 24.0);
    match num {
        Num::AsciiBloom => {
            for (size, k) in [(13.0, 0.16), (9.5, 0.3), (6.0, 1.0)] {
                c.circle(x, y, size, soft(k));
            }
        }
        Num::AsciiLines => (0..6).for_each(|i| c.fill(rect(f.x, f.y + i as f32 * 4.4, f.w, 2.0), 0.0, soft(0.9))),
        Num::AsciiCurve => {
            let side = |k: f32| (0..=12).map(move |i| (i as f32 / 12.0 * 2.0 - 1.0, k));
            let top: Vec<_> = side(-1.0).chain(side(1.0).map(|(a, b)| (-a, b))).map(|(a, b)| (x + a * 17.0, y + b * (12.0 - 3.0 * a * a))).collect();
            c.sketch(0.0, 0.0, &top, true, 1.5, ink);
        }
        Num::AsciiFringe => {
            for (d, color) in [(-2.5, Color::rgb(0xFF4D6D)), (2.5, Color::rgb(0x22D3EE)), (0.0, ink)] {
                c.ring(x + d, y, 9.0, 1.8, color.alpha(ink.3 * 0.9));
            }
        }
        Num::AsciiVignette | Num::PhotoVignette => {
            c.fill(f, 3.0, soft(0.22));
            c.circle(x, y, 11.0, soft(0.3));
            c.circle(x, y, 7.0, soft(0.9));
        }
        Num::AsciiGrain | Num::PhotoGrain => {
            for i in 0..46 {
                let (a, b) = ((i * 37 % 97) as f32 / 97.0, (i * 53 % 89) as f32 / 89.0);
                c.fill(rect(f.x + a * (f.w - 2.0), f.y + b * (f.h - 2.0), 1.7, 1.7), 0.0, soft(0.4 + 0.3 * (i % 3) as f32));
            }
        }
        Num::AsciiFlicker => (0..5).for_each(|i| c.fill(rect(f.x + i as f32 * 7.4, f.y, 6.2, f.h), 1.0, soft([0.9, 0.25, 0.7, 0.4, 1.0][i]))),
        Num::AsciiTwinkle => {
            for (dx, dy, size) in [(-9.0, 3.0, 5.0), (5.0, -4.0, 8.0), (13.0, 7.0, 3.5)] {
                let star: Vec<_> = (0..8).map(|i| (i as f32 * PI / 4.0, if i % 2 == 0 { size } else { size * 0.28 })).map(|(a, d)| (a.cos() * d, a.sin() * d)).collect();
                c.solid(x + dx, y + dy, &star, ink);
            }
        }
        Num::PhotoClarity => {
            hills(c, f, 3.0, |t| 0.52 + 0.28 * (t * 5.0 + 0.4).sin(), soft(0.35));
            hills(c, f, 3.0, |t| 0.30 + 0.20 * (t * 6.0 + 3.0).sin(), ink);
        }
        Num::PhotoSharpen => c.sketch(x, y + 1.0, &[(0.0, -11.0), (12.0, 9.0), (-12.0, 9.0)], true, 1.8, ink),
        Num::PhotoSmooth => {
            for i in 0..14 {
                let (a, b) = ((i * 37 % 97) as f32 / 97.0, (i * 53 % 89) as f32 / 89.0);
                c.fill(rect(f.x + a * 15.0, f.y + b * (f.h - 2.0), 1.7, 1.7), 0.0, soft(0.8));
            }
            c.fill(rect(x, f.y, 18.0, f.h), 3.0, soft(0.6));
        }
        Num::PhotoBlur => (0..5).for_each(|i| c.circle(x, y, 13.0 - i as f32 * 2.2, soft(0.17))),
        _ => c.shade(f, 3.0, soft(0.75), soft(0.12)),
    }
}

/// A slider like a ruler. Its zero is in the middle, and longer lines stand at each third of the way.
pub fn ruler(c: &Canvas, s: &State, hits: &mut Hits, r: Rect, num: Num) {
    let knob = Knob::Num(num);
    let track = r.inset(7.0, 0.0);
    let hover = hits.add(rect(track.x - 8.0, r.y - 4.0, track.w + 16.0, r.h + 8.0), Hit::Slide(knob));
    let held = s.held.is_some_and(|h| h.0 == knob);
    let warm = c.ease_on((knob, "warm"), hover || held);
    let range = num.range();
    let part = (s.settings.num(num) - range.min) as f32 / (range.max - range.min) as f32;
    let part = if held { part } else { c.ease((knob, "part"), part) };
    let (at, zero, line) = (track.x + track.w * part, track.x + track.w / 2.0, r.y + r.h - 8.0);
    const LINES: i32 = 36;
    for i in 0..=LINES {
        let x = track.x + track.w * i as f32 / LINES as f32;
        let (high, k) = match (i - LINES / 2).abs() {
            0 => (12.0, 0.75),
            n if n % 6 == 0 => (8.0, 0.4),
            _ => (5.0, 0.22),
        };
        let passed = x > zero.min(at) - 0.5 && x < zero.max(at) + 0.5 && (at - zero).abs() > 1.0;
        c.fill(rect(x - 0.6, line - 9.0 - high, 1.2, high), 0.6, if passed { c.t.accent.alpha(0.55 + k * 0.6) } else { c.t.ink(k) });
    }
    c.fill(rect(r.x, line - 2.0, r.w, 4.0), 2.0, c.t.ink(0.16 + 0.05 * warm));
    c.fill(rect(at.min(zero), line - 2.0, (at - zero).abs(), 4.0), 2.0, c.t.accent.alpha(1.0));
    knob_at(c, at, line, warm);
}

/// The round handle of a slider: the color of the tool in a ring.
pub fn knob_at(c: &Canvas, x: f32, y: f32, warm: f32) {
    c.circle(x, y, 8.5, c.t.base.mix(c.t.ink, 0.24).alpha(1.0));
    c.circle(x, y, 4.6 + 1.2 * warm, c.t.accent.alpha(1.0));
}

/// A frame with the shape of a part of the picture. The ones for other sites show what they are for.
pub fn shape_picture(c: &mut Canvas, i: usize, r: Rect, ink: Color) {
    use super::photo::{SHAPES, SOCIAL};
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let soft = ink.alpha(ink.3 * 0.45);
    let Some(k) = SHAPES[i].1 else {
        let f = rect(x - 12.0, y - 9.5, 24.0, 19.0);
        if i == 0 {
            // A frame that the user pulls to any shape.
            c.dashes(f, 2.5, ink);
            c.solid(f.x + f.w, f.y + f.h, &[(-7.0, 1.5), (1.5, 1.5), (1.5, -7.0)], ink);
        } else {
            c.stroke(f, 2.5, ink);
            c.circle(f.x + 7.0, f.y + 6.0, 1.8, ink);
            c.lines(&[(f.x + 3.0, f.y + 15.5), (f.x + 9.0, f.y + 9.5), (f.x + 13.0, f.y + 13.0), (f.x + 16.5, f.y + 9.5), (f.x + 21.0, f.y + 14.5)], 1.4, ink);
        }
        return;
    };
    let (w, h) = if k > 1.0 { (28.0f32.min(20.0 * k), 28.0f32.min(20.0 * k) / k) } else { (24.0 * k, 24.0) };
    let h = h.max(8.0);
    let f = rect(x - w / 2.0, y - h / 2.0, w, h);
    c.stroke(f, 2.5, ink);
    if i < SOCIAL {
        return;
    }
    match SHAPES[i].0 {
        // A story has a line for its time and a round picture.
        "Instagram story" => {
            c.fill(rect(f.x + 3.0, f.y + 3.5, f.w - 6.0, 1.3), 0.6, ink);
            c.circle(x, y + 2.0, 3.0, soft);
        }
        "YouTube" => c.solid(x + 0.5, y, &[(-3.0, -4.0), (4.0, 0.0), (-3.0, 4.0)], ink),
        // A header has the picture of its owner at the lower left.
        name if name.ends_with("cover") => c.circle(f.x + 7.0, f.y + f.h, 4.0, ink),
        // A post has its picture above a line of text.
        _ => {
            c.fill(rect(f.x + 3.5, f.y + 3.5, f.w - 7.0, f.h - 10.0), 1.0, soft);
            c.fill(rect(f.x + 3.5, f.y + f.h - 4.8, f.w - 11.0, 1.3), 0.6, ink);
        }
    }
}

/// The two quarter turns, the mirror and the flip of Image Editor.
pub fn turn_picture(c: &mut Canvas, what: usize, r: Rect, ink: Color) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let soft = ink.alpha(ink.3 * 0.4);
    if what < 2 {
        let side = if what == 0 { -1.0 } else { 1.0 };
        let arc: Vec<_> = (0..=24).map(|i| -2.6 + i as f32 * 0.19).map(|a| (side * 9.0 * a.cos(), 9.0 * a.sin())).collect();
        c.sketch(x, y, &arc, false, 1.7, ink);
        let (ex, ey) = arc[24];
        c.sketch(x, y, &[(ex + side * 6.5, ey - 1.0), (ex, ey), (ex + side * 0.5, ey - 6.5)], false, 1.7, ink);
        return;
    }
    let across = what == 2;
    let put = |a: f32, b: f32| if across { (a, b) } else { (b, a) };
    c.solid(x, y, &[put(-3.0, -9.0), put(-3.0, 9.0), put(-15.0, 9.0)], ink);
    c.solid(x, y, &[put(3.0, -9.0), put(3.0, 9.0), put(15.0, 9.0)], soft);
    let line = if across { rect(x - 0.6, y - 13.0, 1.2, 26.0) } else { rect(x - 13.0, y - 0.6, 26.0, 1.2) };
    c.fill(line, 0.0, soft);
}
