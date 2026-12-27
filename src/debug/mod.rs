// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The debug port: a socket an outside program talks to a running machine
//! through, like a JTAG pod on a real board. `--debug PATH` opens it.
//!
//! The types here cross the thread boundary. A [`DebugRequest`] goes from
//! whoever is talking to the port to the run loop on the CPU thread, which
//! is the only thread that ever touches the cpu or the bus, and its
//! [`DebugReply`] comes back on the request's own channel. Everything the
//! machine volunteers -- serial output, stop events, the run ending --
//! goes the other way through a [`DebugSink`]. [`server`] is the listener
//! and the connection threads; [`protocol`] is the wire format; and
//! [`session`] is the interpreter between them, a command line in and its
//! reply out, which a config file's commands run through as well, with no
//! socket (`--do`, and the lines after a config file's settings), and the
//! terminal's own console behind Ctrl-] (`crate::console::terminal`).
//! [`direct`] is the same interpreter for a host with no threads, a web
//! page, which does a command at once on the machine it holds.
//!
//! # The protocol
//!
//! Text, one command per `\n`-terminated line (`\r\n` is accepted). The
//! server answers every command with exactly one line, `ok [text]` or
//! `err message`, in order. Lines starting with `!` are events the
//! machine raised on its own and may arrive at any time; lines starting
//! with `#` are information -- the banner on connect, and the body of a
//! reply that takes more than a line (`help`, `dis`), which comes ahead
//! of that reply's `ok`. Addresses and
//! values are hex, bare or with `0x`; counts are decimal; register names
//! are case-insensitive. Output hex is bare, lower case and zero-padded
//! to the register's width, as in `--trace`.
//!
//! | command | reply | |
//! |---|---|---|
//! | `status` | `ok state=running\|halted [reason=R] pc=HEX insns=N` | `insns` counts instructions since the run began |
//! | `halt` | the `status` line | plus `! stopped reason=request` if the machine was moving |
//! | `run` | `ok` | resumes; a step budget in progress is superseded |
//! | `step [N]` | `ok`, then `! stopped reason=step` | N decimal, default 1 |
//! | `reset` | `ok`, then `! stopped reason=reset` | the core's reset; the machine stays halted |
//! | `regs` | `ok NAME=HEX ...` | every register, the trace line's first |
//! | `reg NAME` | `ok NAME=HEX` | |
//! | `set NAME HEX` | `ok NAME=HEX` | masked to the register's width |
//! | `mem ADDR LEN` | `ok B B ...` | bus bytes at byte address ADDR; at most 256; `err no memory at HEX` if any byte is a device register or unmapped |
//! | `memw ADDR LEN` | `ok W W ...` | 16-bit words at core-unit address ADDR, in the core's byte order (the 703: a word address, big-endian); at most 128 |
//! | `write ADDR B...` | `ok` | bytes to byte address ADDR, through the guest's own write; `err rom at HEX` or `err no memory at HEX` for a byte the machine would drop |
//! | `writew ADDR W...` | `ok` | words to core-unit address ADDR |
//! | `break ADDR` / `unbreak ADDR` | `ok` | ADDR in core units, the same as `pc` |
//! | `breaks` | `ok HEX ...` | |
//! | `watch ADDR [LEN]` / `unwatch ADDR` | `ok` | stop after an instruction the cpu runs writes into LEN bus bytes (decimal, default 1) from byte address ADDR, as `mem` addresses them; a device's own writes into memory (the 703's disc) are not seen |
//! | `watches` | `ok HEX:LEN ...` | |
//! | `history [N]` | `# ` lines, then `ok` | the PCs the last N steps began at (default 16, at most 1024), oldest first, as `dis` lists them -- a step that took an interrupt shows the instruction it interrupted, and the listing is of memory as it is now, so code that has since changed reads as it is |
//! | `dis ADDR [N]` | `# ` lines, then `ok` | N instructions (default 1, at most 64) from ADDR in core units: `# ADDR  RAW  TEXT` each, RAW in the core's units, TEXT in its assembler's syntax; stops early at a byte that is not memory, and `err` if the first is not |
//! | `key TEXT` | `ok` | the rest of the line, unescaped, as keystrokes; `\r` is Return |
//! | `disk DRIVE PATH` | `ok` | put the image at PATH (the rest of the line) in DRIVE, a letter or a number; `err` with the reason if the machine refuses it, and the drive keeps what it had |
//! | `eject DRIVE` | `ok` | empty the drive |
//! | `savedisk DRIVE PATH` | `ok` | the disk in DRIVE (a letter, or a number: the 703's disc unit) to a new file at PATH; never over a file that is there. How a disk a restore put back in memory is kept |
//! | `tape READER PATH` | `ok` | thread the file at PATH, a frame to the byte, through paper tape reader READER (a number; the 703: 0 the high speed reader, 1 the console teletype's own); the reader goes on doing whatever the program had it doing |
//! | `savetape PATH` | `ok` | tear off what the paper tape punch has punched and write it to a new file at PATH; never over a file that is there, and then the tape stays in the punch |
//! | `ttypunch on` | `ok` | switch on the punch in the console teletype, as its operator did: it punches everything the teletype prints from here on, all eight channels, echoed keys included (the 703) |
//! | `ttypunch off PATH` | `ok` | switch it off and write its tape to a new file at PATH; never over a file that is there, and then it stays on; `err` if it is off |
//! | `snapshot PATH` | `ok` | the whole machine into the file at PATH (the rest of the line); see `crate::snapshot` |
//! | `restore PATH` | `ok`, then `! stopped reason=restore` | the machine back as the snapshot at PATH has it, halted; breakpoints and watches stay, the history is emptied; `err` with the reason, and the machine as it was, if the snapshot is not of this machine or will not load |
//! | `screenshot [WINDOW] PATH` | `ok W x H` | the window as it draws itself, at its own size whatever its zoom, into a PNG at PATH; over an older PNG, but over no other file. WINDOW is `panel`, `panel8e`, `tty` (the console's), `tty1` and up, `tape`, `vt100` or `screen` (the Kaypro's, the DECmate II's), and is wanted only with several open |
//! | `backlog` | `ok TEXT` | the last 16 KiB of guest output, escaped |
//! | `wait out TEXT` | `ok` | block until the guest has printed TEXT, escaped as `key`'s is, after the last text a `wait out` found -- for a socket's client, after it connected -- so a prompt that comes round again is waited for again; looks back no further than the backlog holds |
//! | `wait quiet [MS]` | `ok` | block until the guest has printed nothing for MS milliseconds (decimal, default 300); what it had printed by then is behind the next `wait out` |
//! | `wait stopped` | the `status` line | block until the machine is halted; at once if it is |
//! | `timeout SECONDS` | `ok` | the most each `wait` that follows may take before it is an `err`: 60 to begin with, 0 for no limit |
//! | `echo TEXT` | `# TEXT`, then `ok` | |
//! | `help` | `# ...` lines, then `ok` | |
//! | `quit` | `ok`, then the connection closes | the machine runs on |
//! | `kill` | `ok` | shuts the emulator down; `! exit` follows |
//!
//! Events: `! stopped reason=(request|step|break|hlt|badop|reset|restore|watch)
//! pc=HEX [by=HEX addr=HEX val=HEX] [insn=TEXT]` whenever the machine goes
//! from moving to halted -- `by`, `addr` and `val` for a watch: the PC the
//! step that wrote began at, the first watched byte it wrote and what it
//! wrote there, the machine stopping once that step is done. `by` is the
//! instruction that wrote, or, when the step took an interrupt, the one it
//! interrupted, whose entry did the stacking -- `insn`
//! the instruction at the PC, last on the line and running to its end,
//! since it has spaces in it; `! out TEXT` for guest
//! serial output, escaped, consecutive bytes folded into one line; `! exit
//! reason=(shutdown|limit|halted|badop|loop)` when the run loop returns.
//!
//! Escaping, the same both ways: printable ASCII stands for itself, `\\`
//! `\r` `\n` `\t` for those bytes, `\xHH` for anything else.
//!
//! Breakpoints are checked on the PC the machine stands in front of, so
//! `run` from a breakpoint executes the instruction there. With a debug
//! port the machine's stop policy is the panel's: HLT and a bad opcode
//! halt and raise `! stopped` rather than ending the process, so the
//! state is there to inspect even when nobody was attached yet; a dead
//! branch-to-self keeps running (`halt` is the way out). The machine
//! starts running unless `--halt` is given -- a harness that must not
//! miss the first character of output starts halted, connects, and sends
//! `run`. One client at a time: a later connection takes the events and
//! output away from an earlier one.

