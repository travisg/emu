# DECmate II

**`decmate2` is DEC's word processor of 1982, a PDP-8 on a chip with a screen** (`src/system/decmate2.rs`): the 6120 of `docs/pdp8.md`, 32K words of memory, 32K of control panel memory, a video controller, RX50 floppies and a hard disk if one is asked for, in one window. **It boots the diskette in drive A**, OS/278 unless another is named: the self test, about five seconds of memory patterns on the screen at the real speed, then a beep, eight seconds of the drive, and OS/278's title and its prompt, which on this copy is a `}`. `dir`, `help` and `setup` are good first things to type; lower case will do. With no diskette the rom puts up "DECmate II" in double-height letters and waits for one, and `disk a PATH` at the `emu>` prompt puts one in.

The rom is DEC's, three chips off the board of a PC278, with the character generator a fourth; `tools/fetch-roms.py` puts them in `roms/decmate2`, and `rom`, `rom2`, `rom3` and `chargen` name others. The first two hold bits 0 to 7 of the rom's two halves and the third the low four bits of both, interleaved.

## How it is a PDP-8

A program in main memory sees a PDP-8 with a terminal on it, and there is none. Its `603x` and `604x` instructions, but for the skips and the interrupt enables, raise a flag that takes the 6120 into its panel program, which does what they ask: it draws characters in the display buffer, and reads the real keyboard. That program is not in the rom. It is loaded off the system diskette ("slushware"), so a main memory program has a console once a diskette has been booted.

**The rom lies over field 0 of panel memory at power on**, and the 6120's `WSR`, which has no switch register to write here, says where words come from: AC bit 11 the instructions and pointers, bit 0 the operands indirect references reach, a one for memory. The instructions' half waits for the next `JMP` or `JMS`, as a change of instruction field does; the rom's own copy loop needs the instruction after its `WSR` to come from the rom. Writes always go to memory. The debugger reads what a fetch would and writes the memory under it.

`Bus::pdp8_iot` passes the data field with every IOT, and whether the program is in panel mode, because this hardware looks at both.

**Each device is a flag** in an interrupt controller with the same instructions at its device code `dd`: `6dd0` sets it, `6dd1` skips on it and clears it, `6dd5` enables its interrupt by AC bit 11.

| Code | Device | Interrupts |
| --- | --- | --- |
| 03, 04 | the terminal's flags, for the panel program to set | main |
| 05 | keyboard, output | panel |
| 06 | the screen's vertical retrace | panel |
| 07 | a main memory program used the terminal | panel |
| 11 | keyboard, input | panel |
| 12 | the video controller | |
| 13 | the clock, 100 a second | main |
| 32, 33 | printer port, in and out | main |
| 70 | the hard disk's controller, if there is one, with instructions of its own | main |
| 75 | RX50 controller, with instructions of its own | main |

Everything but the clock and the disks is enabled after a `CAF`: the rom's self test raises each flag straight after one and wants its interrupt.

That makes `6030` and `6040` set the terminal's flags as well as trap, where a PDP-8/E's clear them. DEC's programs lean on it: an interrupt routine that has skipped on the keyboard's flag, and so cleared it, sets it again with a `6030` for the routine it hands the key to.

## The screen

The video controller is an SMC CRT9007 (`src/dev/decmate_video.rs`). It reads the screen out of panel memory through a table of 24 rows, each with an address and whether it is double width or height, and a character is a word: eight bits of code, and blink, underline, bold and reverse. The whole frame is read at each retrace, sixty a second. `6126` sets the board's half of it: the hardware erase, a blank screen, the extended and the user's character sets, the cursor's shape, the reversed screen, and the self test's loopback of the serial ports.

`src/console/decmate_view.rs` draws the frame, a dot to a pixel and two pixels to a scan line, from the character generator's own dots. **132 columns are as wide as 80**, as on the tube: the window averages their dots into the display's pixels (`Framebuffer::scaled_across`), so every stroke shows, though small on a display that is not a dense one. `screenshot` saves them a dot to a pixel, and so in a wider picture. The colors of the four levels of brightness are invented.

