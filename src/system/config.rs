// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! A machine's options, and one machine's settings of them.
//!
//! A registry entry lists what can be chosen about its machine as
//! [`OptionSpec`]s: its rom, how it boots, which windows it opens, what is
//! in its drives and on its serial lines. A [`Config`] is one setting of
//! that list, and it is what a factory builds its machine from. `-h`, the
//! launcher's menu, the command line and a config file all read the one
//! list.
//!
//! Every option has a name and takes its value as text ([`Config::set`]):
//! `on`/`off` for a flag, a pick's name for a choice, a path for a file,
//! `pty`, `tcp:PORT` or `window` for a line.
//!
//! # Config files
//!
//! A config file is those settings written down ([`Config::parse`],
//! [`Config::to_text`]):
//!
//! ```text
//! # REX, booted off its platter
//! machine ray703
//! boot = load
//! disc0 = rex/build/rex.img
//! fast-io = on
//! ```
//!
//! The first line that is not blank or a `#` comment names the machine;
//! each line after it is `name = value`, the value running to the end of
//! the line, so a path may have spaces in it. An option not named is as the
//! machine has it when nothing is set. Paths are relative to the directory
//! the emulator runs from, as the default roms are, not to the file.
//!
//! After the settings come commands, if any: every line that is not a
//! single word and an `=` is one, in the debug port's language
//! (`crate::debug`), and they run in order once the machine is built
//! (`crate::debug::session`). A setting cannot follow a command -- the
//! machine is built before the first one runs.
//!
//! ```text
//! machine rc2014
//! board = cpm
//! run
//! wait out Press [SPACE]
//! key \x20
//! ```
//!
//! # The command line
//!
//! Its spellings are aliases for settings, applied over a config file's or
//! over the defaults ([`Config::apply`]): each token of `-s
//! name-token-token` turns on the flag or takes the pick it names, in any
//! order; `-r` is the file the boot mode starts from ([`Pick::rom`]); each
//! `--disk` is the next drive and each `--serial` the next line, in the
//! order the options are listed. A flag's token may bring a setting with
//! it ([`OptionSpec::implies`]) that a token of its own outranks.

use crate::console::serial::SerialSpec;
use std::path::{Path, PathBuf};

/// Whose an option is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The machine's: what hardware it has and how it was started.
    Machine,
    /// The host's side of it: a window, where a line goes, whether devices
    /// keep their time. Not machine state.
    Host,
}

/// What an option's value is.
pub enum Kind {
    /// On or off; off unless set, or on unless set if the option says so
    /// ([`OptionSpec::default_on`]).
    Flag,
    /// One of these; the first unless set.
    Choice(&'static [Pick]),
    /// A file on the host, with the one used when none is named.
    File(Option<&'static str>),
    /// A serial line's host end; unplugged unless set. `window` says the
    /// machine can give the line a window of its own.
    Line { window: bool },
}

/// One value of a [`Kind::Choice`].
pub struct Pick {
    pub name: &'static str,
    pub help: &'static str,
    /// The file option `-r` names while the choice stands here; `None`
    /// leaves it to the machine's [`Arg::Rom`] option.
    pub rom: Option<&'static str>,
}

/// The command line's spelling of an option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arg {
    /// None of its own: a config file's `name = value`, or `--set`. A
    /// file may still be what `-r` names under some pick.
    None,
    /// A token of `-s name-token`: the flag's name, or a pick's.
    Token,
    /// `-r`, unless the pick a choice stands at names another file.
    Rom,
    /// The next `--disk`.
    Disk,
    /// The next `--serial`.
    Serial,
    /// `--printer`.
    Printer,
    /// `--fast-io`.
    FastIo,
}

pub struct OptionSpec {
    pub name: &'static str,
    /// One line, for `-h` and the launcher.
    pub help: &'static str,
    pub scope: Scope,
    pub kind: Kind,
    pub arg: Arg,
    /// Settings a flag's `-s` token brings with it, each unless a token of
    /// its own set that option: `altair8800-disk` is the disk controller
    /// and the boot by its PROM, `altair8800-image-disk` the controller
    /// beside an image. A config file says each setting itself.
    pub implies: &'static [(&'static str, &'static str)],
    /// A flag that is on unless it is turned off: a device a machine comes
    /// with, which a config file may leave out.
    pub default_on: bool,
}

impl OptionSpec {
    const fn new(name: &'static str, help: &'static str, scope: Scope, kind: Kind, arg: Arg) -> OptionSpec {
        OptionSpec { name, help, scope, kind, arg, implies: &[], default_on: false }
    }

