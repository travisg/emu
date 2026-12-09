// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! National Semiconductor PC16550D UART, and its 16450 mode.
//!
//! Written from the PC16550D data sheet (June 1995); the sections cited are
//! its own. The register file is Table II, reached through A0-A2 alone, so
//! the chip repeats through whatever select a board gives it.
//!
//! What is live:
//!
//! - **Time.** A character takes its frame time on the line in both
//!   directions: a start bit, LCR's five to eight data bits, a parity bit
//!   if LCR3, and one stop bit, or LCR2's one and a half (five-bit
//!   characters) or two (8.1), at the baud rate the crystal and the
//!   divisor latches make, `xtal / (16 * divisor)` (8.3). The far end sends
//!   no faster than that, and the transmitter holds its shift register for
//!   the frame; an idle transmitter starts a bit time after the write
//!   (`tIRS`). The cycles come from the machine's interrupt poll (`tick`)
//!   and the rate they are issued at from `set_pacing_hz`, as for the
//!   SIO, so a baud rate is a baud rate of wall clock at any `--throttle`.
//! - **The two modes.** At power-on the chip is a 16450: one receive
//!   buffer register, which a second character overwrites with an overrun,
//!   and one holding register, which a second write overwrites. FCR0 makes
//!   both 16-byte FIFOs: a character arriving at a full receive FIFO is
//!   lost and flags the overrun (8.4 bit 1); a write to a full transmit
//!   FIFO is lost. Changing FCR0 empties both FIFOs, FCR1 and FCR2 empty
//!   one each, and none of FCR's other bits take with FCR0 clear (8.5).
//!   IIR6-7 read 11 in FIFO mode -- this is the 16550A-class part, whose
//!   FIFOs work.
//! - **Interrupts**, Table IV, highest first: receiver line status (an
//!   overrun; cleared by reading LSR), received data available (16450:
//!   data ready; FIFO: the FIFO at or above its trigger level, 1, 4, 8 or
//!   14, until it drops below), the character timeout (FIFO mode: a
//!   character in the FIFO and none received or read for four character
//!   times, stop bits included; cleared by reading one character, 8.11),
//!   transmitter holding register empty, and modem status (any delta;
//!   cleared by reading MSR). IER gates each into IIR and INTR (8.7) but
//!   not into LSR and MSR. INTR is a level, high while IIR0 is clear.
//! - **The THRE interrupt** is a latch, not the LSR bit. It is set when the
//!   holding register or FIFO empties into the shift register, and when
//!   IER1 goes from clear to set while THRE already is -- which the data
//!   sheet's text does not say, but which 8250-family drivers count on
//!   and the part's descendants do; it is cleared by a write to THR,
//!   or by a read of IIR that reports it -- a read that reports something
//!   higher leaves it for the next one (Table IV). In FIFO mode it shows
//!   one character time less a stop bit late, unless the FIFO has held two
//!   bytes at once since the last THRE, or this is the first since FCR0
//!   changed (8.11 B).
//! - **Loopback** (MCR4): what the shift register sends goes to the
//!   receiver instead of the line, the far end's sending is lost, the
//!   modem outputs read back as inputs -- RTS as CTS, DTR as DSR, OUT1 as
//!   RI, OUT2 as DCD -- and the output pins go inactive (8.8).
//! - **Modem status**: the four inputs as the board wires them, their
//!   deltas, and TERI on RI's trailing edge (8.9). INTR is not gated by
//!   OUT2: that gate is a PC's wiring, not the chip's.
//! - **Flow control**, optionally: a far end that honours RTS
//!   (`set_honours_rts`) sends nothing while RTS is inactive. The chip
//!   itself ignores CTS (pin 36: "CTS has no effect on the Transmitter").
//! - Word length both ways: a character goes out and comes in as LCR's
//!   number of bits, the rest zero.
//!
//! What is not: parity, framing and break errors (the far end always
//! frames to LCR, so PE, FE, BI and LSR7 never set) and sending a break
//! (LCR6 keeps what the shift register sends off the line, and that is
//! all), the RXRDY/TXRDY pins and FCR3, the data sheet's few-RCLK
//! latencies, LSR and MSR writes (factory test only), and the MR pin --
//! `master_reset` is there for a board that drives it.
//!
//! Three softenings, because the far end here is a person at a terminal:
//! its queue is unbounded; with the divisor latches zero ("not
//! recommended", 8.3) there is no baud clock, and a byte typed before the
//! guest programs one waits on the line rather than arriving as noise;
//! and under `--fast-io`, where nothing takes time, the far end sends a
//! byte only when the receiver has room for it.

use crate::bus::MemoryDevice;
use crate::console::ConsoleEndpoint;
use std::collections::VecDeque;

// register offsets, Table II
const RBR_THR_DLL: u32 = 0;
const IER_DLM: u32 = 1;
const IIR_FCR: u32 = 2;
const LCR: u32 = 3;
const MCR: u32 = 4;
const LSR: u32 = 5;
const MSR: u32 = 6;
const SCR: u32 = 7;

// IER, 8.7
const IER_ERBFI: u8 = 1 << 0;
const IER_ETBEI: u8 = 1 << 1;
const IER_ELSI: u8 = 1 << 2;
const IER_EDSSI: u8 = 1 << 3;

// IIR, Table IV: bits 3-0
const IIR_NONE: u8 = 0x01;
const IIR_RLS: u8 = 0x06;
const IIR_RDA: u8 = 0x04;
const IIR_CTI: u8 = 0x0c;
const IIR_THRE: u8 = 0x02;
const IIR_MS: u8 = 0x00;
const IIR_FIFOS: u8 = 0xc0;

// FCR, 8.5
const FCR_ENABLE: u8 = 1 << 0;
const FCR_RX_CLEAR: u8 = 1 << 1;
const FCR_TX_CLEAR: u8 = 1 << 2;

// LCR, 8.1
const LCR_STB: u8 = 1 << 2;
const LCR_PEN: u8 = 1 << 3;
const LCR_BREAK: u8 = 1 << 6;
const LCR_DLAB: u8 = 1 << 7;

// MCR, 8.8
const MCR_DTR: u8 = 1 << 0;
const MCR_RTS: u8 = 1 << 1;
const MCR_OUT1: u8 = 1 << 2;
const MCR_OUT2: u8 = 1 << 3;
const MCR_LOOP: u8 = 1 << 4;

// LSR, 8.4
const LSR_DR: u8 = 1 << 0;
const LSR_OE: u8 = 1 << 1;
const LSR_THRE: u8 = 1 << 5;
const LSR_TEMT: u8 = 1 << 6;

