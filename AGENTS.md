# AGENTS.md

Guidance for AI coding agents working in this repository. `CLAUDE.md` imports this file, so Claude Code and other tools read the same instructions.

This file is what every change needs. The reference for each machine and subsystem is in `docs/`; **read the file for the area before changing it**:

| Working on | Read |
| --- | --- |
| the launcher, config files and startup commands, `--throttle`, `--fast-io`, `--serial` | `docs/running.md` |
| the debug port, `tools/emudbg.py`, save states, the Ctrl-] console | `docs/debug-port.md` |
| a test, a harness, a file to fetch, or what to check by hand | `docs/testing.md` |
| the module layout, the run loop, the registry and machine options | `docs/architecture.md` |
| the 6800, 6809, Z80 or 8080 core, interrupts | `docs/cores.md` |
| the Raytheon 703: core, devices, windows, `tools/asm703.py` | `docs/ray703.md`; `test/703/WRITING.md` before writing 703 assembly |
| REX, the 703's executive | `rex/README.md`, `rex/AGENTS.md` |
| the PDP-8/E, and the 8/I and 6120 it can have instead | `docs/pdp8.md` |
| the DECmate II | `docs/decmate2.md`, and `docs/pdp8.md` for its 6120 |
| the Altair 680b and 8800, their panels and floppies, the VT100 window | `docs/altair.md` |
| the Kaypro II | `docs/kaypro.md` |
| the RC2014 | `docs/rc2014.md` |
| the 6809 one-board computer | `docs/6809obc.md` |
| the wasm build and the web pages | `docs/web.md` |

Module docs (`//!`) and comments at the use site are the closest reference of all; the docs name the ones that matter.

## Purpose

Terminal-driven emulator for several vintage computer systems, in Rust: Motorola 6809 (System09, and the 6809 one-board computer), MITS Altair 680 (6800), MITS Altair 8800 (8080), Kaypro II (Z80, CP/M, SDL2 video window), RC2014 (Z80), the Raytheon 703 (1967, 16-bit), the DEC PDP-8/E (12-bit), and the DECmate II (1982, a 6120).

The 6800, 6809 and Z80 side is a port of a C++ tree, last present in commit `c5a2a0f`. Comments name the C++ files they came from (`//! Port of cpu/cpuz80.cpp`), which resolve there: `git show c5a2a0f:cpu/cpuz80.cpp`.

The rest are not ports, and each has a source that wins an argument:

- **Raytheon 703**: the *703 Computer Reference and Interface Manual*, whose section numbers the comments in `src/cpu/ray703.rs` cite. Darwin Geiselbrecht's emulators were a cross-check, not a base.
- **PDP-8/E**: DEC's description of the instruction set, held to DEC's MAINDEC tests. simh was a cross-check.
- **DECmate II**: DEC's 1983 specification, except where the machine's own rom or DEC's software for it shows otherwise; those win. `docs/decmate2.md` says where.
- **8080 and Altair 8800**: Intel's *8080 Microcomputer Systems User's Manual*, held to the CP/M instruction exercisers, and MITS's documentation for the machine.

## Build

Needs a Rust toolchain (edition 2021), the SDL2 development package (a hard dependency of the native build, even for the terminal-only systems) and `pkg-config`, which is how SDL2 is found; set `PKG_CONFIG_PATH` if it lives somewhere unusual.

```bash
cargo build              # target/debug/emu
cargo build --release    # target/release/emu -- the interpreter cores are much faster here
```

Dependencies are deliberately few: `ihex` (Intel HEX), `libc` (termios/poll), `sdl2`. Don't add more without a reason.

The library also builds for `wasm32-unknown-unknown`, with `libc`, `sdl2` and every module that needs a host left out by `#[cfg]`. CI holds it to that, so host code goes behind the same gates.

## Run

Run from the repo root: default ROM and disk paths are relative. ROM images are not tracked, except the one-board 6809's monitor; `tools/fetch-roms.py` puts the third-party ones in place and `make -C test ray703` builds the 703 guests.

