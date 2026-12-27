#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Hold ASM, REX's assembler (util/asm.asm), to ../tools/asm703.py.

Each session boots REX off a platter of its own and types ASM at it, and
what lands on the platter has to be asm703.py's module for the same deck,
to the byte. The sessions run side by side:

  * the utilities, behind the API, the macros and the library;
  * the test modules, and asmt.asm, a deck with every kind of card;
  * the shell, and EDIT;
  * both BASICs, whose decks are written without the library;
  * ASM itself;
  * three assemblies at once, more than core holds, so that each is put out
    to the disc and brought back in the middle of its work;
  * a deck of mistakes: every card asm703.py refuses has to be complained
    of, with the message expected of it, and no module written;
  * use: a program assembled and run, its source on the data platter and
    the API on the system's; one assembled behind the prompt; a Ctrl-C;
    and the pool's free words the same afterwards.

A deck is never given the name of a program already on its platter, so a
module that is there was written by the session, and the paper has to say
how many words it is.

The platter's API, macros and library are the squeezed ones (squeeze.py) and
asm703.py is given the originals, so the squeezing is tested too.

Negative controls, each of which must FAIL: ASM_CONTROL=bytes (a location in
a byte reference not doubled), =part (a library part never asked for a
second time), =again (a block of the heap begun without a macro being told
where it goes on), =quiet (mistakes complained of and the module written all
the same).
"""

import contextlib
import os
import re
import subprocess
import sys
import tempfile
import time
import traceback
from concurrent.futures import ProcessPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, 'tools'))

from emudbg import Emu  # noqa: E402

EMU_BIN = os.path.abspath(os.environ.get('EMU_BIN', os.path.join(ROOT, 'target', 'debug', 'emu')))
BUILD = os.path.join(HERE, 'build')
G703 = os.path.join(ROOT, 'test', '703')
ASM703 = os.path.join(ROOT, 'tools', 'asm703.py')
MKDISC = os.path.join(ROOT, 'tools', 'mkdisc703.py')
FS703 = os.path.join(HERE, 'fs703.py')
LOG_FILE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(BUILD, 'asm_test.log')
CONTROL = os.environ.get('ASM_CONTROL', '')
SWAP_SECTORS = 1024
PROMPT = re.compile(rb'REX>')

# What a control changes in util/asm.asm: the card, and what it becomes.
CONTROLS = {
    'bytes': ('.N2             LDW     BYT ', '.N2             CLR             '),
    'part': ('                CMW     =F.REF\n                JNE     .NX\n', '                JMP     .NX\n'),
    'again': ("                LDW     =X'FFFE'\n                STW     *0\n", "                LDW     =X'FFFF'\n                STW     *0\n"),
    'quiet': ('                INC     NERR\n', ''),
}


def here(name):
    return os.path.join(HERE, name)


API, MAC, LIB = here('build/rexapi.asm'), here('rexmac.asm'), here('rexlib.asm')
# The three every platter has, as the makefile squeezes them.
SQUEEZED = {'API': 'build/api.as', 'MAC': 'build/mac.as', 'LIB': 'build/lib.as'}
BASE = {'API': API, 'MAC': MAC, 'LIB': LIB}


def behind(name, path):
    """A deck of a file behind the API, the macros and the library."""
    return {**BASE, name: here(path)}


BASIC = {'API': API, 'BREX': here('brex.asm'), 'BRTASK': here('brtask.asm'), 'BASIC': os.path.join(G703, 'bcore.asm')}
FBASIC = {'API': API, 'MAC': MAC, 'FBREX': here('fbrex.asm'), 'MLIB': os.path.join(G703, 'mlib.asm'),
          'FPBAS': os.path.join(G703, 'fpbas.asm'), 'BRTASK': here('brtask.asm'),
          'FBASIC': os.path.join(G703, 'bcore.asm')}

# A macro longer than a block of ASM's heap (HBLK there, a character to the
# word), and called on both sides of another.
LONG = ('LONG    MACRO   N\n' + ''.join('.L%-6dLDW     *%d+N               \n        JMP     .L%d\n' % (i, i, i)
                                        for i in range(100))
        + '        ENDM\nSTART   LONG    1\n        JMP     START\n        LONG    2\n        END     START\n')

# The decks of each session, by the module's name; a deck's file may be the
# text itself.
DECKS = {
    'utilities': [behind(u.upper(), 'util/%s.asm' % u)
                  for u in ('type', 'copy', 'del', 'ren', 'squish', 'dump', 'put', 'dir')],
    'modules': [behind('ASMT', 'asmt.asm')] + [behind(m.upper(), m + '.asm')
                                               for m in ('hello', 'nap', 'blip', 'hog', 'far', 'dskt', 'fst', 'plat')]
               + [{'LONG': LONG}],
    'shell': [behind('SHELL2', 'shell.asm')],
    'basic': [BASIC],
    'fbasic': [FBASIC],
    'edit': [behind('EDIT', 'util/edit.asm')],
    'itself': [behind('ASM2', 'util/asm.asm')],
}

# Cards ASM has to complain of, and what of. The ones marked are mistakes to
# it and not to asm703.py, as util/asm.asm's header says.
OURS = True
BAD = [
    ('BAD     LDW     NOPE', 'UNDEFINED'),
    ('        FROB    1', 'NO SUCH OPERATION'),
    ('        LDW     K.OPEN', 'NO PAGE SELECTED'),
    ('DUP     WORD    1', None),
    ('DUP     WORD    2', 'DEFINED TWICE'),
    ('        SRL     16', 'OUT OF RANGE'),
    ('        IXS     300', 'OUT OF RANGE'),
    ('        WORD    BAD*3', 'BAD RELOCATION'),
    ('        WORD    1+', 'SYNTAX'),
    ('        WORD    (1', 'SYNTAX'),
    ('        LDW     *BAD', 'BAD RELOCATION'),
    ("        LDW     *X'800'", 'OUT OF RANGE'),
    ('        RES     BELOW', 'DEFINED BELOW'),
    ('        TRUE    BELOW=1', 'DEFINED BELOW', OURS),
    ('        ENDC', None),
    ('        ENDC', 'ENDC OUT OF PLACE'),
    ('        TEXT    "ODD"', 'SYNTAX'),
    ('        JNZ     A,B', 'MACRO'),
    ('        JMP     .NONE', 'UNDEFINED'),
    ('        LDW     =NOPE2', 'UNDEFINED'),
    ('        DOT     1', 'SYNTAX'),
    ('        CLR     5', 'SYNTAX'),
    ('        STW     =1', 'SYNTAX'),
    ('        WORD    BAD*BAD', 'BAD RELOCATION'),
    ("        WORD    'ABC'", 'SYNTAX'),
    ('        TEXT    "OPEN', 'SYNTAX'),
    ('        EXIT    NOPE3', 'UNDEFINED'),
    ('BELOW   EQU     1', None),
    ('TENLETTERS WORD 1', 'TOO LONG', OURS),
    ('        MPY     BAD*2', 'BAD RELOCATION'),
    ('        LDX     =$', 'SYNTAX'),
    ('        ORG     100', 'BAD RELOCATION'),
    ('GOOD    WORD    7', None),
    ('        ENDM', 'MACRO'),
    ('        END     5', 'BAD RELOCATION'),
]
# Whole decks that are wrong, and what is said of each.
WRONG = [
    ('NOEND', 'X WORD 1\n', 'NO END'),
    ('SELF', 'L MACRO\n L\n ENDM\nX L\n END X\n', 'MACRO'),
    ('OPEN', 'X TRUE 1=1\n WORD 1\n END X\n', 'ENDC OUT OF PLACE'),
    ('BIG', 'X RES 2049\n END X\n', 'TOO BIG FOR A PAGE'),
]


class Failed(Exception):
    pass


def tool(*argv):
    r = subprocess.run([sys.executable, *map(str, argv)], capture_output=True, text=True)
    if r.returncode:
        raise Failed('%s: %s' % (os.path.basename(argv[0]), (r.stdout + r.stderr).strip()))


def host(files, workdir):
    """asm703.py's module for a deck, or None, and what it said."""
    out = os.path.join(workdir, 'host.obj')
    r = subprocess.run([sys.executable, ASM703, *files, '--object', out], capture_output=True, text=True)
    if r.returncode:
        return None, r.stderr
    with open(out, 'rb') as f:
        return f.read(), r.stderr


