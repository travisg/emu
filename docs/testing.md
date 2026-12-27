# Tests

What each test and harness covers, what it needs, its negative controls, and what it has to know about its guest. The short version is in `AGENTS.md`.

## What CI runs

CI runs `cargo test` and `cargo clippy --all-targets`, clippy for wasm32 (the library and `web/`), the 703 end-to-end harnesses below, the assembler's,
the disassembler's and the listing verification, the editor syntax check, the launcher's, the RC2014 CTC
and both Altair IRQ tests, REX's session, the web module's node check and the snapshot harness's own-guest cases
(`.github/workflows/rust.yml` is the list), none of which needs a third-party ROM image — their guests are built
from source in this tree, or written into RAM by the harness. The 6809 BASIC
test stays local because it boots Microsoft BASIC, as do both Altairs',
and the RC2014 BASIC and CP/M ones because they boot the factory rom.

## Unit and integration tests

Each CPU core has an in-module `mod tests` driving hand-assembled programs over `cpu::testbus::TestBus` (flat 64K plus an IO space, a `watch` counter for operand re-reads, and `run_steps`). These need no ROMs and nothing outside the repo, so they are the bulk of what `cargo test` covers. Several of them pin the deliberate quirks listed in [cores.md](cores.md) and [ray703.md](ray703.md). Derive expected values from the implementation, not from a datasheet, and keep a named test per quirk: those are what a future cleanup would silently break.

`tests/machine_boot.rs` builds a 6809 through the registry from a synthetic Intel HEX image and runs it. The core-level claims are all covered in `src/cpu/`; what this one adds is the path a real run takes — `registry::find` to a factory, a `.hex` off disk, the boxed `Cpu`/`Bus` trait objects a `Machine` hands back. `tests/startup_commands.rs` runs the built emulator on config files with commands in them — an Altair 8800 around a program written there, a breakpoint, `run`, waits for its banner and its echo and its stop — and takes the verdict from the exit status; its control waits for text that never comes and must fail naming the line. It holds the emulator's stdin open, as any harness that spawns it must. `tests/debug_port.rs` is the other integration test: a registry-built 703 with the run loop on a thread and the socket server beside it, and a client on a real Unix socket exchanging the protocol's lines — registers, memory, a breakpoint, a step, `kill` and the exit event, with every wait a read under a timeout and no sleeps.

The in-module tests are the regression cover for the ported cores. The gate for the port itself, `tests/trace_diff_{6800,6809,z80,kaypro}.rs`, ran the Rust and the C++ over the same ROM and required byte-identical `--trace` output; if a change wants that kind of leverage, the harness is in the history — `git log --diff-filter=D -- tests/trace_diff_z80.rs` finds the removal, and `git show <that>^:tests/trace_diff_z80.rs` the file — along with two rules for one like it: a harness that spawns `emu` as a child must hold the child's stdin open for the child's whole life (`child.stdin.take()` before `wait()`), and lengths get asserted before contents, because `zip()` stops at the shorter side and a truncated capture otherwise passes without comparing anything.

The 703's `--trace` format was never bound to anything external, and its regression cover is the in-module tests plus the demo test above. The last of the core's unit tests runs the actual PTB bootstrap over a synthetic tape, which is the closest thing to a period artifact available: it self-modifies, so it pins byte addressing, the interrupt frame and the idle loop at once.

## 6809 BASIC

End-to-end regression: boots 6809 BASIC, types `test/6809/lang_test.bas` at it over the debug port, RUNs it, and requires the program's own verdict — `BASIC LANGUAGE TEST PASS` and then BASIC's `OK`, looked for only after the RUN's echo, since typing the program's last line echoes the PASS text too:

```bash
cargo build                         # build first
make -C test basic6809-test         # or EMU_BIN=./target/release/emu ./test/run_basic6809_lang_test.py
```

Requires `roms/6809/BASIC.HEX` to be in place (`tools/fetch-roms.py`) and python3. Each line is paced on its echo, so a lost key fails the echo rather than the program, and a direct command on BASIC's `OK` as well, because a key typed while BASIC carries one out is read by its break check and lost, as on the machine. Its negative controls are `PROGRAM_FILE=` a copy of the program with one answer made wrong (it stops on that line's `FAIL`) and one with a syntax error (`?TM ERROR`); both must FAIL.

## 703 demo

The 703 has the same shape of test: boot the demo image, type a line at it, and check that the guest echoed it upper-cased and then halted. It covers the core, the interrupt system, the DIO channel, the teletype and the debug port at once, because the demo's echo runs entirely out of a level 0 service routine.

```bash
make -C test ray703-test            # builds the image, then runs the test
./test/run_ray703_demo_test.py      # if the image is already built
```

Needs python3 only: this harness drives the emulator over its debug port (`tools/emudbg.py`) — started with `--halt` so no output is missed, the line typed as `key` commands, the echo read from the port's copy of the serial output, and the halt taken from the port's `! stopped reason=hlt` event rather than grepped out of a log — so there is no pty, no fifo and no `script(1)` in it. No period ROM image is involved — the demo is built from source in this tree — and `roms/703` is where `make -C test ray703` writes it and where the registry's default rom for the 703 is. Every wait raises on its timeout and one handler turns that into a FAIL with the port transcript in the log, which is what keeps it from passing vacuously; the negative controls are `ROM_FILE=roms/703/basic.bin` (the banner never comes) and a demo assembled with the `.` constant changed (the echo passes, the stop never comes), and both must FAIL after any change to it.

