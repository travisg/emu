; PTIOS, the Paper Tape I/O System, DN 393954 (1981)
;
; Written by tools/dis703.py. A line marked "not run" is an
; instruction only by being reached from one that ran.

PEAT     EQU     X'0000'  ; the tape's 00E2, where it runs
RET      EQU     X'0007'  ; the tape's 00E9, where it runs
D1       EQU     X'000B'  ; the tape's 00ED, where it runs
PART2    EQU     X'000F'  ; the tape's 00F1, where it runs
WLOOP    EQU     X'0023'  ; the tape's 0105, where it runs
X4000    EQU     X'0025'  ; the tape's 0107, where it runs
ALTEST   EQU     X'002B'  ; the tape's 010D, where it runs
ALPHA    EQU     X'0030'  ; the tape's 0112, where it runs
TLOOP    EQU     X'0033'  ; the tape's 0115, where it runs
BUFFER   EQU     X'0034'  ; the tape's 0116, where it runs
CRTEST   EQU     X'0038'  ; the tape's 011A, where it runs
ONECHAR  EQU     X'0040'  ; the tape's 0122, where it runs
CRT2     EQU     X'0042'  ; the tape's 0124, where it runs
DOIO.R   EQU     X'0044'  ; the tape's 0126, where it runs
GTA      EQU     X'0047'  ; the tape's 0129, where it runs
ABSF     EQU     X'004B'  ; the tape's 012D, where it runs
BYTECT   EQU     X'004E'  ; the tape's 0130, where it runs
RET1     EQU     X'004F'  ; the tape's 0131, where it runs
IOCOM    EQU     X'0051'  ; the tape's 0133, where it runs
LOADUNIT EQU     X'0057'  ; the tape's 0139, where it runs
EOR      EQU     X'005B'  ; the tape's 013D, where it runs
EOR1     EQU     X'005C'  ; the tape's 013E, where it runs
STATUS   EQU     X'006B'  ; the tape's 014D, where it runs
TRANSONE EQU     X'006F'  ; the tape's 0151, where it runs
DATRAN   EQU     X'0072'  ; the tape's 0154, where it runs
ABS2     EQU     X'0076'  ; the tape's 0158, where it runs
ABSLOAD  EQU     X'0078'  ; the tape's 015A, where it runs
ABZFA    EQU     X'007B'  ; the tape's 015D, where it runs

         ORG     X'0080'
; The Paper Tape I/O System, as the museum's site ran it in place of X-RAY. The names are its SYM source's. "(seen)"
; marks what a session in runs.py was seen to do, "(seen by hand)" what a run that is not kept did.
;
; The set-up, up to X'E1', copies the 128 words behind it to word 0 and asks for units; then it is done with, and
; programs are loaded over it. In the source a reference in those words is to a label less the origin, LABEL-A.
; Where the label comes further on, SYM I cannot do that in its one pass, so the source begins with addresses
; worked out by hand, under names bent a little: DRANSONE for TRANSONE, PYTECT for BYTECT.
;
; What it has for a program, all in words 0-7F:
; 0-6  a byte for each unit from 0 to 13, the device in the high four bits: E the teletype, D the reader, C the
; punch. All are the teletype to begin with.
; 40   the way out, as under X-RAY: to the loader
; 44   JSX with a file table's address behind it: a transfer. It comes back when the transfer is done.
; 46   JSX the same way, X-RAY's wait for a transfer: comes straight back
; 50   JSX the same way: write a file mark
; 5A   the last word of core a program may use
; 78   the loader: absolute tapes from unit 4
; No interrupt level is enabled; the devices are asked for their status.
;
; The file table, five words:
; 0  the buffer's address
; 1  the address of the count, in words; with the top bit set the record is a counted one
; 2  the unit in bits 8-11, and the function: an even one writes, an odd one reads (E; 9, and B for the
; keyboard)
; 3  gets the status: 0, or X'10' in the low byte for a file mark
; 4  gets the byte address where the transfer ended, for a line read its carriage return's
;
; The records, on tape and teletype alike (each seen punched and read back):
; 05 8A text 8D          a line. The first is the unit's number, and is the frame lost when it is read.
; 05 8A cc cc data 8D    a counted one; cc cc is the number of bytes
; 05 87 8D               a file mark
; In reading, anything before the 8A is passed over but X'80' to X'89', which are taken for the mark. The count of a
; counted record is the tape's own: the caller's is not looked at, and a longer record runs past the buffer (seen).
;
; In a line, read or written, X'8D' ends it whatever the count, and any of X'80' to X'8C' begins the transfer again
; from the start. So a control key drops a line half typed (seen); but the next key is lost and it needs a line
; feed. A line written with a line feed in it is written up to there over and over, without end (seen by hand).
         CLR                      ; 0080 0100  PTIOS:
         LDX     MMAD             ; 0081 9162
         SRL     0                ; 0082 0A00  the source says CALCULATE CORESIZE; these are NOPs, and MMAD is a constant
         SRL     0                ; 0083 0A00
         SRL     0                ; 0084 0A00
         SRL     0                ; 0085 0A00
         SRL     0                ; 0086 0A00
         SRL     0                ; 0087 0A00
         SRL     0                ; 0088 0A00
         DXS     1                ; 0089 0501  OUT:
         STX     ULIM             ; 008A 613C  into the copy: X'5A'
         LDX     H127             ; 008B 9163
         SLM                      ; 008C 0040
