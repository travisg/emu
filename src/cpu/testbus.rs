// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! A minimal bus for the CPU core unit tests.
//!
//! Flat 64K of RAM plus an IO space, so a test can hand-assemble a handful of
//! bytes, run them through a core and assert on the result. The machines in
//! `system` are the real buses; this exists so a core can be exercised without
//! one, and so `cargo test` covers all three ported cores on a bare checkout,
//! with no rom images and nothing outside the repo.

use super::{Cpu, StepResult};
use crate::bus::Bus;

pub(crate) struct TestBus {
    pub mem: Vec<u8>,
    /// Z80 port space, decoded on the low byte as the machines decode it.
    pub ports: [u8; 256],
    /// Every `io_read8` and `io_write8` in order, with the full address, so
    /// a test can assert on port traffic.
    pub io_reads: Vec<u16>,
    pub io_writes: Vec<(u16, u8)>,
    /// 703 DIO space: 16 devices x 16 functions, addressed by the instruction's
    /// low byte.
    pub ports16: [u16; 256],
    /// Every `io_write16` in order, the wide equivalent of `io_writes`.
    pub io16_writes: Vec<(u8, u16)>,
    /// Pending interrupt-level pulses, consumed by the next
    /// `poll_interrupt_lines`. A test sets this to inject a signal.
    pub int_lines: u16,
    /// Level-triggered IRQ line for `poll_interrupts`, the ported cores'
    /// interrupt poll. A test sets it and clears it.
    pub irq: bool,
    /// The NMI line, likewise; the z80 core makes the edge of it.
    pub nmi: bool,
    /// The 6809's FIRQ line, likewise.
    pub firq: bool,
    /// What `interrupt_acknowledge` answers with: the pulled-up bus unless a
    /// test says otherwise.
    pub vector: u8,
    /// How many acknowledge cycles and `RETI`s the core has reported.
    pub acks: u32,
    pub retis: u32,
    /// Running total of the cycle counts handed to `poll_interrupt_lines`, so
    /// a test can check that a core reports the machine time its devices are
    /// paced by.
    pub polled_cycles: u64,
    /// Address to count reads of. Some operations read their operand more than
    /// once, which is invisible in the result but observable on a device
    /// register -- see the 6800 `asr` fallthrough.
    pub watch: Option<u16>,
    pub watch_reads: u32,
}

impl TestBus {
    pub fn new() -> Self {
        TestBus {
            mem: vec![0; 0x10000],
            ports: [0; 256],
            io_reads: Vec::new(),
            io_writes: Vec::new(),
            ports16: [0; 256],
            io16_writes: Vec::new(),
            int_lines: 0,
            irq: false,
            nmi: false,
            firq: false,
            vector: 0xff,
            acks: 0,
            retis: 0,
            polled_cycles: 0,
            watch: None,
            watch_reads: 0,
        }
    }

    pub fn load(&mut self, addr: u16, bytes: &[u8]) {
        let start = addr as usize;
        self.mem[start..start + bytes.len()].copy_from_slice(bytes);
    }

    /// The 6800/6809 reset vector: big-endian at 0xfffe.
    pub fn set_reset_vector(&mut self, addr: u16) {
        self.load(0xfffe, &addr.to_be_bytes());
    }
}

impl Bus for TestBus {
    /// All of it is memory, and a peek is no read: it leaves `watch` alone.
    fn peek8(&self, addr: u32) -> Option<u8> {
        Some(self.mem[(addr & 0xffff) as usize])
    }

    fn read8(&mut self, addr: u32) -> u8 {
        let addr = (addr & 0xffff) as u16;
        if self.watch == Some(addr) {
            self.watch_reads += 1;
        }
        self.mem[addr as usize]
    }

    fn write8(&mut self, addr: u32, val: u8) {
        self.mem[(addr & 0xffff) as usize] = val;
    }

    fn io_read8(&mut self, port: u16) -> u8 {
        self.io_reads.push(port);
        self.ports[(port & 0xff) as usize]
    }

