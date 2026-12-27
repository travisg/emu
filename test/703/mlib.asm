; vim: ts=8:sw=8:expandtab:
;
; Raytheon's floating point arithmetic for the 703: add, subtract, multiply,
; divide, square root, sine, cosine, arctangent, exponential and logarithm.
;
; It is the arithmetic in Conversational FORTRAN's run-time library (DN
; 394002 rev B, words 0107-05D8), which is Raytheon's math library (DN
; 392325) less what FORTRAN has no use for, written out as a source that can
; be placed in any page. The names are Raytheon's, from the listings in its
; 1968 documents, with a letter behind a full stop where several routines
; have the same one. disasm/fortlib.asm is where it was read, and has what
; was seen of it in runs; assembled at X'107' this file is that tape word for
; word, which run_ray703_fbasic_test.py checks.
;
; The deck defines M.PAGE, where this goes, and M.BASE, the first word of the
; 2048-word page that is in. They are the same but for that check: the
; routines plant shift counts by byte references to themselves, which reach
; the first half of a page only. Local mode counts from M.BASE.
;
; It defines M.MOD too: 1 in a relocatable module, where there is no local
; mode to count from a page the loader has yet to choose, and the counts are
; planted a word at a time so that the module may be longer than those 1,024
; words; 0 anywhere else.
;
; And M.HARD: 1 for the multiply/divide option, which MPYS, ACMY and DIVS then
; use, the only places that multiply or divide; 0 to do it with shifts, for a
; machine without. They give the same answers. Raytheon had a library of each
; kind (Programming Note 19, August 1970), and its Math Library manual has the
; hardware's three routines at 8, 12 and 16 words, which these are near; the
; tape read here is the software one. With M.MOD and M.HARD 0 the instructions
; are Raytheon's own.
;
; A number is three words: the exponent, excess X'80'; then a two's
; complement fraction of sixteen bits and fifteen more, the last word's top
; bit 0. MNT0, MNT1 and MNT2 are the accumulator. A routine is called by JSX
; with the address of its operand in the word behind, and goes back past
; that word:
;
;       JSX     FAD             ; the accumulator plus X
;       DATA    X
;
; FAD FSB FMP FDV have the accumulator for their other operand; FLD loads it
; and FST stores it; FLT makes a number of an integer; MSQR MSIN MCOS MATN
; MEXP MLOG are functions of the operand. FNRM, which normalizes the
; accumulator, and M.ZE M.OV D2C DSM ACMY MPYS DIVS have no operand and go
; back to the word behind the call. The result is in the accumulator.
;
; Nothing stops for an error. A result too big, a division by zero and the
; logarithm of zero or less give the largest number, whose exponent is X'FF';
; one too small is 0, the root of a number below 0 is 0, and so are the sine
; and cosine of an angle of 8192 or more.

; Plant A's low byte, a shift's kind and its count, in a shift instruction,
; which is arithmetic (M.SA) or logical (M.SL). A is not the same after it in
; a module.
                TRUE    M.MOD=0
PLANT           MACRO   SHIFT,KIND
                STB     SHIFT+1
                ENDM
                ENDC
                FALS    M.MOD=0
PLANT           MACRO   SHIFT,KIND
                AND     D255
                ORI     KIND
                STW     SHIFT
                ENDM
                ENDC

                ORG     M.PAGE

; FAD, FSB: add the operand to the accumulator, or subtract it. The one with the smaller exponent is shifted
; right, by two shifts planted at SFT1 and SFT2, then DAD or DSUB is called, planted at CALL.A, and the sum is
; normalized. FNRM only normalizes.
FADC            JSX     DAD             ; a call of DAD
FSBC            JSX     DSUB            ; a call of DSUB
FNRM            DXS     1
                JMP     FNRM.1
FNRM.1          STX     RET3
                LDW     MNT1
                JMP     NRM.A
FSB             LDW     FSBC
                JMP     BOTH.A
FAD             LDW     FADC
BOTH.A          STW     CALL.A
                STX     RET3
                LDX     *0
                LDW     *1
                STW     TMP1
                LDW     *2
                STW     TMP2
                LDW     MNT0            ; the difference of the exponents
                SUB     *0
                SAP
                JMP     SFTA
                LDX     CAL1.A
                JMP     SHFT
SFTA            LDX     *0              ; the accumulator is the smaller
                STX     MNT0
                LDX     P.A
                CMP
SHFT            STX     TMP4            ; by the count in A, the fraction X points at
                CAX
                DXS     X'10'
                JMP     SHF1
                LLB     X'20'
                JMP     SHF2
SHF1            LLB     X'2F'           ; by 16 or more
                DXS     X'F'
                JMP     SHF3
SHF2            IXS     X'30'
SHF3            CAX
                PLANT   SFT1,M.SA
                CXA
                PLANT   SFT2,M.SA
                LDX     TMP4
                LDW     *0
                LDX     *1
                SAP
                DXS     1
                JMP     SHF4
                SUB     D1