MVLOOP   LDW     *X'E2'           ; 008D 88E2  the last word first; the last pass does word 0
         STW     *0               ; 008E 7800
         DXS     1                ; 008F 0501
         JMP     MVLOOP           ; 0090 108D
         JSX     DOIO.R           ; 0091 2044  ASSIGN I-O
         DATA    X'80C0'          ; 0092 80C0  argument 1 of 0091; LDW X'C0'
ALOOP    JSX     DOIO.R           ; 0093 2044  a line: a unit, a colon and a device, or AL for the loader
         DATA    X'80D0'          ; 0094 80D0  argument 1 of 0093; LDW X'D0'
         LDB     LUN              ; 0095 51C0
         CLB     X'C1'            ; 0096 07C1
         SEQ                      ; 0097 0860
         JMP     NOTA             ; 0098 109E  not A
         LDB     LUN+1            ; 0099 51C1
         CLB     X'CC'            ; 009A 07CC
         LDB     LUN              ; 009B 51C0
         SNE                      ; 009C 0870
         JMP     ABSLOAD          ; 009D 1078  the loader, over this
NOTA     CLB     X'B9'            ; 009E 07B9  a letter's low bits are 1 for A
         SLE                      ; 009F 0890
         ADD     H9               ; 00A0 A164
         AND     HF               ; 00A1 E165
         CLB     X'B'             ; 00A2 070B  units 0 to B: 12 and 13 stay with the teletype
         SLE                      ; 00A3 0890
         JMP     ARE              ; 00A4 10BD
         CAX                      ; 00A5 0130
         LDB     LUN+1            ; 00A6 51C1
         CLB     X'BA'            ; 00A7 07BA  :
         SEQ                      ; 00A8 0860
         JMP     ARE              ; 00A9 10BD
         LDB     DEV              ; 00AA 51C2
         CLB     X'D4'            ; 00AB 07D4  T, R or P; nothing behind it is looked at
         SNE                      ; 00AC 0870
         JMP     TTY              ; 00AD 10B9
         CLB     X'D2'            ; 00AE 07D2
         SNE                      ; 00AF 0870
         JMP     PTR              ; 00B0 10BB
         CLB     X'D0'            ; 00B1 07D0
         SEQ                      ; 00B2 0860
         JMP     ARE              ; 00B3 10BD
         LLB     X'C0'            ; 00B4 06C0  the punch
ST       STB     *0               ; 00B5 3800  into the unit's byte
         JSX     DOIO             ; 00B6 2126  OK. This is the DOIO here, not the copy; it works all the same, its references being to the copy
         DATA    X'80CA'          ; 00B7 80CA  argument 1 of 00B6; LDW X'CA'
         JMP     ALOOP            ; 00B8 1093
TTY      LLB     X'E0'            ; 00B9 06E0
         JMP     ST               ; 00BA 10B5
