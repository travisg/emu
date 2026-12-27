; vim: ts=8:sw=8:expandtab:
;
; Tiny BASIC under REX: the wrapper of basic.obj, a relocatable module the
; shell's RUN BASIC loads off the disc and hands the console to.
;
; The deck is rexapi.asm, this file, brtask.asm, which is the interpreter's
; way to the executive, and ../test/703/bcore.asm, the interpreter.
; fbrex.asm is the wrapper of the same with floating point.
;
; The workspace, as offsets into the block.  Everything byte-addressed --
; the line buffer and the heap -- must land below word X'4000' so byte
; pointers stay positive under this machine's signed-only compares, which
; the pool's own ceiling sees to.
REXGLUE         EQU     1               ; BYE hands the console back
FLOAT           EQU     0               ; numbers are integers
B.ENTRY         EQU     BASENT          ; the module's entry, for END

W.LBUF          EQU     0               ; input line buffer, 41 words
W.LBUFSZ        EQU     79              ; typed bytes; byte 80 holds the CR
W.VARS          EQU     41              ; A-Z, 26 words
W.ESTK          EQU     67              ; expression operand stack, 16 words
W.OSTK          EQU     83              ; expression operator stack, 16 words
W.GSTK          EQU     99              ; GOSUB stack, 8 one-word frames
W.FSTK          EQU     107             ; FOR stack, 8 four-word frames
W.NBUF          EQU     139             ; number-print digit scratch, 5 words
W.ARRAY         EQU     144             ; @(0..1023)
W.ARRN          EQU     1024            ; as many
W.HEAP          EQU     1168            ; program line heap...
W.HEAPSZ        EQU     1024            ; ...this big
W.HEAPTOP       EQU     W.HEAP+W.HEAPSZ
W.SIZE          EQU     W.HEAPTOP       ; the block

