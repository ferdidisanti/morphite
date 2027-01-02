//! User settings, stored as `key=value` lines in `%APPDATA%\Morphite\settings.txt`.

use crate::keys::Keys;
use std::path::{Path, PathBuf};

/// Settings that are on or off. The order matches `FLAGS`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Flag {
    /// Uses half of the CPU threads.
    Quiet,
    /// Drops EXIF, tags and similar metadata.
    Strip,
    /// Hides lossy targets in the menu.
    Lossless,
    Sidebar,
    Panel,
    OpenWhenDone,
    Sound,
    /// Converts as soon as the target is chosen.
    AutoStart,
    /// Keeps the list of recent files on disk.
    Remember,
    Borders,
    BlurMenus,
    /// Shows the note about missing programs.
    ProgramsNote,
    /// Opens the format menu when files arrive.
    AskTarget,
    /// Shows Compress in the sidebar.
    Compress,
    /// Compresses as soon as files are added.
    CompressStart,
    /// Adds "-small" to the name of a compressed file.
    Suffix,
    /// Hides the recent files of Convert in the sidebar.
    FoldConvert,
    /// Hides the recent files of Compress in the sidebar.
    FoldCompress,
    /// Shows Merge in the sidebar.
    Merge,
    /// Hides the recent files of Merge in the sidebar.
    FoldMerge,
    /// Merge: a chapter for each video or sound.
    MergeChapters,
    /// Merge: makes all files equally loud.
    MergeLevel,
    /// Merge: leaves the sound of videos out.
    MergeMute,
    /// Merge: cuts the silence at both ends of a sound.
    MergeTrim,
    /// Shows the small pages next to the large preview of a merged PDF.
    EditorPages,
    /// Shows the options of the drawings next to the large preview.
    EditorOptions,
    /// The tools are at the top of the large preview, not at the bottom.
    EditorTop,
    /// The preview plays without sound.
    Muted,
    /// In the timeline, moved things stop at the ends of the clips and at the current place.
    EditorSnap,
    /// Shows Bulk edit in the sidebar.
    Bulk,
    /// Hides the recent files of Bulk edit in the sidebar.
    FoldBulk,
    /// Bulk edit: the size option can make a picture larger.
    BulkGrow,
    /// Bulk edit: the watermark covers the whole picture.
    BulkTile,
    /// Bulk edit: the files themselves get the new names, and nothing else changes.
    BulkRename,
}

/// Settings that hold a text. The order matches `TEXTS`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Text {
    /// Bulk edit: the words of the watermark.
    Mark,
    /// Bulk edit: the path of the picture for the watermark.
    Logo,
    /// Bulk edit: the new names, with `{name}`, `{number}` and `{date}`.
    Name,
    Find,
    Replace,
}

const TEXTS: [&str; 5] = ["bulk_mark_text", "bulk_mark_picture", "bulk_name", "bulk_find", "bulk_replace"];

/// What the main window does with the files.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Convert,
    /// Makes files smaller and keeps their format.
    Compress,
    /// Joins several files into one.
    Merge,
    /// Crops, resizes, marks and renames many files at once.
    Bulk,
}

const FLAGS: [(&str, bool); 34] = [
    ("quiet", false),
    ("strip_metadata", false),
    ("lossless_only", false),
    ("sidebar", true),
    ("details_panel", true),
    ("open_when_done", false),
    ("sound_when_done", false),
    ("auto_start", false),
    ("remember_recent", false),
    ("borders", true),
    ("blur_menus", true),
    ("programs_note", true),
    ("ask_target", true),
    ("compress", true),
    ("compress_start", false),
    ("compress_suffix", true),
    ("fold_convert", false),
    ("fold_compress", false),
    ("merge", true),
    ("fold_merge", false),
    ("merge_chapters", true),
    ("merge_level", false),
    ("merge_mute", false),
    ("merge_trim", false),
    ("editor_pages", true),
    ("editor_panel", true),
    ("editor_bar_top", true),
    ("preview_muted", true),
    ("editor_snap", true),
    ("bulk", true),
    ("fold_bulk", false),
    ("bulk_grow", false),
    ("bulk_mark_tile", false),
    ("bulk_rename_originals", false),
];

