// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Raytheon 703 DIO devices: the console teletype, the teletype multiplexer,
//! the high speed paper tape reader and punch, and the time-of-day clock.
//!
//! They hang off the 16-bit Direct Input/Output channel rather than the memory
//! space, so none is a `MemoryDevice`: the machine decodes the DIO address
//! and calls these directly, the way `Z80Sio` and `Wd1793` are driven from the
//! z80 machines' port handlers.
//!
//! The device and function codes come from the *Teletype - High Speed Paper
//! Tape I/O Driver* listing (drawing 392292, transcribed alongside the scan),
//! and are confirmed by the PTB bootstrap (drawing 390364), which drives both
//! devices with the same two instructions:
//!
//! ```text
//!     DOT 14,9    start the teleprinter's tape reader
//!     DIN 14,13   collect the frame it just read
//!     DOT 13,9    start the high speed reader
//!     DIN 13,13   collect the frame
//! ```
//!
//! Both interrupt once per character, and the program collects the character
//! with a DIN inside the service routine -- which is why the 703 is the first
//! machine in this tree that needs a working interrupt path at all. A program
//! that would rather not be interrupted asks the device's status word
//! instead, `DIN dev,0`, whose bit 7 is the interrupt not yet serviced: the
//! Paper Tape I/O System (DN 393954) runs every device that way with no level
//! enabled.
//!
//! The function codes are the 706 User's Manual's (Tables 5-14 and 5-16),
//! which lists them as bits. The 1968 listings set one more, the 8, in every
//! code they use -- `DOT 13,9` where the table has D1, `DIN 13,13` for D5,
//! `DOT 12,14` for C6 -- which on the teletype is the manual's ASCII bit
//! and on the tape devices, which are binary, selects nothing: those take
//! a code with it or without.
//!
//! Output works the same way, and the X-RAY executive listing (drawing 390779,
//! transcribed as `test/703/390779_XRAY_listing.txt` on storage) shows the
//! whole protocol, because it carries the teletype driver with it on its pages
//! titled "INTERRUPT SERVICE AREA FOR TTY AND HSPT DRIVERS":
//!
//! * The setup routine hands the *first* character to the printer directly and
//!   then returns to "WAIT FOR IRS" (card 749). Every character after that is
//!   written from inside the service routine, which the driver reaches only by
//!   being interrupted.
//! * One interrupt line serves both directions. `IRH0`, X-RAY's level 0 stub,
//!   is commented "FOR TY AND HSPT" (card 1360), and the driver's single entry
//!   `TIRS` decides what happened by testing the sign of the operation word in
//!   the caller's file table (`SAM  READ OR WRITE`, card 782) rather than by
//!   asking the hardware.
//!
//! So a `DOT dev,E` has to raise the device's interrupt when the character has
//! been printed. Nothing else advances a 703 driver's output loop, and without
//! it X-RAY hangs in its I/O monitor's wait-for-completion loop forever.
//!
//! "When the character has been printed" is a tenth of a second later, because
//! the console is a Model 33 running at ten characters a second. The teletype
//! counts that tenth in clock cycles -- it is handed the cycles the CPU spent,
//! which is the only time base a device on this bus has -- and how many cycles
//! the tenth is worth comes from the rate those cycles are being issued at
//! (`Bus::set_device_pacing_hz`, the resolved `--throttle`). So a throttled
//! machine prints ten characters a second of real time at any throttle, slow
//! motion included, and an unpaced one prints ten per 57,142 emulated cycles
//! however fast the host gets through them. The guest sees ten a second of its
//! own time either way, which is the part a program can observe.
//!
//! The time-of-day clock at the bottom is paced the same way and for the same
//! reason: a second on it is a second of wall clock, a crystal being a
//! crystal.
//!
//! The rule those two share is the whole of it: `--throttle` is a knob on the
//! cpu, and a device keeps the rate its real counterpart ran at however fast
//! the cpu is being run. `--fast-io` is the only thing that takes a device off
//! that rate, and it takes it to no rate at all.

use crate::console::ConsoleEndpoint;
use crate::cpu::ray703::CLOCK_HZ;
use std::io;
use std::path::Path;

/// DIO device codes (392292, "Individual Devices").
pub const DEV_TTY: u8 = 0xe;
pub const DEV_TAPE_READER: u8 = 0xd;
pub const DEV_TAPE_PUNCH: u8 = 0xc;
/// The Time-of-Day Clock (706 UM Table 5-1).
pub const DEV_TOD_CLOCK: u8 = 0xb;
/// The Teletype Multiplexer (706 UM Table 5-1).
pub const DEV_MUX: u8 = 0xa;

/// Characters a second for the Model 33 on the console. The driver listing
/// (392292, "Individual Devices") says it outright: "the standard Teletype
/// Model 33/35 (Automatic Send-Receive) runs at up to ten characters per
/// second". That is the 110-baud line with eleven bits to the character --
/// start, eight data, two stop -- which comes to exactly ten.
const TTY_CHARS_PER_SEC: u64 = 10;

/// The same rate as a count of clock cycles, which is the only time base a
/// device on this bus has -- see `Bus::poll_interrupt_lines`. The divisor is
/// the rate machine time is being paced at (`Tty703::set_pacing_hz`), so ten
/// characters a second stays ten a second of wall clock however fast the cpu
/// is being run; unpaced it is the machine's own clock, where 571429/10
/// truncates to 57,142 cycles, 99.9985 ms at the 1.75 us cycle -- a tenth of a
/// second to far better than a 1968 teletype's motor held it.
fn tty_char_cycles(pacing_hz: u64) -> u32 {
    (pacing_hz / TTY_CHARS_PER_SEC) as u32
}

/// The unpaced figure, the machine running at its own clock rate.
const TTY_CHAR_CYCLES: u32 = (CLOCK_HZ / TTY_CHARS_PER_SEC) as u32;

/// DIO function codes. The read functions arm a device; the collect functions
/// take the frame it captured.
///
/// The collect code is the read code with bit 2 set, not a constant: X-RAY
/// builds its collecting DIN by exclusive-oring the operation word it was
/// opened with against `X84` (`X'8004'`, card 1521), which clears the sign bit
/// that marks a read and flips exactly that bit of the function nibble. So
/// function 9 collects with D and function B collects with F.
const FN_DISCONNECT: u8 = 0x0;
const FN_READER_START: u8 = 0x8;
const FN_READ: u8 = 0x9;
const FN_READ_KEYBOARD: u8 = 0xb;
const FN_COLLECT: u8 = 0xd;
const FN_COLLECT_KEYBOARD: u8 = 0xf;
const FN_WRITE: u8 = 0xe;
/// `DIN dev,0`, "Return Status to Accumulator" (706 UM Table 5-14).
const FN_STATUS: u8 = 0x0;
/// `DIN dev,8`: the character, and nothing selected. Table 5-14 has no such
/// DIN -- every transfer it lists selects the next -- but Raytheon's
/// teletype test (DN 390443 rev B) takes its key with one, having selected
/// the keyboard with `DOT dev,B`, and selects again for the next. The code
/// is the ASCII bit with no device in its low two bits, which as a DOT is a
/// disconnect; that the character comes with it is the test's word alone.
const FN_TAKE: u8 = 0x8;

/// The status word's two bits (706 UM Table 5-15), bit 0 the most
/// significant as everywhere on this machine.
const STATUS_SELECTED: u16 = 0x8000;
const STATUS_IRQ: u16 = 0x0100;

/// The ASR-33 teletype controller: the console's, at DIO device 14.
///
/// The 703's software world is eight-bit ASCII with the high bit *set* -- the
/// driver documentation spells out CR as 8D, LF as 8A, blank as A0 and RUBOUT
/// as FF. A modern terminal wants seven, so the bit goes on at the keyboard
/// and comes off at the printer. A tape in the teletype's own reader is
/// another matter: its eight channels come through as punched, which is
/// what lets a binary tape load through the console.
pub struct Tty703 {
    console: ConsoleEndpoint,
    /// The tape in the ASR's reader and how far it has run. While there is
    /// tape left the reader is what sends, at the keyboard's ten frames a
    /// second, under either read function -- "data will also be accepted
    /// from the paper tape reader if it is manually turned ON" (706 UM
    /// 5-5.4.4) -- and the keyboard has the line again when it runs out.
    tape: Vec<u8>,
    tape_pos: usize,
    /// What the ASR's own punch has punched, while it is switched on: "paper
    /// tape is punched if the paper tape punch has been manually turned ON"
    /// (706 UM 5-5.4.3). It takes everything the printer does, all eight
    /// channels, an echoed key included. No function code reaches the switch.
    punch: Option<Vec<u8>>,
    /// Which interrupt level this device signals.
    level: u8,
    /// Set by a read function or by a collecting DIN, cleared by anything
    /// else. An unarmed teletype must not drain the keystroke channel, or
    /// characters typed before the program asks for them would vanish instead
    /// of queueing.
    armed: bool,
    /// A real Model 33 prints what you type; function 9 selects the tape
    /// reader instead and "characters read are not typed".
    echo: bool,
    /// The captured frame, waiting for the program's DIN.
    frame: Option<u8>,
    /// Completion interrupts the printer still owes, one per character it was
    /// handed. A counter and not a flag: with a character taking a tenth of a
    /// second, a second `DOT dev,E` arriving before the first has finished is
    /// reachable in a way it was not when a character completed on the next
    /// instruction, and a lost completion hangs a driver silently. Characters
    /// queue at the line rate rather than overwriting each other; nothing says
    /// what a 703 teletype did with a write on top of a busy printer, and no
    /// real driver issues one, so the choice only decides how a broken driver
    /// fails -- late output rather than a wait that never ends.
    tx_owed: u32,
    /// Cycles left in the character currently being printed. Meaningless
    /// unless `tx_owed` is nonzero.
    tx_remaining: u32,
    /// Cycles banked toward the next character the keyboard may deliver,
    /// saturating at one character time. The saturation is the point: the
    /// budget goes on accumulating while the device is unarmed or holding an
    /// uncollected frame, and without a ceiling a machine that sat in its wait
    /// loop for a second would then take ten queued keystrokes back to back at
    /// no rate at all -- which is exactly the case that matters, a line typed
    /// at a prompt. One character's credit means the first keystroke after an
    /// idle is instant and the second still waits its turn.
    rx_credit: u32,
    /// Cycles per character, [`tty_char_cycles`] of whatever rate machine time
    /// is being paced at. Zero -- set by `set_fast_io`, behind the `--fast-io`
    /// flag -- collapses every wait above to "on the next poll", which is
    /// exactly the model this device had before it was paced: completions still
    /// arrive one per poll and keystrokes still queue behind an uncollected
    /// frame, only the time is gone.
    char_cycles: u32,
    /// Cycles per frame from the reader, the same ten a second, which
    /// `--fast-io` leaves alone. A program that reads a record with a
    /// collecting DIN and disconnects on its carriage return has the time
    /// the next frame takes to do it; a frame on the next poll would raise
    /// the level first, the pulse would wait in the cpu's latch, and the
    /// program's next read would take it -- SYM I's driver loses every
    /// other card of its source that way. A typist is never that quick, so
    /// the keyboard keeps `char_cycles`.
    tape_cycles: u32,
    /// `--fast-io`, held separately from the zero it puts in `char_cycles` so
    /// that a pacing rate arriving afterwards cannot quietly put the teletype
    /// back to ten characters a second.
    fast_io: bool,
    /// The status word's bit 7, "interrupt true and has not been serviced by
    /// the transmission of a character": set by every pulse, cleared by the
    /// next transfer or select. It is how one service routine finds which of
    /// several teletypes on a shared level interrupted -- the level itself
    /// carries no device number, and X-RAY's shared-level loop (`SLOOP`,
    /// listing 390779 cards 764-771) asks each device's status in turn.
    irq: bool,
}

impl crate::snapshot::Snapshot for Tty703 {
    fn save(&self, w: &mut crate::snapshot::Writer) {
        let Tty703 {
            console: _session, tape, tape_pos, punch, level: _wiring, armed, echo, frame, tx_owed, tx_remaining,
            rx_credit, char_cycles: _session_pacing, tape_cycles: _session_reader_pacing,
            fast_io: _session_flag, irq,
        } = self;
        w.bytes(tape);
        w.u32(*tape_pos as u32);
        w.opt(punch, |w, p| w.bytes(p));
        w.bool(*armed);
        w.bool(*echo);
        w.opt(frame, |w, f| w.u8(*f));
        w.u32(*tx_owed);
        w.u32(*tx_remaining);
        w.u32(*rx_credit);
        w.bool(*irq);
    }

    fn load(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        self.tape = r.bytes()?.to_vec();
        self.tape_pos = r.u32()? as usize;
        self.punch = r.opt(|r| Ok(r.bytes()?.to_vec()))?;
        self.armed = r.bool()?;
        self.echo = r.bool()?;
        self.frame = r.opt(|r| r.u8())?;
        self.tx_owed = r.u32()?;
        self.tx_remaining = r.u32()?;
        self.rx_credit = r.u32()?;
        self.irq = r.bool()?;
        Ok(())
    }
}

impl Tty703 {
    pub fn new(console: ConsoleEndpoint, level: u8) -> Self {
        Tty703 {
            console,
            tape: Vec::new(),
            tape_pos: 0,
            punch: None,
            level,
            armed: false,
            echo: false,
            frame: None,
            tx_owed: 0,
            tx_remaining: 0,
            // A machine that has just been started has not kept the operator
            // waiting, so the first character in is free.
            rx_credit: TTY_CHAR_CYCLES,
            char_cycles: TTY_CHAR_CYCLES,
            tape_cycles: TTY_CHAR_CYCLES,
            fast_io: false,
            irq: false,
        }
    }

    /// Plug a line into the teletype: the host end of a terminal that was
    /// built unplugged.
    pub fn set_console(&mut self, console: ConsoleEndpoint) {
        self.console = console;
    }

