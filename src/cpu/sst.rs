// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The Z80 and 8080 cores against SingleStepTests
//! (github.com/SingleStepTests).
//!
//! A file per opcode, prefixes included, of cases that each run one
//! instruction: the whole register file -- the Z80's `WZ`, `Q` and EI shadow
//! included -- and a few bytes of RAM before it and after it, the port
//! traffic, and the T-state count. Where an exerciser CRCs each instruction
//! group over thousands of states, this names the instruction, the state and
//! the register that differs.
//!
//! `tests/sst/` has a sample of each suite, which `cargo test` runs: cases
//! spread evenly over every file, ten from each of the Z80's and up to 32
//! from each of the 8080's. The whole suites are not in the repo:
//! `tools/fetch-sst.py` fetches a pinned commit of each and converts it into
//! `tests/data/` (its doc has the format), so those two tests are
//! `#[ignore]`d and run on purpose, in release:
//!
//! ```text
//! cargo test --release -- --ignored sst
//! SST_FILTER="ed a2" cargo test --release -- --ignored sst::z80   # one file
//! ```
//!
//! Each test reports every failing file with a count per register and the
//! first failing case, rather than stopping at the first mismatch. Without a
//! filter it requires every file and every case, so a missing or truncated
//! data directory fails rather than passing on nothing.
//!
//! Three fields are compared on terms of their own:
//! - **`PC` after a `HALT`.** The suites have the silicon's PC, one past the
//!   `HALT`; the cores hold PC on it while asleep and push the address
//!   past it when they wake, which is the same to everything but a debugger
//!   -- and that way a breakpoint on a `HALT` is the one that fires every
//!   sleeping step, not one on the instruction after it. A sleeping core is
//!   compared at PC + 1.
//! - **`p`**, the Z80 suite's mark that the instruction was `LD A,I` or `LD
//!   A,R`, for an interrupt that would see their stale PV, is not modelled
//!   and not converted: no case here takes an interrupt.
//! - **`INTE` in the 8080's EI shadow.** The suite keeps it low until the
//!   instruction after the `EI` has run; the core sets it at once and holds
//!   the interrupt off with the shadow. The converter writes it as set
//!   wherever the shadow is.

use super::i8080::Cpu8080;
use super::z80::CpuZ80;
use super::{Cpu, StepResult};
use crate::bus::Bus;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// One part's suite, and how its cases name the core's registers.
struct Suite {
    /// its directory in `tests/data/`, and its file in `tests/sst/`
    name: &'static str,
    /// The converted register line's order, as `tools/fetch-sst.py` writes
    /// it, and the core's name for each: empty for half of a pair.
    regs: &'static [(&'static str, &'static str)],
    /// The pairs the core sets and reports 8-bit registers as, which the
    /// line carries singly: the places of the high half and the low.
    pairs: &'static [(&'static str, usize, usize)],
    /// What the whole suite has, and the sample.
    files: usize,
    cases: usize,
    sample: usize,
    core: fn() -> Box<dyn Cpu>,
}

const Z80: Suite = Suite {
    name: "sst-z80",
    regs: &[
        ("pc", "PC"),
        ("sp", "SP"),
        ("a", ""),
        ("f", ""),
        ("b", ""),
        ("c", ""),
        ("d", ""),
        ("e", ""),
        ("h", ""),
        ("l", ""),
        ("i", "I"),
        ("r", "R"),
        ("ei", "EI"),
        ("wz", "WZ"),
        ("ix", "IX"),
        ("iy", "IY"),
        ("af_", "AF2"),
        ("bc_", "BC2"),
        ("de_", "DE2"),
        ("hl_", "HL2"),
        ("im", "IM"),
        ("q", "Q"),
        ("iff1", "IFF1"),
        ("iff2", "IFF2"),
    ],
    pairs: &[("AF", 2, 3), ("BC", 4, 5), ("DE", 6, 7), ("HL", 8, 9)],
    files: 1604,
    cases: 1_604_000,
    sample: 16_040,
    core: || Box::new(CpuZ80::new()),
};

const I8080: Suite = Suite {
    name: "sst-i8080",
    regs: &[
        ("pc", "PC"),
        ("sp", "SP"),
        ("a", ""),
        ("f", ""),
        ("b", ""),
        ("c", ""),
        ("d", ""),
        ("e", ""),
        ("h", ""),
        ("l", ""),
        ("inte", "INTE"),
        ("ei", "EI"),
        ("halt", "HALT"),
    ],
    pairs: &[("PSW", 2, 3), ("BC", 4, 5), ("DE", 6, 7), ("HL", 8, 9)],
    files: 256,
    cases: 33_207,
    sample: 6183,
    core: || Box::new(Cpu8080::new()),
};

