// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The PDP-8 disassembler, in PAL's syntax as DEC's listings print it:
//! upper case, octal, `I` for indirect.
//!
//! A memory reference shows the address it names in full, the page bit
//! resolved against where the instruction is, as a programmer wrote it and
//! PAL assembled it back into a page bit. An operate instruction is the
//! mnemonics of its bits, which PAL ORs together; an IOT is its name if it
//! is the processor's, the memory extension's, the console's or the paper
//! tape reader's and punch's. Everything else -- an IOT for a device this
//! does not name, an operate with no bits set in groups 2 and 3 -- is the
//! word in octal, which is how PAL takes a constant.
//!
//! The arithmetic element's codes mean different things in its two modes,
//! which nothing here can know: bits 8-10 alone have mode A's names (`SCL`
//! is mode B's `ACS`), and with bit 6 mode B's. The operand of one that
//! has one is the next line, as it is in a listing, since on a machine
//! without the element it is an instruction.

use super::Disassembly;

const MEMREF: [&str; 6] = ["AND", "TAD", "ISZ", "DCA", "JMS", "JMP"];

/// The IOTs with names of their own.
const IOTS: &[(u16, &str)] = &[
    (0o6000, "SKON"),
    (0o6001, "ION"),
    (0o6002, "IOF"),
    (0o6003, "SRQ"),
    (0o6004, "GTF"),
    (0o6005, "RTF"),
    (0o6006, "SGT"),
    (0o6007, "CAF"),
    (0o6010, "RPE"),
    (0o6011, "RSF"),
    (0o6012, "RRB"),
    (0o6014, "RFC"),
    (0o6016, "RRB RFC"),
    (0o6020, "PCE"),
    (0o6021, "PSF"),
    (0o6022, "PCF"),
    (0o6024, "PPC"),
    (0o6026, "PLS"),
    (0o6030, "KCF"),
    (0o6031, "KSF"),
    (0o6032, "KCC"),
    (0o6034, "KRS"),
    (0o6035, "KIE"),
    (0o6036, "KRB"),
    (0o6040, "TFL"),
    (0o6041, "TSF"),
    (0o6042, "TCF"),
    (0o6044, "TPC"),
    (0o6045, "TSK"),
    (0o6046, "TLS"),
    (0o6204, "CINT"),
    (0o6214, "RDF"),
    (0o6224, "RIF"),
    (0o6234, "RIB"),
    (0o6244, "RMF"),
    (0o6254, "SINT"),
    (0o6264, "CUF"),
    (0o6274, "SUF"),
];

fn word(peek: &dyn Fn(u32) -> Option<u8>, addr: u32) -> Option<u16> {
    let at = (addr & 0o77777) * 2;
    Some(u16::from_be_bytes([peek(at)?, peek(at + 1)?]) & 0o7777)
}

fn operate(ir: u16) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    fn bit(names: &mut Vec<&str>, ir: u16, mask: u16, name: &'static str) {
        if ir & mask != 0 {
            names.push(name);
        }
    }
    if ir & 0o400 == 0 {
        // group 1
        if ir == 0o7000 {
            return Some("NOP".into());
        }
        bit(&mut names, ir, 0o200, "CLA");
        bit(&mut names, ir, 0o100, "CLL");
        bit(&mut names, ir, 0o040, "CMA");
        bit(&mut names, ir, 0o020, "CML");
        bit(&mut names, ir, 0o001, "IAC");
        names.push(match (ir >> 1) & 7 {
            1 => "BSW",
            2 => "RAL",
            3 => "RTL",
            4 => "RAR",
            5 => "RTR",
            6 => "RAR RAL",
            7 => "RTR RTL",
            _ => "",
        });
    } else if ir & 0o001 == 0 {
        // group 2: bit 8 turns the three skips into their opposites, and
        // alone is SKP
        let reverse = ir & 0o010 != 0;
        bit(&mut names, ir, 0o100, if reverse { "SPA" } else { "SMA" });
        bit(&mut names, ir, 0o040, if reverse { "SNA" } else { "SZA" });
        bit(&mut names, ir, 0o020, if reverse { "SZL" } else { "SNL" });
        if reverse && ir & 0o160 == 0 {
            names.push("SKP");
        }
        bit(&mut names, ir, 0o200, "CLA");
        bit(&mut names, ir, 0o004, "OSR");
        bit(&mut names, ir, 0o002, "HLT");
    } else {
        // group 3: DEC's names for whole words first, then the MQ
        // register's transfers and the arithmetic element's code
        match ir {
            0o7431 => return Some("SWAB".into()),
            0o7447 => return Some("SWBA".into()),
            0o7573 => return Some("DPIC".into()),
            0o7575 => return Some("DCM".into()),
            0o7663 => return Some("DLD".into()),
            0o7665 => return Some("DDZ".into()),
            _ => {}
        }
        match ir & 0o320 {
            0o200 => names.push("CLA"),
            0o100 => names.push("MQA"),
            0o020 => names.push("MQL"),
            0o120 => names.push("SWP"),
            0o220 => names.push("CAM"),
            0o300 => names.push("ACL"),
            0o320 => names.push("CLA SWP"),
            _ => {}
        }
        match (ir >> 1) & 0o27 {
            0 => {}
            // only those are what these are for
            0o23 | 0o25 | 0o26 => return None,
            code @ 1..=7 => names.push(["SCL", "MUY", "DVI", "NMI", "SHL", "ASR", "LSR"][code as usize - 1]),
            0o20 => names.push("SCA"),
            0o21 => names.push("DAD"),
            0o22 => names.push("DST"),
            0o24 => names.push("DPSZ"),
            _ => names.push("SAM"),
        }
    }
    names.retain(|n| !n.is_empty());
    (!names.is_empty()).then(|| names.join(" "))
}

