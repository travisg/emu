# Bringing X-RAY EXEC into the emulator — state of play

Transcribing DN 390779, *X-RAY EXEC - BASIC*, February 1968, from the scans in
`~/dropbox/tech_docs/computers/ray703/70x/` so the 703 emulator can run it.

## Why this listing

It is a whole system, not just the debugger: the I/O Monitor (DN 391476) and
the teletype driver (DN 392292) are built into the same assembly. And it is
assembled for **4096 words of core, one interrupt channel, a teletype on
level 0, and no other device at all** — which is exactly the machine
`src/system/ray703.rs` implements. Nothing else needs transcribing to run it.

X-RAY is entered at word `X'40'`. Its code runs from about `018` to about
`3F0`.

## Where things are

| what | where |
|---|---|
| the scans | `~/dropbox/tech_docs/computers/ray703/70x/390779_XRAY_ExecBasic_Feb1968.pdf` |
| ISA transcription | `~/dropbox/.../ray703/Raytheon703refMan_isa.txt` |
| the master transcript | `test/703/listings/390779_XRAY_listing.txt` (canonical; a copy sits beside the PDF) |
| survey notes | `~/dropbox/.../70x/390779_XRAY_TRANSCRIPTION_NOTES.md` |
| per-page working files | a scratch directory, one `page-NNN.txt` per listing page |

**Only two things here are durable: the master transcript and the PDF.**
Everything else is regenerable and lives under a scratch path that will not
survive the session that made it. Nothing is lost when it goes:

```bash
../../tools/split-transcript.sh <master.txt> <pagedir>       # working files back from the master
../../tools/sync-transcript.sh <pagedir> <header.txt> <master.txt> 54   # and forward again
../../tools/scanstrip.sh extract <pdf> 29 83 <scratchdir>    # listing page N -> pg-(N-1).png
```

The split/sync pair round-trips exactly — verified by rebuilding the page files
from the master and diffing, and by rebuilding the same core image from them.
The per-page split exists only so several transcribing agents can each own one
file without fighting over a single one.

## The tools

- **`scanstrip.sh`** — cuts a page into readable bands. The listings are
  landscape on portrait sheets at 600 dpi; whole-page views look like mush,
  but rotated and cut into fifteen-line bands they are sharp.
- **`TRANSCRIBING.md`** — the brief handed to each transcribing agent. It has
  accumulated everything earlier agents had to discover the hard way, and is
  the first thing to read before transcribing any of these listings.
- **`xraylist.py`** — takes the transcript apart into source (`--asm`), object
  code (`--obj`), or a runnable core image (`--core`), and checks it
  (`--check`, `--fix-references`).
- **`asm703.py`** — now speaks enough SYM II to reassemble the result;
  `--map` emits the same `addr word` shape as `--obj` for diffing.
- **`split-transcript.sh` / `sync-transcript.sh`** — the two directions between
  the master transcript and the per-page working files.

## Progress

**All 54 scanned pages transcribed.** Listing page 1 was not scanned — the
sheet in its place is the Appendix A divider — so card 1 is lost; cards 2
onward are intact.

The listing is in two parts. Cards run to **1862**, ending part-way down page
50; everything after that is the assembler's **cross reference**, one row per
symbol giving its value and every address that references it, running to page
55 and printed under a page title that still says `SYMBOL TABLE`. The trailer
on page 55 reads `NO ERRORS` over `CARDS SYMBOLS LITR STACK` = `1862 278 561
0 6`, which confirms both the card count the chain reaches and the 278 symbols
independently.

## How this is being verified

Four independent checks, because hand transcription of 1968 microfilm is
exactly as error-prone as it sounds:

1. **Fields recompose.** The printer emitted every assembled word twice, once
   whole and once split into opcode / index / address. A misread nibble
   usually fails to recompose.
2. **Cards run unbroken.** 1..1862, no gaps, no repeats.
3. **Each card assembles to what was printed.** `xraylist.py` assembles every
   card in isolation and compares. This is what catches generics, where the
   check column merely repeats the word and a consistent misreading sails
   through both copies.
4. **Address fields match their symbols.** `LDX M.TFA` printed as `9083`
   recomposes perfectly from `9 0 083`; only knowing that M.TFA sits at `0B3`
   reveals it. `--fix-references` repairs these, but only where the symbol's
   value is corroborated by its defining card *and* a reference that already
   agrees — otherwise one misread definition would propagate outwards.

