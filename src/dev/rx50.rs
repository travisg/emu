// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The DECmate II's RX50 controller, device 75, and its floppy drives: two
//! to an RX50, and two RX50s, the pairs `SEL` chooses between.
//!
//! A sector goes by way of the controller's 512-byte silo: a read fills it
//! from the disk and an empty hands it over, a fill and then a write the
//! other way. A read or a write is told its sector and then its track, each
//! an `XDR` after a transfer request.
//!
//! The specification (4.4) gives the IOTs. That a command in 8-bit mode is
//! two transfers, the second an `XDR` after the first transfer request, and
//! that a 12-bit word is two bytes of the silo, low byte first, are from
//! the boot rom and DEC's diskettes. The specification has nothing on the
//! status and the error codes. The status' ready bit is from the boot rom
//! and its RX50 bit from the source of DEC's word processor, which takes a
//! drive without it for an 8-inch one; the codes are the RX02's, whose
//! commands these are, where it has one.
//!
//! The disk turns, so a sector is waited for and a program too slow for the
//! next one waits for it to come round again, as DEC's own interleaving
//! allows for. A deleted data mark is written as an ordinary one: an image
//! has nowhere to keep it.

use crate::console::drive_strip::{Access, DriveLights};
use crate::console::DiskImage;
use crate::dev::teledisk;
use crate::dev::wd1793::drive_letter;
use crate::snapshot::{Reader, Writer};

pub const DRIVES: usize = 4;
pub const TRACKS: usize = 80;
pub const SECTORS: usize = 10;
const SILO: usize = 512;
/// The whole disk, track by track and each its sectors in order.
pub const IMAGE_BYTES: usize = TRACKS * SECTORS * SILO;

/// Turns a second, and the milliseconds to the next track and to settle.
const TURNS: u64 = 5;
const STEP_MS: u64 = 6;
const SETTLE_MS: u64 = 15;

/// The command register.
const EIGHT_BIT: u16 = 0o100;
const FUNCTION: u16 = 0o16;
const FILL: u16 = 0o0;
const EMPTY: u16 = 0o2;
const READ: u16 = 0o6;
const NOTHING: u16 = 0o10;
const STATUS: u16 = 0o12;
const ERROR_CODE: u16 = 0o16;
/// The second drive of the pair.
const SECOND: u16 = 0o20;

/// The status: the drive has a disk in it.
const DRIVE_READY: u16 = 0o200;
/// And is an RX50, not one of the RX78's 8-inch drives.
const IS_RX50: u16 = 0o100;

/// The error codes. The write protect's is invented.
const NO_TRACK: u16 = 0o40;
const NO_SECTOR: u16 = 0o70;
const PROTECTED: u16 = 0o100;
const NO_DISK: u16 = 0o110;
const BAD_DATA: u16 = 0o200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Done, waiting for a command.
    Idle,
    /// Initializing, or carrying a command out, for so many cycles more,
    /// at the end of which the disk is read or written if it is to be.
    Busy { cycles: u32, disk: bool },
    /// An 8-bit command's second transfer is wanted.
    Command,
    /// A read's or a write's sector is wanted, and its track.
    Sector,
    Track,
    /// The silo is going out or in, and this is the next byte.
    Fill(u16),
    Empty(u16),
}

pub struct Rx50 {
    state: State,
    command: u16,
    silo: [u8; SILO],
    drives: [Option<DiskImage>; DRIVES],
    /// The track each drive's heads are over.
    at: [u8; DRIVES],
    second_pair: bool,
    sector: u8,
    track: u8,
    /// What an `XDR` reads when the controller is done: the drive's status,
    /// or the error code for a command that asked for it.
    result: u16,
    error_code: u16,
    /// Cycles since sector 1 last began to pass the heads.
    turn: u32,
    /// The transition detectors, which their skips clear.
    done: bool,
    transfer: bool,
    error: bool,
    enabled: bool,
    hz: u64,
    fast_io: bool,
    /// Disks a snapshot being loaded brought, until the load is known good.
    loaded: Option<Vec<Option<DiskImage>>>,
    /// What the window shows of the drives.
    lights: DriveLights,
}

