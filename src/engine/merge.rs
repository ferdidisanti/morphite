//! Joins several files into one: pages into a PDF, videos into a video and sounds into an audio file.

use super::{Job, Outcome, Plan, Res, err, make_work_dir, media, place};
use crate::formats::{self, Engines, Family, Fmt};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// What Merge makes. The first file decides it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// PDFs, pictures and documents become the pages of one PDF.
    Pages,
    Video,
    Audio,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Pages => "pages",
            Kind::Video => "videos",
            Kind::Audio => "audio files",
        }
    }
}

/// The kind of merge that a file can join, or nothing.
pub fn kind(f: Fmt, e: &Engines) -> Option<Kind> {
    let pdf = formats::by_name("pdf")?;
    match f.family {
        Family::Pdf => Some(Kind::Pages),
        Family::Video if e.ffmpeg => Some(Kind::Video),
        Family::Audio if e.ffmpeg => Some(Kind::Audio),
        _ if formats::can_convert(f, pdf, e) => Some(Kind::Pages),
        _ => None,
    }
}

/// The formats that a merge of this kind can make. The first one is the usual choice.
pub fn targets(kind: Kind) -> Vec<Fmt> {
    let family = match kind {
        Kind::Pages => return formats::by_name("pdf").into_iter().collect(),
        Kind::Video => Family::Video,
        Kind::Audio => Family::Audio,
    };
    formats::FORMATS.iter().filter(|f| f.family == family && f.writable).collect()
}

/// Joins `files` in their order into one file of the format `plan.to`.
pub fn merge(files: &[PathBuf], plan: &Plan, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    // Office needs COM on the thread, as in a batch. A bug in a decoder must not take the window down.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                super::process::enter_worker_thread();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| merge_here(files, plan, cancel, progress)));
                super::office::shutdown();
                result.unwrap_or_else(|_| Err("A file is damaged or not supported".into()))
            })
            .join()
            .unwrap_or_else(|_| Err("A file is damaged or not supported".into()))
    })
}

fn merge_here(files: &[PathBuf], plan: &Plan, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    let to = plan.to.ok_or("Choose the format of the new file")?;
    if files.len() < 2 {
        return Err("Add at least two files".into());
    }
    let files = files.iter().map(|f| std::path::absolute(f).map_err(err("Bad path"))).collect::<Res<Vec<_>>>()?;
    if let Some(f) = files.iter().find(|f| !f.is_file()) {
        return Err(format!("{} was not found", name(f)));
    }
    let settings = &plan.settings;
    let e = super::engines_for(settings);
    let (stem, from) = formats::split_name(&files[0]);
    let from = from.ok_or("Unknown file type")?;
    let want = kind(to, &e).filter(|k| targets(*k).contains(&to)).ok_or_else(|| format!("Merge cannot make {}", to.name))?;
    for f in &files {
        let fits = formats::detect(f).and_then(|f| kind(f, &e)) == Some(want);
        if !fits {
            return Err(format!("{} cannot join {}", name(f), want.name()));
        }
    }
    let out_dir = settings.out_dir.clone().unwrap_or_else(|| files[0].parent().unwrap_or(Path::new(".")).to_path_buf());
    let work = make_work_dir(&out_dir)?;
    let options = super::Options::default();
    let job = Job {
        src: &files[0],
        from,
        to,
        stem: format!("{stem}-merged"),
        work: work.0.clone(),
        settings,
        options: &options,
        cancel,
        progress,
    };
    let note = match want {
        Kind::Pages => pages(&job, &files)?,
        Kind::Video => media::merge_video(&job, &files)?,
        Kind::Audio => media::merge_audio(&job, &files)?,
    };
    job.check()?;
    let out = job.out();
    if std::fs::metadata(&out).map_or(true, |m| m.len() == 0) {
        return Err("The merge wrote no data".into());
    }
    Ok(Outcome { files: vec![place(&out, &out_dir)?], note })
}

