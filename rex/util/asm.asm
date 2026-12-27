; vim: ts=8:sw=8:expandtab:
;
; ASM file ... -- an assembler that runs under REX.
;
;       ASM API MAC LIB DEL/L/H
;
; reads the files named, API.AS to DEL.AS, as one deck and writes the
; module DEL.RX, called after the last of them.  A file with no unit in
; front of its name is on the data unit, or if not there on the system's.
; /H, behind any of them, marks the module as one that may load above word
; X'4000': it compares no two byte addresses.  /L behind a file lists it, in
; DEL.LS: the address and the words of each card, up to four, and the card,
; as asm703.py's -l has them, comments too; a + in front of one a macro made.
; The language is
; ../../tools/asm703.py's, whose docstring describes it, less what is
; listed below, and the module is the one its --object writes, to the
; byte: the utilities here assemble under REX, and so does this file.
;
; Two passes.  The first places every card and collects the names, the
; literals and the macros, saying nothing; the second does the same again
; with every name known, writes the object text and complains.  What each
; pass does with a card is one piece of code, so that the two count the
; same words.  A name defined twice is one whose second definition finds
; it already seen in the second pass.  A library part (LIBR) is left out
; until something asks for one of its names, and the first pass is made
; again until nothing more is asked for.
;
; Not here: a listing's symbol table, absolute decks, entry decks (NTRY),
; warnings, a shift written with a gap (SRC D 8), and a TRUE or FALS that names
; something defined below it.  A name is nine characters at most.
; Numbers are sixteen bits, so X'FFFF' and -1 are the same.
;
; The first segment has the files, the listing, the object text and the
; messages; the second the cards and the literals; the third the macros, the
; expressions, the symbols and the mnemonics.  Each has the cells it uses
; most, and the others reach them with GET and PUT.
;
; The deck is unpacked: a character to a word, bit 7 set, a zero after
; the last.  Everything that grows -- symbols, macro bodies, literals,
; what is put off to the end of the pass -- comes off one heap, which each
; first pass begins afresh and which is as many blocks from the pool as
; the deck needs.  They may lie above word X'4000', so only word addresses
; are compared.
;
; A symbol is seven words: the next in its hash chain, the name, three
; characters to a word, its scope, its value and its flags.  The scope is
; zero for a name of the deck's, the owning label's symbol for one that
; begins with a dot, X'8000' and a number for a macro call's own, and
; SC.OP for a mnemonic: the machine's, a directive's or a macro's, which
; are symbols like the rest, with what class of card they make in the
; flags.
;
; A name with a dot that is a macro's argument, or is kept to be read
; later, is bound to the scope it was written in: MARK, the scope and the
; name without its dot stand for it.

S.NAM           EQU     1
S.SCP           EQU     4
S.VAL           EQU     5
S.FLG           EQU     6
S.LEN           EQU     7
F.SEG           EQU     X'0003'         ; the segment of a location,
                                        ; and above bit 8 how many times over
F.DEF           EQU     X'0010'         ; has a value
F.SEE           EQU     X'0020'         ; defined already in the second pass
F.REF           EQU     X'0040'         ; something names it
F.LAT           EQU     X'0080'         ; an EQU settled at the end of the pass
F.CLS           EQU     X'000F'         ; a mnemonic's class

SC.TOP          EQU     X'FFFF'         ; above the first label
SC.OP           EQU     X'FFFE'
MARK            EQU     1

C.MEM           EQU     1               ; a memory reference
C.NON           EQU     2               ; no operand
C.SKP           EQU     3               ; no operand, and a selection ends
C.NIB           EQU     4               ; 0 to 15
C.LIT           EQU     5               ; a byte
C.DIO           EQU     6               ; device,function
C.TWO           EQU     7               ; MPY and DIV
C.DIR           EQU     8               ; a directive, its value which
C.MAC           EQU     9               ; a macro, its value where it is

; The directives, in the order of the names in OPTAB and of DTAB.
D.TRUE          EQU     0
D.FALS          EQU     1
D.ENDC          EQU     2
D.MACR          EQU     3
D.LIBR          EQU     4
D.EQU           EQU     5
D.SUBR          EQU     6
D.STR           EQU     13

; The kinds of word the object text tells apart; the first five are its
; codes 8n to Cn.
K.W11           EQU     0               ; an address in the M field
K.W15           EQU     1               ; a word address
K.B16           EQU     2               ; a byte address
K.B11           EQU     3               ; a byte reference
K.A             EQU     4               ; a number
K.B11I          EQU     5               ; a byte reference, indexed
K.SMB           EQU     6               ; a page selection
K.RES           EQU     7               ; reserved

X.SYN           EQU     0               ; the messages, as in ETAB
X.UND           EQU     1
X.TWO           EQU     2
X.OP            EQU     3
X.RNG           EQU     4
X.PAG           EQU     5
X.REL           EQU     6
X.LNG           EQU     7
X.FWD           EQU     8
X.MAC           EQU     9
X.CND           EQU     10
X.END           EQU     11
X.BIG           EQU     12
X.FUL           EQU     13

NFMAX           EQU     8               ; files to a deck
LMAX            EQU     200             ; characters to a card, less comment
AMAX            EQU     400             ; and to the arguments being passed
MMAX            EQU     8               ; macros inside macros
PMAX            EQU     64              ; library parts
NHASH           EQU     64
HBLK            EQU     2000            ; words to a block of the heap

INC             MACRO   CELL
                LDW     CELL
                ADD     =1
                STW     CELL
                ENDM
GET             MACRO   CELL            ; a cell of the other segment's
                SMB     CELL
                LDW     CELL
                ENDM
PUT             MACRO   CELL
                SMB     CELL
                STW     CELL
                ENDM

; ---------------------------------------------------------------- the run
ASM             JSX     L.ARGS
                LDW     ='AS'
                STW     L.DTY
.FILE           JSX     OPTS
                LDW     NFILE
                MPY     =5
                ADD     =FILES
                JSX     L.NAME
                STW     ERCOD
                LDX     OPTQ            ; the slash behind it, put back
                LDW     ='/'
                STB     *0
                LDW     ERCOD
                JZ      .FEND
                LDW     NFILE
                CMW     =NFMAX
                JGE     .USE
                INC     NFILE
                JMP     .FILE
.USE            JMP     USAGE
.FEND           LDW     NFILE
                JZ      .USE
                LDW     =LSTNM          ; the listing: the last file's name, and
                JSX     LASTN           ; its unit as it was given
                ORI     =1
                STW     LSTNM+4
.PASS1          CLR
                PUT     PASS
                JSX     RESET
                CALL    DECK
                CALL    SETTLE
                CALL    LIBCHK
                JNZ     .PASS1          ; a library part more?

                LDW     =OUTN           ; the module
                JSX     LASTN
                ORI     OMODE
                STW     OUTN+4
                LDW     =OUTN
                STW     ERRNM
                CALL    K.OPEN
                JMI     FERR
                SLL     8
                STW     OCH
                LDW     LSTQ
                JZ      .P2             ; a listing?
                LDW     =LSTNM
                STW     ERRNM
                CALL    K.OPEN
                JMI     FERR
                SLL     8
                STW     LCH
.P2             LDW     =1
                PUT     PASS
                JSX     OBEG
                CALL    DECK
                GET     ENDF
                SAZ
                JSX     OEND
                LDW     LCH             ; the listing is kept, whatever is wrong
                JZ      .L0
                LDW     =LSTNM
                STW     ERRNM
                LDW     LCH
                SRL     8
                CALL    K.CLOSE
                JNZ     FERR
.L0             LDW     NERR
                JNZ     .BAD
                LDW     =OUTN
                STW     ERRNM
                LDW     OCH
                SRL     8
                CALL    K.CLOSE
                JNZ     FERR
                LDW     =OUTN
                JSX     PNAME
                LDW     TOTAL
                JSX     L.DEC
                LDW     =MWORDS
                JSX     L.MSG
                JMP     L.EXIT
.BAD            JSX     L.DEC           ; the exit gives the module up
                LDW     =MERRS
                JSX     L.MSG
                JMP     L.EXIT

USAGE           LDW     =MUSE
                JSX     L.MSG
                JMP     L.EXIT

; What is behind the last name: /L to list that file and /H for a module
; that may load high.  Then the slash behind the next name, if there is one,
; is made a zero, which ends a name, and OPTQ is where; or else a byte
; nobody reads.
OPTS            SUBR
.L              LDX     L.AP
                CLR
                LDB     *0
                CMW     =' '
                JNE     .C
                JSX     L.NADV
                JMP     .L
.C              CMW     ='/'
                JNE     .E
                LDW     NFILE
                JZ      USAGE
                JSX     L.NADV
                CAX
                CLR
                LDB     *0
                AND     =X'00DF'        ; lower case will do
                CMW     ='H'
                JNE     .C1
                LDW     =3
                STW     OMODE
                JMP     .C2
.C1             CMW     ='L'
                JNE     USAGE
                LDW     =LSTF-1
                ADD     NFILE
                CAX
                LDW     =1
                STW     *0
                STW     LSTQ
.C2             JSX     L.NADV
                JMP     .L
.E              LDW     L.AP
                STW     OPTQ
.N              LDX     OPTQ
                CLR
                LDB     *0
                CMW     =X'00A1'
                JLT     .NO
                CMW     ='/'
                JEQ     .S
                INC     OPTQ
                JMP     .N
.S              CLR
                STB     *0
                EXIT    OPTS
.NO             LDW     =OPTW*2
                STW     OPTQ
                EXIT    OPTS

; The last file's name into the three words from ACR on, and its unit.
LASTN           SUBR
                STW     .Q
                LDW     NFILE
                SUB     =1
                MPY     =5
                ADD     =FILES
                STW     .F
                CAX
                LDW     *0
                LDX     .Q
                STW     *0
                LDX     .F
                LDW     *1
                LDX     .Q
                STW     *1
                LDX     .F
                LDW     *2
                LDX     .Q
                STW     *2
                LDX     .F
                LDW     *4
                EXIT    LASTN
.Q              WORD    0
.F              WORD    0

; A file call's answer, about the file ERRNM addresses, and the end.
FERR            STW     .E
                LDW     ERRNM
                JSX     PNAME
                LDW     .E
                JSX     L.ERR
                JMP     L.EXIT
.E              WORD    0

; The heap begun afresh, and the mnemonics put in the symbol table.
RESET           SUBR
                CLR
                PUT     HBLOCK
                PUT     HPEND
                PUT     HP
                LDW     =NHASH
                CALL    ALOC
                PUT     HASH
                STW     .Q
                LDX     =-NHASH
.Z              STX     .N
                CLR
                LDX     .Q
                STW     *0
                INC     .Q
                LDX     .N
                IXS     1
                JMP     .Z
                LDW     =LMAX+2
                CALL    ALOC
                PUT     LINE
                STW     LINBEG
                LDW     =LMAX
                CALL    ALOC
                STW     RAW
                LDW     =AMAX+8
                CALL    ALOC
                PUT     ABUF
                LDW     =OPTAB
                STW     .G
.GRP            LDX     .G              ; a group: class, first, step, text
                LDW     *0
                JZ      .DONE
                ORI     =F.DEF
                STW     .C
                LDW     *1
                STW     .V
                LDW     *2
                STW     .S
                LDW     .G
                ADD     =3
                SLL     1
                STW     .T
.NAME           LDW     LINBEG
                STW     .Q
.CH             LDX     .T
                CLR
                LDB     *0
                STW     .N
                INC     .T
                LDW     .N
                CMW     =X'0020'
                JLE     .WORD
                ORI     =X'0080'
                LDX     .Q
                STW     *0
                INC     .Q
                JMP     .CH
.WORD           LDX     .Q
                CLR
                STW     *0
                LDW     LINBEG
                PUT     P
                CALL    SCNAM
                LDW     =SC.OP
                PUT     NMS
                LDW     =1
                CALL    LOOK
                CAX
                LDW     .V
                STW     *S.VAL
                ADD     .S
                STW     .V
                LDW     .C
                STW     *S.FLG
                LDW     .N
                JNZ     .NAME           ; the last of the group?
                LDW     .T
                ADD     =1
                SRL     1
                STW     .G
                JMP     .GRP
