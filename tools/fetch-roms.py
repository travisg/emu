#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Populate roms/ and disks/ from tools/rom-manifest.txt.

None of the images the emulator boots are in the repo: they are third-party
ROM dumps, disks and tapes, which its license does not cover. The manifest
records what each one is and what it hashes to, and this fetches them into
place.

Three sources, in order: a local archive, $EMU_ROM_ARCHIVE, defaulting to the
Dropbox tech_docs tree; the copy on this repo's GitHub release, for what
tools/mirror-index.txt says is there; and the URL it came from. The archive is
searched at the manifest's archive path, if the entry has one, then at the
destination path, so an archive can be laid out by machine or like this tree.
Whichever it is, the sha256 has to match before the file is kept, so a
half-finished download or a wrong dump is caught here rather than as a machine
that boots to garbage.

A URL ending in "#member" names a file inside a zip to extract, which is how
the 6809 BASIC image is published. A server that cannot be reached, or goes
quiet for fifteen seconds, is given up on, along with everything else the
manifest has from it.

An image already in place is verified, never overwritten: a mismatch is
reported and the file left alone, because the copy on disk may be the good one
and the manifest stale.

Arguments are the images wanted, or directories of them, as the manifest has
their paths; with none it is all of them.

    tools/fetch-roms.py roms/703 disks/pdp8-os8.rk05

--dry-run says what would be done for each image and does none of it. It
hashes what is on disk and in the archive but never goes to the network, so
"would download" is no promise that the URL answers.

The exit status is 1 if any image is mismatched or could not be had -- in a
dry run, if it has nowhere to come from.
"""

import argparse
import hashlib
import io
import os
import shutil
import sys
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

import mirror

MANIFEST = Path(__file__).resolve().parent / "rom-manifest.txt"
ROOT = MANIFEST.parent.parent
DEFAULT_ARCHIVE = "/storage/cloud/dropbox/tech_docs"


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def read_manifest():
    entries = []
    for lineno, line in enumerate(MANIFEST.read_text().splitlines(), 1):
        # Only a whole-line comment: a "#" inside a field is the zip member a
        # URL ends with, and stripping it would silently fetch the zip itself.
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        fields = line.split()
        if len(fields) not in (3, 4):
            sys.exit(f"{MANIFEST}:{lineno}: expected 'path sha256 url [archive-path]'")
        path, digest, url = fields[:3]
        candidates = [urllib.parse.unquote(f) for f in fields[3:]] + [path]
        entries.append((path, digest, None if url == "-" else url, candidates))
    return entries


def find_in_archive(archive, candidates, digest):
    """The first of `candidates`, paths relative to the archive, that matches."""
    for relpath in candidates:
        src = Path(archive) / relpath
        if src.is_file() and sha256(src) == digest:
            return src
    return None


def fetch_from_archive(archive, candidates, dest, digest):
    src = find_in_archive(archive, candidates, digest)
    if src is None:
        return None
    # An archive may hold symlinks: copy the contents rather than the link.
    shutil.copyfile(src, dest)
    if sha256(dest) == digest:
        return f"copied from {src}"
    dest.unlink()
    return None


def is_unreachable(error):
    """Whether it was the server that failed, and not one file on it."""
    if isinstance(error, urllib.error.HTTPError):
        return False
    # urllib wraps the socket's error, and an FTP one twice, in text.
    causes = (error, getattr(error, "reason", None), error.__cause__)
    return any(isinstance(e, OSError) and not isinstance(e, urllib.error.URLError) for e in causes)


def fetch_from_url(url, dest, digest, unreachable):
    """Download `url`, from the release if it is there or else its origin.

    `unreachable` is the servers given up on, added to here."""
    # The member may carry %20s: a manifest field cannot hold a space.
    url, _, member = url.partition("#")
    member = urllib.parse.unquote(member)
    whys = []
    for source in mirror.sources(url):
        how, why = download(source, member, dest, digest, unreachable)
        if how is not None:
            return how, None
        whys.append(why)
    return None, "; ".join(whys)


def download(url, member, dest, digest, unreachable):
    server = urllib.parse.urlsplit(url).netloc
    if server in unreachable:
        return None, f"not tried, {server} did not answer"
    try:
        with urllib.request.urlopen(url, timeout=mirror.TIMEOUT) as response:
            body = response.read()
    except (urllib.error.URLError, OSError) as e:
        if is_unreachable(e):
            unreachable.add(server)
        return None, f"download of {url} failed: {e}"

    if member:
        try:
            body = zipfile.ZipFile(io.BytesIO(body)).read(member)
        except (zipfile.BadZipFile, KeyError) as e:
            return None, f"{url} does not hold {member}: {e}"

    dest.write_bytes(body)
    if sha256(dest) == digest:
        where = f"{member} in {url}" if member else url
        return f"downloaded from {where}", None
    dest.unlink()
    return None, f"downloaded from {url} but the hash did not match"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("-n", "--dry-run", action="store_true", help="say what would be fetched, and fetch nothing")
    parser.add_argument("path", nargs="*", help="an image or a directory of them, such as roms/703; default all")
    args = parser.parse_args()

    entries = read_manifest()
    wanted = [p.rstrip("/") for p in args.path]
    for p in wanted:
        if not any(e[0] == p or e[0].startswith(p + "/") for e in entries):
            parser.error(f"the manifest has nothing at {p}")
    if wanted:
        entries = [e for e in entries if any(e[0] == p or e[0].startswith(p + "/") for p in wanted)]

    archive = os.environ.get("EMU_ROM_ARCHIVE", DEFAULT_ARCHIVE)
    missing = []
    unreachable = set()

    for relpath, digest, url, candidates in entries:
        dest = ROOT / relpath
        if dest.exists():
            if sha256(dest) == digest:
                print(f"ok       {relpath}")
            else:
                print(f"MISMATCH {relpath}: on disk but the hash differs; leaving it alone")
                missing.append(relpath)
            continue

        if args.dry_run:
            src = find_in_archive(archive, candidates, digest)
            if src is not None:
                print(f"would copy     {relpath} (from {src})")
            elif url is not None:
                print(f"would download {relpath} (from {mirror.sources(url.partition('#')[0])[0]})")
            else:
                print(f"MISSING  {relpath}: not in the archive, and it has no URL")
                missing.append(relpath)
            continue

        dest.parent.mkdir(parents=True, exist_ok=True)

        how = fetch_from_archive(archive, candidates, dest, digest)
        why = None
        if how is None and url is not None:
            how, why = fetch_from_url(url, dest, digest, unreachable)

        if how is not None:
            print(f"fetched  {relpath} ({how})")
        else:
            print(f"MISSING  {relpath}" + (f": {why}" if why else ""))
            missing.append(relpath)

    if missing:
        print()
        print(f"{len(missing)} image(s) " + ("with nothing to fetch:" if args.dry_run else "not in place:"))
        for relpath in missing:
            print(f"  {relpath}")
        print()
        print(f"The archive searched was {archive}; set EMU_ROM_ARCHIVE to point")
        print("somewhere else, or put the files in place by hand.")
        return 1

    return 0


if __name__ == "__main__":
    sys.exit(main())
