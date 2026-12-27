; vim: ts=8:sw=8:expandtab:
;
; EDIT name -- a line editor.
;
; The file is read into core, edited there by commands typed at a `*`, and
; written back by W: until then nothing on the disc is changed.  A name with no
; type is an .AS, what ASM reads.  The commands are ed's, but for the
; patterns, which here are plain text:
;
;       12              that line; $ is the last, . the one last seen,
;       +3  -           so many on, one back; /TEXT/ and ?TEXT? the next
;       (Return)        line with TEXT in it and the one before; Return the
;                       next line
;       1,20P           print, L the same with their numbers
;       A  I  C         text behind the line, in front of it, or in place of
;                       the lines, up to ESC or a line that is only a dot
;       D  M9  T9       delete; move, or copy, to behind line 9
;       S/OLD/NEW/      in each of the lines, once; G behind it, every time
;       G/TEXT/         the lines with TEXT in them, numbered
;       R NAME          a file read in behind the line
;       W  W NAME       write the lines, all of them unless some are given
;       U               take the last change back, or make it again
;       =               the number of the last line, or of the one given
;       Q               the end, and once more if there is something to lose
;
; Rubout takes back a character and Ctrl-U the line; TAB is blanks to the
; next eighth column.  Ctrl-C stops a listing or a search.  A line has 256
; characters at the most, and what is typed behind them is lost.  ESC (ALT
; MODE) in the middle of a line of text keeps what there is of it.  Any other
; control character typed, and ESC in a command, is refused with the bell; one
; that is in the file already is left alone.
;
; A file goes back as it came, bit 7 set or not and a carriage return in
; front of the line feed or not; a new one is as PUT makes them, with
; both.  Only a last line with no end to it gets one.
;
; Core is as many blocks from the pool as the text needs.  A line is a node
; on a chain: the next, how many bytes, and the bytes, two to a word, a run
; of blanks being one byte, X'80' and how many.  Everything that changes the
; chain does it by putting one run of nodes where another was, with a
; record of the two, so that taking the change back is putting them back;
; what was cut out is only given up when the next change begins.
;
; It loads above word X'4000', so no two byte addresses are compared.

N.LEN           EQU     1               ; a node: the next, its bytes,
N.TXT           EQU     2               ; and the text
R.BEF           EQU     2               ; a record, a node as well: the node in
R.NF            EQU     3               ; front, the run that is there now,
R.NL            EQU     4               ; first and last or zero,
R.OF            EQU     5               ; the run that was,
R.OL            EQU     6
R.MOV           EQU     7               ; and not zero if they are one run, moved
R.LEN           EQU     8
HBLK            EQU     500             ; words to a block: small, to fit the
                                        ; holes, and more than any node
LMAX            EQU     256             ; characters to a line; eights, for TAB
PMAX            EQU     60              ; and to the text looked for
K.HT            EQU     X'0089'
K.RUB           EQU     X'00FF'
K.KIL           EQU     X'0095'         ; Ctrl-U
K.ESC           EQU     X'009B'
K.BEL           EQU     X'0087'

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
DECR            MACRO   CELL
                LDW     CELL
                SUB     =1
                STW     CELL
                ENDM

; ---------------------------------------------------------------- the start
EDIT            JSX     L.ARGS
                LDW     ='AS'
                STW     L.DTY
                LDW     =ENAM
                JSX     L.NAME
                JNZ     .N
                LDW     =MUSE
                JSX     L.MSG
                JMP     L.EXIT
.N              LDW     =3*LMAX+PMAX+PMAX+12
                CALL    K.ALLHI         ; more than ALOC has in a block
                JZ      .ROOM
                STW     LBUF            ; the line, unpacked,
                ADD     =LMAX+2
                STW     CBUF            ; the command,
                ADD     =LMAX+2
                STW     SBUF            ; and what S makes of a line
                ADD     =LMAX+2
                STW     PAT             ; the text looked for
                ADD     =PMAX+2
                STW     REP             ; and what goes in its place
                CLR
                CALL    START
                LDW     =ENAM
                JSX     OPENR
                CMW     =E.NOF
                JNE     .O
                LDW     =MNEW
                JSX     L.MSG
                JMP     .GO
.O              JPL     .R
                JSX     L.ERR
                JMP     L.EXIT
.R              STW     AV
                LDW     =1
                STW     FIRST           ; this one says how its file is kept
                LDW     AV
                JSX     READ
                JNZ     .ROOM           ; all of it, or none
                CLR
                STW     FIRST
                JSX     SAYN
.GO             CALL    COMMIT          ; there is nothing to take back
                CLR
                STW     CHG
                JMP     CMD
.ROOM           LDW     =MROOM
                JSX     L.MSG
                JMP     L.EXIT

; Minus is a file call's error: said, and the next command.
SAPERR          SAM
                JMP     *0              ; and ACR as it was
                JSX     L.ERR
                JMP     CMD

; ---------------------------------------------------------------- the commands
WHAT            LDW     =MWHAT
                JMP     SAY
NOLINE          LDW     =MNOLN
SAY             JSX     L.MSG
CMD             LDW     QUIT            ; Q is only good twice running
                SRL     1
                STW     QUIT
                CLR
                STW     ESCQ
                LDW     ='*'
                JSX     L.PUTC
                LDW     CBUF
                STW     CP
                JSX     GETL
                CLR
                STW     NA
                STW     A1
                JSX     SKB
                CMW     =','
                JNE     .A
                LDW     =1              ; , is 1,$ and N, is N,$
                STW     A1
                JMP     .C
