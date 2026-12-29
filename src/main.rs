// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Entry point: parse args, build the machine, run the CPU on its own thread
//! while the console frontend owns the main thread.

use emu::console::sdl::SdlFrontend;
use emu::console::serial::SerialSpec;
use emu::console::terminal::TerminalFrontend;
use emu::console::windows::WindowsFrontend;
use emu::console::{ConsoleEndpoint, ConsoleFrontend};
use emu::debug::server::{spawn_unix, DebugServer};
use emu::debug::session::{spawn_script, Script, ScriptLine};
use emu::debug::{DebugSink, TapWriter};
use emu::emulator::{Emulator, StopPolicy};
use emu::system::config::{Arg, CommandLine};
use emu::system::registry;
use std::io::BufWriter;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

/// What `--throttle` asked for. `RealTime` means "the machine's own clock
/// rate, from the registry"; an explicit rate gives slow motion (or fast
/// motion) for free; `Flat` is `--no-throttle`, running uncapped. `Unset`
/// means neither flag was given, which is real time on any machine whose
/// registry entry names a clock rate -- every one of them today.
enum ThrottleArg {
    Unset,
    Flat,
    RealTime,
    Hz(u64),
}

struct Args {
    /// `-s`: the machine and its tokens; `None` leaves it to a config file,
    /// or to the default machine.
    system: Option<String>,
    /// A config file, named bare or with `--config`: the machine and its
    /// settings, which the rest of the line is laid over.
    config: Option<PathBuf>,
    /// `--set NAME=VALUE`, in order: options by name, applied last.
    sets: Vec<(String, String)>,
    /// `--print-config`: write the settings as a config file and exit.
    print_config: bool,
    /// `--options`: list the machine's options and exit.
    list_options: bool,
    /// `--do COMMAND`, in order: commands for the built machine, after a
    /// config file's own.
    dos: Vec<String>,
    rom: Option<PathBuf>,
    limit: Option<i64>,
    trace: Option<PathBuf>,
    throttle: ThrottleArg,
    /// `--fast-io`: devices complete instantly instead of at period rates.
    /// A different axis from `--throttle`, which paces the machine against the
    /// wall clock and with it what a second of device time is worth in cycles;
    /// this decides whether a device charges any time at all, so the two
    /// compose (a real-time CPU with an instant terminal is the useful panel
    /// combination) and fast-io outranks a pacing rate.
    fast_io: bool,
    /// `--disk PATH`, once per drive: the disk images, in place of the
    /// fixed name under disks/, the first drive's first.
    disks: Vec<PathBuf>,
    /// `--serial SPEC`, given once per spare serial port: their host ends.
    serial: Vec<SerialSpec>,
    /// `--printer FILE`: a printer on the machine's printer port.
    printer: Option<PathBuf>,
    /// `--debug PATH`: listen on a Unix socket for a debugger.
    debug: Option<PathBuf>,
    /// `--halt`: start halted, waiting for RUN from the panel or the port.
    halt: bool,
    /// `--restore PATH`: start from a snapshot instead of from reset.
    restore: Option<PathBuf>,
}

