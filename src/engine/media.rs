//! Video, audio, subtitles and animations. FFmpeg runs as a separate program.

mod rewind;
pub mod sizes;
pub mod tape;

use super::draft::At;
use super::ink::{self, Ink};
use super::merge::{Item, Join, LONGEST_JOIN, SPEEDS, Touch};
use super::{Job, Res, effects, process};
use crate::formats::Family;
use crate::settings::{Flag, Num, Paint, Settings};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Video,
    Audio,
    Subtitle,
    Cover,
}

#[derive(Debug, Clone)]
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

#[derive(Debug, Default, Clone)]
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

/// Reads each file once, although many items can be parts of the same one.
fn probe_all(items: &[Item]) -> Res<Vec<Probe>> {
    let mut known: HashMap<&Path, Probe> = HashMap::new();
    for i in items {
        if !known.contains_key(i.path.as_path()) {
            known.insert(&i.path, probe_file(&i.path)?);
        }
    }
    Ok(items.iter().map(|i| known[i.path.as_path()].clone()).collect())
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
    super::image::bitmap(&process::output(&mut cmd)?.0).ok()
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

/// An MPG is made in two ways at the same time, and the smaller one stays.
fn run(job: &Job, seconds: f64, args: &[String], out: &Path) -> Res<()> {
    match plain_mpeg(args) {
        Some(plain) => smaller_of(job, seconds, [args, &plain], out),
        None => run_one(job, seconds, args, out),
    }
}

/// The options of an MPG without the extra work on each block. That is smaller for some videos.
fn plain_mpeg(args: &[String]) -> Option<Vec<String>> {
    let at = args.iter().position(|a| a.starts_with("-mbd"))?;
    let q = args.iter().position(|a| a.starts_with("-q"))?;
    let steps = (args.get(q + 1)?.parse::<f32>().ok()? / FINER).round();
    let mut plain = args.to_vec();
    plain[q + 1] = format!("{steps:.0}");
    plain.drain(at..at + 4);
    Some(plain)
}

/// Runs FFmpeg with both lists of options at the same time, and keeps the smaller file.
fn smaller_of(job: &Job, seconds: f64, [first, second]: [&[String]; 2], out: &Path) -> Res<()> {
    let other = job.temp(&format!("other-{}", out.file_name().unwrap_or_default().to_string_lossy()));
    let quiet = Job { stem: job.stem.clone(), work: job.work.clone(), progress: &|_| {}, ..*job };
    let (a, b) = std::thread::scope(|scope| {
        let b = scope.spawn(|| run_one(&quiet, seconds, second, &other));
        (run_one(job, seconds, first, out), b.join().unwrap_or_else(|_| Err("FFmpeg failed".into())))
    });
    let size = |p: &Path| std::fs::metadata(p).map_or(u64::MAX, |m| m.len());
    let better = b.is_ok() && (a.is_err() || size(&other) < size(out));
    if better {
        std::fs::rename(&other, out).or_else(|_| std::fs::copy(&other, out).map(|_| ())).map_err(super::err("Cannot write the file"))?;
    }
    let _ = std::fs::remove_file(&other);
    if better { Ok(()) } else { a }
}

fn run_one(job: &Job, seconds: f64, args: &[String], out: &Path) -> Res<()> {
    run_with(job, seconds, args, out, process::command(process::ffmpeg().ok_or("FFmpeg is missing")?))
}

fn run_with(job: &Job, seconds: f64, args: &[String], out: &Path, mut cmd: std::process::Command) -> Res<()> {
    cmd.args(["-hide_banner", "-v", "error", "-nostats", "-progress", "pipe:1", "-y"]);
    cmd.args(args);
    if job.settings.on(Flag::Quiet) {
        cmd.args(["-threads", &job.threads().to_string()]);
    }
    if job.settings.on(Flag::Strip) {
        cmd.args(["-map_metadata", "-1", "-fflags", "+bitexact"]);
        // The chapters of a merge are new, so they stay.
        if !args.iter().any(|a| a == "-map_chapters") {
            cmd.args(["-map_chapters", "-1"]);
        }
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
    // FFmpeg leaves some space in a GIF. Very large ones stay as they are.
    if out.extension().is_some_and(|e| e == "gif") && std::fs::metadata(out).is_ok_and(|m| m.len() < 1 << 28) {
        let small = std::fs::read(out).ok().and_then(|gif| super::pool(job.settings).install(|| super::lzw::smaller_gif(&gif)));
        small.map_or(Ok(()), |s| std::fs::write(out, s)).map_err(super::err("Cannot write the image"))?;
    }
    Ok(())
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The options for an input file. FFmpeg may only read local files, because playlists can point to the network.
pub fn input(path: &Path) -> Vec<String> {
    vec!["-protocol_whitelist".into(), "file,pipe,crypto,data".into(), "-i".into(), path.to_string_lossy().into_owned()]
}

/// A file that holds only the pixels, 8 bits per channel.
pub fn raw_input(path: &Path, (w, h): (u32, u32), alpha: bool) -> Vec<String> {
    let mut a = strings(&["-f", "rawvideo", "-pix_fmt", if alpha { "rgba" } else { "rgb24" }, "-s", &format!("{w}x{h}")]);
    a.extend(input(path));
    a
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
        wish.plain() && !wish.sound && video_plan(job, &p, &[Kind::Video, Kind::Audio], &wish).1.is_empty()
    };
    job.to.family == Family::Video && probe(job).is_ok_and(plan)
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
    /// Up to 100, where there is no visible difference. The lowest of Compress is below 0.
    Quality(i32),
    /// Bits per second.
    Bits(u64),
}

/// The extra work on each block of an MPG takes away some detail, so its steps are finer by this much.
const FINER: f32 = 0.82;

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
    let scaled = |option: &str, first: f32, step: f32| vec![option.to_string(), format!("{:.0}", (first + q * step).min(63.0))];
    match encoder {
        "libvpx-vp9" => [scaled("-crf", 12.0, 0.4), strings(&["-b", "0"])].concat(),
        "libaom-av1" => [scaled("-crf", 14.0, 0.45), strings(&["-b", "0"])].concat(),
        "wmv2" => scaled("-q", 2.0, 0.25),
        "mpeg2video" => [vec!["-q".into(), format!("{:.2}", (2.0 + q * 0.25).round() * FINER)], strings(&["-maxrate", "80M", "-bufsize", "16M"])].concat(),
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
            let mut v = vec!["mpeg2video", "-mbd", "rd", "-trellis", "2", "-pix_fmt", "yuv420p"];
            if !standard.iter().any(|s| line.contains(&format!(" {s} fps"))) {
                v.extend(["-r", "30"]);
            }
            v
        }
        // Without the number, every twelfth picture is a whole one.
        "ogv" => vec!["libtheora", "-g", "250", "-pix_fmt", "yuv420p"],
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
        // MP2 only has these.
        let mp2 = [48, 64, 96, 112, 128, 160, 192, 224, 256, 320, 384];
        let kbps = if v[0] == "mp2" { *mp2.iter().min_by_key(|r| kbps.abs_diff(**r)).unwrap_or(&kbps) } else { kbps };
        v.splice(at..at + 2, ["-b".to_string(), format!("{kbps}k")]);
    }
    v
}

/// The encoder for a sound of this many channels and samples per second. Vorbis stops at a bit rate that does not fit them.
fn fitting_encoder(container: &str, codec: &str, kbps: u32, rate: u32, channels: u32) -> Vec<String> {
    let mut v = audio_encoder(container, codec, kbps);
    // So few bits sound better without the highest tones, and Vorbis and MP3 allow them only then.
    let low = (1..=32).contains(&kbps) && rate > 22_050 && matches!(v[0].as_str(), "libmp3lame" | "aac" | "libvorbis" | "wmav2");
    let rate = if low { 22_050 } else { rate };
    if low {
        v.extend(strings(&["-ar", "22050"]));
    }
    if (1..=32).contains(&kbps) && v[0] == "libopus" {
        v.extend(strings(&["-vbr", "constrained"]));
    }
    // One channel gets all the bits when they are too few for two.
    let channels = if (1..=24).contains(&kbps) && channels > 1 {
        v.extend(strings(&["-ac", "1"]));
        1
    } else {
        channels
    };
    if kbps > 0 && v[0] == "libvorbis"
        && let Some(at) = v.iter().position(|o| o == "-b")
    {
        if rate > 50_000 {
            // Here Vorbis has no bit rates, only a quality.
            let quality = match kbps {
                224.. => "8",
                160.. => "6",
                112.. => "4",
                80.. => "2",
                _ => "0",
            };
            v.splice(at..at + 2, strings(&["-q", quality]));
        } else {
            // The bit rates of one channel.
            let (low, high) = match rate {
                0 | 40_000.. => (24, 240),
                26_000.. => (32, 160),
                19_000.. => (16, 80),
                15_000.. => (16, 96),
                9_000.. => (14, 48),
                _ => (8, 40),
            };
            v[at + 1] = format!("{}k", kbps.clamp(low * channels, high * channels));
        }
    }
    v
}

/// The channel layout of an audio stream, such as "stereo".
fn channels(line: &str) -> &str {
    line.split(", ").find(|p| matches!(*p, "mono" | "stereo") || p.contains("channels") || p.contains('.')).unwrap_or("")
}

/// The encoder for one sound of a file.
fn sound_encoder(container: &str, s: &Stream, kbps: u32) -> Vec<String> {
    let count = match channels(&s.line) {
        "mono" => 1,
        c if c.starts_with("5.") => 6,
        c if c.starts_with("7.") => 8,
        _ => 2,
    };
    fitting_encoder(container, &s.codec, kbps, sample_rate(&s.line), count)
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
    /// The user chose that bit rate, so the sound changes even if the picture does not.
    sound: bool,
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
        let chosen = if job.shrinks() { job.options.kbps } else { 0 };
        // Sound with fewer bits already would only lose quality.
        let sound = chosen > 0 && sounds().any(|s| is_lossless_audio(&s.codec) || bit_rate(&s.line).is_none_or(|r| r > chosen));
        let kbps = match job.quality() {
            _ if chosen > 0 => if sound { chosen } else { 0 },
            _ if !job.shrinks() || !sounds().any(large) => 0,
            _ if sounds().any(|s| s.line.contains("5.1") || s.line.contains("7.1")) => 384,
            50.. => 160,
            25.. => 96,
            _ => 64,
        };
        let pick = if job.shrinks() { job.settings.num(crate::settings::Num::VideoCodec) as u32 } else { 0 };
        Wish { rate, filter, kbps, sound, shrinks: job.shrinks(), pick, inside: job.options.range.is_some_and(|r| r.0 > 0.0) }
    }

    /// True if the streams can stay as they are.
    fn plain(&self) -> bool {
        self.rate == Rate::Quality(100) && self.filter.is_empty() && !self.inside
    }

    /// The kinds of streams that the first try copies.
    fn copied(&self) -> &'static [Kind] {
        match (self.plain(), self.kbps) {
            (true, _) if self.sound => &[Kind::Video],
            (true, _) => &[Kind::Video, Kind::Audio],
            (_, 0) => &[Kind::Audio],
            _ => &[],
        }
    }

    /// Divides the size limit between picture and sound. `factor` makes room after a file that was too large.
    fn fit(&mut self, job: &Job, seconds: f64, size: (u32, u32), fps: f64, sounds: usize, factor: f64) {
        let total = job.options.limit_bytes() as f64 * 8.0 * 0.96 * factor / seconds.max(0.1);
        let most = if self.sound { self.kbps.max(24) as f64 } else { 192.0 };
        self.kbps = if sounds == 0 { 0 } else { (total * 0.15 / sounds as f64 / 1000.0).clamp(24.0, most) as u32 };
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
        (["audio"], _) if wish.sound => format!("Re-encoded audio at {} kbps", wish.kbps),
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
    Rate::Quality(if job.shrinks() && !old { smaller(quality) } else { quality as i32 })
}

