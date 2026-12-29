// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The table of supported machines.
//!
//! Generalizes the C++ `System::GetSupportedSystems`. Adding a machine means
//! adding one entry here; per AGENTS.md, system and rom metadata must not be
//! hardcoded anywhere else (the help text and the `--launch` menu are
//! generated from this table). What can be chosen about a machine is its
//! entry's `options` (`config.rs`), and a factory builds from one setting
//! of them.

use crate::bus::Bus;
use crate::console::serial::{self, SerialSpec};
use crate::console::{ConsoleEndpoint, Display};
use crate::cpu::Cpu;
use crate::system::config::{CommandLine, Config, Kind, OptionSpec, Parsed, Pick, Scope, FAST_IO};
use crate::system::{altair680, altair8800, decmate2, kaypro, obc6809, pdp8, ray703, rc2014, sys09};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc};
use crate::emulator::Control;

/// Everything built for one machine: a core, the bus it drives, and -- if it
/// has a screen -- the display handle the main-thread frontend renders from.
pub struct Machine {
    pub cpu: Box<dyn Cpu + Send>,
    pub bus: Box<dyn Bus + Send>,
    /// `None` for terminal-only machines, which use the console's serial
    /// output instead.
    pub display: Option<Display>,
    /// A machine that wants real time whatever the registry says sets its
    /// clock rate here (a live front panel is meaningless uncapped). `None`
    /// leaves the default to the registry's `clock_hz`; the command line
    /// overrides either way.
    pub throttle_hz: Option<u64>,
    /// The run loop's control channel, both ends, when the machine has a
    /// front panel or drive doors in its window: the window already holds
    /// a clone of the sender inside `display`, and `main` hands the
    /// receiver to the `Emulator`.
    pub control: Option<ControlChannel>,
    /// A handle on the panel's shared lamp state, for
    /// `Emulator::set_panel_state` -- the run loop publishes whether the
    /// machine is halted, which lights the HALT indicator's red lens.
    /// The frontend's own handle rides inside `display`.
    pub panel: Option<Box<dyn crate::console::RunLamp>>,
}

/// Both ends of the run loop's control channel.
pub struct ControlChannel {
    pub tx: mpsc::Sender<Control>,
    pub rx: mpsc::Receiver<Control>,
    /// Raised when the window first sends anything, by one that seldom does:
    /// until then the run loop looks at this and not at the channel, which
    /// would cost a flat-out run a fifth of its speed.
    pub wake: Option<Arc<AtomicBool>>,
}

/// Open the one spare serial line of a machine that has one, if the
/// settings plug it into anything, and announce where it is.
fn open_serial(config: &Config) -> io::Result<Option<ConsoleEndpoint>> {
    let Some((option, Some(spec))) = config.lines().into_iter().next() else {
        return Ok(None);
    };
    let (endpoint, place) = serial::open(spec)?;
    println!("serial: {} is on {place}", option.help);
    Ok(Some(endpoint))
}

type FactoryFn = fn(&Config, ConsoleEndpoint) -> io::Result<Machine>;

pub struct SystemDescriptor {
    pub name: &'static str,
    /// One line for `-h`: what the machine is and what it boots.
    pub title: &'static str,
    pub cpu: &'static str,
    /// How the machine's numbers are written, which a config file's
    /// commands are read in: the core's own radix, held to it by a test.
    pub radix: crate::cpu::Radix,
    pub factory: FactoryFn,
    /// The real machine's clock rate, used by a bare `--throttle`. `None`
    /// until the rate is verified *and* the core reports cycle counts --
    /// throttling a core that reports none is an announced no-op.
    pub clock_hz: Option<u64>,
    /// The processor and its speed in words, for a machine whose `clock_hz`
    /// is no clock of its but the unit its instructions are timed in.
    pub speed: Option<&'static str>,
    /// What can be chosen about the machine: the one list `-h`, the
    /// launcher and the command line read, and the factory's settings are
    /// of. Every machine lists a `rom` and `fast-io`.
    pub options: &'static [OptionSpec],
    /// Tokens of `-s` that are refused with a pointer elsewhere.
    pub refused: &'static [(&'static str, &'static str)],
    /// What `--launch` offers for this machine.
    pub launch: Launch,
}

/// The launcher's view of a machine: the ways to start it and where the
/// files each one takes are looked for. `src/launcher` scans for them and
/// knows nothing about any machine beyond this.
pub struct Launch {
    /// The machine as the launcher's list names it.
    pub name: &'static str,
    pub modes: &'static [LaunchMode],
    /// Files every mode needs besides what it picks. A mode that picks no
    /// rom needs the default rom as well, without its being listed here.
    pub needs: &'static [&'static str],
    /// The drives that can have something in them beside what a mode picks.
    pub drives: &'static [LaunchDrive],
}

/// A drive the launcher offers to fill, whatever the mode.
pub struct LaunchDrive {
    /// The option that names what is in it, which `--set` sets.
    pub option: &'static str,
    pub files: Files,
    /// A file to offer though it is not there, since the machine makes it.
    pub makes: Option<&'static str>,
}

impl SystemDescriptor {
    /// The rom the machine runs when `-r` names none.
    pub fn default_rom(&self) -> &'static str {
        match self.spelled(crate::system::config::Arg::Rom).next().map(|o| &o.kind) {
            Some(Kind::File(Some(rom))) => rom,
            _ => panic!("{}: no rom option with a default", self.name),
        }
    }

    /// The processor and how fast it goes, as `-h` and the launcher have it.
    pub fn cpu_and_speed(&self) -> String {
        match (self.speed, self.clock_hz) {
            (Some(speed), _) => speed.to_string(),
            (None, Some(hz)) => format!("{} at {}", self.cpu, fmt_hz(hz)),
            (None, None) => self.cpu.to_string(),
        }
    }

    /// The tokens `-s` takes after the name, each with what it does.
    pub fn tokens(&self) -> Vec<(&'static str, &'static str)> {
        Config::tokens(self.options)
    }

    /// The window tokens, which compose with every launch mode.
    pub fn windows(&self) -> Vec<(&'static str, &'static str)> {
        self.options
            .iter()
            .filter(|o| matches!(o.kind, Kind::Flag) && o.scope == Scope::Host && o.arg == crate::system::config::Arg::Token)
            .map(|o| (o.name, o.help))
            .collect()
    }

    /// The options the command line spells `arg`, in the order listed.
    pub fn spelled(&self, arg: crate::system::config::Arg) -> impl Iterator<Item = &'static OptionSpec> {
        self.options.iter().filter(move |o| o.arg == arg)
    }

    /// The spare serial ports in `--serial`'s order: what each is, and
    /// whether it can have a window of its own.
    pub fn serial_ports(&self) -> Vec<(&'static str, bool)> {
        self.spelled(crate::system::config::Arg::Serial)
            .map(|o| (o.help, matches!(o.kind, Kind::Line { window: true })))
            .collect()
    }

    /// The machine with nothing set.
    pub fn defaults(&self) -> Config {
        Config::new(self.name, self.options)
    }

    /// The settings a command line stands for, over the defaults;
    /// `line.sub` is what followed the name in `-s`.
    pub fn config(&self, line: CommandLine) -> Result<Config, String> {
        let mut config = self.defaults();
        self.apply(&mut config, line)?;
        Ok(config)
    }

    /// Lay a command line over this machine's settings.
    pub fn apply(&self, config: &mut Config, line: CommandLine) -> Result<(), String> {
        for token in line.sub.split('-') {
            if let Some((_, why)) = self.refused.iter().find(|(t, _)| *t == token) {
                return Err(why.to_string());
            }
        }
        config.apply(line)
    }
}

/// One way of starting a machine: a subsystem and what it is given.
pub struct LaunchMode {
    /// The subsystem token, "" for the plain machine.
    pub variant: &'static str,
    /// What one of this mode's files is, as the launcher lists it.
    pub what: &'static str,
    pub media: Media,
    /// How to come by the files when there are none.
    pub fetch: &'static str,
}

/// Which file a mode picks, and so which option carries it.
pub enum Media {
    /// Nothing to pick: the machine runs its default rom.
    Fixed,
    /// Nothing to pick, and what the machine then starts is not a rom but
    /// what this says.
    Unnamed(&'static str),
    /// The file goes to `-r`.
    Rom(Files),
    /// The file goes to `--disk`, and the machine runs the rom named: its
    /// default rom, or the one its factory runs for this mode instead.
    Disk(Files, &'static str),
}

/// Where a mode's files are looked for: the plain files in `dirs` (relative
/// to the directory the emulator runs from, as the default rom is) with one
/// of `exts`, any case, `name_has` somewhere in the name, and a size `size`
/// allows.
pub struct Files {
    pub dirs: &'static [&'static str],
    pub exts: &'static [&'static str],
    pub name_has: &'static str,
    pub size: FileSize,
}

pub enum FileSize {
    Any,
    Exactly(u64),
    AtLeast(u64),
}

impl FileSize {
    pub fn allows(&self, len: u64) -> bool {
        match *self {
            FileSize::Any => true,
            FileSize::Exactly(n) => len == n,
            FileSize::AtLeast(n) => len >= n,
        }
    }
}

const FETCH_ROMS: &str = "tools/fetch-roms.py";

/// The Kaypro II's floppies, for either drive.
const KAYPRO_FILES: Files =
    Files { dirs: &["disks"], exts: &["img"], name_has: "", size: FileSize::Exactly(crate::dev::wd1793::IMAGE_SIZE) };

/// The DECmate II's diskettes, which go in any of its drives.
const RX50_FILES: Files = Files { dirs: &["disks"], exts: &["td0", "rx50"], name_has: "", size: FileSize::Any };

/// A rate as `-h` and the launcher show it: 1843200 is "1.8432 MHz".
pub fn fmt_hz(hz: u64) -> String {
    let (div, unit) = if hz >= 1_000_000 { (1e6, "MHz") } else if hz >= 1_000 { (1e3, "kHz") } else { (1.0, "Hz") };
    let n = format!("{:.4}", hz as f64 / div);
    format!("{} {unit}", n.trim_end_matches('0').trim_end_matches('.'))
}

/// The console's VT100 in a window: the screen is the endpoint's sink from
/// here on, the debug port's tap surviving the change. No pacing of its
/// own: it shows what the guest writes as fast as the machine's line
/// carries it, which the PDP-8's does at a baud rate and the Altairs' ACIAs
/// at once.
fn console_vt100(console: &mut ConsoleEndpoint) -> crate::console::vt100::Screen {
    let screen = crate::console::vt100::Screen::new();
    console.set_output(Box::new(screen.clone()));
    screen
}

/// An Altair's front panel: the lamps' state, the switches' channel to the
/// run loop and the run lamp.
fn altair_panel(state: &crate::console::AltairPanel) -> (crate::console::AltairPanelDisplay, ControlChannel, Box<dyn crate::console::RunLamp>) {
    let (ctl_tx, ctl_rx) = mpsc::channel();
    let display =
        crate::console::AltairPanelDisplay { panel: state.clone(), control: crate::console::PanelControl(ctl_tx.clone()) };
    (display, ControlChannel { tx: ctl_tx, rx: ctl_rx, wake: None }, Box::new(state.clone()))
}

fn build_altair680(config: &Config, mut console: ConsoleEndpoint) -> io::Result<Machine> {
    let panel = config.flag("panel");
    let vt100 = config.flag("vt100").then(|| console_vt100(&mut console));
    let straps = if config.flag("noterm") { altair680::STRAP_NO_TERMINAL } else { 0 };
    // the operator loads the tape through the monitor's L, at a terminal
    let tape = (config.choice("boot") == "basic").then(|| config.path("tape"));
    if tape.is_some() && straps != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "altair680: BASIC's tape loads through the monitor, which noterm straps out",
        ));
    }
    let bus = altair680::Altair680::open(&config.path("rom"), tape.as_deref(), straps, console)?;
    let mut cpu = crate::cpu::m6800::Cpu6800::new();
    let (mut panel_display, mut control, mut run_lamp, mut throttle_hz) = (None, None, None, None);
    if panel {
        let state = crate::console::AltairPanel::new();
        cpu.attach_panel(state.clone());
        let (d, c, l) = altair_panel(&state);
        (panel_display, control, run_lamp) = (Some(d), Some(c), Some(l));
        // a live panel wants real time, as the 703's and the 8800's do
        throttle_hz = Some(ALTAIR680_CLOCK_HZ);
    }
    let display = (panel || vt100.is_some())
        .then_some(Display::Altair680 { title: "MITS Altair 680b", panel: panel_display, vt100 });
    Ok(Machine { cpu: Box::new(cpu), bus: Box::new(bus), display, throttle_hz, control, panel: run_lamp })
}

