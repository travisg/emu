// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The frontend for a machine with windows of its own -- a front panel
//! (the 703's, the 8800's or the 680b's), the 703's teletypes and its
//! paper tapes, an Altair's VT100, or the DECmate II's screen -- behind one
//! SDL context.
//!
//! SDL allows one context and one event pump per process, so the windows
//! cannot each be a frontend the way the Kaypro's screen is: this frontend
//! owns the context, builds each window the [`Display`] carries, and
//! routes events to them by the `window_id` SDL stamps on every input
//! event. Closing any window shuts the whole machine down, as closing
//! the Kaypro's one window does, but for the picture of the DECmate's
//! keyboard, which comes and goes; every key in one is the machine's.
//!
//! Without a window for the console -- the 703's teletype, an Altair's
//! VT100 -- it stays on the terminal: the ordinary raw-mode
//! [`TerminalFrontend`] runs on a second thread, feeding the same
//! keystroke channel. With one, the window is the console and the terminal
//! thread runs in idle mode -- raw, silent, only the emulator's own
//! console behind Ctrl-] and the end of input still acted on -- so the
//! documented exit path holds whichever windows are up. The
//! 703's other teletypes' windows have keyboards of their own and change
//! nothing here. A VT100's bell, and the DECmate's, is the Kaypro window's
//! beeper.

use super::{Bell, ConsoleFrontend, Display};
use crate::console::decmate_window::DecmateWindow;
use crate::console::lk201_window::{toggles, KeyboardWindow};
use crate::console::panel680::PanelWindow680;
use crate::console::panel703::PanelWindow as PanelWindow703;
use crate::console::panel8800::PanelWindow8800;
use crate::console::panel8e::PanelWindow8e;
use crate::console::panel8i::PanelWindow8i;
use crate::console::terminal::TerminalFrontend;
use crate::console::sdl::Beeper;
use crate::console::screenshot;
use crate::console::tape_view::TapeWindow;
use crate::console::tty33::TtyWindow;
use crate::console::vt100_window::Vt100Window;
use crate::console::zoom::{Filtered, ZoomKeys, ZoomWindow};
use sdl2::event::{Event, WindowEvent};
use crate::dev::lk201::Lamps;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

/// Roughly 60 Hz. A panel has no dirty flag: its lamps change on every
/// instruction, so it redraws every frame unconditionally.
const FRAME_DELAY: Duration = Duration::from_millis(16);

/// Whichever machine's front panel this is.
enum PanelWindow {
    /// Boxed: much the largest, with its rack and its lamp filters.
    Ray703(Box<PanelWindow703>),
    Altair8800(PanelWindow8800),
    Altair680(PanelWindow680),
    /// Boxed: eleven rows of lamp history each.
    Pdp8i(Box<PanelWindow8i>),
    Pdp8e(Box<PanelWindow8e>),
}

impl PanelWindow {
    fn window_id(&self) -> u32 {
        match self {
            PanelWindow::Ray703(w) => w.window_id(),
            PanelWindow::Altair8800(w) => w.window_id(),
            PanelWindow::Altair680(w) => w.window_id(),
            PanelWindow::Pdp8i(w) => w.window_id(),
            PanelWindow::Pdp8e(w) => w.window_id(),
        }
    }

    fn win(&mut self) -> &mut ZoomWindow {
        match self {
            PanelWindow::Ray703(w) => w.win(),
            PanelWindow::Altair8800(w) => w.win(),
            PanelWindow::Altair680(w) => w.win(),
            PanelWindow::Pdp8i(w) => w.win(),
            PanelWindow::Pdp8e(w) => w.win(),
        }
    }

    fn render(&mut self) {
        match self {
            PanelWindow::Ray703(w) => w.render(),
            PanelWindow::Altair8800(w) => w.render(),
            PanelWindow::Altair680(w) => w.render(),
            PanelWindow::Pdp8i(w) => w.render(),
            PanelWindow::Pdp8e(w) => w.render(),
        }
    }

    fn click(&mut self, x: i32, y: i32, button: MouseButton) {
        match self {
            PanelWindow::Ray703(w) => w.click(x, y, button),
            PanelWindow::Altair8800(w) => w.click(x, y, button),
            PanelWindow::Altair680(w) => w.click(x, y, button),
            PanelWindow::Pdp8i(w) => w.click(x, y, button),
            PanelWindow::Pdp8e(w) => w.click(x, y, button),
        }
    }

