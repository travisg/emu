// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The 703's high speed paper tape reader and punch, their tapes running
//! upward past the head: the reader's on the left, the frame it read last
//! on the head line near the top and the tape still to come below it; the
//! punch's on the right, the frame it punched last on the head line near
//! the bottom, the punched tape above it and blank tape below. The value of
//! the frame on the head line is beside it in hex.
//!
//! The tape is one-inch eight-level tape drawn to scale, a tenth of an inch
//! a frame: eight data holes and the smaller feed hole between tracks 3 and
//! 4, at a tenth of an inch across. Track 1 is bit 0 and on the right, so a
//! frame reads as its byte does, high bit on the left. The colors, the
//! housing and the lettering are invented; no Raytheon document shows the
//! devices.
//!
//! The strip moves a whole frame at a time, as the devices report frames,
//! from what they publish in [`TapeDeckState`]. [`TapeView`] draws on any
//! [`Surface`]; [`TapeWindow`] is its SDL window, one window of
//! [`super::windows`]'s frontend.
//!
//! The window is the operator's hands at the devices, as the Kaypro's
//! drive doors are at its drives: clicking the reader's column opens the
//! platform's file chooser and threads the tape picked, its first frame
//! ahead of the head, whatever the reader held; clicking the punch's opens
//! a save dialog and tears off what has been punched into that file, which
//! must be a new one. Both go to the machine over the run loop's control
//! channel as [`super::TapeCommand`]s -- the debug port's `tape 0` and
//! `savetape` -- and what came of them is told on the terminal.

use super::lamps;
use super::surface::{Color, Surface};
use super::{TapeDeckSnapshot, TapeDeckState};

/// A tenth of an inch: a frame, and a track across.
const PITCH: i32 = 12;
const TAPE_W: i32 = 10 * PITCH;
/// 0.072 inch and 0.046 inch holes, near enough.
const HOLE_R: i32 = 4;
const FEED_R: i32 = 2;

/// Each device's column.
const COL_W: i32 = 200;
const HEADER_H: i32 = 44;
const ROWS: i32 = 48;
const AREA_H: i32 = ROWS * PITCH;
const FOOTER_H: i32 = 36;

/// The head's row, counted from the top of the tape area.
const READER_HEAD_ROW: i32 = 6;
const PUNCH_HEAD_ROW: i32 = ROWS - 7;

const HOUSING: Color = Color::RGB(0x3a, 0x3d, 0x42);
/// The bed under the tape, which a hole shows.
const BED: Color = Color::RGB(0x1e, 0x20, 0x23);
const TAPE: Color = Color::RGB(0xe9, 0xd8, 0xa6);
const HEAD_BLOCK: Color = Color::RGB(0x8a, 0x8e, 0x94);
const HEAD_LINE: Color = Color::RGBA(0xe0, 0x30, 0x24, 0xd0);
const LEGEND: Color = Color::RGB(0xd8, 0xd8, 0xd0);
const HINT: Color = Color::RGB(0x90, 0x94, 0x98);
const LAMP_ON: Color = Color::RGB(0xff, 0xd0, 0x60);
const LAMP_OFF: Color = Color::RGB(0x55, 0x50, 0x44);

/// The left edge of a column's tape.
fn tape_left(col: i32) -> i32 {
    col * COL_W + (COL_W - TAPE_W) / 2
}

/// The center of a track across the tape: 1-8 a data track, 0 the feed
/// hole, which lies between 3 and 4.
fn track_x(col: i32, track: u32) -> i32 {
    // positions left to right: 8 7 6 5 4 feed 3 2 1
    let slot = match track {
        0 => 5,
        4..=8 => 8 - track as i32,
        _ => 9 - track as i32,
    };
    tape_left(col) + PITCH + slot * PITCH
}

/// The center of the row frame `i` is on, with frame `head` on row
/// `head_row`.
fn row_y(head_row: i32, head: i64, i: i64) -> i64 {
    (HEADER_H + head_row * PITCH + PITCH / 2) as i64 + (i - head) * PITCH as i64
}

/// One device's strip: frames `first..first + frames.len()` punched as
/// given, with frame `head` on the head line, and the paper from frame
/// `paper_top` to `paper_end` (exclusive; `None` runs off the bottom).
struct Strip<'a> {
    col: i32,
    head_row: i32,
    head: i64,
    first: i64,
    frames: &'a [u8],
    paper_top: i64,
    paper_end: Option<i64>,
}

