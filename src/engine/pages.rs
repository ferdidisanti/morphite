//! Joins the pages of several PDFs under one page tree: which pages, on what paper, with numbers and drawings.

use super::ink::{self, Ink, Matrix, both};
use crate::settings::{Num, Paint, Settings};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{HashMap, HashSet};

type Res<T> = lopdf::Result<T>;

/// Points in a millimeter.
const MM: f64 = 72.0 / 25.4;
/// Width and height in points, in the order of `Num::MergePaper` from its third choice.
pub const PAPERS: [(f64, f64); 6] = [(595.276, 841.89), (612.0, 792.0), (841.89, 1190.551), (419.528, 595.276), (612.0, 1008.0), (792.0, 1224.0)];
/// The space between pages that share a sheet.
const GUTTER: f64 = 10.0;

const WHITE: u32 = 0xFF_FFFF;

/// How the pages of the new PDF look. The settings of Merge hold it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Layout {
    /// 0 keeps the size of each page, 1 takes the width of the first page. The others are `PAPERS`.
    pub paper: usize,
    /// 0 follows each page, 1 is portrait, 2 is landscape.
    pub turn: usize,
    pub margin: f64,
    /// Pages on one sheet: 1 or an even number.
    pub sheet: usize,
    /// 0 has no page numbers, then left, middle and right at the bottom, the same at the top,
    /// and then halfway up at the left and the right side.
    pub numbers: usize,
    /// The color of the paper, or nothing if it is white.
    pub color: Option<u32>,
}

/// True if dark letters are hard to read on this color.
pub fn dark(color: u32) -> bool {
    299 * (color >> 16 & 255) + 587 * (color >> 8 & 255) + 114 * (color & 255) < 127_500
}

/// The number of pages on a sheet for a wish. An odd number leaves a hole, so it becomes the next even one.
pub fn full_sheet(wish: usize) -> usize {
    if wish > 1 { wish + wish % 2 } else { 1 }
}

/// Where the number of a page stands: from the left, from the bottom, and its size.
pub struct Spot {
    pub x: f64,
    pub up: f64,
    pub size: f64,
}

impl Layout {
    /// The place of a page number with this many digits on a page of `w` by `h` points.
    pub fn number_spot(&self, (w, h): (f64, f64), digits: usize) -> Spot {
        // Pictures can be far larger than paper, and the number grows with them.
        let size = (w.min(h) / 60.0).max(9.0);
        // Every digit of Helvetica is this wide.
        let wide = digits as f64 * size * 0.556;
        let side = (size * 3.0).max(self.margin);
        // At the sides the number stands in the middle of the margin, not on the page.
        let beside = (self.margin / 2.0 - wide / 2.0).max(size * 1.6);
        let x = match self.numbers {
            7 => beside,
            8 => w - beside - wide,
            n => match n.saturating_sub(1) % 3 {
                0 => side,
                1 => (w - wide) / 2.0,
                _ => w - side - wide,
            },
        };
        let edge = (self.margin / 2.0 - size * 0.35).max(size * 1.6);
        // The letters are about 0.7 of their size high.
        let up = match self.numbers {
            0..4 => edge,
            4..7 => h - edge - size * 0.7,
            _ => (h - size * 0.7) / 2.0,
        };
        Spot { x, up, size }
    }

    pub fn new(s: &Settings) -> Self {
        let num = |n| s.num(n) as usize;
        Layout {
            paper: num(Num::MergePaper),
            turn: num(Num::MergeTurn),
            margin: s.num(Num::MergeMargin) as f64 * MM,
            sheet: full_sheet(num(Num::MergeSheet)),
            numbers: num(Num::MergeNumbers),
            color: Some(s.paint(Paint::Page)).filter(|c| *c != WHITE),
        }
    }

    /// The paper for a page of this size, or nothing if the page keeps its size.
    fn fixed(&self, landscape: bool) -> Option<(f64, f64)> {
        let (a, b) = *PAPERS.get(self.paper.checked_sub(2)?)?;
        let landscape = match self.turn {
            0 => landscape,
            t => t == 2,
        };
        Some(if landscape { (b, a) } else { (a, b) })
    }

    /// Swaps the sides of a paper that lies the wrong way.
    fn facing(&self, (w, h): (f64, f64)) -> (f64, f64) {
        let swap = match self.turn {
            1 => w > h,
            2 => w < h,
            _ => false,
        };
        if swap { (h, w) } else { (w, h) }
    }

    /// True if a page gets another size or place.
    pub fn moves_pages(&self) -> bool {
        self.paper > 0 || self.margin > 0.0 || self.turn > 0
    }

    /// The paper of a page that a reader shows as `w` by `h` points, and the scale of the page on it.
    /// `first` is the width of the first page.
    pub fn paper_for(&self, (w, h): (f64, f64), first: f64) -> (f64, f64, f64) {
        let m = self.margin;
        let fit = |pw: f64, ph: f64| ((pw - 2.0 * m).max(20.0) / w).min((ph - 2.0 * m).max(20.0) / h);
        if let Some((pw, ph)) = self.fixed(w > h) {
            return (pw, ph, fit(pw, ph));
        }
        let k = if self.paper == 1 && first > 0.0 { first / w } else { 1.0 };
        let (pw, ph) = (w * k + 2.0 * m, h * k + 2.0 * m);
        let (tw, th) = self.facing((pw, ph));
        if tw == pw {
            return (pw, ph, k);
        }
        // The other way round, and with the same width if all pages share it.
        let (tw, th) = if self.paper == 1 { (pw, pw * th / tw) } else { (tw, th) };
        (tw, th, fit(tw, th))
    }
}

pub struct Source {
    pub doc: Document,
    /// The name of the file without its ending, for messages.
    pub name: String,
    /// The pages to use, such as "1-3, 8". Empty uses all.
    pub part: String,
    /// Quarter turns to the right.
    pub turn: i32,
    /// What the user drew on the pages.
    pub inks: Vec<Ink>,
    /// The pages, from 0 or `ALL`, whose paper has another color than the others.
    pub papers: Vec<(usize, u32)>,
    /// The pages, from 0, whose finished page turns as a whole, with its paper, margin and number.
    pub turns: Vec<(usize, i32)>,
}

impl Source {
    /// The quarter turns of the finished page with this page of the file.
    fn turn_of(&self, page: usize) -> i32 {
        self.turns.iter().find(|t| t.0 == page).map_or(0, |t| t.1)
    }
}

/// Stands for all pages of a file in `Source::papers`.
pub const ALL: usize = usize::MAX;

/// Reads a choice of pages such as "1-3, 8, 12-". Returns places from 0. "5-1" goes backwards.
pub fn pick(text: &str, count: usize) -> Result<Vec<usize>, String> {
    if text.trim().is_empty() {
        return Ok((0..count).collect());
    }
    let mut all = vec![];
    for part in text.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        let bad = || format!("\"{part}\" is not a page or a range of pages");
        let page = |t: &str, open: usize| match t.trim() {
            "" => Ok(open),
            t => t.parse::<usize>().map_err(|_| bad()),
        };
        let (a, b) = match part.split_once('-') {
            Some((a, b)) if !(a.trim().is_empty() && b.trim().is_empty()) => (page(a, 1)?, page(b, count)?),
            Some(_) => return Err(bad()),
            None => (page(part, 0)?, page(part, 0)?),
        };
        if a == 0 || b == 0 || a.max(b) > count {
            return Err(format!("There is no page {}, only 1 to {count}", if a == 0 || b == 0 { 0 } else { a.max(b) }));
        }
        if a <= b { all.extend(a - 1..b) } else { all.extend((b - 1..a).rev()) }
    }
    if all.is_empty() { Err("No pages are chosen".into()) } else { Ok(all) }
}

/// One page of the new file.
#[derive(Clone, Copy)]
struct Page {
    id: ObjectId,
    file: usize,
}

struct Mark {
    level: usize,
    title: Object,
    dest: Vec<Object>,
}

/// Where a page of a file is on a page of the new file.
#[derive(Clone, PartialEq, Debug)]
pub struct Put {
    pub file: usize,
    /// The page of the file, from 0.
    pub page: usize,
    /// From points on the page of the file, before the user turned it, to points on the new page.
    /// Both count from the upper left corner.
    pub m: Matrix,
    /// The width and the height of the page of the file.
    pub size: (f32, f32),
}

