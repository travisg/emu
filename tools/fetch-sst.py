#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Fetch SingleStepTests' Z80 and 8080 suites and convert them for the Rust tests.

github.com/SingleStepTests/z80 is 1604 JSON files, one per opcode (prefixes
included), of 1000 cases each: a register file and a few bytes of RAM before
one instruction and after it, the port traffic, and the instruction's bus
cycles. It is 1.4 GB of JSON in a ~290 MB tarball, which is why it is opt-in
and not in tools/rom-manifest.txt: the suite is a reference to check the core
against, not something any machine needs to run.

github.com/SingleStepTests/8080 has the same for the 8080 in 256 files. What
is fetched is its minimal set, 33,207 directed cases in ~2 MB; its full one
is 190 MB of random ones.

Each tree is pinned by commit, which names its contents, rather than by a hash
of the tarball GitHub generates for it, which is not promised to be stable.
This repo's GitHub release has a copy of that tarball, and a tar of the 8080's
files, each with its hash, and they are tried first (tools/mirror.py).

Each file becomes tests/data/sst-<part>/<name>.txt, one case per line, tab
separated -- the format `src/cpu/sst.rs` reads:

    name  initial-regs  initial-ram  final-regs  final-ram  ports  cycles

regs is the part's list below as space separated hex, ram is `addr=val`
pairs, ports is `addr=val/r` or `/w` with the whole sixteen-bit address,
cycles is the case's T-state count. The per-cycle bus states are dropped (the
cores are not cycle-stepped) and so is the Z80's `p`, which marks an `LD
A,I`/`LD A,R` for the interrupt that would read its stale PV -- no single-step
case takes an interrupt. The 8080's INTE is written as set in an EI's shadow,
where the suite still has it clear: the core keeps the shadow apart.

--sample writes tests/sst/sst-<part>.txt from what is in tests/data, the cases
`cargo test` runs: a few from each file, evenly spaced, each line with its
file's name in front, and a `.` for each final register, or for the whole
final ram, that is as it was.

    tools/fetch-sst.py                    # download and convert both
    tools/fetch-sst.py i8080              # one of them
    tools/fetch-sst.py --tarball z80.tgz z80   # convert a tarball already here
    tools/fetch-sst.py --sample           # remake the samples
"""

import argparse
import gzip
import io
import json
import sys
import tarfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import mirror

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "tests" / "data"
SAMPLES = ROOT / "tests" / "sst"

Z80_COMMIT = "ebe1875d48f374bcfd4b505d8eb8ee751568b5f7"
Z80_URL = f"https://codeload.github.com/SingleStepTests/z80/tar.gz/{Z80_COMMIT}"
Z80_REGS = ["pc", "sp", "a", "f", "b", "c", "d", "e", "h", "l", "i", "r", "ei", "wz",
            "ix", "iy", "af_", "bc_", "de_", "hl_", "im", "q", "iff1", "iff2"]

I8080_COMMIT = "af4a84983c7347507960aecfb6730210fe9915af"
I8080_URL = f"https://raw.githubusercontent.com/SingleStepTests/8080/{I8080_COMMIT}/v1/minimal/core/"
I8080_REGS = ["pc", "sp", "a", "flags", "b", "c", "d", "e", "h", "l"]

# files in the suite, and the most cases the sample takes from one
PARTS = {"z80": (1604, 10), "i8080": (256, 32)}


def ram(state):
    return " ".join(f"{a:x}={v:x}" for a, v in state["ram"])


def z80_case(c):
    regs = [" ".join(f"{c[s][k]:x}" for k in Z80_REGS) for s in ("initial", "final")]
    ports = " ".join(f"{a:x}={v:x}/{d}" for a, v, d in c.get("ports") or [])
    return c["name"], regs, ports


def i8080_case(c):
    regs = []
    for state in (c["initial"], c["final"]):
        ctl = state["control"]
        values = [state["regs"][k] for k in I8080_REGS]
        values += [ctl["inte"] | ctl["ei_pending"], ctl["ei_pending"], ctl["halted"]]
        regs.append(" ".join(f"{v:x}" for v in values))
    # a port number is on both halves of the address bus
    ports = " ".join(f"{a * 0x101:x}={v:x}/{d}" for a, v, d in c["ports"])
    return f"{c['name']} #{c['idx']}", regs, ports


def write(part, name, cases, convert):
    dest = DATA / f"sst-{part}"
    dest.mkdir(parents=True, exist_ok=True)
    with open(dest / f"{name}.txt", "w") as out:
        for c in cases:
            title, regs, ports = convert(c)
            row = [title, regs[0], ram(c["initial"]), regs[1], ram(c["final"]), ports, str(len(c["cycles"]))]
            out.write("\t".join(row) + "\n")


def fetch_z80(tarball):
    if tarball:
        src = open(tarball, "rb")
    else:
        print(f"fetching {Z80_URL} (~290 MB)")
        src = io.BytesIO(mirror.get(Z80_URL))
    prefix = f"z80-{Z80_COMMIT}/v1/"
    files = 0
    with tarfile.open(fileobj=src, mode="r:gz") as tar:
        for m in tar:
            if not (m.isfile() and m.name.startswith(prefix) and m.name.endswith(".json")):
                continue
            name = m.name[len(prefix):-len(".json")]
            if "/" in name:
                continue
            write("z80", name, json.load(tar.extractfile(m)), z80_case)
            files += 1
    return files


def fetch_i8080():
    print(f"fetching {I8080_URL} (~2 MB)")
    data = mirror.release_copy(I8080_URL)
    bundle = {}
    if data is not None:
        with tarfile.open(fileobj=io.BytesIO(data)) as tar:
            bundle = {m.name: tar.extractfile(m).read() for m in tar}

    def one(opcode):
        name = f"{opcode:02X}.json.gz"
        packed = bundle.get(name) or mirror.download(I8080_URL + name)
        write("i8080", f"{opcode:02x}", json.loads(gzip.decompress(packed)), i8080_case)

    with ThreadPoolExecutor(8) as pool:
        return len(list(pool.map(one, range(256))))


def shorten(line):
    f = line.split("\t")
    f[3] = " ".join("." if a == b else b for a, b in zip(f[1].split(" "), f[3].split(" ")))
    if f[4] == f[2]:
        f[4] = "."
    return "\t".join(f)


def sample(part):
    files, most = PARTS[part]
    paths = sorted((DATA / f"sst-{part}").glob("*.txt"))
    if len(paths) != files:
        sys.exit(f"{len(paths)} files of sst-{part} in {DATA}, expected {files}: fetch it first")
    SAMPLES.mkdir(exist_ok=True)
    dest = SAMPLES / f"sst-{part}.txt"
    total = 0
    with open(dest, "w") as out:
        for path in paths:
            lines = path.read_text().splitlines()
            n = min(most, len(lines))
            for i in range(n):
                out.write(f"{path.stem}\t{shorten(lines[i * len(lines) // n])}\n")
            total += n
    print(f"{total} cases into {dest.relative_to(ROOT)}")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("part", nargs="*", help="z80 or i8080; both if neither is named")
    ap.add_argument("--tarball", help="a tarball of the Z80's pinned commit, instead of downloading it")
    ap.add_argument("--sample", action="store_true", help="make tests/sst from tests/data, fetching nothing")
    args = ap.parse_args()
    for part in args.part:
        if part not in PARTS:
            ap.error(f"no part '{part}'")

    for part in args.part or PARTS:
        if args.sample:
            sample(part)
            continue
        files = fetch_z80(args.tarball) if part == "z80" else fetch_i8080()
        if files != PARTS[part][0]:
            sys.exit(f"converted {files} files, expected {PARTS[part][0]}: not the pinned tree?")
        print(f"{files} files into tests/data/sst-{part}")


if __name__ == "__main__":
    main()
