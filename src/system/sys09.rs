// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! System09 (Motorola 6809): Grant Searle's Simple 6809, which the default
//! rom, his build of Microsoft Extended BASIC, is for -- 32K of RAM, the
//! MC6850 at `0xa000` and 16K of rom at `0xc000`, loaded from Intel HEX.
//!
//! Port of `system/system09.cpp`. The 6809 one-board computer the C++ ran
//! as this machine's `obc` layout is `obc6809.rs`.

use crate::bus::{Bus, IntStatus, MemoryDevice};
use crate::console::ConsoleEndpoint;
use crate::dev::mc6850::Mc6850;
use crate::dev::memory::Memory;
use crate::rom;
use std::io;
use std::path::Path;

pub const DEFAULT_ROM: &str = "roms/6809/BASIC.HEX";

pub struct System09 {
    ram: Memory,
    rom: Memory,
    uart: Mc6850,
}

impl System09 {
    pub fn new(rom_path: &Path, console: ConsoleEndpoint, subsystem: &str) -> io::Result<Self> {
        match subsystem {
            "" => {}
            "obc" => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the 6809 one-board computer is a system of its own: -s 6809obc",
                ))
            }
            other => {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("unknown 6809 subsystem '{other}'")))
            }
        }

        let mut sys = System09 {
            ram: Memory::new(32 * 1024),
            rom: Memory::new(16 * 1024),
            uart: Mc6850::new(console),
        };

        // The hex records are written through the address decode, exactly as
        // the C++ callback does -- so a record aimed at ram lands in ram.
        let mut writes: Vec<(u32, Vec<u8>)> = Vec::new();
        rom::load_ihex(rom_path, |addr, bytes| writes.push((addr, bytes.to_vec())))?;
        for (addr, bytes) in writes {
            for (i, b) in bytes.iter().enumerate() {
                sys.write8(addr.wrapping_add(i as u32), *b);
            }
        }

        Ok(sys)
    }

    /// The address decode, shared by reads and writes.
    fn device_at(&mut self, addr: u16) -> Option<(&mut dyn MemoryDevice, u32)> {
        match addr {
            0x0000..=0x7fff => Some((&mut self.ram, addr as u32)),
            0xa000..=0xa7ff => {
                Some((&mut self.uart, (addr - 0xa000) as u32))
            }
            0xc000..=0xffff => Some((&mut self.rom, (addr - 0xc000) as u32)),
            _ => None,
        }
    }
}

impl Bus for System09 {
    fn read8(&mut self, addr: u32) -> u8 {
        match self.device_at((addr & 0xffff) as u16) {
            Some((dev, a)) => dev.read_byte(a),
            None => 0,
        }
    }

    fn write8(&mut self, addr: u32, val: u8) {
        if let Some((dev, a)) = self.device_at((addr & 0xffff) as u16) {
            dev.write_byte(a, val);
        }
    }

    /// A poke where nothing is decoded is refused, rather than dropped as
    /// the guest's write is.
    fn poke8(&mut self, addr: u32, val: u8) -> Result<(), String> {
        let a = (addr & 0xffff) as u16;
        match self.device_at(a) {
            Some((dev, at)) => {
                dev.write_byte(at, val);
                Ok(())
            }
            None => Err(format!("no memory at {a:#06x}")),
        }
    }

    /// The ACIA takes its next character here, and its IRQ goes nowhere:
    /// Grant Searle's board leaves the pin off the CPU (MAME's `gs6809`
    /// driver routes it to the serial port's RTS instead), and the BASIC
    /// never unmasks IRQ to find out, though it does enable the receive
    /// interrupt.
    fn poll_interrupts(&mut self, _elapsed_cycles: u32) -> IntStatus {
        self.uart.poll();
        IntStatus::NONE
    }

    /// The banks only: the ACIA's data register gives up its byte when read.
    fn save_state(&self, w: &mut crate::snapshot::Writer) -> Result<(), String> {
        use crate::snapshot::Snapshot;
        let System09 { ram, rom, uart } = self;
        w.section(b"RAM ", |w| ram.save(w));
        w.section(b"ROM ", |w| rom.save(w));
        w.section(b"ACIA", |w| uart.save(w));
        Ok(())
    }

    fn load_state(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        use crate::snapshot::Snapshot;
        r.section(b"RAM ", |r| self.ram.load(r))?;
        r.section(b"ROM ", |r| self.rom.load(r))?;
        r.section(b"ACIA", |r| self.uart.load(r))
    }

    fn peek8(&self, addr: u32) -> Option<u8> {
        match (addr & 0xffff) as u16 {
            addr @ 0x0000..=0x7fff => Some(self.ram.peek(addr as u32)),
            addr @ 0xc000..=0xffff => Some(self.rom.peek((addr - 0xc000) as u32)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A debugger write into the hole between the ram and the ACIA says
    /// so; one to the ram or to the ACIA goes through.
    #[test]
    fn a_poke_where_nothing_is_decoded_is_refused() {
        let path = std::env::temp_dir().join(format!("emu-sys09-{}.hex", std::process::id()));
        std::fs::write(&path, ":00000001FF\n").unwrap();
        let (_tx, rx) = std::sync::mpsc::channel();
        let sys = System09::new(&path, ConsoleEndpoint::new(rx, Box::new(Vec::new())), "");
        std::fs::remove_file(&path).ok();
        let mut sys = sys.unwrap();
        assert!(sys.poke8(0x9000, 0x55).unwrap_err().contains("no memory at 0x9000"));
        sys.poke8(0x1234, 0x55).unwrap();
        assert_eq!(sys.read8(0x1234), 0x55);
        sys.poke8(0xa000, 0x03).unwrap();
    }
}
