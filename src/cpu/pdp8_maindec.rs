// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The PDP-8 core against DEC's own diagnostics, as MAINDEC paper tapes.
//!
//! For the 8/E: the two basic instruction tests, which between them go
//! through AND, TAD, the operates, the MQ register, indirection, the
//! autoindex registers, DCA, ISZ, JMS, JMP, the interrupt and the
//! processor's IOTs; the adder test, which also runs in the extended
//! fields; the random AND, TAD, ISZ, DCA, JMP and JMS tests, each of which
//! checks its instruction against its own arithmetic over thousands of
//! operands; the memory extension and time-share test; and the three of the
//! KE8-E extended arithmetic element. For the 8/I, its own two instruction
//! tests. A test that finds an error halts where it found it, or prints it;
//! one that passes runs for ever, ringing the teletype's bell or printing
//! its name every so many passes.
//!
//! Each is loaded as the binary loader would load it and run from 0200, or
//! where its writeup says, on the real machine (`system::pdp8`), its
//! console at host speed, with the switch register set as the writeup has
//! it. What it prints at the end of a pass is the verdict, printed often
//! enough and with nothing else; or, for a test that says too little, the
//! word that rings the bell is replaced with a `HLT` and the verdict is the
//! address the machine halts at. Those patches and their switch settings
//! are the ones the simh project's own script for these tapes uses
//! (`PDP8/tests/pdp8_test.ini`).
//!
//! Most of the 8/E's tests reach for what an 8/I does not have: `BSW`,
//! `CAF`, the MQ register their arithmetic is done in. The ones that do not
//! are run on that model as well, and the multiply and divide test in mode
//! A, which is what the 8/I's KE8/I is. The 6120 runs all of the 8/E's but
//! the arithmetic element's, which it has not, and the memory extension's,
//! which wants user mode and an `RDF` that ORs.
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
#[derive(Clone, Copy)]
struct Tape {
    name: &'static str,
    what: &'static str,
    on: &'static [Model],
    /// With the extended arithmetic element fitted.
    eae: bool,
    start: u16,
    /// Words replaced once the tape is loaded: the bell that ends a pass,
    /// made a `HLT`.
    patches: &'static [(u32, u16)],
    switches: u16,
    /// The program counter at each halt in turn. The last is the end,
    /// unless something is to be printed.
    halts: &'static [u16],
    /// The text that printed this many times, and nothing else but line
    /// ends, is a pass.
    prints: Option<(&'static str, usize)>,
    /// A question it asks first, and what to type.
    asks: Option<(&'static str, &'static str)>,
    steps: u64,
}

const TAPE: Tape = Tape {
    name: "",
    what: "",
    on: &[Model::Pdp8e],
    eae: false,
    start: START,
    patches: &[],
    switches: 0,
    halts: &[],
    prints: None,
    asks: None,
    steps: 3_000_000_000,
};

const ALL: &[Model] = &[Model::Pdp8e, Model::Pdp8i, Model::Hd6120];
/// What has `BSW`, `CAF` and an MQ register of its own.
const LATER: &[Model] = &[Model::Pdp8e, Model::Hd6120];

const HLT: u16 = 0o7402;

const TAPES: &[Tape] = &[
    Tape {
        name: "maindec-8e-d0ab-pb",
        what: "instruction test 1: AND, TAD, the operates, the MQ register",
        on: LATER,
        patches: &[(0o5276, HLT)],
        switches: 0o7777,
        // it halts once at the start, for the operator to see HLT work
        halts: &[0o0147, 0o5277],
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0bb-pb",
        what: "instruction test 2: indirection, autoindex, DCA, ISZ, JMS, JMP, the interrupt",
        patches: &[(0o3740, HLT)],
        halts: &[0o3741],
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0bb-pb",
        what: "instruction test 2, but for the 8/E's GTF and RTF",
        on: &[Model::Hd6120],
        // from 4306 to 4410 it holds those two to an 8/E's bit 4: a jump to
        // the end of it, whose own jump leads on
        patches: &[(0o3740, HLT), (0o4306, 0o5373), (0o4374, 0o4411)],
        halts: &[0o3741],
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0cc-pb",
        what: "the adder tests, in every field",
        on: LATER,
        patches: &[(0o4561, HLT)],
        switches: 0o0200,
        halts: &[0o4622],
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0db-pb",
        what: "random AND",
        on: LATER,
        switches: 0o2400,
        halts: &[0o0355],
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0eb-pb",
        what: "random TAD",
        on: LATER,
        patches: &[(0o6743, HLT)],
        switches: 0o0400,
        halts: &[0o6744],
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0fc-pb",
        what: "random ISZ",
        on: ALL,
        prints: Some(("FC", 25)),
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0gc-pb",
        what: "random DCA",
        on: ALL,
        patches: &[(0o0404, HLT)],
        halts: &[0o0405],
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0hc-pb",
        what: "random JMP",
        on: ALL,
        prints: Some(("HC", 25)),
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0ib-pb",
        what: "JMP and JMS",
        on: ALL,
        prints: Some(("\x07", 25)),
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0jc-pb",
        what: "random JMP and JMS",
        on: ALL,
        prints: Some(("JC", 25)),
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d1ha-pb",
        what: "the memory extension and time-share control",
        // seven extended fields
        switches: 0o0007,
        prints: Some(("\x07", 3)),
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0lb-pb",
        what: "the arithmetic element, modes A and B: all but MUY and DVI",
        eae: true,
        // halt on an error, having printed it
        switches: 0o5000,
        prints: Some(("KE8 1", 2)),
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0mb-pb",
        what: "the arithmetic element, modes A and B: MUY and DVI",
        eae: true,
        // halt on an error; it halts at the start for the switches
        switches: 0o0100,
        halts: &[0o0202, 0o0252],
        ..TAPE
    },
    Tape {
        name: "maindec-8e-d0mb-pb",
        what: "the KE8/I's MUY and DVI",
        on: &[Model::Pdp8i],
        eae: true,
        // the one SWBA in it, which an 8/I takes for a divide
        patches: &[(0o0310, 0o7000)],
        // mode A only
        switches: 0o0102,
        halts: &[0o0202, 0o0252],
        ..TAPE
    },
    Tape {
        name: "maindec-08-dhkea-a-pb",
        what: "the arithmetic element in every field",
        eae: true,
        prints: Some(("KE8 EME", 8)),
        asks: Some(("HIGHEST FIELD (0-7)?", "7\r")),
        ..TAPE
    },
    Tape {
        name: "maindec-8i-d01b-pb",
        what: "the 8/I's instruction test 1: AND, TAD, the operates",
        on: &[Model::Pdp8i],
        start: 0o0144,
        switches: 0o7777,
        halts: &[0o0147],
        prints: Some(("\x07", 25)),
        ..TAPE
    },
    Tape {
        name: "maindec-8i-d02b-pb",
        what: "the 8/I's instruction test 2: indirection, autoindex, DCA, the interrupt",
        on: &[Model::Pdp8i],
        start: 0o0201,
        prints: Some(("\x07", 25)),
        ..TAPE
    },
];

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
    let (keys, rx) = std::sync::mpsc::channel();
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
    if tape.eae {
        cpu = cpu.with_eae();
    }
    cpu.reset(&mut machine);
    cpu.set_switches(tape.switches);
    cpu.set_start(0, tape.start);