SHF4            STW     TMP3
                SLLD    1
                LDW     TMP3
SFT1            SRAD    0
SFT2            SRAD    0
                SAP
                IXS     2
                JMP     SFTX
                STX     TMP3
                DXS     2
                JMP     SFTN
                ADD     D1
                JMP     SFTN
SFTX            STX     TMP3
SFTN            LDX     TMP4
                STW     *0
                LDW     TMP3
                SRL     1
                STW     *1
CALL.A          DATA    X'2000'
CAL1.A          DATA    TMP1
                SNO
                JMP     FIXO            ; overflow: shift right one
NRM.A           SAM                     ; normalize
                JMP     NRM1.A
                LDX     MNT2
                DXS     1
                ADD     D1
                CMP
                SNO
                JMP     N230
NRM1.A          SAZ
                JMP     NRM2.A
                LDW     MNT1
                AND     B0
                ORI     MNT2
                LDX     D0
                STX     MNT2
                STW     MNT1
                SAZ
                JMP     NRM3
                JMP     SETZ
NRM2.A          SLL     1
                SAP
                JMP     EXIT.A
                LDX     MNT0
                JMP     NRMC
NRM3            SAP
                CMP
                LDX     MNT0
                DXS     X'F'
                JMP     NRM4
UNDR            JSX     M.ZE            ; the exponent went below 0: the result is 0
                JMP     EXIT.A
P.A             DATA    MNT1            ; where the accumulator's fraction is
NRM4            STX     MNT0
NRM5            SLL     1               ; shift until the sign and the next bit differ
                SAP
                JMP     NRMX
NRMC            DXS     1
                JMP     NRM5
                JMP     UNDR
NRMX            LLB     X'30'
                ADD     MNT0
                STX     MNT0
                SUB     MNT0
                PLANT   NRMS,M.SA
                LDX     MNT2
                SLLD    1
                LDW     MNT1
NRMS            SLAD    0               ; the shift planted
                STW     MNT1
                CXA
                SRL     1
                STW     MNT2
EXIT.A          LDX     RET3
                JMP     *1
FIXO            LDX     MNT2
                SAP
                JMP     FIXP.A
                IXS     1
                ADD     D1
                IXS     0
                LDX     D0
FIXP.A          SRAD    1
                ORE     B0
                STW     MNT1
                CXA
                SAP
                SUB     B1
                STW     MNT2
FIXE            LDW     MNT0            ; one more in the exponent
                ADD     D1
SETZ            STW     MNT0
                LLB     0               ; past X'FF' it is an overflow
                SAZ
                JSX     M.OV
                JMP     EXIT.A
N230            SRA     1               ; a fraction of -1
                STW     MNT1
                JMP     FIXE

; FDV, FMP: divide the accumulator by the operand, or multiply. DDV is the division alone, no exponents and no
; normalizing. Both take the operand and the accumulator positive and put the sign on at the end. Division by 0
; gives the largest number there is, with no error (seen).
SH1             DATA    X'8031'
FDV             STX     RET3
                LDX     *0
                LDW     D128
                STW     RET2
                SUB     *0
                JMP     FCOM
FMP             STX     RET3
                LDX     *0
                LDW     N128
                STW     RET2
                ADD     *0
FCOM            ADD     MNT0
                STW     MNT0
                LDW     *1
                LDX     *2
                JMP     COM
DDV             LDW     D1
DCOM            STW     RET2
                STX     RET3
                LDX     *0
                LDW     *0
                LDX     *1
COM             ORE     MNT1            ; the sign of the result, kept in TMP5
                STW     TMP5
                ORE     MNT1
                SAP
                JMP     NEG.M
                STW     TMP3
                STX     TMP4
COM1            LDW     MNT1
                SAP
                JSX     D2C
                LDX     RET2
                DXS     1
                JMP     QUOT
PROD            STW     TMP1            ; three partial products of 15 bits each
                LDW     MNT2
                AND     TMP4
                STW     MNT1
                LDW     TMP3
                JSX     ACMY
                LDX     MNT1
                STW     MNT1
                STX     TMP2
                LDW     TMP1
                STW     MNT2
                LDW     TMP4
                JSX     ACMY
                LDX     TMP1
                STW     TMP1
                STX     MNT2
                LDW     TMP3
                JSX     ACMY
                ADD     TMP2
                AND     M15R
                STW     MNT2
                LDW     MNT1
                SNO
                ADD     D1
END.M           STW     MNT1
                LDW     RET2
                SAO
                JMP     FEND
EXIT.M          LDW     TMP5            ; put the sign on
                SAP
                JSX     D2C
                LDX     RET3
                JMP     *1
NEG.M           DXS     1
                ADD     D1
                CMP
                STW     TMP3
                CXA
                INV
                AND     M15R
                STW     TMP4
                JMP     COM1
FEND            LDX     MNT2            ; normalize, at most two places
                SLLD    1
                LDW     MNT1
                SAP
                JMP     FIXQ
                SLLD    1
                SAP
                JMP     CHKE.M
                SAZ
                JMP     FIXP.M
                JMP     FIXZ
