// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! A picture of the DECmate II's keyboard, an LK201, whose keys can be
//! clicked: one of [`super::windows`]'s windows, opened and closed by
//! [`toggles`]. It opens under the screen's.
//!
//! Beside a key's own legend, in red, is the host's key that presses it,
//! where that is not the one with the same name ([`host_key`]). SHIFT and
//! CTRL stay down when clicked until the next key has been, or until clicked
//! again. A key held, by the mouse or on the host's keyboard, is lit.
//!
//! The arrangement is the LK201's, and the function keys' names are those of
//! the strip above a VT220's; the colors and the lettering are invented.

use super::decmate_window::HostKeys;
use super::lamps::{circle, legend, text, text_centered};
use super::surface::{Color, Framebuffer, Surface};
use super::zoom::{ZoomWindow, HOST_MOD};
use crate::dev::lk201::{character, key, lamp, Lamps};
use sdl2::keyboard::{Mod, Scancode};
use sdl2::video::WindowPos;

const MAC: bool = cfg!(target_os = "macos");

/// A quarter of a key's pitch, the layout's unit.
const QUARTER: i32 = 12;
const MARGIN: i32 = 16;
/// Above the keys, for the lamps.
const STRIP: i32 = 28;
const WIDTH: u32 = (23 * 4 * QUARTER + 2 * MARGIN) as u32;
const HEIGHT: u32 = (26 * QUARTER + STRIP + 2 * MARGIN) as u32;

const CASE: Color = Color::RGB(0xd6, 0xd0, 0xc0);
const EDGE: Color = Color::RGB(0x8c, 0x86, 0x78);
const CAP: Color = Color::RGB(0xf2, 0xee, 0xe4);
/// The keys around the characters'.
const DARK_CAP: Color = Color::RGB(0xc2, 0xbd, 0xb0);
const HELD: Color = Color::RGB(0xf4, 0xc4, 0x4c);
const INK: Color = Color::RGB(0x26, 0x26, 0x24);
const HOST_INK: Color = Color::RGB(0xb0, 0x1c, 0x10);
const LAMP_ON: Color = Color::RGB(0xe8, 0x24, 0x10);
const LAMP_OFF: Color = Color::RGB(0x60, 0x38, 0x30);

/// A key: its code, and its left, top, width and height in quarters.
struct Place {
    code: u8,
    at: (i32, i32),
    size: (i32, i32),
}

impl Place {
    /// Left, top, width and height of the cap, in pixels.
    fn cap(&self) -> (i32, i32, i32, i32) {
        let (x, y) = (MARGIN + self.at.0 * QUARTER, MARGIN + STRIP + self.at.1 * QUARTER);
        (x + 2, y + 2, self.size.0 * QUARTER - 4, self.size.1 * QUARTER - 4)
    }
}

