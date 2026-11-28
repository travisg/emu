// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Kaypro II (Zilog Z80, CP/M, video window).
//!
//! Port of `system/system_kaypro.cpp`, minus the rendering, which lives in
//! `console::sdl`. The machine here is the bus: a 64K ram, a 4K boot rom and
//! 4K of video ram bank-switched over the bottom of it, a Z80 SIO whose
//! channel B is the keyboard, a WD1793 floppy controller with drives A and
//! B reading raw disk images, and two Z80 PIOs: the system bitport at
//! `0x1c`-`0x1f` and the Centronics printer port at `0x08`-`0x0b`.
//!
//! What's *not* here: the video ram is a [`VideoBuffer`] shared with the
//! frontend rather than a private `Memory`, and the frontend gets it (plus the
//! character generator rom, which the CPU never sees) through the [`Display`]
//! the factory returns alongside the bus. The drive bay beside the screen is
//! the frontend's too: the controller publishes each drive's LED and label
//! into the [`DriveBayDisplay`] the factory hands in, and the window's drive
//! doors come back as `Bus::change_disk` over the run loop's channel.

use crate::bus::{Bus, IntStatus, MemoryDevice};
use crate::console::{Bell, ConsoleEndpoint, DiskImage, Display, DriveBayDisplay, VideoBuffer};
use crate::dev::memory::Memory;
use crate::dev::wd1793::{drive_letter, image_note, Wd1793, DRIVES, IMAGE_SIZE};
use crate::dev::z80pio::{self, Z80Pio};
use crate::dev::z80sio::{Ch, Z80Sio};
use crate::rom;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const DEFAULT_ROM: &str = "roms/kaypro/kayproii_u47.bin";
pub const VIDEO_ROM: &str = "roms/kaypro/kayproii_u43.bin";
/// Mounted in drive A from `disks/` under the current directory. Not a
/// rom, so not tracked in the repo -- see disks/README.md. Drive B starts
/// empty; the window's door fills it. This image is always mounted
/// copy-on-write, however it reaches a drive: it is a scan of a real disk
/// rather than a working copy, and `tools/fetch-roms.py` never puts back a
/// file that is already there, so a write to it would be permanent. A
/// session on it keeps what it writes until the disk comes out. Not
/// write-protect, which would make every `SAVE` or `ERA` on the default
/// floppy a `Bdos Err On A: Bad Sector`. `--disk` takes a copy to write on
/// for keeps.
pub const DEFAULT_FLOPPY: &str = "disks/mbasic-games.img";

pub const WINDOW_TITLE: &str = "Kaypro II Emulator";

/// What `--serial` connects to the host: SIO channel A on ports 0x04/0x06,
/// the back panel's RS-232 connector. (Channel B is the keyboard.)
pub const SERIAL_PORT: &str = "SIO channel A, the RS-232 port";

/// What `--printer` plugs a printer into: its name, and its line in `-h`.
pub const PRINTER_PORT_NAME: &str = "the Centronics port";
pub const PRINTER_PORT: &str = "a printer on the Centronics port, printing into FILE; none without it";

/// The Z80's clock.
pub const CLOCK_HZ: u64 = 2_500_000;

/// The COM8116 baud rate generators on ports `0x00` (serial) and `0x0c`
/// (keyboard): the rate each four-bit code selects, from the part's table.
/// The generator's output is sixteen times the baud, which the rom's WR4
/// (x16) divides back down.
const COM8116_BAUD: [u64; 16] = [
    50, 75, 110, 134, 150, 300, 600, 1200, 1800, 2000, 2400, 3600, 4800, 7200, 9600, 19200,
];

const RAM_SIZE: usize = 64 * 1024;
const ROM_SIZE: usize = 4 * 1024;
const VIDEO_RAM_SIZE: usize = 4 * 1024;
const VIDEO_ROM_SIZE: usize = 2 * 1024;

const VIDEO_BASE: u16 = 0x3000;

// The bitport's lines: the system PIO's channel A at 0x1c, which the
// rom's init table puts in mode 3 with bit 3 the one input. The drive
// selects are active high: the rom's select routine (at $049c) clears both
// bits, ors in the drive number plus one and writes it back, so A is bit 0
// set and B bit 1 set. The motor bit is active low, and the rom's
// motor-off (set 6, at $04b5) leaves the selects as they were. Bit 2
// selects side 2 and bit 5 (low) double density, which nothing reads: the
// image is one side, double density. Bits 3 and 4 are the printer's.
const BIT_DRIVE_A: u8 = 1 << 0;
const BIT_DRIVE_B: u8 = 1 << 1;
const BIT_PRINTER_READY: u8 = 1 << 3;
const BIT_PRINTER_STROBE: u8 = 1 << 4;
const BIT_MOTOR_OFF: u8 = 1 << 6;
const BIT_BANK1: u8 = 1 << 7; // rom/video bank in

pub struct Kaypro {
    ram: Memory,
    rom: Memory,
    video: VideoBuffer,
    console: ConsoleEndpoint,
    /// `--serial`: the far end of the RS-232 port, when something is
    /// plugged into it.
    serial: Option<ConsoleEndpoint>,
    fdc: Wd1793,
    sio: Z80Sio,
    /// The image mounted copy-on-write: `DEFAULT_FLOPPY`, in the machine
    /// the registry builds. Compared by canonical path when a disk goes in.
    /// `DEFAULT_FLOPPY` is relative, so it names the stock image only when
    /// the emulator runs from the top of the checkout -- the same
    /// assumption every default under `roms/` and `disks/` makes.
    stock_floppy: PathBuf,
    /// The system PIO, `0x1c`-`0x1f`: channel A the bitport -- bit 7
    /// selects the bank (set = rom + video ram visible), bits 0-1 the
    /// drives, bit 6 the active-low drive motors, bits 3 and 4 the
    /// printer's READY and STROBE -- and channel B wired to nothing but
    /// solder pads (Theory of Operation, I/O). A line the chip is not
    /// driving reads high: at power-on the PIO drives nothing, and the rom
    /// is there to run, so the bank line is pulled up.
    sys_pio: Z80Pio,
    /// The general-purpose PIO, `0x08`-`0x0b`: channel A the Centronics
    /// port's data lines, channel B to solder pads.
    gp_pio: Z80Pio,
    /// The STROBE line as last driven, for its rising edge.
    strobe: bool,
    /// `--printer`: where what is printed goes, when a printer is plugged
    /// into the Centronics port. With none, READY reads busy, and the rom's
    /// LIST waits for it as it would for a printer switched off.
    printer: Option<Box<dyn Write + Send>>,
    /// The Z80's HALT*, which gates the floppy's NMI (`poll_interrupts`).
    cpu_halted: bool,
    /// The keyboard's beeper: SIO channel B's transmit line "is used only
    /// for the keyboard bell" (Theory of Operation, serial I/O, B2). The
    /// rom rings it with a 4 for a ^G ("BELL sends a 4 to the keyboard to
    /// beep"); what the keyboard's undumped firmware made of other bytes is
    /// not known, so any byte rings it.
    bell: Bell,
}

/// Whether two paths name the same file. A path that does not resolve is
/// nobody's file.
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Read a flat rom of exactly `size` bytes; a short file is an error, as in
/// the C++.
fn load_exact(path: &Path, size: usize, what: &str) -> io::Result<Vec<u8>> {
    let image = rom::load_binary(path).map_err(|e| {
        io::Error::new(e.kind(), format!("could not open {what} {}: {e}", path.display()))
    })?;
    if image.len() < size {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("reading {what} {}: read {} bytes, expected {size}", path.display(), image.len()),
        ));
    }
    Ok(image)
}