/// The 680 ran its 6800 at 500 kHz -- MITS shipped it slow to suit the
/// memory it came with.
const ALTAIR680_CLOCK_HZ: u64 = 500_000;

/// Each drive's disk, drive 0's the default floppy when none is named. A
/// default that is not there leaves the drive empty, and the boot loader
/// waiting for it, as a machine with its door open would.
fn mount_altair8800_disks(bus: &mut altair8800::Altair8800, config: &Config) -> io::Result<()> {
    let disks = config.disks();
    if !bus.has_disk_controller() {
        if disks.iter().any(Option::is_some) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "this 8800 has no disk drive; altair8800-disk has"));
        }
        return Ok(());
    }
    if disks[0].is_none() {
        let default = Path::new(altair8800::DEFAULT_DISK);
        if default.exists() {
            bus.mount_disk(0, default)?;
        } else {
            println!("88-DCDD: drive 0 is empty: {} is not there (tools/fetch-roms.py)", default.display());
        }
    }
    for (drive, path) in disks.iter().enumerate() {
        if let Some(path) = path {
            bus.mount_disk(drive, path)?;
        }
    }
    Ok(())
}

fn build_altair8800(config: &Config, mut console: ConsoleEndpoint) -> io::Result<Machine> {
    let panel = config.flag("panel");
    let vt100 = config.flag("vt100").then(|| console_vt100(&mut console));
    // What the machine is built around, as its constructor names it: a
    // BASIC tape for the bootstrap keyed for it, a memory image with or
    // without the disk controller, or the controller and its boot PROM.
    let refuse = |why: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, format!("altair8800: {why}")));
    let (sub, rom) = match (config.choice("boot"), config.flag("disk")) {
        ("image", disk) => match config.given("image") {
            Some(image) => (if disk { "image-disk" } else { "image" }, image.to_path_buf()),
            None => return refuse("boot=image needs the image: -r FILE"),
        },
        ("prom", true) => {
            if config.given("prom").is_none() {
                println!("boot prom is {}", altair8800::DBL_ROM);
            }
            ("disk", config.path("prom"))
        }
        ("prom", false) => return refuse("the boot PROM is the disk machine's: altair8800-disk"),
        (basic, false) => (basic, config.path("tape")),
        (_, true) => {
            return refuse("a BASIC tape beside the disk controller is not built: altair8800-disk or altair8800-image-disk")
        }
    };
    let mut bus = altair8800::Altair8800::new(&rom, console, sub)?;
    mount_altair8800_disks(&mut bus, config)?;
    if let Some(line) = open_serial(config)? {
        bus.attach_serial(line);
    }
    let mut cpu = crate::cpu::i8080::Cpu8080::new();
    let (mut panel_display, mut control, mut run_lamp, mut throttle_hz) = (None, None, None, None);
    if panel {
        let state = crate::console::AltairPanel::new();
        cpu.attach_panel(state.clone());
        bus.attach_panel(state.clone());
        let (d, c, l) = altair_panel(&state);
        (panel_display, control, run_lamp) = (Some(d), Some(c), Some(l));
        // a live panel wants real time, as the 703's does
        throttle_hz = Some(altair8800::CLOCK_HZ);
    }
    let display = (panel || vt100.is_some())
        .then_some(Display::Altair8800 { title: "MITS Altair 8800", panel: panel_display, vt100 });
    Ok(Machine { cpu: Box::new(cpu), bus: Box::new(bus), display, throttle_hz, control, panel: run_lamp })
}

fn build_rc2014(config: &Config, console: ConsoleEndpoint) -> io::Result<Machine> {
    let mut bus = rc2014::Rc2014::new(&config.path("rom"), console, &config.subsystem())?;
    if config.flag("fast-io") {
        bus.set_fast_io();
    }
    // The card mounts like the Kaypro's floppy: the one named or the fixed
    // name under disks/, non-fatal, gitignored. Only the cpm build has the
    // slot; the classic leaves the option unread.
    if bus.has_compact_flash() {
        if let Some(card) = config.file("card") {
            bus.mount_compact_flash(&card);
        }
    }
    if let Some(line) = open_serial(config)? {
        bus.attach_serial(line);
    }
    Ok(Machine {
        cpu: Box::new(crate::cpu::z80::CpuZ80::new()),
        bus: Box::new(bus),
        display: None,
        throttle_hz: None,
        control: None,
        panel: None,
    })
}

fn build_sys09(config: &Config, console: ConsoleEndpoint) -> io::Result<Machine> {
    Ok(Machine {
        cpu: Box::new(crate::cpu::m6809::Cpu6809::new()),
        bus: Box::new(sys09::System09::new(&config.path("rom"), console, &config.subsystem())?),
        display: None,
        throttle_hz: None,
        control: None,
        panel: None,
    })
}

fn build_obc6809(config: &Config, console: ConsoleEndpoint) -> io::Result<Machine> {
    let mut bus = obc6809::Obc6809::new(&config.path("rom"), console, &config.subsystem())?;
    if config.flag("fast-io") {
        bus.set_fast_io();
    }
    Ok(Machine {
        cpu: Box::new(crate::cpu::m6809::Cpu6809::new()),
        bus: Box::new(bus),
        display: None,
        throttle_hz: None,
        control: None,
        panel: None,
    })
}

/// A PDP-8 as its settings put it together: the processor, the core it was
/// ordered with, the console, and each device that has not been left out.
fn build_pdp8(config: &Config, mut console: ConsoleEndpoint) -> io::Result<Machine> {
    use crate::dev::pdp8::{Device8, Kl8e, Pc8e};
    let invalid = |e: String| io::Error::new(io::ErrorKind::InvalidInput, format!("pdp8: {e}"));
    let fields = match config.choice("memory") {
        "4k" => 1,
        "8k" => 2,
        "12k" => 3,
        "16k" => 4,
        "20k" => 5,
        "24k" => 6,
        "28k" => 7,
        _ => 8,
    };
    let mut bus = pdp8::Pdp8::new(fields);
    // The console: a teletype on the terminal, or a VT100 in a window, each
    // at its own rate unless one is named.
    let vt100 = config.flag("vt100").then(|| console_vt100(&mut console));
    let mut kl8e = Kl8e::new(console);
    if vt100.is_some() {
        kl8e = kl8e.with_lower_case();
    }
    match config.choice("baud") {
        "auto" if vt100.is_some() => kl8e.set_baud(9600),
        "auto" => {}
        baud => kl8e.set_baud(baud.parse().expect("the picks are numbers")),
    }
    bus.attach(Box::new(kl8e)).map_err(invalid)?;
    match (config.flag("pc8e"), config.given("reader")) {
        (true, tape) => {
            let mut pc8e = Pc8e::new();
            if let Some(tape) = tape {
                let frames = std::fs::read(tape)
                    .map_err(|e| io::Error::new(e.kind(), format!("reader {}: {e}", tape.display())))?;
                pc8e.load_tape(frames);
                println!("pdp8: {} is in the high-speed reader.", tape.display());
            }
            bus.attach(Box::new(pc8e)).map_err(invalid)?;
        }
        (false, Some(_)) => return Err(invalid("a tape for the reader, and no reader: pc8e is off".into())),
        (false, None) => {}
    }
    // The disk control and a pack in each drive that names one. A pack
    // that was named has to be there; drive 0's default is looked for, and
    // a drive it is not in stays empty unless the machine is to boot off it.
    let boot = config.choice("boot");
    let named: Vec<(usize, Option<PathBuf>, bool)> = ["rk0", "rk1", "rk2", "rk3"]
        .iter()
        .enumerate()
        .map(|(drive, name)| (drive, config.file(name), config.given(name).is_some() || (drive == 0 && boot == "rk")))
        .collect();
    if config.flag("rk8e") {
        let mut rk8e = crate::dev::rk8e::Rk8e::new();
        for (drive, path, wanted) in named {
            let Some(path) = path else {
                continue;
            };
            if !wanted && !path.is_file() {
                continue;
            }
            let image = crate::console::DiskImage::open(path.clone()).map_err(|e| {
                io::Error::new(io::ErrorKind::NotFound, format!("pdp8: RK05 drive {drive}: {e} (tools/fetch-roms.py)"))
            })?;
            rk8e.mount(drive, Some(image)).map_err(invalid)?;
            println!("pdp8: RK05 drive {drive} has {}.", path.display());
        }
        bus.attach(Box::new(rk8e)).map_err(invalid)?;
    } else if boot == "rk" || named.iter().any(|(drive, _, wanted)| *wanted && *drive != 0) {
        return Err(invalid("a pack, and no disk control: rk8e is off".into()));
    }
    if config.flag("fast-io") {
        bus.set_fast_io();
    }
    let model = match config.choice("cpu") {
        "8i" => crate::cpu::pdp8::Model::Pdp8i,
        "6120" => crate::cpu::pdp8::Model::Hd6120,
        _ => crate::cpu::pdp8::Model::Pdp8e,
    };
    let cmos = model == crate::cpu::pdp8::Model::Hd6120;
    let mut cpu = crate::cpu::pdp8::Cpu8::with_model(model);
    if config.flag("eae") {
        if cmos {
            return Err(invalid("eae is a set of boards for the 8/E and 8/I; the 6120 has none".into()));
        }
        cpu = cpu.with_eae();
    }
    // with panel memory the program there runs first, and starts main memory's
    let starting = |at: u16| match config.given("panelmem") {
        Some(_) => "the panel program starts it".to_string(),
        None => format!("starting at {at:04o}"),
    };
    if let Some(tape) = config.given("panelmem") {
        if !cmos {
            return Err(invalid("panelmem is the 6120's, and wants cpu = 6120".into()));
        }
        let frames = std::fs::read(tape).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", tape.display())))?;
        let words = bus.fit_panel_memory(&frames).map_err(|e| invalid(format!("{}: {e}", tape.display())))?;
        println!("pdp8: {words} words of {} are in panel memory.", tape.display());
        cpu = cpu.with_panel_memory();
    }
    // The front panels, each in a window, on one set of lamps and switches:
    // fed by the core, their keys on the run loop's channel. A live panel
    // wants real time, as the others do.
    let (mut panel8i, mut panel8e, mut control, mut run_lamp, mut throttle_hz) = (None, None, None, None, None);
    if config.flag("panel") || config.flag("panel8e") {
        let state = crate::console::Pdp8Panel::new();
        cpu.attach_panel(state.clone());
        let (ctl_tx, ctl_rx) = mpsc::channel();
        let panel = |token| {
            config.flag(token).then(|| crate::console::Pdp8PanelDisplay {
                panel: state.clone(),
                control: crate::console::PanelControl(ctl_tx.clone()),
            })
        };
        (panel8i, panel8e) = (panel("panel"), panel("panel8e"));
        control = Some(ControlChannel { tx: ctl_tx, rx: ctl_rx, wake: None });
        run_lamp = Some(Box::new(state) as Box<dyn crate::console::RunLamp>);
        throttle_hz = Some(crate::cpu::pdp8::CLOCK_HZ);
    }
    let display = (panel8i.is_some() || panel8e.is_some() || vt100.is_some())
        .then_some(Display::Pdp8 { title: "DEC PDP-8", panel8i, panel8e, vt100 });
    match boot {
        // The operator read a program in with the binary loader and
        // started it at 0200; the factory stands in for both.
        "bin" => {
            let Some(tape) = config.given("tape") else {
                return Err(invalid("pdp8-bin needs the tape to load: -r FILE".into()));
            };
            let frames =
                std::fs::read(tape).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", tape.display())))?;
            let words = bus.load_bin(&frames).map_err(|e| invalid(format!("{}: {e}", tape.display())))?;
            println!("pdp8: {words} words loaded off {}; {}.", tape.display(), starting(pdp8::START));
            cpu.set_start(0, pdp8::START);
        }
        // The RK8-E's bootstrap, the two words an operator keyed in at 30:
        // with everything clear, DLAG reads block 0 of drive 0 into
        // location 0 on, and the jump to itself waits for the block to
        // land on it.
        _ => {
            for (at, word) in pdp8::RK_BOOTSTRAP {
                bus.set_word(at, word);
            }
            let start = pdp8::RK_BOOTSTRAP[0].0 as u16;
            println!("pdp8: the RK8-E bootstrap is keyed in; {}.", starting(start));
            cpu.set_start(0, start);
        }
    }
    Ok(Machine { cpu: Box::new(cpu), bus: Box::new(bus), display, throttle_hz, control, panel: run_lamp })
}

