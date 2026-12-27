# DECmate II

**`decmate2` is DEC's word processor of 1982, a PDP-8 on a chip with a screen** (`src/system/decmate2.rs`): the 6120 of `docs/pdp8.md`, 32K words of memory, 32K of control panel memory, a video controller and an RX50 floppy controller, in one window. **It gets as far as its boot rom does with no diskette**: the self test, about five seconds of memory patterns on the screen at the real speed, then a beep and "DECmate II" in double-height letters, and there it waits for a drive to be ready. There are no drives yet, and no keyboard.

The rom is DEC's, three chips off the board of a PC278, with the character generator a fourth; `tools/fetch-roms.py` puts them in `roms/decmate2`, and `rom`, `rom2`, `rom3` and `chargen` name others. The first two hold bits 0 to 7 of the rom's two halves and the third the low four bits of both, interleaved.

## How it is a PDP-8

A program in main memory sees a PDP-8 with a terminal on it, and there is none. Its `603x` and `604x` instructions, but for the skips and the interrupt enables, raise a flag that takes the 6120 into its panel program, which does what they ask: it draws characters in the display buffer, and reads the real keyboard. That program is not in the rom. It is loaded off the system diskette ("slushware"), so with no drive a main memory program has no console.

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

`src/console/decmate_view.rs` draws the frame, a dot to a pixel and two pixels to a scan line, from the character generator's own dots. 132 columns are squeezed into the window 80 fit. The colors of the four levels of brightness are invented.

## Where it stops

- **No drive on the RX50 controller** (`src/dev/rx50.rs`): its silo works, which the self test checks, its status says no drive is ready, and a read ends in an error.
- **The keyboard** answers its reset and rings its bell, and no key reaches it.
- **The communications port**, devices 30, 31 and 36, answers nothing; the self test only uses it on a production line. The printer port has no printer.
- **The options**, the Z80 board, the hard disk and the graphics board, are absent, and `LAS` says so.
- **The video controller**: no smooth scrolling. On the real machine it also takes about a tenth of the processor's time.

An error in the self test puts a two-digit number on the screen in place of the name, the sum of what failed: 1 the printer port, 2 the clock, 4 the panel interrupts, 8 the keyboard port's loopback, 16 the keyboard, 32 the RX50 controller, 64 the communications port.

## Sources

The *DECmate II Specification* of January 1983, and the boot rom, which wins where they differ: the specification's section 4.3 has the keyboard's two device codes the other way round, and calls the bit that blanks the screen an enable. Charles Lasner's reconstruction of the rom's source, for a slightly different revision, explains what it does.

`cargo test --release -- --ignored pdp8_decmate` boots the real rom and looks for the name on the screen (`docs/testing.md`).
