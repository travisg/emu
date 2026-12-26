#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Raytheon's SYM I at work: an absolute program held to its binary tape, one
from a manual held to its printed listing, and relocatable modules loaded and
linked by Raytheon's loader. Three sessions, side by side.

**PTIOS.** Three tapes, as the University of Stuttgart's computer museum read them off
its 704 (tools/fetch-roms.py puts them in roms/703/tapes): SYM I/PREP, the
one-pass assembler for a 4K machine (DN 390470, 7/10/70), the SYM source of
PTIOS (DN 393954, 1981), and the PTIOS binary tape the museum ran. SYM I
assembles the source off the high speed reader and punches an absolute tape;
that tape has to be the binary tape, frame for frame from its first record
to its last, and the listing has to show every word of it. Then asm703.py
--sym1 -a, given the same cards, has to punch the same tape: two assemblers,
twenty years apart in their writing, agreeing to the frame.

**The manual's listing.** The I/O Monitor document (DN 391476, October 1968)
prints a sample program as SYM I listed it: each card's words as the card is
typed at the keyboard, a `*` on a word that refers to something further down
and so holds a link of SYM I's chain, and then the whole program with the
references filled. The same cards typed here have to print the same, but for
two words the document has wrong by its own account (ERRATA).

**Relocatable.** `S ` assembles three modules off the reader: that program
without its ORIG card, and a pair, MAIN and PART, the first calling an entry
of the second. tools/reload703.py has to read each tape. Then X-RAY and the
1968 relocating loader, which run_ray703_xray_test.py drives, take the same
tapes off the teletype's reader: the program goes back to the words of the
document's listing, 800 being where the loader puts it, and reads its record
and types DONE; and the pair is linked and adds up its numbers. What a
relocatable deck wants of its writer:

- No ORIG. SYM I takes any operation it does not know for a call of an
  external by that name, and here ORIG is one.
- An external is named by LOAD, or by standing as an operation: `TOTL A,B`
  is a page selection, a JSX and the two addresses.
- NTRY comes behind the label it names; in front, SYM I calls the label a
  duplicate and stops.
- Each module's text ends in a short record, and its names and END are in
  another. END with a label sets the top bit of the address, so word 0 will
  do for a start. One BELL follows; the end of a tape wants a second, which
  is the operator's to add.