/// The host's local time of day, in the 703 clock's tenths of a
/// millisecond since midnight; midnight if the host cannot say.
fn host_time_of_day() -> u32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let t = now.as_secs() as libc::time_t;
    // SAFETY: localtime_r writes only the tm it is given.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return 0;
    }
    let secs = (tm.tm_hour * 3600 + tm.tm_min * 60 + tm.tm_sec) as u32;
    secs * 10_000 + now.subsec_micros() / 100
}

fn build_ray703(config: &Config, mut console: ConsoleEndpoint) -> io::Result<Machine> {
    // The windows are the factory's: the machine knows nothing about
    // displays, and takes the boot mode and the file it starts from.
    let (panel, tty, tape) = (config.flag("panel"), config.flag("tty"), config.flag("tape"));
    let boot = config.choice("boot");
    let (sub, start) = match boot {
        "ptb" => ("ptb", config.path("reader")),
        "load" => ("load", config.path("disc0")),
        _ => ("", config.path("image")),
    };

    let mut cpu = crate::cpu::ray703::Cpu703::new();

    let mut throttle_hz = None;
    let mut control = None;
    let mut panel_state = None;
    let mut rack = None;
    let mut panel_display = None;
    if panel {
        let state = crate::console::PanelState::new();
        cpu.attach_panel(state.clone());
        // ...one clone for the run loop's halt reporting...
        panel_state = Some(state.clone());
        // ...and switch actuations flow frontend -> run loop over this channel
        let (ctl_tx, ctl_rx) = mpsc::channel();
        // the rack lamps under the console, fed by the disc controller
        let rack_state = crate::console::DiscRackState::new();
        rack = Some(rack_state.clone());
        panel_display = Some(crate::console::PanelDisplay {
            panel: state,
            control: crate::console::PanelControl(ctl_tx.clone()),
            rack: rack_state,
        });
        control = Some(ControlChannel { tx: ctl_tx, rx: ctl_rx, wake: None });
        // A live panel is meaningless uncapped -- the lamps would be a
        // uniform blur -- so a panel machine asks for real time even if its
        // registry entry names no clock rate to default to. --no-throttle on
        // the command line still overrides.
        throttle_hz = Some(crate::cpu::ray703::CLOCK_HZ);
    }
    let mut tty_display = None;
    if tty {
        // The teletype window replaces stdout as the endpoint's sink: from
        // here on the guest's serial output prints on this paper and
        // nowhere else. Deliberately no throttle_hz of its own -- the
        // device pacing already types at ten characters a second, and
        // --no-throttle blasts the paper exactly as it blasts the terminal.
        let paper = crate::console::Paper::new();
        console.set_output(Box::new(paper.clone()));
        tty_display = Some(crate::console::TtyDisplay { paper, line: None });
    }

    let mut bus = ray703::Ray703::new(&start, console, sub)?;
    // A tape named for a machine PTB is not loading waits in the high speed
    // reader for whatever the machine runs to read it.
    if let (false, Some(tape)) = (boot == "ptb", config.given("reader")) {
        let frames =
            std::fs::read(tape).map_err(|e| io::Error::new(e.kind(), format!("tape {}: {e}", tape.display())))?;
        bus.load_tape(0, frames).map_err(io::Error::other)?;
        println!("703: {} is in the high speed reader.", tape.display());
    }
    // The one thing the 703 needs that the other machines don't: an operator
    // at the front panel. PTB is keyed in with the index register preset to
    // the load origin, and a booted tape's start address keyed into the PC,
    // so the factory stands in for the operator's hands.
    let preset = bus.preset();
    if let Some(ixr) = preset.index {
        cpu.set_index(ixr);
    }
    cpu.set_start(preset.start);
    // The operator set the time-of-day clock from its panel and started it;
    // the host's local time is what an operator would have set.
    bus.set_time_of_day(host_time_of_day());
    // Each teletype's line that is plugged in: a window of its own -- the
    // paper its sink, the window's keys its keyboard -- or a line to the
    // host.
    let mut terminals = Vec::new();
    for (n, (option, spec)) in config.lines().into_iter().enumerate() {
        let Some(spec) = spec else {
            continue;
        };
        let port = option.help;
        let line = if *spec == SerialSpec::Window {
            let paper = crate::console::Paper::new();
            let (keys, rx) = mpsc::channel();
            terminals.push(crate::console::TtyDisplay { paper: paper.clone(), line: Some((n + 1, keys)) });
            println!("serial: {port} is in a window");
            ConsoleEndpoint::new(rx, Box::new(paper))
        } else {
            let (line, place) = serial::open(spec)?;
            println!("serial: {port} is on {place}");
            line
        };
        bus.attach_terminal(n + 1, line);
    }
    // The tapes in a window, asking for no real time of its own: what the
    // devices publish, attached after Ray703::new, which may have threaded
    // -r through the reader already; and the operator's hands, on the
    // panel's control channel or one of their own.
    let tape_display = tape.then(|| {
        let deck = crate::console::TapeDeckState::new();
        bus.attach_tape_deck(deck.clone());
        let tx = control.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            ControlChannel { tx, rx, wake: None }
        });
        crate::console::TapeDisplay { deck, control: crate::console::TapeControl(tx.tx.clone()) }
    });
    let display = (panel || tty || tape || !terminals.is_empty()).then_some(Display::Ray703 {
        title: "Raytheon 703",
        panel: panel_display,
        tty: tty_display,
        terminals,
        tape: tape_display,
    });
    if config.flag("fast-io") {
        bus.set_fast_io();
    }
    // Attach before the mounting loop lights the ONLINE lamps -- though
    // attach_rack syncs from whatever is mounted, so the load subsystem's
    // unit 0 (mounted inside Ray703::new) is caught either way.
    if let Some(rack) = &rack {
        bus.attach_disc_rack(rack.clone());
    }
    // The disc images mount like the Kaypro's floppy: by default fixed
    // names under disks/, gitignored, and one that simply is not there is
    // a drive that was never installed and stays silent. A disc that was
    // named has to mount. The load boot has already put its disc in unit 0.
    for unit in 0..crate::dev::disc74601::DISC_UNITS {
        if sub == "load" && unit == 0 {
            continue;
        }
        let name = format!("disc{unit}");
        match config.given(&name) {
            Some(path) => {
                if !bus.mount_disc(unit, path) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "could not mount '{}' on disc unit {unit} (missing, unreadable, \
                             or not exactly 770,048 bytes)",
                            path.display()
                        ),
                    ));
                }
            }
            None => {
                bus.mount_disc(unit, &config.path(&name));
            }
        }
    }

    Ok(Machine {
        cpu: Box::new(cpu),
        bus: Box::new(bus),
        display,
        throttle_hz,
        control,
        panel: panel_state.map(|p| Box::new(p) as Box<dyn crate::console::RunLamp>),
    })
}

/// A DECmate II: the boot rom's three chips and the character generator.
fn build_decmate2(config: &Config, console: ConsoleEndpoint) -> io::Result<Machine> {
    let chip = |name| {
        let path = config.path(name);
        std::fs::read(&path)
            .map_err(|e| io::Error::new(e.kind(), format!("decmate2: {}: {e} (tools/fetch-roms.py)", path.display())))
    };
    let invalid = |e: String| io::Error::new(io::ErrorKind::InvalidInput, format!("decmate2: {e}"));
    let rom = decmate2::DecmateII::assemble_rom([&chip("rom")?, &chip("rom2")?, &chip("rom3")?]).map_err(invalid)?;
    let font = chip("chargen")?;
    if font.len() != decmate2::FONT_BYTES {
        return Err(invalid(format!("the character generator is {} bytes, not {}", decmate2::FONT_BYTES, font.len())));
    }
    let mut bus = decmate2::DecmateII::new(rom, console);
    if config.flag("fast-io") {
        bus.set_fast_io();
    }
    let mut boots = false;
    if let Some(path) = config.given("hd") {
        boots = bus.fit_hard_disk(path.to_path_buf()).map_err(invalid)?;
    }
    // Drive A's default is looked for, and one that was named has to be there.
    // The rom starts a diskette before the hard disk, so the default stays out
    // of the way of a hard disk that can be started.
    for (drive, name) in ["a", "b", "c", "d"].into_iter().enumerate() {
        let Some(path) = config.file(name).filter(|p| config.given(name).is_some() || !boots && p.is_file()) else {
            continue;
        };
        let image = crate::console::DiskImage::open(path).map_err(invalid)?;
        bus.change_disk(drive, Some(image)).map_err(invalid)?;
    }
    let view = crate::console::decmate_view::DecmateView::new(bus.screen(), font);
    // the clicks on the strip under the screen, as the Kaypro's doors
    let (ctl_tx, ctl_rx) = mpsc::channel();
    let wake = Arc::new(AtomicBool::new(false));
    Ok(Machine {
        display: Some(Display::DecmateII {
            title: "DECmate II",
            view,
            keys: bus.keys(),
            bell: bus.bell(),
            lamps: bus.lamps(),
            keyboard: config.flag("keyboard"),
            drives: crate::console::DriveStripDisplay {
                lights: bus.lights(),
                control: crate::console::DriveControl(ctl_tx.clone()),
                panel: crate::console::PanelControl(ctl_tx.clone()),
                wake: Arc::clone(&wake),
            },
        }),
        cpu: Box::new(decmate2::DecmateII::cpu()),
        bus: Box::new(bus),
        throttle_hz: None,
        control: Some(ControlChannel { tx: ctl_tx, rx: ctl_rx, wake: Some(wake) }),
        panel: None,
    })
}

fn build_kaypro(config: &Config, console: ConsoleEndpoint) -> io::Result<Machine> {
    let floppy = config.file("a").unwrap_or_else(|| PathBuf::from(kaypro::DEFAULT_FLOPPY));
    // The window's drive doors reach the machine over the run loop's
    // control channel, as the 703's panel switches do: the window holds
    // the sender inside the display, the run loop gets the receiver.
    let (ctl_tx, ctl_rx) = mpsc::channel();
    let drives = crate::console::DriveBayDisplay {
        state: crate::console::DriveBayState::new(),
        control: crate::console::DriveControl(ctl_tx.clone()),
    };
    let (mut bus, display) = kaypro::Kaypro::new(
        &config.path("rom"),
        Path::new(kaypro::VIDEO_ROM),
        &floppy,
        Path::new(kaypro::DEFAULT_FLOPPY),
        console,
        drives,
    )?;
    if config.flag("fast-io") {
        bus.set_fast_io();
    }
    // drive B's disk goes in through the door a disk changes by, which
    // judges it as it would any
    if let Some(b) = config.given("b") {
        let image = crate::console::DiskImage::open(b.to_path_buf()).map_err(io::Error::other)?;
        bus.change_disk(1, Some(image)).map_err(io::Error::other)?;
    }
    if let Some(line) = open_serial(config)? {
        bus.attach_serial(line);
    }
    // appended to, so a printout runs on from the last session's like
    // paper in a printer
    if let Some(path) = config.given("printer") {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| io::Error::new(e.kind(), format!("--printer {}: {e}", path.display())))?;
        println!("printer: {} prints into {}", kaypro::PRINTER_PORT_NAME, path.display());
        bus.attach_printer(Box::new(file));
    }
    Ok(Machine {
        cpu: Box::new(crate::cpu::z80::CpuZ80::new()),
        bus: Box::new(bus),
        display: Some(display),
        throttle_hz: None,
        control: Some(ControlChannel { tx: ctl_tx, rx: ctl_rx, wake: None }),
        panel: None,
    })
}

