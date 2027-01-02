//! PDF Maker: joins PDFs, pictures and documents into one PDF, with the drawings of the user on them.

use super::{Job, Outcome, Plan, Res, err, make_work_dir, media, pages, pdf, place};
use crate::formats::{self, Engines, Family, Fmt};
use lopdf::Document;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// One file of a merge, and what the user wants from it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Item {
    pub path: PathBuf,
    /// Pages such as "1-3, 8". Empty uses the whole file.
    pub part: String,
    /// Quarter turns to the right, from 0 to 3.
    pub turn: i32,
    /// The pages, from 0, that have a paper of their own, with its color.
    pub papers: Vec<(usize, u32)>,
    /// The pages, from 0, that the user turned on their own, with their quarter turns to the right.
    pub turns: Vec<(usize, i32)>,
    /// What the user drew on the pages. The preview leaves this empty, because the window draws it.
    pub inks: Vec<super::ink::Ink>,
}

impl Item {
    /// The name of the file without its ending.
    pub fn name(&self) -> String {
        formats::split_name(&self.path).0
    }
}

/// The name of the new file without its ending. An empty wish takes the name of the first file.
/// Windows does not allow some characters and names.
pub fn stem(wish: &str, first: &Path, to: Fmt) -> String {
    clean_name(wish, to).unwrap_or_else(|| format!("{}-merged", formats::split_name(first).0))
}

/// The name that the user typed, without its ending and without what Windows does not allow. `None` if nothing is left.
pub fn clean_name(wish: &str, to: Fmt) -> Option<String> {
    let mut name: String = wish.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    name.truncate(name.trim_end().len());
    for ext in to.exts {
        let end = format!(".{ext}");
        if name.to_lowercase().ends_with(&end) {
            name.truncate(name.len() - end.len());
            break;
        }
    }
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return None;
    }
    let device = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered = |d: &str| device.strip_prefix(d).is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()));
    if matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") {
        return Some(format!("_{name}"));
    }
    Some(name.to_string())
}

/// True if a file can become pages of a PDF.
pub fn fits(f: Fmt, e: &Engines) -> bool {
    f.family == Family::Pdf || formats::by_name("pdf").is_some_and(|pdf| formats::can_convert(f, pdf, e))
}

/// Joins the files in their order into one PDF. An empty `name` takes the one of the first file.
pub fn merge(items: &[Item], name: &str, plan: &Plan, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    // Office needs COM on the thread, as in a batch. A bug in a decoder must not take the window down.
    let made = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                super::process::enter_worker_thread();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| merge_here(items, name, plan, cancel, progress)));
                super::office::shutdown();
                result.unwrap_or_else(|_| Err("A file is damaged or not supported".into()))
            })
            .join()
            .unwrap_or_else(|_| Err("A file is damaged or not supported".into()))
    });
    super::end_pools();
    made
}

/// The expected size of the PDF, and true if it is exact.
/// Nothing if other programs have to turn the files into pages first.
pub fn size(items: &[Item], plan: &Plan, cancel: &AtomicBool) -> Option<(u64, bool)> {
    let most = std::time::Duration::from_secs(20);
    let light = |i: &Item| formats::detect(&i.path).is_some_and(|f| f.family == Family::Image || f.family == Family::Pdf);
    let found = prepared(items, "", plan, &std::env::temp_dir(), cancel, &|_| {}, |job, items| match items.iter().all(light) {
        true => media::sizes::whole(job, most, &|one| join_pages(one, items)),
        false => Err("Known when the PDF is ready".into()),
    });
    super::end_pools();
    found.ok().map(|f| (f.bytes as u64, f.exact))
}

fn merge_here(items: &[Item], name: &str, plan: &Plan, cancel: &AtomicBool, progress: &(dyn Fn(f32) + Sync)) -> Res<Outcome> {
    let first = &items.first().ok_or("Add at least two files")?.path;
    let out_dir = plan.settings.out_dir.clone().unwrap_or_else(|| first.parent().unwrap_or(Path::new(".")).to_path_buf());
    let out_dir = std::path::absolute(out_dir).map_err(err("Bad path"))?;
    prepared(items, name, plan, &out_dir, cancel, progress, |job, items| {
        let note = join_pages(job, items)?;
        job.check()?;
        let out = job.out();
        if std::fs::metadata(&out).map_or(true, |m| m.len() == 0) {
            return Err("The PDF is empty".into());
        }
        Ok(Outcome { files: vec![place(&out, &out_dir)?], note })
    })
}

/// Checks the files and calls `work` with a job that has a folder for temporary files in `dir`.
fn prepared<T>(
    items: &[Item],
    name: &str,
    plan: &Plan,
    dir: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(f32) + Sync),
    work: impl FnOnce(&Job, &[Item]) -> Res<T>,
) -> Res<T> {
    let to = plan.to.ok_or("Choose the format of the new file")?;
    // One file is enough if the user changed something on it.
    if items.is_empty() || items.len() == 1 && items[0] == (Item { path: items[0].path.clone(), ..Default::default() }) {
        return Err("Add at least two files".into());
    }
    let whole = |i: &Item| Ok(Item { path: std::path::absolute(&i.path).map_err(err("Bad path"))?, ..i.clone() });
    let items = items.iter().map(whole).collect::<Res<Vec<_>>>()?;
    if let Some(i) = items.iter().find(|i| !i.path.is_file()) {
        return Err(format!("{} was not found", file_name(&i.path)));
    }
    let first = &items[0].path;
    let settings = &plan.settings;
    let e = super::engines_for(settings);
    let from = formats::detect(first).ok_or("Unknown file type")?;
    if to.family != Family::Pdf {
        return Err(format!("PDF Maker cannot make {}", to.name));
    }
    if let Some(i) = items.iter().find(|i| !formats::detect(&i.path).is_some_and(|f| fits(f, &e))) {
        return Err(format!("{} cannot become a page of a PDF", file_name(&i.path)));
    }
    let folder = make_work_dir(dir)?;
    let options = super::Options::default();
    let job = Job {
        src: first,
        from,
        to,
        stem: stem(name, first, to),
        work: folder.0.clone(),
        settings,
        options: &options,
        cancel,
        progress,
    };
    work(&job, &items)
}

