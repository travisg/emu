// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The PDP-8/E's processor: the KK8-E with the KM8-E memory extension and
//! time-share control, and the KE8-E extended arithmetic element if it is
//! asked for ([`Cpu8::with_eae`]). As [`Model::Pdp8i`] it is the PDP-8/I's
//! instead, with the MC8/I, the KT8/I and the KE8/I, that are the same
//! three options there, and as [`Model::Hd6120`] the DECmate II's chip, whose
//! own part is in `pdp8/hd6120.rs`.
//!
//! Not a port. Written from DEC's description of the machine -- the *Small
//! Computer Handbook*'s instruction set, which the comments quote by
//! mnemonic -- and held to DEC's own MAINDEC instruction tests (see
//! `pdp8_maindec.rs`). Bob Supnik's simh PDP-8 was a cross-check, not a
//! base; the two places this takes something from it that no handbook
//! states are named where they are used (the 8/E's answers to two rotates
//! at once, and the bits `GTF` reads). The 8/I's differences are from the
//! *PDP-8/I Maintenance Manual* (DEC-8I-HR1A-D), whose Table 5-14 says what
//! gates each part of an operate instruction, DEC's *PDP-8/I Instruction
//! List* (F-816) for the times, and the *KT8/I Functional Description*
//! (DEC-8I-H8NA-D); what comes from Douglas Jones's survey of the models
//! instead says so. The arithmetic element is from chapter 5 of the 1973
//! *Small Computer Handbook*, whose Table 5-4 has the times, volume 2 of the
//! *PDP-8/E Maintenance Manual* (DEC-8E-HMM2A-D-D) for what the logic does,
//! and the *KE8/I* manual (DEC-8I-HOCA-D).
//!
//! Twelve-bit words. Bit 0 is the most significant in every DEC
//! description and every comment that quotes one; the octal constants here
//! are the instruction's own digits, so `0o7402` is `HLT` as it is written.
//! Memory is 32K words in eight 4K fields; a word is two bus bytes, high
//! first, at twice its fifteen-bit address, the field its top three bits.
//! The machine decides how many fields exist: one that does not reads zero
//! and takes no write.
//!
//! A step is one instruction, or one interrupt entry -- the hardware's
//! `JMS 0` in field 0 -- taken as a step of its own, as the 703's is.
//! Cycles are tenths of a microsecond, the unit DEC's timing tables are in:
//! a fetch is 1.2 us, a defer 1.2 us (1.4 through an autoindex register)
//! and an execute 1.4 us, so `TAD` is 2.6 us and `JMP I` 2.4. An 8/I's
//! cycles are all 1.5 us, and a 6120's are its own.

mod hd6120;

use super::{Addressing, Cpu, Radix, Register, StepResult};
use crate::bus::{Bus, Endian};
use crate::console::{
    PanelCommand, Pdp8Panel, PDP8E_MA, PDP8E_STATE, PDP8E_STATUS, PDP8_FIELDS, PDP8_INST, PDP8_LAC, PDP8_MA, PDP8_MB,
    PDP8_MQ, PDP8_PC, PDP8_ROWS, PDP8_SC, PDP8_STATE,
};
use std::io::Write;

/// Cycles a second: the tenths of a microsecond instructions are timed in.
pub const CLOCK_HZ: u64 = 10_000_000;

const WORD: u16 = 0o7777;

/// Which of the family the processor is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Model {
    #[default]
    Pdp8e,
    /// The PDP-8/I: no `BSW`, no MQ register without the arithmetic
    /// element, of the processor's IOTs only `ION` and `IOF`, and a 1.5 us
    /// memory cycle.
    Pdp8i,
    /// The CMOS 6120 at 8 MHz: `R3L`, two stacks, and control panel memory
    /// if the machine has it ([`Cpu8::with_panel_memory`]). No time-share
    /// control and no arithmetic element.
    Hd6120,
}

/// What a model's cycles take, in tenths of a microsecond; or a 6120's in its
/// minor cycles, each what the thing adds to the instruction's own.
struct Timing {
    fetch: u32,
    /// The interrupt's `JMS`.
    interrupt: u32,
    defer: u32,
    defer_autoindex: u32,
    execute: u32,
    /// An `ISZ` that skips, over one that does not.
    isz_skip: u32,
    /// What an IOT adds to its fetch: one of the processor's or the memory
    /// extension's, and one that goes to a device.
    iot_processor: u32,
    iot_device: u32,
    eae: &'static EaeTiming,
}

/// What the arithmetic element's instructions add to their memory cycles.
struct EaeTiming {
    multiply: u32,
    divide: u32,
    /// Before the first shift: of a normalize, and of a shift in mode B.
    normalize: u32,
    shift_b: u32,
    /// Four shifts, a quarter of a cycle here being possible.
    four_shifts: u32,
    /// The second step of a 24-bit increment or complement.
    second_step: u32,
}

impl Model {
    fn timing(self) -> &'static Timing {
        match self {
            Model::Pdp8e => {
                &Timing {
                    fetch: 12,
                    interrupt: 14,
                    defer: 12,
                    defer_autoindex: 14,
                    execute: 14,
                    isz_skip: 0,
                    iot_processor: 14,
                    iot_device: 14,
                    eae: &EaeTiming { multiply: 48, divide: 48, normalize: 3, shift_b: 3, four_shifts: 12, second_step: 4 },
                }
            }
            // the processor's own IOTs take no slow cycle; a device's is
            // 4.25 us in all, which tenths make 4.3. A multiply is 6.0 us
            // and a divide 6.5, give or take the fifth its clock may be out
            Model::Pdp8i => {
                &Timing {
                    fetch: 15,
                    interrupt: 15,
                    defer: 15,
                    defer_autoindex: 15,
                    execute: 15,
                    isz_skip: 0,
                    iot_processor: 0,
                    iot_device: 28,
                    eae: &EaeTiming { multiply: 30, divide: 35, normalize: 0, shift_b: 0, four_shifts: 10, second_step: 0 },
                }
            }
            Model::Hd6120 => {
                &Timing {
                    fetch: 0,
                    interrupt: 4,
                    defer: 3,
                    defer_autoindex: 5,
                    execute: 0,
                    isz_skip: 2,
                    iot_processor: 0,
                    iot_device: 0,
                    eae: &EaeTiming { multiply: 0, divide: 0, normalize: 0, shift_b: 0, four_shifts: 0, second_step: 0 },
                }
            }
        }
    }
}

/// The processor's own IOT, `6007`: clear all flags. It goes on to the bus
/// as INITIALIZE.
pub const CAF: u16 = 0o6007;

/// The STATE row's lamps, in the panel's order: the major states, of which
/// a cycle is one, then interrupts enabled and the pause an IOT takes. The
/// three states of a data break, between DEFER and ION, are never charged:
/// a transfer's words move all at once.
pub mod state {
    /// The cycle read memory: no lamp of the 8/I's, MDIR on the 8/E's.
    pub const READ: u16 = 0o400;
    pub const FETCH: u16 = 0o200;
    pub const EXECUTE: u16 = 0o100;
    pub const DEFER: u16 = 0o040;
    pub const ION: u16 = 0o002;
    pub const PAUSE: u16 = 0o001;
}

/// Memory cycles a [`PanelTap`] counts before it flushes them to the
/// panel: a third of a millisecond of machine time, a sliver of a frame.
const PANEL_FLUSH: u32 = 256;

/// The core's end of a front panel: what each memory cycle put on the
/// lamps, counted here and handed over in batches.
struct PanelTap {
    panel: Pdp8Panel,
    counts: [[u32; 16]; PDP8_ROWS],
    cycles: u32,
}

impl PanelTap {
    fn cycle(&mut self, rows: [u16; PDP8_ROWS]) {
        for (row, value) in rows.iter().enumerate() {
            let mut bits = *value;
            while bits != 0 {
                self.counts[row][bits.leading_zeros() as usize] += 1;
                bits &= !(0x8000 >> bits.leading_zeros());
            }
        }
        self.cycles += 1;
        if self.cycles >= PANEL_FLUSH {
            self.panel.flush(&self.counts, self.cycles);
            self.counts = [[0; 16]; PDP8_ROWS];
            self.cycles = 0;
        }
    }
}

#[derive(Default)]
pub struct Cpu8 {
    model: Model,
    /// The extended arithmetic element is fitted.
    eae: bool,
    ac: u16,
    link: bool,
    mq: u16,
    /// Twelve bits; the instruction field is `ifld`.
    pc: u16,
    /// The instruction field, where instructions and direct operands are.
    ifld: u8,
    /// The data field, where indirect operands are.
    dfld: u8,
    /// The instruction field buffer: what `CIF` loads, which becomes the
    /// instruction field at the next `JMP` or `JMS`.
    ib: u8,
    /// User mode, and its buffer, which goes the way `ib` does.
    uf: bool,
    ub: bool,
    /// The save field: user flag, instruction field and data field as an
    /// interrupt found them.
    sf: u8,
    /// Interrupts enabled.
    ion: bool,
    /// The last instruction lets no interrupt in before the next: `ION`, and
    /// on a 6120 the codes it has no use for.
    ion_delay: bool,
    /// `CIF` and its kin hold interrupts off until the `JMP` or `JMS` that
    /// takes the new field, so a return is not interrupted half made.
    inhibit: bool,
    /// The time-share control's interrupt: a user-mode program tried an
    /// IOT, a `HLT` or an `OSR`.
    user_trap: bool,
    /// The greater-than flag, which only the extended arithmetic element
    /// sets; `GTF` and `RTF` carry it all the same.
    gtf: bool,
    /// The arithmetic element's step counter, five bits, and that it is in
    /// mode B, the 8/E's own set; mode A is the 8/I's.
    sc: u8,
    mode_b: bool,
    chip: hd6120::Chip,
    /// The switch register, which `OSR` reads: the panel's toggles where
    /// there is a panel.
    sr: u16,
    cycles: u32,
    /// The front panel's lamps, when there is one, and what they latch of
    /// the last memory cycle: the instruction being done, the field and
    /// address, the word and the major state; the request line as the last
    /// step found it; and that the address is one EXAM or DEP showed.
    panel: Option<Box<PanelTap>>,
    ir: u16,
    mf: u8,
    ma: u16,
    mb: u16,
    state: u16,
    irq: bool,
    shown: bool,
}

