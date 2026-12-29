// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The strip under the DECmate II's screen: a block for each drive, with a
//! light, what is in it, and the track while it is at work; and a button that
//! resets the machine.
//!
//! It is nothing the machine had, whose drives were in a box beside it.
//! [`DriveLights`] is the controllers' side, written on the cpu thread when
//! an access begins and ends and when a disk changes; [`DriveStrip`] is the
//! window's, and draws it. A `*` is a disk in memory that has been written
//! to since it went in or was last saved, which is lost with the machine.

use super::surface::{Color, Framebuffer, Surface};
use super::vt100_font::{GLYPHS, GLYPH_H, GLYPH_W};
use super::DiskImage;
use crate::dev::wd1793::drive_letter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The four diskette drives, and the hard disk's place after them.
pub const HARD_DISK: usize = 4;
const PLACES: usize = HARD_DISK + 1;

/// What a drive's heads are doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

#[derive(Clone, Debug, PartialEq)]
struct Disk {
    path: PathBuf,
    unsaved: bool,
}

#[derive(Clone, Default)]
struct Drive {
    /// The machine has it.
    fitted: bool,
    disk: Option<Disk>,
    /// The seek, the wait for the sector and the sector.
    busy: bool,
    /// The last access and its track, and how many there have been, by which
    /// one shorter than a frame is seen.
    last: Option<(Access, u16)>,
    accesses: u64,
}

#[derive(Default)]
struct Lights {
    drives: [Drive; PLACES],
    /// Why the machine would not take a disk.
    refusal: Option<String>,
}

/// The drives as their controllers have them.
#[derive(Clone, Default)]
pub struct DriveLights(Arc<Mutex<Lights>>);

impl DriveLights {
    fn with<T>(&self, f: impl FnOnce(&mut Lights) -> T) -> T {
        f(&mut self.0.lock().unwrap())
    }

    /// The machine has this drive, and this is in it.
    pub fn show(&self, drive: usize, disk: Option<&DiskImage>) {
        let disk = disk.map(|i| Disk { path: i.path.clone(), unsaved: i.is_unsaved() });
        self.with(|l| {
            l.drives[drive].fitted = true;
            l.drives[drive].disk = disk;
        });
    }

    pub fn begin(&self, drive: usize, access: Access, track: u16) {
        self.with(|l| {
            let d = &mut l.drives[drive];
            (d.busy, d.last) = (true, Some((access, track)));
            d.accesses += 1;
        });
    }

    pub fn end(&self, drive: usize) {
        self.with(|l| l.drives[drive].busy = false);
    }

    pub fn refuse(&self, why: String) {
        self.with(|l| l.refusal = Some(why));
    }
}

/// How long a light stays on, for an access shorter than that.
const AFTERGLOW: Duration = Duration::from_millis(100);
/// How long a notice is up, and a second click is an answer to it.
const NOTICE: Duration = Duration::from_secs(8);

/// What there is to see of a drive.
#[derive(Debug, PartialEq)]
struct Block {
    drive: usize,
    disk: Option<Disk>,
    light: Option<(Access, u16)>,
}

/// What there is to click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Drive(usize),
    Reset,
}

pub struct DriveStrip {
    lights: DriveLights,
    /// Each drive's accesses when last looked at, and when its light may go out.
    seen: [(u64, Option<Instant>); PLACES],
    blocks: Vec<Block>,
    /// In place of the blocks, until then.
    notice: Option<(String, Instant)>,
    /// What the notice asks to have clicked again.
    asked: Option<Spot>,
}

const PAPER: Color = Color::RGB(0x20, 0x22, 0x24);
const RULE: Color = Color::RGB(0x3c, 0x40, 0x44);
const TEXT: Color = Color::RGB(0xc0, 0xc6, 0xc8);
const DIM: Color = Color::RGB(0x70, 0x76, 0x7a);
const WARNING: Color = Color::RGB(0xff, 0xb8, 0x40);
const BUTTON_FACE: Color = Color::RGB(0x44, 0x49, 0x4d);
const LIGHT_OFF: Color = Color::RGB(0x38, 0x3c, 0x3e);
const READING: Color = Color::RGB(0x40, 0xe0, 0x60);
const WRITING: Color = Color::RGB(0xff, 0xa0, 0x20);