FIXQ            SRLD    1
                STW     MNT1
                CLR
                SRLD    1
                LDW     D1
                JMP     FIXN
FIXP.M          STW     MNT1
                CLR
                SRCD    3
                ORI     TMP1
                SLCD    2
                LDW     N1
FIXN            STX     MNT2
                ADD     MNT0
FIXZ            STW     MNT0
CHKE.M          LDW     MNT0
                LLB     0
                SAZ
DVCK            JSX     OUTE
                JMP     EXIT.M
OUTE            SAP                     ; the exponent out of range: 0 below, the largest above
                JMP     M.ZE
                JMP     M.OV
QUOT            LDW     TMP3            ; is the divisor normalized?
                SLL     1
                SAP
                JMP     NUM
NORM            SXE                     ; no: 0 goes to OUTE, others are shifted up
                JMP     DVCK
                SAZ
                JMP     NRM1.M
                LLB     X'3F'
                JMP     NRM2.M
NRM1.M          LDX     SH1
NRM.M           SLL     1
                SAP
                JMP     NRMX.M
                IXS     1
                JMP     NRM.M
NRMX.M          CXA
NRM2.M          PLANT   SFT1.M,M.SA
                PLANT   SFT2.M,M.SA
                LDX     TMP4
                SLLD    1
                LDW     TMP3
SFT1.M          SLAD    0
                STW     TMP3
                CXA
                SRL     1
                STW     TMP4
                LDX     MNT2
                SLLD    1
                LDW     MNT1
SFT2.M          SLAD    0
                STW     MNT1
                CXA
                SRL     1
                STW     MNT2
NUM             LDW     MNT1
                SUB     TMP3
                STW     TMP6
                SAP
                JMP     DVD
                CAX
                LDW     MNT2
                SUB     TMP4
                SAP
                DXS     1
                JMP     BIGN
                STW     MNT1
                CLR
                STW     MNT2
                LDW     M15R
                JMP     BIGQ
BIGN            STX     MNT1
                AND     M15R
                STW     MNT2
DVD             LDW     TMP3            ; divide by the high word, then take off the low word's share
                JSX     DIVS
                LDX     TMP6
                DXS     0
                ORI     B0
                STW     TMP6
                LDW     MNT1
                STW     TMP1
                LDW     TMP4
                CMP
                JSX     MPYS
                LDW     MNT1
                ADD     TMP1
                STW     MNT1
DVD1            SAM
                JMP     DVD2
                LDW     TMP6
                SUB     D1
BIGQ            STW     TMP6            ; the first quotient was too big by one
                JSX     DAD
                DATA    TMP3
                JMP     DVD1
DVD2            LDW     TMP3
                JSX     DIVS
                SNO
                JMP     DVD4
                CAX
                AND     TMP4
                SUB     MNT1
                CMP
                SAP
                DXS     1
DVD3            STX     MNT2
                LDW     TMP6
                JMP     END.M
DVD4            LDX     M15R
                JMP     DVD3

; MSQR: a square root. A straight line over the piece the number is in gives the first guess, and Newton's
; formula twice the rest. A number below 0 gives 0, with no error (seen).
K               DATA    X'7312'         ; the lines' slopes
                DATA    X'6102'
                DATA    X'515E'
                DATA    X'515E'
                DATA    X'4498'
                DATA    X'4498'
H               DATA    X'236A'         ; and where they start
                DATA    X'2A1D'
                DATA    X'3215'
                DATA    X'3215'
                DATA    X'3B8F'
                DATA    X'3B69'
MSQR            STX     RET2
                LDX     *0
                LDW     *0
                ADD     F.1
                SRC     1
                ADD     B0
                AND     M15R
                STW     MNT0
                LDW     *1
                SAP
                JMP     SQRZ
                LDX     *2
                SNO
                JMP     EVEN
ODD             SLLD    1
                SRL     1
                SRLD    1
                SLL     1
                SRLD    1
EVEN            STW     TMP4
                STX     TMP5
                STW     MNT2
                LDX     B0
                SLCD    4
                DXS     2
                JMP     SQR1
SQRZ            JSX     M.ZE
                JMP     EXIT.Q
                TRUE    M.MOD=0
SQR1            SLM
                LDW     *H-M.BASE
                STW     TMP3
                LDW     *K-M.BASE
                ENDC
                FALS    M.MOD=0
SQR1            CXA
                ADD     =K
                CAX
                LDW     *H-K
                STW     TMP3
                LDW     *0
                ENDC
                JSX     MPYS
                LDW     MNT1
                ADD     TMP3
                LDX     TMP4
                STX     MNT1
                LDX     TMP5
                STX     MNT2
                SNO
                JMP     BIG.Q
                STW     TMP3
                JSX     DIVS
                ADD     TMP3
                SRL     1
                STW     TMP3
                LDX     TMP4
                STX     MNT1
                LDX     TMP5
                STX     MNT2
                JSX     DIVS
                STW     TMP4
                CLR
                STW     MNT2
                LDW     TMP3
                JSX     DIVS
                LDW     TMP3
