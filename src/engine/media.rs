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

#[derive(Debug, Default)]
struct Probe {
    seconds: f64,
    streams: Vec<Stream>,
    /// Streams that no target can hold, such as camera telemetry.
    other: usize,
}

fn probe(job: &Job) -> Res<Probe> {
    let ffmpeg = process::ffmpeg().ok_or("FFmpeg is missing")?;
    // FFmpeg prints the stream list and then exits with an error, because there is no output file.
    let out = process::command(ffmpeg)
        .arg("-hide_banner")
        .args(input(job.src))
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
        let Some(rest) = line.strip_prefix("Stream #0:") else { continue };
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

fn clock(t: &str) -> f64 {
    t.trim().split(':').try_fold(0.0, |sum, part| part.parse::<f64>().map(|v| sum * 60.0 + v)).unwrap_or(0.0)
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

pub fn convert(job: &Job) -> Res<Option<String>> {
    let p = probe(job)?;
    match job.to.family {
        Family::Video => video(job, &p),
        Family::Audio => audio(job, &p),
        Family::Image => {
            let mut a = input(job.src);
            a.extend(strings(&["-an", "-filter_complex", VIDEO_TO_GIF, "-loop", "0"]));
            run(job, p.seconds, &a, &job.out()).map(|_| None)
        }
        _ => run(job, p.seconds, &input(job.src), &job.out()).map(|_| None),
    }
}

// GIF delays are whole hundredths of a second, so 25 fps is exact and 30 fps is not.
const VIDEO_TO_GIF: &str =
    "fps=25,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a:diff_mode=rectangle";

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

/// The encoder and its options, as `name, option, value, option, value`. All of them aim at no visible difference.
fn video_encoder(container: &str, line: &str) -> Vec<&'static str> {
    let deep = ["p10", "p12", "p16", "p010"].iter().any(|t| line.contains(t));
    let mut v = match container {
        "webm" => {
            let pix = match (deep, line.contains("yuva") || line.contains("bgra") || line.contains("rgba")) {
                (true, _) => "yuv420p10le",
                (_, true) => "yuva420p",
                _ => "yuv420p",
            };
            vec![
                "libvpx-vp9", "-crf", "12", "-b", "0", "-deadline", "good", "-cpu-used", "4", "-row-mt", "1",
                "-tile-columns", "2", "-pix_fmt", pix,
            ]
        }
        "wmv" => vec!["wmv2", "-q", "2", "-pix_fmt", "yuv420p"],
        "mpg" => {
            let standard = ["23.98", "24", "25", "29.97", "30", "50", "59.94", "60"];
            let mut v = vec!["mpeg2video", "-q", "2", "-maxrate", "80M", "-bufsize", "16M", "-pix_fmt", "yuv420p"];
            if !standard.iter().any(|s| line.contains(&format!(" {s} fps"))) {
                v.extend(["-r", "30"]);
            }
            v
        }
        "ogv" => vec!["libtheora", "-q", "10", "-pix_fmt", "yuv420p"],
        "avi" => vec!["libx264", "-crf", "12", "-preset", "fast", "-bf", "0", "-pix_fmt", "yuv420p"],
        // Players support 10-bit HEVC but not 10-bit H.264.
        "mp4" | "mov" | "m4v" | "ts" if deep => {
            vec!["libx265", "-crf", "12", "-preset", "fast", "-x265-params", "log-level=error", "-pix_fmt", "yuv420p10le"]
        }
        _ => vec!["libx264", "-crf", "12", "-preset", "fast", "-pix_fmt", "yuv420p"],
    };
    v.extend(["-filter", PAD_EVEN]);
    v
}

fn is_lossless_audio(codec: &str) -> bool {
    codec.starts_with("pcm_") || matches!(codec, "flac" | "alac" | "wavpack" | "ape" | "tta" | "truehd" | "wmalossless")
}

fn audio_encoder(container: &str, codec: &str) -> Vec<&'static str> {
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
fn push_codec(a: &mut Vec<String>, n: usize, codec: &[&str]) {
    a.extend([format!("-c:{n}"), codec[0].to_string()]);
    for pair in codec[1..].chunks(2) {
        a.extend([format!("{}:{n}", pair[0]), pair[1].to_string()]);
    }
}

fn video(job: &Job, p: &Probe) -> Res<Option<String>> {
    let to = job.to.id;
    if !p.streams.iter().any(|s| s.kind == Kind::Video) {
        return Err("The file has no video".into());
    }
    let (mut args, mut encoded, dropped) = video_plan(job.src, to, p, &[Kind::Video, Kind::Audio]);
    let mut result = run(job, p.seconds, &args, &job.out());
    // Some streams are valid for the container but still rejected, so encode one more kind each time.
    for copy in [&[Kind::Audio][..], &[]] {
        if result.is_ok() {
            break;
        }
        job.check()?;
        let (next, names, _) = video_plan(job.src, to, p, copy);
        if next != args {
            (args, encoded) = (next, names);
            result = run(job, p.seconds, &args, &job.out());
        }
    }
    result?;
    let mut note = match encoded.as_slice() {
        [] => "Streams copied, no quality loss".to_string(),
        list => format!("Re-encoded {}, high quality", list.join(" and ")),
    };
    if dropped {
        note += ". Extra tracks left out";
    }
    Ok(Some(note))
}

/// Builds the FFmpeg arguments. `copy` lists the kinds of streams that may be copied.
/// Returns them with the kinds of streams that lose data, and whether a track is left out.
fn video_plan(src: &Path, to: &str, p: &Probe, copy: &[Kind]) -> (Vec<String>, Vec<&'static str>, bool) {
    let mut a = input(src);
    let (mut n, mut encoded, mut dropped) = (0, vec![], p.other > 0);
    let mp4_like = matches!(to, "mp4" | "mov" | "m4v");
    for s in &p.streams {
        let text = matches!(s.codec.as_str(), "subrip" | "srt" | "ass" | "ssa" | "mov_text" | "webvtt" | "text");
        let codec = match s.kind {
            Kind::Video | Kind::Audio if copy.contains(&s.kind) && can_copy(s.kind, &s.codec, to) => vec!["copy"],
            Kind::Video => {
                encoded.push("video");
                video_encoder(to, &s.line)
            }
            Kind::Audio => {
                let e = audio_encoder(to, &s.codec);
                if e[0] != "alac" {
                    encoded.push("audio");
                }
                e
            }
            Kind::Subtitle if to == "mkv" => vec![if s.codec == "mov_text" { "srt" } else { "copy" }],
            Kind::Subtitle if mp4_like && text => vec!["mov_text"],
            Kind::Subtitle if to == "webm" && text => vec!["webvtt"],
            Kind::Cover if mp4_like => vec!["copy"],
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
    let float_pcm = matches!(from, "pcm_f32le" | "pcm_f64le" | "pcm_f32be" | "pcm_f64be");
    let copy = match to {
        "m4a" => matches!(from, "aac" | "alac"),
        "ogg" => from == "vorbis",
        "wma" => matches!(from, "wmav2" | "wmapro" | "wmalossless"),
        "aac" | "mp3" | "flac" | "opus" => from == to,
        _ => false,
    };
    let codec = match (to, depth(&s.line)) {
        _ if copy => vec!["copy"],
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
        _ => audio_encoder(to, from),
    };
    let mut a = input(job.src);
    a.extend(["-map".into(), format!("0:{}", s.index)]);
    push_codec(&mut a, 0, &codec);
    let cover = p.streams.iter().find(|s| s.kind == Kind::Cover && matches!(s.codec.as_str(), "mjpeg" | "png"));
    if let Some(c) = cover.filter(|_| matches!(to, "mp3" | "flac" | "m4a") && !job.settings.on(crate::settings::Flag::Strip)) {
        a.extend(["-map".into(), format!("0:{}", c.index)]);
        push_codec(&mut a, 1, &["copy", "-disposition", "attached_pic"]);
    }
    match to {
        // Files over 4 GB need the RF64 header.
        "wav" => a.extend(strings(&["-rf64", "auto"])),
        "mp3" => a.extend(strings(&["-id3v2_version", "3"])),
        "wma" if !copy && sample_rate(&s.line) > 48000 => a.extend(strings(&["-ar", "48000"])),
        _ => {}
    }
    run(job, p.seconds, &a, &job.out())?;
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
    let mut a = input(job.src);
    a.extend(match job.to.id {
        "png" => strings(&["-f", "apng", "-plays", "0"]),
        "webp" => strings(&["-c:v", "libwebp_anim", "-lossless", "1", "-loop", "0", "-pix_fmt", "bgra"]),
        "gif" => strings(&[
            "-filter_complex",
            "split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1:dither=none",
            "-loop",
            "0",
        ]),
        _ => {
            let mut v = strings(&["-filter_complex", AVIF_SPLIT, "-map", "[c]", "-map", "[a]"]);
            v.extend(strings(AVIF_LOSSLESS));
            v
        }
    });
    a.extend(strings(&["-fps_mode", "passthrough"]));
    run(job, p.seconds, &a, &job.out())?;
    Ok(Some("Animation kept".into()))
}

/// AVIF stores transparency as a second, gray stream.
const AVIF_SPLIT: &str = "[0:v]format=gbrap,split[x][y];[x]format=gbrp[c];[y]alphaextract,format=gray,setparams=colorspace=smpte170m:range=pc[a]";
const AVIF_LOSSLESS: &[&str] = &["-c:v", "libaom-av1", "-aom-params", "lossless=1", "-cpu-used", "6", "-row-mt", "1"];

/// Encodes one PNG as lossless AVIF.
pub fn still_avif(job: &Job, png: &Path, has_alpha: bool, out: &Path) -> Res<()> {
    let mut a = input(png);
    if has_alpha {
        a.extend(strings(&["-filter_complex", AVIF_SPLIT, "-map", "[c]", "-map", "[a]"]));
    } else {
        a.extend(strings(&["-vf", "format=gbrp"]));
    }
    a.extend(strings(AVIF_LOSSLESS));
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
        let p = parse_probe("Stream #0:0: Video: h264 (High), yuv420p, 2x2, 25 fps\nStream #0:1: Audio: pcm_s16le, 8000 Hz, s16\n");
        let (args, encoded, _) = video_plan(Path::new("a.mkv"), "mp4", &p, &[Kind::Video, Kind::Audio]);
        let line = args.join(" ");
        assert!(line.contains("-c:0 copy") && line.contains("-c:1 alac"), "{line}");
        assert!(encoded.is_empty());
    }
}