pub mod direct;
pub mod protocol;
// a Unix socket: not in a wasm build
#[cfg(not(target_arch = "wasm32"))]
pub mod server;
// threads and a wall clock: not in a wasm build
#[cfg(not(target_arch = "wasm32"))]
pub mod session;
pub mod watch;

use crate::cpu::Register;
use crate::emulator::ExitReason;
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// One thing the debugger asks the run loop to do. Addresses in `Peek` and
/// `Poke` are bus bytes; those in the `Words` forms and the breakpoints are
/// in the core's own units (`Cpu::addressing`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugOp {
    Status,
    Halt,
    Run,
    Step(u32),
    Reset,
    Regs,
    GetReg(String),
    SetReg(String, u32),
    Peek { addr: u32, len: u32 },
    Poke { addr: u32, bytes: Vec<u8> },
    PeekWords { addr: u32, len: u32 },
    PokeWords { addr: u32, words: Vec<u16> },
    AddBreak(u32),
    RemoveBreak(u32),
    Breaks,
    /// `count` instructions from `addr`, in core units.
    Disassemble { addr: u32, count: u32 },
    /// The PCs the last N steps began at.
    History(u32),
    /// Stop after an instruction that writes into `len` bus bytes from
    /// `addr`; a second watch at the same address replaces the first.
    AddWatch { addr: u32, len: u32 },
    RemoveWatch(u32),
    Watches,
    /// The disk in `drive` out to a new file.
    SaveDisk { drive: usize, path: PathBuf },
    /// The whole machine into a file, and back (`crate::snapshot`).
    Snapshot(PathBuf),
    Restore(PathBuf),
    /// The image at `path` into `drive`, or `None` to empty it -- the
    /// window's drive door, from the port. The run loop opens the file
    /// and the machine judges it.
    ChangeDisk { drive: usize, path: Option<PathBuf> },
    /// The file at `path` as the paper tape in `reader`.
    LoadTape { reader: usize, path: PathBuf },
    /// What the punch has punched, torn off and written to a new file.
    SaveTape(PathBuf),
    /// The punch in the console teletype switched on, or off and its tape
    /// written to a new file.
    TtyPunchOn,
    TtyPunchOff(PathBuf),
}