DONE            ADD     TMP4
                LDX     MNT2
                SRLD    1
                STW     MNT1
                CXA
                SAP
                SUB     B1
                STW     MNT2
EXIT.Q          LDX     RET2
                JMP     *1
BIG.Q           IXS     1
                JMP     EXIT.Q
                JMP     DONE

; MCOS, MSIN: the cosine and the sine of an angle in radians. ARG.S gives the sign and, in TMP6, the eighth of the
; circle, HIGH.S divides by pi/4 to find it, and FSIN or FCOS adds up a power series on what is left. An angle from
; 8192 up gives 0 for either (SIN(8000.) is right, SIN(9000.) is 0, seen).
PI4.S           DATA    X'0080'
PI              DATA    X'6487'
                DATA    X'76A9'
STAB            DATA    X'006E'         ; the sine's series, the power of the highest term first
                DATA    X'5A5D'
                DATA    X'4895'
                DATA    X'0074'
                DATA    X'9800'
                DATA    X'6D48'
                DATA    X'007A'
                DATA    X'4444'
                DATA    X'1CE1'
                DATA    X'FFFF'         ; the sine's last term is behind this
                DATA    X'007E'
                DATA    X'AAAA'
                DATA    X'5560'
CTAB            DATA    X'0071'         ; the cosine's
                DATA    X'6522'
                DATA    X'61FA'
                DATA    X'0077'
                DATA    X'A504'
                DATA    X'365C'
                DATA    X'007C'
                DATA    X'5555'
                DATA    X'1C38'
                DATA    X'007F'
                DATA    X'8000'
                DATA    X'003A'
NPI2            DATA    X'8957'         ; the rest of pi/4, to put the remainder right; negative, so it ends the table too
C01             DATA    X'0080'
                DATA    X'8000'
                DATA    X'0000'
C02             DATA    X'007F'
                DATA    X'0000'
                DATA    X'0001'
MCOS            LLB     2
                JMP     BOTH.S
MSIN            CLR
BOTH.S          STX     RET5
                STW     TMP6
                LDX     *0
                STX     ARG.S
                JSX     FLD
ARG.S           DATA    X'0000'
                SAM
                JMP     SCAL
                LDW     TMP6
                SAZ
                JMP     ABS0
                LLB     4
                STW     TMP6
ABS0            JSX     D2C
SCAL            LDX     MNT0            ; the exponent: 2 to the 13th or more?
                DXS     X'8E'
                JMP     BIG.S
                IXS     X'E'
                JMP     QUAD
HIGH.S          CAX
                LLB     X'B1'
                ADD     MNT0
                PLANT   HSFT.S,M.SL
                CLR
HSFT.S          SLLD    0
                STW     TMP5
                LLB     X'B0'
                ADD     MNT0
                JSX     DSM
                LDX     MNT2
                STX     TMP4
                STW     MNT2
                LDW     TMP5
                STW     MNT1
                LDW     PI
                JSX     DIVS
                ADD     TMP6
                STW     TMP6
                LDW     MNT1
                STW     TMP3
                LDW     NPI2
                JSX     MPYS
                JSX     DAD
                DATA    TMP3
                LDX     D128
                STX     MNT0
                SAM
                JMP     QUAD
                JSX     DAD
                DATA    PI
                LDW     TMP6
                SUB     D1
                STW     TMP6
QUAD            LDW     TMP6            ; an odd eighth is taken from the other end
                SAO
                JMP     POLY.S
                JSX     FSB
                DATA    PI4.S
                JSX     D2C
                LDW     TMP6
                ADD     D1
POLY.S          SRLD    2
                IXS     0
                JMP     FCOS
FSIN            JSX     M.P
                DATA    X'8000'+STAB
                JMP     SIGN.S
FCOS            JSX     M.P
                DATA    X'8000'+CTAB
                JSX     FSB
                DATA    C01
                JSX     FSB
                DATA    C02
SIGN.S          LDW     TMP6
                SRC     3
                SAP
                JSX     D2C
EXIT.S          LDX     RET5            ; the way back for MATN, MEXP and MLOG too, and for REPEAT
                JMP     *1
BIG.S           JSX     M.ZE            ; too big to have a sine: 0
                JMP     EXIT.S

; MATN: the angle in radians whose tangent this is. A number over 1 is turned over, and its angle taken from
; pi/2 at the end. From 1/8 up, CALC.T and TRAN take off the nearest angle in TABL.T; a series does the rest.
PI2             DATA    X'0081'
                DATA    X'6487'
                DATA    X'76A9'
