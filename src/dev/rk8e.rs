// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The RK8-E disk control and its four RK05 drives, device 74.
//!
//! A pack is 203 cylinders of two surfaces of sixteen sectors, 6,496 blocks
//! of 256 twelve-bit words. Its image is those words in block order, each
//! as sixteen bits low byte first -- the layout the simh project's images
//! use, which is what circulates -- and may stop short of the last block,
//! as an image written by a program that only wrote what was used does:
//! what is past the end reads as zeros, and a write there lengthens the
//! file. A pack whose file cannot be written is write-locked.
//!
//! The control, by its IOTs:
//!
//! | | | |
//! |---|---|---|
//! | 6741 | DSKP | skip if the transfer is done or an error is up |
//! | 6742 | DCLR | clear, by accumulator bits 10-11: 0 the status, 1 the control, 2 recalibrate the drive |
//! | 6743 | DLAG | load the disk address from the accumulator, and go |
//! | 6744 | DLCA | load the memory address the transfer starts at |
//! | 6745 | DRST | read the status |
//! | 6746 | DLDC | load the command register, clearing the status |
//!
//! The command register's top three bits are the function -- 0 read, 4
//! write, 3 seek only, 2 write-lock the drive, 1 and 5 the read and write
//! that take the header too, done here as the plain ones -- then interrupt
//! on done, done on seek done, half a block, three bits of memory field,
//! two of drive, and the cylinder's high bit. The disk address is the
//! block's own number: seven bits of cylinder, one of surface, four of
//! sector, the command's last bit above them.
//!
//! This is written against simh's `pdp8_rk.c`, with no RK8-E manual at
//! hand: the register layouts and what each IOT does while the control is
//! busy are its reading, and OS/8 booting off a pack is the test. One
//! thing is this model's own: a transfer's words move when it is started
//! and the done flag follows after the seek and half a revolution, where
//! the control took them word by word in between. A bootstrap that waits
//! in `JMP .` for the block to land on it finds it already there.

use crate::console::DiskImage;
use crate::dev::pdp8::Device8;
use crate::snapshot::{Reader, Writer};
use std::path::Path;

pub const DRIVES: usize = 4;
pub const BLOCK_WORDS: usize = 256;
const CYLINDERS: u16 = 203;
/// Blocks on a pack: two surfaces of sixteen sectors to a cylinder.
pub const BLOCKS: usize = CYLINDERS as usize * 32;
/// A whole pack's image.
pub const IMAGE_BYTES: u64 = (BLOCKS * BLOCK_WORDS * 2) as u64;
/// The device code.
pub const CODE: u8 = 0o74;

const DONE: u16 = 0o4000;
const HEADS_MOVING: u16 = 0o2000;
const NOT_READY: u16 = 0o0200;
const BUSY: u16 = 0o0100;
const WRITE_LOCK: u16 = 0o0020;
const DRIVE_STATUS: u16 = 0o0002;
/// The bits that are errors, any of which requests like `DONE`.
const ERRORS: u16 = 0o0177;

const INTERRUPT_ENABLE: u16 = 0o0400;
const DONE_ON_SEEK: u16 = 0o0200;
const HALF_BLOCK: u16 = 0o0100;

/// The RK05's times: ten milliseconds to the next cylinder and eighty-five
/// across the pack, and 1,500 turns a minute, half of one the wait for a
/// sector on average.
const TRACK_TO_TRACK_MS: u64 = 10;
const FULL_SEEK_MS: u64 = 85;
const HALF_TURN_MS: u64 = 20;

/// A pack in a drive: the whole of it in memory, and the image its writes
/// go through to.
struct Pack {
    image: DiskImage,
    words: Vec<u16>,
}