/// A request and the channel its reply goes back on.
pub struct DebugRequest {
    pub op: DebugOp,
    pub reply: Sender<DebugReply>,
}

/// Why the machine is halted.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// A HALT from the debugger or the panel.
    Request,
    /// A step budget ran out.
    Step,
    /// The PC reached a breakpoint.
    Break,
    /// The guest executed HLT.
    Hlt,
    /// The guest hit an opcode the core doesn't implement.
    BadOpcode,
    /// An instruction wrote into a watch.
    Watch,
    /// RESET, which leaves the machine halted.
    Reset,
    /// A snapshot loaded, which leaves the machine halted.
    Restore,
}

impl StopReason {
    pub fn name(self) -> &'static str {
        match self {
            StopReason::Request => "request",
            StopReason::Step => "step",
            StopReason::Break => "break",
            StopReason::Hlt => "hlt",
            StopReason::BadOpcode => "badop",
            StopReason::Watch => "watch",
            StopReason::Reset => "reset",
            StopReason::Restore => "restore",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugReply {
    Ok,
    Err(String),
    Status { halted: bool, reason: Option<StopReason>, pc: u32, insns: u64 },
    Registers(Vec<Register>),
    Register(Register),
    Bytes(Vec<u8>),
    Words(Vec<u16>),
    Breaks(Vec<u32>),
    Watches(Vec<watch::Watch>),
    Disassembly(Vec<DisLine>),
}

/// One instruction of a `dis` listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisLine {
    pub addr: u32,
    /// The instruction's units as they sit in memory: bytes, or the 703's
    /// words.
    pub raw: Vec<u16>,
    /// Hex digits to a unit.
    pub digits: usize,
    pub text: String,
}

/// What a watch caught: the PC the step that wrote began at (`by`) and the
/// first watched byte it wrote.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WatchStop {
    pub by: u32,
    pub addr: u32,
    pub val: u8,
}

