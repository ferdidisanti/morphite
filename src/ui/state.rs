//! What the window shows, without any drawing or Windows calls.

use super::gfx::{Backdrop, Rect};
use super::loader::{Shot, Want};
use super::view::{ROW, list_area};
use crate::engine::options::{self, Control, Options, Tool};
use crate::engine::parts::Part;
use crate::engine::preview::Facts;
use crate::engine::{engines, engines_for, find_engines};
use crate::formats::{Cat, FORMATS, Family, Fmt, Quality, by_name, can_convert, detect, quality};
use crate::settings::{Flag, MAX_RECENT, Num, Paint, Recent, Settings, load_recent, save_recent};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Everything that can be clicked.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Hit {
    #[default]
    None,
    Close,
    Minimize,
    Maximize,
    /// Opens a page of the settings.
    Settings(usize),
    New,
    Quick(usize),
    Recent(usize),
    OpenFolder,
    Source,
    Target,
    AddFiles,
    ClearFiles,
    File(usize),
    RemoveFile(usize),
    Start,
    Stop,
    Reveal,
    Tab(usize),
    Row(usize),
    Star(usize),
    Lossless(bool),
    /// The settings window itself. Clicks on it do nothing.
    Modal,
    CloseSettings,
    Toggle(Flag),
    Set(Num, i32),
    Slide(Knob),
    Tool(Tool),
    Option(Control, u32),
    /// Shows the file before or after the conversion.
    After(bool),
    /// Opens or closes the large preview.
    Large(bool),
    /// Goes to the next or the previous file.
    Step(i32),
    Paint(Paint, u32),
    PickPaint(Paint),
    PickImage,
    SaveBeside,
    SaveFolder,
    /// A folder below the drop area. 0 is the original folder.
    Folder(usize),
    AddFolder,
    /// "No" in the note about a missing program.
    SkipPart(Part),
    InstallPart(Part),
    StopPart(Part),
    RemovePart(Part),
    HideNote,
    Uninstall,
    /// Buttons of the installer and the uninstaller.
    SetupToggle(usize),
    SetupFolder,
    SetupGo,
    SetupStop,
    Fonts,
    ClearRecent,
    Restore,
}

/// What a slider changes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Knob {
    Num(Num),
    Quality,
    /// The two ends of a part.
    Range,
    /// The page or the second in the preview.
    Place,
}

/// The size of the result, before the conversion.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Expected {
    Unknown,
    Working,
    About(u64),
}

/// A picture in the right panel with its file and its place. `None` means that it cannot be read.
pub type Loaded = (PathBuf, f64, Option<Shot>);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuKind {
    Source,
    Target,
    Font,
    /// The right-click menu of a folder.
    Folder,
}

pub const FOLDER_ACTIONS: [&str; 4] = ["Open folder", "Move left", "Move right", "Delete from list"];

/// What happens to FFmpeg or LibreOffice right now.
#[derive(Default)]
pub enum Task {
    #[default]
    Idle,
    Working { step: &'static str, part: f32, cancel: Arc<AtomicBool> },
    Failed(String),
}

impl Task {
    pub fn working(&self) -> bool {
        matches!(self, Task::Working { .. })
    }
}

/// A folder or a file that the mouse holds. `moved` is false until the mouse leaves the place of the click.
pub struct Drag {
    pub index: usize,
    pub from: (f32, f32),
    pub moved: bool,
}

/// The state of one file in the list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    Waiting,
    Done,
    Failed,
}

