//! The steps of a picture, and which areas of the window they change.

use super::{Color, Rect};
use crate::engine::ink::{Paint, Seg};
use std::collections::HashMap;
use std::hash::Hasher;
use std::ops::Range;
use std::sync::Arc;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows_numerics::Matrix3x2;

/// A part of the window in whole pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Area {
        Area { left, top, right, bottom }
    }

    /// All pixels that a shape can touch, with one more for its soft edge.
    pub fn around(r: Rect, scale: f32) -> Area {
        let edge = |v: f32| v.clamp(-1e7, 1e7) as i32;
        let (left, right) = (r.x.min(r.x + r.w) * scale, r.x.max(r.x + r.w) * scale);
        let (top, bottom) = (r.y.min(r.y + r.h) * scale, r.y.max(r.y + r.h) * scale);
        Area::new(edge(left.floor()) - 1, edge(top.floor()) - 1, edge(right.ceil()) + 1, edge(bottom.ceil()) + 1)
    }

    /// The pixels inside a clip. Direct2D rounds the edges of a clip like this.
    pub fn clip(r: Rect, scale: f32) -> Area {
        let edge = |v: f32| (v * scale - 0.5).ceil().clamp(-1e7, 1e7) as i32;
        Area::new(edge(r.x), edge(r.y), edge(r.x + r.w), edge(r.y + r.h))
    }

    pub fn w(&self) -> i32 {
        self.right - self.left
    }

    pub fn h(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn empty(&self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }

    /// The part that both have. It can be empty.
    pub fn cut(&self, b: Area) -> Area {
        Area::new(self.left.max(b.left), self.top.max(b.top), self.right.min(b.right), self.bottom.min(b.bottom))
    }

    /// What is left of it without `b`, in up to four parts.
    fn without(&self, b: Area) -> Vec<Area> {
        let c = self.cut(b);
        if c.empty() {
            return if self.empty() { vec![] } else { vec![*self] };
        }
        let mut parts = vec![
            Area::new(self.left, self.top, self.right, c.top),
            Area::new(self.left, c.bottom, self.right, self.bottom),
            Area::new(self.left, c.top, c.left, c.bottom),
            Area::new(c.right, c.top, self.right, c.bottom),
        ];
        parts.retain(|a| !a.empty());
        parts
    }

    fn join(&self, b: Area) -> Area {
        Area::new(self.left.min(b.left), self.top.min(b.top), self.right.max(b.right), self.bottom.max(b.bottom))
    }

    fn size(&self) -> i64 {
        self.w() as i64 * self.h() as i64
    }
}

/// A picture that a step draws.
#[derive(Clone)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub pixels: Arc<Vec<u32>>,
}

pub enum What {
    Fill { shape: Rect, radius: f32, color: Color },
    Edge { shape: Rect, radius: f32, color: Color, dashed: bool },
    Shade { shape: Rect, radius: f32, top: Color, bottom: Color },
    /// The middle and half the size of a light.
    Glow { at: Rect, color: Color },
    Ring { x: f32, y: f32, radius: f32, width: f32, color: Color },
    Lines { points: Range<usize>, width: f32, color: Color },
    Outline { segs: Range<usize>, paint: Paint, way: Matrix3x2, color: Color },
    Text { text: Range<usize>, format: IDWriteTextFormat, key: u64, place: Rect, color: Color },
    /// A picture inside a shape. `way` goes from its pixels to the window.
    Brush { image: Image, way: Matrix3x2, shape: Rect, radius: f32, sharp: bool },
    Picture { image: Image, place: Rect },
    Pattern { area: Rect, dots: bool, color: Color },
    Erase,
}

pub struct Step {
    pub what: What,
    /// The pixels that it can change.
    pub bounds: Area,
    pub clip: Area,
    /// Stands for everything that changes how it looks, without the part of the window that it is cut to.
    pub mark: u64,
}

