// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The DECmate II's hard disk: the RD51D controller, device 70, and one
//! Winchester drive.
//!
//! The controller knows about volumes. A directory on the disk names them, a
//! program mounts one on a device number, and from then on speaks of its
//! blocks; the controller looks after the directory and the geometry. A
//! command is a word by `RDSC` and then so many words in or out by `RDTD`,
//! each after a data request, until done. Blocks go by way of a buffer.
//!
//! The source is DEC's *Programming the DECMATE II for the RD51D Disk
//! Subsystem*, revision 1, March 1983, whose page numbers the comments cite.
//! What it leaves open: `6707`, which the boot rom has clearing the
//! accumulator; how a 12-bit word is two bytes of the buffer, low byte first
//! here as in the RX50's silo; and whether `GET ERROR` touches the error
//! flag, which here it does not.
//!
//! An image is the disk's sectors in order: by cylinder, head and sector. It
//! has nowhere to keep what `FORMAT` writes between them, so the order the
//! sectors are laid in and the marks on bad ones are not kept, and no block
//! is ever bad: the map of replacements is not looked at.

use crate::console::drive_strip::{self, Access, DriveLights};
use crate::console::DiskImage;
use crate::snapshot::{Reader, Writer};
use std::collections::VecDeque;

const BLOCK: usize = 512;
/// To a track.
const SECTORS: usize = 16;
/// Volumes come in this many blocks.
const UNIT: u32 = 16;

/// The control block and the directory's three (pp. 4 and 5).
const CONTROL_BLOCK: usize = 1;
const CONTROL_NAME: &[u8; 8] = b"DRIVEHDR";
const DIRECTORY: std::ops::Range<usize> = 13..16;
const DIRECTORY_NAME: &[u8; 12] = b"DIRECTORY   ";
const FIRST_ENTRY: usize = 32;
const ENTRY: usize = 24;
const ENTRIES: usize = 20;
/// The name of the volume before the first a user can have, and its blocks.
const FIRMWARE: (&[u8; 8], u32) = (b" Index  ", 64);
/// What an entry for free space has first in its name, and the blocks at the
/// end of the disk that are in none.
const FREE: u8 = 0xff;
const KEPT_BACK: u32 = 64;
/// What the boot rom looks for in block 0, by the word.
const BOOT_MARK: [u16; 6] = [0o1, 0o122, 0o104, 0o65, 0o61, 0o2];

/// An entry's flags, in its byte 16.
const FLAGS: usize = 16;
const ACTIVE: u8 = 0x10;
const STARTUP: u8 = 0x04;
const MODIFIED: u8 = 0x02;
/// And in the word that is that byte to a program.
const MAY_READ: u16 = 0x80;
const MAY_WRITE: u16 = 0x40;
const UNIT_1: u16 = 0x20;
/// `MOUNT VOLUME`'s: the startup volume, whatever its name.
const BY_STARTUP: u16 = 0x10;

const DEVICES: usize = 16;
/// The whole of the disk, and the first device for special mode alone.
const MASTER: usize = 8;

/// What `GET STATUS` has for the controller's program: the first the
/// document's commands are in.
const VERSION: u16 = 13;

/// Commands, less the bit for a buffer transfer by the byte.
const BY_BYTE: u16 = 0o100;
const COMMAND: u16 = 0o77;
const MOUNT_VOLUME: u16 = 0o0;
const SET_BLOCK: u16 = 0o1;
const FILL_BUFFER: u16 = 0o2;
const WRITE: u16 = 0o3;
const READ: u16 = 0o4;
const DISMOUNT_VOLUME: u16 = 0o5;
const UPDATE_VOLUME: u16 = 0o6;
const SPECIAL_MODE: u16 = 0o7;
const SELF_TEST: u16 = 0o11;
const RETRY_COUNT: u16 = 0o13;
const PHYSICAL_ADDRESS: u16 = 0o14;
const FORMAT_SEQUENCE: u16 = 0o15;
const RESTORE: u16 = 0o16;
const FORMAT: u16 = 0o17;
const NORMAL_MODE: u16 = 0o20;
const TEST_ERROR: u16 = 0o21;
const EMPTY_BUFFER: u16 = 0o25;
const GET_STATUS: u16 = 0o26;
const GET_ERROR: u16 = 0o27;
const GET_VOLUME: u16 = 0o30;
const READ_DIRECTORIES: u16 = 0o33;

/// Error codes (p. 11).
const NO_CYLINDER: u16 = 0o1;
const NO_BLOCK: u16 = 0o2;
const BAD_DATA: u16 = 0o5;
const WRITE_FAULT: u16 = 0o10;
const NO_COMMAND: u16 = 0o11;
const NO_HEAD: u16 = 0o16;
const NO_UNIT: u16 = 0o20;
const NO_VOLUME: u16 = 0o23;
const NOT_MOUNTED: u16 = 0o24;
const DENIED: u16 = 0o25;
const NOT_SPECIAL: u16 = 0o26;
const BAD_FORMAT: u16 = 0o30;
const BAD_DIRECTORY: u16 = 0o34;
const BAD_CONTROL_BLOCK: u16 = 0o35;

/// Cylinders and heads.
type Geometry = (usize, usize);

/// The drives an image with no control block yet can be told by its size:
/// the RD50, RD51, RD31, RD52 and RD53.
const DRIVES: [Geometry; 5] = [(153, 4), (306, 4), (615, 4), (512, 8), (1024, 8)];
/// The RD51, ten megabytes.
const NEW: Geometry = DRIVES[1];

fn bytes_of((cylinders, heads): Geometry) -> usize {
    cylinders * heads * SECTORS * BLOCK
}

/// What a control block says the drive has, if it is one.
fn geometry_in(block: &[u8]) -> Option<Geometry> {
    let found = (u16::from_le_bytes([block[32], block[33]]) as usize, block[34] as usize);
    (block.starts_with(CONTROL_NAME) && found.0 != 0 && (1..=8).contains(&found.1)).then_some(found)
}

/// A disk as DEC's System Test Diskette formats one, less DEC's programs: the
/// control block, and a directory with the firmware's volume, empty here, and
/// the space after it. With no boot block the rom goes on to the diskettes.
pub fn formatted() -> Vec<u8> {
    let mut disk = vec![0; bytes_of(NEW)];
    let control = &mut disk[CONTROL_BLOCK * BLOCK..][..BLOCK];
    control[..8].copy_from_slice(CONTROL_NAME);
    control[8..32].fill(b' ');
    control[32..34].copy_from_slice(&(NEW.0 as u16).to_le_bytes());
    control[34] = NEW.1 as u8;
    // the map of bad blocks: none, and their replacements, head 3's sectors
    for (sector, bad) in control[64..192].as_chunks_mut::<8>().0.iter_mut().enumerate() {
        (bad[6], bad[7]) = (3, sector as u8);
    }
    for block in DIRECTORY {
        disk[block * BLOCK..][..FIRST_ENTRY].fill(b' ');
        disk[block * BLOCK..][..12].copy_from_slice(DIRECTORY_NAME);
    }
    let entries = &mut disk[DIRECTORY.start * BLOCK + FIRST_ENTRY..][..2 * ENTRY];
    entries[..8].copy_from_slice(FIRMWARE.0);
    entries[14] = (FIRMWARE.1 / UNIT) as u8;
    entries[FLAGS] = ACTIVE;
    let free = (NEW.0 * NEW.1 * SECTORS) as u32 - FIRMWARE.1 - KEPT_BACK;
    entries[ENTRY] = FREE;
    entries[ENTRY + 12] = (FIRMWARE.1 / UNIT) as u8;
    entries[ENTRY + 14..][..2].copy_from_slice(&((free / UNIT) as u16).to_le_bytes());
    disk
}