/// Settings that hold a number. Choices store the index of the option. The order matches `NUMS`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Num {
    /// 0 is a solid color, 1 is an image, 2 shows what is behind the window.
    Background,
    ImageFit,
    ImageBlur,
    ImageDim,
    Backdrop,
    Tint,
    Pattern,
    PatternStrength,
    PanelOpacity,
    Radius,
    TextSize,
    Weight,
    Zoom,
    /// The program for Office files: 0 is LibreOffice, 1 is Microsoft Office.
    Office,
    /// The width of the left sidebar.
    SideWidth,
    /// The width of the details sidebar.
    PanelWidth,
    /// The quality of compressed files.
    Quality,
    /// Compresses to a quality (0) or to a size (1).
    CompressBy,
    /// How Compress makes a JPG smaller: 0 encodes it again, 1 keeps every pixel.
    JpgMethod,
    /// How Compress makes a PNG smaller: 0 uses fewer colors, 1 keeps every pixel.
    PngMethod,
    /// How Compress makes a WebP smaller: 0 loses detail, 1 keeps every pixel.
    WebpMethod,
    /// The video format of compressed videos: 0 picks one, then H.264, H.265 and AV1.
    VideoCodec,
    /// The size slider limits the width (0) or the height (1).
    SideBy,
    /// Converts to a quality (0) or to a size (1).
    ConvertBy,
    /// Merge: 0 keeps the size of each page, 1 takes the width of the first, then A4, Letter, A3, A5, Legal and Tabloid.
    MergePaper,
    /// Merge: the paper follows each page (0), or it is portrait or landscape.
    MergeTurn,
    /// Merge: the margin of the pages in millimeters.
    MergeMargin,
    /// Merge: the pages on a sheet, 1 or an even number.
    MergeSheet,
    /// Merge: no page numbers, then left, middle and right at the bottom, the same at the top, then the left and the right side.
    MergeNumbers,
    /// Merge: the size of the video. `media::FRAMES` has the values.
    MergeFrame,
    /// Merge: the shape of the video. `media::SHAPES` has the values, and 0 is the shape of the first one.
    MergeShape,
    /// Merge: a video of another shape gets black bars, a blurred edge, or a crop.
    MergeFill,
    /// Merge: the frame rate. `media::RATES` has the values.
    MergeFps,
    /// Merge: the quality of videos that are encoded again.
    MergeQuality,
    /// Merge: how videos follow each other: a cut, a crossfade, or a fade through black.
    MergeJoin,
    /// The length of that fade.
    MergeCross,
    /// Merge: how sounds follow each other: at once, with a crossfade, or after silence.
    MergeSoundJoin,
    /// The length of that crossfade or silence.
    MergeSoundCross,
    /// Merge: fades in at the start and out at the end.
    MergeFade,
    /// Merge: the bit rate of sounds that are encoded again: the highest, then 256, 192, 128 and 96.
    MergeSound,
    /// The width of the small pages next to the large preview.
    PagesWidth,
    /// How much of the window the background of the large preview covers.
    PreviewOpacity,
    /// Blurs the window behind the large preview.
    PreviewBlur,
    /// The width of the options next to the large preview.
    OptionsWidth,
    /// How loud the preview plays.
    Volume,
    /// The closed sections of the details, one bit for each `Group`.
    Folded,
    /// Bulk edit: quarter turns to the right.
    BulkTurn,
    /// Bulk edit: 0 keeps the picture, 1 swaps left and right, 2 swaps top and bottom.
    BulkMirror,
    /// Bulk edit: the shape to crop to. `media::SHAPES` has the values, and 0 keeps the shape.
    BulkShape,
    /// Bulk edit: the part that a crop keeps, one of nine places from the upper left to the lower right.
    BulkKeep,
    /// Bulk edit: cuts this much from each edge, in percent.
    BulkTrim,
    /// Bulk edit: keeps the size, or sets the longest side, the width, the height or a percentage.
    BulkSizeBy,
    BulkSize,
    BulkPercent,
    /// Bulk edit: no watermark, a text or a picture.
    BulkMark,
    /// Bulk edit: the place of the watermark, one of nine.
    BulkSpot,
    /// Bulk edit: the width of the watermark in percent of the picture.
    BulkMarkSize,
    BulkMarkAlpha,
    /// Bulk edit: the space between the watermark and the edge, in percent of the shorter side.
    BulkMarkEdge,
    BulkMarkAngle,
    /// Bulk edit: the format of new pictures: the same, JPG, PNG, WebP or AVIF.
    BulkFormat,
    /// Bulk edit: the quality of pictures and videos that are encoded again.
    BulkQuality,
    /// Bulk edit: the first number in the names.
    BulkFirst,
    /// Bulk edit: the names keep their letters, or get small or large ones.
    BulkCase,
}