// MSR, 8.9: the inputs in the high nibble, as asserted (the pins'
// complement), their deltas in the low
pub const MSR_CTS: u8 = 1 << 4;
pub const MSR_DSR: u8 = 1 << 5;
pub const MSR_RI: u8 = 1 << 6;
pub const MSR_DCD: u8 = 1 << 7;
const MSR_TERI: u8 = 1 << 2;

const FIFO_DEPTH: usize = 16;

pub struct Uart16550 {
    console: ConsoleEndpoint,

    ier: u8,
    lcr: u8,
    mcr: u8,
    scr: u8,
    dll: u8,
    dlm: u8,
    /// FCR0: the FIFOs, rather than the 16450's single registers.
    fifo_mode: bool,
    /// FCR7-6, the receive FIFO's trigger level code.
    trigger: u8,

    /// What the far end has to send, not yet on the wire: the terminal's
    /// output queue.
    line: VecDeque<u8>,
    /// Cycles until the byte at the head of `line` is in; `None` while its
    /// frame has not started, which it does once the far end may send.
    rx_remaining: Option<u32>,
    /// The receive FIFO, or the 16450's buffer register (one deep).
    rx: VecDeque<u8>,
    /// What RBR reads when there is nothing new: the last character read.
    rbr: u8,
    overrun: bool,
    /// Cycles left of the four character times without a character in or
    /// out of the FIFO, after which the timeout shows.
    timeout_remaining: u32,
    timeout: bool,

    /// The transmit FIFO, or the 16450's holding register (one deep).
    tx: VecDeque<u8>,
    /// Cycles until an idle transmitter takes its first character: it
    /// starts on the baud clock, not on the write.
    tx_start: Option<u32>,
    /// The transmitter shift register's character, and cycles until it is
    /// sent.
    tsr: Option<u8>,
    tx_remaining: u32,
    /// The THRE interrupt latch, and cycles before it shows (8.11 B).
    thre_int: bool,
    thre_delay: u32,
    /// The transmit FIFO has held two bytes at once since THRE last set.
    tx_held_two: bool,
    /// FCR0 has changed since the last THRE interrupt.
    thre_immediate: bool,

    /// The modem inputs as the board wires them, MSR's high nibble.
    modem_in: u8,
    /// MSR's high nibble as last seen, for the deltas, and the deltas.
    msr: u8,
    msr_delta: u8,

    /// The crystal on XIN, in Hz.
    xtal_hz: u64,
    honours_rts: bool,
    pacing_hz: u64,
    fast_io: bool,
    /// Cycles per character and per bit at the current settings and
    /// pacing; `None` with no baud clock.
    char_cycles: Option<u32>,
    bit_cycles: u32,
}

impl Uart16550 {
    /// The chip as MR leaves it (Table I), on a board with `xtal_hz` on
    /// XIN and `clock_hz` its cpu's clock, what a character time is counted
    /// against until a pacing rate arrives. The divisor latches are not
    /// reset by MR; at power-on they hold zero here. The modem inputs read
    /// as nothing asserted until `with_modem_inputs`.
    pub fn new(console: ConsoleEndpoint, xtal_hz: u64, clock_hz: u64) -> Self {
        let mut u = Uart16550 {
            console,
            ier: 0,
            lcr: 0,
            mcr: 0,
            scr: 0,
            dll: 0,
            dlm: 0,
            fifo_mode: false,
            trigger: 0,
            line: VecDeque::new(),
            rx_remaining: None,
            rx: VecDeque::new(),
            rbr: 0,
            overrun: false,
            timeout_remaining: 0,
            timeout: false,
            tx: VecDeque::new(),
            tx_start: None,
            tsr: None,
            tx_remaining: 0,
            thre_int: false,
            thre_delay: 0,
            tx_held_two: false,
            thre_immediate: false,
            modem_in: 0,
            msr: 0,
            msr_delta: 0,
            xtal_hz,
            honours_rts: false,
            pacing_hz: clock_hz,
            fast_io: false,
            char_cycles: None,
            bit_cycles: 0,
        };
        u.refresh();
        u
    }

    /// The modem inputs as wired, as MSR bits (`MSR_CTS` and the rest, set
    /// for asserted): a board's fixed wiring, so no deltas.
    pub fn with_modem_inputs(mut self, msr: u8) -> Self {
        self.modem_in = msr & 0xf0;
        self.msr = self.modem_inputs();
        self
    }

    /// Whether the far end sends nothing while RTS is inactive. A terminal
    /// with hardware flow control does; most do not.
    pub fn set_honours_rts(&mut self, honours: bool) {
        self.honours_rts = honours;
    }

    /// Pace the character times against `pacing_hz` cycles to the second,
    /// the resolved `--throttle`.
    pub fn set_pacing_hz(&mut self, pacing_hz: u64) {
        self.pacing_hz = pacing_hz;
        self.refresh();
    }

    /// `--fast-io`: no character takes any time. Held as a flag of its own
    /// so a pacing rate arriving later cannot put the time back.
    pub fn set_fast_io(&mut self) {
        self.fast_io = true;
        self.refresh();
    }

    /// An MR pulse: every register but RBR, THR and the divisor latches
    /// (Table I, pin 35), and the control logic. The far end's queue and
    /// what is on the wire are the line's, not the chip's.
    pub fn master_reset(&mut self) {
        self.ier = 0;
        self.lcr = 0;
        self.mcr = 0;
        self.scr = 0;
        self.fifo_mode = false;
        self.trigger = 0;
        self.rx.clear();
        self.overrun = false;
        self.timeout = false;
        self.tx.clear();
        self.tx_start = None;
        self.tsr = None;
        self.tx_remaining = 0;
        self.thre_int = false;
        self.thre_delay = 0;
        self.tx_held_two = false;
        self.thre_immediate = false;
        self.msr_delta = 0;
        self.msr = self.modem_inputs();
        self.refresh();
    }

    /// The far end sends a byte, after whatever it is sending already.
    pub fn receive(&mut self, byte: u8) {
        self.line.push_back(byte);
    }

    /// INTR: something enabled is pending.
    pub fn intr(&self) -> bool {
        self.interrupt_id() & IIR_NONE == 0
    }

    /// Advance the chip and the line by `elapsed` cycles, taking the
    /// console's keystrokes onto the line first.
    pub fn tick(&mut self, elapsed: u32) {
        while let Some(c) = self.console.try_next_char() {
            self.receive(c);
        }
        self.thre_delay = self.thre_delay.saturating_sub(elapsed);
        self.advance_tx(elapsed);
        let quiet = self.advance_rx(elapsed);
        if !self.rx.is_empty() && !self.timeout {
            if self.timeout_remaining > quiet {
                self.timeout_remaining -= quiet;
            } else {
                self.timeout_remaining = 0;
                self.timeout = self.fifo_mode;
            }
        }
    }

