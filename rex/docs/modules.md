# Modules

Paths here are relative to `rex/`. The rules are in `AGENTS.md`.

A module is a program assembled from word 0 against `build/rexapi.asm` and
written by `asm703.py --object` as relocatable object text -- the record
format of the 1968 relocating loader (DN 390682C), whose transcript is
`../test/703/listings/`. The assembler's docstring lists the codes. Every
memory reference in a module is a page offset the loader relocates, so a
module must fit one 2048-word page (one 1024-word byte page if it
byte-addresses directly); a data word holding an address is relocated as a
whole; and an absolute address -- a kernel entry, an exported cell -- is
reached only through a page selection in front of it, since the module's
own page is not known until it is placed. The word behind the end code is the
entry with its top bit set, so that the first word can be one; a module that is
only for others to call says `END 0`, and that word is zero.

A module of more than a page is several segments, a `SEG` card in the
source between one and the next -- up to four. Each is a page's worth at
most, assembled from a word 0 of its own, and the loader gives each a block
of its own wherever one fits, so one segment reaches into another as it
reaches the kernel: through a page selection in front of the reference
(`CALL` for a routine), or through an address in a cell. The assembler
refuses a reference that crosses without one. The object text says each
segment's size first, and two codes past the 1968 loader's own say whose
text follows and whose base a word takes.

`build/rexapi.asm` is the whole of what a module may know about the kernel: a
jump vector at words X'10'-X'1F' and X'28'-X'3F', exported cells at
X'20'-X'23', the shape of a task node and of a directory entry, the state
values and the file calls' error values, all as EQUs. A module calls an entry
with an adjacent `SMB`/`JSX` pair and reads a cell with an adjacent
`SMB`/`LDW` pair; nothing is linked at load time. The file is the kernel's
own statement of itself: `rex.asm` lists the interface's names on `NTRY`
cards, and assembling the kernel writes each out at the value it has in
that build, with the comments it has there (`asm703.py --exports`). So the
interface is described once, in `rex.asm`, a module cannot be assembled
against a layout the kernel does not have, and a change to the kernel
assembles every module again.

`hello.asm` is the smallest module that exercises every kind of word the
format carries. `make -C rex reloc-check` assembles it absolute at four
bases, one in each half of a word page below word X'4000' and one in each
half above it, and holds the reference loader's placement of the object
(`../tools/reload703.py`) to those images word for word -- the check that
the assembler's records and the loader's semantics agree, with no emulator
in the loop. `far.asm` gets the same with a base for each of its two
segments, once in neighbouring pages and once with the fence between them,
and the scripted session runs it: each half is over half a page, so the
loader cannot put both in one. BASIC is checked at the first word of a
page and the second, and the shell's module at a page's first word and
further in.

Modules are files of type `RX`, on unit 0 unless a name says otherwise
(`fs703.py --add`, which `make -C rex bootdisc` runs; `DIR 0:` lists
them). The kernel's loader, `K.LOAD` (`rexload.asm`), finds one by name,
runs its text into a block from the pool -- first fit, word-granular,
with the page containment a module's page-offset M fields need -- and
gives it a task node; the shell's `LOAD` then links it into the ring
stopped, `START` does the same and lets it run, and `RUN` hands it the
console until it exits. A load holds the disc throughout, so one copy of
the loader serves every shell, and the console's own shell is the first
thing it loads.

The text comes off the disc through its record reader (`rexrec.asm`):
the first record on its own, so that its `SIZE` codes take the module's
blocks first, then the rest of the file in one transfer into a block the
pool lends it for the load -- anywhere, never waited for (`ALLOCT`),
half as big while that fails, and a sector at a time only if there is no
block at all. That block may lie above word X'4000', so neither the
reader nor the loader's walk of a record compares a byte address: what
is left of a record is counted.

A task ends through `K.EXIT`, which gives back every block in the pool
tagged with its node, the module included, and then the node; `MEM`
prints the free words, below the fence and above it, and reads the same
before and after. What followed the module's name on the command line is
copied into a block of the task's own, a zero after it, and the node's
`T.ARG` holds its address. `RUN HELLO` prints the address the loader put
it at.

`rexmac.asm` is the macros a deck is written with -- the conditional
jumps that say which way a skip and a jump go, `CALL` for the kernel's
vector, `MSG` for a text and its descriptor -- and `rexlib.asm` is a
library a module's deck may put behind it and `rexapi.asm`: the
printer's routines, the command tail read as file names, and a file
call's error said in words, each a part under a `LIBR` card that is
assembled into the module only if the module, or a part it has taken,
names it -- so a module is its own code and what of the library it uses,
and nothing is shared at run time.