pub struct Range {
    pub key: &'static str,
    pub min: i32,
    pub max: i32,
    default: i32,
    pub unit: &'static str,
    /// The slider moves in steps of this size. The user can type the numbers between them.
    pub step: i32,
}

/// The unit of a time. Its number counts tenths of a second.
pub const SECONDS: &str = " s";

impl Range {
    /// The number without its unit, as the user reads and types it.
    pub fn number(&self, value: i32) -> String {
        if self.unit == SECONDS { format!("{}", value as f32 / 10.0) } else { value.to_string() }
    }

    pub fn show(&self, value: i32) -> String {
        self.number(value) + self.unit
    }

    /// The value for a typed number.
    pub fn read(&self, typed: f64) -> i32 {
        (typed * if self.unit == SECONDS { 10.0 } else { 1.0 }).round().clamp(0.0, 1e6) as i32
    }

    /// The number of steps of the slider.
    pub fn steps(&self) -> i32 {
        ((self.max - self.min) / self.step).max(1)
    }
}

const fn range(key: &'static str, min: i32, max: i32, default: i32, unit: &'static str) -> Range {
    Range { key, min, max, default, unit, step: 1 }
}

const fn stepped(step: i32, range: Range) -> Range {
    Range { step, ..range }
}

const NUMS: [Range; 64] = [
    range("background", 0, 2, 0, ""),
    range("image_fit", 0, 2, 0, ""),
    range("image_blur", 0, 60, 0, " px"),
    range("image_dim", 0, 95, 40, "%"),
    range("backdrop", 0, 1, 0, ""),
    range("tint", 0, 100, 45, "%"),
    range("pattern", 0, 2, 1, ""),
    range("pattern_strength", 5, 100, 35, "%"),
    range("panel_opacity", 0, 100, 85, "%"),
    range("radius", 0, 20, 12, " px"),
    stepped(5, range("text_size", 85, 125, 100, "%")),
    range("weight", 0, 2, 1, ""),
    stepped(5, range("zoom", 100, 200, 100, "%")),
    range("office", 0, 1, 0, ""),
    range("sidebar_width", 180, 420, 264, " px"),
    range("details_width", 248, 420, 264, " px"),
    stepped(5, range("compress_quality", 10, 100, 75, "")),
    range("compress_by", 0, 1, 0, ""),
    range("jpg_method", 0, 1, 0, ""),
    range("png_method", 0, 1, 0, ""),
    range("webp_method", 0, 1, 0, ""),
    range("video_codec", 0, 3, 0, ""),
    range("side_by", 0, 1, 0, ""),
    range("convert_by", 0, 1, 0, ""),
    range("merge_paper", 0, 7, 2, ""),
    range("merge_turn", 0, 2, 0, ""),
    range("merge_margin", 0, 50, 0, " mm"),
    range("merge_per_sheet", 1, 16, 1, ""),
    range("merge_numbers", 0, 8, 0, ""),
    range("merge_frame", 0, 11, 0, ""),
    range("merge_shape", 0, 11, 0, ""),
    range("merge_fill", 0, 2, 0, ""),
    range("merge_fps", 0, 9, 0, ""),
    stepped(5, range("merge_video_quality", 10, 100, 100, "")),
    range("merge_join", 0, 2, 0, ""),
    range("merge_cross", 1, 50, 10, SECONDS),
    range("merge_sound_join", 0, 2, 0, ""),
    range("merge_sound_cross", 1, 100, 20, SECONDS),
    range("merge_fade", 0, 100, 0, SECONDS),
    range("merge_sound", 0, 4, 0, ""),
    range("pages_width", 110, 320, 176, " px"),
    range("preview_opacity", 0, 100, 100, "%"),
    range("preview_blur", 0, 60, 20, " px"),
    range("options_width", 248, 420, 264, " px"),
    range("preview_volume", 0, 100, 70, "%"),
    range("details_folded", 0, 32767, 0b1100_0000, ""),
    range("bulk_turn", 0, 3, 0, ""),
    range("bulk_mirror", 0, 2, 0, ""),
    range("bulk_shape", 0, 11, 0, ""),
    range("bulk_keep", 0, 8, 4, ""),
    range("bulk_trim", 0, 45, 0, "%"),
    range("bulk_size_by", 0, 4, 0, ""),
    stepped(20, range("bulk_size", 20, 8000, 1920, " px")),
    stepped(5, range("bulk_percent", 5, 400, 50, "%")),
    range("bulk_mark", 0, 2, 0, ""),
    range("bulk_mark_spot", 0, 8, 8, ""),
    range("bulk_mark_size", 2, 100, 25, "%"),
    stepped(5, range("bulk_mark_opacity", 5, 100, 60, "%")),
    range("bulk_mark_margin", 0, 25, 3, "%"),
    stepped(5, range("bulk_mark_angle", -90, 90, 0, "\u{B0}")),
    range("bulk_format", 0, 4, 0, ""),
    stepped(5, range("bulk_quality", 10, 100, 90, "")),
    range("bulk_first_number", 0, 999_999, 1, ""),
    range("bulk_case", 0, 2, 0, ""),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paint {
    Background,
    Accent,
    Text,
    /// The accent color of Compress.
    Compress,
    /// The accent color of Merge.
    Merge,
    /// The background of the large preview.
    Preview,
    /// The paper of a merged PDF.
    Page,
    /// The bars next to a video of another shape.
    Bars,
    /// The accent color of Bulk edit.
    Bulk,
    /// The letters of a watermark.
    Mark,
}

const PAINTS: [(&str, u32); 10] = [
    ("background_color", 0x0B0A10),
    ("accent_color", 0x7C5CFF),
    ("text_color", AUTO),
    ("compress_color", 0x14B8A6),
    ("merge_color", 0xF97316),
    ("preview_color", AUTO),
    ("merge_page_color", 0xFFFFFF),
    ("merge_bar_color", 0x000000),
    ("bulk_color", 0x3B82F6),
    ("bulk_mark_color", 0xFFFFFF),
];

/// How many mixed colors stay.
const MIXED: usize = 9;

/// A color that follows the background.
pub const AUTO: u32 = 0xFF00_0000;

/// Options that the user saved under a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// The tool, and for Merge the kind of files.
    pub scope: String,
    pub name: String,
    /// The options as in the settings file.
    pub values: Vec<(String, String)>,
}

