// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! Teledisk's floppy images, `.td0`: how many of DEC's diskettes were saved.
//!
//! A header, perhaps a comment, and then the tracks, each its sectors with
//! their IDs as the drive read them and their data packed one of three ways.
//! There is no published description; this is the format as Dave Dunfield's
//! notes have it, and each of its checks is made. The kind squeezed once
//! more as a whole, which begins `td`, is refused.

pub struct Sector {
    pub cylinder: u8,
    pub head: u8,
    pub number: u8,
    pub data: Vec<u8>,
}

/// Whether a file is one of these, of either kind.
pub fn is_teledisk(bytes: &[u8]) -> bool {
    bytes.len() > 12 && matches!(&bytes[..3], b"TD\0" | b"td\0")
}

/// The checks' own sixteen bits, of which some places keep only eight.
fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |crc, &b| {
        (0..8).fold(crc ^ (b as u16) << 8, |c, _| if c & 0x8000 != 0 { c << 1 ^ 0xa097 } else { c << 1 })
    })
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if n > self.0.len() {
            return Err("a Teledisk image cut short".into());
        }
        let (taken, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(taken)
    }

    fn word(&mut self) -> Result<usize, String> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
    }
}

/// The disk's sectors, in the order they passed the head.
pub fn read(bytes: &[u8]) -> Result<Vec<Sector>, String> {
    let mut r = Reader(bytes);
    let header = r.take(10)?;
    if &header[..2] != b"TD" {
        return Err("a Teledisk image with advanced compression: save it again without".into());
    }
    if r.word()? != crc(header) as usize {
        return Err("a Teledisk image whose header fails its check".into());
    }
    if header[7] & 0x80 != 0 {
        let check = r.word()?;
        let body = r.0;
        let length = r.word()?;
        r.take(6 + length)?;
        if crc(&body[..8 + length]) as usize != check {
            return Err("a Teledisk image whose comment fails its check".into());
        }
    }
    let mut sectors = Vec::new();
    loop {
        let track = r.0;
        let count = r.take(1)?[0];
        if count == 0xff {
            return Ok(sectors);
        }
        if crc(&track[..3.min(track.len())]) as u8 != r.take(3)?[2] {
            return Err("a Teledisk image with a track that fails its check".into());
        }
        for _ in 0..count {
            let id = r.take(6)?;
            let (cylinder, head, number, size, flags, check) = (id[0], id[1], id[2], id[3], id[4], id[5]);
            // an ID with no data after it, or space DOS had not allocated
            if flags & 0x30 != 0 {
                continue;
            }
            let length = r.word()?;
            let data = unpack(r.take(length)?, 128 << (size & 7))?;
            if crc(&data) as u8 != check {
                return Err(format!("a Teledisk image whose track {cylinder} sector {number} fails its check"));
            }
            sectors.push(Sector { cylinder, head, number, data });
        }
    }
}

/// A sector's data: as it is, a pair of bytes repeated, or runs of either.
fn unpack(packed: &[u8], size: usize) -> Result<Vec<u8>, String> {
    let mut r = Reader(packed);
    let mut data = Vec::with_capacity(size);
    let kind = r.take(1)?[0];
    while !r.0.is_empty() {
        match kind {
            0 => data.extend(r.take(r.0.len())?),
            1 => {
                let times = r.word()?;
                data.extend(r.take(2)?.repeat(times));
            }
            2 => {
                let (pairs, n) = (r.take(1)?[0] as usize, r.take(1)?[0] as usize);
                if pairs == 0 {
                    data.extend(r.take(n)?);
                } else {
                    data.extend(r.take(2 * pairs)?.repeat(n));
                }
            }
            _ => return Err(format!("a Teledisk sector packed in way {kind}")),
        }
        if data.len() > size {
            break;
        }
    }
    if data.len() != size {
        return Err(format!("a Teledisk sector of {} bytes, not {size}", data.len()));
    }
    Ok(data)
}