class Session:
    """REX up on a platter with ASM and these sources, and commands typed at it."""

    def __init__(self, workdir, asm, sources, data=None):
        self.workdir = workdir
        self.image = os.path.join(workdir, 'rex.img')
        tool(MKDISC, self.image, '--force', '--boot', os.path.join(BUILD, 'boot.bin'))
        add = ['--add-high', 'SHELL', os.path.join(BUILD, 'shell.obj'), '--add-high', 'ASM', asm]
        tool(FS703, self.image, '--sys', os.path.join(BUILD, 'rex.bin'), '--swap', SWAP_SECTORS,
             *add, *self.files(sources))
        if data:
            os.makedirs(os.path.join(workdir, 'disks'))
            unit1 = os.path.join(workdir, 'disks', 'ray703-disc1.img')
            tool(MKDISC, unit1)
            tool(FS703, unit1, '--dir', *self.files(data))
        old = os.getcwd()
        os.chdir(workdir)       # whatever platters are in disks/ here are mounted
        try:
            self.emu = Emu.spawn([EMU_BIN, '-s', 'ray703-load', '-r', self.image,
                                  '--no-throttle', '--fast-io', '--halt'])
        finally:
            os.chdir(old)
        self.at = 0
        self.emu.run()
        self.wait(PROMPT)

    def files(self, sources):
        """fs703.py's arguments for {name: a path, or the text itself}."""
        args = []
        for name, source in sources.items():
            if not os.path.isabs(source):
                path = os.path.join(self.workdir, name + '.as')
                with open(path, 'w') as f:
                    f.write(source)
                source = path
            args += ['--add', name + '.AS', source]
        return args

    def wait(self, pattern, timeout=120):
        m = self.emu.wait_for_output(pattern, timeout=timeout, start=self.at)
        self.at = m.end()
        return m

    def say(self, line):
        """A command, and what it printed up to the next prompt."""
        self.emu.wait_quiet()
        start = len(self.emu.output)
        self.emu.key(line + '\r')
        end = self.wait(PROMPT).start()
        return bytes(self.emu.output[start:end]).decode('latin-1')

    def file(self, name):
        """A file on the platter, or None."""
        out = os.path.join(self.workdir, 'got')
        r = subprocess.run([sys.executable, FS703, self.image, '--get', name, out], capture_output=True)
        if r.returncode:
            return None
        with open(out, 'rb') as f:
            return f.read()

    def check(self, name, said, want):
        """The module `name` is `want`, and ASM said it had written one."""
        got = self.file(name + '.RX')
        if not re.search(r'(?<!\w)%s\.RX \d+ WORDS\r' % name, said) or got is None:
            raise Failed('%s: no module: %s' % (name, said.strip()[-300:]))
        if got != want:
            n = next((i for i, (a, b) in enumerate(zip(got, want)) if a != b), min(len(got), len(want)))
            raise Failed('%s: byte %d of %d is not asm703.py\'s' % (name, n, len(want)))

    def close(self):
        emu = self.emu
        if emu.child.poll() is None:
            emu.child.kill()
        emu.child.wait()
        emu.close()


