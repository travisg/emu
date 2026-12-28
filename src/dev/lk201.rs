// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! DEC's LK201, the keyboard of the DECmate II (and of the VT220): keys
//! going up and down on one side, bytes over a serial line on the other.
//!
//! It sends a code for a key and leaves what the key means to the machine.
//! Its keys are in fourteen divisions, and a division is in one of three
//! modes: down only; auto-repeat, where a key held sends the metronome code
//! for as long as the last code sent was its own, and its own again when it
//! was not; and down/up, where letting a key go sends its code once more, or
//! `ALL_UPS` if it was the last such key.
//!
//! The source is chapter 7 of the *VT220 Technical Manual*, with NetBSD's
//! `lk201reg.h` and Linux's `lkkbd.c` for the codes, and for the main keys
//! the *DECmate II Specification*, appendix F. The manual's table of default
//! modes is not legible for the function keys: down/up here, and the DECmate
//! sets all but F1 to F5 itself.
//!
//! Not here: the key click, the test mode, the temporary inhibit of a
//! repeat, and what a key held through a change of its mode sends.
//!
//! Text can be typed on it too, as a script does: [`Typist`] turns each
//! character into the keys of the American keyboard.

use crate::console::Bell;
use crate::snapshot::{Reader, Writer};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

/// The keys that a character does not name.
pub mod key {
    /// F1 to F5, F6 to F10 and F11 to F14 are each consecutive.
    pub const F1: u8 = 0x56;
    pub const F6: u8 = 0x64;
    pub const F11: u8 = 0x71;
    pub const HELP: u8 = 0x7c;
    pub const DO: u8 = 0x7d;
    /// To F20.
    pub const F17: u8 = 0x80;
    pub const FIND: u8 = 0x8a;
    pub const INSERT_HERE: u8 = 0x8b;
    pub const REMOVE: u8 = 0x8c;
    pub const SELECT: u8 = 0x8d;
    pub const PREV_SCREEN: u8 = 0x8e;
    pub const NEXT_SCREEN: u8 = 0x8f;
    pub const KP_0: u8 = 0x92;
    pub const KP_PERIOD: u8 = 0x94;
    pub const KP_ENTER: u8 = 0x95;
    /// To the keypad's 6, and then its comma, 7, 8, 9 and minus.
    pub const KP_1: u8 = 0x96;
    pub const KP_COMMA: u8 = 0x9c;
    pub const KP_7: u8 = 0x9d;
    pub const KP_MINUS: u8 = 0xa0;
    /// To PF4.
    pub const PF1: u8 = 0xa1;
    pub const LEFT: u8 = 0xa7;
    pub const RIGHT: u8 = 0xa8;
    pub const DOWN: u8 = 0xa9;
    pub const UP: u8 = 0xaa;
    pub const SHIFT: u8 = 0xae;
    pub const CTRL: u8 = 0xaf;
    pub const LOCK: u8 = 0xb0;
    pub const COMPOSE: u8 = 0xb1;
    pub const DELETE: u8 = 0xbc;
    pub const RETURN: u8 = 0xbd;
    pub const TAB: u8 = 0xbe;
    pub const SPACE: u8 = 0xd4;
    /// `<`, and `>` with SHIFT, which on this keyboard the comma and the
    /// period are not.
    pub const ANGLES: u8 = 0xc9;
}

/// The lamps' bits, in the commands that light them and in [`Lamps::lit`].
pub mod lamp {
    pub const WAIT: u8 = 1;
    pub const COMPOSE: u8 = 2;
    pub const LOCK: u8 = 4;
    pub const HOLD: u8 = 8;
}

/// The four lamps, for whoever draws them.
#[derive(Clone, Default)]
pub struct Lamps(Arc<AtomicU8>);

impl Lamps {
    pub fn lit(&self) -> u8 {
        self.0.load(Ordering::Relaxed)
    }

    fn light(&self, lit: u8) {
        self.0.store(lit, Ordering::Relaxed);
    }
}

/// A finger on a key, or off it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Down(u8),
    Up(u8),
}

