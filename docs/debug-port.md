# Debug port, save states and the console

The module docs of `src/debug/mod.rs` and `src/snapshot.rs` are the reference; this is the overview and what to watch for.

## --debug

**`--debug PATH` opens a debug port**: a Unix socket speaking a line-oriented text monitor — halt/run/step/reset, every register by name (read and write; the 703's include `SS`, its four SENSE toggles, bit n switch n, which is how a run with no panel sets them), memory (`mem`/`write` in bus bytes, `memw`/`writew` in the core's own units: words on the 703), PC breakpoints, `dis ADDR [N]` to disassemble in the syntax of the core's assembler in this tree (`Cpu::disassemble`, which reads through the same peek and so never touches a device), `history [N]` for the PCs the last steps began at — the instructions executed, except that a step which took an interrupt shows the one it interrupted (a ring of the last 1,024, kept only when there is a port, which costs a flat-out run about 6%), write watchpoints (`watch ADDR [LEN]` in bus bytes: the cpu steps through `debug::watch::WatchBus` while any is set, which forwards every `Bus` method by hand so the machine is unchanged under it, and the stop names the PC the writing step began at — an interrupt's stacking counts, by the instruction it interrupted — but a device that writes memory itself, the 703's disc, is not seen), `key` to type at the guest, `disk`/`eject` to change the disk in a removable drive (the Kaypro's floppies, the Altair 8800's; a machine without one says so), `tape READER PATH` to thread a paper tape through a reader and `savetape PATH` to tear off what a punch has punched into a new file (the 703: reader 0 the high speed reader, 1 the console teletype's own), `wait out TEXT`, `wait quiet [MS]` and `wait stopped` to block on the guest's output or its halting (with `timeout SECONDS`, and `echo`), and the guest's serial output streamed back as `! out` events alongside `! stopped` (which names the instruction it stopped in front of, as `insn=` at the end of the line) and `! exit` — like a JTAG pod on the machine.

The reference is the module doc of `src/debug/mod.rs`; `tools/emudbg.py` is the client, a library (`Emu.spawn(...)`, `wait_for_output`, `wait_quiet`, `wait_stopped`) and an interactive console (`emudbg.py /tmp/emu.sock`, Ctrl-] for a debugger command; `-c CMD` for one-shot use, which is what an agent without a terminal wants).

Everything the port does happens on the CPU thread between instructions: requests cross the run loop's control channel — the one the front panel's switches already use — so nothing else ever touches the cpu or the bus, and memory reads go through `Bus::peek8`, which refuses a device register (`err no memory at ...`) rather than read it, so what the debugger looks at never changes what the guest sees.

With a port the machine's stop policy is the panel's: a HLT or a bad opcode halts and raises `! stopped` instead of ending the process, so a guest that died before anyone attached is still there to inspect (the headless harnesses that never pass `--debug` keep their exit and their `stopping, Halted` line); a dead `JMP $` keeps running and `halt` is the way out.

A `--debug` machine starts running; `--halt` starts it halted, which is how a harness that must not miss the first character of output begins — connect, then `run`. Output arriving while nobody is attached is kept in a 16 KiB backlog (`backlog`), not replayed on connect.

The port and the panel compose (`ray703-panel --debug ...`: RUN on either moves the HALT lens), and so does the teletype window — the port taps the serial output rather than taking it.

Two things a client has to know: events are asynchronous and may precede the reply of the command that caused them (`run` into a breakpoint), so a parser treats `!` lines separately from the one `ok`/`err` per command; and the port injects keystrokes through the same channel the terminal does, so the 703's ten-characters-a-second keyboard and its habit of dropping keys typed before a prompt has drained (`wait_quiet`, in [testing.md](testing.md)) apply unchanged.

The Kaypro's tap sees nothing — its console is the screen — but `key` still reaches it.

