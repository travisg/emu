# Swapping

Paths here are relative to `rex/`. The rules are in `AGENTS.md`.

When more is loaded than core holds, a task that is not running goes out
to the disc and comes back when it can run again -- what TSS/8 did for its
users, and what OS/8 never needed, having one. `rexswap.asm` is the whole
of it, and its header is the reference.

**A task cannot be moved**: its module was relocated once, when it was
loaded, and has addresses of its own all through it. So what goes out is
every block in the pool the task owns, each written from where it lies,
and what comes back is the same blocks cut out of the free list at the
same addresses -- whoever is in the way by then going out first. The
task's node never moves, and everything that wakes a task touches only
its node, so a task may be put out in any state: asleep, stopped, waiting
on the keyboard or the printer, or runnable. The scheduler passes over one
whose blocks are not in core, and wakes the swapper if it could otherwise
run.

The swapper is a task, on the ring from power-on, asleep until an allocation
finds nothing that fits -- the caller then waits in the allocator with its request in its node -- or until a task that
is out can run. It puts out a task that cannot run for choice. One that
can run goes only once it has been in core through the second it arrived
in and the next, which is what stops two tasks that want the same core
from spending all their time changing places; if the only candidates are
that new, the asker waits for one to age rather than fail. The same holds
coming back: a task that is out and can run, and finds one that new
where its blocks go, is not tried for again until that one has had its
time -- even if it goes to sleep meanwhile -- so its list is read once,
not on every pass of the swapper. A task that is
itself waiting for core, or has the disc, is never put out. A loader that
holds the disc and is waiting for core does not stand in the swapper's
way: the swapper borrows the disc for that request, as the disc's rule
in `AGENTS.md` says.

On the disc a task is one extent of `SWAP.SY`, a system file the platter is
made with (`fs703.py --swap N`): a sector listing its blocks and then
each block. With no `SWAP.SY` there is no swapping, and an allocation that
finds no room fails as it always did. `STAT` marks a task that is out and
counts how many have gone out and come in.

Two things had to be true of the allocator first. **Every block is an even
number of words**, so every boundary in the pool is on an even word and
what is left either side of a block cut back out of the free list is
nothing or room for a header. And **nothing is compared against where a
block would end**: a start above X'4000' plus a size of several thousand
words passes X'7FFF', which is minus to a machine whose compares are
signed -- which would let an 8,000-word request take a 3,280-word
block -- so the room in a free block is compared with the size instead.