/// The whole of a disk from an image of either kind.
fn sectors_of(image: DiskImage) -> Result<DiskImage, String> {
    let named = |e: String| format!("{}: {e}", image.path.display());
    let bytes = image.contents().map_err(|e| named(e.to_string()))?;
    if !teledisk::is_teledisk(&bytes) {
        if bytes.len() != IMAGE_BYTES {
            return Err(named(format!(
                "{} bytes is not an RX50 diskette (80 tracks x 10 sectors x 512 bytes = {IMAGE_BYTES})",
                bytes.len()
            )));
        }
        return Ok(image);
    }
    let mut disk = vec![0; IMAGE_BYTES];
    let mut found = [false; TRACKS * SECTORS];
    for s in teledisk::read(&bytes).map_err(named)? {
        let there = s.head == 0 && (s.cylinder as usize) < TRACKS && (1..=SECTORS).contains(&(s.number as usize));
        if !there || s.data.len() != SILO {
            return Err(named(format!("track {} sector {} is not an RX50's", s.cylinder, s.number)));
        }
        let n = s.cylinder as usize * SECTORS + s.number as usize - 1;
        disk[n * SILO..][..SILO].copy_from_slice(&s.data);
        found[n] = true;
    }
    if let Some(n) = found.iter().position(|f| !f) {
        return Err(named(format!("an RX50 diskette without its track {} sector {}", n / SECTORS, n % SECTORS + 1)));
    }
    Ok(DiskImage::in_memory(image.path, disk, false))
}

impl Rx50 {
    pub fn new(hz: u64) -> Self {
        let mut rx = Rx50 {
            state: State::Idle,
            command: 0,
            silo: [0; SILO],
            drives: Default::default(),
            at: [0; DRIVES],
            second_pair: false,
            sector: 0,
            track: 0,
            result: 0,
            error_code: 0,
            turn: 0,
            done: false,
            transfer: false,
            error: false,
            enabled: false,
            hz,
            fast_io: false,
            loaded: None,
            lights: DriveLights::default(),
        };
        (0..DRIVES).for_each(|d| rx.show(d));
        rx.initialize();
        rx
    }

    pub fn set_pacing_hz(&mut self, hz: u64) {
        self.hz = hz;
    }

    /// Take the turning and the seeking off their real time.
    pub fn set_fast_io(&mut self) {
        self.fast_io = true;
    }

    /// Put a diskette in a drive, or take it out. A Teledisk image goes in
    /// as a copy in memory: what is written to it stays there.
    pub fn mount(&mut self, drive: usize, image: Option<DiskImage>) -> Result<(), String> {
        let image = image.map(sectors_of).transpose()?;
        *self.slot(drive)? = image;
        self.show(drive);
        Ok(())
    }

    pub fn lights(&self) -> &DriveLights {
        &self.lights
    }

    /// Have the window show what is in a drive.
    fn show(&self, drive: usize) {
        self.lights.show(drive, self.drives[drive].as_ref());
    }

    /// The diskette in a drive has been written out to a file.
    pub fn mark_saved(&self, drive: usize) {
        if let Some(Some(image)) = self.drives.get(drive) {
            image.mark_saved();
            self.show(drive);
        }
    }

    /// Light the drive the read or write under way is on, and no other.
    fn light(&self) {
        (0..DRIVES).for_each(|d| self.lights.end(d));
        if let State::Busy { disk: true, .. } = self.state {
            let access = if self.command & FUNCTION == READ { Access::Read } else { Access::Write };
            self.lights.begin(self.drive(), access, self.track as u16);
        }
    }

    fn slot(&mut self, drive: usize) -> Result<&mut Option<DiskImage>, String> {
        self.drives.get_mut(drive).ok_or_else(|| format!("no drive {drive}: there are A to D"))
    }

    pub fn disk(&self, drive: usize) -> Option<&DiskImage> {
        self.drives.get(drive)?.as_ref()
    }

