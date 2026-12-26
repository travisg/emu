#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Raytheon's Symbolic Program Editor, DN 390941, in two versions, on the
example in its own document.

The tape is the University of Stuttgart's computer museum's, SYMED rev. B
(tools/fetch-roms.py puts it in roms/703/tapes), which runs under X-RAY: AL
loads it and ET enters it at 7FD. The listing is rev. E, of June 1970
(703/listings/390941E_SymbolicEditor_listing.txt); it loads over X-RAY, into 80
on, and runs under the Paper Tape I/O System, whose entries, unit table and memory
limit are where it looks for them. Its tape is punched here from the printed
words.

Either prints BE and takes directives and the cards that go with them, each
opening on a line feed; +E has it read the source off the principal input unit,
make the changes and punch the result on the binary output unit; and it asks
for more. With the teletype for both it stops before and after it punches,
blinking a 2 and then a 3 in the accumulator until the operator clears it, for
the punch to be switched on and off.

The first edit is the document's: the program of its figure 1, the directives
of figure 2 as they were typed, and figure 3 for the answer. Each version does
it on the teletype alone, going on to a line the editor refuses, a second edit
of the tape it has just punched, and +X, back where it came from; and on the
high speed reader and punch, where the editor lists what it punches as well --
rev. B under the X-RAY of run_ray703_punch_test.py.

PTIOS is not all that rev. E was written for. The editor punches a card's
number between records by setting the special format bit in its file table,
which PTIOS does not look at, so on the teletype each number comes out as a
record; on the high speed punch it leaves the numbers out itself.

A punched tape is read up to its file mark. Rev. E punches its last card again
behind it on the high speed punch: it means to clear the buffer for a blank
trailer on paper tape, and looks for the punch as device D, the reader, where
it is C (cards 466-469).

