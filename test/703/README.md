# Raytheon 703 period software

Transcribing the 1968 Raytheon 700-series program listings off microfilm and
running them on the emulator in this tree. This file is the index and the
to-do list; the detail is in the documents it points at.

## The documents

| file | what it is |
|---|---|
| `TRANSCRIBING.md` | the method, and the brief handed to each transcribing agent. **Read this first** before transcribing anything. |
| `WRITING.md` | how to write a program for the machine with `asm703.py`: the idioms the guests here are built from, and the mistakes the machine makes easy. |
| `XRAY-STATUS.md` | X-RAY EXEC - BASIC (DN 390779). Transcribed, re-assembles to the printed object exactly, runs, answers commands. |
| `LOADER-STATUS.md` | Relocating Loader - Basic (DN 390682C). Transcribed, and re-assembles to the printed object exactly. |

The Initial Loader and the Symbolic Program Editor are covered here.

## The tools

    ../../tools/scanstrip.sh         cut a 600 dpi page into readable bands
    ../../tools/split-transcript.sh  master transcript -> per-page files + header.txt
    ../../tools/sync-transcript.sh   the per-page files back into the master
    ../../tools/xraylist.py          transcript -> source, object, core image
    ../../tools/asm703.py            a SYM II assembler, enough to rebuild the decks
    ../../tools/reload703.py         a reference loader for the relocatable object text asm703.py --object writes
    ../../tools/tape703.py           a Raytheon absolute paper tape -> what is on it, and a core image

The **master transcripts are the source of everything** and live here:

    listings/390779_XRAY_listing.txt              X-RAY EXEC - BASIC
    listings/390682C_RelocatingLoader_listing.txt Relocating Loader - Basic
    listings/393260_InitialLoader_listing.txt     Loader, Initial - Paper Tape Version
    listings/390941E_SymbolicEditor_listing.txt   Symbolic Program Editor - Basic

They are hand transcriptions of Raytheon program listings of 1968 to 1970, made
from the scans in `~/dropbox/tech_docs/computers/ray703/70x/`, which is where
the PDFs stay -- they are large and they are the only thing here that cannot be
regenerated. Everything else can: the split/sync pair round-trips the 1968 masters
byte-exactly, header included, and `xraylist.py` reads a master directly, so
the per-page working files are scratch and may be deleted freely.

The guests in this directory are *new* software written for the machine
rather than transcriptions: `demo.asm`, the interrupt-driven echo the
end-to-end test drives; `bcore.asm`, a Tiny BASIC interpreter running on
the hardware multiply/divide option, with `basic.asm` the wrapper that
makes it a standalone machine (and `../../rex/brex.asm` the one that makes
it a module under REX); the same interpreter with floating point, whose
wrapper is `fbasic.asm` and whose arithmetic is Raytheon's (`mlib.asm`,
with `fpbas.asm` around it to read and print numbers); `btty.asm`, the
teletype driver of both standalone BASICs; `disc.asm`, the 74601 disc
exerciser;
`boot.asm`, the one-sector program the controller's LOAD button reads;
and `tape.asm`, the image the PTB bootstrap loads off paper tape.
`docs/testing.md` describes the harness each of them runs under.
REX, the executive that puts the same interpreter aboard as a task, is its
own project under `../../rex/`.

## Running the period software

    make -C test ray703-listings          # -> roms/703/xray.bin, listings/loader.bin
    ./target/debug/emu -s ray703 -r roms/703/xray.bin

**Type a LINE FEED before every command and a RETURN after it.** That is
Ctrl-J, then the directive, then Return. It is not a quirk of the emulator: the
documentation says "all directives must be preceded by a line feed and followed
by a carriage return", because the driver's record format opens each record on
a line feed and closes it on a carriage return. Without the leading Ctrl-J
X-RAY reads your characters and discards every one of them, which looks exactly
like a machine that is ignoring you.

    <Ctrl-J>D 0040,0050<Return>

    0040  0080  1266  0080  1065  0080  1083  0080  101C
    0048  2801  2801  2801  2801  2801  2801  2801  2801
    0050  0080  11F3  2801  2801  03B9  0000  0080  12DF

