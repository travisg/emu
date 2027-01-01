// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Every opcode of the 6800 and the 6809, in every addressing mode, against
//! a second description of each part.
//!
//! Neither part has a single-step suite to be held to, so this is one: a
//! table per part in the shape of its datasheet's, mnemonic by addressing
//! mode with opcodes and cycles, and a model that carries out a row with the
//! flags from the boolean formulae of Motorola's manuals. It shares no code
//! with the cores, and nothing in it is to be taken from them: a table or a
//! formula copied over would agree with any mistake in it.
//!
//! Each opcode runs 2048 times from a machine state of its own, half corner
//! values and half noise, the operand going through all 256 values with each
//! of H and C. Every register, every byte written and its order, the cycle
//! count and the step's result have to agree. An opcode in neither table has
//! to be refused.
//!
//! Left out, each because the datasheet does not say: the 6800's V after
//! `DAA`, the 6809's H after a subtract or a compare, its undefined indexed
//! postbytes, and `TFR`/`EXG` between registers of different widths.

use super::m6800::Cpu6800;
use super::m6809::Cpu6809;
use super::{Cpu, StepResult};
use crate::bus::Bus;

const C: u8 = 0x01;
const V: u8 = 0x02;
const Z: u8 = 0x04;
const N: u8 = 0x08;
const I: u8 = 0x10;
const H: u8 = 0x20;
const F: u8 = 0x40;
const E: u8 = 0x80;

/// The MC6800's instructions: operation, register (`M` is the operand in
/// memory), then opcode/cycles for immediate, direct, indexed, extended and
/// inherent. A branch's relative mode is in the immediate column.
const MC6800: &str = "
    ADD A 8B/2 9B/3 AB/5 BB/4 -
    ADD B CB/2 DB/3 EB/5 FB/4 -
    ADC A 89/2 99/3 A9/5 B9/4 -
    ADC B C9/2 D9/3 E9/5 F9/4 -
    AND A 84/2 94/3 A4/5 B4/4 -
    AND B C4/2 D4/3 E4/5 F4/4 -
    BIT A 85/2 95/3 A5/5 B5/4 -
    BIT B C5/2 D5/3 E5/5 F5/4 -
    CMP A 81/2 91/3 A1/5 B1/4 -
    CMP B C1/2 D1/3 E1/5 F1/4 -
    EOR A 88/2 98/3 A8/5 B8/4 -
    EOR B C8/2 D8/3 E8/5 F8/4 -
    LD  A 86/2 96/3 A6/5 B6/4 -
    LD  B C6/2 D6/3 E6/5 F6/4 -
    OR  A 8A/2 9A/3 AA/5 BA/4 -
    OR  B CA/2 DA/3 EA/5 FA/4 -
    SUB A 80/2 90/3 A0/5 B0/4 -
    SUB B C0/2 D0/3 E0/5 F0/4 -
    SBC A 82/2 92/3 A2/5 B2/4 -
    SBC B C2/2 D2/3 E2/5 F2/4 -
    ST  A -    97/4 A7/6 B7/5 -
    ST  B -    D7/4 E7/6 F7/5 -
    CPX X 8C/3 9C/4 AC/6 BC/5 -
    LD  X CE/3 DE/4 EE/6 FE/5 -
    LD  S 8E/3 9E/4 AE/6 BE/5 -
    ST  X -    DF/5 EF/7 FF/6 -
    ST  S -    9F/5 AF/7 BF/6 -
    NEG M -    -    60/7 70/6 -
    COM M -    -    63/7 73/6 -
    LSR M -    -    64/7 74/6 -
    ROR M -    -    66/7 76/6 -
    ASR M -    -    67/7 77/6 -
    ASL M -    -    68/7 78/6 -
    ROL M -    -    69/7 79/6 -
    DEC M -    -    6A/7 7A/6 -
    INC M -    -    6C/7 7C/6 -
    TST M -    -    6D/7 7D/6 -
    CLR M -    -    6F/7 7F/6 -
    NEG A -    -    -    -    40/2
    COM A -    -    -    -    43/2
    LSR A -    -    -    -    44/2
    ROR A -    -    -    -    46/2
    ASR A -    -    -    -    47/2
    ASL A -    -    -    -    48/2
    ROL A -    -    -    -    49/2
    DEC A -    -    -    -    4A/2
    INC A -    -    -    -    4C/2
    TST A -    -    -    -    4D/2
    CLR A -    -    -    -    4F/2
    NEG B -    -    -    -    50/2
    COM B -    -    -    -    53/2
    LSR B -    -    -    -    54/2
    ROR B -    -    -    -    56/2
    ASR B -    -    -    -    57/2
    ASL B -    -    -    -    58/2
    ROL B -    -    -    -    59/2
    DEC B -    -    -    -    5A/2
    INC B -    -    -    -    5C/2
    TST B -    -    -    -    5D/2
    CLR B -    -    -    -    5F/2
    ABA A -    -    -    -    1B/2
    SBA A -    -    -    -    10/2
    CBA A -    -    -    -    11/2
    TAB B -    -    -    -    16/2
    TBA A -    -    -    -    17/2
    DAA A -    -    -    -    19/2
    TAP A -    -    -    -    06/2
    TPA A -    -    -    -    07/2
    PSH A -    -    -    -    36/4
    PSH B -    -    -    -    37/4
    PUL A -    -    -    -    32/4
    PUL B -    -    -    -    33/4
    INX X -    -    -    -    08/4
    DEX X -    -    -    -    09/4
    INS S -    -    -    -    31/4
    DES S -    -    -    -    34/4
    TSX X -    -    -    -    30/4
    TXS S -    -    -    -    35/4
    CLV - -    -    -    -    0A/2
    SEV - -    -    -    -    0B/2
    CLC - -    -    -    -    0C/2
    SEC - -    -    -    -    0D/2
    CLI - -    -    -    -    0E/2
    SEI - -    -    -    -    0F/2
    NOP - -    -    -    -    01/2
    BRA - 20/4 -    -    -    -
    BHI - 22/4 -    -    -    -
    BLS - 23/4 -    -    -    -
    BCC - 24/4 -    -    -    -
    BCS - 25/4 -    -    -    -
    BNE - 26/4 -    -    -    -
    BEQ - 27/4 -    -    -    -
    BVC - 28/4 -    -    -    -
    BVS - 29/4 -    -    -    -
    BPL - 2A/4 -    -    -    -
    BMI - 2B/4 -    -    -    -
    BGE - 2C/4 -    -    -    -
    BLT - 2D/4 -    -    -    -
    BGT - 2E/4 -    -    -    -
    BLE - 2F/4 -    -    -    -
    BSR - 8D/8 -    -    -    -
    JMP - -    -    6E/4 7E/3 -
    JSR - -    -    AD/8 BD/9 -
    RTS - -    -    -    -    39/5
    RTI - -    -    -    -    3B/10
    WAI - -    -    -    -    3E/9
    SWI - -    -    -    -    3F/12
