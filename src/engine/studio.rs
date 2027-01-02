//! GIF Maker, ASCII Maker and the preview of Image Editor. FFmpeg decodes the video, Morphite draws every picture, and the preview uses the same code.

use super::files::{self, Pic};
use super::letters::{self, Caption};
use super::options::Options;
use super::{CANCELLED, Event, Job, Outcome, Res, end_pools, engines, err, image, make_work_dir, media, merge, paint, photo, place, pool, process};
use super::preview::Pixels;
use crate::formats::{Family, Fmt, by_name, detect, split_name};
use crate::settings::{Flag, Num, Paint, Settings, Tool};
use ::image::ImageFormat;
use morphite_pixels::ascii::{self, Look, Style};
use morphite_pixels::effects::{self, Moment};
use morphite_pixels::frame::Frame;
use morphite_pixels::gifs::{self, Colors, Count, Dither, Palette};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

pub const SPEEDS: [f64; 11] = [0.25, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 8.0, 16.0, 32.0, 64.0];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the user wants from a file.
#[derive(Clone, PartialEq)]
pub struct Order {
    /// GIF Maker, ASCII Maker or Image Editor.
    pub tool: Tool,
    pub settings: Settings,
    /// The first and the last second.
    pub range: Option<(f64, f64)>,
    /// The effects of a GIF with several of them.
    pub effects: Vec<usize>,
    /// Image Editor: the part that stays, and if the preview shows all of the picture while the user chooses it.
    pub crop: [f32; 4],
    pub whole: bool,
    /// Image Editor: the changes of each file, when the new pictures are made.
    pub edits: Vec<(PathBuf, photo::Edit)>,
}

impl Order {
    pub fn new(tool: Tool, settings: Settings) -> Order {
        Order { tool, settings, range: None, effects: vec![], crop: photo::WHOLE, whole: false, edits: vec![] }
    }

    fn num(&self, num: Num) -> i32 {
        self.settings.num(num)
    }

    fn gif(&self) -> bool {
        self.tool == Tool::Gif
    }

    /// The format of the new file. `moves` is true for a video and for an animation.
    pub fn to(&self, moves: bool) -> Fmt {
        let id = match self.tool {
            Tool::Gif if self.num(Num::GifMany) == 2 => "jpg",
            Tool::Gif => ["gif", "mp4", "webp"][self.num(Num::GifFormat) as usize],
            // Its format depends on the file, so `photo::to` knows it.
            Tool::Photo => "png",
            _ if moves || self.settings.on(Flag::AsciiAnimate) => ["mp4", "gif", "webp"][self.num(Num::AsciiFilm) as usize],
            _ => ["png", "jpg", "webp", "txt"][self.still_kind() as usize],
        };
        by_name(id).expect("the list has these formats")
    }

    /// Only styles with letters can become text.
    pub fn still_kind(&self) -> i32 {
        let text = Style::ALL[self.num(Num::AsciiStyle) as usize].text();
        self.num(Num::AsciiStill).min(if text { 3 } else { 2 })
    }
}

/// True if the two tools can work with a file.
pub fn fits(f: Fmt, ffmpeg: bool) -> bool {
    match f.family {
        Family::Image => true,
        Family::Video => ffmpeg,
        _ => false,
    }
}

enum Source {
    Still(Arc<Frame>),
    /// The second at which each picture starts.
    Pictures(Vec<(f64, Arc<Frame>)>),
    Video,
}

/// A file that is ready to be decoded.
pub struct Clip {
    path: PathBuf,
    source: Source,
    pub seconds: f64,
    pub size: (u32, u32),
    fps: f64,
    sound: bool,
}

impl Clip {
    pub fn open(path: &Path) -> Res<Clip> {
        let from = detect(path).ok_or("Unknown file type")?;
        let video = |path: &Path| -> Res<Clip> {
            let f = media::facts(path).ok_or("Cannot read this file")?;
            let size = f.size.ok_or("The file has no picture")?;
            Ok(Clip { path: path.into(), source: Source::Video, seconds: f.seconds, size, fps: f.fps, sound: f.rows.iter().any(|r| r.0 == "Audio") })
        };
        if from.family == Family::Video {
            return video(path);
        }
        if from.family != Family::Image {
            return Err(format!("{} files have no picture that moves", from.name));
        }
        let kind = files::sniff(path);
        if files::is_animated(path, kind) {
            if kind == Some(ImageFormat::Gif) && engines().ffmpeg {
                return video(path);
            }
            let (mut at, mut list) = (0.0, vec![]);
            for f in files::frames(path, kind)? {
                let f = f.map_err(err("Cannot read the picture"))?;
                let (a, b) = f.delay().numer_denom_ms();
                let img = f.into_buffer();
                list.push((at, Arc::new(Frame::from_bytes(img.width() as usize, img.height() as usize, &img))));
                // Browsers show very short times as a tenth of a second.
                let time = a as f64 / b.max(1) as f64 / 1000.0;
                at += if time < 0.011 { 0.1 } else { time };
            }
            let first = list.first().ok_or("The file has no pictures")?;
            let (size, count) = ((first.1.w as u32, first.1.h as u32), list.len());
            return Ok(Clip { path: path.into(), source: Source::Pictures(list), seconds: at, size, fps: count as f64 / at, sound: false });
        }
        Clip::first(path)
    }

    /// The first picture of a file, for Image Editor.
    fn first(path: &Path) -> Res<Clip> {
        let img = image::look(path, 4096, 0.0).ok_or("Cannot read this picture")?.into_rgba8();
        let size = image::header(path).map_or((img.width(), img.height()), |h| (h.0, h.1));
        let still = Frame::from_bytes(img.width() as usize, img.height() as usize, &img);
        Ok(Clip { path: path.into(), source: Source::Still(Arc::new(still)), seconds: 0.0, size, fps: 0.0, sound: false })
    }

    fn of(path: &Path, tool: Tool) -> Res<Clip> {
        if tool == Tool::Photo { Clip::first(path) } else { Clip::open(path) }
    }

    fn still(&self) -> Option<&Arc<Frame>> {
        if let Source::Still(f) = &self.source { Some(f) } else { None }
    }

    pub fn moves(&self) -> bool {
        !matches!(self.source, Source::Still(_))
    }
}

/// How a file becomes a row of pictures: which part, how fast, how large, and how many.
#[derive(Clone, PartialEq, Debug)]
struct Cut {
    start: f64,
    end: f64,
    speed: f64,
    fps: f64,
    /// The pictures of one way through the part.
    count: usize,
    /// The part of each picture that stays: left, top, width and height.
    crop: [u32; 4],
    /// The size of the decoded pictures, and of the new ones.
    from: (usize, usize),
    to: (usize, usize),
}

/// The new size, without any limit for the preview.
pub fn new_size(order: &Order, (w, h): (u32, u32), moves: bool) -> (usize, usize) {
    if order.tool == Tool::Photo {
        return photo::new_size(&order.settings, order.crop, (w as usize, h as usize));
    }
    let [_, _, cw, ch] = crop(order, (w, h));
    let (mut w, mut h) = (cw as f64, ch as f64);
    if order.gif() {
        let wide = order.num(Num::GifWidth) as f64;
        (w, h) = (wide, h * wide / w);
    } else {
        let short = [0.0, 720.0, 1080.0, 2160.0][order.num(Num::AsciiSize) as usize];
        if short > 0.0 {
            let k = short / w.min(h);
            (w, h) = (w * k, h * k);
        }
    }
    let k = (8192.0 / w.max(h)).min(1.0);
    // A film needs even sides.
    let even = order.to(moves).id == "mp4";
    let side = |v: f64| if even { ((v * k / 2.0).round() as usize * 2).max(2) } else { ((v * k).round() as usize).max(2) };
    (side(w), side(h))
}

fn crop(order: &Order, (w, h): (u32, u32)) -> [u32; 4] {
    let shape = if order.gif() { order.num(Num::GifShape) } else { 0 };
    let ratio = match shape {
        1 => 1.0,
        2 => 9.0 / 16.0,
        3 => 16.0 / 9.0,
        _ => return [0, 0, w.max(1), h.max(1)],
    };
    let (cw, ch) = if w as f64 / h as f64 > ratio { ((h as f64 * ratio).round() as u32, h) } else { (w, (w as f64 / ratio).round() as u32) };
    let (cw, ch) = (cw.max(1), ch.max(1));
    let at = order.num(Num::GifShift) as f64 / 100.0;
    [((w - cw) as f64 * at) as u32, ((h - ch) as f64 * at) as u32, cw, ch]
}