**Fetching the rows costs the processor a tenth of its time**, 64 us in every 640, and it does here (`Bus::take_dma_cycles`): the System Test counts how far a loop gets between two ticks of the clock.

The hardware erase has two bits, and the specification's table asks for the screen with both. DEC's terminal program, which is what draws everything once a diskette is in, asks with the second alone, so either will do.

## The keyboard

An LK201 (`src/dev/lk201.rs`), the VT220's: it sends key codes, down and sometimes up, over a serial line, and DEC's software makes characters of them. **So the window sends it keys, not text**: SHIFT, CTRL and Caps Lock (its LOCK) are the host's own keys, and the layout is the American one, by position, whatever the host's is. It does its own repeating, half a second and then thirty a second, in emulated time. Its line keeps its 4800 baud under `fast-io`: the terminal program loses codes that come closer together.

**Cmd-K, left Alt-K off a Mac, opens a picture of the keyboard and closes it** (`src/console/lk201_window.rs`), and the `keyboard` setting (`-s decmate2-keyboard`) has it open from the start. Its keys can be clicked, and in red on each that the host has under another name is the host's key for it. SHIFT and CTRL stay down when clicked until the next key has been, or until clicked again; a key held, on either, is lit, and so are the four lamps DEC's software works. Closing it closes nothing else.

The keys that are not on every keyboard:

| LK201 | Host |
| --- | --- |
| F1 to F14 (F1 is HOLD SCREEN, F3 SET-UP, F11 ESC) | F1 to F14, and Escape for F11; F13 and F14 are Alt-F7 and Alt-F8 too |
| PF1 to PF4 | the keypad's top row, or Alt-F1 to Alt-F4 |
| HELP, DO | F15 and F16, or Alt-F5 and Alt-F6 |
| F17 to F20 | F17 to F20, or Alt-F9 to Alt-F12 |
| FIND, INSERT HERE, REMOVE | Home, Insert, Delete, or Alt-Left, Alt-Return, Alt-Backspace |
| SELECT, PREV SCREEN, NEXT SCREEN | End, Page Up, Page Down, or Alt-Right, Alt-Up, Alt-Down |
| COMPOSE | the menu key; on a Mac, the picture alone |
| keypad `,` and `-` | the keypad's `+`, and on a Mac its `-` |

The Alt of a Mac is Option. Its Fn makes Home, End, Page Up, Page Down and Delete of the arrows and Backspace before the emulator sees them, but has no Insert, and F1 to F12 want Fn too unless the Mac is set to have them as function keys. With Command held a key is the host's. `<` and `>` have a key of their own on an LK201, whose comma and period have no shifted characters; Shift with the host's comma or period presses that one.

**Text is typed on it too**, thirty characters a second: a script's or the debug port's `key`, and what is typed at the terminal the emulator was started from. A character becomes its key, with SHIFT or CTRL. A VT220's escape sequence becomes the key that sends it there, so `key \x1b[C` is the right arrow, `\x1b[28~` HELP, `\x1b[29~` DO and `\x1bOP` PF1. An escape alone is CTRL and `[`.

What the default modes of the function keys are is a guess, the manual being illegible there; DEC's software sets all but F1 to F5 itself.

## The diskettes

**Four drives, `a` to `d`** (`src/dev/rx50.rs`), two to an RX50. `a` is `disks/decmate2-os278.td0`, which `tools/fetch-roms.py` puts there, and is empty if that is missing; `--disk PATH` or `a = PATH` names another. OS/278 calls them `RX50` to `RX53`. They are changed at run time by a click on the strip under the screen, or by the debug port's and the `emu>` prompt's `disk`, `eject` and `savedisk`.

**The strip under the screen has a block for each drive** (`src/console/drive_strip.rs`), and one for the hard disk if there is one. It is the emulator's: the machine's drives were in a box beside it. In a block are

- a light, green for a read and amber for a write, on from the start of the seek and for a tenth of a second at least;
- the file, without `decmate2-` and its extension; the window's title has the whole path while the mouse is on the block;
- a `*` when what has been written is only in memory, a Teledisk image's or a restored snapshot's, and has not been saved: it is lost when the machine ends;
- the track, or the hard disk's cylinder, during an access.

