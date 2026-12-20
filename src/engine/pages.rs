//! Merges and splits PDF files. Pages are copied as they are, so nothing loses quality.

use super::{Job, Res, err, image, pdf};
use crate::engine::options::Cut;
use crate::formats::{Family, detect};
use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn load(path: &Path) -> Res<Document> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let doc = Document::load(path).map_err(|e| match e {
        lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_) => format!("{name} needs a password"),
        e => format!("Cannot read {name}: {e}"),
    })?;
    if doc.is_encrypted() && doc.encryption_state.is_none() {
        return Err(format!("{name} needs a password"));
    }
    if doc.get_pages().is_empty() {
        return Err(format!("{name} has no pages"));
    }
    Ok(doc)
}

/// A new PDF that collects pages from others.
struct Book {
    doc: Document,
    tree: ObjectId,
    kids: Vec<Object>,
}

impl Book {
    fn new() -> Book {
        let mut doc = Document::with_version("1.7");
        let tree = doc.new_object_id();
        Book { doc, tree, kids: vec![] }
    }

    /// Copies pages with everything they use. `pages` are object numbers in `from`.
    fn add(&mut self, from: &Document, pages: &[ObjectId]) -> Res<()> {
        let mut ids: HashMap<ObjectId, ObjectId> = HashMap::new();
        for page in pages {
            let new = self.doc.new_object_id();
            ids.insert(*page, new);
            self.kids.push(Object::Reference(new));
        }
        // A link can point to a page that is not copied. It must not bring that page along.
        let others: std::collections::HashSet<ObjectId> =
            from.get_pages().into_values().filter(|p| !ids.contains_key(p)).collect();
        let mut open: Vec<ObjectId> = pages.to_vec();
        while let Some(id) = open.pop() {
            let mut object = from.objects.get(&id).cloned().unwrap_or(Object::Null);
            if let (true, Object::Dictionary(page)) = (pages.contains(&id), &mut object) {
                inherit(from, page);
                page.set("Parent", Object::Null);
            }
            self.renumber(&mut object, &mut ids, &others, &mut open);
            if let (true, Object::Dictionary(page)) = (pages.contains(&id), &mut object) {
                page.set("Parent", Object::Reference(self.tree));
            }
            self.doc.objects.insert(ids[&id], object);
        }
        Ok(())
    }

    fn renumber(
        &mut self,
        object: &mut Object,
        ids: &mut HashMap<ObjectId, ObjectId>,
        others: &std::collections::HashSet<ObjectId>,
        open: &mut Vec<ObjectId>,
    ) {
        match object {
            Object::Reference(id) if others.contains(id) => *object = Object::Null,
            Object::Reference(id) => {
                let old = *id;
                *id = *ids.entry(old).or_insert_with(|| {
                    open.push(old);
                    self.doc.new_object_id()
                });
            }
            Object::Array(list) => list.iter_mut().for_each(|o| self.renumber(o, ids, others, open)),
            Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| self.renumber(o, ids, others, open)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| self.renumber(o, ids, others, open)),
            _ => {}
        }
    }

    fn save(mut self, out: &Path) -> Res<()> {
        let count = self.kids.len() as i64;
        let tree = dictionary! { "Type" => "Pages", "Kids" => self.kids, "Count" => count };
        self.doc.objects.insert(self.tree, Object::Dictionary(tree));
        let root = self.doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => Object::Reference(self.tree) });
        self.doc.trailer.set("Root", Object::Reference(root));
        self.doc.save(out).map(|_| ()).map_err(err("Cannot write the PDF"))
    }
}

/// A page can take these values from the groups above it. The new file has no such groups.
fn inherit(doc: &Document, page: &mut Dictionary) {
    for key in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
        let mut at = page.get(b"Parent").and_then(Object::as_reference).ok();
        // Damaged files can have groups that contain themselves.
        for _ in 0..50 {
            if page.has(key) {
                break;
            }
            let Some(group) = at.and_then(|id| doc.get_dictionary(id).ok()) else { break };
            if let Ok(value) = group.get(key) {
                page.set(key, value.clone());
            }
            at = group.get(b"Parent").and_then(Object::as_reference).ok();
        }
    }
}

