#![windows_subsystem = "windows"]

mod engine;
mod formats;
mod keys;
mod settings;
mod ui;

use engine::options::Options;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

const USAGE: &str = "Usage: morphite --to FORMAT [--out FOLDER] [--strip] [--quiet] [--office]
       [--preset best|balanced]
       [--quality 10-100] [--size PIXELS] [--fps N] [--kbps N] [--dpi N] [--limit MB] [--range FIRST-LAST] FILE...";

fn main() -> ExitCode {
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
    let (mut to, mut files) = (None, vec![]);
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        let mut number = |slot: &mut u32| args.next().and_then(|n| n.parse().ok()).map(|n| *slot = n).is_some();
        let known = match a.as_str() {
            "--quality" => number(&mut options.quality) && (10..=100).contains(&options.quality),
            "--size" => number(&mut options.side),
            "--fps" => number(&mut options.fps),
            "--kbps" => number(&mut options.kbps),
            "--dpi" => number(&mut options.dpi) && (10..=1200).contains(&options.dpi),
            "--limit" => number(&mut options.limit),
            _ => true,
        };
        if !known {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
        match a.as_str() {
            "--quality" | "--size" | "--fps" | "--kbps" | "--dpi" | "--limit" => {}
            "--range" => {
                let range = args.next();
                let ends = range.as_deref().and_then(|r| r.split_once('-'));
                options.range = ends.and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
            }
            "--preset" => {
                options.balanced = match args.next().as_deref() {
                    Some("best") => false,
                    // "recommended" is the name in 0.6.0.
                    Some("balanced" | "recommended") => true,
                    _ => {
                        eprintln!("{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            "--to" => to = args.next().and_then(|f| formats::by_name(&f)),
            "--out" => settings.out_dir = args.next().and_then(|d| std::path::absolute(d).ok()),
            "--strip" => settings.set_flag(settings::Flag::Strip, true),
            "--office" => settings.set_num(settings::Num::Office, 1),
            "--quiet" => settings.set_flag(settings::Flag::Quiet, true),
            _ if a.starts_with("--") => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
            _ => files.push(PathBuf::from(a)),
        }
    }
    let Some(to) = to.filter(|_| !files.is_empty()) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let failed = AtomicBool::new(false);
    let plan = engine::Plan { to, options, settings };
    engine::run_batch(&files, &plan, &AtomicBool::new(false), &|event| {
        let engine::Event::Done(i, result) = event else { return };
        match result {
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