fn draw_strip(s: &mut dyn Surface, st: &Strip) {
    let area_bottom = (HEADER_H + AREA_H) as i64;
    let top = (row_y(st.head_row, st.head, st.paper_top) - (PITCH / 2) as i64).max(HEADER_H as i64 - 1);
    let bottom = match st.paper_end {
        Some(end) => row_y(st.head_row, st.head, end) - (PITCH / 2) as i64,
        None => area_bottom,
    }
    .min(area_bottom + 1);
    if bottom > top {
        s.fill_rect(tape_left(st.col), top as i32, TAPE_W as u32, (bottom - top) as u32, TAPE);
    }
    // only the rows the area shows, and one either side
    let lo = (st.head - st.head_row as i64 - 1).max(st.first);
    let hi = (st.head + (ROWS - st.head_row) as i64 + 1).min(st.first + st.frames.len() as i64);
    for i in lo..hi {
        let y = row_y(st.head_row, st.head, i) as i32;
        let frame = st.frames[(i - st.first) as usize];
        lamps::circle(s, track_x(st.col, 0), y, FEED_R, BED);
        for track in 1..=8 {
            if frame >> (track - 1) & 1 != 0 {
                lamps::circle(s, track_x(st.col, track), y, HOLE_R, BED);
            }
        }
    }
    // the head: blocks either side of the tape, and its line across
    let y = row_y(st.head_row, st.head, st.head) as i32;
    let left = tape_left(st.col);
    s.fill_rect(left - 10, y - PITCH / 2, 8, PITCH as u32, HEAD_BLOCK);
    s.fill_rect(left + TAPE_W + 2, y - PITCH / 2, 8, PITCH as u32, HEAD_BLOCK);
    s.fill_rect(left - 10, y - 1, (TAPE_W + 20) as u32, 2, HEAD_LINE);
    if st.head >= st.first && st.head < st.first + st.frames.len() as i64 {
        let frame = st.frames[(st.head - st.first) as usize];
        lamps::text(s, left + TAPE_W + 14, y - 7, 2, &format!("{frame:02X}"), LEGEND);
    }
}

/// A column's name, lamp and what a click does above it, its count below.
fn legends(s: &mut dyn Surface, col: i32, name: &str, lamp: &str, lit: bool, click: &str, count: &str) {
    let x = col * COL_W;
    s.fill_rect(x, 0, COL_W as u32, HEADER_H as u32, HOUSING);
    s.fill_rect(x, HEADER_H + AREA_H, COL_W as u32, FOOTER_H as u32, HOUSING);
    lamps::text(s, x + 14, 8, 2, name, LEGEND);
    lamps::circle(s, x + 20, 32, 4, if lit { LAMP_ON } else { LAMP_OFF });
    lamps::text(s, x + 30, 29, 1, lamp, LEGEND);
    lamps::text(s, x + COL_W - 14 - lamps::text_width(1, click), 29, 1, click, HINT);
    lamps::text_centered(s, x + COL_W / 2, HEADER_H + AREA_H + 11, 2, count, LEGEND);
}

/// Both tapes as `snap` has them.
fn draw(s: &mut dyn Surface, snap: &TapeDeckSnapshot) {
    s.clear(HOUSING);
    s.fill_rect(0, HEADER_H, (2 * COL_W) as u32, AREA_H as u32, BED);

    let tape = &snap.reader_tape[..];
    if !tape.is_empty() {
        // the last frame read is on the head line, before any the leader
        // ahead of frame 0
        draw_strip(
            s,
            &Strip {
                col: 0,
                head_row: READER_HEAD_ROW,
                head: snap.reader_pos as i64 - 1,
                first: 0,
                frames: tape,
                paper_top: 0,
                paper_end: Some(tape.len() as i64),
            },
        );
    }
    let count = snap.punch_count as i64;
    let first = count - snap.punch_tail.len() as i64;
    draw_strip(
        s,
        &Strip {
            col: 1,
            head_row: PUNCH_HEAD_ROW,
            head: count - 1,
            first,
            frames: &snap.punch_tail,
            // blank tape out of the punch before anything is punched
            paper_top: first.min(count - 1),
            paper_end: None,
        },
    );

    let reader_count =
        if tape.is_empty() { "NO TAPE".to_string() } else { format!("{} OF {}", snap.reader_pos, tape.len()) };
    legends(s, 0, "READER", "RUN", snap.reader_running, "CLICK TO THREAD", &reader_count);
    legends(s, 1, "PUNCH", "MOTOR", snap.punch_motor, "CLICK TO TEAR OFF", &snap.punch_count.to_string());
}