.DONE           EXIT    RESET
.Q              WORD    0
.N              WORD    0
.G              WORD    0
.C              WORD    0
.V              WORD    0
.S              WORD    0
.T              WORD    0

; ---------------------------------------------------------------- the files
; The next card into LINE, less its comment and the blanks in front of
; that: zero at the end of the deck.  Cards with nothing on them are
; passed over.  A host's file has no bit 7 and no carriage returns.
GETLN           SUBR
                JSX     LSTC
.OPEN           LDW     FCH
                JPL     .NEXT           ; a file open?
                LDW     FILEI
                CMW     NFILE
                JLT     .O1
                CLR
                EXIT    GETLN
.O1             MPY     =5
                ADD     =FILES
                STW     ERRNM
                CALL    K.OPEN
                JPL     .O2
                CMW     =E.NOF
                JNE     FERR
                LDX     ERRNM           ; no unit given, and not on the data
                LDW     *4              ; unit: the system's may have it
                JPL     .O3
                CLR
                STW     *4
                LDW     ERRNM
                CALL    K.OPEN
                JMI     FERR
.O2             STW     FCH
                LDW     =LSTF           ; is it to be listed?
                ADD     FILEI
                CAX
                LDW     *0
                SMB     PASS
                AND     PASS
                STW     LSTON
                INC     FILEI
                CLR
                STW     LINNO
                PUT     LSKIP           ; a library part ends with its file
.NEXT           JSX     L.BRK
                JNZ     L.EXIT          ; Ctrl-C?
                INC     LINNO
                LDW     LINBEG
                STW     .Q
                ADD     =LMAX
                STW     .E
                CLR
                STW     .INQ
                STW     .INC
                STW     .LNG
                STW     RAWN
.CH             LDW     FCH
                CALL    K.GETC
                JMI     .EOF
                ORI     =X'0080'
                CMW     =L.KLF
                JEQ     .EOL
                STW     .C
                LDW     LSTON
                JZ      .C0
                LDW     .C
                JSX     RAWC
.C0             LDW     .INC
                JNZ     .CH             ; in the comment?
                LDW     .C
                CMW     =L.KCR
                JEQ     .CH
                CMW     =X'0089'
                JNE     .C1             ; a tab?
                LDW     =' '
                STW     .C
.C1             CMW     ='"'
                JNE     .C2
                LDW     .INQ
                ORE     =1
                STW     .INQ
                JMP     .PUT
.C2             CMW     =X'00BB'        ; a semicolon
                JNE     .PUT
                LDW     .INQ
                JNZ     .PUT
                INC     .INC
                JMP     .CH
.PUT            LDW     .Q
                CMW     .E
                JLT     .P1             ; room?
                INC     .LNG
                JMP     .CH
.P1             CAX
                LDW     .C
                STW     *0
                INC     .Q
                JMP     .CH
.O3             LDW     =E.NOF
                JMP     FERR
.EOF            CMW     =E.NOF
                JNE     FERR
                LDW     FCH
                CALL    K.CLOSE
                LDW     =X'FFFF'
                STW     FCH
                LDW     .Q
                CMW     LINBEG
                JEQ     .OPEN           ; a last line with no end to it?
.EOL            LDW     .Q
                CMW     LINBEG
                JEQ     .E2
                SUB     =1
                CAX
                LDW     *0
                CMW     =' '
                JNE     .E2             ; a blank at the end?
                STX     .Q
                JMP     .EOL
.E2             LDX     .Q
                CLR
                STW     *0
                STW     *1
                LDW     LSTON
                STW     LPND
                LDX     LINBEG
                LDW     *0
                JZ      .NONE
                CMW     =X'00A7'        ; the period's comment cards
                JEQ     .NONE
                CMW     ='*'
                JEQ     .NONE
                LDW     .LNG
                JNZ     .E3
                JMP     .E4
.E3             CLR
                PUT     ERRD
                LDW     =X.LNG
                JSX     ERR
.E4             LDW     =1
                EXIT    GETLN
.NONE           JSX     LSTC            ; nothing to assemble
                JMP     .OPEN
.Q              WORD    0
.E              WORD    0
.C              WORD    0
.INQ            WORD    0
.INC            WORD    0
.LNG            WORD    0

; The next card of the deck: out of the macro being called, or the file.
RDLN            SUBR
.L              GET     MDEP
                JNZ     .M
                JSX     GETLN
                EXIT    RDLN
.M              JSX     LSTC
                CALL    MLINE
                JZ      .L              ; the macro over?
                LDW     LSTON
                SLL     1
                STW     LPND
                LDW     =1
.X              EXIT    RDLN

; The deck from its first file, and the file open let go.
RDBEG           SUBR
                CLR
                STW     FILEI
                PUT     MCOUNT
                PUT     MDEP
                LDW     =MSTK-4
                PUT     MFRAME
                EXIT    RDBEG

RDEND           SUBR
                JSX     LSTC
                LDW     FCH
                JMI     .X
                CALL    K.CLOSE
                LDW     =X'FFFF'
                STW     FCH
.X              EXIT    RDEND

; ---------------------------------------------------------------- the listing
; A character of the card as it was punched, ACR, for a file that is
; listed: a tab is blanks to the next eighth column.
RAWC            SUBR
                CMW     =L.KCR
                JEQ     .X
.L              STW     .C
                CMW     =X'0089'
                SNE
                LDW     =' '
                STW     .P
                LDW     RAWN
                CMW     =LMAX
                JGE     .X
                ADD     RAW
                CAX
                LDW     .P
                STW     *0
                INC     RAWN
                LDW     .C
                CMW     =X'0089'
                JNE     .X
                LDW     RAWN
                AND     =7
                JZ      .X
                LDW     .C
                JMP     .L
.X              EXIT    RAWC
.C              WORD    0
.P              WORD    0

; The card in hand, once all its words are known: LPND is 1 for one of the
; file's and 2 for a macro's, and zero for none to list.
LSTC            SUBR
                LDW     LPND
                JNZ     .GO
                EXIT    LSTC
.GO             JSX     LWDS
                LDW     LPND
                CMW     =2
                JEQ     .MAC
                LDW     RAW
                STW     .Q
.F              LDW     RAWN
                JZ      .X
                SUB     =1
                STW     RAWN
                LDX     .Q
                LDW     *0
                JSX     LPUT
                INC     .Q
                JMP     .F
.MAC            LDW     ='+'
                JSX     LPUT
                LDW     LINBEG
                STW     .Q
                LDW     =1
                STW     .C
                LDW     =16             ; its fields set out again: the operation
                STW     .T              ; in column 16, and the operand in 24
.M              LDX     .Q
                LDW     *0
                JZ      .X
                CMW     =MARK
                JEQ     .DOT
                CMW     =' '
                JNE     .M1
                LDW     .T
                JZ      .MB
.PAD            LDW     =' '
                JSX     LPUT
                INC     .C
                CMW     .T
                JLT     .PAD
                LDW     =24
                SUB     .T
                JZ      .PD
                LDW     =24
.PD             STW     .T              ; 16, 24, and then none
.PS             INC     .Q              ; past all the blanks there
                CAX
                LDW     *0
                CMW     =' '
                JEQ     .PS
                JMP     .M
.DOT            INC     .Q              ; a bound name's: its scope is not shown
                LDW     ='.'
                JMP     .M1
.MB             LDW     =' '
.M1             JSX     LPUT
                INC     .C
                INC     .Q
                JMP     .M
.X              JSX     LEND
                CLR
                STW     LPND
                EXIT    LSTC
.Q              WORD    0
.C              WORD    0               ; the column
.T              WORD    0               ; and the next field's

; A literal's cell, on a line of its own.
LSTL            SUBR
                LDW     LWN
                JZ      .X
                JSX     LWDS
                JSX     LEND
.X              EXIT    LSTL

; The address and the words, or as many blanks.
LWDS            SUBR
                LDW     LWA
                JSX     LHEX
                LDW     =' '
                JSX     LPUT
                LDW     =LW
                STW     .Q
.L              LDW     =' '
                JSX     LPUT
                LDX     .Q
                LDW     *0
                JSX     LHEX
                LDW     LWN
                SAZ
                SUB     =1
                STW     LWN
                INC     .Q
                CMW     =LW+4
                JNE     .L
                LDW     =' '
                JSX     LPUT
                CLR
                STW     LWN
                EXIT    LWDS
.Q              WORD    0

; ACR in hexadecimal, or if there is no word left four blanks.
LHEX            SUBR
                STW     .V
                LDW     =4
                STW     .K
.L              LDW     LWN
                JNZ     .D
                LDW     =' '
                JMP     .P
.D              LDW     .V
                SRL     12
                CMW     =10
                SLS                     ; a letter?
                ADD     =7
                ADD     ='0'
.P              JSX     LPUT
                LDW     .V
                SLL     4
                STW     .V
                LDW     .K
                SUB     =1
                STW     .K
                JNZ     .L
                EXIT    LHEX
.V              WORD    0
.K              WORD    0

LEND            SUBR
                LDW     =L.KCR
                JSX     LPUT
                LDW     =L.KLF
                JSX     LPUT
                EXIT    LEND

LPUT            SUBR
                ORI     LCH
                CALL    K.PUTC
                JNZ     .E
                EXIT    LPUT
.E              STW     ERCOD
                LDW     =LSTNM
                STW     ERRNM
                LDW     ERCOD
                JMP     FERR

; A word of the card's, EW: the first four are kept.
LSTW            SUBR
                LDW     LWN
                JNZ     .G
                GET     HERE
                STW     LWA
                CLR
.G              CMW     =4
                JGE     .X
                ADD     =LW
                STW     .Q
                GET     EW
                LDX     .Q
                STW     *0
                INC     LWN
.X              EXIT    LSTW
.Q              WORD    0

; ---------------------------------------------------------------- the object text
; A byte into the record: a zero, ninety-two of text, and the sum of them
; folded.
OBYTE           SUBR
                STW     .B
                LDW     ORN
                JNZ     .B1
                STW     OSUM
                JSX     OPUT
.B1             LDW     .B
                ADD     OSUM
                STW     OSUM
                LDW     .B
                JSX     OPUT
                INC     ORN
                CMW     =92
                JNE     .X
                LDW     OSUM
                SRL     8
                ADD     OSUM
                AND     =X'00FF'
                JSX     OPUT
                CLR
                STW     ORN
.X              EXIT    OBYTE
.B              WORD    0

OPUT            SUBR
                ORI     OCH
                CALL    K.PUTC
                JNZ     .E
                EXIT    OPUT
.E              STW     .V
                LDW     =OUTN
                STW     ERRNM
                LDW     .V
                JMP     FERR
.V              WORD    0

; A code byte, in ACR's high half, and a word, in OWRD.
OCODE           SUBR
                SRL     8
                JSX     OBYTE
                LDW     OWRD
                JSX     OWORD
                EXIT    OCODE
OWORD           SUBR
                STW     .W
                SRL     8
                JSX     OBYTE
                LDW     .W
                AND     =X'00FF'
                JSX     OBYTE
                EXIT    OWORD
.W              WORD    0

; The text begun: every segment's size, and whether it has to be inside a
; byte page.
OBEG            SUBR
                CLR
                STW     .K
                STW     TOTAL
.L              LDW     .K
                ADD     =SEGSZ
                CAX
                LDW     *0
                STW     OWRD
                ADD     TOTAL
                STW     TOTAL
                LDW     .K
                ADD     =SEGBY
                CAX
                LDW     *0
                JNZ     .BY
                LDW     OWRD
                CMW     =2049
                JLT     .OK
.BIG            LDW     =X.BIG
                JMP     FATAL
.BY             LDW     OWRD
                CMW     =1025
                JGE     .BIG
                LDW     =X'0B00'
                JMP     .PUT
