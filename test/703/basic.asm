; vim: ts=8:sw=8:expandtab:
;
; Tiny BASIC for the Raytheon 703 -- the standalone machine.
;
; This is the wrapper of the deck that builds basic.bin: btty.asm, which
; follows it, is the console teletype's driver, and bcore.asm, after that,
; is the interpreter; this file says what the machine is and lays out the
; workspace.  bcore.asm's header lists what the core expects a wrapper to
; provide, and the program-wide ground rules.  fbasic.asm is the wrapper of
; the same machine with floating point.
;
; Build with `make -C test ray703-basic`; run with
; `./target/debug/emu -s ray703 -r roms/703/basic.bin`.
;
; Memory map (everything below word X'4000', so byte pointers stay positive
; under this machine's signed-only compares):
;
;   0000-003F  interrupt blocks (level 0 in use)
;   0040-....  the whole program, in word page 0: the driver, then the
;              core straight after it (B.CORE EQU $ at the end of
;              btty.asm is what places it).  One page is what lets the core
;              run with no page selection anywhere -- see its ground
;              rules -- and the assembler's page check fails the build
;              if the deck ever outgrows it.
;   2000-3FFF  workspace, all of it EQU-defined so the image stays small

REXGLUE         EQU     0               ; BYE halts the machine
FLOAT           EQU     0               ; numbers are sixteen-bit integers
B.ENTRY         EQU     START           ; where the program starts

; ------------------------------------------------------------- workspace
W.LBUF          EQU     X'2000'         ; input line buffer, 40 words
W.LBUFSZ        EQU     79              ; typed bytes; byte 80 holds the CR
W.VARS          EQU     X'2040'         ; A-Z, 26 words
W.ESTK          EQU     X'2060'         ; expression operand stack, 16 words
W.OSTK          EQU     X'2070'         ; expression operator stack, 16 words
W.GSTK          EQU     X'2080'         ; GOSUB stack, 8 one-word frames
W.FSTK          EQU     X'2090'         ; FOR stack, 8 four-word frames
W.NBUF          EQU     X'20B0'         ; number-print digit scratch, 5 words
W.HEAP          EQU     X'2100'         ; program line heap...
W.HEAPTOP       EQU     X'3000'         ; ...up to here
W.ARRAY         EQU     X'3000'         ; @(0..1023)
W.ARRN          EQU     1024
