// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Raw-terminal console frontend.
//!
//! The terminal is the guest's console, and behind Ctrl-] it is the
//! emulator's own: a prompt that takes the debug port's commands
//! (`crate::debug`) through a [`Session`] of its own, with no socket. A
//! line is edited with Backspace and Ctrl-U and the up and down arrows
//! recall earlier ones; Return on an empty line, Ctrl-] or Ctrl-C goes
//! back to the guest, which has been running all the while unless a
//! command halted it. Only a real terminal has it -- a pipe's bytes all go
//! to the guest, Ctrl-] included -- and until it is first opened it costs
//! the machine nothing but a flag ([`Console::wake`]).
//!
//! Ctrl-D at the prompt ends the emulator, as it ends a shell: every key
//! typed at the machine is the guest's, Ctrl-D included, so the way out
//! is Ctrl-] and then Ctrl-D. A pipe's way out is its end.

use super::ConsoleFrontend;
use crate::debug::session::{DebugServer, Next, Session};
use crate::emulator::Control;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

/// The key that opens the console: Ctrl-], telnet's escape.
pub const CONSOLE_KEY: u8 = 0x1d;
/// The key that ends the emulator from the console's prompt: Ctrl-D.
const EXIT_KEY: u8 = 0x04;
const PROMPT: &str = "emu> ";

/// What the terminal needs to be the emulator's console: the port's side
/// of the machine, and the flag that tells the run loop somebody is on
/// its control channel now.
#[derive(Clone)]
pub struct Console {
    pub server: DebugServer,
    pub wake: Arc<AtomicBool>,
}

/// What a key did to the line being typed at the prompt.
#[derive(Debug, PartialEq, Eq)]
enum Typed {
    /// Nothing the caller acts on; `echo` is what to print.
    Edit,
    /// Return: the line, which may be empty.
    Line(String),
    /// Ctrl-] or Ctrl-C: back to the guest.
    Leave,
    /// Ctrl-D: end the emulator.
    Exit,
}

/// The prompt's line editor: the line so far, the lines before it, and
/// where an escape sequence has got to. Pure, so it is testable: a key in,
/// what to print and what it came to out.
#[derive(Default)]
struct Editor {
    line: String,
    history: Vec<String>,
    /// Which line of the history is recalled, counted back from the newest;
    /// 0 is the line being typed.
    recalled: usize,
    /// 0, or how far into `ESC [ x` the keys are.
    escape: u8,
}

impl Editor {
    /// The text that rubs the line out on the screen.
    fn erase(&self) -> String {
        "\x08 \x08".repeat(self.line.chars().count())
    }

    /// Put the history's `n`th line back from the newest on the prompt.
    fn recall(&mut self, n: usize, echo: &mut String) {
        if n > self.history.len() {
            return;
        }
        echo.push_str(&self.erase());
        self.recalled = n;
        self.line = if n == 0 { String::new() } else { self.history[self.history.len() - n].clone() };
        echo.push_str(&self.line);
    }

    fn key(&mut self, key: u8, echo: &mut String) -> Typed {
        match (self.escape, key) {
            (1, b'[') => self.escape = 2,
            (2, b'A') => {
                self.escape = 0;
                self.recall(self.recalled + 1, echo);
            }
            (2, b'B') => {
                self.escape = 0;
                self.recall(self.recalled.saturating_sub(1), echo);
            }
            (1 | 2, _) => self.escape = 0,
            (_, 0x1b) => self.escape = 1,
            (_, b'\r' | b'\n') => {
                echo.push_str("\r\n");
                let line = std::mem::take(&mut self.line);
                self.recalled = 0;
                if !line.trim().is_empty() && self.history.last() != Some(&line) {
                    self.history.push(line.clone());
                }
                return Typed::Line(line);
            }
            (_, CONSOLE_KEY | 0x03) => {
                echo.push_str(&self.erase());
                self.line.clear();
                self.recalled = 0;
                return Typed::Leave;
            }
            (_, EXIT_KEY) => {
                echo.push_str("\r\n");
                return Typed::Exit;
            }
            (_, 0x7f | 0x08) => {
                if self.line.pop().is_some() {
                    echo.push_str("\x08 \x08");
                }
            }
            (_, 0x15) => {
                echo.push_str(&self.erase());
                self.line.clear();
            }
            (_, 0x20..=0x7e) => {
                self.line.push(key as char);
                echo.push(key as char);
            }
            _ => {}
        }
        Typed::Edit
    }
}

/// The console once it has been opened.
struct Open {
    session: Session,
    editor: Editor,
    /// At the prompt, as opposed to passing keys to the guest.
    active: bool,
}

