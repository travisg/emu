// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The console, split across the thread boundary.
//!
//! The C++ `Console` is a single object touched by both threads, with the
//! machine registering a callback that the console thread invokes directly
//! into device state (which is how the RC2014 SIO race, `753dd4b`, happened).
//!
//! Here it splits in two:
//!
//! - [`ConsoleFrontend`] runs on the main thread, owns the terminal, and
//!   *sends* keystrokes.
//! - [`ConsoleEndpoint`] lives inside the machine on the CPU thread and
//!   *receives* them.
//!
//! Nothing is shared, so the equivalent race is unrepresentable rather than
//! merely avoided.

use std::cell::Cell;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, SendError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};

// The frontends draw with SDL and drive a terminal, so a wasm build has
// none of them; the models they draw from (panel, rack, paper) stay.
pub mod decmate_view;
#[cfg(not(target_arch = "wasm32"))]
pub mod decmate_window;
#[cfg(not(target_arch = "wasm32"))]
pub mod lk201_window;
pub mod drive_strip;
pub(crate) mod lamps;
pub mod panel680;
pub mod panel703;
pub mod panel8800;
pub mod panel8e;
pub mod panel8i;
pub mod paper;
pub mod paper_view;
#[cfg(not(target_arch = "wasm32"))]
pub mod sdl;
#[cfg(not(target_arch = "wasm32"))]
pub mod serial;
pub mod screenshot;
pub mod surface;
pub mod tape_view;
#[cfg(not(target_arch = "wasm32"))]
pub mod terminal;
#[cfg(not(target_arch = "wasm32"))]
pub mod tty33;
pub mod tty33_font;
pub mod vt100;
pub mod vt100_font;
pub mod vt100_view;
#[cfg(not(target_arch = "wasm32"))]
pub mod vt100_window;
#[cfg(not(target_arch = "wasm32"))]
pub mod windows;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod zoom;

pub use paper::Paper;

/// The CPU-thread half of the console: keyboard in, serial out.
pub struct ConsoleEndpoint {
    rx: Receiver<u8>,
    out: Box<dyn Write + Send>,
    /// A second sink that sees every byte `out` does -- the debug port's
    /// view of the serial output. Separate from `out` so that retargeting
    /// the output (the teletype window) leaves the tap in place.
    tap: Option<Box<dyn Write + Send>>,
}

impl ConsoleEndpoint {
    pub fn new(rx: Receiver<u8>, out: Box<dyn Write + Send>) -> Self {
        ConsoleEndpoint { rx, out, tap: None }
    }

    /// Next queued keystroke, if any. Never blocks -- a UART poll must not
    /// stall the CPU.
    pub fn try_next_char(&mut self) -> Option<u8> {
        match self.rx.try_recv() {
            Ok(c) => Some(c),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }

    /// Emit a byte of serial output. Flushed immediately, as the C++
    /// `Console::Putchar` does, so guest output isn't held in a buffer while
    /// the guest waits for a response to it.
    pub fn put_char(&mut self, c: u8) {
        let _ = self.out.write_all(&[c]);
        let _ = self.out.flush();
        if let Some(tap) = self.tap.as_mut() {
            let _ = tap.write_all(&[c]);
            let _ = tap.flush();
        }
    }

    /// Replace the output sink. The endpoint is built in `main` -- before
    /// the factory has parsed the subsystem tokens -- with stdout as its
    /// sink; a factory that routes the serial output somewhere else (a
    /// teletype window) swaps its sink in here before the machine
    /// consumes the endpoint. The tap, if any, stays.
    pub fn set_output(&mut self, out: Box<dyn Write + Send>) {
        self.out = out;
    }

    /// Install the tap. Installed in `main` before the factory runs, so a
    /// factory's `set_output` cannot displace it.
    pub fn set_tap(&mut self, tap: Box<dyn Write + Send>) {
        self.tap = Some(tap);
    }
}

/// The main-thread half. `run` blocks until the user asks to quit or the CPU
/// side sets the shutdown flag.
pub trait ConsoleFrontend {
    fn run(&mut self, shutdown: Arc<AtomicBool>);

    /// Give the frontend what its terminal needs to be the emulator's own
    /// console; one with no terminal drops it.
    #[cfg(not(target_arch = "wasm32"))]
    fn set_console(&mut self, _console: terminal::Console) {}

    /// Where to ask for a picture of one of its windows, if it has any.
    fn windows(&self) -> Option<Sender<screenshot::Request>> {
        None
    }

    /// Whether the end of the terminal's input ends the run. It does
    /// unless the machine is being driven by commands, which say
    /// themselves when it ends: then a closed stdin is only a keyboard
    /// nobody is at.
    fn set_end_of_input_exits(&mut self, _exits: bool) {}
}

/// A bell the machine rings and a frontend sounds: a count of rings, which
/// the frontend compares with the last it heard. Rung on the CPU thread,
/// heard on the main thread; a count rather than a flag, so no ring is
/// lost between two looks however close together they come.
#[derive(Clone, Default)]
pub struct Bell(Arc<AtomicU32>);

impl Bell {
    pub fn ring(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    /// How many times it has rung.
    pub fn rings(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }
}

/// A character-mode framebuffer shared between the CPU thread (which writes
/// it through the bus) and a display frontend on the main thread (which reads
/// it when the dirty flag is set).
///
/// This is the Rust shape of the C++ `mVideoLock` + `mNeedsRefresh` fix in
/// `043e199`: the mutex is the only way to reach the bytes, so the race that
/// fix closed is unrepresentable here rather than merely avoided.
#[derive(Clone)]
pub struct VideoBuffer {
    ram: Arc<Mutex<Vec<u8>>>,
    dirty: Arc<AtomicBool>,
}

impl VideoBuffer {
    pub fn new(size: usize) -> Self {
        VideoBuffer {
            ram: Arc::new(Mutex::new(vec![0; size])),
            dirty: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn size(&self) -> usize {
        self.ram.lock().unwrap().len()
    }

    /// The whole of it, for a snapshot.
    pub fn contents(&self) -> Vec<u8> {
        self.ram.lock().unwrap().clone()
    }

    /// All of it back from a snapshot, which must be the size it is, and
    /// the frame redrawn.
    pub fn set_contents(&self, bytes: &[u8]) -> Result<(), String> {
        let mut ram = self.ram.lock().unwrap();
        if bytes.len() != ram.len() {
            return Err(format!("video ram: {} bytes where {} were expected", bytes.len(), ram.len()));
        }
        ram.copy_from_slice(bytes);
        self.dirty.store(true, Ordering::Release);
        Ok(())
    }

    /// CPU-side read through the bus.
    pub fn read(&self, offset: usize) -> u8 {
        let ram = self.ram.lock().unwrap();
        ram[offset % ram.len()]
    }

    /// CPU-side write through the bus. Marks the frame dirty.
    pub fn write(&self, offset: usize, val: u8) {
        {
            let mut ram = self.ram.lock().unwrap();
            let i = offset % ram.len();
            ram[i] = val;
        }
        self.dirty.store(true, Ordering::Release);
    }

    /// Frontend-side: run `f` over the whole framebuffer under the lock.
    pub fn with_ram<R>(&self, f: impl FnOnce(&[u8]) -> R) -> R {
        let ram = self.ram.lock().unwrap();
        f(&ram)
    }

    /// Frontend-side: consume the dirty flag. True if a redraw is due.
    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }
}

/// The six positions of the 703 panel's DISPLAY SELECTOR rotary (manual
/// 5-2), in the order they sit around the knob in figure 5-1. The knob is
/// frontend-local state: the core publishes all six sources every step and
/// the frontend picks one to light, which is why the manual can say the
/// selector "can be changed while the program is running".
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Selector {
    /// Machine status: EXR in indicators 0-4, ADFNEG 5, ADFEQL 6, overflow
    /// 7, local/global 8, the sequence register in 12-15.
    Ms,
    /// Instruction register, indicators 0-7.
    In,
    /// Memory address register.
    Ma,
    /// Memory buffer register.
    Mb,
    /// Index register.
    Ix,
    /// Accumulator.
    Ac,
}

/// The 703 front panel's wiring into the machine (manual section 5): the
/// lamp state the core publishes after every step, and the four SENSE
/// toggles the frontend flips and the sense skips read back.
///
/// The same shape as [`VideoBuffer`] -- a `Clone` handle over shared cells,
/// written on the CPU thread, read at frame rate on the main thread -- but
/// plain atomics instead of a mutex: every cell is an independent sampled
/// value with nothing to keep consistent against anything else, so all
/// accesses are `Relaxed` and the core never takes a lock. The frontend
/// only reads through the accessors below; a later lamp model (averaging
/// how long each bit spent lit, the way an incandescent bulb does) replaces
/// the point-sampled cells behind the same API.
#[derive(Clone, Default)]
pub struct PanelState(Arc<PanelInner>);

#[derive(Default)]
struct PanelInner {
    /// PROGRAM COUNTER row, always live (5-1). 15 bits.
    pcr: AtomicU16,
    acr: AtomicU16,
    ixr: AtomicU16,
    /// Last byte address strobed on the bus, instruction fetches included.
    mar: AtomicU16,
    /// Last word through the memory buffer.
    mbr: AtomicU16,
    /// Opcode byte of the last instruction fetched (5-2 puts the
    /// instruction register in indicators 0-7).
    inr: AtomicU8,
    /// The MS position's whole word, packed by the core.
    msw: AtomicU16,
    /// SENSE toggles, bit n = switch n, set = up = true. Skips take the
    /// *false* position (5-4), so all-clear preserves the no-panel
    /// behaviour of every sense skip skipping.
    sense: AtomicU8,
    /// Whether the machine sits halted at the panel, published by the run
    /// loop (the only place that knows -- HLT and bad opcodes halt there
    /// too, not just the switch). Drives the HALT indicator's red lens.
    halted: AtomicBool,

