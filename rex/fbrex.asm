; vim: ts=8:sw=8:expandtab:
;
; BASIC with floating point under REX: the wrapper of fbasic.obj, a module
; of two segments that the shell's RUN FBASIC loads.
;
; The deck is rexapi.asm, rexmac.asm, this file, the arithmetic, mlib.asm
; and fpbas.asm of ../test/703, which is the first segment and all but fills
; its page; then the second, brtask.asm, which is the interpreter's way to
; the executive, and ../test/703/bcore.asm, the interpreter with FLOAT set.
; brex.asm is the wrapper of the same with integers.
;
; The workspace, as offsets into the block brtask.asm takes. It is sized so
; that two of these fit below word X'4000', where the pool gives a BASIC
; its core and where the line buffer and the heap have to be: hence an
; array of 256 and not 1024.
REXGLUE         EQU     1               ; BYE hands the console back
FLOAT           EQU     1               ; numbers are floating point
B.ENTRY         EQU     BASENT          ; the module's entry, for END
M.PAGE          EQU     $               ; the arithmetic is first,
M.BASE          EQU     0
M.MOD           EQU     1               ; and in a module
M.HARD          EQU     1               ; the machine can multiply and divide

W.LBUF          EQU     0               ; input line buffer, 41 words
W.LBUFSZ        EQU     79              ; typed bytes; byte 80 holds the CR
W.VARS          EQU     41              ; A-Z, 26 numbers of three words
W.ESTK          EQU     119             ; expression operand stack, 16 numbers
W.OSTK          EQU     167             ; expression operator stack, 16 words
W.GSTK          EQU     183             ; GOSUB stack, 8 one-word frames
W.FSTK          EQU     191             ; FOR stack, 8 eight-word frames
W.NBUF          EQU     255             ; number-print digit scratch, 5 words
W.ARRAY         EQU     260             ; @(0..255), three words each
W.ARRN          EQU     256             ; as many
W.HEAP          EQU     1028            ; program line heap...
W.HEAPSZ        EQU     1000            ; ...this big
W.HEAPTOP       EQU     W.HEAP+W.HEAPSZ
W.SIZE          EQU     W.HEAPTOP       ; the block
