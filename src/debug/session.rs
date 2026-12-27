// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! One client's conversation with the machine: a command line in, its
//! reply lines out.
//!
//! A [`Session`] is the debug port's interpreter with no transport: the
//! socket's connections ([`super::server`]) each run one, and so does a
//! [`Script`], the commands a config file or `--do` gives to run once the
//! machine is built. Like a connection, a session never touches the
//! machine: a request goes over the control channel to the run loop, keys
//! go to the console's channel, and a `wait` watches the sink.
//!
//! A script's machine starts halted, with the commands beginning before it
//! has run an instruction, so a `write` or a `break` is in place before
//! `run`, and a `wait out` sees the guest's first character. A command that
//! is refused ends the script and the emulator with it, the refusal on
//! stderr under the line's place in its file, and the emulator's exit
//! status says so; so it does when the emulator is shut down with commands
//! still to run, unless one of them was the `kill` that did it.

use super::protocol::{self, Command, Wait};
use super::{DebugOp, DebugReply, DebugSink, WaitEnd};
use crate::console::screenshot;
use crate::emulator::Control;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long a request may wait for the run loop. The loop answers between
/// instructions, or within one halted-wait tick; anything longer means the
/// CPU thread is gone.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// The most seconds a `wait` takes unless `timeout` says otherwise.
pub const WAIT_SECONDS: u32 = 60;

/// Everything a session needs: the run loop's channel, the guest's
/// keyboard, the sink the machine reports into, the shutdown flag `kill`
/// sets, and the banner a socket's client is greeted with.
#[derive(Clone)]
pub struct DebugServer {
    pub control: Sender<Control>,
    pub keys: Sender<u8>,
    pub sink: DebugSink,
    pub shutdown: Arc<AtomicBool>,
    pub banner: String,
    /// How the machine's numbers are written, for commands and replies.
    pub radix: crate::cpu::Radix,
    /// Where the windows take requests for their pictures, if there are any.
    pub windows: Option<Sender<screenshot::Request>>,
}

/// Put one request to the run loop and wait for its reply.
fn ask(server: &DebugServer, op: DebugOp) -> DebugReply {
    let (reply_tx, reply_rx) = mpsc::channel();
    let request = super::DebugRequest { op, reply: reply_tx };
    if server.control.send(Control::Debug(request)).is_err() {
        return DebugReply::Err("emulator stopped".into());
    }
    match reply_rx.recv_timeout(REPLY_TIMEOUT) {
        Ok(reply) => reply,
        Err(RecvTimeoutError::Disconnected) => DebugReply::Err("emulator stopped".into()),
        Err(RecvTimeoutError::Timeout) => DebugReply::Err("no reply from the emulator".into()),
    }
}

/// Have a window's picture taken and write it: the reply line.
fn photograph(server: &DebugServer, window: Option<String>, path: &std::path::Path) -> String {
    let Some(windows) = &server.windows else {
        return "err this machine has no window".into();
    };
    let (reply, picture) = mpsc::channel();
    if windows.send(screenshot::Request { window, reply }).is_err() {
        return "err the windows are gone".into();
    }
    let taken = match picture.recv_timeout(REPLY_TIMEOUT) {
        Ok(taken) => taken,
        Err(RecvTimeoutError::Disconnected) => Err("the windows are gone".into()),
        Err(RecvTimeoutError::Timeout) => Err("no picture from the window".into()),
    };
    match taken.and_then(|p| p.save(path).map(|_| p)) {
        Ok(p) => format!("ok {} x {}", p.width, p.height),
        Err(e) => format!("err {e}"),
    }
}

/// What the session's owner does after a command.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Continue,
    /// `quit`: this conversation is over; the machine runs on.
    Quit,
}

pub struct Session {
    server: DebugServer,
    /// Where the next `wait out` looks from, as an offset into everything
    /// the guest has printed: past the last text waited for, so a prompt
    /// that comes round again is waited for again.
    cursor: u64,
    timeout: Option<Duration>,
}

impl Session {
    /// A session that waits only for what the guest prints from now on: a
    /// client that arrives at a running machine must not match what was
    /// printed before it came.
    pub fn new(server: DebugServer) -> Session {
        let cursor = server.sink.total();
        Session { server, cursor, timeout: Some(Duration::from_secs(WAIT_SECONDS as u64)) }
    }

    /// One that waits from the first thing the guest ever printed, for
    /// commands that begin before the machine does.
    pub fn from_the_start(server: DebugServer) -> Session {
        Session { cursor: 0, ..Session::new(server) }
    }

