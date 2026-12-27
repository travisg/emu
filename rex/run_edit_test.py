#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Hold EDIT, REX's line editor (util/edit.asm), to a model of it.

Model is the editor as its header describes it, in Python and with a list for
the text: it says what every command prints and what every file has in it
afterwards. Sessions of random commands -- the seeds are fixed, and mistakes are
among them -- are typed at both, and the paper has to be the model's to the
character after every line. Each ends by writing the file, whose bytes have to
be the model's too.

Then what the model has no part in, a session to each:

  * files: one written back unchanged is the same file, whichever way it is
    kept, and a whole source as large as SHELL.AS among them; one too large for
    core, or with a line too long, is not edited at all; one that is not on
    the data platter is read off the system's and written to the data's;
  * keys: rubout, Ctrl-U and TAB, the bell for the ones it refuses, and a
    Ctrl-C that stops a listing;
  * room: core filled up while text is typed, and what was typed still there;
  * use: a program typed at EDIT, assembled by ASM, corrected and run.

Negative controls, each of which must FAIL: EDIT_CONTROL=undo (a line that S
changed not put back), =cut (the count of the lines wrong after a D or a C),
=blanks (runs of blanks one short), =free (a line given up while it is still
in the text) and =esc (what is typed in front of an ESC lost).
"""

import contextlib
import os
import random
import re
import sys
import tempfile
import time
import traceback
from concurrent.futures import ProcessPoolExecutor

import run_asm_test as asm_test
from run_asm_test import BUILD, EMU_BIN, Failed, Session, here, tool

from emudbg import Symbols  # noqa: E402

LOG_FILE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(BUILD, 'edit_test.log')
CONTROL = os.environ.get('EDIT_CONTROL', '')
SEEDS = range(12)
STEPS = 200                             # commands to a random session
ESC = '\x1b'
LMAX, PMAX = 256, 60                    # util/edit.asm's: a line, and a text to look for

CONTROLS = {
    'esc': ('                LDW     GLEN\n                JZ      .X  ', '                JMP     .X  '),
    'undo': ('                LDW     *R.OF\n                JZ      .NO\n', '                JMP     .NO\n'),
    'cut': ('                SMB     A2\n                SUB     A2\n                SMB     CUR\n                ADD     CUR\n',
            '                SMB     A2\n                SUB     A2\n                SMB     A1\n                ADD     A1\n'),
    'blanks': ('.R              SUB     =X\'0080\'        ; so many blanks\n', '.R              SUB     =X\'0081\'\n'),
    'free': ('                LDW     *R.MOV\n                JNZ     .D ', '                CLR\n                JNZ     .D '),
}


class Said(Exception):
    """What a command that cannot be done says."""


WHAT, NOLINE, NOTF, LONG = 'WHAT?', 'NO SUCH LINE', 'NOT FOUND', 'TOO LONG'


class Model:
    def __init__(self, files, name):
        self.files = files              # {name: lines}
        self.name = name
        self.lines = list(files[name])
        self.cur = len(self.lines)
        self.undo = None
        self.changed = False
        self.asked = 0
        self.pattern = ''
        self.typing = None              # what gathers the text of an A, I or C
        self.over = False

    # -- the command's text
    def skip(self):
        self.rest = self.rest.lstrip(' ')
        return self.rest[:1]

    def text(self):
        """(the text between delimiters, whether the second is there)"""
        quote = self.skip()
        if not quote:
            raise Said(WHAT)
        body, shut, rest = self.rest[1:].partition(quote)
        self.rest, self.quote = rest, quote
        if len(body) > PMAX:
            self.pattern = ''
            raise Said(LONG)
        if body:
            self.pattern = body
        elif not self.pattern:
            raise Said(WHAT)
        return bool(shut)

    def number(self):
        m = re.match(r'\d+', self.rest)
        if not m:
            return None
        self.rest = self.rest[m.end():]
        if int(m[0]) >= 30000:
            raise Said(NOLINE)
        return int(m[0])

    def has(self, n):
        return n > 0 and self.pattern in self.lines[n - 1]

    def address(self):
        c = self.skip()
        last = len(self.lines)
        if c == '/' or c == '?':
            self.text()
            down, up = range(1, self.cur), range(self.cur, last + 1)
            if c == '/':
                order = [*range(self.cur + 1, last + 1), *range(1, self.cur + 1)]
            else:
                order = [*reversed(down), *reversed(up)]
            at = next((n for n in order if self.has(n)), None)
            if at is None:
                raise Said(NOTF)
        elif c in ('$', '.') and c:
            at, self.rest = last if c == '$' else self.cur, self.rest[1:]
        elif c in ('+', '-') and c:
            at = self.cur
        else:
            at = self.number()
            if at is None:
                return None
        while self.skip() in ('+', '-') and self.rest:
            sign, self.rest = self.rest[0], self.rest[1:]
            self.skip()
            n = self.number()
            n = 1 if n is None else n
            at += n if sign == '+' else -n
        return at

    def end(self):
        if self.skip():
            raise Said(WHAT)

    # -- the commands
    def begin(self):
        self.undo = (list(self.lines), self.cur)
        self.changed = True

    def shown(self, n):
        """Line n as the teletype has it, which has no tabs."""
        return self.lines[n - 1].expandtabs(8)

    def line(self, typed):
        """What typing this line prints."""
        typed = typed.removesuffix(ESC)[:LMAX] + ESC * typed.endswith(ESC)
        if self.typing is not None:
            if typed.endswith(ESC):
                self.typing = None
                if typed[:-1] not in ('', '.'):
                    self.lines.insert(self.cur, typed[:-1])
                    self.cur += 1
                return '*'
            if typed == '.':
                self.typing = None
                return '*'
            self.lines.insert(self.cur, typed)
            self.cur += 1
            return ''
        self.asked >>= 1
        try:
            out = self.command(typed)
        except Said as e:
            out = [str(e)]
        text = ''.join(s + '\r\n' for s in out)
        return text if self.typing is not None or self.over else text + '*'

    def command(self, typed):
        self.rest = typed
        last = len(self.lines)
        given = 0
        if self.skip() == ',':
            a1 = 1
        else:
            a1 = self.address()
            given = a1 is not None
        if self.skip() == ',':
            self.rest = self.rest[1:]
            a2 = self.address()
            a2 = last if a2 is None else a2
            given = 2
        else:
            a1 = a2 = self.cur if a1 is None else a1
        if not 0 <= a1 <= a2 <= last:
            raise Said(NOLINE)
        c = self.skip().upper()
        self.rest = self.rest[1:]
        if c == '':
            if not given:
                if self.cur == last:
                    raise Said(NOLINE)
                a1 = a2 = self.cur + 1
            c = 'P'
        if c not in 'PLAICDMTSGRWU=Q':
            raise Said(WHAT)
        if c not in 'MTSGRW':
            self.end()
        if c in 'PLCDMTS' and a1 == 0:
            raise Said(NOLINE)

        if c in 'PL':
            self.cur = a2
            return [('%4d ' % n if c == 'L' else '') + self.shown(n) for n in range(a1, a2 + 1)]
        if c == '=':
            return [str(a2 if given else last)]
        if c == 'Q':
            if self.changed and not self.asked:
                self.asked = 2
                return ['NOT WRITTEN: Q AGAIN TO LOSE THE CHANGES']
            self.over = True
            return []
        if c == 'U':
            if self.undo is None:
                raise Said(NOTF)
            self.undo, (self.lines, self.cur) = (self.lines, self.cur), self.undo
            self.lines, self.changed = list(self.lines), True
            return []
        if c in 'AIC':
            self.begin()
            if c == 'C':
                del self.lines[a1 - 1:a2]
            self.cur = {'A': a2, 'I': max(a2 - 1, 0), 'C': a1 - 1}[c]
            self.typing = c
            return []
        if c == 'D':
            self.begin()
            del self.lines[a1 - 1:a2]
            self.cur = min(a1, len(self.lines))
            return []
        if c in 'MT':
            to = self.address()
            if to is None:
                raise Said(WHAT)
            self.end()
            if not 0 <= to <= last:
                raise Said(NOLINE)
            if a1 <= to < a2:
                raise Said(WHAT)
            run = self.lines[a1 - 1:a2]
            if c == 'M':
                if to == a2 or to == a1 - 1:
                    return []
                self.begin()
                del self.lines[a1 - 1:a2]
                to -= len(run) if to > a2 else 0
            else:
                self.begin()
            self.lines[to:to] = run
            self.cur = to + len(run)
            return []
        if c == 'S':
            if not self.text():
                raise Said(WHAT)
            new, _, self.rest = self.rest.partition(self.quote)
            if len(new) > PMAX:
                raise Said(LONG)
            every = self.skip().upper() == 'G'
            if every:
                self.rest = self.rest[1:]
            self.end()
            hits = [n for n in range(a1, a2 + 1) if self.has(n)]
            if not hits:
                raise Said(NOTF)
            for n in hits:
                line = self.lines[n - 1].replace(self.pattern, new, -1 if every else 1)
                if len(line) > LMAX:    # the ones in front of it stay changed
                    raise Said(LONG)
                if n == hits[0]:
                    self.begin()
                self.lines[n - 1] = line
                self.cur = n
            return [self.shown(self.cur)]
        if c == 'G':
            self.text()
            self.end()
            if not given:
                a1, a2 = 1, last
            if a1 == 0 or a1 > last:
                raise Said(NOLINE)
            hits = [n for n in range(a1, a2 + 1) if self.has(n)]
            if not hits:
                raise Said(NOTF)
            self.cur = hits[-1]
            return ['%4d %s' % (n, self.shown(n)) for n in hits]
        name = self.rest.strip().upper()
        if c == 'R':
            if not name:
                raise Said(WHAT)
            if name not in self.files:
                return ['NO SUCH FILE']
            self.begin()
            self.lines[a2:a2] = self.files[name]
            self.cur = a2 + len(self.files[name])
            return ['%d LINES' % len(self.files[name])]
        if given and a1 == 0:           # W
            raise Said(NOLINE)
        if not given:
            a1, a2 = 1, last
        self.files[name or self.name] = self.lines[a1 - 1:a2]
        if a2 - a1 + 1 == last:
            self.changed = False
        return ['%d LINES' % (a2 - a1 + 1)]


WORDS = ['LDW', 'STW', 'JMP', '.L', '=1', 'ADD', '; THE END', 'X\'1F\'', 'loop', 'A', 'AB', 'ABA', '"A;B"', '$', '/', '.']


def some_text(rng):
    """A line: a few words with blanks between, and now and then nothing."""
    parts = [rng.choice(WORDS) + ' ' * rng.choice([1, 1, 1, 2, 3, 8, 17]) for _ in range(rng.randint(0, 5))]
    text = ' ' * rng.choice([0, 0, 8, 16, 1]) + ''.join(parts)
    if rng.random() < .7:
        text = text.rstrip()
    if rng.random() < .03:              # a run of more blanks than a byte counts, or than a line has
        text += ' ' * rng.randint(100, 260) + 'FAR'
    return 'TWO DOTS' if text == '.' else text


def some_address(rng, last, mistakes=.04):
    if rng.random() < mistakes:
        return rng.choice(['0', str(last + 1), str(last + 40), '/NO SUCH/', '-99', '40000'])
    a = rng.choice([str(rng.randint(1, max(last, 1)))] * 5 + ['.', '$', '', '/%s/' % rng.choice(WORDS[:6]),
                                                              '?%s?' % rng.choice(WORDS[:6]), '//'])
    return a + rng.choice([''] * 8 + ['+', '-', '+2', '-1', ' + 1', '--'])


def some_range(rng, last, longest=8):
    k = rng.random()
    if k < .3:
        return some_address(rng, last)
    if k < .85 and last:
        a = rng.randint(1, last)
        return '%d,%d' % (a, min(last, a + rng.randint(0, longest)))
    return rng.choice(['', ',', '1,', '%s,%s' % (some_address(rng, last), some_address(rng, last))])


def some_command(rng, model):
    """The next thing to type: a command, with the text it takes."""
    last = len(model.lines)
    where = some_range(rng, last)
    kind = rng.choices('PLAICDMTSGRWU=Q x', [6, 10, 12, 8, 6, 6, 8, 4, 14, 5, 2, 3, 10, 2, 1, 5, 2])[0]
    if last > 90 and kind in 'AIT':
        kind = 'D'
    if kind == 'P' and where == ',' and last > 40:
        where = ''
    if kind == ' ':
        return [rng.choice(['', '', '$', '1', '+', '-', '/%s/' % rng.choice(WORDS[:6])])]
    if kind == 'x':
        return [rng.choice(['FOO', '1,2,3P', '3X', 'S', 'S/A', 'S/A/B/C', 'PP', 'M', 'R', '1D2', '!', '4,2P', 'G', 'R NOFILE',
                            'S/A/B/G G', 'T', 'G/%s/' % ('X' * 61), 'S/A/%s/' % ('Y' * 61), 'G/%s/' % ('X' * 60)])]
    if kind in 'AIC':
        return [some_address(rng, last) + kind if kind != 'C' else where + kind,
                *[some_text(rng) for _ in range(rng.randint(0, 5))],
                rng.choice(['.', '.', ESC, '.' + ESC, some_text(rng) + ESC])]
    if kind in 'MT':
        return [where + kind + some_address(rng, last)]
    if kind == 'S':
        quote = rng.choice('/////,|')
        old = rng.choice(WORDS[:12] + [' ', '  ', ''])
        new = rng.choice(['', 'Q', 'LDX', '   ', old + old, 'ABAB'])
        return [where + rng.choice('Ss') + quote + old.replace(quote, '') + quote + new.replace(quote, '')
                + quote + rng.choice(['', '', 'G', ' g'])]
    if kind == 'G':
        return [rng.choice(['', where]) + 'G/%s/' % rng.choice(WORDS[:8])]
    if kind == 'R':
        return [some_address(rng, last) + 'R OTHER.AS']
    if kind == 'W':
        return [rng.choice(['W', where + 'W PART.AS', 'w'])]
    if kind == 'Q':                     # never twice running, which is the end
        return ['Q', '='] if model.changed else ['=']
    return [where + rng.choice([kind, kind.lower()])]


class Editor(Session):
    """EDIT on a platter, typed at a line at a time."""

    def __init__(self, workdir, edit, sources, data=None, more=()):
        self.more = ['--add-high', 'EDIT', edit, *more]
        super().__init__(workdir, os.path.join(BUILD, 'asm.obj'), sources, data)
        symbols = Symbols()
        symbols.load(os.path.join(BUILD, 'rex.lst'))
        self.queued = symbols.value('QCONS') + symbols.value('Q.CNT')
        self.emu.wait_quiet()

    def files(self, sources):
        args, self.more = [*self.more, *super().files(sources)], []
        return args

    def type(self, line, end='\r'):
        """The keys, no more at a time than the queue holds. They have been read
        once the queue is empty again, but it is that before they are in it
        too: the echo, which is the teletype's own, says when they are."""
        keys, deadline = line + end, time.monotonic() + 60
        for i in range(0, len(keys), 100):
            some = keys[i:i + 100]
            echoed = len(self.emu.output) + sum(' ' <= c <= '~' for c in some) + 2 * some.count('\r')
            self.emu.key(some)
            while len(self.emu.output) < echoed or self.emu.memw(self.queued, 1) != [0]:
                if time.monotonic() > deadline:
                    raise Failed('%r was never read' % line)

    def paper(self, start, want, what, bells=0):
        """Everything printed since `start` is `want`, once that much is out,
        and so many bells anywhere in it."""
        deadline = time.monotonic() + 60
        want = want.encode('latin-1')
        while len(self.emu.output) - start < len(want) + bells and time.monotonic() < deadline:
            time.sleep(.001)
        got = bytes(self.emu.output[start:])
        if bells and got.count(b'\x07') == bells:
            got = got.replace(b'\x07', b'')
        if got != want:
            raise Failed('after %s the paper has %r, not %r' % (what, got[-300:], want[-300:]))

    def edit(self, name):
        """EDIT begun: what it said, up to its prompt or REX's."""
        start = len(self.emu.output)
        self.emu.key('EDIT %s\r' % name)
        m = self.emu.wait_for_output(re.compile(rb'\r\n\*|REX>'), timeout=240, start=start + 5)
        self.at = m.end()
        return bytes(self.emu.output[start:m.end()]).decode('latin-1')

    def command(self, line):
        """A command, and what it printed up to the next prompt."""
        start = len(self.emu.output)
        self.type(line)
        self.emu.wait_for_output(re.compile(rb'\r\n\*$|REX>'), timeout=240, start=start)
        self.emu.wait_quiet(idle=.05)
        self.at = len(self.emu.output)
        return bytes(self.emu.output[start:]).decode('latin-1')

    def quit(self):
        self.emu.key('Q\r')
        self.wait(asm_test.PROMPT)