impl Kaypro {
    /// Build the machine, with `floppy_path` in drive A, and
    /// `stock_floppy` the image to mount copy-on-write wherever it goes.
    /// Returns the bus and the display handle the frontend needs, the
    /// drive bay inside it.
    pub fn new(
        rom_path: &Path,
        video_rom_path: &Path,
        floppy_path: &Path,
        stock_floppy: &Path,
        console: ConsoleEndpoint,
        drives: DriveBayDisplay,
    ) -> io::Result<(Self, Display)> {
        let rom_image = load_exact(rom_path, ROM_SIZE, "main ROM")?;
        println!("Kaypro: loaded {ROM_SIZE} bytes from main ROM {}", rom_path.display());
        let mut font_rom = load_exact(video_rom_path, VIDEO_ROM_SIZE, "video ROM")?;
        font_rom.truncate(VIDEO_ROM_SIZE);
        println!("Kaypro: loaded {VIDEO_ROM_SIZE} bytes from video ROM {}", video_rom_path.display());

        let mut rom = Memory::new(ROM_SIZE);
        rom.load_at(0, &rom_image[..ROM_SIZE]);

        let mut fdc = Wd1793::new();
        fdc.attach_bay(drives.state.clone());
        fdc.load_image(0, floppy_path, same_file(floppy_path, stock_floppy));

        let video = VideoBuffer::new(VIDEO_RAM_SIZE);
        let bell = Bell::default();
        let display =
            Display::CharCell { title: WINDOW_TITLE, video: video.clone(), font_rom, drives, bell: bell.clone() };

        let mut sys = Kaypro {
            ram: Memory::new(RAM_SIZE),
            rom,
            video,
            console,
            serial: None,
            fdc,
            // the keyboard is a one-way serial line with no RTS input;
            // the rom sets the baud rates before it programs the channels
            sio: Z80Sio::new(CLOCK_HZ),
            stock_floppy: stock_floppy.to_path_buf(),
            sys_pio: Z80Pio::new(),
            gp_pio: Z80Pio::new(),
            strobe: false,
            printer: None,
            cpu_halted: false,
            bell,
        };
        sys.drive_pio_inputs();
        sys.bitport_changed();
        Ok((sys, display))
    }

    /// Plug `line` into the RS-232 port. The far end does not wait on
    /// RTS: the rom's init table (at 0x05d7) leaves channel A's WR5 at
    /// 0xe8, RTS off, and nothing in the rom raises it, so a far end that
    /// honoured it would never send. What arrives faster than the guest
    /// reads overruns the SIO's three-deep FIFO, as on the machine.
    pub fn attach_serial(&mut self, line: ConsoleEndpoint) {
        self.serial = Some(line);
    }

    /// Plug a printer into the Centronics port: what it prints goes to
    /// `out`, a byte at a time as it is strobed in. It is always ready --
    /// the paper never runs out and the head is never busy.
    pub fn attach_printer(&mut self, out: Box<dyn Write + Send>) {
        self.printer = Some(out);
        self.drive_pio_inputs();
    }

    /// `--fast-io`: the serial ports complete instantly in both directions,
    /// and the floppy goes as fast as the guest takes its bytes
    /// (`dev/wd1793`).
    pub fn set_fast_io(&mut self) {
        self.sio.set_fast_io();
        self.fdc.set_fast_io();
    }

    /// The bitport's lines: what the PIO drives, the rest pulled up.
    fn system_bits(&self) -> u8 {
        let (driven, value) = self.sys_pio.lines(z80pio::A);
        value | !driven
    }

    fn bank1(&self) -> bool {
        self.system_bits() & BIT_BANK1 != 0
    }

    fn drive_a_selected(&self) -> bool {
        self.system_bits() & BIT_DRIVE_A != 0
    }

    fn drive_b_selected(&self) -> bool {
        self.system_bits() & BIT_DRIVE_B != 0
    }

    fn motor_on(&self) -> bool {
        self.system_bits() & BIT_MOTOR_OFF == 0
    }

    /// What the PIOs' input lines see: READY from a printer, if one is
    /// plugged in, and every other line pulled up.
    fn drive_pio_inputs(&mut self) {
        let ready = if self.printer.is_some() { BIT_PRINTER_READY } else { 0 };
        self.sys_pio.set_input(z80pio::A, !BIT_PRINTER_READY | ready);
        self.sys_pio.set_input(z80pio::B, 0xff);
        self.gp_pio.set_input(z80pio::A, 0xff);
        self.gp_pio.set_input(z80pio::B, 0xff);
    }

    /// The bitport's lines may have moved: the drives follow them, and a
    /// rising STROBE hands the printer the byte on the Centronics port's
    /// data lines.
    fn bitport_changed(&mut self) {
        self.select_fdc();
        let strobe = self.system_bits() & BIT_PRINTER_STROBE != 0;
        let rising = strobe && !self.strobe;
        self.strobe = strobe;
        if !rising {
            return;
        }
        let (driven, value) = self.gp_pio.lines(z80pio::A);
        let byte = value | !driven;
        if let Some(out) = self.printer.as_mut() {
            if let Err(e) = out.write_all(&[byte]).and_then(|_| out.flush()) {
                eprintln!("Kaypro: printer: {e}; unplugged");
                self.printer = None;
                self.drive_pio_inputs();
            }
        }
    }

    /// Hand queued keystrokes to the keyboard end of SIO channel B's line;
    /// the SIO clocks them in at the keyboard's 300 baud from there.
    fn poll_keyboard(&mut self) {
        while let Some(c) = self.console.try_next_char() {
            self.sio.receive(Ch::B, c);
        }
    }

    /// Hand what arrived on the RS-232 line to channel A's.
    fn poll_serial(&mut self) {
        if let Some(line) = self.serial.as_mut() {
            while let Some(c) = line.try_next_char() {
                self.sio.receive(Ch::A, c);
            }
        }
    }

    /// The bitport's drive selects and motor bit, to the controller: A,
    /// else B, else none (not ready). Follows every change to the lines, so
    /// the selected drive's light is lit for exactly as long as they say.
    fn select_fdc(&mut self) {
        let drive = if self.drive_a_selected() {
            Some(0)
        } else if self.drive_b_selected() {
            Some(1)
        } else {
            None
        };
        self.fdc.select(drive, self.motor_on());
    }
}

impl Bus for Kaypro {
    fn read8(&mut self, addr: u32) -> u8 {
        let addr = (addr & 0xffff) as u16;
        if self.bank1() && addr < ROM_SIZE as u16 {
            self.rom.read_byte(addr as u32)
        } else if self.bank1() && (VIDEO_BASE..VIDEO_BASE + VIDEO_RAM_SIZE as u16).contains(&addr) {
            self.video.read((addr - VIDEO_BASE) as usize)
        } else {
            self.ram.read_byte(addr as u32)
        }
    }