    /// A device the machine comes with: there unless a config file says
    /// `name = off`. No token, since there is nothing for one to turn on.
    pub const fn device(name: &'static str, help: &'static str) -> OptionSpec {
        OptionSpec { name, help, scope: Scope::Machine, kind: Kind::Flag, arg: Arg::None, implies: &[], default_on: true }
    }

    /// The file `-r` names unless a pick says otherwise: the machine's rom,
    /// or the tape or image it starts from.
    pub const fn rom(name: &'static str, help: &'static str, default: &'static str) -> OptionSpec {
        OptionSpec::new(name, help, Scope::Machine, Kind::File(Some(default)), Arg::Rom)
    }

    /// A file of the machine's with no flag of its own.
    pub const fn file(name: &'static str, help: &'static str, default: Option<&'static str>) -> OptionSpec {
        OptionSpec::new(name, help, Scope::Machine, Kind::File(default), Arg::None)
    }

    /// One of several ways the machine is built or started.
    pub const fn choice(name: &'static str, help: &'static str, picks: &'static [Pick]) -> OptionSpec {
        OptionSpec::new(name, help, Scope::Machine, Kind::Choice(picks), Arg::Token)
    }

    /// Something the machine has or has not.
    pub const fn flag(name: &'static str, help: &'static str) -> OptionSpec {
        OptionSpec::new(name, help, Scope::Machine, Kind::Flag, Arg::Token)
    }

    /// A window of the machine's, opened or not.
    pub const fn window(name: &'static str, help: &'static str) -> OptionSpec {
        OptionSpec::new(name, help, Scope::Host, Kind::Flag, Arg::Token)
    }

    /// A disk drive and the image in it when none is named.
    pub const fn disk(name: &'static str, help: &'static str, default: Option<&'static str>) -> OptionSpec {
        OptionSpec::new(name, help, Scope::Machine, Kind::File(default), Arg::Disk)
    }

    /// A spare serial port.
    pub const fn line(name: &'static str, help: &'static str, window: bool) -> OptionSpec {
        OptionSpec::new(name, help, Scope::Host, Kind::Line { window }, Arg::Serial)
    }

    /// A printer port, printing into the file named.
    pub const fn printer(help: &'static str) -> OptionSpec {
        OptionSpec::new("printer", help, Scope::Host, Kind::File(None), Arg::Printer)
    }

    /// The help with a file's default after it, as `-h` and the listing
    /// show it.
    pub fn summary(&self) -> String {
        match self.kind {
            Kind::File(Some(default)) => format!("{} (default {default})", self.help),
            Kind::Flag if self.default_on => format!("{} (default on)", self.help),
            _ => self.help.to_string(),
        }
    }

    /// The settings the flag's token brings with it.
    pub const fn implying(mut self, implies: &'static [(&'static str, &'static str)]) -> OptionSpec {
        self.implies = implies;
        self
    }
}

/// `--fast-io`, which every machine lists: one with no device timing to
/// turn off takes it and does nothing with it.
pub const FAST_IO: OptionSpec =
    OptionSpec::new("fast-io", "devices finish i/o at once, not at real speed", Scope::Host, Kind::Flag, Arg::FastIo);

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Flag(bool),
    Choice(usize),
    File(Option<PathBuf>),
    Line(Option<SerialSpec>),
}

/// What the command line gave, apart from the system's name: the rest of
/// `-s` after it, and the options that name files and lines.
#[derive(Default)]
pub struct CommandLine<'a> {
    /// The tokens after the system's name, as typed: `panel-ptb`.
    pub sub: &'a str,
    pub rom: Option<PathBuf>,
    pub disks: Vec<PathBuf>,
    pub serial: Vec<SerialSpec>,
    pub printer: Option<PathBuf>,
    pub fast_io: bool,
}

/// A line's host end as a config file writes it.
fn line_text(spec: &SerialSpec) -> String {
    match spec {
        SerialSpec::Pty => "pty".to_string(),
        SerialSpec::Tcp(port) => format!("tcp:{port}"),
        SerialSpec::Window => "window".to_string(),
    }
}

/// The registry as [`Config::parse`] asks it: a machine's name and options,
/// by the name a config file gives.
pub type Machines<'a> = dyn Fn(&str) -> Option<(&'static str, &'static [OptionSpec])> + 'a;

/// What a config file holds: the settings, and the commands after them,
/// each with the number of the line it is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub config: Config,
    pub commands: Vec<(usize, String)>,
}