    /// Lamp on-time accumulators, for rendering the lamps as incandescent
    /// bulbs rather than point samples: for each lamp source (PC row plus
    /// the six selector positions, indexed by [`PanelState::accumulate`]'s
    /// convention) and each indicator, the number of clock cycles that bit
    /// has spent set; and the total cycles accumulated. All monotonic --
    /// the frontend diffs snapshots rather than resetting anything, so
    /// there is no read-modify-write race across the thread boundary.
    on: [[AtomicU64; 16]; 7],
    on_cycles: AtomicU64,
}

/// One frame's view of a lamp source: the per-indicator on-cycle counters
/// and the total cycles, both monotonic since power-on. Duty over an
/// interval is the ratio of the deltas of two snapshots.
#[derive(Copy, Clone, Default)]
pub struct LampSnapshot {
    pub bits: [u64; 16],
    pub cycles: u64,
}

impl PanelState {
    pub fn new() -> Self {
        Self::default()
    }

    // -- the CPU-thread side, called by the core ---------------------------

    pub fn set_registers(&self, pcr: u16, acr: u16, ixr: u16, msw: u16) {
        self.0.pcr.store(pcr, Ordering::Relaxed);
        self.0.acr.store(acr, Ordering::Relaxed);
        self.0.ixr.store(ixr, Ordering::Relaxed);
        self.0.msw.store(msw, Ordering::Relaxed);
    }

    pub fn set_memory(&self, mar: u16, mbr: u16) {
        self.0.mar.store(mar, Ordering::Relaxed);
        self.0.mbr.store(mbr, Ordering::Relaxed);
    }

    pub fn set_instruction(&self, inr: u8) {
        self.0.inr.store(inr, Ordering::Relaxed);
    }

    /// The position of SENSE toggle `n` (0-3): true = up.
    pub fn sense(&self, n: u8) -> bool {
        self.0.sense.load(Ordering::Relaxed) & (1 << n) != 0
    }

    /// Flip one bit of the memory buffer by indicator number (0 = MSB).
    /// The MBR lives here rather than in the core: the program's memory
    /// traffic and the operator's keying share it, exactly as they shared
    /// the real register. Only the CPU thread calls this.
    pub fn toggle_mbr_bit(&self, indicator: u8) {
        self.0.mbr.fetch_xor(0x8000 >> (indicator & 15), Ordering::Relaxed);
    }

    /// CPU-thread side: replace the memory buffer (the display CLEAR, and
    /// DISPLAY's read-back).
    pub fn set_mbr(&self, v: u16) {
        self.0.mbr.store(v, Ordering::Relaxed);
    }

    /// CPU-thread side, called by the `Emulator` on every run-state change:
    /// the machine is sitting halted at the panel. Not derivable frontend-
    /// side from the cycle accumulators -- under a slow `--throttle` a
    /// *running* machine has whole frames with no cycles in them.
    pub fn set_halted(&self, halted: bool) {
        self.0.halted.store(halted, Ordering::Relaxed);
    }

    /// Charge `cycles` of on-time to every currently lit bit of every lamp
    /// source, reading the point-sample cells the core just published.
    /// Called once per executed step, *never* from a switch actuation --
    /// advancing the cycle total while halted would break the frontend's
    /// halted detection (delta cycles == 0 over a frame).
    ///
    /// Source indices: 0 = the PC row, 1.. = the six selector positions in
    /// `Selector` order. Cost is one relaxed fetch_add per *set* bit per
    /// step; if that ever matters it can batch in core-local counters and
    /// flush every N steps behind this same signature.
    pub fn accumulate(&self, cycles: u32) {
        let c = cycles as u64;
        if c == 0 {
            return;
        }
        let sources = [
            self.program_counter(),
            self.selected(Selector::Ms),
            self.selected(Selector::In),
            self.selected(Selector::Ma),
            self.selected(Selector::Mb),
            self.selected(Selector::Ix),
            self.selected(Selector::Ac),
        ];
        for (src, &value) in sources.iter().enumerate() {
            let mut bits = value;
            while bits != 0 {
                // indicator number: bit 0 is the MSB, as everywhere here
                let i = bits.leading_zeros() as usize;
                self.0.on[src][i].fetch_add(c, Ordering::Relaxed);
                bits &= !(0x8000 >> i);
            }
        }
        self.0.on_cycles.fetch_add(c, Ordering::Relaxed);
    }

    fn snapshot_source(&self, src: usize) -> LampSnapshot {
        let mut s = LampSnapshot { bits: [0; 16], cycles: self.0.on_cycles.load(Ordering::Relaxed) };
        for (i, ctr) in self.0.on[src].iter().enumerate() {
            s.bits[i] = ctr.load(Ordering::Relaxed);
        }
        s
    }

    /// Frontend-side: the PC row's accumulators.
    pub fn snapshot_pc(&self) -> LampSnapshot {
        self.snapshot_source(0)
    }