/// A volume on a device.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Mounted {
    entry: [u8; ENTRY],
    /// Its place in the directory; the master volume has none.
    place: Option<u16>,
    /// `MAY_READ` and `MAY_WRITE`.
    access: u8,
}

impl Mounted {
    fn first(&self) -> u32 {
        u16::from_le_bytes([self.entry[12], self.entry[13]]) as u32 * UNIT
    }

    fn blocks(&self) -> u32 {
        u16::from_le_bytes([self.entry[14], self.entry[15]]) as u32 * UNIT
    }
}

/// What the next read or write is of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Address {
    Nowhere,
    Block { device: u8, block: u32 },
    Physical { unit: u8, cylinder: u16, head: u8, sector: u8 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    /// Carrying a command out, for so many cycles more.
    Busy(u32),
    /// So many words of it still to come from the program.
    Out(u16),
    /// Words of it for the program, which are in `words`.
    In,
}

pub struct Rd51 {
    drive: DiskImage,
    /// The drive's own, and what its control block had at the last self test.
    physical: Geometry,
    geometry: Option<Geometry>,
    state: State,
    command: u16,
    words: VecDeque<u16>,
    buffer: [u8; BLOCK],
    devices: [Option<Mounted>; DEVICES],
    /// The device of the last `SET BLOCK`, or `MOUNT VOLUME`.
    device: u8,
    address: Address,
    /// Where the heads are, and the head and sector last used.
    at: (u16, u8, u8),
    special: bool,
    sequence: Option<[u8; SECTORS]>,
    error_code: u16,
    /// The flags, which their skips clear.
    done: bool,
    request: bool,
    error: bool,
    enabled: bool,
    hz: u64,
    fast_io: bool,
    /// The disk a snapshot being loaded brought, until the load is known good.
    loaded: Option<(DiskImage, Geometry)>,
    /// What the window shows of the drive.
    lights: DriveLights,
}

/// What the drive has, from its control block if that fits the image's size.
fn physical_of(image: &mut DiskImage) -> Result<Geometry, String> {
    let named = |e: String| format!("{}: {e}", image.path.display());
    let size = image.size().map_err(|e| named(e.to_string()))? as usize;
    let mut block = [0; BLOCK];
    let control = image.read_at((CONTROL_BLOCK * BLOCK) as u64, &mut block).ok().and_then(|_| geometry_in(&block));
    let fits = |g: &Geometry| bytes_of(*g) == size;
    let found = control.filter(fits).or_else(|| DRIVES.into_iter().find(fits));
    found.ok_or_else(|| format!("{}: {size} bytes is no DECmate hard disk; a new one is {}", image.path.display(), bytes_of(NEW)))
}

impl Rd51 {
    /// The controller with this in its drive, which `lights` will show.
    pub fn new(mut drive: DiskImage, hz: u64, lights: DriveLights) -> Result<Self, String> {
        let physical = physical_of(&mut drive)?;
        let mut rd = Rd51 {
            drive,
            physical,
            geometry: None,
            state: State::Idle,
            command: 0,
            words: VecDeque::new(),
            buffer: [0; BLOCK],
            devices: [None; DEVICES],
            device: 0,
            address: Address::Nowhere,
            at: (0, 0, 0),
            special: false,
            sequence: None,
            error_code: 0,
            done: false,
            request: false,
            error: false,
            enabled: false,
            hz,
            fast_io: false,
            loaded: None,
            lights,
        };
        rd.show();
        rd.power_on();
        Ok(rd)
    }

    pub fn set_pacing_hz(&mut self, hz: u64) {
        self.hz = hz;
    }

    pub fn set_fast_io(&mut self) {
        self.fast_io = true;
        self.power_on();
    }

    pub fn image(&self) -> &DiskImage {
        &self.drive
    }

    /// Have the window show what is in the drive.
    fn show(&self) {
        self.lights.show(drive_strip::HARD_DISK, Some(&self.drive));
    }

    /// The disk has been written out to a file.
    pub fn mark_saved(&self) {
        self.drive.mark_saved();
        self.show();
    }

    /// Light the drive if the command under way is one that uses it.
    fn light(&self) {
        let access = match self.command & COMMAND {
            _ if !matches!(self.state, State::Busy(_)) => None,
            READ | MOUNT_VOLUME | READ_DIRECTORIES | RESTORE | SELF_TEST => Some(Access::Read),
            WRITE | FORMAT | UPDATE_VOLUME => Some(Access::Write),
            _ => None,
        };
        match access {
            Some(access) => {
                let cylinder = match self.command & COMMAND {
                    READ | WRITE | FORMAT => self.address().map_or(self.at.0, |to| to.0),
                    // the directory's, and home
                    _ => 0,
                };
                self.lights.begin(drive_strip::HARD_DISK, access, cylinder);
            }
            None => self.lights.end(drive_strip::HARD_DISK),
        }
    }

    /// Whether there is something on the disk for the boot rom to start.
    pub fn boots(&mut self) -> bool {
        let mut block = [0; BLOCK];
        self.drive.read_at(0, &mut block).is_ok()
            && BOOT_MARK.iter().zip(block.chunks(2)).all(|(m, b)| m.to_le_bytes() == b)
    }

    /// The self test, by itself. A `CAF` does none of this (p. 6).
    pub fn power_on(&mut self) {
        (self.done, self.request, self.error, self.enabled) = (false, false, false, false);
        self.words.clear();
        self.sequence = None;
        self.command = SELF_TEST;
        self.start();
    }

    /// `cycles` have passed. Whether it wants an interrupt.
    pub fn poll(&mut self, cycles: u32) -> bool {
        if let State::Busy(left) = &mut self.state {
            if *left > cycles {
                *left -= cycles;
            } else {
                let saved = !self.drive.is_unsaved();
                self.carry_out();
                self.light();
                if saved && self.drive.is_unsaved() {
                    self.show();
                }
            }
        }
        self.done && self.enabled
    }

    /// An IOT by its low digit: the accumulator after, and whether to skip.
    pub fn iot(&mut self, function: u16, ac: u16) -> (u16, bool) {
        match function {
            1 => (0, std::mem::take(&mut self.request)),
            2 => {
                if self.state == State::Idle {
                    self.command = ac;
                    self.done = false;
                    self.start();
                }
                (0, false)
            }
            3 => (0, std::mem::take(&mut self.done)),
            4 => (self.transfer(ac), false),
            5 => {
                self.enabled = ac & 1 != 0;
                (0, false)
            }
            6 => (0, std::mem::take(&mut self.error)),
            7 => (0, false),
            _ => (ac, false),
        }
    }

