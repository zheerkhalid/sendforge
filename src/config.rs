//! Settings, remembered phones and the list of received things.

use crate::clock::Stamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
}

pub const PORT: u16 = 5725;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// None: Downloads\SendForge.
    pub folder: Option<PathBuf>,
    /// Ask on this PC before a new phone may connect.
    pub ask: bool,
    /// Phones connect again without a new scan.
    pub remember: bool,
    /// Put text from the phone on the clipboard.
    pub copy_text: bool,
    pub history: bool,
    pub port: u16,
    /// The network last chosen by hand (its Windows name).
    pub network: String,
    /// The question about Windows' firewall was answered with "later".
    pub firewall_later: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeChoice::System,
            folder: None,
            ask: false,
            remember: true,
            copy_text: false,
            history: true,
            port: PORT,
            network: String::new(),
            firewall_later: false,
        }
    }
}

impl Settings {
    pub fn sane(mut self) -> Settings {
        if self.port < 1024 {
            self.port = PORT;
        }
        if self.folder.as_ref().is_some_and(|f| !f.is_absolute()) {
            self.folder = None;
        }
        self
    }
    pub fn save_folder(&self) -> PathBuf {
        self.folder
            .clone()
            .unwrap_or_else(|| crate::sys::downloads().join("SendForge"))
    }
}

/// A phone that may connect again. Only a fingerprint of its key is kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Known {
    pub id: String,
    pub name: String,
    pub hash: String,
    pub last: Stamp,
}

/// Something that arrived.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Got {
    pub from: String,
    pub name: String,
    pub path: Option<PathBuf>,
    pub size: u64,
    pub text: Option<std::sync::Arc<str>>,
    pub when: Stamp,
}

pub const MAX_KNOWN: usize = 50;
pub const MAX_GOT: usize = 500;
/// A phone that was not seen for this many days has to scan again.
pub const FORGET_DAYS: i64 = 60;

pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}
pub fn known_path(dir: &Path) -> PathBuf {
    dir.join("phones.json")
}
pub fn got_path(dir: &Path) -> PathBuf {
    dir.join("received.json")
}

pub struct Stored {
    pub settings: Settings,
    pub known: Vec<Known>,
    pub got: Vec<Got>,
    pub notes: Vec<String>,
}

pub fn load(dir: &Path) -> Stored {
    let (s, a) = crate::store::load::<Settings>(&settings_path(dir));
    let (mut known, b) = crate::store::load::<Vec<Known>>(&known_path(dir));
    let (mut got, c) = crate::store::load::<Vec<Got>>(&got_path(dir));
    let now = crate::clock::now().minutes();
    known.retain(|k| k.hash.len() == 64 && now - k.last.minutes() < FORGET_DAYS * 1440);
    known.truncate(MAX_KNOWN);
    if got.len() > MAX_GOT {
        got.drain(..got.len() - MAX_GOT);
    }
    Stored {
        settings: s.sane(),
        known,
        got,
        notes: [a, b, c].into_iter().flatten().collect(),
    }
}

/// Deletes a list, its backup and any copy put aside after damage.
pub fn erase(file: &Path) -> std::io::Result<()> {
    let Some(dir) = file.parent() else { return Ok(()) };
    let stem = format!("{}.", file.file_stem().unwrap_or_default().to_string_lossy());
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&stem) {
            std::fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{save, TempDir};

    #[test]
    fn settings_repair_and_old_phones_go() {
        let d = TempDir::new("config");
        std::fs::write(
            settings_path(&d.0),
            r#"{"theme":"Dark","port":80,"folder":"relative","new":1}"#,
        )
        .unwrap();
        let now = crate::clock::now();
        let old = Stamp { year: 2020, ..now };
        let k = |id: &str, last, hash: &str| Known {
            id: id.into(),
            hash: hash.into(),
            last,
            ..Default::default()
        };
        let h = "a".repeat(64);
        save(
            &known_path(&d.0),
            &vec![k("1", now, &h), k("2", old, &h), k("3", now, "")],
        )
        .unwrap();
        let s = load(&d.0);
        assert!(s.settings.theme == ThemeChoice::Dark && s.settings.port == PORT && s.settings.folder.is_none());
        assert!(s.settings.save_folder().ends_with("SendForge") && s.notes.is_empty());
        assert_eq!(s.known.iter().map(|k| k.id.as_str()).collect::<Vec<_>>(), ["1"]);
    }

    #[test]
    fn erasing_leaves_no_copy() {
        let d = TempDir::new("erase");
        for i in 0..3 {
            let g = Got {
                size: i,
                ..Default::default()
            };
            save(&got_path(&d.0), &vec![g]).unwrap();
        }
        save(&settings_path(&d.0), &Settings::default()).unwrap();
        erase(&got_path(&d.0)).unwrap();
        assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 1);
    }
}
