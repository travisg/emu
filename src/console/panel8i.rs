// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The PDP-8/I's front panel, on the PDP-8/E: the 8/E's own console shows
//! one register at a time, behind a selector knob, and the 8/I's shows them
//! all at once. The layout and the colors are off photographs of the panel,
//! and what each lamp and key does is Table 3-1 of the *PDP-8/I Maintenance
//! Manual* (DEC-8I-HR1A-D).
//!
//! The lamps: the data and instruction fields and the program counter along
//! the top, then the memory address, the memory buffer, the link and the
//! accumulator, and the step counter and the multiplier quotient, in threes
//! as the octal is; in the box at the right the instruction, the major
//! state, and ION, PAUSE and RUN. They are filaments: each shows its line's
//! share of the last frame's memory cycles, with a bulb's thermal lag.
//! Halted, the memory address and buffer are the last cycle's, or what EXAM
//! or DEP showed, and the program counter is where the machine goes on.
//! Three never light: WORD COUNT, CURRENT ADDRESS and BREAK, a disk
//! transfer's words moving all at once here. The step counter is the
//! extended arithmetic element's, and dark on a machine without one.
//!
//! The switches: three for each field and the twelve of the switch
//! register, down for a one, then the keys. START clears the accumulator,
//! the link and the flags and runs; LOAD ADD takes the switch register into
//! the program counter and the field switches into the fields; DEP, which
//! is lifted where the others are pressed, and EXAM step through memory.
//! Those and CONT act on a halted machine only. SING STEP and SING INST
//! stay where they are put: either one down stops the machine, and START
//! or CONT then does one instruction. On the machine SING STEP was one
//! memory cycle, a step the core does not have. The PANEL LOCK key turns
//! off every switch but the switch register's; POWER is drawn and does
//! nothing.
//!
//! [`PanelView8i`] is the panel on no particular host, drawing on any
//! [`Surface`].

use super::lamps::{self, duties, perceived, LampFilter};
use super::surface::{Color, Surface};
use super::{
    LampSnapshot, PanelCommand, PanelControl, Pdp8Panel, Pdp8PanelDisplay, PDP8_FIELDS, PDP8_INST, PDP8_LAC, PDP8_MA,
    PDP8_MB, PDP8_MQ, PDP8_PC, PDP8_ROWS, PDP8_SC, PDP8_STATE,
};

const WINDOW_W: u32 = 1340;
const WINDOW_H: u32 = 620;

/// Twenty-six columns, the switches' pitch, with the lamps above theirs:
/// data field, instruction field, twelve of the word, eight keys.
const COLS_X: i32 = 272;
const COL_PITCH: i32 = 40;
const WORD_COL: i32 = 6;
const LINK_COL: i32 = 5;
const KEY_COL: i32 = 18;

const HEADER_Y: i32 = 36;
const ROW_Y: i32 = 152;
const ROW_PITCH: i32 = 58;
const LAMP_HALF: i32 = 8;
const RIM_X: i32 = 40;
const RIM_W: u32 = 176;
const BOX_X: i32 = 976;
const BOX_W: u32 = 324;
const BOX_Y: i32 = 128;
const BOX_H: u32 = 240;
const BOX_PITCH: i32 = 28;
const KEY_NAMES_Y: i32 = 372;
const STRIP_Y: i32 = 402;
const LOWER_Y: i32 = 422;
const SWITCH_Y: i32 = 520;
const SWITCH_HALF: i32 = 50;
const LOCK_X: i32 = 76;
const POWER_Y: i32 = 488;
const LOCK_Y: i32 = 552;
const LOCK_R: i32 = 22;
/// Frames a key stays drawn pressed after a click.
const PRESS_FRAMES: u8 = 8;

const FRAME: Color = Color::RGB(0xa8, 0xa2, 0x9c);
const GLASS: Color = Color::RGB(0x0c, 0x0c, 0x0e);
const HEADER: Color = Color::RGB(0xc8, 0x66, 0x1c);
const INK: Color = Color::RGB(0xd0, 0xcc, 0xc4);
const LAMP_OFF: Color = Color::RGB(0x20, 0x1b, 0x1a);
const LAMP_EMBER: Color = Color::RGB(0xe0, 0x50, 0x18);
const LAMP_ON: Color = Color::RGB(0xff, 0xd8, 0x90);
const LAMP_GLOW: Color = Color::RGB(0xff, 0x90, 0x40);
const TERRACOTTA: Color = Color::RGB(0xb0, 0x5c, 0x30);
const IVORY: Color = Color::RGB(0xd8, 0xd4, 0xc4);
const METAL: Color = Color::RGB(0xb8, 0xb8, 0xb4);