    /// Frontend-side: one selector position's accumulators.
    pub fn snapshot(&self, sel: Selector) -> LampSnapshot {
        self.snapshot_source(1 + sel as usize)
    }

    // -- the frontend side -------------------------------------------------

    pub fn program_counter(&self) -> u16 {
        self.0.pcr.load(Ordering::Relaxed)
    }

    /// The word behind the SELECTED DISPLAY row for one selector position.
    pub fn selected(&self, sel: Selector) -> u16 {
        match sel {
            Selector::Ms => self.0.msw.load(Ordering::Relaxed),
            Selector::In => (self.0.inr.load(Ordering::Relaxed) as u16) << 8,
            Selector::Ma => self.0.mar.load(Ordering::Relaxed),
            Selector::Mb => self.0.mbr.load(Ordering::Relaxed),
            Selector::Ix => self.0.ixr.load(Ordering::Relaxed),
            Selector::Ac => self.0.acr.load(Ordering::Relaxed),
        }
    }

    pub fn toggle_sense(&self, n: u8) {
        self.0.sense.fetch_xor(1 << n, Ordering::Relaxed);
    }

    /// All four SENSE toggles, bit n switch n, set = up.
    pub fn sense_switches(&self) -> u8 {
        self.0.sense.load(Ordering::Relaxed)
    }

    /// The debugger's hand on the toggles.
    pub fn set_sense_switches(&self, up: u8) {
        self.0.sense.store(up & 0xf, Ordering::Relaxed);
    }

    /// Frontend-side: is the machine halted at the panel? Lights the HALT
    /// indicator's red lens.
    pub fn halted(&self) -> bool {
        self.0.halted.load(Ordering::Relaxed)
    }
}

/// A front panel as the run loop sees it: a lamp for "halted at the
/// panel", which every run-state change is published to. Everything else
/// a panel shows comes from the core.
pub trait RunLamp: Send {
    fn set_halted(&self, halted: bool);
}

impl RunLamp for PanelState {
    fn set_halted(&self, halted: bool) {
        PanelState::set_halted(self, halted);
    }
}

/// The Altair 8800 front panel's lamp sources, in [`AltairPanel`]'s
/// accumulators: the address row, the data row (D7-D0 in indicators 8-15)
/// and the status row.
pub const ALTAIR_ADDRESS: usize = 0;
pub const ALTAIR_DATA: usize = 1;
pub const ALTAIR_STATUS: usize = 2;

/// The status row's lamps as indicator bits, bit 15 indicator 0, in the
/// order the panel has them left to right. All but INTE and PROT are the
/// 8080's status word, latched at the start of each machine cycle; WO
/// is its WO-bar, so the lamp is lit for every cycle that does not write.
pub mod altair_status {
    pub const INTE: u16 = 1 << 15;
    pub const PROT: u16 = 1 << 14;
    pub const MEMR: u16 = 1 << 13;
    pub const INP: u16 = 1 << 12;
    pub const M1: u16 = 1 << 11;
    pub const OUT: u16 = 1 << 10;
    pub const HLTA: u16 = 1 << 9;
    pub const STACK: u16 = 1 << 8;
    pub const WO: u16 = 1 << 7;
    pub const INT: u16 = 1 << 6;
}

/// An Altair front panel's wiring: the lamps the core feeds and the
/// toggles the window flips. The 8800's 8080 charges one per machine
/// cycle, its sixteen address/data toggles A15-A8 the sense switches `IN
/// 0xFF` reads; the 680b's 6800 one per bus access, with eight data
/// toggles of its own beside the sixteen address ones.
///
/// Same shape as [`PanelState`]: a `Clone` handle over relaxed atomics,
/// monotonic accumulators the frontend diffs a frame at a time. The core
/// batches its charges and flushes them every few hundred machine cycles,
/// so it touches the atomics a few thousand times a second, not millions.
#[derive(Clone, Default)]
pub struct AltairPanel(Arc<AltairPanelInner>);

#[derive(Default)]
struct AltairPanelInner {
    on: [[AtomicU64; 16]; 3],
    cycles: AtomicU64,
    /// What each row shows with the machine stopped: the next fetch's
    /// address, the byte there, and its status -- the 8080 sits in the
    /// wait state of that M1 cycle, which is what STOP does to it.
    stopped: [AtomicU16; 3],
    switches: AtomicU32,
    halted: AtomicBool,
}

impl AltairPanel {
    pub fn new() -> Self {
        Self::default()
    }

    // -- the CPU-thread side, called by the core ---------------------------

    /// Add a batch of per-indicator machine-cycle counts and the cycles
    /// they were counted over.
    pub fn flush(&self, counts: &[[u32; 16]; 3], cycles: u32) {
        for (src, row) in counts.iter().enumerate() {
            for (i, &n) in row.iter().enumerate() {
                if n != 0 {
                    self.0.on[src][i].fetch_add(n as u64, Ordering::Relaxed);
                }
            }
        }
        self.0.cycles.fetch_add(cycles as u64, Ordering::Relaxed);
    }

    pub fn set_stopped(&self, addr: u16, data: u8, status: u16) {
        self.0.stopped[ALTAIR_ADDRESS].store(addr, Ordering::Relaxed);
        self.0.stopped[ALTAIR_DATA].store(data as u16, Ordering::Relaxed);
        self.0.stopped[ALTAIR_STATUS].store(status, Ordering::Relaxed);
    }

    /// The toggles, set = up: bit n is An, for n up to 15, and bits
    /// 16-23 the 680b's data toggles D0-D7.
    pub fn switches(&self) -> u32 {
        self.0.switches.load(Ordering::Relaxed)
    }

    // -- the frontend side -------------------------------------------------

    /// Flip toggle `n`, numbered as [`switches`](Self::switches) has them.
    pub fn toggle_switch(&self, n: u8) {
        self.0.switches.fetch_xor(1 << (n & 31), Ordering::Relaxed);
    }

    pub fn snapshot(&self, src: usize) -> LampSnapshot {
        let mut s = LampSnapshot { bits: [0; 16], cycles: self.0.cycles.load(Ordering::Relaxed) };
        for (i, ctr) in self.0.on[src].iter().enumerate() {
            s.bits[i] = ctr.load(Ordering::Relaxed);
        }
        s
    }

    pub fn stopped(&self, src: usize) -> u16 {
        self.0.stopped[src].load(Ordering::Relaxed)
    }