PI4.T           DATA    X'0080'
                DATA    X'6487'
                DATA    X'76A9'
                DATA    X'007D'         ; angles
                DATA    X'7F56'
                DATA    X'7535'
                DATA    X'007E'
                DATA    X'7D6D'
                DATA    X'6BF2'
                DATA    X'007F'
                DATA    X'5BD8'
                DATA    X'3284'
                DATA    X'007F'
                DATA    X'76B1'
                DATA    X'4E0B'
                DATA    X'0080'
                DATA    X'4780'
                DATA    X'1757'
                DATA    X'0080'
                DATA    X'525E'
                DATA    X'1F46'
                DATA    X'0080'
                DATA    X'5C02'
                DATA    X'4F8B'
TAB.T           DATA    X'8000'+PI4.T
TAYL.T          DATA    X'007D'         ; the series
                DATA    X'71C7'
                DATA    X'0E39'
                DATA    X'007E'
                DATA    X'B6DB'
                DATA    X'36DB'
                DATA    X'007E'
                DATA    X'6666'
                DATA    X'3333'
                DATA    X'FFFF'
                DATA    X'007F'
                DATA    X'AAAA'
                DATA    X'5555'
FSIG            DATA    X'0000'
FCOT            DATA    X'0000'
MATN            STX     RET5
                LDX     *0
                LDW     *0
                SUB     F.1
                STW     FCOT
                SAP
                JMP     TAN
COTG            STX     CALC.T
                JSX     FLD
                DATA    F.1
                JSX     FDV
CALC.T          DATA    X'0000'
                LDW     MNT1
                JMP     BOTH.T
TAN             STX     CALT
                JSX     FLD
CALT            DATA    X'0000'
BOTH.T          STW     FSIG
                SAP
                JSX     D2C
                LDX     MNT0
                TRUE    M.MOD=0
                SLM
                DXS     X'7E'
                JMP     *CLIP-M.BASE    ; by the exponent: the fraction shifted right 2, 1 or 0 places, or the angle for 1
                ENDC
                FALS    M.MOD=0
                DXS     X'7E'
                JMP     CLIPX
                ENDC
                STW     CALA
                JMP     POLY.T
CLIP            SRL     1
                SRL     1
                JMP     TRAN
                JSX     FLD             ; exactly 1
                DATA    PI4.T
                JMP     ASIG
                FALS    M.MOD=0
CLIPX           STW     TMP1
                CXA
                ADD     =CLIP
                CAX
                LDW     TMP1
                JMP     *0
                ENDC
TRAN            AND     M4L
                STW     TMP1
                SRL     1
                ADD     TMP1
                SLC     5
                ADD     TAB.T
                STW     CALA
                LDW     MNT2
                STW     TMP3
                LDW     MNT1
                STW     TMP2
                LDW     TMP1
                JSX     MPYS
                LDW     TMP2
                STW     MNT2
                LDW     TMP1
                JSX     ACMY
                LLB     X'A1'
                SUB     MNT0
                JSX     DSM
                ADD     B1
                LDX     MNT2
                STW     TMP8
                STX     TMP9
                LDW     TMP3
                STW     MNT2
                LDW     TMP2
                STW     MNT1
                LLB     X'B3'
                ADD     MNT0
                JSX     DSM
                LDX     D128
                STX     TMP7
                DXS     4
                STX     MNT0
                JSX     FNRM
                JSX     FDV
                DATA    TMP7
POLY.T          JSX     M.P
                DATA    X'8000'+TAYL.T
ARC             LDW     CALA
                SAM
                JMP     ACOT
                JSX     FAD
CALA            DATA    X'0000'
ACOT            LDW     FCOT
                SAP
                JMP     ASIG
                JSX     D2C
                JSX     FAD
                DATA    PI2
ASIG            LDW     FSIG
                SAP
                JSX     D2C
                JMP     EXIT.S

; MEXP: e to a power. HIGH.E divides by the logarithm of 2: the whole part goes into the exponent. e to the eighth
; at or below what is left is in TABL.E, and a series for the rest is multiplied in. A power below 0 is taken
; positive and the result turned over. From 128 up in size, or where the exponent does not fit, it is the largest
; number, or 0 for a power below 0 (EXP(100.) and EXP(200.), and both below 0, seen).
TAYL.E          DATA    X'0077'         ; the series
                DATA    X'5B05'
                DATA    X'582E'
                DATA    X'007A'
                DATA    X'4444'
                DATA    X'2222'
                DATA    X'007C'
                DATA    X'5555'
                DATA    X'2AAB'
                DATA    X'007E'
                DATA    X'5555'
                DATA    X'2AAB'
                DATA    X'0080'
                DATA    X'4000'
                DATA    X'0000'
                DATA    X'0081'
                DATA    X'4000'
                DATA    X'0000'
TAB.E           DATA    X'8000'+TABL.E
D125            DATA    X'007D'
TABL.E          DATA    X'0081'         ; e to 0, to 1/8, and so on to 5/8
                DATA    X'4000'
                DATA    X'0000'
                DATA    X'0081'
                DATA    X'4885'
                DATA    X'408B'
                DATA    X'0081'
                DATA    X'522D'
                DATA    X'3C79'
                DATA    X'0081'
                DATA    X'5D1E'
                DATA    X'4A28'
                DATA    X'0081'
                DATA    X'6984'
                DATA    X'531C'
                DATA    X'0081'
                DATA    X'7791'
                DATA    X'2BBF'