/// A register's row: its line down the panel, its legend, its first
/// column, its lamps, and where they come from but for the two fields.
const ROWS: [(i32, &str, i32, i32, Option<usize>); 8] = [
    (0, "Program Counter", WORD_COL, 12, Some(PDP8_PC)),
    (1, "Memory Address", WORD_COL, 12, Some(PDP8_MA)),
    (2, "Memory Buffer", WORD_COL, 12, Some(PDP8_MB)),
    (3, "Accumulator", WORD_COL, 12, Some(PDP8_LAC)),
    (4, "Multiplier Quotient", WORD_COL, 12, Some(PDP8_MQ)),
    (0, "Data Field", 0, 3, None),
    (0, "Inst Field", 3, 3, None),
    (4, "Step Counter", 0, 5, Some(PDP8_SC)),
];

const INST_NAMES: [&str; 8] = ["And", "Tad", "Isz", "Dca", "Jms", "Jmp", "Iot", "Opr"];
/// The major states, in the STATE row's order from its bit of weight 200.
const STATE_NAMES: [(&str, &str); 6] =
    [("Fetch", ""), ("Execute", ""), ("Defer", ""), ("Word", "Count"), ("Current", "Address"), ("Break", "")];
const MISC_NAMES: [&str; 3] = ["Ion", "Pause", "Run"];

/// The RIM loader for the teletype's reader, printed on the glass for the
/// operator to key in.
const RIM_LOADER: [(u16, u16); 16] = [
    (0o7756, 0o6032),
    (0o7757, 0o6031),
    (0o7760, 0o5357),
    (0o7761, 0o6036),
    (0o7762, 0o7106),
    (0o7763, 0o7006),
    (0o7764, 0o7510),
    (0o7765, 0o5357),
    (0o7766, 0o7006),
    (0o7767, 0o6031),
    (0o7770, 0o5367),
    (0o7771, 0o6034),
    (0o7772, 0o7420),
    (0o7773, 0o3776),
    (0o7774, 0o3376),
    (0o7775, 0o5356),
];

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Key {
    Start,
    LoadAdd,
    Dep,
    Exam,
    Cont,
    Stop,
    SingStep,
    SingInst,
}

const KEYS: [(Key, &str, &str); 8] = [
    (Key::Start, "Start", ""),
    (Key::LoadAdd, "Load", "Add"),
    (Key::Dep, "Dep", ""),
    (Key::Exam, "Exam", ""),
    (Key::Cont, "Cont", ""),
    (Key::Stop, "Stop", ""),
    (Key::SingStep, "Sing", "Step"),
    (Key::SingInst, "Sing", "Inst"),
];

fn col_x(i: i32) -> i32 {
    COLS_X + i * COL_PITCH
}

fn row_y(i: i32) -> i32 {
    ROW_Y + i * ROW_PITCH
}

fn key_x(key: Key) -> i32 {
    col_x(KEY_COL + key as i32)
}

/// Line `i` of the box at the right.
fn box_y(i: i32) -> i32 {
    BOX_Y + 22 + i * BOX_PITCH
}

/// The switches are two colors in turn, a group at a time.
fn switch_color(col: i32) -> Color {
    let terracotta = match col - KEY_COL {
        0 | 6 | 7 => true,
        1..=5 => false,
        _ => (col / 3) % 2 == 0,
    };
    if terracotta { TERRACOTTA } else { IVORY }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
    Color::RGB(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b))
}

/// A lamp's face: dark through ember to a filament at temperature.
fn lamp_color(t: f32) -> Color {
    if t < 0.5 {
        mix(LAMP_OFF, LAMP_EMBER, t * 2.0)
    } else {
        mix(LAMP_EMBER, LAMP_ON, (t - 0.5) * 2.0)
    }
}

