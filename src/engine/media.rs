//! Video, audio, subtitles and animations. FFmpeg runs as a separate program.

use super::{Job, Res, process};
use crate::formats::Family;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Video,
    Audio,
    Subtitle,
    Cover,
}

#[derive(Debug)]
struct Stream {
    index: usize,
    kind: Kind,
    codec: String,
    line: String,
}

impl Stream {
    /// The width and height of a video.
    fn size(&self) -> Option<(u32, u32)> {
        self.line.split([',', ' ']).find_map(|part| {
            let (w, h) = part.split_once('x')?;
            Some((w.parse().ok().filter(|w| *w > 0)?, h.parse().ok()?))
        })
    }

    fn fps(&self) -> Option<f64> {
        self.line.split(", ").find_map(|part| part.strip_suffix(" fps")?.parse().ok())
    }
}

#[derive(Debug, Default)]
struct Probe {
    seconds: f64,
    streams: Vec<Stream>,
    /// Streams that no target can hold, such as camera telemetry.
    other: usize,
    /// The video is stored on its side.
    turned: bool,
    /// Names and values, such as the title or the location.
    tags: Vec<(String, String)>,
}

impl Probe {
    fn video(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.kind == Kind::Video)
    }

    /// The size of the picture as players show it.
    fn size(&self) -> Option<(u32, u32)> {
        let (w, h) = self.video()?.size()?;
        Some(if self.turned { (h, w) } else { (w, h) })
    }

    /// The start and the length of the part that the user chose.
    fn part(&self, job: &Job) -> (f64, f64) {
        let (start, end) = job.options.range.unwrap_or((0.0, self.seconds));
        let start = start.clamp(0.0, (self.seconds - 0.1).max(0.0));
        (start, (end.min(self.seconds) - start).max(0.1))
    }
}

fn probe(job: &Job) -> Res<Probe> {
    probe_file(job.src)
}

fn probe_file(src: &Path) -> Res<Probe> {
    let ffmpeg = process::ffmpeg().ok_or("FFmpeg is missing")?;
    // FFmpeg prints the stream list and then exits with an error, because there is no output file.
    let out = process::command(ffmpeg)
        .arg("-hide_banner")
        .args(input(src))
        .output()
        .map_err(super::err("Cannot start FFmpeg"))?;
    let p = parse_probe(&String::from_utf8_lossy(&out.stderr));
    if p.streams.is_empty() {
        return Err("The file has no readable video, audio or text".into());
    }
    Ok(p)
}

fn parse_probe(text: &str) -> Probe {
    let mut p = Probe::default();
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            p.seconds = clock(rest.split(',').next().unwrap_or(""));
        }
        p.turned |= line.contains("rotation of 90.00") || line.contains("rotation of -90.00");
        let Some(rest) = line.strip_prefix("Stream #0:") else {
            if let Some((key, value)) = line.split_once(':').filter(|_| p.streams.is_empty()) {
                p.tags.push((key.trim().to_lowercase(), value.trim().to_string()));
            }
            continue;
        };
        let index = rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
        let found = [("Video: ", Kind::Video), ("Audio: ", Kind::Audio), ("Subtitle: ", Kind::Subtitle)]
            .into_iter()
            .find_map(|(tag, kind)| rest.split_once(tag).map(|(_, d)| (kind, d)));
        let Some((mut kind, details)) = found else {
            p.other += 1;
            continue;
        };
        if details.contains("(attached pic)") {
            kind = Kind::Cover;
        }
        let codec = details.split([' ', ',']).next().unwrap_or("").to_string();
        p.streams.push(Stream { index, kind, codec, line: details.to_string() });
    }
    p
}

/// Thousands of bits per second, if FFmpeg knows them.
fn bit_rate(line: &str) -> Option<u32> {
    line.split(", ").find_map(|part| part.split_once(" kb/s")?.0.trim().parse().ok())
}

fn clock(t: &str) -> f64 {
    t.trim().split(':').try_fold(0.0, |sum, part| part.parse::<f64>().map(|v| sum * 60.0 + v)).unwrap_or(0.0)
}