impl Cut {
    fn new(clip: &Clip, order: &Order, limit: u32) -> Cut {
        let gif = order.gif();
        let (mut start, mut end, mut speed) = (0.0, order.num(Num::StillLength) as f64 / 10.0, 1.0);
        let mut fps = if gif { order.num(Num::GifFps) as f64 / (order.num(Num::GifSkip) + 1) as f64 } else { order.num(Num::AsciiFps) as f64 };
        if clip.moves() {
            (start, end) = order.range.unwrap_or((0.0, clip.seconds));
            start = start.clamp(0.0, (clip.seconds - 0.05).max(0.0));
            end = end.clamp(start + 0.05, clip.seconds.max(start + 0.05));
            if gif {
                speed = SPEEDS[order.num(Num::GifSpeed) as usize];
            } else if clip.fps > 0.0 {
                fps = fps.min(clip.fps);
            }
        }
        let mut count = (((end - start) / speed * fps).round() as usize).max(1);
        if order.tool == Tool::Photo || !gif && !clip.moves() && !order.settings.on(Flag::AsciiAnimate) {
            count = 1;
        }
        let crop = crop(order, clip.size);
        let mut to = new_size(order, clip.size, clip.moves());
        let k = limit as f64 / to.0.max(to.1) as f64;
        if k < 1.0 {
            to = (((to.0 as f64 * k).round() as usize).max(2), ((to.1 as f64 * k).round() as usize).max(2));
        }
        let mut from = to;
        if !gif {
            // Letters need far fewer pixels of the picture, unless it shows below them.
            let full = order.settings.on(Flag::AsciiKeep) || order.num(Num::AsciiStyle) == Style::Film as i32;
            let most = if full { f64::MAX } else { 960.0 };
            let k = (most / to.0.max(to.1) as f64).min(crop[2] as f64 / to.0 as f64).min(1.0);
            from = (((to.0 as f64 * k).round() as usize).max(2), ((to.1 as f64 * k).round() as usize).max(2));
        }
        Cut { start, end, speed, fps, count, crop, from, to }
    }

    /// The second of the file that a picture comes from.
    fn second(&self, i: usize) -> f64 {
        self.start + i as f64 / self.fps * self.speed
    }
}

/// The decoder of a video. It works ahead on its own thread.
struct Pipe {
    next: usize,
    pictures: mpsc::Receiver<Frame>,
    _group: process::Group,
}

/// Gives every picture of a part. It keeps the last ones, and all of them if they are small.
struct Reel {
    clip: Arc<Clip>,
    cut: Cut,
    kept: BTreeMap<usize, Arc<Frame>>,
    pipe: Option<Pipe>,
    /// The file ended before this picture.
    ends: usize,
    /// How many pictures it may keep.
    most: usize,
}

impl Reel {
    fn new(clip: Arc<Clip>, cut: Cut, bytes: usize) -> Reel {
        let most = (bytes / (cut.from.0 * cut.from.1 * 4)).max(70);
        Reel { ends: cut.count, clip, cut, kept: BTreeMap::new(), pipe: None, most }
    }

    fn open(&self, i: usize) -> Option<Pipe> {
        let c = &self.cut;
        let at = c.second(i);
        let ([x, y, w, h], (tw, th)) = (c.crop, c.from);
        let mut cmd: Command = process::command(process::ffmpeg()?);
        cmd.args(["-hide_banner", "-v", "error", "-nostdin", "-ss", &format!("{at:.4}"), "-t", &format!("{:.4}", c.end - at + 0.2)]);
        cmd.args(media::input(&self.clip.path));
        // A picture smaller than the new one has soft pixels, except for tiny ones such as pixel art.
        let filter = format!("crop={w}:{h}:{x}:{y},setpts=PTS/{},fps={}:start_time=0,scale={tw}:{th}:flags=lanczos,setsar=1", c.speed, c.fps);
        cmd.args(["-map", "0:v:0", "-an", "-vf", &filter, "-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
        let (mut child, group) = process::stream(&mut cmd).ok()?;
        let mut out = child.stdout.take()?;
        let (put, pictures) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            loop {
                let mut f = Frame::new(tw, th, [0; 4]);
                if out.read_exact(f.px.as_flattened_mut()).is_err() || put.send(f).is_err() {
                    let _ = child.wait();
                    return;
                }
            }
        });
        Some(Pipe { next: i, pictures, _group: group })
    }

    /// Cuts and scales a picture that is in memory.
    fn fitted(&self, f: &Frame) -> Frame {
        let c = &self.cut;
        // The kept picture can be smaller than the one in the file.
        let k = f.w as f64 / self.clip.size.0.max(1) as f64;
        let [x, y, w, h] = c.crop.map(|v| (v as f64 * k).round() as usize);
        let (w, h) = (w.clamp(1, f.w - x.min(f.w - 1)), h.clamp(1, f.h - y.min(f.h - 1)));
        if (w, h) == (f.w, f.h) {
            return f.resized(c.from.0, c.from.1);
        }
        let px = (y..y + h).flat_map(|row| &f.px[row * f.w + x..row * f.w + x + w]).copied().collect();
        Frame { w, h, px }.resized(c.from.0, c.from.1)
    }

    fn get(&mut self, i: usize) -> Option<Arc<Frame>> {
        let mut i = i.min(self.ends.saturating_sub(1));
        let one = match &self.clip.source {
            Source::Still(f) => {
                i = 0;
                Some(f)
            }
            Source::Pictures(list) => {
                let at = self.cut.second(i);
                Some(&list[list.partition_point(|p| p.0 <= at + 1e-6).max(1) - 1].1)
            }
            Source::Video => None,
        };
        if let Some(f) = self.kept.get(&i) {
            return Some(f.clone());
        }
        if let Some(f) = one.cloned() {
            let made = Arc::new(self.fitted(&f));
            self.keep(i, made.clone());
            return Some(made);
        }
        if !self.pipe.as_ref().is_some_and(|p| p.next <= i && i - p.next < 40) {
            // On the way back, a whole piece in front of this picture is needed next.
            let back = self.kept.keys().next().is_some_and(|first| *first == i + 1);
            self.pipe = None;
            self.pipe = self.open(if back { i.saturating_sub(31) } else { i });
        }
        loop {
            let pipe = self.pipe.as_mut()?;
            match pipe.pictures.recv() {
                Ok(f) => {
                    let (n, f) = (pipe.next, Arc::new(f));
                    pipe.next += 1;
                    self.keep(n, f.clone());
                    if n >= i {
                        return Some(f);
                    }
                }
                Err(_) => {
                    // The file is shorter than it says. The last picture stays.
                    let next = pipe.next;
                    self.pipe = None;
                    if next == 0 {
                        return None;
                    }
                    self.ends = next;
                    if let Some(last) = self.kept.get(&(next - 1)) {
                        return Some(last.clone());
                    }
                    i = next - 1;
                    self.pipe = self.open(i.saturating_sub(5));
                    if self.pipe.is_none() || i == 0 {
                        return None;
                    }
                }
            }
        }
    }

    fn keep(&mut self, i: usize, f: Arc<Frame>) {
        self.kept.insert(i, f);
        while self.kept.len() > self.most {
            let (first, last) = (*self.kept.keys().next().unwrap(), *self.kept.keys().next_back().unwrap());
            self.kept.remove(&if i - first > last - i { first } else { last });
        }
    }
}

/// A line of a subtitle file, with its first and last second.
type Line = (f64, f64, String);

/// Reads SRT, VTT and ASS files.
fn subtitles(path: &Path) -> Vec<Line> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    let text = morphite_pixels::data::decode_text(&bytes).replace('\r', "");
    let time = |t: &str| -> Option<f64> { t.trim().replace(',', ".").split(':').try_fold(0.0, |all, part| Some(all * 60.0 + part.trim().parse::<f64>().ok()?)) };
    let plain = |t: &str| {
        let mut out = String::new();
        let mut depth = 0;
        for c in t.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ").chars() {
            match c {
                '<' | '{' => depth += 1,
                '>' | '}' if depth > 0 => depth -= 1,
                _ if depth == 0 => out.push(c),
                _ => {}
            }
        }
        out.trim().to_string()
    };
    let mut lines: Vec<Line> = vec![];
    if text.contains("[Events]") {
        for line in text.lines().filter_map(|l| l.strip_prefix("Dialogue:")) {
            let parts: Vec<&str> = line.splitn(10, ',').collect();
            if let [_, from, to, .., words] = parts[..]
                && let (Some(a), Some(b)) = (time(from), time(to))
            {
                lines.push((a, b, plain(words)));
            }
        }
    } else {
        for block in text.split("\n\n") {
            let mut rows = block.lines().skip_while(|l| !l.contains("-->"));
            let Some((from, to)) = rows.next().and_then(|l| l.split_once("-->")) else { continue };
            // VTT can have a place after the time.
            let to = to.split_whitespace().next().unwrap_or("");
            if let (Some(a), Some(b)) = (time(from), time(to)) {
                lines.push((a, b, plain(&rows.collect::<Vec<_>>().join("\n"))));
            }
        }
    }
    lines.retain(|l| !l.2.is_empty() && l.1 > l.0);
    lines
}