.OK             LDW     =X'0A00'
.PUT            JSX     OCODE
                INC     .K
                CMW     NSEG
                JLT     .L
                EXIT    OBEG
.K              WORD    0

; A word of the module: EW, its kind EK and, unless that is a number or
; reserved, the segment EG whose address it has.  A run of one kind goes
; out together, sixteen words to a code.
OBJW            SUBR
                LDW     LSTON
                SAZ
                JSX     LSTW
                GET     EK
                STW     .K
                GET     EG
                STW     .G
                LDW     .K
                CMW     =K.A
                JEQ     .NOG
                CMW     =K.RES
                JNE     .SEG
.NOG            LDW     OAGN
                STW     .G
.SEG            LDW     RUNN
                JZ      .NEW
                LDW     .K
                CMW     RUNK
                JNE     .NEW
                LDW     .G
                CMW     OAGN
                JNE     .NEW
                LDW     .K
                CMW     =K.RES
                JEQ     .ADD
                CMW     =K.SMB
                JEQ     .NEW
                LDW     RUNN
                CMW     =16
                JLT     .ADD
.NEW            JSX     OFLUSH
                LDW     .G
                JSX     OBASE
                LDW     .K
                STW     RUNK
.ADD            LDW     .K
                CMW     =K.RES
                JEQ     .CNT
                LDW     =RUNB
                ADD     RUNN
                STW     .Q
                GET     EW
                LDX     .Q
                STW     *0
.CNT            INC     RUNN
                EXIT    OBJW
.K              WORD    0
.G              WORD    0
.Q              WORD    0

; The base the loader adds is ACR's segment's from here on.
OBASE           SUBR
                CMW     OAGN
                JEQ     .X
                STW     OAGN
                STW     OWRD
                LDW     =X'0D00'
                JSX     OCODE
.X              EXIT    OBASE

; The run in hand, out.
OFLUSH          SUBR
                LDW     RUNN
                JNZ     .GO
                EXIT    OFLUSH
.GO             STW     OWRD
                LDW     RUNK
                CMW     =K.RES
                JNE     .F1
                LDW     =X'0400'
                JSX     OCODE
                JMP     .X
.F1             CMW     =K.SMB
                JNE     .F2
                LDW     RUNB
                STW     OWRD
                LDW     =X'0300'
                JSX     OCODE
                JMP     .X
.F2             CMW     =K.B11I
                JNE     .F3
                LDW     =K.B11
.F3             SLL     4
                ADD     =X'007F'
                ADD     RUNN
                JSX     OBYTE
                LDW     =RUNB
                STW     .Q
.L              LDX     .Q
                LDW     *0
                JSX     OWORD
                INC     .Q
                LDW     RUNN
                SUB     =1
                STW     RUNN
                JNZ     .L
.X              CLR
                STW     RUNN
                EXIT    OFLUSH
.Q              WORD    0

; The next segment's text.
OSEG            SUBR
                JSX     OFLUSH
                GET     SEG
                STW     OAGN
                STW     OWRD
                LDW     =X'0C00'
                JSX     OCODE
                EXIT    OSEG

; The entry, its top bit set, or zero for none; and the record filled out.
OEND            SUBR
                JSX     OFLUSH
                GET     ENTV
                STW     OWRD
                JZ      .N              ; none?
                GET     ENTS
                JSX     OBASE
                GET     ENTV
                STW     OWRD            ; which OBASE used
.N              LDW     =X'0600'
                JSX     OCODE
.L              LDW     ORN
                JZ      .X
                CLR
                JSX     OBYTE
                JMP     .L
.X              EXIT    OEND

; ---------------------------------------------------------------- complaints
; ACR says which.  Only the second pass complains, and once to a card:
; the file and line, what is wrong, and the card.
ERR             SUBR
                STW     ERCOD
                GET     PASS
                JZ      .X
                GET     ERRD
                JNZ     .X
                LDW     =1
                PUT     ERRD
                INC     NERR
                JSX     SAYERR
                LDW     LINBEG
                STW     .Q
.L              LDX     .Q
                LDW     *0
                JZ      .D
                CMW     =MARK
                JNE     .C              ; a bound name's dot
                INC     .Q
                LDW     ='.'
.C              JSX     L.PUTC
                INC     .Q
                JMP     .L
.D              JSX     L.NL
.X              EXIT    ERR
.Q              WORD    0

SAYERR          SUBR
                LDW     FILEI
                JZ      .M
                SUB     =1
                MPY     =5
                ADD     =FILES
                JSX     PNAME
                LDW     LINNO
                JSX     L.DEC
                LDW     =' '
                JSX     L.PUTC
.M              LDW     ERCOD
                SLL     1
                ADD     =ETAB
                JSX     L.MSG
                JSX     L.NL
                EXIT    SAYERR

; What there is no going on from.
FATAL           STW     ERCOD
                JSX     SAYERR
                JMP     L.EXIT

; The name ACR addresses, and a blank.
PNAME           SUBR
                SLL     1
                STW     .Q
                LDW     =8
                STW     .N
.L              LDW     .N
                CMW     =2
                JNE     .C
                LDW     ='.'
                JSX     L.PUTC
.C              LDX     .Q
                CLR
                LDB     *0
                SAZ
                JSX     L.PUTC
                INC     .Q
                LDW     .N
                SUB     =1
                STW     .N
                JNZ     .L
                LDW     =' '
                JSX     L.PUTC
                EXIT    PNAME
.Q              WORD    0
.N              WORD    0

; ---------------------------------------------------------------- the cells
FILES           RES     NFMAX*5+5       ; the deck's names, and one too many
NFILE           WORD    0
FILEI           WORD    0               ; the next to open
FCH             WORD    X'FFFF'         ; the channel of the one open, or minus
LINNO           WORD    0
ERCOD           WORD    0
ERRNM           WORD    0               ; whose name a file call's error is about
OUTN            WORD    0,0,0,'RX',0
OMODE           WORD    1               ; how to open it: 3 if it may load high
OPTQ            WORD    0               ; where OPTS put a zero
OPTW            WORD    0
LSTF            RES     NFMAX+1         ; which files are listed,
LSTQ            WORD    0               ; and whether any is
LSTNM           WORD    0,0,0,'LS',0
LCH             WORD    0               ; the listing's channel, times 256
LSTON           WORD    0               ; the file being read is listed
LPND            WORD    0               ; a card waits to be (LSTC)
LWN             WORD    0               ; how many words it has so far,
LWA             WORD    0               ; the first one's address,
LW              RES     4               ; and they
RAW             WORD    0               ; the card with its comment,
RAWN            WORD    0               ; and its length
LINBEG          WORD    0               ; the card
OCH             WORD    0               ; the module's channel, times 256
ORN             WORD    0               ; bytes of text in the record
OSUM            WORD    0
OWRD            WORD    0
OAGN            WORD    0               ; the segment the loader adds the base of
RUNK            WORD    0
RUNN            WORD    0
RUNB            RES     16
TOTAL           WORD    0
NERR            WORD    0
NSEG            WORD    0               ; segments, from the first pass
                LPOOL

ETAB            WORD    EM0*2,EM1*2,EM1*2,EM2*2,EM2*2,EM3*2,EM3*2,EM4*2
                WORD    EM4*2,EM5*2,EM5*2,EM6*2,EM6*2,EM7*2,EM7*2,EM8*2
                WORD    EM8*2,EM9*2,EM9*2,EM10*2,EM10*2,EM11*2,EM11*2,EM12*2
                WORD    EM12*2,EM13*2,EM13*2,EM14*2
EM0             TEXT    "SYNTAX"
EM1             TEXT    "UNDEFINED "
EM2             TEXT    "DEFINED TWICE "
EM3             TEXT    "NO SUCH OPERATION "
EM4             TEXT    "OUT OF RANGE"
EM5             TEXT    "NO PAGE SELECTED"
EM6             TEXT    "BAD RELOCATION"
EM7             TEXT    "TOO LONG"
EM8             TEXT    "DEFINED BELOW "
EM9             TEXT    "MACRO "
EM10            TEXT    "ENDC OUT OF PLACE "
EM11            TEXT    "NO END"
EM12            TEXT    "TOO BIG FOR A PAGE"
EM13            TEXT    "TABLES FULL "
EM14            EQU     $
MUSE            MSG     "ASM FILE ... (.AS), THE MODULE CALLED AFTER THE LAST\r\n/L LISTS A FILE, /H: MAY LOAD HIGH\r\n"
MWORDS          MSG     " WORDS\r\n"
MERRS           MSG     " ERRORS\r\n"

                SEG
; ---------------------------------------------------------------- a pass
DECK            SUBR
                CLR
                STW     HERE
                STW     SEG
                STW     SEL
                STW     CDEP
                STW     CSKP
                STW     PARTN
                STW     ENDF
                PUT     STRICT
                PUT     DBLF
                CALL    RDBEG
                LDW     =SC.TOP
                PUT     CURSC
                LDW     PASS
                JNZ     .P2
                STW     LITS            ; the lists the first pass makes
                STW     POOLS
                STW     PUTOFF
                STW     LIBS
                LDW     =SEGBY
                CAX
                CLR
                STW     *0
                STW     *1
                STW     *2
                STW     *3
                LDW     =POOLS
                STW     POOL            ; where the next pool is linked in,
                JMP     .L
.P2             LDW     POOLS           ; or the next to lay down
                STW     POOL
.L              CALL    RDLN
                JZ      .X
                JSX     CARD
                LDW     ENDF
                JZ      .L
.X              LDW     ENDF
                JNZ     .Y
                STW     ERRD
                LDW     =X.END
                CALL    ERR
.Y              LDW     CDEP
                JZ      .Z
                LDW     =X.CND          ; a TRUE or FALS still open
                CALL    ERR
.Z              CALL    RDEND
                JSX     SEGEND
                LDW     SEG
                ADD     =1
                PUT     NSEG
                EXIT    DECK

; The segment's size, kept.
SEGEND          SUBR
                LDW     SEG
                ADD     =SEGSZ
                CAX
                LDW     HERE
                STW     *0
                EXIT    SEGEND

; ---------------------------------------------------------------- a card
CARD            SUBR
                CLR
                STW     ERRD
                STW     LBL
                STW     OPE
                STW     OPF
                STW     OPK
                GET     LINE
                PUT     P
                CAX
                LDW     *0
                CMW     =' '
                JEQ     .OP
                CALL    SCNAM           ; a label
                JNZ     .L1
                LDW     =X.SYN
                JMP     .ERR
.L1             GET     NM
                PUT     LBN
                GET     NM+1
                PUT     LBN+1
                GET     NM+2
                PUT     LBN+2
                GET     NMS
                PUT     LBN+3
                INC     LBL
                GET     P
                CAX
                LDW     *0
                CMW     =':'
                JNE     .OP
                CALL    ADV
.OP             CALL    SKPB
                JZ      .SKIP
                INC     OPF             ; an operation
                CALL    SCNAM
                LDW     =SC.OP
                PUT     NMS
                CLR
                CALL    LOOK
                STW     OPE
                JZ      .SKIP
                CAX
                LDW     *S.VAL
                STW     OPV
                LDW     *S.FLG
                AND     =F.CLS
                STW     OPK

.SKIP           LDW     =X'7FFF'        ; which directive, if it is one
                STW     DIR
                LDW     OPK
                CMW     =C.DIR
                JNE     .S0
                LDW     OPV
                STW     DIR
.S0             LDW     LSKIP           ; in a library part left out nothing
                JZ      .S1             ; counts but the next LIBR
                LDW     DIR
                CMW     =D.LIBR
                JEQ     .GO
                JMP     CARDX
.S1             LDW     CSKP            ; and in the half not taken of a TRUE
                JZ      .S4             ; or FALS, only what nests
                LDW     DIR
                CMW     =D.ENDC
                JEQ     .GO
                CMW     =D.MACR
                JNE     .S2
                CLR
                CALL    MDEF
                JMP     CARDX
.S2             CMW     =D.FALS
                JGT     CARDX
                INC     CDEP
                JMP     CARDX

