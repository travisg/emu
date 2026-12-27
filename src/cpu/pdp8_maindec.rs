// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The PDP-8/E core against DEC's own instruction diagnostics.
//!
//! Seven MAINDEC tapes: the two basic instruction tests, which between
//! them go through AND, TAD, the operates, the MQ register, indirection,
//! the autoindex registers, DCA, ISZ, JMS, JMP, the interrupt and the
//! processor's IOTs; the adder test, which also runs in the extended
//! fields; and the random AND, TAD, ISZ and DCA tests, each of which
//! checks its instruction against its own arithmetic over thousands of
//! operands. A test that finds an error halts where it found it, or prints
//! it; one that passes runs for ever, ringing the teletype's bell every so
//! many passes.
//!
//! Each is loaded as the binary loader would load it and run from 0200 on
//! the real machine (`system::pdp8`), its console at host speed, with the
//! switch register set as the test's writeup says. To make a pass an end,
//! the word that rings the bell is replaced with a `HLT` -- the patches and
//! the switch settings are the ones the simh project's own script for
//! these tapes uses (`PDP8/tests/pdp8_test.ini`), and the verdict is the
//! address the machine halts at. The random ISZ test has no such word, and
//! passes on printing its `FC` line a number of times without an `F` line.
//!
//! They are the 8/E's tests, and most of them reach for what an 8/I does
//! not have: `BSW`, `CAF`, the MQ register their arithmetic is done in. The
//! ones that do not ([`ON_AN_8I`]) are run on that model as well.
//!
//! The tapes are fetched, not kept here (`tools/fetch-pdp8-maindec.py`),
//! so the test is `#[ignore]`d and run on purpose, in release:
//!
//! ```text
//! cargo test --release -- --ignored pdp8_maindec
//! PDP8_FILTER=d0cc cargo test --release -- --ignored pdp8_maindec
//! ```