pub struct Joined {
    pub doc: Document,
    pub pages: usize,
    /// The page, from 0, where each file starts.
    pub starts: Vec<usize>,
    /// The width and the height of each page in points.
    pub sizes: Vec<(f32, f32)>,
    /// With several pages on a sheet: where the pages of each file are on the sheet where it starts,
    /// as left, top, width and height from 0 to 1.
    pub cells: Vec<Vec<[f32; 4]>>,
    /// The pages of the files on each new page.
    pub puts: Vec<Vec<Put>>,
    /// The pages before they share sheets.
    pub content: usize,
}

/// Joins the pages. The streams of the new document are not compressed yet.
pub fn join(sources: Vec<Source>, layout: &Layout) -> Result<Joined, String> {
    let mut out = Document::with_version("1.7");
    let mut lists: Vec<Vec<ObjectId>> = vec![];
    let mut old: HashSet<ObjectId> = HashSet::new();
    let mut marks: Vec<Vec<Mark>> = vec![];
    // The place of each chosen page in its file with the turn of its finished page, the turn of the file, and its drawings.
    let mut own: Vec<(Vec<(usize, i32)>, i32, Vec<Ink>)> = vec![];
    let mut papers = vec![];
    let failed = |name: &str| {
        let name = name.to_string();
        move |e: lopdf::Error| format!("Cannot join the pages of {name}: {e}")
    };
    for mut src in sources {
        prepare(&mut src.doc, src.turn).map_err(failed(&src.name))?;
        src.doc.renumber_objects_with(out.max_id + 1);
        let ids: Vec<ObjectId> = src.doc.get_pages().into_values().collect();
        let picked = pick(&src.part, ids.len()).map_err(|e| format!("{}: {e}", src.name))?;
        let turned = picked.iter().map(|page| (*page, src.turn_of(*page))).collect();
        let named = named(&src.doc);
        fix_links(&mut src.doc, &ids, &named);
        let mut found = vec![];
        outline(&src.doc, &named, &mut found);
        out.max_id = out.max_id.max(src.doc.max_id);
        for (id, object) in src.doc.objects {
            // The old catalogs and page trees are replaced. Outlines point into them.
            if !matches!(object.type_name().unwrap_or(b""), b"Catalog" | b"Pages" | b"Outlines" | b"Outline") {
                out.objects.insert(id, object);
            }
        }
        lists.push(picked.iter().map(|i| ids[*i]).collect());
        old.extend(ids);
        own.push((turned, src.turn, src.inks));
        papers.push(src.papers);
        marks.push(found);
    }

    let mut pages: Vec<Page> = lists.iter().enumerate().flat_map(|(file, l)| l.iter().map(move |id| Page { id: *id, file })).collect();
    let began: Vec<Option<ObjectId>> = lists.iter().map(|l| l.first().copied()).collect();
    let broken = |e: lopdf::Error| format!("Cannot join the pages: {e}");
    // A page can appear twice. The second one needs its own object.
    let mut used = HashSet::new();
    for page in &mut pages {
        if !used.insert(page.id) {
            page.id = copy_page(&mut out, page.id).map_err(broken)?;
        }
    }
    // Pages that nobody chose must not stay hidden in the file.
    for id in old.difference(&used) {
        out.objects.remove(id);
    }

    // The way from each page of a file to the page as it is stored.
    let chosen = || pages.iter().zip(own.iter().flat_map(|o| o.0.iter().copied()));
    let turned: Vec<(ObjectId, i32)> = chosen().map(|(p, (_, turn))| (p.id, turn)).collect();
    let from: Vec<(ObjectId, usize, usize, Matrix, (f64, f64))> = chosen()
        .map(|(p, (page, _))| {
            let (m, size) = stored(&out, p.id, own[p.file].1);
            (p.id, p.file, page, m, size)
        })
        .collect();

    let mut moves: HashMap<ObjectId, Move> = HashMap::new();
    let mut cells: Vec<Cell> = vec![];
    let content = pages.len();
    let layout = &Layout { sheet: layout.sheet.min(full_sheet(content)), ..*layout };
    if layout.sheet > 1 {
        pages = share_sheets(&mut out, &pages, layout, &mut moves, &mut cells).map_err(broken)?;
    } else if layout.moves_pages() {
        let first = pages.first().map_or(0.0, |p| shown(&out, p.id).0);
        for page in &pages {
            let m = place(&mut out, page.id, layout, first).map_err(broken)?;
            moves.insert(page.id, m);
        }
    }

    // The finished pages turn as a whole. On a sheet for several pages, the first one decides.
    let mut whole: HashMap<ObjectId, i32> = HashMap::new();
    for (id, turn) in turned {
        whole.entry(moves.get(&id).and_then(|m| m.to).unwrap_or(id)).or_insert(turn);
    }
    for (id, turn) in &whole {
        turn_right(&mut out, *id, *turn).map_err(broken)?;
    }
    for cell in &mut cells {
        for _ in 0..whole[&cell.sheet].rem_euclid(4) {
            let [x, y, w, h] = cell.place;
            cell.place = [1.0 - y - h, x, h, w];
        }
    }

    let mut puts: Vec<Vec<Put>> = vec![vec![]; pages.len()];
    let places: HashMap<ObjectId, usize> = pages.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
    let mut drawn: HashMap<ObjectId, (String, HashSet<i32>)> = HashMap::new();
    for (id, file, page, m, size) in from {
        let go = moves.get(&id);
        let to = go.and_then(|g| g.to).unwrap_or(id);
        let m = go.map_or(m, |g| both(m, g.m));
        for ink in own[file].2.iter().filter(|i| i.page == page) {
            let page = drawn.entry(to).or_default();
            page.0 += &ink.commands(m);
            page.1.insert(ink.percent());
        }
        if let Some(i) = places.get(&to) {
            puts[*i].push(Put { file, page, m: both(m, seen(&out, to)), size: (size.0 as f32, size.1 as f32) });
        }
    }
    // One look for each strength of a see-through color.
    let mut looks: HashMap<i32, ObjectId> = HashMap::new();
    for (id, (commands, percents)) in drawn {
        wrap(&mut out, id, "q\n".into(), format!("\nQ\n{commands}")).map_err(broken)?;
        for percent in percents.into_iter().filter(|p| *p < 100) {
            let look = *looks.entry(percent).or_insert_with(|| {
                let mut look = Dictionary::new();
                look.set("Type", "ExtGState");
                look.set("CA", percent as f32 / 100.0);
                look.set("ca", percent as f32 / 100.0);
                out.add_object(look)
            });
            add_resource(&mut out, id, b"ExtGState", &format!("MorphiteInk{percent}"), look).map_err(broken)?;
        }
    }

    // On a sheet for several pages, the first one with its own color decides.
    let paper = |puts: &Vec<Put>| {
        let own = |p: &Put| papers[p.file].iter().find(|c| c.0 == p.page || c.0 == ALL).map(|c| c.1);
        puts.iter().find_map(own).or(layout.color).unwrap_or(WHITE)
    };
    let colors: Vec<u32> = puts.iter().map(paper).collect();
    if layout.numbers > 0 {
        let font = font(&mut out);
        for (i, page) in pages.iter().enumerate() {
            number(&mut out, page.id, whole[&page.id], i + 1, layout, colors[i], font).map_err(broken)?;
        }
    }
    for (page, color) in pages.iter().zip(&colors).filter(|c| *c.1 != WHITE) {
        paint(&mut out, page.id, *color).map_err(broken)?;
    }

    let tree = out.new_object_id();
    let alive: HashSet<ObjectId> = pages.iter().map(|p| p.id).collect();
    for page in &pages {
        if let Some(Object::Dictionary(d)) = out.objects.get_mut(&page.id) {
            d.set("Parent", tree);
        }
    }
    mend_links(&mut out, &pages, &alive, &moves);
    let mut kids = Dictionary::new();
    kids.set("Type", "Pages");
    kids.set("Count", pages.len() as i64);
    kids.set("Kids", pages.iter().map(|p| Object::Reference(p.id)).collect::<Vec<_>>());
    out.objects.insert(tree, Object::Dictionary(kids));
    let mut root = Dictionary::new();
    root.set("Type", "Catalog");
    root.set("Pages", tree);
    // The bookmarks of the files stay, as long as their pages do.
    let mut all: Vec<Mark> = marks.into_iter().flatten().collect();
    all.retain_mut(|m| mend(&mut m.dest, &alive, &moves));
    if let Some(id) = write_outline(&mut out, all) {
        root.set("Outlines", id);
    }
    let catalog = out.add_object(root);
    out.trailer.set("Root", catalog);
    let sizes = pages.iter().map(|p| shown(&out, p.id)).map(|(w, h)| (w as f32, h as f32)).collect();
    out.prune_objects();
    out.renumber_objects();
    let start = |id: &Option<ObjectId>| {
        let id = (*id)?;
        let id = moves.get(&id).and_then(|m| m.to).unwrap_or(id);
        pages.iter().position(|p| p.id == id)
    };
    let starts: Vec<usize> = began.iter().map(|id| start(id).unwrap_or(0)).collect();
    let on_sheet = |(file, start): (usize, &usize)| cells.iter().filter(|c| c.file == file && c.sheet == pages[*start].id).map(|c| c.place).collect();
    let cells = starts.iter().enumerate().map(on_sheet).collect();
    Ok(Joined { doc: out, pages: pages.len(), starts, sizes, cells, puts, content })
}

