//! Presets: sets of options that the user saved under a name. A button at the end of the details opens their menu.

use super::gfx::{Align::*, Canvas, Font::*, Rect, rect};
use super::merge::field;
use super::photo::PHOTO_NUMS;
use super::state::{Hit, Knob, Menu, State};
use super::studio::{ASCII_FLAGS, ASCII_NUMS, ASCII_PAINTS, GIF_FLAGS, GIF_NUMS, GIF_PAINTS};
use super::view::*;
use crate::engine::media::{FRAMES, RATES, SHAPES};
use crate::engine::options::{Control, Options, goal_text};
use crate::formats::by_name;
use morphite_pixels::ascii::{PALETTES, Style};
use morphite_pixels::effects::{EFFECTS, FILTERS};
use crate::settings::{Flag, Num, Paint, Preset, SECONDS, Settings, Tool};

/// What a button of the menu does. The number is the place in `Settings::presets`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PresetDo {
    Menu,
    Save,
    /// Puts the options on screen into an old preset.
    Update(usize),
    Rename(usize),
    Delete(usize),
    /// Brings the last deleted one back.
    Restore,
}

/// The longest name.
pub const LONGEST: usize = 40;
/// The rows that the menu shows at once.
pub const ROWS: usize = 7;
const WIDE: f32 = 300.0;
const FOOT: f32 = 38.0;
const EMPTY: f32 = 62.0;

type Values = Vec<(String, String)>;

/// What a preset holds, by its tool.
struct Parts {
    controls: &'static [(&'static str, Control)],
    nums: &'static [Num],
    flags: &'static [Flag],
    paints: &'static [Paint],
    /// All numbers from the first to the last.
    span: Option<(Num, Num)>,
}

fn parts(scope: &str) -> Parts {
    match scope {
        "convert" => Parts {
            controls: &[
                ("quality", Control::Quality),
                ("goal", Control::Goal),
                ("side", Control::Side),
                ("fps", Control::Fps),
                ("kbps", Control::Kbps),
                ("dpi", Control::Dpi),
            ],
            nums: &[Num::ConvertBy, Num::SideBy],
            flags: &[Flag::Strip],
            paints: &[],
            span: None,
        },
        "compress" => Parts {
            controls: &[("goal", Control::Goal), ("side", Control::Side), ("fps", Control::Fps), ("kbps", Control::Kbps)],
            nums: &[Num::Quality, Num::CompressBy, Num::JpgMethod, Num::PngMethod, Num::WebpMethod, Num::VideoCodec, Num::SideBy],
            flags: &[Flag::Strip],
            paints: &[],
            span: None,
        },
        "gif" => Parts { controls: &[], nums: &[], flags: GIF_FLAGS, paints: GIF_PAINTS, span: Some(GIF_NUMS) },
        "ascii" => Parts { controls: &[], nums: &[], flags: ASCII_FLAGS, paints: ASCII_PAINTS, span: Some(ASCII_NUMS) },
        "photo" => Parts { controls: &[], nums: &[], flags: &[], paints: &[], span: Some(PHOTO_NUMS) },
        "merge_video" => Parts {
            controls: &[],
            nums: &[Num::MergeFrame, Num::MergeShape, Num::MergeFps, Num::MergeFill, Num::MergeQuality, Num::MergeFade],
            flags: &[Flag::MergeLevel, Flag::MergeMute, Flag::MergeChapters, Flag::Strip],
            paints: &[Paint::Bars],
            span: None,
        },
        "merge_audio" => Parts {
            controls: &[],
            nums: &[Num::MergeSound, Num::MergeSoundJoin, Num::MergeSoundCross, Num::MergeFade],
            flags: &[Flag::MergeLevel, Flag::MergeTrim, Flag::SoundChapters, Flag::Strip],
            paints: &[],
            span: None,
        },
        _ => Parts {
            controls: &[],
            nums: &[Num::PdfPaper, Num::PdfTurn, Num::PdfMargin, Num::PdfSheet, Num::PdfNumbers],
            flags: &[Flag::Strip],
            paints: &[Paint::Page],
            span: None,
        },
    }
}

