#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Make the runs the decks are written from: sessions that work each program
under `emu --trace`, each trace reduced as it is written (through a fifo)
to which words ran, with which extension register, and where control went
-- `tools/dis703.py trace`. A run file is what is kept; the traces would be
hundreds of megabytes.

    runs.py fortran [NAME ...]
                        PTIOS and Conversational FORTRAN, the FORTRAN
                        harness (`harness`) and the sessions below
    runs.py ptios       PTIOS, the `commands` session below
    runs.py sym1 [NAME ...]
                        SYM I, the sessions below, or just these

What the decks say was run is what these sessions did, so a session added
here, and the deck written again, is how a deck learns more of its program.

PTIOS is worked by the FORTRAN harness: PTIOS's set-up and its commands,
its loader reading the compiler and the library, and both programs calling
it for the teletype, the reader and the punch. The compiler and the library
load over PTIOS's own words from X'80' up and over each other, so one trace
makes a run file for each, by which of the loader's entries into X'80'
started what is there (`--program 80 80 N`): PTIOS's own start is the
first. PTIOS's resident words below X'80' are its own throughout.

PTIOS's own session, `commands`, is for what the harness leaves: units
assigned to the teletype, lines it cannot take, and a line begun again. It
then has PTIOS load RECORDS, which writes the three kinds of record there are
on the punch, a line, a counted one and a file mark, and reads them back from
the reader. The session checks the replies, the frames punched and what was
read.

The FORTRAN sessions after the harness's are typed as the harness types its
own (its Session does the work): commands at the compiler's and the
library's teletype reads, the source threaded on the reader first, and
SENSE 3 up and down at each program's operator pause. `statements` compiles
a program with every function in the compiler's table and its statements
but four, and a subroutine, then runs it four times, a fresh library each
time, with each of the library's trace settings. LOCAT is in `forms`; the
other three, for positioning a tape, stop on paper tape:
REWIND at a HLT in PTIOS (000E), ENDFILE in its wait for the punch (006D),
and BACKSPACE by going to X'80'. `errors` compiles a program of errors,
types statements at PREP, punches with B, starts again with I, and runs a
program that refers to a function the library does not have. Each command is one the program
was found to take: PREP straight after a compile with errors, before an I,
was still in PTIOS's transfer loop when the session gave up on it, and a
CALL of a subroutine never compiled sends the library off into empty
memory, so neither is in a session.

The sessions after those are for what they left unrun. `forms` compiles FORMS,
with a subroutine ahead of it and one behind, and runs it: LOCAT, continuation
cards, the forms an expression and a DO can take, and some that go wrong
without an error. `mistakes` has each of the compiler's error codes but RT, DN
and LA, which `errors` has, an error with a listing, and the listing cut off by
SENSE 0. `prep` types FORMS and SET at PREP, then more cards than it has room
for, which it punches in batches.

The last four are for the library. `functions` prints what its functions,
powers and conversions give, ordinary arguments and ones out of range, the
subscripts out of bounds, and numbers in formats that fit them and do not.
`reading` reads numbers by I, E, F and in free form, and ends on a blank that
is not allowed. `wrong` is a program for each of the library's error messages.
`stopped` types a letter that is no command, puts SENSE 3 up in a loop, and
goes on with C.

SYM I is driven over the debug port as test/run_ray703_sym_test.py drives
it (that module doc says what was read of how to run it): directives at its
`??`, SENSE 3 at its pauses, a source from the high speed reader, the
teletype's or the keyboard. The keyboard sessions type cards at its source
read. A source with an error stops the session where SYM I stops. `range`
and `expression` make no words, and the checksum of an empty object runs
its loop until the index turns, when the IXS that skips the running sum
(0EA6) no longer does: the sum runs as an instruction, and from there the
machine wanders to a HLT at word 3. The words that ran only that way are
pinned as data in sym1.notes. `keyboard-errors` ends in SYM I's own loop at
its END, `NTRY START` there coming ahead of START. None of that depends on
--fast-io.

The sessions from `forms` on are for what the first ones left unrun:
`forms` and `forms-sa` every kind of card, MPY and DIV, page selections, the
conditions and a library's names among them; `mistakes` each error letter
but V; `limits` V, from an object with no room for another label, one with no
room at all and a program past its page; `edit` RUBOUT and the left arrow;
`reader-error` an error with the source on the reader, which stops the
assembly; and `prep-full` more cards than PREP has room for.
"""

import json
import os
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))
sys.path.insert(0, os.path.join(ROOT, 'tools'))

import dis703  # noqa: E402
import tape703  # noqa: E402
from emudbg import Emu, Stopped  # noqa: E402

sys.path.insert(0, os.path.join(ROOT, 'test'))
import run_ray703_fortran_test as harness_test  # noqa: E402

EMU_BIN = os.path.abspath(os.environ.get('EMU_BIN', os.path.join(ROOT, 'target', 'release', 'emu')))
TAPE_DIR = os.path.abspath(os.environ.get('TAPE_DIR', os.path.join(ROOT, 'roms', '703', 'tapes')))
RUNS = os.path.join(HERE, 'runs')

# SYM I: its start, keyboard read and the wait in it, source read, the
# device byte that read uses, its pause and the pause's wait for SENSE 3
START, KEYBOARD, LISTENING, SOURCE, SOURCE_DEVICE, PAUSE, SWITCH_DOWN = (
    0x800, 0x6fc, 0x70f, 0x747, 0x6d3, 0x7b7, 0x7d1)
KEYS, TELETYPE_TAPE = 0xeb, 0xe9

FEATURES = """\
         ORIG  X'200'