## It assembles, and every word matches

    python3 ../../tools/xraylist.py listings/390779_XRAY_listing.txt --verify
    890 of 890 printed words compared, 0 mismatches
    278 symbols and 778 references compared with the cross reference, 0 symbols disagree

The first line is the source cards put through `asm703.py` and compared with
the object column. The second is the cross reference, a third authority: 278 is
the count in the listing's own trailer. It is the only check that sees a name
misread for another of the same value (`M.DF` and `M.TFA` are both `0B3`), or
any name on a card that makes no word, and it reads the table's transcription
against the cards' at the same time. `xraylist.py`'s `references` says what
SYM II counts as a reference; the rules were read off the two tables:

- **An `EQU` refers to its own label**, at the location counter, as well as to
  the names in its operand. A label on a word does not.
- **A conditional's guard refers to what it names** even when the body is
  skipped, at the next word to be made; a skipped card refers to nothing.
- **An inline argument is referred to from its own word**, not from the `JSX`.
- **`NTRY` refers to nothing.** It marks the symbol an entry, which the table
  prints as `DEF` in front of the row: `DUMP` is the one X-RAY has.

One thing about SYM II came out of the assembly itself: **an inline argument
left empty is a zero word.** Card 1780 is `JSX DOIO,FIOT,,S.ARG+1`, the listing
has `0000` at `367`, and card 1776 stores the buffer address there (`S.PD+2`)
before the call is reached.

Three readings that only the cross reference settles, each a stroke the
printer dropped. Card 741 looks like `ISHARF` and is `ISHARE`, whose row lists
`131`, where that card stands. Cards 793 and 860 look like `DNWR` and are
`DNWB`. Card 1849's last argument looks like `HINT` and is `BINT`, at `3AC`.

## It runs

X-RAY loads and executes. The assembler is not on the path to that: every card
that generated a word printed its own absolute address beside it, so the
listing already *is* a core image, and `xraylist.py --core` writes one
directly. That sidesteps every open SYM II question at once — the undocumented
directives, the forward EQUs, the card whose hex constant lost its closing
quote, the unscanned first card — none of which can affect a word whose
address and contents were both printed.

```bash
python3 ../../tools/xraylist.py <pagedir> --core /tmp/xray.bin
./target/debug/emu -s ray703 -r /tmp/xray.bin -l 3000000 -t /tmp/xray.trace
```

891 words at `018`–`3B9` (four gaps, all `RES` buffers, the largest the 28
words of `S.BUFF` at `335`). The first instructions are exactly right:

```
PC=0000  JMP 040          the entry stub, in level 0's saved-PC slot
PC=0040  SMB XRAY
PC=0266  JSX OPEN,...     card 1567
PC=0065  OPEN             IX=0267 return link, ST=0080 global forced by JSX
```

Three million instructions, 195 distinct words executed, no `HLT` and no
`BadOpcode` — either would have exited early. That is worth more as evidence
about the transcription than any static check: 890 hand-read words held
together as a program across subroutine linkage, indexed returns and
global-mode switching without once wandering into garbage.

The machinery around it is all present and self-initialising: card 517
(`STW 1`, inside `OPEN`) writes level 0's linkage word, and cards 1262–1264
build an `ENB` at run time and stuff it into `1DD`, so nothing external has to
set the interrupt system up. Nothing in the listing writes words 0–3
statically, which is why the entry stub at word 0 is safe.

## It answers

Three emulator fixes later — none of them transcription work, all of them
things only booting the executive could have found — X-RAY takes commands:

```
$ ./target/debug/emu -s ray703 -r /tmp/xray.bin
<line feed>D 0300,0310<return>

0300  7B4F  8332  7B50  803E  7B51  82FC  A242  72FC
0308  0403  12FA  2083  8321  201C  8321  832B  B248
0310  0810  1317  732B  832A  A248  732A  12F4  92E7
```

byte-for-byte as those words stand in the image, in the format and to the
inclusive end address the document's own worked example uses.

**The command syntax is documented, and not in the part of the PDF that was
transcribed.** The transcript covers Appendix A, the assembly listing; the
thirty pages of front matter ahead of it are the user documentation, and they
give each directive's input format. `DUMP` is `D NNNN,XXXX` — a *comma*
between the addresses, both inclusive, output on the system logical list unit
as an address `A` followed by the contents of `A` through `A+7`, and "a
complete line is always output". Reading it first would have saved an
afternoon: `D 40 50`, with a space, parses as something else entirely and
prints one unexplained line. `README.md` has the directives from those pages, and
`390779_XRAY_frontmatter_notes.md`, beside the PDF, is a digest of them all.