    /// Run one command line. Every line of its reply goes to `reply`: the
    /// `#` lines of a longer answer, then exactly one `ok ...` or `err ...`.
    pub fn execute(&mut self, line: &str, reply: &mut dyn FnMut(String)) -> Next {
        let radix = self.server.radix;
        match protocol::parse_in(line, radix) {
            Err(e) => reply(format!("err {e}")),
            Ok(Command::Machine(op)) => {
                protocol::format_reply_lines_in(&ask(&self.server, op), radix).into_iter().for_each(reply)
            }
            Ok(Command::Key(bytes)) => {
                if bytes.iter().any(|&b| self.server.keys.send(b).is_err()) {
                    reply("err the console is gone".into());
                } else {
                    reply("ok".into());
                }
            }
            Ok(Command::Backlog) => reply(format!("ok {}", protocol::escape(&self.server.sink.backlog()))),
            Ok(Command::Screenshot { window, path }) => reply(photograph(&self.server, window, &path)),
            Ok(Command::Wait(wait)) => reply(self.wait(wait)),
            Ok(Command::Timeout(seconds)) => {
                self.timeout = (seconds != 0).then(|| Duration::from_secs(seconds as u64));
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
            Ok(Command::Quit) => {
                reply("ok".into());
                return Next::Quit;
            }
            Ok(Command::Kill) => {
                reply("ok".into());
                self.server.shutdown.store(true, Ordering::SeqCst);
            }
        }
        Next::Continue
    }

    /// The limit as a refusal words it.
    fn limit(&self) -> String {
        match self.timeout {
            Some(t) => format!("within {} s", t.as_secs()),
            None => "before the emulator shut down".to_string(),
        }
    }

    /// Block until what `wait` names has happened; the reply line.
    fn wait(&mut self, wait: Wait) -> String {
        let deadline = self.timeout.map(|t| Instant::now() + t);
        let sink = self.server.sink.clone();
        let shutdown = Arc::clone(&self.server.shutdown);
        let limit = self.limit();
        let ended = |end: WaitEnd, what: String| match end {
            WaitEnd::Timeout => format!("err {what} {limit}"),
            WaitEnd::Shutdown => "err the emulator is shutting down".to_string(),
        };
        match wait {
            Wait::Out(needle) => {
                let from = self.cursor;
                let text = protocol::escape(&needle);
                // the end of the text, or that it can no longer come
                let found = sink.wait(deadline, &shutdown, |v| {
                    let (start, bytes) = v.output_from(from);
                    match bytes.windows(needle.len()).position(|w| w == needle) {
                        Some(at) => Some(Some(start + (at + needle.len()) as u64)),
                        None if v.exited() => Some(None),
                        None => None,
                    }
                });
                match found {
                    Ok(Some(end)) => {
                        self.cursor = end;
                        "ok".to_string()
                    }
                    Ok(None) => format!("err the machine exited without printing '{text}'"),
                    Err(end) => ended(end, format!("the guest did not print '{text}'")),
                }
            }
            Wait::Quiet(ms) => loop {
                let seen = sink.total();
                let lull = Instant::now() + Duration::from_millis(ms as u64);
                let lull_first = deadline.is_none_or(|d| lull <= d);
                let until = if lull_first { lull } else { deadline.unwrap_or(lull) };
                // more output, or none ever again
                match sink.wait(Some(until), &shutdown, |v| (v.total() != seen || v.exited()).then(|| v.exited())) {
                    Ok(false) => continue,
                    // the lull passed with nothing new, or nothing new can come
                    Err(WaitEnd::Timeout) if lull_first => {}
                    Ok(true) => {}
                    Err(end) => return ended(end, "the guest's output did not go quiet".to_string()),
                }
                // what has been printed has been waited through
                self.cursor = sink.total();
                return "ok".to_string();
            },
            Wait::Stopped => {
                // counted before asking, so a stop between the two is seen
                // by one or the other
                let before = sink.stops();
                let status = ask(&self.server, DebugOp::Status);
                if !matches!(status, DebugReply::Status { halted: false, .. }) {
                    return protocol::format_reply_lines_in(&status, self.server.radix).concat();
                }
                match sink.wait(deadline, &shutdown, |v| (v.stops() > before || v.exited()).then(|| v.exited())) {
                    Ok(false) => {
                        protocol::format_reply_lines_in(&ask(&self.server, DebugOp::Status), self.server.radix).concat()
                    }
                    Ok(true) => "err the machine exited".to_string(),
                    Err(end) => ended(end, "the machine did not stop".to_string()),
                }
            }
        }
    }
}

/// One command of a [`Script`], and where it came from for a refusal to
/// name: `configs/rex.cfg: line 7`, or `--do`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptLine {
    pub at: String,
    pub text: String,
}