/// Print on a terminal in raw mode.
fn say(text: &str) {
    let mut out = std::io::stdout();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

/// Saves the terminal settings and restores them on drop.
struct RawMode {
    saved_stdin: libc::termios,
    saved_stdout: libc::termios,
}

impl RawMode {
    fn enable() -> Option<RawMode> {
        // SAFETY: plain termios calls on fds we own; the structs are fully
        // initialised by tcgetattr before being read.
        unsafe {
            let mut saved_stdin: libc::termios = std::mem::zeroed();
            let mut saved_stdout: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut saved_stdin) != 0 {
                // not a tty (piped input, as the test harness does) -- nothing
                // to configure and nothing to restore
                return None;
            }
            libc::tcgetattr(1, &mut saved_stdout);

            let mut t = saved_stdin;
            // no input processing, and pass the control characters through to
            // the guest rather than acting on them
            t.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG);
            // ...including the character mapping, which is not part of ICANON
            // and was being left on. ICRNL in particular means a Return
            // reaches the guest as a line feed, so a guest that tells the two
            // apart cannot be driven at all: X-RAY's teletype driver opens
            // every record on a line feed and closes it on a carriage return,
            // and with this left set it sees an endless run of openings.
            t.c_iflag &= !(libc::ICRNL | libc::INLCR | libc::IGNCR | libc::ISTRIP | libc::IXON);
            t.c_cc[libc::VINTR] = 0;
            t.c_cc[libc::VQUIT] = 0;
            t.c_cc[libc::VSUSP] = 0;
            t.c_cc[libc::VMIN] = 1;
            t.c_cc[libc::VTIME] = 0;
            libc::tcsetattr(0, libc::TCSANOW, &t);

            Some(RawMode { saved_stdin, saved_stdout })
        }
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // SAFETY: restoring settings captured in enable()
        unsafe {
            libc::tcsetattr(0, libc::TCSANOW, &self.saved_stdin);
            libc::tcsetattr(1, libc::TCSANOW, &self.saved_stdout);
        }
    }
}

pub struct TerminalFrontend {
    /// `None` is the idle mode: when the machine's console lives in its
    /// own window, the terminal stays only for the emulator's console.
    tx: Option<Sender<u8>>,
    raw: Option<RawMode>,
    console: Option<Console>,
    open: Option<Open>,
    /// Whether the end of input ends the run.
    end_of_input_exits: bool,
}

impl TerminalFrontend {
    pub fn new(tx: Sender<u8>) -> Self {
        TerminalFrontend { tx: Some(tx), raw: RawMode::enable(), console: None, open: None, end_of_input_exits: true }
    }

    /// Ctrl-] was pressed: tell the run loop somebody is here, and show the
    /// prompt.
    fn open_console(&mut self) {
        let Some(console) = &self.console else {
            return;
        };
        console.wake.store(true, Ordering::SeqCst);
        let _ = console.server.control.send(Control::Attended);
        let open = self.open.get_or_insert_with(|| Open {
            session: Session::new(console.server.clone()),
            editor: Editor::default(),
            active: false,
        });
        open.active = true;
        say(&format!(
            "\r\n[emu console: Return goes back to the machine, Ctrl-D exits the emulator, help lists the commands]\r\n{PROMPT}"
        ));
    }

    /// A key at the prompt.
    fn console_key(&mut self, key: u8) {
        let Some(open) = &mut self.open else {
            return;
        };
        let mut echo = String::new();
        let typed = open.editor.key(key, &mut echo);
        say(&echo);
        let line = match typed {
            Typed::Edit => return,
            Typed::Leave => String::new(),
            Typed::Line(line) => line,
            Typed::Exit => {
                // what `kill` does; run() sees the flag on its next turn
                if let Some(c) = &self.console {
                    c.server.shutdown.store(true, Ordering::SeqCst);
                }
                return;
            }
        };
        if line.trim().is_empty() {
            open.active = false;
            say("\r\n[back to the machine]\r\n");
            return;
        }
        // a reply as a person reads it: the listing, the answer, the refusal
        let next = open.session.execute(&line, &mut |reply: String| {
            if let Some(text) = reply.strip_prefix("# ").or_else(|| reply.strip_prefix("ok ")) {
                say(&format!("{text}\r\n"));
            } else if let Some(why) = reply.strip_prefix("err ") {
                say(&format!("? {why}\r\n"));
            }
        });
        if next == Next::Quit {
            open.active = false;
            say("[back to the machine]\r\n");
        } else if !self.console.as_ref().is_some_and(|c| c.server.shutdown.load(Ordering::SeqCst)) {
            // not after a kill, which is on its way out
            say(PROMPT);
        }
    }

    /// The terminal of a machine whose console is in a window: raw mode is
    /// still engaged -- typed characters must neither echo nor be acted on
    /// by the line discipline -- but every byte is discarded rather than
    /// forwarded, the console key aside, so it is still the way out.
    pub fn new_idle() -> Self {
        TerminalFrontend { tx: None, raw: RawMode::enable(), console: None, open: None, end_of_input_exits: true }
    }
}

impl ConsoleFrontend for TerminalFrontend {
    /// Only a terminal that could be put in raw mode is a console: a
    /// pipe's Ctrl-] is the guest's.
    fn set_console(&mut self, console: Console) {
        if self.raw.is_some() {
            self.console = Some(console);
        }
    }