    /// Put a tape in the ASR's reader and set its lever to START.
    pub fn load_tape(&mut self, frames: Vec<u8>) {
        self.tape = frames;
        self.tape_pos = 0;
    }

    /// Switch the ASR's punch on, blank tape in it. One already on goes on.
    pub fn punch_on(&mut self) {
        self.punch.get_or_insert_default();
    }

    /// What the ASR's punch has punched, or None if it is off.
    pub fn punched(&self) -> Option<&[u8]> {
        self.punch.as_deref()
    }

    /// Switch the ASR's punch off and take its tape out.
    pub fn punch_off(&mut self) {
        self.punch = None;
    }

    fn punch_frame(&mut self, frame: u8) {
        if let Some(p) = &mut self.punch {
            p.push(frame);
        }
    }

    /// Run at host speed instead of ten characters a second (`--fast-io`).
    pub fn set_fast_io(&mut self) {
        self.fast_io = true;
        self.char_cycles = 0;
    }

    /// The machine's RESET: nothing selected, nothing owed. The tape stays
    /// in the reader where it had got to, and the punch's switch is the
    /// operator's.
    pub fn reset(&mut self) {
        self.armed = false;
        self.echo = false;
        self.frame = None;
        self.tx_owed = 0;
        self.tx_remaining = 0;
        self.irq = false;
    }

    /// Pace the character time against `pacing_hz` cycles to the second, so
    /// that ten characters a second is ten of wall clock rather than ten per
    /// 571,429 emulated cycles. `--fast-io` outranks it: a device asked to run
    /// at host speed stays there whatever the cpu is paced to, all but the
    /// reader (see `tape_cycles`).
    pub fn set_pacing_hz(&mut self, pacing_hz: u64) {
        self.tape_cycles = tty_char_cycles(pacing_hz);
        if self.fast_io {
            return;
        }
        self.char_cycles = tty_char_cycles(pacing_hz);
        // The standing credit is one character time, and this is called before
        // the machine runs, so the first keystroke is still free.
        self.rx_credit = self.char_cycles;
    }

    pub fn dot(&mut self, function: u8, val: u16) {
        // every DOT is a transfer or a select, which is what services the
        // interrupt as far as the status word is concerned
        self.irq = false;
        match function {
            FN_WRITE => {
                // Strip the high bit the 703 conventionally carries. Bare
                // masking is what the MC6850 does too; nothing here tries to
                // be clever about the NULs and RUBOUTs that pad a tape record.
                self.console.put_char((val & 0x7f) as u8);
                self.punch_frame(val as u8);
                // The character appears on the terminal now and the printer
                // reports it finished a character time later. Printing it at
                // the completion instead would be just as defensible -- a
                // Model 33 is hammering the type box across that tenth of a
                // second either way -- but this way the pacing shows up as the
                // gap *after* each character, so a program that writes one
                // character and stops has already printed it.
                //
                // Only an idle printer starts a fresh character time; a write
                // that lands on a busy one queues behind it, so completions
                // stay a character apart however fast the program writes.
                if self.tx_owed == 0 {
                    self.tx_remaining = self.char_cycles;
                }
                self.tx_owed = self.tx_owed.saturating_add(1);
            }
            FN_READ_KEYBOARD => {
                self.armed = true;
                self.echo = true;
            }
            FN_READ => {
                self.armed = true;
                self.echo = false;
            }
            // Function 0 is the disconnect. X-RAY's M.TDISC2 ("THIS ROUTINE
            // WILL DISCONNECT THE DEVICE BEING USED") builds it by masking the
            // function nibble out of the operation word with `X7F`, which is
            // X'7FF0' (card 1517), and oring the DOT opcode back in. Anything
            // else unrecognised lands here too; there is no other stop code.
            FN_DISCONNECT => self.armed = false,
            _ => self.armed = false,
        }
    }

    pub fn din(&mut self, function: u8) -> u16 {
        match function {
            // A collecting DIN hands over the frame *and asks for the next
            // one*, so a service routine that forgets its DIN simply stops
            // receiving.
            //
            // The asking is not decoration. X-RAY starts a console read by
            // executing this instruction and nothing else: its setup routine
            // builds the collecting DIN into the cell `NSPEC` and executes it
            // under the comment "SELECT THE DEVICE" (card 701), and there is
            // no arming DOT anywhere on the read path. Booting the real
            // executive is what settled it -- with the DIN inert, X-RAY opens
            // the console, selects it, and waits forever for a keystroke the
            // teletype was never told to listen for.
            //
            // Which of the two collect codes arrived also says which half of
            // the Model 33 is being read, so it sets the echo the same way the
            // arming DOTs do.
            FN_COLLECT | FN_COLLECT_KEYBOARD => {
                self.irq = false;
                self.armed = true;
                self.echo = function == FN_COLLECT_KEYBOARD;
                self.frame.take().unwrap_or(0) as u16
            }
            FN_TAKE => {
                self.irq = false;
                self.armed = false;
                self.frame.take().unwrap_or(0) as u16
            }
            // Selected is from "a select command" (706 UM 5-5.6), which
            // every transfer is, to the disconnect: a read armed, a
            // character printing, or one printed whose interrupt is not yet
            // serviced. X-RAY's driver looks here with interrupts masked
            // before it starts a request (DN 390779 cards 660-665), so a
            // bit that dropped between two characters would let one
            // request's line take the teletype from another's.
            // Asking leaves the interrupt bit as it was: the status DIN is
            // how a shared service routine looks before it transfers.
            FN_STATUS => {
                let selected = if self.armed || self.tx_owed > 0 || self.irq { STATUS_SELECTED } else { 0 };
                selected | if self.irq { STATUS_IRQ } else { 0 }
            }
            _ => 0,
        }
    }

    /// Advance the device by `elapsed` clock cycles: finish a character the
    /// printer has now had time for, capture at most one keystroke, and report
    /// the interrupt level they should pulse as a bitmask. Nothing is captured
    /// until the program has armed the device, and nothing is captured while a
    /// frame is still uncollected.
    ///
    /// Both directions run at ten characters a second, and each keeps its own
    /// clock. Sharing one would say that printing a character delays the next
    /// keystroke, and neither the manual nor the driver listing says anything
    /// of the sort -- an ASR-33's send and receive halves are separate
    /// distributors on a full duplex line, and the program is what serializes
    /// them by never reading and writing at once.
    ///
    /// Both halves are taken in the same call rather than returning on the
    /// first. The teletype has one interrupt line, so a completion and a
    /// keystroke in the same instruction do merge into a single interrupt --
    /// but that merge belongs in the CPU's per-level latch, where the hardware
    /// does it. Dropping the *capture* would lose a keystroke, which the
    /// hardware does not do.
    pub fn poll(&mut self, elapsed: u32) -> u16 {
        let mut lines = 0;
        if self.tx_owed > 0 {
            self.tx_remaining = self.tx_remaining.saturating_sub(elapsed);
            if self.tx_remaining == 0 {
                self.tx_owed -= 1;
                // Whatever is still queued starts its own character time now.
                self.tx_remaining = if self.tx_owed > 0 { self.char_cycles } else { 0 };
                lines |= 1 << self.level;
            }
        }
        // Credit accrues whether or not anyone is listening -- the operator
        // was typing at a machine that had not asked yet -- but never past one
        // character, so a burst cannot be delivered as a burst.
        // The ceiling is the reader's frame, which `--fast-io` leaves at its
        // ten a second; the keyboard needs only its own character time.
        self.rx_credit = self.rx_credit.saturating_add(elapsed).min(self.tape_cycles);
        let from_tape = self.tape_pos < self.tape.len();
        let due = if from_tape { self.tape_cycles } else { self.char_cycles };
        if self.armed && self.frame.is_none() && self.rx_credit >= due {
            // The reader's frame as punched, or the keyboard's character
            // with the eighth bit the Model 33 sends marking.
            let next = match self.tape.get(self.tape_pos) {
                Some(&frame) => {
                    self.tape_pos += 1;
                    Some(frame)
                }
                None => self.console.try_next_char().map(|c| c | 0x80),
            };
            if let Some(frame) = next {
                // The credit is spent only when a character actually arrives,
                // so a device that is armed with nobody typing keeps its
                // standing credit and the next keystroke is not made to wait.
                self.rx_credit = 0;
                // Carriage return and line feed reach the guest as themselves.
                // A Model 33 has a key for each and the software tells them
                // apart: X-RAY's driver opens every record on a line feed
                // (8A) and closes it on a carriage return (8D), so a device
                // that folded one into the other would make the executive
                // unreachable. A program that wants to be kind can do the
                // folding itself; the demo does.
                // Function B's echo is the Model 33 printing what its own
                // keyboard sent, not the program writing; it raises no
                // completion, and owing one here would hand the program an
                // interrupt it never asked for. It costs no printer time here
                // either -- the keyboard's own rate already spaces it, and
                // charging it again would let a typist block a program's
                // output, which on a full duplex machine they cannot.
                if self.echo {
                    self.punch_frame(frame);
                    let c = frame & 0x7f;
                    self.console.put_char(c);
                    if c == 0x0d {
                        self.console.put_char(0x0a);
                    }
                }
                self.frame = Some(frame);
                lines |= 1 << self.level;
            }
        }
        if lines != 0 {
            self.irq = true;
        }
        lines
    }
}

/// The paper tape devices' functions (706 UM Table 5-16), less the 8 the
/// 1968 listings carry in every code.
const FN_TAPE_MASK: u8 = 0x7;
/// The reader's two function bits. `DOT 13,1` is read forward; `DIN 13,4`
/// transfers the character and disconnects, and `DIN 13,5` -- PTB's `DIN
/// 13,13` -- transfers it and reads forward. They are taken as bits because
/// the I/O software makes a device's function out of the caller's: "codes 9
/// and B are equivalent for every device except the teletype" (706 UM
/// 5-4.3), and a read with B reaches this reader as `DIN 13,15`, which is
/// how Conversational FORTRAN's library reads a unit assigned to it.
const FN_READ_FORWARD: u8 = 0x1;
const FN_TRANSFER: u8 = 0x4;
/// `DOT 12,2` and `DOT 12,3`, the punch's motor on and off...
const FN_PUNCH_ON: u8 = 0x2;
const FN_PUNCH_OFF: u8 = 0x3;
/// ...and `DOT 12,6`, punch the character, turning the motor on if it is
/// off: the 1968 driver's `DOT 12,14`.
const FN_PUNCH: u8 = 0x6;

/// The tape devices' status word (706 UM Table 5-17): bit 0 `STATUS_SELECTED`
/// and bit 7 `STATUS_IRQ` as the teletype has them, and bit 1 the device not
/// ready.
///
/// The table calls bit 0 "Controller Not Ready", which for the line printer
/// (5-8.4.4) is the controller busy. The text beside the table takes it the
/// other way, "has not been selected" (5-6.7) and true on a disconnect
/// (5-6.4.1), and no program at hand agrees with the text. The initial loader
/// (DN 393260 cards 107-111) takes the reader it was booted from to be this
/// one if the bit is set and the teletype's if not, and X-RAY's driver (DN
/// 390779 card 661) waits for the bit to clear before it starts either
/// device: with the text's sense neither gets a frame.
const TAPE_STATUS_NOT_READY: u16 = 0x4000;

/// Frames a second through the reader (706 UM 5-6.1).
const READER_FRAMES_PER_SEC: u64 = 300;

/// High speed paper tape reader, DIO device 13.
///
/// Read-only and one frame at a time, which is all the hardware was: "a
/// unidirectional photoelectric reader capable of reading 300 characters per
/// second". A tape is small enough to hold in memory outright -- the whole
/// point of an absolute paper tape is that it fits in the machine it loads.
///
/// Each frame comes a frame time after the read that asked for it (5-6.9:
/// "the first interrupt will occur within 3.3 milliseconds", the rest at
/// that rate), and a disconnect in the meantime means it never comes
/// ("its interrupt capability is inhibited", 5-6.4.1). A driver that reads a
/// record with `DIN 13,5` and disconnects on its carriage return depends on
/// both: SYM I's does, and with the next frame raising the level before the
/// disconnect, that pulse waits in the cpu's latch and is taken by the next
/// request the driver makes, which loses a record. So the frame time is kept
/// under `--fast-io`, as the Kaypro's floppy keeps its byte time; under
/// `--no-throttle` it is only cycles.
pub struct TapeReader703 {
    level: u8,
    frames: Vec<u8>,
    pos: usize,
    /// Reading forward: set by the read forward function, as a DOT or with
    /// a transfer, and cleared by a disconnect. PTB issues its DOT once and
    /// keeps the tape moving with the DIN that takes each frame.
    running: bool,
    /// Cycles until the moving tape brings the next frame to the lamp.
    remaining: u32,
    frame: Option<u8>,
    /// The status word's bit 7, as the teletype's: set by the pulse, cleared
    /// by the transfer that answers it or by a DOT.
    irq: bool,
    /// Cycles to a frame at the pacing rate.
    frame_cycles: u32,
    /// The tape window's view, when there is one.
    view: Option<crate::console::TapeDeckState>,
}

/// The tape is in the snapshot, as a disk is: it is what the reader holds.
impl crate::snapshot::Snapshot for TapeReader703 {
    fn save(&self, w: &mut crate::snapshot::Writer) {
        let TapeReader703 {
            level: _wiring, frames, pos, running, remaining, frame, irq, frame_cycles: _session_pacing,
            view: _window_mirror,
        } = self;
        w.bytes(frames);
        w.u32(*pos as u32);
        w.bool(*running);
        w.u32(*remaining);
        w.opt(frame, |w, f| w.u8(*f));
        w.bool(*irq);
    }