/// A block's margin, its light, and where its text begins.
const PAD: usize = 6;
const LIGHT: usize = 8;
const TEXT_X: usize = PAD + LIGHT + 6;
/// The button's part of a strip as wide as the window.
const BUTTON: usize = 52;
const RESET: &str = "RESET";

impl DriveStrip {
    pub const HEIGHT: u32 = 28;

    pub fn new(lights: DriveLights) -> Self {
        DriveStrip { lights, seen: Default::default(), blocks: Vec::new(), notice: None, asked: None }
    }

    /// Look at the drives again. Whether there is anything new to draw.
    pub fn update(&mut self, now: Instant) -> bool {
        let (drives, refusal) = self.lights.with(|l| (l.drives.clone(), l.refusal.take()));
        let mut changed = false;
        if let Some(why) = refusal {
            self.say(why, now);
            changed = true;
        }
        // the disk asked about may have been saved since
        let settled = match self.asked {
            Some(Spot::Drive(d)) => !drives[d].disk.as_ref().is_some_and(|d| d.unsaved),
            _ => false,
        };
        if settled || self.notice.as_ref().is_some_and(|(_, until)| now >= *until) {
            (self.notice, self.asked) = (None, None);
            changed = true;
        }
        let mut blocks = Vec::new();
        for (drive, d) in drives.into_iter().enumerate().filter(|(_, d)| d.fitted) {
            let (seen, until) = &mut self.seen[drive];
            if std::mem::replace(seen, d.accesses) != d.accesses {
                *until = Some(now + AFTERGLOW);
            }
            let lit = d.busy || until.is_some_and(|t| now < t);
            blocks.push(Block { drive, disk: d.disk, light: d.last.filter(|_| lit) });
        }
        changed |= blocks != self.blocks;
        self.blocks = blocks;
        changed
    }

    /// Put a line up in the blocks' place for a while.
    pub fn say(&mut self, what: String, now: Instant) {
        self.notice = Some((what, now + NOTICE));
        self.asked = None;
    }

    /// Whether this is the second click on a spot, the first having been
    /// answered with `question`, which this puts up if it is the first.
    fn confirmed(&mut self, spot: Spot, question: String, now: Instant) -> bool {
        let second = self.asked == Some(spot) && self.notice.as_ref().is_some_and(|(_, until)| now < *until);
        if second {
            (self.notice, self.asked) = (None, None);
        } else {
            self.say(question, now);
            self.asked = Some(spot);
        }
        second
    }

    /// Whether to reset, which ends whatever is running: at the second click.
    pub fn may_reset(&mut self, now: Instant) -> bool {
        self.confirmed(Spot::Reset, "Click RESET again to restart the machine, with the disks that are in".into(), now)
    }

    /// Whether the disk in a drive may be taken out: it is saved, or this is
    /// the second time of asking. The first is answered with a notice.
    pub fn may_take_out(&mut self, drive: usize, now: Instant) -> bool {
        if !self.is_unsaved(drive) {
            (self.notice, self.asked) = (None, None);
            return true;
        }
        let letter = drive_letter(drive);
        let how = format!("savedisk {} FILE", letter.to_ascii_lowercase());
        let question = format!("Drive {letter} has unsaved changes: click again to lose them, or keep them at emu> with {how}");
        self.confirmed(Spot::Drive(drive), question, now)
    }

    /// Whether a drive has something in it, as it is now and not as it was
    /// last drawn.
    pub fn has_disk(&self, drive: usize) -> bool {
        self.lights.with(|l| l.drives[drive].disk.is_some())
    }

    /// Whether that would lose something by coming out.
    pub fn is_unsaved(&self, drive: usize) -> bool {
        self.lights.with(|l| l.drives[drive].disk.as_ref().is_some_and(|d| d.unsaved))
    }

