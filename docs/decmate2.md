# DECmate II

**`decmate2` is DEC's word processor of 1982, a PDP-8 on a chip with a screen** (`src/system/decmate2.rs`): the 6120 of `docs/pdp8.md`, 32K words of memory, 32K of control panel memory, a video controller and RX50 floppies, in one window. **It boots the diskette in drive A**, OS/278 unless another is named: the self test, about five seconds of memory patterns on the screen at the real speed, then a beep, eight seconds of the drive, and OS/278's title and its prompt, which on this copy is a `}`. `dir`, `help` and `setup` are good first things to type; lower case will do. With no diskette the rom puts up "DECmate II" in double-height letters and waits for one, and `disk a PATH` at the `emu>` prompt puts one in.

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
| 75 | RX50 controller, with instructions of its own | main |

Everything but the clock and the RX50 is enabled after a `CAF`: the rom's self test raises each flag straight after one and wants its interrupt.

## The screen

The video controller is an SMC CRT9007 (`src/dev/decmate_video.rs`). It reads the screen out of panel memory through a table of 24 rows, each with an address and whether it is double width or height, and a character is a word: eight bits of code, and blink, underline, bold and reverse. The whole frame is read at each retrace, sixty a second. `6126` sets the board's half of it: the hardware erase, a blank screen, the extended and the user's character sets, the cursor's shape, the reversed screen, and the self test's loopback of the serial ports.

`src/console/decmate_view.rs` draws the frame, a dot to a pixel and two pixels to a scan line, from the character generator's own dots. **132 columns are as wide as 80**, as on the tube: the window averages their dots into the display's pixels (`Framebuffer::scaled_across`), so every stroke shows, though small on a display that is not a dense one. `screenshot` saves them a dot to a pixel, and so in a wider picture. The colors of the four levels of brightness are invented.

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

**Four drives, `a` to `d`** (`src/dev/rx50.rs`), two to an RX50. `a` is `disks/decmate2-os278.td0`, which `tools/fetch-roms.py` puts there, and is empty if that is missing; `--disk PATH` or `a = PATH` names another. OS/278 calls them `RX50` to `RX53`. They are changed at run time by the debug port's and the `emu>` prompt's `disk`, `eject` and `savedisk`; the window has no doors to click.

An image is one of two kinds. **A plain one is 409,600 bytes**, 80 tracks of 10 sectors of 512 bytes, each track's sectors in the order of their numbers, and writes go through to it. **A Teledisk image** (`.td0`, `src/dev/teledisk.rs`), which is how DEC's diskettes are archived, goes in as a copy in memory: what is written to it is gone when the machine is. To keep it, `savedisk a NEW.rx50` writes a plain one, and that is the one to mount. Teledisk's advanced compression is not read.

A 12-bit word is two bytes, the low one first, and the high four bits of the second are not used. The disk turns five times a second, the heads take 6 ms to a track, and a sector is waited for until it comes round, so the operating system's interleaving matters as it did; `fast-io` takes all that away. A deleted data mark is not kept.

The specification does not give the status word or the error codes. That the status has 0200 for a ready drive is from the boot rom; the codes are the RX02's, and nothing that has been run looks at them.

## Where it stops

- **DEC's Master Menu diskette** (`MASTMENA`) boots and then waits forever for the hard disk it is there to install itself on.
- **OS/278's `MOUNT`**, `MOUNT/L` included, waits forever too. It is for volumes on the hard disk, whose board is device 70 and an option; it sends the board a command without asking whether there is one, and takes no Ctrl-C. `reset` and then `run` at the `emu>` prompt boot again.
- **The keyboard's** click and its test mode.
- **The communications port**, devices 30, 31 and 36, answers nothing; the self test only uses it on a production line. The printer port has no printer.
- **The options**, the Z80 board, the hard disk and the graphics board, are absent, and `LAS` says so.
- **The video controller**: no smooth scrolling. On the real machine it also takes about a tenth of the processor's time.

An error in the self test puts a two-digit number on the screen in place of the name, the sum of what failed: 1 the printer port, 2 the clock, 4 the panel interrupts, 8 the keyboard port's loopback, 16 the keyboard, 32 the RX50 controller, 64 the communications port.

## Sources

The *DECmate II Specification* of January 1983, and the boot rom, which wins where they differ: the specification's section 4.3 has the keyboard's two device codes the other way round, and calls the bit that blanks the screen an enable. For the keyboard, chapter 7 of the *VT220 Technical Manual*. Charles Lasner's reconstruction of the rom's source, for a slightly different revision, explains what it does.

`cargo test --release -- --ignored pdp8_decmate` boots the real rom, without a diskette and with (`docs/testing.md`).