pub static SYSTEMS: &[SystemDescriptor] = &[
    SystemDescriptor {
        name: "6809",
        title: "System09: Microsoft BASIC on a 6809",
        cpu: "6809",
        radix: crate::cpu::Radix::Hex,
        factory: build_sys09,
        // Grant Searle's Simple 6809, where the default rom comes from: a
        // 7.3728 MHz crystal the 6809 divides by four, so the E clock the
        // datasheet's cycle counts tick at is 1.8432 MHz.
        clock_hz: Some(1_843_200),
        speed: None,
        options: &[OptionSpec::rom("rom", "the rom, as Intel HEX", sys09::DEFAULT_ROM), FAST_IO],
        refused: &[("obc", "the 6809 one-board computer is a system of its own: -s 6809obc")],
        launch: Launch {
            name: "System09",
            modes: &[LaunchMode {
                variant: "",
                what: "rom",
                media: Media::Rom(Files { dirs: &["roms/6809"], exts: &["hex", "ihx"], name_has: "", size: FileSize::Any }),
                fetch: FETCH_ROMS,
            }],
            needs: &[],
            drives: &[],
        },
    },
    SystemDescriptor {
        name: "6809obc",
        title: "6809 one-board computer: its rom monitor over a 16550",
        cpu: "6809",
        radix: crate::cpu::Radix::Hex,
        factory: build_obc6809,
        // the 68B09's 8 MHz oscillator divided by four
        clock_hz: Some(obc6809::CLOCK_HZ),
        speed: None,
        options: &[OptionSpec::rom("rom", "the rom, as Intel HEX", obc6809::DEFAULT_ROM), FAST_IO],
        refused: &[],
        launch: Launch {
            name: "6809 one-board computer",
            modes: &[LaunchMode {
                variant: "",
                what: "rom",
                media: Media::Rom(Files { dirs: &["roms/6809obc"], exts: &["ihx", "hex"], name_has: "", size: FileSize::Any }),
                fetch: "roms/6809obc/rom.ihx is tracked in git; or copy in the board's rom/rom.ihx",
            }],
            needs: &[],
            drives: &[],
        },
    },
    SystemDescriptor {
        name: "altair680",
        title: "MITS Altair 680b: its prom monitor, and VTL-2 at FC00",
        cpu: "6800",
        radix: crate::cpu::Radix::Hex,
        factory: build_altair680,
        clock_hz: Some(ALTAIR680_CLOCK_HZ),
        speed: None,
        options: &[
            OptionSpec::rom("rom", "the prom monitor's rom", altair680::DEFAULT_ROM),
            OptionSpec::choice(
                "boot",
                "what the machine comes up in",
                &[
                    Pick { name: "monitor", help: "the prom monitor; -r is its rom", rom: None },
                    Pick {
                        name: "basic",
                        help: "loads 680 BASIC off its paper tape: -r roms/mits680b/basic680.s19",
                        rom: Some("tape"),
                    },
                ],
            ),
            OptionSpec::file("tape", "the BASIC tape boot=basic loads through the monitor", Some(altair680::BASIC_TAPE)),
            OptionSpec::flag("noterm", "strapped for no terminal: reset jumps to 0"),
            OptionSpec::window("panel", "the front panel in a window; starts halted"),
            OptionSpec::window("vt100", "the console's VT100 terminal in a window"),
            FAST_IO,
        ],
        refused: &[],
        launch: Launch {
            name: "MITS Altair 680",
            modes: &[
                LaunchMode {
                    variant: "",
                    what: "monitor rom",
                    media: Media::Rom(Files {
                        dirs: &["roms/mits680b"],
                        exts: &["bin"],
                        name_has: "mits680b",
                        size: FileSize::Any,
                    }),
                    fetch: FETCH_ROMS,
                },
                LaunchMode {
                    variant: "basic",
                    what: "BASIC tape",
                    media: Media::Rom(Files {
                        dirs: &["roms/mits680b"],
                        exts: &["s19"],
                        name_has: "basic",
                        size: FileSize::Any,
                    }),
                    fetch: FETCH_ROMS,
                },
                LaunchMode {
                    variant: "noterm",
                    what: "front panel only, reset to 0",
                    media: Media::Fixed,
                    fetch: FETCH_ROMS,
                },
            ],
            // the tape loads through the monitor
            needs: &[altair680::DEFAULT_ROM],
            drives: &[],
        },
    },
    SystemDescriptor {
        name: "altair8800",
        title: "MITS Altair 8800: loads 8K BASIC off paper tape",
        cpu: "8080",
        radix: crate::cpu::Radix::Hex,
        factory: build_altair8800,
        clock_hz: Some(altair8800::CLOCK_HZ),
        speed: None,
        options: &[
            OptionSpec::rom("tape", "the BASIC tape the bootstrap loads", altair8800::DEFAULT_ROM),
            OptionSpec::choice(
                "boot",
                "what the machine is started by",
                &[
                    Pick { name: "8k", help: "the bootstrap keyed for 8K BASIC 4.x, its tape given with -r", rom: None },
                    Pick { name: "4k", help: "for 4K BASIC: -r roms/altair8800/basic4k40.tap", rom: None },
                    Pick { name: "ext", help: "for Extended BASIC 4.x, its tape given with -r", rom: None },
                    Pick { name: "image", help: "-r is a memory image, run from address 0", rom: Some("image") },
                    Pick { name: "prom", help: "the DBL PROM boots drive 0, as altair8800-disk does", rom: Some("prom") },
                ],
            ),
            OptionSpec::file("image", "the memory image boot=image runs", None),
            OptionSpec::file("prom", "the disk boot loader's PROM, as Intel HEX", Some(altair8800::DBL_ROM)),
            OptionSpec::flag("disk", "88-DCDD floppies; boots drive 0 by the DBL PROM, -r roms/altair8800/dbl.hex")
                .implying(&[("boot", "prom")]),
            OptionSpec::window("panel", "the front panel in a window; starts stopped"),
            OptionSpec::window("vt100", "the console's VT100 terminal in a window"),
            OptionSpec::disk("drive0", "floppy drive 0 of altair8800-disk", Some(altair8800::DEFAULT_DISK)),
            OptionSpec::disk("drive1", "floppy drive 1", None),
            OptionSpec::disk("drive2", "floppy drive 2", None),
            OptionSpec::disk("drive3", "floppy drive 3", None),
            OptionSpec::line("serial", altair8800::SERIAL_PORT, false),
            FAST_IO,
        ],
        refused: &[],
        // A tape is for the loader its BASIC's size keys, which nothing in
        // the file says, so each loader lists the tapes named for it.
        launch: Launch {
            name: "MITS Altair 8800",
            modes: &[
                LaunchMode {
                    variant: "",
                    what: "8K BASIC tape",
                    media: Media::Rom(Files { dirs: &["roms/altair8800"], exts: &["tap"], name_has: "8k", size: FileSize::Any }),
                    fetch: FETCH_ROMS,
                },
                LaunchMode {
                    variant: "4k",
                    what: "4K BASIC tape",
                    media: Media::Rom(Files { dirs: &["roms/altair8800"], exts: &["tap"], name_has: "4k", size: FileSize::Any }),
                    fetch: FETCH_ROMS,
                },
                LaunchMode {
                    variant: "ext",
                    what: "Extended BASIC tape",
                    media: Media::Rom(Files { dirs: &["roms/altair8800"], exts: &["tap"], name_has: "ext", size: FileSize::Any }),
                    fetch: "a tape of your own, in roms/altair8800",
                },
                LaunchMode {
                    variant: "disk",
                    what: "floppy in drive 0",
                    media: Media::Disk(
                        Files {
                            dirs: &["disks"],
                            exts: &["dsk"],
                            name_has: "",
                            size: FileSize::AtLeast(crate::dev::dcdd::IMAGE_BYTES),
                        },
                        altair8800::DBL_ROM,
                    ),
                    fetch: FETCH_ROMS,
                },
                LaunchMode {
                    variant: "image",
                    what: "memory image",
                    media: Media::Rom(Files { dirs: &["roms/altair8800"], exts: &["bin"], name_has: "", size: FileSize::Any }),
                    fetch: "an image of your own, in roms/altair8800",
                },
            ],
            needs: &[],
            drives: &[],
        },
    },
    SystemDescriptor {
        name: "kaypro",
        title: "Kaypro II: CP/M and the screen in an SDL window",
        cpu: "z80",
        radix: crate::cpu::Radix::Hex,
        factory: build_kaypro,
        // The stock Kaypro II Z80 rate (the 5 MHz machines came later).
        clock_hz: Some(kaypro::CLOCK_HZ),
        speed: None,
        options: &[
            OptionSpec::rom("rom", "the boot rom", kaypro::DEFAULT_ROM),
            OptionSpec::disk("a", "drive A", Some(kaypro::DEFAULT_FLOPPY)),
            OptionSpec::disk("b", "drive B, empty unless given", None),
            OptionSpec::line("serial", kaypro::SERIAL_PORT, false),
            OptionSpec::printer(kaypro::PRINTER_PORT),
            FAST_IO,
        ],
        refused: &[],
        launch: Launch {
            name: "Kaypro II",
            modes: &[LaunchMode {
                variant: "",
                what: "floppy in drive A",
                media: Media::Disk(KAYPRO_FILES, kaypro::DEFAULT_ROM),
                fetch: FETCH_ROMS,
            }],
            needs: &[kaypro::VIDEO_ROM],
            drives: &[LaunchDrive { option: "b", files: KAYPRO_FILES, makes: None }],
        },
    },
    SystemDescriptor {
        name: "pdp8",
        title: "DEC PDP-8: OS/8 off an RK05 pack",
        cpu: "pdp8",
        radix: crate::cpu::Radix::Octal,
        factory: build_pdp8,
        clock_hz: Some(crate::cpu::pdp8::CLOCK_HZ),
        speed: Some("pdp8 with a 1.2 us cycle"),
        options: &[
            OptionSpec::rom("rk0", "the RK05 pack in drive 0, which the machine boots off", pdp8::DEFAULT_PACK),
            OptionSpec::choice(
                "boot",
                "how the machine is started",
                &[
                    Pick { name: "rk", help: "the RK8-E bootstrap, off the pack in drive 0: -r is the pack", rom: None },
                    Pick {
                        name: "bin",
                        help: "-r is a BIN paper tape, loaded as the binary loader would and run at 0200",
                        rom: Some("tape"),
                    },
                ],
            ),
            OptionSpec::file("tape", "the BIN paper tape boot=bin loads and runs", None),
            OptionSpec::choice(
                "cpu",
                "whose processor it has; the devices are the 8/E's either way",
                &[
                    Pick { name: "8e", help: "the PDP-8/E's", rom: None },
                    Pick { name: "8i", help: "the PDP-8/I's: no BSW, no MQ without eae, a 1.5 us cycle", rom: None },
                    Pick { name: "6120", help: "the DECmate II's chip: R3L, two stacks, panel memory", rom: None },
                ],
            ),
            OptionSpec::file("panelmem", "a BIN tape for the 6120's panel memory, which HLT and power-on then run", None),
            OptionSpec::flag("eae", "the extended arithmetic element, KE8-E or KE8/I: multiply, divide and shift"),
            OptionSpec::choice(
                "memory",
                "how much core is installed",
                &[
                    Pick { name: "32k", help: "all eight fields", rom: None },
                    Pick { name: "4k", help: "4K of core: field 0 alone", rom: None },
                    Pick { name: "8k", help: "8K of core", rom: None },
                    Pick { name: "12k", help: "12K of core", rom: None },
                    Pick { name: "16k", help: "16K of core", rom: None },
                    Pick { name: "20k", help: "20K of core", rom: None },
                    Pick { name: "24k", help: "24K of core", rom: None },
                    Pick { name: "28k", help: "28K of core", rom: None },
                ],
            ),
            OptionSpec::window("panel", "the PDP-8/I's front panel in a window; starts halted"),
            OptionSpec::window("panel8e", "the PDP-8/E's own console, a register at a time; starts halted"),
            OptionSpec::window("vt100", "the console's VT100 terminal in a window, at 9600 baud"),
            OptionSpec::choice(
                "baud",
                "the console line's rate",
                &[
                    Pick { name: "auto", help: "the terminal's own: 110 for the teletype, 9600 for the VT100", rom: None },
                    Pick { name: "110", help: "a Model 33's ten characters a second", rom: None },
                    Pick { name: "300", help: "a DECwriter's thirty", rom: None },
                    Pick { name: "1200", help: "1200 baud", rom: None },
                    Pick { name: "2400", help: "2400 baud", rom: None },
                    Pick { name: "4800", help: "4800 baud", rom: None },
                    Pick { name: "9600", help: "9600 baud", rom: None },
                ],
            ),
            OptionSpec::device("pc8e", "the PC8-E high-speed paper tape reader and punch, devices 01 and 02"),
            OptionSpec::file("reader", "the paper tape in the high-speed reader", None),
            OptionSpec::device("rk8e", "the RK8-E disk control and its four RK05 drives, device 74"),
            OptionSpec::disk("rk1", "the pack in RK05 drive 1", None),
            OptionSpec::disk("rk2", "the pack in RK05 drive 2", None),
            OptionSpec::disk("rk3", "the pack in RK05 drive 3", None),
            FAST_IO,
        ],
        refused: &[],
        launch: Launch {
            name: "DEC PDP-8",
            modes: &[
                LaunchMode {
                    variant: "",
                    what: "RK05 pack to boot",
                    media: Media::Rom(Files { dirs: &["disks"], exts: &["rk05"], name_has: "", size: FileSize::Any }),
                    fetch: FETCH_ROMS,
                },
                LaunchMode {
                    variant: "bin",
                    what: "BIN paper tape",
                    media: Media::Rom(Files { dirs: &["roms/pdp8"], exts: &["bin", "bn"], name_has: "", size: FileSize::Any }),
                    fetch: "a tape of your own, in roms/pdp8",
                },
            ],
            needs: &[],
            drives: &[],
        },
    },
    SystemDescriptor {
        name: "decmate2",
        title: "DECmate II (1982): boots the diskette in drive A",
        cpu: "pdp8",
        radix: crate::cpu::Radix::Octal,
        factory: build_decmate2,
        clock_hz: Some(crate::cpu::pdp8::CLOCK_HZ),
        speed: Some("6120 at 8 MHz"),
        options: &[
            OptionSpec::rom("rom", "the boot rom's first chip, bits 0-7 of 0000-3777", decmate2::ROMS[0]),
            OptionSpec::file("rom2", "its second, bits 0-7 of 4000-7777", Some(decmate2::ROMS[1])),
            OptionSpec::file("rom3", "its third, bits 8-11 of both", Some(decmate2::ROMS[2])),
            OptionSpec::file("chargen", "the character generator", Some(decmate2::FONT)),
            OptionSpec::disk("a", "drive A, an RX50 diskette or a Teledisk image of one", Some(decmate2::DEFAULT_DISK)),
            OptionSpec::disk("b", "drive B, empty unless given", None),
            OptionSpec::disk("c", "drive C, of the second RX50", None),
            OptionSpec::disk("d", "drive D", None),
            OptionSpec::file("hd", "the hard disk; a file that is not there is made, a new one of 10 MB", None),
            OptionSpec::window("keyboard", "a picture of its keyboard in a window, for the keys this one has not"),
            FAST_IO,
        ],
        refused: &[],
        launch: Launch {
            name: "DECmate II",
            modes: &[
                // a diskette named for drive A is booted before the hard
                // disk, so this is the way to start that
                LaunchMode {
                    variant: "",
                    what: "no diskette named",
                    media: Media::Unnamed("the hard disk if it boots, else OS/278"),
                    fetch: FETCH_ROMS,
                },
                LaunchMode {
                    variant: "",
                    what: "diskette in drive A",
                    media: Media::Disk(RX50_FILES, decmate2::ROMS[0]),
                    fetch: FETCH_ROMS,
                },
            ],
            needs: &[decmate2::ROMS[1], decmate2::ROMS[2], decmate2::FONT],
            drives: &[
                LaunchDrive { option: "b", files: RX50_FILES, makes: None },
                LaunchDrive { option: "c", files: RX50_FILES, makes: None },
                LaunchDrive { option: "d", files: RX50_FILES, makes: None },
                // told by name from the other machines' images in disks/: a
                // hard disk may be of any size
                LaunchDrive {
                    option: "hd",
                    files: Files { dirs: &["disks"], exts: &["img"], name_has: "decmate2", size: FileSize::Any },
                    makes: Some("disks/decmate2-hd.img"),
                },
            ],
        },
    },
    SystemDescriptor {
        name: "ray703",
        title: "Raytheon 703 (1967): -r is a core image loaded at word 0",
        cpu: "703",
        radix: crate::cpu::Radix::Hex,
        factory: build_ray703,
        clock_hz: Some(crate::cpu::ray703::CLOCK_HZ),
        speed: None,
        options: &[
            OptionSpec::rom("image", "the core image at word 0, or the absolute tape, boot=image starts", ray703::DEFAULT_ROM),
            OptionSpec::choice(
                "boot",
                "how the machine is started",
                &[
                    Pick { name: "image", help: "-r is a core image at word 0, or an absolute tape", rom: None },
                    Pick { name: "ptb", help: "key in PTB; -r is the paper tape it reads", rom: Some("reader") },
                    Pick { name: "load", help: "press LOAD; -r is the boot disc for unit 0", rom: Some("disc0") },
                ],
            ),
            OptionSpec::file("reader", "the paper tape in the high speed reader", Some(ray703::DEFAULT_TAPE)),
            OptionSpec::window("panel", "front panel and disc rack window; starts halted"),
            OptionSpec::window("tty", "the teletype in a window"),
            OptionSpec::window("tape", "the paper tape reader and punch in a window"),
            OptionSpec::disk("disc0", "disc unit 0; a default that is not there is no drive", Some("disks/ray703-disc0.img")),
            OptionSpec::disk("disc1", "disc unit 1", Some("disks/ray703-disc1.img")),
            OptionSpec::disk("disc2", "disc unit 2", Some("disks/ray703-disc2.img")),
            OptionSpec::disk("disc3", "disc unit 3", Some("disks/ray703-disc3.img")),
            OptionSpec::line("tty1", ray703::SERIAL_PORTS[0], true),
            OptionSpec::line("tty2", ray703::SERIAL_PORTS[1], true),
            OptionSpec::line("tty3", ray703::SERIAL_PORTS[2], true),
            FAST_IO,
        ],
        refused: &[],
        launch: Launch {
            name: "Raytheon 703",
            modes: &[
                LaunchMode {
                    variant: "",
                    what: "core image",
                    media: Media::Rom(Files { dirs: &["roms/703"], exts: &["bin"], name_has: "", size: FileSize::Any }),
                    fetch: "make -C test ray703",
                },
                LaunchMode {
                    variant: "ptb",
                    what: "paper tape via PTB",
                    media: Media::Rom(Files { dirs: &["roms/703"], exts: &["tape"], name_has: "", size: FileSize::Any }),
                    fetch: "make -C test ray703",
                },
                LaunchMode {
                    variant: "load",
                    what: "boot disc via LOAD",
                    media: Media::Rom(Files {
                        dirs: &["disks", "rex/build"],
                        exts: &["img"],
                        name_has: "",
                        size: FileSize::Exactly(crate::dev::disc74601::IMAGE_BYTES as u64),
                    }),
                    fetch: "make -C rex bootdisc",
                },
            ],
            needs: &[],
            drives: &[],
        },
    },
    SystemDescriptor {
        name: "rc2014",
        title: "RC2014 Classic: 32K BASIC on the factory rom",
        cpu: "z80",
        radix: crate::cpu::Radix::Hex,
        factory: build_rc2014,
        // The standard RC2014 crystal, 7.3728 MHz -- chosen so the serial
        // clock divides down to 115200 baud, and the Z80 runs off the same
        // can.
        clock_hz: Some(rc2014::CLOCK_HZ),
        speed: None,
        options: &[
            OptionSpec::rom("rom", "the rom module's image", rc2014::DEFAULT_ROM),
            OptionSpec::choice(
                "board",
                "which RC2014",
                &[
                    Pick { name: "classic", help: "32K BASIC over a 32K RAM module", rom: None },
                    Pick { name: "cpm", help: "RC2014 Pro: CP/M on a compact flash card", rom: None },
                ],
            ),
            OptionSpec::disk("card", "the cpm card", Some(rc2014::DEFAULT_CF)),
            OptionSpec::line("serial", rc2014::SERIAL_PORT, false),
            FAST_IO,
        ],
        refused: &[],
        // Any card of a megabyte or more: a card has no fixed size, and that
        // keeps the floppy and platter images in disks/ out of the list.
        launch: Launch {
            name: "RC2014",
            modes: &[
                LaunchMode { variant: "", what: "32K BASIC", media: Media::Fixed, fetch: FETCH_ROMS },
                LaunchMode {
                    variant: "cpm",
                    what: "CP/M card",
                    media: Media::Disk(
                        Files { dirs: &["disks"], exts: &["img"], name_has: "", size: FileSize::AtLeast(1 << 20) },
                        rc2014::DEFAULT_ROM,
                    ),
                    fetch: FETCH_ROMS,
                },
            ],
            needs: &[],
            drives: &[],
        },
    },
];

