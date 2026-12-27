// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The 6120 against a program written for the real chip: BTS6120, the rom
//! monitor of Spare Time Gizmos' SBC6120.
//!
//! The monitor is a control panel program, all of it in panel memory. At
//! power-on it checks that it is on a 6120, copies itself from rom to ram a
//! word at a time while running from what it has copied, checksums the copy,
//! and tests that main and panel memory are not one memory and then every
//! field of both. Its subroutine stack is the chip's, its breakpoints are
//! `HLT`s it plants in main memory, and it steps a program by leaving panel
//! mode with the halt flag set. So a session at its prompt goes through
//! panel mode as its own author, with the chip in front of him, had it
//! work.
//!
//! The board here is what the monitor needs of it and no more: main and
//! panel ram, the rom, the register that says which of them panel mode's
//! direct and indirect references reach, and the console, which programs as
//! the KL8-E. There is no disk of either kind, which the monitor finds out.
//!
//! The rom is fetched, not kept here (`tools/fetch-pdp8-maindec.py`), so the
//! test is `#[ignore]`d and run on purpose, in release:
//!
//! ```text
//! cargo test --release -- --ignored pdp8_sbc6120
//! ```

use super::pdp8::{Cpu8, Model};
use super::{Cpu, StepResult};
use crate::bus::{Bus, Endian, IntStatus};
use crate::console::ConsoleEndpoint;
use crate::dev::pdp8::{punch_bin, Kl8e};
use crate::system::pdp8::Pdp8;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Panel memory's first word on the bus.
const PANEL: u32 = 0o100000;

/// How far into a step the processor is, which says whether a reference is
/// one the board would see DATAF with.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Fetch,
    /// The pointer is next.
    Pointer,
    /// An autoindex register is to be written back, and then the operand.
    Autoindex,
    /// An indirect operand.
    Data,
    /// Nothing else in the step is.
    Direct,
}

struct Board {
    /// The memories and the console.
    inner: Pdp8,
    rom: Vec<u16>,
    /// The memory map register, loaded by 6400 to 6403.
    map: u16,
    at: At,
}

impl Board {
    fn data(&self) -> bool {
        self.at == At::Data
    }
}

impl Bus for Board {
    // the processor asks for words; nothing here looks at bytes
    fn read8(&mut self, _addr: u32) -> u8 {
        unreachable!()
    }
    fn write8(&mut self, _addr: u32, _val: u8) {
        unreachable!()
    }

    fn read16(&mut self, addr: u32, _e: Endian) -> u16 {
        let addr = addr >> 1;
        let word = match (self.map, self.data()) {
            _ if addr < PANEL => self.inner.word(addr),
            (0, false) | (1, true) => self.rom.get((addr - PANEL) as usize).copied().unwrap_or(0),
            // the ram disk, which is not there
            (3, true) => 0,
            _ => self.inner.word(addr),
        };
        self.at = match self.at {
            At::Fetch if word < 0o4000 && word & 0o400 != 0 => At::Pointer,
            At::Fetch => At::Direct,
            At::Pointer if addr & 0o7770 == 0o0010 => At::Autoindex,
            At::Pointer => At::Data,
            at => at,
        };
        word
    }

    fn write16(&mut self, addr: u32, val: u16, _e: Endian) {
        let addr = addr >> 1;
        if !(self.map == 3 && self.data() && addr >= PANEL) {
            self.inner.set_word(addr, val);
        }
        if self.at == At::Autoindex {
            self.at = At::Data;
        }
    }

    /// Asked once a step, before anything else.
    fn poll_interrupts(&mut self, elapsed: u32) -> IntStatus {
        self.at = At::Fetch;
        self.inner.poll_interrupts(elapsed)
    }

    fn pdp8_iot(&mut self, ir: u16, ac: u16, field: u8) -> (u16, bool) {
        match ir {
            0o6400..=0o6403 => {
                self.map = ir & 3;
                (ac, false)
            }
            // the ram disk's address, and the disk interface's registers
            // with no disk on them, all of which clear the accumulator
            0o6410 | 0o6412 | 0o6470..=0o6477 => (0, false),
            _ => self.inner.pdp8_iot(ir, ac, field),
        }
    }
}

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

/// The rom, whose two chips have six bits of each word apiece.
fn rom() -> Vec<u16> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/pdp8-maindec");
    let mut words = vec![0u16; 3 * 0o10000];
    for (name, shift) in [("320h.hex", 6), ("320l.hex", 0)] {
        let path = dir.join(name);
        crate::rom::load_ihex(&path, |at, bytes| {
            for (i, byte) in bytes.iter().enumerate() {
                words[at as usize + i] |= (*byte as u16 & 0o77) << shift;
            }
        })
        .unwrap_or_else(|e| panic!("{}: {e}; run tools/fetch-pdp8-maindec.py", path.display()));
    }
    words
}

struct Session {
    cpu: Cpu8,
    board: Board,
    keys: std::sync::mpsc::Sender<u8>,
    out: Arc<Mutex<Vec<u8>>>,
}

impl Session {
    fn power_on() -> Self {
        let (keys, rx) = std::sync::mpsc::channel();
        let out = Arc::new(Mutex::new(Vec::new()));
        let mut inner = Pdp8::new(8);
        inner.attach(Box::new(Kl8e::new(ConsoleEndpoint::new(rx, Box::new(Shared(out.clone())))))).unwrap();
        inner.fit_panel_memory(&punch_bin(0, &[0])).unwrap();
        inner.set_fast_io();
        let mut board = Board { inner, rom: rom(), map: 0, at: At::Fetch };
        let mut cpu = Cpu8::with_model(Model::Hd6120).with_panel_memory();
        cpu.reset(&mut board);
        Session { cpu, board, keys, out }
    }