impl Pack {
    fn new(image: DiskImage) -> Result<Pack, String> {
        let bytes = image.contents().map_err(|e| format!("{}: {e}", image.path.display()))?;
        if bytes.len() as u64 > IMAGE_BYTES || bytes.len() % 2 != 0 || bytes.is_empty() {
            return Err(format!(
                "{} is {} bytes, not an RK05 pack: one is at most {IMAGE_BYTES}, two to a word",
                image.path.display(),
                bytes.len()
            ));
        }
        let mut words = vec![0u16; BLOCKS * BLOCK_WORDS];
        for (word, pair) in words.iter_mut().zip(bytes.as_chunks::<2>().0) {
            *word = u16::from_le_bytes(*pair) & 0o7777;
        }
        Ok(Pack { image, words })
    }

    /// The whole pack as an image holds it.
    fn bytes(&self) -> Vec<u8> {
        self.words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
}

pub struct Rk8e {
    packs: [Option<Pack>; DRIVES],
    command: u16,
    status: u16,
    disk_address: u16,
    memory_address: u16,
    /// Cycles until the transfer under way is done, and how many words it
    /// moved; 0 with none.
    busy: u32,
    moved: u16,
    /// Cycles until each drive's heads are where they were sent.
    seeking: [u32; DRIVES],
    cylinder: [u16; DRIVES],
    /// Write-locked by the program, until the next INITIALIZE.
    locked: [bool; DRIVES],
    hz: u64,
    fast_io: bool,
    /// Packs a snapshot being loaded brought, until the load is known good.
    loaded: Option<Vec<Option<DiskImage>>>,
}

impl Default for Rk8e {
    fn default() -> Self {
        Self::new()
    }
}

impl Rk8e {
    pub fn new() -> Self {
        Rk8e {
            packs: [None, None, None, None],
            command: 0,
            status: 0,
            disk_address: 0,
            memory_address: 0,
            busy: 0,
            moved: 0,
            seeking: [0; DRIVES],
            cylinder: [0; DRIVES],
            locked: [false; DRIVES],
            hz: crate::cpu::pdp8::CLOCK_HZ,
            fast_io: false,
            loaded: None,
        }
    }

    /// Put a pack in a drive, or take it out. Refused if the image is not
    /// a pack, the drive keeping what it had.
    pub fn mount(&mut self, drive: usize, image: Option<DiskImage>) -> Result<(), String> {
        if drive >= DRIVES {
            return Err(format!("no RK05 drive {drive}: there are {DRIVES}, 0 to {}", DRIVES - 1));
        }
        self.packs[drive] = image.map(Pack::new).transpose()?;
        Ok(())
    }

    /// Whether a drive has a pack in it.
    pub fn has_pack(&self, drive: usize) -> bool {
        self.packs.get(drive).is_some_and(|p| p.is_some())
    }

    fn drive(&self) -> usize {
        ((self.command >> 1) & 3) as usize
    }

    /// How long the heads take to go `cylinders` cylinders, in cycles.
    fn seek_cycles(&self, cylinders: u16) -> u32 {
        if self.fast_io || cylinders == 0 {
            return 0;
        }
        let ms_1000 = TRACK_TO_TRACK_MS * 1000
            + (FULL_SEEK_MS - TRACK_TO_TRACK_MS) * 1000 * (cylinders as u64 - 1) / (CYLINDERS as u64 - 2);
        (self.hz * ms_1000 / 1_000_000) as u32
    }

    /// Start what the command register asks, at the disk address loaded.
    fn go(&mut self, function: u16, cylinder: u16, core: &mut [u16]) {
        let drive = self.drive();
        // the forms that take the header too are done as the plain ones
        let function = match function {
            1 => 0,
            5 => 4,
            f => f,
        };
        let Some(pack) = &self.packs[drive] else {
            self.status |= DONE | NOT_READY | DRIVE_STATUS;
            return;
        };
        if self.seeking[drive] > 0 || cylinder >= CYLINDERS {
            self.status |= DONE | DRIVE_STATUS;
            return;
        }
        if function == 4 && (self.locked[drive] || pack.image.write_protected) {
            self.status |= DONE | WRITE_LOCK;
            return;
        }
        let seek = self.seek_cycles(cylinder.abs_diff(self.cylinder[drive]));
        self.cylinder[drive] = cylinder;
        match function {
            2 => {
                self.locked[drive] = true;
                self.status |= DONE;
            }
            // a seek alone is done as soon as it is begun; the heads
            // arriving is another done if the command asks for one
            3 => {
                self.seeking[drive] = seek.max(1);
                self.status |= DONE;
            }
            0 | 4 => {
                self.transfer(function == 4, core);
                let turn = if self.fast_io { 0 } else { (self.hz * HALF_TURN_MS / 1000) as u32 };
                self.busy = (seek + turn).max(1);
            }
            _ => self.status |= DONE,
        }
    }