// One page alone, for the preview.

/// Marks the place of a picture in a page from `picture_page`. The value is the number of the file.
const STAND_IN: &[u8] = b"MorphiteFile";

/// A document with one page of this size in points. Its picture is only a stand-in.
pub fn picture_page((w, h): (f64, f64), file: usize) -> Document {
    let mut doc = Document::with_version("1.7");
    let mut picture = Dictionary::new();
    picture.set("Type", "XObject");
    picture.set("Subtype", "Image");
    picture.set(STAND_IN, file as i64);
    let picture = doc.add_object(Stream::new(picture, vec![]));
    let mut drawings = Dictionary::new();
    drawings.set("I", picture);
    let mut resources = Dictionary::new();
    resources.set("XObject", drawings);
    let content = stream(&mut doc, format!("q {w:.4} 0 0 {h:.4} 0 0 cm /I Do Q"));
    let mut page = new_page(w, h);
    page.set("Resources", resources);
    page.set("Contents", content);
    let page = doc.add_object(page);
    root_of(&mut doc, page);
    doc
}

/// Makes a page the only one of a document.
fn root_of(doc: &mut Document, page: ObjectId) {
    let mut kids = Dictionary::new();
    kids.set("Type", "Pages");
    kids.set("Count", 1);
    kids.set("Kids", vec![Object::Reference(page)]);
    let tree = doc.add_object(kids);
    if let Ok(page) = doc.get_dictionary_mut(page) {
        page.set("Parent", tree);
    }
    let mut root = Dictionary::new();
    root.set("Type", "Catalog");
    root.set("Pages", tree);
    let root = doc.add_object(root);
    doc.trailer.set("Root", root);
}

fn references(o: &Object, found: &mut Vec<ObjectId>) {
    match o {
        Object::Reference(id) => found.push(*id),
        Object::Array(all) => all.iter().for_each(|o| references(o, found)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| references(o, found)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| references(o, found)),
        _ => {}
    }
}

/// Copies one page, counted from 0, with only what it needs. `picture` gives the JPEG data and the size
/// for each stand-in on it.
pub fn alone(doc: &Document, page: usize, mut picture: impl FnMut(usize) -> Result<(Vec<u8>, u32, u32), String>) -> Result<Document, String> {
    let id = *doc.get_pages().get(&(page as u32 + 1)).ok_or("There is no such page")?;
    let mut own = doc.get_dictionary(id).map_err(|e| e.to_string())?.clone();
    own.remove(b"Parent");
    let mut out = Document::with_version("1.7");
    out.max_id = doc.max_id;
    let own = Object::Dictionary(own);
    let mut todo = vec![];
    references(&own, &mut todo);
    out.objects.insert(id, own);
    while let Some(next) = todo.pop() {
        let Some(o) = doc.objects.get(&next).filter(|_| !out.objects.contains_key(&next)) else { continue };
        // Links lead to other pages, and those would bring the whole file.
        if matches!(o.type_name().unwrap_or(b""), b"Page" | b"Pages" | b"Catalog") {
            continue;
        }
        references(o, &mut todo);
        let mut o = o.clone();
        if let Object::Stream(s) = &mut o
            && let Ok(file) = s.dict.get(STAND_IN).and_then(Object::as_i64)
        {
            let (data, w, h) = picture(file as usize)?;
            let mut d = Dictionary::new();
            d.set("Type", "XObject");
            d.set("Subtype", "Image");
            d.set("Width", w as i64);
            d.set("Height", h as i64);
            d.set("BitsPerComponent", 8);
            d.set("ColorSpace", "DeviceRGB");
            d.set("Filter", "DCTDecode");
            *s = Stream::new(d, data);
        }
        out.objects.insert(next, o);
    }
    root_of(&mut out, id);
    Ok(out)
}

/// Gives every page what it took from the page tree, and turns it.
fn prepare(doc: &mut Document, turn: i32) -> Res<()> {
    for id in doc.get_pages().into_values() {
        let mut page = doc.get_dictionary(id)?.clone();
        for key in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
            if !page.has(key)
                && let Some(value) = inherited(doc, id, key)
            {
                page.set(key, value);
            }
        }
        if !page.has(b"MediaBox") {
            page.set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
        }
        // Article threads would keep pages alive that nobody chose.
        page.remove(b"B");
        doc.objects.insert(id, Object::Dictionary(page));
        turn_right(doc, id, turn)?;
    }
    Ok(())
}

/// Turns a page by quarter turns, with everything on it.
fn turn_right(doc: &mut Document, id: ObjectId, turn: i32) -> Res<()> {
    if turn != 0 {
        let now = doc.get_dictionary(id)?.get_deref(b"Rotate", doc).and_then(Object::as_i64).unwrap_or(0);
        doc.get_dictionary_mut(id)?.set("Rotate", (now + 90 * turn as i64).rem_euclid(360));
    }
    Ok(())
}

/// A page attribute that the page may take from the page tree above it.
fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut id = page;
    for _ in 0..64 {
        let node = doc.get_dictionary(id).ok()?;
        if let Ok(value) = node.get(key) {
            return Some(value.clone());
        }
        id = node.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

// Boxes and sizes.

/// A rectangle as left, bottom, width and height.
type Area = (f64, f64, f64, f64);

fn numbers(doc: &Document, o: &Object) -> Option<Vec<f64>> {
    let (_, o) = doc.dereference(o).ok()?;
    o.as_array().ok()?.iter().map(|v| doc.dereference(v).ok()?.1.as_float_f64().ok()).collect()
}

fn area(doc: &Document, page: &Dictionary, key: &[u8]) -> Option<Area> {
    let n = numbers(doc, page.get(key).ok()?).filter(|n| n.len() == 4)?;
    let (x, y) = (n[0].min(n[2]), n[1].min(n[3]));
    let (w, h) = ((n[2] - n[0]).abs(), (n[3] - n[1]).abs());
    (w > 0.0 && h > 0.0).then_some((x, y, w, h))
}

/// The visible part of a page, its quarter turns to the right, and its unit.
fn shape(doc: &Document, id: ObjectId) -> (Area, i64, f64) {
    let Ok(page) = doc.get_dictionary(id) else { return ((0.0, 0.0, 612.0, 792.0), 0, 1.0) };
    let media = area(doc, page, b"MediaBox").unwrap_or((0.0, 0.0, 612.0, 792.0));
    let inside = area(doc, page, b"CropBox").and_then(|c| {
        let (x, y) = (c.0.max(media.0), c.1.max(media.1));
        let (w, h) = ((c.0 + c.2).min(media.0 + media.2) - x, (c.1 + c.3).min(media.1 + media.3) - y);
        (w > 0.0 && h > 0.0).then_some((x, y, w, h))
    });
    let turns = page.get_deref(b"Rotate", doc).and_then(Object::as_i64).unwrap_or(0).div_euclid(90).rem_euclid(4);
    let unit = page.get_deref(b"UserUnit", doc).and_then(Object::as_float_f64).unwrap_or(1.0);
    (inside.unwrap_or(media), turns, if unit > 0.0 { unit } else { 1.0 })
}

/// The size of a page as a reader shows it.
fn shown(doc: &Document, id: ObjectId) -> (f64, f64) {
    let ((_, _, w, h), turns, unit) = shape(doc, id);
    if turns % 2 == 1 { (h * unit, w * unit) } else { (w * unit, h * unit) }
}

fn new_page(w: f64, h: f64) -> Dictionary {
    let mut page = Dictionary::new();
    page.set("Type", "Page");
    page.set("MediaBox", vec![0.into(), 0.into(), w.into(), h.into()]);
    page.set("Resources", Dictionary::new());
    page
}

fn stream(doc: &mut Document, content: String) -> ObjectId {
    doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()))
}