    /// The diskette in a drive, whole.
    pub fn disk_contents(&self, drive: usize) -> Result<Vec<u8>, String> {
        match self.drives.get(drive) {
            Some(Some(image)) => image.contents().map_err(|e| format!("{}: {e}", image.path.display())),
            Some(None) => Err(format!("drive {} is empty", drive_letter(drive))),
            None => Err(format!("no drive {drive}: there are A to D")),
        }
    }

    /// `RXINIT` and `CAF`: the drives go home, and done says they have.
    pub fn initialize(&mut self) {
        (self.done, self.transfer, self.error, self.enabled) = (false, false, false, false);
        self.command = 0;
        self.second_pair = false;
        let furthest = self.at.into_iter().max().unwrap_or(0) as u64;
        self.at = [0; DRIVES];
        let home = if self.fast_io { 0 } else { furthest * STEP_MS * 1000 };
        self.busy(10_000 + home, false);
        self.light();
    }

    fn cycles(&self, microseconds: u64) -> u32 {
        (self.hz * microseconds / 1_000_000) as u32
    }

    fn busy(&mut self, microseconds: u64, disk: bool) {
        self.state = State::Busy { cycles: self.cycles(microseconds), disk };
    }

    /// The drive the last command was for.
    fn drive(&self) -> usize {
        2 * self.second_pair as usize + (self.command & SECOND != 0) as usize
    }

    fn turn_cycles(&self) -> u32 {
        (self.hz / TURNS).max(1) as u32
    }

    /// Until the sector wanted has gone by, its track sought first.
    fn access_cycles(&self) -> u32 {
        let turn = self.turn_cycles();
        if self.fast_io || self.track as usize >= TRACKS {
            return self.cycles(100);
        }
        if self.drives[self.drive()].is_none() || !(1..=SECTORS as u8).contains(&self.sector) {
            // looked for, twice round
            return 2 * turn;
        }
        let tracks = self.track.abs_diff(self.at[self.drive()]) as u64;
        let seek = if tracks == 0 { 0 } else { self.cycles((tracks * STEP_MS + SETTLE_MS) * 1000) };
        let begins = |sector: u32| (turn as u64 * sector as u64 / SECTORS as u64) as u32;
        let wait = (begins(self.sector as u32 - 1) + turn - (self.turn + seek) % turn) % turn;
        seek + wait + begins(1)
    }

    /// Read the sector into the silo or write it from there.
    fn access(&mut self) -> Result<(), u16> {
        let (drive, track, sector) = (self.drive(), self.track as usize, self.sector as usize);
        if track >= TRACKS {
            return Err(NO_TRACK);
        }
        let disk = self.drives[drive].as_mut().ok_or(NO_DISK)?;
        self.at[drive] = self.track;
        if !(1..=SECTORS).contains(&sector) {
            return Err(NO_SECTOR);
        }
        let offset = ((track * SECTORS + sector - 1) * SILO) as u64;
        if self.command & FUNCTION == READ {
            disk.read_at(offset, &mut self.silo).map_err(|_| BAD_DATA)
        } else if disk.write_protected {
            Err(PROTECTED)
        } else {
            let written = disk.write_at(offset, &self.silo).map_err(|_| BAD_DATA);
            self.show(drive);
            written
        }
    }

    /// `cycles` have passed. Whether it wants an interrupt.
    pub fn poll(&mut self, cycles: u32) -> bool {
        self.turn = (self.turn + cycles) % self.turn_cycles();
        if let State::Busy { cycles: left, disk } = &mut self.state {
            if *left > cycles {
                *left -= cycles;
            } else {
                let disk = *disk;
                if disk {
                    if let Err(code) = self.access() {
                        self.error_code = code;
                        self.error = true;
                    }
                }
                self.finish();
                if disk {
                    self.light();
                }
            }
        }
        self.done && self.enabled
    }