/// What the window shows about a video or audio file.
pub struct Facts {
    pub seconds: f64,
    pub size: Option<(u32, u32)>,
    pub fps: f64,
    pub rows: Vec<(&'static str, String)>,
    pub meta: Vec<String>,
}

pub fn facts(path: &Path) -> Option<Facts> {
    let p = probe_file(path).ok()?;
    let mut rows = vec![];
    if let Some(v) = p.video() {
        rows.push(("Video", v.codec.to_uppercase()));
        rows.extend(v.fps().map(|f| ("Frame rate", format!("{f} per second"))));
    }
    if let Some(a) = p.streams.iter().find(|s| s.kind == Kind::Audio) {
        let rate = bit_rate(&a.line).map(|r| format!(", {r} kbps")).unwrap_or_default();
        rows.push(("Audio", format!("{}{rate}", a.codec.to_uppercase())));
        if p.video().is_none() {
            rows.push(("Sample rate", format!("{} Hz", sample_rate(&a.line))));
        }
    }
    let known = [
        ("location", "Location"),
        ("com.apple.quicktime.location.iso6709", "Location"),
        ("make", "Camera"),
        ("com.apple.quicktime.make", "Camera"),
        ("com.apple.quicktime.model", "Model"),
        ("creation_time", "Date"),
        ("date", "Date"),
        ("title", "Title"),
        ("artist", "Artist"),
        ("album", "Album"),
        ("comment", "Comment"),
    ];
    let mut meta: Vec<String> = vec![];
    for (key, name) in known {
        let found = p.tags.iter().find(|t| t.0 == key && !t.1.is_empty());
        if let Some((_, value)) = found.filter(|_| !meta.iter().any(|m| m.starts_with(name))) {
            let value = if name == "Date" { value.split('.').next().unwrap_or("").replace('T', " ") } else { value.clone() };
            meta.push(format!("{name}: {value}"));
        }
    }
    if p.streams.iter().any(|s| s.kind == Kind::Cover) {
        meta.push("Cover picture".into());
    }
    Some(Facts { seconds: p.seconds, size: p.size(), fps: p.video().and_then(Stream::fps).unwrap_or(0.0), rows, meta })
}

/// One picture of a video, or the cover of a song.
pub fn frame(path: &Path, second: f64, limit: u32) -> Option<image::DynamicImage> {
    let mut cmd = process::command(process::ffmpeg()?);
    cmd.args(["-v", "error", "-ss", &format!("{second:.2}")]).args(input(path));
    cmd.args(["-map", "0:v:0", "-frames:v", "1", "-vf", &longest(limit), "-f", "image2pipe", "-c:v", "bmp", "-"]);
    image::load_from_memory(&process::output(&mut cmd)?.0).ok()
}

/// A filter that makes the longer side at most `side` pixels.
fn longest(side: u32) -> String {
    format!("scale='if(gt(iw,ih),min(iw,{side}),-1)':'if(gt(iw,ih),-1,min(ih,{side}))':flags=lanczos")
}

/// The filter for the size option, or nothing if the video is small enough. Both sides stay even.
fn user_scale(o: &super::Options, size: Option<(u32, u32)>) -> Option<String> {
    if o.side == 0 || size.is_some_and(|(w, h)| o.fit(w, h, true) == (w, h)) {
        return None;
    }
    let side = (o.side / 2 * 2).max(2);
    Some(match o.axis {
        super::options::Axis::Auto => shortest(o.side),
        super::options::Axis::Width => format!("scale='min(iw,{side})':-2:flags=lanczos"),
        super::options::Axis::Height => format!("scale=-2:'min(ih,{side})':flags=lanczos"),
    })
}

/// A filter that makes the shorter side at most `side` pixels. Both sides stay even.
fn shortest(side: u32) -> String {
    let side = side / 2 * 2;
    format!("scale='if(gt(iw,ih),-2,min(iw,{side}))':'if(gt(iw,ih),min(ih,{side}),-2)':flags=lanczos")
}

fn run(job: &Job, seconds: f64, args: &[String], out: &Path) -> Res<()> {
    let ffmpeg = process::ffmpeg().ok_or("FFmpeg is missing")?;
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-v", "error", "-nostats", "-progress", "pipe:1", "-y"]);
    cmd.args(args);
    if job.settings.on(crate::settings::Flag::Quiet) {
        cmd.args(["-threads", &job.threads().to_string()]);
    }
    if job.settings.on(crate::settings::Flag::Strip) {
        cmd.args(["-map_metadata", "-1", "-map_chapters", "-1", "-fflags", "+bitexact"]);
    }
    cmd.arg(out);
    let progress = job.progress;
    process::run(job, &mut cmd, |line| {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok())
            && seconds > 0.0
        {
            progress((us / 1e6 / seconds) as f32);
        }
    })?;
    Ok(())
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The options for an input file. FFmpeg may only read local files, because playlists can point to the network.
pub fn input(path: &Path) -> Vec<String> {
    vec!["-protocol_whitelist".into(), "file,pipe,crypto,data".into(), "-i".into(), path.to_string_lossy().into_owned()]
}

/// The input file, or the part of it that the user chose.
fn part_input(job: &Job, p: &Probe) -> Vec<String> {
    let mut a = vec![];
    if job.options.range.is_some() {
        let (start, seconds) = p.part(job);
        a.extend(["-ss".into(), format!("{start:.3}"), "-t".into(), format!("{seconds:.3}")]);
    }
    a.extend(input(job.src));
    if job.options.range.is_some() {
        // Copied sound would otherwise start at the key frame before the part, seconds ahead of the picture.
        a.extend(["-copypriorss".into(), "0".into()]);
    }
    a
}

/// True if a conversion only moves the streams into another file.
pub fn copies(job: &Job) -> bool {
    // A file larger than the limit must be encoded again.
    let limit = job.options.limit_bytes();
    if limit > 0 && std::fs::metadata(job.src).is_ok_and(|m| m.len() > limit) {
        return false;
    }
    let plan = |p: Probe| {
        let wish = Wish::new(job, &p);
        wish.plain() && video_plan(job, &p, &[Kind::Video, Kind::Audio], &wish).1.is_empty()
    };
    job.to.family == Family::Video && probe(job).is_ok_and(plan)
}

/// The length of a file in seconds.
pub fn length(path: &Path) -> Option<f64> {
    probe_file(path).ok().map(|p| p.seconds)
}

pub fn convert(job: &Job) -> Res<Option<String>> {
    let p = probe(job)?;
    match job.to.family {
        Family::Video => video(job, &p),
        Family::Audio => audio(job, &p),
        Family::Image => {
            let fps = match job.options.fps {
                0 => 25,
                n => n,
            };
            let (w, h) = p.size().ok_or("The file has no video")?;
            let (w, h) = job.options.fit(w, h, true);
            let side = w.min(h);
            shrink_to_fit(job, side, &|side| {
                let mut a = part_input(job, &p);
                let filter = format!("fps={fps},{},{VIDEO_TO_GIF}", shortest(side));
                a.extend(["-an".into(), "-filter_complex".into(), filter, "-loop".into(), "0".into()]);
                run(job, p.part(job).1, &a, &job.out())
            })
            .map(|_| None)
        }
        _ => run(job, p.seconds, &input(job.src), &job.out()).map(|_| None),
    }
}

/// Runs an encoder again with a smaller picture until the file fits the limit.
fn shrink_to_fit(job: &Job, mut side: u32, write: &dyn Fn(u32) -> Res<()>) -> Res<()> {
    let limit = job.options.limit_bytes();
    for _ in 0..8 {
        write(side)?;
        let size = made(job);
        if limit == 0 || size <= limit {
            return Ok(());
        }
        job.check()?;
        side = ((side as f64 * (limit as f64 / size as f64).sqrt() * 0.95) as u32).max(16);
    }
    Err(too_long(job))
}

fn too_long(job: &Job) -> String {
    format!("Cannot make this file smaller than {}. {}", job.options.limit_text(), if job.shrinks() { "Choose a larger size" } else { "Choose a shorter part" })
}

// GIF delays are whole hundredths of a second, so 25 fps is exact and 30 fps is not.
const VIDEO_TO_GIF: &str =
    "split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a:diff_mode=rectangle";

fn can_copy(kind: Kind, codec: &str, container: &str) -> bool {
    let list: &[&str] = match (kind, container) {
        (Kind::Video | Kind::Audio, "mkv") => return true,
        (Kind::Audio, "mov") if codec.starts_with("pcm_") => return true,
        (Kind::Video, "mp4" | "m4v") => &["h264", "hevc", "av1", "mpeg4", "vp9"],
        (Kind::Audio, "mp4" | "m4v") => &["aac", "mp3", "ac3", "eac3", "alac", "opus", "flac"],
        (Kind::Video, "mov") => &["h264", "hevc", "mpeg4", "prores", "dnxhd", "mjpeg", "cfhd", "qtrle", "png", "v210"],
        (Kind::Audio, "mov") => &["aac", "mp3", "ac3", "eac3", "alac"],
        (Kind::Video, "webm") => &["vp8", "vp9", "av1"],
        (Kind::Audio, "webm") => &["opus", "vorbis"],
        (Kind::Video, "avi") => &["h264", "mpeg4", "msmpeg4v3", "mjpeg", "ffv1", "huffyuv", "rawvideo"],
        (Kind::Audio, "avi") => &["aac", "mp3", "ac3", "mp2", "pcm_s16le", "pcm_u8", "pcm_s24le"],
        (Kind::Video, "ts") => &["h264", "hevc", "mpeg2video"],
        (Kind::Audio, "ts") => &["aac", "mp3", "mp2", "ac3", "eac3"],
        (Kind::Video, "flv") => &["h264", "flv1"],
        (Kind::Audio, "flv") => &["aac", "mp3"],
        (Kind::Video, "3gp") => &["h264", "h263", "mpeg4"],
        (Kind::Audio, "3gp") => &["aac", "amr_nb", "amr_wb"],
        (Kind::Video, "wmv") => &["wmv1", "wmv2", "wmv3", "vc1"],
        (Kind::Audio, "wmv") => &["wmav1", "wmav2", "wmapro", "wmalossless"],
        (Kind::Video, "mpg") => &["mpeg1video", "mpeg2video"],
        (Kind::Audio, "mpg") => &["mp2", "mp3", "ac3"],
        (Kind::Video, "ogv") => &["theora"],
        (Kind::Audio, "ogv") => &["vorbis", "opus", "flac"],
        _ => &[],
    };
    list.contains(&codec)
}

/// Most video codecs need an even width and height. One line of padding avoids cutting pixels.
const PAD_EVEN: &str = "pad=ceil(iw/2)*2:ceil(ih/2)*2";

/// How much data the encoder may use.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Rate {
    /// 10 to 100. At 100 there is no visible difference.
    Quality(u32),
    /// Bits per second.
    Bits(u64),
}