";

/// The MC6809's, in the same columns, a prefix byte with its opcode. An
/// indexed count is the datasheet's base, before the postbyte's; a `PSH` or
/// `PUL`, an `RTI` and a long branch are likewise before what they add.
const MC6809: &str = "
    ADD A 8B/2 9B/4 AB/4 BB/5 -
    ADD B CB/2 DB/4 EB/4 FB/5 -
    ADD D C3/4 D3/6 E3/6 F3/7 -
    ADC A 89/2 99/4 A9/4 B9/5 -
    ADC B C9/2 D9/4 E9/4 F9/5 -
    AND A 84/2 94/4 A4/4 B4/5 -
    AND B C4/2 D4/4 E4/4 F4/5 -
    BIT A 85/2 95/4 A5/4 B5/5 -
    BIT B C5/2 D5/4 E5/4 F5/5 -
    CMP A 81/2 91/4 A1/4 B1/5 -
    CMP B C1/2 D1/4 E1/4 F1/5 -
    CMP D 1083/5 1093/7 10A3/7 10B3/8 -
    CMP S 118C/5 119C/7 11AC/7 11BC/8 -
    CMP U 1183/5 1193/7 11A3/7 11B3/8 -
    CMP X 8C/4 9C/6 AC/6 BC/7 -
    CMP Y 108C/5 109C/7 10AC/7 10BC/8 -
    EOR A 88/2 98/4 A8/4 B8/5 -
    EOR B C8/2 D8/4 E8/4 F8/5 -
    LD  A 86/2 96/4 A6/4 B6/5 -
    LD  B C6/2 D6/4 E6/4 F6/5 -
    LD  D CC/3 DC/5 EC/5 FC/6 -
    LD  S 10CE/4 10DE/6 10EE/6 10FE/7 -
    LD  U CE/3 DE/5 EE/5 FE/6 -
    LD  X 8E/3 9E/5 AE/5 BE/6 -
    LD  Y 108E/4 109E/6 10AE/6 10BE/7 -
    OR  A 8A/2 9A/4 AA/4 BA/5 -
    OR  B CA/2 DA/4 EA/4 FA/5 -
    SUB A 80/2 90/4 A0/4 B0/5 -
    SUB B C0/2 D0/4 E0/4 F0/5 -
    SUB D 83/4 93/6 A3/6 B3/7 -
    SBC A 82/2 92/4 A2/4 B2/5 -
    SBC B C2/2 D2/4 E2/4 F2/5 -
    ST  A -    97/4 A7/4 B7/5 -
    ST  B -    D7/4 E7/4 F7/5 -
    ST  D -    DD/5 ED/5 FD/6 -
    ST  S -    10DF/6 10EF/6 10FF/7 -
    ST  U -    DF/5 EF/5 FF/6 -
    ST  X -    9F/5 AF/5 BF/6 -
    ST  Y -    109F/6 10AF/6 10BF/7 -
    NEG M -    00/6 60/6 70/7 -
    COM M -    03/6 63/6 73/7 -
    LSR M -    04/6 64/6 74/7 -
    ROR M -    06/6 66/6 76/7 -
    ASR M -    07/6 67/6 77/7 -
    ASL M -    08/6 68/6 78/7 -
    ROL M -    09/6 69/6 79/7 -
    DEC M -    0A/6 6A/6 7A/7 -
    INC M -    0C/6 6C/6 7C/7 -
    TST M -    0D/6 6D/6 7D/7 -
    CLR M -    0F/6 6F/6 7F/7 -
    NEG A -    -    -    -    40/2
    COM A -    -    -    -    43/2
    LSR A -    -    -    -    44/2
    ROR A -    -    -    -    46/2
    ASR A -    -    -    -    47/2
    ASL A -    -    -    -    48/2
    ROL A -    -    -    -    49/2
    DEC A -    -    -    -    4A/2
    INC A -    -    -    -    4C/2
    TST A -    -    -    -    4D/2
    CLR A -    -    -    -    4F/2
    NEG B -    -    -    -    50/2
    COM B -    -    -    -    53/2
    LSR B -    -    -    -    54/2
    ROR B -    -    -    -    56/2
    ASR B -    -    -    -    57/2
    ASL B -    -    -    -    58/2
    ROL B -    -    -    -    59/2
    DEC B -    -    -    -    5A/2
    INC B -    -    -    -    5C/2
    TST B -    -    -    -    5D/2
    CLR B -    -    -    -    5F/2
    DAA A -    -    -    -    19/2
    SEX A -    -    -    -    1D/2
    ABX X -    -    -    -    3A/3
    MUL D -    -    -    -    3D/11
    NOP - -    -    -    -    12/2
    ORCC  - 1A/3 -   -    -    -
    ANDCC - 1C/3 -   -    -    -
    EXG - 1E/8 -    -    -    -
    TFR - 1F/6 -    -    -    -
    LEA X -    -    30/4 -    -
    LEA Y -    -    31/4 -    -
    LEA S -    -    32/4 -    -
    LEA U -    -    33/4 -    -
    PSH S 34/5 -    -    -    -
    PUL S 35/5 -    -    -    -
    PSH U 36/5 -    -    -    -
    PUL U 37/5 -    -    -    -
    BRA - 20/3 -    -    -    -
    BRN - 21/3 -    -    -    -
    BHI - 22/3 -    -    -    -
    BLS - 23/3 -    -    -    -
    BCC - 24/3 -    -    -    -
    BCS - 25/3 -    -    -    -
    BNE - 26/3 -    -    -    -
    BEQ - 27/3 -    -    -    -
    BVC - 28/3 -    -    -    -
    BVS - 29/3 -    -    -    -
    BPL - 2A/3 -    -    -    -
    BMI - 2B/3 -    -    -    -
    BGE - 2C/3 -    -    -    -
    BLT - 2D/3 -    -    -    -
    BGT - 2E/3 -    -    -    -
    BLE - 2F/3 -    -    -    -
    BSR - 8D/7 -    -    -    -
    LBRA - 16/5 -   -    -    -
    LBSR - 17/9 -   -    -    -
    LBRN - 1021/5 - -    -    -
    LBHI - 1022/5 - -    -    -
    LBLS - 1023/5 - -    -    -
    LBCC - 1024/5 - -    -    -
    LBCS - 1025/5 - -    -    -
    LBNE - 1026/5 - -    -    -
    LBEQ - 1027/5 - -    -    -
    LBVC - 1028/5 - -    -    -
    LBVS - 1029/5 - -    -    -
    LBPL - 102A/5 - -    -    -
    LBMI - 102B/5 - -    -    -
    LBGE - 102C/5 - -    -    -
    LBLT - 102D/5 - -    -    -
    LBGT - 102E/5 - -    -    -
    LBLE - 102F/5 - -    -    -
    JMP - -    0E/3 6E/3 7E/4 -
    JSR - -    9D/7 AD/7 BD/8 -
    RTS - -    -    -    -    39/5
    RTI - -    -    -    -    3B/6
    CWAI - 3C/20 -  -    -    -
    SYNC - -   -    -    -    13/4
    SWI  - -   -    -    -    3F/19
    SWI2 - -   -    -    -    103F/20
    SWI3 - -   -    -    -    113F/20