/// What a config file's text stands for (`config.rs` has the format): its
/// settings, a machine named as the registry names it, without tokens, and
/// its commands, each one the debug port would take.
pub fn parse_config(text: &str) -> Result<Parsed, String> {
    let parsed = Config::parse(text, &|name| SYSTEMS.iter().find(|s| s.name == name).map(|s| (s.name, s.options)))?;
    let radix = find(parsed.config.system()).map_or(crate::cpu::Radix::Hex, |s| s.radix);
    for (line, command) in &parsed.commands {
        crate::debug::protocol::parse_in(command, radix).map_err(|e| format!("line {line}: {e}"))?;
    }
    Ok(parsed)
}

/// Split a system option into its system and subsystem halves, as the C++
/// `System::Factory` does: `rc2014-cpm` is the `rc2014` system, subsystem `cpm`.
pub fn split_name(name: &str) -> (&str, &str) {
    match name.split_once('-') {
        Some((base, sub)) => (base, sub),
        None => (name, ""),
    }
}

/// Look a machine up by name, ignoring any subsystem suffix.
pub fn find(name: &str) -> Option<&'static SystemDescriptor> {
    let (base, _) = split_name(name);
    SYSTEMS.iter().find(|s| s.name == base)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A machine built as `main` builds it: the command line's settings,
    /// then the factory.
    fn build_with(name: &str, line: CommandLine, console: ConsoleEndpoint) -> io::Result<Machine> {
        let desc = find(name).unwrap();
        let config = desc.config(line).map_err(io::Error::other)?;
        (desc.factory)(&config, console)
    }

    fn build(name: &str, line: CommandLine) -> io::Result<Machine> {
        let (_tx, rx) = std::sync::mpsc::channel();
        build_with(name, line, ConsoleEndpoint::new(rx, Box::new(Vec::new())))
    }

    #[test]
    fn finds_a_known_system() {
        assert_eq!(find("altair680").map(|s| s.cpu), Some("6800"));
        assert_eq!(find("6809").map(|s| s.cpu), Some("6809"));
    }

    #[test]
    fn a_subsystem_suffix_selects_the_base_system() {
        assert!(find("altair680-junk").is_some());
        assert_eq!(split_name("rc2014-cpm"), ("rc2014", "cpm"));
        assert_eq!(split_name("6809"), ("6809", ""));
    }

    #[test]
    fn unknown_systems_are_not_found() {
        assert!(find("apple2").is_none());
    }

    #[test]
    fn every_entry_is_self_consistent() {
        for s in SYSTEMS {
            assert!(!s.name.is_empty());
            assert!(!s.cpu.is_empty());
            assert!(!s.default_rom().is_empty());
            // --fast-io is taken by every machine, whether it has a use for it
            assert!(s.defaults().options().iter().any(|o| o.name == "fast-io"), "{} lists no fast-io", s.name);
            // a token must name one thing
            let tokens = s.tokens();
            for (n, (token, _)) in tokens.iter().enumerate() {
                assert!(!tokens[..n].iter().any(|(t, _)| t == token), "{}: two '{token}'", s.name);
                assert!(!token.contains('-'), "{}: '{token}' would split", s.name);
            }
            assert!(find(s.name).is_some(), "{} is not findable", s.name);
            // a zero rate would make a bare --throttle divide by zero
            assert_ne!(s.clock_hz, Some(0), "{} has a zero clock rate", s.name);
        }
    }

    /// `-h` lists each token, so each must be one its factory takes. A
    /// token may still fail on a rom this test does not supply, so what is
    /// checked is that the refusal is not the unknown-subsystem one --
    /// which a junk token, the control, must get.
    #[test]
    fn every_listed_token_is_one_the_factory_takes() {
        let dir = std::env::temp_dir().join(format!("emu-registry-variants-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("rom.bin");
        std::fs::write(&rom, [0u8; 256]).unwrap();
        let refusal = |s: &SystemDescriptor, sub: &str| {
            build(s.name, CommandLine { sub, rom: Some(rom.clone()), ..Default::default() }).err().map(|e| e.to_string())
        };
        for s in SYSTEMS {
            let junk = refusal(s, "junk").unwrap_or_default();
            assert!(junk.contains("unknown"), "{}-junk: {junk:?}", s.name);
            for (token, _) in s.tokens() {
                if let Some(err) = refusal(s, token) {
                    assert!(!err.contains("unknown"), "{}-{token}: {err}", s.name);
                }
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_machines_speed_is_its_clocks_or_in_words() {
        let shown = |name| find(name).unwrap().cpu_and_speed();
        assert_eq!(shown("kaypro"), "z80 at 2.5 MHz");
        // timed in tenths of a microsecond, which is no clock of theirs
        assert_eq!(shown("decmate2"), "6120 at 8 MHz");
        assert_eq!(shown("pdp8"), "pdp8 with a 1.2 us cycle");
        for s in SYSTEMS {
            assert_eq!(s.speed.is_some(), s.clock_hz == Some(crate::cpu::pdp8::CLOCK_HZ), "{}", s.name);
        }
    }

    /// The launcher composes each mode with every window, and plugs a
    /// window into every line that takes one: all of it must build.
    #[test]
    fn every_launch_mode_is_tokens_the_factory_takes() {
        let dir = std::env::temp_dir().join(format!("emu-registry-launch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("rom.bin");
        std::fs::write(&rom, [0u8; 256]).unwrap();
        for s in SYSTEMS {
            assert!(!s.launch.modes.is_empty(), "{} offers nothing to launch", s.name);
            let windows: Vec<&str> = s.windows().iter().map(|(w, _)| *w).collect();
            for mode in s.launch.modes {
                // each mode alone and with every window, as the launcher composes them
                let mut subs = vec![mode.variant.to_string()];
                if !windows.is_empty() {
                    subs.push([mode.variant].iter().chain(&windows).filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("-"));
                }
                for sub in subs {
                    if let Err(e) = build(s.name, CommandLine { sub: &sub, rom: Some(rom.clone()), ..Default::default() }) {
                        assert!(!e.to_string().contains("unknown"), "{}-{sub}: {e}", s.name);
                    }
                }
            }
            // the launcher offers a window on every port that takes one
            let lines: Vec<SerialSpec> = s
                .spelled(crate::system::config::Arg::Serial)
                .take_while(|o| matches!(o.kind, Kind::Line { window: true }))
                .map(|_| SerialSpec::Window)
                .collect();
            if !lines.is_empty() {
                let line = CommandLine { sub: s.launch.modes[0].variant, rom: Some(rom.clone()), serial: lines, ..Default::default() };
                if let Err(e) = build(s.name, line) {
                    panic!("{} with a window on every port: {e}", s.name);
                }
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The launcher fills a drive with `--set`, so its option has to be a
    /// file of the machine's, and not the one `--disk` fills first.
    #[test]
    fn every_drive_the_launcher_fills_is_a_file_option() {
        for s in SYSTEMS {
            for d in s.launch.drives {
                s.defaults().set(d.option, "some/file.img").unwrap();
                let spec = s.options.iter().find(|o| o.name == d.option).unwrap();
                assert!(matches!(spec.kind, Kind::File(_)), "{}: {}", s.name, d.option);
                let first = s.spelled(crate::system::config::Arg::Disk).next().map(|o| o.name);
                assert_ne!(first, Some(d.option), "{}", s.name);
            }
        }
    }

    /// What a token sets, written as a config file, reads back the same.
    #[test]
    fn every_tokens_settings_survive_a_config_file() {
        for s in SYSTEMS {
            let line = |sub| CommandLine { sub, rom: Some("some/file.bin".into()), ..Default::default() };
            assert_eq!(parse_config(&s.defaults().to_text()).unwrap().config, s.defaults(), "{}", s.name);
            for (token, _) in s.tokens() {
                let config = s.config(line(token)).unwrap();
                assert_eq!(parse_config(&config.to_text()).unwrap().config, config, "{}-{token}", s.name);
            }
        }
        // a machine is named without tokens
        assert!(parse_config("machine ray703-panel\n").unwrap_err().contains("unknown machine"));
        // and a command is one the debug port takes
        let parsed = parse_config("machine ray703\nboot = ptb\nbreak 40\nrun\n").unwrap();
        assert_eq!(parsed.commands, [(3, "break 40".to_string()), (4, "run".to_string())]);
        assert_eq!(parse_config("machine ray703\nfrobnicate\n").unwrap_err(), "line 2: unknown command 'frobnicate'; try help");
    }

    /// The config files in the tree name machines and options there are.
    #[test]
    fn the_configs_in_the_tree_parse() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(crate::launcher::catalog::CONFIG_DIR);
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|x| x == "cfg") {
                let text = std::fs::read_to_string(&path).unwrap();
                let config = parse_config(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display())).config;
                assert_eq!(parse_config(&config.to_text()).unwrap().config, config, "{}", path.display());
                seen += 1;
            }
        }
        assert!(seen > 0, "no config files in {}", dir.display());
    }

    /// `-r` is the file the boot mode starts from, each under its own name.
    #[test]
    fn r_names_the_file_each_boot_mode_starts_from() {
        let given = |name: &str, sub: &'static str| {
            let config = find(name).unwrap().config(CommandLine { sub, rom: Some("x".into()), ..Default::default() }).unwrap();
            let files: Vec<&str> = config.given_files().into_iter().map(|(option, _)| option).collect();
            files.join(",")
        };
        assert_eq!(given("ray703", ""), "image");
        assert_eq!(given("ray703", "ptb"), "reader");
        assert_eq!(given("ray703", "load-panel"), "disc0");
        assert_eq!(given("altair680", ""), "rom");
        assert_eq!(given("altair680", "basic"), "tape");
        assert_eq!(given("altair8800", "4k"), "tape");
        assert_eq!(given("altair8800", "image"), "image");
        // the disk token brings the boot by the PROM, unless an image is run
        assert_eq!(given("altair8800", "disk"), "prom");
        assert_eq!(given("altair8800", "disk-image"), "image");
        assert_eq!(given("rc2014", "cpm"), "rom");
    }

    /// What no constructor builds is refused by name, not as an unknown
    /// subsystem: the tokens are known, their combination is not built.
    #[test]
    fn settings_no_machine_is_built_from_are_refused() {
        let refusal = |name: &str, sub: &'static str| {
            let err = build(name, CommandLine { sub, ..Default::default() }).err().map(|e| e.to_string());
            err.unwrap_or_else(|| panic!("{name}-{sub} was built"))
        };
        assert!(refusal("altair8800", "4k-disk").contains("beside the disk controller"));
        assert!(refusal("altair8800", "prom").contains("the disk machine's"));
        assert!(refusal("altair8800", "image").contains("needs the image"));
        assert!(refusal("altair680", "basic-noterm").contains("noterm straps out"));
    }

    /// A 703 tape named for a machine PTB is not loading is threaded
    /// through the high speed reader, and a disc that was named has to
    /// mount where the default names are only looked for.
    #[test]
    fn a_703_takes_a_tape_and_discs_by_name() {
        let dir = std::env::temp_dir().join(format!("emu-registry-named-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (image, tape) = (dir.join("image.bin"), dir.join("a.tape"));
        std::fs::write(&image, [0x10u8, 0x40]).unwrap(); // JMP 0x40
        std::fs::write(&tape, [1u8, 2, 3]).unwrap();
        let desc = find("ray703").unwrap();
        let build = |sets: &[(&str, &str)]| {
            let mut config = desc.defaults();
            config.set("image", image.to_str().unwrap()).unwrap();
            for (name, text) in sets {
                config.set(name, text).unwrap();
            }
            let (_tx, rx) = std::sync::mpsc::channel();
            (desc.factory)(&config, ConsoleEndpoint::new(rx, Box::new(Vec::new())))
        };
        let mut m = build(&[("reader", tape.to_str().unwrap()), ("tape", "on")]).unwrap();
        let Some(Display::Ray703 { tape: Some(window), .. }) = m.display.take() else {
            panic!("tape display expected");
        };
        assert_eq!(&window.deck.snapshot().reader_tape[..], &[1, 2, 3]);
        let missing = dir.join("no-such.img");
        let err = build(&[("disc2", missing.to_str().unwrap())]).err().unwrap().to_string();
        assert!(err.contains("disc unit 2"), "{err}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The radix an entry gives is its core's own, which is what a config
    /// file's commands are read in before there is a core to ask.
    #[test]
    fn every_entrys_radix_is_its_cores() {
        let cores: [(&str, Box<dyn Cpu>); 6] = [
            ("6800", Box::new(crate::cpu::m6800::Cpu6800::new())),
            ("6809", Box::new(crate::cpu::m6809::Cpu6809::new())),
            ("8080", Box::new(crate::cpu::i8080::Cpu8080::new())),
            ("z80", Box::new(crate::cpu::z80::CpuZ80::new())),
            ("703", Box::new(crate::cpu::ray703::Cpu703::new())),
            ("pdp8", Box::new(crate::cpu::pdp8::Cpu8::new())),
        ];
        for s in SYSTEMS {
            let (_, core) = cores.iter().find(|(name, _)| *name == s.cpu).unwrap_or_else(|| panic!("no core {}", s.cpu));
            assert_eq!(s.radix, core.addressing().radix, "{}", s.name);
        }
    }

    /// A PDP-8 is what its settings put on its bus: the reader and punch
    /// unless they are left out, the core it names, and a program off a
    /// BIN tape that the machine then runs.
    #[test]
    fn a_pdp8_is_put_together_from_its_settings() {
        use crate::cpu::StepResult;
        let dir = std::env::temp_dir().join(format!("emu-registry-pdp8-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tape = dir.join("prog.bin");
        // 0200: CLA; TAD 0206; TLS; RFC; HLT; 0; '8'
        let program = [0o7200, 0o1206, 0o6046, 0o6014, 0o7402, 0, 0o0270];
        std::fs::write(&tape, crate::dev::pdp8::punch_bin(0o200, &program)).unwrap();
        let desc = find("pdp8").unwrap();
        let build = |sets: &[(&str, &str)]| {
            let mut config = desc.defaults();
            config.set("boot", "bin").unwrap();
            config.set("tape", tape.to_str().unwrap()).unwrap();
            for (name, text) in sets {
                config.set(name, text).unwrap();
            }
            let (_tx, rx) = std::sync::mpsc::channel();
            (desc.factory)(&config, ConsoleEndpoint::new(rx, Box::new(Vec::new())))
        };
        let mut m = build(&[("memory", "4k"), ("fast-io", "on")]).unwrap();
        assert_eq!(m.cpu.pc(), 0o200);
        assert_eq!(m.bus.peek8(0o200 * 2 + 1), Some(0o200), "the tape is in core: 7200's low byte");
        assert_eq!(m.bus.peek8(0o10000 * 2), None, "4K is one field");
        let mut steps = 0;
        while m.cpu.step(&mut *m.bus) != StepResult::Halted {
            steps += 1;
            assert!(steps < 100);
        }
        // the processor is the 8/E's unless it is named: the MQ register
        // takes the accumulator on the one and is not there on the other
        std::fs::write(&tape, crate::dev::pdp8::punch_bin(0o200, &[0o7240, 0o7421, 0o7402])).unwrap();
        // unless its arithmetic element is
        for (sets, mq) in [
            (&[][..], 0o7777),
            (&[("cpu", "8e")][..], 0o7777),
            (&[("cpu", "8i")][..], 0),
            (&[("cpu", "8i"), ("eae", "on")][..], 0o7777),
            (&[("cpu", "6120")][..], 0o7777),
        ] {
            let mut m = build(sets).unwrap();
            while m.cpu.step(&mut *m.bus) != StepResult::Halted {}
            assert_eq!(m.cpu.registers().iter().find(|r| r.name == "MQ").unwrap().value, mq, "{sets:?}");
        }
        // the 6120 has no arithmetic element, and panel memory is its alone
        let refusal = |sets| build(sets).err().unwrap().to_string();
        assert!(refusal(&[("cpu", "6120"), ("eae", "on")]).contains("the 6120 has none"));
        assert!(refusal(&[("panelmem", tape.to_str().unwrap())]).contains("cpu = 6120"));
        // a panel program: 7777 has JMP I 7776, which is 0400, and there
        // PRS; DCA I 0405; PEX; JMP I 0406, so that what asked for it is
        // left at main 0300 and main memory's program goes on at 0200, to
        // a HLT that brings it back
        let panel = dir.join("panel.bin");
        let punched = [
            crate::dev::pdp8::punch_bin(0o7776, &[0o0400, 0o5776]),
            crate::dev::pdp8::punch_bin(0o400, &[0o6000, 0o3605, 0o6004, 0o5606, 0, 0o0300, 0o0200]),
        ];
        std::fs::write(&panel, punched.concat()).unwrap();
        let mut m = build(&[("cpu", "6120"), ("panelmem", panel.to_str().unwrap())]).unwrap();
        m.cpu.reset(&mut *m.bus);
        let status = |m: &Machine| m.bus.peek8(0o300 * 2).zip(m.bus.peek8(0o300 * 2 + 1)).unwrap();
        for _ in 0..6 {
            m.cpu.step(&mut *m.bus);
        }
        assert_eq!((m.cpu.pc(), status(&m)), (0o200, (1, 0)), "PWRON, 0400");
        for _ in 0..3 + 4 {
            assert_eq!(m.cpu.step(&mut *m.bus), StepResult::Ok);
        }
        assert_eq!((m.cpu.pc(), status(&m)), (0o100402, (0, 0o200)), "HLTFLG, 0200");
        // the reader answered its IOT: with the pair left out, nothing does
        assert!(m.bus.load_tape(0, vec![1]).is_ok());
        let mut bare = build(&[("pc8e", "off")]).unwrap();
        assert!(bare.bus.load_tape(0, vec![1]).is_err());
        let err = build(&[("pc8e", "off"), ("reader", tape.to_str().unwrap())]).err().unwrap().to_string();
        assert!(err.contains("no reader"), "{err}");
        // a tape that is not one is refused by name
        std::fs::write(&tape, [0u8; 64]).unwrap();
        assert!(build(&[]).err().unwrap().to_string().contains("nothing but leader"));

        // Booting off a pack: the bootstrap at 30 reads block 0 over
        // itself, and what was the jump to itself is the pack's word.
        let pack = dir.join("pack.rk05");
        let mut block: Vec<u8> = Vec::new();
        for word in 0..256u16 {
            // block 0 is HLTs but for its word 31, a CLA
            block.extend((if word == 0o31 { 0o7200u16 } else { 0o7402 }).to_le_bytes());
        }
        std::fs::write(&pack, &block).unwrap();
        let boot = |sets: &[(&str, &str)]| {
            let mut config = desc.defaults();
            config.set("rk0", pack.to_str().unwrap()).unwrap();
            config.set("fast-io", "on").unwrap();
            for (name, text) in sets {
                config.set(name, text).unwrap();
            }
            let (_tx, rx) = std::sync::mpsc::channel();
            (desc.factory)(&config, ConsoleEndpoint::new(rx, Box::new(Vec::new())))
        };
        let mut m = boot(&[]).unwrap();
        assert_eq!(m.cpu.pc(), 0o30);
        assert_eq!(m.cpu.step(&mut *m.bus), StepResult::Ok, "DLAG");
        assert_eq!(m.cpu.step(&mut *m.bus), StepResult::Ok, "the pack's CLA, where the jump was");
        assert_eq!(m.cpu.step(&mut *m.bus), StepResult::Halted, "and its HLT at 32");
        assert_eq!(m.cpu.pc(), 0o33);
        // a pack with no control to put it in, and a pack that is not there
        assert!(boot(&[("rk8e", "off")]).err().unwrap().to_string().contains("no disk control"));
        let missing = dir.join("none.rk05");
        let err = boot(&[("rk1", missing.to_str().unwrap())]).err().unwrap().to_string();
        assert!(err.contains("RK05 drive 1"), "{err}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `pdp8-panel` is the front panel: the core's lamps, keys
    /// that reach the run loop, and a machine that asks for real time.
    #[test]
    fn the_pdp8_panel_is_the_cores_lamps_and_the_run_loops_keys() {
        use crate::console::{PanelCommand, PDP8_PC};
        let dir = std::env::temp_dir().join(format!("emu-registry-pdp8-panel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tape = dir.join("prog.bin");
        std::fs::write(&tape, crate::dev::pdp8::punch_bin(0o200, &[0o7402])).unwrap();
        // each panel by its token, and both on the same lamps
        let windows = |sub| match build("pdp8", CommandLine { sub, rom: Some(tape.clone()), ..Default::default() }) {
            Ok(Machine { display: Some(Display::Pdp8 { panel8i, panel8e, .. }), .. }) => (panel8i, panel8e),
            _ => panic!("{sub}: a panel display expected"),
        };
        assert!(matches!(windows("bin-panel8e"), (None, Some(_))));
        let (Some(a), Some(b)) = windows("bin-panel-panel8e") else { panic!("two panels expected") };
        a.panel.set_switches(0o1234);
        assert_eq!(b.panel.switches(), 0o1234);
        let m = build("pdp8", CommandLine { sub: "bin-panel", rom: Some(tape), ..Default::default() }).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(m.throttle_hz, Some(crate::cpu::pdp8::CLOCK_HZ));
        assert!(m.panel.is_some(), "the run loop has a RUN lamp to publish to");
        let Some(Display::Pdp8 { panel8i: Some(panel), panel8e: None, .. }) = m.display else {
            panic!("a panel display expected");
        };
        assert_eq!(panel.panel.stopped(PDP8_PC), 0o200, "the lamps are on the start address");
        panel.control.send(PanelCommand::Run).unwrap();
        let channel = m.control.expect("a panel machine carries the control channel");
        assert!(matches!(channel.rx.try_recv().unwrap(), Control::Panel(PanelCommand::Run)));
        // and without the token there is no window
        assert!(build("pdp8", CommandLine { sub: "bin", rom: None, ..Default::default() }).is_err());
    }

    /// `vt100` puts the PDP-8's console on a VT100's screen, alone or with
    /// a panel, sending lower case where the teletype folds it; and the
    /// line is as fast as its terminal, or as `baud` says.
    #[test]
    fn the_pdp8_console_is_a_teletype_or_a_vt100_at_its_rate() {
        let dir = std::env::temp_dir().join(format!("emu-registry-pdp8-vt100-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // KSF; JMP .-1; KRB; TLS; TSF; JMP .-1; HLT: the first key's echo
        let tape = dir.join("echo.bin");
        std::fs::write(&tape, crate::dev::pdp8::punch_bin(0o200, &[0o6031, 0o5200, 0o6036, 0o6046, 0o6041, 0o5204, 0o7402]))
            .unwrap();
        let run = |sub: &str, fast_io| {
            let find = SYSTEMS.iter().find(|s| s.name == "pdp8").unwrap();
            let line = CommandLine { sub, rom: Some(tape.clone()), fast_io, ..Default::default() };
            let (tx, rx) = mpsc::channel();
            tx.send(b'a').unwrap();
            let console = ConsoleEndpoint::new(rx, Box::new(std::io::sink()));
            let mut m = (find.factory)(&find.config(line).unwrap(), console).unwrap();
            let mut cycles = 0u64;
            while !matches!(m.cpu.step(&mut *m.bus), crate::cpu::StepResult::Halted) {
                cycles += m.cpu.last_step_cycles() as u64;
                assert!(cycles < 20_000_000, "{sub}: never halted");
            }
            let ac = m.cpu.registers().iter().find(|r| r.name == "AC").unwrap().value;
            let screen = match m.display {
                Some(Display::Pdp8 { vt100: Some(screen), .. }) => Some(screen.with(|t| t.line_text(0))),
                _ => None,
            };
            (ac, screen, crate::cpu::pdp8::CLOCK_HZ / cycles)
        };
        let (ac, screen, rate) = run("bin", false);
        assert_eq!((ac, screen, rate), (0o301, None, 9), "a teletype: A, a little under ten a second");
        for sub in ["bin-vt100", "bin-panel-vt100"] {
            let (ac, screen, rate) = run(sub, false);
            assert_eq!((ac, screen.as_deref().map(str::trim_end)), (0o341, Some("a")), "{sub}");
            assert!((900..=960).contains(&rate), "{sub}: {rate} a second");
        }
        assert!((900..=960).contains(&run("bin", true).2), "--fast-io's printer");
        assert_eq!(run("bin-300", true).2, 29, "a rate that was named stands under --fast-io");
        assert_eq!(run("bin-vt100-300", false).2, 29);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A token the registry refuses says where to go instead.
    #[test]
    fn a_refused_token_points_elsewhere() {
        let err = build("6809", CommandLine { sub: "obc", ..Default::default() }).err().unwrap().to_string();
        assert!(err.contains("-s 6809obc"), "{err}");
    }

    fn build_703(sub: &str) -> io::Result<Machine> {
        // a directory to each call: tests that ask for the same tokens run
        // side by side, and each removes its own when it is done
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("emu-registry-{sub}-{}-{call}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("image.bin");
        std::fs::write(&rom, [0x10u8, 0x40]).unwrap(); // JMP 0x40
        let m = build("ray703", CommandLine { sub, rom: Some(rom), ..Default::default() });
        std::fs::remove_dir_all(&dir).ok();
        m
    }

    #[test]
    fn the_panel_subsystem_attaches_a_panel_display() {
        let mut m = build_703("panel").unwrap();
        assert_eq!(m.throttle_hz, Some(crate::cpu::ray703::CLOCK_HZ));
        // the display's sender delivers to the machine's receiver
        let Some(Display::Ray703 { panel: Some(panel), tty: None, .. }) = m.display else {
            panic!("panel display expected");
        };
        panel.control.send(crate::console::PanelCommand::Run).unwrap();
        let channel = m.control.expect("panel machines carry the control channel");
        assert!(matches!(
            channel.rx.try_recv().unwrap(),
            Control::Panel(crate::console::PanelCommand::Run)
        ));
        // ...the rack rides along, wired to the controller: polling the bus
        // advances its duty denominator (what a unit's ONLINE lamp shows
        // depends on which images the working directory happens to hold, so
        // the cycle counter is the assertion that travels)
        let before = panel.rack.snapshot().cycles;
        m.bus.poll_interrupt_lines(100);
        assert_eq!(panel.rack.snapshot().cycles - before, 100);
        // ...and the tokens compose with ptb in either order
        for sub in ["panel-ptb", "ptb-panel"] {
            let m = build_703(sub).unwrap();
            assert!(matches!(m.display, Some(Display::Ray703 { .. })), "{sub}");
            assert!(m.control.is_some(), "{sub}");
        }
    }

    #[test]
    fn plain_ray703_is_headless_and_unthrottled() {
        let m = build_703("").unwrap();
        assert!(m.display.is_none());
        assert_eq!(m.throttle_hz, None);
        assert!(m.control.is_none());
    }

    /// `--fast-io` reaches the teletype through the factory. The probe is
    /// the second keystroke: the first rides the device's standing credit
    /// either way, but the second is available on the very next poll only
    /// when the pacing is off.
    #[test]
    fn fast_io_reaches_the_teletype() {
        for (fast_io, second_key) in [(true, 1u16), (false, 0u16)] {
            let dir = std::env::temp_dir()
                .join(format!("emu-registry-fastio-{fast_io}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let rom = dir.join("image.bin");
            std::fs::write(&rom, [0x10u8, 0x40]).unwrap(); // JMP 0x40
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(b'A').unwrap();
            tx.send(b'B').unwrap();
            let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
            let line = CommandLine { fast_io, rom: Some(rom), ..Default::default() };
            let mut m = build_with("ray703", line, console).unwrap();
            std::fs::remove_dir_all(&dir).ok();

            m.bus.io_write16(0xe9, 0); // DOT 14,9: connect the keyboard
            assert_eq!(m.bus.poll_interrupt_lines(0), 1, "the first key is free either way");
            m.bus.io_read16(0xed); // DIN 14,D: collect it
            assert_eq!(m.bus.poll_interrupt_lines(0), second_key, "fast_io={fast_io}");
        }
    }

    #[test]
    fn junk_703_subsystem_tokens_are_rejected() {
        assert!(build_703("panel-bogus").is_err());
        assert!(build_703("panel-ptb-panel").is_err());
        assert!(build_703("bogus").is_err());
        // a duplicated window token leaves a copy for the core match to
        // reject
        assert!(build_703("tty-tty").is_err());
        assert!(build_703("panel-tty-tty").is_err());
    }

    /// The tty token reroutes the endpoint's serial sink onto the paper:
    /// this drives the whole seam -- factory to endpoint to device to
    /// display payload -- through one teletype write.
    #[test]
    fn the_tty_subsystem_routes_output_onto_the_paper() {
        let mut m = build_703("tty").unwrap();
        let Some(Display::Ray703 { panel: None, tty: Some(tty), .. }) = m.display else {
            panic!("tty display without a panel expected");
        };
        // a teletype window alone does not ask for real time: the device
        // pacing already types at ten characters a second
        assert_eq!(m.throttle_hz, None);
        assert!(m.control.is_none());
        // DOT 14,E with 'A': the device's write function, straight to paper
        m.bus.io_write16(0xee, 0x8000 | b'A' as u16);
        tty.paper.with_lines(|lines, _| assert_eq!(lines[0][0], b'A'));
    }

    /// An Altair built through its factory over an image in a scratch file:
    /// the 8800's `image` subsystem, or the 680's monitor rom.
    fn build_altair(name: &str, sub: &str) -> io::Result<Machine> {
        let dir = std::env::temp_dir().join(format!("emu-registry-{name}-{sub}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("image.bin");
        std::fs::write(&rom, [0u8; 256]).unwrap();
        let m = build(name, CommandLine { sub, rom: Some(rom), ..Default::default() });
        std::fs::remove_dir_all(&dir).ok();
        m
    }

    /// Either Altair's `vt100` puts the console on a VT100's screen, with
    /// or without a panel and in any order, and a terminal alone asks for
    /// no clock of its own; a second `vt100`, and the `tty` the 703 has,
    /// are refused.
    #[test]
    fn an_altair_vt100_is_the_consoles_screen() {
        for sub in ["image-vt100", "vt100-image", "vt100-image-panel", "panel-vt100-image"] {
            let mut m = build_altair("altair8800", sub).unwrap();
            let Some(Display::Altair8800 { panel, vt100: Some(screen), .. }) = m.display else {
                panic!("{sub}: an 8800 VT100 expected");
            };
            assert_eq!(panel.is_some(), sub.contains("panel"), "{sub}");
            assert_eq!(m.throttle_hz.is_some(), sub.contains("panel"), "{sub}");
            m.bus.io_write8(0x11, b'A');
            assert!(screen.with(|t| t.line_text(0)).starts_with('A'), "{sub}");
        }
        for sub in ["vt100", "noterm-vt100", "vt100-panel"] {
            let mut m = build_altair("altair680", sub).unwrap();
            let Some(Display::Altair680 { panel, vt100: Some(screen), .. }) = m.display else {
                panic!("{sub}: a 680 VT100 expected");
            };
            assert_eq!(panel.is_some(), sub.contains("panel"), "{sub}");
            m.bus.write8(0xf000, 0x15); // out of master reset
            m.bus.write8(0xf001, b'Z');
            assert!(screen.with(|t| t.line_text(0)).starts_with('Z'), "{sub}");
        }
        assert!(build_altair("altair8800", "image").unwrap().display.is_none());
        assert!(build_altair("altair680", "").unwrap().display.is_none());
        assert!(build_altair("altair8800", "image-vt100-vt100").is_err());
        assert!(build_altair("altair680", "vt100-vt100").is_err());
        assert!(build_altair("altair8800", "image-tty").is_err());
        assert!(build_altair("altair680", "tty").is_err());
    }

    /// `--serial window` is teletype 1's line: a paper of its own for what
    /// multiplexer channel 0 prints, and the window's keys for its keyboard
    /// -- with no console window, which stays on the terminal.
    #[test]
    fn a_window_line_is_teletype_1s_paper_and_keyboard() {
        let dir = std::env::temp_dir().join(format!("emu-registry-window-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rom = dir.join("image.bin");
        std::fs::write(&rom, [0x10u8, 0x40]).unwrap(); // JMP 0x40
        let line = CommandLine { fast_io: true, serial: vec![SerialSpec::Window], rom: Some(rom), ..Default::default() };
        let mut m = build("ray703", line).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let Some(Display::Ray703 { panel: None, tty: None, terminals, .. }) = m.display else {
            panic!("a display with teletype 1's window alone expected");
        };
        let [terminal] = &terminals[..] else { panic!("one terminal window expected") };
        let Some((1, keys)) = &terminal.line else { panic!("teletype 1's window expected") };
        m.bus.io_write16(0xa2, 0); // DOT A,2: channel 0 for output
        assert_eq!(m.bus.poll_interrupt_lines(0), 1);
        assert_eq!(m.bus.io_read16(0xa1), 0, "channel 0, ready");
        m.bus.io_write16(0xa3, 0x80 | b'A' as u16); // DOT A,3
        terminal.paper.with_lines(|lines, _| assert_eq!(lines[0][0], b'A'));
        m.bus.io_write16(0xa1, 0); // DOT A,1: listening
        keys.send(b'K').unwrap();
        assert_eq!(m.bus.poll_interrupt_lines(0), 1);
        assert_eq!(m.bus.io_read16(0xa1), 0x8000 | 0x80 | b'K' as u16);
        terminal.paper.with_lines(|lines, _| assert_eq!(lines[0][1], b'K', "the set prints its key"));
        assert_eq!(m.bus.io_read16(0xef), 0, "nothing reached the console");
    }

    /// A port that is a line to the host has no window to be.
    #[test]
    fn only_a_703_teletype_takes_a_window() {
        assert!(serial::open(&SerialSpec::Window).is_err());
        assert_eq!(SerialSpec::parse("window"), Ok(SerialSpec::Window));
    }

    /// The tape window sees the tape `-r` threaded before it was attached,
    /// what the punch punches and its tearing off, and asks for no real
    /// time.
    #[test]
    fn the_tape_subsystem_mirrors_the_reader_and_the_punch() {
        let mut m = build_703("tape-ptb").unwrap();
        assert_eq!(m.throttle_hz, None);
        let Some(Display::Ray703 { panel: None, tty: None, tape: Some(tape), .. }) = m.display.take() else {
            panic!("tape display expected");
        };
        let deck = tape.deck;
        let snap = deck.snapshot();
        assert_eq!(&snap.reader_tape[..], &[0x10, 0x40], "-r is the tape");
        assert_eq!(snap.reader_pos, 0);
        m.bus.io_write16(0xc6, 0xa5); // DOT C,6: punch a frame
        let snap = deck.snapshot();
        assert_eq!((snap.punch_count, snap.punch_tail.as_slice(), snap.punch_motor), (1, &[0xa5][..], true));
        let path = std::env::temp_dir().join(format!("emu-registry-tape-{}", std::process::id()));
        m.bus.save_tape(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(deck.snapshot().punch_count, 0, "torn off");
    }

    /// The tape window's clicks reach the machine over the run loop's
    /// control channel, which a tape machine has without a panel: a tape
    /// threaded through the reader in place of `-r`, and the punch torn off
    /// into a new file.
    #[test]
    fn the_tape_windows_hands_reach_the_reader_and_the_punch() {
        use crate::console::TapeCommand;
        use crate::emulator::{Emulator, ExitReason, StopPolicy};
        let mut m = build_703("tape-ptb").unwrap();
        let Some(Display::Ray703 { tape: Some(tape), .. }) = m.display.take() else {
            panic!("tape display expected");
        };
        m.bus.io_write16(0xc6, 0x5a); // DOT C,6: punch a frame
        let ControlChannel { tx, rx, .. } = m.control.take().expect("a tape machine carries the control channel");
        drop(tx);
        let mut emu = Emulator::new(m.cpu, m.bus, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        emu.set_control(Some(rx));
        emu.set_stop_policy(StopPolicy::Halt);
        emu.set_halted(true);
        let path = std::env::temp_dir().join(format!("emu-registry-tearoff-{}", std::process::id()));
        std::fs::remove_file(&path).ok();
        tape.control.send(TapeCommand::Thread { reader: 0, frames: vec![7, 8, 9] }).unwrap();
        tape.control.send(TapeCommand::TearOff(path.clone())).unwrap();
        // a second tear-off over the file just written is refused
        tape.control.send(TapeCommand::TearOff(path.clone())).unwrap();
        let deck = tape.deck.clone();
        drop(tape);
        assert_eq!(emu.run(), ExitReason::Shutdown);
        let snap = deck.snapshot();
        assert_eq!((&snap.reader_tape[..], snap.reader_pos), (&[7, 8, 9][..], 0));
        assert_eq!(snap.punch_count, 0);
        assert_eq!(std::fs::read(&path).unwrap(), [0x5a]);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn the_window_tokens_compose_in_any_order() {
        for sub in ["panel-tty", "tty-panel", "tty-ptb", "ptb-tty", "panel-tty-ptb", "tape-tty", "ptb-tape-panel-tty"] {
            let m = build_703(sub);
            // three tokens exceed the one-non-window-token rule only if a
            // window token was not stripped; all of these must build
            let m = m.unwrap_or_else(|e| panic!("{sub}: {e}"));
            let Some(Display::Ray703 { panel, tty, .. }) = m.display else {
                panic!("{sub}: display expected");
            };
            assert_eq!(panel.is_some(), sub.contains("panel"), "{sub}");
            assert!(tty.is_some(), "{sub}");
        }
    }
}
