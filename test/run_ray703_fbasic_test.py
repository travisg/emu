#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Run the 703's floating point BASIC and hold it to the host's arithmetic.

Three checks. The first needs no emulator: test/703/mlib.asm, assembled at
X'107', must be words 0107-05D8 of Raytheon's FORTRAN library, as
test/703/disasm/fortlib.asm assembles -- the arithmetic BASIC calculates
with is Raytheon's to the word. That is its software multiply and divide;
the second check calls the three routines that BASIC has in their place, for
the multiply/divide option, and the software ones with the same numbers, and
everything they leave must be the same.

The third types at the interpreter, over the debug port:

  * numbers read and printed, and errors, against the exact text;
  * the four operations, powers and functions over fixed and random
    arguments (the seed is fixed) against the host's: what is printed must
    be the host's number rounded, within TOLERANCE, and must be written as BASIC
    writes that number -- eight digits, no trailing zeros, E when it is long;
  * programs: FOR with a fractional step up and down, nested loops, INPUT,
    the array and rounded subscripts, computed GOTO and GOSUB, IF, LIST.

A line is typed when the guest has opened its line buffer, which is read
out of the driver's own cell, T.LNRDY: keys struck before that are dropped.
The teletype runs flat out, --fast-io; run_ray703_basic_test.sh is the test of
the driver at the machine's own speed.

