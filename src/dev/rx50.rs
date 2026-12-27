// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The DECmate II's RX50 controller, device 75, with no drive answering it.
//!
//! What is here is the controller itself: its command protocol, the flags,
//! and the 512-byte silo, which the boot rom's self test fills and empties.
//! A command that wants a disk ends in an error, and the drive status says
//! no drive is ready, which is a machine waiting for its diskette.
//!
//! The specification (4.4) gives the IOTs. That a command in 8-bit mode is
//! two transfers, the second an `XDR` after the first transfer request, and
//! that a 12-bit word is two bytes of the silo, low byte first, are from
//! the boot rom and DEC's diskettes. The times are invented.

use crate::snapshot::{Reader, Writer};

const SILO: usize = 512;

/// The command register.
const EIGHT_BIT: u16 = 0o100;
const FUNCTION: u16 = 0o16;
const FILL: u16 = 0o0;
const EMPTY: u16 = 0o2;
const NOTHING: u16 = 0o10;
const STATUS: u16 = 0o12;
const ERROR_CODE: u16 = 0o16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Done, waiting for a command.
    Idle,
    /// Initializing, or carrying a command out, for so many cycles more.
    Busy { cycles: u32, error: bool },
    /// An 8-bit command's second transfer is wanted.
    Command,
    /// The silo is going out or in, and this is the next byte.
    Fill(u16),
    Empty(u16),
}

pub struct Rx50 {
    state: State,
    command: u16,
    silo: [u8; SILO],
    /// The transition detectors, which their skips clear.
    done: bool,
    transfer: bool,
    error: bool,
    enabled: bool,
    hz: u64,
}

impl Rx50 {
    pub fn new(hz: u64) -> Self {
        let mut rx = Rx50 {
            state: State::Idle,
            command: 0,
            silo: [0; SILO],
            done: false,
            transfer: false,
            error: false,
            enabled: false,
            hz,
        };
        rx.initialize();
        rx
    }

    pub fn set_pacing_hz(&mut self, hz: u64) {
        self.hz = hz;
    }

    /// `RXINIT` and `CAF`: the drives go home, and done says they have.
    pub fn initialize(&mut self) {
        (self.done, self.transfer, self.error, self.enabled) = (false, false, false, false);
        self.command = 0;
        self.busy(10_000, false);
    }

    fn busy(&mut self, microseconds: u64, error: bool) {
        self.state = State::Busy { cycles: (self.hz * microseconds / 1_000_000) as u32, error };
    }

    /// `cycles` have passed. Whether it wants an interrupt.
    pub fn poll(&mut self, cycles: u32) -> bool {
        if let State::Busy { cycles: left, error } = &mut self.state {
            if *left > cycles {
                *left -= cycles;
            } else {
                self.error |= *error;
                self.finish();
            }
        }
        self.done && self.enabled
    }

    fn finish(&mut self) {
        self.state = State::Idle;
        self.done = true;
    }

    /// An IOT by its low digit: the accumulator after, and whether to skip.
    pub fn iot(&mut self, function: u16, ac: u16) -> (u16, bool) {
        match function {
            1 => {
                self.load(ac);
                (0, false)
            }
            2 => (self.transfer(ac), false),
            3 => (ac, std::mem::take(&mut self.transfer)),
            4 => (ac, std::mem::take(&mut self.error)),
            5 => (ac, std::mem::take(&mut self.done)),
            6 => {
                self.enabled = ac & 1 != 0;
                (ac, false)
            }
            7 => {
                self.initialize();
                (ac, false)
            }
            // SEL: neither pair of drives is there
            _ => (ac, false),
        }
    }

    /// `LCD`, which is only for a controller that is done.
    fn load(&mut self, command: u16) {
        if self.state != State::Idle {
            return;
        }
        self.command = command;
        self.done = false;
        if command & EIGHT_BIT != 0 {
            self.state = State::Command;
            self.transfer = true;
        } else {
            self.start();
        }
    }

    fn start(&mut self) {
        match self.command & FUNCTION {
            FILL => {
                self.state = State::Fill(0);
                self.transfer = true;
            }
            EMPTY => {
                self.state = State::Empty(0);
                self.transfer = true;
            }
            NOTHING | STATUS | ERROR_CODE => self.busy(100, false),
            // the reads and writes
            _ => self.busy(1000, true),
        }
    }

    /// `XDR`.
    fn transfer(&mut self, ac: u16) -> u16 {
        let bytes = self.command & EIGHT_BIT != 0;
        let (at, filling) = match self.state {
            State::Command => {
                self.start();
                return ac;
            }
            State::Fill(at) => (at as usize, true),
            State::Empty(at) => (at as usize, false),
            // the status, of which no drive ready is all zeros
            State::Idle => return if bytes { ac } else { 0 },
            State::Busy { .. } => return ac,
        };
        let size = if bytes { 1 } else { 2 };
        let cells = &mut self.silo[at..at + size];
        let after = if filling {
            cells[0] = ac as u8;
            if let [_, high] = cells {
                *high = (ac >> 8) as u8;
            }
            ac
        } else if let [low, high] = cells {
            (*low as u16 | (*high as u16) << 8) & 0o7777
        } else {
            ac | cells[0] as u16
        };
        let next = (at + size) as u16;
        if next as usize == SILO {
            self.finish();
        } else {
            self.state = if filling { State::Fill(next) } else { State::Empty(next) };
            self.transfer = true;
        }
        after
    }

