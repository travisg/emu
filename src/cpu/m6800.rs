// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Motorola 6800 interpreter core.
//!
//! A direct port of `cpu/cpu6800.cpp`, which is table-driven: a 256-entry
//! decode table indexed by opcode, then a switch on the addressing mode to
//! fetch the operand and a switch on the operation to execute it.
//!
//! Interrupts are the part's: NMI on the line's edge and IRQ while I is
//! clear, between instructions, each stacking everything (PC, X, A, B, CC)
//! and setting I. WAI stacks everything and then waits, so the interrupt
//! that ends it only vectors. Reset sets I.
//!
//! Every bus access goes through `rd`/`wr` (and `rd16`/`wr16`), which
//! charge an Altair 680b front panel's lamps when one is attached
//! (`attach_panel`); without one they are the bus's own accesses.

use super::{Cpu, Register, StepResult};
use crate::bus::{Bus, Endian};
use crate::console::{AltairPanel, PanelCommand};
use std::io::Write;

const CC_C: u8 = 0x01;
const CC_V: u8 = 0x02;
const CC_Z: u8 = 0x04;
const CC_N: u8 = 0x08;
const CC_I: u8 = 0x10;
const CC_H: u8 = 0x20;
/// Bits 6 and 7 of CC are not flags: they read as ones, in TPA and on the
/// stack, and are never stored.
const CC_ONES: u8 = 0xc0;

// Interrupt vectors, each the address of a big-endian pointer.
const VEC_IRQ: u16 = 0xfff8;
const VEC_SWI: u16 = 0xfffa;
const VEC_NMI: u16 = 0xfffc;