PTR      LLB     X'D0'            ; 00BB 06D0
         JMP     ST               ; 00BC 10B5
ARE      JSX     DOIO.R           ; 00BD 2044  SAY IT AGAIN
         DATA    X'80C5'          ; 00BE 80C5  argument 1 of 00BD; LDW X'C5'
         JMP     ALOOP            ; 00BF 1093
         DATA    X'00D5'          ; 00C0 00D5  MFIOT:
         DATA    X'0166'          ; 00C1 0166
         DATA    X'003E'          ; 00C2 003E
         DATA    X'0000'          ; 00C3 0000
         DATA    X'0000'          ; 00C4 0000
         DATA    X'00DA'          ; 00C5 00DA  EFIOT:
         DATA    X'0167'          ; 00C6 0167
         DATA    X'003E'          ; 00C7 003E
         DATA    X'0000'          ; 00C8 0000
         DATA    X'0000'          ; 00C9 0000
         DATA    X'00CF'          ; 00CA 00CF  ACKFIOT:
         DATA    X'0168'          ; 00CB 0168
         DATA    X'003E'          ; 00CC 003E
         DATA    X'0000'          ; 00CD 0000
         DATA    X'0000'          ; 00CE 0000
         DATA    X'CFCB'          ; 00CF CFCB  ACKM: 'OK'
         DATA    X'00E0'          ; 00D0 00E0  AFIOT:
         DATA    X'0169'          ; 00D1 0169
         DATA    X'001B'          ; 00D2 001B
         DATA    X'0000'          ; 00D3 0000
         DATA    X'0000'          ; 00D4 0000
         DATA    X'C1D3'          ; 00D5 C1D3  AM: 'AS'
         DATA    X'D3C9'          ; 00D6 D3C9  'SI'
         DATA    X'C7CE'          ; 00D7 C7CE  'GN'
         DATA    X'A0C9'          ; 00D8 A0C9  ' I'
         DATA    X'ADCF'          ; 00D9 ADCF  '-O'
         DATA    X'D3C1'          ; 00DA D3C1  EM: 'SA'
         DATA    X'D9A0'          ; 00DB D9A0  'Y '
         DATA    X'C9D4'          ; 00DC C9D4  'IT'
         DATA    X'A0C1'          ; 00DD A0C1  ' A'
         DATA    X'C7C1'          ; 00DE C7C1  'GA'
         DATA    X'C9CE'          ; 00DF C9CE  'IN'
LUN      DATA    X'0000'          ; 00E0 0000  read by 0095 0099 009B 00A6
DEV      DATA    X'0000'          ; 00E1 0000  read by 00AA
         DATA    X'E0E0'          ; 00E2 E0E0  A in the source too: the units' devices  --  PEAT: runs at 0000 = PEAT; '``'; read by 0139
         DATA    X'E0E0'          ; 00E3 E0E0  runs at 0001; '``'
         DATA    X'E0E0'          ; 00E4 E0E0  runs at 0002; '``'
         DATA    X'E0E0'          ; 00E5 E0E0  runs at 0003; '``'
         DATA    X'E0E0'          ; 00E6 E0E0  runs at 0004; '``'
         DATA    X'E0E0'          ; 00E7 E0E0  runs at 0005; '``'
         DATA    X'E0E0'          ; 00E8 E0E0  runs at 0006; '``'
         DATA    X'0000'          ; 00E9 0000  where the call's file table address is  --  RET: runs at 0007 = RET; written by 0134; read by 0118 013E 014B
         DATA    X'0000'          ; 00EA 0000  runs at 0008
         DATA    X'0000'          ; 00EB 0000  runs at 0009
         DATA    X'0000'          ; 00EC 0000  runs at 000A
         DATA    X'0001'          ; 00ED 0001  D1: runs at 000B = D1; read by 011C
         DATA    X'0000'          ; 00EE 0000  runs at 000C
         DATA    X'0000'          ; 00EF 0000  runs at 000D
         DATA    X'0000'          ; 00F0 0000  runs at 000E