/// The rate options for an encoder, as `option, value, option, value`.
fn rate_options(encoder: &str, rate: Rate) -> Vec<String> {
    let q = match rate {
        Rate::Quality(q) => (100 - q.min(100)) as f32,
        Rate::Bits(b) => {
            let mut v = vec!["-b".to_string(), b.to_string()];
            if encoder != "libtheora" && encoder != "wmv2" {
                v.extend(["-maxrate".into(), (b * 3 / 2).to_string(), "-bufsize".into(), (b * 2).to_string()]);
            }
            return v;
        }
    };
    let scaled = |option: &str, first: f32, step: f32| vec![option.to_string(), format!("{:.0}", first + q * step)];
    match encoder {
        "libvpx-vp9" => [scaled("-crf", 12.0, 0.4), strings(&["-b", "0"])].concat(),
        "libaom-av1" => [scaled("-crf", 14.0, 0.45), strings(&["-b", "0"])].concat(),
        "wmv2" => scaled("-q", 2.0, 0.25),
        "mpeg2video" => [scaled("-q", 2.0, 0.25), strings(&["-maxrate", "80M", "-bufsize", "16M"])].concat(),
        "libtheora" => scaled("-q", 10.0, -0.1),
        _ => scaled("-crf", 12.0, 0.3),
    }
}

/// The encoder and its options, as `name, option, value, option, value`.
/// `hevc` is true if an HEVC video must stay one. H.264 would need more space.
/// `pick` is the choice of Compress: 0 decides by itself, 1 is H.264, 2 is H.265 and 3 is AV1.
fn video_encoder(container: &str, line: &str, rate: Rate, hevc: bool, pick: u32) -> Vec<String> {
    let deep = ["p10", "p12", "p16", "p010"].iter().any(|t| line.contains(t));
    let x265 = |pixels| vec!["libx265", "-preset", "fast", "-x265-params", "log-level=error", "-pix_fmt", pixels];
    let v = match (container, pick) {
        // Players support 10-bit HEVC but not 10-bit H.264.
        ("mp4" | "mov" | "m4v" | "ts" | "mkv", 1) => vec!["libx264", "-preset", "fast", "-pix_fmt", "yuv420p"],
        ("mp4" | "mov" | "m4v" | "ts" | "mkv", 2) => x265(if deep { "yuv420p10le" } else { "yuv420p" }),
        ("mp4" | "mkv" | "webm", 3) => vec![
            "libaom-av1", "-cpu-used", "6", "-row-mt", "1", "-tiles", "2x2",
            "-pix_fmt", if deep { "yuv420p10le" } else { "yuv420p" },
        ],
        _ => video_default(container, line, deep, hevc),
    };
    [strings(&v), rate_options(v[0], rate)].concat()
}

/// The encoder that fits a container best.
fn video_default(container: &str, line: &str, deep: bool, hevc: bool) -> Vec<&'static str> {
    match container {
        "webm" => {
            let pix = match (deep, line.contains("yuva") || line.contains("bgra") || line.contains("rgba")) {
                (true, _) => "yuv420p10le",
                (_, true) => "yuva420p",
                _ => "yuv420p",
            };
            vec![
                "libvpx-vp9", "-deadline", "good", "-cpu-used", "4", "-row-mt", "1",
                "-tile-columns", "2", "-pix_fmt", pix,
            ]
        }
        "wmv" => vec!["wmv2", "-pix_fmt", "yuv420p"],
        "mpg" => {
            let standard = ["23.98", "24", "25", "29.97", "30", "50", "59.94", "60"];
            let mut v = vec!["mpeg2video", "-pix_fmt", "yuv420p"];
            if !standard.iter().any(|s| line.contains(&format!(" {s} fps"))) {
                v.extend(["-r", "30"]);
            }
            v
        }
        "ogv" => vec!["libtheora", "-pix_fmt", "yuv420p"],
        "avi" => vec!["libx264", "-preset", "fast", "-bf", "0", "-pix_fmt", "yuv420p"],
        "mp4" | "mov" | "m4v" | "ts" | "mkv" if hevc => {
            let pixels = if deep { "yuv420p10le" } else { "yuv420p" };
            vec!["libx265", "-preset", "fast", "-x265-params", "log-level=error", "-pix_fmt", pixels]
        }
        // Players support 10-bit HEVC but not 10-bit H.264.
        "mp4" | "mov" | "m4v" | "ts" if deep => {
            vec!["libx265", "-preset", "fast", "-x265-params", "log-level=error", "-pix_fmt", "yuv420p10le"]
        }
        _ => vec!["libx264", "-preset", "fast", "-pix_fmt", "yuv420p"],
    }
}

fn is_lossless_audio(codec: &str) -> bool {
    codec.starts_with("pcm_") || matches!(codec, "flac" | "alac" | "wavpack" | "ape" | "tta" | "truehd" | "wmalossless")
}

/// `kbps` is 0 for the highest bit rate.
fn audio_encoder(container: &str, codec: &str, kbps: u32) -> Vec<String> {
    let mut v = strings(&best_audio_encoder(container, if kbps > 0 { "" } else { codec }));
    if kbps > 0 {
        // Vorbis has a quality setting in this place.
        let at = v.iter().position(|o| o == "-b" || o == "-q").unwrap_or(1);
        v.splice(at..at + 2, ["-b".to_string(), format!("{kbps}k")]);
    }
    v
}

/// The name of the sound format that Compress writes in a container, such as "AAC".
pub fn audio_codec_name(container: &str) -> &'static str {
    match best_audio_encoder(container, "")[0] {
        "libopus" => "Opus",
        "libvorbis" => "Vorbis",
        "libmp3lame" => "MP3",
        "wmav2" => "WMA",
        "mp2" => "MP2",
        _ => "AAC",
    }
}

fn best_audio_encoder(container: &str, codec: &str) -> Vec<&'static str> {
    match container {
        "mp4" | "mov" | "m4v" if is_lossless_audio(codec) => vec!["alac"],
        "webm" | "opus" => {
            vec!["libopus", "-b", "256k", "-filter", "aformat=channel_layouts=7.1|5.1|quad|stereo|mono"]
        }
        "ogv" | "ogg" => vec!["libvorbis", "-q", "10"],
        "avi" | "mp3" => vec!["libmp3lame", "-b", "320k"],
        "wmv" | "wma" => vec!["wmav2", "-b", "320k"],
        "mpg" => vec!["mp2", "-b", "384k"],
        _ => vec!["aac", "-b", "320k"],
    }
}

