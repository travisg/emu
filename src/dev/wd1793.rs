// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Western Digital WD1793 floppy disk controller (Kaypro II).
//!
//! Port of `dev/wd1793.{h,cpp}`. Restore, Seek, Read Sector, Write Sector,
//! Read Address, Write Track and Force Interrupt do what they say; Read
//! Track completes with an interrupt and nothing read, and Step does not
//! move the head. A written sector goes through to the image when its last
//! byte is in -- to the file, or to the in-memory copy of a disk mounted
//! copy-on-write ([`DiskImage`]). A write-protected disk -- a file that
//! could only be opened read-only -- shows Write Protect in the status
//! register, and a Write Sector or Write Track to it ends at once with that
//! bit set and nothing transferred, as on the chip. On the Kaypro the rom's
//! write loop then runs through its 512 `HALT`s on the refusal's standing
//! INTRQ, each a fresh NMI edge (see `system/kaypro`), writing nothing, and
//! CP/M reports `Bdos Err On B: Bad Sector`.
//!
//! The image geometry is fixed to the Kaypro II single-sided format the C++
//! assumes: 40 tracks x 10 sectors x 512 bytes, sectors numbered from 0.
//!
//! Write Track formats the track the head is on. The chip runs a
//! revolution, index to index -- 6,250 byte times -- taking a byte from the
//! data register each byte time and writing a zero with Lost Data when the
//! guest has not given one, so a formatter that hands over less than a
//! track (FORMAT.COM gives 6,082 bytes) still gets its INTRQ at the index.
//! At the index the stream is read as the disk would have it in MFM: an ID
//! field and the data field after it are one sector, written to the image
//! at the sector the ID names. The image has only the data, so an ID it
//! cannot hold -- another track, a sector past 9, a size other than 512 --
//! and a sector the track did not format are reported on the terminal and
//! leave the image as it was there. The interleave is lost with the IDs,
//! which a read never sees: the sector is found the moment it is asked
//! for.
//!
//! Two drives hang off the chip, A and B, and the machine's latch selects
//! one (or neither: not ready). Either may be empty, and the window's drive
//! doors swap images at run time through `mount`. The chip has one track
//! register between them, as the real one does -- the BIOS re-seeks after a
//! drive change. What the bay window shows -- the image in each slot, and
//! the drive's front light -- is published through an attached
//! [`DriveBayState`]. The light is the drive's select line gated by the
//! motor: the Tandon lights it from DRIVE SELECT, but the Kaypro's BIOS
//! leaves the last drive selected between accesses and only drops the
//! motor bit, and on the machine the light goes out with the motors.
//!
//! # Timing
//!
//! On the Kaypro the chip's INTRQ and DRQ reach the Z80's NMI while it is
//! halted, and the rom's transfer loops are `HALT; INI; JR NZ`: sleep until
//! the byte's DRQ, take it, sleep again. The bytes come at the bit rate:
//! 32 us each at the Kaypro's 250 kbit/s MFM, 80 cycles of its 2.5 MHz --
//! the real chip's spacing. The completion INTRQ follows the last byte by
//! the two CRC bytes' time, Type I commands complete after their stepping
//! at the command's step rate (at least one byte time, the chip's own
//! overhead), Force Interrupt's interrupt takes a byte time too, and Write
//! Track a revolution. Nothing else is timed: the sector is found the
//! moment it is asked for, with no rotation and no head settle.
//!
//! The cycles arrive through `tick`, from the machine's interrupt poll, and
//! the rate they are issued at through `set_pacing_hz` (the resolved
//! `--throttle`), as for the SIO.
//!
//! Under `--fast-io` (`set_fast_io`) each time is a cycle and stepping
//! none, so a transfer runs as fast as the guest's loop takes its bytes,
//! which it can: a sector's next byte waits for the guest to take the last.
//! Write Track cannot be shortened that way, because the chip writes a
//! revolution whether or not the guest keeps up. There each byte slot waits
//! for the guest's byte instead, and a DRQ left unanswered for a byte time
//! at the machine's own clock (`FAST_IO_BYTE_WAIT`) means the guest has
//! stopped writing: the rest of the revolution goes down as zeros with
//! Lost Data at once, as it would have one byte time at a time.

use crate::console::{DiskImage, DriveBayState, DRIVE_BAYS};

use std::path::Path;

const TRACKS: u32 = 40;
const SECTORS_PER_TRACK: u32 = 10;
const SECTOR_SIZE: usize = 512;
/// The size of an image in the fixed geometry, which is what a file has
/// to be to go in a drive.
pub const IMAGE_SIZE: u64 = TRACKS as u64 * SECTORS_PER_TRACK as u64 * SECTOR_SIZE as u64;

/// Drives on the chip. The bay window draws exactly this many.
pub const DRIVES: usize = DRIVE_BAYS;

/// Status reads toggle the index pulse bit every this many reads, so a Type I
/// poll loop sees the disk "spinning".
const INDEX_PULSE_PERIOD: u32 = 64;

/// A byte's time on the disk: 32 us at 250 kbit/s MFM.
const BYTE_MICROS: u64 = 32;
/// A revolution in byte times: 200 ms at 300 rpm, 32 us a byte. Write
/// Track runs from index to index whatever the guest sends.
const TRACK_BYTES: u32 = 6250;
/// Under `--fast-io`, how long a Write Track waits on an unanswered DRQ
/// before taking the guest to have stopped: a byte time at the Kaypro's
/// clock, in machine cycles whatever the pacing.
const FAST_IO_BYTE_WAIT: u32 = (crate::system::kaypro::CLOCK_HZ * BYTE_MICROS / 1_000_000) as u32;
/// The Type I step rates, WD1793 with the 1 MHz clock a 5.25" drive uses,
/// by the command's low two bits (datasheet table): 6, 12, 20 and 30 ms.
const STEP_RATE_MS: [u64; 4] = [6, 12, 20, 30];

// status register bits
const STATUS_BUSY: u8 = 1 << 0;
const STATUS_INDEX_OR_DRQ: u8 = 1 << 1;
const STATUS_TRACK0: u8 = 1 << 2;
/// The same bit in Type II and III status.
const STATUS_LOST_DATA: u8 = 1 << 2;
const STATUS_RECORD_NOT_FOUND: u8 = 1 << 4;
const STATUS_WRITE_FAULT: u8 = 1 << 5;
const STATUS_WRITE_PROTECT: u8 = 1 << 6;
const STATUS_NOT_READY: u8 = 1 << 7;

/// A Write Track between its command and the index that ends it.
struct TrackWrite {
    /// The head's track when it began, which the sectors land on.
    track: u8,
    /// The first byte is in: the track is being written.
    started: bool,
    /// The data register holds a byte the next byte time will take.
    loaded: bool,
    /// The bytes as the data register handed them over, `F5`-`F7` and
    /// all, lost bytes as their zeros.
    stream: Vec<u8>,
    /// Byte times of the revolution gone, an `F7`'s CRC taking two.
    used: u32,
    /// Cycles left for the first byte; past them the command ends with
    /// Lost Data.
    first_byte_in: u32,
}

pub struct Wd1793 {
    status: u8,
    track: u8,
    sector: u8,
    data: u8,
    command: u8,

    intrq: bool,
    drq: bool,
    index_pulse: bool,
    /// The C++ keeps this counter in a function-local `static`; there is only
    /// ever one controller so a field is equivalent.
    index_counter: u32,
    /// The drive the machine's latch has selected, if any.
    selected: Option<usize>,
    /// The latch's motor bit: with it off the selected drive's light is
    /// out.
    motor: bool,

    sector_index: usize,
    buffer_count: usize,
    sector_bytes: [u8; SECTOR_SIZE],
    /// A Write Sector in progress: the data register takes the bytes.
    writing: bool,
    /// The drive that write goes to, taken when it starts; a disk change
    /// there drops it. A Write Track's too.
    write_drive: Option<usize>,
    /// A Write Track in progress.
    track_write: Option<TrackWrite>,

    /// Cycles until DRQ rises for the next byte; 0 when none is due.
    drq_in: u32,
    /// Cycles until the command completes with INTRQ; 0 when none is due.
    intrq_in: u32,
    /// The rate machine cycles are issued at, for the times above.
    pacing_hz: u64,
    /// `--fast-io`: the times above are a cycle each.
    fast_io: bool,

    /// The disk in each drive, with the path it came from for the bay's
    /// label.
    images: [Option<DiskImage>; DRIVES],
    /// The bay window's lamps and labels, when there is a window.
    bay: Option<DriveBayState>,
    /// The disks a snapshot load read, until `commit_loaded` puts them in.
    loaded: Option<Vec<Option<DiskImage>>>,
}

impl Default for Wd1793 {
    fn default() -> Self {
        Self::new()
    }
}

