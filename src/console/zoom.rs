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
//! picture's coordinates. A picture with more dots across than the window has
//! coordinates, [`ZoomWindow::show`] fits to the display's own pixels.
//!
//! Cmd with + - 0 on macOS, left Alt elsewhere, zooms the window with the
//! focus in, out and back to its own size. The right Alt is AltGr, which
//! types characters on many keyboards.
//!
//! The size the keys leave a window at is kept in the user's
//! [`Settings`], as `zoom.NAME` in percent under the name of that kind of
//! window, and the next window of the kind opens at it.

use super::screenshot::Picture;
use super::surface::Framebuffer;
use crate::settings::Settings;
use sdl2::event::Event;
use sdl2::keyboard::{Keycode, Mod};
use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::rect::Rect;
use sdl2::render::{Canvas, ScaleMode, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::sync::mpsc::Sender;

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

/// The size a window opens at, from what the settings have for it: 100%
/// when that is nothing or no number, and never past the keys' own ends.
fn saved_percent(text: Option<&str>) -> u32 {
    let percent = text.and_then(|t| t.trim_end_matches('%').trim().parse().ok()).unwrap_or(100);
    percent.clamp(STEPS[0], STEPS[STEPS.len() - 1])
}

pub(crate) struct ZoomWindow {
    canvas: Canvas<Window>,
    /// The picture's own size.
    width: u32,
    height: u32,
    /// Where the zoom is kept between runs, and the name it is kept under.
    settings: Settings,
    key: String,
    /// Who wants the picture the next `draw` makes.
    photographers: Vec<Sender<Result<Picture, String>>>,
}

impl ZoomWindow {
    /// A centered window, `resizable` by its edges as well as the keys,
    /// at the size the user last left a window of this `kind`.
    pub(crate) fn new(
        video: &sdl2::VideoSubsystem,
        title: &str,
        kind: &str,
        size: (u32, u32),
        resizable: bool,
    ) -> Result<Self, String> {
        Self::with_settings(video, title, kind, size, resizable, Settings::user())
    }

    pub(crate) fn with_settings(
        video: &sdl2::VideoSubsystem,
        title: &str,
        kind: &str,
        (width, height): (u32, u32),
        resizable: bool,
        settings: Settings,
    ) -> Result<Self, String> {
        let key = format!("zoom.{kind}");
        let percent = saved_percent(settings.get(&key).as_deref());
        let mut builder = video.window(title, width * percent / 100, height * percent / 100);
        // the display's own pixels, so a small window keeps its detail
        builder.position_centered().allow_highdpi();
        if resizable {
            builder.resizable();
        }
        let window = builder.build().map_err(|e| e.to_string())?;
        let mut canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
        canvas.set_logical_size(width, height).map_err(|e| e.to_string())?;
        Ok(ZoomWindow { canvas, width, height, settings, key, photographers: Vec::new() })
    }

    /// The SDL window id the frontends route events by.
    pub(crate) fn id(&self) -> u32 {
        self.canvas.window().id()
    }

    pub(crate) fn canvas(&mut self) -> &mut Canvas<Window> {
        &mut self.canvas
    }

    /// Send the picture the next `draw` makes, at the window's own size.
    pub(crate) fn photograph(&mut self, to: Sender<Result<Picture, String>>) {
        self.photographers.push(to);
    }

    pub(crate) fn zoom(&mut self, zoom: Zoom) {
        let percent = (self.canvas.window().size().0 * 100 + self.width / 2) / self.width;
        let to = step(percent, zoom);
        if to != percent {
            let _ = self.canvas.window_mut().set_size(self.width * to / 100, self.height * to / 100);
        }
        // a size dragged to is not kept, only one the keys chose
        self.settings.set(&self.key, &to.to_string());
    }

    /// Draw the picture with `f`, in its own coordinates, and show it.
    pub(crate) fn draw(&mut self, f: impl FnOnce(&mut Canvas<Window>)) {
        let size = (self.width, self.height);
        let output = self.canvas.output_size().unwrap_or(size);
        let photographers = std::mem::take(&mut self.photographers);
        // what has been drawn, before it is presented and so undefined
        let send = |c: &Canvas<Window>| {
            let picture = c
                .output_size()
                .and_then(|(width, height)| Ok(Picture { width, height, rgb: c.read_pixels(None, PixelFormatEnum::RGB24)? }));
            for p in &photographers {
                let _ = p.send(picture.clone());
            }
        };
        let photographed = !photographers.is_empty();
        let creator = self.canvas.texture_creator();
        let picture = if (output == size && !photographed) || !self.canvas.render_target_supported() {
            None
        } else {
            creator.create_texture_target(None, size.0, size.1).ok()
        };
        let Some(mut picture) = picture else {
            f(&mut self.canvas);
            if photographed {
                send(&self.canvas);
            }
            self.canvas.present();
            return;
        };
        // whole multiples stay crisp
        let whole = output.0.is_multiple_of(size.0) && output.1.is_multiple_of(size.1);
        picture.set_scale_mode(if whole { ScaleMode::Nearest } else { ScaleMode::Linear });
        let _ = self.canvas.with_texture_canvas(&mut picture, |c| {
            f(c);
            if photographed {
                send(c);
            }
        });
        self.canvas.set_draw_color(Color::BLACK);
        self.canvas.clear();
        let _ = self.canvas.copy(&picture, None, None);
        self.canvas.present();
    }

    /// Show a picture already drawn, across the whole window: one of the
    /// window's own size, or as tall and with more dots across, which are
    /// all in a photograph of it.
    pub(crate) fn show(&mut self, picture: &Framebuffer) {
        self.show_with(picture, None);
    }

    /// The same for a picture that leaves the bottom of the window to
    /// another, which `under` draws as wide as it is asked to: the window's
    /// own width whatever the picture's, so that it is not squeezed.
    pub(crate) fn show_over(&mut self, picture: &Framebuffer, mut under: impl FnMut(u32) -> Framebuffer) {
        self.show_with(picture, Some(&mut under));
    }

    fn show_with(&mut self, picture: &Framebuffer, mut under: Option<&mut dyn FnMut(u32) -> Framebuffer>) {
        let mut whole = |photograph: &Framebuffer| {
            let copy = Framebuffer { pixels: photograph.pixels.clone(), ..*photograph };
            under.as_mut().map(|under| copy.above(&under(photograph.width)))
        };
        let Framebuffer { width, height, .. } = *picture;
        if width == self.width {
            let both = whole(picture);
            let creator = self.canvas.texture_creator();
            if let Some(tex) = texture(&creator, both.as_ref().unwrap_or(picture)) {
                self.draw(|c| drop(c.copy(&tex, None, None)));
            }
            return;
        }
        let photographers = std::mem::take(&mut self.photographers);
        if !photographers.is_empty() {
            let both = whole(picture);
            let Framebuffer { width, height, pixels } = both.as_ref().unwrap_or(picture);
            let rgb: Vec<u8> = pixels.as_chunks::<4>().0.iter().flat_map(|p| &p[..3]).copied().collect();
            for p in photographers {
                let _ = p.send(Ok(Picture { width: *width, height: *height, rgb: rgb.clone() }));
            }
        }
        let output = self.canvas.output_size().unwrap_or((self.width, self.height));
        let fitted = picture.scaled_across(shown_width((self.width, self.height), output));
        let strip = under.map(|under| under(self.width));
        self.canvas.set_draw_color(Color::BLACK);
        self.canvas.clear();
        let creator = self.canvas.texture_creator();
        let crisp = output.1.is_multiple_of(self.height);
        for (part, y) in [(Some(&fitted), 0), (strip.as_ref(), height)] {
            let Some((part, mut tex)) = part.and_then(|p| Some((p, texture(&creator, p)?))) else {
                continue;
            };
            tex.set_scale_mode(if crisp { ScaleMode::Nearest } else { ScaleMode::Linear });
            let _ = self.canvas.copy(&tex, None, Rect::new(0, y as i32, self.width, part.height));
        }
        self.canvas.present();
    }
}

fn texture<'a>(creator: &'a TextureCreator<WindowContext>, fb: &Framebuffer) -> Option<Texture<'a>> {
    let mut tex = creator.create_texture_static(PixelFormatEnum::RGBA32, fb.width, fb.height).ok()?;
    tex.update(None, &fb.pixels, fb.width as usize * 4).ok()?;
    Some(tex)
}