/// The help text: `-h` prints it on stdout, a bad option on stderr.
fn usage(argv0: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    writeln!(out, "usage: {argv0} [config-file] [-s system[-variant...]] [-r rom] [options]").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "systems (default 6809, or the --launch menu when run bare on a terminal):").unwrap();
    for s in registry::SYSTEMS {
        writeln!(out, "  {:<12}{}", s.name, s.title).unwrap();
        writeln!(out, "  {:<12}cpu {}, rom {}", "", s.cpu_and_speed(), s.default_rom()).unwrap();
        for (token, what) in s.tokens() {
            writeln!(out, "  {:<12}{:<18}{what}", "", format!("{}-{token}", s.name)).unwrap();
        }
        // each in turn, in the order listed
        for (flag, arg) in [("--disk", Arg::Disk), ("--serial", Arg::Serial), ("--printer", Arg::Printer)] {
            for option in s.spelled(arg) {
                writeln!(out, "  {:<12}{flag:<18}{}", "", option.summary()).unwrap();
            }
        }
    }
    writeln!(out, "  panel, tty and vt100 combine with another variant in any order, e.g. altair8800-disk-vt100").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "options:").unwrap();
    for (opt, what) in [
        ("FILE, --config FILE", "a config file: a machine and its settings, the rest of the line laid over it"),
        ("-s, --system NAME", "the machine to run, from the list above"),
        ("-r, --rom FILE", "a rom, tape or image in place of the system's default"),
        ("-l, --limit N", "stop after N-1 instructions"),
        ("-t, --trace FILE", "write one line of cpu state per instruction to FILE"),
        ("--throttle [HZ]", "pace to HZ; bare, the machine's own clock (default)"),
        ("--no-throttle", "run flat out"),
        ("--fast-io", "devices finish i/o at once, not at real speed"),
        ("--disk FILE", "mount FILE in place of the default disk (above); again for the next drive"),
        ("--serial pty|tcp:PORT", "a spare serial port (above) on a pty or localhost port; once per port"),
        ("--serial window", "a 703 teletype's port in a teletype window of its own"),
        ("--printer FILE", "a printer on the printer port (above), appending to FILE"),
        ("--set NAME=VALUE", "set one of the machine's options by name, as a config file does"),
        ("--do COMMAND", "a command for the machine once it is built, as a config file's are; in order"),
        ("--print-config", "print the settings as a config file and exit"),
        ("--options", "list the machine's options, as a config file or --set names them, and exit"),
        ("--debug SOCKET", "debug port on a unix socket, for tools/emudbg.py"),
        ("--halt", "start halted; needs a panel or --debug to run"),
        ("--restore FILE", "start from a snapshot of the same system"),
        ("-L, --launch", "pick the machine and what to load from a menu (bare emu on a terminal)"),
        ("-c, --cpu TYPE", "accepted and ignored: the system picks the cpu"),
        ("-h, --help", "this help"),
    ] {
        writeln!(out, "  {opt:<24}{what}").unwrap();
    }
    writeln!(out).unwrap();
    writeln!(out, "Devices keep real time at any --throttle rate.").unwrap();
    writeln!(out, "Ctrl-C and Ctrl-D go to the guest; on a terminal Ctrl-] is the emulator's console, and Ctrl-D there exits.").unwrap();
    out
}