def squeezed(deck):
    """The deck's sources as the platter has them."""
    return {name: here(SQUEEZED[name]) if name in SQUEEZED else path for name, path in deck.items()}


@contextlib.contextmanager
def session(workdir, asm, sources, papers, data=None):
    s = Session(workdir, asm, sources, data)
    try:
        yield s
    finally:
        papers.append(bytes(s.emu.output))
        s.close()


def assemble(workdir, asm, decks, papers):
    sources = {}
    for deck in decks:
        for name, source in deck.items():
            if '\n' in source:
                deck[name] = os.path.join(workdir, name + '.asm')
                with open(deck[name], 'w') as f:
                    f.write(source)
        sources.update(squeezed(deck))
    with session(workdir, asm, sources, papers) as s:
        for deck in decks:
            name = list(deck)[-1]
            want, said = host(list(deck.values()), workdir)
            if want is None:
                raise Failed('asm703.py refuses %s: %s' % (name, said))
            s.check(name, s.say('ASM ' + ' '.join(deck)), want)
    return len(decks)


def together(workdir, asm, papers):
    decks = [behind('SHELL2', 'shell.asm'), behind('ASMT', 'asmt.asm'), behind('FST', 'fst.asm')]
    sources = {}
    for deck in decks:
        sources.update(squeezed(deck))
    with session(workdir, asm, sources, papers) as s:
        start = len(s.emu.output)
        for deck in decks[:-1]:
            s.say('START ASM ' + ' '.join(deck))
        s.say('ASM ' + ' '.join(decks[-1]))
        # each says when it is done, in whatever order
        s.emu.wait_for_output(re.compile(rb'(?:\d+ (?:WORDS|ERRORS)\r.*?){3}', re.S), timeout=180, start=start)
        s.emu.wait_quiet()
        paper = bytes(s.emu.output[start:]).decode('latin-1')
        s.at = len(s.emu.output)
        m = re.search(r'SWAPS (\d+) OUT', s.say('STAT'))
        if not m or int(m[1]) < 10:
            raise Failed('three assemblies at once were not swapped')
        for deck in decks:
            name = list(deck)[-1]
            s.check(name, paper, host(list(deck.values()), workdir)[0])
    return len(decks)


