// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The bus a CPU talks to, and the devices hanging off it.
//!
//! This is the half of the C++ `System` class that the CPU actually needs: the
//! address decode and the memory/IO primitives. Construction, ROM loading and
//! metadata live in `system` instead. Splitting them is what breaks the C++
//! ownership cycle (`System` owns `Cpu` by `unique_ptr` while `Cpu` holds a
//! `System&` back-reference): here the CPU holds nothing, and the bus is passed
//! into each `step()`.

/// Byte order for a multi-byte bus access. The CPU is the authority: 6800 and
/// 6809 are big-endian, the z80 is little-endian.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Endian {
    Little,
    Big,
}

/// Interrupt lines as seen by the CPU. The lines live in the machine (which
/// knows what's wired to them); how they're serviced lives in the CPU.
///
/// The two Z80 machines drive this from their SIO: on the RC2014 a waiting
/// character is the only way the factory rom sees a keystroke; the Kaypro's
/// rom programs its SIO to request nothing, so there it is wired and idle.
/// The Kaypro's floppy controller drives NMI -- its INTRQ and DRQ are ORed
/// onto the pin, and the rom's transfer loops sleep in HALT for each one.
/// The 6800 and 6809 cores take IRQ and NMI too, and the 6809 FIRQ, which
/// only it has; the Altair 680 drives IRQ from its ACIA. The Raytheon 703 runs interrupts for real too, but its 16
/// prioritized levels don't fit this set of lines -- see
/// `poll_interrupt_lines`.
///
/// All are levels as the wires are. The core makes NMI's edge itself, and
/// what a maskable interrupt puts on the data bus comes from
/// `interrupt_acknowledge`, not from here.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct IntStatus {
    pub irq: bool,
    pub nmi: bool,
    /// the 6809's fast interrupt; nothing else reads it
    pub firq: bool,
}

impl IntStatus {
    pub const NONE: IntStatus = IntStatus { irq: false, nmi: false, firq: false };
}

/// A device mapped into the memory space.
///
/// Mirrors the C++ `MemoryDevice` (`dev/memory.h`). `read_byte` takes `&mut
/// self` because reads genuinely mutate: the MC6850 and uart16550 pull a
/// character from the console and clear pending-rx state on read.
///
/// Note this covers only memory-mapped devices. Port-mapped devices (z80 SIO,
/// WD1793) are concrete structs a machine drives from `io_read8`/`io_write8`;
/// they are not `MemoryDevice` in the C++ either.
pub trait MemoryDevice {
    fn read_byte(&mut self, addr: u32) -> u8;
    fn write_byte(&mut self, addr: u32, val: u8);
}

/// The bus. A machine implements this and does all its own address decoding.
///
/// Address is `u32` so the same trait covers 8/16/24/32-bit address spaces.
/// Data width is expressed by *which* accessor a machine overrides: an
/// 8-bit-data machine implements only `read8`/`write8` and inherits the
/// composed wide accessors below, which generalize the C++
/// `System::MemRead16`.
pub trait Bus {
    fn read8(&mut self, addr: u32) -> u8;
    fn write8(&mut self, addr: u32, val: u8);

    /// A read with no side effects, for the debugger. `None` means there is
    /// nothing at the address, or a device register whose read would change
    /// what the guest sees -- an ACIA pulls a character on any register
    /// read -- and the debugger says so rather than reading it: nothing it
    /// looks at may alter the machine it is looking at.
    fn peek8(&self, _addr: u32) -> Option<u8> {
        None
    }

    /// A debugger write. The default is the guest's own write, device
    /// registers included -- poking one is the point. Err is a write the
    /// machine would drop on the floor, a rom in the way or nothing decoded
    /// at the address, said rather than silently lost.
    fn poke8(&mut self, addr: u32, val: u8) -> Result<(), String> {
        self.write8(addr, val);
        Ok(())
    }

    /// Port IO, z80 systems only. Machines without a separate IO space inherit
    /// these no-ops.
    fn io_read8(&mut self, _port: u16) -> u8 {
        0
    }
    fn io_write8(&mut self, _port: u16, _val: u8) {}