/// Puts drawing commands before and after the content of a page.
fn wrap(doc: &mut Document, id: ObjectId, before: String, after: String) -> Res<()> {
    let old: Vec<Object> = doc.get_page_contents(id).into_iter().map(Object::Reference).collect();
    let mut all = vec![Object::Reference(stream(doc, before))];
    all.extend(old);
    all.push(Object::Reference(stream(doc, after)));
    doc.get_dictionary_mut(id)?.set("Contents", all);
    Ok(())
}

/// A color as a PDF writes it.
fn tint(color: u32) -> String {
    let part = |shift: u32| (color >> shift & 255) as f64 / 255.0;
    format!("{:.4} {:.4} {:.4}", part(16), part(8), part(0))
}

/// Puts a color under everything on a page.
fn paint(doc: &mut Document, id: ObjectId, color: u32) -> Res<()> {
    let ((x, y, w, h), ..) = shape(doc, id);
    wrap(doc, id, format!("q {} rg {x:.4} {y:.4} {w:.4} {h:.4} re f Q q\n", tint(color)), "\nQ\n".into())
}

/// How the content of a page moved: scale, then right, then up.
#[derive(Clone, Copy, Debug)]
struct Move {
    /// The new page, if the content went to another one.
    to: Option<ObjectId>,
    k: f64,
    x: f64,
    y: f64,
    /// The whole way, also with a turn.
    m: Matrix,
}

/// The way from a point on a page of a file, before the user turned it, to the page as it is stored.
/// Also gives the size of that page.
fn stored(doc: &Document, id: ObjectId, turn: i32) -> (Matrix, (f64, f64)) {
    let (box_, turns, unit) = shape(doc, id);
    let turns = (turns - turn as i64).rem_euclid(4);
    let (w, h) = if turns % 2 == 1 { (box_.3, box_.2) } else { (box_.2, box_.3) };
    // The upright page counts from its lower left corner.
    let up = [1.0 / unit, 0.0, 0.0, -1.0 / unit, 0.0, h];
    (both(up, ink::inverse(upright(box_, turns))), (w * unit, h * unit))
}

/// The way from a page as it is stored to the page as a reader shows it, from its upper left corner.
fn seen(doc: &Document, id: ObjectId) -> Matrix {
    let (box_, turns, unit) = shape(doc, id);
    let h = if turns % 2 == 1 { box_.2 } else { box_.3 };
    both(upright(box_, turns), [unit, 0.0, 0.0, -unit, 0.0, h * unit])
}

/// Gives a page one more resource, such as a font.
fn add_resource(doc: &mut Document, id: ObjectId, kind: &[u8], name: &str, object: ObjectId) -> Res<()> {
    let mut resources = own_dictionary(doc, id, b"Resources");
    let mut list = resources.get_deref(kind, doc).ok().and_then(|o| o.as_dict().ok().cloned()).unwrap_or_default();
    list.set(name, object);
    resources.set(kind, list);
    doc.get_dictionary_mut(id)?.set("Resources", resources);
    Ok(())
}

/// Puts a page on its paper. The page keeps its text, its links and its turn.
fn place(doc: &mut Document, id: ObjectId, layout: &Layout, first: f64) -> Res<Move> {
    let ((x, y, w, h), turns, unit) = shape(doc, id);
    let (vw, vh) = shown(doc, id);
    let (pw, ph, k) = layout.paper_for((vw, vh), first);
    let k = k * unit;
    // The page keeps its turn, so the paper turns back for it.
    let (pw, ph) = if turns % 2 == 1 { (ph, pw) } else { (pw, ph) };
    let (dx, dy) = ((pw - w * k) / 2.0 - x * k, (ph - h * k) / 2.0 - y * k);
    // What the crop of the page hid stays hidden.
    wrap(doc, id, format!("q {k:.6} 0 0 {k:.6} {dx:.4} {dy:.4} cm {x:.4} {y:.4} {w:.4} {h:.4} re W n q\n"), "\nQ Q\n".into())?;
    let page = doc.get_dictionary_mut(id)?;
    for key in [&b"CropBox"[..], b"TrimBox", b"BleedBox", b"ArtBox", b"UserUnit"] {
        page.remove(key);
    }
    page.set("MediaBox", vec![0.into(), 0.into(), pw.into(), ph.into()]);
    let go = Move { to: None, k, x: dx, y: dy, m: [k, 0.0, 0.0, k, dx, dy] };
    for note in annotations(doc, id) {
        let Ok(note) = doc.get_dictionary_mut(note) else { continue };
        for key in [&b"Rect"[..], b"QuadPoints", b"Vertices", b"L"] {
            if let Ok(Object::Array(points)) = note.get_mut(key) {
                for (i, p) in points.iter_mut().enumerate() {
                    if let Ok(v) = p.as_float_f64() {
                        *p = (v * k + if i % 2 == 0 { dx } else { dy }).into();
                    }
                }
            }
        }
    }
    Ok(go)
}

/// The annotations of a page, such as its links. Each one becomes an object of its own.
fn annotations(doc: &mut Document, id: ObjectId) -> Vec<ObjectId> {
    let list = doc.get_dictionary(id).ok().and_then(|p| p.get_deref(b"Annots", doc).ok()?.as_array().ok().cloned());
    let Some(list) = list else { return vec![] };
    let ids: Vec<ObjectId> = list
        .into_iter()
        .filter_map(|o| match o {
            Object::Reference(id) => Some(id),
            Object::Dictionary(d) => Some(doc.add_object(d)),
            _ => None,
        })
        .collect();
    if let Ok(page) = doc.get_dictionary_mut(id) {
        page.set("Annots", ids.iter().map(|i| Object::Reference(*i)).collect::<Vec<_>>());
    }
    ids
}

fn copy_page(doc: &mut Document, id: ObjectId) -> Res<ObjectId> {
    let notes = annotations(doc, id);
    let page = doc.get_dictionary(id)?.clone();
    let new = doc.add_object(page);
    let mut copies = vec![];
    for note in notes {
        let Ok(mut d) = doc.get_dictionary(note).cloned() else { continue };
        d.set("P", new);
        copies.push(Object::Reference(doc.add_object(d)));
    }
    if !copies.is_empty() {
        doc.get_dictionary_mut(new)?.set("Annots", copies);
    }
    Ok(new)
}

// Several pages on one sheet.

/// The matrix that turns a page upright with its corner at 0, 0.
fn upright((x, y, w, h): Area, turns: i64) -> [f64; 6] {
    match turns {
        1 => [0.0, -1.0, 1.0, 0.0, -y, x + w],
        2 => [-1.0, 0.0, 0.0, -1.0, x + w, y + h],
        3 => [0.0, 1.0, -1.0, 0.0, y + h, -x],
        _ => [1.0, 0.0, 0.0, 1.0, -x, -y],
    }
}

/// The place of one page on a sheet.
struct Cell {
    file: usize,
    sheet: ObjectId,
    place: [f32; 4],
}

/// The columns and the rows that show `n` pages of `w` by `h` as large as possible on a paper, and their scale.
fn grid(n: usize, (pw, ph): (f64, f64), margin: f64, (w, h): (f64, f64)) -> (usize, usize, f64) {
    let room = |all: f64, n: usize| ((all - 2.0 * margin - GUTTER * (n as f64 - 1.0)) / n as f64).max(1.0);
    let with = |columns: usize| {
        let rows = n.div_ceil(columns);
        (columns, rows, (room(pw, columns) / w).min(room(ph, rows) / h))
    };
    (1..=n).map(with).reduce(|a, b| if b.2 > a.2 + 1e-9 { b } else { a }).unwrap_or((1, 1, 1.0))
}

