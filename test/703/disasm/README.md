# Disassembled period programs

Raytheon programs off the museum's tapes, written out as `asm703.py`
decks that assemble back to the tape word for word, for reading and
commenting. The tapes stay out of git, in `roms/703/tapes`
(`tools/fetch-roms.py`).

| deck | tape | what it is |
|---|---|---|
| `ptios.asm` | `PTIOS.bin` | the Paper Tape I/O System, DN 393954 (1981), 0080-016A |
| `sym1.asm` | `390470.BIN` | SYM I/PREP, the one-pass assembler, DN 390470 (7/10/70), 05B0-0FF5 |
| `fortran.asm` | `393295B.bin` | Conversational FORTRAN, the compiler for a 4K machine, DN 393295 rev B, 0080-0D04 |
| `fortlib.asm` | `394002B.bin` | Conversational FORTRAN, the run-time library, DN 394002 rev B, 0080-0CF6 |

    make -C test ray703-disasm          # write the decks again
    make -C test ray703-disasm-test     # hold them to their tapes

## How a deck is made

`tools/dis703.py` writes a deck from three things:

- **the tape**, through `tools/tape703.py`;
- **runs**: which words of the program ran, with which extension register,
  and where control went, from an `emu --trace` of sessions that work the
  program. `runs.py` makes them (`runs.py fortran`, `runs.py sym1`) and its
  module doc says what each session does; the run files in `runs/` are what
  is kept;
- **notes**: what a person knows, in `NAME.notes`, by the tape's address --
  a name, a comment on the line, lines of commentary over it, `code` or
  `data` where the runs do not settle it, and `noreturn` for a routine that
  never comes back, whose caller then has no arguments behind it.

What is code is decided by execution. A word a run executed is an
instruction; so is one reached from those by a branch, a skip or falling
through, marked `not run`. The words after a JSX are its arguments when
the runs saw that routine return past them. Everything else is DATA, with
its characters, or what it would be as an instruction, beside it. Each
line's comment begins with the tape's address and word, then what the
tool found: where the word runs, if somewhere else; who reads and writes
it, who calls it; that it is an argument.

**A deck is never edited by hand.** A comment goes in the notes and the
deck is written again, so a comment survives new runs and a better tool;
`make -C test ray703-disasm-test` fails a deck that is not what writing
it again gives, as well as one that does not assemble to its tape.

Labels the tool makes say what they are: `S` a JSX's target, `J` another
branch's, `D` a cell, `E` a word entered from outside the tape, `R` an
address code under `--alias` runs at (PTIOS's resident words, run at
0000-007F from the tape's 00E2 on) and `A` any other address outside the
tape. A name in the notes replaces one; a word used both where it is loaded and
where it runs has `.R` behind its name for the second.

## What the runs taught

Measured once, when the decks were first made (2026-11-22), by scripts that
were not kept: PTIOS's split against asm703's assembly of its own SYM
source, whose listing gives every card an address (the `*` cards made
comments, and the three `D /...` arguments, which are SYM's byte form,
given as numbers); and SYM I's descent by writing its deck from one session
and comparing with what the other fifteen executed.


- **PTIOS** agrees with its own SYM source on 202 of its 205 words as to
  code or data. The other three are data in the source and executed all
  the same: 0040 (the tape's 0122), the carriage return `ONECHAR`, is where
  the FORTRAN library jumps to leave, as it would to X-RAY's exit, and runs
  as a harmless `LDW` into `JMP 78`, the loader; 0065 is the argument of a
  JSX that a skip passes over, chosen to run as `SML 0`; 0072 is a cell
  PTIOS puts a DIN or DOT in and runs.
- **SYM I** selects a page once in front of a skip and two branches, so the
  one taken runs under it (085B, 085C). asm703 lets a selection reach only
  the reference right behind it, so the second is written as the same M
  field in its own page, its comment saying where it lands. Of SYM I's
  executed references, that one is the only one whose page the static rule
  would have had wrong, which is the check on the `not run` lines' pages.
- Held to its other sessions, the descent from one SYM I session (the
  PTIOS assembly) reaches 237 of the 442 words they executed beyond it, and
  claims 120 more that none of the sixteen sessions ran. So `not run` means
  what it says: reached by reading, unconfirmed.
- **Conversational FORTRAN**'s compiler and library load over PTIOS from
  X'80' and over each other, so their runs come from one trace each, split
  by which of the loader's entries into X'80' started the program in core.
  Every word either ran is an instruction on the tape or a cell it plants
  one in, as the library does with its shift counts. The library interprets
  what the compiler makes: the symbols from X'CFD' up, past the library's
  last word, and the code from near the top of core down. No word there ran.

## PTIOS, routine by routine

`ptios.asm` has the names of its own SYM source, and comments, which the source
has next to none of: at the top the entries it keeps for programs, the file
table and the records it writes, and over the code how it makes its input and
output instructions as it goes. Every instruction has run. The `commands`
session was made for it, and checks the replies, the frames punched and what was
read back.

## SYM I, routine by routine

`sym1.asm` has pass 1: a name and a line for every routine and most cells, blocks
over the ones that need more, and at the top how the program goes and what is
where. Each routine's `called by` is the call graph; the calls through
0829-0834, the ways from one 2K page into the other, show there and not at the
routine they lead to. The names are made up, Raytheon's not being known.

"(seen)" marks what a run showed, and the sessions from `forms` on in
`runs.py` were made for it: with them 1,937 words of the program have run and
44 more are reached only by reading. `../README.md` lists what they showed
that someone writing for SYM I should know.

## The FORTRAN compiler, routine by routine

`fortran.asm` has pass 1 in the same way: names (made up), a line for every
routine and most cells, blocks over the harder parts, and at the top how the
compiler goes and what its code is made of, which is what the library reads.
"(seen)" rests on the sessions in `runs.py`, of which `forms`, `mistakes` and
`prep` were made for it: all but 18 of the 2,196 instructions have run, and
those are nearly all the loops that wait for a device or a switch. The few
things seen only by hand say so. `../README.md` has the commands, the error
codes and the traps for someone writing FORTRAN for it.

## The FORTRAN library, routine by routine

`fortlib.asm` has pass 1 too. Its first half, 0107-05D8, is the math library
(DN 392325) nearly word for word, less what FORTRAN has no use for, so the names
there are Raytheon's own, from the listings in the 1968 documents, with a letter
behind a full stop where several routines have the same one. The names in the
rest, the interpreter, the formats and the messages, are made up. "(seen)" rests
on the sessions, of which `functions`, `reading`, `wrong` and `stopped` were made
for it. A line reached only because a note says it is code has the reason beside
it: those are the machine-code subroutines (0082, 09EE), seen by hand, the tape
statements (0A57), and the word behind a call of `M.ZE` or behind an instruction
planted in its place.

## Limits

- An instruction stored at run time is shown as the word the tape has.
  Where that is zero the line is DATA, with `run: an instruction stored
  here`.
- A routine whose argument count the runs differ on is given the fewest,
  and the last argument of a variable list that ends on X'8000' (the math
  library's convention) is not told apart.
- A trace line for the instruction an interrupt cut short comes before the
  entry, so a transfer the flow records may begin at a word that did not
  transfer.