    fn write8(&mut self, addr: u32, val: u8) {
        let addr = (addr & 0xffff) as u16;
        if self.bank1() {
            if addr < ROM_SIZE as u16 {
                // writes to the rom window are dropped
                return;
            }
            if (VIDEO_BASE..VIDEO_BASE + VIDEO_RAM_SIZE as u16).contains(&addr) {
                self.video.write((addr - VIDEO_BASE) as usize, val);
                return;
            }
        }
        // all of bank 0, or the unmapped parts of bank 1
        self.ram.write_byte(addr as u32, val);
    }

    /// IRQ is the SIO's INT: the rom programs both channels with WR1 = 0,
    /// so the line is wired but nothing on this machine ever requests
    /// service. NMI is the floppy controller's INTRQ or DRQ, and that one
    /// is the disk system: the rom's transfer loops sleep in HALT for each
    /// byte's DRQ and for the completion, with a RET planted at 0x0066 to
    /// return them past the HALT. The lines reach NMI* only while the Z80
    /// is halted: ORed by U61, inverted by U73 "and negative ANDed with the
    /// HALT* output from the processor" (Theory of Operation, interrupt
    /// decode, A8). So a request makes its edge when the loop reaches its
    /// HALT, however early it came, and code that polls the status
    /// register -- FORMAT.COM's Restore -- takes no NMI into whatever is at
    /// 0x0066. Keystrokes reach the keyboard's line, the serial port's far
    /// end its own, and the SIO's frames and the floppy's bytes advance
    /// here, once an instruction.
    fn poll_interrupts(&mut self, elapsed_cycles: u32) -> IntStatus {
        self.poll_keyboard();
        self.poll_serial();
        self.sio.tick(elapsed_cycles);
        self.fdc.tick(elapsed_cycles);
        IntStatus { irq: self.sio.int_pending(), nmi: self.fdc.nmi_line() && self.cpu_halted, firq: false }
    }

    fn set_halt_line(&mut self, halted: bool) {
        self.cpu_halted = halted;
    }

    fn interrupt_acknowledge(&mut self) -> u8 {
        self.sio.acknowledge()
    }

    fn interrupt_return(&mut self) {
        self.sio.reti();
    }

    fn set_device_pacing_hz(&mut self, hz: u64) {
        self.sio.set_pacing_hz(hz);
        self.fdc.set_pacing_hz(hz);
    }

    /// A drive door: the disk in `drive` changes under the controller,
    /// mid-transfer or not, as a real one would. An image has to be
    /// exactly one Kaypro II floppy's worth of bytes, since anything else
    /// is not a disk this drive can read and would only look like one
    /// until the first sector.
    fn change_disk(&mut self, drive: usize, mut image: Option<DiskImage>) -> Result<(), String> {
        if drive >= DRIVES {
            return Err(format!("no drive {drive}; the Kaypro II has A and B"));
        }
        match &mut image {
            Some(i) => {
                let len = i.size().map_err(|e| format!("{}: {e}", i.path.display()))?;
                if len != IMAGE_SIZE {
                    return Err(format!(
                        "{}: {len} bytes is not a Kaypro II image (40 tracks x 10 sectors x 512 bytes = {IMAGE_SIZE})",
                        i.path.display()
                    ));
                }
                if same_file(&i.path, &self.stock_floppy) {
                    i.copy_on_write()?;
                }
                println!("Kaypro: drive {}: inserted '{}'{}", drive_letter(drive), i.path.display(), image_note(i));
            }
            None => println!("Kaypro: drive {}: ejected", drive_letter(drive)),
        }
        self.fdc.mount(drive, image);
        Ok(())
    }

    /// A poke into the rom window while the rom is banked in would be
    /// dropped, as the guest's own write is; the debugger is told instead.
    /// The rom is in whenever the machine stops in the rom or the BIOS's
    /// video code, so a client loading a program into low memory stops it
    /// somewhere in RAM first -- at the BDOS entry, say.
    fn poke8(&mut self, addr: u32, val: u8) -> Result<(), String> {
        let a = (addr & 0xffff) as u16;
        if self.bank1() && a < ROM_SIZE as u16 {
            return Err(format!("rom at {a:#06x}: the rom bank is in (stop the machine in RAM to write under it)"));
        }
        self.write8(addr, val);
        Ok(())
    }

    fn save_disk(&self, drive: usize, path: &Path) -> Result<(), String> {
        if drive >= DRIVES {
            return Err(format!("no drive {drive}; the Kaypro II has A and B"));
        }
        crate::snapshot::write_new_file(path, &self.fdc.disk_contents(drive)?)
    }

    fn save_state(&self, w: &mut crate::snapshot::Writer) -> Result<(), String> {
        use crate::snapshot::Snapshot;
        let Kaypro {
            ram, rom, video, console: _session, serial: _session_too, fdc, sio, stock_floppy: _session_path,
            sys_pio, gp_pio, strobe, printer: _session_printer, cpu_halted: _the_cores,
            bell: _a_sound_not_state,
        } = self;
        w.section(b"RAM ", |w| ram.save(w));
        w.section(b"ROM ", |w| rom.save(w));
        w.section(b"VRAM", |w| w.bytes(&video.contents()));
        w.section(b"PIOS", |w| sys_pio.save(w));
        w.section(b"PIOG", |w| gp_pio.save(w));
        w.bool(*strobe);
        w.section(b"SIO ", |w| sio.save(w));
        // the fdc last: nothing after it can fail once its disks are in
        let mut disks = Ok(());
        w.section(b"FDC ", |w| disks = fdc.save_state(w));
        disks
    }

    fn load_state(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        use crate::snapshot::Snapshot;
        r.section(b"RAM ", |r| self.ram.load(r))?;
        r.section(b"ROM ", |r| self.rom.load(r))?;
        r.section(b"VRAM", |r| self.video.set_contents(r.bytes()?))?;
        r.section(b"PIOS", |r| self.sys_pio.load(r))?;
        r.section(b"PIOG", |r| self.gp_pio.load(r))?;
        self.strobe = r.bool()?;
        r.section(b"SIO ", |r| self.sio.load(r))?;
        r.section(b"FDC ", |r| self.fdc.load_state(r))?;
        // the lines the session drives in: READY is this session's printer
        self.drive_pio_inputs();
        self.select_fdc();
        Ok(())
    }

    fn commit_loaded_disks(&mut self) {
        self.fdc.commit_loaded();
    }

    /// The same decode as `read8`, which has no side effects on this
    /// machine -- the video ram is a locked buffer, the floppy and SIO are
    /// on ports.
    fn peek8(&self, addr: u32) -> Option<u8> {
        let addr = (addr & 0xffff) as u16;
        Some(if self.bank1() && addr < ROM_SIZE as u16 {
            self.rom.peek(addr as u32)
        } else if self.bank1() && (VIDEO_BASE..VIDEO_BASE + VIDEO_RAM_SIZE as u16).contains(&addr) {
            self.video.read((addr - VIDEO_BASE) as usize)
        } else {
            self.ram.peek(addr as u32)
        })
    }