A dump of any length takes real time to appear, because every character of it
crosses the DIO channel on its own interrupt. Wait for the last line rather
than sleeping — closing stdin early truncates the output and looks exactly
like a dropped record.

The three, in the order the trace found them:

1. **The teletype had no output completion interrupt.** X-RAY parked in `STAT`,
   the I/O monitor's wait-for-completion loop at `01C`, spinning on the FIOT
   busy bit (`SIGB`, `X'8000'`) that only a completion clears. A `DOT dev,E`
   now raises the device's interrupt when the character has been printed, which
   is the entire output protocol on this machine: the setup routine hands the
   printer one character and returns to "WAIT FOR IRS", and every character
   after it is written from inside the service routine.
2. **A collecting DIN starts the read.** With that fixed, X-RAY opened the
   console, executed `DIN 14,15`, and waited forever for a keystroke the
   teletype had never been told to listen for. There is no arming DOT anywhere
   on its read path — the collecting DIN, built into `NSPEC` and executed under
   the comment "SELECT THE DEVICE" (card 701), is the whole of it. Note also
   that the collect code is the read code with bit 2 set, not a constant `D`:
   the driver derives it by exclusive-oring `X84` (`X'8004'`, card 1521), so a
   keyboard read opened with function B collects with **F**.
3. **Raw mode never cleared `ICRNL`.** So a Return reached the guest as a line
   feed. X-RAY's record format opens on a line feed and closes on a carriage
   return, so it saw an endless run of openings and never completed a record.
   The 703 teletype had been folding line feed back into carriage return, which
   cancelled this out for a guest that only wanted one of them; both are gone.

The interactive session is a Model 33 session, so it is typed like one: the
LINE FEED key opens the record and RETURN closes it. The echo comes from the
device, not from X-RAY — function B is the keyboard, which "the keyboard light
lights, and characters read are printed".

## What is known to be left

- ~~**`NOP`.**~~ Resolved, from another document. It appears on page 31 (cards
  1235, 1237) and is not in appendix B, and both uses sit in untaken
  conditional code with no object printed — so X-RAY alone could never settle
  it. The relocating loader (DN 390682) uses it on its page 15 card 1074 *with
  object code*: **`NOP` is `0900`**, which is `SRA 0`, a shift by zero. Still
  irrelevant to this build, and the first thing a second listing paid for.
- ~~**Character literals.**~~ Done. SYM II stores them with the 703's high bit
  set, and `asm703.py` now reproduces card 363 (`DATA 'XR','AY'` → `D8D2 C1D9`)
  exactly. The one-character case has no example in the listing; it is packed
  right-justified, because `LLB`'s literal is only eight bits wide and a
  blank-filled left justification could not be loaded by it at all.
- ~~**Forward references in `EQU`.**~~ Done, and the listing does need it:
  card 298 is `MAXP EQU ENDP-PEAT+12` and neither operand is defined until
  much further down the deck. `asm703.py` now defers an EQU it cannot evaluate
  and sweeps the leftovers to a fixpoint.
- ~~**The tail of the listing is a cross reference.**~~ Fixed, along with the
  `*` comment cards and the END card's asterisk field. All four extractor
  bugs listed here are fixed; the last of them is the next bullet. Note the
  cross-reference fix was load-bearing in a way nobody noticed — X-RAY's core
  image had nine words of cross-reference data written over real code at 267,
  268, 270, 280, 354, 356, 357, 359 and 366. The program never executed them,
  so nothing ever went wrong.

  Original note: **the tail of the listing is a cross reference, not listing
  cards.** The code
  ends at card 1862 on page 50; from there the pages print `X-REF` rows —
  name, value, and the addresses referencing it — under a page title that
  still says `SYMBOL TABLE`. `xraylist.py`'s `LINE` regex reads an all-digit
  X-REF *value* as a card number, so `--check` invents duplicate cards and
  address-goes-backwards errors on those pages. Values holding a hex letter
  are unaffected, which is why this stayed hidden. Skip everything after the
  `X-REF` line, or require a card number to follow an address/object field.
  Card 1862 itself prints `0 3B9 0*******930` with no source text, and the
  asterisks block the address match, so it falls out of the chain too. (Both
  fixed.)
