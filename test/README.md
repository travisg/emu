# test

The tests that live outside the Rust crate. The bulk of the emulator's cover is
in-module `mod tests` under `src/`, and `tests/` has the cargo integration
tests; what is here is the end-to-end harnesses and the guest programs they
drive.

## Layout

    run_*.sh        the end-to-end harnesses -- one per machine and per feature
    run_*.py        the same, driving the emulator over its debug port
    makefile        builds the guest programs, and has a target per harness
    diskdefs        cpmtools' geometry for the RC2014's compact flash card
    6809/           guest sources and test data for the 6809
    703/            everything Raytheon 703; see 703/README.md

The harnesses stay at this level deliberately: each finds the repo root as its
own directory's parent, so moving one into a subdirectory would break the paths
it uses to reach `target/` and `roms/`.

## Running them

Build the emulator first (`cargo build`); the harnesses run the debug binary
unless `EMU_BIN` says otherwise. Each writes a log beside itself. The shell
ones drive the emulator through a pty and grep the log for the guest's own
report of success; the python ones talk to the emulator's debug port
(`tools/emudbg.py`) instead and read the guest's output from there, so they
need no pty and no `script(1)` -- except the launcher's, whose subject is
the terminal, and which opens a pty of its own with python's `pty`.

    make -C test altair680-irq-test  # the 6800's IRQ through the ACIA, written into RAM
    make -C test altair680-basic-test # 680 BASIC off its paper tape through the monitor, and a program on it
    make -C test altair8800-irq-test # the 8080's EI; HLT woken by the 2SIO into RST 7
    make -C test altair8800-basic-test # 8K BASIC off its paper tape, and a program on it
    make -C test altair8800-cpm-test # CP/M off the 88-DCDD floppies, MBASIC on A:, a save on B:
    make -C test basic6809-test      # boots 6809 BASIC, runs 6809/lang_test.bas
    make -C test kaypro-zex-test     # the Z80 instruction exercisers under CP/M
    make -C test launcher-test       # the --launch menu on a pty, into the 703 demo
    make -C test pdp8-os8-test       # OS/8 off its pack: BASIC, FORTRAN IV and Adventure
    make -C test rc2014-basic-test   # factory BASIC, every keystroke an interrupt
    make -C test rc2014-cpm-test     # CP/M off the compact flash card, and a save
    make -C test rc2014-ctc-test     # IM 2 and the CTC, a program written into RAM
    make -C test rc2014-zex-test     # the Z80 exercisers under the RC2014's CP/M
    make -C test ray703-test         # the 703 demo: banner, echo, clean halt
    make -C test ray703-basic-test   # a scripted Tiny BASIC session
    make -C test ray703-fbasic-test  # floating point BASIC, against the host's arithmetic
    make -C test ray703-disc-test    # the 74601 disc, over two interrupt levels
    make -C test ray703-boot-test    # the disc controller's LOAD button
    make -C test ray703-dis-test     # the disassembler, against the 1968 listings
    make -C test ray703-xray-test    # X-RAY loads the 1968 relocating loader, which loads and links
    make -C test ray703-initload-test # Raytheon's Initial Loader, off either reader
    make -C test ray703-asm-test     # the assembler's literals, macros, warnings, entries, libraries and segments
    make -C test ray703-diag-test    # Raytheon's 1970 diagnostics, off their paper tapes
    make -C test ray703-math-test    # Raytheon's math library, against the host's arithmetic
    make -C test ray703-fortran-test # Conversational FORTRAN, through the reader and the punch
    make -C test ray703-sym-test     # SYM I assembles PTIOS's source back into its binary tape
    make -C test ray703-punch-test   # Raytheon's punch and reader test, on both pairs of them
    make -C test ray703-edit-test    # Raytheon's symbolic editor, on its manual's example
    make -C test ray703-disasm-test  # the disassembled period programs, held to their tapes
    make -C test snapshot-test       # save states, restored mid-flight

    make -C test ray703-boot-disc    # a disc that boots, in disks/
    make -C test ray703-blank-disc   # a blank platter on unit 0

The two Altair IRQ ones, the CTC one, the launcher's and the 703 ones but those that run
Raytheon's tapes need nothing outside the repo, and CI runs them; the 6809 one, both Altairs' BASIC ones, the
Altair 8800's CP/M one, the PDP-8's, the RC2014 BASIC, CP/M and exerciser ones and the Kaypro's need images from
outside it and run locally. The snapshot one is both: CI runs its cases
whose guests the tree builds, the 8800's floppy controller mid-sector
among them, and `SNAPSHOT_MACHINES` adds the 6809, both Altairs' tape,
the 8800's CP/M boot, RC2014 and Kaypro ones, which need the images. REX's session is
`make -C rex test`, under its own directory. The 703 diagnostics, math
library, FORTRAN and SYM I are Raytheon's paper tapes, `roms/703/diag` and
`roms/703/tapes` from `tools/fetch-roms.py`, and run locally. The 6809 one
boots Microsoft BASIC, so it needs `roms/6809/BASIC.HEX` in place
(`tools/fetch-roms.py`) and runs only locally. The RC2014 BASIC one boots the
factory rom's BASIC, `roms/rc2014/24886009.BIN` from the same script, and
is local likewise; it is also the Z80 core's interrupt test, since every
character typed at that machine is an SIO interrupt. The RC2014 CP/M one
boots the same rom's monitor into CP/M off `disks/rc2014-cf.img`, also from
the script, on a scratch copy of it. The CTC one writes its program into RAM
itself under a rom of zeros, so it is not local. The RC2014 exerciser one
needs the card, `disks/cpm/` and `cpmtools`, like the Kaypro one below, and
`diskdefs` here is the card's geometry for cpmtools. The Kaypro one boots CP/M
off the stock floppy with the Kaypro ROMs, needs `cpmtools` to put the
exercisers (`disks/cpm/`, also from `tools/fetch-roms.py`) on a scratch copy
of it, and is local for the same reason; it is the Z80 core's reference,
see `docs/testing.md`.

## 6809/

    memtest.asm     a bootable ROM: sizes and walks every memory bank, then
                    loops. Configures a 16550 UART at $8000, the 6809 one-board
                    computer's (-s 6809obc), though it writes 0x13 to LCR where
                    DLAB is 0x80, so its divisor goes to THR and the divisor
                    latches are never set.
                    `make -C test` assembles it and flattens it to memtest.bin.
    t6809.asm       every 6809 instruction with the bytes it should assemble to,
                    in comments. This is ASxxxx's own test file (its as6809
                    distribution ships it), kept here as an encoding reference
                    for work on the decoder; `cwai` and `daa` are commented out.
    addressing.asm  every addressing mode the 6809 has, indexed and indirect
                    forms included. Assembles; it is not meant to run.
    lang_test.bas   the BASIC program run_basic6809_lang_test.py types at
                    6809 BASIC. It prints BASIC LANGUAGE TEST PASS if every
                    case agrees.

Building any of these needs the ASxxxx toolchain (`as6809`, `aslink`) and
`objcopy`, none of which normal development requires. Output lands beside the
source and is gitignored.
