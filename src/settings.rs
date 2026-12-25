// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The user's settings: what the emulator remembers from one run to the
//! next, whichever machine it is.
//!
//! One file, `settings` in `$XDG_CONFIG_HOME/emu` or `~/.config/emu`, of
//! `name = value` lines with `#` comments, as a config file's settings
//! are written. The emulator writes it itself, a line at a time: a `set`
//! changes that name's line where it stands, or adds one, and leaves every
//! other line as it found it, so the file can be edited by hand too.
//!
//! Nothing is held in memory. Each `get` reads the file and each `set`
//! reads and rewrites it, which is often enough for a setting changed by a
//! keystroke and lets two emulators running at once keep each other's.
//!
//! A config file describes a machine and is the user's to write; this is
//! the emulator's own, and holds nothing a machine's behaviour depends on.
//! Under `cargo test` there is no user's file, so no test's result depends
//! on what the person running it has saved.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Settings {
    /// `None`: nothing is read and nothing kept.
    path: Option<PathBuf>,
}

impl Settings {
    /// The user's own file.
    pub fn user() -> Settings {
        let path = if cfg!(test) {
            None
        } else {
            user_path(std::env::var_os("XDG_CONFIG_HOME"), std::env::var_os("HOME"))
        };
        Settings { path }
    }

    /// The settings in the file at `path`.
    pub fn at(path: impl Into<PathBuf>) -> Settings {
        Settings { path: Some(path.into()) }
    }

    pub fn get(&self, name: &str) -> Option<String> {
        let text = std::fs::read_to_string(self.path.as_ref()?).ok()?;
        // the last line of a name is the one that counts
        text.lines().rev().find_map(|l| setting(l).filter(|(n, _)| *n == name).map(|(_, v)| v.to_string()))
    }

    /// Keep `value` under `name`. A file that cannot be written is said
    /// once on stderr and otherwise costs nothing but the memory.
    pub fn set(&self, name: &str, value: &str) {
        let Some(path) = &self.path else {
            return;
        };
        if let Err(e) = write(path, name, value) {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| eprintln!("settings: {}: {e}", path.display()));
        }
    }
}

/// A line's name and value, if it is a setting.
fn setting(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let (name, value) = line.split_once('=')?;
    Some((name.trim(), value.trim()))
}

fn write(path: &Path, name: &str, value: &str) -> std::io::Result<()> {
    let old = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
    let new = format!("{name} = {value}");
    match lines.iter().rposition(|l| setting(l).is_some_and(|(n, _)| n == name)) {
        Some(i) if lines[i] == new => return Ok(()),
        Some(i) => lines[i] = new,
        None => lines.push(new),
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // in place, not renamed over: the file may be a link into someone's
    // dotfiles
    std::fs::write(path, lines.join("\n") + "\n")
}

/// Where the user's file is, from the two variables that say. A relative
/// `XDG_CONFIG_HOME` is ignored, as its specification has it.
fn user_path(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let config = xdg
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home.filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".config")))?;
    Some(config.join("emu").join("settings"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("emu-settings-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_first_set_makes_the_directory_and_the_file() {
        let dir = scratch("first");
        let s = Settings::at(dir.join("emu").join("settings"));
        assert_eq!(s.get("zoom.vt100"), None, "no file is no settings");
        s.set("zoom.vt100", "80");
        assert_eq!(s.get("zoom.vt100").as_deref(), Some("80"));
        assert_eq!(std::fs::read_to_string(dir.join("emu").join("settings")).unwrap(), "zoom.vt100 = 80\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_set_changes_its_own_line_and_no_other() {
        let dir = scratch("lines");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings");
        std::fs::write(&path, "# mine\nzoom.panel8i=60\n\nnot a setting\n  zoom.vt100 = 90  \n").unwrap();
        let s = Settings::at(&path);
        assert_eq!(s.get("zoom.panel8i").as_deref(), Some("60"));
        assert_eq!(s.get("zoom.vt100").as_deref(), Some("90"));
        assert_eq!(s.get("# mine"), None);
        s.set("zoom.panel8i", "70");
        s.set("zoom.tape", "50");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "# mine\nzoom.panel8i = 70\n\nnot a setting\n  zoom.vt100 = 90  \nzoom.tape = 50\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_name_written_twice_is_its_last_line() {
        let dir = scratch("twice");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings");
        std::fs::write(&path, "a = 1\na = 2\n").unwrap();
        let s = Settings::at(&path);
        assert_eq!(s.get("a").as_deref(), Some("2"));
        s.set("a", "3");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a = 1\na = 3\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_file_is_under_the_config_directory() {
        let os = |s: &str| Some(OsString::from(s));
        assert_eq!(user_path(None, os("/home/u")), Some(PathBuf::from("/home/u/.config/emu/settings")));
        assert_eq!(user_path(os("/cfg"), os("/home/u")), Some(PathBuf::from("/cfg/emu/settings")));
        assert_eq!(user_path(os("cfg"), os("/home/u")), Some(PathBuf::from("/home/u/.config/emu/settings")));
        assert_eq!(user_path(None, None), None);
        assert_eq!(user_path(None, os("")), None);
    }

    /// And a set with nowhere to keep it is nothing.
    #[test]
    fn a_test_has_no_users_file() {
        let s = Settings::user();
        s.set("zoom.vt100", "50");
        assert_eq!(s.get("zoom.vt100"), None);
    }
}
