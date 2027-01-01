# roms

The ROM images the emulator boots. **Nothing in this directory is tracked**
but `6809obc/` — the third-party images are dumps and builds this repo's
license does not cover, so they are fetched rather than committed.

```bash
tools/fetch-roms.py    # third-party images, from the local archive or a URL
make -C test ray703    # the Raytheon 703 guests, built from source in this tree
```

`tools/rom-manifest.txt` says what each third-party image is and what it
hashes to. The fetch script looks in `$EMU_ROM_ARCHIVE` (default
`/storage/cloud/dropbox/tech_docs`) first, at the archive path the manifest
gives and then at the image's path in this tree, and falls back to a download:
of the copy on this repo's GitHub release, which `tools/mirror-index.txt`
lists with its origin and its terms, and then from that origin. Anything it
cannot find it names, to be put in place by hand. `tools/mirror.py` keeps the
release: `check` holds it to the index, `origins` says which of the sites still
serve the same file, and `upload` adds what is new in the index.

The 703 is the exception that needs no fetching to run: it has no period ROM
at all, and every guest image under `703/` is assembled out of `test/703/` by
`tools/asm703.py`. What is fetched for it is Raytheon's paper tapes:
`703/diag/`, the diagnostics, which `make -C test ray703-diag-test` runs, and
`703/tapes/`, the Paper Tape I/O System, Conversational FORTRAN and the math
library, which `ray703-fortran-test` and `ray703-math-test` run.

`6809obc/rom.ihx` is the one image in the tree: the monitor of the 6809
one-board computer (github.com/travisg/6809obc), its `rom/rom.ihx` as that
repo's ASxxxx V6 build makes it, copied in at f93167d. Copy it in again when
the monitor changes.
