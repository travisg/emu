// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! CPU cores.

use crate::bus::{Bus, Endian};
use std::io::Write;

pub mod i8080;
mod i8080_dis;
pub mod m6800;
mod m6800_dis;
pub mod m6809;
mod m6809_dis;
pub mod pdp8;
mod pdp8_dis;
#[cfg(test)]
mod pdp8_maindec;
#[cfg(test)]
mod pdp8_sbc6120;
pub mod ray703;
mod ray703_dis;
pub mod z80;
mod z80_dis;

#[cfg(test)]
mod asxxxx_check;
#[cfg(test)]
mod m6809_cputest;
#[cfg(test)]
mod m68xx_ops;
#[cfg(test)]
mod testbus;
#[cfg(test)]
mod sst;
#[cfg(test)]
mod i8080_exer;

/// Why a `step()` stopped, mapping onto the C++ cores' `Run()` return codes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StepResult {
    /// instruction executed, keep going
    Ok,
    /// executed a halt/wait instruction
    Halted,
    /// hit an opcode the core doesn't implement
    BadOpcode,
    /// branch-to-self with interrupts off: nothing can ever change
    InfiniteLoop,
}

/// One register as the debugger sees it: its name, its value, and how wide
/// it is -- a flag is one bit, the 703's EXR five, a Z80 pair sixteen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Register {
    pub name: &'static str,
    pub value: u32,
    pub bits: u8,
}

impl Register {
    pub fn new(name: &'static str, value: impl Into<u32>, bits: u8) -> Self {
        Register { name, value: value.into(), bits }
    }

    /// The value in the width the trace uses: hex digits to cover `bits`,
    /// a bare `0`/`1` for a flag.
    pub fn hex(&self) -> String {
        self.text(Radix::Hex)
    }

    /// The value as a core of this radix writes it, in the digits that
    /// cover `bits`.
    pub fn text(&self, radix: Radix) -> String {
        radix.format(self.value, radix.digits(self.bits))
    }
}

/// How a machine's numbers are written: the base its addresses and values
/// are read and shown in. Hex everywhere but on a DEC machine, whose every
/// document, listing and front panel is octal.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Radix {
    #[default]
    Hex,
    Octal,
}

impl Radix {
    pub fn name(self) -> &'static str {
        match self {
            Radix::Hex => "hex",
            Radix::Octal => "octal",
        }
    }

    /// The digits that cover `bits` bits.
    pub fn digits(self, bits: u8) -> usize {
        match self {
            Radix::Hex => (bits as usize).div_ceil(4),
            Radix::Octal => (bits as usize).div_ceil(3),
        }
    }

    /// `value`, zero-padded to `digits`, lower case.
    pub fn format(self, value: u32, digits: usize) -> String {
        match self {
            Radix::Hex => format!("{value:0digits$x}"),
            Radix::Octal => format!("{value:0digits$o}"),
        }
    }

    /// A number in this radix. `0x` is hex and `0o` octal whatever the
    /// radix, so either can be written on any machine.
    pub fn parse(self, s: &str) -> Result<u32, String> {
        let prefixed = |p: &str| s.strip_prefix(p).or_else(|| s.strip_prefix(&p.to_uppercase()));
        let (digits, base) = match (prefixed("0x"), prefixed("0o")) {
            (Some(d), _) => (d, 16),
            (_, Some(d)) => (d, 8),
            _ => (s, if self == Radix::Hex { 16 } else { 8 }),
        };
        let what = if base == 16 { "a hex" } else { "an octal" };
        u32::from_str_radix(digits, base).map_err(|_| format!("'{s}' is not {what} number"))
    }
}

/// One instruction, read back out of memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disassembly {
    /// In the syntax of the core's assembler in this tree, so a line can go
    /// back through it.
    pub text: String,
    /// In the core's own units, words on the 703.
    pub len: u32,
}