That is X-RAY's own system jump table, by the way -- `UNM` then a `JMP` per
entry, and the relocating loader's opening equates name the same addresses.

Things worth knowing at the console:

- **Directives are two characters.** Dump is `D` plus its space, so `D 300,310`
  is really `D␣` with one argument. `D 40 50` with a space instead of a comma
  parses as something else entirely and prints one unexplained line.
- **All arguments are hexadecimal**, leading zeroes optional, and only the last
  four hex digits of an argument are used.
- **RUBOUT takes back a character and the left arrow (`_`) the whole line**; the
  line then starts over with its own line feed.
- **A wrong directive gets you `??`** and X-RAY asks for another line.
- **Ctrl-D exits** the emulator.
- Output is paced by an interrupt per character, so a long dump takes a moment
  to appear. Wait for it rather than assuming it hung.

The directives, from the front matter of the PDF; `make -C test
ray703-xray-test` drives every one. An address is a word's.

| directive | what it does |
|---|---|
| `D a,b` | dump `a` to `b` inclusive, whole lines of eight |
| `H a,n,n,...` | store words from `a` on; `a` of 8000 or more goes on behind the last `H`. The line is at most 54 characters |
| `BBa,n,c` | store `n` in `c` words from `a` |
| `P a,b` | punch `a` up to but not including `b` as an absolute tape without a check word |
| `AL` | load an absolute tape |
| `T a` | start at `a`; with no address, at whatever RBEG (55) holds |
| `DAxxxxxxxx` | eight characters into the date, 5D-60 |
| `IDxxxxxxxx` | eight characters into the program's name, 61-64 |
| `IOa,b` | unit `a` to the device of unit `b`; nothing in this build, which has only the teletype |
| `IL`, `CL`, `ET` | the relocating loader's, below: with no loader in core they jump into nothing |

Nothing stops `H` and `BB` from writing over X-RAY, which is at 18-3B9; the
manual's own example of `BB`, 300 for 100 words, does. A program dumps core
with `JSX 56` and two words, the addresses.

**`P` halts before it punches**, for the teletype's punch to be switched on.
At the debug port, or the emulator's own console on Ctrl-]:

    ttypunch on
    run                             # and when X-RAY is back at its prompt
    ttypunch off prog.tape

## Loading a program under X-RAY

    make -C test ray703-xray-test

The relocating loader is a program for X-RAY: it calls X-RAY's `DOIO` and
`STAT` at `44` and `46`, and X-RAY's `IL`, `CL` and `ET` enter it through the
three jumps at the top of the word page, `7FD`-`7FF`. A session, with the
tapes going through the teletype's own reader:

    python3 tools/asm703.py prog.asm --object prog.obj
    python3 tools/reload703.py prog.obj --punch prog.tape
    ./target/debug/emu -s ray703 -r roms/703/xray.bin --debug /tmp/emu.sock

- `AL` reads the loader's tape, `roms/703/loader.tape`, and **halts** when it
  is in, for the operator to stop the reader; `run` at the debug port goes on.
- `IL` clears the storage map and loads modules into 800-FFF; `CL` loads more
  behind them and fills the references between them.
- `ET` prints each name and its address, a left arrow behind one not yet
  defined.
- `T` and a space runs the program, or prints the undefined names and `MS` and
  halts; `run` then goes back to X-RAY. A program ends with a jump to 40, and
  `T` and a space runs it again.

**Type the directive first and start the tape after it**, `tape 1 FILE` at
the debug port: while a tape is running the teletype sends its frames instead
of the keyboard's, and X-RAY at its prompt reads them as typing. A file with
nothing in it stops the reader.

The loader reads ahead. By the time it has a module's END it has asked for
one more record, which it waits for and drops, so a tape carries a BELL (`87`)
behind every module for it to take and one more that is the end of file.
Raytheon's math library tape is punched that way and `--punch` writes the
same. An END address of zero means none, so a program of `asm703.py`'s cannot
start at its own word 0; SYM I sets the address's top bit, and one of its can.

