; Conversational FORTRAN, the run-time library, DN 394002 rev B
;
; Written by tools/dis703.py. A line marked "not run" is an
; instruction only by being reached from one that ran.

A0000    EQU     X'0000'
A0040    EQU     X'0040'
A0044    EQU     X'0044'
A0CFD    EQU     X'0CFD'

         ORG     X'0080'
; What is said of the program was read from its code; "(seen)" marks what a session in runs.py was seen to do,
; "(seen by hand)" what a run that is not kept did.
;
; PTIOS's loader enters it at X'80', the tape's last record being 8080. It is loaded over the compiler and runs
; the program the compiler left: symbols, and the variables in them, from X'CFE' up, code from near the top of
; core down, and at X'CFD' the address of the main program's first word. The top of fortran.asm says what the
; code is made of. It is interpreted: no word of it is run as an instruction (all the sessions).
;
; How it goes. COMMAND asks for a letter. NEXT takes an operation at PC, which goes DOWN through core: the word
; there is the address of a pair of words, the pairs being from X'85' and from X'800'. The first of the pair
; is a routine that gets the addresses of the operands, OPER1 to OPER4, and the second the instruction that
; then does the work. The work ends by taking PC past the operands and going back to NEXT.
;
; What is where. 0080 the pairs for reals and for input and output, and what runs them; 0107-05D8 the
; arithmetic; 05DA a number into digits; 0661-07FC formats; 0800 the other pairs; 0850 the operations; 09E8
; PC and the operands; 0AD5 commands; 0AFF NEXT and the fetching of operands; 0B40-0BC5 integers, printing and
; errors; 0BC6 reading a real; 0C65 the line; 0CA7 rounding, and input and output without a format.
;
; The names in 0107-05D8 are Raytheon's. That part is its math library, DN 392325, nearly word for word, less
; the routines FORTRAN has no use for, and the 1968 documents print its listings. There each routine was
; assembled by itself, so a name that several have is told apart here by a letter behind a full stop:
; A FAD   M FMP and FDV   Q MSQR   S MSIN and MCOS   T MATN   E MEXP   L MLOG   P M.P   O M.OV   C D2C
; B DAD   X MPYS   V DIVS
; The names outside it are ours.
;
; A real is three words: the exponent, excess 80, in the low byte of the first; then a two's complement
; fraction of 16 bits and 15 more, the last word's top bit 0. The compiler keeps the symbol's type and first
; character above the exponent. MNT0-MNT2 are the accumulator. A routine of the arithmetic is called by JSX,
; the address of its operand behind the call, and goes back past that word; M.ZE, M.OV, D2C, DSM, ACMY, MPYS and
; DIVS have no operand and go back to the word behind the call, and so does FNRM.
;
; SML 0 or 1 sends the reference behind it to the first 2K page, and SML 2 or 3 to the second.
START    SML     2                ; 0080 0082
         JMP     BEGIN            ; 0081 12D5
; A subroutine in machine code. 0082 and 0083 are at fixed addresses for one to use: its first word is 0082, a
; word follows for the address of each argument, and its instructions are behind those. CALL runs the word at
; the subroutine's address as an operation, so it comes here, and SUBMACH fills in the words. SML 0 and JMP
; X'83' go back to the program (seen by hand: a subroutine poked into core, and its address into the fourth
; word of its symbol; the compiler has no statement for either).
         JMP     MACHENT          ; 0082 10FF  the operation a machine-code subroutine starts with (seen by hand)  --  MACHSUB: not run
         SML     2                ; 0083 0082  where one goes back to (seen by hand)  --  MACHRET: not run
         JSX     NEXTOP           ; 0084 2063  to NEXTOP  --  not run
; The pairs for reals. The second word is not run here but planted in REALOP or REALFUN.
         DATA    X'00AA'          ; 0085 00AA  +  --  OPFAD:
         DATA    X'2110'          ; 0086 2110  JSX X'110'
         DATA    X'00AA'          ; 0087 00AA  -  --  OPFSB:
         DATA    X'210E'          ; 0088 210E  JSX X'10E'
         DATA    X'00AA'          ; 0089 00AA  *  --  OPFMP:
         DATA    X'21A3'          ; 008A 21A3  JSX X'1A3'
         DATA    X'00AA'          ; 008B 00AA  /  --  OPFDV:
         DATA    X'219D'          ; 008C 219D  JSX X'19D'
         DATA    X'00E5'          ; 008D 00E5  SQRT  --  OPSQRT:
         DATA    X'2273'          ; 008E 2273  JSX X'273'
         DATA    X'00E5'          ; 008F 00E5  SIN  --  OPSIN:
         DATA    X'22DE'          ; 0090 22DE  JSX X'2DE'
         DATA    X'00E5'          ; 0091 00E5  COS  --  OPCOS:
         DATA    X'22DC'          ; 0092 22DC  JSX X'2DC'
         DATA    X'00E5'          ; 0093 00E5  ATAN  --  OPATAN:
         DATA    X'235B'          ; 0094 235B  JSX X'35B'
         DATA    X'00E5'          ; 0095 00E5  EXP  --  OPEXP:
         DATA    X'23DE'          ; 0096 23DE  JSX X'3DE'
         DATA    X'00E5'          ; 0097 00E5  ALOG  --  OPALOG:
         DATA    X'245F'          ; 0098 245F  JSX X'45F'
         DATA    X'0BBD'          ; 0099 0BBD  a function there is none of  --  OPNONE:
         DATA    X'0000'          ; 009A 0000
         DATA    X'0B11'          ; 009B 0B11  READ without a format  --  OPREADU:
         SML     3                ; 009C 0083  its pair is three words  --  not run
         JSX     READU            ; 009D 24D3  to READU  --  not run
         DATA    X'0B17'          ; 009E 0B17  READ  --  OPREAD:
J009F    JMP     READ             ; 009F 1698
         DATA    X'0B11'          ; 00A0 0B11  WRITE without a format  --  OPWRITU:
J00A1    SML     3                ; 00A1 0083
         JSX     WRITEU           ; 00A2 24D5
         DATA    X'0B17'          ; 00A3 0B17  WRITE  --  OPWRITE: argument 1 of 00A2
J00A4    JMP     WRITE            ; 00A4 1661
         DATA    X'0B1D'          ; 00A5 0B1D  a real in a list  --  OPREAL:
J00A6    JMP     REALITEM         ; 00A6 1782
         DATA    X'0B1D'          ; 00A7 0B1D  an integer in a list  --  OPINT:
J00A8    JMP     INTITEM          ; 00A8 16D0
         DATA    X'0729'          ; 00A9 0729  the list's end  --  OPLEND:
; Two reals and a result: the operation's second word is planted at 00C5 and its operand's address behind it.
REALOP   SML     2                ; 00AA 0082
         LDX     OPADR            ; 00AB 91E9  the instruction
         LDW     *1               ; 00AC 8801
         STW     REALINS          ; 00AD 70C5
         SML     2                ; 00AE 0082
         LDX     PC               ; 00AF 91E8  the left operand, into the accumulator
         DXS     2                ; 00B0 0502
         LDX     *0               ; 00B1 9800
         IXS     0                ; 00B2 0400  an address with the top bit set is the address of the address
         LDX     *0               ; 00B3 9800
         LDW     *0               ; 00B4 8800
         AND     D255             ; 00B5 E522  without the symbol's type
         STW     MNT0             ; 00B6 752A
         LDW     *1               ; 00B7 8801
         STW     MNT1             ; 00B8 752B
         LDW     *2               ; 00B9 8802
         STW     MNT2             ; 00BA 752C
         SML     2                ; 00BB 0082  the right operand
         LDX     PC               ; 00BC 91E8
         DXS     3                ; 00BD 0503
         LDX     *0               ; 00BE 9800
         IXS     0                ; 00BF 0400
         LDX     *0               ; 00C0 9800
         LDW     *0               ; 00C1 8800
         AND     D255             ; 00C2 E522  it loses its type for good, the arithmetic taking the whole word for the exponent
         STW     *0               ; 00C3 7800
         STX     REALARG          ; 00C4 60C6
REALINS  DATA    X'0000'          ; 00C5 0000  the JSX planted  --  run: an instruction stored here; written by 00AD
REALARG  DATA    X'0000'          ; 00C6 0000  its operand  --  written by 00C4
J00C7    SML     2                ; 00C7 0082  store the result
         LDX     PC               ; 00C8 91E8
         DXS     1                ; 00C9 0501
         LDX     *0               ; 00CA 9800
         IXS     0                ; 00CB 0400
         LDX     *0               ; 00CC 9800
STACC    LDW     MNT0             ; 00CD 852A  the accumulator to the address in X
         STW     *0               ; 00CE 7800
         LDW     MNT1             ; 00CF 852B
         STW     *1               ; 00D0 7801
         LDW     MNT2             ; 00D1 852C
         STW     *2               ; 00D2 7802
         SML     2                ; 00D3 0082  if the operation's top bit is set and V was given, print it
         LDW     OPADR            ; 00D4 81E9
         SAP                      ; 00D5 0810
         JMP     REALTRAC         ; 00D6 10D9
REALDONE SML     2                ; 00D7 0082  past three operands
         JMP     PAST3            ; 00D8 1302
REALTRAC SML     2                ; 00D9 0082
         LDW     TRACEV           ; 00DA 82D3
         SAM                      ; 00DB 0820
         JMP     REALDONE         ; 00DC 10D7
         SML     2                ; 00DD 0082
         STX     OPER1            ; 00DE 61EA
         JSX     NUMBER           ; 00DF 25DA
         SML     2                ; 00E0 0082
         JSX     PRINTN           ; 00E1 23A4
         DATA    X'0646'          ; 00E2 0646  seven words from NUMTEXT  --  argument 1 of 00E1
         DATA    X'0007'          ; 00E3 0007  argument 2 of 00E1
         JMP     REALDONE         ; 00E4 10D7
; A function of one real, the same way. Behind the operation are the count of its arguments, the address for the
; result, and the argument; the count is not looked at.
REALFUN  SML     2                ; 00E5 0082
         LDX     OPADR            ; 00E6 91E9
         LDW     *1               ; 00E7 8801
         STW     FUNINS           ; 00E8 70F3
         SML     2                ; 00E9 0082
         LDX     PC               ; 00EA 91E8
         DXS     3                ; 00EB 0503
FUNARG   LDX     *0               ; 00EC 9800
         IXS     0                ; 00ED 0400
         JMP     FUNARG           ; 00EE 10EC  not run
         LDW     *0               ; 00EF 8800
         AND     D255             ; 00F0 E522
         STW     *0               ; 00F1 7800
         STX     FUNARGA          ; 00F2 60F4
FUNINS   DATA    X'0000'          ; 00F3 0000  the JSX planted  --  run: an instruction stored here; written by 00E8
FUNARGA  DATA    X'0000'          ; 00F4 0000  written by 00F2
J00F5    SML     2                ; 00F5 0082  store the result; this one is never traced
         LDX     PC               ; 00F6 91E8
         DXS     2                ; 00F7 0502
FUNRES   LDX     *0               ; 00F8 9800
         IXS     0                ; 00F9 0400
         JMP     FUNRES           ; 00FA 10F8  not run
         STX     FUNRESA          ; 00FB 60FD
         JSX     FST              ; 00FC 24CA
FUNRESA  DATA    X'8000'          ; 00FD 8000  argument 1 of 00FC; LDW 0; written by 00FB
J00FE    JMP     REALDONE         ; 00FE 10D7
MACHENT  SML     2                ; 00FF 0082  from 0082 (seen by hand)  --  not run
         JMP     SUBMACH          ; 0100 11EE  from 00FF (seen by hand)  --  not run
FWRITE   DATA    X'E000'          ; 0101 E000  function E, for WRITE; the unit is put in, and SLC 4 turns the two into place  --  AND 0; read by 0663
FREAD    DATA    X'B000'          ; 0102 B000  function B, for READ  --  SUB 0; read by 069A
CARDLEN  DATA    X'0028'          ; 0103 0028  words to a line read: 80 characters  --  read by 0711
CHAR     DATA    X'0000'          ; 0104 0000  the format's character in hand  --  written by 0762; read by 067F 06A1 06AE 06BD ...
DESCR    DATA    X'0000'          ; 0105 0000  the descriptor's letter  --  written by 0680; read by 0682 06D7 078E
FMTPTR   DATA    X'0000'          ; 0106 0000  byte address in the format, which goes down through core as the code does  --  written by 066D 06AC 0763; read by 06A8 075D
; FAD, FSB: add the operand to the accumulator, or subtract it. The one with the smaller exponent is shifted
; right, by two shifts planted at SFT1 and SFT2, then DAD or DSUB is called, planted at CALL.A, and the sum is
; normalized. FNRM only normalizes.
FADC     DATA    X'24EA'          ; 0107 24EA  a call of DAD  --  JSX X'4EA'; read by 0110
FSBC     DATA    X'24FC'          ; 0108 24FC  a call of DSUB  --  JSX X'4FC'; read by 010E
FNRM     DXS     1                ; 0109 0501  called by 039E 0424 049E 05D5
         JMP     J010B            ; 010A 110B
J010B    STX     RET3             ; 010B 6530
         LDW     MNT1             ; 010C 852B
         JMP     NRM.A            ; 010D 114E
FSB      LDW     FSBC             ; 010E 8108  called by 0317 0324 0326 0486 0625 062C
         JMP     BOTH.A           ; 010F 1111
FAD      LDW     FADC             ; 0110 8107  called by 03A6 03AC 048E 04AA 04B7 04BD 060F 0BEF
BOTH.A   STW     CALL.A           ; 0111 714A
         STX     RET3             ; 0112 6530
         LDX     *0               ; 0113 9800
         LDW     *1               ; 0114 8801
         STW     TMP1             ; 0115 7533
         LDW     *2               ; 0116 8802
         STW     TMP2             ; 0117 7534
         LDW     MNT0             ; 0118 852A  the difference of the exponents
         SUB     *0               ; 0119 B800
         SAP                      ; 011A 0810
         JMP     SFTA             ; 011B 111E
         LDX     CAL1.A           ; 011C 914B
         JMP     SHFT             ; 011D 1122
SFTA     LDX     *0               ; 011E 9800  the accumulator is the smaller
         STX     MNT0             ; 011F 652A
         LDX     P.A              ; 0120 916D
         CMP                      ; 0121 0110
SHFT     STX     TMP4             ; 0122 6536  by the count in A, the fraction X points at
         CAX                      ; 0123 0130
         DXS     X'10'            ; 0124 0510
         JMP     SHF1             ; 0125 1128
         LLB     X'20'            ; 0126 0620
         JMP     SHF2             ; 0127 112B
SHF1     LLB     X'2F'            ; 0128 062F  by 16 or more
         DXS     X'F'             ; 0129 050F
         JMP     SHF3             ; 012A 112C
SHF2     IXS     X'30'            ; 012B 0430
SHF3     CAX                      ; 012C 0130
         STB     SFT1+1           ; 012D 3275
         CXA                      ; 012E 0140
         STB     SFT2+1           ; 012F 3277
         LDX     TMP4             ; 0130 9536
         LDW     *0               ; 0131 8800
         LDX     *1               ; 0132 9801
         SAP                      ; 0133 0810
         DXS     1                ; 0134 0501
         JMP     J0137            ; 0135 1137
         SUB     D1               ; 0136 B520
J0137    STW     TMP3             ; 0137 7535
         SLLD    1                ; 0138 0A31
         LDW     TMP3             ; 0139 8535
SFT1     SRAD    0                ; 013A 0920  written by 012D
SFT2     SRAD    0                ; 013B 0920  written by 012F
         SAP                      ; 013C 0810
         IXS     2                ; 013D 0402
         JMP     SFTX             ; 013E 1144
         STX     TMP3             ; 013F 6535
         DXS     2                ; 0140 0502
         JMP     SFTN             ; 0141 1145
         ADD     D1               ; 0142 A520
         JMP     SFTN             ; 0143 1145
SFTX     STX     TMP3             ; 0144 6535
SFTN     LDX     TMP4             ; 0145 9536
         STW     *0               ; 0146 7800
         LDW     TMP3             ; 0147 8535
         SRL     1                ; 0148 0A01
         STW     *1               ; 0149 7801
CALL.A   JSX     A0000            ; 014A 2000  written by 0111
CAL1.A   DATA    X'0533'          ; 014B 0533  argument 1 of 014A; read by 011C
J014C    SNO                      ; 014C 08A0
         JMP     FIXO             ; 014D 1184  overflow: shift right one
NRM.A    SAM                      ; 014E 0820  normalize
         JMP     NRM1.A           ; 014F 1156
         LDX     MNT2             ; 0150 952C
         DXS     1                ; 0151 0501
         ADD     D1               ; 0152 A520
         CMP                      ; 0153 0110
         SNO                      ; 0154 08A0
         JMP     N230             ; 0155 1199  not run
NRM1.A   SAZ                      ; 0156 0800
         JMP     NRM2.A           ; 0157 1161
         LDW     MNT1             ; 0158 852B
         AND     B0               ; 0159 E51E
         ORI     MNT2             ; 015A C52C
         LDX     D0               ; 015B 9525
         STX     MNT2             ; 015C 652C
         STW     MNT1             ; 015D 752B
         SAZ                      ; 015E 0800
         JMP     NRM3             ; 015F 1166
         JMP     SETZ             ; 0160 1194
NRM2.A   SLL     1                ; 0161 0A11
         SAP                      ; 0162 0810
         JMP     EXIT.A           ; 0163 1182
         LDX     MNT0             ; 0164 952A
         JMP     NRMC             ; 0165 1172
NRM3     SAP                      ; 0166 0810
         CMP                      ; 0167 0110
         LDX     MNT0             ; 0168 952A
         DXS     X'F'             ; 0169 050F
         JMP     NRM4             ; 016A 116E
UNDR     JSX     M.ZE             ; 016B 2495  the exponent went below 0: the result is 0  --  not run
         JMP     EXIT.A           ; 016C 1182  reached from 016B, M.ZE coming back  --  not run
P.A      DATA    X'052B'          ; 016D 052B  where the accumulator's fraction is  --  read by 0120
NRM4     STX     MNT0             ; 016E 652A
NRM5     SLL     1                ; 016F 0A11  shift until the sign and the next bit differ
         SAP                      ; 0170 0810
         JMP     NRMX             ; 0171 1175
NRMC     DXS     1                ; 0172 0501
         JMP     NRM5             ; 0173 116F
         JMP     UNDR             ; 0174 116B  not run
NRMX     LLB     X'30'            ; 0175 0630
         ADD     MNT0             ; 0176 A52A
         STX     MNT0             ; 0177 652A
         SUB     MNT0             ; 0178 B52A
         STB     NRMS+1           ; 0179 32FB
         LDX     MNT2             ; 017A 952C
         SLLD    1                ; 017B 0A31
         LDW     MNT1             ; 017C 852B
NRMS     SLAD    0                ; 017D 0930  the shift planted  --  written by 0179
         STW     MNT1             ; 017E 752B
         CXA                      ; 017F 0140
         SRL     1                ; 0180 0A01
         STW     MNT2             ; 0181 752C
EXIT.A   LDX     RET3             ; 0182 9530
         JMP     *1               ; 0183 1801
FIXO     LDX     MNT2             ; 0184 952C
         SAP                      ; 0185 0810
         JMP     FIXP.A           ; 0186 118B
         IXS     1                ; 0187 0401  not run
         ADD     D1               ; 0188 A520  not run
         IXS     0                ; 0189 0400  not run
         LDX     D0               ; 018A 9525  not run
FIXP.A   SRAD    1                ; 018B 0921
         ORE     B0               ; 018C D51E
         STW     MNT1             ; 018D 752B
         CXA                      ; 018E 0140
         SAP                      ; 018F 0810
         SUB     B1               ; 0190 B524
         STW     MNT2             ; 0191 752C
FIXE     LDW     MNT0             ; 0192 852A  one more in the exponent
         ADD     D1               ; 0193 A520
SETZ     STW     MNT0             ; 0194 752A
         LLB     0                ; 0195 0600  past X'FF' it is an overflow
         SAZ                      ; 0196 0800
         JSX     M.OV             ; 0197 24DF  not run
         JMP     EXIT.A           ; 0198 1182
N230     SRA     1                ; 0199 0901  a fraction of -1  --  not run
         STW     MNT1             ; 019A 752B  not run
         JMP     FIXE             ; 019B 1192  not run
; FDV, FMP: divide the accumulator by the operand, or multiply. DDV is the division alone, no exponents and no
; normalizing. Both take the operand and the accumulator positive and put the sign on at the end. Division by 0
; gives the largest number there is, with no error (seen).
SH1      DATA    X'8031'          ; 019C 8031  LDW X'31'; read by 0216
FDV      STX     RET3             ; 019D 6530  called by 0365 039F 0437 0AA5
         LDX     *0               ; 019E 9800
         LDW     D128             ; 019F 8526
         STW     RET2             ; 01A0 752F
         SUB     *0               ; 01A1 B800
         JMP     FCOM             ; 01A2 11A8
FMP      STX     RET3             ; 01A3 6530  called by 0428 048C 04A1 04A5 04AC 04B9 04BB 05F1 0639 0641 0A9C 0AB5 0BE6 0C3C 0C58
         LDX     *0               ; 01A4 9800
         LDW     N128             ; 01A5 8528
         STW     RET2             ; 01A6 752F
         ADD     *0               ; 01A7 A800
FCOM     ADD     MNT0             ; 01A8 A52A
         STW     MNT0             ; 01A9 752A
         LDW     *1               ; 01AA 8801
         LDX     *2               ; 01AB 9802
         JMP     COM              ; 01AC 11B3
DDV      LDW     D1               ; 01AD 8520  called by 047A
         STW     RET2             ; 01AE 752F  DCOM:
         STX     RET3             ; 01AF 6530
         LDX     *0               ; 01B0 9800
         LDW     *0               ; 01B1 8800
         LDX     *1               ; 01B2 9801
COM      ORE     MNT1             ; 01B3 D52B  the sign of the result, kept in TMP5
         STW     TMP5             ; 01B4 7537
         ORE     MNT1             ; 01B5 D52B
         SAP                      ; 01B6 0810
         JMP     NEG.M            ; 01B7 11E1
         STW     TMP3             ; 01B8 7535
         STX     TMP4             ; 01B9 6536
COM1     LDW     MNT1             ; 01BA 852B
         SAP                      ; 01BB 0810
         JSX     D2C              ; 01BC 250B
J01BD    LDX     RET2             ; 01BD 952F
         DXS     1                ; 01BE 0501
         JMP     QUOT             ; 01BF 120C
         STW     TMP1             ; 01C0 7533  three partial products of 15 bits each  --  PROD:
         LDW     MNT2             ; 01C1 852C
         AND     TMP4             ; 01C2 E536
         STW     MNT1             ; 01C3 752B
         LDW     TMP3             ; 01C4 8535
         JSX     ACMY             ; 01C5 2518
J01C6    LDX     MNT1             ; 01C6 952B
         STW     MNT1             ; 01C7 752B
         STX     TMP2             ; 01C8 6534
         LDW     TMP1             ; 01C9 8533
         STW     MNT2             ; 01CA 752C
         LDW     TMP4             ; 01CB 8536
         JSX     ACMY             ; 01CC 2518
J01CD    LDX     TMP1             ; 01CD 9533
         STW     TMP1             ; 01CE 7533
         STX     MNT2             ; 01CF 652C
         LDW     TMP3             ; 01D0 8535
         JSX     ACMY             ; 01D1 2518
J01D2    ADD     TMP2             ; 01D2 A534
         AND     M15R             ; 01D3 E51F
         STW     MNT2             ; 01D4 752C
         LDW     MNT1             ; 01D5 852B
         SNO                      ; 01D6 08A0
         ADD     D1               ; 01D7 A520
END.M    STW     MNT1             ; 01D8 752B
         LDW     RET2             ; 01D9 852F
         SAO                      ; 01DA 0830
         JMP     FEND             ; 01DB 11EA
EXIT.M   LDW     TMP5             ; 01DC 8537  put the sign on
         SAP                      ; 01DD 0810
         JSX     D2C              ; 01DE 250B
J01DF    LDX     RET3             ; 01DF 9530
         JMP     *1               ; 01E0 1801
NEG.M    DXS     1                ; 01E1 0501
         ADD     D1               ; 01E2 A520
         CMP                      ; 01E3 0110
         STW     TMP3             ; 01E4 7535
         CXA                      ; 01E5 0140
         INV                      ; 01E6 0120
         AND     M15R             ; 01E7 E51F
         STW     TMP4             ; 01E8 7536
         JMP     COM1             ; 01E9 11BA
FEND     LDX     MNT2             ; 01EA 952C  normalize, at most two places
         SLLD    1                ; 01EB 0A31
         LDW     MNT1             ; 01EC 852B
         SAP                      ; 01ED 0810
         JMP     FIXQ             ; 01EE 11F5
         SLLD    1                ; 01EF 0A31
         SAP                      ; 01F0 0810
         JMP     CHKE.M           ; 01F1 1204
         SAZ                      ; 01F2 0800
         JMP     FIXP.M           ; 01F3 11FB
         JMP     FIXZ             ; 01F4 1203
FIXQ     SRLD    1                ; 01F5 0A21
         STW     MNT1             ; 01F6 752B
         CLR                      ; 01F7 0100
         SRLD    1                ; 01F8 0A21
         LDW     D1               ; 01F9 8520
         JMP     FIXN             ; 01FA 1201
