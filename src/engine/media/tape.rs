//! Joins sounds: their parts, volumes, tones, effects and transitions. The preview, the player and the merge
//! all build their sound here, so that they are the same.

use super::*;
use crate::engine::effects;
use crate::engine::merge::{BLENDS, DIP, EVEN, OVERLAPS, PLAIN, SILENCE, TONES};
use std::ops::Range;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::Ordering;

/// Loudness values for each second of a file.
pub const FINE: usize = 200;
/// The highest value and the mean strength of each short moment, from 0 to 1.
pub type Wave = Arc<Vec<[f32; 2]>>;

/// The loudness of a file. The timeline, the preview and the player share it, so FFmpeg reads each file once.
pub fn wave(path: &Path) -> Option<Wave> {
    type Slot = Arc<OnceLock<Option<Wave>>>;
    static KNOWN: Mutex<Vec<((PathBuf, Option<SystemTime>), Slot)>> = Mutex::new(vec![]);
    const MOST: usize = 100;
    let key = (path.to_path_buf(), path.metadata().and_then(|m| m.modified()).ok());
    let slot = {
        let mut all = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        match all.iter().find(|k| k.0 == key) {
            Some(found) => found.1.clone(),
            None => {
                if all.len() >= MOST {
                    all.remove(0);
                }
                all.push((key, Slot::default()));
                all.last().unwrap().1.clone()
            }
        }
    };
    slot.get_or_init(|| read_wave(path).map(Arc::new)).clone()
}

fn read_wave(path: &Path) -> Option<Vec<[f32; 2]>> {
    const RATE: usize = 8000;
    let mut cmd = process::command(process::ffmpeg()?);
    cmd.args(["-v", "error"]).args(input(path));
    cmd.args(["-map", "0:a:0", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"]);
    let bytes = process::output(&mut cmd)?.0;
    let part = |b: &[u8]| {
        let (mut most, mut sum, mut count) = (0.0f32, 0.0f32, 0.0f32);
        for v in b.as_chunks::<2>().0 {
            let v = i16::from_le_bytes(*v) as f32 / 32768.0;
            (most, sum, count) = (most.max(v.abs()), sum + v * v, count + 1.0);
        }
        [most, (sum / count.max(1.0)).sqrt()]
    };
    (!bytes.is_empty()).then(|| bytes.chunks(RATE / FINE * 2).map(part).collect())
}

/// The highest value and the mean strength between two seconds of a file.
pub fn loud_between(all: &[[f32; 2]], from: f64, to: f64) -> [f32; 2] {
    let at = |t: f64| ((t.max(0.0) * FINE as f64) as usize).min(all.len());
    let part = &all[at(from).min(all.len().saturating_sub(1))..at(to).max(at(from) + 1).min(all.len())];
    let sum: f32 = part.iter().map(|p| p[1] * p[1]).sum();
    [part.iter().fold(0.0, |a, p| a.max(p[0])), (sum / part.len().max(1) as f32).sqrt()]
}

/// The quiet places of a file between two seconds: at least `least` long and below a share of the usual loudness.
/// Some of the silence stays at both ends of each, so that words do not lose their start.
pub fn pauses(all: &[[f32; 2]], from: f64, to: f64, least: f64) -> Vec<(f64, f64)> {
    const KEEP: f64 = 0.12;
    let at = |t: f64| ((t.max(0.0) * FINE as f64) as usize).min(all.len());
    let part = &all[at(from)..at(to).max(at(from))];
    if part.is_empty() {
        return vec![];
    }
    // The loud parts are what the listener wants to hear. The quiet ones are 26 decibels below them.
    let mut sorted: Vec<f32> = part.iter().map(|p| p[1]).collect();
    sorted.sort_by(f32::total_cmp);
    let limit = (sorted[sorted.len() * 9 / 10] * 0.05).max(0.0012);
    let (mut found, mut start) = (vec![], None);
    for i in 0..=part.len() {
        let quiet = part.get(i).is_some_and(|p| p[1] < limit);
        match start {
            None if quiet => start = Some(i),
            Some(s) if !quiet => {
                let (a, b) = (from + s as f64 / FINE as f64, if i == part.len() { to } else { from + i as f64 / FINE as f64 });
                // A short sound inside a pause is a click or a breath, not a word.
                found.push((a, b));
                start = None;
            }
            _ => {}
        }
    }
    let mut all: Vec<(f64, f64)> = vec![];
    for (a, b) in found {
        match all.last_mut() {
            Some(last) if a - last.1 < 0.04 => last.1 = b,
            _ => all.push((a, b)),
        }
    }
    let inner = |(a, b): (f64, f64)| (if a <= from + 1e-6 { a } else { a + KEEP }, if b >= to - 1e-6 { b } else { b - KEEP });
    all.into_iter().filter(|p| p.1 - p.0 >= least).map(inner).filter(|p| p.1 - p.0 > 0.05).collect()
}

/// True if a sound goes on where the one before it stops in the same file.
fn goes_on(a: &Item, b: &Item) -> bool {
    let ((a0, a1), (b0, b1)) = (a.part.split_once('-').unwrap_or_default(), b.part.split_once('-').unwrap_or_default());
    let meets = |a: &str, b: &str| !a.trim().is_empty() && a.trim() == b.trim();
    a.path == b.path && a.touch.back == b.touch.back && if a.touch.back { meets(a0, b1) } else { meets(a1, b0) }
}

/// The transitions between the items. One without a choice follows the option for all files. The parts of a file
/// that go on from each other have none, so a split changes nothing.
pub fn blends(items: &[Item], s: &Settings) -> Vec<Option<Join>> {
    let tenths = (s.seconds(Num::MergeSoundCross) * 10.0).round() as i32;
    let usual = match s.num(Num::MergeSoundJoin) {
        1 => Some(Join { kind: 0, way: 0, tenths }),
        2 => Some(Join { kind: SILENCE, way: 0, tenths }),
        _ => None,
    };
    let one = |w: &[Item]| match w[0].join {
        Some(join) if join.kind == PLAIN => None,
        Some(join) => Some(join),
        None if goes_on(&w[0], &w[1]) => None,
        None => usual,
    };
    items.windows(2).map(one).collect()
}

/// What a sound has for the transitions at its ends, in seconds of the new file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Room {
    pub len: f64,
    /// What its file has before and after the part that plays. `keep_cut` leaves only what may sound.
    pub before: f64,
    pub after: f64,
}

/// Takes away the room that would bring back what the user cut away. The parts of a split keep theirs, as far as
/// the part on the other side goes.
pub fn keep_cut(items: &[Item], rooms: &mut [Room]) {
    let speed = |i: usize| items[i].touch.speed.clamp(SPEEDS.0, SPEEDS.1) as f64 / 100.0;
    for i in 0..rooms.len() {
        let other = |k: usize| rooms[k].len * speed(k) / speed(i);
        let before = if i > 0 && goes_on(&items[i - 1], &items[i]) { other(i - 1) } else { 0.0 };
        let after = if i + 1 < rooms.len() && goes_on(&items[i], &items[i + 1]) { other(i + 1) } else { 0.0 };
        let room = &mut rooms[i];
        (room.before, room.after) = (room.before.min(before), room.after.min(after));
    }
}

/// A transition with the cut in its middle. While both sounds play, each one goes on over the cut with the room
/// that it has. Without room, a sound ends that much earlier.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cross {
    /// The seconds on each side of the cut.
    pub half: f64,
    /// What the first sound loses at its end, and the second one at its start.
    pub loss: [f64; 2],
    /// The silence between both sounds.
    pub gap: f64,
}