The 1968 loader takes the math library off the museum's tape too, all
twenty-seven modules, and the 1,505 words and seventy-three names it makes of
them are the ones `reload703.py` does. That tape is not in this repository, so
the harness, `../run_ray703_xray_test.py`, links two modules of its own.

## X-RAY's I/O services

A program calls X-RAY's I/O monitor through words 42 (`OPEN`), 44 (`DOIO`), 46
(`STAT`) and 50 (`WEOF`), a page selection in front of each. The I/O Monitor
document (DN 391476, October 1968) describes the calls and the eight-word
table, the FIOT, that each takes, and its appendix B has a sample program that
runs here as printed. It describes the larger standard monitor of eight months
later, and X-RAY's own, held to its listing, differs:

- **An end action goes back by ACR.** Its address is in FIOT word 6 and it is
  entered with the return address in ACR (card 1350), not in the index as the
  document has it: `STW` it on entry, `LDX` it and `JMP *0`. Going back on the
  index starts the end action over. `OPEN` leaves word 6 alone, so an end
  action stays until the program clears it.
- **`DOIO` returns to an end action** that starts the next request on the same
  device, where the document has it leave the end action.
- **The dummy unit** (12, what the unassigned units and any unknown number
  become) finishes at once with status 0. It leaves through the argument word,
  which as an instruction does no more than change ACR or the index, and it
  disables level 0: a line the teletype is printing stops, and its table stays
  busy.
- **A second table's request waits for the device, if it has one argument.**
  `DOIO FIOT,BUF,WC` for a teletype still printing from another table goes
  wrong: the driver goes back to try again (cards 663-665) with the return
  already moved past the optional arguments (591-594), takes the word count
  for the table and writes over the words behind it. A `STAT` on the first
  table avoids it, or `OPEN` with the buffer and count and a `DOIO` of the
  table alone.
- **The teletype has no error status**, so `STAT`'s error return is never
  taken for it. A file mark, the BELL `WEOF` writes, is status 0010, which is
  not an error.

`../run_ray703_xray_test.py` runs these services and the sample program; the
two failures, the dummy unit's and the second table's, it leaves out.

## Raytheon's diagnostics

    tools/fetch-roms.py                  # the tapes, into roms/703/diag
    make -C test ray703-diag-test

Ten of the 1970 diagnostic tapes the University of Stuttgart's computer
museum read off its 704 run here, and the machine passes them: the eight
instruction diagnostics, BRAINWASH IV for memory and the teletype test.
One of them, the second instruction composite, is run with a word of the
tape changed. `../run_ray703_diag_test.py` says which and why, how each
tape is run, and what its SENSE switches were read to mean, since no
operating instructions came with them.

To watch one, make a core image of it and set the switches from the debug
port -- `e` is switches 1, 2 and 3 up, which in the instruction diagnostics
halts on an error, prints it, and prints each group's name as it passes:

    tools/tape703.py roms/703/diag/390389C.bin -o /tmp/adder.core --start 80
    ./target/debug/emu -s ray703 -r /tmp/adder.core --debug /tmp/emu.sock --halt
    tools/emudbg.py /tmp/emu.sock -c 'set SS e' -c run     # from another terminal

The teletype test (start at 40) prints the quick brown fox with switch 1 up,
its typebox rippled with switch 0, and a line of whatever key is typed with
switch 2. The primary instruction diagnostic, 390392C, first checks the
switches themselves: all up and RUN to its first halt, all down and RUN to
its second, then the options.

The eleventh, 390444B, is the paper tape punch and reader test, and wants
X-RAY under it:

    make -C test ray703-punch-test

It punches the 256 frames 00 to FF, halts for the tape to be moved to the
reader and compares what comes back. It passes on the teletype's own punch and
reader, which X-RAY as listed gives it, and on the high speed ones, under an
X-RAY assembled from the same cards with `NPCH` and `NPTR` set to `YES`.
`../run_ray703_punch_test.py` has the session.