## 703 disassembler

`make -C test ray703-xray-test` (`test/run_ray703_xray_test.py`) is the 1968 operating session, on the two transcribed listings and nothing else: X-RAY's `AL` reads the relocating loader's tape off the teletype's reader, `IL` and `CL` load two modules `asm703.py` wrote, each referring to the other, `ET` prints the map before and after the second is there, and `T ` first refuses the program (`MS`) and then runs it. It holds the loader in core to its listing, the placed program to `tools/reload703.py`, and the printout to the loader's front matter. The program computes in its own page while X-RAY prints for it, which is the end-to-end check on what interrupt entry does with `EXR`. A second session beside it drives X-RAY's other directives against its front matter (`H`, `BB`, `D`, `DA`, `ID`, `T`, the typing corrections) and has `P` punch core on the teletype's own punch and `AL` read it back. A third is the I/O monitor as a program calls it: an end action that prints two lines while the program adds, `STAT`'s error return, the dummy unit, `WEOF` and leader, two tables for one device (which needs the teletype's selected bit to hold between characters), and the sample program from Raytheon's I/O Monitor document. It runs in CI; `XRAY_CONTROL=checksum`, `=bell`, `=unlinked`, `=answer`, `=off`, `=punched`, `=index`, `=error` and `=record` are its negative controls.

`make -C test ray703-initload-test` (`test/run_ray703_initload_test.py`) boots Raytheon's Initial Loader (DN 393260), assembled off its listing, through the twelve-word bootstrap its document has the operator key in, once off the teletype's reader and once off the high speed one. It loads and starts a program from the tape behind it, and then goes past each of the three errors it halts for. It finds out which reader it came from by the high speed one's status bit 0, so it is the check on that bit's sense. It runs in CI; `INITLOAD_CONTROL=frame` and `=sum` are its negative controls.

The 703's disassembler has a harness on the same port, against two references it shares no code with: `make -C test ray703-dis-test` (`test/run_ray703_dis_test.py`) boots each 1968 listing as a core image made from its printed object column and requires every instruction card's word to disassemble to the card's own mnemonic — 1,162 cards between the loader and X-RAY, Raytheon's names rather than ours — and then disassembles all 65,536 words and requires `tools/asm703.py` to assemble each text back to its word, less the fields the core ignores. It also holds the client's symbols to a listing `asm703.py` writes for the demo and to a map in aslink's format. It runs in CI; `DIS_CONTROL=rename` and `=rename-words` are its negative controls.

## 703: Raytheon's diagnostics

**The 703's core has Raytheon's own diagnostics as its reference**: the 1970 paper tapes the University of Stuttgart's computer museum read off its 704, which `tools/fetch-roms.py` puts in `roms/703/diag` and `make -C test ray703-diag-test` (`test/run_ray703_diag_test.py`) runs — eight instruction diagnostics (the primary and second instruction composites, the adder composite and its two detail tapes, the logical, shift and secondary instruction details), BRAINWASH IV for memory, and the teletype test. A tape is a core image behind a twelve-frame header, which `tools/tape703.py` reads.

No operating instructions for them are at hand, so what the switches mean is read out of the code, and the harness's module doc says what was read: it sets the SENSE switches through the port's `SS` register to halt on an error and to print each group's name, and a tape passes when it has printed its whole list twice over without a halt and without the word ERROR. It is local, since it needs the tapes.

Three things it has to know: the tests go on while a name prints, so a halt comes before the paper shows how far it got; the second instruction composite prints one name in 65,536 and is counted at breakpoints instead; and that tape is run with one word changed, a jump its 16K block makes back to its own start where the 4K and 8K blocks go on, which no machine with all 32K of core gets out of (the harness's entry for it has the addresses).

The multiply/divide option is on no tape. The punch and reader test, 390444B, is a program for X-RAY's I/O entries, so it has a harness of its own: `make -C test ray703-punch-test` (`test/run_ray703_punch_test.py`, local as these are) runs it under X-RAY on the teletype's punch and reader, and again on the high speed ones under an X-RAY it assembles from the listing with those switched in. `PUNCH_CONTROL=frame` is its negative control. `DIAG_CONTROL=constant`, `=unpatched` and `=memory` are its negative controls.

## 703: Raytheon's FORTRAN, math library and SYM I

**Four more harnesses run Raytheon's software off the museum's tapes**, which `tools/fetch-roms.py` puts in `roms/703/tapes`; all are local. `make -C test ray703-fortran-test` (`test/run_ray703_fortran_test.py`) is the paper tape devices' test under period code: it starts the Paper Tape I/O System (DN 393954, the museum site's stand-in for X-RAY: 128 words in words 0-7F, the I/O entry at 44, an absolute loader at 78) and from there the machine does the work — PTIOS's loader reads the Conversational FORTRAN compiler and then its run-time library off the high speed reader, the compiler reads its source off it, one program punches a table and a second reads that tape back — with each tape threaded by the port's `tape` and the punched one torn off by `savetape`. PTIOS enables no interrupt level and asks each device's status word instead, so the session is paced on breakpoints at PTIOS's own entries rather than on the clock, and its module doc is the reference for driving PTIOS and the compiler. `FORTRAN_CONTROL=source`, `=answer` and `=tape` are its negative controls.

