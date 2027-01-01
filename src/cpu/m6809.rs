// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Motorola 6809 interpreter core.
//!
//! Port of `cpu/cpu6809.cpp`. Same table-driven shape as the 6800, extended to
//! three 256-entry pages: the base page, the `0x10` prefix page at +0x100 and
//! the `0x11` prefix page at +0x200.
//!
//! Four details differ from the 6800 core and are easy to conflate; each is
//! called out at its use site:
//!   - `set_v1` uses `result >> 1`, not `(a^b^result) >> 1`
//!   - stack pushes pre-decrement (the 6800 post-decrements)
//!   - `rmw_write` sets N/Z *after* the write, from the written value
//!   - `cmp` on a byte sets H as well
//!
//! Interrupts are the part's: NMI on the line's falling edge (a rising
//! one in `IntStatus`, which carries levels as asserted), FIRQ and IRQ
//! while their CC masks are clear, in that order, between instructions.
//! NMI and IRQ stack the entire state with E set, FIRQ only PC and CC with
//! E clear, and RTI reads E to know which. CWAI stacks the entire state
//! and then waits, so the interrupt that ends it only vectors; SYNC waits
//! for any line, and a masked one just ends the wait. Reset sets I and F.
//! Not modelled: NMI being disarmed until the first load of S, since no
//! board here drives NMI.

use super::{Cpu, Register, StepResult};
use crate::bus::{Bus, Endian};
use std::io::Write;

const CC_C: u8 = 0x01;
const CC_V: u8 = 0x02;
const CC_Z: u8 = 0x04;
const CC_N: u8 = 0x08;
const CC_I: u8 = 0x10;
const CC_H: u8 = 0x20;
const CC_F: u8 = 0x40;
const CC_E: u8 = 0x80;

// Interrupt vectors, each the address of a big-endian pointer.
const VEC_SWI3: u16 = 0xfff2;
const VEC_SWI2: u16 = 0xfff4;
const VEC_FIRQ: u16 = 0xfff6;
const VEC_IRQ: u16 = 0xfff8;
const VEC_SWI: u16 = 0xfffa;
const VEC_NMI: u16 = 0xfffc;

const COND_N: u8 = 0x1;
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
    Adc,
    Sub,
    Sbc,
    Cmp,
    And,
    Bit,
    Eor,
    Or,
    Nop,
    Exg,
    Abx,
    Clr,
    Com,
    Neg,
    Dec,
    Inc,
    Tst,
    Lea,
    Asl,
    Asr,
    Lsr,
    Rol,
    Ror,
    Tfr,
    Sex,
    Push,
    Pull,
    Bra,
    Bsr,
    Jmp,
    Jsr,
    Rts,
    Ld,
    St,
    /// SWI, SWI2 or SWI3, as `cond` says
    Swi,
    Rti,
    Mul,
    Daa,
    Cwai,
    Sync,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Reg {
    X,
    Y,
    U,
    S,
    A,
    B,
    D,
    Pc,
    Dp,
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
    cond: u8,
    calcaddr: bool,
}

const BAD: OpDecode = OpDecode {
    name: "???",
    mode: AddrMode::Implied,
    width: 1,
    op: Op::Bad,
    target: Reg::A,
    cond: 0,
    calcaddr: false,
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
        }
    };
    ($name:expr, $mode:ident, $w:expr, $op:ident, $t:ident, addr) => {
        OpDecode { calcaddr: true, ..op!($name, $mode, $w, $op, $t) }
    };
    ($name:expr, $mode:ident, $w:expr, $op:ident, $t:ident, cond = $c:expr) => {
        OpDecode { cond: $c, ..op!($name, $mode, $w, $op, $t) }
    };
}