impl Preset {
    /// Reads `scope|name|key=value;key=value`.
    fn parse(line: &str) -> Option<Preset> {
        let mut parts = line.splitn(3, '|');
        let (scope, name, values) = (parts.next()?.into(), parts.next()?.into(), parts.next()?);
        let values = values.split(';').filter_map(|v| v.split_once('=')).map(|(k, v)| (k.into(), v.replace("%3B", ";").replace("%25", "%"))).collect();
        Some(Preset { scope, name, values })
    }

    fn format(&self) -> String {
        let values: Vec<_> = self.values.iter().map(|(k, v)| format!("{k}={}", v.replace('%', "%25").replace(';', "%3B"))).collect();
        format!("preset={}|{}|{}\n", self.scope, self.name, values.join(";"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    flags: [bool; FLAGS.len()],
    nums: [i32; NUMS.len()],
    /// Red, green and blue as 0xRRGGBB.
    paints: [u32; PAINTS.len()],
    texts: [String; TEXTS.len()],
    /// `None` saves next to the original file.
    pub out_dir: Option<PathBuf>,
    /// The same for compressed files.
    pub compress_dir: Option<PathBuf>,
    /// The same for merged files.
    pub merge_dir: Option<PathBuf>,
    /// The same for files from Bulk edit.
    pub bulk_dir: Option<PathBuf>,
    /// The folders below the drop area, in the order of the user.
    pub folders: Vec<PathBuf>,
    pub image: Option<PathBuf>,
    /// Empty for the Windows font.
    pub font: String,
    pub favorites: Vec<String>,
    /// The colors that the user mixed for drawings and for the background of the large preview, the newest last.
    pub mixed: Vec<u32>,
    pub backdrops: Vec<u32>,
    pub presets: Vec<Preset>,
    pub keys: Keys,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            flags: FLAGS.map(|f| f.1),
            nums: std::array::from_fn(|i| NUMS[i].default),
            paints: PAINTS.map(|p| p.1),
            texts: Default::default(),
            out_dir: None,
            compress_dir: None,
            merge_dir: None,
            bulk_dir: None,
            folders: vec![],
            image: None,
            font: String::new(),
            favorites: ["png", "jpg", "pdf", "mp4", "mp3", "docx"].map(String::from).to_vec(),
            mixed: vec![],
            backdrops: vec![],
            presets: vec![],
            keys: Keys::default(),
        }
    }
}

fn file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Morphite").join(name))
}

