#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Raytheon's Initial Loader, DN 393260, off the teletype's reader and off the
high speed one.

INITLOAD is the 128 words that go on the front of an absolute tape so that the
whole will load itself. The operator keys in twelve words at 7F, starts at 80,
and those read INITLOAD into 0-7F by overwriting themselves; it loads the
records behind it, checks their sums and jumps to the address on the last one.
The image is the listing's (703/listings/393260_InitialLoader_listing.txt),
which the museum's tape of it, 393260A.bin, has word for word.

It is told nothing about which reader it came from. It asks the high speed
reader for its status and takes that reader if bit 0 says it is selected, the
teletype's if not (cards 107-111), so either session fails if that bit is the
other way up.

Each session loads a program in two pieces, one in the upper word page, and
runs it; and then loads again from a tape with the three things INITLOAD halts
for: a check word that is wrong, a record of more than a word where an origin
belongs, and a second file mark in place of a start address. RUN goes on past
each, as the document has it.

Negative controls, each of which must FAIL: INITLOAD_CONTROL=frame (a frame of
the good tape changed) and =sum (the bad check word made right).
"""

import concurrent.futures
import os
import shutil
import subprocess
import sys
import tempfile
import traceback

from run_ray703_xray_test import Failed, Session, EMU_BIN, HERE, TOOLS

from emudbg import Emu  # noqa: E402  -- the path is set up by the import above
import asm703  # noqa: E402

LISTING = os.path.join(HERE, '703', 'listings', '393260_InitialLoader_listing.txt')
LOG_FILE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(HERE, 'ray703_initload_test.log')
CONTROL = os.environ.get('INITLOAD_CONTROL', '')
CONTROLS = ('frame', 'sum')

# The document's twelve words for 7F-8A, U the unit: E the teletype, D the
# high speed reader.
KEYED = 0x7f
START = 0x80
BOOTSTRAP = '1081 03U9 02U0 0AC1 0820 1081 02UD 3800 0501 0402 0130 107F'
READERS = {'teletype': (1, 'E'), 'high speed': (0, 'D')}

# Where a wrong tape stops it: the word behind ERRSTOP's HLT.
STOPPED = 0x2b

PROGRAM = """
; adds up a table in the other word page and stops
        ORG     X'100'
START   LDX     LAST
        CLR
LOOP    ADD     *0
        STW     TOTAL
        DXS     1
        CXA
        CMW     BEFORE
        SNE
        JMP     OVER
        LDW     TOTAL
        JMP     LOOP
OVER    HLT
DONE    JMP     $
LAST    DATA    TABLE+7
BEFORE  DATA    TABLE-1
TOTAL   DATA    0
        ORG     X'900'
TABLE   DATA    X'1234',X'87',X'8A',X'8A87',X'8D',X'1111',X'2222',X'FFFF'
        END     START
"""
TOTAL = sum((0x1234, 0x87, 0x8a, 0x8a87, 0x8d, 0x1111, 0x2222, 0xffff)) & 0xffff


def tool(name, *args):
    r = subprocess.run([sys.executable, os.path.join(TOOLS, name), *args], capture_output=True, text=True)
    if r.returncode:
        raise Failed('%s: %s' % (name, (r.stdout + r.stderr).strip()))


def word(w):
    return w.to_bytes(2, 'big')


def origin(at):
    """The record that says where the next one goes, or where to start."""
    return b'\x8a' + word(2) + word(at) + b'\x8d' + bytes(3)


def data(words, bad=0):
    """A record of words and their check word."""
    body = b''.join(word(w) for w in words)
    return b'\x8a' + word(len(body) + 2) + body + bytes([0, asm703.check_word(body) ^ bad]) + b'\x8d' + bytes(3)


FILE_MARK = b'\x87' + bytes(3)


def pieces(core):
    """The runs of consecutive words in a program."""
    out = []
    for a in sorted(core):
        if out and a == out[-1][0] + len(out[-1][1]):
            out[-1][1].append(core[a])
        else:
            out.append((a, [core[a]]))
    return out


def build(workdir):
    """INITLOAD's image off the listing, and the program as words."""
    image = os.path.join(workdir, 'initload.core')
    tool('xraylist.py', LISTING, '--core', image)
    with open(image, 'rb') as f:
        initload = f.read()
    source, listing = (os.path.join(workdir, 'program.' + x) for x in ('asm', 'lst'))
    with open(source, 'w') as f:
        f.write(PROGRAM)
    _, _, symbols, core = asm703.assemble(source)
    return initload, core, symbols