.A              JSX     ADDR
                JZ      .NONE
                LDW     AV
                STW     A1
                STW     A2
                INC     NA
                JSX     SKB
                CMW     =','
                JNE     .V
.C              JSX     ADV
                LDW     LAST
                STW     A2
                LDW     =2
                STW     NA
                JSX     ADDR
                JZ      .V
                LDW     AV
                STW     A2
                JMP     .V
.NONE           LDW     CUR
                STW     A1
                STW     A2
.V              LDW     A1              ; in order, and there
                JMI     NOLINE
                CMW     A2
                JGT     NOLINE
                LDW     A2
                CMW     LAST
                JGT     NOLINE
                JSX     SKB
                JZ      HNULL
                CMW     =X'00E1'        ; lower case will do
                SLS
                AND     =X'00DF'
                STW     CC
                JSX     ADV
                LDW     =CTAB
                STW     .T
.L              LDX     .T
                LDW     *0
                JZ      WHAT
                CMW     CC
                JEQ     .F
                LDW     .T
                ADD     =2
                STW     .T
                JMP     .L
.F              LDW     *1
                CAX
                JMP     *0
.T              WORD    0
CTAB            WORD    'P',HP,'L',HL,'A',HA,'I',HI,'C',HC,'D',HD
                WORD    'M',HM,'T',HT,'S',HS,'G',HG,'R',HR,'W',HW
                WORD    'U',HU,'=',HEQ,'Q',HQ,0

; Nothing more on the card, or it is not a command.
ENDCM           STX     .L
                JSX     SKB
                JNZ     WHAT
                LDX     .L
                JMP     *0
.L              WORD    0
; There has to be a line to do it to.
LINES           LDW     A1
                JZ      NOLINE
                JMP     *0

; A line by itself is printed, and nothing at all is the next one.
HNULL           LDW     NA
                JNZ     HP1
                LDW     CUR
                CMW     LAST
                JEQ     NOLINE
                ADD     =1
                STW     A1
                STW     A2
                JMP     HP1

HL              LDW     =1
                JMP     HP2
HP              JSX     ENDCM
HP1             CLR
HP2             STW     .N
                JSX     ENDCM
                JSX     LINES
.L              LDW     A1
                CALL    FIND
                CALL    GETN
                LDW     A1
                STW     CUR
                LDW     .N
                JSX     PRINT
                JSX     BREAK
                JNZ     CMD
                LDW     A1
                CMW     A2
                JEQ     CMD
                ADD     =1
                STW     A1
                JMP     .L
.N              WORD    0

HEQ             JSX     ENDCM
                LDW     NA
                JNZ     .A
                LDW     LAST
                JMP     .P
.A              LDW     A2
.P              JSX     L.DEC
                JSX     L.NL
                JMP     CMD

HQ              JSX     ENDCM
                LDW     CHG
                JZ      L.EXIT
                LDW     QUIT
                JNZ     L.EXIT          ; and he was told?
                LDW     =2
                STW     QUIT
                LDW     =MCHG
                JMP     SAY

; Text, up to ESC or a line that is only a dot.
HC              JSX     ENDCM
                JSX     LINES
                CALL    BEGIN
                CALL    CUTOUT
                JMP     HTXT
HI              JSX     ENDCM
                LDW     A2
                SUB     =1
                SAP
                CLR
                JMP     HA1
HA              JSX     ENDCM
                LDW     A2
HA1             STW     A2
                CALL    BEGIN
                LDW     A2
                STW     CUR
                CALL    RECNEW
HTXT            LDW     =1
                STW     ESCQ
                LDW     LBUF
                JSX     GETL
                LDW     ESCQ
                CMW     =2
                JNE     .L
                LDW     GLEN
                JZ      .X              ; ESC with nothing in front of it?
.L              LDX     LBUF
                LDW     GLEN
                CMW     =1
                JNE     .T
                LDW     *0
                CMW     ='.'
                JEQ     .X
.T              LDW     LBUF
                CALL    PACK
                JZ      .FULL
                CALL    PUTIN
                LDW     ESCQ
                CMW     =2
                JEQ     .X
                JMP     HTXT
.FULL           LDW     =MROOM
                JSX     L.MSG
.X              JMP     CMD

HD              JSX     ENDCM
                JSX     LINES
                CALL    BEGIN
                CALL    CUTOUT
                LDW     A1
                CMW     LAST
                SLE
                LDW     LAST
                STW     CUR
                JMP     CMD

; To behind the line AV, which is not one of those that go.
DEST            SUBR
                JSX     LINES
                JSX     ADDR
                JZ      WHAT
                JSX     ENDCM
                LDW     AV
                JMI     NOLINE
                CMW     LAST
                JGT     NOLINE
                CMW     A1
                JLT     .X
                CMW     A2
                JLT     WHAT
.X              EXIT    DEST

HT              JSX     DEST
                CALL    BEGIN
                LDW     A1
                CALL    FIND
                STW     .S
                LDW     A2
                SUB     A1
                STW     .N
                LDW     AV
                STW     CUR
                CALL    RECNEW
.L              LDW     .S
                CALL    GETN
                LDW     LLEN
                STW     GLEN
                LDW     LBUF
                CALL    PACK
                JZ      NOROOM
                CALL    PUTIN
                LDX     .S
                LDW     *0
                STW     .S
                DECR    .N
                JPL     .L
                JMP     CMD
.S              WORD    0
.N              WORD    0

; ---------------------------------------------------------------- S and G
HS              JSX     LINES
                JSX     TEXT            ; what is looked for,
                LDW     SHUT
                JZ      WHAT
                LDW     REP             ; and what is put for it
                JSX     TEXTTO
                STW     RLEN
                CLR
                STW     .ALL
                STW     .ANY
                JSX     SKB
                AND     =X'00DF'
                CMW     =X'00C7'        ; G
                JNE     .E
                STW     .ALL
                JSX     ADV