    /// Stopped at the panel: the WAIT lamp, and what lets EXAMINE and
    /// DEPOSIT act, as they only do on a stopped machine.
    pub fn halted(&self) -> bool {
        self.0.halted.load(Ordering::Relaxed)
    }
}

impl RunLamp for AltairPanel {
    fn set_halted(&self, halted: bool) {
        self.0.halted.store(halted, Ordering::Relaxed);
    }
}

/// The rows of a [`Pdp8Panel`]. The first eight are the PDP-8/I's: five registers, the
/// accumulator's with the link above it; the data field's three lamps and
/// the instruction field's; the instruction lamps, AND the highest of
/// eight; and the major states, ION and PAUSE (`cpu::pdp8::state`).
pub const PDP8_PC: usize = 0;
pub const PDP8_MA: usize = 1;
pub const PDP8_MB: usize = 2;
pub const PDP8_LAC: usize = 3;
pub const PDP8_MQ: usize = 4;
pub const PDP8_FIELDS: usize = 5;
pub const PDP8_INST: usize = 6;
pub const PDP8_STATE: usize = 7;
/// The rows only the PDP-8/E's console has: the memory address with its
/// three bits of field above it, and the selector's STATE and STATUS. Its
/// other registers are the 8/I's rows.
pub const PDP8E_MA: usize = 8;
pub const PDP8E_STATE: usize = 9;
pub const PDP8E_STATUS: usize = 10;
/// The 8/I's again: the arithmetic element's step counter, five lamps.
pub const PDP8_SC: usize = 11;
pub const PDP8_ROWS: usize = 12;

/// The PDP-8's front panel's lamps and switches, shared as the Altair's
/// are: the core charges each lamp for every memory cycle its line was
/// high, in batches, and the frontend diffs the accumulators a frame at a
/// time. A row is sixteen indicators numbered as the Altair's are, from
/// the left: indicator i is the bit of weight 2^(15-i), so a row of twelve
/// lamps is the last twelve.
#[derive(Clone, Default)]
pub struct Pdp8Panel(Arc<Pdp8PanelInner>);

#[derive(Default)]
struct Pdp8PanelInner {
    on: [[AtomicU64; 16]; PDP8_ROWS],
    cycles: AtomicU64,
    /// What each row shows with the machine halted.
    stopped: [AtomicU16; PDP8_ROWS],
    /// The switch register, bit n the toggle of weight 2^n.
    switches: AtomicU16,
    /// The data field's three switches over the instruction field's.
    field_switches: AtomicU16,
    halted: AtomicBool,
}

impl Pdp8Panel {
    pub fn new() -> Self {
        Self::default()
    }

    // -- the CPU-thread side, called by the core ---------------------------

    /// Add a batch of per-lamp cycle counts and the cycles they were
    /// counted over.
    pub fn flush(&self, counts: &[[u32; 16]; PDP8_ROWS], cycles: u32) {
        for (row, counts) in counts.iter().enumerate() {
            for (i, &n) in counts.iter().enumerate() {
                if n != 0 {
                    self.0.on[row][i].fetch_add(n as u64, Ordering::Relaxed);
                }
            }
        }
        self.0.cycles.fetch_add(cycles as u64, Ordering::Relaxed);
    }

    pub fn set_stopped(&self, row: usize, value: u16) {
        self.0.stopped[row].store(value, Ordering::Relaxed);
    }

    /// The switch register.
    pub fn switches(&self) -> u16 {
        self.0.switches.load(Ordering::Relaxed)
    }

    pub fn set_switches(&self, value: u16) {
        self.0.switches.store(value & 0o7777, Ordering::Relaxed);
    }

    /// The field switches, data field then instruction field: two octal
    /// digits.
    pub fn field_switches(&self) -> u16 {
        self.0.field_switches.load(Ordering::Relaxed)
    }

    // -- the frontend side -------------------------------------------------

    /// Flip the switch register's toggle of weight 2^n.
    pub fn toggle_switch(&self, n: u8) {
        self.0.switches.fetch_xor(1 << (n % 12), Ordering::Relaxed);
    }

    /// Flip the field switch of weight 2^n: 5-3 the data field's, 2-0 the
    /// instruction field's.
    pub fn toggle_field_switch(&self, n: u8) {
        self.0.field_switches.fetch_xor(1 << (n % 6), Ordering::Relaxed);
    }

    pub fn snapshot(&self, row: usize) -> LampSnapshot {
        let mut s = LampSnapshot { bits: [0; 16], cycles: self.0.cycles.load(Ordering::Relaxed) };
        for (i, counter) in self.0.on[row].iter().enumerate() {
            s.bits[i] = counter.load(Ordering::Relaxed);
        }
        s
    }

    pub fn stopped(&self, row: usize) -> u16 {
        self.0.stopped[row].load(Ordering::Relaxed)
    }

    /// Halted: the RUN lamp is out, and the keys that act only on a halted
    /// machine act.
    pub fn halted(&self) -> bool {
        self.0.halted.load(Ordering::Relaxed)
    }
}

impl RunLamp for Pdp8Panel {
    fn set_halted(&self, halted: bool) {
        self.0.halted.store(halted, Ordering::Relaxed);
    }
}

/// A PDP-8 panel window's share of [`Display::Pdp8`].
pub struct Pdp8PanelDisplay {
    pub panel: Pdp8Panel,
    pub control: PanelControl,
}

/// Units in the 74601 disc rack. `dev/disc74601.rs` pins its `DISC_UNITS`
/// to this at compile time.
pub const RACK_UNITS: usize = 4;

/// The disc rack's lamps: ONLINE, READ and WRITE for each of the four
/// 74601 units, drawn below the console in the panel window. Same shape as
/// [`PanelState`] -- a `Clone` handle over relaxed atomics, written by the
/// disc controller on the CPU thread, read at frame rate -- and the
/// activity counters are monotonic on-cycle accumulators for the same
/// reason: the frontend diffs snapshots, so there is no read-modify-write
/// race across the thread boundary.
///
/// The op counters exist because cycle duty alone cannot show a `--fast-io`
/// transfer: it completes with zero cycles charged, inside a single poll.
/// A completion count that moved this frame is the frontend's cue to wink
/// the lamp anyway.
#[derive(Clone, Default)]
pub struct DiscRackState(Arc<DiscRackInner>);

#[derive(Default)]
struct DiscRackInner {
    /// A platter is mounted and spinning.
    online: [AtomicBool; RACK_UNITS],
    /// Cycles each unit has spent with a read (or verify -- the heads are
    /// reading) or write in flight. Monotonic.
    read_on: [AtomicU64; RACK_UNITS],
    write_on: [AtomicU64; RACK_UNITS],
    /// Completed operations per unit. Monotonic.
    read_ops: [AtomicU64; RACK_UNITS],
    write_ops: [AtomicU64; RACK_UNITS],
    /// Total cycles seen by the controller: the duty denominator.
    cycles: AtomicU64,
}

/// One frame's view of the rack. Duty over an interval is the ratio of the
/// deltas of two snapshots, exactly as with [`LampSnapshot`].
#[derive(Copy, Clone, Default)]
pub struct RackSnapshot {
    pub online: [bool; RACK_UNITS],
    pub read_on: [u64; RACK_UNITS],
    pub write_on: [u64; RACK_UNITS],
    pub read_ops: [u64; RACK_UNITS],
    pub write_ops: [u64; RACK_UNITS],
    pub cycles: u64,
}

impl DiscRackState {
    pub fn new() -> Self {
        Self::default()
    }

    // -- the CPU-thread side, called by the disc controller ----------------

    pub fn set_online(&self, unit: usize, online: bool) {
        self.0.online[unit].store(online, Ordering::Relaxed);
    }

    /// Advance the duty denominator: called on every controller poll,
    /// transfer in flight or not, so an idle lamp's duty decays toward zero
    /// instead of freezing at its last value.
    pub fn advance(&self, cycles: u32) {
        if cycles != 0 {
            self.0.cycles.fetch_add(cycles as u64, Ordering::Relaxed);
        }
    }

    /// Charge in-flight time to a unit's READ or WRITE lamp.
    pub fn charge(&self, unit: usize, write: bool, cycles: u32) {
        if cycles == 0 {
            return;
        }
        let ctr = if write { &self.0.write_on[unit] } else { &self.0.read_on[unit] };
        ctr.fetch_add(cycles as u64, Ordering::Relaxed);
    }

