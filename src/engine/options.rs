//! The tools of the left panel and the options of the right panel.

use crate::formats::{Engines, Family, Fmt, can_convert};

/// A job other than a plain conversion.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Merge,
    Split,
    Join,
    Audio,
    Gif,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::Merge, Tool::Split, Tool::Join, Tool::Audio, Tool::Gif];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Merge => "Merge PDFs",
            Tool::Split => "Split a PDF",
            Tool::Join => "Join videos",
            Tool::Audio => "Audio from video",
            Tool::Gif => "GIF from video",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Tool::Merge => "Merge PDFs into one",
            Tool::Split => "Split a PDF",
            Tool::Join => "Join videos into one",
            Tool::Audio => "Take the audio from a video",
            Tool::Gif => "Make a GIF from a video",
        }
    }

    /// The first word of the sentence in the window.
    pub fn verb(self) -> &'static str {
        match self {
            Tool::Merge => "Merge",
            Tool::Split => "Split",
            Tool::Join => "Join",
            Tool::Audio | Tool::Gif => "Convert",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Tool::Merge => "Drop PDF files and images here",
            Tool::Split => "Drop a PDF here",
            Tool::Join => "Drop two or more videos here",
            Tool::Audio | Tool::Gif => "Drop a video here",
        }
    }

    /// The name for `morphite --tool`.
    pub fn id(self) -> &'static str {
        match self {
            Tool::Merge => "merge",
            Tool::Split => "split",
            Tool::Join => "join",
            Tool::Audio => "audio",
            Tool::Gif => "gif",
        }
    }

    /// True if all files become one file.
    pub fn joins(self) -> bool {
        matches!(self, Tool::Merge | Tool::Join)
    }

    pub fn needs_ffmpeg(self) -> bool {
        !matches!(self, Tool::Merge | Tool::Split)
    }

    /// The format to start with.
    pub fn first_target(self) -> &'static str {
        match self {
            Tool::Merge | Tool::Split => "pdf",
            Tool::Join => "mp4",
            Tool::Audio => "m4a",
            Tool::Gif => "gif",
        }
    }

    pub fn accepts(self, from: Fmt) -> bool {
        match self {
            Tool::Merge => matches!(from.family, Family::Pdf | Family::Image),
            Tool::Split => from.family == Family::Pdf,
            _ => from.family == Family::Video,
        }
    }

    pub fn makes(self, to: Fmt) -> bool {
        match self {
            Tool::Merge | Tool::Split => to.id == "pdf",
            Tool::Join => to.family == Family::Video,
            Tool::Audio => to.family == Family::Audio,
            Tool::Gif => to.id == "gif",
        }
    }
}

/// True if a file can be used. Without a tool, this is the list of conversions.
pub fn possible(tool: Option<Tool>, from: Fmt, to: Fmt, e: &Engines) -> bool {
    match tool {
        None => can_convert(from, to, e),
        Some(t) => t.accepts(from) && t.makes(to) && (e.ffmpeg || !t.needs_ffmpeg()),
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Cut {
    /// One file per page.
    #[default]
    Pages,
    /// One file with the pages of `Options::range`.
    Range,
}

/// What the user chose for this conversion. Zero means "as in the original".
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Options {
    /// 10 to 100. At 100 nothing is lost that the format can keep.
    pub quality: u32,
    /// For images the longest side, for video the shortest one, in pixels.
    pub side: u32,
    pub fps: u32,
    pub kbps: u32,
    pub dpi: u32,
    /// The largest size of a new file, in millions of bytes.
    pub limit: u32,
    /// The first and the last second, or the first and the last page.
    pub range: Option<(f64, f64)>,
    pub cut: Cut,
}

impl Default for Options {
    fn default() -> Self {
        Options { quality: 100, side: 0, fps: 0, kbps: 0, dpi: 300, limit: 0, range: None, cut: Cut::Pages }
    }
}

impl Options {
    pub fn limit_bytes(&self) -> u64 {
        self.limit as u64 * 1_000_000
    }
}

/// An option that the right panel shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Control {
    Quality,
    Side,
    Fps,
    Kbps,
    Dpi,
    Limit,
    Cut,
    Range,
}

impl Control {
    /// The choices, or nothing for a slider.
    pub fn values(self, to: Fmt) -> &'static [u32] {
        match self {
            Control::Side if to.family == Family::Image && to.id != "gif" => &[0, 4000, 2000, 1000, 500],
            Control::Side => &[0, 1080, 720, 480, 360],
            Control::Fps => &[0, 60, 30, 24, 15, 10],
            Control::Kbps => &[0, 256, 192, 128, 96, 64],
            Control::Dpi => &[300, 600, 150, 96],
            Control::Limit if to.family == Family::Image && to.id != "gif" => &[0, 1, 2, 5, 10],
            Control::Limit => &[0, 5, 10, 25, 50, 100],
            Control::Cut => &[0, 1],
            Control::Quality | Control::Range => &[],
        }
    }
}