@contextlib.contextmanager
def editing(workdir, edit, sources, papers, **more):
    s = Editor(workdir, edit, sources, **more)
    try:
        yield s
    finally:
        papers.append(bytes(s.emu.output))
        s.close()


def text_of(lines):
    return ''.join(line + '\n' for line in lines)


def at_random(seed, workdir, edit, papers):
    rng = random.Random(703 + seed)
    first = [some_text(rng)[:LMAX] for _ in range(rng.randint(0, 30))]
    if seed % 2:
        first = ['\t'.join(line.split('  ')) for line in first]
    files = {'IT.AS': first, 'OTHER.AS': [some_text(rng)[:LMAX] for _ in range(6)]}
    with editing(workdir, edit, {n[:-3]: text_of(f) for n, f in files.items() if f}, papers) as s:
        if not first:
            said = s.edit('IT')
            if 'NEW FILE' not in said:
                raise Failed('a file that is not there: %r' % said)
        elif '%d LINES\r\n*' % len(first) not in s.edit('IT'):
            raise Failed('EDIT did not begin')
        model = Model(files, 'IT.AS')
        start, want, typed = len(s.emu.output), '', 0
        while typed < STEPS:
            for line in some_command(rng, model) if typed < STEPS - 1 else ['W']:
                if model.typing is None:    # the command was refused, so this is one too
                    line = line.removesuffix(ESC)
                echo = line + '\r\n'
                want += echo + model.line(line)
                s.type(line, '' if line.endswith(ESC) else '\r')
                s.paper(start, want, repr(line))
                if len(want) > 4000:
                    start, want = len(s.emu.output), ''
            typed += 1
        s.quit()
        new = lambda lines: ''.join(line + '\r\n' for line in lines).encode('latin-1')
        for name, lines in files.items():
            got = s.file(name)
            data = text_of(lines).encode('latin-1')
            if not first and name != 'OTHER.AS':
                data = bytes(c | 0x80 for c in new(lines))
            if got != data:
                raise Failed('%s is %r, not %r' % (name, got and got[-200:], data[-200:]))
    return typed