```bash
./target/debug/emu -h                               # each system with its cpu, clock, default ROM and variants; the options
./target/debug/emu                                  # on a terminal, the launcher menu (also --launch, -L); otherwise the 6809
./target/debug/emu -s kaypro                        # a system by name; opens an SDL window
./target/debug/emu -s ray703-panel-tty              # variant tokens after the name, in any order
./target/debug/emu -s 6809 -r roms/6809/BASIC.HEX   # override the ROM
./target/debug/emu configs/rex.cfg                  # a config file: a machine and its settings
./target/debug/emu -s ray703 --options              # what a config file, or --set, can name
./target/debug/emu -s 6809 --no-throttle -l 100000 -t /tmp/t.txt   # flat out, stop after N instructions, trace each
./target/debug/emu -s ray703 --debug /tmp/emu.sock  # a debug port; tools/emudbg.py /tmp/emu.sock
```

- Every machine runs at its real clock rate by default. A scripted run wants `--no-throttle`; `--fast-io` is the separate switch that takes devices off their real timing.
- `-l` counts instructions. `-t` never logs the opcode, since fetching it to print would be a read an untraced run doesn't make.
- The terminal is in raw mode: Ctrl-C and Ctrl-D go to the guest, Ctrl-] opens the emulator's own console, and **Ctrl-D there exits**. Closing a window exits too.
- **Hold stdin open when spawning `emu`**: end of input ends the run, unless a config file's startup commands drive it.
- **To see what a guest is doing, use the debug port** (`tools/emudbg.py -c CMD` for one-shot use) or a config file with `wait` commands, not a grep over terminal output.
- A panel machine starts halted, as the real one did at power-on: press RUN (CONT on the PDP-8).

## Test

```bash
cargo test                       # everything; no ROMs, no external binaries; the ignored tests need fetched data
cargo clippy --all-targets       # kept clean; CI denies warnings
cargo clippy --lib --target wasm32-unknown-unknown    # when touching what the library shares with the web
```

Beyond that, run what covers the change. Build `emu` first: the harnesses run `target/debug/emu` unless `EMU_BIN` names another, and neither `cargo clippy` nor `cargo test --lib` rebuilds it. "Fetched" ones need images or data from a `tools/fetch-*.py`, and CI runs them; it does not run the "local" ones.

| Change | Run |
| --- | --- |
| Z80 core | `cargo test --release -- --ignored sst::z80` (fetched); `make -C test rc2014-ctc-test`; `rc2014-zex-test` or `kaypro-zex-test` (local, cpmtools) |
| 8080 core | `cargo test --release -- --ignored i8080_exercisers sst::i8080` (fetched); `make -C test altair8800-irq-test` |
| 6800 or 6809 core | `cargo test`, whose `m68xx_ops` runs every opcode; `cargo test -- --ignored m6809_cputest` (local); `make -C test altair680-irq-test`; `basic6809-test` (local) |
| PDP-8/E, DECmate II | `cargo test --release -- --ignored pdp8` (fetched); `make -C test pdp8-os8-test` (fetched) |
| 703 core or devices | `make -C test ray703-test ray703-basic-test ray703-fbasic-test ray703-disc-test ray703-boot-test ray703-xray-test ray703-initload-test`; `make -C rex test`; `ray703-diag-test`, `ray703-punch-test`, `ray703-math-test`, `ray703-fortran-test`, `ray703-sym-test`, `ray703-edit-test` (fetched) |
| a disassembler | `cargo test -- --ignored t6800 tz80 t8080` (fetched); `make -C test ray703-dis-test` |
| `tools/asm703.py` | `make -C test ray703-asm-test ray703-verify`; `make -C rex reloc-check asm-test`, since `rex/util/asm.asm` is the same language; if a mnemonic changed, `make -C tools/editor` |
| a device's state, or `src/snapshot.rs` | `make -C test snapshot-test` |
| the launcher | `make -C test launcher-test` |
| `web/`, or a view the pages draw | `make -C web check` |
| a machine's boot or console | its BASIC or CP/M harness: `make -C test altair680-basic-test`, `altair8800-basic-test`, `altair8800-cpm-test`, `rc2014-basic-test`, `rc2014-cpm-test` (fetched) |

Windows have no automated end-to-end test but the `screenshot` command's, which is also how to look at one (`--do 'screenshot vt100 /tmp/a.png'`, with `SDL_VIDEODRIVER=dummy` where there is no display); `docs/testing.md` ends with what to check by hand for each.

Writing tests:

- Each core has an in-module `mod tests` over `cpu::testbus::TestBus`. Derive expected values from the implementation, not from a datasheet, and keep a named test per deliberate quirk: those are what a future cleanup would silently break.
- **A new harness needs a negative control** that makes it fail, run before it is trusted. Every wait has a timeout, and a timeout is a failure.
- Tests under `cargo test` must not need ROMs, disks or anything outside the repo; one that does is `#[ignore]`d with the reason.

## Architecture

`main.rs` parses arguments, `registry::find(name)` gives a factory, and the factory builds a `Machine { cpu, bus, display }`. The `Emulator` moves onto a CPU thread and runs there; the main thread runs the frontend, terminal or SDL. Only lightweight handles cross: a keystroke channel, a shutdown flag, and the displays' shared state.

- `src/cpu/`: the cores and their disassemblers. `Cpu::step` runs exactly one instruction, and a core touches nothing but the `Bus` it is passed.
- `src/bus.rs`: the `Bus` trait. Each machine in `src/system/` implements it, does all its own address decoding, and owns its memory and devices.
- `src/dev/`: devices. `src/console/`: frontends, windows, panels, terminals. `src/debug/`: the debug port and the command interpreter. `src/launcher/`: the menu.
- `src/emulator.rs`: the run loop. `src/snapshot.rs`: save states. `src/rom.rs`: loaders.
- `src/system/registry.rs`: the `SYSTEMS` table, which drives `-h`, the factories, the config files and the launcher.

Rules that hold it together:

- **Everything that acts on a running machine goes through the run loop's control channel**, on the CPU thread between instructions: panel switches, drive doors, debug requests. A window or a socket never touches the cpu or the bus.
- **Looking never changes the machine.** Debug reads go through `Bus::peek8`, which is `None` on a device register, and so do the disassemblers.
- **Never hardcode system or ROM information in `main.rs`**: extend the registry. A new machine is one entry there plus a `system/*.rs`; a new token is a flag or a pick in the machine's `options`.
- **A device's period is counted in cycles**, scaled by `Bus::set_device_pacing_hz`. `--throttle` is a knob on the cpu alone, and a core must report its cycles through `Cpu::last_step_cycles`.
- **Every `save` destructures its struct without `..`**, a field not saved bound to `_` with the reason, so a new field cannot be forgotten. A restore never writes into a file the user owns.
- **The stock disk images are not scratch space.** Several machines write through to the file they mount, so a harness works on a copy.

Easy to break, in ways no boot will show:

- **`SUB`/`SBC` on the 6800 and 6809 must reach the V helpers with the operand un-negated**, because `set_v1`/`set_v2` read its own high bit. `Op::Cmp` is the shape to copy.
- **The 703 numbers bits from the most significant**: bit 0 is the top bit, in every field description and every comment quoting the manual.
- **The 703's `EXR` is a byte page number, reloaded from the program counter after every memory reference and on interrupt entry**, so a page selection holds for exactly one reference. `docs/ray703.md` has the rest of what trips people up there.
- **A branch to self is how the 703 waits for I/O**; it is an infinite loop only with no interrupt that could end it. The 6800 and 6809 follow the same rule.
- **The PDP-8 and the DECmate are octal everywhere**, the debug port, the console and config files included.

## Style

- Idiomatic Rust; `cargo clippy --all-targets` clean. The tree is not `rustfmt`-formatted wholesale — match the surrounding code rather than reformatting files.
- Files start with the modeline `// vim: ts=4:sw=4:expandtab:`, the three-line MIT notice pointing at `LICENSE` (copy it from any existing file), and a `//!` module doc explaining what the file is (and, where relevant, which C++ file it ports).
- Every non-obvious behaviour gets a comment saying *why*, especially anything preserved from the C++ rather than chosen.
- Prefer minimal, localized diffs; avoid broad reformatting.

## Docs

- A change that alters behaviour updates the file in `docs/` that describes it, in the same commit. Docs describe the code as it is; the story of a change goes in the commit message.
- **Keep this file short.** It gets a line only for something most changes need to know; a machine's or a feature's detail goes in `docs/`, under a heading, in paragraphs. Some tools stop reading at 32 KiB, counted across every `AGENTS.md` they load.
- `README.md` is the introduction for a person, not a reference.

## Commits

Subject line convention is a lowercase `scope: description`, e.g. `z80: clean up the flag handling`, `kaypro: massive pile of changes`, `rust: add the z80 core and RC2014`, `docs: ...`. (Older history used `[scope] Description`; prefer the colon style.)