.E              JSX     ENDCM
.LINE           LDW     A1
                CALL    FIND
                STW     .OLD
                CALL    GETN
                CLR
                STW     .HIT
                STW     GLEN            ; as long as it is so far
                STW     .I
.C              LDW     .HIT
                JZ      .C1
                LDW     .ALL
                JZ      .CPY
.C1             LDW     .I
                JSX     MATCH
                JZ      .CPY
                LDW     =1
                STW     .HIT
                LDW     .I
                ADD     PLEN
                STW     .I
                LDW     REP
                STW     .P
                LDW     RLEN
                STW     .N
.R              LDW     .N
                JZ      .C
                SUB     =1
                STW     .N
                LDX     .P
                LDW     *0
                JSX     SPUT
                INC     .P
                JMP     .R
.CPY            LDW     .I
                CMW     LLEN
                JEQ     .DONE           ; the end of the line?
                ADD     LBUF
                CAX
                LDW     *0
                JSX     SPUT
                INC     .I
                JMP     .C
.DONE           LDW     .HIT
                JZ      .NEXT
                LDW     .ANY
                JNZ     .D1
                CALL    BEGIN           ; the first line that changes
.D1             LDW     SBUF
                CALL    PACK
                JZ      NOROOM
                STW     .NEW
                LDW     A1
                SUB     =1
                CALL    RECNEW
                LDX     .OLD
                LDW     *0
                LDX     .NEW
                STW     *0
                SMB     RP
                LDX     RP
                LDW     .OLD
                STW     *R.OF
                STW     *R.OL
                LDW     .NEW
                STW     *R.NF
                STW     *R.NL
                LDX     *R.BEF
                STW     *0
                LDW     A1
                STW     CUR
                STW     .ANY
.NEXT           JSX     BREAK
                JNZ     .X
                LDW     A1
                CMW     A2
                JEQ     .X
                ADD     =1
                STW     A1
                JMP     .LINE
.X              LDW     .ANY
                JZ      NOTF
                LDW     CUR
                STW     A1
                STW     A2
                JMP     HP1             ; the last that changed
.ALL            WORD    0
.ANY            WORD    0
.OLD            WORD    0
.NEW            WORD    0
.HIT            WORD    0
.I              WORD    0
.P              WORD    0
.N              WORD    0

SPUT            SUBR                    ; one more character of S's line
                STW     .C
                LDW     GLEN
                CMW     =LMAX
                JLT     .P
                LDW     =MLONG
                JMP     SAY
.P              ADD     SBUF
                CAX
                LDW     .C
                STW     *0
                INC     GLEN
                EXIT    SPUT
.C              WORD    0

NOTF            LDW     =MNOTF
                JMP     SAY
NOROOM          LDW     =MROOM
                JMP     SAY

HG              JSX     TEXT
                JSX     ENDCM
                LDW     NA
                JNZ     .R
                LDW     =1
                STW     A1
                LDW     LAST
                STW     A2
                JZ      NOLINE
.R              JSX     LINES
                CLR
                STW     .ANY
.L              LDW     A1
                JSX     HAS
                JZ      .N
                LDW     A1
                STW     .ANY
                STW     CUR
                LDW     =1
                JSX     PRINT
.N              JSX     BREAK
                JNZ     CMD
                LDW     A1
                CMW     A2
                JEQ     .X
                ADD     =1
                STW     A1
                JMP     .L
.X              LDW     .ANY
                JNZ     CMD
                JMP     NOTF
.ANY            WORD    0

; Whether line ACR has the text in it.
HAS             SUBR
                CALL    FIND
                CALL    GETN
                LDX     PAT
                LDW     *0
                STW     .C
                LDW     LBUF
                STW     .I
                ADD     LLEN
                STW     .E
.L              LDX     .I
                LDW     .I
                CMW     .E
                JEQ     .NO
                ADD     =1
                STW     .I
                LDW     *0
                CMW     .C              ; its first character?
                JNE     .L
                CXA
                SUB     LBUF
                JSX     MATCH
                JZ      .L
                EXIT    HAS
.NO             CLR
                EXIT    HAS
.C              WORD    0
.I              WORD    0
.E              WORD    0

; Whether it is at character ACR of the line.
MATCH           SUBR
                STW     .I
                ADD     PLEN
                CMW     LLEN
                JLE     .G
                CLR
                EXIT    MATCH
.G              LDW     .I
                ADD     LBUF
                STW     .I
                LDW     PAT
                STW     .P
                ADD     PLEN
                STW     .E
.L              LDX     .P
                LDW     *0
                LDX     .I
                CMW     *0
                JNE     .N
                INC     .I
                INC     .P
                CMW     .E
                JNE     .L
                LDW     =1
                EXIT    MATCH
.N              CLR
                EXIT    MATCH
.I              WORD    0
.P              WORD    0
.E              WORD    0

; The text to look for, off the command: from the character there, whatever
; it is, to the next of it.  None is the one looked for last.
TEXT            SUBR
                JSX     SKB
                JZ      WHAT
                STW     CC
                JSX     ADV
                LDX     CP
                LDW     *0
                JZ      .OLD
                CMW     CC
                JEQ     .OLD
                CLR
                STW     PLEN            ; none, if this one is too long
                LDW     PAT
                JSX     TEXTTO
                STW     PLEN
                EXIT    TEXT