/// The part of the settings that ASCII Maker draws with.
pub fn look(s: &Settings) -> Look {
    let n = |num: Num| s.num(num);
    Look {
        style: Style::ALL[n(Num::AsciiStyle) as usize],
        chars: s.letters.clone(),
        pattern: n(Num::AsciiPattern),
        columns: n(Num::AsciiColumns),
        spacing: n(Num::AsciiSpacing),
        gap: n(Num::AsciiGap),
        soft: n(Num::AsciiSoft),
        round: n(Num::AsciiRound),
        amount: n(Num::AsciiAmount),
        flow: n(Num::AsciiFlow),
        splash: n(Num::AsciiSplash),
        gather: n(Num::AsciiGather),
        depth: n(Num::AsciiDepth),
        melt: s.on(Flag::AsciiMelt),
        film_grain: n(Num::AsciiFilmGrain),
        film_glow: n(Num::AsciiFilmGlow),
        film_blur: n(Num::AsciiFilmBlur),
        film_fringe: n(Num::AsciiFilmFringe),
        film_warmth: n(Num::AsciiFilmWarmth),
        drift: n(Num::AsciiDrift),
        distance: n(Num::AsciiDistance),
        direction: n(Num::AsciiDirection),
        shimmer: n(Num::AsciiShimmer),
        pixel: n(Num::AsciiPixel),
        letter: n(Num::AsciiLetter),
        colored: n(Num::AsciiColored),
        opposite: n(Num::AsciiOpposite),
        keep: s.on(Flag::AsciiKeep),
        visible: n(Num::AsciiVisible),
        opacity: n(Num::AsciiOpacity),
        fade: n(Num::AsciiFade),
        blend: n(Num::AsciiBlend),
        bright: n(Num::AsciiBright),
        contrast: n(Num::AsciiContrast),
        gamma: n(Num::AsciiGamma),
        shadows: n(Num::AsciiShadows),
        rough: n(Num::AsciiRough),
        levels: s.on(Flag::AsciiLevels),
        invert: s.on(Flag::AsciiInvert),
        color: n(Num::AsciiColor),
        ink: s.paint(Paint::AsciiInk),
        palette: n(Num::AsciiPalette),
        boost: n(Num::AsciiBoost),
        back: back_color(s),
        trace: s.on(Flag::AsciiTrace),
        trace_strength: n(Num::AsciiEdges),
        trace_smooth: n(Num::AsciiSmooth),
        animate: s.on(Flag::AsciiAnimate),
        bloom: n(Num::AsciiBloom),
        lines: n(Num::AsciiLines),
        curve: n(Num::AsciiCurve),
        fringe: n(Num::AsciiFringe),
        vignette: n(Num::AsciiVignette),
        grain: n(Num::AsciiGrain),
        flicker: n(Num::AsciiFlicker),
        twinkle: n(Num::AsciiTwinkle),
    }
}

/// The ground of ASCII Maker. `None` is clear.
pub fn back_color(s: &Settings) -> Option<u32> {
    match s.num(Num::AsciiBack) {
        0 => Some(0x0D0D12),
        1 => Some(0x000000),
        2 => Some(0xF4F1EA),
        3 => Some(s.paint(Paint::AsciiBack)),
        _ => None,
    }
}

/// Turns the color of a wall behind a person clear. The distances are in the colors alone, without their light.
fn clear_key(f: &Frame, key: i32, near: f32, soft: f32) -> Frame {
    let target: [f32; 3] = [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0]][(key - 1).clamp(0, 3) as usize];
    let color = |c: [f32; 3]| (-0.169 * c[0] - 0.331 * c[1] + 0.5 * c[2], 0.5 * c[0] - 0.419 * c[1] - 0.081 * c[2]);
    let (u, v) = color(target);
    let mut out = f.clone();
    out.px.par_iter_mut().with_min_len(4096).for_each(|p| {
        let c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
        let far = if key == 4 {
            // White has no color, so only its light counts.
            ((1.0 - c[0]).powi(2) + (1.0 - c[1]).powi(2) + (1.0 - c[2]).powi(2)).sqrt() / 1.733
        } else {
            let (a, b) = color(c);
            ((a - u).powi(2) + (b - v).powi(2)).sqrt() / 1.415
        };
        // 10% finds a well lit wall, and 100% takes nearly everything.
        let k = ((far - 0.05 - near * 0.9) / (soft * 0.5).max(0.001)).clamp(0.0, 1.0);
        p[3] = (p[3] as f32 * k) as u8;
    });
    out
}

/// Makes the pictures of the result in their order.
struct Film {
    order: Order,
    cut: Cut,
    /// The width of the real result, for the size of the caption in a small preview.
    wide: usize,
    lines: Vec<Line>,
    /// The effects one after the other, each with its number of pictures.
    scenes: Vec<(usize, usize)>,
    drawn: Mutex<HashMap<String, Option<Arc<Frame>>>>,
}

/// The place of a picture in the result.
struct Spot {
    effect: usize,
    /// The number of the picture in its scene, and the pictures of the scene.
    n: usize,
    count: usize,
}

impl Film {
    fn new(clip: &Clip, order: &Order, limit: u32) -> Film {
        let cut = Cut::new(clip, order, limit);
        let once = match order.num(Num::GifMotion) {
            2 if order.gif() => (cut.count * 2).saturating_sub(2).max(1),
            _ => cut.count,
        };
        let mut scenes = vec![(if order.gif() { order.num(Num::GifEffect) as usize } else { 0 }, once)];
        if order.gif() && order.num(Num::GifMany) == 1 && !order.effects.is_empty() {
            let each = (order.num(Num::GifEach) as f64 / 10.0 * cut.fps).round().max(1.0) as usize;
            scenes = order.effects.iter().map(|e| (*e, each)).collect();
        }
        if order.gif() && order.num(Num::GifMany) == 2 {
            // The preview shows the effect that was chosen last.
            scenes[0].0 = order.effects.last().map_or(0, |e| *e);
        }
        let lines = order.settings.subtitles.as_deref().filter(|_| order.gif()).map(subtitles).unwrap_or_default();
        Film { wide: new_size(order, clip.size, clip.moves()).0, order: order.clone(), cut, lines, scenes, drawn: Mutex::default() }
    }

    fn count(&self) -> usize {
        self.scenes.iter().map(|s| s.1).sum()
    }

    fn seconds(&self) -> f64 {
        self.count() as f64 / self.cut.fps
    }

    fn spot(&self, mut i: usize) -> Spot {
        for (effect, count) in &self.scenes {
            if i < *count {
                return Spot { effect: *effect, n: i, count: *count };
            }
            i -= count;
        }
        Spot { effect: self.scenes[0].0, n: 0, count: self.scenes[0].1 }
    }

    /// The picture of the file for the `n`th one of a scene.
    fn source(&self, n: usize) -> usize {
        let count = self.cut.count;
        match if self.order.gif() { self.order.num(Num::GifMotion) } else { 0 } {
            1 => count - 1 - n % count,
            2 if count > 1 => {
                let n = n % (2 * count - 2);
                if n < count { n } else { 2 * count - 2 - n }
            }
            _ => n % count,
        }
    }

    /// The pictures of the file that some pictures of the result need.
    fn needed(&self, pictures: &[usize]) -> Vec<usize> {
        let mut all = vec![];
        for i in pictures {
            let s = self.spot(*i);
            let (back, first) = effects::needs(s.effect);
            let (back, first) = if self.order.gif() { (back, first) } else { (0, false) };
            if first {
                all.push(self.source(0));
            }
            all.extend((s.n.saturating_sub(back)..=s.n).map(|n| self.source(n)));
        }
        let mut seen = std::collections::HashSet::new();
        all.retain(|i| seen.insert(*i));
        all
    }

    /// Draws some pictures of the result.
    fn draw(&self, reel: &mut Reel, pictures: &[usize]) -> Res<Vec<Frame>> {
        let mut found = HashMap::new();
        for i in self.needed(pictures) {
            found.insert(i, reel.get(i).ok_or("Cannot read the pictures of this file")?);
        }
        Ok(pictures.par_iter().map(|i| self.one(*i, &found)).collect())
    }