TEN      EQU   10
START    LDW   ONE
         NTRY  START
         LDX * 2
         LDB * 0
         JSX   SUB
         DATA  'AB',X'1F',-1,TEN+TEN,$
         BYTE  1,2,3
BUF      RES   3
CH       DATA  'Z'
ONE      DATA  1
         STB   BUF+1
         CMB   CH
SUB      STX   RET
         SML   1
         LDW   X'800'
         DIN   14,0
         DOT   14,9
         SRA   3
         SLC   4
         ENB   0
         LLB   X'41'
         CLB   'A'
         IXS   2
         SAZ
         HLT
         LDX   RET
         JSX * 0
RET      DATA  0
         TRUE  TEN-10
         DATA  5
         ENDC
         FALS  TEN-10
         DATA  6
         ENDC
         END   START
"""

ERRORS = """\
         ORIG  X'200'
TEN      EQU   10
         NTRY  START
START    LDW   ONE
         LDX * 2
         STB   BUF+1
         LDB * 0
         CMB   CH
         JSX   SUB
         DATA  'AB',X'1F',-1,TEN+TEN
         BYTE  1,2,3
BUF      RES   3
CH       DATA  'Z'
ONE      DATA  1
SUB      STX   RET
RET      DATA  0
         END   START
"""


FORMS = """\
         LIBR  FORM,MORE
FIVE     EQU   5
A        MPY   B
         DIV   A
         MPY   FWD
         SMB   A
         SMB   FWD
         SMB   64
         JSX   A,,FIVE
         TOTL  A,FWD
         DATA  B,-1,2-1,/A+1,$,/$,FWD,LATE
         SRA D 4
         SRC D 7
         SLC L 2
         SRC R 3
         HLT   5
         LLB   -1
         LDW * B
         STB * /A
         TRUE  FIVE=6
         TRUE  FIVE=5
         DATA  2
         ENDC
         ENDC
         FALS  FIVE<6
         DATA  4
         ENDC
         TRUE  FIVE<6
         DATA  7
         ENDC
         TRUE  FIVE>6
         DATA  8
         ENDC
B        DATA  7
FWD      HLT
         A     FIVE
LATE     EQU   5
         NTRY  A,B
         LOAD  EXTA,EXTB
         END   A
"""

FORMS_SA = """\
         ORIG  X'900'
A        MPY   B
         SMB   A
         SMB   X'1234'
         SMB   FWD
         FOO
         ORIG  X'200'
B        DATA  7
FWD      HLT
         END
"""

MISTAKES = """\
         ORIG  X'300'
A        HLT
1ABC     DATA  1
         DATA  40000
         DATA  X'10000'
         DATA  A-X'400'
         LLB   X'1FF'
         DIN   16,1
         DIN   3
         HLT   16
         LDW   /A
         MPY   /A
         SMB   /A
         RES   -1
         RES   A
         ORIG  B
A        HLT
B        EQU   ZZ
         EQU   5
         TRUE  5
         STB   LATER
         LIBR  LIB
LATER    HLT
         END   A
"""

LIMITS = """\
A        HLT
         RES   690
C        HLT
D        HLT
E        HLT
F        HLT
G        HLT
H        HLT
         RES   700
         RES   50
         RES   700
         LDW   A
         END   A
"""

EDIT = """\
A        HLX\x7fT
\x7f\x7fJUNK_
         DATA  12\x7f\x7f34
         END   A