/// The longest half of a transition. Another one can follow at the other end, so a sound gives at most half of itself.
fn half_most(len: f64, rest: f64) -> f64 {
    (len / 2.0).min((len / 2.0 + rest) / 2.0)
}

/// The longest transition of this kind between two sounds, in seconds.
pub fn longest(kind: usize, a: &Room, b: &Room) -> f64 {
    match kind {
        k if k < OVERLAPS => 2.0 * half_most(a.len, a.after).min(half_most(b.len, b.before)),
        DIP => a.len.min(b.len),
        _ => f64::INFINITY,
    }
}

pub fn cross(join: Option<Join>, a: &Room, b: &Room) -> Cross {
    let Some(join) = join.filter(|j| j.kind != PLAIN) else { return Cross::default() };
    let long = (join.tenths.max(1) as f64 / 10.0).min(longest(join.kind, a, b));
    match join.kind {
        SILENCE => Cross { gap: long, ..Default::default() },
        DIP => Cross { half: long / 2.0, ..Default::default() },
        _ => Cross { half: long / 2.0, loss: [(long / 2.0 - a.after).max(0.0), (long / 2.0 - b.before).max(0.0)], gap: 0.0 },
    }
}

/// The transitions between all sounds.
pub fn crosses(joins: impl Iterator<Item = Option<Join>>, rooms: &[Room]) -> Vec<Cross> {
    rooms.windows(2).zip(joins).map(|(w, j)| cross(j, &w[0], &w[1])).collect()
}

/// What the transitions at both ends of a sound take from it.
pub fn losses(all: &[Cross], i: usize) -> [f64; 2] {
    [if i > 0 { all[i - 1].loss[1] } else { 0.0 }, all.get(i).map_or(0.0, |c| c.loss[0])]
}

/// The start, the end and the change of the volume in decibels that the options give a whole file.
pub type Ear = (f64, f64, f64);

/// Hears the files that need it. Without an option for that, a file starts at 0 and ends at its length.
fn ears(items: &[Item], s: &Settings, cancel: &AtomicBool, seconds: impl Fn(&Path) -> Res<f64>) -> Res<HashMap<PathBuf, Ear>> {
    let (level, trim) = (s.on(Flag::MergeLevel), s.on(Flag::MergeTrim));
    let mut all = HashMap::new();
    for item in items {
        if all.contains_key(&item.path) {
            continue;
        }
        let mut clip = Clip::of(seconds(&item.path)?);
        if level || trim {
            heard(&Item { path: item.path.clone(), ..Default::default() }, &mut clip, level, trim, s, cancel)?;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(crate::engine::CANCELLED.into());
        }
        all.insert(item.path.clone(), (clip.start, clip.start + clip.len, clip.gain));
    }
    Ok(all)
}

