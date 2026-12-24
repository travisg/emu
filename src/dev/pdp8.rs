// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The PDP-8's Omnibus devices, and the paper tape formats its loaders read.
//!
//! A device is a [`Device8`]: it says which device codes it answers to,
//! takes the IOTs addressed to them, is told how much time has passed and
//! says whether it wants an interrupt. The machine (`system::pdp8`) keeps
//! the ones it was built with in a table by device code and knows nothing
//! else about them, which is what lets a PDP-8 be put together from a list.
//!
//! The devices here are DEC's, by their IOTs as the *Small Computer
//! Handbook* gives them:
//!
//! - [`Kl8e`], the console terminal control with a teletype on it: the
//!   keyboard at device 03 and the teleprinter at 04.
//! - [`Pc8e`], the high-speed paper tape reader and punch, devices 01 and
//!   02.
//! - the RK8-E disk control and its RK05 drives, device 74, in
//!   `dev::rk8e`.
//!
//! Time is the machine's cycles, tenths of a microsecond: a teletype's
//! tenth of a second is a million of them at the machine's own rate, and
//! `set_pacing_hz` says what a second is worth when the cpu is paced
//! otherwise.

use crate::console::ConsoleEndpoint;
use crate::snapshot::{Reader, Writer};

/// One device on the Omnibus.
pub trait Device8: Send {
    /// What it is, for a clash over a device code to name.
    fn name(&self) -> &'static str;

    /// Its snapshot section.
    fn tag(&self) -> [u8; 4];

    /// The device codes it answers to, bits 3-8 of an IOT.
    fn codes(&self) -> Vec<u8>;

    /// An IOT addressed to one of its codes, the accumulator on the data
    /// lines: the accumulator as it leaves it, and whether to skip. `core`
    /// is the machine's memory, for a device that breaks in for data.
    fn iot(&mut self, instruction: u16, ac: u16, core: &mut [u16]) -> (u16, bool);

    /// `cycles` have passed. Whether it is requesting an interrupt.
    fn poll(&mut self, cycles: u32) -> bool;

    /// The bus's INITIALIZE: `CAF`, or the operator's START.
    fn initialize(&mut self);

    /// What a second is worth in cycles.
    fn set_pacing_hz(&mut self, _hz: u64) {}

    /// `--fast-io`: finish at once what would take the device time.
    fn set_fast_io(&mut self) {}

    /// Thread a paper tape through its reader; false if it has none.
    fn load_tape(&mut self, _frames: Vec<u8>) -> bool {
        false
    }

    /// What its punch has punched, if it has one.
    fn punched(&self) -> Option<&[u8]> {
        None
    }

    /// Tear the punched tape off.
    fn tear_off(&mut self) {}

    /// Put a disk in one of its drives, or take it out; `None` if it has
    /// no drives.
    fn change_disk(&mut self, _drive: usize, _image: Option<crate::console::DiskImage>) -> Option<Result<(), String>> {
        None
    }

    /// Write the disk in one of its drives out to a new file; `None` if it
    /// has no drives.
    fn save_disk(&self, _drive: usize, _path: &std::path::Path) -> Option<Result<(), String>> {
        None
    }

    /// Put in the drives the disks the last `load` read: the snapshot they
    /// came in has been read to its end.
    fn commit_loaded(&mut self) {}

    fn save(&self, w: &mut Writer);
    fn load(&mut self, r: &mut Reader) -> Result<(), String>;
}

/// A teletype's line rate: eleven bits to a character, ten a second.
const TTY_BAUD: u32 = 110;
/// The line rate under `--fast-io` when none was named, the fastest a KL8
/// was strapped for. Not no time at all: software that prints by interrupt
/// was written for a flag that rises some while after the character, and
/// FORTRAN IV's run-time system loses its keyboard to one that rises on
/// the next instruction.
const FAST_BAUD: u32 = 9600;
/// The most keys a second on a faster line: about what a fast typist's
/// fingers do.
const KEYS_PER_SEC: u64 = 30;
/// The reader's 300 frames a second and the punch's 50.
const READER_FRAMES_PER_SEC: u64 = 300;
const PUNCH_FRAMES_PER_SEC: u64 = 50;