`make -C test ray703-math-test` (`test/run_ray703_math_test.py`) takes the math library tape (DN 392325, relocatable text), has `tools/reload703.py --library` place its twenty-seven modules and fill the references between them, and calls eleven routines over a spread of arguments, each result the host's to a part in ten million. Two routines are run other than as the tape has them, because the tape's modules are not all one revision, and the module doc says which and how; `MATH_CONTROL=unpatched` and `=swapped` are its negative controls. Neither tape uses the multiply/divide option.

`make -C test ray703-sym-test` (`test/run_ray703_sym_test.py`) runs SYM I/PREP (DN 390470), Raytheon's one-pass assembler for a 4K machine, over the museum's SYM source of PTIOS: SYM I reads it off the high speed reader and punches an absolute tape, which must be the museum's binary PTIOS tape frame for frame, and its listing must show every word of it. SYM I has its own interrupt-driven driver, and no operating instructions are at hand, so its directives (a line feed and two letters: `CH` source from the reader, `CJ` object to the punch, `SA` assemble absolute, `S ` relocatable) and its operator pauses (a code rolling in the accumulator until SENSE 3 goes up and down) were read out of the code; the module doc says what was read. It is the test the reader's frame time has: with the reader free-running it drops every other card. Beside it, SYM I takes the sample program of the I/O Monitor document (DN 391476) at the keyboard and must print the document's listing, and it assembles three relocatable modules whose tapes X-RAY and the 1968 loader (from the listings, as in `ray703-xray-test`) load, link and run. `SYM_CONTROL=source`, `=tape`, `=nop`, `=manual`, `=short` and `=entry` are its negative controls.

`make -C test ray703-edit-test` (`test/run_ray703_edit_test.py`) runs the Symbolic Program Editor (DN 390941) on the example its document prints: the source of figure 1 on tape, the directives of figure 2 typed, and the punched tape held to figure 3. The museum's rev. B runs under X-RAY and the listing's rev. E, punched as a tape from its printed words, under the Paper Tape I/O System, each in two sessions: on the teletype's reader and punch, through the editor's two pauses for the operator and on to a refused directive and a second edit; and on the high speed devices. `EDIT_CONTROL=source` and `=typed` are its negative controls.

**The period programs are disassembled** in `test/703/disasm` (its README is the reference): `tools/dis703.py` writes a deck from a tape, runs that worked the program (`emu --trace`, reduced through a fifo to which words ran with which extension register and where control went; `test/703/disasm/runs.py` makes them) and a notes file of names and comments by address, which is where a comment goes — a deck is never edited by hand. Code is what ran, and what is reached from it marked `not run`. `make -C test ray703-disasm-test` (`test/run_ray703_disasm_test.py`, local) holds each deck to assembling with `asm703.py --werror` to its tape word for word and to being exactly what writing it again gives; `DISASM_CONTROL=operand` and `=notes` are its negative controls. PTIOS, SYM I and Conversational FORTRAN's compiler and library are there.

## 703: BASIC, disc and boot

The other 703 harnesses (`run_ray703_basic_test.sh`, disc and boot) still drive the terminal through `script(1)` on a pty with a fifo held open on stdin, and need `script(1)` and python3. REX's is on the debug port (`rex/run_rex_test.py`).

**Floating point BASIC is held to the host's arithmetic**: `make -C test ray703-fbasic-test` (`test/run_ray703_fbasic_test.py`, in CI, needs python3 only). It assembles `test/703/mlib.asm` at X'107' and holds it word for word to the same words of `disasm/fortlib.asm`, Raytheon's library; it calls the three routines that multiply and divide, as shifts and with the option, with the same numbers, and what they leave must be the same; then it types at the interpreter over the debug port — numbers read and printed and every error, against the exact text; the operations, powers and functions over fixed and random arguments, against the host's numbers and against how BASIC writes a number; and programs. It types a line when the driver's own cell `T.LNRDY` says the buffer is open, and runs the teletype flat out with `--fast-io`, so the driver at the machine's speed is `ray703-basic-test`'s to cover. `FBASIC_CONTROL=library`, `=carry`, `=tens` and `=half` are its negative controls.

The disc has its own end-to-end test on the same harness: `make -C test ray703-disc-test` boots `test/703/disc.asm` against a fresh blank image in a scratch directory, greps for its `DISC TEST PASS` and the clean halt, and then byte-checks the image file for the pattern the guest wrote — a 94-word span deliberately crossing a track boundary, driven over two live interrupt levels (teletype on 0, disc completion on 1). `make -C test ray703-boot-test` covers the LOAD button: it embeds the one-sector boot program in a fresh image, boots it with `ray703-load`, and greps for the guest's banner and halt.

## Z80 core