fn write(name: &str, text: &str) {
    if let Some(path) = file(name) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

fn path_text(path: &Option<PathBuf>) -> String {
    path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
}

impl Settings {
    pub fn on(&self, flag: Flag) -> bool {
        self.flags[flag as usize]
    }

    pub fn set_flag(&mut self, flag: Flag, on: bool) {
        self.flags[flag as usize] = on;
    }

    pub fn num(&self, num: Num) -> i32 {
        self.nums[num as usize]
    }

    /// A number from 0 to 1, for settings in percent.
    pub fn part(&self, num: Num) -> f32 {
        self.num(num) as f32 / 100.0
    }

    pub fn set_num(&mut self, num: Num, value: i32) {
        let r = num.range();
        self.nums[num as usize] = value.clamp(r.min, r.max);
    }

    /// A setting in tenths of a second, in seconds.
    pub fn seconds(&self, num: Num) -> f64 {
        self.num(num) as f64 / 10.0
    }

    /// Sets one line of the settings file, such as "merge_paper" and "2". Returns false for a bad name or value.
    pub fn set_line(&mut self, key: &str, value: &str) -> bool {
        if let Some(i) = FLAGS.iter().position(|f| f.0 == key) {
            self.flags[i] = value == "1";
            return matches!(value, "0" | "1");
        }
        if let Some(i) = PAINTS.iter().position(|p| p.0 == key) {
            let color = u32::from_str_radix(value.trim_start_matches('#'), 16).ok().filter(|c| *c <= 0xFF_FFFF);
            self.paints[i] = color.unwrap_or(self.paints[i]);
            return color.is_some();
        }
        if let Some(i) = TEXTS.iter().position(|t| *t == key) {
            self.texts[i] = value.into();
            return true;
        }
        let Some(i) = NUMS.iter().position(|n| n.key == key) else { return false };
        let Some(v) = value.parse().ok().filter(|v| (NUMS[i].min..=NUMS[i].max).contains(v)) else { return false };
        self.nums[i] = v;
        true
    }

    pub fn text(&self, text: Text) -> &str {
        &self.texts[text as usize]
    }

    pub fn set_text(&mut self, text: Text, value: String) {
        // The file has one line for each setting.
        self.texts[text as usize] = value.replace(['\r', '\n'], " ");
    }

    pub fn paint(&self, paint: Paint) -> u32 {
        self.paints[paint as usize]
    }

    pub fn set_paint(&mut self, paint: Paint, color: u32) {
        self.paints[paint as usize] = color;
    }

    /// The colors that the user mixed, for the background or for drawings.
    pub fn own_colors(&mut self, back: bool) -> &mut Vec<u32> {
        if back { &mut self.backdrops } else { &mut self.mixed }
    }

    /// Keeps a color that the user mixed. A full list drops its oldest one.
    pub fn add_color(&mut self, color: u32, back: bool) {
        let own = self.own_colors(back);
        if !own.contains(&color) {
            own.push(color);
            if own.len() > MIXED {
                own.remove(0);
            }
        }
    }

    pub fn load() -> Self {
        // Morphite was called Local Convert before its first release.
        if let Some(new) = file("").filter(|d| !d.exists()) {
            let _ = std::fs::rename(new.with_file_name("LocalConvert"), new);
        }
        file("settings.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        let path = |v: &str| (!v.is_empty()).then(|| PathBuf::from(v));
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "out_dir" => s.out_dir = path(value),
                "compress_dir" => s.compress_dir = path(value),
                "merge_dir" => s.merge_dir = path(value),
                "bulk_dir" => s.bulk_dir = path(value),
                "folder" => s.folders.extend(path(value)),
                "image" => s.image = path(value),
                "preset" => s.presets.extend(Preset::parse(value)),
                // Until 0.16.0 this was a choice between 1, 2 and 4.
                "merge_sheet" => s.set_num(Num::MergeSheet, match value { "1" => 2, "2" => 4, _ => 1 }),
                "font" => s.font = value.into(),
                "mixed_colors" | "mixed_backgrounds" => {
                    let colors = value.split(',').filter_map(|v| u32::from_str_radix(v, 16).ok());
                    *s.own_colors(key == "mixed_backgrounds") = colors.filter(|c| *c <= 0xFF_FFFF).take(MIXED).collect();
                }
                "favorites" => s.favorites = value.split(',').filter(|v| !v.is_empty()).map(String::from).collect(),
                _ => s.keys.parse_line(key, value),
            }
            if let Some(i) = TEXTS.iter().position(|t| *t == key) {
                s.texts[i] = value.into();
            }
            if let Some(i) = FLAGS.iter().position(|f| f.0 == key) {
                s.flags[i] = value == "1";
            }
            if let (Some(i), Ok(v)) = (NUMS.iter().position(|n| n.key == key), value.parse::<i32>()) {
                s.nums[i] = v.clamp(NUMS[i].min, NUMS[i].max);
            }
            if let Some(i) = PAINTS.iter().position(|p| p.0 == key) {
                s.paints[i] = match u32::from_str_radix(value, 16) {
                    Ok(v) if v <= 0xFF_FFFF => v,
                    _ => PAINTS[i].1,
                };
            }
        }
        // Until 0.18.0 the pages kept their size at first, and the file had this line. A4 is the first choice now.
        if text.contains("merge_bookmarks=") && s.num(Num::MergePaper) == 0 {
            s.set_num(Num::MergePaper, 2);
        }
        // Version 0.1.0 had one folder and no list.
        if let Some(dir) = s.out_dir.clone() {
            s.add_folder(Tool::Convert, dir);
        }
        s
    }

    /// Adds a folder to the list, if it is new, and saves the files of this tool there from now on.
    pub fn add_folder(&mut self, tool: Tool, folder: PathBuf) {
        if !self.folders.contains(&folder) {
            self.folders.push(folder.clone());
        }
        *self.dir_mut(tool) = Some(folder);
    }

    /// Where a tool saves its files. `None` is next to the original file.
    pub fn dir(&self, tool: Tool) -> &Option<PathBuf> {
        match tool {
            Tool::Convert => &self.out_dir,
            Tool::Compress => &self.compress_dir,
            Tool::Merge => &self.merge_dir,
            Tool::Bulk => &self.bulk_dir,
        }
    }

    pub fn dir_mut(&mut self, tool: Tool) -> &mut Option<PathBuf> {
        match tool {
            Tool::Convert => &mut self.out_dir,
            Tool::Compress => &mut self.compress_dir,
            Tool::Merge => &mut self.merge_dir,
            Tool::Bulk => &mut self.bulk_dir,
        }
    }

    /// Removes a folder from the list. The folder on the disk stays.
    pub fn remove_folder(&mut self, i: usize) {
        if i >= self.folders.len() {
            return;
        }
        let folder = self.folders.remove(i);
        for dir in [&mut self.out_dir, &mut self.compress_dir, &mut self.merge_dir, &mut self.bulk_dir] {
            dir.take_if(|d| *d == folder);
        }
    }

    pub fn move_folder(&mut self, from: usize, to: usize) {
        if from.max(to) < self.folders.len() {
            let folder = self.folders.remove(from);
            self.folders.insert(to, folder);
        }
    }

    fn format(&self) -> String {
        let colors = |own: &[u32]| own.iter().map(|c| format!("{c:06X}")).collect::<Vec<_>>().join(",");
        let mut text = format!(
            "out_dir={}\ncompress_dir={}\nmerge_dir={}\nbulk_dir={}\nimage={}\nfont={}\nfavorites={}\nmixed_colors={}\nmixed_backgrounds={}\n",
            path_text(&self.out_dir),
            path_text(&self.compress_dir),
            path_text(&self.merge_dir),
            path_text(&self.bulk_dir),
            path_text(&self.image),
            self.font,
            self.favorites.join(","),
            colors(&self.mixed),
            colors(&self.backdrops)
        );
        for folder in &self.folders {
            text += &format!("folder={}\n", folder.display());
        }
        text += &self.presets.iter().map(Preset::format).collect::<String>();
        for (f, on) in FLAGS.iter().zip(self.flags) {
            text += &format!("{}={}\n", f.0, on as u8);
        }
        for (t, v) in TEXTS.iter().zip(&self.texts) {
            text += &format!("{t}={v}\n");
        }
        for (n, v) in NUMS.iter().zip(self.nums) {
            text += &format!("{}={v}\n", n.key);
        }
        for (p, v) in PAINTS.iter().zip(self.paints) {
            text += &if v == AUTO { format!("{}=auto\n", p.0) } else { format!("{}={v:06X}\n", p.0) };
        }
        text + &self.keys.format()
    }

    pub fn save(&self) {
        write("settings.txt", &self.format());
    }
}

