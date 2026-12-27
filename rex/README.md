# REX

REX -- Raytheon EXec -- is a small multitasking operating system for the
Raytheon 703, a 16-bit minicomputer from 1967 with 32K words of core. It is
new software written for an old machine, not a transcription of anything
Raytheon shipped. It boots off a disc platter and gives you:

- a shell on the console teletype, and on up to three more teletypes
- programs loaded off the disc, run in front of the prompt or behind it
- a filesystem, with the usual utilities: `DIR`, `TYPE`, `COPY`, `DEL` ...
- Tiny BASIC, with programs saved to disc, and one with floating point
- an assembler, for writing programs for it on it
- swapping, when more is loaded than core holds

Underneath is a round-robin scheduler, preemptive and cooperative at
once, ticking fifty times a second off Raytheon's Time-of-Day Clock.

This file is how to build it, boot it and use it. The rules for
changing it are in [AGENTS.md](AGENTS.md), and how it works inside in
`docs/`.

## Quick start

From the repository root. REX's own build needs only python3; the
emulator's prerequisites are in the [root README](../README.md).

```bash
cargo build                    # the emulator
make -C rex bootdisc           # rex/build/rex.img: the whole system on a platter
./target/debug/emu -s ray703-load -r rex/build/rex.img --fast-io
```

That presses the disc controller's LOAD button on the platter, and REX
comes up at its prompt. `HALT` shuts it down, and Ctrl-] then Ctrl-D
leaves the emulator at any time.

`--fast-io` makes the teletype instant. Without it the Model 33 prints at
its real ten characters a second, which is authentic and slow. Scheduling
runs in real machine time either way.

To see the whole installation -- front panel, disc rack and a teletype
window -- use `-s ray703-panel-tty-load` instead and press RUN.

Or let the launcher put the line together: bare `./target/debug/emu` on a
terminal opens a menu, and once the platter is built it is listed there
under the Raytheon 703's "boot disc via LOAD", beside the windows, the
serial ports and `--fast-io` to switch on.

REX also boots in a web browser, off the same platter: `make -C web serve`
from the repository root (the [root README](../README.md) has the steps).

## A first session

Return ends a line, and what is typed is folded to upper case. Backspace
is the teletype's RUBOUT: it takes back the last character of the line,
though a teletype cannot unprint it, so the paper still shows it.

```
REX 703 UP
TYPE HELP FOR THE COMMANDS
REX>  RUN HELLO
HELLO FROM WORD 18180
REX>  LOAD HELLO
JOB 1
REX>  START 1
REX>  HELLO FROM WORD 18180
STAT
UPTIME 5 SEC
IDLE 4 SEC
SWAPS 0 OUT 0 IN
JOB NM STATE TERM
0 SH RUN  T0
0 SW WAIT T0
1 HE SLP 63 T0
0 ID RUN  T0
REX>  BASIC
TINY BASIC UNDER REX

READY
10 FOR I=1 TO 5
READY
20 PRINT I, I*I
READY
30 NEXT I
READY
RUN
1       1
2       4
3       9
4       16
5       25
READY
SAVE SQ
READY

JOB 2 STOPPED
REX>  STAT
UPTIME 11 SEC
IDLE 10 SEC
SWAPS 0 OUT 0 IN
JOB NM STATE TERM
0 SH RUN  T0
0 SW WAIT T0
2 BA OFF  T0
0 ID RUN  T0
REX>  ATTACH 2
BYE
REX>  TYPE SQ.BA
10 FOR I=1 TO 5
20 PRINT I, I*I
30 NEXT I
REX>  HALT
REX 703 DOWN
```

`RUN` gives a program the console until it exits. `LOAD` loads it
stopped and says its job number, and `START` lets it run behind the
prompt, which is why the second `HELLO` prints after the prompt has come
back, and why `STAT` finds it as job 1, asleep (`SLP`) with 60 ticks to
go. `STAT` begins with how long REX has been up and how much of that the
machine was idle; the other lines are the shell, the swapper and the idle
task, each ending with its terminal (`T0` is the console). The Ctrl-Z typed at BASIC's `READY` prints nothing; it stops BASIC
and gives the shell the console, and `ATTACH` gives it back, BASIC
taking up where it was.

