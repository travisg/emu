; vim: ts=8:sw=8:expandtab:
;
; What a BASIC needs around Raytheon's floating point: the operations as the
; evaluator asks for them, with their errors; the functions; and numbers
; read and printed. It goes behind mlib.asm, in the same page, and bcore.asm
; calls it from another one, so every way in is a CALL or an SMB and a JSX.
;
; The accumulator is mlib's, MNT0 to MNT2. "The number at A" is the three
; words whose address is in ACR. An error leaves by the core's E.HOW, from
; however deep: the core keeps no stack that would have to be unwound.
;
; mlib reports no error, so what it would answer with a largest number or a 0
; is looked for here: a result with the exponent X'FF' has overflowed, and
; the arguments with no answer are refused in front of the call. A result
; too small to hold is 0, without a word.

; ------------------------------------------------- loads and stores
; V.LD: the accumulator is the number at A. A is its high word after, which
; is 0 or minus when the number is.
V.LD            SUBR
                STW     .A
                JSX     FLD
.A              DATA    0
                EXIT    V.LD

; V.ST: the number at A is the accumulator.
V.ST            SUBR
                STW     .A
                JSX     FST
.A              DATA    0
                EXIT    V.ST

; V.FLT: the accumulator is the integer in A.
V.FLT           SUBR
                STW     V.INT
                JSX     FLT
                DATA    V.INT
                EXIT    V.FLT

; V.CINT: A is the integer nearest the accumulator, a half going up. This is
; what a subscript or a line number is taken to be. HOW outside sixteen bits.
V.CINT          SUBR
                JSX     FAD
                DATA    V.HALF
                LDW     D143            ; places from the units to bit 15
                SUB     MNT0
                SAP
                JMP     V.HOW
                CMW     =15
                SLE
                LDW     =15             ; a fraction: 0, or -1 below 0
                ADD     V.SRA
                STW     .SHIFT
                LDW     MNT1
.SHIFT          SRA     0
                EXIT    V.CINT

; ------------------------------------------------- the operations
; V.OP: call the routine of mlib's whose address is in the word behind the
; call, its operand the number at A.
V.OP            STX     V.OPR
                STW     .A
                LDW     *0
                STW     V.RTN
                SNO                     ; mlib takes a carry from the
                NOP                     ; overflow, so it goes in clear
                LDX     V.RTN
                JSX     *0
.A              DATA    0
                JSX     V.OVF
                LDX     V.OPR
                JMP     *1

; V.OVF: HOW if the accumulator has overflowed.
V.OVF           SUBR
                LDW     MNT0
                CMW     D255
                SLS
                JMP     V.HOW
                EXIT    V.OVF

; V.CMP: compare the accumulator with the number at A, for the skips on a
; compare. The accumulator is lost.
V.CMP           SUBR
                STW     .A
                SNO
                NOP
                JSX     FSB
.A              DATA    0
                LDW     MNT1
                CMW     D0
                EXIT    V.CMP

V.HOW           SMB     E.HOW
                JMP     E.HOW

; V.POW: the accumulator to the power at A. A whole power below 256 is
; multiplied out, which keeps whole answers whole; any other is e to the
; logarithm times the power, and there has to be a logarithm.
V.POW           SUBR
                STW     .Y
                JSX     FST
                DATA    V.X
                LDW     .Y
                JSX     V.LD
                JSX     FST
                DATA    V.Y
                LDW     MNT0            ; under 256, and whole?
                CMW     =X'88'
                JGT     .LOG
                JSX     V.FLR
                JSX     FSB
                DATA    V.Y
                LDW     MNT1
                JNZ     .LOG
                LDW     =V.Y
                JSX     V.LD
                JSX     V.CINT
                STW     V.N
                SAP
                CMP
                STW     .COUNT
                LDW     =F.1
                JSX     V.LD
.BIT            LDW     .COUNT          ; the answer so far is in the
                SAO                     ; accumulator, X squared each time
                JMP     .HALVE
                JSX     FMP
                DATA    V.X
