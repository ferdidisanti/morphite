//! Reads thumbnails and facts on a few threads, so that the window never waits. The threads end with their work.

use super::gfx::Backdrop;
use crate::engine::differ::Diff;
use crate::engine::preview::{self, Facts};
use crate::formats::{Cat, Family, detect};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, PartialEq, Debug)]
pub enum Want {
    Facts(PathBuf),
    /// A picture for the file list, at most this many pixels on a side.
    Thumb(PathBuf, u32),
    /// The picture in the right sidebar, at a page or a second. The last value is true for a converted file.
    Shot(PathBuf, f64, bool),
    /// The same picture with more pixels, at most this many on a side. A page gets as many as it has on the screen.
    Full(PathBuf, f64, bool, u32),
    /// The loudness of a sound over time.
    Wave(PathBuf),
    /// The same for the second sound of Compare.
    WaveAfter(PathBuf),
    /// The same for a sound among the files, or in the timeline.
    Tape(PathBuf),
    /// A small picture for the timeline: its number and its place in milliseconds.
    Still(PathBuf, u32, u32),
    /// How two files differ, each at its page or second.
    Diff(PathBuf, f64, PathBuf, f64),
}

pub enum Got {
    Facts(Facts),
    Thumb(Option<Backdrop>),
    Shot(Option<Shot>),
    Full(Option<Backdrop>),
    Wave(Vec<f32>),
    Tape(crate::engine::media::tape::Wave),
    Still(Option<Backdrop>),
    Diff(Option<Diff>),
}

/// The same picture in two sizes. A large picture in a small place looks rough.
pub struct Shot {
    pub large: Backdrop,
    pub small: Backdrop,
}

impl Shot {
    pub fn new(large: Backdrop) -> Shot {
        Shot { small: smaller(&large, 720), large }
    }
}

/// The longest side of the large picture.
pub const LARGE: u32 = 1600;
/// The longest side of a page in the scrolling preview of a PDF.
pub const LEAF: u32 = 900;
/// The longest side for the zoom. A picture of this size uses about 100 MB.
pub const FULL: u32 = 6000;
/// The longest side of a page among the small ones.
pub const TINY: u32 = 400;
const THREADS: usize = 3;

#[derive(Default)]
struct Queue {
    todo: Vec<Want>,
    busy: Vec<Want>,
    threads: usize,
}

#[derive(Default)]
pub struct Loader(Arc<Mutex<Queue>>);

impl Loader {
    /// Replaces the list of things to load. The first ones are the most urgent.
    /// `send` gives a result to the window.
    pub fn want(&self, list: Vec<Want>, send: impl Fn(Want, Got) + Send + Clone + 'static) {
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        q.todo = list;
        while q.threads < THREADS && q.todo.iter().filter(|w| !q.busy.contains(w)).count() > q.threads {
            q.threads += 1;
            let (queue, send) = (self.0.clone(), send.clone());
            std::thread::spawn(move || {
                crate::engine::setup::enter_worker_thread();
                while let Some(want) = next(&queue) {
                    let got = std::panic::catch_unwind(|| load(&want)).unwrap_or(match want {
                        Want::Facts(_) => Got::Facts(Facts::default()),
                        Want::Thumb(..) => Got::Thumb(None),
                        Want::Shot(..) => Got::Shot(None),
                        Want::Full(..) => Got::Full(None),
                        Want::Wave(_) | Want::WaveAfter(_) => Got::Wave(vec![]),
                        Want::Tape(_) => Got::Tape(Arc::default()),
                        Want::Still(..) => Got::Still(None),
                        Want::Diff(..) => Got::Diff(None),
                    });
                    send(want, got);
                }
                crate::engine::end_pools();
            });
        }
    }

    /// Call this when the window has the result. Until then, nothing loads it again.
    pub fn received(&self, want: &Want) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).busy.retain(|w| w != want);
    }
}

fn next(queue: &Mutex<Queue>) -> Option<Want> {
    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
    let Some(i) = q.todo.iter().position(|w| !q.busy.contains(w)) else {
        q.threads -= 1;
        return None;
    };
    let want = q.todo.remove(i);
    q.busy.push(want.clone());
    Some(want)
}

fn load(want: &Want) -> Got {
    match want {
        Want::Facts(path) => Got::Facts(preview::facts(path)),
        Want::Thumb(path, limit) => {
            let video = detect(path).is_some_and(|f| f.cat == Cat::Video);
            // Many videos start with a black frame.
            let later = if video { preview::picture(path, *limit, 1.0) } else { None };
            Got::Thumb(later.or_else(|| preview::picture(path, *limit, 0.0)))
        }
        Want::Shot(path, place, _) => Got::Shot(preview::picture(path, LARGE, *place).map(Shot::new)),
        Want::Full(path, place, _, limit) => Got::Full(preview::picture(path, *limit, *place)),
        Want::Wave(path) | Want::WaveAfter(path) => Got::Wave(crate::engine::media::loudness(path).unwrap_or_default()),
        Want::Tape(path) => Got::Tape(crate::engine::media::tape::wave(path).unwrap_or_default()),
        Want::Diff(a, at, b, then) => {
            // A page has no pixels of its own, unless it is one picture.
            let limit = if detect(a).is_some_and(|f| f.family == Family::Pdf) && !preview::is_picture(a, *at) { LARGE } else { FULL };
            Got::Diff(preview::difference((a, *at), (b, *then), limit))
        }
        Want::Still(path, _, place) => Got::Still(crate::engine::media::still(path, *place as f64 / 1000.0, super::film::STILL).map(preview::pixels)),
    }
}

/// Halves a picture until its longer side is at most `limit`.
pub fn smaller(b: &Backdrop, limit: u32) -> Backdrop {
    let mut b = Backdrop { w: b.w, h: b.h, pixels: b.pixels.clone() };
    while b.w.max(b.h) > limit && b.w > 1 && b.h > 1 {
        let (w, h) = (b.w / 2, b.h / 2);
        let at = |x: u32, y: u32| b.pixels[(y * b.w + x) as usize];
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let four = [at(x * 2, y * 2), at(x * 2 + 1, y * 2), at(x * 2, y * 2 + 1), at(x * 2 + 1, y * 2 + 1)];
                let mean = |shift: u32| (four.iter().map(|p| p >> shift & 255).sum::<u32>() + 2) / 4 << shift;
                pixels.push(mean(24) | mean(16) | mean(8) | mean(0));
            }
        }
        b = Backdrop { w, h, pixels: pixels.into() };
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_pictures() {
        let b = smaller(&Backdrop { w: 4, h: 2, pixels: vec![0xFF00_0004; 8].into() }, 2);
        assert_eq!((b.w, b.h, b.pixels), (2, 1, vec![0xFF00_0004; 2].into()));
    }
}