## The shell

| command | what it does |
|---|---|
| `HELP` or `?` | the commands, and where the programs are listed |
| `STAT` | the uptime and how much of it was idle, then every task: job number, name, state, how long a sleeper has left, what a waiter waits for, `CON` for one holding its terminal's console, `OUT` for one swapped to disc, and its terminal |
| `UPTIME` or `UP` | seconds since REX came up |
| `TIME` | the time of day, off the clock (`HH:MM:SS`) |
| `MEM` | free words in the pool, below word X'4000' and above it |
| `ECHO text` | print the rest of the line |
| `RUN name` | load the program `name.RX` and give it the console until it exits |
| `LOAD name` | load it stopped, and say its job number |
| `START name` | load it and run it behind the prompt |
| `START n` | let a stopped task run behind the prompt, by job number |
| `STOP n` | stop a task; one in front of a terminal's shell is stopped as Ctrl-Z there would |
| `ATTACH n` | give one of this terminal's tasks the console, as `RUN` does |
| `KILL n` | end it, whatever it was doing |
| `@name` | take the shell's lines from the command file `name.CM` |
| `HALT` | stop every task, let the printers finish and stop the machine (console only) |
| `BYE` | end this shell (the other terminals only: the console always has one) |

Any other word is a program to `RUN`: `BASIC` is `RUN BASIC`, and
whatever follows the name on the line is the program's to read. A program
behind the prompt has no console: if it reads the keyboard it waits,
and `STAT` shows it as `TTY`, until `ATTACH` gives it the console.

`STAT`'s states are `RUN`; `SLP` with the ticks left; `OFF`, stopped;
`TTY`, waiting for its console; and `WAIT`, followed by what for where
that is known: `DSK` the disc, `COR` core, `PRT` the printer, `KBD` a
key. `CON` marks the task holding its terminal's console.

The utilities are programs on the disc:

| program | what it does |
|---|---|
| `DIR [unit:]` | a platter's directory: name, type, sectors, `HIGH` for a program that may load above word X'4000', then what is free |
| `TYPE name` | print a file |
| `PUT name` | the keyboard into a file, until ESC (the Model 33's ALT MODE) |
| `COPY from to` | copy a file |
| `REN old new` | rename one |
| `DEL name` | delete one |
| `DUMP name` | print a file in hexadecimal |
| `SQUISH [unit:]` | close up the holes between the files |
| `EDIT name` | make or change a file: see [below](#editing) |
| `ASM file ...` | assemble a program: see [below](#assembling) |

**Ctrl-C** is the running program's to act on, and the ones that print
at length do: Tiny BASIC stops the program it is running, `TYPE` and
`DUMP` stop printing, and a command file (`@name`) is closed. A second
Ctrl-C while the first is still untaken ends whatever program has the
console, which is the way out of one that is not listening. A program
behind the prompt never sees a Ctrl-C; it is for the one with the
console.

**Ctrl-Z** stops the program that has the console and gives the console
back to the shell, which says `JOB n STOPPED`. The program keeps its
place: `START n` lets it go on behind the prompt, and `ATTACH n` brings
it back to the front.

**Background tasks** keep running behind whatever is typed, a BASIC
session included, and print on the same paper. Every terminal prints its
own keys -- the console's Model 33 armed for it (`DOT 14,11`), the
multiplexer's sets wired for it -- so typing interleaves with the tasks'
output character by character, the way two users on one printer did.
Input goes through a queue, so there is type-ahead: a burst typed while
the machine is busy is held and run in order, and only a burst deeper
than the queue is lost. (Standalone Tiny BASIC, in `../test/703`, has
none.)

## Files

A file name is up to six characters and a type of two after a dot:
`NOTE.TX`. Names are upper case. A name given without a type gets one
from who it is given to:

| given to | type | which is |
|---|---|---|
| `RUN`, `LOAD`, or the shell as a bare word | `.RX` | a program |
| `@` | `.CM` | a command file |
| a utility | `.TX` | text |
| `ASM`, `EDIT` | `.AS` | assembly source |
| BASIC's `SAVE` and `OLD` | `.BA` | a BASIC program |

If unit 0 has an `INIT.CM`, the shell reads it when the machine comes up,
before the keyboard.

### Platters

The machine has four disc units. In front of a name, `0:` to `3:` says
which one it is on: `TYPE 0:MSG`, `COPY NOTE 1:NOTE`, `DIR 0:`.

Without a prefix, a program (`.RX`) is on unit 0, the platter REX boots
from, and any other file is on the *data unit*: unit 1 if it has a
directory, unit 0 if not.

That matters because `rex.img` is a build product, made afresh by every
`make -C rex bootdisc`, and anything saved on it goes with it. To keep
your files, give REX a data platter once:

```bash
rex/fs703.py --dir disks/ray703-disc1.img      # an empty platter with a directory
./target/debug/emu -s ray703-load -r rex/build/rex.img --fast-io
```

Under `-s ray703-load` the `-r` platter is unit 0, and
`disks/ray703-disc1.img` is mounted as unit 1 by its name. From then on
what is saved lands on unit 1 and survives the rebuilds; `DIR` lists the
data unit and `DIR 0:` the programs. A prefix only ever overrides the
default: nothing is refused on either platter, except a `REN` from one to
the other.

Every name is read by one routine in the kernel, `K.NAME`, so the shell,
the utilities and BASIC all take the same names.

`fs703.py` is the same filesystem from the host's side: it lists and
checks a platter and puts files on one. `rex/fs703.py -h` has the options.

## Tiny BASIC

`BASIC` starts the same integer BASIC the emulator's standalone guest
runs (`../test/703/bcore.asm`): variables `A`-`Z`, an array `@(0..1023)`,
`PRINT INPUT LET IF GOTO GOSUB RETURN FOR NEXT REM END`, `LIST RUN NEW`,
and `BYE` to return to the shell. Under REX it has two statements more:

- `SAVE name` writes the program to the file `name.BA`
- `OLD name` empties the program and reads `name.BA` back in

`BASIC PROG` loads `PROG.BA` and runs it. `START BASIC PROG` runs it behind
the prompt with no console: what the program prints is printed, an
`INPUT` waits until the task is attached, and the task is over when the
program ends.

## BASIC with floating point

`FBASIC` starts the same interpreter with floating point for its numbers, on
Raytheon's own arithmetic: `7/2` is 3.5, `.5` and `1.5E-9` are numbers, `^`
is a power, and `INT SGN SQR SIN COS TAN ATN EXP LOG` are there beside `RND`
and `ABS`. `../docs/ray703.md` describes it. The array is `@(0..255)`.
Everything above goes for it too, and its programs are `.BA` files like the
other's: which BASIC reads one decides what its numbers are.

## Editing

`EDIT` is a line editor for a teletype, and its commands are those of Unix's
`ed`, but that what is looked for is plain text and not a pattern. It reads
the file into core, or says `NEW FILE`, and prints a `*` when it wants a
command:

```
REX>  EDIT TWO
9 LINES
*,L
   1 ; SAYS IT TWICE
   2 TWO     CLR
   3         LDW     =MSGT
   4         JSX     L.MGS
   ...
*/MGS/
        JSX     L.MGS
*S/MGS/MSG/
        JSX     L.MSG
*W
9 LINES
*Q
```

| command | what it does |
|---|---|
| `12`, `$`, `.` | print that line, the last, the current one; Return prints the next |
| `/TEXT/`, `?TEXT?` | the next line with that in it, the one before |
| `1,20P`, `1,20L` | print lines, or list them with their numbers; `,L` is the whole file |
| `A`, `I`, `C` | put text behind the line, in front of it, or in place of the lines; ESC ends it, or a line that is only a dot |
| `D`, `M9`, `T9` | delete the lines, move them behind line 9, copy them there |
| `S/OLD/NEW/` | change the first `OLD` in each of the lines, or with `G` behind it every one |
| `G/TEXT/` | list the lines with that in them |
| `R NAME` | read a file in behind the line |
| `W`, `W NAME` | write the file, or another; with lines in front, only those |
| `U` | take the last change back; again, and it is made again |
| `=` | how many lines there are |
| `Q` | the end; it asks for a second one if something is not written |

Lines are given in front of the command, and `+3` or `-` can be added to any:
`/LOOP/,/LOOP/+5D`. Rubout takes back a character and Ctrl-U the line, TAB
goes to the next eighth column, and Ctrl-C stops a listing or a search. The
bell rings for any other control character, which is left out. A second Ctrl-C ends `EDIT`, and what is not written is lost.

Nothing on the disc changes before `W`. With no unit in front of its name, a
file is written to the data unit, and one found only on unit 0 is read from
there. The whole file is in core, where there is room for about 1,400 lines of
commented assembly; one there is no room for is not edited at all, and
`NO ROOM` in the middle of a change can be taken back with `U`. At the
machine's own speed reading or writing takes a second for forty such lines, and
a search a second for some 170.

## Assembling

`ASM` assembles a program on the machine. It takes the files that make it
up, in order, and names the program after the last:

```
REX>  ASM API HELLO
HELLO.RX 130 WORDS
REX>  HELLO
HELLO FROM WORD 4098
REX>  ASM API MAC LIB DEL
DEL.RX 223 WORDS
```

`API.AS` is the kernel's interface, `MAC.AS` the macros and `LIB.AS` the
library, which are on the platter with `HELLO.AS` to try it on; the sources
of the utilities are in `util/`, and `fs703.py --add DEL.AS util/del.asm` puts
one on a platter. A source is written there or with `EDIT`. A file with no unit
in front is looked for on the data unit and then on unit 0, so the three are
found from either.

It is the language of `../tools/asm703.py`, macros, literals, local labels,
library parts, segments and all, and makes the same program from the same
source, to the byte. What it leaves out -- warnings, names of more than nine
characters -- is at the top of `util/asm.asm`, which it
can assemble too. A mistake is printed with its file, its line and the card,
and then no program is written:

```
DEL.AS 10 UNDEFINED
                JSX     L.MGS
1 ERRORS
```

`/L` behind a file's name lists that file, in one called after the program:
`ASM API MAC LIB DEL/L` makes `DEL.LS`, for `TYPE DEL.LS` or the editor. It has
the address and the words of each card, a `+` in front of the cards a macro
made, and it is there when there were mistakes too:

```
00C1  80DD                .GO             LDW     =DNAM
                                          CALL    K.DELET
00C2  0080                +               SMB     K.DELET
00C3  202D                +               JSX     K.DELET
```

`/H` behind any of the names marks the program as one that may be loaded above
word X'4000', which leaves the core below it to BASIC. It is a promise: a byte
address up there is negative to this machine, so the program must compare no two
of them ([AGENTS.md](AGENTS.md), "The rules"). `COPY` keeps the mark and `DIR`
shows it, as `HIGH`. Without it a program is loaded below.

At the machine's own speed `HELLO` takes about fifteen seconds and `DEL` half
a minute. A file is read a character at a time and at least twice over, so
its comments cost time: `squeeze.py` takes them out, and has out of the
platter's three.

The program goes on unit 0, where `RUN` looks for one, unless the last file's
name has a unit in front, and unit 0 is `rex.img`, which `make bootdisc` makes
afresh: keep the source on the data platter.

## More terminals

Teletypes 1 to 3 sit beside the console, on Raytheon's Teletype
Multiplexer. Each `--serial` on the command line plugs one in, in turn:

```bash
./target/debug/emu -s ray703-load -r rex/build/rex.img --fast-io --serial window     # a teletype window
./target/debug/emu -s ray703-load -r rex/build/rex.img --fast-io --serial tcp:7031   # then: nc localhost 7031
```

A terminal has no shell until someone uses it. The first key typed at one
brings it a shell (the console's shell loads `SHELL.RX` for it), so the
first Return gets a banner naming the terminal and a prompt.

Each shell runs the same commands. A task belongs to the terminal of the
shell that started it: it prints there, and `RUN` or `ATTACH` gives it
that terminal's console, so `ATTACH` takes only the shell's own
terminal's tasks. `STAT`, `KILL`, `STOP` and `START` reach every task,
and `STAT` marks another terminal's (`T1`). `BYE` ends a terminal's
shell, and the next key there brings a new one.

A multiplexer channel goes one way at a time, and while one is printing
only its BREAK -- Ctrl-C -- gets through, so a Ctrl-Z reaches a program
there when its printing pauses. Two Ctrl-Cs end one that never pauses.

Every shell is a copy of `SHELL.RX`, the console's too: the kernel loads
that one off unit 0 as it comes up, and without `SHELL.RX` there the
console says `NO SHELL.RX` and the machine stops. A shell costs about
1,800 words of core above word X'4000'. A terminal's shell waiting for a
key is the first thing swapped out when core runs short; the console's
is never swapped.

## What is in this directory

    rex.asm            the executive: scheduler, drivers, queues
    rexload.asm        the loader: a module off the disc into the pool, and the console's shell at start-up
    shell.asm          the shell, SHELL.RX: every terminal's, the console's included
    boot.asm           the boot sector: reads the kernel in off the platter
    rexfs.asm          the filesystem: the directory, channels, the file calls
    rexswap.asm        the swapper: tasks out to the disc and back
    rexname.asm        K.NAME, the one reading of a file name, unit and all
    rexrec.asm         the loader's record reader
    rexmac.asm         the macros a deck is written with: conditional jumps, CALL, MSG
    rexlib.asm         a library for a module's deck: the printer, the command line
    brex.asm           the wrapper that makes Tiny BASIC a module
    fbrex.asm          the same for BASIC with floating point
    brtask.asm         what the two share: BASIC's way to the executive
    hello.asm          a module: prints where it landed, sleeps, exits
    util/              the utilities: DIR, TYPE, PUT, COPY, REN, DEL, DUMP, SQUISH,
                       EDIT, the editor, and ASM, the assembler
    asmt.asm           a deck for testing ASM: every kind of card
    dskt.asm           a test module: writes a disc sector and reads it back, over and over
    fst.asm            a test module: makes, reads, replaces, renames and deletes files
    nap.asm            a test module: never ends, for the shell to end
    blip.asm           a test module: prints a character and sleeps, over and over
    hog.asm            a test module: holds a block of core and watches it
    far.asm            a test module: two segments, each calling into the other
    plat.asm           a test module: a write on unit 1 across a look at unit 0
    fs703.py           the filesystem from the host's side: lists, checks and
                       puts files on a platter, the kernel and swap file too
    squeeze.py         takes the comments out of a source ASM is to read
    run_rex_test.py    the end-to-end test
    run_asm_test.py    the test of ASM, against ../tools/asm703.py
    run_edit_test.py   the test of EDIT, against a model of it
    makefile           builds everything into build/, which is gitignored

`build/rexapi.asm`, the kernel interface every module's deck begins with,
is made there with the kernel.

## Writing a program for REX

A program is a *module*: a deck assembled from word 0 by
`../tools/asm703.py --object` into relocatable text, which the shell's
loader places wherever there is room. It reaches the kernel through the
entries named in `build/rexapi.asm`.

- Start from one of the utilities in `util/`: they use the macros
  (`rexmac.asm`) and the library (`rexlib.asm`), and `del.asm` is twenty
  lines. `hello.asm` uses neither, so it shows the kernel calls bare.
- [WRITING.md](../test/703/WRITING.md) is the guide to writing assembly
  for this machine.
- [docs/modules.md](docs/modules.md) says what a module may and may not
  do, and "The rules" in [AGENTS.md](AGENTS.md) what the kernel expects
  of a task.
- The makefile's rule for a utility is the build line to copy, and
  `fs703.py --add` in its `bootdisc` rule is what puts the result on the
  platter (`--add-high` for a module that may be loaded above word
  X'4000', which "The rules" explains).

## Testing

```bash
make -C rex test           # the scripted session, and the two below
make -C rex asm-test       # ASM against the host's assembler
make -C rex edit-test      # EDIT against a model of it
make -C rex reloc-check    # the assembler's modules against the reference loader
```

The session boots REX on platters it makes in a scratch directory and
drives it over the emulator's debug port; it needs python3 and the
emulator binary (`EMU_BIN` names one other than `target/debug/emu`). The
relocation check runs no emulator at all. [docs/test.md](docs/test.md)
says what the session covers, and the module doc of `run_rex_test.py` lists its negative controls.