/// Adds an encoder for output stream `n`. The number keeps its options away from the other streams.
fn push_codec(a: &mut Vec<String>, n: usize, codec: &[String]) {
    a.extend([format!("-c:{n}"), codec[0].clone()]);
    for pair in codec[1..].chunks(2) {
        a.extend([format!("{}:{n}", pair[0]), pair[1].to_string()]);
    }
}

/// What the options ask from a video.
#[derive(Clone, PartialEq, Debug)]
struct Wish {
    rate: Rate,
    /// Filters that change the picture, or nothing.
    filter: Vec<String>,
    /// 0 is the highest bit rate.
    kbps: u32,
    /// The video keeps its format and gets smaller.
    shrinks: bool,
    /// The video format that the user chose for Compress, or 0.
    pick: u32,
    /// The part starts inside the video. A copy could only start at a key frame, which may be seconds away.
    inside: bool,
}

impl Wish {
    fn new(job: &Job, p: &Probe) -> Wish {
        let mut filter = vec![];
        let (fps, size) = (p.video().and_then(Stream::fps), p.size());
        if job.options.fps > 0 && fps.is_none_or(|f| f > job.options.fps as f64) {
            filter.push(format!("fps={}", job.options.fps));
        }
        if let Some(scale) = user_scale(job.options, size) {
            filter.push(scale);
        }
        let rate = quality_rate(job, job.quality());
        let sounds = || p.streams.iter().filter(|s| s.kind == Kind::Audio);
        let large = |s: &Stream| is_lossless_audio(&s.codec) || bit_rate(&s.line).is_some_and(|r| r > 200);
        let kbps = match job.quality() {
            _ if !job.shrinks() || !sounds().any(large) => 0,
            _ if sounds().any(|s| s.line.contains("5.1") || s.line.contains("7.1")) => 384,
            50.. => 160,
            _ => 96,
        };
        let pick = if job.shrinks() { job.settings.num(crate::settings::Num::VideoCodec) as u32 } else { 0 };
        Wish { rate, filter, kbps, shrinks: job.shrinks(), pick, inside: job.options.range.is_some_and(|r| r.0 > 0.0) }
    }

    /// True if the streams can stay as they are.
    fn plain(&self) -> bool {
        self.rate == Rate::Quality(100) && self.filter.is_empty() && !self.inside
    }

    /// Divides the size limit between picture and sound. `factor` makes room after a file that was too large.
    fn fit(&mut self, job: &Job, seconds: f64, size: (u32, u32), fps: f64, sounds: usize, factor: f64) {
        let total = job.options.limit_bytes() as f64 * 8.0 * 0.96 * factor / seconds.max(0.1);
        self.kbps = if sounds == 0 { 0 } else { (total * 0.15 / sounds as f64 / 1000.0).clamp(32.0, 192.0) as u32 };
        // More than this is only wasted on short videos.
        let bits = (total - (self.kbps as usize * sounds) as f64 * 1000.0).clamp(20_000.0, 100_000_000.0);
        self.rate = Rate::Bits(bits as u64);
        // With too few bits for each pixel the picture falls apart, so it gets smaller instead.
        let (w, h) = (size.0.max(1) as f64, size.1.max(1) as f64);
        let fps = if job.options.fps > 0 { fps.min(job.options.fps as f64) } else { fps };
        let side = ((bits / (fps * 0.05)).sqrt() * (w.min(h) / w.max(h)).sqrt()).max(144.0) as u32;
        let (fw, fh) = job.options.fit(w as u32, h as u32, true);
        let now = fw.min(fh);
        if side < now {
            self.filter.retain(|f| !f.starts_with("scale="));
            self.filter.push(shortest(side));
        }
    }

    fn filters(&self) -> String {
        self.filter.iter().map(String::as_str).chain([PAD_EVEN]).collect::<Vec<_>>().join(",")
    }
}

/// The words in the result for streams that were encoded again.
fn encoded_note(encoded: &[&str], wish: &Wish) -> String {
    match (encoded, wish.rate) {
        ([], _) => "Streams copied, no quality loss".to_string(),
        (list, Rate::Quality(100)) => format!("Re-encoded {}, high quality", list.join(" and ")),
        // A size limit picks the bit rate, so the user learns which one.
        (list, Rate::Bits(b)) => format!("Re-encoded {}, video at {}", list.join(" and "), bit_rate_text(b)),
        (list, _) => format!("Re-encoded {}", list.join(" and ")),
    }
}

/// Bits per second in words, such as "850 kbps" or "2.1 Mbps".
fn bit_rate_text(bits: u64) -> String {
    if bits >= 1_000_000 { format!("{:.1} Mbps", bits as f64 / 1e6) } else { format!("{} kbps", bits / 1000) }
}

/// The quality of the slider as the rate of the encoder.
fn quality_rate(job: &Job, quality: u32) -> Rate {
    // The quality of these old formats falls much faster.
    let old = matches!(job.to.id, "wmv" | "mpg" | "ogv");
    Rate::Quality(if job.shrinks() && !old { smaller(quality) } else { quality })
}

/// The highest quality of the slider, from 10 to 100, whose file fits the size limit, and the size it is expected to have.
/// Two short pieces stand for a long video. Nothing if quality 10 is still too large.
pub fn quality_for_limit(job: &Job) -> Res<Option<(u32, f64)>> {
    let p = probe(job)?;
    let limit = job.options.limit_bytes() as f64;
    let (start, seconds) = p.part(job);
    let pieces: Vec<(f64, f64)> = if seconds <= 12.0 { vec![(start, seconds)] } else { vec![(start + seconds * 0.25, 3.0), (start + seconds * 0.7, 3.0)] };
    let measured: f64 = pieces.iter().map(|x| x.1).sum();
    let quiet = |_: f32| {};
    let size_at = |quality: u32| -> Res<f64> {
        let mut total = 0.0;
        for (at, length) in &pieces {
            job.check()?;
            let mut options = *job.options;
            options.range = Some((*at, at + length));
            let piece = Job { stem: "piece".into(), work: job.work.clone(), options: &options, progress: &quiet, ..*job };
            let mut wish = Wish::new(&piece, &p);
            wish.rate = quality_rate(job, quality);
            let out = piece.out();
            let copy: &[Kind] = if wish.kbps == 0 { &[Kind::Audio] } else { &[] };
            let (args, _, _) = video_plan(&piece, &p, copy, &wish);
            if run(&piece, *length, &args, &out).is_err() {
                let (args, _, _) = video_plan(&piece, &p, &[], &wish);
                run(&piece, *length, &args, &out)?;
            }
            total += std::fs::metadata(&out).map_or(0, |m| m.len()) as f64;
            let _ = std::fs::remove_file(&out);
        }
        Ok(total * seconds / measured)
    };
    // The pieces only estimate the size, so the file needs some room.
    let fits = |size: f64| size <= limit * 0.93;
    let best = job.quality().clamp(10, 100);
    let top = size_at(best)?;
    if fits(top) {
        return Ok(Some((best, top)));
    }
    let bottom = size_at(10)?;
    if !fits(bottom) {
        return Ok(None);
    }
    let (mut low, mut high, mut size) = (10, best, bottom);
    while high - low > 4 {
        let middle = (low + high) / 2;
        let s = size_at(middle)?;
        if fits(s) { (low, size) = (middle, s) } else { high = middle }
    }
    Ok(Some((low, size)))
}

