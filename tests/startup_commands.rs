// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! A config file's commands, end to end: the emulator itself, run on a
//! config file that builds an Altair 8800 around a program written here and
//! then drives it -- a breakpoint, `run`, a wait for its banner, keys, a
//! wait for their echo and for the stop -- with the verdict in the exit
//! status. The control is the same file waiting for text that never comes.
//!
//! The emulator's stdin is a pipe held open for its whole life: with it
//! closed the terminal frontend takes the end of input for Ctrl-D and shuts
//! the machine down under the commands.

use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Prints READY, then echoes every key until a period, which halts it:
/// the 2SIO's port 0 at 0x10/0x11.
const PROGRAM: &[u8] = &[
    0x3e, 0x03, // 0000 MVI A,03    master reset
    0xd3, 0x10, // 0002 OUT 10
    0x3e, 0x15, // 0004 MVI A,15    8N1, /16
    0xd3, 0x10, // 0006 OUT 10
    0x21, 0x2b, 0x00, // 0008 LXI H,002B
    0x7e, // 000B MOV A,M
    0xb7, // 000C ORA A
    0xca, 0x16, 0x00, // 000D JZ 0016
    0xd3, 0x11, // 0010 OUT 11
    0x23, // 0012 INX H
    0xc3, 0x0b, 0x00, // 0013 JMP 000B
    0xdb, 0x10, // 0016 IN 10
    0xe6, 0x01, // 0018 ANI 01      a character has come
    0xca, 0x16, 0x00, // 001A JZ 0016
    0xdb, 0x11, // 001D IN 11
    0xfe, 0x2e, // 001F CPI '.'
    0xca, 0x29, 0x00, // 0021 JZ 0029
    0xd3, 0x11, // 0024 OUT 11
    0xc3, 0x16, 0x00, // 0026 JMP 0016
    0xf3, // 0029 DI
    0x76, // 002A HLT
    b'R', b'E', b'A', b'D', b'Y', b'\r', b'\n', 0, // 002B
];

/// Run the emulator on a config file made of the machine's settings and
/// `commands`, to its end.
fn run(dir: &Path, name: &str, commands: &str) -> Output {
    let image = dir.join("echo.bin");
    std::fs::write(&image, PROGRAM).unwrap();
    let config = dir.join(name);
    let text = format!("# an 8800 that echoes\nmachine altair8800\nboot = image\nimage = {}\n{commands}", image.display());
    std::fs::write(&config, text).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_emu"))
        .arg(&config)
        .arg("--no-throttle")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // held open until the emulator is done: wait_with_output would close it
    let stdin = child.stdin.take();
    let output = child.wait_with_output().unwrap();
    drop(stdin);
    output
}

#[test]
fn a_config_files_commands_drive_the_machine() {
    let dir = std::env::temp_dir().join(format!("emu-startup-commands-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let passed = run(
        &dir,
        "pass.cfg",
        "break 29\nrun\nwait out READY\nkey hello\nwait out hello\necho typed and echoed\nkey .\nwait stopped\nkill\n",
    );
    let (stdout, stderr) = (String::from_utf8_lossy(&passed.stdout), String::from_utf8_lossy(&passed.stderr));
    assert!(passed.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    // in order: the banner, the echo, the script's own word, the stop at the breakpoint
    let mut at = 0;
    for want in ["READY", "hello", "typed and echoed", "state=halted reason=break pc=0029"] {
        match stdout[at..].find(want) {
            Some(i) => at += i + want.len(),
            None => panic!("no {want:?} after byte {at} of:\n{stdout}"),
        }
    }

    // the control: text that never comes fails the run, naming the line
    let failed = run(&dir, "fail.cfg", "run\nwait out READY\ntimeout 1\nwait out NEVER\nkill\n");
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(!failed.status.success(), "a wait that timed out passed");
    assert!(stderr.contains("fail.cfg: line 8: wait out NEVER: the guest did not print 'NEVER' within 1 s"), "{stderr}");

    // and a file whose command the port would not take never starts
    let refused = run(&dir, "bad.cfg", "run\nwait for it\n");
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success());
    assert!(stderr.contains("bad.cfg: line 6: wait takes"), "{stderr}");

    std::fs::remove_dir_all(&dir).ok();
}