impl Wd1793 {
    pub fn new() -> Self {
        Wd1793 {
            status: 0,
            track: 0,
            sector: 0,
            data: 0,
            command: 0,
            intrq: false,
            drq: false,
            index_pulse: false,
            index_counter: 0,
            selected: Some(0),
            motor: true,
            sector_index: 0,
            buffer_count: 0,
            sector_bytes: [0; SECTOR_SIZE],
            writing: false,
            write_drive: None,
            track_write: None,
            drq_in: 0,
            intrq_in: 0,
            pacing_hz: crate::system::kaypro::CLOCK_HZ,
            fast_io: false,
            images: [None, None],
            bay: None,
            loaded: None,
        }
    }

    /// Attach the bay window's state. Syncs the labels from whatever is
    /// already mounted, so it does not matter whether the images went in
    /// first.
    pub fn attach_bay(&mut self, bay: DriveBayState) {
        for (drive, image) in self.images.iter().enumerate() {
            bay.set_mounted(drive, image.as_ref().map(|i| i.path.clone()));
        }
        self.bay = Some(bay);
    }

    /// Pace the byte and step times against `pacing_hz` cycles to the
    /// second, the resolved `--throttle`.
    pub fn set_pacing_hz(&mut self, pacing_hz: u64) {
        self.pacing_hz = pacing_hz;
    }

    /// Bytes as fast as the guest takes them, no stepping time, and Write
    /// Track's revolution paced by the guest (module doc).
    pub fn set_fast_io(&mut self) {
        self.fast_io = true;
    }

    fn byte_cycles(&self) -> u32 {
        if self.fast_io {
            return 1;
        }
        (self.pacing_hz * BYTE_MICROS / 1_000_000).max(1) as u32
    }

    fn ms_cycles(&self, ms: u64) -> u32 {
        if self.fast_io {
            return 0;
        }
        (self.pacing_hz * ms / 1000) as u32
    }

    /// How long a Write Track waits for its first byte: a revolution.
    fn revolution_cycles(&self) -> u32 {
        let byte = if self.fast_io { FAST_IO_BYTE_WAIT } else { self.byte_cycles() };
        TRACK_BYTES.saturating_mul(byte)
    }

    /// Advance by `elapsed` machine cycles: a byte becomes due, a command
    /// completes.
    pub fn tick(&mut self, elapsed: u32) {
        if let Some(bay) = &self.bay {
            bay.advance(elapsed);
            if let (Some(drive), true) = (self.selected, self.motor) {
                bay.charge(drive, elapsed);
            }
        }
        // the completion first: a Write Track that reaches its index here
        // completes from now, not from the start of `elapsed`
        if self.intrq_in > 0 {
            self.intrq_in = self.intrq_in.saturating_sub(elapsed);
            if self.intrq_in == 0 {
                self.intrq = true;
                self.status &= !STATUS_BUSY;
            }
        }
        if self.track_write.is_some() {
            self.tick_track_write(elapsed);
        } else if self.drq_in > 0 {
            self.drq_in = self.drq_in.saturating_sub(elapsed);
            if self.drq_in == 0 {
                self.drq = true;
            }
        }
    }

    /// A Write Track's revolution: DRQ for the first byte, which may come
    /// any time before the index; then a byte time per byte, each taking
    /// what the data register holds -- or, with nothing there, a zero and
    /// Lost Data, as the chip substitutes -- and asking for the next, until
    /// the index comes round again.
    fn tick_track_write(&mut self, elapsed: u32) {
        let byte = self.byte_cycles();
        let mut left = elapsed;
        while let Some(tw) = &mut self.track_write {
            if !tw.started {
                if self.drq_in > 0 {
                    self.drq_in = self.drq_in.saturating_sub(left);
                    self.drq |= self.drq_in == 0;
                }
                tw.first_byte_in = tw.first_byte_in.saturating_sub(left);
                if tw.first_byte_in == 0 {
                    // the index came round with nothing to write
                    self.track_write = None;
                    self.write_drive = None;
                    self.drq = false;
                    self.status |= STATUS_LOST_DATA;
                    self.complete_in(byte);
                }
                return;
            }
            if self.fast_io {
                self.fast_track_slot(left);
                return;
            }
            if self.drq_in > left {
                self.drq_in -= left;
                return;
            }
            left -= self.drq_in;
            let b = if tw.loaded {
                self.data
            } else {
                self.status |= STATUS_LOST_DATA;
                0
            };
            tw.loaded = false;
            tw.stream.push(b);
            let cost = if b == 0xf7 { 2 } else { 1 };
            tw.used += cost;
            if tw.used >= TRACK_BYTES {
                self.end_track_write();
                self.complete_in(byte);
                return;
            }
            self.drq = true;
            self.drq_in = cost * byte;
        }
    }

    /// A Write Track's slot under `--fast-io`: the guest's byte as soon as
    /// it is there, or, after `FAST_IO_BYTE_WAIT` with none, the rest of the
    /// revolution as zeros.
    fn fast_track_slot(&mut self, elapsed: u32) {
        let Some(tw) = &mut self.track_write else {
            return;
        };
        if tw.loaded {
            tw.loaded = false;
            tw.stream.push(self.data);
            tw.used += if self.data == 0xf7 { 2 } else { 1 };
            if tw.used < TRACK_BYTES {
                self.drq = true;
                self.drq_in = FAST_IO_BYTE_WAIT;
                return;
            }
        } else if self.drq_in > elapsed {
            self.drq_in -= elapsed;
            return;
        } else {
            let rest = TRACK_BYTES.saturating_sub(tw.used);
            tw.stream.extend(std::iter::repeat_n(0, rest as usize));
            tw.used = TRACK_BYTES;
            self.status |= STATUS_LOST_DATA;
        }
        self.end_track_write();
        self.complete_in(self.byte_cycles());
    }

    /// Put what a Write Track wrote on the disk: at the index, or where a
    /// new command cuts it short, whose sectors written whole are on the
    /// disk as on a real one.
    fn end_track_write(&mut self) {
        let Some(tw) = self.track_write.take() else {
            return;
        };
        self.drq = false;
        self.drq_in = 0;
        let drive = self.write_drive.take();
        if let Err(bit) = self.format_track(drive, tw.track, &tw.stream) {
            self.status |= bit;
        }
    }

    /// Write the sectors `stream` formats onto `track` of `drive`'s
    /// image. The image holds data and nothing else -- no ID fields, no
    /// gaps -- so a sector lands only where its ID says what the image's
    /// geometry would have it say (this track, sectors 0-9, 512 bytes);
    /// anything else, and a sector the track left out, is reported and the
    /// image keeps what it had there. Err is the status bit of a write the
    /// file refused.
    fn format_track(&mut self, drive: Option<usize>, track: u8, stream: &[u8]) -> Result<(), u8> {
        // a disk changed under the write: it lands on neither
        let Some(image) = drive.and_then(|d| self.images[d].as_mut()) else {
            return Ok(());
        };
        let mut formatted = [false; SECTORS_PER_TRACK as usize];
        let mut odd = Vec::new();
        for s in formatted_sectors(stream) {
            // an ID with no data field after it is a sector nothing reads
            let Some(data) = s.data else {
                continue;
            };
            let offset = sector_offset(track as u32, s.sector as u32);
            let Some(offset) = offset.filter(|_| s.track == track && s.size_code == 2) else {
                odd.push(format!("{}/{}/{}", s.track, s.sector, s.size_code));
                continue;
            };
            image.write_at(offset, &data).map_err(|_| STATUS_WRITE_FAULT)?;
            formatted[s.sector as usize] = true;
        }
        if !odd.is_empty() {
            println!(
                "WD1793: Write Track (track {track}): IDs a Kaypro II image cannot hold (track/sector/size code {}), left out",
                odd.join(" ")
            );
        }
        let missing: Vec<String> =
            formatted.iter().enumerate().filter(|(_, &f)| !f).map(|(s, _)| s.to_string()).collect();
        if !missing.is_empty() && (track as u32) < TRACKS {
            println!(
                "WD1793: Write Track (track {track}): sector{} {} not formatted; the image keeps what was there",
                if missing.len() > 1 { "s" } else { "" },
                missing.join(" ")
            );
        }
        Ok(())
    }

    /// Complete the command with INTRQ after `cycles`.
    fn complete_in(&mut self, cycles: u32) {
        self.intrq_in = cycles.max(1);
    }

    /// The next byte of a transfer: DRQ after a byte time, or, past the
    /// last one, the completion after the CRC's two.
    fn next_byte(&mut self) {
        self.drq = false;
        if self.sector_index >= self.buffer_count {
            if self.writing {
                if let Err(bit) = self.write_sector_to_image() {
                    println!("WD1793: Write Sector failed (track {} sector {})", self.track, self.sector);
                    self.status |= bit;
                }
            }
            self.writing = false;
            self.complete_in(2 * self.byte_cycles());
        } else {
            self.drq_in = self.byte_cycles();
        }
    }