    /// Run to the prompt, and what was printed on the way to it.
    fn until_prompt(&mut self) -> String {
        self.out.lock().unwrap().clear();
        for step in 0..100_000_000u64 {
            let result = self.cpu.step(&mut self.board);
            let said = || String::from_utf8_lossy(&self.out.lock().unwrap()).replace('\r', "");
            assert_eq!(result, StepResult::Ok, "at {:06o}, having printed {:?}", self.cpu.pc(), said());
            if step & 0xfff == 0 && said().ends_with("\n>") {
                return said();
            }
        }
        panic!("no prompt; at {:06o}: {:?}", self.cpu.pc(), String::from_utf8_lossy(&self.out.lock().unwrap()));
    }

    /// Give the monitor a command, and what it answers.
    fn command(&mut self, line: &str) -> String {
        line.bytes().chain(*b"\r").for_each(|b| self.keys.send(b).unwrap());
        let said = self.until_prompt();
        println!("{said}");
        said
    }
}

/// The registers as the monitor prints them.
fn registers(pc: u16, ps: u16, ac: u16, mq: u16, sp1: u16, sp2: u16) -> String {
    format!("PC>{pc:04o} PS>{ps:04o} AC>{ac:04o} MQ>{mq:04o} SP1>{sp1:04o} SP2>{sp2:04o}")
}

#[test]
#[ignore = "needs tests/data/pdp8-maindec; see tools/fetch-pdp8-maindec.py"]
fn pdp8_sbc6120() {
    let mut s = Session::power_on();
    let mut check = |line: &str, answers: &[&str]| {
        let said = if line.is_empty() { s.until_prompt() } else { s.command(line) };
        // the request line is the printer's, up or not as its last character
        // has gone out
        let said = said.replace("PS>1", "PS>0");
        for want in answers {
            assert!(said.contains(want), "{line:?}: no {want:?} in {said:?}");
        }
    };
    // the self test hangs or halts on a failure, and says nothing
    check("", &["SBC6120 ROM Monitor V320 Checksum 3752 6072 3515", "IDE: Not detected"]);

    // the two memories: the memory test left each word of main field 1 its
    // address, and panel location 0 has the program counter power-on saved
    check("D 0 1234", &[]);
    check("E 0-7,10200-10207", &["00000/ 1234 0001 0002", "10200/ 0200 0201 0202"]);
    check("EP 0", &["00000/ 7777"]);
    check("BM 10200-10300 70200", &[]);
    // each word added to the sum turned a bit to the left
    let sum = (0o200..=0o300).fold(0u16, |sum, word| ((sum << 1 | sum >> 11) + word) & 0o7777);
    check("CK 70200-70300", &[&format!("Checksum = {sum:04o}")]);

    // a subroutine called through one stack with the accumulator on the
    // other, a request, and a HLT that has to wait for the jump its CIF is
    // waiting for
    //   0200  TAD 220; LSP1; TAD 221; LSP2; TAD 222; PAC2; PPC1; JMP 300
    //   0210  PR1; CIF 40; HLT; IAC; JMP 300
    check("D 200 1220,6217,1221,6237,1222,6255,6205,5300,6216,6242,7402,7001,5300", &[]);
    check("D 220 500,600,4567", &[]);
    //   0300  CLA MQL; POP2; RTN1
    check("D 300 7621,6275,6225", &[]);
    check("D 40300 7001,7001,7402", &[]);
    check("BP 300", &[]);
    check("ST 200", &["%Breakpoint at 00300", &registers(0o300, 0, 0o4567, 0, 0o477, 0o577)]);
    check("E 500,600", &["00500/ 0210", "00600/ 4567"]);
    // stepping goes by HLTFLG, over the breakpoint and on
    check("TR", &["00300/ 7621", &registers(0o301, 0, 0, 0, 0o477, 0o577)]);
    check("TR", &["00301/ 6275", &registers(0o302, 0, 0o4567, 0, 0o477, 0o600)]);
    check("TR", &["00302/ 6225", &registers(0o210, 0, 0o4567, 0, 0o500, 0o600)]);
    check("C", &["?Panel trap at 00210"]);
    check("DR PC 211", &[]);
    check("C", &["?Halted at 40300", &registers(0o300, 0o40, 0o4570, 0, 0o500, 0o600)]);
    check("BR", &[]);
    check("C", &["?Halted at 40303", &registers(0o303, 0o40, 0o4572, 0, 0o500, 0o600)]);

    // interrupts are on when the panel is entered and not taken in it, and
    // the printer's is once the program goes on
    //   0400  TCF; TLS; ION; IAC; JMP 403
    check("D 00001 7402", &[]);
    check("D 00400 6042,6046,6001,7001,5203", &[]);
    check("BP 00404", &[]);
    check("ST 00400", &["%Breakpoint at 00404", "PS>0200 AC>0001"]);
    check("P", &["%Breakpoint at 00404", "PS>0200 AC>0002"]);
    check("BR", &[]);
    check("C", &["?Halted at 00002", "PS>0000"]);
    check("E 00000", &["00000/ 040"]);

    // the switch register is written and read
    check("DR SR 3345", &[]);
    check("ER SR", &["SR>3345"]);
}