    fn load(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        self.frames = r.bytes()?.to_vec();
        self.pos = r.u32()? as usize;
        self.running = r.bool()?;
        self.remaining = r.u32()?;
        self.frame = r.opt(|r| r.u8())?;
        self.irq = r.bool()?;
        self.publish_tape();
        Ok(())
    }
}

impl TapeReader703 {
    pub fn new(level: u8) -> Self {
        let mut reader = TapeReader703 {
            level,
            frames: Vec::new(),
            pos: 0,
            running: false,
            remaining: 0,
            frame: None,
            irq: false,
            frame_cycles: 0,
            view: None,
        };
        reader.set_pacing_hz(CLOCK_HZ);
        reader
    }

    /// Show the tape in the tape window, from whatever is threaded now.
    pub fn attach_view(&mut self, view: crate::console::TapeDeckState) {
        self.view = Some(view);
        self.publish_tape();
    }

    fn publish_tape(&self) {
        if let Some(v) = &self.view {
            v.mount_reader(&self.frames, self.pos, self.running);
        }
    }

    fn publish_running(&self) {
        if let Some(v) = &self.view {
            v.set_reader_running(self.running);
        }
    }

    /// Keep 300 frames a second of wall clock at whatever rate machine time
    /// is paced. There is no `set_fast_io`: see the type's doc.
    pub fn set_pacing_hz(&mut self, pacing_hz: u64) {
        self.frame_cycles = (pacing_hz / READER_FRAMES_PER_SEC) as u32;
    }

    /// Start the tape toward the next frame, unless it is already moving.
    fn read_forward(&mut self) {
        if !self.running {
            self.running = true;
            self.remaining = self.frame_cycles;
        }
    }

    /// The machine's RESET: disconnected, the tape stopped where it is.
    pub fn reset(&mut self) {
        self.running = false;
        self.frame = None;
        self.irq = false;
        self.publish_running();
    }

    /// Mount a tape image: one byte per frame, exactly as punched.
    ///
    /// Unlike the Kaypro's floppy this is a hard error, because a tape is only
    /// ever mounted when the user named one on the command line -- silently
    /// running with no tape would look like a hung machine.
    pub fn load_image(&mut self, path: &Path) -> io::Result<()> {
        let frames = std::fs::read(path)?;
        println!("703: mounted paper tape '{}' ({} frames)", path.display(), frames.len());
        self.load_tape(frames);
        Ok(())
    }

    /// Thread a tape through the reader, its first frame under the lamp.
    /// The frame of the tape it replaces goes with that tape, and its
    /// interrupt with it; what the program had the reader doing stays as it
    /// was, the operator's hands being no DOT.
    pub fn load_tape(&mut self, frames: Vec<u8>) {
        self.frames = frames;
        self.pos = 0;
        self.frame = None;
        self.irq = false;
        self.remaining = self.frame_cycles;
        self.publish_tape();
    }

    /// Read forward or disconnect. Function 8 starts the reader as 9 does:
    /// the 1968 driver's page for this device reads "Read a Record --
    /// Function codes 8 or 9" (392292), the one code here that Table 5-16's
    /// bits do not account for. Table 5-1 has a `DOT 13,3`, read reverse,
    /// that Table 5-16 and the "unidirectional" reader of 5-6 do not; here
    /// it stops the tape like any other code that is not read forward.
    pub fn dot(&mut self, function: u8, _val: u16) {
        self.irq = false;
        if function & FN_TAPE_MASK == FN_READ_FORWARD || function == FN_READER_START {
            self.read_forward();
        } else {
            self.running = false;
        }
        self.publish_running();
    }

    /// The status word, or the frame. A transfer says in the same code
    /// whether the tape is to go on, and going on is all it takes to start:
    /// "continuous data flow is accomplished by executing input instructions
    /// (DIN) which simultaneously specify data transfer and read" (706 UM
    /// 5-6.6), and PTIOS reads a tape with that DIN and no DOT.
    pub fn din(&mut self, function: u8) -> u16 {
        if function == FN_STATUS {
            // Not ready is no character in the buffer to transfer, and
            // disconnected (5-6.4.1).
            return (if self.running { STATUS_SELECTED } else { 0 })
                | (if self.running && self.frame.is_some() { 0 } else { TAPE_STATUS_NOT_READY })
                | (if self.irq { STATUS_IRQ } else { 0 });
        }
        if function & FN_TRANSFER == 0 {
            return 0;
        }
        // The frame taken, the tape goes on to the next one from here.
        self.running = false;
        if function & FN_READ_FORWARD != 0 {
            self.read_forward();
        }
        self.publish_running();
        self.irq = false;
        self.frame.take().unwrap_or(0) as u16
    }

    /// Spend `elapsed` cycles moving the tape, and when the next frame is
    /// under the lamp, buffer it and report the level to pulse. A frame the
    /// program has not taken stops the tape on it (5-6.4.3). Running off the
    /// end simply stops interrupting, which is what an operator sees when the
    /// tape runs out of the reader.
    pub fn poll(&mut self, elapsed: u32) -> u16 {
        if !self.running || self.frame.is_some() || self.pos >= self.frames.len() {
            return 0;
        }
        self.remaining = self.remaining.saturating_sub(elapsed);
        if self.remaining > 0 {
            return 0;
        }
        self.frame = Some(self.frames[self.pos]);
        self.pos += 1;
        if let Some(v) = &self.view {
            v.set_reader_pos(self.pos);
        }
        self.irq = true;
        1 << self.level
    }
}

/// Frames a second through the punch (706 UM 5-6.1), and the second its
/// motor takes to come up to speed (5-6.5.2).
const PUNCH_FRAMES_PER_SEC: u64 = 110;

/// High speed paper tape punch, DIO device 12.
///
/// "Each character is eight data bits plus a sprocket hole", and "the
/// controller contains a one-character buffer register" (392292): a `DOT
/// 12,6` hands it a frame, and the interrupt that follows says the frame is
/// punched and the buffer free for the next. The motor is the program's to
/// run -- on with the first frame or by itself, and off only by its own
/// function, a disconnect leaving it turning -- and takes a second to come
/// up to speed, which a frame sent with the motor off waits out.
///
/// What is punched collects here until the operator tears it off
/// (`take_tape`): the tape is the machine's, like a platter, and reaches a
/// file only when someone asks for one.
pub struct TapePunch703 {
    level: u8,
    /// What has been punched since the tape was last torn off.
    tape: Vec<u8>,
    /// On line: set by the motor-on and punch functions, cleared by a
    /// disconnect, which also keeps a frame still being punched from
    /// interrupting ("its interrupt capability is inhibited", 5-6.5.1).
    on_line: bool,
    motor: bool,
    /// Cycles until the motor is up to speed.
    spin_up: u32,
    /// A frame is in the buffer, and the cycles until it is punched once
    /// the motor is up.
    busy: bool,
    remaining: u32,
    irq: bool,
    /// Cycles to a frame and to the motor's second, at the pacing rate;
    /// both zero under `--fast-io`.
    frame_cycles: u32,
    spin_up_cycles: u32,
    fast_io: bool,
    /// The tape window's view, when there is one.
    view: Option<crate::console::TapeDeckState>,
}

impl crate::snapshot::Snapshot for TapePunch703 {
    fn save(&self, w: &mut crate::snapshot::Writer) {
        let TapePunch703 {
            level: _wiring, tape, on_line, motor, spin_up, busy, remaining, irq,
            frame_cycles: _session_pacing, spin_up_cycles: _session_spin_up, fast_io: _session_flag,
            view: _window_mirror,
        } = self;
        w.bytes(tape);
        w.bool(*on_line);
        w.bool(*motor);
        w.u32(*spin_up);
        w.bool(*busy);
        w.u32(*remaining);
        w.bool(*irq);
    }

    fn load(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        self.tape = r.bytes()?.to_vec();
        self.on_line = r.bool()?;
        self.motor = r.bool()?;
        self.spin_up = r.u32()?;
        self.busy = r.bool()?;
        self.remaining = r.u32()?;
        self.irq = r.bool()?;
        self.publish_tape();
        Ok(())
    }
}

impl TapePunch703 {
    pub fn new(level: u8) -> Self {
        let mut punch = TapePunch703 {
            level,
            tape: Vec::new(),
            on_line: false,
            motor: false,
            spin_up: 0,
            busy: false,
            remaining: 0,
            irq: false,
            frame_cycles: 0,
            spin_up_cycles: 0,
            fast_io: false,
            view: None,
        };
        punch.set_pacing_hz(CLOCK_HZ);
        punch
    }

    /// Show the tape in the tape window, from what is punched now.
    pub fn attach_view(&mut self, view: crate::console::TapeDeckState) {
        self.view = Some(view);
        self.publish_tape();
    }

    fn publish_tape(&self) {
        if let Some(v) = &self.view {
            v.set_punched(&self.tape, self.motor);
        }
    }

    /// Punch at host speed (`--fast-io`).
    pub fn set_fast_io(&mut self) {
        self.fast_io = true;
        self.frame_cycles = 0;
        self.spin_up_cycles = 0;
    }

    /// Keep 110 frames a second, and the motor's second, of wall clock at
    /// whatever rate machine time is paced; `--fast-io` outranks it.
    pub fn set_pacing_hz(&mut self, pacing_hz: u64) {
        if self.fast_io {
            return;
        }
        self.frame_cycles = (pacing_hz / PUNCH_FRAMES_PER_SEC) as u32;
        self.spin_up_cycles = pacing_hz as u32;
    }

    /// The machine's RESET: disconnected and the motor off, as at power on
    /// (5-6.5.2). What is punched stays punched.
    pub fn reset(&mut self) {
        self.on_line = false;
        self.motor = false;
        self.spin_up = 0;
        self.busy = false;
        self.irq = false;
        if let Some(v) = &self.view {
            v.set_punch_motor(false);
        }
    }

    /// The tape punched so far.
    pub fn tape(&self) -> &[u8] {
        &self.tape
    }

    /// Tear the tape off: what was punched, the punch left with none.
    pub fn take_tape(&mut self) -> Vec<u8> {
        let tape = std::mem::take(&mut self.tape);
        self.publish_tape();
        tape
    }

    fn start_motor(&mut self) {
        if !self.motor {
            self.motor = true;
            self.spin_up = self.spin_up_cycles;
        }
    }

    pub fn dot(&mut self, function: u8, val: u16) {
        self.irq = false;
        match function & FN_TAPE_MASK {
            FN_PUNCH => {
                self.on_line = true;
                self.start_motor();
                // The frame is on the tape now and reported punched a frame
                // time later, as the teletype prints. One buffer: a frame
                // sent over one still being punched takes its place in the
                // timing and both are on the tape, a thing no driver does.
                self.tape.push(val as u8);
                if let Some(v) = &self.view {
                    v.punch(val as u8);
                }
                self.busy = true;
                self.remaining = self.frame_cycles;
            }
            FN_PUNCH_ON => {
                self.on_line = true;
                self.start_motor();
            }
            FN_PUNCH_OFF => self.motor = false,
            _ => self.on_line = false,
        }
        if let Some(v) = &self.view {
            v.set_punch_motor(self.motor);
        }
    }

    /// The status word; the punch has nothing else to read. Selected is a
    /// frame being punched or one punched and its interrupt not serviced, as
    /// the teletype's is for a character: the motor's own function does not set it, X-RAY's status routine turning
    /// the motor on (DN 390779 card 1544) and then waiting for the bit to be
    /// clear. Bit 4, tape supply low, is never true: the reel here does not
    /// run out.
    pub fn din(&mut self, function: u8) -> u16 {
        if function != FN_STATUS {
            return 0;
        }
        (if self.on_line && (self.busy || self.irq) { STATUS_SELECTED } else { 0 })
            | (if self.motor && self.spin_up == 0 { 0 } else { TAPE_STATUS_NOT_READY })
            | (if self.irq { STATUS_IRQ } else { 0 })
    }

    /// Spend `elapsed` cycles bringing the motor up and then punching the
    /// frame in the buffer, and report the level to pulse when it is done.
    pub fn poll(&mut self, elapsed: u32) -> u16 {
        let left = elapsed.saturating_sub(self.spin_up);
        self.spin_up = self.spin_up.saturating_sub(elapsed);
        if !self.busy || !self.motor || self.spin_up > 0 {
            return 0;
        }
        self.remaining = self.remaining.saturating_sub(left);
        if self.remaining > 0 {
            return 0;
        }
        self.busy = false;
        if !self.on_line {
            return 0;
        }
        self.irq = true;
        1 << self.level
    }
}

/// The Teletype Multiplexer, DIO device A (706 User's Manual 5-14, models
/// 76601 and 76602): one controller, sixteen teletype channels, and a
/// scanner that goes round them and stops on one that wants service.
///
/// ```text
///     DOT A,0  disconnect the channel in ACR bits 12-15
///     DOT A,1  select it for input
///     DOT A,2  select it for output: the scanner stops there at once
///     DOT A,3  send ACR bits 8-15 to the channel the scanner stopped on
///     DIN A,0  status: bit 0 the scanner stopped, bit 1 BREAK on that
///              channel, bit 15 a channel selected (Table 5-53)
///     DIN A,1  the stopped channel's word (Figure 5-25):
///              input    1 L - - chan(4-7) char(8-15), and the scanner moves on
///              output   0 A - ... chan(12-15), and it waits for DOT A,3
/// ```
///
/// A channel is in one mode at a time. An input channel wants service when
/// a character has come in; an output channel when it is ready for the next,
/// at once on selection and a character time after each `DOT A,3`. Every
/// stop pulses the multiplexer's interrupt level, and the stop holds until
/// the program has dealt with it: an input stop until its `DIN A,1`, an
/// output stop until the character is sent -- or, here, until the program
/// selects the channel for input or disconnects it instead, which is the
/// manual's "the program should normally disconnect the channel at this
/// time" taken to cover a channel with nothing more to print.
///
/// The controller has no say over echo: what a set prints of its own
/// keyboard is the set's wiring (5-14.3, NOTE). These are wired half
/// duplex, so a channel prints its own keys, the way the console's
/// function B does.
///
/// Keys reach a channel only while it is selected for input, at ten a
/// second; the rest wait in the host's queue, so the `L` bit, a character
/// that came before the last was taken, is never set. A Ctrl-C typed at a
/// channel selected for output is the set's BREAK key -- the one way to
/// interrupt a channel that is printing, since it is not listening -- and
/// sets `A` in its next output word and bit 1 of the status; selected for
/// input, a Ctrl-C is an ordinary character.
pub struct Mux703 {
    channels: Vec<MuxChannel>,
    level: u8,
    /// The channel the scanner is stopped on.
    stop: Option<usize>,
    /// Where the scanner looks next.
    next: usize,
    /// Cycles per character, as the console teletype's.
    char_cycles: u32,
    fast_io: bool,
}