    /// The lights that are on, each with its access and track.
    pub fn lit(&self) -> Vec<(usize, Access, u16)> {
        self.blocks.iter().filter_map(|b| b.light.map(|(access, track)| (b.drive, access, track))).collect()
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|(what, _)| what.as_str())
    }

    /// What is at this column of a strip so wide.
    pub fn spot_at(&self, x: i32, width: u32) -> Option<Spot> {
        let (x, edges) = (x.max(0) as usize, self.edges(width as usize));
        if (edges[self.blocks.len()]..width as usize).contains(&x) {
            return Some(Spot::Reset);
        }
        let n = edges.windows(2).position(|e| (e[0]..e[1]).contains(&x))?;
        Some(Spot::Drive(self.blocks[n].drive))
    }

    /// What a drive has, whole, for the window's title.
    pub fn describe(&self, drive: usize) -> String {
        let name = if drive == HARD_DISK { "Hard disk".to_string() } else { format!("Drive {}", drive_letter(drive)) };
        let hands = if drive == HARD_DISK { "" } else { " (click to change, right-click to eject)" };
        match self.blocks.iter().find(|b| b.drive == drive).and_then(|b| b.disk.as_ref()) {
            Some(d) => format!("{name}: {}{}{hands}", d.path.display(), if d.unsaved { ", changes not saved" } else { "" }),
            None => format!("{name}: empty (click to put a diskette in)"),
        }
    }

    /// Where the blocks begin, and the button after the last: the diskettes'
    /// alike, and the hard disk's, with a longer name to it, a little wider.
    fn edges(&self, width: usize) -> Vec<usize> {
        let n = self.blocks.len();
        let has_hard_disk = self.blocks.last().is_some_and(|b| b.drive == HARD_DISK);
        let blocks = width - width * BUTTON / 848;
        let each = if has_hard_disk { width * 154 / 848 } else { blocks / n.max(1) };
        (0..n).map(|b| b * each).chain([blocks]).collect()
    }

    /// The strip, as wide as the picture it goes under.
    pub fn render(&self, width: u32) -> Framebuffer {
        let mut fb = Framebuffer::new(width, Self::HEIGHT);
        fb.clear(PAPER);
        fb.fill_rect(0, 0, width, 1, RULE);
        if let Some((what, _)) = &self.notice {
            text(&mut fb, PAD, &fit(what, (width as usize - 2 * PAD) / GLYPH_W), WARNING);
            return fb;
        }
        let edges = self.edges(width as usize);
        for (n, block) in self.blocks.iter().enumerate() {
            let (left, right) = (edges[n], edges[n + 1]);
            if n > 0 {
                fb.fill_rect(left as i32, 6, 1, Self::HEIGHT - 12, RULE);
            }
            let color = match block.light {
                None => LIGHT_OFF,
                Some((Access::Read, _)) => READING,
                Some((Access::Write, _)) => WRITING,
            };
            let top = (Self::HEIGHT as usize - LIGHT) / 2;
            fb.fill_rect((left + PAD) as i32, top as i32, LIGHT as u32, LIGHT as u32, color);
            let (label, track_room) = if block.drive == HARD_DISK { ("HD".to_string(), 5) } else { (drive_letter(block.drive).to_string(), 4) };
            let at = left + TEXT_X;
            text(&mut fb, at, &label, TEXT);
            let at = at + (label.len() + 1) * GLYPH_W;
            // the track's place is kept when there is none, so the name stays put
            let room = ((right - at) / GLYPH_W).saturating_sub(track_room);
            match &block.disk {
                None => text(&mut fb, at, "-", DIM),
                Some(disk) => {
                    let name = name_of(&disk.path, block.drive, room);
                    let name = if disk.unsaved { format!("{}*", fit(&name, room - 1)) } else { fit(&name, room) };
                    text(&mut fb, at, &name, if disk.unsaved { WARNING } else { TEXT });
                }
            }
            if let Some((_, track)) = block.light {
                let track = format!("T{track}");
                text(&mut fb, right - track.len() * GLYPH_W - 4, &track, DIM);
            }
        }
        let left = edges[self.blocks.len()] + 2;
        let face = width as usize - left - 3;
        fb.fill_rect(left as i32, 5, face as u32, Self::HEIGHT - 9, BUTTON_FACE);
        text(&mut fb, left + (face - RESET.len() * GLYPH_W) / 2, RESET, TEXT);
        fb
    }
}