Negative controls, each of which must FAIL: EDIT_CONTROL=source (a card of the
source tape changed) and =typed (a directive for another line).
"""

import collections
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

TAPES = ('SYMED_B.bin', 'PTIOS.bin')
LISTING = os.path.join(HERE, '703', 'listings', '390941E_SymbolicEditor_listing.txt')

# Where an editor is entered; where it reads a directive, and has read +E; and
# its pause's test of the accumulator, once a blink.
Editor = collections.namedtuple('Editor', 'entry directive edit paused')
REV_B = Editor(0x7fd, 0x4c8, 0x51d, 0x7ed)
REV_E = Editor(0x0e5, 0x0f8, 0x14e, 0x42f)
PUNCH_ON, PUNCH_OFF = 2, 3
FILE_MARK = b'\x87'

# PTIOS's loader, and where a program goes to leave for PTIOS.
LOADER, MONITOR = 0x78, 0x40

# The version, and whether it is on the high speed devices.
SESSIONS = {
    'rev. B, teletype': (REV_B, False),
    'rev. B, high speed': (REV_B, True),
    'rev. E, teletype': (REV_E, False),
    'rev. E, high speed': (REV_E, True),
}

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


def compare(what, have, want):
    for n, (a, b) in enumerate(zip(have + [None] * len(want), want + [None] * len(have)), 1):
        if a != b:
            raise Failed('%s: card %d is %r, not %r' % (what, n, a, b))


def under_xray(session, workdir, thread, fast, prompt, fill):
    """Rev. B, loaded and entered: where +X goes."""
    emu = session.emu
    with open(os.path.join(TAPE_DIR, 'SYMED_B.bin'), 'rb') as f:
        editor = f.read()
    origin, image, _ = tape703.read_tape(editor)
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
    session.directive('ET', REV_B.entry)
    return prompt


def under_ptios(session, workdir, thread, fast, start):
    """Rev. E off its listing, loaded and entered: where +X goes."""
    path = os.path.join(workdir, 'rev-e.tape')
    punch_test.tool('xraylist.py', LISTING, '--tape', path)
    with open(path, 'rb') as f:
        editor = f.read()
    session.emu.set_reg('PC', start)
    # everything is the teletype until it is told otherwise
    session.emu.key(''.join(' \n%s\r' % line for line in (['2:R', '4:R', '5:P'] if fast else []) + ['AL']))
    session.until(LOADER, 'PTIOS')
    thread('editor', editor)
    session.until(REV_E.entry, 'loading the editor')
    if not fast:
        thread('none', b'')
    return MONITOR


def ptios(workdir):
    """PTIOS in core as its bootstrap leaves it, and where it starts."""
    with open(os.path.join(TAPE_DIR, 'PTIOS.bin'), 'rb') as f:
        origin, image, _ = tape703.read_tape(f.read())
    core = os.path.join(workdir, 'ptios.core')
    with open(core, 'wb') as f:
        f.write(bytes(origin * 2) + image)
    return core, origin


def run(name, workdir, log):
    editor, fast = SESSIONS[name]
    if editor is REV_B:
        core, *how = (punch_test.high_speed if fast else punch_test.as_listed)(workdir)
        start = under_xray
    else:
        core, *how = ptios(workdir)
        start = under_ptios
    # PTIOS reads a character ahead of a request, which a blank is there for
    opening = '\n' if editor is REV_B else ' \n'

    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', core, '--no-throttle'], log=log)
    try:
        session = Session(emu, workdir, log)

        def thread(what, frames):
            path = os.path.join(workdir, what)
            with open(path, 'wb') as f:
                f.write(frames)
            emu.tape(0 if fast else 1, path)

        def pause(bits):
            """Run to the editor's pause for the operator."""
            session.until(editor.paused, 'the pause with a %d' % bits)
            if emu.reg('AC') & 0xf != bits:
                raise Failed('it paused with %04X in the accumulator, not a %d' % (emu.reg('AC'), bits))

        def edit(what, typed, cards):
            """One edit: the cards on the tape it punches."""
            emu.key(''.join(opening + line + '\r' for line in typed + ['+E']))
            session.until(editor.edit, '%s, +E' % what)
            session.printed()
            thread('source', source_tape(cards))
            punched = os.path.join(workdir, what)
            if fast:
                session.until(editor.directive, what)
                emu.save_tape(punched)
            else:
                pause(PUNCH_ON)
                emu.tty_punch_on()
                emu.set_reg('AC', 0)
                pause(PUNCH_OFF)
                emu.tty_punch_off(punched)
                thread('none', b'')
                emu.set_reg('AC', 0)
                session.until(editor.directive, 'asking for more')
            with open(punched, 'rb') as f:
                tape, mark, _ = f.read().partition(FILE_MARK)
            if not mark:
                raise Failed('%s: there is no file mark on the tape' % what)
            # rev. E's leader is a record of blank tape
            records = [record.rstrip() for record in tape703.read_source(tape) if record.strip('\0')]
            if editor is REV_E and not fast:
                numbers, records = records[1::2], records[::2]
                compare('%s, the numbers' % what, numbers, ['%3d' % n for n in range(1, len(records))])
            return records

        back = start(session, workdir, thread, fast, *how)
        session.until(editor.directive, 'starting the editor')
        if not session.printed().strip('\r\n\x03 ').endswith('BE'):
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
        emu.key(opening + '+HELLO\r')
        emu.run()
        try:
            emu.wait_for_output('Q?', timeout=20, start=said)
        except TimeoutError:
            raise Failed('it did not refuse +HELLO: %r' % session.printed()) from None
        emu.halt()
        compare('the second edit', edit('the second edit', SECOND, first), SECOND_EDIT)
        emu.key(opening + '+X\r')
        session.until(back, '+X')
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
    missing = [name for name in TAPES if not os.path.isfile(os.path.join(TAPE_DIR, name))]
    if missing:
        print('FAIL: ray703 edit test: no %s in %s' % (' or '.join(missing), TAPE_DIR), file=sys.stderr)
        print('fetch with: tools/fetch-roms.py', file=sys.stderr)
        return 1

    # The emulators run in a directory of their own: from the root the 703
    # would mount whatever platters are in disks/, write-through.
    workdir = tempfile.mkdtemp(prefix='ray703-edit-')

    def one(name):
        own = os.path.join(workdir, name.replace(', ', '-').replace(' ', '-'))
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
            outcomes = list(pool.map(one, SESSIONS))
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
    print('PASS: ray703 edit test, the example of DN 390941, rev. B and rev. E, on the teletype and on the high speed devices (%s)' % EMU_BIN)
    return 0


if __name__ == '__main__':
    sys.exit(main())
