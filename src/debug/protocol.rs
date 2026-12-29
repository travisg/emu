// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The debug port's line protocol: commands in, replies and events out.
//! The grammar is documented in the module doc of [`crate::debug`]; this
//! file is its parser and its formatter, and nothing here touches the
//! machine.

use super::{DebugEvent, DebugOp, DebugReply, DisLine};
use crate::cpu::Radix;
use crate::emulator::ExitReason;

/// One parsed command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Goes to the run loop.
    Machine(DebugOp),
    /// Keystrokes for the guest's console.
    Key(Vec<u8>),
    /// The sink's backlog of guest output.
    Backlog,
    /// A window's picture, the only one's if it names none, into a file.
    Screenshot { window: Option<String>, path: std::path::PathBuf },
    /// Block until something has happened.
    Wait(Wait),
    /// The most seconds a `wait` that follows may take; 0 for no limit.
    Timeout(u32),
    /// Say a line back.
    Echo(String),
    Help,
    /// Close this connection; the machine keeps running.
    Quit,
    /// Shut the emulator down.
    Kill,
}

/// What a `wait` waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wait {
    /// These bytes in the guest's output, after the last ones waited for.
    Out(Vec<u8>),
    /// No output for this many milliseconds.
    Quiet(u32),
    /// The machine halted.
    Stopped,
}

/// How long `wait quiet` takes the output to have stopped after.
pub const QUIET_MS: u32 = 300;

/// Hex, with or without a `0x`.
pub fn parse_hex(s: &str) -> Result<u32, String> {
    let digits = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u32::from_str_radix(digits, 16).map_err(|_| format!("'{s}' is not a hex number"))
}

/// Decimal, for counts.
pub fn parse_count(s: &str) -> Result<u32, String> {
    s.parse().map_err(|_| format!("'{s}' is not a count"))
}

/// A drive, as CP/M names it (`a`, `B`) or by number (`0`, `1`).
fn parse_drive(s: &str) -> Result<usize, String> {
    match s.as_bytes() {
        [c] if c.is_ascii_alphabetic() => Ok((c.to_ascii_uppercase() - b'A') as usize),
        _ => s.parse().map_err(|_| format!("'{s}' is not a drive")),
    }
}

/// Parse one line, its terminator already stripped, for a machine whose
/// numbers are hex.
pub fn parse(line: &str) -> Result<Command, String> {
    parse_in(line, Radix::Hex)
}

