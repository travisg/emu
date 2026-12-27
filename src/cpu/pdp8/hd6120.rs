// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! What the 6120 does that the 8/E does not: the CMOS PDP-8 that DEC had
//! Harris make for the DECmates (`Model::Hd6120`).
//!
//! From DEC's *6120 Purchase Specification* and Harris's *HD-6120* data
//! sheet. Where their cycle counts differ these are Harris's, which are the
//! *DECmate II Specification*'s too.
//!
//! The chip has a second 32K of memory, control panel memory, and a mode in
//! which it runs from it: `HLT`, the panel requests `PR0` to `PR3`, a
//! device's request line and power-on all go there instead of on to the next
//! instruction, so that a program in it can be the machine's front panel, or
//! as in a DECmate its terminal. Main memory's program cannot tell. Here
//! panel memory is the upper half of a sixteen-bit address, fields 10 to 17,
//! which is where the DECmate II has it.
//!
//! Panel memory is the machine's to have or not ([`Cpu8::with_panel_memory`]).
//! Without it there is nothing to trap to: `HLT` halts, as on the other
//! models, and a panel request does nothing.

use super::{state, Bus, Cpu8, WORD};
use crate::snapshot::{Reader, Writer};

/// The field number's bit for panel memory.
const PANEL: u8 = 0o10;

/// The panel requests, each a flag that stays until the panel program clears
/// it.
pub(super) mod request {
    /// The request line, which a device pulls.
    pub const BTSTRP: u8 = 0o10;
    /// `PR0` to `PR3`.
    pub const PNLTRP: u8 = 0o4;
    pub const PWRON: u8 = 0o2;
    pub const HLTFLG: u8 = 0o1;
}
use request::{BTSTRP, HLTFLG, PNLTRP, PWRON};

/// The 6120's own registers and flags.
#[derive(Default)]
pub(super) struct Chip {
    /// The machine has panel memory.
    pub panel_memory: bool,
    /// The two stack pointers, each the address the next push goes to.
    pub sp: [u16; 2],
    /// In panel mode: instructions come from panel memory (DEC's CTRLFF).
    pub panel: bool,
    /// `PEX` has been done: the next jump leaves panel mode.
    pub exiting: bool,
    /// Panel mode was entered and no jump has taken a new field since: the
    /// instruction field counts as zero, and keeps main memory's.
    pub force_zero: bool,
    /// In panel mode, `AND`, `TAD`, `ISZ` and `DCA` indirect reach panel
    /// memory and not main memory.
    pub panel_data: bool,
    pub requests: u8,
    /// Panel mode has just been left: `HLTFLG`, if still set, waits an
    /// instruction, which is how a panel program single-steps.
    pub stepping: bool,
    /// The request line as it was last seen; it asks when it goes on.
    pub cpreq: bool,
    /// Half a tenth of a microsecond owed: a minor cycle is two and a half.
    pub half: bool,
}

impl Chip {
    /// Whether to enter panel mode now, nothing holding it off.
    pub fn wants_panel(&mut self) -> bool {
        let waits = if std::mem::take(&mut self.stepping) { HLTFLG } else { 0 };
        !self.panel && self.requests & !waits != 0
    }

    /// Minor cycles, of two clocks each, that an instruction takes. An
    /// indirect address adds to it, and an `ISZ` that skips.
    pub fn minor_cycles(&self, ir: u16) -> u32 {
        match ir >> 9 {
            op @ 0..=5 => [7, 7, 9, 7, 7, 4][op as usize],
            6 => match (ir & 0o777, self.panel) {
                (0o000, true) => 8,
                (0o003 | 0o004, true) => 6,
                (0o000 | 0o003 | 0o006 | 0o007 | 0o246, _) => 7,
                (0o004 | 0o234 | 0o256, _) => 9,
                (0o005, _) => 8,
                (0o001 | 0o002 | 0o206 | 0o216 | 0o226 | 0o236, _) => 6,
                (0o214 | 0o224 | 0o244, _) => 6,
                (code @ 0o200..=0o277, _) => match code & 7 {
                    1..=3 => 6,
                    5 => 9,
                    _ => 5,
                },
                // a device's, or 10 if it is read from, which the bus does
                // not say
                _ => 9,
            },
            _ if ir & 0o400 == 0 => 6 + (ir & 0o002) as u32,
            _ if ir & 0o001 == 0 => 7 + (ir & 0o004 != 0) as u32,
            _ => 6,
        }
    }

    pub fn save(&self, w: &mut Writer) {
        let Chip { panel_memory, sp, panel, exiting, force_zero, panel_data, requests, stepping, cpreq, half } = self;
        for v in [panel_memory, panel, exiting, force_zero, panel_data, stepping, cpreq, half] {
            w.bool(*v);
        }
        w.u16(sp[0]);
        w.u16(sp[1]);
        w.u8(*requests);
    }