    /// Put a disk image in `drive` at startup, copy-on-write if
    /// `copy_on_write`. A missing image is not fatal -- as in the C++, the
    /// drive just reports Not Ready and reads come back as `0xe5` filler --
    /// so this reports rather than errors.
    pub fn load_image(&mut self, drive: usize, path: &Path, copy_on_write: bool) -> bool {
        let path = path.to_path_buf();
        let image = if copy_on_write { DiskImage::open_copy_on_write(path.clone()) } else { DiskImage::open(path.clone()) };
        match image {
            Ok(image) => {
                println!("WD1793: drive {}: loaded image '{}'{}", drive_letter(drive), path.display(), image_note(&image));
                self.mount(drive, Some(image));
                true
            }
            Err(e) => {
                println!("WD1793: drive {}: failed to open image '{}': {e}", drive_letter(drive), path.display());
                self.mount(drive, None);
                false
            }
        }
    }

    /// Change the disk in `drive`: `image` goes in, or `None` leaves it
    /// empty. A read in flight keeps the sector it already read; a write
    /// in flight to this drive keeps its pace but lands on neither disk,
    /// and ends with Record Not Found. The next transfer finds whatever is
    /// in the slot now, as with a real disk pulled mid-run.
    pub fn mount(&mut self, drive: usize, image: Option<DiskImage>) {
        if self.write_drive == Some(drive) {
            self.write_drive = None;
        }
        if let Some(bay) = &self.bay {
            bay.set_mounted(drive, image.as_ref().map(|i| i.path.clone()));
        }
        self.images[drive] = image;
    }

    pub fn has_image(&self, drive: usize) -> bool {
        self.images[drive].is_some()
    }

    /// The INTRQ output line. On the Kaypro INTRQ and DRQ are ORed onto
    /// the Z80's NMI (`nmi_line`) rather than appearing in a readable port
    /// -- the system latch at 0x1c reads back what was written, see
    /// `system/kaypro.rs`.
    pub fn interrupt_pending(&self) -> bool {
        self.intrq
    }

    /// The DRQ output line; see `interrupt_pending`.
    pub fn data_ready(&self) -> bool {
        self.drq
    }

    /// What the Kaypro puts on the Z80's NMI pin: INTRQ or DRQ.
    pub fn nmi_line(&self) -> bool {
        self.intrq || self.drq
    }