/// A disk's file without its extension, or the `decmate2-` that all of
/// DEC's begin with here; a hard disk has that if there is room.
fn name_of(path: &Path, drive: usize, room: usize) -> String {
    let stem = path.file_stem().unwrap_or(path.as_os_str()).to_string_lossy();
    if drive == HARD_DISK && stem.chars().count() < room {
        return stem.into_owned();
    }
    stem.strip_prefix("decmate2-").filter(|rest| !rest.is_empty()).unwrap_or(&stem).to_string()
}

/// `what`, with its end cut off if it is longer than this.
fn fit(what: &str, room: usize) -> String {
    if what.chars().count() <= room {
        return what.to_string();
    }
    what.chars().take(room.saturating_sub(1)).chain(['~']).collect()
}

fn text(fb: &mut Framebuffer, x: usize, what: &str, color: Color) {
    let y = (DriveStrip::HEIGHT as usize - GLYPH_H) / 2 + 1;
    for (n, c) in what.chars().enumerate() {
        let code = if (' '..='~').contains(&c) { c } else { '?' };
        for (row, dots) in GLYPHS[code as usize - 0x20].iter().enumerate() {
            for dot in (0..GLYPH_W).filter(|dot| dots & 0x80 >> dot != 0) {
                fb.fill_rect((x + n * GLYPH_W + dot) as i32, (y + row) as i32, 1, 1, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(name: &str) -> DiskImage {
        DiskImage::in_memory(name.into(), vec![0; 1024], false)
    }

    fn colors(strip: &DriveStrip, width: u32) -> Vec<Color> {
        let fb = strip.render(width);
        // the middle of each light
        let edges = strip.edges(width as usize);
        let at = |x: usize| {
            let o = (DriveStrip::HEIGHT as usize / 2 * width as usize + x + PAD + LIGHT / 2) * 4;
            Color::RGB(fb.pixels[o], fb.pixels[o + 1], fb.pixels[o + 2])
        };
        edges[..edges.len() - 1].iter().map(|x| at(*x)).collect()
    }

    fn strip(hard_disk: bool) -> (DriveLights, DriveStrip) {
        let lights = DriveLights::default();
        (0..HARD_DISK).for_each(|d| lights.show(d, None));
        if hard_disk {
            lights.show(HARD_DISK, Some(&disk("disks/decmate2-hd.img")));
        }
        (lights.clone(), DriveStrip::new(lights))
    }

    #[test]
    fn a_light_is_on_for_the_access_and_long_enough_to_see() {
        let (lights, mut s) = strip(false);
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        assert!(s.update(start) && !s.update(start), "drawn once");
        assert_eq!(colors(&s, 848), [LIGHT_OFF; 4]);
        lights.begin(1, Access::Read, 42);
        assert!(s.update(after(10)));
        assert_eq!(colors(&s, 848), [LIGHT_OFF, READING, LIGHT_OFF, LIGHT_OFF]);
        // for as long as the seek takes
        assert!(!s.update(after(900)));
        lights.end(1);
        assert!(s.update(after(910)));
        assert_eq!(colors(&s, 848), [LIGHT_OFF; 4]);
        // begun and over between two looks
        lights.begin(3, Access::Write, 7);
        lights.end(3);
        s.update(after(1000));
        assert_eq!(colors(&s, 1368)[3], WRITING, "on a picture of any width");
        assert_eq!(s.blocks[3].light, Some((Access::Write, 7)));
        assert!(!s.update(after(1099)) && s.update(after(1100)));
        assert_eq!(colors(&s, 848), [LIGHT_OFF; 4]);
    }

    #[test]
    fn a_click_finds_its_drive() {
        let (_, mut s) = strip(false);
        s.update(Instant::now());
        let at = |s: &DriveStrip, x| s.spot_at(x, 848);
        let drive = |d| Some(Spot::Drive(d));
        assert_eq!([0, 198, 199, 795].map(|x| at(&s, x)), [drive(0), drive(0), drive(1), drive(3)]);
        assert_eq!([796, 847, 848].map(|x| at(&s, x)), [Some(Spot::Reset), Some(Spot::Reset), None]);
        let (_, mut s) = strip(true);
        s.update(Instant::now());
        assert_eq!([153, 154, 615, 616, 795].map(|x| at(&s, x)), [drive(0), drive(1), drive(3), drive(4), drive(4)]);
        assert_eq!(at(&s, 796), Some(Spot::Reset));
    }

    /// An unsaved disk is not taken out on the first click, but on the next
    /// on the same drive while the notice is up.
    #[test]
    fn unsaved_changes_are_asked_about() {
        let (lights, mut s) = strip(false);
        let start = Instant::now();
        let mut written = disk("a.td0");
        lights.show(0, Some(&written));
        assert!(s.may_take_out(0, start) && s.notice().is_none(), "nothing written");
        written.write_at(0, &[1]).unwrap();
        for drive in [0, 1] {
            lights.show(drive, Some(&written));
        }
        assert!(!s.may_take_out(0, start));
        assert!(s.notice().unwrap().contains("savedisk a FILE"));
        assert!(!s.may_take_out(1, start), "the other drive's was not the one asked about");
        assert!(!s.may_take_out(0, start) && s.may_take_out(0, start) && s.notice().is_none());
        assert!(!s.may_take_out(0, start), "each time");
        assert!(!s.may_take_out(0, start + NOTICE), "too late to be an answer");
        // another notice is not a question
        s.say("something else".into(), start);
        assert!(!s.may_take_out(0, start));
        s.update(start);
        assert!(s.notice().is_some());
        written.mark_saved();
        lights.show(0, Some(&written));
        assert!(s.update(start) && s.notice().is_none(), "nothing left to ask");
        assert!(s.may_take_out(0, start));
    }

    #[test]
    fn a_reset_takes_two_clicks() {
        let (lights, mut s) = strip(false);
        let start = Instant::now();
        assert!(!s.may_reset(start));
        s.update(start);
        assert!(s.notice().unwrap().contains("RESET again"), "and stays up");
        assert!(s.may_reset(start) && s.notice().is_none());
        assert!(!s.may_reset(start) && !s.may_reset(start + NOTICE), "too late");
        assert!(s.update(start + 2 * NOTICE) && s.notice().is_none());
        // a click on a drive in between is another question, or none
        let mut written = disk("a.td0");
        written.write_at(0, &[1]).unwrap();
        lights.show(0, Some(&written));
        assert!(!s.may_reset(start) && !s.may_take_out(0, start) && !s.may_reset(start) && s.may_reset(start));
        assert!(!s.may_reset(start) && s.may_take_out(1, start) && !s.may_reset(start));
    }

    #[test]
    fn a_notice_goes_away() {
        let (lights, mut s) = strip(false);
        let start = Instant::now();
        s.update(start);
        lights.refuse("x.img: no diskette".into());
        assert!(s.update(start) && s.notice() == Some("x.img: no diskette"));
        assert!(!s.update(start + NOTICE / 2) && s.update(start + NOTICE) && s.notice().is_none());
    }

    #[test]
    fn names_are_cut_to_fit() {
        let name = |path: &str, drive, room| fit(&name_of(Path::new(path), drive, room), room);
        assert_eq!(name("disks/decmate2-os278.td0", 0, 12), "os278");
        assert_eq!(name("disks/decmate2-wpsreference.td0", 0, 12), "wpsreference");
        assert_eq!(name("a/documents of mine.rx50", 1, 12), "documents o~");
        assert_eq!(name("disks/decmate2-hd.img", HARD_DISK, 12), "decmate2-hd");
        assert_eq!(name("disks/decmate2-wps-hd.img", HARD_DISK, 12), "wps-hd");
        assert_eq!(name("decmate2-.td0", 0, 12), "decmate2-");
    }

    #[test]
    fn a_drive_is_described_whole() {
        let (lights, mut s) = strip(true);
        let mut written = disk("disks/a.td0");
        written.write_at(5, &[1]).unwrap();
        lights.show(2, Some(&written));
        s.update(Instant::now());
        assert_eq!(s.describe(1), "Drive B: empty (click to put a diskette in)");
        assert_eq!(s.describe(2), "Drive C: disks/a.td0, changes not saved (click to change, right-click to eject)");
        assert_eq!(s.describe(HARD_DISK), "Hard disk: disks/decmate2-hd.img");
    }
}
