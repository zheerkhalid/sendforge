//! The finished program, started as a user or a script would start it. Only
//! with --demo or --selftest: no phone and no network outside this PC.

use sendforge::store::TempDir;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn run(home: &TempDir, args: &[&str]) -> (i32, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_SendForge"))
        .args(args)
        .env("SENDFORGE_HOME", &home.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(s) = c.try_wait().unwrap() {
            let mut out = String::new();
            std::io::Read::read_to_string(&mut c.stdout.take().unwrap(), &mut out).unwrap();
            return (s.code().unwrap(), out);
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{args:?} does not end");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn ends_by_itself_with_the_right_code() {
    let d = TempDir::new("program");
    let (code, out) = run(&d, &["--selftest"]);
    assert!(code == 0 && out.contains("All checks passed."), "{code}: {out}");
    let (code, out) = run(&d, &["--version"]);
    assert_eq!(
        (code, out.trim()),
        (0, concat!("SendForge ", env!("CARGO_PKG_VERSION")))
    );
    assert_eq!(run(&d, &["--nonsense"]).0, 2);
    assert_eq!(run(&d, &["C:\\no such file"]).0, 2);
    // A picture without --demo would show real phones.
    assert_eq!(run(&d, &["--screenshot", "x.png"]).0, 2);
    assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 0);
}

#[test]
fn the_code_in_the_window_can_be_scanned() {
    let d = TempDir::new("program-picture");
    let png = d.0.join("w.png");
    let (code, _) = run(
        &d,
        &["--demo", "--view", "start", "--screenshot", png.to_str().unwrap()],
    );
    assert_eq!(code, 0);
    let img = image::open(&png).unwrap().to_luma8();
    let mut img = rqrr::PreparedImage::prepare(img);
    let text = img.detect_grids()[0].decode().unwrap().1;
    assert!(
        text.starts_with("http://192.168.1.24:5725/#") && text.len() == 50,
        "{text}"
    );
}