/// The sounds of the new file with the times of all of them.
struct Mix<'a> {
    items: &'a [Item],
    clips: Vec<Clip>,
    joins: Vec<Option<Join>>,
    cross: Vec<Cross>,
    /// The seconds that two sounds play together. Silence between them counts below zero.
    over: Vec<f64>,
    starts: Vec<f64>,
    end: f64,
}

impl Mix<'_> {
    fn new<'a>(items: &'a [Item], s: &Settings, ears: &HashMap<PathBuf, Ear>) -> Res<Mix<'a>> {
        let mut rooms = vec![];
        let one = |item: &Item| {
            let (first, last, gain) = ears[&item.path];
            let (a, b) = time_part(&item.part, last.max(0.1)).map_err(|e| format!("{}: {e}", item.name()))?;
            // Only the silence at the ends of the file goes away, not what the user chose inside it.
            let start = if a <= 0.0 && first < b - 0.1 { first } else { a };
            let speed = item.touch.speed.clamp(SPEEDS.0, SPEEDS.1) as f64 / 100.0;
            let (rise, fall) = (item.touch.rise.max(0) as f64 / 10.0, item.touch.fall.max(0) as f64 / 10.0);
            let (low, high) = ((start - first).max(0.0) / speed, (last - b).max(0.0) / speed);
            let (before, after) = if item.touch.back { (high, low) } else { (low, high) };
            rooms.push(Room { len: (b - start) / speed, before, after });
            Ok(Clip { start, gain, speed, loud: item.touch.gain(), rise, fall, ..Clip::of((b - start) / speed) })
        };
        let mut clips = items.iter().map(one).collect::<Res<Vec<Clip>>>()?;
        let mut joins = blends(items, s);
        for (join, w) in joins.iter_mut().zip(items.windows(2)) {
            // The same sound on both sides stays as loud as it is.
            if let Some(join) = join.as_mut().filter(|j| j.kind < OVERLAPS)
                && goes_on(&w[0], &w[1])
                && (w[0].touch.speed, w[0].touch.pitch) == (w[1].touch.speed, w[1].touch.pitch)
            {
                join.kind = EVEN;
            }
        }
        keep_cut(items, &mut rooms);
        let cross = crosses(joins.iter().copied(), &rooms);
        let shared = |i: usize| if joins[i].is_some_and(|j| j.kind < OVERLAPS) { cross[i].half } else { 0.0 };
        for (i, clip) in clips.iter_mut().enumerate() {
            let [lost, end] = losses(&cross, i);
            (clip.head, clip.tail) = (if i > 0 { shared(i - 1) } else { 0.0 }, if i < cross.len() { shared(i) } else { 0.0 });
            // The seconds that both ends add to the part, and the ones that they take from it.
            let (more, rest) = (clip.head - lost, clip.tail - end);
            clip.start = (clip.start - if items[i].touch.back { rest } else { more } * clip.speed).max(0.0);
            clip.len += more + rest;
            // The sound ends before its file does, also because of the silence there.
            clip.cut = clip.start + clip.len * clip.speed < ears[&items[i].path].1 - 0.02 || s.on(Flag::MergeTrim);
        }
        let over: Vec<f64> = (0..cross.len()).map(|i| shared(i) * 2.0 - cross[i].gap).collect();
        let (starts, end) = timeline(&clips, &over);
        Ok(Mix { items, clips, joins, cross, over, starts, end })
    }

    /// Where the sounds start in the new file, without what a transition adds before that.
    fn places(&self) -> Vec<f64> {
        cuts(&self.starts, &self.clips)
    }

    /// The transitions at both ends of a sound, with their lengths.
    fn sides(&self, i: usize) -> [(Option<Join>, f64); 2] {
        let side = |i: usize| (self.joins[i], self.cross[i].half * 2.0);
        [if i > 0 { side(i - 1) } else { (None, 0.0) }, if i < self.joins.len() { side(i) } else { (None, 0.0) }]
    }

    /// Groups of sounds for one FFmpeg each, because a command and its files have a limit. Sounds that play
    /// together stay together.
    fn runs(&self, first: usize) -> Vec<Range<usize>> {
        const MOST: usize = 16;
        let (mut all, mut from) = (vec![], first);
        for i in first..self.clips.len() {
            if i + 1 == self.clips.len() || i + 1 - from >= MOST && self.over[i] <= 0.0 {
                all.push(from..i + 1);
                from = i + 1;
            }
        }
        all
    }

    /// The input files of a run and the filters that join it into `[m]`. The first sound starts `skip` seconds late.
    fn graph(&self, run: Range<usize>, skip: f64, rate: u32, layout: &str) -> (Vec<String>, String) {
        let (mut inputs, mut graph) = (vec![], String::new());
        let n = run.len();
        for (k, i) in run.clone().enumerate() {
            let (clip, touch) = (&self.clips[i], &self.items[i].touch);
            let skip = if k == 0 { skip } else { 0.0 };
            let left = (clip.len - skip) * clip.speed;
            let from = if touch.back { clip.start } else { clip.start + skip * clip.speed };
            // Each file starts at least half a second early, where decoders and filters warm up. A whole second
            // is a whole number of samples, so that the parts of a file fit together without a gap.
            let early = (from - 0.5).max(0.0).floor();
            inputs.extend(["-ss".into(), format!("{early:.0}")]);
            // To the end of the file its length does not matter, which is not exact for every format.
            let open = !clip.cut && !touch.back;
            if !open {
                inputs.extend(["-t".into(), format!("{:.3}", from - early + left + 0.1)]);
            }
            inputs.extend(input(&self.items[i].path));
            let sample = |t: f64| (t * rate as f64).round() as u64;
            let (a, b) = (sample(from - early), sample(from - early + left));
            let last = if open && self.over.get(i).is_none_or(|o| *o == 0.0) && clip.speed == 1.0 && touch.pitch == 0 { String::new() } else { format!(":end_sample={b}") };
            graph += &format!("[{k}:a:0]aresample={rate}:async=1:first_pts=0,{}atrim=start_sample={a}{last},asetpts=PTS-STARTPTS,", clean(touch));
            if touch.back {
                graph += "areverse,";
            }
            graph += &toned(touch, clip, rate, layout, skip, &format!("a{k}"));
            if !last.is_empty() {
                let long = if clip.speed == 1.0 && touch.pitch == 0 { b - a } else { sample(clip.len - skip) };
                graph += &format!(",apad=whole_len={long},atrim=end_sample={long}");
            }
            for fade in self.fades(i) {
                graph += &format!(",{}", shifted(true, skip, &fade));
            }
            if self.over.get(i).is_some_and(|o| *o < 0.0) {
                graph += &format!(",apad=pad_dur={:.3}", -self.over[i]);
            }
            graph += &format!("[a{k}];");
        }
        let mixes = run.clone().take(n - 1).any(|i| self.over[i] > 0.0);
        if n == 1 {
            graph += "[a0]anull[m]";
        } else if !mixes {
            graph += &(0..n).map(|k| format!("[a{k}]")).collect::<String>();
            graph += &format!("concat=n={n}:v=0:a=1[m]");
        } else {
            for k in 1..n {
                let i = run.start + k - 1;
                let before = if k == 1 { "a0".to_string() } else { format!("x{}", k - 1) };
                let filter = match self.joins[i].filter(|_| self.over[i] > 0.0) {
                    Some(join) => format!("acrossfade=d={:.3}:c1={}:c2={}", self.over[i], BLENDS[join.kind].1, BLENDS[join.kind].2),
                    None => "concat=n=2:v=0:a=1".into(),
                };
                graph += &format!("[{before}][a{k}]{filter}[{}]", if k == n - 1 { "m".into() } else { format!("x{k};") }.trim_end_matches(';'));
                if k < n - 1 {
                    graph.push(';');
                }
            }
        }
        (inputs, graph)
    }

    /// The fades of a sound: the ones of the user and the ones of a dip at both ends.
    fn fades(&self, i: usize) -> Vec<String> {
        let (clip, [before, after]) = (&self.clips[i], self.sides(i));
        let mut all = clip.swell();
        let dip = |side: (Option<Join>, f64)| if side.0.is_some_and(|j| j.kind == DIP) { side.1 / 2.0 } else { 0.0 };
        let (a, b) = (dip(before), dip(after));
        if a > 0.0 {
            all.push(format!("afade=t=in:d={a:.3}:curve=qsin"));
        }
        if b > 0.0 {
            all.push(format!("afade=t=out:st={:.3}:d={b:.3}:curve=qsin", clip.len - b));
        }
        // A cut in the middle of a loud sound clicks. Four milliseconds are enough against it.
        const SOFT: f64 = 0.004;
        let inside = |second: f64| second > 0.02;
        let (begins, stops) = if self.items[i].touch.back { (clip.cut, inside(clip.start)) } else { (inside(clip.start), clip.cut) };
        let flows = |i: usize| goes_on(&self.items[i], &self.items[i + 1]);
        if clip.len > 0.1 {
            if begins && before.1 <= 0.0 && !(i > 0 && flows(i - 1)) {
                all.push(format!("afade=t=in:d={SOFT}"));
            }
            if stops && after.1 <= 0.0 && !(i + 1 < self.clips.len() && flows(i)) {
                all.push(format!("afade=t=out:st={:.4}:d={SOFT}", clip.len - SOFT));
            }
        }
        all
    }

    /// True if something can be louder than the files, so that a limiter must stop the peaks.
    fn loud(&self) -> bool {
        self.over.iter().any(|o| *o > 0.0) || self.items.iter().any(|i| louder(&i.touch))
    }

    /// The filters behind the join of all sounds, from the second `from` on.
    fn ends(&self, s: &Settings, from: f64) -> String {
        let d = s.seconds(Num::MergeFade).min(self.end / 2.0);
        let mut f = String::new();
        if d > 0.0 {
            f += ",";
            f += &shifted(true, from, &format!("afade=t=in:d={d:.3},afade=t=out:st={:.3}:d={d:.3}", self.end - d));
        }
        if self.loud() {
            f += ",alimiter=limit=0.98:level=0:latency=1";
        }
        f
    }
}

