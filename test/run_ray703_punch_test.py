#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Raytheon's paper tape punch and reader test, DN 390444B, under X-RAY: once
on the teletype's punch and reader and once on the high speed ones.

The tape is the University of Stuttgart's computer museum's
(tools/fetch-roms.py puts it in roms/703/diag). The program loads at 800 and
starts at 8BE. It prints its name and halts for the punch; on RUN punches one
record of 256 frames, 00 to FF, to unit 5 and halts for the tape to be moved;
on RUN reads it back from unit 4 and compares, printing `SB  IS` and the two
bytes for a frame that differs and halting in front of that; and is back at
its first halt. (SENSE 0 up repeats the punching or the reading, 1 has it halt
at other points and 3 passes over the errors; all are down here.)

X-RAY as its listing has it (roms/703/xray.bin) gives both units the teletype.
The other X-RAY is the same cards with NPCH and NPTR YES and the two devices'
interrupt channels defined, as the listing's card 77 asks, which assembles the
drivers' shared-level service loop and gives units 5 and 4 the high speed
punch and reader. No object code was printed for those cards, and this is
what runs them.

One word of that build is changed, the skip at 0E9. The driver waits there
for bit 0 of the device's status to clear before it starts it, as it would
for a teletype still busy. The reader in the 706 User's Manual (5-6.7), the
one emulated, has bit 0 set until it is selected, and the driver is what
would select it: as listed it waits for ever. Whether the reader of February
1968 was another or the driver was never right, nothing at hand says.