; The input or output instruction is made here. A has the function in its top four bits. What comes of it is DIN,
; the device, which is in STATUS by now, and the function with a 4 put in: 9 becomes D, B becomes F and E stays.
; X'0100' more makes a DIN a DOT.
         ORI     X4000            ; 00F1 C025  the 4, out of the CMB at X4000  --  PART2: runs at 000F = PART2
         SRL     12               ; 00F2 0A0C  runs at 0010
         ORI     STATUS           ; 00F3 C06B  DIN and the device, out of STATUS  --  runs at 0011
         SAO                      ; 00F4 0830  odd: a read  --  runs at 0012
         ORI     EOR              ; 00F5 C05B  a DOT, by the 0100 of the CLR at EOR  --  runs at 0013
         STW     DATRAN           ; 00F6 7072  runs at 0014
         LDW     *0               ; 00F7 8800  the buffer, as a byte address  --  runs at 0015
         SLL     1                ; 00F8 0A11  runs at 0016
         STW     BUFFER           ; 00F9 7034  runs at 0017
         LDX     *1               ; 00FA 9801  the count, in bytes  --  runs at 0018
         LDW     *0               ; 00FB 8800  runs at 0019
         SLL     1                ; 00FC 0A11  runs at 001A
         STW     BYTECT           ; 00FD 704E  runs at 001B
; The top bit on the count's address: the high bytes of ALTEST and CRTEST are made a JMP, or for a counted record an
; LDW that does nothing.
         LLB     X'10'            ; 00FE 0610  X'10', a JMP  --  runs at 001C
         IXS     0                ; 00FF 0400  SXP  --  runs at 001D
         LLB     X'80'            ; 0100 0680  X'80', an LDW  --  runs at 001E
         STB     X'0070'          ; 0101 3070  CRTEST  --  runs at 001F; byte 0 of CRTEST
         STB     X'0056'          ; 0102 3056  ALTEST  --  runs at 0020; byte 0 of ALTEST
         JSX     TRANSONE         ; 0103 206F  start the device: a read's first frame comes to nothing, a write puts out the unit's number  --  runs at 0021
         DATA    X'00AF'          ; 0104 00AF  runs at 0022; argument 1 of 0103
         JSX     STATUS           ; 0105 206B  the 8A, or a mark's 87, out; or a frame in, until one is no more than 8A  --  WLOOP: runs at 0023 = WLOOP
         DATA    X'0081'          ; 0106 0081  runs at 0024; argument 1 of 0105
         CMB     X'0089'          ; 0107 4089  bytes are signed, so blank tape and characters without the top bit are more  --  X4000: runs at 0025 = X4000; byte 1 of DOIO.R; read by 00F1
         SLE                      ; 0108 0890  runs at 0026
         JMP     WLOOP            ; 0109 1023  runs at 0027
         LLB     X'10'            ; 010A 0610  the status of a mark  --  runs at 0028
         SEQ                      ; 010B 0860  runs at 0029
         JMP     EOR1             ; 010C 105C  not 8A: to EOR1 with it  --  runs at 002A
         JMP     ALPHA            ; 010D 1030  a JMP for a line; past it for a counted record  --  ALTEST: runs at 002B = ALTEST; written by 0102
         JSX     STATUS           ; 010E 206B  the count, high byte and low  --  runs at 002C
         DATA    X'009C'          ; 010F 009C  runs at 002D; argument 1 of 010E
         JSX     STATUS           ; 0110 206B  runs at 002E
         DATA    X'009D'          ; 0111 009D  runs at 002F; argument 1 of 0110
         LDW     BYTECT           ; 0112 804E  where the buffer ends  --  ALPHA: runs at 0030 = ALPHA
         ADD     BUFFER           ; 0113 A034  runs at 0031
         STW     BYTECT           ; 0114 704E  runs at 0032
         JSX     STATUS           ; 0115 206B  TLOOP: runs at 0033 = TLOOP
         DATA    X'0000'          ; 0116 0000  the next byte's address  --  BUFFER: runs at 0034 = BUFFER; argument 1 of 0115; written by 00F9 011D; read by 0113 011B 0141
         CLB     X'8D'            ; 0117 078D  X'8D'  --  runs at 0035
         LDX     RET              ; 0118 9007  runs at 0036
         SGR                      ; 0119 0880  runs at 0037
         JMP     CRT2             ; 011A 1042  a JMP for a line, if the byte is no more than that  --  CRTEST: runs at 0038 = CRTEST; written by 0101
         LDW     BUFFER           ; 011B 8034  runs at 0039
         ADD     D1               ; 011C A00B  runs at 003A
         STW     BUFFER           ; 011D 7034  runs at 003B
         SUB     BYTECT           ; 011E B04E  runs at 003C
         SAZ                      ; 011F 0800  runs at 003D
         JMP     TLOOP            ; 0120 1033  runs at 003E
         JMP     EOR              ; 0121 105B  the count is done  --  runs at 003F
         LDW     *X'500'          ; 0122 8D00  X-RAY's way out, and it runs: an LDW that does nothing. Also two bytes to send, 8D and the record's first  --  ONECHAR: runs at 0040 = ONECHAR; written by 0133
         JMP     ABSLOAD          ; 0123 1078  to the loader  --  runs at 0041
         SNE                      ; 0124 0870  8D ends the line; anything less goes on into DOIO, with X as at the call, and begins it again  --  CRT2: runs at 0042 = CRT2
         JMP     EOR              ; 0125 105B  runs at 0043