    fn one(&self, i: usize, found: &HashMap<usize, Arc<Frame>>) -> Frame {
        let s = self.spot(i);
        let own = &found[&self.source(s.n)];
        let (t, long) = ((s.n as f64 / self.cut.fps) as f32, (s.count as f64 / self.cut.fps) as f32);
        if !self.order.gif() {
            let font = self.order.num(Num::AsciiFont) as usize;
            let letters = |text: &str, w: usize, h: usize| letters::cells(text, w, h, font);
            return ascii::draw(&look(&self.order.settings), own, self.cut.to, ascii::Now { t, long }, &letters);
        }
        let set = &self.order.settings;
        let key = set.num(Num::GifKey);
        let keyed = (key > 0).then(|| clear_key(own, key, set.part(Num::GifKeyNear), set.part(Num::GifKeySoft)));
        let f = effects::filter(set.num(Num::GifFilter) as usize, keyed.as_ref().unwrap_or(own), set.part(Num::GifFilterPart));
        let back = |k: usize| found.get(&self.source(s.n.saturating_sub(k))).unwrap_or(own).clone();
        let letters = |text: &str, w: usize, h: usize| letters::cells(text, w, h, 0);
        let m = Moment { t, long, n: s.n, fps: self.cut.fps as f32, strength: set.part(Num::GifStrength), back: &back, letters: &letters };
        let mut f = effects::apply(s.effect, &f, &m);
        self.write(&mut f, i, self.cut.second(self.source(s.n)));
        f
    }

    fn text(&self, c: Caption) -> Option<Arc<Frame>> {
        let key = format!("{c:?}");
        if let Some(f) = lock(&self.drawn).get(&key) {
            return f.clone();
        }
        let made = letters::caption(&c).map(Arc::new);
        lock(&self.drawn).insert(key, made.clone());
        made
    }

    /// Puts the caption and the subtitles on a picture.
    fn write(&self, f: &mut Frame, i: usize, second: f64) {
        let set = &self.order.settings;
        let (w, h) = (f.w as f32, f.h as f32);
        let small = w / self.wide as f32;
        let part = i as f32 / self.count() as f32;
        let mut foot = h * 0.04;
        let motion = set.num(Num::GifTextMove);
        let caption = Caption {
            text: set.caption.clone(),
            size: set.num(Num::GifTextSize) as f32 * small,
            color: set.paint(Paint::GifText),
            font: set.num(Num::GifTextFont) as usize,
            outline: set.on(Flag::GifOutline),
            wide: (motion != 1).then_some(w * 0.94),
        };
        if let Some(t) = (!set.caption.trim().is_empty()).then(|| self.text(caption)).flatten() {
            let (tw, th) = (t.w as f32, t.h as f32);
            let place = set.num(Num::GifTextPlace);
            let mut y = [h * 0.04, (h - th) / 2.0, h * 0.96 - th][place as usize];
            let (mut x, mut a) = ((w - tw) / 2.0, 1.0);
            match motion {
                1 => x = w - (w + tw) * part,
                2 => y = h - (h + th) * part,
                3 => a = (part.min(1.0 - part) * 5.0).min(1.0),
                4 => a = ((i as f64 / self.cut.fps * 2.0) as i64 % 2 == 0) as i32 as f32,
                _ => {}
            }
            f.over(&t, x.round() as i32, y.round() as i32, a);
            if place == 2 && motion != 2 {
                foot += th;
            }
        }
        for line in self.lines.iter().filter(|l| l.0 <= second && second < l.1) {
            let c = Caption { text: line.2.clone(), size: (w.min(h) * 0.075).max(9.0), color: 0xFFFFFF, font: 0, outline: true, wide: Some(w * 0.92) };
            if let Some(t) = self.text(c) {
                f.over(&t, ((w - t.w as f32) / 2.0) as i32, (h - foot - t.h as f32) as i32, 1.0);
                foot += t.h as f32;
            }
        }
    }
}

/// How the settings want the GIF.
fn gif_look(order: &Order) -> gifs::Look {
    let plays = match order.num(Num::GifLoop) {
        0 => 0,
        1 => 1,
        _ => order.num(Num::GifTimes) as u16,
    };
    if !order.gif() {
        return gifs::Look { colors: Colors::Whole, most: 256, dither: Dither::None, calm: 2, plays: 0 };
    }
    gifs::Look {
        colors: [Colors::Whole, Colors::Each, Colors::Fixed][order.num(Num::GifPalette) as usize],
        most: order.num(Num::GifColors) as usize,
        dither: [Dither::Sierra, Dither::Floyd, Dither::Bayer, Dither::None][order.num(Num::GifDither) as usize],
        calm: order.num(Num::GifCalm) as u8,
        plays,
    }
}

/// The memory for pictures that wait until the colors of the whole GIF are known.
const ROOM: usize = 700 << 20;

/// `count` numbers at even distances below `all`.
fn spread(all: usize, count: usize) -> Vec<usize> {
    let count = count.min(all).max(1);
    (0..count).map(|i| i * all / count).collect()
}

fn make_gif(job: &Job, film: &Film, reel: &mut Reel, out: &Path) -> Res<()> {
    let look = gif_look(&film.order);
    let count = film.count();
    let bytes = film.cut.to.0 * film.cut.to.1 * 4;
    let batch = ((192 << 20) / bytes).clamp(1, 32);
    let all: Vec<usize> = (0..count).collect();
    let clear = |f: &Frame| f.px.par_iter().with_min_len(8192).any(|p| p[3] < 128);
    let counted = |frames: &[Frame]| {
        if look.colors != Colors::Whole {
            return Count::default();
        }
        // The counts of a few threads together need much memory, so there are not many of them.
        let parts = frames.par_chunks(frames.len().div_ceil(8).max(1));
        parts
            .map(|part| {
                let mut c = Count::default();
                part.iter().for_each(|f| c.add(f));
                c
            })
            .reduce(Count::default, |a, b| a.join(&b))
    };
    let seconds = 1.0 / film.cut.fps;
    let small = count * bytes <= ROOM;
    let mut ready = vec![];
    let (first, share) = if small {
        // All pictures wait in memory, so each one is drawn once.
        for some in all.chunks(batch) {
            job.check()?;
            ready.extend(film.draw(reel, some)?);
            (job.progress)(0.7 * ready.len() as f32 / count as f32);
        }
        (None, 0.7)
    } else {
        // Some pictures from all parts tell the colors of a large GIF.
        (Some(film.draw(reel, &spread(count, (ROOM / 2 / bytes).clamp(8, 40)))?), 0.05)
    };
    let seen = first.as_deref().unwrap_or(&ready);
    let clears = seen.iter().any(clear);
    let mut w = gifs::Writer::new(film.cut.to, look, Some(&counted(seen)), clears);
    drop(first);
    let mut done = 0;
    for some in all.chunks(batch) {
        job.check()?;
        if small {
            w.add(&ready[done..done + some.len()], seconds);
        } else {
            w.add(&film.draw(reel, some)?, seconds);
        }
        done += some.len();
        (job.progress)(share + (1.0 - share) * done as f32 / count as f32);
    }
    std::fs::write(out, w.finish()).map_err(err("Cannot write the GIF"))
}