/// The options as the settings file writes them.
fn values(scope: &str, to: Option<&str>, options: &Options, set: &Settings) -> Values {
    let own = parts(scope);
    let mut all: Values = to.map(|t| ("to".to_string(), t.to_string())).into_iter().collect();
    all.extend(own.controls.iter().map(|c| (c.0.to_string(), options.get(c.1).to_string())));
    all.extend(own.nums.iter().map(|n| (n.range().key.to_string(), set.num(*n).to_string())));
    all.extend(own.span.into_iter().flat_map(|(a, b)| set.num_values(a, b)).map(|(key, value)| (key.to_string(), value.to_string())));
    if scope == "ascii" {
        // The user's own letters can be the ones that divide a preset in the file.
        all.push(("ascii_letters_hex".into(), set.letters.bytes().map(|b| format!("{b:02x}")).collect()));
    }
    all.extend(own.flags.iter().map(|f| (f.key().to_string(), (set.on(*f) as u8).to_string())));
    all.extend(own.paints.iter().map(|p| (p.key().to_string(), format!("{:06X}", set.paint(*p)))));
    all
}

fn find<'a>(list: &'a Values, key: &str) -> Option<&'a str> {
    list.iter().find(|v| v.0 == key).map(|v| v.1.as_str())
}

impl State {
    /// The tool that a preset belongs to.
    fn preset_scope(&self) -> Option<&'static str> {
        Some(match self.tool {
            Tool::Convert => "convert",
            Tool::Compress => "compress",
            Tool::Gif => "gif",
            Tool::Ascii => "ascii",
            Tool::Photo => "photo",
            Tool::Pdf => "merge_pages",
            Tool::Video => "merge_video",
            Tool::Audio => "merge_audio",
            Tool::Compare => return None,
        })
    }

    /// The presets that the menu shows, as places in the settings.
    pub fn preset_rows(&self) -> Vec<usize> {
        let scope = self.preset_scope();
        (0..self.settings.presets.len()).filter(|i| Some(self.settings.presets[*i].scope.as_str()) == scope).collect()
    }

    /// The options on screen.
    fn preset_now(&self) -> Option<Preset> {
        let scope = self.preset_scope()?;
        let to = match self.tool {
            Tool::Convert | Tool::Pdf | Tool::Video | Tool::Audio => Some(self.target?.id),
            _ => None,
        };
        let mut options = self.options;
        // Without a choice of the user, the size comes from the files. The preset keeps that size.
        options.goal = if self.by_size() { self.goal() } else { 0 };
        let values = values(scope, to, &options, &self.settings);
        Some(Preset { scope: scope.into(), name: String::new(), values })
    }

    /// True if the options on screen are those of the preset. One from an older version can miss some.
    fn preset_on(&self, i: usize) -> bool {
        let (Some(now), Some(p)) = (self.preset_now(), self.settings.presets.get(i)) else { return false };
        let first = values(&p.scope, None, &Options::default(), &Settings::default());
        now.scope == p.scope && now.values.iter().all(|(k, v)| find(&p.values, k).or(find(&first, k)) == Some(v))
    }

    fn preset_fits(&self, i: usize) -> bool {
        let to = self.settings.presets.get(i).map(|p| find(&p.values, "to"));
        to.is_some_and(|to| to.is_none_or(|t| by_name(t).is_some_and(|f| self.fits(f))))
    }

    /// Sets all options of the preset. The chosen part of a file stays.
    pub fn use_preset(&mut self, i: usize) -> bool {
        if self.running.is_some() || !self.preset_fits(i) {
            return false;
        }
        let p = self.settings.presets[i].clone();
        let own = parts(&p.scope);
        let first = values(&p.scope, None, &Options::default(), &Settings::default());
        self.options = Options { range: self.options.range, ..Default::default() };
        if let Some(to) = find(&p.values, "to").and_then(by_name) {
            self.target = Some(to);
        }
        for (key, normal) in &first {
            let value = find(&p.values, key).unwrap_or(normal);
            match own.controls.iter().find(|c| c.0 == key) {
                Some((_, control)) => {
                    if let Ok(v) = value.parse() {
                        self.options.set(*control, v);
                    }
                }
                // A value that someone wrote into the file by hand can be wrong.
                None if self.settings.set_line(key, value) => {}
                None => {
                    self.settings.set_line(key, normal);
                }
            }
        }
        true
    }

    /// Saves the options on screen as a new preset. Returns its place.
    pub fn save_preset(&mut self) -> Option<usize> {
        let mut new = self.preset_now()?;
        let words = words(&new);
        new.name = words.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
        if new.name.is_empty() {
            new.name = "My options".into();
        }
        self.settings.presets.push(new);
        Some(self.settings.presets.len() - 1)
    }

    pub fn update_preset(&mut self, i: usize) {
        if let (Some(now), Some(old)) = (self.preset_now(), self.settings.presets.get_mut(i))
            && now.scope == old.scope
        {
            old.values = now.values;
        }
    }

    pub fn delete_preset(&mut self, i: usize) {
        if i < self.settings.presets.len() {
            self.gone_preset = Some((i, self.settings.presets.remove(i)));
        }
    }

    pub fn restore_preset(&mut self) {
        if let Some((i, old)) = self.gone_preset.take() {
            let i = i.min(self.settings.presets.len());
            self.settings.presets.insert(i, old);
        }
    }
}

