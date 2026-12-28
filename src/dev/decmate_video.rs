// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The DECmate II's screen: an SMC CRT9007 and the logic around it, device
//! 12 of the 6120's bus.
//!
//! The controller draws out of control panel memory, which it reads a data
//! row at a time. A table there has two words for each of the 24 rows, the
//! address the row's characters start at and whether they are double width
//! or height; a character is a word, its code in the low eight bits and its
//! attributes in the high four. Here the whole frame is read at once, at
//! the vertical retrace, and left in a [`Screen`] for a window to draw:
//! nothing in the machine can tell, since a program that cares changes the
//! screen during the retrace.
//!
//! The sources are the *DECmate II Specification* of January 1983, sections
//! 4.2 and 6.1, and the boot rom, which wins where the two differ: its video
//! enable bit (`BLANK`) is on for a blank screen, and the lines of a user
//! defined character come with their four bits reversed.
//!
//! Not here: smooth scrolling and the scrolling region's registers, light
//! pen, and every mode of the controller but the one the machine uses.

use crate::snapshot::{Reader, Writer};
use std::sync::{Arc, Mutex};

/// The control register, loaded from the accumulator by 6126.
pub mod control {
    /// Hardware erase, from the cursor on, at the next retrace: to the end
    /// of the line, or of the screen. The specification asks for the screen
    /// with both bits; DEC's terminal program does with the second alone.
    pub const ERASE_LINE: u16 = 0o4000;
    pub const ERASE_SCREEN: u16 = 0o2000;
    pub const BLANK: u16 = 0o100;
    /// The machine's serial ports loop back, for the self test.
    pub const LOOPBACK: u16 = 0o20;
    /// Bit 0 of a character is a ninth bit of its code and not blink.
    pub const EXTENDED: u16 = 0o10;
    /// Codes with the ninth bit are the user's characters.
    pub const USER_SET: u16 = 0o4;
    pub const UNDERLINE_CURSOR: u16 = 0o2;
    /// Black on white.
    pub const REVERSE: u16 = 0o1;
}

/// A character's attributes, in its word in the display buffer.
pub mod attr {
    /// Or the ninth bit of the code, in the extended mode.
    pub const BLINK: u16 = 0o4000;
    pub const UNDERLINE: u16 = 0o2000;
    pub const BOLD: u16 = 0o1000;
    pub const REVERSE: u16 = 0o400;
}

/// The controller's registers that mean something here, by number.
mod reg {
    /// Characters in a row, less one.
    pub const COLUMNS: usize = 0x01;
    /// Data rows, less one.
    pub const ROWS: usize = 0x07;
    /// The row table's address, and above its six high bits the mode.
    pub const TABLE_LOW: usize = 0x0c;
    pub const TABLE_HIGH: usize = 0x0d;
    /// Writing either of these is the command.
    pub const START: usize = 0x15;
    pub const RESET: usize = 0x16;
    pub const CURSOR_ROW: usize = 0x18;
    pub const CURSOR_COLUMN: usize = 0x19;
    pub const INTERRUPTS: usize = 0x1a;
    /// Read only.
    pub const STATUS: usize = 0x3a;
}

/// The retrace's bit in the interrupt enables and the status.
const RETRACE: u8 = 0x40;
/// Any interrupt at all, in the status.
const PENDING: u8 = 0x80;

const REGISTERS: usize = 0x40;
pub const FRAMES_PER_SEC: u64 = 60;
/// The rows of characters fetched in a frame: the screen's, and two unseen
/// in the retrace that refresh the memory.
const FETCHES: u32 = 26;
/// The part of a row's time, 640 us, that its fetch has the memory for: 64.
const FETCH: u32 = 10;
/// The user's characters: 128 of sixteen lines.
const USER_BYTES: usize = 128 * 16;
/// Half the cursor's blink, 130 ms in the specification.
const CURSOR_FRAMES: u32 = 8;
/// Half a blinking character's, which it does not give.
const BLINK_FRAMES: u32 = 32;

/// How a row's characters are drawn: the table's two attribute bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowSize {
    #[default]
    Normal,
    Wide,
    /// Double width, and the top or bottom half of double height.
    Top,
    Bottom,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub size: RowSize,
    pub cells: Vec<u16>,
}