/// The instruction at word `addr`, its field the address's top three bits.
pub fn disassemble(peek: &dyn Fn(u32) -> Option<u8>, addr: u32) -> Option<Disassembly> {
    let ir = word(peek, addr)?;
    let text = match ir >> 9 {
        op @ 0..=5 => {
            let page = if ir & 0o200 != 0 { addr as u16 & 0o7600 } else { 0 };
            let indirect = if ir & 0o400 != 0 { " I" } else { "" };
            format!("{}{indirect} {:04o}", MEMREF[op as usize], page | (ir & 0o177))
        }
        6 => match IOTS.iter().find(|(code, _)| *code == ir) {
            Some((_, name)) => name.to_string(),
            // the memory extension's field changes name their field as PAL
            // writes it, in the instruction's own digit
            None if (0o6201..=0o6273).contains(&ir) && matches!(ir & 7, 1..=3) => {
                let name = ["CDF", "CIF", "CDF CIF"][(ir & 7) as usize - 1];
                format!("{name} {:o}0", (ir >> 3) & 7)
            }
            None => format!("{ir:04o}"),
        },
        _ => operate(ir).unwrap_or_else(|| format!("{ir:04o}")),
    };
    Some(Disassembly { text, len: 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(addr: u32, ir: u16) -> String {
        let bytes = ir.to_be_bytes();
        let peek = move |a: u32| Some(bytes[(a & 1) as usize]);
        disassemble(&peek, addr).unwrap().text
    }

    #[test]
    fn memory_references_name_the_whole_address() {
        assert_eq!(at(0o0200, 0o1020), "TAD 0020");
        assert_eq!(at(0o0234, 0o1220), "TAD 0220");
        assert_eq!(at(0o1400, 0o5777), "JMP I 1577");
        assert_eq!(at(0o30200, 0o3410), "DCA I 0010", "the field is not part of the page");
        assert_eq!(at(0, 0o4200), "JMS 0000");
    }

    #[test]
    fn operates_are_their_bits_names() {
        for (ir, text) in [
            (0o7000u16, "NOP"),
            (0o7200, "CLA"),
            (0o7300, "CLA CLL"),
            (0o7041, "CMA IAC"),
            (0o7004, "RAL"),
            (0o7012, "RTR"),
            (0o7002, "BSW"),
            (0o7014, "RAR RAL"),
            (0o7402, "HLT"),
            (0o7404, "OSR"),
            (0o7604, "CLA OSR"),
            (0o7410, "SKP"),
            (0o7500, "SMA"),
            (0o7650, "SNA CLA"),
            (0o7430, "SZL"),
            (0o7421, "MQL"),
            (0o7501, "MQA"),
            (0o7521, "SWP"),
            (0o7621, "CAM"),
            (0o7701, "ACL"),
            (0o7400, "7400"),
            (0o7401, "7401"),
            (0o7403, "SCL"),
            (0o7405, "MUY"),
            (0o7425, "MQL MUY"),
            (0o7407, "DVI"),
            (0o7411, "NMI"),
            (0o7413, "SHL"),
            (0o7415, "ASR"),
            (0o7417, "LSR"),
            (0o7641, "CLA SCA"),
            (0o7431, "SWAB"),
            (0o7447, "SWBA"),
            (0o7443, "DAD"),
            (0o7663, "DLD"),
            (0o7445, "DST"),
            (0o7451, "DPSZ"),
            (0o7573, "DPIC"),
            (0o7453, "7453"),
            (0o7457, "SAM"),
        ] {
            assert_eq!(at(0o200, ir), text, "{ir:o}");
        }
    }

    #[test]
    fn iots_are_named_or_left_in_octal() {
        assert_eq!(at(0, 0o6001), "ION");
        assert_eq!(at(0, 0o6046), "TLS");
        assert_eq!(at(0, 0o6211), "CDF 10");
        assert_eq!(at(0, 0o6232), "CIF 30");
        assert_eq!(at(0, 0o6273), "CDF CIF 70");
        assert_eq!(at(0, 0o6224), "RIF");
        assert_eq!(at(0, 0o6743), "6743");
    }
}