DOIO     LLB     X'8A'            ; 0126 068A  the first byte is a line feed  --  read by 0107; called by 0091 0093 00B6 00BD 0129 0158 015C
         JMP     IOCOM            ; 0127 1051
         JMP     *1               ; 0128 1801  X'46': the transfer is over already  --  runs at 0046
         JSX     DOIO.R           ; 0129 2044  the loader found a mark: read the starting address, and go  --  GTA: runs at 0047 = GTA
         DATA    X'004B'          ; 012A 004B  runs at 0048; argument 1 of 0129
         LDX     ABSF             ; 012B 904B  runs at 0049
         JMP     *0               ; 012C 1800  the top bit, set on the museum's tapes, does not count  --  runs at 004A
; The loader's own file table, and the first record of each pair on a tape is read over its first word: the address
; the image goes to. Its last two words are BYTECT and RET1, which every transfer uses.
         DATA    X'0000'          ; 012D 0000  ABSF: runs at 004B = ABSF; written by 015B; read by 012B
         DATA    X'8000'          ; 012E 8000  a counted record: the count is the tape's  --  runs at 004C; LDW 0
         DATA    X'0049'          ; 012F 0049  unit 4, function 9  --  runs at 004D
         DATA    X'0000'          ; 0130 0000  the count in bytes, then the buffer's end; the status of the loader's transfers  --  BYTECT: runs at 004E = BYTECT; written by 00FD 0114; read by 0112 011E 015E
         DATA    X'0000'          ; 0131 0000  RET1: runs at 004F = RET1; written by 0151; read by 0156
         LLB     X'87'            ; 0132 0687  X'50': the first byte is 87  --  WEOF: runs at 0050
         STB     X'0081'          ; 0133 3081  IOCOM: runs at 0051 = IOCOM; byte 1 of ONECHAR
         STX     RET              ; 0134 6007  runs at 0052
         LDX     *0               ; 0135 9800  the file table  --  runs at 0053
         LDW     *2               ; 0136 8802  runs at 0054
         SRC     4                ; 0137 0A44  the function to the front, the unit into the next instruction  --  runs at 0055
         STB     X'00AF'          ; 0138 30AF  runs at 0056; byte 1 of LOADUNIT
         LDB     X'0000'          ; 0139 5000  the unit's device  --  LOADUNIT: runs at 0057 = LOADUNIT; byte 0 of PEAT; written by 0138
         STB     X'00D7'          ; 013A 30D7  into STATUS  --  runs at 0058; byte 1 of STATUS
         JMP     PART2            ; 013B 100F  runs at 0059
