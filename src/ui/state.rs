//! What the window shows, without any drawing or Windows calls.

use super::gfx::Rect;
use super::view::{ROW, list_area};
use crate::engine::engines;
use crate::formats::{Cat, FORMATS, Fmt, Quality, can_convert, detect, quality};
use crate::settings::Settings;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Everything that can be clicked.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Hit {
    #[default]
    None,
    Close,
    Minimize,
    Settings,
    Source,
    Target,
    AddFiles,
    ClearFiles,
    Start,
    Stop,
    Folder,
    Reveal,
    Tab(usize),
    Row(usize),
    Star(usize),
    Lossless(bool),
    SaveBeside,
    SaveFolder,
    Quiet(bool),
    Strip(bool),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuKind {
    Source,
    Target,
    Settings,
}

pub struct Menu {
    pub kind: MenuKind,
    /// 0 is the favorites. The others follow `Cat::ALL`.
    pub tab: usize,
    pub query: String,
    pub selected: usize,
    pub scroll: f32,
}

pub enum Status {
    Idle,
    Working { done: usize, total: usize, progress: f32 },
    Done(String),
    Failed(String),
}

pub struct State {
    pub settings: Settings,
    pub files: Vec<PathBuf>,
    pub target: Option<Fmt>,
    pub menu: Option<Menu>,
    pub status: Status,
    /// Set while files convert. Storing `true` in it cancels the work.
    pub running: Option<Arc<AtomicBool>>,
    pub results: Vec<PathBuf>,
    pub failures: Vec<String>,
    pub notes: Vec<String>,
    /// Where the two select boxes are, so that menus open next to them.
    pub anchors: (Rect, Rect),
    pub blurred: bool,
    pub caret: bool,
}

impl State {
    pub fn new(settings: Settings) -> Self {
        State {
            settings,
            files: vec![],
            target: None,
            menu: None,
            status: Status::Idle,
            running: None,
            results: vec![],
            failures: vec![],
            notes: vec![],
            anchors: Default::default(),
            blurred: false,
            caret: true,
        }
    }

    fn sources(&self) -> Vec<Fmt> {
        let mut list: Vec<Fmt> = vec![];
        for f in self.files.iter().filter_map(|f| detect(f)) {
            if !list.contains(&f) {
                list.push(f);
            }
        }
        list
    }

    /// The format of the files, if they all have the same one.
    pub fn source(&self) -> Option<Fmt> {
        match self.sources()[..] {
            [only] => Some(only),
            _ => None,
        }
    }

    pub fn source_label(&self) -> Option<String> {
        match &self.sources()[..] {
            [] => None,
            [only] => Some(only.name.into()),
            [a, b] => Some(format!("{}, {}", a.name, b.name)),
            more => Some(format!("{} types", more.len())),
        }
    }

    pub fn files_label(&self) -> String {
        match &self.files[..] {
            [one] => one.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            more => format!("{} files", more.len()),
        }
    }

    pub fn folder_label(&self) -> String {
        match &self.settings.out_dir {
            None => "Original folder".into(),
            Some(d) => d.file_name().map_or(d.display().to_string(), |n| n.to_string_lossy().into_owned()),
        }
    }

    pub fn can_start(&self) -> bool {
        self.running.is_none() && !self.files.is_empty() && self.target.is_some()
    }

    /// Replaces the files. Returns false if no file can be converted.
    pub fn set_files(&mut self, files: Vec<PathBuf>) -> bool {
        let given = files.len();
        self.files = files
            .into_iter()
            .filter(|f| detect(f).is_some_and(|src| FORMATS.iter().any(|dst| can_convert(src, dst, engines()))))
            .collect();
        self.results.clear();
        let skipped = given - self.files.len();
        self.status = match (self.files.is_empty(), skipped) {
            (_, 0) => Status::Idle,
            (true, 1) => Status::Failed("This file type is not supported".into()),
            (true, _) => Status::Failed("These file types are not supported".into()),
            (false, n) => Status::Failed(format!("{n} unsupported file{} left out", if n == 1 { "" } else { "s" })),
        };
        if self.target.is_some_and(|t| !self.fits(t)) {
            self.target = None;
        }
        !self.files.is_empty()
    }

    /// True if every file can become this format.
    fn fits(&self, dst: Fmt) -> bool {
        let sources = self.sources();
        if sources.is_empty() {
            return FORMATS.iter().any(|src| can_convert(src, dst, engines()));
        }
        // A mixed selection may hold files that already have the target format. Those are skipped.
        sources.iter().all(|src| can_convert(src, dst, engines()) || (*src == dst && sources.len() > 1))
    }

    pub fn is_favorite(&self, fmt: Fmt) -> bool {
        self.settings.favorites.iter().any(|f| f == fmt.id)
    }

    pub fn toggle_favorite(&mut self, fmt: Fmt) {
        if self.is_favorite(fmt) {
            self.settings.favorites.retain(|f| f != fmt.id);
        } else {
            self.settings.favorites.push(fmt.id.into());
        }
    }

    fn allowed(&self, kind: MenuKind, fmt: Fmt) -> bool {
        match kind {
            MenuKind::Source => FORMATS.iter().any(|dst| can_convert(fmt, dst, engines())),
            MenuKind::Target => {
                let lossy = quality(self.source(), fmt).0 == Quality::Lossy;
                self.fits(fmt) && !(self.settings.lossless_only && lossy)
            }
            MenuKind::Settings => false,
        }
    }

    /// The formats in one category of the menu.
    pub fn rows_of(&self, menu: &Menu, tab: usize) -> Vec<Fmt> {
        FORMATS
            .iter()
            .filter(|f| if tab == 0 { self.is_favorite(f) } else { f.cat == Cat::ALL[tab - 1] })
            .filter(|f| self.allowed(menu.kind, f))
            .collect()
    }

    /// The rows on screen: one category, or the search results.
    pub fn rows(&self, menu: &Menu) -> Vec<Fmt> {
        let q = menu.query.trim().trim_start_matches('.').to_lowercase();
        if q.is_empty() {
            return self.rows_of(menu, menu.tab);
        }
        let mut found: Vec<Fmt> = FORMATS
            .iter()
            .filter(|f| self.allowed(menu.kind, f))
            .filter(|f| {
                f.name.to_lowercase().contains(&q)
                    || f.desc.to_lowercase().contains(&q)
                    || f.cat.name().to_lowercase().starts_with(&q)
                    || f.exts.iter().any(|e| e.starts_with(&q))
            })
            .collect();
        // Names that start with the query come first.
        found.sort_by_key(|f| !(f.name.to_lowercase().starts_with(&q) || f.exts.iter().any(|e| *e == q)));
        found
    }

    pub fn open_menu(&mut self, kind: MenuKind) {
        let mut menu = Menu { kind, tab: 0, query: String::new(), selected: 0, scroll: 0.0 };
        let chosen = if kind == MenuKind::Source { self.source() } else { self.target };
        let filled = |s: &State, m: &Menu, t: usize| !s.rows_of(m, t).is_empty();
        menu.tab = (0..=Cat::ALL.len()).find(|t| filled(self, &menu, *t)).unwrap_or(0);
        // With files selected, their own category is the likely place to look.
        if let Some(cat) = chosen.or(self.source()).map(|f| f.cat) {
            let tab = 1 + Cat::ALL.iter().position(|c| *c == cat).unwrap_or(0);
            if filled(self, &menu, tab) {
                menu.tab = tab;
            }
        }
        menu.selected = self.rows(&menu).iter().position(|f| Some(*f) == chosen).unwrap_or(0);
        self.caret = true;
        self.menu = Some(menu);
        self.keep_visible();
    }

    /// Changes the menu, then puts the highlight and the scroll position back in range.
    pub fn edit_menu(&mut self, change: impl FnOnce(&mut Menu)) {
        let Some(mut menu) = self.menu.take() else { return };
        change(&mut menu);
        let count = self.rows(&menu).len();
        menu.selected = menu.selected.min(count.saturating_sub(1));
        menu.scroll = menu.scroll.clamp(0.0, (count as f32 * ROW - list_area().h).max(0.0));
        self.menu = Some(menu);
    }

    /// Scrolls so that the highlighted row is on screen.
    pub fn keep_visible(&mut self) {
        self.edit_menu(|m| {
            let top = m.selected as f32 * ROW;
            m.scroll = m.scroll.clamp((top + ROW - list_area().h).max(0.0), top.max(0.0));
        });
    }

    pub fn finish(&mut self) {
        self.running = None;
        let (ok, bad) = (self.results.len(), self.failures.len());
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        self.status = if bad > 0 {
            let first = &self.failures[0];
            Status::Failed(if bad == 1 && ok == 0 { first.clone() } else { format!("{bad} failed, {ok} saved. {first}") })
        } else {
            self.notes.dedup();
            let note = if self.notes.len() == 1 { format!(". {}", self.notes[0]) } else { String::new() };
            Status::Done(format!("{ok} file{} saved{note}", plural(ok)))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::by_name;

    fn with(files: &[&str]) -> State {
        let mut s = State::new(Settings::default());
        s.set_files(files.iter().map(PathBuf::from).collect());
        s
    }

    #[test]
    fn target_resets_when_it_does_not_fit() {
        let mut s = with(&["a.png"]);
        s.target = by_name("jpg");
        s.set_files(vec!["b.zip".into()]);
        assert!(s.target.is_none());
        s.target = by_name("7z");
        s.set_files(vec!["c.tar".into()]);
        assert!(s.target.is_some());
    }

    #[test]
    fn mixed_files_offer_shared_targets_only() {
        let mut s = with(&["a.png", "b.jpg", "c.xyz"]);
        assert_eq!(s.files.len(), 2);
        s.open_menu(MenuKind::Target);
        let menu = s.menu.take().unwrap();
        let ids: Vec<_> = s.rows_of(&menu, 1).iter().map(|f| f.id).collect();
        assert!(ids.contains(&"webp") && ids.contains(&"png"));
        assert!(s.rows_of(&menu, 2).is_empty());
    }

    #[test]
    fn search_puts_exact_names_first() {
        let mut s = with(&["a.png"]);
        s.open_menu(MenuKind::Target);
        s.edit_menu(|m| m.query = "jp".into());
        assert_eq!(s.rows(s.menu.as_ref().unwrap())[0].id, "jpg");
    }

    #[test]
    fn lossless_filter_hides_jpg() {
        let mut s = with(&["a.png"]);
        s.settings.lossless_only = true;
        s.open_menu(MenuKind::Target);
        let menu = s.menu.as_ref().unwrap();
        assert!(s.rows_of(menu, 1).iter().all(|f| f.id != "jpg"));
    }
}
