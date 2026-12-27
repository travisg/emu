// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The DECmate II's window: its screen as [`DecmateView`] draws it, one of
//! [`super::windows`]'s frontend. It takes no keys, the machine having no
//! keyboard to give them to yet.

use super::decmate_view::DecmateView;
use super::zoom::ZoomWindow;
use sdl2::pixels::PixelFormatEnum;

pub(crate) struct DecmateWindow {
    view: DecmateView,
    win: ZoomWindow,
}

impl DecmateWindow {
    pub(crate) fn new(video: &sdl2::VideoSubsystem, title: &str, view: DecmateView) -> Result<Self, String> {
        let win = ZoomWindow::new(video, title, "decmate2", (DecmateView::WIDTH, DecmateView::HEIGHT), true)?;
        Ok(DecmateWindow { view, win })
    }

    pub(crate) fn window_id(&self) -> u32 {
        self.win.id()
    }

    pub(crate) fn win(&mut self) -> &mut ZoomWindow {
        &mut self.win
    }

    /// The window was uncovered or resized: draw it again.
    pub(crate) fn invalidate(&mut self) {
        self.view.invalidate();
    }

    pub(crate) fn render_if_needed(&mut self) {
        if !self.view.take_redraw() {
            return;
        }
        let fb = self.view.render();
        let creator = self.win.canvas().texture_creator();
        let Ok(mut tex) = creator.create_texture_static(PixelFormatEnum::RGBA32, fb.width, fb.height) else {
            return;
        };
        let _ = tex.update(None, &fb.pixels, fb.width as usize * 4);
        self.win.draw(|c| {
            let _ = c.copy(&tex, None, None);
        });
    }
}