/// Commands to run in order once the machine is built.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Script {
    pub lines: Vec<ScriptLine>,
}

impl Script {
    /// Whether a command starts the machine, or ends the emulator: without
    /// one, a script's machine stays halted where its commands left it.
    pub fn starts_or_ends(&self) -> bool {
        self.lines.iter().any(|l| {
            matches!(protocol::parse(&l.text), Ok(Command::Machine(DebugOp::Run)) | Ok(Command::Kill))
        })
    }
}

/// A line of the script's own on the terminal, which may be in raw mode.
fn say(text: &str) {
    use std::io::Write;
    print!("{text}\r\n");
    let _ = std::io::stdout().flush();
}

/// Run `script` on a thread of its own: each command in turn, what a
/// command has to say printed on the terminal. A refusal is reported, the
/// shutdown flag set, and the thread's result false; false too if the
/// emulator was shut down under the commands, other than by their own
/// `kill`.
///
/// `unattended` says nothing is left to start a halted machine once the
/// script is done -- no front panel, no debug port -- so the run loop is
/// told, and from there a halt ends the run as it does on a machine with
/// no commands.
pub fn spawn_script(server: DebugServer, script: Script, unattended: bool) -> JoinHandle<bool> {
    thread::spawn(move || {
        let mut session = Session::from_the_start(server.clone());
        let mut killed = false;
        let cut_short = |line: &ScriptLine| {
            eprint!("{}: {}: not run: the emulator was shut down\r\n", line.at, line.text.trim());
            false
        };
        for line in &script.lines {
            if server.shutdown.load(Ordering::SeqCst) {
                // its own kill ends it where it meant to end
                if killed {
                    break;
                }
                return cut_short(line);
            }
            let mut refusal = None;
            let next = session.execute(&line.text, &mut |reply: String| {
                if let Some(why) = reply.strip_prefix("err ") {
                    refusal = Some(why.to_string());
                } else if let Some(text) = reply.strip_prefix("# ").or_else(|| reply.strip_prefix("ok ")) {
                    say(text);
                }
            });
            if let Some(why) = refusal {
                // a wait the shutdown ended was not refused, only cut short
                if server.shutdown.swap(true, Ordering::SeqCst) {
                    return cut_short(line);
                }
                eprint!("{}: {}: {why}\r\n", line.at, line.text.trim());
                return false;
            }
            killed |= matches!(protocol::parse(&line.text), Ok(Command::Kill));
            if next == Next::Quit {
                break;
            }
        }
        if unattended {
            let _ = server.control.send(Control::Unattended);
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::debug::{DebugEvent, StopReason};

    /// A server with nothing behind its control channel but a thread that
    /// answers `status` as a machine in `halted`'s state would.
    fn server(halted: Arc<AtomicBool>) -> (DebugServer, mpsc::Receiver<u8>) {
        let (control, requests) = mpsc::channel();
        let (keys, typed) = mpsc::channel();
        thread::spawn(move || {
            for request in requests {
                if let Control::Debug(req) = request {
                    let reply = match req.op {
                        DebugOp::Status => DebugReply::Status {
                            halted: halted.load(Ordering::SeqCst),
                            reason: None,
                            pc: 0x40,
                            insns: 7,
                        },
                        _ => DebugReply::Ok,
                    };
                    let _ = req.reply.send(reply);
                }
            }
        });
        let server = DebugServer {
            control,
            keys,
            sink: DebugSink::new(),
            shutdown: Arc::new(AtomicBool::new(false)),
            banner: String::new(),
            radix: crate::cpu::Radix::Hex,
            windows: None,
        };
        (server, typed)
    }

    fn run(session: &mut Session, line: &str) -> Vec<String> {
        let mut replies = Vec::new();
        session.execute(line, &mut |r| replies.push(r));
        replies
    }

    /// `wait out` finds its text after the last one found, so a prompt that
    /// comes round again is waited for again; a session begun late does not
    /// see what was printed before it.
    #[test]
    fn wait_out_moves_past_what_it_found() {
        let (server, _typed) = server(Arc::new(AtomicBool::new(false)));
        server.sink.output(b"OK\r\n");
        let mut late = Session::new(server.clone());
        let mut script = Session::from_the_start(server.clone());
        assert_eq!(run(&mut script, "wait out OK"), ["ok"]);
        assert_eq!(run(&mut script, "timeout 0"), ["ok"]);
        // the second OK is not there yet: another thread prints it
        let sink = server.sink.clone();
        let printer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            sink.output(b"10 PRINT\r\nOK\r\n");
        });
        assert_eq!(run(&mut script, "wait out OK"), ["ok"]);
        printer.join().unwrap();
        // the late session finds only that one
        assert_eq!(run(&mut late, "wait out OK"), ["ok"]);
        assert_eq!(run(&mut late, "timeout 1"), ["ok"]);
        let refused = run(&mut late, "wait out OK");
        assert_eq!(refused, ["err the guest did not print 'OK' within 1 s"]);
    }

    /// `wait quiet` returns once the output has stopped growing, and what
    /// was printed by then is behind the next `wait out`.
    #[test]
    fn wait_quiet_waits_out_a_burst_and_passes_it() {
        let (server, _typed) = server(Arc::new(AtomicBool::new(false)));
        let mut session = Session::from_the_start(server.clone());
        let sink = server.sink.clone();
        let printer = thread::spawn(move || {
            for _ in 0..5 {
                sink.output(b"READY\r\n");
                thread::sleep(Duration::from_millis(15));
            }
        });
        let began = Instant::now();
        assert_eq!(run(&mut session, "wait quiet 60"), ["ok"]);
        assert!(began.elapsed() >= Duration::from_millis(60 + 4 * 15), "{:?}", began.elapsed());
        printer.join().unwrap();
        assert_eq!(run(&mut session, "timeout 1"), ["ok"]);
        assert!(run(&mut session, "wait out READY")[0].starts_with("err the guest did not print 'READY'"));
    }

    /// `wait stopped` answers at once for a halted machine and otherwise
    /// when the stop event comes, with the status line either way.
    #[test]
    fn wait_stopped_replies_with_the_status() {
        let halted = Arc::new(AtomicBool::new(true));
        let (server, _typed) = server(Arc::clone(&halted));
        let mut session = Session::from_the_start(server.clone());
        assert_eq!(run(&mut session, "wait stopped"), ["ok state=halted pc=0040 insns=7"]);

        halted.store(false, Ordering::SeqCst);
        let (sink, flag) = (server.sink.clone(), Arc::clone(&halted));
        let stopper = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            flag.store(true, Ordering::SeqCst);
            sink.event(DebugEvent::Stopped { reason: StopReason::Break, pc: 0x40, insn: None, watch: None });
        });
        assert_eq!(run(&mut session, "wait stopped"), ["ok state=halted pc=0040 insns=7"]);
        stopper.join().unwrap();

        halted.store(false, Ordering::SeqCst);
        assert_eq!(run(&mut session, "timeout 1"), ["ok"]);
        assert_eq!(run(&mut session, "wait stopped"), ["err the machine did not stop within 1 s"]);
    }

    /// A script runs its commands in order, types its keys, says what it
    /// was told to, and stops at the first refusal with the flag up.
    #[test]
    fn a_script_stops_at_its_first_refusal() {
        let line = |text: &str| ScriptLine { at: "test: line 1".into(), text: text.into() };
        let (srv, typed) = server(Arc::new(AtomicBool::new(true)));
        let script = Script { lines: vec![line("key A"), line("echo hello"), line("key B")] };
        assert!(script.lines.iter().all(|l| protocol::parse(&l.text).is_ok()));
        assert!(!script.starts_or_ends());
        assert!(spawn_script(srv.clone(), script, false).join().unwrap());
        assert_eq!(typed.try_iter().collect::<Vec<u8>>(), b"AB");
        assert!(!srv.shutdown.load(Ordering::SeqCst));

        let (srv, typed) = server(Arc::new(AtomicBool::new(true)));
        let script = Script { lines: vec![line("key A"), line("frobnicate"), line("key B"), line("run")] };
        assert!(script.starts_or_ends());
        assert!(!spawn_script(srv.clone(), script, false).join().unwrap());
        assert_eq!(typed.try_iter().collect::<Vec<u8>>(), b"A");
        assert!(srv.shutdown.load(Ordering::SeqCst));

        // its own kill ends it, the commands after it unrun, and that is
        // not a failure; a shutdown from elsewhere under it is
        let (srv, typed) = server(Arc::new(AtomicBool::new(true)));
        let script = Script { lines: vec![line("key A"), line("kill"), line("key B")] };
        assert!(spawn_script(srv.clone(), script, false).join().unwrap());
        assert_eq!(typed.try_iter().collect::<Vec<u8>>(), b"A");
        let (srv, typed) = server(Arc::new(AtomicBool::new(true)));
        srv.shutdown.store(true, Ordering::SeqCst);
        assert!(!spawn_script(srv.clone(), Script { lines: vec![line("key A")] }, false).join().unwrap());
        assert_eq!(typed.try_iter().count(), 0);
    }
}