";

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Part {
    M6800,
    M6809,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Mode {
    Imm,
    Dir,
    Idx,
    Ext,
    Inh,
}

#[derive(Debug)]
struct Row {
    op: &'static str,
    reg: char,
    mode: Mode,
    opcode: u16,
    cycles: u32,
}

fn rows(table: &'static str) -> Vec<Row> {
    let mut out = Vec::new();
    for line in table.lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(f.len(), 7, "row '{line}'");
        for (cell, mode) in f[2..].iter().zip([Mode::Imm, Mode::Dir, Mode::Idx, Mode::Ext, Mode::Inh]) {
            if let Some((opcode, cycles)) = cell.split_once('/') {
                out.push(Row {
                    op: f[0],
                    reg: f[1].chars().next().unwrap(),
                    mode,
                    opcode: u16::from_str_radix(opcode, 16).unwrap(),
                    cycles: cycles.parse().unwrap(),
                });
            }
        }
    }
    out
}

/// Both parts' registers; the 6800 has no Y, U or DP.
#[derive(Copy, Clone, Default, PartialEq, Eq, Debug)]
struct Regs {
    a: u8,
    b: u8,
    x: u16,
    y: u16,
    u: u16,
    s: u16,
    dp: u8,
    cc: u8,
    pc: u16,
}

impl Regs {
    fn get(&self, r: char) -> u16 {
        match r {
            'A' => self.a as u16,
            'B' => self.b as u16,
            'D' => u16::from_be_bytes([self.a, self.b]),
            'X' => self.x,
            'Y' => self.y,
            'U' => self.u,
            'S' => self.s,
            'P' => self.pc,
            'C' => self.cc as u16,
            'd' => self.dp as u16,
            _ => panic!("register '{r}'"),
        }
    }

    fn set(&mut self, r: char, v: u16) {
        match r {
            'A' => self.a = v as u8,
            'B' => self.b = v as u8,
            'D' => [self.a, self.b] = v.to_be_bytes(),
            'X' => self.x = v,
            'Y' => self.y = v,
            'U' => self.u = v,
            'S' => self.s = v,
            'P' => self.pc = v,
            'C' => self.cc = v as u8,
            'd' => self.dp = v as u8,
            _ => panic!("register '{r}'"),
        }
    }
}

/// `TFR` and `EXG`'s register codes, those of one width together.
const WIDE: [(u8, char); 6] = [(0, 'D'), (1, 'X'), (2, 'Y'), (3, 'U'), (4, 'S'), (5, 'P')];
const NARROW: [(u8, char); 4] = [(8, 'A'), (9, 'B'), (10, 'C'), (11, 'd')];

fn coded(code: u8) -> char {
    WIDE.iter().chain(&NARROW).find(|r| r.0 == code).unwrap().1
}

/// One instruction carried out as the manual describes it.
struct Model<'a> {
    part: Part,
    r: Regs,
    mem: &'a [u8],
    writes: Vec<(u16, u8)>,
    cycles: u32,
    /// The flags the manual leaves undefined, not to be compared.
    undefined: u8,
    result: StepResult,
}