- ~~**A four-digit card number is also valid hex**~~ Fixed. Original note:
  **A four-digit card number is also valid hex**, and `xraylist.py`'s `LINE`
  regex will take it for the object word when what follows can pass as a
  fields split. Card 1619, `ADD AP`, reports as missing for exactly that
  reason: `1619` becomes the object and `ADD   A` satisfies the generic
  alternative. No amount of faithful spacing avoids it — the regex has to
  anchor on the address/object columns rather than pattern-match them.

  The fix is a fallback re-test rather than column anchoring: a line with no
  ADDR column and no card number the regex found is re-read as a card when
  its leading decimal run stands alone and the text after it carries a letter
  outside A-F — source text, not object data; a run of pure hex columns is
  not one. Both cards parse as the cards they are; neither generated code,
  so the core image is unaffected.
- ~~**`*` is a comment-card marker too**~~ Fixed. Original note:
  **`*` is a comment-card marker too**, not just `'`. The two are distinct
  glyphs on the page — `'` is a tall high tick, `*` a lobed star at mid-height
  — and both appear, sometimes on adjacent cards. `xraylist.py`'s `split_card`
  reads a leading `*` as a *label*, so those cards extract as nonsense source
  (`*  THIS  IS ...`). Pages 28, 36, 40 and 47 have them so far. Extractor fix,
  not a transcription error: the pages are right.
- **The strip crop loses the far right margin.** `scanstrip.sh` cuts at
  x=5060; comments on cards 1747 and 1825 run to x≈5300 (an author and a date,
  `J.R. NELSON  9/8/67`). Widen `W` and `OUT_W` together so the downsample
  ratio — and with it the legibility — stays where it is, then re-read the
  right edge of the pages already done. Nothing load-bearing is out there, but
  attributions are worth having.
- **Some of the untaken cards have been run.** With `NPCH` and `NPTR` set to
  `YES`, and `PTRI` and `PCHI` defined, the deck assembles to 1,021 words with
  the shared-level service loop and the two devices in the table, and
  `make -C test ray703-punch-test` runs it. Two cards were settled by the film
  and the sense for that: 949's label is `SETIRT`, as card 1280 has it (the
  page prints other `T`s as `I`, `M.TDOT` on 933 among them), and 1544's
  function is a `2` without its foot, the punch's motor on, as 1784's `3` is
  off. The disk, tape, card and printer cards are still only read.
- **Card 325 is punched without a closing quote**, `SYR0 EQU X'80`. The
  transcript has it as printed and nothing repairs it: the card is inside an
  untaken conditional, so no assembler, this one or Raytheon's, ever reads its
  operand. A build with a card punch (`NCPC>0`) would have to.
- ~~**Output-completion interrupts.**~~ Done, along with the two other
  emulator-side gaps booting it exposed. See "It answers" above.
- **What of the executive has run.** `make -C test ray703-xray-test` drives
  every directive against the front matter. Its command session executes 590 of
  the 692 instructions the listing prints, and the loader session beside it
  more. What is left is mostly the I/O monitor's: `WEOF` (`1F3`), the end
  action and the DMA completion (`1F7`-`21D`), the dummy unit and the error
  return from `STAT` (`027`-`02B`). A wrong word there is still a wrong word.

## The cards no automated check can reach

A literal hex constant is the one place where the source operand and the object
word are the same reading, so neither the listing's own redundancy nor a future
re-assembly can catch an `8` read as a `B`. Enumerating them is cheap — there
are **fifteen** in X-RAY — and most are already corroborated from outside the
film:

| cards | reading | corroborated by |
|---|---|---|
| 689, 691, 804, 807, 838, 938 | `X'8A'`, `X'87'`, `X'8D'` | the driver's record format names these outright: L/F is 8A, BELL 87, C/R 8D |
| 1520, 1521, 1522 | `X'8000'`, `X'8004'`, `X'8100'` | the DOT/DIN construction arithmetic: `03E9 ^ 8100 = 82E9`, `^ 8004 = 02ED`, and `SIGB` is the sign bit throughout |
| 398 | `X'B0'` | settled earlier at native resolution; `B0` is `'0'` with the high bit, which is what a hex output routine needs |
| 1510 | `X'B'` | `N8 DATA 8` prints two rows above it in the same column |
| 1583 | `X'BFBF'` | `BF` is `?` with the high bit, so `QMES` is the **`??`** the documentation says X-RAY types at an illegal directive |