/// Puts all files into one PDF, in their order. Images become pages first.
pub fn merge(job: &Job, files: &[PathBuf]) -> Res<Option<String>> {
    let mut book = Book::new();
    let mut total = 0;
    for (i, file) in files.iter().enumerate() {
        job.check()?;
        let path = if detect(file).is_some_and(|f| f.family == Family::Image) {
            let page = job.temp(&format!("page-{i}.pdf"));
            image::to_pdf(job, file, &page)?;
            page
        } else {
            file.clone()
        };
        let doc = load(&path)?;
        let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
        total += pages.len();
        book.add(&doc, &pages)?;
        (job.progress)((i + 1) as f32 / (files.len() + 1) as f32);
    }
    book.save(&job.out())?;
    Ok(Some(format!("{} files, {total} pages", files.len())))
}

/// The chosen pages of a PDF with `total` pages, counted from 0.
pub fn chosen(range: Option<(f64, f64)>, total: usize) -> std::ops::Range<usize> {
    let (first, last) = range.unwrap_or((1.0, total as f64));
    let first = (first.round().max(1.0) as usize).min(total.max(1));
    first - 1..(last.round().max(1.0) as usize).clamp(first, total.max(first))
}

pub fn split(job: &Job) -> Res<Option<String>> {
    let doc = load(job.src)?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    if job.options.cut == Cut::Range {
        let range = chosen(job.options.range, pages.len());
        let name = if range.len() == 1 { format!("page-{}", range.start + 1) } else { format!("pages-{}-{}", range.start + 1, range.end) };
        let mut book = Book::new();
        let count = range.len();
        book.add(&doc, &pages[range])?;
        book.save(&job.out_part(&name))?;
        return Ok(Some(format!("{count} of {} pages", pages.len())));
    }
    for (i, page) in pages.iter().enumerate() {
        job.check()?;
        let mut book = Book::new();
        book.add(&doc, &[*page])?;
        book.save(&job.out_part(&image::number(i + 1, pages.len())))?;
        (job.progress)((i + 1) as f32 / pages.len() as f32);
    }
    Ok(Some(format!("{} pages, one file each", pages.len())))
}

/// The number of pages, the size of the first one, and the title and author.
pub fn facts(path: &Path) -> Option<(u32, (f32, f32), Vec<String>)> {
    let (pages, size) = pdf::size(path)?;
    let mut meta = vec![];
    if let Ok(m) = Document::load_metadata(path) {
        for (name, value) in [("Title", m.title), ("Author", m.author)] {
            meta.extend(value.filter(|v| !v.trim().is_empty()).map(|v| format!("{name}: {}", v.trim())));
        }
    }
    Some((pages, size, meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two pages that take their size and fonts from the group above them, and link to each other.
    fn sample() -> Document {
        let mut doc = Document::with_version("1.5");
        let tree = doc.new_object_id();
        let font = doc.add_object(dictionary! { "Type" => "Font", "BaseFont" => "Courier" });
        let (a, b) = (doc.new_object_id(), doc.new_object_id());
        for (page, other) in [(a, b), (b, a)] {
            let link = dictionary! { "Dest" => vec![Object::Reference(other)], "P" => Object::Reference(page) };
            let annots = vec![Object::Dictionary(link)];
            doc.objects.insert(page, dictionary! { "Type" => "Page", "Parent" => tree, "Annots" => annots }.into());
        }
        let group = dictionary! {
            "Type" => "Pages", "Count" => 2, "Kids" => vec![Object::Reference(a), Object::Reference(b)],
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } }
        };
        doc.objects.insert(tree, group.into());
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        doc.trailer.set("Root", root);
        doc
    }

    #[test]
    fn copied_pages_keep_what_they_inherit_and_nothing_else() {
        let doc = sample();
        let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
        let file = std::env::temp_dir().join(format!("morphite-test-{}.pdf", std::process::id()));
        let mut book = Book::new();
        book.add(&doc, &pages[1..]).unwrap();
        book.add(&doc, &pages).unwrap();
        book.save(&file).unwrap();
        let made = load(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        let list = made.get_pages();
        assert_eq!(list.len(), 3);
        let first = made.get_dictionary(list[&1]).unwrap();
        assert!(first.has(b"MediaBox") && first.has(b"Resources"));
        // Catalog, page tree, three pages, one font for each copy, and the table of objects.
        let kept: Vec<_> = made.objects.values().filter(|o| !matches!(o, Object::Null)).collect();
        assert_eq!(kept.len(), 8, "{kept:?}");
    }

    #[test]
    fn page_ranges_stay_inside_the_file() {
        assert_eq!(chosen(None, 5), 0..5);
        assert_eq!(chosen(Some((2.0, 3.0)), 5), 1..3);
        assert_eq!(chosen(Some((4.0, 99.0)), 5), 3..5);
        assert_eq!(chosen(Some((9.0, 2.0)), 5), 4..5);
    }
}