#[rustfmt::skip]
const fn build_ops() -> [OpDecode; 256 * 3] {
    let mut t = [BAD; 256 * 3];

    // alu
    t[0x8b] = op!("adda", Immediate, 1, Add, A);
    t[0xcb] = op!("addb", Immediate, 1, Add, B);
    t[0xc3] = op!("addd", Immediate, 2, Add, D);
    t[0x9b] = op!("adda", Direct,    1, Add, A);
    t[0xdb] = op!("addb", Direct,    1, Add, B);
    t[0xd3] = op!("addd", Direct,    2, Add, D);
    t[0xab] = op!("adda", Indexed,   1, Add, A);
    t[0xeb] = op!("addb", Indexed,   1, Add, B);
    t[0xe3] = op!("addd", Indexed,   2, Add, D);
    t[0xbb] = op!("adda", Extended,  1, Add, A);
    t[0xfb] = op!("addb", Extended,  1, Add, B);
    t[0xf3] = op!("addd", Extended,  2, Add, D);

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
    t[0x83] = op!("subd", Immediate, 2, Sub, D);
    t[0x90] = op!("suba", Direct,    1, Sub, A);
    t[0xd0] = op!("subb", Direct,    1, Sub, B);
    t[0x93] = op!("subd", Direct,    2, Sub, D);
    t[0xa0] = op!("suba", Indexed,   1, Sub, A);
    t[0xe0] = op!("subb", Indexed,   1, Sub, B);
    t[0xa3] = op!("subd", Indexed,   2, Sub, D);
    t[0xb0] = op!("suba", Extended,  1, Sub, A);
    t[0xf0] = op!("subb", Extended,  1, Sub, B);
    t[0xb3] = op!("subd", Extended,  2, Sub, D);

    t[0x82] = op!("sbca", Immediate, 1, Sbc, A);
    t[0xc2] = op!("sbcb", Immediate, 1, Sbc, B);
    t[0x92] = op!("sbca", Direct,    1, Sbc, A);
    t[0xd2] = op!("sbcb", Direct,    1, Sbc, B);
    t[0xa2] = op!("sbca", Indexed,   1, Sbc, A);
    t[0xe2] = op!("sbcb", Indexed,   1, Sbc, B);
    t[0xb2] = op!("sbca", Extended,  1, Sbc, A);
    t[0xf2] = op!("sbcb", Extended,  1, Sbc, B);

    t[0x81]  = op!("cmpa", Immediate, 1, Cmp, A);
    t[0xc1]  = op!("cmpb", Immediate, 1, Cmp, B);
    t[0x183] = op!("cmpd", Immediate, 2, Cmp, D);
    t[0x28c] = op!("cmps", Immediate, 2, Cmp, S);
    t[0x283] = op!("cmpu", Immediate, 2, Cmp, U);
    t[0x8c]  = op!("cmpx", Immediate, 2, Cmp, X);
    t[0x18c] = op!("cmpy", Immediate, 2, Cmp, Y);

    t[0x91]  = op!("cmpa", Direct, 1, Cmp, A);
    t[0xd1]  = op!("cmpb", Direct, 1, Cmp, B);
    t[0x193] = op!("cmpd", Direct, 2, Cmp, D);
    t[0x29c] = op!("cmps", Direct, 2, Cmp, S);
    t[0x293] = op!("cmpu", Direct, 2, Cmp, U);
    t[0x9c]  = op!("cmpx", Direct, 2, Cmp, X);
    t[0x19c] = op!("cmpy", Direct, 2, Cmp, Y);

    t[0xa1]  = op!("cmpa", Indexed, 1, Cmp, A);
    t[0xe1]  = op!("cmpb", Indexed, 1, Cmp, B);
    t[0x1a3] = op!("cmpd", Indexed, 2, Cmp, D);
    t[0x2ac] = op!("cmps", Indexed, 2, Cmp, S);
    t[0x2a3] = op!("cmpu", Indexed, 2, Cmp, U);
    t[0xac]  = op!("cmpx", Indexed, 2, Cmp, X);
    t[0x1ac] = op!("cmpy", Indexed, 2, Cmp, Y);

    t[0xb1]  = op!("cmpa", Extended, 1, Cmp, A);
    t[0xf1]  = op!("cmpb", Extended, 1, Cmp, B);
    t[0x1b3] = op!("cmpd", Extended, 2, Cmp, D);
    t[0x2bc] = op!("cmps", Extended, 2, Cmp, S);
    t[0x2b3] = op!("cmpu", Extended, 2, Cmp, U);
    t[0xbc]  = op!("cmpx", Extended, 2, Cmp, X);
    t[0x1bc] = op!("cmpy", Extended, 2, Cmp, Y);

    t[0x84] = op!("anda",  Immediate, 1, And, A);
    t[0xc4] = op!("andb",  Immediate, 1, And, B);
    t[0x1c] = op!("andcc", Immediate, 1, And, Cc);
    t[0x94] = op!("anda",  Direct,    1, And, A);
    t[0xd4] = op!("andb",  Direct,    1, And, B);
    t[0xa4] = op!("anda",  Indexed,   1, And, A);
    t[0xe4] = op!("andb",  Indexed,   1, And, B);
    t[0xb4] = op!("anda",  Extended,  1, And, A);
    t[0xf4] = op!("andb",  Extended,  1, And, B);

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

    t[0x8a] = op!("ora",  Immediate, 1, Or, A);
    t[0xca] = op!("orb",  Immediate, 1, Or, B);
    t[0x1a] = op!("orcc", Immediate, 1, Or, Cc);
    t[0x9a] = op!("ora",  Direct,    1, Or, A);
    t[0xda] = op!("orb",  Direct,    1, Or, B);
    t[0xaa] = op!("ora",  Indexed,   1, Or, A);
    t[0xea] = op!("orb",  Indexed,   1, Or, B);
    t[0xba] = op!("ora",  Extended,  1, Or, A);
    t[0xfa] = op!("orb",  Extended,  1, Or, B);

    // misc
    t[0x12] = op!("nop", Implied, 1, Nop, X);
    t[0x1e] = op!("exg", Implied, 1, Exg, X);
    t[0x3a] = op!("abx", Implied, 2, Abx, X);
    t[0x1f] = op!("tfr", Implied, 1, Tfr, A);
    t[0x1d] = op!("sex", Implied, 1, Sex, A);

    t[0x4f] = op!("clra", Implied,  1, Clr, A);
    t[0x5f] = op!("clrb", Implied,  1, Clr, B);
    t[0x0f] = op!("clr",  Direct,   1, Clr, A, addr);
    t[0x6f] = op!("clr",  Indexed,  1, Clr, A, addr);
    t[0x7f] = op!("clr",  Extended, 1, Clr, A, addr);

    t[0x43] = op!("coma", Implied,  1, Com, A);
    t[0x53] = op!("comb", Implied,  1, Com, B);
    t[0x03] = op!("com",  Direct,   1, Com, A, addr);
    t[0x63] = op!("com",  Indexed,  1, Com, A, addr);
    t[0x73] = op!("com",  Extended, 1, Com, A, addr);

    t[0x40] = op!("nega", Implied,  1, Neg, A);
    t[0x50] = op!("negb", Implied,  1, Neg, B);
    t[0x00] = op!("neg",  Direct,   1, Neg, A, addr);
    t[0x60] = op!("neg",  Indexed,  1, Neg, A, addr);
    t[0x70] = op!("neg",  Extended, 1, Neg, A, addr);

    t[0x4a] = op!("deca", Implied,  1, Dec, A);
    t[0x5a] = op!("decb", Implied,  1, Dec, B);
    t[0x0a] = op!("dec",  Direct,   1, Dec, A, addr);
    t[0x6a] = op!("dec",  Indexed,  1, Dec, A, addr);
    t[0x7a] = op!("dec",  Extended, 1, Dec, A, addr);

    t[0x4c] = op!("inca", Implied,  1, Inc, A);
    t[0x5c] = op!("incb", Implied,  1, Inc, B);
    t[0x0c] = op!("inc",  Direct,   1, Inc, A, addr);
    t[0x6c] = op!("inc",  Indexed,  1, Inc, A, addr);
    t[0x7c] = op!("inc",  Extended, 1, Inc, A, addr);

    t[0x48] = op!("asla", Implied,  1, Asl, A);
    t[0x58] = op!("aslb", Implied,  1, Asl, B);
    t[0x08] = op!("asl",  Direct,   1, Asl, A, addr);
    t[0x68] = op!("asl",  Indexed,  1, Asl, A, addr);
    t[0x78] = op!("asl",  Extended, 1, Asl, A, addr);

    t[0x47] = op!("asra", Implied,  1, Asr, A);
    t[0x57] = op!("asrb", Implied,  1, Asr, B);
    t[0x07] = op!("asr",  Direct,   1, Asr, A, addr);
    t[0x67] = op!("asr",  Indexed,  1, Asr, A, addr);
    t[0x77] = op!("asr",  Extended, 1, Asr, A, addr);

    t[0x44] = op!("lsra", Implied,  1, Lsr, A);
    t[0x54] = op!("lsrb", Implied,  1, Lsr, B);
    t[0x04] = op!("lsr",  Direct,   1, Lsr, A, addr);
    t[0x64] = op!("lsr",  Indexed,  1, Lsr, A, addr);
    t[0x74] = op!("lsr",  Extended, 1, Lsr, A, addr);

    t[0x49] = op!("rola", Implied,  1, Rol, A);
    t[0x59] = op!("rolb", Implied,  1, Rol, B);
    t[0x09] = op!("rol",  Direct,   1, Rol, A, addr);
    t[0x69] = op!("rol",  Indexed,  1, Rol, A, addr);
    t[0x79] = op!("rol",  Extended, 1, Rol, A, addr);

    t[0x46] = op!("rora", Implied,  1, Ror, A);
    t[0x56] = op!("rorb", Implied,  1, Ror, B);
    t[0x06] = op!("ror",  Direct,   1, Ror, A, addr);
    t[0x66] = op!("ror",  Indexed,  1, Ror, A, addr);
    t[0x76] = op!("ror",  Extended, 1, Ror, A, addr);

    t[0x4d] = op!("tsta", Implied,  1, Tst, A);
    t[0x5d] = op!("tstb", Implied,  1, Tst, B);
    t[0x0d] = op!("tst",  Direct,   1, Tst, A, addr);
    t[0x6d] = op!("tst",  Indexed,  1, Tst, A, addr);
    t[0x7d] = op!("tst",  Extended, 1, Tst, A, addr);

    t[0x32] = op!("leas", Indexed, 2, Lea, S, addr);
    t[0x33] = op!("leau", Indexed, 2, Lea, U, addr);
    t[0x30] = op!("leax", Indexed, 2, Lea, X, addr);
    t[0x31] = op!("leay", Indexed, 2, Lea, Y, addr);

    // push/pull
    t[0x34] = op!("pshs", Immediate, 1, Push, S);
    t[0x36] = op!("pshu", Immediate, 1, Push, U);
    t[0x35] = op!("puls", Immediate, 1, Pull, S);
    t[0x37] = op!("pulu", Immediate, 1, Pull, U);

    // loads
    t[0x86]  = op!("lda", Immediate, 1, Ld, A);
    t[0xc6]  = op!("ldb", Immediate, 1, Ld, B);
    t[0xcc]  = op!("ldd", Immediate, 2, Ld, D);
    t[0x1ce] = op!("lds", Immediate, 2, Ld, S);
    t[0xce]  = op!("ldu", Immediate, 2, Ld, U);
    t[0x8e]  = op!("ldx", Immediate, 2, Ld, X);
    t[0x18e] = op!("ldy", Immediate, 2, Ld, Y);

    t[0x96]  = op!("lda", Direct, 1, Ld, A);
    t[0xd6]  = op!("ldb", Direct, 1, Ld, B);
    t[0xdc]  = op!("ldd", Direct, 2, Ld, D);
    t[0x1de] = op!("lds", Direct, 2, Ld, S);
    t[0xde]  = op!("ldu", Direct, 2, Ld, U);
    t[0x9e]  = op!("ldx", Direct, 2, Ld, X);
    t[0x19e] = op!("ldy", Direct, 2, Ld, Y);

    t[0xa6]  = op!("lda", Indexed, 1, Ld, A);
    t[0xe6]  = op!("ldb", Indexed, 1, Ld, B);
    t[0xec]  = op!("ldd", Indexed, 2, Ld, D);
    t[0x1ee] = op!("lds", Indexed, 2, Ld, S);
    t[0xee]  = op!("ldu", Indexed, 2, Ld, U);
    t[0xae]  = op!("ldx", Indexed, 2, Ld, X);
    t[0x1ae] = op!("ldy", Indexed, 2, Ld, Y);

    t[0xb6]  = op!("lda", Extended, 1, Ld, A);
    t[0xf6]  = op!("ldb", Extended, 1, Ld, B);
    t[0xfc]  = op!("ldd", Extended, 2, Ld, D);
    t[0x1fe] = op!("lds", Extended, 2, Ld, S);
    t[0xfe]  = op!("ldu", Extended, 2, Ld, U);
    t[0xbe]  = op!("ldx", Extended, 2, Ld, X);
    t[0x1be] = op!("ldy", Extended, 2, Ld, Y);

    // stores
    t[0x97]  = op!("sta", Direct, 1, St, A, addr);
    t[0xd7]  = op!("stb", Direct, 1, St, B, addr);
    t[0xdd]  = op!("std", Direct, 2, St, D, addr);
    t[0x1df] = op!("sts", Direct, 2, St, S, addr);
    t[0xdf]  = op!("stu", Direct, 2, St, U, addr);
    t[0x9f]  = op!("stx", Direct, 2, St, X, addr);
    t[0x19f] = op!("sty", Direct, 2, St, Y, addr);

    t[0xb7]  = op!("sta", Extended, 1, St, A, addr);
    t[0xf7]  = op!("stb", Extended, 1, St, B, addr);
    t[0xfd]  = op!("std", Extended, 2, St, D, addr);
    t[0x1ff] = op!("sts", Extended, 2, St, S, addr);
    t[0xff]  = op!("stu", Extended, 2, St, U, addr);
    t[0xbf]  = op!("stx", Extended, 2, St, X, addr);
    t[0x1bf] = op!("sty", Extended, 2, St, Y, addr);

    t[0xa7]  = op!("sta", Indexed, 1, St, A, addr);
    t[0xe7]  = op!("stb", Indexed, 1, St, B, addr);
    t[0xed]  = op!("std", Indexed, 2, St, D, addr);
    t[0x1ef] = op!("sts", Indexed, 2, St, S, addr);
    t[0xef]  = op!("stu", Indexed, 2, St, U, addr);
    t[0xaf]  = op!("stx", Indexed, 2, St, X, addr);
    t[0x1af] = op!("sty", Indexed, 2, St, Y, addr);

    // branches
    t[0x20] = op!("bra", Branch, 1, Bra, A, cond = 0x0);
    t[0x21] = op!("brn", Branch, 1, Bra, A, cond = COND_N);
    t[0x22] = op!("bhi", Branch, 1, Bra, A, cond = COND_HI);
    t[0x23] = op!("bls", Branch, 1, Bra, A, cond = COND_LS);
    t[0x24] = op!("bcc", Branch, 1, Bra, A, cond = COND_CC);
    t[0x25] = op!("bcs", Branch, 1, Bra, A, cond = COND_CS);
    t[0x26] = op!("bne", Branch, 1, Bra, A, cond = COND_NE);
    t[0x27] = op!("beq", Branch, 1, Bra, A, cond = COND_EQ);
    t[0x28] = op!("bvc", Branch, 1, Bra, A, cond = COND_VC);
    t[0x29] = op!("bvs", Branch, 1, Bra, A, cond = COND_VS);
    t[0x2a] = op!("bpl", Branch, 1, Bra, A, cond = COND_PL);
    t[0x2b] = op!("bmi", Branch, 1, Bra, A, cond = COND_MI);
    t[0x2c] = op!("bge", Branch, 1, Bra, A, cond = COND_GE);
    t[0x2d] = op!("blt", Branch, 1, Bra, A, cond = COND_LT);
    t[0x2e] = op!("bgt", Branch, 1, Bra, A, cond = COND_GT);
    t[0x2f] = op!("ble", Branch, 1, Bra, A, cond = COND_LE);
    t[0x8d] = op!("bsr", Branch, 1, Bsr, A, cond = 0x0);

    t[0x16]  = op!("lbra", Branch, 2, Bra, A, cond = 0x0);
    t[0x121] = op!("lbrn", Branch, 2, Bra, A, cond = COND_N);
    t[0x122] = op!("lbhi", Branch, 2, Bra, A, cond = COND_HI);
    t[0x123] = op!("lbls", Branch, 2, Bra, A, cond = COND_LS);
    t[0x124] = op!("lbcc", Branch, 2, Bra, A, cond = COND_CC);
    t[0x125] = op!("lbcs", Branch, 2, Bra, A, cond = COND_CS);
    t[0x126] = op!("lbne", Branch, 2, Bra, A, cond = COND_NE);
    t[0x127] = op!("lbeq", Branch, 2, Bra, A, cond = COND_EQ);
    t[0x128] = op!("lbvc", Branch, 2, Bra, A, cond = COND_VC);
    t[0x129] = op!("lbvs", Branch, 2, Bra, A, cond = COND_VS);
    t[0x12a] = op!("lbpl", Branch, 2, Bra, A, cond = COND_PL);
    t[0x12b] = op!("lbmi", Branch, 2, Bra, A, cond = COND_MI);
    t[0x12c] = op!("lbge", Branch, 2, Bra, A, cond = COND_GE);
    t[0x12d] = op!("lblt", Branch, 2, Bra, A, cond = COND_LT);
    t[0x12e] = op!("lbgt", Branch, 2, Bra, A, cond = COND_GT);
    t[0x12f] = op!("lble", Branch, 2, Bra, A, cond = COND_LE);
    t[0x17]  = op!("lbsr", Branch, 2, Bsr, A, cond = 0x0);

    t[0x0e] = op!("jmp", Direct,   1, Jmp, A, addr);
    t[0x6e] = op!("jmp", Indexed,  1, Jmp, A, addr);
    t[0x7e] = op!("jmp", Extended, 1, Jmp, A, addr);

    t[0x9d] = op!("jsr", Direct,   1, Jsr, A, addr);
    t[0xad] = op!("jsr", Indexed,  1, Jsr, A, addr);
    t[0xbd] = op!("jsr", Extended, 1, Jsr, A, addr);

    t[0x39] = op!("rts", Implied, 1, Rts, A);

    // software interrupts and the return from any interrupt
    t[0x3f]  = op!("swi",  Implied, 1, Swi, A, cond = 1);
    t[0x13f] = op!("swi2", Implied, 1, Swi, A, cond = 2);
    t[0x23f] = op!("swi3", Implied, 1, Swi, A, cond = 3);
    t[0x3b]  = op!("rti",  Implied, 1, Rti, A);
    t[0x3c]  = op!("cwai", Immediate, 1, Cwai, Cc);
    t[0x13]  = op!("sync", Implied, 1, Sync, A);

    t[0x3d] = op!("mul", Implied, 1, Mul, D);
    t[0x19] = op!("daa", Implied, 1, Daa, A);

    t
}

static OPS: [OpDecode; 256 * 3] = build_ops();