impl Step {
    /// True if nothing below it shows in this part of the window.
    pub fn covers(&self, part: Area, scale: f32) -> bool {
        let inside = self.bounds.cut(part) == part;
        inside
            && match &self.what {
                What::Erase => true,
                What::Fill { shape, radius, color } if color.3 >= 1.0 => {
                    // The corners and the soft edges let something through.
                    let a = Area::around(shape.inset(*radius, *radius), scale);
                    Area::new(a.left + 2, a.top + 2, a.right - 2, a.bottom - 2).cut(part) == part
                }
                _ => false,
            }
    }
}

/// Everything that one picture of a window draws.
#[derive(Default)]
pub struct List {
    pub steps: Vec<Step>,
    pub text: String,
    pub segs: Vec<Seg>,
    pub points: Vec<(f32, f32)>,
}

impl List {
    pub fn clear(&mut self) {
        self.steps.clear();
        self.text.clear();
        self.segs.clear();
        self.points.clear();
    }

    pub fn marks(&self) -> Vec<(u64, Area)> {
        self.steps.iter().map(|s| (s.mark, s.bounds)).collect()
    }
}

/// A quick hash. It is only compared inside one run of the program.
#[derive(Clone, Copy)]
pub struct Mark(u64);

impl Mark {
    pub fn new(kind: u64) -> Mark {
        Mark(0x9E37_79B9_7F4A_7C15).add(kind)
    }

    pub fn add(self, v: u64) -> Mark {
        let wide = (self.0 ^ v) as u128 * 0xE703_7ED1_A0B4_28DB;
        Mark((wide as u64 ^ (wide >> 64) as u64).wrapping_add(0x2D35_8DCC_AA6C_78A5))
    }

    pub fn nums(self, all: &[f32]) -> Mark {
        all.chunks(2).fold(self, |m, two| m.add((two[0].to_bits() as u64) << 32 | two.get(1).map_or(1, |v| v.to_bits()) as u64))
    }

    pub fn rect(self, r: Rect) -> Mark {
        self.nums(&[r.x, r.y, r.w, r.h])
    }

    pub fn color(self, c: Color) -> Mark {
        self.nums(&[c.0, c.1, c.2, c.3])
    }

    pub fn area(self, a: Area) -> Mark {
        self.add((a.left as u64) << 32 | a.top as u32 as u64).add((a.right as u64) << 32 | a.bottom as u32 as u64)
    }

    pub fn text(mut self, text: &str) -> Mark {
        self.write(text.as_bytes());
        self
    }

    pub fn done(self) -> u64 {
        self.0
    }
}

impl Hasher for Mark {
    fn write(&mut self, bytes: &[u8]) {
        let mut parts = bytes.chunks_exact(8);
        for part in &mut parts {
            *self = self.add(u64::from_le_bytes(part.try_into().unwrap_or_default()));
        }
        // The length keeps texts apart that end with zeros.
        let end = parts.remainder().iter().fold(bytes.len() as u64, |v, b| v << 8 | *b as u64);
        *self = self.add(end);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// Takes text without keeping it.
impl std::fmt::Write for Mark {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.write(text.as_bytes());
        Ok(())
    }
}

/// One more area costs about as much as this many pixels.
const EXTRA: i64 = 24_000;

/// The areas where two pictures of the same window differ.
/// A step that both have in the same order leaves the same pixels, so only the others count. One that is only cut to
/// another part, such as a picture under the line between before and after, changes the pixels that just one part has.
pub fn changes(old: &[(u64, Area)], new: &[Step]) -> Vec<Area> {
    let same = |a: &(u64, Area), b: &Step| a.0 == b.mark && a.1 == b.bounds;
    let start = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let (old, new) = (&old[start..], &new[start..]);
    let end = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| same(a, b)).count();
    let (old, new) = (&old[..old.len() - end], &new[..new.len() - end]);
    let mut areas = vec![];
    // The places of each step in the old picture, the last one first.
    let mut places: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, step) in old.iter().enumerate().rev() {
        places.entry(step.0).or_default().push(i);
    }
    let mut next = 0;
    for step in new {
        let found = places.get_mut(&step.mark).and_then(|all| {
            while all.last().is_some_and(|i| *i < next) {
                all.pop();
            }
            all.pop()
        });
        match found {
            Some(i) => {
                old[next..i].iter().for_each(|o| add(&mut areas, o.1));
                old[i].1.without(step.bounds).into_iter().chain(step.bounds.without(old[i].1)).for_each(|a| add(&mut areas, a));
                next = i + 1;
            }
            None => add(&mut areas, step.bounds),
        }
    }
    old[next..].iter().for_each(|o| add(&mut areas, o.1));
    areas
}