    /// Only the 703's panel takes keys: its knob and SENSE toggles. The
    /// Altairs' are mouse-only.
    fn key_down(&mut self, key: Keycode) {
        if let PanelWindow::Ray703(w) = self {
            w.key_down(key);
        }
    }
}

pub struct WindowsFrontend {
    tx: Sender<u8>,
    sdl: sdl2::Sdl,
    /// The front panels; only the PDP-8 can have two.
    panels: Vec<PanelWindow>,
    /// Every teletype window, the console's first if it has one.
    ttys: Vec<TtyWindow>,
    /// The 703's paper tapes.
    tape: Option<TapeWindow>,
    /// The console's VT100, and the bells it has rung that were heard.
    vt100: Option<(Vt100Window, u32)>,
    /// The DECmate II's screen, and its bell with the rings heard.
    decmate: Option<(DecmateWindow, Bell, u32)>,
    /// The picture of its keyboard while that is open, the title and the
    /// lamps for the next.
    keyboard: Option<KeyboardWindow>,
    keyboard_of: (&'static str, Lamps),
    beeper: Option<Beeper>,
    /// The console has a window, so the terminal is not the console.
    console_window: bool,
    /// The emulator's own console, for the terminal: with the guest's
    /// console in a window it is still there behind Ctrl-].
    emu_console: Option<crate::console::terminal::Console>,
    end_of_input_exits: bool,
    pictures: screenshot::Desk,
}

impl WindowsFrontend {
    pub fn new(tx: Sender<u8>, display: Display) -> Result<Self, String> {
        let sdl = sdl2::init()?;
        let video = sdl.video()?;
        let mut tape = None;
        let mut panels = Vec::new();
        let mut decmate = None;
        let mut lamps = None;
        let mut caps_lock = false;
        let (title, panel, tty, terminals, screen) = match display {
            Display::Ray703 { title, panel, tty, terminals, tape: deck } => {
                let panel = panel.map(|p| PanelWindow703::new(&video, title, p).map(|w| PanelWindow::Ray703(Box::new(w)))).transpose()?;
                tape = deck.map(|d| TapeWindow::new(&video, title, d)).transpose()?;
                (title, panel, tty, terminals, None)
            }
            Display::Altair8800 { title, panel, vt100 } => {
                let panel =
                    panel.map(|p| PanelWindow8800::new(&video, title, p).map(PanelWindow::Altair8800)).transpose()?;
                (title, panel, None, Vec::new(), vt100)
            }
            Display::Altair680 { title, panel, vt100 } => {
                let panel =
                    panel.map(|p| PanelWindow680::new(&video, title, p).map(PanelWindow::Altair680)).transpose()?;
                (title, panel, None, Vec::new(), vt100)
            }
            Display::Pdp8 { title, panel8i, panel8e, vt100 } => {
                caps_lock = true;
                if let Some(p) = panel8i {
                    panels.push(PanelWindow::Pdp8i(Box::new(PanelWindow8i::new(&video, title, p)?)));
                }
                if let Some(p) = panel8e {
                    panels.push(PanelWindow::Pdp8e(Box::new(PanelWindow8e::new(&video, title, p)?)));
                }
                (title, None, None, Vec::new(), vt100)
            }
            Display::DecmateII { title, view, keys, bell, lamps: its_lamps, keyboard, drives } => {
                // the click that goes to the keyboard's window is on a key
                sdl2::hint::set("SDL_MOUSE_FOCUS_CLICKTHROUGH", "1");
                lamps = Some((its_lamps, keyboard));
                decmate = Some((DecmateWindow::new(&video, title, view, keys, drives)?, bell, 0));
                (title, None, None, Vec::new(), None)
            }
            Display::CharCell { .. } => return Err("WindowsFrontend takes no character screen".to_string()),
        };
        panels.extend(panel);
        let console_window = tty.is_some() || screen.is_some() || decmate.is_some();
        let ttys = tty
            .into_iter()
            .chain(terminals)
            .map(|t| TtyWindow::new(&video, title, t, tx.clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let vt100 = screen.map(|s| Vt100Window::new(&video, title, s, tx.clone(), caps_lock)).transpose()?;
        let beeper = (vt100.is_some() || decmate.is_some())
            .then(|| Beeper::open(&sdl).map_err(|e| eprintln!("WindowsFrontend: no audio ({e}); the bell is silent")).ok())
            .flatten();
        if !ttys.is_empty() || vt100.is_some() {
            // printable keystrokes for a terminal arrive as text input; a
            // panel alone keeps it off
            video.text_input().start();
        }
        let (lamps, keyboard_open) = lamps.unwrap_or_default();
        let mut frontend = WindowsFrontend {
            tx,
            sdl,
            panels,
            ttys,
            tape,
            vt100: vt100.map(|w| (w, 0)),
            decmate,
            keyboard: None,
            keyboard_of: (title, lamps),
            beeper,
            console_window,
            emu_console: None,
            end_of_input_exits: true,
            pictures: screenshot::Desk::default(),
        };
        if keyboard_open {
            frontend.toggle_keyboard();
        }
        Ok(frontend)
    }

    /// Open the picture of the DECmate's keyboard, or close it.
    fn toggle_keyboard(&mut self) {
        let Some((d, ..)) = &mut self.decmate else {
            return;
        };
        if self.keyboard.take().is_some() {
            d.keys.let_go();
            d.keys.unlatch();
            return;
        }
        let (title, lamps) = &self.keyboard_of;
        match self.sdl.video().and_then(|v| KeyboardWindow::new(&v, title, lamps.clone(), d.win())) {
            Ok(k) => self.keyboard = Some(k),
            Err(e) => eprintln!("WindowsFrontend: no keyboard window: {e}"),
        }
    }

    /// The window with this id, whichever kind it is.
    fn window(&mut self, id: u32) -> Option<&mut ZoomWindow> {
        self.windows_by_name().map(|(_, w)| w).find(|w| w.id() == id)
    }

    /// Every window, by the name of the token that opens it.
    fn windows_by_name(&mut self) -> impl Iterator<Item = (String, &mut ZoomWindow)> {
        let panels = self.panels.iter_mut().map(|p| {
            let name = if matches!(p, PanelWindow::Pdp8e(_)) { "panel8e" } else { "panel" };
            (name.to_string(), p.win())
        });
        let ttys = self.ttys.iter_mut().map(|t| (if t.line == 0 { "tty".to_string() } else { format!("tty{}", t.line) }, t.win()));
        let tape = self.tape.iter_mut().map(|t| ("tape".to_string(), t.win()));
        let vt100 = self.vt100.iter_mut().map(|(v, _)| ("vt100".to_string(), v.win()));
        let decmate = self.decmate.iter_mut().map(|(d, ..)| ("screen".to_string(), d.win()));
        let keyboard = self.keyboard.iter_mut().map(|k| ("keyboard".to_string(), k.win()));
        panels.chain(ttys).chain(tape).chain(vt100).chain(decmate).chain(keyboard)
    }

    /// Draw every window again, whatever has changed. The panels always are.
    fn invalidate(&mut self) {
        self.ttys.iter_mut().for_each(|t| t.invalidate());
        self.tape.iter_mut().for_each(|t| t.invalidate());
        self.vt100.iter_mut().for_each(|(v, _)| v.invalidate());
        self.decmate.iter_mut().for_each(|(d, ..)| d.invalidate());
        self.keyboard.iter_mut().for_each(|k| k.invalidate());
    }

    /// Have the windows asked for photographed as they are next drawn.
    fn take_pictures(&mut self) {
        while let Some(request) = self.pictures.next() {
            self.invalidate();
            let (names, mut windows): (Vec<_>, Vec<_>) = self.windows_by_name().unzip();
            match screenshot::pick(&names, request.window.as_deref()) {
                Ok(n) => windows[n].photograph(request.reply),
                Err(e) => drop(request.reply.send(Err(e))),
            }
        }
    }

    fn event_loop(&mut self, shutdown: &Arc<AtomicBool>) {
        let mut pump = match self.sdl.event_pump() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("WindowsFrontend: failed to create event pump: {e}");
                return;
            }
        };

        // A teletype's font texture borrows its window's creator, so both
        // live in this scope and the texture is passed into each render --
        // the same shape as SdlFrontend's atlas. One of each to a window:
        // a texture belongs to the renderer that made it.
        let creators: Vec<_> = self.ttys.iter_mut().map(|t| t.texture_creator()).collect();
        let fonts = match self.ttys.iter().zip(&creators).map(|(t, c)| t.build_font(c)).collect::<Result<Vec<_>, _>>() {
            Ok(f) => f,
            Err(e) => {
                eprintln!("WindowsFrontend: failed to build the teletype font: {e}");
                return;
            }
        };

        let mut zoom_keys = ZoomKeys::default();
        println!("WindowsFrontend: entering event loop");
        loop {
            if shutdown.load(Ordering::SeqCst) {
                println!("WindowsFrontend: stop requested, exiting");
                return;
            }

            for event in pump.poll_iter() {
                match zoom_keys.filter(&event) {
                    Filtered::Pass => {}
                    Filtered::Drop => continue,
                    Filtered::Zoom(id, zoom) => {
                        if let Some(w) = self.window(id) {
                            w.zoom(zoom);
                        }
                        continue;
                    }
                }
                match event {
                    Event::Quit { .. } => {
                        println!("WindowsFrontend: quit event received");
                        return;
                    }
                    Event::Window { window_id, win_event: WindowEvent::Close, .. }
                        if self.keyboard.as_ref().is_some_and(|k| k.window_id() == window_id) =>
                    {
                        self.toggle_keyboard();
                    }
                    // With more than one window SDL sends Quit only when
                    // the *last* closes; any window closing shuts the
                    // machine down here, so listen per-window too.
                    Event::Window { win_event: WindowEvent::Close, .. } => {
                        println!("WindowsFrontend: window closed, exiting");
                        return;
                    }
                    Event::Window {
                        window_id,
                        win_event: WindowEvent::Exposed | WindowEvent::SizeChanged(..) | WindowEvent::Resized(..),
                        ..
                    } => {
                        // all but the panels draw only when they change,
                        // so a window uncovered or rescaled is drawn again
                        if let Some(t) = self.ttys.iter_mut().find(|t| t.window_id() == window_id) {
                            t.invalidate();
                        }
                        if let Some((v, _)) = self.vt100.as_mut().filter(|(v, _)| v.window_id() == window_id) {
                            v.invalidate();
                        }
                        if let Some((d, ..)) = self.decmate.as_mut().filter(|(d, ..)| d.window_id() == window_id) {
                            d.invalidate();
                        }
                        if let Some(k) = self.keyboard.as_mut().filter(|k| k.window_id() == window_id) {
                            k.invalidate();
                        }
                        if let Some(t) = self.tape.as_mut().filter(|t| t.window_id() == window_id) {
                            t.invalidate();
                        }
                    }
                    Event::MouseButtonDown { window_id, x, y, mouse_btn, .. } => {
                        if let Some(p) = self.panels.iter_mut().find(|p| p.window_id() == window_id) {
                            p.click(x, y, mouse_btn);
                        } else if let Some(t) = self.tape.as_mut().filter(|t| t.window_id() == window_id) {
                            t.click(x, y);
                        } else if let Some(k) = self.keyboard.as_mut().filter(|k| k.window_id() == window_id) {
                            if let Some((d, ..)) = self.decmate.as_mut().filter(|_| mouse_btn == MouseButton::Left) {
                                k.click(x, y, &mut d.keys);
                            }
                        } else if let Some((d, ..)) = self.decmate.as_mut().filter(|(d, ..)| d.window_id() == window_id) {
                            d.click(x, y, mouse_btn);
                        }
                    }
                    Event::MouseMotion { window_id, x, y, .. } => {
                        if let Some((d, ..)) = self.decmate.as_mut().filter(|(d, ..)| d.window_id() == window_id) {
                            d.mouse(Some((x, y)));
                        }
                    }
                    Event::Window { win_event: WindowEvent::Leave, window_id, .. } => {
                        if let Some((d, ..)) = self.decmate.as_mut().filter(|(d, ..)| d.window_id() == window_id) {
                            d.mouse(None);
                        }
                    }
                    Event::MouseButtonUp { mouse_btn: MouseButton::Left, .. } => {
                        if let Some((d, ..)) = &mut self.decmate {
                            d.keys.let_go();
                        }
                    }
                    Event::MouseWheel { window_id, y, .. } => {
                        if let Some(t) = self.ttys.iter_mut().find(|t| t.window_id() == window_id) {
                            t.wheel(y);
                        }
                    }
                    Event::TextInput { window_id, text, .. } => {
                        if let Some(t) = self.ttys.iter_mut().find(|t| t.window_id() == window_id) {
                            t.text_input(&text);
                        } else if let Some((v, _)) = self.vt100.as_mut().filter(|(v, _)| v.window_id() == window_id) {
                            v.text_input(&text);
                        }
                    }
                    Event::Window { win_event: WindowEvent::FocusLost, .. } => {
                        if let Some((d, ..)) = &mut self.decmate {
                            d.keys.release();
                        }
                    }
                    Event::KeyDown { scancode: Some(key), keymod, repeat, .. } if self.decmate.is_some() && toggles(key, keymod) => {
                        if !repeat {
                            self.toggle_keyboard();
                        }
                    }
                    // the DECmate's keyboard is keys, not characters
                    Event::KeyDown { scancode: Some(key), keymod, .. } if self.decmate.is_some() => {
                        if let Some((d, ..)) = &mut self.decmate {
                            d.keys.key_down(key, keymod);
                        }
                    }
                    Event::KeyUp { scancode: Some(key), .. } => {
                        if let Some((d, ..)) = &mut self.decmate {
                            d.keys.key_up(key);
                        }
                    }
                    Event::KeyDown { window_id, keycode: Some(key), keymod, .. } => {
                        if let Some(p) = self.panels.iter_mut().find(|p| p.window_id() == window_id) {
                            p.key_down(key);
                        } else if let Some(t) = self.ttys.iter_mut().find(|t| t.window_id() == window_id) {
                            t.key_down(key, keymod);
                        } else if let Some((v, _)) = self.vt100.as_mut().filter(|(v, _)| v.window_id() == window_id) {
                            v.key_down(key, keymod);
                        }
                    }
                    _ => {}
                }
            }

            self.take_pictures();
            // the panel redraws every frame (its lamps move every
            // instruction); the paper only when it changed
            for p in &mut self.panels {
                p.render();
            }
            for (t, f) in self.ttys.iter_mut().zip(&fonts) {
                t.render_if_needed(f);
            }
            if let Some(t) = &mut self.tape {
                t.frame();
            }
            let mut rung = false;
            if let Some((v, heard)) = &mut self.vt100 {
                v.render_if_needed();
                let rings = v.bells();
                rung |= std::mem::replace(heard, rings) != rings;
            }
            if let Some((d, bell, heard)) = &mut self.decmate {
                d.frame();
                if let Some(k) = &mut self.keyboard {
                    k.render_if_needed(&d.keys);
                }
                let rings = bell.rings();
                rung |= std::mem::replace(heard, rings) != rings;
            }
            if let Some(b) = self.beeper.as_ref().filter(|_| rung) {
                b.beep();
            }
            std::thread::sleep(FRAME_DELAY);
        }
    }
}

impl ConsoleFrontend for WindowsFrontend {
    fn set_console(&mut self, console: crate::console::terminal::Console) {
        self.emu_console = Some(console);
    }

    fn windows(&self) -> Option<Sender<screenshot::Request>> {
        Some(self.pictures.sender())
    }

    fn set_end_of_input_exits(&mut self, exits: bool) {
        self.end_of_input_exits = exits;
    }

    fn run(&mut self, shutdown: Arc<AtomicBool>) {
        // The terminal runs on its own thread either way: feeding the
        // keystroke channel when it is the console, or in idle mode --
        // still raw, still the emulator's console -- when a window is. Its 100 ms
        // poll notices the shutdown flag, and its RawMode guard restores
        // termios when its run() returns.
        let mut terminal = if self.console_window {
            TerminalFrontend::new_idle()
        } else {
            TerminalFrontend::new(self.tx.clone())
        };
        if let Some(console) = self.emu_console.take() {
            terminal.set_console(console);
        }
        terminal.set_end_of_input_exits(self.end_of_input_exits);
        let pump_shutdown = Arc::clone(&shutdown);
        let pump = std::thread::spawn(move || {
            terminal.run(pump_shutdown);
        });

        self.event_loop(&shutdown);

        // Join the pump before returning so the terminal is restored before
        // main prints its exit messages -- whichever side quit first.
        shutdown.store(true, Ordering::SeqCst);
        let _ = pump.join();
    }
}
