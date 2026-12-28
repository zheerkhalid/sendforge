# Changelog

All notable changes to SendForge are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [1.2.0] - 2026-12-28

### Added

- **Faster transfers**: a button that switches on Windows' mobile hotspot on the fast 5 GHz band and shows
  a code to join it. Files then go straight from the phone to the PC instead of over the router. The same
  window says how fast this PC's Wi-Fi link is and what to expect from it.

### Changed

- **Sending from the phone is faster.** Fast connections get longer parts, so the phone waits less between
  them, and small files such as photos go four at a time. On a simulated link of 40 MB/s a big file went
  from 34 to 38 MB/s, and 60 photos from 24 to 30 MB/s.

## [1.1.0] - 2026-12-27

### Added

- **Progress on the phone for what it saves**: a bar for each file and one for all, with speed and time
  left. Sending shows speed, time left and percent as well.
- **The screen stays on during longer transfers**, so that the phone does not lock by itself. If it is
  locked by hand, the page tries to go on. It can be switched off in the page's options.
- *Download all* and folders can go on where they stopped, instead of starting again.

### Changed

- **The code to type has three digits** instead of six, and connects as soon as the third is typed, also
  with Kurdish and Arabic digits. After 15 wrong tries the digits are switched off until *New code* is
  pressed; the QR code goes on working.
- A file that waits for a locked phone is kept for six hours instead of half an hour, and transfers go
  on at once when the phone is unlocked.

### Fixed

- A download that a browser fetches in several pieces at the same time is now marked as saved.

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
