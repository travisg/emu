# Altair 680b, Altair 8800 and the VT100

## Altair 680b

**The Altair 680b** (`src/system/altair680.rs`) is 32K of RAM, the ACIA at `0xf000`, the board's hardware programmable bits at `0xf002`, VTL-2 in its three-prom socket at `0xfc00` and the 256-byte prom monitor at `0xff00`; the proms take no writes.

The straps are the Operator's Manual's jumpers, read by the monitor's reset (`MON680.LST`): bit 7 no terminal, which jumps to 0 instead of starting the monitor, and bit 2 one stop bit rather than two. The plain machine has a terminal and two stop bits; `altair680-noterm` sets bit 7, for a machine programmed from its front panel.

VTL-2 is `roms/mits680b/vtl2.bin` when it is there, an empty socket when not: `J FC00` at the monitor's `.`, then, as its manual has it, `*=1024*32` for the memory and `&=264` for the end of the program, and `#=1` runs what was typed.

`altair680-basic` stands in for the operator loading Altair 680 BASIC 1.1 rev 3.2 off paper tape: `L` at the monitor, the tape (`-r`, default `roms/mits680b/basic680.s19`, the monitor's S1 format) through the terminal's line, then `J0000` — one stream into the ACIA ahead of the keyboard, as fast as the guest takes it, so none of it is lost to the master reset the monitor starts with. The tape's first record turns the monitor's echo off and its last turns it on; BASIC asks `MEMORY SIZE?`, `TERMINAL WIDTH?` and `WANT SIN-COS-TAN-ATN?`, and has `26330 BYTES FREE` in the 32K.

Its erase key is `_` (the ASR-33's back-arrow) and `@` kills the line; it ignores DEL and backspace, so a DEL typed at the terminal reaches the ACIA as `_` (`Mc6850::with_rubout_as`), which makes a host's Delete key erase. The monitor, VTL-2 and the tape come from `tools/fetch-roms.py`.

## 680b front panel

Adding a `panel` token (`altair680-panel`, `altair680-basic-panel`, in either order) opens the 680b's front panel in an SDL window (`src/console/panel680.rs`, `PanelView680` drawing on any `Surface`), the console staying on the terminal: AC, HALT and RUN over RESET, RUN/HALT and DEP at the upper left, D7-D0 over their data toggles at the upper right, A15-A0 over the sixteen address toggles below, after the display schematic (680-100 sheet 4) and the assembly manual's board drawings; the colors and lettering are invented.

The lamps are on the buses: running, each shows its line's share of the frame's bus accesses, the 6800 core charging every access through `rd`/`wr` with the charge out of line (`Cpu6800::attach_panel`; a run with no panel pays only the test, and traces identically). Halted, and in WAI — Bus Available high either way — the address toggles drive the address lines, so the lamps show the toggles' location and its byte, dark where no memory answers ("continuously addressing whatever location is defined by the ADDRESS switches", Operator's Manual IV); the view asks the core to look again each halted frame (`PanelCommand::Switches`), which is that continuous addressing.

DEP (`PanelCommand::Deposit`) writes the data toggles there, only off the bus and only into memory; RESET (`PanelCommand::ResetWhenHalted`) acts only on a halted machine, the RUN/HALT flip-flop gating it (Theory of Operation 10A), and leaves it halted at the reset vector; RUN/HALT is drawn from the run state, so the debug port moves it too.

A panel machine starts halted and asks for real time, as the 8800's does. `altair680-noterm-panel` is the Operator's Manual's own procedure: HALT, RESET, key a program in at 0 with the toggles and DEP, RUN.

## Altair 8800

**The Altair 8800 has no ROM either** (`src/system/altair8800.rs`): 64K of RAM, an 88-2SIO at its factory address (port 0 the console at `0x10`/`0x11`, port 1 at `0x12`/`0x13` and `--serial`'s, each an MC6850 made `Mc6850::raw` — without the 680 monitor's LF and lower-case folding and its seven-bit sending, which a binary tape cannot survive either way), and the sense switches A15–A8 at `IN 0xFF`, all off. The operator toggled a loader in and ran a paper tape through the teletype's reader, and the subsystems stand in for them: `altair8800` keys MITS's 88-2SIO bootstrap for BASIC 4.x into the bottom of memory (Martin Eberhard's *Loading Basic with the 88-2SIO Board* gives it, octal and all) and feeds `-r` through port 0 ahead of the keyboard, as fast as the guest reads it, the keyboard getting the line once the tape runs out.

The bootstrap loads the tape's checksum loader downwards from `LADDR`, skipping leader — a 4.x tape's leader is punched with `LADDR`'s low byte, `302`, which is what its `CMP L` skips — and the checksum loader loads BASIC and starts it: `MEMORY SIZE?` (Return for all of it), `TERMINAL WIDTH?`, `WANT SIN-COS-TAN-ATN?`, then `59012 BYTES FREE` and `OK`. `LADDR`'s high byte is where the checksum loader sits and depends on BASIC's size, so `altair8800-4k` and `altair8800-ext` key the same bootstrap for 4K and Extended BASIC 4.x; `altair8800-image` loads `-r` at 0 and runs it from there instead. The default tape is 8K BASIC 4.0 and `roms/altair8800/basic4k40.tap` the 4K one, both from `tools/fetch-roms.py`.

Both ports' interrupt outputs are jumpered to PINT with no vectored interrupt board, so INTA reads the pulled-up bus's `RST 7`; BASIC never enables an ACIA interrupt. The 8080 has no NMI, so a `HLT` with interrupts off can never wake and reports `Halted` (exit headless, halt with a port), while one with interrupts on sleeps with PC held on it as the Z80's `HALT` does.

## 8800 floppies

**`altair8800-disk` has floppies**: MITS's 88-DCDD controller at ports `0x08`–`0x0a` with four 8-inch drives (`src/dev/dcdd.rs`, written from the 88-DCDD manual's I/O pages, which its module doc cites bit by bit), and MITS's disk boot loader, DBL 4.1, in a 256-byte PROM at `0xff00` that takes no writes — `-r` is the PROM, default `roms/altair8800/dbl.hex`. The operator started it with EXAMINE at `0xff00` and RUN; the subsystem keys `JMP 0FF00H` in at 0 instead, which the loader's sectors land on anyway.

The loader copies itself to `0x2c00`, waits for drive 0, seeks track 0 and loads what the disk's boot sectors say to. Drive 0 is `disks/altair8800-cpm.dsk` (Burcon CP/M 2.2, 56K, from `tools/fetch-roms.py`), and each `--disk` fills the next drive in turn, the first in that one's place; the debug port's `disk N PATH`/`eject N` change them at run time.

An image is the raw 137-byte sectors as they pass the head, 32 to a track, 77 tracks (337,568 bytes, or that padded by less than a sector, as some circulate), and writes go through to it.

**The disk keeps its own time**, in machine cycles: a sector every 5.2 ms, sector true for its first 30 µs, its bytes 32 µs apart from 140 µs in, a write's slots from 280 µs, the head settled 40 ms after a load, stepping on the manual's MH windows — and nothing answers a request, a port read asks the clock where the disk is. That is load-bearing: Altair software reads two bytes a pass, the second without asking NRDA, in the window it is there — so an 8800 throttled away from 2 MHz either way cannot read its disk (the boot loader prints its checksum error `C` for ever), while `--no-throttle` is fine — and `the_bios_read_loop_keeps_up_with_the_disk` and `the_bios_write_loop_writes_a_sector` run the Burcon BIOS's own loops on the 8080 core against it (a byte time of 16 or 48 µs fails both).

Burcon CP/M, CP/M 1.4, 2.2B and 3, Disk BASIC 4.1, 5.0 and 300-5-F and Altair DOS all boot off it, CP/M 2.2B and Disk BASIC 5.0 save to it as Burcon's does, and Zork I plays off `disks/altair8800-zork.dsk` (`tools/fetch-roms.py` fetches it beside the CP/M disk); MITS's software asks `MEMORY SIZE?` first, with no line feed after.

`altair8800-image-disk` puts the controller beside a memory image with no PROM, for a program that drives the disk itself.

Not modelled: status D5, the bus's INTE, which the controller only passes on and the bus has no view of (it reads false), and the sync-bit search — the image holds the bytes as found. `--disk` is repeatable for every machine with drives: the Kaypro's second is drive B, and a machine refuses more than it has.

## 8800 front panel

Adding a `panel` token (`altair8800-panel`, `altair8800-4k-panel`, in either order) opens the Altair 8800's front panel in an SDL window (`src/console/panel8800.rs`), the console staying on the terminal: the status lamps INTE through INT and D7–D0 across the top, WAIT, HLDA and A15–A0 below, the sixteen toggles under those (A15–A8 the sense switches `IN 0xFF` now reads), and the momentary command switches, clicked above or below their pivot — STOP/RUN, SINGLE STEP (one instruction, not the real switch's one machine cycle, as on the 703's panel), EXAMINE/EXAMINE NEXT and DEPOSIT/DEPOSIT NEXT (`PanelCommand::Examine` and the rest, to `Cpu::panel_command`, acting only on a stopped machine, as the real switches did), and RESET, the 8080's reset line alone (`PanelCommand::ResetLine`), which leaves STOP/RUN as it was.

CLR, PROTECT/UNPROTECT and AUX are drawn and act on nothing: no board takes the bus's external clear, the RAM has no protect circuit, and the AUX switches were wired to nothing.

The lamps are LEDs: the 8080 core charges every machine cycle's address, data and status lines (`AltairPanel`, batched and flushed every 128 cycles, the charge kept out of line — inlined at every bus access it cost a run with no panel a quarter of its speed) and each lamp shows its share of the last frame's cycles through the eye's square root, with no filament lag. Stopped, each row shows the wait state of the next M1 cycle — the address of the next instruction, its byte, MEMR M1 WO — with WAIT lit, and in a `HLT` the halt acknowledge.

A panel machine starts stopped and asks for real time, as the 703's does; the tape still free-runs, so BASIC is up a second after RUN rather than the ten-characters-a-second quarter of an hour an ASR-33 took.

## The VT100 window

Adding a `vt100` token to either Altair (`altair8800-vt100`, `altair680-basic-vt100`, with `panel` too in any order) puts the console on a DEC VT100 in a window of its own instead of the terminal: 80 by 24 cells (`src/console/vt100.rs`, a `Screen` the console writes into, the `Paper`'s shape) drawn by `ScreenView` (`vt100_view.rs`, onto any `Framebuffer`, so the web page draws the same) in the X11 8x13 fixed font — public domain, `fonts/8x13.bdf`, turned by `tools/mkfontvt.py` (stdlib only) into the checked-in table `src/console/vt100_font.rs` — each dot two pixels wide over two scan lines, the second dimmer; the phosphor's color is invented.

The terminal is the VT100 User Guide's, the subset CP/M software installed for a VT100 sends, which was read off the Altair Clone's disks: SuperCalc 2 keeps to cursor position, the erases and the renditions, LADDER and CATCHUM to cursor position and erase. It has the controls, the cursor moves and position, erase in display and line, bold, underscore, blink and reverse, the scrolling region, index and reverse index, save and restore, tab stops, the UK and Special Graphics (line drawing) character sets with SO/SI, the newline, cursor-key, origin and autowrap modes, the VT220's cursor-visible, and the device attributes and status reports, answered as keys; the last column wraps late, as the VT100's does. What the VT100 lacks — the VT102's insert and delete line among them — it ignores, and so it does its VT52 mode, the keypad's application mode and double-size lines; the module doc is the list.

The guest's bytes go through seven bits, every parameter saturating and every move clamped, which `garbage_keeps_the_cursor_on_the_screen` holds to two hundred thousand random bytes.

The keyboard is the VT100's (`vt100_window.rs`): characters as typed, lower case and all — 8K BASIC 4.0 takes its keywords in either, and the 680's ACIA folds to capitals — Return RETURN, shift-Return LINE FEED, Backspace and Delete both the DELETE key, sending DEL, the one erase every Altair guest takes — 8800 BASIC erases with it and BS does nothing there, the 680's ACIA hands it to its BASIC as `_`, and CP/M erases with it too, though it echoes the erased character as for a teletype, where BS (ctrl-H, the BACK SPACE key) rubs it out on the screen — Tab, Escape, the arrows the cursor keys for the guest's mode, F1–F4 PF1–PF4; BEL sounds the Kaypro window's beeper.

The window can be resized, the picture scaled. The Altairs' ACIAs have no baud rate here, so it shows what the guest writes as fast as it writes it, and a terminal alone asks for no real time the way a panel does.

The screen is a window's mirror, not machine state, and is not in a snapshot. The debug port's tap survives the screen taking the output, so both BASIC harnesses run their sessions on it (`ALTAIR680_BASIC_VT100=1`, `ALTAIR8800_BASIC_VT100=1`).

WordStar 3.00 on the Altair Clone's disk is installed for an ADDS Viewpoint, whose VT52-style codes a VT100 in ANSI mode does not take, and its INSTALL lists no VT100 among its terminals.