/// Writes a film or an animated WebP through FFmpeg.
fn make_film(job: &Job, clip: &Clip, film: &Film, reel: &mut Reel, out: &Path) -> Res<()> {
    let (w, h) = film.cut.to;
    let (count, fps) = (film.count(), film.cut.fps);
    let all: Vec<usize> = (0..count).collect();
    let batch = ((160 << 20) / (w * h * 4)).clamp(1, 32);
    let webp = job.to.id == "webp";
    let Some(ffmpeg) = process::ffmpeg() else {
        if !webp {
            return Err("FFmpeg is missing".into());
        }
        // Without FFmpeg, the own encoder keeps every pixel.
        let mut made = vec![];
        for some in all.chunks(batch) {
            job.check()?;
            made.extend(film.draw(reel, some)?.into_iter().map(|f| Ok((f.px.into_flattened(), (1000.0 / fps).round() as u32))));
            (job.progress)(0.8 * made.len() as f32 / count as f32);
        }
        let file = morphite_pixels::webp::animate(&pool(job.settings), made.into_iter(), (w, h))?;
        return std::fs::write(out, file).map_err(err("Cannot write the WebP"));
    };
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", &format!("{fps}"), "-i", "pipe:0"]);
    let (motion, speed) = (if film.order.gif() { film.order.num(Num::GifMotion) } else { 0 }, film.cut.speed);
    let sound = !webp && clip.sound && film.order.settings.on(Flag::KeepSound) && film.scenes.len() == 1 && motion == 0 && speed <= 4.0;
    if sound {
        cmd.args(["-ss", &format!("{:.4}", film.cut.start), "-t", &format!("{:.4}", film.cut.end - film.cut.start)]).args(media::input(&clip.path));
        // One step of this filter goes down to half the speed.
        let tempo = if speed < 0.5 { "atempo=0.5,atempo=0.5".into() } else { format!("atempo={speed}") };
        cmd.args(["-map", "0:v:0", "-map", "1:a:0", "-af", &tempo, "-c:a", "aac", "-b:a", "192k"]);
    }
    if webp {
        let plays = gif_look(&film.order).plays.to_string();
        cmd.args(["-c:v", "libwebp_anim", "-quality", "84", "-compression_level", "2", "-pix_fmt", "yuva420p", "-loop", &plays, "-f", "webp"]);
    } else {
        // Letters and dots have hard edges, which need a high quality.
        cmd.args(["-c:v", "libx264", "-crf", "17", "-preset", "medium", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-color_primaries", "bt709"]);
        // Snow, grain and particles would need far more data than anybody can see.
        let most = (w * h) as f64 * fps * 0.5;
        cmd.args(["-maxrate", &format!("{most:.0}"), "-bufsize", &format!("{:.0}", most * 2.0)]);
        cmd.args(["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-colorspace", "bt709", "-color_trc", "bt709"]);
    }
    cmd.args(["-t", &format!("{:.4}", film.seconds())]).arg(out);
    let (mut child, _group) = process::sink(&mut cmd)?;
    let mut to = child.stdin.take().ok_or("Cannot start FFmpeg")?;
    let broken = "FFmpeg could not write the file";
    // FFmpeg works on some pictures while the next ones are drawn.
    let (send, take) = std::sync::mpsc::sync_channel::<Vec<Frame>>(1);
    std::thread::scope(|threads| -> Res<()> {
        let writer = threads.spawn(move || take.into_iter().flatten().all(|f| to.write_all(f.bytes()).is_ok()));
        let mut done = 0;
        for some in all.chunks(batch) {
            job.check()?;
            let mut frames = film.draw(reel, some)?;
            if !webp {
                // A film cannot be clear.
                frames.par_iter_mut().for_each(|f| paint::on_black(f.px.as_flattened_mut()));
            }
            send.send(frames).map_err(|_| broken)?;
            done += some.len();
            (job.progress)(0.97 * done as f32 / count as f32);
        }
        drop(send);
        if writer.join().unwrap_or(false) { Ok(()) } else { Err(broken.into()) }
    })?;
    loop {
        job.check()?;
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => return Err(broken.into()),
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn save_still(job: &Job, f: Frame, out: &Path) -> Res<()> {
    let img = ::image::RgbaImage::from_raw(f.w as u32, f.h as u32, f.px.into_flattened()).ok_or("The picture is empty")?;
    image::save_fitted(job, &mut Pic::new(files::drop_opaque_alpha(img.into())), out).map(|_| ())
}

/// Makes the new file of one file.
fn make(path: &Path, order: &Order, name: Option<&String>, at: f64, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    let path = &std::path::absolute(path).map_err(err("Bad path"))?;
    if !path.is_file() {
        return Err("File not found".into());
    }
    if order.tool == Tool::Photo {
        return photo::make(path, order, name, cancel, progress);
    }
    let clip = Arc::new(Clip::open(path)?);
    let to = order.to(clip.moves());
    let (own, from) = split_name(path);
    let stem = name.and_then(|n| merge::clean_name(n, to)).unwrap_or_else(|| format!("{own}{}", if order.gif() { "" } else { "-ascii" }));
    let out_dir = order.settings.dir(order.tool).clone().unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).to_path_buf());
    let work = make_work_dir(&out_dir)?;
    // A picture without loss could be many times as large, and nobody could see it.
    let options = Options { quality: if to.id == "png" { 100 } else { 92 }, ..Default::default() };
    let mut settings = order.settings.clone();
    settings.out_dir = None;
    let job = Job { src: path, from: from.unwrap_or(to), to, stem, work: work.0.clone(), settings: &settings, options: &options, cancel, progress };
    let film = Film::new(&clip, order, u32::MAX);
    let mut reel = Reel::new(clip.clone(), film.cut.clone(), 256 << 20);
    let out = job.out();
    pool(&settings).install(|| -> Res<()> {
        if order.gif() && order.num(Num::GifMany) == 2 {
            // One picture for each effect.
            let i = ((at * film.cut.count as f64) as usize).min(film.cut.count - 1);
            let list = if order.effects.is_empty() { vec![order.num(Num::GifEffect) as usize] } else { order.effects.clone() };
            for (n, effect) in list.iter().enumerate() {
                job.check()?;
                let one = Order { settings: order.settings.with(&[(Num::GifEffect, *effect as i32), (Num::GifMany, 0), (Num::GifMotion, 0)], &[]), effects: vec![], ..order.clone() };
                let film = Film { cut: film.cut.clone(), ..Film::new(&clip, &one, u32::MAX) };
                let f = film.draw(&mut reel, &[i])?.remove(0);
                save_still(&job, f, &job.out_part(effects::EFFECTS[*effect].name))?;
                progress((n + 1) as f32 / list.len() as f32);
            }
            return Ok(());
        }
        match to.id {
            "gif" => make_gif(&job, &film, &mut reel, &out),
            "mp4" => make_film(&job, &clip, &film, &mut reel, &out),
            "webp" if film.count() > 1 => make_film(&job, &clip, &film, &mut reel, &out),
            "txt" => {
                let f = reel.get(0).ok_or("Cannot read this picture")?;
                std::fs::write(&out, ascii::text(&look(&order.settings), &f, film.cut.to)).map_err(err("Cannot write the text"))
            }
            _ => save_still(&job, film.draw(&mut reel, &[0])?.remove(0), &out),
        }
    })?;
    job.check()?;
    let made = std::fs::read_dir(job.work.join("out")).map_err(err("Cannot read the result"))?;
    let mut made: Vec<PathBuf> = made.filter_map(|e| Some(e.ok()?.path())).collect();
    made.sort();
    if made.is_empty() || made.iter().any(|p| p.metadata().map_or(true, |m| m.len() == 0)) {
        return Err("The new file is empty".into());
    }
    let files = made.iter().map(|p| place(p, &out_dir)).collect::<Res<Vec<_>>>()?;
    Ok(Outcome { files, note: None })
}

/// Makes the new files of all files, one after the other. `at` is the place of the still pictures, from 0 to 1.
pub fn make_all(files: &[PathBuf], order: &Order, names: &HashMap<PathBuf, String>, at: f64, cancel: &AtomicBool, tell: &(dyn Fn(Event) + Sync)) {
    process::enter_worker_thread();
    let all = files.len().max(1) as f32;
    for (i, file) in files.iter().enumerate() {
        let report = |p: f32| tell(Event::Progress((i as f32 + p.clamp(0.0, 1.0)) / all));
        let work = || make(file, order, names.get(file), at, cancel, &report);
        let made = if cancel.load(Ordering::Relaxed) {
            Err(CANCELLED.into())
        } else {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| Err("The file is damaged or not supported".into()))
        };
        report(1.0);
        tell(Event::Done(i, made));
    }
    end_pools();
}

/// The expected size of the new file: some pictures from all parts are made as in the real file.
pub fn guess(path: &Path, order: &Order, cancel: &AtomicBool) -> Option<u64> {
    if order.tool == Tool::Photo {
        return None;
    }
    let clip = Arc::new(Clip::open(path).ok()?);
    let to = order.to(clip.moves());
    if to.id != "gif" {
        return None;
    }
    let film = Film::new(&clip, order, u32::MAX);
    let mut reel = Reel::new(clip, film.cut.clone(), 128 << 20);
    let count = film.count();
    let bytes = film.cut.to.0 * film.cut.to.1 * 4;
    if bytes > 64 << 20 {
        return None;
    }
    let made = pool(&order.settings).install(|| -> Option<u64> {
        // Neighbors, because a GIF only stores what changes between them.
        let (groups, run) = if count <= 24 { (1, count) } else { (4, 5) };
        let mut list = vec![];
        for start in spread(count.saturating_sub(run) + 1, groups) {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            list.push(film.draw(&mut reel, &(start..start + run).collect::<Vec<_>>()).ok()?);
        }
        let look = gif_look(order);
        let mut c = Count::default();
        list.iter().flatten().for_each(|f| c.add(f));
        let clears = list.iter().flatten().any(|f| f.px.iter().any(|p| p[3] < 128));
        let (mut whole, mut rest) = (0, 0);
        let mut groups = 0;
        for some in &list {
            let mut w = gifs::Writer::new(film.cut.to, look, Some(&c), clears);
            let empty = w.len();
            w.add(&some[..1], 0.1);
            let one = w.len();
            w.add(&some[1..], 0.1);
            whole += one - empty;
            rest += w.len() - one;
            groups += 1;
        }
        let one = whole as f64 / groups as f64;
        let next = rest as f64 / (groups * (run - 1)).max(1) as f64;
        Some((one + next * (count - 1) as f64) as u64 + 800)
    });
    end_pools();
    made.filter(|_| !cancel.load(Ordering::Relaxed))
}

/// What the preview shows.
#[derive(Clone, PartialEq)]
pub struct Ask {
    pub path: PathBuf,
    pub order: Order,
    /// The longest side of the picture in pixels.
    pub limit: u32,
    pub playing: bool,
    /// Shows the file as it is.
    pub original: bool,
    /// Goes to this place, from 0 to 1. The number changes with each new wish.
    pub seek: (u32, f64),
}

pub struct Shown {
    pub path: PathBuf,
    pub picture: Pixels,
    /// The place from 0 to 1, and the seconds of the whole result.
    pub place: f64,
    pub seconds: f64,
    pub count: usize,
    /// The file is a film or an animation, and its length in seconds.
    pub moves: bool,
    pub long: f64,
    /// The size of the new file, and the columns and rows of its letters.
    pub size: (usize, usize),
    pub grid: Option<(usize, usize)>,
    /// The size of the file.
    pub from: (usize, usize),
    /// Some pixels of the file are clear.
    pub clear: bool,
}

#[derive(Default)]
struct Desk {
    ask: Option<Ask>,
    /// The number of the last wish.
    id: usize,
    shown: Option<Res<Shown>>,
    told: bool,
    stop: bool,
}

/// The live preview. It works on its own thread until it goes away.
pub struct Stage(Arc<(Mutex<Desk>, Condvar)>);

impl Drop for Stage {
    fn drop(&mut self) {
        lock(&self.0.0).stop = true;
        self.0.1.notify_all();
    }
}

/// The memory for the decoded pictures of a preview. Shorter clips stay in it, so they play from there.
const PREVIEW_ROOM: usize = 160 << 20;

impl Stage {
    /// `tell` lets the window know about a new picture.
    pub fn new(tell: impl Fn() + Send + Sync + 'static) -> Stage {
        let desk = Arc::new((Mutex::new(Desk::default()), Condvar::new()));
        let own = desk.clone();
        std::thread::spawn(move || {
            // The pictures are small. More threads would mostly wait for each other, and that costs time too.
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
            let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads(threads).start_handler(|_| process::enter_worker_thread()).build() else { return };
            let work = || pool.install(|| run_stage(&own, &tell));
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
                lock(&own.0).shown = Some(Err("This file cannot be shown".into()));
                tell();
            }
        });
        Stage(desk)
    }

    pub fn ask(&self, ask: Ask) {
        let mut desk = lock(&self.0.0);
        desk.ask = Some(ask);
        desk.id += 1;
        drop(desk);
        self.0.1.notify_all();
    }

    /// The newest picture, if the window does not have it yet.
    pub fn shown(&self) -> Option<Res<Shown>> {
        let mut desk = lock(&self.0.0);
        desk.told = false;
        let shown = desk.shown.take();
        drop(desk);
        // The next picture can come.
        self.0.1.notify_all();
        shown
    }
}