/// The panel: its lamps, its switches and keys and their hit-testing, on no
/// particular host.
pub struct PanelView8i {
    panel: Pdp8Panel,
    /// Commands to the run loop. Send errors are ignored: a dead CPU
    /// thread means shutdown is already in flight.
    control: PanelControl,
    prev: [LampSnapshot; PDP8_ROWS],
    bulbs: [[LampFilter; 16]; PDP8_ROWS],
    run: LampFilter,
    /// Frames left to draw each momentary key pressed.
    pressed: [u8; 8],
    sing_step: bool,
    sing_inst: bool,
    locked: bool,
}

impl PanelView8i {
    /// The view's size in pixels.
    pub const WIDTH: u32 = WINDOW_W;
    pub const HEIGHT: u32 = WINDOW_H;

    pub fn new(display: Pdp8PanelDisplay) -> Self {
        let Pdp8PanelDisplay { panel, control } = display;
        let prev = std::array::from_fn(|row| panel.snapshot(row));
        PanelView8i {
            panel,
            control,
            prev,
            bulbs: Default::default(),
            run: LampFilter::default(),
            pressed: [0; 8],
            sing_step: false,
            sing_inst: false,
            locked: false,
        }
    }

    fn update_bulbs(&mut self) {
        for row in 0..PDP8_ROWS {
            let now = self.panel.snapshot(row);
            let duty = duties(&now, &self.prev[row], self.panel.stopped(row));
            self.prev[row] = now;
            for (bulb, duty) in self.bulbs[row].iter_mut().zip(duty) {
                bulb.update(duty);
            }
        }
        self.run.update(if self.panel.halted() { 0.0 } else { 1.0 });
    }

    fn lamp(s: &mut dyn Surface, cx: i32, cy: i32, bulb: LampFilter) {
        let t = perceived(bulb.brightness);
        // a square lens with its corners off, and its glow on the glass
        let square = |s: &mut dyn Surface, half: i32, color: Color| {
            let side = (2 * half + 1) as u32;
            s.fill_rect(cx - half + 1, cy - half, side - 2, 1, color);
            s.fill_rect(cx - half, cy - half + 1, side, side - 2, color);
            s.fill_rect(cx - half + 1, cy + half, side - 2, 1, color);
        };
        if t > 0.1 {
            for grow in [2, 4] {
                square(s, LAMP_HALF + grow, Color::RGBA(LAMP_GLOW.r, LAMP_GLOW.g, LAMP_GLOW.b, (t * 50.0) as u8));
            }
        }
        square(s, LAMP_HALF, lamp_color(t));
    }

    /// A bar over a run of columns.
    fn bar(s: &mut dyn Surface, first: i32, n: i32, y: i32, h: u32, color: Color) {
        let x = col_x(first) - COL_PITCH / 2 + 2;
        s.fill_rect(x, y, (n * COL_PITCH - 4) as u32, h, color);
    }

    /// A switch, a wedge with a ridge across it: its top half pressed in,
    /// which is a zero, or its bottom half, a one. The half that stands out
    /// takes the light.
    fn switch(s: &mut dyn Surface, cx: i32, color: Color, down: bool) {
        let ridge = if down { 14 } else { -14 };
        for dy in -SWITCH_HALF..=SWITCH_HALF {
            let below = dy > ridge;
            let slope = if below { SWITCH_HALF - ridge } else { SWITCH_HALF + ridge };
            let off = (dy - ridge).abs() as f32 / slope as f32;
            let half = 18 - (off * 7.0) as i32;
            let base = if below == down { mix(color, GLASS, 0.55) } else { mix(color, INK, 0.15) };
            s.fill_rect(cx - half, SWITCH_Y + dy, (2 * half + 1) as u32, 1, mix(base, GLASS, off * 0.3));
        }
        s.fill_rect(cx - 18, SWITCH_Y + ridge, 37, 1, mix(color, Color::RGB(0xff, 0xff, 0xff), 0.5));
    }