"""


def one(card):
    return "         ORIG  X'300'\n" + card + "         END   A\n"


PTIOS_SOURCE = ('tape', 'PTIOS_SYM.bin')

# name: (steps, keyboard source or None, fast io)
# A step is a directive at `??`, ('tape', NAME) for the high speed reader,
# ('teletype', NAME) for the teletype's reader at the first source read,
# ('source', CARDS) for cards on the high speed reader, or ('sense', N) for
# the SENSE switches other than 3. A keyboard card that ends in a left arrow
# is typed without a carriage return, the read having started over.
SESSIONS = {
    'ptios-sa': (['CH', 'CJ', PTIOS_SOURCE, 'SA'], None, True),
    'ptios-s': (['CH', 'CJ', PTIOS_SOURCE, 'S '], None, True),
    'ptios-ss0': ([('sense', 1), 'CH', 'CJ', PTIOS_SOURCE, 'SA'], None, True),
    'teletype': (['CT', 'CP', ('teletype', 'PTIOS_SYM.bin'), 'SA'], None, True),
    'keyboard-sa': (['CK', 'CJ', 'SA'], FEATURES, True),
    'keyboard-s': (['CK', 'CJ', 'S '], FEATURES, True),
    'keyboard-errors': (['CK', 'CJ', 'SA'], ERRORS, True),
    'undefined': (['CK', 'CJ', 'SA'], one("A        LDW   NOPE\n"), True),
    'operation': (['CK', 'CJ', 'SA'], one("A        FOO   1\n"), True),
    'expression': (['CK', 'CJ', 'SA'], one("A        LDW   A+\n"), True),
    'duplicate': (['CK', 'CJ', 'SA'], one("A        LDW   A\nA        LDW   A\n"), True),
    'range': (['CK', 'CJ', 'SA'], one("A        LLB   X'1FF'\n         DOT   99,1\n"), True),
    'external': (['CK', 'CJ', 'SA'], one("         LOAD  EXT\nA        JSX   EXT\n         LIBR  LIB\n"), True),
    'prep': (['CK', 'CJ', 'P '], FEATURES, True),
    'boot': (['CJ', 'X '], None, True),
    'boot-h': (['CJ', 'XH'], None, True),
    'forms': (['CK', 'CJ', 'S '], FORMS, True),
    'forms-sa': (['CK', 'CJ', 'SA'], FORMS_SA, True),
    'mistakes': (['CK', 'CJ', 'SA'], MISTAKES, True),
    'limits': (['CK', 'CJ', 'SA'], LIMITS, True),
    'edit': (['CK', 'CJ', 'S '], EDIT, True),
    'reader-error': (['CH', 'CJ', ('source', one("A        LDW   (B\n")), 'SA'], None, True),
    'prep-full': (['CK', 'CJ', 'P '], ''.join('L%03d     DATA  %d,%d,%d,%d\n' % ((n,) * 5) for n in range(110)), True),
}


def traced(names, argv_fn, programs=(None,)):
    """Run `argv_fn(trace_path, tmp)` with its trace reduced into
    runs/NAME.json for each name, each with its program as dis703's
    `--program` says: for each, how many entries into its START there were."""
    tmp = tempfile.mkdtemp(prefix='ray703-runs-')
    try:
        fifo = os.path.join(tmp, 'trace')
        os.mkfifo(fifo)
        outs = [(os.path.join(RUNS, name + '.json'), program) for name, program in zip(names, programs)]
        reduced = []
        reducer = threading.Thread(target=lambda: reduced.extend(dis703.reduce_trace(fifo, outs)))
        reducer.start()
        try:
            argv_fn(fifo, tmp)
        finally:
            # a run that never opened the fifo leaves the reducer waiting to
            # open it; one that did leaves it finishing, with no reader to
            # find, so the poke must not wait
            reducer.join(timeout=5)
            if reducer.is_alive():
                try:
                    os.close(os.open(fifo, os.O_WRONLY | os.O_NONBLOCK))
                except OSError:
                    pass
            reducer.join()
        for (out, _), (_, entries) in zip(outs, reduced):
            with open(out) as f:
                print('%s: %d words ran' % (out, len(json.load(f)['ran'])))
        return [entries for _, entries in reduced]
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


# A program for PTIOS to load: a line, a counted record and a file mark to unit
# 5, a line from the teletype while the tape is moved, and the three read back
# from unit 6. RTEXT asks for more than its line has, and RCOUNT for less.
RECORDS = """\
         ORG     X'200'
START    JSX     X'44'
         DATA    WTEXT
         JSX     X'46'
         DATA    WTEXT
         JSX     X'44'
         DATA    WCOUNT
         JSX     X'50'
         DATA    WMARK
         JSX     X'44'
         DATA    KEYS
         JSX     X'44'
         DATA    RTEXT
         JSX     X'44'
         DATA    RCOUNT
         JSX     X'44'
         DATA    RMARK
         JMP     X'40'
WTEXT    DATA    TEXT,THREE,X'5E',X'FFFF',0
WCOUNT   DATA    BINARY,X'8000'+TWO,X'5E',X'FFFF',0
WMARK    DATA    TEXT,THREE,X'5E',X'FFFF',0
KEYS     DATA    LINE,THREE,X'1B',X'FFFF',0
RTEXT    DATA    LINE,TEN,X'6B',X'FFFF',0
RCOUNT   DATA    WORDS,X'8000'+ONE,X'69',X'FFFF',0
RMARK    DATA    AFTER,THREE,X'6B',X'FFFF',0
ONE      DATA    1
TWO      DATA    2
THREE    DATA    3
TEN      DATA    10
TEXT     DATA    'AB','CD','EF'
BINARY   DATA    X'0D8A',X'8D00'
LINE     RES     10
WORDS    DATA    0,0
AFTER    DATA    0
         END     START