/// The special codes it sends.
const ALL_UPS: u8 = 0xb3;
const METRONOME: u8 = 0xb4;
const OUTPUT_ERROR: u8 = 0xb5;
const INPUT_ERROR: u8 = 0xb6;
const LOCKED: u8 = 0xb7;
const MODE_CHANGE: u8 = 0xba;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Down,
    /// And which of the four pairs of times.
    Repeat(u8),
    DownUp,
}

/// By division, of which there is no 0.
const MODES: [Mode; 15] = [
    Mode::DownUp,
    // the main keys, the keypad, and DELETE
    Mode::Repeat(0),
    Mode::Repeat(0),
    Mode::Repeat(1),
    // RETURN and TAB; LOCK and COMPOSE; SHIFT and CTRL
    Mode::Down,
    Mode::Down,
    Mode::DownUp,
    // the arrows
    Mode::Repeat(1),
    Mode::Repeat(1),
    // the six editing keys, and four rows of function keys
    Mode::DownUp,
    Mode::DownUp,
    Mode::DownUp,
    Mode::DownUp,
    Mode::DownUp,
    Mode::DownUp,
];
/// Five milliseconds to the unit before the first, and how many a second.
const TIMES: [(u8, u8); 4] = [(100, 30), (60, 30), (100, 40), (60, 40)];

fn division(key: u8) -> usize {
    match key {
        ..=0x63 => 10,
        0x64..=0x70 => 11,
        0x71..=0x7b => 12,
        0x7c..=0x7f => 13,
        0x80..=0x89 => 14,
        0x8a..=0x91 => 9,
        0x92..=0xa5 => 2,
        key::LEFT | key::RIGHT => 7,
        key::DOWN | key::UP => 8,
        0xa6..=0xaf => 6,
        0xb0..=0xbb => 5,
        key::DELETE => 3,
        key::RETURN | key::TAB => 4,
        _ => 1,
    }
}

pub struct Lk201 {
    /// Codes waiting for the line.
    codes: VecDeque<u8>,
    /// The last code sent that was not a metronome's.
    last: u8,
    modes: [Mode; 15],
    times: [(u8, u8); 4],
    /// The keys down, in the order they went.
    held: Vec<u8>,
    /// Cycles until the last of them that repeats does.
    repeat: u32,
    repeats: bool,
    /// A command still short of its parameters, and those it has.
    command: Option<(u8, Vec<u8>)>,
    /// Told to keep quiet, and whether codes have been lost by it.
    locked: bool,
    lost: bool,
    bell: Bell,
    lamps: Lamps,
    hz: u64,
}

impl Lk201 {
    pub fn new(hz: u64) -> Self {
        Lk201 {
            codes: VecDeque::new(),
            last: 0,
            modes: MODES,
            times: TIMES,
            held: Vec::new(),
            repeat: 0,
            repeats: true,
            command: None,
            locked: false,
            lost: false,
            bell: Bell::default(),
            lamps: Lamps::default(),
            hz,
        }
    }

    pub fn bell(&self) -> Bell {
        self.bell.clone()
    }

    pub fn lamps(&self) -> Lamps {
        self.lamps.clone()
    }

    pub fn set_pacing_hz(&mut self, hz: u64) {
        self.hz = hz;
    }

    fn send(&mut self, code: u8) {
        self.last = code;
        if self.locked && self.codes.len() == 4 {
            self.lost = true;
        } else {
            self.codes.push_back(code);
        }
    }

    fn mode(&self, key: u8) -> Mode {
        self.modes[division(key)]
    }

    /// The key that repeats, the last down of those that do, and its times.
    fn repeating(&self) -> Option<(u8, (u8, u8))> {
        self.held.iter().rev().find_map(|&k| match self.mode(k) {
            Mode::Repeat(n) => Some((k, self.times[n as usize])),
            _ => None,
        })
    }

    fn period(&self, rate: u8) -> u32 {
        (self.hz / rate.max(12) as u64) as u32
    }