Negative controls, each of which must FAIL: FBASIC_CONTROL=library (one word
of mlib.asm's changed), =carry (the option's multiply and add without its
carry), =tens (a power of ten in the image a little off) and
=half (V.CINT and V.PRT round by a quarter instead of a half).
"""

import math
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from decimal import ROUND_HALF_UP, Context, Decimal

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, 'tools'))

from emudbg import Emu  # noqa: E402

EMU_BIN = os.path.abspath(os.environ.get('EMU_BIN', os.path.join(ROOT, 'target', 'debug', 'emu')))
ROM_FILE = os.path.join(ROOT, 'roms', '703', 'fbasic.bin')
LISTING = os.path.join(HERE, '703', 'fbasic.lst')
ASM703 = os.path.join(ROOT, 'tools', 'asm703.py')
LOG_FILE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(HERE, 'ray703_fbasic_test.log')
CONTROL = os.environ.get('FBASIC_CONTROL', '')
CONTROLS = ('library', 'carry', 'tens', 'half')
LIBRARY = (0x107, 0x5d8)            # the arithmetic in the FORTRAN library, first word and last
TOLERANCE = 5e-9                    # past the rounding to eight digits: some five units of the fraction's last bit
ROUTINES = ('MPYS', 'ACMY', 'DIVS')  # multiply; multiply and add; divide
CALLS = 400                         # of each, in each build
POWERS = 1e-7                       # e to a logarithm times y: the error of the product, times its size

# What is typed behind PRINT, and exactly what comes back.
EXACT = [
    ('0', '0'), ('1', '1'), ('-1', '-1'), ('32768', '32768'), ('007', '7'), ('1 2 3', '123'),
    ('.5', '.5'), ('-.5', '-.5'), ('0.25', '.25'), ('1.', '1'), ('1.50', '1.5'), ('100', '100'),
    ('10203040', '10203040'), ('99999999', '99999999'), ('-99999999', '-99999999'),
    ('99999999.4', '99999999'), ('99999999.5', '1E+8'), ('100000000', '1E+8'), ('123456789', '1.2345679E+8'),
    ('12345678901234567890', '1.2345679E+19'), ('.1', '.1'), ('.00000001', '.00000001'),
    ('.0000000001', '.0000000001'), ('.00000000001', '1E-11'), ('.012345678', '.012345678'),
    ('.00012345678', '1.2345678E-4'), ('1E5', '100000'), ('1E+5', '100000'), ('1E-5', '.00001'),
    ('1.5E10', '1.5E+10'), ('1E30', '1E+30'), ('1E-30', '1E-30'), ('8E37', '8E+37'), ('1E-38', '1E-38'),
    ('1E-60', '0'), ('.000000000000000000001E30', '1E+9'), ('12e2', '1200'),
    ('7/2', '3.5'), ('1/3', '.33333333'), ('2/3', '.66666667'), ('200/3', '66.666667'), ('6/3', '2'),
    ('1+2*3', '7'), ('(1+2)*3', '9'), ('10-3-2', '5'), ('100/10/5', '2'), ('-3+5', '2'), ('2*-3', '-6'),
    ('2^10', '1024'), ('2^0', '1'), ('0^0', '1'), ('0^2.5', '0'), ('2^3^2', '64'), ('-2^2', '-4'),
    ('(-2)^3', '-8'), ('2^-2', '.25'), ('3^9', '19683'), ('2^-1*4', '2'), ('10^8', '1E+8'),
    ('10^-50', '0'), ('4^.5', '2'),
    ('1=1', '1'), ('1=2', '0'), ('1<>1.5', '1'), ('1.5<1.25', '0'), ('-1<.5', '1'), ('2>=2', '1'),
    ('2<=1.9', '0'), ('3>2.9', '1'), ('0=-0', '1'),
    ('INT(2.7)', '2'), ('INT(-2.7)', '-3'), ('INT(-3)', '-3'), ('INT(.9)', '0'), ('INT(-.1)', '-1'),
    ('INT(1E9)', '1E+9'), ('INT(-1.5)', '-2'), ('INT(70000.5)', '70000'), ('INT(-70000.5)', '-70001'),
    ('SGN(-.1)', '-1'), ('SGN(0)', '0'), ('SGN(9E9)', '1'), ('ABS(-2.5)', '2.5'), ('ABS(2.5)', '2.5'),
    ('SQR(0)', '0'), ('SQR(144)', '12'), ('SIN(0)', '0'), ('COS(0)', '1'), ('EXP(0)', '1'), ('LOG(1)', '0'),
    ('EXP(-100)', '0'), ('ABS(INT(-SQR(6.25)))', '3'),
    ('1;2;-3', '12-3'), ('1,2', '1' + ' ' * 15 + '2'), ('"A";.5;"B"', 'A.5B'),
    # Errors.
    ('1/0', 'HOW?'), ('0/0', 'HOW?'), ('8E37*10', 'HOW?'), ('1E39', 'HOW?'), ('8E37+8E37', 'HOW?'),
    ('SQR(-1)', 'HOW?'), ('LOG(0)', 'HOW?'), ('LOG(-1)', 'HOW?'), ('EXP(100)', 'HOW?'), ('SIN(8192)', 'HOW?'),
    ('(-2)^.5', 'HOW?'), ('0^-1', 'HOW?'), ('10^40', 'HOW?'), ('0^-.5', 'HOW?'), ('RND(-1)', 'HOW?'), ('RND(.3)', 'HOW?'),
    ('@(-1)', 'HOW?'), ('@(1024)', 'HOW?'), ('@(1023.5)', 'HOW?'), ('@(1E9)', 'HOW?'),
    ('1.2.3', '1.2.3'), ('1+', 'WHAT?'), ('(1', 'WHAT?'), ('SIN 1', 'WHAT?'), ('SIN(1', 'WHAT?'), ('^2', 'WHAT?'),
    ('100*1.1', '110'), ('INT(100*1.1)', '109'),       # mlib cuts off, and does not round
    ('((((((((((((((((1))))))))))))))))', '1'), ('(((((((((((((((((1)))))))))))))))))', 'SORRY'),
]

FUNCTIONS = {
    'SQR': (math.sqrt, [.25, .5, 2, 3, 10, 12345.678, 1e-6, 1e10, 2e-30]),
    'SIN': (math.sin, [-3, -1, -.5, .001, .5, 1, 1.5, 3, 6, 100, 8000]),
    'COS': (math.cos, [-3, -1, -.5, .001, .5, 1, 1.5, 3, 6, 100, 8000]),
    'TAN': (math.tan, [-1, -.5, .001, .5, 1, 1.5, 3]),
    'ATN': (math.atan, [-3, -1, -.5, .001, .5, 1, 1.5, 3, 1e6]),
    'EXP': (math.exp, [-20, -3, -.5, .001, .5, 1, 1.5, 3, 20, 80]),
    'LOG': (math.log, [.001, .5, 1.5, 2, 3, 10, 12345.678, 1e-30, 1e30]),
}

# Each a program, typed in, and the lines RUN prints; `? ` lines are answered from the list.
PROGRAMS = [
    (['10 FOR X=0 TO 1 STEP .25', '20 PRINT X;" ";', '30 NEXT X', '40 PRINT', '50 FOR Y=1 TO -1 STEP -.5',
      '60 PRINT Y;" ";', '70 NEXT Y', '75 PRINT', '80 PRINT X,Y'], [],
     ['0 .25 .5 .75 1 ', '1 .5 0 -.5 -1 ', '1.25            -1.5']),
    (['10 S=0', '20 FOR I=1 TO 10', '30 FOR J=1 TO I STEP 2.5', '40 S=S+I*J', '50 NEXT J', '60 NEXT I',
      '70 PRINT S', '80 FOR K=5 TO 1', '90 PRINT "ONCE"', '95 NEXT K'], [],
     [str(int(s)) if (s := sum(i * (1 + 2.5 * n) for i in range(1, 11) for n in range(10) if 1 + 2.5 * n <= i)) % 1 == 0
      else ('%.8g' % s), 'ONCE']),
    (['10 INPUT A,B', '20 @(3)=A/B', '30 @(4.4)=-1.5', '40 PRINT @(2.6);@(4);@(3.5)', '50 INPUT @(7)',
      '60 PRINT @(7)*2'], ['X', '1.5E2', '-.5', '', '2.25'], ['-300-1.5-1.5', '4.5']),
    (['10 T=30', '20 GOSUB T*10', '30 IF A>.5 THEN PRINT "MORE"', '40 IF A<.5 PRINT "LESS"', '50 GOTO 99.6',
      '60 PRINT "NO"', '100 IF .1 PRINT "YES"', '110 IF 0 PRINT "NO"', '120 END', '300 LET A=.75', '310 RETURN'], [],
     ['MORE', 'YES']),
    (['10 S=0', '20 FOR I=1 TO 200', '30 R=RND(6)', '40 IF R<1 S=-1000', '50 IF R>6 S=-1000', '60 IF R<>INT(R) S=-1000',
      '70 F=RND(0)', '80 IF F<0 S=-1000', '90 IF F>=1 S=-1000', '95 S=S+F', '100 NEXT I', '110 PRINT INT(S/40)'], [], ['2']),
    (['10 PRINT 1/0'], [], ['HOW? AT 10']),
    (['10 PRINT "A"', '20 GOTO 70000'], [], ['A', 'HOW? AT 20']),
    (['10 NEXT Q'], [], ['HOW? AT 10']),
]


class Failed(Exception):
    pass


def written(value):
    """A number as BASIC writes it."""
    if value == 0:
        return '0'
    d = Context(prec=8, rounding=ROUND_HALF_UP).create_decimal(value)
    sign, digits, exponent = d.as_tuple()
    digits = ''.join(map(str, digits))
    first = len(digits) - 1 + exponent          # the power of ten of the first digit
    digits = digits.rstrip('0')
    if 0 <= first < 8:
        digits = digits.ljust(first + 1, '0')
        text = digits[:first + 1] + ('.' + digits[first + 1:] if len(digits) > first + 1 else '')
    elif first < 0 and len(digits) - 1 - first <= 10:
        text = '.' + '0' * (-first - 1) + digits
    else:
        text = digits[0] + ('.' + digits[1:] if len(digits) > 1 else '') + 'E%+d' % first
    return '-' * sign + text


def assembled(argv, tmp, name):
    """The words a deck assembles to, as {address: word}."""
    path = os.path.join(tmp, name)
    r = subprocess.run([sys.executable, ASM703, *argv, '-m', path], capture_output=True, text=True)
    if r.returncode:
        raise Failed('%s: %s' % (name, (r.stdout + r.stderr).strip()))
    with open(path) as f:
        return {int(a, 16): int(w, 16) for a, w in (line.split()[:2] for line in f if line.strip())}


def library_deck(tmp, page, hard, change=None):
    """The files that assemble mlib.asm alone at `page`; `change` is a pair, text and what to put for it."""
    wrapper = os.path.join(tmp, 'mlib_wrap%d.asm' % hard)
    end = os.path.join(tmp, 'mlib_end.asm')
    mlib = os.path.join(HERE, '703', 'mlib.asm')
    with open(wrapper, 'w') as f:
        for name, value in (('M.PAGE', page), ('M.BASE', page & ~0x7ff), ('M.MOD', 0), ('M.HARD', hard)):
            f.write("%-16sEQU     X'%X'\n" % (name, value))
    with open(end, 'w') as f:
        f.write('                END\n')
    if change:
        with open(mlib) as f:
            text = f.read()
        if change[0] not in text:
            raise Failed('mlib.asm has no %r to change' % change[0])
        mlib = os.path.join(tmp, 'mlib.asm')
        with open(mlib, 'w') as f:
            f.write(text.replace(*change, 1))
    return [wrapper, mlib, end]


def check_library(tmp):
    """mlib.asm against the FORTRAN library's words."""
    deck = library_deck(tmp, LIBRARY[0], 0, ("X'5A5D'", "X'5A5C'") if CONTROL == 'library' else None)
    mine = assembled(deck, tmp, 'mlib.map')
    tape = assembled([os.path.join(HERE, '703', 'disasm', 'fortlib.asm')], tmp, 'fortlib.map')
    span = range(LIBRARY[0], LIBRARY[1] + 1)
    if sorted(mine) != list(span):
        raise Failed('mlib.asm is %04X-%04X, %d words, not %04X-%04X'
                     % (min(mine), max(mine), len(mine), LIBRARY[0], LIBRARY[1]))
    wrong = [a for a in span if mine[a] != tape.get(a)]
    if wrong:
        raise Failed('%d words of mlib.asm are not the library\'s, the first at %04X: %04X' % (len(wrong), wrong[0], mine[wrong[0]]))
    return len(span)