    /// Move a block, or half of one, between the pack and core: within the
    /// field the command names, the address wrapping at its end.
    fn transfer(&mut self, write: bool, core: &mut [u16]) {
        let drive = self.drive();
        let field = ((self.command >> 3) & 7) as usize;
        let block = (((self.command & 1) as usize) << 12) | self.disk_address as usize;
        let count = if self.command & HALF_BLOCK != 0 { BLOCK_WORDS / 2 } else { BLOCK_WORDS };
        let Some(pack) = self.packs[drive].as_mut() else {
            return;
        };
        let sector = &mut pack.words[block * BLOCK_WORDS..(block + 1) * BLOCK_WORDS];
        let at = |i: usize| (field << 12) | ((self.memory_address as usize + i) & 0o7777);
        if write {
            for (i, word) in sector.iter_mut().enumerate() {
                // half a block written leaves the other half zeros
                *word = if i < count { core[at(i)] & 0o7777 } else { 0 };
            }
            let bytes: Vec<u8> = sector.iter().flat_map(|w| w.to_le_bytes()).collect();
            if let Err(e) = pack.image.write_at_extending((block * BLOCK_WORDS * 2) as u64, &bytes) {
                eprintln!("RK8-E: drive {drive}: {}: {e}", pack.image.path.display());
            }
        } else {
            for (i, word) in sector.iter().take(count).enumerate() {
                core[at(i)] = *word;
            }
        }
        self.moved = count as u16;
    }
}

impl Device8 for Rk8e {
    fn name(&self) -> &'static str {
        "the disk control (RK8-E)"
    }

    fn tag(&self) -> [u8; 4] {
        *b"RK8E"
    }

    fn codes(&self) -> Vec<u8> {
        vec![CODE]
    }

    fn iot(&mut self, instruction: u16, ac: u16, core: &mut [u16]) -> (u16, bool) {
        // every command but DSKP and DRST waits on a transfer under way,
        // and says so in the status instead of being done
        let busy = self.busy > 0;
        match instruction & 7 {
            0 => return (ac, false),
            1 => return (ac, self.status & (DONE | ERRORS) != 0),
            2 => {
                self.status = 0;
                match ac & 3 {
                    0 if busy => self.status |= BUSY,
                    1 => {
                        self.command = 0;
                        self.memory_address = 0;
                        self.disk_address = 0;
                        self.busy = 0;
                        self.seeking = [0; DRIVES];
                    }
                    2 if busy => self.status |= BUSY,
                    2 => self.go(3, 0, core),
                    _ => {}
                }
            }
            3 if busy => self.status |= BUSY,
            3 => {
                self.disk_address = ac;
                let cylinder = ((self.command & 1) << 7) | (ac >> 5);
                self.go(self.command >> 9, cylinder, core);
            }
            4 if busy => self.status |= BUSY,
            4 => self.memory_address = ac,
            5 => {
                self.status &= !(HEADS_MOVING | NOT_READY);
                let drive = self.drive();
                if self.packs[drive].is_none() {
                    self.status |= NOT_READY;
                }
                if self.seeking[drive] > 0 {
                    self.status |= HEADS_MOVING;
                }
                return (self.status, false);
            }
            6 if busy => self.status |= BUSY,
            6 => {
                self.command = ac;
                self.status = 0;
            }
            _ => {}
        }
        (0, false)
    }