/// The multiplexer's channels.
pub const MUX_CHANNELS: usize = 16;

const FN_MUX_DISCONNECT: u8 = 0x0;
const FN_MUX_INPUT: u8 = 0x1;
const FN_MUX_OUTPUT: u8 = 0x2;
const FN_MUX_SEND: u8 = 0x3;
const FN_MUX_STATUS: u8 = 0x0;
const FN_MUX_WORD: u8 = 0x1;

const MUX_STOPPED: u16 = 0x8000;
const MUX_BREAK: u16 = 0x4000;
const MUX_SELECTED: u16 = 0x0001;
const MUX_INPUT_WORD: u16 = 0x8000;

#[derive(Clone, Copy, PartialEq, Debug)]
enum MuxMode {
    Off,
    Input,
    Output,
}

struct MuxChannel {
    line: ConsoleEndpoint,
    mode: MuxMode,
    /// A character in, waiting for its `DIN A,1`.
    frame: Option<u8>,
    /// A key the set sent while selected for output, kept for when it is
    /// listening again.
    held: Option<u8>,
    /// BREAK, for the next output word.
    brk: bool,
    /// Cycles left of the character being printed.
    tx: Option<u32>,
    /// Selected for output and ready for a character.
    ready: bool,
    /// Cycles banked toward the next key, at most one character's.
    rx_credit: u32,
}

impl MuxChannel {
    fn new(line: ConsoleEndpoint) -> Self {
        MuxChannel {
            line,
            mode: MuxMode::Off,
            frame: None,
            held: None,
            brk: false,
            tx: None,
            ready: false,
            rx_credit: TTY_CHAR_CYCLES,
        }
    }

    fn wants_service(&self) -> bool {
        self.frame.is_some() || (self.mode == MuxMode::Output && self.ready)
    }
}

impl crate::snapshot::Snapshot for Mux703 {
    fn save(&self, w: &mut crate::snapshot::Writer) {
        let Mux703 { channels, level: _wiring, stop, next, char_cycles: _session_pacing, fast_io: _session_flag } = self;
        for ch in channels {
            let MuxChannel { line: _session, mode, frame, held, brk, tx, ready, rx_credit } = ch;
            w.u8(*mode as u8);
            w.opt(frame, |w, f| w.u8(*f));
            w.opt(held, |w, k| w.u8(*k));
            w.bool(*brk);
            w.opt(tx, |w, t| w.u32(*t));
            w.bool(*ready);
            w.u32(*rx_credit);
        }
        w.opt(&stop.map(|s| s as u8), |w, s| w.u8(*s));
        w.u8(*next as u8);
    }

    fn load(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        for ch in &mut self.channels {
            ch.mode = match r.u8()? {
                0 => MuxMode::Off,
                1 => MuxMode::Input,
                2 => MuxMode::Output,
                m => return Err(format!("multiplexer channel mode {m}")),
            };
            ch.frame = r.opt(|r| r.u8())?;
            ch.held = r.opt(|r| r.u8())?;
            ch.brk = r.bool()?;
            ch.tx = r.opt(|r| r.u32())?;
            ch.ready = r.bool()?;
            ch.rx_credit = r.u32()?;
        }
        self.stop = r.opt(|r| r.u8())?.map(|s| s as usize % MUX_CHANNELS);
        self.next = r.u8()? as usize % MUX_CHANNELS;
        Ok(())
    }
}

impl Mux703 {
    /// Sixteen channels with nothing on their lines.
    pub fn new(level: u8, unplugged: impl Fn() -> ConsoleEndpoint) -> Self {
        Mux703 {
            channels: (0..MUX_CHANNELS).map(|_| MuxChannel::new(unplugged())).collect(),
            level,
            stop: None,
            next: 0,
            char_cycles: TTY_CHAR_CYCLES,
            fast_io: false,
        }
    }

    /// Plug a line into channel `n`.
    pub fn attach(&mut self, n: usize, line: ConsoleEndpoint) {
        self.channels[n].line = line;
    }

    pub fn set_fast_io(&mut self) {
        self.fast_io = true;
        self.char_cycles = 0;
    }

    pub fn set_pacing_hz(&mut self, pacing_hz: u64) {
        if self.fast_io {
            return;
        }
        self.char_cycles = tty_char_cycles(pacing_hz);
        for ch in &mut self.channels {
            ch.rx_credit = self.char_cycles;
        }
    }

    /// The machine's RESET: every channel disconnected and the scanner at the
    /// first. A key held for a channel that was printing is still the
    /// operator's, waiting to be asked for.
    pub fn reset(&mut self) {
        for ch in &mut self.channels {
            ch.mode = MuxMode::Off;
            ch.frame = None;
            ch.brk = false;
            ch.tx = None;
            ch.ready = false;
        }
        self.stop = None;
        self.next = 0;
    }

    fn release(&mut self) {
        if let Some(n) = self.stop.take() {
            self.next = (n + 1) % MUX_CHANNELS;
        }
    }

    pub fn dot(&mut self, function: u8, val: u16) {
        let n = (val & 0xf) as usize;
        match function {
            FN_MUX_DISCONNECT | FN_MUX_INPUT => {
                let ch = &mut self.channels[n];
                ch.mode = if function == FN_MUX_INPUT { MuxMode::Input } else { MuxMode::Off };
                ch.ready = false;
                if function == FN_MUX_DISCONNECT {
                    ch.frame = None;
                }
                // a character still waiting keeps its stop for its DIN
                if self.stop == Some(n) && !self.channels[n].wants_service() {
                    self.release();
                }
            }
            FN_MUX_OUTPUT => {
                let ch = &mut self.channels[n];
                ch.mode = MuxMode::Output;
                ch.ready = ch.tx.is_none();
            }
            FN_MUX_SEND => {
                let Some(n) = self.stop else { return };
                let char_cycles = self.char_cycles;
                let ch = &mut self.channels[n];
                if ch.mode != MuxMode::Output || ch.frame.is_some() {
                    return;
                }
                ch.line.put_char((val & 0x7f) as u8);
                ch.tx = Some(char_cycles);
                ch.ready = false;
                self.release();
            }
            _ => {}
        }
    }

    pub fn din(&mut self, function: u8) -> u16 {
        match function {
            FN_MUX_STATUS => {
                let stopped = self.stop.map_or(0, |n| {
                    MUX_STOPPED | if self.channels[n].brk { MUX_BREAK } else { 0 }
                });
                let selected = self.channels.iter().any(|c| c.mode != MuxMode::Off);
                stopped | if selected { MUX_SELECTED } else { 0 }
            }
            FN_MUX_WORD => {
                let Some(n) = self.stop else { return 0 };
                let ch = &mut self.channels[n];
                if let Some(frame) = ch.frame.take() {
                    self.release();
                    MUX_INPUT_WORD | (n as u16) << 8 | frame as u16
                } else {
                    let brk = std::mem::take(&mut ch.brk);
                    (if brk { MUX_BREAK } else { 0 }) | n as u16
                }
            }
            _ => 0,
        }
    }

    /// Advance every channel by `elapsed` cycles -- a character printed, a
    /// key come in -- and let the scanner find the next channel wanting
    /// service, pulsing the level when it stops on one.
    pub fn poll(&mut self, elapsed: u32) -> u16 {
        let char_cycles = self.char_cycles;
        for ch in &mut self.channels {
            if let Some(left) = ch.tx {
                let left = left.saturating_sub(elapsed);
                if left == 0 {
                    ch.tx = None;
                    ch.ready = ch.mode == MuxMode::Output;
                } else {
                    ch.tx = Some(left);
                }
            }
            ch.rx_credit = ch.rx_credit.saturating_add(elapsed).min(char_cycles);
            if ch.mode == MuxMode::Off || ch.rx_credit < char_cycles {
                continue;
            }
            if ch.mode == MuxMode::Output {
                // listening only for BREAK; anything else waits its turn
                if ch.held.is_none() {
                    match ch.line.try_next_char() {
                        Some(0x03) => {
                            ch.brk = true;
                            ch.rx_credit = 0;
                        }
                        key => ch.held = key,
                    }
                }
                continue;
            }
            if ch.frame.is_some() {
                continue;
            }
            if let Some(key) = ch.held.take().or_else(|| ch.line.try_next_char()) {
                // the set prints what its keyboard sends
                ch.line.put_char(key & 0x7f);
                if key & 0x7f == 0x0d {
                    ch.line.put_char(0x0a);
                }
                ch.frame = Some(key | 0x80);
                ch.rx_credit = 0;
            }
        }
        if self.stop.is_some() {
            return 0;
        }
        let found = (0..MUX_CHANNELS).map(|i| (self.next + i) % MUX_CHANNELS).find(|&n| self.channels[n].wants_service());
        match found {
            Some(n) => {
                self.stop = Some(n);
                1 << self.level
            }
            None => 0,
        }
    }
}

/// Time-of-Day Clock, DIO device B (706 User's Manual 5-18, models 77651,
/// 77652 and 77653: the clock, its 0.1 ms extended resolution and its
/// computer time set, all three installed).
///
/// A crystal-controlled BCD counter from 00:00:00.0000 to 23:59:59.9999 --
/// stages of 10 hr, hr, 10 min, min, 10 s, s, 100 ms, 10 ms, 1 ms and
/// 0.1 ms, the tens of seconds, minutes and hours short-counted -- which the
/// program starts, stops, resets, sets and reads:
///
/// ```text
///     DOT B,0  hold, for a read       DIN B,1  word 1: 10hr hr 10min min 10s
///     DOT B,1  write word 1           DIN B,2  word 2: s 100ms 10ms ms
///     DOT B,2  write word 2           DIN B,3  word 3: 0.1 ms in bits 12-15
///     DOT B,4  stop
///     DOT B,5  reset, without stopping
///     DOT B,6  start
/// ```
///
/// Table 5-68 and Figure 5-33. A read is a hold and then the words, the
/// least significant last: reading it ends the hold, and a hold never ended
/// holds the time indefinitely (5-18.3.5). The hold stops the counter, and
/// a hold over 60 us loses accuracy (Table 5-67), so the counter remembers
/// one count that came due while it was held and loses the rest -- a read
/// that keeps to the limit costs nothing, and a clock left held stands
/// still, its interval interrupt with it. There is no status word
/// and no select or disconnect ("the clock is considered always ready"), so
/// any other DIN reads zero and any other DOT does nothing.
///
/// It interrupts only as an interval timer: a jumper takes one counter
/// stage's edge to the interrupt line (Table 5-69, ten microseconds to a
/// day). This one is jumpered to `10MS1-`, the 10 ms stage's 1 bit falling,
/// which is every 20 ms of a running count -- REX's tick, on level 2. Being
/// a stage's edge, its phase is the count's: setting or resetting the clock
/// moves it, and a stopped clock never interrupts.
///
/// The counter counts machine time: a tenth of a millisecond is a ten
/// thousandth of the rate machine time is being paced at (`set_pacing_hz`,
/// the resolved `--throttle`), so the time of day keeps up with the wall
/// clock at any throttle, and unpaced it is the machine's own. `--fast-io`
/// does not reach it -- a crystal has no I/O to hurry, and a periodic
/// interrupt with no period would never return. What it reads at power-on
/// is the factory's choice (`TodClock703::new`): the operator set it from
/// the clock's own panel.
pub struct TodClock703 {
    level: u8,
    /// Tenths of a millisecond since midnight.
    count: u32,
    running: bool,
    /// Held for a read, until word 3 is read.
    held: bool,
    /// A count that came due while held, which the release makes up.
    owed: bool,
    /// An interval edge the release crossed, for the next poll to pulse.
    edge: bool,
    /// Cycles banked toward the next tenth of a millisecond, times
    /// `TOD_COUNTS_PER_SEC`: the remainder carries forward, so the long-run
    /// rate is exact whatever the pacing rate divides into.
    acc: u64,
    /// The rate machine time is being paced at, cycles a second.
    pacing_hz: u64,
}

/// Counts a second: the 0.1 ms stage.
const TOD_COUNTS_PER_SEC: u64 = 10_000;
/// Counts in a day, where the clock goes back to zero.
const TOD_DAY: u32 = 24 * 3600 * TOD_COUNTS_PER_SEC as u32;
/// The interval jumper, 10MS1-: an interrupt each 20 ms of count.
const TOD_INTERVAL: u32 = 200;

const FN_TOD_HOLD: u8 = 0x0;
const FN_TOD_WORD1: u8 = 0x1;
const FN_TOD_WORD2: u8 = 0x2;
const FN_TOD_WORD3: u8 = 0x3;
const FN_TOD_STOP: u8 = 0x4;
const FN_TOD_RESET: u8 = 0x5;
const FN_TOD_START: u8 = 0x6;