/// The KL8-E with a teletype on it. Its IOTs, the keyboard's at `code` and
/// the teleprinter's at `code + 1`:
///
/// | | | |
/// |---|---|---|
/// | 6030 | KCF | clear the keyboard flag |
/// | 6031 | KSF | skip if the keyboard flag is set |
/// | 6032 | KCC | clear the flag and the accumulator |
/// | 6034 | KRS | OR the keyboard buffer into the accumulator |
/// | 6035 | KIE | interrupt enable from accumulator bit 11 |
/// | 6036 | KRB | clear the flag, read the buffer |
/// | 6040 | TFL | set the teleprinter flag |
/// | 6041 | TSF | skip if the teleprinter flag is set |
/// | 6042 | TCF | clear the flag |
/// | 6044 | TPC | print the accumulator's character |
/// | 6045 | TSK | skip if either flag is requesting an interrupt |
/// | 6046 | TLS | clear the flag and print |
///
/// The keyboard sends as a Model 33 does, capitals only, with the eighth
/// bit set, which is what DEC's software looks for; a terminal with lower
/// case (`with_lower_case`) sends what it is given, the eighth bit still
/// set. The line runs at a teletype's 110 baud unless told otherwise
/// (`set_baud`). A key waits in the host's queue while the last one has not
/// been read, so a paste is not lost, and comes at the line's rate but no
/// faster than thirty a second, under `--fast-io` too: software that takes
/// its keys by interrupt into a buffer of one, as FORTRAN IV's run-time
/// system does, loses all but the last of a line that arrives faster than
/// it reads, and nothing ever typed faster. The printer has the character
/// at once and raises its flag a character time later; a null or a rubout,
/// which software sends as fill, prints nothing.
pub struct Kl8e {
    console: ConsoleEndpoint,
    code: u8,
    keyboard: u8,
    keyboard_flag: bool,
    printer_flag: bool,
    interrupt_enable: bool,
    /// Cycles until the character being printed is done; 0 with none.
    printing: u32,
    /// Cycles until the keyboard may hand over another character.
    keyboard_wait: u32,
    /// A character time at the keyboard, and at the printer.
    key_cycles: u32,
    print_cycles: u32,
    hz: u64,
    /// The line's rate, if one was named.
    baud: Option<u32>,
    lower_case: bool,
    fast_io: bool,
}

impl Kl8e {
    /// A console at the standard device codes, 03 and 04.
    pub fn new(console: ConsoleEndpoint) -> Self {
        Kl8e::at(console, 0o03)
    }

    /// One whose keyboard answers to `code` and teleprinter to `code + 1`.
    pub fn at(console: ConsoleEndpoint, code: u8) -> Self {
        let mut kl8e = Kl8e {
            console,
            code,
            keyboard: 0,
            keyboard_flag: false,
            printer_flag: false,
            interrupt_enable: true,
            printing: 0,
            keyboard_wait: 0,
            key_cycles: 0,
            print_cycles: 0,
            hz: 0,
            baud: None,
            lower_case: false,
            fast_io: false,
        };
        kl8e.set_pacing_hz(crate::cpu::pdp8::CLOCK_HZ);
        kl8e
    }

    /// Strap the line for a rate, which `--fast-io` then leaves alone.
    pub fn set_baud(&mut self, baud: u32) {
        self.baud = Some(baud);
        self.set_pacing_hz(self.hz);
    }

    /// The terminal has lower case, so what it sends is not folded.
    pub fn with_lower_case(mut self) -> Self {
        self.lower_case = true;
        self
    }

    fn print(&mut self, ac: u16) {
        let c = (ac & 0o177) as u8;
        if c != 0 && c != 0o177 {
            self.console.put_char(c);
        }
        // at least a cycle, so the flag is seen to rise after the print
        self.printing = self.print_cycles.max(1);
    }
}