FIXP.M   STW     MNT1             ; 01FB 752B
         CLR                      ; 01FC 0100
         SRCD    3                ; 01FD 0A63
         ORI     TMP1             ; 01FE C533
         SLCD    2                ; 01FF 0A72
         LDW     N1               ; 0200 8527
FIXN     STX     MNT2             ; 0201 652C
         ADD     MNT0             ; 0202 A52A
FIXZ     STW     MNT0             ; 0203 752A
CHKE.M   LDW     MNT0             ; 0204 852A
         LLB     0                ; 0205 0600
         SAZ                      ; 0206 0800
DVCK     JSX     OUTE             ; 0207 2209
J0208    JMP     EXIT.M           ; 0208 11DC
OUTE     SAP                      ; 0209 0810  the exponent out of range: 0 below, the largest above  --  called by 0207
         JMP     M.ZE             ; 020A 1495
         JMP     M.OV             ; 020B 14DF
QUOT     LDW     TMP3             ; 020C 8535  is the divisor normalized?
         SLL     1                ; 020D 0A11
         SAP                      ; 020E 0810
         JMP     NUM              ; 020F 122F
         SXE                      ; 0210 0850  no: 0 goes to OUTE, others are shifted up  --  NORM:
         JMP     DVCK             ; 0211 1207
         SAZ                      ; 0212 0800  not run
         JMP     NRM1.M           ; 0213 1216  not run
         LLB     X'3F'            ; 0214 063F  not run
         JMP     NRM2.M           ; 0215 121D  not run
NRM1.M   LDX     SH1              ; 0216 919C  not run
NRM.M    SLL     1                ; 0217 0A11  not run
         SAP                      ; 0218 0810  not run
         JMP     NRMX.M           ; 0219 121C  not run
         IXS     1                ; 021A 0401  not run
         JMP     NRM.M            ; 021B 1217  not run
NRMX.M   CXA                      ; 021C 0140  not run
NRM2.M   STB     SFT1.M+1         ; 021D 3445  not run
         STB     SFT2.M+1         ; 021E 3455  not run
         LDX     TMP4             ; 021F 9536  not run
         SLLD    1                ; 0220 0A31  not run
         LDW     TMP3             ; 0221 8535  not run
SFT1.M   SLAD    0                ; 0222 0930  behind 0221; its count is planted  --  not run; written by 021D
         STW     TMP3             ; 0223 7535  behind 0222  --  not run
         CXA                      ; 0224 0140  behind 0223  --  not run
         SRL     1                ; 0225 0A01  behind 0224  --  not run
         STW     TMP4             ; 0226 7536  behind 0225  --  not run
         LDX     MNT2             ; 0227 952C  behind 0226  --  not run
         SLLD    1                ; 0228 0A31  behind 0227  --  not run
         LDW     MNT1             ; 0229 852B  behind 0228  --  not run
SFT2.M   SLAD    0                ; 022A 0930  behind 0229; its count is planted  --  not run; written by 021E
         STW     MNT1             ; 022B 752B  behind 022A  --  not run
         CXA                      ; 022C 0140  behind 022B  --  not run
         SRL     1                ; 022D 0A01  behind 022C  --  not run
         STW     MNT2             ; 022E 752C  behind 022D  --  not run
NUM      LDW     MNT1             ; 022F 852B
         SUB     TMP3             ; 0230 B535
         STW     TMP6             ; 0231 7538
         SAP                      ; 0232 0810
         JMP     DVD              ; 0233 1242
         CAX                      ; 0234 0130
         LDW     MNT2             ; 0235 852C
         SUB     TMP4             ; 0236 B536
         SAP                      ; 0237 0810
         DXS     1                ; 0238 0501
         JMP     BIGN             ; 0239 123F
         STW     MNT1             ; 023A 752B  not run
         CLR                      ; 023B 0100  not run
         STW     MNT2             ; 023C 752C  not run
         LDW     M15R             ; 023D 851F  not run
         JMP     BIGQ             ; 023E 1254  not run
BIGN     STX     MNT1             ; 023F 652B
         AND     M15R             ; 0240 E51F
         STW     MNT2             ; 0241 752C
DVD      LDW     TMP3             ; 0242 8535  divide by the high word, then take off the low word's share
         JSX     DIVS             ; 0243 2584
J0244    LDX     TMP6             ; 0244 9538
         DXS     0                ; 0245 0500
         ORI     B0               ; 0246 C51E
         STW     TMP6             ; 0247 7538
         LDW     MNT1             ; 0248 852B
         STW     TMP1             ; 0249 7533
         LDW     TMP4             ; 024A 8536
         CMP                      ; 024B 0110
         JSX     MPYS             ; 024C 253F
J024D    LDW     MNT1             ; 024D 852B
         ADD     TMP1             ; 024E A533
         STW     MNT1             ; 024F 752B
DVD1     SAM                      ; 0250 0820
         JMP     DVD2             ; 0251 1258
         LDW     TMP6             ; 0252 8538
         SUB     D1               ; 0253 B520
BIGQ     STW     TMP6             ; 0254 7538  the first quotient was too big by one
         JSX     DAD              ; 0255 24EA
         DATA    X'0535'          ; 0256 0535  argument 1 of 0255
J0257    JMP     DVD1             ; 0257 1250
DVD2     LDW     TMP3             ; 0258 8535
         JSX     DIVS             ; 0259 2584
J025A    SNO                      ; 025A 08A0
         JMP     DVD4             ; 025B 1265  not run
         CAX                      ; 025C 0130
         AND     TMP4             ; 025D E536
         SUB     MNT1             ; 025E B52B
         CMP                      ; 025F 0110
         SAP                      ; 0260 0810
         DXS     1                ; 0261 0501
DVD3     STX     MNT2             ; 0262 652C
         LDW     TMP6             ; 0263 8538
         JMP     END.M            ; 0264 11D8
DVD4     LDX     M15R             ; 0265 951F  not run
         JMP     DVD3             ; 0266 1262  not run
; MSQR: a square root. A straight line over the piece the number is in gives the first guess, and Newton's
; formula twice the rest. A number below 0 gives 0, with no error (seen).
         DATA    X'7312'          ; 0267 7312  the lines' slopes  --  K: STW X'312'
         DATA    X'6102'          ; 0268 6102  STX X'102'
         DATA    X'515E'          ; 0269 515E  LDB X'15E'
         DATA    X'515E'          ; 026A 515E  LDB X'15E'
         DATA    X'4498'          ; 026B 4498  CMB X'498'
         DATA    X'4498'          ; 026C 4498  CMB X'498'
         DATA    X'236A'          ; 026D 236A  and where they start  --  H: JSX X'36A'
         DATA    X'2A1D'          ; 026E 2A1D  JSX *X'21D'
         DATA    X'3215'          ; 026F 3215  STB X'215'
         DATA    X'3215'          ; 0270 3215  STB X'215'
         DATA    X'3B8F'          ; 0271 3B8F  STB *X'38F'
         DATA    X'3B69'          ; 0272 3B69  STB *X'369'
         STX     RET2             ; 0273 652F  MSQR:
         LDX     *0               ; 0274 9800
         LDW     *0               ; 0275 8800
         ADD     F.1              ; 0276 A523
         SRC     1                ; 0277 0A41
         ADD     B0               ; 0278 A51E
         AND     M15R             ; 0279 E51F
         STW     MNT0             ; 027A 752A
         LDW     *1               ; 027B 8801
         SAP                      ; 027C 0810
         JMP     SQRZ             ; 027D 128D
         LDX     *2               ; 027E 9802
         SNO                      ; 027F 08A0
         JMP     EVEN             ; 0280 1286
         SLLD    1                ; 0281 0A31  ODD:
         SRL     1                ; 0282 0A01
         SRLD    1                ; 0283 0A21
         SLL     1                ; 0284 0A11
         SRLD    1                ; 0285 0A21
EVEN     STW     TMP4             ; 0286 7536
         STX     TMP5             ; 0287 6537
         STW     MNT2             ; 0288 752C
         LDX     B0               ; 0289 951E
         SLCD    4                ; 028A 0A74
         DXS     2                ; 028B 0502
         JMP     SQR1             ; 028C 128F
SQRZ     JSX     M.ZE             ; 028D 2495
J028E    JMP     EXIT.Q           ; 028E 12B4  reached from 028D, M.ZE coming back
SQR1     SLM                      ; 028F 0040
         LDW     *X'26D'          ; 0290 8A6D
         STW     TMP3             ; 0291 7535
         LDW     *X'267'          ; 0292 8A67
         JSX     MPYS             ; 0293 253F
J0294    LDW     MNT1             ; 0294 852B
         ADD     TMP3             ; 0295 A535
         LDX     TMP4             ; 0296 9536
         STX     MNT1             ; 0297 652B
         LDX     TMP5             ; 0298 9537
         STX     MNT2             ; 0299 652C
         SNO                      ; 029A 08A0
         JMP     BIG.Q            ; 029B 12B6  not run
         STW     TMP3             ; 029C 7535
         JSX     DIVS             ; 029D 2584
J029E    ADD     TMP3             ; 029E A535
         SRL     1                ; 029F 0A01
         STW     TMP3             ; 02A0 7535
         LDX     TMP4             ; 02A1 9536
         STX     MNT1             ; 02A2 652B
         LDX     TMP5             ; 02A3 9537
         STX     MNT2             ; 02A4 652C
         JSX     DIVS             ; 02A5 2584
J02A6    STW     TMP4             ; 02A6 7536
         CLR                      ; 02A7 0100
         STW     MNT2             ; 02A8 752C
         LDW     TMP3             ; 02A9 8535
         JSX     DIVS             ; 02AA 2584
J02AB    LDW     TMP3             ; 02AB 8535
DONE     ADD     TMP4             ; 02AC A536
         LDX     MNT2             ; 02AD 952C
         SRLD    1                ; 02AE 0A21
         STW     MNT1             ; 02AF 752B
         CXA                      ; 02B0 0140
         SAP                      ; 02B1 0810
         SUB     B1               ; 02B2 B524
         STW     MNT2             ; 02B3 752C
EXIT.Q   LDX     RET2             ; 02B4 952F
         JMP     *1               ; 02B5 1801
BIG.Q    IXS     1                ; 02B6 0401  not run
         JMP     EXIT.Q           ; 02B7 12B4  not run
         JMP     DONE             ; 02B8 12AC  not run
; MCOS, MSIN: the cosine and the sine of an angle in radians. ARG.S gives the sign and, in TMP6, the eighth of the
; circle, HIGH.S divides by pi/4 to find it, and FSIN or FCOS adds up a power series on what is left. An angle from
; 8192 up gives 0 for either (SIN(8000.) is right, SIN(9000.) is 0, seen).
         DATA    X'0080'          ; 02B9 0080  PI4.S:
PI       DATA    X'6487'          ; 02BA 6487  STX X'487'; read by 0301
         DATA    X'76A9'          ; 02BB 76A9  STW X'6A9'
         DATA    X'006E'          ; 02BC 006E  the sine's series, the power of the highest term first  --  STAB:
         DATA    X'5A5D'          ; 02BD 5A5D  LDB *X'25D'
         DATA    X'4895'          ; 02BE 4895  CMB *X'95'
         DATA    X'0074'          ; 02BF 0074
         DATA    X'9800'          ; 02C0 9800  LDX *0
         DATA    X'6D48'          ; 02C1 6D48  STX *X'548'
         DATA    X'007A'          ; 02C2 007A
         DATA    X'4444'          ; 02C3 4444  CMB X'444'
         DATA    X'1CE1'          ; 02C4 1CE1  JMP *X'4E1'
         DATA    X'FFFF'          ; 02C5 FFFF  the sine's last term is behind this  --  CMW *X'7FF'
         DATA    X'007E'          ; 02C6 007E
         DATA    X'AAAA'          ; 02C7 AAAA  '**'
         DATA    X'5560'          ; 02C8 5560  LDB X'560'
         DATA    X'0071'          ; 02C9 0071  the cosine's  --  CTAB:
         DATA    X'6522'          ; 02CA 6522  STX X'522'
         DATA    X'61FA'          ; 02CB 61FA  STX X'1FA'
         DATA    X'0077'          ; 02CC 0077
         DATA    X'A504'          ; 02CD A504  ADD X'504'
         DATA    X'365C'          ; 02CE 365C  STB X'65C'
         DATA    X'007C'          ; 02CF 007C
         DATA    X'5555'          ; 02D0 5555  LDB X'555'
         DATA    X'1C38'          ; 02D1 1C38  JMP *X'438'
         DATA    X'007F'          ; 02D2 007F
         DATA    X'8000'          ; 02D3 8000  LDW 0
         DATA    X'003A'          ; 02D4 003A
NPI2     DATA    X'8957'          ; 02D5 8957  the rest of pi/4, to put the remainder right; negative, so it ends the table too  --  LDW *X'157'; read by 0307
         DATA    X'0080'          ; 02D6 0080  C01:
         DATA    X'8000'          ; 02D7 8000  LDW 0
         DATA    X'0000'          ; 02D8 0000
         DATA    X'007F'          ; 02D9 007F  C02:
         DATA    X'0000'          ; 02DA 0000
         DATA    X'0001'          ; 02DB 0001
         LLB     2                ; 02DC 0602  MCOS:
         JMP     BOTH.S           ; 02DD 12DF
         CLR                      ; 02DE 0100  MSIN:
BOTH.S   STX     RET5             ; 02DF 6532
         STW     TMP6             ; 02E0 7538
         LDX     *0               ; 02E1 9800
         STX     ARG.S            ; 02E2 62E4
         JSX     FLD              ; 02E3 24C1
ARG.S    DATA    X'0000'          ; 02E4 0000  argument 1 of 02E3; written by 02E2
J02E5    SAM                      ; 02E5 0820
         JMP     SCAL             ; 02E6 12ED
         LDW     TMP6             ; 02E7 8538
         SAZ                      ; 02E8 0800
         JMP     ABS0             ; 02E9 12EC
         LLB     4                ; 02EA 0604
         STW     TMP6             ; 02EB 7538
ABS0     JSX     D2C              ; 02EC 250B
SCAL     LDX     MNT0             ; 02ED 952A  the exponent: 2 to the 13th or more?
         DXS     X'8E'            ; 02EE 058E
         JMP     BIG.S            ; 02EF 132E
         IXS     X'E'             ; 02F0 040E
         JMP     QUAD             ; 02F1 1314
         CAX                      ; 02F2 0130  HIGH.S:
         LLB     X'B1'            ; 02F3 06B1
         ADD     MNT0             ; 02F4 A52A
         STB     HSFT.S+1         ; 02F5 35EF
         CLR                      ; 02F6 0100
HSFT.S   SLLD    0                ; 02F7 0A30  written by 02F5
         STW     TMP5             ; 02F8 7537
         LLB     X'B0'            ; 02F9 06B0
         ADD     MNT0             ; 02FA A52A
         JSX     DSM              ; 02FB 24D3
J02FC    LDX     MNT2             ; 02FC 952C
         STX     TMP4             ; 02FD 6536
         STW     MNT2             ; 02FE 752C
         LDW     TMP5             ; 02FF 8537
         STW     MNT1             ; 0300 752B
         LDW     PI               ; 0301 82BA
         JSX     DIVS             ; 0302 2584
J0303    ADD     TMP6             ; 0303 A538
         STW     TMP6             ; 0304 7538
         LDW     MNT1             ; 0305 852B
         STW     TMP3             ; 0306 7535
         LDW     NPI2             ; 0307 82D5
         JSX     MPYS             ; 0308 253F
J0309    JSX     DAD              ; 0309 24EA
         DATA    X'0535'          ; 030A 0535  argument 1 of 0309
J030B    LDX     D128             ; 030B 9526
         STX     MNT0             ; 030C 652A
         SAM                      ; 030D 0820
         JMP     QUAD             ; 030E 1314
         JSX     DAD              ; 030F 24EA
         DATA    X'02BA'          ; 0310 02BA  argument 1 of 030F
J0311    LDW     TMP6             ; 0311 8538
         SUB     D1               ; 0312 B520
         STW     TMP6             ; 0313 7538
QUAD     LDW     TMP6             ; 0314 8538  an odd eighth is taken from the other end
         SAO                      ; 0315 0830
         JMP     POLY.S           ; 0316 131C
         JSX     FSB              ; 0317 210E
         DATA    X'02B9'          ; 0318 02B9  argument 1 of 0317
J0319    JSX     D2C              ; 0319 250B
J031A    LDW     TMP6             ; 031A 8538
         ADD     D1               ; 031B A520
POLY.S   SRLD    2                ; 031C 0A22
         IXS     0                ; 031D 0400
         JMP     FCOS             ; 031E 1322
         JSX     M.P              ; 031F 2499  FSIN:
         DATA    X'82BC'          ; 0320 82BC  argument 1 of 031F; LDW X'2BC'
J0321    JMP     SIGN.S           ; 0321 1328
FCOS     JSX     M.P              ; 0322 2499
         DATA    X'82C9'          ; 0323 82C9  argument 1 of 0322; LDW X'2C9'
J0324    JSX     FSB              ; 0324 210E
         DATA    X'02D6'          ; 0325 02D6  argument 1 of 0324
J0326    JSX     FSB              ; 0326 210E
         DATA    X'02D9'          ; 0327 02D9  argument 1 of 0326
SIGN.S   LDW     TMP6             ; 0328 8538
         SRC     3                ; 0329 0A43
         SAP                      ; 032A 0810
         JSX     D2C              ; 032B 250B
EXIT.S   LDX     RET5             ; 032C 9532  the way back for MATN, MEXP and MLOG too, and for REPEAT
         JMP     *1               ; 032D 1801
BIG.S    JSX     M.ZE             ; 032E 2495  too big to have a sine: 0
J032F    JMP     EXIT.S           ; 032F 132C  reached from 032E, M.ZE coming back
; MATN: the angle in radians whose tangent this is. A number over 1 is turned over, and its angle taken from
; pi/2 at the end. From 1/8 up, CALC.T and TRAN take off the nearest angle in TABL.T; a series does the rest.
         DATA    X'0081'          ; 0330 0081  PI2:
         DATA    X'6487'          ; 0331 6487  STX X'487'
         DATA    X'76A9'          ; 0332 76A9  STW X'6A9'
         DATA    X'0080'          ; 0333 0080  PI4.T:
         DATA    X'6487'          ; 0334 6487  STX X'487'
         DATA    X'76A9'          ; 0335 76A9  STW X'6A9'
         DATA    X'007D'          ; 0336 007D  angles  --  TABL.T:
         DATA    X'7F56'          ; 0337 7F56  STW *X'756'
         DATA    X'7535'          ; 0338 7535  STW X'535'
         DATA    X'007E'          ; 0339 007E
         DATA    X'7D6D'          ; 033A 7D6D  STW *X'56D'
         DATA    X'6BF2'          ; 033B 6BF2  STX *X'3F2'
         DATA    X'007F'          ; 033C 007F
         DATA    X'5BD8'          ; 033D 5BD8  LDB *X'3D8'
         DATA    X'3284'          ; 033E 3284  STB X'284'
         DATA    X'007F'          ; 033F 007F
         DATA    X'76B1'          ; 0340 76B1  STW X'6B1'
         DATA    X'4E0B'          ; 0341 4E0B  CMB *X'60B'
         DATA    X'0080'          ; 0342 0080
         DATA    X'4780'          ; 0343 4780  CMB X'780'
         DATA    X'1757'          ; 0344 1757  JMP X'757'
         DATA    X'0080'          ; 0345 0080
         DATA    X'525E'          ; 0346 525E  LDB X'25E'
         DATA    X'1F46'          ; 0347 1F46  JMP *X'746'
         DATA    X'0080'          ; 0348 0080
         DATA    X'5C02'          ; 0349 5C02  LDB *X'402'
         DATA    X'4F8B'          ; 034A 4F8B  CMB *X'78B'
TAB.T    DATA    X'8333'          ; 034B 8333  LDW X'333'; read by 0380
         DATA    X'007D'          ; 034C 007D  the series  --  TAYL.T:
         DATA    X'71C7'          ; 034D 71C7  STW X'1C7'
         DATA    X'0E39'          ; 034E 0E39
         DATA    X'007E'          ; 034F 007E
         DATA    X'B6DB'          ; 0350 B6DB  '6['
         DATA    X'36DB'          ; 0351 36DB  STB X'6DB'
         DATA    X'007E'          ; 0352 007E
         DATA    X'6666'          ; 0353 6666  STX X'666'
         DATA    X'3333'          ; 0354 3333  STB X'333'
         DATA    X'FFFF'          ; 0355 FFFF  CMW *X'7FF'
         DATA    X'007F'          ; 0356 007F
         DATA    X'AAAA'          ; 0357 AAAA  '**'
         DATA    X'5555'          ; 0358 5555  LDB X'555'
FSIG     DATA    X'0000'          ; 0359 0000  written by 036C; read by 03AE
FCOT     DATA    X'0000'          ; 035A 0000  written by 035F; read by 03A8
         STX     RET5             ; 035B 6532  MATN:
         LDX     *0               ; 035C 9800
         LDW     *0               ; 035D 8800
         SUB     F.1              ; 035E B523
         STW     FCOT             ; 035F 735A
         SAP                      ; 0360 0810
         JMP     TAN              ; 0361 1369
         STX     CALC.T           ; 0362 6366  COTG:
         JSX     FLD              ; 0363 24C1
         DATA    X'0523'          ; 0364 0523  argument 1 of 0363
J0365    JSX     FDV              ; 0365 219D
CALC.T   DATA    X'0000'          ; 0366 0000  argument 1 of 0365; written by 0362
J0367    LDW     MNT1             ; 0367 852B
         JMP     BOTH.T           ; 0368 136C
TAN      STX     CALT             ; 0369 636B
         JSX     FLD              ; 036A 24C1
CALT     DATA    X'0000'          ; 036B 0000  argument 1 of 036A; written by 0369
BOTH.T   STW     FSIG             ; 036C 7359
         SAP                      ; 036D 0810
         JSX     D2C              ; 036E 250B
J036F    LDX     MNT0             ; 036F 952A
         SLM                      ; 0370 0040
         DXS     X'7E'            ; 0371 057E
         JMP     *X'375'          ; 0372 1B75  by the exponent: the fraction shifted right 2, 1 or 0 places, or the angle for 1
         STW     CALA             ; 0373 73A7
         JMP     POLY.T           ; 0374 13A1
CLIP     SRL     1                ; 0375 0A01
J0376    SRL     1                ; 0376 0A01
J0377    JMP     TRAN             ; 0377 137B
J0378    JSX     FLD              ; 0378 24C1  exactly 1
         DATA    X'0333'          ; 0379 0333  argument 1 of 0378
J037A    JMP     ASIG             ; 037A 13AE
TRAN     AND     M4L              ; 037B E44A
         STW     TMP1             ; 037C 7533
         SRL     1                ; 037D 0A01
         ADD     TMP1             ; 037E A533
         SLC     5                ; 037F 0A55
         ADD     TAB.T            ; 0380 A34B
         STW     CALA             ; 0381 73A7
         LDW     MNT2             ; 0382 852C
         STW     TMP3             ; 0383 7535
         LDW     MNT1             ; 0384 852B
         STW     TMP2             ; 0385 7534
         LDW     TMP1             ; 0386 8533
         JSX     MPYS             ; 0387 253F
J0388    LDW     TMP2             ; 0388 8534
         STW     MNT2             ; 0389 752C
         LDW     TMP1             ; 038A 8533
         JSX     ACMY             ; 038B 2518
J038C    LLB     X'A1'            ; 038C 06A1
         SUB     MNT0             ; 038D B52A
         JSX     DSM              ; 038E 24D3
J038F    ADD     B1               ; 038F A524
         LDX     MNT2             ; 0390 952C
         STW     TMP8             ; 0391 753A
         STX     TMP9             ; 0392 653B
         LDW     TMP3             ; 0393 8535
         STW     MNT2             ; 0394 752C
         LDW     TMP2             ; 0395 8534
         STW     MNT1             ; 0396 752B
         LLB     X'B3'            ; 0397 06B3
         ADD     MNT0             ; 0398 A52A
         JSX     DSM              ; 0399 24D3
J039A    LDX     D128             ; 039A 9526
         STX     TMP7             ; 039B 6539
         DXS     4                ; 039C 0504
         STX     MNT0             ; 039D 652A
         JSX     FNRM             ; 039E 2109
J039F    JSX     FDV              ; 039F 219D
         DATA    X'0539'          ; 03A0 0539  argument 1 of 039F
POLY.T   JSX     M.P              ; 03A1 2499
         DATA    X'834C'          ; 03A2 834C  argument 1 of 03A1; LDW X'34C'
ARC      LDW     CALA             ; 03A3 83A7
         SAM                      ; 03A4 0820
         JMP     ACOT             ; 03A5 13A8
         JSX     FAD              ; 03A6 2110
CALA     DATA    X'0000'          ; 03A7 0000  argument 1 of 03A6; written by 0373 0381; read by 03A3
ACOT     LDW     FCOT             ; 03A8 835A
         SAP                      ; 03A9 0810
         JMP     ASIG             ; 03AA 13AE
         JSX     D2C              ; 03AB 250B