    pub fn load(&mut self, r: &mut Reader) -> Result<(), String> {
        if r.bool()? != self.panel_memory {
            let which = if self.panel_memory { "the snapshot's machine" } else { "this machine" };
            return Err(format!("{which} has no panel memory"));
        }
        for v in [
            &mut self.panel,
            &mut self.exiting,
            &mut self.force_zero,
            &mut self.panel_data,
            &mut self.stepping,
            &mut self.cpreq,
            &mut self.half,
        ] {
            *v = r.bool()?;
        }
        self.sp = [r.u16()? & WORD, r.u16()? & WORD];
        self.requests = r.u8()? & 0o17;
        Ok(())
    }

    /// Minor cycles in tenths of a microsecond, at 8 MHz.
    pub fn tenths(&mut self, minor: u32) -> u32 {
        let halves = minor * 5 + self.half as u32;
        self.half = halves & 1 != 0;
        halves / 2
    }
}

impl Cpu8 {
    /// Give a 6120 its panel memory, at 100000 up on the bus.
    pub fn with_panel_memory(mut self) -> Self {
        self.chip.panel_memory = true;
        self
    }

    /// The field instructions, their pointers and direct operands are in,
    /// panel memory's being 10 to 17.
    #[inline]
    pub(super) fn code_field(&self) -> u8 {
        match (self.chip.panel, self.chip.force_zero) {
            (false, _) => self.ifld,
            (true, false) => PANEL | self.ifld,
            (true, true) => PANEL,
        }
    }

    /// What an IOT puts on the bus besides the accumulator.
    #[inline]
    pub(super) fn iot_field(&self) -> u8 {
        self.dfld | if self.chip.panel { PANEL } else { 0 }
    }

    /// The field indirect operands are in.
    #[inline]
    pub(super) fn data_field(&self) -> u8 {
        if self.chip.panel && self.chip.panel_data {
            PANEL | self.dfld
        } else {
            self.dfld
        }
    }

    /// The 6120's part of a reset. The chip's own RESET clears the MQ
    /// register and the fields and starts from 7777, in panel mode if it is
    /// wired to; without panel memory this is START, as on the others, and
    /// those are left to say where the machine starts. The stack pointers
    /// are never cleared.
    pub(super) fn reset_chip(&mut self) {
        let Cpu8 { chip, .. } = self;
        (chip.panel, chip.exiting, chip.force_zero, chip.panel_data) = (false, false, false, false);
        (chip.stepping, chip.half) = (false, false);
        chip.requests = 0;
        if chip.panel_memory {
            chip.requests = PWRON;
            self.mq = 0;
            (self.ifld, self.ib, self.dfld, self.sf) = (0, 0, 0, 0);
            self.pc = WORD;
        }
    }

    /// Into panel mode: the program counter to panel location 0 and on from
    /// 7777, both in field 0 whatever the fields are, which are not touched.
    pub(super) fn enter_panel(&mut self, bus: &mut dyn Bus) {
        let chip = &mut self.chip;
        (chip.panel, chip.force_zero, chip.panel_data, chip.exiting) = (true, true, false, false);
        self.write(bus, PANEL, 0, self.pc);
        self.ir = 0o4000;
        self.tap(state::EXECUTE, PANEL, 0, self.pc);
        self.pc = WORD;
    }

    /// What `PRS` reads, but for the interrupt line.
    fn panel_status(&self) -> u16 {
        let r = self.chip.requests as u16;
        ((r & 0o14) << 8) | ((r & 0o3) << 7)
    }

    /// The flags at the top of the word that `GTF` and `GCF` read.
    fn flags(&self, irq: bool) -> u16 {
        ((self.link as u16) << 11)
            | ((self.gtf as u16) << 10)
            | ((irq as u16) << 9)
            | (((self.chip.requests & PWRON != 0) as u16) << 8)
    }

    /// Where a stack is: field 0, of the memory the program is in.
    fn stack_field(&self) -> u8 {
        if self.chip.panel {
            PANEL
        } else {
            0
        }
    }

    fn push(&mut self, bus: &mut dyn Bus, which: usize, word: u16) {
        let (field, addr) = (self.stack_field(), self.chip.sp[which]);
        self.write(bus, field, addr, word);
        self.tap(state::EXECUTE, field, addr, word);
        self.chip.sp[which] = addr.wrapping_sub(1) & WORD;
    }