Tiny BASIC is the real module: `brex.asm`, its workspace, and
`brtask.asm`, its glue, over `../test/703/bcore.asm` are `basic.obj`, and `RUN BASIC` (or `BASIC`) loads it, whereupon it
takes its workspace -- line buffer, variables, stacks, the array and a
heap, 2,192 words -- as one block from the pool, adds the block's
address to the core's address cells and prints READY; its `BYE` gives
everything back, so the next session starts afresh.

Under REX it has two statements the standalone interpreter has not:
`SAVE name` lists the program down a file channel instead of to the
printer, and `OLD name` empties the program and reads it back in from
one, both as `name.BA`. A name on the command line -- `BASIC PROG` -- is
`OLD PROG` and then `RUN`, and `START BASIC PROG` runs it behind the
prompt with no console: what the program prints is printed, nothing else
is, an `INPUT` waits for the console to be given it, and the task is
over when the program ends; `START BASIC` with no program is a session
that waits at its first read until it is attached. A file that is not
there is the interpreter's `HOW?`, and so is a `SAVE` the disc has no
room for.

The module is 1,961 words of its 2,048-word page.

BASIC with floating point is `fbasic.obj`, and `RUN FBASIC` loads it: the
same glue and interpreter, assembled with `FLOAT` set, behind the arithmetic,
which is a segment of its own. `fbrex.asm` is its wrapper. The arithmetic is
`../test/703/mlib.asm`, Raytheon's, and `fpbas.asm`, what BASIC needs around
it, 1,934 words together, so there are 114 to spare in that page and 97 in
the other; anything more needs a third segment. It multiplies and divides
with the machine's multiply/divide option, `M.HARD` 1; the shifts that do it
without are 112 words more. A
module of more than 1,024 words cannot refer to its own bytes directly, and
one has no page to name in local mode, so `mlib.asm` is assembled with
`M.MOD` 1: Raytheon's code but for how a shift is planted and two tables are
indexed. Its workspace is 2,028 words, with 256 elements to the array and
not 1,024, so that two of these tasks fit below word X'4000'.

## The assembler

`util/asm.asm` is `ASM`, which assembles a module under REX and writes what
`asm703.py --object` writes, byte for byte; its header is the reference for
how it works and what it leaves out. It is three segments: the files, the
listing, the object text and the messages; the cards; the macros, the
expressions, the symbols and the table of mnemonics. They have some 280, 360
and 150 words of their pages to spare.

What it knows of a deck is on a heap of its own, blocks of 2,000 words
asked of the pool as they are wanted, above word X'4000' while there is
room there. A block is asked for in the middle of its work, so two assemblies that do not
fit beside each other take turns through the swapper.

**The two assemblers are one language**: a change to a card's meaning, to an
opcode or to the object format in `asm703.py` is made here as well. The
source keeps to what it can read itself -- names of nine characters, no
name below a `TRUE` that tests it -- since assembling itself is one of its
tests, and so do `rexmac.asm`, `rexlib.asm` and `rexapi.asm`.

A listing (`/L`) is `asm703.py -l`'s for that file, and the test holds it to
that. A card is printed when the next is asked for (`LSTC`), which is when all
its words are known, `OBJW` having kept the first four; a pool's literals are
printed as they are laid down.

## The editor

`util/edit.asm` is `EDIT`, 2,385 words in two segments: the commands, the
files and the messages in one; the lines, the changes and the core they are in
in the other. Its header has the commands and how the text is kept: a chain of
nodes, a run of blanks a byte, in blocks of 500 words from the pool. The blocks
are small because the pool's free core is in pieces: with blocks of 2,000 words
there is no room for `shell.asm`.

Every change to the chain goes through a record (`RECNEW`, `RECAT`) of the run
of nodes put in and the run it took the place of, and `U` exchanges the two. So
a new command that changes text begins with `BEGIN`, which gives up what the
last change cut out, and links nothing in or out but by a record. A chain that
has changed needs `START`, since `FIND` goes on from the line it found last;
making a record does that.

It is loaded above word X'4000' and its text may lie on either side, so it
compares no byte addresses but for equal. `run_edit_test.py` holds a model of
it, and `ASM` assembles it in its own test, so its source keeps to what `ASM`
can read.