.OLD            STW     SHUT
                SAZ
                JSX     ADV
                LDW     PLEN
                JZ      WHAT
                EXIT    TEXT

; Text up to the next CC, or the end, into ACR on; its length.
TEXTTO          SUBR
                STW     .Q
                CLR
                STW     .N
.L              LDX     CP
                LDW     *0
                STW     SHUT            ; zero if nothing ends it
                JZ      .X
                STW     .C
                JSX     ADV
                LDW     .C
                CMW     CC
                JEQ     .X
                LDX     .Q
                STW     *0
                INC     .Q
                INC     .N
                CMW     =PMAX
                JLE     .L
                LDW     =MLONG
                JMP     SAY
.X              LDW     .N
                EXIT    TEXTTO
.Q              WORD    0
.N              WORD    0
.C              WORD    0

; ---------------------------------------------------------------- the command's text
; An address, into AV, or zero for none.
ADDR            SUBR
                LDW     CUR
                STW     AV
                JSX     SKB
                CMW     =X'00BF'        ; ?
                JEQ     .BACK
                CMW     ='/'
                JEQ     .FORE
                CMW     ='$'
                JEQ     .LAST
                CMW     ='.'
                JEQ     .DOT
                CMW     ='+'
                JEQ     .T
                CMW     ='-'
                JEQ     .T
                JSX     NUM
                JMI     .NONE
                STW     AV
                JMP     .T
.NONE           CLR
                EXIT    ADDR
.LAST           LDW     LAST
                STW     AV
.DOT            JSX     ADV
                JMP     .T
.FORE           JSX     TEXT
                LDW     CUR             ; on from here, and then round to
                ADD     =1              ; here from the top
                STW     .I
                LDW     LAST
                JSX     .RUNF
                JNZ     .GOT
                LDW     =1
                STW     .I
                LDW     CUR
                JSX     .RUNF
                JZ      NOTF
                JMP     .GOT
.BACK           JSX     TEXT
                LDW     =1              ; the last of them in front of here, or
                STW     .I              ; else the last of all
                LDW     CUR
                SUB     =1
                JSX     .RUNB
                JNZ     .GOT
                LDW     CUR
                STW     .I
                LDW     LAST
                JSX     .RUNB
                JZ      NOTF
.GOT            STW     AV
.T              JSX     SKB             ; + and - behind it, and how many
                CMW     ='+'
                JEQ     .PM
                CMW     ='-'
                JEQ     .PM
                LDW     =1
                EXIT    ADDR
.PM             STW     .S
                JSX     ADV
                JSX     SKB
                JSX     NUM
                SAP
                LDW     =1
                STW     .N
                LDW     .S
                CMW     ='+'
                JEQ     .P
                CLR
                SUB     .N
                STW     .N
.P              LDW     AV
                ADD     .N
                STW     AV
                JMP     .T
; The first line from .I to ACR with the text in it, and the last: zero
; for none.
.RUNF           STX     .R
                STW     .E
                CLR
                STW     .W
                JMP     .GO
.RUNB           STX     .R
                STW     .E
                LDW     =1
                STW     .W
.GO             CLR
                STW     .H
.F              LDW     .I
                CMW     .E
                JGT     .O
                JZ      .NX             ; line 0 has no text
                JSX     HAS
                JZ      .NX
                LDW     .I
                STW     .H
                LDW     .W
                JZ      .O
.NX             JSX     BREAK
                JNZ     CMD
                INC     .I
                JMP     .F
.O              LDX     .R
                LDW     .H
                JMP     *0
.I              WORD    0
.E              WORD    0
.W              WORD    0
.H              WORD    0
.R              WORD    0
.S              WORD    0
.N              WORD    0

; A number at the cursor, or minus one.
NUM             SUBR
                LDW     =X'FFFF'
                STW     .V
.L              LDX     CP
                LDW     *0
                SUB     ='0'
                JMI     .X
                CMW     =10
                JGE     .X
                STW     .D
                LDW     .V
                SAP
                CLR
                CMW     =3000
                JGE     NOLINE
                MPY     =10
                ADD     .D
                STW     .V
                JSX     ADV
                JMP     .L
.X              LDW     .V
                EXIT    NUM
.V              WORD    0
.D              WORD    0

ADV             SUBR
                INC     CP
                CAX
                LDW     *0
                EXIT    ADV
SKB             SUBR
.L              LDX     CP
                LDW     *0
                CMW     =' '
                JNE     .X
                INC     CP
                JMP     .L
.X              EXIT    SKB

; A line from the keyboard into ACR on, a zero after it, GLEN long.  ESC ends
; it as well if ESCQ is not zero, and makes that a 2.
GETL            SUBR
                STW     .B
                CLR
                STW     GLEN
.L              SMB     KCONSQ
                LDW     KCONSQ
                CALL    K.QGET
                AND     =X'007F'
                ORI     =X'0080'
                STW     .C
                CMW     =L.KCR
                JEQ     .X
                CMW     =L.KLF
                JEQ     .L
                CMW     =K.RUB
                JEQ     .RUB
                CMW     =K.KIL
                JEQ     .KIL
                CMW     =K.HT
                JEQ     .TAB
                CMW     =K.ESC
                JEQ     .ESC
                CMW     =' '
                JLT     .BEL
                JSX     .PUT
                JMP     .L
.ESC            LDW     ESCQ
                JZ      .BEL
                LDW     =2
                STW     ESCQ
                JSX     L.NL            ; which only Return echoes
                JMP     .X
.BEL            LDW     =K.BEL
                JSX     L.PUTC
                JMP     .L
.TAB            LDW     =' '
                STW     .C
                JSX     .PUT
                LDW     GLEN
                AND     =7
                JNZ     .TAB
                JMP     .L
