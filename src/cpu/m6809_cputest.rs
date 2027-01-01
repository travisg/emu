// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2027 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The 6809 core against results from a real 6809.
//!
//! W. Schwotzer's validation program runs most of the operations and every
//! indexed mode over tables of operands, with the results and flags an SGS
//! Thomson EF6809P gave, and prints the name of each test that differs.
//! `m68xx_ops.rs` covers more of the part, but from its manual; this is
//! what there is from silicon.
//!
//! It was written for a board with a monitor, of which it uses two entries,
//! a character out and a new line, and a third to leave by. The test has
//! an `RTS` at the first two and takes what they were called with. The
//! program is fetched, not kept here (`tools/fetch-6809-cputest.py`), so the
//! test is `#[ignore]`d; it takes no time at all:
//!
//! ```text
//! cargo test -- --ignored m6809_cputest
//! ```

use super::m6809::Cpu6809;
use super::testbus::TestBus;
use super::{Cpu, StepResult};
use std::path::Path;

const START: u32 = 0x3000;
/// The monitor's entries: a character from A, a new line, and its warm start.
const PUTCHR: u16 = 0xffee;
const PCRLF: u16 = 0xffe7;
const WARMS: u32 = 0x8000;
const RTS: u8 = 0x39;

/// It is done in some 40,000 steps.
const LIMIT: u32 = 1_000_000;

#[test]
#[ignore = "needs tools/fetch-6809-cputest.py's program; run with --ignored"]
fn m6809_cputest() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m6809/cputest.hex");
    let mut bus = TestBus::new();
    crate::rom::load_ihex(&path, |addr, bytes| bus.load(addr as u16, bytes))
        .unwrap_or_else(|e| panic!("{}: {e} -- run tools/fetch-6809-cputest.py", path.display()));
    bus.load(PUTCHR, &[RTS]);
    bus.load(PCRLF, &[RTS]);

    let mut cpu = Cpu6809::new();
    cpu.reset(&mut bus);
    cpu.set_register("PC", START);
    cpu.set_register("S", 0x6f00);
    let mut out = String::new();
    let mut steps = 0;
    while cpu.pc() != WARMS {
        if cpu.pc() == PUTCHR as u32 {
            let a = cpu.registers().into_iter().find(|r| r.name == "A").unwrap().value;
            out.push(a as u8 as char);
        } else if cpu.pc() == PCRLF as u32 {
            out.push('\n');
        }
        let pc = cpu.pc();
        assert_eq!(cpu.step(&mut bus), StepResult::Ok, "at {pc:04x}, having printed:\n{out}");
        steps += 1;
        assert!(steps < LIMIT, "still running at {pc:04x}, having printed:\n{out}");
    }
    println!("{out}");
    assert!(out.contains("All Tests succeded") && !out.contains("Failed"), "{out}"); // its spelling
}