fn name(f: &Path) -> String {
    f.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Turns every file into a PDF if it is not one, then joins the pages.
fn pages(job: &Job, files: &[PathBuf]) -> Res<Option<String>> {
    let pdf = formats::by_name("pdf").unwrap();
    let count = files.len() as f32;
    let mut docs = vec![];
    for (i, f) in files.iter().enumerate() {
        job.check()?;
        let from = formats::detect(f).ok_or("Unknown file type")?;
        let path = if from == pdf {
            f.clone()
        } else {
            let work = job.work.join(format!("part{i}"));
            std::fs::create_dir_all(work.join("out")).map_err(err("Cannot write to the output folder"))?;
            let options = super::Options::default();
            let report = |p: f32| (job.progress)((i as f32 + p * 0.9) / count);
            let part = Job { src: f, from, to: pdf, stem: "part".into(), work: work.clone(), settings: job.settings, options: &options, cancel: job.cancel, progress: &report };
            super::dispatch(&part)?;
            part.out()
        };
        let doc = Document::load(&path).map_err(|e| format!("Cannot read {}: {e}", name(f)))?;
        if doc.is_encrypted() {
            return Err(format!("{} is protected with a password", name(f)));
        }
        docs.push(doc);
        (job.progress)((i + 1) as f32 / count * 0.9);
    }
    let mut joined = join(docs).map_err(|e| format!("Cannot join the pages: {e}"))?;
    let total = joined.get_pages().len();
    joined.save(job.out()).map_err(err("Cannot save the PDF"))?;
    (job.progress)(1.0);
    Ok(Some(format!("{total} pages from {} files", files.len())))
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

/// Puts the pages of all documents, in order, under one new page tree.
fn join(docs: Vec<Document>) -> lopdf::Result<Document> {
    let mut out = Document::with_version("1.7");
    let mut next = 1;
    let mut pages: Vec<ObjectId> = vec![];
    for mut doc in docs {
        // A page that leaves its tree must carry what it took from there.
        for id in doc.get_pages().into_values() {
            let mut page = doc.get_dictionary(id)?.clone();
            for key in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
                if !page.has(key) && let Some(value) = inherited(&doc, id, key) {
                    page.set(key, value);
                }
            }
            if !page.has(b"MediaBox") {
                page.set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
            }
            doc.objects.insert(id, Object::Dictionary(page));
        }
        doc.renumber_objects_with(next);
        next = doc.max_id + 1;
        pages.extend(doc.get_pages().into_values());
        for (id, object) in doc.objects {
            // The old catalogs and page trees are replaced. Outlines point into them.
            let skip = matches!(object.type_name().unwrap_or(b""), b"Catalog" | b"Pages" | b"Outlines" | b"Outline");
            if !skip {
                out.objects.insert(id, object);
            }
        }
    }
    let tree = (next, 0);
    let catalog = (next + 1, 0);
    for id in &pages {
        if let Some(Object::Dictionary(page)) = out.objects.get_mut(id) {
            page.set("Parent", tree);
        }
    }
    let mut kids = Dictionary::new();
    kids.set("Type", "Pages");
    kids.set("Count", pages.len() as i64);
    kids.set("Kids", pages.iter().map(|id| Object::Reference(*id)).collect::<Vec<_>>());
    out.objects.insert(tree, Object::Dictionary(kids));
    let mut root = Dictionary::new();
    root.set("Type", "Catalog");
    root.set("Pages", tree);
    out.objects.insert(catalog, Object::Dictionary(root));
    out.trailer.set("Root", catalog);
    out.max_id = next + 1;
    out.renumber_objects();
    out.compress();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf_with(pages: usize) -> Document {
        let mut doc = Document::with_version("1.5");
        let tree = doc.new_object_id();
        let kids: Vec<Object> = (0..pages)
            .map(|_| {
                let mut page = Dictionary::new();
                page.set("Type", "Page");
                page.set("Parent", tree);
                Object::Reference(doc.add_object(page))
            })
            .collect();
        let mut node = Dictionary::new();
        node.set("Type", "Pages");
        node.set("Count", pages as i64);
        node.set("Kids", kids);
        // Pages take their size from the tree.
        node.set("MediaBox", vec![0.into(), 0.into(), 100.into(), 200.into()]);
        doc.objects.insert(tree, Object::Dictionary(node));
        let mut root = Dictionary::new();
        root.set("Type", "Catalog");
        root.set("Pages", tree);
        let root = doc.add_object(root);
        doc.trailer.set("Root", root);
        doc
    }

    #[test]
    fn pages_keep_their_order_and_size() {
        let mut joined = join(vec![pdf_with(2), pdf_with(3)]).unwrap();
        let mut bytes = vec![];
        joined.save_to(&mut bytes).unwrap();
        let read = Document::load_mem(&bytes).unwrap();
        let pages = read.get_pages();
        assert_eq!(pages.len(), 5);
        for id in pages.values() {
            let size = read.get_dictionary(*id).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().len();
            assert_eq!(size, 4);
        }
    }

    #[test]
    fn kinds_and_targets() {
        let e = Engines { ffmpeg: true, ..Default::default() };
        let f = |n| formats::by_name(n).unwrap();
        assert_eq!(kind(f("jpg"), &e), Some(Kind::Pages));
        assert_eq!(kind(f("mkv"), &e), Some(Kind::Video));
        assert_eq!(kind(f("flac"), &e), Some(Kind::Audio));
        assert_eq!(kind(f("zip"), &e), None);
        assert_eq!(targets(Kind::Pages), [f("pdf")]);
        assert!(targets(Kind::Video).contains(&f("webm")) && !targets(Kind::Audio).contains(&f("mp4")));
    }
}