impl Cpu8 {
    /// A PDP-8/E's.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_model(model: Model) -> Self {
        Cpu8 { model, ..Self::default() }
    }

    /// Fit the extended arithmetic element: a KE8-E, or an 8/I's KE8/I.
    pub fn with_eae(mut self) -> Self {
        self.eae = true;
        self
    }

    /// Set the switch register, as the operator's twelve toggles do.
    pub fn set_switches(&mut self, sr: u16) {
        match &self.panel {
            Some(tap) => tap.panel.set_switches(sr),
            None => self.sr = sr & WORD,
        }
    }

    fn switches(&self) -> u16 {
        match &self.panel {
            Some(tap) => tap.panel.switches(),
            None => self.sr,
        }
    }

    /// Feed a front panel's lamps from here on, and read its toggles as
    /// the switch register.
    pub fn attach_panel(&mut self, panel: Pdp8Panel) {
        panel.set_switches(self.sr);
        self.panel = Some(Box::new(PanelTap { panel, counts: [[0; 16]; PDP8_ROWS], cycles: 0 }));
        self.publish_panel();
    }

    /// One memory cycle onto the panel's lamps. The charge is out of line:
    /// a run with no panel pays the test and nothing else.
    #[inline]
    fn tap(&mut self, state: u16, field: u8, addr: u16, data: u16) {
        if self.panel.is_some() {
            self.tap_panel(state, field, addr, data);
        }
    }

    #[cold]
    #[inline(never)]
    fn tap_panel(&mut self, state: u16, field: u8, addr: u16, data: u16) {
        // the lamps have no place for which memory it is
        self.mf = field & 7;
        self.ma = addr;
        self.shown = false;
        self.mb = data;
        self.state = state;
        let rows = self.lamps();
        if let Some(tap) = &mut self.panel {
            tap.cycle(rows);
        }
    }

    /// The 8/E's STATE row but for the instruction register: F, D and E at
    /// the left, MDIR, and the I/O pause.
    fn state_lamps_8e(&self) -> u16 {
        [
            (state::FETCH, 0o4000),
            (state::DEFER, 0o2000),
            (state::EXECUTE, 0o1000),
            (state::READ, 0o0040),
            (state::PAUSE, 0o0004),
        ]
        .iter()
        .filter(|(bit, _)| self.state & bit != 0)
        .fold(0, |lamps, (_, lamp)| lamps | lamp)
    }

    /// The 8/E's STATUS row: the link, the greater-than flag, the request
    /// line, interrupts held off, interrupts on, user mode, and the two
    /// fields.
    fn status_lamps_8e(&self) -> u16 {
        ((self.link as u16) << 11)
            | ((self.gtf as u16) << 10)
            | ((self.irq as u16) << 9)
            | ((self.inhibit as u16) << 8)
            | ((self.ion as u16) << 7)
            | ((self.uf as u16) << 6)
            | ((self.ifld as u16) << 3)
            | self.dfld as u16
    }

    /// The lamps as the registers and the last memory cycle have them.
    fn lamps(&self) -> [u16; PDP8_ROWS] {
        let mut rows = [0u16; PDP8_ROWS];
        rows[PDP8_PC] = self.pc;
        rows[PDP8_MA] = self.ma;
        rows[PDP8_MB] = self.mb;
        rows[PDP8_LAC] = ((self.link as u16) << 12) | self.ac;
        rows[PDP8_MQ] = self.mq;
        rows[PDP8_SC] = self.sc as u16;
        rows[PDP8_FIELDS] = ((self.dfld as u16) << 3) | self.ifld as u16;
        rows[PDP8_INST] = 0o200 >> (self.ir >> 9);
        rows[PDP8_STATE] = self.state | if self.ion { state::ION } else { 0 };
        rows[PDP8E_MA] = ((self.mf as u16) << 12) | self.ma;
        rows[PDP8E_STATE] = self.state_lamps_8e() | ((self.ir >> 9) << 6);
        rows[PDP8E_STATUS] = self.status_lamps_8e();
        rows
    }

    /// What the lamps show while the machine is halted: the registers as
    /// they stand, and the last memory cycle's address, word and state --
    /// but on the 8/E's console the address of the next instruction, unless
    /// EXAM or DEP showed another, and no major state.
    #[cold]
    #[inline(never)]
    fn publish_panel(&self) {
        let Some(tap) = &self.panel else { return };
        let mut rows = self.lamps();
        rows[PDP8_STATE] &= !state::PAUSE;
        rows[PDP8E_STATE] = (self.ir >> 9) << 6;
        if !self.shown {
            rows[PDP8E_MA] = self.pc() as u16 & 0o77777;
        }
        for (row, value) in rows.into_iter().enumerate() {
            tap.panel.set_stopped(row, value);
        }
    }

    /// Where the machine starts when it is run: the operator's LOAD ADD.
    pub fn set_start(&mut self, field: u8, pc: u16) {
        self.ifld = field & 7;
        self.ib = self.ifld;
        (self.chip.panel, self.chip.exiting) = (false, false);
        self.pc = pc & WORD;
        self.state = 0;
        self.shown = false;
        self.publish_panel();
    }

    fn read(&self, bus: &mut dyn Bus, field: u8, addr: u16) -> u16 {
        bus.read16((((field as u32) << 12) | addr as u32) * 2, Endian::Big) & WORD
    }

    fn write(&self, bus: &mut dyn Bus, field: u8, addr: u16, val: u16) {
        bus.write16((((field as u32) << 12) | addr as u32) * 2, val & WORD, Endian::Big);
    }

    fn skip(&mut self) {
        self.pc = (self.pc + 1) & WORD;
    }

    /// The `JMP` or `JMS` that completes a field change: the buffers become
    /// the fields, and interrupts held off for it are let go.
    fn take_fields(&mut self) {
        self.ifld = self.ib;
        self.uf = self.ub;
        if self.chip.panel {
            if std::mem::take(&mut self.chip.exiting) {
                self.chip.panel = false;
                self.chip.stepping = true;
            }
            self.chip.force_zero &= !self.inhibit;
        }
        self.inhibit = false;
    }

    /// The interrupt, which the hardware takes as a `JMS 0` in field 0 with
    /// the fields saved and cleared.
    fn enter_interrupt(&mut self, bus: &mut dyn Bus) {
        self.ion = false;
        self.sf = ((self.uf as u8) << 6) | (self.ifld << 3) | self.dfld;
        self.ifld = 0;
        self.ib = 0;
        self.dfld = 0;
        self.uf = false;
        self.ub = false;
        self.write(bus, 0, 0, self.pc);
        self.ir = 0o4000;
        self.tap(state::EXECUTE, 0, 0, self.pc);
        self.pc = 1;
    }

    /// Operate group 1, in the order the 8/E and the 8/I do its parts:
    /// clear, complement, increment, rotate.
    fn operate_1(&mut self, ir: u16, at: u16) {
        if ir & 0o200 != 0 {
            self.ac = 0; // CLA
        }
        if ir & 0o100 != 0 {
            self.link = false; // CLL
        }
        if ir & 0o040 != 0 {
            self.ac ^= WORD; // CMA
        }
        if ir & 0o020 != 0 {
            self.link = !self.link; // CML
        }
        let mut lac = ((self.link as u32) << 12) | self.ac as u32;
        if ir & 0o001 != 0 {
            lac = (lac + 1) & 0o17777; // IAC
        }
        let ral = ((lac << 1) | (lac >> 12)) & 0o17777;
        let rtl = ((lac << 2) | (lac >> 11)) & 0o17777;
        let rar = ((lac >> 1) | (lac << 12)) & 0o17777;
        let rtr = ((lac >> 2) | (lac << 11)) & 0o17777;
        let bsw = (lac & 0o10000) | ((lac >> 6) & 0o77) | ((lac & 0o77) << 6);
        lac = match (ir >> 1) & 7 {
            0 => lac,
            // the 8/I shifts only for a rotate bit, so "twice" with neither
            // is nothing done; with both, the two results come out ANDed
            // (Jones)
            1 if self.model == Model::Pdp8i => lac,
            6 if self.model == Model::Pdp8i => rar & ral,
            7 if self.model == Model::Pdp8i => rtr & rtl,
            // the 6120's R3L: the accumulator alone, three places left; and
            // a code DEC says not to use, which is BSW
            6 if self.model == Model::Hd6120 => (lac & 0o10000) | ((lac << 3) & 0o7770) | ((lac >> 9) & 7),
            7 if self.model == Model::Hd6120 => bsw,
            // BSW: the two halves of the accumulator change places
            1 => bsw,
            2 => ral,
            3 => rtl,
            4 => rar,
            5 => rtr,
            // Both rotates at once shift nothing: with neither path winning,
            // the 8/E's adder input is left with the instruction on it, and
            // the accumulator comes out ANDed with it (simh's reading of
            // the logic; no handbook defines the combination).
            6 => lac & (ir as u32 | 0o10000),
            // And with the "twice" bit as well, what comes out is the
            // address path: the instruction's page and its low seven bits.
            _ => (lac & 0o10000) | (at & 0o7600) as u32 | (ir & 0o177) as u32,
        };
        self.link = lac & 0o10000 != 0;
        self.ac = (lac & WORD as u32) as u16;
    }

    /// Operate group 2: the skips, then clear, then the switches and the
    /// halt. True means `HLT`.
    fn operate_2(&mut self, ir: u16) -> bool {
        // SMA, SZA and SNL are ORed; bit 8 reverses the sense of the lot,
        // which makes them SPA, SNA and SZL ANDed
        let any = (ir & 0o100 != 0 && self.ac & 0o4000 != 0)
            || (ir & 0o040 != 0 && self.ac == 0)
            || (ir & 0o020 != 0 && self.link);
        if any != (ir & 0o010 != 0) {
            self.skip();
        }
        if ir & 0o200 != 0 {
            self.ac = 0; // CLA
        }
        if ir & 0o006 != 0 && self.uf {
            // a user-mode program may not read the switches or stop the
            // machine: the time-share control interrupts instead
            self.user_trap = true;
            return false;
        }
        if ir & 0o004 != 0 {
            self.ac |= self.switches(); // OSR
        }
        ir & 0o002 != 0
    }

    /// Operate group 3: the MQ register's two transfers, which together
    /// exchange it with the accumulator, and then the arithmetic element's
    /// own codes, which do nothing without it. On the 8/I the register is
    /// the element's too, and what is left without it is the clear: the
    /// accumulator is loaded by any operate instruction and gated back into
    /// itself unless bit 4 is set, whichever the group.
    fn operate_3(&mut self, bus: &mut dyn Bus, ir: u16) {
        let mq = self.mq;
        if ir & 0o200 != 0 {
            self.ac = 0; // CLA
        }
        if self.model == Model::Pdp8i && !self.eae {
            return;
        }
        if ir & 0o020 != 0 {
            self.mq = self.ac; // MQL
            self.ac = 0;
        }
        if ir & 0o100 != 0 {
            self.ac |= mq; // MQA
        }
        if self.eae {
            self.arithmetic(bus, ir);
        }
        if self.model == Model::Hd6120 && ir & 0o056 != 0 {
            self.ion_delay = true;
        }
    }

    /// The word after an arithmetic instruction, which it steps over: a
    /// number, or in mode B the address of one.
    fn eae_operand(&mut self, bus: &mut dyn Bus) -> u16 {
        let at = self.pc;
        self.skip();
        let word = self.read(bus, self.ifld, at);
        self.tap(state::EXECUTE | state::READ, self.ifld, at, word);
        self.cycles += self.model.timing().execute;
        word
    }

    /// The address in the word after a mode B instruction, in the data
    /// field; in an autoindex register it is stepped first, as any
    /// indirect reference's is.
    fn eae_address(&mut self, bus: &mut dyn Bus) -> u16 {
        let time = self.model.timing();
        let at = self.pc;
        self.skip();
        let mut addr = self.read(bus, self.ifld, at);
        if at & 0o7770 == 0o0010 {
            addr = (addr + 1) & WORD;
            self.write(bus, self.ifld, at, addr);
            self.cycles += time.defer_autoindex;
        } else {
            self.cycles += time.defer;
        }
        self.tap(state::DEFER | state::READ, self.ifld, at, addr);
        addr
    }

    /// The word a mode B instruction works on, `offset` past `addr`.
    fn eae_fetch(&mut self, bus: &mut dyn Bus, addr: u16, offset: u16) -> u16 {
        let addr = (addr + offset) & WORD;
        let word = self.read(bus, self.dfld, addr);
        self.tap(state::EXECUTE | state::READ, self.dfld, addr, word);
        self.cycles += self.model.timing().execute;
        word
    }

    fn eae_store(&mut self, bus: &mut dyn Bus, addr: u16, offset: u16, word: u16) {
        let addr = (addr + offset) & WORD;
        self.write(bus, self.dfld, addr, word);
        self.tap(state::EXECUTE, self.dfld, addr, word);
        self.cycles += self.model.timing().execute;
    }

    /// The accumulator and the MQ register as one number, and back.
    fn double(&self) -> u32 {
        ((self.ac as u32) << 12) | self.mq as u32
    }

    fn set_double(&mut self, v: u32) {
        self.ac = (v >> 12) as u16 & WORD;
        self.mq = v as u16 & WORD;
    }

    /// The extended arithmetic element, once the clear and the MQ
    /// register's transfers in the same instruction have been done. In mode
    /// A bit 6 is `SCA`, done before whatever else is asked; in mode B it
    /// selects a second set. The mode changes are whole instructions, and
    /// the 8/I, which has mode A alone, reads their codes as it would any
    /// others.
    fn arithmetic(&mut self, bus: &mut dyn Bus, ir: u16) {
        if self.model == Model::Pdp8e {
            match ir {
                // SWAB; its MQL has been done
                0o7431 => {
                    self.mode_b = true;
                    return;
                }
                // SWBA
                0o7447 => {
                    self.mode_b = false;
                    self.gtf = false;
                    return;
                }
                _ => {}
            }
        }
        let second_set = ir & 0o040 != 0;
        if !self.mode_b {
            // mode A holds the flag clear
            self.gtf = false;
        }
        if second_set && self.mode_b {
            self.arithmetic_b(bus, (ir >> 1) & 7);
            return;
        }
        if second_set {
            self.ac |= self.sc as u16; // SCA
        }
        let time = self.model.timing().eae;
        match (ir >> 1) & 7 {
            0 => {}
            // ACS: the accumulator to the step counter
            1 if self.mode_b => {
                self.sc = (self.ac & 0o37) as u8;
                self.ac = 0;
            }
            // SCL: the step counter from the next word, complemented
            1 => self.sc = (!self.eae_operand(bus) & 0o37) as u8,
            // MUY: the MQ register times the operand, plus the accumulator
            2 => {
                let by = self.eae_factor(bus);
                self.set_double(self.mq as u32 * by as u32 + self.ac as u32);
                self.link = false;
                self.sc = 12;
                self.cycles += time.multiply;
            }
            // DVI: the quotient to the MQ register and the remainder to the
            // accumulator, or the link set if the quotient will not fit,
            // the first step having shifted a one into the MQ register
            3 => {
                let by = self.eae_factor(bus);
                if self.ac >= by {
                    self.link = true;
                    self.mq = ((self.mq << 1) | 1) & WORD;
                    self.sc = 0;
                } else {
                    let dividend = self.double();
                    self.mq = (dividend / by as u32) as u16;
                    self.ac = (dividend % by as u32) as u16;
                    self.link = false;
                    self.sc = 13;
                    self.cycles += time.divide;
                }
            }
            4 => self.normalize(time),
            which => {
                // one more than the count in mode A, whose counter runs out
                // a shift after mode B's
                let shifts = (self.eae_operand(bus) & 0o37) as u32 + !self.mode_b as u32;
                self.shift(which, shifts);
                self.sc = if self.mode_b { 0o37 } else { 0 };
                self.cycles += shifts * time.four_shifts / 4;
                if self.mode_b {
                    self.cycles += time.shift_b;
                }
            }
        }
    }

    /// What `MUY` and `DVI` work by: the next word, or in mode B what it
    /// addresses.
    fn eae_factor(&mut self, bus: &mut dyn Bus) -> u16 {
        if self.mode_b {
            let addr = self.eae_address(bus);
            self.eae_fetch(bus, addr, 0)
        } else {
            self.eae_operand(bus)
        }
    }

    /// NMI: shift left until the accumulator's first two bits differ, the
    /// step counter counting, unless nothing is left below them. Mode B
    /// makes 4000 0000 zero.
    fn normalize(&mut self, time: &EaeTiming) {
        let mut v = ((self.link as u32) << 24) | self.double();
        self.sc = 0;
        while v & 0o17777777 != 0 && (v >> 23) & 1 == (v >> 22) & 1 {
            v = (v << 1) & 0o177777777;
            self.sc += 1;
        }
        self.link = v >> 24 != 0;
        self.set_double(v);
        if self.mode_b && self.double() == 0o40000000 {
            self.ac = 0;
        }
        self.cycles += time.normalize + self.sc as u32 * time.four_shifts / 4;
    }

    /// SHL (5), ASR (6) and LSR (7). A left shift takes the link with it; a
    /// right one sets it to the bit that comes in and, in mode B, leaves
    /// the last bit out in the greater-than flag.
    fn shift(&mut self, which: u16, shifts: u32) {
        if which == 5 {
            let v = ((((self.link as u64) << 24) | self.double() as u64) << shifts) as u32;
            self.link = v & 0o100000000 != 0;
            self.set_double(v);
            return;
        }
        let mut v = self.double() as i64;
        self.link = which == 6 && self.ac & 0o4000 != 0;
        if self.link {
            v -= 1 << 24;
        }
        if self.mode_b && shifts != 0 {
            self.gtf = (v >> (shifts - 1)) & 1 != 0;
        }
        self.set_double((v >> shifts) as u32);
    }

    /// Mode B's second set, by its last digit. A 24-bit number in memory is
    /// its low half and then its high.
    fn arithmetic_b(&mut self, bus: &mut dyn Bus, which: u16) {
        match which {
            0 => self.ac |= self.sc as u16, // SCA
            // DAD: a 24-bit number added
            1 => {
                let addr = self.eae_address(bus);
                let low = self.eae_fetch(bus, addr, 0) as u32;
                let sum = self.double() + low + ((self.eae_fetch(bus, addr, 1) as u32) << 12);
                self.link = sum >> 24 != 0;
                self.set_double(sum);
            }
            // DST: the two registers stored as one
            2 => {
                let addr = self.eae_address(bus);
                self.eae_store(bus, addr, 0, self.mq);
                self.eae_store(bus, addr, 1, self.ac);
            }
            // DPSZ
            4 => {
                if self.double() == 0 {
                    self.skip();
                }
            }
            // DPIC and DCM: add one to the pair, or negate it. They are
            // codes to be given with SWP, whose exchange has left the low
            // half in the accumulator
            5 | 6 => {
                let (low, high) = if which == 5 { (self.ac, self.mq) } else { (!self.ac & WORD, !self.mq & WORD) };
                let low = low + 1;
                let high = high + (low >> 12);
                self.mq = low & WORD;
                self.ac = high & WORD;
                self.link = high > WORD;
                self.cycles += self.model.timing().eae.second_step;
            }
            // SAM: the accumulator from the MQ register, the link set for
            // no borrow and the flag if the MQ register was not the lesser,
            // both taken as signed
            7 => {
                let signed = |v: u16| (v ^ 0o4000) as i32 - 0o4000;
                self.gtf = signed(self.mq) >= signed(self.ac);
                let difference = self.mq + (!self.ac & WORD) + 1;
                self.link = difference > WORD;
                self.ac = difference & WORD;
            }
            // 3 is SWBA's, which is only itself whole
            _ => {}
        }
    }

    /// The processor's own IOTs, device 0. The 8/I has only `ION` and
    /// `IOF`, which are the instruction's last two bits, `ION` winning if
    /// both are set (Table 2-1 of the 1973 *Small Computer Handbook*, which
    /// has what the 8/E's new instructions did on earlier machines).
    fn iot_processor(&mut self, bus: &mut dyn Bus, ir: u16, irq: bool) {
        if self.model == Model::Pdp8i {
            if ir & 1 != 0 {
                self.ion = true;
                self.ion_delay = true;
            } else if ir & 2 != 0 {
                self.ion = false;
            }
            return;
        }
        match ir & 7 {
            // SKON: skip if interrupts are on, and turn them off
            0 => {
                if self.ion {
                    self.skip();
                }
                self.ion = false;
            }
            // ION: on, after the next instruction
            1 => {
                self.ion = true;
                self.ion_delay = true;
            }
            2 => self.ion = false, // IOF
            // SRQ: skip if anything is requesting
            3 => {
                if irq {
                    self.skip();
                }
            }
            // GTF: link, greater-than, the request line, interrupts on, and
            // the save field. Which bits these are is DEC's; that it is the
            // save field and not the fields as they stand is simh's reading.
            4 => {
                self.ac = ((self.link as u16) << 11)
                    | ((self.gtf as u16) << 10)
                    | ((irq as u16) << 9)
                    | ((self.ion as u16) << 7)
                    | self.sf as u16;
            }
            // RTF: the flags back from the accumulator, the fields into
            // their buffers, and interrupts on once the JMP that returns
            // has been made
            5 => {
                self.link = self.ac & 0o4000 != 0;
                self.gtf = self.ac & 0o2000 != 0;
                self.ub = self.ac & 0o100 != 0;
                self.ib = ((self.ac >> 3) & 7) as u8;
                self.dfld = (self.ac & 7) as u8;
                self.ion = true;
                self.inhibit = true;
            }
            // SGT
            6 => {
                if self.gtf {
                    self.skip();
                }
            }
            // CAF: the accumulator, the link and the flags cleared,
            // interrupts off, and every device initialized
            _ => {
                self.ac = 0;
                self.link = false;
                self.gtf = false;
                self.mode_b = false;
                self.ion = false;
                self.ion_delay = false;
                self.user_trap = false;
                bus.pdp8_iot(CAF, 0, self.iot_field());
            }
        }
    }

    /// The KM8-E's IOTs, and the MC8/I's and KT8/I's, devices 20 to 27: the device's low digit is the
    /// field an instruction names.
    fn iot_extension(&mut self, ir: u16) {
        let field = ((ir >> 3) & 7) as u8;
        match ir & 7 {
            1 => self.dfld = field, // CDF
            // CIF, and CDF CIF: the field waits in the buffer for a JMP or
            // JMS, with interrupts held off until then
            2 | 3 => {
                if ir & 1 != 0 {
                    self.dfld = field;
                }
                self.ib = field;
                self.inhibit = true;
            }
            4 => match field {
                0 => self.user_trap = false,                 // CINT
                1 => self.ac |= (self.dfld as u16) << 3,     // RDF
                2 => self.ac |= (self.ifld as u16) << 3,     // RIF
                3 => self.ac |= self.sf as u16,              // RIB
                // RMF: the save field back into the buffers
                4 => {
                    self.ub = self.sf & 0o100 != 0;
                    self.ib = (self.sf >> 3) & 7;
                    self.dfld = self.sf & 7;
                    self.inhibit = true;
                }
                // SINT: skip on the time-share control's interrupt
                5 => {
                    if self.user_trap {
                        self.skip();
                    }
                }
                // CUF and SUF: user mode, at the next JMP or JMS
                6 | 7 => {
                    self.ub = field == 7;
                    self.inhibit = true;
                }
                _ => unreachable!(),
            },
            _ => {}
        }
    }

    /// One instruction, or one interrupt entry.
    fn execute(&mut self, bus: &mut dyn Bus) -> StepResult {
        // The request line is a level every device ORs onto; the time-share
        // control's is the processor's own.
        let lines = bus.poll_interrupts(self.cycles);
        let irq = lines.irq || self.user_trap;
        self.irq = irq;
        let time = self.model.timing();
        let held = self.ion_delay || self.inhibit;
        self.ion_delay = false;
        if self.chip.panel_memory {
            // the panel's requests come before the devices'
            self.sample_panel_request(lines.nmi);
            if !held && self.chip.wants_panel() {
                self.enter_panel(bus);
                // no source gives its time: taken as the interrupt's
                self.cycles = time.interrupt;
                return StepResult::Ok;
            }
        }
        if irq && self.ion && !held && !self.chip.panel {
            self.enter_interrupt(bus);
            self.cycles = time.interrupt;
            return StepResult::Ok;
        }

        // the address this instruction is at, which a page reference and a
        // jump to itself are both relative to
        let at = self.pc;
        let code = self.code_field();
        let ir = self.read(bus, code, at);
        self.ir = ir;
        self.tap(state::FETCH | state::READ, code, at, ir);
        self.pc = (self.pc + 1) & WORD;
        self.cycles = if self.model == Model::Hd6120 { self.chip.minor_cycles(ir) } else { time.fetch };

        let op = ir >> 9;
        if op < 6 {
            // The operand's address: the instruction's low seven bits in
            // page 0 or in the page the instruction is in, and with the
            // indirect bit the word found there instead -- incremented
            // first if it is one of the autoindex registers, 10 to 17.
            let mut ea = (if ir & 0o200 != 0 { at & 0o7600 } else { 0 }) | (ir & 0o177);
            // a direct operand is in the instruction field, an indirect
            // one in the data field
            let mut field = code;
            if ir & 0o400 != 0 {
                let mut pointer = self.read(bus, code, ea);
                if ea & 0o7770 == 0o0010 {
                    pointer = (pointer + 1) & WORD;
                    self.write(bus, code, ea, pointer);
                    self.cycles += time.defer_autoindex;
                } else {
                    self.cycles += time.defer;
                }
                self.tap(state::DEFER | state::READ, code, ea, pointer);
                ea = pointer;
                field = self.data_field();
            }
            match op {
                // AND
                0 => {
                    let operand = self.read(bus, field, ea);
                    self.tap(state::EXECUTE | state::READ, field, ea, operand);
                    self.ac &= operand;
                    self.cycles += time.execute;
                }
                // TAD: a carry out of the accumulator complements the link
                1 => {
                    let operand = self.read(bus, field, ea);
                    self.tap(state::EXECUTE | state::READ, field, ea, operand);
                    let sum = self.ac + operand;
                    self.link ^= sum > WORD;
                    self.ac = sum & WORD;
                    self.cycles += time.execute;
                }
                // ISZ
                2 => {
                    let v = (self.read(bus, field, ea) + 1) & WORD;
                    self.write(bus, field, ea, v);
                    self.tap(state::EXECUTE, field, ea, v);
                    if v == 0 {
                        self.skip();
                        self.cycles += time.isz_skip;
                    }
                    self.cycles += time.execute;
                }
                // DCA
                3 => {
                    self.write(bus, field, ea, self.ac);
                    self.tap(state::EXECUTE, field, ea, self.ac);
                    self.ac = 0;
                    self.cycles += time.execute;
                }
                // JMS: the return address goes in the subroutine's first
                // word, in the field the jump goes to
                4 => {
                    self.take_fields();
                    let field = self.code_field();
                    self.write(bus, field, ea, self.pc);
                    self.tap(state::EXECUTE, field, ea, self.pc);
                    self.pc = (ea + 1) & WORD;
                    self.cycles += time.execute;
                }
                // JMP
                _ => {
                    self.take_fields();
                    self.pc = ea;
                    let here = ir & 0o400 == 0 && ea == at && self.code_field() == code;
                    // a jump to itself with nothing to interrupt it is all
                    // the machine will ever do again: in panel mode nothing
                    // does, and out of it a device can ask for the panel
                    if here && (self.chip.panel || !(self.ion || self.chip.panel_memory)) {
                        return StepResult::InfiniteLoop;
                    }
                }
            }
            return StepResult::Ok;
        }

        if op == 6 {
            if self.uf {
                // every IOT is privileged
                self.user_trap = true;
                self.cycles += time.iot_processor;
                return StepResult::Ok;
            }
            match (ir >> 3) & 0o77 {
                code @ (0 | 0o20..=0o27) => {
                    match code {
                        _ if self.model == Model::Hd6120 => self.iot_6120(bus, ir, irq),
                        0 => self.iot_processor(bus, ir, irq),
                        _ => self.iot_extension(ir),
                    }
                    self.cycles += time.iot_processor;
                }
                _ => {
                    self.cycles += time.iot_device;
                    let (ac, skip) = bus.pdp8_iot(ir, self.ac, self.iot_field());
                    self.ac = ac & WORD;
                    if skip {
                        self.skip();
                    }
                    // the fetch cycle held while the device is pulsed
                    self.tap(state::FETCH | state::READ | state::PAUSE, code, at, ir);
                }
            }
            return StepResult::Ok;
        }

        // operate: the fetch alone, whichever group, but for the arithmetic
        // element's
        if ir & 0o400 == 0 {
            self.operate_1(ir, at);
        } else if ir & 0o001 == 0 {
            if self.operate_2(ir) {
                if !self.chip.panel_memory {
                    return StepResult::Halted;
                }
                self.chip.requests |= hd6120::request::HLTFLG;
            }
        } else {
            self.operate_3(bus, ir);
        }
        StepResult::Ok
    }
}

