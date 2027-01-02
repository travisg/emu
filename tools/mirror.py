#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2027 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""The project's copies of what the tools/fetch-*.py download.

The sites those scripts fetch from can go away, or change a file in place. A
GitHub release of this repo keeps a copy of each file as it was downloaded,
zips unopened, and tools/mirror-index.txt says where each came from, its
hash, and the terms it is under. The fetch scripts go on naming the origins;
sources() and get() put the release's copy in front of them.

    tools/mirror.py check            # the release holds all the index names
    tools/mirror.py origins          # which origins still serve the same file
    tools/mirror.py upload           # add what the release lacks, from the origins
    tools/mirror.py upload --from D  # or from a directory with the files, under
                                     # the index's names

To add a file, give it a line in the index and run upload, which wants the
gh command, logged in to an account that can write to the repo. A file the
release has is never replaced; the copy of the index there always is.
"""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import NamedTuple

INDEX = Path(__file__).resolve().parent / "mirror-index.txt"
REPO = "travisg/emu"
TAG = "v0.0.1-assets"
RELEASE = f"https://github.com/{REPO}/releases/download/{TAG}/"
# Seconds a server may go without answering, not a limit on a whole download.
TIMEOUT = 15


class Entry(NamedTuple):
    name: str
    sha256: str
    terms: str
    origin: str


def read_index():
    entries = []
    for lineno, line in enumerate(INDEX.read_text().splitlines(), 1):
        fields = line.split()
        if not fields or fields[0].startswith("#"):
            continue
        if len(fields) != 4:
            sys.exit(f"{INDEX}:{lineno}: expected 'name sha256 terms origin'")
        entries.append(Entry(*fields))
    return entries


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def download(url):
    with urllib.request.urlopen(url, timeout=TIMEOUT) as response:
        return response.read()


def sources(url):
    """Where to try for what `url` names, in order: the release, then `url`."""
    return [RELEASE + e.name for e in read_index() if e.origin == url] + [url]


def release_copy(url):
    """The release's copy of `url`, or None, having said why if it has one."""
    for e in read_index():
        if e.origin != url:
            continue
        try:
            data = download(RELEASE + e.name)
        except OSError as error:
            print(f"{RELEASE + e.name}: {error}", file=sys.stderr)
            continue
        if sha256(data) == e.sha256:
            return data
        print(f"{RELEASE + e.name}: the hash did not match", file=sys.stderr)
    return None


def get(url, digest=None):
    """What `url` names, from the release or from `url`, or exit.

    Without a `digest` the origin's copy is taken as it comes, for a url that
    pins its contents some other way."""
    data = release_copy(url)
    if data is not None and digest in (None, sha256(data)):
        return data
    try:
        data = download(url)
    except OSError as error:
        sys.exit(f"{url}: {error}")
    if digest not in (None, sha256(data)):
        sys.exit(f"{url} hashes to {sha256(data)}, not {digest}")
    return data


def release_digests():
    request = urllib.request.Request(f"https://api.github.com/repos/{REPO}/releases/tags/{TAG}")
    # A CI runner shares its address, and so GitHub's limit for the anonymous.
    if token := os.environ.get("GH_TOKEN"):
        request.add_header("Authorization", f"Bearer {token}")
    return {a["name"]: a["digest"].removeprefix("sha256:") for a in json.loads(download(request))["assets"]}


def check(entries):
    held = release_digests()
    bad = 0
    for e in entries:
        if held.get(e.name) != e.sha256:
            print(f"{'MISMATCH' if e.name in held else 'MISSING '} {e.name}")
            bad += 1
    for name in sorted(held.keys() - {e.name for e in entries} - {INDEX.name}):
        print(f"not in the index: {name}")
        bad += 1
    if held.get(INDEX.name) != sha256(INDEX.read_bytes()):
        print(f"the release's {INDEX.name} is not this one")
        bad += 1
    print(f"{len(entries)} in the index, {bad} problem(s)")
    if bad:
        print("(GitHub's answer can be a minute old: after an upload, try again)")
    return bad


def origins(entries):
    def one(e):
        if e.origin == "-" or e.origin.endswith("/"):
            return "skipped ", e  # no origin, or a directory bundled here
        try:
            return "ok      " if sha256(download(e.origin)) == e.sha256 else "CHANGED ", e
        except OSError as error:
            return f"GONE ({error})", e

    with ThreadPoolExecutor(6) as pool:
        results = list(pool.map(one, entries))
    for state, e in results:
        print(f"{state} {e.name}  {e.origin}")
    return sum(state not in ("ok      ", "skipped ") for state, _ in results)


def upload(entries, src):
    held = release_digests()
    with tempfile.TemporaryDirectory() as tmp:
        new = []
        for e in entries:
            if e.name in held:
                if held[e.name] != e.sha256:
                    sys.exit(f"the release's {e.name} is not the index's; not replacing it")
                continue
            if src:
                data = (src / e.name).read_bytes()
            elif e.origin == "-" or e.origin.endswith("/"):
                sys.exit(f"{e.name} has no one file to download; use --from")
            else:
                data = download(e.origin)
            if sha256(data) != e.sha256:
                sys.exit(f"{e.name} hashes to {sha256(data)}, not {e.sha256}")
            path = Path(tmp) / e.name
            path.write_bytes(data)
            new.append(path)
        gh = ["gh", "release", "upload", TAG, "--repo", REPO]
        if new:
            subprocess.run(gh + [str(p) for p in new], check=True)
        subprocess.run(gh + ["--clobber", str(INDEX)], check=True)
    print(f"uploaded {len(new)} file(s) and the index")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("command", choices=("check", "origins", "upload"))
    ap.add_argument("--from", dest="src", type=Path, help="a directory with the files to upload")
    args = ap.parse_args()
    entries = read_index()
    if args.command == "upload":
        return upload(entries, args.src)
    return 1 if (check if args.command == "check" else origins)(entries) else 0


if __name__ == "__main__":
    sys.exit(main())