/// What the screen shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub columns: usize,
    /// None at all with the screen blank.
    pub rows: Vec<Row>,
    pub control: u16,
    /// Row and column, while it is lit.
    pub cursor: Option<(usize, usize)>,
    /// Blinking characters are at their dimmer half.
    pub dim: bool,
    /// The user's characters, sixteen lines each.
    pub user: Vec<u8>,
}

/// The screen as the machine and its window share it.
#[derive(Clone, Default)]
pub struct Screen(Arc<Mutex<(Frame, bool)>>);

impl Screen {
    fn publish(&self, frame: Frame) {
        let mut shared = self.0.lock().unwrap();
        if shared.0 != frame {
            *shared = (frame, true);
        }
    }

    /// The frame, if it has changed since it was last taken.
    pub fn take(&self) -> Option<Frame> {
        let mut shared = self.0.lock().unwrap();
        std::mem::take(&mut shared.1).then(|| shared.0.clone())
    }

    pub fn frame(&self) -> Frame {
        self.0.lock().unwrap().0.clone()
    }
}

pub struct Video {
    /// The register 6122 selected, and what it said of the cursor.
    select: u16,
    registers: [u8; REGISTERS],
    /// The chip has been started since its reset.
    started: bool,
    control: u16,
    /// The retrace has interrupted and the status has not been read: the
    /// chip's request is up, and another retrace is no news.
    pending: bool,
    /// Cycles to the retrace.
    until_retrace: u32,
    frame_cycles: u32,
    /// Cycles of memory taken since the processor last asked.
    taken: u32,
    frames: u32,
    /// The cursor held on or off after a move, for this many frames.
    held: (bool, u32),
    /// Where the next 6123 with an even data field writes.
    user_line: usize,
    user: Vec<u8>,
    screen: Screen,
}