/// Something the machine did on its own, as opposed to a reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugEvent {
    /// The machine went from running (or stepping) to halted, in front of
    /// `insn` when the core can read it; `watch` says what a watch caught.
    Stopped { reason: StopReason, pc: u32, insn: Option<String>, watch: Option<WatchStop> },
    /// The run loop returned; the process is on its way out.
    Exit(ExitReason),
}

/// One item on its way to the client: guest serial output, an event, or
/// a line the server composed itself (a reply, the banner).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outbound {
    Output(Vec<u8>),
    Event(DebugEvent),
    Line(String),
}

/// How much guest output the sink keeps for a client that attaches late.
pub const BACKLOG_BYTES: usize = 16 * 1024;

#[derive(Default)]
struct SinkInner {
    client: Option<Sender<Outbound>>,
    /// Attachments so far; the current one's number.
    attachments: u64,
    backlog: VecDeque<u8>,
    /// Bytes of guest output ever, so the backlog's last byte is at offset
    /// `total - 1` of everything the guest has printed.
    total: u64,
    /// Stop events so far.
    stops: u64,
    /// The run loop has returned.
    exited: bool,
}

#[derive(Default)]
struct SinkShared {
    inner: Mutex<SinkInner>,
    /// Signalled on output and on every event, for [`DebugSink::wait`].
    changed: Condvar,
}

/// What a waiter sees of the sink while deciding whether it is done.
pub struct SinkView<'a>(&'a SinkInner);

impl SinkView<'_> {
    /// Bytes of guest output ever.
    pub fn total(&self) -> u64 {
        self.0.total
    }

    /// Stop events so far.
    pub fn stops(&self) -> u64 {
        self.0.stops
    }

    /// Whether the run loop has returned: nothing more will come.
    pub fn exited(&self) -> bool {
        self.0.exited
    }

    /// The guest's output from offset `from` of everything it has printed,
    /// or as much of that as the backlog still holds, with the offset the
    /// bytes returned begin at.
    pub fn output_from(&self, from: u64) -> (u64, Vec<u8>) {
        let held = self.0.backlog.len() as u64;
        let start = from.clamp(self.0.total - held, self.0.total);
        let skip = (start - (self.0.total - held)) as usize;
        (start, self.0.backlog.iter().skip(skip).copied().collect())
    }
}

/// Why a [`DebugSink::wait`] ended without what it waited for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WaitEnd {
    /// The deadline passed.
    Timeout,
    /// The emulator is shutting down.
    Shutdown,
}

/// How often a wait looks at the shutdown flag and its deadline.
const WAIT_POLL: Duration = Duration::from_millis(50);
/// How long a waiter that was woken and is not done stays away, so a burst
/// of output is looked at once rather than a byte at a time.
const WAIT_SETTLE: Duration = Duration::from_millis(1);

/// The machine's side of the port: the run loop and the console tap write
/// here, and whichever client is attached reads. Output is kept in a
/// bounded backlog whether or not anyone is attached, so a debugger
/// arriving at a stuck machine can still ask what it printed last; it is
/// not replayed on attach, since a client pattern-matching live output
/// must not see stale bytes mixed into it.
#[derive(Clone, Default)]
pub struct DebugSink(Arc<SinkShared>);