    let printed = |out: &Arc<Mutex<Vec<u8>>>| String::from_utf8_lossy(&out.lock().unwrap()).into_owned();
    let mut halts = tape.halts.iter();
    let mut expected = halts.next();
    let mut asks = tape.asks;
    for step in 0..tape.steps {
        match cpu.step(&mut machine) {
            StepResult::Ok => {}
            StepResult::Halted => {
                let pc = cpu.pc() as u16;
                match expected {
                    Some(want) if *want == pc => {
                        expected = halts.next();
                        if expected.is_none() && tape.prints.is_none() {
                            return Ok(());
                        }
                    }
                    Some(want) => {
                        return Err(format!(
                            "halted at {pc:04o} after {step} steps, not {want:04o}: an error halt; it printed {:?}",
                            printed(&out)
                        ))
                    }
                    None => {
                        return Err(format!(
                            "halted at {pc:04o} after {step} steps: an error halt; it printed {:?}",
                            printed(&out)
                        ))
                    }
                }
            }
            other => return Err(format!("{other:?} at {:05o} after {step} steps", cpu.pc())),
        }
        // what it has printed is looked at now and then, not every step
        if step & 0xfffff != 0 {
            continue;
        }
        if let Some((question, answer)) = asks {
            if printed(&out).contains(question) {
                answer.bytes().for_each(|b| keys.send(b).unwrap());
                asks = None;
            }
        } else if let Some((text, count)) = tape.prints {
            let said = printed(&out);
            // up to the last whole one, the next being half printed perhaps
            let Some(end) = said.rfind(text) else { continue };
            if said.matches(text).count() >= count {
                let (question, answer) = tape.asks.unwrap_or_default();
                let rest = said[..end].replace(text, "").replacen(question, "", 1);
                return match rest.trim() == answer.trim() {
                    true => Ok(()),
                    false => Err(format!("it printed something else: {said:?}")),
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
    let mut runs = Vec::new();
    for tape in TAPES.iter().filter(|t| t.name.contains(&filter)) {
        let path = dir.join(format!("{}.bin", tape.name));
        let image = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{}: {e}; run tools/fetch-pdp8-maindec.py", path.display()));
        runs.extend(tape.on.iter().map(|&model| (tape, image.clone(), model)));
    }
    assert!(!runs.is_empty(), "no tape matches PDP8_FILTER={filter:?}");
    // side by side, the slowest being most of the time
    let failed: Vec<_> = std::thread::scope(|scope| {
        let running: Vec<_> = runs
            .iter()
            .map(|(tape, image, model)| {
                scope.spawn(move || {
                    let began = std::time::Instant::now();
                    let result = run(tape, image, *model);
                    match &result {
                        Ok(()) => println!("{} on {model:?}: pass ({}) in {:.1?}", tape.name, tape.what, began.elapsed()),
                        Err(e) => println!("{} on {model:?}: FAIL ({}): {e}", tape.name, tape.what),
                    }
                    result.is_err().then_some((tape.name, *model))
                })
            })
            .collect();
        running.into_iter().filter_map(|t| t.join().unwrap()).collect()
    });
    assert!(failed.is_empty(), "failed: {failed:?}");
}