"""
PUNCHED = bytes.fromhex('05 8a c1 c2 c3 c4 c5 c6 8d  05 8a 00 04 0d 8a 8d 00 8d  05 87 8d')

# lines for PTIOS and its reply to each
COMMANDS = [('4:R', 'OK'), ('5:P', 'OK'), ('6:R', 'OK'), ('B:T', 'OK'), ('A:R', 'OK'),
            ('C:R', 'SAY IT AGAIN'), ('2;R', 'SAY IT AGAIN'), ('2:X', 'SAY IT AGAIN'), ('AX', 'SAY IT AGAIN'),
            # a backspace drops the line; the next key is lost, and a line feed begins it again
            ('2:X\b \n2:R', 'OK')]


def ptios_session(fifo, tmp):
    deck, path = os.path.join(tmp, 'records.asm'), os.path.join(tmp, 'records.tape')
    with open(deck, 'w') as f:
        f.write(RECORDS)
    words = os.path.join(tmp, 'records.lst')
    subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'asm703.py'), deck, '-a', path, '-l', words],
                   check=True, stdout=subprocess.DEVNULL)
    at = {}
    with open(words) as f:
        for line in f:
            for name in ('WTEXT', 'WMARK', 'RTEXT', 'RCOUNT', 'RMARK', 'TEXT', 'LINE', 'WORDS', 'AFTER'):
                m = re.match(r'\s*([0-9A-F]{4})\s.*\b%s +(DATA|RES)\b' % name, line)
                if m:
                    at[name] = int(m[1], 16)
    with open(os.path.join(TAPE_DIR, harness_test.PTIOS), 'rb') as f:
        origin, image, _ = tape703.read_tape(f.read())
    core = os.path.join(tmp, 'ptios.core')
    with open(core, 'wb') as f:
        f.write(bytes(origin * 2) + image)
    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', core, '--no-throttle', '--fast-io', '--halt', '-t', fifo])
    try:
        session = harness_test.Session(emu, tmp, open(os.devnull, 'wb'))
        for addr in (harness_test.DOIO, harness_test.LOADER):
            emu.add_break(addr)
        emu.set_reg('PC', origin)
        session.keyboard('PTIOS')
        for line, reply in COMMANDS:
            session.printed()
            session.type(line)
            for _ in range(line.count('\b')):
                session.keyboard('PTIOS')       # the same read, from its start
            session.keyboard('PTIOS')
            said = session.printed()
            if reply not in said:
                raise SystemExit('commands: PTIOS said %r to %r' % (said, line))
        session.type('AL')
        session.until('the loader', lambda pc, device, function: pc == harness_test.LOADER)
        with open(path, 'rb') as f:
            session.tape('records', f.read())
        # the loader goes round by its own beginning
        session.until('the loader', lambda pc, device, function: device == harness_test.TELETYPE)
        punched = os.path.join(tmp, 'punched')
        emu.save_tape(punched)
        with open(punched, 'rb') as f:
            frames = f.read()
        if frames != PUNCHED:
            raise SystemExit('commands: the punch has %s' % frames.hex(' '))
        session.tape('back', b'\0\0\0' + frames)
        session.type('GO')
        session.until('the loader', lambda pc, device, function: pc == harness_test.LOADER)
        # each file table's status and the byte address the transfer ended at,
        # which for a line is its carriage return's
        text, line, words, after = (2 * at[name] for name in ('TEXT', 'LINE', 'WORDS', 'AFTER'))
        want = {'WTEXT': (0, text + 6), 'WMARK': (0x10, text), 'RTEXT': (0, line + 6),
                'RCOUNT': (0, words + 4), 'RMARK': (0x10, after)}
        for name, (status, end) in want.items():
            got = emu.memw(at[name] + 3, 2)
            # the mark's status is a low byte, over what the register had
            if (got[0] & 0xff if status else got[0], got[1]) != (status, end):
                raise SystemExit('commands: %s has %04X %04X, not %04X %04X' % (name, *got, status, end))
        got = emu.memw(at['LINE'], 4) + emu.memw(at['WORDS'], 2)
        if got != [0xc1c2, 0xc3c4, 0xc5c6, 0x8d00, 0x0d8a, 0x8d00]:
            raise SystemExit('commands: read back %s' % ' '.join('%04X' % w for w in got))
    finally:
        if emu.child.poll() is None:
            emu.child.kill()
        emu.child.wait()
        emu.child.stdin.close()
        emu.close()
        if emu.socket_dir:
            shutil.rmtree(emu.socket_dir, ignore_errors=True)


def ptios(names):
    for name in names or ('commands',):
        if name != 'commands':
            raise SystemExit('ptios has one session, commands')
        traced(['ptios-commands'], ptios_session, [(0x80, 0x80, {1})])


# The FORTRAN harness's programs, by the loader's entries into X'80': PTIOS
# itself, then the compiler and the library twice each.
HARNESS_RUNS = [('ptios-fortran', (0x80, 0x80, {1})),
                ('fortran-harness', (0x80, 0x80, {2, 4})),
                ('fortlib-harness', (0x80, 0x80, {3, 5}))]


def harness():
    def run(fifo, tmp):
        wrapper = os.path.join(tmp, 'emu')
        with open(wrapper, 'w') as f:
            f.write('#!/bin/sh\nexec "%s" -t "%s" "$@"\n' % (EMU_BIN, fifo))
        os.chmod(wrapper, 0o755)
        env = dict(os.environ, EMU_BIN=wrapper, FORTRAN_TIMEOUT='900')
        subprocess.run([os.path.join(ROOT, 'test', 'run_ray703_fortran_test.py'),
                        os.path.join(tmp, 'fortran.log')], env=env, check=True)
    entries = traced([name for name, _ in HARNESS_RUNS], run, [program for _, program in HARNESS_RUNS])
    if entries[0] != 5:
        raise SystemExit('harness: the loader entered X\'80\' %d times, not 5' % entries[0])


# Each program's operator pause: SENSE 3 up, then down. The compiler's
# PREP pauses there before and after punching; the library's PAUSE is one.
SENSE3 = {'compiler': (0xb07, 0xb0a), 'library': (0x906, 0x909)}
# where the library waits for SENSE 3 down before it asks for a command
STOPPED = 0xada

STATEMENTS = """\
C     THE STATEMENTS AND FUNCTIONS IN THE COMPILER'S TABLE
      COMMON C(2),K
      DIMENSION A(5),B(2,3)
      K=7
      C(1)=1.5
      CALL SUB(C(2),K)
      DO 10 I=1,5
      A(I)=I*2
      IF (I-3) 10,20,10
20    B(1,2)=A(I)
10    CONTINUE
      N=2
      GO TO (30,40,50), N