LN2.E           DATA    X'58B9'         ; the logarithm of 2
                DATA    X'05FE'
NL22            DATA    X'FA02'         ; the rest of it
                STX     ALTA
                JMP     LOOK
FADA            DATA    FAD             ; the routine MEXP calls at ALTE
MEXP            LDW     FADA
                STW     ALTA
                STX     RET5
                LDX     *0
                STX     ARG.E
                JSX     FLD
ARG.E           DATA    X'0000'
                STW     ARG.E
                LDX     MNT0
                DXS     X'88'
                JMP     BIG.E
                SAP
                JSX     D2C
LOOK            LDX     MNT0
                DXS     X'80'
                JMP     HIGH.E
LOW             CLR
                STW     TMP6
                LLB     X'F'
                IXS     2
                JMP     SFTS
                LLB     X'8C'
                SUB     MNT0
                JMP     SFTL
HIGH.E          CAX
                LLB     X'B1'
                ADD     MNT0
                PLANT   HSFT.E,M.SL
                CLR
HSFT.E          SLLD    0
                STW     TMP6
                LLB     X'B0'
                ADD     MNT0
                JSX     DSM
                LDX     MNT2
                STX     TMP4
                STW     MNT2
                LDW     TMP6
                STW     MNT1
                LDW     LN2.E
                JSX     DIVS
                STW     TMP6
                LDW     MNT1
                STW     TMP3
                LDW     NL22
                JSX     MPYS
                JSX     DAD
                DATA    TMP3
                SAM
                JMP     SFTH
                JSX     DAD
                DATA    LN2.E
                LDW     TMP6
                SUB     D1
                STW     TMP6
SFTH            LLB     X'C'
SFTL            LDX     D125
                STX     MNT0
SFTS            PLANT   SFT.E,M.SL
                LDW     MNT1
SFT.E           SRL     0
                STW     TMP1
                SLL     1
                ADD     TMP1
                ADD     TAB.E
                STW     CAL1.E
                STW     CAL2
                LLB     X'3F'
                ORE     SFT.E
                JSX     DSM
POLY.E          JSX     FNRM
                LDW     NL22
                JSX     M.P
                DATA    X'8000'+TAYL.E
                JSX     FMP
CAL1.E          DATA    X'0000'
ALTE            LDX     ALTA
                JSX     *0
CAL2            DATA    X'0000'
                LDW     TMP6
                ADD     F.1
                STW     MNT0
CHKS            LDX     ARG.E
                DXS     0
                JMP     CHKE.E
NEGE            JSX     FST
                DATA    TMP7
                JSX     FLD
                DATA    F.1
                JSX     FDV
                DATA    TMP7
                JMP     EXIT.E
CHKE.E          LLB     0
                SAZ
OVER            JSX     M.OV
EXIT.E          JMP     EXIT.S
BIG.E           SAM
                JMP     OVER
                JSX     M.ZE
                JMP     EXIT.E
ALTA            DATA    X'0000'         ; the address ALTE calls

; MLOG: a natural logarithm. The logarithm of the eighth at or below the fraction is in the table; a series does
; the rest, and the exponent times the logarithm of 2 is added. There are no errors: 0 gives the largest negative
; number and one below 0 the largest positive (both seen).
LN2.L           DATA    X'0080'         ; which is also the table's first
                DATA    X'58B9'
                DATA    X'05FE'
TAB.L           DATA    X'8000'+LN2.L-X'10'
                DATA    X'007F'
                DATA    X'7852'
                DATA    X'1434'
M4L             DATA    X'F000'
                DATA    X'007F'
                DATA    X'49A5'
                DATA    X'4422'
                DATA    X'0000'
                DATA    X'007E'
                DATA    X'445E'
                DATA    X'1D04'
TAYL.L          DATA    X'007D'         ; the series
                DATA    X'71C7'
                DATA    X'0E39'
                DATA    X'007E'
                DATA    X'4924'
                DATA    X'4925'
                DATA    X'007E'
                DATA    X'6666'
                DATA    X'3333'
                DATA    X'FFFF'
                DATA    X'007F'
                DATA    X'5555'
                DATA    X'2AAB'
MLOG            STX     RET5
                LDX     *0
                STX     ARG.L
                JSX     FLD
ARG.L           DATA    X'0000'
                SAZ
                SAP
                JMP     BAD
                AND     M4L
                STW     TMP6
                SLC     6
                ADD     TAB.L
                STW     CALF
                LDW     TMP6
                ORE     MNT1
                STW     MNT1
                LDW     TMP6
                LDX     MNT2
                SLLD    1
                ORI     MNT1
                SRLD    1
                STW     TMP3
                CXA
                SRL     1
                STW     TMP4
                LLB     X'32'
                JSX     DSM
                JSX     DDV
                DATA    TMP3
                LDW     MNT0
                SUB     D128
                STW     TMP6
                LDW     TAYL.L
                STW     MNT0