    fn refresh(&mut self) {
        let divisor = u16::from_le_bytes([self.dll, self.dlm]) as u64;
        if self.fast_io {
            self.char_cycles = Some(0);
            self.bit_cycles = 0;
            return;
        }
        if divisor == 0 || self.xtal_hz == 0 {
            self.char_cycles = None;
            self.bit_cycles = 0;
            return;
        }
        let data_bits = 5 + (self.lcr & 3) as u64;
        let parity = (self.lcr & LCR_PEN != 0) as u64;
        let stop_half_bits = match (self.lcr & LCR_STB != 0, data_bits) {
            (false, _) => 2,
            (true, 5) => 3,
            (true, _) => 4,
        };
        let half_bits = 2 * (1 + data_bits + parity) + stop_half_bits;
        // a bit is sixteen baud generator clocks of divisor crystal cycles
        let bit = self.pacing_hz * 16 * divisor;
        self.bit_cycles = (bit / self.xtal_hz).min(u32::MAX as u64) as u32;
        self.char_cycles = Some((bit * half_bits / (2 * self.xtal_hz)).min(u32::MAX as u64) as u32);
    }

    fn loopback(&self) -> bool {
        self.mcr & MCR_LOOP != 0
    }

    fn word_mask(&self) -> u8 {
        0xff >> (3 - (self.lcr & 3))
    }

    fn depth(&self) -> usize {
        if self.fifo_mode {
            FIFO_DEPTH
        } else {
            1
        }
    }

    fn thre(&self) -> bool {
        self.tx.is_empty()
    }

    /// MSR's high nibble: the inputs, or in loopback the outputs fed back.
    fn modem_inputs(&self) -> u8 {
        if self.loopback() {
            let m = self.mcr;
            let mut v = 0;
            if m & MCR_RTS != 0 {
                v |= MSR_CTS;
            }
            if m & MCR_DTR != 0 {
                v |= MSR_DSR;
            }
            if m & MCR_OUT1 != 0 {
                v |= MSR_RI;
            }
            if m & MCR_OUT2 != 0 {
                v |= MSR_DCD;
            }
            v
        } else {
            self.modem_in
        }
    }

    /// Note the inputs' changes in the deltas: CTS, DSR and DCD either way,
    /// RI only as it goes inactive.
    fn update_modem(&mut self) {
        let now = self.modem_inputs();
        let changed = now ^ self.msr;
        self.msr_delta |= (changed >> 4) & !MSR_TERI;
        if self.msr & MSR_RI != 0 && now & MSR_RI == 0 {
            self.msr_delta |= MSR_TERI;
        }
        self.msr = now;
    }

    // --- transmitter

    /// The holding register or FIFO has just emptied: THRE is set, and so
    /// is its interrupt, late in FIFO mode unless the FIFO held two bytes
    /// at once since the last time or FCR0 has changed since (8.11 B).
    fn thre_set(&mut self) {
        self.thre_int = true;
        let late = self.fifo_mode && !self.tx_held_two && !self.thre_immediate;
        self.thre_delay = match self.char_cycles {
            Some(c) if late => c.saturating_sub(self.bit_cycles),
            _ => 0,
        };
        self.tx_held_two = false;
        self.thre_immediate = false;
    }

    fn write_thr(&mut self, val: u8) {
        self.thre_int = false;
        self.thre_delay = 0;
        if !self.fifo_mode {
            // the 16450's holding register: a second write overwrites
            self.tx.clear();
        }
        if self.tx.len() < self.depth() {
            self.tx.push_back(val);
        }
        if self.tx.len() >= 2 {
            self.tx_held_two = true;
        }
        self.advance_tx(0);
    }

    /// Run the transmitter for `budget` cycles: load the shift register
    /// from the holding register or FIFO, and send what has had its frame
    /// time. An idle transmitter takes its first character a bit time after
    /// it arrives (`tIRS`, 8 to 24 BAUDOUT cycles), so two writes in quick
    /// succession are both in the FIFO at once; later ones go in at the
    /// stop bit of the one before. Nothing moves without a baud clock.
    fn advance_tx(&mut self, mut budget: u32) {
        let Some(char_cycles) = self.char_cycles else { return };
        if self.tsr.is_none() {
            if self.tx.is_empty() {
                self.tx_start = None;
                return;
            }
            let wait = *self.tx_start.get_or_insert(self.bit_cycles);
            if wait > budget {
                self.tx_start = Some(wait - budget);
                return;
            }
            budget -= wait;
            self.tx_start = None;
            self.load_tsr(char_cycles);
        }
        loop {
            if self.tx_remaining > budget {
                self.tx_remaining -= budget;
                return;
            }
            budget -= self.tx_remaining;
            self.tx_remaining = 0;
            let b = self.tsr.take().unwrap() & self.word_mask();
            if self.loopback() {
                self.rx_store(b);
            } else if self.lcr & LCR_BREAK == 0 {
                self.console.put_char(b);
            }
            if self.tx.is_empty() {
                return;
            }
            self.load_tsr(char_cycles);
        }
    }

    /// The holding register or the FIFO's head into the shift register.
    fn load_tsr(&mut self, char_cycles: u32) {
        self.tsr = self.tx.pop_front();
        self.tx_remaining = char_cycles;
        if self.tx.is_empty() {
            self.thre_set();
        }
    }

    // --- receiver

    /// Whether the far end is holding off: a break in its clock, or RTS
    /// inactive at the pin for one that honours it.
    fn rx_held(&self) -> bool {
        let rts = self.mcr & MCR_RTS != 0 && !self.loopback();
        self.char_cycles.is_none() || (self.honours_rts && !rts)
    }

    /// Run the far end and the receiver for `budget` cycles. Returns how
    /// many of them came after the last character arrived, which is what
    /// the character timeout counts.
    fn advance_rx(&mut self, mut budget: u32) -> u32 {
        if self.rx_held() {
            // its frame starts over once it may send
            self.rx_remaining = None;
            return budget;
        }
        while !self.line.is_empty() {
            if self.fast_io {
                if self.rx.len() >= self.depth() {
                    break;
                }
            } else {
                let left = *self.rx_remaining.get_or_insert(self.char_cycles.unwrap_or(0));
                if left > budget {
                    self.rx_remaining = Some(left - budget);
                    break;
                }
                budget -= left;
            }
            let b = self.line.pop_front().unwrap();
            self.rx_remaining = None;
            // in loopback SIN is disconnected, and what the far end sent is lost
            if !self.loopback() {
                self.rx_store(b & self.word_mask());
            }
        }
        if self.line.is_empty() {
            self.rx_remaining = None;
        }
        budget
    }

