#!/usr/bin/env python3
# vim: ts=4:sw=4:expandtab:
#
# Copyright (c) 2026 Travis Geiselbrecht
#
# Use of this source code is governed by a MIT-style
# license that can be found in the LICENSE file or at
# https://opensource.org/licenses/MIT
"""Source for ASM to read under REX: a .asm file less its comments, its empty
cards and the blanks that only line things up. The 703 reads a file a
character at a time, and once a pass, so what an assembly takes is mostly how
long its files are.

    squeeze.py rexlib.asm build/lib.as
"""

import sys


def squeeze(line):
    """The card, or nothing if it was only a comment. A `;` inside double
    quotes is text and blanks inside either kind are kept, by the rules
    asm703.py reads a card by."""
    if line[:1] in ("'", '*'):
        return ''
    out, quote, string = [], '', False
    for i, c in enumerate(line):
        if c == '"':
            string = not string
        if c == ';' and not string:
            break
        if quote:
            if c == quote and line[i - 1] != '\\':
                quote = ''
        elif c in '\'"':
            quote = c
        elif c in ' \t':
            if out and out[-1] == ' ':
                continue
            c = ' '
        out.append(c)
    return ''.join(out).rstrip()


def main():
    if len(sys.argv) != 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    with open(sys.argv[1], encoding='ascii') as f:
        cards = [squeeze(line.rstrip('\n')) for line in f]
    with open(sys.argv[2], 'w', encoding='ascii') as f:
        f.writelines(card + '\n' for card in cards if card)
    return 0


if __name__ == '__main__':
    sys.exit(main())