    fn poll(&mut self, cycles: u32) -> bool {
        let cycles = cycles.max(1);
        if self.busy > 0 {
            self.busy = self.busy.saturating_sub(cycles);
            if self.busy == 0 {
                self.memory_address = (self.memory_address + self.moved) & 0o7777;
                self.status |= DONE;
            }
        }
        for drive in 0..DRIVES {
            if self.seeking[drive] > 0 {
                self.seeking[drive] = self.seeking[drive].saturating_sub(cycles);
                if self.seeking[drive] == 0 && self.command & DONE_ON_SEEK != 0 && drive == self.drive() {
                    self.status |= DONE;
                }
            }
        }
        self.command & INTERRUPT_ENABLE != 0 && self.status & (DONE | ERRORS) != 0
    }

    fn initialize(&mut self) {
        self.command = 0;
        self.status = 0;
        self.disk_address = 0;
        self.memory_address = 0;
        self.busy = 0;
        self.seeking = [0; DRIVES];
        self.cylinder = [0; DRIVES];
        self.locked = [false; DRIVES];
    }

    fn set_pacing_hz(&mut self, hz: u64) {
        self.hz = hz;
    }

    fn set_fast_io(&mut self) {
        self.fast_io = true;
    }

    fn change_disk(&mut self, drive: usize, image: Option<DiskImage>) -> Option<Result<(), String>> {
        Some(self.mount(drive, image))
    }

    fn save_disk(&self, drive: usize, path: &Path) -> Option<Result<(), String>> {
        Some(match self.packs.get(drive) {
            Some(Some(pack)) => crate::snapshot::write_new_file(path, &pack.bytes()),
            Some(None) => Err(format!("RK05 drive {drive} is empty")),
            None => Err(format!("no RK05 drive {drive}")),
        })
    }

    fn save(&self, w: &mut Writer) {
        let Rk8e {
            packs,
            command,
            status,
            disk_address,
            memory_address,
            busy,
            moved,
            seeking,
            cylinder,
            locked,
            hz: _session_pacing,
            fast_io: _session_flag,
            loaded: _mid_load,
        } = self;
        for v in [command, status, disk_address, memory_address, moved] {
            w.u16(*v);
        }
        w.u32(*busy);
        for drive in 0..DRIVES {
            w.u32(seeking[drive]);
            w.u16(cylinder[drive]);
            w.bool(locked[drive]);
            // the pack whole: a restore brings it back in memory
            w.opt(&packs[drive], |w, pack| {
                w.str(&pack.image.path.display().to_string());
                w.bool(pack.image.write_protected);
                w.bytes(&pack.bytes());
            });
        }
    }

    /// Each drive gets the pack the snapshot held, in memory and
    /// copy-on-write, once the whole snapshot is known good: a restore
    /// never writes into a file the user owns.
    fn load(&mut self, r: &mut Reader) -> Result<(), String> {
        for v in [&mut self.command, &mut self.status, &mut self.disk_address, &mut self.memory_address, &mut self.moved]
        {
            *v = r.u16()?;
        }
        self.busy = r.u32()?;
        let mut packs = Vec::with_capacity(DRIVES);
        for drive in 0..DRIVES {
            self.seeking[drive] = r.u32()?;
            self.cylinder[drive] = r.u16()?;
            self.locked[drive] = r.bool()?;
            packs.push(r.opt(|r| {
                let path = std::path::PathBuf::from(r.str()?);
                let write_protected = r.bool()?;
                Ok(DiskImage::in_memory(path, r.bytes()?.to_vec(), write_protected))
            })?);
        }
        self.loaded = (!r.keeps_disks()).then_some(packs);
        Ok(())
    }