/// A whole image, its sectors' data packed as `(way, bytes)`.
#[cfg(test)]
pub fn image(comment: &str, tracks: &[Vec<(u8, u8, Vec<u8>)>]) -> Vec<u8> {
    let mut out = b"TD\0\x57\x15\0\x02\0\0\x01".to_vec();
    out[7] = if comment.is_empty() { 0 } else { 0x80 };
    out.extend(crc(&out).to_le_bytes());
    if !comment.is_empty() {
        let mut body = (comment.len() as u16).to_le_bytes().to_vec();
        body.extend([84, 7, 19, 21, 2, 0]);
        body.extend(comment.bytes());
        out.extend(crc(&body).to_le_bytes());
        out.extend(body);
    }
    for (cylinder, sectors) in tracks.iter().enumerate() {
        let id = [sectors.len() as u8, cylinder as u8, 0];
        out.extend(id);
        out.push(crc(&id) as u8);
        for (number, way, packed) in sectors {
            let mut whole = vec![*way];
            whole.extend(packed);
            let check = unpack(&whole, 512).map_or(0, |d| crc(&d) as u8);
            out.extend([cylinder as u8, 0, *number, 2, 0, check]);
            out.extend((whole.len() as u16).to_le_bytes());
            out.extend(whole);
        }
    }
    out.push(0xff);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_way_of_packing_comes_out() {
        let plain: Vec<u8> = (0..512).map(|n| (n * 7) as u8).collect();
        let mut runs = vec![0, 4, 1, 2, 3, 4, 1, 100, 5, 6, 2, 77];
        runs.extend([7, 8, 9, 10]);
        let track = vec![(1, 0, plain.clone()), (2, 1, vec![0, 1, 0xab, 0xcd]), (3, 2, runs)];
        let bytes = image("a comment", &[track.clone(), vec![(9, 0, plain.clone())]]);
        assert!(is_teledisk(&bytes));
        let sectors = read(&bytes).unwrap();
        let ids: Vec<_> = sectors.iter().map(|s| (s.cylinder, s.head, s.number)).collect();
        assert_eq!(ids, [(0, 0, 1), (0, 0, 2), (0, 0, 3), (1, 0, 9)]);
        assert_eq!(sectors[0].data, plain);
        assert_eq!(sectors[1].data, [0xab, 0xcd].repeat(256));
        assert_eq!(sectors[2].data, [vec![1, 2, 3, 4], [5, 6].repeat(100), [7, 8, 9, 10].repeat(77)].concat());
        assert_eq!(read(&image("", &[track])).unwrap().len(), 3, "no comment");

        // one byte wrong anywhere that is checked, and any cut
        for at in [4, 25, 32, 60, bytes.len() - 100] {
            let mut bad = bytes.clone();
            bad[at] ^= 1;
            assert!(read(&bad).is_err(), "byte {at}");
        }
        assert!((0..bytes.len()).all(|n| read(&bytes[..n]).is_err()));
        let squeezed = [b"td", &bytes[2..]].concat();
        assert!(is_teledisk(&squeezed) && read(&squeezed).err().unwrap().contains("advanced"));
    }

    /// The check's value is from the header of one of DEC's diskettes.
    #[test]
    fn a_sector_may_be_marked_and_may_have_no_data() {
        assert_eq!(crc(b"TD\0\x57\x15\0\x02\x80\0\x01"), 0xf3ee);
        let mut bytes = image("", &[vec![(1, 0, vec![7; 512])]]);
        let flags = 12 + 4 + 4;
        bytes[flags] = 0x07;
        assert_eq!(read(&bytes).unwrap().len(), 1, "read twice, badly, with a deleted data mark");
        for none in [0x10, 0x20] {
            bytes.truncate(flags + 2);
            bytes[flags] = none;
            bytes.push(0xff);
            assert!(read(&bytes).unwrap().is_empty());
        }
    }

    #[test]
    fn a_sector_is_neither_short_nor_long() {
        for (way, packed) in [(0, vec![0; 511]), (0, vec![0; 513]), (1, vec![1, 1, 0, 0]), (2, vec![1, 255, 0, 0]), (3, vec![0; 512])] {
            assert!(read(&image("", &[vec![(1, way, packed)]])).is_err());
        }
    }
}