SYM I is written into core at its origin and started at word X'800', where
its last record points. It owns the machine: its own interrupt-driven driver
for the teletype, the reader and the punch, nothing below X'5B0' but its
symbol table. No operating instructions for it are at hand (the 706 User's
Manual's 1-6.4.1 describes it, not how to run it), so this is what was read
out of the code and seen in runs:

- It prints `??` and reads a directive from the keyboard: a line feed and
  then exactly two characters, no carriage return -- the read takes two and
  disconnects, so a return typed after them would arrive at a teletype the
  program no longer expects anything from. `CT`, `CK` or `CH` takes the
  source from the teletype's reader, its keyboard or the high speed reader;
  `CP` or `CJ` punches the object on the teletype or the high speed punch.
  `SA` assembles absolute and `S ` (a space) relocatable; `P` is PREP, `X`
  puts a bootstrap in core and halts and `D` starts over.
- It stops for the operator by showing a code in the accumulator's lamps,
  rolling it round, until SENSE switch 3 goes up and comes down again
  (`X'7B7'`, the code its argument): 1 with the source read, 2 when the
  listing is done and the punch is wanted, 3 when the object is punched.
  A code above X'F00' is a fatal error, after which it prints the card and
  starts over.
- `SA` lists each word as its address, the word and the first four letters
  of its label; an error flags the card with a letter in front. The listing
  comes after the assembly, from core, and SENSE 0 up skips it or cuts it
  short, being tested before each word; this run leaves it down.

The session is paced on breakpoints rather than the clock: SYM I's keyboard
read (`X'6FC'`), stepped on to its wait so the teletype is listening before a
key goes in; its pause (`X'7B7'`), where SENSE 3 goes up; and the pause's
wait for the switch to come down (`X'7D1'`).

The binary tape's last word, X'16A', is in no card of the listing: it is
the tape's check word, the image's byte sum folded once (tools/tape703.py),
compared with the rest of the tape.

Negative controls, each of which must FAIL: SYM_CONTROL=source (one card's
operand changed), =tape (one frame of SYM I's tape changed, in its
mnemonic table, so that LDX assembles as LDW), =nop (asm703 without
--sym1, whose NOP is the 1968 listings' 0900 rather than SYM I's 0A00),
=manual (a card of the sample program changed), =short (MAIN's tape without
its last record) and =entry (PART without its NTRY card).
"""

import concurrent.futures
import contextlib
import os
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, 'tools'))

from emudbg import Emu, Stopped  # noqa: E402
import reload703  # noqa: E402
import run_ray703_xray_test as xray_test  # noqa: E402
import tape703  # noqa: E402

EMU_BIN = os.path.abspath(os.environ.get('EMU_BIN', os.path.join(ROOT, 'target', 'debug', 'emu')))
TAPE_DIR = os.path.abspath(os.environ.get('TAPE_DIR', os.path.join(ROOT, 'roms', '703', 'tapes')))
LOG_FILE = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(HERE, 'ray703_sym_test.log')
CONTROL = os.environ.get('SYM_CONTROL', '')
CONTROLS = ('source', 'tape', 'nop', 'manual', 'short', 'entry')
TIMEOUT = float(os.environ.get('SYM_TIMEOUT', '120'))

SYM, SOURCE, BINARY = '390470.BIN', 'PTIOS_SYM.bin', 'PTIOS.bin'

# SYM I in core: where it starts, its keyboard read and the wait in it, its
# pause for the operator and the pause's wait for SENSE 3 to come down.
START, KEYBOARD, LISTENING, PAUSE, SWITCH_DOWN = 0x800, 0x6fc, 0x70f, 0x7b7, 0x7d1
SENSE_3 = 1 << 3
# Its read of a card, and the device it reads them from: the keyboard's code.
SOURCE_READ, SOURCE_DEVICE, KEYS = 0x747, 0x6d3, 0xeb
# The pause codes of one assembly, in order.
CODES = [1, 2, 3]

# The sample program of DN 391476, appendix A.
SAMPLE = """\
*        TEST PROGRAM TO READ A RECORD FROM
*        THE BINT UNIT AND TYPE OUT DONE.
         ORIG  2048
READ     EQU   9
WRIT     EQU   X'E'
BINT     EQU   1
BIN      EQU   1
ALPH     EQU   0
LIST     EQU   3
EXIT     EQU   64
OPEN     EQU   66
DOIO     EQU   68
STAT     EQU   70
STRT     SMB   OPEN
         JSX   OPEN,RFIT,RBUF,RWC,BINT,READ,BIN
         SMB   OPEN
         JSX   OPEN,TFIT,RBUF,RWC,LIST,WRIT,ALPH
         SMB   DOIO
         JSX   DOIO,RFIT
         SMB   STAT
         JSX   STAT,RFIT,RERR
         SMB   DOIO
         JSX   DOIO,TFIT,FMES,TWO
         SMB   STAT
         JSX   STAT,TFIT
         SMB   EXIT
         JSX   EXIT
RBUF     RES   10
RFIT     RES   8
TWO      D     2
RERR     STW   RER
         SMB   DOIO,TFIT
         JSX   DOIO,TFIT
         LDX   RER
         JMP * 2
RER      DATA  0
TFIT     RES   8
FMES     D     'DO','NE'
RWC      DATA  10
         END
"""
# What it prints as the cards go in, from the first word's address, a
# reserved block passed over by an address of its own, and its pseudo listing
# with the labels, both as the document prints them.
TYPED = """
0800: 0080 2042 *37FF *37FF *37FF 0001 0009 8001 0080 2042 *37FF *3003 *3004 0003 000E 8000
0810: 0080 2044 *3802 0080 2046 *3012 *3FFF 0080 2044 *300A *37FF *3FFF 0080 2046 *3819 0080 2040
0833: 0002 *77FF 0080 2044 *381E *9034 1802 0000
0843: C4CF CEC5 000A
"""
PSEUDO = """
0800: 0080 2042 082B 0821 0846 0001 0009 8001 0080 2042 083B 0821 0846 0003 000E 8000
0810: 0080 2044 882B 0080 2046 082B 8834 0080 2044 083B 0843 8833 0080 2046 883B 0080 2040
0821: 0000 0000 0000 0000 0000 0000 0000 0000 0000 0000
082B: 0000 0000 0000 0000 0000 0000 0000 0000
0833: 0002 703A 0080 2044 883B 903A 1802 0000
083B: 0000 0000 0000 0000 0000 0000 0000 0000
0843: C4CF CEC5 000A
"""
LABELS = {0x800: 'STRT', 0x821: 'RBUF', 0x82b: 'RFIT', 0x833: 'TWO', 0x834: 'RERR', 0x83a: 'RER', 0x83b: 'TFIT',
          0x843: 'FMES', 0x845: 'RWC'}
# The references to RWC, printed as 0846 with RWC itself printed at 0845.
ERRATA = {0x804: 0x845, 0x80c: 0x845}

COUNT = 100
MAIN = """\
*        TOTL, IN THE OTHER MODULE, ADDS UP COUN NUMBERS INTO ANSR
EXIT     EQU   64
START    TOTL  COUN,ANSR
         SMB   EXIT
         JMP   EXIT
COUN     DATA  %d
ANSR     DATA  0
         END   START
""" % COUNT
PART = """\
*        TOTL  N,SUM
TOTL     STX   RET
         LDX * 0
         LDW * 0
         STW   LEFT
         CLR
LOOP     STW   SUM
         ADD   LEFT
         STW   SUM
         LDW   LEFT
         SUB   ONE
         STW   LEFT
         LDW   LEFT
         SAZ
         JMP   MORE
         LDX   RET
         LDX * 1
         LDW   SUM
         STW * 0
         LDX   RET
         JMP * 2
MORE     LDW   SUM
         JMP   LOOP
ONE      DATA  1
LEFT     DATA  0
SUM      DATA  0
RET      DATA  0
         NTRY  TOTL
         END
"""


class Failed(Exception):
    pass


class Session:
    def __init__(self, emu, log):
        self.emu, self.log = emu, log
        self.deadline = time.monotonic() + TIMEOUT
        self.codes = []
        self.waiting = False        # stopped at the `??`'s keyboard read

    def stop(self):
        """Run to the next breakpoint and return its address."""
        self.emu.run()
        try:
            ev = self.emu.events.get(timeout=max(0.0, self.deadline - time.monotonic()))
        except queue.Empty:
            self.emu.halt()
            raise Failed('it went no further; it is at %04X' % self.emu.status()['pc']) from None
        if not isinstance(ev, Stopped):
            raise Failed('the emulator went away: %r' % (ev,))
        if ev.reason != 'break':
            raise Failed('stopped (%s) at %04X in front of `%s`' % (ev.reason, ev.pc, ev.insn))
        return ev.pc

    def operator(self):
        """At the pause: note its code, raise SENSE 3, and lower it again
        once the pause is waiting for that."""
        code = self.emu.memw(self.emu.reg('IX'), 1)[0] & 0xfff
        self.codes.append(code)
        self.log.write(('--- pause %X ---\n' % code).encode())
        if code >= 0xf00:
            # the card in error is printed after the switch, so let it go by
            self.emu.set_reg('SS', SENSE_3)
            self.until(lambda at: at == SWITCH_DOWN)
            self.emu.set_reg('SS', 0)
            self.until(lambda at: at == KEYBOARD)
            raise Failed('SYM I stopped with code %X: %r' % (code, self.printed()[-80:]))
        self.emu.set_reg('SS', SENSE_3)
        if self.stop() != SWITCH_DOWN:
            raise Failed('the pause did not wait for SENSE 3 to come down')
        self.emu.set_reg('SS', 0)

    def until(self, want):
        while True:
            at = self.stop()
            if want(at):
                return
            if at == PAUSE:
                self.operator()

    def listen(self):
        """From a read's entry to its wait, so that the teletype is
        listening before a key goes in."""
        for _ in range(64):
            if self.emu.status()['pc'] == LISTENING:
                return
            self.emu.step()
        raise Failed('the keyboard read never reached its wait')

    def directive(self, text):
        """At the `??`: a line feed and the two characters."""
        if not self.waiting:
            self.until(lambda at: at == KEYBOARD)
        self.waiting = False
        self.listen()
        self.emu.key('\n' + text)

    def assemble(self, how, cards=()):
        """An assembly, round to the next `??`; `cards` for the keyboard."""
        self.codes = []
        self.directive(how)
        cards = list(cards)
        while True:
            self.until(lambda at: at in (KEYBOARD, SOURCE_READ))
            if self.emu.status()['pc'] == KEYBOARD:
                break
            if self.emu.memw(SOURCE_DEVICE, 1)[0] == KEYS:
                if not cards:
                    raise Failed('it wanted a card after the last')
                self.listen()
                self.emu.key('\n' + cards.pop(0) + '\r')
        self.waiting = True
        if self.codes != CODES:
            raise Failed('the pauses were %r, not %r' % (self.codes, CODES))

    def printed(self):
        return bytes(c & 0x7f for c in self.emu.output).replace(b'\0', b'').decode('ascii', 'replace')


def words(frames):
    origin, image, _ = tape703.read_tape(frames)
    return origin, [image[i] << 8 | image[i + 1] for i in range(0, len(image), 2)]


def records(frames):
    """A tape's frames from its first record on, the trailer dropped."""
    first = frames.index(b'\x8a\x00\x02')
    return frames[first:].rstrip(b'\0')


@contextlib.contextmanager
def sym1(workdir, log, sym=None):
    """SYM I in core, at its start."""
    if sym is None:
        with open(os.path.join(TAPE_DIR, SYM), 'rb') as f:
            sym = f.read()
    origin, image, _ = tape703.read_tape(sym)
    core = os.path.join(workdir, 'sym.core')
    with open(core, 'wb') as f:
        f.write(bytes(origin * 2) + image)
    emu = Emu.spawn([EMU_BIN, '-s', 'ray703', '-r', core, '--no-throttle', '--fast-io', '--halt'], log=log)
    session = Session(emu, log)
    try:
        for addr in (KEYBOARD, SOURCE_READ, PAUSE, SWITCH_DOWN):
            emu.add_break(addr)
        emu.set_reg('PC', START)
        yield session
    finally:
        log.write(('--- printed ---\n%s\n' % session.printed().replace('\r', '')).encode())
        if emu.child.poll() is None:
            emu.child.kill()
        emu.child.wait()
        emu.child.stdin.close()
        emu.close()
        if emu.socket_dir:
            shutil.rmtree(emu.socket_dir, ignore_errors=True)


def punched(emu, workdir, name='punched'):
    """The tape torn off the punch."""
    path = os.path.join(workdir, name + '.bin')
    emu.save_tape(path)
    with open(path, 'rb') as f:
        return f.read()


def ptios(workdir, log):
    with open(os.path.join(TAPE_DIR, SYM), 'rb') as f:
        sym = f.read()
    with open(os.path.join(TAPE_DIR, SOURCE), 'rb') as f:
        source = f.read()
    with open(os.path.join(TAPE_DIR, BINARY), 'rb') as f:
        binary = f.read()

    if CONTROL == 'tape':
        # the mnemonic table: four letters and the opcode word, here LDX's
        entry = sym.index(bytes(c | 0x80 for c in b'LDX '))
        sym = sym[:entry + 4] + bytes([0x80]) + sym[entry + 5:]
    if CONTROL == 'source':
        card = bytes(c | 0x80 for c in b'LDX   H127')
        if card not in source:
            raise Failed('the control card is not on the source tape')
        source = source.replace(card, bytes(c | 0x80 for c in b'LDX   H9  '))

    tape = os.path.join(workdir, 'source.bin')
    with open(tape, 'wb') as f:
        f.write(source)

    with sym1(workdir, log, sym) as session:
        emu = session.emu
        session.directive('CH')
        session.directive('CJ')
        emu.tape(0, tape)
        session.assemble('SA')
        printed = session.printed()
        listing = printed[printed.index('SA') + 2:]
        flagged = [line for line in listing.split('\r') if re.match(r'\n?[A-Z]', line)]
        if flagged:
            raise Failed('SYM I flagged %r' % flagged[:3])
        listed = {int(a, 16): int(w, 16) for a, w in re.findall(r'\r +([0-9A-F]{4}) +([0-9A-F]{4})', listing)}

        b_origin, b_words = words(binary)
        want = {b_origin + i: w for i, w in enumerate(b_words)}
        last = max(want)
        if sorted(listed) != [a for a in sorted(want) if a != last]:
            raise Failed('the listing has words %s, the binary tape %04X-%04X'
                         % (', '.join('%04X' % a for a in sorted(listed)[:4]) + '...', min(want), last))
        wrong = [a for a in listed if listed[a] != want[a]]
        if wrong:
            raise Failed('the listing has %d words other than the binary tape\'s, the first %04X: %04X, not %04X'
                         % (len(wrong), wrong[0], listed[wrong[0]], want[wrong[0]]))

        frames = punched(emu, workdir)
        if words(frames) != (b_origin, b_words):
            raise Failed('the punched tape is not the binary tape\'s program')
        if records(frames) != records(binary):
            raise Failed('the punched tape\'s records are not the binary tape\'s: %d frames, not %d'
                         % (len(records(frames)), len(records(binary))))

        # and asm703 --sym1, given the same cards, punches the same tape
        cards = os.path.join(workdir, 'source.sym')
        with open(cards, 'w') as f:
            f.write('\n'.join(tape703.read_source(source)) + '\n')
        ours = os.path.join(workdir, 'asm703.tape')
        dialect = [] if CONTROL == 'nop' else ['--sym1']
        r = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'asm703.py')] + dialect + [cards,
                            '-a', ours], capture_output=True, text=True)
        if r.returncode:
            raise Failed('asm703 --sym1 does not assemble the source: %s' % (r.stdout + r.stderr).strip())
        with open(ours, 'rb') as f:
            if records(f.read()) != records(frames):
                raise Failed('asm703 punches another tape than SYM I does')
        return ('PTIOS assembled, %d words listed and %d frames punched as on its binary tape and by asm703 --sym1'
                % (len(listed), len(records(frames))))


