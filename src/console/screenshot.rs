// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! A window's picture as a PNG file, and the asking for one.
//!
//! The windows belong to the main thread and the `screenshot` command runs
//! on another, so a session sends a [`Request`] to the frontend, which has
//! the window draw itself once more and sends the [`Picture`] back. It is
//! the window's own drawing at its own size: whatever the zoom, on a dense
//! screen or none, with another window over it, and with nothing of the
//! host's around it.
//!
//! The PNG is eight bits of red, green and blue, unfiltered, in one deflate
//! block with the fixed codes. The only repeats looked for are the pixel
//! before and the row above, which is most of what these windows are.

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};

/// Rows of red, green and blue bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

pub struct Request {
    /// Which window, by the name its `-s` token has; the only one if unsaid.
    pub window: Option<String>,
    pub reply: Sender<Result<Picture, String>>,
}

/// A frontend's end of the asking.
pub struct Desk {
    tx: Sender<Request>,
    rx: Receiver<Request>,
}

impl Default for Desk {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Desk { tx, rx }
    }
}

impl Desk {
    pub fn sender(&self) -> Sender<Request> {
        self.tx.clone()
    }

    pub fn next(&self) -> Option<Request> {
        self.rx.try_recv().ok()
    }
}

/// Whether a word could be a window's name, on some machine.
pub fn is_window_name(word: &str) -> bool {
    matches!(word, "panel" | "panel8e" | "tape" | "vt100" | "screen" | "keyboard")
        || word.strip_prefix("tty").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
}

/// Which of the windows open was asked for.
pub fn pick(open: &[String], asked: Option<&str>) -> Result<usize, String> {
    match asked {
        Some(name) => open
            .iter()
            .position(|o| o == name)
            .ok_or_else(|| format!("no {name} window is open: there is {}", open.join(", "))),
        None if open.len() == 1 => Ok(0),
        None => Err(format!("which window? {}", open.join(", "))),
    }
}

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

impl Picture {
    /// Into the file at `path`, over an older picture but over nothing else.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let failed = |e: std::io::Error| format!("{}: {e}", path.display());
        match std::fs::read(path) {
            Ok(old) if !old.starts_with(SIGNATURE) => {
                return Err(format!("{}: there already, and not a PNG", path.display()));
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failed(e)),
            _ => {}
        }
        std::fs::write(path, self.png()).map_err(failed)
    }

    pub fn png(&self) -> Vec<u8> {
        let mut header = [self.width.to_be_bytes(), self.height.to_be_bytes()].concat();
        header.extend([8, 2, 0, 0, 0]);
        let stride = self.width as usize * 3;
        let mut rows = Vec::with_capacity((stride + 1) * self.height as usize);
        for row in self.rgb.chunks_exact(stride.max(1)) {
            // each begins with its filter, none
            rows.push(0);
            rows.extend(row);
        }
        let mut out = SIGNATURE.to_vec();
        for (kind, data) in [(b"IHDR", &header), (b"IDAT", &zlib(&rows, stride + 1)), (b"IEND", &Vec::new())] {
            out.extend((data.len() as u32).to_be_bytes());
            let body = [&kind[..], data].concat();
            out.extend(&body);
            out.extend(crc32(&body).to_be_bytes());
        }
        out
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, &b| {
        (0..8).fold(crc ^ b as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 })
    })
}

fn adler32(bytes: &[u8]) -> u32 {
    let (a, b) = bytes.iter().fold((1u32, 0u32), |(a, b), &x| {
        let a = (a + x as u32) % 65521;
        (a, (b + a) % 65521)
    });
    b << 16 | a
}

/// Deflate's bits, the first in the lowest.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u32,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, bits: u32) {
        self.held |= value << self.count;
        self.count += bits;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    /// A Huffman code, whose first bit is its highest.
    fn code(&mut self, code: u32, bits: u32) {
        self.put(code.reverse_bits() >> (32 - bits), bits);
    }

    /// A literal, or a length's symbol, by the fixed code (RFC 1951, 3.2.6).
    fn symbol(&mut self, s: u32) {
        match s {
            0..=143 => self.code(0x30 + s, 8),
            144..=255 => self.code(0x190 + s - 144, 9),
            256..=279 => self.code(s - 256, 7),
            _ => self.code(0xc0 + s - 280, 8),
        }
    }

    /// A copy of `length` bytes, 3 to 258, from `distance` back.
    fn copy(&mut self, length: usize, distance: usize) {
        if length == 258 {
            self.symbol(285);
        } else {
            // four symbols to each number of extra bits, from 8 on
            let n = length as u32 - 3;
            let extra = n.checked_ilog2().unwrap_or(0).saturating_sub(2);
            self.symbol(257 + 4 * extra + (n >> extra));
            self.put(n & ((1 << extra) - 1), extra);
        }
        let n = distance as u32 - 1;
        let extra = n.checked_ilog2().unwrap_or(0).saturating_sub(1);
        self.code(2 * extra + (n >> extra), 5);
        self.put(n & ((1 << extra) - 1), extra);
    }
}