impl Flag {
    /// The name in the settings file.
    pub fn key(self) -> &'static str {
        FLAGS[self as usize].0
    }
}

impl Text {
    pub fn key(self) -> &'static str {
        TEXTS[self as usize]
    }
}

impl Paint {
    pub fn key(self) -> &'static str {
        PAINTS[self as usize].0
    }
}

impl Num {
    pub fn range(self) -> &'static Range {
        &NUMS[self as usize]
    }
}

/// A finished file in the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    /// Seconds since 1970.
    pub time: u64,
    /// The tool that made the file.
    pub tool: Tool,
    pub from: String,
    pub path: PathBuf,
}

pub const MAX_RECENT: usize = 30;

/// Reads lines of `time|tool|from|path`. Lines from before 0.9 have no tool and come from Convert.
fn parse_recent(text: &str) -> Vec<Recent> {
    let line = |l: &str| {
        let parts: Vec<&str> = l.splitn(4, '|').collect();
        let (tool, rest) = match parts.as_slice() {
            [_, "compress", ..] if parts.len() == 4 => (Tool::Compress, &parts[2..]),
            [_, "merge", ..] if parts.len() == 4 => (Tool::Merge, &parts[2..]),
            [_, "bulk", ..] if parts.len() == 4 => (Tool::Bulk, &parts[2..]),
            [_, "convert", ..] if parts.len() == 4 => (Tool::Convert, &parts[2..]),
            // A path cannot hold "|", so an old line splits into three parts.
            _ => (Tool::Convert, &parts[1..]),
        };
        let [from, path] = rest else { return None };
        Some(Recent { time: parts[0].parse().ok()?, tool, from: (*from).into(), path: path.into() })
    };
    text.lines().filter_map(line).take(MAX_RECENT).collect()
}