impl Video {
    pub fn new(hz: u64) -> Self {
        let frame_cycles = (hz / FRAMES_PER_SEC) as u32;
        Video {
            select: 0,
            registers: [0; REGISTERS],
            started: false,
            control: 0,
            pending: false,
            until_retrace: frame_cycles,
            frame_cycles,
            taken: 0,
            frames: 0,
            held: (false, 0),
            user_line: 0,
            user: vec![0; USER_BYTES],
            screen: Screen::default(),
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen.clone()
    }

    pub fn set_pacing_hz(&mut self, hz: u64) {
        self.frame_cycles = (hz / FRAMES_PER_SEC) as u32;
        self.until_retrace = self.until_retrace.min(self.frame_cycles);
    }

    pub fn loopback(&self) -> bool {
        self.control & control::LOOPBACK != 0
    }

    /// 6122 to 6124, 6126 and 6127, `odd` being the data field's low bit.
    /// None of them clears the accumulator.
    pub fn iot(&mut self, function: u16, ac: u16, odd: bool) -> u16 {
        match function {
            2 => self.select = ac,
            3 if odd => {
                let line = ((ac & 0o17) as u8).reverse_bits() >> 4;
                self.user_line = (ac & 0o3760) as usize | line as usize;
            }
            3 => self.user[self.user_line] = ac as u8,
            4 => self.write(ac as u8),
            6 => self.control = ac,
            7 => return ac & 0o7400 | self.read() as u16,
            _ => {}
        }
        ac
    }

    fn write(&mut self, value: u8) {
        match self.select as usize & (REGISTERS - 1) {
            reg::START => self.started = true,
            reg::RESET => {
                self.registers = [0; REGISTERS];
                (self.started, self.pending) = (false, false);
            }
            r => self.registers[r] = value,
        }
        match self.select >> 10 {
            0b10 => self.held = (false, CURSOR_FRAMES),
            0b01 => self.held = (true, CURSOR_FRAMES),
            _ => {}
        }
    }

    fn read(&mut self) -> u8 {
        match self.select as usize & (REGISTERS - 1) {
            reg::STATUS if std::mem::take(&mut self.pending) => PENDING | RETRACE,
            reg::STATUS => 0,
            r => self.registers[r],
        }
    }

    /// Take the memory for each row whose turn comes in these cycles.
    fn fetch_rows(&mut self, cycles: u32) {
        let row = (self.frame_cycles / FETCHES).max(1);
        let left = |until: u32| until.div_ceil(row).min(FETCHES);
        let rows = left(self.until_retrace) - left(self.until_retrace.saturating_sub(cycles));
        if self.started {
            self.taken += rows * (row / FETCH);
        }
    }

    /// See `Bus::take_dma_cycles`.
    pub fn take_dma_cycles(&mut self) -> u32 {
        std::mem::take(&mut self.taken)
    }

    /// Time passing. `panel` is panel memory, which the screen is read out
    /// of and erased in; true when the retrace interrupts.
    pub fn poll(&mut self, cycles: u32, panel: &mut [u16]) -> bool {
        self.fetch_rows(cycles);
        if self.until_retrace > cycles {
            self.until_retrace -= cycles;
            return false;
        }
        self.until_retrace = (self.until_retrace + self.frame_cycles).saturating_sub(cycles).max(1);
        self.frames = self.frames.wrapping_add(1);
        self.held.1 = self.held.1.saturating_sub(1);
        if !self.started {
            return false;
        }
        if self.control & (control::ERASE_LINE | control::ERASE_SCREEN) != 0 {
            self.erase(panel);
        }
        self.screen.publish(self.frame(panel));
        let interrupts = self.registers[reg::INTERRUPTS] & RETRACE != 0 && !self.pending;
        self.pending |= interrupts;
        interrupts
    }

    /// Where row `n`'s characters are, and how they are drawn. Addresses
    /// are fourteen bits: panel fields 0 to 3.
    fn row(&self, n: usize, panel: &[u16]) -> (usize, RowSize) {
        let high = self.registers[reg::TABLE_HIGH] as usize & 0x3f;
        let entry = (high << 8 | self.registers[reg::TABLE_LOW] as usize) + 2 * n;
        let (low, high) = (panel[entry & 0x3fff] as usize & 0xff, panel[(entry + 1) & 0x3fff] as usize & 0xff);
        let size = match high >> 6 {
            0 => RowSize::Normal,
            1 => RowSize::Wide,
            2 => RowSize::Top,
            _ => RowSize::Bottom,
        };
        ((high & 0x3f) << 8 | low, size)
    }

    fn dimensions(&self) -> (usize, usize) {
        (self.registers[reg::ROWS] as usize + 1, self.registers[reg::COLUMNS] as usize + 1)
    }

    fn cursor(&self) -> (usize, usize) {
        (self.registers[reg::CURSOR_ROW] as usize, self.registers[reg::CURSOR_COLUMN] as usize)
    }

    fn erase(&self, panel: &mut [u16]) {
        let (rows, columns) = self.dimensions();
        let (row, column) = self.cursor();
        let last = if self.control & control::ERASE_SCREEN != 0 { rows } else { (row + 1).min(rows) };
        for n in row..last {
            let (at, _) = self.row(n, panel);
            for c in if n == row { column } else { 0 }..columns {
                panel[(at + c) & 0x3fff] = 0;
            }
        }
    }

    fn frame(&self, panel: &[u16]) -> Frame {
        let (rows, columns) = self.dimensions();
        let rows = if self.control & control::BLANK != 0 { 0 } else { rows };
        let lit = match self.held {
            (on, 1..) => on,
            _ => (self.frames / CURSOR_FRAMES).is_multiple_of(2),
        };
        let rows: Vec<Row> = (0..rows)
            .map(|n| {
                let (at, size) = self.row(n, panel);
                Row { size, cells: (0..columns).map(|c| panel[(at + c) & 0x3fff]).collect() }
            })
            .collect();
        let blinks = self.control & control::EXTENDED == 0 && rows.iter().any(|r| r.cells.iter().any(|c| c & attr::BLINK != 0));
        Frame {
            columns,
            cursor: (lit && !rows.is_empty()).then(|| self.cursor()),
            rows,
            control: self.control,
            dim: blinks && !(self.frames / BLINK_FRAMES).is_multiple_of(2),
            user: self.user.clone(),
        }
    }

    pub fn save(&self, w: &mut Writer) {
        let Video {
            select,
            registers,
            started,
            control,
            pending,
            until_retrace,
            frame_cycles: _the_clocks,
            frames,
            held,
            user_line,
            user,
            taken: _asked_for_by_every_instructions_end,
            screen: _drawn_again_at_the_next_retrace,
        } = self;
        w.u16(*select);
        w.bytes(registers);
        w.bool(*started);
        w.u16(*control);
        w.bool(*pending);
        w.u32(*until_retrace);
        w.u32(*frames);
        w.bool(held.0);
        w.u32(held.1);
        w.u16(*user_line as u16);
        w.bytes(user);
    }

    pub fn load(&mut self, r: &mut Reader) -> Result<(), String> {
        self.select = r.u16()?;
        r.bytes_into(&mut self.registers)?;
        self.started = r.bool()?;
        self.control = r.u16()?;
        self.pending = r.bool()?;
        self.until_retrace = r.u32()?.clamp(1, self.frame_cycles);
        self.frames = r.u32()?;
        self.held = (r.bool()?, r.u32()?);
        self.user_line = r.u16()? as usize % USER_BYTES;
        r.bytes_into(&mut self.user)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ: u64 = 6000;
    const FRAME: u32 = 100;

    fn load(v: &mut Video, register: u16, value: u16) {
        v.iot(2, register, false);
        v.iot(4, value, false);
    }

    /// A controller as the boot rom programs it, with a row table at 13660
    /// that has the rows at 20205 up, 400 words apart.
    fn started() -> (Video, Vec<u16>) {
        let mut v = Video::new(HZ);
        let mut panel = vec![0; 0o100000];
        for n in 0..24 {
            panel[0o13660 + 2 * n] = 0o205;
            panel[0o13661 + 2 * n] = 0o41 + n as u16;
        }
        for (register, value) in [(0o26, 0), (1, 79), (7, 23), (0o14, 0o260), (0o15, 0o227), (0o32, 0o100), (0o25, 0)] {
            load(&mut v, register, value);
        }
        (v, panel)
    }

    fn at(row: usize, column: usize) -> usize {
        0o20605 + row * 0o400 + column
    }

    #[test]
    fn a_frame_is_read_through_the_row_table() {
        let (mut v, mut panel) = started();
        panel[at(0, 0)] = 0o101;
        panel[at(23, 79)] = 0o1132;
        panel[0o13661 + 2 * 5] |= 0o100;
        panel[0o13661 + 2 * 6] |= 0o200;
        panel[0o13661 + 2 * 7] |= 0o300;
        v.poll(FRAME, &mut panel);
        let f = v.screen().take().unwrap();
        assert_eq!((f.columns, f.rows.len()), (80, 24));
        assert_eq!((f.rows[0].cells[0], f.rows[23].cells[79]), (0o101, 0o1132));
        let sizes = [4, 5, 6, 7].map(|n| f.rows[n].size);
        assert_eq!(sizes, [RowSize::Normal, RowSize::Wide, RowSize::Top, RowSize::Bottom]);
        v.iot(6, control::BLANK, false);
        v.poll(FRAME, &mut panel);
        assert!(v.screen().take().unwrap().rows.is_empty(), "blank");
    }

    /// A tenth of the time, a row at a time, and none before the start.
    #[test]
    fn a_row_is_fetched_every_640_microseconds() {
        const HZ: u32 = 10_000_000;
        let (mut v, mut panel) = started();
        v.set_pacing_hz(HZ as u64);
        let taken: Vec<u32> = (0..HZ / 100).map(|_| {
            v.poll(100, &mut panel);
            v.take_dma_cycles()
        }).filter(|t| *t != 0).collect();
        assert!(taken.iter().all(|t| (630..=650).contains(t)), "64 us");
        assert!((60 * 26 - 2..=60 * 26 + 2).contains(&taken.len()), "{}", taken.len());
        let mut v = Video::new(HZ as u64);
        v.poll(HZ, &mut panel);
        assert_eq!(v.take_dma_cycles(), 0);
    }

    /// The chip asks once, until its status is read.
    #[test]
    fn the_retrace_interrupts_until_the_status_is_read() {
        let (mut v, mut panel) = started();
        assert!(!v.poll(FRAME - 1, &mut panel));
        assert!(v.poll(1, &mut panel));
        assert!(!v.poll(FRAME, &mut panel), "it is still asking");
        v.iot(2, 0o72, false);
        assert_eq!(v.iot(7, 0, false), 0o300);
        assert_eq!(v.iot(7, 0, false), 0);
        assert!(v.poll(FRAME, &mut panel));
        v.iot(7, 0, false);
        load(&mut v, 0o32, 0);
        assert!(!v.poll(FRAME, &mut panel), "not enabled");
    }

    #[test]
    fn nothing_happens_before_the_start_or_after_a_reset() {
        let (mut v, mut panel) = started();
        load(&mut v, 0o26, 0);
        assert!(!v.poll(FRAME, &mut panel));
        assert!(v.screen().take().is_none());
    }

    #[test]
    fn erasing_goes_from_the_cursor_on() {
        let (mut v, mut panel) = started();
        let full = |panel: &mut Vec<u16>| panel[at(0, 0)..at(24, 0)].fill(0o101);
        load(&mut v, 0o30, 3);
        load(&mut v, 0o31, 10);
        full(&mut panel);
        v.iot(6, control::ERASE_LINE, false);
        v.poll(FRAME, &mut panel);
        assert_eq!([(3, 9), (3, 10), (3, 79), (4, 0)].map(|(r, c)| panel[at(r, c)]), [0o101, 0, 0, 0o101]);
        for screen in [control::ERASE_LINE | control::ERASE_SCREEN, control::ERASE_SCREEN] {
            full(&mut panel);
            v.iot(6, screen, false);
            v.poll(FRAME, &mut panel);
            assert_eq!([(3, 9), (3, 10), (4, 0), (23, 79)].map(|(r, c)| panel[at(r, c)]), [0o101, 0, 0, 0]);
            assert_eq!(panel[at(3, 80)], 0o101, "what is past the row is not its");
        }
    }

    /// 6122's bits 0 and 1 hold it off or on for half its blink after the
    /// register is written, wherever in the blink it was.
    #[test]
    fn a_moved_cursor_is_held_on_or_off() {
        let (mut v, mut panel) = started();
        let lit = |v: &mut Video, panel: &mut Vec<u16>| {
            v.poll(FRAME, panel);
            v.screen().frame().cursor
        };
        load(&mut v, 0o31, 7);
        let blink: Vec<bool> = (0..32).map(|_| lit(&mut v, &mut panel).is_some()).collect();
        assert_eq!(blink.iter().filter(|b| **b).count(), 16);
        for (bit, on) in [(0o4000, false), (0o2000, true)] {
            load(&mut v, 0o31 | bit, 9);
            for _ in 0..CURSOR_FRAMES - 1 {
                assert_eq!(lit(&mut v, &mut panel), on.then_some((0, 9)));
            }
        }
    }

    /// The address with an odd data field and the dots with an even one, the
    /// line's bits from the other end.
    #[test]
    fn a_users_character_is_loaded_by_the_line() {
        let (mut v, mut panel) = started();
        for (line, reversed) in [(1, 0o10), (2, 0o4), (9, 0o11)] {
            v.iot(3, 0o101 << 4 | reversed, true);
            v.iot(3, 0o200 + line, false);
        }
        v.poll(FRAME, &mut panel);
        let user = v.screen().frame().user;
        assert_eq!([1, 2, 9].map(|line| user[0o101 * 16 + line]), [0o201, 0o202, 0o211]);
    }

    #[test]
    fn the_state_is_saved() {
        let (mut v, mut panel) = started();
        v.iot(3, 0o1011, true);
        v.iot(3, 0o252, false);
        v.iot(6, control::EXTENDED, false);
        v.poll(FRAME + 30, &mut panel);
        let mut w = Writer::new();
        v.save(&mut w);
        let saved = w.into_bytes();
        let mut other = Video::new(HZ);
        other.load(&mut Reader::new(&saved)).unwrap();
        let mut w = Writer::new();
        other.save(&mut w);
        assert_eq!(w.into_bytes(), saved);
        other.poll(FRAME, &mut panel);
        v.poll(FRAME, &mut panel);
        assert_eq!(other.screen().frame(), v.screen().frame());
    }
}
