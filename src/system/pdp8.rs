// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The PDP-8/E: core memory in 4K fields and an Omnibus of devices.
//!
//! Unlike the machines here that are one board, a PDP-8 is whatever was
//! plugged into its backplane, so this one is put together: the memory it
//! was ordered with, and the devices in [`Pdp8::attach`]'s order
//! (`dev::pdp8`), each answering to its own device codes. The machine keeps
//! a table from device code to device and is otherwise ignorant of them.
//! Two devices wanting one code is a mistake in the configuration, and is
//! refused when the second is attached -- on the real backplane it was two
//! boards driving one line.
//!
//! Memory is up to eight fields of 4,096 twelve-bit words. A word is two
//! bus bytes, high first, at twice its fifteen-bit address (`cpu::pdp8`);
//! a field that is not installed reads zero and takes no write. A machine
//! with a 6120 may have that chip's control panel memory as well
//! ([`Pdp8::fit_panel_memory`]), another eight fields from 100000 up.
//!
//! There is no rom. The operator toggled in the RIM loader and read the
//! binary loader off paper tape with it, and that loader read everything
//! else; [`Pdp8::load_bin`] stands in for all of that, putting a BIN tape's
//! words in core as the binary loader would have.

use crate::bus::{Bus, IntStatus};
use crate::cpu::pdp8::CAF;
use crate::dev::pdp8::{self, Device8};
use std::path::Path;

/// A field's 4,096 words.
pub const FIELD_WORDS: usize = 0o10000;
/// The most fields the memory extension addresses.
pub const MAX_FIELDS: usize = 8;
/// Where a 6120's panel memory is on the bus, in words.
const PANEL_MEMORY: usize = FIELD_WORDS * MAX_FIELDS;
/// Where DEC's programs start unless they say otherwise.
pub const START: u16 = 0o200;
/// The pack in RK05 drive 0 when none is named: OS/8 V3D.
pub const DEFAULT_PACK: &str = "disks/pdp8-os8.rk05";
/// The RK8-E's bootstrap as the operator keyed it in, address and word:
/// `DLAG`, which with the control clear reads block 0 of drive 0 into
/// location 0 on, and a jump to itself for the block to land on.
pub const RK_BOOTSTRAP: [(u32, u16); 2] = [(0o30, 0o6743), (0o31, 0o5031)];

/// No device at this code.
const NONE: u8 = 0xff;

pub struct Pdp8 {
    /// All eight fields' worth, whatever is installed, so an address is an
    /// index; `fields` says how much of it answers.
    /// A 6120's panel memory, if there is one, is the eight fields after.
    core: Vec<u16>,
    fields: usize,
    devices: Vec<Box<dyn Device8>>,
    /// Device code to index into `devices`.
    table: [u8; 64],
}

impl Pdp8 {
    /// A machine with `fields` 4K fields of core and nothing on its bus.
    pub fn new(fields: usize) -> Self {
        Pdp8 {
            core: vec![0; FIELD_WORDS * MAX_FIELDS],
            fields: fields.clamp(1, MAX_FIELDS),
            devices: Vec::new(),
            table: [NONE; 64],
        }
    }

    /// Plug a device into the bus. Refused if a code it answers to is one
    /// the processor keeps for itself or another device has.
    pub fn attach(&mut self, device: Box<dyn Device8>) -> Result<(), String> {
        for code in device.codes() {
            let whose = match code {
                0 => Some("the processor's"),
                0o20..=0o27 => Some("the memory extension's"),
                c if c > 0o77 => return Err(format!("{}: no device code {c:o}", device.name())),
                c if self.table[c as usize] != NONE => Some(self.devices[self.table[c as usize] as usize].name()),
                _ => None,
            };
            if let Some(whose) = whose {
                return Err(format!("device code {code:02o} is {whose}, and {} wants it too", device.name()));
            }
        }
        for code in device.codes() {
            self.table[code as usize] = self.devices.len() as u8;
        }
        self.devices.push(device);
        Ok(())
    }