.RUB            LDW     GLEN
                JZ      .L
                SUB     =1
                STW     GLEN
                JMP     .L
.KIL            CLR
                STW     GLEN
                JSX     L.NL
                JMP     .L
.PUT            STX     .R
                LDW     GLEN
                CMW     =LMAX
                JGE     .P1             ; no room for it
                ADD     .B
                CAX
                LDW     .C
                STW     *0
                INC     GLEN
.P1             LDX     .R
                JMP     *0
.X              LDW     .B
                ADD     GLEN
                CAX
                CLR
                STW     *0
                CALL    K.BRKC          ; a Ctrl-C typed at the prompt is spent
                EXIT    GETL
.B              WORD    0
.C              WORD    0
.R              WORD    0

; Whether to stop: a Ctrl-C, spent by this.
BREAK           SUBR
                JSX     L.BRK
                JNZ     .Y
                EXIT    BREAK
.Y              CALL    K.BRKC
                JSX     L.NL
                LDW     =1
                EXIT    BREAK

; The line in LBUF printed, behind its number if ACR is not zero.
PRINT           SUBR
                JZ      .T
                LDW     CUR             ; four columns and a blank
                CMW     =1000
                JGE     .N
                JSX     .BL
                LDW     CUR
                CMW     =100
                JGE     .N
                JSX     .BL
                LDW     CUR
                CMW     =10
                JGE     .N
                JSX     .BL
.N              LDW     CUR
                JSX     L.DEC
                JSX     .BL
.T              CLR
                STW     .I
                STW     .K
.L              LDW     .I
                CMW     LLEN
                JEQ     .X
                ADD     LBUF
                CAX
                LDW     *0
                CMW     =K.HT
                JEQ     .H
                JSX     L.PUTC
                INC     .K
.H1             INC     .I
                JMP     .L
.H              JSX     .BL             ; the teletype has no tabs
                INC     .K
                AND     =7
                JNZ     .H
                JMP     .H1
.X              JSX     L.NL
                EXIT    PRINT
.BL             STX     .R
                LDW     =' '
                JSX     L.PUTC
                LDX     .R
                JMP     *0
.I              WORD    0
.K              WORD    0               ; the column
.R              WORD    0

; ---------------------------------------------------------------- files
; The file ACR names, to read: a channel, or minus.  With no unit in front of
; it, one that is not on the data unit may be on the system's.
OPENR           SUBR
                STW     .N
                CALL    K.OPEN
                CMW     =E.NOF
                JNE     .X
                LDX     .N
                LDW     *4
                STW     .U
                JPL     .NO
                CLR
                STW     *4
                LDW     .N
                CALL    K.OPEN
                STW     .A
                LDW     .U
                LDX     .N
                STW     *4
                LDW     .A
                EXIT    OPENR
.NO             LDW     =E.NOF
.X              EXIT    OPENR
.N              WORD    0
.U              WORD    0
.A              WORD    0

; The file on channel ACR read in behind line A2: not zero if there
; is no room for all of it, when what was read has to go again.
READ            SUBR
                STW     .CH
                CALL    BEGIN
                LDW     A2
                STW     CUR
                CALL    RECNEW
                CLR
                STW     GLEN
.L              LDW     .CH
                CALL    K.GETC
                JMI     .END
                STW     .C
                LDW     FIRST
                CMW     =1
                JNE     .C1
                LDW     .C              ; the first character of the first file
                AND     =X'0080'
                STW     BIT7
                CLR
                STW     CRLF
                LDW     =2
                STW     FIRST
.C1             LDW     .C
                ORI     =X'0080'
                CMW     =L.KLF
                JEQ     .LF
                CMW     =L.KCR
                JEQ     .CR
                STW     .C
                LDW     GLEN
                CMW     =LMAX
                JGE     .LONG
                ADD     LBUF
                CAX
                LDW     .C
                STW     *0
                INC     GLEN
                JMP     .L
.CR             LDW     FIRST
                CMW     =2
                JNE     .L
                STW     CRLF
                JMP     .L
.LF             LDW     LBUF
                CALL    PACK
                JZ      .NO
                CALL    PUTIN
                CLR
                STW     GLEN
                JMP     .L
.LONG           LDW     =MLONG
                JMP     .BAD
.END            CMW     =E.NOF
                JEQ     .E1
                JSX     L.ERR
                JMP     .BAD1
.E1             LDW     GLEN
                JZ      .OK
                LDW     LBUF
                CALL    PACK
                JZ      .NO
                CALL    PUTIN
.OK             LDW     .CH
                CALL    K.CLOSE
                CLR
                EXIT    READ
.NO             LDW     =MROOM
.BAD            JSX     L.MSG
.BAD1           LDW     .CH
                CALL    K.CLOSE
                LDW     FIRST
                JNZ     L.EXIT          ; not half a file to edit
                LDW     =1
                EXIT    READ
.CH             WORD    0
.C              WORD    0

; The name on the command, or if there is none the file's own.
NAME            SUBR
                LDW     =NBUF*2
                STW     .Q
                STW     L.AP
                LDW     =X'FFEC'        ; twenty characters of it
                STW     .N
.L              LDX     CP
                LDW     *0
                LDX     .Q
                STB     *0
                JZ      .E
                JSX     ADV
                INC     .Q
                INC     .N
                JNZ     .L
                LDX     .Q
                CLR
                STB     *0
.E              LDW     =ONAM
                JSX     L.NAME
                EXIT    NAME
.Q              WORD    0
.N              WORD    0