/// Mirrors the C++ `getopt_long` handling, including `--cpu` being accepted
/// and ignored (the cpu is chosen by the system).
fn parse_args(argv: Vec<String>) -> Result<Args, ()> {
    let argv0 = argv.first().cloned().unwrap_or_else(|| "emu".to_string());

    // --print-config writes a file on stdout, which the notes below would
    // otherwise be mixed into
    let quiet = argv.iter().any(|a| a == "--print-config" || a == "--options");
    let note = |text: String| {
        if !quiet {
            println!("{text}");
        }
    };

    let mut args = Args {
        system: None,
        config: None,
        sets: Vec::new(),
        print_config: false,
        list_options: false,
        dos: Vec::new(),
        rom: None,
        limit: None,
        trace: None,
        throttle: ThrottleArg::Unset,
        fast_io: false,
        disks: Vec::new(),
        serial: Vec::new(),
        printer: None,
        debug: None,
        halt: false,
        restore: None,
    };

    let mut i = 1;
    while i < argv.len() {
        let raw = argv[i].as_str();

        // getopt_long also took `--option=value`, and for the optional-rate
        // --throttle the attached form was the only way to name a rate at
        // all -- so peel it off and accept both spellings. Short options
        // never had it.
        let (arg, attached) = match raw.split_once('=') {
            Some((name, val)) if raw.starts_with("--") => (name, Some(val.to_string())),
            _ => (raw, None),
        };

        // returns the value for an option that takes one
        let value = |i: &mut usize| -> Option<String> {
            if attached.is_some() {
                return attached.clone();
            }
            *i += 1;
            argv.get(*i).cloned()
        };

        match arg {
            "-h" | "--help" => {
                print!("{}", usage(&argv0));
                std::process::exit(0);
            }
            "-c" | "--cpu" => {
                let v = value(&mut i).ok_or(())?;
                note(format!("cpu option: '{v}'"));
            }
            "-r" | "--rom" => {
                let v = value(&mut i).ok_or(())?;
                note(format!("rom option: '{v}'"));
                args.rom = Some(PathBuf::from(v));
            }
            "-s" | "--system" => {
                let v = value(&mut i).ok_or(())?;
                note(format!("system option: '{v}'"));
                args.system = Some(v);
            }
            "-l" | "--limit" => {
                let v = value(&mut i).ok_or(())?;
                let n: i64 = v.parse().map_err(|_| ())?;
                note(format!("cycle limit set to: {n}"));
                args.limit = Some(n);
            }
            "-t" | "--trace" => {
                let v = value(&mut i).ok_or(())?;
                note(format!("tracing instructions to: '{v}'"));
                args.trace = Some(PathBuf::from(v));
            }
            "--throttle" => {
                // The rate is optional: bare --throttle means the machine's
                // own clock. `--throttle=N` names one outright and a junk N
                // is an error; otherwise a next argument that parses as a
                // number is the rate, not a config file.
                let rate = match &attached {
                    Some(v) => match v.parse::<u64>() {
                        Ok(hz) => Some(hz),
                        Err(_) => {
                            eprintln!("--throttle: '{v}' is not a rate in Hz");
                            return Err(());
                        }
                    },
                    None => match argv.get(i + 1).and_then(|v| v.parse::<u64>().ok()) {
                        Some(hz) => {
                            i += 1;
                            Some(hz)
                        }
                        None => None,
                    },
                };
                match rate {
                    Some(0) => {
                        eprintln!("--throttle: rate must be nonzero");
                        return Err(());
                    }
                    // The resolved rate is announced once the machine is
                    // built, so nothing is printed here.
                    Some(hz) => args.throttle = ThrottleArg::Hz(hz),
                    None => args.throttle = ThrottleArg::RealTime,
                }
            }
            "--no-throttle" => {
                if attached.is_some() {
                    eprintln!("--no-throttle takes no value");
                    return Err(());
                }
                note("running flat out, machine default or not".to_string());
                args.throttle = ThrottleArg::Flat;
            }
            "--fast-io" => {
                if attached.is_some() {
                    eprintln!("--fast-io takes no value");
                    return Err(());
                }
                note("devices will complete i/o instantly".to_string());
                args.fast_io = true;
            }
            "--disk" => {
                let v = value(&mut i).ok_or(())?;
                note(format!("disk option: '{v}'"));
                args.disks.push(PathBuf::from(v));
            }
            "--serial" => {
                let v = value(&mut i).ok_or(())?;
                match SerialSpec::parse(&v) {
                    Ok(spec) => args.serial.push(spec),
                    Err(e) => {
                        eprintln!("--serial: {e}");
                        return Err(());
                    }
                }
            }
            "--printer" => {
                let v = value(&mut i).ok_or(())?;
                args.printer = Some(PathBuf::from(v));
            }
            "--debug" => {
                let v = value(&mut i).ok_or(())?;
                args.debug = Some(PathBuf::from(v));
            }
            "--halt" => {
                if attached.is_some() {
                    eprintln!("--halt takes no value");
                    return Err(());
                }
                args.halt = true;
            }
            "--restore" => {
                let v = value(&mut i).ok_or(())?;
                args.restore = Some(PathBuf::from(v));
            }
            "-f" | "--config" => {
                let v = value(&mut i).ok_or(())?;
                if args.config.replace(PathBuf::from(&v)).is_some() {
                    eprintln!("a second config file, '{v}': one machine at a time");
                    return Err(());
                }
            }
            "--set" => {
                let v = value(&mut i).ok_or(())?;
                let Some((name, text)) = v.split_once('=') else {
                    eprintln!("--set: '{v}' is not NAME=VALUE");
                    return Err(());
                };
                args.sets.push((name.trim().to_string(), text.trim().to_string()));
            }
            "--do" => {
                let v = value(&mut i).ok_or(())?;
                args.dos.push(v);
            }
            "--print-config" => args.print_config = true,
            "--options" => args.list_options = true,
            // a bare word is a config file
            file if !file.starts_with('-') => {
                if args.config.replace(PathBuf::from(file)).is_some() {
                    eprintln!("a second config file, '{file}': one machine at a time");
                    return Err(());
                }
            }
            _ => {
                eprintln!("unknown option '{raw}'");
                eprint!("{}", usage(&argv0));
                return Err(());
            }
        }
        i += 1;
    }

    Ok(args)
}