.HALVE          LDW     .COUNT
                SRL     1
                STW     .COUNT
                JZ      .WHOLE
                JSX     FST
                DATA    V.Z
                JSX     FLD
                DATA    V.X
                JSX     FMP
                DATA    V.X
                JSX     FST
                DATA    V.X
                JSX     FLD
                DATA    V.Z
                JMP     .BIT
.WHOLE          LDW     V.N             ; a power below 0 turns it over
                JPL     .DONE
                LDW     MNT0            ; one over too much is 0
                CMW     D255
                JLT     .OVER
                JSX     M.ZE
                JMP     .DONE
.OVER           LDW     MNT1
                JZ      V.HOW
                JSX     FST
                DATA    V.Z
                JSX     FLD
                DATA    F.1
                JSX     FDV
                DATA    V.Z
                JMP     .DONE
.LOG            LDW     V.X+1
                JMI     V.HOW
                JNZ     .LOG2
                LDW     V.Y+1           ; 0 to a power: 0, if it is above 0
                JMI     V.HOW
                JSX     M.ZE
                JMP     .DONE
.LOG2           JSX     MLOG
                DATA    V.X
                JSX     FMP
                DATA    V.Y
                JSX     FST
                DATA    V.X
                JSX     MEXP
                DATA    V.X
.DONE           JSX     V.OVF
                EXIT    V.POW
.Y              WORD    0
.COUNT          WORD    0

; ------------------------------------------------- the functions
; V.FN: the function whose number is in A, of the accumulator. The numbers
; are the order of the core's table of names.
V.FN            SUBR
                ADD     =.TABLE-1
                STW     V.RTN
                JSX     FST
                DATA    V.X
                SNO
                NOP
                LDX     V.RTN
                LDX     *0
                LDW     V.X+1           ; each begins with the high word in A
                JMP     *0
.TABLE          WORD    V.RND,V.ABS,V.INT1,V.SGN,V.SQR,V.SIN,V.COS
                WORD    V.TAN,V.ATN,V.EXP,V.LOG
V.FNOV          JSX     V.OVF
V.FNX           EXIT    V.FN

V.ABS           SAP
                JSX     D2C
                JMP     V.FNX
V.INT1          JSX     V.FLR
                JMP     V.FNX
V.SGN           JZ      .FLOAT
                SRA     15              ; 0 or -1
                SLL     1               ; 0 or -2
                ADD     D1
.FLOAT          JSX     V.FLT
                JMP     V.FNX
V.SQR           JMI     V.HOW
                JSX     MSQR
                DATA    V.X
                JMP     V.FNX
V.SIN           JSX     V.ANGLE
                JSX     MSIN
                DATA    V.X
                JMP     V.FNX
V.COS           JSX     V.ANGLE
                JSX     MCOS
                DATA    V.X
                JMP     V.FNX
V.TAN           JSX     V.ANGLE
                JSX     MCOS
                DATA    V.X
                LDW     MNT1
                JZ      V.HOW
                JSX     FST
                DATA    V.Y
                JSX     MSIN
                DATA    V.X
                JSX     FDV
                DATA    V.Y
                JMP     V.FNOV
V.ATN           JSX     MATN
                DATA    V.X
                JMP     V.FNX
V.EXP           JSX     MEXP
                DATA    V.X
                JMP     V.FNOV
V.LOG           JMI     V.HOW
                JZ      V.HOW
                JSX     MLOG
                DATA    V.X
                JMP     V.FNX

; V.ANGLE: mlib has no sine from 8192 up.
V.ANGLE         SUBR
                LDW     V.X
                CMW     =X'8E'
                SLS
                JMP     V.HOW
                EXIT    V.ANGLE

; RND(n) is a whole number from 1 to n, RND(0) a fraction from 0 up to 1.
V.RND           JMI     V.HOW
                JZ      .FRAC
                JSX     V.CINT
                JZ      V.HOW           ; under a half
                STW     V.N
                JSX     V.STEP
                CLR
                CAX
                LDW     V.SEED
                AND     M15R
                DIV     V.N
                CXA                     ; the remainder
                ADD     D1
                JSX     V.FLT
                JMP     V.FNX
.FRAC           JSX     V.STEP
                AND     M15R
                STW     MNT1
                JSX     V.STEP
                AND     M15R
                STW     MNT2
                LDW     D128
                STW     MNT0
                JSX     FNRM
                JMP     V.FNX

