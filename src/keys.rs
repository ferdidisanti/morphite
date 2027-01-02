//! Keyboard shortcuts. The user can change all of them.

use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};

/// What a shortcut does. The order matches `ACTIONS`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    ChooseFiles,
    ChooseTarget,
    Convert,
    Cancel,
    Preview,
    Play,
    Previous,
    Next,
    Remove,
    /// Moves the selected file one place earlier in PDF Maker, Video Editor or Audio Editor.
    MoveEarlier,
    MoveLater,
    New,
    PickRow,
    NextTab,
    Settings,
    Sidebar,
    Details,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToolConvert,
    ToolCompress,
    ToolCompare,
    ToolPdf,
    ToolGif,
    ToolAscii,
    ToolPhoto,
    ToolVideo,
    ToolAudio,
}

/// A key with the keys that are held down at the same time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The number that Windows gives the key. 0 is no shortcut.
    pub key: u16,
}

pub struct Entry {
    pub action: Action,
    /// The name in the settings file.
    id: &'static str,
    pub title: &'static str,
    pub first: Combo,
}

const fn plain(key: u16) -> Combo {
    Combo { ctrl: false, alt: false, shift: false, key }
}

const fn ctrl(key: u16) -> Combo {
    Combo { ctrl: true, ..plain(key) }
}

const fn alt(key: u16) -> Combo {
    Combo { alt: true, ..plain(key) }
}

const fn entry(action: Action, id: &'static str, title: &'static str, first: Combo) -> Entry {
    Entry { action, id, title, first }
}

const DIGIT_1: u16 = 0x31;
const PLUS: u16 = 0xBB;
const MINUS: u16 = 0xBD;

pub const ACTIONS: [Entry; 29] = [
    entry(Action::ChooseFiles, "key_files", "Choose files", ctrl(b'O' as u16)),
    entry(Action::ChooseTarget, "key_target", "Choose the target format", ctrl(b'K' as u16)),
    entry(Action::Convert, "key_convert", "Start", plain(0x0D)),
    entry(Action::Cancel, "key_cancel", "Cancel the work", plain(0x1B)),
    entry(Action::Preview, "key_preview", "Large preview", plain(0x20)),
    entry(Action::Play, "key_play", "Play or stop the preview", plain(b'K' as u16)),
    entry(Action::Previous, "key_previous", "Select the previous file", plain(0x25)),
    entry(Action::Next, "key_next", "Select the next file", plain(0x27)),
    entry(Action::Remove, "key_remove", "Take the selected file off the list", plain(0x2E)),
    entry(Action::MoveEarlier, "key_move_earlier", "Move the selected file earlier", alt(0x25)),
    entry(Action::MoveLater, "key_move_later", "Move the selected file later", alt(0x27)),
    entry(Action::New, "key_new", "New conversion", ctrl(b'N' as u16)),
    entry(Action::PickRow, "key_row", "Pick one of the first nine rows", ctrl(DIGIT_1)),
    entry(Action::NextTab, "key_tab", "Next category", plain(0x09)),
    entry(Action::Settings, "key_settings", "Settings", ctrl(0xBC)),
    entry(Action::Sidebar, "key_sidebar", "Sidebar", ctrl(b'B' as u16)),
    entry(Action::Details, "key_details", "Details panel", ctrl(b'D' as u16)),
    entry(Action::ZoomIn, "key_zoom_in", "Zoom in", ctrl(PLUS)),
    entry(Action::ZoomOut, "key_zoom_out", "Zoom out", ctrl(MINUS)),
    entry(Action::ZoomReset, "key_zoom_reset", "Reset the zoom", ctrl(0x30)),
    entry(Action::ToolConvert, "key_tool_convert", "Open Convert", alt(DIGIT_1)),
    entry(Action::ToolCompress, "key_tool_compress", "Open Compress", alt(DIGIT_1 + 1)),
    entry(Action::ToolCompare, "key_tool_compare", "Open Compare", alt(DIGIT_1 + 2)),
    entry(Action::ToolPdf, "key_tool_pdf", "Open PDF Maker", alt(DIGIT_1 + 3)),
    entry(Action::ToolGif, "key_tool_gif", "Open GIF Maker", alt(DIGIT_1 + 4)),
    entry(Action::ToolAscii, "key_tool_ascii", "Open ASCII Maker", alt(DIGIT_1 + 5)),
    entry(Action::ToolPhoto, "key_tool_photo", "Open Image Editor", alt(DIGIT_1 + 6)),
    entry(Action::ToolVideo, "key_tool_video", "Open Video Editor", alt(DIGIT_1 + 7)),
    entry(Action::ToolAudio, "key_tool_audio", "Open Audio Editor", alt(DIGIT_1 + 8)),
];

impl Combo {
    pub const NONE: Combo = plain(0);

    /// The number pad types the same keys.
    pub fn new(ctrl: bool, alt: bool, shift: bool, key: u16) -> Combo {
        let key = match key {
            0x60..=0x69 => key - 0x30,
            0x6B => PLUS,
            0x6D => MINUS,
            _ => key,
        };
        Combo { ctrl, alt, shift, key }
    }

    fn digit(self) -> bool {
        (DIGIT_1..DIGIT_1 + 9).contains(&self.key)
    }

    pub fn name(self) -> String {
        if self.key == 0 {
            return "Not set".into();
        }
        let mut text = String::new();
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                text += name;
            }
        }
        text + &key_name(self.key)
    }

    fn format(self) -> String {
        format!("{}{}{}{}", if self.ctrl { "ctrl+" } else { "" }, if self.alt { "alt+" } else { "" }, if self.shift { "shift+" } else { "" }, self.key)
    }

    fn parse(text: &str) -> Option<Combo> {
        let key = text.rsplit('+').next()?.parse().ok().filter(|k| *k < 255)?;
        Some(Combo { ctrl: text.contains("ctrl+"), alt: text.contains("alt+"), shift: text.contains("shift+"), key })
    }
}