def arguments(rng, name):
    """A, MNT1 and MNT2 for one call: the ends of the range as often as the middle."""
    def word(signed):
        v = rng.choice([0, 1, 2, 0x3fff, 0x4000, 0x7fff] + [rng.randrange(0x8000) for _ in range(6)])
        return -v & 0xffff if signed and rng.random() < .5 else v

    if name == 'ACMY':                  # of low words, which have no sign
        return word(False), word(False), word(False)
    if name == 'MPYS':
        return word(True), word(True), word(True)
    a, high = word(True), word(True)
    if a and rng.random() < .7:         # a quotient that fits
        high = rng.randrange(min(a, 0x10000 - a)) * rng.choice((1, -1)) & 0xffff
    return a, high, word(False)


def check_routines(tmp):
    """The multiply/divide option's MPYS, ACMY and DIVS against the shifting ones."""
    left = []
    for hard in (0, 1):
        change = ('IXS     1               ; and a carry', 'IXS     0               ; and a carry') if hard and CONTROL == 'carry' else None
        image = os.path.join(tmp, 'mlib%d.bin' % hard)
        assembled(library_deck(tmp, 0x800, hard, change) + ['-o', image, '-l', image + '.lst'], tmp, 'mlib%d.map' % hard)
        rng = random.Random(703)
        emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', image, '--no-throttle', '--halt'])
        try:
            emu.load_symbols(image + '.lst')
            value = emu.symbols.value
            results = []
            for name in ROUTINES:
                at = value(name)
                emu.writew(0x100, [0x0080 | at >> 10, 0x2000 | at & 0x7ff, 0])     # SMB, JSX and a halt
                for _ in range(CALLS):
                    a, high, low = arguments(rng, name)
                    emu.writew(value('MNT1'), [high, low])
                    for register, v in (('PC', 0x100), ('AC', a), ('OVF', 0), ('GLB', 1)):
                        emu.set_reg(register, v)
                    emu.run()
                    emu.wait_stopped()
                    results.append((name, (a, high, low), (emu.reg('AC'), *emu.memw(value('MNT1'), 2), emu.reg('OVF'))))
            left.append(results)
        finally:
            end_emulator(emu)
    wrong = [(s, h) for s, h in zip(*left) if s != h]
    if wrong:
        (name, given, soft), (_, _, hard) = wrong[0]
        raise Failed('%d of %d calls differ with the multiply/divide option, the first %s of %s: %s, not %s'
                     % (len(wrong), len(left[0]), name, *(' '.join('%04X' % v for v in t) for t in (given, hard, soft))))
    if len({s[2][3] for s in left[0] if s[0] == 'DIVS'}) != 2:
        raise Failed('the divides did not both fit and overflow')
    return len(left[0])