    /// How many words come with the command.
    fn wanted(&self) -> u16 {
        match self.command & COMMAND {
            MOUNT_VOLUME => 9,
            SET_BLOCK => 3,
            FILL_BUFFER if self.command & BY_BYTE != 0 => 512,
            FILL_BUFFER => 256,
            DISMOUNT_VOLUME | RETRY_COUNT => 1,
            UPDATE_VOLUME => 25,
            PHYSICAL_ADDRESS => 4,
            FORMAT_SEQUENCE => 16,
            _ => 0,
        }
    }

    /// A command in: ask for what comes with it, or get on with it.
    fn start(&mut self) {
        self.words.clear();
        if self.wanted() != 0 {
            self.state = State::Out(self.wanted());
            self.request = true;
        } else {
            self.state = State::Busy(self.duration());
        }
        self.light();
    }

    /// `RDTD`, whichever way the command goes. The accumulator after.
    fn transfer(&mut self, ac: u16) -> u16 {
        match self.state {
            State::Out(wanted) => {
                self.words.push_back(ac);
                if wanted > 1 {
                    self.state = State::Out(wanted - 1);
                    self.request = true;
                } else {
                    self.state = State::Busy(self.duration());
                    self.light();
                }
                0
            }
            State::In => {
                let word = self.words.pop_front().unwrap_or(0);
                if self.words.is_empty() {
                    self.finish();
                } else {
                    self.request = true;
                }
                word
            }
            _ => 0,
        }
    }

    /// How long the command takes, in cycles, now that it is all here.
    ///
    /// The seek is the ST-412's, 3 ms to the next track and 85 on average, and
    /// a sector is on average half a turn of 60 a second away.
    fn duration(&self) -> u32 {
        const COMMAND_US: u64 = 200;
        const TURN_US: u64 = 16_667;
        let to = match self.address() {
            Ok((cylinder, ..)) => cylinder,
            _ => self.at.0,
        };
        let seek = |to: u16| match to.abs_diff(self.at.0) as u64 {
            0 => 0,
            tracks => 3000 + 800 * tracks,
        };
        let microseconds = match self.command & COMMAND {
            _ if self.fast_io => COMMAND_US,
            READ | WRITE => seek(to) + TURN_US / 2 + TURN_US / SECTORS as u64,
            FORMAT => seek(to) + 2 * TURN_US,
            MOUNT_VOLUME | UPDATE_VOLUME | READ_DIRECTORIES => seek(0) + TURN_US,
            RESTORE => seek(0),
            SELF_TEST => 1_000_000,
            _ => COMMAND_US,
        };
        (self.hz * microseconds / 1_000_000) as u32
    }

    /// The command itself, at the end of its time.
    fn carry_out(&mut self) {
        let command = self.command & COMMAND;
        let result = match command {
            MOUNT_VOLUME => self.mount(),
            SET_BLOCK => self.set_block(),
            FILL_BUFFER => {
                self.fill();
                Ok(())
            }
            WRITE => self.write(),
            READ => self.read(),
            DISMOUNT_VOLUME => self.device_for(self.words[0]).map(|device| {
                self.devices[device] = None;
                self.address = Address::Nowhere;
            }),
            UPDATE_VOLUME => self.update(),
            SPECIAL_MODE | NORMAL_MODE => {
                self.special = command == SPECIAL_MODE;
                Ok(())
            }
            SELF_TEST => self.self_test(),
            // nothing here is worth trying again
            RETRY_COUNT => Ok(()),
            PHYSICAL_ADDRESS if self.special => {
                let w = &self.words;
                self.address =
                    Address::Physical { unit: (w[0] & 1) as u8, cylinder: w[1], head: (w[2] & 7) as u8, sector: (w[3] & 0xf) as u8 };
                Ok(())
            }
            FORMAT_SEQUENCE => {
                self.sequence = Some(std::array::from_fn(|n| self.words[n] as u8));
                Ok(())
            }
            RESTORE if self.special => {
                self.at.0 = 0;
                Ok(())
            }
            FORMAT if self.special => self.format(),
            PHYSICAL_ADDRESS | RESTORE | FORMAT => Err(NOT_SPECIAL),
            TEST_ERROR => match self.error_code {
                0 => Ok(()),
                code => Err(code),
            },
            EMPTY_BUFFER => {
                self.words = match self.command & BY_BYTE {
                    0 => self.buffer.chunks(2).map(|b| b[0] as u16 | (b[1] as u16 & 0xf) << 8).collect(),
                    _ => self.buffer.iter().map(|b| *b as u16).collect(),
                };
                return self.give();
            }
            GET_STATUS => {
                let (cylinder, head, sector) = self.at;
                let home = if cylinder == 0 { 0x40 } else { 0 };
                // ready, the seek over, and unit 0 answering
                self.words = [home | 0x15, cylinder, head as u16, sector as u16, VERSION].into();
                return self.give();
            }
            GET_ERROR => {
                self.words = [self.error_code].into();
                return self.give();
            }
            GET_VOLUME => {
                let entry = self.devices[self.device as usize].map(|m| {
                    let flags = m.access | m.entry[FLAGS] & (ACTIVE | STARTUP | MODIFIED);
                    words_of(&m.entry, flags | ACTIVE)
                });
                self.words = entry.unwrap_or([0; ENTRY]).into();
                return self.give();
            }
            READ_DIRECTORIES => match self.directories() {
                Ok(words) if !words.is_empty() => {
                    self.words = words;
                    return self.give();
                }
                result => result.map(drop),
            },
            _ => Err(NO_COMMAND),
        };
        self.error_code = result.err().unwrap_or(0);
        self.error = self.error_code != 0;
        self.finish();
    }

    /// What is in `words` is for the program.
    fn give(&mut self) {
        // these leave the last command's error to be asked for
        if !matches!(self.command & COMMAND, GET_ERROR) {
            (self.error, self.error_code) = (false, 0);
        }
        self.state = State::In;
        self.request = true;
    }

    fn finish(&mut self) {
        self.words.clear();
        self.state = State::Idle;
        self.done = true;
    }

    fn self_test(&mut self) -> Result<(), u16> {
        self.devices = [None; DEVICES];
        (self.device, self.address, self.special) = (0, Address::Nowhere, false);
        self.geometry = None;
        self.read_block(CONTROL_BLOCK)?;
        self.at = (0, 0, CONTROL_BLOCK as u8);
        self.geometry = geometry_in(&self.buffer);
        // the whole disk is there either way, for a program to put it right
        let (cylinders, heads) = self.geometry.unwrap_or(self.physical);
        let mut entry = [0; ENTRY];
        entry[14..16].copy_from_slice(&((cylinders * heads * SECTORS / UNIT as usize) as u16).to_le_bytes());
        self.devices[MASTER] = Some(Mounted { entry, place: None, access: (MAY_READ | MAY_WRITE) as u8 });
        self.geometry.map(drop).ok_or(BAD_CONTROL_BLOCK)
    }