    /// A character off the receiver shift register.
    fn rx_store(&mut self, b: u8) {
        if self.rx.len() >= self.depth() {
            self.overrun = true;
            if self.fifo_mode {
                // the character in the shift register is lost, the FIFO kept
                return;
            }
            self.rx.clear();
        }
        self.rx.push_back(b);
        self.timeout_remaining = 4 * self.char_cycles.unwrap_or(0);
    }

    fn read_rbr(&mut self) -> u8 {
        if let Some(b) = self.rx.pop_front() {
            self.rbr = b;
        }
        self.timeout = false;
        self.timeout_remaining = 4 * self.char_cycles.unwrap_or(0);
        self.rbr
    }

    fn rda(&self) -> bool {
        if self.fifo_mode {
            let level = [1, 4, 8, 14][self.trigger as usize];
            self.rx.len() >= level
        } else {
            !self.rx.is_empty()
        }
    }

    // --- registers

    /// IIR3-0, Table IV's highest-priority enabled source.
    fn interrupt_id(&self) -> u8 {
        let ier = self.ier;
        if ier & IER_ELSI != 0 && self.overrun {
            IIR_RLS
        } else if ier & IER_ERBFI != 0 && self.rda() {
            IIR_RDA
        } else if ier & IER_ERBFI != 0 && self.timeout {
            IIR_CTI
        } else if ier & IER_ETBEI != 0 && self.thre_int && self.thre_delay == 0 {
            IIR_THRE
        } else if ier & IER_EDSSI != 0 && self.msr_delta != 0 {
            IIR_MS
        } else {
            IIR_NONE
        }
    }

    fn read_iir(&mut self) -> u8 {
        let id = self.interrupt_id();
        if id == IIR_THRE {
            self.thre_int = false;
        }
        id | if self.fifo_mode { IIR_FIFOS } else { 0 }
    }

    fn write_ier(&mut self, val: u8) {
        let was = self.ier;
        self.ier = val & 0x0f;
        // enabling the THRE interrupt with THRE already set raises it
        if was & IER_ETBEI == 0 && self.ier & IER_ETBEI != 0 && self.thre() {
            self.thre_int = true;
            self.thre_delay = 0;
        }
    }

    fn write_fcr(&mut self, val: u8) {
        let enable = val & FCR_ENABLE != 0;
        let had_tx = !self.tx.is_empty();
        if enable != self.fifo_mode {
            self.fifo_mode = enable;
            self.rx.clear();
            self.tx.clear();
            self.timeout = false;
            self.thre_immediate = true;
        }
        if enable {
            if val & FCR_RX_CLEAR != 0 {
                self.rx.clear();
                self.timeout = false;
            }
            if val & FCR_TX_CLEAR != 0 {
                self.tx.clear();
            }
            self.trigger = val >> 6;
        }
        if had_tx && self.tx.is_empty() {
            self.thre_set();
        }
    }

    fn read_lsr(&mut self) -> u8 {
        let mut v = 0;
        if !self.rx.is_empty() {
            v |= LSR_DR;
        }
        if self.overrun {
            v |= LSR_OE;
        }
        if self.thre() {
            v |= LSR_THRE;
            if self.tsr.is_none() {
                v |= LSR_TEMT;
            }
        }
        self.overrun = false;
        v
    }

    fn read_msr(&mut self) -> u8 {
        let v = self.msr | self.msr_delta;
        self.msr_delta = 0;
        v
    }
}

impl MemoryDevice for Uart16550 {
    fn read_byte(&mut self, addr: u32) -> u8 {
        let dlab = self.lcr & LCR_DLAB != 0;
        match addr & 7 {
            RBR_THR_DLL if dlab => self.dll,
            RBR_THR_DLL => self.read_rbr(),
            IER_DLM if dlab => self.dlm,
            IER_DLM => self.ier,
            IIR_FCR => self.read_iir(),
            LCR => self.lcr,
            MCR => self.mcr,
            LSR => self.read_lsr(),
            MSR => self.read_msr(),
            _ => self.scr,
        }
    }

    fn write_byte(&mut self, addr: u32, val: u8) {
        let dlab = self.lcr & LCR_DLAB != 0;
        match addr & 7 {
            RBR_THR_DLL if dlab => {
                self.dll = val;
                self.refresh();
            }
            RBR_THR_DLL => self.write_thr(val),
            IER_DLM if dlab => {
                self.dlm = val;
                self.refresh();
            }
            IER_DLM => self.write_ier(val),
            IIR_FCR => self.write_fcr(val),
            LCR => {
                self.lcr = val;
                self.refresh();
                // a clock just started sends what was waiting for it
                self.advance_tx(0);
            }
            MCR => {
                self.mcr = val & 0x1f;
                self.update_modem();
            }
            // LSR and MSR writes are the factory's
            LSR | MSR => {}
            SCR => self.scr = val,
            _ => unreachable!(),
        }
    }
}

impl crate::snapshot::Snapshot for Uart16550 {
    fn save(&self, w: &mut crate::snapshot::Writer) {
        let Uart16550 {
            console: _session,
            ier, lcr, mcr, scr, dll, dlm, fifo_mode, trigger,
            line, rx_remaining, rx, rbr, overrun, timeout_remaining, timeout,
            tx, tx_start, tsr, tx_remaining, thre_int, thre_delay, tx_held_two, thre_immediate,
            modem_in: _wiring, msr, msr_delta,
            xtal_hz: _wiring_too, honours_rts: _far_end, pacing_hz: _pacing, fast_io: _session_too,
            char_cycles: _derived, bit_cycles: _derived_too,
        } = self;
        for v in [ier, lcr, mcr, scr, dll, dlm, trigger, rbr, msr, msr_delta] {
            w.u8(*v);
        }
        w.bool(*fifo_mode);
        w.bytes(&line.iter().copied().collect::<Vec<_>>());
        w.opt(rx_remaining, |w, c| w.u32(*c));
        w.bytes(&rx.iter().copied().collect::<Vec<_>>());
        w.bool(*overrun);
        w.u32(*timeout_remaining);
        w.bool(*timeout);
        w.bytes(&tx.iter().copied().collect::<Vec<_>>());
        w.opt(tx_start, |w, c| w.u32(*c));
        w.opt(tsr, |w, b| w.u8(*b));
        w.u32(*tx_remaining);
        w.bool(*thre_int);
        w.u32(*thre_delay);
        w.bool(*tx_held_two);
        w.bool(*thre_immediate);
    }

