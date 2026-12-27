// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The `screenshot` command, on the emulator itself: a PDP-8 with a program
//! off a tape, its front panels and its terminal in windows of SDL's dummy
//! driver.

use emu::console::panel8e::PanelView8e;
use emu::console::panel8i::PanelView8i;
use emu::console::vt100_view::ScreenView;
use emu::dev::pdp8::punch_bin;
use std::path::Path;
use std::process::{Command, Output};

fn emu(dir: &Path, system: &str, commands: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_emu"));
    c.current_dir(dir).args(["-s", system, "-r", "prog.bin"]);
    c.env("SDL_VIDEODRIVER", "dummy").env("SDL_AUDIODRIVER", "dummy").env("SDL_RENDER_DRIVER", "software");
    c.env("HOME", dir).env("XDG_CONFIG_HOME", dir).stdin(std::process::Stdio::null());
    for line in commands {
        c.args(["--do", line]);
    }
    c.output().unwrap()
}

/// A PNG's bytes and its size.
fn png(path: &Path) -> (Vec<u8>, (u32, u32)) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..16], b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let size = (word(16), word(20));
    (bytes, size)
}

#[test]
fn a_command_photographs_a_window() {
    let dir = std::env::temp_dir().join(format!("emu-screenshot-run-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // CLA; TAD 206; TLS; TSF; JMP .-1; JMP .; '8'
    let program = [0o7200, 0o1206, 0o6046, 0o6041, 0o5203, 0o5205, 0o0270];
    std::fs::write(dir.join("prog.bin"), punch_bin(0o200, &program)).unwrap();

    let ran = emu(
        &dir,
        "pdp8-bin-panel-panel8e-vt100",
        &[
            "screenshot vt100 before.png",
            "run",
            "wait out 8",
            "screenshot vt100 after it.png",
            "screenshot panel 8i.png",
            "screenshot panel8e 8e.png",
            "kill",
        ],
    );
    let said = String::from_utf8_lossy(&ran.stderr).to_string() + &String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success(), "{said}");
    let (before, size) = png(&dir.join("before.png"));
    let (after, _) = png(&dir.join("after it.png"));
    assert_eq!(size, (ScreenView::WIDTH, ScreenView::HEIGHT));
    assert_ne!(before, after, "the 8 is on the screen");
    assert_eq!(png(&dir.join("8i.png")).1, (PanelView8i::WIDTH, PanelView8i::HEIGHT));
    assert_eq!(png(&dir.join("8e.png")).1, (PanelView8e::WIDTH, PanelView8e::HEIGHT));

    // refused, each with its reason, and the run with it
    for (system, command, why) in [
        ("pdp8-bin-panel-vt100", "screenshot x.png", "which window? panel, vt100"),
        ("pdp8-bin-panel-vt100", "screenshot tape x.png", "no tape window is open: there is panel, vt100"),
        ("pdp8-bin-panel", "screenshot prog.bin", "prog.bin: there already, and not a PNG"),
        ("pdp8-bin", "screenshot x.png", "this machine has no window"),
    ] {
        let ran = emu(&dir, system, &[command, "kill"]);
        let said = String::from_utf8_lossy(&ran.stderr);
        assert!(!ran.status.success() && said.contains(why), "{system}: {command}: {said}");
        assert!(!dir.join("x.png").exists());
    }
    std::fs::remove_dir_all(&dir).ok();
}