; V.STEP: the next seed, a 16-bit xorshift (7,9,8), full period over
; 1..65535. It is the integer BASIC's, and gives the same numbers.
V.STEP          SUBR
                LDW     V.SEED
                SLL     7
                ORE     V.SEED
                STW     V.SEED
                SRL     9
                ORE     V.SEED
                STW     V.SEED
                SLL     8
                ORE     V.SEED
                STW     V.SEED
                EXIT    V.STEP

; V.FLR: the accumulator is the whole number at or below it. The fraction is
; two's complement, so clearing the bits below the units is rounding down.
V.FLR           SUBR
                LDW     MNT0
                CMW     D128
                JGT     .BITS
                LDW     MNT1            ; under 1: 0, or -1 below 0
                SRA     15
                JSX     V.FLT
                EXIT    V.FLR
.BITS           LDW     V.158           ; how many are below the units
                SUB     MNT0
                JMI     .WHOLE          ; none
                JZ      .WHOLE
                CMW     =15
                JLT     .LOW
                SUB     =15             ; the whole low word, and more
                STW     .N
                CLR
                STW     MNT2
                LDW     .N
                JSX     .MASK
                AND     MNT1
                STW     MNT1
                JMP     .NORM
.LOW            JSX     .MASK
                AND     MNT2
                STW     MNT2
.NORM           JSX     FNRM
.WHOLE          EXIT    V.FLR
.MASK           ADD     V.SLL           ; ones above A zeros
                STW     .SHIFT
                LDW     N1
.SHIFT          SLL     0
                JMP     *0
.N              WORD    0

; ------------------------------------------------- numbers read
; V.NUM: the number at the cursor. Digits, with a point among them or none,
; and an exponent: E, a sign or none, digits. An E with no digit behind it
; is not the number's and is left, which is what lets 1END be 1 and END.
; Blanks may stand anywhere, as in all this BASIC reads.
;
; Nine digits are read as one 30-bit integer, exactly, and the ones after
; only counted; the point and the exponent are then a single scaling.
V.NUM           SUBR
                CLR
                STW     V.HI
                STW     V.LO
                STW     V.ND
                STW     V.DX
                STW     .POINT
.NEXT           CALL    P.PEEK
                CLB     X'AE'           ; '.'
                JEQ     .DOT
                SUB     V.B0
                JMI     .END
                CMW     =9
                JGT     .END
                STW     .DIGIT
                CALL    P.GET
                LDW     .POINT          ; behind the point each digit is a
                ADD     V.DX            ; tenth more
                STW     V.DX
                LDW     V.ND
                CMW     =9
                JGE     .DROP
                LDW     V.LO
                MPY     V.10
                STW     V.LO
                STX     .CARRY
                LDW     V.HI
                MPY     V.10
                ADD     .CARRY
                STW     V.HI
                LDW     V.LO
                ADD     .DIGIT
                STW     V.LO
                SNO
                JMP     .OVER
                JMP     .COUNT
.OVER           AND     M15R
                STW     V.LO
                LDW     V.HI
                ADD     D1
                STW     V.HI
.COUNT          LDW     V.HI            ; leading zeros are not digits
                ORI     V.LO
                JZ      .NEXT
                LDW     V.ND
                ADD     D1
                STW     V.ND
                JMP     .NEXT
.DROP           LDW     V.DX
                ADD     D1
                STW     V.DX
                JMP     .NEXT
.DOT            LDW     .POINT          ; a second one ends the number
                JNZ     .END
                LDW     N1
                STW     .POINT
                CALL    P.GET
                JMP     .NEXT

.END            CALL    P.PEEK
                AND     =X'FFDF'
                CLB     'E'
                JNE     .MAKE
                SMB     L.TXTPTR
                LDW     L.TXTPTR
                STW     .CARRY          ; where to go back to
                CALL    P.GET
                CLR
                STW     .DIGIT          ; its sign
                CALL    P.PEEK
                CLB     X'AB'           ; '+'
                JEQ     .SIGN
                CLB     X'AD'           ; '-'
                JNE     .EXP
                STW     .DIGIT
.SIGN           CALL    P.GET
                CALL    P.PEEK