HR              JSX     NAME
                JZ      WHAT
                LDW     =ONAM
                JSX     OPENR
                JSX     SAPERR
                JSX     READ
                JZ      .OK
                JMP     HU1
.OK             LDW     LAST
                SMB     ULAST
                SUB     ULAST
                JSX     SAYC
                JMP     CMD
HU1             CLR
                STW     CC
                LDX     CBUF
                STW     *0
                STX     CP
                SMB     HU
                JMP     HU

HW              JSX     NAME
                JNZ     .O
                LDW     =ENAM           ; its own
                CAX
                LDW     *0
                STW     ONAM
                LDW     *1
                STW     ONAM+1
                LDW     *2
                STW     ONAM+2
                LDW     *3
                STW     ONAM+3
                LDW     *4
                STW     ONAM+4
.O              LDW     NA
                JNZ     .R
                LDW     =1
                STW     A1
                LDW     LAST
                STW     A2
                JMP     .W
.R              JSX     LINES
.W              LDW     =1
                ORI     ONAM+4
                STW     ONAM+4
                LDW     =ONAM
                CALL    K.OPEN
                JSX     SAPERR
                STW     .CH
                SLL     8
                STW     .P
                LDW     A1
                STW     .I
.L              LDW     .I
                CMW     A2
                JGT     .END
                CALL    FIND
                CALL    GETN
                CLR
                STW     .J
.C              LDW     .J
                CMW     LLEN
                JEQ     .E
                ADD     LBUF
                CAX
                LDW     *0
                JSX     .PUT
                INC     .J
                JMP     .C
.E              LDW     CRLF
                JZ      .E1
                LDW     =L.KCR
                JSX     .PUT
.E1             LDW     =L.KLF
                JSX     .PUT
                INC     .I
                JMP     .L
.END            LDW     .CH
                CALL    K.CLOSE
                JNZ     .ERR
                LDW     A2
                SUB     A1
                ADD     =1
                STW     .I
                CMW     LAST            ; all of it?
                JNE     .S
                CLR
                STW     CHG
.S              LDW     .I
                JSX     SAYC
                JMP     CMD
.PUT            STX     .X
                AND     =X'007F'
                ORI     BIT7
                ORI     .P
                CALL    K.PUTC
                JNZ     .BAD
                LDX     .X
                JMP     *0
.BAD            LDW     .CH             ; the file that was there is still
                CALL    K.CLOSE         ; there, and this says why
.ERR            JSX     L.ERR
                JMP     CMD
.CH             WORD    0
.P              WORD    0
.I              WORD    0
.J              WORD    0
.X              WORD    0

SAYN            LDW     LAST
SAYC            STX     .L              ; ACR lines
                JSX     L.DEC
                LDW     =MLINES
                JSX     L.MSG
                LDX     .L
                JMP     *0
.L              WORD    0

; ---------------------------------------------------------------- the cells
CUR             WORD    0               ; the current line, .
LAST            WORD    0               ; the last, $
CHG             WORD    0               ; something is not written
QUIT            WORD    0
ESCQ            WORD    0               ; ESC: 1 if it ends the line, 2 if it did
CP              WORD    0               ; the cursor in the command
CC              WORD    0               ; the command, or a text's delimiter
NA              WORD    0               ; how many addresses it has,
A1              WORD    0               ; and the lines they are
A2              WORD    0
AV              WORD    0
LBUF            WORD    0
LLEN            WORD    0
GLEN            WORD    0
CBUF            WORD    0
SBUF            WORD    0
PAT             WORD    0
PLEN            WORD    0
SHUT            WORD    0
REP             WORD    0
RLEN            WORD    0
FIRST           WORD    0               ; reading the file to be edited
BIT7            WORD    X'0080'         ; how its characters are kept,
CRLF            WORD    1               ; and its lines
ENAM            WORD    0,0,0,0,0       ; its name
ONAM            WORD    0,0,0,0,0       ; and another's
NBUF            RES     11
                LPOOL
MUSE            MSG     "EDIT NAME\r\n"
MNEW            MSG     "NEW FILE\r\n"
MLINES          MSG     " LINES\r\n"
MWHAT           MSG     "WHAT?\r\n"
MNOLN           MSG     "NO SUCH LINE\r\n"
MNOTF           MSG     "NOT FOUND\r\n"
MROOM           MSG     "NO ROOM\r\n"
MLONG           MSG     "TOO LONG\r\n"
MCHG            MSG     "NOT WRITTEN: Q AGAIN TO LOSE THE CHANGES\r\n"

                SEG
; ---------------------------------------------------------------- lines
; The node of line ACR; 0 is the head of the chain.  On from the last one
; found, if that is not past it.
FIND            SUBR
                STW     .N
                CMW     FN
                JGE     .G
                CLR
                JSX     START
.G              LDX     FP
.L              LDW     FN
                CMW     .N
                JEQ     .X
                ADD     =1
                STW     FN
                LDX     *0
                JMP     .L
.X              STX     FP
                CXA
                EXIT    FIND
.N              WORD    0

START           LDW     =HEAD           ; from the top again
                STW     FP
                CLR
                STW     FN
                JMP     *0

; The line at node ACR into LBUF, a character to a word, LLEN of them.
GETN            SUBR
                STW     .C
                ADD     =N.TXT
                SLL     1
                STW     .S
                LDX     .C
                LDW     *N.LEN
                STW     .N
                GET     LBUF
                STW     .D
.L              LDW     .N
                JZ      .X
                SUB     =1
                STW     .N
                LDX     .S
                CLR
                LDB     *0
                STW     .C
                INC     .S
                LDW     .C
                CMW     =X'0080'
                JGE     .R
                ORI     =X'0080'
                LDX     .D
                STW     *0
                INC     .D
                JMP     .L