POLY.L          JSX     M.P
                DATA    X'8000'+TAYL.L
                LDW     MNT0
                ADD     D1
                STW     MNT0
                JSX     FSB
CALF            DATA    X'0000'
                JSX     FST
                DATA    TMP7
                JSX     FLT
                DATA    TMP6
                JSX     FMP
                DATA    LN2.L
                JSX     FAD
                DATA    TMP7
EXIT.L          JMP     EXIT.S
BAD             INV
                STW     MNT1
                JSX     M.OV
                JMP     EXIT.L
M.ZE            CLR                     ; the accumulator is 0
                STW     MNT0
                STW     MNT2
                JMP     EXIT.C

; M.P: a power series in the accumulator, or in its square if A is positive at the call. The operand is the table's
; address: coefficients of three words, the highest power's first, up to a negative word. If that is -1 there is
; one more, and the sum is then multiplied by the number itself and the number added, for a series that begins with
; it, as the sine's does.
M.P             STX     RET4
                LDX     *0
                STX     CAL1.P
                SAP
                JMP     POLY.P
                JSX     FNRM
                JSX     FST
                DATA    TM10
                JSX     FMP
                DATA    TM10
POLY.P          JSX     FST
                DATA    TMP7
                JSX     FMP
CAL1.P          DATA    X'0000'
                LDX     *0
NEXT.P          IXS     3
                STX     CALL.P
                JSX     FAD
CALL.P          DATA    X'0000'
                JSX     FMP
                DATA    TMP7
                LDX     CALL.P
                LDW     *3
                SAM
                JMP     NEXT.P
                ADD     D1
                SAP
                JMP     EXIT.P
                IXS     4
                STX     CALN
                JSX     FAD
CALN            DATA    X'0000'
                JSX     FMP
                DATA    TMP7
                JSX     FMP
                DATA    TM10
                JSX     FAD
                DATA    TM10
EXIT.P          LDX     RET4
                JMP     *1
FLD             STX     RET1            ; load the accumulator
                LDX     *0
                LDW     *0
                AND     D255
                STW     MNT0
                LDW     *2
                STW     MNT2
                LDW     *1
                JMP     EXIT.B
FST             STX     RET1            ; store it
                LDX     *0
                LDW     MNT0
                STW     *0
                LDW     MNT2
                STW     *2
                LDW     MNT1
                STW     *1
                JMP     RETE2
DSM             STX     RET1            ; shift the accumulator's fraction, the count and the kind of shift in A
                PLANT   SFTC,M.SL
                LDX     MNT2
                SLLD    1
                LDW     MNT1
SFTC            SRL     0
                SLL     1
                SRLD    1
                STW     MNT1
                STX     MNT2
RETE1           LDX     RET1
                JMP     *0
M.OV            STX     OVFL            ; the accumulator is the largest number, its sign kept
                LDX     MNT1
                LDW     D255
                STW     MNT0
                LDW     M15R
                STW     MNT1
                STW     MNT2
                IXS     0
                JSX     D2C
                LDX     OVFL
                JMP     *0
DAD             STX     RET1            ; add the operand to the accumulator's fraction
                LDX     *0
                LDW     *1
                ADD     MNT2
                AND     M15R
                STW     MNT2
                LDW     *0
                SNO
                ADD     D1
                SNO
                JMP     DADO
DAD2            ADD     MNT1
EXIT.B          STW     MNT1
                JMP     RETE2
DADO            ORE     MNT1            ; the high words overflowed
                ADD     B0
                ORE     B0
                JMP     EXIT.B
DSUB            STX     RET1            ; subtract it
                LDX     *0
                LDW     MNT2
                SUB     *1
                SAM
                JMP     DSB2
                AND     M15R
                STW     MNT2
                LDW     *0
                INV
                JMP     DAD2
DSB2            STW     MNT2
                LDW     MNT1
                SUB     *0
                JMP     EXIT.B
D2C             LDW     MNT2            ; the accumulator's fraction negated
                CMP
                SAM
                JMP     LOWZ
                AND     M15R
                STW     MNT2
                LDW     MNT1
                INV
EXIT.C          STW     MNT1
                JMP     *0
LOWZ            LDW     MNT1
                CMP
                JMP     EXIT.C
                TRUE    M.HARD=0
ACMY            STX     RET1            ; MPYS, with MNT1 added in
                CAX
                LDW     MNT1
                SXE
                ADD     MNT2
                JMP     MPYA
                ENDC

; Constants and cells that the arithmetic shares.
B0              DATA    X'8000'         ; bit 0
M15R            DATA    X'7FFF'
D1              DATA    X'0001'
                TRUE    M.HARD=0
D2              DATA    X'0002'
                ENDC
D255            DATA    X'00FF'
F.1             DATA    X'0081'         ; 1.0: with the next two words, or 129 by itself
B1              DATA    X'4000'
D0              DATA    X'0000'
D128            DATA    X'0080'
N1              DATA    X'FFFF'
N128            DATA    X'FF80'
OVFL            DATA    X'0000'
MNT0            DATA    X'0000'         ; the accumulator: the exponent
MNT1            DATA    X'0000'         ; the high word, or an integer product's
MNT2            DATA    X'0000'         ; the low word
                DATA    X'0000'