    /// The devices on the bus, in the order they were attached.
    pub fn devices(&self) -> impl Iterator<Item = &dyn Device8> {
        self.devices.iter().map(|d| d.as_ref())
    }

    /// Give the machine a 6120's panel memory with a BIN tape's words in it,
    /// which on a board of its own would be a rom. The tape's fields are
    /// panel memory's.
    pub fn fit_panel_memory(&mut self, tape: &[u8]) -> Result<usize, String> {
        let words = pdp8::load_bin(tape)?;
        self.core.resize(2 * FIELD_WORDS * MAX_FIELDS, 0);
        for (addr, word) in &words {
            self.core[PANEL_MEMORY + *addr as usize] = *word;
        }
        Ok(words.len())
    }

    fn has_panel_memory(&self) -> bool {
        self.core.len() > PANEL_MEMORY
    }

    /// The index of the word at `addr`, if there is memory there.
    fn index(&self, addr: u32) -> Option<usize> {
        let at = addr as usize;
        let there = at < self.fields * FIELD_WORDS || (PANEL_MEMORY..self.core.len()).contains(&at);
        there.then_some(at)
    }

    /// Put a BIN tape's words in core, as the binary loader does. Words for
    /// a field that is not installed are an error: the loader would have
    /// read them into nothing.
    pub fn load_bin(&mut self, tape: &[u8]) -> Result<usize, String> {
        let words = pdp8::load_bin(tape)?;
        for (addr, word) in &words {
            if *addr as usize >= self.fields * FIELD_WORDS {
                return Err(format!(
                    "the tape loads at {addr:05o}, in a field this machine's {}K of core does not have",
                    self.fields * 4
                ));
            }
            self.core[*addr as usize] = *word;
        }
        Ok(words.len())
    }

    /// `--fast-io`, to every device.
    pub fn set_fast_io(&mut self) {
        for d in &mut self.devices {
            d.set_fast_io();
        }
    }

    /// The word at a fifteen-bit address, or panel memory's at sixteen, as
    /// memory answers.
    pub fn word(&self, addr: u32) -> u16 {
        self.index(addr).map_or(0, |at| self.core[at])
    }

    pub fn set_word(&mut self, addr: u32, word: u16) {
        if let Some(at) = self.index(addr) {
            self.core[at] = word & 0o7777;
        }
    }
}

impl Bus for Pdp8 {
    fn read8(&mut self, addr: u32) -> u8 {
        let word = self.word(addr >> 1);
        if addr & 1 == 0 {
            (word >> 8) as u8
        } else {
            word as u8
        }
    }

    fn write8(&mut self, addr: u32, val: u8) {
        let word = self.word(addr >> 1);
        let word = if addr & 1 == 0 { (word & 0xff) | ((val as u16) << 8) } else { (word & 0xff00) | val as u16 };
        self.set_word(addr >> 1, word);
    }

    // a word at a time, which is how the processor asks
    fn read16(&mut self, addr: u32, _e: crate::bus::Endian) -> u16 {
        self.word(addr >> 1)
    }

    fn write16(&mut self, addr: u32, val: u16, _e: crate::bus::Endian) {
        self.set_word(addr >> 1, val);
    }

    /// All of it is memory, and none of it a device: a field that is not
    /// there is nothing to look at.
    fn peek8(&self, addr: u32) -> Option<u8> {
        let word = self.core[self.index(addr >> 1)?];
        Some(if addr & 1 == 0 { (word >> 8) as u8 } else { word as u8 })
    }

    fn poke8(&mut self, addr: u32, val: u8) -> Result<(), String> {
        if self.index(addr >> 1).is_none() {
            return Err(format!("no memory at {addr:x}"));
        }
        self.write8(addr, val);
        Ok(())
    }

    /// Time passes for every device, and the request line is all of theirs
    /// ORed.
    fn poll_interrupts(&mut self, elapsed_cycles: u32) -> IntStatus {
        let mut irq = false;
        for d in &mut self.devices {
            irq |= d.poll(elapsed_cycles);
        }
        IntStatus { irq, ..IntStatus::NONE }
    }