/// How the debugger presents this core's memory: the byte order of a 16-bit
/// word, how many bus bytes one unit of the core's own address space spans
/// -- two on the word-addressed 703 and PDP-8, one everywhere else -- and
/// the radix its numbers are written in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Addressing {
    pub endian: Endian,
    pub unit_bytes: u32,
    pub radix: Radix,
}

/// An interpreter core.
///
/// Unlike the C++ `Cpu`, which has no single-instruction entry point at all
/// (each core's `Run()` *is* the whole cycle-limited loop, with the per-
/// instruction body inlined into it), this trait factors out exactly one
/// instruction. The loop, cycle limit and shutdown check live in `Emulator`.
pub trait Cpu {
    fn reset(&mut self, bus: &mut dyn Bus);

    /// Execute exactly one instruction.
    fn step(&mut self, bus: &mut dyn Bus) -> StepResult;

    /// Clock cycles consumed by the most recent `step()`.
    ///
    /// 0 means this core does not count cycles, which renders throttling
    /// inert (the run loop warns once and runs uncapped). Cores that do
    /// count keep the tally internal and override this; nothing about it
    /// may influence `trace_line()`, for the reason given there -- a traced
    /// run and an untraced one must execute identically.
    fn last_step_cycles(&self) -> u32 {
        0
    }

    /// Apply one front panel data-entry actuation (a register bit toggle,
    /// a clear, an ENTER/DISPLAY memory access). Only a core with a
    /// physical panel overrides this; the run-state switches (RUN, HALT,
    /// SINGLE COMMAND, RESET) are the run loop's business and never
    /// arrive here.
    fn panel_command(&mut self, _bus: &mut dyn Bus, _cmd: &crate::console::PanelCommand) {}

    /// The address of the next instruction, in the core's own units (words
    /// on the 703). The debugger's breakpoints compare against this.
    fn pc(&self) -> u32 {
        0
    }

    /// Every register the debugger can see, the trace line's first. None of
    /// this may touch the bus: the debugger reads registers on a running
    /// machine, and a bus access it makes is one the guest didn't.
    fn registers(&self) -> Vec<Register> {
        Vec::new()
    }

    /// Set a register by its `registers()` name (upper case); the value is
    /// masked to the register's width. False means no such register.
    fn set_register(&mut self, _name: &str, _value: u32) -> bool {
        false
    }

    /// How the debugger should read this core's memory. The default is the
    /// byte-addressed big-endian shape of the Motorola parts.
    fn addressing(&self) -> Addressing {
        Addressing { endian: Endian::Big, unit_bytes: 1, radix: Radix::Hex }
    }

    /// The instruction at `addr`, in the core's own units, reading bus
    /// bytes through `peek` -- which, like `Bus::peek8`, never touches a
    /// device. None if the core has no disassembler or a byte of the
    /// instruction is not memory. An encoding the core refuses comes back
    /// as the assembler's data directive over its first unit, and one the
    /// core runs as a no-op of its own (the Z80's undefined `ED`s) as that
    /// directive over all of it.
    fn disassemble(&self, _peek: &dyn Fn(u32) -> Option<u8>, _addr: u32) -> Option<Disassembly> {
        None
    }

    /// The core's whole state, into a snapshot; see `crate::snapshot`.
    fn save_state(&self, _w: &mut crate::snapshot::Writer) -> Result<(), String> {
        Err("this core cannot save its state".into())
    }

    /// Back from a snapshot `save_state` wrote.
    fn load_state(&mut self, _r: &mut crate::snapshot::Reader) -> Result<(), String> {
        Err("this core cannot load a state".into())
    }

    /// Human-readable register dump, for debugging.
    fn dump(&self);

    /// One line of trace state for the instruction *about to* execute.
    ///
    /// Must log PC plus register state and **not** the opcode: peeking the
    /// opcode would consume a byte whenever PC sits on a device register, so a
    /// traced run would diverge from an untraced one.
    fn trace_line(&self, out: &mut dyn Write) -> std::io::Result<()>;
}
