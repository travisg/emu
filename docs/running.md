# Running the emulator

Options and behavior common to every machine. Each machine has a file of its own beside this one; the debug port is in [debug-port.md](debug-port.md).

## Systems and the small options

- Systems: `6809`, `6809obc`, `altair680`, `altair8800`, `decmate2`, `kaypro`, `pdp8`, `ray703`, `rc2014`. An optional subsystem suffix selects a variant (e.g. `rc2014-cpm`); `6809-obc` is refused with a pointer to `6809obc`.
- `-c/--cpu` is accepted but ignored — the CPU is chosen by the system.
- `-l/--limit` bounds the run by *instruction* count (the name is historical); use it for non-interactive/automated runs. A limit of N executes N−1 instructions.
- `-t/--trace` writes one line of register state per instruction to a file — the fastest way to see what a machine is doing. It logs PC and registers but deliberately never the opcode: peeking would be a memory read that an untraced run doesn't make, which on a device register would change what the guest sees.

- The console puts the terminal in raw mode and passes every key through to the guest, Ctrl-C and Ctrl-D included. **Ctrl-] and then Ctrl-D exits cleanly**: Ctrl-] opens the emulator's own console (`docs/debug-port.md`), and Ctrl-D at its prompt ends the emulator as it ends a shell. A machine whose keyboard is a window (the Kaypro, the DECmate II, a `tty` or `vt100` machine) takes every key typed in the window, and its console is on the terminal it was started from. Closing any window exits too (Cmd-Q on macOS). Input that is not a terminal has no console; it ends the run when it ends, except on the Kaypro, which does not read it.

## Window size

**Cmd with `+` and `-` on macOS, left Alt with them elsewhere, zooms the window with the focus**, from 50% to 200% in steps, and with `0` puts it back to its own size (`src/console/zoom.rs`). Every window has it: the panels, the teletypes, the paper tapes, the VT100, the Kaypro's screen and the DECmate II's, and its keyboard. The guest never sees the keys.

The picture is drawn whole at its own size and scaled, on the display's own pixels, so on a Retina display a panel at 50% loses no detail. The VT100's window can be dragged to a size as well.

**Each kind of window opens at the size the keys last left one**, kept in the settings file as `zoom.NAME` in percent: `panel703`, `panel8800`, `panel680`, `panel8i`, `panel8e`, `tty` (every teletype), `tape`, `vt100`, `decmate2`, `lk201` (its keyboard) and `kaypro`. A size dragged to is not kept.

## The settings file

**What the emulator remembers between runs is in one file**, `~/.config/emu/settings` (under `$XDG_CONFIG_HOME` when that is set), which it writes itself (`src/settings.rs`, whose module doc is the reference): `name = value` lines with `#` comments, as a config file's settings are written. A change rewrites that name's line and leaves the rest as it found them, so the file can be edited by hand, and deleting it puts everything back.

It is not a config file: it names no machine, the command line cannot set it, and nothing a guest could tell depends on it. It holds the windows' sizes. Unit tests never read it; a harness that must not see the user's points `XDG_CONFIG_HOME` at a scratch directory.

## The launcher