    fn keylock(s: &mut dyn Surface, y: i32, turned: bool, name: &str) {
        lamps::circle(s, LOCK_X, y, LOCK_R, METAL);
        lamps::circle(s, LOCK_X, y, LOCK_R - 5, mix(METAL, GLASS, 0.4));
        let (w, h) = if turned { (34, 7) } else { (7, 34) };
        s.fill_rect(LOCK_X - w / 2, y - h / 2, w as u32, h as u32, INK);
        lamps::legend(s, LOCK_X + 86, y - 6, 1, name, INK);
    }

    fn outline(s: &mut dyn Surface, x: i32, y: i32, w: u32, h: u32) {
        s.fill_rect(x, y, w, 2, INK);
        s.fill_rect(x, y + h as i32 - 2, w, 2, INK);
        s.fill_rect(x, y, 2, h, INK);
        s.fill_rect(x + w as i32 - 2, y, 2, h, INK);
    }

    fn render_header(s: &mut dyn Surface) {
        s.fill_rect(RIM_X, HEADER_Y, WINDOW_W - 2 * RIM_X as u32, 68, INK);
        s.fill_rect(RIM_X + 3, HEADER_Y + 3, WINDOW_W - 2 * RIM_X as u32 - 6, 44, HEADER);
        s.fill_rect(RIM_X + 3, HEADER_Y + 50, WINDOW_W - 2 * RIM_X as u32 - 6, 15, HEADER);
        for (i, c) in ["d", "i", "g", "i", "t", "a", "l"].iter().enumerate() {
            let x = 164 + i as i32 * 19;
            s.fill_rect(x - 9, HEADER_Y + 8, 17, 34, INK);
            lamps::legend(s, x, HEADER_Y + 11, 2, c, HEADER);
        }
        lamps::legend(s, 396, HEADER_Y + 6, 3, "PDP-8/I", INK);
        lamps::legend(s, 358, HEADER_Y + 51, 1, "DIGITAL EQUIPMENT CORPORATION/MAYNARD, MASSACHUSETTS", INK);
    }