## The initial loader

    make -C test ray703-initload-test

`INITLOAD` (DN 393260, March 1969) is 128 words that go on the front of an
absolute tape and load it. The operator keys twelve words in at 7F, sets the
program counter to 80 and presses RUN:

    7F  1081 03U9 02U0 0AC1 0820 1081 02UD 3800 0501 0402 0130 107F

with `E` for `U` to read the teletype's reader and `D` the high speed one. Those
read the tape into word 0 up, from the first frame that is not blank, until the
last word of INITLOAD lands on 7F and turns their loop into a jump to it. It
then reads what is behind it: a record of an origin and a record of words with
their check word, as often as they come, and after a file mark a record of where
to start. It stops at 2A for a check word that is wrong, for a record of more
than a word where it wants one, and for a second file mark; RUN goes on.

That makes its listing the definition of the absolute tape format
(`../../tools/tape703.py`). The museum has its tape too, `393260A.bin`, the
listing's 128 words behind blank leader with no header at all; put on the front
of any of the museum's tapes that has a start record, it loads the whole of it.
On the relocating loader's, `390682C.bin`, which has no check word, it halts, as
its document says of tapes punched by Trace/Debug.

It is one program for both readers. `SELECT` asks the high speed reader for its
status, and if bit 0 is clear changes its own instructions to the teletype's.
That is one of the two programs that say what the bit means; X-RAY's driver is
the other (`docs/ray703.md`).

## The program editor

    tools/fetch-roms.py                  # the tape, into roms/703/tapes
    make -C test ray703-edit-test

The Symbolic Program Editor (DN 390941, `SYMED_B.bin`) makes a changed copy of a
source tape. It runs under X-RAY: `AL` loads it, `ET` starts it and it says
`BE`. Every line typed opens with a line feed and closes with a return, as
X-RAY's do.

| directive | what it does |
|---|---|
| `+m` and cards | put the cards in after line `m`; `+0` is before the first |
| `+m,n` | take lines `m` to `n` out |
| `+m,n` and cards | put the cards in their place |
| `+E` | read the source, make the changes and punch the result |
| `+X` | back to X-RAY |

`m` and `n` are the old tape's line numbers throughout. A card is at most 54
characters and may not open with a plus; a directive is over at its first blank.
What it cannot take it answers `Q?`, and forgets what was typed back to and
including the last directive.

It reads the source up to its `END` card from the principal input unit and
punches on the binary output unit, both the teletype under X-RAY as listed. Then
it has to stop for the operator, which it does by blinking the accumulator: a 2
to switch the punch on, a 3 to switch it off, and clearing the accumulator goes
on. At the debug port, after `+E`:

    tape 1 old.tape                 # the source, in the teletype's reader
    halt                            # when AC is blinking a 2
    ttypunch on
    set AC 0
    run
    halt                            # and when it is blinking a 3
    ttypunch off new.tape
    set AC 0
    run

The source tape is SYM I/PREP's: a card between a line feed and a carriage
return, three nulls, its number and a blank. `../run_ray703_edit_test.py` makes
one, and has the session.

The tape is rev. B. The document's listing is rev. E, of 15 June 1970, the same
program with cassettes and high speed paper tape seen to. It is assembled into
80-48D, where X-RAY is, for a monitor that keeps to words 0-7F: it looks for its
I/O entries at 42 to 50, for a byte to a unit from word 0, for the end of core
at 5A and for the way out at 40. The Paper Tape I/O System below has all of
those, and the editor runs under it:

    python3 tools/xraylist.py test/703/listings/390941E_SymbolicEditor_listing.txt --tape editor.tape

Under PTIOS assign `2:R`, `4:R` and `5:P` and load that tape with `AL`; it starts
by itself. Two things to know of it:

- PTIOS does not look at the special format bit in a file table, which is how
  the editor punches a card's number between two records. On the teletype the
  numbers come out as records of their own, and a second edit would take them
  for cards; on the high speed punch the editor leaves them out.