/// A count as Figure 5-33's three words.
fn tod_words(count: u32) -> [u16; 3] {
    let tenth = count % 10;
    let ms = count / 10 % 1000;
    let secs = count / 10_000;
    let (s, m, h) = (secs % 60, secs / 60 % 60, secs / 3600);
    let w1 = (h / 10) << 14 | (h % 10) << 10 | (m / 10) << 7 | (m % 10) << 3 | (s / 10);
    let w2 = (s % 10) << 12 | (ms / 100) << 8 | (ms / 10 % 10) << 4 | (ms % 10);
    [w1 as u16, w2 as u16, tenth as u16]
}

/// The fields of a count: hours, minutes, seconds, milliseconds, tenths.
fn tod_fields(count: u32) -> [u32; 5] {
    let secs = count / 10_000;
    [secs / 3600, secs / 60 % 60, secs % 60, count / 10 % 1000, count % 10]
}

/// The count of those fields, a digit past its stage's count taken at its
/// weight and the day wrapped -- what a stage set past its short count
/// would do is not in the manual, so this does the arithmetic.
fn tod_count([h, m, s, ms, tenth]: [u32; 5]) -> u32 {
    let secs = h * 3600 + m * 60 + s;
    ((secs as u64 * TOD_COUNTS_PER_SEC + ms as u64 * 10 + tenth as u64) % TOD_DAY as u64) as u32
}

impl crate::snapshot::Snapshot for TodClock703 {
    fn save(&self, w: &mut crate::snapshot::Writer) {
        let TodClock703 { level: _wiring, count, running, held, owed, edge, acc, pacing_hz: _session_pacing } = self;
        w.u32(*count);
        w.bool(*running);
        w.bool(*held);
        w.bool(*owed);
        w.bool(*edge);
        w.u64(*acc);
    }

    fn load(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        self.count = r.u32()?;
        self.running = r.bool()?;
        self.held = r.bool()?;
        self.owed = r.bool()?;
        self.edge = r.bool()?;
        self.acc = r.u64()?;
        Ok(())
    }
}

impl TodClock703 {
    /// A running clock reading `count` tenths of a millisecond since
    /// midnight.
    pub fn new(level: u8, count: u32) -> Self {
        TodClock703 {
            level,
            count: count % TOD_DAY,
            running: true,
            held: false,
            owed: false,
            edge: false,
            acc: 0,
            pacing_hz: CLOCK_HZ,
        }
    }

    /// The clock as power reaches it: stopped, at zero.
    pub fn at_power_on(level: u8) -> Self {
        TodClock703 { running: false, ..TodClock703::new(level, 0) }
    }

    /// Set the count and start it, as the operator does from the panel.
    /// The pacing rate the machine was given stays.
    pub fn set_and_start(&mut self, count: u32) {
        self.count = count % TOD_DAY;
        self.running = true;
        self.held = false;
        self.owed = false;
        self.edge = false;
        self.acc = 0;
    }

    /// Count against `pacing_hz` cycles to the second. The banked remainder
    /// stays: a rate arriving mid-run costs at most one count early.
    pub fn set_pacing_hz(&mut self, pacing_hz: u64) {
        self.pacing_hz = pacing_hz.max(1);
    }

    /// Advance the count by `counts`, saying whether it passed an interval
    /// edge -- the day is a whole number of intervals, so the wrap is none.
    fn advance(&mut self, counts: u64) -> bool {
        let from = self.count as u64;
        let to = from + counts;
        self.count = (to % TOD_DAY as u64) as u32;
        to / TOD_INTERVAL as u64 != from / TOD_INTERVAL as u64
    }

    pub fn dot(&mut self, function: u8, val: u16) {
        let val = val as u32;
        let [h, m, s, ms, tenth] = tod_fields(self.count);
        match function {
            FN_TOD_HOLD => self.held = true,
            FN_TOD_WORD1 => {
                let h = (val >> 14 & 3) * 10 + (val >> 10 & 0xf);
                let m = (val >> 7 & 7) * 10 + (val >> 3 & 0xf);
                let s = (val & 7) * 10 + s % 10;
                self.count = tod_count([h, m, s, ms, tenth]);
            }
            FN_TOD_WORD2 => {
                let s = s / 10 * 10 + (val >> 12 & 0xf);
                let ms = (val >> 8 & 0xf) * 100 + (val >> 4 & 0xf) * 10 + (val & 0xf);
                self.count = tod_count([h, m, s, ms, tenth]);
            }
            FN_TOD_STOP => self.running = false,
            FN_TOD_RESET => self.count = 0,
            FN_TOD_START => self.running = true,
            _ => {}
        }
    }

    pub fn din(&mut self, function: u8) -> u16 {
        let words = tod_words(self.count);
        match function {
            FN_TOD_WORD1 => words[0],
            FN_TOD_WORD2 => words[1],
            FN_TOD_WORD3 => {
                if std::mem::take(&mut self.held) && std::mem::take(&mut self.owed) {
                    self.edge |= self.advance(1);
                }
                words[2]
            }
            _ => 0,
        }
    }

    /// Count the elapsed cycles and pulse the level when the count passes
    /// a multiple of the interval -- one pulse however many it passed, as
    /// the CPU's per-level latch would merge them anyway. Held, the counts
    /// that come due are one owed count and the rest lost.
    pub fn poll(&mut self, elapsed: u32) -> u16 {
        let mut edge = std::mem::take(&mut self.edge);
        if self.running {
            self.acc += elapsed as u64 * TOD_COUNTS_PER_SEC;
            let counts = self.acc / self.pacing_hz;
            self.acc %= self.pacing_hz;
            if counts > 0 {
                if self.held {
                    self.owed = true;
                } else {
                    edge |= self.advance(counts);
                }
            }
        }
        if edge {
            1 << self.level
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    /// A serial sink a test can read back, since `ConsoleEndpoint` takes
    /// ownership of the `Write` it is given.
    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A teletype with `input` queued and its output captured.
    fn tty_capturing(input: &[u8]) -> (Tty703, Captured) {
        let (tx, rx) = mpsc::channel();
        for &c in input {
            tx.send(c).unwrap();
        }
        let sink = Captured::default();
        let tty = Tty703::new(ConsoleEndpoint::new(rx, Box::new(sink.clone())), 0);
        (tty, sink)
    }

    fn tty_with_input(input: &[u8]) -> Tty703 {
        let (tx, rx) = mpsc::channel();
        for &c in input {
            tx.send(c).unwrap();
        }
        Tty703::new(ConsoleEndpoint::new(rx, Box::new(Vec::new())), 0)
    }

    #[test]
    fn an_unarmed_teletype_does_not_touch_the_keyboard() {
        let mut tty = tty_with_input(b"A");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0);
        // the keystroke is still queued, not swallowed
        tty.dot(FN_READ_KEYBOARD, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_COLLECT), 0xc1);
    }

