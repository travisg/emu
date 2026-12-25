// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! An SDL window whose picture scales, and the keys that scale it.
//!
//! Every window draws at one fixed size, its own coordinates. A
//! [`ZoomWindow`] shows that picture at whatever size the window is:
//! drawn whole into a texture and the texture scaled, since scaling each
//! rectangle on its own would round the one-pixel lines and the lamp
//! lettering unevenly. SDL's logical size turns a click back into the
//! picture's coordinates.
//!
//! Cmd with + - 0 on macOS, left Alt elsewhere, zooms the window with the
//! focus in, out and back to its own size. The right Alt is AltGr, which
//! types characters on many keyboards.

use sdl2::event::Event;
use sdl2::keyboard::{Keycode, Mod};
use sdl2::pixels::Color;
use sdl2::render::{Canvas, ScaleMode};
use sdl2::video::Window;

/// The sizes the keys step through, in percent.
const STEPS: [u32; 11] = [50, 60, 70, 80, 90, 100, 110, 125, 150, 175, 200];

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Zoom {
    In,
    Out,
    Reset,
}

/// The step to go to from `percent`, which is between two of them when the
/// window was dragged to its size.
fn step(percent: u32, zoom: Zoom) -> u32 {
    match zoom {
        Zoom::In => STEPS.into_iter().find(|&s| s > percent).unwrap_or(percent),
        Zoom::Out => STEPS.into_iter().rev().find(|&s| s < percent).unwrap_or(percent),
        Zoom::Reset => 100,
    }
}

pub(crate) struct ZoomWindow {
    canvas: Canvas<Window>,
    /// The picture's own size.
    width: u32,
    height: u32,
}

impl ZoomWindow {
    /// A centered window, `resizable` by its edges as well as the keys.
    pub(crate) fn new(
        video: &sdl2::VideoSubsystem,
        title: &str,
        (width, height): (u32, u32),
        resizable: bool,
    ) -> Result<Self, String> {
        let mut builder = video.window(title, width, height);
        // the display's own pixels, so a small window keeps its detail
        builder.position_centered().allow_highdpi();
        if resizable {
            builder.resizable();
        }
        let window = builder.build().map_err(|e| e.to_string())?;
        let mut canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
        canvas.set_logical_size(width, height).map_err(|e| e.to_string())?;
        Ok(ZoomWindow { canvas, width, height })
    }

    /// The SDL window id the frontends route events by.
    pub(crate) fn id(&self) -> u32 {
        self.canvas.window().id()
    }

    pub(crate) fn canvas(&mut self) -> &mut Canvas<Window> {
        &mut self.canvas
    }

    pub(crate) fn zoom(&mut self, zoom: Zoom) {
        let percent = (self.canvas.window().size().0 * 100 + self.width / 2) / self.width;
        let to = step(percent, zoom);
        if to != percent {
            let _ = self.canvas.window_mut().set_size(self.width * to / 100, self.height * to / 100);
        }
    }

    /// Draw the picture with `f`, in its own coordinates, and show it.
    pub(crate) fn draw(&mut self, f: impl FnOnce(&mut Canvas<Window>)) {
        let size = (self.width, self.height);
        let output = self.canvas.output_size().unwrap_or(size);
        let creator = self.canvas.texture_creator();
        let picture = if output == size || !self.canvas.render_target_supported() {
            None
        } else {
            creator.create_texture_target(None, size.0, size.1).ok()
        };
        let Some(mut picture) = picture else {
            f(&mut self.canvas);
            self.canvas.present();
            return;
        };
        // whole multiples stay crisp
        let whole = output.0.is_multiple_of(size.0) && output.1.is_multiple_of(size.1);
        picture.set_scale_mode(if whole { ScaleMode::Nearest } else { ScaleMode::Linear });
        let _ = self.canvas.with_texture_canvas(&mut picture, f);
        self.canvas.set_draw_color(Color::BLACK);
        self.canvas.clear();
        let _ = self.canvas.copy(&picture, None, None);
        self.canvas.present();
    }
}

/// What [`ZoomKeys::filter`] makes of an event.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Filtered {
    /// Not a zoom key's.
    Pass,
    /// The text a zoom key typed, which the guest must not see.
    Drop,
    /// Zoom the window with this id.
    Zoom(u32, Zoom),
}