fn format_recent(list: &[Recent]) -> String {
    let tool = |t: Tool| match t {
        Tool::Convert => "convert",
        Tool::Compress => "compress",
        Tool::Merge => "merge",
        Tool::Bulk => "bulk",
    };
    list.iter().map(|r| format!("{}|{}|{}|{}\n", r.time, tool(r.tool), r.from, Path::display(&r.path))).collect()
}

pub fn load_recent() -> Vec<Recent> {
    file("recent.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse_recent(&t)).unwrap_or_default()
}

/// Writes the list, or deletes the file when there is nothing to keep.
pub fn save_recent(list: &[Recent]) {
    if !list.is_empty() {
        write("recent.txt", &format_recent(list));
    } else if let Some(path) = file("recent.txt") {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Action, Combo};

    #[test]
    fn round_trips() {
        let mut s = Settings { out_dir: Some("C:/a=b".into()), folders: vec!["C:/a=b".into()], font: "Arial".into(), favorites: vec![], mixed: vec![0x00FF10, 0xABCDEF], backdrops: vec![0x102030], presets: vec![Preset { scope: "convert".into(), name: "Web = small; 50%".into(), values: vec![("to".into(), "webp".into()), ("side".into(), "1080".into()), ("bulk_mark_text".into(), "50%; = %3B".into())] }], ..Default::default() };
        s.set_flag(Flag::Quiet, true);
        s.set_num(Num::Zoom, 125);
        s.set_paint(Paint::Text, 0x00FF10);
        s.set_text(Text::Mark, "a = b\nc".into());
        s.keys.set(Action::Convert, Combo::new(true, false, false, 0x47)).unwrap();
        assert_eq!(Settings::parse(&s.format()), s);
        assert_eq!(Settings::parse(&Settings::default().format()), Settings::default());
    }

    #[test]
    fn one_line_sets_a_color() {
        let mut s = Settings::default();
        assert!(s.set_line("merge_page_color", "#FBF4E4") && s.paint(Paint::Page) == 0xFBF4E4);
        assert!(!s.set_line("merge_page_color", "red") && s.paint(Paint::Page) == 0xFBF4E4);
        assert!(s.set_line("merge_paper", "7") && !s.set_line("merge_paper", "8"));
    }

    #[test]
    fn folders_keep_their_order() {
        let mut s = Settings::parse("out_dir=C:/old");
        assert_eq!(s.folders, [PathBuf::from("C:/old")]);
        s.add_folder(Tool::Convert, "C:/b".into());
        s.add_folder(Tool::Compress, "C:/c".into());
        s.add_folder(Tool::Convert, "C:/b".into());
        s.move_folder(2, 0);
        s.move_folder(0, 3);
        assert_eq!(s.folders, ["C:/c", "C:/old", "C:/b"].map(PathBuf::from));
        assert_eq!(Settings::parse(&s.format()), s);
        s.remove_folder(0);
        assert_eq!((&s.out_dir, &s.compress_dir), (&Some("C:/b".into()), &None));
        s.remove_folder(1);
        assert_eq!((s.out_dir, s.folders.len()), (None, 1));
    }

    #[test]
    fn bad_values_fall_back() {
        let s = Settings::parse("zoom=9000\ntint=x\nbackground_color=zzz\ntext_color=auto\nquiet=1");
        assert_eq!(s.num(Num::Zoom), 200);
        assert_eq!(s.num(Num::Tint), 45);
        assert_eq!(s.paint(Paint::Background), 0x0B0A10);
        assert_eq!(s.paint(Paint::Text), AUTO);
        assert!(s.on(Flag::Quiet));
    }

    #[test]
    fn recent_files_round_trip() {
        let list = vec![
            Recent { time: 5, tool: Tool::Compress, from: "PNG".into(), path: "C:/a|b.png".into() },
            Recent { time: 6, tool: Tool::Convert, from: "PNG".into(), path: "C:/c.jpg".into() },
        ];
        assert_eq!(parse_recent(&format_recent(&list)), list);
        let old = Recent { time: 7, tool: Tool::Convert, from: "PNG".into(), path: "C:/d.jpg".into() };
        assert_eq!(parse_recent("7|PNG|C:/d.jpg\n"), [old]);
    }
}