.R              SUB     =X'0080'        ; so many blanks
                STW     .C
.R1             LDX     .D
                LDW     =' '
                STW     *0
                INC     .D
                DECR    .C
                JNZ     .R1
                JMP     .L
.X              LDW     .D
                SMB     LBUF
                SUB     LBUF
                PUT     LLEN
                EXIT    GETN
.S              WORD    0
.N              WORD    0
.D              WORD    0
.C              WORD    0

; A node of the GLEN characters from ACR on, which are packed where they
; are: zero if there is no room.
PACK            SUBR
                STW     .B
                STW     .D
                STW     .S
                SMB     GLEN
                ADD     GLEN
                STW     .E
.L              LDW     .S
                CMW     .E
                JEQ     .X
                CLR
                STW     .N
.B1             LDX     .S              ; how many blanks from here?
                LDW     .S
                CMW     .E
                JEQ     .B2
                LDW     *0
                CMW     =' '
                JNE     .B2
                INC     .S
                INC     .N
                CMW     =127
                JNE     .B1
.B2             LDW     .N
                JNZ     .BL
                LDW     *0
                AND     =X'007F'
                STW     .N
                INC     .S
                LDW     .N
                JMP     .P
.BL             ORI     =X'0080'
.P              LDX     .D
                STW     *0
                INC     .D
                JMP     .L
.X              LDX     .D              ; a zero to make it even
                CLR
                STW     *0
                LDW     .D
                SUB     .B
                STW     .N
                ADD     =1
                SRL     1
                ADD     =N.TXT
                JSX     ALOC
                JNZ     .G
                EXIT    PACK
.G              STW     .E
                STW     .D
                CAX
                LDW     .N
                STW     *N.LEN
.W              LDW     .N              ; and two to a word
                JZ      .O
                JMI     .O
                SUB     =2
                STW     .N
                LDX     .B
                LDW     *0
                SLL     8
                ORI     *1
                LDX     .D
                STW     *N.TXT
                INC     .D
                LDW     .B
                ADD     =2
                STW     .B
                JMP     .W
.O              LDW     .E
                EXIT    PACK
.B              WORD    0
.D              WORD    0
.S              WORD    0
.E              WORD    0
.N              WORD    0

; ---------------------------------------------------------------- changes
; A change begins: the one before can no longer be taken back, and what it
; cut out is free.
BEGIN           SUBR
                JSX     COMMIT
                GET     CUR
                STW     UCUR
                GET     LAST
                STW     ULAST
                LDW     =1
                PUT     CHG
                EXIT    BEGIN

COMMIT          SUBR
.R              LDX     RP
                LDW     RP
                JZ      .X
                LDW     *R.MOV
                JNZ     .D              ; only moved: it is in the text
                LDW     *R.OF
.N              JZ      .D
                STW     .P
                CAX
                LDW     *0
                STW     .Q
                LDW     .P
                JSX     FREE
                LDX     RP
                LDW     .P
                CMW     *R.OL
                JEQ     .D
                LDW     .Q
                JMP     .N
.D              LDX     RP
                LDW     *0
                STW     .Q
                LDW     RP
                JSX     FREE
                LDW     .Q
                STW     RP
                JMP     .R
.X              EXIT    COMMIT
.P              WORD    0
.Q              WORD    0

; A record of what is done behind line ACR, or behind node ACR (RECAT):
; the first of the chain, RP.
RECNEW          SUBR
                JSX     FIND
                JSX     RECAT
                EXIT    RECNEW
RECAT           SUBR
                STW     .B
                LDW     =R.LEN
                JSX     ALOC
                JZ      NOMORE
                STW     .R
                CAX
                LDW     RP
                STW     *0
                LDW     =R.LEN-2+R.LEN-2
                STW     *N.LEN
                LDW     .B
                STW     *R.BEF
                CLR
                STW     *R.NF
                STW     *R.NL
                STW     *R.OF
                STW     *R.OL
                STW     *R.MOV
                LDW     .R
                STW     RP
                JSX     START
                LDW     .R
                EXIT    RECAT
.B              WORD    0
.R              WORD    0

; Node ACR put in behind what the record has already put in.
PUTIN           SUBR
                STW     .N
                LDX     RP
                LDW     *R.NL
                JNZ     .G
                LDW     .N
                STW     *R.NF
                LDW     *R.BEF
.G              STW     .P
                LDW     .N
                STW     *R.NL
                LDX     .P
                LDW     *0
                LDX     .N
                STW     *0
                LDW     .N
                LDX     .P
                STW     *0
                GET     LAST
                ADD     =1
                PUT     LAST
                GET     CUR
                ADD     =1
                PUT     CUR
                EXIT    PUTIN
.N              WORD    0
.P              WORD    0

; Lines A1 to A2 out, on record, and the current line the one in front.
CUTOUT          SUBR
                GET     A2
                JSX     FIND
                STW     .L
                GET     A1
                SUB     =1
                PUT     CUR
                JSX     RECNEW
                LDX     RP
                LDW     .L
                STW     *R.OL
                LDX     *R.BEF
                LDW     *0
                LDX     RP
                STW     *R.OF
                LDX     .L
                LDW     *0
                STW     .L
                LDX     RP
                LDX     *R.BEF
                LDW     .L
                STW     *0
                GET     LAST
                SMB     A2
                SUB     A2
                SMB     CUR
                ADD     CUR
                PUT     LAST
                EXIT    CUTOUT
.L              WORD    0