/// Base cycle counts per opcode, from the MC6809 datasheet's instruction
/// table, in `build_ops` order. Page-2/3 entries (index 0x1xx/0x2xx) hold
/// their own listed totals, prefix byte included. Entries the datasheet
/// marks "+" (indexed forms, and 4+ LEA) hold the base value: the postbyte
/// penalty is added by `indexed_addr`, which is the only place that knows
/// the mode. PSHS/PULS hold 5 and charge +1 per byte in their exec arms;
/// long conditional branches hold 5 and charge +1 when taken.
#[rustfmt::skip]
const CYCLE_LIST: &[(u16, u8)] = &[
    // add/adc: 8-bit imm 2 / dir 4 / idx 4+ / ext 5, addd two more
    (0x8b, 2), (0xcb, 2), (0xc3, 4), (0x9b, 4), (0xdb, 4), (0xd3, 6),
    (0xab, 4), (0xeb, 4), (0xe3, 6), (0xbb, 5), (0xfb, 5), (0xf3, 7),
    (0x89, 2), (0xc9, 2), (0x99, 4), (0xd9, 4), (0xa9, 4), (0xe9, 4), (0xb9, 5), (0xf9, 5),
    // sub/sbc, same shape
    (0x80, 2), (0xc0, 2), (0x83, 4), (0x90, 4), (0xd0, 4), (0x93, 6),
    (0xa0, 4), (0xe0, 4), (0xa3, 6), (0xb0, 5), (0xf0, 5), (0xb3, 7),
    (0x82, 2), (0xc2, 2), (0x92, 4), (0xd2, 4), (0xa2, 4), (0xe2, 4), (0xb2, 5), (0xf2, 5),
    // cmp: 8-bit as alu; cmpx 4/6/6+/7; the page-2/3 compares one more
    (0x81, 2), (0xc1, 2), (0x91, 4), (0xd1, 4), (0xa1, 4), (0xe1, 4), (0xb1, 5), (0xf1, 5),
    (0x8c, 4), (0x9c, 6), (0xac, 6), (0xbc, 7),
    (0x183, 5), (0x193, 7), (0x1a3, 7), (0x1b3, 8), // cmpd
    (0x18c, 5), (0x19c, 7), (0x1ac, 7), (0x1bc, 8), // cmpy
    (0x283, 5), (0x293, 7), (0x2a3, 7), (0x2b3, 8), // cmpu
    (0x28c, 5), (0x29c, 7), (0x2ac, 7), (0x2bc, 8), // cmps
    // and/bit/eor/or, plus andcc/orcc at 3
    (0x84, 2), (0xc4, 2), (0x94, 4), (0xd4, 4), (0xa4, 4), (0xe4, 4), (0xb4, 5), (0xf4, 5),
    (0x1c, 3), (0x1a, 3),
    (0x85, 2), (0xc5, 2), (0x95, 4), (0xd5, 4), (0xa5, 4), (0xe5, 4), (0xb5, 5), (0xf5, 5),
    (0x88, 2), (0xc8, 2), (0x98, 4), (0xd8, 4), (0xa8, 4), (0xe8, 4), (0xb8, 5), (0xf8, 5),
    (0x8a, 2), (0xca, 2), (0x9a, 4), (0xda, 4), (0xaa, 4), (0xea, 4), (0xba, 5), (0xfa, 5),
    // misc
    (0x12, 2), (0x1e, 8), (0x3a, 3), (0x1f, 6), (0x1d, 2), // nop exg abx tfr sex
    // rmw: register 2, direct 6, indexed 6+, extended 7
    (0x4f, 2), (0x5f, 2), (0x0f, 6), (0x6f, 6), (0x7f, 7), // clr
    (0x43, 2), (0x53, 2), (0x03, 6), (0x63, 6), (0x73, 7), // com
    (0x40, 2), (0x50, 2), (0x00, 6), (0x60, 6), (0x70, 7), // neg
    (0x4a, 2), (0x5a, 2), (0x0a, 6), (0x6a, 6), (0x7a, 7), // dec
    (0x4c, 2), (0x5c, 2), (0x0c, 6), (0x6c, 6), (0x7c, 7), // inc
    (0x48, 2), (0x58, 2), (0x08, 6), (0x68, 6), (0x78, 7), // asl
    (0x47, 2), (0x57, 2), (0x07, 6), (0x67, 6), (0x77, 7), // asr
    (0x44, 2), (0x54, 2), (0x04, 6), (0x64, 6), (0x74, 7), // lsr
    (0x49, 2), (0x59, 2), (0x09, 6), (0x69, 6), (0x79, 7), // rol
    (0x46, 2), (0x56, 2), (0x06, 6), (0x66, 6), (0x76, 7), // ror
    (0x4d, 2), (0x5d, 2), (0x0d, 6), (0x6d, 6), (0x7d, 7), // tst
    // lea 4+, psh/pul 5 plus one per byte
    (0x32, 4), (0x33, 4), (0x30, 4), (0x31, 4),
    (0x34, 5), (0x36, 5), (0x35, 5), (0x37, 5),
    // loads: 8-bit 2/4/4+/5; d/u/x 3/5/5+/6; the page-2 s/y one more
    (0x86, 2), (0xc6, 2), (0xcc, 3), (0x1ce, 4), (0xce, 3), (0x8e, 3), (0x18e, 4),
    (0x96, 4), (0xd6, 4), (0xdc, 5), (0x1de, 6), (0xde, 5), (0x9e, 5), (0x19e, 6),
    (0xa6, 4), (0xe6, 4), (0xec, 5), (0x1ee, 6), (0xee, 5), (0xae, 5), (0x1ae, 6),
    (0xb6, 5), (0xf6, 5), (0xfc, 6), (0x1fe, 7), (0xfe, 6), (0xbe, 6), (0x1be, 7),
    // stores, same shape without the immediate column
    (0x97, 4), (0xd7, 4), (0xdd, 5), (0x1df, 6), (0xdf, 5), (0x9f, 5), (0x19f, 6),
    (0xb7, 5), (0xf7, 5), (0xfd, 6), (0x1ff, 7), (0xff, 6), (0xbf, 6), (0x1bf, 7),
    (0xa7, 4), (0xe7, 4), (0xed, 5), (0x1ef, 6), (0xef, 5), (0xaf, 5), (0x1af, 6),
    // branches: short 3, bsr 7, lbra 5, lbsr 9, long conditionals 5 (+1 taken)
    (0x20, 3), (0x21, 3), (0x22, 3), (0x23, 3), (0x24, 3), (0x25, 3), (0x26, 3), (0x27, 3),
    (0x28, 3), (0x29, 3), (0x2a, 3), (0x2b, 3), (0x2c, 3), (0x2d, 3), (0x2e, 3), (0x2f, 3),
    (0x8d, 7), (0x16, 5), (0x17, 9),
    (0x121, 5), (0x122, 5), (0x123, 5), (0x124, 5), (0x125, 5), (0x126, 5), (0x127, 5),
    (0x128, 5), (0x129, 5), (0x12a, 5), (0x12b, 5), (0x12c, 5), (0x12d, 5), (0x12e, 5), (0x12f, 5),
    // jmp 3/3+/4, jsr 7/7+/8, rts 5
    (0x0e, 3), (0x6e, 3), (0x7e, 4),
    (0x9d, 7), (0xad, 7), (0xbd, 8),
    (0x39, 5),
    // swi 19, swi2/swi3 20; rti 6, charged 9 more when it pulls everything
    (0x3f, 19), (0x13f, 20), (0x23f, 20), (0x3b, 6),
    // cwai 20 for its stacking, sync 4, each up to where it waits
    (0x3c, 20), (0x13, 4),
    // mul 11, daa 2
    (0x3d, 11), (0x19, 2),
];

const fn build_cycles() -> [u8; 256 * 3] {
    let mut c = [0u8; 256 * 3];
    let mut i = 0;
    while i < CYCLE_LIST.len() {
        c[CYCLE_LIST[i].0 as usize] = CYCLE_LIST[i].1;
        i += 1;
    }
    c
}

static CYCLES: [u8; 256 * 3] = build_cycles();

/// What the core is waiting for, if anything: an interrupt after CWAI, any
/// interrupt line after SYNC. A waiting step runs no instruction, and PC
/// is held on the waiting instruction, as the Z80 core holds it on HALT:
/// a breakpoint there is the one that fires every waiting step, not one on
/// the instruction after it.
#[derive(Copy, Clone, Default, PartialEq, Eq, Debug)]
enum Wait {
    #[default]
    Running,
    Cwai,
    Sync,
}

#[derive(Default)]
pub struct Cpu6809 {
    // A and B are the halves of D; the C++ overlays them in a union
    a: u8,
    b: u8,
    x: u16,
    y: u16,
    u: u16,
    s: u16,
    pc: u16,
    dp: u8,
    cc: u8,
    wait: Wait,
    /// The NMI line as last sampled, so the step that sees it asserted
    /// takes the interrupt: the pin is edge-triggered.
    nmi_line: bool,
    /// Clock cycles the last `step()` consumed, for `last_step_cycles`.
    cycles: u32,
}

impl Cpu6809 {
    pub fn new() -> Self {
        Self::default()
    }

    fn d(&self) -> u16 {
        ((self.a as u16) << 8) | self.b as u16
    }

    fn set_d(&mut self, v: u16) {
        self.a = (v >> 8) as u8;
        self.b = v as u8;
    }

    fn get_reg(&self, r: Reg) -> u16 {
        match r {
            Reg::X => self.x,
            Reg::Y => self.y,
            Reg::U => self.u,
            Reg::S => self.s,
            Reg::A => self.a as u16,
            Reg::B => self.b as u16,
            Reg::D => self.d(),
            Reg::Pc => self.pc,
            Reg::Dp => self.dp as u16,
            Reg::Cc => self.cc as u16,
        }
    }

