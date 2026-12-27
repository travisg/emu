# The filesystem

Paths here are relative to `rex/`. The rules are in `AGENTS.md`.

A platter holds files: contiguous runs of sectors under a directory in
sectors 1-8, the way OS/8 and RT-11 kept theirs. `fs703.py` states the
format word for word and is the host's side of it; `rexfs.asm` is the
kernel's. An entry is eight words -- a name of six characters and a type
of two, the first sector, the sector count, the bytes used in the last
sector, and what the entry is -- and there are forty-six of them. They
are kept in disc order and **account for every data sector between them,
a hole being an entry like any other**, so there is no free map and
nothing to get out of step with the directory: a new file is given half
of the largest hole as a file being written -- half, as RT-11 gave it,
so that a second file can be begun before the first is closed -- and
closing it cuts it to its length and makes the rest a hole again.

A new file replaces an older one of its name when it is closed, not
before, and only if all of it went in: a channel that has refused a
character -- the file filled its half of the hole -- refuses the rest,
and closing it gives the sectors back and answers with the refusal, the
older file still there. A name opened with a 3 and not a 1 is written as a
module that may load above word X'4000', the mark `fs703.py --add-high` makes
(`DF.HIGH`): `ASM` does it for `/H`, and `COPY` for a file that has it. A system
file -- the kernel's, the swap file --
is not deleted, renamed or written over, by the kernel's calls or by the
host's tools short of `fs703.py --sys`. Names are upper case: the shell
folds what it is typed, and BASIC folds the name it is given.

**A file being written that no channel holds is a hole** to whoever
looks next -- its task exited, or the machine stopped -- which is all
the recovery there is and all that is needed.

The kernel keeps one platter's directory in core, reads it when a call
is for another unit and writes it back whole after every change, one
376-word transfer each way. A name in a call is five words: the four the
directory holds and one whose high byte is the unit, `X'80'` for none.

A task reads or writes a file a character at a time through one of four
channels (`K.OPEN`, `K.GETC`, `K.PUTC`, `K.CLOSE`), each of which keeps
its unit, and there are `K.LOOK`, `K.DELET`, `K.RENAM`, `K.SQUSH` and
`K.DIRNT` (a directory entry, copied out, which is how `DIR` lists one
an entry at a time) beside them and the raw `K.DREAD` and `K.DWRIT`
underneath, which are unit 0's; the vector in `rex.asm` says what each
takes and gives. Every one of them comes through `KENTER` and so runs
with the disc claimed, one at a time.