HM              CALL    DEST
                GET     AV
                SMB     A2
                CMW     A2
                JEQ     BACK            ; there already
                ADD     =1
                SMB     A1
                CMW     A1
                JEQ     BACK
                JSX     BEGIN
                LDW     =R.LEN+R.LEN    ; room for both records, before the
                JSX     ALOC            ; lines are out of the text
                JZ      NOMORE
                CAX
                LDW     =4*R.LEN-4
                STW     *N.LEN
                CXA
                JSX     FREE
                GET     AV
                JSX     FIND
                STW     .D
                JSX     CUTOUT
                LDX     RP
                LDW     =1
                STW     *R.MOV
                LDW     *R.OF
                STW     .F
                LDW     *R.OL
                STW     .L
                LDW     .D
                JSX     RECAT
                LDX     RP
                LDW     =1
                STW     *R.MOV
                LDW     .F
                STW     *R.NF
                LDW     .L
                STW     *R.NL
                LDX     .D              ; the run goes in behind .D
                LDW     *0
                LDX     .L
                STW     *0
                LDW     .F
                LDX     .D
                STW     *0
                GET     A2
                SMB     A1
                SUB     A1
                ADD     =1
                STW     .D
                SMB     LAST
                ADD     LAST
                PUT     LAST
                GET     AV
                PUT     CUR
                SMB     A1
                CMW     A1
                JGT     BACK
                ADD     .D
                PUT     CUR
                JMP     BACK
.D              WORD    0
.F              WORD    0
.L              WORD    0

; The last change taken back, by putting back what each of its records cut
; out, the last first; the records come out in the other order, which is how
; it is made again.
HU              CALL    ENDCM
                LDW     RP
                JZ      NONE
                CLR
                STW     .D
.R              LDX     RP
                LDW     *R.NL           ; what is behind the run there now?
                JNZ     .N
                LDW     *R.BEF
.N              CAX
                LDW     *0
                STW     .A
                LDX     RP
                LDW     *R.OF
                JZ      .NO
                LDX     *R.BEF
                STW     *0
                LDX     RP
                LDX     *R.OL
                LDW     .A
                STW     *0
                JMP     .SW
.NO             LDX     *R.BEF
                LDW     .A
                STW     *0
.SW             LDX     RP
                LDW     *R.NF
                STW     .A
                LDW     *R.OF
                STW     *R.NF
                LDW     .A
                STW     *R.OF
                LDW     *R.NL
                STW     .A
                LDW     *R.OL
                STW     *R.NL
                LDW     .A
                STW     *R.OL
                LDW     *0
                STW     .A
                LDW     .D
                STW     *0
                STX     .D
                LDW     .A
                STW     RP
                JNZ     .R
                LDW     .D
                STW     RP
                GET     CUR
                LDX     UCUR
                STW     UCUR
                CXA
                PUT     CUR
                GET     LAST
                LDX     ULAST
                STW     ULAST
                CXA
                PUT     LAST
                LDW     =1
                PUT     CHG
                JSX     START
                JMP     BACK
.D              WORD    0
.A              WORD    0

; ---------------------------------------------------------------- core
; ACR words: off the free list, the first with as many -- what is left of it
; stays there, if it is enough to be a node -- or else off the end of the
; block, or a new one.  Zero if there is no more to be had.
ALOC            SUBR
                STW     .N
                LDW     =FREEL
                STW     .P
.L              LDX     .P
                LDW     *0
                JZ      .NEW
                STW     .Q
                CAX
                LDW     *N.LEN
                ADD     =1
                SRL     1
                ADD     =N.TXT
                SUB     .N
                JZ      .ALL
                SUB     =N.TXT
                JPL     .CUT
                LDW     .Q
                STW     .P
                JMP     .L
.CUT            STW     .R              ; the end of it is what is taken
                SLL     1
                STW     *N.LEN
                CXA
                ADD     .R
                ADD     =N.TXT
                EXIT    ALOC
.ALL            LDW     *0
                LDX     .P
                STW     *0
                LDW     .Q
                EXIT    ALOC
.NEW            LDW     LEFT
                CMW     .N
                JGE     .T
                LDW     =HBLK
                CALL    K.ALLHI
                JNZ     .G
                EXIT    ALOC
.G              STW     .R
                LDW     LEFT            ; the end of the last one is a node
                CMW     =N.TXT
                JLT     .G1
                SUB     =N.TXT
                SLL     1
                LDX     TOP
                STW     *N.LEN
                CXA
                JSX     FREE
.G1             LDW     .R
                STW     TOP
                LDW     =HBLK
.T              SUB     .N
                STW     LEFT
                LDW     TOP
                STW     .R
                ADD     .N
                STW     TOP
                LDW     .R
                EXIT    ALOC
.N              WORD    0
.P              WORD    0
.Q              WORD    0
.R              WORD    0

FREE            SUBR
                CAX
                LDW     FREEL
                STW     *0
                STX     FREEL
                EXIT    FREE

; Back to the commands.
BACK            SMB     CMD
                JMP     CMD
NOMORE          SMB     NOROOM
                JMP     NOROOM
NONE            SMB     NOTF
                JMP     NOTF

; ---------------------------------------------------------------- the text's cells
HEAD            WORD    0,0             ; line 0: the first line, no text
FN              WORD    0               ; the line last found,
FP              WORD    HEAD            ; and its node
UCUR            WORD    0               ; the two before the last change
ULAST           WORD    0
RP              WORD    0               ; the records of the last change
FREEL           WORD    0               ; the free nodes
TOP             WORD    0               ; the end of the block in use,
LEFT            WORD    0               ; and the words left there
                END     EDIT