impl Model<'_> {
    fn read(&self, addr: u16) -> u8 {
        let written = self.writes.iter().rev().find(|w| w.0 == addr);
        written.map_or(self.mem[addr as usize], |w| w.1)
    }

    fn read16(&self, addr: u16) -> u16 {
        u16::from_be_bytes([self.read(addr), self.read(addr.wrapping_add(1))])
    }

    fn write16(&mut self, addr: u16, v: u16) {
        let [hi, lo] = v.to_be_bytes();
        self.writes.push((addr, hi));
        self.writes.push((addr.wrapping_add(1), lo));
    }

    fn fetch(&mut self) -> u8 {
        let v = self.read(self.r.pc);
        self.r.pc = self.r.pc.wrapping_add(1);
        v
    }

    fn fetch16(&mut self) -> u16 {
        u16::from_be_bytes([self.fetch(), self.fetch()])
    }

    /// The 6800's stack pointer is at the next free byte, the 6809's at the
    /// last one used.
    fn push(&mut self, stack: char, v: u8) {
        let sp = self.r.get(stack);
        let below = sp.wrapping_sub(1);
        self.writes.push((if self.part == Part::M6800 { sp } else { below }, v));
        self.r.set(stack, below);
    }

    fn pull(&mut self, stack: char) -> u8 {
        let sp = self.r.get(stack);
        let above = sp.wrapping_add(1);
        self.r.set(stack, above);
        self.read(if self.part == Part::M6800 { above } else { sp })
    }

    fn push16(&mut self, stack: char, v: u16) {
        let [hi, lo] = v.to_be_bytes();
        self.push(stack, lo);
        self.push(stack, hi);
    }

    fn pull16(&mut self, stack: char) -> u16 {
        u16::from_be_bytes([self.pull(stack), self.pull(stack)])
    }

    fn flag(&mut self, bit: u8, on: bool) {
        self.r.cc = if on { self.r.cc | bit } else { self.r.cc & !bit };
    }

    fn nz(&mut self, v: u8) {
        self.flag(N, v & 0x80 != 0);
        self.flag(Z, v == 0);
    }

    fn nz16(&mut self, v: u16) {
        self.flag(N, v & 0x8000 != 0);
        self.flag(Z, v == 0);
    }

    /// V and C of `x + m = r`, from the sign bits:
    /// `V = X·M·!R + !X·!M·R` and `C = X·M + M·!R + !R·X`.
    fn add_vc(&mut self, x: bool, m: bool, r: bool) {
        self.flag(V, (x && m && !r) || (!x && !m && r));
        self.flag(C, (x && m) || (m && !r) || (!r && x));
    }

    /// V and C of `x - m = r`:
    /// `V = X·!M·!R + !X·M·R` and `C = !X·M + M·R + R·!X`.
    fn sub_vc(&mut self, x: bool, m: bool, r: bool) {
        self.flag(V, (x && !m && !r) || (!x && m && r));
        self.flag(C, (!x && m) || (m && r) || (r && !x));
    }

    fn add(&mut self, x: u8, m: u8, carry: u8) -> u8 {
        let r = x.wrapping_add(m).wrapping_add(carry);
        let bit = |v: u8, n: u8| v >> n & 1 != 0;
        let (x3, m3, r3) = (bit(x, 3), bit(m, 3), bit(r, 3));
        self.flag(H, (x3 && m3) || (m3 && !r3) || (!r3 && x3));
        self.nz(r);
        self.add_vc(bit(x, 7), bit(m, 7), bit(r, 7));
        r
    }

    fn sub(&mut self, x: u8, m: u8, borrow: u8) -> u8 {
        let r = x.wrapping_sub(m).wrapping_sub(borrow);
        self.nz(r);
        self.sub_vc(x >= 0x80, m >= 0x80, r >= 0x80);
        if self.part == Part::M6809 {
            self.undefined |= H;
        }
        r
    }

    /// The operations on one operand, in a register or in memory.
    fn unary(&mut self, op: &str, m: u8) -> u8 {
        let carry = self.r.cc & C;
        let m800 = self.part == Part::M6800;
        let r = match op {
            "NEG" => 0u8.wrapping_sub(m),
            "COM" => 0xff - m,
            "LSR" => m / 2,
            "ROR" => m / 2 + carry * 0x80,
            "ASR" => m / 2 + (m & 0x80),
            "ASL" => m.wrapping_mul(2),
            "ROL" => m.wrapping_mul(2) + carry,
            "DEC" => m.wrapping_sub(1),
            "INC" => m.wrapping_add(1),
            "TST" => m,
            "CLR" => 0,
            _ => panic!("unary '{op}'"),
        };
        self.nz(r);
        match op {
            "NEG" => {
                self.flag(V, m == 0x80);
                self.flag(C, m != 0);
            }
            "COM" => {
                self.flag(V, false);
                self.flag(C, true);
            }
            // V is N xor C after any of the 6800's shifts; the 6809's
            // shifts to the right leave it alone
            "LSR" | "ROR" | "ASR" => {
                self.flag(C, m % 2 == 1);
                if m800 {
                    self.flag(V, (r >= 0x80) != (m % 2 == 1));
                }
            }
            "ASL" | "ROL" => {
                self.flag(C, m >= 0x80);
                self.flag(V, (r >= 0x80) != (m >= 0x80));
            }
            "DEC" => self.flag(V, m == 0x80),
            "INC" => self.flag(V, m == 0x7f),
            // TST clears C on the 6800 alone
            "TST" => {
                self.flag(V, false);
                if m800 {
                    self.flag(C, false);
                }
            }
            _ => {
                self.flag(V, false);
                self.flag(C, false);
            }
        }
        r
    }

    /// The manuals' table of corrections for an adjustment after an add.
    fn daa(&mut self) {
        let (hi, lo) = (self.r.a >> 4, self.r.a & 0xf);
        let (c, h) = (self.r.cc & C != 0, self.r.cc & H != 0);
        let low = h || lo >= 10;
        let high = c || hi >= 10 || (hi == 9 && lo >= 10);
        self.r.a = self.r.a.wrapping_add(if low { 0x06 } else { 0 } + if high { 0x60 } else { 0 });
        self.nz(self.r.a);
        self.flag(C, high);
        self.flag(V, false);
        if self.part == Part::M6800 {
            self.undefined |= V;
        }
    }

    fn taken(&self, cond: &str) -> bool {
        let on = |bit: u8| self.r.cc & bit != 0;
        match cond {
            "RA" => true,
            "RN" => false,
            "HI" => !on(C) && !on(Z),
            "LS" => on(C) || on(Z),
            "CC" => !on(C),
            "CS" => on(C),
            "NE" => !on(Z),
            "EQ" => on(Z),
            "VC" => !on(V),
            "VS" => on(V),
            "PL" => !on(N),
            "MI" => on(N),
            "GE" => on(N) == on(V),
            "LT" => on(N) != on(V),
            "GT" => !on(Z) && on(N) == on(V),
            "LE" => on(Z) || on(N) != on(V),
            _ => panic!("condition '{cond}'"),
        }
    }

    /// Go to `target` from the instruction at `at`. Going to itself is a
    /// dead end when every interrupt is masked.
    fn go(&mut self, at: u16, target: u16) {
        let masks = if self.part == Part::M6800 { I } else { I | F };
        if target == at && self.r.cc & masks == masks {
            self.result = StepResult::InfiniteLoop;
        }
        self.r.pc = target;
    }

    /// The 6809's postbyte: the address, and the cycles it adds.
    fn indexed_6809(&mut self) -> u16 {
        let post = self.fetch();
        let base = ['X', 'Y', 'U', 'S'][(post >> 5 & 3) as usize];
        let at = self.r.get(base);
        if post < 0x80 {
            self.cycles += 1;
            let n = (post & 0x1f) as u16;
            return at.wrapping_add(if n < 16 { n } else { n.wrapping_sub(32) });
        }
        let signed = |v: u8| v as i8 as u16;
        let (addr, extra) = match post & 0xf {
            0x0 => {
                self.r.set(base, at.wrapping_add(1));
                (at, 2)
            }
            0x1 => {
                self.r.set(base, at.wrapping_add(2));
                (at, 3)
            }
            0x2 => {
                self.r.set(base, at.wrapping_sub(1));
                (at.wrapping_sub(1), 2)
            }
            0x3 => {
                self.r.set(base, at.wrapping_sub(2));
                (at.wrapping_sub(2), 3)
            }
            0x4 => (at, 0),
            0x5 => (at.wrapping_add(signed(self.r.b)), 1),
            0x6 => (at.wrapping_add(signed(self.r.a)), 1),
            0x8 => (at.wrapping_add(signed(self.fetch())), 1),
            0x9 => (at.wrapping_add(self.fetch16()), 4),
            0xb => (at.wrapping_add(self.r.get('D')), 4),
            0xc => {
                let n = signed(self.fetch());
                (self.r.pc.wrapping_add(n), 1)
            }
            0xd => {
                let n = self.fetch16();
                (self.r.pc.wrapping_add(n), 5)
            }
            0xf => (self.fetch16(), 2),
            _ => panic!("postbyte {post:02x}"),
        };
        self.cycles += extra;
        if post & 0x10 == 0 {
            return addr;
        }
        self.cycles += 3;
        self.read16(addr)
    }

    fn address(&mut self, mode: Mode) -> u16 {
        match (mode, self.part) {
            (Mode::Dir, _) => u16::from_be_bytes([self.r.dp, self.fetch()]),
            (Mode::Ext, _) => self.fetch16(),
            (Mode::Idx, Part::M6800) => {
                let n = self.fetch();
                self.r.x.wrapping_add(n as u16)
            }
            (Mode::Idx, Part::M6809) => self.indexed_6809(),
            _ => panic!("{mode:?} has no address"),
        }
    }

    fn operand(&mut self, mode: Mode) -> u8 {
        if mode == Mode::Imm {
            return self.fetch();
        }
        let addr = self.address(mode);
        self.read(addr)
    }

    fn operand16(&mut self, mode: Mode) -> u16 {
        if mode == Mode::Imm {
            return self.fetch16();
        }
        let addr = self.address(mode);
        self.read16(addr)
    }

    /// The whole machine on the stack, as an interrupt leaves it.
    fn stack_all(&mut self) {
        let r = self.r;
        self.push16('S', r.pc);
        if self.part == Part::M6800 {
            self.push16('S', r.x);
            self.push('S', r.a);
            self.push('S', r.b);
            self.push('S', r.cc | 0xc0);
        } else {
            self.r.cc |= E;
            self.push16('S', r.u);
            self.push16('S', r.y);
            self.push16('S', r.x);
            self.push('S', r.dp);
            self.push('S', r.b);
            self.push('S', r.a);
            self.push('S', r.cc | E);
        }
    }

    fn step(&mut self, row: &Row) {
        let at = self.r.pc;
        self.cycles = row.cycles;
        self.fetch();
        if row.opcode > 0xff {
            self.fetch();
        }
        let (mode, reg) = (row.mode, row.reg);
        let wide = matches!(reg, 'D' | 'X' | 'Y' | 'U' | 'S');
        match row.op {
            "LD" if wide => {
                let v = self.operand16(mode);
                self.nz16(v);
                self.flag(V, false);
                self.r.set(reg, v);
            }
            "ST" if wide => {
                let addr = self.address(mode);
                let v = self.r.get(reg);
                self.write16(addr, v);
                self.nz16(v);
                self.flag(V, false);
            }
            "ADD" if wide => {
                let m = self.operand16(mode);
                let x = self.r.get(reg);
                let r = x.wrapping_add(m);
                self.nz16(r);
                self.add_vc(x >= 0x8000, m >= 0x8000, r >= 0x8000);
                self.r.set(reg, r);
            }
            "SUB" | "CMP" if wide => {
                let m = self.operand16(mode);
                let x = self.r.get(reg);
                let r = x.wrapping_sub(m);
                self.nz16(r);
                self.sub_vc(x >= 0x8000, m >= 0x8000, r >= 0x8000);
                if row.op == "SUB" {
                    self.r.set(reg, r);
                }
            }
            // N and V are the high bytes' alone and C is left
            "CPX" => {
                let m = self.operand16(mode);
                let carry = self.r.cc & C != 0;
                let [xh, xl] = self.r.x.to_be_bytes();
                let [mh, ml] = m.to_be_bytes();
                self.sub(xh, mh, 0);
                self.flag(Z, xh == mh && xl == ml);
                self.flag(C, carry);
            }
            "LD" | "AND" | "BIT" | "OR" | "EOR" => {
                let m = self.operand(mode);
                let x = self.r.get(reg) as u8;
                let r = match row.op {
                    "LD" => m,
                    "AND" | "BIT" => x & m,
                    "OR" => x | m,
                    _ => x ^ m,
                };
                self.nz(r);
                self.flag(V, false);
                if row.op != "BIT" {
                    self.r.set(reg, r as u16);
                }
            }
            "ST" => {
                let addr = self.address(mode);
                let v = self.r.get(reg) as u8;
                self.writes.push((addr, v));
                self.nz(v);
                self.flag(V, false);
            }
            "ADD" | "ADC" => {
                let m = self.operand(mode);
                let carry = if row.op == "ADC" { self.r.cc & C } else { 0 };
                let r = self.add(self.r.get(reg) as u8, m, carry);
                self.r.set(reg, r as u16);
            }
            "SUB" | "SBC" | "CMP" => {
                let m = self.operand(mode);
                let borrow = if row.op == "SBC" { self.r.cc & C } else { 0 };
                let r = self.sub(self.r.get(reg) as u8, m, borrow);
                if row.op != "CMP" {
                    self.r.set(reg, r as u16);
                }
            }
            "NEG" | "COM" | "LSR" | "ROR" | "ASR" | "ASL" | "ROL" | "DEC" | "INC" | "TST" | "CLR" => {
                if reg == 'M' {
                    let addr = self.address(mode);
                    let r = self.unary(row.op, self.read(addr));
                    if row.op != "TST" {
                        self.writes.push((addr, r));
                    }
                } else {
                    let r = self.unary(row.op, self.r.get(reg) as u8);
                    self.r.set(reg, r as u16);
                }
            }
            "DAA" => self.daa(),
            "NOP" => {}

            "JMP" => {
                let target = self.address(mode);
                self.go(at, target);
            }
            "JSR" => {
                let target = self.address(mode);
                self.push16('S', self.r.pc);
                self.r.pc = target;
            }
            "BSR" => {
                let n = self.fetch() as i8 as u16;
                self.push16('S', self.r.pc);
                self.r.pc = self.r.pc.wrapping_add(n);
            }
            "LBSR" => {
                let n = self.fetch16();
                self.push16('S', self.r.pc);
                self.r.pc = self.r.pc.wrapping_add(n);
            }
            "RTS" => self.r.pc = self.pull16('S'),

            _ if self.part == Part::M6800 => self.step_6800(row, at),
            _ => self.step_6809(row, at),
        }
    }

    /// What only the 6800 has, or does its own way.
    fn step_6800(&mut self, row: &Row, at: u16) {
        let r = self.r;
        match row.op {
            "ABA" => self.r.a = self.add(r.a, r.b, 0),
            "SBA" => self.r.a = self.sub(r.a, r.b, 0),
            "CBA" => {
                self.sub(r.a, r.b, 0);
            }
            "TAB" | "TBA" => {
                let v = if row.op == "TAB" { r.a } else { r.b };
                self.r.set(row.reg, v as u16);
                self.nz(v);
                self.flag(V, false);
            }
            "TAP" => self.r.cc = r.a & 0x3f,
            "TPA" => self.r.a = r.cc | 0xc0,
            "PSH" => self.push('S', r.get(row.reg) as u8),
            "PUL" => {
                let v = self.pull('S');
                self.r.set(row.reg, v as u16);
            }
            "INX" | "DEX" => {
                self.r.x = if row.op == "INX" { r.x.wrapping_add(1) } else { r.x.wrapping_sub(1) };
                self.flag(Z, self.r.x == 0);
            }
            "INS" => self.r.s = r.s.wrapping_add(1),
            "DES" => self.r.s = r.s.wrapping_sub(1),
            "TSX" => self.r.x = r.s.wrapping_add(1),
            "TXS" => self.r.s = r.x.wrapping_sub(1),
            "CLV" => self.flag(V, false),
            "SEV" => self.flag(V, true),
            "CLC" => self.flag(C, false),
            "SEC" => self.flag(C, true),
            "CLI" => self.flag(I, false),
            "SEI" => self.flag(I, true),
            "RTI" => {
                self.r.cc = self.pull('S') & 0x3f;
                self.r.b = self.pull('S');
                self.r.a = self.pull('S');
                self.r.x = self.pull16('S');
                self.r.pc = self.pull16('S');
            }
            "SWI" => {
                self.stack_all();
                self.flag(I, true);
                self.r.pc = self.read16(0xfffa);
            }
            // the core shows PC on the instruction while it waits
            "WAI" => {
                self.stack_all();
                self.r.pc = at;
            }
            op => {
                let n = self.fetch() as i8 as u16;
                if self.taken(&op[1..]) {
                    self.go(at, self.r.pc.wrapping_add(n));
                }
            }
        }
    }

    /// What only the 6809 has, or does its own way.
    fn step_6809(&mut self, row: &Row, at: u16) {
        let r = self.r;
        match row.op {
            "SEX" => {
                self.r.a = if r.b >= 0x80 { 0xff } else { 0 };
                self.nz16(self.r.get('D'));
            }
            "ABX" => self.r.x = r.x.wrapping_add(r.b as u16),
            "MUL" => {
                let product = r.a as u16 * r.b as u16;
                self.r.set('D', product);
                self.flag(Z, product == 0);
                self.flag(C, product & 0x80 != 0);
            }
            "ORCC" => self.r.cc |= self.fetch(),
            "ANDCC" => self.r.cc &= self.fetch(),
            "TFR" | "EXG" => {
                let post = self.fetch();
                let (from, to) = (coded(post >> 4), coded(post & 0xf));
                let (x, y) = (self.r.get(from), self.r.get(to));
                self.r.set(to, x);
                if row.op == "EXG" {
                    self.r.set(from, y);
                }
            }
            "LEA" => {
                let addr = self.address(row.mode);
                self.r.set(row.reg, addr);
                if matches!(row.reg, 'X' | 'Y') {
                    self.flag(Z, addr == 0);
                }
            }
            "PSH" | "PUL" => {
                let post = self.fetch();
                let other = if row.reg == 'S' { 'U' } else { 'S' };
                // bit 0 up: the order of the pull
                let order = ['C', 'A', 'B', 'd', 'X', 'Y', other, 'P'];
                for n in 0..8 {
                    let bit = if row.op == "PSH" { 7 - n } else { n };
                    if post >> bit & 1 == 0 {
                        continue;
                    }
                    let which = order[bit];
                    self.cycles += if bit < 4 { 1 } else { 2 };
                    match (row.op, bit < 4) {
                        ("PSH", true) => self.push(row.reg, self.r.get(which) as u8),
                        ("PSH", false) => self.push16(row.reg, self.r.get(which)),
                        (_, true) => {
                            let v = self.pull(row.reg);
                            self.r.set(which, v as u16);
                        }
                        (_, false) => {
                            let v = self.pull16(row.reg);
                            self.r.set(which, v);
                        }
                    }
                }
            }
            "RTI" => {
                self.r.cc = self.pull('S');
                if self.r.cc & E != 0 {
                    self.r.a = self.pull('S');
                    self.r.b = self.pull('S');
                    self.r.dp = self.pull('S');
                    self.r.x = self.pull16('S');
                    self.r.y = self.pull16('S');
                    self.r.u = self.pull16('S');
                    self.cycles = 15;
                }
                self.r.pc = self.pull16('S');
            }
            "SWI" | "SWI2" | "SWI3" => {
                self.stack_all();
                let vector = match row.op {
                    "SWI" => {
                        self.r.cc |= I | F;
                        0xfffa
                    }
                    "SWI2" => 0xfff4,
                    _ => 0xfff2,
                };
                self.r.pc = self.read16(vector);
            }
            // the core shows PC on the instruction while it waits
            "CWAI" => {
                self.r.cc &= self.fetch();
                self.stack_all();
                self.r.pc = at;
            }
            "SYNC" => self.r.pc = at,
            op => {
                let long = op.starts_with('L');
                let n = if long { self.fetch16() } else { self.fetch() as i8 as u16 };
                if self.taken(&op[if long { 2 } else { 1 }..]) {
                    if long && op != "LBRA" {
                        self.cycles += 1;
                    }
                    self.go(at, self.r.pc.wrapping_add(n));
                }
            }
        }
    }
}

