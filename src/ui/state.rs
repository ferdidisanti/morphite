//! What the window shows, without any drawing or Windows calls.

use super::compare;
use super::gfx::{Backdrop, Color, Rect};
use super::loader::{Shot, Want};
use super::presets::PresetDo;
use super::view::{ROW, list_area};
use crate::engine::options::{self, Axis, Control, Options, Sizes};
use crate::engine::parts::Part;
use super::editor::{Dial, Do, Editor};
use super::photo::{PhotoDo, Photos};
use super::studio::{ASCII_FLAGS, ASCII_NUMS, ASCII_PAINTS, GIF_FLAGS, GIF_NUMS, GIF_PAINTS, Studio};
use crate::engine::preview::{Facts, Pixels};
use crate::engine::merge::{self, Kind};
use crate::engine::{media, pages, studio};
use crate::engine::{engines, engines_for, find_engines};
use crate::formats::{Cat, FORMATS, Family, Fmt, Quality, can_convert, can_shrink, detect, quality, split_name};
use crate::keys::Action;
use crate::settings::{Flag, MAX_RECENT, Num, Paint, Preset, Recent, Settings, Tool, load_recent, save_recent};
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
    Tool(Tool),
    /// Compare: chooses the file of one side, and swaps both sides.
    Side(usize),
    Swap,
    /// Compare: the picture shows the differences instead of the line, and how strong they look.
    Differences(bool),
    Strength(usize),
    /// Compare: copies the color of one side, and forgets the point.
    CopyColor(usize),
    DropSpot,
    /// Shows or hides the recent files of a tool.
    Fold(Tool),
    /// Opens the large preview with its options.
    Options,
    /// Opens or closes a section of the options.
    Group(Group),
    /// Gives the options in a section their first values.
    ResetGroup(Group),
    /// Shows the file as it is (false) or as it becomes (true).
    ShowResult(bool),
    /// Takes the files of one tool off the recent list.
    ClearTool(Tool),
    /// Opens a page of the settings.
    Settings(usize),
    /// The search field of the settings, its cross, and a result.
    Find,
    FindClear,
    Found(usize),
    New,
    Recent(usize),
    /// Takes a file off the recent list.
    Forget(usize),
    OpenFolder,
    Source,
    Target,
    AddFiles,
    ClearFiles,
    File(usize),
    RemoveFile(usize),
    /// Turns a file of a merge by a quarter to the right.
    Turn(usize),
    /// Sets the options in the details back to their first values.
    ResetOptions,
    Preset(PresetDo),
    Start,
    Stop,
    Reveal,
    /// The start screens: the new format, and the size in KB that files must stay under (0 for a quality).
    Format(&'static str),
    Wish(u32),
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
    /// Lets the user type the number of a slider. The last value is true for the end of a part.
    Edit(Knob, bool),
    /// Lets the user type another name for the new file of this file.
    Rename(usize),
    /// Opens or closes the menu of the large preview.
    LookMenu(bool),
    /// Waits for the new keys of a shortcut.
    Record(Action),
    /// The picture in the large preview.
    Look,
    /// A button of the editor.
    Do(Do),
    /// A small page at the side of the large preview.
    Thumb(usize),
    /// Changes the zoom of the large preview. 0 shows the whole picture.
    LookZoom(i32),
    /// Opens or closes the large preview.
    Large(bool),
    /// Plays or stops the preview.
    Play,
    Mute,
    /// Plays the sound of the result (true) or of the original.
    Hear(bool),
    /// Goes to the next or the previous file.
    Step(i32),
    Paint(Paint, u32),
    PickPaint(Paint),
    PickImage,
    SaveBeside(Tool),
    SaveFolder(Tool),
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
    /// Sets everything back except the presets, after a second click.
    ResetAll,
    DeletePresets,
    /// A slider that cannot change anything.
    Off(Control),
    /// GIF Maker and ASCII Maker: the preview shows the file as it is.
    Original(bool),
    /// A group of effects, and a picture of the file with an effect, a filter or a preset.
    Kind(usize),
    Sample(usize),
    /// A button of Image Editor.
    Photo(PhotoDo),
    /// A tab in the options of GIF Maker, ASCII Maker or Image Editor.
    StudioTab(usize),
}

/// What a second click in the settings does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Confirm {
    Part(Part),
    Reset,
    Presets,
}

/// A section of the options, on its own card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    /// How Compress makes a file smaller.
    Method,
    /// The size, the shape and the frame rate.
    Picture,
    Sound,
    /// The part or the pages of a file.
    Part,
    Pages,
    /// The sheets of a merged PDF.
    Layout,
    /// What happens between the files of a video or a sound.
    Transitions,
    /// Chapters and metadata.
    File,
    /// The options of the drawings: their color and their look.
    InkColor,
    InkLook,
    /// The page numbers of a merged PDF, in its editor.
    Numbers,
    /// Of a clip in Video Editor: the colors of its picture. The next two are the tone and the effect of its
    /// sound.
    ClipColors,
    ClipTone,
    ClipVoice,
    /// The sections of GIF Maker, ASCII Maker and Image Editor.
    Repeat,
    Key,
    Colors,
    Smaller,
    Style,
    Trace,
    Below,
    /// The sections with the options that most people need.
    Motion,
    Frame,
    Light,
    Color,
    Detail,
    Letters,
    Shade,
    Rate,
    /// Of a clip or of the whole video or sound.
    Place,
    Loud,
    Fade,
    Tune,
    Pitch,
    Cut,
    Clean,
    Between,
    /// The hidden info in the details, which are drawn behind the full preview too.
    Hidden,
    /// The format, the quality and the size of the new files.
    Goal,
    Save,
    Facts,
    Time,
    Erase,
    Cross,
    Speed,
    Bass,
    Whole,
}

/// The options in a section that a click can set back.
#[derive(Default)]
pub struct Items {
    pub nums: Vec<Num>,
    pub flags: Vec<Flag>,
    pub paints: Vec<Paint>,
    pub controls: Vec<Control>,
}

/// A size of the frame in Image Editor: the part of the picture in percent, and both sides in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Extent {
    Part,
    Wide,
    High,
}

/// What a slider changes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Knob {
    Num(Num),
    Option(Control),
    /// The page or the second in the preview.
    Place,
    /// The zoom of the large preview.
    Zoom,
    /// The line between before and after.
    Split,
    /// The place of the enlarged picture.
    Pan,
    /// The drawing that the mouse makes.
    Ink,
    /// A number in the options of the drawings.
    Dial(Dial),
    /// The edge of the small pages.
    Pages,
    /// The edge of the options next to the large preview.
    Options,
    /// The name of the merged file. This one and the next are text, not sliders.
    Name,
    /// The pages or the seconds that the new file takes from the selected one.
    Part,
    /// The name of a preset. The number is its place in the settings.
    Preset(usize),
    /// The papers. The mouse takes one.
    Paper,
    /// A type of transition. The mouse drags it to the timeline.
    Join(usize),
    /// An effect of a picture (true) or of a sound, which the mouse can drag there too.
    Effect(bool, usize),
    /// The picture of an effect, the curve of the tones, and the place of a clip in the frame.
    Pad,
    Tones,
    Spot,
    /// The timeline of a video, and how much of the video it shows.
    Track,
    TrackZoom,
    /// The inner edge of a sidebar. True for the right one.
    Edge(bool),
    /// The user's own letters in ASCII Maker.
    Letters,
    /// The frame in Image Editor, and its size.
    Crop,
    Extent(Extent),
    /// Two numbers in one field, and a number that the mouse pulls up and down.
    Both(Num, Num),
    Lift(Num),
}

/// Where a quality is on its slider.
pub fn quality_place(quality: u32) -> f32 {
    (quality.clamp(10, 100) - 10) as f32 / 90.0
}

/// The quality at a place on the slider.
pub fn quality_at(part: f32) -> u32 {
    10 + (part.clamp(0.0, 1.0) * 90.0).round() as u32
}

/// What a tool makes that joins files into one.
pub fn tool_kind(tool: Tool) -> Option<Kind> {
    match tool {
        Tool::Pdf => Some(Kind::Pages),
        Tool::Video => Some(Kind::Video),
        Tool::Audio => Some(Kind::Audio),
        _ => None,
    }
}

/// The setting that shows a tool in the sidebar.
pub fn tool_flag(tool: Tool) -> Flag {
    match tool {
        Tool::Convert => Flag::Convert,
        Tool::Compress => Flag::Compress,
        Tool::Compare => Flag::Compare,
        Tool::Gif => Flag::Gif,
        Tool::Ascii => Flag::Ascii,
        Tool::Photo => Flag::Photo,
        Tool::Video => Flag::Video,
        Tool::Audio => Flag::Audio,
        Tool::Pdf => Flag::Pdf,
    }
}

/// The tool that opens at the start: the last one, if the settings show it.
fn start_tool(settings: &Settings) -> Tool {
    let last = super::art::TOOLS[settings.num(Num::LastTool) as usize];
    // Without any tool in the sidebar, Convert opens.
    if settings.on(tool_flag(last)) { last } else { first_tool(settings).unwrap_or(Tool::Convert) }
}

/// The first tool that the settings show.
fn first_tool(settings: &Settings) -> Option<Tool> {
    super::art::TOOLS.into_iter().find(|t| settings.on(tool_flag(*t)))
}

/// The setting that folds the recent files of a tool in the sidebar.
/// Compare makes no files, so it has no list.
pub fn fold_flag(tool: Tool) -> Option<Flag> {
    match tool {
        Tool::Convert => Some(Flag::FoldConvert),
        Tool::Compress => Some(Flag::FoldCompress),
        Tool::Compare => None,
        Tool::Gif => Some(Flag::FoldGif),
        Tool::Ascii => Some(Flag::FoldAscii),
        Tool::Photo => Some(Flag::FoldPhoto),
        Tool::Video => Some(Flag::FoldVideo),
        Tool::Audio => Some(Flag::FoldAudio),
        Tool::Pdf => Some(Flag::FoldPdf),
    }
}

/// A number that the user types next to a slider.
pub struct Edit {
    pub knob: Knob,
    /// The end of a part, not its start.
    pub end: bool,
    pub text: String,
    /// The old number is still there. The first key replaces it.
    pub fresh: bool,
}

/// Which part of the picture the large preview shows.
pub struct Lens {
    /// 1 shows the whole picture.
    pub zoom: f32,
    /// The point of the picture in the middle of the view, from 0 to 1.
    pub center: (f32, f32),
    /// Where the line between before and after is, from 0 to 1.
    pub split: f32,
    /// The space for the picture, and the picture itself, from the last paint.
    pub view: Rect,
    pub place: Rect,
    /// The visible part of the picture. The line moves inside it.
    pub shown: Rect,
}

/// A picture is never smaller than the view.
const MIN_LENS: f32 = 1.0;
pub const MAX_LENS: f32 = 16.0;
/// Only a document can get smaller than the view.
const MIN_ZOOM: f32 = 0.2;

impl Default for Lens {
    fn default() -> Self {
        Lens { zoom: 1.0, center: (0.5, 0.5), split: 0.5, view: Rect::default(), place: Rect::default(), shown: Rect::default() }
    }
}

impl Lens {
    /// Puts a picture with this shape into the view. It never leaves an empty edge while it is larger than the view.
    pub fn arrange(&mut self, view: Rect, ratio: f32) {
        let w = view.w.min(view.h * ratio) * self.zoom;
        let h = w / ratio;
        let fit = |start: f32, room: f32, size: f32, center: f32| {
            if size <= room { start + (room - size) / 2.0 } else { (start + room / 2.0 - center * size).clamp(start + room - size, start) }
        };
        let place = Rect { x: fit(view.x, view.w, w, self.center.0), y: fit(view.y, view.h, h, self.center.1), w, h };
        self.center = ((view.x + view.w / 2.0 - place.x) / w, (view.y + view.h / 2.0 - place.y) / h);
        let (x, y) = (place.x.max(view.x), place.y.max(view.y));
        let (right, bottom) = ((place.x + w).min(view.x + view.w), (place.y + h).min(view.y + view.h));
        self.shown = Rect { x, y, w: right - x, h: bottom - y };
        (self.view, self.place) = (view, place);
    }

    /// Zooms so that the picture under `at` stays there.
    pub fn zoom_to(&mut self, zoom: f32, at: Option<(f32, f32)>) {
        let zoom = zoom.clamp(MIN_LENS, MAX_LENS);
        let (v, p) = (self.view, self.place);
        let middle = (v.x + v.w / 2.0, v.y + v.h / 2.0);
        let (x, y) = at.unwrap_or(middle);
        if p.w > 0.0 && p.h > 0.0 {
            let k = zoom / self.zoom;
            let (u, w) = ((x - p.x) / p.w, (y - p.y) / p.h);
            self.center = (u + (middle.0 - x) / (p.w * k), w + (middle.1 - y) / (p.h * k));
        }
        self.zoom = zoom;
        self.arrange(v, p.w / p.h.max(1.0));
    }
}