impl Cpu for Cpu8 {
    /// What the panel's START key does before it runs: the accumulator, the
    /// link and the flags cleared and the bus initialized, as `CAF` does,
    /// with the fields, the program counter and the MQ register left where
    /// they were. With a 6120's panel memory it is the chip's RESET, which
    /// clears those too and starts the panel program.
    fn reset(&mut self, bus: &mut dyn Bus) {
        self.ac = 0;
        self.link = false;
        self.gtf = false;
        self.mode_b = false;
        self.ion = false;
        self.ion_delay = false;
        self.inhibit = false;
        self.user_trap = false;
        self.uf = false;
        self.ub = false;
        if self.model == Model::Hd6120 {
            self.reset_chip();
        }
        bus.reset_devices();
        bus.pdp8_iot(CAF, 0, 0);
        self.publish_panel();
    }

    fn step(&mut self, bus: &mut dyn Bus) -> StepResult {
        let result = self.execute(bus);
        if self.model == Model::Hd6120 {
            self.cycles = self.chip.tenths(self.cycles) + bus.take_dma_cycles();
        }
        if self.panel.is_some() {
            self.publish_panel();
        }
        result
    }

    fn last_step_cycles(&self) -> u32 {
        self.cycles
    }

    /// The fifteen-bit address of the next instruction: the instruction
    /// field over the program counter. In a 6120's panel mode it is
    /// sixteen, 100000 being panel memory's first.
    fn pc(&self) -> u32 {
        ((self.code_field() as u32) << 12) | self.pc as u32
    }

