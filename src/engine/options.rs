//! The options of the right sidebar.

use crate::formats::{Engines, Family, Fmt};

/// What the user chose for this conversion. Zero keeps everything that the format can keep.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Options {
    /// 10 to 100. At 100 nothing is lost that the format can keep.
    pub quality: u32,
    /// The largest size in pixels. `axis` says which side it limits.
    pub side: u32,
    pub axis: Axis,
    pub fps: u32,
    pub kbps: u32,
    pub dpi: u32,
    /// The largest size of a new file, in millions of bytes.
    pub limit: u32,
    /// The same limit in thousands of bytes, for files that keep their format.
    pub goal: u32,
    /// The first and the last second, or the first and the last page.
    pub range: Option<(f64, f64)>,
}

impl Default for Options {
    fn default() -> Self {
        Options { quality: 0, side: 0, axis: Axis::Auto, fps: 0, kbps: 0, dpi: 300, limit: 0, goal: 0, range: None }
    }
}

/// The side that the size option limits.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Axis {
    /// The longest side of a picture and the shortest side of a video, such as 1080 in 1920 x 1080.
    Auto,
    Width,
    Height,
}

/// The sizes that the size slider offers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sizes {
    Picture,
    VideoWidth,
    VideoHeight,
}

impl Options {
    /// The size of a picture of `w` x `h` pixels after the size option. It never gets larger.
    pub fn fit(&self, w: u32, h: u32, video: bool) -> (u32, u32) {
        let now = match self.axis {
            Axis::Width => w,
            Axis::Height => h,
            Axis::Auto if video => w.min(h),
            Axis::Auto => w.max(h),
        };
        if self.side == 0 || now <= self.side {
            return (w, h);
        }
        let scale = self.side as f64 / now as f64;
        let side = |v: u32| ((v as f64 * scale).round() as u32).max(1);
        (side(w), side(h))
    }

    pub fn limit_bytes(&self) -> u64 {
        if self.goal > 0 { self.goal as u64 * 1000 } else { self.limit as u64 * 1_000_000 }
    }

    pub fn limit_text(&self) -> String {
        if self.goal > 0 { goal_text(self.goal) } else { format!("{} MB", self.limit) }
    }

    pub fn get(&self, control: Control) -> u32 {
        match control {
            Control::Quality => self.quality,
            Control::Side => self.side,
            Control::Fps => self.fps,
            Control::Kbps => self.kbps,
            Control::Dpi => self.dpi,
            Control::Limit => self.limit,
            Control::Goal => self.goal,
            Control::Range => 0,
        }
    }

    pub fn set(&mut self, control: Control, value: u32) {
        match control {
            // The highest number keeps everything.
            Control::Quality => self.quality = if value == 100 { 0 } else { value },
            Control::Side => self.side = value,
            Control::Fps => self.fps = value,
            Control::Kbps => self.kbps = value,
            Control::Dpi => self.dpi = value,
            Control::Limit => self.limit = value,
            Control::Goal => self.goal = value,
            Control::Range => {}
        }
    }
}

/// An option that the right sidebar shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Control {
    Quality,
    Side,
    Fps,
    Kbps,
    Dpi,
    Limit,
    /// The largest size of a compressed file.
    Goal,
    Range,
}

