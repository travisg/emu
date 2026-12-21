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
//! [`OptionSpec`]s: the rom, how it boots, which windows it opens, what is
//! in its drives and on its serial lines. A [`Config`] is one setting of
//! that list, and it is what a factory builds its machine from. `-h`, the
//! launcher's menu and the command line all read the one list.
//!
//! Every option has a name and takes its value as text ([`Config::set`]):
//! `on`/`off` for a flag, a pick's name for a choice, a path for a file,
//! `pty`, `tcp:PORT` or `window` for a line.
//!
//! The command line's own spellings are aliases for settings, resolved in
//! one place ([`Config::from_command_line`]): each token of `-s
//! name-token-token` turns on the flag or takes the pick it names, in any
//! order; `-r` is the `rom`; each `--disk` is the next drive and each
//! `--serial` the next line, in the order the options are listed.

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
    /// On or off; off unless set.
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
}

/// The command line's spelling of an option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arg {
    /// A token of `-s name-token`: the flag's name, or a pick's.
    Token,
    /// `-r`.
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
}

impl OptionSpec {
    /// The file `-r` names: a rom, or the tape or image a boot mode takes
    /// in its place.
    pub const fn rom(default: &'static str) -> OptionSpec {
        OptionSpec {
            name: "rom",
            help: "the rom, or the tape or image the boot mode takes",
            scope: Scope::Machine,
            kind: Kind::File(Some(default)),
            arg: Arg::Rom,
        }
    }

    /// One of several ways the machine is built or started.
    pub const fn choice(name: &'static str, help: &'static str, picks: &'static [Pick]) -> OptionSpec {
        OptionSpec { name, help, scope: Scope::Machine, kind: Kind::Choice(picks), arg: Arg::Token }
    }

    /// Something the machine has or has not.
    pub const fn flag(name: &'static str, help: &'static str) -> OptionSpec {
        OptionSpec { name, help, scope: Scope::Machine, kind: Kind::Flag, arg: Arg::Token }
    }

    /// A window of the machine's, opened or not.
    pub const fn window(name: &'static str, help: &'static str) -> OptionSpec {
        OptionSpec { name, help, scope: Scope::Host, kind: Kind::Flag, arg: Arg::Token }
    }

    /// A disk drive and the image in it when none is named.
    pub const fn disk(name: &'static str, help: &'static str, default: Option<&'static str>) -> OptionSpec {
        OptionSpec { name, help, scope: Scope::Machine, kind: Kind::File(default), arg: Arg::Disk }
    }

    /// A spare serial port.
    pub const fn line(name: &'static str, help: &'static str, window: bool) -> OptionSpec {
        OptionSpec { name, help, scope: Scope::Host, kind: Kind::Line { window }, arg: Arg::Serial }
    }

    /// A printer port, printing into the file named.
    pub const fn printer(help: &'static str) -> OptionSpec {
        OptionSpec { name: "printer", help, scope: Scope::Host, kind: Kind::File(None), arg: Arg::Printer }
    }
}

/// `--fast-io`, which every machine lists: one with no device timing to
/// turn off takes it and does nothing with it.
pub const FAST_IO: OptionSpec = OptionSpec {
    name: "fast-io",
    help: "devices finish i/o at once, not at real speed",
    scope: Scope::Host,
    kind: Kind::Flag,
    arg: Arg::FastIo,
};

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

/// One machine's settings: a value for each of its options.
#[derive(Clone)]
pub struct Config {
    system: &'static str,
    options: &'static [OptionSpec],
    values: Vec<Value>,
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
                Kind::Flag => Value::Flag(false),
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

    /// A file option's path only if one was named.
    pub fn given(&self, name: &str) -> Option<&Path> {
        match self.value(name) {
            (_, Value::File(given)) => given.as_deref(),
            _ => panic!("{}: '{name}' is not a file", self.system),
        }
    }