def files(workdir, edit, papers):
    put = bytes(c | 0x80 for c in b'ONE\r\n   TWO\r\n\r\nLAST\r\n')
    kept = {'HOST': b'ONE\n\tTAB\t.\n' + b' ' * 255 + b'X\n\n\nLAST\n', 'TYPED': put, 'CRLF': b'A\r\nB\r\n',
            'BITS': bytes(c | 0x80 for c in b'A\nB\n'), 'EMPTY': b'\n', 'SHELL': open(here('shell.asm'), 'rb').read()}
    odd = {'NOEND': b'A\nB', 'WIDE': b'A\n' + b'X' * 257 + b'\n', 'HUGE': open(here('util/asm.asm'), 'rb').read()}
    paths = {}
    for name, data in {**kept, **odd}.items():
        paths[name] = os.path.join(workdir, name.lower() + '.src')
        with open(paths[name], 'wb') as f:
            f.write(data)
    checked = 0
    with editing(workdir, edit, paths, papers) as s:
        free = s.say('MEM')
        for name, data in kept.items():
            said = s.edit(name)
            if '%d LINES' % data.replace(b'\x8a', b'\n').count(b'\n') not in said:
                raise Failed('%s: %r' % (name, said))
            s.command('W')
            s.quit()
            if s.file(name + '.AS') != data:
                raise Failed('%s written back is not what it was' % name)
            checked += 1
        s.edit('NOEND')
        s.command('W')
        s.quit()
        if s.file('NOEND.AS') != b'A\nB\n':
            raise Failed('a last line with no end: %r' % s.file('NOEND.AS'))
        for name, why in (('WIDE', 'TOO LONG'), ('HUGE', 'NO ROOM')):
            said = s.edit(name)
            if why not in said or 'REX>' not in said or s.file(name + '.AS') != odd[name]:
                raise Failed('%s: %r' % (name, said))
            checked += 1
        s.edit('HOST')                  # as much read in as there is room for, and then none of it
        if 'NO ROOM' not in s.command('R HUGE') or '6' not in s.command('='):
            raise Failed('a file too large read into another')
        if 'TOO LONG' not in s.command('R WIDE') or '6' not in s.command('='):
            raise Failed('a line too long read in')
        s.command('W')
        s.quit()
        if s.file('HOST.AS') != kept['HOST']:
            raise Failed('HOST.AS after a file that did not fit')
        if 'WHAT' in s.say('EDIT') or s.say('MEM') != free:
            raise Failed('the pool did not get its words back')
    return checked + 4