/// `--launch` anywhere on the line, or no arguments at all on a terminal:
/// run the picker, and stand what it chose in for the flag, ahead of the
/// rest of the line, which so gets the last word on anything both name.
/// With no arguments and no terminal -- a script, a pipe -- it is the 6809
/// as ever. `Err` is the exit status to leave with.
fn launch(mut argv: Vec<String>) -> Result<Vec<String>, ExitCode> {
    use std::io::IsTerminal;
    let bare = argv.len() == 1 && std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    match argv.iter().position(|a| a == "--launch" || a == "-L") {
        Some(at) => {
            argv.remove(at);
        }
        None if bare => {}
        None => return Ok(argv),
    }
    let extra = argv.split_off(1);
    match emu::launcher::run(std::path::Path::new("."), &argv[0], extra) {
        Ok(Some(chosen)) => {
            // the line that starts the same thing again without the picker
            let words: Vec<String> = chosen.iter().map(|a| emu::launcher::picker::quote(a)).collect();
            println!("$ {} {}", argv[0], words.join(" "));
            argv.extend(chosen);
            Ok(argv)
        }
        Ok(None) => Err(ExitCode::SUCCESS),
        Err(e) => {
            eprintln!("--launch: {e}");
            Err(ExitCode::FAILURE)
        }
    }
}