    pub fn key(&mut self, key: Key) {
        match key {
            Key::Down(k) if !self.held.contains(&k) => {
                self.held.push(k);
                self.send(k);
                if let Some((repeating, (wait, _))) = self.repeating() {
                    if repeating == k {
                        self.repeat = (self.hz * 5 * wait as u64 / 1000) as u32;
                    }
                }
            }
            Key::Up(k) if self.held.contains(&k) => {
                let repeating = self.repeating().map(|(k, _)| k);
                self.held.retain(|h| *h != k);
                if self.mode(k) == Mode::DownUp {
                    let more = self.held.iter().any(|&h| self.mode(h) == Mode::DownUp);
                    self.send(if more { k } else { ALL_UPS });
                } else if repeating == Some(k) {
                    // one still held takes over
                    if let Some((_, (_, rate))) = self.repeating() {
                        self.repeat = self.period(rate);
                    }
                }
            }
            _ => {}
        }
    }

    /// Time passing, which is what a key held repeats by.
    pub fn poll(&mut self, cycles: u32) {
        if self.held.is_empty() {
            return;
        }
        let Some((key, (_, rate))) = self.repeating() else {
            return;
        };
        if self.repeat > cycles {
            self.repeat -= cycles;
            return;
        }
        self.repeat = self.period(rate);
        if self.repeats && !self.locked {
            if self.last == key {
                self.codes.push_back(METRONOME);
            } else {
                self.send(key);
            }
        }
    }

    /// Whether it has something for the line.
    pub fn is_sending(&self) -> bool {
        !self.codes.is_empty() && (!self.locked || self.codes[0] == LOCKED)
    }

    pub fn next_code(&mut self) -> Option<u8> {
        if self.is_sending() { self.codes.pop_front() } else { None }
    }

    /// A byte from the machine: a command, or one of its parameters. Bit 7
    /// is on in the last byte of each.
    pub fn receive(&mut self, byte: u8) {
        let (command, mut parameters) = match self.command.take() {
            Some((command, mut parameters)) => {
                parameters.push(byte & 0x7f);
                (command, parameters)
            }
            None => (byte, Vec::new()),
        };
        if byte & 0x80 == 0 {
            parameters.truncate(2);
            self.command = Some((command, parameters));
            return;
        }
        let first = parameters.first().copied();
        match command {
            // bit 0 off: a mode, or a pair of times
            _ if command & 1 == 0 => {
                let (at, kind) = ((command >> 3 & 0xf) as usize, command >> 1 & 3);
                match (at, kind, &parameters[..]) {
                    (15, n, &[wait, rate]) => self.times[n as usize] = (wait, rate),
                    (1..=14, 0b00, _) => self.set_mode(at, Mode::Down),
                    (1..=14, 0b11, _) => self.set_mode(at, Mode::DownUp),
                    (1..=14, 0b01, _) => {
                        let same = if let Mode::Repeat(n) = self.modes[at] { n } else { 0 };
                        self.set_mode(at, Mode::Repeat(first.map_or(same, |n| n & 3)));
                    }
                    _ => self.send(INPUT_ERROR),
                }
            }
            0xa7 => self.bell.ring(),
            0x11 => self.lamps.light(self.lamps.lit() & !first.unwrap_or(0)),
            0x13 => self.lamps.light(self.lamps.lit() | first.unwrap_or(0) & 0xf),
            0x89 => {
                self.codes.push_front(LOCKED);
                self.locked = true;
            }
            0x8b => {
                self.locked = false;
                if std::mem::take(&mut self.lost) {
                    self.send(OUTPUT_ERROR);
                }
            }
            0xe1 => self.repeats = false,
            0xe3 => self.repeats = true,
            0xd9 => {
                for m in self.modes.iter_mut().filter(|m| matches!(m, Mode::Repeat(_))) {
                    *m = Mode::Down;
                }
            }
            // what it is
            0xab => self.codes.extend([1, 0]),
            0xd3 => (self.modes, self.times) = (MODES, TIMES),
            // as at power on: what it is, no error, no key down
            0xfd => {
                *self = Lk201 { bell: self.bell.clone(), lamps: self.lamps.clone(), ..Lk201::new(self.hz) };
                self.lamps.light(0);
                self.codes.extend([1, 0, 0, 0]);
            }
            // the click and the loudness of the bell
            _ => {}
        }
    }