/// Parse one line for a machine whose addresses and values are written in
/// `radix`: hex everywhere but on the PDP-8, where `break 200` is octal as
/// its listings are. Counts are decimal on every machine.
pub fn parse_in(line: &str, radix: Radix) -> Result<Command, String> {
    let parse_hex = |s: &str| radix.parse(s);
    let parse_hex_max = |s: &str, max: u32, what: &str| -> Result<u32, String> {
        let v = radix.parse(s)?;
        if v > max {
            return Err(format!("'{s}' is not a {what}"));
        }
        Ok(v)
    };
    let line = line.trim_start();
    // `key` takes the rest of the line verbatim, spaces included
    if let Some(rest) = line.strip_prefix("key ").or_else(|| line.strip_prefix("KEY ")) {
        return Ok(Command::Key(unescape(rest)?));
    }
    // and `wait out` its text, and `echo`
    if let Some(rest) = line.strip_prefix("wait out ") {
        let text = unescape(rest)?;
        if text.is_empty() {
            return Err("wait out takes the text to wait for".into());
        }
        return Ok(Command::Wait(Wait::Out(text)));
    }
    if let Some(rest) = line.strip_prefix("echo ") {
        return Ok(Command::Echo(rest.to_string()));
    }
    // so do `snapshot` and `restore`, whose argument is a path
    for (verb, op) in [("snapshot", DebugOp::Snapshot as fn(_) -> _), ("restore", DebugOp::Restore)] {
        if let Some(rest) = line.strip_prefix(verb).filter(|r| r.starts_with(char::is_whitespace)) {
            let path = rest.trim();
            if path.is_empty() {
                return Err(format!("{verb} takes a path"));
            }
            return Ok(Command::Machine(op(std::path::PathBuf::from(path))));
        }
    }
    // and `screenshot`, after a window's name if the first word is one
    if let Some(rest) = line.strip_prefix("screenshot").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
        let rest = rest.trim();
        let (window, path) = match rest.split_once(char::is_whitespace) {
            Some((word, path)) if crate::console::screenshot::is_window_name(word) => (Some(word.to_string()), path.trim()),
            _ => (None, rest),
        };
        if path.is_empty() {
            return Err("screenshot takes a path, after a window's name if there are several".into());
        }
        return Ok(Command::Screenshot { window, path: path.into() });
    }
    // and `savetape`, and `tape` after its reader
    if let Some(rest) = line.strip_prefix("savetape").filter(|r| r.starts_with(char::is_whitespace)) {
        let path = rest.trim();
        if path.is_empty() {
            return Err("savetape takes a path".into());
        }
        return Ok(Command::Machine(DebugOp::SaveTape(path.into())));
    }
    // and `ttypunch off`
    if let Some(rest) = line.strip_prefix("ttypunch").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
        let (switch, path) = rest.trim().split_once(char::is_whitespace).unwrap_or((rest.trim(), ""));
        return match (switch, path.trim()) {
            ("on", "") => Ok(Command::Machine(DebugOp::TtyPunchOn)),
            ("off", path) if !path.is_empty() => Ok(Command::Machine(DebugOp::TtyPunchOff(path.into()))),
            _ => Err("ttypunch takes on, or off and a path".into()),
        };
    }
    if let Some(rest) = line.strip_prefix("tape ") {
        let rest = rest.trim_start();
        let (reader, path) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let path = path.trim();
        if path.is_empty() {
            return Err("tape takes a reader and a path".into());
        }
        let reader = reader.parse().map_err(|_| format!("'{reader}' is not a reader"))?;
        return Ok(Command::Machine(DebugOp::LoadTape { reader, path: path.into() }));
    }
    // as do `disk` and `savedisk`, after the drive
    if let Some(rest) = line.strip_prefix("savedisk ") {
        let rest = rest.trim_start();
        let (drive, path) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let path = path.trim();
        if path.is_empty() {
            return Err("savedisk takes a drive and a path".into());
        }
        return Ok(Command::Machine(DebugOp::SaveDisk { drive: parse_drive(drive)?, path: path.into() }));
    }
    if let Some(rest) = line.strip_prefix("disk ").or_else(|| line.strip_prefix("DISK ")) {
        let rest = rest.trim_start();
        let (drive, path) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let path = path.trim();
        if path.is_empty() {
            return Err("disk takes a drive and a path".into());
        }
        return Ok(Command::Machine(DebugOp::ChangeDisk {
            drive: parse_drive(drive)?,
            path: Some(std::path::PathBuf::from(path)),
        }));
    }
    let mut words = line.split_whitespace();
    let Some(verb) = words.next() else {
        return Err("empty command".into());
    };
    let verb = verb.to_ascii_lowercase();
    let args: Vec<&str> = words.collect();
    let arity = |n: usize| -> Result<(), String> {
        if args.len() == n {
            Ok(())
        } else {
            Err(format!("{verb} takes {n} argument{}", if n == 1 { "" } else { "s" }))
        }
    };
    let cmd = match verb.as_str() {
        "status" => {
            arity(0)?;
            Command::Machine(DebugOp::Status)
        }
        "halt" => {
            arity(0)?;
            Command::Machine(DebugOp::Halt)
        }
        "run" => {
            arity(0)?;
            Command::Machine(DebugOp::Run)
        }
        "step" => match args.as_slice() {
            [] => Command::Machine(DebugOp::Step(1)),
            [n] => Command::Machine(DebugOp::Step(parse_count(n)?)),
            _ => return Err("step takes at most one argument".into()),
        },
        "reset" => {
            arity(0)?;
            Command::Machine(DebugOp::Reset)
        }
        "regs" => {
            arity(0)?;
            Command::Machine(DebugOp::Regs)
        }
        "reg" => {
            arity(1)?;
            Command::Machine(DebugOp::GetReg(args[0].to_ascii_uppercase()))
        }
        "set" => {
            arity(2)?;
            Command::Machine(DebugOp::SetReg(args[0].to_ascii_uppercase(), parse_hex(args[1])?))
        }
        "mem" => {
            arity(2)?;
            Command::Machine(DebugOp::Peek { addr: parse_hex(args[0])?, len: parse_count(args[1])? })
        }
        "memw" => {
            arity(2)?;
            Command::Machine(DebugOp::PeekWords { addr: parse_hex(args[0])?, len: parse_count(args[1])? })
        }
        "write" => {
            let [addr, bytes @ ..] = args.as_slice() else {
                return Err("write takes an address and bytes".into());
            };
            let bytes = bytes
                .iter()
                .map(|b| parse_hex_max(b, 0xff, "byte").map(|v| v as u8))
                .collect::<Result<Vec<u8>, _>>()?;
            if bytes.is_empty() {
                return Err("write takes an address and bytes".into());
            }
            Command::Machine(DebugOp::Poke { addr: parse_hex(addr)?, bytes })
        }
        "writew" => {
            let [addr, words @ ..] = args.as_slice() else {
                return Err("writew takes an address and words".into());
            };
            let words = words
                .iter()
                .map(|w| parse_hex_max(w, 0xffff, "word").map(|v| v as u16))
                .collect::<Result<Vec<u16>, _>>()?;
            if words.is_empty() {
                return Err("writew takes an address and words".into());
            }
            Command::Machine(DebugOp::PokeWords { addr: parse_hex(addr)?, words })
        }
        "break" => {
            arity(1)?;
            Command::Machine(DebugOp::AddBreak(parse_hex(args[0])?))
        }
        "unbreak" => {
            arity(1)?;
            Command::Machine(DebugOp::RemoveBreak(parse_hex(args[0])?))
        }
        "breaks" => {
            arity(0)?;
            Command::Machine(DebugOp::Breaks)
        }
        "watch" => match args.as_slice() {
            [addr] => Command::Machine(DebugOp::AddWatch { addr: parse_hex(addr)?, len: 1 }),
            [addr, n] => Command::Machine(DebugOp::AddWatch { addr: parse_hex(addr)?, len: parse_count(n)? }),
            _ => return Err("watch takes an address and an optional length".into()),
        },
        "unwatch" => {
            arity(1)?;
            Command::Machine(DebugOp::RemoveWatch(parse_hex(args[0])?))
        }
        "watches" => {
            arity(0)?;
            Command::Machine(DebugOp::Watches)
        }
        "history" => match args.as_slice() {
            [] => Command::Machine(DebugOp::History(16)),
            [n] => Command::Machine(DebugOp::History(parse_count(n)?)),
            _ => return Err("history takes at most one argument".into()),
        },
        "dis" => match args.as_slice() {
            [addr] => Command::Machine(DebugOp::Disassemble { addr: parse_hex(addr)?, count: 1 }),
            [addr, n] => Command::Machine(DebugOp::Disassemble { addr: parse_hex(addr)?, count: parse_count(n)? }),
            _ => return Err("dis takes an address and an optional count".into()),
        },
        "key" => Command::Key(Vec::new()),
        "disk" => return Err("disk takes a drive and a path".into()),
        "snapshot" | "restore" => return Err(format!("{verb} takes a path")),
        "savedisk" => return Err("savedisk takes a drive and a path".into()),
        "tape" => return Err("tape takes a reader and a path".into()),
        "savetape" => return Err("savetape takes a path".into()),
        "eject" => {
            arity(1)?;
            Command::Machine(DebugOp::ChangeDisk { drive: parse_drive(args[0])?, path: None })
        }
        "backlog" => {
            arity(0)?;
            Command::Backlog
        }
        "wait" => match args.as_slice() {
            ["quiet"] => Command::Wait(Wait::Quiet(QUIET_MS)),
            ["quiet", ms] => Command::Wait(Wait::Quiet(parse_count(ms)?)),
            ["stopped"] => Command::Wait(Wait::Stopped),
            ["out"] => return Err("wait out takes the text to wait for".into()),
            _ => return Err("wait takes 'out TEXT', 'quiet [MS]' or 'stopped'".into()),
        },
        "timeout" => {
            arity(1)?;
            Command::Timeout(parse_count(args[0])?)
        }
        "echo" => Command::Echo(String::new()),
        "help" | "?" => Command::Help,
        "quit" => {
            arity(0)?;
            Command::Quit
        }
        "kill" => {
            arity(0)?;
            Command::Kill
        }
        _ => return Err(format!("unknown command '{verb}'; try help")),
    };
    Ok(cmd)
}