/// 64K of memory, and a log of what is written to it.
struct LogBus {
    mem: Vec<u8>,
    writes: Vec<(u16, u8)>,
}

impl Bus for LogBus {
    fn peek8(&self, addr: u32) -> Option<u8> {
        Some(self.mem[(addr & 0xffff) as usize])
    }
    fn read8(&mut self, addr: u32) -> u8 {
        self.mem[(addr & 0xffff) as usize]
    }
    fn write8(&mut self, addr: u32, val: u8) {
        self.mem[(addr & 0xffff) as usize] = val;
        self.writes.push((addr as u16, val));
    }
}

/// A xorshift, so a failure is the same one every run.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// A byte, as often as not one where a flag changes its mind.
    fn byte(&mut self) -> u8 {
        const CORNERS: [u8; 8] = [0x00, 0x01, 0x0f, 0x10, 0x7f, 0x80, 0x81, 0xff];
        let n = self.next();
        if n & 0x100 != 0 { CORNERS[(n >> 9 & 7) as usize] } else { n as u8 }
    }

    fn word(&mut self) -> u16 {
        u16::from_be_bytes([self.byte(), self.byte()])
    }
}

/// A postbyte the 6809's datasheet defines: not one of the three offsets it
/// has no register for, not an indirect step by one, and the extended
/// indirect form only as 0x9f.
fn postbyte_is_defined(post: u8) -> bool {
    post < 0x80
        || match post & 0xf {
            0x7 | 0xa | 0xe => false,
            0x0 | 0x2 => post & 0x10 == 0,
            0xf => post == 0x9f,
            _ => true,
        }
}