    /// The trace line's five first. PC is the fifteen-bit address, the
    /// instruction field its top digit; IB is the field a `CIF` has asked
    /// for, INH that interrupts wait on the jump that takes it, SF the save
    /// field, UF user mode, UT the time-share control's interrupt and SR
    /// the switch register. With the arithmetic element, SC is its step
    /// counter and MB that it is in mode B. A 6120 has its stack pointers,
    /// SP1 and SP2, and with panel memory CP for panel mode, PD the panel
    /// data flag, FZ that the instruction field counts as zero, PEX that the
    /// next jump leaves, and PF what asks for the panel: from the right
    /// HLTFLG, PWRON, PNLTRP and BTSTRP.
    fn registers(&self) -> Vec<Register> {
        let mut all = vec![
            Register::new("PC", self.pc(), if self.chip.panel_memory { 16 } else { 15 }),
            Register::new("L", self.link as u8, 1),
            Register::new("AC", self.ac, 12),
            Register::new("MQ", self.mq, 12),
            Register::new("DF", self.dfld, 3),
            Register::new("IB", self.ib, 3),
            Register::new("SF", self.sf, 7),
            Register::new("ION", self.ion as u8, 1),
            Register::new("INH", self.inhibit as u8, 1),
            Register::new("UF", self.uf as u8, 1),
            Register::new("UT", self.user_trap as u8, 1),
            Register::new("GT", self.gtf as u8, 1),
            Register::new("SR", self.switches(), 12),
        ];
        if self.eae {
            all.push(Register::new("SC", self.sc, 5));
            all.push(Register::new("MB", self.mode_b as u8, 1));
        }
        if self.model == Model::Hd6120 {
            all.push(Register::new("SP1", self.chip.sp[0], 12));
            all.push(Register::new("SP2", self.chip.sp[1], 12));
        }
        if self.chip.panel_memory {
            all.push(Register::new("CP", self.chip.panel as u8, 1));
            all.push(Register::new("PD", self.chip.panel_data as u8, 1));
            all.push(Register::new("FZ", self.chip.force_zero as u8, 1));
            all.push(Register::new("PEX", self.chip.exiting as u8, 1));
            all.push(Register::new("PF", self.chip.requests, 4));
        }
        all
    }

    /// Setting PC is LOAD ADD: the field goes into the buffer too, so the
    /// machine runs where it was put. In panel mode with the field forced to
    /// zero, an address in panel field 0 leaves the fields, which are the
    /// main program's.
    fn set_register(&mut self, name: &str, value: u32) -> bool {
        let bit = value & 1 != 0;
        match name {
            "PC" => {
                let panel = self.chip.panel_memory && value & 0o100000 != 0;
                if panel && self.chip.force_zero && value >> 12 == self.pc() >> 12 {
                    self.pc = value as u16 & WORD;
                } else {
                    self.set_start(((value >> 12) & 7) as u8, (value & 0o7777) as u16);
                    (self.chip.panel, self.chip.force_zero) = (panel, false);
                }
            }
            "L" => self.link = bit,
            "AC" => self.ac = value as u16 & WORD,
            "MQ" => self.mq = value as u16 & WORD,
            "DF" => self.dfld = (value & 7) as u8,
            "IB" => self.ib = (value & 7) as u8,
            "SF" => self.sf = (value & 0o177) as u8,
            "ION" => self.ion = bit,
            "INH" => self.inhibit = bit,
            "UF" => {
                self.uf = bit;
                self.ub = bit;
            }
            "UT" => self.user_trap = bit,
            "GT" => self.gtf = bit,
            "SR" => self.set_switches(value as u16),
            "SC" if self.eae => self.sc = (value & 0o37) as u8,
            "MB" if self.eae => self.mode_b = bit,
            "SP1" if self.model == Model::Hd6120 => self.chip.sp[0] = value as u16 & WORD,
            "SP2" if self.model == Model::Hd6120 => self.chip.sp[1] = value as u16 & WORD,
            "CP" if self.chip.panel_memory => self.chip.panel = bit,
            "PD" if self.chip.panel_memory => self.chip.panel_data = bit,
            "FZ" if self.chip.panel_memory => self.chip.force_zero = bit,
            "PEX" if self.chip.panel_memory => self.chip.exiting = bit,
            "PF" if self.chip.panel_memory => self.chip.requests = (value & 0o17) as u8,
            _ => return false,
        }
        // a halted machine's lamps show what was set
        self.shown = false;
        self.publish_panel();
        true
    }

    /// The panels' keys that reach into the machine, each only on a halted
    /// one: the 8/I's LOAD ADD takes the switch register into the program
    /// counter and the field switches into the fields, which on the 8/E are
    /// ADDR LOAD and, off the switch register, EXTD ADDR LOAD; EXAM shows the word at the
    /// program counter and DEP puts the switch register there, each
    /// stepping the program counter on and leaving the memory address and
    /// buffer lamps on what it showed. All of them clear the major state.
    fn panel_command(&mut self, bus: &mut dyn Bus, cmd: &PanelCommand) {
        let Some(tap) = &self.panel else { return };
        if !tap.panel.halted() {
            return;
        }
        let (switches, fields) = (tap.panel.switches(), tap.panel.field_switches());
        match cmd {
            PanelCommand::LoadAddress => {
                self.pc = switches & WORD;
                self.ifld = (fields & 7) as u8;
                self.ib = self.ifld;
                self.dfld = (fields >> 3 & 7) as u8;
            }
            PanelCommand::AddrLoad => self.pc = switches & WORD,
            PanelCommand::ExtdAddrLoad => {
                self.ifld = (switches >> 3 & 7) as u8;
                self.ib = self.ifld;
                self.dfld = (switches & 7) as u8;
            }
            PanelCommand::Display => {
                self.ma = self.pc;
                self.mb = self.read(bus, self.code_field(), self.pc);
                self.pc = (self.pc + 1) & WORD;
            }
            PanelCommand::Enter => {
                self.write(bus, self.code_field(), self.pc, switches);
                self.ma = self.pc;
                self.mb = switches;
                self.pc = (self.pc + 1) & WORD;
            }
            _ => return,
        }
        self.mf = self.ifld;
        self.state = 0;
        self.shown = matches!(cmd, PanelCommand::Display | PanelCommand::Enter);
        self.publish_panel();
    }