    /// The character times follow from the loaded LCR and divisor and the
    /// session's pacing.
    fn load(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        for v in [
            &mut self.ier, &mut self.lcr, &mut self.mcr, &mut self.scr, &mut self.dll, &mut self.dlm,
            &mut self.trigger, &mut self.rbr, &mut self.msr, &mut self.msr_delta,
        ] {
            *v = r.u8()?;
        }
        self.fifo_mode = r.bool()?;
        if self.trigger > 3 {
            return Err(format!("16550: no trigger level {}", self.trigger));
        }
        self.line = r.bytes()?.iter().copied().collect();
        self.rx_remaining = r.opt(|r| r.u32())?;
        self.rx = r.bytes()?.iter().copied().collect();
        self.overrun = r.bool()?;
        self.timeout_remaining = r.u32()?;
        self.timeout = r.bool()?;
        self.tx = r.bytes()?.iter().copied().collect();
        if self.rx.len() > self.depth() || self.tx.len() > self.depth() {
            return Err("16550: more in a FIFO than it holds".into());
        }
        self.tx_start = r.opt(|r| r.u32())?;
        self.tsr = r.opt(|r| r.u8())?;
        self.tx_remaining = r.u32()?;
        self.thre_int = r.bool()?;
        self.thre_delay = r.u32()?;
        self.tx_held_two = r.bool()?;
        self.thre_immediate = r.bool()?;
        self.refresh();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    /// What the chip sent to the far end, shared with the test.
    #[derive(Clone, Default)]
    struct Out(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Out {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Out {
        fn take(&self) -> Vec<u8> {
            std::mem::take(&mut self.0.lock().unwrap())
        }
    }

    const XTAL: u64 = 1_843_200;
    /// A cpu at the crystal's rate: a bit at divisor 1 is sixteen cycles.
    const CLOCK: u64 = XTAL;

    fn chip() -> (Uart16550, Out, mpsc::Sender<u8>) {
        let (tx, rx) = mpsc::channel();
        let out = Out::default();
        let u = Uart16550::new(ConsoleEndpoint::new(rx, Box::new(out.clone())), XTAL, CLOCK);
        (u, out, tx)
    }

    /// 8N1 at divisor 1: a character is ten bits of sixteen cycles.
    fn programmed() -> (Uart16550, Out, mpsc::Sender<u8>) {
        let (mut u, out, tx) = chip();
        u.write_byte(LCR, LCR_DLAB);
        u.write_byte(RBR_THR_DLL, 1);
        u.write_byte(IER_DLM, 0);
        u.write_byte(LCR, 0x03);
        (u, out, tx)
    }

    const CHAR: u32 = 160;
    const BIT: u32 = 16;

    /// Table I: what MR leaves, and the 16450 a power-on chip is.
    #[test]
    fn master_reset_leaves_table_ones_registers() {
        let (mut u, _, _) = chip();
        assert_eq!(u.read_byte(IER_DLM), 0);
        assert_eq!(u.read_byte(IIR_FCR), 0x01);
        assert_eq!(u.read_byte(LCR), 0);
        assert_eq!(u.read_byte(MCR), 0);
        assert_eq!(u.read_byte(LSR), LSR_THRE | LSR_TEMT);
        assert_eq!(u.read_byte(MSR) & 0x0f, 0);
        assert!(!u.intr());
    }

    /// MR clears every register but the divisor latches, which a guest
    /// that programs only the line after a reset relies on.
    #[test]
    fn master_reset_keeps_the_divisor_latches() {
        let (mut u, _, _) = programmed();
        u.write_byte(SCR, 0x5a);
        u.write_byte(IER_DLM, 0x0f);
        u.master_reset();
        assert_eq!(u.read_byte(IER_DLM), 0);
        assert_eq!(u.read_byte(SCR), 0);
        u.write_byte(LCR, LCR_DLAB);
        assert_eq!((u.read_byte(RBR_THR_DLL), u.read_byte(IER_DLM)), (1, 0));
    }

    /// With DLAB set, offsets 0 and 1 are the divisor latches both ways,
    /// and reading them takes nothing out of the receiver.
    #[test]
    fn dlab_reads_the_latches_without_touching_rbr() {
        let (mut u, _, _) = programmed();
        u.receive(b'x');
        u.tick(CHAR);
        u.write_byte(LCR, 0x83);
        assert_eq!(u.read_byte(RBR_THR_DLL), 1);
        assert_eq!(u.read_byte(IER_DLM), 0);
        u.write_byte(LCR, 0x03);
        assert_eq!(u.read_byte(LSR) & LSR_DR, LSR_DR);
        assert_eq!(u.read_byte(RBR_THR_DLL), b'x');
    }

    /// Only A0-A2 reach the chip.
    #[test]
    fn the_registers_repeat_every_eight_bytes() {
        let (mut u, _, _) = chip();
        u.write_byte(0x7ff, 0x77);
        assert_eq!(u.read_byte(SCR), 0x77);
    }

    /// A character is on the wire for its frame: start, data, parity and
    /// stop bits at xtal / (16 * divisor) (8.1, 8.3).
    #[test]
    fn a_character_takes_its_frame_time_each_way() {
        let (mut u, out, _) = programmed();
        u.write_byte(RBR_THR_DLL, b'A');
        assert_eq!(u.read_byte(LSR) & (LSR_THRE | LSR_TEMT), 0, "in THR until the transmitter starts");
        u.tick(BIT);
        assert_eq!(u.read_byte(LSR) & (LSR_THRE | LSR_TEMT), LSR_THRE, "in the shift register");
        u.tick(CHAR - 1);
        assert!(out.take().is_empty());
        u.tick(1);
        assert_eq!(out.take(), b"A");
        assert_eq!(u.read_byte(LSR) & LSR_TEMT, LSR_TEMT);

        // 7E2: 1 + 7 + 1 + 2 bits
        u.write_byte(LCR, 0x1e);
        u.receive(b'z');
        u.tick(11 * 16 - 1);
        assert_eq!(u.read_byte(LSR) & LSR_DR, 0);
        u.tick(1);
        assert_eq!(u.read_byte(RBR_THR_DLL), b'z');

        // five bits with STB is one and a half stop bits: 7.5 bits
        u.write_byte(LCR, 0x04);
        u.write_byte(RBR_THR_DLL, 0xff);
        u.tick(BIT + 7 * 16 + 7);
        assert!(out.take().is_empty());
        u.tick(1);
        assert_eq!(out.take(), [0x1f], "five bits go out");
    }

    /// The pacing rate turns a baud rate into cycles: twice the rate, twice
    /// the cycles for the same character.
    #[test]
    fn the_pacing_rate_sets_the_cycles_per_character() {
        let (mut u, out, _) = programmed();
        u.set_pacing_hz(2 * CLOCK);
        u.write_byte(RBR_THR_DLL, b'A');
        u.tick(2 * BIT + 2 * CHAR - 1);
        assert!(out.take().is_empty());
        u.tick(1);
        assert_eq!(out.take(), b"A");
    }

    /// With the divisor latches zero there is no baud clock: nothing goes
    /// out and nothing comes in until the guest sets one.
    #[test]
    fn no_divisor_no_clock() {
        let (mut u, out, keys) = chip();
        keys.send(b'k').unwrap();
        u.write_byte(RBR_THR_DLL, b'A');
        u.tick(100_000);
        assert!(out.take().is_empty());
        assert_eq!(u.read_byte(LSR) & (LSR_DR | LSR_THRE), 0, "nothing in, THR still full");
        u.write_byte(LCR, LCR_DLAB);
        u.write_byte(RBR_THR_DLL, 1);
        u.write_byte(LCR, 0x03);
        u.tick(BIT + CHAR);
        assert_eq!(out.take(), b"A");
        assert_eq!(u.read_byte(RBR_THR_DLL), b'k');
    }

    /// 16450 mode: a second character before the first is read overwrites
    /// it and flags the overrun, which reading LSR clears (8.4 bit 1).
    #[test]
    fn a_16450_overrun_overwrites_rbr() {
        let (mut u, _, _) = programmed();
        u.receive(b'1');
        u.receive(b'2');
        u.tick(2 * CHAR);
        assert_eq!(u.read_byte(LSR), LSR_DR | LSR_OE | LSR_THRE | LSR_TEMT);
        assert_eq!(u.read_byte(LSR) & LSR_OE, 0);
        assert_eq!(u.read_byte(RBR_THR_DLL), b'2');
        assert_eq!(u.read_byte(LSR) & LSR_DR, 0);
        assert_eq!(u.read_byte(RBR_THR_DLL), b'2', "an empty RBR reads what it last held");
    }

    /// FIFO mode: the seventeenth character is lost and flags the overrun;
    /// the sixteen are kept (8.4 bit 1).
    #[test]
    fn a_fifo_overrun_loses_the_new_character() {
        let (mut u, _, _) = programmed();
        u.write_byte(IIR_FCR, FCR_ENABLE);
        for c in b'a'..=b'q' {
            u.receive(c);
        }
        u.tick(17 * CHAR);
        assert_eq!(u.read_byte(LSR) & LSR_OE, LSR_OE);
        let got: Vec<u8> = (0..16).map(|_| u.read_byte(RBR_THR_DLL)).collect();
        assert_eq!(got, (b'a'..=b'p').collect::<Vec<_>>());
        assert_eq!(u.read_byte(LSR) & LSR_DR, 0);
    }

    /// IIR6-7 say FIFOs; FCR1 and FCR2 empty them; FCR's other bits take
    /// only with FCR0 set; changing FCR0 empties both (8.5).
    #[test]
    fn fcr_enables_clears_and_needs_fcr0() {
        let (mut u, _, _) = programmed();
        assert_eq!(u.read_byte(IIR_FCR) & IIR_FIFOS, 0);
        u.write_byte(IIR_FCR, 0xc1);
        assert_eq!(u.read_byte(IIR_FCR) & IIR_FIFOS, IIR_FIFOS);
        assert_eq!(u.trigger, 3);
        u.write_byte(IIR_FCR, 0x40);
        assert_eq!(u.trigger, 3, "not programmed without FCR0");
        assert_eq!(u.read_byte(IIR_FCR) & IIR_FIFOS, 0);

        u.write_byte(IIR_FCR, FCR_ENABLE);
        u.receive(b'a');
        u.tick(CHAR);
        u.write_byte(IIR_FCR, FCR_ENABLE | FCR_RX_CLEAR);
        assert_eq!(u.read_byte(LSR) & LSR_DR, 0);
        u.receive(b'b');
        u.tick(CHAR);
        u.write_byte(IIR_FCR, 0);
        assert_eq!(u.read_byte(LSR) & LSR_DR, 0, "leaving FIFO mode empties it");
    }

    /// Table IV's order, highest first, each cleared as the table says.
    #[test]
    fn iir_reports_the_highest_enabled_source() {
        let (mut u, _, _) = programmed();
        u.write_byte(IER_DLM, 0x0f);
        // enabling ETBEI with THRE set raises it
        assert!(u.intr());
        // a modem delta: CTS from RTS in loopback
        u.write_byte(MCR, MCR_LOOP | MCR_RTS);
        u.write_byte(MCR, 0);
        // an overrun from two characters over the one buffer
        u.receive(b'3');
        u.receive(b'4');
        u.tick(2 * CHAR);
        assert_eq!(u.read_byte(IIR_FCR), IIR_RLS);
        u.read_byte(LSR);
        assert_eq!(u.read_byte(IIR_FCR), IIR_RDA);
        u.read_byte(RBR_THR_DLL);
        assert_eq!(u.read_byte(IIR_FCR), IIR_THRE);
        assert_eq!(u.read_byte(IIR_FCR), IIR_MS, "the read that reported THRE cleared it");
        u.read_byte(MSR);
        assert_eq!(u.read_byte(IIR_FCR), IIR_NONE);
        assert!(!u.intr());
    }

    /// A read of IIR clears the THRE interrupt only when it reports it: one
    /// that reports something higher leaves it pending (Table IV).
    #[test]
    fn an_iir_read_reporting_something_higher_keeps_thre() {
        let (mut u, _, _) = programmed();
        u.write_byte(IER_DLM, IER_ERBFI | IER_ETBEI);
        u.receive(b'x');
        u.tick(CHAR);
        assert_eq!(u.read_byte(IIR_FCR), IIR_RDA);
        assert_eq!(u.read_byte(IIR_FCR), IIR_RDA);
        u.read_byte(RBR_THR_DLL);
        assert_eq!(u.read_byte(IIR_FCR), IIR_THRE);
        assert_eq!(u.read_byte(IIR_FCR), IIR_NONE);
    }

    /// The THRE interrupt is a latch: set as the holding register empties
    /// into the shift register, cleared by writing THR. LSR's bit is the
    /// state, which an IIR read does not touch.
    #[test]
    fn the_thre_interrupt_is_a_latch_apart_from_the_lsr_bit() {
        let (mut u, out, _) = programmed();
        u.write_byte(IER_DLM, IER_ETBEI);
        assert_eq!(u.read_byte(IIR_FCR), IIR_THRE);
        assert!(!u.intr());
        assert_eq!(u.read_byte(LSR) & LSR_THRE, LSR_THRE);
        // the write fills THR, which empties a bit later into the idle
        // shift register: THRE again
        u.write_byte(RBR_THR_DLL, b'a');
        assert!(!u.intr());
        u.tick(BIT);
        assert!(u.intr());
        u.write_byte(RBR_THR_DLL, b'b');
        assert!(!u.intr(), "THR full behind the shift register");
        u.tick(CHAR);
        assert_eq!(out.take(), b"a");
        assert!(u.intr(), "b moved into the shift register");
        // disabling hides it, enabling with THRE set raises it afresh
        u.write_byte(IER_DLM, 0);
        assert!(!u.intr());
        u.read_byte(IIR_FCR);
        u.write_byte(IER_DLM, IER_ETBEI);
        assert!(u.intr());
        // rewriting IER with ETBEI already set does not
        u.read_byte(IIR_FCR);
        u.write_byte(IER_DLM, IER_ETBEI);
        assert!(!u.intr());
    }

    /// 8.11 B: in FIFO mode the THRE interrupt comes a character time less
    /// a stop bit after the FIFO empties, unless the FIFO has held two
    /// bytes at once since the last THRE -- and the first after FCR0
    /// changes is immediate.
    #[test]
    fn a_fifo_thre_interrupt_is_late_unless_the_fifo_held_two() {
        let (mut u, _, _) = programmed();
        u.write_byte(IIR_FCR, FCR_ENABLE);
        u.write_byte(IER_DLM, IER_ETBEI);
        u.read_byte(IIR_FCR);
        // first since FCR0 changed: immediate
        u.write_byte(RBR_THR_DLL, b'a');
        u.tick(BIT);
        assert!(u.intr());
        u.tick(CHAR);
        u.read_byte(IIR_FCR);
        // one byte alone: late by a character less a bit
        u.write_byte(RBR_THR_DLL, b'b');
        u.tick(BIT);
        assert!(!u.intr());
        u.tick(CHAR - 16 - 1);
        assert!(!u.intr());
        u.tick(1);
        assert!(u.intr());
        u.read_byte(IIR_FCR);
        u.tick(CHAR);
        // two at once: on time
        u.write_byte(RBR_THR_DLL, b'c');
        u.write_byte(RBR_THR_DLL, b'd');
        u.write_byte(RBR_THR_DLL, b'e');
        u.tick(BIT);
        assert!(!u.intr());
        u.tick(CHAR);
        assert!(!u.intr(), "e still in the FIFO");
        u.tick(CHAR);
        assert!(u.intr(), "e into the shift register, no delay");
        u.read_byte(IIR_FCR);
        u.tick(CHAR);
        // two writes to an idle transmitter: both in the FIFO before the
        // first starts, so the second's THRE is on time
        u.write_byte(RBR_THR_DLL, b'f');
        u.write_byte(RBR_THR_DLL, b'g');
        u.tick(BIT + CHAR - 1);
        assert!(!u.intr());
        u.tick(1);
        assert!(u.intr());
    }

    /// 16450 mode has no delay: THRE interrupts as the shift register loads.
    #[test]
    fn a_16450_thre_interrupt_is_never_late() {
        let (mut u, _, _) = programmed();
        u.write_byte(IER_DLM, IER_ETBEI);
        u.read_byte(IIR_FCR);
        u.write_byte(RBR_THR_DLL, b'a');
        u.tick(BIT + CHAR);
        u.read_byte(IIR_FCR);
        u.write_byte(RBR_THR_DLL, b'b');
        u.tick(BIT);
        assert!(u.intr());
    }

    /// In FIFO mode the data interrupt waits for the trigger level and
    /// holds until the FIFO drops below it (8.11 A, B); LSR's DR is set by
    /// the first character (D).
    #[test]
    fn the_data_interrupt_follows_the_trigger_level() {
        let (mut u, _, _) = programmed();
        u.write_byte(IIR_FCR, 0x41); // four bytes
        u.write_byte(IER_DLM, IER_ERBFI);
        for c in b"abcd" {
            u.receive(*c);
        }
        u.tick(3 * CHAR);
        assert_eq!(u.read_byte(LSR) & LSR_DR, LSR_DR);
        assert_eq!(u.read_byte(IIR_FCR), IIR_FIFOS | IIR_NONE);
        u.tick(CHAR);
        assert_eq!(u.read_byte(IIR_FCR), IIR_FIFOS | IIR_RDA);
        u.read_byte(RBR_THR_DLL);
        assert_eq!(u.read_byte(IIR_FCR) & 0x0f, IIR_NONE, "three left, below the trigger");
    }

    /// 8.11: a character in the FIFO, below the trigger, with nothing in or
    /// out for four character times, raises the timeout; reading one
    /// character clears it and restarts the timer.
    #[test]
    fn the_character_timeout_needs_four_quiet_character_times() {
        let (mut u, _, _) = programmed();
        u.write_byte(IIR_FCR, 0x81); // eight bytes
        u.write_byte(IER_DLM, IER_ERBFI);
        u.receive(b'a');
        u.receive(b'b');
        u.tick(2 * CHAR);
        u.tick(4 * CHAR - 1);
        assert!(!u.intr());
        u.tick(1);
        assert_eq!(u.read_byte(IIR_FCR) & 0x0f, IIR_CTI);
        assert_eq!(u.read_byte(RBR_THR_DLL), b'a');
        assert!(!u.intr(), "cleared by the read");
        u.tick(4 * CHAR - 1);
        assert!(!u.intr());
        u.tick(1);
        assert!(u.intr(), "b alone, four more quiet character times");
        u.read_byte(RBR_THR_DLL);
        u.tick(100 * CHAR);
        assert!(!u.intr(), "an empty FIFO times nothing out");
    }

    /// A character arriving restarts the timeout's count.
    #[test]
    fn a_character_arriving_restarts_the_timeout() {
        let (mut u, _, _) = programmed();
        u.write_byte(IIR_FCR, 0xc1);
        u.write_byte(IER_DLM, IER_ERBFI);
        u.receive(b'a');
        u.tick(CHAR + 3 * CHAR);
        u.receive(b'b');
        u.tick(CHAR);
        u.tick(4 * CHAR - 1);
        assert!(!u.intr());
        u.tick(1);
        assert!(u.intr());
    }

    /// The 16450 has no timeout.
    #[test]
    fn a_16450_has_no_timeout() {
        let (mut u, _, _) = programmed();
        u.receive(b'a');
        u.tick(CHAR);
        u.write_byte(IER_DLM, IER_ERBFI);
        u.read_byte(RBR_THR_DLL);
        u.receive(b'b');
        u.tick(10 * CHAR);
        assert_eq!(u.read_byte(IIR_FCR), IIR_RDA);
        u.read_byte(RBR_THR_DLL);
        assert_eq!(u.read_byte(IIR_FCR), IIR_NONE);
    }

    /// Loopback (8.8): the shift register's character comes back to the
    /// receiver and not out the line, the far end's is lost, and the modem
    /// outputs read back -- Linux's probe writes RTS|OUT2 and wants
    /// CTS|DCD, 0x90.
    #[test]
    fn loopback_turns_the_chip_back_on_itself() {
        let (mut u, out, keys) = programmed();
        u.write_byte(MCR, MCR_LOOP | MCR_RTS | MCR_OUT2);
        assert_eq!(u.read_byte(MSR) & 0xf0, 0x90);
        u.write_byte(MCR, MCR_LOOP | MCR_DTR | MCR_OUT1);
        assert_eq!(u.read_byte(MSR) & 0xf0, MSR_DSR | MSR_RI);
        keys.send(b'k').unwrap();
        u.write_byte(RBR_THR_DLL, b'L');
        u.tick(BIT + CHAR);
        assert!(out.take().is_empty());
        assert_eq!(u.read_byte(RBR_THR_DLL), b'L');
        assert_eq!(u.read_byte(LSR) & LSR_DR, 0, "the far end's k was lost");
        u.write_byte(MCR, 0);
        u.tick(10 * CHAR);
        assert_eq!(u.read_byte(LSR) & LSR_DR, 0);
    }

    /// MSR's deltas: CTS, DSR and DCD on either edge, RI only as it goes
    /// inactive; a read clears them, and with EDSSI they interrupt.
    #[test]
    fn modem_deltas_and_the_trailing_edge_of_ring() {
        let (mut u, _, _) = programmed();
        u.write_byte(IER_DLM, IER_EDSSI);
        u.write_byte(MCR, MCR_LOOP | MCR_OUT1);
        assert!(!u.intr(), "ring rising is no delta");
        assert_eq!(u.read_byte(MSR), MSR_RI);
        u.write_byte(MCR, MCR_LOOP);
        assert!(u.intr());
        assert_eq!(u.read_byte(MSR), MSR_TERI);
        assert!(!u.intr());
        u.write_byte(MCR, MCR_LOOP | MCR_RTS | MCR_DTR | MCR_OUT2);
        assert_eq!(u.read_byte(MSR), MSR_CTS | MSR_DSR | MSR_DCD | 0x0b);
        assert_eq!(u.read_byte(MSR), MSR_CTS | MSR_DSR | MSR_DCD);
    }

    /// A board's wired inputs read as wired, with no deltas for them.
    #[test]
    fn wired_modem_inputs_raise_no_deltas() {
        let (u, _, _) = chip();
        let mut u = u.with_modem_inputs(MSR_DSR | MSR_DCD | MSR_CTS);
        assert_eq!(u.read_byte(MSR), MSR_DSR | MSR_DCD | MSR_CTS);
    }

    /// INTR is the chip's: OUT2 does not gate it.
    #[test]
    fn out2_does_not_gate_intr() {
        let (mut u, _, _) = programmed();
        u.write_byte(IER_DLM, IER_ETBEI);
        assert_eq!(u.read_byte(MCR) & MCR_OUT2, 0);
        assert!(u.intr());
    }

    /// The far end that honours RTS sends nothing while it is off, and
    /// nothing in loopback, where the pin is forced inactive.
    #[test]
    fn a_far_end_that_honours_rts_waits_for_it() {
        let (mut u, _, keys) = programmed();
        u.set_honours_rts(true);
        keys.send(b'r').unwrap();
        u.tick(10 * CHAR);
        assert_eq!(u.read_byte(LSR) & LSR_DR, 0);
        u.write_byte(MCR, MCR_RTS);
        u.tick(CHAR);
        assert_eq!(u.read_byte(RBR_THR_DLL), b'r');
    }

    /// The word length masks both directions.
    #[test]
    fn seven_bit_words_lose_the_top_bit() {
        let (mut u, out, _) = programmed();
        u.write_byte(LCR, 0x02);
        u.write_byte(RBR_THR_DLL, 0xc1);
        u.receive(0xe2);
        u.tick(BIT + CHAR);
        assert_eq!(out.take(), [0x41]);
        assert_eq!(u.read_byte(RBR_THR_DLL), 0x62);
    }

    /// LCR6 keeps the shift register's character off the line.
    #[test]
    fn a_break_sends_nothing() {
        let (mut u, out, _) = programmed();
        u.write_byte(LCR, 0x43);
        u.write_byte(RBR_THR_DLL, b'x');
        u.tick(BIT + CHAR);
        assert!(out.take().is_empty());
        assert_eq!(u.read_byte(LSR) & LSR_TEMT, LSR_TEMT);
    }

    /// Under `--fast-io` nothing takes time, and the far end waits for room.
    #[test]
    fn fast_io_is_instant_and_never_overruns() {
        let (mut u, out, keys) = programmed();
        u.set_fast_io();
        for c in b"abc" {
            keys.send(*c).unwrap();
        }
        u.write_byte(RBR_THR_DLL, b'A');
        assert_eq!(out.take(), b"A");
        u.tick(0);
        assert_eq!(u.read_byte(LSR) & LSR_OE, 0);
        let mut got = vec![u.read_byte(RBR_THR_DLL)];
        for _ in 0..2 {
            u.tick(0);
            got.push(u.read_byte(RBR_THR_DLL));
        }
        assert_eq!(got, b"abc");
    }

    /// A snapshot brings back everything in flight: a character half sent,
    /// one half received, the FIFO, a pending timeout's count.
    #[test]
    fn a_snapshot_round_trips_the_line_in_flight() {
        use crate::snapshot::{Reader, Snapshot, Writer};
        let (mut u, out, _) = programmed();
        u.write_byte(IIR_FCR, 0x81);
        u.write_byte(IER_DLM, 0x0f);
        u.write_byte(RBR_THR_DLL, b'S');
        u.write_byte(RBR_THR_DLL, b'T');
        u.receive(b'r');
        u.receive(b's');
        u.tick(CHAR + CHAR / 2);
        let mut w = Writer::new();
        u.save(&mut w);
        let saved = w.into_bytes();

        let (mut v, out2, _) = chip();
        v.load(&mut Reader::new(&saved)).unwrap();
        let mut w = Writer::new();
        v.save(&mut w);
        assert_eq!(w.into_bytes(), saved);
        out.take();
        for (x, o) in [(&mut u, &out), (&mut v, &out2)] {
            x.tick(CHAR / 2 + BIT);
            assert_eq!(o.take(), b"T");
            assert_eq!(x.read_byte(LSR) & (LSR_DR | LSR_TEMT), LSR_DR | LSR_TEMT);
        }
        for _ in 0..5 {
            assert_eq!(u.read_byte(IIR_FCR), v.read_byte(IIR_FCR));
            assert_eq!(u.read_byte(RBR_THR_DLL), v.read_byte(RBR_THR_DLL));
        }
    }
}