impl Control {
    /// The stops of the slider, from the smallest file to the largest. At 0 the original value stays.
    pub fn stops(self, to: Fmt, sizes: Sizes) -> &'static [u32] {
        match self {
            Control::Side if sizes == Sizes::Picture => &[250, 500, 750, 1000, 1500, 2000, 3000, 4000, 6000, 8000, 0],
            Control::Side if sizes == Sizes::VideoWidth => &[256, 426, 640, 854, 1280, 1920, 2560, 3840, 0],
            Control::Side => &[144, 240, 360, 480, 720, 1080, 1440, 2160, 0],
            Control::Fps => &[10, 12, 15, 20, 24, 25, 30, 50, 60, 0],
            Control::Kbps if to.family == Family::Video => &[32, 48, 64, 96, 128, 160, 192, 256, 0],
            Control::Kbps => &[64, 96, 128, 160, 192, 224, 256, 320, 0],
            Control::Dpi => &[72, 96, 150, 200, 300, 400, 600],
            Control::Limit if still(to) => &[1, 2, 3, 4, 5, 8, 10, 20, 0],
            Control::Limit => &[2, 5, 10, 25, 50, 100, 250, 500, 0],
            Control::Goal if still(to) => &[50, 100, 200, 300, 500, 750, 1000, 2000, 3000, 5000, 10000],
            Control::Goal => &[500, 1000, 2000, 5000, 8000, 10000, 16000, 25000, 50000, 100_000, 250_000, 500_000, 1_000_000],
            Control::Quality | Control::Range => &[],
        }
    }

    /// The stops for a file that has the value `full`, or 0 if that is not known. A larger value would only waste space.
    pub fn stops_below(self, to: Fmt, sizes: Sizes, full: u32) -> Vec<u32> {
        let all = self.stops(to, sizes);
        if full == 0 || !matches!(self, Control::Side | Control::Fps | Control::Kbps) {
            return all.to_vec();
        }
        let mut list: Vec<u32> = all.iter().copied().filter(|v| *v < full).collect();
        if self == Control::Side && list.len() < 4 {
            // A small picture gets a quarter, a half and three quarters of its size.
            let step = if full >= 100 { 10 } else { 2 };
            list = [1, 2, 3].map(|n| full * n / 4 / step * step).into_iter().filter(|v| *v >= 16).collect();
            list.push(0);
        }
        list
    }

    /// The smallest and the largest number that the user can type.
    pub fn limits(self) -> (u32, u32) {
        match self {
            Control::Quality => (10, 100),
            Control::Side => (16, 16000),
            Control::Fps => (1, 120),
            Control::Kbps => (32, 320),
            Control::Dpi => (36, 1200),
            Control::Limit => (1, 10000),
            Control::Goal => (1, 1_000_000_000),
            Control::Range => (0, 0),
        }
    }
}

/// The stops for the largest size of a new file in KB: round numbers from `low` on, and `high` as the last one.
pub fn goal_stops(low: u32, high: u32) -> Vec<u32> {
    let (low, high) = (low.max(1) as u64, high.max(1) as u64);
    // Two digits are enough for the last one.
    let mut unit = 1;
    while high / unit >= 100 {
        unit *= 10;
    }
    let last = high / unit * unit;
    let mut list = vec![];
    let mut ten = 1;
    while ten <= last {
        list.extend([10, 15, 20, 30, 40, 50, 60, 80].map(|n| n * ten / 10).into_iter().filter(|v| *v >= low && *v * 20 <= last * 19));
        ten *= 10;
    }
    list.push(last);
    list.dedup();
    list.into_iter().map(|v| v as u32).collect()
}

/// A size such as "500 KB" or "2.5 MB". Counts in thousands, like the limits of web sites.
pub fn goal_text(goal: u32) -> String {
    match goal {
        0..1000 => format!("{goal} KB"),
        1000..1_000_000 => format!("{} MB", goal as f64 / 1000.0),
        _ => format!("{} GB", goal as f64 / 1_000_000.0),
    }
}

/// The bit rate of compressed sound for a quality. 0 is the highest quality.
pub fn sound_rate(quality: u32) -> u32 {
    match quality {
        0 | 95.. => 256,
        85.. => 192,
        70.. => 128,
        55.. => 96,
        35.. => 64,
        20.. => 48,
        _ => 32,
    }
}

fn still(to: Fmt) -> bool {
    to.family == Family::Image && to.id != "gif"
}

/// Where a value is on a slider, from 0 to 1. Values that the user typed can lie between two stops.
pub fn place_of(stops: &[u32], value: u32) -> f32 {
    let last = (stops.len().max(2) - 1) as f32;
    if let Some(i) = stops.iter().position(|s| *s == value) {
        return i as f32 / last;
    }
    match stops.iter().position(|s| *s == 0 || *s > value) {
        Some(0) => 0.0,
        Some(i) => (i as f32 - 0.5) / last,
        None => 1.0,
    }
}

/// The sliders for this conversion. One that cannot change anything comes with the reason.
pub fn sliders(from: Option<Fmt>, to: Fmt, e: &Engines) -> Vec<(Control, Option<String>)> {
    use Control::{Dpi, Fps, Kbps, Limit, Quality, Range, Side};
    let Some(from) = from else { return vec![] };
    let list: &[Control] = match (from.family, to.family) {
        (Family::Video, Family::Image) => &[Quality, Side, Fps, Range, Limit],
        (Family::Image, Family::Image) => &[Quality, Side, Limit],
        (Family::Pdf, Family::Image) => &[Quality, Dpi, Range, Limit],
        (_, Family::Image) => &[Quality, Dpi, Limit],
        (_, Family::Video) => &[Quality, Side, Fps, Range, Limit],
        (_, Family::Audio) => &[Kbps, Range, Limit],
        _ => &[Quality, Limit],
    };
    list.iter().map(|c| (*c, blocked(*c, from, to, e))).collect()
}