.EXP            SUB     V.B0
                JMI     .BACK
                CMW     =9
                JGT     .BACK
                CALL    M.GETN
                STW     .CARRY
                LDW     .DIGIT
                JZ      .ADD
                LDW     .CARRY
                CMP
                STW     .CARRY
.ADD            LDW     .CARRY
                ADD     V.DX
                STW     V.DX
                JMP     .MAKE
.BACK           LDW     .CARRY
                SMB     L.TXTPTR
                STW     L.TXTPTR

.MAKE           LDW     V.HI
                STW     MNT1
                LDW     V.LO
                STW     MNT2
                LDW     V.158
                STW     MNT0
                JSX     FNRM
                LDW     V.DX
                JSX     V.SCALE
                JSX     V.OVF
                EXIT    V.NUM
.POINT          WORD    0               ; -1 once the point is past
.DIGIT          WORD    0
.CARRY          WORD    0

; V.SCALE: the accumulator times ten to the power A. The powers up to the
; eighth are exact, so one step of those rounds once; a power below 0
; divides, since a tenth is not exact.
V.SCALE         SUBR
                STW     .N
                LDX     .MULT
                SAM
                JMP     .SET
                CMP
                STW     .N
                LDX     .DIVD
.SET            STX     .CALL
.LOOP           LDW     .N
                JZ      .DONE
                CMW     =9              ; up to eight in one step
                JLT     .ONE
                CMW     =16
                JLT     .EIGHT
                CMW     =32
                JLT     .16
                LDW     =32
                STW     .BY
                LDW     =10
                JMP     .AT
.16             LDW     =16
                STW     .BY
                LDW     =9
                JMP     .AT
.EIGHT          LDW     =8
.ONE            STW     .BY             ; and which entry of the table it is
.AT             STW     .T
                SLL     1
                ADD     .T
                ADD     =V.TENS-3
                STW     .POWER
                LDW     .N
                SUB     .BY
                STW     .N
.CALL           JSX     FMP
.POWER          DATA    0
                JMP     .LOOP
.DONE           EXIT    V.SCALE
.MULT           JSX     FMP             ; planted at .CALL
.DIVD           JSX     FDV
.N              WORD    0
.BY             WORD    0
.T              WORD    0

; ------------------------------------------------- numbers printed
; V.PRT: print the accumulator: up to eight significant digits, with no
; zeros behind the last that counts, no 0 in front of a point, and no point
; in a whole number. From 1E+8 up, and where it would take more than ten
; places behind the point, it is a digit, the others behind a point, and a
; power of ten.
;
; The number is scaled to an eight-digit integer, and .K is the power of ten
; of its first digit. The power of two gives .K right or too small by one;
; when it is too small, or rounding carries out of the eighth digit, the
; integer has nine, and the scaling is done over from the number itself.
V.PRT           SUBR
                LDW     MNT1
                JNZ     .SOME
                LDW     V.B0
                CALL    T.PUTC
                EXIT    V.PRT
.SOME           JPL     .PLUS
                JSX     D2C
                LDW     =X'AD'          ; '-'
                CALL    T.PUTC
.PLUS           JSX     FST
                DATA    V.X
                LDW     MNT0
                SUB     F.1
                MPY     V.LG2           ; the logarithm of 2, in 32768ths
                STX     .K
.SCALE          LDW     =7
                SUB     .K
                JSX     V.SCALE
                JSX     FAD
                DATA    V.HALF
                LDW     =X'BE'          ; an arithmetic shift right, by what
                SUB     MNT0            ; puts the units in the last bit
                JSX     DSM
                LDX     MNT1
                LDW     MNT2
                DIV     V.1E4           ; four digits and four
                STW     .HIGH
                STX     .LOW
                CMW     V.1E4
                JLT     .SPLIT
                LDW     .K
                ADD     D1
                STW     .K
                LDW     =V.X
                JSX     V.LD
                JMP     .SCALE

.SPLIT          LDW     =V.DIG+7        ; the last digit first
                STW     .AT
