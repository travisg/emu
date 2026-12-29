// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The DECmate II's window: its screen as [`DecmateView`] draws it, one of
//! [`super::windows`]'s frontend, the [`DriveStrip`] under that, and its
//! keyboard.
//!
//! A click on a diskette drive in the strip puts the platform's file chooser
//! up, and what it picks goes in through the run loop's control channel, the
//! old diskette staying until then; the right button ejects. One with unsaved
//! changes takes a second click ([`DriveStrip::may_take_out`]), and so does the
//! button that resets the machine.
//!
//! The keyboard is an LK201 (`dev::lk201`), which the machine's own software
//! makes characters of, so what goes to it is keys, up and down, by where
//! they are on an American keyboard: SHIFT, CTRL and LOCK are the host's own.
//! The keys a host lacks are elsewhere: see [`lk201_key`], and the picture of
//! the keyboard in [`super::lk201_window`]. With Command held on a Mac, a key
//! is the host's.

use super::decmate_view::DecmateView;
use super::drive_strip::{DriveStrip, Spot, HARD_DISK};
use super::lk201_window::TOGGLE_NAME;
use super::sdl::choose_disk;
use super::zoom::ZoomWindow;
use super::{DiskImage, DriveControl, DriveStripDisplay, PanelCommand, PanelControl};
use crate::dev::lk201::{key, Key};
use crate::dev::wd1793::drive_letter;
use sdl2::keyboard::{Mod, Scancode};
use sdl2::mouse::MouseButton;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

pub(crate) struct DecmateWindow {
    view: DecmateView,
    win: ZoomWindow,
    /// The title, and the one shown, which is a drive's with the mouse on it.
    title: String,
    shown_title: String,
    strip: DriveStrip,
    control: DriveControl,
    panel: PanelControl,
    wake: Arc<AtomicBool>,
    /// What of the strip the mouse is on.
    under_mouse: Option<Spot>,
    /// The chooser that is up, if one is: for which drive, whether what is in
    /// that may be lost, and where the answer arrives.
    chooser: Option<(usize, bool, Receiver<Option<PathBuf>>)>,
    pub(crate) keys: HostKeys,
}