- On the high speed punch the last card is punched again behind the file mark,
  where a reader never gets to. The editor means to clear its buffer for a blank
  trailer there, and looks for device `D`, the reader, where the punch is `C`
  (cards 466-469).

## FORTRAN and the math library

    tools/fetch-roms.py                  # the tapes, into roms/703/tapes
    make -C test ray703-fortran-test
    make -C test ray703-math-test

Four more of the museum's tapes. `PTIOS.bin` is the Paper Tape I/O System
its site ran in place of X-RAY: 128 words that sit in words 0-7F with the
executive's I/O entry at 44 and an absolute loader at 78, and drive the
teletype, the high speed reader and the punch by asking each one's status
word, with no interrupt. `393295B.bin` and `394002B.bin` are Conversational
FORTRAN for a 4K machine, the compiler and the run-time library that is
loaded over it; `392325.bin` is the math library, as relocatable text.

A program under PTIOS does its input and output by `JSX X'44'` with the address of
a file table behind it: the buffer, the address of the count in words, the unit
and the function (`X'5E'` writes to unit 5, `X'69'` reads unit 6), and two words
that get the status and the byte address where the transfer ended. `JSX X'50'`
writes a file mark, which reads as status `X'10'`, and `JMP X'40'` goes to the
loader. `disasm/ptios.asm` has the rest. What to know, all seen in runs:

- `X'8D'` ends a line whatever the count, and a byte of `X'80'` to `X'8C'` in one
  begins the transfer again: a line written with a line feed in it is written for
  ever.
- With the top bit set on the count's address a record carries its own count and
  any bytes. In reading, the tape's count is the one used, whatever the size of
  the buffer.

`../run_ray703_fortran_test.py` is the reference for the session: PTIOS
started at 80, its units assigned (`4:R` is the loader's tape to the reader,
`2:R` the compiler's source, `n:P` a unit to the punch, `n:T` to the
teletype; it answers `OK`, and `SAY IT AGAIN` to what it cannot take),
`AL` for the loader, then `G` to the compiler, `E` back to the loader for
the library, and `G` to run. Unit 13 is the teletype already. Every line
typed at PTIOS or a program under it opens with a line feed and closes with
a carriage return, as at X-RAY. `-s ray703` boots PTIOS's tape as it is,
and the tape window threads the tapes and tears off the punch's; with
`2:T` the compiler reads its source from the keyboard, unechoed, a line at
a time to `END`:

    ./target/debug/emu -s ray703-tty-tape -r roms/703/tapes/PTIOS.bin

or with a debug port, whose `tape 0 FILE` threads a tape through the high
speed reader, `tape 1 FILE` through the teletype's, and `savetape FILE`
tears off what the punch has punched:

    ./target/debug/emu -s ray703 -r roms/703/tapes/PTIOS.bin --debug /tmp/emu.sock
    tools/emudbg.py /tmp/emu.sock -c 'tape 0 roms/703/tapes/393295B.bin'   # from another terminal

At the compiler, `G` compiles from unit 2 and `P` (PREP) takes statements from
the keyboard, checks each one as it comes and at `END` punches the good ones on
unit 5. A `C` behind either allows continuation cards, a character in column 6;
`END` then needs one more card behind it that is no comment. An `L` at the end
lists the source, until SENSE 0 goes up. Without a listing the first ten errors
come at `END`, each with its card's number. `B` punches the compiled program on
unit 5, `I` starts afresh, `E` goes to the loader. A subroutine is compiled with
its own `G`, before or after the main program.

The errors: `ID` a name is wanted; `NA` it cannot be assigned to, or is no
array; `ML`, `MR` a `(` or a `)` missing; `MC` a comma missing, or dimensions in a
`SUBROUTINE` card; `OP` an operator is wanted; `TR` something behind the
statement's end; `SL` a label is wanted, or is over 32767; `DD` defined twice;
`CN` a constant too big, or not one; `NI` not an integer; `MX` integer and real
in one operation; `DS` an array of 16384 words or more; `CM` a second `COMMON`;
`LL` `LOCAT`'s form or address; `RT` `RETURN` in a main program; `SZ` no room;
and at `END`, `DN` a `DO` left open and `LA` a label not defined, with its number.