fn layout() -> Vec<Place> {
    let mut keys = Vec::new();
    let mut put = |x, y, w, h, code| keys.push(Place { code, at: (x, y), size: (w, h) });
    // consecutive codes, side by side
    let mut run = |x: i32, y, n: u8, first: u8| (0..n).for_each(|k| put(x + 4 * k as i32, y, 4, 4, first + k));
    run(0, 0, 5, key::F1);
    run(22, 0, 5, key::F6);
    run(44, 0, 4, key::F11);
    run(62, 0, 1, key::HELP);
    run(76, 0, 4, key::F17);
    run(62, 6, 3, key::FIND);
    run(62, 10, 3, key::SELECT);
    run(66, 14, 1, key::UP);
    run(62, 18, 1, key::LEFT);
    run(66, 18, 1, key::DOWN);
    run(70, 18, 1, key::RIGHT);
    run(76, 6, 4, key::PF1);
    run(76, 10, 3, key::KP_7);
    run(88, 10, 1, key::KP_MINUS);
    run(76, 14, 3, key::KP_1 + 3);
    run(88, 14, 1, key::KP_COMMA);
    run(76, 18, 3, key::KP_1);
    run(84, 22, 1, key::KP_PERIOD);
    // and the characters', which are not
    for (x, y, characters) in [(0, 6, "`1234567890-="), (6, 10, "qwertyuiop[]"), (7, 14, "asdfghjkl;'"), (5, 18, "<zxcvbnm,./")] {
        for (n, c) in characters.chars().enumerate() {
            let code = (0xbf..=0xff).find(|k| character(*k).is_some_and(|(plain, _)| plain == c));
            run(x + 4 * n as i32, y, 1, code.expect("a key for each"));
        }
    }
    let backslash = (0xbf..=0xff).find(|k| character(*k).is_some_and(|(plain, _)| plain == '\\')).expect("and for this");
    for (x, y, w, h, code) in [
        (66, 0, 8, 4, key::DO),
        (52, 6, 8, 4, key::DELETE),
        (0, 10, 6, 4, key::TAB),
        (54, 10, 6, 8, key::RETURN),
        (0, 14, 4, 4, key::CTRL),
        (4, 14, 3, 4, key::LOCK),
        (51, 14, 3, 4, backslash),
        (0, 18, 5, 4, key::SHIFT),
        (49, 18, 11, 4, key::SHIFT),
        (0, 22, 9, 4, key::COMPOSE),
        (9, 22, 36, 4, key::SPACE),
        (88, 18, 4, 8, key::KP_ENTER),
        (76, 22, 8, 4, key::KP_0),
    ] {
        keys.push(Place { code, at: (x, y), size: (w, h) });
    }
    keys
}