    fn commit_loaded(&mut self) {
        for (drive, image) in self.loaded.take().into_iter().flatten().enumerate() {
            // a snapshot's own pack is a pack: this cannot be refused
            self.packs[drive] = image.and_then(|i| Pack::new(i).ok());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A scratch pack file of `blocks` blocks, block n's words all n + 1.
    fn pack_file(name: &str, blocks: usize) -> PathBuf {
        let path = std::env::temp_dir().join(format!("emu-rk8e-{name}-{}", std::process::id()));
        let mut bytes = Vec::new();
        for block in 0..blocks {
            for _ in 0..BLOCK_WORDS {
                bytes.extend(((block + 1) as u16).to_le_bytes());
            }
        }
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn control(path: &Path) -> Rk8e {
        let mut rk = Rk8e::new();
        rk.set_fast_io();
        rk.mount(0, Some(DiskImage::open(path.to_path_buf()).unwrap())).unwrap();
        rk
    }

    fn core() -> Vec<u16> {
        vec![0; 0o100000]
    }

    /// The whole of a read as a program does it: the address, the command,
    /// the disk address and go, then DSKP until it is done.
    fn read(rk: &mut Rk8e, core: &mut [u16], command: u16, address: u16, block: u16) {
        rk.iot(0o6744, address, core);
        rk.iot(0o6746, command, core);
        rk.iot(0o6743, block, core);
        rk.poll(1);
        assert!(rk.iot(0o6741, 0, core).1, "done");
    }

    #[test]
    fn a_block_is_read_into_the_field_the_command_names() {
        let path = pack_file("read", 40);
        let (mut rk, mut core) = (control(&path), core());
        read(&mut rk, &mut core, 0, 0o400, 3);
        assert!(core[0o400..0o1000].iter().all(|w| *w == 4), "block 3 is fours");
        assert_eq!(core[0o1000], 0);
        assert_eq!(rk.iot(0o6745, 0, &mut core).0, DONE, "DRST: done and nothing else");
        // the memory address moved past what was read, and the field is
        // bits 6-8 of the command
        read(&mut rk, &mut core, 0o0030, 0o7700, 37);
        assert!(core[0o37700..0o40000].iter().all(|w| *w == 38));
        assert!(core[0o30000..0o30300].iter().all(|w| *w == 38), "and wraps in its field");
        assert_eq!(core[0o40000], 0);
        // half a block is 128 words
        let mut fresh = self::core();
        read(&mut rk, &mut fresh, HALF_BLOCK, 0, 1);
        assert_eq!((fresh[0o177], fresh[0o200]), (2, 0));
        std::fs::remove_file(&path).ok();
    }

    /// Past the end of a short image is zeros, and a write there lengthens
    /// the file to hold it.
    #[test]
    fn a_short_image_reads_zeros_and_grows_under_a_write() {
        let path = pack_file("short", 2);
        let (mut rk, mut core) = (control(&path), core());
        core[0o200] = 0o7777;
        read(&mut rk, &mut core, 0, 0o200, 5);
        assert_eq!(core[0o200], 0);
        for (i, w) in core[0o1000..0o1400].iter_mut().enumerate() {
            *w = i as u16;
        }
        // function 4 is write
        rk.iot(0o6744, 0o1000, &mut core);
        rk.iot(0o6746, 0o4000, &mut core);
        rk.iot(0o6743, 5, &mut core);
        rk.poll(1);
        let file = std::fs::read(&path).unwrap();
        assert_eq!(file.len(), 6 * BLOCK_WORDS * 2, "the file reaches the block written");
        assert_eq!(&file[5 * 512 + 2..5 * 512 + 6], &[1, 0, 2, 0]);
        assert!(file[2 * 512..5 * 512].iter().all(|b| *b == 0), "and what is between is zeros");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn an_empty_drive_a_bad_cylinder_and_a_lock_are_errors() {
        let path = pack_file("errors", 2);
        let (mut rk, mut core) = (control(&path), core());
        // drive 1 has no pack
        rk.iot(0o6746, 0o0002, &mut core);
        rk.iot(0o6743, 0, &mut core);
        assert!(rk.iot(0o6741, 0, &mut core).1);
        assert_eq!(rk.iot(0o6745, 0, &mut core).0, DONE | NOT_READY | DRIVE_STATUS);
        // cylinder 203 is past the pack: the high bit, and 113 octal in
        // the address's top seven
        rk.iot(0o6746, 0o0001, &mut core);
        rk.iot(0o6743, 0o4540, &mut core);
        assert_eq!(rk.iot(0o6745, 0, &mut core).0, DONE | DRIVE_STATUS);
        // function 2 write-locks the drive, and a write then says so
        rk.iot(0o6746, 0o2000, &mut core);
        rk.iot(0o6743, 0, &mut core);
        rk.iot(0o6746, 0o4000, &mut core);
        rk.iot(0o6743, 0, &mut core);
        assert_eq!(rk.iot(0o6745, 0, &mut core).0, DONE | WRITE_LOCK);
        rk.initialize();
        rk.iot(0o6746, 0o4000, &mut core);
        rk.iot(0o6743, 0, &mut core);
        rk.poll(1);
        assert_eq!(rk.iot(0o6745, 0, &mut core).0, DONE, "INITIALIZE lifts the lock");
        // what is not a pack is not mounted, and the drive keeps its own
        let odd = std::env::temp_dir().join(format!("emu-rk8e-odd-{}", std::process::id()));
        std::fs::write(&odd, [0u8; 3]).unwrap();
        assert!(rk.mount(0, Some(DiskImage::open(odd.clone()).unwrap())).unwrap_err().contains("not an RK05 pack"));
        assert!(rk.has_pack(0));
        assert!(rk.mount(4, None).is_err());
        std::fs::remove_file(&odd).ok();
        std::fs::remove_file(&path).ok();
    }

    /// Without fast-io the done flag follows the seek and half a turn, and
    /// with the interrupt enabled it requests; a command meanwhile is
    /// refused as busy.
    #[test]
    fn done_follows_the_seek_and_the_turn() {
        let path = pack_file("timing", 2);
        let mut rk = Rk8e::new();
        rk.mount(0, Some(DiskImage::open(path.clone()).unwrap())).unwrap();
        let mut core = core();
        rk.iot(0o6746, INTERRUPT_ENABLE, &mut core);
        rk.iot(0o6743, 1, &mut core);
        assert_eq!(core[0], 2, "the words are there at once");
        assert!(!rk.poll(199_999) && !rk.iot(0o6741, 0, &mut core).1, "20 ms: half a turn, no seek");
        rk.iot(0o6744, 0o100, &mut core);
        assert_eq!(rk.iot(0o6745, 0, &mut core).0, BUSY, "DLCA while busy");
        assert!(rk.iot(0o6741, 0, &mut core).1, "which is an error, and skips");
        rk.iot(0o6742, 3, &mut core);
        assert!(rk.poll(1), "done, and the interrupt");
        // a seek across the pack is 85 ms more
        assert_eq!(rk.seek_cycles(202), 850_000);
        assert_eq!(rk.seek_cycles(1), 100_000);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_pack_round_trips_a_snapshot_into_memory() {
        let path = pack_file("snap", 3);
        let (mut rk, mut core) = (control(&path), core());
        read(&mut rk, &mut core, 0, 0, 2);
        let mut w = Writer::new();
        rk.save(&mut w);
        let bytes = w.into_bytes();
        let mut back = Rk8e::new();
        back.set_fast_io();
        back.load(&mut Reader::new(&bytes)).unwrap();
        assert!(!back.has_pack(0), "not until the load is known good");
        back.commit_loaded();
        assert!(back.has_pack(0) && !back.has_pack(1));
        // a write to the restored pack stays in memory: the file is as it was
        let before = std::fs::read(&path).unwrap();
        core[0] = 0o1234;
        back.iot(0o6744, 0, &mut core);
        back.iot(0o6746, 0o4000, &mut core);
        back.iot(0o6743, 0, &mut core);
        back.poll(1);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let mut fresh = self::core();
        read(&mut back, &mut fresh, 0, 0, 0);
        assert_eq!(fresh[0], 0o1234);
        // and savedisk writes it out to a new file only
        let out = std::env::temp_dir().join(format!("emu-rk8e-out-{}", std::process::id()));
        std::fs::remove_file(&out).ok();
        back.save_disk(0, &out).unwrap().unwrap();
        assert_eq!(std::fs::read(&out).unwrap().len() as u64, IMAGE_BYTES);
        assert!(back.save_disk(0, &out).unwrap().is_err());
        std::fs::remove_file(&out).ok();
        std::fs::remove_file(&path).ok();
    }
}