/// Everything that the preview keeps between two pictures.
struct Scene {
    clip: Arc<Clip>,
    film: Film,
    reel: Reel,
    /// The colors of the GIF, for the preview of its dots.
    palette: Option<Palette>,
    /// The colors so far, and the picture from which they grow again.
    colors: (Count, usize),
    /// Image Editor: the file with about as many pixels as the preview needs.
    small: Option<Arc<morphite_pixels::photo::Photo>>,
    clear: bool,
    ask: Ask,
}

fn run_stage(desk: &(Mutex<Desk>, Condvar), tell: &(dyn Fn() + Sync)) {
    let mut scene: Option<Scene> = None;
    let (mut id, mut seek) = (0, u32::MAX);
    // The place in pictures, and since when it plays from there.
    let (mut at, mut since) = (0.0f64, None::<Instant>);
    let mut last = usize::MAX;
    loop {
        let playing = scene.as_ref().is_some_and(|s| s.ask.playing && s.film.count() > 1);
        let ask = {
            let mut d = lock(&desk.0);
            while !d.stop && d.id == id && !playing {
                d = desk.1.wait(d).unwrap_or_else(|e| e.into_inner());
            }
            // A film waits until the window took the last picture. A hidden window takes none.
            while playing && !d.stop && d.id == id && d.shown.is_some() {
                let (next, late) = desk.1.wait_timeout(d, Duration::from_millis(250)).unwrap_or_else(|e| e.into_inner());
                d = next;
                // The window can lose a message, so it gets another one.
                if late.timed_out() {
                    drop(d);
                    tell();
                    d = lock(&desk.0);
                }
            }
            if d.stop {
                return;
            }
            let new = (d.id != id).then(|| d.ask.clone()).flatten();
            id = d.id;
            new
        };
        let changed = ask.is_some();
        if let Some(ask) = ask {
            let part = scene.as_ref().map_or(0.0, |s| at / s.film.count() as f64);
            let kept = scene.take().filter(|s| s.ask.path == ask.path && (s.ask.order.tool == Tool::Photo) == (ask.order.tool == Tool::Photo));
            match renew(kept, &ask) {
                Ok(s) => {
                    let count = s.film.count() as f64;
                    // A change of the options stays at the same place.
                    at = part * count;
                    if ask.seek.0 != seek {
                        (seek, at) = (ask.seek.0, ask.seek.1.clamp(0.0, 1.0) * count);
                    }
                    since = ask.playing.then(Instant::now);
                    scene = Some(s);
                }
                Err(e) => {
                    lock(&desk.0).shown = Some(Err(e));
                    tell();
                    continue;
                }
            }
        }
        let Some(s) = scene.as_mut() else { continue };
        let (count, fps) = (s.film.count(), s.film.cut.fps);
        if let Some(begin) = since {
            at = (at + begin.elapsed().as_secs_f64() * fps).rem_euclid(count as f64);
            since = Some(Instant::now());
        }
        let i = (at as usize).min(count - 1);
        if i != last || changed {
            last = i;
            let made = picture(s, i).map(|picture| Shown {
                path: s.ask.path.clone(),
                picture,
                place: if s.ask.playing { at / count as f64 } else { (at / count as f64).min(1.0) },
                seconds: s.film.seconds(),
                count,
                moves: s.clip.moves(),
                long: if s.clip.moves() { s.clip.seconds } else { 0.0 },
                size: new_size(&s.ask.order, s.clip.size, s.clip.moves()),
                grid: (s.ask.order.tool == Tool::Ascii).then(|| ascii::grid(&look(&s.ask.order.settings), new_size(&s.ask.order, s.clip.size, s.clip.moves()))),
                from: (s.clip.size.0 as usize, s.clip.size.1 as usize),
                clear: s.clear,
            });
            let failed = made.is_err();
            let told = {
                let mut d = lock(&desk.0);
                d.shown = Some(made);
                std::mem::replace(&mut d.told, true)
            };
            if !told {
                tell();
            }
            if failed {
                scene = None;
                continue;
            }
        }
        if let Some(begin) = since {
            // Until the next picture, or until a new wish.
            let left = (1.0 - at.fract()) / fps - begin.elapsed().as_secs_f64();
            let d = lock(&desk.0);
            if d.id == id && !d.stop && left > 0.0 {
                let _ = desk.1.wait_timeout(d, Duration::from_secs_f64(left.min(1.0)));
            }
        }
    }
}

/// Takes over what stays the same for a new wish.
fn renew(old: Option<Scene>, ask: &Ask) -> Res<Scene> {
    let mut order = ask.order.clone();
    if ask.original && order.gif() {
        // The same moments, without the changes to the pixels.
        order.settings = order.settings.with(&[(Num::GifFilter, 0), (Num::GifEffect, 0), (Num::GifKey, 0), (Num::GifMany, 0)], &[]);
        (order.settings.caption, order.settings.subtitles) = Default::default();
    }
    let clip = match &old {
        Some(s) => s.clip.clone(),
        None => Arc::new(Clip::of(&ask.path, order.tool)?),
    };
    let film = Film::new(&clip, &order, ask.limit);
    let (mut palette, mut colors, mut reel, mut small) = (None, Default::default(), None, None);
    let clear = match &old {
        Some(s) => s.clear,
        None => order.tool == Tool::Photo && clip.still().is_some_and(|f| f.px.par_iter().with_min_len(4096).any(|p| p[3] < 255)),
    };
    if let Some(old) = old {
        small = old.small;
        if old.ask.order == ask.order && old.ask.original == ask.original && old.film.cut == film.cut {
            (palette, colors) = (old.palette, old.colors);
        }
        reel = Some(old.reel).filter(|r| r.cut == Cut { to: r.cut.to, ..film.cut.clone() });
    }
    let reel = reel.unwrap_or_else(|| Reel::new(clip.clone(), film.cut.clone(), PREVIEW_ROOM));
    Ok(Scene { clip, film, reel, palette, colors, small, clear, ask: ask.clone() })
}