    fn set_mode(&mut self, division: usize, mode: Mode) {
        self.modes[division] = mode;
        self.send(MODE_CHANGE);
    }

    pub fn save(&self, w: &mut Writer) {
        let Lk201 {
            codes,
            last,
            modes,
            times,
            held,
            repeat: _with_the_held,
            repeats,
            command,
            locked,
            lost,
            bell: _rung,
            lamps,
            hz: _the_clocks,
        } = self;
        w.bytes(&codes.iter().copied().collect::<Vec<_>>());
        w.u8(*last);
        for mode in modes {
            w.u8(match mode {
                Mode::Down => 0,
                Mode::Repeat(n) => 1 + n,
                Mode::DownUp => 5,
            });
        }
        for (wait, rate) in times {
            w.u8(*wait);
            w.u8(*rate);
        }
        // the fingers are the host's: a restore finds none, and has to say so
        w.bool(held.iter().any(|&k| self.mode(k) == Mode::DownUp));
        w.bool(*repeats);
        w.opt(command, |w, (command, parameters)| {
            w.u8(*command);
            w.bytes(parameters);
        });
        w.bool(*locked);
        w.bool(*lost);
        w.u8(lamps.lit());
    }

    pub fn load(&mut self, r: &mut Reader) -> Result<(), String> {
        self.codes = r.bytes()?.iter().copied().collect();
        self.last = r.u8()?;
        for mode in &mut self.modes {
            *mode = match r.u8()? {
                0 => Mode::Down,
                n @ 1..=4 => Mode::Repeat(n - 1),
                5 => Mode::DownUp,
                n => return Err(format!("an LK201's keys in mode {n}")),
            };
        }
        for (wait, rate) in &mut self.times {
            (*wait, *rate) = (r.u8()?, r.u8()?);
        }
        let held = r.bool()?;
        self.held.clear();
        self.repeats = r.bool()?;
        self.command = r.opt(|r| Ok((r.u8()?, r.bytes()?.to_vec())))?;
        self.locked = r.bool()?;
        self.lost = r.bool()?;
        self.lamps.light(r.u8()? & 0xf);
        if held {
            self.send(ALL_UPS);
        }
        Ok(())
    }
}

/// The main keys from 0xbf on, each with its character and its shifted one:
/// the American keyboard, as DEC's diskettes have it. Spaces are no key.
const MAIN: &[u8] = b"`~1!qQaAzZ  2@wWsSxX<>  3#eEdDcC  4$rRfFvV    5%tTgGbB  6^yYhHnN  7&uUjJmM  8*iIkK,,  9(oOlL..  0)pP  ;:/?  =+]}\\|  -_[{'\"";
const MAIN_FIRST: u8 = 0xbf;

/// The character a key makes and the one it makes with SHIFT.
pub fn character(key: u8) -> Option<(char, char)> {
    let at = key.checked_sub(MAIN_FIRST)? as usize * 2;
    match MAIN.get(at..at + 2)? {
        b"  " if key != key::SPACE => None,
        pair => Some((pair[0] as char, pair[1] as char)),
    }
}