    /// 16-bit port IO, for the Raytheon 703's DIO channel: `DIN`/`DOT` move a
    /// whole word between ACR and the addressed device in one operation, so
    /// this is a distinct primitive rather than two `io_read8`s. The port is
    /// the instruction's low byte, a 4-bit device number and a 4-bit function
    /// code. An absent device reads zero, which is what the hardware does.
    fn io_read16(&mut self, _port: u8) -> u16 {
        0
    }
    fn io_write16(&mut self, _port: u8, _val: u16) {}

    /// The 703's reset line, `REXT` on the DIO connector J2: the core drives
    /// it from its own reset, power on and the RESET switch alike, and each
    /// controller drops what it was doing. What an operator put in a device
    /// -- a tape, a platter -- stays there. The PDP-8's core calls it as well,
    /// for a board whose reset does more than CAF, which follows it.
    fn reset_devices(&mut self) {}

    /// The PDP-8's IOT, for a device on the bus: the whole instruction --
    /// its device code in bits 3-8 and its three pulses in 9-11 -- with
    /// the accumulator on the data lines. The device answers with the
    /// accumulator as it leaves it and whether to skip the next
    /// instruction. `6007`, CAF, comes here too after the processor has
    /// cleared itself: it is the bus's INITIALIZE, which every device takes.
    /// Nothing answering leaves the accumulator alone and skips nothing.
    ///
    /// `field` is the data field, which some of the DECmate II's hardware
    /// takes as an address line, with 10 (octal) added when the program is
    /// in a 6120's panel mode. That chip's `WSR` comes here too: a board
    /// that takes it for its own says to skip, and it does not then load
    /// the switch register.
    fn pdp8_iot(&mut self, _instruction: u16, ac: u16, _field: u8) -> (u16, bool) {
        (ac, false)
    }

    fn read16(&mut self, addr: u32, e: Endian) -> u16 {
        let a = self.read8(addr) as u16;
        let b = self.read8(addr.wrapping_add(1)) as u16;
        match e {
            Endian::Big => (a << 8) | b,
            Endian::Little => (b << 8) | a,
        }
    }

    fn write16(&mut self, addr: u32, val: u16, e: Endian) {
        let (first, second) = match e {
            Endian::Big => ((val >> 8) as u8, val as u8),
            Endian::Little => (val as u8, (val >> 8) as u8),
        };
        self.write8(addr, first);
        self.write8(addr.wrapping_add(1), second);
    }

    fn read32(&mut self, addr: u32, e: Endian) -> u32 {
        let a = self.read16(addr, e) as u32;
        let b = self.read16(addr.wrapping_add(2), e) as u32;
        match e {
            Endian::Big => (a << 16) | b,
            Endian::Little => (b << 16) | a,
        }
    }

    fn write32(&mut self, addr: u32, val: u32, e: Endian) {
        let (first, second) = match e {
            Endian::Big => ((val >> 16) as u16, val as u16),
            Endian::Little => (val as u16, (val >> 16) as u16),
        };
        self.write16(addr, first, e);
        self.write16(addr.wrapping_add(2), second, e);
    }

    /// Interrupt lines currently asserted. Default: nothing is wired up.
    ///
    /// `&mut self` for the same reason `MemoryDevice::read_byte` takes it: a
    /// machine may have to pull from its console to learn whether a receiver
    /// has anything, and that pull mutates. `elapsed_cycles` is the time
    /// base, as for `poll_interrupt_lines`: a serial port counts the
    /// machine's cycles to clock a character in at its baud rate.
    fn poll_interrupts(&mut self, _elapsed_cycles: u32) -> IntStatus {
        IntStatus::NONE
    }

    /// Cycles for which a device has had the memory to itself, and the
    /// processor waited, since this was last asked: time to add to the
    /// instruction's own. The 6120's core alone asks, after each one.
    /// Default: nothing takes the memory.
    fn take_dma_cycles(&mut self) -> u32 {
        0
    }