    /// Word-addressed, each word two bus bytes high first, and octal as
    /// everything written about the machine is.
    fn addressing(&self) -> Addressing {
        Addressing { endian: Endian::Big, unit_bytes: 2, radix: Radix::Octal }
    }

    fn disassemble(&self, peek: &dyn Fn(u32) -> Option<u8>, addr: u32) -> Option<super::Disassembly> {
        super::pdp8_dis::disassemble(peek, addr, self.model == Model::Hd6120)
    }

    fn save_state(&self, w: &mut crate::snapshot::Writer) -> Result<(), String> {
        let Cpu8 {
            // a setting of the machine's, whose token is in the snapshot's name
            model: _configured,
            eae,
            ac,
            link,
            mq,
            pc,
            ifld,
            dfld,
            ib,
            uf,
            ub,
            sf,
            ion,
            ion_delay,
            inhibit,
            user_trap,
            gtf,
            sc,
            mode_b,
            chip,
            sr,
            cycles,
            panel: _session,
            ir: _lamps,
            mf: _lamps_field,
            ma: _lamps_address,
            mb: _lamps_data,
            state: _lamps_state,
            irq: _lamps_request,
            shown: _lamps_latch,
        } = self;
        for v in [ac, mq, pc, sr] {
            w.u16(*v);
        }
        for v in [ifld, dfld, ib, sf] {
            w.u8(*v);
        }
        for v in [link, uf, ub, ion, ion_delay, inhibit, user_trap, gtf] {
            w.bool(*v);
        }
        w.u32(*cycles);
        // the element's, on a machine that has it: `eae` is in the
        // snapshot's name too
        if *eae {
            w.u8(*sc);
            w.bool(*mode_b);
        }
        if self.model == Model::Hd6120 {
            chip.save(w);
        }
        Ok(())
    }

    fn load_state(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        for v in [&mut self.ac, &mut self.mq, &mut self.pc, &mut self.sr] {
            *v = r.u16()?;
        }
        for v in [&mut self.ifld, &mut self.dfld, &mut self.ib, &mut self.sf] {
            *v = r.u8()?;
        }
        for v in [
            &mut self.link,
            &mut self.uf,
            &mut self.ub,
            &mut self.ion,
            &mut self.ion_delay,
            &mut self.inhibit,
            &mut self.user_trap,
            &mut self.gtf,
        ] {
            *v = r.bool()?;
        }
        self.cycles = r.u32()?;
        if self.eae {
            self.sc = r.u8()? & 0o37;
            self.mode_b = r.bool()?;
        }
        if self.model == Model::Hd6120 {
            self.chip.load(r)?;
        }
        self.state = 0;
        self.shown = false;
        self.publish_panel();
        Ok(())
    }

    fn dump(&self) {
        println!(
            "PC {:05o} L {} AC {:04o} MQ {:04o} DF {:o} IB {:o} SF {:03o} ION {}",
            self.pc(), self.link as u8, self.ac, self.mq, self.dfld, self.ib, self.sf, self.ion as u8
        );
    }

    /// Octal, as the machine is read; never the instruction, which would be
    /// a memory read an untraced run does not make.
    fn trace_line(&self, out: &mut dyn Write) -> std::io::Result<()> {
        let digits = if self.chip.panel_memory { 6 } else { 5 };
        writeln!(
            out,
            "PC={:0digits$o} L={} AC={:04o} MQ={:04o} DF={:o}",
            self.pc(), self.link as u8, self.ac, self.mq, self.dfld
        )
    }
}

/// A PDP-8 with nothing on its bus but 32K of core and a 6120's panel memory, for the core's own
/// tests and the MAINDEC harness: an IOT is recorded, a `KSF`-style skip is
/// whatever `skip_on` says, and the request line is `irq`.
#[cfg(test)]
pub(crate) mod testbus {
    use crate::bus::{Bus, IntStatus};

    pub struct Core8 {
        pub words: Vec<u16>,
        /// Every IOT that reached the bus, with the accumulator it came with.
        pub iots: Vec<(u16, u16)>,
        /// The field the last came with.
        pub iot_field: u8,
        pub irq: bool,
        /// A 6120's panel request line.
        pub cpreq: bool,
    }

    impl Core8 {
        pub fn new() -> Self {
            Core8 { words: vec![0; 0o200000], iots: Vec::new(), iot_field: 0, irq: false, cpreq: false }
        }
    }

    impl Bus for Core8 {
        fn read8(&mut self, addr: u32) -> u8 {
            let w = self.words[(addr as usize / 2) & 0o177777];
            if addr & 1 == 0 {
                (w >> 8) as u8
            } else {
                w as u8
            }
        }
        fn write8(&mut self, addr: u32, val: u8) {
            let w = &mut self.words[(addr as usize / 2) & 0o177777];
            *w = if addr & 1 == 0 { (*w & 0xff) | ((val as u16) << 8) } else { (*w & 0xff00) | val as u16 };
        }
        fn peek8(&self, addr: u32) -> Option<u8> {
            let w = self.words[(addr as usize / 2) & 0o177777];
            Some(if addr & 1 == 0 { (w >> 8) as u8 } else { w as u8 })
        }
        fn poll_interrupts(&mut self, _elapsed: u32) -> IntStatus {
            IntStatus { irq: self.irq, nmi: self.cpreq, ..IntStatus::NONE }
        }
        fn pdp8_iot(&mut self, instruction: u16, ac: u16, field: u8) -> (u16, bool) {
            self.iots.push((instruction, ac));
            self.iot_field = field;
            (ac, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testbus::Core8;
    use super::*;

    /// A machine with `prog` at 0200 in field 0, ready to run there.
    fn boot(prog: &[u16]) -> (Cpu8, Core8) {
        let mut bus = Core8::new();
        bus.words[0o200..0o200 + prog.len()].copy_from_slice(prog);
        let mut cpu = Cpu8::new();
        cpu.set_start(0, 0o200);
        (cpu, bus)
    }

    fn run(cpu: &mut Cpu8, bus: &mut Core8, steps: usize) -> StepResult {
        let mut last = StepResult::Ok;
        for _ in 0..steps {
            last = cpu.step(bus);
        }
        last
    }

    #[test]
    fn registers_match_the_trace_line() {
        let (mut cpu, _) = boot(&[]);
        cpu.set_start(3, 0o1234);
        cpu.link = true;
        cpu.ac = 0o7001;
        cpu.mq = 0o0020;
        cpu.dfld = 5;
        let mut line = Vec::new();
        cpu.trace_line(&mut line).unwrap();
        assert_eq!(String::from_utf8(line).unwrap(), "PC=31234 L=1 AC=7001 MQ=0020 DF=5\n");
        let shown: Vec<String> =
            cpu.registers().iter().take(5).map(|r| format!("{}={}", r.name, r.text(Radix::Octal))).collect();
        assert_eq!(shown.join(" "), "PC=31234 L=1 AC=7001 MQ=0020 DF=5");
    }

    #[test]
    fn every_register_round_trips() {
        let (mut cpu, _) = boot(&[]);
        for r in cpu.registers() {
            let all = (1u32 << r.bits) - 1;
            assert!(cpu.set_register(r.name, all), "{}", r.name);
            let back = cpu.registers().into_iter().find(|x| x.name == r.name).unwrap();
            assert_eq!(back.value, all, "{}", r.name);
        }
        assert!(!cpu.set_register("XX", 0));
        // PC carries the field into the buffer, so the machine runs there
        cpu.set_register("PC", 0o20200);
        assert_eq!((cpu.ifld, cpu.ib, cpu.pc), (2, 2, 0o200));
    }

    #[test]
    fn and_tad_isz_dca() {
        // 0200: TAD 0210; AND 0211; DCA 0212; ISZ 0213; ISZ 0214; HLT
        let (mut cpu, mut bus) = boot(&[0o1210, 0o0211, 0o3212, 0o2213, 0o2214, 0o7402, 0, 0]);
        bus.words[0o210..0o215].copy_from_slice(&[0o7654, 0o0770, 0, 0o7777, 0o0005]);
        run(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.ac, 0o0650);
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ac, bus.words[0o212]), (0, 0o0650));
        // an ISZ that reaches zero skips: the next ISZ is passed over
        assert_eq!(run(&mut cpu, &mut bus, 2), StepResult::Halted);
        assert_eq!((bus.words[0o213], bus.words[0o214]), (0, 0o0005));
        assert_eq!(cpu.pc, 0o206, "the PC is past the HLT");
    }