fn video(job: &Job, p: &Probe) -> Res<Option<String>> {
    let Some(v) = p.video() else { return Err("The file has no video".into()) };
    let seconds = p.part(job).1;
    let mut wish = Wish::new(job, p);
    let limit = job.options.limit_bytes();
    let write = |wish: &Wish| -> Res<String> {
        let all = [Kind::Video, Kind::Audio];
        let first = if wish.plain() { &all[..] } else if wish.kbps == 0 { &all[1..] } else { &[] };
        let (mut args, mut encoded, dropped) = video_plan(job, p, first, wish);
        let mut result = run(job, seconds, &args, &job.out());
        // Some streams are valid for the container but still rejected, so encode one more kind each time.
        for copy in [&[Kind::Audio][..], &[]] {
            if result.is_ok() || copy.len() >= first.len() {
                continue;
            }
            job.check()?;
            let (next, names, _) = video_plan(job, p, copy, wish);
            if next != args {
                (args, encoded) = (next, names);
                result = run(job, seconds, &args, &job.out());
            }
        }
        result?;
        let mut note = encoded_note(&encoded, wish);
        if dropped {
            note += ". Extra tracks left out";
        }
        Ok(note)
    };
    let share = if p.seconds > 0.0 { seconds / p.seconds } else { 1.0 };
    let original = std::fs::metadata(job.src).map_or(0, |m| m.len()) as f64 * share;
    if limit == 0 || original < limit as f64 * 0.98 {
        let note = write(&wish)?;
        if limit == 0 {
            return Ok(Some(note));
        }
        if made(job) <= limit {
            return Ok(Some(format!("Quality {}. {note}", job.quality())));
        }
    }
    // A size limit picks the highest quality that fits, so the user learns the number of the slider.
    if let Some((quality, _)) = quality_for_limit(job)? {
        let mut tried = vec![];
        for q in [quality, quality.saturating_sub(10).max(10), 10] {
            if tried.contains(&q) {
                continue;
            }
            tried.push(q);
            job.check()?;
            wish.rate = quality_rate(job, q);
            let note = write(&wish)?;
            if made(job) <= limit {
                return Ok(Some(format!("Quality {q}. {note}")));
            }
        }
    }
    // Even quality 10 is too large, so the bit rate goes down and the picture gets smaller.
    let sounds = p.streams.iter().filter(|s| s.kind == Kind::Audio).count();
    let size = v.size().unwrap_or((1920, 1080));
    fit(job, &mut |factor| {
        wish.fit(job, seconds, size, v.fps().unwrap_or(30.0), sounds, factor);
        write(&wish)
    })
    .map(Some)
}

fn made(job: &Job) -> u64 {
    std::fs::metadata(job.out()).map_or(0, |m| m.len())
}

/// Encodes with fewer bits each time until the file fits the limit.
fn fit(job: &Job, write: &mut dyn FnMut(f64) -> Res<String>) -> Res<String> {
    let limit = job.options.limit_bytes();
    let mut factor = 1.0;
    for _ in 0..4 {
        job.check()?;
        let note = write(factor)?;
        let size = made(job);
        if size <= limit {
            return Ok(note);
        }
        factor *= limit as f64 / size as f64 * 0.97;
    }
    Err(too_long(job))
}

/// Builds the FFmpeg arguments. `copy` lists the kinds of streams that may be copied.
/// Returns them with the kinds of streams that lose data, and whether a track is left out.
fn video_plan(job: &Job, p: &Probe, copy: &[Kind], wish: &Wish) -> (Vec<String>, Vec<&'static str>, bool) {
    let mut a = part_input(job, p);
    let (plan, encoded, dropped) = stream_plan(job.to.id, p, copy, wish, job.options.range.is_some());
    a.extend(plan);
    (a, encoded, dropped)
}

fn stream_plan(to: &str, p: &Probe, copy: &[Kind], wish: &Wish, cut: bool) -> (Vec<String>, Vec<&'static str>, bool) {
    let (mut a, mut n, mut encoded, mut dropped) = (vec![], 0, vec![], p.other > 0);
    let mp4_like = matches!(to, "mp4" | "mov" | "m4v");
    for s in &p.streams {
        let copies = copy.contains(&s.kind) && can_copy(s.kind, &s.codec, to);
        let text = matches!(s.codec.as_str(), "subrip" | "srt" | "ass" | "ssa" | "mov_text" | "webvtt" | "text");
        let codec = match s.kind {
            Kind::Video | Kind::Audio if copies => strings(&["copy"]),
            Kind::Video => {
                encoded.push("video");
                [video_encoder(to, &s.line, wish.rate, wish.shrinks && s.codec == "hevc", wish.pick), vec!["-filter".into(), wish.filters()]].concat()
            }
            Kind::Audio => {
                let e = audio_encoder(to, &s.codec, wish.kbps);
                if e[0] != "alac" {
                    encoded.push("audio");
                }
                e
            }
            Kind::Subtitle if to == "mkv" => strings(&[if s.codec == "mov_text" { "srt" } else { "copy" }]),
            Kind::Subtitle if mp4_like && text => strings(&["mov_text"]),
            Kind::Subtitle if to == "webm" && text => strings(&["webvtt"]),
            // A cover picture has no length, so it cannot be cut.
            Kind::Cover if mp4_like && !cut => strings(&["copy"]),
            _ => {
                dropped = true;
                continue;
            }
        };
        a.extend(["-map".into(), format!("0:{}", s.index)]);
        push_codec(&mut a, n, &codec);
        if s.kind == Kind::Cover {
            a.extend([format!("-disposition:{n}"), "attached_pic".into()]);
        }
        // Apple players only open HEVC with this tag.
        if mp4_like && (codec[0] == "libx265" || (s.codec == "hevc" && codec[0] == "copy")) {
            a.extend([format!("-tag:{n}"), "hvc1".into()]);
        }
        // AVI needs start codes between the H.264 units. MP4 and MKV store lengths instead.
        if to == "avi" && s.codec == "h264" && codec[0] == "copy" {
            a.extend([format!("-bsf:{n}"), "h264_mp4toannexb".into()]);
        }
        n += 1;
    }
    if mp4_like {
        a.extend(strings(&["-movflags", "+faststart"]));
    }
    a.extend(strings(&["-max_muxing_queue_size", "4096"]));
    encoded.sort();
    encoded.dedup();
    (a, encoded, dropped)
}

/// The sample size to store so that nothing is cut off.
fn depth(line: &str) -> u8 {
    if line.contains("(24 bit)") || line.contains("s24") {
        24
    } else if line.contains("s32") {
        32
    } else if line.contains("flt") || line.contains("dbl") {
        24
    } else {
        16
    }
}

