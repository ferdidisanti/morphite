//! Everything that Morphite does. The program itself only starts it.

mod engine;
mod formats;
mod keys;
mod settings;
mod ui;

use engine::options::{Axis, Options};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

const USAGE: &str = "Usage: morphite --to FORMAT | --compress [--under KB] [--lossless] [--codec h264|h265|av1]
       [--out FOLDER] [--strip] [--quiet] [--office] [--quality 10-100] [--size PIXELS] [--width PIXELS]
       [--height PIXELS] [--fps N] [--kbps N] [--dpi N] [--limit MB] [--range FIRST-LAST] FILE...
       morphite --merge --to FORMAT [--name NAME] [--set OPTION=VALUE] FILE [--part 1-3,8|0:05-1:20] [--turn 90]
       [--color RRGGBB] [--join TYPE:SECONDS:DIRECTION] [--sound bass=6,pitch=-2,effect=echo] [--look vhs,lines=20] FILE...";

fn set_axis(options: &mut Options, axis: Axis) -> bool {
    options.axis = axis;
    true
}

/// Starts what the arguments ask for: the window, the installer or a conversion.
pub fn main() -> ExitCode {
    let raw: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if raw.first().is_some_and(|a| a == engine::archive::WORKER_FLAG) {
        return if engine::archive::worker(&raw[1..]) { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let args: Vec<String> = raw.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    let mode = if engine::setup::is_installer() {
        ui::Mode::Install
    } else if args == ["--uninstall"] {
        ui::Mode::Uninstall
    } else if args.iter().any(|a| a.starts_with("--")) {
        return command_line(args);
    } else {
        ui::Mode::Convert(raw.into_iter().map(PathBuf::from).collect())
    };
    match ui::run(mode) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// Converts without opening the window.
fn command_line(args: Vec<String>) -> ExitCode {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let mut settings = settings::Settings::default();
    let (mut to, mut compress, mut merge, mut files) = (None, false, false, vec![]);
    let mut options = Options::default();
    let (mut name, mut parts) = (String::new(), vec![]);
    let (mut joins, mut colors, mut sounds, mut looks) = (vec![], vec![], vec![], vec![]);
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        let mut number = |slot: &mut u32| args.next().and_then(|n| n.parse().ok()).map(|n| *slot = n).is_some();
        let known = match a.as_str() {
            "--quality" => number(&mut options.quality) && (10..=100).contains(&options.quality),
            "--size" => number(&mut options.side),
            "--width" => number(&mut options.side) && set_axis(&mut options, Axis::Width),
            "--height" => number(&mut options.side) && set_axis(&mut options, Axis::Height),
            "--fps" => number(&mut options.fps),
            "--kbps" => number(&mut options.kbps),
            "--dpi" => number(&mut options.dpi) && (10..=1200).contains(&options.dpi),
            "--limit" => number(&mut options.limit),
            "--under" => number(&mut options.goal),
            _ => true,
        };
        if !known {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
        match a.as_str() {
            "--quality" | "--size" | "--width" | "--height" | "--fps" | "--kbps" | "--dpi" | "--limit" | "--under" => {}
            "--compress" => compress = true,
            "--merge" => merge = true,
            "--range" => {
                let range = args.next();
                let ends = range.as_deref().and_then(|r| r.split_once('-'));
                options.range = ends.and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
            }
            "--name" => name = args.next().unwrap_or_default(),
            // These six belong to the file before them.
            "--part" => parts.push((files.len(), args.next().unwrap_or_default(), 0)),
            "--turn" => {
                let turn: i32 = args.next().and_then(|t| t.parse().ok()).unwrap_or(0);
                parts.push((files.len(), String::new(), (turn / 90).rem_euclid(4)));
            }
            "--join" => {
                let text = args.next().unwrap_or_default();
                // Sounds have their own transitions.
                let sound = files.last().and_then(|f: &PathBuf| formats::detect(f)).is_some_and(|f| f.family == formats::Family::Audio);
                let Some(join) = (if sound { engine::merge::Join::read_sound(&text) } else { engine::merge::Join::read(&text) }) else {
                    eprintln!("{text} is not a transition");
                    return ExitCode::from(2);
                };
                joins.push((files.len(), join));
            }
            "--sound" => {
                let text = args.next().unwrap_or_default();
                let mut touch = engine::merge::Touch::default();
                if !text.split(',').all(|t| t.split_once('=').is_some_and(|(k, v)| touch.set(k.trim(), v.trim()))) {
                    eprintln!("{text} is not a change of a sound");
                    return ExitCode::from(2);
                }
                sounds.push((files.len(), touch));
            }
            "--look" => {
                let text = args.next().unwrap_or_default();
                let Some(look) = engine::effects::Chosen::read(engine::effects::LOOKS, &text) else {
                    eprintln!("{text} is not an effect");
                    return ExitCode::from(2);
                };
                looks.push((files.len(), look));
            }
            "--color" => {
                let text = args.next().unwrap_or_default();
                let Ok(color) = u32::from_str_radix(text.trim_start_matches('#'), 16).map(|c| c & 0xFF_FFFF) else {
                    eprintln!("{text} is not a color");
                    return ExitCode::from(2);
                };
                colors.push((files.len(), color));
            }
            "--set" => {
                let line = args.next().unwrap_or_default();
                if !line.split_once('=').is_some_and(|(k, v)| settings.set_line(k, v)) {
                    eprintln!("{line} is not an option");
                    return ExitCode::from(2);
                }
            }
            "--to" => to = args.next().and_then(|f| formats::by_name(&f)),
            "--out" => settings.out_dir = args.next().and_then(|d| std::path::absolute(d).ok()),
            "--strip" => settings.set_flag(settings::Flag::Strip, true),
            "--office" => settings.set_num(settings::Num::Office, 1),
            "--quiet" => settings.set_flag(settings::Flag::Quiet, true),
            "--lossless" => {
                for num in [settings::Num::JpgMethod, settings::Num::PngMethod, settings::Num::WebpMethod] {
                    settings.set_num(num, 1);
                }
            }
            "--codec" => {
                let pick = args.next().and_then(|c| ["h264", "h265", "av1"].iter().position(|n| c.eq_ignore_ascii_case(n)));
                let Some(pick) = pick else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                settings.set_num(settings::Num::VideoCodec, pick as i32 + 1);
            }
            _ if a.starts_with("--") => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
            _ => files.push(PathBuf::from(a)),
        }
    }
    // One of the two, not both.
    if files.is_empty() || to.is_some() == compress || merge && compress {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    if compress && options.quality == 0 && options.goal == 0 {
        options.quality = settings.num(settings::Num::Quality) as u32;
    }
    let failed = AtomicBool::new(false);
    let plan = engine::Plan { to, options, settings, names: Default::default() };
    if merge {
        let mut items: Vec<_> = files.into_iter().map(|path| engine::merge::Item { path, ..Default::default() }).collect();
        for (after, part, turn) in parts {
            let Some(item) = usize::checked_sub(after, 1).and_then(|i| items.get_mut(i)) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            if part.is_empty() { item.turn = turn } else { item.part = part }
        }
        for (after, join) in joins {
            if let Some(item) = usize::checked_sub(after, 1).and_then(|i| items.get_mut(i)) {
                item.join = Some(join);
            }
        }
        for (after, touch) in sounds {
            if let Some(item) = usize::checked_sub(after, 1).and_then(|i| items.get_mut(i)) {
                item.touch = touch;
            }
        }
        for (after, look) in looks {
            if let Some(item) = usize::checked_sub(after, 1).and_then(|i| items.get_mut(i)) {
                item.touch.look = look;
            }
        }
        // The bars of a video, or the paper of all pages of a file.
        for (after, color) in colors {
            if let Some(item) = usize::checked_sub(after, 1).and_then(|i| items.get_mut(i)) {
                (item.touch.bars, item.papers) = (Some(color), vec![(engine::pages::ALL, color)]);
            }
        }
        return match engine::merge::merge(&items, &name, &plan, &AtomicBool::new(false), &|_| {}) {
            Ok(o) => {
                let names: Vec<String> = o.files.iter().map(|f| f.display().to_string()).collect();
                println!("{}{}", names.join("\n"), o.note.map(|n| format!("\n  {n}")).unwrap_or_default());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    engine::run_batch(&files, &plan, &AtomicBool::new(false), &|event| {
        let engine::Event::Done(i, result) = event else { return };
        match result {
            Ok(o) if o.files.is_empty() => println!("{}\n  {}", files[i].display(), o.note.unwrap_or_default()),
            Ok(o) => {
                let names: Vec<String> = o.files.iter().map(|f| f.display().to_string()).collect();
                println!("{}{}", names.join("\n"), o.note.map(|n| format!("\n  {n}")).unwrap_or_default());
            }
            Err(e) => {
                failed.store(true, Ordering::Relaxed);
                eprintln!("{}: {e}", files[i].display());
            }
        }
    });
    if failed.into_inner() { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