def run(name, workdir, log):
    reader, unit = READERS[name]
    initload, program, at = build(workdir)
    blank = os.path.join(workdir, 'blank.core')
    with open(blank, 'wb') as f:
        f.write(bytes(2))
    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', blank, '--no-throttle'], log=log)
    try:
        session = Session(emu, workdir, log)

        def boot(what, frames):
            """Key the bootstrap in and thread INITLOAD with a tape behind it."""
            for a, words in pieces(program):
                emu.writew(a, [0] * len(words))
            emu.writew(KEYED, [int(w.replace('U', unit), 16) for w in BOOTSTRAP.split()])
            path = os.path.join(workdir, what)
            with open(path, 'wb') as f:
                f.write(bytes(40) + initload + bytes(40) + frames + bytes(20))
            emu.reset()
            # The bootstrap counts from an index of zero, which is RESET's
            # doing on the machine; the emulator's leaves the registers.
            emu.set_reg('IX', 0)
            emu.set_reg('PC', START)
            emu.tape(reader, path)

        def loaded(what, but=()):
            for a, words in pieces(program):
                have = session.core(a, len(words))
                wrong = [a + i for i, w in enumerate(words) if have[i] != w and a + i not in but]
                if wrong:
                    raise Failed('%s: %d words wrong, the first %04X' % (what, len(wrong), wrong[0]))

        parts = [origin(a) + data(words) for a, words in pieces(program)]
        good = b''.join(parts) + FILE_MARK + origin(0x8000 | at['START'])
        if CONTROL == 'frame':
            good = good[:20] + bytes([good[20] ^ 1]) + good[21:]
        boot('good', good)
        session.until(at['DONE'], 'loading a good tape', reason='hlt')
        loaded('a good tape', but=[at['TOTAL']])
        if session.core(at['TOTAL'], 1) != [TOTAL]:
            raise Failed('the program made %04X, not %04X' % (session.core(at['TOTAL'], 1)[0], TOTAL))

        (code, words), = pieces(program)[:1]
        boot('bad', origin(code) + data(words, bad=0 if CONTROL == 'sum' else 1)
             + data([1, 2, 3])
             + FILE_MARK + FILE_MARK
             + parts[1] + FILE_MARK + origin(0x8000 | at['START']))
        for what in ('the check word', 'the record that is no origin', 'the second file mark'):
            session.until(STOPPED, what, reason='hlt')
        session.until(at['DONE'], 'going on past the errors', reason='hlt')
        loaded('the tape with errors', but=[at['TOTAL']])
    finally:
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
        print('error: INITLOAD_CONTROL is one of %s' % ', '.join(CONTROLS), file=sys.stderr)
        return 1

    # The emulators run in a directory of their own: from the root the 703
    # would mount whatever platters are in disks/, write-through.
    workdir = tempfile.mkdtemp(prefix='ray703-initload-')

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
            outcomes = list(pool.map(one, READERS))
    finally:
        os.chdir(HERE)
        shutil.rmtree(workdir, ignore_errors=True)
    with open(LOG_FILE, 'wb') as log:
        log.write(b'\n'.join(text for _, text in outcomes))
    failures = [failure for failure, _ in outcomes if failure]
    for failure in failures:
        print('FAIL: ray703 initial loader test: %s (see %s)' % (failure, LOG_FILE), file=sys.stderr)
    if failures:
        return 1
    print('PASS: ray703 initial loader test, off the teletype\'s reader and off the high speed one (%s)' % EMU_BIN)
    return 0


if __name__ == '__main__':
    sys.exit(main())