What to know before writing for it, all of it seen in runs:

- `-X**2` is `(-X)**2`, and `**` groups from the left. `^` will do for it.
- `DO 10 I=1,K*2` goes wrong if a statement inside needs a temporary: the limit
  is kept in the same one. Compute it into a variable first.
- An array cannot be an argument by its name (`ML`); pass `A(1)`.
- `LOCAT A(5),X'1800'` puts an array at an address above `X'C1C'`, and the code
  below it, so it has to come before anything executable.
- `DIMENSION` has to come before the name is used, or it writes over the symbol
  behind it.
- There is no `FUNCTION`. A real needs its point (`1.E3`), `X=I` converts and
  `X=I+1.5` is `MX`, and an array has two dimensions at most.
- Not caught: a `)` too many at the end, an `IF` with two labels, the number and
  mode of a function's arguments.

The library interprets the program, and has commands of its own: `G` runs it,
`C` prints where it goes (`CALL`, `GO`, `IF`, `DO`, `**` at a `DO`'s end), `V` each value
stored in a variable, `B` both, `N` neither, and `E` goes to the loader. Each but `G`
and `E` asks for another. SENSE 3 up stops the program between two operations and
asks for a command once it is down again; `G` goes on.

It stops for these and asks for a command: `FD` the format is wrong; `FT` a real
for an `I`, or an integer for an `E` or `F`; `FW` a field too narrow, or a line over
132 characters; `FM` what was read is no number, or an integer over 32767; `MS`
no such function, or a `CALL` with the wrong number of arguments. `SO` and `SU` are a
subscript over its dimension and under 1: the first element is used and the
program goes on.

What to know of its formats and arithmetic, also seen in runs:

- The character behind a descriptor is passed over unread, so `(I3/I3)` is one
  line; write `(I3,/,I3)`. There are no groups in parentheses, and a list longer
  than the format repeats the last descriptor on the same line.
- `Ew.d` prints w-d-6 digits before the point, `F` cuts off and does not round,
  and a number has eight digits. An `I` too narrow loses the first digits, and one
  over six wide prints rubbish in front.
- Reading, the decimals of `Fw.d` are not used: put the point in the data. A blank
  behind the digits of a real is `FM`. `(FF)` reads numbers in free form, each up to a
  blank.
- Integers overflow without a word, and `5/0` is 0. A real divided by 0, or one too
  big, is 1.7E38; `SQRT` of a number below 0 is 0, `ALOG` of one 1.7E38, and `SIN` and
  `COS` are 0 from 8192 up. A real into an integer goes down: -3.7 is -4.
- `2**(-1)` is 0 until a real has been printed, and 2 after.
- A computed `GO TO` out of range takes the first label or the last.
- A `CALL` of a subroutine that was never compiled runs off into core.

The math library is not loaded by the machine: `tools/reload703.py --library`
places its twenty-seven modules on the host and fills the references between
them, and `../run_ray703_math_test.py` calls the result routine by routine.
Its module doc says which two routines the tape has at mismatched revisions
and how each is run.

## SYM I

    make -C test ray703-sym-test

`390470.BIN` is SYM I/PREP, Raytheon's one-pass assembler for a 4K machine
(7/10/70), and `PTIOS_SYM.bin` the SYM source of PTIOS. SYM I assembles the
source back into PTIOS's binary tape, frame for frame, the tape's last word
included -- a check word that no card of the listing shows, which SYM I
computes. It loads at 5B0-FF5, starts at 800, and brings its own
interrupt-driven driver for the teletype, the reader and the punch; its
symbol table grows down from 5AF.

At its `??` it reads a line feed and two characters, no carriage return:
`CH`, `CT` or `CK` takes the source from the high speed reader, the
teletype's reader or the keyboard, `CJ` or `CP` punches the object on the
high speed punch or the teletype's; `SA` assembles absolute and `S ` (a
space) relocatable. With `CK` a card is a line feed, the card and a carriage
return, `END` the last. It stops for the operator by rolling a code through the
accumulator's lamps until SENSE 3 goes up and comes down: 1 with the source
read and the listing next, 2 to ready the punch once the listing is done, 3
when it has punched. An error in a source off a reader is code FFF: the card
goes to the teletype with a letter in front and the assembly is lost. At the
keyboard the letter is printed and the card can be typed again.
`../run_ray703_sym_test.py` drives it and `disasm/sym1.asm` is its code, with
comments.