/// The options that change something for this conversion.
pub fn controls(from: Option<Fmt>, to: Fmt, tool: Option<Tool>, options: &Options, e: &Engines) -> Vec<Control> {
    use Control::{Dpi, Fps, Kbps, Limit, Quality, Range, Side};
    match tool {
        Some(Tool::Merge) => return vec![],
        Some(Tool::Split) if options.cut == Cut::Range => return vec![Control::Cut, Range],
        Some(Tool::Split) => return vec![Control::Cut],
        Some(Tool::Join) => return vec![Quality, Side, Fps, Limit],
        _ => {}
    }
    let Some(from) = from else { return vec![] };
    // The other image formats always keep every pixel.
    let lossy_image = to.id == "jpg" || (matches!(to.id, "webp" | "avif") && e.ffmpeg);
    let lossy_audio = !matches!(to.id, "wav" | "flac" | "aiff");
    let mut list = vec![];
    match (from.family, to.family) {
        (Family::Video, Family::Image) => list.extend([Side, Fps, Range, Limit]),
        (Family::Image, Family::Image) => {
            if lossy_image {
                list.push(Quality);
            }
            if to.id != "ico" {
                list.push(Side);
            }
            if lossy_image || matches!(to.id, "png" | "gif" | "webp") {
                list.push(Limit);
            }
        }
        (from, Family::Image) => {
            if lossy_image {
                list.push(Quality);
            }
            list.push(Dpi);
            if from == Family::Pdf {
                list.push(Range);
            }
        }
        (Family::Image, Family::Video) => list.extend([Quality, Side, Limit]),
        (_, Family::Video) => list.extend([Quality, Side, Fps, Range, Limit]),
        (_, Family::Audio) => {
            if lossy_audio {
                list.push(Kbps);
            }
            list.push(Range);
            if lossy_audio {
                list.push(Limit);
            }
        }
        _ => {}
    }
    list
}

/// Sets options without a control back, so that a choice for another format has no effect.
pub fn only(options: &Options, shown: &[Control]) -> Options {
    let first = Options::default();
    let on = |c| shown.contains(&c);
    Options {
        quality: if on(Control::Quality) { options.quality } else { first.quality },
        side: if on(Control::Side) { options.side } else { first.side },
        fps: if on(Control::Fps) { options.fps } else { first.fps },
        kbps: if on(Control::Kbps) { options.kbps } else { first.kbps },
        dpi: if on(Control::Dpi) { options.dpi } else { first.dpi },
        limit: if on(Control::Limit) { options.limit } else { first.limit },
        range: options.range.filter(|_| on(Control::Range)),
        cut: if on(Control::Cut) { options.cut } else { first.cut },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::by_name;

    #[test]
    fn hidden_options_have_no_effect() {
        let e = Engines { ffmpeg: true, ..Default::default() };
        let o = Options { quality: 40, side: 1000, fps: 15, range: Some((1.0, 2.0)), ..Default::default() };
        let (jpg, png, pdf) = (by_name("jpg"), by_name("png").unwrap(), by_name("pdf").unwrap());
        let shown = controls(jpg, png, None, &o, &e);
        assert_eq!(only(&o, &shown), Options { side: 1000, ..Default::default() });
        assert!(controls(jpg, pdf, None, &o, &e).is_empty());
    }

    #[test]
    fn tools_take_their_own_files() {
        let e = Engines { ffmpeg: true, ..Default::default() };
        let f = |n| by_name(n).unwrap();
        assert!(possible(Some(Tool::Merge), f("pdf"), f("pdf"), &e));
        assert!(possible(Some(Tool::Join), f("mp4"), f("mp4"), &e));
        assert!(!possible(Some(Tool::Join), f("mp3"), f("mp4"), &e));
        assert!(!possible(Some(Tool::Gif), f("mp4"), f("gif"), &Engines::default()));
    }
}
