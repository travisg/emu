#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2027 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Fetch and assemble a 6809 validation program for the core's ignored test.

W. Schwotzer's "MC6809 CPU Emulation Validation" (2003) checks most of the
6809's operations and all its indexed modes against results from a real
part, an SGS Thomson EF6809P. It comes as the copy in hoglet67's
6809Decoder, pinned by commit and checked by hash. It carries no license, so
it is fetched rather than kept here: from this repo's GitHub release, or there
(tools/mirror.py).

Its source is in Motorola's syntax; this turns it into as6809's and assembles
it with ASxxxx, leaving tests/data/m6809/cputest.hex for `cargo test --
--ignored m6809_cputest` (src/cpu/m6809_cputest.rs) to run. as6809 and aslink
are looked for on the path, or in --bin.

    tools/fetch-6809-cputest.py               # download and assemble
    tools/fetch-6809-cputest.py --bin DIR     # with the ASxxxx in DIR
    tools/fetch-6809-cputest.py --from FILE   # a 6809test.asm already here
"""

import argparse
import hashlib
import re
import shutil
import subprocess
import sys
from pathlib import Path

import mirror

COMMIT = "4f7e1846375024888ad7987bd390f434897953cf"
URL = f"https://raw.githubusercontent.com/hoglet67/6809Decoder/{COMMIT}/test/assembler/6809test.asm"
SHA256 = "a578f2237777acd3836cdba8b7f8359a130cdd2b21df43ca5fe3fbba6da0dc10"
DEST = Path(__file__).resolve().parent.parent / "tests" / "data" / "m6809"


def expression(s):
    s = re.sub(r"\$([0-9A-Fa-f]+)", r"0x\1", s)
    s = re.sub(r"%([01]+)", r"0b\1", s)
    return re.sub(r"\[\s*([^\]]*?)\s*\]", r"[\1]", s)


def convert(text):
    """Motorola's directives, numbers and labels as as6809 has them."""
    out = ["    .area CPUTEST (ABS)"]
    for line in text.splitlines():
        line = line.split(";")[0].rstrip()
        if not line or line[0] == "*":
            continue
        label, op, arg = re.fullmatch(r"(\S*)(?:\s+(\S+)\s*(.*))?", line).groups()
        if op in ("IF", "ERR", "ENDIF", "END"):  # a check that it fits its board
            continue
        if op == "EQU":
            out.append(f"{label} = {expression(arg)}")
            continue
        if label:
            out.append(f"{label}:")
        if op is None:
            continue
        if op == "FCC":
            string, rest = re.fullmatch(r'"([^"]*)"(?:,(.*))?', arg).groups()
            out.append(f"    .ascii /{string}/")
            if rest:
                out.append(f"    .byte {expression(rest)}")
        else:
            op = {"ORG": ".org", "FCB": ".byte", "FDB": ".word"}.get(op, op.lower())
            out.append(f"    {op} {expression(arg)}")
    return "\n".join(out) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--bin", help="the directory with as6809 and aslink, if they are not on the path")
    ap.add_argument("--from", dest="src", help="a copy of 6809test.asm, instead of downloading it")
    args = ap.parse_args()

    tools = [shutil.which(name, path=args.bin) for name in ("as6809", "aslink")]
    if None in tools:
        sys.exit(f"as6809 and aslink are not {'in ' + args.bin if args.bin else 'on the path; try --bin'}")

    data = Path(args.src).read_bytes() if args.src else mirror.get(URL, SHA256)
    digest = hashlib.sha256(data).hexdigest()
    if digest != SHA256:
        sys.exit(f"6809test.asm hashes to {digest}, not {SHA256}")

    DEST.mkdir(parents=True, exist_ok=True)
    for old in DEST.glob("cputest.*"):
        old.unlink()
    (DEST / "cputest.asm").write_text(convert(data.decode("latin-1")))
    subprocess.run([tools[0], "-lo", "cputest.asm"], cwd=DEST, check=True)
    subprocess.run([tools[1], "-ni", "cputest.rel"], cwd=DEST, check=True)
    # aslink's releases differ over the name
    out = DEST / "cputest.hex"
    if (DEST / "cputest.ihx").exists():
        (DEST / "cputest.ihx").rename(out)
    if not out.exists():
        sys.exit("aslink left no Intel HEX file")
    print(out)


if __name__ == "__main__":
    main()