    /// The machine's drive select: which drive's select line is asserted,
    /// or none, and whether the motors are on. The selected drive's light
    /// is lit for as long as both hold.
    pub fn select(&mut self, drive: Option<usize>, motor: bool) {
        self.selected = drive;
        self.motor = motor;
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Register read: 0 status, 1 track, 2 sector, 3 data.
    pub fn read(&mut self, reg: u8) -> u8 {
        match reg {
            0 => {
                let mut val = self.status;

                // not ready if no drive is selected, the selected one is
                // empty, or the motors are off (READY needs the spindle)
                if !self.motor || !self.selected.is_some_and(|d| self.images[d].is_some()) {
                    val |= STATUS_NOT_READY;
                }

                if self.command & 0x80 == 0 {
                    // Type I (or IV) context: bit 1 is index pulse, bit 2 is
                    // track 0
                    if self.track == 0 {
                        val |= STATUS_TRACK0;
                    }
                    if self.selected_image().is_some_and(|i| i.write_protected) {
                        val |= STATUS_WRITE_PROTECT;
                    }
                    self.index_counter += 1;
                    if self.index_counter > INDEX_PULSE_PERIOD {
                        self.index_pulse = !self.index_pulse;
                        self.index_counter = 0;
                    }
                    if self.index_pulse {
                        val |= STATUS_INDEX_OR_DRQ;
                    }
                } else if self.drq {
                    // Type II/III context: bit 1 is DRQ
                    val |= STATUS_INDEX_OR_DRQ;
                }

                // reading status clears the interrupt
                self.intrq = false;
                val
            }
            1 => self.track,
            2 => self.sector,
            3 => {
                if self.drq && !self.writing && self.sector_index < self.buffer_count {
                    let val = self.sector_bytes[self.sector_index];
                    self.sector_index += 1;
                    self.next_byte();
                    val
                } else {
                    self.data
                }
            }
            _ => 0,
        }
    }

    /// Register write: 0 command, 1 track, 2 sector, 3 data.
    pub fn write(&mut self, reg: u8, val: u8) {
        match reg {
            0 => {
                self.command = val;
                self.process_command();
            }
            1 => self.track = val,
            2 => self.sector = val,
            3 => {
                self.data = val;
                if let Some(tw) = &mut self.track_write {
                    // the next byte time takes it; the first starts the track
                    tw.loaded = true;
                    self.drq = false;
                    if !tw.started {
                        tw.started = true;
                        self.drq_in = self.byte_cycles();
                    }
                } else if self.drq && self.writing && self.sector_index < self.buffer_count {
                    // a Write Sector's byte, into the buffer the last one
                    // flushes
                    self.sector_bytes[self.sector_index] = val;
                    self.sector_index += 1;
                    self.next_byte();
                }
            }
            _ => {}
        }
    }

    /// Start a transfer of `count` bytes through DRQ, the first due a byte
    /// time from now.
    fn start_transfer(&mut self, count: usize, writing: bool) {
        self.status = STATUS_BUSY;
        self.sector_index = 0;
        self.buffer_count = count;
        self.writing = writing;
        self.write_drive = if writing { self.selected } else { None };
        self.drq = false;
        self.drq_in = self.byte_cycles();
    }

    fn process_command(&mut self) {
        let cmd = self.command & 0xf0;
        // a command write clears INTRQ and supersedes whatever was due,
        // a Write Track's revolution included
        self.end_track_write();
        self.intrq = false;
        self.intrq_in = 0;
        self.drq_in = 0;

        if self.command & 0x80 == 0 {
            // Type I: the stepping takes its time, at the command's step
            // rate, and the chip's own overhead is a byte time at least
            let from = self.track;
            match cmd {
                // restore: seek to track 0
                0x00 => self.track = 0,
                // seek: the target track is in the data register
                0x10 => self.track = self.data,
                // step in/out and friends: complete without moving
                _ => {}
            }
            let steps = from.abs_diff(self.track) as u64;
            let stepping = self.ms_cycles(steps * STEP_RATE_MS[(self.command & 0x03) as usize]);
            self.status = STATUS_BUSY;
            self.complete_in(stepping.max(self.byte_cycles()));
        } else if self.command & 0xe0 == 0x80 {
            // Type II: read sector (0x80..=0x9f)
            if !self.read_sector_from_image() {
                println!(
                    "WD1793: Read Sector failed (track {} sector {}), filling with 0xe5",
                    self.track, self.sector
                );
                self.sector_bytes.fill(0xe5);
            }
            self.start_transfer(SECTOR_SIZE, false);
        } else if self.command & 0xe0 == 0xa0 {
            // Type II: write sector (0xa0..=0xbf). A protected disk ends
            // the command before the first DRQ.
            if self.selected_image().is_some_and(|i| i.write_protected) {
                self.status = STATUS_BUSY | STATUS_WRITE_PROTECT;
                self.complete_in(self.byte_cycles());
            } else {
                self.start_transfer(SECTOR_SIZE, true);
            }
        } else if cmd == 0xc0 {
            // Type III: read address -- hand back a synthetic ID field
            self.sector_bytes[0] = self.track;
            self.sector_bytes[1] = 0; // side 0
            self.sector_bytes[2] = self.sector;
            self.sector_bytes[3] = 2; // 512-byte sectors
            self.sector_bytes[4] = 0; // crc
            self.sector_bytes[5] = 0; // crc
            self.start_transfer(6, false);
        } else if cmd == 0xd0 {
            // Type IV: force interrupt. A zero condition field means terminate
            // with no interrupt; any other raises one, after the overhead.
            self.status = 0;
            self.drq = false;
            self.writing = false;
            if self.command & 0x0f != 0 {
                self.complete_in(self.byte_cycles());
            }
        } else if cmd == 0xf0 {
            // Type III: write track (format). A protected disk ends it
            // before the first DRQ, and so does a drive that isn't ready,
            // whose command the chip does not execute.
            let ready = self.motor && self.selected_image().is_some();
            if self.selected_image().is_some_and(|i| i.write_protected) {
                self.status = STATUS_BUSY | STATUS_WRITE_PROTECT;
                self.complete_in(self.byte_cycles());
            } else if !ready {
                self.status = STATUS_BUSY;
                self.complete_in(self.byte_cycles());
            } else {
                self.status = STATUS_BUSY;
                self.write_drive = self.selected;
                self.drq = false;
                self.drq_in = self.byte_cycles();
                self.track_write = Some(TrackWrite {
                    track: self.track,
                    started: false,
                    loaded: false,
                    stream: Vec::with_capacity(TRACK_BYTES as usize),
                    used: 0,
                    first_byte_in: self.revolution_cycles(),
                });
            }
        } else {
            // read track: complete after the overhead, with nothing read
            self.status = STATUS_BUSY;
            self.complete_in(self.byte_cycles());
        }
    }

    /// The whole disk in `drive`, as it is now.
    pub fn disk_contents(&self, drive: usize) -> Result<Vec<u8>, String> {
        let image = self.images.get(drive).and_then(|i| i.as_ref()).ok_or("the drive is empty")?;
        image.contents().map_err(|e| format!("{}: {e}", image.path.display()))
    }

    /// The chip, its transfer in flight, and each drive's disk whole.
    pub fn save_state(&self, w: &mut crate::snapshot::Writer) -> Result<(), String> {
        let Wd1793 {
            status, track, sector, data, command, intrq, drq, index_pulse, index_counter, selected, motor,
            sector_index, buffer_count, sector_bytes, writing, write_drive, track_write, drq_in, intrq_in,
            pacing_hz: _session, fast_io: _also_session, images, bay: _mirror, loaded: _mid_load,
        } = self;
        for v in [status, track, sector, data, command] {
            w.u8(*v);
        }
        for v in [intrq, drq, index_pulse, motor, writing] {
            w.bool(*v);
        }
        w.u32(*index_counter);
        w.opt(selected, |w, d| w.u8(*d as u8));
        w.u32(*sector_index as u32);
        w.u32(*buffer_count as u32);
        w.bytes(sector_bytes);
        w.opt(write_drive, |w, d| w.u8(*d as u8));
        w.opt(track_write, |w, t| {
            let TrackWrite { track, started, loaded, stream, used, first_byte_in } = t;
            w.u8(*track);
            w.bool(*started);
            w.bool(*loaded);
            w.bytes(stream);
            w.u32(*used);
            w.u32(*first_byte_in);
        });
        w.u32(*drq_in);
        w.u32(*intrq_in);
        for image in images {
            let disk = match image {
                Some(i) => Some((i, i.contents().map_err(|e| format!("{}: {e}", i.path.display()))?)),
                None => None,
            };
            w.opt(&disk, |w, (i, bytes)| {
                w.str(&i.path.display().to_string());
                w.bool(i.write_protected);
                w.bytes(bytes);
            });
        }
        Ok(())
    }

    /// Back from a snapshot. Each drive gets the disk the snapshot held,
    /// in memory and copy-on-write, whatever was in it: a restore never
    /// writes into a file the user owns.
    pub fn load_state(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        for v in [&mut self.status, &mut self.track, &mut self.sector, &mut self.data, &mut self.command] {
            *v = r.u8()?;
        }
        for v in [&mut self.intrq, &mut self.drq, &mut self.index_pulse, &mut self.motor, &mut self.writing] {
            *v = r.bool()?;
        }
        self.index_counter = r.u32()?;
        // each of these indexes the drives or the sector buffer
        let drive = |r: &mut crate::snapshot::Reader| match r.u8()? as usize {
            d if d < DRIVES => Ok(d),
            d => Err(format!("wd1793: no drive {d}")),
        };
        self.selected = r.opt(drive)?;
        self.sector_index = r.u32()? as usize;
        self.buffer_count = r.u32()? as usize;
        if self.buffer_count > SECTOR_SIZE {
            return Err(format!("wd1793: a transfer of {} bytes", self.buffer_count));
        }
        r.bytes_into(&mut self.sector_bytes)?;
        self.write_drive = r.opt(drive)?;
        self.track_write = r.opt(|r| {
            let track = r.u8()?;
            let started = r.bool()?;
            let loaded = r.bool()?;
            let stream = r.bytes()?.to_vec();
            if stream.len() > TRACK_BYTES as usize {
                return Err(format!("wd1793: a track of {} bytes", stream.len()));
            }
            Ok(TrackWrite { track, started, loaded, stream, used: r.u32()?, first_byte_in: r.u32()? })
        })?;
        self.drq_in = r.u32()?;
        self.intrq_in = r.u32()?;
        // the disks wait for `commit_loaded`: the snapshot can still be
        // refused after this section, and the drives must be as they were
        let mut disks = Vec::with_capacity(DRIVES);
        for _ in 0..DRIVES {
            disks.push(r.opt(|r| {
                let path = std::path::PathBuf::from(r.str()?);
                let write_protected = r.bool()?;
                Ok(DiskImage::in_memory(path, r.bytes()?.to_vec(), write_protected))
            })?);
        }
        self.loaded = (!r.keeps_disks()).then_some(disks);
        Ok(())
    }

    /// Put in the drives the disks the last load read, if it was not a
    /// rollback's.
    pub fn commit_loaded(&mut self) {
        for (drive, image) in self.loaded.take().into_iter().flatten().enumerate() {
            if let Some(bay) = &self.bay {
                bay.set_mounted(drive, image.as_ref().map(|i| i.path.clone()));
            }
            self.images[drive] = image;
        }
    }

    fn selected_image(&self) -> Option<&DiskImage> {
        self.selected.and_then(|d| self.images[d].as_ref())
    }

    /// Where the current track/sector starts in an image.
    fn sector_offset(&self) -> Option<u64> {
        sector_offset(self.track as u32, self.sector as u32)
    }

    /// Fill the sector buffer from the image at the current track/sector.
    fn read_sector_from_image(&mut self) -> bool {
        let Some(offset) = self.sector_offset() else {
            return false;
        };
        let Some(image) = self.selected.and_then(|d| self.images[d].as_mut()) else {
            return false;
        };
        image.read_at(offset, &mut self.sector_bytes).is_ok()
    }

    /// Write the sector buffer through to the image at the current
    /// track/sector of the drive the write started on. Err is the status
    /// bit that says why not: no such sector (no disk, the disk changed
    /// under the write, or a track or sector off its end), or the file
    /// refused it.
    fn write_sector_to_image(&mut self) -> Result<(), u8> {
        let offset = self.sector_offset().ok_or(STATUS_RECORD_NOT_FOUND)?;
        let image = self.write_drive.and_then(|d| self.images[d].as_mut()).ok_or(STATUS_RECORD_NOT_FOUND)?;
        image.write_at(offset, &self.sector_bytes).map_err(|e| match e.kind() {
            std::io::ErrorKind::UnexpectedEof => STATUS_RECORD_NOT_FOUND,
            _ => STATUS_WRITE_FAULT,
        })
    }
}

/// Where `track`/`sector` starts in an image, if the track and sector are
/// on the disk. Sectors are numbered from 0 (Kaypro II convention).
fn sector_offset(track: u32, sector: u32) -> Option<u64> {
    if track >= TRACKS || sector >= SECTORS_PER_TRACK {
        return None;
    }
    Some((track * SECTORS_PER_TRACK + sector) as u64 * SECTOR_SIZE as u64)
}

/// A sector a Write Track formatted: its ID field, and the data field
/// after it as it reaches the disk -- `None` when the stream ended first,
/// or the ID had no data field.
struct FormattedSector {
    track: u8,
    sector: u8,
    size_code: u8,
    data: Option<Vec<u8>>,
}

/// The sectors a Write Track stream lays down, in MFM, the Kaypro II's
/// density. The data register's `F5` writes an `A1` sync mark and `F6` a
/// `C2`, and `F7` writes the two bytes of the CRC kept since the marks; an
/// ID field is `A1`s, `FE`, then track, side, sector and size code; a data
/// field `A1`s, a mark `F8`-`FB`, then 128 << size code bytes. Those three
/// values are written that way in a data field too, and come back from it
/// as what they wrote.
fn formatted_sectors(stream: &[u8]) -> Vec<FormattedSector> {
    let mut sectors: Vec<FormattedSector> = Vec::new();
    // the last ID field, waiting for its data field
    let mut id: Option<usize> = None;
    let mut i = 0;
    while i < stream.len() {
        if stream[i] != 0xf5 {
            i += 1;
            continue;
        }
        let syncs = stream[i..].iter().take_while(|&&b| b == 0xf5).count();
        let at = i + syncs;
        i = at;
        match stream.get(at) {
            Some(0xfe) if at + 4 < stream.len() => {
                let f = &stream[at + 1..at + 5];
                sectors.push(FormattedSector { track: f[0], sector: f[2], size_code: f[3], data: None });
                id = Some(sectors.len() - 1);
                i = at + 5;
            }
            Some(&mark @ 0xf8..=0xfb) => {
                let Some(n) = id.take() else {
                    continue;
                };
                let len = 128usize << (sectors[n].size_code & 3);
                let mut crc = Crc::new();
                for b in std::iter::repeat_n(0xa1, syncs).chain([mark]) {
                    crc.add(b);
                }
                let mut data = Vec::with_capacity(len + 1);
                let mut j = at + 1;
                while data.len() < len && j < stream.len() {
                    match stream[j] {
                        0xf7 => {
                            let [hi, lo] = crc.value().to_be_bytes();
                            data.extend([hi, lo]);
                            crc = Crc::new();
                        }
                        b => {
                            let b = match b {
                                0xf5 => 0xa1,
                                0xf6 => 0xc2,
                                b => b,
                            };
                            crc.add(b);
                            data.push(b);
                        }
                    }
                    j += 1;
                }
                // the marks after it are on the disk whatever length the ID
                // gave, the next ID included when it gave too much
                i = at + 1;
                if data.len() >= len {
                    data.truncate(len);
                    sectors[n].data = Some(data);
                }
            }
            _ => {}
        }
    }
    sectors
}

/// The CRC the chip writes for `F7`: CCITT, `x^16 + x^12 + x^5 + 1`,
/// preset to all ones.
struct Crc(u16);

impl Crc {
    fn new() -> Self {
        Crc(0xffff)
    }