/// Pulls a slider handle to the nearest stop. The value changes halfway between two stops.
pub fn detent(part: f32, steps: i32) -> f32 {
    let x = part.clamp(0.0, 1.0) * steps as f32;
    let stop = x.round();
    let off = (x - stop) * 2.0;
    (stop + off * off * off / 2.0) / steps as f32
}

/// Reads a typed number, or a time such as 1:02.5.
pub fn parse_number(text: &str) -> Option<f64> {
    let text = text.replace(',', ".");
    let mut sum = 0.0;
    for part in text.split(':') {
        sum = sum * 60.0 + if part.is_empty() { 0.0 } else { part.parse::<f64>().ok()? };
    }
    (text.chars().any(|c| c.is_ascii_digit())).then_some(sum)
}

/// The size of the result, before the conversion.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Expected {
    Unknown,
    Working,
    About(u64),
}

/// A picture in the right sidebar with its file and its place. `None` means that it cannot be read.
pub type Loaded = (PathBuf, f64, Option<Shot>);

/// The same picture with more pixels, and the longest side that it was asked for.
pub type Full = (PathBuf, f64, Option<Pixels>, u32);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuKind {
    Source,
    Target,
    Font,
    /// The right-click menu of a folder.
    Folder,
    Preset,
    /// The right-click menu of the editor.
    Track,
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

/// A folder that the mouse holds. `moved` is false until the mouse leaves the place of the click.
pub struct Drag {
    pub index: usize,
    pub from: (f32, f32),
    pub moved: bool,
}

/// A file of a merge that the mouse moves to another place.
pub struct TileDrag {
    pub index: usize,
    pub from: (f32, f32),
    pub at: (f32, f32),
    pub moved: bool,
    /// The file under the mouse, and true if the new place is after it.
    pub over: Option<(usize, bool)>,
}

impl TileDrag {
    /// The place in the list where the file lands, or nothing if it stays.
    pub fn slot(&self) -> Option<usize> {
        let (i, after) = self.over.filter(|_| self.moved)?;
        let slot = i + after as usize;
        (slot != self.index && slot != self.index + 1).then_some(slot)
    }
}

/// The preview while it plays.
#[derive(Default)]
pub struct Playing {
    pub place: f64,
    /// The last picture of a video.
    pub picture: Option<Pixels>,
    /// The same picture of the result.
    pub after: Option<Pixels>,
    /// The result plays too.
    pub compares: bool,
    /// The result is not ready to play on.
    pub waits: bool,
    /// How loud a sound is now. It falls slowly, so that the eye can follow.
    pub meter: crate::engine::player::Meter,
}

/// What the preview knows about the file that PDF Maker, Video Editor or Audio Editor would make.
#[derive(Default)]
pub struct Draft {
    pub place: f64,
    /// The pages of a PDF, or 0.
    pub pages: u32,
    /// The length of a video or of a sound.
    pub seconds: f64,
    /// The page or the second where each file starts.
    pub starts: Vec<f64>,
    /// The files in the order of `starts`.
    pub order: Vec<PathBuf>,
    /// The sizes of the pages in points, the places of each file on its first sheet, and the pages before they share sheets.
    pub sizes: Vec<(f32, f32)>,
    pub cells: Vec<Vec<[f32; 4]>>,
    pub content: usize,
    /// The pages of the files on each new page.
    pub puts: Vec<Vec<pages::Put>>,
    /// The loudness over time, for a sound.
    pub loud: Vec<f32>,
    pub problem: Option<String>,
}

/// A drawn page of the merged PDF. `id` is the number of the wish that drew it, `limit` its longest side.
pub struct Leaf {
    pub id: usize,
    pub limit: u32,
    pub picture: Pixels,
    /// The same for the small pages at the side.
    pub small: Pixels,
}

/// The merged PDF in the details panel or in the large preview, as a document that scrolls.
#[derive(Default)]
pub struct Scroll {
    /// Where the document is on screen, how far it is scrolled, and how far it can go.
    pub area: Rect,
    pub at: f32,
    pub room: f32,
    /// The upper edge and the height of each page.
    pub pages: Vec<(f32, f32)>,
    /// The width of the widest page.
    pub wide: f32,
    /// The space for the bar below the last page.
    pub pad: f32,
    /// The page that the counter shows.
    pub page: usize,
}

/// The space between two pages of the document.
pub const PAGE_GAP: f32 = 8.0;

/// The most pages that PDF Maker puts on a sheet.
pub const MOST_ON_SHEET: usize = 16;

/// The settings that only PDF Maker, Video Editor and Audio Editor use.
pub const MERGE_NUMS: [Num; 14] = [
    Num::PdfPaper,
    Num::PdfTurn,
    Num::PdfMargin,
    Num::PdfSheet,
    Num::PdfNumbers,
    Num::MergeFrame,
    Num::MergeShape,
    Num::MergeFill,
    Num::MergeFps,
    Num::MergeQuality,
    Num::MergeSoundJoin,
    Num::MergeSoundCross,
    Num::MergeFade,
    Num::MergeSound,
];
/// The colors that only PDF Maker, Video Editor and Audio Editor use.
pub const MERGE_PAINTS: [Paint; 2] = [Paint::Page, Paint::Bars];
pub const MERGE_FLAGS: [Flag; 5] = [
    Flag::MergeChapters,
    Flag::SoundChapters,
    Flag::MergeLevel,
    Flag::MergeMute,
    Flag::MergeTrim,
];
/// The state of one file in the list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    Waiting,
    Done,
    /// The file was already small, so there is no new one.
    Kept,
    Failed,
}

/// Facts about the last finished batch.
pub struct Last {
    pub before: u64,
    pub after: u64,
}

/// The search field of the settings.
#[derive(Default)]
pub struct Find {
    pub text: String,
    /// True after a click on the field or the first letter. It then shows the caret.
    pub on: bool,
    pub selected: usize,
    pub scroll: f32,
    /// The height of the list, from the last paint.
    pub height: f32,
    /// The group and the title of the row that the search opened.
    pub mark: Option<(&'static str, &'static str)>,
    /// True if the last key did something else, so that its letter is no search text.
    pub skip: bool,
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
    pub tool: Tool,
    /// Files that only the other tool can use. They come back with that tool.
    pub left_out: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
    pub target: Option<Fmt>,
    pub menu: Option<Menu>,
    pub status: Status,
    /// Set while files convert. Storing `true` in it cancels the work.
    pub running: Option<Arc<AtomicBool>>,
    pub results: Vec<PathBuf>,
    /// The last file that each tool saved. It stays until the list is cleared, also when the options change.
    pub saved: [Option<PathBuf>; 9],
    pub failures: Vec<String>,
    pub notes: Vec<String>,
    /// Where the two select boxes are, so that menus open next to them.
    pub anchors: (Rect, Rect),
    /// The size in KB that the user chose before the files came, or 0.
    pub wish: u32,
    pub caret: bool,
    /// The mouse rests on a button, so its name appears.
    pub tip: bool,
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
    pub find: Find,
    pub backdrop: Option<Backdrop>,
    pub fonts: Vec<String>,
    pub font_anchor: Rect,
    /// FFmpeg and LibreOffice, in the order of `Part::ALL`.
    pub tasks: [Task; 2],
    pub skipped: [bool; 2],
    /// The button in the settings that waits for a second click.
    pub confirm: Option<Confirm>,
    /// The folder of the open right-click menu, as a position in `Settings::folders`.
    pub folder_menu: usize,
    pub folder_anchor: Rect,
    pub preset_anchor: Rect,
    /// The preset that the user deleted last, and its place. It can come back while the menu is open.
    pub gone_preset: Option<(usize, Preset)>,
    pub folder_drag: Option<Drag>,
    pub tile_drag: Option<TileDrag>,
    /// Where the pictures of the files are, from the last paint.
    pub gallery_area: Rect,
    /// The name that the user gave to the merged file. Empty takes the name of the first file.
    pub name: String,
    /// The names that the user typed for new files of Convert and Compress, without their endings.
    pub names: HashMap<PathBuf, String>,
    /// The menu with the background of the large preview is open.
    pub look_menu: bool,
    /// The part and the quarter turns of the files in a merge.
    pub parts: HashMap<PathBuf, (String, i32)>,
    /// The preview of the merged file. Its picture is in `before`.
    pub draft: Option<Draft>,
    /// The drawn pages of the merged PDF.
    pub leaves: HashMap<u32, Leaf>,
    /// The pages that the last paint shows: in the details panel, and on the files.
    pub leaf_wants: [Vec<u32>; 2],
    /// Pages with more pixels, only for the large preview.
    pub sharp: HashMap<u32, Leaf>,
    /// The pages that need more pixels, with the longest side.
    pub sharp_wants: Vec<(u32, u32)>,
    pub scroll: Scroll,
    /// The menu of the fonts is for a text on a page, and the fonts that have outlines.
    pub font_for_text: bool,
    pub text_fonts: Vec<String>,
    /// The drawings on the merged PDF and their tools.
    pub editor: Editor,
    /// The preview and the strip of GIF Maker and ASCII Maker.
    pub studio: Studio,
    /// The changes of each file in Image Editor.
    pub photos: Photos,
    pub options: Options,
    /// The file that the right sidebar shows, as a position in `files`.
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
    pub panel_scroll: f32,
    pub panel_room: f32,
    /// The panel has another height now and needs a new paint.
    pub panel_changed: bool,
    /// The card that the user clicked last, and whether it is open now.
    pub card: Option<(Group, bool)>,
    /// The first card of the panel.
    pub first_card: Option<Group>,
    /// The panel that `card` belongs to: the tool, whether the preview is large, and the tab.
    pub card_place: Option<(Tool, bool, usize)>,
    /// The page or the second that the user chose for the preview.
    pub chosen_place: Option<f64>,
    pub playing: Option<Playing>,
    /// The preview plays the sound of the result and not of the original.
    pub hear_after: bool,
    /// The result has the same sound, as the player found out.
    pub same_sound: bool,
    /// For the timeline of a video: small pictures of each file, and how loud it is over time.
    pub stills: HashMap<(PathBuf, u32), Option<Pixels>>,
    /// The same for the sounds of a merge, in more detail, and what the options for their loudness and silence found.
    pub tapes: HashMap<PathBuf, crate::engine::media::tape::Wave>,
    pub ears: HashMap<PathBuf, crate::engine::media::tape::Ear>,
    /// The loudness of a sound over time, for the preview.
    pub wave: Option<(PathBuf, Vec<f32>)>,
    /// The same for the second sound of Compare.
    pub wave_after: Option<(PathBuf, Vec<f32>)>,
    /// The side of Compare that the next file takes.
    pub side: Option<usize>,
    /// The side on which a single file stands.
    pub alone: usize,
    /// The colors and the differences of Compare.
    pub eye: compare::Eye,
    pub before: Option<Loaded>,
    pub after: Option<Loaded>,
    /// Before and after, only while the user looks closely.
    pub full: [Option<Full>; 2],
    /// The large preview needs more pixels than it has.
    pub need_full: bool,
    /// The longest side of a PDF page on the screen in pixels, before and after. 0 for other files.
    pub page_sides: [u32; 2],
    /// How long the last job took.
    pub took: Option<std::time::Duration>,
    pub lens: Lens,
    pub large: bool,
    /// The slider that the mouse holds, and the place of the mouse on it from 0 to 1.
    pub held: Option<(Knob, f32)>,
    /// True while the mouse holds the second handle of a part.
    pub held_end: bool,
    /// The zoom level that takes effect when the mouse lets its slider go.
    pub next_zoom: Option<i32>,
    pub edit: Option<Edit>,
    pub recording: Option<Action>,
    /// What happened to the last changed shortcut.
    pub key_note: Option<(Action, String)>,
    pub side_scroll: f32,
    pub side_room: f32,
    /// The sidebar and the details panel as they are on screen. A narrow window has no room for both.
    pub side_w: f32,
    /// The width of the details panel.
    pub panel_w: f32,
    /// The automatic quality from the last estimate.
    pub how: Option<String>,
    pub details_shown: bool,
    pub expected: Expected,
    /// The expected size is not an estimate, because the work was done once.
    pub exact: bool,
    /// The first new file of each file in `files`.
    pub made: Vec<Option<PathBuf>>,
    /// The sizes of these new files.
    pub new_sizes: Vec<u64>,
    /// The details sidebar shows the result of the selected file instead of the file itself.
    pub show_result: bool,
    /// The expected size of one file, from the last estimate.
    pub guess_first: Option<(PathBuf, u64)>,
    /// The quality that a size limit leads to for that file, from the last estimate.
    pub guess_reached: Option<(PathBuf, String)>,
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
    pub fn new(mut settings: Settings) -> Self {
        // The changes belong to a picture that is not open anymore.
        crate::engine::photo::Edit::default().put(&mut settings);
        // Before 0.23 the list did not have the color that the user mixed for the background.
        let back = settings.paint(Paint::Preview);
        if !super::view::PREVIEWS.contains(&back) {
            settings.add_color(back, true);
        }
        State {
            recent: if settings.on(Flag::Remember) { load_recent() } else { vec![] },
            tool: start_tool(&settings),
            settings,
            left_out: vec![],
            files: vec![],
            target: None,
            menu: None,
            status: Status::Idle,
            running: None,
            results: vec![],
            saved: Default::default(),
            failures: vec![],
            notes: vec![],
            anchors: Default::default(),
            wish: 0,
            caret: true,
            tip: false,
            see_through: false,
            sizes: vec![],
            marks: vec![],
            batch: vec![],
            files_scroll: 0.0,
            last: None,
            page: None,
            page_scroll: 0.0,
            page_room: 0.0,
            find: Find::default(),
            backdrop: None,
            fonts: vec![],
            font_anchor: Rect::default(),
            tasks: Default::default(),
            skipped: [false; 2],
            confirm: None,
            folder_menu: 0,
            folder_anchor: Rect::default(),
            preset_anchor: Rect::default(),
            gone_preset: None,
            folder_drag: None,
            tile_drag: None,
            gallery_area: Rect::default(),
            name: String::new(),
            names: HashMap::new(),
            look_menu: false,
            parts: HashMap::new(),
            draft: None,
            leaves: HashMap::new(),
            leaf_wants: [vec![], vec![]],
            sharp: HashMap::new(),
            editor: Editor::default(),
            studio: Studio::default(),
            photos: Photos::default(),
            font_for_text: false,
            text_fonts: vec![],
            sharp_wants: vec![],
            scroll: Scroll::default(),
            options: Options::default(),
            selected: 0,
            show_selected: false,
            facts: HashMap::new(),
            thumbs: HashMap::new(),
            wants: vec![],
            files_room: 0.0,
            panel_area: Rect::default(),
            panel_scroll: 0.0,
            panel_room: 0.0,
            panel_changed: false,
            card: None,
            first_card: None,
            card_place: None,
            chosen_place: None,
            playing: None,
            hear_after: true,
            same_sound: false,
            stills: HashMap::new(),
            tapes: HashMap::new(),
            ears: HashMap::new(),
            wave: None,
            wave_after: None,
            side: None,
            alone: 0,
            eye: Default::default(),
            before: None,
            after: None,
            full: [None, None],
            need_full: false,
            page_sides: [0; 2],
            took: None,
            lens: Lens::default(),
            large: false,
            held: None,
            held_end: false,
            next_zoom: None,
            edit: None,
            recording: None,
            key_note: None,
            side_scroll: 0.0,
            side_room: 0.0,
            side_w: 0.0,
            panel_w: 0.0,
            how: None,
            details_shown: false,
            expected: Expected::Unknown,
            exact: false,
            made: vec![],
            new_sizes: vec![],
            show_result: true,
            guess_first: None,
            guess_reached: None,
            setup: None,
        }
    }