fn picture(s: &mut Scene, i: usize) -> Res<Pixels> {
    if s.ask.order.tool == Tool::Photo {
        let own = s.clip.still().ok_or("Cannot read this file")?;
        let f = if s.ask.original {
            photo::preview(own, &mut s.small, &Settings::default(), photo::WHOLE, false, s.ask.limit)
        } else {
            photo::preview(own, &mut s.small, &s.ask.order.settings, s.ask.order.crop, s.ask.order.whole, s.ask.limit)
        };
        return Ok(window(&f));
    }
    if s.ask.original && !s.film.order.gif() {
        let own = s.reel.get(s.film.source(s.film.spot(i).n)).ok_or("Cannot read this file")?;
        return Ok(window(&own.resized(s.film.cut.to.0, s.film.cut.to.1)));
    }
    let mut f = s.film.draw(&mut s.reel, &[i])?.remove(0);
    let to = s.film.order.to(s.clip.moves());
    if to.id == "gif" && !s.ask.original {
        let look = gif_look(&s.film.order);
        let grows = look.colors == Colors::Whole && s.ask.playing && i >= s.colors.1;
        if s.palette.is_none() || grows || look.colors == Colors::Each && !s.ask.playing {
            let most = look.most.clamp(2, 255);
            s.palette = Some(match look.colors {
                Colors::Fixed => Palette::fixed(most),
                Colors::Each => {
                    let mut c = Count::default();
                    c.add(&f);
                    Palette::of(&c, most)
                }
                Colors::Whole => {
                    if s.palette.is_none() && s.film.scenes.len() > 1 {
                        // Each effect has its own colors, so one picture of each counts.
                        let starts = s.film.scenes.iter().scan(0, |at, scene| Some(std::mem::replace(at, *at + scene.1)));
                        let starts: Vec<usize> = starts.collect();
                        for f in s.film.draw(&mut s.reel, &starts)? {
                            s.colors.0.add(&f);
                        }
                    }
                    // A long film changes, so the colors grow once per second.
                    s.colors.0.add(&f);
                    s.colors.1 = i + (s.film.cut.fps as usize).max(1);
                    Palette::of(&s.colors.0, most)
                }
            });
        }
        if let Some(p) = &s.palette {
            f = p.shown(&f, look.dither);
        }
    }
    Ok(window(&f))
}

fn window(f: &Frame) -> Pixels {
    Pixels { w: f.w as u32, h: f.h as u32, pixels: Arc::new(paint::for_window(f.bytes())) }
}

/// A small picture of the file for each order, at a place from 0 to 1. The strip below the preview shows them.
pub fn samples(path: &Path, orders: &[Order], at: f64, limit: u32, cancel: &AtomicBool, tell: &(dyn Fn(usize, Pixels) + Sync)) -> Option<()> {
    process::enter_worker_thread();
    let first = orders.first()?;
    let clip = Arc::new(Clip::of(path, first.tool).ok()?);
    if first.tool == Tool::Photo {
        // All of them begin with the same small picture.
        let mut small = None;
        for (n, order) in orders.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            tell(n, window(&photo::preview(clip.still()?, &mut small, &order.settings, order.crop, false, limit)));
        }
        return Some(());
    }
    // One decoder reads the few pictures that all of them need.
    let base = Film::new(&clip, first, limit);
    let i = ((at * base.cut.count as f64) as usize).min(base.cut.count - 1);
    let mut reel = Reel::new(clip.clone(), Cut { from: base.cut.to, ..base.cut.clone() }, 64 << 20);
    let all: Vec<usize> = (i.saturating_sub(24)..=i).step_by(1).chain([0]).collect();
    let still = !clip.moves();
    let mut found = HashMap::new();
    for j in if still { vec![0] } else { all } {
        found.insert(j, reel.get(j)?);
    }
    let own = found.get(&if still { 0 } else { i })?.clone();
    let next = AtomicUsize::new(0);
    let work = || {
        process::enter_worker_thread();
        while let n @ 0.. = next.fetch_add(1, Ordering::Relaxed)
            && let Some(order) = orders.get(n)
            && !cancel.load(Ordering::Relaxed)
        {
            let film = Film::new(&clip, order, limit);
            let mut pictures: HashMap<usize, Arc<Frame>> = film.needed(&[i.min(film.count() - 1)]).into_iter().map(|j| (j, found.get(&j).unwrap_or(&own).clone())).collect();
            pictures.entry(film.source(i.min(film.count() - 1))).or_insert(own.clone());
            tell(n, window(&film.one(i.min(film.count() - 1), &pictures)));
        }
    };
    std::thread::scope(|scope| (0..4).for_each(|_| _ = scope.spawn(work)));
    Some(())
}