    /// Returns the previous value, as the C++ `PutReg` does -- `exg` needs it.
    fn put_reg(&mut self, r: Reg, val: u16) -> u16 {
        let old = self.get_reg(r);
        match r {
            Reg::X => self.x = val,
            Reg::Y => self.y = val,
            Reg::U => self.u = val,
            Reg::S => self.s = val,
            Reg::A => self.a = val as u8,
            Reg::B => self.b = val as u8,
            Reg::D => self.set_d(val),
            Reg::Pc => self.pc = val,
            Reg::Dp => self.dp = val as u8,
            Reg::Cc => self.cc = val as u8,
        }
        old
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
    fn set_c2(&mut self, r: u32) {
        self.set_cc(CC_C, (r >> 16) & 1 != 0);
    }
    /// NOTE: `result >> 1`, *not* `(a^b^result) >> 1` as the 6800 core uses.
    fn set_v1(&mut self, a: u32, b: u32, r: u32) {
        self.set_cc(CC_V, ((a ^ b ^ r ^ (r >> 1)) >> 7) & 1 != 0);
    }
    fn set_v2(&mut self, a: u32, b: u32, r: u32) {
        self.set_cc(CC_V, ((a ^ b ^ r ^ (r >> 1)) >> 15) & 1 != 0);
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
    fn set_hnzvc1(&mut self, a: u32, b: u32, r: u32) {
        self.set_h(a, b, r);
        self.set_n1(r);
        self.set_z1(r);
        self.set_v1(a, b, r);
        self.set_c1(r);
    }
    fn set_nzvc2(&mut self, a: u32, b: u32, r: u32) {
        self.set_n2(r);
        self.set_z2(r);
        self.set_v2(a, b, r);
        self.set_c2(r);
    }

    fn test_branch_cond(&self, cond: u8) -> bool {
        let c = self.cc_set(CC_C);
        let n = self.cc_set(CC_N);
        let z = self.cc_set(CC_Z);
        let v = self.cc_set(CC_V);
        match cond {
            COND_N => false,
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
            _ => true,
        }
    }

    /// Go to `target` from the instruction at `at`. An instruction that
    /// goes to itself is how a program waits for an interrupt, so it is
    /// only a dead end with both masked.
    fn go(&mut self, at: u16, target: u16) -> StepResult {
        self.pc = target;
        if target == at && self.cc_set(CC_I) && self.cc_set(CC_F) {
            eprintln!("infinite loop detected, aborting cpu");
            return StepResult::InfiniteLoop;
        }
        StepResult::Ok
    }

    // Stack access. Unlike the 6800, pushes *pre*-decrement and pulls start at
    // the current pointer.
    fn push16(&mut self, bus: &mut dyn Bus, stack: Reg, val: u16) {
        let mut sp = self.get_reg(stack);
        sp = sp.wrapping_sub(1);
        bus.write8(sp as u32, (val & 0xff) as u8);
        sp = sp.wrapping_sub(1);
        bus.write8(sp as u32, (val >> 8) as u8);
        self.put_reg(stack, sp);
    }

    fn push8(&mut self, bus: &mut dyn Bus, stack: Reg, val: u8) {
        let sp = self.get_reg(stack).wrapping_sub(1);
        bus.write8(sp as u32, val);
        self.put_reg(stack, sp);
    }

    fn pull16(&mut self, bus: &mut dyn Bus, stack: Reg) -> u16 {
        let mut sp = self.get_reg(stack);
        let hi = bus.read8(sp as u32) as u16;
        sp = sp.wrapping_add(1);
        let lo = bus.read8(sp as u32) as u16;
        sp = sp.wrapping_add(1);
        self.put_reg(stack, sp);
        (hi << 8) | lo
    }

    fn pull8(&mut self, bus: &mut dyn Bus, stack: Reg) -> u8 {
        let sp = self.get_reg(stack);
        let v = bus.read8(sp as u32);
        self.put_reg(stack, sp.wrapping_add(1));
        v
    }

    /// The entire state onto S with E set, as SWI, IRQ and NMI stack it --
    /// PSHS's order, every register: PC, U, Y, X, DP, B, A, then CC on top
    /// so RTI pulls it first and learns from E how much follows.
    fn stack_entire(&mut self, bus: &mut dyn Bus) {
        self.cc |= CC_E;
        let (pc, u, y, x) = (self.pc, self.u, self.y, self.x);
        self.push16(bus, Reg::S, pc);
        self.push16(bus, Reg::S, u);
        self.push16(bus, Reg::S, y);
        self.push16(bus, Reg::S, x);
        let (dp, b, a, cc) = (self.dp, self.b, self.a, self.cc);
        self.push8(bus, Reg::S, dp);
        self.push8(bus, Reg::S, b);
        self.push8(bus, Reg::S, a);
        self.push8(bus, Reg::S, cc);
    }

    /// Take an interrupt through `vector`: stack the entire state or only
    /// PC and CC (FIRQ), unless a CWAI already stacked everything, then
    /// set `mask` in CC. Seven cycles beyond the bytes it stacks -- 19 for
    /// NMI and IRQ, 10 for FIRQ, 7 out of a CWAI.
    fn interrupt(&mut self, bus: &mut dyn Bus, vector: u16, entire: bool, mask: u8) {
        self.cycles = 7;
        if self.wait != Wait::Cwai {
            if entire {
                self.stack_entire(bus);
                self.cycles += 12;
            } else {
                self.cc &= !CC_E;
                let (pc, cc) = (self.pc, self.cc);
                self.push16(bus, Reg::S, pc);
                self.push8(bus, Reg::S, cc);
                self.cycles += 3;
            }
        }
        self.wait = Wait::Running;
        self.cc |= mask;
        self.pc = bus.read16(vector as u32, Endian::Big);
    }

    /// Decimal adjust A after a BCD add: +6 for a low digit past 9 or a
    /// half carry, +0x60 for a high digit past 9 (or one that the low
    /// digit's +6 will carry into) or a carry. C is set by a carry out of
    /// the adjustment and never cleared, since the add before it may have
    /// carried already; N and Z follow the result and V is cleared.
    fn daa(&mut self) {
        let (msn, lsn) = (self.a & 0xf0, self.a & 0x0f);
        let mut adjust = 0u16;
        if lsn > 0x09 || self.cc_set(CC_H) {
            adjust |= 0x06;
        }
        if msn > 0x90 || self.cc_set(CC_C) || (msn > 0x80 && lsn > 0x09) {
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

    fn rmw_read(&mut self, bus: &mut dyn Bus, op: &OpDecode, arg: i32) -> u8 {
        if op.mode == AddrMode::Implied {
            self.get_reg(op.target) as u8
        } else {
            bus.read8(arg as u32)
        }
    }

    /// The C++ `shared_memwrite` label: write back, *then* set N/Z from the
    /// written value.
    fn rmw_write(&mut self, bus: &mut dyn Bus, op: &OpDecode, arg: i32, val: u8) {
        if op.mode == AddrMode::Implied {
            self.put_reg(op.target, val as u16);
        } else if op.width == 1 {
            bus.write8(arg as u32, val);
        } else {
            bus.write16(arg as u32, val as u16, Endian::Big);
        }
        self.set_nz1(val as u32);
    }

    /// Decode an indexed postbyte, returning the effective address. Mutates
    /// the base register for the auto-increment/decrement modes.
    fn indexed_addr(&mut self, bus: &mut dyn Bus, postbyte: u8) -> Option<u16> {
        let mut off: i32 = 0;
        let mut prepostinc: i32 = 0;
        let mut indirect = postbyte & (1 << 4) != 0;
        // The datasheet's per-mode cycle adder -- the "+" in the base
        // table's "4+". Indirection is a flat +3 on top of any mode that
        // has an indirect form, added where `indirect` has settled.
        let mut penalty: u32 = 0;

        #[derive(Copy, Clone, PartialEq)]
        enum Base {
            Reg(Reg),
            Pc,
            Zero,
        }
        let mut base = Base::Reg(match (postbyte >> 5) & 0b11 {
            0 => Reg::X,
            1 => Reg::Y,
            2 => Reg::U,
            _ => Reg::S,
        });

        if postbyte & 0x80 == 0 {
            // 5-bit signed offset; this mode has no indirect form
            off = ((postbyte & 0x1f) as i32) << 27 >> 27;
            indirect = false;
            penalty = 1;
        } else {
            match postbyte & 0xf {
                0x0 => {
                    prepostinc = 1;
                    indirect = false;
                    penalty = 2;
                }
                0x1 => {
                    prepostinc = 2;
                    penalty = 3;
                }
                0x2 => {
                    prepostinc = -1;
                    indirect = false;
                    penalty = 2;
                }
                0x3 => {
                    prepostinc = -2;
                    penalty = 3;
                }
                0x4 => {}
                0x5 => {
                    off = self.b as i8 as i32;
                    penalty = 1;
                }
                0x6 => {
                    off = self.a as i8 as i32;
                    penalty = 1;
                }
                0x8 => {
                    off = bus.read8(self.pc as u32) as i8 as i32;
                    self.pc = self.pc.wrapping_add(1);
                    penalty = 1;
                }
                0x9 => {
                    off = bus.read16(self.pc as u32, Endian::Big) as i16 as i32;
                    self.pc = self.pc.wrapping_add(2);
                    penalty = 4;
                }
                0xb => {
                    off = self.d() as i16 as i32;
                    penalty = 4;
                }
                0xc => {
                    off = bus.read8(self.pc as u32) as i8 as i32;
                    self.pc = self.pc.wrapping_add(1);
                    base = Base::Pc;
                    penalty = 1;
                }
                0xd => {
                    off = bus.read16(self.pc as u32, Endian::Big) as i16 as i32;
                    self.pc = self.pc.wrapping_add(2);
                    base = Base::Pc;
                    penalty = 5;
                }
                0xf => {
                    off = bus.read16(self.pc as u32, Endian::Big) as i16 as i32;
                    self.pc = self.pc.wrapping_add(2);
                    base = Base::Zero;
                    indirect = true;
                    penalty = 2; // [nn] is the datasheet's 5, as 2 + the 3
                }
                // 0x7, 0xa, 0xe are 6309 E/F/W modes; the C++ asserts here
                _ => {
                    eprintln!("unhandled indexed addressing mode");
                    return None;
                }
            }
        }

        self.cycles += penalty + if indirect { 3 } else { 0 };

        let read_base = |cpu: &Self| match base {
            Base::Reg(r) => cpu.get_reg(r),
            Base::Pc => cpu.pc,
            Base::Zero => 0,
        };

        if prepostinc < 0 {
            let v = read_base(self).wrapping_add(prepostinc as u16);
            match base {
                Base::Reg(r) => {
                    self.put_reg(r, v);
                }
                Base::Pc => self.pc = v,
                Base::Zero => {}
            }
        }

        let mut addr = read_base(self).wrapping_add(off as u16);

        if prepostinc > 0 {
            let v = read_base(self).wrapping_add(prepostinc as u16);
            match base {
                Base::Reg(r) => {
                    self.put_reg(r, v);
                }
                Base::Pc => self.pc = v,
                Base::Zero => {}
            }
        }

        if indirect {
            addr = bus.read16(addr as u32, Endian::Big);
        }

        Some(addr)
    }
}

impl Cpu for Cpu6809 {
    /// Both interrupt masks set, as the part comes out of reset: nothing
    /// interrupts a 6809 until its software asks to be interrupted.
    fn reset(&mut self, bus: &mut dyn Bus) {
        *self = Cpu6809::default();
        self.cc = CC_I | CC_F;
        self.pc = bus.read16(0xfffe, Endian::Big);
    }

    fn step(&mut self, bus: &mut dyn Bus) -> StepResult {
        // Interrupts, between instructions: NMI on its edge, then FIRQ and
        // IRQ while unmasked. SYNC ends on any line, masked or not, and a
        // masked one just lets the next instruction run.
        let ints = bus.poll_interrupts(self.cycles);
        let nmi_edge = ints.nmi && !self.nmi_line;
        self.nmi_line = ints.nmi;
        if self.wait == Wait::Sync && (ints.irq || ints.firq || nmi_edge) {
            self.wait = Wait::Running;
            self.pc = self.pc.wrapping_add(1); // past the SYNC it was held on
        }
        if nmi_edge {
            self.interrupt(bus, VEC_NMI, true, CC_I | CC_F);
            return StepResult::Ok;
        }
        if ints.firq && !self.cc_set(CC_F) {
            self.interrupt(bus, VEC_FIRQ, false, CC_I | CC_F);
            return StepResult::Ok;
        }
        if ints.irq && !self.cc_set(CC_I) {
            self.interrupt(bus, VEC_IRQ, true, CC_I);
            return StepResult::Ok;
        }
        if self.wait != Wait::Running {
            // a cycle at a time, so a paced run keeps its clock
            self.cycles = 1;
            return StepResult::Ok;
        }

        let at = self.pc;
        let mut opcode = bus.read8(at as u32) as usize;
        self.pc = self.pc.wrapping_add(1);

        // 0x10 and 0x11 select the second and third opcode pages
        let index = if opcode == 0x10 || opcode == 0x11 {
            let page = if opcode == 0x10 { 0x100 } else { 0x200 };
            opcode = bus.read8(self.pc as u32) as usize;
            self.pc = self.pc.wrapping_add(1);
            opcode + page
        } else {
            opcode
        };

        let op = OPS[index];
        self.cycles = CYCLES[index] as u32;

        if op.op == Op::Bad {
            println!("unhandled opcode {:#04x} at {:#06x}", opcode, self.pc.wrapping_sub(1));
            return StepResult::BadOpcode;
        }

        // ---- addressing mode ----
        let mut arg: i32 = 0;
        match op.mode {
            AddrMode::Implied => {}
            AddrMode::Immediate => {
                if op.width == 1 {
                    arg = bus.read8(self.pc as u32) as i32;
                    self.pc = self.pc.wrapping_add(1);
                } else {
                    arg = bus.read16(self.pc as u32, Endian::Big) as i32;
                    self.pc = self.pc.wrapping_add(2);
                }
            }
            AddrMode::Direct => {
                let low = bus.read8(self.pc as u32) as u16;
                self.pc = self.pc.wrapping_add(1);
                let addr = ((self.dp as u16) << 8) | low;
                arg = if op.calcaddr {
                    addr as i32
                } else if op.width == 1 {
                    bus.read8(addr as u32) as i32
                } else {
                    bus.read16(addr as u32, Endian::Big) as i32
                };
            }
            AddrMode::Extended => {
                let addr = bus.read16(self.pc as u32, Endian::Big);
                self.pc = self.pc.wrapping_add(2);
                arg = if op.calcaddr {
                    addr as i32
                } else if op.width == 1 {
                    bus.read8(addr as u32) as i32
                } else {
                    bus.read16(addr as u32, Endian::Big) as i32
                };
            }
            AddrMode::Branch => {
                if op.width == 1 {
                    arg = bus.read8(self.pc as u32) as i8 as i32;
                    self.pc = self.pc.wrapping_add(1);
                } else {
                    arg = bus.read16(self.pc as u32, Endian::Big) as i16 as i32;
                    self.pc = self.pc.wrapping_add(2);
                }
            }
            AddrMode::Indexed => {
                let postbyte = bus.read8(self.pc as u32);
                self.pc = self.pc.wrapping_add(1);
                let Some(addr) = self.indexed_addr(bus, postbyte) else {
                    return StepResult::BadOpcode;
                };
                arg = if op.calcaddr {
                    addr as i32
                } else if op.width == 1 {
                    bus.read8(addr as u32) as i32
                } else {
                    bus.read16(addr as u32, Endian::Big) as i32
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
                if op.width == 1 {
                    self.set_hnzvc1(a, b, r);
                } else {
                    self.set_nzvc2(a, b, r);
                }
                self.put_reg(op.target, r as u16);
            }

            // Subtract in 32 bits and let the borrow fall out of bit 8/16, the
            // same way `Op::Cmp` below does. The operand must reach
            // `set_v1`/`set_v2` un-negated: those read `b`'s own bit 7/15, so
            // an operand carrying set bits above the width inverts V.
            Op::Sub | Op::Sbc => {
                let a = self.get_reg(op.target) as u32;
                let b = arg as u32;
                let mut r = a.wrapping_sub(b);
                if op.op == Op::Sbc && self.cc_set(CC_C) {
                    r = r.wrapping_sub(1);
                }
                if op.width == 1 {
                    self.set_hnzvc1(a, b, r);
                } else {
                    self.set_nzvc2(a, b, r);
                }
                self.put_reg(op.target, r as u16);
            }

            Op::Cmp => {
                let a = self.get_reg(op.target) as u32;
                let b = arg as u32;
                let r = a.wrapping_sub(b);
                if op.width == 1 {
                    // byte compares set H here, unlike the 6800 core
                    self.set_hnzvc1(a, b, r);
                } else {
                    self.set_nzvc2(a, b, r);
                }
            }

            Op::And | Op::Bit | Op::Eor | Op::Or => {
                let a = self.get_reg(op.target) as u32;
                let b = arg as u32;
                let r = match op.op {
                    Op::And | Op::Bit => a & b,
                    Op::Eor => a ^ b,
                    _ => a | b,
                };
                self.set_nz1(r);
                self.set_cc(CC_V, false);
                if op.op != Op::Bit {
                    // For andcc/orcc the target *is* CC, so this overwrites the
                    // flag writes just made -- leaving cc = old_cc op arg,
                    // which is the intent.
                    self.put_reg(op.target, r as u16);
                }
            }

            Op::Tst => {
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_V, false);
                self.set_nz1(v as u32);
            }

            Op::Clr => {
                self.set_cc(CC_V, false);
                self.set_cc(CC_C, false);
                self.rmw_write(bus, &op, arg, 0);
            }

            Op::Com => {
                let v = !self.rmw_read(bus, &op, arg);
                self.set_cc(CC_V, false);
                self.set_cc(CC_C, true);
                self.rmw_write(bus, &op, arg, v);
            }

            Op::Neg => {
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_V, v == 0x80);
                self.set_cc(CC_C, v != 0x00);
                self.rmw_write(bus, &op, arg, v.wrapping_neg());
            }

            Op::Asl => {
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_V, ((v >> 6) & 1) ^ ((v >> 7) & 1) != 0);
                self.set_cc(CC_C, (v >> 7) & 1 != 0);
                self.rmw_write(bus, &op, arg, v << 1);
            }

            Op::Asr => {
                // no fallthrough here, unlike the 6800 core
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_C, v & 1 != 0);
                self.rmw_write(bus, &op, arg, (v & 0x80) | (v >> 1));
            }

            Op::Lsr => {
                let v = self.rmw_read(bus, &op, arg);
                self.set_cc(CC_C, v & 1 != 0);
                self.rmw_write(bus, &op, arg, v >> 1);
            }

            Op::Rol => {
                let v = self.rmw_read(bus, &op, arg);
                let oldc = self.cc_set(CC_C);
                self.set_cc(CC_V, ((v >> 6) & 1) ^ ((v >> 7) & 1) != 0);
                self.set_cc(CC_C, (v >> 7) & 1 != 0);
                self.rmw_write(bus, &op, arg, (v << 1) | if oldc { 1 } else { 0 });
            }

            Op::Ror => {
                let v = self.rmw_read(bus, &op, arg);
                let oldc = self.cc_set(CC_C);
                self.set_cc(CC_C, v & 1 != 0);
                self.rmw_write(bus, &op, arg, if oldc { 0x80 } else { 0 } | (v >> 1));
            }

            Op::Dec => {
                let v = self.rmw_read(bus, &op, arg).wrapping_sub(1);
                self.set_cc(CC_V, v == 0x7f);
                self.rmw_write(bus, &op, arg, v);
            }

            Op::Inc => {
                let v = self.rmw_read(bus, &op, arg).wrapping_add(1);
                self.set_cc(CC_V, v == 0x80);
                self.rmw_write(bus, &op, arg, v);
            }

            Op::Lea => {
                self.put_reg(op.target, arg as u16);
                // only leax/leay affect Z
                if op.target == Reg::X || op.target == Reg::Y {
                    self.set_z2(arg as u32);
                }
            }

            Op::Abx => {
                let v = self.get_reg(Reg::X).wrapping_add(self.get_reg(Reg::B));
                self.put_reg(Reg::X, v);
            }

            Op::Exg | Op::Tfr => {
                let postbyte = bus.read8(self.pc as u32);
                self.pc = self.pc.wrapping_add(1);

                // Illegal and mismatched-width combinations are not rejected,
                // matching the C++.
                let src = reg_from_nibble(postbyte >> 4);
                let dst = reg_from_nibble(postbyte & 0xf);

                let val = src.map(|r| self.get_reg(r)).unwrap_or(0);
                let olddest = dst.map(|r| self.put_reg(r, val)).unwrap_or(0);

                if op.op == Op::Exg {
                    if let Some(r) = src {
                        self.put_reg(r, olddest);
                    }
                }
            }

            Op::Sex => {
                let v = if self.b & 0x80 != 0 { 0xffu8 } else { 0x00 };
                self.put_reg(Reg::A, v as u16);
                let d = self.d();
                self.set_nz2(d as u32);
            }

            Op::Push => {
                // The postbyte names the registers; pushed high to low. When
                // pushing onto U, the "other" stack register is S and vice
                // versa. One cycle per byte moved, on the table's base 5.
                self.cycles += 2 * (arg as u32 & 0xf0).count_ones() + (arg as u32 & 0x0f).count_ones();
                let stack = op.target;
                let other = if stack == Reg::U { Reg::S } else { Reg::U };
                if arg & 0x80 != 0 {
                    let v = self.pc;
                    self.push16(bus, stack, v);
                }
                if arg & 0x40 != 0 {
                    let v = self.get_reg(other);
                    self.push16(bus, stack, v);
                }
                if arg & 0x20 != 0 {
                    let v = self.y;
                    self.push16(bus, stack, v);
                }
                if arg & 0x10 != 0 {
                    let v = self.x;
                    self.push16(bus, stack, v);
                }
                if arg & 0x08 != 0 {
                    let v = self.dp;
                    self.push8(bus, stack, v);
                }
                if arg & 0x04 != 0 {
                    let v = self.b;
                    self.push8(bus, stack, v);
                }
                if arg & 0x02 != 0 {
                    let v = self.a;
                    self.push8(bus, stack, v);
                }
                if arg & 0x01 != 0 {
                    let v = self.cc;
                    self.push8(bus, stack, v);
                }
            }

            Op::Pull => {
                // one cycle per byte, as for push
                self.cycles += 2 * (arg as u32 & 0xf0).count_ones() + (arg as u32 & 0x0f).count_ones();
                let stack = op.target;
                let other = if stack == Reg::U { Reg::S } else { Reg::U };
                if arg & 0x01 != 0 {
                    self.cc = self.pull8(bus, stack);
                }
                if arg & 0x02 != 0 {
                    self.a = self.pull8(bus, stack);
                }
                if arg & 0x04 != 0 {
                    self.b = self.pull8(bus, stack);
                }
                if arg & 0x08 != 0 {
                    self.dp = self.pull8(bus, stack);
                }
                if arg & 0x10 != 0 {
                    self.x = self.pull16(bus, stack);
                }
                if arg & 0x20 != 0 {
                    self.y = self.pull16(bus, stack);
                }
                if arg & 0x40 != 0 {
                    let v = self.pull16(bus, stack);
                    self.put_reg(other, v);
                }
                if arg & 0x80 != 0 {
                    self.pc = self.pull16(bus, stack);
                }
            }

            Op::Bra => {
                if self.test_branch_cond(op.cond) {
                    result = self.go(at, (self.pc as i32).wrapping_add(arg) as u16);
                    // A taken long *conditional* branch is 6, not its base
                    // 5; LBRA (cond 0, always) really is a flat 5.
                    if op.width == 2 && op.cond != 0 {
                        self.cycles += 1;
                    }
                }
            }

            Op::Bsr => {
                let pc = self.pc;
                self.push16(bus, Reg::S, pc);
                self.pc = (self.pc as i32).wrapping_add(arg) as u16;
            }

            Op::Jmp => result = self.go(at, arg as u16),

            Op::Jsr => {
                let pc = self.pc;
                self.push16(bus, Reg::S, pc);
                self.pc = arg as u16;
            }

            Op::Rts => {
                self.pc = self.pull16(bus, Reg::S);
            }

            // SWI masks both interrupts; SWI2 and SWI3 leave the masks alone
            Op::Swi => {
                self.stack_entire(bus);
                let vector = match op.cond {
                    1 => {
                        self.cc |= CC_I | CC_F;
                        VEC_SWI
                    }
                    2 => VEC_SWI2,
                    _ => VEC_SWI3,
                };
                self.pc = bus.read16(vector as u32, Endian::Big);
            }

            // CC first, then the rest of the entire state if its E says the
            // entry stacked it -- FIRQ stacks only PC and CC, with E clear
            Op::Rti => {
                self.cc = self.pull8(bus, Reg::S);
                if self.cc_set(CC_E) {
                    self.a = self.pull8(bus, Reg::S);
                    self.b = self.pull8(bus, Reg::S);
                    self.dp = self.pull8(bus, Reg::S);
                    self.x = self.pull16(bus, Reg::S);
                    self.y = self.pull16(bus, Reg::S);
                    self.u = self.pull16(bus, Reg::S);
                    self.cycles += 9;
                }
                self.pc = self.pull16(bus, Reg::S);
            }

            // D = A * B unsigned; C is bit 7 of the result, which is what
            // rounds a fixed-point product's high byte
            Op::Mul => {
                let d = self.a as u16 * self.b as u16;
                self.set_d(d);
                self.set_z2(d as u32);
                self.set_cc(CC_C, d & 0x80 != 0);
            }

            Op::Daa => self.daa(),

            // AND the masks with the operand, stack everything, and wait,
            // held on the CWAI: the interrupt that ends it only vectors,
            // so the PC past it that was stacked is the one RTI returns to
            Op::Cwai => {
                self.cc &= arg as u8;
                self.stack_entire(bus);
                self.wait = Wait::Cwai;
                self.pc = self.pc.wrapping_sub(2);
            }

            Op::Sync => {
                self.wait = Wait::Sync;
                self.pc = self.pc.wrapping_sub(1);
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
                    bus.write8(arg as u32, v);
                    self.set_nz1(v as u32);
                } else {
                    let v = self.get_reg(op.target);
                    bus.write16(arg as u32, v, Endian::Big);
                    self.set_nz2(v as u32);
                }
                self.set_cc(CC_V, false);
            }

            Op::Bad => unreachable!("handled before operand fetch"),
        }

        result
    }