def units(workdir, edit, papers):
    """A file of the system's edited, with a data platter there."""
    with editing(workdir, edit, {'SYS': 'ONE\n'}, papers, data={'MINE': 'TWO\n'}) as s:
        if '1 LINES' not in s.edit('SYS'):
            raise Failed('a file on unit 0 was not found')
        s.command('S/ONE/ONE MORE/')
        s.command('W')
        s.quit()
        if s.file('SYS.AS') != b'ONE\n':
            raise Failed('the system platter was written to')
        s.image = os.path.join(workdir, 'disks', 'ray703-disc1.img')
        if s.file('SYS.AS') != b'ONE MORE\n':
            raise Failed('the data platter was not')
    return 2


def keys(workdir, edit, papers):
    long = ''.join('LINE %d OF A FILE THAT TAKES A WHILE TO PRINT\n' % n for n in range(1, 400))
    with editing(workdir, edit, {'LONG': long}, papers) as s:
        s.edit('NEW')
        s.type('A')
        s.type('AXX\x7f\x7fB')
        s.type('\x7f\x7fC\x7f\x7f\x7fD')
        s.type('GONE\x15KEPT')
        s.type('\tA\tB')
        s.type('lower')
        s.type('X' * 250 + '\t\tY')     # a TAB with nowhere to go
        start = len(s.emu.output)
        s.type('BE\x02L\x0cL' + ESC, '')       # refused, and rung for, but for the ESC
        s.paper(start, 'BE\x02L\x0cL' + ESC + '\r\n*', 'control characters', bells=2)
        start = len(s.emu.output)
        s.type(ESC + '=')
        s.paper(start, ESC + '=\r\n7\r\n*', 'ESC in a command', bells=1)
        s.command('W')
        if s.file('NEW.AS') != bytes(c | 0x80 for c in b'AB\r\nD\r\nKEPT\r\n        A       B\r\nlower\r\n' + b'X' * 250 + b' ' * 6 + b'\r\nBELL\r\n'):
            raise Failed('the keys that correct: %r' % s.file('NEW.AS'))
        s.quit()
        s.edit('LONG')
        start = len(s.emu.output)
        s.emu.key(',P\r')
        s.emu.wait_for_output(b'LINE 5 OF', start=start)
        s.emu.key('\x03')
        s.emu.wait_for_output(re.compile(rb'\r\n\*$'), timeout=240, start=start)
        if b'LINE 399' in s.emu.output[start:]:
            raise Failed('a Ctrl-C did not stop the listing')
        if '\r\nLINE 399 OF' not in s.command('$P'):
            raise Failed('EDIT after a Ctrl-C')
        s.quit()
    return 9


