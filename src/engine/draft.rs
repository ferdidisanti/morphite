//! Shows what PDF Maker, Video Editor and Audio Editor would make: one page, one frame, or the loudness of the sound over time.
//! One thread does the work. A new wish replaces the one that waits, so the picture follows a slider.

use super::merge::{self, Item, Kind};
use super::preview::{Pixels, pixels};
use super::{Job, Res, WorkDir, err, image, make_work_dir, media, office, pages, process};
use crate::formats::{self, Family};
use crate::settings::Settings;
use lopdf::Document;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

/// The place in the new file that the preview shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    /// Where this file starts.
    File(usize),
    /// A page from 0, or a second.
    Place(f64),
}

/// What the window wants to see.
#[derive(Clone)]
pub struct Ask {
    pub items: Vec<Item>,
    pub settings: Settings,
    pub at: At,
    /// The longest side of the picture in pixels.
    pub limit: u32,
}

pub enum Look {
    Picture(Pixels),
    Sound(media::tape::Heard),
}

pub struct Drawn {
    pub look: Look,
    pub place: f64,
    /// The pages of a PDF, or 0.
    pub pages: u32,
    /// The length of a video or of a sound.
    pub seconds: f64,
    /// The page or the second where each file starts.
    pub starts: Vec<f64>,
    /// For pages: their sizes in points, the places of each file on its first sheet, and the pages before they share sheets.
    pub sizes: Vec<(f32, f32)>,
    pub cells: Vec<Vec<[f32; 4]>>,
    /// The pages of the files on each new page.
    pub puts: Vec<Vec<pages::Put>>,
    pub content: usize,
    pub limit: u32,
}