/// Facts about the last finished batch.
pub struct Last {
    pub before: u64,
    pub after: u64,
    pub seconds: f32,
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
    pub caret: bool,
    /// Windows allows transparency.
    pub see_through: bool,
    /// The size of each file, in the order of `files`.
    pub sizes: Vec<u64>,
    pub marks: Vec<Mark>,
    /// The files of the running batch, as positions in `files`.
    pub batch: Vec<usize>,
    pub files_scroll: f32,
    pub last: Option<Last>,
    pub recent: Vec<Recent>,
    /// The open page of the settings.
    pub page: Option<usize>,
    pub page_scroll: f32,
    /// How far the page can scroll, from the last paint.
    pub page_room: f32,
    /// Free and total bytes on the disk that receives the files.
    pub disk: (u64, u64),
    pub backdrop: Option<Backdrop>,
    pub fonts: Vec<String>,
    pub font_anchor: Rect,
    /// FFmpeg and LibreOffice, in the order of `Part::ALL`.
    pub tasks: [Task; 2],
    pub skipped: [bool; 2],
    /// The program whose "Remove" button waits for a second click.
    pub confirm: Option<Part>,
    /// The folder of the open right-click menu, as a position in `Settings::folders`.
    pub folder_menu: usize,
    pub folder_anchor: Rect,
    pub folder_drag: Option<Drag>,
    pub tile_drag: Option<Drag>,
    pub tool: Option<Tool>,
    pub options: Options,
    /// The file that the right panel shows, as a position in `files`.
    pub selected: usize,
    /// Set to scroll to the selected file.
    pub show_selected: bool,
    pub facts: HashMap<PathBuf, Facts>,
    /// The loaded size and the picture of each file. `None` means that it has no picture.
    pub thumbs: HashMap<PathBuf, (u32, Option<Backdrop>)>,
    /// What the last paint missed. The window loads it next.
    pub wants: Vec<Want>,
    /// How far the files can scroll, from the last paint.
    pub files_room: f32,
    pub panel_area: Rect,
    pub panel_h: f32,
    pub panel_scroll: f32,
    pub panel_room: f32,
    /// The panel has another height now and needs a new paint.
    pub panel_changed: bool,
    /// The page or the second that the user chose for the preview.
    pub chosen_place: Option<f64>,
    pub before: Option<Loaded>,
    pub after: Option<Loaded>,
    pub show_after: bool,
    pub large: bool,
    pub expected: Expected,
    /// The first new file of each file in `files`.
    pub made: Vec<Option<PathBuf>>,
    pub setup: Option<Setup>,
}

pub enum Phase {
    Choose,
    Working(&'static str, f32),
    Done,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    Program,
    Folder,
    Part(Part),
    Office,
    Desktop,
    Settings,
}

/// One row of the installer or the uninstaller.
pub struct Item {
    pub choice: Choice,
    pub title: &'static str,
    pub about: String,
    /// `None` for a row without a switch.
    pub on: Option<bool>,
}

/// The installer or the uninstaller. It takes the place of the normal window.
pub struct Setup {
    pub uninstall: bool,
    pub app: PathBuf,
    pub items: Vec<Item>,
    pub phase: Phase,
    pub problems: Vec<String>,
    pub cancel: Arc<AtomicBool>,
}

impl Setup {
    pub fn install(app: PathBuf) -> Setup {
        let mut s = Setup {
            uninstall: false,
            app,
            items: vec![],
            phase: Phase::Choose,
            problems: vec![],
            cancel: Default::default(),
        };
        s.find_items();
        s
    }

    /// Lists the rows of the installer. Switches that are already there keep their position.
    pub fn find_items(&mut self) {
        let e = find_engines(&self.app);
        let office = e.word || e.excel || e.powerpoint;
        let item = |choice, title, about: String, on| Item { choice, title, about, on };
        let part = |part: Part, found: bool, wanted: bool, note: &str| {
            if found {
                item(Choice::Part(part), part.name(), "Already on this PC. Morphite uses it.".into(), None)
            } else {
                let about = format!("{}{note} {}.", part.loss(), part.size());
                item(Choice::Part(part), part.name(), about, Some(wanted))
            }
        };
        let mut items = vec![
            item(Choice::Folder, "Folder", self.app.display().to_string(), None),
            part(Part::Ffmpeg, e.ffmpeg, true, ""),
            if office && !e.libreoffice {
                let about = "Optional, because Microsoft Office is on this PC and does the same work. ";
                let about = format!("{about}{}.", Part::LibreOffice.size());
                item(Choice::Part(Part::LibreOffice), "LibreOffice", about, Some(false))
            } else {
                part(Part::LibreOffice, e.libreoffice, true, " Unpacking takes some minutes.")
            },
        ];
        items.push(if office {
            item(Choice::Office, "Microsoft Office", "Already on this PC. Morphite can use it.".into(), None)
        } else {
            let about = "Not on this PC. It is a paid program, so Morphite cannot install it. LibreOffice does the same work.";
            item(Choice::Office, "Microsoft Office", about.into(), None)
        });
        items.push(item(Choice::Desktop, "Desktop shortcut", "The Start menu gets one too.".into(), Some(true)));
        for new in &mut items {
            let old = self.items.iter().find(|i| i.choice == new.choice).and_then(|i| i.on);
            new.on = new.on.map(|on| old.unwrap_or(on));
        }
        self.items = items;
    }

