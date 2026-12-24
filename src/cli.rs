//! The help text.

pub const HELP: &str = "SendForge - files between your phone and this PC, over Wi-Fi

Usage: SendForge.exe [options] [files and folders]

Files and folders on the command line are offered to the phone. When SendForge
is open already, they are added there.

  --demo                 Invented phones and files; no network is used
  --screenshot <png>     (with --demo) Save a picture of the window and quit
  --view <name>          For --screenshot: main, start, help, settings, wifi, ask, firewall
  --light                Light theme (for --screenshot)
  --selftest             Send files both ways inside this PC and check them
  --version, --help

Exit codes: 0 done, 1 failed, 2 wrong use.";