fn new_core(part: Part) -> Box<dyn Cpu> {
    match part {
        Part::M6800 => Box::new(Cpu6800::new()),
        Part::M6809 => Box::new(Cpu6809::new()),
    }
}

/// The core's name for each register the model keeps.
fn names(part: Part) -> &'static [(&'static str, char)] {
    match part {
        Part::M6800 => &[("PC", 'P'), ("A", 'A'), ("B", 'B'), ("X", 'X'), ("S", 'S'), ("CC", 'C')],
        Part::M6809 => &[
            ("PC", 'P'), ("A", 'A'), ("B", 'B'), ("X", 'X'), ("Y", 'Y'), ("U", 'U'), ("S", 'S'),
            ("DP", 'd'), ("CC", 'C'),
        ],
    }
}

/// One row over its 2048 cases; the first that differs, described.
fn check(part: Part, row: &Row, bus: &mut LogBus) -> Result<(), String> {
    let mut noise = Noise(0x9e37_79b9 ^ (row.opcode as u32) << 8 | 1);
    for case in 0..2048u32 {
        // the operand, and A or B in turn, go through every value
        let n = case as u8;
        let mut r = Regs {
            a: if case & 0x400 == 0 { n } else { noise.byte() },
            b: if case & 0x400 != 0 { n } else { noise.byte() },
            x: noise.word(),
            s: noise.word(),
            cc: noise.byte() & !(H | C) | if case & 0x100 != 0 { C } else { 0 } | if case & 0x200 != 0 { H } else { 0 },
            pc: noise.next() as u16,
            ..Default::default()
        };
        if row.op.starts_with('B') || row.op.starts_with("LB") {
            r.cc = n; // every combination of the flags
        }
        if part == Part::M6800 {
            r.cc &= 0x3f;
        } else {
            (r.y, r.u, r.dp) = (noise.word(), noise.word(), noise.byte());
        }

        let mut code = if row.opcode > 0xff { row.opcode.to_be_bytes().to_vec() } else { vec![row.opcode as u8] };
        let operand = code.len();
        code.extend([n, noise.byte(), noise.byte()]);
        if part == Part::M6809 && row.mode == Mode::Idx && !postbyte_is_defined(n) {
            code[operand] = 0x84; // ,x
        }
        if matches!(row.op, "TFR" | "EXG") {
            let pick = (n as usize / 6, n as usize % 6);
            code[operand] = if case & 0x100 == 0 {
                WIDE[pick.0 % 6].0 << 4 | WIDE[pick.1].0
            } else {
                NARROW[pick.0 % 4].0 << 4 | NARROW[pick.1 % 4].0
            };
        }
        for (i, b) in code.iter().enumerate() {
            bus.mem[r.pc.wrapping_add(i as u16) as usize] = *b;
        }
        if !matches!(row.mode, Mode::Imm | Mode::Inh) {
            let mut aim = Model::new(part, r, &bus.mem);
            aim.r.pc = r.pc.wrapping_add(operand as u16);
            let addr = aim.address(row.mode);
            // not over the instruction, which has been decoded to get here
            if addr.wrapping_sub(r.pc) as usize >= code.len() {
                bus.mem[addr as usize] = if row.mode == Mode::Idx { noise.byte() } else { n };
            }
        }

        let mut want = Model::new(part, r, &bus.mem);
        want.step(row);
        let Model { r: want_r, writes, cycles, undefined, result, .. } = want;

        let mut cpu = new_core(part);
        for &(name, reg) in names(part) {
            assert!(cpu.set_register(name, r.get(reg) as u32));
        }
        bus.writes.clear();
        let got_result = cpu.step(bus);
        let mut got = Regs::default();
        for (reg, &(name, which)) in cpu.registers().iter().zip(names(part)) {
            assert_eq!(reg.name, name);
            got.set(which, reg.value as u16);
        }
        got.cc = got.cc & !undefined | want_r.cc & undefined;

        if (got, got_result, cpu.last_step_cycles()) != (want_r, result, cycles) || bus.writes != writes {
            return Err(format!(
                "{} {} {:?}, {code:02x?} from {r:x?}\n   core: {got:x?} {got_result:?}, {} cycles, writes {:x?}\n  model: {want_r:x?} {result:?}, {cycles} cycles, writes {writes:x?}",
                row.op, row.reg, row.mode, cpu.last_step_cycles(), bus.writes,
            ));
        }
    }
    Ok(())
}