impl Device8 for Kl8e {
    fn name(&self) -> &'static str {
        "the console teletype (KL8-E)"
    }

    fn tag(&self) -> [u8; 4] {
        *b"KL8E"
    }

    fn codes(&self) -> Vec<u8> {
        vec![self.code, self.code + 1]
    }

    fn iot(&mut self, instruction: u16, mut ac: u16, _core: &mut [u16]) -> (u16, bool) {
        let keyboard = ((instruction >> 3) & 0o77) as u8 == self.code;
        let mut skip = false;
        match (keyboard, instruction & 7) {
            (true, 0) => self.keyboard_flag = false,
            (true, 1) => skip = self.keyboard_flag,
            (true, 2) => {
                self.keyboard_flag = false;
                ac = 0;
            }
            (true, 4) => ac |= self.keyboard as u16,
            (true, 5) => self.interrupt_enable = ac & 1 != 0,
            (true, 6) => {
                self.keyboard_flag = false;
                ac = self.keyboard as u16;
            }
            (false, 0) => self.printer_flag = true,
            (false, 1) => skip = self.printer_flag,
            (false, 2) => self.printer_flag = false,
            (false, 4) => self.print(ac),
            (false, 5) => skip = self.interrupt_enable && (self.keyboard_flag || self.printer_flag),
            (false, 6) => {
                self.printer_flag = false;
                self.print(ac);
            }
            _ => {}
        }
        (ac, skip)
    }

    fn poll(&mut self, cycles: u32) -> bool {
        if self.printing > 0 {
            self.printing = self.printing.saturating_sub(cycles.max(1));
            if self.printing == 0 {
                self.printer_flag = true;
            }
        }
        self.keyboard_wait = self.keyboard_wait.saturating_sub(cycles);
        if !self.keyboard_flag && self.keyboard_wait == 0 {
            if let Some(key) = self.console.try_next_char() {
                let key = if self.lower_case { key } else { key.to_ascii_uppercase() };
                self.keyboard = key | 0o200;
                self.keyboard_flag = true;
                self.keyboard_wait = self.key_cycles;
            }
        }
        self.interrupt_enable && (self.keyboard_flag || self.printer_flag)
    }

    fn initialize(&mut self) {
        self.keyboard_flag = false;
        self.printer_flag = false;
        self.interrupt_enable = true;
        self.printing = 0;
    }

    fn set_pacing_hz(&mut self, hz: u64) {
        self.hz = hz;
        let baud = self.baud.unwrap_or(if self.fast_io { FAST_BAUD } else { TTY_BAUD });
        // a teletype's character has a second stop bit
        let chars = (baud / if baud <= TTY_BAUD { 11 } else { 10 }) as u64;
        self.print_cycles = (hz / chars) as u32;
        self.key_cycles = (hz / chars.min(KEYS_PER_SEC)) as u32;
    }

    fn set_fast_io(&mut self) {
        self.fast_io = true;
        self.set_pacing_hz(self.hz);
    }

    fn save(&self, w: &mut Writer) {
        let Kl8e {
            console: _session,
            code: _wiring,
            keyboard,
            keyboard_flag,
            printer_flag,
            interrupt_enable,
            printing,
            keyboard_wait,
            key_cycles: _session_pacing,
            print_cycles: _session_print_pacing,
            hz: _session_rate,
            baud: _strapping,
            lower_case: _terminal,
            fast_io: _session_flag,
        } = self;
        w.u8(*keyboard);
        for v in [keyboard_flag, printer_flag, interrupt_enable] {
            w.bool(*v);
        }
        w.u32(*printing);
        w.u32(*keyboard_wait);
    }

    fn load(&mut self, r: &mut Reader) -> Result<(), String> {
        self.keyboard = r.u8()?;
        for v in [&mut self.keyboard_flag, &mut self.printer_flag, &mut self.interrupt_enable] {
            *v = r.bool()?;
        }
        self.printing = r.u32()?;
        self.keyboard_wait = r.u32()?;
        Ok(())
    }
}