    pub fn render(&mut self, s: &mut dyn Surface) {
        self.update_bulbs();
        s.clear(FRAME);
        s.fill_rect(20, 20, WINDOW_W - 40, (LOWER_Y - 28) as u32, GLASS);
        s.fill_rect(20, LOWER_Y, WINDOW_W - 40, WINDOW_H - LOWER_Y as u32 - 20, GLASS);
        Self::render_header(s);

        Self::outline(s, RIM_X, BOX_Y, RIM_W, BOX_H);
        lamps::legend(s, RIM_X + RIM_W as i32 / 2, BOX_Y + 7, 1, "Rim Loader", INK);
        for (i, (address, word)) in RIM_LOADER.iter().enumerate() {
            let y = BOX_Y + 25 + i as i32 * 13;
            lamps::legend(s, RIM_X + 48, y, 1, &format!("{address:04o}"), INK);
            lamps::legend(s, RIM_X + 128, y, 1, &format!("{word:04o}"), INK);
        }

        // the registers, a bar over each octal digit's lamps
        for (line, name, first, n, source) in ROWS {
            let y = row_y(line);
            lamps::legend(s, (col_x(first) + col_x(first + n - 1)) / 2, y - 34, 1, name, INK);
            let short = n % 3;
            if short != 0 {
                Self::bar(s, first, short, y - 18, 3, INK);
            }
            for group in (short..n).step_by(3) {
                Self::bar(s, first + group, 3, y - 18, 3, INK);
            }
            for k in 0..n {
                // a register is its row's last lamps; the fields share a
                // source, six lamps from column 0
                let bulb = match source {
                    Some(row) => self.bulbs[row][(16 - n + k) as usize],
                    None => self.bulbs[PDP8_FIELDS][(10 + first + k) as usize],
                };
                Self::lamp(s, col_x(first + k), y, bulb);
            }
        }
        lamps::legend(s, col_x(LINK_COL), row_y(3) - 34, 1, "Link", INK);
        Self::bar(s, LINK_COL, 1, row_y(3) - 18, 3, INK);
        Self::lamp(s, col_x(LINK_COL), row_y(3), self.bulbs[PDP8_LAC][3]);

        // the box: instruction, major state, and the rest
        Self::outline(s, BOX_X, BOX_Y, BOX_W, BOX_H);
        for (i, name) in INST_NAMES.iter().enumerate() {
            let y = box_y(i as i32);
            lamps::legend(s, BOX_X + 32, y - 6, 1, name, INK);
            Self::lamp(s, BOX_X + 68, y, self.bulbs[PDP8_INST][8 + i]);
        }
        for (i, (above, below)) in STATE_NAMES.iter().enumerate() {
            let y = box_y(i as i32);
            if below.is_empty() {
                lamps::legend(s, BOX_X + 122, y - 6, 1, above, INK);
            } else {
                lamps::legend(s, BOX_X + 122, y - 13, 1, above, INK);
                lamps::legend(s, BOX_X + 122, y - 1, 1, below, INK);
            }
            Self::lamp(s, BOX_X + 172, y, self.bulbs[PDP8_STATE][8 + i]);
        }
        let misc = [self.bulbs[PDP8_STATE][14], self.bulbs[PDP8_STATE][15], self.run];
        for (i, (name, bulb)) in MISC_NAMES.iter().zip(misc).enumerate() {
            let y = box_y(i as i32);
            lamps::legend(s, BOX_X + 230, y - 6, 1, name, INK);
            Self::lamp(s, BOX_X + 280, y, bulb);
        }

        // the key names, and the strip that carries the switches' colors
        for (key, above, below) in KEYS {
            lamps::legend(s, key_x(key), KEY_NAMES_Y, 1, above, INK);
            lamps::legend(s, key_x(key), KEY_NAMES_Y + 13, 1, below, INK);
            Self::bar(s, KEY_COL + key as i32, 1, STRIP_Y, 6, switch_color(KEY_COL + key as i32));
        }
        for group in 0..6 {
            Self::bar(s, group * 3, 3, STRIP_Y, 6, switch_color(group * 3));
        }

        // the switches
        let (word, fields) = (self.panel.switches(), self.panel.field_switches());
        for col in 0..KEY_COL {
            let down = if col < WORD_COL { fields >> (5 - col) & 1 } else { word >> (17 - col) & 1 };
            Self::switch(s, col_x(col), switch_color(col), down != 0);
        }
        for (key, _, _) in KEYS {
            let frames = &mut self.pressed[key as usize];
            let pressed = *frames != 0;
            *frames = frames.saturating_sub(1);
            let down = match key {
                // the one that is lifted
                Key::Dep => !pressed,
                Key::SingStep => self.sing_step,
                Key::SingInst => self.sing_inst,
                _ => pressed,
            };
            Self::switch(s, key_x(key), switch_color(KEY_COL + key as i32), down);
        }
        Self::keylock(s, POWER_Y, true, "POWER");
        Self::keylock(s, LOCK_Y, self.locked, "PANEL LOCK");
    }

    fn send(&self, command: PanelCommand) {
        let _ = self.control.send(command);
    }

    /// Set the machine going, or on by one instruction with either of the
    /// SING keys down.
    fn go(&self) {
        self.send(if self.sing_step || self.sing_inst { PanelCommand::SingleCommand } else { PanelCommand::Run });
    }

    fn press(&mut self, key: Key) {
        self.pressed[key as usize] = PRESS_FRAMES;
        let halted = self.panel.halted();
        match key {
            Key::Stop => self.send(PanelCommand::Halt),
            Key::SingStep | Key::SingInst => {
                let down = if key == Key::SingStep { &mut self.sing_step } else { &mut self.sing_inst };
                *down = !*down;
                if *down && !halted {
                    self.send(PanelCommand::Halt);
                }
            }
            _ if !halted => {}
            Key::Start => {
                self.send(PanelCommand::Reset);
                self.go();
            }
            Key::Cont => self.go(),
            Key::LoadAdd => self.send(PanelCommand::LoadAddress),
            Key::Dep => self.send(PanelCommand::Enter),
            Key::Exam => self.send(PanelCommand::Display),
        }
    }