def printout(text):
    """TYPED's or PSEUDO's lines: (address, word, whether it is starred)."""
    out = []
    for line in text.split('\n'):
        addr, _, items = line.partition(':')
        for i, item in enumerate(items.split()):
            out.append((int(addr, 16) + i, int(item.strip('*'), 16), item[0] == '*'))
    return out


def sample_words():
    """The sample program: address to word, the document's errata mended."""
    return {addr: ERRATA.get(addr, word) for addr, word, _ in printout(PSEUDO)}


def manual(workdir, log):
    cards = SAMPLE.splitlines()
    if CONTROL == 'manual':
        cards[cards.index('RBUF     RES   10')] = 'RBUF     RES   11'
    with sym1(workdir, log) as session:
        for text in ('CK', 'CJ'):
            session.directive(text)
        session.assemble('SA', cards)
        lines = re.findall(r'\r([ *]) ([0-9A-F]{4})  ([0-9A-F]{4})(?:  ([^\n]*))?\n', session.printed())
        have = [(int(addr, 16), int(word, 16), star == '*', label.strip()) for star, addr, word, label in lines]
        want = [line + ('',) for line in printout(TYPED)]
        want += [(addr, word, False, LABELS.get(addr, '')) for addr, word in sorted(sample_words().items())]
        for n, (a, b) in enumerate(zip(have, want)):
            if a != b:
                raise Failed('line %d of the sample program\'s listing is %04X %04X %s%s, not %04X %04X %s%s'
                             % (n + 1, *a[:2], '*' * a[2], a[3], *b[:2], '*' * b[2], b[3]))
        if len(have) != len(want):
            raise Failed('the sample program\'s listing has %d lines, not %d' % (len(have), len(want)))
        origin, image = words(punched(session.emu, workdir))
        # the check word is behind the program
        if origin != 0x800 or dict(enumerate(image[:-1], origin)) != sample_words():
            raise Failed('the sample program\'s tape is not its listing')
        return 'the I/O Monitor document\'s sample program, %d lines listed as printed' % len(want)