The letters: `L` no name where one should be, or `LIBR` not first; `P` an
expression that cannot be made out, or not of the kind wanted; `M` a number
too big; `B` a byte address where a word's is wanted; `V` no room, or a
program past its 2K page; `D` a name defined twice; `E` an `EQU` with no label
or of something not yet defined; `C` a condition without `=`, `<` or `>`.

SENSE 0 is the listing. SYM I assembles into core and lists afterwards,
walking what it made, one line per word, and tests SENSE 0 before each:
up, the listing stops there and the punch is wanted; down, it goes on. So
the operator can skip a listing or cut one short, at ten characters a
second worth having. With the source at the keyboard, SENSE 0 down also
has each card answered as it is typed, with its
address and word, `*` in front when it holds a forward reference
not yet resolved (`* 0100 87FF` for `LDW ONE` before `ONE` is defined; the
final listing has it as `0100 8102`). SENSE 1 and 2 and the external sense
line are tested nowhere in SYM I; SENSE 3 is the operator's continue.

`../../tools/asm703.py --sym1` assembles the same cards to the same tape,
frame for frame (`-a` punches it as SYM I does), and the harness requires
that too. What it took: SYM I's comment cards (`*`), its byte form of a
data word (`D /PYTECT+PYTECT-A`, the locations doubled and the constants
not), its NOP (0A00, `SRL 0`, where the 1968 listings' assembler has 0900 and the
1969 one's 0A10)
and the tape's check word, the image's byte sum folded once, which
`tape703.py` now checks on any absolute tape.

The I/O Monitor document (DN 391476) prints a sample program as SYM I listed
it, card by card and then whole, and SYM I prints the same here, but that the
document has the two references to `RWC` one too high (0846, with `RWC` at
0845 on the same page).

`S ` lists the program from word 0 and punches relocatable text for the 1968
loader, and the two work together: X-RAY's `IL` and `CL` load SYM I's tapes
off the teletype's reader and link them. A deck for it differs from an
absolute one:

- It has no `ORIG`. An operation SYM I does not know is a call of an external
  of that name -- `TOTL A,B` is a page selection, a `JSX` and two addresses --
  and in a relocatable deck `ORIG` is one. `LOAD NAME` declares an external
  for an ordinary instruction to refer to.
- `NTRY NAME` goes behind the label. In front of it SYM I calls the label a
  duplicate (`D`) and stops.
- `END START` sets the top bit of the start address, so a program can start
  at its word 0. `END` alone gives the loader none, and `T` needs an address.

The records at the end of a module are short, the last of its text and one for
its names and END, which the loader takes (cards 1592-1594) and
`tools/reload703.py` does too, `--dump` to read a tape and `--base` to place
one. SYM I punches one BELL behind a module; the end of a tape wants a second,
which is the operator's to add.

Some things a deck can run into, each seen in a run:

- `ORIG` counts only in an absolute program and only in front of every word.
  Anywhere else it too is a call of an external.
- An operation that is not in the table is assembled even in cards a
  condition passes over, and `END` in such cards ends nothing.
- A constant used in front of its `EQU` is taken for a label, so in a
  relocatable program the loader relocates it. Put the `EQU` first.
- `SMB` of the program's own label, in a relocatable program, gives the page
  counted from the program's start and marks it absolute, which is wrong once
  it is loaded past the first 1K. An external's or a constant's is right.
- A name used before it is defined stands alone: `LATER+1` is `P`, and so is any
  byte reference to `LATER`.
- `BYTE` takes two operands and drops any more.
- New names are refused (`V`) once the object is about 690 words, or 345
  relocatable, though it has room for twice that: a word address is held
  against a byte address.
- `RES 0` as the first card of a relocatable program spoils the tape.
- An undefined name on `END` is not flagged as a bad start; the tape gets FFFF.

`P` (PREP) checks each card as it comes and punches the ones without an error
as a source tape. `X` and `XH` put a bootstrap for the teletype's or the high
speed reader in words 0-A and halt.

Off the teletype's reader (`CT`) it assembles PTIOS as it does off the
high speed reader. Both readers keep their frame time under `--fast-io`,
which is what lets SYM I's driver disconnect behind a card's carriage
return before the next frame arrives; a frame on the next instruction would
raise the level first, and the driver's next read would take that pulse and
lose a card.

## Disassemblies

    make -C test ray703-disasm-test

`disasm/` holds PTIOS, SYM I and Conversational FORTRAN's compiler and
library as decks that assemble back to their tapes,
written by `../../tools/dis703.py` from the tape, traced runs and a notes
file; its README says how they are made and kept. All four have a name
and a line for every routine.

## Where things stand

The listings are transcribed in full, and the 1968 two reconcile against their
own trailers. The extractor takes every card: X-RAY's numbering runs 2..1862
unbroken, card 1 lost with the missing PAGE 1. X-RAY boots, takes a `D 0300,0310`
and prints a dump that matches its image byte for byte.

They re-assemble with zero mismatches, X-RAY to its **890 printed words**, the
relocating loader to its **596**, the initial loader to its **98** and the
editor to its **971** (`make -C test ray703-verify`). That is the strongest
statement available about a transcription: the source text and the object column
are independent readings of the same card, and an assembler that saw neither
agrees with both. The initial loader has a third, Raytheon's tape of it, which
is the same words. The same run holds each deck's symbols, and the address of
every reference to them, to the cross reference at the end of the listing: 278
symbols and 778 references in X-RAY, 175 and 579 in the relocating loader, all agreeing. The two later
listings' tables are names and values with no references, 31 for the initial
loader and 197 for the editor, and agree too.
Two of the relocating loader's references are on no card here, one each to `LOADER` and
`BASIC`: its lost card 1 named both.

The checks reach only the two thirds of X-RAY that was assembled. Its listing
prints untaken conditional bodies without object code, so several hundred words
of disk and mag-tape driver have nothing printed to check them against.

## What is still missing

Roughly in the order that unblocks the most.

### 1. Emulator gaps

- **The punches and the readers take their tapes from the debug port only**
  (`tape`, `savetape`, `ttypunch`); `ray703-ptb -r` is the one way onto the high speed
  reader from the command line.

### 2. More listings

The math library's documents (`MathFuncs_Sect1`, `MathSubs_Sect1` to `3`, 1968)
print each routine's listing; the library itself runs, off the museum's tape.
The I/O Monitor (DN 391476) is prose and documents the FIOT and the STAT call.
SYM II's own listing is not on Bitsavers and probably does not survive.

## Readings that rest on the film alone

Everything else in the transcripts is corroborated by object code, by the
cross reference, by re-assembly, or by the documentation. These are not:

- **Loader card 652's third digit** was inferred from its position between 651
  and 653, not read — the only character in that transcript that was supplied
  rather than seen. Everything else on the line is confirmed by object code.
- **Loader `GB1` (79A) and `HERRM` (7D6)** are single occurrences. The cross
  reference confirms their values, which is evidence about the address and not
  about the letters.
- **X-RAY's open readings** are listed in `XRAY-STATUS.md` under "Readings
  still open": `SIGR` on page 30
  and `S.LLIB`/`S.LLIR` on card 1565. None can affect the running image.

And one caution about method, learned expensively and worth repeating here:
**neither the code pages nor the cross reference is systematically right.**
Each has corrected the other. They are independent witnesses, not authorities.
