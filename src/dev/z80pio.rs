// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Zilog Z80 PIO, the parallel input/output controller: the Kaypro II's
//! system bitport and its Centronics port.
//!
//! Written from the Z80 PIO technical manual. Two channels, A and B, each
//! a data port and a control port. A control word's low bits say what it
//! is: `xxxx1111` selects the mode in bits 7-6 (0 output, 1 input, 2
//! bidirectional, A only, 3 control), and mode 3 takes the next byte as
//! its direction register, a 1 an input; `xxxx0111` is the interrupt
//! control word -- bit 7 enable, 6 AND rather than OR, 5 active high, 4 a
//! mask follows, the mask a 0 for each line watched; `xxxx0011` sets or
//! clears the interrupt enable alone; and a word with bit 0 clear is the
//! interrupt vector. The chip resets into mode 1, interrupts off.
//!
//! The data port reads what the mode makes of it: in mode 0 the output
//! register, in mode 3 each input line as it stands and each output bit
//! as written, and in modes 1 and 2 the input lines -- strobed in on the
//! chip by the peripheral's ARDY/ASTB handshake, which nothing on the
//! Kaypro drives, so here the lines as they stand. A write always goes to
//! the output register, which drives the lines in modes 0 and 2 and the
//! output bits of mode 3; a line the chip is not driving is the machine's
//! to define (`lines`).
//!
//! The interrupt control words are taken and kept, but the interrupt output
//! is not modelled: nothing on the Kaypro enables a PIO interrupt (its rom
//! writes `0x03`, interrupts off, to every channel it programs), and the
//! handshake lines that would raise one in modes 0-2 go nowhere.

/// The two channels' indices.
pub const A: usize = 0;
pub const B: usize = 1;

#[derive(Clone, Copy, Default)]
struct Channel {
    /// 0 output, 1 input, 2 bidirectional, 3 control.
    mode: u8,
    output: u8,
    /// Mode 3's direction register: a 1 is an input.
    direction: u8,
    /// The lines as the peripheral drives them, for the bits that are
    /// inputs.
    input: u8,
    vector: u8,
    /// The interrupt control word's bits 7-4, and its mask.
    int_control: u8,
    mask: u8,
    /// The next control byte is the direction register, or the mask.
    expect_direction: bool,
    expect_mask: bool,
}

impl Channel {
    fn reset() -> Self {
        Channel { mode: 1, ..Channel::default() }
    }

    /// The bits the chip drives in this mode.
    fn driven(&self) -> u8 {
        match self.mode {
            0 | 2 => 0xff,
            3 => !self.direction,
            _ => 0,
        }
    }
}

pub struct Z80Pio {
    chan: [Channel; 2],
}

impl Default for Z80Pio {
    fn default() -> Self {
        Self::new()
    }
}

impl Z80Pio {
    pub fn new() -> Self {
        Z80Pio { chan: [Channel::reset(); 2] }
    }

    /// A data port read: see the module doc for what each mode returns.
    pub fn read_data(&self, ch: usize) -> u8 {
        let c = &self.chan[ch];
        match c.mode {
            0 => c.output,
            3 => (c.input & c.direction) | (c.output & !c.direction),
            _ => c.input,
        }
    }

    pub fn write_data(&mut self, ch: usize, val: u8) {
        self.chan[ch].output = val;
    }

    /// A control port write.
    pub fn write_control(&mut self, ch: usize, val: u8) {
        let c = &mut self.chan[ch];
        if c.expect_direction {
            c.expect_direction = false;
            c.direction = val;
        } else if c.expect_mask {
            c.expect_mask = false;
            c.mask = val;
        } else if val & 0x0f == 0x0f {
            // B has no bidirectional mode
            c.mode = if ch == B && val >> 6 == 2 { c.mode } else { val >> 6 };
            c.expect_direction = c.mode == 3;
        } else if val & 0x0f == 0x07 {
            c.int_control = val & 0xf0;
            c.expect_mask = val & 0x10 != 0;
        } else if val & 0x0f == 0x03 {
            c.int_control = (c.int_control & 0x7f) | (val & 0x80);
        } else if val & 0x01 == 0 {
            c.vector = val;
        }
    }

    /// Set the lines a peripheral drives into channel `ch`. Only the bits
    /// that are inputs in the channel's mode are read.
    pub fn set_input(&mut self, ch: usize, lines: u8) {
        self.chan[ch].input = lines;
    }

    /// What the chip puts on channel `ch`'s lines: the bits it drives, and
    /// the value of those bits. The rest are high impedance.
    pub fn lines(&self, ch: usize) -> (u8, u8) {
        let c = &self.chan[ch];
        let driven = c.driven();
        (driven, c.output & driven)
    }
}

