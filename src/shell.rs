//! Opening files, folders and addresses with Windows.

use crate::sys::{pcw, wide};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn run(file: &str, args: Option<&str>) -> bool {
    let (verb, f) = (wide("open"), wide(file));
    let a = args.map(wide);
    // SAFETY: all strings live for the call.
    let r = unsafe {
        ShellExecuteW(
            HWND::default(),
            pcw(&verb),
            pcw(&f),
            a.as_deref().map_or(PCWSTR::null(), pcw),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    r.0 as usize > 32
}

/// Opens a settings page or web address.
pub fn open(target: &str) -> bool {
    run(target, None)
}

/// Opens a saved file or folder.
pub fn open_path(p: &std::path::Path) -> bool {
    p.exists() && run(&p.to_string_lossy(), None)
}

/// Shows a file in its folder.
pub fn reveal(p: &std::path::Path) -> bool {
    let s = p.to_string_lossy();
    if !p.exists() || s.contains('"') {
        return false;
    }
    run("explorer.exe", Some(&format!("/select,\"{s}\"")))
}

pub fn attach_console() {
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // SAFETY: fails harmlessly without a parent console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Ends the program at once. The usual way lets every Windows library tidy up
/// after its threads are gone; the text recognition of Windows can then spin
/// for minutes, as a program without a window that keeps a processor busy.
/// Files are closed by Windows; call this only when everything is saved.
pub fn quit(code: i32) -> ! {
    use std::io::Write;
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    // SAFETY: ends only this process.
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code as u32);
    }
    std::process::exit(code)
}