/// The PC8-E: the high-speed reader at device 01 and the punch at 02.
///
/// | | | |
/// |---|---|---|
/// | 6010 | RPE | enable the reader's and punch's interrupts |
/// | 6011 | RSF | skip if the reader flag is set |
/// | 6012 | RRB | OR the reader buffer into the accumulator, clear the flag |
/// | 6014 | RFC | clear the flag and fetch the next frame |
/// | 6016 | RRB RFC | read the buffer and fetch the next |
/// | 6020 | PCE | disable the reader's and punch's interrupts |
/// | 6021 | PSF | skip if the punch flag is set |
/// | 6022 | PCF | clear the punch flag |
/// | 6024 | PPC | punch the accumulator's frame |
/// | 6026 | PLS | clear the flag and punch |
///
/// A frame comes a three-hundredth of a second after it is asked for, and
/// a tape that has run out raises no flag, so a loader waits at its end as
/// it did. The punch takes a fiftieth of a second a frame.
#[derive(Default)]
pub struct Pc8e {
    tape: Vec<u8>,
    pos: usize,
    reader: u8,
    reader_flag: bool,
    /// Cycles until the frame being fetched is in the buffer; 0 with none
    /// on its way.
    fetching: u32,
    punched: Vec<u8>,
    punch_flag: bool,
    punching: u32,
    interrupt_enable: bool,
    reader_cycles: u32,
    punch_cycles: u32,
    fast_io: bool,
}

impl Pc8e {
    pub fn new() -> Self {
        let mut pc8e = Pc8e { interrupt_enable: true, ..Default::default() };
        pc8e.set_pacing_hz(crate::cpu::pdp8::CLOCK_HZ);
        pc8e
    }

    /// How much of the tape in the reader has been read.
    pub fn position(&self) -> usize {
        self.pos
    }
}

impl Device8 for Pc8e {
    fn name(&self) -> &'static str {
        "the paper tape reader and punch (PC8-E)"
    }

    fn tag(&self) -> [u8; 4] {
        *b"PC8E"
    }

    fn codes(&self) -> Vec<u8> {
        vec![0o01, 0o02]
    }

    fn iot(&mut self, instruction: u16, mut ac: u16, _core: &mut [u16]) -> (u16, bool) {
        let reader = (instruction >> 3) & 0o77 == 0o01;
        let pulses = instruction & 7;
        let mut skip = false;
        if reader {
            match pulses {
                0 => self.interrupt_enable = true,
                1 => skip = self.reader_flag,
                _ => {
                    if pulses & 2 != 0 {
                        ac |= self.reader as u16;
                        self.reader_flag = false;
                    }
                    if pulses & 4 != 0 {
                        self.reader_flag = false;
                        if self.pos < self.tape.len() {
                            self.fetching = self.reader_cycles.max(1);
                        }
                    }
                }
            }
        } else {
            match pulses {
                0 => self.interrupt_enable = false,
                1 => skip = self.punch_flag,
                _ => {
                    if pulses & 2 != 0 {
                        self.punch_flag = false;
                    }
                    if pulses & 4 != 0 {
                        self.punched.push(ac as u8);
                        self.punching = self.punch_cycles.max(1);
                    }
                }
            }
        }
        (ac, skip)
    }

    fn poll(&mut self, cycles: u32) -> bool {
        let cycles = cycles.max(1);
        if self.fetching > 0 {
            self.fetching = self.fetching.saturating_sub(cycles);
            if self.fetching == 0 {
                self.reader = self.tape[self.pos];
                self.pos += 1;
                self.reader_flag = true;
            }
        }
        if self.punching > 0 {
            self.punching = self.punching.saturating_sub(cycles);
            if self.punching == 0 {
                self.punch_flag = true;
            }
        }
        self.interrupt_enable && (self.reader_flag || self.punch_flag)
    }

    fn initialize(&mut self) {
        self.reader_flag = false;
        self.punch_flag = false;
        self.fetching = 0;
        self.punching = 0;
        self.interrupt_enable = true;
    }

    fn set_pacing_hz(&mut self, hz: u64) {
        if !self.fast_io {
            self.reader_cycles = (hz / READER_FRAMES_PER_SEC) as u32;
            self.punch_cycles = (hz / PUNCH_FRAMES_PER_SEC) as u32;
        }
    }

    fn set_fast_io(&mut self) {
        self.fast_io = true;
        self.reader_cycles = 0;
        self.punch_cycles = 0;
    }

    fn load_tape(&mut self, frames: Vec<u8>) -> bool {
        self.tape = frames;
        self.pos = 0;
        self.fetching = 0;
        true
    }

    fn punched(&self) -> Option<&[u8]> {
        Some(&self.punched)
    }

    fn tear_off(&mut self) {
        self.punched.clear();
    }

    fn save(&self, w: &mut Writer) {
        let Pc8e {
            tape,
            pos,
            reader,
            reader_flag,
            fetching,
            punched,
            punch_flag,
            punching,
            interrupt_enable,
            reader_cycles: _session_pacing,
            punch_cycles: _session_punch_pacing,
            fast_io: _session_flag,
        } = self;
        w.bytes(tape);
        w.u32(*pos as u32);
        w.u8(*reader);
        w.u32(*fetching);
        w.bytes(punched);
        w.u32(*punching);
        for v in [reader_flag, punch_flag, interrupt_enable] {
            w.bool(*v);
        }
    }

    fn load(&mut self, r: &mut Reader) -> Result<(), String> {
        self.tape = r.bytes()?.to_vec();
        self.pos = r.u32()? as usize;
        self.reader = r.u8()?;
        self.fetching = r.u32()?;
        self.punched = r.bytes()?.to_vec();
        self.punching = r.u32()?;
        for v in [&mut self.reader_flag, &mut self.punch_flag, &mut self.interrupt_enable] {
            *v = r.bool()?;
        }
        if self.pos > self.tape.len() {
            return Err("the reader is past the end of its tape".into());
        }
        Ok(())
    }
}