J03AC    JSX     FAD              ; 03AC 2110
         DATA    X'0330'          ; 03AD 0330  argument 1 of 03AC
ASIG     LDW     FSIG             ; 03AE 8359
         SAP                      ; 03AF 0810
         JSX     D2C              ; 03B0 250B
J03B1    JMP     EXIT.S           ; 03B1 132C
; MEXP: e to a power. HIGH.E divides by the logarithm of 2: the whole part goes into the exponent. e to the eighth
; at or below what is left is in TABL.E, and a series for the rest is multiplied in. A power below 0 is taken
; positive and the result turned over. From 128 up in size, or where the exponent does not fit, it is the largest
; number, or 0 for a power below 0 (EXP(100.) and EXP(200.), and both below 0, seen).
         DATA    X'0077'          ; 03B2 0077  the series  --  TAYL.E:
         DATA    X'5B05'          ; 03B3 5B05  LDB *X'305'
         DATA    X'582E'          ; 03B4 582E  LDB *X'2E'
         DATA    X'007A'          ; 03B5 007A
         DATA    X'4444'          ; 03B6 4444  CMB X'444'
         DATA    X'2222'          ; 03B7 2222  JSX X'222'
         DATA    X'007C'          ; 03B8 007C
         DATA    X'5555'          ; 03B9 5555  LDB X'555'
         DATA    X'2AAB'          ; 03BA 2AAB  JSX *X'2AB'
         DATA    X'007E'          ; 03BB 007E
         DATA    X'5555'          ; 03BC 5555  LDB X'555'
         DATA    X'2AAB'          ; 03BD 2AAB  JSX *X'2AB'
         DATA    X'0080'          ; 03BE 0080
         DATA    X'4000'          ; 03BF 4000  CMB 0
         DATA    X'0000'          ; 03C0 0000
         DATA    X'0081'          ; 03C1 0081
         DATA    X'4000'          ; 03C2 4000  CMB 0
         DATA    X'0000'          ; 03C3 0000
TAB.E    DATA    X'83C6'          ; 03C4 83C6  LDW X'3C6'; read by 041E
D125     DATA    X'007D'          ; 03C5 007D  read by 0416
         DATA    X'0081'          ; 03C6 0081  e to 0, to 1/8, and so on to 5/8  --  TABL.E:
         DATA    X'4000'          ; 03C7 4000  CMB 0
         DATA    X'0000'          ; 03C8 0000
         DATA    X'0081'          ; 03C9 0081
         DATA    X'4885'          ; 03CA 4885  CMB *X'85'
         DATA    X'408B'          ; 03CB 408B  CMB X'8B'
         DATA    X'0081'          ; 03CC 0081
         DATA    X'522D'          ; 03CD 522D  LDB X'22D'
         DATA    X'3C79'          ; 03CE 3C79  STB *X'479'
         DATA    X'0081'          ; 03CF 0081
         DATA    X'5D1E'          ; 03D0 5D1E  LDB *X'51E'
         DATA    X'4A28'          ; 03D1 4A28  CMB *X'228'
         DATA    X'0081'          ; 03D2 0081
         DATA    X'6984'          ; 03D3 6984  STX *X'184'
         DATA    X'531C'          ; 03D4 531C  LDB X'31C'
         DATA    X'0081'          ; 03D5 0081
         DATA    X'7791'          ; 03D6 7791  STW X'791'
         DATA    X'2BBF'          ; 03D7 2BBF  JSX *X'3BF'
LN2.E    DATA    X'58B9'          ; 03D8 58B9  the logarithm of 2  --  LDB *X'B9'; read by 0405
         DATA    X'05FE'          ; 03D9 05FE
NL22     DATA    X'FA02'          ; 03DA FA02  the rest of it  --  CMW *X'202'; read by 040A 0425
         STX     ALTA             ; 03DB 6442  a second way in, for MTNH, which this library does not have  --  not run
         JMP     LOOK             ; 03DC 13EB  behind 03DB  --  not run
FADA     DATA    X'0110'          ; 03DD 0110  the routine MEXP calls at ALTE; MTNH would leave another  --  read by 03DE
MEXP     LDW     FADA             ; 03DE 83DD  called by 0ABB
         STW     ALTA             ; 03DF 7442
         STX     RET5             ; 03E0 6532
         LDX     *0               ; 03E1 9800
         STX     ARG.E            ; 03E2 63E4
         JSX     FLD              ; 03E3 24C1
ARG.E    DATA    X'0000'          ; 03E4 0000  argument 1 of 03E3; written by 03E2 03E5; read by 0430
J03E5    STW     ARG.E            ; 03E5 73E4
         LDX     MNT0             ; 03E6 952A
         DXS     X'88'            ; 03E7 0588
         JMP     BIG.E            ; 03E8 143E
         SAP                      ; 03E9 0810
         JSX     D2C              ; 03EA 250B
LOOK     LDX     MNT0             ; 03EB 952A
         DXS     X'80'            ; 03EC 0580
         JMP     HIGH.E           ; 03ED 13F6
         CLR                      ; 03EE 0100  LOW:
         STW     TMP6             ; 03EF 7538
         LLB     X'F'             ; 03F0 060F
         IXS     2                ; 03F1 0402
         JMP     SFTS             ; 03F2 1418
         LLB     X'8C'            ; 03F3 068C
         SUB     MNT0             ; 03F4 B52A
         JMP     SFTL             ; 03F5 1416
HIGH.E   CAX                      ; 03F6 0130
         LLB     X'B1'            ; 03F7 06B1
         ADD     MNT0             ; 03F8 A52A
         STB     HSFT.E+1         ; 03F9 37F7
         CLR                      ; 03FA 0100
HSFT.E   SLLD    0                ; 03FB 0A30  written by 03F9
         STW     TMP6             ; 03FC 7538
         LLB     X'B0'            ; 03FD 06B0
         ADD     MNT0             ; 03FE A52A
         JSX     DSM              ; 03FF 24D3
J0400    LDX     MNT2             ; 0400 952C
         STX     TMP4             ; 0401 6536
         STW     MNT2             ; 0402 752C
         LDW     TMP6             ; 0403 8538
         STW     MNT1             ; 0404 752B
         LDW     LN2.E            ; 0405 83D8
         JSX     DIVS             ; 0406 2584
J0407    STW     TMP6             ; 0407 7538
         LDW     MNT1             ; 0408 852B
         STW     TMP3             ; 0409 7535
         LDW     NL22             ; 040A 83DA
         JSX     MPYS             ; 040B 253F
J040C    JSX     DAD              ; 040C 24EA
         DATA    X'0535'          ; 040D 0535  argument 1 of 040C
J040E    SAM                      ; 040E 0820
         JMP     SFTH             ; 040F 1415
         JSX     DAD              ; 0410 24EA
         DATA    X'03D8'          ; 0411 03D8  argument 1 of 0410
J0412    LDW     TMP6             ; 0412 8538
         SUB     D1               ; 0413 B520
         STW     TMP6             ; 0414 7538
SFTH     LLB     X'C'             ; 0415 060C
SFTL     LDX     D125             ; 0416 93C5
         STX     MNT0             ; 0417 652A
SFTS     STB     SFT.E+1          ; 0418 3035
         LDW     MNT1             ; 0419 852B
SFT.E    SRL     0                ; 041A 0A00  written by 0418; read by 0422
         STW     TMP1             ; 041B 7533
         SLL     1                ; 041C 0A11
         ADD     TMP1             ; 041D A533
         ADD     TAB.E            ; 041E A3C4
         STW     CAL1.E           ; 041F 7429
         STW     CAL2             ; 0420 742C
         LLB     X'3F'            ; 0421 063F
         ORE     SFT.E            ; 0422 D41A
         JSX     DSM              ; 0423 24D3
POLY.E   JSX     FNRM             ; 0424 2109
J0425    LDW     NL22             ; 0425 83DA
         JSX     M.P              ; 0426 2499
         DATA    X'83B2'          ; 0427 83B2  argument 1 of 0426; LDW X'3B2'
J0428    JSX     FMP              ; 0428 21A3
CAL1.E   DATA    X'0000'          ; 0429 0000  argument 1 of 0428; written by 041F
ALTE     LDX     ALTA             ; 042A 9442
         JSX     *0               ; 042B 2800
CAL2     DATA    X'0000'          ; 042C 0000  written by 0420
J042D    LDW     TMP6             ; 042D 8538
         ADD     F.1              ; 042E A523
         STW     MNT0             ; 042F 752A
         LDX     ARG.E            ; 0430 93E4  CHKS:
         DXS     0                ; 0431 0500
         JMP     CHKE.E           ; 0432 143A
         JSX     FST              ; 0433 24CA  NEGE:
         DATA    X'0539'          ; 0434 0539  argument 1 of 0433
J0435    JSX     FLD              ; 0435 24C1
         DATA    X'0523'          ; 0436 0523  argument 1 of 0435
J0437    JSX     FDV              ; 0437 219D
         DATA    X'0539'          ; 0438 0539  argument 1 of 0437
J0439    JMP     EXIT.E           ; 0439 143D
CHKE.E   LLB     0                ; 043A 0600
         SAZ                      ; 043B 0800
OVER     JSX     M.OV             ; 043C 24DF
EXIT.E   JMP     EXIT.S           ; 043D 132C
BIG.E    SAM                      ; 043E 0820
         JMP     OVER             ; 043F 143C
         JSX     M.ZE             ; 0440 2495
J0441    JMP     EXIT.E           ; 0441 143D  reached from 0440, M.ZE coming back
ALTA     DATA    X'0000'          ; 0442 0000  the address ALTE calls  --  written by 03DB 03DF; read by 042A
; MLOG: a natural logarithm. The logarithm of the eighth at or below the fraction is in the table; a series does
; the rest, and the exponent times the logarithm of 2 is added. There are no errors: 0 gives the largest negative
; number and one below 0 the largest positive (both seen).
         DATA    X'0080'          ; 0443 0080  which is also the table's first  --  LN2.L:
         DATA    X'58B9'          ; 0444 58B9  LDB *X'B9'
         DATA    X'05FE'          ; 0445 05FE
TAB.L    DATA    X'8433'          ; 0446 8433  LDW X'433'; read by 046A
         DATA    X'007F'          ; 0447 007F
         DATA    X'7852'          ; 0448 7852  STW *X'52'
         DATA    X'1434'          ; 0449 1434  JMP X'434'
M4L      DATA    X'F000'          ; 044A F000  CMW 0; read by 037B 0467
         DATA    X'007F'          ; 044B 007F
         DATA    X'49A5'          ; 044C 49A5  CMB *X'1A5'
         DATA    X'4422'          ; 044D 4422  CMB X'422'
         DATA    X'0000'          ; 044E 0000  SAVE:
         DATA    X'007E'          ; 044F 007E
         DATA    X'445E'          ; 0450 445E  CMB X'45E'
         DATA    X'1D04'          ; 0451 1D04  JMP *X'504'
TAYL.L   DATA    X'007D'          ; 0452 007D  the series  --  read by 047F
         DATA    X'71C7'          ; 0453 71C7  STW X'1C7'
         DATA    X'0E39'          ; 0454 0E39
         DATA    X'007E'          ; 0455 007E
         DATA    X'4924'          ; 0456 4924  CMB *X'124'
         DATA    X'4925'          ; 0457 4925  CMB *X'125'
         DATA    X'007E'          ; 0458 007E
         DATA    X'6666'          ; 0459 6666  STX X'666'
         DATA    X'3333'          ; 045A 3333  STB X'333'
         DATA    X'FFFF'          ; 045B FFFF  CMW *X'7FF'
         DATA    X'007F'          ; 045C 007F
         DATA    X'5555'          ; 045D 5555  LDB X'555'
         DATA    X'2AAB'          ; 045E 2AAB  JSX *X'2AB'
MLOG     STX     RET5             ; 045F 6532  called by 0AB2
         LDX     *0               ; 0460 9800
         STX     ARG.L            ; 0461 6463
         JSX     FLD              ; 0462 24C1
ARG.L    DATA    X'0000'          ; 0463 0000  argument 1 of 0462; written by 0461
J0464    SAZ                      ; 0464 0800
         SAP                      ; 0465 0810
         JMP     BAD              ; 0466 1491
         AND     M4L              ; 0467 E44A
         STW     TMP6             ; 0468 7538
         SLC     6                ; 0469 0A56
         ADD     TAB.L            ; 046A A446
         STW     CALF             ; 046B 7487
         LDW     TMP6             ; 046C 8538
         ORE     MNT1             ; 046D D52B
         STW     MNT1             ; 046E 752B
         LDW     TMP6             ; 046F 8538
         LDX     MNT2             ; 0470 952C
         SLLD    1                ; 0471 0A31
         ORI     MNT1             ; 0472 C52B
         SRLD    1                ; 0473 0A21
         STW     TMP3             ; 0474 7535
         CXA                      ; 0475 0140
         SRL     1                ; 0476 0A01
         STW     TMP4             ; 0477 7536
         LLB     X'32'            ; 0478 0632
         JSX     DSM              ; 0479 24D3
J047A    JSX     DDV              ; 047A 21AD
         DATA    X'0535'          ; 047B 0535  argument 1 of 047A
J047C    LDW     MNT0             ; 047C 852A
         SUB     D128             ; 047D B526
         STW     TMP6             ; 047E 7538
         LDW     TAYL.L           ; 047F 8452
         STW     MNT0             ; 0480 752A
         JSX     M.P              ; 0481 2499  POLY.L:
         DATA    X'8452'          ; 0482 8452  argument 1 of 0481; LDW X'452'
J0483    LDW     MNT0             ; 0483 852A
         ADD     D1               ; 0484 A520
         STW     MNT0             ; 0485 752A
         JSX     FSB              ; 0486 210E
CALF     DATA    X'0000'          ; 0487 0000  argument 1 of 0486; written by 046B
J0488    JSX     FST              ; 0488 24CA
         DATA    X'0539'          ; 0489 0539  argument 1 of 0488
J048A    JSX     FLT              ; 048A 25CC
         DATA    X'0538'          ; 048B 0538  argument 1 of 048A
J048C    JSX     FMP              ; 048C 21A3
         DATA    X'0443'          ; 048D 0443  argument 1 of 048C
J048E    JSX     FAD              ; 048E 2110
         DATA    X'0539'          ; 048F 0539  argument 1 of 048E
EXIT.L   JMP     EXIT.S           ; 0490 132C
BAD      INV                      ; 0491 0120
         STW     MNT1             ; 0492 752B
         JSX     M.OV             ; 0493 24DF
J0494    JMP     EXIT.L           ; 0494 1490  reached from 0493, M.OV coming back
M.ZE     CLR                      ; 0495 0100  the accumulator is 0  --  called by 016B 028D 032E 0440
         STW     MNT0             ; 0496 752A
         STW     MNT2             ; 0497 752C
         JMP     EXIT.C           ; 0498 1513
; M.P: a power series in the accumulator, or in its square if A is positive at the call. The operand is the table's
; address: coefficients of three words, the highest power's first, up to a negative word. If that is -1 there is
; one more, and the sum is then multiplied by the number itself and the number added, for a series that begins with
; it, as the sine's does.
M.P      STX     RET4             ; 0499 6531  called by 031F 0322 03A1 0426 0481
         LDX     *0               ; 049A 9800
         STX     CAL1.P           ; 049B 64A6
         SAP                      ; 049C 0810
         JMP     POLY.P           ; 049D 14A3
         JSX     FNRM             ; 049E 2109
J049F    JSX     FST              ; 049F 24CA
         DATA    X'053C'          ; 04A0 053C  argument 1 of 049F
J04A1    JSX     FMP              ; 04A1 21A3
         DATA    X'053C'          ; 04A2 053C  argument 1 of 04A1
POLY.P   JSX     FST              ; 04A3 24CA
         DATA    X'0539'          ; 04A4 0539  argument 1 of 04A3
J04A5    JSX     FMP              ; 04A5 21A3
CAL1.P   DATA    X'0000'          ; 04A6 0000  argument 1 of 04A5; written by 049B
J04A7    LDX     *0               ; 04A7 9800
NEXT.P   IXS     3                ; 04A8 0403
         STX     CALL.P           ; 04A9 64AB
         JSX     FAD              ; 04AA 2110
CALL.P   DATA    X'0000'          ; 04AB 0000  argument 1 of 04AA; written by 04A9; read by 04AE
J04AC    JSX     FMP              ; 04AC 21A3
         DATA    X'0539'          ; 04AD 0539  argument 1 of 04AC
J04AE    LDX     CALL.P           ; 04AE 94AB
         LDW     *3               ; 04AF 8803
         SAM                      ; 04B0 0820
         JMP     NEXT.P           ; 04B1 14A8
         ADD     D1               ; 04B2 A520
         SAP                      ; 04B3 0810
         JMP     EXIT.P           ; 04B4 14BF
         IXS     4                ; 04B5 0404
         STX     CALN             ; 04B6 64B8
         JSX     FAD              ; 04B7 2110
CALN     DATA    X'0000'          ; 04B8 0000  argument 1 of 04B7; written by 04B6
J04B9    JSX     FMP              ; 04B9 21A3
         DATA    X'0539'          ; 04BA 0539  argument 1 of 04B9
J04BB    JSX     FMP              ; 04BB 21A3
         DATA    X'053C'          ; 04BC 053C  argument 1 of 04BB
J04BD    JSX     FAD              ; 04BD 2110
         DATA    X'053C'          ; 04BE 053C  argument 1 of 04BD
EXIT.P   LDX     RET4             ; 04BF 9531
         JMP     *1               ; 04C0 1801
FLD      STX     RET1             ; 04C1 652E  load the accumulator  --  called by 02E3 0363 036A 0378 03E3 0435 0462 05DE 05EF 062A 0631 0637 063F 0A8A 0BE3 0C39 0C46 0C55
         LDX     *0               ; 04C2 9800
         LDW     *0               ; 04C3 8800
         AND     D255             ; 04C4 E522
         STW     MNT0             ; 04C5 752A
         LDW     *2               ; 04C6 8802
         STW     MNT2             ; 04C7 752C
         LDW     *1               ; 04C8 8801
         JMP     EXIT.B           ; 04C9 14F6
FST      STX     RET1             ; 04CA 652E  store it  --  called by 00FC 0433 0488 049F 04A3 05EB 05F3 0611 0623 0643 0895 0AB8 0BE9 0BF2 0C3F 0C4D 0C5B
         LDX     *0               ; 04CB 9800
         LDW     MNT0             ; 04CC 852A
         STW     *0               ; 04CD 7800
         LDW     MNT2             ; 04CE 852C
         STW     *2               ; 04CF 7802
         LDW     MNT1             ; 04D0 852B
         STW     *1               ; 04D1 7801
         JMP     RETE2            ; 04D2 15D6
DSM      STX     RET1             ; 04D3 652E  shift the accumulator's fraction, the count and the kind of shift in A  --  called by 02FB 038E 0399 03FF 0423 0479
         STB     SFTC+1           ; 04D4 31B1
         LDX     MNT2             ; 04D5 952C
         SLLD    1                ; 04D6 0A31
         LDW     MNT1             ; 04D7 852B
SFTC     SRL     0                ; 04D8 0A00  written by 04D4
         SLL     1                ; 04D9 0A11
         SRLD    1                ; 04DA 0A21
         STW     MNT1             ; 04DB 752B
         STX     MNT2             ; 04DC 652C
RETE1    LDX     RET1             ; 04DD 952E
         JMP     *0               ; 04DE 1800
M.OV     STX     OVFL             ; 04DF 6529  the accumulator is the largest number, its sign kept  --  called by 0197 043C 0493
         LDX     MNT1             ; 04E0 952B
         LDW     D255             ; 04E1 8522
         STW     MNT0             ; 04E2 752A
         LDW     M15R             ; 04E3 851F
         STW     MNT1             ; 04E4 752B
         STW     MNT2             ; 04E5 752C
         IXS     0                ; 04E6 0400
         JSX     D2C              ; 04E7 250B
J04E8    LDX     OVFL             ; 04E8 9529
         JMP     *0               ; 04E9 1800
DAD      STX     RET1             ; 04EA 652E  add the operand to the accumulator's fraction  --  called by 0255 0309 030F 040C 0410
         LDX     *0               ; 04EB 9800
         LDW     *1               ; 04EC 8801
         ADD     MNT2             ; 04ED A52C
         AND     M15R             ; 04EE E51F
         STW     MNT2             ; 04EF 752C
         LDW     *0               ; 04F0 8800
         SNO                      ; 04F1 08A0
         ADD     D1               ; 04F2 A520
         SNO                      ; 04F3 08A0
         JMP     DADO             ; 04F4 14F8  not run
DAD2     ADD     MNT1             ; 04F5 A52B
EXIT.B   STW     MNT1             ; 04F6 752B
         JMP     RETE2            ; 04F7 15D6
DADO     ORE     MNT1             ; 04F8 D52B  the high words overflowed  --  not run
         ADD     B0               ; 04F9 A51E  not run
         ORE     B0               ; 04FA D51E  not run
         JMP     EXIT.B           ; 04FB 14F6  not run
         STX     RET1             ; 04FC 652E  subtract it  --  DSUB:
         LDX     *0               ; 04FD 9800
         LDW     MNT2             ; 04FE 852C
         SUB     *1               ; 04FF B801
         SAM                      ; 0500 0820
         JMP     DSB2             ; 0501 1507
         AND     M15R             ; 0502 E51F
         STW     MNT2             ; 0503 752C
         LDW     *0               ; 0504 8800
         INV                      ; 0505 0120
         JMP     DAD2             ; 0506 14F5
DSB2     STW     MNT2             ; 0507 752C
         LDW     MNT1             ; 0508 852B
         SUB     *0               ; 0509 B800
         JMP     EXIT.B           ; 050A 14F6
D2C      LDW     MNT2             ; 050B 852C  the accumulator's fraction negated  --  called by 01BC 01DE 02EC 0319 032B 036E 03AB 03B0 03EA 04E7 05E6 060E 0C4B
         CMP                      ; 050C 0110
         SAM                      ; 050D 0820
         JMP     LOWZ             ; 050E 1515
         AND     M15R             ; 050F E51F
         STW     MNT2             ; 0510 752C
         LDW     MNT1             ; 0511 852B
         INV                      ; 0512 0120
EXIT.C   STW     MNT1             ; 0513 752B
         JMP     *0               ; 0514 1800
LOWZ     LDW     MNT1             ; 0515 852B
         CMP                      ; 0516 0110
         JMP     EXIT.C           ; 0517 1513
ACMY     STX     RET1             ; 0518 652E  MPYS, with MNT1 added in  --  called by 01C5 01CC 01D1 038B
         CAX                      ; 0519 0130
         LDW     MNT1             ; 051A 852B
         SXE                      ; 051B 0850
         ADD     MNT2             ; 051C A52C
         JMP     MPYA             ; 051D 1547
; Constants and cells that the arithmetic shares.
B0       DATA    X'8000'          ; 051E 8000  bit 0  --  LDW 0; read by 0159 018C 0246 0278 ...
M15R     DATA    X'7FFF'          ; 051F 7FFF  STW *X'7FF'; read by 01D3 01E7 023D 0240 ...
D1       DATA    X'0001'          ; 0520 0001  read by 0136 0142 0152 0188 ...
D2       DATA    X'0002'          ; 0521 0002  read by 058A 0798
D255     DATA    X'00FF'          ; 0522 00FF  read by 00B5 00C2 00F0 04C4 ...
F.1      DATA    X'0081'          ; 0523 0081  1.0: with the next two words, or 129 by itself  --  read by 0276 035E 042E
B1       DATA    X'4000'          ; 0524 4000  CMB 0; read by 0190 02B2 038F
D0       DATA    X'0000'          ; 0525 0000  read by 015B 018A 05E7
D128     DATA    X'0080'          ; 0526 0080  read by 019F 030B 039A 047D ...
N1       DATA    X'FFFF'          ; 0527 FFFF  CMW *X'7FF'; read by 0200 0698 06D0 0782
N128     DATA    X'FF80'          ; 0528 FF80  CMW *X'780'; read by 01A5
OVFL     DATA    X'0000'          ; 0529 0000  written by 04DF; read by 04E8
MNT0     DATA    X'0000'          ; 052A 0000  the accumulator: the exponent  --  written by 00B6 011F 016E 0177 ...; read by 00CD 0118 0164 0168 ...
MNT1     DATA    X'0000'          ; 052B 0000  the high word, or an integer product's  --  written by 00B8 015D 017E 018D ...; read by 00CF 010C 0158 017C ...
MNT2     DATA    X'0000'          ; 052C 0000  the low word  --  written by 00BA 015C 0181 0191 ...; read by 00D1 0150 015A 017A ...
         DATA    X'0000'          ; 052D 0000  MNT3:
RET1     DATA    X'0000'          ; 052E 0000  ways back  --  written by 04C1 04CA 04D3 04EA ...; read by 04DD 05D6
RET2     DATA    X'0000'          ; 052F 0000  written by 01A0 01A6 01AE 0273 ...; read by 01BD 01D9 02B4 0744
RET3     DATA    X'0000'          ; 0530 0000  written by 010B 0112 019D 01A3 ...; read by 0182 01DF
RET4     DATA    X'0000'          ; 0531 0000  written by 0499; read by 04BF
RET5     DATA    X'0000'          ; 0532 0000  written by 02DF 035B 03E0 045F ...; read by 032C
TMP1     DATA    X'0000'          ; 0533 0000  written by 0115 01C0 01CE 0249 ...; read by 01C9 01CD 01FE 024E ...
TMP2     DATA    X'0000'          ; 0534 0000  written by 0117 01C8 0385 0589; read by 01D2 0388 0395 0591 ...
TMP3     DATA    X'0000'          ; 0535 0000  written by 0137 013F 0144 01B8 ...; read by 0139 0147 01C4 01D0 ...
TMP4     DATA    X'0000'          ; 0536 0000  written by 0122 01B9 01E8 0226 ...; read by 0130 0145 01C2 01CB ...
TMP5     DATA    X'0000'          ; 0537 0000  in the formats, a number being read  --  written by 01B4 0287 02F8 06EA ...; read by 01DC 0298 02A3 02FF ...
TMP6     DATA    X'0000'          ; 0538 0000  and its sign  --  written by 0231 0247 0254 02E0 ...; read by 0244 0252 0263 02E7 ...
TMP7     DATA    X'0000'          ; 0539 0000  written by 039B 0766; read by 076B
TMP8     DATA    X'0000'          ; 053A 0000  in the formats, the next digit of NUMTEXT  --  written by 0391 078D 07E9; read by 07DF
TMP9     DATA    X'0000'          ; 053B 0000  written by 0392
TM10     DATA    X'0000'          ; 053C 0000  in the formats, how many digits an E puts before its point  --  written by 07C3; read by 07D1
         DATA    X'0000'          ; 053D 0000
         DATA    X'0000'          ; 053E 0000
MPYS     STX     RET1             ; 053F 652E  an integer product: A by MNT2, into MNT1 and MNT2, 15 bits in the low word  --  called by 024C 0293 0308 0387 040B 0BB6
         SAP                      ; 0540 0810
         JMP     NEG.X            ; 0541 1579
MPY1     LDX     MNT2             ; 0542 952C
MPY2     STW     MNT2             ; 0543 752C
         SXE                      ; 0544 0850
         JMP     MPYA             ; 0545 1547
         CLR                      ; 0546 0100
MPYA     SRLD    1                ; 0547 0A21  fifteen steps, a bit each, and the sign's
         SXE                      ; 0548 0850
         ADD     MNT2             ; 0549 A52C
         SRLD    1                ; 054A 0A21
         SXE                      ; 054B 0850
         ADD     MNT2             ; 054C A52C
         SRLD    1                ; 054D 0A21
         SXE                      ; 054E 0850
         ADD     MNT2             ; 054F A52C
         SRLD    1                ; 0550 0A21
         SXE                      ; 0551 0850
         ADD     MNT2             ; 0552 A52C
         SRLD    1                ; 0553 0A21
         SXE                      ; 0554 0850
         ADD     MNT2             ; 0555 A52C
         SRLD    1                ; 0556 0A21
         SXE                      ; 0557 0850
         ADD     MNT2             ; 0558 A52C
         SRLD    1                ; 0559 0A21
         SXE                      ; 055A 0850
         ADD     MNT2             ; 055B A52C
         SRLD    1                ; 055C 0A21
         SXE                      ; 055D 0850
         ADD     MNT2             ; 055E A52C
         SRLD    1                ; 055F 0A21
         SXE                      ; 0560 0850
         ADD     MNT2             ; 0561 A52C
         SRLD    1                ; 0562 0A21
         SXE                      ; 0563 0850
         ADD     MNT2             ; 0564 A52C
         SRLD    1                ; 0565 0A21
         SXE                      ; 0566 0850
         ADD     MNT2             ; 0567 A52C
         SRLD    1                ; 0568 0A21
         SXE                      ; 0569 0850
         ADD     MNT2             ; 056A A52C
         SRLD    1                ; 056B 0A21
         SXE                      ; 056C 0850
         ADD     MNT2             ; 056D A52C
         SRLD    1                ; 056E 0A21
         SXE                      ; 056F 0850
         ADD     MNT2             ; 0570 A52C
         SRLD    1                ; 0571 0A21
         SLA     0                ; 0572 0910
         SXE                      ; 0573 0850
         SUB     MNT2             ; 0574 B52C
         STW     MNT1             ; 0575 752B
         CXA                      ; 0576 0140
         SRL     1                ; 0577 0A01
         JMP     DIVS2            ; 0578 15BD
NEG.X    CAX                      ; 0579 0130
         LDW     MNT2             ; 057A 852C
         SAM                      ; 057B 0820
         JMP     MPY2             ; 057C 1543
         CMP                      ; 057D 0110
         STW     MNT2             ; 057E 752C
         CXA                      ; 057F 0140
         SNO                      ; 0580 08A0
         JMP     MPY1             ; 0581 1542  not run
         CMP                      ; 0582 0110
         JMP     MPY1             ; 0583 1542
DIVS     STX     RET1             ; 0584 652E  MNT1 and MNT2 by A: the quotient in A and MNT2, the remainder in MNT1  --  called by 0243 0259 029D 02A5 02AA 0302 0406 0B3E 0B83
         STW     TMP3             ; 0585 7535
         SAP                      ; 0586 0810
         CMP                      ; 0587 0110  not run
         ADD     B0               ; 0588 A51E
         STW     TMP2             ; 0589 7534
         LDW     D2               ; 058A 8521
         STW     TMP1             ; 058B 7533
         LDX     MNT2             ; 058C 952C
         SLLD    1                ; 058D 0A31
         LDW     MNT1             ; 058E 852B
         SAP                      ; 058F 0810
         JMP     NEG.V            ; 0590 15BF
         SUB     TMP2             ; 0591 B534  POS:
         SAP                      ; 0592 0810
         JMP     DIVO             ; 0593 15CA
DIV1     ADD     TMP2             ; 0594 A534
         JMP     DIVB             ; 0595 1598
DIVL     STX     TMP1             ; 0596 6533  three times round, five bits each
         LDX     MNT2             ; 0597 952C
DIVB     SLCD    1                ; 0598 0A71
         SUB     TMP2             ; 0599 B534
         SAM                      ; 059A 0820
         ADD     TMP2             ; 059B A534
         SLCD    1                ; 059C 0A71
         SUB     TMP2             ; 059D B534
         SAM                      ; 059E 0820
         ADD     TMP2             ; 059F A534
         SLCD    1                ; 05A0 0A71
         SUB     TMP2             ; 05A1 B534
         SAM                      ; 05A2 0820
         ADD     TMP2             ; 05A3 A534
         SLCD    1                ; 05A4 0A71
         SUB     TMP2             ; 05A5 B534
         SAM                      ; 05A6 0820
         ADD     TMP2             ; 05A7 A534
         SLCD    1                ; 05A8 0A71
         SUB     TMP2             ; 05A9 B534
         SAM                      ; 05AA 0820
         ADD     TMP2             ; 05AB A534
         STX     MNT2             ; 05AC 652C
         LDX     TMP1             ; 05AD 9533
         DXS     1                ; 05AE 0501
         JMP     DIVL             ; 05AF 1596
         LDX     MNT2             ; 05B0 952C
         SLCD    1                ; 05B1 0A71
         SRL     1                ; 05B2 0A01
         IXS     0                ; 05B3 0400
         CMP                      ; 05B4 0110
         STW     MNT1             ; 05B5 752B
         CXA                      ; 05B6 0140
         ORE     TMP3             ; 05B7 D535
         ADD     B0               ; 05B8 A51E
         CXA                      ; 05B9 0140
         AND     M15R             ; 05BA E51F
         SNO                      ; 05BB 08A0
         CMP                      ; 05BC 0110
DIVS2    STW     MNT2             ; 05BD 752C
DIVX     JMP     RETE1            ; 05BE 14DD
NEG.V    CXA                      ; 05BF 0140
         CMP                      ; 05C0 0110
         CAX                      ; 05C1 0130
         SAZ                      ; 05C2 0800
         LDW     D1               ; 05C3 8520
         ADD     MNT1             ; 05C4 A52B
         CMP                      ; 05C5 0110
         SUB     TMP2             ; 05C6 B534
         ORE     B0               ; 05C7 D51E
         SAP                      ; 05C8 0810
         JMP     DIV1             ; 05C9 1594
DIVO     LDW     TMP3             ; 05CA 8535  the quotient would not fit
         JMP     DIVX             ; 05CB 15BE
FLT      STX     RET1             ; 05CC 652E  an integer to a real, in the accumulator  --  called by 048A 0890 0BEC
         LDX     *0               ; 05CD 9800
         LDW     *0               ; 05CE 8800
         STW     MNT1             ; 05CF 752B
         SAZ                      ; 05D0 0800
         LDW     D143             ; 05D1 85D8
         STW     MNT0             ; 05D2 752A
         CLR                      ; 05D3 0100
         STW     MNT2             ; 05D4 752C
         JSX     FNRM             ; 05D5 2109
RETE2    LDX     RET1             ; 05D6 952E  back past the operand
         JMP     *1               ; 05D7 1801
D143     DATA    X'008F'          ; 05D8 008F  read by 05D1
NUMRET   DATA    X'0000'          ; 05D9 0000  written by 05DA; read by 0621
; The real that OPER1 points at becomes text at NUMTEXT: a sign or a blank, a point, eight digits, a blank, and the
; power of ten as a sign or a blank and two digits, which V prints as it stands. SCALE brings it between
; .1 and 1 counting powers of ten; each round then multiplies by ten and takes the whole part, for nine digits,
; which ROUND makes eight.
NUMBER   STX     NUMRET           ; 05DA 65D9  called by 00DF 078B 08AB
         SML     2                ; 05DB 0082
         LDW     OPER1            ; 05DC 81EA
         STW     NUMARG           ; 05DD 75DF
         JSX     FLD              ; 05DE 24C1
NUMARG   DATA    X'8000'          ; 05DF 8000  argument 1 of 05DE; LDW 0; written by 05DD
J05E0    LDW     MNT1             ; 05E0 852B
         LDX     PLUSPT           ; 05E1 964D
         SAP                      ; 05E2 0810
         LDX     MINUSPT          ; 05E3 964E
         STX     NUMTEXT          ; 05E4 6646
         SAP                      ; 05E5 0810
         JSX     D2C              ; 05E6 250B  made positive if it is not
J05E7    LDX     D0               ; 05E7 9525
         STX     POWER            ; 05E8 664F  the power of ten
         SAZ                      ; 05E9 0800
         JMP     SCALE            ; 05EA 1623
         JSX     FST              ; 05EB 24CA
         DATA    X'8650'          ; 05EC 8650  argument 1 of 05EB; LDW X'650'
DIGITS   LDW     DIGFIRST         ; 05ED 865E
         STW     DIGPTR           ; 05EE 7607
NEXTDIG  JSX     FLD              ; 05EF 24C1
         DATA    X'8653'          ; 05F0 8653  argument 1 of 05EF; LDW X'653'
J05F1    JSX     FMP              ; 05F1 21A3
         DATA    X'8650'          ; 05F2 8650  argument 1 of 05F1; LDW X'650'
J05F3    JSX     FST              ; 05F3 24CA
         DATA    X'8650'          ; 05F4 8650  argument 1 of 05F3; LDW X'650'
J05F5    LDW     MNT0             ; 05F5 852A  the whole part: two shifts, planted, by the exponent
         SUB     D128             ; 05F6 B526
         SAP                      ; 05F7 0810
         CLR                      ; 05F8 0100
         CMP                      ; 05F9 0110
         ADD     D15              ; 05FA A65B
         SAP                      ; 05FB 0810
         CLR                      ; 05FC 0100  not run
         ORI     SRLWORD          ; 05FD C65C
         STW     DIGSHR           ; 05FE 7602
         ORI     SLLBIT           ; 05FF C65F
         STW     DIGSHL           ; 0600 760A
         LDW     MNT1             ; 0601 852B
DIGSHR   DATA    X'0000'          ; 0602 0000  run: an instruction stored here; written by 05FE
         ORI     ZEROCH           ; 0603 C659
         LDX     DIGPTR           ; 0604 9607  a digit
         STB     *0               ; 0605 3800
         IXS     1                ; 0606 0401
DIGPTR   DATA    X'0000'          ; 0607 0000  written by 05EE 0608; read by 0604 0613
         STX     DIGPTR           ; 0608 6607
         AND     D15              ; 0609 E65B
DIGSHL   DATA    X'0000'          ; 060A 0000  the rest  --  run: an instruction stored here; written by 0600
         STW     MNT1             ; 060B 752B
         CLR                      ; 060C 0100
         STW     MNT2             ; 060D 752C
         JSX     D2C              ; 060E 250B
J060F    JSX     FAD              ; 060F 2110
         DATA    X'8650'          ; 0610 8650  argument 1 of 060F; LDW X'650'
J0611    JSX     FST              ; 0611 24CA
         DATA    X'8650'          ; 0612 8650  argument 1 of 0611; LDW X'650'
J0613    LDW     DIGPTR           ; 0613 8607
         CMW     DIGLAST          ; 0614 F65D
         SEQ                      ; 0615 0860
         JMP     NEXTDIG          ; 0616 15EF
         SML     3                ; 0617 0083  nine of them
         JSX     ROUND            ; 0618 24A7
         LDW     POWER            ; 0619 864F
         SML     2                ; 061A 0082
         JSX     INTTEXT          ; 061B 2351  the power, by INTTEXT
         LDX     INTTXT2          ; 061C 9660
         LDW     *0               ; 061D 8800
         STB     NUMNINTH+1       ; 061E 3497
         LDW     *1               ; 061F 8801
         STW     NUMPOW           ; 0620 764C
         LDX     NUMRET           ; 0621 95D9
         JSX     *0               ; 0622 2800
SCALE    JSX     FST              ; 0623 24CA
         DATA    X'8650'          ; 0624 8650  argument 1 of 0623; LDW X'650'
J0625    JSX     FSB              ; 0625 210E  1 or more?
         DATA    X'8523'          ; 0626 8523  argument 1 of 0625; LDW X'523'
J0627    LDW     MNT1             ; 0627 852B
         SAM                      ; 0628 0820
         JMP     SCALEDN          ; 0629 1634
         JSX     FLD              ; 062A 24C1  SCALE2:
         DATA    X'8650'          ; 062B 8650  argument 1 of 062A; LDW X'650'
J062C    JSX     FSB              ; 062C 210E  less than .1?
         DATA    X'8656'          ; 062D 8656  argument 1 of 062C; LDW X'656'
J062E    LDW     MNT1             ; 062E 852B
         SAP                      ; 062F 0810
         JMP     SCALEUP          ; 0630 163C
         JSX     FLD              ; 0631 24C1
         DATA    X'8650'          ; 0632 8650  argument 1 of 0631; LDW X'650'
J0633    JMP     DIGITS           ; 0633 15ED
SCALEDN  LDW     POWER            ; 0634 864F
         ADD     D1               ; 0635 A520
         STW     POWER            ; 0636 764F
         JSX     FLD              ; 0637 24C1
         DATA    X'8650'          ; 0638 8650  argument 1 of 0637; LDW X'650'
J0639    JSX     FMP              ; 0639 21A3
         DATA    X'8656'          ; 063A 8656  argument 1 of 0639; LDW X'656'
J063B    JMP     SCALE            ; 063B 1623
SCALEUP  LDW     POWER            ; 063C 864F
         SUB     D1               ; 063D B520
         STW     POWER            ; 063E 764F
         JSX     FLD              ; 063F 24C1
         DATA    X'8650'          ; 0640 8650  argument 1 of 063F; LDW X'650'
J0641    JSX     FMP              ; 0641 21A3
         DATA    X'8653'          ; 0642 8653  argument 1 of 0641; LDW X'653'
J0643    JSX     FST              ; 0643 24CA
         DATA    X'8650'          ; 0644 8650  argument 1 of 0643; LDW X'650'
J0645    JMP     J062C            ; 0645 162C
NUMTEXT  DATA    X'0000'          ; 0646 0000  written by 05E4; read by 07A1 07BD
NUMDIG   DATA    X'0000'          ; 0647 0000  written by 0CC5
         DATA    X'0000'          ; 0648 0000
         DATA    X'0000'          ; 0649 0000
         DATA    X'0000'          ; 064A 0000
NUMNINTH DATA    X'0000'          ; 064B 0000  the ninth digit, then the blank; and the power's sign  --  written by 061E 0CCD; read by 0CAB
NUMPOW   DATA    X'0000'          ; 064C 0000  written by 0620
PLUSPT   DATA    X'A0AE'          ; 064D A0AE  ' .'; read by 05E1
MINUSPT  DATA    X'ADAE'          ; 064E ADAE  '-.'; read by 05E3
POWER    DATA    X'0000'          ; 064F 0000  of ten  --  written by 05E8 0636 063E 0CCA; read by 0619 0634 063C 0795 ...
         DATA    X'0000'          ; 0650 0000  three words  --  NUMVAL:
         DATA    X'0000'          ; 0651 0000
         DATA    X'0000'          ; 0652 0000
         DATA    X'0084'          ; 0653 0084  10.0  --  TEN:
         DATA    X'5000'          ; 0654 5000  LDB 0
         DATA    X'0000'          ; 0655 0000
         DATA    X'007D'          ; 0656 007D  .1  --  TENTH:
         DATA    X'6666'          ; 0657 6666  STX X'666'
         DATA    X'3334'          ; 0658 3334  STB X'334'
ZEROCH   DATA    X'00B0'          ; 0659 00B0  read by 0603
D6       DATA    X'0006'          ; 065A 0006  read by 07C1
D15      DATA    X'000F'          ; 065B 000F  read by 05FA 0609 0765
SRLWORD  DATA    X'0900'          ; 065C 0900  a shift, less its count  --  read by 05FD
DIGLAST  DATA    X'0C97'          ; 065D 0C97  read by 0614
DIGFIRST DATA    X'0C8E'          ; 065E 0C8E  read by 05ED
SLLBIT   DATA    X'0010'          ; 065F 0010  makes the shift a left one  --  read by 05FF
INTTXT2  DATA    X'0B8C'          ; 0660 0B8C  the last four characters of INTTEXT's  --  read by 061C
; WRITE and READ with a format. The format is read as the program goes, not beforehand: FMTNEXT takes
; descriptors, doing H, quotes, X and / itself, until one wants a number, and then the program goes on (TOPROG)
; with its next operation, which is a number's (REALITEM, INTITEM) or the list's end (LISTEND). A number
; done, ITEMDONE goes on with the format if the descriptor's count is used up.
;
; What comes of that (all seen):
; -  The character behind a descriptor is passed over unread, a comma or not: (I3/I3) is one line, and
; (I3,/,I3) two.
; -  A list longer than the format uses the last descriptor again, on the same line, and none before it; the
; wrong one for the item is FT.
; -  A ( inside the format is FD, so there are no groups.
; -  H in a READ is FD: HREAD steps the format's address the wrong way.
WRITE    CLR                      ; 0661 0100
         STW     READING          ; 0662 777F
         LDW     FWRITE           ; 0663 8101
IOSTART  SML     2                ; 0664 0082
         LDX     OPER1            ; 0665 91EA  the unit, and the function
         ORI     *0               ; 0666 C800
         SLC     4                ; 0667 0A54
         STW     LINEUNIT         ; 0668 7778
         SML     2                ; 0669 0082  the format, from the third word of its label's symbol up to the code
         LDX     OPER2            ; 066A 91EB
         LDW     *2               ; 066B 8802
         SLL     1                ; 066C 0A11
         STW     FMTPTR           ; 066D 7106
         LDW     READING          ; 066E 877F  a READ takes a line in first
         SAP                      ; 066F 0810
         JSX     RECORD           ; 0670 2710
J0671    LDW     LINEBEG          ; 0671 8781  the line from its start
         STW     LINEPTR          ; 0672 7751
         CLR                      ; 0673 0100  no item yet
         STW     ITEMED           ; 0674 7771
FMTNEXT  LDW     D1               ; 0675 8520  a count of one
         STW     TIMES            ; 0676 7775
         STW     LEFT             ; 0677 7772
         JSX     FMTCHAR          ; 0678 275C  a count in front?
J0679    SML     2                ; 0679 0082
         JSX     ISDIGIT          ; 067A 236B
J067B    JMP     FMTLET           ; 067B 167F
J067C    JSX     FMTNUM           ; 067C 2739
J067D    STW     TIMES            ; 067D 7775
         STW     LEFT             ; 067E 7772
FMTLET   LDW     CHAR             ; 067F 8104
         STW     DESCR            ; 0680 7105
         JSX     FMTCHAR          ; 0681 275C
J0682    LDW     DESCR            ; 0682 8105
         CLB     X'C8'            ; 0683 07C8  H
         SNE                      ; 0684 0870
         JMP     HFIELD           ; 0685 169C
         CLB     X'A7'            ; 0686 07A7  '
         SNE                      ; 0687 0870
         JMP     QUOTE            ; 0688 16AE
         CLB     X'D8'            ; 0689 07D8  X
         SNE                      ; 068A 0870
         JMP     XFIELD           ; 068B 16B6
         CLB     X'AF'            ; 068C 07AF  /
         SNE                      ; 068D 0870
         JMP     SLASH            ; 068E 16B9
         CLB     X'C9'            ; 068F 07C9  I
         SNE                      ; 0690 0870
         JMP     INTDESC          ; 0691 16CD
         CLB     X'C6'            ; 0692 07C6  F or E
         SEQ                      ; 0693 0860
         CLB     X'C5'            ; 0694 07C5
         SNE                      ; 0695 0870
         JMP     REALDESC         ; 0696 16BD
         JMP     ERRFD            ; 0697 17F6  anything else
READ     LDW     N1               ; 0698 8527
         STW     READING          ; 0699 777F
         LDW     FREAD            ; 069A 8102
         JMP     IOSTART          ; 069B 1664
HFIELD   LDW     READING          ; 069C 877F  the count is how many characters
         SAP                      ; 069D 0810
         JMP     HREAD            ; 069E 16A5
HWRITE   JSX     COUNT            ; 069F 2756
J06A0    JMP     FMTDONE          ; 06A0 1733
J06A1    LDW     CHAR             ; 06A1 8104
         JSX     PUT              ; 06A2 2746
J06A3    JSX     FMTCHAR          ; 06A3 275C
J06A4    JMP     HWRITE           ; 06A4 169F
HREAD    JSX     COUNT            ; 06A5 2756  characters of the line go into the format
J06A6    JMP     FMTDONE          ; 06A6 1733
J06A7    JSX     GET              ; 06A7 2752
J06A8    LDX     FMTPTR           ; 06A8 9106
         STB     *0               ; 06A9 3800
         IXS     1                ; 06AA 0401
         SLL     0                ; 06AB 0A10  not run
         STX     FMTPTR           ; 06AC 6106  up, where the format goes down
         JMP     HREAD            ; 06AD 16A5
QUOTE    LDW     CHAR             ; 06AE 8104  to the next one; two together do not make one
QUOTENXT JSX     PUT              ; 06AF 2746
J06B0    JSX     FMTCHAR          ; 06B0 275C
J06B1    CLB     X'A7'            ; 06B1 07A7
         SEQ                      ; 06B2 0860
         JMP     QUOTENXT         ; 06B3 16AF
         JSX     FMTCHAR          ; 06B4 275C
J06B5    JMP     FMTDONE          ; 06B5 1733
XFIELD   JSX     REPEAT           ; 06B6 27EE
         DATA    X'06A0'          ; 06B7 06A0  the argument of 06B6: LLB of a blank  --  argument 1 of 06B6
J06B8    JMP     FMTDONE          ; 06B8 1733
SLASH    JSX     COUNT            ; 06B9 2756  each prints the line, or reads another
J06BA    JMP     FMTDONE          ; 06BA 1733
J06BB    JSX     RECORD           ; 06BB 2710
J06BC    JMP     SLASH            ; 06BC 16B9
REALDESC LDW     CHAR             ; 06BD 8104  F or E
         CLB     X'C6'            ; 06BE 07C6
         SML     2                ; 06BF 0082
         SNE                      ; 06C0 0870
         JMP     X'0340'          ; 06C1 1340  FF: free form  --  lands at 0B40 = TOPROGF under the selection in force
         SML     1                ; 06C2 0081
         JSX     FMTNUM           ; 06C3 2739  the width
J06C4    STW     WIDTH            ; 06C4 7773
         LDW     CHAR             ; 06C5 8104
         CLB     X'AE'            ; 06C6 07AE
         SEQ                      ; 06C7 0860  a point must be next
         JSX     ERRFD            ; 06C8 27F6  FD  --  not run
         JSX     FMTCHAR          ; 06C9 275C
J06CA    JSX     FMTNUM           ; 06CA 2739  the decimals
J06CB    STW     DECIMALS         ; 06CB 7774
         JMP     TOPROG           ; 06CC 1737
INTDESC  JSX     FMTNUM           ; 06CD 2739
J06CE    STW     WIDTH            ; 06CE 7773
         JMP     TOPROG           ; 06CF 1737
INTITEM  LDW     N1               ; 06D0 8527  an integer
         STW     ITEMED           ; 06D1 7771
         LDW     WIDTH            ; 06D2 8773
         STW     LEFT             ; 06D3 7772
         LDW     READING          ; 06D4 877F
         SAP                      ; 06D5 0810
         JMP     INTREAD          ; 06D6 16E9
         LDW     DESCR            ; 06D7 8105  only I
         CLB     X'C9'            ; 06D8 07C9
         SEQ                      ; 06D9 0860
         JSX     ERRFT            ; 06DA 27F8
         SML     2                ; 06DB 0082  argument 1 of 06DA; run when a skip passes over the JSX
         LDX     OPER1            ; 06DC 91EA  argument 2 of 06DA; run when a skip passes over the JSX
         LDW     *0               ; 06DD 8800  argument 3 of 06DA; run when a skip passes over the JSX
         SML     2                ; 06DE 0082  argument 4 of 06DA; run when a skip passes over the JSX
         JSX     INTTEXT          ; 06DF 2351  argument 5 of 06DA; run when a skip passes over the JSX
; A number too wide loses its first digits, with no error; a width over six prints whatever is in the
; words before the text (both seen).
INTPUT   JSX     COUNT            ; 06E0 2756  the last characters of INTTEXT's six, by the width
J06E1    JMP     ITEMDONE         ; 06E1 172E
J06E2    LDW     INTEND           ; 06E2 86E8
         SUB     LEFT             ; 06E3 B772
         CAX                      ; 06E4 0130
         LDB     *0               ; 06E5 5800
         JSX     PUT              ; 06E6 2746
J06E7    JMP     INTPUT           ; 06E7 16E0
INTEND   DATA    X'171B'          ; 06E8 171B  JMP X'71B'; read by 06E2
; Reading an integer. In a field, blanks and + are passed over anywhere (seen) and a - counts anywhere; any other
; character is a digit by its low four bits (12A45 was read without an error, seen by hand). In free form a
; blank behind the digits ends it.
INTREAD  CLR                      ; 06E9 0100
         STW     TMP5             ; 06EA 7537
INTMINUS STB     TMP6             ; 06EB 3270
INTNEXT  LDW     FREE             ; 06EC 870F
         SAZ                      ; 06ED 0800
         JMP     INTCHAR          ; 06EE 16F1
         JSX     COUNT            ; 06EF 2756
J06F0    JMP     INTDONE          ; 06F0 1706
INTCHAR  JSX     GET              ; 06F1 2752
J06F2    CLB     X'AD'            ; 06F2 07AD
         SNE                      ; 06F3 0870
         JMP     INTMINUS         ; 06F4 16EB
         CLB     X'A0'            ; 06F5 07A0
         SEQ                      ; 06F6 0860
         CLB     X'AB'            ; 06F7 07AB
         SNE                      ; 06F8 0870
         JMP     INTNEXT          ; 06F9 16EC
         LDX     FREE             ; 06FA 970F
         SXE                      ; 06FB 0850
         JMP     INTFREE          ; 06FC 16FF  free form
         JSX     ADDDIGIT         ; 06FD 2765
J06FE    JMP     INTNEXT          ; 06FE 16EC
INTFREE  JSX     ADDDIGIT         ; 06FF 2765
J0700    JSX     GET              ; 0700 2752
J0701    CLB     X'A0'            ; 0701 07A0
         SEQ                      ; 0702 0860  the end of what was read
         CLB     X'20'            ; 0703 0720  not run
         SEQ                      ; 0704 0860
         JMP     INTFREE          ; 0705 16FF  not run
INTDONE  LDW     TMP5             ; 0706 8537
         LDX     TMP6             ; 0707 9538
         IXS     0                ; 0708 0400
         CMP                      ; 0709 0110
         SML     2                ; 070A 0082
         LDX     OPER1            ; 070B 91EA
         STW     *0               ; 070C 7800
         SML     3                ; 070D 0083
         JMP     RDDONE           ; 070E 144F
FREE     DATA    X'0000'          ; 070F 0000  FF was given: numbers in free form  --  written by 0B44; read by 06EC 06FA
; Print the line, or read one of up to 80 characters. X'20' is put behind what was read, to mark the end.
RECORD   STX     RET2             ; 0710 652F  called by 0670 06BB 072B
         LDW     CARDLEN          ; 0711 8103
         LDX     READING          ; 0712 977F
         IXS     0                ; 0713 0400
         JMP     RECLEN           ; 0714 171C
         LDX     LINEPTR          ; 0715 9751  what the line has, in words
         LLB     X'A0'            ; 0716 06A0
         STB     *0               ; 0717 3800
         STB     *1               ; 0718 3801
         CXA                      ; 0719 0140
         SUB     LINEBASE         ; 071A B780
         SRL     1                ; 071B 0A01
RECLEN   STW     LINELEN          ; 071C 777E
         JSX     A0044            ; 071D 2044
         DATA    X'8776'          ; 071E 8776  argument 1 of 071D; LDW X'776'
RECWAIT  LDW     LINEFIOT         ; 071F 8776
         SAP                      ; 0720 0810
         JMP     RECWAIT          ; 0721 171F  not run
         LDX     LINEREAD         ; 0722 977A  the end's mark
         DXS     1                ; 0723 0501
         LLB     X'20'            ; 0724 0620
         STB     *1               ; 0725 3801
         LDW     LINEBEG          ; 0726 8781  the line from its start
         STW     LINEPTR          ; 0727 7751
         JMP     FMTRET           ; 0728 1744
LISTEND  LDW     READING          ; 0729 877F  the list is done: a WRITE prints the line
         SAM                      ; 072A 0820
         JSX     RECORD           ; 072B 2710
LISTEND2 SML     2                ; 072C 0082
         JMP     LISTOUT          ; 072D 134D
ITEMDONE LDW     TIMES            ; 072E 8775  an item is done: is the descriptor to be used again?
         SUB     D1               ; 072F B520
         STW     TIMES            ; 0730 7775
         SAZ                      ; 0731 0800
         JMP     TOPROG           ; 0732 1737
FMTDONE  LDW     CHAR             ; 0733 8104  at the ) the last descriptor stays
         CLB     X'A9'            ; 0734 07A9
         SEQ                      ; 0735 0860
         JMP     FMTNEXT          ; 0736 1675