**The Z80 core has two references.** The first is Frank Cringle's instruction exerciser, run under CP/M on the Kaypro: `make -C test kaypro-zex-test` (`test/run_kaypro_zex_test.py`) boots the stock floppy's CP/M with `zexdoc.com` and `zexall.com` put on a scratch copy of it by cpmtools, drives the machine headless over the debug port, transcribes the console at the BDOS entry (the Kaypro's console is its screen, which the port's output tap never sees), and requires every group to print OK. zexdoc checks the documented flags, zexall the undocumented bits 3 and 5 as well, and both pass — every group of both, 67 each.

A group is one instruction over a few thousand register and memory combinations, CRC'd against real silicon, so a failure names the instruction and nothing finer; from there it is the flag tables (The Undocumented Z80 Documented, and memptr_eng.txt for the MEMPTR leak). It needs the Kaypro ROMs, the floppy and `disks/cpm/` (all from `tools/fetch-roms.py`) plus `cpmtools`, so it is local like the 6809 one, and it wants the release binary: zexall is billions of instructions, minutes flat out and most of an hour in a debug build (`ZEX_PROGRAMS=zexdoc` for the short form).

Ian Bartholomew's 8080 exerciser fails on this core in every group, as it does on a real Z80: the 8080 hardwires flag bits 1, 3 and 5, and CRCs the flag byte.

The same exercisers run on the RC2014's CP/M too: `make -C test rc2014-zex-test` (`test/run_rc2014_zex_test.py`) puts them on drive A of a scratch copy of the card with cpmtools — `test/diskdefs` defines the card's geometry, and cpmtools reads a `diskdefs` in its working directory first — boots `rc2014-cpm` into CP/M and reads the reports straight off the port, since that console is the SIO. It is the simpler harness of the two, with no BDOS breakpoint, and it needs the card image and `disks/cpm/` plus `cpmtools`, so it is local like the Kaypro one.

**The second is SingleStepTests** (github.com/SingleStepTests/z80): 1604 files, one per opcode with its prefixes, of 1000 cases each — the whole register file before one instruction and after it, `WZ`, `Q` and the EI shadow included, a few bytes of RAM, the port traffic with its full sixteen-bit address, and the T-state count. Where an exerciser group CRCs one instruction over thousands of states, a case names the instruction, the state and the register that differs.

`tools/fetch-sst.py` fetches a pinned commit (~290 MB) and converts it into the gitignored `tests/data/sst-z80/`, and `src/cpu/z80_sst.rs` runs it: `cargo test --release -- --ignored sst`, a few seconds, `SST_FILTER="ed b2"` for one file. It reports every failing file with a count per register and its first failing case, and without a filter it requires all 1,604,000 cases, so a missing data directory fails rather than passing on nothing; every case passes.

Two fields are compared on terms of their own, both named in the test's module doc: `PC` after a `HALT`, which the suite has one past it and the core holds on it (see [cores.md](cores.md)), and the suite's `p`, an `LD A,I`/`LD A,R` mark for an interrupt no case takes, which is not modelled. The suite was generated from a translation of Ares' core and says it may not be perfect, so where it and the exercisers disagree, the exercisers — real silicon's CRCs — win; nowhere do they today.

## 8080 core

**The 8080 core has the CP/M exercisers as its reference**, run without a CP/M (`src/cpu/i8080_exer.rs`): each program loads at `0x0100` over a flat 64K with the BDOS entry trapped at 5 (functions 2 and 9) and PC reaching 0 taken as its exit. Microcosm's TST8080 and SuperSoft's CPUTEST check results and flags against values in the program; Ian Bartholomew's 8080PRE is the exerciser's own preliminary, and 8080EXM is Frank Cringle's exerciser ported to the 8080 with real silicon's CRCs built in, so each of its 25 groups says PASS or ERROR — the flag byte CRC'd whole, its fixed bits 1, 3 and 5 included.

`tools/fetch-i8080-tests.py` fetches the four from a pinned commit of superzazu/8080 into the gitignored `tests/data/i8080/`, and `cargo test --release -- --ignored i8080_exercisers` runs them (8080EXM is about half a minute in release; `I8080_FILTER=TST8080` for one); every one passes.

The negative control is the Z80's H rule on a subtract in place of the 8080's AC: CPUTEST reports an error and 8080EXM fails both `aluop` groups. The core's quirks against the Z80 each have a named test in `i8080.rs` — the fixed flag bits, P as parity after an add, AC on a subtract set when the low digit does *not* borrow (held over every operand pair), ANA's AC from bit 3 of the OR of its operands, DAA always adjusting as after an add, the undocumented opcodes as their documented twins.

## PDP-8/E core

**The PDP-8 core has DEC's own diagnostics as its reference**, sixteen MAINDEC paper tapes:

- the 8/E's two basic instruction tests (D0AB: AND, TAD, the operates, the MQ register; D0BB: indirection, the autoindex registers, DCA, ISZ, JMS, JMP, the interrupt and the processor's IOTs) and the adder test, which also runs in the extended fields (D0CC);
- the random AND, TAD, ISZ and DCA tests (D0DB to D0GC) and the JMP and JMS tests (D0HC, D0IB, D0JC);
- the memory extension and time-share test (D1HA);
- the KE8-E arithmetic element's: all but multiply and divide in both modes (D0LB), multiply and divide (D0MB), and the element in every field (DHKEA);
- the 8/I's own two instruction tests (8I-D01B, 8I-D02B).