/// A tape in DEC's BIN format, as the binary loader reads it: the words it
/// holds, each with the fifteen-bit address it loads at.
///
/// Leader and trailer are frames with only channel 8 punched. Between them
/// every word is two frames of six bits, high half first; channel 7 on the
/// first frame makes the word an origin, the address what follows loads
/// from. Any other frame with channel 8 punched sets the field for the
/// words after the one being read. Frames between two rubouts are a comment
/// and are skipped. The last word before the trailer is the checksum, the
/// twelve-bit sum of every origin and data frame before it, and is not
/// loaded.
///
/// What follows the trailer is loaded too if it is another whole tape, and
/// ignored if it is not: a tape as it was punched often ends in a label
/// spelled out in holes for a person to read, which a tape image has on its
/// end.
pub fn load_bin(tape: &[u8]) -> Result<Vec<(u32, u16)>, String> {
    let mut loaded = Vec::new();
    let mut frames = Frames { tape, pos: 0, field: 0 };
    loop {
        match load_bin_section(&mut frames) {
            Ok(Some(words)) => loaded.extend(words),
            Ok(None) if loaded.is_empty() => return Err("no BIN tape: nothing but leader".into()),
            // the end, or after one good tape something that is not another
            Ok(None) => return Ok(loaded),
            Err(_) if !loaded.is_empty() => return Ok(loaded),
            Err(e) => return Err(e),
        }
    }
}

/// A tape's frames as the loader takes them: a comment between rubouts
/// skipped, and a field setting noted and passed over.
struct Frames<'a> {
    tape: &'a [u8],
    pos: usize,
    /// The field the last field setting named.
    field: u32,
}

impl Frames<'_> {
    fn next(&mut self) -> Option<u8> {
        let mut comment = false;
        while let Some(&b) = self.tape.get(self.pos) {
            self.pos += 1;
            if b == 0o377 {
                comment = !comment;
            } else if comment {
            } else if b > 0o200 {
                self.field = ((b >> 3) & 7) as u32;
            } else {
                return Some(b);
            }
        }
        None
    }
}