    /// The device a word names, if this mode may have it.
    fn device_for(&self, word: u16) -> Result<usize, u16> {
        let device = word as usize % DEVICES;
        if device < MASTER || self.special { Ok(device) } else { Err(NOT_SPECIAL) }
    }

    /// The directory's entries that are in use, and their places in it. The
    /// buffer is lost to it.
    fn entries(&mut self) -> Result<Vec<(u16, [u8; ENTRY])>, u16> {
        let mut found = Vec::new();
        for (n, block) in DIRECTORY.enumerate() {
            self.read_block(block)?;
            if !self.buffer.starts_with(DIRECTORY_NAME) {
                return Err(BAD_DIRECTORY);
            }
            for (k, entry) in self.buffer[FIRST_ENTRY..].as_chunks::<ENTRY>().0.iter().enumerate() {
                if entry[FLAGS] & ACTIVE != 0 {
                    found.push(((n * ENTRIES + k) as u16, *entry));
                }
            }
        }
        self.at = (0, 0, DIRECTORY.end as u8 - 1);
        Ok(found)
    }

    fn directories(&mut self) -> Result<VecDeque<u16>, u16> {
        let entries = self.entries()?;
        Ok(entries.iter().flat_map(|(_, e)| words_of(e, e[FLAGS] & (ACTIVE | STARTUP | MODIFIED))).collect())
    }

    fn mount(&mut self) -> Result<(), u16> {
        let how = self.words[0];
        let name: Vec<u8> = self.words.iter().skip(1).map(|w| *w as u8).collect();
        let device = self.device_for(how)?;
        if how & UNIT_1 != 0 {
            return Err(NO_UNIT);
        }
        let wanted = |e: &[u8; ENTRY]| if how & BY_STARTUP != 0 { e[FLAGS] & STARTUP != 0 } else { e[..8] == name };
        let (place, entry) = self.entries()?.into_iter().find(|(_, e)| wanted(e)).ok_or(NO_VOLUME)?;
        let access = (how & (MAY_READ | MAY_WRITE)) as u8;
        self.devices[device] = Some(Mounted { entry, place: Some(place), access });
        self.device = device as u8;
        self.address = Address::Block { device: device as u8, block: 0 };
        Ok(())
    }

    fn set_block(&mut self) -> Result<(), u16> {
        let device = self.device_for(self.words[0])?;
        let block = self.words[1] as u32 | (self.words[2] as u32 & 0xff) << 12;
        let volume = self.devices[device].ok_or(NOT_MOUNTED)?;
        if block >= volume.blocks() {
            return Err(NO_BLOCK);
        }
        self.device = device as u8;
        self.address = Address::Block { device: device as u8, block };
        Ok(())
    }

    /// All of a volume's entry but where it is.
    fn update(&mut self) -> Result<(), u16> {
        let device = self.device_for(self.words[0])?;
        let mut volume = self.devices[device].ok_or(NOT_MOUNTED)?;
        let new: Vec<u8> = self.words.iter().skip(1).map(|w| *w as u8).collect();
        volume.entry[..12].copy_from_slice(&new[..12]);
        volume.entry[FLAGS] = ACTIVE | new[FLAGS] & (STARTUP | MODIFIED);
        volume.entry[FLAGS + 1..].copy_from_slice(&new[FLAGS + 1..]);
        volume.access = new[FLAGS] & (MAY_READ | MAY_WRITE) as u8;
        self.write_entry(&volume)?;
        self.devices[device] = Some(volume);
        Ok(())
    }

    /// A volume's entry onto the disk. The buffer is lost to it.
    fn write_entry(&mut self, volume: &Mounted) -> Result<(), u16> {
        let Some(place) = volume.place else {
            return Ok(());
        };
        let block = DIRECTORY.start + place as usize / ENTRIES;
        self.read_block(block)?;
        self.buffer[FIRST_ENTRY + place as usize % ENTRIES * ENTRY..][..ENTRY].copy_from_slice(&volume.entry);
        self.write_block(block)
    }

    /// Where the next read or write is, as cylinder, head and sector.
    fn address(&self) -> Result<(u16, u8, u8), u16> {
        let (_, heads) = self.geometry.unwrap_or(self.physical);
        match self.address {
            Address::Nowhere => Err(NOT_MOUNTED),
            Address::Physical { unit: 1.., .. } => Err(NO_UNIT),
            Address::Physical { cylinder, head, sector, .. } => Ok((cylinder, head, sector)),
            Address::Block { device, block } => {
                let first = self.devices[device as usize].ok_or(NOT_MOUNTED)?.first();
                let at = (first + block) as usize;
                let cylinder = (at / SECTORS / heads).min(u16::MAX as usize);
                Ok((cylinder as u16, (at / SECTORS % heads) as u8, (at % SECTORS) as u8))
            }
        }
    }

    /// The same as a block of the drive's, the heads being sent there.
    fn seek(&mut self) -> Result<usize, u16> {
        let (cylinder, head, sector) = self.address()?;
        let (cylinders, heads) = self.physical;
        if cylinder as usize >= cylinders {
            return Err(NO_CYLINDER);
        }
        if head as usize >= heads {
            return Err(NO_HEAD);
        }
        self.at = (cylinder, head, sector);
        Ok((cylinder as usize * heads + head as usize) * SECTORS + sector as usize)
    }

    /// Whether the volume of the address was mounted for this.
    fn allowed(&self, access: u16) -> Result<(), u16> {
        let Address::Block { device, .. } = self.address else {
            return Ok(());
        };
        let volume = self.devices[device as usize].ok_or(NOT_MOUNTED)?;
        if volume.access & access as u8 != 0 { Ok(()) } else { Err(DENIED) }
    }

    fn read(&mut self) -> Result<(), u16> {
        self.allowed(MAY_READ)?;
        let block = self.seek()?;
        self.read_block(block)
    }

    fn write(&mut self) -> Result<(), u16> {
        self.allowed(MAY_WRITE)?;
        let block = self.seek()?;
        self.write_block(block)?;
        // the first since it was backed up says so in the directory (p. 19)
        if let Address::Block { device, .. } = self.address {
            let device = device as usize;
            if let Some(mut volume) = self.devices[device].filter(|v| v.place.is_some() && v.entry[FLAGS] & MODIFIED == 0) {
                volume.entry[FLAGS] |= MODIFIED;
                self.devices[device] = Some(volume);
                let written = self.buffer;
                self.write_entry(&volume)?;
                self.buffer = written;
            }
        }
        Ok(())
    }

    /// A track of blank sectors.
    fn format(&mut self) -> Result<(), u16> {
        // each sector once, a bad one in place of its number
        let mut seen = [false; SECTORS];
        for n in self.sequence.ok_or(BAD_FORMAT)?.into_iter().filter(|n| *n != 0xff) {
            let seen = seen.get_mut(n as usize).ok_or(BAD_FORMAT)?;
            if std::mem::replace(seen, true) {
                return Err(BAD_FORMAT);
            }
        }
        let first = self.seek()? / SECTORS * SECTORS;
        self.drive.write_at((first * BLOCK) as u64, &[0; SECTORS * BLOCK]).map_err(|_| WRITE_FAULT)
    }