    fn pdp8_iot(&mut self, instruction: u16, ac: u16, _field: u8) -> (u16, bool) {
        if instruction == CAF {
            for d in &mut self.devices {
                d.initialize();
            }
            return (ac, false);
        }
        match self.table[((instruction >> 3) & 0o77) as usize] {
            NONE => (ac, false),
            at => self.devices[at as usize].iot(instruction, ac, &mut self.core),
        }
    }

    fn set_device_pacing_hz(&mut self, hz: u64) {
        for d in &mut self.devices {
            d.set_pacing_hz(hz);
        }
    }

    /// Reader 0 is the high-speed reader's, the only one.
    fn load_tape(&mut self, reader: usize, frames: Vec<u8>) -> Result<(), String> {
        if reader != 0 {
            return Err(format!("no paper tape reader {reader}: 0 is the high-speed reader"));
        }
        let mut frames = Some(frames);
        for d in &mut self.devices {
            if d.punched().is_some() {
                d.load_tape(frames.take().unwrap_or_default());
                return Ok(());
            }
        }
        Err("this machine has no paper tape reader".into())
    }

    fn save_tape(&mut self, path: &Path) -> Result<(), String> {
        for d in &mut self.devices {
            if let Some(tape) = d.punched() {
                crate::snapshot::write_new_file(path, tape)?;
                d.tear_off();
                return Ok(());
            }
        }
        Err("this machine has no paper tape punch".into())
    }

    /// The drives are the disk control's, numbered as it numbers them.
    fn change_disk(&mut self, drive: usize, image: Option<crate::console::DiskImage>) -> Result<(), String> {
        let mut image = Some(image);
        for d in &mut self.devices {
            // only a device with drives takes the image
            if d.save_disk(usize::MAX, Path::new("")).is_some() {
                return d.change_disk(drive, image.take().flatten()).unwrap_or(Ok(()));
            }
        }
        Err("this machine has no disk drive".into())
    }

    fn save_disk(&self, drive: usize, path: &Path) -> Result<(), String> {
        self.devices
            .iter()
            .find_map(|d| d.save_disk(drive, path))
            .unwrap_or_else(|| Err("this machine has no disk drive".into()))
    }

    fn commit_loaded_disks(&mut self) {
        for d in &mut self.devices {
            d.commit_loaded();
        }
    }

    fn save_state(&self, w: &mut crate::snapshot::Writer) -> Result<(), String> {
        let Pdp8 { core, fields, devices, table: _from_the_devices } = self;
        w.section(b"CORE", |w| {
            w.u8(*fields as u8);
            for word in &core[..fields * FIELD_WORDS] {
                w.u16(*word);
            }
        });
        if self.has_panel_memory() {
            w.section(b"PNLM", |w| core[PANEL_MEMORY..].iter().for_each(|word| w.u16(*word)));
        }
        for d in devices {
            w.section(&d.tag(), |w| d.save(w));
        }
        Ok(())
    }