30    STOP
40    X=EXP(1.)+ALOG(2.)+SIN(.5)+COS(.5)+SQRT(2.)+ATAN(1.)
      Y=ABS(-X)+SIGN(2.,-1.)+FLOAT(IABS(-3))
      J=IFIX(Y)+ISIGN(4,-1)
      L=IAND(12,10)+IOR(12,10)+IEOR(12,10)+NOT(0)
      M=ISWCH(3)
      READ (6,4) P,Q,KA
      GO TO 50
50    WRITE (13,1) X,Y,B(1,2),C(2)
      WRITE (13,2) J,L,M,K
      PRINT 3, X,P,Q,KA
      WRITE (5,1) P,Q
1     FORMAT (4F10.4)
2     FORMAT (4I6)
3     FORMAT (1X,E14.6/5H DONE,2E12.4,I5)
4     FORMAT (F6.2,E10.3,I4)
      PAUSE
      STOP
      END
"""
SUBROUTINE = """\
      SUBROUTINE SUB(Z,KK)
      COMMON C(2),K
      Z=KK
      Z=Z+C(1)
      K=K+1
      RETURN
      END
"""
DATA = """\
  1.25-3.500E+02  17
"""
# a line for each of the compiler's complaints that could be found
ERRORS = """\
      DIMENSION A(2),A(3)
      X=I+
      DIMENSION B(
      F(Y)=Y
      X=1.5E99
      X=I+1.5
10    X=1.
10    X=2.
      DO 20 I=1,5
      GO TO 999
      X=(1.+2.
      IF (X) 1,2
      Y=SIN(1.,2.)
      A(1,2)=1.
      WRITE (13,99) X
      FUNCTION G(X)
      RETURN
      READ (13) X
      ABCDEFGH=1
      X=1.+*2.
      END
"""
# a function the library does not have; a CALL of a subroutine never
# compiled sends the library off into empty memory instead
MISSING = """\
      X=TANH(1.)
      STOP
      END
"""
PREP = ['      I=3', '      X=I+', '      Y=X*2.', '      END']

# what STATEMENTS leaves out, for `GC`: LOCAT, continuation cards, the forms
# an expression takes, transfers without a format, subroutines without
# arguments and compiled ahead of the program that calls them. It ends on a
# card behind END, which C reads for.
FORMS = """\
      LOCAT LO(3),X'1800'
      COMMON S(2)
      DIMENSION A(3),B(2,3)
C     A COMMENT
*     ANOTHER
      X=3.
      Y=-X**2
      Z=0.-X**2
      WRITE (13,1) Y,Z
      K=2
      J=5
      L=0
      DO 10 I=1,K*2
      M=J*3+1
10    L=L+1
      LO(2)=X'1F'
      N=LO(2)+
     *1
      WRITE (13,2) L,M,N
      L=0
      DO20I=1,5,2
      DO 20 J=I+0,K+3
20    L=L+J
      AB1CD=2.^3.+1.5E-3
      AB1CE=(AB1CD+1.E+1)*(+X-1.0)/2.
      I=4)
      J=N=(I+3)*2-7/2
      M=2**3**2
      WRITE (13,2) L,I,J,N,M,-7/2
      CALL SET(A(1),3)
      CALL NONE
      B(I-2,J-9)=A(I-1)
      WRITE (13,1) AB1CD,AB1CE,
     *B(2,2)
      WRITE (5) A
      IF=3
      Q=4.25
      R=4.25
      DIMENSION Q(5)
      WRITE (13,1) S(2),R
      GOTO30
      READ (6) A
      REWIND 5
      BACKSPACE K
      ENDFILE 5
      PAUSE Z12
30    STOP 77
1     FORMAT (5H REAL,
     *3F12.4)
2     FORMAT (4H INT,6I6)
      END
      END
"""
SET = """\
      SUBROUTINE SET(C,N)
      COMMON P(2)
      DIMENSION C(3)
      P(2)=N
      DO 1 I=1,N
1     C(I)=I*I
      RETURN
      END
"""
NONE = """\
      SUBROUTINE NONE
      RETURN
      END
"""

# the error codes, ten to a compile, which is all the compiler keeps
MISTAKES = ["""\
      COMMON A(2)
      COMMON B
      DIMENSION C(16384)
      DIMENSION D(200,200)
      DIMENSION E(2,20000)
      LOCAT F(5),X'200'
      LOCAT F(5)
      LOCAT F(5),5
      SUBROUTINE S(G(3))
      DIMENSION H(1,2,3)
      LOCAT F(5),X'12'3
      END
""", """\
      DIMENSION C(3)
      X=C
      IF X) 10,10,10
      DO 10 I=1,X
      I=I**X
      WRITE (X,1) I
      DO 10 I=1
      X=1.E99
      X=1.E40000
      I=40000
      X=X'1
      END
""", """\
      GO TO 10 X
10    CONTINUE X
      GO TO 100000
100000 X=1.
      GO TO X
      IF (I) 10,10,10 X
      WRITE (5) Q
      X+1
      I J=4
      I=1
      X=I(3)
      END