/// True if the changes can make a sound louder than its file.
pub fn louder(touch: &Touch) -> bool {
    touch.effect.kind > 0 || TONES.iter().any(|t| (t.2)(touch) > 0)
}

/// The filters for everything that the user changed on a sound, except its place and its fades.
/// `tag` makes the names inside the graph unique.
pub(super) fn changed(touch: &Touch, clip: &Clip, rate: u32, layout: &str, skip: f64, tag: &str) -> String {
    clean(touch) + &toned(touch, clip, rate, layout, skip, tag)
}

/// The same after the filter against noise. The sound starts `skip` seconds late.
fn toned(touch: &Touch, clip: &Clip, rate: u32, layout: &str, skip: f64, tag: &str) -> String {
    let pitch = (rate as f64 * 2f64.powf(touch.pitch as f64 / 12.0)).round();
    let mut f = if touch.pitch != 0 { format!("asetrate={pitch:.0},aresample={rate},") } else { String::new() };
    f += &tempo(clip.speed * rate as f64 / pitch);
    f += &voice(touch, rate);
    f += &effects::sound_part(touch.effect, rate, skip, touch.effect.range(clip.head, clip.len - clip.head - clip.tail), tag);
    f += &clip.volume();
    f += &format!("aformat=sample_fmts=fltp:sample_rates={rate}:channel_layouts={layout}");
    if touch.pan != 0 {
        let side = touch.pan as f64 / 100.0;
        f += &format!(",pan=stereo|c0={:.3}*c0|c1={:.3}*c1", (1.0 - side).min(1.0), (1.0 + side).min(1.0));
    }
    f
}

