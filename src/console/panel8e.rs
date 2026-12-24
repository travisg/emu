// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The PDP-8/E's programmer's console, after the machine's own: the three
//! lamps of extended memory address and the twelve of memory address
//! across the top, a row of twelve under them that the selector knob gives
//! to one of six registers -- STATE, STATUS, AC, MD, MQ or BUS -- with the
//! RUN lamp beside it, and below those the twelve toggles of the switch
//! register and the keys: ADDR LOAD, EXTD ADDR LOAD, CLEAR, CONT, EXAM,
//! HALT, SING STEP and DEP. Lamps and toggles are grouped in threes, as
//! the octal the machine is read in groups them. The layout is the
//! console's; the colors and the lettering are invented. The PDP-8/I's
//! panel (`panel8i.rs`), which shows every register at once, is the other
//! one this machine can have.
//!
//! The lamps show each line's share of the last frame's memory cycles, as
//! the Altair's do, through the eye's square root: a register that changes
//! every cycle is a glow and one that holds is lit or dark. Halted, no
//! cycles pass and each row shows what the machine holds: the address of
//! the next instruction and the last word memory gave, or what EXAM or DEP
//! last showed, with RUN out.
//!
//! The selector is the column of names at the left: click one, or click
//! the row's legend to step round. A key is pressed by clicking it. As on
//! the machine, ADDR LOAD, EXTD ADDR LOAD, CLEAR, EXAM and DEP act only
//! while it is halted. Two keys are not the machine's own: HALT and SING
//! STEP were toggles that stayed where they were put, HALT stopping the
//! machine for as long as it was down and SING STEP making CONT do one
//! memory cycle; here each is a key, HALT stopping the machine and SING
//! STEP doing one instruction, which is the other panels' divergence too.
//! The key switch and the SW toggle are not drawn: nothing here reads them.
//!
//! [`PanelView8e`] is the panel on no particular host, drawing on any
//! [`Surface`].

use super::lamps::{self, duties};
use super::surface::{Color, Surface};
use super::{
    LampSnapshot, PanelCommand, PanelControl, Pdp8Panel, Pdp8PanelDisplay, PDP8E_MA, PDP8E_STATE, PDP8E_STATUS, PDP8_LAC,
    PDP8_MB, PDP8_MQ, PDP8_ROWS,
};

const WINDOW_W: u32 = 1200;
const WINDOW_H: u32 = 400;

const COL_PITCH: i32 = 44;
const GROUP_GAP: i32 = 14;
/// The first of the fifteen columns: the extended address's high bit.
const COLS_X: i32 = 180;
const LAMP_R: i32 = 9;
const TITLE_Y: i32 = 20;
const ADDRESS_Y: i32 = 110;
const REGISTER_Y: i32 = 196;
const SWITCH_Y: i32 = 330;
const PADDLE_W: u32 = 26;
const PADDLE_H: i32 = 30;
/// Frames a key stays drawn pressed after a click.
const PRESS_FRAMES: u8 = 8;

const PANEL_BG: Color = Color::RGB(0x24, 0x1f, 0x1c);
const PANEL_BAND: Color = Color::RGB(0x3a, 0x2c, 0x22);
const PANEL_LOWER: Color = Color::RGB(0x18, 0x15, 0x13);
const PANEL_INK: Color = Color::RGB(0xf0, 0xe8, 0xd8);
const DIM_INK: Color = Color::RGB(0xa0, 0x94, 0x80);
const ACCENT: Color = Color::RGB(0xe8, 0x8a, 0x1c);
const LAMP_OFF: Color = Color::RGB(0x38, 0x1c, 0x08);
const LAMP_ON: Color = Color::RGB(0xff, 0xc8, 0x50);
const LAMP_BEZEL: Color = Color::RGB(0x0c, 0x0a, 0x08);
/// The paddles alternate in threes between the console's two colors.
const PADDLE_A: Color = Color::RGB(0xd8, 0x80, 0x18);
const PADDLE_B: Color = Color::RGB(0xe8, 0xc8, 0x38);
const PADDLE_KEY: Color = Color::RGB(0xd8, 0xd0, 0xc0);
const PADDLE_SHADE: Color = Color::RGB(0x50, 0x40, 0x28);