impl DecmateWindow {
    pub(crate) fn new(
        video: &sdl2::VideoSubsystem,
        title: &str,
        view: DecmateView,
        keys: Sender<Key>,
        drives: DriveStripDisplay,
    ) -> Result<Self, String> {
        let title = format!("{title} ({TOGGLE_NAME}: keyboard)");
        let size = (DecmateView::WIDTH, DecmateView::HEIGHT + DriveStrip::HEIGHT);
        let win = ZoomWindow::new(video, &title, "decmate2", size, true)?;
        Ok(DecmateWindow {
            view,
            win,
            shown_title: title.clone(),
            title,
            strip: DriveStrip::new(drives.lights),
            control: drives.control,
            panel: drives.panel,
            wake: drives.wake,
            under_mouse: None,
            chooser: None,
            keys: HostKeys::new(keys),
        })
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

    /// Once a frame.
    pub(crate) fn frame(&mut self) {
        self.poll_chooser();
        let changed = self.strip.update(Instant::now());
        let title = match self.under_mouse {
            Some(Spot::Drive(d)) => self.strip.describe(d),
            Some(Spot::Reset) => "Restart the machine, with the disks that are in".to_string(),
            None => self.title.clone(),
        };
        if title != self.shown_title {
            let _ = self.win.canvas().window_mut().set_title(&title);
            self.shown_title = title;
        }
        if self.view.take_redraw() | changed {
            self.win.show_over(&self.view.render(), |width| self.strip.render(width));
        }
    }

    fn spot_at(&self, x: i32, y: i32) -> Option<Spot> {
        let strip = DecmateView::HEIGHT as i32..(DecmateView::HEIGHT + DriveStrip::HEIGHT) as i32;
        strip.contains(&y).then(|| self.strip.spot_at(x, DecmateView::WIDTH)).flatten()
    }

    /// The mouse is here, or not in the window at all.
    pub(crate) fn mouse(&mut self, at: Option<(i32, i32)>) {
        self.under_mouse = at.and_then(|(x, y)| self.spot_at(x, y));
    }

    pub(crate) fn click(&mut self, x: i32, y: i32, button: MouseButton) {
        let drive = match self.spot_at(x, y).filter(|_| self.chooser.is_none()) {
            Some(Spot::Drive(drive)) => drive,
            Some(Spot::Reset) if button == MouseButton::Left && self.strip.may_reset(Instant::now()) => {
                // the second for a machine that had been halted
                for command in [PanelCommand::ResetLine, PanelCommand::Run] {
                    let _ = self.panel.send(command);
                }
                self.wake.store(true, Ordering::Relaxed);
                return;
            }
            _ => return,
        };
        match button {
            MouseButton::Left | MouseButton::Right if drive == HARD_DISK => {
                self.strip.say("The hard disk stays in: it is named when the machine is started, by hd =".into(), Instant::now());
            }
            MouseButton::Left if self.may_take_out(drive) => {
                let losing = self.strip.is_unsaved(drive);
                self.chooser = Some((drive, losing, choose_disk(format!("Put a diskette in drive {}:", drive_letter(drive)))));
            }
            // an empty one has nothing to eject
            MouseButton::Right if self.strip.has_disk(drive) && self.may_take_out(drive) => {
                self.change_disk(drive, None);
            }
            _ => {}
        }
    }

    fn change_disk(&self, drive: usize, image: Option<DiskImage>) {
        // Err only once the run loop is gone
        let _ = self.control.change_disk(drive, image);
        self.wake.store(true, Ordering::Relaxed);
    }

    fn may_take_out(&mut self, drive: usize) -> bool {
        self.strip.may_take_out(drive, Instant::now())
    }

    /// The chooser's answer, if it has come. With none the drive keeps what
    /// it has.
    fn poll_chooser(&mut self) {
        let Some((drive, losing, answer)) = &self.chooser else {
            return;
        };
        let (drive, losing) = (*drive, *losing);
        let picked = match answer.try_recv() {
            Err(TryRecvError::Empty) => return,
            picked => picked.ok().flatten(),
        };
        self.chooser = None;
        let Some(path) = picked else {
            return;
        };
        // written to since the click, which nobody has been asked about
        if !losing && !self.may_take_out(drive) {
            return;
        }
        match DiskImage::open(path) {
            Ok(image) => self.change_disk(drive, Some(image)),
            Err(e) => {
                eprintln!("drive {}: {e}", drive_letter(drive));
                self.strip.say(e, Instant::now());
            }
        }
    }
}

/// What holds a key of the LK201's down.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Finger {
    Host(Scancode),
    /// The mouse's button, on the picture.
    Mouse,
    /// A click on SHIFT or CTRL there, until another key has been and gone.
    Latch,
}

fn is_modifier(key: u8) -> bool {
    matches!(key, key::SHIFT | key::CTRL)
}

/// The host's keyboard as the LK201's.
pub(crate) struct HostKeys {
    keys: Sender<Key>,
    /// The keys that are down, and what each went down as.
    down: Vec<(Finger, u8)>,
}

impl HostKeys {
    fn new(keys: Sender<Key>) -> Self {
        HostKeys { keys, down: Vec::new() }
    }

    fn send(&self, key: Key) {
        let _ = self.keys.send(key);
    }

    fn is_down(&self, key: u8) -> bool {
        self.down.iter().any(|(_, k)| *k == key)
    }

    /// The keys that are down.
    pub(crate) fn held(&self) -> Vec<u8> {
        self.down.iter().map(|(_, k)| *k).collect()
    }

    fn put(&mut self, finger: Finger, key: u8) {
        self.down.push((finger, key));
        self.send(Key::Down(key));
    }

    fn lift(&mut self, finger: Finger, key: Option<u8>) {
        let Some(n) = self.down.iter().position(|(f, k)| *f == finger && key.is_none_or(|key| key == *k)) else {
            return;
        };
        let (_, k) = self.down.remove(n);
        // two of the host's can be one of its
        if !self.is_down(k) {
            self.send(Key::Up(k));
        }
        if !is_modifier(k) {
            self.unlatch();
        }
    }

    /// The mouse's button down on a key of the picture's.
    pub(crate) fn press(&mut self, key: u8) {
        if !is_modifier(key) {
            self.put(Finger::Mouse, key);
        } else if self.down.contains(&(Finger::Latch, key)) {
            self.lift(Finger::Latch, Some(key));
        } else {
            self.put(Finger::Latch, key);
        }
    }

    pub(crate) fn let_go(&mut self) {
        self.lift(Finger::Mouse, None);
    }