/// The device whose column a click lands in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TapeDevice {
    Reader,
    Punch,
}

pub struct TapeView {
    deck: TapeDeckState,
    /// The `changes` last drawn.
    drawn: Option<u64>,
}

impl TapeView {
    pub const WIDTH: u32 = (2 * COL_W) as u32;
    pub const HEIGHT: u32 = (HEADER_H + AREA_H + FOOTER_H) as u32;

    pub fn new(deck: TapeDeckState) -> Self {
        TapeView { deck, drawn: None }
    }

    /// A tape has moved since the last render.
    pub fn needs_redraw(&self) -> bool {
        self.drawn != Some(self.deck.changes())
    }

    /// Draw it again whatever has changed: the window was uncovered.
    pub fn invalidate(&mut self) {
        self.drawn = None;
    }

    pub fn render(&mut self, s: &mut dyn Surface) {
        let snap = self.deck.snapshot();
        self.drawn = Some(snap.changes);
        draw(s, &snap);
    }

    /// The device a click at (x, y) is for.
    pub fn device_at(&self, x: i32, y: i32) -> Option<TapeDevice> {
        if !(0..Self::HEIGHT as i32).contains(&y) {
            return None;
        }
        match x {
            x if (0..COL_W).contains(&x) => Some(TapeDevice::Reader),
            x if (COL_W..2 * COL_W).contains(&x) => Some(TapeDevice::Punch),
            _ => None,
        }
    }