fn sample_rate(line: &str) -> u32 {
    line.split(", ").find_map(|part| part.strip_suffix(" Hz")?.parse().ok()).unwrap_or(0)
}

fn audio(job: &Job, p: &Probe) -> Res<Option<String>> {
    let to = job.to.id;
    let s = p.streams.iter().find(|s| s.kind == Kind::Audio).ok_or("The file has no audio")?;
    let tracks = p.streams.iter().filter(|s| s.kind == Kind::Audio).count();
    let from = s.codec.as_str();
    let o = job.options;
    let seconds = p.part(job).1;
    let mut kbps = o.kbps;
    let float_pcm = matches!(from, "pcm_f32le" | "pcm_f64le" | "pcm_f32be" | "pcm_f64be");
    let copy = match to {
        "m4a" => from == "aac" || from == "alac",
        "ogg" => from == "vorbis",
        "wma" => matches!(from, "wmav2" | "wmapro" | "wmalossless"),
        "aac" | "mp3" | "flac" | "opus" => from == to,
        _ => false,
    } && kbps == 0;
    // A copied stream is never larger than the file it comes from.
    let size = std::fs::metadata(job.src).map_or(0, |m| m.len()) as f64 * seconds / p.seconds.max(0.1);
    let copy = copy && (o.limit_bytes() == 0 || size <= o.limit_bytes() as f64);
    if o.limit_bytes() > 0 && !copy {
        let most = (o.limit_bytes() as f64 * 8.0 * 0.96 / seconds / 1000.0) as u32;
        let steps = [320, 256, 224, 192, 160, 128, 112, 96, 80, 64, 48, 40, 32];
        let fits = *steps.iter().find(|s| **s <= most).ok_or_else(|| too_long(job))?;
        if fits < 320 && (kbps == 0 || fits < kbps) {
            kbps = fits;
        }
    }
    let codec = match (to, depth(&s.line)) {
        _ if copy => vec!["copy"],
        _ if kbps > 0 => vec![],
        ("wav", _) if float_pcm => vec![if from.contains("64") { "pcm_f64le" } else { "pcm_f32le" }],
        ("wav", 16) => vec!["pcm_s16le"],
        ("wav", 24) => vec!["pcm_s24le"],
        ("wav", _) => vec!["pcm_s32le"],
        ("aiff", 16) => vec!["pcm_s16be"],
        ("aiff", 24) => vec!["pcm_s24be"],
        ("aiff", _) => vec!["pcm_s32be"],
        ("flac", 16) => vec!["flac", "-sample_fmt", "s16"],
        // The experimental flag allows 32-bit FLAC.
        ("flac", 32) => vec!["flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "32", "-strict", "experimental"],
        ("flac", _) => vec!["flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"],
        ("m4a", 16) if is_lossless_audio(from) => vec!["alac", "-sample_fmt", "s16p"],
        ("m4a", _) if is_lossless_audio(from) => vec!["alac", "-sample_fmt", "s32p"],
        _ => vec![],
    };
    let codec = if codec.is_empty() { audio_encoder(to, from, kbps) } else { strings(&codec) };
    let mut a = part_input(job, p);
    a.extend(["-map".into(), format!("0:{}", s.index)]);
    push_codec(&mut a, 0, &codec);
    let cover = p.streams.iter().find(|s| s.kind == Kind::Cover && matches!(s.codec.as_str(), "mjpeg" | "png"));
    if let Some(c) = cover.filter(|_| o.range.is_none() && matches!(to, "mp3" | "flac" | "m4a") && !job.settings.on(crate::settings::Flag::Strip)) {
        a.extend(["-map".into(), format!("0:{}", c.index)]);
        push_codec(&mut a, 1, &strings(&["copy", "-disposition", "attached_pic"]));
    }
    match to {
        // Files over 4 GB need the RF64 header.
        "wav" => a.extend(strings(&["-rf64", "auto"])),
        "mp3" => a.extend(strings(&["-id3v2_version", "3"])),
        "wma" if !copy && sample_rate(&s.line) > 48000 => a.extend(strings(&["-ar", "48000"])),
        _ => {}
    }
    run(job, seconds, &a, &job.out())?;
    Ok(if tracks > 1 {
        Some(format!("First of {tracks} audio tracks"))
    } else if copy {
        Some("Audio copied, no quality loss".to_string())
    } else if float_pcm && matches!(to, "flac" | "aiff" | "m4a") {
        Some("Float samples stored as 24-bit".to_string())
    } else if codec[0] == "alac" && depth(&s.line) == 32 {
        Some("32-bit samples stored as 24-bit".to_string())
    } else {
        None
    })
}

/// Animated image to animated image. Keeps every frame and its delay.
pub fn animation(job: &Job) -> Res<Option<String>> {
    let p = probe(job)?;
    let (w, h) = p.size().ok_or("The file has no pictures")?;
    let full = w.max(h);
    let quality = match job.options {
        // With a size limit, fewer details are better than a tiny picture.
        o if job.shrinks() && o.limit_bytes() > 0 => 60,
        _ if job.shrinks() && job.to.id == "avif" => smaller(job.quality()),
        _ => job.quality(),
    };
    let write = |side: u32| {
        let scale = if side < full { format!("{},", longest(side)) } else { String::new() };
        let mut a = input(job.src);
        if side < full && matches!(job.to.id, "png" | "webp") {
            a.extend(["-vf".into(), longest(side)]);
        }
        a.extend(match job.to.id {
            "png" => strings(&["-f", "apng", "-plays", "0"]),
            "webp" if quality < 100 => {
                let q = quality.to_string();
                strings(&["-c:v", "libwebp_anim", "-quality", &q, "-loop", "0", "-pix_fmt", "yuva420p"])
            }
            "webp" => strings(&["-c:v", "libwebp_anim", "-lossless", "1", "-loop", "0", "-pix_fmt", "bgra"]),
            "gif" if job.shrinks() => {
                let colors = color_count(quality);
                let palette = format!("split[a][b];[a]palettegen=max_colors={colors}:stats_mode=full[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle");
                strings(&["-filter_complex", &format!("{scale}{palette}"), "-loop", "0"])
            }
            "gif" => {
                let palette = "split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1:dither=none";
                strings(&["-filter_complex", &format!("{scale}{palette}"), "-loop", "0"])
            }
            _ => {
                let split = avif_split(quality).replace("[0:v]", &format!("[0:v]{scale}"));
                [strings(&["-filter_complex", &split, "-map", "[c]", "-map", "[a]"]), avif_options(quality)].concat()
            }
        });
        a.extend(strings(&["-fps_mode", "passthrough"]));
        run(job, p.seconds, &a, &job.out())
    };
    let (w, h) = job.options.fit(w, h, false);
    shrink_to_fit(job, w.max(h).min(full), &write)?;
    Ok(Some("Animation kept".into()))
}

/// The quality for a file that has to get smaller. The encoders keep more detail than the number says.
pub fn smaller(quality: u32) -> u32 {
    (quality * 27 / 25).saturating_sub(28).max(5)
}

/// How many colors a PNG or GIF keeps: 16 at quality 10, 256 from quality 95.
pub fn color_count(quality: u32) -> u32 {
    let steps = (quality.clamp(10, 95) - 10) as f32 / 85.0;
    (2f32.powf(4.0 + 4.0 * steps).round() as u32).clamp(16, 256)
}

/// How much of the color error a PNG passes on to the next pixels. Fewer colors pass on less.
/// Spread errors make noise, and noise takes space, so a lower quality would otherwise make a larger file.
pub fn color_spread(quality: u32) -> f32 {
    0.85 * (color_count(quality) as f32 / 256.0).powf(0.75)
}

/// AVIF stores transparency as a second, gray stream.
const AVIF_SPLIT: &str = "[0:v]format=gbrap,split[x][y];[x]format=gbrp[c];[y]alphaextract,format=gray,setparams=colorspace=smpte170m:range=pc[a]";

/// Half the color detail harms drawings, so only small files do that.
fn avif_colors(quality: u32) -> &'static str {
    match quality {
        100.. => "gbrp",
        60.. => "yuv444p",
        _ => "yuv420p",
    }
}

