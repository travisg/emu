#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Raytheon's Symbolic Program Editor, DN 390941, under X-RAY, on the example
in its own document.

The tape is the University of Stuttgart's computer museum's, SYMED rev. B
(tools/fetch-roms.py puts it in roms/703/tapes). AL loads it and ET enters it
at 7FD. It prints BE and takes directives and the cards that go with them, each
opening on a line feed; +E has it read the source off the principal input unit,
make the changes and punch the result on the binary output unit, the cards
numbered between records as SYM I/PREP numbers them; and it asks for more.
With the teletype for both it stops before and after it punches, blinking a 2
and then a 3 in the accumulator until the operator clears it, for the punch to
be switched on and off.

The first edit is the document's: the program of its figure 1, the directives
of figure 2 as they were typed, and figure 3 for the answer. One session is on
the teletype alone, under X-RAY as listed; it goes on to a line the editor
refuses, a second edit of the tape it has just punched, and +X, back to X-RAY.
The other is on the high speed reader and punch, under the X-RAY of
run_ray703_punch_test.py, where the editor lists what it punches as well.

Negative controls, each of which must FAIL: EDIT_CONTROL=source (a card of the
source tape changed) and =typed (a directive for another line).
"""

import concurrent.futures
import os
import shutil
import sys
import tempfile
import traceback

import run_ray703_punch_test as punch_test
import run_ray703_xray_test as xray
from run_ray703_xray_test import Failed, Session, EMU_BIN, HERE, ROOT

from emudbg import Emu  # noqa: E402  -- the path is set up by the imports above
import tape703  # noqa: E402

TAPE_DIR = os.path.abspath(os.environ.get('TAPE_DIR', os.path.join(ROOT, 'roms', '703', 'tapes')))
LOG_FILE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(HERE, 'ray703_edit_test.log')
CONTROL = os.environ.get('EDIT_CONTROL', '')
CONTROLS = ('source', 'typed')

TAPE = 'SYMED_B.bin'
# Where ET enters it; where it reads a directive, and has read +E; and its
# pause's test of the accumulator, once a blink.
ENTRY, DIRECTIVE, EDIT, PAUSED = 0x7fd, 0x4c8, 0x51d, 0x7ed
PUNCH_ON, PUNCH_OFF = 2, 3

FIGURE_1 = """\
     ORIG  22
     LDX   CNT
     JMP   $-1
     LDX   CNT
     DXS   X'3F'
     SRC   1
     SLC   1
     STX   CNT
     JMP   22
CNT  D     X'7000'
     END""".split('\n')
FIGURE_2 = """\
+0
*    BLINKER PROGRAM
*        SET A BIT ON IN THE
*        ACR AND WATCH IT GO.
+2,2
STRT LDX   CNT
     DXS   1
+7,7
+9,9
     JMP   STRT""".split('\n')
FIGURE_3 = """\
*    BLINKER PROGRAM
*        SET A BIT ON IN THE
*        ACR AND WATCH IT GO.
     ORIG  22
STRT LDX   CNT
     DXS   1
     JMP   $-1
     LDX   CNT
     DXS   X'3F'
     SRC   1
     STX   CNT
     JMP   STRT
CNT  D     X'7000'
     END""".split('\n')

# Of figure 3: the comments out, a card in behind the ORIG, two for one, and
# what follows a directive's first blank ignored.
SECOND = """\
+1,3 NO COMMENTS
+4
     HLT
