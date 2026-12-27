; vim: ts=8:sw=8:expandtab:
;
; BASIC with floating point for the Raytheon 703 -- the standalone machine.
;
; This is the wrapper of the deck that builds fbasic.bin.  The deck is five
; files: this one, which says what the machine is and lays out the
; workspace; btty.asm, the console teletype's driver; mlib.asm, Raytheon's
; floating point arithmetic; fpbas.asm, what BASIC needs around that, the
; reading and printing of numbers chiefly; and bcore.asm, the interpreter,
; which is Tiny BASIC's with FLOAT set.  basic.asm is the wrapper of the
; same machine with integers.
;
; Build with `make -C test ray703-fbasic`; run with
; `./target/debug/emu -s ray703 -r roms/703/fbasic.bin`.
;
; Memory map (everything byte-addressed below word X'4000', so byte pointers
; stay positive under this machine's signed-only compares):
;
;   0000-003F  interrupt blocks (level 0 in use)
;   0040-07FF  the driver and the interpreter, in word page 0
;   0800-0FFF  the arithmetic, in word page 1; it has to begin the page
;   2000-3BFF  workspace, all of it EQU-defined so the image stays small

REXGLUE         EQU     0               ; BYE halts the machine
FLOAT           EQU     1               ; numbers are floating point
B.ENTRY         EQU     START           ; where the program starts
M.PAGE          EQU     X'800'          ; where mlib.asm goes,
M.BASE          EQU     X'800'          ; and the page that is in
M.MOD           EQU     0               ; which is not a module
M.HARD          EQU     1               ; the machine can multiply and divide

; ------------------------------------------------------------- workspace
W.LBUF          EQU     X'2000'         ; input line buffer, 40 words
W.LBUFSZ        EQU     79              ; typed bytes; byte 80 holds the CR
W.VARS          EQU     X'2040'         ; A-Z, 26 numbers of three words
W.ESTK          EQU     X'2090'         ; expression operand stack, 16 numbers
W.OSTK          EQU     X'20C0'         ; expression operator stack, 16 words
W.GSTK          EQU     X'20D0'         ; GOSUB stack, 8 one-word frames
W.FSTK          EQU     X'20E0'         ; FOR stack, 8 eight-word frames
W.NBUF          EQU     X'2120'         ; number-print digit scratch, 5 words
W.HEAP          EQU     X'2130'         ; program line heap...
W.HEAPTOP       EQU     X'3000'         ; ...up to here
W.ARRAY         EQU     X'3000'         ; @(0..1023), three words each
W.ARRN          EQU     1024