/// Lossless AVIF stores red, green and blue. The smaller files store brightness and color.
fn avif_split(quality: u32) -> String {
    AVIF_SPLIT.replace("format=gbrp[c]", &format!("format={}[c]", avif_colors(quality)))
}

/// Quality 100 is lossless.
fn avif_options(quality: u32) -> Vec<String> {
    let mut v = strings(&["-c:v", "libaom-av1", "-cpu-used", "6", "-row-mt", "1"]);
    if quality >= 100 {
        v.extend(strings(&["-aom-params", "lossless=1"]));
    } else {
        v.extend(["-crf".into(), ((100 - quality) * 60 / 100 + 4).to_string(), "-b:v".into(), "0".into()]);
    }
    v
}

/// Encodes one PNG as WebP. Quality 100 is lossless.
pub fn still_webp(job: &Job, png: &Path, has_alpha: bool, quality: u32, out: &Path) -> Res<()> {
    let (q, pixels) = (quality.to_string(), if has_alpha { "yuva420p" } else { "yuv420p" });
    let mut a = input(png);
    if quality >= 100 {
        a.extend(strings(&["-c:v", "libwebp", "-lossless", "1", "-compression_level", "4", "-pix_fmt", "bgra", "-frames:v", "1"]));
        return run(job, 0.0, &a, out);
    }
    a.extend(strings(&["-c:v", "libwebp", "-quality", &q, "-compression_level", "5", "-pix_fmt", pixels, "-frames:v", "1"]));
    run(job, 0.0, &a, out)
}