/// The filter against noise. It runs before the cut, so that it knows the noise when the sound starts.
fn clean(touch: &Touch) -> String {
    match touch.clean.clamp(0, 100) {
        0 => String::new(),
        c => format!("afftdn=nr={:.1}:nf=-45:tn=1,", 3.0 + c as f64 * 0.27),
    }
}

/// The filters for the tone and for even loudness.
fn voice(touch: &Touch, rate: u32) -> String {
    let mut f = String::new();
    // No filter may work above what the samples can hold.
    let hertz = |wish: f64| wish.min(rate as f64 * 0.42);
    for (filter, wish, value) in TONES {
        let gain = value(touch).clamp(-TONE, TONE);
        if gain != 0 {
            f += &format!("{filter}=f={:.0}:t=q:w=0.7:g={gain},", hertz(wish));
        }
    }
    if touch.even > 0 {
        let k = touch.even.min(100) as f64 / 100.0;
        // The quiet parts come up by about half of what the loud ones lose.
        let limit = 10f64.powf(-(8.0 + 22.0 * k) / 20.0);
        f += &format!("acompressor=threshold={limit:.4}:ratio={:.2}:attack=12:release=220:knee=6:makeup={:.3},", 1.5 + 4.5 * k, 10f64.powf((2.0 + 10.0 * k) / 20.0));
    }
    f
}

/// The most that a tone changes, in decibels.
pub const TONE: i32 = 12;

/// The strength of one side of a transition, from 0 to 1. `x` goes from the silent end to the loud one.
fn curve(name: &str, x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    match name {
        "nofade" => 1.0,
        "tri" => x,
        _ => (x * std::f64::consts::FRAC_PI_2).sin(),
    }
}

/// How strong a sound is at one of its seconds, with its own fades and the transitions at both ends.
/// Each transition comes with the seconds that it covers. Half of them are over the cut.
pub fn strength(touch: &Touch, [before, after]: [(Option<Join>, f64); 2], own: f64, len: f64) -> f64 {
    let ramp = |now: f64, long: f64| if long > 0.0 { (now / long).clamp(0.0, 1.0) } else { 1.0 };
    let (rise, fall) = ((touch.rise as f64 / 10.0).min(len), (touch.fall as f64 / 10.0).min(len));
    let mut k = ramp(own, rise) * ramp(len - own, fall);
    for (side, now, first) in [(before, own, false), (after, len - own, true)] {
        let Some(join) = side.0 else { continue };
        if join.kind < OVERLAPS && side.1 > 0.0 {
            k *= curve(if first { BLENDS[join.kind].1 } else { BLENDS[join.kind].2 }, now / side.1 + 0.5);
        } else if join.kind == DIP {
            k *= curve("qsin", ramp(now, side.1 / 2.0));
        }
    }
    k
}

/// What the preview of the merged sound shows.
pub struct Heard {
    /// The loudness from 0 to 1, from the start to the end.
    pub loud: Vec<f32>,
    pub seconds: f64,
    pub starts: Vec<f64>,
    pub ears: Vec<(PathBuf, Ear)>,
}

/// Values over the whole length of the preview.
const WIDE: usize = 1200;

/// The length that the preview uses for a file: the one of its samples.
fn known_length(path: &Path) -> Res<f64> {
    let name = || crate::formats::split_name(path).0;
    wave(path).map(|w| w.len() as f64 / FINE as f64).ok_or_else(|| format!("Cannot read {}", name()))
}