struct Case {
    name: String,
    regs0: Vec<u32>,
    ram0: Vec<(u16, u8)>,
    regs1: Vec<u32>,
    ram1: Vec<(u16, u8)>,
    ports: Vec<(u16, u8, bool)>,
    cycles: u32,
}

fn hex(s: &str) -> u32 {
    u32::from_str_radix(s, 16).unwrap_or_else(|_| panic!("bad hex '{s}'"))
}

fn parse_ram(s: &str) -> Vec<(u16, u8)> {
    s.split(' ')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (a, v) = p.split_once('=').unwrap();
            (hex(a) as u16, hex(v) as u8)
        })
        .collect()
}

fn parse_ports(s: &str) -> Vec<(u16, u8, bool)> {
    s.split(' ')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (a, rest) = p.split_once('=').unwrap();
            let (v, d) = rest.split_once('/').unwrap();
            (hex(a) as u16, hex(v) as u8, d == "w")
        })
        .collect()
}

/// A case's line. In what the instruction leaves, `.` is a register it did
/// not change, or the whole of memory as it was.
fn parse(line: &str) -> Case {
    let f: Vec<&str> = line.split('\t').collect();
    assert_eq!(f.len(), 7, "case line '{line}'");
    let regs0: Vec<u32> = f[1].split(' ').map(hex).collect();
    let regs1: Vec<u32> =
        f[3].split(' ').enumerate().map(|(i, v)| if v == "." { regs0[i] } else { hex(v) }).collect();
    Case {
        name: f[0].to_string(),
        regs0,
        ram0: parse_ram(f[2]),
        regs1,
        ram1: parse_ram(if f[4] == "." { f[2] } else { f[4] }),
        ports: parse_ports(f[5]),
        cycles: f[6].parse().unwrap(),
    }
}

/// Flat RAM that remembers what it was given and what was written, and
/// answers port reads from the case's own traffic.
struct SstBus {
    mem: Vec<u8>,
    written: Vec<u16>,
    /// the case's port reads, in order, answered one per `io_read8`
    reads: Vec<u8>,
    /// every port access the core made: address, value, write
    ports: Vec<(u16, u8, bool)>,
}

impl Bus for SstBus {
    fn read8(&mut self, addr: u32) -> u8 {
        self.mem[(addr & 0xffff) as usize]
    }

    fn write8(&mut self, addr: u32, val: u8) {
        self.mem[(addr & 0xffff) as usize] = val;
        self.written.push(addr as u16);
    }

    fn io_read8(&mut self, port: u16) -> u8 {
        let v = if self.reads.is_empty() { 0xff } else { self.reads.remove(0) };
        self.ports.push((port, v, false));
        v
    }

    fn io_write8(&mut self, port: u16, val: u8) {
        self.ports.push((port, val, true));
    }
}

fn reg(cpu: &dyn Cpu, name: &str) -> Option<u32> {
    cpu.registers().into_iter().find(|r| r.name == name).map(|r| r.value)
}

/// Run one case; the names of the fields that differ, and a description of
/// the first difference.
fn run(suite: &Suite, case: &Case, bus: &mut SstBus) -> (Vec<&'static str>, String) {
    let mut cpu = (suite.core)();
    let r0 = &case.regs0;
    assert_eq!((r0.len(), case.regs1.len()), (suite.regs.len(), suite.regs.len()), "{}", case.name);
    for (i, &(_, name)) in suite.regs.iter().enumerate() {
        if !name.is_empty() {
            cpu.set_register(name, r0[i]);
        }
    }
    for &(name, hi, lo) in suite.pairs {
        cpu.set_register(name, (r0[hi] << 8) | r0[lo]);
    }
    for &(a, v) in &case.ram0 {
        bus.mem[a as usize] = v;
    }
    bus.written.clear();
    bus.ports.clear();
    bus.reads = case.ports.iter().filter(|p| !p.2).map(|p| p.1).collect();

    let mut bad = Vec::new();
    let mut detail = String::new();
    let result = cpu.step(bus);
    let halted = reg(&*cpu, "HALT") == Some(1);
    // a halt no interrupt can end is reported, and is no failure
    if result != StepResult::Ok && !(result == StepResult::Halted && halted) {
        bad.push("step");
        let _ = write!(detail, "step {result:?}; ");
    }

    let r1 = &case.regs1;
    for (i, &(field, name)) in suite.regs.iter().enumerate() {
        let got = if name.is_empty() {
            let (pair, shift) = suite
                .pairs
                .iter()
                .find_map(|&(p, hi, lo)| if hi == i { Some((p, 8)) } else if lo == i { Some((p, 0)) } else { None })
                .unwrap();
            reg(&*cpu, pair).map(|v| (v >> shift) & 0xff)
        } else if name == "PC" && halted {
            reg(&*cpu, name).map(|v| (v + 1) & 0xffff)
        } else {
            reg(&*cpu, name)
        };
        if got != Some(r1[i]) {
            bad.push(field);
            let _ = write!(detail, "{field}: want {:x} got {}; ", r1[i], got.map_or("none".into(), |v| format!("{v:x}")));
        }
    }

    for &(a, v) in &case.ram1 {
        if bus.mem[a as usize] != v {
            bad.push("ram");
            let _ = write!(detail, "ram {a:04x}: want {v:02x} got {:02x}; ", bus.mem[a as usize]);
        }
    }
    for &a in &bus.written {
        if !case.ram1.iter().any(|&(fa, _)| fa == a) {
            bad.push("ram");
            let _ = write!(detail, "stray write {a:04x}; ");
        }
    }
    if bus.ports != case.ports {
        bad.push("ports");
        let _ = write!(detail, "ports: want {:x?} got {:x?}; ", case.ports, bus.ports);
    }
    if cpu.last_step_cycles() != case.cycles {
        bad.push("cycles");
        let _ = write!(detail, "cycles: want {} got {}; ", case.cycles, cpu.last_step_cycles());
    }

    // only what this case touched goes back to zero
    for &(a, _) in case.ram0.iter().chain(&case.ram1) {
        bus.mem[a as usize] = 0;
    }
    for &a in &bus.written {
        bus.mem[a as usize] = 0;
    }
    bad.sort_unstable();
    bad.dedup();
    (bad, detail)
}