const COND_A: u8 = 0x0;
const COND_HI: u8 = 0x2;
const COND_LS: u8 = 0x3;
const COND_CC: u8 = 0x4;
const COND_CS: u8 = 0x5;
const COND_NE: u8 = 0x6;
const COND_EQ: u8 = 0x7;
const COND_VC: u8 = 0x8;
const COND_VS: u8 = 0x9;
const COND_PL: u8 = 0xa;
const COND_MI: u8 = 0xb;
const COND_GE: u8 = 0xc;
const COND_LT: u8 = 0xd;
const COND_GT: u8 = 0xe;
const COND_LE: u8 = 0xf;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum AddrMode {
    Implied,
    Immediate,
    Direct,
    Extended,
    Indexed,
    Branch,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Op {
    Bad,
    Add,
    AddAccum,
    Adc,
    Sub,
    SubAccum,
    Sbc,
    Cmp,
    CmpAccum,
    And,
    Bit,
    Eor,
    Or,
    Nop,
    Clr,
    Com,
    Neg,
    Dec,
    Inc,
    Tst,
    Asl,
    Asr,
    Lsr,
    Rol,
    Ror,
    Tfr,
    TfrCc,
    Push,
    Pull,
    Bra,
    Bsr,
    Jmp,
    Jsr,
    Rts,
    Ld,
    St,
    SetCc,
    ClrCc,
    Swi,
    Rti,
    Daa,
    Wai,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Reg {
    A,
    B,
    Ix,
    Pc,
    Sp,
    Cc,
}

#[derive(Copy, Clone)]
struct OpDecode {
    #[allow(dead_code)]
    name: &'static str,
    mode: AddrMode,
    width: u8,
    op: Op,
    target: Reg,
    // The C++ overlays these three in a union; only the one relevant to the
    // operation is ever read, so separate fields are equivalent.
    cond: u8,
    calcaddr: bool,
    cc_flag: u8,
}

const BAD: OpDecode = OpDecode {
    name: "???",
    mode: AddrMode::Implied,
    width: 1,
    op: Op::Bad,
    target: Reg::A,
    cond: 0,
    calcaddr: false,
    cc_flag: 0,
};

macro_rules! op {
    ($name:expr, $mode:ident, $w:expr, $op:ident, $t:ident) => {
        OpDecode {
            name: $name,
            mode: AddrMode::$mode,
            width: $w,
            op: Op::$op,
            target: Reg::$t,
            cond: 0,
            calcaddr: false,
            cc_flag: 0,
        }
    };
    ($name:expr, $mode:ident, $w:expr, $op:ident, $t:ident, addr) => {
        OpDecode { calcaddr: true, ..op!($name, $mode, $w, $op, $t) }
    };
    ($name:expr, $mode:ident, $w:expr, $op:ident, $t:ident, cond = $c:expr) => {
        OpDecode { cond: $c, ..op!($name, $mode, $w, $op, $t) }
    };
    ($name:expr, $mode:ident, $w:expr, $op:ident, $t:ident, cc = $f:expr) => {
        OpDecode { cc_flag: $f, ..op!($name, $mode, $w, $op, $t) }
    };
}

#[rustfmt::skip]
const fn build_ops() -> [OpDecode; 256] {
    let mut t = [BAD; 256];

    // alu ops
    t[0x8b] = op!("adda", Immediate, 1, Add, A);
    t[0xcb] = op!("addb", Immediate, 1, Add, B);
    t[0x9b] = op!("adda", Direct,    1, Add, A);
    t[0xdb] = op!("addb", Direct,    1, Add, B);
    t[0xab] = op!("adda", Indexed,   1, Add, A);
    t[0xeb] = op!("addb", Indexed,   1, Add, B);
    t[0xbb] = op!("adda", Extended,  1, Add, A);
    t[0xfb] = op!("addb", Extended,  1, Add, B);

    t[0x1b] = op!("aba", Implied, 1, AddAccum, A);

    t[0x89] = op!("adca", Immediate, 1, Adc, A);
    t[0xc9] = op!("adcb", Immediate, 1, Adc, B);
    t[0x99] = op!("adca", Direct,    1, Adc, A);
    t[0xd9] = op!("adcb", Direct,    1, Adc, B);
    t[0xa9] = op!("adca", Indexed,   1, Adc, A);
    t[0xe9] = op!("adcb", Indexed,   1, Adc, B);
    t[0xb9] = op!("adca", Extended,  1, Adc, A);
    t[0xf9] = op!("adcb", Extended,  1, Adc, B);

    t[0x80] = op!("suba", Immediate, 1, Sub, A);
    t[0xc0] = op!("subb", Immediate, 1, Sub, B);
    t[0x90] = op!("suba", Direct,    1, Sub, A);
    t[0xd0] = op!("subb", Direct,    1, Sub, B);
    t[0xa0] = op!("suba", Indexed,   1, Sub, A);
    t[0xe0] = op!("subb", Indexed,   1, Sub, B);
    t[0xb0] = op!("suba", Extended,  1, Sub, A);
    t[0xf0] = op!("subb", Extended,  1, Sub, B);

    t[0x10] = op!("sba", Implied, 1, SubAccum, A);

    t[0x82] = op!("sbca", Immediate, 1, Sbc, A);
    t[0xc2] = op!("sbcb", Immediate, 1, Sbc, B);
    t[0x92] = op!("sbca", Direct,    1, Sbc, A);
    t[0xd2] = op!("sbcb", Direct,    1, Sbc, B);
    t[0xa2] = op!("sbca", Indexed,   1, Sbc, A);
    t[0xe2] = op!("sbcb", Indexed,   1, Sbc, B);
    t[0xb2] = op!("sbca", Extended,  1, Sbc, A);
    t[0xf2] = op!("sbcb", Extended,  1, Sbc, B);

    t[0x81] = op!("cmpa", Immediate, 1, Cmp, A);
    t[0xc1] = op!("cmpb", Immediate, 1, Cmp, B);
    t[0x8c] = op!("cpx",  Immediate, 2, Cmp, Ix);
    t[0x91] = op!("cmpa", Direct,    1, Cmp, A);
    t[0xd1] = op!("cmpb", Direct,    1, Cmp, B);
    t[0x9c] = op!("cpx",  Direct,    2, Cmp, Ix);
    t[0xa1] = op!("cmpa", Indexed,   1, Cmp, A);
    t[0xe1] = op!("cmpb", Indexed,   1, Cmp, B);
    t[0xac] = op!("cpx",  Indexed,   2, Cmp, Ix);
    t[0xb1] = op!("cmpa", Extended,  1, Cmp, A);
    t[0xf1] = op!("cmpb", Extended,  1, Cmp, B);
    t[0xbc] = op!("cpx",  Extended,  2, Cmp, Ix);

    t[0x11] = op!("cba", Implied, 1, CmpAccum, A);

    t[0x84] = op!("anda", Immediate, 1, And, A);
    t[0xc4] = op!("andb", Immediate, 1, And, B);
    t[0x94] = op!("anda", Direct,    1, And, A);
    t[0xd4] = op!("andb", Direct,    1, And, B);
    t[0xa4] = op!("anda", Indexed,   1, And, A);
    t[0xe4] = op!("andb", Indexed,   1, And, B);
    t[0xb4] = op!("anda", Extended,  1, And, A);
    t[0xf4] = op!("andb", Extended,  1, And, B);

    t[0x85] = op!("bita", Immediate, 1, Bit, A);
    t[0xc5] = op!("bitb", Immediate, 1, Bit, B);
    t[0x95] = op!("bita", Direct,    1, Bit, A);
    t[0xd5] = op!("bitb", Direct,    1, Bit, B);
    t[0xa5] = op!("bita", Indexed,   1, Bit, A);
    t[0xe5] = op!("bitb", Indexed,   1, Bit, B);
    t[0xb5] = op!("bita", Extended,  1, Bit, A);
    t[0xf5] = op!("bitb", Extended,  1, Bit, B);

    t[0x88] = op!("eora", Immediate, 1, Eor, A);
    t[0xc8] = op!("eorb", Immediate, 1, Eor, B);
    t[0x98] = op!("eora", Direct,    1, Eor, A);
    t[0xd8] = op!("eorb", Direct,    1, Eor, B);
    t[0xa8] = op!("eora", Indexed,   1, Eor, A);
    t[0xe8] = op!("eorb", Indexed,   1, Eor, B);
    t[0xb8] = op!("eora", Extended,  1, Eor, A);
    t[0xf8] = op!("eorb", Extended,  1, Eor, B);

    t[0x8a] = op!("ora", Immediate, 1, Or, A);
    t[0xca] = op!("orb", Immediate, 1, Or, B);
    t[0x9a] = op!("ora", Direct,    1, Or, A);
    t[0xda] = op!("orb", Direct,    1, Or, B);
    t[0xaa] = op!("ora", Indexed,   1, Or, A);
    t[0xea] = op!("orb", Indexed,   1, Or, B);
    t[0xba] = op!("ora", Extended,  1, Or, A);
    t[0xfa] = op!("orb", Extended,  1, Or, B);

    // misc
    t[0x01] = op!("nop", Implied, 1, Nop, A);

    t[0x16] = op!("tab", Implied, 1, Tfr, B);
    t[0x17] = op!("tba", Implied, 1, Tfr, A);

    t[0x35] = op!("txs", Implied, 2, Tfr, Sp);
    t[0x30] = op!("tsx", Implied, 2, Tfr, Ix);

    t[0x07] = op!("tpa", Implied, 1, TfrCc, A);
    t[0x06] = op!("tap", Implied, 1, TfrCc, Cc);

    t[0x0b] = op!("sev", Implied, 1, SetCc, Pc, cc = CC_V);
    t[0x0d] = op!("sec", Implied, 1, SetCc, Pc, cc = CC_C);
    t[0x0f] = op!("sei", Implied, 1, SetCc, Pc, cc = CC_I);

    t[0x0a] = op!("clv", Implied, 1, ClrCc, Pc, cc = CC_V);
    t[0x0c] = op!("clc", Implied, 1, ClrCc, Pc, cc = CC_C);
    t[0x0e] = op!("cli", Implied, 1, ClrCc, Pc, cc = CC_I);

    t[0x4f] = op!("clra", Implied,  1, Clr, A);
    t[0x5f] = op!("clrb", Implied,  1, Clr, B);
    t[0x6f] = op!("clr",  Indexed,  1, Clr, A, addr);
    t[0x7f] = op!("clr",  Extended, 1, Clr, A, addr);

    t[0x43] = op!("coma", Implied,  1, Com, A);
    t[0x53] = op!("comb", Implied,  1, Com, B);
    t[0x63] = op!("com",  Indexed,  1, Com, A, addr);
    t[0x73] = op!("com",  Extended, 1, Com, A, addr);

    t[0x40] = op!("nega", Implied,  1, Neg, A);
    t[0x50] = op!("negb", Implied,  1, Neg, B);
    t[0x60] = op!("neg",  Indexed,  1, Neg, A, addr);
    t[0x70] = op!("neg",  Extended, 1, Neg, A, addr);

    t[0x4a] = op!("deca", Implied,  1, Dec, A);
    t[0x5a] = op!("decb", Implied,  1, Dec, B);
    t[0x6a] = op!("dec",  Indexed,  1, Dec, A, addr);
    t[0x7a] = op!("dec",  Extended, 1, Dec, A, addr);
    t[0x34] = op!("des",  Implied,  2, Dec, Sp);
    t[0x09] = op!("dex",  Implied,  2, Dec, Ix);

    t[0x4c] = op!("inca", Implied,  1, Inc, A);
    t[0x5c] = op!("incb", Implied,  1, Inc, B);
    t[0x6c] = op!("inc",  Indexed,  1, Inc, A, addr);
    t[0x7c] = op!("inc",  Extended, 1, Inc, A, addr);
    t[0x31] = op!("ins",  Implied,  2, Inc, Sp);
    t[0x08] = op!("inx",  Implied,  2, Inc, Ix);

    t[0x48] = op!("asla", Implied,  1, Asl, A);
    t[0x58] = op!("aslb", Implied,  1, Asl, B);
    t[0x68] = op!("asl",  Indexed,  1, Asl, A, addr);
    t[0x78] = op!("asl",  Extended, 1, Asl, A, addr);

    t[0x47] = op!("asra", Implied,  1, Asr, A);
    t[0x57] = op!("asrb", Implied,  1, Asr, B);
    t[0x67] = op!("asr",  Indexed,  1, Asr, A, addr);
    t[0x77] = op!("asr",  Extended, 1, Asr, A, addr);

    t[0x44] = op!("lsra", Implied,  1, Lsr, A);
    t[0x54] = op!("lsrb", Implied,  1, Lsr, B);
    t[0x64] = op!("lsr",  Indexed,  1, Lsr, A, addr);
    t[0x74] = op!("lsr",  Extended, 1, Lsr, A, addr);

    t[0x49] = op!("rola", Implied,  1, Rol, A);
    t[0x59] = op!("rolb", Implied,  1, Rol, B);
    t[0x69] = op!("rol",  Indexed,  1, Rol, A, addr);
    t[0x79] = op!("rol",  Extended, 1, Rol, A, addr);

    t[0x46] = op!("rora", Implied,  1, Ror, A);
    t[0x56] = op!("rorb", Implied,  1, Ror, B);
    t[0x66] = op!("ror",  Indexed,  1, Ror, A, addr);
    t[0x76] = op!("ror",  Extended, 1, Ror, A, addr);

    t[0x4d] = op!("tsta", Implied,  1, Tst, A);
    t[0x5d] = op!("tstb", Implied,  1, Tst, B);
    t[0x6d] = op!("tst",  Indexed,  1, Tst, A, addr);
    t[0x7d] = op!("tst",  Extended, 1, Tst, A, addr);

    // push/pull
    t[0x36] = op!("psha", Implied, 1, Push, A);
    t[0x37] = op!("pshb", Implied, 1, Push, B);
    t[0x32] = op!("pula", Implied, 1, Pull, A);
    t[0x33] = op!("pulb", Implied, 1, Pull, B);

    // loads
    t[0x86] = op!("lda", Immediate, 1, Ld, A);
    t[0xc6] = op!("ldb", Immediate, 1, Ld, B);
    t[0x8e] = op!("lds", Immediate, 2, Ld, Sp);
    t[0xce] = op!("ldx", Immediate, 2, Ld, Ix);

    t[0x96] = op!("lda", Direct, 1, Ld, A);
    t[0xd6] = op!("ldb", Direct, 1, Ld, B);
    t[0x9e] = op!("lds", Direct, 2, Ld, Sp);
    t[0xde] = op!("ldx", Direct, 2, Ld, Ix);

    t[0xb6] = op!("lda", Extended, 1, Ld, A);
    t[0xf6] = op!("ldb", Extended, 1, Ld, B);
    t[0xbe] = op!("lds", Extended, 2, Ld, Sp);
    t[0xfe] = op!("ldx", Extended, 2, Ld, Ix);

    t[0xa6] = op!("lda", Indexed, 1, Ld, A);
    t[0xe6] = op!("ldb", Indexed, 1, Ld, B);
    t[0xae] = op!("lds", Indexed, 2, Ld, Sp);
    t[0xee] = op!("ldx", Indexed, 2, Ld, Ix);

    // stores
    t[0x97] = op!("sta", Direct, 1, St, A,  addr);
    t[0xd7] = op!("stb", Direct, 1, St, B,  addr);
    t[0x9f] = op!("sts", Direct, 2, St, Sp, addr);
    t[0xdf] = op!("stx", Direct, 2, St, Ix, addr);

    t[0xb7] = op!("sta", Extended, 1, St, A,  addr);
    t[0xf7] = op!("stb", Extended, 1, St, B,  addr);
    t[0xbf] = op!("sts", Extended, 2, St, Sp, addr);
    t[0xff] = op!("stx", Extended, 2, St, Ix, addr);

    t[0xa7] = op!("sta", Indexed, 1, St, A,  addr);
    t[0xe7] = op!("stb", Indexed, 1, St, B,  addr);
    t[0xaf] = op!("sts", Indexed, 2, St, Sp, addr);
    t[0xef] = op!("stx", Indexed, 2, St, Ix, addr);

    // branches
    t[0x20] = op!("bra", Branch, 1, Bra, Pc, cond = COND_A);
    t[0x22] = op!("bhi", Branch, 1, Bra, Pc, cond = COND_HI);
    t[0x23] = op!("bls", Branch, 1, Bra, Pc, cond = COND_LS);
    t[0x24] = op!("bcc", Branch, 1, Bra, Pc, cond = COND_CC);
    t[0x25] = op!("bcs", Branch, 1, Bra, Pc, cond = COND_CS);
    t[0x26] = op!("bne", Branch, 1, Bra, Pc, cond = COND_NE);
    t[0x27] = op!("beq", Branch, 1, Bra, Pc, cond = COND_EQ);
    t[0x28] = op!("bvc", Branch, 1, Bra, Pc, cond = COND_VC);
    t[0x29] = op!("bvs", Branch, 1, Bra, Pc, cond = COND_VS);
    t[0x2a] = op!("bpl", Branch, 1, Bra, Pc, cond = COND_PL);
    t[0x2b] = op!("bmi", Branch, 1, Bra, Pc, cond = COND_MI);
    t[0x2c] = op!("bge", Branch, 1, Bra, Pc, cond = COND_GE);
    t[0x2d] = op!("blt", Branch, 1, Bra, Pc, cond = COND_LT);
    t[0x2e] = op!("bgt", Branch, 1, Bra, Pc, cond = COND_GT);
    t[0x2f] = op!("ble", Branch, 1, Bra, Pc, cond = COND_LE);
    t[0x8d] = op!("bsr", Branch, 1, Bsr, Pc);

    t[0x6e] = op!("jmp", Indexed,  1, Jmp, Pc, addr);
    t[0x7e] = op!("jmp", Extended, 1, Jmp, Pc, addr);

    t[0xad] = op!("jsr", Indexed,  1, Jsr, Pc, addr);
    t[0xbd] = op!("jsr", Extended, 1, Jsr, Pc, addr);

    t[0x39] = op!("rts", Implied, 1, Rts, Pc);

    t[0x3f] = op!("swi", Implied, 1, Swi, Pc);
    t[0x3b] = op!("rti", Implied, 1, Rti, Pc);
    t[0x3e] = op!("wai", Implied, 1, Wai, Pc);
    t[0x19] = op!("daa", Implied, 1, Daa, A);

    t
}

static OPS: [OpDecode; 256] = build_ops();

/// Clock cycles per opcode, from the M6800 datasheet's instruction table.
/// The 6800 has no data-dependent timing -- branches cost 4 taken or not --
/// so one flat table covers everything. 0 marks the opcodes `build_ops`
/// leaves `Bad`, the ones the 6800 does not define;
/// `cycles_and_decode_agree_on_what_is_implemented` holds the two tables
/// to each other.
#[rustfmt::skip]
const CYCLES: [u8; 256] = [
    //  x0 x1 x2 x3 x4 x5 x6 x7 x8 x9 xa xb xc xd xe xf
        0, 2, 0, 0, 0, 0, 2, 2, 4, 4, 2, 2, 2, 2, 2, 2, // 0x: nop, tap/tpa, inx/dex, flag ops
        2, 2, 0, 0, 0, 0, 2, 2, 0, 2, 0, 2, 0, 0, 0, 0, // 1x: sba/cba, tab/tba, daa, aba
        4, 0, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, // 2x: branches
        4, 4, 4, 4, 4, 4, 4, 4, 0, 5, 0,10, 0, 0, 9,12, // 3x: tsx/ins/pul/des/txs/psh, rts, rti, wai, swi
        2, 0, 0, 2, 2, 0, 2, 2, 2, 2, 2, 0, 2, 2, 0, 2, // 4x: rmw on A
        2, 0, 0, 2, 2, 0, 2, 2, 2, 2, 2, 0, 2, 2, 0, 2, // 5x: rmw on B
        7, 0, 0, 7, 7, 0, 7, 7, 7, 7, 7, 0, 7, 7, 4, 7, // 6x: rmw indexed, jmp
        6, 0, 0, 6, 6, 0, 6, 6, 6, 6, 6, 0, 6, 6, 3, 6, // 7x: rmw extended, jmp
        2, 2, 2, 0, 2, 2, 2, 0, 2, 2, 2, 2, 3, 8, 3, 0, // 8x: alu A imm, cpx/lds imm, bsr
        3, 3, 3, 0, 3, 3, 3, 4, 3, 3, 3, 3, 4, 0, 4, 5, // 9x: alu A dir, sta/cpx/lds/sts dir
        5, 5, 5, 0, 5, 5, 5, 6, 5, 5, 5, 5, 6, 8, 6, 7, // ax: alu A idx, jsr idx
        4, 4, 4, 0, 4, 4, 4, 5, 4, 4, 4, 4, 5, 9, 5, 6, // bx: alu A ext, jsr ext
        2, 2, 2, 0, 2, 2, 2, 0, 2, 2, 2, 2, 0, 0, 3, 0, // cx: alu B imm, ldx imm
        3, 3, 3, 0, 3, 3, 3, 4, 3, 3, 3, 3, 0, 0, 4, 5, // dx: alu B dir, ldx/stx dir
        5, 5, 5, 0, 5, 5, 5, 6, 5, 5, 5, 5, 0, 0, 6, 7, // ex: alu B idx, ldx/stx idx
        4, 4, 4, 0, 4, 4, 4, 5, 4, 4, 4, 4, 0, 0, 5, 6, // fx: alu B ext, ldx/stx ext
];

pub struct Cpu6800 {
    a: u8,
    b: u8,
    ix: u16,
    pc: u16,
    sp: u16,
    cc: u8,
    /// Waiting for an interrupt after WAI, with everything stacked. A
    /// waiting step runs no instruction, and PC is held on the WAI, as the
    /// Z80 core holds it on HALT: a breakpoint there is the one that fires
    /// every waiting step, not one on the instruction after it.
    waiting: bool,
    /// The NMI line as last sampled, so the step that sees it asserted
    /// takes the interrupt: the pin is edge-triggered.
    nmi_line: bool,
    /// Clock cycles the last `step()` consumed, for `last_step_cycles`.
    cycles: u32,
    /// The front panel's lamps, when there is one.
    panel: Option<Box<PanelTap>>,
}

/// Bus accesses a [`PanelTap`] counts before it flushes them to the panel.
const PANEL_FLUSH: u32 = 128;

/// The core's end of an [`AltairPanel`]: the address and data lines of
/// each bus access, counted per lamp. The duty is by access: the cycles in
/// which the 6800 drives no valid address (VMA low) charge nothing.
struct PanelTap {
    panel: AltairPanel,
    /// The address row and the data row, D7-D0 in indicators 8-15, as
    /// [`AltairPanel`] keeps them; its status row is the 8800's and stays
    /// dark.
    counts: [[u32; 16]; 3],
    accesses: u32,
}

impl PanelTap {
    fn access(&mut self, addr: u16, data: u8) {
        for (row, value) in self.counts.iter_mut().zip([addr, data as u16]) {
            let mut bits = value;
            while bits != 0 {
                let i = bits.leading_zeros() as usize;
                row[i] += 1;
                bits &= !(0x8000 >> i);
            }
        }
        self.accesses += 1;
        if self.accesses >= PANEL_FLUSH {
            self.panel.flush(&self.counts, self.accesses);
            self.counts = [[0; 16]; 3];
            self.accesses = 0;
        }
    }

    /// The location the address toggles select, which is on the bus
    /// whenever the 6800 has given it up -- halted, or waiting in WAI --
    /// and the byte there, dark where no memory answers: the ACIA is
    /// selected only with VMA, which a cpu off the bus holds low.
    fn selected(&self, bus: &dyn Bus) -> (u16, u8) {
        let addr = self.panel.switches() as u16;
        (addr, bus.peek8(addr as u32).unwrap_or(0))
    }
}

impl Default for Cpu6800 {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu6800 {
    pub fn new() -> Self {
        Cpu6800 { a: 0, b: 0, ix: 0, pc: 0, sp: 0, cc: 0, waiting: false, nmi_line: false, cycles: 0, panel: None }
    }

    /// Feed a front panel's lamps from here on.
    pub fn attach_panel(&mut self, panel: AltairPanel) {
        self.panel = Some(Box::new(PanelTap { panel, counts: [[0; 16]; 3], accesses: 0 }));
    }

    /// One bus access onto the panel's lamps. The charge itself is out of
    /// line, as the 8080's is, so a run with no panel pays only the test.
    #[inline(always)]
    fn tap(&mut self, addr: u16, data: u8) {
        if self.panel.is_some() {
            self.tap_panel(addr, data);
        }
    }

    #[cold]
    #[inline(never)]
    fn tap_panel(&mut self, addr: u16, data: u8) {
        if let Some(t) = &mut self.panel {
            t.access(addr, data);
        }
    }

    /// A waiting step, off the bus: the toggles' location is on it.
    #[cold]
    #[inline(never)]
    fn tap_waiting(&mut self, bus: &dyn Bus) {
        if let Some(t) = &mut self.panel {
            let (addr, data) = t.selected(bus);
            t.access(addr, data);
        }
    }

    #[inline(always)]
    fn rd(&mut self, bus: &mut dyn Bus, addr: u16) -> u8 {
        let v = bus.read8(addr as u32);
        self.tap(addr, v);
        v
    }

    #[inline(always)]
    fn wr(&mut self, bus: &mut dyn Bus, addr: u16, val: u8) {
        bus.write8(addr as u32, val);
        self.tap(addr, val);
    }

    /// A big-endian word: the bus's own wide read without a panel, two
    /// byte reads the lamps see with one.
    #[inline(always)]
    fn rd16(&mut self, bus: &mut dyn Bus, addr: u16) -> u16 {
        if self.panel.is_none() {
            return bus.read16(addr as u32, Endian::Big);
        }
        let hi = self.rd(bus, addr) as u16;
        (hi << 8) | self.rd(bus, addr.wrapping_add(1)) as u16
    }

    #[inline(always)]
    fn wr16(&mut self, bus: &mut dyn Bus, addr: u16, val: u16) {
        if self.panel.is_none() {
            return bus.write16(addr as u32, val, Endian::Big);
        }
        self.wr(bus, addr, (val >> 8) as u8);
        self.wr(bus, addr.wrapping_add(1), val as u8);
    }

    fn get_reg(&self, r: Reg) -> u16 {
        match r {
            Reg::A => self.a as u16,
            Reg::B => self.b as u16,
            Reg::Ix => self.ix,
            Reg::Sp => self.sp,
            Reg::Pc => self.pc,
            Reg::Cc => self.cc as u16,
        }
    }

    fn put_reg(&mut self, r: Reg, val: u16) {
        match r {
            Reg::A => self.a = val as u8,
            Reg::B => self.b = val as u8,
            Reg::Ix => self.ix = val,
            Reg::Sp => self.sp = val,
            Reg::Pc => self.pc = val,
            Reg::Cc => self.cc = val as u8,
        }
    }

    fn set_cc(&mut self, bit: u8, on: bool) {
        if on {
            self.cc |= bit;
        } else {
            self.cc &= !bit;
        }
    }

    fn cc_set(&self, bit: u8) -> bool {
        self.cc & bit != 0
    }

    // Flag helpers, mirroring the SET_* macros. All operate on the 32-bit
    // intermediate so carry/overflow can be read out of bits 8/16.
    fn set_z1(&mut self, r: u32) {
        self.set_cc(CC_Z, r & 0xff == 0);
    }
    fn set_z2(&mut self, r: u32) {
        self.set_cc(CC_Z, r & 0xffff == 0);
    }
    fn set_n1(&mut self, r: u32) {
        self.set_cc(CC_N, (r >> 7) & 1 != 0);
    }
    fn set_n2(&mut self, r: u32) {
        self.set_cc(CC_N, (r >> 15) & 1 != 0);
    }
    fn set_c1(&mut self, r: u32) {
        self.set_cc(CC_C, (r >> 8) & 1 != 0);
    }
    fn set_v1(&mut self, a: u32, b: u32, r: u32) {
        let t = a ^ b ^ r;
        self.set_cc(CC_V, ((t ^ (t >> 1)) >> 7) & 1 != 0);
    }
    fn set_h(&mut self, a: u32, b: u32, r: u32) {
        self.set_cc(CC_H, ((a ^ b ^ r) >> 4) & 1 != 0);
    }
    fn set_nz1(&mut self, r: u32) {
        self.set_n1(r);
        self.set_z1(r);
    }
    fn set_nz2(&mut self, r: u32) {
        self.set_n2(r);
        self.set_z2(r);
    }
    fn set_nzvc1(&mut self, a: u32, b: u32, r: u32) {
        self.set_n1(r);
        self.set_z1(r);
        self.set_v1(a, b, r);
        self.set_c1(r);
    }
    fn set_hnzvc1(&mut self, a: u32, b: u32, r: u32) {
        self.set_nzvc1(a, b, r);
        self.set_h(a, b, r);
    }

    /// V after a shift/rotate is N xor C, computed from the post-operation
    /// flags.
    fn set_v_from_n_xor_c(&mut self) {
        let c = self.cc_set(CC_C);
        let n = self.cc_set(CC_N);
        self.set_cc(CC_V, n ^ c);
    }

    fn test_branch_cond(&self, cond: u8) -> bool {
        let c = self.cc_set(CC_C);
        let n = self.cc_set(CC_N);
        let z = self.cc_set(CC_Z);
        let v = self.cc_set(CC_V);

        match cond {
            COND_HI => !(c || z),
            COND_LS => c || z,
            COND_CC => !c,
            COND_CS => c,
            COND_NE => !z,
            COND_EQ => z,
            COND_VC => !v,
            COND_VS => v,
            COND_PL => !n,
            COND_MI => n,
            COND_GE => !(n ^ v),
            COND_LT => n ^ v,
            COND_GT => !((n ^ v) || z),
            COND_LE => (n ^ v) || z,
            // COND_N is 0x1 and returns false; everything else (COND_A) is
            // unconditional, matching the C++ default: label
            0x1 => false,
            _ => true,
        }
    }

    /// Go to `target` from the instruction at `at`. An instruction that
    /// goes to itself is how a program waits for an interrupt, so it is
    /// only a dead end with I set.
    fn go(&mut self, at: u16, target: u16) -> StepResult {
        self.pc = target;
        if target == at && self.cc_set(CC_I) {
            eprintln!("infinite loop detected, aborting cpu");
            return StepResult::InfiniteLoop;
        }
        StepResult::Ok
    }

    fn push8(&mut self, bus: &mut dyn Bus, val: u8) {
        let sp = self.sp;
        self.wr(bus, sp, val);
        self.sp = sp.wrapping_sub(1);
    }

    fn pull8(&mut self, bus: &mut dyn Bus) -> u8 {
        let sp = self.sp.wrapping_add(1);
        self.sp = sp;
        self.rd(bus, sp)
    }

    fn push16(&mut self, bus: &mut dyn Bus, val: u16) {
        // low byte at the higher address, then high byte -- stack grows down
        let mut sp = self.sp;
        self.wr(bus, sp, (val & 0xff) as u8);
        sp = sp.wrapping_sub(1);
        self.wr(bus, sp, (val >> 8) as u8);
        sp = sp.wrapping_sub(1);
        self.sp = sp;
    }

    /// Everything onto the stack, as SWI, WAI and an interrupt stack it:
    /// PC, X, A, B, then CC on top, with its two unused bits as the ones
    /// they read as.
    fn stack_state(&mut self, bus: &mut dyn Bus) {
        let (pc, ix, a, b, cc) = (self.pc, self.ix, self.a, self.b, self.cc);
        self.push16(bus, pc);
        self.push16(bus, ix);
        self.push8(bus, a);
        self.push8(bus, b);
        self.push8(bus, cc | CC_ONES);
    }

    /// Take an interrupt through `vector`: stack everything unless a WAI
    /// already has, and set I. Five cycles beyond the seven bytes it
    /// stacks -- 12, or 5 out of a WAI.
    fn interrupt(&mut self, bus: &mut dyn Bus, vector: u16) {
        self.cycles = 5;
        if !self.waiting {
            self.stack_state(bus);
            self.cycles += 7;
        }
        self.waiting = false;
        self.cc |= CC_I;
        self.pc = self.rd16(bus, vector);
    }

    /// Decimal adjust A after a BCD add: +6 for a low digit past 9 or a
    /// half carry, +0x60 for a high digit past 9 (or one that the low
    /// digit's +6 will carry into) or a carry. C is set by a carry out of
    /// the adjustment and never cleared, since the add before it may have
    /// carried already; N and Z follow the result and V is cleared.
    fn daa(&mut self) {
        let (msn, lsn) = (self.a & 0xf0, self.a & 0x0f);
        let mut adjust = 0u16;
        if lsn > 0x09 || self.cc & CC_H != 0 {
            adjust |= 0x06;
        }
        if msn > 0x90 || self.cc & CC_C != 0 || (msn > 0x80 && lsn > 0x09) {
            adjust |= 0x60;
        }
        let r = self.a as u16 + adjust;
        self.a = r as u8;
        self.set_nz1(r as u32);
        self.set_cc(CC_V, false);
        if r & 0x100 != 0 {
            self.cc |= CC_C;
        }
    }

    fn pull16(&mut self, bus: &mut dyn Bus) -> u16 {
        let mut sp = self.sp;
        sp = sp.wrapping_add(1);
        let hi = self.rd(bus, sp) as u16;
        sp = sp.wrapping_add(1);
        let lo = self.rd(bus, sp) as u16;
        self.sp = sp;
        (hi << 8) | lo
    }

    /// Read the operand for a read-modify-write op: the register for implied
    /// mode, otherwise the byte at the already-computed address.
    fn rmw_read(&mut self, bus: &mut dyn Bus, op: &OpDecode, arg: i32) -> u8 {
        if op.mode == AddrMode::Implied {
            self.get_reg(op.target) as u8
        } else {
            self.rd(bus, arg as u16)
        }
    }

    /// Write back a read-modify-write result, mirroring the C++
    /// `shared_memwrite` label.
    fn rmw_write(&mut self, bus: &mut dyn Bus, op: &OpDecode, arg: i32, val: u8) {
        if op.mode == AddrMode::Implied {
            self.put_reg(op.target, val as u16);
        } else {
            debug_assert_eq!(op.width, 1);
            self.wr(bus, arg as u16, val);
        }
    }
}

impl Cpu for Cpu6800 {
    /// I set, as the part comes out of reset: nothing interrupts a 6800
    /// until its software clears the mask.
    fn reset(&mut self, bus: &mut dyn Bus) {
        self.a = 0;
        self.b = 0;
        self.ix = 0;
        self.sp = 0;
        self.cc = CC_I;
        self.waiting = false;
        // The C++ defers this to the first Run() iteration via an EXC_RESET
        // bit; doing it here is equivalent and keeps the trace lines aligned,
        // since the C++ emits its first trace line after that fixup.
        self.pc = self.rd16(bus, 0xfffe);
    }

    fn step(&mut self, bus: &mut dyn Bus) -> StepResult {
        // Interrupts, between instructions: NMI on its edge, then IRQ
        // while I is clear.
        let ints = bus.poll_interrupts(self.cycles);
        let nmi_edge = ints.nmi && !self.nmi_line;
        self.nmi_line = ints.nmi;
        if nmi_edge {
            self.interrupt(bus, VEC_NMI);
            return StepResult::Ok;
        }
        if ints.irq && self.cc & CC_I == 0 {
            self.interrupt(bus, VEC_IRQ);
            return StepResult::Ok;
        }
        if self.waiting {
            // a cycle at a time, so a paced run keeps its clock
            self.cycles = 1;
            if self.panel.is_some() {
                self.tap_waiting(bus);
            }
            return StepResult::Ok;
        }

        let at = self.pc;
        let opcode = self.rd(bus, at);
        self.pc = self.pc.wrapping_add(1);

        let op = OPS[opcode as usize];
        self.cycles = CYCLES[opcode as usize] as u32;

        if op.op == Op::Bad {
            eprintln!("unhandled opcode {:#04x} at {:#06x}", opcode, at);
            return StepResult::BadOpcode;
        }

        // ---- addressing mode: compute the operand (or its address) ----
        let mut arg: i32 = 0;
        match op.mode {
            AddrMode::Implied => {}
            AddrMode::Immediate => {
                if op.width == 1 {
                    arg = self.rd(bus, self.pc) as i32;
                    self.pc = self.pc.wrapping_add(1);
                } else {
                    arg = self.rd16(bus, self.pc) as i32;
                    self.pc = self.pc.wrapping_add(2);
                }
            }
            AddrMode::Direct => {
                let addr = self.rd(bus, self.pc) as u16;
                self.pc = self.pc.wrapping_add(1);
                arg = if op.calcaddr {
                    addr as i32
                } else if op.width == 1 {
                    self.rd(bus, addr) as i32
                } else {
                    // The high byte is at addr+1 with no wrap back into the
                    // zero page, so `ldx $ff` reads $00ff and $0100 -- page one
                    // is reachable from direct mode, by exactly one byte.
                    self.rd16(bus, addr) as i32
                };
            }
            AddrMode::Extended => {
                let addr = self.rd16(bus, self.pc);
                self.pc = self.pc.wrapping_add(2);
                arg = if op.calcaddr {
                    addr as i32
                } else if op.width == 1 {
                    self.rd(bus, addr) as i32
                } else {
                    self.rd16(bus, addr) as i32
                };
            }
            AddrMode::Branch => {
                if op.width == 1 {
                    arg = self.rd(bus, self.pc) as i8 as i32;
                    self.pc = self.pc.wrapping_add(1);
                } else {
                    arg = self.rd16(bus, self.pc) as i16 as i32;
                    self.pc = self.pc.wrapping_add(2);
                }
            }
            AddrMode::Indexed => {
                let off = self.rd(bus, self.pc) as u16;
                self.pc = self.pc.wrapping_add(1);
                let addr = self.ix.wrapping_add(off);
                arg = if op.calcaddr {
                    addr as i32
                } else if op.width == 1 {
                    self.rd(bus, addr) as i32
                } else {
                    self.rd16(bus, addr) as i32
                };
            }
        }

        // ---- execute ----
        let mut result = StepResult::Ok;

        match op.op {
            Op::Nop => {}

            Op::Add | Op::Adc => {
                let a = self.get_reg(op.target) as u32;
                let b = arg as u32;
                let mut r = a.wrapping_add(b);
                if op.op == Op::Adc && self.cc_set(CC_C) {
                    r = r.wrapping_add(1);
                }
                self.set_hnzvc1(a, b, r);
                self.put_reg(op.target, r as u16);
            }

            Op::AddAccum => {
                let a = self.get_reg(Reg::A) as u32;
                let b = self.get_reg(Reg::B) as u32;
                let r = a.wrapping_add(b);
                self.set_hnzvc1(a, b, r);
                self.put_reg(op.target, r as u16);
            }

            // Subtract in 32 bits and let the borrow fall out of bit 8, the
            // same way `Op::Cmp` below does. The operand must reach `set_v1`
            // un-negated: that expression reads bit 8 of `a ^ b ^ r`, so an
            // operand carrying set bits above 7 poisons the term.
            Op::Sub | Op::Sbc => {
                let a = self.get_reg(op.target) as u32;
                let b = arg as u32;
                let mut r = a.wrapping_sub(b);
                if op.op == Op::Sbc && self.cc_set(CC_C) {
                    r = r.wrapping_sub(1);
                }
                self.set_nzvc1(a, b, r);
                self.put_reg(op.target, r as u16);
            }

            Op::SubAccum => {
                let a = self.get_reg(Reg::A) as u32;
                let b = self.get_reg(Reg::B) as u32;
                let r = a.wrapping_sub(b);
                self.set_nzvc1(a, b, r);
                self.put_reg(op.target, r as u16);
            }

            Op::Cmp => {
                let a = self.get_reg(op.target) as u32;
                let b = arg as u32;
                let r = a.wrapping_sub(b);
                if op.width == 1 {
                    self.set_nzvc1(a, b, r);
                } else {
                    // CPX compares a byte at a time: N and V are the high
                    // bytes' subtraction alone, with no borrow from the low
                    // ones, and C is not touched (Programming Reference
                    // Manual, A-33)
                    let (ah, bh) = (a >> 8, b >> 8);
                    let rh = ah.wrapping_sub(bh);
                    self.set_n1(rh);
                    self.set_v1(ah, bh, rh);
                    self.set_z2(r);
                }
            }

            Op::CmpAccum => {
                let a = self.get_reg(Reg::A) as u32;
                let b = self.get_reg(Reg::B) as u32;
                let r = a.wrapping_sub(b);
                self.set_nzvc1(a, b, r);
            }

            Op::And | Op::Bit => {
                let a = self.get_reg(op.target) as u32;
                let r = a & arg as u32;
                self.set_nz1(r);
                self.set_cc(CC_V, false);
                if op.op == Op::And {
                    self.put_reg(op.target, r as u16);
                }
            }

            Op::Or => {
                let a = self.get_reg(op.target) as u32;
                let r = a | arg as u32;
                self.set_nz1(r);
                self.set_cc(CC_V, false);
                self.put_reg(op.target, r as u16);
            }

            Op::Eor => {
                let a = self.get_reg(op.target) as u32;
                let r = a ^ arg as u32;
                self.set_nz1(r);
                self.set_cc(CC_V, false);
                self.put_reg(op.target, r as u16);
            }

            Op::Asl => {
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_C, (v >> 7) & 1 != 0);
                let v = v << 1;
                self.set_nz1(v as u32);
                self.set_v_from_n_xor_c();
                self.rmw_write(bus, &op, arg, v);
            }

            // ASR keeps the sign bit; LSR shifts a zero in. They differ in
            // nothing else, so they share the read, the flags and the write.
            Op::Asr | Op::Lsr => {
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_C, v & 1 != 0);
                let v = if op.op == Op::Asr { (v & 0x80) | (v >> 1) } else { v >> 1 };
                self.set_nz1(v as u32);
                self.set_v_from_n_xor_c();
                self.rmw_write(bus, &op, arg, v);
            }

            Op::Rol => {
                let v = self.rmw_read(bus, &op, arg);
                let oldc = self.cc_set(CC_C);
                self.set_cc(CC_C, (v >> 7) & 1 != 0);
                let v = (v << 1) | if oldc { 1 } else { 0 };
                self.set_nz1(v as u32);
                self.set_v_from_n_xor_c();
                self.rmw_write(bus, &op, arg, v);
            }

            Op::Ror => {
                let v = self.rmw_read(bus, &op, arg);
                let oldc = self.cc_set(CC_C);
                self.set_cc(CC_C, v & 1 != 0);
                let v = if oldc { 0x80 } else { 0 } | (v >> 1);
                self.set_nz1(v as u32);
                self.set_v_from_n_xor_c();
                self.rmw_write(bus, &op, arg, v);
            }

            Op::Dec => {
                if op.width == 1 {
                    let v = self.rmw_read(bus, &op, arg).wrapping_sub(1);
                    self.set_cc(CC_V, v == 0x7f);
                    self.set_nz1(v as u32);
                    self.rmw_write(bus, &op, arg, v);
                } else {
                    let v = self.get_reg(op.target).wrapping_sub(1);
                    if op.target == Reg::Ix {
                        // only dex touches Z; des leaves the flags alone
                        self.set_z2(v as u32);
                    }
                    self.put_reg(op.target, v);
                }
            }

            Op::Inc => {
                if op.width == 1 {
                    let v = self.rmw_read(bus, &op, arg).wrapping_add(1);
                    self.set_cc(CC_V, v == 0x80);
                    self.set_nz1(v as u32);
                    self.rmw_write(bus, &op, arg, v);
                } else {
                    let v = self.get_reg(op.target).wrapping_add(1);
                    if op.target == Reg::Ix {
                        // only inx touches Z
                        self.set_z2(v as u32);
                    }
                    self.put_reg(op.target, v);
                }
            }

            Op::Clr => {
                self.set_cc(CC_N, false);
                self.set_cc(CC_V, false);
                self.set_cc(CC_C, false);
                self.set_cc(CC_Z, true);
                self.rmw_write(bus, &op, arg, 0);
            }

            Op::Com => {
                let v = !self.rmw_read(bus, &op, arg);
                self.set_nz1(v as u32);
                self.set_cc(CC_V, false);
                self.set_cc(CC_C, true);
                self.rmw_write(bus, &op, arg, v);
            }

            Op::Neg => {
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_V, v == 0x80);
                self.set_cc(CC_C, v != 0x00);
                let v = v.wrapping_neg();
                self.set_nz1(v as u32);
                self.rmw_write(bus, &op, arg, v);
            }

            Op::Tst => {
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_V, false);
                self.set_cc(CC_C, false);
                self.set_nz1(v as u32);
            }

            Op::Tfr => {
                if op.width == 1 {
                    // tab, tba
                    let v = if op.target == Reg::A {
                        self.get_reg(Reg::B)
                    } else {
                        self.get_reg(Reg::A)
                    };
                    self.put_reg(op.target, v);
                    self.set_nz1(v as u32);
                    self.set_cc(CC_V, false);
                } else {
                    // tsx loads IX with SP+1; txs loads SP with IX-1
                    let v = if op.target == Reg::Sp {
                        self.get_reg(Reg::Ix).wrapping_sub(1)
                    } else {
                        self.get_reg(Reg::Sp).wrapping_add(1)
                    };
                    self.put_reg(op.target, v);
                }
            }

            Op::TfrCc => {
                let v = if op.target == Reg::A {
                    // tpa: the top two condition-code bits read back as 1
                    self.get_reg(Reg::Cc) as u8 | CC_ONES
                } else {
                    // tap: only the low six bits are writable
                    self.get_reg(Reg::A) as u8 & !CC_ONES
                };
                self.put_reg(op.target, v as u16);
            }

            Op::Push => {
                let v = self.get_reg(op.target) as u8;
                self.push8(bus, v);
            }

            Op::Pull => {
                let v = self.pull8(bus);
                self.put_reg(op.target, v as u16);
            }

            Op::Ld => {
                if op.width == 1 {
                    self.set_nz1(arg as u32);
                } else {
                    self.set_nz2(arg as u32);
                }
                self.set_cc(CC_V, false);
                self.put_reg(op.target, arg as u16);
            }

            Op::St => {
                if op.width == 1 {
                    let v = self.get_reg(op.target) as u8;
                    self.wr(bus, arg as u16, v);
                    self.set_nz1(v as u32);
                } else {
                    let v = self.get_reg(op.target);
                    self.wr16(bus, arg as u16, v);
                    self.set_nz2(v as u32);
                }
                self.set_cc(CC_V, false);
            }

            Op::Bra => {
                if self.test_branch_cond(op.cond) {
                    result = self.go(at, (self.pc as i32).wrapping_add(arg) as u16);
                }
            }

            Op::Jmp => result = self.go(at, arg as u16),

            Op::Jsr => {
                let pc = self.pc;
                self.push16(bus, pc);
                self.pc = arg as u16;
            }

            Op::Bsr => {
                let pc = self.pc;
                self.push16(bus, pc);
                self.pc = (self.pc as i32).wrapping_add(arg) as u16;
            }

            Op::Rts => {
                self.pc = self.pull16(bus);
            }

            Op::SetCc => self.cc |= op.cc_flag,
            Op::ClrCc => self.cc &= !op.cc_flag,

            Op::Swi => {
                self.stack_state(bus);
                self.cc |= CC_I;
                self.pc = self.rd16(bus, VEC_SWI);
            }

            Op::Rti => {
                self.cc = self.pull8(bus) & !CC_ONES;
                self.b = self.pull8(bus);
                self.a = self.pull8(bus);
                self.ix = self.pull16(bus);
                self.pc = self.pull16(bus);
            }

            Op::Daa => self.daa(),

            // held on the WAI: the interrupt that ends it only vectors, so
            // the PC past it that was stacked is the one RTI returns to
            Op::Wai => {
                self.stack_state(bus);
                self.waiting = true;
                self.pc = self.pc.wrapping_sub(1);
            }

            Op::Bad => unreachable!("handled before operand fetch"),
        }

        result
    }

    /// The Altair 680b's panel. DEPOSIT puts the data toggles into the
    /// location the address toggles select, and acts only while the 6800
    /// is off the bus, halted or in WAI: its switch drivers are enabled by
    /// Bus Available (Theory of Operation, sheet 4). As the drivers reach
    /// only memory, a location no ram or prom answers takes nothing, and a
    /// prom's own byte stands. Either command, and a toggle moving, has the
    /// data lamps show the selected location again.
    fn panel_command(&mut self, bus: &mut dyn Bus, cmd: &PanelCommand) {
        let Some(t) = &self.panel else { return };
        let off_the_bus = t.panel.halted() || self.waiting;
        match cmd {
            PanelCommand::Deposit if off_the_bus => {
                let switches = t.panel.switches();
                let addr = switches as u16;
                if bus.peek8(addr as u32).is_some() {
                    bus.write8(addr as u32, (switches >> 16) as u8);
                }
            }
            PanelCommand::Deposit | PanelCommand::Switches => {}
            _ => return,
        }
        let (addr, data) = t.selected(bus);
        t.panel.set_stopped(addr, data, 0);
    }

    fn last_step_cycles(&self) -> u32 {
        self.cycles
    }

    fn disassemble(&self, peek: &dyn Fn(u32) -> Option<u8>, addr: u32) -> Option<super::Disassembly> {
        super::m6800_dis::disassemble(peek, addr)
    }

    fn save_state(&self, w: &mut crate::snapshot::Writer) -> Result<(), String> {
        let Cpu6800 { a, b, ix, pc, sp, cc, waiting, nmi_line, cycles, panel: _session } = self;
        w.u8(*a);
        w.u8(*b);
        w.u16(*ix);
        w.u16(*pc);
        w.u16(*sp);
        w.u8(*cc);
        w.bool(*waiting);
        w.bool(*nmi_line);
        w.u32(*cycles);
        Ok(())
    }

    fn load_state(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        self.a = r.u8()?;
        self.b = r.u8()?;
        self.ix = r.u16()?;
        self.pc = r.u16()?;
        self.sp = r.u16()?;
        self.cc = r.u8()?;
        self.waiting = r.bool()?;
        self.nmi_line = r.bool()?;
        self.cycles = r.u32()?;
        Ok(())
    }

    fn pc(&self) -> u32 {
        self.pc as u32
    }

    fn registers(&self) -> Vec<Register> {
        vec![
            Register::new("PC", self.pc, 16),
            Register::new("A", self.a, 8),
            Register::new("B", self.b, 8),
            Register::new("X", self.ix, 16),
            Register::new("S", self.sp, 16),
            Register::new("CC", self.cc, 8),
            Register::new("WAI", self.waiting as u8, 1),
        ]
    }

    fn set_register(&mut self, name: &str, value: u32) -> bool {
        let r = match name {
            "PC" => Reg::Pc,
            "A" => Reg::A,
            "B" => Reg::B,
            "X" => Reg::Ix,
            "S" => Reg::Sp,
            "CC" => Reg::Cc,
            "WAI" => {
                self.waiting = value & 1 != 0;
                return true;
            }
            _ => return false,
        };
        // put_reg truncates the byte registers itself
        self.put_reg(r, value as u16);
        true
    }

    fn dump(&self) {
        println!(
            "A 0x{:02x} B 0x{:02x} X 0x{:04x} S 0x{:04x} CC 0x{:02x} ({}{}{}{}{}) PC 0x{:04x}",
            self.a,
            self.b,
            self.ix,
            self.sp,
            self.cc,
            if self.cc_set(CC_H) { 'h' } else { ' ' },
            if self.cc_set(CC_N) { 'n' } else { ' ' },
            if self.cc_set(CC_Z) { 'z' } else { ' ' },
            if self.cc_set(CC_V) { 'v' } else { ' ' },
            if self.cc_set(CC_C) { 'c' } else { ' ' },
            self.pc
        );
    }

    fn trace_line(&self, out: &mut dyn Write) -> std::io::Result<()> {
        // the format the C++ Cpu6800::TraceInstruction() emitted, kept
        writeln!(
            out,
            "PC={:04x} A={:02x} B={:02x} X={:04x} S={:04x} CC={:02x}",
            self.pc, self.a, self.b, self.ix, self.sp, self.cc
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::testbus::{
        check_set_register, check_state_round_trips, registers_as_trace, run_steps, trace_of, TestBus,
    };

    /// Load a hand-assembled program at 0xe000 and reset into it.
    fn boot(prog: &[u8]) -> (Cpu6800, TestBus) {
        let mut bus = TestBus::new();
        bus.load(0xe000, prog);
        bus.set_reset_vector(0xe000);
        let mut cpu = Cpu6800::new();
        cpu.reset(&mut bus);
        (cpu, bus)
    }

    #[test]
    fn registers_match_the_trace_line() {
        let (mut cpu, _bus) = boot(&[0x01]);
        cpu.a = 0x12;
        cpu.b = 0x34;
        cpu.ix = 0xbeef;
        cpu.sp = 0x01ff;
        cpu.cc = 0xc5;
        assert_eq!(registers_as_trace(&cpu, 6), trace_of(&cpu));
        assert_eq!(cpu.pc(), 0xe000);
    }

    #[test]
    fn set_register_round_trips() {
        let (mut cpu, _bus) = boot(&[0x01]);
        check_set_register(
            &mut cpu,
            &[
                ("PC", 0x1234, 0x1234),
                ("A", 0x1ff, 0xff),
                ("B", 0x42, 0x42),
                ("X", 0xbeef, 0xbeef),
                ("S", 0x01ff, 0x01ff),
                ("CC", 0x1c5, 0xc5),
                ("WAI", 1, 1),
            ],
        );
    }

    #[test]
    fn reset_loads_pc_from_the_vector() {
        let mut bus = TestBus::new();
        bus.set_reset_vector(0x1234);
        let mut cpu = Cpu6800::new();
        cpu.a = 0xff;
        cpu.ix = 0xffff;
        cpu.reset(&mut bus);
        assert_eq!(cpu.pc, 0x1234);
        assert_eq!((cpu.a, cpu.b, cpu.ix, cpu.sp), (0, 0, 0, 0));
    }

    /// Reset sets I and nothing else in CC: the part starts with its
    /// interrupt masked.
    #[test]
    fn reset_masks_irq() {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6800::new();
        cpu.cc = 0x3f;
        cpu.reset(&mut bus);
        assert_eq!(cpu.cc, CC_I);
    }

    /// Smoke test: sum four bytes through an indexed loop and store the result.
    /// Covers immediate/indexed/extended addressing, inx, cpx and a taken
    /// conditional branch.
    #[test]
    fn sums_a_table_with_an_indexed_loop() {
        #[rustfmt::skip]
        let (mut cpu, mut bus) = boot(&[
            0x8e, 0x00, 0xff,       // e000  lds  #0x00ff
            0xce, 0x01, 0x00,       // e003  ldx  #0x0100
            0x4f,                   // e006  clra
            0xab, 0x00,             // e007  adda ,x          <- loop
            0x08,                   // e009  inx
            0x8c, 0x01, 0x04,       // e00a  cpx  #0x0104
            0x26, 0xf8,             // e00d  bne  loop
            0xb7, 0x02, 0x00,       // e00f  sta  0x0200
        ]);
        bus.load(0x0100, &[0x01, 0x02, 0x03, 0x04]);

        // 3 setup + 4 iterations of 4 + the store
        run_steps(&mut cpu, &mut bus, 20);

        assert_eq!(cpu.a, 0x0a);
        assert_eq!(cpu.ix, 0x0104);
        assert_eq!(cpu.sp, 0x00ff);
        assert_eq!(cpu.pc, 0xe012);
        assert_eq!(bus.mem[0x0200], 0x0a);
    }

    /// The 6800 stack post-decrements on push, so the pushed low byte lands at
    /// the higher address and the pointer ends one below the last byte written.
    #[test]
    fn jsr_and_rts_round_trip_through_the_stack() {
        #[rustfmt::skip]
        let (mut cpu, mut bus) = boot(&[
            0x8e, 0x00, 0xff,       // e000  lds #0x00ff
            0xbd, 0xe0, 0x07,       // e003  jsr 0xe007
            0x01,                   // e006  nop      <- return lands here
            0x86, 0x42,             // e007  lda #0x42
            0x39,                   // e009  rts
        ]);

        run_steps(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.pc, 0xe007);
        assert_eq!(cpu.sp, 0x00fd);
        assert_eq!((bus.mem[0x00fe], bus.mem[0x00ff]), (0xe0, 0x06));

        run_steps(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.a, 0x42);
        assert_eq!(cpu.pc, 0xe006);
        assert_eq!(cpu.sp, 0x00ff);
    }

    /// `asr` keeps the sign bit, and is *not* `lsr`: 0x80 shifts to 0xc0.
    #[test]
    fn asr_preserves_the_sign_bit() {
        let (mut cpu, mut bus) = boot(&[0x86, 0x80, 0x47]); // lda #0x80 ; asra
        run_steps(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.a, 0xc0);
        assert!(!cpu.cc_set(CC_C));
        assert!(cpu.cc_set(CC_N));
        assert!(cpu.cc_set(CC_V)); // V is N xor C

        // and a clear sign bit shifts in a zero, exactly like lsr
        let (mut cpu, mut bus) = boot(&[0x86, 0x40, 0x47]); // lda #0x40 ; asra
        run_steps(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.a, 0x20);
        assert!(!cpu.cc_set(CC_N));
    }

    /// A memory-form `asr` reads its address exactly once, like every other
    /// read-modify-write. A second read would be invisible in RAM but not on a
    /// device register, and it is trace-visible either way.
    #[test]
    fn memory_asr_reads_its_operand_once() {
        let (mut cpu, mut bus) = boot(&[0x77, 0x01, 0x00]); // asr 0x0100
        bus.mem[0x0100] = 0x81;
        bus.watch = Some(0x0100);
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(bus.watch_reads, 1);
        assert_eq!(bus.mem[0x0100], 0xc0);
        assert!(cpu.cc_set(CC_C));
        assert!(cpu.cc_set(CC_N));
        assert!(!cpu.cc_set(CC_V)); // V is N xor C

        // lsr, the same shape without the sign bit
        let (mut cpu, mut bus) = boot(&[0x74, 0x01, 0x00]); // lsr 0x0100
        bus.mem[0x0100] = 0x81;
        bus.watch = Some(0x0100);
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(bus.watch_reads, 1);
        assert_eq!(bus.mem[0x0100], 0x40);
    }

    /// SUB/SBC set N, Z, V and C exactly as the datasheet's
    /// `V = A7·!M7·!R7 + !A7·M7·R7` and "C set on borrow" say, over every
    /// operand pair and both carry inputs.
    ///
    /// Exhaustive rather than spot-checked because V is easy to get subtly
    /// wrong: an operand of exactly 0x80 is its own negation, so a formulation
    /// that goes through one lands on the wrong answer there and nowhere else.
    #[test]
    fn sub_and_sbc_flags_match_the_datasheet_for_every_operand() {
        for m in 0..=0xffu8 {
            for a in 0..=0xffu8 {
                for carry_in in [false, true] {
                    // sec/clc ; lda #a ; suba #m  (or sbca #m)
                    let opcode = if carry_in { 0x82 } else { 0x80 }; // sbca / suba
                    let prog = [
                        if carry_in { 0x0d } else { 0x0c }, // sec / clc
                        0x86, a,
                        opcode, m,
                    ];
                    let (mut cpu, mut bus) = boot(&prog);
                    run_steps(&mut cpu, &mut bus, 3);

                    let borrow = u8::from(carry_in);
                    let wide = a as i32 - m as i32 - borrow as i32;
                    let expect = wide as u8;
                    let (a7, m7, r7) = (a >> 7, m >> 7, expect >> 7);
                    let v = (a7 & !m7 & !r7) | (!a7 & m7 & r7);

                    let ctx = format!("a={a:#04x} m={m:#04x} c={carry_in}");
                    assert_eq!(cpu.a, expect, "{ctx}: result");
                    assert_eq!(cpu.cc_set(CC_N), expect & 0x80 != 0, "{ctx}: N");
                    assert_eq!(cpu.cc_set(CC_Z), expect == 0, "{ctx}: Z");
                    assert_eq!(cpu.cc_set(CC_V), v & 1 != 0, "{ctx}: V");
                    assert_eq!(cpu.cc_set(CC_C), wide < 0, "{ctx}: C");
                }
            }
        }
    }

    /// `sba` (A - B) is the same arithmetic without an operand fetch, so it
    /// gets the same exhaustive check.
    #[test]
    fn sba_flags_match_the_datasheet_for_every_operand() {
        for b in 0..=0xffu8 {
            for a in 0..=0xffu8 {
                // lda #a ; ldb #b ; sba
                let (mut cpu, mut bus) = boot(&[0x86, a, 0xc6, b, 0x10]);
                run_steps(&mut cpu, &mut bus, 3);

                let wide = a as i32 - b as i32;
                let expect = wide as u8;
                let (a7, b7, r7) = (a >> 7, b >> 7, expect >> 7);
                let v = (a7 & !b7 & !r7) | (!a7 & b7 & r7);

                let ctx = format!("a={a:#04x} b={b:#04x}");
                assert_eq!(cpu.a, expect, "{ctx}: result");
                assert_eq!(cpu.cc_set(CC_V), v & 1 != 0, "{ctx}: V");
                assert_eq!(cpu.cc_set(CC_C), wide < 0, "{ctx}: C");
            }
        }
    }

    /// Direct mode addresses the zero page, but a 16-bit operand there reads
    /// `addr` and `addr+1` with no wrap back to $00, so the three 16-bit direct
    /// readers -- `cpx`, `lds`, `ldx` -- reach $0100 and nothing further.
    #[test]
    fn a_16_bit_direct_operand_crosses_into_page_one() {
        let (mut cpu, mut bus) = boot(&[0xde, 0xff]); // ldx $ff
        bus.mem[0x00ff] = 0x12;
        bus.mem[0x0100] = 0x34;
        bus.mem[0x0000] = 0x99; // where a zero-page wrap would land

        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ix, 0x1234);
    }

    /// The one wrap a 16-bit access does make is at the top of the address
    /// space, and it comes from the bus rather than the core: every machine
    /// masks the address to 16 bits, so `addr+1` past $ffff lands on $0000.
    /// Only extended and indexed modes can reach that far.
    #[test]
    fn a_16_bit_operand_wraps_at_the_top_of_the_address_space() {
        let (mut cpu, mut bus) = boot(&[0xfe, 0xff, 0xff]); // ldx $ffff
        // after reset, so the reset vector's low byte is free to reuse
        bus.mem[0xffff] = 0x12;
        bus.mem[0x0000] = 0x34;

        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ix, 0x1234);
    }

    #[test]
    fn cmpa_sets_z_n_and_c_without_touching_the_accumulator() {
        let cmp = |a: u8, m: u8| {
            let (mut cpu, mut bus) = boot(&[0x86, a, 0x81, m]); // lda #a ; cmpa #m
            run_steps(&mut cpu, &mut bus, 2);
            assert_eq!(cpu.a, a, "cmp must not write the accumulator");
            (cpu.cc_set(CC_Z), cpu.cc_set(CC_N), cpu.cc_set(CC_C))
        };

        assert_eq!(cmp(0x50, 0x50), (true, false, false));
        assert_eq!(cmp(0x50, 0x30), (false, false, false));
        assert_eq!(cmp(0x30, 0x50), (false, true, true)); // borrow
    }

    /// `tpa` reads the two unimplemented condition-code bits back as ones;
    /// `tap` can only write the low six.
    #[test]
    fn tpa_and_tap_mask_the_top_two_condition_code_bits() {
        #[rustfmt::skip]
        let (mut cpu, mut bus) = boot(&[
            0x0e,                   // cli: reset left I set
            0x0d,                   // sec
            0x07,                   // tpa
            0x86, 0xff,             // lda #0xff
            0x06,                   // tap
        ]);

        run_steps(&mut cpu, &mut bus, 3);
        assert_eq!(cpu.a, 0xc1, "tpa reads back cc | 0xc0");

        run_steps(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.cc, 0x3f, "tap writes only the low six bits");
    }

    /// DAA after ADCA of two BCD bytes is their decimal sum, over every
    /// pair of two-digit operands and both carries in: A holds its last
    /// two digits and C says the sum reached 100.
    #[test]
    fn daa_after_an_add_is_the_decimal_sum_for_every_bcd_pair() {
        let bcd = |n: u32| (((n / 10) << 4) | (n % 10)) as u8;
        let (mut cpu, mut bus) = boot(&[0x89, 0x00, 0x19]); // adca #n; daa
        for x in 0..100 {
            for y in 0..100 {
                for carry in [false, true] {
                    bus.mem[0xe001] = bcd(y);
                    cpu.pc = 0xe000;
                    cpu.a = bcd(x);
                    cpu.cc = if carry { CC_C } else { 0 };
                    run_steps(&mut cpu, &mut bus, 2);
                    let sum = x + y + carry as u32;
                    assert_eq!(cpu.a, bcd(sum % 100), "{x} + {y} + {carry}");
                    assert_eq!(cpu.cc & CC_C != 0, sum >= 100, "{x} + {y} + {carry}: C");
                    assert_eq!(cpu.cc & CC_Z != 0, sum.is_multiple_of(100), "{x} + {y} + {carry}: Z");
                }
            }
        }
    }

    /// SWI stacks PC, X, A, B and CC -- CC on top, with its unused bits as
    /// ones -- sets I and vectors through 0xfffa, in 12 cycles; RTI pulls it
    /// all back in 10.
    #[test]
    fn swi_stacks_everything_and_rti_pulls_it_back() {
        let (mut cpu, mut bus) = boot(&[0x3f]); // swi
        bus.load(0xfffa, &[0x12, 0x00]);
        bus.load(0x1200, &[0x3b]); // rti
        (cpu.a, cpu.b, cpu.ix, cpu.sp, cpu.cc) = (0x11, 0x22, 0x3344, 0x80ff, CC_N);
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.sp, cpu.cc, cpu.last_step_cycles()), (0x1200, 0x80f8, CC_N | CC_I, 12));
        assert_eq!(&bus.mem[0x80f9..0x8100], &[0xc0 | CC_N, 0x22, 0x11, 0x33, 0x44, 0xe0, 0x01]);
        (cpu.a, cpu.b, cpu.ix) = (0, 0, 0);
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.a, cpu.b, cpu.ix), (0x11, 0x22, 0x3344));
        assert_eq!((cpu.pc, cpu.sp, cpu.cc, cpu.last_step_cycles()), (0xe001, 0x80ff, CC_N, 10));
    }

    /// IRQ is taken while I is clear, NMI on the line's edge whatever I
    /// says; each stacks everything, sets I and vectors, in 12 cycles.
    #[test]
    fn irq_and_nmi_stack_everything_and_set_i() {
        let (mut cpu, mut bus) = boot(&[0x01, 0x01]); // nop; nop
        bus.load(0xfff8, &[0x20, 0x00]);
        bus.load(0xfffc, &[0x30, 0x00]);
        bus.load(0x3000, &[0x01, 0x01]);
        cpu.sp = 0x80ff;
        bus.irq = true;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.pc, 0xe001, "masked out of reset: the nop runs");
        cpu.cc = 0;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.sp, cpu.cc, cpu.last_step_cycles()), (0x2000, 0x80f8, CC_I, 12));
        assert_eq!(&bus.mem[0x80f9..0x8100], &[0xc0, 0x00, 0x00, 0x00, 0x00, 0xe0, 0x01]);

        bus.irq = false;
        bus.nmi = true;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.sp), (0x3000, 0x80f1), "nmi through I");
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.pc, 0x3001, "no new edge");
    }

    /// WAI stacks everything and waits a cycle at a time; the interrupt
    /// that ends it only vectors, in 5 cycles.
    #[test]
    fn wai_stacks_then_waits_and_the_interrupt_only_vectors() {
        let (mut cpu, mut bus) = boot(&[0x0e, 0x3e]); // cli; wai
        bus.load(0xfff8, &[0x20, 0x00]);
        cpu.sp = 0x80ff;
        run_steps(&mut cpu, &mut bus, 2);
        assert_eq!((cpu.pc, cpu.sp, cpu.last_step_cycles()), (0xe001, 0x80f8, 9), "held on the wai");
        assert_eq!(&bus.mem[0x80fe..0x8100], &[0xe0, 0x02], "the pc past it is stacked");
        run_steps(&mut cpu, &mut bus, 3);
        assert_eq!((cpu.pc, cpu.last_step_cycles(), cpu.waiting), (0xe001, 1, true));
        bus.irq = true;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.sp, cpu.cc, cpu.last_step_cycles()), (0x2000, 0x80f8, CC_I, 5));
        assert!(!cpu.waiting);
    }

    /// With a panel, every bus access charges the lamps its address and
    /// data lines: `BRA *` at 0xe001 reads its opcode there and its offset
    /// at 0xe002, so over its loop A15 is lit throughout, A0 and A1 half
    /// the time each, D5 (in 0x20 and 0xfe) throughout and D7 half.
    #[test]
    fn a_panel_sees_each_bus_access() {
        use crate::console::{AltairPanel, ALTAIR_ADDRESS, ALTAIR_DATA};
        let (mut cpu, mut bus) = boot(&[0x0e, 0x20, 0xfe]); // cli; bra *
        run_steps(&mut cpu, &mut bus, 1);
        let panel = AltairPanel::new();
        cpu.attach_panel(panel.clone());
        run_steps(&mut cpu, &mut bus, PANEL_FLUSH as usize); // two accesses a step: two flushes
        let address = panel.snapshot(ALTAIR_ADDRESS);
        let n = PANEL_FLUSH as u64;
        assert_eq!(address.cycles, 2 * n);
        let lit = |snap: &crate::console::LampSnapshot, bit: u32| snap.bits[15 - bit as usize];
        assert_eq!((lit(&address, 15), lit(&address, 2), lit(&address, 1), lit(&address, 0)), (2 * n, 0, n, n));
        let data = panel.snapshot(ALTAIR_DATA);
        assert_eq!((lit(&data, 7), lit(&data, 5), lit(&data, 0)), (n, 2 * n, 0));
    }

    /// A wide access with a panel is two byte accesses the lamps see, in
    /// the bus's own order: the same bytes as the bus's wide access moves.
    #[test]
    fn with_a_panel_a_word_is_two_bytes_in_order() {
        use crate::console::AltairPanel;
        // ldx #$1234; stx $0040; ldx $0040
        let prog = [0xce, 0x12, 0x34, 0xdf, 0x40, 0xde, 0x40];
        let (mut plain, mut plain_bus) = boot(&prog);
        let (mut tapped, mut tapped_bus) = boot(&prog);
        tapped.attach_panel(AltairPanel::new());
        run_steps(&mut plain, &mut plain_bus, 3);
        run_steps(&mut tapped, &mut tapped_bus, 3);
        assert_eq!(&tapped_bus.mem[0x40..0x42], &[0x12, 0x34]);
        assert_eq!(&plain_bus.mem[0x40..0x42], &tapped_bus.mem[0x40..0x42]);
        assert_eq!((tapped.ix, tapped.pc), (plain.ix, plain.pc));
    }

    /// In WAI the 6800 is off the bus and the panel's address toggles are
    /// on it, so a waiting step charges their location and its byte.
    #[test]
    fn waiting_the_lamps_see_the_toggles_location() {
        use crate::console::{AltairPanel, ALTAIR_ADDRESS, ALTAIR_DATA};
        let (mut cpu, mut bus) = boot(&[0x3e]); // wai
        cpu.sp = 0x80ff;
        run_steps(&mut cpu, &mut bus, 1);
        let panel = AltairPanel::new();
        cpu.attach_panel(panel.clone());
        bus.mem[0x0081] = 0x81;
        for bit in [7, 0] {
            panel.toggle_switch(bit); // 0x0081
        }
        run_steps(&mut cpu, &mut bus, PANEL_FLUSH as usize);
        let lit = |snap: &crate::console::LampSnapshot, bit: u32| snap.bits[15 - bit as usize];
        let (address, data) = (panel.snapshot(ALTAIR_ADDRESS), panel.snapshot(ALTAIR_DATA));
        let n = PANEL_FLUSH as u64;
        assert_eq!((lit(&address, 7), lit(&address, 0), lit(&address, 15)), (n, n, 0));
        assert_eq!((lit(&data, 7), lit(&data, 0), lit(&data, 1)), (n, n, 0));
    }

    /// DEPOSIT writes the data toggles at the address toggles, only with
    /// the 6800 off the bus, and has the lamps show the location; a
    /// toggle moving has them look again.
    #[test]
    fn deposit_acts_only_off_the_bus() {
        use crate::console::{AltairPanel, RunLamp, ALTAIR_ADDRESS, ALTAIR_DATA};
        let (mut cpu, mut bus) = boot(&[0x01]);
        let panel = AltairPanel::new();
        cpu.attach_panel(panel.clone());
        for bit in [13, 4, 16 + 7, 16 + 1] {
            panel.toggle_switch(bit); // address 0x2010, data 0x82
        }
        cpu.panel_command(&mut bus, &PanelCommand::Deposit);
        assert_eq!(bus.mem[0x2010], 0, "running: ignored");
        panel.set_halted(true);
        cpu.panel_command(&mut bus, &PanelCommand::Deposit);
        assert_eq!(bus.mem[0x2010], 0x82);
        assert_eq!((panel.stopped(ALTAIR_ADDRESS), panel.stopped(ALTAIR_DATA)), (0x2010, 0x82));
        bus.mem[0x2011] = 0x5a;
        panel.toggle_switch(0);
        cpu.panel_command(&mut bus, &PanelCommand::Switches);
        assert_eq!((panel.stopped(ALTAIR_ADDRESS), panel.stopped(ALTAIR_DATA)), (0x2011, 0x5a));
        assert_eq!(bus.mem[0x2011], 0x5a, "looking writes nothing");
    }

    /// A branch or a jump to self ends the run only with I set; otherwise
    /// it is a program waiting for an interrupt.
    #[test]
    fn a_branch_to_self_is_a_dead_end_only_while_masked() {
        for prog in [&[0x20, 0xfe][..], &[0x7e, 0xe0, 0x00], &[0x6e, 0x00]] { // bra *; jmp *; jmp ,x
            let (mut cpu, mut bus) = boot(prog);
            cpu.ix = 0xe000;
            assert_eq!(cpu.step(&mut bus), StepResult::InfiniteLoop, "{prog:02x?}");
            cpu.cc = 0;
            assert_eq!(cpu.step(&mut bus), StepResult::Ok, "{prog:02x?}");
            assert_eq!(cpu.pc, 0xe000);
        }
    }

    /// A branch or a jump to the instruction after it just goes there,
    /// masked or not.
    #[test]
    fn a_jump_to_the_next_instruction_goes_on() {
        for prog in [&[0x20, 0x00][..], &[0x7e, 0xe0, 0x03], &[0x6e, 0x02]] { // bra, jmp, jmp 2,x
            let (mut cpu, mut bus) = boot(prog);
            cpu.ix = 0xe000;
            assert_eq!(cpu.step(&mut bus), StepResult::Ok, "{prog:02x?}");
            assert_eq!(cpu.pc, 0xe000 + prog.len() as u16);
        }
    }

    /// CPX takes N and V from the high bytes alone, without the low bytes'
    /// borrow, where Z sees all sixteen bits; C stays as it was.
    #[test]
    fn cpx_takes_n_and_v_from_the_high_bytes() {
        for (x, m, want) in [
            (0x8000u16, 0x0001u16, CC_N), // 0x80 - 0x00; all of it is 0x7fff, V and not N
            (0x1200, 0x1201, 0),          // the high bytes are equal, if the low ones borrow
            (0x8000, 0x0100, CC_V),
            (0x1234, 0x1234, CC_Z),
            (0x0100, 0x0200, CC_N),
        ] {
            for carry in [0, CC_C] {
                let (mut cpu, mut bus) = boot(&[0x8c, (m >> 8) as u8, m as u8]);
                (cpu.ix, cpu.cc) = (x, carry);
                run_steps(&mut cpu, &mut bus, 1);
                assert_eq!(cpu.cc, want | carry, "{x:04x} - {m:04x}");
            }
        }
    }

    #[test]
    fn an_unimplemented_opcode_stops_the_run() {
        // 0x00 is not a 6800 instruction and has no table entry
        let (mut cpu, mut bus) = boot(&[0x00]);
        assert_eq!(cpu.step(&mut bus), StepResult::BadOpcode);
    }

    /// A snapshot has every field: the registers each with a value of its
    /// own, then each flag on alone.
    #[test]
    fn the_state_round_trips_a_snapshot() {
        let state = |flag: usize| {
            let mut c = Cpu6800::new();
            (c.a, c.b, c.ix, c.pc, c.sp, c.cc, c.cycles) = (1, 2, 0x0304, 0x0506, 0x0708, 9, 10);
            (c.waiting, c.nmi_line) = (flag == 1, flag == 2);
            c
        };
        check_state_round_trips(Cpu6800::new, &[0, 1, 2].map(state));
    }

    // -- cycle counts ---

    /// Every implemented opcode has a nonzero cycle count and every Bad one
    /// a zero. A stray zero would not merely misprice an instruction: the
    /// run loop reads a 0 from `last_step_cycles` as "this core does not
    /// count cycles" and permanently disables the throttle.
    #[test]
    fn cycles_and_decode_agree_on_what_is_implemented() {
        for i in 0..256 {
            assert_eq!(OPS[i].op == Op::Bad, CYCLES[i] == 0, "opcode {i:#04x}");
        }
    }

    /// Representative rows of the datasheet table: one per addressing mode
    /// per operand width, plus the flow-control counts. Branches cost 4
    /// taken or not on a 6800, pinned by the pair at the end.
    #[test]
    fn cycle_counts_match_the_datasheet() {
        #[rustfmt::skip]
        let cases: &[(&[u8], u32)] = &[
            (&[0x01],             2), // nop
            (&[0x86, 0x55],       2), // lda #imm
            (&[0x96, 0x20],       3), // lda dir
            (&[0xa6, 0x02],       5), // lda ,x
            (&[0xb6, 0x02, 0x00], 4), // lda ext
            (&[0x8e, 0x00, 0xff], 3), // lds #imm16
            (&[0x97, 0x20],       4), // sta dir
            (&[0xe7, 0x02],       6), // stb ,x
            (&[0xdf, 0x20],       5), // stx dir
            (&[0xef, 0x02],       7), // stx ,x
            (&[0x8c, 0x12, 0x34], 3), // cpx #imm16
            (&[0x4f],             2), // clra
            (&[0x67, 0x02],       7), // asr ,x
            (&[0x7f, 0x02, 0x00], 6), // clr ext
            (&[0x36],             4), // psha
            (&[0x32],             4), // pula
            (&[0x08],             4), // inx
            (&[0x6e, 0x02],       4), // jmp ,x
            (&[0x7e, 0xe1, 0x00], 3), // jmp ext
            (&[0xad, 0x02],       8), // jsr ,x
            (&[0xbd, 0xe1, 0x00], 9), // jsr ext
            (&[0x8d, 0x02],       8), // bsr
            (&[0x39],             5), // rts
            (&[0x20, 0x02],       4), // bra (taken)
            (&[0x27, 0x02],       4), // beq with Z clear (not taken)
        ];
        for (prog, cycles) in cases {
            let (mut cpu, mut bus) = boot(prog);
            run_steps(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.last_step_cycles(), *cycles, "opcode {:#04x}", prog[0]);
        }
    }
}