fn video(job: &Job, p: &Probe) -> Res<Option<String>> {
    let Some(v) = p.video() else { return Err("The file has no video".into()) };
    let seconds = p.part(job).1;
    let mut wish = Wish::new(job, p);
    let limit = job.options.limit_bytes();
    let write = |wish: &Wish| -> Res<String> {
        let first = wish.copied();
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
    if let Some((quality, _)) = sizes::quality_for_limit(job, std::time::Duration::MAX)? {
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
                let e = sound_encoder(to, s, wish.kbps);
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

/// True if this kind of sound file can hold a sound from this encoder as it is.
fn holds(to: &str, from: &str) -> bool {
    match to {
        "m4a" => from == "aac" || from == "alac",
        "ogg" => from == "vorbis",
        "wma" => matches!(from, "wmav2" | "wmapro" | "wmalossless"),
        "aac" | "mp3" | "flac" | "opus" => from == to,
        _ => false,
    }
}

/// The encoder of a sound file with its options, or `copy`.
/// The codec of a sound. `factor` makes room after a file that was too large.
fn audio_plan(job: &Job, p: &Probe, s: &Stream, factor: f64) -> Res<Vec<String>> {
    let to = job.to.id;
    let from = s.codec.as_str();
    let o = job.options;
    let seconds = p.part(job).1;
    let mut kbps = o.kbps;
    let float_pcm = matches!(from, "pcm_f32le" | "pcm_f64le" | "pcm_f32be" | "pcm_f64be");
    let copy = holds(to, from) && kbps == 0;
    // A copied stream is never larger than the file it comes from.
    let size = std::fs::metadata(job.src).map_or(0, |m| m.len()) as f64 * seconds / p.seconds.max(0.1);
    let copy = copy && (o.limit_bytes() == 0 || size <= o.limit_bytes() as f64 * factor);
    if o.limit_bytes() > 0 && !copy {
        let most = (o.limit_bytes() as f64 * 8.0 * 0.96 * factor / seconds / 1000.0) as u32;
        let steps = [320, 256, 224, 192, 160, 128, 112, 96, 80, 64, 48, 40, 32, 24, 16];
        // WMA has nothing below 24.
        let fits = *steps.iter().find(|s| **s <= most && (to != "wma" || **s >= 24)).ok_or_else(|| too_long(job))?;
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
    let mut codec = if codec.is_empty() { sound_encoder(to, s, kbps) } else { strings(&codec) };
    if to == "wma" && !copy && sample_rate(&s.line) > 48000 && !codec.iter().any(|o| o == "-ar") {
        codec.extend(strings(&["-ar", "48000"]));
    }
    Ok(codec)
}

fn audio(job: &Job, p: &Probe) -> Res<Option<String>> {
    if job.options.limit_bytes() == 0 {
        return audio_at(job, p, 1.0);
    }
    // An encoder can use more bits than it was asked to.
    let mut note = None;
    fit(job, &mut |factor| {
        note = audio_at(job, p, factor)?;
        Ok(String::new())
    })?;
    Ok(note)
}

fn audio_at(job: &Job, p: &Probe, factor: f64) -> Res<Option<String>> {
    let to = job.to.id;
    let s = p.streams.iter().find(|s| s.kind == Kind::Audio).ok_or("The file has no audio")?;
    let tracks = p.streams.iter().filter(|s| s.kind == Kind::Audio).count();
    let (from, o, seconds) = (s.codec.as_str(), job.options, p.part(job).1);
    let float_pcm = matches!(from, "pcm_f32le" | "pcm_f64le" | "pcm_f32be" | "pcm_f64be");
    let codec = audio_plan(job, p, s, factor)?;
    let copy = codec[0] == "copy";
    let mut a = part_input(job, p);
    a.extend(["-map".into(), format!("0:{}", s.index)]);
    push_codec(&mut a, 0, &codec);
    let cover = p.streams.iter().find(|s| s.kind == Kind::Cover && matches!(s.codec.as_str(), "mjpeg" | "png"));
    if let Some(c) = cover.filter(|_| o.range.is_none() && matches!(to, "mp3" | "flac" | "m4a") && !job.settings.on(Flag::Strip)) {
        a.extend(["-map".into(), format!("0:{}", c.index)]);
        push_codec(&mut a, 1, &strings(&["copy", "-disposition", "attached_pic"]));
    }
    match to {
        // Files over 4 GB need the RF64 header.
        "wav" => a.extend(strings(&["-rf64", "auto"])),
        "mp3" => a.extend(strings(&["-id3v2_version", "3"])),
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
        _ if job.shrinks() && job.to.id == "avif" => smaller_avif(job.quality()),
        _ => job.quality(),
    };
    let write = |side: u32| {
        let scale = if side < full { format!("{},", longest(side)) } else { String::new() };
        let mut a = input(job.src);
        if side < full && matches!(job.to.id, "png" | "webp") {
            a.extend(["-vf".into(), longest(side)]);
        }
        a.extend(match job.to.id {
            // The frames get their real compression below.
            "png" => strings(&["-f", "apng", "-plays", "0", "-pred", "none", "-compression_level", "1"]),
            "webp" if quality < 100 => {
                let q = quality.to_string();
                strings(&["-c:v", "libwebp_anim", "-quality", &q, "-compression_level", "5", "-loop", "0", "-pix_fmt", "yuva420p"])
            }
            "webp" => strings(&["-c:v", "libwebp_anim", "-lossless", "1", "-compression_level", "3", "-loop", "0", "-pix_fmt", "bgra"]),
            "gif" if job.shrinks() => {
                let colors = color_count(quality);
                let palette = format!("split[a][b];[a]palettegen=max_colors={colors}:stats_mode=full[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle");
                strings(&["-filter_complex", &format!("{scale}{palette}"), "-loop", "0"])
            }
            "gif" => {
                let palette = "split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1:dither=none";
                strings(&["-filter_complex", &format!("{scale}{palette}"), "-loop", "0"])
            }
            _ => {
                let split = avif_split(quality).replace("[0:v]", &format!("[0:v]{scale}"));
                [strings(&["-filter_complex", &split, "-map", "[c]", "-map", "[a]"]), avif_options(quality, "6", None)].concat()
            }
        });
        a.extend(strings(&["-fps_mode", "passthrough"]));
        run(job, p.seconds, &a, &job.out())?;
        if job.to.id == "png" {
            let small = std::fs::read(job.out()).ok().and_then(|png| super::pool(job.settings).install(|| super::pack::animated_png(&png)));
            small.map_or(Ok(()), |s| std::fs::write(job.out(), s)).map_err(super::err("Cannot write the image"))?;
        }
        Ok(())
    };
    let (w, h) = job.options.fit(w, h, false);
    shrink_to_fit(job, w.max(h).min(full), &write)?;
    Ok(Some("Animation kept".into()))
}

/// The quality for a file that has to get smaller. The encoders keep more detail than the number says.
fn smaller(quality: u32) -> i32 {
    (quality * 27 / 25) as i32 - 28
}

/// The same for AVIF, whose encoder has no step below 0.
pub fn smaller_avif(quality: u32) -> u32 {
    smaller(quality).max(quality as i32 / 10) as u32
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
/// `tiles` are the parts that are made at the same time. They cost a few bytes.
fn avif_options(quality: u32, speed: &str, tiles: Option<&str>) -> Vec<String> {
    let mut v = strings(&["-c:v", "libaom-av1", "-cpu-used", speed, "-row-mt", "1"]);
    v.extend(tiles.into_iter().flat_map(|t| strings(&["-tiles", t])));
    if quality >= 100 {
        v.extend(strings(&["-aom-params", "lossless=1"]));
    } else {
        v.extend(["-crf".into(), ((100 - quality) * 60 / 100 + 4).to_string(), "-b:v".into(), "0".into()]);
    }
    v
}

/// Makes a lossless WebP with FFmpeg, and puts it in place of the one at `out` if it is smaller.
pub fn smaller_webp(job: &Job, mut a: Vec<String>, out: &Path) -> Res<()> {
    let other = job.temp(&format!("other-{}", out.file_name().unwrap_or_default().to_string_lossy()));
    a.extend(strings(&["-c:v", "libwebp", "-lossless", "1", "-compression_level", "4", "-pix_fmt", "bgra", "-frames:v", "1"]));
    let made = run(job, 0.0, &a, &other);
    job.check()?;
    let size = |p: &Path| std::fs::metadata(p).map_or(u64::MAX, |m| m.len());
    if made.is_ok() && size(&other) < size(out) {
        std::fs::copy(&other, out).map_err(super::err("Cannot write the image"))?;
    }
    let _ = std::fs::remove_file(&other);
    Ok(())
}

/// Encodes one picture as WebP with a quality below 100.
pub fn still_webp(job: &Job, mut a: Vec<String>, has_alpha: bool, quality: u32, out: &Path) -> Res<()> {
    let (q, pixels) = (quality.to_string(), if has_alpha { "yuva420p" } else { "yuv420p" });
    a.extend(strings(&["-c:v", "libwebp", "-quality", &q, "-compression_level", "5", "-pix_fmt", pixels, "-frames:v", "1"]));
    run(job, 0.0, &a, out)
}

/// Encodes one picture as AVIF. `more` is for large pictures and drawings. They get more work, in more parts at the same time.
pub fn still_avif(job: &Job, mut a: Vec<String>, has_alpha: bool, quality: u32, count: usize, out: &Path) -> Res<()> {
    if has_alpha {
        a.extend(strings(&["-filter_complex", &avif_split(quality), "-map", "[c]", "-map", "[a]"]));
    } else {
        a.extend(strings(&["-vf", &format!("format={}", avif_colors(quality))]));
    }
    let with = |speed: &str, tiles: Option<&str>| {
        let mut a = [&a[..], &avif_options(quality, speed, tiles), &strings(&["-still-picture", "1", "-frames:v", "1"])].concat();
        if has_alpha {
            a.extend(strings(&["-frames:v:1", "1"]));
        }
        a
    };
    // Without loss, the slower search saves a third in photos. In some small pictures and drawings it loses.
    let better = match quality {
        100.. => with("4", Some(if count > 1_000_000 { "4x4" } else { "2x2" })),
        _ => with("5", Some("2x2")),
    };
    smaller_of(job, 0.0, [&better, &with("6", None)], out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_and_volume() {
        let clip = |speed, loud| Clip { speed, loud, ..Clip::of(1.0) };
        let product = |f: String| f.split(',').filter_map(|p| p.strip_prefix("atempo=")?.parse::<f64>().ok()).product::<f64>();
        for speed in [0.1, 0.5, 0.75, 1.0, 1.8, 2.0, 5.0, 10.0, 30.0] {
            assert!((product(tempo(speed)) - speed).abs() < 1e-4, "{speed}");
        }
        assert_eq!(tempo(1.0) + &clip(1.0, 1.0).volume(), "");
        let gain = |volume| Touch { volume, ..Default::default() }.gain();
        assert_eq!((gain(super::super::merge::SILENT), gain(0), gain(200)), (0.0, 1.0, 10.0));
        assert_eq!(clip(1.0, gain(200)).volume(), "volume=10.000000,alimiter=limit=0.97:level=0:latency=1,");
    }

    #[test]
    fn shares_of_joined_clips() {
        let clips = [Clip::of(4.0), Clip::of(4.0)];
        let (over, none) = ([2.0], [0.0]);
        let (starts, end) = timeline(&clips, &over);
        assert_eq!(end, 6.0);
        let cross = Shares { starts: &starts, clips: &clips, over: &over };
        assert_eq!(cross.at(1.0), [(0, 1.0, 1.0)]);
        assert_eq!(cross.at(2.5), [(0, 2.5, 0.75), (1, 0.5, 0.25)]);
        assert_eq!(cross.at(5.5), [(1, 3.5, 1.0)]);
        let (starts, _) = timeline(&clips, &none);
        let cut = Shares { starts: &starts, clips: &clips, over: &none };
        assert_eq!((cut.at(3.5), cut.at(4.25)), (vec![(0, 3.5, 1.0)], vec![(1, 0.25, 1.0)]));
    }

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
        let wish = Wish { rate: Rate::Quality(100), filter: vec![], kbps: 0, sound: false, shrinks: false, pick: 0, inside: false };
        let p = parse_probe("Stream #0:0: Video: h264 (High), yuv420p, 2x2, 25 fps\nStream #0:1: Audio: pcm_s16le, 8000 Hz, s16\n");
        let (args, encoded, _) = stream_plan("mp4", &p, &[Kind::Video, Kind::Audio], &wish, false);
        let line = args.join(" ");
        assert_eq!((p.video().unwrap().size(), p.video().unwrap().fps()), (Some((2, 2)), Some(25.0)));
        assert!(line.contains("-c:0 copy") && line.contains("-c:1 alac"), "{line}");
        assert!(encoded.is_empty());
    }
}

/// A path in a list for the concat reader of FFmpeg.
fn concat_line(path: &Path) -> String {
    format!("file '{}'\n", path.to_string_lossy().replace('\\', "/").replace('\'', "'\\''"))
}

/// The options that read several files one after the other, as one input.
fn concat_input(job: &Job, items: &[Item]) -> Res<Vec<String>> {
    let list = job.temp("list.txt");
    std::fs::write(&list, items.iter().map(|i| concat_line(&i.path)).collect::<String>()).map_err(super::err("Cannot write the list"))?;
    Ok(strings(&["-f", "concat", "-safe", "0", "-protocol_whitelist", "file,pipe,crypto,data", "-i"])
        .into_iter()
        .chain([list.to_string_lossy().into_owned()])
        .collect())
}

/// The part of a stream line that must match for copied streams to join, such as "yuv420p".
fn pixel_format(line: &str) -> &str {
    line.split(", ").nth(1).unwrap_or("").split([' ', '(']).next().unwrap_or("")
}

/// Reads a part such as "0:05-1:20", "5-" or "-90". Returns the start and the end in seconds.
pub fn time_part(text: &str, seconds: f64) -> Res<(f64, f64)> {
    let text = text.trim();
    if text.is_empty() {
        return Ok((0.0, seconds));
    }
    let bad = || format!("\"{text}\" is not a part. Write a start and an end, such as 0:05-1:20");
    let (a, b) = text.split_once('-').ok_or_else(bad)?;
    let time = |t: &str, open: f64| match t.trim() {
        "" => Ok(open),
        t => t.replace(',', ".").split(':').try_fold(0.0, |sum, p| p.parse::<f64>().map(|v| sum * 60.0 + v)).map_err(|_| bad()),
    };
    let (start, end) = (time(a, 0.0)?, time(b, seconds)?);
    let end = if seconds > 0.0 { end.min(seconds) } else { end };
    if start < 0.0 || start + 0.1 > end {
        return Err(format!("The part {text} is empty"));
    }
    Ok((start, end))
}

/// The part of a file that goes into the merge. For one that plays backwards, the file starts at its end.
#[derive(Clone)]
struct Clip {
    start: f64,
    len: f64,
    /// Only a part of the file, so the streams cannot be copied.
    cut: bool,
    /// The change of the volume in decibels.
    gain: f64,
    /// 2 plays twice as fast. `len` is the length after that, and `start` is a second of the file.
    speed: f64,
    /// The volume that the user chose, where 1 keeps it.
    loud: f64,
    /// The seconds that the sound of this clip fades in and out.
    rise: f64,
    fall: f64,
    /// The seconds before and after the clip that its transitions add. `len` counts them.
    head: f64,
    tail: f64,
    /// The part of `head` that the user cut away or that the file does not have. The first picture stands still there.
    wait: f64,
    /// The same for `tail` and the last picture.
    rest: f64,
    /// The last second of the file that has a picture.
    last: f64,
}

impl Clip {
    /// The seconds in which the effect of the picture shows.
    fn looks(&self, item: &Item) -> (f64, f64) {
        item.touch.look.range(self.head, self.len - self.head - self.tail)
    }

    /// A whole file of this length, without a change.
    fn of(len: f64) -> Clip {
        Clip { start: 0.0, len, cut: false, gain: 0.0, speed: 1.0, loud: 1.0, rise: 0.0, fall: 0.0, head: 0.0, tail: 0.0, wait: 0.0, rest: 0.0, last: f64::INFINITY }
    }

    /// The fades of the sound that the user gave this clip.
    fn swell(&self) -> Vec<String> {
        let mut all = vec![];
        let own = self.len - self.head - self.tail;
        let (rise, fall) = (self.rise.min(own), self.fall.min(own));
        if rise > 0.0 {
            all.push(format!("afade=t=in:st={:.3}:d={rise:.3}", self.head));
        }
        if fall > 0.0 {
            all.push(format!("afade=t=out:st={:.3}:d={fall:.3}", self.len - self.tail - fall));
        }
        // A sound that starts or stops inside a transition must not click.
        const SOFT: f64 = 0.05;
        if self.wait > 0.0 {
            all.push(format!("afade=t=in:st={:.3}:d={SOFT}", self.wait));
        }
        if self.rest > 0.0 {
            all.push(format!("afade=t=out:st={:.3}:d={SOFT}", (self.len - self.rest - SOFT).max(0.0)));
        }
        all
    }

    /// The seconds of the file that play.
    fn reads(&self) -> f64 {
        (self.len - self.wait - self.rest) * self.speed
    }

    fn input(&self, path: &Path) -> Vec<String> {
        let mut a = vec![];
        if self.cut {
            a.extend(["-ss".into(), format!("{:.3}", self.start), "-t".into(), format!("{:.3}", self.reads())]);
        }
        a.extend(input(path));
        a
    }

    /// The filter that brings the sound to the common volume. The limiter stops peaks from clipping.
    fn volume(&self) -> String {
        let mut f = String::new();
        if self.gain != 0.0 {
            f += &format!("volume={:.2}dB,alimiter=limit=0.89:level=0:latency=1,", self.gain);
        }
        if self.loud != 1.0 {
            f += &format!("volume={:.6},", self.loud);
        }
        if self.loud > 1.0 {
            f += "alimiter=limit=0.97:level=0:latency=1,";
        }
        f
    }

    /// The filters that change the speed of the picture and of the sound. The pitch stays.
    fn pace(&self) -> String {
        if self.speed == 1.0 { String::new() } else { format!("setpts=PTS/{},", self.speed) }
    }

    /// The same for the picture after `skim`, which already makes it faster.
    fn slow(&self) -> String {
        if self.speed < 1.0 { self.pace() } else { String::new() }
    }

    /// The pictures of a fast clip that the new video leaves out. Without them the other filters have less to do.
    fn skim(&self, fps: &impl std::fmt::Display) -> String {
        if self.speed > 1.0 { format!("{}fps={fps}:start_time=0,", self.pace()) } else { String::new() }
    }
}

/// The filters that change the speed of a sound and keep its pitch.
fn tempo(speed: f64) -> String {
    // One filter goes down to half the speed, and above double speed it would skip parts of the sound.
    let (mut f, mut left) = (String::new(), speed);
    while !(0.5..=2.0).contains(&left) {
        let step = if left < 1.0 { 0.5 } else { 2.0 };
        f += &format!("atempo={step},");
        left /= step;
    }
    if (left - 1.0).abs() > 1e-9 { f + &format!("atempo={left:.6},") } else { f }
}

fn clips(items: &[Item], probes: &[Probe]) -> Res<Vec<Clip>> {
    let clip = |(i, p): (&Item, &Probe)| {
        let (start, end) = time_part(&i.part, p.seconds).map_err(|e| format!("{}: {e}", i.name()))?;
        let speed = i.touch.speed.clamp(SPEEDS.0, SPEEDS.1) as f64 / 100.0;
        let (rise, fall) = (i.touch.rise.max(0) as f64 / 10.0, i.touch.fall.max(0) as f64 / 10.0);
        let (start, end) = if i.touch.back && p.video().is_some() { ((p.seconds - end).max(0.0), p.seconds - start) } else { (start, end) };
        Ok(Clip { start, cut: start > 0.0 || end < p.seconds - 0.05, speed, loud: i.touch.gain(), rise, fall, last: (p.seconds - 0.05).max(0.0), ..Clip::of((end - start) / speed) })
    };
    items.iter().zip(probes).map(clip).collect()
}

/// The loudness that level files get, as music services use it for speech and music alike.
const LOUDNESS: f64 = -16.0;

/// Listens to the clip once: its real length, its loudness, and the silence at both ends.
fn listen(job: &Job, path: &Path, clip: &mut Clip, level: bool, trim: bool) -> Res<()> {
    let ffmpeg = process::ffmpeg().ok_or("FFmpeg is missing")?;
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-v", "info", "-nostats", "-progress", "pipe:1"]);
    cmd.args(clip.input(path));
    cmd.args(["-map", "0:a:0", "-af", "silencedetect=noise=-50dB:duration=0.2,ebur128=framelog=quiet", "-f", "null", "-"]);
    let mut length = 0.0;
    let text = process::run(job, &mut cmd, |line| {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()) {
            length = us / 1e6;
        }
    })?;
    if length > 0.0 {
        clip.len = length / clip.speed;
    }
    let value = |line: &str, key: &str| line.split_once(key)?.1.split_whitespace().next()?.parse::<f64>().ok();
    if level && let Some(loud) = text.lines().rev().find_map(|l| value(l.trim(), "I:")).filter(|l| *l > -60.0) {
        clip.gain = (LOUDNESS - loud).clamp(-30.0, 30.0);
    }
    if trim {
        let starts: Vec<f64> = text.lines().filter_map(|l| value(l, "silence_start: ")).collect();
        let ends: Vec<f64> = text.lines().filter_map(|l| value(l, "silence_end: ")).collect();
        let from = starts.first().filter(|s| **s < 0.05).and_then(|_| ends.first().copied()).unwrap_or(0.0);
        // Silence up to the end has no end, or it ends with the file.
        let open = starts.last().copied().filter(|_| ends.len() < starts.len() || ends.last().is_some_and(|e| *e > clip.len - 0.05));
        let to = open.unwrap_or(clip.len);
        // A file of nothing but silence stays as it is.
        if to - from > 0.1 && (from > 0.0 || to < clip.len) {
            clip.start += from;
            clip.len = to - from;
            clip.cut = true;
        }
    }
    Ok(())
}

/// A file, its time, its part, and what to look for.
type Heard = (PathBuf, Option<SystemTime>, String, bool, bool);

/// The same for the preview, which hears each part once. It keeps the start, the length and the volume.
fn heard(item: &Item, clip: &mut Clip, level: bool, trim: bool, s: &Settings, cancel: &AtomicBool) -> Res<()> {
    static KNOWN: Mutex<Vec<(Heard, (f64, f64, f64))>> = Mutex::new(vec![]);
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let time = item.path.metadata().and_then(|m| m.modified()).ok();
    let key = (item.path.clone(), time, item.part.clone(), level, trim);
    let found = known().iter().find(|k| k.0 == key).map(|k| k.1);
    if let Some(found) = found {
        (clip.start, clip.len, clip.gain) = found;
        return Ok(());
    }
    let from = crate::formats::detect(&item.path).ok_or("Unknown file type")?;
    let options = super::Options::default();
    let job = Job { src: &item.path, from, to: from, stem: String::new(), work: PathBuf::new(), settings: s, options: &options, cancel, progress: &|_| {} };
    listen(&job, &item.path, clip, level, trim)?;
    let mut all = known();
    if all.len() >= 500 {
        all.remove(0);
    }
    all.push((key, (clip.start, clip.len, clip.gain)));
    Ok(())
}

/// Adds the chapters as one more input, or takes the chapters of the first file away.
fn chapters(job: &Job, flag: Flag, a: &mut Vec<String>, input: usize, items: &[Item], starts: &[f64], end: f64) -> Res<Vec<String>> {
    if !job.settings.on(flag) {
        return Ok(strings(&["-map_chapters", "-1"]));
    }
    let mut text = String::from(";FFMETADATA1\n");
    // The parts of a file that the user split make one chapter.
    let same = |i: usize| i > 0 && items[i].path == items[i - 1].path;
    for (i, item) in items.iter().enumerate().filter(|c| !same(c.0)) {
        let title: String = item.name().chars().flat_map(|c| if "=;#\\".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
        let next = (i + 1..items.len()).find(|n| !same(*n)).map_or(end, |n| starts[n]);
        text += &format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={:.0}\nEND={:.0}\ntitle={title}\n", starts[i] * 1000.0, next * 1000.0);
    }
    let file = job.temp("chapters.txt");
    std::fs::write(&file, text).map_err(super::err("Cannot write the chapters"))?;
    a.extend(strings(&["-f", "ffmetadata", "-i"]));
    a.push(file.to_string_lossy().into_owned());
    Ok(vec!["-map_chapters".into(), input.to_string()])
}

/// The sound encoder of a merge. The filter graph sets the channels, and FFmpeg allows no second filter behind it.
fn merged_sound(to: &str, kbps: u32, rate: u32, channels: u32) -> Vec<String> {
    let mut v = fitting_encoder(to, "", kbps, rate, channels);
    if let Some(at) = v.iter().position(|o| o == "-filter") {
        v.drain(at..at + 2);
    }
    v
}

/// The new file gets its own title, not the one of the first file.
fn title(job: &Job, a: &mut Vec<String>) {
    if !job.settings.on(Flag::Strip) {
        a.extend(["-metadata".into(), format!("title={}", job.stem), "-metadata".into(), "track=".into()]);
    }
}

/// Where each clip starts in the new file, and the length of the file. Clips overlap by the values of `over`.
fn timeline(clips: &[Clip], over: &[f64]) -> (Vec<f64>, f64) {
    let mut starts = vec![];
    let mut at = 0.0;
    for (i, c) in clips.iter().enumerate() {
        starts.push(at);
        at += c.len - over.get(i).copied().unwrap_or(0.0);
    }
    (starts, at)
}

/// The seconds of the transition between two clips of these lengths. One half is before the cut and one after it,
/// so each clip gives at most half of itself.
pub fn join_length(join: Option<Join>, before: f64, after: f64) -> f64 {
    join.map_or(0.0, |j| (j.tenths.clamp(1, LONGEST_JOIN) as f64 / 10.0).min(before).min(after))
}

/// Makes the clips longer, so that they overlap during their transitions and every cut stays at its time.
/// The added time shows a still picture without sound, or what the file has there if that is in the video too.
/// Returns the overlaps.
fn widen(clips: &mut [Clip], items: &[Item]) -> Vec<f64> {
    let over: Vec<f64> = clips.windows(2).zip(items).map(|(w, item)| join_length(item.join, w[0].len, w[1].len)).collect();
    // What the user cut away stays away. Only the parts of a split go on, because both sides are in the video.
    let goes_on = |((w, i), over): ((&[Clip], &[Item]), &f64)| {
        let meets = (w[0].start + w[0].len * w[0].speed - w[1].start).abs() < 2e-3;
        // At very different speeds, one part can need more of the file than the other part has.
        let enough = |a: &Clip, b: &Clip| over / 2.0 * a.speed <= b.len * b.speed;
        i[0].path == i[1].path && i[0].touch.back == i[1].touch.back && meets && enough(&w[0], &w[1]) && enough(&w[1], &w[0])
    };
    let flows: Vec<bool> = clips.windows(2).zip(items.windows(2)).zip(&over).map(goes_on).collect();
    for (i, clip) in clips.iter_mut().enumerate() {
        clip.head = if i > 0 { over[i - 1] / 2.0 } else { 0.0 };
        clip.tail = over.get(i).map_or(0.0, |o| o / 2.0);
        clip.rest = if flows.get(i) == Some(&true) { 0.0 } else { clip.tail };
        let lead = if i > 0 && flows[i - 1] { clip.head.min(clip.start / clip.speed) } else { 0.0 };
        clip.wait = clip.head - lead;
        clip.start -= lead * clip.speed;
        clip.len += clip.head + clip.tail;
    }
    over
}

/// The time of each cut, which is in the middle of its transition.
fn cuts(starts: &[f64], clips: &[Clip]) -> Vec<f64> {
    starts.iter().zip(clips).map(|(s, c)| s + c.head).collect()
}

/// The sizes of `Num::MergeFrame` in the order of the slider: the value, the name, and the shorter side, if it is fixed.
pub const FRAMES: [(i32, &str, u32); 12] = [
    (0, "First", 0),
    (1, "Largest", 0),
    (5, "Smallest", 0),
    (6, "144p", 144),
    (7, "240p", 240),
    (8, "360p", 360),
    (9, "480p", 480),
    (10, "540p", 540),
    (2, "720p", 720),
    (3, "1080p", 1080),
    (11, "2K", 1440),
    (4, "4K", 2160),
];

/// The frame rates of `Num::MergeFps` in the order of the slider: the value, the name, and the rate, if it is fixed.
pub const RATES: [(i32, &str, u32); 11] = [
    (0, "First", 0),
    (4, "Highest", 0),
    (10, "Lowest", 0),
    (5, "10", 10),
    (6, "12", 12),
    (7, "15", 15),
    (8, "20", 20),
    (1, "24", 24),
    (9, "25", 25),
    (2, "30", 30),
    (3, "60", 60),
];

/// The shapes of `Num::MergeShape` from wide to tall: the value, the name, and the width and height.
pub const SHAPES: [(i32, &str, (u32, u32)); 11] = [
    (5, "21:9", (21, 9)),
    (6, "2:1", (2, 1)),
    (1, "16:9", (16, 9)),
    (7, "3:2", (3, 2)),
    (8, "4:3", (4, 3)),
    (9, "5:4", (5, 4)),
    (3, "1:1", (1, 1)),
    (4, "4:5", (4, 5)),
    (10, "3:4", (3, 4)),
    (11, "2:3", (2, 3)),
    (2, "9:16", (9, 16)),
];

/// The width divided by the height, or nothing for the shape of the first video.
pub fn shape_ratio(shape: i32) -> Option<f64> {
    SHAPES.iter().find(|s| s.0 == shape).map(|s| s.2.0 as f64 / s.2.1 as f64)
}

/// The width and height of a merged video. `sizes` are the upright sizes of the videos.
pub fn frame_size(sizes: &[(u32, u32)], frame: i32, shape: i32) -> (u32, u32) {
    let first = sizes[0];
    let area = |(w, h): &(u32, u32)| *w as u64 * *h as u64;
    let base = match frame {
        1 => sizes.iter().copied().max_by_key(area),
        5 => sizes.iter().copied().min_by_key(area),
        _ => None,
    }
    .unwrap_or(first);
    let ratio = shape_ratio(shape);
    let short = FRAMES.iter().find(|f| f.0 == frame).map(|f| f.2).filter(|p| *p > 0);
    let (w, h) = if ratio.is_none() && short.is_none() {
        base
    } else {
        let ratio = ratio.unwrap_or(base.0 as f64 / base.1.max(1) as f64);
        let short = short.unwrap_or(base.0.min(base.1)) as f64;
        if ratio >= 1.0 { ((short * ratio).round() as u32, short as u32) } else { (short as u32, (short / ratio).round() as u32) }
    };
    (w + w % 2, h + h % 2)
}

/// The frame rate of a merged video.
fn merged_fps(probes: &[&Probe], choice: i32) -> f64 {
    let own = |p: &&Probe| p.video().and_then(Stream::fps).unwrap_or(0.0);
    chosen_fps(probes.iter().map(own), choice)
}

/// The frame rate for a choice of `Num::MergeFps` and the rates of the videos. A rate that makes no sense counts as 30.
pub fn chosen_fps(own: impl Iterator<Item = f64>, choice: i32) -> f64 {
    let mut own = own.map(|f| if f > 0.0 && f <= 120.0 { f } else { 30.0 });
    match RATES.iter().find(|r| r.0 == choice).map_or(0, |r| r.2) {
        0 if choice == 4 => own.fold(1.0, f64::max),
        0 if choice == 10 => own.fold(120.0, f64::min),
        0 => own.next().unwrap_or(30.0),
        fixed => fixed as f64,
    }
}

/// What is next to a video of another shape than the frame.
#[derive(Clone, Copy)]
struct Fill {
    way: i32,
    /// The color of the bars.
    color: u32,
}

impl Fill {
    fn new(s: &Settings) -> Fill {
        Fill { way: s.num(Num::MergeFill), color: s.paint(Paint::Bars) }
    }
}

/// Where a picture with its own size and place goes in one direction of the frame:
/// the first part of it that shows, how much of it shows, and the start and the length in the frame.
/// `long` is the length of the whole picture. At -100 and 100 it touches an end of the frame.
fn placed(long: f64, frame: u32, at: i32) -> (f64, f64, u32, u32) {
    let room = frame as f64 - long;
    let start = room / 2.0 + room.abs() / 2.0 * at.clamp(-100, 100) as f64 / 100.0;
    let (a, b) = (start.max(0.0), (start + long).min(frame as f64));
    // Video pixels share their colors in pairs.
    let even = |v: f64| (v / 2.0).round() as u32 * 2;
    let first = even(a).min(frame.saturating_sub(2));
    ((a - start) / long, ((b - a) / long).min(1.0), first, even(b - a).clamp(2, frame - first))
}

/// The filters that put a video of any shape into the frame, from the label `[from]` to `[to]`.
fn fill_frame(from: &str, to: &str, size: (u32, u32), frame: (u32, u32), fill: Fill, touch: &Touch) -> String {
    let (w, h) = frame;
    let color = touch.bars.unwrap_or(fill.color);
    let ratio = size.0 as f64 / size.1.max(1) as f64;
    let alike = (ratio * h as f64 / w as f64 - 1.0).abs() < 0.01;
    if (touch.zoom, touch.x, touch.y) != (100, 0, 0) {
        let zoom = touch.zoom.clamp(10, 1000) as f64 / 100.0;
        let (wide, high) = if alike {
            (w as f64, h as f64)
        } else if (ratio > w as f64 / h as f64) == (fill.way == 2) {
            (h as f64 * ratio, h as f64)
        } else {
            (w as f64, w as f64 / ratio)
        };
        let ((x, pw, dx, dw), (y, ph, dy, dh)) = (placed(wide * zoom, w, touch.x), placed(high * zoom, h, touch.y));
        // Only the part that shows gets scaled, so a large zoom takes no more time.
        let part = format!("crop=iw*{pw:.6}:ih*{ph:.6}:iw*{x:.6}:ih*{y:.6},scale={dw}:{dh}:flags=lanczos,setsar=1");
        if fill.way != 1 || (dw, dh) == (w, h) {
            return format!("[{from}]{part},pad={w}:{h}:{dx}:{dy}:color=0x{color:06X},setsar=1[{to}];");
        }
        let small = |v: u32| (v / 16 * 2).max(2);
        let (sw, sh) = (small(w), small(h));
        return format!(
            "[{from}]split[{to}b][{to}f];\
             [{to}b]scale={sw}:{sh}:force_original_aspect_ratio=increase,crop={sw}:{sh},gblur=sigma=5,scale={w}:{h},setsar=1[{to}c];\
             [{to}f]{part}[{to}g];[{to}c][{to}g]overlay={dx}:{dy},setsar=1[{to}];"
        );
    }
    match fill.way {
        _ if alike => format!("[{from}]scale={w}:{h}:flags=lanczos,setsar=1[{to}];"),
        1 => {
            let small = |v: u32| (v / 16 * 2).max(2);
            let (sw, sh) = (small(w), small(h));
            format!(
                "[{from}]split[{to}b][{to}f];\
                 [{to}b]scale={sw}:{sh}:force_original_aspect_ratio=increase,crop={sw}:{sh},gblur=sigma=5,scale={w}:{h},setsar=1[{to}c];\
                 [{to}f]scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,setsar=1[{to}g];\
                 [{to}c][{to}g]overlay=(W-w)/2:(H-h)/2,setsar=1[{to}];"
            )
        }
        2 => format!("[{from}]scale={w}:{h}:force_original_aspect_ratio=increase:flags=lanczos,crop={w}:{h},setsar=1[{to}];"),
        _ => format!("[{from}]scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=0x{color:06X},setsar=1[{to}];"),
    }
}

/// The size of a video with the turn that the user gave it.
fn upright(item: &Item, p: &Probe) -> (u32, u32) {
    let (w, h) = p.size().unwrap_or((1280, 720));
    if item.turn % 2 == 0 { (w, h) } else { (h, w) }
}

/// The turn, the mirror and the colors of a clip.
fn look_filter(item: &Item) -> String {
    let mut f = ["", "transpose=1,", "hflip,vflip,", "transpose=2,"][item.turn.rem_euclid(4) as usize].to_string();
    let t = item.touch;
    if t.mirror {
        f += "hflip,";
    }
    if t.flip {
        f += "vflip,";
    }
    if (t.light, t.contrast, t.vivid) != (0, 0, 0) {
        let part = |v: i32| v.clamp(-100, 100) as f64 / 100.0;
        f += &format!("eq=brightness={:.3}:contrast={:.3}:saturation={:.3},", part(t.light) * 0.4, 1.0 + part(t.contrast) * 0.7, 1.0 + part(t.vivid));
    }
    f
}

/// One small frame of a video for the timeline.
pub fn still(path: &Path, second: f64, height: u32) -> Option<image::DynamicImage> {
    let mut cmd = process::command(process::ffmpeg()?);
    cmd.args(["-v", "error", "-ss", &format!("{second:.3}")]).args(input(path));
    cmd.args(["-map", "0:v:0", "-frames:v", "1", "-vf", &format!("scale=-2:{height}"), "-f", "image2pipe", "-c:v", "bmp", "-"]);
    super::image::bitmap(&process::output(&mut cmd)?.0).ok()
}

/// The color matrix that a player expects from this video.
fn matrix(line: &str, height: u32) -> &'static str {
    if line.contains("bt2020") {
        "bt2020"
    } else if line.contains("bt709") || height >= 720 && !line.contains("smpte170m") && !line.contains("bt470bg") {
        "bt709"
    } else {
        "bt601"
    }
}

/// Writes the drawings of a video as pictures, one for each time when something changes, and the list that plays them.
fn write_inks(job: &Job, inks: &[Ink], size: (u32, u32), fps: f64, end: f64) -> Res<PathBuf> {
    let step = 1.0 / fps.min(30.0);
    let mut times = vec![0.0, end];
    for i in inks {
        let (a, b) = (i.from, (i.from + i.long).min(end));
        times.extend([a, b]);
        let steps = (i.fade.min((b - a) / 2.0) / step).ceil() as i32;
        times.extend((1..=steps).flat_map(|n| [a + n as f64 * step, b - n as f64 * step]));
    }
    let mut times: Vec<i64> = times.into_iter().map(|t| (t.clamp(0.0, end) * 1000.0).round() as i64).collect();
    times.sort_unstable();
    times.dedup();
    let mut known: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut list = String::from("ffconcat version 1.0\n");
    let mut last = 0;
    for pair in times.windows(2) {
        job.check()?;
        let middle = (pair[0] + pair[1]) as f64 / 2000.0;
        let shares: Vec<f32> = inks.iter().map(|i| ink::share(i.fade, (i.from, i.from + i.long), middle)).collect();
        let key = shares.iter().map(|s| (s * 255.0).round() as u8).collect();
        let next = known.len();
        last = *known.entry(key).or_insert(next);
        if last == next {
            let shown: Vec<_> = inks.iter().zip(shares).filter(|i| i.1 > 0.0).collect();
            let pixels = ink::raster(&shown, ink::on_video(size), size).map_err(|e| format!("Cannot draw on the video: {e}"))?;
            let file = std::fs::File::create(job.temp(&format!("ink{last}.png"))).map_err(super::err("Cannot write the drawings"))?;
            let png = image::codecs::png::PngEncoder::new_with_quality(std::io::BufWriter::new(file), image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Up);
            image::ImageEncoder::write_image(png, &pixels, size.0, size.1, image::ExtendedColorType::Rgba8).map_err(super::err("Cannot write the drawings"))?;
        }
        // The usual clock of a picture has only 25 steps in a second.
        list += &format!("file 'ink{last}.png'\noption framerate 1000\nduration {:.3}\n", (pair[1] - pair[0]) as f64 / 1000.0);
    }
    list += &format!("file 'ink{last}.png'\noption framerate 1000\n");
    let path = job.temp("inks.txt");
    std::fs::write(&path, list).map_err(super::err("Cannot write the drawings"))?;
    Ok(path)
}

/// One frame of a merged video.
pub struct MergedFrame {
    pub picture: image::DynamicImage,
    pub place: f64,
    pub seconds: f64,
    pub starts: Vec<f64>,
}

/// Loudness values for each second of a sound.
const PEAKS: usize = 50;
/// Values over the whole length of a merged sound.
const COLUMNS: usize = 600;

/// What the preview of a merge knows about the files, so that it reads each one once.
#[derive(Default)]
pub struct Reel {
    probes: HashMap<PathBuf, Probe>,
}

/// How strong a clip is at a second of itself, from its place in the join.
struct Shares<'a> {
    starts: &'a [f64],
    clips: &'a [Clip],
    over: &'a [f64],
}

impl Shares<'_> {
    /// The clips at a second of the new file: the clip, its own second, and its share from 0 to 1.
    fn at(&self, t: f64) -> Vec<(usize, f64, f64)> {
        let mut all = vec![];
        for (i, clip) in self.clips.iter().enumerate() {
            let own = t - self.starts[i];
            if own < 0.0 || own >= clip.len {
                continue;
            }
            let mut share: f64 = 1.0;
            let before = if i > 0 { self.over[i - 1].max(0.0) } else { 0.0 };
            let after = self.over.get(i).copied().unwrap_or(0.0).max(0.0);
            if own < before {
                share = own / before;
            } else if clip.len - own < after {
                share = (clip.len - own) / after;
            }
            all.push((i, own, share));
        }
        all
    }
}

impl Reel {
    fn learn(&mut self, items: &[Item]) -> Res<()> {
        self.probes.retain(|p, _| items.iter().any(|i| i.path == *p));
        for i in items {
            if !self.probes.contains_key(&i.path) {
                self.probes.insert(i.path.clone(), probe_file(&i.path)?);
            }
        }
        Ok(())
    }

    fn clips(&self, items: &[Item]) -> Res<Vec<Clip>> {
        let one = |i: &Item| clips(std::slice::from_ref(i), std::slice::from_ref(&self.probes[&i.path])).map(|mut c| c.remove(0));
        items.iter().map(one).collect()
    }

    /// Draws the new video at one place, with the frame, the turns and the fades of `merge_video`.
    pub fn frame(&mut self, items: &[Item], s: &Settings, at: At, limit: u32) -> Res<MergedFrame> {
        self.learn(items)?;
        let mut clips = self.clips(items)?;
        let sizes: Vec<_> = items.iter().map(|i| upright(i, &self.probes[&i.path])).collect();
        let frame = frame_size(&sizes, s.num(Num::MergeFrame), s.num(Num::MergeShape));
        let over = widen(&mut clips, items);
        let (starts, seconds) = timeline(&clips, &over);
        let fade = s.seconds(Num::MergeFade).min(seconds / 2.0);
        let place = match at {
            // A little after the start, where the file shows without a fade.
            At::File(i) => {
                let i = i.min(clips.len() - 1);
                let lead = if i > 0 { over[i - 1] } else { fade };
                starts[i] + (lead + 1.0).min((clips[i].len / 2.0).max(lead))
            }
            At::Place(p) => p,
        };
        let place = place.clamp(0.0, (seconds - 0.1).max(0.0));
        let shares = Shares { starts: &starts, clips: &clips, over: &over }.at(place);
        // `earlier` is for the last frame, which can start a little before the end of the clip.
        let shown = |earlier: f64| {
            let one = |(i, own, _): &(usize, f64, f64)| {
                let (clip, p) = (&clips[*i], &self.probes[&items[*i].path]);
                let second = (clip.start + (own - clip.wait).max(0.0) * clip.speed).min(clip.last);
                // The last picture before the end of what plays.
                let second = second.min(clip.start + clip.reads() - 1.0 / own_rate(p) - 2e-3).max(clip.start);
                let second = if items[*i].touch.back { (p.seconds - second - 1.0 / own_rate(p) - earlier).max(0.0) } else { (second - earlier).max(clip.start) };
                let (a, b) = clip.looks(&items[*i]);
                let on = items[*i].touch.look.kind > 0 && (a..b).contains(&(own + 1e-3));
                (&items[*i], second, sizes[*i], *own, on)
            };
            // Inside a transition two clips show. The share of the second one says how far it is.
            let join = shares.last().filter(|_| shares.len() > 1).and_then(|l| Some((items[l.0 - 1].join?, l.2)));
            let from = shares.len().saturating_sub(if join.is_some() { 2 } else { 1 });
            merged_frame(&shares[from..].iter().map(one).collect::<Vec<_>>(), join, frame, Fill::new(s), limit)
        };
        let mut picture = shown(0.0).or_else(|| shown(0.5)).ok_or("Cannot read the video")?.to_rgb8();
        let dim = if fade > 0.0 { (place / fade).min((seconds - place) / fade).clamp(0.0, 1.0) } else { 1.0 };
        if dim < 1.0 {
            picture.iter_mut().for_each(|v| *v = (*v as f64 * dim).round() as u8);
        }
        Ok(MergedFrame { picture: picture.into(), place, seconds, starts: cuts(&starts, &clips) })
    }
}

/// One frame of a clip inside the frame of the merge, or of two clips and the part of their transition that is over.
/// Each clip has its second in the file, its size, its own second, and if its effect shows.
fn merged_frame(clips: &[(&Item, f64, (u32, u32), f64, bool)], join: Option<(Join, f64)>, frame: (u32, u32), fill: Fill, limit: u32) -> Option<image::DynamicImage> {
    let k = (limit as f64 / frame.0.max(frame.1) as f64).min(1.0);
    let small = |v: u32| ((v as f64 * k).round() as u32).max(2);
    let mut cmd = process::command(process::ffmpeg()?);
    cmd.args(["-v", "error"]);
    let mut graph = String::new();
    for (i, (item, second, size, own, on)) in clips.iter().enumerate() {
        cmd.args(["-ss", &format!("{second:.3}")]).args(input(&item.path));
        let filled = fill_frame(&format!("t{i}"), &format!("s{i}"), *size, frame, fill, &item.touch);
        graph += &format!("[{i}:v:0]{}null[t{i}];{filled}[s{i}]scale={}:{}:flags=lanczos[{}{i}];", look_filter(item), small(frame.0), small(frame.1), if *on { "w" } else { "o" });
        if *on {
            graph += &format!("[w{i}]format=yuv444p[z{i}];{}", looked(&format!("z{i}"), &format!("o{i}"), &item.touch, (small(frame.0), small(frame.1)), *own, (f64::NEG_INFINITY, f64::INFINITY), "yuv444p"));
        }
    }
    match join {
        Some((join, part)) => {
            // Each clip becomes a video of one still frame. The length makes its second picture the wanted part.
            for i in 0..2 {
                graph += &format!("[o{i}]fps=25:start_time=0,trim=end_frame=1,tpad=stop=3:stop_mode=clone,settb=AVTB,format=yuv420p[p{i}];");
            }
            graph += &format!("[p0][p1]xfade=transition={}:duration={:.4}:offset=0,trim=start_frame=1[o]", join.filter(), (0.04 / part.clamp(0.001, 1.0)).max(0.04));
        }
        None => graph += "[o0]null[o]",
    }
    cmd.args(["-filter_complex", &graph, "-map", "[o]", "-frames:v", "1", "-f", "image2pipe", "-c:v", "bmp", "-"]);
    super::image::bitmap(&process::output(&mut cmd)?.0).ok()
}

/// The loudness of a file from start to end, for the preview.
pub fn loudness(path: &Path) -> Option<Vec<f32>> {
    let all = peaks(path)?;
    let count = all.len().min(COLUMNS);
    let part = |i: usize| i * all.len() / count;
    Some((0..count).map(|i| all[part(i)..part(i + 1)].iter().fold(0.0f32, |a, b| a.max(*b))).collect())
}

/// What the preview plays: a file as it is, or the file that Merge would make.
#[derive(Clone)]
pub enum What {
    File(PathBuf),
    /// A file together with what it becomes, for the comparison.
    Both(PathBuf, After),
    Merge(Vec<Item>, Settings),
}

/// Where the result comes from.
#[derive(Clone)]
pub enum After {
    /// The new file exists. It starts at this second of the original.
    File(PathBuf, f64),
    /// FFmpeg makes it while it plays. A size limit led to this quality, or to none if even the lowest one is too large.
    Make(Box<super::Plan>, Option<u32>),
}

pub struct Pictures {
    pub args: Vec<String>,
    /// The arguments for another FFmpeg that encodes the result into the input of the first one.
    pub maker: Option<Vec<String>>,
    /// Each picture has the original at the top and the result below it.
    pub both: bool,
    pub size: (u32, u32),
    pub fps: f64,
    /// The clips that play backwards. Something must fill their pipes while the first FFmpeg runs.
    pub rewinds: Vec<rewind::Rewind>,
}

pub struct Sound {
    pub args: Vec<String>,
    pub maker: Option<Vec<String>>,
    /// The arguments of the ones that play after the first one, for a merge of many parts.
    pub more: Vec<Vec<String>>,
    /// The channels are left and right of the original, then left and right of the result.
    pub both: bool,
}

/// The arguments for one FFmpeg that writes pictures and one that writes sound.
#[derive(Default)]
pub struct Film {
    pub pictures: Option<Pictures>,
    pub sound: Option<Sound>,
}

/// More pictures per second cost time and show little more in a preview.
const PREVIEW_FPS: f64 = 30.0;

fn sound_out(a: &mut Vec<String>, seconds: f64) {
    a.extend(["-t".into(), format!("{seconds:.3}")]);
    a.extend(strings(&["-ac", "2", "-ar", &super::player::RATE.to_string(), "-f", "s16le", "-"]));
}

fn pictures_out(a: &mut Vec<String>, seconds: f64) {
    a.extend(["-t".into(), format!("{seconds:.3}")]);
    a.extend(strings(&["-fps_mode", "passthrough", "-pix_fmt", "bgra", "-f", "rawvideo", "-"]));
}

/// The size of a picture whose longer side has at most `limit` pixels.
fn small_size((w, h): (u32, u32), limit: u32) -> (u32, u32) {
    let k = (limit as f64 / w.max(h).max(1) as f64).min(1.0);
    let side = |v: u32| ((v as f64 * k / 2.0).round() as u32 * 2).max(2);
    (side(w), side(h))
}

/// Finds out how to play `what` from `start` to `end`.
pub fn film(what: &What, start: f64, end: f64, limit: u32, cancel: &AtomicBool) -> Res<Film> {
    let seconds = (end - start).max(0.1);
    match what {
        What::File(path) => {
            let p = probe_file(path)?;
            let open = || [vec!["-ss".to_string(), format!("{start:.3}")], input(path)].concat();
            let pictures = p.video().zip(p.size()).map(|(v, size)| {
                let (w, h) = small_size(size, limit);
                let fps = v.fps().filter(|f| *f > 0.0).unwrap_or(PREVIEW_FPS).min(PREVIEW_FPS);
                let mut args = open();
                args.extend(["-map".into(), "0:v:0".into(), "-vf".into(), format!("fps={fps}:start_time=0,scale={w}:{h}")]);
                pictures_out(&mut args, seconds);
                Pictures { args, maker: None, both: false, size: (w, h), fps, rewinds: vec![] }
            });
            let sound = p.streams.iter().any(|s| s.kind == Kind::Audio).then(|| {
                let mut args = open();
                args.extend(strings(&["-map", "0:a:0", "-af", "aresample=async=1:first_pts=0,apad"]));
                sound_out(&mut args, seconds);
                Sound { args, maker: None, more: vec![], both: false }
            });
            Ok(Film { pictures, sound })
        }
        What::Both(path, after) => both_film(path, after, start, seconds, limit, cancel),
        What::Merge(items, s) => merged_film(items, s, start, seconds, limit, cancel),
    }
}

/// The containers between the encoder and the player. NUT comes with the least delay.
/// Matroska knows the silence that sound encoders put at the start, so before and after stay together.
const PICTURE_PIPE: &str = "nut";
const SOUND_PIPE: &str = "matroska";

/// How FFmpeg encodes the result of a plan from `start` on: the arguments for the picture and for the sound.
/// Nothing for a part that stays the same.
fn makers(path: &Path, p: &Probe, plan: &super::Plan, reached: Option<u32>, start: f64, seconds: f64, cancel: &AtomicBool) -> Res<[Option<Vec<String>>; 2]> {
    let from = crate::formats::detect(path).ok_or("Unknown file type")?;
    let to = plan.to.unwrap_or(from);
    let (nothing, mut options) = (|_: f32| {}, plan.options);
    if plan.to.is_none() && from.family == Family::Audio {
        options.kbps = if options.limit_bytes() > 0 { 0 } else { super::options::sound_rate(options.quality) };
    }
    let job = Job { src: path, from, to, stem: String::new(), work: PathBuf::new(), settings: &plan.settings, options: &options, cancel, progress: &nothing };
    let first = |kind: Kind| p.streams.iter().find(|s| s.kind == kind);
    let args = |codec: Vec<String>, map: usize, form: &str| {
        let mut a = vec!["-ss".to_string(), format!("{start:.3}"), "-t".into(), format!("{seconds:.3}")];
        a.extend(input(path));
        a.extend(["-map".into(), format!("0:{map}")]);
        push_codec(&mut a, 0, &codec);
        a.extend(strings(&["-flush_packets", "1", "-f", form, "-"]));
        a
    };
    if to.family == Family::Audio {
        let Some(s) = first(Kind::Audio) else { return Ok([None, None]) };
        let codec = audio_plan(&job, p, s, 1.0)?;
        let same = codec[0] == "copy" || codec[0].starts_with("pcm_") || matches!(codec[0].as_str(), "flac" | "alac");
        return Ok([None, (!same).then(|| args(codec, s.index, SOUND_PIPE))]);
    }
    if to.family != Family::Video {
        return Ok([None, None]);
    }
    let mut wish = Wish::new(&job, p);
    let limit = options.limit_bytes();
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    if limit > 0 && size >= limit {
        match reached {
            Some(q) => wish.rate = quality_rate(&job, q),
            None => {
                let sounds = p.streams.iter().filter(|s| s.kind == Kind::Audio).count();
                let fps = p.video().and_then(Stream::fps).unwrap_or(30.0);
                wish.fit(&job, p.part(&job).1, p.size().unwrap_or((1920, 1080)), fps, sounds, 1.0);
            }
        }
    }
    let copied = wish.copied();
    let changes = |s: &&Stream| !(copied.contains(&s.kind) && can_copy(s.kind, &s.codec, to.id));
    let video = p.video().filter(changes).map(|v| {
        let mut codec = video_encoder(to.id, &v.line, wish.rate, wish.shrinks && v.codec == "hevc", wish.pick);
        // These two are far slower than the film. Their fast mode looks almost the same at the same quality.
        let fast: &[(&str, &str)] = match codec[0].as_str() {
            "libaom-av1" => &[("-usage", "realtime"), ("-cpu-used", "8")],
            "libvpx-vp9" => &[("-deadline", "realtime"), ("-cpu-used", "6")],
            _ => &[],
        };
        for (name, value) in fast {
            match codec.iter().position(|o| o == name) {
                Some(i) => codec[i + 1] = value.to_string(),
                None => codec.extend(strings(&[name, value])),
            }
        }
        // The preview shows no more pictures than this.
        let many = v.fps().is_some_and(|f| f > PREVIEW_FPS) && !(1..=PREVIEW_FPS as u32).contains(&options.fps);
        let rate = if many { format!("fps={PREVIEW_FPS},") } else { String::new() };
        codec.extend(["-filter".into(), rate + &wish.filters()]);
        args(codec, v.index, PICTURE_PIPE)
    });
    let sound = first(Kind::Audio).filter(changes).map(|s| (sound_encoder(to.id, s, wish.kbps), s.index));
    Ok([video, sound.filter(|s| s.0[0] != "alac").map(|(codec, index)| args(codec, index, SOUND_PIPE))])
}

/// Plays a file and its result at the same time. A part that stays the same plays once.
fn both_film(path: &Path, after: &After, start: f64, seconds: f64, limit: u32, cancel: &AtomicBool) -> Res<Film> {
    let mut film = film(&What::File(path.into()), start, start + seconds, limit, cancel)?;
    let p = probe_file(path)?;
    let open = [vec!["-ss".to_string(), format!("{start:.3}")], input(path)].concat();
    let ([video, sound], made) = match after {
        After::Make(plan, reached) => (makers(path, &p, plan, *reached, start, seconds, cancel)?, None),
        After::File(new, first) => {
            let q = probe_file(new)?;
            let has = |on: bool| on.then(Vec::new);
            let sound = q.streams.iter().any(|s| s.kind == Kind::Audio);
            ([has(q.video().is_some()), has(sound)], Some([vec!["-ss".to_string(), format!("{:.3}", (start - first).max(0.0))], input(new)].concat()))
        }
    };
    let second = |form: &str| made.clone().unwrap_or_else(|| strings(&["-f", form, "-i", "pipe:0"]));
    let maker = |args: Vec<String>| (!args.is_empty()).then_some(args);
    if let Some((pictures, args)) = film.pictures.as_mut().zip(video) {
        let ((w, h), fps) = (pictures.size, pictures.fps);
        let side = |i: usize| format!("[{i}:v:0]fps={fps}:start_time=0,scale={w}:{h},setsar=1[p{i}];");
        let mut a = [open.clone(), second(PICTURE_PIPE)].concat();
        a.extend(["-filter_complex".into(), format!("{}{}[p0][p1]vstack", side(0), side(1))]);
        pictures_out(&mut a, seconds);
        (pictures.args, pictures.maker, pictures.both) = (a, maker(args), true);
    }
    if let Some((old, args)) = film.sound.as_mut().zip(sound) {
        let rate = super::player::RATE;
        let side = |i: usize| format!("[{i}:a:0]aresample={rate}:async=1:first_pts=0,aformat=sample_fmts=s16:channel_layouts=stereo,apad[s{i}];");
        let mut a = [open, second(SOUND_PIPE)].concat();
        a.extend(["-filter_complex".into(), format!("{}{}[s0][s1]amerge", side(0), side(1))]);
        a.extend(["-t".into(), format!("{seconds:.3}"), "-f".into(), "s16le".into(), "-".into()]);
        *old = Sound { args: a, maker: maker(args), more: vec![], both: true };
    }
    Ok(film)
}

/// A clip that still plays after the start: its number, and the seconds of it that are over.
fn live(clips: &[Clip], starts: &[f64], from: f64) -> Vec<(usize, f64)> {
    let last = clips.len() - 1;
    (0..clips.len()).filter(|i| *i == last || starts[*i] + clips[*i].len > from + 0.05).map(|i| (i, (from - starts[i]).clamp(0.0, (clips[i].len - 0.05).max(0.0)))).collect()
}

/// Where a film has to start so that it can play from the second `from`, and the seconds to drop at its start.
/// FFmpeg cannot begin in the middle of a transition, so there the film starts with the transition.
fn run_up(starts: &[f64], over: &[f64], from: f64) -> (f64, f64) {
    let inside = |(at, over): (&f64, &f64)| (*at < from && from < at + over).then_some((*at, from - at));
    starts.iter().skip(1).zip(over).find_map(inside).unwrap_or((from, 0.0))
}

/// The filter that drops the first seconds.
fn dropped(audio: bool, seconds: f64) -> String {
    let a = if audio { "a" } else { "" };
    if seconds > 0.0 { format!(",{a}trim=start={seconds:.4},{a}setpts=PTS-STARTPTS") } else { String::new() }
}

/// The filter for the transition of a clip to the next one, which starts at the second `at`.
fn mixed(item: &Item, seconds: f64, at: f64) -> String {
    format!("xfade=transition={}:duration={seconds:.3}:offset={at:.3}", item.join.unwrap_or_default().filter())
}

/// Joins two clips without a transition, while others have one. A transition needs this time base behind it.
fn plain_join(kind: &str) -> String {
    if kind == "v" { "concat=n=2:v=1:a=0,settb=AVTB".into() } else { "concat=n=2:v=0:a=1".into() }
}

/// The options of `tpad` that show the first picture of a clip for some seconds before it moves.
fn still_start(seconds: f64) -> String {
    if seconds > 0.0 { format!("start_duration={seconds:.3}:start_mode=clone:") } else { String::new() }
}

/// The filter for the silence before the sound of a clip.
fn quiet_start(seconds: f64) -> String {
    if seconds > 0.0 { format!(",adelay={:.0}:all=1", seconds * 1000.0) } else { String::new() }
}

/// Puts the filters in `inner` on the time of the whole clip, although it starts later.
fn shifted(audio: bool, by: f64, inner: &str) -> String {
    let set = if audio { "asetpts" } else { "setpts" };
    if inner.is_empty() || by <= 0.0 { inner.into() } else { format!("{set}=PTS+{by:.3}/TB,{inner},{set}=PTS-{by:.3}/TB") }
}

/// Clips that one input can give: a clip, or parts of the same file one after the other with nothing else between
/// them. FFmpeg then reads the file once, and a video without its pauses stays as fast as the whole one.
struct Block {
    /// The first and the last clip in it.
    first: usize,
    last: usize,
    clip: Clip,
    /// The parts of the file: their start and their length in seconds.
    picks: Vec<(f64, f64)>,
}

fn blocks(items: &[Item], clips: &[Clip], over: &[f64]) -> Vec<Block> {
    let mut all: Vec<Block> = vec![];
    for (i, (item, clip)) in items.iter().zip(clips).enumerate() {
        let pick = (clip.start, clip.reads());
        let plain = |t: &Touch| Touch { rise: 0, fall: 0, ..*t };
        if let Some(b) = all.last_mut()
            && let before = &items[i - 1]
            && over[i - 1] <= 0.0
            && [&before.touch, &item.touch].iter().all(|t| t.effect.whole() && t.look.whole())
            && (&before.path, before.turn, plain(&before.touch)) == (&item.path, item.turn, plain(&item.touch))
            && (before.touch.fall, item.touch.rise, item.touch.back) == (0, 0, false)
            && let Some(last) = b.picks.last_mut()
            && pick.0 >= last.0 + last.1 - 1e-3
        {
            if pick.0 - last.0 - last.1 < 2e-3 {
                last.1 = pick.0 + pick.1 - last.0;
            } else {
                b.picks.push(pick);
            }
            b.last = i;
            b.clip = Clip { len: b.clip.len + clip.len, tail: clip.tail, rest: clip.rest, fall: clip.fall, cut: true, ..b.clip.clone() };
            continue;
        }
        all.push(Block { first: i, last: i, clip: clip.clone(), picks: vec![pick] });
    }
    all
}

impl Block {
    /// What is left of the parts when the block starts `skip` seconds late.
    fn picks(&self, skip: f64) -> Vec<(f64, f64)> {
        let mut gone = (skip - self.clip.wait).max(0.0) * self.clip.speed;
        let mut all = vec![];
        for (a, long) in &self.picks {
            let by = gone.min(*long);
            gone -= by;
            if long - by > 1e-3 {
                all.push((a + by, long - by));
            }
        }
        // Less than this can be without a picture, and then the last one must stand still.
        const LEAST: f64 = 0.12;
        if all.iter().map(|p| p.1).sum::<f64>() < LEAST {
            all = self.picks.last().map(|p| (p.0 + (p.1 - LEAST).max(0.0), p.1.min(LEAST))).into_iter().collect();
        }
        all
    }
}

/// The options that read the file from the first of its parts to the end of the last one.
fn picks_input(path: &Path, picks: &[(f64, f64)]) -> Vec<String> {
    let (from, last) = (picks[0].0, picks[picks.len() - 1]);
    let mut a = vec!["-ss".into(), format!("{from:.3}"), "-t".into(), format!("{:.3}", last.0 + last.1 - from)];
    a.extend(input(path));
    a
}

/// Adds terms up. FFmpeg refuses more than 100 terms in one row, so brackets halve a long row.
fn sum(terms: &[String]) -> String {
    if terms.len() <= 50 {
        return terms.join("+");
    }
    let (left, right) = terms.split_at(terms.len() / 2);
    format!("({})+({})", sum(left), sum(right))
}

/// The filter that ends the pictures with the last part. FFmpeg counts `-t` from the first picture that it finds,
/// which can let one more picture in, and a transition would then stand still on it. The first picture always stays.
fn picks_end(picks: &[(f64, f64)]) -> String {
    let last = picks[picks.len() - 1];
    format!("select='not(n)+lt(t,{:.4})',", last.0 + last.1 - picks[0].0 - 2e-3)
}

/// The filters that keep only the pictures of the parts. The parts begin with the input.
fn picks_filter(picks: &[(f64, f64)], rate: f64) -> String {
    if picks.len() < 2 {
        return String::new();
    }
    let frame = |t: f64| (t * rate).round() as i64;
    let mut past = 0.0;
    let one = |(a, long): &(f64, f64)| {
        // The number of pictures follows the whole time, so that the sound never drifts away.
        let count = frame(past + long) - frame(past);
        past += long;
        let first = frame(a - picks[0].0);
        format!("between(n,{first},{})", first + count - 1)
    };
    let all: Vec<String> = picks.iter().map(one).collect();
    format!("fps={rate:.6}:start_time=0,select='{}',settb=AVTB,setpts=N/({rate:.6}*TB),", sum(&all))
}

/// The same for the sound, from one label to another one. Groups keep the work small for a file with many parts.
fn picks_sound(from: &str, to: &str, picks: &[(f64, f64)], zero: f64) -> String {
    const MOST: usize = 24;
    let n = picks.len();
    let groups: Vec<&[(f64, f64)]> = if n <= MOST { picks.chunks(1).collect() } else { picks.chunks(n.div_ceil(MOST)).collect() };
    let mut graph = format!("[{from}]asplit={}", groups.len());
    (0..groups.len()).for_each(|i| graph += &format!("[{to}i{i}]"));
    graph.push(';');
    for (i, g) in groups.iter().enumerate() {
        let (a, last) = (g[0].0 - zero, g[g.len() - 1]);
        let part = format!("[{to}i{i}]atrim=start={a:.4}:end={:.4}", last.0 + last.1 - zero);
        if g.len() == 1 {
            graph += &format!("{part},asetpts=PTS-STARTPTS[{to}o{i}];");
        } else {
            graph += &format!("{part}[{to}g{i}];");
            graph += &picks_sound(&format!("{to}g{i}"), &format!("{to}o{i}"), g, zero);
        }
    }
    (0..groups.len()).for_each(|i| graph += &format!("[{to}o{i}]"));
    graph + &format!("concat=n={}:v=0:a=1[{to}];", groups.len())
}

/// The part of the file that a clip plays backwards, from the second `skip` of the clip on.
fn back_part(clip: &Clip, seconds: f64, skip: f64) -> (f64, f64) {
    let begun = (skip - clip.wait).max(0.0).min((clip.reads() / clip.speed - 0.12).max(0.0));
    let end = (seconds - clip.start - begun * clip.speed).clamp(0.02, seconds.max(0.02));
    let long = (clip.reads() - begun * clip.speed).clamp(0.02, end);
    (end - long, long)
}

/// The color space of a video as FFmpeg writes it, for pictures that lost it in a pipe.
fn color_tags(line: &str) -> String {
    let inside = line.split_once(pixel_format(line)).and_then(|p| p.1.strip_prefix('(')?.split_once(')')).map_or("", |p| p.0);
    let known = |t: &str| ["bt709", "smpte170m", "bt470bg", "bt2020nc"].contains(&t);
    let space = inside.split(',').map(|t| t.trim().split('/').next().unwrap_or("")).find(|t| known(t));
    space.map_or(String::new(), |s| format!("setparams=range=tv:colorspace={s},"))
}

/// The pictures of a clip that plays backwards. `most` is the longest side that they need.
#[allow(clippy::too_many_arguments)]
fn rewind(item: &Item, clip: &Clip, p: &Probe, fps: f64, skip: f64, most: Option<f64>, pixels: &'static str) -> rewind::Rewind {
    let (w, h) = p.size().unwrap_or((1280, 720));
    let k = most.map_or(1.0, |m| (m * item.touch.zoom.max(100) as f64 / 100.0 / w.min(h).max(1) as f64).min(1.0));
    let side = |v: u32| (v as f64 * k).round() as u32;
    let rate = own_rate(p).min(fps / clip.speed);
    let (from, long) = back_part(clip, p.seconds, skip);
    rewind::Rewind::new(&item.path, (side(w), side(h)), rate, pixels, from + long, long)
}

fn own_rate(p: &Probe) -> f64 {
    p.video().and_then(Stream::fps).filter(|f| *f > 0.0 && *f <= 120.0).unwrap_or(30.0)
}

/// The sound of a clip from the label `from` to `to`, with everything that the user changed. `len` is its length
/// after `skip` seconds of it are over.
fn clip_sound((from, to): (&str, &str), clip: &Clip, touch: &Touch, picks: &[(f64, f64)], back: Option<f64>, skip: f64, len: f64) -> String {
    let comma = |f: String| if f.is_empty() { f } else { format!(",{f}") };
    let mut graph = format!("[{from}]aresample=48000:async=1:first_pts=0");
    if let Some(long) = back {
        // The sound can end before the pictures do, and that silence comes first now.
        graph += &format!(",apad=whole_dur={long:.4},atrim=duration={long:.4},areverse,asetpts=PTS-STARTPTS");
    }
    if picks.len() > 1 {
        graph += &format!("[{to}p];{}[{to}q]anull", picks_sound(&format!("{to}p"), &format!("{to}q"), picks, picks[0].0));
    }
    let quiet = quiet_start(clip.wait - skip);
    let swell = comma(shifted(true, skip, &clip.swell().join(",")));
    graph + &format!(",{}{quiet},apad,atrim=duration={len:.3}{swell}[{to}];", tape::changed(touch, clip, 48000, "stereo", skip, to))
}

/// The filters behind the fade for clips whose sound an effect can make too loud.
fn soften(items: &[Item]) -> &'static str {
    if items.iter().any(|i| tape::louder(&i.touch)) { ",alimiter=limit=0.98:level=0:latency=1" } else { "" }
}

/// A picture with its effect, from the label `from` to `to`.
/// The effect lasts from one second to another one of the clip, which starts `at` seconds late.
fn looked(from: &str, to: &str, touch: &Touch, size: (u32, u32), at: f64, range: (f64, f64), pixels: &str) -> String {
    let look = effects::look_part(touch.look, size, at, range, pixels, to).unwrap_or("null".into());
    format!("[{from}]{look}[{to}];")
}

/// The loudness of a clip for the option that makes all of them equal.
fn level_part(clip: &Clip, item: &Item, seconds: f64) -> Clip {
    let start = if item.touch.back { (seconds - clip.start - clip.len * clip.speed).max(0.0) } else { clip.start };
    Clip { start, ..clip.clone() }
}

/// The merge from the second `from`, with the same frame, turns, fades and volumes as the new file.
fn merged_film(items: &[Item], s: &Settings, from: f64, seconds: f64, limit: u32, cancel: &AtomicBool) -> Res<Film> {
    let probes = probe_all(items)?;
    if probes.iter().all(|p| p.video().is_none()) {
        let mut all = tape::play(items, s, from, seconds, cancel)?;
        let args = all.remove(0);
        return Ok(Film { pictures: None, sound: Some(Sound { args, maker: None, more: all, both: false }) });
    }
    let mut clips = clips(items, &probes)?;
    let speaks = |p: &Probe| p.streams.iter().any(|s| s.kind == Kind::Audio) && !s.on(Flag::MergeMute);
    let any_sound = probes.iter().any(speaks);
    let level = s.on(Flag::MergeLevel);
    for ((item, clip), p) in items.iter().zip(&mut clips).zip(&probes) {
        if level && speaks(p) {
            let mut ear = level_part(clip, item, p.seconds);
            heard(item, &mut ear, level, false, s, cancel)?;
            clip.gain = ear.gain;
        }
    }
    let over = widen(&mut clips, items);
    let all = blocks(items, &clips, &over);
    let over: Vec<f64> = all.iter().filter_map(|b| over.get(b.last).copied()).collect();
    let clips: Vec<Clip> = all.iter().map(|b| b.clip.clone()).collect();
    let mixes = over.iter().any(|o| *o > 0.0);
    let (starts, end) = timeline(&clips, &over);
    let (from, extra) = run_up(&starts, &over, from);
    let live = live(&clips, &starts, from);
    let comma = |f: String| if f.is_empty() { f } else { format!(",{f}") };
    let fade = s.seconds(Num::MergeFade).min(end / 2.0);
    let ends = |name: &str| if fade > 0.0 { format!("{name}=t=in:d={fade:.3},{name}=t=out:st={:.3}:d={fade:.3}", end - fade) } else { String::new() };
    let n = live.len();
    // Joins the labels `x0`, `x1` and so on into `x`.
    let joined = |kind: &str| {
        if n == 1 {
            return format!("[{kind}0]{}[{kind}];", if kind == "v" { "null" } else { "anull" });
        }
        if !mixes {
            let all: String = (0..n).map(|k| format!("[{kind}{k}]")).collect();
            return format!("{all}concat=n={n}:v={}:a={}[{kind}];", (kind == "v") as u8, (kind == "a") as u8);
        }
        let name = |k: usize| if k == 0 { format!("{kind}0") } else if k == n - 1 { kind.to_string() } else { format!("{kind}x{k}") };
        let one = |k: usize| {
            let (b, at) = (live[k - 1].0, starts[live[k].0] - from);
            let d = over[b];
            let filter = if d <= 0.0 { plain_join(kind) } else if kind == "v" { mixed(&items[all[b].last], d, at) } else { format!("acrossfade=d={d:.3}") };
            format!("[{}][{kind}{k}]{filter}[{}];", name(k - 1), name(k))
        };
        (1..n).map(one).collect()
    };
    let mut film = Film::default();
    let sizes: Vec<_> = items.iter().zip(&probes).map(|(i, p)| upright(i, p)).collect();
    let size = small_size(frame_size(&sizes, s.num(Num::MergeFrame), s.num(Num::MergeShape)), limit);
    let fps = merged_fps(&probes.iter().collect::<Vec<_>>(), s.num(Num::MergeFps)).min(PREVIEW_FPS);
    let (mut graph, mut args, mut rewinds) = (String::new(), vec![], vec![]);
    for (k, (b, skip)) in live.iter().enumerate() {
        let (block, item, p) = (&all[*b], &items[all[*b].first], &probes[all[*b].first]);
        let clip = &block.clip;
        let mut head = String::new();
        if item.touch.back {
            let one = rewind(item, clip, p, fps, *skip, Some(size.0.max(size.1) as f64), "yuv420p");
            args.extend(one.input());
            rewinds.push(one);
            head += "settb=AVTB,";
            head += &p.video().map_or(String::new(), |v| color_tags(&v.line));
        } else {
            let picks = block.picks(*skip);
            args.extend(picks_input(&item.path, &picks));
            head += &picks_end(&picks);
            head += &picks_filter(&picks, own_rate(p));
        }
        graph += &format!("[{k}:v:0]{head}{}{}null[t{k}];", clip.skim(&fps), look_filter(item));
        graph += &fill_frame(&format!("t{k}"), &format!("s{k}"), sizes[block.first], size, Fill::new(s), &item.touch);
        let len = clip.len - skip;
        let still = still_start(clip.wait - skip);
        graph += &format!("[s{k}]{}fps={fps}:start_time=0,tpad={still}stop=-1:stop_mode=clone,trim=duration={len:.3},setpts=PTS-STARTPTS,settb=AVTB,format=yuv420p[w{k}];", clip.slow());
        graph += &looked(&format!("w{k}"), &format!("v{k}"), &item.touch, size, *skip, clip.looks(item), "yuv420p");
    }
    graph += &joined("v");
    graph += &format!("[v]null{}{}[o]", comma(shifted(false, from, &ends("fade"))), dropped(false, extra));
    args.extend(["-filter_complex".into(), graph, "-map".into(), "[o]".into()]);
    pictures_out(&mut args, seconds);
    film.pictures = Some(Pictures { args, maker: None, both: false, size, fps, rewinds });
    if any_sound {
        let (mut graph, mut args, mut count) = (String::new(), vec![], 0);
        for (k, (b, skip)) in live.iter().enumerate() {
            let (block, item, p) = (&all[*b], &items[all[*b].first], &probes[all[*b].first]);
            let clip = &block.clip;
            let len = clip.len - skip;
            if !speaks(p) {
                graph += &format!("anullsrc=r=48000:cl=stereo,atrim=duration={:.3},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[a{k}];", len.max(0.1));
                continue;
            }
            let back = item.touch.back.then(|| back_part(clip, p.seconds, *skip));
            let picks = back.map_or_else(|| block.picks(*skip), |b| vec![b]);
            args.extend(picks_input(&item.path, &picks));
            graph += &clip_sound((&format!("{count}:a:0"), &format!("a{k}")), clip, &item.touch, &picks, back.map(|b| b.1), *skip, len);
            count += 1;
        }
        graph += &joined("a");
        graph += &format!("[a]anull{}{}{}[o]", comma(shifted(true, from, &ends("afade"))), soften(items), dropped(true, extra));
        args.extend(["-filter_complex".into(), graph, "-map".into(), "[o]".into()]);
        sound_out(&mut args, seconds);
        film.sound = Some(Sound { args, maker: None, more: vec![], both: false });
    }
    Ok(film)
}

/// A graph for many clips is longer than a command may be, so it goes into a file. The file goes away with this.
pub struct Script(PathBuf);

impl Drop for Script {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Moves a long graph out of the arguments.
pub fn shorten(args: &mut [String]) -> Option<Script> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let at = args.iter().position(|a| a == "-filter_complex").filter(|i| args[i + 1].len() > 12_000)?;
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("morphite-{}-{n}.txt", std::process::id()));
    std::fs::write(&file, &args[at + 1]).ok()?;
    (args[at], args[at + 1]) = ("-/filter_complex".into(), file.to_string_lossy().into_owned());
    Some(Script(file))
}