    fn last_step_cycles(&self) -> u32 {
        self.cycles
    }

    fn disassemble(&self, peek: &dyn Fn(u32) -> Option<u8>, addr: u32) -> Option<super::Disassembly> {
        super::m6809_dis::disassemble(peek, addr)
    }

    fn save_state(&self, w: &mut crate::snapshot::Writer) -> Result<(), String> {
        let Cpu6809 { a, b, x, y, u, s, pc, dp, cc, wait, nmi_line, cycles } = self;
        for v in [a, b, dp, cc] {
            w.u8(*v);
        }
        for v in [x, y, u, s, pc] {
            w.u16(*v);
        }
        w.u8(match wait {
            Wait::Running => 0,
            Wait::Cwai => 1,
            Wait::Sync => 2,
        });
        w.bool(*nmi_line);
        w.u32(*cycles);
        Ok(())
    }

    fn load_state(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        for v in [&mut self.a, &mut self.b, &mut self.dp, &mut self.cc] {
            *v = r.u8()?;
        }
        for v in [&mut self.x, &mut self.y, &mut self.u, &mut self.s, &mut self.pc] {
            *v = r.u16()?;
        }
        self.wait = match r.u8()? {
            0 => Wait::Running,
            1 => Wait::Cwai,
            2 => Wait::Sync,
            v => return Err(format!("6809: {v} is no wait state")),
        };
        self.nmi_line = r.bool()?;
        self.cycles = r.u32()?;
        Ok(())
    }