/// One tape off the frames: its words, or `None` at the end of them.
fn load_bin_section(frames: &mut Frames) -> Result<Option<Vec<(u32, u16)>>, String> {
    let mut words = Vec::new();
    // each tape begins in field 0
    frames.field = 0;
    // the leader, and any blank tape with it
    let mut high = loop {
        match frames.next() {
            None => return Ok(None),
            Some(0) | Some(0o200) => {}
            Some(b) => break b,
        }
    };
    // a field setting in the leader is in force from the first word
    let (mut field, mut origin, mut sum) = (frames.field, 0u32, 0u32);
    loop {
        let Some(low) = frames.next() else {
            return Err("the tape ends in the middle of a word".into());
        };
        let word = ((high as u32) << 6) | low as u32;
        let frame_sum = high as u32 + low as u32;
        high = match frames.next() {
            Some(b) => b,
            None => return Err("the tape has no trailer".into()),
        };
        if high == 0o200 {
            // the trailer: the word just read was the checksum
            if word & 0o7777 != sum & 0o7777 {
                return Err(format!(
                    "the tape's checksum is {:04o} and its frames sum to {:04o}",
                    word & 0o7777,
                    sum & 0o7777
                ));
            }
            return Ok(Some(words));
        }
        sum += frame_sum;
        if word > 0o7777 {
            origin = word & 0o7777;
        } else {
            words.push(((field << 12) | origin, word as u16));
            origin = (origin + 1) & 0o7777;
        }
        // a field setting passed on the way to the next word starts there
        field = frames.field;
    }
}