def relocatable(workdir, log):
    decks = {'sample': [card for card in SAMPLE.splitlines() if ' ORIG ' not in card],
             'main': MAIN.splitlines(), 'part': PART.splitlines()}
    if CONTROL == 'entry':
        decks['part'].remove('         NTRY  TOTL')
    tapes = {}
    with sym1(workdir, log) as session:
        for text in ('CH', 'CJ'):
            session.directive(text)
        for name, cards in decks.items():
            path = os.path.join(workdir, name + '.sym')
            with open(path, 'wb') as f:
                for card in cards:
                    f.write(bytes(4) + b'\x8a' + bytes(ord(c) | 0x80 for c in card) + b'\x8d')
            session.emu.tape(0, path)
            session.assemble('S ')
            tapes[name] = punched(session.emu, workdir, name)
    if CONTROL == 'short':
        tapes['main'] = tapes['main'][:tapes['main'].rindex(b'\x8a\x00')] + b'\x87'

    def placed(name, base):
        """What the host's loader makes of a tape: core, and the names."""
        names = {}
        try:
            core, entry, _, _ = reload703.load(reload703.unframe(tapes[name]), [base], names=names)
        except reload703.LoadError as e:
            raise Failed('%s\'s tape: %s' % (name, e)) from None
        return core, dict(names['entries']), dict(names['externals']), entry

    base = xray_test.BASE
    core, _, externals, _ = placed('sample', base)
    if core != sample_words() or externals:
        raise Failed('the relocatable sample program is not the absolute one at %X' % base)
    main, _, wanted, entry = placed('main', base)
    part, entries, _, _ = placed('part', base + len(main))
    if entry != base or list(wanted) != ['TOTL']:
        raise Failed('MAIN starts at %X and wants %r' % (entry, wanted))

    total = COUNT * (COUNT + 1) // 2
    with xray_test.xray(workdir, log) as x:
        xray_test.load_loader(x)
        x.load('IL', xray_test.RLOAD, 'sample.tape', tapes['sample'] + b'\x87')
        xray_test.compare('the sample program', dict(enumerate(x.core(base, len(core)), base)), core)
        record = list(range(0x1234, 0x1234 + 0x1111 * 10, 0x1111))
        x.directive('T %X' % base, xray_test.READING)
        x.tape('record.tape', b'\x8a\0\x14' + b''.join(w.to_bytes(2, 'big') for w in record) + b'\x8d' + bytes(8))
        x.until(xray_test.PROMPT, 'the sample program')
        x.tape('none', b'')
        xray_test.expect('the sample program', x.printed().split('\r\n', 1)[1], ['DONE'])
        if x.core(xray_test.RBUF, 10) != record:
            raise Failed('the sample program read %r' % x.core(xray_test.RBUF, 10))

        x.load('IL', xray_test.RLOAD, 'main.tape', tapes['main'] + b'\x87')
        x.load('CL', xray_test.LLOAD, 'part.tape', tapes['part'] + b'\x87')
        xray_test.expect('ET', x.run_directive('ET'), ['TOTL  %04X' % entries.get('TOTL', base + len(main))])
        xray_test.expect('T', x.run_directive('T '), [])
        answer = x.core(base + len(main) - 1, 1)[0]
        if answer != total:
            raise Failed('the linked modules came to %d, not %d' % (answer, total))
    return ('%d relocatable modules on tape, loaded and linked by the 1968 loader, %d added up'
            % (len(tapes), answer))


