# REX: working on it

For whoever changes REX: the rules the kernel and every module live by,
and where the rest of the reference is. `README.md` beside this file is the
user's side -- building and booting it, the shell's commands, file names
and platters, the map of this directory -- and is where to look for
those. Each source file's header is the reference for its own part:
`rex.asm` for the rules and the vector, `rexfs.asm`, `rexswap.asm`, and
`fs703.py` for the platter's format.

Two things it depends on stay where they are, reached by relative path from
the makefile: the interpreter itself is `../test/703/bcore.asm`, shared with
the standalone Tiny BASIC guest the emulator's own tests boot, and the
assembler is `../tools/asm703.py`, beside `../tools/mkdisc703.py`, which
makes a blank platter and puts a boot sector on it. The emulator's tests
depend on nothing here but the snapshot harness's REX case.

This file is what a change here needs. The rest of the reference is in
`docs/`; read the file for the part before changing it:

| Working on | Read |
| --- | --- |
| the scheduler, the switch, a task's node, the boot sector | `docs/kernel.md` |
| the swapper, the allocator's waits | `docs/swapping.md` |
| the filesystem, `fs703.py` | `docs/filesystem.md` |
| a module, the loader, `rexlib.asm`, BASIC under REX, `ASM`, `EDIT` | `docs/modules.md` |
| the tests | `docs/test.md` |
| the 703 itself, the assembler | `../docs/ray703.md`, `../test/703/WRITING.md` |

## Working on it

- **The build stops on a warning.** The makefile assembles everything
  with `asm703.py --werror`, and every module's rule depends on
  `build/rexapi.asm`, so a change to the kernel assembles them all again.
- **Where things are in core** is the memory map in `rex.asm`'s header.
  In short: the interrupt blocks and the kernel's vector at the bottom,
  the kernel in page 0 from X'40', the loader and its record reader in
  page 1 from X'800', the pool from X'1000' to X'6FFF' with its fence at
  X'4000', the filesystem from X'7000', the swapper and `K.NAME` from
  X'7800', and the node arena from X'7E00'.
- **Room.** Page 0 has 149 words left, page 1 1,253 before X'1000',
  where the pool begins, and the top of core 190 in front of the node
  arena; `build/rex.lst` shows where each ends. Running over one fails the
  build -- "assembled twice" at `rexload.asm`'s `ORG` for page 0, a `RES`
  below zero at the end of `rexrec.asm` for page 1 or of `rexname.asm`
  for the top of core. `SHELL.RX` has 223 words of its one page left and
  BASIC's module 87; `FBASIC.RX`'s page of arithmetic has 114 and its
  interpreter's 97.
