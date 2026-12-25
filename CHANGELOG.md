# Changelog

All notable changes to SendForge are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [1.0.1] - 2026-12-25

### Fixed

- The page on the phone was wider than the screen when a file had a long name. Long names now take two
  lines, and everything stays on the screen, also on small phones and turned sideways.

## [1.0.0] - 2026-12-25

First release. **Tested in a browser with phone-sized screens on one PC, not yet with real phones.**
Please report how your phone behaves.

### Added

- **Scan and send**: a QR code connects a phone; everything happens in its browser, without an app.
  An address and six digits work where scanning does not.
- **From the phone**: photos, videos, files, folders (Android) and text, several at once. A transfer
  that was interrupted goes on where it stopped.
- **To the phone**: files, folders (as ZIP), pictures and text, by dropping, pasting (Ctrl+V) or
  "Send to" in File Explorer, with small pictures, single downloads or all at once.
- **Help that checks**: network and firewall are looked at, and one button adds the firewall rule.
- **Join my Wi-Fi**: a second code that brings a phone into the same Wi-Fi.
- Remembered phones, an optional question before a new phone connects, light, dark and High
  Contrast, and Kurdish and Arabic names and texts.
- `--demo` with invented phones and files, and `--selftest`.
