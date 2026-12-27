# The scripted session

Paths here are relative to `rex/`. The rules are in `AGENTS.md`.

`make -C rex test` runs three harnesses: the session, `run_rex_test.py`, here,
and the assembler's, `run_asm_test.py`, and the editor's, `run_edit_test.py`,
at the end.

`make -C rex session` runs `run_rex_test.py` on a platter it makes in a scratch
directory, driving the emulator over its debug port (`../tools/emudbg.py`).
Its module doc says the same of each machine at more length. There are
eight:

- **The main session.** Boot -- the console's shell loaded off the
  platter, above X'4000', and `BYE` refused there -- `STAT`, three copies of `blip.asm` started
  behind the prompt, each printing a mark of its own at an interval of its
  own, watched until they have interleaved and then killed; a fourth
  `LOAD`ed, which prints nothing until `START`, then `ATTACH`ed and stopped
  with Ctrl-Z; the rest of the
  commands, hello both ways with `MEM` reading the same after each, then two
  BASIC sessions -- a program entered and RUN, a silent `GOTO` loop broken
  with Ctrl-C through the kernel's flag, the program saved, `BYE` handing
  the console and the memory back, and a second session starting afresh,
  with nothing to list until `OLD` brings the program back, and a loop that
  prints stopped with Ctrl-Z, started behind the prompt, where a Ctrl-C at
  the shell does not break it, and attached again for one that does --
  then a host's program run by name, one run behind the prompt until it
  ends, one that never ends left running behind the prompt through a
  Ctrl-C and then killed, and one with no program, which waits for its
  console until it is attached -- and `HALT`, typed with a task still
  loaded, whose node has to say stopped once the machine has. The saved
  programs are among the files the host reads back afterwards.

  In between it runs `fst.asm` twice, which makes, reads back, replaces,
  renames and deletes files through the vector and checks every answer; afterwards the harness reads the platter the
  host's way (`fs703.py`): the directory has to pass the check of its rules,
  hold exactly the files the exerciser leaves with the bytes it wrote, and
  still hold every module byte for byte, and the platter as it was made has
  to hold none of them.

  The same session drives the shell and the utilities: a program run by its
  bare name, a host's file typed, a file made with
  `PUT` and typed back, copied, renamed, deleted and dumped, a command file,
  `INIT.CM` at start-up, a file deleted from in front of every module and
  `SQUISH` moving the lot down -- after which the next program has to load
  from where it was moved to -- and a task that never ends, and reads the
  console once, started behind the prompt, where it waits for its console
  (`TTY`) while the shell goes on reading, stopped and started by job
  number, attached and given a key, stopped with Ctrl-Z and killed, and
  then, in the foreground, ended by two Ctrl-Cs.

  Where things are loaded is looked at directly, through the port, in the
  pool's own block headers: a module marked for it has to be above word
  X'4000', hello has to print an address up there every time it runs, and
  BASIC's module and workspace both have to be below, as do both the
  floating BASIC's segments, whose program has to print the host's
  numbers, and `RUN HELLO`
  has to cost the disc exactly two transfers: its first record, and the
  rest.
- **A second machine**, without `--fast-io` so that a disc transfer takes
  its half revolution, runs three copies of `dskt.asm` at once: each writes
  and reads back a sector of its own 250 times, leaves its verdict on the
  platter where the harness reads it, and the kernel's count of tasks that
  found the disc taken has to be more than zero, `STAT` has to show one
  waiting for the disc (`DSK`), and none of the three may
  be seen asleep in a thousand looks, which is what a claim that polled
  the lock would be. Across `HELP`, which the
  shell then prints at ten characters a second, at most one tick in four
  may find a task running rather than idle -- a character is five ticks
  to the cycle, so the shell's work for each keeps one phase against the
  tick, and at worst every character lands under one. On the same machine, where
  printing takes its time, `DUMP` then prints a file behind the prompt while
  a program that ignores Ctrl-C has the console and the key is struck: it
  has to reach the file's last line.