impl<'a> Model<'a> {
    fn new(part: Part, r: Regs, mem: &'a [u8]) -> Self {
        Model { part, r, mem, writes: Vec::new(), cycles: 0, undefined: 0, result: StepResult::Ok }
    }
}

/// Hold every row to the core, and every opcode without one to being
/// refused.
fn check_part(part: Part, table: &'static str, documented: usize) {
    let rows = rows(table);
    assert_eq!(rows.len(), documented, "a row lost or doubled");
    let mut noise = Noise(1);
    let mut bus = LogBus { mem: (0..0x10000).map(|_| noise.byte()).collect(), writes: Vec::new() };
    let failed: Vec<String> = rows.iter().filter_map(|row| check(part, row, &mut bus).err()).collect();
    assert!(failed.is_empty(), "{} of {documented} opcodes:\n{}", failed.len(), failed.join("\n"));

    let pages: &[u16] = if part == Part::M6800 { &[0] } else { &[0, 0x1000, 0x1100] };
    for opcode in pages.iter().flat_map(|page| (0..=0xff).map(move |n| page | n)) {
        if part == Part::M6809 && matches!(opcode, 0x10 | 0x11) || rows.iter().any(|r| r.opcode == opcode) {
            continue;
        }
        let mut cpu = new_core(part);
        cpu.set_register("PC", 0x1000);
        let bytes = if opcode > 0xff { opcode.to_be_bytes() } else { [opcode as u8, 0] };
        bus.mem[0x1000..0x1002].copy_from_slice(&bytes);
        assert_eq!(cpu.step(&mut bus), StepResult::BadOpcode, "{opcode:04x} is no instruction");
    }
}

/// 197 opcodes: every one the MC6800 defines.
#[test]
fn every_6800_opcode_does_what_the_manual_says() {
    check_part(Part::M6800, MC6800, 197);
}

/// 268 opcodes over the three pages: every one the MC6809 defines.
#[test]
fn every_6809_opcode_does_what_the_manual_says() {
    check_part(Part::M6809, MC6809, 268);
}
