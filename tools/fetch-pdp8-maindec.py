#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Fetch DEC's PDP-8 diagnostics, and a 6120's, for the core's ignored tests.

Sixteen MAINDEC paper tapes in BIN format, from the three places that keep
them: the simh project, with its PDP-8 simulator's tests (the 8/E's
instruction tests D0AB to D0GC); Bernhard Baehr's PDP-8/E page (its JMP and
JMS tests, the memory extension's, and the arithmetic element's three); and
pdp8online.com (the 8/I's own two instruction tests). They land in
tests/data/pdp8-maindec/, where `cargo test --release -- --ignored
pdp8_maindec` (src/cpu/pdp8_maindec.rs) runs them. They are DEC's programs,
so they are fetched rather than kept here, and checked by hash: from the copies
on this repo's GitHub release, or from those three (tools/mirror.py).

With them comes the rom of Spare Time Gizmos' SBC6120, in two Intel HEX
files, which pdp8_sbc6120 (src/cpu/pdp8_sbc6120.rs) runs. It is under the GPL.

    tools/fetch-pdp8-maindec.py              # download
    tools/fetch-pdp8-maindec.py --from DIR   # copy those a directory already
                                             # here has, under either name: a
                                             # simh checkout's PDP8/tests/diags,
                                             # say; can be given more than once
"""

import argparse
import hashlib
import sys
from pathlib import Path

import mirror

COMMIT = "89a9414aebf79969c4b7cbc59f182df47e9a08cc"
SIMH = f"https://raw.githubusercontent.com/open-simh/simh/{COMMIT}/PDP8/tests/diags/"
BAEHR = "https://www.bernhard-baehr.de/pdp8e/MAINDECs/"
ONLINE = "https://www.pdp8online.com/ftp/software/paper_tapes/alltapes/"
SBC6120 = "https://raw.githubusercontent.com/SpareTimeGizmos/SBC6120/047091e1001bb2d025be67cf5ae32ee44f7b2535/sw/"

# where from, the name it has there, and its hash; here each is in lower
# case, and a tape's ends in .bin
FILES = [
    (SIMH, "maindec-8e-d0ab-pb.bin", "66e7458b5de98a6e74e60a0416119583f0c30ae09f43a5e6b03070a0c6c88238"),
    (SIMH, "maindec-8e-d0bb-pb.bin", "f3fd281c8fc478da80a6c70373bb92d3545355511683ca555e8db54802ad8205"),
    (SIMH, "maindec-8e-d0cc-pb.bin", "26bc1d490a208d439e697af2151bb71beade981d1e368b01788ea342d6d7189c"),
    (SIMH, "maindec-8e-d0db-pb.bin", "1fb29fffab65d47aa5a27be52eb72d689959e6a66a973ab62dbf14ba7f4d6b64"),
    (SIMH, "maindec-8e-d0eb-pb.bin", "199479ca00bda159cd66ddf11291f5185f3f43177ce9c2e86ff9a44a9e02217b"),
    (SIMH, "maindec-8e-d0fc-pb.bin", "288ee2ae0d402eee5a86e4c40698ec3e914c543d7a3d7ef81bc27e9133088946"),
    (SIMH, "maindec-8e-d0gc-pb.bin", "9cec4f594e566e4ab2e7c0cc55163119c0003aa240651174ba8dc5ae0024cfb4"),
    (BAEHR, "MAINDEC-08-DHKEA-A-PB", "99e889334ab361bd582ec1786a4cfe063663b61a737b788a75c2120d37937a54"),
    (BAEHR, "MAINDEC-8E-D0HC-PB", "f03c05a9f7b1a4dd28adbb8dcef54c73f5bb97c8d731660b0a2dbd4fbcd4aaaa"),
    (BAEHR, "MAINDEC-8E-D0IB-PB", "3a42049cf50b3bd94dac621cfb05d4b4f5805efe3b1f5716cfdb21019dcba426"),
    (BAEHR, "MAINDEC-8E-D0JC-PB", "a08368df5884d8827a02c10ad87651adbf4edb2a8d95bd929aa8c02ecda01b3d"),
    (BAEHR, "MAINDEC-8E-D0LB-PB", "bf482750d8d4297d065990b209c89d02b735e9e7e0a4ca488eb021d64d9a282f"),
    (BAEHR, "MAINDEC-8E-D0MB-PB", "52033952ac5cb6e15ea83f850b43d694821118ce8333c6ab15ebe93a834ed547"),
    (BAEHR, "MAINDEC-8E-D1HA-PB", "2bb06a544624cc590a3db0a3e688c708f10b4e05393da1c5bf083d4d73578dfb"),
    (ONLINE, "maindec-8i-d01b-pb.bin", "aa3a3188f24eace211b2044e4e951c1ed6ddbd40a8cd5d8f534e8a470a6f6ece"),
    (ONLINE, "maindec-8i-d02b-pb.bin", "8407f757b7d173415b66fd2f8db0fb54004fda2924102170452bec480b033541"),
    (SBC6120, "320h.hex", "3fe56da9b8bf2d91e1a403b55fe5855ca87d2c4151b1523af7e4d3ed04c10215"),
    (SBC6120, "320l.hex", "e563dff823c07cdd410ba9acc33d41384a9952f8daab5a6e93e0ff7144accf9c"),
]
DEST = Path(__file__).resolve().parent.parent / "tests" / "data" / "pdp8-maindec"


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--from", dest="src", action="append", default=[], type=Path,
                    help="a directory holding some of the files, to copy rather than download")
    args = ap.parse_args()

    DEST.mkdir(parents=True, exist_ok=True)
    for url, name, want in FILES:
        dest = DEST / (name if name.endswith(".hex") else name.lower().removesuffix(".bin") + ".bin")
        here = [p for d in args.src for p in (d / name, d / dest.name) if p.exists()]
        data = here[0].read_bytes() if here else mirror.get(url + name, want)
        digest = hashlib.sha256(data).hexdigest()
        if digest != want:
            print(f"error: {name} hashes to {digest}, not {want}", file=sys.stderr)
            return 1
        dest.write_bytes(data)
        print(dest)
    return 0


if __name__ == "__main__":
    sys.exit(main())