    pub(crate) fn unlatch(&mut self) {
        while self.down.iter().any(|(f, _)| *f == Finger::Latch) {
            self.lift(Finger::Latch, None);
        }
    }

    pub(crate) fn key_down(&mut self, host: Scancode, keymod: Mod) {
        if keymod.intersects(Mod::LGUIMOD | Mod::RGUIMOD) || self.down.iter().any(|(f, _)| *f == Finger::Host(host)) {
            // and the host's repeating is not the LK201's
            return;
        }
        let shift = keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
        if host == Scancode::Comma && shift {
            // the < has a key of its own, and is the unshifted one there
            let held = self.is_down(key::SHIFT);
            if held {
                self.send(Key::Up(key::SHIFT));
            }
            self.send(Key::Down(key::ANGLES));
            self.send(Key::Up(key::ANGLES));
            if held {
                self.send(Key::Down(key::SHIFT));
            }
            return;
        }
        let Some(k) = lk201_key(host, shift, keymod.intersects(Mod::LALTMOD | Mod::RALTMOD)) else {
            return;
        };
        self.put(Finger::Host(host), k);
    }

    pub(crate) fn key_up(&mut self, host: Scancode) {
        self.lift(Finger::Host(host), None);
    }

    /// The host's keys are another window's now, and their going up with
    /// them. The mouse's button is still this one's.
    pub(crate) fn release(&mut self) {
        while let Some((finger, _)) = self.down.iter().find(|(f, _)| matches!(f, Finger::Host(_))).copied() {
            self.lift(finger, None);
        }
    }
}