/// Bytes as text: printable ASCII stands for itself, `\\ \r \n \t` for
/// what they name, `\xHH` for the rest. The one grammar serves the `key`
/// command and the `! out` event, so what a client sees is what it can
/// type back.
pub fn escape(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            b'\\' => s.push_str("\\\\"),
            b'\r' => s.push_str("\\r"),
            b'\n' => s.push_str("\\n"),
            b'\t' => s.push_str("\\t"),
            0x20..=0x7e => s.push(b as char),
            _ => s.push_str(&format!("\\x{b:02x}")),
        }
    }
    s
}

/// The inverse of [`escape`].
pub fn unescape(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        match chars.next() {
            Some('\\') => out.push(b'\\'),
            Some('r') => out.push(b'\r'),
            Some('n') => out.push(b'\n'),
            Some('t') => out.push(b'\t'),
            Some('e') => out.push(0x1b),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                match (hex.len() == 2).then(|| u8::from_str_radix(&hex, 16).ok()).flatten() {
                    Some(b) => out.push(b),
                    None => return Err(format!("bad escape '\\x{hex}'")),
                }
            }
            Some(other) => return Err(format!("bad escape '\\{other}'")),
            None => return Err("trailing backslash".into()),
        }
    }
    Ok(out)
}

/// Numbers in `radix`, each zero-padded to cover `bits`.
fn list<T: Copy + Into<u32>>(items: &[T], bits: u8, radix: Radix) -> String {
    items.iter().map(|v| radix.format((*v).into(), radix.digits(bits))).collect::<Vec<_>>().join(" ")
}

