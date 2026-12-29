// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The DECmate II (1982): a 6120, 32K words of memory, 32K more of control
//! panel memory, a screen and floppies.
//!
//! To a PDP-8 program it looks like a PDP-8 with a terminal on it. There is
//! no terminal: a main memory program's IOT to device 03 or 04 is a trap to
//! the control panel program, which draws in the display buffer in panel
//! memory (`dev::decmate_video`) and reads the real keyboard. That program
//! comes off the system's diskette (`dev::rx50`). What the rom has is a self
//! test and the program that reads the diskette.
//!
//! The rom lies over panel memory's field 0 from power on. The 6120's `WSR`,
//! writing the switch register, chooses on this board where words come from,
//! apart for the instructions and pointers and for the operands indirect
//! references reach; writes go to memory whichever is chosen.
//!
//! Every device is a flag in an interrupt controller with the same IOTs, at
//! its device code `dd`: 6dd0 sets the flag, 6dd1 skips on it and clears it,
//! 6dd5 enables its interrupt by the accumulator's last bit. Those of the
//! screen, the keyboard and the trap interrupt the panel program, and the
//! rest the main one.
//!
//! Sources are the *DECmate II Specification* of January 1983 and the boot
//! rom, which wins: it has the keyboard's two device codes the other way
//! round from the specification's section 4.3.
//!
//! Of the options there is the hard disk (`dev::rd51`), if it is asked for.
//!
//! Not here: the communications port, devices 30, 31 and 36, and the other
//! options. The printer port has nothing on it.

use crate::bus::{Bus, Endian, IntStatus};
use crate::console::drive_strip::DriveLights;
use crate::console::{Bell, ConsoleEndpoint, DiskImage};
use crate::cpu::pdp8::{Cpu8, Model, CAF, CLOCK_HZ};
use crate::dev::decmate_video::{Screen, Video};
use crate::dev::lk201::{Key, Lk201, Typist};
use crate::dev::rd51::{self, Rd51};
use crate::dev::rx50::{self, Rx50};
use crate::dev::wd1793::{drive_letter, image_note};
use crate::snapshot::{Reader, Writer};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

/// The boot rom: bits 0 to 7 of its two halves, then bits 8 to 11 of both.
pub const ROMS: [&str; 3] =
    ["roms/decmate2/23-399E2.bin", "roms/decmate2/23-400E2.bin", "roms/decmate2/23-401E2.bin"];
/// The character generator.
pub const FONT: &str = "roms/decmate2/23-114E4.bin";
/// The system diskette in drive A.
pub const DEFAULT_DISK: &str = "disks/decmate2-os278.td0";
pub const ROM_WORDS: usize = 0o10000;
const HALF: usize = ROM_WORDS / 2;
/// 512 characters of sixteen lines.
pub const FONT_BYTES: usize = 512 * 16;

/// Panel memory on the bus, in words.
const PANEL: usize = 0o100000;
const PANEL_BIT: u8 = 0o10;

/// What `LAS` reads: no coprocessor, no RX78, the board for 8-inch drives, and
/// no graphics board. The specification has the RX78's bit off for the hard
/// disk as well, which DEC's System Test takes for a broken RX78; the hard
/// disk is found by its 6707.
const NO_OPTIONS: u16 = 0o16;
/// What the debugger's commands number the hard disk, after the diskettes.
const HARD_DISK_DRIVE: usize = rx50::DRIVES;

/// The device codes.
const TTY_KEYBOARD: u16 = 0o3;
const TTY_PRINTER: u16 = 0o4;
const KEYBOARD_OUT: u16 = 0o5;
const RETRACE: u16 = 0o6;
const TTY_TRAP: u16 = 0o7;
const KEYBOARD_IN: u16 = 0o11;
const VIDEO: u16 = 0o12;
const CLOCK: u16 = 0o13;
const PRINTER_IN: u16 = 0o32;
const PRINTER_OUT: u16 = 0o33;
const HARD_DISK: u16 = 0o70;
const DISK: u16 = 0o75;
/// WSR's instruction, which the board takes for its own.
const WSR: u16 = 0o6246;

const fn bit(code: u16) -> u64 {
    1 << code
}
/// The flags that interrupt the panel program, and the main one.
const TO_PANEL: u64 = bit(KEYBOARD_OUT) | bit(RETRACE) | bit(TTY_TRAP) | bit(KEYBOARD_IN);
const TO_MAIN: u64 = bit(TTY_KEYBOARD) | bit(TTY_PRINTER) | bit(CLOCK) | bit(PRINTER_IN) | bit(PRINTER_OUT);
const FLAGS: u64 = TO_PANEL | TO_MAIN;
/// `CAF` leaves everything enabled but the clock: the rom's self test sets
/// each flag after one and expects it to interrupt, and enables the clock.
const ENABLED: u64 = FLAGS & !bit(CLOCK);

const CLOCK_TICKS: u64 = 100;
const KEYBOARD_BAUD: u64 = 4800;
/// Ten times 6333's rates, in its order, one of them being 134.5.
const BAUD_X10: [u64; 16] =
    [500, 750, 1100, 1345, 1500, 3000, 6000, 12000, 18000, 20000, 24000, 36000, 48000, 72000, 96000, 192000];

/// How often the keys are looked at, in cycles.
const LOOK: u32 = 10_000;

/// A serial port: a character on its way out, and the last one in.
#[derive(Default)]
struct Port {
    character: u32,
    sending: Option<(u8, u32)>,
    received: u8,
}

impl Port {
    fn send(&mut self, byte: u8) {
        self.sending = Some((byte, self.character));
    }

    /// The character that has gone out in `cycles`, if one has.
    fn poll(&mut self, cycles: u32) -> Option<u8> {
        let (byte, left) = self.sending.as_mut()?;
        if *left > cycles {
            *left -= cycles;
            return None;
        }
        let byte = *byte;
        self.sending = None;
        Some(byte)
    }

    fn save(&self, w: &mut Writer) {
        let Port { character: _from_the_rate, sending, received } = self;
        w.opt(sending, |w, (byte, left)| {
            w.u8(*byte);
            w.u32(*left);
        });
        w.u8(*received);
    }

    fn load(&mut self, r: &mut Reader) -> Result<(), String> {
        self.sending = r.opt(|r| Ok((r.u8()?, r.u32()?)))?;
        self.received = r.u8()?;
        Ok(())
    }
}

/// What the next read of a step is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cycle {
    Fetch,
    Pointer,
    Operand,
    /// An operand in the word's own field, which goes with the instructions.
    Direct,
}

/// Where panel field 0 is read from.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Map {
    fetch_ram: bool,
    operand_ram: bool,
}