    fn add(&mut self, byte: u8) {
        self.0 ^= (byte as u16) << 8;
        for _ in 0..8 {
            self.0 = if self.0 & 0x8000 != 0 { (self.0 << 1) ^ 0x1021 } else { self.0 << 1 };
        }
    }

    fn value(&self) -> u16 {
        self.0
    }
}

/// A track as the Kaypro II's FORMAT.COM hands Write Track one, byte for
/// byte: the IBM double density layout, its ten sectors interleaved 0, 8,
/// 3, 6, 1, 9, 4, 7, 2, 5, each sector's data `fill(sector)` -- 6,082 bytes
/// of a 6,250-byte revolution. For the tests here and the machine's.
#[cfg(test)]
pub(crate) fn kaypro_format_stream(track: u8, fill: impl Fn(u8) -> u8) -> Vec<u8> {
    let mut s = Vec::new();
    let run = |s: &mut Vec<u8>, b: u8, n: usize| s.extend(std::iter::repeat_n(b, n));
    run(&mut s, 0x4e, 80);
    run(&mut s, 0x00, 12);
    run(&mut s, 0xf6, 3);
    s.push(0xfc);
    run(&mut s, 0x4e, 16);
    for (n, sector) in [0, 8, 3, 6, 1, 9, 4, 7, 2, 5].into_iter().enumerate() {
        run(&mut s, 0x00, 8);
        run(&mut s, 0xf5, 3);
        s.extend([0xfe, track, 0, sector, 2, 0xf7]);
        run(&mut s, 0x4e, 22);
        run(&mut s, 0x00, 12);
        run(&mut s, 0xf5, 3);
        s.push(0xfb);
        run(&mut s, fill(sector), SECTOR_SIZE);
        s.push(0xf7);
        run(&mut s, 0x4e, if n == 9 { 56 } else { 26 });
    }
    s
}

/// What the startup and insert messages say about how a disk is mounted.
pub fn image_note(image: &DiskImage) -> &'static str {
    if image.is_copy_on_write() {
        " (copy-on-write: writes are kept in memory, not in the file)"
    } else if image.write_protected {
        " (write-protected)"
    } else {
        ""
    }
}