    fn fill(&mut self) {
        if self.command & BY_BYTE != 0 {
            self.buffer.iter_mut().zip(&self.words).for_each(|(b, w)| *b = *w as u8);
        } else {
            for (b, w) in self.buffer.chunks_mut(2).zip(&self.words) {
                b.copy_from_slice(&(w & 0xfff).to_le_bytes());
            }
        }
    }

    fn read_block(&mut self, block: usize) -> Result<(), u16> {
        self.drive.read_at((block * BLOCK) as u64, &mut self.buffer).map_err(|_| BAD_DATA)
    }

    fn write_block(&mut self, block: usize) -> Result<(), u16> {
        if self.drive.write_protected {
            return Err(WRITE_FAULT);
        }
        self.drive.write_at((block * BLOCK) as u64, &self.buffer).map_err(|_| WRITE_FAULT)
    }

    pub fn save(&self, w: &mut Writer) -> Result<(), String> {
        let Rd51 {
            drive,
            physical: _the_images,
            geometry,
            state,
            command,
            words,
            buffer,
            devices,
            device,
            address,
            at,
            special,
            sequence,
            error_code,
            done,
            request,
            error,
            enabled,
            hz: _the_clocks,
            fast_io: _the_command_lines,
            loaded: _mid_load,
            lights: _the_windows,
        } = self;
        let contents = drive.contents().map_err(|e| format!("{}: {e}", drive.path.display()))?;
        w.str(&drive.path.display().to_string());
        w.bool(drive.write_protected);
        w.bytes(&contents);
        w.opt(geometry, |w, (cylinders, heads)| {
            w.u16(*cylinders as u16);
            w.u8(*heads as u8);
        });
        let (kind, left) = match *state {
            State::Idle => (0, 0),
            State::Busy(cycles) => (1, cycles),
            State::Out(wanted) => (2, wanted as u32),
            State::In => (3, 0),
        };
        w.u8(kind);
        w.u32(left);
        w.u16(*command);
        w.u16(words.len() as u16);
        words.iter().for_each(|word| w.u16(*word));
        w.bytes(buffer);
        for volume in devices {
            w.opt(volume, |w, Mounted { entry, place, access }| {
                w.bytes(entry);
                w.opt(place, |w, place| w.u16(*place));
                w.u8(*access);
            });
        }
        w.u8(*device);
        let (kind, a, b, c, d) = match *address {
            Address::Nowhere => (0, 0, 0, 0, 0),
            Address::Block { device, block } => (1, block, device, 0, 0),
            Address::Physical { unit, cylinder, head, sector } => (2, cylinder as u32, unit, head, sector),
        };
        w.u8(kind);
        w.u32(a);
        [b, c, d].into_iter().for_each(|v| w.u8(v));
        w.u16(at.0);
        w.u8(at.1);
        w.u8(at.2);
        w.opt(sequence, |w, s| w.bytes(s));
        w.u16(*error_code);
        for flag in [special, done, request, error, enabled] {
            w.bool(*flag);
        }
        Ok(())
    }

    pub fn load_state(&mut self, r: &mut Reader) -> Result<(), String> {
        let path = std::path::PathBuf::from(r.str()?);
        let write_protected = r.bool()?;
        let mut drive = DiskImage::in_memory(path, r.bytes()?.to_vec(), write_protected);
        let physical = physical_of(&mut drive)?;
        self.loaded = (!r.keeps_disks()).then_some((drive, physical));
        self.geometry = r.opt(|r| Ok((r.u16()? as usize, r.u8()?.clamp(1, 8) as usize)))?;
        let (kind, left) = (r.u8()?, r.u32()?);
        self.command = r.u16()?;
        self.words = (0..r.u16()?).map(|_| r.u16()).collect::<Result<_, _>>()?;
        self.state = match kind {
            0 => State::Idle,
            1 if self.words.len() == self.wanted() as usize => State::Busy(left),
            2 if left != 0 && self.words.len() + left as usize == self.wanted() as usize => State::Out(left as u16),
            3 => State::In,
            _ => return Err(format!("an RD51 controller in state {kind}, {left}")),
        };
        r.bytes_into(&mut self.buffer)?;
        for volume in &mut self.devices {
            *volume = r.opt(|r| {
                let mut entry = [0; ENTRY];
                r.bytes_into(&mut entry)?;
                let place = r.opt(|r| r.u16())?;
                if place.is_some_and(|p| p as usize >= DIRECTORY.len() * ENTRIES) {
                    return Err("a volume off the end of the hard disk's directory".to_string());
                }
                Ok(Mounted { entry, place, access: r.u8()? })
            })?;
        }
        self.device = r.u8()? % DEVICES as u8;
        let (kind, a, b, c, d) = (r.u8()?, r.u32()?, r.u8()?, r.u8()?, r.u8()?);
        self.address = match kind {
            0 => Address::Nowhere,
            1 => Address::Block { device: b % DEVICES as u8, block: a & 0xf_ffff },
            2 => Address::Physical { unit: b, cylinder: a as u16, head: c, sector: d & 0xf },
            k => return Err(format!("an RD51 address of kind {k}")),
        };
        self.at = (r.u16()?, r.u8()?, r.u8()?);
        self.sequence = r.opt(|r| {
            let mut sequence = [0; SECTORS];
            r.bytes_into(&mut sequence)?;
            Ok(sequence)
        })?;
        self.error_code = r.u16()?;
        for flag in [&mut self.special, &mut self.done, &mut self.request, &mut self.error, &mut self.enabled] {
            *flag = r.bool()?;
        }
        self.light();
        Ok(())
    }

    /// Put in the drive the disk the last load read, if it was not a
    /// rollback's.
    pub fn commit_loaded(&mut self) {
        if let Some((drive, physical)) = self.loaded.take() {
            (self.drive, self.physical) = (drive, physical);
            self.show();
        }
    }
}