/// What the other keys are to a terminal that is not this one: the VT220's
/// sequences, which most send.
const SEQUENCES: &[(&[u8], u8)] = &[
    (b"\x1b[A", key::UP),
    (b"\x1b[B", key::DOWN),
    (b"\x1b[C", key::RIGHT),
    (b"\x1b[D", key::LEFT),
    (b"\x1bOP", key::PF1),
    (b"\x1bOQ", key::PF1 + 1),
    (b"\x1bOR", key::PF1 + 2),
    (b"\x1bOS", key::PF1 + 3),
    (b"\x1b[1~", key::FIND),
    (b"\x1b[2~", key::INSERT_HERE),
    (b"\x1b[3~", key::REMOVE),
    (b"\x1b[4~", key::SELECT),
    (b"\x1b[5~", key::PREV_SCREEN),
    (b"\x1b[6~", key::NEXT_SCREEN),
    (b"\x1b[11~", key::F1),
    (b"\x1b[12~", key::F1 + 1),
    (b"\x1b[13~", key::F1 + 2),
    (b"\x1b[14~", key::F1 + 3),
    (b"\x1b[15~", key::F1 + 4),
    (b"\x1b[17~", key::F6),
    (b"\x1b[18~", key::F6 + 1),
    (b"\x1b[19~", key::F6 + 2),
    (b"\x1b[20~", key::F6 + 3),
    (b"\x1b[21~", key::F6 + 4),
    (b"\x1b[23~", key::F11),
    (b"\x1b[24~", key::F11 + 1),
    (b"\x1b[25~", key::F11 + 2),
    (b"\x1b[26~", key::F11 + 3),
    (b"\x1b[28~", key::HELP),
    (b"\x1b[29~", key::DO),
    (b"\x1b[31~", key::F17),
    (b"\x1b[32~", key::F17 + 1),
    (b"\x1b[33~", key::F17 + 2),
    (b"\x1b[34~", key::F17 + 3),
];

/// The key for a character, and the one held with it.
fn key_for(c: u8) -> Option<(u8, Option<u8>)> {
    let main = |c: u8| MAIN.iter().position(|m| *m == c).map(|n| (MAIN_FIRST + n as u8 / 2, n % 2 == 1));
    match c {
        b'\r' => Some((key::RETURN, None)),
        b'\t' => Some((key::TAB, None)),
        0x7f => Some((key::DELETE, None)),
        b' ' => Some((key::SPACE, None)),
        0 => Some((key::SPACE, Some(key::CTRL))),
        // where DEC's table has the last two: on 6 and on /
        0x1e => Some((main(b'6')?.0, Some(key::CTRL))),
        0x1f => Some((main(b'/')?.0, Some(key::CTRL))),
        0x01..=0x1d => Some((main((c | 0x40).to_ascii_lowercase())?.0, Some(key::CTRL))),
        _ => main(c).map(|(k, shifted)| (k, shifted.then_some(key::SHIFT))),
    }
}

/// Text typed on the keyboard, a character at a time.
#[derive(Default)]
pub struct Typist {
    text: VecDeque<u8>,
    /// Cycles until the next.
    wait: u32,
    /// What is waiting could be the start of a sequence, and has been given
    /// time to be the rest of one.
    waited: bool,
}

/// Characters a second.
const TYPING: u64 = 30;

impl Typist {
    pub fn push(&mut self, c: u8) {
        self.text.push_back(c);
    }

    pub fn clear(&mut self) {
        self.text.clear();
    }

    pub fn poll(&mut self, cycles: u32, hz: u64, keyboard: &mut Lk201) {
        self.wait = self.wait.saturating_sub(cycles);
        if self.wait != 0 || self.text.is_empty() {
            return;
        }
        self.wait = (hz / TYPING) as u32;
        let text = self.text.make_contiguous();
        if !std::mem::take(&mut self.waited) && SEQUENCES.iter().any(|(s, _)| s.len() > text.len() && s.starts_with(text)) {
            self.waited = true;
            return;
        }
        let (length, key) = match SEQUENCES.iter().find(|(s, _)| text.starts_with(s)) {
            Some((s, key)) => (s.len(), Some((*key, None))),
            None => (1, key_for(text[0])),
        };
        self.text.drain(..length);
        if let Some((key, with)) = key {
            with.into_iter().for_each(|k| keyboard.key(Key::Down(k)));
            keyboard.key(Key::Down(key));
            keyboard.key(Key::Up(key));
            with.into_iter().for_each(|k| keyboard.key(Key::Up(k)));
        }
    }

    pub fn save(&self, w: &mut Writer) {
        let Typist { text, wait, waited } = self;
        w.bytes(&text.iter().copied().collect::<Vec<_>>());
        w.u32(*wait);
        w.bool(*waited);
    }