/// Whether `text` is the kind of word an option's name is, which is what
/// makes a line with an `=` in it a setting and not a command.
fn is_name(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// One machine's settings: a value for each of its options.
#[derive(Clone)]
pub struct Config {
    system: &'static str,
    options: &'static [OptionSpec],
    values: Vec<Value>,
}

impl PartialEq for Config {
    fn eq(&self, other: &Config) -> bool {
        self.system == other.system && self.values == other.values
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut d = f.debug_struct(self.system);
        for (o, v) in self.options.iter().zip(&self.values) {
            d.field(o.name, v);
        }
        d.finish()
    }
}

impl Config {
    /// Every option as it is when nothing is set.
    pub fn new(system: &'static str, options: &'static [OptionSpec]) -> Config {
        let values = options
            .iter()
            .map(|o| match o.kind {
                Kind::Flag => Value::Flag(o.default_on),
                Kind::Choice(_) => Value::Choice(0),
                Kind::File(_) => Value::File(None),
                Kind::Line { .. } => Value::Line(None),
            })
            .collect();
        Config { system, options, values }
    }

    /// The system's name, without its tokens.
    pub fn system(&self) -> &'static str {
        self.system
    }

    pub fn options(&self) -> &'static [OptionSpec] {
        self.options
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.options.iter().position(|o| o.name == name)
    }

    /// An option a factory reads is one its registry entry lists; a name
    /// that is not there is a mistake in the entry or the factory.
    fn value(&self, name: &str) -> (&'static OptionSpec, &Value) {
        let i = self.index(name).unwrap_or_else(|| panic!("{}: no option '{name}'", self.system));
        (&self.options[i], &self.values[i])
    }

    /// Set an option from text.
    pub fn set(&mut self, name: &str, text: &str) -> Result<(), String> {
        let Some(i) = self.index(name) else {
            let names: Vec<&str> = self.options.iter().map(|o| o.name).collect();
            return Err(format!("{} has no option '{name}'; it has {}", self.system, names.join(", ")));
        };
        self.values[i] = match self.options[i].kind {
            Kind::Flag => match text {
                "on" => Value::Flag(true),
                "off" => Value::Flag(false),
                _ => return Err(format!("{name}: '{text}' is not 'on' or 'off'")),
            },
            Kind::Choice(picks) => match picks.iter().position(|p| p.name == text) {
                Some(pick) => Value::Choice(pick),
                None => {
                    let names: Vec<&str> = picks.iter().map(|p| p.name).collect();
                    return Err(format!("{name}: '{text}' is not one of {}", names.join(", ")));
                }
            },
            Kind::File(_) => Value::File(Some(PathBuf::from(text))),
            Kind::Line { window } => {
                let spec = SerialSpec::parse(text).map_err(|e| format!("{name}: {e}"))?;
                if spec == SerialSpec::Window && !window {
                    return Err(format!(
                        "{name}: a window is for a 703 teletype's line; this one wants pty or tcp:PORT"
                    ));
                }
                Value::Line(Some(spec))
            }
        };
        Ok(())
    }

    pub fn flag(&self, name: &str) -> bool {
        match self.value(name) {
            (_, Value::Flag(on)) => *on,
            _ => panic!("{}: '{name}' is not a flag", self.system),
        }
    }

    /// The name of the pick a choice stands at.
    pub fn choice(&self, name: &str) -> &'static str {
        match self.value(name) {
            (OptionSpec { kind: Kind::Choice(picks), .. }, Value::Choice(pick)) => picks[*pick].name,
            _ => panic!("{}: '{name}' is not a choice", self.system),
        }
    }

    /// A file option's path: the one named, or its default.
    pub fn file(&self, name: &str) -> Option<PathBuf> {
        match self.value(name) {
            (OptionSpec { kind: Kind::File(default), .. }, Value::File(given)) => {
                given.clone().or_else(|| default.map(PathBuf::from))
            }
            _ => panic!("{}: '{name}' is not a file", self.system),
        }
    }

    /// The path of a file option that has a default.
    pub fn path(&self, name: &str) -> PathBuf {
        self.file(name).unwrap_or_else(|| panic!("{}: '{name}' has no default", self.system))
    }

    /// A file option's path only if one was named.
    pub fn given(&self, name: &str) -> Option<&Path> {
        match self.value(name) {
            (_, Value::File(given)) => given.as_deref(),
            _ => panic!("{}: '{name}' is not a file", self.system),
        }
    }

    /// The file option `-r` names as the settings stand: the one the
    /// pick of a choice names, or the machine's [`Arg::Rom`] option.
    fn rom_option(&self) -> usize {
        for (o, v) in self.options.iter().zip(&self.values) {
            if let (Kind::Choice(picks), Value::Choice(pick)) = (&o.kind, v) {
                if let Some(name) = picks[*pick].rom {
                    return self.index(name).unwrap_or_else(|| panic!("{}: no option '{name}'", self.system));
                }
            }
        }
        self.spelled(Arg::Rom).next().unwrap_or_else(|| panic!("{}: no rom option", self.system))
    }

    /// The file the machine starts from, which `-r` names: the one given,
    /// or its default.
    pub fn rom(&self) -> Option<PathBuf> {
        self.file(self.options[self.rom_option()].name)
    }

    /// Every file that was named, with its option's name.
    pub fn given_files(&self) -> Vec<(&'static str, &Path)> {
        self.options
            .iter()
            .zip(&self.values)
            .filter_map(|(o, v)| match v {
                Value::File(Some(path)) => Some((o.name, path.as_path())),
                _ => None,
            })
            .collect()
    }

    /// What a serial line is plugged into, if anything.
    pub fn line(&self, name: &str) -> Option<&SerialSpec> {
        match self.value(name) {
            (_, Value::Line(spec)) => spec.as_ref(),
            _ => panic!("{}: '{name}' is not a line", self.system),
        }
    }

    /// A machine's options as a listing: each as a config file would set
    /// it, with the values it takes, what it is, and its default.
    pub fn describe(options: &'static [OptionSpec]) -> String {
        let rows: Vec<(String, String)> = options
            .iter()
            .map(|o| {
                let values = match o.kind {
                    Kind::Flag => "on|off".to_string(),
                    Kind::Choice(picks) => picks.iter().map(|p| p.name).collect::<Vec<_>>().join("|"),
                    Kind::File(_) => "FILE".to_string(),
                    Kind::Line { window: true } => "pty|tcp:PORT|window".to_string(),
                    Kind::Line { window: false } => "pty|tcp:PORT".to_string(),
                };
                (format!("{} = {values}", o.name), o.summary())
            })
            .collect();
        let width = rows.iter().map(|(setting, _)| setting.len()).max().unwrap_or(0);
        let mut out = String::new();
        for (o, (setting, what)) in options.iter().zip(&rows) {
            out.push_str(&format!("  {setting:<width$}  {what}\n"));
            if let Kind::Choice(picks) = o.kind {
                for pick in picks {
                    out.push_str(&format!("  {:<width$}    {}: {}\n", "", pick.name, pick.help));
                }
            }
        }
        out
    }

    /// The settings as a config file: the machine, then every option that
    /// is not as [`Config::new`] leaves it, in the order listed.
    pub fn to_text(&self) -> String {
        let mut out = format!("machine {}\n", self.system);
        for (o, v) in self.options.iter().zip(&self.values) {
            let text = match (&o.kind, v) {
                (_, Value::Flag(on)) if *on != o.default_on => (if *on { "on" } else { "off" }).to_string(),
                (Kind::Choice(picks), Value::Choice(pick)) if *pick != 0 => picks[*pick].name.to_string(),
                (_, Value::File(Some(path))) => path.display().to_string(),
                (_, Value::Line(Some(spec))) => line_text(spec),
                _ => continue,
            };
            out.push_str(&format!("{} = {text}\n", o.name));
        }
        out
    }

    /// What a config file's text stands for: the settings, and the lines
    /// after them that are commands, as written. `find` is the registry: a
    /// machine's name and options, by name. An error names the line it is
    /// on.
    pub fn parse(text: &str, find: &Machines) -> Result<Parsed, String> {
        let mut config: Option<Config> = None;
        let mut commands = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let at = |e: String| format!("line {}: {e}", n + 1);
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(config) = config.as_mut() else {
                let name = match line.split_once(char::is_whitespace) {
                    Some(("machine", name)) => name.trim(),
                    _ => return Err(at(format!("'{line}' comes before the machine is named: 'machine NAME' goes first"))),
                };
                let (system, options) = find(name).ok_or_else(|| at(format!("unknown machine '{name}'")))?;
                config = Some(Config::new(system, options));
                continue;
            };
            match line.split_once('=').filter(|(name, _)| is_name(name.trim())) {
                Some((name, value)) if commands.is_empty() => config.set(name.trim(), value.trim()).map_err(at)?,
                Some((name, _)) => {
                    return Err(at(format!(
                        "'{}' is set after a command: the machine is built before its commands run",
                        name.trim()
                    )))
                }
                None => commands.push((n + 1, line.to_string())),
            }
        }
        let config = config.ok_or_else(|| "no machine is named: 'machine NAME' goes first".to_string())?;
        Ok(Parsed { config, commands })
    }

    /// The options the command line spells `arg`, in the order listed.
    fn spelled(&self, arg: Arg) -> impl Iterator<Item = usize> {
        let options = self.options;
        options.iter().enumerate().filter(move |(_, o)| o.arg == arg).map(|(i, _)| i)
    }

    /// The drives' images in drive order, each the one named or `None`.
    pub fn disks(&self) -> Vec<Option<&Path>> {
        self.spelled(Arg::Disk)
            .map(|i| match &self.values[i] {
                Value::File(given) => given.as_deref(),
                _ => None,
            })
            .collect()
    }

    /// The serial lines in port order: each one's option and what it is
    /// plugged into.
    pub fn lines(&self) -> Vec<(&'static OptionSpec, Option<&SerialSpec>)> {
        self.spelled(Arg::Serial)
            .map(|i| match &self.values[i] {
                Value::Line(spec) => (&self.options[i], spec.as_ref()),
                _ => (&self.options[i], None),
            })
            .collect()
    }

    /// The machine's own tokens, as a machine's constructor takes them:
    /// each choice's pick unless it is the first, and each flag that is on,
    /// in the order listed and joined by dashes. The windows are the
    /// factory's business and are not among them.
    pub fn subsystem(&self) -> String {
        let mut tokens = Vec::new();
        for (o, v) in self.options.iter().zip(&self.values) {
            match (&o.kind, v) {
                (Kind::Choice(picks), Value::Choice(pick)) if *pick != 0 => tokens.push(picks[*pick].name),
                (Kind::Flag, Value::Flag(true)) if o.scope == Scope::Machine && o.arg == Arg::Token => {
                    tokens.push(o.name)
                }
                _ => {}
            }
        }
        tokens.join("-")
    }

    /// The tokens `-s` takes after the system's name, each with its help:
    /// the flags, and every pick but a choice's first.
    pub fn tokens(options: &'static [OptionSpec]) -> Vec<(&'static str, &'static str)> {
        let mut out = Vec::new();
        for o in options.iter().filter(|o| o.arg == Arg::Token) {
            match o.kind {
                Kind::Choice(picks) => out.extend(picks.iter().skip(1).map(|p| (p.name, p.help))),
                _ => out.push((o.name, o.help)),
            }
        }
        out
    }

    /// Take one token of `-s`: turn on the flag it names or take the pick
    /// it names. A flag or a choice named twice is refused.
    fn take_token(&mut self, token: &str, taken: &mut [bool]) -> Result<(), String> {
        for i in self.spelled(Arg::Token).collect::<Vec<_>>() {
            let value = match self.options[i].kind {
                Kind::Flag if self.options[i].name == token => Value::Flag(true),
                Kind::Choice(picks) => match picks.iter().position(|p| p.name == token) {
                    Some(pick) => Value::Choice(pick),
                    None => continue,
                },
                _ => continue,
            };
            if std::mem::replace(&mut taken[i], true) {
                let what = match self.options[i].kind {
                    Kind::Choice(_) => format!("'{token}' is a second {}", self.options[i].name),
                    _ => format!("'{token}' is given twice"),
                };
                return Err(what);
            }
            self.values[i] = value;
            return Ok(());
        }
        let known: Vec<&str> = Config::tokens(self.options).iter().map(|(t, _)| *t).collect();
        Err(match known.is_empty() {
            true => format!("no '{token}'; {} takes no tokens", self.system),
            false => format!("no '{token}'; {} takes {}", self.system, known.join(", ")),
        })
    }

    /// The settings a command line stands for, over the defaults.
    pub fn from_command_line(
        system: &'static str,
        options: &'static [OptionSpec],
        line: CommandLine,
    ) -> Result<Config, String> {
        let mut config = Config::new(system, options);
        config.apply(line)?;
        Ok(config)
    }

    /// Lay a command line's settings over these: what it does not name
    /// stays as it is.
    pub fn apply(&mut self, line: CommandLine) -> Result<(), String> {
        let (system, options) = (self.system, self.options);
        let mut taken = vec![false; options.len()];
        for token in line.sub.split('-').filter(|t| !t.is_empty()) {
            self.take_token(token, &mut taken)
                .map_err(|e| format!("unknown {system} subsystem '{}': {e}", line.sub))?;
        }
        // what a flag's token brings with it, unless a token said otherwise
        for i in 0..options.len() {
            if !taken[i] || !matches!(options[i].kind, Kind::Flag) {
                continue;
            }
            for (name, value) in options[i].implies {
                let target = self.index(name).unwrap_or_else(|| panic!("{system}: no option '{name}'"));
                if !taken[target] {
                    self.set(name, value)?;
                }
            }
        }
        if let Some(rom) = line.rom {
            let i = self.rom_option();
            self.values[i] = Value::File(Some(rom));
        }

        let drives: Vec<usize> = self.spelled(Arg::Disk).collect();
        if line.disks.len() > drives.len() {
            return Err(match drives.len() {
                0 => format!("--disk: system '{system}' has no disk drive to put one in"),
                n => format!("--disk: system '{system}' takes it {}, and it was given {}", at_most(n), line.disks.len()),
            });
        }
        for (i, path) in drives.into_iter().zip(line.disks) {
            self.values[i] = Value::File(Some(path));
        }

        let ports: Vec<usize> = self.spelled(Arg::Serial).collect();
        if line.serial.len() > ports.len() {
            return Err(match ports.len() {
                0 => format!("--serial: system '{system}' has no spare serial port"),
                n => format!("--serial: system '{system}' takes it {}, and it was given {}", at_most(n), line.serial.len()),
            });
        }
        for (i, spec) in ports.into_iter().zip(line.serial) {
            if spec == SerialSpec::Window && !matches!(options[i].kind, Kind::Line { window: true }) {
                return Err("--serial: a window is for a 703 teletype's line; this one wants pty or tcp:PORT".into());
            }
            self.values[i] = Value::Line(Some(spec));
        }

        if let Some(path) = line.printer {
            let Some(i) = self.spelled(Arg::Printer).next() else {
                return Err(format!("--printer: system '{system}' has no printer port"));
            };
            self.values[i] = Value::File(Some(path));
        }
        if line.fast_io {
            if let Some(i) = self.spelled(Arg::FastIo).next() {
                self.values[i] = Value::Flag(true);
            }
        }
        Ok(())
    }
}