/// The bits an address is shown in: four hex digits, or the five octal
/// ones of a PDP-8's fifteen.
fn address_bits(radix: Radix) -> u8 {
    match radix {
        Radix::Hex => 16,
        Radix::Octal => 15,
    }
}

/// An address as a listing and an event show it.
fn address(addr: u32, radix: Radix) -> String {
    radix.format(addr, radix.digits(address_bits(radix)))
}

/// One `dis` line, without its `# `: address, raw units, text, each pair
/// two spaces apart at least -- the raw units are one apart, and a long
/// run of them pushes the text out rather than meeting it.
pub fn format_dis_line(line: &DisLine) -> String {
    format_dis_line_in(line, Radix::Hex)
}

pub fn format_dis_line_in(line: &DisLine, radix: Radix) -> String {
    // a unit's digits are given in hex; an octal machine's unit is a
    // twelve-bit word, four digits either way
    let raw: Vec<String> = line.raw.iter().map(|v| radix.format(*v as u32, line.digits)).collect();
    format!("{}  {:<14}  {}", address(line.addr, radix), raw.join(" "), line.text)
}

/// A reply's lines, without their newlines: any `# ` body, then the `ok
/// ...` or `err ...` that ends it.
pub fn format_reply_lines(reply: &DebugReply) -> Vec<String> {
    format_reply_lines_in(reply, Radix::Hex)
}