/// The drive's letter, as CP/M and the bezel name it.
pub fn drive_letter(drive: usize) -> char {
    (b'A' + drive as u8) as char
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    fn image_with_pattern(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("emu-wd1793-test-{}-{name}.img", std::process::id()));
        let mut f = File::create(&p).unwrap();
        // every sector filled with its own linear index, so reads are checkable
        let mut buf = vec![0u8; (TRACKS * SECTORS_PER_TRACK) as usize * SECTOR_SIZE];
        for (i, chunk) in buf.chunks_mut(SECTOR_SIZE).enumerate() {
            chunk.fill(i as u8);
        }
        f.write_all(&buf).unwrap();
        p
    }

    /// A byte time at the Kaypro's own rate.
    const BYTE: u32 = 80;

    #[test]
    fn no_image_reads_not_ready() {
        let mut fdc = Wd1793::new();
        assert_ne!(fdc.read(0) & STATUS_NOT_READY, 0);
        // and a read sector fills with formatter filler
        fdc.write(0, 0x80);
        fdc.tick(BYTE);
        assert!(fdc.data_ready());
        assert_eq!(fdc.read(3), 0xe5);
    }

    /// Type I commands complete after their stepping -- 6 ms a track at
    /// the command's slowest-clock rate 00 -- with a byte time as the floor,
    /// and INTRQ clears on a status read.
    #[test]
    fn restore_and_seek_complete_after_the_stepping() {
        let mut fdc = Wd1793::new();
        fdc.write(3, 7);
        fdc.write(0, 0x10); // seek to data register
        assert_eq!(fdc.read(1), 7);
        assert_ne!(fdc.read(0) & STATUS_BUSY, 0);
        fdc.tick(7 * 15_000 - 1);
        assert!(!fdc.interrupt_pending(), "seven tracks at 6 ms");
        fdc.tick(1);
        assert!(fdc.interrupt_pending());
        assert!(fdc.read(0) & (STATUS_TRACK0 | STATUS_BUSY) == 0);
        assert!(!fdc.interrupt_pending(), "reading status clears intrq");
        fdc.write(0, 0x00); // restore
        assert_eq!(fdc.read(1), 0);
        fdc.tick(7 * 15_000);
        assert!(fdc.interrupt_pending());
        assert_ne!(fdc.read(0) & STATUS_TRACK0, 0);
        // a seek that goes nowhere still takes the chip's overhead
        fdc.write(3, 0);
        fdc.write(0, 0x10);
        fdc.tick(BYTE - 1);
        assert!(!fdc.interrupt_pending());
        fdc.tick(1);
        assert!(fdc.interrupt_pending());
    }

    /// The bytes come a byte time apart, each DRQ rising only after the
    /// previous byte was taken -- the edge the Kaypro's HALT loop sleeps
    /// for -- and the completion follows the last by the CRC's two.
    #[test]
    fn read_sector_streams_the_right_bytes_a_byte_time_apart() {
        let p = image_with_pattern("stream");
        let mut fdc = Wd1793::new();
        assert!(fdc.load_image(0, &p, false));

        fdc.write(1, 3); // track
        fdc.write(2, 4); // sector
        fdc.write(0, 0x88); // read sector
        assert_ne!(fdc.read(0) & STATUS_BUSY, 0);
        assert!(!fdc.data_ready(), "the first byte takes its time too");
        fdc.tick(BYTE);
        assert!(fdc.data_ready());
        assert_ne!(fdc.read(0) & STATUS_INDEX_OR_DRQ, 0, "drq shows in type II status");

        let expected = (3 * SECTORS_PER_TRACK + 4) as u8;
        for _ in 0..SECTOR_SIZE - 1 {
            assert_eq!(fdc.read(3), expected);
            assert!(!fdc.data_ready(), "taken: drq drops");
            fdc.tick(BYTE - 1);
            assert!(!fdc.data_ready());
            fdc.tick(1);
            assert!(fdc.data_ready());
        }
        assert_eq!(fdc.read(3), expected);
        assert!(!fdc.data_ready());
        assert!(!fdc.interrupt_pending());
        assert_ne!(fdc.read(0) & STATUS_BUSY, 0, "still busy through the crc");
        fdc.tick(2 * BYTE);
        assert!(fdc.interrupt_pending());
        assert_eq!(fdc.read(0) & STATUS_BUSY, 0);

        // past the end the data register reads back the last written value
        fdc.write(3, 0x42);
        assert_eq!(fdc.read(3), 0x42);
        std::fs::remove_file(&p).ok();
    }

    /// Write sector `sector` of `track` with `byte`, a byte time apart as
    /// the data register asks, and wait out the completion.
    fn write_sector(fdc: &mut Wd1793, track: u8, sector: u8, byte: u8) {
        fdc.write(1, track);
        fdc.write(2, sector);
        fdc.write(0, 0xa8);
        for _ in 0..SECTOR_SIZE {
            fdc.tick(BYTE);
            assert!(fdc.data_ready());
            fdc.write(3, byte);
            assert!(!fdc.data_ready());
        }
        assert!(!fdc.interrupt_pending());
        fdc.tick(2 * BYTE);
        assert!(fdc.interrupt_pending());
    }

    /// A write takes its bytes through DRQ at the same pace as a read and
    /// lands in the image file: a read gives them back, the file holds
    /// them, and the neighbouring sectors are untouched.
    #[test]
    fn write_sector_goes_through_to_the_image() {
        let p = image_with_pattern("write");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        assert_eq!(fdc.read(0) & STATUS_WRITE_PROTECT, 0);
        write_sector(&mut fdc, 1, 1, 0x99);
        assert_eq!(fdc.read(0) & (STATUS_BUSY | STATUS_RECORD_NOT_FOUND | STATUS_WRITE_FAULT), 0);
        fdc.write(0, 0x88);
        fdc.tick(BYTE);
        assert_eq!(fdc.read(3), 0x99, "read back");
        let on_disk = std::fs::read(&p).unwrap();
        let at = (SECTORS_PER_TRACK + 1) as usize * SECTOR_SIZE;
        assert!(on_disk[at..at + SECTOR_SIZE].iter().all(|&b| b == 0x99), "in the file");
        assert_eq!(on_disk[at - 1], SECTORS_PER_TRACK as u8, "the sector before is untouched");
        assert_eq!(on_disk[at + SECTOR_SIZE], (SECTORS_PER_TRACK + 2) as u8, "and the one after");
        std::fs::remove_file(&p).ok();
    }

    /// A file that cannot be opened for writing goes in write-protected,
    /// which shows in Type I status; a Write Sector to it ends after the
    /// overhead with that bit set, no DRQ ever raised and the file
    /// untouched.
    #[test]
    fn a_read_only_file_is_a_write_protected_disk() {
        let p = image_with_pattern("protect");
        let mut perms = std::fs::metadata(&p).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&p, perms).unwrap();
        let mut fdc = Wd1793::new();
        assert!(fdc.load_image(0, &p, false), "mounted all the same");
        assert_ne!(fdc.read(0) & STATUS_WRITE_PROTECT, 0, "type I status shows the tab");
        fdc.write(1, 1);
        fdc.write(2, 1);
        fdc.write(0, 0xa8);
        fdc.tick(BYTE);
        assert!(!fdc.data_ready(), "no byte is asked for");
        assert!(fdc.interrupt_pending());
        let status = fdc.read(0);
        assert_ne!(status & STATUS_WRITE_PROTECT, 0);
        assert_eq!(status & STATUS_BUSY, 0);
        let on_disk = std::fs::read(&p).unwrap();
        let at = (SECTORS_PER_TRACK + 1) as usize * SECTOR_SIZE;
        assert_eq!(on_disk[at], (SECTORS_PER_TRACK + 1) as u8);
        std::fs::remove_file(&p).ok();
    }

    /// A disk mounted copy-on-write takes writes like any other and gives
    /// them back on a read, but the file never sees them.
    #[test]
    fn a_copy_on_write_disk_keeps_its_writes_out_of_the_file() {
        let p = image_with_pattern("cow");
        let before = std::fs::read(&p).unwrap();
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, true);
        assert_eq!(fdc.read(0) & STATUS_WRITE_PROTECT, 0, "not protected: writable");
        write_sector(&mut fdc, 2, 5, 0x77);
        assert_eq!(fdc.read(0) & (STATUS_RECORD_NOT_FOUND | STATUS_WRITE_FAULT), 0);
        fdc.write(0, 0x88);
        fdc.tick(BYTE);
        assert_eq!(fdc.read(3), 0x77, "the session sees its write");
        assert_eq!(std::fs::read(&p).unwrap(), before, "the file does not");
        write_sector(&mut fdc, TRACKS as u8, 0, 0x55);
        assert_ne!(fdc.read(0) & STATUS_RECORD_NOT_FOUND, 0, "and the copy has the disk's bounds");
        std::fs::remove_file(&p).ok();
    }

    /// A write to a track off the end of the disk, or with no disk in the
    /// drive, takes its bytes and ends with Record Not Found.
    #[test]
    fn a_write_with_nowhere_to_go_is_record_not_found() {
        let p = image_with_pattern("rnf");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        write_sector(&mut fdc, TRACKS as u8, 0, 0x55);
        assert_ne!(fdc.read(0) & STATUS_RECORD_NOT_FOUND, 0, "off the end");
        assert_eq!(std::fs::metadata(&p).unwrap().len(), IMAGE_SIZE, "the file did not grow");
        fdc.mount(0, None);
        write_sector(&mut fdc, 0, 0, 0x55);
        assert_ne!(fdc.read(0) & STATUS_RECORD_NOT_FOUND, 0, "no disk");
        std::fs::remove_file(&p).ok();
    }

    /// A snapshot holds the disk whole, and a load puts it back in memory,
    /// copy-on-write, over whatever the drive held: a write after the load
    /// reaches the disk the guest sees and never the file.
    #[test]
    fn a_loaded_disk_is_the_snapshots_and_never_writes_the_file() {
        use crate::snapshot::{Reader, Writer};
        let p = image_with_pattern("snapshot");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        let mut w = Writer::new();
        fdc.save_state(&mut w).unwrap();
        let saved = w.into_bytes();
        write_sector(&mut fdc, 1, 1, 0x99);
        let written = std::fs::read(&p).unwrap();

        fdc.load_state(&mut Reader::new(&saved)).unwrap();
        fdc.commit_loaded();
        fdc.write(1, 1);
        fdc.write(2, 1);
        fdc.write(0, 0x88);
        fdc.tick(BYTE);
        assert_eq!(fdc.read(3), (SECTORS_PER_TRACK + 1) as u8, "the disk as it was saved");
        fdc.write(0, 0xd0);
        write_sector(&mut fdc, 2, 2, 0x44);
        assert_eq!(fdc.read(0) & (STATUS_RECORD_NOT_FOUND | STATUS_WRITE_FAULT), 0);
        assert_eq!(std::fs::read(&p).unwrap(), written, "the file is not written");
        std::fs::remove_file(&p).ok();
    }

    /// A snapshot naming a drive there is none of, or a transfer longer
    /// than the sector buffer, is refused: each indexes with it.
    #[test]
    fn a_snapshot_with_no_such_drive_or_buffer_is_refused() {
        use crate::snapshot::{Reader, Writer};
        let p = image_with_pattern("snap-range");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        fdc.write(1, 0);
        fdc.write(2, 0);
        fdc.write(0, 0xa8); // a write under way, so write_drive is set
        let mut w = Writer::new();
        fdc.save_state(&mut w).unwrap();
        let saved = w.into_bytes();
        fdc.load_state(&mut Reader::new(&saved)).unwrap();
        // five registers, five flags and the index counter lead; then the
        // selected drive, the buffer's index and count, the buffer, and
        // the drive being written
        let selected = 5 + 5 + 4 + 1;
        let count = selected + 1 + 4;
        let write_drive = count + 4 + 4 + SECTOR_SIZE + 1;
        assert_eq!((saved[selected], saved[write_drive]), (0, 0));
        for (at, bad, what) in [
            (selected, DRIVES as u8, "no drive"),
            (write_drive, DRIVES as u8, "no drive"),
            (count + 1, 0xff, "a transfer of"),
        ] {
            let mut s = saved.clone();
            s[at] = bad;
            let err = fdc.load_state(&mut Reader::new(&s)).unwrap_err();
            assert!(err.contains(what), "byte {at}: {err}");
        }
        std::fs::remove_file(&p).ok();
    }

    /// A load that fails part way leaves the drives alone, and the
    /// rollback after it keeps them too: a write-through disk is still
    /// write-through, not the in-memory copy a successful load would give.
    #[test]
    fn a_failed_load_and_its_rollback_keep_a_disk_write_through() {
        use crate::snapshot::{Reader, Writer};
        let p = image_with_pattern("rollback");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        let mut w = Writer::new();
        fdc.save_state(&mut w).unwrap();
        let saved = w.into_bytes();
        assert!(fdc.load_state(&mut Reader::new(&saved[..saved.len() - 100])).is_err());
        // ...and one that reads to its end, refused later for something
        // after it and so never committed
        fdc.load_state(&mut Reader::new(&saved)).unwrap();
        fdc.load_state(&mut Reader::for_rollback(&saved)).unwrap();
        fdc.commit_loaded();
        write_sector(&mut fdc, 1, 1, 0x99);
        let at = (SECTORS_PER_TRACK + 1) as usize * SECTOR_SIZE;
        assert_eq!(std::fs::read(&p).unwrap()[at], 0x99, "the write reached the file");
        std::fs::remove_file(&p).ok();
    }

    /// A sector number past the track's ten is no sector at all: the
    /// write ends with Record Not Found and the image is untouched, and a
    /// read of it is filler.
    #[test]
    fn a_sector_off_the_track_is_record_not_found() {
        let p = image_with_pattern("sector");
        let before = std::fs::read(&p).unwrap();
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        write_sector(&mut fdc, 0, SECTORS_PER_TRACK as u8 + 10, 0x99);
        assert_ne!(fdc.read(0) & STATUS_RECORD_NOT_FOUND, 0);
        assert_eq!(std::fs::read(&p).unwrap(), before);
        fdc.write(2, SECTORS_PER_TRACK as u8);
        fdc.write(0, 0x88);
        fdc.tick(BYTE);
        assert_eq!(fdc.read(3), 0xe5);
        std::fs::remove_file(&p).ok();
    }

    /// Write `byte` into the data register `n` times, a byte time apart.
    fn write_bytes(fdc: &mut Wd1793, n: usize, byte: u8) {
        for _ in 0..n {
            fdc.tick(BYTE);
            assert!(fdc.data_ready());
            fdc.write(3, byte);
        }
    }

    /// A disk changed in the drive a write is going to loses the write:
    /// the transfer keeps its pace -- the Kaypro's HALT loop needs every
    /// DRQ -- and ends with Record Not Found, and neither disk has the
    /// sector.
    #[test]
    fn a_disk_changed_under_a_write_gets_none_of_it() {
        let a = image_with_pattern("swap-a");
        let b = image_with_pattern("swap-b");
        let (a_before, b_before) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &a, false);
        fdc.write(1, 0);
        fdc.write(2, 0);
        fdc.write(0, 0xa8);
        write_bytes(&mut fdc, SECTOR_SIZE / 2, 0x77);
        fdc.mount(0, Some(DiskImage::open(b.clone()).unwrap()));
        write_bytes(&mut fdc, SECTOR_SIZE / 2, 0x77);
        fdc.tick(2 * BYTE - 1);
        assert!(!fdc.interrupt_pending());
        fdc.tick(1);
        assert!(fdc.interrupt_pending(), "completes on time");
        assert_ne!(fdc.read(0) & STATUS_RECORD_NOT_FOUND, 0);
        assert_eq!(std::fs::read(&a).unwrap(), a_before, "the disk taken out");
        assert_eq!(std::fs::read(&b).unwrap(), b_before, "the disk put in");
        std::fs::remove_file(&a).ok();
        std::fs::remove_file(&b).ok();
    }

    /// A disk changed in the other drive leaves the write alone.
    #[test]
    fn a_disk_changed_in_the_other_drive_leaves_a_write_alone() {
        let a = image_with_pattern("other-a");
        let b = image_with_pattern("other-b");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &a, false);
        fdc.write(1, 0);
        fdc.write(2, 0);
        fdc.write(0, 0xa8);
        write_bytes(&mut fdc, SECTOR_SIZE / 2, 0x77);
        fdc.mount(1, Some(DiskImage::open(b.clone()).unwrap()));
        write_bytes(&mut fdc, SECTOR_SIZE / 2, 0x77);
        fdc.tick(2 * BYTE);
        assert_eq!(fdc.read(0) & (STATUS_RECORD_NOT_FOUND | STATUS_WRITE_FAULT), 0);
        assert!(std::fs::read(&a).unwrap()[..SECTOR_SIZE].iter().all(|&x| x == 0x77));
        std::fs::remove_file(&a).ok();
        std::fs::remove_file(&b).ok();
    }

    /// The pacing rate rescales the byte time: at a tenth of the clock a
    /// byte is 8 cycles.
    #[test]
    fn the_byte_time_follows_the_pacing_rate() {
        let mut fdc = Wd1793::new();
        fdc.set_pacing_hz(250_000);
        fdc.write(0, 0x80);
        fdc.tick(7);
        assert!(!fdc.data_ready());
        fdc.tick(1);
        assert!(fdc.data_ready());
    }

    /// Under `--fast-io` a sector's bytes come a cycle after each is taken,
    /// a seek's stepping takes no time, and the completion a cycle each.
    #[test]
    fn fast_io_goes_as_fast_as_the_guest() {
        let mut fdc = Wd1793::new();
        fdc.set_fast_io();
        fdc.write(0, 0x88);
        for _ in 0..SECTOR_SIZE {
            fdc.tick(1);
            assert!(fdc.data_ready());
            fdc.read(3);
        }
        fdc.tick(1);
        assert!(!fdc.interrupt_pending(), "the crc's two cycles");
        fdc.tick(1);
        assert!(fdc.interrupt_pending());
        fdc.write(3, 39);
        fdc.write(0, 0x13); // seek to 39 at 30 ms a step
        fdc.tick(1);
        assert!(fdc.interrupt_pending());
    }

    /// Under `--fast-io` a Write Track takes each byte as the guest hands it
    /// over and ends a byte time at the machine's clock after the last,
    /// writing what the timed revolution writes.
    #[test]
    fn fast_io_write_track_ends_when_the_guest_stops() {
        let stream = kaypro_format_stream(5, |s| 0xa0 + s);
        let p = image_with_pattern("format-timed");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        write_track(&mut fdc, 5, &stream);
        let timed_status = fdc.read(0);

        let q = image_with_pattern("format-fast");
        let mut fdc = Wd1793::new();
        fdc.set_fast_io();
        fdc.load_image(0, &q, false);
        fdc.write(1, 5);
        fdc.write(0, 0xf4);
        for &b in &stream {
            fdc.tick(1);
            assert!(fdc.data_ready(), "a byte asked for each cycle");
            fdc.write(3, b);
        }
        fdc.tick(1);
        assert!(fdc.data_ready(), "the last byte taken, the next asked for");
        fdc.tick(FAST_IO_BYTE_WAIT - 1);
        assert!(!fdc.interrupt_pending(), "still waiting on the guest");
        fdc.tick(1);
        fdc.tick(1);
        assert!(fdc.interrupt_pending(), "the rest of the revolution at once");
        assert_eq!(fdc.read(0), timed_status, "lost data, as timed");
        assert_eq!(std::fs::read(&q).unwrap(), std::fs::read(&p).unwrap(), "the same track");
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(&q).ok();
    }

    #[test]
    fn out_of_range_track_fills_with_filler() {
        let p = image_with_pattern("range");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        fdc.write(1, 40);
        fdc.write(0, 0x80);
        fdc.tick(BYTE);
        assert_eq!(fdc.read(3), 0xe5);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn read_address_yields_six_bytes() {
        let mut fdc = Wd1793::new();
        fdc.write(1, 5);
        fdc.write(2, 2);
        fdc.write(0, 0xc0);
        let got: Vec<u8> = (0..6)
            .map(|_| {
                fdc.tick(BYTE);
                fdc.read(3)
            })
            .collect();
        assert_eq!(got, vec![5, 0, 2, 2, 0, 0]);
        assert!(!fdc.data_ready());
    }

    /// Force Interrupt with no condition terminates silently; with one it
    /// interrupts after the overhead. Either way it cancels what was due.
    #[test]
    fn force_interrupt_condition_field() {
        let mut fdc = Wd1793::new();
        fdc.write(0, 0x80);
        fdc.write(0, 0xd0);
        fdc.tick(10 * BYTE);
        assert!(!fdc.interrupt_pending());
        assert!(!fdc.data_ready(), "the read was cancelled");
        assert_eq!(fdc.read(0) & STATUS_BUSY, 0);
        fdc.write(0, 0xd8);
        assert!(!fdc.interrupt_pending());
        fdc.tick(BYTE);
        assert!(fdc.interrupt_pending());
        assert!(fdc.nmi_line());
    }

    /// The latch's select picks the slot a read comes from, an empty
    /// slot or no selection reads not ready, and a mount at run time is
    /// what the next read finds. The one track register is shared.
    #[test]
    fn two_drives_read_their_own_images_and_swap_at_run_time() {
        let p = image_with_pattern("two");
        let mut fdc = Wd1793::new();
        fdc.select(None, true);
        assert_ne!(fdc.read(0) & STATUS_NOT_READY, 0, "nothing selected");
        fdc.select(Some(1), true);
        assert_ne!(fdc.read(0) & STATUS_NOT_READY, 0, "B is empty");
        fdc.mount(1, Some(DiskImage::open(p.clone()).unwrap()));
        assert!(fdc.has_image(1));
        assert!(!fdc.has_image(0));
        assert_eq!(fdc.read(0) & STATUS_NOT_READY, 0);
        fdc.write(1, 2);
        fdc.write(2, 3);
        fdc.write(0, 0x88);
        fdc.tick(BYTE);
        assert_eq!(fdc.read(3), (2 * SECTORS_PER_TRACK + 3) as u8);
        // A, still empty, reads filler off the same track register
        fdc.write(0, 0xd0);
        fdc.select(Some(0), true);
        assert_eq!(fdc.read(1), 2, "one track register for both drives");
        fdc.write(0, 0x88);
        fdc.tick(BYTE);
        assert_eq!(fdc.read(3), 0xe5);
        // ejecting B empties it again
        fdc.write(0, 0xd0);
        fdc.mount(1, None);
        fdc.select(Some(1), true);
        assert_ne!(fdc.read(0) & STATUS_NOT_READY, 0);
        std::fs::remove_file(&p).ok();
    }

    /// The bay's light counters follow the select line while the motor is
    /// on, and its labels the mounts -- including one made before the bay
    /// was attached.
    #[test]
    fn the_bay_sees_the_select_line_and_the_mounted_names() {
        let p = image_with_pattern("bay");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        let bay = DriveBayState::new();
        fdc.attach_bay(bay.clone());
        assert_eq!(bay.mounted(0), Some(p.clone()), "attach syncs an earlier mount");
        assert_eq!(bay.mounted(1), None);
        fdc.select(Some(1), true);
        fdc.tick(30);
        fdc.select(None, true);
        fdc.tick(50);
        fdc.select(Some(1), false);
        fdc.tick(20);
        let s = bay.snapshot();
        assert_eq!(s.cycles, 100);
        assert_eq!(s.select_on, [0, 30], "selected with the motor off is dark");
        assert_ne!(fdc.read(0) & STATUS_NOT_READY, 0, "and, motor off, not ready");
        fdc.mount(0, None);
        assert_eq!(bay.mounted(0), None);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn index_pulse_toggles_under_polling() {
        let mut fdc = Wd1793::new();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..(INDEX_PULSE_PERIOD * 4) {
            seen.insert(fdc.read(0) & STATUS_INDEX_OR_DRQ);
        }
        assert_eq!(seen.len(), 2, "index pulse never toggled");
    }

    /// Start a Write Track on `track` and hand it `stream` a byte at each
    /// DRQ; returns how many byte times after the last one INTRQ came.
    fn write_track(fdc: &mut Wd1793, track: u8, stream: &[u8]) -> u32 {
        fdc.write(1, track);
        fdc.write(0, 0xf4);
        for &b in stream {
            while !fdc.data_ready() {
                assert!(!fdc.interrupt_pending(), "the track ended under the guest");
                fdc.tick(BYTE);
            }
            fdc.write(3, b);
        }
        let mut after = 0;
        while !fdc.interrupt_pending() {
            fdc.tick(BYTE);
            after += 1;
            assert!(after <= TRACK_BYTES, "no index");
        }
        after
    }

    fn sector_of(image: &[u8], track: u32, sector: u32) -> &[u8] {
        let at = sector_offset(track, sector).unwrap() as usize;
        &image[at..at + SECTOR_SIZE]
    }

    /// FORMAT.COM's track goes down sector by sector where its IDs say,
    /// whatever the interleave, and only on the track the head is on.
    #[test]
    fn write_track_formats_the_sectors_its_ids_name() {
        let p = image_with_pattern("format");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        write_track(&mut fdc, 3, &kaypro_format_stream(3, |s| 0xa0 + s));
        let image = std::fs::read(&p).unwrap();
        for s in 0..SECTORS_PER_TRACK {
            assert!(sector_of(&image, 3, s).iter().all(|&b| b == 0xa0 + s as u8), "sector {s}");
        }
        assert!(sector_of(&image, 2, 9).iter().all(|&b| b == 29), "the track before is untouched");
        assert!(sector_of(&image, 4, 0).iter().all(|&b| b == 40), "and the one after");
        assert_eq!(fdc.read(0) & (STATUS_BUSY | STATUS_WRITE_FAULT), 0);
        std::fs::remove_file(&p).ok();
    }

    /// The command runs a revolution, index to index, whatever the guest
    /// sends: past the guest's last byte the chip writes zeros and says
    /// Lost Data, and INTRQ comes at the index. A byte for every slot is no
    /// loss.
    #[test]
    fn write_track_runs_to_the_index() {
        let p = image_with_pattern("revolution");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        let stream = kaypro_format_stream(0, |_| 0xe5);
        // an F7 is two bytes on the disk
        let on_disk = stream.len() as u32 + stream.iter().filter(|&&b| b == 0xf7).count() as u32;
        assert_eq!((stream.len(), on_disk), (6082, 6102));
        let after = write_track(&mut fdc, 0, &stream);
        // the guest's last byte goes down, zeros to the index, then a byte
        // time's overhead
        assert_eq!(after, 1 + (TRACK_BYTES - on_disk) + 1);
        assert_ne!(fdc.read(0) & STATUS_LOST_DATA, 0, "the zeros past the guest's bytes");

        let mut full = stream.clone();
        full.resize(TRACK_BYTES as usize - 20, 0x4e);
        write_track(&mut fdc, 0, &full);
        assert_eq!(fdc.read(0) & STATUS_LOST_DATA, 0, "every slot filled");
        std::fs::remove_file(&p).ok();
    }

    /// A protected disk ends Write Track before the first DRQ, with Write
    /// Protect, and a Write Track whose first byte never comes ends at the
    /// index with Lost Data; neither touches the image.
    #[test]
    fn write_track_refuses_a_protected_disk_and_a_silent_guest() {
        let p = image_with_pattern("format-protect");
        let mut perms = std::fs::metadata(&p).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&p, perms).unwrap();
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        fdc.write(0, 0xf4);
        fdc.tick(BYTE);
        assert!(!fdc.data_ready());
        assert!(fdc.interrupt_pending());
        assert_ne!(fdc.read(0) & STATUS_WRITE_PROTECT, 0);

        let q = image_with_pattern("format-silent");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &q, false);
        fdc.write(0, 0xf4);
        fdc.tick(BYTE);
        assert!(fdc.data_ready(), "the first byte asked for");
        fdc.tick(TRACK_BYTES * BYTE);
        assert!(!fdc.data_ready());
        fdc.tick(BYTE);
        assert!(fdc.interrupt_pending());
        assert_ne!(fdc.read(0) & STATUS_LOST_DATA, 0);
        assert_eq!(std::fs::read(&q).unwrap(), std::fs::read(&p).unwrap(), "both images as they were");
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(&q).ok();
    }

    /// The image holds 512-byte sectors 0-9 under the track they are on and
    /// nothing else: an ID for another track, a sector past 9 or another
    /// size leaves the image as it was there, and so does a sector the
    /// track never formatted.
    #[test]
    fn ids_the_image_cannot_hold_are_left_out() {
        let p = image_with_pattern("format-odd");
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        let mut stream = kaypro_format_stream(5, |s| 0xa0 + s);
        let ids: Vec<usize> = (0..stream.len() - 4)
            .filter(|&i| stream[i..i + 4] == [0xf5, 0xf5, 0xf5, 0xfe])
            .map(|i| i + 4)
            .collect();
        // the IDs in interleave order: 0, 8, 3, 6, 1, 9, ...
        stream[ids[1] + 2] = 10; // sector 8 claims to be 10
        stream[ids[2]] = 6; // sector 3 claims track 6
        stream[ids[3] + 3] = 3; // sector 6 claims 1024 bytes
        write_track(&mut fdc, 5, &stream);
        let image = std::fs::read(&p).unwrap();
        for s in 0..SECTORS_PER_TRACK {
            let want = if [8, 3, 6].contains(&s) { (5 * SECTORS_PER_TRACK + s) as u8 } else { 0xa0 + s as u8 };
            assert!(sector_of(&image, 5, s).iter().all(|&b| b == want), "sector {s}");
        }
        assert!(sector_of(&image, 6, 3).iter().all(|&b| b == 63), "not on the track it named either");
        std::fs::remove_file(&p).ok();
    }

    /// `F7` writes the CRC: CCITT preset to ones, which three `A1` syncs
    /// take to the well-known 0xcdb4. In a data field it lands as data,
    /// and `F5`/`F6` land as the `A1`/`C2` they write.
    #[test]
    fn the_special_bytes_write_what_the_chip_writes() {
        let mut crc = Crc::new();
        for _ in 0..3 {
            crc.add(0xa1);
        }
        assert_eq!(crc.value(), 0xcdb4);
        crc.add(0xfb);
        let after_mark = crc.value();
        let mut stream = vec![0xf5, 0xf5, 0xf5, 0xfe, 0, 0, 0, 2, 0xf7, 0xf5, 0xf5, 0xf5, 0xfb, 0xf7, 0xf5, 0xf6];
        stream.resize(stream.len() + 508, 0x00);
        let sectors = formatted_sectors(&stream);
        assert_eq!(sectors.len(), 1);
        let data = sectors[0].data.as_ref().unwrap();
        assert_eq!(&data[..4], &[(after_mark >> 8) as u8, after_mark as u8, 0xa1, 0xc2]);
        assert_eq!(data.len(), SECTOR_SIZE);
    }

    /// A snapshot taken part way round a Write Track's revolution, loaded
    /// into a fresh chip, finishes the same track.
    #[test]
    fn a_snapshot_mid_format_finishes_the_track() {
        let p = image_with_pattern("format-snap");
        let stream = kaypro_format_stream(1, |s| 0xb0 + s);
        let mut fdc = Wd1793::new();
        fdc.load_image(0, &p, false);
        fdc.write(1, 1);
        fdc.write(0, 0xf4);
        let (first, rest) = stream.split_at(3000);
        for &b in first {
            while !fdc.data_ready() {
                fdc.tick(BYTE);
            }
            fdc.write(3, b);
        }
        let mut w = crate::snapshot::Writer::new();
        fdc.save_state(&mut w).unwrap();
        let bytes = w.into_bytes();
        let mut again = Wd1793::new();
        again.load_state(&mut crate::snapshot::Reader::new(&bytes)).unwrap();
        again.commit_loaded();
        for &b in rest {
            while !again.data_ready() {
                again.tick(BYTE);
            }
            again.write(3, b);
        }
        again.tick(TRACK_BYTES * BYTE); // to the index
        again.tick(BYTE);
        assert!(again.interrupt_pending());
        let image = again.disk_contents(0).unwrap();
        for s in 0..SECTORS_PER_TRACK {
            assert!(sector_of(&image, 1, s).iter().all(|&b| b == 0xb0 + s as u8), "sector {s}");
        }
        std::fs::remove_file(&p).ok();
    }
}