/// The selector's positions, in the knob's order, with the row each shows.
const SELECTOR: [(&str, usize); 6] = [
    ("STATE", PDP8E_STATE),
    ("STATUS", PDP8E_STATUS),
    ("AC", PDP8_LAC),
    ("MD", PDP8_MB),
    ("MQ", PDP8_MQ),
    ("BUS", PDP8_MB),
];
/// Where the selector stands at power on: the accumulator.
const SELECTOR_AC: usize = 2;

/// What the twelve lamps are, left to right, under STATE and STATUS.
const STATE_NAMES: [&str; 12] = ["F", "D", "E", "IR0", "IR1", "IR2", "MDIR", "DATA", "SW", "PAUS", "BKIP", "BRK"];
const STATUS_NAMES: [&str; 12] = ["LINK", "GT", "INTB", "NOIN", "ION", "UM", "IF0", "IF1", "IF2", "DF0", "DF1", "DF2"];

/// The keys, left to right: two lines of legend and what a press sends.
/// The last field says whether the key acts only on a halted machine.
const KEYS: [(&str, &str, PanelCommand, bool); 8] = [
    ("ADDR", "LOAD", PanelCommand::AddrLoad, true),
    ("EXTD", "ADDR", PanelCommand::ExtdAddrLoad, true),
    ("CLEAR", "", PanelCommand::Reset, true),
    ("CONT", "", PanelCommand::Run, false),
    ("EXAM", "", PanelCommand::Display, true),
    ("HALT", "", PanelCommand::Halt, false),
    ("SING", "STEP", PanelCommand::SingleCommand, false),
    ("DEP", "", PanelCommand::Enter, true),
];

/// Column `i` of the fifteen, the extended address's high bit at 0:
/// grouped in threes.
fn col_x(i: i32) -> i32 {
    COLS_X + i * COL_PITCH + (i / 3) * GROUP_GAP
}

/// Column `k` of a twelve-lamp row, under the memory address's twelve.
fn word_x(k: i32) -> i32 {
    col_x(k + 3)
}

fn key_x(i: i32) -> i32 {
    col_x(14) + COL_PITCH + 30 + i * 32
}

/// A lamp's face for the fraction of the frame it was lit: linear light,
/// seen through the eye's square root.
fn lamp_color(duty: f32) -> Color {
    let t = duty.clamp(0.0, 1.0).sqrt();
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
    Color::RGB(mix(LAMP_OFF.r, LAMP_ON.r), mix(LAMP_OFF.g, LAMP_ON.g), mix(LAMP_OFF.b, LAMP_ON.b))
}

/// The panel: its lamps, its selector, its toggles and keys and their
/// hit-testing, on no particular host.
pub struct PanelView8e {
    panel: Pdp8Panel,
    /// Commands to the run loop. Send errors are ignored: a dead CPU
    /// thread means shutdown is already in flight.
    control: PanelControl,
    prev: [LampSnapshot; PDP8_ROWS],
    /// The selector's position, an index into `SELECTOR`.
    selected: usize,
    /// Frames left to draw each key pressed.
    pressed: [u8; 8],
}

impl PanelView8e {
    /// The view's size in pixels.
    pub const WIDTH: u32 = WINDOW_W;
    pub const HEIGHT: u32 = WINDOW_H;

    pub fn new(display: Pdp8PanelDisplay) -> Self {
        let Pdp8PanelDisplay { panel, control } = display;
        let prev = std::array::from_fn(|row| panel.snapshot(row));
        PanelView8e { panel, control, prev, selected: SELECTOR_AC, pressed: [0; 8] }
    }