""", """\
      SUBROUTINE T(X)
      SUBROUTINE T(X)
      SUBROUTINE U X
      DIMENSION T(3)
      X=(Y=1.)
      SIN(X)=1.
      X=1.+2.)*3.
      X=ABS(1.+(2.+3.)
      X=(1.
      PAUSE 12345
      X=1E3
      IF (X) 10,10
      END
"""]
FULL = """\
      DIMENSION A(1530)
      A(1)=1.
      I=2
      I=3
      END
"""
TOO_BIG = """\
      DIMENSION A(5000)
      A(1)=1.
      END
"""
LISTED = """\
      X=I+
      I=1
      X=+*2.
      END
"""
# the library's functions either side of the points where their method
# changes, powers, subscripts and labels out of range, and the conversions
FUNCTIONS = """\
      DIMENSION A(3),B(2,2),KB(2,2)
      DO 10 I=1,14
      X=I-7
      X=X*.3
      Y=ATAN(X)
      Z=SIN(X)
      W=COS(X)
10    WRITE (13,1) X,Y,Z,W,EXP(X)
      X=.03
      DO 20 I=1,9
      Y=ALOG(X)
      Z=SQRT(X)
      WRITE (13,1) X,Y,Z
20    X=X*2.7
      WRITE (13,1) ATAN(.01),EXP(.0001),EXP(.2),SIN(20000.)
      X=0.-2.
      WRITE (13,2) X**.5,ALOG(0.),SQRT(X),EXP(200.),EXP(0.-200.)
      WRITE (13,2) X**(0-3),X**0,4.**.5,1.E30*1.E30,1.E-30*1.E-30
      WRITE (13,2) 1./0.,1.-1.,1.+1.E-9,1.E-38/8.
      WRITE (13,2) SIN(8000.),SIN(9000.),ATAN(.2),EXP(100.),EXP(0.-100.)
      WRITE (13,2) ABS(1.5),SIGN(1.5,X),SIGN(1.5,2.),1.5-1.4999999
      WRITE (13,2) ALOG(X),COS(9000.)
      K=0-1
      N=0
      WRITE (13,3) 2**K,N**K,K**(0-3),3**4,7**0,(0-3)**3
      WRITE (13,3) IFIX(.4),IFIX(0.-3.7),IFIX(40000.),5/N,300*300
      WRITE (13,3) IABS(5),ISIGN(5,2),32767+1
      I=0-5
      GO TO (30,40,50),I
30    WRITE (13,4)
      I=9
      GO TO (30,40,50),I
40    I=2
50    WRITE (13,5)
      A(1)=1.
      B(1,1)=7.
      I=4
      WRITE (13,2) A(I),A(I-5),B(3,1),B(1,0),B(1,3),B(0,1)
      KB(2,1)=5
      WRITE (13,3) KB(2,1)
      X=0.-1.
60    IF (X) 70,80,90
70    X=0.
      GO TO 60
80    X=1.
      GO TO 60
90    I=123
      WRITE (13,6) I,I
      WRITE (13,7) I
      WRITE (13,8) X,X
      X=0.-1234.5678
      WRITE (13,9) X,X/1.E7
      WRITE (13,11) X/1.E12,X
      WRITE (13,2) 123456789.,99.9999999
1     FORMAT (F9.3,4F11.7)
2     FORMAT (5E13.5)
3     FORMAT (6I7)
4     FORMAT (4H TEN)
5     FORMAT (1X,'THIRTY',/,3H OK)
6     FORMAT (I2/I8)
7     FORMAT (I12)
8     FORMAT (F4.1)
9     FORMAT (F12.3,F12.6)
11    FORMAT (F8.3,E24.12)
      STOP
      END
"""
READING = """\
      READ (6,1) I,J,X,Y
      WRITE (13,2) I,J,X,Y
      READ (6,3) I,X,J,Y,Z
      WRITE (13,2) I,J,X,Y,Z
      READ (6,4) X
      STOP
1     FORMAT (I5,I3,/,E8.0,F6.2)
2     FORMAT (2I6,3E14.6)
3     FORMAT (FF)
4     FORMAT (F6.2)
      END
"""
READING_DATA = """\
- 1 2+ 7
 2.5E- 3 -1234
 5  2.5E1 -7 1E+3 40.
 1 2
"""
# a program for each of the library's complaints but FM, which READING ends
# on, and MS for a missing function, which MISSING has
WRONG = {
    'FD': "      WRITE (13,1) X\n1     FORMAT (2(F6.1))\n      END\n",
    'FD in a READ': "      READ (6,1)\n1     FORMAT (6H      )\n      END\n",
    'FT': "      WRITE (13,1) X\n1     FORMAT (I6)\n      END\n",
    'FT integer': "      WRITE (13,1) I\n1     FORMAT (F6.1)\n      END\n",
    'FW': "      X=1234.5\n      WRITE (13,1) X\n1     FORMAT (F6.3)\n      END\n",
    'FW E': "      WRITE (13,1) X\n1     FORMAT (E6.3)\n      END\n",
    'FW line': "      WRITE (13,1)\n1     FORMAT (120X,20X)\n      END\n",
    'FM': "      READ (6,1) I\n1     FORMAT (I6)\n      END\n",
    'MS': "      CALL NONE(1)\n      END\n",
}
# a loop to stop with SENSE 3 and go on with
LOOP = """\
      DO 10 I=1,3
10    CONTINUE
      WRITE (13,1) I
1     FORMAT (I3)
      STOP
      END
"""
# PREP goes by the same statements and compiles nothing; PC takes
# continuation cards
CHECKED = [line for line in FORMS.splitlines() if 'LOCAT' not in line and 'LO(' not in line]


def wrong(name):
    return [('load', 'compiler'), ('G', NONE), ('G', WRONG[name]), ('E',), ('load', 'library'),
            ('data', ' 40000\n'), ('G',), ('E',)]


# name: steps. A step is ('load', 'compiler' or 'library') at the loader;
# a command or a line for the teletype's next read, with a source for the
# reader threaded first; ('data', TEXT) for a data tape on the reader;
# ('sense', N) for the SENSE switches other than 3; ('stop', ADDR) to put
# SENSE 3 up at an address and down again at the library's wait for that; or
# ('loader',), to run on to the loader.
FORTRAN_SESSIONS = {
    'statements': [('load', 'compiler'), ('GL', STATEMENTS), ('G', SUBROUTINE), ('E',),
                   ('load', 'library'), ('data', DATA), ('B',), ('G',), ('loader',),
                   ('load', 'library'), ('data', DATA), ('V',), ('G',), ('loader',),
                   ('load', 'library'), ('data', DATA), ('C',), ('G',), ('loader',),
                   ('load', 'library'), ('data', DATA), ('N',), ('G',), ('loader',)],
    'errors': [('load', 'compiler'), ('G', ERRORS), ('I',), ('P',)] + [(line,) for line in PREP] +
              [('B',), ('I',), ('G', MISSING), ('E',), ('load', 'library'), ('G',), ('E',), ('loader',)],
    'forms': [('load', 'compiler'), ('G', SET), ('GC', FORMS), ('G', NONE), ('BT',), ('E',),
              ('load', 'library'), ('G',), ('loader',)],
    'mistakes': [('load', 'compiler')] + [('G', cards) for cards in MISTAKES] +
                [('I',), ('G', FULL), ('I',), ('G', TOO_BIG), ('I',), ('GL', LISTED), ('sense', 1), ('GL', LISTED),
                 ('sense', 0), ('E',), ('loader',)],
    'functions': [('load', 'compiler'), ('G', FUNCTIONS), ('E',), ('load', 'library'), ('G',), ('loader',)],
    'reading': [('load', 'compiler'), ('G', READING), ('E',), ('load', 'library'), ('data', READING_DATA),
                ('G',), ('E',), ('loader',)],
    'wrong': [step for name in WRONG for step in wrong(name)] + [('loader',)],
    'stopped': [('load', 'compiler'), ('G', LOOP), ('E',), ('load', 'library'), ('Q',), ('G',), ('stop', 0x91e),
                ('C',), ('G',), ('loader',)],
    'prep': [('load', 'compiler'), ('PC',)] + [(line,) for line in CHECKED] +
            [('Q',), ('P',)] + [(line,) for line in SET.splitlines()] +
            [('P',)] + [('C     %-54d' % n,) for n in range(180)] + [('      END',), ('E',), ('loader',)],
}


def fortran_windows(steps):
    """Which of the loader's entries into X'80' start the compiler and
    which the library: PTIOS's own start is the first."""
    windows, entry = {'compiler': set(), 'library': set()}, 1
    for step in steps:
        if step[0] == 'load':
            entry += 1
            windows[step[1]].add(entry)
    return windows


def fortran_session(name, steps, fifo, tmp):
    with open(os.path.join(TAPE_DIR, harness_test.PTIOS), 'rb') as f:
        origin, image, _ = tape703.read_tape(f.read())
    core = os.path.join(tmp, 'ptios.core')
    with open(core, 'wb') as f:
        f.write(bytes(origin * 2) + image)
    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', core, '--no-throttle', '--fast-io', '--halt', '-t', fifo])
    tapes = {'compiler': harness_test.COMPILER, 'library': harness_test.RUNTIME}
    harness_test.TIMEOUT = 300
    try:
        session = harness_test.Session(emu, tmp, open(os.devnull, 'wb'))
        for addr in (harness_test.DOIO, harness_test.LOADER, harness_test.START):
            emu.add_break(addr)
        emu.set_reg('PC', origin)
        for assignment in harness_test.ASSIGN:
            session.keyboard('PTIOS')
            session.type(assignment)
        session.keyboard('PTIOS')
        session.type('AL')
        session.until('the loader', lambda at, device, function: at == harness_test.LOADER)
        program, sense = None, 0
        for step in steps:
            if step[0] == 'load':
                if program:
                    for addr in SENSE3[program]:
                        emu.remove_break(addr)
                program = step[1]
                session.load(tapes[program])
                for addr in SENSE3[program]:
                    emu.add_break(addr)
                continue
            if step[0] == 'sense':
                sense = step[1]
                emu.set_reg('SS', sense)
                continue
            if step[0] == 'stop':
                for addr, switches in ((step[1], 8), (STOPPED, 0)):
                    emu.add_break(addr)
                    session.until('%04X' % addr, lambda at, device, function: at == addr)
                    emu.remove_break(addr)
                    emu.set_reg('SS', sense | switches)
                continue
            if step[0] == 'data':
                session.tape(name + '.dat', harness_test.source_tape(step[1]))
                continue
            while True:
                at, device, function = session.stop()
                if program and at == SENSE3[program][0]:
                    emu.set_reg('SS', sense | 8)
                elif program and at == SENSE3[program][1]:
                    emu.set_reg('SS', sense)
                elif step[0] == 'loader' and at == harness_test.LOADER:
                    break
                elif at == harness_test.DOIO and device == harness_test.TELETYPE and function in (0x9, 0xb):
                    if step[0] == 'loader':
                        raise SystemExit('%s: asked for a command on the way to the loader: %r'
                                         % (name, session.printed()))
                    if len(step) > 1:
                        # the compiler reads to column 72, and would drop the statement
                        long = [card for card in step[1].splitlines() if len(card) > 72]
                        if long:
                            sys.exit('%s: a card is over 72 columns: %s' % (name, long[0]))
                        session.tape(name + '.for', harness_test.source_tape(step[1]))
                    session.type(step[0])
                    break
                elif at == harness_test.LOADER:
                    raise SystemExit('%s: in the loader, waiting to type %r: %r'
                                     % (name, step[0], session.printed()))
        print('%s: %s' % (name, session.printed().replace('\r', '').strip()))
    finally:
        if emu.child.poll() is None:
            emu.child.kill()
        emu.child.wait()
        emu.child.stdin.close()
        emu.close()
        if emu.socket_dir:
            shutil.rmtree(emu.socket_dir, ignore_errors=True)


def fortran(names):
    if not names or 'harness' in names:
        harness()
    for name in names or FORTRAN_SESSIONS:
        if name == 'harness':
            continue
        steps = FORTRAN_SESSIONS[name]
        windows = fortran_windows(steps)
        runs = [(prefix + name, (0x80, 0x80, windows[program]))
                for prefix, program in (('fortran-', 'compiler'), ('fortlib-', 'library')) if windows[program]]
        entries = traced([run for run, _ in runs], lambda fifo, tmp: fortran_session(name, steps, fifo, tmp),
                         [window for _, window in runs])
        loads = 1 + sum(1 for step in steps if step[0] == 'load')
        if entries[0] != loads:
            raise SystemExit('%s: the loader entered X\'80\' %d times, not %d' % (name, entries[0], loads))


def sym1_session(name, steps, cards, fast_io, fifo, tmp):
    with open(os.path.join(TAPE_DIR, '390470.BIN'), 'rb') as f:
        origin, image, _ = tape703.read_tape(f.read())
    core = os.path.join(tmp, 'sym.core')
    with open(core, 'wb') as f:
        f.write(bytes(origin * 2) + image)
    argv = [EMU_BIN, '-s', 'ray703', '-r', core, '--no-throttle', '--halt', '-t', fifo]
    if fast_io:
        argv.append('--fast-io')
    emu = Emu.spawn(argv)
    steps, cards = list(steps), (cards or '').splitlines()
    sense, teletype = 0, []

    def listen():
        for _ in range(64):
            if emu.status()['pc'] == LISTENING:
                return
            emu.step()
        raise SystemExit('%s: the read never reached its wait' % name)

    try:
        for addr in (KEYBOARD, SOURCE, PAUSE, SWITCH_DOWN):
            emu.add_break(addr)
        emu.set_reg('PC', START)
        while True:
            emu.run()
            try:
                ev = emu.events.get(timeout=10 if fast_io else 300)
            except queue.Empty:
                break           # SYM I's own loop: the session ends there
            if not isinstance(ev, Stopped) or ev.reason != 'break':
                break           # its HLT
            if ev.pc == KEYBOARD:
                while steps and isinstance(steps[0], tuple):
                    kind, value = steps.pop(0)
                    if kind == 'tape':
                        emu.tape(0, os.path.join(TAPE_DIR, value))
                    elif kind == 'source':
                        path = os.path.join(tmp, 'cards')
                        with open(path, 'wb') as f:
                            f.write(harness_test.source_tape(value))
                        emu.tape(0, path)
                    elif kind == 'teletype':
                        teletype.append(os.path.join(TAPE_DIR, value))
                    elif kind == 'sense':
                        sense = value
                        emu.set_reg('SS', sense)
                if not steps:
                    break
                listen()
                emu.key('\n' + steps.pop(0))
            elif ev.pc == SOURCE:
                device = emu.memw(SOURCE_DEVICE, 1)[0]
                if device == TELETYPE_TAPE and teletype:
                    listen()
                    emu.tape(1, teletype.pop(0))
                elif device == KEYS:
                    listen()
                    card = cards.pop(0) if cards else '         END'
                    emu.key('\n' + card + ('' if card.endswith('_') else '\r'))
            elif ev.pc == PAUSE:
                emu.set_reg('SS', sense | 8)
            elif ev.pc == SWITCH_DOWN:
                emu.set_reg('SS', sense)
    finally:
        if emu.child.poll() is None:
            emu.child.kill()
        emu.child.wait()
        emu.child.stdin.close()
        emu.close()
        if emu.socket_dir:
            shutil.rmtree(emu.socket_dir, ignore_errors=True)


def sym1(names):
    for name in names or SESSIONS:
        steps, cards, fast_io = SESSIONS[name]
        traced(['sym1-' + name], lambda fifo, tmp: sym1_session(name, steps, cards, fast_io, fifo, tmp))


PROGRAMS = {'fortran': fortran, 'ptios': ptios, 'sym1': sym1}


def main():
    if len(sys.argv) < 2 or sys.argv[1] not in PROGRAMS:
        print(__doc__.split('\n\n')[1], file=sys.stderr)
        return 1
    os.makedirs(RUNS, exist_ok=True)
    PROGRAMS[sys.argv[1]](sys.argv[2:])
    return 0


if __name__ == '__main__':
    sys.exit(main())
