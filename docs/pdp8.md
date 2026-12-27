# PDP-8/E

## Sources

The **PDP-8/E is not a port**: the core is written from DEC's description of the instruction set and held to DEC's own MAINDEC diagnostics (see [testing.md](testing.md)). The arithmetic element is from the *Small Computer Handbook* of 1973 (chapter 5), volume 2 of the *PDP-8/E Maintenance Manual* and the *KE8/I* manual. Bob Supnik's simh PDP-8 was a cross-check, not a base, and the two places the core takes something from it that no handbook states are named where they are used.

## The machine

**`pdp8` is a DEC PDP-8/E, put together from its settings** (`src/system/pdp8.rs`, `src/dev/pdp8.rs`, `src/cpu/pdp8.rs`): the KK8-E processor with the KM8-E memory extension and time-share control (or [an 8/I's](#the-8is-processor), or [a 6120](#the-6120)), core in 4K fields (`memory = 4k` to `32k`, all eight by default), the KL8-E console teletype at device codes 03 and 04, and the PC8-E high-speed reader and punch at 01 and 02 unless a config file leaves them out (`pc8e = off`).

A device is a `Device8` — the device codes it answers to, the IOTs addressed to them, time passing, and whether it wants an interrupt — and the machine keeps the ones it was built with in a table by device code and knows nothing else about them; two devices wanting one code is refused when the second is attached, by name (`device code 03 is the console teletype (KL8-E), and ... wants it too`), which on the backplane was two boards driving one line.

The RK8-E disk control with its four RK05 drives is at device 74 (`src/dev/rk8e.rs`, `rk8e = off` to leave it out): a pack is 6,496 blocks of 256 words, its image those words in block order as sixteen bits low byte first, which is simh's layout and what circulates, and it may stop short of the last block, what is past its end reading as zeros and a write there lengthening the file. Writes go through to the image; a file that cannot be written is a write-locked pack. `rk0` to `rk3` are the packs (`-r` drive 0's, each `--disk` the next drive's), and the debug port's `disk N PATH`, `eject N` and `savedisk N PATH` change and keep them.

The control is written against simh's `pdp8_rk.c`, there being no RK8-E manual at hand, and its module doc says what is taken from where; one thing is this model's own, that a transfer's words move when it is started and the done flag follows after the seek and half a revolution (10 ms to the next cylinder, 85 across the pack, 1,500 rpm), so a bootstrap waiting in `JMP .` for the block to land on it finds it there.

**There is no rom, and by default the machine boots OS/8**: the factory keys in the RK8-E's two-word bootstrap at 30 (`DLAG`, then a jump to itself) and starts there, which reads block 0 of drive 0 over it — `disks/pdp8-os8.rk05`, OS/8 V3D as the PiDP-8/I software project builds it, from `tools/fetch-roms.py`. At OS/8's dot, `DIR` lists files, `R BASIC` is BASIC, `EXE PROG.FT` compiles, loads and runs a FORTRAN IV program, and `R FRTS` then `ADVENT` and Escape is Adventure.

`pdp8-bin` is the other way in, the operator's paper tape: the operator toggled in the RIM loader, read the binary loader with it, and that loader read everything else, and the factory stands in for all of it. `reader = FILE` is a tape in the high-speed reader for the program to read; the debug port's `tape 0` threads one and `savetape` tears off what the punch punched.

The console sends as a Model 33 does, capitals with the eighth bit set, a key waiting in the host's queue while the last has not been read, ten a second (`vt100` and `baud`, below, change that); the reader takes 300 frames a second and stops, raising no flag, at the end of its tape.

**`--fast-io` makes the reader, the punch and the disk instant and the console line 9,600 baud**, not instant, with keys at thirty a second: FORTRAN IV's run-time system takes keys and prints by interrupt, keeps one key of type-ahead and was written for a printer flag that rises some while after the character, and with an instant printer or an unpaced keyboard it loses all of a typed line but its end — ADVENT is the test.

**Everything about it is octal**, as everything written about the machine is: the debug port, the console and a config file's commands read and show addresses and values in the machine's radix (`Cpu::addressing`'s `radix`, `Radix::Octal` here and hex everywhere else; `0x` and `0o` say otherwise on any machine), so `break 200`, `set SR 7777` and `PC=00200` mean what a listing means, the program counter shown with its field as its fifth digit. A word is two bus bytes, high first, at twice its fifteen-bit address, so `mem` takes byte addresses and `memw` words, as on the 703.

Time is tenths of a microsecond, DEC's own unit: a fetch 1.2 us, a defer 1.2 (1.4 through an autoindex register) and an execute 1.4, so the registry's clock is 10 MHz. A `HLT` leaves the program counter past it, and with a console or a debug port the machine halts there for `run` to continue, as CONT did.

Not there yet: a clock, DECtape, the RX8-E floppies, and the RF08 and the extra terminals TSS/8 wants.

## The extended arithmetic element

**`eae = on`** (`pdp8-eae`) fits the KE8-E: multiply, divide, normalize and the long shifts, as codes in operate group 3 (`Cpu8::with_eae`, `arithmetic` in `cpu/pdp8.rs`). It is off by default, as it was an option on the machine, and without it those codes do nothing, the MQ register's own transfers being the 8/E processor's. OS/8's FORTRAN IV run-time system looks for it and uses it, in mode B on an 8/E; BASIC as the stock pack has it does not.

- **Mode A** is the KE8/I's set, which the machine starts in: `MUY`, `DVI`, `SHL`, `ASR`, `LSR` and `SCL` take the next word as their operand, a shift goes one place more than its count, and `SCA` can go with another code.
- **Mode B** is the 8/E's own, entered by `SWAB` (7431) and left by `SWBA` (7447), `CAF` or CLEAR. `MUY` and `DVI` take the address of their operand, in the data field and through the autoindex registers; a shift's count is exact, and a right one leaves the last bit out in the greater-than flag; 7403 loads the step counter from the accumulator; and there are 24-bit operations on the accumulator and MQ register, `DAD`, `DST`, `DPIC`, `DCM`, `DPSZ` and `SAM`, a pair in memory being low half first.
- The step counter is `SC` in the debugger and mode B is `MB`, on a machine that has the element.

The disassembler cannot know the mode or whether the element is there: it names 7403 `SCL`, and shows an operand as the next line.

**With `cpu = 8i` it is the KE8/I**, mode A alone, at that machine's times. The MQ register comes with it, and the panel's step counter lamps with either.

A multiply or divide on the 8/I takes 6.0 or 6.5 us here, the middle of the range DEC gives.

## The 8/I's processor

**`cpu = 8i`** (`pdp8-8i`) puts the PDP-8/I's processor in the machine in place of the 8/E's (`cpu::pdp8::Model`), with the MC8/I memory extension and KT8/I time-sharing option, which program as the KM8-E does. **Only the processor changes**: the console, reader, punch and disk control stay the 8/E's, `KCF` and `KIE` included, so the machine is one DEC never sold. OS/8 with its BASIC, FORTRAN IV and Adventure runs on either.

What the 8/I does otherwise:

- There is no `BSW`: the rotate-twice bit with neither rotate does nothing. Both rotates at once give the AND of what each would have.
- The MQ register belongs to the KE8/I arithmetic element (`eae`, above), and without that `MQL`, `MQA` and `SWP` do nothing. `CLA` in the same group still clears the accumulator.
- Of the processor's IOTs there are only `ION` and `IOF`, the instruction's last two bits, `ION` winning if both are set: no `SKON`, `SRQ`, `GTF`, `RTF`, `SGT` or `CAF`.
- Every memory cycle is 1.5 us, an operate or a processor or memory extension IOT is one cycle, and a device's IOT is 4.25 us (4.3 here, time being counted in tenths).

The sources are DEC's *PDP-8/I Maintenance Manual* (Table 5-14 for what gates each part of an operate), *Instruction List* (F-816, the times) and *KT8/I Functional Description*, and Table 2-1 of the 1973 *Small Computer Handbook*, which lists what the 8/E's new instructions did on earlier machines. What the two rotates make together is not from DEC, which calls it "predictable but undocumented", but from Douglas Jones's survey of the models.

## The 6120

**`cpu = 6120`** (`pdp8-6120`) puts the CMOS PDP-8 of the DECmates in the machine, at 8 MHz (`Model::Hd6120`, its own part in `src/cpu/pdp8/hd6120.rs`). Again only the processor changes, so this is not a DECmate: that machine's console, screen and disks are other devices. OS/8 and what is on its pack run on it.

What it does otherwise than the 8/E:

- `R3L` (7014) turns the accumulator three places left, the link left alone.
- There are two stacks, `SP1` and `SP2` in the debugger, each pointer the address the next push goes to: `PPC1` (6205) and `PAC1` (6215) push the address of the second word on and the accumulator, `RTN1` (6225) and `POP1` (6235) take them back, `LSP1` (6217) and `RSP1` (6207) load and read the pointer, with 6245, 6255, 6265, 6275, 6237 and 6227 for the second. They are in field 0. A `RTN` takes a waiting `CIF`'s field, as a jump does.
- `GTF` always has the interrupt enable's bit set, and `RTF` takes the enable from that bit and leaves the accumulator clear. `RDF`, `RIF` and `RIB` replace the accumulator's field bits where the 8/E ORs into them.
- `WSR` (6246) loads the switch register.
- There is no user mode and no arithmetic element (`eae = on` is refused).
- Times are counted in minor cycles of 250 ns, most instructions taking six to nine.

**Its second memory is control panel memory**, 32K that only a panel program sees, and `panelmem = FILE`, a BIN tape, fits it and loads it. It is words 100000 to 177777 on the bus, to the debugger too, where the DECmate II has it. The chip leaves main memory's program for the one there, at 7777, with the program counter saved in panel location 0, for any of:

- power-on and the restart, which is so where a machine with `panelmem` starts, whatever `boot` keyed in; the panel program is to start that;
- `HLT`, which does not halt the emulator then;
- `PR0` to `PR3` (6206, 6216, 6226, 6236), a program's calls on it;
- the chip's request line, which nothing in the machine drives.

There, `PRS` (6000) reads which it was, `PGO` (6003) clears the halt flag, `PEX` (6004) has the next jump go back, and `SPD` and `CPD` (6276, 6266) say whether indirect operands are panel memory's or main memory's. Interrupts wait. A panel program that leaves with the halt flag set gets one instruction of main memory's and then control again, which is how it single-steps. The debugger has the state as `CP` (in panel mode), `PD` (panel data), `FZ` (field forced to zero until a jump), `PEX` and `PF` (the request flags), and the program counter shows a sixth digit.

**Without `panelmem`** there is nothing to trap to: `HLT` halts as on the other models and a panel request does nothing.

The sources are DEC's *6120 Purchase Specification* and Harris's *HD-6120* data sheet. Harris's cycle counts are used where the two differ, the *DECmate II Specification* having the same. Two times are this model's own: entering panel mode takes an interrupt's four minor cycles, neither saying, and a device's IOT is nine whether or not it is read from, which makes it ten on the chip.

## The PDP-8/I's panel

Adding a `panel` token (`pdp8-panel`, `pdp8-bin-panel`) opens a front panel in an SDL window (`src/console/panel8i.rs`, `PanelView8i` drawing on any `Surface`), the console staying on the terminal. **It is the PDP-8/I's panel, by default on the PDP-8/E**, because it shows every register at once where the 8/E's own console (`panel8e`, next) has one row of lamps behind a selector knob; `pdp8-8i-panel` puts the 8/I's processor under it, and the multiplier quotient's lamps then stay dark unless `eae` is on. The layout and colors are off photographs, and what each lamp and key does is Table 3-1 of the *PDP-8/I Maintenance Manual* (DEC-8I-HR1A-D).

The lamps are the data and instruction fields, the program counter, the memory address, the memory buffer, the link and accumulator, the step counter and the multiplier quotient, and in the box at the right the instruction, the major state, ION, PAUSE and RUN.

The core charges every memory cycle to them (`Cpu8::attach_panel`, batched and flushed every 256 cycles, the charge out of line so a run with no panel pays only a test), a device's IOT charging a second one with PAUSE, and each is a filament showing its share of the last frame's cycles through the thermal lag the 703's lamps have (`lamps::LampFilter`). Halted, the memory address and buffer are the last cycle's, not the next instruction's, which is the program counter's to show. WORD COUNT, CURRENT ADDRESS and BREAK never light, a disk transfer's words moving all at once, and the step counter only on a machine with `eae`.

The switches are down for a one: three for each field, the twelve of the switch register, which `OSR` reads and `set SR` moves, and the keys.

START is the core's reset (accumulator, link and flags cleared, the bus initialized) and then RUN; LOAD ADD puts the switch register in the program counter and the field switches in the fields (`PanelCommand::LoadAddress`); EXAM and DEP show or write the word at the program counter and step it on, leaving the address and word on the lamps (the 703's `Display` and `Enter`); these and CONT act only on a halted machine. SING STEP and SING INST stay where they are put: either down stops the machine, and START and CONT then do one instruction, SING STEP's single memory cycle being a step the core does not have. They are the view's alone, so the debug port's `run` runs on whatever they say. PANEL LOCK (click it) turns off all but the switch register; POWER is drawn and does nothing.

A panel machine starts halted and asks for real time, as the others do: press CONT or START, and OS/8 boots with the lamps a blur.

## The 8/E's console

`panel8e` (`pdp8-panel8e`) opens the 8/E's own programmer's console the same way (`src/console/panel8e.rs`, `PanelView8e`), and both tokens open both, two views of one set of lamps and switches (`Pdp8Panel`). It has the three lamps of extended memory address and the twelve of memory address across the top, and under them a row of twelve that the selector gives to STATE, STATUS, AC, MD, MQ or BUS (click a name in the column at the left, or the row's legend to step round) with the RUN lamp beside it, then the switch register and the keys ADDR LOAD, EXTD ADDR LOAD (switch register bits 6-8 and 9-11 to the instruction and data fields), CLEAR (the core's reset), CONT, EXAM, HALT, SING STEP and DEP. The layout is the console's; the colors and lettering are invented, and its lamps take the eye's square root with no filament lag.

Halted, its address lamps show where the next instruction is, or what EXAM or DEP last showed. HALT and SING STEP were toggles that stayed where they were put and here each is a key, SING STEP doing one instruction; the key switch and SW are not drawn. `configs/pdp8-panel-8i.cfg` and `configs/pdp8-panel-8e.cfg` are OS/8 under each.

## VT100 and baud rate

`vt100` (`pdp8-vt100`, `pdp8-panel-vt100`) puts the PDP-8's console on the Altairs' VT100 window (described in [altair.md](altair.md)), with CAPS LOCK down, since OS/8 takes capitals; the KL8-E then folds nothing itself, so the terminal's answers to the guest go back as sent. The stock pack's OS/8 is set for a screen (`SET TTY SCOPE`), so a rubout erases on it. A VT52 was the more usual terminal, and the window does not take its codes.

**`baud`** is the line's rate, `110`, `300`, `1200`, `2400`, `4800` or `9600` (a token as well, `pdp8-300`), and `auto` by default: 110 for the teletype and 9,600 for the VT100. Keys come at the line's rate and no faster than thirty a second. A rate that is named outranks `--fast-io`, which is a slow terminal over an instant disk. `configs/pdp8-vt100.cfg` is OS/8 on it beside the 8/I's panel.