#[derive(Default)]
struct Slot {
    next: Option<(usize, Ask)>,
    working: bool,
    /// The files are gone, so the thread throws everything away at its end.
    forget: bool,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Shared {
    slot: Mutex<Slot>,
    desk: Mutex<Desk>,
}

/// The thread and what it keeps between two pictures.
#[derive(Default)]
pub struct Drafts(Arc<Shared>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Drafts {
    /// Draws the wish `id` as soon as the thread is free. `send` gives the result to the window.
    pub fn ask(&self, id: usize, ask: Ask, send: impl Fn(usize, Res<Drawn>) + Send + 'static) {
        let mut slot = lock(&self.0.slot);
        slot.next = Some((id, ask));
        slot.forget = false;
        // A stopped thread still ends its last work. The new wish must not stop with it.
        if slot.cancel.load(Ordering::Relaxed) {
            slot.cancel = Arc::default();
        }
        if slot.working {
            return;
        }
        slot.working = true;
        let shared = self.0.clone();
        std::thread::spawn(move || {
            process::enter_worker_thread();
            loop {
                let (id, ask, cancel) = {
                    let mut slot = lock(&shared.slot);
                    let Some((id, ask)) = slot.next.take() else {
                        drop(slot);
                        office::shutdown();
                        let mut slot = lock(&shared.slot);
                        if slot.next.is_some() {
                            continue;
                        }
                        if slot.forget {
                            *lock(&shared.desk) = Desk::default();
                        }
                        slot.working = false;
                        return;
                    };
                    (id, ask, slot.cancel.clone())
                };
                let work = || lock(&shared.desk).draw(&ask, &cancel);
                let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
                send(id, drawn.unwrap_or_else(|_| Err("A file is damaged or not supported".into())));
            }
        });
    }

    /// Stops the work, for example because the real merge starts.
    pub fn stop(&self) {
        let mut slot = lock(&self.0.slot);
        slot.next = None;
        slot.cancel.store(true, Ordering::Relaxed);
    }

    /// Stops the work and deletes the temporary files.
    pub fn forget(&self) {
        self.stop();
        let mut slot = lock(&self.0.slot);
        slot.forget = true;
        if !slot.working {
            *lock(&self.0.desk) = Desk::default();
        }
    }

    pub fn working(&self) -> bool {
        lock(&self.0.slot).working
    }
}

/// A file that is ready for the join.
enum Page {
    /// A picture, with the size of its page in points. Only the page on screen gets its pixels.
    Picture((f64, f64)),
    /// A document in memory.
    Open(Document),
    /// A large PDF stays on the disk.
    Large(PathBuf),
}

/// A document above this size is read again for each picture.
const LARGE: u64 = 48 << 20;
/// Pictures that stay ready while the user changes an option.
const READY: usize = 8;

struct Ready {
    path: PathBuf,
    limit: u32,
    picture: (Vec<u8>, u32, u32),
}

/// What the thread keeps between two pictures.
#[derive(Default)]
struct Desk {
    work: Option<WorkDir>,
    files: HashMap<PathBuf, (Option<SystemTime>, Page)>,
    /// The last joined document with the items and the layout that made it.
    joined: Option<(Vec<Item>, pages::Layout, pages::Joined)>,
    ready: Vec<Ready>,
    reel: media::Reel,
    count: usize,
}

impl Desk {
    fn draw(&mut self, ask: &Ask, cancel: &AtomicBool) -> Res<Drawn> {
        let first = ask.items.first().and_then(|i| formats::detect(&i.path)).ok_or("Unknown file type")?;
        match merge::kind(first, &super::engines_for(&ask.settings)) {
            Some(Kind::Pages) => self.page(ask, cancel),
            Some(Kind::Video) => {
                let shot = self.reel.frame(&ask.items, &ask.settings, ask.at, ask.limit)?;
                Ok(Drawn { look: Look::Picture(pixels(shot.picture)), place: shot.place, pages: 0, seconds: shot.seconds, starts: shot.starts, sizes: vec![], cells: vec![], puts: vec![], content: 0, limit: ask.limit })
            }
            Some(Kind::Audio) => {
                let mut heard = media::tape::listen_all(&ask.items, &ask.settings, cancel)?;
                let (seconds, starts) = (heard.seconds, std::mem::take(&mut heard.starts));
                Ok(Drawn { look: Look::Sound(heard), place: 0.0, pages: 0, seconds, starts, sizes: vec![], cells: vec![], puts: vec![], content: 0, limit: ask.limit })
            }
            None => Err("No preview for these files".into()),
        }
    }

    fn job_dir(&mut self) -> Res<PathBuf> {
        if self.work.is_none() {
            self.work = Some(make_work_dir(&std::env::temp_dir())?);
        }
        Ok(self.work.as_ref().unwrap().0.clone())
    }

    /// Gets a file ready for the join. Documents that are not PDFs become one first, and that happens once.
    fn prepare(&mut self, path: &Path, settings: &Settings, cancel: &AtomicBool) -> Res<()> {
        let time = path.metadata().and_then(|m| m.modified()).ok();
        if self.files.get(path).is_some_and(|f| f.0 == time) {
            return Ok(());
        }
        let name = || path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let from = formats::detect(path).ok_or("Unknown file type")?;
        self.ready.retain(|r| r.path != path);
        if from.family == Family::Image
            && let Some(size) = image::page_size(path)
        {
            self.files.insert(path.into(), (time, Page::Picture(size)));
            return Ok(());
        }
        let pdf = if from.family == Family::Pdf {
            path.to_path_buf()
        } else {
            self.count += 1;
            let work = self.job_dir()?.join(format!("part{}", self.count));
            std::fs::create_dir_all(work.join("out")).map_err(err("Cannot write to the temporary folder"))?;
            let options = super::Options::default();
            let to = formats::by_name("pdf").unwrap();
            let job = Job { src: path, from, to, stem: "part".into(), work, settings, options: &options, cancel, progress: &|_| {} };
            super::dispatch(&job)?;
            job.out()
        };
        let page = if pdf.metadata().map_or(0, |m| m.len()) > LARGE { Page::Large(pdf) } else { Page::Open(read(&pdf, &name())?) };
        self.files.insert(path.into(), (time, page));
        Ok(())
    }

    fn page(&mut self, ask: &Ask, cancel: &AtomicBool) -> Res<Drawn> {
        let layout = pages::Layout::new(&ask.settings);
        let before = self.files.len();
        self.files.retain(|p, _| ask.items.iter().any(|i| i.path == *p));
        let mut changed = before != self.files.len();
        for item in &ask.items {
            let time = self.files.get(&item.path).map(|f| f.0);
            self.prepare(&item.path, &ask.settings, cancel)?;
            changed |= time != self.files.get(&item.path).map(|f| f.0);
            if cancel.load(Ordering::Relaxed) {
                return Err(super::CANCELLED.into());
            }
        }
        if changed || !self.joined.as_ref().is_some_and(|j| j.0 == ask.items && j.1 == layout) {
            self.joined = None;
            let mut sources = vec![];
            for (i, item) in ask.items.iter().enumerate() {
                let doc = match &self.files[&item.path].1 {
                    Page::Picture(size) => pages::picture_page(*size, i),
                    Page::Open(doc) => doc.clone(),
                    Page::Large(path) => read(path, &item.name())?,
                };
                sources.push(pages::Source { doc, name: item.name(), part: item.part.clone(), turn: item.turn, inks: vec![], papers: item.papers.clone(), turns: item.turns.clone() });
            }
            self.joined = Some((ask.items.clone(), layout, pages::join(sources, &layout)?));
        }
        let joined = &self.joined.as_ref().unwrap().2;
        let place = match ask.at {
            At::File(i) => joined.starts.get(i).copied().unwrap_or(0),
            At::Place(p) => p as usize,
        };
        let place = place.min(joined.pages.saturating_sub(1));
        let ready = &mut self.ready;
        let mut one = pages::alone(&joined.doc, place, |file| {
            let path = &ask.items.get(file).ok_or("A picture is missing")?.path;
            if let Some(r) = ready.iter().find(|r| r.path == *path && r.limit == ask.limit) {
                return Ok(r.picture.clone());
            }
            let picture = image::small_jpeg(path, ask.limit).ok_or_else(|| format!("Cannot read {}", path.file_name().unwrap_or_default().to_string_lossy()))?;
            if ready.len() >= READY {
                ready.remove(0);
            }
            ready.push(Ready { path: path.clone(), limit: ask.limit, picture: picture.clone() });
            Ok(picture)
        })?;
        let (sizes, cells, puts, content) = (joined.sizes.clone(), joined.cells.clone(), joined.puts.clone(), joined.content);
        let (pages, starts) = (joined.pages as u32, joined.starts.iter().map(|s| *s as f64).collect());
        self.count += 1;
        let file = self.job_dir()?.join(format!("page{}.pdf", self.count));
        one.save(&file).map_err(err("Cannot write to the temporary folder"))?;
        let picture = image::look(&file, ask.limit, 0.0);
        let _ = std::fs::remove_file(&file);
        let picture = picture.ok_or("Cannot draw this page")?;
        Ok(Drawn { look: Look::Picture(pixels(picture)), place: place as f64, pages, seconds: 0.0, starts, sizes, cells, puts, content, limit: ask.limit })
    }
}

fn read(pdf: &Path, name: &str) -> Res<Document> {
    let doc = Document::load(pdf).map_err(|e| format!("Cannot read {name}: {e}"))?;
    if doc.is_encrypted() { Err(format!("{name} is protected with a password")) } else { Ok(doc) }
}