    /// The methods for the formats of the files, with their choices. A format with one method shows it too.
    pub fn method_rows(&self) -> Vec<MethodRow> {
        let sources = self.sources();
        let mut rows = vec![];
        // A size limit ignores the methods of pictures.
        if !self.by_size() {
            for m in METHODS.iter().take(3).filter(|m| sources.iter().any(|f| m.fits(*f))) {
                let now = (self.settings.num(m.num).max(0) as usize).min(m.choices.len() - 1);
                let picks = m.choices.iter().enumerate().map(|(i, name)| Pick {
                    name,
                    note: m.notes[i].into(),
                    hit: Hit::Set(m.num, i as i32),
                    on: i == now,
                    lossless: m.lossless(i),
                });
                rows.push(MethodRow { name: m.name, picks: picks.collect() });
            }
            for (id, name, note) in [("gif", "Fewer colors", "Follows the quality"), ("avif", "AV1", "Follows the quality")] {
                if let Some(f) = sources.iter().find(|f| f.id == id) {
                    rows.push(MethodRow { name: f.name, picks: vec![Pick::only(name, note)] });
                }
            }
        }
        // The selected video, or else the first one, decides the recommended choice.
        let pick = |family| {
            let selected = self.files.get(self.selected).filter(|f| detect(f).is_some_and(|f| f.family == family));
            selected.or_else(|| self.files.iter().find(|f| detect(f).is_some_and(|f| f.family == family)))
        };
        if let Some(path) = pick(Family::Video) {
            let hevc = self.facts.get(path).is_some_and(|f| f.rows.iter().any(|r| r.0 == "Video" && r.1 == "HEVC"));
            rows.push(MethodRow { name: "Video", picks: video_picks(detect(path).map_or("", |f| f.id), hevc, self.settings.num(Num::VideoCodec)) });
        }
        if let Some(f) = pick(Family::Audio).and_then(|p| detect(p)) {
            let name = crate::engine::media::audio_codec_name(f.id);
            rows.push(MethodRow { name: "Audio", picks: vec![Pick::only(name, &format!("The sound format of {}", f.name))] });
        }
        rows
    }