**`--launch` (`-L`) is a menu** (`src/launcher/`): three columns, each with its own cursor: the machines; for the one selected, every file found for each of its modes, and each config file in `configs/` that names it; and its options — its window tokens, the drives its item does not fill (the DECmate II's and the Kaypro's B so far: space opens a list of what fits the drive, in place of the files' column until Enter or Esc closes it), its spare serial ports (each off, `pty` or `tcp:0`, and `window` on a line whose option says it takes one; a port is offered once the one before it is plugged in, since `--serial` fills them in turn), `--fast-io` and `--no-throttle`. Left/right and Tab go between the columns.

It knows no machine itself: each registry entry's `launch` field lists its modes (subsystem token, what it takes, `Media::Rom`/`Disk`/`Fixed`/`Unnamed`) and where to look for their files (directories, extensions, a name substring, a size), and its other drives (`LaunchDrive`: the option `--set` fills, the files that fit, and a file to offer though it is not there, for a machine that makes it), its `options` give the window tokens and the serial ports, and `catalog::scan` resolves the modes against the working directory; a machine or mode with nothing found shows what it wants and how to come by it (`fetch`). A config file whose files are not all there, or that does not parse, is a line saying so in place of an item.

The choice becomes an ordinary argument list that `main` parses as if typed — for a config file its path, with a window turned on by `--set` since `-s` may not go beside it — with the rest of the line after it, and is printed as `$ emu ...` as it starts — the launcher can start nothing the command line cannot. The terminal is put back before the machine's frontend saves it. `every_launch_mode_is_tokens_the_factory_takes` holds each mode, alone and with every window, to the factory, and a machine whose lines take a window to taking one on every port.

Bare `emu` opens it when stdin and stdout are both terminals and is the 6809 otherwise, so a script or harness that runs it with no arguments gets what it always did; `emu -s 6809` is the 6809 on a terminal.

## Config files and startup commands

**A config file is a machine and its settings written down** (`src/system/config.rs`, whose module doc is the format): the first line that is not blank or a `#` comment is `machine NAME`, the registry's name without tokens, and each line after it `name = value`, the value running to the end of the line; what is not named is as the machine has it when nothing is set, and paths are relative to the directory the emulator runs from, as the default roms are.

It is named bare or with `--config` (`-f`) and takes the place of `-s`, which is refused beside it; the rest of the command line is laid over it — `-r`, each `--disk` and `--serial`, `--printer`, `--fast-io` — and then each `--set NAME=VALUE` in turn, which sets any option by name and works without a file too.

`--options` lists the machine's options as a file names them, with the values each takes and its default, and `--print-config` prints the settings the whole line comes to as a config file, both exiting, so any command line can be turned into a file.

**After its settings a config file may have commands**, which run in order once the machine is built: every line that is not a single word and an `=` is one, in the debug port's language ([debug-port.md](debug-port.md)), and `--do COMMAND` adds one after them, with or without a file. They go through the port's own interpreter (`src/debug/session.rs`) with no socket, and three commands are there for them — `wait out TEXT`, which blocks until the guest has printed TEXT after the last text waited for; `wait quiet [MS]`, until it has printed nothing for that long; and `wait stopped`, until the machine is halted — with `timeout SECONDS` for how long a wait may take (60) and `echo TEXT` to say something.

A machine with commands starts halted and they begin before it has run an instruction, so a `write` or a `break` is in place first and a `wait out` sees the first character; `run` starts it, and a script that never says `run` (or `kill`) is refused unless a panel or `--debug` could. What a command has to say is printed on the terminal.

With commands the end of the terminal's input does not end the run, as it does without them (a closed stdin is only a keyboard nobody is at, and the commands say when the run ends), so a scripted run needs no stdin held open: `emu test.cfg < /dev/null`.

A command that is refused — a wait that timed out, a path that is not there — ends the emulator with the refusal on stderr under the line's place (`configs/x.cfg: line 9: ...`) and a failing exit status, and so does a shutdown under commands still to run, other than by their own `kill`: a script is a test that can fail.

When the commands are done and there is neither a panel nor a debug port, the run loop is told nothing is left to start a halted machine (`Control::Unattended`), and from there a halt ends the run as on a machine with none. `configs/rc2014-cpm.cfg` uses them to take the monitor to CP/M's prompt, and `tests/startup_commands.rs` runs the emulator itself on a config file that drives a program written there.

The pacing, `--limit`, `--trace`, `--debug`, `--halt` and `--restore` are the session's and stay on the command line.

`configs/` holds the tree's own (REX off its platter, alone and with teletype windows; Tiny BASIC on the 703; CP/M on the Altair 8800 and the RC2014; 680 BASIC on a VT100; OS/8 on the PDP-8, plain, under each of its panels and on a VT100), which the launcher lists, and `the_configs_in_the_tree_parse` holds them to the registry.

A machine started from a config file names its snapshots by the machine and its own tokens (`Config::subsystem`), which is not always what `-s` would have been typed as, so a snapshot goes back into a machine started the way it was taken.

## Clock rate: --throttle

**Every machine runs at its real clock rate by default** (the registry's `clock_hz`, announced at startup), so a bare `--throttle` only says out loud what already happens; `--throttle N` (or `--throttle=N`) paces to N Hz, which is slow motion for free; `--no-throttle` runs flat out, which is what a scripted or batch run wants — the `test/run_*` harnesses all pass it.

Cores report cycles per step via `Cpu::last_step_cycles`; a core that reports 0 announces itself once and runs uncapped, but all the cores here count, each from its manufacturer's figures — the 703 from appendix B's opcode index, the PDP-8 from DEC's fetch, defer and execute times, or Harris's cycle counts for the 6120, the 6800/6809/Z80/8080 from the Motorola, Zilog and Intel instruction tables, taken-branch and indexed-postbyte surcharges included.

Every machine has a registry `clock_hz`, which is what the default paces to: the Kaypro II at its 2.5 MHz, the Altair 680 at its 500 kHz, the Altair 8800 at its 2 MHz, the RC2014 at its 7.3728 MHz, the 6809 at Grant Searle's 1.8432 MHz E clock (7.3728 MHz crystal ÷ 4), the one-board 6809 at its 2 MHz (8 MHz oscillator ÷ 4), the 703 at its 4/7 MHz. The PDP-8's and the DECmate II's 10 MHz is no oscillator but the tenths of a microsecond their time is counted in, the DECmate's 6120 running at 8 MHz. So `-h` and the launcher give their speed in words (the registry's `speed`), and a `--throttle N` for either is in those tenths: 10000000 is full speed, and 5000000 half.

**`--throttle` is a knob on the cpu and only the cpu**: the hardware around it keeps the rate its real counterpart ran at, and `--fast-io` is the only thing that takes a device off that rate.

The resolved rate reaches the devices to make that true, through `Bus::set_device_pacing_hz` — a device's period is counted in cycles, so the rate those cycles are being issued at is what keeps a teletype's tenth of a second a tenth of a second of wall clock at any throttle, and the 703's time-of-day clock on time (the 703's teletype, disc and clock, and the Z80 machines' SIO alike). `--throttle 10000` on the 703 is a machine at a hundredth speed with a terminal still typing at ten characters a second. Far enough down that leaves a cpu too slow to answer fifty ticks a second — around `--throttle 10000` the 703 has fewer instructions to a tick than REX's scheduler takes to switch a task — which is the operator's call to make, not something the pacing second-guesses.

Under `--no-throttle` there is no wall clock in it at all: every device is back to counting its period in the machine's own cycles, which pass as fast as the host can issue them.

## --fast-io

`--fast-io` makes devices complete I/O instantly instead of at their period rates — currently that means the 703's teletype, which otherwise takes its real tenth of a second per character, its paper tape punch, its 74601 disc, and the SIO on both Z80 machines, whose characters otherwise take their frame time at the programmed baud rate in both directions (115200 on the RC2014's console, 300 on the Kaypro's keyboard), the one-board 6809's 16550, likewise, its far end then sending only when the receiver has room, and the Kaypro's floppy controller, whose bytes then come as fast as the guest's `HALT; INI` loop takes them — `FORMAT` runs about 1.4× faster, the loops' own cycles being most of a byte time — and whose Write Track waits for each of the guest's bytes and ends a byte time after its last rather than at the index (`src/dev/wd1793.rs`'s module doc), the PDP-8's paper tape and disk, its console line going at 9600 baud, and the DECmate II's drives, though not its keyboard and printer ports, whose characters DEC's software has to have at the line's own pace.

Some devices keep their time under it. The Altair 8800's 88-DCDD keeps its real 32 µs a byte, which the software's two-bytes-a-pass loops are timed against, and so does the 703's high speed reader: its 300 frames a second (3.3 ms a frame) is what lets a driver take a record's carriage return with a reading `DIN` and disconnect before the next frame can interrupt, which SYM I's driver depends on, and under `--no-throttle` it costs only cycles. The teletype's own reader keeps its ten frames a second for the same reason, while its keyboard and printer go instant.

The 703's time-of-day clock is deliberately exempt — a periodic interrupt with no period never returns — so `--fast-io` gives an instant terminal over unchanged scheduling slices.

It is a different axis from `--throttle` — whether a device charges any time at all, versus what a second of device time is worth in cycles — so the two compose, and fast-io outranks a pacing rate on the devices that take it: `-s ray703-panel --fast-io` is a real-time panel with an instant terminal. Every machine lists it as its `fast-io` option; a machine with no device timing to disable ignores it.

## --serial

**`--serial pty|tcp:PORT` plugs the host into a machine's spare serial port** (`src/console/serial.rs`): the Kaypro's RS-232 port (SIO channel A — B is the keyboard), the RC2014's SIO channel B, the Altair 8800's 88-2SIO port 1, and the 703's teletypes 1-3 on its Teletype Multiplexer's channels 0-2, one `--serial` each in turn. Each is a line option in the machine's registry entry, which names it; `-h` lists them, and more `--serial`s than a machine has ports are refused.

`pty` opens a pseudo-terminal in raw mode and prints the slave's path; `tcp:PORT` listens on localhost for one client at a time (`tcp:0` picks a free port, which the startup line names — how a harness finds it).

The far end comes back as a second `ConsoleEndpoint`, polled into the SIO beside the console and written from the machine's `io_write8`. On the RC2014 it honours RTS like the console; on the Kaypro it does not, because the rom's init table leaves channel A's RTS off and nothing raises it — a far end that waited on it would never send — so there what arrives faster than the guest reads overruns the SIO's FIFO, as on the machine.

What the guest transmits goes through a bounded queue to a writer thread, so a far end that is absent or not reading loses bytes instead of stalling the CPU — a line with nothing on it — and nothing is replayed to a client that connects later: a TCP client's byte is sent without waiting or dropped, and what sits unread in the pty for a quarter of a second is flushed (the slave is held open here to keep its raw mode, so an absent terminal and one that has stopped reading look the same).

Grant Searle's RC2014 monitor takes its console from whichever channel sees a space first, so `rc2014-cpm --serial tcp:0` is a machine that can be driven entirely over a socket.