    /// A click at (x, y) in the view's pixels.
    pub fn click(&mut self, x: i32, y: i32) {
        if (x - LOCK_X).abs() <= LOCK_R && (y - LOCK_Y).abs() <= LOCK_R {
            self.locked = !self.locked;
            return;
        }
        let left = x - (COLS_X - COL_PITCH / 2);
        if left < 0 || (y - SWITCH_Y).abs() > SWITCH_HALF {
            return;
        }
        let col = left / COL_PITCH;
        if (WORD_COL..KEY_COL).contains(&col) {
            self.panel.toggle_switch((17 - col) as u8);
        } else if self.locked {
            // the lock leaves only the switch register
        } else if col < WORD_COL {
            self.panel.toggle_field_switch((5 - col) as u8);
        } else if let Some((key, _, _)) = KEYS.get((col - KEY_COL) as usize) {
            self.press(*key);
        }
    }
}

/// The panel in an SDL window of its own.
#[cfg(not(target_arch = "wasm32"))]
mod window {
    use super::{PanelView8i, Pdp8PanelDisplay, WINDOW_H, WINDOW_W};
    use crate::console::zoom::ZoomWindow;
    use sdl2::mouse::MouseButton;
    use sdl2::render::BlendMode;

    pub(crate) struct PanelWindow8i {
        view: PanelView8i,
        win: ZoomWindow,
    }

    impl PanelWindow8i {
        pub(crate) fn new(video: &sdl2::VideoSubsystem, title: &str, display: Pdp8PanelDisplay) -> Result<Self, String> {
            let mut win = ZoomWindow::new(video, title, "panel8i", (WINDOW_W, WINDOW_H), false)?;
            // the lamps' glow draws with alpha
            win.canvas().set_blend_mode(BlendMode::BLEND);
            Ok(PanelWindow8i { view: PanelView8i::new(display), win })
        }

        pub(crate) fn window_id(&self) -> u32 {
            self.win.id()
        }

        pub(crate) fn win(&mut self) -> &mut ZoomWindow {
            &mut self.win
        }

        pub(crate) fn render(&mut self) {
            self.win.draw(|c| self.view.render(c));
        }