def mistakes(workdir, asm, papers):
    text = ''.join(row[0] + '\n' for row in BAD)
    path = os.path.join(workdir, 'bad.asm')
    with open(path, 'w') as f:
        f.write(text)
    want = {n: row[1] for n, row in enumerate(BAD, 1) if row[1]}
    _, said = host([API, MAC, LIB, path], workdir)
    theirs = {int(m[1]) for m in re.finditer(r'bad\.asm line (\d+)(?! *: warning)[^\n]*', said) if 'warning:' not in m[0]}
    if theirs != {n for n in want if len(BAD[n - 1]) == 2}:
        raise Failed('asm703.py complains of cards %s' % sorted(theirs))
    sources = {**squeezed(BASE), 'BAD': text, **{name: deck for name, deck, _ in WRONG}}
    with session(workdir, asm, sources, papers) as s:
        said = s.say('ASM API MAC LIB BAD')
        found = {}
        for m in re.finditer(r'^BAD\.AS (\d+) ([^\r]*?) *\r', said, re.M):
            found.setdefault(int(m[1]), m[2])
        if found != want:
            wrong = sorted(n for n in {*found, *want} if found.get(n) != want.get(n))
            raise Failed('card %d of the mistakes, %r, is %s' % (wrong[0], BAD[wrong[0] - 1][0].strip(), found.get(wrong[0])))
        for name, _, message in WRONG:
            said = s.say('ASM ' + name)
            if message not in said:
                raise Failed('%s: %s' % (name, said))
        if 'NO SUCH FILE' not in s.say('ASM API NOPE') or 'ASM FILE' not in s.say('ASM'):
            raise Failed('ASM without its files')
        for name in ['BAD', 'NOPE'] + [name for name, _, _ in WRONG]:
            if s.file(name + '.RX') is not None:
                raise Failed('a module was written for ' + name)
    return len(want) + len(WRONG)


