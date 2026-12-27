; vim: ts=8:sw=8:expandtab:
;
; A test deck for ASM, util/asm.asm: every kind of card and operand it
; takes, in three segments.  run_asm_test.py has it assembled under REX and
; by ../tools/asm703.py, behind rexapi.asm, rexmac.asm and rexlib.asm, and
; the two modules must be the same.  It is never run.
;
* a period comment
' and another
LEAF    MACRO   X,Y
.A      LDW     Y
        ADD     =X'10'
        JMP     .A
        ENDM
OUTER   MACRO   T,V             ; a macro that calls macros
.A      LEAF    .A,T
        JNZ     V
        WORD    .A,.A*2+1,X'1F',LEN("A, ;B")
        ENDM
NONE    MACRO
        NOP
        ENDM
TORT:   LDW     ONE
TORT.A  NOP
.LOOP   LDX     =TORT
        LDW     *T.STA
        LDW     =-20
        CMW     =X'FFEC'
        CMW     ='AB'
        CMW     ='A'
        ADD     =LATER
        ADD     = LATER
        ADD     =LATER+0
        ADD     =TWO
        AND     =2
        JMP     .LOOP
        OUTER   ONE,.LOOP
        NONE
FIRST   NONE
        MPY     =10
        DIV     ONE
        MPY     =LATER
        SRA     3
        SRLD    15
        SRCD    8
        SLCR    1
        EXCH
        INR     3
        SML     3
        LDW     5
        SMU     1
        STW     X'4405'
        SMB     TORT
        LDW     TORT
        SMB     FAR1
        JSX     FAR1
        IXS     -1
        DXS     200
        LLB     'A'
        CLB     X'8D'
        DIN     14,3
        DOT     X'E',0xF
        SAZ
        HLT
        JSX     SUB,ONE,,LATER+1
        JSX     SUB,5
        LDB     */BUF
        STB     *BUF+1
        LDB     *3
        CMB     *BUF-TORT+2
        LPOOL
TWO     EQU     2
ONE     WORD    1,$,$-1,TORT*2,(1+2)*-3,-(ONE-TORT)*2,ONE-TORT+$,((2)),'\'',','
        DATA    /BUF+1,/$,X'ffff'
        D       7
        BYTE    1,2,3
        BYTE    'A',X'FF'
        TEXT    "AB;C\r\n\t\0\\\""
        STR     "ODD"
        STR     ""
BUF     RES     3
        RES     20
        RES     0
SUB     SUBR
        LDW     =LATER2
        SNO
        JMP     .X
.X      EXIT    SUB
.Y      EXIT    SUB,2
LATER2  EQU     SUBE-SUB+1
SUBE    EQU     $
BIG     EQU     BUF+(3*4)-2
        TRUE    TWO=2
        WORD    1
        TRUE    TWO<>2
        WORD    2
TORT    WORD    99
JUNK    MACRO
        ENDC
        ENDM
        ENDC
        FALS    TWO>=3
        WORD    3
        ENDC
        ENDC
        FALS    TWO<=2
        TRUE    NOSUCH=1
        ENDC
        WORD    4
        ENDC
LATER   WORD    BIG,LATER2,SUBE
        LDW     =X'7777'
        CMW     =3
        JMP     TORT
        SEG
FAR1    SUBR
        LDW     =TORT
        LDX     =FAR1*2
        LDW     =FAR1
        SMB     ONE
        LDW     ONE
        SMB     TORT.A
        JMP     TORT.A
        WORD    ONE,FAR1,ONE*2,FAR1*2,FAR1-TORTB,1,ONE,TORT,2,FAR1
        MPY     ONE
        JSX     .Q,ONE,FAR1
.Q      RES     2
        LDB     LOC2
TORTB   EXIT    FAR1
LOC2    TEXT    "XY"
        SEG
THIRD   WORD    THIRD,TORT,FAR1
        LDB     THIRD
        STB     THIRD+1
        RES     5
        END     TORTB