/// An entry as a program has it, a byte to a word, with these for its flags.
fn words_of(entry: &[u8; ENTRY], flags: u8) -> [u16; ENTRY] {
    std::array::from_fn(|n| if n == FLAGS { flags } else { entry[n] } as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RDSR: u16 = 1;
    const RDSC: u16 = 2;
    const RDSD: u16 = 3;
    const RDTD: u16 = 4;
    const RDWE: u16 = 5;
    const RDSE: u16 = 6;
    const HZ: u64 = 1_000_000;

    fn skips(rd: &mut Rd51, function: u16) -> bool {
        let (ac, skip) = rd.iot(function, 0o7777);
        assert_eq!(ac, 0, "they all clear the accumulator");
        skip
    }

    fn with(disk: Vec<u8>) -> Rd51 {
        Rd51::new(DiskImage::in_memory("test".into(), disk, false), HZ, DriveLights::default()).unwrap()
    }

    /// A command as a program gives one, to its end: what came, or the error.
    fn tell(rd: &mut Rd51, command: u16, out: &[u16]) -> Result<Vec<u16>, u16> {
        let mut out = out.iter();
        let mut came = Vec::new();
        assert_eq!(rd.iot(RDSC, command), (0, false));
        for _ in 0..200_000 {
            if skips(rd, RDSR) {
                match (rd.state, out.next()) {
                    (State::Out(_), word) => assert_eq!(rd.iot(RDTD, *word.expect("too many asked for")), (0, false)),
                    (_, None) => came.push(rd.iot(RDTD, 0o7777).0),
                    _ => panic!("not all asked for"),
                }
            } else if skips(rd, RDSD) {
                assert_eq!(out.next(), None);
                return if skips(rd, RDSE) { Err(rd.error_code) } else { Ok(came) };
            } else {
                rd.poll(100);
            }
        }
        panic!("{command:o} never ends");
    }

    fn ready(disk: Vec<u8>) -> Rd51 {
        let mut rd = with(disk);
        assert!(!rd.poll(999_999) && !skips(&mut rd, RDSD), "still testing itself");
        rd.poll(1);
        assert!(skips(&mut rd, RDSD) && !skips(&mut rd, RDSD), "the skip clears it");
        assert!(!skips(&mut rd, RDSE));
        rd
    }

    fn named(how: u16, name: &str) -> Vec<u16> {
        [how].into_iter().chain(name.bytes().map(|b| b as u16)).collect()
    }

    /// A disk with a volume of 32 blocks from 64, and one of 16 after it for
    /// the startup.
    fn with_volumes() -> Vec<u8> {
        let mut disk = formatted();
        // over the free space, and the second a directory block on
        for (at, name, first, blocks, flags) in
            [(13 * BLOCK + 32 + ENTRY, b"ONE     ", 4, 2, 0), (14 * BLOCK + 32, b"TWO     ", 6, 1, STARTUP | MODIFIED)]
        {
            let entry = &mut disk[at..][..ENTRY];
            entry.fill(0);
            entry[..8].copy_from_slice(name);
            entry[8..12].copy_from_slice(&[1, 2, 3, 4]);
            (entry[12], entry[14], entry[FLAGS]) = (first, blocks, ACTIVE | flags);
            entry[17..].copy_from_slice(&[0o211, 5, 6, 7, 8, 9, 10]);
        }
        disk
    }

    const BOTH: u16 = MAY_READ | MAY_WRITE;

    /// The window's light is the drive's, for as long as a command keeps it.
    #[test]
    fn the_window_is_told_of_every_access() {
        use crate::console::drive_strip::DriveStrip;
        use std::time::{Duration, Instant};
        let lights = DriveLights::default();
        let mut strip = DriveStrip::new(lights.clone());
        let mut now = Instant::now();
        let mut lit = || {
            strip.update(now);
            now += Duration::from_secs(1);
            strip.update(now);
            (strip.lit(), strip.describe(drive_strip::HARD_DISK).ends_with("changes not saved"))
        };
        let light = |access, cylinder| vec![(drive_strip::HARD_DISK, access, cylinder)];
        let mut rd = Rd51::new(DiskImage::in_memory("test".into(), formatted(), false), HZ, lights).unwrap();
        assert_eq!(lit(), (light(Access::Read, 0), false), "its self test");
        rd.poll(1_000_000);
        assert_eq!(lit(), (vec![], false));
        assert!(skips(&mut rd, RDSD));
        tell(&mut rd, SPECIAL_MODE, &[]).unwrap();
        tell(&mut rd, FILL_BUFFER, &[0o1234; 256]).unwrap();
        tell(&mut rd, PHYSICAL_ADDRESS, &[0, 200, 1, 3]).unwrap();
        assert_eq!(lit(), (vec![], false), "none of these is the drive's");
        rd.iot(RDSC, WRITE);
        assert_eq!(lit(), (light(Access::Write, 200), false));
        rd.poll(HZ as u32);
        assert_eq!(lit(), (vec![], true));
        rd.mark_saved();
        assert_eq!(lit(), (vec![], false));
    }

    #[test]
    fn a_new_disk_is_formatted_and_has_one_volume() {
        let mut rd = ready(formatted());
        let words = tell(&mut rd, READ_DIRECTORIES, &[]).unwrap();
        assert_eq!(words.len(), 24);
        assert_eq!(words[..8], b" Index  ".map(|b| b as u16));
        assert_eq!(words[8..], [0, 0, 0, 0, 0, 0, 4, 0, 0x10, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(tell(&mut rd, GET_STATUS, &[]).unwrap(), [0x55, 0, 0, 15, 13], "ready, and at the directory");
        // the rest is free, less the last cylinder
        let disk = formatted();
        let free = &disk[13 * BLOCK + 32 + ENTRY..][..ENTRY];
        assert_eq!((free[0], &free[12..17]), (0xff, &[4, 0, 0xc0, 4, 0][..]));
        assert!(!rd.boots());
        let mut disk = disk;
        disk[..12].copy_from_slice(b"\x01\0R\0D\x005\x001\0\x02\0");
        assert!(with(disk).boots());
    }

    /// Volumes by name or by the startup mark, and what the controller has
    /// to say of them.
    #[test]
    fn volumes_are_mounted_and_told_of() {
        let mut rd = ready(with_volumes());
        assert_eq!(tell(&mut rd, READ_DIRECTORIES, &[]).unwrap().len(), 3 * 24);
        tell(&mut rd, MOUNT_VOLUME, &named(MAY_READ | 3, "ONE     ")).unwrap();
        let data = tell(&mut rd, GET_VOLUME, &[]).unwrap();
        assert_eq!(data[..8], b"ONE     ".map(|b| b as u16));
        assert_eq!(data[8..], [1, 2, 3, 4, 4, 0, 2, 0, 0x80 | 0x10, 0o211, 5, 6, 7, 8, 9, 10]);
        tell(&mut rd, MOUNT_VOLUME, &named(BOTH | BY_STARTUP | 1, "ANYTHING")).unwrap();
        assert_eq!(tell(&mut rd, GET_VOLUME, &[]).unwrap()[16], 0xc0 | 0x10 | 4 | 2, "the startup volume, modified");
        assert_eq!(tell(&mut rd, MOUNT_VOLUME, &named(BOTH, "THREE   ")), Err(NO_VOLUME));
        assert_eq!(tell(&mut rd, MOUNT_VOLUME, &named(BOTH | UNIT_1, "ONE     ")), Err(NO_UNIT));
        assert_eq!(tell(&mut rd, MOUNT_VOLUME, &named(BOTH | 8, "ONE     ")), Err(NOT_SPECIAL));
        // the last block and the one after, with bits a program may leave on
        assert_eq!(tell(&mut rd, SET_BLOCK, &[0o7763, 31, 0o7400]), Ok(vec![]));
        assert_eq!(tell(&mut rd, SET_BLOCK, &[3, 32, 0]), Err(NO_BLOCK));
        assert_eq!(tell(&mut rd, SET_BLOCK, &[3, 0, 1]), Err(NO_BLOCK), "4096");
        assert_eq!(tell(&mut rd, SET_BLOCK, &[2, 0, 0]), Err(NOT_MOUNTED));
        tell(&mut rd, DISMOUNT_VOLUME, &[3]).unwrap();
        assert_eq!(tell(&mut rd, SET_BLOCK, &[3, 0, 0]), Err(NOT_MOUNTED));
        assert_eq!(tell(&mut rd, READ, &[]), Err(NOT_MOUNTED));
        tell(&mut rd, SELF_TEST, &[]).unwrap();
        assert_eq!(tell(&mut rd, SET_BLOCK, &[1, 0, 0]), Err(NOT_MOUNTED), "the self test puts them all off");
    }

    /// Blocks go where the volume is, and the first written marks it.
    #[test]
    fn blocks_are_the_volumes() {
        let mut rd = ready(with_volumes());
        let bytes: Vec<u16> = (0..512).map(|n| (n * 7) & 0xff).collect();
        tell(&mut rd, MOUNT_VOLUME, &named(BOTH, "ONE     ")).unwrap();
        tell(&mut rd, SET_BLOCK, &[0, 17, 0]).unwrap();
        tell(&mut rd, FILL_BUFFER | BY_BYTE, &bytes).unwrap();
        tell(&mut rd, WRITE, &[]).unwrap();
        let disk = rd.drive.contents().unwrap();
        assert!(disk[(64 + 17) * BLOCK..][..BLOCK].iter().zip(&bytes).all(|(d, b)| *d as u16 == *b));
        assert_eq!(disk[13 * BLOCK + 32 + ENTRY + FLAGS], ACTIVE | MODIFIED);
        assert_eq!(tell(&mut rd, EMPTY_BUFFER | BY_BYTE, &[]).unwrap(), bytes, "the buffer is still what was written");
        assert_eq!(tell(&mut rd, GET_STATUS, &[]).unwrap(), [0x15, 1, 1, 1, 13]);
        tell(&mut rd, SET_BLOCK, &[0, 16, 0]).unwrap();
        tell(&mut rd, READ, &[]).unwrap();
        assert!(tell(&mut rd, EMPTY_BUFFER | BY_BYTE, &[]).unwrap().iter().all(|b| *b == 0));
        tell(&mut rd, SET_BLOCK, &[0, 17, 0]).unwrap();
        tell(&mut rd, READ, &[]).unwrap();
        let words = tell(&mut rd, EMPTY_BUFFER, &[]).unwrap();
        assert_eq!((words.len(), &words[..3]), (256, &[0o3400, 0o2416, 0o1434][..]), "low byte first, and twelve bits");
        // and by the word
        tell(&mut rd, FILL_BUFFER, &words).unwrap();
        assert_eq!(tell(&mut rd, EMPTY_BUFFER, &[]).unwrap(), words);

        tell(&mut rd, MOUNT_VOLUME, &named(MAY_READ, "ONE     ")).unwrap();
        assert_eq!((tell(&mut rd, READ, &[]), tell(&mut rd, WRITE, &[])), (Ok(vec![]), Err(DENIED)), "block 0, for reading");
        tell(&mut rd, MOUNT_VOLUME, &named(MAY_WRITE, "ONE     ")).unwrap();
        assert_eq!((tell(&mut rd, READ, &[]), tell(&mut rd, WRITE, &[])), (Err(DENIED), Ok(vec![])));
        rd.drive.write_protected = true;
        assert_eq!(tell(&mut rd, WRITE, &[]), Err(WRITE_FAULT));
    }

    #[test]
    fn a_volumes_entry_is_rewritten_but_for_its_place() {
        let mut rd = ready(with_volumes());
        tell(&mut rd, MOUNT_VOLUME, &named(BOTH | 2, "TWO     ")).unwrap();
        let mut new: Vec<u16> = vec![2];
        new.extend(tell(&mut rd, GET_VOLUME, &[]).unwrap());
        assert_eq!(new[17], 0xd6);
        (new[1], new[13], new[17], new[24]) = (b'Z' as u16, 99, MAY_READ | STARTUP as u16, 0o377);
        tell(&mut rd, UPDATE_VOLUME, &new).unwrap();
        let disk = rd.drive.contents().unwrap();
        let entry = &disk[14 * BLOCK + 32..][..ENTRY];
        assert_eq!((&entry[..8], entry[12], entry[FLAGS], entry[23]), (&b"ZWO     "[..], 6, ACTIVE | STARTUP, 0o377));
        assert_eq!(tell(&mut rd, SET_BLOCK, &[2, 0, 0]), Ok(vec![]));
        assert_eq!(tell(&mut rd, WRITE, &[]), Err(DENIED), "the new access is at once");
        assert_eq!(tell(&mut rd, UPDATE_VOLUME, &[5; 25]), Err(NOT_MOUNTED));
    }

    /// The whole disk and its tracks are for special mode, which a self test
    /// ends.
    #[test]
    fn the_whole_disk_is_for_special_mode() {
        let mut rd = ready(with_volumes());
        for (command, words) in [(SET_BLOCK, &[8, 1, 0][..]), (PHYSICAL_ADDRESS, &[0, 0, 0, 1]), (RESTORE, &[]), (FORMAT, &[])] {
            assert_eq!(tell(&mut rd, command, words), Err(NOT_SPECIAL), "{command:o}");
        }
        tell(&mut rd, SPECIAL_MODE, &[]).unwrap();
        tell(&mut rd, SET_BLOCK, &[8, 1, 0]).unwrap();
        tell(&mut rd, READ, &[]).unwrap();
        assert_eq!(tell(&mut rd, EMPTY_BUFFER | BY_BYTE, &[]).unwrap()[..8], b"DRIVEHDR".map(|b| b as u16));
        let last = 306 * 4 * 16 - 1;
        tell(&mut rd, SET_BLOCK, &[8, last & 0o7777, last >> 12]).unwrap();
        tell(&mut rd, READ, &[]).unwrap();
        assert_eq!(tell(&mut rd, GET_STATUS, &[]).unwrap()[1..4], [305, 3, 15]);
        assert_eq!(tell(&mut rd, SET_BLOCK, &[8, (last + 1) & 0o7777, last >> 12]), Err(NO_BLOCK));

        // cylinder 1's first track has block 64, and a write marks no volume
        tell(&mut rd, PHYSICAL_ADDRESS, &[0, 1, 0, 0]).unwrap();
        tell(&mut rd, FILL_BUFFER, &[0o1234; 256]).unwrap();
        tell(&mut rd, WRITE, &[]).unwrap();
        assert_eq!(rd.drive.contents().unwrap()[64 * BLOCK..][..2], [0o234, 0o2]);
        assert_eq!(rd.drive.contents().unwrap()[13 * BLOCK + 32 + ENTRY + FLAGS], ACTIVE);
        assert_eq!(tell(&mut rd, FORMAT, &[]), Err(BAD_FORMAT), "with no sequence given");
        let mut order: Vec<u16> = (0..16).map(|n| n * 3 % 16).collect();
        order[4] = 0;
        tell(&mut rd, FORMAT_SEQUENCE, &order).unwrap();
        assert_eq!(tell(&mut rd, FORMAT, &[]), Err(BAD_FORMAT), "sector 0 twice");
        order[4] = 0o377;
        tell(&mut rd, FORMAT_SEQUENCE, &order).unwrap();
        tell(&mut rd, FORMAT, &[]).unwrap();
        assert!(rd.drive.contents().unwrap()[64 * BLOCK..].iter().all(|b| *b == 0), "blank");
        assert!(rd.drive.contents().unwrap()[..64 * BLOCK].iter().any(|b| *b != 0), "and that track alone");
        for (words, code) in [([0, 306, 0, 0], NO_CYLINDER), ([0, 0, 4, 0], NO_HEAD), ([1, 0, 0, 0], NO_UNIT)] {
            tell(&mut rd, PHYSICAL_ADDRESS, &words).unwrap();
            assert_eq!(tell(&mut rd, READ, &[]), Err(code));
        }
        tell(&mut rd, RESTORE, &[]).unwrap();
        assert_eq!(tell(&mut rd, GET_STATUS, &[]).unwrap()[0] & 0x40, 0x40);
        tell(&mut rd, NORMAL_MODE, &[]).unwrap();
        assert_eq!(tell(&mut rd, RESTORE, &[]), Err(NOT_SPECIAL));
    }

    /// A disk nothing was ever written to can still be formatted.
    #[test]
    fn a_blank_disk_and_a_bad_directory() {
        let mut rd = with(vec![0; 153 * 4 * 16 * BLOCK]);
        rd.poll(HZ as u32);
        assert!(skips(&mut rd, RDSD) && skips(&mut rd, RDSE) && !skips(&mut rd, RDSE));
        assert_eq!(tell(&mut rd, GET_ERROR, &[]).unwrap(), [BAD_CONTROL_BLOCK]);
        assert_eq!(tell(&mut rd, GET_ERROR, &[]).unwrap(), [BAD_CONTROL_BLOCK], "asking does not clear it");
        assert_eq!(tell(&mut rd, TEST_ERROR, &[]), Err(BAD_CONTROL_BLOCK));
        assert_eq!(tell(&mut rd, READ_DIRECTORIES, &[]), Err(BAD_DIRECTORY));
        assert_eq!(tell(&mut rd, MOUNT_VOLUME, &named(BOTH, "ONE     ")), Err(BAD_DIRECTORY));
        tell(&mut rd, SPECIAL_MODE, &[]).unwrap();
        assert_eq!(tell(&mut rd, GET_ERROR, &[]).unwrap(), [0], "a command that works does");
        tell(&mut rd, TEST_ERROR, &[]).unwrap();
        tell(&mut rd, PHYSICAL_ADDRESS, &[0, 152, 3, 15]).unwrap();
        tell(&mut rd, WRITE, &[]).unwrap();
        for command in [0o10, 0o12, 0o32, 0o77] {
            assert_eq!(tell(&mut rd, command, &[]), Err(NO_COMMAND), "{command:o}");
        }
    }

    #[test]
    fn done_interrupts_if_it_may() {
        let mut rd = ready(formatted());
        rd.iot(RDSC, SPECIAL_MODE);
        assert!(!rd.poll(1000), "not enabled");
        rd.iot(RDWE, 1);
        assert!(rd.poll(1) && skips(&mut rd, RDSD) && !rd.poll(1));
        rd.iot(RDSC, NORMAL_MODE);
        assert!(!rd.poll(199));
        rd.iot(RDSC, SPECIAL_MODE);
        assert!(rd.poll(1), "and it takes no other until it is done");
        assert!(!rd.special);
        rd.iot(RDWE, 0);
        assert!(!rd.poll(1));
    }

    /// Farther is longer.
    #[test]
    fn a_seek_takes_its_time() {
        let mut rd = ready(formatted());
        tell(&mut rd, SPECIAL_MODE, &[]).unwrap();
        let mut read_at = |cylinder| {
            tell(&mut rd, PHYSICAL_ADDRESS, &[0, cylinder, 0, 0]).unwrap();
            rd.iot(RDSC, READ);
            let time = (0..).step_by(100).find(|_| {
                rd.poll(100);
                skips(&mut rd, RDSD)
            });
            time.unwrap() / 1000
        };
        assert_eq!([0, 1, 1, 103, 0].map(&mut read_at), [9, 13, 9, 93, 94]);
    }

    #[test]
    fn an_image_is_the_size_of_a_drive() {
        let open = |disk: Vec<u8>| physical_of(&mut DiskImage::in_memory("t.img".into(), disk, false));
        for g in DRIVES {
            assert_eq!(open(vec![0; bytes_of(g)]), Ok(g));
        }
        let e = open(vec![0; 1000]).unwrap_err();
        assert!(e.contains("t.img: 1000 bytes") && e.contains("10027008"), "{e}");
        // another that says for itself what it is
        let mut odd = vec![0; bytes_of((100, 6))];
        assert!(open(odd.clone()).is_err());
        odd[BLOCK..][..35].copy_from_slice(&formatted()[BLOCK..][..35]);
        (odd[BLOCK + 32], odd[BLOCK + 33], odd[BLOCK + 34]) = (100, 0, 6);
        assert_eq!(open(odd), Ok((100, 6)));
    }

    /// Saved in the middle of everything, and carried on with.
    #[test]
    fn a_save_can_come_at_any_time() {
        let moved = |rd: &Rd51| {
            let mut w = Writer::new();
            rd.save(&mut w).unwrap();
            let bytes = w.into_bytes();
            let mut other = with(vec![0; bytes_of(DRIVES[0])]);
            other.load_state(&mut Reader::new(&bytes)).unwrap();
            other.commit_loaded();
            let mut again = Writer::new();
            other.save(&mut again).unwrap();
            assert!(again.into_bytes() == bytes);
            other
        };
        let mut rd = moved(&with(with_volumes()));
        rd.poll(HZ as u32);
        assert!(skips(&mut rd, RDSD) && !skips(&mut rd, RDSE), "in the middle of its self test");
        tell(&mut rd, SPECIAL_MODE, &[]).unwrap();
        tell(&mut rd, FORMAT_SEQUENCE, &std::array::from_fn::<u16, 16, _>(|n| n as u16)).unwrap();
        tell(&mut rd, MOUNT_VOLUME, &named(BOTH | 4, "ONE     ")).unwrap();
        tell(&mut rd, SET_BLOCK, &[4, 3, 0]).unwrap();
        rd.iot(RDSC, FILL_BUFFER);
        for n in 0..256 {
            assert!(skips(&mut rd, RDSR));
            rd.iot(RDTD, n);
            if n == 100 {
                rd = moved(&rd);
            }
        }
        rd.poll(1000);
        assert!(skips(&mut rd, RDSD));
        rd.iot(RDSC, WRITE);
        rd = moved(&rd);
        rd.poll(HZ as u32);
        assert!(skips(&mut rd, RDSD) && !skips(&mut rd, RDSE));
        rd.iot(RDSC, EMPTY_BUFFER);
        rd.poll(1000);
        for n in 0..256 {
            assert!(skips(&mut rd, RDSR));
            assert_eq!(rd.iot(RDTD, 0).0, n);
            if n == 200 {
                rd = moved(&rd);
            }
        }
        assert_eq!(rd.drive.contents().unwrap()[(64 + 3) * BLOCK + 2], 1);
        tell(&mut rd, PHYSICAL_ADDRESS, &[0, 1, 0, 0]).unwrap();
        tell(&mut moved(&rd), FORMAT, &[]).unwrap();
    }
}