def use(workdir, asm, papers):
    hello = here('hello.asm')
    with open(hello) as f:
        crlf = ''.join(chr(ord(c) | 0x80) for c in f.read().replace('\n', '\r\n'))
    path = os.path.join(workdir, 'typed.as')
    with open(path, 'wb') as f:         # as PUT leaves a file: bit 7, and carriage returns
        f.write(crlf.encode('latin-1'))
    want, _ = host([API, hello], workdir)
    with session(workdir, asm, squeezed(BASE), papers, data={'HELLO': hello, 'TYPED': path}) as s:
        free = s.say('MEM')
        s.check('HELLO', s.say('ASM API HELLO'), want)
        if not re.search(r'HELLO FROM WORD \d+', s.say('HELLO')):
            raise Failed('the HELLO assembled here did not run')
        s.say('START ASM API TYPED')
        s.wait(re.compile(rb'TYPED\.RX \d+ WORDS\r'))
        if s.file('TYPED.RX') != want:
            raise Failed('HELLO as PUT would have left it is another module')
        s.emu.wait_quiet()
        s.emu.key('ASM API MAC LIB HELLO\r')
        time.sleep(.05)
        s.emu.key('\x03')
        s.wait(PROMPT)
        if s.say('MEM').split('MEM')[1] != free.split('MEM')[1]:
            raise Failed('the pool did not get its words back: %s' % s.say('MEM'))
    return 4


def run(name, asm):
    """One session: how many checks it made, or what went wrong, and its paper."""
    papers = []
    began = time.monotonic()
    with tempfile.TemporaryDirectory(prefix='rex-asm-') as workdir:
        try:
            if name in DECKS:
                return name, assemble(workdir, asm, DECKS[name], papers), None, papers
            return name, {'together': together, 'mistakes': mistakes, 'use': use}[name](workdir, asm, papers), None, papers
        except Exception as e:
            said = str(e) if isinstance(e, Failed) else traceback.format_exc()
            return name, 0, said, papers
        finally:
            papers.append(b'\n%.0f s\n' % (time.monotonic() - began))


def main():
    if not os.access(EMU_BIN, os.X_OK):
        print('error: emulator binary not found at %s' % EMU_BIN, file=sys.stderr)
        print('build first with: cargo build', file=sys.stderr)
        return 1
    for name in ('rex.bin', 'boot.bin', 'shell.obj', 'asm.obj', 'api.as', 'mac.as', 'lib.as'):
        if not os.path.isfile(os.path.join(BUILD, name)):
            print('error: build/%s is missing' % name, file=sys.stderr)
            print('build it with: make -C rex', file=sys.stderr)
            return 1
    if CONTROL and CONTROL not in CONTROLS:
        print('error: ASM_CONTROL is one of %s' % ', '.join(CONTROLS), file=sys.stderr)
        return 1

    names = [*DECKS, 'together', 'mistakes', 'use']
    with tempfile.TemporaryDirectory(prefix='rex-asm-') as workdir:
        asm = os.path.join(BUILD, 'asm.obj')
        if CONTROL:
            with open(here('util/asm.asm')) as f:
                text = f.read()
            old, new = CONTROLS[CONTROL]
            if text.count(old) != 1:
                print('error: util/asm.asm has no one place for ASM_CONTROL=%s' % CONTROL, file=sys.stderr)
                return 1
            source, asm = os.path.join(workdir, 'asm.asm'), os.path.join(workdir, 'asm.obj')
            with open(source, 'w') as f:
                f.write(text.replace(old, new))
            tool(ASM703, API, MAC, LIB, source, '--object', asm)
        with ProcessPoolExecutor(min(len(names), os.cpu_count() or 1)) as pool:
            results = list(pool.map(run, names, [asm] * len(names)))
    with open(LOG_FILE, 'wb') as log:
        for name, checked, wrong, papers in results:
            log.write(('--- %s: %s ---\n' % (name, wrong or '%d checked' % checked)).encode() + b''.join(papers) + b'\n')
    failed = [(name, wrong) for name, _, wrong, _ in results if wrong]
    for name, wrong in failed:
        print('FAIL: rex asm test: %s: %s (see %s)' % (name, wrong, LOG_FILE), file=sys.stderr)
    if failed:
        return 1
    print('PASS: rex asm test, %s (%s)' % (', '.join('%s %d' % r[:2] for r in results), EMU_BIN))
    return 0


if __name__ == '__main__':
    sys.exit(main())