/// Why a slider cannot change anything, in words for the user.
fn blocked(control: Control, from: Fmt, to: Fmt, e: &Engines) -> Option<String> {
    let name = to.name;
    let text = match (control, to.family) {
        (Control::Quality, Family::Image) => match to.id {
            "jpg" => return None,
            "webp" | "avif" if e.ffmpeg => return None,
            "webp" | "avif" => format!("Without FFmpeg, {name} files are always lossless"),
            "gif" => "GIF has no quality setting. It always has up to 256 colors".into(),
            "hdr" | "exr" => format!("{name} stores the light of every pixel. It has no quality setting"),
            _ => format!("{name} always keeps every pixel. It has no quality setting"),
        },
        (Control::Side, Family::Image) if to.id == "ico" => "An icon always has fixed sizes, up to 256 pixels".into(),
        (Control::Limit, Family::Image) if to.id == "ico" => "Icons have fixed sizes, so they are always small".into(),
        (Control::Fps, Family::Video) if from.family == Family::Image => "The video keeps the timing of the animation".into(),
        (Control::Range, Family::Video) if from.family == Family::Image => "Only video and sound files can be cut".into(),
        (Control::Kbps, Family::Audio) if matches!(to.id, "wav" | "flac" | "aiff") => {
            format!("{name} always keeps all the sound. It has no bit rate setting")
        }
        (Control::Limit, Family::Audio) if matches!(to.id, "wav" | "flac" | "aiff") => {
            format!("{name} always keeps all the sound, so it cannot get smaller")
        }
        (Control::Quality, Family::Pdf) if from.family == Family::Image => "The PDF keeps your pictures at full quality".into(),
        (Control::Limit, Family::Pdf) if from.family == Family::Image => "The PDF keeps your pictures at full size".into(),
        (Control::Quality, Family::Sheet | Family::Table) => "Tables hold values. There is no quality to set".into(),
        (Control::Limit, Family::Sheet | Family::Table) => "Every value stays, so the size depends on the table".into(),
        (Control::Quality, Family::Archive) => "The files inside an archive never change".into(),
        (Control::Limit, Family::Archive) => "The size depends on the files inside".into(),
        (Control::Quality, Family::Subtitle) => "Subtitles hold text and times. There is no quality to set".into(),
        (Control::Quality, Family::Pdf | Family::Word | Family::Markdown | Family::Slides) => {
            "Documents have no quality setting".into()
        }
        (Control::Limit, Family::Pdf | Family::Word | Family::Markdown | Family::Slides | Family::Subtitle) => {
            "All the content stays, so the size depends on the file".into()
        }
        _ => return None,
    };
    Some(text)
}

/// The options that change something for this conversion.
#[cfg(test)]
fn controls(from: Option<Fmt>, to: Fmt, e: &Engines) -> Vec<Control> {
    sliders(from, to, e).into_iter().filter(|s| s.1.is_none()).map(|s| s.0).collect()
}