/// The words on a key that is no character's.
fn words(code: u8) -> &'static [&'static str] {
    const F: [&[&str]; 14] = [
        &["F1", "HOLD", "SCREEN"],
        &["F2", "PRINT", "SCREEN"],
        &["F3", "SET-UP"],
        &["F4", "DATA/", "TALK"],
        &["F5", "BREAK"],
        &["F6"],
        &["F7"],
        &["F8"],
        &["F9"],
        &["F10"],
        &["F11", "ESC"],
        &["F12", "BS"],
        &["F13", "LF"],
        &["F14"],
    ];
    const LAST: [&[&str]; 4] = [&["F17"], &["F18"], &["F19"], &["F20"]];
    const PF: [&[&str]; 4] = [&["PF1"], &["PF2"], &["PF3"], &["PF4"]];
    let of = |all: &'static [&'static [&'static str]], first: u8| all[(code - first) as usize];
    match code {
        key::F1..=0x5a => of(&F, key::F1),
        key::F6..=0x68 => of(&F[5..], key::F6),
        key::F11..=0x74 => of(&F[10..], key::F11),
        key::HELP => &["HELP"],
        key::DO => &["DO"],
        key::F17..=0x83 => of(&LAST, key::F17),
        key::FIND => &["FIND"],
        key::INSERT_HERE => &["INSERT", "HERE"],
        key::REMOVE => &["REMOVE"],
        key::SELECT => &["SELECT"],
        key::PREV_SCREEN => &["PREV", "SCREEN"],
        key::NEXT_SCREEN => &["NEXT", "SCREEN"],
        key::KP_ENTER => &["ENTER"],
        key::PF1..=0xa4 => of(&PF, key::PF1),
        key::LEFT => &["←"],
        key::RIGHT => &["→"],
        key::DOWN => &["↓"],
        key::UP => &["↑"],
        key::SHIFT => &["SHIFT"],
        key::CTRL => &["CTRL"],
        key::LOCK => &["LOCK"],
        key::COMPOSE => &["COMPOSE"],
        key::DELETE => &["DELETE"],
        key::RETURN => &["RETURN"],
        key::TAB => &["TAB"],
        _ => &[],
    }
}

/// The characters on a key, plain and shifted.
fn characters(code: u8) -> Option<(char, char)> {
    let keypad = match code {
        key::KP_0 => '0',
        key::KP_PERIOD => '.',
        key::KP_COMMA => ',',
        key::KP_MINUS => '-',
        key::KP_1..=0x9b => (b'1' + code - key::KP_1) as char,
        key::KP_7..=0x9f => (b'7' + code - key::KP_7) as char,
        _ => return character(code).filter(|c| c.0 != ' '),
    };
    Some((keypad, keypad))
}

/// The host's key for one of its own that the host has under another name:
/// which, whether with Alt, and its name. The keys every keyboard has, where
/// there are two.
fn host_key(code: u8) -> Option<(Scancode, bool, &'static str)> {
    use Scancode::*;
    let alt_f = |n: u8| {
        const KEYS: [(Scancode, &str); 12] = [
            (F1, "F1"), (F2, "F2"), (F3, "F3"), (F4, "F4"), (F5, "F5"), (F6, "F6"),
            (F7, "F7"), (F8, "F8"), (F9, "F9"), (F10, "F10"), (F11, "F11"), (F12, "F12"),
        ];
        let (scancode, name) = KEYS[n as usize - 1];
        Some((scancode, true, name))
    };
    match code {
        key::F11 => Some((Escape, false, "ESC")),
        0x73..=0x74 => alt_f(7 + code - 0x73),
        key::HELP => alt_f(5),
        key::DO => alt_f(6),
        key::F17..=0x83 => alt_f(9 + code - key::F17),
        key::PF1..=0xa4 => alt_f(1 + code - key::PF1),
        key::FIND if MAC => Some((Left, true, "←")),
        key::SELECT if MAC => Some((Right, true, "→")),
        key::PREV_SCREEN if MAC => Some((Up, true, "↑")),
        key::NEXT_SCREEN if MAC => Some((Down, true, "↓")),
        // what a Mac's Backspace has on it
        key::REMOVE if MAC => Some((Backspace, true, "DEL")),
        key::INSERT_HERE if MAC => Some((Return, true, "RET")),
        key::FIND => Some((Home, false, "HOME")),
        key::SELECT => Some((End, false, "END")),
        key::PREV_SCREEN => Some((PageUp, false, "PG UP")),
        key::NEXT_SCREEN => Some((PageDown, false, "PG DN")),
        key::REMOVE => Some((Delete, false, "DEL")),
        key::INSERT_HERE => Some((Insert, false, "INS")),
        key::COMPOSE if !MAC => Some((Application, false, "MENU")),
        _ => None,
    }
}

fn draw(fb: &mut Framebuffer, keys: &[Place], held: &[u8], lamps: u8) {
    fb.clear(CASE);
    let note = if MAC { "In red: the Mac's key for it. OPT is Option." } else { "In red: this keyboard's key for it." };
    let half = note.len() as i32 * 8 / 2;
    legend(fb, MARGIN + 2 + half, MARGIN + 4, 1, note, HOST_INK);
    for (n, (name, bit)) in [("HOLD SCREEN", lamp::HOLD), ("LOCK", lamp::LOCK), ("COMPOSE", lamp::COMPOSE), ("WAIT", lamp::WAIT)]
        .into_iter()
        .enumerate()
    {
        let x = MARGIN + 62 * QUARTER + 8 + n as i32 * 96;
        circle(fb, x, MARGIN + 10, 4, if lamps & bit != 0 { LAMP_ON } else { LAMP_OFF });
        text(fb, x + 9, MARGIN + 7, 1, name, INK);
    }
    for place in keys {
        cap(fb, place, held.contains(&place.code));
    }
}

fn cap(fb: &mut Framebuffer, place: &Place, held: bool) {
    let (x, y, w, h) = place.cap();
    let code = place.code;
    let letters = characters(code);
    let light = letters.is_some() || code == key::SPACE;
    fb.fill_rect(x, y, w as u32, h as u32, EDGE);
    let color = if held { HELD } else if light { CAP } else { DARK_CAP };
    fb.fill_rect(x + 1, y + 1, w as u32 - 2, h as u32 - if held { 2 } else { 4 }, color);
    let middle = x + w / 2;
    match letters {
        Some((plain, _)) if plain.is_ascii_lowercase() => legend(fb, middle, y + 14, 1, &plain.to_ascii_uppercase().to_string(), INK),
        Some((plain, shifted)) if plain == shifted => legend(fb, middle, y + 14, 1, &plain.to_string(), INK),
        Some((plain, shifted)) => {
            legend(fb, middle, y + 5, 1, &shifted.to_string(), INK);
            legend(fb, middle, y + 23, 1, &plain.to_string(), INK);
        }
        None => {
            for (n, word) in words(code).iter().enumerate() {
                text_centered(fb, middle, y + 5 + 9 * n as i32, 1, word, INK);
            }
        }
    }
    if let Some((_, alt, name)) = host_key(code) {
        let with = if !alt { "" } else if MAC { "OPT " } else { "ALT " };
        text_centered(fb, middle, y + h - 12, 1, &format!("{with}{name}"), HOST_INK);
    }
}

/// The key at a point.
fn key_at(keys: &[Place], x: i32, y: i32) -> Option<u8> {
    let on = |p: &&Place| {
        let (left, top, w, h) = p.cap();
        (left..left + w).contains(&x) && (top..top + h).contains(&y)
    };
    keys.iter().find(on).map(|p| p.code)
}

/// The key that opens the window and closes it: Command K on a Mac, left Alt
/// K elsewhere.
pub(crate) fn toggles(host: Scancode, keymod: Mod) -> bool {
    host == Scancode::K && keymod.intersects(HOST_MOD) && !keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD)
}

