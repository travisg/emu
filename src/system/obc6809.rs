// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The 6809 one-board computer (github.com/travisg/6809obc), rev 1.
//!
//! Read off the board's Eagle schematic (`eagle/6809.sch` there):
//!
//! - **The cpu** is a 68B09 with an 8 MHz oscillator on EXTAL, so its E
//!   clock, the one the cycle counts tick at, is 2 MHz.
//! - **RAM**, a 62256, at `0000-7fff`, selected by `!A15`.
//! - **I/O** at `8000-bfff`: a 74HC139 on A14/A15 selects the space and a
//!   74HC138 on A11-A13 cuts it into 2K selects. IOSEL0, `8000-87ff`, is
//!   the 16550, which sees A0-A2 alone and so repeats every eight bytes;
//!   IOSEL1-3 go nowhere and EXTIOSEL0-3 (`a000-bfff`) to the expansion
//!   header, which has nothing on it here. The bus floats there; it reads
//!   0.
//! - **The ROM**, a 28C256, at `c000-ffff`. Its A14 is the cpu's, high
//!   whenever it is selected, so the cpu sees the part's upper 16K, which
//!   is where the board's build puts the monitor. JP2 ties `!WE` to VCC or
//!   GND; this is the board with it at VCC, write-protected: a guest's
//!   write is dropped, and `-r` is an Intel HEX image (the board's
//!   `rom/rom.ihx`) whose records land in ROM or RAM.
//! - **The 16550** (`dev/uart16550.rs`) has a 1.8432 MHz crystal on XIN
//!   and `!BAUDOUT` on RCLK. Its INTR drives `!IRQ` through a PN2222.
//!   `!DSR` and `!DCD` are grounded, so both read asserted, and `!RI` is
//!   tied high, never ringing; `!CTS` comes from the far end through the
//!   MAX232, and a terminal asserts it. Its MR is tied low: nothing resets
//!   the chip after power-on, the RESET button included, so a reset finds
//!   it as the last program left it. The far end does not wait on RTS:
//!   the monitor never writes MCR, so a far end that did would never send.
//! - The NMI and HALT buttons, and `!FIRQ` on the header, are not modelled.

use crate::bus::{Bus, IntStatus, MemoryDevice};
use crate::console::ConsoleEndpoint;
use crate::dev::memory::Memory;
use crate::dev::uart16550::{Uart16550, MSR_CTS, MSR_DCD, MSR_DSR};
use crate::rom;
use std::io;
use std::path::Path;

pub const DEFAULT_ROM: &str = "roms/6809obc/rom.ihx";
/// The 68B09's E clock: the 8 MHz oscillator divided by four.
pub const CLOCK_HZ: u64 = 2_000_000;
/// The 16550's crystal.
pub const UART_XTAL_HZ: u64 = 1_843_200;

const RAM_SIZE: usize = 0x8000;
const ROM_BASE: u16 = 0xc000;
const ROM_SIZE: usize = 0x4000;

pub struct Obc6809 {
    ram: Memory,
    rom: Memory,
    uart: Uart16550,
}