    /// Count a completed operation -- the `--fast-io` wink source.
    pub fn complete(&self, unit: usize, write: bool) {
        let ctr = if write { &self.0.write_ops[unit] } else { &self.0.read_ops[unit] };
        ctr.fetch_add(1, Ordering::Relaxed);
    }

    // -- the frontend side -------------------------------------------------

    pub fn snapshot(&self) -> RackSnapshot {
        let mut s = RackSnapshot { cycles: self.0.cycles.load(Ordering::Relaxed), ..Default::default() };
        for i in 0..RACK_UNITS {
            s.online[i] = self.0.online[i].load(Ordering::Relaxed);
            s.read_on[i] = self.0.read_on[i].load(Ordering::Relaxed);
            s.write_on[i] = self.0.write_on[i].load(Ordering::Relaxed);
            s.read_ops[i] = self.0.read_ops[i].load(Ordering::Relaxed);
            s.write_ops[i] = self.0.write_ops[i].load(Ordering::Relaxed);
        }
        s
    }
}

/// Frames of punched tape the [`TapeDeckState`] keeps for the window: far
/// more than it shows above the punch's head.
pub const PUNCH_TAIL: usize = 1024;

/// The 703's high speed reader and punch as the tape window shows them.
/// Same shape as [`DiscRackState`]: a `Clone` handle written by the devices
/// on the CPU thread and read at frame rate. The reader's tape is copied in
/// once a mount, and its position is a single store as each frame is read;
/// the punch keeps only the last [`PUNCH_TAIL`] frames here, with a count of
/// all of them. `changes` moves on every publish, so the window redraws only
/// when the tape has.
#[derive(Clone, Default)]
pub struct TapeDeckState(Arc<TapeDeckInner>);

#[derive(Default)]
struct TapeDeckInner {
    reader_tape: Mutex<Arc<[u8]>>,
    /// Frames read off the tape: the last read, `pos - 1`, is under the
    /// head.
    reader_pos: AtomicU64,
    /// Reading forward.
    reader_running: AtomicBool,
    punch_tail: Mutex<std::collections::VecDeque<u8>>,
    /// Frames punched since the tape was last torn off.
    punch_count: AtomicU64,
    punch_motor: AtomicBool,
    changes: AtomicU64,
}

/// One frame's view of the tapes.
#[derive(Clone)]
pub struct TapeDeckSnapshot {
    pub reader_tape: Arc<[u8]>,
    pub reader_pos: u64,
    pub reader_running: bool,
    /// The last frames punched, oldest first, the newest punched last.
    pub punch_tail: Vec<u8>,
    pub punch_count: u64,
    pub punch_motor: bool,
    pub changes: u64,
}

impl TapeDeckState {
    pub fn new() -> Self {
        Self::default()
    }

    fn changed(&self) {
        self.0.changes.fetch_add(1, Ordering::Relaxed);
    }

    // -- the CPU-thread side, called by the reader and the punch -----------

    /// A tape threaded through the reader (or restored into it).
    pub fn mount_reader(&self, frames: &[u8], pos: usize, running: bool) {
        *self.0.reader_tape.lock().unwrap() = frames.into();
        self.0.reader_pos.store(pos as u64, Ordering::Relaxed);
        self.0.reader_running.store(running, Ordering::Relaxed);
        self.changed();
    }

    pub fn set_reader_pos(&self, pos: usize) {
        self.0.reader_pos.store(pos as u64, Ordering::Relaxed);
        self.changed();
    }

    pub fn set_reader_running(&self, running: bool) {
        if self.0.reader_running.swap(running, Ordering::Relaxed) != running {
            self.changed();
        }
    }

    /// The whole punched tape: on attaching, on a restore, and on tearing
    /// it off.
    pub fn set_punched(&self, tape: &[u8], motor: bool) {
        let mut tail = self.0.punch_tail.lock().unwrap();
        tail.clear();
        tail.extend(&tape[tape.len().saturating_sub(PUNCH_TAIL)..]);
        self.0.punch_count.store(tape.len() as u64, Ordering::Relaxed);
        self.0.punch_motor.store(motor, Ordering::Relaxed);
        drop(tail);
        self.changed();
    }

    pub fn punch(&self, frame: u8) {
        let mut tail = self.0.punch_tail.lock().unwrap();
        if tail.len() == PUNCH_TAIL {
            tail.pop_front();
        }
        tail.push_back(frame);
        self.0.punch_count.fetch_add(1, Ordering::Relaxed);
        drop(tail);
        self.changed();
    }

    pub fn set_punch_motor(&self, on: bool) {
        if self.0.punch_motor.swap(on, Ordering::Relaxed) != on {
            self.changed();
        }
    }

    // -- the frontend side -------------------------------------------------

    /// How many times the tapes have changed: cheap, for deciding whether
    /// to take a [`snapshot`](Self::snapshot) at all.
    pub fn changes(&self) -> u64 {
        self.0.changes.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> TapeDeckSnapshot {
        // `changes` first: a publish racing this is then drawn again next
        // frame rather than missed
        let changes = self.changes();
        let reader_tape = self.0.reader_tape.lock().unwrap().clone();
        let tail = self.0.punch_tail.lock().unwrap();
        TapeDeckSnapshot {
            reader_tape,
            reader_pos: self.0.reader_pos.load(Ordering::Relaxed),
            reader_running: self.0.reader_running.load(Ordering::Relaxed),
            punch_tail: tail.iter().copied().collect(),
            punch_count: self.0.punch_count.load(Ordering::Relaxed),
            punch_motor: self.0.punch_motor.load(Ordering::Relaxed),
            changes,
        }
    }
}

/// Drives in the Kaypro's bay: A and B. `dev/wd1793.rs` pins its slot
/// count to this at compile time.
pub const DRIVE_BAYS: usize = 2;

/// The Kaypro's drive bay, as the window shows it: which image sits in
/// each drive, and how long each drive has spent selected -- the Tandon's
/// front LED is its DRIVE SELECT line. Same shape as [`DiscRackState`]:
/// a `Clone` handle written by the floppy controller on the CPU thread and
/// read at frame rate, with monotonic on-cycle accumulators the frontend
/// diffs, so there is no read-modify-write race across the boundary. The
/// names sit under a mutex because a `PathBuf` is not an atomic; the
/// controller takes it on a mount, the frontend once a frame.
#[derive(Clone, Default)]
pub struct DriveBayState(Arc<DriveBayInner>);

#[derive(Default)]
struct DriveBayInner {
    /// The image in each drive, by the path it was opened from; `None` is
    /// an empty drive.
    mounted: Mutex<[Option<PathBuf>; DRIVE_BAYS]>,
    /// Cycles each drive has spent with its select line asserted.
    /// Monotonic.
    select_on: [AtomicU64; DRIVE_BAYS],
    /// Total cycles seen by the controller: the duty denominator.
    cycles: AtomicU64,
}

/// One frame's view of the bay's LEDs. Duty over an interval is the ratio
/// of the deltas of two snapshots, as with [`LampSnapshot`].
#[derive(Copy, Clone, Default)]
pub struct DriveBaySnapshot {
    pub select_on: [u64; DRIVE_BAYS],
    pub cycles: u64,
}

impl DriveBayState {
    pub fn new() -> Self {
        Self::default()
    }