pub fn listen_all(items: &[Item], s: &Settings, cancel: &AtomicBool) -> Res<Heard> {
    let ears = ears(items, s, cancel, known_length)?;
    let mix = Mix::new(items, s, &ears)?;
    let waves = items.iter().map(|i| wave(&i.path).ok_or("Cannot read a file")).collect::<Result<Vec<_>, _>>()?;
    let fade = s.seconds(Num::MergeFade).min(mix.end / 2.0);
    let step = mix.end / WIDE as f64;
    let mut loud = vec![0.0f32; WIDE];
    for (i, clip) in mix.clips.iter().enumerate() {
        let touch = &items[i].touch;
        let gain = 10f64.powf(clip.gain / 20.0) * clip.loud;
        let (from, to) = ((mix.starts[i] / step) as usize, ((mix.starts[i] + clip.len) / step).ceil() as usize);
        for (c, most) in loud.iter_mut().enumerate().take(to).skip(from) {
            let t = c as f64 * step;
            let (a, b) = ((t - mix.starts[i]).max(0.0), (t + step - mix.starts[i]).min(clip.len));
            if b <= a {
                continue;
            }
            let second = |own: f64| clip.start + if touch.back { clip.len - own } else { own } * clip.speed;
            let (x, y) = (second(a), second(b));
            let peak = loud_between(&waves[i], x.min(y), x.max(y))[0] as f64 * gain;
            let own = (a + b) / 2.0 - clip.head;
            let dim = if fade > 0.0 { ((t + step / 2.0) / fade).min((mix.end - t - step / 2.0) / fade).clamp(0.0, 1.0) } else { 1.0 };
            *most = most.max((peak * strength(touch, mix.sides(i), own, clip.len - clip.head - clip.tail) * dim).min(1.0) as f32);
        }
    }
    Ok(Heard { loud, seconds: mix.end, starts: mix.places(), ears: ears.into_iter().collect() })
}

/// The merged sound for the player, from the second `from`. Each list of arguments is one FFmpeg, and they play
/// one after the other.
pub fn play(items: &[Item], s: &Settings, from: f64, seconds: f64, cancel: &AtomicBool) -> Res<Vec<Vec<String>>> {
    let ears = ears(items, s, cancel, known_length)?;
    let mix = Mix::new(items, s, &ears)?;
    let until = from + seconds;
    let (from, extra) = run_up(&mix.starts, &mix.over, from);
    let (first, skip) = live(&mix.clips, &mix.starts, from)[0];
    let layout = "stereo";
    let rate = super::super::player::RATE as u32;
    let mut all = vec![];
    for (n, run) in mix.runs(first).into_iter().enumerate() {
        let begins = if n == 0 { from } else { mix.starts[run.start] };
        if begins >= until {
            break;
        }
        let (mut args, mut graph) = mix.graph(run.clone(), if n == 0 { skip } else { 0.0 }, rate, layout);
        // After the end of a sound, the silence before the next one can still last.
        let lead = if n == 0 { (mix.starts[first] - from).max(0.0) } else { 0.0 };
        graph += ";[m]anull";
        if lead > 0.0 {
            graph += &format!(",adelay={:.0}:all=1", lead * 1000.0);
        }
        let extra = if n == 0 { extra } else { 0.0 };
        graph += &format!("{}{}[o]", mix.ends(s, begins), dropped(true, extra));
        args.extend(["-filter_complex".into(), graph, "-map".into(), "[o]".into()]);
        sound_out(&mut args, until - begins - extra);
        all.push(args);
    }
    Ok(all)
}