fn file_name(f: &Path) -> String {
    f.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Turns every file into a PDF if it is not one, then joins the pages.
fn join_pages(job: &Job, items: &[Item]) -> Res<Option<String>> {
    let to = formats::by_name("pdf").unwrap();
    let done = AtomicUsize::new(0);
    let source = |i: usize| {
        job.check()?;
        let (item, f) = (&items[i], &items[i].path);
        let from = formats::detect(f).ok_or("Unknown file type")?;
        let doc = if from == to {
            Document::load(f)
        } else {
            let work = job.work.join(format!("part{i}"));
            std::fs::create_dir_all(work.join("out")).map_err(err("Cannot write to the output folder"))?;
            let options = super::Options::default();
            let report = |p: f32| if items.len() == 1 { (job.progress)(p * 0.8) };
            let part = Job { src: f, from, to, stem: "part".into(), work: work.clone(), settings: job.settings, options: &options, cancel: job.cancel, progress: &report };
            if from.family == Family::Image {
                let mut made = vec![];
                super::image::to_pdf(&part, &mut made)?;
                Document::load_mem(&made)
            } else {
                super::dispatch(&part)?;
                Document::load(part.out())
            }
        };
        let mut doc = doc.map_err(|e| format!("Cannot read {}: {e}", file_name(f)))?;
        if doc.is_encrypted() {
            return Err(format!("{} is protected with a password", file_name(f)));
        }
        if from.family == Family::Image {
            // The page that was just made is already as small as it gets.
            doc.objects.values_mut().filter_map(|o| o.as_stream_mut().ok()).for_each(|s| s.allows_compression = false);
        } else if item.part.is_empty() {
            super::pool(job.settings).install(|| pdf::pack_streams(&mut doc));
        }
        (job.progress)((done.fetch_add(1, Ordering::Relaxed) + 1) as f32 / items.len() as f32 * 0.9);
        Ok(pages::Source { doc, name: item.name(), part: item.part.clone(), turn: item.turn, inks: item.inks.clone(), papers: item.papers.clone(), turns: item.turns.clone() })
    };
    // Only pictures and PDFs go side by side. The programs that turn other files into PDFs use the whole computer.
    let light = |i: &usize| formats::detect(&items[*i].path).is_some_and(|f| f == to || f.family == Family::Image);
    let (mut order, rest): (Vec<usize>, Vec<usize>) = (0..items.len()).partition(light);
    // A decoded picture needs much memory, but a JPG mostly goes in as it is.
    let small = order.iter().all(|i| formats::detect(&items[*i].path).is_some_and(|f| f == to || f.id == "jpg"));
    let mut sources = if small {
        super::pool(job.settings).install(|| order.par_iter().map(|i| source(*i)).collect::<Res<Vec<_>>>())?
    } else {
        super::side_by_side(job.threads().min(6), order.len(), |i| source(order[i]))?
    };
    for i in rest {
        sources.push(source(i)?);
        order.push(i);
    }
    let mut sources: Vec<_> = order.into_iter().zip(sources).collect();
    sources.sort_by_key(|(i, _)| *i);
    let sources = sources.into_iter().map(|(_, s)| s).collect();
    let pages::Joined { mut doc, pages: total, .. } = pages::join(sources, &pages::Layout::new(job.settings))?;
    super::pool(job.settings).install(|| {
        pdf::merge_twins(&mut doc);
        pdf::pack_streams(&mut doc);
    });
    let mut save = || pdf::save(&mut doc, std::io::BufWriter::new(std::fs::File::create(job.out())?));
    save().map_err(err::<std::io::Error>("Cannot save the PDF"))?;
    (job.progress)(1.0);
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    Ok(Some(format!("{total} page{} from {} file{}", plural(total), items.len(), plural(items.len()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let name = |wish| stem(wish, Path::new("C:/a/photo.jpg"), formats::by_name("pdf").unwrap());
        assert_eq!(name(""), "photo-merged");
        assert_eq!(name(" .. "), "photo-merged");
        assert_eq!(name(" Trip 1/2: Rome?.PDF "), "Trip 12 Rome");
        assert_eq!(name("v1.2"), "v1.2");
        assert_eq!(name("con"), "_con");
        assert_eq!(name("Com1.x"), "_Com1.x");
    }

    #[test]
    fn files_that_become_pages() {
        let e = Engines { ffmpeg: true, ..Default::default() };
        let can = |n| fits(formats::by_name(n).unwrap(), &e);
        assert!(can("jpg") && can("pdf") && !can("zip") && !can("mkv") && !can("flac"));
    }
}
