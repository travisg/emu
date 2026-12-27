// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The debug port's interpreter for a host with no threads: a command line
//! in, its reply lines out, against a machine the caller holds and runs in
//! slices itself (`Emulator::run_cycles`) -- a web page.
//!
//! The commands are the port's (`crate::debug`), done at once on the
//! caller's thread. What needs time to pass is refused: a `wait` would
//! have to return before the machine ran again, so the host does its own
//! waiting between calls. There is no sink here, so no backlog either.

use super::protocol::{self, Command};
use crate::emulator::Emulator;

/// Run one command line against `emu`. Keys go to `key`, the guest's
/// console; every line of the reply goes to `reply`, the `#` lines of a
/// longer answer and then exactly one `ok ...` or `err ...`.
pub fn execute(emu: &mut Emulator, line: &str, key: &mut dyn FnMut(u8), reply: &mut dyn FnMut(String)) {
    let radix = emu.addressing().radix;
    match protocol::parse_in(line, radix) {
        Err(e) => reply(format!("err {e}")),
        Ok(Command::Machine(op)) => {
            protocol::format_reply_lines_in(&emu.debug(op), radix).into_iter().for_each(reply)
        }
        Ok(Command::Key(bytes)) => {
            bytes.into_iter().for_each(key);
            reply("ok".into());
        }
        Ok(Command::Echo(text)) => {
            reply(format!("# {text}"));
            reply("ok".into());
        }
        Ok(Command::Help) => {
            for l in protocol::HELP {
                reply(format!("# {l}"));
            }
            reply("ok".into());
        }
        Ok(Command::Quit) => reply("ok".into()),
        Ok(Command::Wait(_) | Command::Timeout(_)) => {
            reply("err a wait needs the machine to run on, which it does between this console's commands".into())
        }
        Ok(Command::Backlog) => reply("err no backlog is kept here".into()),
        Ok(Command::Screenshot { .. }) => reply("err there is no window here, only the page".into()),
        Ok(Command::Kill) => reply("err there is no emulator to shut down here, only the page".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Bus;
    use crate::cpu::ray703::Cpu703;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    /// A 703's core and nothing else.
    struct Core(Vec<u8>);

    impl Bus for Core {
        fn read8(&mut self, addr: u32) -> u8 {
            self.0[addr as usize & 0xffff]
        }
        fn write8(&mut self, addr: u32, val: u8) {
            self.0[addr as usize & 0xffff] = val;
        }
        fn peek8(&self, addr: u32) -> Option<u8> {
            Some(self.0[addr as usize & 0xffff])
        }
    }

    fn run(emu: &mut Emulator, line: &str) -> (Vec<String>, Vec<u8>) {
        let (mut replies, mut typed) = (Vec::new(), Vec::new());
        execute(emu, line, &mut |k| typed.push(k), &mut |r| replies.push(r));
        (replies, typed)
    }

    /// The port's commands work on a machine run in slices, with no channel
    /// and no thread: memory, a breakpoint, the run state, keys.
    #[test]
    fn commands_are_done_at_once_on_a_machine_run_in_slices() {
        let mut core = vec![0u8; 0x10000];
        core[0..2].copy_from_slice(&[0x10, 0x40]); // JMP 0x40
        core[0x80..0x82].copy_from_slice(&[0x10, 0x40]); // and JMP $ there
        let mut emu = Emulator::new(Box::new(Cpu703::new()), Box::new(Core(core)), Arc::new(AtomicBool::new(false)));
        // as a page's machine is: a panel's channel, and a halt that waits
        let (_panel, control) = std::sync::mpsc::channel();
        emu.set_control(Some(control));
        emu.set_stop_policy(crate::emulator::StopPolicy::Halt);
        emu.reset();
        assert_eq!(run(&mut emu, "memw 0 1").0, ["ok 1040"]);
        assert_eq!(run(&mut emu, "break 40").0, ["ok"]);
        assert_eq!(emu.run_cycles(1000), None, "it stops at the breakpoint and the slice comes back");
        assert_eq!(run(&mut emu, "status").0, ["ok state=halted reason=break pc=0040 insns=1"]);
        assert_eq!(run(&mut emu, "dis 40").0, ["# 0040  1040            JMP X'40'", "ok"]);
        assert_eq!(run(&mut emu, "set ac 1234").0, ["ok AC=1234"]);
        assert_eq!(run(&mut emu, "key A\\r"), (vec!["ok".to_string()], b"A\r".to_vec()));
        assert_eq!(run(&mut emu, "echo hi").0, ["# hi", "ok"]);
        assert_eq!(run(&mut emu, "bogus").0, ["err unknown command 'bogus'; try help"]);
        assert!(run(&mut emu, "wait quiet").0[0].starts_with("err a wait needs the machine to run on"));
        assert!(run(&mut emu, "backlog").0[0].starts_with("err "));
        assert!(run(&mut emu, "kill").0[0].starts_with("err "));
    }
}