/// `bytes` as a zlib stream, `row` being how far back the row above is.
fn zlib(bytes: &[u8], row: usize) -> Vec<u8> {
    let mut bits = Bits { out: vec![0x78, 0x01], ..Bits::default() };
    // the last block, and its codes the fixed ones
    bits.put(0b011, 3);
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..bytes.len().min(at + 258)];
        let same = |back: usize| {
            if back > at || back > 32768 {
                return (0, back);
            }
            (rest.iter().zip(&bytes[at - back..]).take_while(|(a, b)| a == b).count(), back)
        };
        let (length, back) = same(3).max(same(row));
        if length >= 3 {
            bits.copy(length, back);
            at += length;
        } else {
            bits.symbol(bytes[at] as u32);
            at += 1;
        }
    }
    bits.symbol(256);
    bits.put(0, 7);
    bits.out.extend(adler32(bytes).to_be_bytes());
    bits.out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Undo [`zlib`], by the tables of RFC 1951.
    fn unzlib(data: &[u8]) -> Vec<u8> {
        const LENGTHS: [usize; 29] =
            [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
        const LENGTH_EXTRA: [usize; 29] =
            [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
        const DISTANCES: [usize; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
            8193, 12289, 16385, 24577,
        ];
        let mut at = 16;
        let mut bit = || {
            at += 1;
            (data[(at - 1) / 8] >> ((at - 1) % 8) & 1) as usize
        };
        assert_eq!((bit(), bit(), bit()), (1, 1, 0));
        let mut out: Vec<u8> = Vec::new();
        loop {
            let mut code = (0..7).fold(0, |c, _| c << 1 | bit());
            let symbol = if code < 24 {
                256 + code
            } else {
                code = code << 1 | bit();
                match code {
                    0x30..=0xbf => code - 0x30,
                    0xc0..=0xc7 => 280 + code - 0xc0,
                    _ => 144 + (code << 1 | bit()) - 0x190,
                }
            };
            match symbol {
                0..=255 => out.push(symbol as u8),
                256 => return out,
                _ => {
                    let mut number = |bits: usize| (0..bits).fold(0, |n, i| n | bit() << i);
                    let length = LENGTHS[symbol - 257] + number(LENGTH_EXTRA[symbol - 257]);
                    let d = (0..5).fold(0, |c, _| c << 1 | number(1));
                    let back = DISTANCES[d] + number((d / 2).saturating_sub(1));
                    for _ in 0..length {
                        out.push(out[out.len() - back]);
                    }
                }
            }
        }
    }

    /// Runs of every length, at distances on both sides of every power of
    /// two a row can be.
    #[test]
    fn what_is_squeezed_comes_back() {
        for row in [1, 2, 4, 5, 6, 7, 8, 9, 13, 24, 33, 100, 257, 1025, 2545, 6145, 8193, 20000, 32768, 40000] {
            let mut bytes = Vec::new();
            for n in 0..300usize {
                bytes.extend([(n * 7) as u8, (n * 13) as u8, 0xff - n as u8]);
                bytes.extend([[1, 2, 3], [250, 9, 160]][n % 2].iter().cycle().take(n));
            }
            bytes.extend_from_within(..);
            let squeezed = zlib(&bytes, row);
            assert_eq!(unzlib(&squeezed), bytes, "rows of {row}");
            assert!(squeezed.len() < bytes.len() / 4);
            assert_eq!(squeezed[squeezed.len() - 4..], adler32(&bytes).to_be_bytes());
        }
    }

    #[test]
    fn a_png_is_its_chunks() {
        // the checks' own published values
        assert_eq!((crc32(b"123456789"), adler32(b"Wikipedia")), (0xcbf4_3926, 0x11e6_0398));
        let picture = Picture { width: 2, height: 2, rgb: (1..=12).collect() };
        let png = picture.png();
        assert_eq!(&png[..33], b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x02\x08\x02\0\0\0\xfd\xd4\x9a\x73");
        let length = u32::from_be_bytes(png[33..37].try_into().unwrap()) as usize;
        assert_eq!(&png[37..41], b"IDAT");
        assert_eq!(unzlib(&png[41..41 + length]), [0, 1, 2, 3, 4, 5, 6, 0, 7, 8, 9, 10, 11, 12]);
        assert_eq!(&png[45 + length..], b"\0\0\0\0IEND\xae\x42\x60\x82");
    }

    #[test]
    fn a_picture_goes_over_an_older_one_only() {
        let dir = std::env::temp_dir().join(format!("emu-screenshot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let picture = Picture { width: 1, height: 1, rgb: vec![1, 2, 3] };
        let (new, disk) = (dir.join("a.png"), dir.join("disk.img"));
        std::fs::write(&disk, "a disk").unwrap();
        assert_eq!((picture.save(&new), picture.save(&new)), (Ok(()), Ok(())));
        assert!(picture.save(&disk).unwrap_err().ends_with("not a PNG"));
        assert_eq!(std::fs::read(&disk).unwrap(), b"a disk");
        assert!(picture.save(&dir.join("no/such.png")).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_window_is_named_when_there_is_a_choice() {
        let open = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(pick(&open(&["screen"]), None), Ok(0));
        assert_eq!(pick(&open(&["panel", "vt100"]), None), Err("which window? panel, vt100".into()));
        assert_eq!(pick(&open(&["panel", "vt100"]), Some("vt100")), Ok(1));
        assert_eq!(pick(&open(&["panel", "vt100"]), Some("tape")), Err("no tape window is open: there is panel, vt100".into()));
        assert!(["panel", "panel8e", "tty", "tty2", "tape", "vt100", "screen"].iter().all(|n| is_window_name(n)));
        assert!(["my", "ttys", "panel.png", ""].iter().all(|n| !is_window_name(n)));
    }
}
