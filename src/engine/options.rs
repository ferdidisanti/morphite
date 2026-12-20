//! The options of the right panel.

use crate::formats::{Engines, Family, Fmt};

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
}

impl Default for Options {
    fn default() -> Self {
        Options { quality: 100, side: 0, fps: 0, kbps: 0, dpi: 300, limit: 0, range: None }
    }
}

impl Options {
    pub fn limit_bytes(&self) -> u64 {
        self.limit as u64 * 1_000_000
    }

    pub fn get(&self, control: Control) -> u32 {
        match control {
            Control::Quality => self.quality,
            Control::Side => self.side,
            Control::Fps => self.fps,
            Control::Kbps => self.kbps,
            Control::Dpi => self.dpi,
            Control::Limit => self.limit,
            Control::Range => 0,
        }
    }

    pub fn set(&mut self, control: Control, value: u32) {
        match control {
            Control::Quality => self.quality = value,
            Control::Side => self.side = value,
            Control::Fps => self.fps = value,
            Control::Kbps => self.kbps = value,
            Control::Dpi => self.dpi = value,
            Control::Limit => self.limit = value,
            Control::Range => {}
        }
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
    Range,
}

impl Control {
    /// The stops of the slider, from the smallest file to the largest. At 0 the original value stays.
    pub fn stops(self, to: Fmt) -> &'static [u32] {
        match self {
            Control::Side if still(to) => &[500, 1000, 1500, 2000, 3000, 4000, 6000, 0],
            Control::Side => &[240, 360, 480, 720, 1080, 1440, 2160, 0],
            Control::Fps => &[10, 12, 15, 20, 24, 25, 30, 50, 60, 0],
            Control::Kbps => &[64, 96, 128, 160, 192, 224, 256, 0],
            Control::Dpi => &[72, 96, 150, 200, 300, 400, 600],
            Control::Limit if still(to) => &[1, 2, 3, 4, 5, 8, 10, 20, 0],
            Control::Limit => &[2, 5, 10, 25, 50, 100, 250, 500, 0],
            Control::Quality | Control::Range => &[],
        }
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
            Control::Range => (0, 0),
        }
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

/// The options that change something for this conversion.
pub fn controls(from: Option<Fmt>, to: Fmt, e: &Engines) -> Vec<Control> {
    use Control::{Dpi, Fps, Kbps, Limit, Quality, Range, Side};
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
        assert!(controls(jpg, pdf, &e).is_empty());
    }

    #[test]
    fn typed_values_lie_between_the_stops() {
        let stops = Control::Fps.stops(by_name("mp4").unwrap());
        assert_eq!((place_of(stops, 10), place_of(stops, 0), place_of(stops, 5)), (0.0, 1.0, 0.0));
        assert!(place_of(stops, 24) < place_of(stops, 27) && place_of(stops, 27) < place_of(stops, 30));
        assert!(place_of(stops, 120) > place_of(stops, 60) && place_of(stops, 120) < 1.0);
        assert_eq!(place_of(Control::Dpi.stops(by_name("png").unwrap()), 900), 1.0);
    }
}