def end_emulator(emu):
    if emu.child.poll() is None:
        emu.child.kill()
    emu.child.wait()
    emu.child.stdin.close()
    emu.close()
    if emu.socket_dir:
        shutil.rmtree(emu.socket_dir, ignore_errors=True)


class Basic:
    """The interpreter, a line at a time."""

    def __init__(self, emu):
        self.emu = emu
        self.at = 0
        self.wait()

    def wait(self):
        """Until a prompt is out and the line buffer open; what was printed since the last."""
        m = self.emu.wait_for_output(re.compile(rb'READY \r\n|(?<![A-Z])\? $'), timeout=30, start=self.at)
        text = bytes(self.emu.output[self.at:m.end()])
        deadline = time.monotonic() + 10
        while self.emu.memw(self.emu.symbols.value('T.LNRDY'), 1) != [0]:
            if time.monotonic() > deadline:
                raise Failed('the line buffer never opened')
            time.sleep(.002)
        self.at = len(self.emu.output)
        return text.decode('latin-1')

    def line(self, text):
        """Type a line; what it printed, without its echo and the prompt."""
        self.emu.key(text + '\r')
        got = self.wait()
        echo = text + '\r\n'
        if not got.startswith(echo):
            raise Failed('%r came back as %r' % (text, got))
        return got[len(echo):]

    def value(self, expression):
        got = self.line('PRINT ' + expression)
        if not got.endswith('\r\nREADY \r\n'):
            raise Failed('PRINT %s printed %r' % (expression, got))
        return got[:-len('\r\nREADY \r\n')]