fn key_name(key: u16) -> String {
    let name = match key {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x13 => "Pause",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "Page up",
        0x22 => "Page down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2D => "Insert",
        0x2E => "Delete",
        PLUS => "Plus",
        MINUS => "Minus",
        0x70..=0x87 => return format!("F{}", key - 0x6F),
        _ => "",
    };
    if !name.is_empty() {
        return name.into();
    }
    // The other keys depend on the keyboard layout. The highest bit marks an accent key.
    let c = unsafe { MapVirtualKeyW(key as u32, MAPVK_VK_TO_CHAR) } & 0x7FFF_FFFF;
    char::from_u32(c).filter(|c| !c.is_control()).map_or(format!("Key {key}"), |c| c.to_uppercase().to_string())
}

#[derive(Clone, PartialEq, Debug)]
pub struct Keys([Combo; ACTIONS.len()]);

impl Default for Keys {
    fn default() -> Self {
        Keys(ACTIONS.map(|a| a.first))
    }
}

impl Keys {
    pub fn get(&self, action: Action) -> Combo {
        self.0[action as usize]
    }

    /// The name of a shortcut, as the settings show it.
    pub fn name(&self, action: Action) -> String {
        let combo = self.get(action);
        let name = combo.name();
        if action == Action::PickRow && combo.key != 0 { format!("{name} to 9") } else { name }
    }

    /// The action of a key, and the row for `PickRow`.
    pub fn find(&self, pressed: Combo) -> Option<(Action, usize)> {
        let held = |c: Combo| (c.ctrl, c.alt, c.shift) == (pressed.ctrl, pressed.alt, pressed.shift);
        ACTIONS.iter().map(|a| (a.action, self.get(a.action))).filter(|(_, c)| c.key != 0 && held(*c)).find_map(|(a, c)| {
            let row = a == Action::PickRow && pressed.digit();
            (row || c.key == pressed.key).then(|| (a, if row { (pressed.key - DIGIT_1) as usize } else { 0 }))
        })
    }

    /// Gives a shortcut to an action. Returns a problem, or the action that lost this shortcut.
    pub fn set(&mut self, action: Action, mut combo: Combo) -> Result<Option<&'static str>, &'static str> {
        if combo.alt && combo.key == 0x73 {
            return Err("Windows uses this shortcut");
        }
        if matches!(action, Action::PickRow) {
            if !combo.digit() || !(combo.ctrl || combo.alt) {
                return Err("Press Ctrl or Alt with a number");
            }
            combo.key = DIGIT_1;
        }
        let mut lost = None;
        for other in ACTIONS.iter().filter(|a| a.action != action) {
            let old = self.get(other.action);
            let same_held = (old.ctrl, old.alt, old.shift) == (combo.ctrl, combo.alt, combo.shift);
            // The rows of the menu take nine numbers.
            let rows = [action, other.action].contains(&Action::PickRow) && old.digit() && combo.digit();
            if old.key != 0 && same_held && (old.key == combo.key || rows) {
                self.0[other.action as usize] = Combo::NONE;
                lost = Some(other.title);
            }
        }
        self.0[action as usize] = combo;
        Ok(lost)
    }

    pub fn parse_line(&mut self, key: &str, value: &str) {
        if let (Some(i), Some(combo)) = (ACTIONS.iter().position(|a| a.id == key), Combo::parse(value)) {
            self.0[i] = combo;
        }
    }

    pub fn format(&self) -> String {
        ACTIONS.iter().zip(&self.0).map(|(a, c)| format!("{}={}\n", a.id, c.format())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_matches_the_actions() {
        assert!(ACTIONS.iter().enumerate().all(|(i, a)| a.action as usize == i));
    }

    #[test]
    fn a_shortcut_belongs_to_one_action() {
        let mut k = Keys::default();
        assert_eq!(k.set(Action::Convert, ctrl(b'O' as u16)), Ok(Some("Choose files")));
        assert_eq!(k.get(Action::ChooseFiles), Combo::NONE);
        assert_eq!(k.find(ctrl(b'O' as u16)), Some((Action::Convert, 0)));
        assert_eq!(k.find(plain(0x0D)), None);
        assert!(k.set(Action::New, Combo { alt: true, ..plain(0x73) }).is_err());
    }

    #[test]
    fn menu_rows_take_nine_numbers() {
        let mut k = Keys::default();
        assert_eq!(k.find(ctrl(0x35)), Some((Action::PickRow, 4)));
        assert!(k.set(Action::PickRow, plain(0x35)).is_err());
        assert_eq!(k.set(Action::New, ctrl(0x37)), Ok(Some("Pick one of the first nine rows")));
        assert_eq!(k.set(Action::PickRow, Combo { alt: true, ..plain(0x32) }), Ok(Some("Open Audio Editor")));
        assert_eq!(k.get(Action::ToolCompress), Combo::NONE);
        assert_eq!(k.name(Action::PickRow), "Alt+1 to 9");
    }

    #[test]
    fn shortcuts_round_trip() {
        let mut k = Keys::default();
        k.set(Action::Next, Combo::new(true, false, true, 0x6B)).unwrap();
        let mut read = Keys::default();
        k.format().lines().filter_map(|l| l.split_once('=')).for_each(|(a, b)| read.parse_line(a, b));
        assert_eq!(read, k);
        read.parse_line("key_next", "nonsense");
        assert_eq!(read, k);
    }
}