A click on a diskette's block puts up a file chooser, and the diskette that is in stays in until another is picked; a right click ejects. **One with a `*` is not changed or ejected by the first click**, which says so in the strip: `savedisk a FILE` keeps the changes, and a second click within eight seconds loses them. The `disk` and `eject` commands do not ask. What the machine will not take as a diskette is told in the strip too, and the hard disk stays in.

**`RESET`, at the strip's right end, starts the machine again** with what is in the drives, which is how to boot another diskette. It takes two clicks, since it ends what is running; a double click is two. Unsaved changes on a diskette are still there afterwards. At the `emu>` prompt it is `reset`, which leaves the machine halted, and then `run`.

An image is one of two kinds. **A plain one is 409,600 bytes**, 80 tracks of 10 sectors of 512 bytes, each track's sectors in the order of their numbers, and writes go through to it. **A Teledisk image** (`.td0`, `src/dev/teledisk.rs`), which is how DEC's diskettes are archived, goes in as a copy in memory: what is written to it is gone when the machine is. To keep it, `savedisk a NEW.rx50` writes a plain one, and that is the one to mount. Teledisk's advanced compression is not read.

**The launcher fills the other drives too**: `b`, `c`, `d` and `hd` are in its options column, `hd` offering `disks/*decmate2*.img` and, until there is one, a new `disks/decmate2-hd.img`. Its first item names no diskette, which is how the hard disk is booted from there.

**Not every diskette boots.** `mastmenb`, `wpsutility`, `wpsreference` and `wpsspelling` hold files for an installation or a drive `b`, and the rom answers one in drive `a` with a cursor and a blinking picture of a diskette, its request for a system diskette. `mastmena` and `wpsinstall` boot, and are for a hard disk: `wpsinstall` says that there is none, and `mastmena` waits for its controller forever, on a blank screen with a cursor.

A 12-bit word is two bytes, the low one first, and the high four bits of the second are not used. The disk turns five times a second, the heads take 6 ms to a track, and a sector is waited for until it comes round, so the operating system's interleaving matters as it did; `fast-io` takes all that away. A deleted data mark is not kept.

The specification does not give the status word or the error codes. That the status has 0200 for a ready drive is from the boot rom, and 0100 for an RX50 from the source of DEC's word processor, which reads a diskette in a drive without it as an 8-inch one of 26 sectors. The codes are the RX02's, and nothing that has been run looks at them.

## The hard disk

**`hd = PATH` (`--set hd=PATH`) fits the RD51D controller and a drive** (`src/dev/rd51.rs`), device 70. **A file that is not there is made**: a new disk, an RD51 of ten megabytes. Writes go through to the file, always. An image is the disk's sectors in order by cylinder, head and sector, of 512 bytes, and is known by its size: the RD50, RD51, RD31, RD52 and RD53 (5, 10, 20, 34 and 67 million bytes), or any other its own control block, in block 1, describes.

The disk is divided into volumes, up to sixty, with a directory the controller keeps. A program has the controller mount one by its name on a device number, and then reads and writes the blocks of that, never seeing the rest of the disk. **OS/278 and the others only use volumes; DEC's Master Menu is what makes them**, and what the hard disk boots. To set a disk up, from the three diskettes `tools/fetch-roms.py` puts in `disks` (DO is F16 or Alt-F6). Where a step has `disk a`, a click on drive A in the strip does as well, and its `RESET` for `reset` and `run`:

1. `emu -s decmate2 --set hd=disks/decmate2-hd.img --disk disks/decmate2-systest.td0`, the System Test Diskette. `Update internal data on hard disk drive` puts the terminal program on the disk, which is what a new one lacks. `Format hard disk drive` does too, and wipes it.
2. At the `emu>` prompt, `disk a disks/decmate2-mastmena.td0`, `reset`, `run`. `INST` installs the Master Menu, asking for `decmate2-mastmenb.td0` and then for the first again, by `disk a`.
3. Without `--disk`, the machine now boots the Master Menu. Its `HD` has `Allocate a new volume`; the usage to give is `OS278`.
4. With `--disk disks/decmate2-os278.td0`, OS/278 has the volumes: `MOUNT 1:NAME` makes one `RD51:`, and `MOUNT/L` lists those mounted. The numbers are 0 to 3.