pub struct DecmateII {
    memory: Vec<u16>,
    rom: Vec<u16>,
    map: Map,
    /// The instructions' side of the last `WSR`, until a jump makes it so.
    fetch_next: Option<bool>,
    cycle: Cycle,
    /// This step's instruction was a `JMP` or a `JMS`.
    jumped: bool,

    flags: u64,
    enables: u64,
    clock: u32,
    video: Video,
    disk: Rx50,
    hard_disk: Option<Rd51>,
    keyboard_port: Port,
    keyboard: Lk201,
    /// Cycles until the keyboard's next code is over its line.
    code_wait: u32,
    /// The keys of the window's keyboard, and the text a script types.
    keys: Receiver<Key>,
    keys_end: Sender<Key>,
    typist: Typist,
    /// Cycles since either was looked at.
    unlooked: u32,
    printer: Port,
    printer_rate: u8,
    hz: u64,
    fast_io: bool,
    console: ConsoleEndpoint,
}

impl DecmateII {
    /// The boot rom's words out of its three chips. In the third a byte has
    /// the last four bits of a word of either half, a bit of each in turn:
    /// the first half's are the odd ones, highest first.
    pub fn assemble_rom(chips: [&[u8]; 3]) -> Result<Vec<u16>, String> {
        let [first, second, low] = chips;
        for chip in chips {
            if chip.len() != HALF {
                return Err(format!("a boot rom chip is {HALF} bytes, not {}", chip.len()));
            }
        }
        let nibble = |byte: u8, half: u32| (0..4).fold(0, |n, i| n << 1 | (byte >> (7 - 2 * i - half) & 1) as u16);
        let half = |high: &[u8], n| high.iter().zip(low).map(|(h, l)| (*h as u16) << 4 | nibble(*l, n)).collect::<Vec<_>>();
        Ok([half(first, 0), half(second, 1)].concat())
    }

    pub fn new(rom: Vec<u16>, console: ConsoleEndpoint) -> Self {
        assert_eq!(rom.len(), ROM_WORDS);
        let (keys_end, keys) = mpsc::channel();
        let mut m = DecmateII {
            memory: vec![0; 2 * PANEL],
            rom,
            map: Map { fetch_ram: false, operand_ram: false },
            fetch_next: None,
            cycle: Cycle::Fetch,
            jumped: false,
            flags: 0,
            enables: ENABLED,
            clock: 0,
            video: Video::new(CLOCK_HZ),
            disk: Rx50::new(CLOCK_HZ),
            hard_disk: None,
            keyboard_port: Port::default(),
            keyboard: Lk201::new(CLOCK_HZ),
            code_wait: 0,
            keys,
            keys_end,
            typist: Typist::default(),
            unlooked: 0,
            printer: Port::default(),
            printer_rate: 0,
            hz: CLOCK_HZ,
            fast_io: false,
            console,
        };
        m.set_device_pacing_hz(CLOCK_HZ);
        m
    }

    /// The machine's processor.
    pub fn cpu() -> Cpu8 {
        let mut cpu = Cpu8::with_model(Model::Hd6120).with_panel_memory();
        cpu.set_switches(NO_OPTIONS);
        cpu
    }

    /// Fit the hard disk's board, with this in its drive. A file that is not
    /// there is made: a new disk, formatted. Whether there is something on it
    /// to boot, which the rom does with no diskette in.
    pub fn fit_hard_disk(&mut self, path: PathBuf) -> Result<bool, String> {
        if !path.exists() {
            crate::snapshot::write_new_file(&path, &rd51::formatted())?;
            println!("DECmate II: made a new hard disk, '{}'", path.display());
        }
        let drive = DiskImage::open(path)?;
        println!("DECmate II: hard disk '{}'{}", drive.path.display(), image_note(&drive));
        let mut hard_disk = Rd51::new(drive, self.hz, self.lights())?;
        if self.fast_io {
            hard_disk.set_fast_io();
        }
        let boots = hard_disk.boots();
        self.hard_disk = Some(hard_disk);
        Ok(boots)
    }

    pub fn screen(&self) -> Screen {
        self.video.screen()
    }

    pub fn bell(&self) -> Bell {
        self.keyboard.bell()
    }

    pub fn lamps(&self) -> crate::dev::lk201::Lamps {
        self.keyboard.lamps()
    }

    /// What the drives are doing.
    pub fn lights(&self) -> DriveLights {
        self.disk.lights().clone()
    }

    /// Where a window's keyboard sends its keys.
    pub fn keys(&self) -> Sender<Key> {
        self.keys_end.clone()
    }

    pub fn set_fast_io(&mut self) {
        self.fast_io = true;
        self.disk.set_fast_io();
        self.hard_disk.iter_mut().for_each(Rd51::set_fast_io);
        self.set_rates();
    }

    fn set_rates(&mut self) {
        // ten bits a character, and under `--fast-io` too: the terminal
        // program has no time for keys that come closer, nor DEC's System
        // Test for what it sends itself round the printer port's loop
        let character = |baud| (self.hz * 10 / baud) as u32;
        self.keyboard_port.character = character(KEYBOARD_BAUD);
        self.printer.character = character(BAUD_X10[self.printer_rate as usize & 0o17] / 10);
    }

    fn rom_at(&self, at: usize, ram: bool) -> bool {
        !ram && (PANEL..PANEL + ROM_WORDS).contains(&at)
    }

    /// Whether a flag's port is one its interrupt controller has.
    fn flag_iot(&mut self, code: u16, function: u16, ac: u16) -> bool {
        let flag = bit(code);
        match function {
            0 => self.flags |= flag,
            1 => {
                let up = self.flags & flag != 0;
                self.flags &= !flag;
                return up;
            }
            5 if ac & 1 != 0 => self.enables |= flag,
            5 => self.enables &= !flag,
            _ => {}
        }
        false
    }

    /// Characters over the lines, looped back on themselves in the self test.
    fn poll_ports(&mut self, cycles: u32) {
        self.unlooked += cycles;
        if self.unlooked >= LOOK {
            let cycles = std::mem::take(&mut self.unlooked);
            while let Some(c) = self.console.try_next_char() {
                self.typist.push(c);
            }
            self.keys.try_iter().for_each(|key| self.keyboard.key(key));
            self.typist.poll(cycles, self.hz, &mut self.keyboard);
            self.keyboard.poll(cycles);
        }
        if !self.keyboard.is_sending() {
            self.code_wait = self.keyboard_port.character;
        } else if self.code_wait > cycles {
            self.code_wait -= cycles;
        } else if let Some(code) = self.keyboard.next_code() {
            self.keyboard_port.received = code;
            self.flags |= bit(KEYBOARD_IN);
            self.code_wait = self.keyboard_port.character;
        }
        let loopback = self.video.loopback();
        if let Some(byte) = self.keyboard_port.poll(cycles) {
            self.flags |= bit(KEYBOARD_OUT);
            if loopback {
                self.keyboard_port.received = byte;
                self.flags |= bit(KEYBOARD_IN);
            } else {
                self.keyboard.receive(byte);
            }
        }
        if let Some(byte) = self.printer.poll(cycles) {
            self.flags |= bit(PRINTER_OUT);
            if loopback {
                self.printer.received = byte;
                self.flags |= bit(PRINTER_IN);
            }
        }
    }
}