    /// A carry out of the accumulator complements the link; it does not
    /// set it.
    #[test]
    fn a_carry_complements_the_link() {
        let (mut cpu, mut bus) = boot(&[0o1205, 0o1205, 0o1206, 0o1206, 0o7402, 0o4000, 0o7777]);
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.link, cpu.ac), (true, 0));
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ac), (true, 0o7777), "no carry leaves it");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ac), (false, 0o7776), "a second carry clears it");
    }

    /// An address is in page 0 or in the instruction's own page, and
    /// indirect through 10 to 17 increments the pointer first.
    #[test]
    fn paging_indirection_and_autoindex() {
        let (mut cpu, mut bus) = boot(&[0o1020, 0o1620, 0o1410, 0o1410, 0o1611, 0o7402]);
        bus.words[0o020] = 0o0300; // page 0, direct
        bus.words[0o220] = 0o0400; // current page: a pointer for TAD I 0220
        bus.words[0o400] = 0o0003;
        bus.words[0o010] = 0o0477; // an autoindex register
        bus.words[0o500] = 0o0010;
        bus.words[0o501] = 0o0020;
        bus.words[0o211] = 0o0500; // 0211 is not one: no increment
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o0300);
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o0303);
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.ac, bus.words[0o010]), (0o0333, 0o0501), "0500 then 0501");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ac, bus.words[0o211]), (0o0343, 0o0500));
    }

    #[test]
    fn jms_stores_its_return_and_jmp_i_comes_back() {
        // 0200: JMS 0220; HLT ... 0220: 0; IAC; JMP I 0220
        let (mut cpu, mut bus) = boot(&[0o4220, 0o7402]);
        bus.words[0o221] = 0o7001;
        bus.words[0o222] = 0o5620;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((bus.words[0o220], cpu.pc), (0o0201, 0o221));
        assert_eq!(run(&mut cpu, &mut bus, 3), StepResult::Halted);
        assert_eq!(cpu.ac, 1);
    }

    /// Group 1 does its parts in order: clear, complement, increment,
    /// rotate.
    #[test]
    fn operate_group_1_goes_in_order() {
        // CLA CLL CMA IAC is zero with the link set; CLA CLL CML IAC RAL is 3
        let (mut cpu, mut bus) = boot(&[0o7341, 0o7325, 0o7002, 0o7012, 0o7006, 0o7000]);
        cpu.ac = 0o1234;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ac), (true, 0));
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ac), (false, 3), "STL IAC RAL: the link rotates into bit 11");
        cpu.ac = 0o1234;
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o3412, "BSW");
        cpu.ac = 0o0003;
        cpu.link = false;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ac), (true, 0o4000), "RTR");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ac), (false, 0o0003), "RTL");
    }

    /// The two rotates at once shift nothing and leave the accumulator
    /// ANDed with the instruction; with the "twice" bit, the instruction's
    /// address.
    #[test]
    fn both_rotates_at_once_do_the_8es_thing() {
        let (mut cpu, mut bus) = boot(&[0o7014, 0o7016]);
        cpu.ac = 0o7777;
        cpu.link = true;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ac), (true, 0o7014));
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ac), (true, 0o0216), "page 0200, low bits 016");
    }

    /// The 8/I shifts for a rotate bit and for nothing else, and with both
    /// ANDs what each would have made, the link with the rest.
    #[test]
    fn the_8i_has_no_bsw_and_ands_both_rotates() {
        for (ir, link, ac, result) in [
            (0o7002u16, true, 0o1234u16, (true, 0o1234u16)),
            (0o7003, false, 0o1234, (false, 0o1235)), // IAC all the same
            (0o7004, true, 0o3002, (false, 0o6005)),  // RAL
            (0o7012, false, 0o0003, (true, 0o4000)),  // RTR
            // left 0 6005, right 0 5401
            (0o7014, true, 0o3002, (false, 0o4001)),
            // twice left 1 4012, twice right 1 2600
            (0o7016, true, 0o3002, (true, 0)),
            (0o7016, true, 0o7777, (true, 0o7777)),
            // IAC, then the rotate
            (0o7325, false, 0, (false, 3)),
        ] {
            let (mut cpu, mut bus) = boot(&[ir]);
            cpu.model = Model::Pdp8i;
            cpu.link = link;
            cpu.ac = ac;
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.link, cpu.ac), result, "{ir:o} with AC {ac:o} L {link}");
        }
    }

    /// The MQ register is the arithmetic element's on the 8/I, which has
    /// none here: the group is no operation but for its CLA.
    #[test]
    fn the_8i_has_no_mq_register() {
        for (ir, ac) in [(0o7421u16, 0o1234u16), (0o7501, 0o1234), (0o7521, 0o1234), (0o7601, 0), (0o7621, 0), (0o7701, 0)] {
            let (mut cpu, mut bus) = boot(&[ir]);
            cpu.model = Model::Pdp8i;
            (cpu.ac, cpu.mq) = (0o1234, 0o0777);
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.ac, cpu.mq, cpu.pc), (ac, 0o0777, 0o201), "{ir:o}");
        }
    }

    /// Of the processor's IOTs the 8/I has ION and IOF: the 8/E's others
    /// neither skip, nor touch the accumulator, nor reach the devices.
    #[test]
    fn the_8i_has_only_ion_and_iof() {
        for (ir, before, after) in [
            (0o6000u16, true, true), // SKON on an 8/E, which would skip and turn it off
            (0o6001, false, true),
            (0o6002, true, false),
            (0o6003, false, true),
            (0o6004, true, true),
            (0o6005, false, true),
            (0o6006, true, false),
            (0o6007, false, true),
        ] {
            let (mut cpu, mut bus) = boot(&[ir]);
            cpu.model = Model::Pdp8i;
            (cpu.ac, cpu.link, cpu.gtf, cpu.ion) = (0o1234, true, true, before);
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.ac, cpu.link, cpu.pc), (0o1234, true, 0o201), "{ir:o}");
            assert_eq!(cpu.ion, after, "{ir:o}");
            assert!(bus.iots.is_empty(), "{ir:o}");
        }
        // and the enable still waits for the instruction after it
        let (mut cpu, mut bus) = boot(&[0o6001, 0o7000, 0o7000]);
        cpu.model = Model::Pdp8i;
        bus.irq = true;
        run(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.pc, 0o202);
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, bus.words[0]), (1, 0o202));
    }

    /// Group 2's skips are ORed, and bit 8 reverses the sense of them all.
    #[test]
    fn operate_group_2_skips() {
        for (ir, ac, link, skips) in [
            (0o7500u16, 0o4000u16, false, true), // SMA
            (0o7500, 0o3777, false, false),
            (0o7440, 0, false, true), // SZA
            (0o7420, 0, true, true),  // SNL
            (0o7510, 0o3777, false, true), // SPA
            (0o7450, 1, false, true), // SNA
            (0o7430, 0, false, true), // SZL
            (0o7410, 0, false, true), // SKP
            (0o7400, 0, false, false),
            (0o7540, 1, false, false), // SMA SZA: neither
            (0o7550, 1, false, true),  // SPA SNA: both
            (0o7550, 0, false, false),
        ] {
            let (mut cpu, mut bus) = boot(&[ir]);
            cpu.ac = ac;
            cpu.link = link;
            run(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.pc == 0o202, skips, "{ir:o} with AC {ac:o} L {link}");
        }
        // the skip is decided before CLA clears, and OSR ORs the switches in
        let (mut cpu, mut bus) = boot(&[0o7640, 0, 0o7604]);
        cpu.set_switches(0o1234);
        cpu.ac = 0;
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.pc, cpu.ac), (0o203, 0o1234), "SZA CLA skipped; LAS loaded the switches");
    }

    #[test]
    fn the_mq_register_loads_ors_and_swaps() {
        let (mut cpu, mut bus) = boot(&[0o7421, 0o7501, 0o7521, 0o7621, 0o7701]);
        cpu.ac = 0o1234;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ac, cpu.mq), (0, 0o1234), "MQL");
        cpu.ac = 0o4000;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ac, cpu.mq), (0o5234, 0o1234), "MQA");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ac, cpu.mq), (0o1234, 0o5234), "SWP");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ac, cpu.mq), (0, 0), "CAM");
        cpu.mq = 0o0777;
        cpu.ac = 0o7000;
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o0777, "ACL: CLA MQA");
    }

    /// An interrupt is a JMS 0 in field 0 with interrupts off and the
    /// fields saved; ION waits one instruction, so the return it is
    /// followed by is made first.
    #[test]
    fn an_interrupt_waits_for_the_instruction_after_ion() {
        // 0200: ION; NOP; NOP; HLT, with the request line up throughout
        let (mut cpu, mut bus) = boot(&[0o6001, 0o7000, 0o7000, 0o7402]);
        bus.words[1] = 0o7402;
        bus.irq = true;
        cpu.dfld = 3;
        run(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.pc, 0o202, "the NOP after ION ran");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, bus.words[0], cpu.ion, cpu.dfld, cpu.sf), (1, 0o202, false, 0, 0o003));
        assert_eq!(run(&mut cpu, &mut bus, 1), StepResult::Halted, "and the handler at 1 runs");
    }

    /// CIF's field waits for the next JMP or JMS, and no interrupt comes
    /// between the two.
    #[test]
    fn cif_holds_interrupts_until_the_jump_takes_the_field() {
        // 0200: ION; CIF 20; NOP; JMP 0300, to field 2
        let (mut cpu, mut bus) = boot(&[0o6001, 0o6222, 0o7000, 0o5300]);
        bus.words[0o20300] = 0o7000;
        run(&mut cpu, &mut bus, 2);
        bus.irq = true;
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.ifld, cpu.pc, cpu.ion), (2, 0o300, true), "the jump was made, uninterrupted");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ifld, cpu.pc, cpu.sf, bus.words[0]), (0, 1, 0o020, 0o300), "and then the interrupt");
    }

    /// CDF moves indirect operands to another field; direct ones stay in
    /// the instruction's.
    #[test]
    fn the_data_field_is_where_indirect_operands_are() {
        // 0200: CDF 30; TAD I 0210; TAD 0211; RDF; HLT
        let (mut cpu, mut bus) = boot(&[0o6231, 0o1610, 0o1211, 0o6214, 0o7402]);
        bus.words[0o210] = 0o0400;
        bus.words[0o211] = 0o0001;
        bus.words[0o30400] = 0o0100;
        bus.words[0o00400] = 0o7777;
        run(&mut cpu, &mut bus, 3);
        assert_eq!(cpu.ac, 0o0101);
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o0131, "RDF ORs the data field into bits 6-8");
    }

    /// GTF reads the flags and RTF puts them back, interrupts on once the
    /// returning jump is made.
    #[test]
    fn gtf_and_rtf_carry_the_flags() {
        let (mut cpu, mut bus) = boot(&[0o6004, 0o6005, 0o5203, 0o7402]);
        cpu.link = true;
        cpu.ion = true;
        cpu.sf = 0o123;
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o4000 | 0o200 | 0o123);
        cpu.ac = 0o4000 | 0o052;
        cpu.ion = false;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.ib, cpu.dfld, cpu.ion, cpu.inhibit), (true, 5, 2, true, true));
        bus.words[0o50203] = 0o7402;
        assert_eq!(run(&mut cpu, &mut bus, 2), StepResult::Halted);
        assert_eq!((cpu.ifld, cpu.inhibit), (5, false));
    }

    /// SKON, SRQ and SGT skip on what they name, SKON turning interrupts
    /// off as it looks.
    #[test]
    fn the_processors_skips() {
        for on in [false, true] {
            let to = if on { 0o202 } else { 0o201 };
            let (mut cpu, mut bus) = boot(&[0o6000]);
            cpu.ion = on;
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.pc, cpu.ion), (to, false), "SKON");

            let (mut cpu, mut bus) = boot(&[0o6003]);
            bus.irq = on;
            run(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.pc, to, "SRQ, with interrupts off");

            let (mut cpu, mut bus) = boot(&[0o6006]);
            cpu.gtf = on;
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.pc, cpu.gtf), (to, on), "SGT");
        }
    }

    /// RDF, RIF and RIB OR a field or the save field into the accumulator.
    #[test]
    fn the_field_reads_or_into_the_accumulator() {
        for (iot, want) in [(0o6214, 0o4050), (0o6224, 0o4030), (0o6234, 0o4126)] {
            let mut bus = Core8::new();
            bus.words[0o30200] = iot;
            let mut cpu = Cpu8::new();
            cpu.set_start(3, 0o200);
            (cpu.ac, cpu.dfld, cpu.sf) = (0o4000, 5, 0o126);
            run(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.ac, want, "{iot:o}");
        }
    }

    /// RMF puts the save field back: the data field at once, the
    /// instruction field and user mode at the next jump, with interrupts
    /// held off until then.
    #[test]
    fn rmf_restores_the_fields_at_the_next_jump() {
        let (mut cpu, mut bus) = boot(&[0o6244, 0o5300]); // RMF; JMP 0300
        cpu.sf = 0o126;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.dfld, cpu.ifld, cpu.uf, cpu.inhibit), (6, 0, false, true));
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ifld, cpu.pc, cpu.uf, cpu.inhibit), (2, 0o300, true, false));
    }

    /// SINT skips on the time-share control's request, which CINT clears.
    #[test]
    fn sint_skips_until_cint() {
        let (mut cpu, mut bus) = boot(&[0o6254, 0, 0o6204, 0o6254]);
        cpu.user_trap = true;
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.pc, 0o202);
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.pc, cpu.user_trap), (0o204, false));
    }

    /// CAF clears the processor and goes on to the bus, and so does the
    /// operator's START; other devices' IOTs go to the bus with the
    /// accumulator.
    #[test]
    fn caf_and_device_iots_reach_the_bus() {
        let (mut cpu, mut bus) = boot(&[0o6046, 0o6007, 0o7402]);
        cpu.ac = 0o0301;
        cpu.link = true;
        run(&mut cpu, &mut bus, 2);
        assert_eq!(bus.iots, [(0o6046, 0o0301), (CAF, 0)]);
        assert_eq!((cpu.ac, cpu.link), (0, false));
        cpu.reset(&mut bus);
        assert_eq!(bus.iots.last(), Some(&(CAF, 0)));
    }

    /// In user mode an IOT, a HLT and an OSR are not done: the time-share
    /// control asks for an interrupt instead.
    #[test]
    fn user_mode_traps_iots_and_halts() {
        // 0200: SUF; JMP 0202; TLS; HLT; SINT; ...
        let (mut cpu, mut bus) = boot(&[0o6274, 0o5202, 0o6046, 0o7402, 0o7000]);
        run(&mut cpu, &mut bus, 2);
        assert!(cpu.uf, "the jump took user mode");
        run(&mut cpu, &mut bus, 1);
        assert!(cpu.user_trap && bus.iots.is_empty(), "the IOT trapped and did not reach the bus");
        cpu.user_trap = false;
        assert_eq!(run(&mut cpu, &mut bus, 1), StepResult::Ok, "and the HLT did not halt");
        assert!(cpu.user_trap);
    }

    /// A jump to itself is the end only with interrupts off.
    #[test]
    fn a_jump_to_itself_is_dead_only_with_interrupts_off() {
        let (mut cpu, mut bus) = boot(&[0o5200]);
        assert_eq!(run(&mut cpu, &mut bus, 1), StepResult::InfiniteLoop);
        let (mut cpu, mut bus) = boot(&[0o6001, 0o5201]);
        assert_eq!(run(&mut cpu, &mut bus, 3), StepResult::Ok);
    }

    /// DEC's times: 1.2 us for an operate or a direct jump, 2.6 for a
    /// memory reference, 3.8 indirect and 4.0 through an autoindex register.
    #[test]
    fn instructions_take_decs_times() {
        for (ir, cycles) in [
            (0o7000u16, 12u32),
            (0o5201, 12),
            (0o5601, 24),
            (0o5410, 26),
            (0o1205, 26),
            (0o1605, 38),
            (0o1410, 40),
            (0o4205, 26),
            (0o6046, 26),
        ] {
            let (mut cpu, mut bus) = boot(&[ir]);
            cpu.ion = true; // so a jump to itself is not the end
            run(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.last_step_cycles(), cycles, "{ir:o}");
        }
    }

    /// The 8/I's, off its instruction list: 1.5 us a cycle whichever it is,
    /// one cycle for the processor's and the memory extension's IOTs and
    /// 4.25 us, near enough, for a device's.
    #[test]
    fn the_8i_takes_its_own_times() {
        for (ir, cycles) in [
            (0o7000u16, 15u32),
            (0o7402, 15),
            (0o5201, 15),
            (0o5601, 30),
            (0o5410, 30),
            (0o1205, 30),
            (0o1605, 45),
            (0o1410, 45),
            (0o4205, 30),
            (0o6001, 15),
            (0o6211, 15),
            (0o6046, 43),
        ] {
            let (mut cpu, mut bus) = boot(&[ir]);
            cpu.model = Model::Pdp8i;
            cpu.ion = true; // so a jump to itself is not the end
            run(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.last_step_cycles(), cycles, "{ir:o}");
        }
        let (mut cpu, mut bus) = boot(&[0]);
        cpu.model = Model::Pdp8i;
        (cpu.ion, bus.irq) = (true, true);
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.last_step_cycles()), (1, 15), "the interrupt's JMS");
    }

    /// With a panel, each memory cycle charges the lamps: its address and
    /// word, the registers, the instruction and the major state.
    #[test]
    fn a_panel_sees_each_memory_cycle() {
        // 0200: TAD I 0010; JMP 0200 -- fetch, defer, execute, fetch
        let (mut cpu, mut bus) = boot(&[0o1410, 0o5200]);
        bus.words[0o010] = 0o0277;
        bus.words[0o300..0o400].fill(1);
        cpu.ion = true; // nothing requests; the jump back is not the end
        let panel = Pdp8Panel::new();
        cpu.attach_panel(panel.clone());
        run(&mut cpu, &mut bus, 2 * 64);
        // 256 cycles, which is a flush: half fetches, a quarter each of
        // defers and executes
        let lamp = |row: usize, weight: u16| panel.snapshot(row).bits[weight.leading_zeros() as usize];
        assert_eq!(panel.snapshot(PDP8_STATE).cycles, 256);
        assert_eq!(
            [state::FETCH, state::DEFER, state::EXECUTE, state::ION, state::PAUSE].map(|w| lamp(PDP8_STATE, w)),
            [128, 64, 64, 256, 0]
        );
        // TAD is lit for its three cycles and JMP for its one
        assert_eq!([0o200, 0o100, 0o004].map(|w| lamp(PDP8_INST, w)), [0, 192, 64]);
        // the address's 0200 bit is up for the two fetches and the operand
        // at 0300, its 0100 bit for the operand alone
        assert_eq!([0o200, 0o100].map(|w| lamp(PDP8_MA, w)), [192, 64]);
        // the program counter never leaves 0200 and 0201
        assert_eq!([0o200, 0o002].map(|w| lamp(PDP8_PC, w)), [256, 0]);
        // the accumulator's lamps move with what the program adds
        assert!(panel.snapshot(PDP8_LAC).bits.iter().any(|n| *n != 0));
        // halted: the registers, the next instruction in the program
        // counter, and the cycle that was last, the JMP's fetch
        let rows = [PDP8_PC, PDP8_MA, PDP8_MB, PDP8_LAC, PDP8_INST, PDP8_STATE].map(|row| panel.stopped(row));
        assert_eq!(rows, [0o200, 0o201, 0o5200, cpu.ac, 0o004, state::READ | state::FETCH | state::ION]);
    }

    /// The rows only the 8/E's console has: the address with its field, the
    /// state with the instruction register, the status; and its two loads
    /// off the switch register.
    #[test]
    fn the_8es_console_has_rows_and_loads_of_its_own() {
        use crate::console::RunLamp;
        // field 1, 0200: TAD I 0010; JMP 0200, the operand in field 2
        let (mut cpu, mut bus) = boot(&[]);
        bus.words[0o10200] = 0o1410;
        bus.words[0o10201] = 0o5200;
        bus.words[0o10010] = 0o0277;
        cpu.set_start(1, 0o200);
        cpu.dfld = 2;
        cpu.ion = true;
        let panel = Pdp8Panel::new();
        cpu.attach_panel(panel.clone());
        run(&mut cpu, &mut bus, 2 * 64);
        let lamp = |row: usize, weight: u16| panel.snapshot(row).bits[weight.leading_zeros() as usize];
        // F, D, E, the instruction register's three and MDIR
        let state = [0o4000, 0o2000, 0o1000, 0o400, 0o200, 0o100, 0o040].map(|w| lamp(PDP8E_STATE, w));
        assert_eq!(state, [128, 64, 64, 64, 0, 256, 256]);
        assert_eq!([0o10000, 0o20000].map(|w| lamp(PDP8E_MA, w)), [192, 64], "the operand is in field 2");
        assert_eq!([0o200, 0o010, 0o002].map(|w| lamp(PDP8E_STATUS, w)), [256, 256, 256], "ION, IF 1, DF 2");
        // halted: the next instruction's address and no major state
        assert_eq!((panel.stopped(PDP8E_MA), panel.stopped(PDP8E_STATE)), (0o10200, 0o500));
        panel.set_halted(true);
        panel.set_switches(0o0035);
        cpu.panel_command(&mut bus, &PanelCommand::AddrLoad);
        cpu.panel_command(&mut bus, &PanelCommand::ExtdAddrLoad);
        assert_eq!((cpu.pc, cpu.ifld, cpu.ib, cpu.dfld, panel.stopped(PDP8E_MA)), (0o35, 3, 3, 5, 0o30035));
        // EXAM leaves the address it showed, and a step moves it on
        cpu.panel_command(&mut bus, &PanelCommand::Display);
        assert_eq!((cpu.pc, panel.stopped(PDP8E_MA)), (0o36, 0o30035));
        run(&mut cpu, &mut bus, 1);
        assert_eq!(panel.stopped(PDP8E_MA), 0o30037);
    }

    /// A device's IOT holds its fetch cycle in PAUSE, half its time, and a
    /// halted machine is not in one; an interrupt is a JMS.
    #[test]
    fn an_iot_lights_pause_and_an_interrupt_jms() {
        let (mut cpu, mut bus) = boot(&[0o6046, 0o5200]);
        cpu.ion = true;
        let panel = Pdp8Panel::new();
        cpu.attach_panel(panel.clone());
        run(&mut cpu, &mut bus, 2 * 128);
        let pause = panel.snapshot(PDP8_STATE);
        assert_eq!((pause.bits[15], pause.cycles), (85, 256), "one cycle in three");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((panel.stopped(PDP8_STATE), panel.stopped(PDP8_INST)), (state::READ | state::FETCH | state::ION, 0o002));
        cpu.enter_interrupt(&mut bus);
        cpu.publish_panel();
        assert_eq!((panel.stopped(PDP8_STATE), panel.stopped(PDP8_INST)), (state::EXECUTE, 0o010));
    }

    /// The panel's keys act on a halted machine and not on a running one,
    /// and its toggles are the switch register.
    #[test]
    fn the_panels_keys_load_examine_and_deposit() {
        use crate::console::RunLamp;
        let (mut cpu, mut bus) = boot(&[0o7604, 0o7402, 0o1234]);
        let panel = Pdp8Panel::new();
        cpu.attach_panel(panel.clone());
        panel.set_switches(0o0202);
        cpu.panel_command(&mut bus, &PanelCommand::LoadAddress);
        assert_eq!(cpu.pc, 0o200, "a running machine's keys do nothing");
        panel.set_halted(true);
        cpu.panel_command(&mut bus, &PanelCommand::LoadAddress);
        let shown = || [PDP8_PC, PDP8_MA, PDP8_MB].map(|row| panel.stopped(row));
        assert_eq!(shown()[0], 0o202);
        // EXAM shows the word there and steps on; the lamps stay on it
        cpu.panel_command(&mut bus, &PanelCommand::Display);
        assert_eq!(shown(), [0o203, 0o202, 0o1234]);
        // DEP puts the switches at the program counter
        panel.set_switches(0o7001);
        cpu.panel_command(&mut bus, &PanelCommand::Enter);
        assert_eq!((bus.words[0o203], shown()), (0o7001, [0o204, 0o203, 0o7001]));
        // the field switches go with LOAD ADD: data field 5, instruction
        // field 3
        for n in [5, 3, 1, 0] {
            panel.toggle_field_switch(n);
        }
        panel.set_switches(0o0035);
        cpu.panel_command(&mut bus, &PanelCommand::LoadAddress);
        assert_eq!((cpu.pc, cpu.ifld, cpu.ib, cpu.dfld, panel.stopped(PDP8_FIELDS)), (0o35, 3, 3, 5, 0o53));
        // OSR reads the toggles, and SR set by name moves them
        cpu.set_start(0, 0o200);
        assert_eq!(run(&mut cpu, &mut bus, 2), StepResult::Halted);
        assert_eq!(cpu.ac, 0o0035, "CLA OSR");
        assert!(cpu.set_register("SR", 0o7777));
        assert_eq!(panel.switches(), 0o7777);
        // START's clearing is the core's reset: the accumulator and link go
        cpu.link = true;
        cpu.reset(&mut bus);
        assert_eq!((cpu.ac, cpu.link), (0, false));
    }

    /// A machine with the arithmetic element, in mode B if asked.
    fn boot_eae(prog: &[u16], mode_b: bool) -> (Cpu8, Core8) {
        let (mut cpu, bus) = boot(prog);
        cpu.eae = true;
        cpu.mode_b = mode_b;
        (cpu, bus)
    }

    /// (L, AC, MQ) in, one instruction, (L, AC, MQ, SC, GT) out, and how far
    /// the program counter went.
    fn eae(prog: &[u16], mode_b: bool, lac: (bool, u16, u16)) -> ((bool, u16, u16, u8, bool), u16) {
        let (mut cpu, mut bus) = boot_eae(prog, mode_b);
        bus.words[0o300] = 0o0003;
        bus.words[0o301] = 0o4000;
        (cpu.link, cpu.ac, cpu.mq) = lac;
        cpu.step(&mut bus);
        ((cpu.link, cpu.ac, cpu.mq, cpu.sc, cpu.gtf), cpu.pc - 0o200)
    }

    #[test]
    fn without_the_arithmetic_element_its_codes_do_nothing() {
        for ir in [0o7405, 0o7413, 0o7431 & !0o020, 0o7451] {
            let (mut cpu, mut bus) = boot(&[ir]);
            (cpu.ac, cpu.mq, cpu.link) = (5, 6, true);
            cpu.step(&mut bus);
            assert_eq!((cpu.ac, cpu.mq, cpu.link, cpu.pc, cpu.cycles), (5, 6, true, 0o201, 12), "{ir:04o}");
        }
    }

    #[test]
    fn multiply_and_divide() {
        // the accumulator is added in; the link goes
        assert_eq!(eae(&[0o7405, 0o7777], false, (true, 0o7777, 0o7777)), ((false, 0o7777, 0, 12, false), 2));
        // MQL MUY takes the multiplier from the accumulator
        assert_eq!(eae(&[0o7425, 0o0005], false, (false, 0o0007, 0o1234)), ((false, 0, 0o0043, 12, false), 2));
        // mode B's operand is the address of the number
        assert_eq!(eae(&[0o7405, 0o0300], true, (false, 0, 0o0005)), ((false, 0, 0o0017, 12, false), 2));
        assert_eq!(eae(&[0o7407, 0o0010], false, (true, 0o0001, 0o0003)), ((false, 3, 0o1000, 13, false), 2));
        // a quotient that will not fit: the link, one shift, and out
        assert_eq!(eae(&[0o7407, 0o0003], false, (false, 0o0003, 0o4001)), ((true, 3, 0o0003, 0, false), 2));
        assert_eq!(eae(&[0o7407, 0o0000], false, (false, 0, 0)), ((true, 0, 1, 0, false), 2));
    }

    #[test]
    fn shifts_are_one_more_than_the_count_in_mode_a_only() {
        assert_eq!(eae(&[0o7413, 0], false, (false, 0o4000, 0o4001)), ((true, 1, 2, 0, false), 2));
        assert_eq!(eae(&[0o7413, 0], true, (false, 0o4000, 0o4001)), ((false, 0o4000, 0o4001, 0o37, false), 2));
        // the longest leaves nothing, or all sign
        assert_eq!(eae(&[0o7413, 0o37], false, (true, 0o7777, 0o7777)), ((false, 0, 0, 0, false), 2));
        assert_eq!(eae(&[0o7415, 0o37], false, (false, 0o4000, 0)), ((true, 0o7777, 0o7777, 0, false), 2));
        // a right shift sets the link to what comes in
        assert_eq!(eae(&[0o7415, 2], true, (false, 0o4000, 0o0002)), ((true, 0o7000, 0, 0o37, true), 2));
        assert_eq!(eae(&[0o7417, 2], true, (true, 0o4000, 0o0002)), ((false, 0o1000, 0, 0o37, true), 2));
        // and mode A keeps no bit
        assert_eq!(eae(&[0o7417, 1], false, (true, 0o4000, 0o0002)), ((false, 0o1000, 0, 0, false), 2));
    }

    #[test]
    fn normalize_counts_its_shifts() {
        assert_eq!(eae(&[0o7411], false, (false, 0, 0o0001)), ((false, 0o2000, 0, 0o26, false), 1));
        // which ends with nothing below the first two bits, too
        assert_eq!(eae(&[0o7411], false, (true, 0o7777, 0o7777)), ((true, 0o6000, 0, 0o26, false), 1));
        // mode B makes the one number with no negative zero
        assert_eq!(eae(&[0o7411], false, (true, 0o4000, 0)), ((true, 0o4000, 0, 0, false), 1));
        assert_eq!(eae(&[0o7411], true, (true, 0o4000, 0)), ((true, 0, 0, 0, false), 1));
        // already so, or nothing to shift
        assert_eq!(eae(&[0o7411], false, (false, 0o2000, 0)), ((false, 0o2000, 0, 0, false), 1));
        assert_eq!(eae(&[0o7411], false, (false, 0o6000, 0)), ((false, 0o6000, 0, 0, false), 1));
        assert_eq!(eae(&[0o7411], false, (false, 0, 0)), ((false, 0, 0, 0, false), 1));
    }

    #[test]
    fn the_step_counter_loads_and_reads() {
        // SCL complements the word after; ACS takes the accumulator
        assert_eq!(eae(&[0o7403, 0o0005], false, (false, 7, 0)), ((false, 7, 0, 0o32, false), 2));
        assert_eq!(eae(&[0o7403, 0o0005], true, (false, 0o1234, 0)), ((false, 0, 0, 0o34, false), 1));
        for mode_b in [false, true] {
            let (mut cpu, mut bus) = boot_eae(&[0o7641], mode_b);
            (cpu.sc, cpu.ac) = (0o25, 0o7700);
            cpu.step(&mut bus);
            assert_eq!(cpu.ac, 0o25, "CLA SCA");
        }
        // mode A's SCA goes with another code, and is done first
        let (mut cpu, mut bus) = boot_eae(&[0o7443, 0o0000], false);
        (cpu.sc, cpu.ac) = (0o25, 0o0100);
        cpu.step(&mut bus);
        assert_eq!((cpu.ac, cpu.sc, cpu.pc), (0o125, 0o37, 0o202));
    }

    #[test]
    fn mode_b_works_on_pairs() {
        // DAD, the low half at the lower address: 0300 has 4000 0003
        assert_eq!(eae(&[0o7443, 0o0300], true, (false, 0o4000, 0o7776)), ((true, 1, 1, 0, false), 2));
        // CAM DAD is a load
        assert_eq!(eae(&[0o7663, 0o0300], true, (true, 5, 5)), ((false, 0o4000, 3, 0, false), 2));
        // DPSZ
        assert_eq!(eae(&[0o7451], true, (true, 0, 0)).1, 2);
        assert_eq!(eae(&[0o7451], true, (true, 0, 1)).1, 1);
        // DPIC and DCM, which are given with SWP
        assert_eq!(eae(&[0o7573], true, (false, 0o7777, 0o7777)).0, (true, 0, 0, 0, false));
        assert_eq!(eae(&[0o7573], true, (true, 0, 0o7777)).0, (false, 1, 0, 0, false));
        assert_eq!(eae(&[0o7575], true, (false, 0, 1)).0, (false, 0o7777, 0o7777, 0, false));
        assert_eq!(eae(&[0o7575], true, (false, 0, 0)).0, (true, 0, 0, 0, false));
        // SAM: the link is an unsigned compare and GT a signed one
        assert_eq!(eae(&[0o7457], true, (false, 1, 0o4000)).0, (true, 0o3777, 0o4000, 0, false));
        assert_eq!(eae(&[0o7457], true, (false, 0o7777, 1)).0, (false, 2, 1, 0, true));
        assert_eq!(eae(&[0o7457], true, (false, 5, 5)).0, (true, 0, 5, 0, true));
    }

    /// The pointer after a mode B instruction is in the instruction field
    /// and steps if it is an autoindex register; the pair is in the data
    /// field, and its address does not carry out of it.
    #[test]
    fn mode_bs_operands_are_in_the_data_field() {
        let (mut cpu, mut bus) = boot_eae(&[], true);
        cpu.set_start(1, 0o7);
        cpu.dfld = 2;
        cpu.mode_b = true;
        (cpu.ac, cpu.mq) = (0o1111, 0o2222);
        bus.words[0o10007] = 0o7445; // DST
        bus.words[0o10010] = 0o7776;
        cpu.step(&mut bus);
        assert_eq!((bus.words[0o10010], cpu.pc), (0o7777, 0o11));
        assert_eq!((bus.words[0o27777], bus.words[0o20000]), (0o2222, 0o1111));
        assert_eq!((cpu.ac, cpu.mq, cpu.cycles), (0o1111, 0o2222, 12 + 14 + 14 + 14));
    }

    #[test]
    fn the_mode_changes_and_what_clears_it() {
        // SWAB is an MQL as well
        let (mut cpu, mut bus) = boot_eae(&[0o7431, 0o7447], false);
        cpu.ac = 0o1234;
        cpu.step(&mut bus);
        assert_eq!((cpu.mode_b, cpu.ac, cpu.mq), (true, 0, 0o1234));
        cpu.gtf = true;
        cpu.step(&mut bus);
        assert_eq!((cpu.mode_b, cpu.gtf), (false, false));
        // CAF and CLEAR
        let (mut cpu, mut bus) = boot_eae(&[0o6007], true);
        cpu.step(&mut bus);
        assert!(!cpu.mode_b);
        cpu.mode_b = true;
        cpu.reset(&mut bus);
        assert!(!cpu.mode_b);
        // the 8/I has no mode B: 7431 is MQL NMI, and 7447 SCA DVI
        let (mut cpu, mut bus) = boot_eae(&[0o7431, 0o7447, 0o0010], false);
        cpu.model = Model::Pdp8i;
        cpu.ac = 1;
        cpu.step(&mut bus);
        assert_eq!((cpu.mode_b, cpu.ac, cpu.mq, cpu.sc), (false, 0o2000, 0, 0o26));
        cpu.step(&mut bus);
        assert_eq!((cpu.link, cpu.pc), (true, 0o203));
    }

    /// The 1973 handbook's Table 5-4 and, for the 8/I, F-816.
    #[test]
    fn the_arithmetic_elements_times() {
        for (model, mode_b, ir, time) in [
            (Model::Pdp8e, false, 0o7441, 12),
            (Model::Pdp8e, false, 0o7403, 26),
            (Model::Pdp8e, true, 0o7403, 12),
            (Model::Pdp8e, false, 0o7405, 74),
            (Model::Pdp8e, true, 0o7405, 86),
            (Model::Pdp8e, false, 0o7407, 74),
            (Model::Pdp8e, true, 0o7407, 86),
            (Model::Pdp8e, false, 0o7411, 15 + 3 * 5),
            // a count of four: five shifts in mode A
            (Model::Pdp8e, false, 0o7417, 26 + 3 * 5),
            (Model::Pdp8e, true, 0o7417, 29 + 3 * 4),
            (Model::Pdp8e, true, 0o7443, 52),
            (Model::Pdp8e, true, 0o7445, 52),
            (Model::Pdp8e, true, 0o7451, 12),
            (Model::Pdp8e, true, 0o7573, 16),
            (Model::Pdp8e, true, 0o7457, 12),
            (Model::Pdp8i, false, 0o7441, 15),
            (Model::Pdp8i, false, 0o7403, 30),
            (Model::Pdp8i, false, 0o7405, 60),
            (Model::Pdp8i, false, 0o7407, 65),
            (Model::Pdp8i, false, 0o7411, 15 + 12),
            (Model::Pdp8i, false, 0o7417, 30 + 12),
        ] {
            let (mut cpu, mut bus) = boot_eae(&[ir, 0o0304], mode_b);
            cpu.model = model;
            bus.words[0o304] = 0o7777;
            (cpu.ac, cpu.mq) = (0o0040, 0);
            cpu.step(&mut bus);
            assert_eq!(cpu.last_step_cycles(), time, "{model:?} B={mode_b} {ir:04o}");
        }
    }

    #[test]
    fn the_state_round_trips_a_snapshot() {
        let (mut cpu, _) = boot(&[]);
        cpu.eae = true;
        for r in cpu.registers() {
            cpu.set_register(r.name, 0o5252_5252 & ((1 << r.bits) - 1));
        }
        cpu.ion_delay = true;
        cpu.cycles = 26;
        let mut w = crate::snapshot::Writer::new();
        cpu.save_state(&mut w).unwrap();
        let bytes = w.into_bytes();
        let mut back = Cpu8::new().with_eae();
        back.load_state(&mut crate::snapshot::Reader::new(&bytes)).unwrap();
        assert_eq!(back.registers(), cpu.registers());
        assert_eq!((back.ion_delay, back.cycles, back.ub), (true, 26, cpu.ub));
    }
}