/// The highest value of a sound in each part of a second, from 0 to 1.
fn peaks(path: &Path) -> Option<Vec<f32>> {
    const RATE: usize = 8000;
    let mut cmd = process::command(process::ffmpeg()?);
    cmd.args(["-v", "error"]).args(input(path));
    cmd.args(["-map", "0:a:0", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"]);
    let bytes = process::output(&mut cmd)?.0;
    let part = |b: &[u8]| b.chunks_exact(2).map(|v| i16::from_le_bytes([v[0], v[1]]).unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0;
    (!bytes.is_empty()).then(|| bytes.chunks(RATE / PEAKS * 2).map(part).collect())
}

/// How videos fit together.
struct Joins {
    /// They have the same formats and sizes.
    alike: bool,
    /// No option changes them.
    plain: bool,
    /// Their streams go into the new file as they are.
    copies: bool,
}

/// The format of the sound, if the merge uses it.
fn joined_sound(p: &Probe, s: &Settings) -> Option<(String, u32, String)> {
    let sound = p.streams.iter().find(|s| s.kind == Kind::Audio).filter(|_| !s.on(Flag::MergeMute));
    sound.map(|s| (s.codec.clone(), sample_rate(&s.line), channels(&s.line).to_string()))
}

fn joins(job: &Job, items: &[Item], probes: &[Probe], clips: &[Clip]) -> Joins {
    let (s, first) = (job.settings, &probes[0]);
    let (Some(v0), a0) = (first.video(), joined_sound(first, s)) else { return Joins { alike: false, plain: false, copies: false } };
    let same_video = probes.iter().filter_map(|p| Some((p, p.video()?))).all(|(p, v)| {
        v.codec == v0.codec && v.size() == v0.size() && v.fps() == v0.fps() && pixel_format(&v.line) == pixel_format(&v0.line) && p.turned == first.turned
    });
    let alike = same_video && probes.iter().all(|p| joined_sound(p, s) == a0);
    let sizes: Vec<_> = items.iter().zip(probes).map(|(i, p)| upright(i, p)).collect();
    let all: Vec<&Probe> = probes.iter().collect();
    let round = |(w, h): (u32, u32)| (w + w % 2, h + h % 2);
    let plain = items[..items.len() - 1].iter().all(|i| i.join.is_none())
        && s.num(Num::MergeFade) == 0
        // A quality for one video is the only reason to make it again.
        && (items.len() > 1 || s.num(Num::MergeQuality) == Settings::default().num(Num::MergeQuality))
        && (!s.on(Flag::MergeLevel) || s.on(Flag::MergeMute))
        && merged_fps(&all, s.num(Num::MergeFps)) == merged_fps(&all, 0)
        && frame_size(&sizes, s.num(Num::MergeFrame), s.num(Num::MergeShape)) == round(sizes[0])
        && clips.iter().all(|c| !c.cut)
        && items.iter().all(|i| i.turn == 0 && i.touch == Touch::default() && i.inks.is_empty());
    let copies = alike && plain && can_copy(Kind::Video, &v0.codec, job.to.id) && a0.is_none_or(|a| can_copy(Kind::Audio, &a.0, job.to.id));
    Joins { alike, plain, copies }
}

/// Joins videos in the order given. The streams are copied if all files match and no option changes them.
/// With `only`, it encodes a short piece of one item as it would be in the whole video.
pub fn merge_video(job: &Job, mut items: &[Item], only: Option<(usize, f64)>) -> Res<Option<String>> {
    let s = job.settings;
    let probes = probe_all(items)?;
    let to = job.to.id;
    for (i, p) in items.iter().zip(&probes) {
        if p.video().is_none() {
            return Err(format!("{} has no video", i.name()));
        }
    }
    let mut clips = clips(items, &probes)?;
    let mute = s.on(Flag::MergeMute);
    let audio = |p: &Probe| joined_sound(p, s);
    let v0 = probes[0].video().unwrap();
    let mut sizes: Vec<_> = items.iter().zip(&probes).map(|(i, p)| upright(i, p)).collect();
    let (w, h) = frame_size(&sizes, s.num(Num::MergeFrame), s.num(Num::MergeShape));
    let all: Vec<&Probe> = probes.iter().collect();
    let (own_fps, fps) = (merged_fps(&all, 0), merged_fps(&all, s.num(Num::MergeFps)));
    let mut fade = s.seconds(Num::MergeFade);
    let mut level = s.on(Flag::MergeLevel) && !mute;
    let Joins { alike, plain, copies } = joins(job, items, &probes, &clips);
    let out = job.out();
    if copies {
        let (starts, end) = timeline(&clips, &[]);
        let mut a = concat_input(job, items)?;
        let marks = chapters(job, Flag::MergeChapters, &mut a, 1, items, &starts, end)?;
        a.extend(strings(&["-map", "0:v:0"]));
        if !mute {
            a.extend(strings(&["-map", "0:a:0?"]));
        }
        a.extend(strings(&["-c", "copy"]));
        a.extend(marks);
        title(job, &mut a);
        if matches!(to, "mp4" | "mov" | "m4v") {
            a.extend(strings(&["-movflags", "+faststart"]));
        }
        run(job, end, &a, &out)?;
        return Ok(Some("Streams copied, no quality loss".into()));
    }

    let any_audio = probes.iter().any(|p| audio(p).is_some());
    let deep = probes.iter().all(|p| depth(&p.video().unwrap().line) > 8 || pixel_format(&p.video().unwrap().line).contains("p10"));
    let mut probes = &probes[..];
    if let Some((i, at)) = only {
        (items, probes, sizes) = (&items[i..=i], &probes[i..=i], vec![sizes[i]]);
        clips = vec![sizes::part_of(&clips[i], at)];
        (fade, level) = (0.0, false);
    }
    if level {
        for ((item, p), clip) in items.iter().zip(probes).zip(&mut clips).filter(|((_, p), _)| audio(p).is_some()) {
            // The picture decides the length here.
            let mut ear = level_part(clip, item, p.seconds);
            listen(job, &item.path, &mut ear, true, false)?;
            clip.gain = ear.gain;
        }
    }
    let over = widen(&mut clips, items);
    let (starts, end) = timeline(&clips, &over);
    let places = cuts(&starts, &clips);
    let all = blocks(items, &clips, &over);
    let over: Vec<f64> = all.iter().filter_map(|b| over.get(b.last).copied()).collect();
    let starts: Vec<f64> = all.iter().map(|b| starts[b.first]).collect();
    let pixels = if deep { "yuv420p10le" } else { "yuv420p" };
    let (mut a, mut graph, mut rewinds) = (vec![], String::new(), vec![]);
    let mut count = 0;
    for (k, block) in all.iter().enumerate() {
        let (i, clip) = (block.first, &block.clip);
        let (item, p) = (&items[i], &probes[i]);
        let picks = &block.picks;
        let back = item.touch.back.then(|| back_part(clip, p.seconds, 0.0));
        let mut head = String::new();
        if back.is_some() {
            let one = rewind(item, clip, p, fps, 0.0, None, pixels);
            a.extend(one.input());
            rewinds.push(one);
            head += "settb=AVTB,";
            head += &color_tags(&p.video().unwrap().line);
        } else {
            a.extend(if picks.len() > 1 { picks_input(&item.path, picks) } else { clip.input(&item.path) });
            if clip.cut || picks.len() > 1 {
                head += &picks_end(picks);
            }
            head += &picks_filter(picks, own_rate(p));
        }
        // Every clip gets the exact length that the sound and the fades count with.
        let exact = if clip.len > 0.0 { format!("tpad={}stop=-1:stop_mode=clone,trim=duration={:.3},setpts=PTS-STARTPTS,", still_start(clip.wait), clip.len) } else { String::new() };
        graph += &format!("[{count}:v:0]{head}{}{}null[t{k}];", clip.skim(&fps), look_filter(item));
        graph += &fill_frame(&format!("t{k}"), &format!("s{k}"), sizes[i], (w, h), Fill::new(s), &item.touch);
        graph += &format!("[s{k}]{}fps={fps}:start_time=0,{exact}settb=AVTB,format={pixels}[w{k}];", clip.slow());
        graph += &looked(&format!("w{k}"), &format!("v{k}"), &item.touch, (w, h), 0.0, clip.looks(item), pixels);
        if any_audio && audio(p).is_some() {
            if let Some(part) = back {
                // The pictures come through a pipe, so the sound has an input of its own.
                count += 1;
                a.extend(picks_input(&item.path, &[part]));
            }
            let from = format!("{count}:a:0");
            graph += &clip_sound((&from, &format!("a{k}")), clip, &item.touch, picks, back.map(|b| b.1), 0.0, clip.len);
        } else if any_audio {
            graph += &format!("anullsrc=r=48000:cl=stereo,atrim=duration={:.3},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[a{k}];", clip.len.max(0.1));
        }
        count += 1;
    }
    let marks = chapters(job, Flag::MergeChapters, &mut a, count, items, &places, end)?;
    let n = all.len();
    if n == 1 {
        graph += &format!("[v0]null[v];{}", if any_audio { "[a0]anull[a];" } else { "" });
    } else if over.iter().all(|o| *o <= 0.0) {
        for i in 0..n {
            graph += &format!("[v{i}]{}", if any_audio { format!("[a{i}]") } else { String::new() });
        }
        graph += &format!("concat=n={n}:v=1:a={}[v]{};", any_audio as u8, if any_audio { "[a]" } else { "" });
    } else {
        let name = |kind: &str, i: usize| if i == 0 { format!("{kind}0") } else if i == n - 1 { kind.to_string() } else { format!("{kind}x{i}") };
        for i in 1..n {
            let d = over[i - 1];
            let (mut picture, mut sound) = (plain_join("v"), plain_join("a"));
            if d > 0.0 {
                picture = mixed(&items[all[i - 1].last], d, starts[i]);
                sound = format!("acrossfade=d={d:.3}");
            }
            graph += &format!("[{}][v{i}]{picture}[{}];", name("v", i - 1), name("v", i));
            if any_audio {
                graph += &format!("[{}][a{i}]{sound}[{}];", name("a", i - 1), name("a", i));
            }
        }
    }
    let d = fade.min(end / 2.0);
    if d > 0.0 {
        graph += &format!("[v]fade=t=in:d={d:.3},fade=t=out:st={:.3}:d={d:.3}[vf];", end - d);
        if any_audio {
            graph += &format!("[a]afade=t=in:d={d:.3},afade=t=out:st={:.3}:d={d:.3}[af];", end - d);
        }
    }
    let soft = if any_audio { soften(items) } else { "" };
    if !soft.is_empty() {
        graph += &format!("[a{0}]anull{soft}[as{0}];", if d > 0.0 { "f" } else { "" });
    }
    let label = |l: &str| format!("[{l}{}{}]", if l == "a" && !soft.is_empty() { "s" } else { "" }, if d > 0.0 { "f" } else { "" });
    let inks: Vec<Ink> = items.iter().filter(|_| only.is_none()).flat_map(|i| i.inks.iter().cloned()).collect();
    let mut picture = label("v");
    if !inks.is_empty() {
        let list = write_inks(job, &inks, (w, h), fps, end)?;
        let input = a.iter().filter(|o| o.as_str() == "-i").count();
        a.extend(strings(&["-f", "concat", "-safe", "0", "-i"]));
        a.push(list.to_string_lossy().into_owned());
        let (form, over) = if deep { ("yuva420p10le", "yuv420p10") } else { ("yuva420p", "yuv420") };
        graph += &format!("[{input}:v:0]scale=out_color_matrix={}:out_range=tv,format={form}[ink];{picture}[ink]overlay=format={over}[vi];", matrix(&v0.line, h));
        picture = "[vi]".into();
    }
    a.extend(["-filter_complex".into(), graph.trim_end_matches(';').to_string(), "-map".into(), picture]);
    let quality = s.num(Num::MergeQuality) as u32;
    // MPEG-2 knows only some frame rates, and the encoder reads the rate from this line.
    let line = v0.line.replace(&format!(" {own_fps} fps"), &format!(" {fps} fps"));
    push_codec(&mut a, 0, &video_encoder(to, &line, Rate::Quality(quality as i32), v0.codec == "hevc", 0));
    if any_audio {
        a.extend(["-map".into(), label("a")]);
        push_codec(&mut a, 1, &merged_sound(to, 0, 48000, 2));
    }
    if over.iter().any(|o| *o > 0.0) {
        // A transition can add one picture at the end.
        a.extend(["-t".into(), format!("{end:.3}")]);
    }
    a.extend(marks);
    title(job, &mut a);
    if matches!(to, "mp4" | "mov" | "m4v") {
        a.extend(strings(&["-movflags", "+faststart"]));
    }
    let _script = shorten(&mut a);
    let _pipes = rewinds.into_iter().map(rewind::Rewind::start).collect::<Res<Vec<_>>>()?;
    run(job, end, &a, &out)?;
    let why = if !alike && plain { ", because the files differ" } else { "" };
    Ok(Some(format!("Encoded again at quality {quality} and {w}x{h}{why}")))
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    #[test]
    fn parts_of_time() {
        assert_eq!(time_part("", 60.0), Ok((0.0, 60.0)));
        assert_eq!(time_part("0:05-1:20", 100.0), Ok((5.0, 80.0)));
        assert_eq!(time_part("5,5-", 60.0), Ok((5.5, 60.0)));
        assert_eq!(time_part("-90", 60.0), Ok((0.0, 60.0)));
        for bad in ["5", "9-3", "61-", "a-b"] {
            assert!(time_part(bad, 60.0).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_picture_with_its_own_size_and_place() {
        // As large as the frame, half as large, and twice as large at each end.
        assert_eq!(placed(100.0, 100, 50), (0.0, 1.0, 0, 100));
        assert_eq!(placed(50.0, 100, 0), (0.0, 1.0, 26, 50));
        assert_eq!(placed(50.0, 100, 100), (0.0, 1.0, 50, 50));
        assert_eq!(placed(200.0, 100, 0), (0.25, 0.5, 0, 100));
        assert_eq!(placed(200.0, 100, 100), (0.0, 0.5, 0, 100));
        assert_eq!(placed(200.0, 100, -100), (0.5, 0.5, 0, 100));
    }

    #[test]
    fn frames() {
        let sizes = [(640, 360), (1920, 1080), (719, 1279)];
        assert_eq!(frame_size(&sizes, 0, 0), (640, 360));
        assert_eq!(frame_size(&sizes, 1, 0), (1920, 1080));
        assert_eq!(frame_size(&sizes, 3, 0), (1920, 1080));
        assert_eq!(frame_size(&sizes, 2, 2), (720, 1280));
        assert_eq!(frame_size(&sizes[2..], 0, 0), (720, 1280));
        assert_eq!(frame_size(&sizes, 0, 3), (360, 360));
        assert_eq!(frame_size(&sizes, 5, 0), (640, 360));
        assert_eq!(frame_size(&sizes, 6, 0), (256, 144));
        assert_eq!(frame_size(&sizes, 11, 1), (2560, 1440));
        assert_eq!(frame_size(&sizes, 3, 5), (2520, 1080));
        assert_eq!(frame_size(&sizes, 3, 11), (1080, 1620));
    }

    #[test]
    fn playback_starts_inside_the_merge() {
        let clips = [10.0, 8.0, 6.0].map(Clip::of);
        let starts = [0.0, 9.0, 16.0];
        let over = [1.0, 1.0];
        assert_eq!(live(&clips, &starts, 0.0), [(0, 0.0), (1, 0.0), (2, 0.0)]);
        assert_eq!(live(&clips, &starts, 8.0), [(0, 8.0), (1, 0.0), (2, 0.0)]);
        // Inside a transition, the film starts with it and drops what is over.
        assert_eq!(run_up(&starts, &over, 9.5), (9.0, 0.5));
        assert_eq!([8.0, 9.0, 10.0].map(|t| run_up(&starts, &over, t)), [(8.0, 0.0), (9.0, 0.0), (10.0, 0.0)]);
        assert_eq!(live(&clips, &starts, 9.0), [(0, 9.0), (1, 0.0), (2, 0.0)]);
        assert_eq!(live(&clips, &starts, 10.0), [(1, 1.0), (2, 0.0)]);
        // With silence between them, the first one is over and the second one has not begun.
        assert_eq!(live(&clips[..2], &[0.0, 12.0], 11.0), [(1, 0.0)]);
        assert_eq!(run_up(&[0.0, 12.0], &[-2.0], 11.0), (11.0, 0.0));
        assert_eq!(small_size((1920, 1080), 640), (640, 360));
        assert_eq!(small_size((101, 51), 640), (102, 52));
    }

    #[test]
    fn frame_rates_come_from_the_videos() {
        let rate = |choice| chosen_fps([25.0, 60.0, 24.0, 0.0].into_iter(), choice);
        assert_eq!([0, 4, 10, 3, 5].map(rate), [25.0, 60.0, 24.0, 60.0, 10.0]);
    }

    #[test]
    fn overlaps_shorten_the_file() {
        let clips = [10.0, 1.0, 8.0].map(Clip::of);
        let over = [0.5, 0.5];
        assert_eq!(timeline(&clips, &over), (vec![0.0, 9.5, 10.0], 18.0));
        let shares = Shares { starts: &[0.0, 9.5, 10.0], clips: &clips, over: &over };
        assert_eq!(shares.at(9.75).iter().map(|s| (s.0, s.2)).collect::<Vec<_>>(), [(0, 0.5), (1, 0.5)]);
    }

    #[test]
    fn parts_of_a_file_share_an_input() {
        let part = |path: &str, part: &str| Item { path: path.into(), part: part.into(), ..Default::default() };
        let mut items = vec![part("a", "0-2"), part("a", "3-4"), part("a", "4-6"), part("b", "0-1"), part("a", "1-2")];
        items[2].touch.fall = 5;
        let clips: Vec<Clip> = [(0.0, 2.0), (3.0, 1.0), (4.0, 2.0), (0.0, 1.0), (1.0, 1.0)].map(|(start, len)| Clip { start, ..Clip::of(len) }).into();
        let all = blocks(&items, &clips, &[0.0; 4]);
        assert_eq!(all.iter().map(|b| (b.first, b.last, b.clip.len)).collect::<Vec<_>>(), [(0, 2, 5.0), (3, 3, 1.0), (4, 4, 1.0)]);
        assert_eq!((all[0].picks.clone(), all[0].picks(2.5)), (vec![(0.0, 2.0), (3.0, 3.0)], vec![(3.5, 2.5)]));
        assert!(picks_filter(&all[0].picks, 10.0).contains("between(n,0,19)+between(n,30,59)"));
        let many: Vec<String> = (0..280).map(|i| i.to_string()).collect();
        assert!(sum(&many).split(['(', ')']).all(|row| row.matches('+').count() < 100));
        // A transition or another speed needs an input of its own.
        assert_eq!(blocks(&items, &clips, &[1.0, 0.0, 0.0, 0.0])[0].last, 0);
        items[1].touch.speed = 200;
        assert_eq!(blocks(&items, &clips, &[0.0; 4]).len(), 5);
    }

    #[test]
    fn transitions_keep_the_cuts_in_place() {
        // Each pair of clips has its own transition, or none. The second clip starts at 0.3 seconds of its file.
        let item = |tenths| Item { join: (tenths > 0).then(|| Join { tenths, ..Default::default() }), ..Default::default() };
        let items = [item(10), item(0), item(20), item(0)];
        let mut clips = [4.0, 4.0, 1.0, 6.0].map(Clip::of);
        clips[1].start = 0.3;
        let over = widen(&mut clips, &items);
        assert_eq!(over, [1.0, 0.0, 1.0]);
        let (starts, end) = timeline(&clips, &over);
        assert_eq!((starts.clone(), cuts(&starts, &clips), end), (vec![0.0, 3.5, 8.0, 8.5], vec![0.0, 4.0, 8.0, 9.0], 15.0));
        // What the user cut away before its start does not show.
        assert_eq!((clips[1].start, clips[1].wait, clips[1].len, clips[0].rest, clips[0].reads()), (0.3, 0.5, 4.5, 0.5, 4.0));
        // Both parts of a split go on over the cut.
        let mut clips = [Clip::of(4.0), Clip { start: 4.0, ..Clip::of(3.0) }];
        widen(&mut clips, &items[..2]);
        assert_eq!((clips[0].rest, clips[0].reads(), clips[1].start, clips[1].wait), (0.0, 4.5, 3.5, 0.0));
    }
}