/// Run named groups of cases, which must come to `cases` unless that is
/// None, and fail with a report of every group that has one wrong.
fn check(suite: &Suite, groups: impl Iterator<Item = (String, String)>, cases: Option<usize>) {
    let mut bus = SstBus { mem: vec![0; 0x10000], written: Vec::new(), reads: Vec::new(), ports: Vec::new() };
    let (mut files, mut ran, mut failed) = (0, 0, 0);
    let mut report = String::new();
    for (name, text) in groups {
        let mut fields: BTreeMap<&str, usize> = BTreeMap::new();
        let mut first = None;
        let mut file_failed = 0;
        for line in text.lines() {
            let case = parse(line);
            ran += 1;
            let (bad, detail) = run(suite, &case, &mut bus);
            if !bad.is_empty() {
                file_failed += 1;
                for f in bad {
                    *fields.entry(f).or_default() += 1;
                }
                first.get_or_insert_with(|| format!("{}: {detail}", case.name));
            }
        }
        files += 1;
        failed += file_failed;
        if file_failed > 0 {
            let _ = writeln!(report, "{name}: {file_failed} failed {fields:?}\n    first {}", first.unwrap());
        }
    }
    println!("{report}{files} files, {ran} cases, {failed} failed");
    if let Some(cases) = cases {
        assert_eq!(ran, cases, "{}: not every case", suite.name);
    }
    assert!(ran > 0, "SST_FILTER matched no file");
    assert_eq!(failed, 0, "cases failed; the report is above");
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// The whole suite, from `tests/data/`.
fn whole(suite: &Suite) {
    let dir = root().join("data").join(suite.name);
    let filter = std::env::var("SST_FILTER").ok();
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e} -- run tools/fetch-sst.py", dir.display()))
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".txt"))
        .filter(|n| filter.as_ref().is_none_or(|f| n.trim_end_matches(".txt") == f))
        .collect();
    names.sort();
    if filter.is_none() {
        assert_eq!(names.len(), suite.files, "{}: not the whole suite", dir.display());
    }
    let cases = if filter.is_none() { Some(suite.cases) } else { None };
    check(suite, names.into_iter().map(|n| (n.clone(), std::fs::read_to_string(dir.join(n)).unwrap())), cases);
}

/// The sample in `tests/sst/`, one file whose lines start with the name of
/// the file they are from.
fn sample(suite: &Suite) {
    let path = root().join("sst").join(format!("{}.txt", suite.name));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut groups: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        let (name, case) = line.split_once('\t').unwrap();
        let group = groups.entry(name.to_string()).or_default();
        group.push_str(case);
        group.push('\n');
    }
    assert_eq!(groups.len(), suite.files, "{}: an opcode has no case", path.display());
    check(suite, groups.into_iter(), Some(suite.sample));
}

#[test]
fn z80_sample() {
    sample(&Z80);
}

#[test]
fn i8080_sample() {
    sample(&I8080);
}

#[test]
#[ignore = "needs tools/fetch-sst.py's data; run with --ignored, in release"]
fn z80_whole() {
    whole(&Z80);
}

#[test]
#[ignore = "needs tools/fetch-sst.py's data; run with --ignored, in release"]
fn i8080_whole() {
    whole(&I8080);
}