.S4             LDW     LBL
                JZ      .GO
                LDW     DIR             ; whose label is its own business?
                CMW     =D.EQU
                JEQ     .GO
                CMW     =D.MACR
                JEQ     .GO
                CMW     =D.SUBR
                CLR
                SNE
                LDW     =1              ; a routine is entered at its second word
                ADD     HERE
                STW     DV
                LDW     SEG
                ADD     =X'0100'
                STW     DF
                JSX     DEFN
                STW     .E
                GET     LBN+3
                JNZ     .GO             ; and dotted names are its own now
                GET     MDEP
                JNZ     .GO
                LDW     .E
                PUT     CURSC

.GO             LDW     OPF
                JZ      CARDX
                LDW     OPE
                JNZ     .G1
                JSX     EMITA           ; a word, for want of knowing better
                LDW     =X.OP
.ERR            CALL    ERR
                JMP     CARDX
.G1             LDW     OPK
                ADD     =CTAB-1
                CAX
                LDW     *0
                CAX
                JMP     *0
.E              WORD    0

; Where the handler of every class comes back to, its operand read.
CDONE           CALL    SKPB
                JZ      CARDX
                LDW     =X.SYN
                CALL    ERR
CARDX           EXIT    CARD

CTAB            WORD    HMEM,HNON,HSKP,HNIB,HLIT,HDIO,HTWO,HDIR,HMAC

; ---------------------------------------------------------------- the instructions
HSKP            CLR
                STW     SEL
HNON            LDW     OPV
                JSX     EMITA
                JMP     CDONE

HNIB            JSX     NIB
                ORI     OPV
                JSX     EMITA
                LDW     OPV
                AND     =X'FFE0'
                CMW     =X'0080'
                JNE     CDONE
HSEL            LDW     =1              ; a page selection, for what is next
                STW     SEL
                JMP     CDONE

HLIT            CLR
                STW     SEL
                CALL    EXPR
                LDW     EV
                ADD     =128
                JMI     .R
                CMW     =384
                JLT     .P
.R              LDW     =X.RNG
                CALL    ERR
.P              LDW     EV
                AND     =X'00FF'
                ORI     OPV
                JSX     EMITA
                JMP     CDONE

HDIO            JSX     NIB
                SLL     4
                ORI     OPV
                STW     OPV
                JSX     COMMA
                JZ      DSYN
                JSX     NIB
                ORI     OPV
                JSX     EMITA
                JMP     CDONE

; MPY and DIV: a second word that is a whole address.
HTWO            CLR
                STW     SEL
                LDW     OPV
                JSX     EMITA
                CALL    SKPB
                CMW     ='='
                JNE     .X
                JSX     LITR
                JMP     .P
.X              CALL    EXPR
.P              LDW     EN
                CMW     =2
                JGE     .REL
                LDW     EV
                JPL     .E
                LDW     =X.RNG
                JMP     .ERR
.REL            LDW     =X.REL
.ERR            CALL    ERR
.E              JSX     EMITV
                JMP     CDONE

; A memory reference.
HMEM            LDW     SEL
                STW     SELP            ; the selection it is under
                CLR
                STW     SEL
                STW     IDX
                STW     SLASH
                STW     BYT
                LDW     OPV             ; X'3000' to X'5000' take bytes
                CMW     =X'3000'
                JLT     .W
                CMW     =X'5000'
                JGT     .W
                INC     BYT
.W              CALL    SKPB
                CMW     ='='
                JNE     .N
                LDW     OPV             ; and X'8000' up only read
                JPL     .N
                JSX     LITR
                JMP     .DIR
.N              CMW     ='*'
                JNE     .N1
                LDW     =X'0800'
                STW     IDX
                CALL    ADV
                CALL    SKPB
.N1             CMW     ='/'
                JNE     .N2
                INC     SLASH
                CALL    ADV
                JMP     .N3
.N2             LDW     BYT             ; the locations in a byte address are
                PUT     DBLF            ; words, and count twice
.N3             CALL    EXPR
                CLR
                PUT     DBLF
                LDW     SLASH
                JZ      .N4
                LDW     EV
                SLL     1
                STW     EV
                LDW     EN
                SLL     1
                STW     EN
.N4             LDW     IDX
                JNZ     .IX
.DIR            LDW     EN
                JNZ     .LOC
                LDW     SELP            ; an address: in what page?
                JNZ     .NUM
                LDW     EU
                JNZ     .LATE
                LDW     =X.PAG
                CALL    ERR
                JMP     .NUM
.LATE           LDW     PASS            ; one not known yet that takes bytes:
                JNZ     .NUM            ; it may want this segment to be in a
                LDW     BYT             ; byte page
                JZ      .NUM
                CLR
                JSX     DEFER
.NUM            LDW     =K.A
                STW     EK
                JMP     .E
.LOC            SUB     =1
                CMW     BYT
                JNE     .REL
                LDW     =K.W11
                STW     EK
                LDW     BYT
                JZ      .L1
                LDW     =K.B11
                STW     EK
                JSX     SETBY
.L1             LDW     ES
                STW     EG
                CMW     SEG
                JEQ     .E
                LDW     SELP
                JNZ     .E
                LDW     =X.PAG          ; the other segment's
                CALL    ERR
                JMP     .E
.REL            LDW     =X.REL
                CALL    ERR
                JMP     .NUM
.IX             LDW     =K.A
                STW     EK
                LDW     EN
                JZ      .I1
                LDW     BYT             ; a location under the index has to
                JZ      .REL            ; be a byte's
                LDW     EN
                CMW     =2
                JNE     .REL
                LDW     =K.B11I
                STW     EK
                LDW     ES
                STW     EG
.I1             LDW     BYT
                JNZ     .E
                LDW     EV
                AND     =X'F800'
                JZ      .E
                LDW     =X.RNG
                CALL    ERR
.E              LDW     EV
                AND     =X'07FF'
                ORI     OPV
                ORI     IDX
                JSX     EMIT
                LDW     OPV             ; a JSX may have arguments behind it,
                CMW     =X'2000'        ; the last with its top bit set
                JNE     CDONE
.ARG            JSX     COMMA
                JZ      CDONE
                CALL    SKPB
                CMW     =','
                JNE     .A1
                CLR                     ; one left out is a zero
                JSX     EMITA
                JMP     .ARG
.A1             JSX     DATW
                CALL    SKPB
                CMW     =','
                JEQ     .A2
                LDW     EV
                ORI     =X'8000'
                STW     EV
.A2             JSX     EMITV
                JMP     .ARG

; Its segment has to be inside a byte page.
SETBY           SUBR
                LDW     ES
                ADD     =SEGBY
                CAX
                LDW     =1
                STW     *0
                EXIT    SETBY

; ---------------------------------------------------------------- the directives
HMAC            LDW     OPV
                CALL    MCALL
                JMP     CDONE

HDIR            LDW     OPV
                CMW     =D.SUBR
                JLT     .G
                CLR                     ; what lays down words, or leaves off
                STW     SEL
.G              LDW     OPV
                ADD     =DTAB
                CAX
                LDW     *0
                CAX
                JMP     *0
DTAB            WORD    DTRUE,DTRUE,DENDC,DMACR,DLIBR,DEQU,DSUBR,DEXIT,DEXCH
                WORD    DSMB,DWORD,DBYTE,DTEXT,DTEXT,DRES,DLPOOL,DSEG,DEND,DENDM,DORG

DTRUE           INC     CDEP
                LDW     =1
                PUT     STRICT
                CALL    EXPR
                LDW     EV
                STW     .L
                CLR
                STW     .R
.C              CALL    SKPB            ; the relation: less 1, equal 2,
                CMW     ='<'            ; greater 4, whichever are there
                JNE     .C1
                LDW     =1
                JMP     .C3
.C1             CMW     ='='
                JNE     .C2
                LDW     =2
                JMP     .C3
.C2             CMW     ='>'
                JNE     .C4
                LDW     =4
.C3             ORI     .R
                STW     .R
                CALL    ADV
                JMP     .C
.C4             CALL    EXPR
                CLR
                PUT     STRICT
                LDW     .L
                CMW     EV
                LDW     =2
                SEQ
                LDW     =4
                SLS
                JMP     .C5
                LDW     =1
.C5             AND     .R
                JZ      .C6
                LDW     =1
.C6             CMW     OPV             ; TRUE is 0 and FALS 1
                JNE     CDONE
                LDW     CDEP            ; the half not taken
                STW     CSKP
                JMP     CDONE
.L              WORD    0
.R              WORD    0

DENDC           LDW     CDEP
                JNZ     .O
                LDW     =X.CND
                CALL    ERR
                JMP     CDONE
.O              CMW     CSKP
                JNE     .N
                CLR
                STW     CSKP
.N              LDW     CDEP
                SUB     =1
                STW     CDEP
                JMP     CDONE

DMACR           LDW     LBL
                JZ      DSYN
                LDW     =1
                CALL    MDEF
                JMP     CDONE
DENDM           LDW     =X.MAC
                CALL    ERR
                JMP     CDONE
DSYN            LDW     =X.SYN
                CALL    ERR
                JMP     CDONE

; A library part begins, or with no names only ends.  It is left out
; unless TAKEN says something wanted it; the first pass keeps who is
; listed, for LIBCHK.
DLIBR           LDW     =SC.TOP
                PUT     CURSC
                CLR
                STW     LSKIP
                CALL    SKPB
                JZ      CDONE
                LDW     PARTN
                CMW     =PMAX
                JLT     .P
                LDW     =X.FUL
                SMB     FATAL
                JMP     FATAL
.P              ADD     =TAKEN
                STW     .T
                CAX
                LDW     *0
                ORE     =1
                STW     LSKIP
                INC     PARTN
.N              CALL    SCNAM
                JZ      DSYN
                LDW     PASS
                JNZ     .C
                LDW     =1
                CALL    LOOK
                STW     .S
                LDW     =3
                CALL    ALOC
                CAX
                LDW     LIBS
                STW     *0
                LDW     .S
                STW     *1
                LDW     .T
                STW     *2
                STX     LIBS
.C              JSX     COMMA
                JNZ     .N
                JMP     CDONE
.T              WORD    0
.S              WORD    0

; Whether a part left out has a name that something wants: it is taken
; the next time, and the answer is not zero.
LIBCHK          SUBR
                CLR
                STW     .A
                LDW     LIBS
.L              STW     .N
                JNZ     .G
                LDW     .A
                EXIT    LIBCHK
.G              CAX
                LDX     *1
                LDW     *S.FLG
                AND     =F.DEF+F.REF
                CMW     =F.REF
                JNE     .NX
                LDX     .N
                LDX     *2
                LDW     *0
                JNZ     .NX
                LDW     =1
                STW     *0
                STW     .A
.NX             LDX     .N
                LDW     *0
                JMP     .L
.A              WORD    0
.N              WORD    0

DEQU            LDW     LBL
                JZ      DSYN
                CALL    EXPR
                LDW     PASS
                JNZ     .D
                LDW     EU
                JZ      .D
                CALL    LBNM            ; names something further down
                LDW     =1
                CALL    LOOK
                STW     .S
                CAX
                LDW     *S.FLG
                ORI     =F.LAT
                STW     *S.FLG
                LDW     .S
                JSX     DEFER
                JMP     CDONE
.D              LDW     EV
                STW     DV
                JSX     FLAGS
                STW     DF
                JSX     DEFN
                JMP     CDONE
.S              WORD    0

DSUBR           CLR
                JSX     EMITA
                LDW     =K.W11
                STW     EK
                LDW     SEG
                STW     EG
                LDW     HERE
                SUB     =1
                AND     =X'07FF'
                ORI     =X'6000'
                JSX     EMIT
                JMP     CDONE

DEXIT           CALL    EXPR
                LDW     =K.W11
                STW     EK
                LDW     ES
                STW     EG
                LDW     EV
                SUB     =1
                AND     =X'07FF'
                ORI     =X'9000'
                JSX     EMIT
                CLR
                STW     EV
                JSX     COMMA
                JZ      .N
                CALL    EXPR