ULIM     DATA    X'0FFF'          ; 013C 0FFF  X'5A': the last word a program may use  --  runs at 005A; written by 008A
         CLR                      ; 013D 0100  no error  --  EOR: runs at 005B = EOR; read by 00F5 0149
         LDX     RET              ; 013E 9007  the status is in A  --  EOR1: runs at 005C = EOR1
         LDX     *0               ; 013F 9800  runs at 005D
         STW     *3               ; 0140 7803  runs at 005E
         LDW     BUFFER           ; 0141 8034  runs at 005F
         STW     *4               ; 0142 7804  runs at 0060
         LDB     X'00E4'          ; 0143 50E4  a DOT?  --  runs at 0061; byte 0 of DATRAN
         CLB     3                ; 0144 0703  runs at 0062
         SNE                      ; 0145 0870  runs at 0063
         JSX     STATUS           ; 0146 206B  then a carriage return  --  runs at 0064
         SML     0                ; 0147 0080  the return's address, and run after a read as an SML 0  --  runs at 0065; argument 1 of 0146; run when a skip passes over the JSX
         LDW     STATUS           ; 0148 806B  DOT, the device and 0: the disconnect  --  runs at 0066
         ORI     EOR              ; 0149 C05B  runs at 0067
         STW     DATRAN           ; 014A 7072  runs at 0068
         LDX     RET              ; 014B 9007  runs at 0069
         SNE                      ; 014C 0870  after a read the wait is passed over: A has the bit SAM looks for  --  runs at 006A
; Wait for the device, then send or take one byte, whose byte address is behind the call.
         DIN     0,0              ; 014D 0200  the device's status, its number planted; TRASMIT in the source too  --  STATUS: runs at 006B = STATUS; written by 013A; read by 00F3 0148; called by 0105 010E 0110 0115 0146
         SRCL    1                ; 014E 0AC1  the interrupt bit to the top  --  runs at 006C
         SAM                      ; 014F 0820  runs at 006D
         JMP     STATUS           ; 0150 106B  runs at 006E
         STX     RET1             ; 0151 604F  without the wait  --  TRANSONE: runs at 006F = TRANSONE; called by 0103
         LDX     *0               ; 0152 9800  runs at 0070
         LDB     *0               ; 0153 5800  runs at 0071
         DATA    X'0000'          ; 0154 0000  the DIN or DOT planted  --  DATRAN: runs at 0072 = DATRAN; run: an instruction stored here; written by 00F6 014A; read by 0143
         STB     *0               ; 0155 3800  a byte sent goes back where it was  --  runs at 0073
         LDX     RET1             ; 0156 904F  runs at 0074
         JSX     *1               ; 0157 2801  runs at 0075
; The loader. A tape is pairs of counted records, an address and what goes there, then a mark and the address to
; start at. It asks for the end only between pairs, by the status in BYTECT.
         JSX     DOIO.R           ; 0158 2044  the image  --  ABS2: runs at 0076 = ABS2
         DATA    X'004B'          ; 0159 004B  runs at 0077; argument 1 of 0158
         LDW     ABZFA            ; 015A 807B  X'78': the address, into the file table itself  --  ABSLOAD: runs at 0078 = ABSLOAD
         STW     ABSF             ; 015B 704B  runs at 0079
         JSX     DOIO.R           ; 015C 2044  a record of one word  --  runs at 007A
         DATA    X'004B'          ; 015D 004B  ABZFA: runs at 007B = ABZFA; argument 1 of 015C; read by 015A
         LDW     BYTECT           ; 015E 804E  BYTECT: the status  --  runs at 007C
         SAZ                      ; 015F 0800  runs at 007D
         JMP     GTA              ; 0160 1047  the mark  --  runs at 007E
         JMP     ABS2             ; 0161 1076  runs at 007F
MMAD     DATA    X'1F00'          ; 0162 1F00  one more than the last word a program may use  --  JMP *X'700'; read by 0081
H127     DATA    X'007F'          ; 0163 007F  read by 008B
H9       DATA    X'0009'          ; 0164 0009  read by 00A0
HF       DATA    X'000F'          ; 0165 000F  read by 00A1
         DATA    X'0005'          ; 0166 0005  H5:
         DATA    X'0006'          ; 0167 0006  H6:
         DATA    X'0001'          ; 0168 0001  H1:
         DATA    X'0002'          ; 0169 0002  H2:
         DATA    X'00FC'          ; 016A 00FC  the tape's check word, not in the source
         END