    pub fn uninstall(app: PathBuf) -> Setup {
        let item = |choice, title, about: &str, on| Item { choice, title, about: about.into(), on };
        let mut items = vec![
            item(Choice::Program, "Morphite", "The program and its shortcuts.", Some(true)),
            item(
                Choice::Settings,
                "Settings and recent list",
                "Colors, folders, favorites and the names of recent files. Other copies of Morphite use them too.",
                Some(true),
            ),
        ];
        let e = find_engines(&app);
        for (part, found) in Part::ALL.into_iter().zip([e.ffmpeg, e.libreoffice]) {
            let choice = Choice::Part(part);
            if part.ours(&app) {
                items.push(item(choice, part.name(), "Morphite downloaded it. No other program uses this copy.", Some(true)));
            } else if found {
                items.push(item(choice, part.name(), "It stays on this PC, because Morphite did not install it.", None));
            }
        }
        let (phase, cancel) = (Phase::Choose, Default::default());
        Setup { uninstall: true, app, items, phase, problems: vec![], cancel }
    }

    pub fn on(&self, choice: Choice) -> bool {
        self.items.iter().any(|i| i.choice == choice && i.on == Some(true))
    }

    pub fn parts(&self) -> Vec<Part> {
        Part::ALL.into_iter().filter(|p| self.on(Choice::Part(*p))).collect()
    }