/// How many of the display's pixels a picture of `size` has across, as SDL's
/// logical size fits it into `output`.
fn shown_width(size: (u32, u32), output: (u32, u32)) -> u32 {
    let (w, h, across, down) = (size.0 as u64, size.1 as u64, output.0 as u64, output.1 as u64);
    (if across * h <= down * w { across } else { down * w / h }).max(1) as u32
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

/// The modifier that makes a key the emulator's own.
pub(crate) const HOST_MOD: Mod = if cfg!(target_os = "macos") { Mod::LGUIMOD.union(Mod::RGUIMOD) } else { Mod::LALTMOD };

fn zoom_key(key: Keycode, keymod: Mod) -> Option<Zoom> {
    if !keymod.intersects(HOST_MOD) || keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD) {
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
    fn a_saved_size_is_a_percentage_within_the_steps() {
        assert_eq!(saved_percent(None), 100);
        assert_eq!(saved_percent(Some("60")), 60);
        assert_eq!(saved_percent(Some("75 %")), 75, "between two steps, by hand");
        assert_eq!(saved_percent(Some("small")), 100);
        assert_eq!((saved_percent(Some("5")), saved_percent(Some("900"))), (50, 200));
    }

    #[test]
    fn a_picture_fits_the_window_whole() {
        assert_eq!(shown_width((848, 528), (1696, 1056)), 1696);
        assert_eq!(shown_width((848, 528), (1696, 2000)), 1696, "bars above and below");
        assert_eq!(shown_width((848, 528), (2000, 528)), 848, "bars at the sides");
        assert_eq!(shown_width((848, 528), (0, 0)), 1);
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