    fn io_write8(&mut self, port: u16, val: u8) {
        self.io_writes.push((port, val));
        self.ports[(port & 0xff) as usize] = val;
    }

    fn io_read16(&mut self, port: u8) -> u16 {
        self.ports16[port as usize]
    }

    fn io_write16(&mut self, port: u8, val: u16) {
        self.io16_writes.push((port, val));
        self.ports16[port as usize] = val;
    }

    fn poll_interrupt_lines(&mut self, elapsed_cycles: u32) -> u16 {
        self.polled_cycles += elapsed_cycles as u64;
        std::mem::take(&mut self.int_lines)
    }

    fn poll_interrupts(&mut self, _elapsed_cycles: u32) -> crate::bus::IntStatus {
        crate::bus::IntStatus { irq: self.irq, nmi: self.nmi, firq: self.firq }
    }

    fn interrupt_acknowledge(&mut self) -> u8 {
        self.acks += 1;
        self.vector
    }

    fn interrupt_return(&mut self) {
        self.retis += 1;
    }
}

/// Step `n` instructions, requiring every one of them to complete. A core that
/// stops early (bad opcode, halt) fails here rather than silently leaving the
/// registers short of what the test expects.
pub(crate) fn run_steps(cpu: &mut dyn Cpu, bus: &mut TestBus, n: usize) {
    for i in 0..n {
        assert_eq!(cpu.step(bus), StepResult::Ok, "step {i} did not complete");
    }
}

/// One trace line, without its newline.
pub(crate) fn trace_of(cpu: &dyn Cpu) -> String {
    let mut line = Vec::new();
    cpu.trace_line(&mut line).unwrap();
    String::from_utf8(line).unwrap().trim_end().to_string()
}

/// The first `n` of `registers()` in the trace line's `NAME=hex` shape, so a
/// test can hold the two to each other: the debugger's view of a core and
/// its trace must not drift apart in name, order or width.
pub(crate) fn registers_as_trace(cpu: &dyn Cpu, n: usize) -> String {
    cpu.registers()
        .iter()
        .take(n)
        .map(|r| format!("{}={}", r.name, r.hex()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Set each `(name, value)` and read it straight back, expecting `want`.
pub(crate) fn check_set_register(cpu: &mut dyn Cpu, cases: &[(&str, u32, u32)]) {
    for &(name, value, want) in cases {
        assert!(cpu.set_register(name, value), "{name} is not settable");
        let got = cpu.registers().into_iter().find(|r| r.name == name);
        assert_eq!(got.map(|r| r.value), Some(want), "{name} <- {value:x}");
    }
    assert!(!cpu.set_register("NOPE", 0), "an unknown register must be refused");
}

/// Save each of `states`, load it into a core from `fresh`, and expect the
/// same registers and, saved again, the same bytes -- which is what shows a
/// field loaded into another's place. Every state has to save differently,
/// so one that differs from another in a single field shows that the field
/// is saved at all. A state cut short anywhere has to be refused.
pub(crate) fn check_state_round_trips<C: Cpu>(fresh: fn() -> C, states: &[C]) {
    use crate::snapshot::{Reader, Writer};
    let save = |cpu: &C| {
        let mut w = Writer::new();
        cpu.save_state(&mut w).unwrap();
        w.into_bytes()
    };
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for (i, cpu) in states.iter().enumerate() {
        let bytes = save(cpu);
        let mut back = fresh();
        let mut r = Reader::new(&bytes);
        back.load_state(&mut r).unwrap();
        r.finish().unwrap();
        assert_eq!(back.registers(), cpu.registers(), "state {i}");
        assert_eq!(save(&back), bytes, "state {i} saved again");
        assert!(!seen.contains(&bytes), "state {i} saves as an earlier one does");
        seen.push(bytes);
    }
    for n in 0..seen[0].len() {
        assert!(fresh().load_state(&mut Reader::new(&seen[0][..n])).is_err(), "cut to {n} bytes");
    }
}