/// What a preset changes, in a few words.
fn words(p: &Preset) -> Vec<String> {
    let first = values(&p.scope, None, &Options::default(), &Settings::default());
    let get = |key: &str| find(&p.values, key).or(find(&first, key)).unwrap_or("");
    let num = |key: &str| get(key).parse::<i32>().unwrap_or(0);
    let named = |list: Vec<(i32, &str)>, key: &str| list.into_iter().find(|n| n.0 == num(key)).map_or("", |n| n.1).to_string();
    let by_size = num("convert_by") + num("compress_by") > 0;
    let seconds = |key: &str| format!("{}{SECONDS}", num(key) as f32 / 10.0);
    let mut all = vec![];
    for (key, value) in &p.values {
        let same = find(&first, key) == Some(value);
        let word = match key.as_str() {
            "to" => by_name(value).map_or(value.to_uppercase(), |f| f.name.into()),
            "compress_quality" if !by_size => format!("quality {value}"),
            "goal" if by_size => goal_text(num("goal").max(0) as u32),
            "merge_paper" => super::merge::paper_name(num(key)).into(),
            // The other options say something only if the user changed them.
            _ if same => continue,
            "quality" if !by_size => format!("quality {value}"),
            "side" => format!("{value} px {}", if num("side_by") == 1 { "high" } else { "wide" }),
            "fps" => format!("{value} fps"),
            "kbps" => format!("{value} kbps"),
            "dpi" => format!("{value} dpi"),
            "strip_metadata" => "no metadata".into(),
            "jpg_method" if !by_size => "JPG optimized".into(),
            "png_method" if !by_size => "PNG optimized".into(),
            "webp_method" if !by_size => "WebP lossless".into(),
            "video_codec" => ["", "H.264", "H.265", "AV1"][num(key).clamp(0, 3) as usize].into(),
            "merge_turn" => ["", "portrait", "landscape"][num(key).clamp(0, 2) as usize].into(),
            "merge_margin" => format!("{value} mm margin"),
            "merge_per_sheet" => format!("{value} on a sheet"),
            "merge_numbers" => "page numbers".into(),
            "gif_effect" => EFFECTS[num(key).clamp(0, 69) as usize].name.into(),
            "gif_filter" => format!("{} filter", FILTERS[num(key).clamp(0, 8) as usize]),
            "gif_width" => format!("{value} px wide"),
            "gif_fps" | "ascii_fps" => format!("{value} fps"),
            "gif_format" => ["GIF", "MP4", "WebP"][num(key).clamp(0, 2) as usize].into(),
            "gif_key" => "clear background".into(),
            "photo_filter" => format!("{} filter", crate::engine::photo::FILTERS[num(key).clamp(0, 16) as usize].name),
            "photo_exposure" => (if num(key) > 0 { "lighter" } else { "darker" }).into(),
            "photo_contrast" => (if num(key) > 0 { "more contrast" } else { "less contrast" }).into(),
            "photo_warmth" => (if num(key) > 0 { "warmer" } else { "cooler" }).into(),
            "photo_saturation" | "photo_vibrance" => (if num(key) > 0 { "more color" } else { "less color" }).into(),
            "photo_sharpen" => "sharper".into(),
            "ascii_style" => Style::ALL[num(key).clamp(0, 13) as usize].name().into(),
            "ascii_columns" => format!("{value} columns"),
            "ascii_palette" => format!("{} colors", PALETTES[num(key).clamp(0, 7) as usize].0),
            "ascii_keep" => "on the picture".into(),
            "ascii_animate" => "animated".into(),
            "merge_page_color" => format!("paper #{value}"),
            "merge_frame" => named(FRAMES.iter().map(|f| (f.0, f.1)).collect(), key),
            "merge_shape" => named(SHAPES.iter().map(|f| (f.0, f.1)).collect(), key),
            "merge_fps" => named(RATES.iter().map(|f| (f.0, f.1)).collect(), key) + " fps",
            "merge_fill" => ["", "blurred sides", "cropped"][num(key).clamp(0, 2) as usize].into(),
            "merge_bar_color" if num("merge_fill") == 0 => format!("bars #{value}"),
            "merge_video_quality" => format!("quality {value}"),
            "merge_sound" => format!("{} kbps", ["", "256", "192", "128", "96"][num(key).clamp(0, 4) as usize]),
            "merge_sound_join" => format!("{} {}", seconds("merge_sound_cross"), if num(key) == 1 { "crossfade" } else { "silence" }),
            "merge_fade" => format!("{} fade", seconds(key)),
            "merge_level" => "same loudness".into(),
            "merge_mute" => "no sound".into(),
            "merge_trim" => "silence cut".into(),
            "merge_chapters" => "chapters".into(),
            "merge_sound_chapters" => "no chapters".into(),
            _ => continue,
        };
        all.push(word);
    }
    if let Some(first) = all.first_mut()
        && let Some(letter) = first.chars().next()
    {
        *first = letter.to_uppercase().collect::<String>() + &first[letter.len_utf8()..];
    }
    all
}