    // -- the CPU-thread side, called by the floppy controller --------------

    pub fn set_mounted(&self, drive: usize, path: Option<PathBuf>) {
        self.0.mounted.lock().unwrap()[drive] = path;
    }

    /// Advance the duty denominator: called on every controller tick,
    /// drive selected or not, so an idle LED's duty decays to zero.
    pub fn advance(&self, cycles: u32) {
        if cycles != 0 {
            self.0.cycles.fetch_add(cycles as u64, Ordering::Relaxed);
        }
    }

    /// Charge selected time to a drive's LED.
    pub fn charge(&self, drive: usize, cycles: u32) {
        if cycles != 0 {
            self.0.select_on[drive].fetch_add(cycles as u64, Ordering::Relaxed);
        }
    }

    // -- the frontend side -------------------------------------------------

    pub fn mounted(&self, drive: usize) -> Option<PathBuf> {
        self.0.mounted.lock().unwrap()[drive].clone()
    }

    pub fn snapshot(&self) -> DriveBaySnapshot {
        let mut s = DriveBaySnapshot { cycles: self.0.cycles.load(Ordering::Relaxed), ..Default::default() };
        for (i, ctr) in self.0.select_on.iter().enumerate() {
            s.select_on[i] = ctr.load(Ordering::Relaxed);
        }
        s
    }
}

/// A floppy on its way into a drive: opened and checked by whoever chose
/// it (the window, on the main thread), so that all the machine does with
/// it is drop it in the slot.
pub struct DiskImage {
    pub path: PathBuf,
    /// None for a disk that only ever lived in memory: one a snapshot put
    /// back, which is always copy-on-write.
    file: Option<File>,
    /// The tab over the notch: the drive refuses to write the disk. Set for
    /// a file that can only be opened read-only.
    pub write_protected: bool,
    /// The whole disk, when it is mounted copy-on-write: reads and writes
    /// go to this copy, so the session keeps what it writes and the file
    /// never changes.
    copy: Option<Vec<u8>>,
    /// The copy has been changed since it was made or last saved. What a
    /// snapshot brought back starts out saved: the snapshot has it.
    unsaved: Cell<bool>,
}

impl DiskImage {
    /// Open `path` for reading and writing, or, where the file cannot be
    /// written, read-only and write-protected. Whether it is a disk the
    /// drive can read is the machine's judgement, made in
    /// `Bus::change_disk`, since only the machine knows its geometry.
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let file = match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(file) => return Ok(DiskImage { path, file: Some(file), write_protected: false, copy: None, unsaved: Cell::new(false) }),
            Err(_) => File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?,
        };
        Ok(DiskImage { path, file: Some(file), write_protected: true, copy: None, unsaved: Cell::new(false) })
    }

    /// Open `path` copy-on-write: see `copy_on_write`.
    pub fn open_copy_on_write(path: PathBuf) -> Result<Self, String> {
        let file = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut image = DiskImage { path, file: Some(file), write_protected: false, copy: None, unsaved: Cell::new(false) };
        image.copy_on_write()?;
        Ok(image)
    }

    /// Take the whole disk into memory, so that from here on what is
    /// written stays in the copy and never reaches the file. Lifts any
    /// write-protect: the copy is always writable.
    pub fn copy_on_write(&mut self) -> Result<(), String> {
        if self.copy.is_some() {
            return Ok(());
        }
        let mut bytes = Vec::new();
        self.file()
            .and_then(|f| f.seek(SeekFrom::Start(0)).and_then(|_| f.read_to_end(&mut bytes)))
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        self.copy = Some(bytes);
        self.write_protected = false;
        Ok(())
    }

    pub fn is_copy_on_write(&self) -> bool {
        self.copy.is_some()
    }

    /// Whether it has been written to, and only in memory.
    pub fn is_unsaved(&self) -> bool {
        self.unsaved.get()
    }

    /// What is in memory has been written out somewhere.
    pub fn mark_saved(&self) {
        self.unsaved.set(false);
    }

    /// A disk a snapshot held, in memory and copy-on-write: what is
    /// written to it stays in the session, and `path` only names it.
    pub fn in_memory(path: PathBuf, bytes: Vec<u8>, write_protected: bool) -> Self {
        DiskImage { path, file: None, write_protected, copy: Some(bytes), unsaved: Cell::new(false) }
    }