    /// Which register the row of twelve shows.
    pub fn selected(&self) -> &'static str {
        SELECTOR[self.selected].0
    }

    fn lamp(s: &mut dyn Surface, cx: i32, cy: i32, duty: f32) {
        lamps::circle(s, cx, cy, LAMP_R + 3, LAMP_BEZEL);
        lamps::circle(s, cx, cy, LAMP_R, lamp_color(duty));
    }

    /// A paddle: up, down, or level when it is a key at rest.
    fn paddle(s: &mut dyn Surface, cx: i32, cy: i32, way: i32, color: Color) {
        let half = PADDLE_W as i32 / 2;
        s.fill_rect(cx - half - 2, cy - 4, PADDLE_W + 4, 8, PADDLE_SHADE);
        let (top, len) = match way {
            1 => (cy - PADDLE_H, PADDLE_H),
            -1 => (cy, PADDLE_H),
            _ => (cy - PADDLE_H / 2, PADDLE_H),
        };
        s.fill_rect(cx - half, top, PADDLE_W, len as u32, color);
        // the lip a finger goes on, at the paddle's far end
        let lip = if way == 1 { top } else { top + len - 5 };
        s.fill_rect(cx - half, lip, PADDLE_W, 5, PADDLE_SHADE);
    }

    fn update_duties(&mut self) -> [[f32; 16]; PDP8_ROWS] {
        let mut out = [[0.0; 16]; PDP8_ROWS];
        for (row, d) in out.iter_mut().enumerate() {
            let now = self.panel.snapshot(row);
            *d = duties(&now, &self.prev[row], self.panel.stopped(row));
            self.prev[row] = now;
        }
        out
    }

    pub fn render(&mut self, s: &mut dyn Surface) {
        let duty = self.update_duties();
        let halted = self.panel.halted();
        s.clear(PANEL_BG);
        s.fill_rect(0, 52, WINDOW_W, 6, ACCENT);
        s.fill_rect(0, 58, WINDOW_W, (REGISTER_Y + 44 - 58) as u32, PANEL_BAND);
        let lower = REGISTER_Y + 44;
        s.fill_rect(0, lower, WINDOW_W, WINDOW_H - lower as u32, PANEL_LOWER);

        lamps::text(s, 40, TITLE_Y, 3, "DIGITAL", PANEL_INK);
        lamps::text(s, 220, TITLE_Y, 3, "PDP-8/E", ACCENT);

        // the extended address and the address: indicator 1 on is the
        // row's fifteen bits, high first
        lamps::text_centered(s, (col_x(0) + col_x(2)) / 2, ADDRESS_Y - 40, 1, "EMA", PANEL_INK);
        lamps::text_centered(s, (col_x(3) + col_x(14)) / 2, ADDRESS_Y - 40, 1, "MEMORY ADDRESS", PANEL_INK);
        for c in 0..15 {
            let x = col_x(c);
            let name = if c < 3 { format!("{c}") } else { format!("{}", c - 3) };
            lamps::text_centered(s, x, ADDRESS_Y - 24, 1, &name, DIM_INK);
            Self::lamp(s, x, ADDRESS_Y, duty[PDP8E_MA][1 + c as usize]);
        }

        // the selector's names, the one in force marked
        for (i, (name, _)) in SELECTOR.iter().enumerate() {
            let y = REGISTER_Y - 42 + i as i32 * 14;
            let ink = if i == self.selected { ACCENT } else { DIM_INK };
            if i == self.selected {
                s.fill_rect(34, y + 2, 5, 5, ACCENT);
            }
            lamps::text(s, 46, y, 1, name, ink);
        }

        // the row of twelve, and what each lamp is under the two rows that
        // are not a number
        let (title, row) = SELECTOR[self.selected];
        lamps::text_centered(s, (word_x(0) + word_x(11)) / 2, REGISTER_Y - 40, 1, title, PANEL_INK);
        for k in 0..12 {
            let x = word_x(k);
            let name = match row {
                PDP8E_STATE => STATE_NAMES[k as usize].to_string(),
                PDP8E_STATUS => STATUS_NAMES[k as usize].to_string(),
                _ => format!("{k}"),
            };
            lamps::text_centered(s, x, REGISTER_Y - 24, 1, &name, DIM_INK);
            Self::lamp(s, x, REGISTER_Y, duty[row][4 + k as usize]);
        }
        let run_x = col_x(1);
        lamps::text_centered(s, run_x, REGISTER_Y - 24, 1, "RUN", PANEL_INK);
        Self::lamp(s, run_x, REGISTER_Y, if halted { 0.0 } else { 1.0 });

        // the switch register
        let switches = self.panel.switches();
        lamps::text_centered(s, (word_x(0) + word_x(11)) / 2, lower + 14, 1, "SWITCH REGISTER", PANEL_INK);
        for k in 0..12 {
            let x = word_x(k);
            lamps::text_centered(s, x, lower + 30, 2, &format!("{k}"), DIM_INK);
            let up = switches >> (11 - k) & 1 != 0;
            let color = if (k / 3) % 2 == 0 { PADDLE_A } else { PADDLE_B };
            Self::paddle(s, x, SWITCH_Y, if up { 1 } else { -1 }, color);
        }

        // the keys
        for (i, (above, below, _, _)) in KEYS.iter().enumerate() {
            let x = key_x(i as i32);
            lamps::text_centered(s, x, lower + 14, 1, above, PANEL_INK);
            lamps::text_centered(s, x, lower + 26, 1, below, PANEL_INK);
            let frames = self.pressed[i];
            Self::paddle(s, x, SWITCH_Y, if frames == 0 { 0 } else { -1 }, PADDLE_KEY);
            self.pressed[i] = frames.saturating_sub(1);
        }
    }

    /// A click at (x, y) in the view's pixels.
    pub fn click(&mut self, x: i32, y: i32) {
        // the selector's names
        for i in 0..SELECTOR.len() {
            let top = REGISTER_Y - 42 + i as i32 * 14;
            if (30..150).contains(&x) && (top - 2..top + 12).contains(&y) {
                self.selected = i;
                return;
            }
        }
        // the row's own legend steps the selector round
        if (word_x(0) - 20..word_x(11) + 20).contains(&x) && (REGISTER_Y - 46..REGISTER_Y - 12).contains(&y) {
            self.selected = (self.selected + 1) % SELECTOR.len();
            return;
        }
        for k in 0..12 {
            if (x - word_x(k)).abs() <= COL_PITCH / 2 - 2 && (y - SWITCH_Y).abs() <= PADDLE_H + 6 {
                self.panel.toggle_switch(11 - k as u8);
                return;
            }
        }
        for (i, (_, _, command, when_halted)) in KEYS.iter().enumerate() {
            if (x - key_x(i as i32)).abs() <= 15 && (y - SWITCH_Y).abs() <= PADDLE_H + 6 {
                self.pressed[i] = PRESS_FRAMES;
                if !*when_halted || self.panel.halted() {
                    let _ = self.control.send(*command);
                }
                return;
            }
        }
    }
}