/// Sets options without a control back, so that a choice for another format has no effect.
pub fn only(options: &Options, shown: &[Control]) -> Options {
    let first = Options::default();
    let on = |c| shown.contains(&c);
    Options {
        quality: if on(Control::Quality) { options.quality } else { first.quality },
        side: if on(Control::Side) { options.side } else { first.side },
        axis: options.axis,
        fps: if on(Control::Fps) { options.fps } else { first.fps },
        kbps: if on(Control::Kbps) { options.kbps } else { first.kbps },
        dpi: if on(Control::Dpi) { options.dpi } else { first.dpi },
        limit: if on(Control::Limit) { options.limit } else { first.limit },
        goal: if on(Control::Goal) { options.goal } else { first.goal },
        range: options.range.filter(|_| on(Control::Range)),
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
        let shown = controls(jpg, png, &e);
        assert_eq!(only(&o, &shown), Options { side: 1000, ..Default::default() });
        assert_eq!(controls(jpg, pdf, &e), []);
    }

    #[test]
    fn every_slider_works_or_gives_a_reason() {
        let off = |from, to, ffmpeg| -> Vec<Control> {
            let e = Engines { ffmpeg, ..Default::default() };
            let list = sliders(by_name(from), by_name(to).unwrap(), &e);
            assert!(!list.is_empty(), "{from} to {to}");
            list.into_iter().filter(|s| s.1.is_some()).map(|s| s.0).collect()
        };
        use Control::*;
        assert_eq!(off("png", "jpg", true), []);
        assert_eq!(off("jpg", "hdr", true), [Quality]);
        assert_eq!(off("png", "webp", false), [Quality]);
        assert_eq!(off("png", "ico", true), [Quality, Side, Limit]);
        assert_eq!(off("gif", "mp4", true), [Fps, Range]);
        assert_eq!(off("mp3", "flac", true), [Kbps, Limit]);
        for to in ["pdf", "docx", "csv", "zip", "srt", "pptx"] {
            assert_eq!(off("jpg", to, true), [Quality, Limit], "{to}");
        }
    }

    #[test]
    fn stops_end_below_the_size_of_the_file() {
        let (jpg, mp4) = (by_name("jpg").unwrap(), by_name("mp4").unwrap());
        assert_eq!(Control::Side.stops_below(jpg, Sizes::Picture, 1238), [250, 500, 750, 1000, 0]);
        assert_eq!(Control::Side.stops_below(jpg, Sizes::Picture, 300), [70, 150, 220, 0]);
        assert_eq!(Control::Side.stops_below(jpg, Sizes::Picture, 0).len(), 11);
        assert_eq!(Control::Side.stops_below(mp4, Sizes::VideoHeight, 720), [144, 240, 360, 480, 0]);
        assert_eq!(Control::Side.stops_below(mp4, Sizes::VideoWidth, 1280), [256, 426, 640, 854, 0]);
        assert_eq!(Control::Fps.stops_below(mp4, Sizes::VideoHeight, 25), [10, 12, 15, 20, 24, 0]);
    }

    #[test]
    fn small_sizes_count_in_thousands() {
        assert_eq!([500, 1000, 2500].map(goal_text), ["500 KB", "1 MB", "2.5 MB"]);
        assert_eq!((goal_text(10_000_000), goal_stops(5, 102)), ("10 GB".into(), vec![5, 6, 8, 10, 15, 20, 30, 40, 50, 60, 80, 100]));
        let large = goal_stops(1_000_000, 10_737_418);
        assert_eq!((large[0], large.last()), (1_000_000, Some(&10_000_000)));
        assert_eq!((goal_stops(1, 0), goal_stops(1, 3)), (vec![1], vec![1, 2, 3]));
        let o = Options { goal: 200, ..Default::default() };
        assert_eq!((o.limit_bytes(), o.limit_text()), (200_000, "200 KB".into()));
        assert!(sound_rate(0) > sound_rate(75) && sound_rate(75) > sound_rate(10));
    }

    #[test]
    fn typed_values_lie_between_the_stops() {
        let stops = Control::Fps.stops(by_name("mp4").unwrap(), Sizes::VideoHeight);
        assert_eq!((place_of(stops, 10), place_of(stops, 0), place_of(stops, 5)), (0.0, 1.0, 0.0));
        assert!(place_of(stops, 24) < place_of(stops, 27) && place_of(stops, 27) < place_of(stops, 30));
        assert!(place_of(stops, 120) > place_of(stops, 60) && place_of(stops, 120) < 1.0);
        assert_eq!(place_of(Control::Dpi.stops(by_name("png").unwrap(), Sizes::Picture), 900), 1.0);
    }

    #[test]
    fn the_size_limits_the_chosen_side() {
        let o = |side, axis| Options { side, axis, ..Default::default() };
        assert_eq!(o(1000, Axis::Width).fit(4000, 3000, false), (1000, 750));
        assert_eq!(o(1000, Axis::Height).fit(4000, 3000, false), (1333, 1000));
        assert_eq!(o(1000, Axis::Auto).fit(4000, 3000, false), (1000, 750));
        assert_eq!(o(720, Axis::Auto).fit(1920, 1080, true), (1280, 720));
        assert_eq!(o(5000, Axis::Width).fit(4000, 3000, false), (4000, 3000));
        assert_eq!(o(0, Axis::Height).fit(4000, 3000, false), (4000, 3000));
    }
}