/// Joins an area with the others where that is less work than one more.
fn add(areas: &mut Vec<Area>, mut new: Area) {
    let near = |a: &Area, b: Area| a.join(b).size() <= a.size() + b.size() + EXTRA;
    while let Some(i) = areas.iter().position(|a| near(a, new)) {
        new = new.join(areas.swap_remove(i));
    }
    areas.push(new);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(mark: u64, x: i32) -> Step {
        let bounds = Area::new(x, 0, x + 100, 100);
        Step { what: What::Erase, bounds, clip: bounds, mark }
    }

    #[test]
    fn finds_changed_areas() {
        let old: Vec<_> = [1, 2, 3, 4].map(|n| (n, step(n, n as i32 * 1000).bounds)).to_vec();
        let find = |marks: &[u64]| {
            let new: Vec<_> = marks.iter().map(|n| step(*n, *n as i32 * 1000)).collect();
            let mut found: Vec<_> = changes(&old, &new).iter().map(|a| a.left / 1000).collect();
            found.sort();
            found
        };
        assert!(find(&[1, 2, 3, 4]).is_empty());
        assert_eq!(find(&[1, 2, 4]), [3]);
        assert_eq!(find(&[1, 5, 2, 3, 4]), [5]);
        assert_eq!(find(&[1, 6, 3, 7]), [2, 4, 6, 7]);
        // The same steps in another order can cover each other in another way.
        assert_eq!(find(&[1, 3, 2, 4]), [2]);
        assert_eq!(find(&[]), [1, 2, 3, 4]);
    }

    #[test]
    fn another_cut_changes_only_the_difference() {
        let cut = |x| Step { bounds: Area::new(0, 0, x, 1000), ..step(1, 0) };
        let old = [(1, cut(500).bounds)];
        assert_eq!(changes(&old, &[cut(510)]), [Area::new(500, 0, 510, 1000)]);
        assert_eq!(changes(&old, &[cut(490)]), [Area::new(490, 0, 500, 1000)]);
        assert!(changes(&old, &[cut(500)]).is_empty());
        let (a, b) = (Area::new(0, 0, 10, 10), Area::new(2, 3, 5, 6));
        assert_eq!(a.without(b).iter().map(Area::size).sum::<i64>(), 91);
        assert_eq!((a.without(a).len(), a.without(Area::new(20, 0, 30, 10))), (0, vec![a]));
    }

    #[test]
    fn joins_near_areas() {
        let mut areas = vec![];
        for x in [0, 90, 180, 5000] {
            add(&mut areas, Area::new(x, 0, x + 80, 50));
        }
        assert_eq!(areas, [Area::new(0, 0, 260, 50), Area::new(5000, 0, 5080, 50)]);
    }

    #[test]
    fn tells_texts_apart() {
        let mark = |t: &str| Mark::new(0).text(t).done();
        assert_eq!(mark("one text"), mark("one text"));
        for (a, b) in [("", "\0"), ("a", "a\0"), ("12345678", "123456789"), ("ab", "ba")] {
            assert_ne!(mark(a), mark(b));
        }
    }
}