`tools/fetch-pdp8-maindec.py` fetches them into the gitignored `tests/data/pdp8-maindec/` from the simh project, Bernhard Baehr's PDP-8/E pages and pdp8online.com, checked by hash (or `--from` a directory, more than once if need be). `cargo test --release -- --ignored pdp8_maindec` (`src/cpu/pdp8_maindec.rs`; `PDP8_FILTER=d0cc` for one) loads each as the binary loader would and runs it on the real machine, console at host speed, with the switch register as its writeup has it, all side by side.

A test that finds an error halts where it found it or prints it; one that passes runs for ever, ringing the bell or printing its name every so many passes. That output, often enough and with nothing else, is the verdict; or the word that rings the bell is made a `HLT` and the verdict is the address the machine halts at, with the patches and switch settings of simh's own script for these tapes. Every one passes, in about fifteen seconds, the adder test's time.

**On `cpu = 8i`** its own two run, and those of the 8/E's that keep to instructions it has: ISZ, DCA, JMP and JMS, and D0MB in mode A with its one `SWBA` made a `NOP`, which is all there is for the KE8/I. The model's other differences are held by unit tests in `cpu/pdp8.rs`.

**On `cpu = 6120`** the 8/E's instruction, adder, random and jump tests run, D0BB with a jump patched in over the part that holds `GTF` and `RTF` to the 8/E's interrupt enable bit. D1HA does not, wanting user mode and field reads that OR.

Its controls, each a change to the core that must fail it and does: TAD setting the link where it should complement it (D0AB and the random AND test halt on it), ISZ never skipping, an autoindex register not incrementing, and ION taking effect at once (D0BB alone, 1,280 steps in). For the arithmetic element: the greater-than flag not set by a right shift or set in mode A, 4000 0000 not normalized to zero, a wrong count after a shift, `SAM` comparing unsigned, `DAD` or `DCM` losing its carry, a shift one short in mode A (D0LB); a divide overflow leaving the MQ register alone (D0MB); an operand from the instruction field or an autoindex register not stepped (DHKEA).

Two things the tapes do not hold: the random ISZ test still passes with an ISZ that never skips, its verdict being a printed line and not a halt, and nothing looks at the step counter after a divide, 13 by the KE8/I's manual.

### The 6120's panel mode

**The 6120 has a panel program written for the real chip as its reference**: BTS6120, the rom monitor of Spare Time Gizmos' SBC6120, version 320, GPL and fetched with the tapes. `cargo test --release -- --ignored pdp8_sbc6120` (`src/cpu/pdp8_sbc6120.rs`) builds that board's memory map on a test bus, powers it on, and types at the monitor's prompt. Its self test copies the rom to panel memory while running from it, checksums that and tests every field of both memories; then the session writes and reads each memory, runs a program that uses both stacks, stops it at a breakpoint, steps it, has it make a panel request and `HLT` across a field change, and lets an interrupt through. It takes about a second.

Of 22 faults put in the chip's part one at a time, it fails on 17, among them `R3L` a place out, `PPC` saving the wrong address, a pop before the pointer moves, `PEX` leaving at once, the forced field never ending, `PGO` or `SPD` doing nothing, and interrupts taken in panel mode. The other five are the unit tests' to hold, in `hd6120.rs`, which fail on all 22: `GTF`'s fixed bit, the stacks in panel memory, panel data left set on entry, a `JMS`'s return address in the field it left, and `CAF` leaving panel mode.

### The DECmate II's boot rom

`cargo test --release -- --ignored pdp8_decmate` (`src/system/decmate2.rs`) runs the machine's own rom, which `tools/fetch-roms.py` fetches, from power on until the keyboard's bell rings, and wants the machine's name on the screen where a failed self test would put a number. That takes the rom switch, the panel interrupts, the clock, both serial ports looped back, the keyboard's reset and the RX50 controller's silo; `docs/decmate2.md` has what the numbers mean. A second boot has the OS/278 diskette in, off the same script, and wants the system's title, its prompt, and then the listing of a `DIR`, whose characters the test puts in the monitor's hand for want of a keyboard. Both are under a second.

Of 34 faults put one at a time in the board, the video, the RX50 controller, the drawing and what the core tells the bus, it fails on 12: what a self test sees is the hardware it uses. The unit tests of those files fail on all 34.

## PDP-8/E: OS/8

**And the PDP-8/E has OS/8 as its end-to-end test**: `make -C test pdp8-os8-test` (`test/run_pdp8_os8_test.sh`, local, since it needs the pack) boots a scratch copy of the pack four times, each boot first deleting the files it is about to make and having OS/8 confirm they are gone, since the pack may be one that has been played on: a file left from before cannot stand in for one the session failed to write, and ADVENT always asks for its files and builds its database.

The first lists the system device, writes a BASIC program, runs it and saves it; the second finds the file in the directory and runs it, so the disk's writes went through and were there for the next boot; the third types a FORTRAN IV program into a file through PIP and has `EXE` compile, load and run it, checking the powers of root two it prints; the fourth starts ADVENT under the FORTRAN run-time system and plays into the well house and takes the lamp. The last two are the interrupt against real software, the run-time system taking keys and printing by interrupt where OS/8 and BASIC poll.