/// Which of the LK201's keys one of the host's is. The function keys are
/// themselves, F15 and F16 being HELP and DO. A host with twelve, or with no
/// keypad, has the rest with Alt: PF1 to PF4, HELP, DO, F13, F14 and F17 to
/// F20 on F1 to F12. The keypad's top row is PF1 to PF4 where it is one.
///
/// A Mac's own Fn makes Home, End, Page Up, Page Down and Delete of the arrows
/// and Backspace before they get here, but nothing of Insert. Alt does for all
/// six, on the same keys and Return.
pub(crate) fn lk201_key(host: Scancode, shift: bool, alt: bool) -> Option<u8> {
    use Scancode::*;
    const MAC: bool = cfg!(target_os = "macos");
    const F1_TO_F12: [Scancode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    if let Some(n) = F1_TO_F12.iter().position(|f| *f == host) {
        let n = n as u8;
        return Some(match (n, alt) {
            (0..=3, true) => key::PF1 + n,
            (4, true) => key::HELP,
            (5, true) => key::DO,
            (6..=7, true) => key::F11 + 2 + n - 6,
            (_, true) => key::F17 + n - 8,
            (0..=4, _) => key::F1 + n,
            (5..=9, _) => key::F6 + n - 5,
            _ => key::F11 + n - 10,
        });
    }
    Some(match host {
        F13 => key::F11 + 2,
        F14 => key::F11 + 3,
        F15 => key::HELP,
        F16 => key::DO,
        F17 => key::F17,
        F18 => key::F17 + 1,
        F19 => key::F17 + 2,
        F20 => key::F17 + 3,
        Left if alt => key::FIND,
        Right if alt => key::SELECT,
        Up if alt => key::PREV_SCREEN,
        Down if alt => key::NEXT_SCREEN,
        Backspace if alt => key::REMOVE,
        Return if alt => key::INSERT_HERE,
        Home => key::FIND,
        Insert => key::INSERT_HERE,
        Delete => key::REMOVE,
        End => key::SELECT,
        PageUp => key::PREV_SCREEN,
        PageDown => key::NEXT_SCREEN,
        Left => key::LEFT,
        Right => key::RIGHT,
        Down => key::DOWN,
        Up => key::UP,
        LShift | RShift => key::SHIFT,
        LCtrl | RCtrl => key::CTRL,
        CapsLock => key::LOCK,
        Application => key::COMPOSE,
        Backspace => key::DELETE,
        Return => key::RETURN,
        Tab => key::TAB,
        // it has none: F11 is what sends one
        Escape => key::F11,
        Kp0 => key::KP_0,
        Kp1 => key::KP_1,
        Kp2 => key::KP_1 + 1,
        Kp3 => key::KP_1 + 2,
        Kp4 => key::KP_1 + 3,
        Kp5 => key::KP_1 + 4,
        Kp6 => key::KP_1 + 5,
        Kp7 => key::KP_7,
        Kp8 => key::KP_7 + 1,
        Kp9 => key::KP_7 + 2,
        KpPeriod => key::KP_PERIOD,
        KpEnter => key::KP_ENTER,
        KpPlus | KpComma => key::KP_COMMA,
        NumLockClear => key::PF1,
        KpEquals => key::PF1 + 1,
        KpDivide => key::PF1 + if MAC { 2 } else { 1 },
        KpMultiply => key::PF1 + if MAC { 3 } else { 2 },
        KpMinus if MAC => key::KP_MINUS,
        KpMinus => key::PF1 + 3,
        Period if shift => key::ANGLES,
        NonUsBackslash => key::ANGLES,
        Grave => 0xbf,
        Num1 => 0xc0,
        Q => 0xc1,
        A => 0xc2,
        Z => 0xc3,
        Num2 => 0xc5,
        W => 0xc6,
        S => 0xc7,
        X => 0xc8,
        Num3 => 0xcb,
        E => 0xcc,
        D => 0xcd,
        C => 0xce,
        Num4 => 0xd0,
        R => 0xd1,
        F => 0xd2,
        V => 0xd3,
        Space => 0xd4,
        Num5 => 0xd6,
        T => 0xd7,
        G => 0xd8,
        B => 0xd9,
        Num6 => 0xdb,
        Y => 0xdc,
        H => 0xdd,
        N => 0xde,
        Num7 => 0xe0,
        U => 0xe1,
        J => 0xe2,
        M => 0xe3,
        Num8 => 0xe5,
        I => 0xe6,
        K => 0xe7,
        Comma => 0xe8,
        Num9 => 0xea,
        O => 0xeb,
        L => 0xec,
        Period => 0xed,
        Num0 => 0xef,
        P => 0xf0,
        Semicolon => 0xf2,
        Slash => 0xf3,
        Equals => 0xf5,
        RightBracket => 0xf6,
        Backslash => 0xf7,
        Minus => 0xf9,
        LeftBracket => 0xfa,
        Apostrophe => 0xfb,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};
    use Key::{Down, Up};

    fn host() -> (HostKeys, Receiver<Key>) {
        let (tx, rx) = channel();
        (HostKeys::new(tx), rx)
    }

    #[test]
    fn a_key_goes_down_once_and_up_once() {
        let (mut h, rx) = host();
        let mut sent = |events: &[(Scancode, bool)]| {
            for &(k, down) in events {
                if down { h.key_down(k, Mod::NOMOD) } else { h.key_up(k) }
            }
            rx.try_iter().collect::<Vec<_>>()
        };
        use Scancode::{Kp5, LShift, RShift, A};
        assert_eq!(sent(&[(A, true), (A, true), (A, false), (A, false)]), [Down(0xc2), Up(0xc2)], "the host's repeat is not a key");
        let shift = key::SHIFT;
        assert_eq!(sent(&[(LShift, true), (RShift, true), (LShift, false)]), [Down(shift), Down(shift)]);
        assert_eq!(sent(&[(RShift, false)]), [Up(shift)], "the last of the two");
        assert_eq!(sent(&[(Kp5, true)]), [Down(0x9a)]);
        h.key_down(Scancode::LCtrl, Mod::LCTRLMOD);
        h.release();
        h.key_up(Kp5);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Down(key::CTRL), Up(0x9a), Up(key::CTRL)]);
        h.key_down(A, Mod::LGUIMOD);
        assert_eq!(rx.try_iter().count(), 0, "Command's is the host's");
    }

    #[test]
    fn a_clicked_shift_waits_for_the_next_key() {
        use Scancode::B;
        const A: u8 = 0xc2;
        let (mut h, rx) = host();
        let sent = || rx.try_iter().collect::<Vec<_>>();
        let (shift, ctrl) = (key::SHIFT, key::CTRL);
        h.press(A);
        h.let_go();
        h.let_go();
        assert_eq!(sent(), [Down(A), Up(A)], "a click");
        h.press(shift);
        h.let_go();
        h.press(ctrl);
        assert_eq!((sent(), h.held()), (vec![Down(shift), Down(ctrl)], vec![shift, ctrl]));
        h.press(A);
        h.release();
        assert_eq!(sent(), [Down(A)], "the mouse is not the keyboard's focus");
        h.let_go();
        assert_eq!((sent(), h.held()), (vec![Up(A), Up(shift), Up(ctrl)], vec![]));
        h.press(ctrl);
        h.press(ctrl);
        assert_eq!(sent(), [Down(ctrl), Up(ctrl)], "clicked again");
        h.press(shift);
        h.key_down(B, Mod::NOMOD);
        h.key_up(B);
        assert_eq!(sent(), [Down(shift), Down(0xd9), Up(0xd9), Up(shift)], "the host's keys count");
    }

    /// `<` and `>` are where the host has them.
    #[test]
    fn angles_have_a_key_of_their_own() {
        let (mut h, rx) = host();
        let (shift, angles) = (key::SHIFT, key::ANGLES);
        h.key_down(Scancode::Comma, Mod::LSHIFTMOD);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Down(angles), Up(angles)], "a SHIFT from before the window's time");
        h.key_down(Scancode::LShift, Mod::LSHIFTMOD);
        h.key_down(Scancode::Comma, Mod::LSHIFTMOD);
        h.key_up(Scancode::Comma);
        h.key_down(Scancode::Period, Mod::LSHIFTMOD);
        h.key_up(Scancode::LShift);
        h.key_up(Scancode::Period);
        let sent: Vec<_> = rx.try_iter().collect();
        assert_eq!(sent[..5], [Down(shift), Up(shift), Down(angles), Up(angles), Down(shift)]);
        assert_eq!(sent[5..], [Down(angles), Up(shift), Up(angles)], "up as it went down");
        h.key_down(Scancode::Comma, Mod::NOMOD);
        h.key_down(Scancode::Period, Mod::NOMOD);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Down(0xe8), Down(0xed)]);
    }

    /// The six editing keys, on a keyboard without them.
    #[test]
    fn alt_makes_the_editing_keys() {
        use Scancode::{Backspace, Delete, Down, End, Home, Insert, Left, PageDown, PageUp, Return, Right, Up};
        for (with_alt, own) in [(Left, Home), (Right, End), (Up, PageUp), (Down, PageDown), (Backspace, Delete), (Return, Insert)] {
            let k = lk201_key(own, false, false);
            assert!(k.is_some_and(|k| (key::FIND..=key::NEXT_SCREEN).contains(&k)), "{own}");
            assert_eq!(lk201_key(with_alt, false, true), k, "{with_alt}");
            assert_ne!(lk201_key(with_alt, false, false), k, "{with_alt} by itself");
        }
        let (mut h, rx) = host();
        h.key_down(Left, Mod::LALTMOD);
        h.key_up(Left);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Key::Down(key::FIND), Key::Up(key::FIND)], "whichever is let go first");
    }

    /// Every key the LK201 has is somewhere on the host's, with Alt on one
    /// that stops at F12.
    #[test]
    fn no_key_is_out_of_reach() {
        let all = |alt| (0..512).filter_map(Scancode::from_i32).filter_map(move |s| Some((s, lk201_key(s, false, alt)?)));
        let mut there: Vec<u8> = all(false).chain(all(true)).filter(|(s, _)| !(104..224).contains(&(*s as i32))).map(|(_, k)| k).collect();
        there.extend(lk201_key(Scancode::Period, true, false));
        there.sort();
        there.dedup();
        let rows = [0x56..0x5b, 0x64..0x69, 0x71..0x75, 0x7c..0x7e, 0x80..0x84, 0x8a..0x90, 0x92..0x93, 0x94..0xa5];
        let more = [0xa7..0xab, 0xae..0xb2, 0xbc..0xc4, 0xc5..0xca, 0xcb..0xcf, 0xd0..0xd5, 0xd6..0xda, 0xdb..0xdf];
        let rest = [0xe0..0xe4, 0xe5..0xe9, 0xea..0xee, 0xef..0xf1, 0xf2..0xf4, 0xf5..0xf8, 0xf9..0xfc];
        let keys: Vec<u8> = rows.into_iter().chain(more).chain(rest).flatten().collect();
        let missing: Vec<_> = keys.iter().filter(|k| !there.contains(k)).map(|k| format!("{k:x}")).collect();
        // the keypad's minus is PF4 on a PC's
        let allowed: &[&str] = if cfg!(target_os = "macos") { &[] } else { &["a0"] };
        assert_eq!(missing, allowed);
        assert!(there.iter().all(|k| keys.contains(k)), "and no key it has not");
    }
}