/// The size of the menu. It grows with the presets.
pub fn menu_size(s: &State) -> (f32, f32) {
    let rows = s.preset_rows().len();
    let list = if rows == 0 { EMPTY } else { rows.min(ROWS) as f32 * ROW };
    let back = if s.gone_preset.is_some() { FOOT } else { 0.0 };
    (WIDE, 6.0 + list + 7.0 + back + FOOT + 6.0)
}

/// The place of the rows.
pub fn list(rows: usize) -> Rect {
    rect(0.0, 6.0, WIDE, rows.min(ROWS) as f32 * ROW)
}

/// Draws the presets of the open tool. A click on one sets its options.
pub fn menu(c: &mut Canvas, s: &State, menu: &Menu, hits: &mut Hits) {
    menu_background(c, s);
    let rows = s.preset_rows();
    let area = list(rows.len());
    let mut y = area.y + area.h;
    if rows.is_empty() {
        c.paragraph("Save the options that you use often. One click sets all of them again.", rect(16.0, 16.0, WIDE - 32.0, 40.0), 12.5, c.t.ink(DIM));
        y = 6.0 + EMPTY;
    }
    c.clip(area);
    hits.range = Some((area.y, area.y + area.h));
    for (row, i) in rows.iter().copied().enumerate() {
        let r = rect(6.0, area.y + row as f32 * ROW - menu.scroll, WIDE - 12.0, ROW);
        if r.y + r.h < area.y || r.y > area.y + area.h {
            continue;
        }
        let p = &s.settings.presets[i];
        if s.edit.as_ref().is_some_and(|e| e.knob == Knob::Preset(i)) {
            field(c, s, hits, rect(r.x + 2.0, r.y + 4.0, r.w - 4.0, 30.0), "", "", Knob::Preset(i));
            continue;
        }
        let (on, fits) = (s.preset_on(i), s.preset_fits(i));
        hits.add(r, Hit::Row(row));
        let chosen = row == menu.selected;
        if chosen {
            c.fill(r, 6.0, c.t.ink(0.09));
        }
        if on {
            c.icon('\u{E73E}', rect(r.x + 7.0, r.y, 16.0, r.h), 11.0, c.t.accent.mix(c.t.ink, 0.2).alpha(1.0));
        }
        let mut right = r.x + r.w - 4.0;
        let mut about = None;
        if chosen {
            let mut buttons = vec![('\u{E74D}', PresetDo::Delete(i), "Delete"), ('\u{E70F}', PresetDo::Rename(i), "Rename")];
            // Nothing to save if the options are the same already.
            if !on && s.preset_now().is_some() {
                buttons.push(('\u{E74E}', PresetDo::Update(i), "Save the current options here"));
            }
            for (icon, what, text) in buttons {
                let b = rect(right - 28.0, r.y + 5.0, 28.0, 28.0);
                let hover = hits.add(b, Hit::Preset(what));
                if hover {
                    c.fill(b, 6.0, c.t.ink(0.12));
                    about = Some(text.to_string());
                }
                c.icon(icon, b, 12.5, c.t.ink(if hover { TEXT } else { DIM }));
                right -= 28.0;
            }
        }
        let x = r.x + 28.0;
        let about = about.unwrap_or_else(|| if fits { words(p).join(", ") } else { "Not for these files".into() });
        c.text(&p.name, rect(x, r.y + 2.0, right - x - 4.0, 19.0), if on { Medium } else { Regular }, 13.0, Left, c.t.ink(if fits { TEXT } else { FAINT }));
        c.text(&about, rect(x, r.y + 19.0, right - x - 4.0, 16.0), Regular, 11.0, Left, c.t.ink(if fits { DIM } else { FAINT - 0.06 }));
    }
    hits.range = None;
    c.unclip();
    if rows.len() > ROWS {
        scroll_bar(c, area, rows.len() as f32 * ROW, menu.scroll);
    }
    c.fill(rect(0.0, y + 3.0, WIDE, 1.0), 0.0, c.t.ink(0.1));
    y += 7.0;
    let mut line = |c: &mut Canvas, icon: char, text: &str, what: PresetDo, can: bool| {
        let r = rect(6.0, y, WIDE - 12.0, FOOT);
        if can && hits.add(r, Hit::Preset(what)) {
            c.fill(r, 6.0, c.t.ink(0.09));
        }
        let ink = c.t.ink(if can { TEXT } else { FAINT });
        c.icon(icon, rect(r.x + 7.0, r.y, 16.0, r.h), 12.0, ink);
        c.text(text, rect(r.x + 28.0, r.y, r.w - 34.0, r.h), Regular, 13.0, Left, ink);
        y += FOOT;
    };
    if let Some((_, old)) = &s.gone_preset {
        line(c, glyph::UNDO, &format!("Bring back \"{}\"", old.name), PresetDo::Restore, true);
    }
    let (text, can) = match s.preset_now() {
        None => ("Choose a format to save the options", false),
        // The same options twice would only make the list longer.
        Some(_) if rows.iter().any(|i| s.preset_on(*i)) => ("The current options are saved", false),
        Some(_) => ("Save the current options", true),
    };
    line(c, glyph::ADD, text, PresetDo::Save, can);
}