TOPROG   SML     2                ; 0737 0082
         JMP     TOPROGN          ; 0738 1342
FMTNUM   STX     RET2             ; 0739 652F  a number in the format, from CHAR on  --  called by 067C 06C3 06CA 06CD
         CLR                      ; 073A 0100
         STW     TMP5             ; 073B 7537
         LDW     CHAR             ; 073C 8104
FMTNUM2  SML     2                ; 073D 0082
         JSX     ISDIGIT          ; 073E 236B
J073F    JMP     FMTNUM4          ; 073F 1743
FMTNUM3  JSX     ADDDIGIT         ; 0740 2765
J0741    JSX     FMTCHAR          ; 0741 275C
J0742    JMP     FMTNUM2          ; 0742 173D
FMTNUM4  LDW     TMP5             ; 0743 8537
FMTRET   LDX     RET2             ; 0744 952F
         JMP     *0               ; 0745 1800
PUT      STX     RET2             ; 0746 652F  a character onto the line  --  called by 06A2 06AF 06E6 07A2 07AA 07BE 07C9 07CF 07D6 07D9 07DC 07F4
         LDX     LINEPTR          ; 0747 9751
         STB     *0               ; 0748 3800
PUT2     CXA                      ; 0749 0140
         ADD     D1               ; 074A A520
         STW     LINEPTR          ; 074B 7751
         CMW     LINEMAX          ; 074C F755  133 characters: FW
         SLS                      ; 074D 0840
         JMP     ERRFW            ; 074E 17FA
         LDB     *0               ; 074F 5800
         JMP     FMTRET           ; 0750 1744
LINEPTR  DATA    X'0000'          ; 0751 0000  byte address  --  written by 0672 0727 074B; read by 0715 0747 0753
GET      STX     RET2             ; 0752 652F  the line's next character  --  called by 06A7 06F1 0700
         LDX     LINEPTR          ; 0753 9751
         JMP     PUT2             ; 0754 1749
LINEMAX  DATA    X'194F'          ; 0755 194F  JMP *X'14F'; read by 074C
COUNT    LDW     LEFT             ; 0756 8772  one less to go: past the word behind the call if there was one  --  called by 069F 06A5 06B9 06E0 06EF 07F1 0C2B
         SUB     D1               ; 0757 B520
         STW     LEFT             ; 0758 7772
         SAP                      ; 0759 0810
         JMP     *0               ; 075A 1800
         JMP     *1               ; 075B 1801
FMTCHAR  STX     RET1             ; 075C 652E  the format's next character into CHAR  --  called by 0678 0681 06A3 06B0 06B4 06C9 0741
         LDX     FMTPTR           ; 075D 9106
         CLR                      ; 075E 0100
         DXS     1                ; 075F 0501
         SLL     0                ; 0760 0A10
         LDB     *0               ; 0761 5800
         STW     CHAR             ; 0762 7104
         STX     FMTPTR           ; 0763 6106
         JMP     RETE1            ; 0764 14DD
ADDDIGIT AND     D15              ; 0765 E65B  TMP5 times ten and this digit; over 32767 is FM  --  called by 06FD 06FF 0740
         STW     TMP7             ; 0766 7539
         LDW     TMP5             ; 0767 8537
         SLL     3                ; 0768 0A13
         ADD     TMP5             ; 0769 A537
         ADD     TMP5             ; 076A A537
         ADD     TMP7             ; 076B A539
         STW     TMP5             ; 076C 7537
         SAM                      ; 076D 0820
         JMP     *0               ; 076E 1800
         LLB     X'CD'            ; 076F 06CD
         JMP     ERRF             ; 0770 17FB
ITEMED   DATA    X'0000'          ; 0771 0000  0 when a READ or WRITE has just begun, -1 once an item has come: how much TOPROG2 passes over  --  written by 0674 06D1 0783; read by 0B47
LEFT     DATA    X'0000'          ; 0772 0000  written by 0677 067E 06D3 0758 ...; read by 06E3 0756
WIDTH    DATA    X'0000'          ; 0773 0000  written by 06C4 06CE; read by 06D2 0784 079B 07BF
DECIMALS DATA    X'0000'          ; 0774 0000  written by 06CB; read by 0799 07AF 07B1 07B8 ...
TIMES    DATA    X'0000'          ; 0775 0000  how many times the descriptor is to be used  --  written by 0676 067D 0730; read by 072E
LINEFIOT DATA    X'0C65'          ; 0776 0C65  address, length, unit and function; REWIND and the like use the unit too  --  read by 071F
         DATA    X'077E'          ; 0777 077E
LINEUNIT DATA    X'0000'          ; 0778 0000  written by 0668 0A5B
         DATA    X'0000'          ; 0779 0000
LINEREAD DATA    X'0000'          ; 077A 0000  where the characters read end  --  read by 0722
         DATA    X'0000'          ; 077B 0000
         DATA    X'0000'          ; 077C 0000
         DATA    X'0000'          ; 077D 0000
LINELEN  DATA    X'0001'          ; 077E 0001  written by 071C
READING  DATA    X'0000'          ; 077F 0000  -1 for a READ  --  written by 0662 0699; read by 066E 069C 06D4 0712 ...
LINEBASE DATA    X'18C8'          ; 0780 18C8  two characters before the line  --  JMP *X'C8'; read by 071A
LINEBEG  DATA    X'18CA'          ; 0781 18CA  JMP *X'CA'; read by 0671 0726
REALITEM LDW     N1               ; 0782 8527  a real
         STW     ITEMED           ; 0783 7771
         LDW     WIDTH            ; 0784 8773
         STW     LEFT             ; 0785 7772
         LDW     READING          ; 0786 877F
         SML     2                ; 0787 0082
         SAP                      ; 0788 0810
         JMP     X'03C6'          ; 0789 13C6  a READ  --  lands at 0BC6 = REALREAD under the selection in force
         SML     1                ; 078A 0081  into digits
         JSX     NUMBER           ; 078B 25DA
         LDW     DIGFRST          ; 078C 87E8
         STW     TMP8             ; 078D 753A
         LDW     DESCR            ; 078E 8105  E?
         CLB     X'C5'            ; 078F 07C5
         SNE                      ; 0790 0870
         JMP     EFIELD           ; 0791 17BD
         CLB     X'C6'            ; 0792 07C6  or F?
         SEQ                      ; 0793 0860
         JSX     ERRFT            ; 0794 27F8
; F: blanks, a sign, the digits before the point, the point, noughts for a power below 0, the digits. Past the eight
; there are, noughts. The number was rounded to eight and is cut off, not rounded, at the decimals (seen).
         LDW     POWER            ; 0795 864F  the digits before the point  --  argument 1 of 0794; run when a skip passes over the JSX
         SAP                      ; 0796 0810  argument 2 of 0794; run when a skip passes over the JSX
         CLR                      ; 0797 0100  argument 3 of 0794; run when a skip passes over the JSX
         ADD     D2               ; 0798 A521  argument 4 of 0794; run when a skip passes over the JSX
         ADD     DECIMALS         ; 0799 A774  and with the sign, the point and the decimals, how many blanks?  --  argument 5 of 0794; run when a skip passes over the JSX
         CMP                      ; 079A 0110
         ADD     WIDTH            ; 079B A773
         STW     LEFT             ; 079C 7772
         SAP                      ; 079D 0810
         JSX     ERRFW            ; 079E 27FA  FW
         JSX     REPEAT           ; 079F 27EE  blanks  --  argument 1 of 079E; run when a skip passes over the JSX
         DATA    X'06A0'          ; 07A0 06A0  the argument of 079F: LLB of a blank  --  argument 1 of 079F
J07A1    LDB     NUMTEXT          ; 07A1 548C  the sign
         JSX     PUT              ; 07A2 2746
J07A3    LDW     POWER            ; 07A3 864F  the digits before the point
         SAP                      ; 07A4 0810
         CLR                      ; 07A5 0100
         STW     LEFT             ; 07A6 7772
         JSX     REPEAT           ; 07A7 27EE
         DATA    X'27DE'          ; 07A8 27DE  argument 1 of 07A7; JSX X'7DE'
J07A9    LLB     X'AE'            ; 07A9 06AE  .
         JSX     PUT              ; 07AA 2746
J07AB    LDW     POWER            ; 07AB 864F  noughts for a power below 0, no more than there are decimals
         SAM                      ; 07AC 0820
         CLR                      ; 07AD 0100
         CMP                      ; 07AE 0110
         CMW     DECIMALS         ; 07AF F774
         SLE                      ; 07B0 0890
         LDW     DECIMALS         ; 07B1 8774
         STW     LEFT             ; 07B2 7772
         JSX     REPEAT           ; 07B3 27EE
         DATA    X'06B0'          ; 07B4 06B0  the argument of 07B3: LLB of a nought  --  argument 1 of 07B3
J07B5    LDW     POWER            ; 07B5 864F  the rest of the decimals
         SAM                      ; 07B6 0820
         CLR                      ; 07B7 0100
         ADD     DECIMALS         ; 07B8 A774
         STW     LEFT             ; 07B9 7772
         JSX     REPEAT           ; 07BA 27EE
         DATA    X'27DE'          ; 07BB 27DE  argument 1 of 07BA; JSX X'7DE'
J07BC    JMP     ITEMDONE         ; 07BC 172E
; E: a sign, w-d-6 digits before the point, d behind it, and E with the power. So E14.6 has two digits before
; the point and E24.12 six (seen). A field less than six wider than its decimals is FW (E6.3, seen).
EFIELD   LDB     NUMTEXT          ; 07BD 548C
         JSX     PUT              ; 07BE 2746
J07BF    LDW     WIDTH            ; 07BF 8773  the width, less the decimals and six
         SUB     DECIMALS         ; 07C0 B774
         SUB     D6               ; 07C1 B65A
         STW     LEFT             ; 07C2 7772
         STW     TM10             ; 07C3 753C
         SAP                      ; 07C4 0810
         JSX     ERRFW            ; 07C5 27FA  FW
         JSX     REPEAT           ; 07C6 27EE  argument 1 of 07C5; run when a skip passes over the JSX
         DATA    X'27DE'          ; 07C7 27DE  argument 1 of 07C6; JSX X'7DE'
J07C8    LLB     X'AE'            ; 07C8 06AE  .
         JSX     PUT              ; 07C9 2746
J07CA    LDW     DECIMALS         ; 07CA 8774
         STW     LEFT             ; 07CB 7772
         JSX     REPEAT           ; 07CC 27EE
         DATA    X'27DE'          ; 07CD 27DE  argument 1 of 07CC; JSX X'7DE'
J07CE    LLB     X'C5'            ; 07CE 06C5  E
         JSX     PUT              ; 07CF 2746
J07D0    LDW     POWER            ; 07D0 864F  the power that goes with those digits
         SUB     TM10             ; 07D1 B53C
         SML     2                ; 07D2 0082
         JSX     INTTEXT          ; 07D3 2351
         LDX     INTTXT3          ; 07D4 97ED
         LDB     *0               ; 07D5 5800
         JSX     PUT              ; 07D6 2746
J07D7    LDX     INTTXT3          ; 07D7 97ED
         LDB     *1               ; 07D8 5801
         JSX     PUT              ; 07D9 2746
J07DA    LDX     INTTXT3          ; 07DA 97ED
         LDB     *2               ; 07DB 5802
         JSX     PUT              ; 07DC 2746
J07DD    JMP     ITEMDONE         ; 07DD 172E
         STX     RET2             ; 07DE 652F  REPEAT's argument at 07A8, 07BB, 07C7 and 07CD, run at 07F3  --  DIGIT:
         LDX     TMP8             ; 07DF 953A
         LDB     *0               ; 07E0 5800
         CLB     X'A0'            ; 07E1 07A0
         SNE                      ; 07E2 0870
         JMP     DIGNONE          ; 07E3 17EB
         CLB     X'AD'            ; 07E4 07AD
         SNE                      ; 07E5 0870
         JMP     DIGNONE          ; 07E6 17EB  not run
         IXS     1                ; 07E7 0401
DIGFRST  DATA    X'0C8E'          ; 07E8 0C8E  a skip that never comes to it, and where the digits start  --  read by 078C
         STX     TMP8             ; 07E9 653A
         JMP     FMTRET           ; 07EA 1744
DIGNONE  LLB     X'B0'            ; 07EB 06B0
         JMP     FMTRET           ; 07EC 1744
INTTXT3  DATA    X'1719'          ; 07ED 1719  the last three characters of INTTEXT's  --  JMP X'719'; read by 07D4 07D7 07DA
REPEAT   STX     RET5             ; 07EE 6532  run the instruction behind the call and put a character, LEFT times  --  called by 06B6 079F 07A7 07B3 07BA 07C6 07CC
         LDW     *0               ; 07EF 8800
         STW     REPINS           ; 07F0 77F3
REPEAT2  JSX     COUNT            ; 07F1 2756
J07F2    JMP     EXIT.S           ; 07F2 132C
REPINS   DATA    X'0000'          ; 07F3 0000  run: an instruction stored here; written by 07F0
J07F4    JSX     PUT              ; 07F4 2746
J07F5    JMP     REPEAT2          ; 07F5 17F1
ERRFD    LLB     X'C4'            ; 07F6 06C4  the format is wrong  --  called by 06C8
         JMP     ERRF             ; 07F7 17FB
ERRFT    LLB     X'D4'            ; 07F8 06D4  the item is not of the descriptor's type  --  called by 06DA 0794
         JMP     ERRF             ; 07F9 17FB
ERRFW    LLB     X'D7'            ; 07FA 06D7  the field is too narrow, or the line too long  --  called by 079E 07C5
ERRF     SML     2                ; 07FB 0082
         JMP     ERRFX            ; 07FC 13BF
         DATA    X'0000'          ; 07FD 0000
         DATA    X'0000'          ; 07FE 0000
         DATA    X'0000'          ; 07FF 0000
; The pairs, a fetcher and a jump. The compiler puts out their addresses; it has the functions of these in its
; table of names, and the operators and statements in its code.
OPIADD   DATA    X'0B11'          ; 0800 0B11  +  --  read by 09FC
J0801    JMP     IADD             ; 0801 1050
         DATA    X'0B11'          ; 0802 0B11  -  --  OPISUB:
J0803    JMP     ISUB             ; 0803 1065
         DATA    X'0B11'          ; 0804 0B11  *  --  OPIMUL:
J0805    JMP     IMUL             ; 0805 132D
         DATA    X'0B11'          ; 0806 0B11  /  --  OPIDIV:
J0807    JMP     IDIV             ; 0807 1334
         DATA    X'0B17'          ; 0808 0B17  unary minus  --  OPINEG:
J0809    JMP     INEG             ; 0809 106A
         DATA    X'0B17'          ; 080A 0B17  a store  --  OPISTO:
J080B    JMP     ISTORE           ; 080B 106E
         DATA    X'0B17'          ; 080C 0B17  a store of a real in an integer  --  OPFIX:
OPFIXJ   JMP     FIX              ; 080D 107B
         DATA    X'0B25'          ; 080E 0B25  IFIX  --  OPIFIX:
J080F    JMP     OPFIXJ           ; 080F 100D
         DATA    X'0B17'          ; 0810 0B17  a store of an integer in a real  --  OPFLT:
OPFLTJ   JMP     FLOAT            ; 0811 108D
         DATA    X'0B25'          ; 0812 0B25  FLOAT  --  OPFLOAT:
J0813    JMP     OPFLTJ           ; 0813 1011
         DATA    X'0B17'          ; 0814 0B17  a store of a real  --  OPFSTO:
OPFSTOJ  JMP     FSTORE           ; 0815 1098
         DATA    X'0B11'          ; 0816 0B11  NOT  --  OPNOT:
J0817    JMP     NOT              ; 0817 10B0
         DATA    X'0B0B'          ; 0818 0B0B  IAND  --  OPIAND:
J0819    JMP     IAND             ; 0819 10B4
         DATA    X'0B0B'          ; 081A 0B0B  IEOR  --  OPIEOR:
J081B    JMP     IEOR             ; 081B 10C0
         DATA    X'0B0B'          ; 081C 0B0B  IOR  --  OPIOR:
J081D    JMP     IOR              ; 081D 10C3
         DATA    X'0B11'          ; 081E 0B11  IABS  --  OPIABS:
J081F    JMP     IABS             ; 081F 10C6
         DATA    X'0B25'          ; 0820 0B25  ABS  --  OPABS:
J0821    JMP     ABS              ; 0821 10CB
         DATA    X'0B17'          ; 0822 0B17  unary minus of a real  --  OPFNEG:
OPFNEGJ  JMP     FNEG             ; 0823 10D0
         DATA    X'0B27'          ; 0824 0B27  ISIGN  --  OPISIGN:
J0825    JMP     ISIGN            ; 0825 10E6
         DATA    X'0B27'          ; 0826 0B27  SIGN  --  OPSIGN:
J0827    JMP     SIGN             ; 0827 10EE
         DATA    X'0829'          ; 0828 0829  no operands, so the pair's first word is its own second's address  --  OPSTOP:
J0829    JMP     STOP             ; 0829 10F6
         DATA    X'082B'          ; 082A 082B  OPPAUSE:
J082B    JMP     PAUSE            ; 082B 10FF
         DATA    X'082D'          ; 082C 082D  ISWCH  --  OPISWCH:
J082D    JMP     ISWCH            ; 082D 110D
         DATA    X'0B17'          ; 082E 0B17  a DO begins  --  OPDO:
J082F    JMP     DO               ; 082F 111A
         DATA    X'0B0B'          ; 0830 0B0B  a DO's test  --  OPDOTEST:
J0831    JMP     DOTEST           ; 0831 111E
         DATA    X'0B1D'          ; 0832 0B1D  GO TO  --  OPGOTO:
OPGOTOJ  JMP     GOTO             ; 0833 1140
         DATA    X'0B1D'          ; 0834 0B1D  a jump the compiler makes  --  OPJUMP:
J0835    JMP     JUMP             ; 0835 114B
         DATA    X'0B1D'          ; 0836 0B1D  GO TO (...), I  --  OPCGOTO:
J0837    JMP     CGOTO            ; 0837 114E
         DATA    X'0B1D'          ; 0838 0B1D  IF on an integer  --  OPIIF:
J0839    JMP     IIF              ; 0839 1165
         DATA    X'0B1D'          ; 083A 0B1D  IF on a real  --  OPRIF:
J083B    JMP     RIF              ; 083B 1175
         DATA    X'0B11'          ; 083C 0B11  one subscript  --  OPSUB1:
J083D    JMP     SUB1             ; 083D 1178
         DATA    X'0B0B'          ; 083E 0B0B  two  --  OPSUB2:
J083F    JMP     SUB2             ; 083F 119B
         DATA    X'0B17'          ; 0840 0B17  CALL  --  OPCALL:
J0841    JMP     CALL             ; 0841 11CF
OPENTRY  LDX     OPADR            ; 0842 91E9  a subroutine's entry: CALL runs this word as an instruction
         JMP     ENTRY            ; 0843 1208
         DATA    X'0B1D'          ; 0844 0B1D  a function the library does not have  --  OPEXT:
J0845    JMP     EXTFUN           ; 0845 1222
         DATA    X'0B1D'          ; 0846 0B1D  RETURN  --  OPRETURN:
J0847    JMP     RETURN           ; 0847 1248
         DATA    X'0B17'          ; 0848 0B17  REWIND, BACKSPACE, ENDFILE  --  OPTAPE:
         JMP     TAPE             ; 0849 1257  to TAPE  --  not run
         DATA    X'0B11'          ; 084A 0B11  an integer to an integer power  --  OPIPOW:
J084B    JMP     IPOW             ; 084B 1262
         DATA    X'0B11'          ; 084C 0B11  a real to an integer power  --  OPRIPOW:
J084D    JMP     RIPOW            ; 084D 1289
         DATA    X'0B11'          ; 084E 0B11  a real to a real power  --  OPRPOW:
J084F    JMP     RPOW             ; 084F 12A8
IADD     LDX     OPER2            ; 0850 91EB  no overflow is noticed: 32767+1 is -32768 (seen)
         LDW     *0               ; 0851 8800
         LDX     OPER3            ; 0852 91EC
         ADD     *0               ; 0853 A800
STORE3   LDX     OPER1            ; 0854 91EA  A is the result of three operands
         STW     *0               ; 0855 7800
         LDX     OPADR            ; 0856 91E9  print it?
         DXS     0                ; 0857 0500
         JMP     PAST3            ; 0858 1302
         LDX     TRACEV           ; 0859 92D3
         DXS     0                ; 085A 0500
         JMP     PAST3            ; 085B 1302
         LDX     PC               ; 085C 91E8
         DXS     4                ; 085D 0504
STORE3T  STX     PC               ; 085E 61E8
         JSX     INTTEXT          ; 085F 2351  as six characters
         JSX     PRINTN           ; 0860 23A4
         DATA    X'0B8B'          ; 0861 0B8B  argument 1 of 0860
         DATA    X'0003'          ; 0862 0003  argument 2 of 0860
NEXTOP   LDX     PC               ; 0863 91E8  called by 0084
         JMP     NEXT             ; 0864 1305
ISUB     LDX     OPER2            ; 0865 91EB
         LDW     *0               ; 0866 8800
         LDX     OPER3            ; 0867 91EC
         SUB     *0               ; 0868 B800
         JMP     STORE3           ; 0869 1054
INEG     LDX     OPER2            ; 086A 91EB
INEG2    LDW     *0               ; 086B 8800
         CMP                      ; 086C 0110
         JMP     STORE2           ; 086D 1070
ISTORE   LDX     OPER2            ; 086E 91EB
ISTORE2  LDW     *0               ; 086F 8800
STORE2   LDX     OPER1            ; 0870 91EA  A is the result of two
         STW     *0               ; 0871 7800
         LDX     OPADR            ; 0872 91E9
         DXS     0                ; 0873 0500
         JMP     PAST2            ; 0874 12FF
         LDX     TRACEV           ; 0875 92D3
         DXS     0                ; 0876 0500
         JMP     PAST2            ; 0877 12FF
         LDX     PC               ; 0878 91E8
         DXS     3                ; 0879 0503
         JMP     STORE3T          ; 087A 105E
FIX      LDX     OPER2            ; 087B 91EB  shift by the exponent: -3.7 becomes -4, and 40000. becomes 20000 (seen)
         LDW     *0               ; 087C 8800
         AND     LOWBYTE          ; 087D E4F5
         SUB     D128B            ; 087E B2C0
         SAP                      ; 087F 0810
         JMP     FIXZERO          ; 0880 108A
         CMP                      ; 0881 0110  under 1 is 0
         ADD     D15B             ; 0882 A242
         SAP                      ; 0883 0810
         CLR                      ; 0884 0100
         ORI     SRAWORD          ; 0885 C08C
         STW     FIXSHIFT         ; 0886 7088
         LDW     *1               ; 0887 8801
FIXSHIFT DATA    X'0000'          ; 0888 0000  run: an instruction stored here; written by 0886
         JMP     STORE2           ; 0889 1070
FIXZERO  CLR                      ; 088A 0100
         JMP     STORE2           ; 088B 1070
SRAWORD  DATA    X'0900'          ; 088C 0900  read by 0885
FLOAT    LDX     OPER2            ; 088D 91EB
         STX     FLTARG           ; 088E 6091
         SML     1                ; 088F 0081
         JSX     FLT              ; 0890 25CC
FLTARG   DATA    X'8000'          ; 0891 8000  argument 1 of 0890; LDW 0; written by 088E
J0892    LDX     OPER1            ; 0892 91EA
         STX     FLTRES           ; 0893 6096
         SML     1                ; 0894 0081
         JSX     FST              ; 0895 24CA
FLTRES   DATA    X'8000'          ; 0896 8000  argument 1 of 0895; LDW 0; written by 0893
J0897    JMP     FTRACE           ; 0897 10A4
FSTORE   LDX     OPER2            ; 0898 91EB
FSTORE2  LDW     *2               ; 0899 8802
         STW     FTEMP2           ; 089A 72C4
         LDW     *1               ; 089B 8801
         STW     FTEMP            ; 089C 72C3
         LDW     *0               ; 089D 8800
         LDX     OPER1            ; 089E 91EA
         STW     *0               ; 089F 7800
         LDW     FTEMP            ; 08A0 82C3
         STW     *1               ; 08A1 7801
         LDW     FTEMP2           ; 08A2 82C4
         STW     *2               ; 08A3 7802
FTRACE   LDW     TRACEV           ; 08A4 82D3  print the real just stored?
         SAM                      ; 08A5 0820
         JMP     PAST2            ; 08A6 12FF
         LDW     OPADR            ; 08A7 81E9
         SAM                      ; 08A8 0820
         JMP     PAST2            ; 08A9 12FF
         SML     1                ; 08AA 0081
         JSX     NUMBER           ; 08AB 25DA
         JSX     PRINTN           ; 08AC 23A4
         DATA    X'0646'          ; 08AD 0646  argument 1 of 08AC
         DATA    X'0007'          ; 08AE 0007  argument 2 of 08AC
         JMP     PAST2            ; 08AF 12FF
NOT      LDX     OPER3            ; 08B0 91EC  the functions of one argument have it at OPER3, behind the count and the result
         LDW     *0               ; 08B1 8800
         INV                      ; 08B2 0120
         JMP     FUNDONE          ; 08B3 1116
IAND     LDW     ANDWORD          ; 08B4 80BF  the instruction of the three is planted
LOGIC    STW     LOGINS           ; 08B5 70B9
         LDX     OPER4            ; 08B6 91ED
         LDW     *0               ; 08B7 8800
         LDX     OPER3            ; 08B8 91EC
LOGINS   DATA    X'0000'          ; 08B9 0000  run: an instruction stored here; written by 08B5
         LDX     OPER2            ; 08BA 91EB
         STW     *0               ; 08BB 7800
PAST4    LDX     PC               ; 08BC 91E8  past four operands
         DXS     5                ; 08BD 0505
         JMP     SETPC            ; 08BE 1304
ANDWORD  DATA    X'E800'          ; 08BF E800  AND *0; read by 08B4
IEOR     LDW     EORWORD          ; 08C0 80C2
         JMP     LOGIC            ; 08C1 10B5
EORWORD  DATA    X'D800'          ; 08C2 D800  ORE *0; read by 08C0
IOR      LDW     IORWORD          ; 08C3 80C5
         JMP     LOGIC            ; 08C4 10B5
IORWORD  DATA    X'C800'          ; 08C5 C800  ORI *0; read by 08C3
IABS     LDX     OPER3            ; 08C6 91EC
         LDW     *0               ; 08C7 8800
         SAP                      ; 08C8 0810
         CMP                      ; 08C9 0110
         JMP     FUNDONE          ; 08CA 1116
ABS      LDX     OPER2            ; 08CB 91EB  a store, or a store of the negative
         LDW     *1               ; 08CC 8801
         SAM                      ; 08CD 0820
         JMP     OPFSTOJ          ; 08CE 1015
         JMP     OPFNEGJ          ; 08CF 1023
FNEG     LDX     OPER2            ; 08D0 91EB
FNEG2    LDW     *2               ; 08D1 8802
         CMP                      ; 08D2 0110
         SAM                      ; 08D3 0820
         JMP     FNEGZERO         ; 08D4 10E2
         AND     M15              ; 08D5 E219
         STW     FTEMP2           ; 08D6 72C4
         LDW     *1               ; 08D7 8801
         INV                      ; 08D8 0120
FNEG3    STW     FTEMP            ; 08D9 72C3
         LDW     *0               ; 08DA 8800
         LDX     OPER1            ; 08DB 91EA
         STW     *0               ; 08DC 7800
         LDW     FTEMP            ; 08DD 82C3
         STW     *1               ; 08DE 7801
         LDW     FTEMP2           ; 08DF 82C4
         STW     *2               ; 08E0 7802
         JMP     PAST2            ; 08E1 12FF
FNEGZERO STW     FTEMP2           ; 08E2 72C4
         LDW     *1               ; 08E3 8801
         CMP                      ; 08E4 0110
         JMP     FNEG3            ; 08E5 10D9
ISIGN    JSX     SKIPCNT          ; 08E6 2329  the first argument, negated if the signs differ
J08E7    LDX     OPER2            ; 08E7 91EB
         LDW     *0               ; 08E8 8800
         LDX     OPER3            ; 08E9 91EC
         ORE     *0               ; 08EA D800
         SAM                      ; 08EB 0820
         JMP     ISTORE2          ; 08EC 106F
         JMP     INEG2            ; 08ED 106B
SIGN     JSX     SKIPCNT          ; 08EE 2329
J08EF    LDX     OPER2            ; 08EF 91EB
         LDW     *1               ; 08F0 8801
         LDX     OPER3            ; 08F1 91EC
         ORE     *1               ; 08F2 D801
         SAM                      ; 08F3 0820
         JMP     FSTORE2          ; 08F4 1099
         JMP     FNEG2            ; 08F5 10D1
STOP     JSX     PRINT2           ; 08F6 2390  prints the STOP at 0A46 and the four characters behind the operation
         DATA    X'0A46'          ; 08F7 0A46  argument 1 of 08F6
         LDW     PC               ; 08F8 81E8  the characters
         SUB     TWO              ; 08F9 B287
         STW     STOPTEXT         ; 08FA 70FC
         JSX     PRINT2           ; 08FB 2390
STOPTEXT DATA    X'8000'          ; 08FC 8000  argument 1 of 08FB; LDW 0; written by 08FA
LEAVE    SML     0                ; 08FD 0080  to PTIOS's loader, by its X'40'
         JMP     A0040            ; 08FE 1040
PAUSE    JSX     PRINT2           ; 08FF 2390  the same with PAUS, then waits for SENSE 3 up and down (seen)
         DATA    X'0A44'          ; 0900 0A44  argument 1 of 08FF
         LDW     PC               ; 0901 81E8
         SUB     TWO              ; 0902 B287
         STW     PAUSTEXT         ; 0903 7105
         JSX     PRINT2           ; 0904 2390
PAUSTEXT DATA    X'8000'          ; 0905 8000  argument 1 of 0904; LDW 0; written by 0903
PAUSUP   SS3                      ; 0906 08F0
         JMP     PAUSDOWN         ; 0907 1109
         JMP     PAUSUP           ; 0908 1106  not run
PAUSDOWN SS3                      ; 0909 08F0
         JMP     PAUSDOWN         ; 090A 1109  not run
         JMP     PAST2            ; 090B 12FF
PRTLEN   DATA    X'0000'          ; 090C 0000  written by 0BA8
ISWCH    LDX     OPER3            ; 090D 91EC  1 if the SENSE switch of this number is up; the instruction that looks is planted
         LDW     *0               ; 090E 8800
         AND     THREE            ; 090F E288
         SLL     4                ; 0910 0A14
         ADD     SENSWORD         ; 0911 A119
         STW     SENSINS          ; 0912 7114
         CLR                      ; 0913 0100
SENSINS  DATA    X'0000'          ; 0914 0000  run: an instruction stored here; written by 0912
         LDW     ONE              ; 0915 8241  behind the skip planted at 0914  --  not run
FUNDONE  LDX     OPER2            ; 0916 91EB  A is the result of a function
         STW     *0               ; 0917 7800
         JMP     PAST3            ; 0918 1302
SENSWORD DATA    X'08C0'          ; 0919 08C0  read by 0911
DO       JSX     SKIPCNT          ; 091A 2329  past the test, so a loop is gone through once at least; its first value is stored already
J091B    LDX     OPER2            ; 091B 91EB
         LDW     *0               ; 091C 8800
         JMP     DOMORE           ; 091D 1128
; A DO's test, which stands at its end: the variable, the step, the limit, and where to go when done. The step is
; added and the loop is done when the variable is over the limit; a step below 0 is not told apart.
DOTEST   LDX     OPER1            ; 091E 91EA
         LDW     *0               ; 091F 8800
         LDX     OPER2            ; 0920 91EB
         ADD     *0               ; 0921 A800
         LDX     OPER1            ; 0922 91EA
         STW     *0               ; 0923 7800
         LDX     OPER3            ; 0924 91EC
         CMW     *0               ; 0925 F800
         SLE                      ; 0926 0890
         JMP     DODONE           ; 0927 1137
DOMORE   LDX     TRACEC           ; 0928 92D4
         DXS     0                ; 0929 0500
         JMP     PAST4            ; 092A 10BC
         LDX     PC               ; 092B 91E8  C: DO and the variable's value
         DXS     5                ; 092C 0505
         STX     PC               ; 092D 61E8
         LDX     DOTEXT           ; 092E 9136
         STX     TRACETXT         ; 092F 638A
TRACE    JSX     INTTEXT          ; 0930 2351  two letters and a number
         JSX     PRINTN           ; 0931 23A4
         DATA    X'0B8A'          ; 0932 0B8A  argument 1 of 0931
         DATA    X'0004'          ; 0933 0004  argument 2 of 0931
         LDX     PC               ; 0934 91E8
         JMP     SETPC            ; 0935 1304
DOTEXT   DATA    X'C4CF'          ; 0936 C4CF  'DO'; read by 092E
DODONE   LDX     OPER4            ; 0937 91ED
         LDW     TRACEC           ; 0938 82D4
         SAM                      ; 0939 0820
         JMP     SETPC            ; 093A 1304
         JSX     PRINTN           ; 093B 23A4  C: **
         DATA    X'0AC9'          ; 093C 0AC9  argument 1 of 093B
         DATA    X'0001'          ; 093D 0001  argument 2 of 093B
         LDX     OPER4            ; 093E 91ED
         JMP     SETPC            ; 093F 1304
GOTO     LDW     GOTEXT           ; 0940 814D
         STW     TRACETXT         ; 0941 738A
         LDX     OPER1            ; 0942 91EA
GOLABEL  LDX     *2               ; 0943 9802  to the address in the label's symbol
         LDW     TRACEC           ; 0944 82D4
         SAM                      ; 0945 0820
         JMP     SETPC            ; 0946 1304
         STX     PC               ; 0947 61E8  C: GO and the label's number
         LDX     OPER1            ; 0948 91EA
         LDW     *1               ; 0949 8801
         JMP     TRACE            ; 094A 1130
JUMP     LDX     OPER1            ; 094B 91EA
         JMP     SETPC            ; 094C 1304
GOTEXT   DATA    X'C7CF'          ; 094D C7CF  'GO'; read by 0940
CGOTO    LDW     PC               ; 094E 81E8  out of range takes the first label or the last (seen)
         SUB     OPER1            ; 094F B1EA
         CAX                      ; 0950 0130
         DXS     1                ; 0951 0501
CGCHAIN  LDX     *0               ; 0952 9800
         IXS     0                ; 0953 0400
         JMP     CGCHAIN          ; 0954 1152  not run
         LDW     *0               ; 0955 8800
         CMW     ZERO             ; 0956 F23D
         SGR                      ; 0957 0880
         LDW     ONE              ; 0958 8241
         SUB     OPER1            ; 0959 B1EA
         CMW     ZERO             ; 095A F23D
         SLS                      ; 095B 0840
         LDW     MINUS1           ; 095C 8243
         ADD     OPER1            ; 095D A1EA
         CMP                      ; 095E 0110
         ADD     PC               ; 095F A1E8
         CAX                      ; 0960 0130
         DXS     1                ; 0961 0501
         LDX     *0               ; 0962 9800
         STX     OPER1            ; 0963 61EA
         JMP     OPGOTOJ          ; 0964 1033
IIF      LDX     OPER1            ; 0965 91EA  the labels in order for below, at and above 0
         LDW     *0               ; 0966 8800
IFTEST   LDX     IFTEXT           ; 0967 9174
         STX     TRACETXT         ; 0968 638A
         LDX     PC               ; 0969 91E8
         DXS     4                ; 096A 0504
         SAZ                      ; 096B 0800
         JMP     IFSIGN           ; 096C 116F
         LDX     *1               ; 096D 9801
         JMP     IFGO             ; 096E 1172
IFSIGN   SAM                      ; 096F 0820
         DXS     2                ; 0970 0502
         LDX     *2               ; 0971 9802
IFGO     STX     OPER1            ; 0972 61EA
         JMP     GOLABEL          ; 0973 1143
IFTEXT   DATA    X'C9C6'          ; 0974 C9C6  'IF'; read by 0967
RIF      LDX     OPER1            ; 0975 91EA  by the high word of the fraction
         LDW     *1               ; 0976 8801
         JMP     IFTEST           ; 0977 1167
; A subscript, or two. The address of the element goes into the result, a temporary the compiler marks as an
; address. A subscript over its dimension prints SO, and one under 1 prints SU; the first element is used, and
; the program goes on (all seen). With two, either being wrong gives the first element.
SUB1     LDX     OPER1            ; 0978 91EA
         LDW     *0               ; 0979 8800
         LDX     OPER2            ; 097A 91EB
         CMW     *4               ; 097B F804
         SLE                      ; 097C 0890
         JMP     SUB1OVER         ; 097D 1193
         SUB     ONE              ; 097E B241
         SAP                      ; 097F 0810
         JMP     SUB1UNDR         ; 0980 1198
         STW     ELEMENT          ; 0981 72C2
         LDX     *0               ; 0982 9800  three words to a real
         SLLD    4                ; 0983 0A34
         DXS     0                ; 0984 0500
         JMP     SUB1ADR          ; 0985 118A
         LDW     ELEMENT          ; 0986 82C2
         SLL     1                ; 0987 0A11
         ADD     ELEMENT          ; 0988 A2C2
         STW     ELEMENT          ; 0989 72C2
SUB1ADR  LDX     OPER2            ; 098A 91EB
         LDW     *3               ; 098B 8803
         CAX                      ; 098C 0130
         SAP                      ; 098D 0810  an array in COMMON has the address of its address
         LDW     *0               ; 098E 8800
         ADD     ELEMENT          ; 098F A2C2
         LDX     OPER3            ; 0990 91EC
         STW     *0               ; 0991 7800
         JMP     PAST3            ; 0992 1302
SUB1OVER JSX     PRINT2           ; 0993 2390
         DATA    X'0ABE'          ; 0994 0ABE  argument 1 of 0993
SUB1FRST CLR                      ; 0995 0100
         STW     ELEMENT          ; 0996 72C2
         JMP     SUB1ADR          ; 0997 118A
SUB1UNDR JSX     PRINT2           ; 0998 2390
         DATA    X'0AC5'          ; 0999 0AC5  argument 1 of 0998
         JMP     SUB1FRST         ; 099A 1195
SUB2     LDX     OPER1            ; 099B 91EA
         LDW     *0               ; 099C 8800
         LDX     OPER3            ; 099D 91EC
         CMW     *5               ; 099E F805
         IXS     4                ; 099F 0404
BLANKZER DATA    X'A0B0'          ; 09A0 A0B0  the characters blank and nought, which INTTEXT uses; here a no-operation  --  ' 0'; read by 0B87
         STX     SUB2DIM          ; 09A1 61A8
         SLE                      ; 09A2 0890
         JMP     SUB2OVER         ; 09A3 11C7
         SUB     ONE              ; 09A4 B241
         SAP                      ; 09A5 0810
         JMP     SUB2UNDR         ; 09A6 11CC
         JSX     IMULT            ; 09A7 23B0
SUB2DIM  DATA    X'8000'          ; 09A8 8000  argument 1 of 09A7; LDW 0; written by 09A1
         STW     ELEMENT          ; 09A9 72C2
         LDX     OPER2            ; 09AA 91EB
         LDW     *0               ; 09AB 8800
         LDX     OPER3            ; 09AC 91EC
         CMW     *4               ; 09AD F804
         SLE                      ; 09AE 0890
         JMP     SUB2OVER         ; 09AF 11C7
         SUB     ONE              ; 09B0 B241
         SAP                      ; 09B1 0810
         JMP     SUB2UNDR         ; 09B2 11CC
         ADD     ELEMENT          ; 09B3 A2C2
         STW     ELEMENT          ; 09B4 72C2
         LDX     OPER3            ; 09B5 91EC
         LDX     *0               ; 09B6 9800
         SLLD    4                ; 09B7 0A34
         DXS     0                ; 09B8 0500
         JMP     SUB2ADR          ; 09B9 11BE
         LDW     ELEMENT          ; 09BA 82C2
         SLL     1                ; 09BB 0A11
         ADD     ELEMENT          ; 09BC A2C2
         STW     ELEMENT          ; 09BD 72C2
SUB2ADR  LDX     OPER3            ; 09BE 91EC
         LDW     *3               ; 09BF 8803
         CAX                      ; 09C0 0130
         SAP                      ; 09C1 0810
         LDW     *0               ; 09C2 8800  not run
         ADD     ELEMENT          ; 09C3 A2C2
         LDX     OPER4            ; 09C4 91ED
         STW     *0               ; 09C5 7800
         JMP     PAST4            ; 09C6 10BC
SUB2OVER JSX     PRINT2           ; 09C7 2390
         DATA    X'0ABE'          ; 09C8 0ABE  argument 1 of 09C7
SUB2FRST CLR                      ; 09C9 0100
         STW     ELEMENT          ; 09CA 72C2
         JMP     SUB2ADR          ; 09CB 11BE
SUB2UNDR JSX     PRINT2           ; 09CC 2390
         DATA    X'0AC5'          ; 09CD 0AC5  argument 1 of 09CC
         JMP     SUB2FRST         ; 09CE 11C9
; A subroutine never compiled is not noticed: nothing has put its address into the symbol, and the machine runs
; off into whatever is there (seen by hand: a HLT at 60E1).
CALL     LDW     TRACEC           ; 09CF 82D4  run the word at the subroutine's address as an operation: OPENTRY's or MACHSUB
         SAM                      ; 09D0 0820
         JMP     CALLGO           ; 09D1 11E3
         LDX     OPER1            ; 09D2 91EA  C: CALL and the name
         LDW     *0               ; 09D3 8800
         SRCD    8                ; 09D4 0A68
         LLB     X'A0'            ; 09D5 06A0
         SLCD    8                ; 09D6 0A78
         STW     INTBUF2          ; 09D7 738C
         LDW     *1               ; 09D8 8801
         STW     INTBUF3          ; 09D9 738D
         LDW     *2               ; 09DA 8802
         STW     INTBUF4          ; 09DB 738E
         LDW     CALLTXT          ; 09DC 8255
         STW     TRACETXT         ; 09DD 738A
         LDW     CALLTXT2         ; 09DE 8256
         STW     INTBUF           ; 09DF 738B
         JSX     PRINTN           ; 09E0 23A4
         DATA    X'0B8A'          ; 09E1 0B8A  argument 1 of 09E0
         DATA    X'0005'          ; 09E2 0005  argument 2 of 09E0
CALLGO   LDX     OPER1            ; 09E3 91EA
         LDX     *3               ; 09E4 9803
         STX     OPADR            ; 09E5 61E9
         LDX     *0               ; 09E6 9800
         JMP     *0               ; 09E7 1800
PC       DATA    X'0000'          ; 09E8 0000  written by 085E 092D 0947 09F3 ...; read by 00AF 00BC 00C8 00EA ...
OPADR    DATA    X'0000'          ; 09E9 0000  the pair's address, or a subroutine's entry  --  written by 09E5 0A05 0A2A 0A3E ...; read by 00AB 00D4 00E6 0842 ...
OPER1    DATA    X'0000'          ; 09EA 0000  the operands' addresses, the word below the operation first  --  written by 00DE 0963 0972 0B22; read by 05DC 0665 06DC 070B ...
OPER2    DATA    X'0000'          ; 09EB 0000  written by 09F9 0A30 0A32 0B1C ...; read by 066A 0850 0865 086A ...
OPER3    DATA    X'0000'          ; 09EC 0000  written by 0A10 0A25 0A36 0A7C ...; read by 0852 0867 08B0 08B8 ...
OPER4    DATA    X'0000'          ; 09ED 0000  written by 09F2 09FD 0A75 0A82 ...; read by 08B6 0937 093E 09C4 ...
; Put the addresses of a CALL's arguments into the words behind a machine-code subroutine's first, set PC past the
; CALL, and go on behind the words (seen by hand).
SUBMACH  LDW     PC               ; 09EE 81E8  from 0100 (seen by hand)  --  not run
         SUB     TWO              ; 09EF B287  behind 09EE  --  not run
         SUB     OPER2            ; 09F0 B1EB  behind 09EF  --  not run
         SUB     ONE              ; 09F1 B241  behind 09F0  --  not run
         STW     OPER4            ; 09F2 71ED  behind 09F1  --  not run
         STW     PC               ; 09F3 71E8  behind 09F2  --  not run
SUBMNEXT LDX     OPER2            ; 09F4 91EB  from 0A07  --  not run
         DXS     1                ; 09F5 0501  behind 09F4  --  not run
         JMP     SUBMARG          ; 09F6 11F9  a branch to 09F9  --  not run
         LDX     OPADR            ; 09F7 91E9  the skip of 09F5  --  not run
         JMP     *1               ; 09F8 1801  behind 09F7, to the subroutine  --  not run