    fn finish(&mut self) {
        self.state = State::Idle;
        self.done = true;
        self.result = match self.command & FUNCTION {
            ERROR_CODE => self.error_code,
            _ if self.drives[self.drive()].is_some() => DRIVE_READY | IS_RX50,
            _ => IS_RX50,
        };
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
            _ => {
                self.second_pair = ac & 1 != 0;
                (ac, false)
            }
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
            // the read and the writes
            _ => {
                self.state = State::Sector;
                self.transfer = true;
            }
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
            State::Sector => {
                self.sector = ac as u8;
                self.state = State::Track;
                self.transfer = true;
                return ac;
            }
            State::Track => {
                self.track = ac as u8;
                self.state = State::Busy { cycles: self.access_cycles(), disk: true };
                self.light();
                return ac;
            }
            State::Fill(at) => (at as usize, true),
            State::Empty(at) => (at as usize, false),
            State::Idle => return self.result | if bytes { ac } else { 0 },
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

    pub fn save(&self, w: &mut Writer) -> Result<(), String> {
        let Rx50 {
            state,
            command,
            silo,
            drives,
            at,
            second_pair,
            sector,
            track,
            result,
            error_code,
            turn,
            done,
            transfer,
            error,
            enabled,
            hz: _the_clocks,
            fast_io: _the_command_lines,
            loaded: _mid_load,
            lights: _the_windows,
        } = self;
        let (kind, value, access) = match *state {
            State::Idle => (0, 0, false),
            State::Busy { cycles, disk } => (1, cycles, disk),
            State::Command => (2, 0, false),
            State::Fill(at) => (3, at as u32, false),
            State::Empty(at) => (4, at as u32, false),
            State::Sector => (5, 0, false),
            State::Track => (6, 0, false),
        };
        w.u8(kind);
        w.u32(value);
        w.bool(access);
        w.u16(*command);
        w.bytes(silo);
        for flag in [done, transfer, error, enabled] {
            w.bool(*flag);
        }
        w.bool(*second_pair);
        w.u8(*sector);
        w.u8(*track);
        w.u16(*result);
        w.u16(*error_code);
        w.u32(*turn);
        for (drive, image) in drives.iter().enumerate() {
            w.u8(at[drive]);
            // whole: a restore brings it back in memory
            let image = match image {
                Some(i) => Some((i, self.disk_contents(drive)?)),
                None => None,
            };
            w.opt(&image, |w, (image, bytes)| {
                w.str(&image.path.display().to_string());
                w.bool(image.write_protected);
                w.bytes(bytes);
            });
        }
        Ok(())
    }

    pub fn load_state(&mut self, r: &mut Reader) -> Result<(), String> {
        let (kind, value, disk) = (r.u8()?, r.u32()?, r.bool()?);
        self.state = match kind {
            0 => State::Idle,
            1 => State::Busy { cycles: value, disk },
            2 => State::Command,
            3 | 4 if value as usize >= SILO => return Err(format!("the RX50's silo has no byte {value}")),
            3 => State::Fill(value as u16),
            4 => State::Empty(value as u16),
            5 => State::Sector,
            6 => State::Track,
            k => return Err(format!("an RX50 controller in state {k}")),
        };
        self.command = r.u16()?;
        r.bytes_into(&mut self.silo)?;
        for flag in [&mut self.done, &mut self.transfer, &mut self.error, &mut self.enabled] {
            *flag = r.bool()?;
        }
        self.second_pair = r.bool()?;
        self.sector = r.u8()?;
        self.track = r.u8()?;
        self.result = r.u16()?;
        self.error_code = r.u16()?;
        self.turn = r.u32()? % self.turn_cycles();
        let mut disks = Vec::with_capacity(DRIVES);
        for at in &mut self.at {
            *at = r.u8()?;
            disks.push(r.opt(|r| {
                let path = std::path::PathBuf::from(r.str()?);
                let write_protected = r.bool()?;
                Ok(DiskImage::in_memory(path, r.bytes()?.to_vec(), write_protected))
            })?);
        }
        self.loaded = (!r.keeps_disks()).then_some(disks);
        self.light();
        Ok(())
    }

    /// Put in the drives the disks the last load read, if it was not a
    /// rollback's.
    pub fn commit_loaded(&mut self) {
        if let Some(disks) = self.loaded.take() {
            for (slot, image) in self.drives.iter_mut().zip(disks) {
                *slot = image;
            }
            (0..DRIVES).for_each(|d| self.show(d));
        }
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

    /// A diskette whose every byte says which sector it is in.
    fn diskette(name: &str) -> DiskImage {
        let bytes = (0..IMAGE_BYTES).map(|n| (n / SILO % 251) as u8).collect();
        DiskImage::in_memory(name.into(), bytes, false)
    }

    /// Steps of a microsecond until done, and how many. No error is seen to.
    fn finish(rx: &mut Rx50) -> u32 {
        (1..3_000_000).find(|_| { rx.poll(1); skips(rx, SDN) }).expect("done")
    }

    /// A command that wants a sector, up to where it is carried out.
    fn ask(rx: &mut Rx50, command: u16, track: u16, sector: u16) {
        rx.iot(LCD, command);
        if command & EIGHT_BIT != 0 {
            assert!(skips(rx, STR), "the rest of the command");
            rx.iot(XDR, 0);
        }
        for (what, value) in [("sector", sector), ("track", track)] {
            assert!(skips(rx, STR), "its {what}");
            assert_eq!(rx.iot(XDR, value), (value, false));
        }
        assert!(!skips(rx, STR) && !skips(rx, SDN));
    }

    fn silo(rx: &mut Rx50) -> Vec<u8> {
        rx.iot(LCD, 0o102);
        assert!(skips(rx, STR));
        rx.iot(XDR, 0);
        let bytes = (0..SILO).map(|_| rx.iot(XDR, 0).0 as u8).collect();
        assert!(skips(rx, SDN));
        bytes
    }

    #[test]
    fn a_sector_is_read_and_written_where_it_is_in_the_image() {
        let mut rx = ready();
        // each of the four drives, by the command's bit and the pair's
        for (drive, (pair, second)) in [(0, 0), (0, 0o20), (1, 0), (1, 0o20)].into_iter().enumerate() {
            rx.mount(drive, Some(diskette("a"))).unwrap();
            rx.iot(0, pair);
            for (track, sector) in [(0, 1), (0, 10), (1, 1), (79, 10), (37, 4)] {
                let n = track * SECTORS + sector - 1;
                ask(&mut rx, 0o6 | second, track as u16, sector as u16);
                finish(&mut rx);
                assert!(!skips(&mut rx, SER));
                assert_eq!(rx.iot(XDR, 0).0, DRIVE_READY | IS_RX50);
                assert_eq!(silo(&mut rx), [(n % 251) as u8; SILO], "track {track} sector {sector}");
            }
            // the silo's last goes out again, by both of the writes
            for (command, sector) in [(0o4, 7), (0o14, 8), (0o104, 9)] {
                ask(&mut rx, command | second, 50, sector);
                finish(&mut rx);
                assert!(!skips(&mut rx, SER));
                let disk = rx.disk_contents(drive).unwrap();
                let there = &disk[(50 * SECTORS + sector as usize - 1) * SILO..][..SILO];
                assert_eq!(there, [(373 % 251) as u8; SILO], "drive {drive}");
            }
            let same = rx.disk_contents(drive).unwrap().iter().zip(diskette("a").contents().unwrap()).filter(|(a, b)| *a == b).count();
            assert_eq!(same, IMAGE_BYTES - 3 * SILO, "and nowhere else");
        }
        // CAF goes back to the first pair
        rx.mount(0, None).unwrap();
        rx.initialize();
        finish(&mut rx);
        assert_eq!(rx.iot(XDR, 0).0, IS_RX50);
    }

    /// The window's light is on for the seek and the wait as well, on the
    /// drive the command is for, and a written diskette is unsaved until it
    /// is written out.
    #[test]
    fn the_window_is_told_of_every_access() {
        use crate::console::drive_strip::DriveStrip;
        use std::time::{Duration, Instant};
        let mut rx = ready();
        rx.mount(3, Some(diskette("a"))).unwrap();
        let mut strip = DriveStrip::new(rx.lights().clone());
        let mut now = Instant::now();
        let mut lit = |s: &mut DriveStrip| {
            // long after the last, so that only an access under way is seen
            s.update(now);
            now += Duration::from_secs(1);
            s.update(now);
            s.lit()
        };
        rx.iot(0, 1);
        assert_eq!(lit(&mut strip), []);
        ask(&mut rx, 0o26, 40, 6);
        rx.poll(1000);
        // which SEL does not move
        rx.iot(0, 0);
        assert_eq!(lit(&mut strip), [(3, Access::Read, 40)]);
        rx.iot(0, 1);
        finish(&mut rx);
        assert_eq!(lit(&mut strip), []);
        assert!(strip.describe(3).starts_with("Drive D: a (click"));
        silo(&mut rx);
        ask(&mut rx, 0o24, 41, 6);
        assert_eq!(lit(&mut strip), [(3, Access::Write, 41)]);
        finish(&mut rx);
        assert_eq!(lit(&mut strip), []);
        assert!(strip.describe(3).starts_with("Drive D: a, changes not saved"));
        rx.mark_saved(3);
        // the same again is nothing to save
        ask(&mut rx, 0o24, 41, 6);
        finish(&mut rx);
        lit(&mut strip);
        assert!(strip.describe(3).starts_with("Drive D: a (click"));
        // cut short
        ask(&mut rx, 0o26, 3, 6);
        rx.initialize();
        assert_eq!(lit(&mut strip), []);
    }

    #[test]
    fn what_goes_wrong_is_an_error_with_a_code() {
        let mut rx = ready();
        let protected = DiskImage::in_memory("tab".into(), vec![0; IMAGE_BYTES], true);
        rx.mount(1, Some(protected)).unwrap();
        for (command, track, sector, code) in [
            (0o6, 3, 1, NO_DISK),
            (0o26, 80, 1, NO_TRACK),
            (0o26, 3, 0, NO_SECTOR),
            (0o26, 3, 11, NO_SECTOR),
            (0o24, 3, 1, PROTECTED),
            (0o26, 3, 1, 0),
        ] {
            ask(&mut rx, command, track, sector);
            let took = finish(&mut rx);
            assert_eq!(skips(&mut rx, SER), code != 0, "{command:o} {track} {sector}");
            assert_eq!(took == 400_000, [NO_DISK, NO_SECTOR].contains(&code), "looked for twice round");
            let ready = if command & SECOND != 0 { DRIVE_READY | IS_RX50 } else { IS_RX50 };
            assert_eq!(rx.iot(XDR, 0o7777).0, ready, "the status, which clears the accumulator");
            rx.iot(LCD, ERROR_CODE | command & SECOND);
            finish(&mut rx);
            assert!(!skips(&mut rx, SER));
            if code != 0 {
                assert_eq!(rx.iot(XDR, 0).0, code);
            }
            rx.iot(LCD, STATUS | command & SECOND);
            finish(&mut rx);
            assert_eq!(rx.iot(XDR, 0).0, ready);
        }
    }

    /// The disk turns five times a second under heads that take 6 ms a track
    /// and 15 to settle; the numbers are microseconds.
    #[test]
    fn a_sector_is_waited_for() {
        let mut rx = ready();
        rx.mount(0, Some(diskette("a"))).unwrap();
        ask(&mut rx, 0o6, 0, 10);
        finish(&mut rx);
        assert_eq!(rx.turn, 0, "the last sector ends as the first begins");
        let mut read = |track, sector, late: u32| {
            rx.poll(late);
            ask(&mut rx, 0o6, track, sector);
            finish(&mut rx)
        };
        assert_eq!(read(0, 1, 0), 20_000);
        assert_eq!(read(0, 3, 15_000), 25_000, "every other one can be caught");
        assert_eq!(read(0, 4, 1), 199_999 + 20_000, "and one just missed is a turn away");
        // from the end of sector 4, 80 ms round, 81 ms of seek make 161, and
        // sector 9 began at 160
        assert_eq!(read(11, 9, 0), 280_000 + 20_000);
        assert_eq!(read(11, 1, 0), 20_000 + 20_000, "and the heads stay there");
        rx.set_fast_io();
        ask(&mut rx, 0o6, 70, 5);
        assert_eq!(finish(&mut rx), 100);
        rx.initialize();
        assert_eq!(finish(&mut rx), 10_000);
        assert_eq!(rx.at, [0; DRIVES]);
    }

    /// A Teledisk image is the same diskette, in memory, and an image that
    /// is not one is refused with the drive as it was.
    #[test]
    fn a_disk_is_judged_as_it_goes_in() {
        let mut rx = ready();
        let track = |cylinder: usize, sectors: std::ops::RangeInclusive<u8>| {
            sectors.map(|s| (s, 1, vec![0, 1, cylinder as u8, s])).collect::<Vec<_>>()
        };
        let whole: Vec<_> = (0..TRACKS).map(|c| track(c, 1..=10)).collect();
        let mount = |rx: &mut Rx50, tracks: &[Vec<(u8, u8, Vec<u8>)>]| {
            rx.mount(0, Some(DiskImage::in_memory("x.td0".into(), teledisk::image("DM", tracks), true)))
        };
        mount(&mut rx, &whole).unwrap();
        let disk = rx.disk_contents(0).unwrap();
        assert_eq!((disk.len(), &disk[(41 * SECTORS + 6) * SILO..][..4]), (IMAGE_BYTES, &[41, 7, 41, 7][..]));
        assert!(rx.disk(0).unwrap().is_copy_on_write() && !rx.disk(0).unwrap().write_protected);

        let mut short = whole.clone();
        short[12].remove(4);
        assert_eq!(mount(&mut rx, &short), Err("x.td0: an RX50 diskette without its track 12 sector 5".into()));
        for odd in [track(80, 1..=1), track(0, 11..=11), track(0, 0..=0)] {
            let mut tracks = whole.clone();
            tracks.push(odd);
            assert!(mount(&mut rx, &tracks).unwrap_err().contains("is not an RX50's"));
        }
        for size in [0, IMAGE_BYTES - 1, IMAGE_BYTES + 1] {
            let image = DiskImage::in_memory("x".into(), vec![0; size], false);
            assert!(rx.mount(0, Some(image)).unwrap_err().contains("not an RX50 diskette"));
        }
        assert_eq!(rx.disk_contents(0).unwrap(), disk);
        assert!(rx.mount(DRIVES, None).is_err() && rx.disk_contents(DRIVES).is_err() && rx.disk_contents(1).is_err());
    }

    /// Saved in the middle of each part of a write, and carried on from there.
    #[test]
    fn a_snapshot_has_the_disks_and_the_command_under_way() {
        let mut rx = ready();
        rx.mount(2, Some(diskette("kept"))).unwrap();
        rx.iot(0, 1);
        ask(&mut rx, 0o6, 20, 6);
        finish(&mut rx);
        let save = |rx: &Rx50| {
            let mut w = Writer::new();
            rx.save(&mut w).unwrap();
            w.into_bytes()
        };
        let restored = |bytes: &[u8]| {
            let mut other = Rx50::new(1_000_000);
            other.load_state(&mut Reader::new(bytes)).unwrap();
            assert!(other.disk(2).is_none(), "not until the whole snapshot is known good");
            other.commit_loaded();
            assert!(save(&other) == bytes);
            other
        };
        rx.iot(LCD, 0o4);
        rx = restored(&save(&rx));
        assert!(skips(&mut rx, STR));
        rx.iot(XDR, 3);
        rx = restored(&save(&rx));
        rx.iot(XDR, 21);
        let mut other = restored(&save(&rx));
        assert!(other.turn == rx.turn && rx.turn != 0);
        assert_eq!(finish(&mut other), finish(&mut rx));
        assert!(save(&other) == save(&rx));
        let disk = other.disk_contents(2).unwrap();
        assert_eq!(disk[(21 * SECTORS + 2) * SILO], 205);
        assert_eq!(other.disk(2).unwrap().path, std::path::Path::new("kept"));
        rx.iot(LCD, ERROR_CODE);
        rx.error_code = 0o70;
        let mut other = restored(&save(&rx));
        finish(&mut other);
        assert_eq!(restored(&save(&other)).iot(XDR, 0).0, 0o70);

        // a rollback keeps the disks that never left
        let saved = save(&rx);
        rx.mount(0, Some(diskette("new"))).unwrap();
        rx.load_state(&mut Reader::for_rollback(&saved)).unwrap();
        rx.commit_loaded();
        assert!(rx.disk(0).is_some());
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