        pub(crate) fn click(&mut self, x: i32, y: i32, button: MouseButton) {
            if button == MouseButton::Left {
                self.view.click(x, y);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use window::PanelWindow8i;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::surface::Framebuffer;
    use crate::console::RunLamp;
    use crate::cpu::pdp8::state;
    use crate::emulator::Control;
    use std::sync::mpsc::Receiver;

    fn view() -> (PanelView8i, Pdp8Panel, Receiver<Control>) {
        let panel = Pdp8Panel::new();
        let (tx, rx) = std::sync::mpsc::channel();
        (PanelView8i::new(Pdp8PanelDisplay { panel: panel.clone(), control: PanelControl(tx) }), panel, rx)
    }

    fn sent(rx: &Receiver<Control>) -> Vec<PanelCommand> {
        rx.try_iter()
            .map(|c| match c {
                Control::Panel(command) => command,
                _ => panic!("a panel sends panel commands"),
            })
            .collect()
    }

    fn press(v: &mut PanelView8i, rx: &Receiver<Control>, key: Key) -> Vec<PanelCommand> {
        v.click(key_x(key), SWITCH_Y);
        sent(rx)
    }

    /// The leftmost switches are the data field's, then the instruction
    /// field's, then the switch register's, bit 0 the high one.
    #[test]
    fn the_switches_are_the_fields_and_the_switch_register() {
        let (mut v, panel, _rx) = view();
        for col in [0, 5, 6, 17] {
            v.click(col_x(col), SWITCH_Y);
        }
        assert_eq!((panel.field_switches(), panel.switches()), (0o41, 0o4001));
        v.click(col_x(6), SWITCH_Y + SWITCH_HALF);
        assert_eq!(panel.switches(), 0o0001);
        v.click(col_x(6), SWITCH_Y + SWITCH_HALF + 5);
        assert_eq!(panel.switches(), 0o0001, "off the switch");
        assert!(col_x(25) + COL_PITCH / 2 < WINDOW_W as i32 - 20, "the last key is on the panel");
    }

    #[test]
    fn the_keys_send_their_commands_and_some_only_when_halted() {
        let (mut v, panel, rx) = view();
        let all = |v: &mut PanelView8i| {
            [Key::Start, Key::LoadAdd, Key::Dep, Key::Exam, Key::Cont, Key::Stop].map(|key| press(v, &rx, key))
        };
        use PanelCommand::*;
        let none = Vec::new;
        assert_eq!(all(&mut v), [none(), none(), none(), none(), none(), vec![Halt]]);
        panel.set_halted(true);
        assert_eq!(
            all(&mut v),
            [vec![Reset, Run], vec![LoadAddress], vec![Enter], vec![Display], vec![Run], vec![Halt]]
        );
    }

    /// The SING keys stay down: a running machine stops, and START and
    /// CONT do one instruction until both are up.
    #[test]
    fn the_sing_keys_make_start_and_cont_one_instruction() {
        use PanelCommand::*;
        let (mut v, panel, rx) = view();
        assert_eq!(press(&mut v, &rx, Key::SingInst), [Halt]);
        panel.set_halted(true);
        assert_eq!(press(&mut v, &rx, Key::Cont), [SingleCommand]);
        assert_eq!(press(&mut v, &rx, Key::SingStep), []);
        assert_eq!(press(&mut v, &rx, Key::SingInst), []);
        assert_eq!(press(&mut v, &rx, Key::Start), [Reset, SingleCommand], "SING STEP is still down");
        assert_eq!(press(&mut v, &rx, Key::SingStep), []);
        assert_eq!(press(&mut v, &rx, Key::Cont), [Run]);
    }

    #[test]
    fn the_panel_lock_leaves_only_the_switch_register() {
        let (mut v, panel, rx) = view();
        panel.set_halted(true);
        v.click(LOCK_X, LOCK_Y);
        assert_eq!(press(&mut v, &rx, Key::Cont), []);
        v.click(col_x(0), SWITCH_Y);
        v.click(col_x(17), SWITCH_Y);
        assert_eq!((panel.field_switches(), panel.switches()), (0, 1));
        v.click(LOCK_X, LOCK_Y);
        assert_eq!(press(&mut v, &rx, Key::Cont), [PanelCommand::Run]);
    }

    /// Each lamp is lit by its own bit and no other: one bit of one row at
    /// a time, halted, the lamp at its place on the glass is the only one.
    #[test]
    fn each_lamp_is_its_own_bit() {
        let mut places = vec![(PDP8_LAC, 0o10000, col_x(LINK_COL), row_y(3))];
        for (line, row) in [PDP8_PC, PDP8_MA, PDP8_MB, PDP8_LAC, PDP8_MQ].into_iter().enumerate() {
            places.extend((0..12).map(|k| (row, 0o4000 >> k, col_x(WORD_COL + k), row_y(line as i32))));
        }
        places.extend((0..5).map(|k| (PDP8_SC, 0o20 >> k, col_x(k), row_y(4))));
        places.extend((0..6).map(|k| (PDP8_FIELDS, 0o40 >> k, col_x(k), row_y(0))));
        places.extend((0..8).map(|k| (PDP8_INST, 0o200 >> k, BOX_X + 68, box_y(k))));
        for (weight, x, line) in [
            (state::FETCH, 172, 0),
            (state::EXECUTE, 172, 1),
            (state::DEFER, 172, 2),
            (state::ION, 280, 0),
            (state::PAUSE, 280, 1),
        ] {
            places.push((PDP8_STATE, weight, BOX_X + x, box_y(line)));
        }
        let run = (BOX_X + 280, box_y(2));
        let mut fb = Framebuffer::new(WINDOW_W, WINDOW_H);
        let lit = |fb: &Framebuffer, x: i32, y: i32| {
            let o = (y as usize * WINDOW_W as usize + x as usize) * 4;
            fb.pixels[o..o + 3] != [LAMP_OFF.r, LAMP_OFF.g, LAMP_OFF.b]
        };
        for &(row, weight, x, y) in &places {
            let (mut v, panel, _rx) = view();
            panel.set_halted(true);
            panel.set_stopped(row, weight);
            v.render(&mut fb);
            let on: Vec<_> = places.iter().map(|p| (p.2, p.3)).chain([run]).filter(|p| lit(&fb, p.0, p.1)).collect();
            assert_eq!(on, [(x, y)], "row {row} bit {weight:o}");
        }
        let (mut v, _panel, _rx) = view();
        v.render(&mut fb);
        assert!(lit(&fb, run.0, run.1), "RUN on a running machine");
    }
}