    /// The core's HALT* output, as a level: whether it is asleep in a
    /// `HALT`. A core that has the pin sets it before every
    /// `poll_interrupts`, so a machine that gates a line with it -- the
    /// Kaypro's floppy NMI -- answers for the state the core is in now.
    /// Default: nothing is wired to it.
    fn set_halt_line(&mut self, _halted: bool) {}

    /// The maskable interrupt acknowledge cycle: the core has accepted the
    /// interrupt and reads the data bus. The requesting device answers with
    /// its vector (IM 2), or with an instruction (IM 0), and marks itself
    /// under service until `interrupt_return`. Nothing answering is the
    /// pulled-up bus, `0xff` -- `rst 0x38` in IM 0, and a vector nothing
    /// sensible points at in IM 2.
    fn interrupt_acknowledge(&mut self) -> u8 {
        0xff
    }

    /// The core executed `RETI`: the device under service releases the
    /// daisy chain, and whatever it was holding back may request again.
    fn interrupt_return(&mut self) {}

    /// Prioritized interrupt lines that have *pulsed* since the last call, one
    /// bit per level (bit n = level n). Take-and-clear: a machine returns each
    /// pulse exactly once, and the core latches it into its own per-level
    /// state.
    ///
    /// Separate from `poll_interrupts` for three reasons. The 703's lines are
    /// momentary signals, not the level-held wires `IntStatus` models; a level
    /// whose signal arrives while it is disabled is dropped on the floor rather
    /// than remembered, so "still asserted?" is not a question the machine can
    /// answer. And this takes `&mut self` because polling genuinely mutates --
    /// the console device drains `ConsoleEndpoint::try_next_char` here.
    ///
    /// `elapsed_cycles` is how many clock cycles the machine ran since the last
    /// call, which is the only time base a device on this bus gets: nothing
    /// here reads a wall clock, so a device that takes time -- a teletype at
    /// ten characters a second -- counts the machine's cycles instead. How many
    /// cycles that rate is worth comes from `set_device_pacing_hz`.
    fn poll_interrupt_lines(&mut self, _elapsed_cycles: u32) -> u16 {
        0
    }

    /// The rate machine time is being paced at, in Hz -- the resolved
    /// `--throttle` rate. Devices count cycles, so this is what turns a period
    /// in seconds into a period in cycles: a device wanting ten of something a
    /// second waits `hz / 10` cycles.
    ///
    /// `--throttle` is a knob on the cpu and only the cpu. A device keeps the
    /// rate its real counterpart ran at -- ten characters a second, a clock's
    /// second a second -- however fast the cpu is being run, which is what this
    /// call is for; periods derived from the machine's own clock instead would
    /// scale with the throttle and drag a teletype down to minutes to the
    /// character. Unset -- `--no-throttle`, or no `--throttle` at all -- leaves
    /// each device on its machine's real clock rate, virtual time being the
    /// base when nothing is pacing it.
    ///
    /// A machine with no device timing to pace ignores this, as does a device
    /// running at host speed under `--fast-io`.
    fn set_device_pacing_hz(&mut self, _hz: u64) {}

    /// Change the disk in a removable drive: `image` goes in `drive`, or
    /// `None` empties it. Arrives over the run loop's control channel --
    /// from the window's drive doors or the debug port's `disk`/`eject`
    /// -- so it lands between instructions like everything else that
    /// reaches the bus from outside. The machine judges the image (its
    /// geometry is the machine's to know) and refuses one that isn't a
    /// disk for that drive with the reason, leaving the drive as it was.
    /// A machine with no removable drive refuses everything.
    fn change_disk(&mut self, _drive: usize, _image: Option<crate::console::DiskImage>) -> Result<(), String> {
        Err("this machine has no removable drive".into())
    }

    /// Write the disk in `drive` out to a new file at `path`: how a disk a
    /// snapshot put back in memory is kept. Never over an existing file.
    fn save_disk(&self, _drive: usize, _path: &std::path::Path) -> Result<(), String> {
        Err("this machine has no disk to save".into())
    }