impl Obc6809 {
    /// The board with `rom_path`'s Intel HEX loaded. There are no
    /// subsystems.
    pub fn new(rom_path: &Path, console: ConsoleEndpoint, sub: &str) -> io::Result<Self> {
        if !sub.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("unknown 6809obc subsystem '{sub}'")));
        }
        let text = std::fs::read_to_string(rom_path)?;
        Self::from_ihex(&text, console)
    }

    /// The board with an Intel HEX image loaded: each record into the ROM
    /// or the RAM it addresses, and an error for one aimed at the I/O
    /// space.
    pub fn from_ihex(text: &str, console: ConsoleEndpoint) -> io::Result<Self> {
        let mut records: Vec<(u32, Vec<u8>)> = Vec::new();
        rom::parse_ihex(text, |addr, bytes| records.push((addr, bytes.to_vec())))?;
        let mut board = Self::blank(console);
        for (addr, bytes) in records {
            board.load(addr, &bytes)?;
        }
        Ok(board)
    }

    fn blank(console: ConsoleEndpoint) -> Self {
        Obc6809 {
            ram: Memory::new(RAM_SIZE),
            rom: Memory::new(ROM_SIZE),
            uart: Uart16550::new(console, UART_XTAL_HZ, CLOCK_HZ).with_modem_inputs(MSR_CTS | MSR_DSR | MSR_DCD),
        }
    }

    /// Put `bytes` at `addr`, the way a programmer puts them in the parts.
    fn load(&mut self, addr: u32, bytes: &[u8]) -> io::Result<()> {
        for (i, b) in bytes.iter().enumerate() {
            match addr as usize + i {
                a @ 0..RAM_SIZE => self.ram.write_byte(a as u32, *b),
                a @ 0xc000..=0xffff => self.rom.load_at(a - ROM_BASE as usize, &[*b]),
                a => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("hex record at {a:#06x}: no memory there"),
                    ))
                }
            }
        }
        Ok(())
    }

    /// `--fast-io`: the 16550's characters take no time.
    pub fn set_fast_io(&mut self) {
        self.uart.set_fast_io();
    }
}

impl Bus for Obc6809 {
    fn read8(&mut self, addr: u32) -> u8 {
        match (addr & 0xffff) as u16 {
            a @ 0x0000..=0x7fff => self.ram.read_byte(a as u32),
            a @ 0x8000..=0x87ff => self.uart.read_byte(a as u32),
            0x8800..=0xbfff => 0,
            a => self.rom.read_byte((a - ROM_BASE) as u32),
        }
    }

    /// A write to the ROM is dropped: JP2 holds `!WE` high.
    fn write8(&mut self, addr: u32, val: u8) {
        match (addr & 0xffff) as u16 {
            a @ 0x0000..=0x7fff => self.ram.write_byte(a as u32, val),
            a @ 0x8000..=0x87ff => self.uart.write_byte(a as u32, val),
            _ => {}
        }
    }

    /// A poke the machine would drop is refused; one to the 16550 is a
    /// write to its register.
    fn poke8(&mut self, addr: u32, val: u8) -> Result<(), String> {
        match (addr & 0xffff) as u16 {
            a @ 0x8800..=0xbfff => Err(format!("no memory at {a:#06x}")),
            a @ 0xc000..=0xffff => Err(format!("rom at {a:#06x}")),
            _ => {
                self.write8(addr, val);
                Ok(())
            }
        }
    }

    fn peek8(&self, addr: u32) -> Option<u8> {
        match (addr & 0xffff) as u16 {
            a @ 0x0000..=0x7fff => Some(self.ram.peek(a as u32)),
            a @ 0xc000..=0xffff => Some(self.rom.peek((a - ROM_BASE) as u32)),
            _ => None,
        }
    }

    /// The 16550's INTR is `!IRQ`, through the PN2222.
    fn poll_interrupts(&mut self, elapsed_cycles: u32) -> IntStatus {
        self.uart.tick(elapsed_cycles);
        IntStatus { irq: self.uart.intr(), ..IntStatus::NONE }
    }

    fn set_device_pacing_hz(&mut self, hz: u64) {
        self.uart.set_pacing_hz(hz);
    }

    fn save_state(&self, w: &mut crate::snapshot::Writer) -> Result<(), String> {
        use crate::snapshot::Snapshot;
        let Obc6809 { ram, rom, uart } = self;
        w.section(b"RAM ", |w| ram.save(w));
        w.section(b"ROM ", |w| rom.save(w));
        w.section(b"UART", |w| uart.save(w));
        Ok(())
    }