/// The panel in an SDL window of its own.
#[cfg(not(target_arch = "wasm32"))]
mod window {
    use super::{Pdp8PanelDisplay, PanelView8e, WINDOW_H, WINDOW_W};
    use sdl2::mouse::MouseButton;
    use sdl2::render::Canvas;
    use sdl2::video::Window;

    pub(crate) struct PanelWindow8e {
        id: u32,
        view: PanelView8e,
        canvas: Canvas<Window>,
    }

    impl PanelWindow8e {
        pub(crate) fn new(video: &sdl2::VideoSubsystem, title: &str, display: Pdp8PanelDisplay) -> Result<Self, String> {
            let window = video.window(title, WINDOW_W, WINDOW_H).position_centered().build().map_err(|e| e.to_string())?;
            let canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
            Ok(PanelWindow8e { id: canvas.window().id(), view: PanelView8e::new(display), canvas })
        }

        pub(crate) fn window_id(&self) -> u32 {
            self.id
        }

        pub(crate) fn render(&mut self) {
            self.view.render(&mut self.canvas);
            self.canvas.present();
        }

        pub(crate) fn click(&mut self, x: i32, y: i32, button: MouseButton) {
            if button == MouseButton::Left {
                self.view.click(x, y);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use window::PanelWindow8e;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::surface::Framebuffer;
    use crate::emulator::Control;

    fn view() -> (PanelView8e, Pdp8Panel, std::sync::mpsc::Receiver<Control>) {
        let panel = Pdp8Panel::new();
        let (tx, rx) = std::sync::mpsc::channel();
        (PanelView8e::new(Pdp8PanelDisplay { panel: panel.clone(), control: PanelControl(tx) }), panel, rx)
    }

    fn sent(rx: &std::sync::mpsc::Receiver<Control>) -> Option<PanelCommand> {
        match rx.try_recv() {
            Ok(Control::Panel(command)) => Some(command),
            _ => None,
        }
    }

    /// Threes, with the extended address's three a group of their own, and
    /// everything inside the window.
    #[test]
    fn the_columns_group_in_threes() {
        let gap = |i: i32| col_x(i + 1) - col_x(i);
        assert_eq!(gap(0), COL_PITCH);
        assert_eq!(gap(2), COL_PITCH + GROUP_GAP, "EMA | MA");
        assert_eq!(gap(5), COL_PITCH + GROUP_GAP);
        assert_eq!(gap(13), COL_PITCH);
        assert_eq!(word_x(0), col_x(3), "the row of twelve is under the address's twelve");
        assert!(key_x(0) > col_x(14) + COL_PITCH / 2, "the keys clear the lamps");
        assert!(key_x(7) + 20 < WINDOW_W as i32);
    }

    /// A toggle is the switch register's bit, the leftmost bit 0, the high
    /// one.
    #[test]
    fn the_toggles_are_the_switch_register() {
        let (mut v, panel, _rx) = view();
        v.click(word_x(0), SWITCH_Y);
        assert_eq!(panel.switches(), 0o4000);
        v.click(word_x(11), SWITCH_Y + 10);
        assert_eq!(panel.switches(), 0o4001);
        v.click(word_x(0), SWITCH_Y - 10);
        assert_eq!(panel.switches(), 0o0001);
    }

    /// The keys send what they are, the ones the machine interlocked only
    /// while it is halted.
    #[test]
    fn the_keys_send_their_commands_and_some_only_when_halted() {
        use crate::console::RunLamp;
        let (mut v, panel, rx) = view();
        // running: CONT, HALT and SING STEP go through, the rest do not
        for i in 0..8 {
            v.click(key_x(i), SWITCH_Y);
        }
        let mut got = Vec::new();
        while let Some(c) = sent(&rx) {
            got.push(c);
        }
        assert_eq!(got, [PanelCommand::Run, PanelCommand::Halt, PanelCommand::SingleCommand]);
        panel.set_halted(true);
        for i in 0..8 {
            v.click(key_x(i), SWITCH_Y);
        }
        let mut got = Vec::new();
        while let Some(c) = sent(&rx) {
            got.push(c);
        }
        assert_eq!(
            got,
            [
                PanelCommand::AddrLoad,
                PanelCommand::ExtdAddrLoad,
                PanelCommand::Reset,
                PanelCommand::Run,
                PanelCommand::Display,
                PanelCommand::Halt,
                PanelCommand::SingleCommand,
                PanelCommand::Enter,
            ]
        );
    }

    /// The selector is picked by name or stepped round by the legend.
    #[test]
    fn the_selector_picks_the_row_of_twelve() {
        let (mut v, _panel, _rx) = view();
        assert_eq!(v.selected(), "AC");
        v.click(60, REGISTER_Y - 42 + 4);
        assert_eq!(v.selected(), "STATE");
        v.click(60, REGISTER_Y - 42 + 5 * 14 + 4);
        assert_eq!(v.selected(), "BUS");
        v.click(word_x(5), REGISTER_Y - 30);
        assert_eq!(v.selected(), "STATE", "round from the last to the first");
    }

    /// Halted, a lamp is lit where its bit is set: the address row's
    /// fifteen and the selected register's twelve, and RUN is out.
    #[test]
    fn halted_lamps_show_the_registers() {
        use crate::console::RunLamp;
        let (mut v, panel, _rx) = view();
        panel.set_halted(true);
        panel.set_stopped(PDP8E_MA, 0o40001);
        panel.set_stopped(PDP8_LAC, 0o4000);
        let mut fb = Framebuffer::new(WINDOW_W, WINDOW_H);
        v.render(&mut fb);
        let lit = |fb: &Framebuffer, x: i32, y: i32| {
            let o = (y as usize * WINDOW_W as usize + x as usize) * 4;
            (fb.pixels[o], fb.pixels[o + 1], fb.pixels[o + 2]) == (LAMP_ON.r, LAMP_ON.g, LAMP_ON.b)
        };
        assert!(lit(&fb, col_x(0), ADDRESS_Y), "field 4's high bit");
        assert!(!lit(&fb, col_x(1), ADDRESS_Y));
        assert!(lit(&fb, col_x(14), ADDRESS_Y), "the address's low bit");
        assert!(lit(&fb, word_x(0), REGISTER_Y), "AC bit 0");
        assert!(!lit(&fb, word_x(11), REGISTER_Y));
        assert!(!lit(&fb, col_x(1), REGISTER_Y), "RUN is out");
        panel.set_halted(false);
        // no cycles have passed, so the rows still stand; RUN is the change
        v.render(&mut fb);
        assert!(lit(&fb, col_x(1), REGISTER_Y), "RUN");
    }
}