.N              LDW     EV
                AND     =X'F800'
                JZ      .E
                LDW     =X.RNG
                CALL    ERR
.E              LDW     EV
                AND     =X'07FF'
                ORI     =X'2800'
                JSX     EMITA
                JMP     CDONE

DEXCH           LDW     =X'0A78'
                JSX     EMITA
                LDW     =X'0A78'
                JSX     EMITA
                JMP     CDONE

; A byte page is a word address less its last ten bits; a location's is
; the loader's to say.
DSMB            CALL    EXPR
                LDW     EN
                JZ      .A
                CMW     =1
                JNE     .R
                LDW     =K.SMB
                STW     EK
                LDW     ES
                STW     EG
                LDW     EV
                JSX     EMIT
                JMP     HSEL
.R              LDW     =X.REL
                CALL    ERR
.A              LDW     EV
                SRL     10
                AND     =X'001F'
                ORI     =X'0080'        ; SML, or from page 16 on SMU, whose
                JSX     EMITA           ; code is the next bit up
                JMP     HSEL

DWORD           JSX     DATW
                JSX     EMITV
                JSX     COMMA
                JNZ     DWORD
                JMP     CDONE

DBYTE           CALL    EXPR
                LDW     EV
                SLL     8
                STW     BWORK
                JSX     COMMA
                STW     .M
                JZ      .E
                CALL    EXPR
                LDW     EV
                AND     =X'00FF'
                ORI     BWORK
                STW     BWORK
                JSX     COMMA
                STW     .M
.E              LDW     BWORK
                JSX     EMITA
                LDW     .M
                JNZ     DBYTE
                JMP     CDONE
.M              WORD    0

; TEXT and STR, which may be an odd number of bytes.
DTEXT           CALL    SKPB
                CMW     ='"'
                JNE     DSYN
                CALL    ADV
.L              CALL    SGET
                JMI     CDONE
                SLL     8
                STW     BWORK
                CALL    SGET
                JPL     .P
                LDW     OPV
                CMW     =D.STR
                JEQ     .O
                LDW     =X.SYN
                CALL    ERR
.O              LDW     =X'FFFF'
                STW     .Z
                CLR
                JMP     .P1
.P              STW     .Z
.P1             ORI     BWORK
                JSX     EMITA
                LDW     .Z
                JPL     .L
                JMP     CDONE
.Z              WORD    0

KNOWN           SUBR                    ; an expression of what is known by now
                LDW     =1
                PUT     STRICT
                CALL    EXPR
                CLR
                PUT     STRICT
                EXIT    KNOWN
DRES            JSX     KNOWN
                LDW     EV
                JPL     .L
                LDW     =X.RNG
                CALL    ERR
                JMP     CDONE
.L              LDW     EV
                JZ      CDONE
                SUB     =1
                STW     EV
                LDW     =K.RES
                STW     EK
                CLR
                JSX     EMIT
                JMP     .L

DLPOOL          CALL    LSTC            ; the card in front of its literals
                JSX     LAY
                JMP     CDONE

; A module goes where the loader puts it, so an ORG can only say where it
; is already.
DORG            JSX     KNOWN
                LDW     EN
                CMW     =1
                JNE     .E
                LDW     ES
                CMW     SEG
                JNE     .E
                LDW     EV
                CMW     HERE
                JEQ     CDONE
.E              LDW     =X.REL
                CALL    ERR
                JMP     CDONE

DSEG            JSX     LAY
                JSX     SEGEND
                INC     SEG
                CMW     =4
                JLT     .O
                LDW     =X.BIG
                SMB     FATAL
                JMP     FATAL
.O              CLR
                STW     HERE
                LDW     PASS
                JZ      CDONE
                CALL    OSEG
                JMP     CDONE

DEND            JSX     LAY
                INC     ENDF
                CALL    EXPR
                LDW     ES
                STW     ENTS
                LDW     EN
                JNZ     .L
                LDW     EV              ; a zero says that it has none
                STW     ENTV
                JZ      CDONE
                JMP     .E
.L              CMW     =1
                JNE     .E
                LDW     EV
                ORI     =X'8000'
                STW     ENTV
                JMP     CDONE
.E              LDW     =X.REL
                CALL    ERR
                JMP     CDONE

; ---------------------------------------------------------------- words
; ACR, a word of the module: a number (EMITA), or of the kind EK.
EMITA           SUBR
                STW     EW
                LDW     =K.A
                STW     EK
                LDW     EW
                JSX     EMIT
                EXIT    EMITA

EMIT            SUBR
                STW     EW
                LDW     PASS
                JZ      .C
                CALL    OBJW
.C              INC     HERE
                EXIT    EMIT

; EV as a word of data, of the kind EN makes it.
EMITV           SUBR
                LDW     EN
                CMW     =3
                JLT     .K
.R              LDW     =X.REL
                CALL    ERR
                CLR
.K              JMI     .R
                JNZ     .L
                LDW     EV
                JSX     EMITA
                EXIT    EMITV
.L              STW     EK              ; 1 is K.W15 and 2 K.B16
                LDW     ES
                STW     EG
                LDW     EV
                JSX     EMIT
                EXIT    EMITV

; An operand of WORD's: /EXPR is an address in bytes.
DATW            SUBR
                CALL    SKPB
                CMW     ='/'
                JNE     .E
                CALL    ADV
                LDW     =1
                PUT     DBLF
.E              CALL    EXPR
                CLR
                PUT     DBLF
                EXIT    DATW

; 0 to 15, in ACR.
NIB             SUBR
                CALL    EXPR
                LDW     EV
                AND     =X'FFF0'
                JZ      .X
                LDW     =X.RNG
                CALL    ERR
.X              LDW     EV
                AND     =X'000F'
                EXIT    NIB

; Past a comma, if that is what is next, and not zero.
COMMA           SUBR
                CALL    SKPB
                CMW     =','
                JEQ     .Y
                CLR
                EXIT    COMMA
.Y              CALL    ADV
                LDW     =1
                EXIT    COMMA

; The label is DV, flags DF; the answer is its symbol.  The first pass
; keeps the first of two; the second finds the other.
DEFN            SUBR
                CALL    LBNM
                LDW     =1
                CALL    LOOK
                STW     .S
                CAX
                LDW     *S.FLG
                STW     .F
                LDW     PASS
                JNZ     .P2
                LDW     .F
                AND     =F.DEF+F.LAT
                JNZ     .X
                LDW     DV
                STW     *S.VAL
                LDW     .F
                ORI     DF
                ORI     =F.DEF
                STW     *S.FLG
                JMP     .X
.P2             LDW     .F
                AND     =F.SEE
                JNZ     .TW
                LDW     .F
                AND     =X'FF00'+F.SEG
                CMW     DF
                JNE     .TW
                LDW     DV
                CMW     *S.VAL
                JNE     .TW
                LDW     .F
                ORI     =F.SEE
                STW     *S.FLG
                JMP     .X
.TW             LDW     =X.TWO
                CALL    ERR
.X              LDW     .S
                EXIT    DEFN
.S              WORD    0
.F              WORD    0

; EN and ES as a symbol's flags have them.
FLAGS           SUBR
                LDW     EN
                SLL     8
                ORI     ES
                EXIT    FLAGS

; ---------------------------------------------------------------- literals
; A literal is five words: the next, its value and flags, its text if the
; value is not known, and its cell.  The first pass keeps those waiting
; for a pool in LITS; a pool is two words, the next pool and its first
; literal, and the second pass finds each where the first put it.
L.VAL           EQU     1
L.FLG           EQU     2
L.TXT           EQU     3
L.CEL           EQU     4
L.LEN           EQU     5

; The literal at the cursor: a location, EV.
LITR            SUBR
                CALL    ADV
                GET     P
                STW     .P
                LDW     =1
                PUT     NODOL
                CALL    EXPR
                CLR
                PUT     NODOL
                STW     .T
                JSX     FLAGS
                STW     .F
                LDW     .P              ; its text, not kept yet: what it is
                CALL    TEXTAT         ; known by if nothing else is

                LDW     PASS
                JNZ     .P2
                LDW     EU
                STW     .T
                LDW     LITS
                JMP     .L
.P2             LDX     POOL
                LDW     *1
.L              STW     .N
                JNZ     .G
                LDW     PASS
                JZ      .NEW
                CLR                     ; it is in error
                JMP     .X
.G              CAX
                LDW     *L.TXT
                JZ      .V
                LDW     PASS            ; known by its text: the second pass
                JNZ     .G1             ; has a value and no word of that
                LDW     .T
                JZ      .NX
.G1             LDW     *L.TXT
                CALL    SAME
                JNZ     .HIT
                JMP     .NX
.V              LDW     .T
                JNZ     .NX
                LDW     EV
                CMW     *L.VAL
                JNE     .NX
                LDW     .F
                CMW     *L.FLG
                JEQ     .HIT
.NX             LDX     .N
                LDW     *0
                JMP     .L
.HIT            LDX     .N
                LDW     *L.CEL
.X              STW     EV
                LDW     =1
                STW     EN
                LDW     SEG
                STW     ES
                EXIT    LITR

.NEW            LDW     .T
                JZ      .N1
                CALL    KEEP
                STW     .T
.N1             LDW     =L.LEN
                CALL    ALOC
                STW     .N
                CAX
                LDW     EV
                STW     *L.VAL
                LDW     .F
                STW     *L.FLG
                LDW     .T
                STW     *L.TXT
                CLR
                STW     *0
                STW     *L.CEL
                LDW     LITS            ; on the end of the list
                JNZ     .N2
                LDW     .N
                STW     LITS
                CLR
                JMP     .X
.N2             CAX
                LDW     *0
                JNZ     .N2
                LDW     .N
                STW     *0
                CLR
                JMP     .X
.P              WORD    0
.T              WORD    0
.F              WORD    0
.N              WORD    0

; The literals that are waiting, laid down here.
LAY             SUBR
                LDW     PASS
                JNZ     .P2
                LDW     =2
                CALL    ALOC
                STW     .N
                CAX
                CLR
                STW     *0
                LDW     LITS
                STW     *1
                LDX     POOL            ; on the end of the pools
                LDW     .N
                STW     *0
                STW     POOL
                CLR
                STW     .V
                LDW     LITS
.L              STW     .N
                JZ      .X1
                CAX
                LDW     *L.TXT
                JZ      .D
                CALL    EXPRAT         ; known by now?
                LDW     EU
                JNZ     .C
                JSX     FLAGS
                LDX     .N
                STW     *L.FLG
                LDW     EV
                STW     *L.VAL
                CLR
                STW     *L.TXT
.D              LDW     LITS            ; and one in front the same?
.D1             CMW     .N
                JEQ     .C
                STW     .Q
                CAX
                LDW     *L.TXT
                JNZ     .D2
                LDW     *L.VAL
                STW     .A
                LDW     *L.FLG
                LDX     .N
                CMW     *L.FLG
                JNE     .D2
                LDW     .A
                CMW     *L.VAL
                JNE     .D2
                LDW     *0              ; then it is not wanted
                LDX     .V
                STW     *0
                JMP     .L
.D2             LDX     .Q
                LDW     *0
                JMP     .D1
.C              LDW     HERE
                LDX     .N
                STW     *L.CEL
                STX     .V
                INC     HERE
                LDX     .N
                LDW     *0
                JMP     .L
.X1             CLR
                STW     LITS
                JMP     .X
.P2             LDX     POOL            ; the second pass: their values
                LDW     *1
.M              STW     .N
                JZ      .M2
                CAX
                LDW     *L.TXT
                JZ      .M1
                LDW     ERRD            ; what names nothing was complained of
                STW     .A              ; where it was used
                LDW     =1
                STW     ERRD
                LDW     *L.TXT
                CALL    EXPRAT
                LDW     .A
                STW     ERRD
                JMP     .M3
.M1             LDW     *L.VAL
                STW     EV
                LDW     *L.FLG
                STW     .A
                SRA     8
                STW     EN
                LDW     .A
                AND     =F.SEG
                STW     ES
