#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sendforge::shell::{attach_console, quit};
use sendforge::{cli, firewall, selftest, single, store, ui};
use std::path::PathBuf;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let loc = info
            .location()
            .map(|l| format!(" at {}:{}", l.file(), l.line()))
            .unwrap_or_default();
        eprintln!("SendForge ran into an internal error{loc}.");
    }));
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    // The administrator copy: one fixed word, nothing else is read.
    if args.len() == 1 && args[0] == firewall::ALLOW {
        quit(firewall::helper(true));
    }
    if args.len() == 1 && args[0] == firewall::REMOVE {
        quit(firewall::helper(false));
    }
    let mut options = ui::Options::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.to_string_lossy().as_ref() {
            "--demo" => options.demo = true,
            "--light" => options.light = true,
            "--screenshot" => match it.next() {
                Some(p) => options.screenshot = Some(PathBuf::from(p)),
                None => fail("--screenshot needs a file name"),
            },
            "--view" => options.view = it.next().map(|v| v.to_string_lossy().into_owned()),
            "--selftest" => {
                attach_console();
                quit(selftest::run());
            }
            "--version" | "-V" => {
                attach_console();
                println!("SendForge {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--help" | "-h" | "/?" => {
                attach_console();
                println!("{}", cli::HELP);
                return;
            }
            f if !f.starts_with('-') && std::path::Path::new(a).exists() => options.files.push(PathBuf::from(a)),
            other => fail(&format!("Unknown option or missing file: {other}\n\n{}", cli::HELP)),
        }
    }
    if options.screenshot.is_some() && !options.demo {
        fail("--screenshot works only with --demo, so nothing of your own appears in pictures.");
    }
    if !options.demo {
        let dir = store::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        match single::first(&dir, &options.files) {
            Some(f) => options.first = Some(f),
            None => quit(0),
        }
    }
    if let Err(e) = ui::run(options) {
        attach_console();
        eprintln!("SendForge could not open its window: {e}");
        quit(1);
    }
    quit(0);
}

fn fail(msg: &str) -> ! {
    attach_console();
    eprintln!("{msg}");
    quit(2);
}