    fn load_state(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        let fields = self.fields;
        let core = &mut self.core;
        r.section(b"CORE", |r| {
            let saved = r.u8()? as usize;
            if saved != fields {
                return Err(format!("the snapshot has {}K of core and this machine {}K", saved * 4, fields * 4));
            }
            for word in &mut core[..fields * FIELD_WORDS] {
                *word = r.u16()? & 0o7777;
            }
            Ok(())
        })?;
        if self.has_panel_memory() {
            let panel = &mut self.core[PANEL_MEMORY..];
            r.section(b"PNLM", |r| {
                for word in panel {
                    *word = r.u16()? & 0o7777;
                }
                Ok(())
            })?;
        }
        for d in &mut self.devices {
            r.section(&d.tag(), |r| d.load(r))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Endian;
    use crate::console::ConsoleEndpoint;
    use crate::cpu::pdp8::Cpu8;
    use crate::cpu::{Cpu, StepResult};
    use crate::dev::pdp8::{punch_bin, Kl8e, Pc8e};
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

    /// A machine with its console and its reader and punch, printing into
    /// the buffer returned and typed at through the sender.
    fn machine(fields: usize) -> (Pdp8, mpsc::Sender<u8>, Arc<Mutex<Vec<u8>>>) {
        let (tx, rx) = mpsc::channel();
        let out = Arc::new(Mutex::new(Vec::new()));
        let mut m = Pdp8::new(fields);
        m.attach(Box::new(Kl8e::new(ConsoleEndpoint::new(rx, Box::new(Shared(out.clone())))))).unwrap();
        m.attach(Box::new(Pc8e::new())).unwrap();
        (m, tx, out)
    }

    #[test]
    fn a_word_is_two_bytes_and_a_missing_field_is_nothing() {
        let (mut m, _, _) = machine(2);
        m.write16(0o200 * 2, 0o7402, Endian::Big);
        assert_eq!((m.read8(0o400), m.read8(0o401)), (0o7402u16.to_be_bytes()[0], 0o02));
        m.write8(0o401, 0o03);
        assert_eq!(m.read16(0o400, Endian::Big), 0o7403);
        assert_eq!(m.peek8(0o401), Some(0o03));
        // field 1 is there, field 2 is not
        m.write16(0o10000 * 2, 0o1234, Endian::Big);
        m.write16(0o20000 * 2, 0o1234, Endian::Big);
        assert_eq!((m.read16(0o10000 * 2, Endian::Big), m.read16(0o20000 * 2, Endian::Big)), (0o1234, 0));
        assert_eq!(m.peek8(0o20000 * 2), None);
        assert!(m.poke8(0o20000 * 2, 1).is_err());
        assert!(m.poke8(0o10000 * 2, 1).is_ok());
        // nor is panel memory, until it is fitted, and then all of it is
        m.set_word(0o100200, 1);
        assert_eq!((m.word(0o100200), m.peek8(0o100200 * 2)), (0, None));
        assert_eq!(m.fit_panel_memory(&punch_bin(0o200, &[0o1234])), Ok(1));
        m.set_word(0o170000, 0o4321);
        assert_eq!((m.word(0o100200), m.word(0o170000), m.word(0o70000)), (0o1234, 0o4321, 0));
        assert_eq!((m.word(0o200), m.peek8(0o200000 * 2)), (0o7403, None));
    }

    #[test]
    fn two_devices_cannot_have_one_code() {
        let (mut m, _, _) = machine(1);
        let (_tx, rx) = mpsc::channel();
        let second = Kl8e::new(ConsoleEndpoint::new(rx, Box::new(std::io::sink())));
        let err = m.attach(Box::new(second)).unwrap_err();
        assert_eq!(
            err,
            "device code 03 is the console teletype (KL8-E), and the console teletype (KL8-E) wants it too"
        );
        // elsewhere it fits; the processor's own codes are nobody's
        let (_tx, rx) = mpsc::channel();
        m.attach(Box::new(Kl8e::at(ConsoleEndpoint::new(rx, Box::new(std::io::sink())), 0o40))).unwrap();
        let (_tx, rx) = mpsc::channel();
        let err = m.attach(Box::new(Kl8e::at(ConsoleEndpoint::new(rx, Box::new(std::io::sink())), 0o20))).unwrap_err();
        assert!(err.contains("the memory extension's"), "{err}");
        assert_eq!(m.devices().count(), 3);
    }

    /// A program loaded as the binary loader would, run on the real bus:
    /// it prints a character, waits for a key and echoes it.
    #[test]
    fn a_loaded_program_prints_and_reads_the_console() {
        let (mut m, keys, out) = machine(1);
        m.set_fast_io();
        // 0200: CLA; TAD 0220; TLS; TSF; JMP .-1; KSF; JMP .-1; KRB; TLS; TSF; JMP .-1; HLT
        let program = [
            0o7200, 0o1220, 0o6046, 0o6041, 0o5203, 0o6031, 0o5205, 0o6036, 0o6046, 0o6041, 0o5211, 0o7402,
        ];
        assert_eq!(m.load_bin(&punch_bin(0o200, &program)).unwrap(), 12);
        m.set_word(0o220, 0o0277); // '?'
        let mut cpu = Cpu8::new();
        cpu.set_start(0, START);
        keys.send(b'k').unwrap();
        let mut steps = 0;
        while cpu.step(&mut m) != StepResult::Halted {
            steps += 1;
            assert!(steps < 100_000, "the program never halted");
        }
        assert_eq!(*out.lock().unwrap(), b"?K");
    }

    /// CAF, and the operator's START, initialize every device.
    #[test]
    fn caf_initializes_the_devices() {
        let (mut m, _, _) = machine(1);
        m.pdp8_iot(0o6040, 0, 0); // TFL: the printer flag
        assert!(m.poll_interrupts(1).irq);
        m.pdp8_iot(CAF, 0, 0);
        assert!(!m.poll_interrupts(1).irq);
        assert_eq!(m.pdp8_iot(0o6741, 0o1234, 0), (0o1234, false), "an IOT nobody answers does nothing");
    }

    #[test]
    fn a_tape_for_a_field_that_is_not_there_is_refused() {
        let (mut m, _, _) = machine(1);
        let mut tape = vec![0o200, 0o310];
        tape.extend(&punch_bin(0o200, &[0o7402])[16..]);
        assert!(m.load_bin(&tape).unwrap_err().contains("10200"));
    }

    #[test]
    fn the_reader_and_punch_are_the_ports_tape_commands() {
        let (mut m, _, _) = machine(1);
        m.load_tape(0, vec![0o123]).unwrap();
        assert!(m.load_tape(1, vec![]).is_err());
        m.pdp8_iot(0o6014, 0, 0); // RFC
        m.poll_interrupts(40_000);
        assert_eq!(m.pdp8_iot(0o6012, 0, 0).0, 0o123);
        m.pdp8_iot(0o6026, 0o0111, 0); // PLS
        let path = std::env::temp_dir().join(format!("emu-pdp8-punch-{}", std::process::id()));
        std::fs::remove_file(&path).ok();
        m.save_tape(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [0o111]);
        assert!(m.save_tape(&path).is_err(), "never over a file that is there");
        std::fs::remove_file(&path).ok();
        // a machine without the PC8-E has neither
        let mut bare = Pdp8::new(1);
        assert!(bare.load_tape(0, vec![]).is_err() && bare.save_tape(&path).is_err());
    }

    #[test]
    fn the_machine_round_trips_a_snapshot() {
        let (mut m, _, _) = machine(2);
        m.set_word(0o10777, 0o4321);
        m.pdp8_iot(0o6040, 0, 0);
        m.load_tape(0, vec![1, 2, 3]).unwrap();
        let mut w = crate::snapshot::Writer::new();
        m.save_state(&mut w).unwrap();
        let bytes = w.into_bytes();
        let (mut back, _, _) = machine(2);
        back.load_state(&mut crate::snapshot::Reader::new(&bytes)).unwrap();
        assert_eq!(back.word(0o10777), 0o4321);
        assert!(back.poll_interrupts(1).irq, "the printer flag came back");
        // panel memory goes with the rest, and does not go astray
        m.fit_panel_memory(&punch_bin(0o7777, &[0o5200])).unwrap();
        m.set_word(0o100200, 0o7402);
        let mut w = crate::snapshot::Writer::new();
        m.save_state(&mut w).unwrap();
        let with_panel = w.into_bytes();
        assert!(back.load_state(&mut crate::snapshot::Reader::new(&with_panel)).is_err());
        back.fit_panel_memory(&punch_bin(0, &[0])).unwrap();
        back.load_state(&mut crate::snapshot::Reader::new(&with_panel)).unwrap();
        assert_eq!((back.word(0o107777), back.word(0o100200)), (0o5200, 0o7402));
        // a machine with other memory is another machine
        let (mut other, _, _) = machine(1);
        let err = other.load_state(&mut crate::snapshot::Reader::new(&bytes)).unwrap_err();
        assert!(err.contains("8K of core"), "{err}");
    }
}