    fn io_read8(&mut self, port: u16) -> u8 {
        match port & 0xff {
            // serial port A: data, control
            0x04 => self.sio.read_data(Ch::A),
            0x06 => self.sio.read_control(Ch::A),
            // serial port B (keyboard): data, control
            0x05 => self.sio.read_data(Ch::B),
            0x07 => self.sio.read_control(Ch::B),
            // floppy: status, track, sector, data
            0x10..=0x13 => self.fdc.read((port & 0x03) as u8),
            // the printer's data port, and the PIOs' channels on solder pads
            0x08 => self.gp_pio.read_data(z80pio::A),
            0x0a => self.gp_pio.read_data(z80pio::B),
            0x1e => self.sys_pio.read_data(z80pio::B),
            // The bitport: its output bits read back exactly as written,
            // and bit 3, READY, off the printer's line. The BIOS keeps the
            // drive-motor state in the port itself -- before every disk
            // operation it reads the port, tests bit 6, and only
            // when it believes the motors are off pays a 50 x 16ms spin-up
            // delay. The C++ instead returned the FDC's INTRQ/DRQ lines in
            // bits 6-7 on read; since a force-interrupt precedes the check,
            // that always read "motors off" and every disk operation cost
            // 800ms of machine time -- invisible while the machine ran
            // uncapped, and a two-minute program load under --throttle.
            // Nothing polls INTRQ/DRQ here: the BIOS waits for the disk
            // with HALT, woken by the lines' NMI gate (`poll_interrupts`).
            0x1c => self.sys_pio.read_data(z80pio::A),
            _ => 0,
        }
    }