    /// The whole disk, as a snapshot embeds it.
    pub fn contents(&self) -> io::Result<Vec<u8>> {
        match (&self.copy, &self.file) {
            (Some(c), _) => Ok(c.clone()),
            // no positioned reads on wasm32, and no files to read there
            #[cfg(not(target_arch = "wasm32"))]
            (None, Some(f)) => {
                use std::os::unix::fs::FileExt;
                let mut bytes = vec![0; f.metadata()?.len() as usize];
                f.read_exact_at(&mut bytes, 0)?;
                Ok(bytes)
            }
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// The file under a disk that is not copy-on-write.
    fn file(&mut self) -> io::Result<&mut File> {
        self.file.as_mut().ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    /// The disk's size in bytes.
    pub fn size(&self) -> io::Result<u64> {
        match &self.copy {
            Some(c) => Ok(c.len() as u64),
            None => self.file.as_ref().ok_or(io::ErrorKind::NotFound)?.metadata().map(|m| m.len()),
        }
    }

    /// Fill `buf` from `offset`.
    pub fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        match &self.copy {
            Some(c) => {
                let src = c.get(offset as usize..offset as usize + buf.len()).ok_or(io::ErrorKind::UnexpectedEof)?;
                buf.copy_from_slice(src);
                Ok(())
            }
            None => self.file().and_then(|f| f.seek(SeekFrom::Start(offset)).and_then(|_| f.read_exact(buf))),
        }
    }

    /// Write `buf` at `offset`, through to the file unless the disk is
    /// copy-on-write. Never past the end: a disk does not grow.
    pub fn write_at(&mut self, offset: u64, buf: &[u8]) -> io::Result<()> {
        if offset + buf.len() as u64 > self.size()? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        match &mut self.copy {
            Some(c) => {
                let there = &mut c[offset as usize..offset as usize + buf.len()];
                if there != buf {
                    there.copy_from_slice(buf);
                    self.unsaved.set(true);
                }
                Ok(())
            }
            None => self
                .file()
                .and_then(|f| f.seek(SeekFrom::Start(offset)).and_then(|_| f.write_all(buf)).and_then(|_| f.flush())),
        }
    }
}

impl DiskImage {
    /// Write `buf` at `offset`, lengthening the disk with zeros to reach
    /// it if it stops short: for an image that may hold less than the
    /// whole of its medium, as a pack's does when only what was used was
    /// ever written.
    pub fn write_at_extending(&mut self, offset: u64, buf: &[u8]) -> io::Result<()> {
        let end = offset + buf.len() as u64;
        if end > self.size()? {
            match &mut self.copy {
                Some(c) => c.resize(end as usize, 0),
                None => self.file()?.set_len(end)?,
            }
        }
        self.write_at(offset, buf)
    }
}

/// The window's end of the run loop's control channel, for the drive
/// doors: an insert or an eject, and nothing else.
#[derive(Clone)]
pub struct DriveControl(pub Sender<crate::emulator::Control>);

impl DriveControl {
    /// Put `image` in `drive`, or empty it. Err means the run loop is gone
    /// -- shutdown is already in flight.
    pub fn change_disk(
        &self,
        drive: usize,
        image: Option<DiskImage>,
    ) -> Result<(), SendError<crate::emulator::Control>> {
        self.0.send(crate::emulator::Control::Drive { drive, image })
    }
}

/// The operator's hands at the 703's paper tape devices, from the tape
/// window: thread a tape through a reader, or tear off what the punch has
/// punched into a new file. Applied between instructions through
/// `Bus::load_tape` and `Bus::save_tape`, as the debug port's `tape` and
/// `savetape` are.
pub enum TapeCommand {
    Thread { reader: usize, frames: Vec<u8> },
    TearOff(PathBuf),
}

/// The tape window's end of the run loop's control channel.
#[derive(Clone)]
pub struct TapeControl(pub Sender<crate::emulator::Control>);

impl TapeControl {
    /// Err means the run loop is gone -- shutdown is already in flight.
    pub fn send(&self, cmd: TapeCommand) -> Result<(), SendError<crate::emulator::Control>> {
        self.0.send(crate::emulator::Control::Tape(cmd))
    }
}

/// The tape window's share of [`Display::Ray703`]: the tapes the devices
/// publish, and the operator's hands back to the run loop.
pub struct TapeDisplay {
    pub deck: TapeDeckState,
    pub control: TapeControl,
}

/// One actuation of a front panel control, sent from the panel window to
/// the run loop on the CPU thread. The run-state switches (`Run`, `Halt`,
/// `SingleCommand`, `Reset`) are handled by the `Emulator` itself; the
/// data-entry commands are forwarded to the core's `panel_command`.
///
/// Bit arguments carry the manual's *indicator number*: 0-15 counted from
/// the left, indicator 0 the most significant bit, exactly as the lamps
/// are drawn. The core translates to its own shift arithmetic.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PanelCommand {
    /// RUN "initiates a program process" (5-4).
    Run,
    /// HALT "halts the program being executed at the completion of the
    /// current instruction" (5-4).
    Halt,
    /// SINGLE COMMAND: "each actuation of the switch executes one
    /// instruction ... then halts" (5-3).
    SingleCommand,
    /// RESET, "the master reset switch" (5-3).
    Reset,
    /// One PROGRAM COUNTER switch-indicator, "always active for both entry
    /// and display" (5-1) -- honoured while running, too.
    TogglePcBit(u8),
    /// The PROGRAM COUNTER CLEAR switch (5-1).
    ClearPc,
    /// One SELECTED DISPLAY switch-indicator. Entry reaches only the MB,
    /// IX and AC positions; the rest are display-only (5-2).
    ToggleSelectedBit(Selector, u8),
    /// The display CLEAR switch, which "clears the register associated
    /// with DISPLAY SELECTOR positions MB, IX, or AC" (5-3).
    ClearSelected(Selector),
    /// ENTER: the MBR into memory at the PCR, which then increments (5-3).
    Enter,
    /// DISPLAY: memory at the PCR into the MBR, PCR increments (5-3).
    Display,
    /// The Altair 8800's RESET: the 8080's reset line, which leaves the
    /// panel's STOP/RUN as it was -- a running machine restarts at 0.
    ResetLine,
    /// The Altair 8800's EXAMINE: the address toggles into the program
    /// counter, its byte onto the data lamps. Only on a stopped machine.
    Examine,
    /// EXAMINE NEXT: the program counter on by one.
    ExamineNext,
    /// DEPOSIT: the data toggles, A7-A0, into memory at the program counter.
    Deposit,
    /// DEPOSIT NEXT: the program counter on by one, then a DEPOSIT.
    DepositNext,
    /// The Altair 680b's RESET, which its RUN/HALT flip-flop gates: the
    /// reset line on a halted machine, nothing on a running one (Theory of
    /// Operation 10A). The machine stays halted, at the reset vector.
    ResetWhenHalted,
    /// A toggle moved. The 680b's panel shows the location its address
    /// toggles select whenever the 6800 has given up the bus, so the core
    /// looks again.
    Switches,
    /// The PDP-8/I's LOAD ADD: the switch register into the program counter
    /// and the field switches into the two fields. Only on a halted machine.
    LoadAddress,
    /// The PDP-8/E's ADDR LOAD: the switch register into the program
    /// counter. Only on a halted machine.
    AddrLoad,
    /// EXTD ADDR LOAD: switch register bits 6-8 into the instruction
    /// field and 9-11 into the data field.
    ExtdAddrLoad,
}

/// What a machine hands the frontend when it has something to show. Built
/// by the machine factory alongside the bus; the variant tells the main
/// thread which frontend to build, so frontend selection stays out of the
/// system names.
pub enum Display {
    /// A character-mode screen rendered by [`sdl::SdlFrontend`].
    CharCell {
        title: &'static str,
        video: VideoBuffer,
        /// The character generator rom, 8 bytes per glyph, 256 glyphs.
        font_rom: Vec<u8>,
        /// The drive bay drawn beside the screen.
        drives: DriveBayDisplay,
        /// The keyboard's bell.
        bell: Bell,
    },
    /// The 703's windows, rendered together by one
    /// [`windows::WindowsFrontend`]: SDL allows one context and one event
    /// pump per process, so however many windows the subsystem tokens ask
    /// for must share a frontend, and the composition lives in this variant
    /// rather than in `main`. There is at least one window -- a machine with
    /// none returns no `Display` at all. `tty` is the console's teletype,
    /// `terminals` the papers of the others `--serial window` gave one,
    /// `tape` the high speed reader's and punch's tapes.
    Ray703 {
        title: &'static str,
        panel: Option<PanelDisplay>,
        tty: Option<TtyDisplay>,
        terminals: Vec<TtyDisplay>,
        tape: Option<TapeDisplay>,
    },
    /// The Altair 8800's windows, the same way: its front panel, its
    /// console's VT100 (the screen the factory has made the console's
    /// sink), or both, at least one of them.
    Altair8800 { title: &'static str, panel: Option<AltairPanelDisplay>, vt100: Option<vt100::Screen> },
    /// The Altair 680b's, the same way.
    Altair680 { title: &'static str, panel: Option<AltairPanelDisplay>, vt100: Option<vt100::Screen> },
    /// The PDP-8's windows, at least one of them: its front panels, the
    /// 8/I's and the 8/E's own, two views of the same lamps and switches,
    /// and its console's VT100, whose CAPS LOCK is down.
    Pdp8 {
        title: &'static str,
        panel8i: Option<Pdp8PanelDisplay>,
        panel8e: Option<Pdp8PanelDisplay>,
        vt100: Option<vt100::Screen>,
    },
    /// The DECmate II's screen, and its keyboard's keys, bell and lamps, with
    /// whether the picture of the keyboard is open from the start.
    DecmateII {
        title: &'static str,
        view: decmate_view::DecmateView,
        keys: Sender<crate::dev::lk201::Key>,
        bell: Bell,
        lamps: crate::dev::lk201::Lamps,
        keyboard: bool,
        drives: DriveStripDisplay,
    },
}

/// An Altair panel window's share of [`Display::Altair8800`] or
/// [`Display::Altair680`]: the lamps and toggles, and the switch
/// actuations back to the run loop.
pub struct AltairPanelDisplay {
    pub panel: AltairPanel,
    pub control: PanelControl,
}

/// A teletype window's share of a [`Display`]: the paper the teletype
/// prints onto (the factory has already made it the `ConsoleEndpoint`'s
/// sink), and for a terminal other than the console its number and its
/// own keyboard -- the console's is the channel `main` gives the
/// frontend.
pub struct TtyDisplay {
    pub paper: Paper,
    pub line: Option<(usize, Sender<u8>)>,
}

/// The drive bay's share of [`Display::CharCell`]: the LEDs and the
/// mounted names the controller publishes, and the doors back to the run
/// loop.
pub struct DriveBayDisplay {
    pub state: DriveBayState,
    pub control: DriveControl,
}

/// The strip under the screen's share of [`Display::DecmateII`]: what the
/// drives are doing, and the ways to change what is in them and to reset the
/// machine.
pub struct DriveStripDisplay {
    pub lights: drive_strip::DriveLights,
    pub control: DriveControl,
    pub panel: PanelControl,
    /// Raised to have the run loop listen to them.
    pub wake: Arc<AtomicBool>,
}

/// The front panel window's share of [`Display::Ray703`]: the lamp state
/// the core publishes, the switch actuations back to the run loop, and the
/// disc rack lamps drawn below the console.
pub struct PanelDisplay {
    pub panel: PanelState,
    /// Switch actuations to the run loop on the CPU thread.
    pub control: PanelControl,
    pub rack: DiscRackState,
}

/// The panel window's end of the run loop's control channel, which it
/// shares with the debug port: the window sends panel commands and nothing
/// else, so this is the only shape of `Control` it can put on the channel.
#[derive(Clone)]
pub struct PanelControl(pub Sender<crate::emulator::Control>);

impl PanelControl {
    /// Err means the run loop is gone -- shutdown is already in flight.
    pub fn send(&self, cmd: PanelCommand) -> Result<(), SendError<crate::emulator::Control>> {
        self.0.send(crate::emulator::Control::Panel(cmd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The factory can retarget the serial output sink after `main` has
    /// built the endpoint around stdout -- this is the seam the teletype
    /// window hangs off.
    #[test]
    fn set_output_redirects_serial_output() {
        let (_tx, rx) = std::sync::mpsc::channel();
        let mut ep = ConsoleEndpoint::new(rx, Box::new(std::io::sink()));
        let paper = Paper::new();
        ep.set_output(Box::new(paper.clone()));
        ep.put_char(b'A');
        paper.with_lines(|lines, _| assert_eq!(lines[0][0], b'A'));
    }

    /// A `Write` over a shared buffer, so a test can read back what a sink
    /// that the endpoint owns was given.
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_tap_sees_output_alongside_the_sink() {
        let (_tx, rx) = std::sync::mpsc::channel();
        let (sink, tap) = (Shared::default(), Shared::default());
        let mut ep = ConsoleEndpoint::new(rx, Box::new(sink.clone()));
        ep.set_tap(Box::new(tap.clone()));
        ep.put_char(b'A');
        ep.put_char(b'B');
        assert_eq!(*sink.0.lock().unwrap(), b"AB");
        assert_eq!(*tap.0.lock().unwrap(), b"AB");
    }

    /// The teletype window's swap of the sink must not take the debug
    /// port's tap with it: both are meant to see the paper's text.
    #[test]
    fn set_output_leaves_the_tap_in_place() {
        let (_tx, rx) = std::sync::mpsc::channel();
        let tap = Shared::default();
        let mut ep = ConsoleEndpoint::new(rx, Box::new(std::io::sink()));
        ep.set_tap(Box::new(tap.clone()));
        let paper = Paper::new();
        ep.set_output(Box::new(paper.clone()));
        ep.put_char(b'Z');
        paper.with_lines(|lines, _| assert_eq!(lines[0][0], b'Z'));
        assert_eq!(*tap.0.lock().unwrap(), b"Z");
    }

    /// Rack counters are monotonic and diff to a duty, the LampSnapshot
    /// convention.
    #[test]
    fn rack_accumulators_yield_duty_and_ops_are_monotonic() {
        let r = DiscRackState::new();
        let before = r.snapshot();
        r.advance(100);
        r.charge(1, false, 25);
        r.charge(1, true, 10);
        r.complete(1, false);
        let after = r.snapshot();
        assert_eq!(after.cycles - before.cycles, 100);
        assert_eq!(after.read_on[1] - before.read_on[1], 25);
        assert_eq!(after.write_on[1] - before.write_on[1], 10);
        assert_eq!(after.read_ops[1] - before.read_ops[1], 1);
        assert_eq!(after.read_on[0], 0, "other units untouched");
        r.advance(0);
        assert_eq!(r.snapshot().cycles, after.cycles, "zero cycles accrue nothing");
    }

    /// Bay counters are monotonic and diff to a duty, and the mounted name
    /// is whatever was last put in the slot.
    #[test]
    fn drive_bay_accumulators_yield_duty_and_names_follow_the_mount() {
        let b = DriveBayState::new();
        assert_eq!(b.mounted(0), None);
        b.set_mounted(1, Some(PathBuf::from("x.img")));
        assert_eq!(b.mounted(1), Some(PathBuf::from("x.img")));
        assert_eq!(b.mounted(0), None, "other drive untouched");
        let before = b.snapshot();
        b.advance(100);
        b.charge(1, 40);
        let after = b.snapshot();
        assert_eq!(after.cycles - before.cycles, 100);
        assert_eq!(after.select_on[1] - before.select_on[1], 40);
        assert_eq!(after.select_on[0], 0);
        b.set_mounted(1, None);
        assert_eq!(b.mounted(1), None);
    }

    #[test]
    fn accumulate_charges_only_set_bits() {
        let p = PanelState::new();
        p.set_registers(0x8001, 0xffff, 0x0000, 0x0000);
        p.accumulate(5);
        let pc = p.snapshot_pc();
        assert_eq!(pc.cycles, 5);
        assert_eq!(pc.bits[0], 5, "indicator 0 is the MSB");
        assert_eq!(pc.bits[15], 5);
        assert_eq!(pc.bits[1], 0);
        let ac = p.snapshot(Selector::Ac);
        assert!(ac.bits.iter().all(|&b| b == 5));
        let ix = p.snapshot(Selector::Ix);
        assert!(ix.bits.iter().all(|&b| b == 0));
    }

    #[test]
    fn accumulate_halves_for_alternating_values() {
        let p = PanelState::new();
        for i in 0..10 {
            p.set_registers(0, if i % 2 == 0 { 0x8000 } else { 0x0001 }, 0, 0);
            p.accumulate(3);
        }
        let ac = p.snapshot(Selector::Ac);
        assert_eq!(ac.cycles, 30);
        assert_eq!(ac.bits[0], 15);
        assert_eq!(ac.bits[15], 15);
        assert_eq!(ac.bits[7], 0);
    }

    /// Zero cycles accrue nothing, and the IN position charges the opcode
    /// byte at indicators 0-7 exactly as it displays there.
    #[test]
    fn accumulate_places_the_instruction_register_at_the_top() {
        let p = PanelState::new();
        p.set_instruction(0x81);
        p.accumulate(0);
        assert_eq!(p.snapshot(Selector::In).cycles, 0);
        p.accumulate(2);
        let s = p.snapshot(Selector::In);
        assert_eq!(s.bits[0], 2);
        assert_eq!(s.bits[7], 2);
        assert_eq!(s.bits[8], 0);
    }
}