.DIGIT          LDX     D0
                LDW     .LOW
                DIV     V.10
                STW     .LOW
                CXA
                LDX     .AT
                STW     *0
                LDW     .AT
                SUB     D1
                STW     .AT
                CMW     =V.DIG+3
                JNE     .MORE
                LDW     .HIGH
                STW     .LOW
                JMP     .DIGIT
.MORE           CMW     =V.DIG-1
                JNE     .DIGIT

                LDX     =V.DIG+7        ; how many are left without the
.TRIM           LDW     *0              ; zeros at the end; the first is
                JNZ     .KEPT           ; never one
                DXS     1
                JMP     .TRIM
.KEPT           CXA
                SUB     =V.DIG-1
                STW     .LAST

                LDW     .K
                JMI     .SMALL
                CMW     =8
                JGE     .POWER
                ADD     D1              ; the point is behind the units,
                STW     .POINT          ; which are printed if they are 0
                CMW     .LAST
                JLE     .FIXED
                STW     .LAST
.FIXED          CLR
                STW     .K
                JMP     .PRINT
.SMALL          LDW     .LAST           ; places it would take, and one
                SUB     .K
                CMW     =11
                JGT     .POWER
                LDW     N1              ; no point among the digits: it
                STW     .POINT          ; goes here, and zeros behind it
                LDW     =X'AE'
                CALL    T.PUTC
.ZEROS          LDW     .K
                ADD     D1
                STW     .K
                JZ      .PRINT
                LDW     V.B0
                CALL    T.PUTC
                JMP     .ZEROS
.POWER          LDW     D1
                STW     .POINT

.PRINT          CLR
                STW     .AT
.OUT            LDW     .AT
                CMW     .LAST
                JGE     .TAIL
                CMW     .POINT
                JNE     .ONE
                LDW     =X'AE'          ; '.'
                CALL    T.PUTC
.ONE            LDW     .AT
                ADD     =V.DIG
                CAX
                LDW     *0
                ADD     V.B0
                CALL    T.PUTC
                LDW     .AT
                ADD     D1
                STW     .AT
                JMP     .OUT
.TAIL           LDW     .K              ; 0 where there is no power to print
                JZ      .DONE
                LDW     =X'C5'          ; 'E'
                CALL    T.PUTC
                LDW     .K
                JMI     .SIGNED         ; M.PUTN has the minus
                LDW     =X'AB'          ; '+'
                CALL    T.PUTC
.SIGNED         LDW     .K
                CALL    M.PUTN
.DONE           EXIT    V.PRT
.K              WORD    0
.HIGH           WORD    0
.LOW            WORD    0
.AT             WORD    0
.LAST           WORD    0               ; digits to print
.POINT          WORD    0               ; and which one the point is before

; ------------------------------------------------- cells and constants
V.OPR           WORD    0               ; V.OP's way back
V.RTN           WORD    0               ; the routine it calls, or V.FN's
V.INT           WORD    0
V.N             WORD    0
V.X             RES     3               ; the argument of a function
V.Y             RES     3
V.Z             RES     3
V.HI            WORD    0               ; the digits read, a 30-bit integer
V.LO            WORD    0
V.ND            WORD    0               ; how many
V.DX            WORD    0               ; and the power of ten they need
V.DIG           RES     8               ; the digits to print
V.SEED          WORD    1               ; RND's state; never zero

V.SRA           SRA     0               ; shifts to add a count to
V.SLL           SLL     0
V.10            WORD    10
V.1E4           WORD    10000
V.LG2           WORD    9864
V.B0            WORD    X'00B0'         ; '0'
V.158           WORD    158             ; the exponent of a 30-bit integer
V.HALF          WORD    X'80',X'4000',0
V.TENS          EQU     $               ; ten to the 1 to 8, the 16 and the 32
                WORD    X'84',X'5000',X'0000'
                WORD    X'87',X'6400',X'0000'
                WORD    X'8A',X'7D00',X'0000'
                WORD    X'8E',X'4E20',X'0000'
                WORD    X'91',X'61A8',X'0000'
                WORD    X'94',X'7A12',X'0000'
                WORD    X'98',X'4C4B',X'2000'
                WORD    X'9B',X'5F5E',X'0800'
                WORD    X'B6',X'470D',X'7270'
                WORD    X'EB',X'4EE2',X'6B6A'
                LPOOL