/// Encodes one PNG as AVIF.
pub fn still_avif(job: &Job, png: &Path, has_alpha: bool, quality: u32, out: &Path) -> Res<()> {
    let mut a = input(png);
    if has_alpha {
        a.extend(strings(&["-filter_complex", &avif_split(quality), "-map", "[c]", "-map", "[a]"]));
    } else {
        a.extend(strings(&["-vf", &format!("format={}", avif_colors(quality))]));
    }
    a.extend(avif_options(quality));
    a.extend(strings(&["-still-picture", "1", "-frames:v", "1"]));
    if has_alpha {
        a.extend(strings(&["-frames:v:1", "1"]));
    }
    run(job, 0.0, &a, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_stream_list() {
        let p = parse_probe(
            "  Duration: 01:02:03.50, start: 0.000000, bitrate: 1 kb/s\n\
             \x20 Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv), 320x240, 25 fps (default)\n\
             \x20 Stream #0:1(eng): Audio: pcm_s24le, 48000 Hz, stereo, s32 (24 bit), 2304 kb/s\n\
             \x20 Stream #0:2: Video: mjpeg (Baseline), yuvj420p, 100x100 (attached pic)\n\
             \x20 Stream #0:3: Data: none (tmcd / 0x64636D74)\n",
        );
        assert_eq!(p.seconds, 3723.5);
        assert_eq!(p.other, 1);
        let kinds: Vec<_> = p.streams.iter().map(|s| (s.index, s.kind, s.codec.as_str())).collect();
        assert_eq!(kinds, [(0, Kind::Video, "h264"), (1, Kind::Audio, "pcm_s24le"), (2, Kind::Cover, "mjpeg")]);
        assert_eq!(depth(&p.streams[1].line), 24);
    }

    #[test]
    fn copies_what_fits_and_encodes_the_rest() {
        let wish = Wish { rate: Rate::Quality(100), filter: vec![], kbps: 0, shrinks: false, pick: 0, inside: false };
        let p = parse_probe("Stream #0:0: Video: h264 (High), yuv420p, 2x2, 25 fps\nStream #0:1: Audio: pcm_s16le, 8000 Hz, s16\n");
        let (args, encoded, _) = stream_plan("mp4", &p, &[Kind::Video, Kind::Audio], &wish, false);
        let line = args.join(" ");
        assert_eq!((p.video().unwrap().size(), p.video().unwrap().fps()), (Some((2, 2)), Some(25.0)));
        assert!(line.contains("-c:0 copy") && line.contains("-c:1 alac"), "{line}");
        assert!(encoded.is_empty());
    }
}

/// The quality that Merge encodes at when the files differ. It has no visible loss and keeps the file smaller than 100.
const MERGE_QUALITY: u32 = 90;

/// A path in a list for the concat reader of FFmpeg.
fn concat_line(path: &Path) -> String {
    format!("file '{}'\n", path.to_string_lossy().replace('\\', "/").replace('\'', "'\\''"))
}

/// The options that read several files one after the other, as one input.
fn concat_input(job: &Job, files: &[std::path::PathBuf]) -> Res<Vec<String>> {
    let list = job.temp("list.txt");
    std::fs::write(&list, files.iter().map(|f| concat_line(f)).collect::<String>()).map_err(super::err("Cannot write the list"))?;
    Ok(strings(&["-f", "concat", "-safe", "0", "-protocol_whitelist", "file,pipe,crypto,data", "-i"])
        .into_iter()
        .chain([list.to_string_lossy().into_owned()])
        .collect())
}

/// The part of a stream line that must match for copied streams to join, such as "yuv420p".
fn pixel_format(line: &str) -> &str {
    line.split(", ").nth(1).unwrap_or("").split([' ', '(']).next().unwrap_or("")
}

/// The channel layout of an audio stream, such as "stereo".
fn channels(line: &str) -> &str {
    line.split(", ").find(|p| matches!(*p, "mono" | "stereo") || p.contains("channels") || p.contains('.')).unwrap_or("")
}

/// Joins videos in the order given. The streams are copied if all files match, otherwise encoded again at the size of the first.
pub fn merge_video(job: &Job, files: &[std::path::PathBuf]) -> Res<Option<String>> {
    let probes = files.iter().map(|f| probe_file(f)).collect::<Res<Vec<_>>>()?;
    let to = job.to.id;
    for (f, p) in files.iter().zip(&probes) {
        if p.video().is_none() {
            return Err(format!("{} has no video", f.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    let seconds: f64 = probes.iter().map(|p| p.seconds).sum();
    let audio = |p: &Probe| p.streams.iter().find(|s| s.kind == Kind::Audio).map(|s| (s.codec.clone(), sample_rate(&s.line), channels(&s.line).to_string()));
    let first = &probes[0];
    let v0 = first.video().unwrap();
    let same_video = probes.iter().all(|p| {
        let v = p.video().unwrap();
        v.codec == v0.codec && v.size() == v0.size() && v.fps() == v0.fps() && pixel_format(&v.line) == pixel_format(&v0.line) && p.turned == first.turned
    });
    let a0 = audio(first);
    let same_audio = probes.iter().all(|p| audio(p) == a0);
    let copy = same_video
        && same_audio
        && can_copy(Kind::Video, &v0.codec, to)
        && a0.as_ref().is_none_or(|a| can_copy(Kind::Audio, &a.0, to));
    let out = job.out();
    if copy {
        let mut a = concat_input(job, files)?;
        a.extend(strings(&["-map", "0:v:0", "-map", "0:a:0?", "-c", "copy"]));
        if matches!(to, "mp4" | "mov" | "m4v") {
            a.extend(strings(&["-movflags", "+faststart"]));
        }
        run(job, seconds, &a, &out)?;
        return Ok(Some("Streams copied, no quality loss".into()));
    }
    let (w, h) = first.size().unwrap_or((1280, 720));
    let (w, h) = (w + w % 2, h + h % 2);
    let fps = v0.fps().filter(|f| *f > 0.0 && *f <= 120.0).unwrap_or(30.0);
    let any_audio = probes.iter().any(|p| audio(p).is_some());
    let mut a = vec![];
    for f in files {
        a.extend(input(f));
    }
    let mut graph = String::new();
    let mut joined = String::new();
    for (i, p) in probes.iter().enumerate() {
        graph += &format!(
            "[{i}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps},format=yuv420p[v{i}];"
        );
        joined += &format!("[v{i}]");
        if any_audio {
            if audio(p).is_some() {
                graph += &format!("[{i}:a:0]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo[a{i}];");
            } else {
                graph += &format!("anullsrc=r=48000:cl=stereo,atrim=duration={:.3},aformat=sample_fmts=fltp[a{i}];", p.seconds.max(0.1));
            }
            joined += &format!("[a{i}]");
        }
    }
    let n = files.len();
    graph += &format!("{joined}concat=n={n}:v=1:a={}[v]{}", any_audio as u8, if any_audio { "[a]" } else { "" });
    a.extend(["-filter_complex".into(), graph, "-map".into(), "[v]".into()]);
    let codec = video_encoder(to, &v0.line, Rate::Quality(MERGE_QUALITY), v0.codec == "hevc", 0);
    push_codec(&mut a, 0, &codec);
    if any_audio {
        a.extend(["-map".into(), "[a]".into()]);
        push_codec(&mut a, 1, &strings(&best_audio_encoder(to, "")));
    }
    if matches!(to, "mp4" | "mov" | "m4v") {
        a.extend(strings(&["-movflags", "+faststart"]));
    }
    run(job, seconds, &a, &out)?;
    Ok(Some(format!("Encoded again at quality {MERGE_QUALITY} and {w}x{h}, because the files differ")))
}

/// Joins audio files in the order given. The sound is copied if all files match and the format can hold it.
pub fn merge_audio(job: &Job, files: &[std::path::PathBuf]) -> Res<Option<String>> {
    let probes = files.iter().map(|f| probe_file(f)).collect::<Res<Vec<_>>>()?;
    let to = job.to.id;
    let mut streams = vec![];
    for (f, p) in files.iter().zip(&probes) {
        let s = p.streams.iter().find(|s| s.kind == Kind::Audio);
        streams.push(s.ok_or_else(|| format!("{} has no audio", f.file_name().unwrap_or_default().to_string_lossy()))?);
    }
    let seconds: f64 = probes.iter().map(|p| p.seconds).sum();
    let s0 = streams[0];
    let key = |s: &Stream| (s.codec.clone(), sample_rate(&s.line), channels(&s.line).to_string());
    let same = streams.iter().all(|s| key(s) == key(s0));
    let from = s0.codec.as_str();
    let fits = match to {
        "m4a" => from == "aac" || from == "alac",
        "ogg" => from == "vorbis",
        "wma" => matches!(from, "wmav2" | "wmapro" | "wmalossless"),
        "aac" | "mp3" | "flac" | "opus" => from == to,
        "wav" => from.starts_with("pcm_") && from.ends_with("le"),
        "aiff" => from.starts_with("pcm_") && from.ends_with("be"),
        _ => false,
    };
    let out = job.out();
    let mut a;
    let note;
    if same && fits {
        a = concat_input(job, files)?;
        a.extend(strings(&["-map", "0:a:0", "-c", "copy"]));
        note = "Audio copied, no quality loss".to_string();
    } else {
        let rate = streams.iter().map(|s| sample_rate(&s.line)).max().unwrap_or(48000).clamp(8000, 192_000);
        let layout = if streams.iter().all(|s| channels(&s.line) == "mono") { "mono" } else { "stereo" };
        let deep = streams.iter().map(|s| depth(&s.line)).max().unwrap_or(16);
        let lossless = streams.iter().all(|s| is_lossless_audio(&s.codec));
        a = vec![];
        for f in files {
            a.extend(input(f));
        }
        let mut graph = String::new();
        for i in 0..files.len() {
            graph += &format!("[{i}:a:0]aresample={rate},aformat=sample_fmts=fltp:channel_layouts={layout}[a{i}];");
        }
        graph += &(0..files.len()).map(|i| format!("[a{i}]")).collect::<String>();
        graph += &format!("concat=n={}:v=0:a=1[a]", files.len());
        a.extend(["-filter_complex".into(), graph, "-map".into(), "[a]".into()]);
        let codec = match (to, deep) {
            ("wav", 16) => vec!["pcm_s16le"],
            ("wav", _) => vec!["pcm_s24le"],
            ("aiff", 16) => vec!["pcm_s16be"],
            ("aiff", _) => vec!["pcm_s24be"],
            ("flac", 16) => vec!["flac", "-sample_fmt", "s16"],
            ("flac", _) => vec!["flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"],
            ("m4a", 16) if lossless => vec!["alac", "-sample_fmt", "s16p"],
            ("m4a", _) if lossless => vec!["alac", "-sample_fmt", "s32p"],
            _ => vec![],
        };
        let codec = if codec.is_empty() { strings(&best_audio_encoder(to, "")) } else { strings(&codec) };
        push_codec(&mut a, 0, &codec);
        if to == "wma" && rate > 48000 {
            a.extend(strings(&["-ar", "48000"]));
        }
        note = if is_lossless_audio(&codec[0]) || codec[0].starts_with("pcm_") {
            "Joined without loss".to_string()
        } else {
            format!("Encoded again as {}, because the files differ", audio_codec_name(to))
        };
    }
    match to {
        "wav" => a.extend(strings(&["-rf64", "auto"])),
        "mp3" => a.extend(strings(&["-id3v2_version", "3"])),
        _ => {}
    }
    run(job, seconds, &a, &out)?;
    Ok(Some(note))
}