.M3             JSX     EMITV
                CALL    LSTL
                LDX     .N
                LDW     *0
                JMP     .M
.M2             LDX     POOL
                LDW     *0
                STW     POOL
.X              EXIT    LAY
.N              WORD    0
.V              WORD    0
.Q              WORD    0
.A              WORD    0

; ---------------------------------------------------------------- what waits
; An expression with a name in it that is not known yet, put off until the
; first pass has seen the whole deck: ACR is the symbol it is the value of,
; or zero for the address of a byte.  Four words -- the next, the symbol,
; where the card was -- and the text.
DEFER           SUBR
                STW     .S
                LDW     =4
                CALL    ALOC
                CAX
                LDW     PUTOFF
                STW     *0
                LDW     .S
                STW     *1
                LDW     HERE
                STW     *2
                LDW     SEG
                STW     *3
                STX     PUTOFF
                GET     XBEG
                CALL    TEXTAT
                CALL    KEEP
                EXIT    DEFER
.S              WORD    0

; What was put off, settled: over and over, since one may wait for
; another, until nothing more comes of it.
SETTLE          SUBR
.A              CLR
                STW     .G
                LDW     PUTOFF
.L              STW     .N
                JZ      .E
                CAX
                LDW     *1
                STW     .S
                JMI     .NX             ; done with?
                LDW     *2
                STW     HERE
                LDW     *3
                STW     SEG
                LDW     .S              ; a byte reference's?
                JNZ     .W
                LDW     =1
                PUT     DBLF
.W              LDW     .N
                ADD     =4
                CALL    EXPRAT
                CLR
                PUT     DBLF
                LDW     EU
                JNZ     .NX
                LDW     =X'FFFF'
                LDX     .N
                STW     *1
                STW     .G
                LDW     .S
                JNZ     .SY
                LDW     EN
                CMW     =2
                JNE     .NX
                JSX     SETBY
                JMP     .NX
.SY             JSX     FLAGS
                LDX     .S
                ORI     *S.FLG
                ORI     =F.DEF
                STW     *S.FLG
                LDW     EV
                STW     *S.VAL
.NX             LDX     .N
                LDW     *0
                JMP     .L
.E              LDW     .G
                JNZ     .A
                EXIT    SETTLE
.G              WORD    0
.N              WORD    0
.S              WORD    0

; ---------------------------------------------------------------- the cells
PASS            WORD    0               ; zero for the first, one for the second
HERE            WORD    0
SEG             WORD    0
SEL             WORD    0               ; a page selection waits for its reference,
SELP            WORD    0               ; or was in front of this one
CDEP            WORD    0               ; the TRUEs and FALSes open,
CSKP            WORD    0               ; and the one not taken, or zero
LSKIP           WORD    0               ; in a library part left out
PARTN           WORD    0               ; library parts so far
ENDF            WORD    0               ; END read,
ENTV            WORD    0               ; and what it names
ENTS            WORD    0
ERRD            WORD    0               ; this card has been complained of
LBL             WORD    0               ; it has a label,
OPF             WORD    0               ; an operation,
OPE             WORD    0               ; whose symbol, value and class
OPV             WORD    0
OPK             WORD    0
DIR             WORD    0               ; which directive
IDX             WORD    0               ; the operand: indexed,
SLASH           WORD    0               ; in bytes,
BYT             WORD    0               ; of an instruction that takes them
DV              WORD    0
DF              WORD    0
EV              WORD    0               ; what an expression came to
EN              WORD    0
ES              WORD    0
EU              WORD    0
BWORK           WORD    0               ; two bytes, being put together
EW              WORD    0               ; a word, its kind,
EK              WORD    0               ; and whose address it has
EG              WORD    0
LITS            WORD    0
POOLS           WORD    0
POOL            WORD    0
PUTOFF          WORD    0
LIBS            WORD    0
SEGSZ           WORD    0,0,0,0
SEGBY           WORD    0,0,0,0
TAKEN           RES     PMAX
                SEG
; ---------------------------------------------------------------- macros
; Text copied from the cursor to .D on, a zero after it, with the names in
; it seen to.  CPMOD zero: an expression or a macro's argument, up to a
; comma or the end, its blanks dropped and its dotted names bound to the
; scope they are in.  One: a card of a macro's body, the parameters' names
; replaced by the arguments.  Quoted text is copied as it is.
CPY             SUBR
                STW     CPD
                ADD     =LMAX
                STW     CPE
.L              SMB     P
                LDX     P
                STX     .S
                LDW     *0
                STW     .C
                JZ      .X
                LDW     CPMOD
                JNZ     .T              ; the comma and the blank are
                LDW     .C              ; the argument's to look at
                CMW     =','
                JEQ     .X
                CMW     =' '
                JNE     .T
                JSX     ADV
                JMP     .L
.T              LDW     .C
                CMW     ='"'
                JEQ     .QU
                CMW     =X'00A7'
                JEQ     .QU
                CMW     =MARK
                JNE     .T1
                JSX     CPUT
                JSX     ADV
                JSX     CPUT
                JSX     ADV
                JMP     .RUN
.T1             CMW     ='.'
                JNE     .T2
                LDW     CPMOD
                JNZ     .ONE
                LDW     =MARK
                JSX     CPUT
                GET     CURSC
                JSX     CPUT
                JSX     ADV
                JMP     .RUN
.T2             CMW     ='0'
                JLT     .ONE
                CMW     ='9'
                JLE     .RUN
                JSX     CODE
                JZ      .ONE
                JSX     SCNAM           ; a name
                LDW     CPMOD
                JZ      .ASIS
                SMB     P
                LDX     P
                LDW     *0
                CMW     =X'00A7'
                JEQ     .ASIS           ; the X of an X'1F'?
                JSX     PARAM
                JZ      .ASIS
                STW     .S              ; the argument in its place
.ARG            LDX     .S
                LDW     *0
                JZ      .L
                JSX     CPUT
                INC     .S
                JMP     .ARG
.ASIS           LDW     .S
                PUT     P
.RUN            SMB     P
                LDX     P
                LDW     *0
                STW     .C
                JSX     CODE
                JZ      .L
                LDW     .C
                JSX     CPUT
                JSX     ADV
                JMP     .RUN
.ONE            LDW     .C
                JSX     CPUT
                JSX     ADV
                JMP     .L
.QU             LDW     .C              ; to the quote that ends it
                JSX     CPUT
.Q1             JSX     ADV
                JZ      .L
                JSX     CPUT
                CMW     .C
                JEQ     .Q2
                CMW     =X'00DC'
                JNE     .Q1             ; a backslash takes the next with it
                JSX     ADV
                JZ      .L
                JSX     CPUT
                JMP     .Q1
.Q2             JSX     ADV
                JMP     .L
.X              LDX     CPD
                CLR
                STW     *0
                STW     *1
                LDW     .C
                EXIT    CPY
.S              WORD    0
.C              WORD    0

CPUT            SUBR                    ; and ACR is as it was
                STW     .C
                LDW     CPD
                CMW     CPE
                JLT     .P
                LDW     =X.LNG
                CALL    ERR
                JMP     .X
.P              CAX
                LDW     .C
                STW     *0
                INC     CPD
.X              LDW     .C
                EXIT    CPUT
.C              WORD    0

; The argument for the parameter the name just read is, or zero.
PARAM           SUBR
                LDX     MFRAME
                LDW     *1
                STW     .Q              ; the count, then three words to each
                LDW     *2
                STW     .A
                LDX     .Q
                LDW     *0
                STW     .N
                INC     .Q
.L              LDW     .N
                JNZ     .L1
                EXIT    PARAM
.L1             LDX     .Q
                GET     NM
                CMW     *0
                JNE     .NO
                GET     NM+1
                CMW     *1
                JNE     .NO
                GET     NM+2
                CMW     *2
                JNE     .NO
                LDW     .A
                EXIT    PARAM
.NO             LDX     .A              ; past this argument
                LDW     *0
                JZ      .NX
                INC     .A
                JMP     .NO
.NX             INC     .A
                LDW     .Q
                ADD     =3
                STW     .Q
                LDW     .N
                SUB     =1
                STW     .N
                JMP     .L
.Q              WORD    0
.A              WORD    0
.N              WORD    0

; A MACRO card, its name in LBN: ACR is zero for one in a half of a TRUE
; or FALS that is not taken, whose body is only read past.  On the heap a
; macro is the count of its parameters, their names, and its cards, each
; with a zero after it and minus one after the last; minus two is in front
; of the address where it goes on in another block.
MDEF            SUBR
                STW     .K
                LDW     MDEP
                JZ      .OK
                LDW     =X.MAC          ; one macro defining another
                CALL    ERR
                EXIT    MDEF
.OK             LDW     .K
                JZ      .SK
                JSX     LBNM            ; its name
                LDW     =SC.OP
                PUT     NMS
                CLR
                JSX     LOOK
                STW     .S
                GET     PASS
                JNZ     .P2
                LDW     .S
                JNZ     .SK             ; there already: pass 2 says so
                LDW     =LMAX
                JSX     ROOM
                LDW     =1
                JSX     LOOK
                CAX
                LDW     =C.MAC+F.DEF
                STW     *S.FLG
                LDW     HP
                STW     *S.VAL
                STW     .H
                LDW     =1
                JSX     ALOC
                CLR
                STW     .N
.PAR            JSX     SKPB
                JZ      .PE
                JSX     SCNAM
                JZ      .PE
                INC     .N
                LDW     =3
                JSX     ALOC
                STW     .Q
                GET     NM
                LDX     .Q
                STW     *0
                GET     NM+1
                LDX     .Q
                STW     *1
                GET     NM+2
                LDX     .Q
                STW     *2
                JSX     SKPB
                CMW     =','
                JNE     .PE
                JSX     ADV
                JMP     .PAR
.PE             LDX     .H
                LDW     .N
                STW     *0
                JMP     .BODY
.P2             LDX     .S
                LDW     *S.FLG
                AND     =F.CLS
                CMW     =C.MAC
                JNE     .TW             ; one of the assembler's own?
                LDW     *S.FLG
                AND     =F.SEE
                JNZ     .TW
                LDW     *S.FLG
                ORI     =F.SEE
                STW     *S.FLG
                JMP     .SK
.TW             LDW     =X.TWO
                CALL    ERR
.SK             CLR
                STW     .K
.BODY           CALL    GETLN
                JNZ     .B1
                LDW     =X.MAC          ; no ENDM
                CALL    ERR
                EXIT    MDEF
.B1             GET     LINBEG
                PUT     P
                CAX
                LDW     *0
                CMW     =' '
                JNE     .B2
                JSX     SKPB
                JSX     SCNAM
                GET     NM
                CMW     =8564           ; END
                JNE     .B2
                GET     NM+1
                CMW     =13             ; M
                JEQ     .END
.B2             LDW     .K
                JZ      .BODY
                GET     LINBEG
                STW     .Q
                LDW     HP
                STW     .H
                LDW     =LMAX+2
                JSX     ROOM
                LDW     HP
                CMW     .H
                JEQ     .B3
                LDX     .H              ; on in another block
                STW     *1
                LDW     =X'FFFE'
                STW     *0
.B3             LDW     =1
                JSX     ALOC
                STW     .H
                LDX     .Q
                LDW     *0
                LDX     .H
                STW     *0
                JZ      .BODY
                INC     .Q
                JMP     .B3
.END            LDW     .K
                JZ      .X
                LDW     =1
                JSX     ALOC
                CAX
                LDW     =X'FFFF'
                STW     *0
.X              CLR                     ; the card is spent
                SMB     LINBEG
                LDX     LINBEG
                STW     *0
                GET     LINBEG
                PUT     P
                EXIT    MDEF
.K              WORD    0
.S              WORD    0
.H              WORD    0
.N              WORD    0
.Q              WORD    0