RET1            DATA    X'0000'         ; ways back
RET2            DATA    X'0000'
RET3            DATA    X'0000'
RET4            DATA    X'0000'
RET5            DATA    X'0000'
TMP1            DATA    X'0000'
TMP2            DATA    X'0000'
TMP3            DATA    X'0000'
TMP4            DATA    X'0000'
TMP5            DATA    X'0000'
TMP6            DATA    X'0000'         ; and its sign
TMP7            DATA    X'0000'
TMP8            DATA    X'0000'
TMP9            DATA    X'0000'
TM10            DATA    X'0000'
                DATA    X'0000'
                DATA    X'0000'
                TRUE    M.HARD=0
MPYS            STX     RET1            ; an integer product: A by MNT2, into MNT1 and MNT2, 15 bits in the low word
                SAP
                JMP     NEG.X
MPY1            LDX     MNT2
MPY2            STW     MNT2
                SXE
                JMP     MPYA
                CLR
MPYA            SRLD    1               ; fifteen steps, a bit each, and the sign's
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SXE
                ADD     MNT2
                SRLD    1
                SLA     0
                SXE
                SUB     MNT2
                STW     MNT1
                CXA
                SRL     1
                JMP     DIVS2
NEG.X           CAX
                LDW     MNT2
                SAM
                JMP     MPY2
                CMP
                STW     MNT2
                CXA
                SNO
                JMP     MPY1
                CMP
                JMP     MPY1
DIVS            STX     RET1            ; MNT1 and MNT2 by A: the quotient in A and MNT2, the remainder in MNT1
                STW     TMP3
                SAP
                CMP
                ADD     B0
                STW     TMP2
                LDW     D2
                STW     TMP1
                LDX     MNT2
                SLLD    1
                LDW     MNT1
                SAP
                JMP     NEG.V
POS             SUB     TMP2
                SAP
                JMP     DIVO
DIV1            ADD     TMP2
                JMP     DIVB
DIVL            STX     TMP1            ; three times round, five bits each
                LDX     MNT2
DIVB            SLCD    1
                SUB     TMP2
                SAM
                ADD     TMP2
                SLCD    1
                SUB     TMP2
                SAM
                ADD     TMP2
                SLCD    1
                SUB     TMP2
                SAM
                ADD     TMP2
                SLCD    1
                SUB     TMP2
                SAM
                ADD     TMP2
                SLCD    1
                SUB     TMP2
                SAM
                ADD     TMP2
                STX     MNT2
                LDX     TMP1
                DXS     1
                JMP     DIVL
                LDX     MNT2
                SLCD    1
                SRL     1
                IXS     0
                CMP
                STW     MNT1
                CXA
                ORE     TMP3
                ADD     B0
                CXA
                AND     M15R
                SNO
                CMP
DIVS2           STW     MNT2
DIVX            JMP     RETE1
NEG.V           CXA
                CMP
                CAX
                SAZ
                LDW     D1
                ADD     MNT1
                CMP
                SUB     TMP2
                ORE     B0
                SAP
                JMP     DIV1
DIVO            LDW     TMP3            ; the quotient would not fit
                JMP     DIVX
                ENDC
                FALS    M.HARD=0
MPYS            STX     RET1            ; the same three by the multiply/divide option
                MPY     MNT2
                AND     M15R
                STX     MNT1
                JMP     DIVS2
ACMY            STX     RET1
                MPY     MNT2
                AND     M15R
                STX     MNT2
                ADD     MNT1            ; into the low word, 15 bits and 15
                LDX     MNT2
                SNO
                IXS     1               ; and a carry into the high word
                NOP
                STX     MNT1
                AND     M15R
DIVS2           STW     MNT2
                JMP     RETE1
DIVS            STX     RET1
                STW     TMP3
                LDX     MNT1
                LDW     MNT2
                SNO                     ; the 703 manual does not say that a
                NOP                     ; divide clears the overflow
                DIV     TMP3
                SNO
                JMP     DIVO
                STX     MNT1
                JMP     DIVS2
DIVO            LDW     B0              ; the quotient would not fit: overflow,
                CMP                     ; with A as it was
                LDW     TMP3
                JMP     RETE1
                ENDC
FLT             STX     RET1            ; an integer to a real, in the accumulator
                LDX     *0
                LDW     *0
                STW     MNT1
                SAZ
                LDW     D143
                STW     MNT0
                CLR
                STW     MNT2
                JSX     FNRM
RETE2           LDX     RET1            ; back past the operand
                JMP     *1
D143            DATA    X'008F'
                FALS    M.MOD=0
M.SA            DATA    X'0900'         ; an arithmetic shift, for PLANT,
M.SL            DATA    X'0A00'         ; and a logical one
                ENDC