/// Joins audio files in the order given. The sound is copied if all files match and nothing changes it.
pub fn merge(job: &Job, items: &[Item]) -> Res<Option<String>> {
    let s = job.settings;
    let mut known: HashMap<&Path, Probe> = HashMap::new();
    for i in items {
        if !known.contains_key(i.path.as_path()) {
            known.insert(&i.path, probe_file(&i.path)?);
        }
    }
    let probes: Vec<&Probe> = items.iter().map(|i| &known[i.path.as_path()]).collect();
    let to = job.to.id;
    let mut streams = vec![];
    for (i, p) in items.iter().zip(&probes) {
        let s = p.streams.iter().find(|s| s.kind == Kind::Audio);
        streams.push(s.ok_or_else(|| format!("{} has no audio", i.name()))?);
    }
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
    let kbps = if matches!(to, "wav" | "aiff" | "flac") { 0 } else { [0, 256, 192, 128, 96][s.num(Num::MergeSound) as usize] };
    let (level, trim) = (s.on(Flag::MergeLevel), s.on(Flag::MergeTrim));
    let whole = |i: &Item| i.part.trim().is_empty() && i.touch == Touch::default();
    let plain = blends(items, s).iter().all(Option::is_none) && s.num(Num::MergeFade) == 0 && !level && !trim && kbps == 0 && items.iter().all(whole);
    let out = job.out();
    if same && fits && plain {
        let clips: Vec<Clip> = probes.iter().map(|p| Clip::of(p.seconds)).collect();
        let (starts, end) = timeline(&clips, &[]);
        let mut a = concat_input(job, items)?;
        let marks = chapters(job, Flag::SoundChapters, &mut a, 1, items, &starts, end)?;
        a.extend(strings(&["-map", "0:a:0", "-c", "copy"]));
        a.extend(marks);
        finish(job, &mut a);
        run(job, end, &a, &out)?;
        return Ok(Some("Audio copied, no quality loss".into()));
    }
    // The length in the head of a file is not always exact. Where it counts, the file is heard once.
    let exact = |path: &Path| -> Res<f64> {
        let mut clip = Clip::of(known[path].seconds);
        if !plain {
            listen(job, path, &mut clip, false, false)?;
        }
        Ok(clip.len)
    };
    let ears = ears(items, s, job.cancel, exact)?;
    let mix = Mix::new(items, s, &ears)?;
    let rate = streams.iter().map(|s| sample_rate(&s.line)).max().unwrap_or(48000).clamp(8000, 192_000);
    let sides = items.iter().any(|i| i.touch.pan != 0 || effects::wide(i.touch.effect));
    let layout = if !sides && streams.iter().all(|s| channels(&s.line) == "mono") { "mono" } else { "stereo" };
    let deep = streams.iter().map(|s| depth(&s.line)).max().unwrap_or(16);
    let lossless = streams.iter().all(|s| is_lossless_audio(&s.codec));
    let runs = mix.runs(0);
    let several = runs.len() > 1;
    let (mut a, mut graph);
    if several {
        // Many parts first become a few files without loss, and those are joined at the end.
        let mut list = String::new();
        for (n, part) in runs.iter().enumerate() {
            let file = job.temp(&format!("run{n}.flac"));
            let (mut args, graph) = mix.graph(part.clone(), 0.0, rate, layout);
            args.extend(["-filter_complex".into(), graph, "-map".into(), "[m]".into()]);
            args.extend(strings(&["-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24", "-compression_level", "1"]));
            let end = mix.starts.get(part.end).copied().unwrap_or(mix.end);
            let (begun, long) = (mix.starts[part.start], end - mix.starts[part.start]);
            let report = |p: f32| (job.progress)(((begun + p as f64 * long) / mix.end * 0.7) as f32);
            let one = Job { src: job.src, from: job.from, to: job.to, stem: job.stem.clone(), work: job.work.clone(), settings: s, options: job.options, cancel: job.cancel, progress: &report };
            run(&one, long, &args, &file)?;
            list += &concat_line(&file);
        }
        let file = job.temp("runs.txt");
        std::fs::write(&file, list).map_err(crate::engine::err("Cannot write the list"))?;
        a = strings(&["-f", "concat", "-safe", "0", "-i"]);
        a.push(file.to_string_lossy().into_owned());
        a.extend(input(&items[0].path));
        graph = "[0:a:0]anull[m]".to_string();
    } else {
        (a, graph) = mix.graph(runs[0].clone(), 0.0, rate, layout);
    }
    let count = a.iter().filter(|o| o.as_str() == "-i").count();
    let marks = chapters(job, Flag::SoundChapters, &mut a, count, items, &mix.places(), mix.end)?;
    graph += &format!(";[m]anull{}[o]", mix.ends(s, 0.0));
    a.extend(["-filter_complex".into(), graph, "-map".into(), "[o]".into()]);
    let codec = match (to, deep) {
        ("wav", 16) => vec!["pcm_s16le"],
        ("wav", _) => vec!["pcm_s24le"],
        ("aiff", 16) => vec!["pcm_s16be"],
        ("aiff", _) => vec!["pcm_s24be"],
        ("flac", 16) => vec!["flac", "-sample_fmt", "s16"],
        ("flac", _) => vec!["flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"],
        ("m4a", 16) if lossless && kbps == 0 => vec!["alac", "-sample_fmt", "s16p"],
        ("m4a", _) if lossless && kbps == 0 => vec!["alac", "-sample_fmt", "s32p"],
        _ => vec![],
    };
    let codec = if codec.is_empty() { merged_sound(to, kbps, rate, if layout == "mono" { 1 } else { 2 }) } else { strings(&codec) };
    push_codec(&mut a, 0, &codec);
    if to == "wma" && rate > 48000 {
        a.extend(strings(&["-ar", "48000"]));
    }
    a.extend(marks);
    if several && !s.on(Flag::Strip) {
        a.extend(strings(&["-map_metadata", "1"]));
    }
    let note = if is_lossless_audio(&codec[0]) || codec[0].starts_with("pcm_") {
        "Joined without loss".to_string()
    } else {
        let why = if plain { ", because the files differ" } else { "" };
        let rate = if kbps > 0 { format!(" at {kbps} kbps") } else { String::new() };
        format!("Encoded again as {}{rate}{why}", audio_codec_name(to))
    };
    finish(job, &mut a);
    let report = |p: f32| (job.progress)(if several { 0.7 + p * 0.3 } else { p });
    let last = Job { src: job.src, from: job.from, to: job.to, stem: job.stem.clone(), work: job.work.clone(), settings: s, options: job.options, cancel: job.cancel, progress: &report };
    run(&last, mix.end, &a, &out)?;
    Ok(Some(note))
}