That leaves **three** resting on the film alone: card 496 (`X'000B'`), card
1515 (`X'800'`, in a run of `X'204'`, `X'300'`, `X'30E'`, `X'400'`) and card
1755 (`X'87FF'`, where `87` is BELL). Each is strongly implied by its
neighbours; none has been read against a certified glyph.

## Readings still open

Neither can affect the running image: the first is in code that was not
assembled, and the second is a comment.

- **`SIGR`, page 30 cards 1193 and 1207.** Flagged in the file. The glyph reads
  `R` and matches a certain `R` on the same line, but the only symbol in the
  whole assembly is `SIGB`, and these sit in untaken conditional code where the
  assembler never resolved them — so no authority outside the glyph exists.
  Probably `SIGB` under the dropout described below.
- **`S.LLIB` / `S.LLIR`, card 1565.** Appears only inside a comment card, so it
  is not a symbol and the cross reference cannot settle it.

And one caution about method, learned the expensive way: **neither the code
pages nor the cross reference is systematically right.** `RTIK` and the `XB0`
constant were settled *by* the cross reference against the code pages;
`M.TIRR` was settled by the code page against the cross reference. Each is an
independent witness, not an authority.

## Recurring failure mode, worth knowing before touching this again

Almost every error found so far has been **8 read as B**, in both directions,
by every agent including me. `UNM` (`00B0`) was read as `0080` on five cards;
`M.TFA` (`0B3`) as `083` on nine. On one card the `B`'s left stem had dropped
out of the print entirely and looked like a `9`, which produced a confident
report of a "genuine print discrepancy" in the original.

When two readings conflict, the answer is the film at high magnification, not
the more confident of the two reports.

**`B` read as `R` is the second failure mode, and it has a cause.** This drum
printer drops the bottom bar of a `B`, and what is left reads convincingly as
a clean `R`. `XB` at `024A` was read as `XR` and only the cross reference
caught it. So a `B`/`R` call must be made against a *dropout* `B` elsewhere on
the same page, never against a well-printed one — the well-printed one is not
the glyph you are looking at.

**And the dropout is intermittent, which defeats glyph metrics entirely.**
`SIGB` is the worked example, and it is worth reading before trusting any
measurement of this print. Card 906 prints a glyph indistinguishable from the
`R` in the `ORI` beside it on the same line; card 1197, on another page,
prints a clean two-bowl `B`. Two agents and I all read 906 as `SIGR`. It is
`SIGB`: the cross reference holds exactly one `SIG` row, `SIGB` at `254`,
whose reference list includes `1B2` — card 906's own address — and the
assembly trailer says `NO ERRORS`, so an undefined `SIGR` is impossible.
The same drum printed both a clean `B` and a dropout `B` within a few pages.
Any rule of the form "B has two counters and is 50px tall, R has one and is
43px" will therefore be right most of the time and silently wrong the rest,
which is worse than having no rule. Corroborate against the object code or
the cross reference, or leave it flagged.

Cards 1193 and 1207 keep their `SIGR` reading with a `CHECK` note: they sit
in untaken conditional code, so the assembler never resolved them and no
authority outside the glyph exists. They are very probably `SIGB` too.

**Letter `O` and digit `0` are distinguishable, by width.** Two agents
reported them identical and two measured them apart; the measurements win, and
they agree with each other. The cross reference happens to print the decisive
pair on one page — `NO` and `N0` are both symbols on page 53 — and measured at
native resolution the letter is **36 px** wide against the digit's **29 px**,
a 24% difference that survives ordinary inking variation. Independent
corroboration: `NDSK0`, `MAG0`, `PCH0`, `PTR0` and `S.LDWI0` all read as digits
on width and all are confirmed by the code pages (page 7 defines `NDSK0 EQU 1`).

Height does not discriminate and neither does the counter shape by eye, which
is how the "identical" reading arose. Measure the bounding box. `ARH0` is not one of these: the `H` is
unambiguous, two stems and a crossbar, and that settles the old ARH/ARM
dispute for good.

The cross reference is a better authority than a plain symbol table would have
been, because each row carries the addresses that reference the symbol — so it
checks the *uses* as well as the definition, which is exactly the case
`--fix-references` cannot see.
