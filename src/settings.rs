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
}

/// What the main window does with the files.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Convert,
    /// Makes files smaller and keeps their format.
    Compress,
    /// Joins several files into one.
    Merge,
}

const FLAGS: [(&str, bool); 20] = [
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
}

pub struct Range {
    key: &'static str,
    pub min: i32,
    pub max: i32,
    default: i32,
    pub unit: &'static str,
    /// The slider moves in steps of this size. The user can type the numbers between them.
    pub step: i32,
}

impl Range {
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

const NUMS: [Range; 24] = [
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
}

const PAINTS: [(&str, u32); 5] = [
    ("background_color", 0x0B0A10),
    ("accent_color", 0x7C5CFF),
    ("text_color", AUTO),
    ("compress_color", 0x14B8A6),
    ("merge_color", 0xF97316),
];

/// The text color that follows the background.
pub const AUTO: u32 = 0xFF00_0000;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    flags: [bool; FLAGS.len()],
    nums: [i32; NUMS.len()],
    /// Red, green and blue as 0xRRGGBB.
    paints: [u32; PAINTS.len()],
    /// `None` saves next to the original file.
    pub out_dir: Option<PathBuf>,
    /// The same for compressed files.
    pub compress_dir: Option<PathBuf>,
    /// The same for merged files.
    pub merge_dir: Option<PathBuf>,
    /// The folders below the drop area, in the order of the user.
    pub folders: Vec<PathBuf>,
    pub image: Option<PathBuf>,
    /// Empty for the Windows font.
    pub font: String,
    pub favorites: Vec<String>,
    pub keys: Keys,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            flags: FLAGS.map(|f| f.1),
            nums: std::array::from_fn(|i| NUMS[i].default),
            paints: PAINTS.map(|p| p.1),
            out_dir: None,
            compress_dir: None,
            merge_dir: None,
            folders: vec![],
            image: None,
            font: String::new(),
            favorites: ["png", "jpg", "pdf", "mp4", "mp3", "docx"].map(String::from).to_vec(),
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

    pub fn paint(&self, paint: Paint) -> u32 {
        self.paints[paint as usize]
    }

    pub fn set_paint(&mut self, paint: Paint, color: u32) {
        self.paints[paint as usize] = color;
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
                "folder" => s.folders.extend(path(value)),
                "image" => s.image = path(value),
                "font" => s.font = value.into(),
                "favorites" => s.favorites = value.split(',').filter(|v| !v.is_empty()).map(String::from).collect(),
                _ => s.keys.parse_line(key, value),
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
        }
    }

    pub fn dir_mut(&mut self, tool: Tool) -> &mut Option<PathBuf> {
        match tool {
            Tool::Convert => &mut self.out_dir,
            Tool::Compress => &mut self.compress_dir,
            Tool::Merge => &mut self.merge_dir,
        }
    }

    /// Removes a folder from the list. The folder on the disk stays.
    pub fn remove_folder(&mut self, i: usize) {
        if i >= self.folders.len() {
            return;
        }
        let folder = self.folders.remove(i);
        for dir in [&mut self.out_dir, &mut self.compress_dir, &mut self.merge_dir] {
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
        let mut text = format!(
            "out_dir={}\ncompress_dir={}\nmerge_dir={}\nimage={}\nfont={}\nfavorites={}\n",
            path_text(&self.out_dir),
            path_text(&self.compress_dir),
            path_text(&self.merge_dir),
            path_text(&self.image),
            self.font,
            self.favorites.join(",")
        );
        for folder in &self.folders {
            text += &format!("folder={}\n", folder.display());
        }
        for (f, on) in FLAGS.iter().zip(self.flags) {
            text += &format!("{}={}\n", f.0, on as u8);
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
        let mut s = Settings { out_dir: Some("C:/a=b".into()), folders: vec!["C:/a=b".into()], font: "Arial".into(), favorites: vec![], ..Default::default() };
        s.set_flag(Flag::Quiet, true);
        s.set_num(Num::Zoom, 125);
        s.set_paint(Paint::Text, 0x00FF10);
        s.keys.set(Action::Convert, Combo::new(true, false, false, 0x47)).unwrap();
        assert_eq!(Settings::parse(&s.format()), s);
        assert_eq!(Settings::parse(&Settings::default().format()), Settings::default());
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