    fn set_end_of_input_exits(&mut self, exits: bool) {
        self.end_of_input_exits = exits;
    }

    fn run(&mut self, shutdown: Arc<AtomicBool>) {
        let mut input_ended = false;
        loop {
            if shutdown.load(Ordering::SeqCst) {
                println!("console stop requested, exiting");
                return;
            }
            if input_ended {
                // nothing more will be typed; wait for the run to end
                std::thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }

            // Wait for stdin with a timeout rather than blocking in a read, so
            // a cycle-limit exit on the cpu thread is noticed promptly. This
            // mirrors the C++ fix in 774f5da; blocking here is what used to
            // hang the emulator until the user pressed ctrl-d.
            let mut pfd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
            // SAFETY: single valid pollfd, 100ms timeout
            let ret = unsafe { libc::poll(&mut pfd, 1, 100) };
            if ret <= 0 {
                continue;
            }

            let mut buf = [0u8; 1];
            // SAFETY: reading one byte into a stack buffer we own
            let n = unsafe { libc::read(0, buf.as_mut_ptr() as *mut libc::c_void, 1) };
            if n <= 0 {
                if !self.end_of_input_exits {
                    input_ended = true;
                    continue;
                }
                println!("EOF on console, exiting");
                shutdown.store(true, Ordering::SeqCst);
                return;
            }

            if self.open.as_ref().is_some_and(|o| o.active) {
                self.console_key(buf[0]);
                continue;
            }
            if buf[0] == CONSOLE_KEY && self.console.is_some() {
                self.open_console();
                continue;
            }

            if let Some(tx) = &self.tx {
                if tx.send(buf[0]).is_err() {
                    // cpu thread is gone
                    shutdown.store(true, Ordering::SeqCst);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Type `keys` at an editor; what was echoed, and what the last key
    /// came to.
    fn type_at(editor: &mut Editor, keys: &[u8]) -> (String, Typed) {
        let mut echo = String::new();
        let mut last = Typed::Edit;
        for &k in keys {
            last = editor.key(k, &mut echo);
        }
        (echo, last)
    }

    #[test]
    fn a_line_is_typed_rubbed_out_and_entered() {
        let mut e = Editor::default();
        let (echo, last) = type_at(&mut e, b"regx\x7fs\r");
        assert_eq!(echo, "regx\x08 \x08s\r\n");
        assert_eq!(last, Typed::Line("regs".into()));
        // Ctrl-U takes the whole line back
        let (echo, last) = type_at(&mut e, b"ab\x15c\r");
        assert_eq!(echo, "ab\x08 \x08\x08 \x08c\r\n");
        assert_eq!(last, Typed::Line("c".into()));
        // an empty Return is an empty line, and a rubout on nothing is nothing
        assert_eq!(type_at(&mut e, b"\x7f\r"), ("\r\n".into(), Typed::Line(String::new())));
        // control characters the editor has no use for are dropped
        assert_eq!(type_at(&mut e, b"\x01\x02"), (String::new(), Typed::Edit));
    }

    #[test]
    fn the_arrows_recall_earlier_lines() {
        let mut e = Editor::default();
        type_at(&mut e, b"status\r");
        type_at(&mut e, b"regs\r");
        type_at(&mut e, b"regs\r"); // the same again is kept once
        assert_eq!(e.history, ["status", "regs"]);
        let (echo, _) = type_at(&mut e, b"\x1b[A");
        assert_eq!(echo, "regs");
        let (echo, _) = type_at(&mut e, b"\x1b[A");
        assert_eq!(echo, "\x08 \x08".repeat(4) + "status");
        // past the oldest stays there; down comes back to the newest, then to nothing
        assert_eq!(type_at(&mut e, b"\x1b[A").0, "");
        assert_eq!(type_at(&mut e, b"\x1b[B").0, "\x08 \x08".repeat(6) + "regs");
        assert_eq!(type_at(&mut e, b"\x1b[B").0, "\x08 \x08".repeat(4));
        assert_eq!(e.line, "");
        // a recalled line can be edited and entered, and other escapes are dropped
        let (_, last) = type_at(&mut e, b"\x1b[A\x1b[C\x1bO 1\r");
        assert_eq!(last, Typed::Line("regs 1".into()));
    }

    #[test]
    fn the_console_key_and_ctrl_c_leave_with_the_line_dropped() {
        for key in [CONSOLE_KEY, 0x03] {
            let mut e = Editor::default();
            let (echo, last) = type_at(&mut e, &[b'h', b'a', key]);
            assert_eq!(echo, "ha\x08 \x08\x08 \x08");
            assert_eq!(last, Typed::Leave);
            assert_eq!(e.line, "");
        }
    }

    #[test]
    fn ctrl_d_at_the_prompt_ends_the_emulator() {
        let mut e = Editor::default();
        assert_eq!(type_at(&mut e, b"\x04"), ("\r\n".into(), Typed::Exit));
        // with a line half typed too
        assert_eq!(type_at(&mut e, b"reg\x04"), ("reg\r\n".into(), Typed::Exit));
    }
}