type Changes = (&'static [(Num, i32)], &'static [(Flag, bool)], &'static [(Paint, u32)]);

/// The ready looks of ASCII Maker. What a look does not name has its first value.
pub const LOOKS: [(&str, Changes); 20] = {
    use Num::*;
    [
        ("Morphite", (&[], &[], &[])),
        ("Mono", (&[(AsciiStyle, 1), (AsciiColor, 0), (AsciiBloom, 0), (AsciiVignette, 0)], &[], &[])),
        ("Old monitor", (&[(AsciiPalette, 1), (AsciiLines, 45), (AsciiCurve, 35), (AsciiBloom, 55), (AsciiFlicker, 30), (AsciiVignette, 45), (AsciiBack, 1)], &[(Flag::AsciiAnimate, true)], &[])),
        ("Amber glow", (&[(AsciiPalette, 2), (AsciiStyle, 2), (AsciiBloom, 60), (AsciiLines, 25), (AsciiBack, 1), (AsciiColumns, 110)], &[], &[])),
        ("Digital rain", (&[(AsciiStyle, 5), (AsciiPalette, 1), (AsciiBloom, 45), (AsciiTwinkle, 55), (AsciiBack, 1), (AsciiColumns, 150)], &[(Flag::AsciiAnimate, true), (Flag::AsciiTrace, false)], &[])),
        ("Printed page", (&[(AsciiStyle, 1), (AsciiColor, 0), (AsciiBack, 2), (AsciiBloom, 0), (AsciiVignette, 0), (AsciiColumns, 160), (AsciiFont, 1)], &[], &[(Paint::AsciiInk, 0x1B1B1F)])),
        ("Braille", (&[(AsciiStyle, 6), (AsciiColor, 0), (AsciiBloom, 12), (AsciiColumns, 120), (AsciiGap, 20)], &[(Flag::AsciiTrace, false)], &[])),
        ("Halftone", (&[(AsciiStyle, 7), (AsciiColor, 0), (AsciiBack, 2), (AsciiBloom, 0), (AsciiVignette, 0), (AsciiColumns, 90), (AsciiGap, 0), (AsciiSoft, 0)], &[(Flag::AsciiTrace, false)], &[(Paint::AsciiInk, 0x1B1B1F)])),
        ("True color", (&[(AsciiStyle, 1), (AsciiColor, 1), (AsciiColumns, 170), (AsciiBloom, 15), (AsciiBoost, 40), (AsciiShadows, 0)], &[], &[])),
        ("Brick mosaic", (&[(AsciiStyle, 9), (AsciiColor, 1), (AsciiColumns, 48), (AsciiGap, 22), (AsciiRound, 20), (AsciiSoft, 0), (AsciiBloom, 0), (AsciiShadows, 0)], &[(Flag::AsciiTrace, false)], &[])),
        ("Letter tiles", (&[(AsciiStyle, 3), (AsciiColor, 1), (AsciiColumns, 56), (AsciiGap, 18), (AsciiRound, 28), (AsciiSoft, 0), (AsciiBloom, 0), (AsciiVignette, 0), (AsciiBack, 2), (AsciiShadows, 0)], &[(Flag::AsciiTrace, false)], &[])),
        ("Film", (&[(AsciiStyle, 11), (AsciiColor, 1), (AsciiBoost, 8), (AsciiBloom, 0), (AsciiVignette, 35)], &[(Flag::AsciiAnimate, true), (Flag::AsciiLevels, false)], &[])),
        ("Drift", (&[(AsciiStyle, 12), (AsciiColor, 1), (AsciiColumns, 150), (AsciiBloom, 25)], &[(Flag::AsciiAnimate, true)], &[])),
        ("Particles", (&[(AsciiStyle, 10), (AsciiColor, 1), (AsciiAmount, 45), (AsciiBloom, 35), (AsciiBack, 1)], &[(Flag::AsciiAnimate, true)], &[])),
        ("Discs", (&[(AsciiStyle, 3), (AsciiColor, 1), (AsciiColumns, 48), (AsciiGap, 14), (AsciiRound, 100), (AsciiLetter, 2), (AsciiBack, 1), (AsciiSoft, 0), (AsciiBloom, 0)], &[(Flag::AsciiTrace, false)], &[])),
        ("Gray tiles", (&[(AsciiStyle, 3), (AsciiColor, 1), (AsciiColumns, 60), (AsciiGap, 10), (AsciiRound, 12), (AsciiColored, 12), (AsciiOpposite, 75), (AsciiBack, 2), (AsciiSoft, 0), (AsciiBloom, 0), (AsciiVignette, 0), (AsciiShadows, 0)], &[(Flag::AsciiTrace, false)], &[])),
        ("Letters on picture", (&[(AsciiStyle, 1), (AsciiColor, 0), (AsciiBlend, 1), (AsciiFade, 70), (AsciiBloom, 0), (AsciiVisible, 85)], &[(Flag::AsciiKeep, true)], &[(Paint::AsciiInk, 0xFFFFFF)])),
        ("Binary on picture", (&[(AsciiStyle, 5), (AsciiColor, 2), (AsciiPalette, 5), (AsciiBlend, 3), (AsciiFade, 60), (AsciiBloom, 20), (AsciiVisible, 60)], &[(Flag::AsciiKeep, true), (Flag::AsciiTrace, false)], &[])),
        ("Dither on picture", (&[(AsciiStyle, 8), (AsciiColor, 2), (AsciiPalette, 4), (AsciiBlend, 3), (AsciiColumns, 200), (AsciiGap, 10), (AsciiOpacity, 75), (AsciiVisible, 70), (AsciiBloom, 0)], &[(Flag::AsciiKeep, true), (Flag::AsciiTrace, false)], &[])),
        ("Dots on picture", (&[(AsciiStyle, 7), (AsciiColor, 1), (AsciiBlend, 3), (AsciiColumns, 90), (AsciiFade, 60), (AsciiVisible, 55), (AsciiBloom, 10), (AsciiSoft, 10)], &[(Flag::AsciiKeep, true), (Flag::AsciiTrace, false)], &[])),
    ]
};

/// The switches and colors that belong to a look.
pub const LOOK_FLAGS: [Flag; 6] = [Flag::AsciiMelt, Flag::AsciiKeep, Flag::AsciiLevels, Flag::AsciiInvert, Flag::AsciiTrace, Flag::AsciiAnimate];

/// The settings with one of the ready looks.
pub fn with_look(s: &Settings, i: usize) -> Settings {
    let mut s = s.clone();
    s.reset_nums(Num::AsciiStyle, Num::AsciiTwinkle);
    LOOK_FLAGS.iter().for_each(|f| s.set_flag(*f, f.first()));
    [Paint::AsciiInk, Paint::AsciiBack].iter().for_each(|p| s.set_paint(*p, p.first()));
    let (nums, flags, paints) = LOOKS[i.min(LOOKS.len() - 1)].1;
    let mut s = s.with(nums, flags);
    paints.iter().for_each(|(p, c)| s.set_paint(*p, *c));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(tool: Tool) -> Order {
        Order::new(tool, Settings::default())
    }

    /// A picture of 64 by 48 pixels in a folder of its own.
    fn picture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("morphite-studio-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        ::image::RgbImage::from_fn(64, 48, |x, y| ::image::Rgb([(x * 4) as u8, (y * 5) as u8, 90])).save(&path).unwrap();
        path
    }

    #[test]
    fn a_picture_becomes_a_gif_and_letters() {
        let path = picture("both");
        let all = |order: &Order| {
            let made = Mutex::new(vec![]);
            make_all(std::slice::from_ref(&path), order, &HashMap::new(), 0.5, &AtomicBool::new(false), &|e| {
                if let Event::Done(_, r) = e {
                    lock(&made).push(r.map(|o| o.files));
                }
            });
            made.into_inner().unwrap().remove(0).unwrap()
        };
        let mut gif = order(Tool::Gif);
        gif.settings = gif.settings.with(&[(Num::GifWidth, 120), (Num::StillLength, 10), (Num::GifEffect, 36)], &[]);
        gif.settings.caption = "Hi".into();
        let files = all(&gif);
        assert_eq!(files[0].extension().unwrap(), "gif");
        assert_eq!(files::gif_frames(&files[0]).unwrap(), 12);
        gif.settings.set_num(Num::GifMany, 2);
        gif.effects = vec![1, 2, 16];
        assert_eq!(all(&gif).len(), 3);
        let mut text = order(Tool::Ascii);
        text.settings.set_num(Num::AsciiStill, 3);
        let lines = std::fs::read_to_string(&all(&text)[0]).unwrap();
        assert!(lines.lines().count() > 20 && lines.contains('@'));
        text.settings = text.settings.with(&[(Num::AsciiStill, 0), (Num::AsciiSize, 1)], &[]);
        assert_eq!(::image::image_dimensions(&all(&text)[0]).unwrap(), (960, 720));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_preview_answers_each_wish() {
        let path = picture("stage");
        let (put, take) = mpsc::channel();
        let stage = Stage::new(move || _ = put.send(()));
        let ask = Ask { path: path.clone(), order: order(Tool::Gif), limit: 100, playing: false, original: false, seek: (1, 0.5) };
        let wait = |ask: Ask| {
            stage.ask(ask);
            loop {
                take.recv_timeout(Duration::from_secs(10)).unwrap();
                if let Some(s) = stage.shown() {
                    return s.unwrap();
                }
            }
        };
        let s = wait(ask.clone());
        assert_eq!((s.picture.w, s.picture.h, s.count, s.size), (100, 75, 36, (480, 360)));
        assert!((s.place - 0.5).abs() < 0.02 && s.seconds == 3.0);
        let s = wait(Ask { order: order(Tool::Ascii), ..ask });
        assert_eq!((s.count, s.grid), (1, Some((130, 49))));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn scenes_and_ways_give_the_right_pictures() {
        let clip = Clip { path: PathBuf::new(), source: Source::Video, seconds: 10.0, size: (1920, 1080), fps: 30.0, sound: false };
        let mut o = order(Tool::Gif);
        o.range = Some((2.0, 3.0));
        o.settings = o.settings.with(&[(Num::GifFps, 10), (Num::GifMotion, 2)], &[]);
        let f = Film::new(&clip, &o, u32::MAX);
        let ways: Vec<usize> = (0..f.count()).map(|i| f.source(f.spot(i).n)).collect();
        assert_eq!(ways, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!((f.cut.to, f.cut.second(5)), ((480, 270), 2.5));
        o.settings = o.settings.with(&[(Num::GifMany, 1), (Num::GifEach, 20), (Num::GifMotion, 1), (Num::GifShape, 1)], &[]);
        o.effects = vec![4, 9];
        let f = Film::new(&clip, &o, u32::MAX);
        assert_eq!((f.count(), f.spot(25).effect, f.source(f.spot(25).n), f.cut.to), (40, 9, 4, (480, 480)));
        assert_eq!(f.cut.crop, [420, 0, 1080, 1080]);
        o.settings = o.settings.with(&[(Num::GifSpeed, 4), (Num::GifMany, 0)], &[]);
        assert_eq!(Film::new(&clip, &o, u32::MAX).count(), 5);
    }

    #[test]
    fn subtitles_of_all_kinds() {
        let path = std::env::temp_dir().join(format!("morphite-lines-{}.srt", std::process::id()));
        for text in [
            "1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>One</i>\r\ntwo\r\n\r\n2\r\n00:01:00,000 --> 00:01:01,000\r\nEnd\r\n",
            "WEBVTT\n\n00:01.500 --> 00:03.000 align:start\nOne\ntwo\n\n1:00.000 --> 1:01.000\nEnd\n",
            "[Events]\nFormat: a\nDialogue: 0,0:00:01.50,0:00:03.00,Default,,0,0,0,,{\\b1}One\\Ntwo\nDialogue: 0,0:01:00.00,0:01:01.00,D,,0,0,0,,End\n",
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(subtitles(&path), [(1.5, 3.0, "One\ntwo".to_string()), (60.0, 61.0, "End".to_string())]);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_green_wall_becomes_clear() {
        let mut f = Frame::new(2, 1, [30, 200, 40, 255]);
        f.px[1] = [220, 160, 130, 255];
        let g = clear_key(&f, 1, 0.2, 0.1);
        assert!(g.px[0][3] < 40 && g.px[1][3] == 255, "{:?}", g.px);
    }

    #[test]
    fn every_look_is_its_own() {
        let s = Settings::default();
        let looks: Vec<Look> = (0..LOOKS.len()).map(|i| look(&with_look(&s, i))).collect();
        assert!((1..looks.len()).all(|i| !looks[..i].contains(&looks[i])));
    }
}