fn main() -> ExitCode {
    let argv = match launch(std::env::args().collect()) {
        Ok(argv) => argv,
        Err(code) => return code,
    };
    let Ok(args) = parse_args(argv) else {
        return ExitCode::FAILURE;
    };

    // The machine and its settings: a config file's, or `-s`'s machine as
    // it is when nothing is set -- the 6809 when neither names one.
    let mut script = Script::default();
    let (desc, mut config, system) = match (&args.config, &args.system) {
        (Some(_), Some(_)) => {
            eprintln!("a config file and -s both name the machine: give one");
            return ExitCode::FAILURE;
        }
        (Some(path), None) => {
            let parsed = std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|text| registry::parse_config(&text));
            let parsed = match parsed {
                Ok(parsed) => parsed,
                Err(e) => {
                    eprintln!("{}: {e}", path.display());
                    return ExitCode::FAILURE;
                }
            };
            script.lines.extend(
                parsed.commands.into_iter().map(|(n, text)| ScriptLine { at: format!("{}: line {n}", path.display()), text }),
            );
            let desc = registry::find(parsed.config.system()).expect("a config's machine is the registry's");
            (desc, parsed.config, None)
        }
        (None, system) => {
            let system = system.clone().unwrap_or_else(|| "6809".to_string());
            let Some(desc) = registry::find(&system) else {
                eprintln!("unknown system '{system}', aborting");
                return ExitCode::FAILURE;
            };
            (desc, desc.defaults(), Some(system))
        }
    };

    // The rest of the command line, laid over them: the tokens after the
    // machine's name, the files and lines the flags name, and then each
    // --set in turn.
    let subsystem = system.as_deref().map_or("", |s| registry::split_name(s).1);
    let applied = desc
        .apply(
            &mut config,
            CommandLine {
                sub: subsystem,
                rom: args.rom,
                disks: args.disks,
                serial: args.serial,
                printer: args.printer,
                fast_io: args.fast_io,
            },
        )
        .and_then(|()| args.sets.iter().try_for_each(|(name, text)| config.set(name, text).map_err(|e| format!("--set: {e}"))));
    if let Err(e) = applied {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    // --do's commands go after a config file's, and are the debug port's
    for text in args.dos {
        if let Err(e) = emu::debug::protocol::parse_in(&text, desc.radix) {
            eprintln!("--do {text}: {e}");
            return ExitCode::FAILURE;
        }
        script.lines.push(ScriptLine { at: "--do".to_string(), text });
    }
    let scripted = !script.lines.is_empty();
    if args.list_options {
        println!("{}: {}", desc.name, desc.title);
        print!("{}", emu::system::config::Config::describe(desc.options));
        return ExitCode::SUCCESS;
    }
    if args.print_config {
        print!("{}", config.to_text());
        for line in &script.lines {
            println!("{}", line.text);
        }
        return ExitCode::SUCCESS;
    }
    if let Some(path) = &args.config {
        println!("config is {}", path.display());
    }
    if let Some(rom) = config.rom() {
        println!("rom is {}", rom.display());
    }
    // The machine's name for its snapshots: as -s gave it, or from a config
    // file the machine and its own tokens.
    let system = system.unwrap_or_else(|| match config.subsystem() {
        sub if sub.is_empty() => desc.name.to_string(),
        sub => format!("{}-{sub}", desc.name),
    });

    // Create the console.
    let shutdown = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let mut endpoint = ConsoleEndpoint::new(rx, Box::new(std::io::stdout()));
    // The debugger's keyboard: a second sender on the same channel the
    // frontend feeds, taken before the frontend takes `tx`.
    let keys_tx = tx.clone();
    // The debugger's tap on the serial output goes in before the factory
    // runs, so a factory that retargets the output (the teletype window)
    // cannot displace it.
    // Startup commands go through the port's machinery and need it too,
    // and so does the terminal's own console, which a real terminal has
    // behind Ctrl-] (`console/terminal.rs`).
    let interactive = {
        use std::io::IsTerminal;
        std::io::stdin().is_terminal()
    };
    let sink = (args.debug.is_some() || scripted || interactive).then(DebugSink::new);
    if let Some(sink) = &sink {
        endpoint.set_tap(Box::new(TapWriter(sink.clone())));
    }

    // Build the machine object
    let mut machine = match (desc.factory)(&config, endpoint) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error initializing system: {e}");
            return ExitCode::FAILURE;
        }
    };

    // The frontend is chosen by what the machine returned to display, not by
    // its name. Build it before the cpu thread starts so an SDL failure is a
    // clean exit rather than a spawned thread with nowhere to go.
    let mut frontend: Box<dyn ConsoleFrontend> = match machine.display {
        Some(display @ emu::console::Display::CharCell { .. }) => {
            match SdlFrontend::new(tx, display) {
                Ok(f) => Box::new(f),
                Err(e) => {
                    eprintln!("error initializing SDL: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        // a panel, teletypes or both, in windows of their own
        Some(display) => match WindowsFrontend::new(tx, display) {
            Ok(f) => Box::new(f),
            Err(e) => {
                eprintln!("error initializing SDL: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => Box::new(TerminalFrontend::new(tx)),
    };

    // Throttle precedence: --no-throttle and an explicit rate beat a bare
    // --throttle (the machine's own clock, from the registry), which is also
    // what nothing given resolves to -- a machine runs at the rate its real
    // counterpart ran at unless told otherwise. A machine whose registry entry
    // names no clock falls back to whatever rate its factory chose, and runs
    // flat out if that is none either.
    let throttle_hz = match args.throttle {
        ThrottleArg::Flat => None,
        ThrottleArg::Hz(hz) => Some(hz),
        ThrottleArg::RealTime => match desc.clock_hz {
            Some(hz) => Some(hz),
            None => {
                eprintln!(
                    "--throttle: system '{}' has no known clock rate; give one explicitly",
                    desc.name
                );
                return ExitCode::FAILURE;
            }
        },
        ThrottleArg::Unset => desc.clock_hz.or(machine.throttle_hz),
    };

    // Devices measure their periods in cycles, so they need the rate those
    // cycles are being issued at to keep a tenth of a second a tenth of a
    // second: a machine held to 10 kHz would otherwise take its teletype down
    // with it, minutes to the character. Set after the throttle is resolved
    // rather than through the machine's settings, because its own default rate
    // is only known once the factory has built it.
    match throttle_hz {
        Some(hz) => {
            machine.bus.set_device_pacing_hz(hz);
            // where the rate is no clock's, a full one is said to be that
            if desc.speed.is_some() && desc.clock_hz == Some(hz) {
                println!("throttling cpu to its real speed, timed in units of {} ns", 1_000_000_000 / hz);
            } else {
                println!("throttling cpu to {hz} Hz");
            }
        }
        None => println!("cpu is unthrottled"),
    }

    let has_panel = machine.panel.is_some();
    if args.halt && !has_panel && args.debug.is_none() && !scripted && !interactive {
        eprintln!("--halt: nothing could start the machine again; add a front panel or --debug");
        return ExitCode::FAILURE;
    }
    // A machine with commands starts halted, and nothing but they, a panel
    // or a debugger starts it.
    let unattended = !has_panel && args.debug.is_none();
    if scripted && unattended && !script.starts_or_ends() {
        eprintln!("the commands never start the machine, and nothing else could: add 'run'");
        return ExitCode::FAILURE;
    }
    let addressing = machine.cpu.addressing();
    let mut emu = Emulator::new(machine.cpu, machine.bus, Arc::clone(&shutdown));
    emu.set_system(&system);
    emu.set_cycle_limit(args.limit);
    emu.set_throttle(throttle_hz);
    emu.set_panel_state(machine.panel);
    emu.set_debug_sink(sink.clone());
    // the console alone keeps no history until it is opened
    emu.set_history(args.debug.is_some() || scripted);
    // The run loop's control channel: the factory made one for a window
    // with controls on it -- a panel, or the Kaypro's and DECmate's drives -- and
    // the window holds a clone of the sender inside the display; the debug
    // port shares it or gets one of its own.
    let has_window_controls = machine.control.is_some();
    let (ctl_tx, ctl_rx, window_wake) = match machine.control {
        Some(registry::ControlChannel { tx, rx, wake }) => (tx, rx, wake),
        None => {
            let (tx, rx) = mpsc::channel();
            (tx, rx, None)
        }
    };
    let window_waits = window_wake.is_some();
    // The console's flag, raised when Ctrl-] first opens it, and that of a
    // window which raises one.
    let wake = window_wake.unwrap_or_default();
    if has_window_controls && !window_waits || args.debug.is_some() || scripted {
        emu.set_control(Some(ctl_rx));
    } else if interactive || window_waits {
        // nobody is on the channel until the console is opened or the
        // window has something to send, and until then the run loop only
        // looks at the flag
        emu.set_dormant_control(ctl_rx, Arc::clone(&wake));
    }
    if has_panel || args.debug.is_some() || scripted {
        // Each has a RUN switch, so a HLT halts to it instead of ending
        // the process. A panel machine starts halted, as a real one did at
        // power-on, and so does one with commands, which begin before it
        // has run an instruction; a debug machine only on request.
        emu.set_stop_policy(StopPolicy::Halt);
        emu.set_halted(has_panel || args.halt || scripted);
    }
    // The port's side of the machine, for the socket's connections and the
    // commands alike. It holds a sender on the control channel for as long
    // as `main` runs, so the channel outlasts the commands.
    let server = (args.debug.is_some() || scripted || interactive).then(|| DebugServer {
        control: ctl_tx.clone(),
        keys: keys_tx,
        sink: sink.clone().unwrap_or_default(),
        shutdown: Arc::clone(&shutdown),
        banner: format!(
            "emu debug port: system={} cpu={} unit={} endian={} radix={}",
            desc.name,
            desc.cpu,
            addressing.unit_bytes,
            match addressing.endian {
                emu::bus::Endian::Big => "big",
                emu::bus::Endian::Little => "little",
            },
            addressing.radix.name()
        ),
        radix: addressing.radix,
        windows: frontend.windows(),
    });
    // Main's own sender goes away so that, with no debug port and no
    // commands, closing the panel window disconnects the channel and ends
    // the run.
    drop(ctl_tx);
    if let Some(path) = args.trace {
        match std::fs::File::create(&path) {
            Ok(f) => emu.set_trace(Some(Box::new(BufWriter::new(f)))),
            Err(e) => {
                eprintln!("error opening trace file '{}': {e}", path.display());
                return ExitCode::FAILURE;
            }
        }
    }
    emu.reset();
    // after the reset, which would otherwise undo it
    if let Some(path) = &args.restore {
        if let Err(e) = std::fs::read(path).map_err(|e| e.to_string()).and_then(|data| emu.restore(&data)) {
            eprintln!("--restore {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
        println!("restored {}", path.display());
    }
    if has_panel {
        // the machine starts halted, as a real one did at power-on
        println!("halted at the front panel; press RUN to start");
    } else if scripted {
        println!("halted; its commands start it");
    } else if args.halt {
        println!("halted; run from the debugger to start");
    }
    // commands say when the run ends; with them a closed stdin is only a
    // keyboard nobody is at
    frontend.set_end_of_input_exits(!scripted);
    if let (Some(server), true) = (&server, interactive) {
        frontend.set_console(emu::console::terminal::Console { server: server.clone(), wake });
    }

    // The listener comes up before the cpu thread, so a client that
    // connects as soon as the socket exists finds the machine still halted
    // if --halt asked for that.
    let server_thread = match (&server, &args.debug) {
        (Some(server), Some(path)) => match spawn_unix(path.clone(), server.clone()) {
            Ok(handle) => {
                println!("debug port on {}", path.display());
                Some(handle)
            }
            Err(e) => {
                eprintln!("error opening debug socket '{}': {e}", path.display());
                return ExitCode::FAILURE;
            }
        },
        _ => None,
    };

    // The whole emulator moves onto the cpu thread; only the shutdown flag and
    // the keystroke channel cross the boundary.
    println!("Starting system thread");
    let cpu_thread = std::thread::spawn(move || {
        let reason = emu.run();
        println!("system thread stopping, {reason:?}");
        reason
    });

    // The commands, beside the machine and the frontend: they begin with
    // the machine halted, so nothing it prints is ahead of them.
    let script_thread = match (&server, scripted) {
        (Some(server), true) => Some(spawn_script(server.clone(), script, unattended)),
        _ => None,
    };

    frontend.run(Arc::clone(&shutdown));

    println!("exiting run");
    shutdown.store(true, Ordering::SeqCst);
    let _ = cpu_thread.join();
    println!("main system thread stopped");
    // a command that was refused has said so; the status says it too
    let commands_ok = script_thread.is_none_or(|t| t.join().unwrap_or(false));
    if let Some(server) = server_thread {
        // it sees the flag within a poll and removes the socket file
        let _ = server.join();
    }

    if commands_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