    /// True if every file keeps every pixel, so that the quality has no effect.
    pub fn all_lossless(&self) -> bool {
        let sources = self.sources();
        !sources.is_empty() && sources.iter().all(|f| crate::engine::lossless_method(&self.settings, *f))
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

    /// The folder that the open tool saves to, or nothing for the folder of the original file.
    pub fn out_dir(&self) -> &Option<PathBuf> {
        self.settings.dir(self.tool)
    }

    pub fn compress(&self) -> bool {
        self.tool == Tool::Compress
    }

    /// True in the tools that make one file from all files, also while they have none.
    pub fn merge_tool(&self) -> bool {
        tool_kind(self.tool).is_some()
    }

    pub fn pdf(&self) -> bool {
        self.tool == Tool::Pdf
    }

    /// The tools that make one file from all files in the list.
    pub fn merge(&self) -> bool {
        matches!(self.tool, Tool::Pdf | Tool::Video | Tool::Audio)
    }

    /// What such a tool makes of the files.
    pub fn merge_kind(&self) -> Option<Kind> {
        tool_kind(self.tool).filter(|_| !self.files.is_empty())
    }

    /// True if one file alone gives another PDF: it is no PDF yet, or an option changes its pages.
    pub fn new_pdf(&self) -> bool {
        let pdf = self.files.first().and_then(|f| detect(f)).is_some_and(|f| f.family == Family::Pdf);
        !pdf || self.part(0) != ("", 0) || super::merge::changed(self, Kind::Pages)
    }

    /// The usual format for a merge of this kind: the format of the first file, if Merge can write it.
    fn merge_target(&self, kind: Kind) -> Option<Fmt> {
        let targets = merge::targets(kind);
        let first = self.files.first().and_then(|f| detect(f)).filter(|f| targets.contains(f));
        first.or(targets.first().copied())
    }

    /// Moves a file one place earlier or later. PDF Maker, Video Editor and Audio Editor join the files in this order.
    pub fn move_file(&mut self, i: usize, later: bool) -> bool {
        let j = if later { i + 1 } else { i.wrapping_sub(1) };
        if i >= self.files.len() || j >= self.files.len() {
            return false;
        }
        self.move_to(i, if later { i + 2 } else { j })
    }

    /// Moves a file in front of the one at `slot`. The number of files as `slot` moves it to the end.
    pub fn move_to(&mut self, i: usize, slot: usize) -> bool {
        if self.running.is_some() || i >= self.files.len() || slot > self.files.len() || slot == i || slot == i + 1 {
            return false;
        }
        let to = if slot > i { slot - 1 } else { slot };
        if !self.editor.film.cuts.is_empty() {
            self.editor.save();
        }
        let (file, size) = (self.files.remove(i), self.sizes.remove(i));
        self.files.insert(to, file);
        self.sizes.insert(to, size);
        self.fit_cuts();
        self.selected = match self.selected {
            s if s == i => to,
            s if i < s && s <= to => s - 1,
            s if to <= s && s < i => s + 1,
            s => s,
        };
        self.outdate();
        self.show_selected = true;
        true
    }

    /// Forgets how the last job ended. A file that stayed as it is and a job that failed count too, because their text
    /// is in the place of the expected size.
    pub fn forget_result(&mut self) {
        if self.last.take().is_some() || matches!(self.status, Status::Done(_) | Status::Failed(_)) {
            self.marks.fill(Mark::Waiting);
            self.made.fill(None);
            self.results.clear();
            self.status = Status::Idle;
        }
    }

    /// Forgets the result of a merge, because the files or the options are not the same anymore.
    pub fn outdate(&mut self) {
        self.forget_result();
        self.marks.fill(Mark::Waiting);
        self.made.fill(None);
        self.new_sizes.fill(0);
        self.after = None;
        self.full[1] = None;
    }

    /// The part and the quarter turns of a file in a merge.
    pub fn part(&self, i: usize) -> (&str, i32) {
        self.files.get(i).and_then(|f| self.parts.get(f)).map_or(("", 0), |p| (p.0.as_str(), p.1))
    }

    /// The files of the merge with the wishes of the user.
    pub fn merge_items(&self) -> Vec<merge::Item> {
        if self.timed() {
            return self.film_items();
        }
        let item = |(i, f): (usize, &PathBuf)| merge::Item { path: f.clone(), part: self.part(i).0.into(), turn: self.part(i).1, papers: self.papers_of(f), turns: self.turns_of(f), ..Default::default() };
        self.files.iter().enumerate().map(item).collect()
    }

    /// The same with the drawings on them.
    pub fn drawn_items(&self) -> Vec<merge::Item> {
        let mut items = self.merge_items();
        if self.film() {
            if let Some(first) = items.first_mut() {
                first.inks = self.film_inks();
            }
            return items;
        }
        for item in &mut items {
            item.inks = self.editor.inks.iter().filter(|i| i.0 == item.path).map(|i| i.1.clone()).collect();
        }
        items
    }

    /// The expected size in words.
    pub fn about(&self, bytes: u64) -> String {
        if self.exact { file_size(bytes) } else { format!("About {}", file_size(bytes)) }
    }

    /// The name of the merged file without its ending.
    pub fn merge_name(&self) -> String {
        match (self.files.first(), self.target) {
            (Some(first), Some(to)) => merge::stem(&self.name, first, to),
            _ => self.name.clone(),
        }
    }

    /// The name of the new file that Convert or Compress makes from a file, without its ending.
    pub fn new_name(&self, i: usize) -> String {
        let Some(file) = self.files.get(i) else { return String::new() };
        if let Some(name) = self.names.get(file) {
            return name.clone();
        }
        let own = split_name(file).0;
        match self.tool {
            Tool::Compress if self.settings.on(Flag::Suffix) => own + "-small",
            Tool::Ascii => own + "-ascii",
            Tool::Photo => own + "-edited",
            _ => own,
        }
    }

    /// Takes the typed name for the new file of the selected one. An empty one brings the usual name back.
    pub fn rename(&mut self, typed: &str) {
        let Some(file) = self.files.get(self.selected).cloned() else { return };
        let to = self.to().or_else(|| detect(&file));
        self.names.remove(&file);
        let name = to.and_then(|to| merge::clean_name(typed, to));
        if let Some(name) = name.filter(|n| *n != self.new_name(self.selected)) {
            self.names.insert(file, name);
        }
    }

    /// The name that a file has on screen: its own one, or the one that the user typed for the new file.
    pub fn shown_name(&self, i: usize) -> String {
        let Some(file) = self.files.get(i) else { return String::new() };
        let own = file.file_name().unwrap_or_default().to_string_lossy();
        match self.names.get(file).filter(|_| !self.merge() && !self.compare()) {
            Some(name) => match if self.compress() { detect(file) } else { self.to() } {
                Some(to) => format!("{name}.{}", to.exts[0]),
                None => name.clone(),
            },
            None => own.into_owned(),
        }
    }

    /// Takes the typed part for the selected file, or says what is wrong with it.
    pub fn set_part(&mut self, text: &str) -> Result<(), String> {
        let Some(file) = self.files.get(self.selected).cloned() else { return Ok(()) };
        let text = text.trim();
        let facts = self.current_facts();
        if self.merge_kind() == Some(Kind::Pages) {
            // Without a known number of pages, only the form of the text can be checked.
            pages::pick(text, facts.map(|f| f.pages as usize).filter(|p| *p > 0).unwrap_or(99_999))?;
        } else {
            media::time_part(text, facts.map_or(0.0, |f| f.seconds)).map(|_| ()).or_else(|e| if text.is_empty() { Ok(()) } else { Err(e) })?;
        }
        self.parts.entry(file).or_default().0 = text.into();
        self.outdate();
        Ok(())
    }

    /// The numbers of pages that a sheet can have: 1 and the even numbers that these files can fill.
    pub fn sheet_stops(&self) -> Vec<usize> {
        let own = |(i, f): (usize, &PathBuf)| {
            let pages = self.facts.get(f).map_or(1, |f| f.pages.max(1) as usize);
            pages::pick(self.part(i).0, pages).map_or(1, |p| p.len())
        };
        // The preview knows the pages of documents that are no PDFs.
        let known = self.draft.as_ref().filter(|d| d.content > 0 && d.order == self.files).map(|d| d.content);
        let total = known.unwrap_or_else(|| self.files.iter().enumerate().map(own).sum());
        let most = pages::full_sheet(total).min(MOST_ON_SHEET);
        std::iter::once(1).chain((2..=most).step_by(2)).collect()
    }

    /// The pages on a sheet, which cannot be more than the files fill.
    pub fn sheet(&self) -> usize {
        pages::full_sheet(self.settings.num(Num::PdfSheet) as usize).min(self.sheet_stops().last().copied().unwrap_or(1))
    }

    /// Scrolls the document in the details panel.
    pub fn scroll_pages(&mut self, by: f32) {
        self.scroll_to(self.scroll.at + by);
    }

    /// True while the document is on screen.
    pub fn scrolls(&self) -> bool {
        self.scroll.area.w > 0.0
    }

    /// The zoom in percent. For a document, 100 shows a page in its real size.
    pub fn shown_zoom(&self) -> f32 {
        let size = self.draft.as_ref().and_then(|d| d.sizes.get(self.scroll.page));
        match (size, self.scroll.pages.get(self.scroll.page)) {
            (Some((_, h)), Some((_, shown))) if self.scrolls() => shown / (h * 96.0 / 72.0).max(1.0) * 100.0,
            _ => self.lens.zoom * 100.0,
        }
    }

    /// Changes the zoom of the large preview. The point under `at` stays there, or else the middle.
    pub fn zoom_look(&mut self, zoom: f32, at: Option<(f32, f32)>) {
        if !self.scrolls() {
            return self.lens.zoom_to(zoom, at);
        }
        let (doc, lens) = (&mut self.scroll, &mut self.lens);
        let k = zoom.clamp(MIN_ZOOM, MAX_LENS) / lens.zoom;
        lens.zoom *= k;
        let middle = (doc.area.x + doc.area.w / 2.0, doc.area.y + doc.area.h / 2.0);
        let (x, y) = at.unwrap_or(middle);
        let point = lens.center.0 + (x - middle.0) / doc.wide.max(1.0);
        doc.wide *= k;
        lens.center.0 = point - (x - middle.0) / doc.wide.max(1.0);
        // The space between the pages keeps its height.
        let below = doc.at + y - doc.area.y;
        let i = doc.pages.iter().rposition(|p| p.0 <= below).unwrap_or(0);
        let part = doc.pages.get(i).map_or(0.0, |(top, h)| ((below - top) / h.max(1.0)).min(1.0));
        let mut top = PAGE_GAP;
        for p in &mut doc.pages {
            *p = (top, p.1 * k);
            top += p.1 + PAGE_GAP;
        }
        doc.room = (top + doc.pad - doc.area.h).max(0.0);
        let goal = doc.pages.get(i).map_or(0.0, |(top, h)| top + part * h);
        self.scroll_to(goal - (y - self.scroll.area.y));
    }

    pub fn scroll_to(&mut self, at: f32) {
        let at = at.clamp(0.0, self.scroll.room);
        let pages = &self.scroll.pages;
        let i = pages.iter().rposition(|p| p.0 <= at).unwrap_or(0);
        if let Some((top, h)) = pages.get(i) {
            self.scroll.at = at;
            // The place stays on the same part of the page when an option changes the sizes.
            self.chosen_place = Some(i as f64 + ((at - top) / h.max(1.0)).clamp(0.0, 0.999) as f64);
        }
    }

    /// The number of pages or the seconds of the new file, once all files are read.
    pub fn merged_length(&self) -> Option<f64> {
        if self.timed() {
            return self.tracks().map(|t| t.1);
        }
        if let Some(d) = self.draft.as_ref().filter(|d| d.problem.is_none()) {
            return Some(if d.pages > 0 { d.pages as f64 } else { d.seconds });
        }
        let facts = self.files.iter().map(|f| self.facts.get(f)).collect::<Option<Vec<_>>>()?;
        let set = &self.settings;
        if self.merge_kind()? == Kind::Pages {
            let count = |(i, f): (usize, &&Facts)| pages::pick(self.part(i).0, f.pages.max(1) as usize).map_or(0, |p| p.len());
            let counts: Vec<usize> = facts.iter().enumerate().map(count).collect();
            let layout = pages::Layout { sheet: self.sheet(), ..pages::Layout::new(set) };
            return Some(counts.iter().sum::<usize>().div_ceil(layout.sheet) as f64);
        }
        let length = |(i, f): (usize, &&Facts)| media::time_part(self.part(i).0, f.seconds).map_or(0.0, |(a, b)| b - a);
        Some(facts.iter().enumerate().map(length).sum())
    }

    /// True if Compress aims at a file size, not at a quality.
    pub fn by_size(&self) -> bool {
        if self.compress() {
            return self.settings.num(Num::CompressBy) == 1;
        }
        self.settings.num(Num::ConvertBy) == 1 && self.bar_reason(Control::Limit).is_none()
    }

    /// Why the quality or the size in the bar of Convert has no effect, or nothing if it works.
    pub fn bar_reason(&self, control: Control) -> Option<String> {
        let sliders = self.sliders();
        match sliders.iter().find(|s| s.0 == control) {
            Some((_, reason)) => reason.clone(),
            None if sliders.iter().any(|s| s.0 == Control::Kbps) => Some("Sound follows the bit rate in the options".into()),
            None => Some("There is nothing to set for this format".into()),
        }
    }

    /// True if Convert shows the quality and the size in a second line of the bar. Before the files and the
    /// format are known, the line is there so that the user can set it first.
    pub fn bar_options(&self) -> bool {
        self.tool == Tool::Convert && (self.convert_open() || self.sliders().iter().any(|s| matches!(s.0, Control::Quality | Control::Limit)))
    }

    /// True if Convert has no files or no format yet.
    pub fn convert_open(&self) -> bool {
        self.files.is_empty() || self.target.is_none()
    }

    /// The format of the new file for the selected file.
    pub fn to(&self) -> Option<Fmt> {
        if self.studio() {
            return self.studio_to();
        }
        if self.compress() { self.files.get(self.selected).and_then(|f| detect(f)) } else { self.target }
    }

    /// The size that compressed files must stay under, in KB. Until the user chooses one, it is about half of the largest file.
    pub fn goal(&self) -> u32 {
        if self.options.goal > 0 {
            return self.options.goal;
        }
        let half = self.sizes.iter().max().map_or(0, |s| (s / 2000) as u32);
        let stops = self.stops(Control::Goal);
        stops.iter().rev().find(|s| **s <= half).or(stops.first()).copied().unwrap_or(1000)
    }

    /// The tool to open after the settings hid the open one. A tool with files stays until the user opens another.
    pub fn next_tool(&self) -> Option<Tool> {
        let hidden = !self.settings.on(tool_flag(self.tool));
        first_tool(&self.settings).filter(|_| hidden && self.running.is_none() && self.files.is_empty() && self.left_out.is_empty())
    }

    /// Opens the other tool. The files stay, if it can use them.
    pub fn set_tool(&mut self, tool: Tool) {
        self.swap_drawings(tool);
        self.tool = tool;
        self.settings.set_num(Num::LastTool, tool as i32);
        let mut all = std::mem::take(&mut self.files);
        all.append(&mut self.left_out);
        let (mut good, mut other): (Vec<_>, Vec<_>) = all.into_iter().partition(|f| self.accepts(f));
        if tool == Tool::Compare
            && let Some(kind) = good.first().and_then(|f| compare::pair_of(f))
        {
            // The other files wait for the other tools.
            let mut free = 2;
            let (stay, wait): (Vec<_>, Vec<_>) = good.into_iter().partition(|f| {
                let stays = free > 0 && compare::pair_of(f) == Some(kind);
                free -= stays as i32;
                stays
            });
            good = stay;
            other.extend(wait);
        }
        self.options = Options::default();
        self.set_files(good);
        if !other.is_empty() {
            let why = match tool {
                Tool::Convert => "cannot be converted",
                Tool::Compress => "cannot get smaller in the same format",
                Tool::Gif | Tool::Ascii => "are no pictures or videos",
                Tool::Photo => "are no pictures",
                Tool::Pdf => "cannot become pages of a PDF",
                Tool::Video => "are no videos",
                Tool::Audio => "are no sounds",
                Tool::Compare => {
                    let n = other.len();
                    self.status = Status::Failed(format!("{n} file{} left out. {}", if n == 1 { "" } else { "s" }, compare::KINDS));
                    self.left_out = other;
                    return;
                }
            };
            self.status = Status::Failed(match other.len() {
                1 => format!("1 file left out, because it {}", why.replace("are no pictures or videos", "is no picture or video").replace("are no pictures", "is no picture").replace("are no videos", "is no video").replace("are no sounds", "is no sound")),
                n => format!("{n} files left out, because they {why}"),
            });
        }
        self.left_out = other;
    }

    /// True if the open tool can do something with this file.
    fn accepts(&self, file: &Path) -> bool {
        let e = &engines_for(&self.settings);
        detect(file).is_some_and(|src| match self.tool {
            Tool::Convert => FORMATS.iter().any(|dst| can_convert(src, dst, e)),
            Tool::Compress => can_shrink(src, e),
            Tool::Pdf | Tool::Video | Tool::Audio => merge::kind(src, e) == tool_kind(self.tool),
            Tool::Gif | Tool::Ascii => studio::fits(src, e.ffmpeg),
            Tool::Photo => src.family == Family::Image,
            Tool::Compare => compare::pair(src).is_some(),
        })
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
        let enough = if self.merge() { self.files.len() >= 2 || self.files.len() == 1 && self.edited() } else { !self.files.is_empty() };
        let ready = match self.tool {
            Tool::Compress | Tool::Gif | Tool::Ascii | Tool::Photo => true,
            Tool::Compare => false,
            Tool::Convert | Tool::Pdf | Tool::Video | Tool::Audio => self.target.is_some(),
        };
        self.running.is_none() && enough && ready
    }

    /// Replaces the files. Returns false if no file can be converted.
    pub fn set_files(&mut self, files: Vec<PathBuf>) -> bool {
        let given = files.len();
        self.files = files.into_iter().filter(|f| self.accepts(f)).collect();
        // Merge joins one kind of file. The first file decides which.
        let mut other_kind = 0;
        if let Some(kind) = self.merge().then(|| self.merge_kind()).flatten() {
            let e = engines_for(&self.settings);
            let before = self.files.len();
            self.files.retain(|f| detect(f).and_then(|f| merge::kind(f, &e)) == Some(kind));
            other_kind = before - self.files.len();
        }
        if self.compare() {
            let kind = self.files.first().and_then(|f| compare::pair_of(f));
            self.files.retain(|f| compare::pair_of(f) == kind);
            self.files.truncate(2);
        }
        self.alone = 0;
        self.eye = Default::default();
        self.left_out.clear();
        self.sizes = self.files.iter().map(|f| std::fs::metadata(f).map_or(0, |m| m.len())).collect();
        self.marks = vec![Mark::Waiting; self.files.len()];
        self.made = vec![None; self.files.len()];
        if self.paired() {
            self.made[0] = Some(self.files[1].clone());
        }
        self.new_sizes = vec![0; self.files.len()];
        self.show_result = true;
        self.guess_first = None;
        self.guess_reached = None;
        self.names.retain(|p, _| self.files.contains(p));
        self.facts.retain(|p, _| self.files.contains(p));
        self.parts.retain(|p, _| self.files.contains(p));
        self.finish_text();
        // Image Editor and GIF Maker keep the drawings with the other changes of a file.
        if !self.sketches() {
            self.editor.inks.retain(|i| self.files.contains(&i.0));
        }
        self.photos.others.retain(|i| self.files.contains(&i.0));
        self.editor.papers.retain(|p| self.files.contains(&p.0));
        self.editor.turns.retain(|t| self.files.contains(&t.0));
        self.fit_cuts();
        self.editor.forget();
        if self.files.is_empty() {
            self.name.clear();
        }
        self.thumbs.retain(|p, _| self.files.contains(p));
        self.stills.retain(|p, _| self.files.contains(&p.0));
        self.tapes.retain(|p, _| self.files.contains(p));
        self.ears.retain(|p, _| self.files.contains(p));
        self.files_scroll = 0.0;
        self.options.range = None;
        self.options.goal = if self.compress() { self.wish } else { 0 };
        self.select(0);
        self.last = None;
        self.results.clear();
        let skipped = given - self.files.len();
        let kind = self.merge_kind();
        self.status = match (self.files.is_empty(), skipped) {
            (_, 0) => Status::Idle,
            (false, n) if self.compare() => Status::Failed(format!("{n} file{} left out. {}", if n == 1 { "" } else { "s" }, compare::KINDS)),
            (false, n) if n == other_kind && n > 0 => {
                let kind = kind.map_or("", |k| k.name());
                Status::Failed(format!("{n} file{} left out, because Merge joins {kind} here", if n == 1 { "" } else { "s" }))
            }
            (true, _) if self.compress() => {
                Status::Failed("These files cannot get smaller in the same format. Use Convert for them".into())
            }
            (true, 1) => Status::Failed("This file type is not supported".into()),
            (true, _) => Status::Failed("These file types are not supported".into()),
            (false, n) => Status::Failed(format!("{n} unsupported file{} left out", if n == 1 { "" } else { "s" })),
        };
        if (self.tool == Tool::Convert || self.merge()) && self.target.is_some_and(|t| !self.fits(t)) {
            self.target = None;
        }
        if let Some(kind) = kind.filter(|_| self.merge() && self.target.is_none()) {
            self.target = self.merge_target(kind);
        }
        !self.files.is_empty()
    }

    /// Adds files to the list. After a finished batch, the new files replace the old ones.
    pub fn add_files(&mut self, files: Vec<PathBuf>) -> bool {
        let side = self.side.take();
        if self.compare() {
            let alone = match self.files.len() {
                0 => side.unwrap_or(0),
                _ => self.alone,
            };
            return match compare::join(&self.files, files, side, alone) {
                Ok(all) => {
                    let any = self.set_files(all);
                    self.alone = if self.files.len() == 1 { alone } else { 0 };
                    any
                }
                Err(why) => {
                    self.status = Status::Failed(why.into());
                    false
                }
            };
        }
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

    pub fn select(&mut self, i: usize) {
        // The right file of Compare only stands next to the left one.
        self.selected = if self.compare() { 0 } else { i };
        self.chosen_place = None;
        // The preview of a merge stays until the new one is ready.
        if !self.merge() || self.files.is_empty() || self.before.as_ref().is_some_and(|b| !b.0.as_os_str().is_empty()) {
            self.before = None;
            self.draft = None;
            self.leaves.clear();
            self.sharp.clear();
        }
        self.after = None;
        self.full = [None, None];
        self.studio.forget();
        self.follow_photo();
        self.lens.zoom = 1.0;
        if self.files.is_empty() {
            self.large = false;
        }
    }

    /// The sliders of the right sidebar. One that cannot change anything comes with the reason.
    pub fn sliders(&self) -> Vec<(Control, Option<String>)> {
        if self.studio() {
            // Only the part goes through these options. The others are settings.
            return if self.tool == Tool::Ascii && self.files.len() == 1 && self.moves() { vec![(Control::Range, None)] } else { vec![] };
        }
        if self.merge() || self.compare() {
            return vec![];
        }
        if self.compress() {
            let has = |family| self.sources().iter().any(|f| f.family == family);
            let (image, video) = (has(Family::Image), has(Family::Video));
            let mixed = "Pictures and videos count their size differently. Compress them one after the other";
            let side = (image || video).then(|| (Control::Side, (image && video).then(|| mixed.into())));
            return side.into_iter().chain(video.then_some((Control::Fps, None))).chain(video.then_some((Control::Kbps, None))).collect();
        }
        let Some(to) = self.target.filter(|_| !self.files.is_empty()) else { return vec![] };
        let from = self.files.first().and_then(|f| detect(f));
        let mut list = options::sliders(from, to, &engines_for(&self.settings));
        // A part has a meaning for one file only.
        if self.files.len() > 1 {
            list.iter_mut().filter(|s| s.0 == Control::Range && s.1.is_none()).for_each(|s| {
                s.1 = Some("A part can be chosen for one file at a time".into());
            });
        }
        list
    }

    /// The options that change something.
    pub fn controls(&self) -> Vec<Control> {
        self.sliders().into_iter().filter(|s| s.1.is_none()).map(|s| s.0).collect()
    }

    /// The options that have an effect now.
    pub fn active_options(&self) -> Options {
        let mut o = options::only(&self.options, &self.controls());
        o.axis = self.axis();
        if !self.compress() {
            // The bar of Convert sets either the quality or the size, never both.
            o.limit = 0;
            o.goal = 0;
        }
        if self.by_size() {
            o.goal = self.goal();
            o.quality = 0;
        } else if self.compress() {
            // Here 100 means quality 100. The slider of Convert keeps the original instead.
            o.quality = self.settings.num(Num::Quality) as u32;
        }
        o
    }

    pub fn current_facts(&self) -> Option<&Facts> {
        self.facts.get(self.files.get(self.selected)?)
    }

    /// True if the part is counted in pages instead of seconds.
    pub fn in_pages(&self) -> bool {
        if self.merge() {
            return self.merge_kind() == Some(Kind::Pages);
        }
        self.current_facts().is_some_and(|f| f.pages > 0)
    }

    /// The first and the last page, or the start and the end in seconds.
    pub fn range_ends(&self) -> (f64, f64) {
        if self.studio() {
            return (0.0, self.studio_length());
        }
        if self.merge() {
            if let Some((_, end)) = self.timed().then(|| self.tracks()).flatten() {
                return (0.0, end);
            }
            return self.draft.as_ref().map_or((0.0, 0.0), |d| if d.pages > 0 { (1.0, d.pages as f64) } else { (0.0, d.seconds) });
        }
        if let Some((seconds, pages)) = self.pair_lengths() {
            return if pages > 0 { (1.0, pages as f64) } else { (0.0, seconds) };
        }
        self.current_facts().map_or((0.0, 0.0), |f| if f.pages > 0 { (1.0, f.pages as f64) } else { (0.0, f.seconds) })
    }

    /// The seconds that the preview can play, or 0.
    pub fn play_length(&self) -> f64 {
        if self.studio() || self.in_pages() {
            return 0.0;
        }
        let seconds = if let Some((_, end)) = self.timed().then(|| self.tracks()).flatten() {
            end
        } else if self.merge() {
            self.draft.as_ref().filter(|d| d.problem.is_none()).map_or(0.0, |d| d.seconds)
        } else if let Some((seconds, _)) = self.pair_lengths() {
            // Without a film on the left there is nothing to play.
            if self.current_facts().is_some_and(|f| f.seconds > 0.0) { seconds } else { 0.0 }
        } else {
            self.current_facts().map_or(0.0, |f| f.seconds)
        };
        if seconds > 0.2 { seconds } else { 0.0 }
    }

    /// The selected file is a sound, or Audio Editor is open.
    pub fn sounds(&self) -> bool {
        let sound = |f: &PathBuf| detect(f).is_some_and(|f| f.cat == Cat::Audio);
        if self.merge() { self.merge_kind() == Some(Kind::Audio) } else { self.files.get(self.selected).is_some_and(sound) }
    }

    /// True if the preview can play the sound of the original and of the result.
    pub fn compares_sound(&self) -> bool {
        let media = |f: &Fmt| matches!(f.family, Family::Video | Family::Audio);
        let sound = self.current_facts().is_some_and(|f| f.rows.iter().any(|r| r.0 == "Audio"));
        if self.merge() || self.play_length() <= 0.0 || !sound {
            return false;
        }
        if let Some(made) = self.made.get(self.selected).cloned().flatten() {
            return detect(&made).is_some_and(|f| media(&f));
        }
        let from = self.files.get(self.selected).and_then(|f| detect(f)).filter(media);
        let to = self.to().filter(|t| media(t) && !matches!(t.id, "wav" | "flac" | "aiff"));
        self.last.is_none() && from.is_some() && to.is_some() && self.how.as_deref() != Some("Copied") && (self.compress() || from != to)
    }

    /// Opens a card and closes the others, or closes it.
    pub fn fold_card(&mut self, group: Group) {
        self.card = Some((group, !self.open(group)));
    }

    /// Another panel starts with its first card.
    pub fn place_cards(&mut self) {
        let tab = if self.studio() { self.studio_tabs().1 } else { self.editor.film.tab };
        let place = (self.tool, self.large, tab);
        if self.card_place != Some(place) {
            (self.card_place, self.card) = (Some(place), None);
        }
    }

    /// One card of a panel is open at a time, and the first one is until the user clicks another.
    pub fn open(&self, group: Group) -> bool {
        self.card.map_or(self.first_card == Some(group), |(one, open)| open && one == group)
    }

    /// The options in a section.
    fn group_items(&self, group: Group) -> Items {
        if self.studio() {
            return super::studio::items(self, group);
        }
        if self.merge() {
            return super::editor::items(self, group);
        }
        let (controls, nums) = self.own_changes();
        let own = match group {
            Group::Picture => &[Control::Side, Control::Fps, Control::Dpi][..],
            Group::Sound => &[Control::Kbps],
            Group::Part => &[Control::Range],
            _ => &[],
        };
        Items { nums: if group == Group::Method { nums } else { vec![] }, controls: controls.into_iter().filter(|c| own.contains(c)).collect(), ..Default::default() }
    }

    /// True if an option in the section has another value than at first.
    pub fn group_changed(&self, group: Group) -> bool {
        let (items, set) = (self.group_items(group), &self.settings);
        let first = Settings::default();
        // The controls are only the ones that have changed.
        !items.controls.is_empty()
            || items.nums.iter().any(|n| set.num(*n) != first.num(*n))
            || items.flags.iter().any(|f| set.on(*f) != f.first())
            || items.paints.iter().any(|p| set.paint(*p) != p.first())
    }

    /// Gives the options in the section their first values.
    pub fn reset_group(&mut self, group: Group) {
        let first = Settings::default();
        // An option can hide others, and they come back into view with it.
        while self.group_changed(group) {
            let items = self.group_items(group);
            items.nums.iter().for_each(|n| self.settings.set_num(*n, first.num(*n)));
            items.flags.iter().for_each(|f| self.settings.set_flag(*f, f.first()));
            items.paints.iter().for_each(|p| self.settings.set_paint(*p, p.first()));
            self.reset_controls(items.controls);
        }
        if self.merge() {
            self.outdate();
        }
    }

    fn reset_controls(&mut self, controls: Vec<Control>) {
        let first = Options::default();
        for control in controls {
            match control {
                Control::Range => self.options.range = None,
                _ => self.options.set(control, first.get(control)),
            }
        }
    }

    /// The options of Convert and Compress on screen that have another value than at first.
    fn own_changes(&self) -> (Vec<Control>, Vec<Num>) {
        let first = Options::default();
        let list = [Control::Side, Control::Fps, Control::Dpi, Control::Kbps, Control::Range];
        let changed = |c: &Control| if *c == Control::Range { self.options.range.is_some() } else { self.value(*c) != first.get(*c) };
        let controls = self.controls().into_iter().filter(|c| list.contains(c) && changed(c)).collect();
        let methods = if self.compress() { self.method_rows() } else { vec![] };
        let start = Settings::default();
        let nums = methods.iter().filter_map(|m| match m.picks.first()?.hit {
            Hit::Set(num, _) if self.settings.num(num) != start.num(num) => Some(num),
            _ => None,
        });
        (controls, nums.collect())
    }

    /// True if an option in the details has another value than at first.
    pub fn options_changed(&self) -> bool {
        if self.studio() {
            return !self.files.is_empty() && self.studio_changed();
        }
        if self.merge() {
            return self.merge_kind().is_some_and(|k| super::merge::changed(self, k));
        }
        let (controls, nums) = self.own_changes();
        !self.files.is_empty() && !(controls.is_empty() && nums.is_empty())
    }

    /// Sets the options in the details back to their first values. The bar and the metadata keep theirs.
    pub fn reset_options(&mut self) {
        if self.merge() {
            super::merge::reset(self);
            return self.outdate();
        }
        if self.studio() {
            return self.reset_studio();
        }
        let (controls, nums) = self.own_changes();
        let start = Settings::default();
        self.reset_controls(controls);
        for num in nums {
            self.settings.set_num(num, start.num(num));
        }
    }

    /// The paper of a merged PDF.
    pub fn paper_color(&self) -> Color {
        Color::rgb(self.settings.paint(Paint::Page))
    }

    /// The volume of the preview, from 0 to 100.
    pub fn volume(&self) -> u32 {
        if self.settings.on(Flag::Muted) { 0 } else { self.settings.num(Num::Volume) as u32 }
    }

    /// The stops of a slider whose setting has no even steps.
    pub fn num_stops(&self, num: Num) -> Option<Vec<i32>> {
        Some(match num {
            Num::PdfSheet => self.sheet_stops().into_iter().map(|n| n as i32).collect(),
            Num::MergeFrame => media::FRAMES.iter().skip(super::merge::WORDS).map(|f| f.0).collect(),
            Num::MergeFps => media::RATES.iter().skip(super::merge::WORDS).map(|r| r.0).collect(),
            _ => return super::studio::stops(num),
        })
    }

    /// The width, the height and the frame rate of the merged video, as soon as all files are known.
    pub fn merged_frame(&self) -> Option<((u32, u32), f64)> {
        let known = |(i, f): (usize, &PathBuf)| {
            let f = self.facts.get(f).filter(|f| f.size.0 > 0)?;
            let (w, h) = f.size;
            // The first clip of a file stands for it.
            let turn = self.part(i).1 + self.editor.film.cuts.iter().find(|c| c.file == self.files[i]).map_or(0, |c| c.turn);
            Some((if turn % 2 == 0 { (w, h) } else { (h, w) }, f.fps))
        };
        let all: Vec<_> = self.files.iter().enumerate().map(known).collect::<Option<_>>()?;
        let sizes: Vec<_> = all.iter().map(|a| a.0).collect();
        all.first()?;
        let fps = media::chosen_fps(all.iter().map(|a| a.1), self.settings.num(Num::MergeFps));
        Some((media::frame_size(&sizes, self.settings.num(Num::MergeFrame), self.settings.num(Num::MergeShape)), fps))
    }

    /// What the bar below the large preview says about the file: the format, the width and the height, and the size. The
    /// tools that make a file from others show the new one. After a job in Convert or Compress, `both` adds the new values.
    pub fn summary(&self, both: bool) -> [Option<String>; 3] {
        let sides = |w: usize, h: usize| (w > 0 && h > 0).then(|| format!("{w} x {h}"));
        let name = |path: &PathBuf| detect(path).map(|f| f.name.to_string());
        let Some(file) = self.files.get(self.selected) else { return [None, None, None] };
        let size = self.sizes.get(self.selected).map(|b| file_size(*b));
        let made = self.made.get(self.selected).and_then(|m| m.as_ref());
        let new_size = made.and_then(|_| self.new_sizes.get(self.selected)).filter(|b| **b > 0).map(|b| file_size(*b));
        let expected = match self.expected {
            Expected::About(bytes) => Some(self.about(bytes)),
            Expected::Working => Some("...".into()),
            Expected::Unknown => None,
        };
        if self.studio() {
            let now = self.stage();
            if self.studio.original {
                return [name(file), now.and_then(|n| sides(n.from.0, n.from.1)), size];
            }
            let pixels = now.and_then(|n| {
                // The frame of Image Editor changes it at once.
                let (w, h) = if self.photo() { crate::engine::photo::new_size(&self.settings, self.photos.crop.0, n.from) } else { n.size };
                sides(w, h)
            });
            // The expected size is the one of all files together.
            let own = self.guess_first.as_ref().filter(|g| &g.0 == file && g.1 > 0 && self.expected != Expected::Working).map(|g| file_size(g.1));
            let waits = self.files.len() == 1 || self.expected == Expected::Working;
            return [self.studio_to().map(|f| f.name.into()), pixels, new_size.or(own).or(expected.filter(|_| waits))];
        }
        if self.merge() {
            let frame = self.merged_frame().filter(|_| self.film() && !self.tape()).and_then(|((w, h), _)| sides(w as usize, h as usize));
            // One file without changes is still the same file.
            let same = size.filter(|_| self.files.len() == 1 && !self.edited());
            return [self.target.map(|f| f.name.into()), frame, self.last.as_ref().map(|l| file_size(l.after)).or(same).or(expected)];
        }
        let of = |f: &PathBuf| self.facts.get(f).and_then(|f| sides(f.size.0 as usize, f.size.1 as usize));
        let change = |old: Option<String>, new: Option<String>| {
            let old = old?;
            Some(new.filter(|n| both && *n != old).map_or(old.clone(), |n| format!("{old} to {n}")))
        };
        [change(name(file), made.and_then(name)), change(of(file), made.and_then(of)), change(size, new_size)]
    }

    /// The page (from 0) or the second that the preview shows.
    pub fn place(&self) -> f64 {
        if let Some(p) = &self.playing {
            return p.place;
        }
        if self.gif() {
            return self.gif_second(self.studio_place());
        }
        if self.merge() {
            let place = self.chosen_place.or(self.draft.as_ref().map(|d| d.place)).unwrap_or(0.0);
            // While the document scrolls, the place can be inside a page.
            return match self.in_pages() {
                true if self.scrolls() => self.scroll.page as f64,
                true => place.floor(),
                false => place,
            };
        }
        let Some(f) = self.current_facts() else { return 0.0 };
        self.chosen_place.unwrap_or(if f.pages == 0 && f.ratio > 0.0 { (f.seconds / 2.0).min(1.0) } else { 0.0 })
    }

    /// The same place in the new file.
    pub fn place_after(&self) -> f64 {
        if let Some([_, b]) = self.pair_facts() {
            return if b.pages > 0 { self.place() } else { self.place().min(b.seconds - 0.1).max(0.0) };
        }
        let made = self.made.get(self.selected).and_then(|m| detect(m.as_ref()?));
        match made.map(|f| f.family) {
            Some(Family::Pdf | Family::Video) => {
                if self.in_pages() {
                    return self.place();
                }
                let o = self.active_options();
                let (start, end) = o.range.unwrap_or((0.0, f64::MAX));
                // The last frame starts a little before the end.
                let frame = 1.0 / f64::from(if o.fps > 0 { o.fps } else { 10 });
                (self.place().min(end - frame - 0.05) - start).max(0.0)
            }
            _ => 0.0,
        }
    }

    /// True if there is a picture of the result, or if one is on its way.
    pub fn can_compare(&self) -> bool {
        // The preview of an editor shows the new file alone, and the makers have their own preview.
        if self.merge() || self.studio() {
            return false;
        }
        if self.compare() {
            return self.paired() && !self.sounds();
        }
        let image = |f: Option<Fmt>| f.is_some_and(|f| f.family == Family::Image);
        let from = self.files.get(self.selected).and_then(|f| detect(f));
        let done = self.made.get(self.selected).and_then(|m| detect(m.as_ref()?));
        let video = |f: Option<Fmt>| f.is_some_and(|f| f.family == Family::Video);
        let page = |f: Option<Fmt>| f.is_some_and(|f| f.family == Family::Pdf);
        let pages = image(from) && page(self.to()) || page(from) && image(self.to());
        let alike = image(from) && image(self.to()) || pages || video(from) && video(self.to()) && self.how.as_deref() != Some("Copied");
        let waits = self.last.is_none() && alike && !self.merge() && (self.compress() || from != self.target);
        waits && self.expected != Expected::Unknown || done.is_some_and(|f| f.cat != Cat::Audio && super::gallery::has_picture(f))
    }

    /// The side that the size slider limits.
    pub fn axis(&self) -> Axis {
        if self.settings.num(Num::SideBy) == 1 { Axis::Height } else { Axis::Width }
    }

    /// The sizes that the size slider offers.
    pub fn sizes(&self) -> Sizes {
        match self.axis() {
            _ if self.by_longest() => Sizes::Picture,
            Axis::Height => Sizes::VideoHeight,
            _ => Sizes::VideoWidth,
        }
    }

    /// True if the size slider offers the sizes of pictures. A video gets the sizes of screens.
    pub fn by_longest(&self) -> bool {
        let image = |f: Option<Fmt>| f.is_some_and(|f| f.family == Family::Image);
        if self.compress() {
            return image(self.to());
        }
        image(self.target) && (image(self.source()) || self.target.is_some_and(|t| t.id != "gif"))
    }

    /// The size or the frame rate of the selected file, or 0 if it is not known.
    fn full(&self, control: Control) -> u32 {
        let Some(f) = self.files.get(self.selected).and_then(|f| self.facts.get(f)) else { return 0 };
        match control {
            Control::Side if self.axis() == Axis::Height => f.size.1,
            Control::Side => f.size.0,
            Control::Fps => f.fps.ceil() as u32,
            // "AAC, 192 kbps". Convert encodes the sound again in any case.
            Control::Kbps if self.compress() => {
                let rate = f.rows.iter().find(|r| r.0 == "Audio").and_then(|r| r.1.split_once(", "));
                rate.and_then(|r| r.1.strip_suffix(" kbps")?.parse().ok()).unwrap_or(0)
            }
            _ => 0,
        }
    }

    /// The smallest and the largest size in KB that make sense for the files. The largest file decides.
    fn goal_ends(&self) -> Option<(u32, u32)> {
        self.to()?;
        let (i, size) = self.sizes.iter().copied().enumerate().max_by_key(|s| s.1).filter(|s| s.1 > 0)?;
        let file = self.files.get(i)?;
        let kb = size as f64 / 1000.0;
        let seconds = self.facts.get(file).map_or(0.0, |f| f.seconds);
        // A film with less than 300 kbps, or a sound with less than 32, would not be worth keeping.
        let (part, rate) = match detect(file).map(|f| f.cat) {
            Some(Cat::Video) => (0.1, 37.5),
            Some(Cat::Audio) => (0.1, 4.0),
            _ => (0.05, 0.0),
        };
        let low = (kb * part).max(seconds * rate).min(kb / 2.0);
        // Another format can need more room than the file has now.
        let high = if self.compress() { kb } else { kb * 2.0 };
        Some((low as u32, high.min(1e9) as u32))
    }

    /// The stops of an option for the selected file.
    pub fn stops(&self, control: Control) -> Vec<u32> {
        if control == Control::Goal && let Some((low, high)) = self.goal_ends() {
            return options::goal_stops(low, high);
        }
        self.to().map_or(vec![], |to| control.stops_below(to, self.sizes(), self.full(control)))
    }

    /// The value of an option for the selected file. A file never gets larger than it is.
    pub fn value(&self, control: Control) -> u32 {
        let (v, full) = (self.options.get(control), self.full(control));
        if full > 0 && v >= full { 0 } else { v }
    }

    /// The folder that receives the files, if it is known.
    pub fn out_folder(&self) -> Option<&Path> {
        match self.out_dir() {
            Some(d) => Some(d),
            None => self.results.last().or(self.files.first()).and_then(|f| f.parent()),
        }
    }

    /// Adds finished files to the top of the recent list.
    /// The list of a tool opens with its first file. Returns true if that changed a setting.
    pub fn remember(&mut self, source: &Path, made: &[PathBuf]) -> bool {
        let first = !made.is_empty() && !self.recent.iter().any(|r| r.tool == self.tool);
        let fold = fold_flag(self.tool).filter(|f| first && self.settings.on(*f));
        let unfolds = fold.is_some();
        if let Some(fold) = fold {
            self.settings.set_flag(fold, false);
        }
        let from = detect(source).map_or("", |f| f.name);
        for path in made.iter().take(1) {
            self.recent.retain(|r| r.path != *path);
            self.recent.insert(0, Recent { time: now(), tool: self.tool, from: from.into(), path: path.clone() });
        }
        self.recent.truncate(MAX_RECENT);
        self.save_recent();
        unfolds
    }

    fn save_recent(&self) {
        if self.settings.on(Flag::Remember) {
            save_recent(&self.recent);
        }
    }

    /// Takes one file off the recent list. The file stays on the disk.
    pub fn forget(&mut self, i: usize) {
        if i < self.recent.len() {
            self.recent.remove(i);
            self.save_recent();
        }
    }

    /// Takes the files of one tool off the recent list.
    pub fn forget_tool(&mut self, tool: Tool) {
        self.recent.retain(|r| r.tool != tool);
        self.save_recent();
    }

    /// Sets all settings back to their first values. The presets stay.
    pub fn reset_all(&mut self) {
        let presets = std::mem::take(&mut self.settings.presets);
        self.settings = Settings::default();
        self.settings.presets = presets;
        self.key_note = None;
        self.recording = None;
    }

    pub fn delete_presets(&mut self) {
        self.settings.presets.clear();
        self.gone_preset = None;
    }

    /// Sets the settings of one page back to their first values.
    pub fn restore(&mut self, page: usize) {
        let first = Settings::default();
        let (flags, nums, paints): (&[Flag], &[Num], &[Paint]) = match page {
            0 => (
                &[Flag::Sidebar, Flag::Panel, Flag::Convert, Flag::Compress, Flag::Compare, Flag::Pdf, Flag::Gif, Flag::Ascii, Flag::Photo, Flag::Video, Flag::Audio, Flag::OpenWhenDone, Flag::Sound, Flag::Strip, Flag::Quiet, Flag::Remember],
                &[Num::SideWidth, Num::PanelWidth],
                &[],
            ),
            1 => (
                &[Flag::Borders, Flag::BlurMenus, Flag::Motion],
                &[
                    Num::PanelOpacity,
                    Num::Radius,
                    Num::Background,
                    Num::ImageFit,
                    Num::ImageBlur,
                    Num::ImageDim,
                    Num::Backdrop,
                    Num::Tint,
                    Num::Pattern,
                    Num::PatternStrength,
                    Num::TextSize,
                    Num::Weight,
                    Num::Zoom,
                    Num::PreviewOpacity,
                    Num::PreviewBlur,
                ],
                &[Paint::Background, Paint::Accent, Paint::Compress, Paint::Compare, Paint::Pdf, Paint::Gif, Paint::Ascii, Paint::Photo, Paint::Video, Paint::Audio, Paint::Text, Paint::Preview],
            ),
            2 => (&[Flag::AskTarget, Flag::AutoStart, Flag::Lossless], &[], &[]),
            3 => (&[Flag::CompressStart, Flag::Suffix], &[Num::Quality, Num::CompressBy, Num::JpgMethod, Num::PngMethod, Num::WebpMethod, Num::VideoCodec], &[]),
            4 => (&[], &MERGE_NUMS[..5], &MERGE_PAINTS[..1]),
            5 => (GIF_FLAGS, &[], GIF_PAINTS),
            6 => (ASCII_FLAGS, &[], ASCII_PAINTS),
            7 => (&[], &[Num::PhotoFormat, Num::PhotoQuality, Num::PhotoSide], &[]),
            8 => (&MERGE_FLAGS, &MERGE_NUMS[5..10], &MERGE_PAINTS[1..]),
            9 => (&MERGE_FLAGS, &MERGE_NUMS[10..], &[]),
            super::view::PROGRAMS => (&[Flag::ProgramsNote], &[Num::Office], &[]),
            _ => (&[], &[], &[]),
        };
        flags.iter().for_each(|f| self.settings.set_flag(*f, first.on(*f)));
        nums.iter().for_each(|n| self.settings.set_num(*n, first.num(*n)));
        paints.iter().for_each(|p| self.settings.set_paint(*p, first.paint(*p)));
        match page {
            1 => {
                self.settings.image = None;
                self.settings.font.clear();
            }
            2 => self.settings.out_dir = None,
            3 => self.settings.compress_dir = None,
            4 => self.settings.merge_dir = None,
            5 => {
                self.settings.reset_nums(GIF_NUMS.0, GIF_NUMS.1);
                self.settings.gif_dir = None;
            }
            6 => {
                self.settings.reset_nums(ASCII_NUMS.0, ASCII_NUMS.1);
                self.settings.ascii_dir = None;
            }
            7 => self.settings.photo_dir = None,
            8 => self.settings.video_dir = None,
            9 => self.settings.audio_dir = None,
            super::view::SHORTCUTS => {
                self.settings.keys = Default::default();
                self.key_note = None;
            }
            _ => {}
        }
    }

    /// The font menu. The first row is the Windows font, with an empty name.
    pub fn font_rows(&self, menu: &Menu) -> Vec<&String> {
        let q = menu.query.trim().to_lowercase();
        let fonts = if self.font_for_text { &self.text_fonts } else { &self.fonts };
        fonts.iter().filter(|f| q.is_empty() || f.to_lowercase().contains(&q)).collect()
    }

    /// True if every file can become this format.
    pub fn fits(&self, dst: Fmt) -> bool {
        let sources = self.sources();
        let e = &engines_for(&self.settings);
        if self.merge() {
            return tool_kind(self.tool).is_some_and(|k| merge::targets(k).contains(&dst));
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
            MenuKind::Source if self.compress() => can_shrink(fmt, e),
            MenuKind::Source if self.merge() => merge::kind(fmt, e) == tool_kind(self.tool),
            MenuKind::Target if self.merge() => self.fits(fmt),
            MenuKind::Source => FORMATS.iter().any(|dst| can_convert(fmt, dst, e)),
            MenuKind::Target => {
                let lossy = quality(self.source(), fmt).0 == Quality::Lossy;
                self.fits(fmt) && !(self.settings.on(Flag::Lossless) && lossy)
            }
            MenuKind::Font | MenuKind::Folder | MenuKind::Preset | MenuKind::Track => false,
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
        // One or two letters are the start of a name. In the longer texts they would find nearly everything.
        let starts = |f: &Fmt| f.name.to_lowercase().starts_with(&q) || f.exts.iter().any(|e| e.starts_with(&q));
        let allowed = || FORMATS.iter().filter(|f| self.allowed(menu.kind, f));
        if q.chars().count() < 3 && allowed().any(|f| starts(&f)) {
            return allowed().filter(starts).collect();
        }
        let mut found: Vec<Fmt> = allowed()
            .filter(|f| {
                f.name.to_lowercase().contains(&q)
                    || f.desc.to_lowercase().contains(&q)
                    || f.best_for.to_lowercase().contains(&q)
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
        if matches!(kind, MenuKind::Folder | MenuKind::Preset | MenuKind::Track) {
            if kind == MenuKind::Track {
                // No row is chosen until the mouse or an arrow key reaches one.
                menu.selected = usize::MAX;
            }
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
            MenuKind::Preset => self.preset_rows().len(),
            MenuKind::Track => self.track_rows().len(),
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

    /// The file that "Show in folder" shows.
    pub fn last_saved(&self) -> Option<&PathBuf> {
        self.results.last().or(self.saved[self.tool as usize].as_ref())
    }

    pub fn finish(&mut self) {
        self.running = None;
        let (ok, bad) = (self.results.len(), self.failures.len());
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        self.status = if bad > 0 {
            let first = &self.failures[0];
            Status::Failed(if bad == 1 && ok == 0 { first.clone() } else { format!("{bad} failed, {ok} saved. {first}") })
        } else if self.compress() {
            Status::Done(self.compressed())
        } else {
            self.notes.dedup();
            let note = if self.notes.len() == 1 { format!(". {}", self.notes[0]) } else { String::new() };
            Status::Done(format!("{ok} file{} saved{note}", plural(ok)))
        };
        // A file that is already small stays where it is, so that is the one to show.
        let kept = || self.files.iter().zip(&self.marks).find(|f| *f.1 == Mark::Kept).map(|f| f.0);
        if let Some(file) = self.results.last().or_else(kept).cloned() {
            self.saved[self.tool as usize] = Some(file);
        }
    }
}

impl State {
    /// What a finished Compress batch did.
    fn compressed(&self) -> String {
        let files = |n: usize| format!("{n} file{}", if n == 1 { "" } else { "s" });
        let count = |mark| self.marks.iter().filter(|m| **m == mark).count();
        let (done, kept) = (count(Mark::Done), count(Mark::Kept));
        if done == 0 {
            let why = self.notes.first().map_or("Already small", String::as_str);
            return if kept == 1 { format!("{why}. The file stays as it is") } else { "The files are already small. They stay as they are".into() };
        }
        let sum = |sizes: &[u64]| sizes.iter().zip(&self.marks).filter(|s| *s.1 == Mark::Done).map(|s| s.0).sum::<u64>();
        let text = format!("{} saved, {} smaller", files(done), less(sum(&self.sizes), sum(&self.new_sizes)));
        if kept > 0 { format!("{text}. {} already small", files(kept)) } else { text }
    }
}

/// How long a job took: "1.2 s", "1 min 30 s" or "1 h 4 min".
pub fn duration(time: std::time::Duration) -> String {
    let tenths = (time.as_secs_f64() * 10.0).round().max(1.0);
    if tenths < 600.0 {
        return format!("{:.1} s", tenths / 10.0);
    }
    let s = time.as_secs_f64().round() as u64;
    let (big, small, names) = if s < 3600 { (s / 60, s % 60, ["min", "s"]) } else { (s / 3600, s / 60 % 60, ["h", "min"]) };
    if small == 0 { format!("{big} {}", names[0]) } else { format!("{big} {} {small} {}", names[0], names[1]) }
}

/// How much smaller `after` is, as "62%".
pub fn less(before: u64, after: u64) -> String {
    let part = 100.0 - after as f64 / before.max(1) as f64 * 100.0;
    // Nothing that gets smaller is 0% smaller, and no file gets 100% smaller.
    format!("{}%", part.round().clamp(1.0, 99.0))
}

/// A choice of how Compress makes one kind of file smaller.
pub struct Method {
    pub name: &'static str,
    pub num: Num,
    pub choices: &'static [&'static str],
    /// What each choice does.
    pub notes: &'static [&'static str],
}

/// A row of the Method section: the format and its choices.
pub struct MethodRow {
    pub name: &'static str,
    pub picks: Vec<Pick>,
}

/// One choice of a method.
pub struct Pick {
    pub name: &'static str,
    pub note: String,
    pub hit: Hit,
    pub on: bool,
    pub lossless: bool,
}

impl Pick {
    /// The method of a format that has only one.
    fn only(name: &'static str, note: &str) -> Pick {
        Pick { name, note: note.into(), hit: Hit::None, on: true, lossless: false }
    }
}

/// The video formats that Compress can write into a container. The recommended one is chosen
/// until the user picks another. `chosen` is the setting: 0 for the recommended one, 1 H.264, 2 H.265, 3 AV1.
fn video_picks(container: &str, hevc: bool, chosen: i32) -> Vec<Pick> {
    let only = |name: &'static str| vec![Pick::only(name, &format!("The only video format of {}", container.to_uppercase()))];
    let list: Vec<(&'static str, i32, &str)> = match container {
        "mp4" | "mkv" => vec![("H.264", 1, "Plays everywhere"), ("H.265", 2, "Smaller, for newer players"), ("AV1", 3, "Smallest, slow to make")],
        "mov" | "m4v" | "ts" => vec![("H.264", 1, "Plays everywhere"), ("H.265", 2, "Smaller, for newer players")],
        "webm" => vec![("VP9", 0, "Plays in browsers"), ("AV1", 3, "Smallest, slow to make")],
        "ogv" => return only("Theora"),
        "wmv" => return only("WMV"),
        "mpg" => return only("MPEG-2"),
        _ => return only("H.264"),
    };
    // An H.265 video stays H.265, because H.264 would need more space.
    let recommended = match container {
        "webm" => 0,
        _ if hevc => 2,
        _ => 1,
    };
    let now = if list.iter().any(|p| p.1 == chosen) { chosen } else { recommended };
    let picks = list.into_iter().map(|(name, value, note)| {
        let best = value == recommended;
        Pick {
            name,
            note: if best { format!("{note} (Recommended)") } else { note.into() },
            // Picking the recommended one keeps the choice for each file.
            hit: Hit::Set(Num::VideoCodec, if best { 0 } else { value }),
            on: value == now || (now == 0 && best),
            lossless: false,
        }
    });
    picks.collect()
}

impl Method {
    pub fn fits(&self, f: Fmt) -> bool {
        match self.num {
            Num::JpgMethod => f.id == "jpg",
            Num::PngMethod => f.id == "png",
            Num::WebpMethod => f.id == "webp",
            // Other video formats have one encoder each, such as Theora for OGV.
            _ => matches!(f.id, "mp4" | "mov" | "m4v" | "ts" | "mkv" | "webm"),
        }
    }



    /// True if the choice keeps every pixel.
    pub fn lossless(&self, choice: usize) -> bool {
        self.num != Num::VideoCodec && choice == 1
    }
}

const SAME: &str = "Every pixel stays, and it saves less";
const USES_QUALITY: &str = "Follows the quality";

pub const METHODS: [Method; 4] = [
    Method { name: "JPG", num: Num::JpgMethod, choices: &["Smaller file", "Same pixels"], notes: &[USES_QUALITY, SAME] },
    Method { name: "PNG", num: Num::PngMethod, choices: &["Fewer colors", "Same pixels"], notes: &[USES_QUALITY, SAME] },
    Method { name: "WebP", num: Num::WebpMethod, choices: &["Smaller file", "Same pixels"], notes: &[USES_QUALITY, SAME] },
    Method {
        name: "Video",
        num: Num::VideoCodec,
        choices: &["Recommended", "H.264", "H.265", "AV1"],
        notes: &["H.265 stays H.265, the rest becomes H.264", "Plays everywhere", "Smaller, for newer players", "Smallest, slow to make"],
    },
];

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
    fn durations_are_short_texts() {
        let text = |seconds: f64| duration(std::time::Duration::from_secs_f64(seconds));
        assert_eq!([0.01, 1.24, 59.94, 59.96, 90.0, 3599.7, 3840.0].map(text), ["0.1 s", "1.2 s", "59.9 s", "1 min", "1 min 30 s", "1 h", "1 h 4 min"]);
    }

    #[test]
    fn a_change_shows_the_expected_size_again() {
        // A file that stayed as it is makes no new file.
        for status in [Status::Done("Already small".into()), Status::Failed("Cancelled".into())] {
            let mut s = with(&["a.jpg"]);
            (s.status, s.marks[0]) = (status, Mark::Kept);
            s.forget_result();
            assert!(matches!(s.status, Status::Idle) && s.marks[0] == Mark::Waiting);
        }
    }

    #[test]
    fn an_option_changes_even_one_file() {
        let mut s = with(&["a.mp4"]);
        s.set_tool(Tool::Video);
        assert!(!s.can_start());
        s.settings.set_num(Num::MergeShape, Settings::default().num(Num::MergeShape) + 1);
        assert!(s.can_start());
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
    fn merge_joins_one_kind_in_the_order_of_the_list() {
        let mut s = with(&["a.pdf", "b.jpg", "c.mp4", "d.png"]);
        s.set_tool(Tool::Pdf);
        assert_eq!(s.files, ["a.pdf", "b.jpg", "d.png"].map(PathBuf::from));
        assert_eq!(s.target.map(|t| t.id), Some("pdf"));
        assert!(s.can_start() && s.sliders().is_empty() && !s.bar_options());
        s.select(2);
        assert!(s.move_file(2, false));
        assert_eq!(s.files, ["a.pdf", "d.png", "b.jpg"].map(PathBuf::from));
        assert_eq!(s.selected, 1);
        assert!(!s.move_file(0, false) && !s.move_file(2, true));
        // The same with the mouse: the last file goes to the front, then behind the others.
        assert!(s.move_to(2, 0) && s.files[0] == PathBuf::from("b.jpg") && s.selected == 2);
        assert!(s.move_to(0, 3) && s.files[2] == PathBuf::from("b.jpg") && s.selected == 1);
        assert!(!s.move_to(1, 1) && !s.move_to(1, 2) && !s.move_to(0, 4));
        assert_eq!(s.merge_name(), "a-merged");
        s.name = "Trip.pdf".into();
        assert_eq!(s.merge_name(), "Trip");
        s.select(0);
        assert!(s.set_part("1-x").is_err() && s.set_part(" 2-3 ").is_ok());
        assert_eq!((s.part(0), s.merge_items()[0].part.as_str()), (("2-3", 0), "2-3"));
        s.remove_file(0);
        s.remove_file(0);
        // A picture alone becomes a PDF.
        assert!(s.can_start());
        s.remove_file(0);
        assert!(!s.can_start());
    }

    #[test]
    fn compress_keeps_files_that_can_get_smaller() {
        let mut s = with(&["a.jpg", "b.csv", "c.png"]);
        s.set_tool(Tool::Compress);
        assert_eq!(s.files, ["a.jpg", "c.png"].map(PathBuf::from));
        assert!(s.can_start() && s.target.is_none());
        assert_eq!((s.active_options().quality, s.active_options().goal), (75, 0));
        s.settings.set_num(Num::CompressBy, 1);
        s.sizes = vec![900_000, 4_100_000];
        assert_eq!((s.active_options().quality, s.active_options().goal), (0, 2000));
        // The slider fits the files.
        s.sizes = vec![40_000, 102_400];
        assert_eq!((s.stops(Control::Goal).first(), s.stops(Control::Goal).last(), s.goal()), (Some(&5), Some(&100), 50));
        s.options.goal = 300;
        s.set_tool(Tool::Convert);
        assert_eq!((s.files.len(), s.left_out.len()), (3, 0));
        assert!(!s.can_start());
    }

    #[test]
    fn every_tool_can_be_hidden() {
        let mut settings = Settings::default();
        settings.set_flag(Flag::Convert, false);
        let mut s = State::new(settings);
        assert_eq!((s.tool, s.next_tool()), (Tool::Compress, None));
        s.settings.set_flag(Flag::Compress, false);
        assert_eq!(s.next_tool(), Some(Tool::Compare));
        // The files on screen stay with their tool.
        s.set_files(vec!["a.jpg".into()]);
        assert_eq!(s.next_tool(), None);
        s.set_files(vec![]);
        for tool in crate::ui::art::TOOLS {
            s.settings.set_flag(tool_flag(tool), false);
        }
        assert_eq!(s.next_tool(), None);
        assert_eq!(State::new(s.settings).tool, Tool::Convert);
    }

    #[test]
    fn the_last_tool_opens_again() {
        let mut s = State::new(Settings::default());
        for tool in crate::ui::art::TOOLS {
            s.set_tool(tool);
            assert_eq!(State::new(s.settings.clone()).tool, tool);
        }
        s.settings.set_flag(Flag::Audio, false);
        assert_eq!(State::new(s.settings).tool, Tool::Convert);
    }

    #[test]
    fn the_makers_need_no_format() {
        let mut s = with(&["a.png", "b.csv"]);
        for (tool, to, name) in [(Tool::Gif, "gif", "a"), (Tool::Ascii, "png", "a-ascii")] {
            s.set_tool(tool);
            assert_eq!((s.files.len(), s.to().map(|t| t.id), s.new_name(0).as_str()), (1, Some(to), name));
            assert!(s.can_start());
        }
    }

    #[test]
    fn the_last_new_file_stays_in_reach() {
        let mut s = State::new(Settings::default());
        s.set_tool(Tool::Convert);
        s.set_files(vec!["a.png".into()]);
        s.results.push("a.jpg".into());
        s.finish();
        // A change of the options or another tool does not take it away.
        s.results.clear();
        assert_eq!(s.last_saved(), Some(&"a.jpg".into()));
        s.set_tool(Tool::Photo);
        assert_eq!(s.last_saved(), None);
        s.set_tool(Tool::Convert);
        assert_eq!(s.last_saved(), Some(&"a.jpg".into()));
    }

    #[test]
    fn compress_tells_what_it_saved() {
        let mut s = with(&["a.jpg", "b.png"]);
        s.tool = Tool::Compress;
        (s.sizes, s.new_sizes) = (vec![1000, 500], vec![400, 0]);
        s.marks = vec![Mark::Done, Mark::Kept];
        assert_eq!(s.compressed(), "1 file saved, 60% smaller. 1 file already small");
        assert_eq!((less(1000, 999), less(1_000_000, 1)), ("1%".into(), "99%".into()));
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
        s.settings.set_num(Num::Office, 1);
        s.restore(1);
        assert_eq!((s.settings.num(Num::Zoom), s.settings.num(Num::Office)), (100, 1));
    }

    #[test]
    fn a_reset_keeps_the_presets() {
        let mut s = with(&["a.png"]);
        s.settings.set_num(Num::Zoom, 125);
        s.settings.set_flag(Flag::Pdf, false);
        s.settings.set_paint(Paint::Accent, 0x123456);
        s.settings.mixed.push(0x123456);
        s.settings.font = "Arial".into();
        s.settings.folders.push("C:/out".into());
        s.settings.out_dir = Some("C:/out".into());
        s.settings.keys.parse_line("key_start", "none");
        s.target = by_name("webp");
        assert!(s.save_preset().is_some());
        let presets = s.settings.presets.len();
        s.reset_all();
        assert_eq!((s.settings.presets.len(), s.files.len()), (presets, 1));
        s.delete_presets();
        assert!(s.settings.presets.is_empty() && s.gone_preset.is_none());
        assert_eq!(s.settings.format(), Settings::default().format());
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
    fn quality_slider_ends_at_100() {
        assert_eq!((quality_at(0.0), quality_at(0.5), quality_at(1.0)), (10, 55, 100));
        assert!((10..=100).all(|q| quality_at(quality_place(q)) == q));
        assert_eq!(quality_at(0.51), 56);
    }

    #[test]
    fn handles_rest_on_stops() {
        assert_eq!((detent(0.0, 4), detent(0.25, 4), detent(1.0, 4)), (0.0, 0.25, 1.0));
        assert!((detent(0.3, 4) - 0.25).abs() < 0.01);
        // It moves forward all the time.
        assert!((0..200).all(|i| detent(i as f32 / 200.0, 4) <= detent((i + 1) as f32 / 200.0, 4) + 1e-6));
    }

    #[test]
    fn reads_typed_numbers() {
        assert_eq!(parse_number("85"), Some(85.0));
        assert_eq!(parse_number("1:02,5"), Some(62.5));
        assert_eq!((parse_number(":"), parse_number("1.2.3"), parse_number("")), (None, None, None));
    }

    #[test]
    fn zoom_of_a_document_keeps_the_point_under_the_mouse() {
        let mut s = State::new(Settings::default());
        let pages: Vec<(f32, f32)> = (0..3).map(|i| (PAGE_GAP + i as f32 * (400.0 + PAGE_GAP), 400.0)).collect();
        let area = Rect { x: 0.0, y: 100.0, w: 600.0, h: 420.0 };
        s.scroll = Scroll { area, at: 500.0, room: 812.0, pages, wide: 300.0, pad: 0.0, page: 1 };
        // The mouse is over the second page, at 192 of its 400 points.
        s.zoom_look(2.0, Some((300.0, 200.0)));
        let (top, h) = s.scroll.pages[1];
        assert_eq!((top, h, s.scroll.wide, s.lens.zoom), (816.0, 800.0, 600.0, 2.0));
        let part = (s.scroll.at + 100.0 - top) / h;
        assert!((part - (600.0 - 416.0) / 400.0).abs() < 0.001, "{part}");
        assert!((s.chosen_place.unwrap() - 1.0 - ((s.scroll.at - top) / h) as f64).abs() < 0.001);
        s.zoom_look(1.0, Some((300.0, 200.0)));
        assert!((s.scroll.at - 500.0).abs() < 0.1, "{}", s.scroll.at);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_mouse() {
        let mut l = Lens::default();
        l.arrange(Rect { x: 10.0, y: 20.0, w: 400.0, h: 300.0 }, 2.0);
        assert_eq!((l.place.w, l.place.h), (400.0, 200.0));
        let at = (300.0, 150.0);
        let part = |l: &Lens| ((at.0 - l.place.x) / l.place.w, (at.1 - l.place.y) / l.place.h);
        let before = part(&l);
        l.zoom_to(4.0, Some(at));
        let after = part(&l);
        assert!((before.0 - after.0).abs() < 0.001 && (before.1 - after.1).abs() < 0.001, "{before:?} {after:?}");
        assert_eq!((l.shown.w, l.shown.h), (400.0, 300.0));
        l.zoom_to(0.1, None);
        l.arrange(l.view, 2.0);
        // It stops where the whole picture shows.
        assert_eq!((l.zoom, l.place.x, l.place.w), (1.0, 10.0, 400.0));
    }

    #[test]
    fn recent_files_can_be_forgotten() {
        let mut s = with(&[]);
        s.remember(Path::new("a.png"), &["a.jpg".into()]);
        s.remember(Path::new("b.png"), &["b.jpg".into()]);
        s.forget(0);
        s.forget(7);
        assert_eq!(s.recent.len(), 1);
        assert!(s.recent[0].path.ends_with("a.jpg"));
    }

    #[test]
    fn new_files_can_have_other_names() {
        let mut s = with(&["a.png", "b.png"]);
        s.target = by_name("webp");
        assert_eq!((s.new_name(0), s.shown_name(0)), ("a".into(), "a.png".into()));
        s.rename(" holiday.webp ");
        assert_eq!((s.new_name(0), s.shown_name(0), s.shown_name(1)), ("holiday".into(), "holiday.webp".into(), "b.png".into()));
        // The usual name, or an empty one, takes the change back.
        s.rename("a");
        assert!(s.names.is_empty());
        s.rename("x");
        s.rename("  ");
        assert!(s.names.is_empty());
        s.rename("x");
        s.set_files(vec!["b.png".into()]);
        assert!(s.names.is_empty());
    }

    #[test]
    fn the_details_reset() {
        let mut s = with(&["a.jpg"]);
        s.set_tool(Tool::Compress);
        assert!(!s.options_changed());
        s.options.side = 300;
        s.settings.set_num(Num::JpgMethod, 1 - s.settings.num(Num::JpgMethod));
        s.settings.set_num(Num::Quality, 40);
        assert!(s.options_changed());
        s.reset_options();
        assert!(!s.options_changed() && s.options.side == 0);
        // The quality is in the bar.
        assert_eq!(s.settings.num(Num::Quality), 40);
    }
}