    fn pop(&mut self, bus: &mut dyn Bus, which: usize) -> u16 {
        let addr = (self.chip.sp[which] + 1) & WORD;
        self.chip.sp[which] = addr;
        let word = self.read(bus, self.stack_field(), addr);
        self.tap(state::EXECUTE | state::READ, self.stack_field(), addr, word);
        word
    }

    /// The IOTs the chip keeps for itself, 600x and 62xx. Three of the 8/E's
    /// mean something else in panel mode.
    pub(super) fn iot_6120(&mut self, bus: &mut dyn Bus, ir: u16, irq: bool) {
        let which = (ir & 0o040 != 0) as usize;
        match ir {
            // PRS: the requests, which are cleared but for HLTFLG
            0o6000 if self.chip.panel => {
                self.ac = self.panel_status() | ((irq as u16) << 9);
                self.chip.requests &= HLTFLG;
            }
            // PGO
            0o6003 if self.chip.panel => self.chip.requests &= !HLTFLG,
            // PEX
            0o6004 if self.chip.panel => {
                self.chip.exiting = true;
                self.chip.requests &= !(PWRON | PNLTRP);
            }
            // GTF: bit 4 is always set, for RTF to turn interrupts on by
            0o6004 => self.ac = self.flags(irq) | 0o200 | self.sf as u16,
            // RTF, which unlike the 8/E's takes bit 4 at its word and
            // clears the accumulator
            0o6005 => {
                self.link = self.ac & 0o4000 != 0;
                self.gtf = self.ac & 0o2000 != 0;
                self.ion = self.ac & 0o200 != 0;
                self.ib = ((self.ac >> 3) & 7) as u8;
                self.dfld = (self.ac & 7) as u8;
                self.inhibit = true;
                self.ac = 0;
            }
            0o6000..=0o6007 => self.iot_processor(bus, ir, irq),
            // the fields are put in the accumulator and not ORed there
            0o6214 => self.ac = (self.ac & !0o70) | ((self.dfld as u16) << 3),
            0o6224 => self.ac = (self.ac & !0o70) | ((self.ifld as u16) << 3),
            0o6234 => self.ac = (self.ac & !0o77) | self.sf as u16,
            0o6244 => self.iot_extension(ir),
            // PPC1 and PPC2: the address after the next instruction, which
            // is to be a jump
            0o6205 | 0o6245 => self.push(bus, which, (self.pc + 1) & WORD),
            // PAC1 and PAC2
            0o6215 | 0o6255 => self.push(bus, which, self.ac),
            // RTN1 and RTN2: a jump, so what waits for one happens, and
            // first, the stack being main memory's if this leaves the panel
            0o6225 | 0o6265 => {
                self.take_fields();
                self.pc = self.pop(bus, which);
            }
            // POP1 and POP2
            0o6235 | 0o6275 => self.ac = self.pop(bus, which),
            // RSP1 and RSP2, LSP1 and LSP2
            0o6207 | 0o6227 => self.ac = self.chip.sp[(ir & 0o020 != 0) as usize],
            0o6217 | 0o6237 => {
                self.chip.sp[(ir & 0o020 != 0) as usize] = self.ac;
                self.ac = 0;
            }
            // PR0 to PR3
            0o6206 | 0o6216 | 0o6226 | 0o6236 => {
                if self.chip.panel_memory && !self.chip.panel {
                    self.chip.requests |= PNLTRP;
                }
            }
            // WSR: the switch register written, where it is a register and
            // not a panel's toggles, or a board's own register
            0o6246 => {
                if !bus.pdp8_iot(ir, self.ac, self.iot_field()).1 {
                    self.sr = self.ac;
                }
                self.ac = 0;
            }
            // GCF: GTF's flags as they are and the fields in use
            0o6256 => {
                self.ac = self.flags(irq)
                    | ((self.ion as u16) << 7)
                    | ((self.ifld as u16) << 3)
                    | self.dfld as u16;
            }
            // CPD and SPD
            0o6266 | 0o6276 => self.chip.panel_data = ir & 0o010 != 0,
            _ if matches!(ir & 7, 1..=3) => self.iot_extension(ir),
            // the codes with no use let nothing in before the next
            // instruction, which outside logic may want to take over
            _ => self.ion_delay = true,
        }
    }

    /// The request line, which asks as it goes on and not while it stays.
    pub(super) fn sample_panel_request(&mut self, line: bool) {
        if line && !self.chip.cpreq && self.chip.panel_memory {
            self.chip.requests |= BTSTRP;
        }
        self.chip.cpreq = line;
    }
}

#[cfg(test)]
mod tests {
    use super::super::testbus::Core8;
    use super::super::{Cpu, Model, StepResult};
    use super::*;

    /// Panel memory's word 0 on the bus.
    const P: usize = 0o100000;