pub fn format_reply_lines_in(reply: &DebugReply, radix: Radix) -> Vec<String> {
    match reply {
        DebugReply::Disassembly(lines) => {
            let mut out: Vec<String> = lines.iter().map(|l| format!("# {}", format_dis_line_in(l, radix))).collect();
            out.push("ok".into());
            out
        }
        other => vec![format_reply_in(other, radix)],
    }
}

/// The line that ends a reply, without its newline: `ok ...` or `err ...`.
pub fn format_reply(reply: &DebugReply) -> String {
    format_reply_in(reply, Radix::Hex)
}

pub fn format_reply_in(reply: &DebugReply, radix: Radix) -> String {
    // a word is sixteen bits, or a PDP-8's twelve
    let word_bits = if radix == Radix::Hex { 16 } else { 12 };
    match reply {
        DebugReply::Disassembly(_) => "ok".into(),
        DebugReply::Ok => "ok".into(),
        DebugReply::Err(msg) => format!("err {msg}"),
        DebugReply::Status { halted, reason, pc, insns } => {
            let mut s = format!("ok state={}", if *halted { "halted" } else { "running" });
            if let Some(r) = reason {
                s.push_str(&format!(" reason={}", r.name()));
            }
            s.push_str(&format!(" pc={} insns={insns}", address(*pc, radix)));
            s
        }
        DebugReply::Registers(regs) => {
            let mut s = String::from("ok");
            for r in regs {
                s.push_str(&format!(" {}={}", r.name, r.text(radix)));
            }
            s
        }
        DebugReply::Register(r) => format!("ok {}={}", r.name, r.text(radix)),
        DebugReply::Bytes(b) if b.is_empty() => "ok".into(),
        DebugReply::Bytes(b) => format!("ok {}", list(b, 8, radix)),
        DebugReply::Words(w) if w.is_empty() => "ok".into(),
        DebugReply::Words(w) => format!("ok {}", list(w, word_bits, radix)),
        DebugReply::Breaks(b) if b.is_empty() => "ok".into(),
        DebugReply::Breaks(b) => format!("ok {}", list(b, address_bits(radix), radix)),
        DebugReply::Watches(w) if w.is_empty() => "ok".into(),
        DebugReply::Watches(w) => {
            format!("ok {}", w.iter().map(|w| format!("{}:{}", address(w.addr, radix), w.len)).collect::<Vec<_>>().join(" "))
        }
    }
}

fn exit_name(reason: ExitReason) -> &'static str {
    match reason {
        ExitReason::Shutdown => "shutdown",
        ExitReason::CycleLimit => "limit",
        ExitReason::Halted => "halted",
        ExitReason::BadOpcode => "badop",
        ExitReason::InfiniteLoop => "loop",
    }
}

/// One event line, without its newline.
pub fn format_event(ev: &DebugEvent) -> String {
    format_event_in(ev, Radix::Hex)
}

pub fn format_event_in(ev: &DebugEvent, radix: Radix) -> String {
    match ev {
        DebugEvent::Stopped { reason, pc, insn, watch } => {
            let mut s = format!("! stopped reason={} pc={}", reason.name(), address(*pc, radix));
            if let Some(w) = watch {
                s.push_str(&format!(
                    " by={} addr={} val={}",
                    address(w.by, radix),
                    address(w.addr, radix),
                    radix.format(w.val as u32, radix.digits(8))
                ));
            }
            if let Some(insn) = insn {
                s.push_str(&format!(" insn={insn}"));
            }
            s
        }
        DebugEvent::Exit(reason) => format!("! exit reason={}", exit_name(*reason)),
    }
}

/// Guest output as one event line.
pub fn format_output(bytes: &[u8]) -> String {
    format!("! out {}", escape(bytes))
}