- **`shell.asm` is every terminal's shell,** the module `SHELL.RX`: the
  kernel loads the console's into `SHTCB` as it comes up (`SHBOOT` in
  `rexload.asm`), and the console's shell loads a copy for each other
  terminal. It names its node and terminal only through `SHME` and
  `SHTM` and reaches the kernel only through the exported names, and what
  is the console's alone -- `INIT.CM`, giving the other terminals their
  shells, `HALT` -- or a terminal's alone -- `BYE` -- it decides at run
  time by whether its node is `SHTCB` (`SHCON`). It is loaded above the
  fence, so it compares no two byte addresses but for equal (see the
  pool's rule below). Without it on unit 0 the console says `NO SHELL.RX`
  and the machine stops.
- **The session** is `make -C rex session`, which builds the kernel and the
  modules and makes its own platters, so it does not need or remake
  `build/rex.img`. `EMU_BIN` names another emulator binary, the
  transcript is `build/rex_test.log`, and one negative control is run as
  `REX_CONTROL=nolock make -C rex test`, which must FAIL.
- **`ASM`'s test** is `make -C rex asm-test`, which `test` runs too, and CI: the
  assembler under REX has to write `asm703.py`'s bytes for every module here,
  so a change to the language or the object format goes into both
  (`docs/modules.md`). Its negative controls are `ASM_CONTROL`'s.
- **`EDIT`'s test** is `make -C rex edit-test`, which `test` runs too: random
  commands typed at it and at `Model` in `run_edit_test.py`, so a change to what
  a command does or says goes into both. Its negative controls are
  `EDIT_CONTROL`'s.
- **A stuck kernel** is looked at through the debug port, with the
  kernel's listing for names:
  `../tools/emudbg.py --symbols rex/build/rex.lst SOCK` gives `break`,
  `dis` and `watch` by label. `docs/debug-port.md` describes the port.

## The rules

Each is stated once in `rex.asm`'s header, which is the reference; the
machine facts they rest on -- the interrupt blocks, EXR, the entry
sequence -- are in `../docs/ray703.md`.

Interrupts and the switch:

- The scheduler **defers** whenever the saved PC lies inside the range
  holding the service routines and the switch: a tick there either
  interrupted the driver or found a switch half made, and both want the
  same answer.
- **`SWTCH` is for tasks** -- a service routine that called it would walk
  away from its own `INR` and leave its level Active for good, which
  silently holds off every level at or below it.

Terminals and the console:

- **Input goes through a queue**: the service routine posts a character
  and wakes the waiter -- only out of its wait, so a keystroke cannot
  restart a stopped task -- the reader blocks in `Q.GET` rather than
  polling, and one waiter to a queue means one reader.
- **There are four terminals**, the console's teletype and teletypes 1-3
  on the Teletype Multiplexer's channels 0-2, sharing the console's
  interrupt level: each has a block in the kernel's terminal table, the
  service routine asks the teletype's status and then the multiplexer's,
  taking the stopped channel's word for as long as its scanner stops on
  one, and every task has its terminal (`T.TTY`), where what it prints
  goes and whose console it may be given. A multiplexer channel goes one
  way at a time: the driver selects it for output while a task has a
  character for it and for input again when none is left, so keys typed
  while one prints wait in its line -- all but a Ctrl-C, which is the
  set's BREAK there and raises the break flag like any other.
- **A console has one reader at a time**, named by its terminal's
  `TM.BSY` cell and the holder's `T.CON`: `RUN` or `ATTACH` raises both
  in the masked window that clears the break flag, then the shell waits
  on the cell -- reading no queue -- until it comes down: the task's
  `K.EXIT`, a `KILL` from any terminal, both of which hand it back
  through `CONBK` and wake the shell, or the shell's own Ctrl-Z.
- **The right is live, and a reader without it parks.** `Q.GET` looks
  at it every time round its wait, not once at entry: a terminal's queue
  answers its shell and the console's holder, and any other task of the
  terminal's marks itself `SCON` and waits for `ATTACH`, which is the
  only thing that wakes it -- so a module that reads the console behind
  the prompt never puts its registration in the queue's one waiter slot
  on top of the shell's, and needs no test of its own. `STAT` shows such
  a task as `TTY`.
- **`LOAD` loads stopped.** It makes the node `SOFF` under the mask it
  calls `SPAWN` with, so the task is never on the ring in any other
  state, and prints its job number; `START n` lets it run behind the
  prompt and `START name` loads and runs in one step. `SPAWN` leaves the
  state to its caller for that reason.
- **Ctrl-C never enters the queue** at all: the service routine raises
  the terminal's break flag instead, so a running program that reads
  nothing can still be broken. **Ctrl-Z does not either**: it raises
  `TM.KIL` to 2, if it is down, and wakes the shell, which -- with the
  disc claimed, as `STOP` claims it -- stops the holder, takes its
  `T.CON` away and lowers `TM.BSY`.
- **The break is the console's holder's**, by the kernel's own test:
  `K.BRKQ` and `K.BRKC` answer zero, and spend nothing, for a task
  without `T.CON`, so a BASIC running behind the prompt neither stops for
  a Ctrl-C nor takes one that was meant for the program in front, and
  `brtask.asm`'s hooks and `rexlib.asm`'s `L.BRK` are the kernel's entries
  and nothing more. A break belongs to a run: the interpreter spends the
  flag at its `READY` loop, once the line is in, so one typed while the
  prompt was up is not kept for whatever runs next.
- **`STOP`/`START` take a loaded task by its job number**, never the
  shell, which has none. A task that has its terminal's console has that
  terminal's shell waiting for it to be handed back, so `STOP` of one is
  a Ctrl-Z at its terminal -- `TM.KIL` raised to 2 and the shell woken,
  which stops the task, takes the console back and says so there -- and
  `START` of one is refused. `ATTACH` takes only a task of
  the shell's own terminal, since a task prints on and reads its
  `T.TTY`. On teletypes 1-3 a channel that is printing passes only
  BREAK, so a Ctrl-Z reaches the program there when its printing pauses.

Tasks and the pool:

- **A task is ended by one routine however it ends** -- `REAP`, from its
  own `K.EXIT` or from the shell's `KILL` -- and the shell claims the disc
  before it ends another task, so the task is inside no transfer and no
  file call when it goes.
- **The pool is owned word by word**: every block carries the node that
  asked for it, and a task's exit gives back all of them, which is what
  makes a module's memory come and go with the module. The node itself is
  not in the pool: a loaded task's comes from an arena of twenty-four at
  the top of core, and stays put for as long as the task lives.
- The pool runs from word X'1000' to the filesystem's page at X'7000', and **it is in two parts, because a byte address
  above word X'4000' is negative** and this machine compares signed.
  Reaching a byte up there through the index register works like anywhere
  else; what goes wrong is comparing two byte addresses, which is how most
  code walks a buffer to its end. So a fence stands at X'4000' -- a block
  of no words that is never free, so nothing is ever joined across it --
  and what a task asks for comes from below it unless the task asks
  otherwise (`K.ALLHI`, `K.ALHIW`), which is a promise to compare no byte
  addresses in what it gets. A module is loaded above the fence only if
  its directory entry says it may be (`fs703.py --add-high`, `ASM`'s `/H`):
  everything here but BASIC, whose interpreter walks its own tables and its workspace
  by byte address, so BASIC has the core below the fence to itself and two
  sessions fit there beside each other.

Many tasks in one kernel:

- Any number of tasks may be in the kernel at once, on a machine whose
  subroutines each have one static slot for the return address. So **a
  routine any task may call holds the mask from its first instruction**
  -- the allocator -- and one that blocks keeps what it needs afterwards
  in the caller's node rather than in cells of its own, which is `Q.GET`,
  the allocator's wait for core and `KENTER`. They share the node's
  cells, and `K.LOAD`'s allocations wait for core inside `KENTER`'s
  body, so `KENTER` holds its link in a cell of its own while the body
  runs -- one task's, since only the disc's holder is there.
- **The disc has one user at a time**, named by `IOLOCK`: a task's
  `K.DREAD`, `K.DWRIT` or `K.LOAD` waits its turn in `KENTER` -- a load
  holding it throughout -- so the driver behind the claim is written
  like any single-task routine. A claim that finds it taken waits in
  `IOWT`, marked waiting with `T.DLY` at X'FFFF', and `IOREL` -- the one
  way the disc is given up -- wakes every task so marked; `KENTER` then
  hands the processor on once, so the waiter gets the disc before the
  releaser can take it again. The swapper claims
  it like anybody, with one exception: a task in `K.LOAD` holds the disc
  for a whole load and may be the task waiting for core, and a holder
  that is waiting for core is not using the disc, so the swapper uses it
  then without the claim -- for that one task's request only -- and wakes
  that task last, when the disc is quiet again (`SWBOR`, and `rexswap.asm`'s
  header).

Modules, in short (`docs/modules.md` has the format and the loader):

- **A module must fit one 2048-word page**, or be several segments with a
  `SEG` card between them, each a page at most. It reaches a kernel entry
  with an adjacent `SMB`/`JSX` pair and a cell with `SMB`/`LDW`, since its
  own page is not known until it is placed.
- **`build/rexapi.asm` is generated** from the `NTRY` cards in `rex.asm`:
  the interface is described there and nowhere else.

## Verifying a change

`make -C rex all modules reloc-check test` from the top of the tree is
what CI runs. A new behaviour gets a step in `run_rex_test.py`, and a new
check gets a negative control: a `REX_CONTROL` name that breaks one thing
and must FAIL, listed in that file's module doc.

Two traps when checking by hand: under `--fast-io` the keyboard has no rate
limit, so a burst of input proves nothing about the scheduling (measure a
switch in a `--trace`); and a number printed at ten characters a second has
to be read as a whole field, not matched on its first digit.