def near(expression, got, want, slack=None):
    """`got` is `want` to eight digits, within `slack`, as this BASIC writes it; the error past the rounding."""
    if slack is None:
        slack = TOLERANCE * abs(want)
    try:
        value = float(got)
    except ValueError:
        raise Failed('PRINT %s printed %r, not about %s' % (expression, got, written(want))) from None
    half = .5 * 10.0 ** (math.floor(math.log10(abs(want))) - 7)
    error = max(abs(value - want) - half, 0)
    if error > slack:
        raise Failed('PRINT %s printed %s, not %.10g' % (expression, got, want))
    if written(Decimal(got)) != got:
        raise Failed('PRINT %s printed %s, which is written %s' % (expression, got, written(Decimal(got))))
    return error / abs(want)


def session(emu, log):
    basic = Basic(emu)
    checked = 0
    worst = {}
    wrong = []

    def check(what, *args):
        nonlocal checked
        checked += 1
        try:
            worst[what] = max(worst.get(what, 0), near(*args))
        except Failed as e:
            wrong.append(str(e))

    for expression, want in EXACT:
        got = basic.value(expression)
        checked += 1
        if got != want and got.strip() != want:
            wrong.append('PRINT %s printed %r, not %r' % (expression, got, want))

    for name, (function, arguments) in FUNCTIONS.items():
        for x in arguments:
            e = '%s(%s)' % (name, written(x))
            # A sine is as good as its angle, whose last place the fraction has.
            check(name, e, basic.value(e), function(x), TOLERANCE * max(1, abs(x)) if name in ('SIN', 'COS') else None)

    rng = random.Random(703)

    def number():
        return written(rng.choice((1, -1)) * rng.uniform(1, 10) * 10 ** rng.randint(-6, 9))

    for _ in range(200):                 # read and printed again
        x = number()
        check('reading', x, basic.value(x), float(x))
    for operator, function in (('+', lambda x, y: x + y), ('-', lambda x, y: x - y), ('*', lambda x, y: x * y),
                               ('/', lambda x, y: x / y)):
        for _ in range(200):
            x, y = number(), number()
            e = '(%s)%s(%s)' % (x, operator, y)
            check(operator, e, basic.value(e), function(float(x), float(y)))
    for _ in range(200):
        x, y = written(rng.uniform(.1, 50)), written(rng.uniform(-6, 6))
        want = float(x) ** float(y)
        check('^', '%s^(%s)' % (x, y), basic.value('%s^(%s)' % (x, y)), want, POWERS * want)

    for lines, answers, want in PROGRAMS:
        basic.line('NEW')
        for text in lines:
            basic.line(text)
        got = basic.line('LIST')
        if got != ''.join(text + '\r\n' for text in lines) + 'READY \r\n':
            wrong.append('LIST printed %r' % got)
        got = basic.line('RUN')
        for answer in answers:
            if not got.endswith('? '):
                break
            got = got[:-2] + basic.line(answer)
        checked += 1
        want = ''.join(text + '\r\n' for text in want) + 'READY \r\n'
        if got != want:
            wrong.append('the program at %r printed %r, not %r' % (lines[0], got, want))

    log.write(('\nworst error: %s\n' % ', '.join('%s %.1e' % kv for kv in worst.items())).encode())
    log.write(''.join(w + '\n' for w in wrong).encode())
    if wrong:
        raise Failed('%d of %d wrong, the first: %s' % (len(wrong), checked, wrong[0]))
    basic.emu.key('BYE\r')
    emu.wait_stopped()
    return checked