def room(workdir, edit, papers):
    """Text put in until there is no more room, by copying what is there."""
    line = 'SOME TEXT WITH NOT MANY BLANKS IN IT, WHICH IS ALL OF IT TO BE KEPT\n'
    with editing(workdir, edit, {'FILL': line * 100}, papers) as s:
        s.edit('FILL')
        for _ in range(20):
            if 'NO ROOM' in s.command('1,100T$'):
                break
        else:
            raise Failed('core never filled up')
        count = int(re.search(r'\n(\d+)\r', s.command('='))[1])
        s.command('W')
        if s.file('FILL.AS') != line.encode() * count:
            raise Failed('the text with no room left for more')
        s.command('1,3M$')              # done or not, no line is lost by it
        if '\n%d\r' % count not in s.command('='):
            raise Failed('lines moved with no room left')
        s.command('1,50D')              # what is cut out is room again, once it is given up
        s.command('$D')
        if 'NO ROOM' in s.command('1,40T$'):
            raise Failed('lines deleted made no room')
        s.command('W')
        if s.file('FILL.AS') != line.encode() * (count - 11):
            raise Failed('the text after a deletion made room')
        s.quit()
    return 4


PROGRAM = '''; A PROGRAM TYPED IN
HI\tJSX\tL.ARGS
\tLDW\t=MSGT
\tJSX\tL.MGS
\tJMP\tL.EXIT
MSGT\tMSG\t"TYPED, ASSEMBLED AND RUN\\r\\n"
\tEND\tHI'''