/// How often an option that fills `n` things in turn may be given.
fn at_most(n: usize) -> String {
    match n {
        1 => "once".to_string(),
        n => format!("at most {n} times"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTIONS: &[OptionSpec] = &[
        OptionSpec::rom("rom", "the memory image", "roms/x/default.bin"),
        OptionSpec::choice(
            "boot",
            "how it starts",
            &[
                Pick { name: "image", help: "a memory image", rom: None },
                Pick { name: "tape", help: "off its paper tape", rom: Some("reel") },
                Pick { name: "disc", help: "off its disc", rom: Some("a") },
            ],
        ),
        OptionSpec::file("reel", "the paper tape", None),
        OptionSpec::flag("fpu", "the floating point option").implying(&[("boot", "disc")]),
        OptionSpec::window("panel", "front panel window"),
        OptionSpec::disk("a", "drive A", Some("disks/a.img")),
        OptionSpec::disk("b", "drive B", None),
        OptionSpec::device("punch", "the paper tape punch"),
        OptionSpec::line("tty1", "teletype 1", true),
        OptionSpec::line("aux", "the auxiliary port", false),
        FAST_IO,
    ];

    fn from(line: CommandLine) -> Result<Config, String> {
        Config::from_command_line("test", OPTIONS, line)
    }

    fn tokens(sub: &str) -> Result<Config, String> {
        from(CommandLine { sub, ..Default::default() })
    }

    #[test]
    fn nothing_set_is_the_defaults() {
        let c = Config::new("test", OPTIONS);
        assert_eq!(c.rom(), Some(PathBuf::from("roms/x/default.bin")));
        assert_eq!(c.choice("boot"), "image");
        assert!(!c.flag("fpu") && !c.flag("panel") && !c.flag("fast-io"));
        assert_eq!(c.file("a"), Some(PathBuf::from("disks/a.img")));
        assert_eq!(c.given("a"), None);
        assert_eq!(c.file("b"), None);
        assert_eq!(c.line("tty1"), None);
        assert!(c.flag("punch"), "a device is there unless it is turned off");
        assert_eq!(c.subsystem(), "");
    }

    #[test]
    fn options_are_set_from_text() {
        let mut c = Config::new("test", OPTIONS);
        c.set("boot", "tape").unwrap();
        c.set("fpu", "on").unwrap();
        c.set("b", "disks/other.img").unwrap();
        c.set("tty1", "window").unwrap();
        c.set("aux", "tcp:0").unwrap();
        assert_eq!(c.choice("boot"), "tape");
        assert!(c.flag("fpu"));
        assert_eq!(c.given("b"), Some(Path::new("disks/other.img")));
        assert_eq!(c.line("tty1"), Some(&SerialSpec::Window));
        assert_eq!(c.line("aux"), Some(&SerialSpec::Tcp(0)));
        c.set("fpu", "off").unwrap();
        assert!(!c.flag("fpu"));

        assert!(c.set("boot", "drum").unwrap_err().contains("image, tape, disc"));
        assert!(c.set("fpu", "yes").unwrap_err().contains("'on' or 'off'"));
        assert!(c.set("aux", "window").unwrap_err().contains("703 teletype"));
        assert!(c.set("aux", "modem").is_err());
        assert!(c.set("drum", "on").unwrap_err().contains("no option 'drum'"));
    }

    #[test]
    fn tokens_set_flags_and_picks_in_any_order() {
        for sub in ["tape-panel-fpu", "fpu-tape-panel", "panel-fpu-tape", "panel--tape-fpu"] {
            let c = tokens(sub).unwrap();
            assert_eq!(c.choice("boot"), "tape", "{sub}");
            assert!(c.flag("fpu") && c.flag("panel"), "{sub}");
            // the machine's tokens in the order listed, the window left out
            assert_eq!(c.subsystem(), "tape-fpu", "{sub}");
        }
        // a choice's first pick is what no token gives, and may be named
        assert_eq!(tokens("image").unwrap().subsystem(), "");
    }

    #[test]
    fn a_token_twice_a_second_pick_and_junk_are_refused() {
        for sub in ["panel-panel", "fpu-panel-fpu", "tape-disc", "tape-tape", "junk", "panel-junk", "fast"] {
            let err = tokens(sub).err().unwrap_or_else(|| panic!("{sub} was taken"));
            assert!(err.contains(&format!("unknown test subsystem '{sub}'")), "{sub}: {err}");
        }
        assert!(tokens("junk").unwrap_err().contains("takes tape, disc, fpu, panel"));
    }

    #[test]
    fn r_names_the_file_the_pick_starts_from() {
        let with = |sub| from(CommandLine { sub, rom: Some("x.bin".into()), ..Default::default() }).unwrap();
        assert_eq!(with("").given("rom"), Some(Path::new("x.bin")));
        let c = with("tape");
        assert_eq!((c.given("rom"), c.given("reel")), (None, Some(Path::new("x.bin"))));
        assert_eq!(with("disc").given("a"), Some(Path::new("x.bin")));
        // and rom() is that file, the one given or its default
        assert_eq!(tokens("disc").unwrap().rom(), Some(PathBuf::from("disks/a.img")));
        assert_eq!(tokens("tape").unwrap().rom(), None);
    }

    #[test]
    fn a_flags_token_brings_its_settings_unless_a_token_says_otherwise() {
        assert_eq!(tokens("fpu").unwrap().choice("boot"), "disc");
        assert_eq!(tokens("fpu-tape").unwrap().choice("boot"), "tape");
        assert_eq!(tokens("image-fpu").unwrap().choice("boot"), "image");
        // set by name, a flag brings nothing with it
        let mut c = Config::new("test", OPTIONS);
        c.set("fpu", "on").unwrap();
        assert_eq!(c.choice("boot"), "image");
    }

    fn find(name: &str) -> Option<(&'static str, &'static [OptionSpec])> {
        (name == "test").then_some(("test", OPTIONS))
    }

    #[test]
    fn a_config_file_reads_and_writes_back() {
        let text = "# a comment\n\nmachine test\nboot = tape\n  reel = tapes/my tape.bin  \nfpu=on\n\
                    tty1 = window\naux = tcp:2000\nfast-io = on\n";
        let c = Config::parse(text, &find).unwrap().config;
        assert_eq!(c.choice("boot"), "tape");
        assert_eq!(c.given("reel"), Some(Path::new("tapes/my tape.bin")));
        assert!(c.flag("fpu") && c.flag("fast-io") && !c.flag("panel"));
        assert_eq!(c.line("aux"), Some(&SerialSpec::Tcp(2000)));
        let written = c.to_text();
        assert_eq!(
            written,
            "machine test\nboot = tape\nreel = tapes/my tape.bin\nfpu = on\ntty1 = window\naux = tcp:2000\nfast-io = on\n"
        );
        assert_eq!(Config::parse(&written, &find).unwrap(), Parsed { config: c, commands: vec![] });
        // nothing set is the machine alone
        assert_eq!(Config::new("test", OPTIONS).to_text(), "machine test\n");
        // a device turned off is what is written, and it has no token
        let off = Config::parse("machine test\npunch = off\n", &find).unwrap().config;
        assert!(!off.flag("punch"));
        assert_eq!(off.to_text(), "machine test\npunch = off\n");
        assert!(tokens("punch").is_err());
        assert!(Config::describe(OPTIONS).contains("the paper tape punch (default on)"));
        // and a command line lies over a file's settings
        let mut c = Config::parse("machine test\nboot = tape\nfpu = on\n", &find).unwrap().config;
        c.apply(CommandLine { sub: "panel", disks: vec!["one.img".into()], ..Default::default() }).unwrap();
        assert_eq!(c.to_text(), "machine test\nboot = tape\nfpu = on\npanel = on\na = one.img\n");
    }

    #[test]
    fn the_listing_names_each_option_its_values_and_its_default() {
        let listing = Config::describe(OPTIONS);
        for want in [
            "rom = FILE",
            "the memory image (default roms/x/default.bin)",
            "boot = image|tape|disc",
            "tape: off its paper tape",
            "fpu = on|off",
            "tty1 = pty|tcp:PORT|window",
            "aux = pty|tcp:PORT ",
        ] {
            assert!(listing.contains(want), "{want:?} is not in:\n{listing}");
        }
    }

    /// The lines after the settings that are not `word = value` are
    /// commands, kept as written with their line numbers.
    #[test]
    fn the_lines_after_the_settings_are_commands() {
        let text = "machine test\nfpu = on\n\n# start it\nbreak 40\n  key A=B \nwait out x = 1\nrun\n";
        let parsed = Config::parse(text, &find).unwrap();
        assert!(parsed.config.flag("fpu"));
        let want = [(5, "break 40"), (6, "key A=B"), (7, "wait out x = 1"), (8, "run")];
        assert_eq!(parsed.commands, want.map(|(n, text)| (n, text.to_string())));
    }

    #[test]
    fn a_config_files_mistakes_name_their_line() {
        for (text, want) in [
            ("boot = tape\n", "line 1: 'boot = tape' comes before the machine"),
            ("machine pdp11\n", "line 1: unknown machine 'pdp11'"),
            ("machine test\n\nboot = drum\n", "line 3: boot: 'drum' is not one of"),
            ("machine test\nrun\nfpu = on\n", "line 3: 'fpu' is set after a command"),
            ("machine test\ndrum = on\n", "line 2: test has no option 'drum'"),
            ("# nothing\n", "no machine is named"),
        ] {
            let err = Config::parse(text, &find).err().unwrap_or_else(|| panic!("{text:?} was taken"));
            assert!(err.contains(want), "{text:?}: {err}");
        }
    }

    #[test]
    fn the_file_and_line_options_fill_in_turn() {
        let c = from(CommandLine {
            sub: "",
            rom: Some("roms/x/other.bin".into()),
            disks: vec!["one.img".into(), "two.img".into()],
            serial: vec![SerialSpec::Window, SerialSpec::Pty],
            printer: None,
            fast_io: true,
        })
        .unwrap();
        assert_eq!(c.rom(), Some(PathBuf::from("roms/x/other.bin")));
        assert_eq!(c.disks(), [Some(Path::new("one.img")), Some(Path::new("two.img"))]);
        let lines: Vec<_> = c.lines().into_iter().map(|(o, spec)| (o.name, spec.cloned())).collect();
        assert_eq!(lines, [("tty1", Some(SerialSpec::Window)), ("aux", Some(SerialSpec::Pty))]);
        assert!(c.flag("fast-io"));

        // one disk is the first drive's, the second keeping what it had
        let c = from(CommandLine { disks: vec!["one.img".into()], ..Default::default() }).unwrap();
        assert_eq!(c.disks(), [Some(Path::new("one.img")), None]);
    }

    #[test]
    fn more_than_the_machine_has_is_refused() {
        let three = vec!["1".into(), "2".into(), "3".into()];
        assert!(from(CommandLine { disks: three, ..Default::default() }).unwrap_err().contains("at most 2 times"));
        let three = vec![SerialSpec::Pty; 3];
        assert!(from(CommandLine { serial: three, ..Default::default() }).unwrap_err().contains("at most 2 times"));
        // the second line takes no window
        let lines = vec![SerialSpec::Pty, SerialSpec::Window];
        assert!(from(CommandLine { serial: lines, ..Default::default() }).unwrap_err().contains("703 teletype"));
        assert!(from(CommandLine { printer: Some("out.txt".into()), ..Default::default() })
            .unwrap_err()
            .contains("no printer port"));

        const BARE: &[OptionSpec] = &[OptionSpec::rom("rom", "the rom", "r")];
        let bare = |line| Config::from_command_line("bare", BARE, line).err().unwrap();
        assert!(bare(CommandLine { disks: vec!["1".into()], ..Default::default() }).contains("no disk drive"));
        assert!(bare(CommandLine { serial: vec![SerialSpec::Pty], ..Default::default() }).contains("no spare serial port"));
        assert!(bare(CommandLine { sub: "x", ..Default::default() }).contains("takes no tokens"));
        // --fast-io on a machine that does not list it is taken and dropped
        assert!(Config::from_command_line("bare", BARE, CommandLine { fast_io: true, ..Default::default() }).is_ok());
    }
}
