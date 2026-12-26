#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Drive X-RAY EXEC and the relocating loader as an operator did in 1968, both
from the listings in test/703/listings, with every tape read and punched by
the machine on the teletype. Two sessions, side by side.

**The loader's** loads, links and runs a program. X-RAY alone is in core at the start. Its AL reads the loader's absolute tape,
and from there X-RAY's IL, CL, ET and T are the loader's, entered through the
three jumps at the top of the word page (7FD-7FF) and through RBEG (55). The
program is two modules asm703.py --object writes:

- MAIN has X-RAY print a line, and while the teletype prints it calls TOTL
  twice, in the other module, and then prints what came back in hex.
- PART adds up the numbers from COUN, a word of MAIN's, down to 1.

so each refers to the other, one name undefined when it is met and one
already defined, which are the loader's two ways of filling a reference.
asm703.py writes no NTRY or EXTN codes; `link` puts them into its text.

The session: AL; IL of MAIN alone, whose map shows TOTL undefined; T, which
prints MS and halts, and on RUN goes back to X-RAY; CL of PART; the map
again; T, which runs it. What has to hold: the loader in core is its
listing's printed words, the program in core is what tools/reload703.py
places, the maps and the MS are as the loader's front matter describes them,
and the sum printed is the host's. The sum is right only if X-RAY's interrupt
entry (21E) saves and restores a program running in another page than its
own, which it can since the entry sequence loads EXR with the page of the
service routine (704 technical manual 4-401).

What the software wants of its operator:

- A directive is a line feed, the directive and a carriage return, and the
  reader is started after it: a tape running while X-RAY reads its keyboard
  is read as typing.
- AL halts when the tape is in, for the reader to be stopped.
- The loader has always asked for one record more than it needs, so a BELL
  follows each module for it to take, and another is the end of file.

**X-RAY's own** is the directives that need no loader, each held to what the
front matter of DN 390779 says it does, its own examples among them: H (hex
correction, 53 characters of it, and on from the last H when the address is
negative), BB (blank buffer), D, DA and ID, T with an address, the dump a
program calls through word 56, `??` for what is no directive, and the
teletype driver's two corrections, RUBOUT for a character and the left arrow
for a line. IO does nothing in this build, which has no unit to assign. Last,
P punches part of core on the teletype's punch, switched on at the halt P
makes for it; the tape has to be right to the frame, and AL has to put it
back.

The left arrow is why the keyboard runs at its own speed here: the driver
starts the read over with a DIN that drops whatever the teletype holds, and
under --fast-io that is the line feed of the line typed next.

Paced on breakpoints at X-RAY's prompt (266) and the routine each directive
enters, at the teletype's own ten characters a second of machine time.