    pub fn deck(&self) -> &TapeDeckState {
        &self.deck
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod window {
    use super::{TapeDevice, TapeView};
    use crate::console::sdl::{choose_file, choose_new_file};
    use crate::console::{TapeCommand, TapeControl, TapeDisplay};
    use sdl2::render::Canvas;
    use sdl2::video::{Window, WindowPos};
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver, TryRecvError};

    pub(crate) struct TapeWindow {
        id: u32,
        view: TapeView,
        canvas: Canvas<Window>,
        control: TapeControl,
        /// A chooser up for a device, and where its answer arrives. One at
        /// a time: clicks are ignored while it is up.
        chooser: Option<(TapeDevice, Receiver<Option<PathBuf>>)>,
    }

    impl TapeWindow {
        pub(crate) fn new(video: &sdl2::VideoSubsystem, title: &str, display: TapeDisplay) -> Result<Self, String> {
            let mut window = video
                .window(&format!("{title} Paper Tape"), TapeView::WIDTH, TapeView::HEIGHT)
                .position_centered()
                .build()
                .map_err(|e| e.to_string())?;
            // left of the panel and the paper, which are centered
            let (x, y) = window.position();
            window.set_position(WindowPos::Positioned((x - 440).max(0)), WindowPos::Positioned(y));
            let mut canvas = window.into_canvas().accelerated().build().map_err(|e| e.to_string())?;
            // the head line draws with alpha
            canvas.set_blend_mode(sdl2::render::BlendMode::BLEND);
            Ok(TapeWindow {
                id: canvas.window().id(),
                view: TapeView::new(display.deck),
                canvas,
                control: display.control,
                chooser: None,
            })
        }

        /// The SDL window id the frontend routes events by.
        pub(crate) fn window_id(&self) -> u32 {
            self.id
        }

        pub(crate) fn invalidate(&mut self) {
            self.view.invalidate();
        }

        /// Take the chooser's answer if it has come, and draw the tapes if
        /// they have moved: once a frame.
        pub(crate) fn frame(&mut self) {
            self.poll_chooser();
            if self.view.needs_redraw() {
                self.view.render(&mut self.canvas);
                self.canvas.present();
            }
        }

        /// A click: the chooser goes up for the device under it.
        pub(crate) fn click(&mut self, x: i32, y: i32) {
            if self.chooser.is_some() {
                return;
            }
            let Some(device) = self.view.device_at(x, y) else {
                return;
            };
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let (tx, rx) = mpsc::channel();
            match device {
                TapeDevice::Reader => {
                    // start where the tapes live, if they are there
                    let start = ["roms/703/tapes", "roms/703"]
                        .iter()
                        .map(|d| cwd.join(d))
                        .find(|d| d.is_dir())
                        .unwrap_or(cwd);
                    std::thread::spawn(move || {
                        let _ = tx.send(choose_file("Thread a paper tape through the reader:", &start));
                    });
                }
                TapeDevice::Punch => {
                    if self.view.deck().snapshot().punch_count == 0 {
                        println!("tape: nothing punched to tear off");
                        return;
                    }
                    std::thread::spawn(move || {
                        let _ = tx.send(choose_new_file("Tear off the punched tape into:", &cwd, "punch.tape"));
                    });
                }
            }
            self.chooser = Some((device, rx));
        }

        fn poll_chooser(&mut self) {
            let Some((device, rx)) = &self.chooser else {
                return;
            };
            let picked = match rx.try_recv() {
                Ok(p) => p,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => None,
            };
            let device = *device;
            self.chooser = None;
            let Some(path) = picked else {
                return;
            };
            let cmd = match device {
                TapeDevice::Reader => match std::fs::read(&path) {
                    Ok(frames) => {
                        println!("tape: threaded '{}' through the reader ({} frames)", path.display(), frames.len());
                        TapeCommand::Thread { reader: 0, frames }
                    }
                    Err(e) => {
                        eprintln!("tape: {}: {e}", path.display());
                        return;
                    }
                },
                TapeDevice::Punch => TapeCommand::TearOff(path),
            };
            // Err only once the run loop is gone
            let _ = self.control.send(cmd);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use window::TapeWindow;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::surface::Framebuffer;
    use crate::console::PUNCH_TAIL;

    fn render(deck: &TapeDeckState) -> Framebuffer {
        let mut fb = Framebuffer::new(TapeView::WIDTH, TapeView::HEIGHT);
        TapeView::new(deck.clone()).render(&mut fb);
        fb
    }

    fn pixel(fb: &Framebuffer, x: i32, y: i64) -> Color {
        let o = (y as usize * fb.width as usize + x as usize) * 4;
        let p = &fb.pixels[o..o + 4];
        Color::RGB(p[0], p[1], p[2])
    }

    /// Whether frame `i`, with `head` on the head line, shows a hole in
    /// `track` (0 the feed hole).
    fn holed(fb: &Framebuffer, col: i32, head_row: i32, head: i64, i: i64, track: u32) -> bool {
        let c = pixel(fb, track_x(col, track), row_y(head_row, head, i) + 2);
        assert!(c == BED || c == TAPE, "track {track} of frame {i} is neither hole nor tape: {c:?}");
        c == BED
    }

    fn reader_tracks(fb: &Framebuffer, pos: i64, i: i64) -> u8 {
        (1..=8).fold(0, |b, t| b | (holed(fb, 0, READER_HEAD_ROW, pos - 1, i, t) as u8) << (t - 1))
    }

    #[test]
    fn a_frame_reads_as_its_byte_high_bit_on_the_left() {
        assert!((1..8).all(|t| track_x(0, t + 1) < track_x(0, t)), "track 1 is on the right");
        assert!(track_x(0, 4) < track_x(0, 0) && track_x(0, 0) < track_x(0, 3), "feed between 3 and 4");
        let deck = TapeDeckState::new();
        deck.mount_reader(&[0x85, 0x3c], 1, true);
        let fb = render(&deck);
        assert_eq!(reader_tracks(&fb, 1, 0), 0x85);
        assert_eq!(reader_tracks(&fb, 1, 1), 0x3c);
        assert!(holed(&fb, 0, READER_HEAD_ROW, 0, 0, 0), "every frame has its feed hole");
    }

    /// The last frame read is on the head line; reading one more moves the
    /// strip up one pitch.
    #[test]
    fn the_last_frame_read_is_on_the_head_line() {
        let deck = TapeDeckState::new();
        let tape = [0x11, 0x22, 0x44, 0x88];
        deck.mount_reader(&tape, 2, true);
        let head_y = row_y(READER_HEAD_ROW, 0, 0);
        let fb = render(&deck);
        assert_eq!(row_y(READER_HEAD_ROW, 1, 1), head_y);
        assert_eq!(reader_tracks(&fb, 2, 1), 0x22, "frame 1 on the head line");
        assert_eq!(reader_tracks(&fb, 2, 2), 0x44, "frame 2 a row below");
        deck.set_reader_pos(3);
        let fb = render(&deck);
        assert_eq!(row_y(READER_HEAD_ROW, 2, 2), head_y);
        assert_eq!(reader_tracks(&fb, 3, 2), 0x44, "frame 2 has come up to the head");
        assert_eq!(reader_tracks(&fb, 3, 1), 0x22, "frame 1 a row above it");
        let c = pixel(&fb, tape_left(0) + 3, head_y);
        assert!(c.r > 0xc0 && c.g < 0x80, "the head line crosses the tape: {c:?}");
    }

    #[test]
    fn nothing_past_the_end_of_the_tape() {
        let deck = TapeDeckState::new();
        deck.mount_reader(&[0xff], 0, false);
        let fb = render(&deck);
        assert_eq!(reader_tracks(&fb, 0, 0), 0xff, "frame 0 waits a row below the head");
        assert_eq!(pixel(&fb, tape_left(0) + 3, row_y(READER_HEAD_ROW, -1, 1)), BED, "no tape after the last frame");
        assert_eq!(pixel(&fb, tape_left(0) + 3, row_y(READER_HEAD_ROW, -1, -2)), BED, "none before the first");
    }

    #[test]
    fn the_last_frame_punched_is_on_the_head_line_with_blank_tape_below() {
        let deck = TapeDeckState::new();
        deck.set_punched(&[0x01, 0x80], true);
        deck.punch(0x5a);
        let fb = render(&deck);
        let tracks = |i| (1..=8).fold(0u8, |b, t| b | (holed(&fb, 1, PUNCH_HEAD_ROW, 2, i, t) as u8) << (t - 1));
        assert_eq!(tracks(2), 0x5a);
        assert_eq!(tracks(1), 0x80);
        assert_eq!(tracks(0), 0x01);
        assert!(!holed(&fb, 1, PUNCH_HEAD_ROW, 2, 3, 0), "blank tape below the head has no feed holes");
        assert_eq!(pixel(&fb, tape_left(1) + 3, row_y(PUNCH_HEAD_ROW, 2, -1)), BED, "torn off above frame 0");
    }

    #[test]
    fn the_punch_keeps_a_tail_and_counts_everything() {
        let deck = TapeDeckState::new();
        let tape: Vec<u8> = (0..PUNCH_TAIL + 10).map(|i| i as u8).collect();
        deck.set_punched(&tape, false);
        deck.punch(0xee);
        let snap = deck.snapshot();
        assert_eq!(snap.punch_count, tape.len() as u64 + 1);
        assert_eq!(snap.punch_tail.len(), PUNCH_TAIL);
        assert_eq!(snap.punch_tail.last(), Some(&0xee));
        assert_eq!(snap.punch_tail[0], tape[11]);
        render(&deck);
    }

    #[test]
    fn a_click_is_for_the_column_it_lands_in() {
        let view = TapeView::new(TapeDeckState::new());
        assert_eq!(view.device_at(0, 0), Some(TapeDevice::Reader));
        assert_eq!(view.device_at(COL_W - 1, 300), Some(TapeDevice::Reader));
        assert_eq!(view.device_at(COL_W, 300), Some(TapeDevice::Punch));
        assert_eq!(view.device_at(2 * COL_W - 1, TapeView::HEIGHT as i32 - 1), Some(TapeDevice::Punch));
        assert_eq!(view.device_at(2 * COL_W, 0), None);
        assert_eq!(view.device_at(10, -1), None);
    }

    #[test]
    fn a_view_redraws_only_when_a_tape_moves() {
        let deck = TapeDeckState::new();
        let mut view = TapeView::new(deck.clone());
        let mut fb = Framebuffer::new(TapeView::WIDTH, TapeView::HEIGHT);
        assert!(view.needs_redraw());
        view.render(&mut fb);
        assert!(!view.needs_redraw());
        deck.set_reader_running(false);
        assert!(!view.needs_redraw(), "no change, no redraw");
        deck.set_punch_motor(true);
        assert!(view.needs_redraw());
        view.render(&mut fb);
        view.invalidate();
        assert!(view.needs_redraw());
    }
}