    #[test]
    fn received_characters_carry_the_high_bit() {
        let mut tty = tty_with_input(b"Az");
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_COLLECT), 0x80 | b'A' as u16);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_COLLECT), 0x80 | b'z' as u16);
    }

    /// Carriage return and line feed are different keys on a Model 33 and
    /// different characters to the software that reads it -- X-RAY's record
    /// format opens on one and closes on the other -- so neither is folded
    /// into the other on the way in.
    #[test]
    fn carriage_return_and_line_feed_stay_distinct() {
        let mut tty = tty_with_input(b"\r\n");
        tty.dot(FN_READ, 0);
        tty.poll(TTY_CHAR_CYCLES);
        assert_eq!(tty.din(FN_COLLECT), 0x8d);
        tty.poll(TTY_CHAR_CYCLES);
        assert_eq!(tty.din(FN_COLLECT), 0x8a);
    }

    #[test]
    fn a_frame_is_held_until_it_is_collected() {
        let mut tty = tty_with_input(b"AB");
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0, "the second character waits for the first DIN");
        assert_eq!(tty.din(FN_COLLECT), 0x80 | b'A' as u16);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_COLLECT), 0x80 | b'B' as u16);
    }

    #[test]
    fn a_din_that_is_no_transfer_leaves_the_frame() {
        let mut tty = tty_with_input(b"A");
        tty.dot(FN_READ, 0);
        tty.poll(TTY_CHAR_CYCLES);
        assert_eq!(tty.din(FN_STATUS), STATUS_SELECTED | STATUS_IRQ, "status, not the frame");
        assert_eq!(tty.din(0x3), 0);
        assert_eq!(tty.din(FN_COLLECT), 0x80 | b'A' as u16);
    }

    /// `DOT dev,B`, a key, `DIN dev,8`: the character once, and no second
    /// one until the keyboard is selected again.
    #[test]
    fn the_take_function_returns_the_frame_and_selects_nothing() {
        let mut tty = tty_with_input(b"AZ");
        tty.dot(FN_READ_KEYBOARD, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_TAKE), 0x80 | b'A' as u16);
        assert_eq!(tty.din(FN_STATUS), 0, "serviced, and nothing selected");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0, "the next key waits for a select");
        assert_eq!(tty.din(FN_TAKE), 0);
        tty.dot(FN_READ_KEYBOARD, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_TAKE), 0x80 | b'Z' as u16);
    }

    #[test]
    fn status_says_selected_from_the_select_to_the_disconnect() {
        let mut tty = tty_with_input(b"");
        assert_eq!(tty.din(FN_STATUS), 0, "nothing selected at power-on");
        tty.dot(FN_READ_KEYBOARD, 0);
        assert_eq!(tty.din(FN_STATUS), STATUS_SELECTED);
        tty.dot(FN_DISCONNECT, 0);
        assert_eq!(tty.din(FN_STATUS), 0);
        tty.dot(FN_WRITE, b'A' as u16);
        assert_eq!(tty.din(FN_STATUS), STATUS_SELECTED, "printing");
        tty.poll(TTY_CHAR_CYCLES);
        assert_eq!(tty.din(FN_STATUS), STATUS_SELECTED | STATUS_IRQ, "printed, and the completion not yet serviced");
        tty.dot(FN_WRITE, b'B' as u16);
        assert_eq!(tty.din(FN_STATUS), STATUS_SELECTED);
        tty.poll(TTY_CHAR_CYCLES);
        tty.dot(FN_DISCONNECT, 0);
        assert_eq!(tty.din(FN_STATUS), 0, "the disconnect is what ends it");
    }

    /// Bit 7 stays up until a transfer or a select services it, and asking
    /// for status is neither -- so a routine on a shared level can ask each
    /// device and then serve the ones that want it.
    #[test]
    fn the_interrupt_bit_holds_until_a_transfer_or_select() {
        // a keystroke, serviced by collecting it
        let mut tty = tty_with_input(b"A");
        tty.dot(FN_READ_KEYBOARD, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_STATUS) & STATUS_IRQ, STATUS_IRQ);
        assert_eq!(tty.din(FN_STATUS) & STATUS_IRQ, STATUS_IRQ, "asking twice changes nothing");
        assert_eq!(tty.din(FN_COLLECT_KEYBOARD), 0xc1);
        assert_eq!(tty.din(FN_STATUS) & STATUS_IRQ, 0);
        // a completion, serviced by the next character, a select or a disconnect
        for service in [FN_WRITE, FN_READ_KEYBOARD, FN_READ, FN_DISCONNECT] {
            let mut tty = tty_with_input(b"");
            tty.dot(FN_WRITE, b'A' as u16);
            assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
            assert_eq!(tty.din(FN_STATUS) & STATUS_IRQ, STATUS_IRQ);
            tty.dot(service, b'B' as u16);
            assert_eq!(tty.din(FN_STATUS) & STATUS_IRQ, 0, "function {service:#x} services it");
        }
    }

    /// A completion and a keystroke in one poll are one pulse and one bit;
    /// collecting the keystroke services both, as one interrupt line would.
    #[test]
    fn a_merged_completion_and_keystroke_are_one_interrupt() {
        let mut tty = tty_with_input(b"A");
        tty.dot(FN_READ_KEYBOARD, 0);
        tty.dot(FN_WRITE, b'X' as u16);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_STATUS), STATUS_SELECTED | STATUS_IRQ);
        assert_eq!(tty.din(FN_COLLECT_KEYBOARD), 0xc1);
        assert_eq!(tty.din(FN_STATUS), STATUS_SELECTED, "still reading; nothing owed");
    }

    /// A `DOT dev,0` is how a 703 driver puts a device down between records;
    /// any other unrecognised function does the same.
    #[test]
    fn a_non_read_function_disconnects_the_input() {
        for stop in [FN_DISCONNECT, 0x3] {
            let mut tty = tty_with_input(b"AB");
            tty.dot(FN_READ, 0);
            assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
            tty.din(FN_COLLECT);
            tty.dot(stop, 0);
            assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0, "function {stop:#x} should have disconnected");
        }
    }

    #[test]
    fn output_drops_the_high_bit() {
        let (mut tty, out) = tty_capturing(b"");
        // 8D is the 703's carriage return and A0 its blank; a terminal wants
        // seven-bit ASCII.
        for c in [0x8du16, 0x8a, 0xc1, 0xa0] {
            tty.dot(FN_WRITE, c);
        }
        assert_eq!(*out.0.lock().unwrap(), b"\r\nA ");
    }

    /// The completion interrupt is the whole output protocol: a driver writes
    /// one character and does nothing more until the printer says it is done.
    #[test]
    fn a_write_raises_one_completion_interrupt() {
        let (mut tty, _out) = tty_capturing(b"");
        tty.dot(FN_WRITE, 0xc1);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1, "the printer finished the character");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0, "and says so exactly once");
    }

    #[test]
    fn every_write_raises_its_own_completion() {
        let (mut tty, _out) = tty_capturing(b"");
        for _ in 0..3 {
            tty.dot(FN_WRITE, 0xc1);
            assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
            assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0);
        }
    }

    /// The completion is a tenth of a second away, not the next instruction:
    /// the printer is a Model 33 at ten characters a second, and the whole
    /// point of pacing it is that the driver's wait loop actually waits.
    #[test]
    fn a_character_takes_a_full_character_time_to_print() {
        let (mut tty, _out) = tty_capturing(b"");
        tty.dot(FN_WRITE, 0xc1);
        // a plausible instruction's worth of cycles, many times over
        for _ in 0..1000 {
            assert_eq!(tty.poll(7), 0, "the printer is still printing");
        }
        assert_eq!(tty.poll(TTY_CHAR_CYCLES - 7000), 1, "and finishes on the cycle it is due");
    }

    /// A driver that writes ahead of the printer gets a completion for every
    /// character, a character time apart -- the counter in `tx_owed` rather
    /// than a flag, which would have dropped one and hung the second wait.
    #[test]
    fn writes_that_overrun_the_printer_each_get_their_completion() {
        let (mut tty, out) = tty_capturing(b"");
        tty.dot(FN_WRITE, 0xc1);
        tty.dot(FN_WRITE, 0xc2);
        assert_eq!(*out.0.lock().unwrap(), b"AB", "both characters went out");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1, "the first character finished");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES - 1), 0, "the second is still a character behind");
        assert_eq!(tty.poll(1), 1, "and then it too finished");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0, "with nothing else owed");
    }

    /// The keyboard sends at the same ten characters a second, so a line
    /// arriving all at once from a pipe is handed to the guest a character at
    /// a time, the way a typist -- or the 33's own tape reader -- delivered it.
    #[test]
    fn keystrokes_arrive_no_faster_than_the_keyboard_sends() {
        let mut tty = tty_with_input(b"AB");
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(0), 1, "the first keystroke is not made to wait");
        assert_eq!(tty.din(FN_COLLECT), 0xc1);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES - 1), 0, "the second is still on its way");
        assert_eq!(tty.poll(1), 1);
        assert_eq!(tty.din(FN_COLLECT), 0xc2);
    }

    /// The receive credit saturates at one character. Without that ceiling a
    /// program that sat in its wait loop for a second would bank a second's
    /// worth of cycles and then take ten queued keystrokes back to back at no
    /// rate at all -- which is exactly the case that matters, a line typed at
    /// a prompt while the guest was busy. The failure would be silent: the
    /// feature would look like it was working right up to the moment it was
    /// needed.
    #[test]
    fn a_long_idle_does_not_bank_a_burst_of_keystrokes() {
        let mut tty = tty_with_input(b"AB");
        // ten characters' worth of machine time with the device unarmed
        for _ in 0..10 {
            assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0);
        }
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(0), 1, "one character of standing credit, and no more");
        assert_eq!(tty.din(FN_COLLECT), 0xc1);
        assert_eq!(tty.poll(0), 0, "the rest of the line still arrives at ten a second");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_COLLECT), 0xc2);
    }

    /// `--fast-io` returns the device to its pre-pacing model: everything
    /// completes on the very next poll with no machine time charged, while
    /// the protocol -- one completion per write, frames held until
    /// collected -- stays exactly as it is paced.
    #[test]
    fn fast_io_charges_no_machine_time() {
        let (mut tty, _out) = tty_capturing(b"");
        tty.set_fast_io();
        tty.dot(FN_WRITE, 0xc1);
        assert_eq!(tty.poll(0), 1, "the completion needs no character time");
        assert_eq!(tty.poll(0), 0, "but still arrives exactly once");

        let mut tty = tty_with_input(b"AB");
        tty.set_fast_io();
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(0), 1);
        assert_eq!(tty.din(FN_COLLECT), 0xc1);
        assert_eq!(tty.poll(0), 1, "the second keystroke does not wait its turn");
        assert_eq!(tty.din(FN_COLLECT), 0xc2);
    }

    /// The whole of the pacing feature in one invariant: characters a *wall*
    /// second is `pacing_hz / char_cycles`, which is ten at every rate the cpu
    /// can be held to. Slow motion is what needs it -- a teletype whose
    /// character time stayed 57,142 cycles would take a minute a character at
    /// `--throttle 10000`, and a full ninety-five at `--throttle 10`.
    #[test]
    fn a_paced_teletype_prints_ten_a_second_at_any_rate() {
        // the machine's own clock, a hundredth of it, and the slow-motion demo
        for hz in [CLOCK_HZ, CLOCK_HZ / 100, 10_000, 10] {
            let (mut tty, _out) = tty_capturing(b"");
            tty.set_pacing_hz(hz);
            let expected = (hz / TTY_CHARS_PER_SEC) as u32;
            assert_eq!(tty.char_cycles, expected, "hz={hz}");

            tty.dot(FN_WRITE, 0xc1);
            assert_eq!(tty.poll(expected - 1), 0, "one cycle short of a character, hz={hz}");
            assert_eq!(tty.poll(1), 1, "hz={hz}");
        }
    }

    /// The unpaced device is the machine at its own clock rate, so a run with
    /// no `--throttle` is byte-identical to one from before there was a rate
    /// to pass -- `set_device_pacing_hz` is simply never called.
    #[test]
    fn the_unpaced_character_time_is_the_machines_own_clock() {
        let (mut tty, _out) = tty_capturing(b"");
        assert_eq!(tty.char_cycles, TTY_CHAR_CYCLES);
        tty.set_pacing_hz(CLOCK_HZ);
        assert_eq!(tty.char_cycles, TTY_CHAR_CYCLES, "the same rate changes nothing");
    }

    /// `--fast-io` outranks a pacing rate, whichever order they arrive in.
    /// The factory sets fast-io and `main` sets the rate afterwards, so a
    /// setter that recomputed the character time unconditionally would put an
    /// instant teletype back to ten a second the moment anyone throttled --
    /// and the scripted sessions that pass `--fast-io` would slow to a crawl
    /// under their own hang guards.
    #[test]
    fn fast_io_outranks_a_pacing_rate() {
        let (mut tty, _out) = tty_capturing(b"");
        tty.set_fast_io();
        tty.set_pacing_hz(CLOCK_HZ);
        assert_eq!(tty.char_cycles, 0, "still instant");
        tty.dot(FN_WRITE, 0xc1);
        assert_eq!(tty.poll(0), 1, "the completion needs no character time");
    }

    /// Waiting on the guest does not cost the operator anything: a device that
    /// is armed with nobody typing keeps its credit, so the first keystroke
    /// after a wait is instant rather than a tenth of a second late.
    #[test]
    fn an_armed_but_silent_keyboard_keeps_its_credit() {
        let (tx, rx) = mpsc::channel();
        let mut tty = Tty703::new(ConsoleEndpoint::new(rx, Box::new(Vec::new())), 0);
        tty.dot(FN_READ, 0);
        for _ in 0..5 {
            assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0, "nobody is typing");
        }
        tx.send(b'A').unwrap();
        assert_eq!(tty.poll(0), 1, "and the keystroke is taken the moment it arrives");
        assert_eq!(tty.din(FN_COLLECT), 0xc1);
    }

    /// Writing must not arm the input side -- a completion interrupt is not an
    /// invitation to read the keyboard.
    #[test]
    fn a_write_leaves_the_keyboard_disconnected() {
        let mut tty = tty_with_input(b"A");
        tty.dot(FN_WRITE, 0xc1);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1, "the completion, and nothing else");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0);
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1, "the keystroke was queued, not swallowed");
        assert_eq!(tty.din(FN_COLLECT), 0xc1);
    }

    /// One line, two causes. The device reports one level either way; merging
    /// them is the CPU's per-level latch's job, and losing the keystroke on
    /// the way is nobody's.
    #[test]
    fn a_completion_and_a_keystroke_share_the_line() {
        let mut tty = tty_with_input(b"A");
        tty.dot(FN_READ, 0);
        tty.dot(FN_WRITE, 0xc2);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1, "one level, however many causes");
        assert_eq!(tty.din(FN_COLLECT), 0xc1, "the keystroke was still captured");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0, "and the completion is not raised twice");
    }

    /// A tape in the teletype's reader comes through as punched, all eight
    /// channels, and the keyboard has the line again when it runs out.
    #[test]
    fn the_teletypes_reader_sends_frames_as_punched() {
        let (mut tty, printed) = tty_capturing(b"K");
        tty.set_fast_io();
        tty.load_tape(vec![0x00, 0x7f, 0x8a]);
        tty.dot(FN_READ, 0);
        for frame in [0x00, 0x7f, 0x8a] {
            assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
            assert_eq!(tty.din(FN_COLLECT), frame);
        }
        tty.poll(0);
        assert_eq!(tty.din(FN_COLLECT), 0x80 | b'K' as u16, "the keyboard, marking");
        assert!(printed.0.lock().unwrap().is_empty(), "function 9 does not print what it reads");
    }

    /// The ASR's punch takes what the printer is sent, all eight channels,
    /// and what is typed with the echo on -- while it is switched on.
    #[test]
    fn the_teletypes_punch_takes_what_is_printed_while_it_is_on() {
        let mut tty = tty_with_input(b"A");
        tty.set_fast_io();
        tty.dot(FN_WRITE, 0x8a);
        assert_eq!(tty.punched(), None, "off, as it is until the operator turns it on");
        tty.punch_on();
        tty.dot(FN_WRITE, 0xff8a);
        tty.dot(FN_WRITE, 0x0012);
        tty.punch_on();
        assert_eq!(tty.punched(), Some(&[0x8a, 0x12][..]), "switching it on again loses nothing");
        for _ in 0..4 {
            tty.poll(1);
        }
        tty.din(FN_COLLECT_KEYBOARD);
        for _ in 0..2 {
            tty.poll(TTY_CHAR_CYCLES);
        }
        assert_eq!(tty.punched(), Some(&[0x8a, 0x12, 0xc1][..]), "the echoed key");
        tty.punch_off();
        assert_eq!(tty.punched(), None);
    }

    /// Under `--fast-io` the reader still takes a character time a frame, so
    /// a program can disconnect behind a record's carriage return before
    /// the next frame comes; the keyboard is instant.
    #[test]
    fn the_teletypes_reader_keeps_its_rate_under_fast_io() {
        let (mut tty, _) = tty_capturing(b"K");
        tty.set_fast_io();
        tty.load_tape(vec![0x8d, 0xb1]);
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_COLLECT), 0x8d, "the carriage return, and the next read asked for");
        assert_eq!(tty.poll(20), 0, "the next frame is still a character time off");
        tty.dot(FN_DISCONNECT, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 0, "and a disconnect means it never comes");
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(0), 1, "the frame after the carriage return, once read again");
        assert_eq!(tty.din(FN_TAKE), 0xb1);
        tty.dot(FN_READ, 0);
        assert_eq!(tty.poll(0), 1, "the tape out, the keyboard is instant");
        assert_eq!(tty.din(FN_TAKE), 0x80 | b'K' as u16);
    }

    /// Function B collects with F, not D -- see the FN_ constants above.
    #[test]
    fn the_keyboard_read_collects_with_its_own_function() {
        let mut tty = tty_with_input(b"A");
        tty.dot(FN_READ_KEYBOARD, 0);
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(tty.din(FN_COLLECT_KEYBOARD), 0xc1);
    }

    /// X-RAY never issues an arming DOT on its read path -- the collecting DIN
    /// is the whole of "SELECT THE DEVICE" -- so a DIN has to start a read on
    /// a teletype nothing else has spoken to.
    #[test]
    fn a_collecting_din_starts_the_read() {
        let mut tty = tty_with_input(b"A");
        assert_eq!(tty.din(FN_COLLECT_KEYBOARD), 0, "nothing captured yet");
        assert_eq!(tty.poll(TTY_CHAR_CYCLES), 1, "but the device is now listening");
        assert_eq!(tty.din(FN_COLLECT_KEYBOARD), 0xc1);
    }

    /// The collect function says which half of the Model 33 is being read, and
    /// only its keyboard prints what it sends.
    #[test]
    fn the_collect_function_sets_the_echo() {
        let (mut tty, out) = tty_capturing(b"AB");
        tty.din(FN_COLLECT_KEYBOARD);
        tty.poll(TTY_CHAR_CYCLES);
        assert_eq!(*out.0.lock().unwrap(), b"A");
        tty.din(FN_COLLECT);
        tty.poll(TTY_CHAR_CYCLES);
        assert_eq!(*out.0.lock().unwrap(), b"A", "function D does not type");
    }

    /// Function B is the Model 33 keyboard, which prints what you type;
    /// function 9 is its tape reader, whose "characters read are not typed".
    #[test]
    fn only_the_keyboard_function_echoes() {
        let (mut tty, out) = tty_capturing(b"A\r");
        tty.dot(FN_READ_KEYBOARD, 0);
        tty.poll(TTY_CHAR_CYCLES);
        // function B's own collect code, which keeps the echo on
        tty.din(FN_COLLECT_KEYBOARD);
        tty.poll(TTY_CHAR_CYCLES);
        assert_eq!(*out.0.lock().unwrap(), b"A\r\n", "a bare CR needs the LF added");

        let (mut tty, out) = tty_capturing(b"A");
        tty.dot(FN_READ, 0);
        tty.poll(TTY_CHAR_CYCLES);
        assert!(out.0.lock().unwrap().is_empty());
    }

    /// One frame time, unpaced.
    const READER_FRAME: u32 = (CLOCK_HZ / READER_FRAMES_PER_SEC) as u32;

    /// 5-6.9: each frame a frame time after the read that asked for it.
    #[test]
    fn the_reader_reads_300_frames_a_second() {
        let mut reader = TapeReader703::new(0);
        reader.load_tape(vec![0x11, 0x22]);
        reader.dot(FN_READ_FORWARD, 0);
        assert_eq!(reader.poll(READER_FRAME - 1), 0, "the tape is still moving");
        assert_eq!(reader.poll(1), 1);
        assert_eq!(reader.din(FN_TRANSFER | FN_READ_FORWARD), 0x11);
        assert_eq!(reader.poll(READER_FRAME - 1), 0);
        assert_eq!(reader.poll(1), 1);
        assert_eq!(reader.din(FN_TRANSFER), 0x22);
    }

    /// 5-6.4.1: a disconnect inhibits the interrupt of the frame on its way,
    /// which is what lets a driver take a record's carriage return with a
    /// reading transfer and disconnect after it, as SYM I's does. The next
    /// read forward reads the frame after the one taken.
    #[test]
    fn a_disconnect_stops_the_frame_on_its_way() {
        let mut reader = TapeReader703::new(0);
        reader.load_tape(vec![0x8d, 0xa0, 0x8a]);
        reader.dot(FN_READ_FORWARD, 0);
        reader.poll(READER_FRAME);
        assert_eq!(reader.din(FN_TRANSFER | FN_READ_FORWARD), 0x8d);
        reader.poll(10);
        reader.dot(FN_DISCONNECT, 0);
        assert_eq!(reader.poll(10 * READER_FRAME), 0, "no interrupt after a disconnect");
        reader.dot(FN_READ_FORWARD, 0);
        assert_eq!(reader.poll(READER_FRAME), 1);
        assert_eq!(reader.din(FN_TRANSFER | FN_READ_FORWARD), 0xa0);
    }

    /// The frame time follows the pacing rate, as the punch's does.
    #[test]
    fn the_readers_frame_follows_the_pacing() {
        let mut reader = TapeReader703::new(0);
        reader.set_pacing_hz(3000);
        reader.load_tape(vec![0x11]);
        reader.dot(FN_READ_FORWARD, 0);
        assert_eq!(reader.poll(9), 0);
        assert_eq!(reader.poll(1), 1);
    }

    #[test]
    fn a_tape_reader_needs_starting() {
        let mut reader = TapeReader703::new(0);
        reader.load_tape(vec![0x01, 0x02]);
        assert_eq!(reader.poll(READER_FRAME), 0);
        reader.dot(FN_READ, 0);
        assert_eq!(reader.poll(READER_FRAME), 1);
        assert_eq!(reader.din(FN_COLLECT), 0x01);
        assert_eq!(reader.poll(READER_FRAME), 1);
        assert_eq!(reader.din(FN_COLLECT), 0x02);
    }

    #[test]
    fn running_off_the_end_of_the_tape_stops_interrupting() {
        let mut reader = TapeReader703::new(3);
        reader.load_tape(vec![0xff]);
        reader.dot(FN_READER_START, 0);
        assert_eq!(reader.poll(READER_FRAME), 1 << 3, "the level is configurable");
        reader.din(FN_COLLECT);
        assert_eq!(reader.poll(READER_FRAME), 0);
        assert_eq!(reader.din(FN_COLLECT), 0);
    }

    #[test]
    fn an_empty_tape_never_interrupts() {
        let mut reader = TapeReader703::new(0);
        reader.dot(FN_READ, 0);
        assert_eq!(reader.poll(READER_FRAME), 0);
    }

    /// Table 5-16's codes, the 1968 listings', and the keyboard read's
    /// that the I/O software sends any device are the same functions.
    #[test]
    fn the_reader_takes_the_tables_codes_and_the_listings() {
        for (forward, transfer) in [(0x1, 0x5), (0x9, 0xd), (0x9, 0xf)] {
            let mut reader = TapeReader703::new(0);
            reader.load_tape(vec![0x11, 0x22]);
            reader.dot(forward, 0);
            assert_eq!(reader.poll(READER_FRAME), 1);
            assert_eq!(reader.din(transfer), 0x11);
            assert_eq!(reader.poll(READER_FRAME), 1, "the transfer read forward");
            assert_eq!(reader.din(transfer), 0x22);
        }
    }

    /// Table 5-1's `DOT 13,3`, read reverse, moves no tape here.
    #[test]
    fn the_reader_does_not_read_in_reverse() {
        let mut reader = TapeReader703::new(0);
        reader.load_tape(vec![0x11]);
        reader.dot(0x3, 0);
        assert_eq!(reader.poll(READER_FRAME), 0);
        assert_eq!(reader.din(FN_STATUS), 0x4000);
    }

    /// Bit 0 is the reader selected, whatever 5-6.7 says of it (see
    /// `TAPE_STATUS_NOT_READY`), bit 1 nothing read to transfer, and bit 7 a
    /// frame the program has not yet taken.
    #[test]
    fn the_readers_status_says_selected_not_ready_and_interrupting() {
        let mut reader = TapeReader703::new(0);
        reader.load_tape(vec![0x11, 0x22]);
        assert_eq!(reader.din(FN_STATUS), 0x4000, "never selected");
        reader.dot(FN_READ_FORWARD, 0);
        assert_eq!(reader.din(FN_STATUS), 0xc000, "moving, nothing read yet");
        reader.poll(READER_FRAME);
        assert_eq!(reader.din(FN_STATUS), 0x8100);
        assert_eq!(reader.din(FN_STATUS), 0x8100, "asking twice changes nothing");
        assert_eq!(reader.din(FN_TRANSFER | FN_READ_FORWARD), 0x11);
        assert_eq!(reader.din(FN_STATUS), 0xc000);
        reader.poll(READER_FRAME);
        reader.dot(FN_DISCONNECT, 0);
        assert_eq!(reader.din(FN_STATUS), 0x4000, "disconnected");
    }

    /// `DIN 13,4` takes the frame and stops the tape; `DIN 13,5` with the
    /// reader stopped starts it, the DIN-only read X-RAY's driver makes.
    #[test]
    fn a_transfer_says_whether_the_tape_goes_on() {
        let mut reader = TapeReader703::new(0);
        reader.load_tape(vec![0x11, 0x22, 0x33]);
        reader.dot(FN_READ_FORWARD, 0);
        reader.poll(READER_FRAME);
        assert_eq!(reader.din(FN_TRANSFER), 0x11);
        assert_eq!(reader.poll(READER_FRAME), 0, "stopped");
        assert_eq!(reader.din(FN_STATUS), 0x4000);
        assert_eq!(reader.din(FN_TRANSFER | FN_READ_FORWARD), 0, "nothing in the buffer, and the tape moves");
        assert_eq!(reader.poll(READER_FRAME), 1);
        assert_eq!(reader.din(FN_TRANSFER | FN_READ_FORWARD), 0x22);
    }

    /// A tape changed under a running reader reads from its first frame.
    #[test]
    fn a_new_tape_reads_from_its_start() {
        let mut reader = TapeReader703::new(0);
        reader.load_tape(vec![0x11, 0x22]);
        reader.dot(FN_READ_FORWARD, 0);
        reader.poll(READER_FRAME);
        reader.load_tape(vec![0x77]);
        assert_eq!(reader.din(FN_STATUS), 0xc000, "the old tape's frame went with it, and its interrupt");
        reader.poll(READER_FRAME);
        assert_eq!(reader.din(FN_TRANSFER | FN_READ_FORWARD), 0x77);
    }

    // -- the punch ---------------------------------------------------------

    /// The tape window follows the reader frame by frame and both devices
    /// through a restore, and is no part of what is saved.
    #[test]
    fn the_tape_view_follows_the_devices_and_a_restore() {
        use crate::snapshot::{Reader, Snapshot, Writer};
        let deck = crate::console::TapeDeckState::new();
        let mut reader = TapeReader703::new(0);
        reader.load_tape(vec![1, 2, 3]);
        let mut punch = punch_at_host_speed();
        punch.dot(FN_PUNCH, 0x77);
        let (mut bare_r, mut bare_p) = (Writer::new(), Writer::new());
        reader.save(&mut bare_r);
        punch.save(&mut bare_p);

        reader.attach_view(deck.clone());
        punch.attach_view(deck.clone());
        let snap = deck.snapshot();
        assert_eq!((&snap.reader_tape[..], snap.punch_tail.as_slice()), (&[1, 2, 3][..], &[0x77][..]), "synced on attach");
        reader.dot(FN_READ_FORWARD, 0);
        assert!(deck.snapshot().reader_running);
        while reader.poll(1000) == 0 {}
        assert_eq!(deck.snapshot().reader_pos, 1);

        let (mut w_r, mut w_p) = (Writer::new(), Writer::new());
        reader.save(&mut w_r);
        punch.save(&mut w_p);
        let (saved_r, saved_p) = (w_r.into_bytes(), w_p.into_bytes());
        assert_eq!(saved_p, bare_p.into_bytes(), "the view is not saved");
        assert_ne!(saved_r, bare_r.into_bytes(), "the reader has moved on");

        reader.load_tape(vec![9; 10]);
        punch.dot(FN_PUNCH, 0x55);
        reader.load(&mut Reader::new(&saved_r)).unwrap();
        punch.load(&mut Reader::new(&saved_p)).unwrap();
        let snap = deck.snapshot();
        assert_eq!((&snap.reader_tape[..], snap.reader_pos), (&[1, 2, 3][..], 1));
        assert_eq!((snap.punch_count, snap.punch_tail.as_slice()), (1, &[0x77][..]));
    }

    fn punch_at_host_speed() -> TapePunch703 {
        let mut punch = TapePunch703::new(0);
        punch.set_fast_io();
        punch
    }

    /// A frame is all eight bits of the accumulator's low half, and each
    /// raises one interrupt when it is punched.
    #[test]
    fn the_punch_punches_eight_bits_and_interrupts_per_frame() {
        for function in [FN_PUNCH, 0xe] {
            let mut punch = punch_at_host_speed();
            for frame in [0x00u16, 0x8a, 0x12ff] {
                punch.dot(function, frame);
                assert_eq!(punch.poll(0), 1);
                assert_eq!(punch.poll(0), 0, "one interrupt a frame");
            }
            assert_eq!(punch.tape(), [0x00, 0x8a, 0xff]);
        }
    }

    /// Table 5-17 for the punch: bit 0 from a frame sent to the disconnect, bit 1 the motor not up to
    /// speed, bit 7 the interrupt not serviced.
    #[test]
    fn the_punchs_status_follows_the_motor_and_the_select() {
        let mut punch = punch_at_host_speed();
        assert_eq!(punch.din(FN_STATUS), 0x4000, "off line, motor off");
        punch.dot(FN_PUNCH_ON, 0);
        assert_eq!(punch.din(FN_STATUS), 0, "the motor alone selects nothing");
        assert_eq!(punch.poll(0), 0, "5-6.5.2: no interrupt for the motor");
        punch.dot(FN_PUNCH, 0x55);
        assert_eq!(punch.din(FN_STATUS), 0x8000);
        punch.poll(0);
        assert_eq!(punch.din(FN_STATUS), 0x8100, "punched, and still selected");
        punch.dot(FN_DISCONNECT, 0);
        assert_eq!(punch.din(FN_STATUS), 0, "5-6.5.1: a disconnect leaves the motor on");
        punch.dot(FN_PUNCH_OFF, 0);
        assert_eq!(punch.din(FN_STATUS), 0x4000);
    }

    /// The motor takes a second to come up, a frame sent with it off waits
    /// that second out, and frames after it are a hundred and ten to the
    /// second.
    #[test]
    fn a_cold_punch_takes_a_second_and_then_110_frames_a_second() {
        let hz = CLOCK_HZ as u32;
        let frame = (CLOCK_HZ / 110) as u32;
        let mut punch = TapePunch703::new(0);
        punch.dot(FN_PUNCH, 0x01);
        assert_eq!(punch.din(FN_STATUS), 0xc000, "not up to speed");
        assert_eq!(punch.poll(hz - 1), 0);
        assert_eq!(punch.poll(1), 0, "up to speed, the frame not yet punched");
        assert_eq!(punch.din(FN_STATUS), 0x8000);
        assert_eq!(punch.poll(frame - 1), 0);
        assert_eq!(punch.poll(1), 1);
        punch.dot(FN_PUNCH, 0x02);
        assert_eq!(punch.poll(frame - 1), 0);
        assert_eq!(punch.poll(1), 1, "no second wait with the motor running");
    }

    /// 5-6.5.1: a disconnected punch does not interrupt, though the frame
    /// it was handed is on the tape.
    #[test]
    fn a_disconnect_keeps_a_frame_from_interrupting() {
        let mut punch = punch_at_host_speed();
        punch.dot(FN_PUNCH, 0x41);
        punch.dot(FN_DISCONNECT, 0);
        assert_eq!(punch.poll(0), 0);
        assert_eq!(punch.din(FN_STATUS) & STATUS_IRQ, 0);
        assert_eq!(punch.take_tape(), [0x41]);
        assert!(punch.tape().is_empty(), "torn off");
    }

    // -- the teletype multiplexer -------------------------------------------

    /// A multiplexer with three plugged channels: their keyboards and their
    /// papers.
    fn mux_lines() -> (Mux703, Vec<mpsc::Sender<u8>>, Vec<Captured>) {
        let unplugged = || ConsoleEndpoint::new(mpsc::channel().1, Box::new(io::sink()));
        let mut mux = Mux703::new(0, unplugged);
        let (mut keys, mut papers) = (Vec::new(), Vec::new());
        for n in 0..3 {
            let (tx, rx) = mpsc::channel();
            let paper = Captured::default();
            mux.attach(n, ConsoleEndpoint::new(rx, Box::new(paper.clone())));
            keys.push(tx);
            papers.push(paper);
        }
        (mux, keys, papers)
    }

    /// Figure 5-25's input word and Table 5-53's status: a key on a
    /// listening channel stops the scanner there with an interrupt, and the
    /// DIN that takes it moves the scanner on. The set prints its own key.
    #[test]
    fn a_key_on_a_listening_channel_is_its_input_word() {
        let (mut mux, keys, papers) = mux_lines();
        assert_eq!(mux.din(FN_MUX_STATUS), 0, "nothing selected");
        keys[2].send(b'\r').unwrap();
        assert_eq!(mux.poll(TTY_CHAR_CYCLES), 0, "not listening: the key waits");
        mux.dot(FN_MUX_INPUT, 2);
        assert_eq!(mux.poll(0), 1, "an interrupt on the multiplexer's level");
        assert_eq!(mux.din(FN_MUX_STATUS), MUX_STOPPED | MUX_SELECTED);
        assert_eq!(mux.din(FN_MUX_WORD), 0x8000 | 2 << 8 | 0x8d, "1 L -- chan char");
        assert_eq!(mux.din(FN_MUX_STATUS), MUX_SELECTED, "released");
        assert_eq!(*papers[2].0.lock().unwrap(), b"\r\n", "the set's own carriage return");
        assert_eq!(mux.din(FN_MUX_WORD), 0, "no stop, no word");
    }

    /// Selecting a channel for output stops the scanner there at once; each
    /// character sent releases it, and the channel asks again a character
    /// time later.
    #[test]
    fn an_output_channel_asks_for_each_character_a_character_time_apart() {
        let (mut mux, _keys, papers) = mux_lines();
        mux.dot(FN_MUX_OUTPUT, 1);
        assert_eq!(mux.poll(0), 1);
        assert_eq!(mux.din(FN_MUX_WORD), 1, "0 A ... chan");
        assert_eq!(mux.din(FN_MUX_STATUS), MUX_STOPPED | MUX_SELECTED, "an output stop holds");
        mux.dot(FN_MUX_SEND, 0x80 | b'H' as u16);
        assert_eq!(mux.din(FN_MUX_STATUS), MUX_SELECTED, "sent: released");
        assert_eq!(mux.poll(TTY_CHAR_CYCLES - 1), 0, "still printing");
        assert_eq!(mux.poll(1), 1, "ready for the next");
        assert_eq!(mux.din(FN_MUX_WORD), 1);
        mux.dot(FN_MUX_SEND, 0x80 | b'I' as u16);
        assert_eq!(*papers[1].0.lock().unwrap(), b"HI");

        // nothing more to say: back to listening releases the stop
        assert_eq!(mux.poll(TTY_CHAR_CYCLES), 1);
        mux.dot(FN_MUX_INPUT, 1);
        assert_eq!(mux.din(FN_MUX_STATUS), MUX_SELECTED);
        assert_eq!(mux.poll(TTY_CHAR_CYCLES), 0);
    }

    /// One stop at a time, and the scanner goes round from where it last
    /// stopped, so no channel is starved.
    #[test]
    fn the_scanner_serves_one_channel_at_a_time_round_robin() {
        let (mut mux, keys, _papers) = mux_lines();
        for (n, key) in keys.iter().enumerate() {
            key.send(b'a' + n as u8).unwrap();
            key.send(b'x').unwrap();
            mux.dot(FN_MUX_INPUT, n as u16);
        }
        let mut order = Vec::new();
        for _ in 0..6 {
            assert_eq!(mux.poll(TTY_CHAR_CYCLES), 1);
            assert_eq!(mux.poll(TTY_CHAR_CYCLES), 0, "still stopped on the last");
            let word = mux.din(FN_MUX_WORD);
            order.push(((word >> 8 & 0xf) as u8, (word & 0x7f) as u8));
        }
        assert_eq!(order, [(0, b'a'), (1, b'b'), (2, b'c'), (0, b'x'), (1, b'x'), (2, b'x')]);
    }

    /// A disconnected channel is the set in LOCAL: nothing reaches the
    /// computer, and the stop on it goes.
    #[test]
    fn a_disconnected_channel_is_not_served() {
        let (mut mux, keys, _papers) = mux_lines();
        mux.dot(FN_MUX_OUTPUT, 0);
        assert_eq!(mux.poll(0), 1);
        mux.dot(FN_MUX_DISCONNECT, 0);
        assert_eq!(mux.din(FN_MUX_STATUS), 0, "released, and nothing selected");
        keys[0].send(b'k').unwrap();
        assert_eq!(mux.poll(10 * TTY_CHAR_CYCLES), 0);
    }

    /// A Ctrl-C at a channel that is printing is its BREAK key: A in the
    /// next output word and bit 1 of the status. Listening, it is a key.
    #[test]
    fn break_is_ctrl_c_while_printing_and_a_key_while_listening() {
        let (mut mux, keys, _papers) = mux_lines();
        mux.dot(FN_MUX_OUTPUT, 0);
        assert_eq!(mux.poll(0), 1);
        mux.dot(FN_MUX_SEND, 0x80 | b'.' as u16);
        keys[0].send(0x03).unwrap();
        keys[0].send(b'q').unwrap();
        assert_eq!(mux.poll(TTY_CHAR_CYCLES), 1, "ready again");
        assert_eq!(mux.din(FN_MUX_STATUS), MUX_STOPPED | MUX_BREAK | MUX_SELECTED);
        assert_eq!(mux.din(FN_MUX_WORD), MUX_BREAK, "0 A ... channel 0");
        assert_eq!(mux.din(FN_MUX_WORD), 0, "taken");
        mux.dot(FN_MUX_INPUT, 0);
        assert_eq!(mux.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(mux.din(FN_MUX_WORD), 0x8000 | (0x80 | b'q' as u16), "the key behind it kept");
        keys[0].send(0x03).unwrap();
        assert_eq!(mux.poll(TTY_CHAR_CYCLES), 1);
        assert_eq!(mux.din(FN_MUX_WORD), 0x8083, "listening, Ctrl-C is a character");
    }

    /// Keys come at ten a second a channel, and `--fast-io` takes the time
    /// out of both directions; a pacing rate after it changes nothing.
    #[test]
    fn the_multiplexer_keeps_the_teletype_rate_until_fast_io() {
        let (mut mux, keys, _papers) = mux_lines();
        keys[0].send(b'a').unwrap();
        keys[0].send(b'b').unwrap();
        mux.dot(FN_MUX_INPUT, 0);
        assert_eq!(mux.poll(0), 1, "the first key is free");
        mux.din(FN_MUX_WORD);
        assert_eq!(mux.poll(TTY_CHAR_CYCLES - 1), 0);
        assert_eq!(mux.poll(1), 1);
        mux.din(FN_MUX_WORD);

        mux.set_fast_io();
        mux.set_pacing_hz(CLOCK_HZ / 100);
        keys[0].send(b'c').unwrap();
        assert_eq!(mux.poll(0), 1);
        mux.din(FN_MUX_WORD);
        mux.dot(FN_MUX_OUTPUT, 0);
        assert_eq!(mux.poll(0), 1);
        mux.dot(FN_MUX_SEND, b'z' as u16);
        assert_eq!(mux.poll(0), 1, "printed on the next poll");
    }

    // -- the time-of-day clock ---------------------------------------------

    /// 13:45:27.3916, in tenths of a millisecond.
    const TOD_SAMPLE: u32 = ((13 * 3600 + 45 * 60 + 27) * 10_000) + 3916;

    /// Figure 5-33, bit 0 the most significant: word 1 is 10 hr (2 bits),
    /// hr, 10 min (3), min, 10 s (3); word 2 is s, 100 ms, 10 ms, ms; word 3
    /// the tenths in bits 12-15.
    #[test]
    fn the_words_are_figure_5_33s_bcd() {
        let mut clk = TodClock703::new(2, TOD_SAMPLE);
        assert_eq!(clk.din(FN_TOD_WORD1), 0x4e2a); // 1 3 4 5 2: 01 0011 100 0101 010
        assert_eq!(clk.din(FN_TOD_WORD2), 0x7391);
        assert_eq!(clk.din(FN_TOD_WORD3), 0x0006);
        assert_eq!(clk.din(0), 0, "no status word");
        assert_eq!(clk.din(7), 0);
    }

    /// A hold stops the clock until the least significant word is read.
    /// One count that came due meanwhile is made up at the release, so a
    /// read inside the 60 us limit costs nothing; the rest are lost, and a
    /// hold never ended holds the time, and the interval, for good.
    #[test]
    fn a_hold_stops_the_clock_until_word_3_is_read() {
        let mut clk = TodClock703::new(2, TOD_SAMPLE);
        clk.dot(FN_TOD_HOLD, 0);
        assert_eq!(clk.poll(CLOCK_HZ as u32), 0, "a second held: no interval");
        assert_eq!(clk.din(FN_TOD_WORD1), 0x4e2a); // 1 3 4 5 2: 01 0011 100 0101 010
        assert_eq!(clk.din(FN_TOD_WORD2), 0x7391, "still the held time");
        clk.dot(FN_TOD_HOLD, 0); // a second hold changes nothing
        assert_eq!(clk.din(FN_TOD_WORD2), 0x7391, "word 2 does not end it");
        assert_eq!(clk.din(FN_TOD_WORD3), 0x0006, "the held tenths");
        assert_eq!(clk.din(FN_TOD_WORD3), 0x0007, "the owed count made up, the rest lost");

        // a hold shorter than a count loses nothing at all
        let mut short = TodClock703::new(2, 0);
        let mut long = TodClock703::new(2, 0);
        for _ in 0..1000 {
            short.dot(FN_TOD_HOLD, 0);
            short.poll(20);
            short.din(FN_TOD_WORD3);
            short.poll(37);
            long.poll(57);
        }
        assert_eq!(short.count, long.count);
    }

    #[test]
    fn reset_does_not_stop_it_and_stop_and_start_do() {
        let mut clk = TodClock703::new(2, TOD_SAMPLE);
        clk.dot(FN_TOD_RESET, 0);
        assert_eq!(clk.din(FN_TOD_WORD1), 0);
        clk.poll(CLOCK_HZ as u32);
        assert_eq!(clk.din(FN_TOD_WORD2), 0x1000, "counting from zero");
        clk.dot(FN_TOD_STOP, 0);
        assert_eq!(clk.poll(10 * CLOCK_HZ as u32), 0);
        assert_eq!(clk.din(FN_TOD_WORD2), 0x1000, "stopped");
        clk.dot(FN_TOD_START, 0);
        clk.poll(CLOCK_HZ as u32);
        assert_eq!(clk.din(FN_TOD_WORD2), 0x2000);
    }

    /// The computer time set: stop, reset, write the two words, start.
    /// The tenths stage cannot be set and is zero from the reset.
    #[test]
    fn the_time_is_set_by_writing_words_1_and_2() {
        let mut clk = TodClock703::new(2, TOD_SAMPLE);
        clk.dot(FN_TOD_STOP, 0);
        clk.dot(FN_TOD_RESET, 0);
        clk.dot(FN_TOD_WORD1, 0x8ecd); // 23:59:5x -- 10 0011 101 1001 101
        clk.dot(FN_TOD_WORD2, 0x9998); // x9.998
        assert_eq!(clk.din(FN_TOD_WORD1), 0x8ecd);
        assert_eq!(clk.din(FN_TOD_WORD2), 0x9998);
        assert_eq!(clk.din(FN_TOD_WORD3), 0);
        clk.dot(FN_TOD_START, 0);
        // 2.5 ms later it is a little past midnight: every stage short-counts
        clk.poll((CLOCK_HZ / 400) as u32);
        assert_eq!(clk.din(FN_TOD_WORD1), 0);
        assert_eq!(clk.din(FN_TOD_WORD2) & 0xfff0, 0);
    }

    /// The interval jumper: one pulse per 20 ms of count, no drift over
    /// chunks that never divide evenly, and the phase the count's.
    #[test]
    fn the_interval_is_every_20_ms_of_count_and_follows_its_phase() {
        let mut clk = TodClock703::new(5, 0); // the level is the wiring's
        let mut pulses = 0;
        let mut fed = 0;
        while fed < CLOCK_HZ as u32 {
            let chunk = 13.min(CLOCK_HZ as u32 - fed);
            if clk.poll(chunk) != 0 {
                assert_eq!(clk.poll(0), 0);
                pulses += 1;
            }
            fed += chunk;
        }
        assert_eq!(pulses, 50, "fifty a second");

        // a count 1 ms short of an edge interrupts after 1 ms
        clk.dot(FN_TOD_STOP, 0);
        clk.dot(FN_TOD_RESET, 0);
        clk.dot(FN_TOD_WORD2, 0x0019); // 19 ms
        clk.dot(FN_TOD_START, 0);
        let ms = (CLOCK_HZ / 1000) as u32;
        assert_eq!(clk.poll(ms - 2), 0);
        assert_eq!(clk.poll(4), 1 << 5);
    }

    #[test]
    fn a_stopped_clock_never_interrupts() {
        let mut clk = TodClock703::new(2, 0);
        clk.dot(FN_TOD_STOP, 0);
        for _ in 0..10 {
            assert_eq!(clk.poll(CLOCK_HZ as u32), 0);
        }
    }

    /// The count is machine time paced at the resolved throttle: a second
    /// of the pacing rate's cycles is a second on the clock, at any rate.
    #[test]
    fn a_second_of_the_pacing_rate_is_a_second_on_the_clock() {
        for hz in [CLOCK_HZ, CLOCK_HZ / 100, CLOCK_HZ * 4, 10_000, 1_000_000] {
            let mut clk = TodClock703::new(2, 0);
            clk.set_pacing_hz(hz);
            let mut pulses = 0;
            let mut fed = 0;
            while fed < hz as u32 {
                let chunk = 7.min(hz as u32 - fed);
                if clk.poll(chunk) != 0 {
                    pulses += 1;
                }
                fed += chunk;
            }
            assert_eq!(clk.din(FN_TOD_WORD2), 0x1000, "{hz} Hz");
            assert_eq!(pulses, 50, "{hz} Hz");
        }
    }

    #[test]
    fn the_day_wraps_to_midnight() {
        let mut clk = TodClock703::new(2, TOD_DAY - 1);
        clk.poll((CLOCK_HZ / 1000) as u32);
        assert_eq!(clk.din(FN_TOD_WORD1), 0);
        assert!(clk.count < 20, "a little past it");
    }
}