Negative controls, each of which must FAIL: PUNCH_CONTROL=frame (a frame of
the punched tape changed before it is read) and =unpatched (the word at 0E9
as listed).
"""

import concurrent.futures
import os
import re
import shutil
import subprocess
import sys
import tempfile
import traceback

import run_ray703_xray_test as xray
from run_ray703_xray_test import Failed, Session, EMU_BIN, HERE, ROOT, TOOLS

from emudbg import Emu  # noqa: E402  -- the path is set up by the import above
import tape703  # noqa: E402

DIAG_DIR = os.path.abspath(os.environ.get('DIAG_DIR', os.path.join(ROOT, 'roms', '703', 'diag')))
LISTING = os.path.join(HERE, '703', 'listings', '390779_XRAY_listing.txt')
LOG_FILE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(HERE, 'ray703_punch_test.log')
CONTROL = os.environ.get('PUNCH_CONTROL', '')
CONTROLS = ('frame', 'unpatched')

TAPE = '390444B.bin'
# The words behind its halts: ready to punch, ready to read, and an error.
START, TO_PUNCH, TO_READ, ERROR = 0x8be, 0x8cd, 0x8ea, 0x90d
READY = 0xe9
FRAMES = b'\x8a\x01\x00' + bytes(range(256)) + b'\x8d'


def tool(name, *args):
    r = subprocess.run([sys.executable, os.path.join(TOOLS, name), *args], capture_output=True, text=True)
    if r.returncode:
        raise Failed('%s: %s' % (name, (r.stdout + r.stderr).strip()))


def as_listed(workdir):
    """X-RAY as printed: its core and where its prompt and AL are."""
    core = os.path.join(workdir, 'xray.core')
    tool('xraylist.py', LISTING, '--core', core)
    return core, xray.PROMPT, xray.FILL


def high_speed(workdir):
    """X-RAY assembled for the high speed punch and reader."""
    cards, core, listing = (os.path.join(workdir, 'hs.' + x) for x in ('asm', 'core', 'lst'))
    tool('xraylist.py', LISTING, '--asm', cards)
    with open(cards) as f:
        source = f.read()
    for card, changed in ((r'^(NPCH +EQU +)NO\b', r'\1YES'), (r'^(NPTR +EQU +)NO\b', r'\1YES'),
                          (r'^(TTYI +EQU +0\b.*)$', r'\1\nPTRI EQU 0\nPCHI EQU 0')):
        source, n = re.subn(card, changed, source, flags=re.M)
        if n != 1:
            raise Failed('%d cards match %s' % (n, card))
    with open(cards, 'w') as f:
        f.write(source)
    tool('asm703.py', cards, '-o', core, '-l', listing)
    with open(listing) as f:
        symbols = {n: int(v, 16) for n, v in re.findall(r'^  (\S+) +([0-9A-F]{4})$', f.read(), re.M)}
    return core, symbols['XRAY'], symbols['S.FILL']


def run(name, workdir, log):
    fast = name == 'high speed'
    core, prompt, fill = (high_speed if fast else as_listed)(workdir)
    with open(os.path.join(DIAG_DIR, TAPE), 'rb') as f:
        program = f.read()
    origin, image, _ = tape703.read_tape(program)

    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', core, '--no-throttle'], log=log)
    try:
        session = Session(emu, workdir, log)
        reader = 0 if fast else 1

        def thread(what, frames):
            path = os.path.join(workdir, what)
            with open(path, 'wb') as f:
                f.write(frames)
            emu.tape(reader, path)

        if fast and CONTROL != 'unpatched':
            if emu.memw(READY, 1) != [0x0820]:
                raise Failed('no SAM at %04X' % READY)
            emu.writew(READY, [0x0900])     # NOP, so the JMP behind it is taken
        emu.set_reg('PC', 0x40)
        session.until(prompt, 'starting X-RAY')
        session.directive('AL', fill)
        thread('program', program)
        if not fast:
            # only a build without the high speed reader halts for it
            session.until(xray.FILLED, 'AL', reason='hlt')
            thread('none', b'')
        session.until(prompt, 'AL')
        want = [image[i] << 8 | image[i + 1] for i in range(0, len(image) - 1, 2)]
        if session.core(origin, len(want)) != want:
            raise Failed('AL did not load the program as its tape has it')

        session.directive('T %X' % START, START)
        session.until(TO_PUNCH, 'the start', reason='hlt')
        said = session.printed()
        if 'PUNCH-READ TEST' not in said:
            raise Failed('it started with %r' % said)
        if not fast:
            emu.tty_punch_on()
        session.until(TO_READ, 'punching', reason='hlt')
        punched = os.path.join(workdir, 'punched')
        (emu.save_tape if fast else emu.tty_punch_off)(punched)
        with open(punched, 'rb') as f:
            tape = f.read()
        if tape.strip(b'\0') != FRAMES:
            raise Failed('it punched %d frames that are not 00 to FF in a record' % len(tape))
        if CONTROL == 'frame':
            tape = tape[:100] + bytes([tape[100] ^ 1]) + tape[101:]
        thread('back', tape)
        session.printed()
        try:
            session.until(TO_PUNCH, 'reading', reason='hlt')
        except Failed:
            if emu.status()['pc'] != ERROR:
                raise
            session.until(TO_PUNCH, 'reporting', reason='hlt')
            raise Failed('it found an error: %r' % session.printed()) from None
        if session.printed().strip('\0'):
            raise Failed('it printed something after reading the tape')
        return len(tape)
    finally:
        log.write(b'\n--- printed ---\n' + bytes(c & 0x7f for c in emu.output).replace(b'\0', b''))
        if emu.child.poll() is None:
            emu.child.kill()
        emu.child.wait()
        emu.child.stdin.close()
        emu.close()
        if emu.socket_dir:
            shutil.rmtree(emu.socket_dir, ignore_errors=True)


def main():
    if not os.access(EMU_BIN, os.X_OK):
        print('error: emulator binary not found at %s' % EMU_BIN, file=sys.stderr)
        print('build first with: cargo build', file=sys.stderr)
        return 1
    if CONTROL and CONTROL not in CONTROLS:
        print('error: PUNCH_CONTROL is one of %s' % ', '.join(CONTROLS), file=sys.stderr)
        return 1
    if not os.path.isfile(os.path.join(DIAG_DIR, TAPE)):
        print('FAIL: ray703 punch test: no %s in %s' % (TAPE, DIAG_DIR), file=sys.stderr)
        print('fetch it with: tools/fetch-roms.py', file=sys.stderr)
        return 1

    # The emulators run in a directory of their own: from the root the 703
    # would mount whatever platters are in disks/, write-through.
    workdir = tempfile.mkdtemp(prefix='ray703-punch-')

    def one(name):
        own = os.path.join(workdir, name.replace(' ', '-'))
        os.mkdir(own)
        with open(own + '.log', 'w+b') as log:
            failure = None
            try:
                run(name, own, log)
            except Exception as e:
                log.write(('\n--- failure ---\n' + traceback.format_exc()).encode())
                failure = '%s: %s' % (name, e if isinstance(e, Failed) else repr(e))
            log.seek(0)
            return failure, ('=== %s ===\n' % name).encode() + log.read()

    try:
        os.chdir(workdir)
        with concurrent.futures.ThreadPoolExecutor() as pool:
            outcomes = list(pool.map(one, ('teletype', 'high speed')))
    finally:
        os.chdir(HERE)
        shutil.rmtree(workdir, ignore_errors=True)
    with open(LOG_FILE, 'wb') as log:
        log.write(b'\n'.join(text for _, text in outcomes))
    failures = [failure for failure, _ in outcomes if failure]
    for failure in failures:
        print('FAIL: ray703 punch test: %s (see %s)' % (failure, LOG_FILE), file=sys.stderr)
    if failures:
        return 1
    print('PASS: ray703 punch test, 390444B on the teletype\'s punch and reader and on the high speed ones (%s)' % EMU_BIN)
    return 0


if __name__ == '__main__':
    sys.exit(main())