/// What `help` prints, one `# ` line each.
pub const HELP: &[&str] = &[
    "status                 state, stop reason, pc, instruction count",
    "halt                   stop the machine",
    "run                    start it, or go on from where it stopped",
    "reset                  reset the machine and leave it halted: run then boots it again",
    "step [N]               execute N instructions (default 1), then stop",
    "regs | reg NAME        every register, or one",
    "set NAME HEX           set a register",
    "mem ADDR LEN           LEN bytes at bus byte address ADDR",
    "memw ADDR LEN          LEN 16-bit words at core-unit address ADDR",
    "write ADDR B...        bytes to bus byte address ADDR",
    "writew ADDR W...       words to core-unit address ADDR",
    "break ADDR | unbreak ADDR | breaks",
    "dis ADDR [N]           disassemble N instructions (default 1) at core-unit address ADDR",
    "history [N]            the PCs the last N steps began at (default 16), oldest first",
    "watch ADDR [LEN] | unwatch ADDR | watches   stop on a write to LEN bytes at ADDR",
    "key TEXT               keystrokes to the guest (\\r \\n \\t \\\\ \\xHH)",
    "disk DRIVE PATH        put the image at PATH in drive DRIVE (a letter, or a number)",
    "eject DRIVE            empty the drive",
    "savedisk DRIVE PATH    the disk in a drive to a new file",
    "tape READER PATH       thread the file at PATH through paper tape reader READER (a number)",
    "savetape PATH          tear off what the punch has punched, to a new file",
    "ttypunch on            switch on the console teletype's punch: it punches what is printed",
    "ttypunch off PATH      switch it off, its tape to a new file",
    "screenshot [WINDOW] PATH   a window's picture, as a PNG: panel, panel8e, tty, tty1, tape, vt100, screen",
    "snapshot PATH          the whole machine into a file",
    "restore PATH           the machine back from a snapshot, halted",
    "backlog                the last 16 KiB of guest output",
    "wait out TEXT          block until the guest has printed TEXT, after what was last waited for",
    "wait quiet [MS]        block until the guest has printed nothing for MS ms (default 300)",
    "wait stopped           block until the machine is halted; replies as status does",
    "timeout SECONDS        the most a wait that follows may take (default 60; 0 for no limit)",
    "echo TEXT              say TEXT back",
    "quit                   close this connection; the machine runs on",
    "kill                   shut the emulator down",
    "hex addresses and values, decimal counts; events: ! stopped, ! out, ! exit",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::Register;
    use crate::debug::StopReason;

    #[test]
    fn every_command_parses() {
        let cases: Vec<(&str, Command)> = vec![
            ("status", Command::Machine(DebugOp::Status)),
            ("HALT", Command::Machine(DebugOp::Halt)),
            ("run", Command::Machine(DebugOp::Run)),
            ("step", Command::Machine(DebugOp::Step(1))),
            ("step 25", Command::Machine(DebugOp::Step(25))),
            ("reset", Command::Machine(DebugOp::Reset)),
            ("regs", Command::Machine(DebugOp::Regs)),
            ("reg ac", Command::Machine(DebugOp::GetReg("AC".into()))),
            ("set pc 0x1a4", Command::Machine(DebugOp::SetReg("PC".into(), 0x1a4))),
            ("mem 100 16", Command::Machine(DebugOp::Peek { addr: 0x100, len: 16 })),
            ("memw 40 4", Command::Machine(DebugOp::PeekWords { addr: 0x40, len: 4 })),
            ("write 80 ab CD", Command::Machine(DebugOp::Poke { addr: 0x80, bytes: vec![0xab, 0xcd] })),
            ("writew 40 1040", Command::Machine(DebugOp::PokeWords { addr: 0x40, words: vec![0x1040] })),
            ("break 1a4", Command::Machine(DebugOp::AddBreak(0x1a4))),
            ("unbreak 1a4", Command::Machine(DebugOp::RemoveBreak(0x1a4))),
            ("breaks", Command::Machine(DebugOp::Breaks)),
            ("dis 1a4", Command::Machine(DebugOp::Disassemble { addr: 0x1a4, count: 1 })),
            ("history", Command::Machine(DebugOp::History(16))),
            ("watch 50", Command::Machine(DebugOp::AddWatch { addr: 0x50, len: 1 })),
            ("watch 8000 256", Command::Machine(DebugOp::AddWatch { addr: 0x8000, len: 256 })),
            ("unwatch 50", Command::Machine(DebugOp::RemoveWatch(0x50))),
            ("watches", Command::Machine(DebugOp::Watches)),
            ("history 100", Command::Machine(DebugOp::History(100))),
            ("dis 0x100 20", Command::Machine(DebugOp::Disassemble { addr: 0x100, count: 20 })),
            ("key LIST\\r", Command::Key(b"LIST\r".to_vec())),
            ("key  two spaces", Command::Key(b" two spaces".to_vec())),
            ("key", Command::Key(Vec::new())),
            (
                "disk a disks/x.img",
                Command::Machine(DebugOp::ChangeDisk { drive: 0, path: Some("disks/x.img".into()) }),
            ),
            (
                "DISK B /a path/with spaces.img ",
                Command::Machine(DebugOp::ChangeDisk { drive: 1, path: Some("/a path/with spaces.img".into()) }),
            ),
            ("disk 1 x", Command::Machine(DebugOp::ChangeDisk { drive: 1, path: Some("x".into()) })),
            ("eject a", Command::Machine(DebugOp::ChangeDisk { drive: 0, path: None })),
            ("eject 1", Command::Machine(DebugOp::ChangeDisk { drive: 1, path: None })),
            ("savedisk a keep.img", Command::Machine(DebugOp::SaveDisk { drive: 0, path: "keep.img".into() })),
            ("tape 0 tapes/a b.bin ", Command::Machine(DebugOp::LoadTape { reader: 0, path: "tapes/a b.bin".into() })),
            ("savetape out.bin", Command::Machine(DebugOp::SaveTape("out.bin".into()))),
            ("ttypunch on", Command::Machine(DebugOp::TtyPunchOn)),
            ("ttypunch off a b.tape ", Command::Machine(DebugOp::TtyPunchOff("a b.tape".into()))),
            ("snapshot /tmp/a b.snap", Command::Machine(DebugOp::Snapshot("/tmp/a b.snap".into()))),
            ("screenshot my shot.png", Command::Screenshot { window: None, path: "my shot.png".into() }),
            ("screenshot tty1  my shot.png ", Command::Screenshot { window: Some("tty1".into()), path: "my shot.png".into() }),
            ("screenshot panel", Command::Screenshot { window: None, path: "panel".into() }),
            ("restore x.snap ", Command::Machine(DebugOp::Restore("x.snap".into()))),
            ("backlog", Command::Backlog),
            ("wait out READY\\r", Command::Wait(Wait::Out(b"READY\r".to_vec()))),
            ("wait out  two  spaces", Command::Wait(Wait::Out(b" two  spaces".to_vec()))),
            ("wait quiet", Command::Wait(Wait::Quiet(QUIET_MS))),
            ("wait quiet 50", Command::Wait(Wait::Quiet(50))),
            ("wait stopped", Command::Wait(Wait::Stopped)),
            ("timeout 5", Command::Timeout(5)),
            ("echo  loading BASIC", Command::Echo(" loading BASIC".into())),
            ("echo", Command::Echo(String::new())),
            ("help", Command::Help),
            ("quit", Command::Quit),
            ("kill", Command::Kill),
        ];
        for (line, want) in cases {
            assert_eq!(parse(line), Ok(want), "{line}");
        }
    }

    #[test]
    fn counts_are_decimal_and_addresses_hex() {
        assert_eq!(parse("mem 10 10"), Ok(Command::Machine(DebugOp::Peek { addr: 0x10, len: 10 })));
        assert!(parse("step 0x10").is_err(), "a count is decimal");
        assert!(parse("mem zz 1").is_err());
        assert!(parse("write 80 100").is_err(), "a byte is at most ff");
        assert!(parse("writew 80 10000").is_err(), "a word is at most ffff");
        assert!(parse("write 80").is_err(), "a write needs bytes");
        assert!(parse("halt now").is_err(), "halt takes no argument");
        assert!(parse("").is_err());
        assert!(parse("frobnicate").unwrap_err().contains("help"));
    }

    #[test]
    fn escape_round_trips_control_bytes() {
        let bytes = b"READY\r\n\t\\ \x7f\x03\x1b\x00\xff".to_vec();
        let text = escape(&bytes);
        assert_eq!(text, "READY\\r\\n\\t\\\\ \\x7f\\x03\\x1b\\x00\\xff");
        assert_eq!(unescape(&text), Ok(bytes));
        assert_eq!(unescape("\\e"), Ok(vec![0x1b]), "\\e is accepted as a courtesy");
    }

    #[test]
    fn unescape_rejects_a_bad_escape() {
        assert!(unescape("\\q").is_err());
        assert!(unescape("\\x4").is_err());
        assert!(unescape("\\xzz").is_err());
        assert!(unescape("dangling\\").is_err());
    }

    #[test]
    fn replies_are_one_line() {
        let replies = [
            DebugReply::Ok,
            DebugReply::Err("no memory at dead".into()),
            DebugReply::Status { halted: true, reason: Some(StopReason::Break), pc: 0x1a4, insns: 12 },
            DebugReply::Status { halted: false, reason: None, pc: 0x40, insns: 0 },
            DebugReply::Registers(vec![Register::new("PC", 0x40u32, 15), Register::new("EX", 3u32, 5)]),
            DebugReply::Register(Register::new("NEG", 1u32, 1)),
            DebugReply::Bytes(vec![0xab, 0xcd]),
            DebugReply::Bytes(vec![]),
            DebugReply::Words(vec![0x1040]),
            DebugReply::Breaks(vec![0x40, 0x1a4]),
        ];
        let lines: Vec<String> = replies.iter().map(format_reply).collect();
        assert_eq!(
            lines,
            [
                "ok",
                "err no memory at dead",
                "ok state=halted reason=break pc=01a4 insns=12",
                "ok state=running pc=0040 insns=0",
                "ok PC=0040 EX=03",
                "ok NEG=1",
                "ok ab cd",
                "ok",
                "ok 1040",
                "ok 0040 01a4",
            ]
        );
        assert!(lines.iter().all(|l| !l.contains('\n')));
        assert_eq!(
            format_event(&DebugEvent::Stopped { reason: StopReason::Hlt, pc: 0x113, insn: None, watch: None }),
            "! stopped reason=hlt pc=0113"
        );
        assert_eq!(
            format_event(&DebugEvent::Stopped { reason: StopReason::Break, pc: 0x40, insn: Some("LDW X'54E'".into()), watch: None }),
            "! stopped reason=break pc=0040 insn=LDW X'54E'"
        );
        assert_eq!(
            format_event(&DebugEvent::Stopped {
                reason: StopReason::Watch,
                pc: 0x213,
                insn: Some("rts".into()),
                watch: Some(crate::debug::WatchStop { by: 0x210, addr: 0x50, val: 0x42 }),
            }),
            "! stopped reason=watch pc=0213 by=0210 addr=0050 val=42 insn=rts"
        );
        let dis = DebugReply::Disassembly(vec![
            DisLine { addr: 0x300, raw: vec![0xb6, 0xf0, 0x01], digits: 2, text: "ldaa 0xf001".into() },
            DisLine { addr: 0x545, raw: vec![0x854e], digits: 4, text: "LDW X'54E'".into() },
        ]);
        assert_eq!(
            format_reply_lines(&dis),
            ["# 0300  b6 f0 01        ldaa 0xf001", "# 0545  854e            LDW X'54E'", "ok"]
        );
        let long = DisLine { addr: 0x100, raw: vec![0xdd, 0xdd, 0xdd, 0x21, 0x34, 0x12], digits: 2, text: "ld ix,0x1234".into() };
        assert_eq!(format_dis_line(&long), "0100  dd dd dd 21 34 12  ld ix,0x1234");
        assert_eq!(format_event(&DebugEvent::Exit(ExitReason::CycleLimit)), "! exit reason=limit");
        assert_eq!(format_output(b"READY\r\n"), "! out READY\\r\\n");
    }
}