; A macro's call, ACR where the macro is and the cursor at its arguments:
; a frame of four words -- the next card of the body, the parameters, the
; arguments, the caller's scope -- which RDLN reads out.
MCALL           SUBR
                STW     .M
                LDW     MDEP
                CMW     =MMAX
                JLT     .M1
                LDW     =X.MAC
                CALL    ERR
.DROP           JSX     ADV             ; its arguments are not looked at
                JNZ     .DROP
                EXIT    MCALL
.M1             SLL     2
                ADD     =MSTK
                STW     .F
                LDX     .M
                LDW     *0
                STW     .N
                LDW     ABUF            ; the arguments go behind the
                STW     .A              ; caller's own
                LDW     MDEP
                JZ      .M2
                LDW     AEND
                STW     .A
.M2             LDW     .A
                STW     .Q
                CLR
                STW     CPMOD
                JSX     SKPB
                JZ      .FILL
.ARG            LDW     .N
                JNZ     .A1
                LDW     =X.MAC          ; more than it has parameters
                CALL    ERR
                JMP     .MANY
.A1             SUB     =1
                STW     .N
                LDW     ABUF
                ADD     =AMAX-LMAX
                CMW     .Q
                JGE     .A2
                LDW     =X.LNG
                CALL    ERR
                JMP     .MANY
.A2             LDW     .Q
                JSX     CPY
                STW     .C
                LDW     CPD
                ADD     =1
                STW     .Q
                LDW     .C
                CMW     =','
                JNE     .FILL
                JSX     ADV
                JMP     .ARG
.MANY           JSX     ADV
                JNZ     .MANY
.FILL           LDW     .N              ; one it was not given is nothing
                JZ      .GO
                SUB     =1
                STW     .N
                LDX     .Q
                CLR
                STW     *0
                INC     .Q
                JMP     .FILL
.GO             LDW     .Q
                STW     AEND
                LDX     .M
                LDW     *0
                MPY     =3
                ADD     .M
                ADD     =1
                LDX     .F
                STW     *0
                LDW     .M
                STW     *1
                LDW     .A
                STW     *2
                GET     CURSC
                LDX     .F
                STW     *3
                STX     MFRAME
                INC     MDEP
                INC     MCOUNT
                ORI     =X'8000'
                PUT     CURSC
                EXIT    MCALL
.M              WORD    0
.F              WORD    0
.N              WORD    0
.A              WORD    0
.Q              WORD    0
.C              WORD    0

; The next card of the macro being called into LINE, or zero and the call
; over.
MLINE           SUBR
                LDX     MFRAME
                LDW     *0
.ON             STW     .Q
                CAX
                LDW     *0
                JPL     .CARD
                CMW     =X'FFFE'
                JNE     .END
                LDW     *1
                JMP     .ON
.CARD           GET     P
                STW     .P
                LDW     .Q
                PUT     P
                LDW     =1
                STW     CPMOD
                GET     LINBEG
                JSX     CPY
                GET     P
                ADD     =1
                LDX     MFRAME
                STW     *0
                LDW     .P
                PUT     P
                LDW     =1
                EXIT    MLINE
.END            LDX     MFRAME
                LDW     *3
                PUT     CURSC
                LDX     MFRAME
                LDW     *2
                STW     AEND
                LDW     MFRAME
                SUB     =4
                STW     MFRAME
                LDW     MDEP
                SUB     =1
                STW     MDEP
                CLR
                EXIT    MLINE
.Q              WORD    0
.P              WORD    0

; ---------------------------------------------------------------- names
; One character on, and it.
ADV             SUBR
                INC     P
                CAX
                LDW     *0
                EXIT    ADV

; Past the blanks, and what is there.
SKPB            SUBR
.L              LDX     P
                LDW     *0
                CMW     =' '
                JNE     .X
                INC     P
                JMP     .L
.X              EXIT    SKPB

; A character as a name has it: 1 to 26, 27 to 36 for the digits, 37 for a
; dot and 38 for _, or zero for one a name cannot have.
CODE            SUBR
                CMW     ='A'
                JLT     .D
                CMW     ='Z'
                JGT     .L
                SUB     =X'00C0'
                EXIT    CODE
.L              CMW     =X'00E1'
                JLT     .U
                CMW     =X'00FA'
                JGT     .N
                SUB     =X'00E0'
                EXIT    CODE
.U              CMW     =X'00DF'
                JNE     .N
                LDW     =38
                EXIT    CODE
.D              CMW     ='0'
                JLT     .P
                CMW     ='9'
                JGT     .N
                SUB     ='0'-27
                EXIT    CODE
.P              CMW     ='.'
                JNE     .N
                LDW     =37
                EXIT    CODE
.N              CLR
                EXIT    CODE

; The name at the cursor into NM, and the scope it is in into NMS: zero if
; there is none.
SCNAM           SUBR
                CLR
                STW     NM
                STW     NM+1
                STW     NM+2
                STW     NMS
                STW     .N
                LDW     =NM
                STW     .W
                LDW     =3
                STW     .K
                LDX     P
                LDW     *0
                CMW     =MARK
                JNE     .D
                LDW     *1
                STW     NMS
                JSX     ADV
                JMP     .A
.D              CMW     ='.'
                JNE     .L
                LDW     CURSC
                STW     NMS
.A              JSX     ADV
.L              LDX     P
                LDW     *0
                JSX     CODE
                JZ      .E
                STW     .C
                LDW     .N
                CMW     =9
                JLT     .R
                LDW     =X.LNG
                CALL    ERR
                JMP     .A
.R              INC     .N
                LDX     .W              ; forty times what is there
                LDW     *0
                SLL     3
                STW     .T
                SLL     2
                ADD     .T
                ADD     .C
                STW     *0
                LDW     .K
                SUB     =1
                STW     .K
                JNZ     .A
                LDW     =3
                STW     .K
                INC     .W
                JMP     .A
.E              LDW     .N
                EXIT    SCNAM
.N              WORD    0
.W              WORD    0
.K              WORD    0
.C              WORD    0
.T              WORD    0

; The label's name back into NM.
LBNM            SUBR
                LDW     LBN
                STW     NM
                LDW     LBN+1
                STW     NM+1
                LDW     LBN+2
                STW     NM+2
                LDW     LBN+3
                STW     NMS
                EXIT    LBNM

; The symbol NM and NMS name.  ACR zero: zero if there is none; else one
; is made.
LOOK            SUBR
                STW     .M
                LDW     NM
                ORE     NM+1
                ORE     NM+2
                ORE     NMS
                AND     =NHASH-1
                ADD     HASH
                STW     .H
                CAX
.L              LDW     *0
                JZ      .NF
                CAX
                LDW     NM
                CMW     *S.NAM
                JNE     .L
                LDW     NM+1
                CMW     *S.NAM+1
                JNE     .L
                LDW     NM+2
                CMW     *S.NAM+2
                JNE     .L
                LDW     NMS
                CMW     *S.SCP
                JNE     .L
                CXA
                EXIT    LOOK
.NF             LDW     .M
                JNZ     .MK
                EXIT    LOOK
.MK             LDW     =S.LEN
                JSX     ALOC
                STW     .M
                LDX     .H
                LDW     *0
                STW     .T
                LDW     .M
                STW     *0
                CAX
                LDW     .T
                STW     *0
                LDW     NM
                STW     *S.NAM
                LDW     NM+1
                STW     *S.NAM+1
                LDW     NM+2
                STW     *S.NAM+2
                LDW     NMS
                STW     *S.SCP
                CLR
                STW     *S.VAL
                STW     *S.FLG
                CXA
                EXIT    LOOK
.M              WORD    0
.H              WORD    0
.T              WORD    0

; ACR words off the heap.  There is always room past them for a text, and
; the two words that say a macro goes on in another block.
ALOC            SUBR
                STW     .N
                JSX     ROOM
                LDW     HP
                STW     .R
                ADD     .N
                STW     HP
                LDW     .R
                EXIT    ALOC
.N              WORD    0
.R              WORD    0

; So many words in one block: in the next, if this has not as many.  A
; block's first word is the one after it, kept from one pass to the next.
ROOM            SUBR
                ADD     HP
                ADD     =LMAX+4
                CMW     HPEND
                JLT     .X
                LDX     HBLOCK
                LDW     HBASE
                STX     .B
                STW     .A
                LDW     .B              ; the first of all?
                JZ      .F
                LDW     *0
                STW     .A
.F              LDW     .A
                JNZ     .H
                LDW     =HBLK
                CALL    K.ALLHI
                JNZ     .G
                LDW     =X.FUL
                SMB     FATAL
                JMP     FATAL
.G              STW     .A
                CAX
                CLR
                STW     *0
                LDW     .B
                JNZ     .G1
                LDW     .A
                STW     HBASE
                JMP     .H
.G1             CAX
                LDW     .A
                STW     *0
.H              LDW     .A
                STW     HBLOCK
                ADD     =1
                STW     HP
                ADD     =HBLK-1
                STW     HPEND
.X              EXIT    ROOM
.A              WORD    0
.B              WORD    0

; The text at HP, just copied there: kept, and where it is.
KEEP            SUBR
                LDW     HP
                STW     .P
                LDW     CPD
                SUB     HP
                ADD     =1
                JSX     ALOC
                LDW     .P
                EXIT    KEEP
.P              WORD    0

; Whether the text ACR addresses is the one at HP.
SAME            SUBR
                STW     .A
                LDW     HP
                STW     .B
.L              LDX     .A
                LDW     *0
                LDX     .B
                CMW     *0
                JEQ     .E
                CLR
                EXIT    SAME
.E              JNZ     .N
                LDW     =1
                EXIT    SAME
.N              INC     .A
                INC     .B
                JMP     .L
.A              WORD    0
.B              WORD    0

; The text at ACR copied to HP, but not kept.
TEXTAT         SUBR
                STW     .T
                LDW     P
                STW     .P
                LDW     .T
                STW     P
                CLR
                STW     CPMOD
                LDW     HP
                JSX     CPY
                LDW     .P
                STW     P
                EXIT    TEXTAT
.T              WORD    0
.P              WORD    0

; The value of a text that was kept.
EXPRAT         SUBR
                STW     .T
                LDW     P
                STW     .P
                LDW     .T
                STW     P
                JSX     EXPR
                LDW     .P
                STW     P
                EXIT    EXPRAT
.T              WORD    0
.P              WORD    0

; ---------------------------------------------------------------- expressions
; The expression at the cursor, up to whatever cannot go on with it: its
; value EV, how many times over it is a location EN, whose segment ES, and
; EU, not zero if a name in it has no value yet.  A sum of products, with
; a stack for the parentheses: the sum so far, the sign of what is next,
; the product so far, whether one is being multiplied, and the minus in
; front of the parenthesis.
EXPR            SUBR
                LDW     P
                STW     XBEG
                CLR
                STW     XEU
                STW     XES
                STW     .DEP
                STW     XF
                LDW     =XSTK
                STW     .SP
.LEV            CLR
                STW     XS
                STW     XSN
                STW     XOP
                STW     XMU
.TERM           CLR
                STW     XNEG
.SIGN           JSX     SKPB
                CMW     ='-'
                JNE     .PAR
                LDW     XNEG
                ORE     =1
                STW     XNEG
                JSX     ADV
                JMP     .SIGN
.PAR            CMW     ='('
                JNE     .AT
                JSX     ADV
                LDW     .DEP
                CMW     =XDEEP
                JLT     .PU
                LDW     =X.SYN
                CALL    ERR
                JMP     .TERM
.PU             LDX     .SP
                LDW     XS
                STW     *0
                LDW     XSN
                STW     *1
                LDW     XOP
                STW     *2
                LDW     XP
                STW     *3
                LDW     XPN
                STW     *4
                LDW     XMU
                STW     *5
                LDW     XNEG
                STW     *6
                CXA
                ADD     =7
                STW     .SP
                INC     .DEP
                JMP     .LEV
.AT             JSX     ATOM
.VAL            LDW     XNEG
                JZ      .V1
                CLR
                SUB     AV
                STW     AV
                CLR
                SUB     AN
                STW     AN