+13,13
CNT  D     X'0001'
TWO  D     2""".split('\n')
SECOND_EDIT = FIGURE_3[3:4] + ['     HLT'] + FIGURE_3[4:12] + ["CNT  D     X'0001'", 'TWO  D     2', '     END']


def source_tape(cards):
    """Cards as SYM I/PREP punches them, numbered between one and the next."""
    tape = bytes(20)
    for n, card in enumerate(cards, 1):
        tape += b'\x8a' + bytes(ord(c) | 0x80 for c in card) + b'\x8d' + bytes(3)
        tape += bytes(ord(c) | 0x80 for c in '%3d ' % n)
    return tape + bytes(20)


def run(name, workdir, log):
    fast = name == 'high speed'
    core, prompt, fill = (punch_test.high_speed if fast else punch_test.as_listed)(workdir)
    reader = 0 if fast else 1
    with open(os.path.join(TAPE_DIR, TAPE), 'rb') as f:
        editor = f.read()
    origin, image, _ = tape703.read_tape(editor)

    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', core, '--no-throttle'], log=log)
    try:
        session = Session(emu, workdir, log)

        def thread(what, frames):
            path = os.path.join(workdir, what)
            with open(path, 'wb') as f:
                f.write(frames)
            emu.tape(reader, path)

        def pause(bits):
            """Run to the editor's pause and clear the accumulator."""
            session.until(PAUSED, 'the pause with a %d' % bits)
            if emu.reg('AC') & 0xf != bits:
                raise Failed('it paused with %04X in the accumulator, not a %d' % (emu.reg('AC'), bits))

        def edit(what, typed, cards):
            """One edit: the cards on the tape it punches."""
            emu.key(''.join('\n%s\r' % line for line in typed + ['+E']))
            session.until(EDIT, '%s, +E' % what)
            session.printed()
            thread('source', source_tape(cards))
            punched = os.path.join(workdir, what)
            if fast:
                session.until(DIRECTIVE, what)
                emu.save_tape(punched)
            else:
                pause(PUNCH_ON)
                emu.tty_punch_on()
                emu.set_reg('AC', 0)
                pause(PUNCH_OFF)
                emu.tty_punch_off(punched)
                thread('none', b'')
                emu.set_reg('AC', 0)
                session.until(DIRECTIVE, 'asking for more')
            with open(punched, 'rb') as f:
                return [card.rstrip() for card in tape703.read_source(f.read())]

        def compare(what, have, want):
            for n, (a, b) in enumerate(zip(have + [None] * len(want), want + [None] * len(have)), 1):
                if a != b:
                    raise Failed('%s: card %d is %r, not %r' % (what, n, a, b))

        if fast:
            emu.set_reg('PC', 0x40)
        session.until(prompt, 'starting X-RAY')
        session.directive('AL', fill)
        thread('editor', editor)
        if not fast:
            session.until(xray.FILLED, 'AL', reason='hlt')
            thread('none', b'')
        session.until(prompt, 'AL')
        if emu.memw(origin, 4) != [image[i] << 8 | image[i + 1] for i in range(0, 8, 2)]:
            raise Failed('AL did not load the editor')
        session.directive('ET', ENTRY)
        session.until(DIRECTIVE, 'starting the editor')
        if not session.printed().strip().endswith('BE'):
            raise Failed('the editor did not say BE')

        cards = list(FIGURE_1)
        if CONTROL == 'source':
            cards[5] = '     SRC   2'
        typed = ['+8,8' if line == '+7,7' and CONTROL == 'typed' else line for line in FIGURE_2]
        first = edit('the example', typed, cards)
        compare('the example', first, FIGURE_3)
        if fast:
            listed = session.printed()
            missing = [card for card in FIGURE_3 if card.strip() not in listed]
            if missing:
                raise Failed('it did not list %r' % missing[0])
            return

        session.printed()
        said = len(emu.output)
        emu.key('\n+HELLO\r')
        emu.run()
        try:
            emu.wait_for_output('Q?', timeout=20, start=said)
        except TimeoutError:
            raise Failed('it did not refuse +HELLO: %r' % session.printed()) from None
        emu.halt()
        compare('the second edit', edit('the second edit', SECOND, first), SECOND_EDIT)
        emu.key('\n+X\r')
        session.until(prompt, '+X')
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
        print('error: EDIT_CONTROL is one of %s' % ', '.join(CONTROLS), file=sys.stderr)
        return 1
    if not os.path.isfile(os.path.join(TAPE_DIR, TAPE)):
        print('FAIL: ray703 edit test: no %s in %s' % (TAPE, TAPE_DIR), file=sys.stderr)
        print('fetch it with: tools/fetch-roms.py', file=sys.stderr)
        return 1

    # The emulators run in a directory of their own: from the root the 703
    # would mount whatever platters are in disks/, write-through.
    workdir = tempfile.mkdtemp(prefix='ray703-edit-')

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
        print('FAIL: ray703 edit test: %s (see %s)' % (failure, LOG_FILE), file=sys.stderr)
    if failures:
        return 1
    print('PASS: ray703 edit test, the example of DN 390941 on the teletype and on the high speed devices (%s)' % EMU_BIN)
    return 0


if __name__ == '__main__':
    sys.exit(main())