def run(tmp, log):
    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', ROM_FILE, '--no-throttle', '--fast-io', '--halt'], log=log)
    try:
        emu.load_symbols(LISTING)
        if CONTROL == 'tens':           # the low word of ten to the seventh
            cell = emu.symbols.value('V.TENS') + 6 * 3 + 2
            emu.writew(cell, [emu.memw(cell, 1)[0] + 0x40])
        if CONTROL == 'half':
            emu.writew(emu.symbols.value('V.HALF'), [0x7f])
        emu.run()
        return session(emu, log)
    finally:
        end_emulator(emu)


def main():
    if not os.access(EMU_BIN, os.X_OK):
        print('error: emulator binary not found at %s' % EMU_BIN, file=sys.stderr)
        print('build first with: cargo build', file=sys.stderr)
        return 1
    if not (os.path.isfile(ROM_FILE) and os.path.isfile(LISTING)):
        print('error: no %s with its listing' % ROM_FILE, file=sys.stderr)
        print('build it with: make -C test ray703-fbasic', file=sys.stderr)
        return 1
    if CONTROL and CONTROL not in CONTROLS:
        print('error: FBASIC_CONTROL is one of %s' % ', '.join(CONTROLS), file=sys.stderr)
        return 1

    # The emulator runs in a directory of its own: from the root the 703
    # would mount whatever platters are in disks/, write-through.
    workdir = tempfile.mkdtemp(prefix='ray703-fbasic-')
    try:
        os.chdir(workdir)
        with open(LOG_FILE, 'wb') as log:
            try:
                words = check_library(workdir)
                calls = check_routines(workdir)
                checked = run(workdir, log)
            except Exception as e:
                log.write(('\n--- failure ---\n' + traceback.format_exc()).encode())
                print('FAIL: ray703 fbasic test: %s (see %s)' % (e if isinstance(e, Failed) else repr(e), LOG_FILE),
                      file=sys.stderr)
                return 1
    finally:
        os.chdir(HERE)
        shutil.rmtree(workdir, ignore_errors=True)
    print('PASS: ray703 fbasic test, %d of the library\'s words, %d calls, %d checks (%s)' % (words, calls, checked, EMU_BIN))
    return 0


if __name__ == '__main__':
    sys.exit(main())