- **A third machine** is the swapper's, on a platter with a swap file. Four
  copies of `hog.asm` each take 8,000 words, which is more than there is,
  fill them with a pattern of their own and check it twenty times over ten
  seconds. The first two are stopped before the other two are loaded, so
  they are the ones put out to make room, and `STAT` has to show them out
  and stopped; then they are started again, and all four have to finish with
  their blocks whole -- each having come back to the same words, which
  another hog had in between -- and as many swaps in as out. Then four Tiny
  BASICs want the core below X'4000', which holds two: three run a program
  behind the prompt that counts and then saves itself under another name,
  one is typed at in front of them, and the saved listings are read back on
  the host. Three floating BASICs add up square roots there the same way,
  each saving itself only if its sum is right. Last, three BASICs that never end take turns in that room for
  ten seconds, and the one that is out may have its list of blocks read off
  the swap file at most twice for each time it comes back: once when it
  comes back, and once for a try that found the task in its way too new.
  And a hog stopped holding all but a little of that core leaves BASIC's
  module no room, so its load waits for core inside `K.LOAD`, holding
  the disc, and has to come back with BASIC ready and the pool whole.
- **A fourth machine** is given no core image, only a platter and the LOAD
  button, and has to come up, list its directory and run a program.
- **A fifth machine** has a platter with two sectors free: a `SAVE` too long
  for them under a saved program's name has to be refused with the program
  left as it was, a `COPY` onto the swap file's name refused outright, and
  the host's tools have to refuse the same of a system file.
- **A sixth machine** has the three multiplexer teletypes on localhost
  sockets: a key at each brings it a shell, loaded above word X'4000', a
  blip behind each prompt prints
  on its own terminal's paper alone, `ATTACH` from the console of teletype
  1's job is refused, the console's `STAT` shows teletype 1's shell
  waiting for a key and a program there holding its console, a second
  Ctrl-C there ends only its own program, a
  `KILL` from the console of the program in front of teletype 1 brings
  that terminal's prompt back, a Ctrl-C while one prints -- the set's
  BREAK -- stops a dump,
  `BYE` gives the pool back, and a terminal's shell waiting for a key is put
  out and comes back for one.
- **A seventh machine** has a data platter on unit 1 made with `fs703.py
  --dir`: a file with no unit lands there and a program still comes from
  unit 0, `COPY` goes both ways, a `REN` across them is refused, `DIR` and
  `DIR 0:` list their own platters, `plat.asm` writes a file on unit 1
  across a look at unit 0 -- the close has to find the write it began in
  unit 1's directory, brought back in -- a program copied there runs as
  `1:HI`, and BASIC saves to unit 1 and runs from it; the host then reads
  both platters back, unit 0 as it was made but for the one file copied onto
  it.
- **An eighth machine** has a platter without `SHELL.RX`: the console has
  to say `NO SHELL.RX` and the machine stop.

The main session runs `--fast-io` (the slices stay real machine time; the
clock ignores the flag), walks the paper with a cursor so each wait finds
the next prompt rather than the first, and paces every command on that
prompt and then on the printer falling quiet, which is the rule for driving
any 703 guest from a script.

Every wait raises on its timeout, and each `REX_CONTROL=name` is a negative
control, a kernel, platter or loader with one thing broken, which must FAIL.
The table of them is in `run_rex_test.py`'s module doc, a name to a line
with what it breaks, and a new one goes there.

The traps in checking by hand are in `AGENTS.md`.

## The assembler's

`make -C rex asm-test` runs `run_asm_test.py`: ten REXes side by side, each on
a platter of its own, assembling with `ASM` every module there is a source of
-- the assembler itself, the editor, the shell and both BASICs among them -- and
`asmt.asm`, a deck of every kind of card, and a macro longer than a block of
`ASM`'s heap. Each module has to be `../tools/asm703.py`'s to the byte. Three
are made at once, in more core than there is, and have to come out the same;
a deck of mistakes has to have each complained of and leave no module; and a
program assembled there is run. The listings of the utilities, the test modules,
the shell and the editor are held to `asm703.py -l`'s and to the source, and the
marks of `/H` to the directory. Its module doc lists the negative controls,
run as `ASM_CONTROL=bytes make -C rex asm-test`.

## The editor's

`make -C rex edit-test` runs `run_edit_test.py`, seventeen REXes side by side.
Twelve have two hundred random commands each typed at `EDIT`, mistakes among
them, and at `Model`, which is the editor in a page or two of Python with a
list for the text: after every line the paper has to be the model's to the
character, and at the end the files its bytes. The seeds are fixed, so a
failure comes back. The other five are what the model has no part in: how files
are kept and which are refused, the two platters, the keys that correct, core
filled up, and a program written with `EDIT`, assembled with `ASM`, corrected
and run. Its negative controls are run as `EDIT_CONTROL=undo make -C rex
edit-test`.

A line is typed a hundred keys at a time, each lot waited for by its echo and
then by the console's queue being empty: the queue holds 128, and is empty
before the keys have arrived as well as after they are read.