    pub fn save(&self, w: &mut Writer) {
        let Rx50 { state, command, silo, done, transfer, error, enabled, hz: _the_clocks } = self;
        let (kind, value, failed) = match *state {
            State::Idle => (0, 0, false),
            State::Busy { cycles, error } => (1, cycles, error),
            State::Command => (2, 0, false),
            State::Fill(at) => (3, at as u32, false),
            State::Empty(at) => (4, at as u32, false),
        };
        w.u8(kind);
        w.u32(value);
        w.bool(failed);
        w.u16(*command);
        w.bytes(silo);
        for flag in [done, transfer, error, enabled] {
            w.bool(*flag);
        }
    }

    pub fn load_state(&mut self, r: &mut Reader) -> Result<(), String> {
        let (kind, value, error) = (r.u8()?, r.u32()?, r.bool()?);
        self.state = match kind {
            0 => State::Idle,
            1 => State::Busy { cycles: value, error },
            2 => State::Command,
            3 | 4 if value as usize >= SILO => return Err(format!("the RX50's silo has no byte {value}")),
            3 => State::Fill(value as u16),
            4 => State::Empty(value as u16),
            k => return Err(format!("an RX50 controller in state {k}")),
        };
        self.command = r.u16()?;
        r.bytes_into(&mut self.silo)?;
        for flag in [&mut self.done, &mut self.transfer, &mut self.error, &mut self.enabled] {
            *flag = r.bool()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LCD: u16 = 1;
    const XDR: u16 = 2;
    const STR: u16 = 3;
    const SER: u16 = 4;
    const SDN: u16 = 5;

    fn skips(rx: &mut Rx50, function: u16) -> bool {
        rx.iot(function, 0).1
    }

    fn ready() -> Rx50 {
        let mut rx = Rx50::new(1_000_000);
        assert!(!rx.poll(9_999) && !skips(&mut rx, SDN), "still initializing");
        rx.poll(1);
        assert!(skips(&mut rx, SDN));
        assert!(!skips(&mut rx, SDN), "the skip clears it");
        rx
    }

    /// Fill and then empty the silo as the self test does, a byte at a time,
    /// and then empty it by the word.
    #[test]
    fn the_silo_comes_back_as_it_went() {
        let mut rx = ready();
        for (command, filling) in [(0o100, true), (0o102, false)] {
            assert_eq!(rx.iot(LCD, command), (0, false));
            assert!(skips(&mut rx, STR), "the rest of the command");
            rx.iot(XDR, 0);
            for n in 0..512u16 {
                assert!(skips(&mut rx, STR) && !skips(&mut rx, SDN), "byte {n}");
                let (ac, _) = rx.iot(XDR, if filling { 0o7400 | n & 0o377 } else { 0o3000 });
                assert!(filling || ac == 0o3000 | n & 0o377, "byte {n} is {ac:o}: ORed into the accumulator");
            }
            assert!(!skips(&mut rx, STR) && skips(&mut rx, SDN) && !skips(&mut rx, SER));
        }
        rx.iot(LCD, 0o2);
        for n in 0..256u16 {
            assert!(skips(&mut rx, STR));
            let (low, high) = ((2 * n) & 0o377, (2 * n + 1) & 0o17);
            assert_eq!(rx.iot(XDR, 0o7777).0, high << 8 | low, "word {n}");
        }
        assert!(skips(&mut rx, SDN));
    }

    #[test]
    fn no_drive_is_ready_and_a_read_is_an_error() {
        let mut rx = ready();
        rx.iot(LCD, STATUS);
        assert!(!skips(&mut rx, STR));
        rx.poll(100);
        assert!(skips(&mut rx, SDN) && !skips(&mut rx, SER));
        assert_eq!(rx.iot(XDR, 0o7777).0, 0);
        rx.iot(LCD, 0o6);
        rx.poll(1000);
        assert!(skips(&mut rx, SDN) && skips(&mut rx, SER));
    }

    #[test]
    fn done_interrupts_when_it_is_let() {
        let mut rx = ready();
        rx.iot(6, 1);
        rx.iot(LCD, NOTHING);
        assert!(!rx.poll(99));
        assert!(rx.poll(1) && rx.poll(1));
        rx.iot(SDN, 0);
        assert!(!rx.poll(1));
        rx.iot(LCD, NOTHING);
        rx.initialize();
        assert!(!rx.poll(10_000), "CAF takes the enable away");
        assert!(skips(&mut rx, SDN));
    }
}