/// What to tell the user that is, in the screen's title.
pub(crate) const TOGGLE_NAME: &str = if MAC { "Cmd-K" } else { "Alt-K" };

pub(crate) struct KeyboardWindow {
    win: ZoomWindow,
    keys: Vec<Place>,
    lamps: Lamps,
    /// The keys and the lamps in the picture there is.
    shown: Option<(Vec<u8>, u8)>,
}

impl KeyboardWindow {
    /// Opened under the window `above`, or as far down as the display goes.
    pub(crate) fn new(video: &sdl2::VideoSubsystem, title: &str, lamps: Lamps, above: &mut ZoomWindow) -> Result<Self, String> {
        let mut win = ZoomWindow::new(video, &format!("{title} keyboard"), "lk201", (WIDTH, HEIGHT), true)?;
        let screen = above.canvas().window();
        let ((x, y), (w, h)) = (screen.position(), screen.size());
        if let Ok(display) = screen.display_index().and_then(|n| video.display_usable_bounds(n)) {
            const TITLE_BAR: i32 = 32;
            let (mine_w, mine_h) = win.canvas().window().size();
            let at = |want: i32, from: i32, room: u32, size: u32| want.min(from + room as i32 - size as i32).max(from);
            let left = at(x + (w as i32 - mine_w as i32) / 2, display.x(), display.width(), mine_w);
            let top = at(y + h as i32 + TITLE_BAR, display.y() + TITLE_BAR, display.height() - TITLE_BAR as u32, mine_h);
            win.canvas().window_mut().set_position(WindowPos::Positioned(left), WindowPos::Positioned(top));
        }
        Ok(KeyboardWindow { win, keys: layout(), lamps, shown: None })
    }

    pub(crate) fn window_id(&self) -> u32 {
        self.win.id()
    }

    pub(crate) fn win(&mut self) -> &mut ZoomWindow {
        &mut self.win
    }

    /// The window was uncovered or resized: draw it again.
    pub(crate) fn invalidate(&mut self) {
        self.shown = None;
    }

    pub(crate) fn render_if_needed(&mut self, keys: &HostKeys) {
        let now = (keys.held(), self.lamps.lit());
        if self.shown.as_ref() != Some(&now) {
            let mut fb = Framebuffer::new(WIDTH, HEIGHT);
            draw(&mut fb, &self.keys, &now.0, now.1);
            self.win.show(&fb);
            self.shown = Some(now);
        }
    }