def use(workdir, edit, papers):
    with editing(workdir, edit, {n: here(p) for n, p in asm_test.SQUEEZED.items()}, papers) as s:
        s.edit('HI')
        s.type('A')
        for line in PROGRAM.split('\n') + ['.']:
            s.type(line)
        s.command('W')
        s.quit()
        said = s.say('ASM API MAC LIB HI')
        m = re.search(r'^HI\.AS (\d+) UNDEFINED', said, re.M)
        if not m:
            raise Failed('ASM did not complain: %r' % said)
        s.edit('HI')
        s.command(m[1] + 'S/MGS/MSG/')
        s.command('W')
        s.quit()
        if 'WORDS' not in s.say('ASM API MAC LIB HI') or 'TYPED, ASSEMBLED AND RUN\r' not in s.say('HI'):
            raise Failed('the program typed in did not run')
    return 3


OTHERS = {'files': files, 'units': units, 'keys': keys, 'room': room, 'use': use}


def run(name, edit):
    papers = []
    began = time.monotonic()
    with tempfile.TemporaryDirectory(prefix='rex-edit-') as workdir:
        try:
            if name in OTHERS:
                return name, OTHERS[name](workdir, edit, papers), None, papers
            return name, at_random(int(name.split()[1]), workdir, edit, papers), None, papers
        except Exception as e:
            return name, 0, str(e) if isinstance(e, Failed) else traceback.format_exc(), papers
        finally:
            papers.append(b'\n%.0f s\n' % (time.monotonic() - began))