Negative controls, each of which must FAIL: XRAY_CONTROL=checksum (a frame of
MAIN's tape changed), =bell (no BELL behind MAIN for the read ahead),
=unlinked (PART never loaded), =answer (the wrong sum expected), =off (the
teletype's punch never switched on) and =punched (a frame of the punched tape
changed before AL reads it).
"""

import concurrent.futures
import contextlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
TOOLS = os.path.join(ROOT, 'tools')
sys.path.insert(0, TOOLS)

from emudbg import Emu  # noqa: E402
import reload703  # noqa: E402
import tape703  # noqa: E402

EMU_BIN = os.path.abspath(os.environ.get('EMU_BIN', os.path.join(ROOT, 'target', 'debug', 'emu')))
ROM_DIR = os.path.join(ROOT, 'roms', '703')
LOG_FILE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(HERE, 'ray703_xray_test.log')
CONTROL = os.environ.get('XRAY_CONTROL', '')
CONTROLS = ('checksum', 'bell', 'unlinked', 'answer', 'off', 'punched')
TIMEOUT = float(os.environ.get('XRAY_TIMEOUT', '180'))

# X-RAY: its prompt and AL's routine. The loader: where its tape begins, IL's
# routine and CL's, and the halt behind an MS message.
PROMPT, FILL, LOADER, RLOAD, LLOAD, MISSING = 0x266, 0x3a6, 0x545, 0x5d0, 0x5d8, 0x5f3
# The words behind the halts AL makes for the reader to be stopped and P for
# the punch to be switched on, and the date and the name.
FILLED, PUNCH_ON, DATE, NAME = 0x3b8, 0x35b, 0x5d, 0x61
# Where the loader puts the first module.
BASE = 0x800

COUNT = 9000
LINE = 'ADDING UP WHILE THIS PRINTS '

MAIN = '''\
FIOT    RES     8
SIZE    DATA    %(size)d
TWO     DATA    2
COUN    DATA    %(count)d
SUM     DATA    0
OUT     RES     2
LINE    DATA    %(line)s
DIGIT   DATA    X'B0'
NINE    DATA    X'B9'
SEVEN   DATA    7
XF      DATA    X'F'
; OPEN, DOIO, STAT are X-RAY's, at 42, 44 and 46
START   SML     0
        JSX     X'42',FIOT,LINE,SIZE,3,X'E',0
        SML     0
        JSX     X'44',FIOT
        CLR
; TOTL's chain: the second call holds the address of the first, which ends it
CALL1   DATA    X'27FF'
CALL2   JSX     CALL1
        STW     SUM
        SML     0
        JSX     X'46',FIOT
        JSX     HEX
        SRC     8
        STW     OUT
        JSX     HEX
        SRC     8
        STW     OUT+1
        SML     0
        JSX     X'44',FIOT,OUT,TWO
        SML     0
        JSX     X'46',FIOT
        SML     0
        JMP     X'40'
; the next two digits of SUM, low half first as they come
HEX     SUBR
        JSX     NIBBLE
        STW     HIGH
        JSX     NIBBLE
        SLL     8
        ORI     HIGH
        EXIT    HEX
HIGH    DATA    0
NIBBLE  SUBR
        LDW     SUM
        SLC     4
        STW     SUM
        AND     XF
        ADD     DIGIT
        CMW     NINE
        SLE
        ADD     SEVEN
        EXIT    NIBBLE
        END     START
'''
PART = '''\
; ACR plus the numbers from COUN down to 1. END names word 0, which is how
; a module says it has no address to start at.
ONE     DATA    1
TOTL    SUBR
        STW     SUM
COUNT   DATA    X'87FF'         ; LDW COUN, for the loader to fill
        STW     LEFT
LOOP    LDW     SUM
        ADD     LEFT
        STW     SUM
        LDW     LEFT
        SUB     ONE
        STW     LEFT
        SAZ
        JMP     LOOP
        LDW     SUM
        EXIT    TOTL
SUM     DATA    0
LEFT    DATA    0
        END     ONE
'''


class Failed(Exception):
    pass


def words(text):
    """Text as DATA's operand, two characters to a word, the eighth bit set."""
    codes = [ord(c) | 0x80 for c in text]
    return ','.join("X'%02X%02X'" % pair for pair in zip(codes[::2], codes[1::2]))


def assemble(workdir, name, source):
    """The module's object and its symbols."""
    path = os.path.join(workdir, name)
    with open(path + '.asm', 'w') as f:
        f.write(source)
    r = subprocess.run([sys.executable, os.path.join(TOOLS, 'asm703.py'), path + '.asm', '--object', path + '.obj',
                        '-l', path + '.lst'], capture_output=True, text=True)
    if r.returncode:
        raise Failed('%s does not assemble: %s' % (name, (r.stdout + r.stderr).strip()))
    with open(path + '.lst') as f:
        symbols = {n: int(v, 16) for n, v in re.findall(r'^  (\S+) +([0-9A-F]{4})$', f.read(), re.M)}
    with open(path + '.obj', 'rb') as f:
        return f.read(), symbols


def link(obj, entries, externals):
    """A module with NTRY and EXTN codes in front of its END: `entries` maps
    a name to its word and `externals` a name to the last word of its chain."""
    text = reload703.Text(obj)
    reload703.load(text, [0], names={})
    end = text.at - 3
    out = bytearray(text.text[:end])
    for code, names in ((0x05, entries), (0x02, externals)):
        for name, word in names.items():
            out += bytes([code]) + bytes(ord(c) | 0x80 for c in name.ljust(8)) + word.to_bytes(2, 'big')
    out += text.text[end:text.at]
    records = bytearray()
    for i in range(0, len(out), 92):
        body = b'\0' + bytes(out[i:i + 92]).ljust(92, b'\0')
        records += body + bytes([((sum(body) >> 8) + sum(body)) & 0xff])
    return bytes(records)


def placed(modules):
    """What the loader should make of the modules: core and the names."""
    core, symbols, chains, at = {}, {}, [], BASE
    for obj in modules:
        names = {}
        module, _, sizes, _ = reload703.load(obj, [at], names=names)
        core.update(module)
        symbols.update(names['entries'])
        chains += names['externals']
        at += sizes[0]
    for name, head in chains:
        if name in symbols:
            reload703.string11(core, head, symbols[name], name)
    return core, symbols


class Session:
    def __init__(self, emu, workdir, log):
        self.emu, self.workdir, self.log = emu, workdir, log
        self.seen = 0
        self.deadline = time.monotonic() + TIMEOUT

    def printed(self):
        text = bytes(c & 0x7f for c in self.emu.output[self.seen:]).replace(b'\0', b'').decode('ascii')
        self.seen = len(self.emu.output)
        return text

    def until(self, addr, what, reason='break'):
        """Run to `addr`, where a breakpoint or a HLT stops it."""
        if reason == 'break':
            self.emu.add_break(addr)
        self.emu.run()
        try:
            ev = self.emu.wait_stopped(max(0.1, self.deadline - time.monotonic()))
        except TimeoutError:
            self.emu.halt()
            raise Failed('%s: it went no further, at %04X, having printed %r'
                         % (what, self.emu.status()['pc'], self.printed())) from None
        if ev.pc != addr or ev.reason != reason:
            raise Failed('%s: stopped (%s) at %04X, having printed %r' % (what, ev.reason, ev.pc, self.printed()))
        if reason == 'break':
            self.emu.remove_break(addr)

    @staticmethod
    def text(chars):
        """Characters as they lie in core, two to a word."""
        codes = [ord(c) | 0x80 for c in chars]
        return [hi << 8 | lo for hi, lo in zip(codes[::2], codes[1::2])]

    def tape(self, name, frames):
        """Start a tape in the teletype's reader; no frames stops it."""
        path = os.path.join(self.workdir, name)
        with open(path, 'wb') as f:
            f.write(frames)
        self.emu.tape(1, path)

    def directive(self, text, routine):
        """Type a directive at the prompt and run to the routine it enters."""
        self.printed()
        self.emu.key('\n' + text + '\r')
        self.until(routine, text)

    def load(self, text, routine, name, frames):
        self.directive(text, routine)
        self.tape(name, frames)
        self.until(PROMPT, text)
        self.tape('none', b'')

    def run_directive(self, text):
        """Type a directive that comes back to X-RAY, and what it printed."""
        self.printed()
        self.emu.key('\n' + text + '\r')
        self.emu.step()                 # off the prompt, which is where it stops
        self.until(PROMPT, text)
        return self.printed().replace('\n' + text + '\r\n', '', 1)

    def core(self, start, count):
        out = []
        while count:
            n = min(count, 64)
            out += self.emu.memw(start, n)
            start, count = start + n, count - n
        return out


def compare(what, have, want):
    wrong = [a for a in sorted(want) if have[a] != want[a]]
    if wrong:
        a = wrong[0]
        raise Failed('%s: %d of %d words wrong, the first %04X: %04X, not %04X'
                     % (what, len(wrong), len(want), a, have[a], want[a]))


def expect(what, have, want):
    """The lines of a printout, blanks at their ends dropped."""
    lines = [line.rstrip() for line in have.replace('\n', '\r').split('\r') if line.strip()]
    if lines != want:
        raise Failed('%s printed %r, not %r' % (what, lines, want))


def load_and_link(workdir, log):
    main, at = assemble(workdir, 'main', MAIN % {'size': len(LINE) // 2, 'count': COUNT, 'line': words(LINE)})
    main = link(main, {'COUN': at['COUN']}, {'TOTL': at['CALL2']})
    part, its = assemble(workdir, 'part', PART)
    part = link(part, {'TOTL': its['TOTL']}, {'COUN': its['COUNT']})
    core, symbols = placed([main, part])

    main_tape, part_tape = reload703.punch([main]), reload703.punch([part])
    if CONTROL == 'checksum':
        main_tape = main_tape[:140] + bytes([main_tape[140] ^ 1]) + main_tape[141:]
    if CONTROL == 'bell':
        main_tape = main_tape[:-1]
    with open(os.path.join(ROM_DIR, 'loader.tape'), 'rb') as f:
        loader = f.read()
    origin, image, _ = tape703.read_tape(loader)
    # up to the image's carriage return: the operator stops the reader there
    loader = loader[:loader.index(image) + len(image) + 1]

    with xray(workdir, log) as session:
        emu = session.emu
        session.directive('AL', FILL)
        session.tape('loader.tape', loader)
        session.until(FILLED, 'AL', reason='hlt')
        want = {origin + i // 2: image[i] << 8 | image[i + 1] for i in range(0, len(image), 2)}
        have = session.core(origin, len(want))
        compare('the loader', dict(zip(sorted(want), have)), want)
        session.until(PROMPT, 'AL')

        session.load('IL', RLOAD, 'main.tape', main_tape)
        coun = 'COUN  %04X' % symbols['COUN']
        expect('ET, half loaded', session.run_directive('ET'), [coun, 'TOTL  0000 _'])
        session.directive('T ', MISSING - 2)
        session.until(MISSING + 1, 'T, half loaded', reason='hlt')
        expect('T, half loaded', session.printed().replace('T ', '', 1), ['TOTL  0000 _', 'MS'])
        session.until(PROMPT, 'back from MS')

        if CONTROL != 'unlinked':
            session.load('CL', LLOAD, 'part.tape', part_tape)
        have = session.core(BASE, len(core))
        compare('the program', dict(zip(sorted(core), have)), core)
        expect('ET', session.run_directive('ET'), [coun, 'TOTL  %04X' % symbols['TOTL']])

        total = COUNT * (COUNT + 1) & 0xffff
        if CONTROL == 'answer':
            total ^= 1
        expect('T', session.run_directive('T '), [LINE.rstrip(), '%04X' % total])
        return '%d words of loader and %d of program, %04X printed' % (len(want), len(core), total)


def commands(workdir, log):
    def dumped(addr, contents):
        """A dump's line."""
        return '%04X  %s' % (addr, '  '.join('%04X' % w for w in contents))

    with xray(workdir, log) as session:
        def do(text, printed=(), at=None, core=()):
            """A directive: the lines it prints and the words it leaves."""
            expect(text, session.run_directive(text), list(printed))
            if at is not None:
                compare(text, dict(enumerate(session.core(at, len(core)), at)), dict(enumerate(core, at)))

        jumps = session.core(0x40, 8)
        do('H 900,1,2,ABCD,FFFF', at=0x900, core=[1, 2, 0xabcd, 0xffff, 0])
        do('H 8000,5,6', at=0x900, core=[1, 2, 0xabcd, 0xffff, 5, 6, 0])
        do('H 400,' + ','.join(str(n) for n in range(1, 20)), at=0x400,
           core=[int(str(n), 16) for n in range(1, 20)] + [0])
        do('H 900,12345', at=0x900, core=[0x2345, 2])       # the last four digits
        do('BB920,1234,10', at=0x91f, core=[0] + [0x1234] * 16 + [0])
        line = [0x2345, 2, 0xabcd, 0xffff, 5, 6, 0, 0]
        do('D 900,907', [dumped(0x900, line)])
        do('D 900,908', [dumped(0x900, line), dumped(0x908, [0] * 8)])
        do('DA11/28/67', at=DATE, core=session.text('11/28/67'))
        do('IDCOMP PROG', at=NAME, core=session.text('COMP PRO'))
        do('DA12/25/68', at=DATE, core=session.text('12/25/68COMP PRO'))
        do('IO2,12')
        do('XX', ['??'])
        do('D 41\x7f0,40', [dumped(0x40, jumps)])
        do('H 900,7777_\nD 40,40', [dumped(0x40, jumps)], at=0x900, core=[0x2345])
        # JSX to the dump's word with two addresses after it, and back to X-RAY
        do('H A00,80,2056,900,907,80,1040')
        do('T A00', [dumped(0x900, line)])

        # every eight-channel value that means something to the driver
        body = [0x1234, 0x8a00, 0x0000, 0xffff, 0x8d87, 0x0087, 0xdf7f]
        session.emu.writew(0x900, body)
        session.printed()
        session.emu.key('\nP 900,%X\r' % (0x900 + len(body)))
        session.until(PUNCH_ON, 'P', reason='hlt')
        if CONTROL != 'off':
            session.emu.tty_punch_on()
        session.until(PROMPT, 'P')
        path = os.path.join(workdir, 'punched.tape')
        session.emu.tty_punch_off(path)
        with open(path, 'rb') as f:
            tape = f.read()
        want = bytes.fromhex('8a000209008d') + bytes(3) + b'\x8a' + (2 * len(body)).to_bytes(2, 'big')
        want += b''.join(w.to_bytes(2, 'big') for w in body) + b'\x8d'
        if tape.strip(b'\0') != want:
            raise Failed('P punched %s, not %s' % (tape.strip(b'\0').hex(), want.hex()))
        if not tape.startswith(bytes(50)) or not tape.endswith(bytes(50)):
            raise Failed('P punched no leader or no trailer')
        if CONTROL == 'punched':
            tape = tape[:-60] + bytes([tape[-60] ^ 0x10]) + tape[-59:]
        do('BB900,0,10', at=0x900, core=[0] * 16)
        session.directive('AL', FILL)
        session.tape('again.tape', tape)
        session.until(FILLED, 'AL', reason='hlt')
        session.tape('none', b'')
        compare('AL of what P punched', dict(enumerate(session.core(0x900, 8), 0x900)),
                dict(enumerate(body + [0], 0x900)))
        return 'X-RAY\'s other directives, %d frames punched and read back' % len(tape)


@contextlib.contextmanager
def xray(workdir, log):
    """X-RAY started and at its prompt; what it printed goes to the log."""
    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', os.path.join(ROM_DIR, 'xray.bin'), '--no-throttle'], log=log)
    try:
        session = Session(emu, workdir, log)
        session.until(PROMPT, 'starting X-RAY')
        yield session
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
        print('error: XRAY_CONTROL is one of %s' % ', '.join(CONTROLS), file=sys.stderr)
        return 1

    # The emulator runs in a directory of its own: from the root the 703
    # would mount whatever platters are in disks/, write-through.
    workdir = tempfile.mkdtemp(prefix='ray703-xray-')

    def one(session):
        """A session's outcome: what it did, or how it failed, and its log."""
        own = os.path.join(workdir, session.__name__)
        os.mkdir(own)
        with open(own + '.log', 'w+b') as log:
            try:
                done, failure = session(own, log), None
            except Exception as e:
                log.write(('\n--- failure ---\n' + traceback.format_exc()).encode())
                done, failure = None, str(e) if isinstance(e, Failed) else repr(e)
            log.seek(0)
            return done, failure, ('=== %s ===\n' % session.__name__).encode() + log.read()

    try:
        os.chdir(workdir)
        with concurrent.futures.ThreadPoolExecutor() as pool:
            outcomes = list(pool.map(one, (load_and_link, commands)))
    finally:
        os.chdir(HERE)
        shutil.rmtree(workdir, ignore_errors=True)
    with open(LOG_FILE, 'wb') as log:
        log.write(b'\n'.join(text for _, _, text in outcomes))
    failures = [failure for _, failure, _ in outcomes if failure is not None]
    for failure in failures:
        print('FAIL: ray703 xray test: %s (see %s)' % (failure, LOG_FILE), file=sys.stderr)
    if failures:
        return 1
    print('PASS: ray703 xray test: %s (%s)' % ('; '.join(done for done, _, _ in outcomes), EMU_BIN))
    return 0


if __name__ == '__main__':
    sys.exit(main())