impl DebugSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// Guest serial output, from the console tap on the CPU thread.
    pub fn output(&self, bytes: &[u8]) {
        let mut inner = self.0.inner.lock().unwrap();
        for &b in bytes {
            if inner.backlog.len() == BACKLOG_BYTES {
                inner.backlog.pop_front();
            }
            inner.backlog.push_back(b);
        }
        inner.total += bytes.len() as u64;
        Self::deliver(&mut inner, Outbound::Output(bytes.to_vec()));
        drop(inner);
        self.0.changed.notify_all();
    }

    /// A stop or exit event, from the run loop.
    pub fn event(&self, ev: DebugEvent) {
        let mut inner = self.0.inner.lock().unwrap();
        match ev {
            DebugEvent::Stopped { .. } => inner.stops += 1,
            DebugEvent::Exit(_) => inner.exited = true,
        }
        Self::deliver(&mut inner, Outbound::Event(ev));
        drop(inner);
        self.0.changed.notify_all();
    }

    /// Bytes of guest output ever: where a reader that wants only what
    /// comes next begins.
    pub fn total(&self) -> u64 {
        self.0.inner.lock().unwrap().total
    }

    /// Stop events so far.
    pub fn stops(&self) -> u64 {
        self.0.inner.lock().unwrap().stops
    }

    /// Block until `done` answers, looking again whenever the guest prints
    /// or an event is raised: the output the guest has printed is the
    /// backlog, so nothing a waiter looks for is lost between two waits.
    /// Ends early at `deadline` or when the `shutdown` flag goes up.
    pub fn wait<T>(
        &self,
        deadline: Option<Instant>,
        shutdown: &AtomicBool,
        mut done: impl FnMut(&SinkView) -> Option<T>,
    ) -> Result<T, WaitEnd> {
        let mut inner = self.0.inner.lock().unwrap();
        loop {
            if let Some(result) = done(&SinkView(&inner)) {
                return Ok(result);
            }
            if shutdown.load(Ordering::SeqCst) {
                return Err(WaitEnd::Shutdown);
            }
            let now = Instant::now();
            let left = match deadline {
                Some(d) if now >= d => return Err(WaitEnd::Timeout),
                Some(d) => (d - now).min(WAIT_POLL),
                None => WAIT_POLL,
            };
            let (guard, timeout) = self.0.changed.wait_timeout(inner, left).unwrap();
            inner = guard;
            if !timeout.timed_out() {
                // let the rest of a burst arrive before looking
                drop(inner);
                std::thread::sleep(WAIT_SETTLE);
                inner = self.0.inner.lock().unwrap();
            }
        }
    }

    /// A client whose channel has gone away is simply forgotten.
    fn deliver(inner: &mut SinkInner, item: Outbound) {
        if let Some(client) = &inner.client {
            if client.send(item).is_err() {
                inner.client = None;
            }
        }
    }

    /// Make `tx` the client. One at a time: a later attach replaces an
    /// earlier one, whose sender is dropped here. Returns the attachment's
    /// number, which is what `detach` takes: a connection going away must
    /// not detach the client that replaced it.
    pub fn attach(&self, tx: Sender<Outbound>) -> u64 {
        let mut inner = self.0.inner.lock().unwrap();
        inner.client = Some(tx);
        inner.attachments += 1;
        inner.attachments
    }

    /// Drop the client, if `attachment` is still the current one.
    pub fn detach(&self, attachment: u64) {
        let mut inner = self.0.inner.lock().unwrap();
        if inner.attachments == attachment {
            inner.client = None;
        }
    }

    pub fn is_attached(&self) -> bool {
        self.0.inner.lock().unwrap().client.is_some()
    }

    /// The last `BACKLOG_BYTES` of guest output.
    pub fn backlog(&self) -> Vec<u8> {
        self.0.inner.lock().unwrap().backlog.iter().copied().collect()
    }
}

/// The `Write` the console endpoint's tap is given: every byte of serial
/// output lands in the sink.
pub struct TapWriter(pub DebugSink);