impl Bus for DecmateII {
    fn read8(&mut self, addr: u32) -> u8 {
        self.peek8(addr).unwrap_or(0)
    }

    fn write8(&mut self, addr: u32, val: u8) {
        let _ = self.poke8(addr, val);
    }

    // a word at a time, which is how the processor asks
    fn read16(&mut self, addr: u32, _e: Endian) -> u16 {
        let at = (addr >> 1) as usize % self.memory.len();
        let ram = if self.cycle == Cycle::Operand { self.map.operand_ram } else { self.map.fetch_ram };
        let word = if self.rom_at(at, ram) { self.rom[at - PANEL] } else { self.memory[at] };
        self.cycle = match self.cycle {
            Cycle::Fetch => {
                self.jumped = matches!(word >> 9, 4 | 5);
                if word < 0o6000 && word & 0o400 != 0 {
                    Cycle::Pointer
                } else {
                    Cycle::Direct
                }
            }
            Cycle::Pointer => Cycle::Operand,
            cycle => cycle,
        };
        word
    }

    fn write16(&mut self, addr: u32, val: u16, _e: Endian) {
        let at = (addr >> 1) as usize % self.memory.len();
        self.memory[at] = val & 0o7777;
    }

    /// What an instruction fetch would find.
    fn peek8(&self, addr: u32) -> Option<u8> {
        let at = (addr >> 1) as usize;
        let word = if self.rom_at(at, self.map.fetch_ram) { self.rom[at - PANEL] } else { *self.memory.get(at)? };
        Some(if addr & 1 == 0 { (word >> 8) as u8 } else { word as u8 })
    }

    fn poke8(&mut self, addr: u32, val: u8) -> Result<(), String> {
        let at = (addr >> 1) as usize;
        let word = self.memory.get_mut(at).ok_or_else(|| format!("no memory at {at:o}"))?;
        *word = if addr & 1 == 0 { *word & 0xff | (val as u16 & 0xf) << 8 } else { *word & 0xf00 | val as u16 };
        Ok(())
    }

    /// Between two instructions, so where a `WSR` before a jump takes effect.
    fn poll_interrupts(&mut self, elapsed_cycles: u32) -> IntStatus {
        self.cycle = Cycle::Fetch;
        if std::mem::take(&mut self.jumped) {
            if let Some(ram) = self.fetch_next.take() {
                self.map.fetch_ram = ram;
            }
        }
        self.clock += elapsed_cycles;
        let tick = (self.hz / CLOCK_TICKS) as u32;
        if self.clock >= tick {
            self.clock %= tick;
            self.flags |= bit(CLOCK);
        }
        if self.video.poll(elapsed_cycles, &mut self.memory[PANEL..]) {
            self.flags |= bit(RETRACE);
        }
        self.poll_ports(elapsed_cycles);
        let disk = self.disk.poll(elapsed_cycles) | self.hard_disk.as_mut().is_some_and(|d| d.poll(elapsed_cycles));
        let asking = self.flags & self.enables;
        IntStatus { irq: asking & TO_MAIN != 0 || disk, nmi: asking & TO_PANEL != 0, ..IntStatus::NONE }
    }

    fn take_dma_cycles(&mut self) -> u32 {
        self.video.take_dma_cycles()
    }

    fn reset_devices(&mut self) {
        self.map = Map { fetch_ram: false, operand_ram: false };
        self.fetch_next = None;
        while self.console.try_next_char().is_some() {}
        self.typist.clear();
        self.hard_disk.iter_mut().for_each(Rd51::power_on);
    }

    fn pdp8_iot(&mut self, instruction: u16, ac: u16, field: u8) -> (u16, bool) {
        match instruction {
            CAF => {
                (self.flags, self.enables) = (0, ENABLED);
                self.disk.initialize();
                return (ac, false);
            }
            WSR => {
                self.map.operand_ram = ac & 0o4000 != 0;
                self.fetch_next = Some(ac & 1 != 0);
                return (ac, true);
            }
            _ => {}
        }
        let (code, function) = (instruction >> 3 & 0o77, instruction & 7);
        let main = field & PANEL_BIT == 0;
        match (code, function) {
            // the terminal that is not there: the panel program does this, but
            // for 6030 and 6040, which set their flags as any other's 0 does
            (TTY_KEYBOARD | TTY_PRINTER, 0 | 2 | 4 | 6) if main => {
                self.flags |= bit(TTY_TRAP);
                if function == 0 {
                    self.flags |= bit(code);
                }
                (ac, false)
            }
            (VIDEO, _) => (self.video.iot(function, ac, field & 1 != 0), false),
            (DISK, _) => self.disk.iot(function, ac),
            (HARD_DISK, _) => self.hard_disk.as_mut().map_or((ac, false), |d| d.iot(function, ac)),
            _ if FLAGS & bit(code) == 0 => (ac, false),
            (_, 0 | 1 | 5) => (ac, self.flag_iot(code, function, ac)),
            (KEYBOARD_OUT | PRINTER_OUT, 4 | 6) => {
                let port = if code == PRINTER_OUT { &mut self.printer } else { &mut self.keyboard_port };
                port.send(ac as u8);
                (if function == 6 { 0 } else { ac }, false)
            }
            (PRINTER_OUT, 3) => {
                self.printer_rate = (ac & 0o17) as u8;
                self.set_rates();
                (ac, false)
            }
            (KEYBOARD_IN | PRINTER_IN, 2) => (0, false),
            (KEYBOARD_IN | PRINTER_IN, 4 | 6) => {
                let port = if code == PRINTER_IN { &self.printer } else { &self.keyboard_port };
                (if function == 6 { 0 } else { ac } | port.received as u16, false)
            }
            _ => (ac, false),
        }
    }

    fn set_device_pacing_hz(&mut self, hz: u64) {
        self.hz = hz.max(CLOCK_TICKS);
        self.video.set_pacing_hz(hz);
        self.disk.set_pacing_hz(hz);
        self.hard_disk.iter_mut().for_each(|d| d.set_pacing_hz(hz));
        self.keyboard.set_pacing_hz(hz);
        self.set_rates();
    }