fn share_sheets(
    doc: &mut Document,
    pages: &[Page],
    layout: &Layout,
    moves: &mut HashMap<ObjectId, Move>,
    cells: &mut Vec<Cell>,
) -> Res<Vec<Page>> {
    let mut sheets = vec![];
    let mut from = 0;
    while from < pages.len() {
        let to = (from + layout.sheet).min(pages.len());
        let group = &pages[from..to];
        from = to;
        let (vw, vh) = shown(doc, group[0].id);
        let best = |paper| grid(layout.sheet, paper, layout.margin, (vw, vh));
        // Two upright pages stand next to each other on a wide sheet.
        let landscape = if layout.turn == 0 { vw <= vh } else { layout.turn == 2 };
        let (pw, ph) = match layout.fixed(vw > vh) {
            None if layout.sheet == 2 && landscape => (vw * 2.0 + GUTTER + 2.0 * layout.margin, vh + 2.0 * layout.margin),
            None if layout.sheet == 2 => (vw + 2.0 * layout.margin, vh * 2.0 + GUTTER + 2.0 * layout.margin),
            own => {
                let (w, h) = own.unwrap_or((vw + 2.0 * layout.margin, vh + 2.0 * layout.margin));
                // The paper lies the way that makes the pages larger.
                if layout.turn == 0 && best((h, w)).2 > best((w, h)).2 + 1e-9 { (h, w) } else { (w, h) }
            }
        };
        let (pw, ph) = layout.facing((pw, ph));
        let (columns, rows, _) = best((pw, ph));
        let (columns, rows) = (columns as f64, rows as f64);
        let cell = |room: f64, n: f64| ((room - 2.0 * layout.margin - GUTTER * (n - 1.0)) / n).max(20.0);
        let (cw, ch) = (cell(pw, columns), cell(ph, rows));
        let id = doc.add_object(new_page(pw, ph));
        let mut drawn = String::new();
        let mut forms = Dictionary::new();
        for (i, page) in group.iter().enumerate() {
            let (sw, sh) = shown(doc, page.id);
            let k = (cw / sw).min(ch / sh);
            let (column, row) = (i % columns as usize, i / columns as usize);
            let x = layout.margin + column as f64 * (cw + GUTTER) + (cw - sw * k) / 2.0;
            let y = ph - layout.margin - row as f64 * (ch + GUTTER) - ch + (ch - sh * k) / 2.0;
            let place = [x / pw, (ph - y - sh * k) / ph, sw * k / pw, sh * k / ph].map(|v| v as f32);
            cells.push(Cell { file: page.file, sheet: id, place });
            let (box_, turns, unit) = shape(doc, page.id);
            let k = k * unit;
            let m = upright(box_, turns);
            drawn += &format!("q {:.6} {:.6} {:.6} {:.6} {:.4} {:.4} cm /P{i} Do Q\n", m[0] * k, m[1] * k, m[2] * k, m[3] * k, m[4] * k + x, m[5] * k + y);
            let form = as_form(doc, page.id, box_)?;
            forms.set(format!("P{i}"), form);
            moves.insert(page.id, Move { to: Some(id), k: 0.0, x: 0.0, y: ph, m: [m[0] * k, m[1] * k, m[2] * k, m[3] * k, m[4] * k + x, m[5] * k + y] });
        }
        let content = stream(doc, drawn);
        let mut resources = Dictionary::new();
        resources.set("XObject", forms);
        let sheet = doc.get_dictionary_mut(id)?;
        sheet.set("Contents", content);
        sheet.set("Resources", resources);
        for page in group {
            doc.objects.remove(&page.id);
        }
        sheets.push(Page { id, ..group[0] });
    }
    Ok(sheets)
}

/// Turns a page into a picture made of its own text and shapes. Filled fields and notes are drawn into it.
fn as_form(doc: &mut Document, id: ObjectId, (x, y, w, h): Area) -> Res<ObjectId> {
    let mut content = b"q\n".to_vec();
    content.extend(doc.get_page_content(id));
    content.extend(b"\nQ\n");
    let mut resources = own_dictionary(doc, id, b"Resources");
    let mut drawings = resources.get_deref(b"XObject", doc).ok().and_then(|o| o.as_dict().ok().cloned()).unwrap_or_default();
    for (i, note) in annotations(doc, id).into_iter().enumerate() {
        if let Some((look, m)) = appearance(doc, note) {
            let name = format!("MorphiteNote{i}");
            content.extend(format!("q {:.6} 0 0 {:.6} {:.4} {:.4} cm /{name} Do Q\n", m[0], m[1], m[2], m[3]).into_bytes());
            drawings.set(name, look);
        }
    }
    resources.set("XObject", drawings);
    let mut form = Dictionary::new();
    form.set("Type", "XObject");
    form.set("Subtype", "Form");
    form.set("BBox", vec![x.into(), y.into(), (x + w).into(), (y + h).into()]);
    form.set("Resources", resources);
    if let Ok(group) = doc.get_dictionary(id)?.get(b"Group") {
        form.set("Group", group.clone());
    }
    Ok(doc.add_object(Stream::new(form, content)))
}