    /// The `rom` every machine has.
    pub fn rom(&self) -> PathBuf {
        self.file("rom").unwrap_or_else(|| panic!("{}: the rom has no default", self.system))
    }

    /// What a serial line is plugged into, if anything.
    pub fn line(&self, name: &str) -> Option<&SerialSpec> {
        match self.value(name) {
            (_, Value::Line(spec)) => spec.as_ref(),
            _ => panic!("{}: '{name}' is not a line", self.system),
        }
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

    /// The settings a command line stands for.
    pub fn from_command_line(
        system: &'static str,
        options: &'static [OptionSpec],
        line: CommandLine,
    ) -> Result<Config, String> {
        let mut config = Config::new(system, options);
        let mut taken = vec![false; options.len()];
        for token in line.sub.split('-').filter(|t| !t.is_empty()) {
            config
                .take_token(token, &mut taken)
                .map_err(|e| format!("unknown {system} subsystem '{}': {e}", line.sub))?;
        }
        if let Some(rom) = line.rom {
            let i = config.index("rom").unwrap_or_else(|| panic!("{system}: no rom option"));
            config.values[i] = Value::File(Some(rom));
        }

        let drives: Vec<usize> = config.spelled(Arg::Disk).collect();
        if line.disks.len() > drives.len() {
            return Err(match drives.len() {
                0 => format!("--disk: system '{system}' has no disk drive to put one in"),
                n => format!("--disk: system '{system}' takes it {}, and it was given {}", at_most(n), line.disks.len()),
            });
        }
        for (i, path) in drives.into_iter().zip(line.disks) {
            config.values[i] = Value::File(Some(path));
        }

        let ports: Vec<usize> = config.spelled(Arg::Serial).collect();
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
            config.values[i] = Value::Line(Some(spec));
        }

        if let Some(path) = line.printer {
            let Some(i) = config.spelled(Arg::Printer).next() else {
                return Err(format!("--printer: system '{system}' has no printer port"));
            };
            config.values[i] = Value::File(Some(path));
        }
        if line.fast_io {
            if let Some(i) = config.spelled(Arg::FastIo).next() {
                config.values[i] = Value::Flag(true);
            }
        }
        Ok(config)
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
        OptionSpec::rom("roms/x/default.bin"),
        OptionSpec::choice(
            "boot",
            "how it starts",
            &[
                Pick { name: "image", help: "a memory image" },
                Pick { name: "tape", help: "off its paper tape" },
                Pick { name: "disc", help: "off its disc" },
            ],
        ),
        OptionSpec::flag("fpu", "the floating point option"),
        OptionSpec::window("panel", "front panel window"),
        OptionSpec::disk("a", "drive A", Some("disks/a.img")),
        OptionSpec::disk("b", "drive B", None),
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
        assert_eq!(c.rom(), PathBuf::from("roms/x/default.bin"));
        assert_eq!(c.choice("boot"), "image");
        assert!(!c.flag("fpu") && !c.flag("panel") && !c.flag("fast-io"));
        assert_eq!(c.file("a"), Some(PathBuf::from("disks/a.img")));
        assert_eq!(c.given("a"), None);
        assert_eq!(c.file("b"), None);
        assert_eq!(c.line("tty1"), None);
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
        assert_eq!(c.rom(), PathBuf::from("roms/x/other.bin"));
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

        const BARE: &[OptionSpec] = &[OptionSpec::rom("r")];
        let bare = |line| Config::from_command_line("bare", BARE, line).err().unwrap();
        assert!(bare(CommandLine { disks: vec!["1".into()], ..Default::default() }).contains("no disk drive"));
        assert!(bare(CommandLine { serial: vec![SerialSpec::Pty], ..Default::default() }).contains("no spare serial port"));
        assert!(bare(CommandLine { sub: "x", ..Default::default() }).contains("takes no tokens"));
        // --fast-io on a machine that does not list it is taken and dropped
        assert!(Config::from_command_line("bare", BARE, CommandLine { fast_io: true, ..Default::default() }).is_ok());
    }
}