    fn load_state(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        use crate::snapshot::Snapshot;
        r.section(b"RAM ", |r| self.ram.load(r))?;
        r.section(b"ROM ", |r| self.rom.load(r))?;
        r.section(b"UART", |r| self.uart.load(r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::m6809::Cpu6809;
    use crate::cpu::Cpu;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Out(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Out {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Out {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    /// The board's monitor as its `rom/build` makes it, at 6809obc
    /// f93167d: set up the 16550, print a welcome and echo lines at a `> `
    /// prompt, all polled.
    const MONITOR: &str = "\
:20C0000010CE80008D1E8EC0628D4C8EC07C8D478D3A810D27048D2920F68D25860A8D21B4
:04C0200020E920FEF5
:1DC0620077656C636F6D6520746F2074686520636F6D70757465720D0A003E20006D
:20C024008680B780038601B780008600B780018603B780038600B78002B7800139F68005D2
:1EC04400C42027F9B7800039F68005C40127F9B6800039A680810027048DE220F6390B
:10FFF000C022C022C022C022C022C022C022C00013
:00000001FF
";

    fn board(text: &str) -> (Obc6809, Out, mpsc::Sender<u8>) {
        let (tx, rx) = mpsc::channel();
        let out = Out::default();
        let b = Obc6809::from_ihex(text, ConsoleEndpoint::new(rx, Box::new(out.clone()))).unwrap();
        (b, out, tx)
    }

    /// Step until `done` says so, failing after `limit` instructions.
    fn run_until(cpu: &mut Cpu6809, bus: &mut Obc6809, limit: u32, mut done: impl FnMut(&Cpu6809, &Obc6809) -> bool) {
        for _ in 0..limit {
            if done(cpu, bus) {
                return;
            }
            cpu.step(bus);
        }
        panic!("not done after {limit} instructions, pc {:#06x}", cpu.pc());
    }

    /// The monitor, at the board's own clock and the 16550's baud rate:
    /// its welcome and prompt, then a typed line echoed and a new prompt.
    #[test]
    fn the_monitor_greets_and_echoes_a_line() {
        let (mut bus, out, keys) = board(MONITOR);
        let mut cpu = Cpu6809::new();
        cpu.reset(&mut bus);
        let banner = "welcome to the computer\r\n> ";
        run_until(&mut cpu, &mut bus, 100_000, |_, _| out.text() == banner);
        for c in b"hi\r" {
            keys.send(*c).unwrap();
        }
        let after = format!("{banner}hi\r\n> ");
        run_until(&mut cpu, &mut bus, 100_000, |_, _| out.text() == after);
    }

    /// A program that programs the 16550 for a receive interrupt, clears I
    /// and waits in a branch to itself; its handler reads the character,
    /// echoes it and counts it at 0x0010.
    fn irq_program(ier: u8) -> String {
        #[rustfmt::skip]
        let code: Vec<u8> = vec![
            0x10, 0xce, 0x80, 0x00, // c000 lds #$8000
            0x86, 0x80,             // c004 lda #$80
            0xb7, 0x80, 0x03,       // c006 sta $8003     LCR: DLAB
            0x86, 0x01,             // c009 lda #1
            0xb7, 0x80, 0x00,       // c00b sta $8000     DLL
            0x4f,                   // c00e clra
            0xb7, 0x80, 0x01,       // c00f sta $8001     DLM
            0x86, 0x03,             // c012 lda #3
            0xb7, 0x80, 0x03,       // c014 sta $8003     LCR: 8N1
            0x86, ier,              // c017 lda #ier
            0xb7, 0x80, 0x01,       // c019 sta $8001     IER
            0x1c, 0xef,             // c01c andcc #$ef
            0x20, 0xfe,             // c01e bra *
            0xb6, 0x80, 0x00,       // c020 lda $8000     the handler: RBR
            0xb7, 0x80, 0x00,       // c023 sta $8000     THR
            0x7c, 0x00, 0x10,       // c026 inc $0010
            0x3b,                   // c029 rti
        ];
        let record = |addr: u16, bytes: &[u8]| {
            let mut rec = vec![bytes.len() as u8, (addr >> 8) as u8, addr as u8, 0];
            rec.extend_from_slice(bytes);
            let sum = rec.iter().fold(0u8, |s, b| s.wrapping_add(*b));
            rec.push(sum.wrapping_neg());
            format!(":{}\n", rec.iter().map(|b| format!("{b:02X}")).collect::<String>())
        };
        record(0xc000, &code) + &record(0xfff8, &[0xc0, 0x20, 0, 0, 0, 0, 0xc0, 0x00]) + ":00000001FF\n"
    }

    /// Each character typed raises INTR, which is `!IRQ`: the handler is
    /// entered from the waiting branch with the whole state stacked and I
    /// clear in the stacked CC, reading the character drops the line, and
    /// the RTI goes back to the branch.
    #[test]
    fn a_received_character_interrupts_through_irq() {
        let (mut bus, out, keys) = board(&irq_program(0x01));
        let mut cpu = Cpu6809::new();
        cpu.reset(&mut bus);
        run_until(&mut cpu, &mut bus, 1000, |c, _| c.pc() == 0xc01e);
        for (n, c) in b"ab".iter().enumerate() {
            keys.send(*c).unwrap();
            run_until(&mut cpu, &mut bus, 10_000, |c, _| c.pc() == 0xc020);
            // E F H I N Z V C, A, B, DP, X, Y, U, PC: twelve bytes under $8000
            let stacked_cc = bus.peek8(0x7ff4).unwrap();
            assert_eq!(stacked_cc & 0x90, 0x80, "E set, I clear");
            assert_eq!((bus.peek8(0x7ffe).unwrap(), bus.peek8(0x7fff).unwrap()), (0xc0, 0x1e));
            run_until(&mut cpu, &mut bus, 100, |c, _| c.pc() == 0xc01e);
            assert!(!bus.uart.intr());
            assert_eq!(bus.peek8(0x0010), Some(n as u8 + 1));
        }
        run_until(&mut cpu, &mut bus, 10_000, |_, _| out.text() == "ab");
    }

    /// The control: with the receive interrupt off, the character waits in
    /// RBR and the handler is never entered.
    #[test]
    fn no_receive_interrupt_no_irq() {
        let (mut bus, _, keys) = board(&irq_program(0x00));
        let mut cpu = Cpu6809::new();
        cpu.reset(&mut bus);
        keys.send(b'a').unwrap();
        for _ in 0..10_000 {
            cpu.step(&mut bus);
            assert_ne!(cpu.pc(), 0xc020);
        }
    }

    /// The ROM takes no writes, the debugger's included; the I/O space
    /// beyond the 16550 has nothing in it; the 16550 is not peeked.
    #[test]
    fn the_rom_takes_no_writes_and_the_holes_are_empty() {
        let (mut bus, _, _) = board(MONITOR);
        bus.write8(0xc000, 0x12);
        assert_eq!(bus.read8(0xc000), 0x10);
        assert!(bus.poke8(0xc000, 0x12).unwrap_err().contains("rom at 0xc000"));
        assert!(bus.poke8(0x9000, 0x12).unwrap_err().contains("no memory at 0x9000"));
        assert_eq!(bus.peek8(0x8005), None);
        bus.poke8(0x8007, 0x5a).unwrap();
        assert_eq!(bus.read8(0x87ff), 0x5a, "the 16550 repeats through its select");
        bus.poke8(0x1234, 0x55).unwrap();
        assert_eq!(bus.peek8(0x1234), Some(0x55));
    }

    /// A record aimed at the I/O space is an error, not a write to a
    /// register.
    #[test]
    fn a_hex_record_in_the_io_space_is_refused() {
        let (_tx, rx) = mpsc::channel();
        let err = Obc6809::from_ihex(":01800000007F\n", ConsoleEndpoint::new(rx, Box::new(Vec::new()))).err().unwrap();
        assert!(err.to_string().contains("0x8000"), "{err}");
    }
}