impl Write for TapWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.output(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn the_backlog_keeps_the_last_bytes_and_a_client_gets_live_output() {
        let sink = DebugSink::new();
        let filler = vec![b'x'; BACKLOG_BYTES];
        sink.output(&filler);
        sink.output(b"tail");
        let backlog = sink.backlog();
        assert_eq!(backlog.len(), BACKLOG_BYTES);
        assert_eq!(&backlog[BACKLOG_BYTES - 4..], b"tail");

        let (tx, rx) = mpsc::channel();
        sink.attach(tx);
        assert!(rx.try_recv().is_err(), "the backlog is not replayed on attach");
        sink.output(b"live");
        sink.event(DebugEvent::Exit(ExitReason::Halted));
        assert_eq!(rx.try_recv().unwrap(), Outbound::Output(b"live".to_vec()));
        assert_eq!(rx.try_recv().unwrap(), Outbound::Event(DebugEvent::Exit(ExitReason::Halted)));
    }

    #[test]
    fn detaching_drops_output_but_keeps_the_backlog() {
        let sink = DebugSink::new();
        let (tx, rx) = mpsc::channel();
        let first = sink.attach(tx);
        assert!(sink.is_attached());
        sink.detach(first);
        assert!(!sink.is_attached());
        TapWriter(sink.clone()).write_all(b"gone").unwrap();
        assert!(rx.try_recv().is_err());
        assert_eq!(sink.backlog(), b"gone");
    }

    /// A connection that ends after another has attached must not take
    /// the newer client with it.
    #[test]
    fn a_stale_detach_leaves_the_newer_client_attached() {
        let sink = DebugSink::new();
        let (tx1, _rx1) = mpsc::channel();
        let (tx2, rx2) = mpsc::channel();
        let first = sink.attach(tx1);
        let _second = sink.attach(tx2);
        sink.detach(first);
        assert!(sink.is_attached());
        sink.output(b"!");
        assert_eq!(rx2.try_recv().unwrap(), Outbound::Output(b"!".to_vec()));
    }

    /// A waiter is woken by output and by events, sees the output by its
    /// offset in everything printed, and gives up at its deadline or on
    /// shutdown.
    #[test]
    fn a_wait_sees_output_by_offset_and_ends_at_its_deadline() {
        let sink = DebugSink::new();
        let shutdown = AtomicBool::new(false);
        sink.output(b"READY\r\n");
        let found = |v: &SinkView, from: u64, needle: &[u8]| {
            let (start, bytes) = v.output_from(from);
            bytes.windows(needle.len()).position(|w| w == needle).map(|i| start + (i + needle.len()) as u64)
        };
        // already there: no blocking
        assert_eq!(sink.wait(None, &shutdown, |v| found(v, 0, b"READY")), Ok(5));
        // from past it, not there, and the deadline ends the wait
        let soon = Some(Instant::now() + Duration::from_millis(30));
        assert_eq!(sink.wait(soon, &shutdown, |v| found(v, 5, b"READY")), Err(WaitEnd::Timeout));
        // another thread's output wakes it
        let printer = sink.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            printer.output(b"? READY");
        });
        let later = Some(Instant::now() + Duration::from_secs(10));
        assert_eq!(sink.wait(later, &shutdown, |v| found(v, 5, b"READY")), Ok(14));
        t.join().unwrap();
        // a stop is counted, an exit is seen, and shutdown ends a wait
        sink.event(DebugEvent::Stopped { reason: StopReason::Break, pc: 0, insn: None, watch: None });
        assert_eq!(sink.stops(), 1);
        sink.event(DebugEvent::Exit(ExitReason::Halted));
        assert_eq!(sink.wait(None, &shutdown, |v| v.exited().then_some(())), Ok(()));
        shutdown.store(true, Ordering::SeqCst);
        assert_eq!(sink.wait(None, &shutdown, |_| None::<()>), Err(WaitEnd::Shutdown));
    }

    /// An offset the backlog no longer holds reads from where it begins.
    #[test]
    fn output_older_than_the_backlog_reads_from_its_start() {
        let sink = DebugSink::new();
        sink.output(&vec![b'x'; BACKLOG_BYTES]);
        sink.output(b"tail");
        let shutdown = AtomicBool::new(false);
        let (start, bytes) = sink.wait(None, &shutdown, |v| Some(v.output_from(0))).unwrap();
        assert_eq!((start, bytes.len()), (4, BACKLOG_BYTES));
        let (start, bytes) = sink.wait(None, &shutdown, |v| Some(v.output_from(u64::MAX))).unwrap();
        assert_eq!((start, bytes.len()), (BACKLOG_BYTES as u64 + 4, 0));
    }

    /// A client that hung up is forgotten on the next delivery, so a dead
    /// channel never stalls the CPU thread or leaks.
    #[test]
    fn a_dead_client_is_forgotten() {
        let sink = DebugSink::new();
        let (tx, rx) = mpsc::channel();
        sink.attach(tx);
        drop(rx);
        sink.output(b"?");
        assert!(!sink.is_attached());
    }
}