/// The drawing of a visible annotation, with the scale and the place that put it on the page.
fn appearance(doc: &Document, note: ObjectId) -> Option<(ObjectId, [f64; 4])> {
    let note = doc.get_dictionary(note).ok()?;
    let flags = note.get_deref(b"F", doc).and_then(Object::as_i64).unwrap_or(0);
    // Hidden, or shown on the screen only when it opens.
    if flags & 0b100010 != 0 || note.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Popup") {
        return None;
    }
    let mut look = note.get_deref(b"AP", doc).ok()?.as_dict().ok()?.get(b"N").ok()?;
    if let Ok((_, Object::Dictionary(states))) = doc.dereference(look) {
        look = states.get(note.get(b"AS").ok()?.as_name().ok()?).ok()?;
    }
    let id = look.as_reference().ok()?;
    let form = &doc.get_object(id).ok()?.as_stream().ok()?.dict;
    let (bx, by, bw, bh) = area(doc, form, b"BBox")?;
    let (rx, ry, rw, rh) = area(doc, note, b"Rect")?;
    let m = form.get(b"Matrix").ok().and_then(|m| numbers(doc, m)).filter(|m| m.len() == 6).unwrap_or(vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let corners = [(bx, by), (bx + bw, by), (bx, by + bh), (bx + bw, by + bh)].map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
    let low = corners.iter().fold((f64::MAX, f64::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let high = corners.iter().fold((f64::MIN, f64::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    let (w, h) = (high.0 - low.0, high.1 - low.1);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (sx, sy) = (rw / w, rh / h);
    Some((id, [sx, sy, rx - low.0 * sx, ry - low.1 * sy]))
}

/// A copy of a dictionary of a page, so that a change stays on this page.
fn own_dictionary(doc: &Document, id: ObjectId, key: &[u8]) -> Dictionary {
    doc.get_dictionary(id).ok().and_then(|p| p.get_deref(key, doc).ok()?.as_dict().ok().cloned()).unwrap_or_default()
}

// Text on the pages.

fn font(doc: &mut Document) -> ObjectId {
    let mut font = Dictionary::new();
    font.set("Type", "Font");
    font.set("Subtype", "Type1");
    font.set("BaseFont", "Helvetica");
    font.set("Encoding", "WinAnsiEncoding");
    doc.add_object(font)
}

/// Writes the number of a page near one of its edges.
/// Writes the number of a page. It turns with the page, so its place is the one before `turn`.
fn number(doc: &mut Document, id: ObjectId, turn: i32, n: usize, layout: &Layout, paper: u32, font: ObjectId) -> Res<()> {
    let (box_, turns, _) = shape(doc, id);
    let turns = (turns - turn as i64).rem_euclid(4);
    let (x, y, w, h) = box_;
    let (vw, vh) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    let text = n.to_string();
    let Spot { x: at, up, size } = layout.number_spot((vw, vh), text.len());
    // From the upright page back to the page as it is stored.
    let m = match turns {
        1 => [0.0, 1.0, -1.0, 0.0, x + w, y],
        2 => [-1.0, 0.0, 0.0, -1.0, x + w, y + h],
        3 => [0.0, -1.0, 1.0, 0.0, x, y + h],
        _ => [1.0, 0.0, 0.0, 1.0, x, y],
    };
    // The edge has the color of the paper and keeps the number readable on a picture.
    let edge = size / 5.0;
    let (paper, ink) = (tint(paper), tint(if dark(paper) { 0xEEEEEE } else { 0x333333 }));
    let after = format!(
        "\nQ q {} {} {} {} {:.4} {:.4} cm 1 J 1 j {paper} RG {ink} rg {edge:.3} w BT /MorphiteNumber {size:.3} Tf 1 0 0 1 {at:.3} {up:.3} Tm 1 Tr ({text}) Tj 1 0 0 1 {at:.3} {up:.3} Tm 0 Tr ({text}) Tj ET Q\n",
        m[0], m[1], m[2], m[3], m[4], m[5]
    );
    wrap(doc, id, "q\n".into(), after)?;
    add_resource(doc, id, b"Font", "MorphiteNumber", font)
}

// Links and bookmarks.

/// The destinations that a document knows by name.
fn named(doc: &Document) -> HashMap<Vec<u8>, Vec<Object>> {
    let mut all = HashMap::new();
    let Ok(catalog) = doc.catalog() else { return all };
    let target = |o: &Object| -> Option<Vec<Object>> {
        match doc.dereference(o).ok()?.1 {
            Object::Array(a) => Some(a.clone()),
            Object::Dictionary(d) => d.get_deref(b"D", doc).ok()?.as_array().ok().cloned(),
            _ => None,
        }
    };
    if let Ok(old) = catalog.get_deref(b"Dests", doc).and_then(Object::as_dict) {
        all.extend(old.iter().filter_map(|(k, v)| Some((k.clone(), target(v)?))));
    }
    let mut open: Vec<&Object> = catalog.get_deref(b"Names", doc).and_then(Object::as_dict).and_then(|n| n.get(b"Dests")).into_iter().collect();
    let mut seen = HashSet::new();
    while let Some(node) = open.pop() {
        if node.as_reference().is_ok_and(|id| !seen.insert(id)) {
            continue;
        }
        let Ok(node) = doc.dereference(node).and_then(|n| n.1.as_dict()) else { continue };
        if let Ok(kids) = node.get_deref(b"Kids", doc).and_then(Object::as_array) {
            open.extend(kids);
        }
        if let Ok(list) = node.get_deref(b"Names", doc).and_then(Object::as_array) {
            for pair in list.chunks_exact(2) {
                if let (Ok((_, Object::String(name, _))), Some(to)) = (doc.dereference(&pair[0]), target(&pair[1])) {
                    all.insert(name.clone(), to);
                }
            }
        }
    }
    all
}

/// The place that a link or a bookmark opens, if it is in this document.
fn destination(doc: &Document, node: &Dictionary, named: &HashMap<Vec<u8>, Vec<Object>>) -> Option<Vec<Object>> {
    let to = match node.get_deref(b"Dest", doc) {
        Ok(d) => d,
        Err(_) => {
            let action = node.get_deref(b"A", doc).ok()?.as_dict().ok()?;
            if action.get(b"S").ok()?.as_name().ok()? != b"GoTo" {
                return None;
            }
            action.get_deref(b"D", doc).ok()?
        }
    };
    match to {
        Object::Array(a) => Some(a.clone()),
        Object::Name(n) | Object::String(n, _) => named.get(n).cloned(),
        _ => None,
    }
}

/// Links by name would lose their target with the old catalog, so each link gets its place.
fn fix_links(doc: &mut Document, pages: &[ObjectId], named: &HashMap<Vec<u8>, Vec<Object>>) {
    for page in pages {
        for note in annotations(doc, *page) {
            let Ok(link) = doc.get_dictionary(note) else { continue };
            let Some(to) = destination(doc, link, named) else { continue };
            if let Ok(link) = doc.get_dictionary_mut(note) {
                link.remove(b"A");
                link.set("Dest", to);
            }
        }
    }
}

/// Moves a destination along with its page. Returns false if the page is not in the new file.
fn mend(dest: &mut [Object], alive: &HashSet<ObjectId>, moves: &HashMap<ObjectId, Move>) -> bool {
    let Some(Ok(page)) = dest.first().map(Object::as_reference) else { return false };
    let Some(m) = moves.get(&page) else { return alive.contains(&page) };
    if let Some(to) = m.to {
        dest[0] = to.into();
    }
    let kind = dest.get(1).and_then(|k| k.as_name().ok()).unwrap_or(b"").to_vec();
    let mut set = |i: usize, across: bool| {
        if let Some(v) = dest.get_mut(i)
            && let Ok(n) = v.as_float_f64()
        {
            *v = (n * m.k + if across { m.x } else { m.y }).into();
        }
    };
    match kind.as_slice() {
        b"XYZ" => {
            set(2, true);
            set(3, false);
        }
        b"FitH" | b"FitBH" => set(2, false),
        b"FitV" | b"FitBV" => set(2, true),
        b"FitR" => (2..6).for_each(|i| set(i, i % 2 == 0)),
        _ => {}
    }
    true
}

/// Points the links to the moved pages, and turns off the ones whose page was left out.
fn mend_links(doc: &mut Document, pages: &[Page], alive: &HashSet<ObjectId>, moves: &HashMap<ObjectId, Move>) {
    for page in pages {
        for note in annotations(doc, page.id) {
            let Ok(link) = doc.get_dictionary_mut(note) else { continue };
            let Ok(mut dest) = link.get(b"Dest").and_then(Object::as_array).cloned() else { continue };
            if mend(&mut dest, alive, moves) {
                link.set("Dest", dest);
            } else {
                link.remove(b"Dest");
            }
        }
    }
}

/// Reads the bookmarks of a document in their order.
fn outline(doc: &Document, named: &HashMap<Vec<u8>, Vec<Object>>, out: &mut Vec<Mark>) {
    let first = |d: &Dictionary| d.get(b"First").and_then(Object::as_reference).ok();
    let Some(start) = doc.catalog().ok().and_then(|c| first(c.get_deref(b"Outlines", doc).ok()?.as_dict().ok()?)) else { return };
    let mut open = vec![(start, 0)];
    let mut seen = HashSet::new();
    while let Some((id, level)) = open.pop() {
        let Some(node) = Some(id).filter(|id| seen.insert(*id)).and_then(|id| doc.get_dictionary(id).ok()) else { continue };
        if let Ok(next) = node.get(b"Next").and_then(Object::as_reference) {
            open.push((next, level));
        }
        let title = node.get_deref(b"Title", doc).ok().cloned();
        let dest = destination(doc, node, named);
        let mut below = level;
        if let (Some(title), Some(dest)) = (title, dest) {
            out.push(Mark { level, title, dest });
            below += 1;
        }
        if let Some(child) = first(node) {
            open.push((child, below));
        }
    }
}

/// Writes the bookmarks. The files are open or closed as the reader likes, and their own bookmarks start closed.
fn write_outline(doc: &mut Document, marks: Vec<Mark>) -> Option<ObjectId> {
    let root = doc.new_object_id();
    let ids: Vec<ObjectId> = marks.iter().map(|_| doc.new_object_id()).collect();
    // The children of the root, which is the last entry, and of every mark.
    let mut children: Vec<Vec<usize>> = vec![vec![]; marks.len() + 1];
    let mut parents = vec![marks.len(); marks.len()];
    let mut above: Vec<(usize, usize)> = vec![];
    for (i, mark) in marks.iter().enumerate() {
        while above.last().is_some_and(|a| a.0 >= mark.level) {
            above.pop();
        }
        parents[i] = above.last().map_or(marks.len(), |a| a.1);
        children[parents[i]].push(i);
        above.push((mark.level, i));
    }
    let id = |i: usize| ids.get(i).copied().unwrap_or(root);
    for (i, mark) in marks.into_iter().enumerate() {
        let mut d = Dictionary::new();
        d.set("Title", mark.title);
        d.set("Dest", mark.dest);
        d.set("Parent", id(parents[i]));
        let row = &children[parents[i]];
        let at = row.iter().position(|c| *c == i)?;
        if at > 0 {
            d.set("Prev", id(row[at - 1]));
        }
        if let Some(next) = row.get(at + 1) {
            d.set("Next", id(*next));
        }
        if let (Some(first), Some(last)) = (children[i].first(), children[i].last()) {
            d.set("First", id(*first));
            d.set("Last", id(*last));
            d.set("Count", -(children[i].len() as i64));
        }
        doc.objects.insert(id(i), Object::Dictionary(d));
    }
    let top = children.last()?;
    let mut d = Dictionary::new();
    d.set("Type", "Outlines");
    d.set("First", id(*top.first()?));
    d.set("Last", id(*top.last()?));
    d.set("Count", top.len() as i64);
    doc.objects.insert(root, Object::Dictionary(d));
    Some(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PDF whose pages are 100 to 200 points, plus their number in width. Page 1 links to the last one by name.
    fn sample(count: usize) -> Document {
        let mut doc = Document::with_version("1.5");
        let tree = doc.new_object_id();
        let ids: Vec<ObjectId> = (0..count)
            .map(|i| {
                let content = stream(&mut doc, format!("BT (secret {i}) Tj ET"));
                let mut page = new_page(100.0 + i as f64, 200.0);
                page.set("Parent", tree);
                page.set("Contents", content);
                if i == 0 {
                    // The first page takes its size from the tree.
                    page.remove(b"MediaBox");
                }
                doc.add_object(page)
            })
            .collect();
        let mut link = Dictionary::new();
        link.set("Subtype", "Link");
        link.set("Rect", vec![10.into(), 10.into(), 20.into(), 20.into()]);
        link.set("Dest", Object::string_literal("end"));
        doc.get_dictionary_mut(ids[0]).unwrap().set("Annots", vec![Object::Dictionary(link)]);
        let mut node = Dictionary::new();
        node.set("Type", "Pages");
        node.set("Count", count as i64);
        node.set("Kids", ids.iter().map(|i| Object::Reference(*i)).collect::<Vec<_>>());
        node.set("MediaBox", vec![0.into(), 0.into(), 100.into(), 200.into()]);
        doc.objects.insert(tree, Object::Dictionary(node));
        let end = vec![Object::Reference(ids[count - 1]), "XYZ".into(), 0.into(), 50.into(), Object::Null];
        let mark = Mark { level: 0, title: Object::string_literal("Last page"), dest: end.clone() };
        let marks = write_outline(&mut doc, vec![mark]).unwrap();
        let mut dests = Dictionary::new();
        dests.set("Names", vec![Object::string_literal("end"), end.into()]);
        let mut names = Dictionary::new();
        names.set("Dests", dests);
        let mut root = Dictionary::new();
        root.set("Type", "Catalog");
        root.set("Pages", tree);
        root.set("Names", names);
        root.set("Outlines", marks);
        let root = doc.add_object(root);
        doc.trailer.set("Root", root);
        doc
    }

    fn source(count: usize, part: &str) -> Source {
        Source { doc: sample(count), name: format!("file {count}"), part: part.into(), turn: 0, inks: vec![], papers: vec![], turns: vec![] }
    }

    fn plain() -> Layout {
        Layout { sheet: 1, ..Default::default() }
    }

    /// Joins, writes and reads again. Returns the document and the size of each page.
    fn made(sources: Vec<Source>, layout: &Layout) -> (Document, Vec<(i64, i64)>) {
        let Joined { mut doc, pages: count, .. } = join(sources, layout).unwrap();
        doc.compress();
        let mut bytes = vec![];
        doc.save_to(&mut bytes).unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        let sizes: Vec<_> = doc.get_pages().values().map(|id| shown(&doc, *id)).map(|(w, h)| (w.round() as i64, h.round() as i64)).collect();
        assert_eq!(sizes.len(), count);
        (doc, sizes)
    }

    fn link(doc: &Document, page: u32) -> Option<Vec<Object>> {
        let mut doc = doc.clone();
        let id = doc.get_pages()[&page];
        let note = *annotations(&mut doc, id).first()?;
        doc.get_dictionary(note).ok()?.get(b"Dest").ok()?.as_array().ok().cloned()
    }

    #[test]
    fn page_lists() {
        assert_eq!(pick("", 3).unwrap(), [0, 1, 2]);
        assert_eq!(pick("1-2, 5,4-", 5).unwrap(), [0, 1, 4, 3, 4]);
        assert_eq!(pick("-2,3-1", 5).unwrap(), [0, 1, 2, 1, 0]);
        for bad in ["0", "6", "2-9", "-", "x", ","] {
            assert!(pick(bad, 5).is_err(), "{bad}");
        }
    }

    #[test]
    fn pages_keep_their_order_and_size() {
        let (doc, sizes) = made(vec![source(2, ""), source(3, "")], &plain());
        assert_eq!(sizes, [(100, 200), (101, 200), (100, 200), (101, 200), (102, 200)]);
        // The named link and the bookmark of the second file still lead to its last page.
        let pages = doc.get_pages();
        assert_eq!(link(&doc, 3).unwrap()[0].as_reference().unwrap(), pages[&5]);
        let mut marks = vec![];
        outline(&doc, &HashMap::new(), &mut marks);
        let found: Vec<_> = marks.iter().map(|m| (m.level, m.dest[0].as_reference().unwrap())).collect();
        assert_eq!(found, [(0, pages[&2]), (0, pages[&5])]);
    }

    #[test]
    fn left_out_pages_are_gone() {
        let (doc, sizes) = made(vec![source(4, "2,1,1"), source(2, "2")], &plain());
        assert_eq!(sizes, [(101, 200), (100, 200), (100, 200), (101, 200)]);
        let all: String = doc.objects.values().filter_map(|o| o.as_stream().ok()).map(|s| String::from_utf8_lossy(&s.get_plain_content().unwrap()).into_owned()).collect();
        assert!(all.contains("secret 0") && !all.contains("secret 2") && !all.contains("secret 3"), "{all}");
        assert!(link(&doc, 2).is_none());
    }

    #[test]
    fn paper_margin_and_turn() {
        let layout = Layout { paper: 2, margin: 20.0, ..plain() };
        let (doc, sizes) = made(vec![source(1, ""), Source { turn: 1, ..source(1, "") }], &layout);
        assert_eq!(sizes, [(595, 842), (842, 595)]);
        // The height fills the page: (842 - 40) / 200.
        let y = link(&doc, 1).unwrap()[3].as_float_f64().unwrap();
        assert!((y - (50.0 * 4.0094 + 20.0)).abs() < 0.1, "{y}");
        let grown = made(vec![source(1, ""), source(2, "2")], &Layout { margin: 10.0, ..plain() }).1;
        assert_eq!(grown, [(120, 220), (121, 220)]);
        let alike = made(vec![source(1, ""), source(3, "3")], &Layout { paper: 1, ..plain() }).1;
        assert_eq!(alike, [(100, 200), (100, 196)]);
    }

    #[test]
    fn single_pages_turn() {
        let turned = |part| Source { turns: vec![(1, 1)], ..source(3, part) };
        assert_eq!(made(vec![turned("")], &plain()).1, [(100, 200), (200, 101), (102, 200)]);
        // The turn stays with its page, and it comes on top of the one of the file.
        assert_eq!(made(vec![Source { turn: 1, ..turned("3,2") }], &plain()).1, [(200, 102), (101, 200)]);
        let put = join(vec![turned("2")], &plain()).unwrap().puts[0][0].clone();
        assert_eq!((put.size, put.page), ((101.0, 200.0), 1));
        // The paper and the margin turn with the page, also if the orientation is fixed.
        let a4 = Layout { paper: 2, turn: 1, margin: 20.0, ..plain() };
        assert_eq!(made(vec![turned("")], &a4).1, [(595, 842), (842, 595), (595, 842)]);
        let at = |layout: &Layout, turns| ink::moved(join(vec![Source { turns, ..source(3, "2") }], layout).unwrap().puts[0][0].m, (10.0, 20.0));
        let (flat, side) = (at(&a4, vec![]), at(&a4, vec![(1, 1)]));
        assert!((side.0 - (841.89 - flat.1)).abs() < 0.1 && (side.1 - flat.0).abs() < 0.1, "{flat:?} {side:?}");
        // The number keeps its place on the paper.
        let numbered = |turns| {
            let doc = made(vec![Source { turns, ..source(1, "") }], &Layout { numbers: 3, ..plain() }).0;
            String::from_utf8(doc.get_page_content(doc.get_pages()[&1])).unwrap()
        };
        assert_eq!(numbered(vec![(0, 1)]), numbered(vec![]));
    }

    #[test]
    fn a_sheet_turns_as_a_whole() {
        let sheet = |turns| join(vec![Source { turns, ..source(2, "") }], &Layout { sheet: 2, ..plain() }).unwrap();
        let (flat, side) = (sheet(vec![]), sheet(vec![(0, 1), (1, 1)]));
        assert_eq!(side.sizes[0], (flat.sizes[0].1, flat.sizes[0].0));
        for (a, b) in flat.cells[0].iter().zip(&side.cells[0]) {
            let want = [1.0 - a[1] - a[3], a[0], a[3], a[2]];
            assert!(want.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4), "{want:?} {b:?}");
        }
        // The cell of the first page still holds what is drawn on it.
        let (at, [x, y, w, h]) = (ink::moved(side.puts[0][0].m, (50.0, 100.0)), side.cells[0][0]);
        let (sw, sh) = side.sizes[0];
        assert!((at.0 / sw - x - w / 2.0).abs() < 0.01 && (at.1 / sh - y - h / 2.0).abs() < 0.01, "{at:?}");
    }

    #[test]
    fn the_paper_has_a_color() {
        let blue = |layout| Layout { color: Some(0x0000FF), ..layout };
        let first = |doc: &Document| String::from_utf8(doc.get_page_content(doc.get_pages()[&1])).unwrap();
        for (layout, wide) in [(plain(), 100.0), (Layout { paper: 7, ..plain() }, 792.0), (Layout { paper: 2, sheet: 2, ..plain() }, 841.89)] {
            let (doc, _) = made(vec![source(2, "")], &blue(layout));
            let text = first(&doc);
            assert!(text.starts_with(&format!("q 0.0000 0.0000 1.0000 rg 0.0000 0.0000 {wide:.4}")), "{text}");
        }
        // A dark page has a light number.
        let (doc, _) = made(vec![source(1, "")], &blue(Layout { numbers: 1, ..plain() }));
        assert!(first(&doc).contains("0.9333 0.9333 0.9333 rg"));
        assert!(!first(&made(vec![source(1, "")], &plain()).0).contains(" rg "));
    }

    #[test]
    fn orientation_works_with_every_page_size() {
        let landscape = Layout { turn: 2, ..plain() };
        let (doc, sizes) = made(vec![source(1, "")], &landscape);
        assert_eq!(sizes, [(200, 100)]);
        // The page gets half as large and stands in the middle: 50 * 0.5.
        let y = link(&doc, 1).unwrap()[3].as_float_f64().unwrap();
        assert!((y - 25.0).abs() < 0.1, "{y}");
        assert_eq!(made(vec![source(1, "")], &Layout { turn: 1, ..plain() }).1, [(100, 200)]);
        assert_eq!(made(vec![source(1, ""), source(3, "3")], &Layout { paper: 1, ..landscape }).1, [(100, 50), (100, 51)]);
        assert_eq!(made(vec![source(4, "")], &Layout { sheet: 4, ..landscape }).1, [(200, 100)]);
        assert_eq!(made(vec![source(1, "")], &Layout { paper: 2, ..landscape }).1, [(842, 595)]);
    }

    #[test]
    fn one_page_alone() {
        let picture = |file, turn| Source { doc: picture_page((300.0, 200.0), file), name: "p".into(), part: String::new(), turn, inks: vec![], papers: vec![], turns: vec![] };
        let sources = || vec![source(3, ""), picture(1, 0), picture(2, 1)];
        let all = join(sources(), &plain()).unwrap();
        assert_eq!((all.pages, &all.starts[..]), (5, &[0, 3, 4][..]));
        let mut asked = vec![];
        let page = alone(&all.doc, 4, |file| {
            asked.push(file);
            Ok((b"jpeg".to_vec(), 30, 20))
        });
        let mut page = page.unwrap();
        assert_eq!(asked, [2]);
        let mut bytes = vec![];
        page.save_to(&mut bytes).unwrap();
        let page = Document::load_mem(&bytes).unwrap();
        assert_eq!(shown(&page, page.get_pages()[&1]), (200.0, 300.0));
        assert!(page.objects.len() < 9, "{}", page.objects.len());
        // Files that share a sheet start on the same one.
        assert_eq!(join(sources(), &Layout { sheet: 4, ..plain() }).unwrap().starts, [0, 0, 1]);
        let text = alone(&all.doc, 1, |_| panic!()).unwrap();
        assert_eq!(text.get_pages().len(), 1);
    }

    #[test]
    fn sheets_and_numbers() {
        let pair = made(vec![source(3, ""), source(2, "")], &Layout { sheet: 2, ..plain() });
        assert_eq!(pair.1.len(), 3);
        assert_eq!(pair.1[0], (210, 200));
        assert_eq!(made(vec![source(3, ""), source(2, "")], &Layout { sheet: 4, paper: 2, ..plain() }).1, [(595, 842); 2]);
        let (doc, _) = made(vec![source(3, ""), source(2, "")], &Layout { numbers: 2, ..plain() });
        let last = String::from_utf8(doc.get_page_content(doc.get_pages()[&5])).unwrap();
        assert!(last.contains("(5) Tj") && last.contains("secret 1"), "{last}");
    }

    #[test]
    fn drawings_follow_their_page() {
        let ink = |kind| Ink { page: 1, kind, color: 0xFF0000, alpha: if kind == ink::Kind::Pen { 1.0 } else { 0.4 }, size: 2.0, round: 1.0, unit: 1.0, points: vec![(10.0, 20.0), (30.0, 40.0)], ..Default::default() };
        let sources = |turn| vec![source(1, ""), Source { turn, inks: vec![ink(ink::Kind::Pen), ink(ink::Kind::Marker)], ..source(3, "2-3") }];
        // Page 2 of the file is 101 by 200 points and page 2 of the new file.
        let at = |all: &Joined, page: usize, i: usize| ink::moved(all.puts[page][i].m, (10.0, 20.0));
        let near = |a: (f32, f32), b: (f32, f32)| assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, "{a:?} {b:?}");
        let flat = join(sources(0), &plain()).unwrap();
        assert_eq!((flat.puts.len(), flat.puts[1][0].file, flat.puts[1][0].page, flat.puts[1][0].size), (3, 1, 1, (101.0, 200.0)));
        near(at(&flat, 1, 0), (10.0, 20.0));
        near(at(&join(sources(0), &Layout { margin: 15.0, ..plain() }).unwrap(), 1, 0), (25.0, 35.0));
        // Turned to the right, the upper left corner is at the upper right.
        near(at(&join(sources(1), &plain()).unwrap(), 1, 0), (180.0, 10.0));
        near(at(&join(sources(1), &Layout { margin: 15.0, ..plain() }).unwrap(), 1, 0), (195.0, 25.0));
        let pair = join(sources(0), &Layout { sheet: 2, ..plain() }).unwrap();
        assert_eq!((pair.puts[0].len(), pair.puts[0][1].file), (2, 1));
        let cell = pair.cells[1][0];
        let k = ink::scale_of(pair.puts[0][1].m) as f32;
        near(at(&pair, 0, 1), (cell[0] * pair.sizes[0].0 + 10.0 * k, cell[1] * pair.sizes[0].1 + 20.0 * k));
        // Only the page with the drawings has them.
        let (doc, _) = made(sources(0), &plain());
        let text = |page| String::from_utf8(doc.get_page_content(doc.get_pages()[&page])).unwrap();
        assert!(text(2).contains("1.0000 0.0000 0.0000 RG") && text(2).contains("/MorphiteInk40 gs") && !text(3).contains("RG"), "{}", text(2));
    }

    #[test]
    fn sheets_hold_any_even_number() {
        assert_eq!([0, 1, 2, 3, 5, 6].map(full_sheet), [1, 1, 2, 4, 6, 6]);
        // Six upright pages fill a sheet on its side, in three columns.
        assert_eq!(grid(6, (842.0, 595.0), 0.0, (595.0, 842.0)).0, 3);
        let six = Layout { sheet: 6, paper: 2, ..plain() };
        let all = join(vec![source(3, ""), source(2, "")], &six).unwrap();
        assert_eq!((all.pages, all.content, all.sizes[0].0 as i32), (1, 5, 595));
        assert_eq!((all.cells[0].len(), all.cells[1].len()), (3, 2));
        assert!(all.cells.iter().flatten().all(|c| c[0] >= 0.0 && c[1] >= 0.0 && c[0] + c[2] <= 1.0 && c[1] + c[3] <= 1.0));
        assert!(all.cells[0][0][1] < all.cells[1][1][1]);
        // Two pages never get a sheet with sixteen places.
        let few = |sheet| join(vec![source(2, "")], &Layout { sheet, ..plain() }).unwrap().sizes;
        assert_eq!(few(16), few(2));
        assert_eq!(join(vec![source(1, "")], &Layout { sheet: 8, ..plain() }).unwrap().sizes, [(100.0, 200.0)]);
    }

    #[test]
    fn numbers_stand_where_the_user_wants() {
        let spot = |numbers| Layout { numbers, ..plain() }.number_spot((600.0, 800.0), 1);
        assert!(spot(1).x < spot(2).x && spot(2).x < spot(3).x && spot(4).x == spot(1).x);
        assert!(spot(3).up < 50.0 && spot(6).up > 750.0 && spot(6).up + 10.0 < 800.0);
        assert!(spot(7).x < 50.0 && spot(8).x > 550.0 && spot(8).x + 6.0 < 600.0);
        assert!((spot(7).up - 396.0).abs() < 1.0 && spot(8).up == spot(7).up);
        // With a margin, the number stays outside the page.
        let wide = Layout { numbers: 7, margin: 60.0, ..plain() }.number_spot((600.0, 800.0), 3);
        assert!(wide.x > 0.0 && wide.x + 3.0 * wide.size * 0.556 < 60.0, "{}", wide.x);
    }
}