    fn pc(&self) -> u32 {
        self.pc as u32
    }

    /// The trace line's registers first; D, which the trace leaves out
    /// because it is A:B, last.
    fn registers(&self) -> Vec<Register> {
        vec![
            Register::new("PC", self.pc, 16),
            Register::new("A", self.a, 8),
            Register::new("B", self.b, 8),
            Register::new("X", self.x, 16),
            Register::new("Y", self.y, 16),
            Register::new("U", self.u, 16),
            Register::new("S", self.s, 16),
            Register::new("DP", self.dp, 8),
            Register::new("CC", self.cc, 8),
            Register::new("D", self.d(), 16),
            Register::new("CWAI", (self.wait == Wait::Cwai) as u8, 1),
            Register::new("SYNC", (self.wait == Wait::Sync) as u8, 1),
        ]
    }

    fn set_register(&mut self, name: &str, value: u32) -> bool {
        let r = match name {
            "PC" => Reg::Pc,
            "A" => Reg::A,
            "B" => Reg::B,
            "X" => Reg::X,
            "Y" => Reg::Y,
            "U" => Reg::U,
            "S" => Reg::S,
            "DP" => Reg::Dp,
            "CC" => Reg::Cc,
            "D" => Reg::D,
            "CWAI" | "SYNC" => {
                let w = if name == "CWAI" { Wait::Cwai } else { Wait::Sync };
                if value & 1 != 0 {
                    self.wait = w;
                } else if self.wait == w {
                    self.wait = Wait::Running;
                }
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
            "A 0x{:02x} B 0x{:02x} D 0x{:04x} X 0x{:04x} Y 0x{:04x} U 0x{:04x} S 0x{:04x} DP 0x{:02x} CC 0x{:02x} ({}{}{}{}{}) PC 0x{:04x}",
            self.a, self.b, self.d(), self.x, self.y, self.u, self.s, self.dp, self.cc,
            if self.cc_set(CC_H) { 'h' } else { ' ' },
            if self.cc_set(CC_N) { 'n' } else { ' ' },
            if self.cc_set(CC_Z) { 'z' } else { ' ' },
            if self.cc_set(CC_V) { 'v' } else { ' ' },
            if self.cc_set(CC_C) { 'c' } else { ' ' },
            self.pc
        );
    }

    fn trace_line(&self, out: &mut dyn Write) -> std::io::Result<()> {
        // the format the C++ Cpu6809::TraceInstruction() emitted, kept
        writeln!(
            out,
            "PC={:04x} A={:02x} B={:02x} X={:04x} Y={:04x} U={:04x} S={:04x} DP={:02x} CC={:02x}",
            self.pc, self.a, self.b, self.x, self.y, self.u, self.s, self.dp, self.cc
        )
    }
}

/// exg/tfr register nibble encoding. Undefined codes read as 0 and discard
/// writes, matching the C++ `default:` arms.
fn reg_from_nibble(n: u8) -> Option<Reg> {
    match n & 0xf {
        0 => Some(Reg::D),
        1 => Some(Reg::X),
        2 => Some(Reg::Y),
        3 => Some(Reg::U),
        4 => Some(Reg::S),
        5 => Some(Reg::Pc),
        8 => Some(Reg::A),
        9 => Some(Reg::B),
        10 => Some(Reg::Cc),
        11 => Some(Reg::Dp),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::testbus::{
        check_set_register, check_state_round_trips, registers_as_trace, run_steps, trace_of, TestBus,
    };

    /// Load a hand-assembled program at 0xe000 and reset into it.
    fn boot(prog: &[u8]) -> (Cpu6809, TestBus) {
        let mut bus = TestBus::new();
        bus.load(0xe000, prog);
        bus.set_reset_vector(0xe000);
        let mut cpu = Cpu6809::new();
        cpu.reset(&mut bus);
        (cpu, bus)
    }

    #[test]
    fn registers_match_the_trace_line() {
        let (mut cpu, _bus) = boot(&[0x12]);
        cpu.a = 0x12;
        cpu.b = 0x34;
        cpu.x = 0xbeef;
        cpu.y = 0xcafe;
        cpu.u = 0x4000;
        cpu.s = 0x7fff;
        cpu.dp = 0x20;
        cpu.cc = 0xd8;
        assert_eq!(registers_as_trace(&cpu, 9), trace_of(&cpu));
        assert_eq!(cpu.pc(), 0xe000);
    }

    #[test]
    fn set_register_round_trips() {
        let (mut cpu, _bus) = boot(&[0x12]);
        check_set_register(
            &mut cpu,
            &[
                ("PC", 0x1234, 0x1234),
                ("A", 0x1ff, 0xff),
                ("B", 0x42, 0x42),
                ("X", 0xbeef, 0xbeef),
                ("Y", 0xcafe, 0xcafe),
                ("U", 0x4000, 0x4000),
                ("S", 0x7fff, 0x7fff),
                ("DP", 0x120, 0x20),
                ("CC", 0x1d8, 0xd8),
                ("D", 0x5678, 0x5678),
                ("CWAI", 1, 1),
                ("SYNC", 1, 1),
                ("SYNC", 0, 0),
            ],
        );
        assert_eq!((cpu.a, cpu.b), (0x56, 0x78), "D is A:B");
    }

    #[test]
    fn reset_loads_pc_from_the_vector() {
        let mut bus = TestBus::new();
        bus.set_reset_vector(0x1234);
        let mut cpu = Cpu6809::new();
        cpu.x = 0xffff;
        cpu.dp = 0xff;
        cpu.reset(&mut bus);
        assert_eq!(cpu.pc, 0x1234);
        assert_eq!((cpu.a, cpu.b, cpu.x, cpu.y, cpu.u, cpu.s), (0, 0, 0, 0, 0, 0));
        assert_eq!(cpu.dp, 0);
    }

    /// Reset sets I and F and nothing else in CC: the part starts with both
    /// interrupts masked.
    #[test]
    fn reset_masks_irq_and_firq() {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6809::new();
        cpu.cc = 0xff;
        cpu.reset(&mut bus);
        assert_eq!(cpu.cc, CC_I | CC_F);
    }

    /// Smoke test: sum four bytes through a post-increment indexed loop.
    /// Covers the 0x10 opcode page, indexed auto-increment, cmpx and a taken
    /// conditional branch.
    #[test]
    fn sums_a_table_with_a_post_increment_loop() {
        #[rustfmt::skip]
        let (mut cpu, mut bus) = boot(&[
            0x10, 0xce, 0x00, 0xff, // e000  lds  #0x00ff
            0x8e, 0x01, 0x00,       // e004  ldx  #0x0100
            0x4f,                   // e007  clra
            0xab, 0x80,             // e008  adda ,x+         <- loop
            0x8c, 0x01, 0x04,       // e00a  cmpx #0x0104
            0x26, 0xf9,             // e00d  bne  loop
            0xb7, 0x02, 0x00,       // e00f  sta  0x0200
        ]);
        bus.load(0x0100, &[0x01, 0x02, 0x03, 0x04]);

        // 3 setup + 4 iterations of 3 + the store
        run_steps(&mut cpu, &mut bus, 16);

        assert_eq!(cpu.a, 0x0a);
        assert_eq!(cpu.x, 0x0104);
        assert_eq!(cpu.s, 0x00ff);
        assert_eq!(cpu.pc, 0xe012);
        assert_eq!(bus.mem[0x0200], 0x0a);
    }

    /// Execute one `lea` at 0xe000 over a known register file. `lea` writes the
    /// effective address straight into a register, so this reads out exactly
    /// what `indexed_addr` computed -- including any base-register mutation.
    fn lea_with(opcode: u8, operand: &[u8], setup: impl FnOnce(&mut Cpu6809)) -> Cpu6809 {
        let mut bus = TestBus::new();
        let mut prog = vec![opcode];
        prog.extend_from_slice(operand);
        bus.load(0xe000, &prog);
        // pointers the indirect modes chase
        bus.load(0x0100, &[0xca, 0xfe]);
        bus.load(0x1234, &[0xbe, 0xef]);

        let mut cpu = Cpu6809::new();
        cpu.x = 0x0100;
        cpu.y = 0x0200;
        cpu.u = 0x0300;
        cpu.s = 0x0400;
        cpu.a = 0x12;
        cpu.b = 0x34;
        cpu.pc = 0xe000;
        setup(&mut cpu);

        assert_eq!(cpu.step(&mut bus), StepResult::Ok);
        cpu
    }

    fn lea(opcode: u8, operand: &[u8]) -> Cpu6809 {
        lea_with(opcode, operand, |_| {})
    }

    const LEAX: u8 = 0x30;
    const LEAU: u8 = 0x33;

    #[test]
    fn indexed_postbytes_compute_the_effective_address() {
        // no offset, and the 5-bit signed offset form
        assert_eq!(lea(LEAU, &[0x84]).u, 0x0100); // ,x
        assert_eq!(lea(LEAU, &[0x05]).u, 0x0105); // 5,x
        assert_eq!(lea(LEAU, &[0x1f]).u, 0x00ff); // -1,x

        // accumulator offsets, sign extended
        assert_eq!(lea(LEAU, &[0x85]).u, 0x0134); // b,x with b = 0x34
        assert_eq!(lea(LEAU, &[0x86]).u, 0x0112); // a,x with a = 0x12
        assert_eq!(lea(LEAU, &[0x8b]).u, 0x1334); // d,x with d = 0x1234
        assert_eq!(lea_with(LEAU, &[0x85], |c| c.b = 0xff).u, 0x00ff); // -1,x

        // 8- and 16-bit constant offsets
        assert_eq!(lea(LEAU, &[0x88, 0x10]).u, 0x0110);
        assert_eq!(lea(LEAU, &[0x88, 0xf0]).u, 0x00f0); // -16,x
        assert_eq!(lea(LEAU, &[0x89, 0x01, 0x00]).u, 0x0200);

        // program-counter relative: the base is PC *after* the offset bytes
        assert_eq!(lea(LEAU, &[0x8c, 0x05]).u, 0xe008);
        assert_eq!(lea(LEAU, &[0x8d, 0x01, 0x00]).u, 0xe104);

        // indirect
        assert_eq!(lea(LEAU, &[0x94]).u, 0xcafe); // [,x] -> the word at 0x0100
        assert_eq!(lea(LEAU, &[0x9f, 0x12, 0x34]).u, 0xbeef); // [0x1234]

        // the other three base registers
        assert_eq!(lea(LEAU, &[0xa4]).u, 0x0200); // ,y
        assert_eq!(lea(LEAU, &[0xe4]).u, 0x0400); // ,s
        assert_eq!(lea(LEAX, &[0xc4]).x, 0x0300); // ,u
    }

    #[test]
    fn indexed_auto_increment_modes_update_the_base_register() {
        let cpu = lea(LEAU, &[0x80]); // ,x+
        assert_eq!((cpu.u, cpu.x), (0x0100, 0x0101));

        let cpu = lea(LEAU, &[0x81]); // ,x++
        assert_eq!((cpu.u, cpu.x), (0x0100, 0x0102));

        // the decrements happen *before* the address is formed
        let cpu = lea(LEAU, &[0x82]); // ,-x
        assert_eq!((cpu.u, cpu.x), (0x00ff, 0x00ff));

        let cpu = lea(LEAU, &[0x83]); // ,--x
        assert_eq!((cpu.u, cpu.x), (0x00fe, 0x00fe));
    }

    /// Pushes go high register to low and pre-decrement; pulls come back in the
    /// mirrored order. Getting either backwards corrupts every subroutine call.
    #[test]
    fn push_and_pull_round_trip_in_postbyte_order() {
        #[rustfmt::skip]
        let (mut cpu, mut bus) = boot(&[
            0x10, 0xce, 0x04, 0x00, // lds  #0x0400
            0x86, 0x11,             // lda  #0x11
            0xc6, 0x22,             // ldb  #0x22
            0x8e, 0x33, 0x44,       // ldx  #0x3344
            0x34, 0x16,             // pshs a,b,x
            0x4f,                   // clra
            0x5f,                   // clrb
            0x8e, 0x00, 0x00,       // ldx  #0x0000
            0x35, 0x16,             // puls a,b,x
        ]);

        run_steps(&mut cpu, &mut bus, 5);
        assert_eq!(cpu.s, 0x03fc);
        assert_eq!(&bus.mem[0x03fc..0x0400], &[0x11, 0x22, 0x33, 0x44]);

        run_steps(&mut cpu, &mut bus, 4);
        assert_eq!((cpu.a, cpu.b, cpu.x), (0x11, 0x22, 0x3344));
        assert_eq!(cpu.s, 0x0400);
    }

    /// `asr` is an arithmetic shift: the sign bit is preserved, and the
    /// operand is read exactly once.
    #[test]
    fn asr_preserves_the_sign_bit_and_reads_its_operand_once() {
        let (mut cpu, mut bus) = boot(&[0x86, 0x80, 0x47]); // lda #0x80 ; asra
        run_steps(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.a, 0xc0);

        let (mut cpu, mut bus) = boot(&[0x77, 0x01, 0x00]); // asr 0x0100
        bus.mem[0x0100] = 0x81;
        bus.watch = Some(0x0100);
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(bus.watch_reads, 1);
        assert_eq!(bus.mem[0x0100], 0xc0);
        assert!(cpu.cc_set(CC_C));
        // N and Z come from the written value, set after the write
        assert!(cpu.cc_set(CC_N));
        assert!(!cpu.cc_set(CC_Z));
    }

    #[test]
    fn exg_swaps_a_pair_and_tfr_copies_one_way() {
        #[rustfmt::skip]
        let (mut cpu, mut bus) = boot(&[
            0xcc, 0x12, 0x34,       // ldd #0x1234
            0x8e, 0x56, 0x78,       // ldx #0x5678
            0x1e, 0x01,             // exg d,x
            0x1f, 0x89,             // tfr a,b
        ]);

        run_steps(&mut cpu, &mut bus, 3);
        assert_eq!((cpu.d(), cpu.x), (0x5678, 0x1234));

        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.a, cpu.b), (0x56, 0x56));
    }