    fn io_write8(&mut self, port: u16, val: u8) {
        match port & 0xff {
            // baud rate generators: the serial port's and the keyboard's
            0x00 => self.sio.set_clock_hz(Ch::A, 16 * COM8116_BAUD[(val & 0x0f) as usize]),
            0x0c => self.sio.set_clock_hz(Ch::B, 16 * COM8116_BAUD[(val & 0x0f) as usize]),
            // serial port A: down the line to whatever `--serial` plugged
            // in, or into the ether
            0x04 => {
                if let Some(line) = self.serial.as_mut() {
                    line.put_char(val);
                }
                self.sio.write_data(Ch::A, val);
            }
            0x06 => self.sio.write_control(Ch::A, val),
            // down the keyboard's line, to its beeper
            0x05 => {
                self.bell.ring();
                self.sio.write_data(Ch::B, val);
            }
            0x07 => self.sio.write_control(Ch::B, val),
            // the general-purpose PIO: the Centronics port's data, and B
            0x08 => self.gp_pio.write_data(z80pio::A, val),
            0x09 => self.gp_pio.write_control(z80pio::A, val),
            0x0a => self.gp_pio.write_data(z80pio::B, val),
            0x0b => self.gp_pio.write_control(z80pio::B, val),
            0x10..=0x13 => self.fdc.write((port & 0x03) as u8, val),
            // U57's output 5, which selects nothing on the Kaypro II
            0x14..=0x17 => {}
            // the system PIO: the bitport, whose lines a mode change moves
            // as much as a data write, and B
            0x1c => {
                self.sys_pio.write_data(z80pio::A, val);
                self.bitport_changed();
            }
            0x1d => {
                self.sys_pio.write_control(z80pio::A, val);
                self.bitport_changed();
            }
            0x1e => self.sys_pio.write_data(z80pio::B, val),
            0x1f => self.sys_pio.write_control(z80pio::B, val),
            _ => eprintln!("out to unknown port {port:#x}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::{DriveBayState, DriveControl};
    use std::io::Write;

    /// A bay with nobody at its doors.
    fn bay() -> DriveBayDisplay {
        DriveBayDisplay { state: DriveBayState::new(), control: DriveControl(std::sync::mpsc::channel().0) }
    }

    /// The PIOs as the rom's init table (at 0x05d7) leaves them: every
    /// channel's interrupts off, the bitport at 0x81 in mode 3 with bit 3
    /// the one input, the Centronics data port in mode 0, its B in mode 1.
    fn rom_init((mut sys, display): (Kaypro, Display)) -> (Kaypro, Display) {
        for (port, val) in
            [(0x1d, 0x03), (0x1c, 0x81), (0x1d, 0xcf), (0x1d, 0x08), (0x09, 0x03), (0x09, 0x0f), (0x0b, 0x03), (0x0b, 0x4f)]
        {
            sys.io_write8(port, val);
        }
        (sys, display)
    }

    struct Fixture {
        dir: std::path::PathBuf,
        rom: std::path::PathBuf,
        video_rom: std::path::PathBuf,
        floppy: std::path::PathBuf,
        /// The machine's stock image: a second floppy-sized file, of 0x33s.
        stock: std::path::PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("emu-kaypro-test-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let rom = dir.join("rom.bin");
            let video_rom = dir.join("video.bin");
            let floppy = dir.join("floppy.img");
            // rom byte i = i, so reads are recognisable
            let rom_bytes: Vec<u8> = (0..ROM_SIZE).map(|i| i as u8).collect();
            std::fs::File::create(&rom).unwrap().write_all(&rom_bytes).unwrap();
            std::fs::File::create(&video_rom).unwrap().write_all(&vec![0xaa; VIDEO_ROM_SIZE]).unwrap();
            std::fs::File::create(&floppy).unwrap().write_all(&vec![0x11; 512 * 10 * 40]).unwrap();
            let stock = dir.join("stock.img");
            std::fs::File::create(&stock).unwrap().write_all(&vec![0x33; 512 * 10 * 40]).unwrap();
            Fixture { dir, rom, video_rom, floppy, stock }
        }

        fn build(&self) -> (Kaypro, Display) {
            let (_tx, rx) = std::sync::mpsc::channel();
            let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
            rom_init(Kaypro::new(&self.rom, &self.video_rom, &self.floppy, &self.stock, console, bay()).unwrap())
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    #[test]
    fn resets_with_the_rom_banked_in() {
        let fx = Fixture::new("reset");
        let (mut sys, _) = fx.build();
        assert_eq!(sys.read8(0x0000), 0x00);
        assert_eq!(sys.read8(0x0123), 0x23);
        // and rom writes are dropped
        sys.write8(0x0123, 0x99);
        assert_eq!(sys.read8(0x0123), 0x23);
    }

    /// A debugger poke under the banked-in rom is refused rather than
    /// dropped; with the bank out it reaches the RAM, and video RAM takes
    /// one with the bank in.
    #[test]
    fn a_poke_under_the_rom_is_refused_while_the_rom_is_in() {
        let fx = Fixture::new("poke");
        let (mut sys, _) = fx.build();
        let err = sys.poke8(0x0100, 0x99).unwrap_err();
        assert!(err.contains("rom at 0x0100"), "{err}");
        assert_eq!(sys.read8(0x0100), 0x00, "the rom is unchanged");
        sys.poke8(0x3000, b'A').unwrap();
        assert_eq!(sys.peek8(0x3000), Some(b'A'), "video ram");
        sys.io_write8(0x1c, 0x01); // bank out
        sys.poke8(0x0100, 0x99).unwrap();
        assert_eq!(sys.read8(0x0100), 0x99);
    }

    /// The z80 puts A or B on the high half of the port address; the
    /// board decodes the low byte alone.
    #[test]
    fn the_port_decode_takes_the_low_byte_alone() {
        let fx = Fixture::new("port");
        let (mut sys, _) = fx.build();
        sys.io_write8(0xa51c, 0x00); // bank out, with junk on the high byte
        sys.write8(0x0123, 0x99);
        assert_eq!(sys.read8(0x0123), 0x99);
        assert_eq!(sys.io_read8(0x5a1c), 0x00, "the system port reads back");
    }

    #[test]
    fn bank_switch_exposes_ram_underneath() {
        let fx = Fixture::new("bank");
        let (mut sys, _) = fx.build();
        // bank 0: the whole 64K is ram, including under the rom and video
        sys.io_write8(0x1c, 0x00);
        sys.write8(0x0123, 0x99);
        sys.write8(0x3000, 0x77);
        assert_eq!(sys.read8(0x0123), 0x99);
        assert_eq!(sys.read8(0x3000), 0x77);
        // back to bank 1: rom and (still zero) video ram are in front
        sys.io_write8(0x1c, 0x80);
        assert_eq!(sys.read8(0x0123), 0x23);
        assert_eq!(sys.read8(0x3000), 0x00);
        // and the ram is still there behind them
        sys.io_write8(0x1c, 0x00);
        assert_eq!(sys.read8(0x0123), 0x99);
    }

    #[test]
    fn video_writes_land_in_the_shared_buffer_and_dirty_it() {
        let fx = Fixture::new("video");
        let (mut sys, display) = fx.build();
        let Display::CharCell { video, .. } = display else {
            panic!("kaypro builds a char-cell display");
        };
        assert!(!video.take_dirty());
        sys.write8(0x3000 + 128 * 2 + 5, b'K');
        assert!(video.take_dirty());
        assert_eq!(video.read(128 * 2 + 5), b'K');
        assert_eq!(sys.read8(0x3000 + 128 * 2 + 5), b'K');
        // the top of the video window is the last video byte, not ram
        sys.write8(0x3fff, 0x42);
        assert_eq!(video.read(0xfff), 0x42);
        // and the byte past it is plain ram
        sys.write8(0x4000, 0x43);
        assert_eq!(video.read(0), 0x00);
    }

    #[test]
    fn display_carries_the_font_rom() {
        let fx = Fixture::new("font");
        let (_, display) = fx.build();
        let Display::CharCell { title, font_rom, .. } = display else {
            panic!("kaypro builds a char-cell display");
        };
        assert_eq!(font_rom.len(), VIDEO_ROM_SIZE);
        assert!(font_rom.iter().all(|&b| b == 0xaa));
        assert_eq!(title, WINDOW_TITLE);
    }

    /// Program the keyboard channel the way the rom's table at $05c2 does:
    /// reset, 300 baud on the generator, x16 clock with one stop bit, eight
    /// bits in with the receiver on, RTS off, and no interrupts.
    fn init_keyboard(sys: &mut Kaypro) {
        sys.io_write8(0x07, 0x18);
        sys.io_write8(0x0c, 0x05);
        for byte in [0x04, 0x44, 0x03, 0xc1, 0x05, 0xe8, 0x01, 0x00] {
            sys.io_write8(0x07, byte);
        }
    }

    /// A line on the RS-232 port, as `--serial` plugs one in: what arrives
    /// reaches channel A a frame after it is sent, with the channel
    /// programmed as the rom's table leaves it -- RTS off, which the far
    /// end does not wait on; what the guest writes to port 0x04 goes down
    /// the line. None of it touches the keyboard's channel.
    #[test]
    fn the_serial_port_is_channel_a() {
        let fx = Fixture::new("serial");
        let (mut sys, _) = fx.build();
        let (line_tx, line_rx) = std::sync::mpsc::channel();
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        sys.attach_serial(ConsoleEndpoint::new(line_rx, Box::new(Shared(sent.clone()))));
        // the rom's table for channel A, at 9600 baud rather than its 300:
        // 2,604 cycles a character
        sys.io_write8(0x06, 0x18);
        sys.io_write8(0x00, 0x0e);
        for byte in [0x04, 0x44, 0x03, 0xe1, 0x05, 0xe8, 0x01, 0x00] {
            sys.io_write8(0x06, byte);
        }
        line_tx.send(b'k').unwrap();
        sys.poll_interrupts(2_603);
        assert_eq!(sys.io_read8(0x06) & 0x01, 0, "a frame on the wire");
        sys.poll_interrupts(1);
        assert_ne!(sys.io_read8(0x06) & 0x01, 0, "here, RTS off notwithstanding");
        assert_eq!(sys.io_read8(0x04), b'k');
        assert_eq!(sys.io_read8(0x07) & 0x01, 0, "nothing on the keyboard's channel");
        sys.io_write8(0x04, b'Z');
        assert_eq!(*sent.lock().unwrap(), b"Z");
    }

    /// A byte sink a test can read back.
    struct Shared(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A keystroke arrives on SIO channel B a frame time after it is typed
    /// -- 300 baud, ten bits, 83,333 cycles of the 2.5 MHz clock -- and
    /// asks for no interrupt, the rom's WR1 being zero. The keyboard has no
    /// RTS input, so the rom's RTS-off does not hold it.
    #[test]
    fn keyboard_arrives_on_sio_channel_b_at_300_baud() {
        let fx = Fixture::new("kbd");
        let (tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        let (mut sys, _) = rom_init(Kaypro::new(&fx.rom, &fx.video_rom, &fx.floppy, &fx.stock, console, bay()).unwrap());
        init_keyboard(&mut sys);
        assert_eq!(sys.io_read8(0x07) & 0x01, 0);
        tx.send(b'x').unwrap();
        assert!(!sys.poll_interrupts(83_332).irq);
        assert_eq!(sys.io_read8(0x07) & 0x01, 0, "still on the wire");
        assert!(!sys.poll_interrupts(1).irq, "no interrupt asked for");
        assert_ne!(sys.io_read8(0x07) & 0x01, 0);
        assert_eq!(sys.io_read8(0x05), b'x');
        assert_eq!(sys.io_read8(0x07) & 0x01, 0);
    }

    /// The floppy controller's INTRQ and DRQ are the NMI line while the
    /// Z80 is halted: a read sector raises it for each byte, a byte time
    /// apart, and reading the data register drops it again -- the edges
    /// the rom's `HALT; INI` loop sleeps for.
    #[test]
    fn the_floppy_drives_nmi_a_byte_at_a_time() {
        let fx = Fixture::new("nmi");
        let (mut sys, _) = fx.build();
        sys.set_halt_line(true); // asleep in the loop's HALT
        assert!(!sys.poll_interrupts(0).nmi);
        sys.io_write8(0x1c, 0x81); // bank in, drive a selected, motors on
        sys.io_write8(0x10, 0x88); // read sector
        assert!(!sys.poll_interrupts(79).nmi);
        assert!(sys.poll_interrupts(1).nmi, "drq");
        sys.io_read8(0x13);
        assert!(!sys.poll_interrupts(0).nmi, "taken");
        assert!(sys.poll_interrupts(80).nmi, "the next");
    }

    /// HALT* gates the floppy's NMI: a request raised while the Z80 runs
    /// reaches the pin only once it halts. A guest polling the status
    /// register takes no NMI however long the request stands.
    #[test]
    fn the_floppys_nmi_waits_for_halt() {
        let fx = Fixture::new("nmigate");
        let (mut sys, _) = fx.build();
        sys.io_write8(0x1c, 0x81);
        sys.io_write8(0x10, 0x00); // restore: INTRQ when the stepping ends
        sys.set_halt_line(false);
        assert!(!sys.poll_interrupts(1_000_000).nmi, "running: gated off");
        assert_eq!(sys.io_read8(0x10) & 0x01, 0, "though the command is done");
        sys.io_write8(0x10, 0x88); // read sector: DRQ a byte time on
        assert!(!sys.poll_interrupts(80).nmi, "a drq while running");
        sys.set_halt_line(true);
        assert!(sys.poll_interrupts(0).nmi, "the pin follows the halt");
        sys.set_halt_line(false);
        assert!(!sys.poll_interrupts(0).nmi, "and drops on the wake");
    }

    /// Run the Z80 on `sys` from `pc` until it reaches `end`, at most
    /// `limit` instructions; the cpu as it was there.
    fn run_z80(sys: &mut Kaypro, program: &[u8], pc: u16, end: u16, limit: u32) -> crate::cpu::z80::CpuZ80 {
        use crate::cpu::Cpu;
        for (i, &b) in program.iter().enumerate() {
            sys.write8(pc as u32 + i as u32, b);
        }
        let mut cpu = crate::cpu::z80::CpuZ80::new();
        assert!(cpu.set_register("PC", pc as u32));
        assert!(cpu.set_register("SP", 0xf000));
        for _ in 0..limit {
            if cpu.pc() == end as u32 {
                return cpu;
            }
            cpu.step(sys);
        }
        panic!("never reached {end:#06x}; pc {:#06x}", cpu.pc());
    }

    /// A guest that polls the status register while the controller
    /// interrupts takes no NMI, the Z80 never halting: FORMAT.COM's Restore,
    /// with nothing at 0x0066 to come back from one.
    #[test]
    fn a_polled_command_takes_no_nmi() {
        use crate::cpu::Cpu;
        let fx = Fixture::new("polled");
        let (mut sys, _) = fx.build();
        sys.io_write8(0x1c, 0x01); // ram in, drive a, motors on
        assert_eq!(sys.read8(0x66), 0, "a nop slide into the program");
        #[rustfmt::skip]
        let program = [
            0xaf,             // 8000 xor a
            0xd3, 0x10,       // 8001 out (0x10),a   restore
            0xdb, 0x10,       // 8003 in a,(0x10)
            0xcb, 0x47,       // 8005 bit 0,a
            0x20, 0xfa,       // 8007 jr nz,8003
            0x18, 0xfe,       // 8009 jr $
        ];
        let cpu = run_z80(&mut sys, &program, 0x8000, 0x8009, 100_000);
        // the INTRQ rose and the loop's next status read took it down
        assert_eq!(cpu.registers().iter().find(|r| r.name == "SP").unwrap().value, 0xf000, "nothing stacked");
    }

    /// FORMAT.COM's own Write Track loop -- `HALT; OUTI` for each byte, a
    /// RET planted at 0x0066, then a busy poll -- on the core, formats a
    /// track of the image.
    #[test]
    fn the_format_loop_writes_a_track() {
        format_loop("formatloop", false);
    }

    /// The same loop under `--fast-io` writes the same track at the loop's
    /// own speed, 65 cycles a byte against the disk's 80, and the
    /// revolution ends a byte time after the guest's last byte rather than
    /// at the index.
    #[test]
    fn the_format_loop_writes_the_same_track_under_fast_io() {
        let (timed, timed_cycles) = format_loop("formatloop-timed", false);
        let (fast, fast_cycles) = format_loop("formatloop-fast", true);
        assert!(timed == fast, "the same image");
        assert!(timed_cycles >= 6250 * 80, "timed {timed_cycles}: a revolution");
        assert!(fast_cycles <= 6082 * 66, "fast {fast_cycles}: the loop's own time");
    }

    /// Run FORMAT's Write Track loop for track 0 on the core; the image
    /// after, and the cycles the loop took.
    fn format_loop(name: &str, fast_io: bool) -> (Vec<u8>, u64) {
        use crate::cpu::Cpu;
        let fx = Fixture::new(name);
        let (mut sys, _) = fx.build();
        if fast_io {
            sys.set_fast_io();
        }
        let stream = crate::dev::wd1793::kaypro_format_stream(0, |s| 0xa0 + s);
        for (i, &b) in stream.iter().enumerate() {
            sys.ram.write_byte(0x9000 + i as u32, b);
        }
        let [lo, hi] = (stream.len() as u16).to_le_bytes();
        #[rustfmt::skip]
        let program = [
            0x3e, 0x01,       // 8000 ld a,0x01
            0xd3, 0x1c,       // 8002 out (0x1c),a   ram in, drive a, motors on
            0x3e, 0xc9,       // 8004 ld a,0xc9
            0x32, 0x66, 0x00, // 8006 ld (0x0066),a  ret
            0x21, 0x00, 0x90, // 8009 ld hl,0x9000
            0x11, lo, hi,     // 800c ld de,len
            0x0e, 0x13,       // 800f ld c,0x13
            0x3e, 0xf4,       // 8011 ld a,0xf4
            0xd3, 0x10,       // 8013 out (0x10),a   write track
            0x76,             // 8015 halt
            0xed, 0xa3,       // 8016 outi
            0x1b,             // 8018 dec de
            0x7a,             // 8019 ld a,d
            0xb3,             // 801a or e
            0xc2, 0x15, 0x80, // 801b jp nz,8015
            0xdb, 0x10,       // 801e in a,(0x10)
            0xcb, 0x47,       // 8020 bit 0,a
            0x20, 0xfa,       // 8022 jr nz,801e
            0x18, 0xfe,       // 8024 jr $
        ];
        // to the write track command, then count the loop's cycles
        let mut cpu = run_z80(&mut sys, &program, 0x8000, 0x8015, 100);
        let mut cycles = 0u64;
        for _ in 0..1_000_000 {
            if cpu.pc() == 0x8024 {
                break;
            }
            cpu.step(&mut sys);
            cycles += cpu.last_step_cycles() as u64;
        }
        assert_eq!(cpu.pc(), 0x8024, "the loop never finished");
        let image = std::fs::read(&fx.floppy).unwrap();
        for s in 0..10 {
            assert!(image[s * 512..(s + 1) * 512].iter().all(|&b| b == 0xa0 + s as u8), "sector {s}");
        }
        assert_eq!(image[10 * 512], 0x11, "track 1 untouched");
        assert_ne!(sys.fdc.read(0) & 0x04, 0, "lost data past the guest's last byte");
        (image, cycles)
    }

    /// A write to a protected disk: the chip refuses before the first DRQ
    /// and its INTRQ stands, so each of the loop's `HALT`s is a fresh NMI
    /// edge, and the loop runs through its 512 writing nothing, to find
    /// Write Protect in the status. CP/M makes that a Bad Sector.
    #[test]
    fn a_protected_disk_lets_the_write_loop_run_out() {
        let fx = Fixture::new("protected");
        let mut perms = std::fs::metadata(&fx.floppy).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&fx.floppy, perms).unwrap();
        let (mut sys, _) = fx.build();
        #[rustfmt::skip]
        let program = [
            0x3e, 0x01,       // 8000 ld a,0x01
            0xd3, 0x1c,       // 8002 out (0x1c),a   ram in, drive a, motors on
            0x3e, 0xc9,       // 8004 ld a,0xc9
            0x32, 0x66, 0x00, // 8006 ld (0x0066),a  ret
            0x21, 0x00, 0x90, // 8009 ld hl,0x9000
            0x11, 0x00, 0x02, // 800c ld de,512
            0x0e, 0x13,       // 800f ld c,0x13
            0x3e, 0xa8,       // 8011 ld a,0xa8
            0xd3, 0x10,       // 8013 out (0x10),a   write sector
            0x76,             // 8015 halt
            0xed, 0xa3,       // 8016 outi
            0x1b,             // 8018 dec de
            0x7a,             // 8019 ld a,d
            0xb3,             // 801a or e
            0xc2, 0x15, 0x80, // 801b jp nz,8015
            0xdb, 0x10,       // 801e in a,(0x10)
            0x18, 0xfe,       // 8020 jr $
        ];
        run_z80(&mut sys, &program, 0x8000, 0x8020, 100_000);
        assert_ne!(sys.fdc.read(0) & 0x40, 0, "write protect");
        assert!(std::fs::read(&fx.floppy).unwrap().iter().all(|&b| b == 0x11), "nothing written");
    }

    /// At power-on the system PIO drives nothing and the bitport's lines
    /// are pulled up: the rom is in, the motors are off, and a read is the
    /// lines -- READY busy, with no printer.
    #[test]
    fn the_bitport_powers_up_driving_nothing_with_the_rom_in() {
        let fx = Fixture::new("powerup");
        let (_tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        let (mut sys, _) = Kaypro::new(&fx.rom, &fx.video_rom, &fx.floppy, &fx.stock, console, bay()).unwrap();
        assert_eq!(sys.read8(0x0005), 0x05, "the rom");
        assert!(!sys.motor_on());
        assert_eq!(sys.io_read8(0x1c), 0xf7);
        sys.io_write8(0x1c, 0x01);
        assert_eq!(sys.read8(0x0005), 0x05, "a write before mode 3 drives nothing");
    }

    /// A printer on the Centronics port: READY reads ready, and the byte on
    /// the data port goes to it on STROBE's rising edge -- the rom's LIST
    /// routine, port by port. Unplugged, READY reads busy.
    #[test]
    fn the_printer_takes_a_byte_on_strobe() {
        #[derive(Clone, Default)]
        struct Paper(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl Write for Paper {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let fx = Fixture::new("printer");
        let (mut sys, _) = fx.build();
        assert_eq!(sys.io_read8(0x1c) & 0x08, 0, "no printer: busy");
        let paper = Paper::default();
        sys.attach_printer(Box::new(paper.clone()));
        let list = |sys: &mut Kaypro, c: u8| {
            assert_ne!(sys.io_read8(0x1c) & 0x08, 0, "ready");
            sys.io_write8(0x08, c);
            let bits = sys.io_read8(0x1c);
            sys.io_write8(0x1c, bits | 0x10);
            sys.io_write8(0x1c, bits & !0x10);
        };
        for &c in b"OK\r\n" {
            list(&mut sys, c);
        }
        sys.io_write8(0x08, b'x');
        let bits = sys.io_read8(0x1c);
        sys.io_write8(0x1c, bits | 0x10);
        sys.io_write8(0x1c, bits | 0x10); // held high: no second byte
        assert_eq!(*paper.0.lock().unwrap(), b"OK\r\nx");
        assert_eq!(sys.io_read8(0x08), b'x', "the data port reads back");
    }

    /// A byte down the keyboard's line rings its bell, which the window
    /// holds: the rom's ^G is a 4 written to the channel's data port.
    #[test]
    fn a_byte_to_the_keyboard_rings_its_bell() {
        let fx = Fixture::new("bell");
        let (mut sys, display) = fx.build();
        let Display::CharCell { bell, .. } = display else {
            panic!("a character screen");
        };
        assert_eq!(bell.rings(), 0);
        sys.io_write8(0x05, 0x04);
        assert_eq!(bell.rings(), 1);
        sys.io_write8(0x04, 0x07);
        assert_eq!(bell.rings(), 1, "the serial port's BEL is the far end's");
    }

    /// The baud rate generator's code sets the rate: 9600 is 260 cycles a
    /// character.
    #[test]
    fn the_baud_rate_generator_code_sets_the_keyboards_rate() {
        let fx = Fixture::new("baud");
        let (tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        let (mut sys, _) = rom_init(Kaypro::new(&fx.rom, &fx.video_rom, &fx.floppy, &fx.stock, console, bay()).unwrap());
        init_keyboard(&mut sys);
        sys.io_write8(0x0c, 0x0e);
        tx.send(b'y').unwrap();
        sys.poll_interrupts(2_603);
        assert_eq!(sys.io_read8(0x07) & 0x01, 0);
        sys.poll_interrupts(1);
        assert_ne!(sys.io_read8(0x07) & 0x01, 0);
    }

    /// The system port reads back the byte as written, the motor bit
    /// included. This is load-bearing for speed, not just fidelity: the
    /// BIOS keeps its drive-motor state in the latch (bit 6, active low)
    /// and pays a 800ms spin-up delay whenever a readback claims the
    /// motors are off. A model that substitutes FDC lines into bits 6-7 on
    /// read -- as the C++ did -- makes it pay that delay before every disk
    /// operation, which stretched CP/M's boot to 32 machine-seconds and a
    /// 40KB program load to two minutes.
    #[test]
    fn the_latch_reads_back_what_was_written_and_selects_drives() {
        let fx = Fixture::new("latch");
        let (mut sys, _) = fx.build();
        sys.io_write8(0x1c, 0xc1); // motors off (bit 6 set)
        assert_eq!(sys.io_read8(0x1c), 0xc1);
        // and, motors off, the drive is not ready even though selected
        assert_ne!(sys.io_read8(0x10) & 0x80, 0);
        sys.io_write8(0x1c, 0x81); // motors on
        assert_eq!(
            sys.io_read8(0x1c),
            0x81,
            "the motor bit must survive the readback or the BIOS re-pays the spin-up delay"
        );
        // no drive selected (bits 0-1 clear): not ready
        sys.io_write8(0x1c, 0x80);
        assert_ne!(sys.io_read8(0x10) & 0x80, 0);
        // select drive A: ready, and a sector read streams data
        sys.io_write8(0x1c, 0x81);
        assert_eq!(sys.io_read8(0x10) & 0x80, 0);
        sys.io_write8(0x10, 0x80);
        sys.poll_interrupts(80); // the first byte's time
        assert_eq!(sys.io_read8(0x13), 0x11);
    }

    /// Drive B is its own slot: empty at power-on, filled by the door,
    /// read through the latch's second select bit; and the bay's light
    /// counters follow the select bits as the latch is written, gated by
    /// the motor bit.
    #[test]
    fn drive_b_is_a_second_slot_filled_by_the_door() {
        let fx = Fixture::new("driveb");
        let (_tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        let bay = bay();
        let state = bay.state.clone();
        let (mut sys, _) = rom_init(Kaypro::new(&fx.rom, &fx.video_rom, &fx.floppy, &fx.stock, console, bay).unwrap());
        assert_eq!(state.mounted(0), Some(fx.floppy.clone()));
        assert_eq!(state.mounted(1), None);
        sys.io_write8(0x1c, 0x82); // select B
        assert_ne!(sys.io_read8(0x10) & 0x80, 0, "empty");
        // a second image, distinguishable from A's 0x11
        let b_path = fx.dir.join("b.img");
        std::fs::File::create(&b_path).unwrap().write_all(&vec![0x22; 512 * 10 * 40]).unwrap();
        sys.change_disk(1, Some(DiskImage::open(b_path.clone()).unwrap())).unwrap();
        assert_eq!(state.mounted(1), Some(b_path));
        assert_eq!(sys.io_read8(0x10) & 0x80, 0);
        sys.io_write8(0x10, 0x80);
        sys.poll_interrupts(80);
        assert_eq!(sys.io_read8(0x13), 0x22);
        sys.io_write8(0x10, 0xd0);
        sys.io_write8(0x1c, 0x81); // select A
        sys.io_write8(0x10, 0x80);
        sys.poll_interrupts(80);
        assert_eq!(sys.io_read8(0x13), 0x11);
        sys.io_write8(0x10, 0xd0);
        // the lights: A was selected for the last 80 cycles and B for 80
        let s = state.snapshot();
        assert_eq!(s.select_on, [80, 80]);
        assert_eq!(s.cycles, 160);
        sys.io_write8(0x1c, 0x80); // neither
        sys.poll_interrupts(50);
        let s = state.snapshot();
        assert_eq!(s.select_on, [80, 80], "nothing lit");
        assert_eq!(s.cycles, 210);
        sys.io_write8(0x1c, 0xc1); // A selected, motors off: the rom's idle
        sys.poll_interrupts(50);
        let s = state.snapshot();
        assert_eq!(s.select_on, [80, 80], "the light goes out with the motors");
        assert_eq!(s.cycles, 260);
        // eject A: the mounted name goes, and the drive reads not ready
        sys.change_disk(0, None).unwrap();
        assert_eq!(state.mounted(0), None);
        sys.io_write8(0x1c, 0x81);
        assert_ne!(sys.io_read8(0x10) & 0x80, 0);
    }

    /// A door refuses a file that isn't one floppy's worth of bytes, or a
    /// drive the machine doesn't have, and the drive keeps what it had.
    #[test]
    fn the_door_refuses_what_is_not_a_floppy() {
        let fx = Fixture::new("refuse");
        let (_tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        let bay = bay();
        let state = bay.state.clone();
        let (mut sys, _) = rom_init(Kaypro::new(&fx.rom, &fx.video_rom, &fx.floppy, &fx.stock, console, bay).unwrap());
        let short = fx.dir.join("short.img");
        std::fs::write(&short, [0u8; 512]).unwrap();
        let err = sys.change_disk(0, Some(DiskImage::open(short).unwrap())).unwrap_err();
        assert!(err.contains("512 bytes"), "{err}");
        assert_eq!(state.mounted(0), Some(fx.floppy.clone()), "A keeps its disk");
        let err = sys.change_disk(2, None).unwrap_err();
        assert!(err.contains("no drive 2"), "{err}");
        assert!(sys.change_disk(1, Some(DiskImage::open(fx.floppy.clone()).unwrap())).is_ok());
        assert_eq!(state.mounted(1), Some(fx.floppy.clone()));
    }

    /// Write sector `sector` of track 0 on the selected drive with
    /// `byte`, through the ports and the NMI line, as the rom's loop does,
    /// halted between bytes; returns the status at the end.
    fn write_sector_through_the_ports(sys: &mut Kaypro, sector: u8, byte: u8) -> u8 {
        sys.set_halt_line(true);
        sys.io_write8(0x11, 0); // track
        sys.io_write8(0x12, sector);
        sys.io_write8(0x10, 0xa8); // write sector
        for _ in 0..512 {
            if !sys.poll_interrupts(80).nmi {
                break; // refused: no byte was asked for
            }
            sys.io_write8(0x13, byte);
        }
        sys.poll_interrupts(160);
        sys.io_read8(0x10)
    }

    /// A guest's Write Sector reaches the image file in the drive.
    #[test]
    fn a_written_sector_lands_in_the_image() {
        let fx = Fixture::new("write");
        let (mut sys, _) = fx.build();
        sys.io_write8(0x1c, 0x81); // bank in, drive a, motors on
        let status = write_sector_through_the_ports(&mut sys, 3, 0x5a);
        assert_eq!(status & 0x71, 0, "not busy, no error bits: {status:#04x}");
        let on_disk = std::fs::read(&fx.floppy).unwrap();
        assert!(on_disk[3 * 512..4 * 512].iter().all(|&b| b == 0x5a));
        assert_eq!(on_disk[4 * 512], 0x11, "nothing past it");
    }

    /// Read sector `sector` of track 0 on the selected drive through the
    /// ports, and return its first byte.
    fn first_byte_of_sector(sys: &mut Kaypro, sector: u8) -> u8 {
        sys.io_write8(0x10, 0xd0);
        sys.io_write8(0x11, 0);
        sys.io_write8(0x12, sector);
        sys.io_write8(0x10, 0x88);
        sys.poll_interrupts(80);
        let b = sys.io_read8(0x13);
        sys.io_write8(0x10, 0xd0);
        b
    }

    /// The stock floppy is copy-on-write whichever way it goes in: at
    /// power-on, and through a door, even when the door opened it for
    /// writing. The session reads back what it wrote; the file never
    /// changes. An ordinary image through the same door is written for
    /// real.
    #[test]
    fn the_stock_floppy_is_never_written() {
        let fx = Fixture::new("stock");
        let (_tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        let (mut sys, _) = rom_init(Kaypro::new(&fx.rom, &fx.video_rom, &fx.stock, &fx.stock, console, bay()).unwrap());
        sys.io_write8(0x1c, 0x81);
        assert_eq!(sys.io_read8(0x10) & 0x40, 0, "writable, not protected");
        let status = write_sector_through_the_ports(&mut sys, 0, 0x5a);
        assert_eq!(status & 0x71, 0, "{status:#04x}");
        assert_eq!(first_byte_of_sector(&mut sys, 0), 0x5a, "the session keeps its write");
        // through a door, opened read-write
        let image = DiskImage::open(fx.stock.clone()).unwrap();
        assert!(!image.write_protected && !image.is_copy_on_write(), "the file itself is writable");
        sys.change_disk(1, Some(image)).unwrap();
        sys.io_write8(0x1c, 0x82);
        assert_eq!(first_byte_of_sector(&mut sys, 0), 0x33, "a fresh copy: A's write is not in it");
        write_sector_through_the_ports(&mut sys, 1, 0x5a);
        assert_eq!(first_byte_of_sector(&mut sys, 1), 0x5a);
        assert!(std::fs::read(&fx.stock).unwrap().iter().all(|&b| b == 0x33), "the file is untouched");
        // and an ordinary image in the same door is written through
        sys.change_disk(1, Some(DiskImage::open(fx.floppy.clone()).unwrap())).unwrap();
        write_sector_through_the_ports(&mut sys, 1, 0x5a);
        assert!(std::fs::read(&fx.floppy).unwrap()[512..1024].iter().all(|&b| b == 0x5a));
    }

    #[test]
    fn missing_roms_are_errors() {
        let fx = Fixture::new("missing");
        let (_tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        let bad = fx.dir.join("nope.bin");
        assert!(Kaypro::new(&bad, &fx.video_rom, &fx.floppy, &fx.stock, console, bay()).is_err());
        let (_tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        assert!(Kaypro::new(&fx.rom, &bad, &fx.floppy, &fx.stock, console, bay()).is_err());
        // a missing floppy is not: the controller just reports not-ready
        let (_tx, rx) = std::sync::mpsc::channel();
        let console = ConsoleEndpoint::new(rx, Box::new(Vec::new()));
        let (mut sys, _) = rom_init(Kaypro::new(&fx.rom, &fx.video_rom, &bad, &fx.stock, console, bay()).unwrap());
        sys.io_write8(0x1c, 0x81);
        assert_ne!(sys.io_read8(0x10) & 0x80, 0);
    }
}