**The rom boots a diskette before the hard disk.** So drive A's usual one is left out when the hard disk has something to boot, and `--disk` puts it in.

It is timed as the ST-412 that an RD51 is, 85 ms for an average seek, with a second for the self test at power on, which on the real one is as long as the drive takes to come up to speed; `fast-io` takes that away. There are no bad sectors, and nothing the image could keep of a track's layout. `savedisk e PATH` writes out a copy. A snapshot has the whole disk in it, and one with a hard disk is only for a machine with one.

## WPS

**DECmate/WPS V2.3, the word processor the machine was sold for**, and WPS-8's descendant, runs from `disks/decmate2-wps.td0`:

1. Its documents go on a diskette in drive `b`, its drive 1. A blank one is 409,600 zeros: `dd if=/dev/zero of=disks/documents.rx50 bs=409600 count=1`.
2. `emu -s decmate2 --disk disks/decmate2-wps.td0 --set b=disks/documents.rx50`. It asks for a date format, and for the date, with a year that it knows: 87 and 99 will do, 86 and 26 will not.
3. `MC` and then `D` at its menu set the blank diskette up, once. `C` makes a document and `E` goes back to one.

GOLD is PF1, which is the keypad's Num Lock or Clear, or Alt-F1: GOLD and `F` files the document, GOLD and `M` is the menu. The system diskette is a copy in memory, so what WPS keeps on it, the date format and its settings, is asked for again.

**On the hard disk** it is a line of the Master Menu, and has a volume for documents: with one set up as above, boot `disks/decmate2-wpsinstall.td0` and take `INST`. It asks for the System diskette, itself again, the Utility diskette (`decmate2-wpsutility.td0`), and the American dictionary (`decmate2-wpsspelling.td0`), which CANCEL (F8) does without and `DICT` adds later. WPS keeps its settings there, and takes the date from the Master Menu. `decmate2-wpsreference.td0` is DEC's reference documents, to be read in drive `b`.

**`DS`, DECspell, does not run**, dictionary or not: it is a program for the Z80 board, and WPS says that the hardware is not present. Footnotes are said to use the board too.

## Where it stops

- **OS/278's `MOUNT`**, `MOUNT/L` included, waits forever on a machine without the hard disk: it sends the board a command without asking whether there is one, and takes no Ctrl-C. `RESET` boots again.
- **The keyboard's** click and its test mode.
- **The communications port**, devices 30, 31 and 36, answers nothing; the self test only uses it on a production line. The printer port has no printer.
- **The other options**, the Z80 board, the graphics board and the RX78, for 8-inch drives, are absent, and `LAS` says so. It does not say that the hard disk is there: the specification has it share the RX78's bit, but DEC's System Test takes that bit for the RX78 alone, and tests the board. The controller's second hard disk drive is too.
- **The video controller**: no smooth scrolling.

**DEC's System Test Diskette (`disks/decmate2-systest.td0`) finds nothing wrong**: the system board, the printer interface, the diskettes, and the hard disk if there is one. It wants DEC's boot block on the hard disk, so it finds fault with the drive of a disk just made and not yet set up.

An error in the rom's own self test puts a two-digit number on the screen in place of the name, the sum of what failed: 1 the printer port, 2 the clock, 4 the panel interrupts, 8 the keyboard port's loopback, 16 the keyboard, 32 the RX50 controller, 64 the communications port.

## Sources

The *DECmate II Specification* of January 1983, and the boot rom, which wins where they differ: the specification's section 4.3 has the keyboard's two device codes the other way round, and calls the bit that blanks the screen an enable. For the keyboard, chapter 7 of the *VT220 Technical Manual*. For the hard disk, *Programming the DECMATE II for the RD51D Disk Subsystem*, revision 1, and a disk formatted by DEC's own diskette. Charles Lasner's reconstruction of the rom's source, for a slightly different revision, explains what it does.

`cargo test --release -- --ignored pdp8_decmate` boots the real rom, without a diskette and with (`docs/testing.md`).
