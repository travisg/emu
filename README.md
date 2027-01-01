# Emu: Terminal-driven Vintage System Emulator

A terminal-driven emulator for several vintage computer systems, written in Rust.

## Supported Systems

- **System09 (Motorola 6809)**: boots the 6809 BASIC ROM to a prompt on the terminal.
- **6809 one-board computer (Motorola 6809)**: a home-made board with a 16550 UART, running its
  own ROM monitor on the terminal; the 16550 is modelled down to its FIFOs and interrupts.
- **MITS Altair 680b (Motorola 6800)**: boots the MITS PROM monitor on the terminal, with VTL-2 in
  its PROM socket, and `-s altair680-basic` loads Altair 680 BASIC off its paper tape through the
  monitor — and `-s altair680-panel` draws the 680b's front panel, its lamps on the live bus.
- **MITS Altair 8800 (Intel 8080)**: no ROM: keys in MITS's bootstrap loader and loads Altair BASIC
  4.0 off its paper tape, as an operator at the front panel did — and `-s altair8800-panel` draws
  that front panel, lamps, toggles, EXAMINE and DEPOSIT and all. It runs in a web page too.
  `-s altair8800-disk` adds the 88-DCDD floppy drives and MITS's disk boot loader, and boots
  CP/M 2.2 off an 8-inch disk; Disk BASIC, Altair DOS and the rest of the Altair disks boot too.

  On either Altair a `vt100` token puts the console on a DEC VT100 in a window of its own instead
  of the terminal: 80 by 24 on a phosphor screen, with the VT100's escape sequences and keys, so
  CP/M software installed for a VT100 (SuperCalc, the Altair Clone disks' LADDER and CATCHUM)
  draws as it would on one.
- **RC2014 (Zilog Z80)**: boots the factory ROM image — Grant Searle's monitor into Microsoft
  BASIC 4.7b — on the terminal, over an interrupt-driven serial port.
- **Kaypro II (Zilog Z80)**: boots CP/M 2.2 from a floppy image into an SDL2 window, with a
  keyboard and its bell, two floppy drives that keep what CP/M saves and format new disks, and a
  printer port.
- **DEC PDP-8/E (12-bit)**: boots OS/8 off an RK05 pack on the terminal, with BASIC, FORTRAN IV
  and Adventure on it, or loads a paper tape as the binary loader did (`-s pdp8-bin`). It is put
  together from a list of devices, each at its own device codes, and everything about it is
  octal, the emulator's console included, and `-s pdp8-panel` draws the PDP-8/I's front
  panel, which shows every register at once, its lamps live and its switches and keys working
  (`-s pdp8-panel8e` is the 8/E's own console, with one row of lamps behind a selector).
  The console is a teletype, or a VT100 at 9600 baud (`-s pdp8-vt100`); `configs/pdp8-vt100.cfg`
  is the screen beside the panel. `-s pdp8-8i` gives it the PDP-8/I's processor and
  `pdp8-6120` the DECmate's, and `pdp8-eae` has the extended arithmetic element. Written from
  DEC's description of the machine and held to DEC's own diagnostics.
- **DECmate II (1982)**: DEC's PDP-8 word processor, a 6120 with a screen, a keyboard, RX50
  floppies and a hard disk. `-s decmate2` boots OS/278 to its prompt in a window, and
  DECmate/WPS, the word processor it was sold for, runs from its own diskette or off the hard
  disk. Cmd-K (left Alt-K elsewhere) opens a picture of the keyboard, for the keys yours lacks.
  A strip under the screen shows what each drive is doing, and a click there changes its
  diskette or resets the machine. DEC's own System Test finds nothing wrong with it.
- **Raytheon 703 (1967, 16-bit)**: a machine with no ROM at all, running sixteen levels of real
  interrupts, an interrupt-driven teletype, a fixed-head disc and a working front panel. Not a
  port of anything — it is written from the manufacturer's manuals. See below.

## Prerequisites

- A Rust toolchain (`cargo`)
- The SDL2 development package (`libsdl2-dev` on Debian/Ubuntu, `sdl2` on Homebrew/MacPorts) — the
  windows link it dynamically, and it's a build requirement even if you never open one
- `pkg-config`, which is how the build finds that SDL2: any install prefix works as long as
  `pkg-config sdl2` resolves, so MacPorts (`/opt/local`) and Homebrew (`/usr/local` or
  `/opt/homebrew`) need no configuration. Point `PKG_CONFIG_PATH` at the directory holding
  `sdl2.pc` if it's installed somewhere unusual
- ROM images, which are not in the repo — see [ROM and disk images](#rom-and-disk-images) below.
  Only the 703 and the one-board 6809 run without any

## Building

```bash
cargo build              # target/debug/emu
cargo build --release    # target/release/emu, considerably faster
```

## ROM and disk images

The images the machines boot are not in the repository, but for the one-board 6809's own monitor.
They are third-party ROM dumps, paper tapes and disks, which this project's license does not
cover. `tools/rom-manifest.txt` records what each one is and what it hashes to, and

```bash
tools/fetch-roms.py      # into roms/ and disks/, verified against the manifest
```

fetches them: from a local archive if `EMU_ROM_ARCHIVE` names one, otherwise from the copies kept
on this repository's GitHub release, or failing that from the site each came from.
`tools/mirror-index.txt` lists those copies, with their origins and terms. An image already there is checked and never overwritten. `--dry-run` says what it
would do and fetches nothing.

The emulator looks for them under `roms/` and `disks/` relative to the **current directory**, so
run it from the top of the checkout. `-h` lists each system with its default ROM and its variants,
and `-r` overrides the ROM.

The Raytheon 703 needs none of this. It has no ROM to fetch, and its guests are built from source
in this tree:

```bash
make -C test ray703      # assembles every 703 guest into roms/703
```

## Running

Show the help: every system with its default ROM and variants, then the options:

```bash
./target/debug/emu -h
```

Or let it show you what there is to run:

```bash
./target/debug/emu              # on a terminal, with no arguments: the launcher
./target/debug/emu -L --fast-io # the launcher, with options to go after its choice (also --launch)
```

A machine and everything it is given can be written down in a config file and run by naming it:

```bash
./target/debug/emu configs/rex.cfg              # REX on the 703, booted off its platter
./target/debug/emu configs/rex.cfg --set panel=on --fast-io   # the same, with more laid over it
./target/debug/emu -s ray703 --options          # what a 703's config file can set
./target/debug/emu -s altair8800-disk --print-config > my.cfg  # any command line as a config file
```

A config file names the machine and then sets its options, one `name = value` to a line:

```
# REX, booted off its platter
machine ray703
boot = load
disc0 = rex/build/rex.img
fast-io = on
```

After the settings a config file can have commands, which run once the machine is built. They are
the debug port's commands, with `wait` to block on what the machine prints:

```
machine rc2014
board = cpm

run
wait out Press [SPACE] to activate console
key \x20
wait out Boot CP/M?
key Y
```

A machine with commands starts halted, so `run` is one of them. A command that fails ends the
emulator with a failing exit status, which makes a config file a test. `--do COMMAND` adds a command
from the command line.

The ones in `configs/` are there to be run and to be copied, and the launcher lists them.

On a terminal, Ctrl-] opens the emulator's own console over the running machine: `status`, `regs`,
`mem 0 10`, `dis 0 8`, `break 40`, `halt`, `step`, `run`, and `help` for the rest. Return on an
empty line goes back to the machine. The web pages have the same console under the terminal.

The launcher has three columns: the machines; for the one under the cursor, every ROM, tape, core
image and disk image found for it under `roms/`, `disks/` and `rex/build/`; and its options, which
are the windows, the DECmate II's other drives and hard disk, the Kaypro's drive B, the spare
serial ports (the 703's three multiplexer teletypes, each off, a window, a pty or a TCP port) and
the speed switches. Left, right and Tab go between the columns, up and down move in one, space
changes an option (for a drive, it opens the list of what fits), Enter runs, q quits. What it runs
is an ordinary command line, shown at the bottom and printed as it starts, so the same thing can
be run again without it. Anything else on the line is passed on (`emu -L --debug /tmp/emu.sock`).
Run with no arguments and no terminal (a script, a pipe), `emu` is the 6809 as it always was. A
machine with nothing to run says what is missing and how to get it — usually `tools/fetch-roms.py`
or a `make` target.

Run a system:

```bash
./target/debug/emu -s 6809                  # the default system, which bare emu runs off a terminal
./target/debug/emu -s altair680
./target/debug/emu -s altair680-basic-panel    # 680 BASIC, with the front panel in a window
./target/debug/emu -s altair8800               # loads 8K BASIC off paper tape, then MEMORY SIZE?
./target/debug/emu -s altair8800-panel         # ...with the front panel: press RUN
./target/debug/emu -s altair8800-panel-vt100   # ...and the console on a VT100
./target/debug/emu -s altair8800-disk          # CP/M 2.2 off its floppy; --disk again for drive B
./target/debug/emu -s kaypro                # opens a window; also loads disks/mbasic-games.img
./target/debug/emu -s kaypro --disk my.img  # a floppy of your own, which keeps what CP/M saves
./target/debug/emu -s kaypro --printer out.txt   # a printer: LPRINT and ^P append to out.txt
./target/debug/emu -s rc2014-cpm --serial tcp:2323   # SIO channel B on localhost:2323 (nc localhost 2323)
./target/debug/emu -s pdp8-panel            # OS/8, under the PDP-8/I's front panel: press CONT
./target/debug/emu -s decmate2              # OS/278, in a window
./target/debug/emu -s decmate2 --disk disks/decmate2-wps.td0   # DEC's word processor
./target/debug/emu -s 6809 -r roms/6809/BASIC.HEX
./target/debug/emu -s 6809 -l 1000000       # stop after a million instructions
./target/debug/emu -s 6809 -t trace.txt     # log one line of CPU state per instruction
./target/debug/emu -s 6809 --no-throttle    # flat out instead of at the real 1.8432 MHz
./target/debug/emu -s 6809 --throttle 10000 # slow motion, 10 kHz
./target/debug/emu -s ray703 -r roms/703/basic.bin --debug /tmp/emu.sock   # a debug port; tools/emudbg.py talks to it
./target/debug/emu -s kaypro --restore game.snap   # start from a save state the port's `snapshot` took
```

Every machine runs at the clock rate its real counterpart ran at — the rate `-h` lists, announced at
startup — so a guest runs at period speed. `--no-throttle` runs the CPU as fast as the
host can, which is what a scripted run wants; `--throttle N` names a rate in Hz. The pacing is a knob
on the CPU alone: a device keeps its own timing whatever the CPU is doing, so a 703 held to 10 kHz
still has a teletype printing ten characters a second.

The Kaypro, the RC2014 and the Altair 8800 each have a serial port with nothing on it — the
Kaypro's RS-232 connector, the RC2014's second SIO channel, the Altair's second 2SIO port — and `--serial pty` or `--serial tcp:PORT` plugs the
host into it: a new pseudo-terminal for `screen` or a Kermit, or a localhost socket for `nc`. The 703
has three more teletypes beside its console, on its Teletype Multiplexer, and takes `--serial` once for each -- or `--serial window`,
which gives that teletype a paper window of its own. The
RC2014's monitor takes its console from whichever channel sees a space first, so it can be driven
entirely over the socket.

The Kaypro has a Centronics printer port as well, and `--printer FILE` plugs a printer into it that
prints into FILE, appending. Without one nothing is plugged in, and a program that prints waits for
a printer, as it would on the machine.

The debug port is a monitor on the running machine: registers, memory, breakpoints and write
watchpoints, a disassembler for each CPU in its assembler's syntax, the last thousand instructions'
addresses, and save states (`snapshot PATH`, `restore PATH`, or `--restore PATH` at startup). A
restore never writes into a disk image you own: a floppy or a 703 platter comes back in memory,
copy-on-write, and `savedisk` writes one out to a new file; the RC2014's card is checked against
the snapshot and a changed card refuses the restore. `screenshot PATH` saves a window's picture as a
PNG. `tools/emudbg.py` is the client, and reads
symbols from the assemblers' listings and maps.

The terminal systems run in raw mode and pass every key through to the guest, Ctrl-C and Ctrl-D
included. **Ctrl-] and then Ctrl-D exits**; so does closing a window. In any window, Cmd with `+`,
`-` or `0` on macOS (left Alt elsewhere) zooms in, out or back to full size, and each kind of window
opens next time at the size you left it (`~/.config/emu/settings` is where that is kept).

## The Raytheon 703

A 16-bit machine from 1967, written from the manufacturer's own documentation rather than ported
from an earlier emulator. It runs sixteen prioritized interrupt
levels for real, and its teletype takes a tenth of a second per character in each direction, as a
Model 33 did.

There was nothing in core at power-on: an operator keyed a bootstrap in from the front panel and
fed the machine a paper tape. The subsystems stand in for the operator, so `-s ray703` loads a
core image and starts it — or one of Raytheon's absolute paper tapes, which it loads where the
tape says and starts at the tape's start address.

```bash
make -C test ray703                                   # build the guests first

./target/debug/emu -s ray703                          # a demo: banner, then echoes what you type
./target/debug/emu -s ray703 -r roms/703/basic.bin    # Tiny BASIC, ~1,850 words, written for it
./target/debug/emu -s ray703 -r roms/703/fbasic.bin   # the same in floating point, on Raytheon's arithmetic
./target/debug/emu -s ray703 -r roms/703/xray.bin     # X-RAY EXEC, transcribed from a 1968 listing
./target/debug/emu -s ray703-tty-tape -r roms/703/tapes/PTIOS.bin   # the museum's PTIOS, at ASSIGN I-O
```

Ctrl-] and then Ctrl-D exits. X-RAY wants **Ctrl-J before a command and Return after it** — its
records open on a line feed and close on a carriage return, and it silently discards anything typed
without the leading Ctrl-J.

The front panel from the manual's figure 5-1 opens in a window, and it works: the lamps are
switch-indicators, so clicking one keys that bit into a register, and they glow at the duty cycle
of the bit behind them rather than flickering. Below the console sits the disc rack — ONLINE,
READ and WRITE lamps for the four disc units. **A panel machine starts halted, as the real one did
at power-on — press RUN.**

A `tty` token moves the teletype off the terminal into a window of its own: 72 columns of the
Model 33's actual typewheel (an OFL-licensed recreation from photographs, in `fonts/`) on
teletype paper, the mouse wheel rolling the platen back. Letters upcase as the real keyboard
did, shift-Return is the LINE FEED key, Backspace sends RUBOUT, and the host terminal stays
only for the emulator's own console behind Ctrl-].

A `tape` token opens a window of the high speed reader's and punch's paper tapes, each climbing
past its head as the machine reads or punches it: the reader's head near the top with the tape
still to come below it, the punch's near the bottom with what it has punched above. Click the
reader to thread a tape from a file chooser, and the punch to tear off what it has punched into
a new file.

```bash
./target/debug/emu -s ray703-panel                    # at its own 571 kHz, so the lamps move
./target/debug/emu -s ray703-panel-ptb -r roms/703/tape.tape --throttle 10   # a tape, in slow motion
./target/debug/emu -s ray703-tty                      # the teletype in its own window
./target/debug/emu -s ray703-tape-ptb -r roms/703/tape.tape   # the tape through the reader, in a window
./target/debug/emu -s ray703-panel-tty-load -r rex/build/rex.img --fast-io   # the whole installation: RUN, and REX boots
./target/debug/emu -s ray703 --fast-io                # skip the teletype's real 10 chars/sec
```

The panel and the teletypes also run in a web page, the same emulator built for WebAssembly
(`web/`): REX off its disc or Tiny BASIC, the panel above the paper, and under REX a tab for each
of the three teletypes on the multiplexer beside the console's. The Altair 8800 has a page of its
own, its panel above its VT100, BASIC off the paper tape. They are static files, served over
http:

```bash
rustup target add wasm32-unknown-unknown              # once
make -C rex && make -C test ray703-basic              # the 703's software
tools/fetch-roms.py                                   # the 8800's BASIC tape
make -C web serve                                     # then open http://127.0.0.1:8703/
```

The disc is a Raytheon 74601 fixed-head unit, and its controller's LOAD button boots from it.
REX, a multitasking executive with a shell on every teletype, is booted that way (`rex/README.md`):

```bash
make -C test ray703-boot-disc
./target/debug/emu -s ray703-load -r disks/ray703-boot.img      # a one-sector boot program
make -C rex bootdisc
./target/debug/emu -s ray703-load -r rex/build/rex.img --fast-io   # REX
```

### Where the documentation came from

All of it is on **bitsavers**, at <https://bitsavers.org/pdf/raytheon/70x/> — `Raytheon703refMan.pdf`
is the reference manual the CPU is written from, `Raytheon706usersMan_Feb70.pdf` documents the disc
in §5-9, and the program listings there are the 1968 software. Two of them,
`390779_XRAY_ExecBasic_Feb1968.pdf` and `390682C_RelocatingLoaderBasic_Nov1968.pdf`, are transcribed
by hand in `test/703/listings/` and assembled back into running code; the scans have no text layer,
so every card was read off the page. `test/703/README.md` is the index and the to-do list, and the
comments in `src/cpu/ray703.rs` cite the manual's own section numbers.

The rest of the period software is the University of Stuttgart's computer museum's: the paper tapes
it read off its 704 (<http://computermuseum.informatik.uni-stuttgart.de/ftp/ray704/papertapes/>) —
Raytheon's diagnostics, which the core passes, and the Paper Tape I/O System, Conversational FORTRAN,
the math library and the SYM I assembler, which run here. `tools/fetch-roms.py` fetches them.

### Other emulators of this machine

Darwin Geiselbrecht, who wrote a lot of assembly for 703s when they were current hardware, has
written two: [rustheon](https://github.com/IslandSparky/rustheon) in Rust and
[Raytheon](https://github.com/IslandSparky/Raytheon) in Python. Both were an inspiration for this
one and the reference it was checked against — on a machine this obscure, someone who actually used
it is worth as much as a manual.

They were a cross-check rather than a base, and where they and the manual disagree the manual wins,
with the disagreement written down at the line it affects. `rustheon` decodes the register generics
one slot high, for instance — `CLR` at `0x011` rather than `0x010` — and the 1968 paper-tape
bootstrap, which packs eight distinct instructions into eleven words, sides with the manual.

It goes the other way once. The saved machine status word is the only thing in the core not taken
from the manual, which names the word's contents but never diagrams it, so the bit layout follows
`rustheon`'s. That turned out to be the layout of the front panel's own MS lamps in figure 5-1 —
which is a good sign it was right.

## Testing

```bash
cargo test                          # the whole suite: no ROMs, no external binaries
make -C test basic6809-test         # end-to-end: boots BASIC and runs a language test program
```

`cargo test` needs nothing outside the repo, except for the tests it skips, each of which wants
something fetched and is run by name with `cargo test --release -- --ignored NAME`:

- `sst`: the Z80 and 8080 cores against the whole of their SingleStepTests suites, which `cargo test`
  runs a sample of (`tools/fetch-sst.py`)
- `m6809_cputest`: the 6809 core against a program with a real part's results in it
  (`tools/fetch-6809-cputest.py`, which needs ASxxxx)
- `i8080_exercisers`: the 8080 core against the CP/M instruction exercisers
  (`tools/fetch-i8080-tests.py`)
- `pdp8_maindec` and `pdp8_sbc6120`: the PDP-8 core against DEC's MAINDEC tapes, and its 6120
  against the rom monitor of a board built on one (`tools/fetch-pdp8-maindec.py`)
- `pdp8_decmate`: the DECmate II's boot rom, OS/278, DEC's System Test and WPS
  (`tools/fetch-roms.py`)
- `t6800`, `tz80` and `t8080`: the disassemblers against ASxxxx's own assembler tests
  (`tools/fetch-asxxxx.py`)

The end-to-end scripts (`make -C test NAME`) need python3, and most of them an image from
`tools/fetch-roms.py` as well. Those for the Raytheon 703's own guests need no image, though three
of them (Tiny BASIC, the disc, the LOAD button) want `script(1)`. `docs/testing.md` covers them
all.

## Project Structure

- `src/cpu/`: CPU cores (6800, 6809, Z80, 8080, Raytheon 703, PDP-8), each implementing the `Cpu`
  trait against a `Bus`.
- `src/system/`: one file per machine (the bus, address decode, devices, ROM loading) and the
  registry that describes them.
- `src/dev/`: devices — memory banks, serial ports and other peripheral chips, floppy and disk
  controllers, and the 703's, the PDP-8's and the DECmate II's own.
- `src/console/`: the terminal and SDL2 frontends — the Kaypro screen, the 703's front panel and
  teletype-paper windows, the Altairs' and PDP-8's front panels and VT100, the DECmate II's screen
  and keyboard — and the channel/handles that connect them to the CPU thread.
- `src/launcher/`: `--launch`, the terminal menu of what there is to run.
- `src/debug/`: the debug port. `src/snapshot.rs`: save states.
- `src/emulator.rs`, `src/bus.rs`, `src/rom.rs`, `src/main.rs`.
- `web/`: the 703 and the Altair 8800 built for WebAssembly, and the pages that run them.
- `rex/`: REX, the 703's executive — its own project, with its own README.
- `tests/`: the integration tests. `test/`: the end-to-end regression scripts and the guest
  programs they drive, by machine — `test/6809/` and `test/703/` (the latter including a Tiny
  BASIC and transcriptions of two 1968 program listings). See `test/README.md`.
- `tools/`: development tools — the 703 assembler, disassembler, relocating loader and tape
  reader, the debug port's client, the listing transcription workflow, the ROM and test-data
  fetchers, and syntax highlighting for 703 assembly in vim and VS Code (`tools/editor/`).
- `roms/`, `disks/`: where the images the machines boot and mount go. Untracked; see the README
  in each.
- `docs/`: the reference — a file for each machine, and for running, testing, the debug port and the
  architecture.
- `AGENTS.md`: the rules for changing the code, and the index to `docs/`.
