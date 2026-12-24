// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! A VT100 window: the console terminal of either Altair or the PDP-8.
//!
//! One window of [`super::windows`]'s frontend, showing the [`Screen`]
//! the machine's serial output feeds as [`ScreenView`] draws it, through
//! one texture the frame is copied into. The window can be resized, the
//! picture scaled to it.
//!
//! The keyboard is the VT100's: printable characters as typed, lower case
//! and all (a VT100 has a CAPS LOCK key, and so does the host), or with
//! CAPS LOCK down for the PDP-8, whose software takes capitals; Return is
//! RETURN (CR, or CR LF in newline mode) and shift-Return the LINE FEED
//! key; Backspace is the DELETE key, which sits where a host's Backspace
//! does and sends DEL, the one erase every Altair guest takes (BASIC does
//! nothing with BS; CP/M takes both, echoing what DEL erases as for a
//! teletype) -- the VT100's own BACK SPACE key is ctrl-H here; Delete sends
//! DEL as well; Tab
//! and Escape are TAB and ESC; the arrows send the cursor keys' codes for
//! the mode the guest has set, and F1-F4 are PF1-PF4. Ctrl with a letter
//! or bracket is the control code, as in the other windows. The answers the
//! terminal makes to the guest's questions go back the way the keys do.

use super::sdl::control_code;
use super::surface::Framebuffer;
use super::vt100::Screen;
use super::vt100_view::ScreenView;
use sdl2::keyboard::{Keycode, Mod};
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::Canvas;
use sdl2::video::Window;
use std::sync::mpsc::Sender;
use std::time::Instant;

pub(crate) struct Vt100Window {
    id: u32,
    tx: Sender<u8>,
    view: ScreenView,
    canvas: Canvas<Window>,
    fb: Framebuffer,
    start: Instant,
    caps_lock: bool,
}

impl Vt100Window {
    pub(crate) fn new(
        video: &sdl2::VideoSubsystem,
        title: &str,
        screen: Screen,
        keys: Sender<u8>,
        caps_lock: bool,
    ) -> Result<Self, String> {
        let window = video
            .window(&format!("{title} VT100"), ScreenView::WIDTH, ScreenView::HEIGHT)
            .position_centered()
            .resizable()
            .build()
            .map_err(|e| e.to_string())?;
        let mut canvas = window.into_canvas().accelerated().build().map_err(|e| e.to_string())?;
        canvas.set_logical_size(ScreenView::WIDTH, ScreenView::HEIGHT).map_err(|e| e.to_string())?;
        Ok(Vt100Window {
            id: canvas.window().id(),
            tx: keys,
            view: ScreenView::new(screen),
            canvas,
            fb: Framebuffer::new(ScreenView::WIDTH, ScreenView::HEIGHT),
            start: Instant::now(),
            caps_lock,
        })
    }

    pub(crate) fn window_id(&self) -> u32 {
        self.id
    }

    /// The window was uncovered or resized: draw it again.
    pub(crate) fn invalidate(&mut self) {
        self.view.invalidate();
    }

    /// How many times the guest has rung the bell.
    pub(crate) fn bells(&self) -> u32 {
        self.view.screen().with(|t| t.bells())
    }

    /// Send the terminal's answers on, and redraw if anything changed.
    pub(crate) fn render_if_needed(&mut self) {
        for b in self.view.screen().take_replies() {
            let _ = self.tx.send(b);
        }
        self.view.tick(self.start.elapsed().as_millis() as u64);
        if self.view.take_redraw() {
            self.view.render(&mut self.fb);
            let creator = self.canvas.texture_creator();
            let Ok(mut tex) = creator.create_texture_static(PixelFormatEnum::RGBA32, ScreenView::WIDTH, ScreenView::HEIGHT)
            else {
                return;
            };
            let _ = tex.update(None, &self.fb.pixels, ScreenView::WIDTH as usize * 4);
            self.canvas.clear();
            let _ = self.canvas.copy(&tex, None, None);
            self.canvas.present();
        }
    }

    pub(crate) fn text_input(&mut self, text: &str) {
        for b in typed(text, self.caps_lock) {
            let _ = self.tx.send(b);
        }
    }

    /// A key pressed with this window focused. Ctrl-D is the frontend's
    /// business and never arrives here.
    pub(crate) fn key_down(&mut self, key: Keycode, keymod: Mod) {
        let bytes = self.view.screen().with(|t| vt100_keyboard_code(key, keymod, t));
        for b in bytes {
            let _ = self.tx.send(b);
        }
    }
}

/// What the character keys send: the printable ASCII of the text, its
/// letters capitals with CAPS LOCK down.
fn typed(text: &str, caps_lock: bool) -> Vec<u8> {
    text.chars()
        .filter(|c| (' '..='~').contains(c))
        .map(|c| if caps_lock { c.to_ascii_uppercase() } else { c } as u8)
        .collect()
}

/// The non-printing keys, for the terminal's modes; printables come from
/// SDL text input.
fn vt100_keyboard_code(key: Keycode, keymod: Mod, t: &super::vt100::Terminal) -> Vec<u8> {
    let shift = keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
    if keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD) {
        return control_code(key, shift).into_iter().collect();
    }
    match key {
        Keycode::Return | Keycode::KpEnter if shift => vec![0x0a],
        Keycode::Return | Keycode::KpEnter => t.return_key().to_vec(),
        Keycode::Backspace | Keycode::Delete => vec![0x7f],
        Keycode::Tab => vec![0x09],
        Keycode::Escape => vec![0x1b],
        Keycode::Up => t.cursor_key(b'A').to_vec(),
        Keycode::Down => t.cursor_key(b'B').to_vec(),
        Keycode::Right => t.cursor_key(b'C').to_vec(),
        Keycode::Left => t.cursor_key(b'D').to_vec(),
        Keycode::F1 => b"\x1bOP".to_vec(),
        Keycode::F2 => b"\x1bOQ".to_vec(),
        Keycode::F3 => b"\x1bOR".to_vec(),
        Keycode::F4 => b"\x1bOS".to_vec(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::vt100::Terminal;

    const NONE: Mod = Mod::empty();

    #[test]
    fn the_keys_a_vt100_has() {
        let t = Terminal::new();
        let k = |key, m| vt100_keyboard_code(key, m, &t);
        assert_eq!(k(Keycode::Return, NONE), b"\r");
        assert_eq!(k(Keycode::Return, Mod::LSHIFTMOD), b"\n", "LINE FEED");
        assert_eq!(k(Keycode::Backspace, NONE), b"\x7f", "the DELETE key");
        assert_eq!(k(Keycode::H, Mod::LCTRLMOD), b"\x08", "BACK SPACE");
        assert_eq!(k(Keycode::Tab, NONE), b"\t");
        assert_eq!(k(Keycode::Up, NONE), b"\x1b[A");
        assert_eq!(k(Keycode::F1, NONE), b"\x1bOP");
        assert!(k(Keycode::A, NONE).is_empty(), "printables ride text input");
    }

    #[test]
    fn caps_lock_is_letters_alone() {
        assert_eq!(typed("aZ1;é", false), b"aZ1;");
        assert_eq!(typed("aZ1;é", true), b"AZ1;");
    }

    #[test]
    fn the_cursor_keys_follow_the_guests_mode() {
        let mut t = Terminal::new();
        for &b in b"\x1b[?1h\x1b[20h" {
            t.feed(b);
        }
        assert_eq!(vt100_keyboard_code(Keycode::Left, NONE, &t), b"\x1bOD");
        assert_eq!(vt100_keyboard_code(Keycode::Return, NONE, &t), b"\r\n");
    }
}