def main():
    if not os.access(EMU_BIN, os.X_OK):
        print('error: emulator binary not found at %s' % EMU_BIN, file=sys.stderr)
        print('build first with: cargo build', file=sys.stderr)
        return 1
    if CONTROL and CONTROL not in CONTROLS:
        print('error: SYM_CONTROL is one of %s' % ', '.join(CONTROLS), file=sys.stderr)
        return 1
    missing = [name for name in (SYM, SOURCE, BINARY) if not os.path.isfile(os.path.join(TAPE_DIR, name))]
    if missing:
        print('FAIL: ray703 sym test: no %s in %s' % (', '.join(missing), TAPE_DIR), file=sys.stderr)
        print('fetch them with: tools/fetch-roms.py', file=sys.stderr)
        return 1

    # The emulator runs in a directory of its own: from the root the 703
    # would mount whatever platters are in disks/, write-through.
    workdir = tempfile.mkdtemp(prefix='ray703-sym-')

    def one(session):
        """A session's outcome: what it did, or how it failed, and its log."""
        own = os.path.join(workdir, session.__name__)
        os.mkdir(own)
        with open(own + '.log', 'w+b') as log:
            try:
                done, failure = session(own, log), None
            except Exception as e:
                log.write(('\n--- failure ---\n' + traceback.format_exc()).encode())
                done, failure = None, str(e) if isinstance(e, (Failed, xray_test.Failed)) else repr(e)
            log.seek(0)
            return done, failure, ('=== %s ===\n' % session.__name__).encode() + log.read()

    try:
        os.chdir(workdir)
        with concurrent.futures.ThreadPoolExecutor() as pool:
            outcomes = list(pool.map(one, (ptios, manual, relocatable)))
    finally:
        os.chdir(HERE)
        shutil.rmtree(workdir, ignore_errors=True)
    with open(LOG_FILE, 'wb') as log:
        log.write(b'\n'.join(text for _, _, text in outcomes))
    failures = [failure for _, failure, _ in outcomes if failure is not None]
    for failure in failures:
        print('FAIL: ray703 sym test: %s (see %s)' % (failure, LOG_FILE), file=sys.stderr)
    if failures:
        return 1
    print('PASS: ray703 sym test: %s (%s)' % ('; '.join(done for done, _, _ in outcomes), EMU_BIN))
    return 0


if __name__ == '__main__':
    sys.exit(main())