/// Picks the zoom keys out of the events ahead of the guest's keyboard.
#[derive(Default)]
pub(crate) struct ZoomKeys {
    /// The last key was a zoom key. Its text, on a host that sends any,
    /// comes between it and the next key event.
    zooming: bool,
}

impl ZoomKeys {
    pub(crate) fn filter(&mut self, event: &Event) -> Filtered {
        match event {
            Event::KeyDown { window_id, keycode, keymod, .. } => {
                let zoom = keycode.and_then(|k| zoom_key(k, *keymod));
                self.zooming = zoom.is_some();
                zoom.map_or(Filtered::Pass, |z| Filtered::Zoom(*window_id, z))
            }
            Event::KeyUp { .. } => {
                self.zooming = false;
                Filtered::Pass
            }
            Event::TextInput { .. } if self.zooming => Filtered::Drop,
            _ => Filtered::Pass,
        }
    }
}

const ZOOM_MOD: Mod = if cfg!(target_os = "macos") { Mod::LGUIMOD.union(Mod::RGUIMOD) } else { Mod::LALTMOD };

fn zoom_key(key: Keycode, keymod: Mod) -> Option<Zoom> {
    if !keymod.intersects(ZOOM_MOD) || keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD) {
        return None;
    }
    match key {
        // + is shifted = on a US keyboard and a key of its own on others
        Keycode::Equals | Keycode::Plus | Keycode::KpPlus => Some(Zoom::In),
        Keycode::Minus | Keycode::KpMinus => Some(Zoom::Out),
        Keycode::Num0 | Keycode::Kp0 => Some(Zoom::Reset),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: Mod = if cfg!(target_os = "macos") { Mod::LGUIMOD } else { Mod::LALTMOD };

    fn down(key: Keycode, keymod: Mod) -> Event {
        Event::KeyDown { timestamp: 0, window_id: 7, keycode: Some(key), scancode: None, keymod, repeat: false }
    }

    fn text(s: &str) -> Event {
        Event::TextInput { timestamp: 0, window_id: 7, text: s.to_string() }
    }

    #[test]
    fn the_steps_stop_at_the_ends_and_start_from_between() {
        assert_eq!(step(100, Zoom::Out), 90);
        assert_eq!(step(100, Zoom::In), 110);
        assert_eq!((step(95, Zoom::Out), step(95, Zoom::In)), (90, 100));
        assert_eq!((step(50, Zoom::Out), step(200, Zoom::In)), (50, 200));
        assert_eq!((step(30, Zoom::Out), step(260, Zoom::In)), (30, 260), "dragged past the ends");
        assert_eq!(step(70, Zoom::Reset), 100);
    }

    #[test]
    fn the_zoom_keys_need_their_modifier() {
        let mut keys = ZoomKeys::default();
        assert_eq!(keys.filter(&down(Keycode::Minus, HELD)), Filtered::Zoom(7, Zoom::Out));
        assert_eq!(keys.filter(&down(Keycode::Equals, HELD | Mod::LSHIFTMOD)), Filtered::Zoom(7, Zoom::In));
        assert_eq!(keys.filter(&down(Keycode::Num0, HELD | Mod::NUMMOD)), Filtered::Zoom(7, Zoom::Reset));
        assert_eq!(keys.filter(&down(Keycode::Minus, Mod::NOMOD)), Filtered::Pass);
        assert_eq!(keys.filter(&down(Keycode::Minus, Mod::RALTMOD)), Filtered::Pass, "AltGr types");
        assert_eq!(keys.filter(&down(Keycode::Minus, HELD | Mod::LCTRLMOD)), Filtered::Pass, "a control code");
        assert_eq!(keys.filter(&down(Keycode::A, HELD)), Filtered::Pass);
    }

    #[test]
    fn a_zoom_keys_text_stays_from_the_guest() {
        let mut keys = ZoomKeys::default();
        assert_eq!(keys.filter(&text("-")), Filtered::Pass);
        keys.filter(&down(Keycode::Minus, HELD));
        assert_eq!(keys.filter(&text("-")), Filtered::Drop);
        keys.filter(&down(Keycode::Minus, Mod::NOMOD));
        assert_eq!(keys.filter(&text("-")), Filtered::Pass);
    }
}