/// The height of the lower end of the details with the presets and the button that resets the options.
pub const FOOTER: f32 = 54.0;

/// True if the details have something to save, to set or to reset.
pub fn has_footer(s: &State) -> bool {
    s.preset_scope().is_some() && (!s.files.is_empty() || !s.preset_rows().is_empty()) || s.options_changed()
}

/// Draws the button of the presets and the one that resets the options.
pub fn footer(c: &mut Canvas, s: &mut State, hits: &mut Hits, r: Rect) {
    c.fill(rect(r.x + 1.0, r.y, r.w - 1.0, 1.0), 0.0, c.t.ink(0.11));
    let all = rect(r.x + 16.0, r.y + 11.0, r.w - 32.0, 32.0);
    let plate = |c: &mut Canvas, b: Rect, hover: bool, on: bool| {
        let (fill, edge) = if on { (c.t.accent.alpha(if hover { 0.34 } else { 0.24 }), c.t.accent.alpha(0.6)) } else { (c.t.ink(if hover { 0.14 } else { 0.07 }), c.t.ink(if hover { 0.24 } else { 0.13 })) };
        c.fill(b, round(b), fill);
        c.stroke(b, round(b), edge);
    };
    let mut left = all;
    if s.options_changed() {
        let text = "Reset all options";
        let wide = c.measure(text, Regular, 12.5) + 22.0;
        // The presets get at least the room for their name, and both grow with the panel.
        let w = if s.preset_scope().is_some() { (wide + 14.0).max((all.w - 8.0) / 2.0) } else { all.w };
        let b = rect(all.x + all.w - w, all.y, w, all.h);
        let hover = hits.add(b, Hit::ResetOptions);
        plate(c, b, hover, false);
        let ink = c.t.ink(if hover { TEXT } else { DIM + 0.2 });
        let x = b.x + (b.w - wide) / 2.0;
        c.icon(glyph::UNDO, rect(x, b.y, 14.0, b.h), 13.0, ink);
        c.text(text, rect(x + 22.0, b.y, wide - 18.0, b.h), Regular, 12.5, Left, ink);
        left.w -= w + 8.0;
    }
    if s.preset_scope().is_none() {
        return;
    }
    s.preset_anchor = left;
    let now = s.preset_rows().into_iter().find(|i| s.preset_on(*i));
    let hover = hits.add(left, Hit::Preset(PresetDo::Menu));
    plate(c, left, hover, now.is_some());
    // The name of the active one, if there is room for all of it.
    let name = now.map(|i| s.settings.presets[i].name.clone()).filter(|n| c.measure(n, Regular, 12.5) + 26.0 <= left.w);
    let text = name.as_deref().unwrap_or("Presets");
    let ink = c.t.ink(if hover || now.is_some() { TEXT } else { DIM + 0.2 });
    let wide = c.measure(text, Regular, 12.5);
    let x = left.x + (left.w - wide - 15.0) / 2.0;
    c.text(text, rect(x, left.y, wide + 4.0, left.h), Regular, 12.5, Left, ink);
    c.icon('\u{E70E}', rect(x + wide + 5.0, left.y, 10.0, left.h), 8.5, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(tool: Tool, files: &[&str]) -> State {
        let mut s = State::new(Settings::default());
        s.tool = tool;
        s.set_files(files.iter().map(|f| f.into()).collect());
        s
    }

    #[test]
    fn a_preset_brings_its_options_back() {
        let mut s = with(Tool::Convert, &["a.png"]);
        assert!(s.save_preset().is_none(), "no format yet");
        s.target = by_name("webp");
        s.options.set(Control::Quality, 80);
        s.options.set(Control::Side, 1000);
        s.settings.set_flag(Flag::Strip, true);
        let i = s.save_preset().unwrap();
        assert_eq!(s.settings.presets[i].name, "WEBP, quality 80");
        assert!(s.preset_on(i));
        s.target = by_name("jpg");
        s.options = Options { range: Some((1.0, 2.0)), fps: 10, ..Default::default() };
        s.settings.set_flag(Flag::Strip, false);
        assert!(!s.preset_on(i));
        assert!(s.use_preset(i) && s.preset_on(i));
        assert_eq!((s.target, s.options.quality, s.options.side, s.options.fps, s.options.range), (by_name("webp"), 80, 1000, 0, Some((1.0, 2.0))));
        assert!(s.settings.on(Flag::Strip));
        // It does nothing for a file that cannot become WebP.
        s.set_files(vec!["a.csv".into()]);
        assert!(!s.use_preset(i));
        // Compress has its own.
        s.tool = Tool::Compress;
        assert!(s.preset_rows().is_empty());
    }

    #[test]
    fn a_merge_keeps_its_paper_and_color() {
        let mut s = with(Tool::Pdf, &["a.pdf", "b.pdf"]);
        s.target = by_name("pdf");
        s.settings.set_num(Num::PdfPaper, 7);
        s.settings.set_num(Num::PdfMargin, 10);
        s.settings.set_paint(Paint::Page, 0xFBF4E4);
        let i = s.save_preset().unwrap();
        assert_eq!(words(&s.settings.presets[i]).join(", "), "PDF, Tabloid, 10 mm margin, paper #FBF4E4");
        s.reset_options();
        assert_eq!((s.settings.num(Num::PdfPaper), s.settings.paint(Paint::Page)), (2, 0xFFFFFF));
        s.use_preset(i);
        assert_eq!((s.settings.num(Num::PdfPaper), s.settings.paint(Paint::Page)), (7, 0xFBF4E4));
        s.settings.set_num(Num::PdfPaper, 3);
        s.update_preset(i);
        assert!(s.preset_on(i));
        s.delete_preset(i);
        assert!(s.preset_rows().is_empty());
        s.restore_preset();
        assert!(s.preset_on(i) && s.gone_preset.is_none());
    }

    #[test]
    fn every_scope_reads_what_it_writes() {
        for scope in ["convert", "compress", "merge_pages", "merge_video", "merge_audio", "gif", "ascii"] {
            let own = parts(scope);
            for (key, value) in values(scope, None, &Options::default(), &Settings::default()) {
                let control = own.controls.iter().any(|c| c.0 == key);
                assert!(control || Settings::default().set_line(&key, &value), "{key}={value}");
            }
        }
    }
}