Each boot is a config file the script writes — the machine's settings and then the session as commands, every `wait out` a failure if its text does not come — run with stdin closed, and the emulator's exit status is the verdict; the script is shell, with no client to drive the port.

`PDP8_OS8_PANEL=1` runs the same four boots on the machine with both panels, the windows on SDL's dummy driver, which is every memory cycle through the lamps' tap (four times as long in a debug build), and `PDP8_OS8_VT100=1` with the console on the VT100's screen, read off the port's tap; the two compose. `PDP8_OS8_CPU=8i` runs them on the PDP-8/I's processor and `=6120` on that, and `PDP8_OS8_EAE=on` with the arithmetic element. `PDP8_OS8_CONTROL=answer` (6*7 expected to be 43), `=readonly` (a pack that cannot be written, so the save is refused) and `=blank` (a pack of zeros) each fail it.

## Disassemblers

**The disassemblers are held to the assemblers' own tests.** ASxxxx ships a test file per assembler, every line an instruction and the bytes it assembles to in its comment, and `src/cpu/asxxxx_check.rs` disassembles each line's bytes at its address and compares the text with the source, both normalised to what they say — numbers and symbols to their values, `.` to the address, the optional `a,` and the aliases (`ldaa`/`lda`, `bhs`/`bcc`) to one spelling. `test/6809/t6809.asm` is in the tree and `cargo test` holds the 6809 to all 824 of its lines; the 6800's `t6800.asm` (760 lines), the Z80's `tz80.asm` (848, the file's HD64180 section left out) and as8085's 8080-mode `t8080.asm` (94, its 8085-only lines carrying the assembler's `o` flag and left out) come from the pinned ASxxxx v6.10 release through `tools/fetch-asxxxx.py` into the gitignored `tests/data/asxxxx/`, and run as `cargo test -- --ignored t6800 tz80 t8080`.

Each disassembler is written from its datasheet's opcode map rather than from its core's table, and a test per core holds the two to each other over every opcode (prefixes and postbytes included): the data directive is exactly what the core refuses, and the length is how far the core's PC goes in one step. The 703's references are the listings, above.

## RC2014 BASIC

**The RC2014 harness is the Z80 core's interrupt test**: `make -C test rc2014-basic-test` (`test/run_rc2014_basic_test.py`) boots the factory rom into BASIC over the debug port, types a program and RUNs it. Every character typed at that machine is an SIO interrupt into the rom's mode-1 handler at `$0038`, so the harness breaks there for each one and requires that the entry did not come from the handler's own `EI; RETI` — the return address on the stack is not the `RETI` — which is the EI shadow (below) checked against a real handler.

Two things it has to know about the guest: BASIC checks for a break between the lines it prints and that check eats a waiting character, so type-ahead typed while it is printing disappears — the harness paces each line on its echo, as a typist would (the SIO's flow control keeps a paste from overrunning, but not from being read by the wrong routine); and this rom's BASIC cannot run a `FOR` unattended — its `FOR` enters the break check with A=1, which the SIO/2 rom's RST 18 takes as "check channel B", whose buffer count cell is a byte of BASIC's own workspace and reads as a waiting character, so the read that follows blocks on channel A until a key is pressed. That is the rom's behaviour on real hardware too (the emulator runs the bytes it is given), and the test program loops with `IF`/`GOTO` instead.

Needs `roms/rc2014/24886009.BIN` from `tools/fetch-roms.py`, so it is local like the 6809 one.

## RC2014 CP/M and CTC

**The RC2014's CP/M has a harness of its own**: `make -C test rc2014-cpm-test` (`test/run_rc2014_cpm_test.py`) boots `rc2014-cpm` on a scratch copy of the card, walks the monitor's session into CP/M, lists A: and C:, `SAVE`s a file on A: and lists it, then reads the copy back on the host and requires the file's directory entry to be on it — and requires it *not* to be on the pristine image, so the check cannot pass vacuously. Every wait starts where the last one ended (`wait_for_output`'s `start`), because the same `A>` comes round again and a wait without a cursor is satisfied by the first one. Local, since it needs the factory rom and the card image.

**The CTC test** (`make -C test rc2014-ctc-test`, `test/run_rc2014_ctc_test.py`) needs neither: over the debug port it writes a hand-assembled program into the classic's RAM under a rom of zeros, sets IM 2 with a table under I, programs CTC channel 0 as a free-running timer and sleeps in `HALT`; with a breakpoint on the handler it requires each entry to come through the vector table from the `HALT` with the address after it on the stack, the tick count in memory to keep up, and the ticks to come a period apart by the core's own cycle accounting. It runs in CI.

Both harnesses were run against a negative control before being trusted: a blank card never reaches the `A>`, and the CTC test on a core without IM 2 never reaches its handler.

## Save states

**Save states have a harness of their own** (`make -C test snapshot-test`, `test/run_snapshot_test.py`). Each machine is brought to a moment where a device is mid-flight and snapshotted (S1), stepped M instructions and snapshotted again (S_M), then driven somewhere else with more input before S1 is restored: a snapshot straight after the restore must be S1 byte for byte, and M steps from there must make S_M again with the same output.

The second check only means something because the device was mid-flight and the live machine had moved on, so the cases stop deterministically where they can — on either Altair's IRQ handler with the ACIA full, a fixed count of steps into the Altair 8800's BASIC tape load or the Altair 680's (nothing typed, so the load is the same every time) with the tape part read, in the Kaypro BIOS's own copies of the sector read loop (`HALT; INI; JR NZ` at 0xff2a/0xff2f, not the rom's) with a DRQ counting down, just past the 703 disc exerciser's `DOT 1,4` — and the RC2014 classic's window is short enough to end with output still going, since a run that reaches BASIC's idle loop looks the same whatever its timing.

The 8800's disk case stops a program reading sector after sector just past its read loop's second byte, which the loop takes without asking NRDA, so the next thing it does is ask: the disk's clock and which byte was taken both have to come back, and leaving either out of the save fails it; the 8800's CP/M case stops a fixed count of steps into the DBL's boot. The CF case also writes the card after S1 and requires the restore to be refused, and the disc case first restores a snapshot cut short — refused part way, rolled back — and requires the exerciser's write still to reach the platter file, then requires the file untouched by the later restore and `savedisk` to write a new file and refuse an existing one.

Every machine's negative control is a device field (an ACIA, CTC, SIO, WD1793, teletype, time-of-day clock, disc countdown or the tape's position) left out of its save and load, and each fails. CI runs the cases whose guests the tree builds (both Altairs' IRQ programs, the 8800's disk reader on a scratch disk, the CTC program, the 703 demo, the disc exerciser, REX); `SNAPSHOT_MACHINES=6809,altair680-tape,altair8800-tape,altair8800-cpm,rc2014,rc2014-cpm,kaypro` are the local ones.

## Altair 680

**The Altair 680 has an interrupt test** (`make -C test altair680-irq-test`, `test/run_altair680_irq_test.py`), the 6800's counterpart of the CTC test: over the debug port it writes a program into RAM under a 256-byte monitor image it makes with only the reset and IRQ vectors in it, programs the ACIA for a receive interrupt, clears I and waits in a branch to itself; for each character typed it requires the handler to be entered through the IRQ vector from that branch, with seven bytes stacked and I clear in the stacked CC, the count in memory to keep up, and the echo to come back. It runs in CI. Its negative controls are `ALTAIR_IRQ_CONTROL=masked` (I set) and `=rie-off` (no receive interrupt), and the core before it took interrupts; all three fail.

**And a BASIC test**: `make -C test altair680-basic-test` (`test/run_altair680_basic_test.py`, local, since it needs the monitor and the tape) loads 680 BASIC through the monitor's `L` command, answers the initialisation dialog, types the 8800 harness's self-checking program and requires its PASS line after the RUN's echo. `ALTAIR680_BASIC_PANEL=1` runs the same session on the panel build, the window on SDL's dummy driver, which is every bus access the 6800 makes through the lamps' tap, and `ALTAIR680_BASIC_VT100=1` with the console on the VT100 window's screen, read off the debug port's tap; the two compose. `ALTAIR680_BASIC_CONTROL=wrong` (one check made wrong) and `=tape` (one hex digit of an early record changed, which the monitor's checksum stops on) both fail.

## Altair 8800

**The Altair 8800 has three**: `make -C test altair8800-irq-test` (`test/run_altair8800_irq_test.py`, in CI) is the 680 one's shape for the 8080 — a program in a memory image it makes, run under `altair8800-image`, programs 2SIO port 0 for a receive interrupt and sleeps in `EI; HLT`; for each character typed it requires the machine asleep on the `HLT` (PC held on it, `HALT` set) beforehand, the handler entered through `RST 7` with INTE cleared and the address past the `HLT` stacked, the count to keep up and the echo to come back. Its negative controls are `ALTAIR8800_IRQ_CONTROL=masked` (`DI; HLT`, which stops for good) and `=rie-off`; both fail.

`make -C test altair8800-basic-test` (`test/run_altair8800_basic_test.py`, local, since it needs the tape) loads 8K BASIC 4.0 through the bootstrap and the tape's checksum loader, answers the initialisation dialog, types a program that checks its own answers and requires its PASS line after the RUN's echo; `ALTAIR8800_BASIC_PANEL=1` and `ALTAIR8800_BASIC_VT100=1` run the same session with the panel and with the console on the VT100 window's screen, as the 680's do. `ALTAIR8800_BASIC_CONTROL=wrong` (one check made wrong) and `=tape` (one byte of the tape changed, which the checksum loader stops on with its `C` error) both fail.

`make -C test altair8800-cpm-test` (`test/run_altair8800_cpm_test.py`, local, since it needs the PROM and the disk) boots Burcon CP/M off scratch copies of the floppy in drives 0 and 1, lists A:, runs MBASIC off it and a line in it, changes to B:, `SAVE`s a file there and lists it, then requires the file's directory entry on B's image and on neither A's nor the pristine one; `ALTAIR8800_CPM_CONTROL=blank` (a blank drive 0, which never boots) and `=readonly` (B read-only, so the save never lands) both fail.

## Launcher

**The launcher has a harness on a pty** (`make -C test launcher-test`, `test/run_launcher_test.py`, in CI), for what the unit tests in `src/launcher/` cannot reach: raw mode and its undoing, `main` opening the menu for bare `emu` on a terminal, and the choice spliced in front of the rest of the line. It runs the emulator in a scratch directory holding only the 703 demo and a decoy image, so the menu offers the same items on any host: bare `emu` with keys paced, `emu -L --fast-io` with every key in one write (teletype 1 plugged into `tcp:0` and a switch toggled from the menu, the line printed as the choice with `--fast-io` after it, and the machine saying where teletype 1 listens), `q`, each bracketed by `stty -g` that must match, and bare `emu` with no terminal, which must be the 6809's path. Its negative controls are `LAUNCHER_CONTROL=wrong-item` (the decoy launches and the banner never comes) and `=stty` (echo turned off after the emulator exits); both fail.

## Manual checks

**`tests/screenshot.rs` runs the emulator itself with windows**, on SDL's dummy driver: a PDP-8 with both front panels and a VT100 is photographed by the `screenshot` command before and after its program prints, and each refusal is checked. The same command is how to look at a window from a script, by `--do` or the debug port.

Beyond that, verification is manual: build, check `-h` output, boot a system, confirm Ctrl-D reaches the guest and Ctrl-] then Ctrl-D shuts down cleanly. For kaypro also confirm the window renders and window-close exits, that Ctrl-] on the terminal opens the `emu>` prompt and Ctrl-D there exits, that drive A's light is on through the boot and out once CP/M is at its prompt, and that clicking a drive ejects it (the label under it reads `(empty)`) and brings up the chooser, that MBASIC's `PRINT CHR$(7)` beeps, and that `FORMAT.COM`, off a Kaypro II CP/M system disk in A, formats a scratch image in B (`F`, then Return) to `Format OK` and the image comes out all `E5`; for `ray703-tty` that the banner types onto the paper and a typed line echoes uppercase; for `ray703-tape-ptb` that the tape climbs past the reader's head as PTB loads it, that clicking the reader threads a chosen tape and clicking the punch saves what it punched to a new file (and refuses an existing one), and under Conversational FORTRAN's tape session (`test/run_ray703_fortran_test.py`'s module doc) that the punched table rises out of the punch; for `ray703-panel` that the rack lamps track a disc-using guest (REX's shell under `--fast-io` winks READ on every load); for `altair8800-panel` that it starts with WAIT lit and the lamps on address 0 and its byte, that RUN loads BASIC with the address lamps a blur and the console on the terminal, that STOP lights WAIT over a steady address, and that EXAMINE, EXAMINE NEXT and DEPOSIT show and change the byte at the toggles' address.