    /// Thread a paper tape through one of the machine's readers, its
    /// frames one byte each as punched. From the debug port's `tape`, over
    /// the control channel like a disk. Which reader a number means is the
    /// machine's to say, and a machine with none refuses.
    fn load_tape(&mut self, _reader: usize, _frames: Vec<u8>) -> Result<(), String> {
        Err("this machine has no paper tape reader".into())
    }

    /// Tear off what the paper tape punch has punched and write it to a new
    /// file at `path`, never over an existing one. A tape that could not be
    /// written stays in the punch.
    fn save_tape(&mut self, _path: &std::path::Path) -> Result<(), String> {
        Err("this machine has no paper tape punch".into())
    }

    /// Switch on the punch in the console teletype, the operator's switch and
    /// not the program's: it punches what the teletype prints.
    fn tty_punch_on(&mut self) -> Result<(), String> {
        Err("this machine has no punch on its teletype".into())
    }

    /// Switch it off, its tape into a new file at `path`, never over an
    /// existing one. A tape that could not be written leaves the punch on.
    fn tty_punch_off(&mut self, _path: &std::path::Path) -> Result<(), String> {
        Err("this machine has no punch on its teletype".into())
    }

    /// Memory and every device, into a snapshot; see `crate::snapshot`.
    fn save_state(&self, _w: &mut crate::snapshot::Writer) -> Result<(), String> {
        Err("this machine cannot save its state".into())
    }

    /// Put in the drives the disks the last `load_state` read. A disk
    /// device holds them aside until the whole snapshot has been read, so
    /// a load refused anywhere, its last byte included, has changed no
    /// drive.
    fn commit_loaded_disks(&mut self) {}

    /// Back from a snapshot `save_state` wrote.
    fn load_state(&mut self, _r: &mut crate::snapshot::Reader) -> Result<(), String> {
        Err("this machine cannot load a state".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat 64K bus, enough to exercise the composed wide accessors.
    struct TestBus {
        mem: Vec<u8>,
    }

    impl TestBus {
        fn new() -> Self {
            TestBus { mem: vec![0; 0x10000] }
        }
    }

    impl Bus for TestBus {
        fn read8(&mut self, addr: u32) -> u8 {
            self.mem[(addr & 0xffff) as usize]
        }
        fn write8(&mut self, addr: u32, val: u8) {
            self.mem[(addr & 0xffff) as usize] = val;
        }
    }

    #[test]
    fn read16_composes_by_endian() {
        let mut bus = TestBus::new();
        bus.write8(0x100, 0xde);
        bus.write8(0x101, 0xad);
        assert_eq!(bus.read16(0x100, Endian::Big), 0xdead);
        assert_eq!(bus.read16(0x100, Endian::Little), 0xadde);
    }

    #[test]
    fn write16_splits_by_endian() {
        let mut bus = TestBus::new();
        bus.write16(0x200, 0xbeef, Endian::Big);
        assert_eq!((bus.read8(0x200), bus.read8(0x201)), (0xbe, 0xef));
        bus.write16(0x200, 0xbeef, Endian::Little);
        assert_eq!((bus.read8(0x200), bus.read8(0x201)), (0xef, 0xbe));
    }

    #[test]
    fn wide_accesses_round_trip() {
        let mut bus = TestBus::new();
        for e in [Endian::Big, Endian::Little] {
            bus.write16(0x300, 0x1234, e);
            assert_eq!(bus.read16(0x300, e), 0x1234);
            bus.write32(0x400, 0x89abcdef, e);
            assert_eq!(bus.read32(0x400, e), 0x89abcdef);
        }
    }

    #[test]
    fn wide_access_wraps_at_the_top_of_the_space() {
        // the composed accessors must wrap rather than panic
        let mut bus = TestBus::new();
        bus.write16(0xffff, 0x1234, Endian::Big);
        assert_eq!(bus.read8(0xffff), 0x12);
        assert_eq!(bus.read8(0x0000), 0x34);
    }
}