    fn change_disk(&mut self, drive: usize, image: Option<DiskImage>) -> Result<(), String> {
        if drive == HARD_DISK_DRIVE && self.hard_disk.is_some() {
            return Err("the hard disk does not come out".into());
        }
        let named = image.as_ref().map(|i| (i.path.display().to_string(), i.path.file_name().map(|n| n.to_string_lossy().into_owned())));
        if let Err(e) = self.disk.mount(drive, image) {
            // the window has a line for why, and no room for a whole path
            self.disk.lights().refuse(match &named {
                Some((path, Some(name))) => e.replace(path, name),
                _ => e.clone(),
            });
            return Err(e);
        }
        match self.disk.disk(drive) {
            Some(i) => println!("DECmate II: drive {}: inserted '{}'{}", drive_letter(drive), i.path.display(), image_note(i)),
            None => println!("DECmate II: drive {}: ejected", drive_letter(drive)),
        }
        Ok(())
    }

    fn save_disk(&self, drive: usize, path: &Path) -> Result<(), String> {
        let contents = match &self.hard_disk {
            Some(d) if drive == HARD_DISK_DRIVE => d.image().contents().map_err(|e| e.to_string())?,
            _ => self.disk.disk_contents(drive)?,
        };
        crate::snapshot::write_new_file(path, &contents)?;
        match &self.hard_disk {
            Some(d) if drive == HARD_DISK_DRIVE => d.mark_saved(),
            _ => self.disk.mark_saved(drive),
        }
        Ok(())
    }

    fn commit_loaded_disks(&mut self) {
        self.disk.commit_loaded();
        self.hard_disk.iter_mut().for_each(Rd51::commit_loaded);
    }

    fn save_state(&self, w: &mut Writer) -> Result<(), String> {
        let DecmateII {
            memory,
            rom: _from_its_files,
            map,
            fetch_next,
            cycle: _between_instructions,
            jumped,
            flags,
            enables,
            clock,
            video,
            disk,
            hard_disk,
            keyboard_port,
            keyboard,
            code_wait,
            keys: _the_windows,
            keys_end: _its_other_end,
            typist,
            unlooked,
            printer,
            printer_rate,
            hz: _the_clocks,
            fast_io: _the_command_lines,
            console: _the_hosts,
        } = self;
        w.section(b"CORE", |w| memory.iter().for_each(|word| w.u16(*word)));
        w.section(b"BORD", |w| {
            w.bool(map.fetch_ram);
            w.bool(map.operand_ram);
            w.opt(fetch_next, |w, ram| w.bool(*ram));
            w.bool(*jumped);
            w.u64(*flags);
            w.u64(*enables);
            w.u32(*clock);
            w.u8(*printer_rate);
            printer.save(w);
            keyboard_port.save(w);
            keyboard.save(w);
            w.u32(*code_wait);
            typist.save(w);
            w.u32(*unlooked);
        });
        w.section(b"CRTC", |w| video.save(w));
        let mut saved = Ok(());
        w.section(b"RX50", |w| saved = disk.save(w));
        saved?;
        let mut saved = Ok(());
        w.section(b"RD51", |w| w.opt(hard_disk, |w, d| saved = d.save(w)));
        saved
    }