/// The title and the options of the container.
fn finish(job: &Job, a: &mut Vec<String>) {
    title(job, a);
    match job.to.id {
        "wav" => a.extend(strings(&["-rf64", "auto"])),
        "mp3" => a.extend(strings(&["-id3v2_version", "3"])),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, part: &str) -> Item {
        Item { path: name.into(), part: part.into(), ..Default::default() }
    }

    fn known(all: &[(&str, f64)]) -> HashMap<PathBuf, Ear> {
        all.iter().map(|(n, s)| (PathBuf::from(n), (0.0, *s, 0.0))).collect()
    }

    #[test]
    fn a_split_gets_no_transition_of_its_own() {
        let mut s = Settings::default();
        s.set_num(Num::MergeSoundJoin, 1);
        let mut items = vec![item("a", "0.000-4.000"), item("a", "4.000-"), item("b", "")];
        let kinds = |i: &[Item], s: &Settings| blends(i, s).iter().map(|j| j.map(|j| j.kind)).collect::<Vec<_>>();
        assert_eq!(kinds(&items, &s), [None, Some(0)]);
        // The user can take one away or choose another one.
        items[1].join = Some(Join { kind: PLAIN, way: 0, tenths: 10 });
        items[0].join = Some(Join { kind: SILENCE, way: 0, tenths: 10 });
        assert_eq!(kinds(&items, &s), [Some(SILENCE), None]);
    }

    #[test]
    fn times_of_a_mix() {
        let mut items = vec![item("a", ""), item("b", "2-6"), item("a", "")];
        items[0].join = Some(Join { kind: 0, way: 0, tenths: 30 });
        items[1].join = Some(Join { kind: SILENCE, way: 0, tenths: 15 });
        items[2].touch.speed = 200;
        let mix = Mix::new(&items, &Settings::default(), &known(&[("a", 10.0), ("b", 9.0)])).unwrap();
        // The transition takes at most half of the second sound. What the user cut away before its start stays away.
        assert_eq!((mix.over.clone(), mix.starts.clone(), mix.end), (vec![2.0, -1.5], vec![0.0, 8.0, 13.5], 18.5));
        assert_eq!((mix.clips[0].len, mix.clips[1].start, mix.places()), (10.0, 2.0, vec![0.0, 9.0, 13.5]));
    }

    #[test]
    fn a_transition_moves_nothing_in_a_split() {
        let mut items = vec![item("a", "0-5"), item("a", "5-8"), item("a", "20-24")];
        items[0].join = Some(Join { kind: 0, way: 0, tenths: 20 });
        items[1].join = Some(Join { kind: 0, way: 0, tenths: 90 });
        items[2].touch.back = true;
        let mix = Mix::new(&items, &Settings::default(), &known(&[("a", 60.0)])).unwrap();
        // The other two sounds are not parts of a split, so they overlap. That takes at most half of the shorter one.
        assert_eq!((mix.places(), mix.end, mix.over.clone()), (vec![0.0, 5.0, 7.25], 10.5, vec![2.0, 1.5]));
        let part = |i: usize| (mix.clips[i].start, mix.clips[i].start + mix.clips[i].len);
        assert_eq!([part(0), part(1), part(2)], [(0.0, 6.0), (4.0, 8.0), (20.0, 24.0)]);
    }

    #[test]
    fn many_parts_go_in_groups() {
        let mut items: Vec<Item> = (0..40).map(|i| item("a", &format!("{i}-{}", i as f64 + 0.5))).collect();
        items[15].join = Some(Join::default());
        let mix = Mix::new(&items, &Settings::default(), &known(&[("a", 100.0)])).unwrap();
        // The crossfade after the sixteenth part keeps both of its sides together.
        assert_eq!(mix.runs(0), [0..17, 17..33, 33..40]);
        assert_eq!(mix.runs(30), [30..40]);
    }

    #[test]
    fn strength_follows_the_fades() {
        let touch = Touch { rise: 20, ..Default::default() };
        let at = |own| (strength(&touch, [(None, 0.0), (Some(Join { kind: 1, way: 0, tenths: 40 }), 4.0)], own, 10.0) * 100.0).round();
        assert_eq!([0.0, 1.0, 5.0, 9.0, 10.0].map(at), [0.0, 50.0, 100.0, 75.0, 50.0]);
    }

    #[test]
    fn finds_the_pauses() {
        // One second of sound, one of silence with a click, half a second of sound, and a short gap.
        let mut all = vec![[0.5, 0.3]; 200];
        all.extend(vec![[0.001, 0.0005]; 100]);
        all.extend(vec![[0.3, 0.2]; 4]);
        all.extend(vec![[0.001, 0.0005]; 96]);
        all.extend(vec![[0.5, 0.3]; 100]);
        all.extend(vec![[0.001, 0.0005]; 20]);
        all.extend(vec![[0.5, 0.3]; 100]);
        let found = pauses(&all, 0.0, 3.1, 0.5);
        assert_eq!(found.len(), 1);
        assert!((found[0].0 - 1.12).abs() < 0.01 && (found[0].1 - 1.88).abs() < 0.01, "{found:?}");
    }
}