For any window: that Cmd (left Alt off macOS) with `-`, `+` and `0` shrinks, grows and restores it, that a click on a panel's switch still lands on that switch when it is small, that in a terminal's window the keys type nothing at the guest, and that a window closed small opens small the next time.

For `pdp8-panel`: that it starts with RUN out and the program counter on 0030, the bootstrap; that CONT, and START after a restart, boots OS/8 to its dot on the terminal with RUN lit and the lamps glowing at different levels; that STOP puts RUN out with the lamps steady; that with SING INST down each CONT moves the program counter by an instruction; that with the switch register at 0200, LOAD ADD puts the program counter there and EXAM steps through memory, the address and its word on the two rows under it; and that PANEL LOCK stops the keys.

For `pdp8-panel8e`: that CONT boots OS/8, that the selector's names change what the row of twelve shows, and that with `pdp8-panel-panel8e` a switch thrown on either panel moves on both.

For `pdp8-vt100`: that OS/8's banner comes up on the screen at 9,600 baud's pace, that letters typed arrive as capitals, and that Backspace erases.

For `decmate2`: that the memory test's patterns fill the window, that after about five seconds it beeps and some eight later shows OS/278's title and a `}` with a cursor blinking after it, that `eject a` before the beep leaves "DECmate II" there in tall reversed letters instead and `disk a disks/decmate2-os278.td0` then boots, and that closing the window exits.

For `altair680-panel`: that it starts with HALT lit and the address lamps following the toggles as they are clicked, the data lamps the byte there; that RUN brings the monitor's `.` to the terminal with the lamps a blur; and that with `altair680-noterm-panel`, HALT, RESET, a program deposited at 0 and RUN runs it.

For `altair8800-disk-panel`: that RUN boots CP/M to `A>` on the terminal with the address lamps a blur.

For either Altair's `vt100`: that the banner (`altair680-basic-vt100`, `altair8800-vt100`) comes up on the screen rather than the terminal with the cursor blinking after it, a typed line echoes, Backspace erases at BASIC's prompt, `PRINT CHR$(7)` beeps, resizing the window scales the picture, Ctrl-D in it reaches the guest, and closing the window, or Ctrl-] then Ctrl-D on the terminal, exits; and with SuperCalc 2 off the Altair Clone's disk in drive B of `altair8800-disk-vt100`, that its border, reversed cell pointer and bold status lines draw.