    pub fn ready(&self) -> bool {
        !self.uninstall || self.items.iter().any(|i| i.on == Some(true))
    }
}

/// The last part of a path, or the whole path of a drive.
pub fn folder_name(path: &Path) -> String {
    path.file_name().map_or(path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// How long ago something happened, in a few letters.
pub fn ago(time: u64) -> String {
    match now().saturating_sub(time) {
        0..60 => "now".into(),
        s @ 60..3600 => format!("{}m", s / 60),
        s @ 3600..86400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86400),
    }
}

pub fn file_size(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["bytes", "KB", "MB", "GB"] {
        if value < 1000.0 {
            let digits = if unit == "bytes" || value >= 100.0 { 0 } else { 1 };
            return format!("{value:.digits$} {unit}");
        }
        value /= 1024.0;
    }
    format!("{value:.2} TB")
}

impl State {
    pub fn new(settings: Settings) -> Self {
        State {
            recent: if settings.on(Flag::Remember) { load_recent() } else { vec![] },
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
            caret: true,
            see_through: false,
            sizes: vec![],
            marks: vec![],
            batch: vec![],
            files_scroll: 0.0,
            last: None,
            page: None,
            page_scroll: 0.0,
            page_room: 0.0,
            disk: (0, 0),
            backdrop: None,
            fonts: vec![],
            font_anchor: Rect::default(),
            tasks: Default::default(),
            skipped: [false; 2],
            confirm: None,
            folder_menu: 0,
            folder_anchor: Rect::default(),
            folder_drag: None,
            tile_drag: None,
            tool: None,
            options: Options::default(),
            selected: 0,
            show_selected: false,
            facts: HashMap::new(),
            thumbs: HashMap::new(),
            wants: vec![],
            files_room: 0.0,
            panel_area: Rect::default(),
            panel_h: 160.0,
            panel_scroll: 0.0,
            panel_room: 0.0,
            panel_changed: false,
            chosen_place: None,
            before: None,
            after: None,
            show_after: false,
            large: false,
            expected: Expected::Unknown,
            made: vec![],
            setup: None,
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

    pub fn folder_label(&self) -> String {
        match &self.settings.out_dir {
            None => "Original folder".into(),
            Some(d) => folder_name(d),
        }
    }

    /// The names of the folders in the list. Two folders with the same name show their parent too.
    pub fn folder_names(&self) -> Vec<String> {
        let folders = &self.settings.folders;
        let names: Vec<String> = folders.iter().map(|f| folder_name(f)).collect();
        let twice = |n: &String| names.iter().filter(|m| *m == n).count() > 1;
        folders
            .iter()
            .zip(&names)
            .map(|(f, n)| match f.parent() {
                Some(p) if twice(n) => format!("{}\\{n}", folder_name(p)),
                _ => n.clone(),
            })
            .collect()
    }

    /// True if conversions need this program and nothing on the PC does its work.
    pub fn missing(&self, part: Part) -> bool {
        let e = engines();
        match part {
            Part::Ffmpeg => !e.ffmpeg,
            Part::LibreOffice => !(e.libreoffice || e.word || e.excel || e.powerpoint),
        }
    }

    /// The programs that the note in the corner shows.
    pub fn noted(&self) -> Vec<Part> {
        let shown = |p: &Part| {
            let i = *p as usize;
            self.tasks[i].working() || (self.settings.on(Flag::ProgramsNote) && !self.skipped[i] && self.missing(*p))
        };
        Part::ALL.into_iter().filter(shown).collect()
    }

    pub fn can_start(&self) -> bool {
        let enough = if self.tool.is_some_and(Tool::joins) { 2 } else { 1 };
        self.running.is_none() && self.files.len() >= enough && self.target.is_some()
    }

    /// Replaces the files. Returns false if no file can be converted.
    pub fn set_files(&mut self, files: Vec<PathBuf>) -> bool {
        let given = files.len();
        let e = &engines_for(&self.settings);
        self.files = files
            .into_iter()
            .filter(|f| detect(f).is_some_and(|src| self.usable(src, e)))
            .collect();
        self.sizes = self.files.iter().map(|f| std::fs::metadata(f).map_or(0, |m| m.len())).collect();
        self.marks = vec![Mark::Waiting; self.files.len()];
        self.made = vec![None; self.files.len()];
        self.facts.retain(|p, _| self.files.contains(p));
        self.thumbs.retain(|p, _| self.files.contains(p));
        self.files_scroll = 0.0;
        self.options.range = None;
        self.select(0);
        self.last = None;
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

    /// Adds files to the list. After a finished batch, the new files replace the old ones.
    pub fn add_files(&mut self, files: Vec<PathBuf>) -> bool {
        let mut all = if self.marks.iter().all(|m| *m == Mark::Waiting) { self.files.clone() } else { vec![] };
        for f in files {
            if !all.contains(&f) {
                all.push(f);
            }
        }
        self.set_files(all)
    }

    pub fn remove_file(&mut self, i: usize) {
        if i < self.files.len() {
            let mut left = self.files.clone();
            left.remove(i);
            let (scroll, selected) = (self.files_scroll, self.selected);
            self.set_files(left);
            self.files_scroll = scroll.min(self.files_room);
            self.select(if selected > i { selected - 1 } else { selected }.min(self.files.len().saturating_sub(1)));
        }
    }

    /// True if the current tool, or any conversion, can use this format.
    fn usable(&self, src: Fmt, e: &crate::formats::Engines) -> bool {
        FORMATS.iter().any(|dst| options::possible(self.tool, src, dst, e))
    }

    pub fn select(&mut self, i: usize) {
        self.selected = i;
        self.chosen_place = None;
        self.before = None;
        self.after = None;
        if self.files.is_empty() {
            self.large = false;
        }
    }

    /// Moves a file to another place in the order.
    pub fn move_file(&mut self, from: usize, to: usize) {
        if from.max(to) < self.files.len() {
            let file = self.files.remove(from);
            self.files.insert(to, file);
            let size = self.sizes.remove(from);
            self.sizes.insert(to, size);
            let mark = self.marks.remove(from);
            self.marks.insert(to, mark);
            let made = self.made.remove(from);
            self.made.insert(to, made);
            self.selected = to;
        }
    }

    /// Starts a tool, or ends it with `None`. Files that the tool cannot use leave the list.
    pub fn set_tool(&mut self, tool: Option<Tool>) {
        self.tool = tool;
        self.options = Options::default();
        self.target = tool.and_then(|t| by_name(t.first_target()));
        let e = engines_for(&self.settings);
        let files = std::mem::take(&mut self.files);
        self.set_files(files.into_iter().filter(|f| detect(f).is_some_and(|f| self.usable(f, &e))).collect());
        if tool.is_some_and(Tool::needs_ffmpeg) && !e.ffmpeg {
            self.status = Status::Failed("This tool needs FFmpeg. You can add it in Settings, Programs".into());
        }
    }

    /// The options that the right panel shows.
    pub fn controls(&self) -> Vec<Control> {
        let Some(to) = self.target.filter(|_| !self.files.is_empty()) else { return vec![] };
        let from = self.files.first().and_then(|f| detect(f));
        let mut list = options::controls(from, to, self.tool, &self.options, &engines_for(&self.settings));
        // A part has a meaning for one file only.
        if self.files.len() > 1 {
            list.retain(|c| *c != Control::Range);
        }
        list
    }

    /// The options that have an effect now.
    pub fn active_options(&self) -> Options {
        options::only(&self.options, &self.controls())
    }

    fn current_facts(&self) -> Option<&Facts> {
        self.facts.get(self.files.get(self.selected)?)
    }

    /// True if the part is counted in pages instead of seconds.
    pub fn in_pages(&self) -> bool {
        self.current_facts().is_some_and(|f| f.pages > 0)
    }

    /// The first and the last page, or the start and the end in seconds.
    pub fn range_ends(&self) -> (f64, f64) {
        self.current_facts().map_or((0.0, 0.0), |f| if f.pages > 0 { (1.0, f.pages as f64) } else { (0.0, f.seconds) })
    }

    /// The page (from 0) or the second that the preview shows.
    pub fn place(&self) -> f64 {
        let Some(f) = self.current_facts() else { return 0.0 };
        self.chosen_place.unwrap_or(if f.pages == 0 && f.ratio > 0.0 { (f.seconds / 2.0).min(1.0) } else { 0.0 })
    }

    /// The same place in the new file.
    pub fn place_after(&self) -> f64 {
        let made = self.made.get(self.selected).and_then(|m| detect(m.as_ref()?));
        match made.map(|f| f.family) {
            Some(Family::Pdf | Family::Video) if self.tool.is_none() => {
                let start = self.active_options().range.map_or(0.0, |r| r.0);
                if self.in_pages() { self.place() } else { (self.place() - start).max(0.0) }
            }
            _ => 0.0,
        }
    }

    /// True if there is a picture of the result, or if one is on its way.
    pub fn can_compare(&self) -> bool {
        let image = |f: Option<Fmt>| f.is_some_and(|f| f.family == Family::Image);
        let from = self.files.get(self.selected).and_then(|f| detect(f));
        let done = self.made.get(self.selected).and_then(|m| detect(m.as_ref()?));
        let waits = self.last.is_none() && image(from) && image(self.target) && from != self.target && self.tool.is_none();
        waits && self.expected != Expected::Unknown || done.is_some_and(super::gallery::has_picture)
    }

    pub fn showing_after(&self) -> bool {
        self.show_after && self.can_compare()
    }

    /// The effect on quality, with the options of the user.
    pub fn verdict(&self) -> Option<(Quality, String)> {
        let to = self.target?;
        let o = self.active_options();
        let (mut level, mut how) = match self.tool {
            Some(Tool::Merge | Tool::Split) => (Quality::Lossless, "Pages are copied".into()),
            Some(Tool::Join) => (Quality::Copied, "Encodes only if videos differ".into()),
            _ => {
                let (level, how) = quality(self.source(), to);
                (level, how.to_string())
            }
        };
        let mut parts = vec![];
        if o.quality < 100 {
            parts.push(format!("Quality {}", o.quality));
        }
        if o.side > 0 {
            parts.push(format!("{} px", o.side));
        }
        if o.fps > 0 {
            parts.push(format!("{} fps", o.fps));
        }
        if o.kbps > 0 {
            parts.push(format!("{} kbps", o.kbps));
        }
        if o.limit > 0 {
            parts.push(format!("under {} MB", o.limit));
        }
        if to.family == Family::Video && o.range.is_some_and(|r| r.0 > 0.0) {
            parts.push("exact cut, encoded again".into());
        }
        if o.dpi != 300 {
            how = format!("One image per page, {} DPI", o.dpi);
        }
        if !parts.is_empty() {
            level = Quality::Lossy;
            how = parts.join(", ");
        }
        Some((level, how))
    }

    /// The folder that receives the files, if it is known.
    pub fn out_folder(&self) -> Option<&Path> {
        match &self.settings.out_dir {
            Some(d) => Some(d),
            None => self.results.last().or(self.files.first()).and_then(|f| f.parent()),
        }
    }

    pub fn favorites(&self) -> Vec<Fmt> {
        self.settings.favorites.iter().filter_map(|id| FORMATS.iter().find(|f| f.id == id)).collect()
    }

    /// Adds finished files to the top of the recent list.
    pub fn remember(&mut self, source: &Path, made: &[PathBuf]) {
        let from = detect(source).map_or("", |f| f.name);
        for path in made.iter().take(1) {
            self.recent.retain(|r| r.path != *path);
            self.recent.insert(0, Recent { time: now(), from: from.into(), path: path.clone() });
        }
        self.recent.truncate(MAX_RECENT);
        if self.settings.on(Flag::Remember) {
            save_recent(&self.recent);
        }
    }

    /// Sets the settings of one page back to their first values.
    pub fn restore(&mut self, page: usize) {
        let first = Settings::default();
        let (flags, nums, paints): (&[Flag], &[Num], &[Paint]) = match page {
            0 => (
                &[Flag::Sidebar, Flag::Panel, Flag::AutoStart, Flag::OpenWhenDone, Flag::Sound, Flag::Remember],
                &[],
                &[],
            ),
            1 => (
                &[Flag::Borders, Flag::BlurMenus],
                &[Num::PanelOpacity, Num::Radius],
                &[Paint::Background, Paint::Accent, Paint::Text],
            ),
            2 => (
                &[],
                &[
                    Num::Background,
                    Num::ImageFit,
                    Num::ImageBlur,
                    Num::ImageDim,
                    Num::Backdrop,
                    Num::Tint,
                    Num::Pattern,
                    Num::PatternStrength,
                ],
                &[Paint::Background],
            ),
            3 => (&[], &[Num::TextSize, Num::Weight, Num::Zoom], &[]),
            5 => (&[Flag::ProgramsNote], &[], &[]),
            _ => (&[Flag::Strip, Flag::Lossless, Flag::Quiet], &[Num::Office], &[]),
        };
        flags.iter().for_each(|f| self.settings.set_flag(*f, first.on(*f)));
        nums.iter().for_each(|n| self.settings.set_num(*n, first.num(*n)));
        paints.iter().for_each(|p| self.settings.set_paint(*p, first.paint(*p)));
        match page {
            2 => self.settings.image = None,
            3 => self.settings.font.clear(),
            4 => self.settings.out_dir = None,
            _ => {}
        }
    }

    /// The font menu. The first row is the Windows font, with an empty name.
    pub fn font_rows(&self, menu: &Menu) -> Vec<&String> {
        let q = menu.query.trim().to_lowercase();
        self.fonts.iter().filter(|f| q.is_empty() || f.to_lowercase().contains(&q)).collect()
    }

    /// True if every file can become this format.
    pub fn fits(&self, dst: Fmt) -> bool {
        let sources = self.sources();
        let e = &engines_for(&self.settings);
        if let Some(tool) = self.tool {
            return tool.makes(dst) && sources.iter().all(|src| options::possible(self.tool, src, dst, e));
        }
        if sources.is_empty() {
            return FORMATS.iter().any(|src| can_convert(src, dst, e));
        }
        // A mixed selection may hold files that already have the target format. Those are skipped.
        sources.iter().all(|src| can_convert(src, dst, e) || (*src == dst && sources.len() > 1))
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
        let e = &engines_for(&self.settings);
        match kind {
            MenuKind::Source => FORMATS.iter().any(|dst| can_convert(fmt, dst, e)),
            MenuKind::Target => {
                let lossy = quality(self.source(), fmt).0 == Quality::Lossy;
                self.fits(fmt) && !(self.settings.on(Flag::Lossless) && lossy)
            }
            MenuKind::Font | MenuKind::Folder => false,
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
        self.caret = true;
        if kind == MenuKind::Folder {
            self.menu = Some(menu);
            return;
        }
        if kind == MenuKind::Font {
            menu.selected = self.fonts.iter().position(|f| *f == self.settings.font).unwrap_or(0);
            self.menu = Some(menu);
            return self.keep_visible();
        }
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
        self.menu = Some(menu);
        self.keep_visible();
    }

    /// Changes the menu, then puts the highlight and the scroll position back in range.
    pub fn edit_menu(&mut self, change: impl FnOnce(&mut Menu)) {
        let Some(mut menu) = self.menu.take() else { return };
        change(&mut menu);
        let count = match menu.kind {
            MenuKind::Font => self.font_rows(&menu).len(),
            MenuKind::Folder => FOLDER_ACTIONS.len(),
            _ => self.rows(&menu).len(),
        };
        menu.selected = menu.selected.min(count.saturating_sub(1));
        menu.scroll = menu.scroll.clamp(0.0, (count as f32 * ROW - list_area(menu.kind).h).max(0.0));
        self.menu = Some(menu);
    }

    /// Scrolls so that the highlighted row is on screen.
    pub fn keep_visible(&mut self) {
        self.edit_menu(|m| {
            let top = m.selected as f32 * ROW;
            m.scroll = m.scroll.clamp((top + ROW - list_area(m.kind).h).max(0.0), top.max(0.0));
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
        s.settings.set_flag(Flag::Lossless, true);
        s.open_menu(MenuKind::Target);
        let menu = s.menu.as_ref().unwrap();
        assert!(s.rows_of(menu, 1).iter().all(|f| f.id != "jpg"));
    }

    #[test]
    fn new_files_join_waiting_ones_and_replace_finished_ones() {
        let mut s = with(&["a.png"]);
        s.add_files(vec!["b.png".into(), "a.png".into()]);
        assert_eq!(s.files.len(), 2);
        s.marks[0] = Mark::Done;
        s.add_files(vec!["c.png".into()]);
        assert_eq!(s.files, [PathBuf::from("c.png")]);
        s.remove_file(0);
        assert!(s.files.is_empty());
    }

    #[test]
    fn restore_changes_one_page_only() {
        let mut s = with(&[]);
        s.settings.set_num(Num::Zoom, 125);
        s.settings.set_num(Num::Radius, 3);
        s.restore(1);
        assert_eq!((s.settings.num(Num::Zoom), s.settings.num(Num::Radius)), (125, 12));
    }

    #[test]
    fn equal_folder_names_show_their_parent() {
        let mut s = with(&[]);
        s.settings.folders = [r"C:\a\out", r"C:\b\out", r"D:\"].map(PathBuf::from).to_vec();
        assert_eq!(s.folder_names(), [r"a\out", r"b\out", r"D:\"]);
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!(file_size(0), "0 bytes");
        assert_eq!(file_size(1536), "1.5 KB");
        assert_eq!(file_size(217 << 30), "217 GB");
    }

    #[test]
    fn tools_keep_the_files_they_can_use() {
        let mut s = with(&["a.pdf", "b.docx", "c.png"]);
        s.set_tool(Some(Tool::Merge));
        assert!(s.files.iter().any(|f| f.ends_with("a.pdf")) && !s.files.iter().any(|f| f.ends_with("b.docx")));
        assert!(s.can_start() && s.target.is_some_and(|t| t.id == "pdf"));
        s.move_file(0, 1);
        assert_eq!(s.files, ["c.png", "a.pdf"].map(PathBuf::from));
        s.remove_file(0);
        assert!(!s.can_start());
        s.set_tool(None);
        assert!(s.target.is_none());
    }

    #[test]
    fn options_change_the_verdict() {
        let mut s = with(&["a.png"]);
        s.target = by_name("jpg");
        s.options.quality = 70;
        s.options.fps = 15;
        assert_eq!(s.verdict(), Some((Quality::Lossy, "Quality 70".into())));
        s.target = by_name("bmp");
        assert_eq!(s.verdict().unwrap().0, Quality::Lossless);
    }
}
