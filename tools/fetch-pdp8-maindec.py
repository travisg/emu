#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Fetch DEC's PDP-8/E instruction diagnostics for the core's ignored test.

Seven MAINDEC paper tapes in BIN format, as the simh project keeps them
with its PDP-8 simulator's tests: the two basic instruction tests (D0AB,
D0BB), the adder test (D0CC) and the random AND, TAD, ISZ and DCA tests
(D0DB to D0GC). They land in tests/data/pdp8-maindec/, where `cargo test
--release -- --ignored pdp8_maindec` (src/cpu/pdp8_maindec.rs) runs them.
They are DEC's programs, so they are fetched rather than kept here, pinned
by commit and checked by hash.

    tools/fetch-pdp8-maindec.py              # download
    tools/fetch-pdp8-maindec.py --from DIR   # copy from a directory already
                                             # here: a simh checkout's
                                             # PDP8/tests/diags
"""

import argparse
import hashlib
import sys
import urllib.request
from pathlib import Path

COMMIT = "45ccc78448bc4195609c96311d74da34876caa9d"
URL = f"https://raw.githubusercontent.com/open-simh/simh/{COMMIT}/PDP8/tests/diags/"
FILES = {
    "maindec-8e-d0ab-pb.bin": "66e7458b5de98a6e74e60a0416119583f0c30ae09f43a5e6b03070a0c6c88238",
    "maindec-8e-d0bb-pb.bin": "f3fd281c8fc478da80a6c70373bb92d3545355511683ca555e8db54802ad8205",
    "maindec-8e-d0cc-pb.bin": "26bc1d490a208d439e697af2151bb71beade981d1e368b01788ea342d6d7189c",
    "maindec-8e-d0db-pb.bin": "1fb29fffab65d47aa5a27be52eb72d689959e6a66a973ab62dbf14ba7f4d6b64",
    "maindec-8e-d0eb-pb.bin": "199479ca00bda159cd66ddf11291f5185f3f43177ce9c2e86ff9a44a9e02217b",
    "maindec-8e-d0fc-pb.bin": "288ee2ae0d402eee5a86e4c40698ec3e914c543d7a3d7ef81bc27e9133088946",
    "maindec-8e-d0gc-pb.bin": "9cec4f594e566e4ab2e7c0cc55163119c0003aa240651174ba8dc5ae0024cfb4",
}
DEST = Path(__file__).resolve().parent.parent / "tests" / "data" / "pdp8-maindec"


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--from", dest="src", help="a directory holding the files, instead of downloading them")
    args = ap.parse_args()

    DEST.mkdir(parents=True, exist_ok=True)
    for name, want in FILES.items():
        if args.src:
            data = (Path(args.src) / name).read_bytes()
        else:
            data = urllib.request.urlopen(URL + name).read()
        digest = hashlib.sha256(data).hexdigest()
        if digest != want:
            print(f"error: {name} hashes to {digest}, not {want}", file=sys.stderr)
            return 1
        (DEST / name).write_bytes(data)
        print(DEST / name)
    return 0


if __name__ == "__main__":
    sys.exit(main())
