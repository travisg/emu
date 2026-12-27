# The kernel: tasks, the switch and booting

Paths here are relative to `rex/`. The rules are in `AGENTS.md`.

## What it is

Two tasks share the processor at power-on, their control blocks a ring
of linked nodes, and whatever the shell loads joins them: everything that
names a task -- the current-task cell, the printer's owner, a queue's
waiter -- holds a node's address, a field is the indexed displacement off
it, every scan walks the `T.NXT` links, and adding a task is linking a
node in under `MSK`, which is what a shell does through `SPAWN` with
what it loads. One is the console's, whose task loads the console's
shell into it, and one the swapper, asleep until more is loaded than core
holds; the machine comes up quiet, with nothing else running. Tiny BASIC
is a module behind the `brtask.asm` glue, which pays bcore's wrapper debts
with the executive's services: a workspace from the pool at entry, output
through the task's own mailbox, input through the console queue, the
break taken from the kernel's flag, which is the console's holder's, `SAVE`
and `OLD` through the file calls, `BYE` routed to `K.EXIT`. The idle
task is a third node, off the ring, the scans' explicit fallback.

A context is four words, ACR, IXR and the hardware-saved PC and status,
so the switch is a handful of word copies and an `INR 2`; the status
word carries EXR, the indicators and the addressing mode, which is why a
task can be preempted between an `SMB` and its reference, or a compare
and its skip, and resume intact. A node also carries a state and a
delay, which is the whole of sleep: a task marks itself sleeping and
calls `SWTCH`, the scheduler counts the delay down every tick and marks
it runnable at zero, and the scan passes over it meanwhile.

`SWTCH` is the cooperative half of the switch -- the machine has no
yield instruction, so a task hands the processor on by staging the
incoming context in *level 3's* interrupt block and executing `INR 3`,
which is this machine's only instruction that loads a program counter
and a status word together. It must be level 3 and not level 2: a tick's
entry sequence writes level 2's block before any scheduler instruction
runs, so a switch staged there would be overwritten by the very tick
that deferred to it.

Scheduling then happens at both ends -- the tick takes the processor
away from a task that has had it long enough, and a service routine that
made a task runnable returns as that task instead of leaving it to wait
for the next tick, so a character posted to the console queue reaches
its reader in the time it takes to return from the interrupt. Both
switching paths first test that the block they are about to park holds a
task's frame and not a driver's, which is the same range test. Nothing
in it holds the processor to wait for a device: a task that has handed a
character to the printer marks itself waiting and stands down until the
completion interrupt wakes it, exactly as the shell waits on its input
queue.

So when every task is asleep or waiting the idle node -- a branch to
self -- has the processor, which with three tasks printing and sleeping
behind the prompt is ~98% of the time, sampled through the debug port,
and the same ~98% whether or not `--fast-io` is on, which is the sign
that nothing is spinning on I/O. A tick that finds idle running and
nothing woken since the last pick returns at once, and counts itself,
which is the `IDLE` line of `STAT`.

## Booting

`make -C rex bootdisc` makes the platter REX runs from, and `-s
ray703-load` presses the disc controller's LOAD button on it: the button reads sector 0 into words 0-46 and starts
there, and `boot.asm` is what it finds.

The kernel's image begins at word 0, so the boot sector cannot stay where
it was put. Its first act is to have the controller read the same sector
again, to word X'6000' -- in what will be the pool, nobody's until the
kernel lays it out -- and carry on in the copy. Nothing in it is assembled
for the second address and nothing needs to be: both are the first word of
a page, and every reference is an offset within the page it is executed
in. Then it reads the kernel, which is two runs of words with the whole
pool between them and is kept as two: `REX.SY` holds the low part and,
from the next sector, the high part, and `fs703.py --sys`, which makes
that file from `rex.bin`, writes where each part is, how long, and where
it goes into the six words at the end of the boot sector. Each transfer is
polled to its end, there being nothing enabled yet to interrupt; then a
jump to the kernel's first instruction. `ray703-panel-load` does the same
from the front panel, starting halted like any panel machine.