/// The words of `at`..., punched as a BIN tape: what [`load_bin`] reads.
pub fn punch_bin(origin: u16, words: &[u16]) -> Vec<u8> {
    let mut tape = vec![0o200; 16];
    let mut sum = 0u32;
    let mut put = |tape: &mut Vec<u8>, high: u8, low: u8| {
        sum += high as u32 + low as u32;
        tape.extend([high, low]);
    };
    put(&mut tape, 0o100 | (origin >> 6) as u8, (origin & 0o77) as u8);
    for w in words {
        put(&mut tape, (w >> 6) as u8 & 0o77, (w & 0o77) as u8);
    }
    let sum = (sum & 0o7777) as u16;
    tape.extend([(sum >> 6) as u8, (sum & 0o77) as u8]);
    tape.extend([0o200; 16]);
    tape
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    struct Shared(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Shared {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn console() -> (Kl8e, mpsc::Sender<u8>, Arc<Mutex<Vec<u8>>>) {
        let (tx, rx) = mpsc::channel();
        let out = Arc::new(Mutex::new(Vec::new()));
        (Kl8e::new(ConsoleEndpoint::new(rx, Box::new(Shared(out.clone())))), tx, out)
    }

    fn iot(d: &mut dyn Device8, instruction: u16, ac: u16) -> (u16, bool) {
        d.iot(instruction, ac, &mut [])
    }

    /// A key arrives as a Model 33 sends it, raises the flag and the
    /// request, and KRB takes it; the next waits a character time.
    #[test]
    fn the_keyboard_hands_over_a_key_a_character_time_apart() {
        let (mut tty, keys, _) = console();
        assert!(!iot(&mut tty, 0o6031, 0).1, "KSF: nothing yet");
        keys.send(b'a').unwrap();
        keys.send(b'b').unwrap();
        assert!(tty.poll(12), "the key requests an interrupt");
        assert!(iot(&mut tty, 0o6031, 0).1);
        assert_eq!(iot(&mut tty, 0o6036, 0o7777), (0o301, false), "KRB: 'A' with the eighth bit, the AC cleared");
        assert!(!iot(&mut tty, 0o6031, 0).1, "and the flag is down");
        assert!(!tty.poll(500_000), "half a character time on, the second is not there");
        assert!(tty.poll(500_000));
        assert_eq!(iot(&mut tty, 0o6034, 0o4000), (0o4302, false), "KRS ORs it in and leaves the flag");
        assert!(iot(&mut tty, 0o6031, 0).1);
        iot(&mut tty, 0o6030, 0);
        assert!(!iot(&mut tty, 0o6031, 0).1, "KCF");
    }

    /// The printer has the character on the paper at once and its flag up a
    /// character time later; fill characters print nothing.
    #[test]
    fn the_printer_raises_its_flag_a_character_time_after_printing() {
        let (mut tty, _keys, out) = console();
        iot(&mut tty, 0o6046, 0o0301);
        assert_eq!(*out.lock().unwrap(), b"A");
        assert!(!iot(&mut tty, 0o6041, 0).1, "TSF: still printing");
        assert!(!tty.poll(999_999));
        assert!(tty.poll(1), "done: the flag, and the request");
        assert!(iot(&mut tty, 0o6041, 0).1);
        assert!(iot(&mut tty, 0o6045, 0).1, "TSK");
        // KIE with bit 11 clear turns the request off, not the flag
        iot(&mut tty, 0o6035, 0);
        assert!(!tty.poll(1) && iot(&mut tty, 0o6041, 0).1 && !iot(&mut tty, 0o6045, 0).1);
        iot(&mut tty, 0o6042, 0);
        assert!(!iot(&mut tty, 0o6041, 0).1, "TCF");
        iot(&mut tty, 0o6044, 0o0000);
        iot(&mut tty, 0o6044, 0o0377);
        assert_eq!(*out.lock().unwrap(), b"A", "a null and a rubout are fill");
        // INITIALIZE drops the flags and enables the interrupt again
        iot(&mut tty, 0o6040, 0);
        tty.initialize();
        assert!(!iot(&mut tty, 0o6041, 0).1);
        iot(&mut tty, 0o6040, 0);
        assert!(tty.poll(1));
    }

    /// `--fast-io` prints at 9,600 baud, not in no time, and leaves the
    /// keyboard at thirty a second: a line must not arrive faster than
    /// software that buffers one key can take it.
    #[test]
    fn fast_io_prints_at_9600_baud_and_types_at_the_keyboards_rate() {
        let (mut tty, keys, _) = console();
        tty.set_fast_io();
        tty.set_pacing_hz(1_000_000);
        iot(&mut tty, 0o6046, 0o0301);
        assert!(!tty.poll(1_000) && !iot(&mut tty, 0o6041, 0).1, "a millisecond: not yet");
        assert!(tty.poll(41) && iot(&mut tty, 0o6041, 0).1, "1/960 s: done");
        keys.send(b'x').unwrap();
        keys.send(b'y').unwrap();
        tty.poll(12);
        assert_eq!(iot(&mut tty, 0o6036, 0).0, 0o330);
        tty.poll(33_332);
        assert!(!iot(&mut tty, 0o6031, 0).1, "the second key is a thirtieth of a second behind the first");
        tty.poll(1);
        assert_eq!(iot(&mut tty, 0o6036, 0).0, 0o331);
    }

    /// A line strapped for a rate prints and types at it, the keys no
    /// faster than thirty a second, and `--fast-io` leaves it alone.
    #[test]
    fn a_named_baud_rate_is_the_lines() {
        for (baud, print, key) in [(110, 100_000, 100_000), (300, 33_333, 33_333), (9600, 1_041, 33_333)] {
            let (mut tty, _, _) = console();
            tty.set_baud(baud);
            tty.set_fast_io();
            tty.set_pacing_hz(1_000_000);
            assert_eq!((tty.print_cycles, tty.key_cycles), (print, key), "{baud} baud");
        }
    }

    /// The reader fetches a frame a three-hundredth of a second after RFC,
    /// and a tape that has run out raises no flag.
    #[test]
    fn the_reader_fetches_a_frame_at_a_time_and_stops_at_the_end() {
        let mut pc = Pc8e::new();
        assert!(pc.load_tape(vec![0o201, 0o002]));
        iot(&mut pc, 0o6014, 0);
        assert!(!pc.poll(33_332) && !iot(&mut pc, 0o6011, 0).1);
        assert!(pc.poll(1), "the frame is in, and requests");
        assert!(iot(&mut pc, 0o6011, 0).1);
        assert_eq!(iot(&mut pc, 0o6016, 0o4000), (0o4201, false), "RRB RFC: read it and fetch the next");
        assert!(!iot(&mut pc, 0o6011, 0).1);
        pc.poll(33_333);
        assert_eq!(iot(&mut pc, 0o6012, 0).0, 0o002);
        iot(&mut pc, 0o6014, 0);
        assert!(!pc.poll(1_000_000) && !iot(&mut pc, 0o6011, 0).1, "the end of the tape");
        assert_eq!(pc.position(), 2);
        // PCE turns the pair's interrupts off, RPE on
        pc.load_tape(vec![1]);
        iot(&mut pc, 0o6020, 0);
        iot(&mut pc, 0o6014, 0);
        assert!(!pc.poll(40_000) && iot(&mut pc, 0o6011, 0).1);
        iot(&mut pc, 0o6010, 0);
        assert!(pc.poll(1));
    }

    #[test]
    fn the_punch_punches_and_is_torn_off() {
        let mut pc = Pc8e::new();
        iot(&mut pc, 0o6026, 0o0317);
        assert!(!iot(&mut pc, 0o6021, 0).1);
        pc.poll(200_000);
        assert!(iot(&mut pc, 0o6021, 0).1, "PSF after a fiftieth of a second");
        iot(&mut pc, 0o6022, 0);
        iot(&mut pc, 0o6024, 0o0001);
        assert_eq!(pc.punched(), Some(&[0o317u8, 1][..]));
        pc.tear_off();
        assert_eq!(pc.punched(), Some(&[][..]));
    }

    #[test]
    fn a_bin_tape_loads_at_its_origins() {
        let tape = punch_bin(0o200, &[0o7300, 0o1205, 0o7402]);
        assert_eq!(load_bin(&tape).unwrap(), [(0o200, 0o7300), (0o201, 0o1205), (0o202, 0o7402)]);
        // a second origin, a field setting, a comment between rubouts, and
        // a second tape after the first
        let mut tape = vec![0o200, 0o200];
        let frames: &[u8] = &[0o102, 0o00, 0o12, 0o34, 0o377, 0o123, 0o377, 0o330, 0o103, 0o00, 0o56, 0o70];
        tape.extend_from_slice(frames);
        let sum: u32 = [0o102u32, 0, 0o12, 0o34, 0o103, 0, 0o56, 0o70].iter().sum();
        tape.extend([(sum >> 6) as u8 & 0o77, (sum & 0o77) as u8, 0o200]);
        tape.extend(punch_bin(0o10, &[0o0001]));
        assert_eq!(load_bin(&tape).unwrap(), [(0o0200, 0o1234), (0o30300, 0o5670), (0o0010, 0o0001)]);
    }

    #[test]
    fn a_damaged_bin_tape_is_refused() {
        let good = punch_bin(0o200, &[0o7300, 0o7402]);
        let mut bad = good.clone();
        bad[19] ^= 1;
        assert!(load_bin(&bad).unwrap_err().contains("checksum"));
        assert!(load_bin(&good[..good.len() - 16]).unwrap_err().contains("no trailer"));
        assert!(load_bin(&[0o200; 8]).unwrap_err().contains("nothing but leader"));
        assert!(load_bin(&good[..19]).unwrap_err().contains("middle of a word"));
        // what follows a good tape and is not another is ignored: a label
        // punched for a person to read
        let mut labelled = good.clone();
        labelled.extend([0o102, 0o044, 0o030, 0o044, 0o102, 0o201, 0, 0, 0o377, 0o261]);
        assert_eq!(load_bin(&labelled).unwrap(), load_bin(&good).unwrap());
    }

    #[test]
    fn the_devices_round_trip_a_snapshot() {
        let (mut tty, keys, _) = console();
        keys.send(b'q').unwrap();
        tty.poll(1);
        iot(&mut tty, 0o6046, 0o0301);
        tty.poll(1000);
        let mut w = Writer::new();
        tty.save(&mut w);
        let bytes = w.into_bytes();
        let (mut back, _, _) = console();
        back.load(&mut Reader::new(&bytes)).unwrap();
        assert_eq!((back.keyboard, back.keyboard_flag, back.printing), (tty.keyboard, true, tty.printing));

        let mut pc = Pc8e::new();
        pc.load_tape(vec![1, 2, 3]);
        iot(&mut pc, 0o6014, 0);
        pc.poll(40_000);
        iot(&mut pc, 0o6026, 0o0111);
        let mut w = Writer::new();
        pc.save(&mut w);
        let bytes = w.into_bytes();
        let mut back = Pc8e::new();
        back.load(&mut Reader::new(&bytes)).unwrap();
        assert_eq!((back.pos, back.reader, back.reader_flag), (1, 1, true));
        assert_eq!((back.punched.as_slice(), back.punching), (&[0o111u8][..], pc.punching));
    }
}