.V1             LDW     XMU
                JNZ     .MUL
                LDW     AV
                STW     XP
                LDW     AN
                STW     XPN
                JMP     .NEXT
.MUL            LDW     XPN
                JZ      .M1
                LDW     AN
                JZ      .M1
                LDW     =X.REL          ; two locations
                CALL    ERR
.M1             LDW     AV
                STW     MULB
                LDW     XPN
                JSX     MUL
                STW     .T
                LDW     XP
                STW     MULB
                LDW     AN
                JSX     MUL
                ADD     .T
                STW     XPN
                LDW     AV
                JSX     MUL
                STW     XP
.NEXT           JSX     SKPB
                STW     .C
                CMW     ='*'
                JNE     .FOLD
                STW     XMU
                JSX     ADV
                JMP     .TERM
.FOLD           LDW     XOP
                JNZ     .SUB
                LDW     XS
                ADD     XP
                STW     XS
                LDW     XSN
                ADD     XPN
                STW     XSN
                JMP     .F1
.SUB            LDW     XS
                SUB     XP
                STW     XS
                LDW     XSN
                SUB     XPN
                STW     XSN
.F1             CLR
                STW     XMU
                STW     XOP
                LDW     .C
                CMW     ='+'
                JEQ     .F2
                CMW     ='-'
                JNE     .F3
                STW     XOP
.F2             JSX     ADV
                JMP     .TERM
.F3             LDW     .DEP
                JZ      .DONE
                SUB     =1
                STW     .DEP
                LDW     .C
                CMW     =')'
                JEQ     .F4
                LDW     =X.SYN
                CALL    ERR
                JMP     .F5
.F4             JSX     ADV
.F5             LDW     XS
                STW     AV
                LDW     XSN
                STW     AN
                LDW     .SP
                SUB     =7
                STW     .SP
                CAX
                LDW     *0
                STW     XS
                LDW     *1
                STW     XSN
                LDW     *2
                STW     XOP
                LDW     *3
                STW     XP
                LDW     *4
                STW     XPN
                LDW     *5
                STW     XMU
                LDW     *6
                STW     XNEG
                JMP     .VAL
.DONE           LDW     XS
                PUT     EV
                LDW     XEU
                PUT     EU
                LDW     XSN
                PUT     EN
                JNZ     .X
                STW     XES             ; a number is nobody's
.X              LDW     XES
                PUT     ES
                EXIT    EXPR
.DEP            WORD    0
.SP             WORD    0
.C              WORD    0
.T              WORD    0

; ACR times MULB, sixteen bits of it.
MUL             SUBR
                MPY     MULB
                AND     =X'7FFF'
                STW     .L
                CXA
                SLL     15
                ORI     .L
                EXIT    MUL
.L              WORD    0

; One thing in an expression: AV, and AN times over a location.
ATOM            SUBR
                CLR
                STW     AV
                STW     AN
                LDX     P
                LDW     *0
                CMW     ='$'
                JNE     .A1
                JSX     ADV             ; here
                LDW     NODOL
                JNZ     .SYN
                GET     HERE
                STW     AV
                GET     SEG
                ADD     =X'0100'
                JMP     .LOC
.A1             CMW     =X'00A7'
                JNE     .A2
                JSX     ADV             ; characters, two at most
                CMW     =X'00A7'
                JEQ     .SYN
.CH             JSX     ESC
                ORI     =X'0080'
                STW     .T
                LDW     AV
                SLL     8
                ORI     .T
                STW     AV
                LDX     P
                LDW     *0
                JZ      .SYN
                CMW     =X'00A7'
                JEQ     .CX
                LDW     AV
                AND     =X'FF00'
                JZ      .CH
                JMP     .SYN            ; a third
.CX             JSX     ADV
                EXIT    ATOM
.A2             CMW     =MARK
                JEQ     .NAME
                JSX     CODE
                JZ      .SYN
                CMW     =27
                JLT     .NAME
                CMW     =37
                JGE     .NAME
                CMW     =27             ; a number: 0x is the other way to
                JNE     .DEC            ; write one in hexadecimal
                LDX     P
                LDW     *1
                ORI     =X'0020'
                CMW     =X'00F8'
                JNE     .DEC
                JSX     ADV
                JSX     ADV
                JSX     HEX
                EXIT    ATOM
.DEC            LDX     P
                LDW     *0
                SUB     ='0'
                JMI     .DX
                CMW     =10
                JGE     .DX
                STW     .T
                LDW     AV
                SLL     1
                STW     AV
                SLL     2
                ADD     AV
                ADD     .T
                STW     AV
                JSX     ADV
                JMP     .DEC
.DX             EXIT    ATOM
.SYN            LDW     =X.SYN
                CALL    ERR
                EXIT    ATOM

.NAME           JSX     SCNAM
                LDX     P
                LDW     *0
                CMW     =X'00A7'
                JNE     .N1             ; X'1F'
                LDW     NM
                CMW     =24
                JNE     .SYN
                JSX     ADV
                JSX     HEX
                CMW     =X'00A7'
                JNE     .SYN
                JSX     ADV
                EXIT    ATOM
.N1             CMW     ='('
                JNE     .N2             ; LEN("...")
                LDW     NM
                CMW     =19414
                JNE     .SYN
                JSX     ADV
                CMW     ='"'
                JNE     .SYN
                JSX     ADV
.LEN            JSX     SGET
                JMI     .LX
                INC     AV
                JMP     .LEN
.LX             LDX     P
                LDW     *0
                CMW     =')'
                JNE     .SYN
                JSX     ADV
                EXIT    ATOM
.N2             LDW     =1
                JSX     LOOK
                CAX
                LDW     *S.FLG
                ORI     =F.REF
                STW     *S.FLG
                AND     =F.DEF
                JZ      .UND
                LDW     STRICT
                JZ      .N3
                LDW     *S.FLG          ; one that has to be known by now
                AND     =F.LAT
                JNZ     .FWD
                GET     PASS
                JZ      .N3
                LDW     *S.FLG
                AND     =F.SEE
                JNZ     .N3
.FWD            LDW     =X.FWD
                JMP     .NO
.UND            LDW     =X.UND
.NO             CALL    ERR
                LDW     =1
                STW     XEU
                EXIT    ATOM
.N3             LDW     *S.VAL
                STW     AV
                LDW     *S.FLG
.LOC            STW     .T
                SRA     8
                STW     AN
                JZ      .X
                LDW     .T
                AND     =F.SEG
                STW     .T
                LDW     XF              ; one segment's locations to an
                JNZ     .S1             ; expression
                INC     XF
                LDW     .T
                STW     XES
.S1             LDW     .T
                CMW     XES
                JEQ     .S2
                LDW     =X.REL
                CALL    ERR
.S2             LDW     DBLF
                JZ      .X
                LDW     AV
                SLL     1
                STW     AV
                LDW     AN
                SLL     1
                STW     AN
.X              EXIT    ATOM
.T              WORD    0

; Hexadecimal digits into AV; the answer is what ended them.
HEX             SUBR
.L              LDX     P
                LDW     *0
                JSX     CODE
                JZ      .X
                CMW     =27
                JGE     .D
                ADD     =36             ; A is 1
.D              SUB     =27
                CMW     =16
                JGE     .X
                STW     .T
                LDW     AV
                SLL     4
                ORI     .T
                STW     AV
                JSX     ADV
                JMP     .L
.X              LDX     P
                LDW     *0
                EXIT    HEX
.T              WORD    0

; The next byte of the string the cursor is in, or minus one and past the
; quote that ends it.
SGET            SUBR
                LDX     P
                LDW     *0
                JNZ     .G
                LDW     =X.SYN
                CALL    ERR
                JMP     .E
.G              CMW     ='"'
                JEQ     .Q
                JSX     ESC
                EXIT    SGET
.Q              JSX     ADV
.E              LDW     =X'FFFF'
                EXIT    SGET

; The character at the cursor without its bit 7, or what a backslash makes
; of the one behind it.
ESC             SUBR
                LDX     P
                LDW     *0
                CMW     =X'00DC'
                JNE     .C
                JSX     ADV
                CMW     ='r'
                JNE     .1
                LDW     =X'000D'
.1              CMW     ='n'
                JNE     .2
                LDW     =X'000A'
.2              CMW     ='t'
                JNE     .3
                LDW     =X'0009'
.3              CMW     ='0'
                JNE     .C
                CLR
.C              AND     =X'007F'
                STW     .T
                LDX     P
                LDW     *0
                SAZ
                JSX     ADV
                LDW     .T
                EXIT    ESC
.T              WORD    0

; The mnemonics, in groups whose values go up by steps.
OPS             MACRO   CLASS,FIRST,STEP,NAMES
                WORD    CLASS,FIRST,STEP
                STR     NAMES
                ENDM
OPTAB           OPS     C.MEM,X'1000',X'1000',"JMP JSX STB CMB LDB STX STW LDW LDX ADD SUB ORI ORE AND CMW\0"
                OPS     C.SKP,0,1,"HLT\0"
                OPS     C.NIB,X'0010',X'0010',"INR ENB DSB\0"
                OPS     C.NON,X'0040',X'0010',"SLM SGM CEX CXE\0"
                OPS     C.NIB,X'0080',X'0010',"SML SMU\0"
                OPS     C.NON,X'00A0',X'0010',"MSK UNM\0"
                OPS     C.NON,X'0100',X'0010',"CLR CMP INV CAX CXA\0"
                OPS     C.DIO,X'0200',X'0100',"DIN DOT\0"
                OPS     C.LIT,X'0400',X'0100',"IXS DXS LLB CLB\0"
                OPS     C.SKP,X'0400',X'0100',"SXP SXM\0"
                OPS     C.SKP,X'0800',X'0010',"SAZ SAP SAM SAO SLS SXE SEQ SNE SGR SLE SNO SSE SS0 SS1 SS2 SS3\0"
                OPS     C.NON,X'0900',0,"NOP\0"
                OPS     C.NIB,X'0900',X'0010',"SRA SLA SRAD SLAD\0"
                OPS     C.NIB,X'0A00',X'0010',"SRL SLL SRLD SLLD SRC SLC SRCD SLCD SRLL SLLL SRLR SLLR SRCL SLCL SRCR SLCR\0"
                OPS     C.TWO,X'0B0F',X'0100',"MPY DIV\0"
                OPS     C.DIR,0,1,"TRUE FALS ENDC MACRO LIBR EQU SUBR EXIT EXCH SMB\0"
                OPS     C.DIR,10,1,"WORD BYTE TEXT STR RES LPOOL SEG END ENDM ORG\0"
                OPS     C.DIR,10,0,"DATA D\0"
                WORD    0

; ---------------------------------------------------------------- the cells
ABUF            WORD    0               ; the arguments being passed,
AEND            WORD    0               ; and past the last of them
MDEP            WORD    0               ; macros being called,
MFRAME          WORD    MSTK-4          ; the innermost's frame,
MCOUNT          WORD    0               ; and calls so far
MSTK            RES     MMAX*4
CPMOD           WORD    0
CPD             WORD    0
CPE             WORD    0
P               WORD    0               ; the cursor, a word address
CURSC           WORD    0               ; the scope of a name with a dot
STRICT          WORD    0               ; names have to be known by now
DBLF            WORD    0               ; locations count twice
NODOL           WORD    0               ; and $ has no meaning
LBN             WORD    0,0,0,0
NM              WORD    0,0,0
NMS             WORD    0
AV              WORD    0
AN              WORD    0
XBEG            WORD    0               ; where the expression began
XEU             WORD    0
XES             WORD    0
XF              WORD    0
XS              WORD    0
XSN             WORD    0
XOP             WORD    0
XP              WORD    0
XPN             WORD    0
XMU             WORD    0
XNEG            WORD    0
XDEEP           EQU     4
XSTK            RES     XDEEP*7
MULB            WORD    0
HP              WORD    0               ; the heap
HPEND           WORD    0
HBLOCK          WORD    0               ; the block it is in,
HBASE           WORD    0               ; and the first
HASH            WORD    0
LINE            WORD    0
                END     ASM