SUBMARG  STX     OPER2            ; 09F9 61EB  from 09F6  --  not run
         LDX     OPER4            ; 09FA 91ED  behind 09F9  --  not run
         IXS     1                ; 09FB 0401  behind 09FA  --  not run
TOPBIT   LDW     OPIADD           ; 09FC 8000  an LDW in passing  --  not run; read by 0AE4 0BB9
         STX     OPER4            ; 09FD 61ED  behind 09FC  --  not run
         LDX     *0               ; 09FE 9800  behind 09FD  --  not run
         IXS     0                ; 09FF 0400  behind 09FE  --  not run
         LDX     *0               ; 0A00 9800  behind 09FF  --  not run
         CXA                      ; 0A01 0140  behind 0A00  --  not run
         LDX     OPADR            ; 0A02 91E9  behind 0A01  --  not run
         IXS     1                ; 0A03 0401  behind 0A02  --  not run
         SLL     0                ; 0A04 0A10  behind 0A03  --  not run
         STX     OPADR            ; 0A05 61E9  behind 0A04  --  not run
         STW     *0               ; 0A06 7800  behind 0A05  --  not run
         JMP     SUBMNEXT         ; 0A07 11F4  behind 0A06  --  not run
; A subroutine's entry is OPENTRY, with the count of its parameters and the address to go back to in the two words
; above, and below it a word for each parameter, which gets the argument's address. A CALL with another count is
; MS (seen).
ENTRY    LDW     *1               ; 0A08 8801
         CMW     OPER2            ; 0A09 F1EB
         SEQ                      ; 0A0A 0860
         JMP     ERRMS            ; 0A0B 13BD
         CMP                      ; 0A0C 0110  where to go back to
         ADD     PC               ; 0A0D A1E8
         SUB     THREE            ; 0A0E B288
         STW     *2               ; 0A0F 7802
         STW     OPER3            ; 0A10 71EC
ARGNEXT  LDX     OPER2            ; 0A11 91EB
         DXS     1                ; 0A12 0501
         JMP     ARGPUT           ; 0A13 1232
         LDW     OPADR            ; 0A14 81E9  on to the subroutine's first operation
         AND     M15              ; 0A15 E219
         SUB     ONE              ; 0A16 B241
         CAX                      ; 0A17 0130
         JMP     SETPC            ; 0A18 1304
M15      DATA    X'7FFF'          ; 0A19 7FFF  STW *X'7FF'; read by 08D5 0A15 0A70
PRTFIOT  DATA    X'0B8A'          ; 0A1A 0B8A  PRINTN's  --  written by 0BA6; read by 0BAB
         DATA    X'090C'          ; 0A1B 090C
         DATA    X'003E'          ; 0A1C 003E
         DATA    X'0000'          ; 0A1D 0000
         DATA    X'0000'          ; 0A1E 0000
         DATA    X'0000'          ; 0A1F 0000
         DATA    X'0000'          ; 0A20 0000
         DATA    X'0000'          ; 0A21 0000
; A function the compiler did not know. It goes to the address in the symbol as to a subroutine, the result being
; counted as an argument, but the compiler can make no such function: here it is always MS (seen: TANH).
EXTFUN   LDW     PC               ; 0A22 81E8
         SUB     OPER1            ; 0A23 B1EA
         SUB     TWO              ; 0A24 B287
         STW     OPER3            ; 0A25 71EC
         CAX                      ; 0A26 0130
         SUB     ONE              ; 0A27 B241
         LDX     *0               ; 0A28 9800
         LDX     *3               ; 0A29 9803
         STX     OPADR            ; 0A2A 61E9
         STW     *2               ; 0A2B 7802
         LDW     *1               ; 0A2C 8801
         CMW     OPER1            ; 0A2D F1EA
         SEQ                      ; 0A2E 0860
         JMP     ERRMS            ; 0A2F 13BD
         STW     OPER2            ; 0A30 71EB  not run
         JMP     ARGNEXT          ; 0A31 1211  not run
ARGPUT   STX     OPER2            ; 0A32 61EB
         LDX     OPER3            ; 0A33 91EC
         IXS     1                ; 0A34 0401
MSTEXT   DATA    X'CDD3'          ; 0A35 CDD3  an SXE in passing, and the message MS  --  'MS'; read by 0BBD
         STX     OPER3            ; 0A36 61EC
         LDX     *0               ; 0A37 9800
         IXS     0                ; 0A38 0400
         LDX     *0               ; 0A39 9800
         CXA                      ; 0A3A 0140
         LDX     OPADR            ; 0A3B 91E9
         DXS     1                ; 0A3C 0501
ZERO     DATA    X'0000'          ; 0A3D 0000  an SLL 0 in passing, and 0  --  read by 0956 095A 0B52
         STX     OPADR            ; 0A3E 61E9
         STW     *0               ; 0A3F 7800
         JMP     ARGNEXT          ; 0A40 1211
ONE      DATA    X'0001'          ; 0A41 0001  read by 0915 0958 097E 09A4 ...
D15B     DATA    X'000F'          ; 0A42 000F  read by 0882 0BDD 0C17 0C1C
MINUS1   DATA    X'FFFF'          ; 0A43 FFFF  CMW *X'7FF'; read by 095C 0C5D
         DATA    X'D0C1'          ; 0A44 D0C1  PAUSTXT: 'PA'
         DATA    X'D5D3'          ; 0A45 D5D3  'US'
         DATA    X'D3D4'          ; 0A46 D3D4  STOPTXT: 'ST'
         DATA    X'CFD0'          ; 0A47 CFD0  'OP'
RETURN   LDX     OPER1            ; 0A48 91EA
         LDX     *2               ; 0A49 9802
         LDW     TRACEC           ; 0A4A 82D4
         SAM                      ; 0A4B 0820
         JMP     SETPC            ; 0A4C 1304
         STX     PC               ; 0A4D 61E8  C: RETURN
         JSX     PRINTN           ; 0A4E 23A4
         DATA    X'0A52'          ; 0A4F 0A52  argument 1 of 0A4E
         DATA    X'0003'          ; 0A50 0003  argument 2 of 0A4E
         JMP     NEXTOP           ; 0A51 1063
         DATA    X'D2C5'          ; 0A52 D2C5  RETTEXT: 'RE'
         DATA    X'D4D5'          ; 0A53 D4D5  'TU'
         DATA    X'D2CE'          ; 0A54 D2CE  'RN'
CALLTXT  DATA    X'C3C1'          ; 0A55 C3C1  'CA'; read by 09DC
CALLTXT2 DATA    X'CCCC'          ; 0A56 CCCC  'LL'; read by 09DE
; REWIND, BACKSPACE and ENDFILE: PTIOS's routine, whose address the compiler gives, called with LINEFIOT for the
; unit. No session has one: with paper tape all three stop the machine or lose it (runs.py). The table is given no
; function, so ENDFILE has PTIOS make a DOT that punches nothing, and it waits for that for good.
TAPE     LDX     OPER2            ; 0A57 91EB  from 0849  --  not run
         LDW     *0               ; 0A58 8800  behind 0A57  --  not run
         SLL     4                ; 0A59 0A14  behind 0A58  --  not run
         SML     1                ; 0A5A 0081  behind 0A59  --  not run
         STW     LINEUNIT         ; 0A5B 7778  behind 0A5A  --  not run
         LDW     OPER1            ; 0A5C 81EA  behind 0A5B  --  not run
         STB     TAPEINS+1        ; 0A5D 34BF  behind 0A5C: plants the routine's address in 0A5F  --  not run
         SML     0                ; 0A5E 0080  behind 0A5D  --  not run
TAPEINS  JSX     A0000            ; 0A5F 2000  behind 0A5E  --  not run; written by 0A5D
         DATA    X'8776'          ; 0A60 8776  the argument of 0A5F  --  argument 1 of 0A5F; LDW X'776'
         JMP     PAST2            ; 0A61 12FF  where 0A5F comes back  --  not run
; An integer power of an integer, by multiplying. A power below 0 gives 1 or -1 for 1 and -1, 32767 for 0, and
; ought to give 0 for the rest. The CLR that does so is where ROUND keeps its way back, so it only does until
; a real has been printed: 2**(-1) is 0 before (seen by hand) and 2 after (seen).
IPOW     LDX     OPER2            ; 0A62 91EB
         LDW     *0               ; 0A63 8800
         LDX     OPER3            ; 0A64 91EC
         LDX     *0               ; 0A65 9800
         DXS     0                ; 0A66 0500
         JMP     POWONE           ; 0A67 1273
         SAP                      ; 0A68 0810
         CMP                      ; 0A69 0110
         SUB     TWO              ; 0A6A B287
         SAM                      ; 0A6B 0820
         JMP     POWZERO          ; 0A6C 1272
         ADD     ONE              ; 0A6D A241
         SAM                      ; 0A6E 0820
         JMP     POWSTART         ; 0A6F 1274
         LDW     M15              ; 0A70 8219
         JMP     POWSTORE         ; 0A71 1286
POWZERO  CLR                      ; 0A72 0100  written by 0CA7; read by 0CCE
POWONE   SAZ                      ; 0A73 0800
POWSTART LDW     ONE              ; 0A74 8241
         STW     OPER4            ; 0A75 71ED
         CXA                      ; 0A76 0140
         IXS     0                ; 0A77 0400
         CMP                      ; 0A78 0110
POWNEXT  SUB     ONE              ; 0A79 B241
         SAP                      ; 0A7A 0810
         JMP     POWDONE          ; 0A7B 1285
         STW     OPER3            ; 0A7C 71EC
         LDX     OPER2            ; 0A7D 91EB
         STX     POWARG           ; 0A7E 6281
         LDW     OPER4            ; 0A7F 81ED
         JSX     IMULT            ; 0A80 23B0
POWARG   DATA    X'8000'          ; 0A81 8000  argument 1 of 0A80; LDW 0; written by 0A7E
         STW     OPER4            ; 0A82 71ED
         LDW     OPER3            ; 0A83 81EC
         JMP     POWNEXT          ; 0A84 1279
POWDONE  LDW     OPER4            ; 0A85 81ED
POWSTORE JMP     STORE3           ; 0A86 1054
TWO      DATA    X'0002'          ; 0A87 0002  read by 08F9 0902 09EF 0A24 ...
THREE    DATA    X'0003'          ; 0A88 0003  read by 090F 0A0E
RIPOW    SML     1                ; 0A89 0081  a real to an integer power, by multiplying or dividing 1.0 so many times
         JSX     FLD              ; 0A8A 24C1
         DATA    X'8523'          ; 0A8B 8523  argument 1 of 0A8A; LDW X'523'
J0A8C    LDW     OPER2            ; 0A8C 81EB
         JSX     CLRTYPE          ; 0A8D 24ED
         LDX     OPER3            ; 0A8E 91EC
         LDW     *0               ; 0A8F 8800
RIPNEXT  SAZ                      ; 0A90 0800
         JMP     RIPSIGN          ; 0A91 1295
RIPDONE  LDX     OPER1            ; 0A92 91EA  store the accumulator
         SML     0                ; 0A93 0080
         JMP     STACC            ; 0A94 10CD
RIPSIGN  SAP                      ; 0A95 0810
         JMP     RIPDIV           ; 0A96 12A0
         SUB     ONE              ; 0A97 B241
         STW     OPER3            ; 0A98 71EC
         LDW     OPER2            ; 0A99 81EB
         STW     RIPMARG          ; 0A9A 729D
         SML     0                ; 0A9B 0080
         JSX     FMP              ; 0A9C 21A3
RIPMARG  DATA    X'8000'          ; 0A9D 8000  argument 1 of 0A9C; LDW 0; written by 0A9A
RIPMORE  LDW     OPER3            ; 0A9E 81EC
         JMP     RIPNEXT          ; 0A9F 1290
RIPDIV   ADD     ONE              ; 0AA0 A241
         STW     OPER3            ; 0AA1 71EC
         LDW     OPER2            ; 0AA2 81EB
         STW     RIPDARG          ; 0AA3 72A6
         SML     0                ; 0AA4 0080
         JSX     FDV              ; 0AA5 219D
RIPDARG  DATA    X'8000'          ; 0AA6 8000  argument 1 of 0AA5; LDW 0; written by 0AA3
J0AA7    JMP     RIPMORE          ; 0AA7 129E
RPOW     LDW     OPER3            ; 0AA8 81EC  by MLOG, FMP and MEXP, with no error for a base below 0: (-2.)**.5 is the largest number (seen)
         JSX     CLRTYPE          ; 0AA9 24ED
         STW     RPOWEXP          ; 0AAA 72B6
         LDW     OPER2            ; 0AAB 81EB
         JSX     CLRTYPE          ; 0AAC 24ED
         STW     RPOWBASE         ; 0AAD 72B3
         LDW     OPER1            ; 0AAE 81EA
         STW     RPOWTMP          ; 0AAF 72B9
         STW     RPOWTMP2         ; 0AB0 72BC
         SML     1                ; 0AB1 0081
         JSX     MLOG             ; 0AB2 245F
RPOWBASE DATA    X'8000'          ; 0AB3 8000  argument 1 of 0AB2; LDW 0; written by 0AAD
J0AB4    SML     0                ; 0AB4 0080
         JSX     FMP              ; 0AB5 21A3
RPOWEXP  DATA    X'8000'          ; 0AB6 8000  argument 1 of 0AB5; LDW 0; written by 0AAA
J0AB7    SML     1                ; 0AB7 0081
         JSX     FST              ; 0AB8 24CA
RPOWTMP  DATA    X'8000'          ; 0AB9 8000  argument 1 of 0AB8; LDW 0; written by 0AAF
J0ABA    SML     0                ; 0ABA 0080
         JSX     MEXP             ; 0ABB 23DE
RPOWTMP2 DATA    X'8000'          ; 0ABC 8000  argument 1 of 0ABB; LDW 0; written by 0AB0
J0ABD    JMP     RIPDONE          ; 0ABD 1292
         DATA    X'D3CF'          ; 0ABE D3CF  SOTEXT: 'SO'
D10      DATA    X'000A'          ; 0ABF 000A  read by 0B81
D128B    DATA    X'0080'          ; 0AC0 0080  read by 087E
KEYBUF   DATA    X'0000'          ; 0AC1 0000  the letter typed; INTTEXT's sign  --  written by 0B59 0B79; read by 0AE5 0B77
ELEMENT  DATA    X'0000'          ; 0AC2 0000  written by 0981 0989 0996 09A9 ...; read by 0986 0988 098F 09B3 ...
FTEMP    DATA    X'0000'          ; 0AC3 0000  written by 089C 08D9; read by 08A0 08DD
FTEMP2   DATA    X'0000'          ; 0AC4 0000  written by 089A 08D6 08E2; read by 08A2 08DF
         DATA    X'D3D5'          ; 0AC5 D3D5  SUTEXT: 'SU'
ERRTEXT  DATA    X'0000'          ; 0AC6 0000  written by 0BC2
         DATA    X'A0A0'          ; 0AC7 A0A0  BLANKS: '  '
         DATA    X'A0A0'          ; 0AC8 A0A0  '  '
         DATA    X'AAAA'          ; 0AC9 AAAA  STARS: '**'
KEYFIOT  DATA    X'0AC1'          ; 0ACA 0AC1  written by 0ADD; read by 0AE1
         DATA    X'0520'          ; 0ACB 0520
         DATA    X'001B'          ; 0ACC 001B
         DATA    X'0000'          ; 0ACD 0000
         DATA    X'0000'          ; 0ACE 0000
         DATA    X'0000'          ; 0ACF 0000
         DATA    X'0000'          ; 0AD0 0000
         DATA    X'0000'          ; 0AD1 0000
INTREST  DATA    X'0000'          ; 0AD2 0000  written by 0B55 0B84; read by 0B74
TRACEV   DATA    X'0000'          ; 0AD3 0000  the top bit: print each value stored in a variable  --  written by 0AEB 0AF3 0AF9; read by 00DA 0859 0875 08A4
TRACEC   DATA    X'0000'          ; 0AD4 0000  print where the program goes  --  written by 0AE8 0AF2 0AF8; read by 0928 0938 0944 09CF ...
BEGIN    SGM                      ; 0AD5 0050
         LDW     A0CFD            ; 0AD6 84FD
         STW     PC               ; 0AD7 71E8
; Four blanks and a letter off the teletype. Each letter but E and G is followed by another (all seen):
; C  print where the program goes: CALL and the name, RETURN, GO and IF with the label, DO with the variable, ** at
; a DO's end
; V  print each value the program stores in a variable
; B  both       N  neither       G  go, or go on from PC       E  to PTIOS's loader
; It is asked for at the start, after an error, and when SENSE 3 is up between operations; the command is not
; taken until the switch is down. After an error PC is still at the operation, and G gives the error again.
COMMAND  JSX     PRINT2           ; 0AD8 2390
         DATA    X'0AC7'          ; 0AD9 0AC7  argument 1 of 0AD8
CMDSENSE SS3                      ; 0ADA 08F0
         JMP     CMDSENSE         ; 0ADB 12DA  not run
         LLB     X'A'             ; 0ADC 060A  the FIOT's address made whole again
         STB     KEYFIOT          ; 0ADD 3594
         SML     0                ; 0ADE 0080
         JSX     A0044            ; 0ADF 2044
         DATA    X'8ACA'          ; 0AE0 8ACA  argument 1 of 0ADF; '\nJ'
CMDWAIT  LDW     KEYFIOT          ; 0AE1 82CA
         SAP                      ; 0AE2 0810
         JMP     CMDWAIT          ; 0AE3 12E1  not run
         LDX     TOPBIT           ; 0AE4 91FC
         LDB     KEYBUF           ; 0AE5 5582
         CLB     X'C3'            ; 0AE6 07C3
         SNE                      ; 0AE7 0870
         STX     TRACEC           ; 0AE8 62D4
         CLB     X'D6'            ; 0AE9 07D6
         SNE                      ; 0AEA 0870
         STX     TRACEV           ; 0AEB 62D3
         CLB     X'C5'            ; 0AEC 07C5
         SNE                      ; 0AED 0870
         JMP     LEAVE            ; 0AEE 10FD
         CLB     X'C2'            ; 0AEF 07C2
         SEQ                      ; 0AF0 0860
         JMP     CMDN             ; 0AF1 12F4
         STX     TRACEC           ; 0AF2 62D4
         STX     TRACEV           ; 0AF3 62D3
CMDN     CLB     X'CE'            ; 0AF4 07CE
         SEQ                      ; 0AF5 0860
         JMP     CMDG             ; 0AF6 12FA
         CLR                      ; 0AF7 0100
         STW     TRACEC           ; 0AF8 72D4
         STW     TRACEV           ; 0AF9 72D3
CMDG     CLB     X'C7'            ; 0AFA 07C7
         SEQ                      ; 0AFB 0860
         JMP     COMMAND          ; 0AFC 12D8
         LDX     PC               ; 0AFD 91E8
         JMP     SETPC            ; 0AFE 1304
PAST2    LDX     PC               ; 0AFF 91E8  past two operands
         DXS     3                ; 0B00 0503
         JMP     SETPC            ; 0B01 1304
PAST3    LDX     PC               ; 0B02 91E8  past three
         DXS     4                ; 0B03 0504
SETPC    STX     PC               ; 0B04 61E8
NEXT     SS3                      ; 0B05 08F0  SENSE 3 stops the program here (seen)
         JMP     COMMAND          ; 0B06 12D8
         LDX     *0               ; 0B07 9800  the pair's address, its first word, and there
         STX     OPADR            ; 0B08 61E9
         LDX     *0               ; 0B09 9800
         JMP     *0               ; 0B0A 1800
; The fetchers: the addresses of so many operands. A word with the top bit set is the address of the address.
         LDX     PC               ; 0B0B 91E8  GET4:
         DXS     4                ; 0B0C 0504
         LDX     *0               ; 0B0D 9800
         IXS     0                ; 0B0E 0400
         LDX     *0               ; 0B0F 9800  not run
         STX     OPER4            ; 0B10 61ED
GET3     LDX     PC               ; 0B11 91E8
         DXS     3                ; 0B12 0503
         LDX     *0               ; 0B13 9800
         IXS     0                ; 0B14 0400
         LDX     *0               ; 0B15 9800
         STX     OPER3            ; 0B16 61EC
GET2     LDX     PC               ; 0B17 91E8
         DXS     2                ; 0B18 0502
         LDX     *0               ; 0B19 9800
         IXS     0                ; 0B1A 0400
         LDX     *0               ; 0B1B 9800
         STX     OPER2            ; 0B1C 61EB
GET1     LDX     PC               ; 0B1D 91E8
         DXS     1                ; 0B1E 0501
         LDX     *0               ; 0B1F 9800
         IXS     0                ; 0B20 0400
         LDX     *0               ; 0B21 9800
         STX     OPER1            ; 0B22 61EA
         LDX     OPADR            ; 0B23 91E9  the pair's second word
         JMP     *1               ; 0B24 1801
GETF2    JSX     SKIPCNT          ; 0B25 2329  the same for a function, whose first word is the count
J0B26    JMP     GET2             ; 0B26 1317
GETF3    JSX     SKIPCNT          ; 0B27 2329
J0B28    JMP     GET3             ; 0B28 1311
SKIPCNT  LDW     PC               ; 0B29 81E8  called by 08E6 08EE 091A 0B25 0B27
         SUB     ONE              ; 0B2A B241
         STW     PC               ; 0B2B 71E8
         JMP     *0               ; 0B2C 1800
IMUL     LDX     OPER3            ; 0B2D 91EC  the product's low 16 bits: 300*300 is 24464 (seen)
         STX     IMULARG          ; 0B2E 6332
         LDX     OPER2            ; 0B2F 91EB
         LDW     *0               ; 0B30 8800
         JSX     IMULT            ; 0B31 23B0
IMULARG  DATA    X'8000'          ; 0B32 8000  argument 1 of 0B31; LDW 0; written by 0B2E
         JMP     STORE3           ; 0B33 1054
IDIV     LDX     OPER2            ; 0B34 91EB  by 0 is 0 (seen)
         LDW     *0               ; 0B35 8800
         SML     1                ; 0B36 0081
         STW     MNT2             ; 0B37 752C
         SRA     15               ; 0B38 090F
         SML     1                ; 0B39 0081
         STW     MNT1             ; 0B3A 752B
         LDX     OPER3            ; 0B3B 91EC
         LDW     *0               ; 0B3C 8800
         SML     1                ; 0B3D 0081
         JSX     DIVS             ; 0B3E 2584
J0B3F    JMP     STORE3           ; 0B3F 1054
; From a format back to the program, past READ's or WRITE's operands or past the item's.
TOPROGF  LDW     ONE              ; 0B40 8241  FF
         JMP     TOPROG2          ; 0B41 1343
TOPROGN  CLR                      ; 0B42 0100
TOPROG2  SML     1                ; 0B43 0081
         STW     FREE             ; 0B44 770F
         STW     FREE2            ; 0B45 734F
         SML     1                ; 0B46 0081
         LDW     ITEMED           ; 0B47 8771
         LDX     PC               ; 0B48 91E8
         DXS     2                ; 0B49 0502
         SAM                      ; 0B4A 0820
PAST0    DXS     1                ; 0B4B 0501  past an operation, or one more operand
         JMP     SETPC            ; 0B4C 1304
LISTOUT  LDX     PC               ; 0B4D 91E8
         JMP     PAST0            ; 0B4E 134B
FREE2    DATA    X'0000'          ; 0B4F 0000  FREE, for this page  --  written by 0B45; read by 0C02 0C27 0C4F
INTRET   DATA    X'0000'          ; 0B50 0000  written by 0B51; read by 0B69
INTTEXT  STX     INTRET           ; 0B51 6350  A as six characters at INTBUF: blanks, a sign, digits. -32768 comes out as -0 (seen)  --  called by 061B 06DF 07D3 085F 0930
         CMW     ZERO             ; 0B52 F23D
         SAP                      ; 0B53 0810
         CMP                      ; 0B54 0110
         STW     INTREST          ; 0B55 72D2
         LLB     X'AD'            ; 0B56 06AD
         SLS                      ; 0B57 0840
         LLB     X'A0'            ; 0B58 06A0
         STB     KEYBUF           ; 0B59 3582
         SNE                      ; 0B5A 0870
         LLB     X'B0'            ; 0B5B 06B0
         SEQ                      ; 0B5C 0860
         JSX     INTDIG           ; 0B5D 2373
         STB     INTBUF3+1        ; 0B5E 371B
         JSX     INTDIG           ; 0B5F 2373
J0B60    STB     INTBUF3          ; 0B60 371A
         JSX     INTDIG           ; 0B61 2373
J0B62    STB     INTBUF2+1        ; 0B62 3719
         JSX     INTDIG           ; 0B63 2373
J0B64    STB     INTBUF2          ; 0B64 3718
         JSX     INTDIG           ; 0B65 2373
J0B66    STB     INTBUF+1         ; 0B66 3717
         JSX     INTDIG           ; 0B67 2373
J0B68    STB     INTBUF           ; 0B68 3716
         LDX     INTRET           ; 0B69 9350
         JSX     *0               ; 0B6A 2800