    #[test]
    fn an_unimplemented_opcode_stops_the_run() {
        // 0x01 has no entry on the base page
        let (mut cpu, mut bus) = boot(&[0x01]);
        assert_eq!(cpu.step(&mut bus), StepResult::BadOpcode);
    }

    /// MUL over every operand pair: D is the unsigned product, Z says it is
    /// zero, and C is bit 7 of it.
    #[test]
    fn mul_is_unsigned_with_c_from_bit_7_for_every_operand_pair() {
        let (mut cpu, mut bus) = boot(&[0x3d]);
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                cpu.pc = 0xe000;
                (cpu.a, cpu.b, cpu.cc) = (a, b, 0);
                run_steps(&mut cpu, &mut bus, 1);
                let want = a as u16 * b as u16;
                assert_eq!(cpu.d(), want, "{a} * {b}");
                assert_eq!(cpu.cc_set(CC_Z), want == 0, "{a} * {b}: Z");
                assert_eq!(cpu.cc_set(CC_C), want & 0x80 != 0, "{a} * {b}: C");
                assert_eq!(cpu.last_step_cycles(), 11);
            }
        }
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
                    assert_eq!(cpu.cc_set(CC_C), sum >= 100, "{x} + {y} + {carry}: C");
                    assert_eq!(cpu.cc_set(CC_Z), sum.is_multiple_of(100), "{x} + {y} + {carry}: Z");
                }
            }
        }
    }

    /// SWI stacks the entire state with E set -- PC, U, Y, X, DP, B, A, CC
    /// from the top of memory down -- masks IRQ and FIRQ, and vectors
    /// through 0xfffa; RTI sees E and pulls all of it back in 15 cycles.
    /// SWI2 and SWI3 vector through 0xfff4 and 0xfff2 and leave the masks.
    #[test]
    fn swi_stacks_everything_and_rti_pulls_it_back() {
        let (mut cpu, mut bus) = boot(&[0x3f]); // swi
        bus.load(0xfffa, &[0x12, 0x00]);
        bus.load(0x1200, &[0x3b]); // rti
        (cpu.a, cpu.b, cpu.dp, cpu.x, cpu.y, cpu.u, cpu.s) = (0x11, 0x22, 0x33, 0x4444, 0x5555, 0x6666, 0x8000);
        cpu.cc = CC_N;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.s, cpu.last_step_cycles()), (0x1200, 0x8000 - 12, 19));
        assert_eq!(cpu.cc, CC_N | CC_E | CC_I | CC_F);
        #[rustfmt::skip]
        assert_eq!(&bus.mem[0x8000 - 12..0x8000], &[
            CC_N | CC_E, 0x11, 0x22, 0x33, 0x44, 0x44, 0x55, 0x55, 0x66, 0x66, 0xe0, 0x01,
        ]);
        (cpu.a, cpu.b, cpu.dp, cpu.x, cpu.y, cpu.u) = (0, 0, 0, 0, 0, 0);
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.a, cpu.b, cpu.dp, cpu.x, cpu.y, cpu.u), (0x11, 0x22, 0x33, 0x4444, 0x5555, 0x6666));
        assert_eq!((cpu.pc, cpu.s, cpu.cc, cpu.last_step_cycles()), (0xe001, 0x8000, CC_N | CC_E, 15));

        for (prog, vector, cycles) in [([0x10, 0x3f], 0xfff4u16, 20), ([0x11, 0x3f], 0xfff2, 20)] {
            let (mut cpu, mut bus) = boot(&prog);
            bus.load(vector, &[0x12, 0x34]);
            cpu.cc = 0;
            cpu.s = 0x8000;
            run_steps(&mut cpu, &mut bus, 1);
            assert_eq!((cpu.pc, cpu.cc, cpu.last_step_cycles()), (0x1234, CC_E, cycles));
        }
    }

    /// IRQ stacks the entire state with E set and masks IRQ alone, in 19
    /// cycles; FIRQ stacks PC and CC with E clear and masks both, in 10,
    /// and is taken ahead of IRQ. A masked line is not taken at all.
    #[test]
    fn irq_stacks_everything_and_firq_only_pc_and_cc() {
        let (mut cpu, mut bus) = boot(&[0x12, 0x12]); // nop; nop
        bus.load(0xfff8, &[0x20, 0x00]);
        bus.load(0xfff6, &[0x30, 0x00]);
        cpu.s = 0x8000;
        bus.irq = true;
        bus.firq = true;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.pc, 0xe001, "both masked out of reset: the nop runs");

        cpu.cc = 0;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.s, cpu.last_step_cycles()), (0x3000, 0x8000 - 3, 10), "firq first");
        assert_eq!(cpu.cc, CC_I | CC_F);
        assert_eq!(&bus.mem[0x8000 - 3..0x8000], &[0x00, 0xe0, 0x01], "cc with E clear, then pc");

        let (mut cpu, mut bus) = boot(&[0x12]);
        bus.load(0xfff8, &[0x20, 0x00]);
        (cpu.s, cpu.cc) = (0x8000, CC_F);
        bus.irq = true;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.s, cpu.last_step_cycles()), (0x2000, 0x8000 - 12, 19));
        assert_eq!(cpu.cc, CC_E | CC_I | CC_F, "F was already set; IRQ sets only I");
        assert_eq!(bus.mem[0x8000 - 12], CC_E | CC_F);
    }

    /// NMI is taken on the line's edge, masks or not, and once per edge.
    #[test]
    fn nmi_takes_the_edge_whatever_the_masks() {
        let (mut cpu, mut bus) = boot(&[0x12, 0x12]);
        bus.load(0xfffc, &[0x40, 0x00]);
        bus.load(0x4000, &[0x12, 0x12]);
        cpu.s = 0x8000;
        bus.nmi = true;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.cc, cpu.last_step_cycles()), (0x4000, CC_E | CC_I | CC_F, 19));
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.pc, 0x4001, "the line is still asserted, but there is no new edge");
    }

    /// CWAI ANDs CC with its operand, stacks the entire state and waits a
    /// cycle at a time; the interrupt that ends it only vectors, in 7
    /// cycles, and RTI returns past the CWAI with everything restored.
    #[test]
    fn cwai_stacks_then_waits_and_the_interrupt_only_vectors() {
        let (mut cpu, mut bus) = boot(&[0x3c, 0xef, 0x12]); // cwai #$ef; nop
        bus.load(0xfff8, &[0x20, 0x00]);
        bus.load(0x2000, &[0x3b]); // rti
        (cpu.s, cpu.a) = (0x8000, 0x5a);
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.s, cpu.last_step_cycles()), (0xe000, 0x8000 - 12, 20), "held on the cwai");
        assert_eq!(cpu.cc, CC_E | CC_F, "I cleared by the operand");
        assert_eq!(&bus.mem[0x8000 - 2..0x8000], &[0xe0, 0x02], "the pc past it is stacked");
        run_steps(&mut cpu, &mut bus, 3);
        assert_eq!((cpu.pc, cpu.last_step_cycles(), cpu.wait), (0xe000, 1, Wait::Cwai), "waiting");
        bus.irq = true;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.s, cpu.last_step_cycles()), (0x2000, 0x8000 - 12, 7), "nothing more stacked");
        assert_eq!(cpu.wait, Wait::Running);
        bus.irq = false;
        cpu.a = 0;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.s, cpu.a), (0xe002, 0x8000, 0x5a));
    }

    /// SYNC waits for any line, masked or not. An unmasked one is taken as
    /// usual; a masked one just ends the wait, and the next instruction runs.
    #[test]
    fn sync_waits_for_any_line_and_a_masked_one_lets_it_go_on() {
        let (mut cpu, mut bus) = boot(&[0x13, 0x4c]); // sync; inca
        run_steps(&mut cpu, &mut bus, 3);
        assert_eq!((cpu.pc, cpu.wait), (0xe000, Wait::Sync), "held on the sync");
        bus.irq = true; // I is set out of reset
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.a, cpu.wait), (0xe002, 1, Wait::Running));

        // unmasked, the interrupt is taken, and stacks the pc past the sync
        let (mut cpu, mut bus) = boot(&[0x13, 0x4c]);
        bus.load(0xfff8, &[0x20, 0x00]);
        (cpu.s, cpu.cc) = (0x8000, 0);
        run_steps(&mut cpu, &mut bus, 2);
        bus.irq = true;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.pc, 0x2000);
        assert_eq!(&bus.mem[0x8000 - 2..0x8000], &[0xe0, 0x01]);
    }

    /// A branch or a jump to self ends the run only with both interrupts
    /// masked; otherwise it is a program waiting for one.
    #[test]
    fn a_branch_to_self_is_a_dead_end_only_while_masked() {
        // bra *; lbra *; jmp *; jmp ,x
        for prog in [&[0x20, 0xfe][..], &[0x16, 0xff, 0xfd], &[0x7e, 0xe0, 0x00], &[0x6e, 0x84]] {
            let (mut cpu, mut bus) = boot(prog);
            cpu.x = 0xe000;
            assert_eq!(cpu.step(&mut bus), StepResult::InfiniteLoop, "{prog:02x?}");
            for cc in [0, CC_I, CC_F] {
                cpu.cc = cc;
                assert_eq!(cpu.step(&mut bus), StepResult::Ok, "{prog:02x?}, cc {cc:#04x}");
                assert_eq!(cpu.pc, 0xe000);
            }
        }
    }

    /// A branch or a jump to the instruction after it just goes there,
    /// masked or not.
    #[test]
    fn a_jump_to_the_next_instruction_goes_on() {
        // bra; jmp; jmp 2,x
        for prog in [&[0x20, 0x00][..], &[0x7e, 0xe0, 0x03], &[0x6e, 0x02]] {
            let (mut cpu, mut bus) = boot(prog);
            cpu.x = 0xe000;
            assert_eq!(cpu.step(&mut bus), StepResult::Ok, "{prog:02x?}");
            assert_eq!(cpu.pc, 0xe000 + prog.len() as u16);
        }
    }

    /// An RTI whose CC has E clear -- what FIRQ stacks -- pulls only CC and
    /// PC, in 6 cycles.
    #[test]
    fn rti_with_e_clear_pulls_only_cc_and_pc() {
        let (mut cpu, mut bus) = boot(&[0x3b]);
        cpu.s = 0x7ffd;
        bus.load(0x7ffd, &[CC_Z, 0x12, 0x34]);
        cpu.a = 0x99;
        run_steps(&mut cpu, &mut bus, 1);
        assert_eq!((cpu.pc, cpu.s, cpu.cc, cpu.a, cpu.last_step_cycles()), (0x1234, 0x8000, CC_Z, 0x99, 6));
    }

    /// SUB/SBC set N, Z, V and C exactly as the datasheet's
    /// `V = A7·!M7·!R7 + !A7·M7·R7` and "C set on borrow" say, over every
    /// operand pair and both carry inputs.
    ///
    /// Exhaustive rather than spot-checked because this core's `set_v1` takes
    /// the operand's own bit 7, so a formulation that perturbs the operand
    /// gets V wrong for nearly the whole space while leaving N, Z and C right.
    #[test]
    fn sub_and_sbc_flags_match_the_datasheet_for_every_operand() {
        for m in 0..=0xffu8 {
            for a in 0..=0xffu8 {
                for carry_in in [false, true] {
                    // orcc/andcc the carry ; lda #a ; suba #m (or sbca #m)
                    let prog = [
                        if carry_in { 0x1a } else { 0x1c }, // orcc / andcc
                        if carry_in { 0x01 } else { 0xfe },
                        0x86, a,
                        if carry_in { 0x82 } else { 0x80 }, // sbca / suba
                        m,
                    ];
                    let (mut cpu, mut bus) = boot(&prog);
                    run_steps(&mut cpu, &mut bus, 3);

                    let wide = a as i32 - m as i32 - i32::from(carry_in);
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

    /// `subd` is the same arithmetic a byte wider, through `set_v2`.
    #[test]
    fn subd_flags_match_the_datasheet() {
        for (a, m) in [
            (0x0000u16, 0x0001u16), (0x8000, 0x0001), (0x7fff, 0xffff),
            (0x1234, 0x1234), (0xffff, 0x8000), (0x8000, 0x8000),
            (0x0000, 0x0000), (0x4000, 0xc000),
        ] {
            // ldd #a ; subd #m
            let prog = [
                0xcc, (a >> 8) as u8, a as u8,
                0x83, (m >> 8) as u8, m as u8,
            ];
            let (mut cpu, mut bus) = boot(&prog);
            run_steps(&mut cpu, &mut bus, 2);

            let wide = a as i32 - m as i32;
            let expect = wide as u16;
            let (a15, m15, r15) = (a >> 15, m >> 15, expect >> 15);
            let v = (a15 & !m15 & !r15) | (!a15 & m15 & r15);

            let ctx = format!("d={a:#06x} m={m:#06x}");
            assert_eq!(cpu.get_reg(Reg::D), expect, "{ctx}: result");
            assert_eq!(cpu.cc_set(CC_N), expect & 0x8000 != 0, "{ctx}: N");
            assert_eq!(cpu.cc_set(CC_Z), expect == 0, "{ctx}: Z");
            assert_eq!(cpu.cc_set(CC_V), v & 1 != 0, "{ctx}: V");
            assert_eq!(cpu.cc_set(CC_C), wide < 0, "{ctx}: C");
        }
    }

    /// A snapshot has every field: the registers each with a value of its
    /// own, then each flag and wait alone.
    #[test]
    fn the_state_round_trips_a_snapshot() {
        let state = |(wait, nmi_line)| Cpu6809 {
            a: 1, b: 2, x: 0x0304, y: 0x0506, u: 0x0708, s: 0x090a, pc: 0x0b0c, dp: 13, cc: 14,
            wait,
            nmi_line,
            cycles: 15,
        };
        let states =
            [(Wait::Running, false), (Wait::Running, true), (Wait::Cwai, false), (Wait::Sync, false)].map(state);
        check_state_round_trips(Cpu6809::new, &states);
    }

    // -- cycle counts ---

    /// Every implemented opcode has a nonzero cycle count and every Bad one
    /// a zero, across all three pages. A stray zero would not merely
    /// misprice an instruction: the run loop reads a 0 from
    /// `last_step_cycles` as "this core does not count cycles" and
    /// permanently disables the throttle.
    #[test]
    fn cycles_and_decode_agree_on_what_is_implemented() {
        for i in 0..256 * 3 {
            assert_eq!(OPS[i].op == Op::Bad, CYCLES[i] == 0, "index {i:#05x}");
        }
    }

    /// Representative rows of the datasheet table: the addressing-mode
    /// spread, the page-2/3 totals, and the flow-control counts -- including
    /// the flat LBRA 5 next to the taken long conditional's 6.
    #[test]
    fn cycle_counts_match_the_datasheet() {
        #[rustfmt::skip]
        let cases: &[(&[u8], u32)] = &[
            (&[0x12],                   2), // nop
            (&[0x86, 0x55],             2), // lda #imm
            (&[0x96, 0x20],             4), // lda dir
            (&[0xb6, 0x02, 0x00],       5), // lda ext
            (&[0xcc, 0x12, 0x34],       3), // ldd #imm
            (&[0x10, 0x8e, 0x12, 0x34], 4), // ldy #imm, the page-2 total
            (&[0x10, 0x83, 0x12, 0x34], 5), // cmpd #imm
            (&[0x11, 0x83, 0x12, 0x34], 5), // cmpu #imm
            (&[0x97, 0x20],             4), // sta dir
            (&[0x08, 0x20],             6), // asl dir
            (&[0x7f, 0x02, 0x00],       7), // clr ext
            (&[0x1e, 0x89],             8), // exg a,b
            (&[0x1f, 0x8b],             6), // tfr a,dp
            (&[0x3a],                   3), // abx
            (&[0x1d],                   2), // sex
            (&[0x7e, 0xe1, 0x00],       4), // jmp ext
            (&[0x9d, 0x20],             7), // jsr dir
            (&[0xbd, 0xe1, 0x00],       8), // jsr ext
            (&[0x8d, 0x02],             7), // bsr
            (&[0x17, 0x00, 0x02],       9), // lbsr
            (&[0x39],                   5), // rts
            (&[0x26, 0x02],             3), // bne (taken; short is flat)
            (&[0x27, 0x02],             3), // beq (not taken)
            (&[0x16, 0x00, 0x02],       5), // lbra: always taken, flat 5
            (&[0x10, 0x26, 0x00, 0x02], 6), // lbne taken
            (&[0x10, 0x27, 0x00, 0x02], 5), // lbeq not taken
        ];
        for (prog, cycles) in cases {
            let (mut cpu, mut bus) = boot(prog);
            run_steps(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.last_step_cycles(), *cycles, "bytes {prog:02x?}");
        }
    }

    /// The indexed postbyte's cycle adder, over lda's base 4: every mode,
    /// and the flat +3 for indirection.
    #[test]
    fn indexed_modes_charge_the_datasheet_penalty() {
        #[rustfmt::skip]
        let cases: &[(&[u8], u32)] = &[
            (&[0xa6, 0x84],             4), // lda ,x        +0
            (&[0xa6, 0x02],             5), // lda 2,x       +1 (5-bit)
            (&[0xa6, 0x88, 0x10],       5), // lda n8,x      +1
            (&[0xa6, 0x89, 0x01, 0x00], 8), // lda n16,x     +4
            (&[0xa6, 0x86],             5), // lda a,x       +1
            (&[0xa6, 0x85],             5), // lda b,x       +1
            (&[0xa6, 0x8b],             8), // lda d,x       +4
            (&[0xa6, 0x80],             6), // lda ,x+       +2
            (&[0xa6, 0x81],             7), // lda ,x++      +3
            (&[0xa6, 0x82],             6), // lda ,-x       +2
            (&[0xa6, 0x83],             7), // lda ,--x      +3
            (&[0xa6, 0x8c, 0x10],       5), // lda n8,pc     +1
            (&[0xa6, 0x8d, 0x01, 0x00], 9), // lda n16,pc    +5
            (&[0xa6, 0x94],             7), // lda [,x]      +0+3
            (&[0xa6, 0x98, 0x10],       8), // lda [n8,x]    +1+3
            (&[0xa6, 0x91],            10), // lda [,x++]    +3+3
            (&[0xa6, 0x9f, 0x02, 0x00], 9), // lda [nn]      +5
            (&[0x30, 0x02],             5), // leax 2,x: base 4, +1
        ];
        for (prog, cycles) in cases {
            let (mut cpu, mut bus) = boot(prog);
            run_steps(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.last_step_cycles(), *cycles, "bytes {prog:02x?}");
        }
    }

    /// Push and pull cost their base 5 plus one cycle per byte moved.
    #[test]
    fn push_and_pull_charge_per_byte() {
        #[rustfmt::skip]
        let cases: &[(&[u8], u32)] = &[
            (&[0x34, 0x02],  6), // pshs a: one byte
            (&[0x34, 0x06],  7), // pshs a,b
            (&[0x36, 0x10],  7), // pshu x: two bytes
            (&[0x34, 0xff], 17), // pshs everything: twelve bytes
            (&[0x35, 0x06],  7), // puls a,b
            (&[0x35, 0x80],  7), // puls pc
        ];
        for (prog, cycles) in cases {
            let (mut cpu, mut bus) = boot(prog);
            run_steps(&mut cpu, &mut bus, 1);
            assert_eq!(cpu.last_step_cycles(), *cycles, "bytes {prog:02x?}");
        }
    }
}