    /// A 6120 with `main` at 0200 of main memory, about to run it.
    fn boot(main: &[u16]) -> (Cpu8, Core8) {
        let mut bus = Core8::new();
        bus.words[0o200..0o200 + main.len()].copy_from_slice(main);
        let mut cpu = Cpu8::with_model(Model::Hd6120);
        cpu.set_start(0, 0o200);
        (cpu, bus)
    }

    /// And one with panel memory, `panel` at 0400 of it and a jump there
    /// at 7777.
    fn boot_panel(main: &[u16], panel: &[u16]) -> (Cpu8, Core8) {
        let (cpu, mut bus) = boot(main);
        bus.words[P + 0o7777] = 0o5776; // JMP I 7776
        bus.words[P + 0o7776] = 0o0400;
        bus.words[P + 0o400..P + 0o400 + panel.len()].copy_from_slice(panel);
        (cpu.with_panel_memory(), bus)
    }

    fn run(cpu: &mut Cpu8, bus: &mut Core8, steps: usize) {
        for _ in 0..steps {
            assert_eq!(cpu.step(bus), StepResult::Ok);
        }
    }

    #[test]
    fn it_has_r3l_and_no_double_rotate() {
        for (ir, link, ac, result) in [
            (0o7014u16, true, 0o4321u16, (true, 0o3214u16)),
            (0o7014, false, 0o7000, (false, 0o0007)),
            (0o7015, false, 0o0000, (false, 0o0010)), // IAC first
            (0o7016, true, 0o1234, (true, 0o3412)),
            (0o7002, false, 0o1234, (false, 0o3412)),
            (0o7004, true, 0o3002, (false, 0o6005)),
            (0o7012, false, 0o0003, (true, 0o4000)),
        ] {
            let (mut cpu, mut bus) = boot(&[ir]);
            (cpu.link, cpu.ac) = (link, ac);
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.link, cpu.ac), result, "{ir:o} with AC {ac:o} L {link}");
        }
    }

    /// GTF has bit 4 set whether interrupts are on or not, and RTF takes
    /// them from it: the pair turns them on, and a word made otherwise need
    /// not.
    #[test]
    fn gtf_and_rtf_are_not_the_8es() {
        let (mut cpu, mut bus) = boot(&[0o6004, 0o6256, 0o6005, 0o6005, 0o5300]);
        (cpu.link, cpu.gtf, cpu.sf, cpu.dfld, cpu.ion) = (true, true, 0o34, 5, false);
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o6200 | 0o34, "GTF: the save fields");
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o6005, "GCF: the fields in use, and interrupts off");
        cpu.ac = 0o2243;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.link, cpu.gtf, cpu.ion, cpu.ib, cpu.dfld, cpu.inhibit), (false, true, true, 4, 3, true));
        assert_eq!(cpu.ac, 0, "RTF clears the accumulator");
        run(&mut cpu, &mut bus, 1);
        assert!(!cpu.ion, "a zero in bit 4 turns interrupts off");
        // the request line is bit 2
        let (mut cpu, mut bus) = boot(&[0o6004]);
        bus.irq = true;
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o1200);
    }

    /// RDF, RIF and RIB replace what is in their bits and leave the rest.
    #[test]
    fn the_field_reads_do_not_or() {
        for (ir, ac) in [(0o6214u16, 0o7757u16), (0o6224, 0o7707), (0o6234, 0o7723)] {
            let (mut cpu, mut bus) = boot(&[ir]);
            (cpu.ac, cpu.dfld, cpu.sf) = (0o7777, 5, 0o23);
            run(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.ac, ac, "{ir:o}");
        }
    }

    /// There is no time-share control: its IOTs are codes with no use, and
    /// they, and a group 3 instruction with a bit it has no use for, let no
    /// interrupt in before the next instruction.
    #[test]
    fn codes_with_no_use_hold_interrupts_off() {
        for (ir, held) in [
            (0o6274u16, true),
            (0o6254, true),
            (0o6200, true),
            (0o6277, true),
            (0o7403, true),
            (0o7441, true),
            (0o7401, false),
            (0o7521, false),
            (0o6211, false),
            (0o7000, false),
        ] {
            let (mut cpu, mut bus) = boot(&[ir, 0o7000, 0o7000]);
            (cpu.ion, cpu.mq) = (true, 0);
            run(&mut cpu, &mut bus, 1);
            bus.irq = true;
            run(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.pc, if held { 0o202 } else { 1 }, "{ir:o}");
            assert!(!cpu.ub);
        }
    }

    #[test]
    fn the_two_stacks_push_down_and_pop_up() {
        // PAC1; PPC1; JMP 0300; HLT ... 0300: PAC2; RTN1
        let (mut cpu, mut bus) = boot(&[0o6215, 0o6205, 0o5300, 0o7402]);
        bus.words[0o300..0o302].copy_from_slice(&[0o6255, 0o6225]);
        cpu.chip.sp = [0, 0o0500];
        cpu.ac = 0o1234;
        run(&mut cpu, &mut bus, 1);
        // a pointer goes round
        assert_eq!((bus.words[0], cpu.chip.sp[0], cpu.ac), (0o1234, 0o7777, 0o1234), "PAC1");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((bus.words[0o7777], cpu.chip.sp[0]), (0o203, 0o7776), "PPC1: past the jump");
        run(&mut cpu, &mut bus, 3);
        assert_eq!((bus.words[0o500], cpu.chip.sp, cpu.pc), (0o1234, [0o7777, 0o477], 0o203), "back by RTN1");
        // POP2, RSP2, LSP1, RSP1
        let (mut cpu, mut bus) = boot(&[0o6275, 0o6227, 0o6217, 0o6207]);
        cpu.chip.sp = [0, 0o477];
        (bus.words[0o500], cpu.ac) = (0o4321, 0o7777);
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ac, cpu.chip.sp[1]), (0o4321, 0o500));
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o500);
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.ac, cpu.chip.sp[0]), (0, 0o500), "LSP1 clears the accumulator");
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o500);
    }

    /// The stacks are in field 0 whatever the fields are, and a return is a
    /// jump: a CIF's field is taken by it.
    #[test]
    fn a_return_takes_the_new_field() {
        let (mut cpu, mut bus) = boot(&[]);
        cpu.set_start(2, 0o200);
        (cpu.dfld, cpu.chip.sp[1]) = (3, 0o477);
        bus.words[0o20200] = 0o6242; // CIF 40
        bus.words[0o20201] = 0o6265; // RTN2
        bus.words[0o500] = 0o1000;
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.pc(), cpu.inhibit), (0o41000, false));
    }

    #[test]
    fn without_panel_memory_hlt_halts_and_a_request_is_nothing() {
        let (mut cpu, mut bus) = boot(&[0o6206, 0o6236, 0o7402]);
        bus.cpreq = true;
        run(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.step(&mut bus), StepResult::Halted);
        assert_eq!((cpu.pc(), cpu.chip.requests), (0o203, 0));
        // and START leaves where it starts alone
        cpu.reset(&mut bus);
        assert_eq!(cpu.pc(), 0o203);
    }

    /// Power-on is a trap to the panel with 7777 for the return address.
    #[test]
    fn a_reset_starts_the_panel_program() {
        // PRS; HLT; PRS; PRS; PGO; PRS
        let (mut cpu, mut bus) = boot_panel(&[], &[0o6000, 0o7402, 0o6000, 0o6000, 0o6003, 0o6000]);
        (cpu.ifld, cpu.dfld, cpu.sf, cpu.mq, cpu.chip.sp) = (3, 3, 0o33, 5, [1, 2]);
        cpu.reset(&mut bus);
        assert_eq!((cpu.pc(), cpu.dfld, cpu.sf, cpu.mq, cpu.chip.sp), (0o7777, 0, 0, 0, [1, 2]));
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc(), bus.words[P], bus.words[0]), (0o107777, 0o7777, 0));
        run(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.ac, 0o0400, "PRS: PWRON");
        run(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.ac, 0o0200, "a HLT here only sets its flag, and PRS has cleared PWRON");
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o0200, "but does not clear HLTFLG");
        run(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.ac, 0, "which PGO does");
        assert_eq!(cpu.pc(), 0o100406);
    }

    /// Each way in shows in its own bit, the entry disturbs nothing the
    /// main program has, and PEX with a jump goes back.
    #[test]
    fn the_ways_into_the_panel_and_out_again() {
        for (ir, status) in [(0o6206u16, 0o2000u16), (0o6216, 0o2000), (0o6226, 0o2000), (0o6236, 0o2000), (0o7402, 0o200)] {
            // DCA 0; PRS; DCA 1; PGO; TAD 0 ... but the return is at 0
            let (mut cpu, mut bus) = boot_panel(&[], &[0o3020, 0o6000, 0o3021, 0o6003, 0o1020, 0o6004, 0o5400]);
            cpu.set_start(2, 0o200);
            bus.words[0o20200] = ir;
            bus.words[0o20201] = 0o7001; // IAC
            (cpu.dfld, cpu.sf, cpu.ac, cpu.mq, cpu.link, cpu.ion) = (5, 0o61, 0o1234, 0o77, true, true);
            run(&mut cpu, &mut bus, 2);
            assert_eq!((cpu.pc(), bus.words[P]), (0o107777, 0o201), "{ir:o}");
            assert_eq!((cpu.ifld, cpu.ib, cpu.dfld, cpu.sf, cpu.ac, cpu.mq), (2, 2, 5, 0o61, 0o1234, 0o77));
            bus.irq = true; // which panel mode does not see
            run(&mut cpu, &mut bus, 8);
            assert_eq!((cpu.pc(), bus.words[P + 0o21]), (0o20201, status | 0o1000), "{ir:o}");
            assert_eq!((cpu.ac, cpu.link, cpu.dfld, cpu.chip.requests), (0o1234, true, 5, 0));
            // and out of it the interrupt comes at once
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.pc(), bus.words[0]), (1, 0o201));
        }
    }

    /// The request line asks once each time it goes on, and stays asked
    /// until PRS has read it.
    #[test]
    fn the_request_line_is_an_edge() {
        // PRS; PRS; PEX; JMP I 0
        let (mut cpu, mut bus) = boot_panel(&[0o7000; 32], &[0o6000, 0o6000, 0o6004, 0o5400]);
        bus.cpreq = true;
        run(&mut cpu, &mut bus, 3);
        assert_eq!((cpu.pc(), cpu.ac, bus.words[P]), (0o100401, 0o4000, 0o200));
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0, "read once");
        run(&mut cpu, &mut bus, 4);
        assert_eq!(cpu.pc(), 0o202, "the line is still on and asks no more");
        bus.cpreq = false;
        run(&mut cpu, &mut bus, 1);
        bus.cpreq = true;
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.pc(), 0o107777);
    }

    /// PEX does not clear BTSTRP, so a request made while the panel program
    /// runs is taken as it leaves.
    #[test]
    fn a_request_made_in_the_panel_waits() {
        let (mut cpu, mut bus) = boot_panel(&[0o7402, 0o7000], &[0o6003, 0o6004, 0o5400]);
        run(&mut cpu, &mut bus, 2);
        bus.cpreq = true;
        run(&mut cpu, &mut bus, 4);
        assert_eq!(cpu.pc(), 0o201);
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc(), bus.words[P]), (0o107777, 0o201));
    }

    /// Leaving with HLTFLG set does one instruction of the main program and
    /// comes back.
    #[test]
    fn hltflg_left_set_single_steps() {
        // main: HLT; IAC; IAC; IAC. panel: PEX; JMP I 0
        let (mut cpu, mut bus) = boot_panel(&[0o7402, 0o7001, 0o7001, 0o7001], &[0o6004, 0o5400]);
        run(&mut cpu, &mut bus, 2);
        for n in 1..=3 {
            run(&mut cpu, &mut bus, 3);
            assert_eq!((cpu.pc(), cpu.ac), (0o200 + n, n as u16 - 1), "out of the panel");
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.pc(), cpu.ac), (0o201 + n, n as u16), "one instruction");
            run(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.pc(), bus.words[P]), (0o107777, 0o201 + n as u16), "and in again");
        }
    }

    /// ION's delay and CIF's hold the panel off as they do an interrupt.
    #[test]
    fn a_panel_request_waits_as_an_interrupt_does() {
        let (mut cpu, mut bus) = boot_panel(&[0o6001, 0o7001, 0o7000], &[]);
        run(&mut cpu, &mut bus, 1);
        bus.cpreq = true;
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.ac, bus.words[P]), (1, 0o202));
        // CIF 10; HLT; IAC; JMP 0300
        let (mut cpu, mut bus) = boot_panel(&[0o6212, 0o7402, 0o7001, 0o5300], &[]);
        run(&mut cpu, &mut bus, 5);
        assert_eq!((cpu.ac, cpu.ifld, bus.words[P], cpu.pc()), (1, 1, 0o300, 0o107777));
        // both at once: the panel first, and the interrupt after it
        let (mut cpu, mut bus) = boot_panel(&[0o7000], &[0o6000, 0o6004, 0o5400]);
        (cpu.ion, bus.irq, bus.cpreq) = (true, true, true);
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc(), cpu.ion), (0o107777, true));
        run(&mut cpu, &mut bus, 5);
        assert_eq!((cpu.pc(), bus.words[0]), (1, 0o200));
    }

    /// What is main memory's and what is the panel's, for each kind of
    /// reference.
    #[test]
    fn indirect_operands_are_main_memorys_until_spd() {
        // TAD 0410; TAD I 0410; SPD; TAD I 0410; CPD; DCA I 0410
        let (mut cpu, mut bus) = boot_panel(&[], &[0o1210, 0o1610, 0o6276, 0o1610, 0o6266, 0o3610, 0, 0, 0o0100]);
        cpu.reset(&mut bus);
        run(&mut cpu, &mut bus, 2);
        cpu.dfld = 3;
        bus.words[0o30100] = 0o0020;
        bus.words[P + 0o30100] = 0o0003;
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o0100, "direct");
        run(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ac, 0o0120, "indirect");
        run(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.ac, 0o0123, "with the panel data flag");
        run(&mut cpu, &mut bus, 2);
        assert_eq!((bus.words[0o30100], bus.words[P + 0o30100]), (0o0123, 0o0003));
        // the flag does not last into the next time
        cpu.chip.panel_data = true;
        cpu.enter_panel(&mut bus);
        assert!(!cpu.chip.panel_data);
    }

    /// The instruction field counts as zero until a jump takes a new one,
    /// and RIF still reads the main program's.
    #[test]
    fn the_field_is_forced_to_zero_until_a_jump_takes_another() {
        // RIF; JMP .+1; CIF 10; TAD 0410; JMP 0600 in panel field 1
        let (mut cpu, mut bus) = boot_panel(&[], &[0o6224, 0o5202, 0o6212, 0o1210, 0o5300, 0, 0, 0, 7]);
        cpu.set_start(2, 0o200);
        bus.words[0o20200] = 0o7402;
        run(&mut cpu, &mut bus, 4);
        assert_eq!((cpu.ac, cpu.pc()), (0o20, 0o100401));
        run(&mut cpu, &mut bus, 3);
        assert_eq!((cpu.ac, cpu.pc()), (0o27, 0o100404), "a plain jump and the CIF alone change nothing");
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc(), cpu.chip.force_zero), (0o110500, false));
        // a JMS there leaves its return there: JMS 0
        bus.words[P + 0o10500] = 0o4000;
        run(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc(), bus.words[P + 0o10000], bus.words[0o10000]), (0o110001, 0o501, 0));
    }

    /// A JMS that takes a new field, or leaves the panel, leaves its return
    /// where it goes.
    #[test]
    fn a_jms_stores_its_return_where_it_goes() {
        // CIF 10; JMS 0300
        let (mut cpu, mut bus) = boot(&[0o6212, 0o4300]);
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.pc(), bus.words[0o10300], bus.words[0o300]), (0o10301, 0o202, 0));
        // PEX; JMS 0500
        let (mut cpu, mut bus) = boot_panel(&[0o7402], &[0o6003, 0o6004, 0o4300]);
        run(&mut cpu, &mut bus, 6);
        assert_eq!((cpu.pc(), bus.words[0o500], bus.words[P + 0o500]), (0o501, 0o403, 0));
    }

    /// CAF clears the devices and the flags, and leaves the panel program
    /// where it is with its own.
    #[test]
    fn caf_does_not_leave_the_panel() {
        // SPD; CAF
        let (mut cpu, mut bus) = boot_panel(&[0o7402], &[0o6276, 0o6007]);
        cpu.ion = true;
        run(&mut cpu, &mut bus, 5);
        assert_eq!((cpu.pc(), cpu.ion, cpu.chip.panel_data, cpu.chip.requests), (0o100402, false, true, HLTFLG));
        assert_eq!(bus.iots, [(super::super::CAF, 0)]);
    }

    /// The stacks are in the memory the program is in, but for a return
    /// that leaves the panel.
    #[test]
    fn the_stacks_follow_the_mode() {
        // PAC1; PEX; RTN1
        let (mut cpu, mut bus) = boot_panel(&[0o7402], &[0o6215, 0o6004, 0o6225]);
        cpu.chip.sp[0] = 0o600;
        cpu.ac = 0o1234;
        bus.words[0o600] = 0o1000;
        run(&mut cpu, &mut bus, 4);
        assert_eq!((bus.words[P + 0o600], bus.words[0o600]), (0o1234, 0o1000));
        run(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.pc(), cpu.chip.sp[0]), (0o1000, 0o600));
    }

    /// In panel mode nothing ends a jump to itself; out of it the request
    /// line can.
    #[test]
    fn a_jump_to_itself_is_dead_in_the_panel() {
        let (mut cpu, mut bus) = boot_panel(&[0o5200], &[0o6001, 0o5201]);
        run(&mut cpu, &mut bus, 2);
        bus.cpreq = true;
        run(&mut cpu, &mut bus, 3);
        assert_eq!(cpu.step(&mut bus), StepResult::InfiniteLoop, "interrupts on or not");
        let (mut cpu, mut bus) = boot(&[0o5200]);
        assert_eq!(cpu.step(&mut bus), StepResult::InfiniteLoop);
    }

    /// Harris's minor cycles, at a quarter of a microsecond each.
    #[test]
    fn it_takes_harriss_times() {
        for (ir, minor) in [
            (0o0205u16, 7u32),
            (0o1605, 10),
            (0o1410, 12),
            (0o2205, 9),
            (0o2206, 11), // skips
            (0o3205, 7),
            (0o4205, 7),
            (0o4605, 10),
            (0o5205, 4),
            (0o5605, 7),
            (0o5410, 9),
            (0o7001, 6),
            (0o7014, 6),
            (0o7012, 8),
            (0o7002, 8),
            (0o7510, 7),
            (0o7604, 8),
            (0o7521, 6),
            (0o6000, 7),
            (0o6001, 6),
            (0o6004, 9),
            (0o6005, 8),
            (0o6211, 6),
            (0o6214, 6),
            (0o6234, 9),
            (0o6215, 9),
            (0o6225, 9),
            (0o6207, 5),
            (0o6217, 5),
            (0o6246, 7),
            (0o6256, 9),
            (0o6264, 5),
            (0o6046, 9),
        ] {
            let (mut cpu, mut bus) = boot(&[ir, ir, 0, 0, 0, 0o0205, 0o7777]);
            // over and over, for the half that a tenth leaves
            let mut tenths = 0;
            for _ in 0..4 {
                cpu.set_start(0, 0o200);
                bus.words[0o206] = 0o7777;
                run(&mut cpu, &mut bus, 1);
                tenths += cpu.last_step_cycles();
            }
            assert_eq!(tenths, minor * 10, "{ir:o}");
        }
        // PRS, PGO and PEX
        let (mut cpu, mut bus) = boot_panel(&[0o7402], &[0o6000, 0o6003, 0o6004]);
        run(&mut cpu, &mut bus, 3);
        let mut three = 0;
        for _ in 0..3 {
            run(&mut cpu, &mut bus, 1);
            three += cpu.last_step_cycles();
        }
        assert!((49..=51).contains(&three), "20 minor cycles, not {three} tenths");
    }

    #[test]
    fn the_debugger_reaches_both_memories() {
        let (mut cpu, mut bus) = boot_panel(&[], &[0o7001]);
        cpu.set_start(3, 0o200);
        cpu.chip.requests = PNLTRP;
        run(&mut cpu, &mut bus, 1);
        let line = |cpu: &Cpu8| {
            let mut line = Vec::new();
            cpu.trace_line(&mut line).unwrap();
            String::from_utf8(line).unwrap()
        };
        assert!(line(&cpu).starts_with("PC=107777 "), "{}", line(&cpu));
        // panel field 0 keeps the main program's field; another place does not
        cpu.set_register("PC", 0o100400);
        assert_eq!((cpu.pc(), cpu.ifld), (0o100400, 3));
        cpu.set_register("PC", 0o120400);
        assert_eq!((cpu.pc(), cpu.ifld, cpu.chip.panel), (0o120400, 2, true));
        cpu.set_register("PC", 0o30200);
        assert_eq!((cpu.pc(), cpu.chip.panel), (0o30200, false));
        assert!(line(&cpu).starts_with("PC=030200 "));
        for r in cpu.registers() {
            let all = (1u32 << r.bits) - 1;
            assert!(cpu.set_register(r.name, all), "{}", r.name);
            let back = cpu.registers().into_iter().find(|x| x.name == r.name).unwrap();
            assert_eq!(back.value, all, "{}", r.name);
        }
    }

    #[test]
    fn the_state_round_trips_a_snapshot() {
        let (mut cpu, _) = boot_panel(&[], &[]);
        cpu.set_register("PC", 0o150123);
        cpu.chip.sp = [0o1111, 0o2222];
        (cpu.chip.panel_data, cpu.chip.requests, cpu.chip.exiting) = (true, 0o5, true);
        (cpu.chip.stepping, cpu.chip.cpreq, cpu.chip.half) = (true, true, true);
        let mut w = Writer::new();
        cpu.save_state(&mut w).unwrap();
        let bytes = w.into_bytes();
        let mut back = Cpu8::with_model(Model::Hd6120).with_panel_memory();
        back.load_state(&mut Reader::new(&bytes)).unwrap();
        assert_eq!(back.registers(), cpu.registers());
        assert!(back.chip.stepping && back.chip.cpreq && back.chip.half);
        let mut plain = Cpu8::with_model(Model::Hd6120);
        assert_eq!(plain.load_state(&mut Reader::new(&bytes)).unwrap_err(), "this machine has no panel memory");
    }

    /// A device sees the data field, and a DECmate's looks.
    #[test]
    fn an_iot_carries_the_data_field() {
        let (mut cpu, mut bus) = boot(&[0o6251, 0o6123, 0o6201, 0o6123]);
        for want in [5, 0] {
            cpu.step(&mut bus);
            cpu.step(&mut bus);
            assert_eq!(bus.iot_field, want);
        }
    }
}