ISDIGIT  CLB     X'AF'            ; 0B6B 07AF  back to the call if the character is no digit, past it if it is  --  called by 067A 073E 0BDB 0C15 0C1A
         SGR                      ; 0B6C 0880
         JMP     *0               ; 0B6D 1800
         CLB     X'B9'            ; 0B6E 07B9
         SLE                      ; 0B6F 0890
         JMP     *0               ; 0B70 1800
         JMP     *1               ; 0B71 1801
INTDRET  DATA    X'0000'          ; 0B72 0000  written by 0B73; read by 0B88
INTDIG   STX     INTDRET          ; 0B73 6372  the next digit from the right, then the sign, then blanks  --  called by 0B5D 0B5F 0B61 0B63 0B65 0B67
         LDW     INTREST          ; 0B74 82D2
         SAZ                      ; 0B75 0800
         JMP     INTDIV           ; 0B76 137C
         LDW     KEYBUF           ; 0B77 82C1
         LLB     X'A0'            ; 0B78 06A0
         STB     KEYBUF           ; 0B79 3582
         SRL     8                ; 0B7A 0A08
         JMP     *0               ; 0B7B 1800
INTDIV   SML     1                ; 0B7C 0081
         STW     MNT2             ; 0B7D 752C
         CLR                      ; 0B7E 0100
         SML     1                ; 0B7F 0081
         STW     MNT1             ; 0B80 752B
         LDW     D10              ; 0B81 82BF
         SML     1                ; 0B82 0081
         JSX     DIVS             ; 0B83 2584
J0B84    STW     INTREST          ; 0B84 72D2
         SML     1                ; 0B85 0081
         LDW     MNT1             ; 0B86 852B
         ORI     BLANKZER         ; 0B87 C1A0
         LDX     INTDRET          ; 0B88 9372
         JSX     *0               ; 0B89 2800
TRACETXT DATA    X'A0A0'          ; 0B8A A0A0  '  '; written by 092F 0941 0968 09DD
INTBUF   DATA    X'A0A0'          ; 0B8B A0A0  '  '; written by 09DF 0B66 0B68
INTBUF2  DATA    X'A0A0'          ; 0B8C A0A0  '  '; written by 09D7 0B62 0B64
INTBUF3  DATA    X'A0A0'          ; 0B8D A0A0  '  '; written by 09D9 0B5E 0B60
INTBUF4  DATA    X'0000'          ; 0B8E 0000  written by 09DB
PRTRET   DATA    X'0000'          ; 0B8F 0000  written by 0B90 0BA4 0BB0; read by 0B98 0BAE
PRINT2   STX     PRTRET           ; 0B90 638F  print two words, their address behind the call  --  called by 08F6 08FB 08FF 0904 0993 0998 09C7 09CC 0AD8 0BC3
         LDW     *0               ; 0B91 8800
         STW     PRT2FIOT         ; 0B92 739A
         JSX     DOIO             ; 0B93 23A2
         DATA    X'8B9A'          ; 0B94 8B9A  argument 1 of 0B93; LDW *X'39A'
PRTWAIT  LDW     PRT2FIOT         ; 0B95 839A
         SAP                      ; 0B96 0810
         JMP     PRTWAIT          ; 0B97 1395  not run
PRTDONE  LDX     PRTRET           ; 0B98 938F
         JSX     *1               ; 0B99 2801
PRT2FIOT DATA    X'0000'          ; 0B9A 0000  written by 0B92; read by 0B95
         DATA    X'0521'          ; 0B9B 0521
         DATA    X'00DE'          ; 0B9C 00DE
         DATA    X'0000'          ; 0B9D 0000
         DATA    X'0000'          ; 0B9E 0000
         DATA    X'0000'          ; 0B9F 0000
         DATA    X'0000'          ; 0BA0 0000
         DATA    X'0000'          ; 0BA1 0000
DOIO     SML     0                ; 0BA2 0080  PTIOS's transfer  --  called by 0B93 0BA9 0CDE
         JMP     A0044            ; 0BA3 1044
PRINTN   STX     PRTRET           ; 0BA4 638F  print as many as the second word behind the call says  --  called by 00E1 0860 08AC 0931 093B 09E0 0A4E
         LDW     *0               ; 0BA5 8800
         STW     PRTFIOT          ; 0BA6 721A
         LDW     *1               ; 0BA7 8801
         STW     PRTLEN           ; 0BA8 710C
         JSX     DOIO             ; 0BA9 23A2
         DATA    X'8A1A'          ; 0BAA 8A1A  argument 1 of 0BA9; LDW *X'21A'
PRTNWAIT LDW     PRTFIOT          ; 0BAB 821A
         SAP                      ; 0BAC 0810
         JMP     PRTNWAIT         ; 0BAD 13AB  not run
         LDX     PRTRET           ; 0BAE 938F
         JSX     *2               ; 0BAF 2802
IMULT    STX     PRTRET           ; 0BB0 638F  A by the integer whose address is behind the call; any overflow is lost  --  called by 09A7 0A80 0B31
         SML     1                ; 0BB1 0081
         STW     MNT2             ; 0BB2 752C
         LDX     *0               ; 0BB3 9800
         LDW     *0               ; 0BB4 8800
         SML     1                ; 0BB5 0081
         JSX     MPYS             ; 0BB6 253F
J0BB7    SML     1                ; 0BB7 0081
         LDW     MNT1             ; 0BB8 852B
         AND     TOPBIT           ; 0BB9 E1FC
         SML     1                ; 0BBA 0081
         ORI     MNT2             ; 0BBB C52C
         JMP     PRTDONE          ; 0BBC 1398
; The messages, on a line by themselves: MS, or F and the letter in A. Then COMMAND.
; FD  the format is wrong                    FT  a real for an I, or an integer for an F or E
; FW  too narrow, or over 132 characters     FM  what was read is no number, or an integer over 32767
; MS  no such function, or a CALL with the wrong number of arguments
; SO and SU, from the subscripts, do not come here.
ERRMS    LDW     MSTEXT           ; 0BBD 8235
         JMP     ERRPRINT         ; 0BBE 13C2
ERRFX    SLL     8                ; 0BBF 0A18
         LLB     X'C6'            ; 0BC0 06C6
         SRC     8                ; 0BC1 0A48
ERRPRINT STW     ERRTEXT          ; 0BC2 72C6
         JSX     PRINT2           ; 0BC3 2390
         DATA    X'0AC6'          ; 0BC4 0AC6  argument 1 of 0BC3
         JMP     COMMAND          ; 0BC5 12D8
; Read a real: a sign, digits, a point, E and a power, all of them optional, and blanks before the first digit.
; The decimals of the F or E are not used (seen: a number without a point is taken whole). A blank after the
; first digit, or the end of the line, ends a number in free form and is FM in a field (seen). RDSCALE then
; multiplies by ten or by .1 as often as the power says.
REALREAD LDW     OPER1            ; 0BC6 81EA
         STW     RDRES            ; 0BC7 744E
         CLR                      ; 0BC8 0100
         STW     RDNEG            ; 0BC9 73F6
         STW     RDVAL            ; 0BCA 745F
         STW     D0C60            ; 0BCB 7460
         STW     D0C61            ; 0BCC 7461
         STW     RDPOW            ; 0BCD 7462
         STW     RDPTSEEN         ; 0BCE 7463
         STW     RDPOWNUM         ; 0BCF 7464
         STW     RDPOWNEG         ; 0BD0 7406
RDMINUS  STB     RDNEG            ; 0BD1 37EC
RDSIGN   JSX     RDCHAR           ; 0BD2 2426
J0BD3    CLB     X'AD'            ; 0BD3 07AD
         SNE                      ; 0BD4 0870
         JMP     RDMINUS          ; 0BD5 13D1
         CLB     X'A0'            ; 0BD6 07A0
         SEQ                      ; 0BD7 0860
         CLB     X'AB'            ; 0BD8 07AB
         SNE                      ; 0BD9 0870
         JMP     RDSIGN           ; 0BDA 13D2
RDDIGIT  JSX     ISDIGIT          ; 0BDB 236B
J0BDC    JMP     RDPOINT          ; 0BDC 13F7
J0BDD    AND     D15B             ; 0BDD E242
         STW     OPER2            ; 0BDE 71EB
         LDW     RDPOW            ; 0BDF 8462  past the point each digit takes one from the power
         SUB     RDPTSEEN         ; 0BE0 B463
         STW     RDPOW            ; 0BE1 7462
         SML     1                ; 0BE2 0081  times ten, and the digit
         JSX     FLD              ; 0BE3 24C1
         DATA    X'8C5F'          ; 0BE4 8C5F  argument 1 of 0BE3; LDW *X'45F'
J0BE5    SML     0                ; 0BE5 0080
         JSX     FMP              ; 0BE6 21A3
         DATA    X'8653'          ; 0BE7 8653  argument 1 of 0BE6; LDW X'653'
J0BE8    SML     1                ; 0BE8 0081
         JSX     FST              ; 0BE9 24CA
         DATA    X'8C5F'          ; 0BEA 8C5F  argument 1 of 0BE9; LDW *X'45F'
J0BEB    SML     1                ; 0BEB 0081
         JSX     FLT              ; 0BEC 25CC
         DATA    X'89EB'          ; 0BED 89EB  argument 1 of 0BEC; LDW *X'1EB'
J0BEE    SML     0                ; 0BEE 0080
         JSX     FAD              ; 0BEF 2110
         DATA    X'8C5F'          ; 0BF0 8C5F  argument 1 of 0BEF; LDW *X'45F'
J0BF1    SML     1                ; 0BF1 0081
         JSX     FST              ; 0BF2 24CA
         DATA    X'8C5F'          ; 0BF3 8C5F  argument 1 of 0BF2; LDW *X'45F'
RDNEXT   JSX     RDCHAR           ; 0BF4 2426
J0BF5    JMP     RDDIGIT          ; 0BF5 13DB
RDNEG    DATA    X'0000'          ; 0BF6 0000  written by 0BC9 0BD1; read by 0C48
RDPOINT  CLB     X'AE'            ; 0BF7 07AE
         LDX     ONE              ; 0BF8 9241
         SNE                      ; 0BF9 0870
         STX     RDPTSEEN         ; 0BFA 6463
         SNE                      ; 0BFB 0870
         JMP     RDNEXT           ; 0BFC 13F4
         CLB     X'A0'            ; 0BFD 07A0  a blank, or the end's mark
         SEQ                      ; 0BFE 0860
         CLB     X'20'            ; 0BFF 0720
         SEQ                      ; 0C00 0860
         JMP     RDPOWER          ; 0C01 1407  page from the run
RDEND    LDW     FREE2            ; 0C02 834F  ran with EXR 02, 03
         SAZ                      ; 0C03 0800
         JMP     RDSCALE          ; 0C04 1430
         JMP     ERRFM            ; 0C05 1424
RDPOWNEG DATA    X'0000'          ; 0C06 0000  written by 0BD0 0C13; read by 0C31
RDPOWER  CLB     X'C5'            ; 0C07 07C5  E
         SEQ                      ; 0C08 0860
         JMP     ERRFM            ; 0C09 1424  not run
RDPOWSGN JSX     RDCHAR           ; 0C0A 2426
J0C0B    CLB     X'A0'            ; 0C0B 07A0
         SEQ                      ; 0C0C 0860
         CLB     X'AB'            ; 0C0D 07AB
         SNE                      ; 0C0E 0870
         JMP     RDPOWSGN         ; 0C0F 140A
         CLB     X'AD'            ; 0C10 07AD
         SEQ                      ; 0C11 0860
         JMP     RDPOW1           ; 0C12 1415
         STB     RDPOWNEG         ; 0C13 300C
         JMP     RDPOWSGN         ; 0C14 140A
RDPOW1   JSX     ISDIGIT          ; 0C15 236B
         JMP     ERRFM            ; 0C16 1424  not run
J0C17    AND     D15B             ; 0C17 E242
RDPOW2   STW     RDPOWNUM         ; 0C18 7464
         JSX     RDCHAR           ; 0C19 2426
J0C1A    JSX     ISDIGIT          ; 0C1A 236B
J0C1B    JMP     RDEND            ; 0C1B 1402
RDPOWDIG AND     D15B             ; 0C1C E242
         STW     OPER2            ; 0C1D 71EB
         LDW     RDPOWNUM         ; 0C1E 8464
         SLL     3                ; 0C1F 0A13
         ADD     RDPOWNUM         ; 0C20 A464
         ADD     RDPOWNUM         ; 0C21 A464
         ADD     OPER2            ; 0C22 A1EB
         JMP     RDPOW2           ; 0C23 1418
ERRFM    LLB     X'CD'            ; 0C24 06CD
         JMP     ERRFX            ; 0C25 13BF
RDCHAR   STX     OPER3            ; 0C26 61EC  the field's next character; at its end the number is done  --  called by 0BD2 0BF4 0C0A 0C19
         LDW     FREE2            ; 0C27 834F
         SAZ                      ; 0C28 0800
         JMP     RDCHAR2          ; 0C29 142E
         SML     1                ; 0C2A 0081
         JSX     COUNT            ; 0C2B 2756
J0C2C    JMP     RDSCALE          ; 0C2C 1430
J0C2D    LDX     OPER3            ; 0C2D 91EC
RDCHAR2  SML     1                ; 0C2E 0081
         JMP     GET              ; 0C2F 1752
RDSCALE  LDW     RDPOWNUM         ; 0C30 8464
         LDX     RDPOWNEG         ; 0C31 9406
         IXS     0                ; 0C32 0400
         CMP                      ; 0C33 0110
RDSCALE2 ADD     RDPOW            ; 0C34 A462
         STW     RDPOW            ; 0C35 7462
         SAM                      ; 0C36 0820
         JMP     RDUP             ; 0C37 1443
         SML     1                ; 0C38 0081
         JSX     FLD              ; 0C39 24C1
         DATA    X'8C5F'          ; 0C3A 8C5F  argument 1 of 0C39; LDW *X'45F'
J0C3B    SML     0                ; 0C3B 0080
         JSX     FMP              ; 0C3C 21A3
         DATA    X'8656'          ; 0C3D 8656  argument 1 of 0C3C; LDW X'656'
J0C3E    SML     1                ; 0C3E 0081
         JSX     FST              ; 0C3F 24CA
         DATA    X'8C5F'          ; 0C40 8C5F  argument 1 of 0C3F; LDW *X'45F'
J0C41    LDW     ONE              ; 0C41 8241
         JMP     RDSCALE2         ; 0C42 1434
RDUP     SAZ                      ; 0C43 0800
         JMP     RDTIMES          ; 0C44 1454
         SML     1                ; 0C45 0081
         JSX     FLD              ; 0C46 24C1
         DATA    X'8C5F'          ; 0C47 8C5F  argument 1 of 0C46; LDW *X'45F'
J0C48    LDW     RDNEG            ; 0C48 83F6
         SML     1                ; 0C49 0081
         SAP                      ; 0C4A 0810
         JSX     X'0D0B'          ; 0C4B 250B  lands at 050B = D2C under the selection in force
J0C4C    SML     1                ; 0C4C 0081
         JSX     FST              ; 0C4D 24CA
RDRES    DATA    X'0000'          ; 0C4E 0000  argument 1 of 0C4D; written by 0BC7
RDDONE   LDW     FREE2            ; 0C4F 834F
         SAZ                      ; 0C50 0800
         JMP     TOPROGF          ; 0C51 1340
         SML     1                ; 0C52 0081
         JMP     ITEMDONE         ; 0C53 172E
RDTIMES  SML     1                ; 0C54 0081
         JSX     FLD              ; 0C55 24C1
         DATA    X'8C5F'          ; 0C56 8C5F  argument 1 of 0C55; LDW *X'45F'
J0C57    SML     0                ; 0C57 0080
         JSX     FMP              ; 0C58 21A3
         DATA    X'8653'          ; 0C59 8653  argument 1 of 0C58; LDW X'653'
J0C5A    SML     1                ; 0C5A 0081
         JSX     FST              ; 0C5B 24CA
         DATA    X'8C5F'          ; 0C5C 8C5F  argument 1 of 0C5B; LDW *X'45F'
J0C5D    LDW     MINUS1           ; 0C5D 8243
         JMP     RDSCALE2         ; 0C5E 1434
RDVAL    DATA    X'0000'          ; 0C5F 0000  three words  --  written by 0BCA
D0C60    DATA    X'0000'          ; 0C60 0000  written by 0BCB
D0C61    DATA    X'0000'          ; 0C61 0000  written by 0BCC
RDPOW    DATA    X'0000'          ; 0C62 0000  written by 0BCD 0BE1 0C35; read by 0BDF 0C34
RDPTSEEN DATA    X'0000'          ; 0C63 0000  written by 0BCE 0BFA; read by 0BE0
RDPOWNUM DATA    X'0000'          ; 0C64 0000  written by 0BCF 0C18; read by 0C1E 0C20 0C21 0C30
         DATA    X'0000'          ; 0C65 0000  66 words, 132 characters  --  LINE:
         DATA    X'0000'          ; 0C66 0000
         DATA    X'0000'          ; 0C67 0000
         DATA    X'0000'          ; 0C68 0000
         DATA    X'0000'          ; 0C69 0000
         DATA    X'0000'          ; 0C6A 0000
         DATA    X'0000'          ; 0C6B 0000
         DATA    X'0000'          ; 0C6C 0000
         DATA    X'0000'          ; 0C6D 0000
         DATA    X'0000'          ; 0C6E 0000
         DATA    X'0000'          ; 0C6F 0000
         DATA    X'0000'          ; 0C70 0000
         DATA    X'0000'          ; 0C71 0000
         DATA    X'0000'          ; 0C72 0000
         DATA    X'0000'          ; 0C73 0000
         DATA    X'0000'          ; 0C74 0000
         DATA    X'0000'          ; 0C75 0000
         DATA    X'0000'          ; 0C76 0000
         DATA    X'0000'          ; 0C77 0000
         DATA    X'0000'          ; 0C78 0000
         DATA    X'0000'          ; 0C79 0000
         DATA    X'0000'          ; 0C7A 0000
         DATA    X'0000'          ; 0C7B 0000
         DATA    X'0000'          ; 0C7C 0000
         DATA    X'0000'          ; 0C7D 0000
         DATA    X'0000'          ; 0C7E 0000
         DATA    X'0000'          ; 0C7F 0000
         DATA    X'0000'          ; 0C80 0000
         DATA    X'0000'          ; 0C81 0000
         DATA    X'0000'          ; 0C82 0000
         DATA    X'0000'          ; 0C83 0000
         DATA    X'0000'          ; 0C84 0000
         DATA    X'0000'          ; 0C85 0000
         DATA    X'0000'          ; 0C86 0000
         DATA    X'0000'          ; 0C87 0000
         DATA    X'0000'          ; 0C88 0000
         DATA    X'0000'          ; 0C89 0000
         DATA    X'0000'          ; 0C8A 0000
         DATA    X'0000'          ; 0C8B 0000
         DATA    X'0000'          ; 0C8C 0000
         DATA    X'0000'          ; 0C8D 0000
         DATA    X'0000'          ; 0C8E 0000
         DATA    X'0000'          ; 0C8F 0000
         DATA    X'0000'          ; 0C90 0000
         DATA    X'0000'          ; 0C91 0000
         DATA    X'0000'          ; 0C92 0000
         DATA    X'0000'          ; 0C93 0000
         DATA    X'0000'          ; 0C94 0000
         DATA    X'0000'          ; 0C95 0000
         DATA    X'0000'          ; 0C96 0000
         DATA    X'0000'          ; 0C97 0000
         DATA    X'0000'          ; 0C98 0000
         DATA    X'0000'          ; 0C99 0000
         DATA    X'0000'          ; 0C9A 0000
         DATA    X'0000'          ; 0C9B 0000
         DATA    X'0000'          ; 0C9C 0000
         DATA    X'0000'          ; 0C9D 0000
         DATA    X'0000'          ; 0C9E 0000
         DATA    X'0000'          ; 0C9F 0000
         DATA    X'0000'          ; 0CA0 0000
         DATA    X'0000'          ; 0CA1 0000
         DATA    X'0000'          ; 0CA2 0000
         DATA    X'0000'          ; 0CA3 0000
         DATA    X'0000'          ; 0CA4 0000
         DATA    X'0000'          ; 0CA5 0000
         DATA    X'0000'          ; 0CA6 0000
; Round NUMBER's nine digits to eight, carrying, and if the carry goes off the front put a 1 there and add one to the
; power. Its way back is kept in IPOW's CLR, and spoils it.
ROUND    STX     POWZERO          ; 0CA7 6272  called by 0618
         SLM                      ; 0CA8 0040
         CLR                      ; 0CA9 0100
         SML     1                ; 0CAA 0081
         LDB     NUMNINTH         ; 0CAB 5496
         CLB     X'B4'            ; 0CAC 07B4
         LDX     D7               ; 0CAD 94D0
ROUND2   SML     1                ; 0CAE 0081
         LDB     *X'48E'          ; 0CAF 5C8E
         SLE                      ; 0CB0 0890
         ADD     ONE              ; 0CB1 A241
         CLB     X'B9'            ; 0CB2 07B9
         SLE                      ; 0CB3 0890
         CLR                      ; 0CB4 0100
         ORI     ZEROCH2          ; 0CB5 C4D2
         SML     1                ; 0CB6 0081
         STB     *X'48E'          ; 0CB7 3C8E
         DXS     1                ; 0CB8 0501
         JMP     ROUND2           ; 0CB9 14AE
         SGR                      ; 0CBA 0880
         JMP     ROUNDEND         ; 0CBB 14CB
         LDX     D8               ; 0CBC 94D1  all nines: a digit further back each
ROUND3   SML     1                ; 0CBD 0081
         LDB     *X'48D'          ; 0CBE 5C8D
         SML     1                ; 0CBF 0081
         STB     *X'48E'          ; 0CC0 3C8E
         DXS     1                ; 0CC1 0501
         JMP     ROUND3           ; 0CC2 14BD
         LLB     X'B1'            ; 0CC3 06B1
         SML     1                ; 0CC4 0081
         STB     NUMDIG           ; 0CC5 348E
         SML     1                ; 0CC6 0081
         LDW     POWER            ; 0CC7 864F
         ADD     ONE              ; 0CC8 A241
         SML     1                ; 0CC9 0081
         STW     POWER            ; 0CCA 764F
ROUNDEND LLB     X'A0'            ; 0CCB 06A0  a blank for the ninth
         SML     1                ; 0CCC 0081
         STB     NUMNINTH         ; 0CCD 3496
         LDX     POWZERO          ; 0CCE 9272
         JSX     *0               ; 0CCF 2800
D7       DATA    X'0007'          ; 0CD0 0007  read by 0CAD
D8       DATA    X'0008'          ; 0CD1 0008  read by 0CBC
ZEROCH2  DATA    X'00B0'          ; 0CD2 00B0  read by 0CB5
; READ and WRITE without a format: an array's words, as they are, to or from the unit.
READU    LLB     X'90'            ; 0CD3 0690  from 009D  --  not run; called by 009D
         JMP     UNFORM           ; 0CD4 14D6  behind 0CD3  --  not run
WRITEU   LLB     X'E0'            ; 0CD5 06E0  called by 00A2
UNFORM   LDX     OPER1            ; 0CD6 91EA
         SLL     8                ; 0CD7 0A18
         ORI     *0               ; 0CD8 C800
         SLC     4                ; 0CD9 0A54
         STW     UNFUNIT          ; 0CDA 74E6
         LDX     OPER2            ; 0CDB 91EB
         LDW     *3               ; 0CDC 8803
         STW     UNFFIOT          ; 0CDD 74E4
         JSX     DOIO             ; 0CDE 23A2
         DATA    X'8CE4'          ; 0CDF 8CE4  argument 1 of 0CDE; LDW *X'4E4'
UNFWAIT  LDW     UNFFIOT          ; 0CE0 84E4
         SAP                      ; 0CE1 0810
         JMP     UNFWAIT          ; 0CE2 14E0  not run
         JMP     PAST3            ; 0CE3 1302
UNFFIOT  DATA    X'0000'          ; 0CE4 0000  address, length, unit and function  --  written by 0CDD; read by 0CE0
         DATA    X'89EC'          ; 0CE5 89EC  LDW *X'1EC'
UNFUNIT  DATA    X'0000'          ; 0CE6 0000  written by 0CDA
         DATA    X'0000'          ; 0CE7 0000
         DATA    X'0000'          ; 0CE8 0000
         DATA    X'0000'          ; 0CE9 0000
         DATA    X'0000'          ; 0CEA 0000
         DATA    X'0000'          ; 0CEB 0000
CLRRET   DATA    X'0000'          ; 0CEC 0000  written by 0CED; read by 0CF3
CLRTYPE  STX     CLRRET           ; 0CED 64EC  take the symbol's type off a real's first word, its address in A  --  called by 0A8D 0AA9 0AAC
         CAX                      ; 0CEE 0130
         LDW     *0               ; 0CEF 8800
         AND     LOWBYTE          ; 0CF0 E4F5
         STW     *0               ; 0CF1 7800
         CXA                      ; 0CF2 0140
         LDX     CLRRET           ; 0CF3 94EC
         JSX     *0               ; 0CF4 2800
LOWBYTE  DATA    X'00FF'          ; 0CF5 00FF  read by 087D 0CF0
         DATA    X'00BB'          ; 0CF6 00BB
         END