A debugger write the machine would drop is refused rather than lost: `err rom at ...` under the Kaypro's banked-in rom, in the RC2014's rom window or in the Altair 680's proms, `err no memory at ...` where nothing is decoded (System09's and the Altair 680's holes, the RC2014 classic's under its ram); `Bus::poke8` returns a `Result`.

**Save states** (`src/snapshot.rs`, whose module doc is the reference): `snapshot PATH` writes the whole machine to a file — a tagged-section format of this tree's own, the machine's full name in the header (`rc2014` and `rc2014-cpm` are different machines), memory whole with the rom, every device's state down to a frame countdown — and `restore PATH` or `--restore PATH` loads one, all or nothing — a snapshot of another machine is refused before anything is touched, and a load that fails part way is rolled back with the drives keeping the disks they had (`snapshot::roll_back`; a disk device holds the disks a load read aside, and `Bus::commit_loaded_disks` puts them in the drives only once the whole snapshot has been read, its last byte included), since rebuilding them from the backup would quietly turn a write-through disk copy-on-write — leaving it halted with `! stopped reason=restore`, breakpoints and watches kept and the history emptied.

Session settings are not machine state and a load leaves them as the session has them: the pacing rate, `--fast-io`, the windows' mirrors, the console and serial endpoints, and keys in the host's queue — a snapshot taken with keys still queued restores without them.

Every `save` destructures its struct without `..`, a field not saved bound to `_` with the reason, so a field added later without a save does not compile.

Disks follow one rule: **a restore never writes into a file the user owns.** A Kaypro or Altair 8800 floppy or a 703 platter is saved whole and comes back in memory, copy-on-write, whatever the drive held (`DiskImage::in_memory`, a platter with no file), and `savedisk DRIVE PATH` writes one out to a new file, never over one that is there; the RC2014's card is saved as its path and an FNV-1a hash of its contents, and a restore over a card that has changed since is refused.

`emudbg.py` adds two commands of its own, in `-c` and at the `dbg>` prompt, moving host files through `write` and `mem` in 256-byte chunks: `load ADDR FILE` and `save ADDR LEN FILE` (`Emu.load_file`/`Emu.save_file`). With floppy writes that is the cpmtools-free way onto a Kaypro disk: `break 5` and Return at `A>` stop it in the TPA with RAM banked in, `load 100 prog.com`, `unbreak 5`, `run`, then `SAVE n PROG.COM`.

Symbols are the client's as well, so the port stays address-only: `--symbols FILE` (or `Emu.load_symbols`) reads an `asm703.py` listing's symbol table or an ASxxxx linker map, after which an address argument may be a name or a name plus hex — scaled to bus bytes for `mem`, `write` and `watch` by the `unit=` in the port's banner — `sym` looks one up either way, and `dis`/`history` listings show labels and a `; name` for an operand that is one.

## The emulator's own console: Ctrl-]

**Ctrl-] is the emulator's own console** (`src/console/terminal.rs`): an `emu>` prompt on the terminal that takes the debug port's commands (above) through a session of its own, with no socket and no `--debug` — `status`, `regs`, `mem`, `dis`, `break`, `halt`, `step`, `run`, `disk`, `snapshot`, the `wait`s; `help` lists them.

A line is edited with Backspace and Ctrl-U, the up and down arrows recall earlier ones, and Return on an empty line, Ctrl-] again or Ctrl-C goes back to the guest, which has been running all the while unless a command halted it.

Only a real terminal has it: a pipe's bytes all go to the guest, Ctrl-] included, so no harness sees a difference. It costs a run nothing until it is first opened — the run loop's control channel stays dormant behind one flag (`Emulator::set_dormant_control`; listening on it from the start would cost a flat-out run 15 to 30 per cent) and the history is not kept — and opening it tells the run loop somebody is there (`Control::Attended`): from then on a HLT halts to the console instead of ending the process, as with a panel or a debug port, and the history is kept. A machine whose console is in a window (`ray703-tty`, an Altair's `vt100`) has it on the terminal all the same. The `emu>` line is `Editor`, tested apart from the terminal.