    fn load_state(&mut self, r: &mut Reader) -> Result<(), String> {
        let memory = &mut self.memory;
        r.section(b"CORE", |r| {
            for word in memory {
                *word = r.u16()? & 0o7777;
            }
            Ok(())
        })?;
        r.section(b"BORD", |r| {
            self.map = Map { fetch_ram: r.bool()?, operand_ram: r.bool()? };
            self.fetch_next = r.opt(|r| r.bool())?;
            self.jumped = r.bool()?;
            self.flags = r.u64()? & FLAGS;
            self.enables = r.u64()? & FLAGS;
            self.clock = r.u32()?;
            self.printer_rate = r.u8()?;
            self.printer.load(r)?;
            self.keyboard_port.load(r)?;
            self.keyboard.load(r)?;
            self.code_wait = r.u32()?;
            self.typist.load(r)?;
            self.unlooked = r.u32()?;
            Ok(())
        })?;
        self.set_rates();
        r.section(b"CRTC", |r| self.video.load(r))?;
        r.section(b"RX50", |r| self.disk.load_state(r))?;
        r.section(b"RD51", |r| match (r.bool()?, &mut self.hard_disk) {
            (true, Some(d)) => d.load_state(r),
            (false, None) => Ok(()),
            (true, None) => Err("it has a hard disk, and this machine has none".into()),
            (false, Some(_)) => Err("it has no hard disk, and this machine has one".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::drive_strip::DriveStrip;
    use crate::cpu::Cpu;
    use crate::dev::decmate_video::RowSize;

    const IN_PANEL: u8 = PANEL_BIT;

    fn machine(rom: Vec<u16>) -> DecmateII {
        let (_, rx) = std::sync::mpsc::channel();
        DecmateII::new(rom, ConsoleEndpoint::new(rx, Box::new(std::io::sink())))
    }

    fn bare() -> DecmateII {
        machine(vec![0; ROM_WORDS])
    }

    /// Whether a flag is up, which looking for clears.
    fn skips(m: &mut DecmateII, code: u16) -> bool {
        m.pdp8_iot(0o6001 | code << 3, 0, IN_PANEL).1
    }

    fn poll(m: &mut DecmateII, cycles: u32) -> (bool, bool) {
        let lines = m.poll_interrupts(cycles);
        (lines.irq, lines.nmi)
    }

    /// Steps until `done`, and no more than `most`.
    fn run(cpu: &mut Cpu8, m: &mut DecmateII, most: u32, mut done: impl FnMut(&Cpu8, &DecmateII) -> bool) {
        for _ in 0..most {
            if done(cpu, m) {
                return;
            }
            cpu.step(m);
        }
        let screen: Vec<_> = (0..24).map(|n| row(m, n)).collect();
        panic!("still going at {:o}, with {screen:?}", cpu.pc());
    }

    #[test]
    fn three_chips_make_a_rom() {
        let (mut first, mut second, mut low) = (vec![0u8; HALF], vec![0; HALF], vec![0; HALF]);
        // 0001 is 1234 and 4001 is 5671: the last four bits are 1100 and 1001
        first[1] = (0o1234 >> 4) as u8;
        second[1] = (0o5671 >> 4) as u8;
        low[1] = 0b1110_0001;
        let rom = DecmateII::assemble_rom([&first, &second, &low]).unwrap();
        assert_eq!((rom[1], rom[0o4001], rom.len()), (0o1234, 0o5671, ROM_WORDS));
        assert!(DecmateII::assemble_rom([&first, &second, &low[1..]]).is_err());
    }

    /// The rom is what field 0 of panel memory reads as at power on. A `WSR`
    /// moves the operands of indirect references at once, and the
    /// instructions and their pointers at the next jump.
    #[test]
    fn wsr_takes_the_rom_away() {
        let mut rom = vec![0; ROM_WORDS];
        rom[0o7777] = 0o5200; // JMP 7600
        rom[0o7600..0o7611].copy_from_slice(&[
            0o6276, // SPD: indirect references are to panel memory
            0o1211, // TAD 7611: 4000
            0o6246, // WSR: operands from memory
            0o1612, // TAD I 7612
            0o3613, // DCA I 7613
            0o7001, // IAC
            0o6246, // WSR: instructions too, and operands from the rom
            0o7001, // IAC, still here
            0o5200, // JMP 7600
        ]);
        rom[0o7611..0o7614].copy_from_slice(&[0o4000, 0o100, 0o101]);
        rom[0o100] = 0o1111;
        let mut m = machine(rom);
        let mut cpu = DecmateII::cpu();
        m.memory[PANEL + 0o100] = 0o2222;
        m.memory[PANEL + 0o7600] = 0o1214; // TAD 7614, a direct operand
        m.memory[PANEL + 0o7614] = 0o3333;
        cpu.reset(&mut m);
        let ac = |cpu: &Cpu8| cpu.registers().iter().find(|r| r.name == "AC").unwrap().value;
        run(&mut cpu, &mut m, 20, |cpu, _| cpu.pc() == 0o107604);
        assert_eq!(ac(&cpu), 0o2222, "through a pointer in the rom");
        run(&mut cpu, &mut m, 20, |cpu, _| cpu.pc() == 0o107610);
        assert_eq!((ac(&cpu), m.memory[PANEL + 0o101]), (1, 0o2222), "the rom goes on");
        assert!(m.map == Map { fetch_ram: false, operand_ram: false });
        cpu.step(&mut m);
        cpu.step(&mut m);
        assert_eq!(ac(&cpu), 0o3334, "and memory has it after the jump");
        assert!(m.map.fetch_ram);
        let sr = cpu.registers().iter().find(|r| r.name == "SR").unwrap().value;
        assert_eq!(sr, NO_OPTIONS as u32, "and is not what LAS reads");
        cpu.reset(&mut m);
        assert!(!m.map.fetch_ram, "a reset brings the rom back");
    }

    /// The debug port sees what a fetch would, and writes the memory under.
    #[test]
    fn a_look_at_the_rom_is_a_look_at_the_rom() {
        let mut m = machine(vec![0o1234; ROM_WORDS]);
        let at = PANEL as u32 * 2;
        m.poke8(at, 0o3).unwrap();
        assert_eq!((m.peek8(at), m.peek8(at + 1)), (Some(0o2), Some(0o234)));
        assert_eq!(m.memory[PANEL], 0o1400);
        m.map.fetch_ram = true;
        assert_eq!(m.peek8(at), Some(3));
        assert_eq!(m.peek8(4 * PANEL as u32), None);
    }

    #[test]
    fn every_device_is_a_flag() {
        let mut m = bare();
        for code in 0..0o64u16 {
            let known = FLAGS & bit(code) != 0;
            m.pdp8_iot(0o6000 | code << 3, 0, IN_PANEL);
            let asked = poll(&mut m, 0);
            assert_eq!(asked, (TO_MAIN & ENABLED & bit(code) != 0, TO_PANEL & bit(code) != 0), "{code:o}");
            m.pdp8_iot(0o6005 | code << 3, 0, IN_PANEL);
            assert_eq!(poll(&mut m, 0), (false, false), "{code:o} disabled");
            m.pdp8_iot(0o6005 | code << 3, 1, IN_PANEL);
            assert_eq!(poll(&mut m, 0), (TO_MAIN & bit(code) != 0, TO_PANEL & bit(code) != 0), "{code:o} enabled");
            assert_eq!((skips(&mut m, code), skips(&mut m, code)), (known, false), "{code:o}");
        }
        m.pdp8_iot(0o6130, 0, 0);
        m.pdp8_iot(CAF, 0, 0);
        assert!(!skips(&mut m, CLOCK));
        m.pdp8_iot(0o6130, 0, 0);
        assert_eq!(poll(&mut m, 0), (false, false), "and CAF disabled the clock");
    }

    /// The terminal's IOTs trap from main memory, but for its skips and
    /// enables, and are the flags' from panel memory. 6030 and 6040 set their
    /// flags from either, where a PDP-8/E's 6030 clears one.
    #[test]
    fn a_main_programs_terminal_is_the_panel_programs() {
        for ir in (0o6030..0o6050u16).filter(|ir| ir & 7 != 3 && ir & 7 != 7) {
            let mut m = bare();
            let traps = ![1, 5].contains(&(ir & 7));
            assert_eq!(m.pdp8_iot(ir, 0o123, 0), (0o123, false));
            assert_eq!(poll(&mut m, 0), (ir & 7 == 0, traps), "{ir:o}");
            assert_eq!(skips(&mut m, TTY_TRAP), traps, "{ir:o}");
            assert_eq!(skips(&mut m, ir >> 3 & 0o77), ir & 7 == 0, "{ir:o}");
            assert_eq!(m.pdp8_iot(ir, 0, IN_PANEL), (0, false));
            assert_eq!(poll(&mut m, 0), (ir & 7 == 0, false), "{ir:o}");
        }
        // and whole: KRS at main 0200 leaves its return in panel 0
        let mut m = bare();
        let mut cpu = DecmateII::cpu();
        cpu.reset(&mut m);
        m.map.fetch_ram = true;
        m.memory[PANEL + 0o7777] = 0o6003; // a skip that never does
        // KRS; PEX; JMP I 4 at panel 1, with 200 in 4
        m.memory[PANEL + 0o1..PANEL + 0o5].copy_from_slice(&[0o6034, 0o6004, 0o5404, 0o200]);
        m.memory[0o200] = 0o6034;
        run(&mut cpu, &mut m, 20, |cpu, _| cpu.pc() == 0o200);
        assert!(!skips(&mut m, TTY_TRAP), "the panel program's own does not trap");
        run(&mut cpu, &mut m, 3, |_, m| m.memory[PANEL] == 0o201);
    }

    fn with_hard_disk(mut m: DecmateII, disk: Vec<u8>) -> DecmateII {
        let image = DiskImage::in_memory("hard.img".into(), disk, false);
        m.hard_disk = Some(Rd51::new(image, CLOCK_HZ, m.lights()).unwrap());
        m
    }

    #[test]
    fn las_finds_no_options() {
        let mut m = bare();
        let mut cpu = DecmateII::cpu();
        m.rom[0o7777] = 0o7604;
        cpu.reset(&mut m);
        run(&mut cpu, &mut m, 3, |cpu, _| cpu.registers().iter().any(|r| r.name == "AC" && r.value == 0o16));
    }

    /// The hard disk's board answers if it is there, asks main memory for its
    /// interrupts, and does its self test again at a reset.
    #[test]
    fn the_hard_disk_is_an_option() {
        let mut m = bare();
        assert_eq!(m.pdp8_iot(0o6707, 0o7777, 0), (0o7777, false), "6707 finds none");
        let mut m = with_hard_disk(bare(), rd51::formatted());
        assert_eq!(m.pdp8_iot(0o6707, 0o7777, 0), (0, false));
        let done = |m: &mut DecmateII| m.pdp8_iot(0o6703, 0, 0).1;
        m.pdp8_iot(0o6705, 1, 0);
        assert_eq!(poll(&mut m, 1000), (false, false));
        assert_eq!(poll(&mut m, CLOCK_HZ as u32), (true, false));
        assert!(done(&mut m));
        assert_eq!(poll(&mut m, 0), (false, false));
        m.reset_devices();
        assert_eq!(poll(&mut m, 1000), (false, false));
        assert_eq!(poll(&mut m, CLOCK_HZ as u32), (false, false), "and the reset disabled it");
        assert!(done(&mut m));
        // it stays where it is
        assert!(m.change_disk(HARD_DISK_DRIVE, None).unwrap_err().contains("does not come out"));
        assert!(bare().change_disk(HARD_DISK_DRIVE, None).is_err());
    }

    /// A state with a hard disk is one for a machine with a hard disk.
    #[test]
    fn a_state_has_the_hard_disk_or_not_as_the_machine_has() {
        let state = |m: &DecmateII| {
            let mut w = Writer::new();
            m.save_state(&mut w).unwrap();
            w.into_bytes()
        };
        let mut disk = rd51::formatted();
        disk[100 * 512] = 0o123;
        let (without, with) = (bare(), with_hard_disk(bare(), disk));
        let mut other = with_hard_disk(bare(), rd51::formatted());
        other.load_state(&mut Reader::new(&state(&with))).unwrap();
        other.commit_loaded_disks();
        assert_eq!(other.hard_disk.as_ref().unwrap().image().contents().unwrap()[100 * 512], 0o123);
        assert!(state(&other) == state(&with));
        assert!(bare().load_state(&mut Reader::new(&state(&with))).unwrap_err().contains("has none"));
        assert!(other.load_state(&mut Reader::new(&state(&without))).unwrap_err().contains("has one"));
    }

    #[test]
    fn the_clock_ticks_a_hundred_times_a_second() {
        let mut m = bare();
        let ticks = (0..1000).filter(|_| {
            poll(&mut m, CLOCK_HZ as u32 / 1000);
            skips(&mut m, CLOCK)
        });
        assert_eq!(ticks.count(), 100);
    }

    /// A character is ten bits at the port's rate, and comes back as it goes
    /// out when the ports are looped.
    #[test]
    fn the_ports_loop_back_for_the_self_test() {
        for (out, input, set, baud) in [(PRINTER_OUT, PRINTER_IN, 0o17, 19200), (PRINTER_OUT, PRINTER_IN, 7, 1200), (KEYBOARD_OUT, KEYBOARD_IN, 0, 4800)] {
            let mut m = bare();
            m.pdp8_iot(0o6333, set, 0);
            let time = (CLOCK_HZ * 10 / baud) as u32;
            m.pdp8_iot(0o6126, 0o20, 0);
            assert_eq!(m.pdp8_iot(0o6004 | out << 3, 0o1245, 0), (0o1245, false));
            poll(&mut m, time - 1);
            assert!(!skips(&mut m, out), "at {baud}");
            poll(&mut m, 1);
            assert!(skips(&mut m, out) && skips(&mut m, input), "at {baud}");
            assert_eq!(m.pdp8_iot(0o6004 | input << 3, 0o7000, 0).0, 0o7245, "ORed");
            assert_eq!(m.pdp8_iot(0o6006 | input << 3, 0o7000, 0).0, 0o245, "loaded");
            assert_eq!(m.pdp8_iot(0o6002 | input << 3, 0o7000, 0).0, 0);
            m.pdp8_iot(0o6126, 0, 0);
            assert_eq!(m.pdp8_iot(0o6006 | out << 3, 0o1, 0).0, 0);
            poll(&mut m, time);
            assert!(skips(&mut m, out) && !skips(&mut m, input), "not looped");
        }
    }

    /// The keyboard answers a reset with four bytes and rings its bell, and
    /// takes neither for one if it is a command's parameter.
    #[test]
    fn the_keyboard_has_a_bell_and_a_reset() {
        let mut m = bare();
        let time = (CLOCK_HZ * 10 / KEYBOARD_BAUD) as u32;
        let send = |m: &mut DecmateII, byte| {
            m.pdp8_iot(0o6054, byte, IN_PANEL);
            poll(m, time);
        };
        send(&mut m, 0o247);
        assert_eq!(m.bell().rings(), 1);
        send(&mut m, 0o33);
        send(&mut m, 0o247);
        assert_eq!(m.bell().rings(), 1, "a parameter");
        send(&mut m, 0o375);
        let mut answer = Vec::new();
        for _ in 0..8 {
            poll(&mut m, time);
            if skips(&mut m, KEYBOARD_IN) {
                answer.push(m.pdp8_iot(0o6116, 0, IN_PANEL).0);
            }
        }
        assert_eq!(answer, [1, 0, 0, 0]);
    }

    /// The window's keys and typed text come to the port as key codes, no
    /// faster than the line, whatever `fast-io` does for the rest.
    #[test]
    fn keys_come_down_the_line() {
        let mut m = bare();
        m.set_fast_io();
        let time = (CLOCK_HZ * 10 / KEYBOARD_BAUD) as u32;
        let codes = |m: &mut DecmateII, polls: u32| {
            let mut got = Vec::new();
            for n in 0..polls {
                poll(m, 100);
                if skips(m, KEYBOARD_IN) {
                    got.push((n * 100, m.pdp8_iot(0o6116, 0, IN_PANEL).0));
                }
            }
            got
        };
        [Key::Down(0xae), Key::Down(0xc2), Key::Up(0xae)].iter().for_each(|k| m.keys().send(*k).unwrap());
        let got = codes(&mut m, 1000);
        assert_eq!(got.iter().map(|g| g.1).collect::<Vec<_>>(), [0xae, 0xc2, 0xb3]);
        assert!(got.windows(2).all(|g| (time - 100..time + 100).contains(&(g[1].0 - g[0].0))), "{got:?}");
        // the A is still down, and repeats when its half second is up
        assert_eq!(codes(&mut m, (CLOCK_HZ * 45 / 100 / 100) as u32), []);
        assert_eq!(codes(&mut m, (CLOCK_HZ / 10 / 100) as u32)[0].1, 0xc2);
        m.keys().send(Key::Up(0xc2)).unwrap();
        codes(&mut m, 1000);
        "b\r".bytes().for_each(|c| m.typist.push(c));
        assert_eq!(codes(&mut m, 10_000).iter().map(|g| g.1).collect::<Vec<_>>(), [0xd9, 0xbd]);
        // at half the clock, half as many cycles
        m.set_device_pacing_hz(CLOCK_HZ / 2);
        m.keys().send(Key::Down(0xc2)).unwrap();
        assert_eq!(codes(&mut m, (CLOCK_HZ * 26 / 100 / 100) as u32).len(), 2);
    }

    #[test]
    fn a_snapshot_has_the_whole_board() {
        let mut m = bare();
        for (ir, ac) in [(0o6246, 0o4001), (0o6333, 5), (0o6334, 0o101), (0o6054, 0o375), (0o6135, 1), (0o6126, 0o110)] {
            m.pdp8_iot(ir, ac, IN_PANEL);
        }
        poll(&mut m, 30_000);
        m.typist.push(b'x');
        m.keyboard.key(Key::Down(0xd9));
        m.keyboard.key(Key::Up(0xd9));
        poll(&mut m, 40);
        m.memory[PANEL + 5] = 0o4321;
        let save = |m: &DecmateII| {
            let mut w = Writer::new();
            m.save_state(&mut w).unwrap();
            w.into_bytes()
        };
        let saved = save(&m);
        let mut other = bare();
        other.load_state(&mut Reader::new(&saved)).unwrap();
        assert_eq!(save(&other), saved);
        assert!(other.map == m.map && other.map.operand_ram);
        assert_eq!((other.fetch_next, other.flags, other.enables), (Some(true), m.flags, m.enables));
        assert!(m.code_wait != 0 && m.unlooked != 0);
        assert_eq!((other.code_wait, other.unlooked), (m.code_wait, m.unlooked));
        for _ in 0..200 {
            assert_eq!(poll(&mut other, 7919), poll(&mut m, 7919));
        }
        assert_eq!(save(&other), save(&m), "and they go on alike");
    }

    #[test]
    fn a_disk_goes_in_through_the_bus() {
        let mut m = bare();
        let bytes: Vec<u8> = (0..crate::dev::rx50::IMAGE_BYTES).map(|n| (n >> 9) as u8).collect();
        m.change_disk(1, Some(DiskImage::in_memory("x".into(), bytes.clone(), false))).unwrap();
        assert!(m.change_disk(4, None).is_err());
        let path = std::env::temp_dir().join(format!("emu-decmate2-{}", std::process::id()));
        std::fs::remove_file(&path).ok();
        m.save_disk(1, &path).unwrap();
        assert!(std::fs::read(&path).unwrap() == bytes);
        assert!(m.save_disk(1, &path).is_err(), "never over a file");
        // the window hears why one will not go in, by its name alone
        let mut strip = DriveStrip::new(m.lights());
        let short = DiskImage::in_memory("/some/where/short.img".into(), vec![0; 3], false);
        assert!(m.change_disk(1, Some(short)).unwrap_err().starts_with("/some/where/short.img: 3 bytes"));
        strip.update(std::time::Instant::now());
        assert!(strip.notice().unwrap().starts_with("short.img: 3 bytes is not"));
        assert!(strip.describe(1).starts_with("Drive B: x "), "and the drive keeps what it had");
        std::fs::remove_file(&path).unwrap();
        let mut w = Writer::new();
        m.save_state(&mut w).unwrap();
        let mut other = bare();
        other.load_state(&mut Reader::new(&w.into_bytes())).unwrap();
        other.commit_loaded_disks();
        assert!(other.disk.disk_contents(1).unwrap() == bytes);
        m.change_disk(1, None).unwrap();
        assert!(m.save_disk(1, &path).is_err());

        // and its instructions reach it, at the pace the machine is told
        let done = |m: &mut DecmateII, cycles| {
            poll(m, cycles);
            m.pdp8_iot(0o6755, 0, 0).1
        };
        assert!(done(&mut other, CLOCK_HZ as u32));
        other.set_fast_io();
        for (ir, ac) in [(0o6751, 0o26), (0o6752, 5), (0o6752, 40)] {
            other.pdp8_iot(ir, ac, 0);
        }
        assert!(done(&mut other, CLOCK_HZ as u32 / 10_000) && !other.pdp8_iot(0o6754, 0, 0).1);
    }

    /// The machine with DEC's rom in it, and a row of its screen.
    fn real() -> (Cpu8, DecmateII) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let chips = ROMS.map(|f| std::fs::read(root.join(f)).unwrap());
        let mut m = machine(DecmateII::assemble_rom([&chips[0], &chips[1], &chips[2]]).unwrap());
        let mut cpu = DecmateII::cpu();
        cpu.reset(&mut m);
        (cpu, m)
    }

    fn row(m: &DecmateII, n: usize) -> (RowSize, String) {
        let frame = m.screen().frame();
        let Some(row) = frame.rows.get(n) else { return (RowSize::Normal, String::new()) };
        (row.size, row.cells.iter().map(|c| ((*c & 0o177) as u8).max(b' ') as char).collect())
    }

    /// The real rom, from power on: its self test passes, which takes the
    /// switch, the traps, the clock, the ports, the keyboard and the disk
    /// controller's silo, and it puts its name on the screen.
    #[test]
    #[ignore = "needs the DECmate II's boot rom from tools/fetch-roms.py"]
    fn pdp8_decmate_boot_rom_passes_its_self_test() {
        let (mut cpu, mut m) = real();
        run(&mut cpu, &mut m, 6_000_000, |_, m| m.bell().rings() == 1);
        run(&mut cpu, &mut m, 100_000, |_, m| !row(m, 10).1.trim().is_empty());
        assert_eq!((row(&m, 10).0, row(&m, 10).1.trim()), (RowSize::Top, "DECmate II"), "or the number of an error");
        assert_eq!((row(&m, 11).0, row(&m, 11).1.trim()), (RowSize::Bottom, "DECmate II"));
    }

    /// And with its system diskette: the rom loads DEC's terminal program
    /// into panel memory and OS/278 into main, which puts its title up
    /// through the one and waits in the other for a command. A `DIR`, typed
    /// with some mistakes, clears the screen, loads a program and reads the
    /// directory.
    #[test]
    #[ignore = "needs the DECmate II's rom and OS/278 from tools/fetch-roms.py"]
    fn pdp8_decmate_boots_os278() {
        let (mut cpu, mut m) = real();
        m.set_fast_io();
        let disk = Path::new(env!("CARGO_MANIFEST_DIR")).join(DEFAULT_DISK);
        m.change_disk(0, Some(DiskImage::open(disk).unwrap())).unwrap();
        const MONITOR_WAITS: u32 = 0o1207;
        let prompts = |m: &DecmateII, n: usize| row(m, n).1.trim_end() == "}";
        run(&mut cpu, &mut m, 12_000_000, |cpu, m| cpu.pc() == MONITOR_WAITS && prompts(m, 15));
        assert_eq!((row(&m, 12).0, row(&m, 12).1.trim()), (RowSize::Wide, "System Version 2.0"));
        // a mistake, and a character of each shift
        "di<>?\x7f\x7f\x7fRX".bytes().for_each(|c| m.typist.push(c));
        run(&mut cpu, &mut m, 3_000_000, |_, m| row(m, 15).1.trim_end() == "}diRX");
        // and by hand, the X held down
        let press = |m: &DecmateII, key| m.keys().send(Key::Down(key)).unwrap();
        let let_go = |m: &DecmateII, key| m.keys().send(Key::Up(key)).unwrap();
        press(&m, 0xc8);
        run(&mut cpu, &mut m, 3_000_000, |_, m| row(m, 15).1.trim_end() == "}diRXxxxx");
        let_go(&m, 0xc8);
        for (key, line) in [(0xbc, "}diRXxxx"), (0xbc, "}diRXxx"), (0xbc, "}diRXx"), (0xbc, "}diRX"), (0xbc, "}diR")] {
            press(&m, key);
            let_go(&m, key);
            run(&mut cpu, &mut m, 200_000, |_, m| row(m, 15).1.trim_end() == line);
        }
        press(&m, 0xbd);
        run(&mut cpu, &mut m, 8_000_000, |cpu, m| cpu.pc() == MONITOR_WAITS && prompts(m, 21));
        assert_eq!(row(&m, 1).1.trim(), "23-Jan-84");
        assert!(row(&m, 3).1.starts_with("ABSLDR.SV   6 23-Jan-84     CCL   .SV  29 23-Jan-84     DIRECT.SV   7 23-Jan-84"));
        assert_eq!(row(&m, 18).1.trim(), "100 Free blocks");
    }

    fn shows(m: &DecmateII, text: &str) -> bool {
        (0..24).any(|n| row(m, n).1.contains(text))
    }

    /// Run until `text` is on the screen, which is looked at now and then,
    /// being slow to read.
    fn until(cpu: &mut Cpu8, m: &mut DecmateII, most: u32, text: &str) {
        let mut steps = 0;
        run(cpu, m, most, |_, m| {
            steps += 1;
            steps % 50_000 == 0 && shows(m, text)
        });
    }

    /// DEC's word processor, which goes by the status word's RX50 bit, sets
    /// up a blank diskette for documents, and writes one and files it there.
    #[test]
    #[ignore = "needs the DECmate II's rom and the WPS System diskette from tools/fetch-roms.py"]
    fn pdp8_decmate_writes_a_document_with_wps() {
        let (mut cpu, mut m) = real();
        m.set_fast_io();
        let disk = Path::new(env!("CARGO_MANIFEST_DIR")).join("disks/decmate2-wps.td0");
        m.change_disk(0, Some(DiskImage::open(disk).unwrap())).unwrap();
        m.change_disk(1, Some(DiskImage::in_memory("blank".into(), vec![0; rx50::IMAGE_BYTES], false))).unwrap();
        for (wait, then) in [
            ("Please select the format", "B\r"),
            ("Please type the date", "06-25-87 09:25\r"),
            ("C = Create a new letter", "MC\r"),
            ("D = Initialize a document diskette", "D\r"),
            ("Type the drive number", "1\r"),
            ("Type a six character name", "PAPERS\r"),
            // done; Gold MENU
            ("   Press Gold MENU", "\x1bOPM"),
            ("C = Create a new letter", "C\r"),
            ("Type the name to be given", "HELLO\r"),
            ("Blocks used: 0", "Words that will not all go on one line are carried over to the next.\r"),
            // the last word, carried over; Gold FILE
            ("next.  ", "\x1bOPF"),
            ("C = Create a new letter", "I\r"),
        ] {
            until(&mut cpu, &mut m, 60_000_000, wait);
            then.bytes().for_each(|c| m.typist.push(c));
        }
        until(&mut cpu, &mut m, 60_000_000, "* 2     HELLO");
        assert!(shows(&m, "Name: PAPERS, No. of Docs: 2"));
    }

    /// DEC's System Test, on a machine with a hard disk: the memory extension,
    /// the clock against the processor's speed, the keyboard and printer
    /// ports, the diskettes and the hard disk, which it wants the mark of a
    /// boot block on.
    #[test]
    #[ignore = "needs the DECmate II's rom and the System Test Diskette from tools/fetch-roms.py"]
    fn pdp8_decmate_passes_decs_system_test() {
        let (mut cpu, m) = real();
        let mut hard_disk = rd51::formatted();
        hard_disk[..12].copy_from_slice(b"\x01\0R\0D\x005\x001\0\x02\0");
        let mut m = with_hard_disk(m, hard_disk);
        m.set_fast_io();
        let disk = Path::new(env!("CARGO_MANIFEST_DIR")).join("disks/decmate2-systest.td0");
        m.change_disk(0, Some(DiskImage::open(disk).unwrap())).unwrap();
        for wait in ["System Test Menu", "Press 'Do' to run the test"] {
            until(&mut cpu, &mut m, 20_000_000, wait);
            "\x1b[29~".bytes().for_each(|c| m.typist.push(c));
        }
        until(&mut cpu, &mut m, 200_000_000, "This test finds");
        let screen: Vec<String> = (0..24).map(|n| row(&m, n).1).collect();
        assert!(shows(&m, "finds nothing wrong with the system"), "{screen:#?}");
        for item in ["SYSTEM BOARD", "PRINTER INTERFACE", "DRIVE    0(A)", "HARD DISK BOARD SET", "HARD DISK DRIVE"] {
            assert!(screen.iter().any(|r| r.contains(item) && r.trim_end().ends_with("  OK")), "{item}: {screen:#?}");
        }
    }

    /// OS/278's `MOUNT`, which waits for the hard disk's board for as long as
    /// it takes, on a new disk: no volume is mounted.
    #[test]
    #[ignore = "needs the DECmate II's rom and OS/278 from tools/fetch-roms.py"]
    fn pdp8_decmate_asks_the_hard_disk_for_its_volumes() {
        let (_, m) = real();
        let mut m = with_hard_disk(m, rd51::formatted());
        let mut cpu = DecmateII::cpu();
        cpu.reset(&mut m);
        m.set_fast_io();
        let disk = Path::new(env!("CARGO_MANIFEST_DIR")).join(DEFAULT_DISK);
        m.change_disk(0, Some(DiskImage::open(disk).unwrap())).unwrap();
        run(&mut cpu, &mut m, 12_000_000, |_, m| row(m, 15).1.trim_end() == "}");
        "MOUNT/L\r".bytes().for_each(|c| m.typist.push(c));
        run(&mut cpu, &mut m, 8_000_000, |_, m| row(m, 18).1.trim_end() == "Mounted Volumes:" && row(m, 21).1.trim_end() == "}");
    }
}