def main():
    if not os.access(EMU_BIN, os.X_OK):
        print('error: emulator binary not found at %s' % EMU_BIN, file=sys.stderr)
        print('build first with: cargo build', file=sys.stderr)
        return 1
    for name in ('rex.bin', 'rex.lst', 'boot.bin', 'shell.obj', 'asm.obj', 'edit.obj', 'api.as', 'mac.as', 'lib.as'):
        if not os.path.isfile(os.path.join(BUILD, name)):
            print('error: build/%s is missing' % name, file=sys.stderr)
            print('build it with: make -C rex', file=sys.stderr)
            return 1
    if CONTROL and CONTROL not in CONTROLS:
        print('error: EDIT_CONTROL is one of %s' % ', '.join(CONTROLS), file=sys.stderr)
        return 1

    names = [*('random %d' % n for n in SEEDS), *OTHERS]
    with tempfile.TemporaryDirectory(prefix='rex-edit-') as workdir:
        edit = os.path.join(BUILD, 'edit.obj')
        if CONTROL:
            with open(here('util/edit.asm')) as f:
                text = f.read()
            old, new = CONTROLS[CONTROL]
            if text.count(old) != 1:
                print('error: util/edit.asm has no one place for EDIT_CONTROL=%s' % CONTROL, file=sys.stderr)
                return 1
            source, edit = os.path.join(workdir, 'edit.asm'), os.path.join(workdir, 'edit.obj')
            with open(source, 'w') as f:
                f.write(text.replace(old, new))
            tool(asm_test.ASM703, asm_test.API, asm_test.MAC, asm_test.LIB, source, '--object', edit)
        with ProcessPoolExecutor(min(len(names), os.cpu_count() or 1)) as pool:
            results = list(pool.map(run, names, [edit] * len(names)))
    with open(LOG_FILE, 'wb') as log:
        for name, checked, wrong, papers in results:
            log.write(('--- %s: %s ---\n' % (name, wrong or '%d checked' % checked)).encode() + b''.join(papers) + b'\n')
    failed = [(name, wrong) for name, _, wrong, _ in results if wrong]
    for name, wrong in failed:
        print('FAIL: rex edit test: %s: %s (see %s)' % (name, wrong, LOG_FILE), file=sys.stderr)
    if failed:
        return 1
    print('PASS: rex edit test, %d random commands, %s (%s)' % (
        sum(r[1] for r in results if r[0] not in OTHERS), ', '.join('%s %d' % r[:2] for r in results if r[0] in OTHERS), EMU_BIN))
    return 0


if __name__ == '__main__':
    sys.exit(main())