use super::pdp8::{Cpu8, Model};
use super::{Cpu, StepResult};
use crate::console::ConsoleEndpoint;
use crate::dev::pdp8::{Kl8e, Pc8e};
use crate::system::pdp8::{Pdp8, START};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// How a tape is run and what passing is.
struct Tape {
    name: &'static str,
    what: &'static str,
    /// Words replaced once the tape is loaded: the bell that ends a pass,
    /// made a `HLT`.
    patches: &'static [(u32, u16)],
    switches: u16,
    /// The program counter at each halt in turn, the last one the end.
    halts: &'static [u16],
    /// Or, with no halts, the text that printed this many times is a pass.
    prints: Option<(&'static str, usize)>,
    steps: u64,
}

const HLT: u16 = 0o7402;

const TAPES: &[Tape] = &[
    Tape {
        name: "maindec-8e-d0ab-pb",
        what: "instruction test 1: AND, TAD, the operates, the MQ register",
        patches: &[(0o5276, HLT)],
        switches: 0o7777,
        // it halts once at the start, for the operator to see HLT work
        halts: &[0o0147, 0o5277],
        prints: None,
        steps: 500_000_000,
    },
    Tape {
        name: "maindec-8e-d0bb-pb",
        what: "instruction test 2: indirection, autoindex, DCA, ISZ, JMS, JMP, the interrupt",
        patches: &[(0o3740, HLT)],
        switches: 0,
        halts: &[0o3741],
        prints: None,
        steps: 500_000_000,
    },
    Tape {
        name: "maindec-8e-d0cc-pb",
        what: "the adder tests, in every field",
        patches: &[(0o4561, HLT)],
        switches: 0o0200,
        halts: &[0o4622],
        prints: None,
        steps: 3_000_000_000,
    },
    Tape {
        name: "maindec-8e-d0db-pb",
        what: "random AND",
        patches: &[],
        switches: 0o2400,
        halts: &[0o0355],
        prints: None,
        steps: 2_000_000_000,
    },
    Tape {
        name: "maindec-8e-d0eb-pb",
        what: "random TAD",
        patches: &[(0o6743, HLT)],
        switches: 0o0400,
        halts: &[0o6744],
        prints: None,
        steps: 2_000_000_000,
    },
    Tape {
        name: "maindec-8e-d0fc-pb",
        what: "random ISZ",
        patches: &[],
        switches: 0,
        halts: &[],
        prints: Some(("\r\nFC", 25)),
        steps: 3_000_000_000,
    },
    Tape {
        name: "maindec-8e-d0gc-pb",
        what: "random DCA",
        patches: &[(0o0404, HLT)],
        switches: 0,
        halts: &[0o0405],
        prints: None,
        steps: 2_000_000_000,
    },
];

/// The tapes with nothing in them an 8/I lacks.
const ON_AN_8I: &[&str] = &["maindec-8e-d0fc-pb", "maindec-8e-d0gc-pb"];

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

/// Run one tape to its verdict.
fn run(tape: &Tape, image: &[u8], model: Model) -> Result<(), String> {
    let (_keys, rx) = std::sync::mpsc::channel();
    let out = Arc::new(Mutex::new(Vec::new()));
    let mut machine = Pdp8::new(8);
    machine.attach(Box::new(Kl8e::new(ConsoleEndpoint::new(rx, Box::new(Shared(out.clone())))))).unwrap();
    machine.attach(Box::new(Pc8e::new())).unwrap();
    machine.set_fast_io();
    machine.load_bin(image)?;
    for (addr, word) in tape.patches {
        machine.set_word(*addr, *word);
    }
    let mut cpu = Cpu8::with_model(model);
    cpu.reset(&mut machine);
    cpu.set_switches(tape.switches);
    cpu.set_start(0, START);

    let printed = |out: &Arc<Mutex<Vec<u8>>>| String::from_utf8_lossy(&out.lock().unwrap()).into_owned();
    let mut halts = tape.halts.iter();
    let mut expected = halts.next();
    for step in 0..tape.steps {
        match cpu.step(&mut machine) {
            StepResult::Ok => {}
            StepResult::Halted => {
                let pc = cpu.pc() as u16;
                match expected {
                    Some(want) if *want == pc => {
                        expected = halts.next();
                        if expected.is_none() {
                            return Ok(());
                        }
                    }
                    Some(want) => {
                        return Err(format!(
                            "halted at {pc:04o} after {step} steps, not {want:04o}: an error halt; it printed {:?}",
                            printed(&out)
                        ))
                    }
                    None => return Err(format!("halted at {pc:04o}, which this test never should")),
                }
            }
            other => return Err(format!("{other:?} at {:05o} after {step} steps", cpu.pc())),
        }
        // the printing tests are looked at now and then, not every step
        if let (Some((text, count)), 0) = (tape.prints, step & 0xfffff) {
            let said = printed(&out);
            if said.matches(text).count() >= count {
                // an error line is an F and the address, not FC
                return match said.contains("\r\nF ") {
                    false => Ok(()),
                    true => Err(format!("it printed an error: {said:?}")),
                };
            }
        }
    }
    Err(format!("still running after {} steps at {:05o}; it printed {:?}", tape.steps, cpu.pc(), printed(&out)))
}

#[test]
#[ignore = "needs tests/data/pdp8-maindec; see tools/fetch-pdp8-maindec.py"]
fn pdp8_maindec() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/pdp8-maindec");
    let filter = std::env::var("PDP8_FILTER").unwrap_or_default();
    let mut failed = Vec::new();
    let mut ran = 0;
    for tape in TAPES.iter().filter(|t| t.name.contains(&filter)) {
        let path = dir.join(format!("{}.bin", tape.name));
        let image = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{}: {e}; run tools/fetch-pdp8-maindec.py", path.display()));
        for model in [Model::Pdp8e, Model::Pdp8i] {
            if model == Model::Pdp8i && !ON_AN_8I.contains(&tape.name) {
                continue;
            }
            let began = std::time::Instant::now();
            match run(tape, &image, model) {
                Ok(()) => println!("{} on {model:?}: pass ({}) in {:.1?}", tape.name, tape.what, began.elapsed()),
                Err(e) => {
                    println!("{} on {model:?}: FAIL ({}): {e}", tape.name, tape.what);
                    failed.push((tape.name, model));
                }
            }
        }
        ran += 1;
    }
    assert!(ran > 0, "no tape matches PDP8_FILTER={filter:?}");
    assert!(failed.is_empty(), "failed: {failed:?}");
}