    pub fn load(&mut self, r: &mut Reader) -> Result<(), String> {
        self.text = r.bytes()?.iter().copied().collect();
        self.wait = r.u32()?;
        self.waited = r.bool()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A millisecond is a thousand cycles.
    const HZ: u64 = 1_000_000;
    const A: u8 = 0xc2;
    const B: u8 = 0xd9;

    fn sent(k: &mut Lk201) -> Vec<u8> {
        std::iter::from_fn(|| k.next_code()).collect()
    }

    fn told(k: &mut Lk201, bytes: &[u8]) -> Vec<u8> {
        bytes.iter().for_each(|b| k.receive(*b));
        sent(k)
    }

    /// What it sends in so many milliseconds.
    fn wait(k: &mut Lk201, ms: u32) -> Vec<u8> {
        (0..ms).for_each(|_| k.poll(1000));
        sent(k)
    }

    /// The manual's own examples: `a` held, then `b` as well, then not; and
    /// SHIFT down and up in the middle of `a`.
    #[test]
    fn a_key_held_is_the_metronomes() {
        let mut k = Lk201::new(HZ);
        k.key(Key::Down(A));
        assert_eq!(wait(&mut k, 499), [A]);
        assert_eq!(wait(&mut k, 1), [METRONOME], "after half a second");
        assert_eq!(wait(&mut k, 1000), [METRONOME; 29], "and 30 a second");
        k.key(Key::Down(A));
        assert!(sent(&mut k).is_empty(), "it is down already");
        k.key(Key::Down(B));
        assert_eq!(wait(&mut k, 550), [B, METRONOME, METRONOME]);
        k.key(Key::Up(B));
        assert_eq!(wait(&mut k, 33), [], "a thirtieth from there");
        assert_eq!(wait(&mut k, 37), [A, METRONOME]);
        k.key(Key::Down(key::SHIFT));
        assert_eq!(wait(&mut k, 70), [key::SHIFT, A, METRONOME]);
        k.key(Key::Up(key::SHIFT));
        assert_eq!(wait(&mut k, 70), [ALL_UPS, A, METRONOME]);
        k.key(Key::Up(A));
        assert!(wait(&mut k, 1000).is_empty());
        // the arrows and DELETE start sooner
        for key in [key::LEFT, key::DELETE] {
            k.key(Key::Down(key));
            assert_eq!(wait(&mut k, 300), [key, METRONOME]);
            k.key(Key::Up(key));
        }
    }

    #[test]
    fn a_shift_is_told_when_it_comes_up() {
        let mut k = Lk201::new(HZ);
        let mut keys = |events: &[Key]| {
            events.iter().for_each(|e| k.key(*e));
            sent(&mut k)
        };
        use Key::{Down, Up};
        let (shift, ctrl) = (key::SHIFT, key::CTRL);
        assert_eq!(keys(&[Down(shift), Down(ctrl), Up(shift), Up(ctrl)]), [shift, ctrl, shift, ALL_UPS]);
        assert_eq!(keys(&[Down(shift), Down(A), Up(shift), Up(A)]), [shift, A, ALL_UPS], "a repeating key is none of its");
        assert_eq!(keys(&[Down(key::LOCK), Up(key::LOCK), Down(key::RETURN), Up(key::RETURN)]), [key::LOCK, key::RETURN]);
        assert!(keys(&[Up(shift)]).is_empty());
    }

    /// The commands the DECmate's software sends it, and the others.
    #[test]
    fn it_does_as_it_is_told() {
        let mut k = Lk201::new(HZ);
        assert_eq!(told(&mut k, &[0xfd]), [1, 0, 0, 0]);
        assert_eq!(told(&mut k, &[0xab]), [1, 0]);
        // RETURN to repeat on the sooner times, with lamps put out
        k.key(Key::Down(key::RETURN));
        assert_eq!(wait(&mut k, 1000), [key::RETURN]);
        k.key(Key::Up(key::RETURN));
        assert_eq!(told(&mut k, &[0x22, 0x81, 0x11, 0x8f, 0x99, 0x1b, 0x82]), [MODE_CHANGE]);
        k.key(Key::Down(key::RETURN));
        assert_eq!(wait(&mut k, 300), [key::RETURN, METRONOME]);
        assert!(told(&mut k, &[0xe1]).is_empty() && wait(&mut k, 100).is_empty(), "no repeating");
        assert_eq!(told(&mut k, &[0xe3]), []);
        assert_eq!(wait(&mut k, 34), [METRONOME]);
        assert_eq!(k.bell().rings(), 0);
        let lamps = k.lamps();
        assert!(told(&mut k, &[0x13, 0x80 | lamp::LOCK | lamp::WAIT, 0x13, 0x80 | lamp::HOLD]).is_empty());
        assert_eq!(lamps.lit(), lamp::LOCK | lamp::WAIT | lamp::HOLD);
        told(&mut k, &[0x11, 0x80 | lamp::WAIT | lamp::COMPOSE]);
        assert_eq!(lamps.lit(), lamp::LOCK | lamp::HOLD);
        let mut other = Lk201::new(HZ);
        let mut w = Writer::new();
        k.save(&mut w);
        other.load(&mut Reader::new(&w.into_bytes())).unwrap();
        assert_eq!(other.lamps().lit(), lamps.lit());
        other.receive(0xfd);
        assert_eq!(other.lamps().lit(), 0, "a reset");
        assert!(told(&mut k, &[0xa7]).is_empty());
        assert_eq!(k.bell().rings(), 1);
        k.key(Key::Up(key::RETURN));

        // the second times made 50 ms and 20 a second, and used by F6 to F10
        assert_eq!(told(&mut k, &[0x7a, 10, 0x80 | 20, 0x5a, 0x81]), [MODE_CHANGE]);
        k.key(Key::Down(key::F6));
        assert_eq!(wait(&mut k, 100), [key::F6, METRONOME, METRONOME]);
        k.key(Key::Up(key::F6));
        k.key(Key::Down(key::F11));
        k.key(Key::Up(key::F11));
        assert_eq!(sent(&mut k), [key::F11, ALL_UPS], "the others are as they were");
        assert_eq!(told(&mut k, &[0x8e, 0xb0]), [MODE_CHANGE; 2], "the main keys down/up, and SHIFT down only");
        k.key(Key::Down(A));
        k.key(Key::Down(key::SHIFT));
        k.key(Key::Up(key::SHIFT));
        k.key(Key::Up(A));
        assert_eq!(sent(&mut k), [A, key::SHIFT, ALL_UPS]);
        assert!(told(&mut k, &[0xd3]).is_empty());
        assert!(k.modes == MODES && k.times == TIMES);
        assert!(told(&mut k, &[0xd9]).is_empty());
        assert_eq!((k.mode(A), k.mode(key::SHIFT)), (Mode::Down, Mode::DownUp));
        assert_eq!(told(&mut k, &[0x80]), [INPUT_ERROR], "there is no division 0");
    }

    #[test]
    fn a_locked_keyboard_keeps_four_codes() {
        let mut k = Lk201::new(HZ);
        k.key(Key::Down(A));
        assert_eq!(told(&mut k, &[0x89]), [LOCKED]);
        k.key(Key::Up(A));
        assert!(!k.is_sending());
        assert_eq!(told(&mut k, &[0x8b]), [A]);
        told(&mut k, &[0x89]);
        for key in 0xc0..0xc6 {
            k.key(Key::Down(key));
            k.key(Key::Up(key));
        }
        assert_eq!(told(&mut k, &[0x8b]), [0xc0, 0xc1, 0xc2, 0xc3, OUTPUT_ERROR]);
    }

    /// Each character comes of the key and the modifier the table on DEC's
    /// diskettes makes it of.
    #[test]
    fn text_is_keys() {
        let mut k = Lk201::new(HZ);
        let mut t = Typist::default();
        let mut typed = |text: &[u8]| {
            text.iter().for_each(|c| t.push(*c));
            (0..text.len() + 2).for_each(|_| t.poll(HZ as u32 / 30, HZ, &mut k));
            sent(&mut k)
        };
        let (shift, ctrl) = (key::SHIFT, key::CTRL);
        assert_eq!(typed(b"a\r\t\x7f <,.0'"), [A, 0xbd, 0xbe, 0xbc, 0xd4, 0xc9, 0xe8, 0xed, 0xef, 0xfb]);
        assert_eq!(typed(b"A>*"), [shift, A, ALL_UPS, shift, 0xc9, ALL_UPS, shift, 0xe5, ALL_UPS]);
        assert_eq!(typed(b"\x03\x00"), [ctrl, 0xce, ALL_UPS, ctrl, 0xd4, ALL_UPS]);
        assert_eq!(typed(b"\x1b"), [ctrl, 0xfa, ALL_UPS], "an escape, once it is clear it is only that");
        assert_eq!(typed(b"\x1c\x1d\x1e\x1f"), [ctrl, 0xf7, 179, ctrl, 0xf6, 179, ctrl, 0xdb, 179, ctrl, 0xf3, 179]);
        assert_eq!(typed(b"\x80\xff"), [], "no such character");
        assert_eq!(typed(b"\x1b[A\x1bOS"), [key::UP, 0xa4, ALL_UPS][..2]);
        let f = |k| [k, ALL_UPS];
        assert_eq!(typed(b"\x1b[13~\x1b[28~\x1b[29~\x1b[34~"), [f(0x58), f(0x7c), f(0x7d), f(0x83)].concat());
        for c in 0..0x80 {
            assert!(key_for(c).is_some(), "{c:o}");
        }
    }

    #[test]
    fn a_sequence_may_come_in_pieces() {
        let (mut k, mut t) = (Lk201::new(HZ), Typist::default());
        t.push(0x1b);
        t.poll(1, HZ, &mut k);
        t.push(b'[');
        t.push(b'B');
        t.poll(HZ as u32 / 30 - 1, HZ, &mut k);
        assert!(sent(&mut k).is_empty(), "in its own time");
        t.poll(1, HZ, &mut k);
        assert_eq!(sent(&mut k), [key::DOWN]);
    }

    #[test]
    fn the_state_is_saved() {
        let mut k = Lk201::new(HZ);
        told(&mut k, &[0x22, 0x81, 0x7c, 9, 0x8f, 0xe1]);
        k.key(Key::Down(key::SHIFT));
        [0x89, 0x7e, 3].iter().for_each(|b| k.receive(*b));
        (0..5).for_each(|_| k.key(Key::Down(key::F1)));
        k.lost = true;
        let save = |k: &Lk201| {
            let mut w = Writer::new();
            k.save(&mut w);
            w.into_bytes()
        };
        let mut other = Lk201::new(HZ);
        other.load(&mut Reader::new(&save(&k))).unwrap();
        assert_eq!((other.modes, other.times, other.repeats), (k.modes, k.times, false));
        assert_eq!((&other.command, other.locked, other.lost), (&Some((0x7e, vec![3])), true, true));
        k.codes.push_back(ALL_UPS);
        assert_eq!(other.codes, k.codes, "with no finger on it");
        assert_eq!((other.last, other.held.len()), (ALL_UPS, 0));
        k.held.clear();
        assert_eq!(save(&other)[9..], save(&k)[9..]);

        k.last = A;
        other.load(&mut Reader::new(&save(&k))).unwrap();
        assert_eq!(other.last, A, "and none was, to send a word of");

        let mut t = Typist::default();
        t.push(0x1b);
        t.poll(1, HZ, &mut k);
        t.push(b'O');
        let mut w = Writer::new();
        t.save(&mut w);
        let mut again = Typist::default();
        again.load(&mut Reader::new(&w.into_bytes())).unwrap();
        assert_eq!((again.text, again.wait, again.waited), (t.text, t.wait, true));
    }
}