impl crate::snapshot::Snapshot for Z80Pio {
    fn save(&self, w: &mut crate::snapshot::Writer) {
        for c in &self.chan {
            let Channel { mode, output, direction, input, vector, int_control, mask, expect_direction, expect_mask } =
                c;
            for v in [mode, output, direction, input, vector, int_control, mask] {
                w.u8(*v);
            }
            w.bool(*expect_direction);
            w.bool(*expect_mask);
        }
    }

    fn load(&mut self, r: &mut crate::snapshot::Reader) -> Result<(), String> {
        for c in &mut self.chan {
            for v in [
                &mut c.mode,
                &mut c.output,
                &mut c.direction,
                &mut c.input,
                &mut c.vector,
                &mut c.int_control,
                &mut c.mask,
            ] {
                *v = r.u8()?;
            }
            if c.mode > 3 {
                return Err(format!("z80pio: mode {}", c.mode));
            }
            c.expect_direction = r.bool()?;
            c.expect_mask = r.bool()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Kaypro rom's init table for the bitport: interrupts off, the
    /// latch, mode 3, then bit 3 an input and the rest outputs.
    fn kaypro_bitport() -> Z80Pio {
        let mut pio = Z80Pio::new();
        for (control, val) in [(true, 0x03), (false, 0x81), (true, 0xcf), (true, 0x08)] {
            if control {
                pio.write_control(A, val);
            } else {
                pio.write_data(A, val);
            }
        }
        pio
    }

    /// Reset leaves both channels in mode 1, driving nothing, and a read
    /// gives the lines.
    #[test]
    fn reset_is_input_mode_driving_nothing() {
        let mut pio = Z80Pio::new();
        pio.write_data(A, 0x55);
        assert_eq!(pio.lines(A), (0, 0));
        pio.set_input(A, 0xa5);
        assert_eq!(pio.read_data(A), 0xa5);
    }

    /// Mode 3 drives its output bits and reads its input bits off the
    /// lines and the rest back as written -- the bitport the Kaypro's BIOS
    /// keeps its motor state in.
    #[test]
    fn control_mode_mixes_inputs_and_outputs_by_the_direction_register() {
        let mut pio = kaypro_bitport();
        assert_eq!(pio.lines(A), (0xf7, 0x81));
        pio.set_input(A, 0x08);
        assert_eq!(pio.read_data(A), 0x89);
        pio.set_input(A, 0xf7);
        assert_eq!(pio.read_data(A), 0x81, "only bit 3 comes off the lines");
        pio.write_data(A, 0xc9);
        assert_eq!(pio.read_data(A), 0xc1, "bit 3 written is not bit 3 read");
        assert_eq!(pio.lines(A), (0xf7, 0xc1));
    }

    /// Mode 0 drives every line with the output register and reads it
    /// back: the Centronics port.
    #[test]
    fn output_mode_drives_every_line() {
        let mut pio = Z80Pio::new();
        pio.write_control(A, 0x03);
        pio.write_control(A, 0x0f);
        pio.write_data(A, 0x41);
        assert_eq!(pio.lines(A), (0xff, 0x41));
        assert_eq!(pio.read_data(A), 0x41);
    }

    /// The interrupt control word's mask follows it, and is not taken as
    /// a mode or a vector; a vector is a word with bit 0 clear; B has no
    /// mode 2.
    #[test]
    fn the_words_that_follow_are_not_commands() {
        let mut pio = Z80Pio::new();
        pio.write_control(B, 0x97); // enable, OR, active low, mask follows
        pio.write_control(B, 0x0f); // the mask, not mode 0
        assert_eq!(pio.chan[B].mode, 1);
        assert_eq!((pio.chan[B].int_control, pio.chan[B].mask), (0x90, 0x0f));
        pio.write_control(B, 0x03);
        assert_eq!(pio.chan[B].int_control, 0x10, "enable alone cleared");
        pio.write_control(B, 0x20);
        assert_eq!(pio.chan[B].vector, 0x20);
        pio.write_control(B, 0x8f);
        assert_eq!(pio.chan[B].mode, 1, "no bidirectional B");
        pio.write_control(B, 0xcf);
        pio.write_control(B, 0x0f); // direction, not a mode word
        assert_eq!((pio.chan[B].mode, pio.chan[B].direction), (3, 0x0f));
    }

    /// The state comes back from a snapshot, a half-written mode 3 word
    /// included.
    #[test]
    fn a_snapshot_keeps_a_word_waiting_for_its_direction() {
        use crate::snapshot::Snapshot;
        let mut pio = Z80Pio::new();
        pio.write_control(A, 0xcf);
        pio.write_data(A, 0x81);
        let mut w = crate::snapshot::Writer::new();
        pio.save(&mut w);
        let bytes = w.into_bytes();
        let mut again = Z80Pio::new();
        again.load(&mut crate::snapshot::Reader::new(&bytes)).unwrap();
        again.write_control(A, 0x08);
        assert_eq!(again.lines(A), (0xf7, 0x81));
    }
}