    pub(crate) fn click(&mut self, x: i32, y: i32, keys: &mut HostKeys) {
        if let Some(code) = key_at(&self.keys, x, y) {
            keys.press(code);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::decmate_window::lk201_key;
    use crate::console::lamps::{glyph, text_width};

    /// Every key once, SHIFT twice, none over another or off the case, and
    /// a click in the middle of each is that key.
    #[test]
    fn the_whole_keyboard_is_there() {
        let keys = layout();
        let mut codes: Vec<u8> = keys.iter().map(|p| p.code).collect();
        codes.sort();
        assert_eq!(codes.len(), 105, "the LK201's number");
        codes.dedup();
        assert_eq!(codes.len(), 104);
        let mut covered = std::collections::HashSet::new();
        for p in &keys {
            let (x, y, w, h) = p.cap();
            assert!(x >= MARGIN && y >= MARGIN + STRIP && x + w <= WIDTH as i32 - MARGIN && y + h <= HEIGHT as i32 - MARGIN);
            for q in 0..p.size.0 * p.size.1 {
                assert!(covered.insert((p.at.0 + q % p.size.0, p.at.1 + q / p.size.0)), "{:x} is over another", p.code);
            }
            assert_eq!(key_at(&keys, x + w / 2, y + h / 2), Some(p.code));
            assert!(characters(p.code).is_some() || !words(p.code).is_empty() || p.code == key::SPACE, "{:x} is blank", p.code);
        }
        assert_eq!(key_at(&keys, 2, 2), None);
    }

    /// What is in red is what the host's key does, and every key the host
    /// has only under another name says so.
    #[test]
    fn the_red_names_are_true() {
        for p in layout() {
            let Some((scancode, alt, name)) = host_key(p.code) else {
                continue;
            };
            assert_eq!(lk201_key(scancode, false, alt), Some(p.code), "{name}");
        }
        for code in [key::HELP, key::DO, key::F11 + 2, key::F17 + 3, key::PF1, key::FIND, key::INSERT_HERE, key::REMOVE] {
            assert!(host_key(code).is_some(), "{code:x}");
        }
    }

    #[test]
    fn the_words_fit_and_can_be_drawn() {
        for p in layout() {
            let (.., w, h) = p.cap();
            let named = host_key(p.code).map(|(_, alt, name)| if alt { format!("OPT {name}") } else { name.to_string() });
            let lines: Vec<String> = words(p.code).iter().map(|w| w.to_string()).chain(named).collect();
            assert!(lines.len() as i32 * 9 + 5 <= h, "{lines:?}");
            for line in lines {
                assert!(text_width(1, &line) <= w - 2, "{line}");
                assert!(line.chars().all(|c| c == ' ' || glyph(c).is_some()), "{line}");
            }
        }
    }

    #[test]
    fn a_held_key_and_a_lamp_are_lit() {
        let keys = layout();
        let picture = |held: &[u8], lamps| {
            let mut fb = Framebuffer::new(WIDTH, HEIGHT);
            draw(&mut fb, &keys, held, lamps);
            fb
        };
        let count = |fb: &Framebuffer, c: Color| fb.pixels.chunks(4).filter(|p| p[..3] == [c.r, c.g, c.b]).count();
        let idle = picture(&[], 0);
        assert_eq!((count(&idle, HELD), count(&idle, LAMP_ON)), (0, 0));
        let one = picture(&[key::KP_0 + 2], lamp::LOCK);
        assert!(count(&one, HELD) > 1000 && count(&one, LAMP_ON) > 40);
        assert!(count(&picture(&[key::SHIFT], 0), HELD) > 3 * count(&one, HELD) / 2, "both SHIFTs");
        assert_eq!(count(&picture(&[], 0xf), LAMP_ON), 4 * count(&one, LAMP_ON));
    }

    #[test]
    fn the_toggle_needs_its_modifier() {
        assert!(toggles(Scancode::K, if MAC { Mod::RGUIMOD } else { Mod::LALTMOD }));
        assert!(!toggles(Scancode::K, Mod::NOMOD) && !toggles(Scancode::J, HOST_MOD) && !toggles(Scancode::K, HOST_MOD | Mod::LCTRLMOD));
    }
}
