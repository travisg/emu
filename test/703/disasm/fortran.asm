; Conversational FORTRAN, the compiler for a 4K machine, DN 393295 rev B
;
; Written by tools/dis703.py. A line marked "not run" is an
; instruction only by being reached from one that ran.

A0040    EQU     X'0040'
A0044    EQU     X'0044'
A0046    EQU     X'0046'
A005A    EQU     X'005A'

         ORG     X'0080'
; The names are ours; Raytheon's are not known. What is said of the program was read from its code,
; and "(seen)" marks what a run was seen to do.
;
; PTIOS's loader enters it at X'80', the tape's last record being 8080. It runs over PTIOS's resident words,
; below X'80', which do its input and output: X'44' starts a transfer, X'46' waits for the teletype's line.
;
; How it goes. COMMAND asks for a letter. G, P and the letters after them come to STMT, once round for each
; statement: the label, then every statement is read as an expression whose first name may be a statement's.
; If STNAMES has it and no = follows, its routine takes the rest of the card; if not, it is an assignment. The
; routines read operands with EXPR, INTEXP and LABREF and put out code a word at a time with EMIT. There is one
; pass. END is a statement like the others: ENDPASS looks for labels never defined and PRERRS prints the errors.
; PREP (P) goes the same way for the sake of the errors, and keeps the cards and not the code.
;
; What it makes. Code goes DOWN from two words below the top of core that PTIOS gives, X'1EFD' in these runs, and
; symbols go UP from X'CFE' (seen); where they would meet is error SZ. X'CFD' holds the address of the main
; program's first word. Several programs can be compiled one after another, a main program and its subroutines,
; in either order (seen).
;
; The code is for the run-time library, which is loaded over the compiler and interprets it. An operation is a
; word, the address in the library of the pair of words that do it (0085-00A9, and 0800 on), and its operands
; are the words below it, the result first, addresses mostly:
; 0800 0085 +    0802 0087 -    0804 0089 *    0806 008B /    integer, real; result, left, right
; 0808 0822 unary minus, integer and real      080A 0814 a store, integer and real
; 0810 080C a store of an integer in a real, and of a real in an integer
; 084A 084C 084E a power: integer of integer, real of integer, real of real
; 082E a DO begins; 0830 its test: variable, step, limit, where to go when done
; 0832 GO TO a label   0834 a jump   0836 GO TO one of several   0838 083A IF, integer and real
; 083C 083E one subscript and two: subscripts, array, result
; 0840 CALL: subroutine, count, the last argument first   0842 a subroutine's entry   0846 RETURN
; 0844 a function not in the library: count and one, result, the last argument first, the function
; 0848 REWIND, BACKSPACE, ENDFILE: PTIOS's routine, unit   082A PAUSE, 0828 STOP: four characters
; 009E READ, 00A3 WRITE: unit, format; three less without a format: unit, array, its length in words
; 00A5 00A7 a real and an integer in a list   00A9 the list's end
; The top bit on an operation says its result is a variable of the program's, which the library's trace prints;
; on an operand, that it is the address of the address.
;
; What is where. 0080 commands; 00E0 statements; 014A symbols and names; 01C3 storage; 0200 cells; 0227 errors;
; 0243 the statements; 0434 the operators; 0513 pieces of syntax; 0547 expressions; 05A7 constants; 0726
; temporaries, labels, putting out code; 07AA characters; 07F7 END; 0800 stacks; 0846 the names known; from 08E2,
; the other 2K page, 08E2 division, 090F END's pass, 0942 tape statements, 095A cards and listing, 09D9 error
; messages, 0AA8 PREP's store, 0B0D COMMON, 0B39 the errors, 0B4B the punch; 0CFD the program compiled.
;
; A routine called by JSX goes back by JSX *0, its return address kept in a cell of its own if it needs one.
; One that answers yes or no comes back to the word behind the call for one and to the word after that for
; the other. SML 0 or 1 sends the reference behind it to the first 2K page, and SML 2 to the second.
RESTART  CLR                      ; 0080 0100  and the command I: forget COMMON, the symbols and the code
         SML     2                ; 0081 0082
         STW     COMSTART         ; 0082 7335
         LDX     SYMBASE          ; 0083 9225
         STX     SYMEND           ; 0084 6209
         LDW     A005A            ; 0085 805A  the top of core, by PTIOS
         SUB     TWO              ; 0086 B1F6
         STW     CODE             ; 0087 7208
         STW     CODETOP          ; 0088 7222
; The line is read off the teletype. Its first letter (each seen):
; I  start again at RESTART
; G  compile from unit 2
; P  PREP: statements typed at the keyboard, each checked as it comes, an error printed with an arrow under its
; column; at END the operator's pause, then the statements accepted are punched
; B  punch what has been compiled on unit 5, an absolute tape in two pieces, symbols and code
; E  to PTIOS's loader, by its X'40'
; and anything else asks again. After G or P, C takes continuation cards: one with a character in column 6 goes on
; with the statement before it, from column 7. It has to read a card ahead to know, so END needs another card
; behind it, not a comment (without one it waits for the reader, seen by hand). Then L lists the source as it is
; read.
; BT punches 128 blank frames on the teletype's own punch before the tape and after (seen, a tape torn off by hand).
COMMAND  LDW     CMDADDR          ; 0089 8147  ask for a line, clear up from the last program while it is typed, then wait for it  --  called by 0933
         SML     2                ; 008A 0082
         STW     CMDFILE          ; 008B 72D7
         JSX     A0044            ; 008C 2044
         DATA    X'8AD7'          ; 008D 8AD7  argument 1 of 008C; '\nW'
E008E    SML     2                ; 008E 0082
         LDW     ERRSTART         ; 008F 8346  no errors yet
         SML     2                ; 0090 0082
         STW     ERREND           ; 0091 720C
         CLR                      ; 0092 0100  no cards read; room for code; not PREP
         SML     2                ; 0093 0082
         STW     CARDNUM          ; 0094 7210
         STW     FULL             ; 0095 778D
         STW     PREPMODE         ; 0096 720A
         LLB     X'29'            ; 0097 0629  the source is a tape: unit 2
         SML     2                ; 0098 0082
         STW     SRCUNIT          ; 0099 71D3
         LDW     MINUS0           ; 009A 8767  no listing, not a subroutine, no continuation
         STW     NOLIST           ; 009B 7224
         STW     SUBR             ; 009C 7302
         STW     CONTIN           ; 009D 7793
         SML     2                ; 009E 0082  no COMMON; nothing executable yet
         STW     COMLIST          ; 009F 7338
         STW     NOTEXEC          ; 00A0 720B
         LDW     DOBASE           ; 00A1 8223  no DO open
         STW     DOTOP            ; 00A2 72A7
         LDW     COMFIRST         ; 00A3 83CF
         STW     COMLINK          ; 00A4 73CE
         JSX     A0046            ; 00A5 2046
         DATA    X'8AD7'          ; 00A6 8AD7  argument 1 of 00A5; '\nW'
E00A7    LDB     CMDLINE          ; 00A7 541E  I
         CLB     X'C9'            ; 00A8 07C9
         SNE                      ; 00A9 0870
         JMP     RESTART          ; 00AA 1080
         CLB     X'D0'            ; 00AB 07D0
         SNE                      ; 00AC 0870
         JMP     CMDPREP          ; 00AD 10C1
         CLB     X'C2'            ; 00AE 07C2
         SNE                      ; 00AF 0870
         JMP     CMDBTAPE         ; 00B0 10C8
         CLB     X'C5'            ; 00B1 07C5
         SNE                      ; 00B2 0870
         JMP     A0040            ; 00B3 1040  E: the loader
         CLB     X'C7'            ; 00B4 07C7
         SEQ                      ; 00B5 0860
         JMP     COMMAND          ; 00B6 1089
CMDMODES LDB     CMDLINE+1        ; 00B7 541F  C?
         CLB     X'C3'            ; 00B8 07C3
         SEQ                      ; 00B9 0860
         JMP     J00BD            ; 00BA 10BD
         STW     CONTIN           ; 00BB 7793
         LDB     LABEL            ; 00BC 5420  behind C, the third character
J00BD    CLB     X'CC'            ; 00BD 07CC  L?
         SNE                      ; 00BE 0870
         STW     NOLIST           ; 00BF 7224
         JMP     NEXTCARD         ; 00C0 10FD
CMDPREP  LDW     MINUS0           ; 00C1 8767
         STW     PREPMODE         ; 00C2 720A
         CLR                      ; 00C3 0100  the source is typed: unit 7, a line edited at the keyboard
         LLB     X'7B'            ; 00C4 067B
         SML     2                ; 00C5 0082
         STW     SRCUNIT          ; 00C6 71D3
         JMP     CMDMODES         ; 00C7 10B7
CMDBTAPE JSX     BLANKTAP         ; 00C8 20DA
J00C9    LDW     SYMEND           ; 00C9 8209  X'CFD' and the symbols
         STW     D00CE            ; 00CA 70CE
         SML     2                ; 00CB 0082
         JSX     PUNCH            ; 00CC 234B
         DATA    X'0CFD'          ; 00CD 0CFD  argument 1 of 00CC
D00CE    DATA    X'8000'          ; 00CE 8000  argument 2 of 00CC; LDW 0; written by 00CA
         LDW     CODE             ; 00CF 8208  the code
         STW     D00D6            ; 00D0 70D6
         LDW     CODETOP          ; 00D1 8222
         ADD     ONE              ; 00D2 A1F5
         STW     D00D7            ; 00D3 70D7
         SML     2                ; 00D4 0082
         JSX     PUNCH            ; 00D5 234B
D00D6    DATA    X'0000'          ; 00D6 0000  argument 1 of 00D5; written by 00D0
D00D7    DATA    X'0000'          ; 00D7 0000  argument 2 of 00D5; written by 00D3
         JSX     BLANKTAP         ; 00D8 20DA
CMDDONE  JMP     COMMAND          ; 00D9 1089
BLANKTAP LDW     CMDLINE          ; 00DA 820F  with T after B, 128 blank frames on the teletype's punch  --  called by 00C8 00D8
         CLB     X'D4'            ; 00DB 07D4
         SEQ                      ; 00DC 0860
         JMP     *0               ; 00DD 1800
         SML     2                ; 00DE 0082
         JMP     PUNBLANK         ; 00DF 11EC
STDONE   LDW     LABEL            ; 00E0 8210  a statement is done: give its label the address where its code began
         SAZ                      ; 00E1 0800
         JMP     J00E4            ; 00E2 10E4
         JMP     STDONE2          ; 00E3 10EF
J00E4    STW     D021F            ; 00E4 721F
         LDW     LABTYPE          ; 00E5 8124
         STW     NAME             ; 00E6 721E
         JSX     FINDNUM          ; 00E7 214B
         JMP     NEWLABEL         ; 00E8 1122
         CAX                      ; 00E9 0130
         LDW     *2               ; 00EA 8802
         SAM                      ; 00EB 0820
         JMP     ERRDD            ; 00EC 122F  it had one already
DEFLABEL LDW     LABCODE          ; 00ED 8211
         STW     *2               ; 00EE 7802
STDONE2  JSX     CHARNOW          ; 00EF 21BA  done, with no label to define: nothing more may be on the card
         CLB     X'20'            ; 00F0 0720
         SEQ                      ; 00F1 0860
         JMP     ERRTR            ; 00F2 123F
         LDX     CARDPTR          ; 00F3 97B8  with C the next card is here already, and is not read
         LDB     *0               ; 00F4 5800
         STW     CHAR             ; 00F5 7205
         LDW     CONTIN           ; 00F6 8793
         SAM                      ; 00F7 0820
         JMP     STMT             ; 00F8 10FF
         LDW     PREPMODE         ; 00F9 820A  PREP keeps the card, being good
         SML     2                ; 00FA 0082
         SAP                      ; 00FB 0810
         JSX     X'02A8'          ; 00FC 22A8  lands at 0AA8 = KEEPCARD under the selection in force
NEXTCARD SML     2                ; 00FD 0082
         JSX     READCARD         ; 00FE 215A
STMT     LDW     REALBIT          ; 00FF 81FE  a new statement: clear the cells that are kept for one
         STW     STACKTOP         ; 0100 7776
         CLR                      ; 0101 0100
         STW     ASSIGN           ; 0102 7226
         STW     INSUBR           ; 0103 7303
         STW     INCALL           ; 0104 7346
         STW     INDO             ; 0105 72A5
         STW     TEMPS            ; 0106 7215
         STW     ONEHOME          ; 0107 7535
         STW     LABEL            ; 0108 7210
         STW     INPAR            ; 0109 764D
         LDX     SYMEND           ; 010A 9209  where the symbols end, in case the statement is given up
         STW     *0               ; 010B 7800
         STX     SYMSTMT          ; 010C 6203
         LDW     CODE             ; 010D 8208  where its code begins, for the label
         STW     LABCODE          ; 010E 7211
LABNEXT  JSX     NEXTCHAR         ; 010F 27AA  the label, columns 1 to 5, or none
         JSX     ISDIGIT          ; 0110 271B
J0111    JMP     LABDIG           ; 0111 1118
FIRSTNAM LDW     STHOME           ; 0112 8148  the first name, as an expression's, that may be a statement's
         STW     EXPRHOME         ; 0113 754F
         LDW     TWO              ; 0114 81F6
         STW     OPLEFT           ; 0115 764C
         STX     FIRST            ; 0116 6212
         JMP     VARIABLE         ; 0117 1568
LABDIG   LDW     LABEL            ; 0118 8210
         SLL     3                ; 0119 0A13
         ADD     LABEL            ; 011A A210
         ADD     LABEL            ; 011B A210
         ADD     RESULT           ; 011C A459
         STW     LABEL            ; 011D 7210
         SAM                      ; 011E 0820  over 32767
         JMP     LABNEXT          ; 011F 110F
BADLABEL JSX     ERROR            ; 0120 2241
         DATA    X'D3CC'          ; 0121 D3CC  argument 1 of 0120; 'SL'
; A label's entry is three words: 3002, the number, and the address of its code, 8000 until it has one.
NEWLABEL LDX     SYMEND           ; 0122 9209
         IXS     3                ; 0123 0403
LABTYPE  DATA    X'3002'          ; 0124 3002  STB 2; read by 00E5 0127 0758 075F
         STX     SYMEND           ; 0125 6209
         DXS     3                ; 0126 0503
         LDW     LABTYPE          ; 0127 8124
         STW     *0               ; 0128 7800
         LDW     LABEL            ; 0129 8210
         STW     *1               ; 012A 7801
         JMP     DEFLABEL         ; 012B 10ED
STDODONE JSX     CHARNOW          ; 012C 21BA  a statement is done that may be the last of a DO: CONTINUE does nothing else
         CLB     X'20'            ; 012D 0720
         SEQ                      ; 012E 0860
         JMP     ERRTR            ; 012F 123F
         LDX     DOTOP            ; 0130 92A7  is its label the innermost open DO's?
         LDW     *0               ; 0131 8800
         CMW     LABEL            ; 0132 F210
         SEQ                      ; 0133 0860
         JMP     STDONE           ; 0134 10E0
         JSX     EMIT             ; 0135 2774  jump back to the test
D0136    DATA    X'0834'          ; 0136 0834  argument 1 of 0135; read by 0349
         LDX     DOTOP            ; 0137 92A7
         LDW     *1               ; 0138 8801
         IXS     2                ; 0139 0402
D013A    DATA    X'0004'          ; 013A 0004  read by 013D 02FE
         STX     DOTOP            ; 013B 62A7
         STW     DOEXIT           ; 013C 72A9
         ADD     D013A            ; 013D A13A  four words up from the test's last
         JSX     PUTWORD          ; 013E 2779
         JSX     ISPREP           ; 013F 2519
J0140    JMP     STDODONE         ; 0140 112C
J0141    LDX     DOEXIT           ; 0141 92A9  the test goes here when it is done; then look at the next DO out, which can end on the same label
         LDW     CODE             ; 0142 8208
         JMP     PATCH            ; 0143 1337
DROPSTMT LDW     SYMSTMT          ; 0144 8203  forget the statement's symbols and take the next card; the code it made stays (seen)  --  called by 0A0F
         STW     SYMEND           ; 0145 7209
         JMP     NEXTCARD         ; 0146 10FD
CMDADDR  DATA    X'020F'          ; 0147 020F  the command's line  --  read by 0089
STHOME   DATA    X'012C'          ; 0148 012C  where the expression reader would go back to  --  read by 0112
D0149    DATA    X'0000'          ; 0149 0000  written by 014D; read by 0161 0170
; The table goes from 0846, the names the compiler has, by 0CFE on to SYMEND. An entry's first word has its length
; in words in the top four bits, 0800 for real, 0400 for one that holds an address (COMMON, a parameter, a
; subscripted element), 0200 for a name that takes parentheses, 0100 for a constant or a function, and its name's
; first character in the low byte. The next two have the other four characters. The kinds:
; 2101, value                 an integer constant
; 39ee, 2 words               a real constant: ee the exponent, excess 80, over 30 bits of fraction
; 30 or 38, name              a variable; the program keeps its value in these three words
; 60 or 68, name, address, 2 dimensions    an array, its storage further on
; 43 or 4B, name, operation   a function or subroutine, 8000 and an address if not in the library
; 30AE, n, n                  a temporary
; 3002, number, address       a label
; A word with the top bit set is not an entry: the rest of it is how many words to pass over.
FINDNAME CLR                      ; 014A 0100  look up NAME, all of it: back to the call if it is not there, past it with its address in A if it is  --  called by 02CE 0310 0391 03D7 0569 05FC
FINDNUM  STW     BYNAME           ; 014B 7218  the same, by the first word's low byte and the second word only: a label, constant or temporary  --  called by 00E7 05C9 0730 075A
         LDW     TABLE            ; 014C 8207
FINDFROM STX     D0149            ; 014D 6149  from the entry in A  --  called by 01B0
         STW     LOOKAT           ; 014E 7217
         LDW     FIFTEEN          ; 014F 81F9  an entry with no length stops the search
         LDX     SYMEND           ; 0150 9209
         STW     *0               ; 0151 7800
         STW     *1               ; 0152 7801
         CLR                      ; 0153 0100
FINDNEXT ADD     LOOKAT           ; 0154 A217
         STW     LOOKAT           ; 0155 7217
         CAX                      ; 0156 0130
         LDW     *1               ; 0157 8801
         CMW     D021F            ; 0158 F21F
         SNE                      ; 0159 0870
         JMP     FINDTRY          ; 015A 1163
FINDLOOK LDW     *0               ; 015B 8800
J015C    SAP                      ; 015C 0810
         JMP     FINDNEXT         ; 015D 1154
         SRL     12               ; 015E 0A0C
         SAZ                      ; 015F 0800
         JMP     FINDNEXT         ; 0160 1154
         LDX     D0149            ; 0161 9149
         JSX     *0               ; 0162 2800
FINDTRY  LDW     *0               ; 0163 8800
         CMB     NAME+1           ; 0164 443D
         SEQ                      ; 0165 0860
         JMP     J015C            ; 0166 115C
         LDW     BYNAME           ; 0167 8218
         SAZ                      ; 0168 0800
         JMP     FINDGOT          ; 0169 116E
         LDW     *2               ; 016A 8802
         CMW     D0220            ; 016B F220
         SEQ                      ; 016C 0860
         JMP     FINDLOOK         ; 016D 115B
FINDGOT  CXA                      ; 016E 0140
         AND     MASK15           ; 016F E200
         LDX     D0149            ; 0170 9149
         JSX     *1               ; 0171 2801
; The first name of a statement is taken with its blanks counting, and at each character that is no letter it is
; looked up in STNAMES. That is how DO20I and GOTO30 are read (seen), why I J=4 is an error (seen), and why a
; name with a digit in it can be assigned to. A name with = behind it is never looked up: IF=3 is good (seen).
GETNAME  STX     GETRET           ; 0172 61B9  read a name into NAME: a letter, then letters and digits, five kept (seen) and the rest passed over  --  called by 02CD 030F 0390 03D6 0568
         CLR                      ; 0173 0100
         STW     WORK2            ; 0174 721C
         LDW     CHAR             ; 0175 8205  I to N are integer
         CLB     X'C0'            ; 0176 07C0
         SGR                      ; 0177 0880
         JMP     ERRID            ; 0178 1227
         CLB     X'C8'            ; 0179 07C8
         SGR                      ; 017A 0880
         JMP     GETREAL          ; 017B 1182
         CLB     X'CE'            ; 017C 07CE
         SGR                      ; 017D 0880
         JMP     GETFIRST         ; 017E 1183
         CLB     X'DA'            ; 017F 07DA
         SLE                      ; 0180 0890
         JMP     ERRID            ; 0181 1227
GETREAL  ORI     REALLET          ; 0182 C589
GETFIRST STW     NAME             ; 0183 721E
         LDW     BLANKS           ; 0184 8201
         STW     D021F            ; 0185 721F
         STW     D0220            ; 0186 7220
GETCHAR  LDW     CARDPTR          ; 0187 87B8
         STW     CHARAT           ; 0188 71C1
         LDW     FIRST            ; 0189 8212
         SAZ                      ; 018A 0800
         JMP     GETTIGHT         ; 018B 119D
         JSX     NEXTCHAR         ; 018C 27AA  past blanks, but not in the first name
GETLET   CLB     X'C0'            ; 018D 07C0
         SGR                      ; 018E 0880
         JMP     GETOTHER         ; 018F 119F
         CLB     X'DA'            ; 0190 07DA
         SLE                      ; 0191 0890
         JMP     GETOTHER         ; 0192 119F
GETKEEP  LDW     WORK2            ; 0193 821C
         CLB     4                ; 0194 0704
         SNE                      ; 0195 0870
         JMP     GETCHAR          ; 0196 1187
         ADD     ONE              ; 0197 A1F5  a letter's place in the words of NAME
         STW     WORK2            ; 0198 721C
         CAX                      ; 0199 0130
         LDW     CHAR             ; 019A 8205
         STB     *X'43D'          ; 019B 3C3D
         JMP     GETCHAR          ; 019C 1187
GETTIGHT JSX     ANYCHAR          ; 019D 27B3
         JMP     GETLET           ; 019E 118D
GETOTHER CLB     X'BD'            ; 019F 07BD
         SNE                      ; 01A0 0870
         JMP     GETDONE          ; 01A1 11A7
         LDW     FIRST            ; 01A2 8212
         SAZ                      ; 01A3 0800
         JMP     GETSTMT          ; 01A4 11AD
GETDIGIT JSX     ISDIGIT          ; 01A5 271B
J01A6    JMP     GETKEEP          ; 01A6 1193
GETDONE  LDW     FIRST            ; 01A7 8212  the first name, and an = : an assignment is executable
         STW     ASSIGN           ; 01A8 7226
         SAZ                      ; 01A9 0800
         JSX     FIRSTEX          ; 01AA 21C3
GETBACK  LDX     GETRET           ; 01AB 91B9
         JMP     GETGO            ; 01AC 11B6
GETSTMT  CLR                      ; 01AD 0100  is it a statement's name?
         STW     BYNAME           ; 01AE 7218
         LDW     STADDR           ; 01AF 820E
         JSX     FINDFROM         ; 01B0 214D
         JMP     GETDIGIT         ; 01B1 11A5
         CAX                      ; 01B2 0130  END's routine is given as -1
         LDX     *3               ; 01B3 9803
         IXS     0                ; 01B4 0400
         JMP     DOEND            ; 01B5 17F7
GETGO    CLR                      ; 01B6 0100  to the statement's routine, the character behind the name in hand
         STW     FIRST            ; 01B7 7212
         JMP     CHARNOW          ; 01B8 11BA
GETRET   DATA    X'0000'          ; 01B9 0000  written by 0172 01BA; read by 01AB 01BF
CHARNOW  STX     GETRET           ; 01BA 61B9  the character in hand, or the next one if it is a blank  --  called by 00EF 012C
         LDW     CHAR             ; 01BB 8205
         CLB     X'A0'            ; 01BC 07A0
         SNE                      ; 01BD 0870
         JSX     NEXTCHAR         ; 01BE 27AA
         LDX     GETRET           ; 01BF 91B9
         JSX     *0               ; 01C0 2800
CHARAT   DATA    X'0000'          ; 01C1 0000  the byte address of the last character read, for the arrow under an error  --  written by 0188 07AC; read by 0A27
FIRSTRET DATA    X'0000'          ; 01C2 0000  written by 01C3; read by 01F2
FIRSTEX  STX     FIRSTRET         ; 01C3 61C2  an executable statement: at the first, give the arrays and COMMON their storage  --  called by 01AA 0243 0268 027E 02AA 0304 030E 036A 039B 0949
         LDW     NOTEXEC          ; 01C4 820B
         SAM                      ; 01C5 0820
         JMP     *0               ; 01C6 1800
         JSX     ISPREP           ; 01C7 2519  not under PREP
J01C8    JMP     FIRSTSET         ; 01C8 11F1
J01C9    LDX     SUBR             ; 01C9 9302
         LDW     CODE             ; 01CA 8208
         SML     2                ; 01CB 0082
         JMP     COMMONS          ; 01CC 130D  COMMON first, over in the other page
ARRAYS   LDW     TABLE            ; 01CD 8207  the arrays, each behind the last symbol  --  called by 0B33
         JMP     ARRLOOK          ; 01CE 11D0
ARRNEXT  ADD     LOOKAT           ; 01CF A217
ARRLOOK  STW     LOOKAT           ; 01D0 7217
         CAX                      ; 01D1 0130
         LDW     *0               ; 01D2 8800
         AND     ARRBITS          ; 01D3 E1FF  an array?
         ORE     ARRBITS          ; 01D4 D1FF
         SAZ                      ; 01D5 0800
         JMP     ARRDONE          ; 01D6 11EB
         LDW     *3               ; 01D7 8803  that has no address yet
         SAZ                      ; 01D8 0800
         JMP     ARRDONE          ; 01D9 11EB
         STX     SYMBOL           ; 01DA 620D
         LDW     SYMEND           ; 01DB 8209
         STW     *3               ; 01DC 7803
         JSX     SIZE             ; 01DD 2413
         LDX     SYMEND           ; 01DE 9209
         ORI     MINUS0           ; 01DF C767  until the program stores there its first word says how long it is, so that a search passes over it
         STW     *0               ; 01E0 7800
         AND     MASK15           ; 01E1 E200
         ADD     SYMEND           ; 01E2 A209
         STW     SYMEND           ; 01E3 7209
         CMW     CODE             ; 01E4 F208
         CAX                      ; 01E5 0130
         CLR                      ; 01E6 0100
         SLE                      ; 01E7 0890
         JMP     PUTROOM          ; 01E8 1786
         STW     *0               ; 01E9 7800
         LDX     SYMBOL           ; 01EA 920D
ARRDONE  LDW     *0               ; 01EB 8800
         SAP                      ; 01EC 0810
         JMP     ARRNEXT          ; 01ED 11CF
         SRL     12               ; 01EE 0A0C
         SAZ                      ; 01EF 0800
         JMP     ARRNEXT          ; 01F0 11CF
FIRSTSET STW     NOTEXEC          ; 01F1 720B
         LDX     FIRSTRET         ; 01F2 91C2
         JSX     *0               ; 01F3 2800
ZERO     DATA    X'0000'          ; 01F4 0000  read by 0442 048F 04E0
ONE      DATA    X'0001'          ; 01F5 0001  and the count of B's address record  --  read by 00D2 0197 0250 0258 ...
TWO      DATA    X'0002'          ; 01F6 0002  and the words read for a command  --  read by 0086 0114 03B0
THREE    DATA    X'0003'          ; 01F7 0003  read by 038E
SEVEN    DATA    X'0007'          ; 01F8 0007  read by 05B4
FIFTEEN  DATA    X'000F'          ; 01F9 000F  read by 014F 0423 0722 0786
         DATA    X'0024'          ; 01FA 0024  the words in a card: 72 characters  --  CARDLEN:
REALEXP  DATA    X'00AD'          ; 01FB 00AD  80 and 45, the places in three words  --  read by 05F3 06F0
PARENBIT DATA    X'0200'          ; 01FC 0200  read by 0400
ADDRBIT  DATA    X'0400'          ; 01FD 0400  read by 02E4 03C6 050B 079B
REALBIT  DATA    X'0800'          ; 01FE 0800  and the bottom of the expression stack  --  read by 00FF 04AA 04EF 0687 ...
ARRBITS  DATA    X'6200'          ; 01FF 6200  STX X'200'; read by 01D3 01D4
MASK15   DATA    X'7FFF'          ; 0200 7FFF  STW *X'7FF'; read by 016F 01E1 0420
BLANKS   DATA    X'A0A0'          ; 0201 A0A0  '  '; read by 0184
INPLACE  DATA    X'0000'          ; 0202 0000  a result went straight into its variable  --  written by 047F 0484; read by 045E
SYMSTMT  DATA    X'0000'          ; 0203 0000  SYMEND as the statement began  --  written by 010C; read by 0144 0A1D
MIXED    DATA    X'0000'          ; 0204 0000  the operands' modes differ  --  written by 0688; read by 049B 04B2
CHAR     DATA    X'0020'          ; 0205 0020  the character in hand; X'20', which no card can hold, is the card's end  --  written by 00F5 07BA; read by 0175 019A 01BB 0244 ...
CARRY    DATA    X'0000'          ; 0206 0000  written by 06C7; read by 06D7
TABLE    DATA    X'0846'          ; 0207 0846  read by 014C 01CD 07FD
CODE     DATA    X'0000'          ; 0208 0000  where the next word of code goes, downward  --  written by 0087 03B5 0784 0AB9 ...; read by 00CF 010D 0142 01CA ...
SYMEND   DATA    X'0D02'          ; 0209 0D02  the first word past the symbols  --  written by 0084 0125 0145 01E3 ...; read by 00C9 010A 0122 0150 ...
PREPMODE DATA    X'0000'          ; 020A 0000  8000 under PREP  --  written by 0096 00C2; read by 00F9 03B1 0519 077C ...
NOTEXEC  DATA    X'0000'          ; 020B 0000  8000 until the first executable statement  --  written by 00A0 01F1; read by 01C4
SIZELEFT DATA    X'0000'          ; 020C 0000  written by 0421 0429; read by 0425 042D
SYMBOL   DATA    X'0000'          ; 020D 0000  the entry in hand  --  written by 01DA 0393 03D9 03ED ...; read by 01EA 02DF 03AE 03C2 ...
STADDR   DATA    X'088B'          ; 020E 088B  STNAMES  --  read by 01AF
CMDLINE  DATA    X'0000'          ; 020F 0000  the command's four characters; then the type of a temporary  --  written by 04EA; read by 00A7 00B7 00DA 04F1
LABEL    DATA    X'0000'          ; 0210 0000  the statement's label; the second half of CMDLINE  --  written by 0108 011D; read by 00BC 00E0 0118 011A ...
LABCODE  DATA    X'0000'          ; 0211 0000  where the statement's code begins  --  written by 010E 035C; read by 00ED 035A
FIRST    DATA    X'0000'          ; 0212 0000  not 0 while the first name is read  --  written by 0116 01B7; read by 0189 01A2 01A7
RIGHTTYP DATA    X'0000'          ; 0213 0000  the first words of the operands' entries  --  written by 0682; read by 0440 0447 0473 04A4 ...
LEFTTYP  DATA    X'0000'          ; 0214 0000  written by 0685; read by 0448 04BC
TEMPS    DATA    X'0000'          ; 0215 0000  temporaries in this statement  --  written by 0106 072C; read by 072A
RESTYPE  DATA    X'0000'          ; 0216 0000  0800, a real result  --  written by 04AB 068B; read by 0454 048C 049E 04A9 ...
LOOKAT   DATA    X'0000'          ; 0217 0000  written by 014E 0155 01D0; read by 0154 01CF
BYNAME   DATA    X'0000'          ; 0218 0000  written by 014B 01AE; read by 0167
LEFT2    DATA    X'0000'          ; 0219 0000  the operand below LEFT, the stack's top but two  --  written by 07DD 07F2; read by 0471 07D5 07EB
DIGRET   DATA    X'0000'          ; 021A 0000  written by 0710; read by 0713
WORK     DATA    X'0000'          ; 021B 0000  for one thing and another: labels counted, a jump's place, an exponent  --  written by 0251 0259 034C 0424 ...; read by 0257 0263 035F 042A ...
WORK2    DATA    X'0000'          ; 021C 0000  characters, digits, a place in the code  --  written by 0174 0198 034E 0416 ...; read by 0193 0354 0363 041B ...
EXPSIGN  DATA    X'0000'          ; 021D 0000  written by 05E5; read by 05EA
NAME     DATA    X'0000'          ; 021E 0000  three words: a name as its entry has it, or a number's exponent and fraction  --  written by 00E6 0183 026B 05C8 ...; read by 0164 0273 02F6 033B ...
D021F    DATA    X'0000'          ; 021F 0000  written by 00E4 0185 05C6 06C2 ...; read by 0158 02F9 033E 03E4 ...
D0220    DATA    X'0000'          ; 0220 0000  written by 0186 06BA 06D5 06E3 ...; read by 016B 02FB 0340 03E6 ...
NUMBER   DATA    X'0000'          ; 0221 0000  an integer, or the low word of a fraction  --  written by 05A9 05B8 06B2 06D0 ...; read by 03AA 03FA 0402 0407 ...
CODETOP  DATA    X'0000'          ; 0222 0000  written by 0088 03B7; read by 00D1 0AE2
DOBASE   DATA    X'0846'          ; 0223 0846  read by 00A1 07FB
NOLIST   DATA    X'0000'          ; 0224 0000  8000: no listing  --  written by 009B 00BF; read by 0979 09FB
SYMBASE  DATA    X'0D02'          ; 0225 0D02  read by 0083
ASSIGN   DATA    X'0000'          ; 0226 0000  the statement began as NAME= and has not come to the store  --  written by 0102 01A8 0485 04B1; read by 065A
; The errors, a JSX with the code behind it; the rest of the statement is not looked at. From the sessions:
; ID  a name is wanted                           CN  a constant that cannot be, or is too big
; NA  not to be assigned to: a function; or not  DD  defined already
; the name of an array where one is wanted   NI  not an integer
; ML  a ( is missing                             MR  a ) is missing
; DS  dimensions too big: 16384 words or over    CM  a second COMMON
; LL  LOCAT not in its form, or its address      MX  integer and real in one operation
; not above X'C1C'                           TR  something behind the end of the statement
; MC  a comma is missing; or dimensions in a     OP  an operator is wanted
; SUBROUTINE card                            SL  a label is wanted, or it is over 32767
; RT  RETURN in a main program                   SZ  no room
; DN  a DO not ended                             LA  the label with that number not defined
; DN and LA come at END, and LA's number is the label's; the others' is the card's.
ERRID    JSX     ERROR            ; 0227 2241
         DATA    X'C9C4'          ; 0228 C9C4  argument 1 of 0227; 'ID'
ERRMR    JSX     ERROR            ; 0229 2241
         DATA    X'CDD2'          ; 022A CDD2  argument 1 of 0229; 'MR'
ERRNA    JSX     ERROR            ; 022B 2241
         DATA    X'CEC1'          ; 022C CEC1  argument 1 of 022B; 'NA'
ERRCN    JSX     ERROR            ; 022D 2241
         DATA    X'C3CE'          ; 022E C3CE  argument 1 of 022D; 'CN'
ERRDD    JSX     ERROR            ; 022F 2241
         DATA    X'C4C4'          ; 0230 C4C4  argument 1 of 022F; 'DD'
ERRML    JSX     ERROR            ; 0231 2241
         DATA    X'CDCC'          ; 0232 CDCC  argument 1 of 0231; 'ML'
ERRNI    JSX     ERROR            ; 0233 2241
         DATA    X'CEC9'          ; 0234 CEC9  argument 1 of 0233; 'NI'
ERRDS    JSX     ERROR            ; 0235 2241
         DATA    X'C4D3'          ; 0236 C4D3  argument 1 of 0235; 'DS'
ERRCM    JSX     ERROR            ; 0237 2241
         DATA    X'C3CD'          ; 0238 C3CD  argument 1 of 0237; 'CM'
ERRLL    JSX     ERROR            ; 0239 2241
         DATA    X'CCCC'          ; 023A CCCC  argument 1 of 0239; 'LL'
ERRMX    JSX     ERROR            ; 023B 2241
         DATA    X'CDD8'          ; 023C CDD8  argument 1 of 023B; 'MX'
ERRMC    JSX     ERROR            ; 023D 2241
         DATA    X'CDC3'          ; 023E CDC3  argument 1 of 023D; 'MC'
ERRTR    JSX     ERROR            ; 023F 2241
         DATA    X'D4D2'          ; 0240 D4D2  argument 1 of 023F; 'TR'
ERROR    SML     2                ; 0241 0082  called by 0120 0227 0229 022B 022D 022F 0231 0233 0235 0237 0239 023B 023D 023F 030A 0649 078B
         JMP     REPORT           ; 0242 11F8
DOGOTO   JSX     FIRSTEX          ; 0243 21C3
GOTOWHAT LDW     CHAR             ; 0244 8205
         CLB     X'A8'            ; 0245 07A8
         SNE                      ; 0246 0870
         JMP     GOTOCOMP         ; 0247 124E
         JSX     EMIT             ; 0248 2774
         DATA    X'0832'          ; 0249 0832  argument 1 of 0248
         JMP     LASTLAB          ; 024A 1279
         JSX     NEXTCHAR         ; 024B 27AA  GO TO: past the two characters of TO, whatever they are  --  DOGO:
         JSX     NEXTCHAR         ; 024C 27AA
         JMP     DOGOTO           ; 024D 1243
GOTOCOMP JSX     EMIT             ; 024E 2774  GO TO (labels), variable
         DATA    X'0836'          ; 024F 0836  argument 1 of 024E
         LDW     ONE              ; 0250 81F5  the count is one more than the labels
         STW     WORK             ; 0251 721B
         LDW     CODE             ; 0252 8208
         STW     COUNT            ; 0253 7301
         JSX     PUTWORD          ; 0254 2779
GOTOLAB  JSX     NEXTCHAR         ; 0255 27AA
         JSX     LABREF           ; 0256 274A
         LDW     WORK             ; 0257 821B
         ADD     ONE              ; 0258 A1F5
         STW     WORK             ; 0259 721B
         LDW     CHAR             ; 025A 8205
         CLB     X'AC'            ; 025B 07AC
         SNE                      ; 025C 0870
         JMP     GOTOLAB          ; 025D 1255
         JSX     RIGHTPAR         ; 025E 2522
         CLB     X'AC'            ; 025F 07AC  the comma may be left out
         SNE                      ; 0260 0870
         JSX     NEXTCHAR         ; 0261 27AA
         LDX     COUNT            ; 0262 9301
         LDW     WORK             ; 0263 821B
         STW     *0               ; 0264 7800
         JSX     INTONE           ; 0265 2528
         JSX     PUTOPND          ; 0266 2794
         JMP     STDONE           ; 0267 10E0
         JSX     FIRSTEX          ; 0268 21C3  DOIF:
IFTEST   JSX     LEFTPAR          ; 0269 251D  the expression ends on the ) that has no ( in it
         JSX     EXPR             ; 026A 2550
         STW     NAME             ; 026B 721E
         CAX                      ; 026C 0130
         LDW     *0               ; 026D 8800
         SLC     4                ; 026E 0A54
         SAP                      ; 026F 0810
         JMP     IFREAL           ; 0270 127B
         JSX     EMIT             ; 0271 2774
         DATA    X'0838'          ; 0272 0838  argument 1 of 0271
; Any character does for the commas. With two labels it reads past the card's end for the third, into what is left
; of a longer card before it: that can be an error (seen) or none (seen by hand).
IFLABS   LDW     NAME             ; 0273 821E  what stands between the labels is not looked at
         JSX     PUTOPND          ; 0274 2794
         JSX     LABREF           ; 0275 274A
         JSX     NEXTCHAR         ; 0276 27AA
         JSX     LABREF           ; 0277 274A
         JSX     NEXTCHAR         ; 0278 27AA
LASTLAB  JSX     LABREF           ; 0279 274A
         JMP     STDONE           ; 027A 10E0
IFREAL   JSX     EMIT             ; 027B 2774
         DATA    X'083A'          ; 027C 083A  argument 1 of 027B
         JMP     IFLABS           ; 027D 1273
; DO: I=1 is compiled as an expression, an assignment of an integer; so are the limit and the step, and each may
; be any expression (seen). The code is the start, the test, and what the DO encloses; the statement with its
; label ends in a jump back to the test (STDODONE). DOTOP has two words for each DO open: its label, and the
; place in its test for the way out.
         JSX     FIRSTEX          ; 027E 21C3  DODO:
DOLABEL  JSX     GETLAB           ; 027F 274E
         CAX                      ; 0280 0130
         LDW     *1               ; 0281 8801
         STW     DONUM            ; 0282 72A8
         STX     INDO             ; 0283 62A5  temporaries from here on are the DO's
         JSX     INTEXP           ; 0284 2536
         STW     DOVAR            ; 0285 7293
         JSX     COMMA            ; 0286 2513
J0287    JMP     ERRMC            ; 0287 123D
         JSX     INTEXP           ; 0288 2536
         STW     DOLIMIT          ; 0289 7297
         JSX     COMMA            ; 028A 2513
DOSTEP1  JMP     DONOSTEP         ; 028B 12A2
         JSX     INTEXP           ; 028C 2536  a step
DOPUT    STW     DOSTEP           ; 028D 7295
         JSX     EMIT             ; 028E 2774
         DATA    X'082E'          ; 028F 082E  argument 1 of 028E
         JSX     EMIT             ; 0290 2774
         DATA    X'0830'          ; 0291 0830  argument 1 of 0290
         JSX     EMITOPND         ; 0292 2791
DOVAR    DATA    X'0000'          ; 0293 0000  argument 1 of 0292; written by 0285
         JSX     EMITOPND         ; 0294 2791
DOSTEP   DATA    X'0000'          ; 0295 0000  argument 1 of 0294; written by 028D
         JSX     EMITOPND         ; 0296 2791
DOLIMIT  DATA    X'0000'          ; 0297 0000  argument 1 of 0296; written by 0289
         STW     DOEXIT           ; 0298 72A9
         JSX     PUTWORD          ; 0299 2779
         LDX     DOTOP            ; 029A 92A7
         DXS     2                ; 029B 0502
         LDW     DONUM            ; 029C 82A8
         STW     *0               ; 029D 7800
         LDW     DOEXIT           ; 029E 82A9
         STW     *1               ; 029F 7801
         STX     DOTOP            ; 02A0 62A7
         JMP     STDONE           ; 02A1 10E0
DONOSTEP LDW     DOONE            ; 02A2 82A4
         JMP     DOPUT            ; 02A3 128D
DOONE    DATA    X'0CFE'          ; 02A4 0CFE  the constant 1 every program has  --  read by 02A2
INDO     DATA    X'0000'          ; 02A5 0000  not 0 in a DO statement  --  written by 0105 0283; read by 0727
DOTEMPS  DATA    X'0000'          ; 02A6 0000  temporaries in DO statements, counted on from one to the next  --  written by 0747; read by 0745
DOTOP    DATA    X'0846'          ; 02A7 0846  written by 00A2 013B 02A0; read by 0130 0137 029A 07FC
DONUM    DATA    X'0000'          ; 02A8 0000  written by 0282; read by 029C
DOEXIT   DATA    X'0000'          ; 02A9 0000  written by 013C 0298; read by 0141 029E
         JSX     FIRSTEX          ; 02AA 21C3  DOPAUSE:
PAUSEPUT JSX     EMIT             ; 02AB 2774
         DATA    X'082A'          ; 02AC 082A  argument 1 of 02AB
FOURCHAR LDW     CHAR             ; 02AD 8205  the characters behind PAUSE or STOP, four at most, a Z in front of them dropped (seen)
         CLB     X'DA'            ; 02AE 07DA
         SNE                      ; 02AF 0870
         JSX     CHARORBL         ; 02B0 22BE
         STB     CHARS12          ; 02B1 3578
         JSX     CHARORBL         ; 02B2 22BE
J02B3    STB     CHARS12+1        ; 02B3 3579
         JSX     CHARORBL         ; 02B4 22BE
J02B5    STB     CHARS34          ; 02B5 3574
         JSX     CHARORBL         ; 02B6 22BE
J02B7    STB     CHARS34+1        ; 02B7 3575
         JSX     CHARORBL         ; 02B8 22BE
J02B9    JSX     EMIT             ; 02B9 2774  code goes downward, so the second pair is first
CHARS34  DATA    X'0000'          ; 02BA 0000  argument 1 of 02B9; written by 02B5 02B7
         JSX     EMIT             ; 02BB 2774
CHARS12  DATA    X'0000'          ; 02BC 0000  argument 1 of 02BB; written by 02B1 02B3
         JMP     STDODONE         ; 02BD 112C
CHARORBL LDW     CHAR             ; 02BE 8205  the character in hand and on to the next, or a blank at the card's end  --  called by 02B0 02B2 02B4 02B6 02B8
         CLB     X'20'            ; 02BF 0720
         SEQ                      ; 02C0 0860
         JMP     NEXTCHAR         ; 02C1 17AA
         LLB     X'A0'            ; 02C2 06A0
         JMP     *0               ; 02C3 1800
         JSX     EMIT             ; 02C4 2774  DOSTOP:
         DATA    X'0828'          ; 02C5 0828  argument 1 of 02C4
         JMP     FOURCHAR         ; 02C6 12AD
; SUBROUTINE: ahead of the entry's code are two words: at +2 a place for the return address, at +1 the number of
; arguments, which the library holds a CALL to. A word below for each argument takes its address at the CALL;
; a parameter's entry points there.
         JSX     PUTWORD          ; 02C7 2779  DOSUBR:
         CLR                      ; 02C8 0100
         STW     COUNT            ; 02C9 7301
         JSX     PUTWORD          ; 02CA 2779
         STW     SUBR             ; 02CB 7302
         STW     INSUBR           ; 02CC 7303
         JSX     GETNAME          ; 02CD 2172  the name may be known from a CALL
         JSX     FINDNAME         ; 02CE 214A
         JMP     SUBNEW           ; 02CF 12F5
         CAX                      ; 02D0 0130
         LDW     *3               ; 02D1 8803  compiled already
         SAZ                      ; 02D2 0800
         JMP     ERRDD            ; 02D3 122F
SUBENTRY LDW     SUBR             ; 02D4 8302
         ORI     MINUS0           ; 02D5 C767
         STW     *3               ; 02D6 7803
         JSX     EMIT             ; 02D7 2774
         DATA    X'0842'          ; 02D8 0842  argument 1 of 02D7
         LDW     CHAR             ; 02D9 8205
         CLB     X'A8'            ; 02DA 07A8
         SEQ                      ; 02DB 0860
         JMP     STDONE2          ; 02DC 10EF
         JSX     NEXTCHAR         ; 02DD 27AA
SUBPARAM JSX     DECLARE          ; 02DE 23D5  declared as in a DIMENSION, but dimensions here are error MC: those go in one (seen)
         LDX     SYMBOL           ; 02DF 920D
         LDW     CODE             ; 02E0 8208
         ORI     MINUS0           ; 02E1 C767
         STW     *3               ; 02E2 7803
         LDW     *0               ; 02E3 8800
         ORI     ADDRBIT          ; 02E4 C1FD
         STW     *0               ; 02E5 7800
         JSX     PUTWORD          ; 02E6 2779
         LDX     COUNT            ; 02E7 9301
         IXS     1                ; 02E8 0401
D02E9    DATA    X'4300'          ; 02E9 4300  CMB X'300'; read by 02F7 033C
         STX     COUNT            ; 02EA 6301
         JSX     COMMA            ; 02EB 2513
J02EC    JMP     SUBCLOSE         ; 02EC 12EE
         JMP     SUBPARAM         ; 02ED 12DE
SUBCLOSE JSX     RIGHTPAR         ; 02EE 2522
         JSX     ISPREP           ; 02EF 2519
J02F0    JMP     STDONE2          ; 02F0 10EF
SUBCOUNT LDX     SUBR             ; 02F1 9302
         LDW     COUNT            ; 02F2 8301
         STW     *1               ; 02F3 7801
         JMP     STDONE2          ; 02F4 10EF
SUBNEW   LDX     SYMEND           ; 02F5 9209
         LDW     NAME             ; 02F6 821E
         ORI     D02E9            ; 02F7 C2E9
         STW     *0               ; 02F8 7800
         LDW     D021F            ; 02F9 821F
         STW     *1               ; 02FA 7801
         LDW     D0220            ; 02FB 8220
         STW     *2               ; 02FC 7802
         CXA                      ; 02FD 0140
         ADD     D013A            ; 02FE A13A
         STW     SYMEND           ; 02FF 7209
         JMP     SUBENTRY         ; 0300 12D4
COUNT    DATA    X'0000'          ; 0301 0000  written by 0253 02C9 02EA 0324 ...; read by 0262 02E7 02F2 032F ...
SUBR     DATA    X'0000'          ; 0302 0000  8000 in a main program; the entry of a subroutine  --  written by 009C 02CB; read by 01C9 02D4 02F1 0307
INSUBR   DATA    X'0000'          ; 0303 0000  not 0 in a SUBROUTINE card  --  written by 0103 02CC; read by 03F5
         JSX     FIRSTEX          ; 0304 21C3  DORETURN:
RETPUT   JSX     EMIT             ; 0305 2774
         DATA    X'0846'          ; 0306 0846  argument 1 of 0305
         LDW     SUBR             ; 0307 8302
         SAM                      ; 0308 0820
         JMP     RETOK            ; 0309 130C
         JSX     ERROR            ; 030A 2241  the operation is out by now, and stays
         DATA    X'D2D4'          ; 030B D2D4  argument 1 of 030A; 'RT'
RETOK    JSX     PUTWORD          ; 030C 2779
         JMP     STDONE           ; 030D 10E0
         JSX     FIRSTEX          ; 030E 21C3  DOCALL:
CALLNAME JSX     GETNAME          ; 030F 2172
         JSX     FINDNAME         ; 0310 214A
         JMP     CALLNEW          ; 0311 133A
CALLKNOW STW     CALLED           ; 0312 7339
         LDW     CHAR             ; 0313 8205
         CLB     X'A8'            ; 0314 07A8
         SEQ                      ; 0315 0860
         JMP     CALLPUT          ; 0316 131A
         JSX     NEXTCHAR         ; 0317 27AA
         STX     INCALL           ; 0318 6346
         JSX     EXPR             ; 0319 2550  the arguments, an expression with commas in it, are left on the stack
CALLPUT  JSX     EMIT             ; 031A 2774
         DATA    X'0840'          ; 031B 0840  argument 1 of 031A
         LDW     CALLED           ; 031C 8339
         JSX     PUTWORD          ; 031D 2779
         LDW     INCALL           ; 031E 8346
         SAZ                      ; 031F 0800
         JMP     CALLARGS         ; 0320 1322
         JMP     PUTLAST          ; 0321 1396
CALLARGS CLR                      ; 0322 0100
         STW     INCALL           ; 0323 7346
         STW     COUNT            ; 0324 7301
         LDW     CODE             ; 0325 8208
         STW     CALLED           ; 0326 7339
         JSX     PUTWORD          ; 0327 2779
CALLARG  LDW     OPNOW            ; 0328 864B  off the stack, the last first
         CLB     2                ; 0329 0702
         SNE                      ; 032A 0870
         JMP     CALLCNT          ; 032B 1333
         LDW     RIGHT            ; 032C 845D
         JSX     PUTOPND          ; 032D 2794
         JSX     POP              ; 032E 27E6
         LDW     COUNT            ; 032F 8301
         ADD     ONE              ; 0330 A1F5
         STW     COUNT            ; 0331 7301
         JMP     CALLARG          ; 0332 1328
CALLCNT  JSX     ISPREP           ; 0333 2519
J0334    JMP     STDODONE         ; 0334 112C
J0335    LDX     CALLED           ; 0335 9339
         LDW     COUNT            ; 0336 8301
PATCH    STW     *0               ; 0337 7800  put the count in its place, or the way out in a DO's test
         JMP     STDODONE         ; 0338 112C
CALLED   DATA    X'0000'          ; 0339 0000  written by 0312 0326; read by 031C 0335
CALLNEW  LDX     SYMEND           ; 033A 9209  43 or 4B as its first letter goes, defined or not yet
         LDW     NAME             ; 033B 821E
         ORI     D02E9            ; 033C C2E9
         STW     *0               ; 033D 7800
         LDW     D021F            ; 033E 821F
         STW     *1               ; 033F 7801
         LDW     D0220            ; 0340 8220
         STW     *2               ; 0341 7802
         CLR                      ; 0342 0100
         STW     *3               ; 0343 7803
         CXA                      ; 0344 0140
         IXS     4                ; 0345 0404
INCALL   DATA    X'0000'          ; 0346 0000  not 0 while a CALL's arguments are read: a comma goes between them  --  written by 0104 0318 0323; read by 031E 0662
         STX     SYMEND           ; 0347 6209
         JMP     CALLKNOW         ; 0348 1312
; FORMAT is stored as it stands, from its ( to the card's end, blanks and all, two characters to a word and
; behind a jump over it. As the words go downward so do the characters: the first of a pair is in the low byte.
; What is in it is not looked at until the library runs it.
         LDW     D0136            ; 0349 8136  DOFORMAT:
         JSX     PUTWORD          ; 034A 2779
         JSX     PUTWORD          ; 034B 2779
         STW     WORK             ; 034C 721B
         JSX     LEFTPAR          ; 034D 251D
FMTPAIR  STW     WORK2            ; 034E 721C
         JSX     ANYCHAR          ; 034F 27B3
         CLB     X'20'            ; 0350 0720
         SNE                      ; 0351 0870
         JMP     FMTODD           ; 0352 1363
         SLL     8                ; 0353 0A18
         ORI     WORK2            ; 0354 C21C
         JSX     PUTWORD          ; 0355 2779
         JSX     ANYCHAR          ; 0356 27B3
         CLB     X'20'            ; 0357 0720
         SEQ                      ; 0358 0860
         JMP     FMTPAIR          ; 0359 134E
FMTEND   LDW     LABCODE          ; 035A 8211  the label is the text's, past the jump
         SUB     ONE              ; 035B B1F5
         STW     LABCODE          ; 035C 7211
         JSX     ISPREP           ; 035D 2519
J035E    JMP     STDONE           ; 035E 10E0
FMTJUMP  LDX     WORK             ; 035F 921B
         LDW     CODE             ; 0360 8208
         STW     *1               ; 0361 7801
         JMP     STDONE           ; 0362 10E0
FMTODD   LDW     WORK2            ; 0363 821C
         JSX     PUTWORD          ; 0364 2779
         JMP     FMTEND           ; 0365 135A
         LDW     OPREAD           ; 0366 8398  DOREAD:
         JMP     RDWR             ; 0367 1369
         LDW     OPWRITE          ; 0368 839D  DOWRITE:
RDWR     STW     RDWROP           ; 0369 736C
         JSX     FIRSTEX          ; 036A 21C3
RDWRPUT  JSX     EMIT             ; 036B 2774
RDWROP   DATA    X'8000'          ; 036C 8000  argument 1 of 036B; LDW 0; written by 0369
         JSX     LEFTPAR          ; 036D 251D
         JSX     INTONE           ; 036E 2528
         JSX     PUTOPND          ; 036F 2794
         JSX     COMMA            ; 0370 2513
J0371    JMP     UNFORM           ; 0371 1389
         JSX     LABREF           ; 0372 274A  the format
         JSX     RIGHTPAR         ; 0373 2522
IOLIST   CLB     X'20'            ; 0374 0720  each item is an expression, in a READ too
         SNE                      ; 0375 0870
         JMP     IOEND            ; 0376 1386  not run
         JSX     EXPR             ; 0377 2550
         STW     IOITEM           ; 0378 7382
         CAX                      ; 0379 0130
         LDW     *0               ; 037A 8800
         SLL     4                ; 037B 0A14
         LDX     OPINT            ; 037C 9399
         SAP                      ; 037D 0810
         LDX     OPREAL           ; 037E 939A
         CXA                      ; 037F 0140
         JSX     PUTWORD          ; 0380 2779
         JSX     EMITOPND         ; 0381 2791
IOITEM   DATA    X'0000'          ; 0382 0000  argument 1 of 0381; written by 0378
IOCOMMA  JSX     COMMA            ; 0383 2513
J0384    JMP     IOEND            ; 0384 1386
         JMP     IOLIST           ; 0385 1374
IOEND    JSX     EMIT             ; 0386 2774
         DATA    X'00A9'          ; 0387 00A9  argument 1 of 0386
         JMP     STDODONE         ; 0388 112C
UNFORM   JSX     RIGHTPAR         ; 0389 2522  no format: one whole array, not a list
         JSX     ISPREP           ; 038A 2519
J038B    JMP     UNFARRAY         ; 038B 1390
J038C    LDX     CODE             ; 038C 9208  the operation without a format is the pair in front
         LDW     *2               ; 038D 8802
         SUB     THREE            ; 038E B1F7
         STW     *2               ; 038F 7802
UNFARRAY JSX     GETNAME          ; 0390 2172
         JSX     FINDNAME         ; 0391 214A
         JMP     ERRNA            ; 0392 122B
         STW     SYMBOL           ; 0393 720D  its size, from its dimensions
         JSX     PUTWORD          ; 0394 2779
         JSX     SIZE             ; 0395 2413
PUTLAST  JSX     PUTWORD          ; 0396 2779
         JMP     STDODONE         ; 0397 112C
OPREAD   DATA    X'009E'          ; 0398 009E  read by 0366
OPINT    DATA    X'00A7'          ; 0399 00A7  read by 037C
OPREAL   DATA    X'00A5'          ; 039A 00A5  read by 037E
         JSX     FIRSTEX          ; 039B 21C3  PRINT f, list: a WRITE on unit 3  --  DOPRINT:
PRINTPUT JSX     EMIT             ; 039C 2774
OPWRITE  DATA    X'00A3'          ; 039D 00A3  argument 1 of 039C; read by 0368
         JSX     EMIT             ; 039E 2774
         DATA    X'0D01'          ; 039F 0D01  the constant 3 every program has  --  argument 1 of 039E
         JSX     LABREF           ; 03A0 274A
         JMP     IOCOMMA          ; 03A1 1383
; LOCAT A(5),X'1800',B,X'1C00': storage at an address, for each name with its dimensions (seen). An address has
; to be above X'C1C', the library's end near enough, and in hexadecimal. The code is then put below it, if it is
; not so far down already, so LOCAT has to come first: with code in front the program is in two pieces with
; nothing to join them, and it runs into a HLT (seen by hand).
DOLOCAT  JSX     DECLARE          ; 03A2 23D5
         JSX     COMMA            ; 03A3 2513
J03A4    JMP     ERRLL            ; 03A4 1239
         LDW     CHAR             ; 03A5 8205
         CLB     X'D8'            ; 03A6 07D8
         SEQ                      ; 03A7 0860
         JMP     ERRLL            ; 03A8 1239
         JSX     HEXCONST         ; 03A9 25A7
         LDW     NUMBER           ; 03AA 8221
         CMW     LOWEST           ; 03AB F3BB  its address
         SGR                      ; 03AC 0880
         JMP     ERRLL            ; 03AD 1239
         LDX     SYMBOL           ; 03AE 920D  so FIRSTEX leaves it alone
         STW     *3               ; 03AF 7803
         SUB     TWO              ; 03B0 B1F6  code from two words below
         LDX     PREPMODE         ; 03B1 920A
         DXS     0                ; 03B2 0500  not under PREP
         CMW     CODE             ; 03B3 F208
         SGR                      ; 03B4 0880
         STW     CODE             ; 03B5 7208
         SGR                      ; 03B6 0880
         STW     CODETOP          ; 03B7 7222
         JSX     COMMA            ; 03B8 2513
J03B9    JMP     STDONE2          ; 03B9 10EF
         JMP     DOLOCAT          ; 03BA 13A2  not run
LOWEST   DATA    X'0C1C'          ; 03BB 0C1C  read by 03AB
; COMMON's names go on a list, linked through the word for their address, and get their storage at the first
; executable statement (COMMONS). There is one COMMON statement to a program (seen).
         SML     2                ; 03BC 0082  DOCOMMON:
         LDW     COMLIST          ; 03BD 8338
         SAM                      ; 03BE 0820
         JMP     ERRCM            ; 03BF 1237
COMNEXT  JSX     DECLARE          ; 03C0 23D5
         LDX     COMLINK          ; 03C1 93CE
         LDW     SYMBOL           ; 03C2 820D  link it to the one before
         STW     *3               ; 03C3 7803
         CAX                      ; 03C4 0130
         LDW     *0               ; 03C5 8800  reached through its address
         ORI     ADDRBIT          ; 03C6 C1FD
         STW     *0               ; 03C7 7800
         CLR                      ; 03C8 0100
         STW     *3               ; 03C9 7803
         STX     COMLINK          ; 03CA 63CE
         JSX     COMMA            ; 03CB 2513
J03CC    JMP     STDONE2          ; 03CC 10EF
         JMP     COMNEXT          ; 03CD 13C0
COMLINK  DATA    X'0B35'          ; 03CE 0B35  written by 00A4 03CA; read by 03C1
COMFIRST DATA    X'0B35'          ; 03CF 0B35  read by 00A3
DODIM    JSX     DECLARE          ; 03D0 23D5
         JSX     COMMA            ; 03D1 2513
J03D2    JMP     STDONE2          ; 03D2 10EF
         JMP     DODIM            ; 03D3 13D0  round again
DECRET   DATA    X'0000'          ; 03D4 0000  written by 03D5; read by 0410
; DECLARE: a name with its dimensions, if any, for DIMENSION, COMMON, LOCAT and SUBROUTINE. An array's entry is
; six words and a variable's three, and this does not look which it has: a DIMENSION of a name that the program
; has used as a variable puts its dimensions into the entry behind, and spoils what is there (seen: a statement
; in front of it, R=4.25, gave .0012). A second DIMENSION of an array replaces the first.
DECLARE  STX     DECRET           ; 03D5 63D4  called by 02DE 03A2 03C0 03D0
         JSX     GETNAME          ; 03D6 2172
         JSX     FINDNAME         ; 03D7 214A
         JMP     DECNEW           ; 03D8 13E0
         STW     SYMBOL           ; 03D9 720D
         CAX                      ; 03DA 0130
         LDW     *0               ; 03DB 8800  a constant or a function
         SLL     7                ; 03DC 0A17
         SAP                      ; 03DD 0810
         JMP     ERRDD            ; 03DE 122F
         JMP     DECDIMS          ; 03DF 13F1
DECNEW   LDX     SYMEND           ; 03E0 9209  made as an array of one, which is what a name in COMMON alone is
         LDW     NAME             ; 03E1 821E
         ORI     ARRTYPE          ; 03E2 C3EF
         STW     *0               ; 03E3 7800
         LDW     D021F            ; 03E4 821F
         STW     *1               ; 03E5 7801
         LDW     D0220            ; 03E6 8220
         STW     *2               ; 03E7 7802
         CLR                      ; 03E8 0100
         STW     *3               ; 03E9 7803
         LDW     ONE              ; 03EA 81F5
         STW     *4               ; 03EB 7804
         STW     *5               ; 03EC 7805
         STX     SYMBOL           ; 03ED 620D
         IXS     6                ; 03EE 0406
ARRTYPE  DATA    X'6000'          ; 03EF 6000  STX 0; read by 03E2
         STX     SYMEND           ; 03F0 6209
DECDIMS  LDW     CHAR             ; 03F1 8205
         CLB     X'A8'            ; 03F2 07A8
         SEQ                      ; 03F3 0860
         JMP     DECDONE          ; 03F4 1410
         LDW     INSUBR           ; 03F5 8303
         SAZ                      ; 03F6 0800
         JMP     ERRMC            ; 03F7 123D
         JSX     NEXTCHAR         ; 03F8 27AA
         JSX     DIGITS           ; 03F9 270A
         LDW     NUMBER           ; 03FA 8221  16384 or over
         SRL     14               ; 03FB 0A0E
         SAZ                      ; 03FC 0800
         JMP     ERRDS            ; 03FD 1235
         LDX     SYMBOL           ; 03FE 920D
         LDW     *0               ; 03FF 8800
         ORI     PARENBIT         ; 0400 C1FC
         STW     *0               ; 0401 7800
         LDW     NUMBER           ; 0402 8221
         STW     *4               ; 0403 7804
         JSX     COMMA            ; 0404 2513
J0405    JMP     DECCLOSE         ; 0405 140E
         JSX     DIGITS           ; 0406 270A
         LDW     NUMBER           ; 0407 8221
         SRL     14               ; 0408 0A0E
         SAZ                      ; 0409 0800
         JMP     ERRDS            ; 040A 1235
         LDX     SYMBOL           ; 040B 920D
         LDW     NUMBER           ; 040C 8221
         STW     *5               ; 040D 7805
DECCLOSE JSX     RIGHTPAR         ; 040E 2522  no third dimension: MR (seen)
         JSX     SIZE             ; 040F 2413  for the check
DECDONE  LDX     DECRET           ; 0410 93D4
         JSX     *0               ; 0411 2800
SIZERET  DATA    X'0000'          ; 0412 0000  written by 0413; read by 0432
SIZE     STX     SIZERET          ; 0413 6412  the words in SYMBOL's storage: its dimensions multiplied, by three for a real  --  called by 01DD 0395 040F 0B22
         LDX     SYMBOL           ; 0414 920D
         LDW     *5               ; 0415 8805
         STW     WORK2            ; 0416 721C
         LDW     *0               ; 0417 8800  three words to a real, one to an integer
         SLL     4                ; 0418 0A14
         SAM                      ; 0419 0820
         JMP     SIZEMUL          ; 041A 141F
         LDW     WORK2            ; 041B 821C
         SLL     1                ; 041C 0A11
         ADD     WORK2            ; 041D A21C
         STW     WORK2            ; 041E 721C
SIZEMUL  LDW     *4               ; 041F 8804  multiply, a bit at a time
         AND     MASK15           ; 0420 E200
         STW     SIZELEFT         ; 0421 720C
         CLR                      ; 0422 0100
         LDX     FIFTEEN          ; 0423 91F9
SIZEBIT  STX     WORK             ; 0424 621B
         LDX     SIZELEFT         ; 0425 920C
         SXE                      ; 0426 0850
         ADD     WORK2            ; 0427 A21C
         SRLD    1                ; 0428 0A21
         STX     SIZELEFT         ; 0429 620C
         LDX     WORK             ; 042A 921B
         DXS     1                ; 042B 0501
         JMP     SIZEBIT          ; 042C 1424
         LDX     SIZELEFT         ; 042D 920C
         SLLD    2                ; 042E 0A32
         SAZ                      ; 042F 0800
         JMP     ERRDS            ; 0430 1235
         SLLD    14               ; 0431 0A3E
         LDX     SIZERET          ; 0432 9412
         JSX     *0               ; 0433 2800
; The operators' routines, gone to from REDUCE through OPTABLE. RIGHT and LEFT have the operands' entries;
; each leaves its result's in RIGHT.
         JSX     BINARY           ; 0434 2440  OPADD:
         DATA    X'0800'          ; 0435 0800  argument 1 of 0434
         DATA    X'0085'          ; 0436 0085  argument 2 of 0434
         JSX     BINARY           ; 0437 2440  OPSUB:
         DATA    X'0802'          ; 0438 0802  argument 1 of 0437
         DATA    X'0087'          ; 0439 0087  argument 2 of 0437
         JSX     BINARY           ; 043A 2440  OPMUL:
         DATA    X'0804'          ; 043B 0804  argument 1 of 043A
         DATA    X'0089'          ; 043C 0089  argument 2 of 043A
         JSX     BINARY           ; 043D 2440  OPDIV:
         DATA    X'0806'          ; 043E 0806  argument 1 of 043D
         DATA    X'008B'          ; 043F 008B  argument 2 of 043D
BINARY   LDW     RIGHTTYP         ; 0440 8213  the integer operation and the real are behind the call  --  called by 0434 0437 043A 043D
         SLL     4                ; 0441 0A14
         CMW     ZERO             ; 0442 F1F4
         LDW     *1               ; 0443 8801
         SLS                      ; 0444 0840
         LDW     *0               ; 0445 8800
         STW     BINOP            ; 0446 7457
         LDW     RIGHTTYP         ; 0447 8213
         ORE     LEFTTYP          ; 0448 D214
         SLL     4                ; 0449 0A14
         SAP                      ; 044A 0810
         JMP     ERRMX            ; 044B 123B  both have to be of one mode; only a store converts
BINPUT   LDW     OPLEFT2          ; 044C 87DA  is the operator below an = ?
         CLB     X'E'             ; 044D 070E
         SNE                      ; 044E 0870
         JMP     TOVAR            ; 044F 1471
BINTEMP  JSX     TEMP             ; 0450 2726
         STW     RESULT           ; 0451 7459
         CAX                      ; 0452 0130
         LDW     *0               ; 0453 8800
         ORI     RESTYPE          ; 0454 C216
         STW     *0               ; 0455 7800
BINEMIT  JSX     EMIT             ; 0456 2774
BINOP    DATA    X'0000'          ; 0457 0000  argument 1 of 0456; written by 0446 047E 04A2; read by 047C
         JSX     EMITOPND         ; 0458 2791
RESULT   DATA    X'0000'          ; 0459 0000  the result, a temporary or the variable; a digit's value, in reading a number  --  argument 1 of 0458; written by 0451 047B 0723; read by 011C 0461 0619 076E
         JSX     EMITOPND         ; 045A 2791
LEFT     DATA    X'0000'          ; 045B 0000  the operand under it  --  argument 1 of 045A; written by 0462 0489 069A 07E1 ...; read by 0494 0506 0683 07DC ...
         JSX     EMITOPND         ; 045C 2791
RIGHT    DATA    X'0000'          ; 045D 0000  the last operand read  --  argument 1 of 045C; written by 04ED 056B 0581 05CD ...; read by 032C 0496 04D5 04DE ...
         LDW     INPLACE          ; 045E 8202
         SAZ                      ; 045F 0800
         JMP     VARDONE          ; 0460 1481
         LDW     RESULT           ; 0461 8459  the result is the operand now
         STW     LEFT             ; 0462 745B
POPOP    LDW     OPNOW            ; 0463 864B  one operand and one operator fewer
         STW     OPLEFT           ; 0464 764C
POPOP2   JSX     POP              ; 0465 27E6
         LDW     OPLEFT           ; 0466 864C
         CLB     2                ; 0467 0702
         SEQ                      ; 0468 0860
         JMP     COMPARE          ; 0469 1675
         LDW     OPNOW            ; 046A 864B  an operand left of a ) or a comma that closed nothing: the end
         CLB     1                ; 046B 0701
         SEQ                      ; 046C 0860
         CLB     X'C'             ; 046D 070C
         SNE                      ; 046E 0870
         JMP     EXPRDONE         ; 046F 165A
         JMP     COMPARE          ; 0470 1675
; I=J+K: when = is all that is left below, and the variable is of the result's mode, the result goes straight
; to the variable and the = is dropped.
TOVAR    LDX     LEFT2            ; 0471 9219
         LDW     *0               ; 0472 8800
         ORE     RIGHTTYP         ; 0473 D213
         SLL     4                ; 0474 0A14
         SAP                      ; 0475 0810
         JMP     BINTEMP          ; 0476 1450
         LDW     OPNOW            ; 0477 864B  and the statement is at its end
         CLB     0                ; 0478 0700
         SEQ                      ; 0479 0860
         JMP     BINTEMP          ; 047A 1450
         STX     RESULT           ; 047B 6459
         LDW     BINOP            ; 047C 8457
         ORI     MINUS0           ; 047D C767
         STW     BINOP            ; 047E 7457
         STX     INPLACE          ; 047F 6202
         JMP     BINEMIT          ; 0480 1456
VARDONE  LDW     OPNOW            ; 0481 864B
         STW     OPLEFT2          ; 0482 77DA
         CLR                      ; 0483 0100
         STW     INPLACE          ; 0484 7202
         STW     ASSIGN           ; 0485 7226
         JSX     POP              ; 0486 27E6
         JMP     POPOP2           ; 0487 1465
         JSX     TEMP             ; 0488 2726  OPNEG:
         STW     LEFT             ; 0489 745B
         CAX                      ; 048A 0130
         LDW     *0               ; 048B 8800
         ORI     RESTYPE          ; 048C C216
         STW     *0               ; 048D 7800
         SLL     4                ; 048E 0A14
         CMW     ZERO             ; 048F F1F4
         LDW     NEGREAL          ; 0490 8499
         SLS                      ; 0491 0840
         LDW     NEGINT           ; 0492 849A
STORE    JSX     PUTWORD          ; 0493 2779  put out the operation in A, the operand under it, then this one
         LDW     LEFT             ; 0494 845B
         JSX     PUTOPND          ; 0495 2794
         LDW     RIGHT            ; 0496 845D
         JSX     PUTOPND          ; 0497 2794
         JMP     POPOP            ; 0498 1463
NEGREAL  DATA    X'0822'          ; 0499 0822  read by 0490
NEGINT   DATA    X'0808'          ; 049A 0808  read by 0492
; A power: unary minus is done before it, -X**2 being (-X)**2, and 2**3**2 is (2**3)**2 (both seen).
         LDW     MIXED            ; 049B 8204  OPPOWER:
         SAZ                      ; 049C 0800
         JMP     POWERMIX         ; 049D 14A4
         LDW     RESTYPE          ; 049E 8216
         LDX     POWERII          ; 049F 94AD
         SAZ                      ; 04A0 0800
         LDX     POWERRR          ; 04A1 94AF
POWERPUT STX     BINOP            ; 04A2 6457
         JMP     BINPUT           ; 04A3 144C
POWERMIX LDW     RIGHTTYP         ; 04A4 8213  a real to an integer; an integer to a real is error NI
         SLL     4                ; 04A5 0A14
         LDX     POWERRI          ; 04A6 94AE
         SAP                      ; 04A7 0810
         JMP     ERRNI            ; 04A8 1233
         LDW     RESTYPE          ; 04A9 8216
         ORE     REALBIT          ; 04AA D1FE
         STW     RESTYPE          ; 04AB 7216
         JMP     POWERPUT         ; 04AC 14A2
POWERII  DATA    X'084A'          ; 04AD 084A  read by 049F
POWERRI  DATA    X'084C'          ; 04AE 084C  read by 04A6
POWERRR  DATA    X'084E'          ; 04AF 084E  read by 04A1
; = is the one operator that converts. X=K is good, and X=I+1.5 is error MX (seen).
         CLR                      ; 04B0 0100  OPSTORE:
         STW     ASSIGN           ; 04B1 7226
         LDW     MIXED            ; 04B2 8204
         SAZ                      ; 04B3 0800
         JMP     STORECVT         ; 04B4 14BC
         LDW     RESTYPE          ; 04B5 8216
         LDX     STOREI           ; 04B6 94C2
         SAZ                      ; 04B7 0800
         LDX     STORER           ; 04B8 94C3
STOREPUT CXA                      ; 04B9 0140  with the bit for a trace
         ORI     MINUS0           ; 04BA C767
         JMP     STORE            ; 04BB 1493
STORECVT LDW     LEFTTYP          ; 04BC 8214
         SLL     4                ; 04BD 0A14
         LDX     STORERI          ; 04BE 94C5
         SAP                      ; 04BF 0810
         LDX     STOREIR          ; 04C0 94C4
         JMP     STOREPUT         ; 04C1 14B9
STOREI   DATA    X'080A'          ; 04C2 080A  read by 04B6
STORER   DATA    X'0814'          ; 04C3 0814  read by 04B8
STOREIR  DATA    X'0810'          ; 04C4 0810  read by 04C0
STORERI  DATA    X'080C'          ; 04C5 080C  read by 04BE
; The ) of a function's arguments. How many there are, and of what mode, is not checked (seen).
FUNCEND  LDW     CHAR             ; 04C6 8205
         CLB     X'BD'            ; 04C7 07BD  a function cannot be assigned to
         SNE                      ; 04C8 0870
         JMP     ERRNA            ; 04C9 122B
         LDW     ONE              ; 04CA 81F5
         STW     COUNT            ; 04CB 7301
         LDW     OPCALLF          ; 04CC 84FD
         JSX     PUTWORD          ; 04CD 2779  places for the operation, the count and the result
         JSX     PUTWORD          ; 04CE 2779
         JSX     PUTWORD          ; 04CF 2779
         STW     WORK2            ; 04D0 721C
FUNCARG  LDW     OPNOW            ; 04D1 864B
         CLB     8                ; 04D2 0708
         SNE                      ; 04D3 0870
         JMP     FUNCOP           ; 04D4 14DC
         LDW     RIGHT            ; 04D5 845D
         JSX     PUTOPND          ; 04D6 2794
         LDW     COUNT            ; 04D7 8301
         ADD     ONE              ; 04D8 A1F5
         STW     COUNT            ; 04D9 7301
         JSX     POP              ; 04DA 27E6
         JMP     FUNCARG          ; 04DB 14D1
FUNCOP   JSX     ISPREP           ; 04DC 2519
         JMP     FUNCRES          ; 04DD 14E9  not run
J04DE    LDX     RIGHT            ; 04DE 945D
         LDW     *3               ; 04DF 8803  a function of the library's is an operation itself, in place of the 0844
         CMW     ZERO             ; 04E0 F1F4
         LDX     WORK2            ; 04E1 921C
         SLS                      ; 04E2 0840
         STW     *3               ; 04E3 7803
         LDW     COUNT            ; 04E4 8301
         STW     *2               ; 04E5 7802
         LDW     RIGHT            ; 04E6 845D
         SGR                      ; 04E7 0880  one that is not is named at the end
         JSX     PUTWORD          ; 04E8 2779
FUNCRES  CLR                      ; 04E9 0100
NEWRES   STW     CMDLINE          ; 04EA 720F  the result is a temporary of the function's type, or for a subscript an address
         JSX     TEMP             ; 04EB 2726
         LDX     RIGHT            ; 04EC 945D
         STW     RIGHT            ; 04ED 745D
         LDW     *0               ; 04EE 8800
         AND     REALBIT          ; 04EF E1FE
         LDX     RIGHT            ; 04F0 945D
         ORI     CMDLINE          ; 04F1 C20F
         ORI     *0               ; 04F2 C800
         STW     *0               ; 04F3 7800
         JSX     ISPREP           ; 04F4 2519
J04F5    JMP     PARENEND         ; 04F5 14F9
J04F6    LDW     RIGHT            ; 04F6 845D  its place in the code
         LDX     WORK2            ; 04F7 921C
         STW     *1               ; 04F8 7801
PARENEND LDW     OPNOW            ; 04F9 864B  back to the parenthesis outside this one, if it is inside one
         LLB     0                ; 04FA 0600
         STW     INPAR            ; 04FB 764D
         JMP     OPERATOR         ; 04FC 1625
OPCALLF  DATA    X'0844'          ; 04FD 0844  read by 04CC
; The ) of an array's subscripts, which may be any expressions (seen). They are not held to the dimensions.
SUBSEND  LDW     OPLEFT           ; 04FE 864C
         CLB     X'C'             ; 04FF 070C
         SNE                      ; 0500 0870
         JMP     SUBSTWO          ; 0501 150D
         JSX     EMIT             ; 0502 2774
         DATA    X'083C'          ; 0503 083C  argument 1 of 0502
SUBSPUT  LDW     RIGHT            ; 0504 845D
         JSX     PUTOPND          ; 0505 2794
         LDW     LEFT             ; 0506 845B
         JSX     PUTWORD          ; 0507 2779
         JSX     POP              ; 0508 27E6
         JSX     PUTWORD          ; 0509 2779
         STW     WORK2            ; 050A 721C
         LDW     ADDRBIT          ; 050B 81FD
         JMP     NEWRES           ; 050C 14EA
SUBSTWO  JSX     EMIT             ; 050D 2774
         DATA    X'083E'          ; 050E 083E  argument 1 of 050D
         LDW     RIGHT            ; 050F 845D
         JSX     PUTOPND          ; 0510 2794
         JSX     POP              ; 0511 27E6
         JMP     SUBSPUT          ; 0512 1504
COMMA    LDW     CHAR             ; 0513 8205  back to the call if the character is no comma, past it if it is, with the next one in hand  --  called by 0286 028A 02EB 0370 0383 03A3 03B8 03CB 03D1 0404
         CLB     X'AC'            ; 0514 07AC
         SNE                      ; 0515 0870
         IXS     1                ; 0516 0401
         JMP     *0               ; 0517 1800
         JMP     NEXTCHAR         ; 0518 17AA
ISPREP   LDW     PREPMODE         ; 0519 820A  back to the call under PREP, past it if not  --  called by 013F 01C7 02EF 0333 035D 038A 04DC 04F4 092F 097D 098F
         SAM                      ; 051A 0820
         JMP     *1               ; 051B 1801
         JMP     *0               ; 051C 1800
LEFTPAR  LDW     CHAR             ; 051D 8205  a ( has to be here  --  called by 0269 034D 036D
         CLB     X'A8'            ; 051E 07A8
         SEQ                      ; 051F 0860
         JMP     ERRML            ; 0520 1231
         JMP     NEXTCHAR         ; 0521 17AA
RIGHTPAR LDW     CHAR             ; 0522 8205  a ) has to be here  --  called by 025E 02EE 0373 0389 040E
         CLB     X'A9'            ; 0523 07A9
         SEQ                      ; 0524 0860
         JMP     ERRMR            ; 0525 1229
         JMP     NEXTCHAR         ; 0526 17AA
INTRET   DATA    X'0000'          ; 0527 0000  written by 0528 0536; read by 0532
INTONE   STX     INTRET           ; 0528 6527  one integer operand, not an expression  --  called by 0265 036E 0951
         LDW     INTGOTA          ; 0529 8534
         STW     ONEHOME          ; 052A 7535
         JMP     READONE          ; 052B 1560
INTGOT   LDX     RIGHT            ; 052C 945D
INTCHECK LDW     *0               ; 052D 8800
         SLL     4                ; 052E 0A14
         SAP                      ; 052F 0810
         JMP     ERRNI            ; 0530 1233
         CXA                      ; 0531 0140
         LDX     INTRET           ; 0532 9527
         JSX     *0               ; 0533 2800
INTGOTA  DATA    X'052C'          ; 0534 052C  read by 0529
ONEHOME  DATA    X'0000'          ; 0535 0000  where READONE's operand goes back to, or 0  --  written by 0107 052A 0552; read by 0625
INTEXP   STX     INTRET           ; 0536 6527  an integer expression  --  called by 0284 0288 028C
         JSX     EXPR             ; 0537 2550
         CAX                      ; 0538 0130
         JMP     INTCHECK         ; 0539 152D
; An operator is its routine's number in OPTABLE over its priority. The low byte orders them: end, ), the
; expression's own beginning (2), (, function (, array (, comma, =, + and -, * and /, **, unary minus.
PLUS     DATA    X'051A'          ; 053A 051A  read by 062A
MINUS    DATA    X'061A'          ; 053B 061A  read by 062E
TIMES    DATA    X'031C'          ; 053C 031C  read by 066E
OVER     DATA    X'041C'          ; 053D 041C  read by 0635
ATEND    DATA    X'0000'          ; 053E 0000  read by 0665
CLOSE    DATA    X'0001'          ; 053F 0001  read by 063F
COMMAOP  DATA    X'000C'          ; 0540 000C  read by 0660
FUNCPAR  DATA    X'0008'          ; 0541 0008  read by 0597
PAREN    DATA    X'0006'          ; 0542 0006  read by 055D
NEGATE   DATA    X'0120'          ; 0543 0120  read by 064E
ARRPAR   DATA    X'000A'          ; 0544 000A  read by 0578
EQUALS   DATA    X'070E'          ; 0545 070E  read by 0657
POWER    DATA    X'021E'          ; 0546 021E  read by 0672
         DATA    X'0649'          ; 0547 0649  no routine: OP  --  OPTABLE:
         DATA    X'0488'          ; 0548 0488  unary minus
         DATA    X'049B'          ; 0549 049B  **
         DATA    X'043A'          ; 054A 043A  *
         DATA    X'043D'          ; 054B 043D  /
         DATA    X'0434'          ; 054C 0434  +
         DATA    X'0437'          ; 054D 0437  -
         DATA    X'04B0'          ; 054E 04B0  =
EXPRHOME DATA    X'0000'          ; 054F 0000  written by 0113 0550; read by 065E
; EXPR reads an expression and puts out its code, and comes back with its operand in A. OPERAND takes one, and
; OPERATOR what follows it. An operator of higher priority than the one waiting (OPLEFT) goes on the stack
; over it; otherwise REDUCE compiles the one waiting and looks again. The stack's top is in RIGHT and OPNOW,
; LEFT and OPLEFT, LEFT2 and OPLEFT2; the rest is at 0800.
EXPR     STX     EXPRHOME         ; 0550 654F  called by 026A 0319 0377 0537
         CLR                      ; 0551 0100
         STW     ONEHOME          ; 0552 7535
         LLB     2                ; 0553 0602  the expression's beginning
         STW     OPLEFT           ; 0554 764C
OPERAND  LDW     CHAR             ; 0555 8205
         CLB     X'AD'            ; 0556 07AD
         SNE                      ; 0557 0870
         JMP     UNARYMIN         ; 0558 164E
         CLB     X'AB'            ; 0559 07AB  a unary + is dropped
         SNE                      ; 055A 0870
         JMP     SKIPCHAR         ; 055B 159D
OPNDPAR  CLB     X'A8'            ; 055C 07A8
         LDW     PAREN            ; 055D 8542
         SNE                      ; 055E 0870
         JMP     PUSHOP           ; 055F 164F
READONE  JSX     ISDIGIT          ; 0560 271B
J0561    JMP     CONSTANT         ; 0561 15BD
J0562    CLB     X'AE'            ; 0562 07AE
         SNE                      ; 0563 0870
         JMP     CONSTANT         ; 0564 15BD
         CLB     X'D8'            ; 0565 07D8  X, and it may be X'
         SNE                      ; 0566 0870
         JMP     ISHEX            ; 0567 159F
VARIABLE JSX     GETNAME          ; 0568 2172  as it comes here for a statement's first name, GETNAME may not come back
         JSX     FINDNAME         ; 0569 214A
         JMP     NEWVAR           ; 056A 1580
         STW     RIGHT            ; 056B 745D
         LDW     CHAR             ; 056C 8205
         CLB     X'A8'            ; 056D 07A8
         SEQ                      ; 056E 0860
         JMP     VARPLAIN         ; 056F 157A
         LDX     RIGHT            ; 0570 945D  a ( behind it: does it take one?
         LDW     *0               ; 0571 8800
         SLC     6                ; 0572 0A56
         SAM                      ; 0573 0820
         JMP     ERROP            ; 0574 1649
         SLL     1                ; 0575 0A11  an array, or a function
         SAP                      ; 0576 0810
         JMP     FUNCPUSH         ; 0577 1597
         LDW     ARRPAR           ; 0578 8544
         JMP     PARPUSH          ; 0579 1598
VARPLAIN LDX     RIGHT            ; 057A 945D
         LDW     *0               ; 057B 8800  an array or a function without its ( : so an array cannot be an argument, but its first element can (seen)
         SLL     6                ; 057C 0A16
         SAP                      ; 057D 0810
         JMP     ERRML            ; 057E 1231
         JMP     OPERATOR         ; 057F 1625
NEWVAR   LDX     SYMEND           ; 0580 9209  not seen before: a variable, or with a ( a function
         STX     RIGHT            ; 0581 645D
         LDW     D021F            ; 0582 821F
         STW     *1               ; 0583 7801
         LDW     D0220            ; 0584 8220
         STW     *2               ; 0585 7802
         LDW     MINUS0           ; 0586 8767
         STW     *3               ; 0587 7803
         IXS     3                ; 0588 0403
REALLET  DATA    X'0800'          ; 0589 0800  read by 0182
         LDW     CHAR             ; 058A 8205
         CLB     X'A8'            ; 058B 07A8
         LLB     X'43'            ; 058C 0643
         SNE                      ; 058D 0870
         IXS     1                ; 058E 0401
         LLB     X'30'            ; 058F 0630
         STX     SYMEND           ; 0590 6209
         SLL     8                ; 0591 0A18
         ORI     NAME             ; 0592 C21E
         LDX     RIGHT            ; 0593 945D
         STW     *0               ; 0594 7800
         SEQ                      ; 0595 0860
         JMP     OPERATOR         ; 0596 1625
FUNCPUSH LDW     FUNCPAR          ; 0597 8541
PARPUSH  ORI     INPAR            ; 0598 C64D  the parenthesis outside goes in the top byte, to be put back at the )
         STW     OPNOW            ; 0599 764B
         SLL     8                ; 059A 0A18
         STW     INPAR            ; 059B 764D
PUSHNEXT JSX     PUSH             ; 059C 27D3
SKIPCHAR JSX     NEXTCHAR         ; 059D 27AA
         JMP     OPERAND          ; 059E 1555
ISHEX    LDX     CARDPTR          ; 059F 97B8
         LDB     *0               ; 05A0 5800
         CLB     X'A7'            ; 05A1 07A7
         SEQ                      ; 05A2 0860
         JMP     VARIABLE         ; 05A3 1568
         JSX     HEXCONST         ; 05A4 25A7
         JMP     INTCONST         ; 05A5 15C5
HEXRET   DATA    X'0000'          ; 05A6 0000  written by 05A7; read by 05BB
HEXCONST STX     HEXRET           ; 05A7 65A6  X'hex', into NUMBER; what is no digit is taken for a letter, and the last four count  --  called by 03A9 05A4
         CLR                      ; 05A8 0100
         STW     NUMBER           ; 05A9 7221
         JSX     NEXTCHAR         ; 05AA 27AA
HEXDIGIT JSX     NEXTCHAR         ; 05AB 27AA
         CLB     X'20'            ; 05AC 0720
         SNE                      ; 05AD 0870
         JMP     ERRCN            ; 05AE 122D
         CLB     X'A7'            ; 05AF 07A7
         SNE                      ; 05B0 0870
         JMP     HEXEND           ; 05B1 15BA
         CLB     X'B9'            ; 05B2 07B9
         SLE                      ; 05B3 0890
         SUB     SEVEN            ; 05B4 B1F8
         SRLD    4                ; 05B5 0A24
         LDW     NUMBER           ; 05B6 8221
         SLLD    4                ; 05B7 0A34
         STW     NUMBER           ; 05B8 7221
         JMP     HEXDIGIT         ; 05B9 15AB
HEXEND   JSX     NEXTCHAR         ; 05BA 27AA
         LDX     HEXRET           ; 05BB 95A6
         JSX     *0               ; 05BC 2800
; A number is read into 45 bits, three words of 15, and NAME's first word counts what runs over. Without a point
; it is an integer, up to 32767, and E is no part of it: 1E3 is error OP (seen). With one it is a real: the
; decimal exponent, less the digits after the point, is worked off by tens, and the fraction shifted up.
CONSTANT JSX     DIGITS           ; 05BD 270A
         CLB     X'AE'            ; 05BE 07AE
         SNE                      ; 05BF 0870
         JMP     REALNUM          ; 05C0 15D5
         LDW     D021F            ; 05C1 821F
         ORI     D0220            ; 05C2 C220
         SAZ                      ; 05C3 0800
         JMP     ERRCN            ; 05C4 122D
INTCONST LDW     NUMBER           ; 05C5 8221
         STW     D021F            ; 05C6 721F
         LDW     INTTYPE          ; 05C7 85D3
         STW     NAME             ; 05C8 721E
         JSX     FINDNUM          ; 05C9 214B  a constant is in the table once
         JMP     NEWINT           ; 05CA 15CC
         JMP     HAVECON          ; 05CB 15FE
NEWINT   LDX     SYMEND           ; 05CC 9209
         STX     RIGHT            ; 05CD 645D
         LDW     NAME             ; 05CE 821E
         STW     *0               ; 05CF 7800
         LDW     D021F            ; 05D0 821F
         STW     *1               ; 05D1 7801
         IXS     2                ; 05D2 0402
INTTYPE  DATA    X'2101'          ; 05D3 2101  JSX X'101'; read by 05C7 0798
         JMP     ENDCON           ; 05D4 160A
REALNUM  CLR                      ; 05D5 0100
         STW     WORK             ; 05D6 721B
         STW     WORK2            ; 05D7 721C
         JSX     NEXTCHAR         ; 05D8 27AA
         JSX     MOREDIGS         ; 05D9 2710  the fraction's digits, counted
         LDW     CHAR             ; 05DA 8205
         CLB     X'C5'            ; 05DB 07C5  E, a sign, the exponent
         SEQ                      ; 05DC 0860
         JMP     J05EC            ; 05DD 15EC
         JSX     NEXTCHAR         ; 05DE 27AA
         LDW     CHAR             ; 05DF 8205
         CLB     X'AD'            ; 05E0 07AD
         SNE                      ; 05E1 0870
         JMP     REALSIGN         ; 05E2 15E5
         CLB     X'AB'            ; 05E3 07AB
         CLR                      ; 05E4 0100
REALSIGN STW     EXPSIGN          ; 05E5 721D
         SNE                      ; 05E6 0870
         JSX     NEXTCHAR         ; 05E7 27AA
REALEXPT JSX     ISDIGIT          ; 05E8 271B
J05E9    JMP     EXPDIG           ; 05E9 1619
REALSCAL LDW     EXPSIGN          ; 05EA 821D
         SLA     9                ; 05EB 0919
J05EC    LDW     WORK             ; 05EC 821B
         SNO                      ; 05ED 08A0
         CMP                      ; 05EE 0110
         SUB     WORK2            ; 05EF B21C
REALTEN  SAZ                      ; 05F0 0800
         JMP     TENMORE          ; 05F1 160C
         JSX     SHIFTUP          ; 05F2 26EA
         LDW     REALEXP          ; 05F3 81FB
         ADD     NAME             ; 05F4 A21E
         STW     NAME             ; 05F5 721E
         LLB     0                ; 05F6 0600  past 8 bits
         SAZ                      ; 05F7 0800
         JMP     ERRCN            ; 05F8 122D
         LDW     NAME             ; 05F9 821E
         ORI     REALTYPE         ; 05FA C609
         STW     NAME             ; 05FB 721E
         JSX     FINDNAME         ; 05FC 214A
         JMP     NEWREAL          ; 05FD 1600
HAVECON  STW     RIGHT            ; 05FE 745D
         JMP     OPERATOR         ; 05FF 1625
NEWREAL  LDX     SYMEND           ; 0600 9209
         STX     RIGHT            ; 0601 645D
         LDW     NAME             ; 0602 821E
         STW     *0               ; 0603 7800
         LDW     D021F            ; 0604 821F
         STW     *1               ; 0605 7801
         LDW     D0220            ; 0606 8220
         STW     *2               ; 0607 7802
         IXS     3                ; 0608 0403
REALTYPE DATA    X'3900'          ; 0609 3900  STB *X'100'; read by 05FA
ENDCON   STX     SYMEND           ; 060A 6209
         JMP     OPERATOR         ; 060B 1625
TENMORE  STW     WORK2            ; 060C 721C  times ten
         SAP                      ; 060D 0810
         JMP     TENLESS          ; 060E 1614
         CLR                      ; 060F 0100
         JSX     TIMESTEN         ; 0610 26AA
         LDW     WORK2            ; 0611 821C
         SUB     ONE              ; 0612 B1F5
         JMP     REALTEN          ; 0613 15F0
TENLESS  JSX     SHIFTUP          ; 0614 26EA  over ten
         JSX     OVERTEN          ; 0615 26DA
         LDW     WORK2            ; 0616 821C
         ADD     ONE              ; 0617 A1F5
         JMP     REALTEN          ; 0618 15F0
EXPDIG   LDW     RESULT           ; 0619 8459
         SRLD    1                ; 061A 0A21
         ADD     WORK             ; 061B A21B
         SRLD    2                ; 061C 0A22
         ADD     WORK             ; 061D A21B
         SRLD    13               ; 061E 0A2D
         STX     WORK             ; 061F 621B
         DXS     0                ; 0620 0500
         SAZ                      ; 0621 0800
         JMP     ERRCN            ; 0622 122D
         JSX     NEXTCHAR         ; 0623 27AA
         JMP     REALEXPT         ; 0624 15E8
OPERATOR LDW     ONEHOME          ; 0625 8535
         CAX                      ; 0626 0130
         SAZ                      ; 0627 0800
         JMP     *0               ; 0628 1800
         LDW     CHAR             ; 0629 8205
         LDX     PLUS             ; 062A 953A
         CLB     X'AB'            ; 062B 07AB
         SNE                      ; 062C 0870
         JMP     COMPNEXT         ; 062D 1673
         LDX     MINUS            ; 062E 953B
         CLB     X'AD'            ; 062F 07AD
         SNE                      ; 0630 0870
         JMP     COMPNEXT         ; 0631 1673
         CLB     X'AA'            ; 0632 07AA
         SNE                      ; 0633 0870
         JMP     ISTIMES          ; 0634 166B
         LDX     OVER             ; 0635 953D
         CLB     X'AF'            ; 0636 07AF
         SNE                      ; 0637 0870
         JMP     COMPNEXT         ; 0638 1673
         CLB     X'20'            ; 0639 0720
         SNE                      ; 063A 0870
         JMP     ISEND            ; 063B 1665
         CLB     X'BD'            ; 063C 07BD  = goes on the stack whatever waits there, so that A=B=C stores in B first
         SNE                      ; 063D 0870
         JMP     ISEQUAL          ; 063E 1657
         LDX     CLOSE            ; 063F 953F
         CLB     X'A9'            ; 0640 07A9
         SNE                      ; 0641 0870
         JMP     COMPNEXT         ; 0642 1673
         CLB     X'AC'            ; 0643 07AC
         SNE                      ; 0644 0870
         JMP     ISCOMMA          ; 0645 1660
         CLB     X'DE'            ; 0646 07DE  an up arrow (now ^) is ** (seen)
         SNE                      ; 0647 0870
         JMP     ISPOWER          ; 0648 1672
ERROP    JSX     ERROR            ; 0649 2241
         DATA    X'CFD0'          ; 064A CFD0  argument 1 of 0649; 'OP'
OPNOW    DATA    X'0000'          ; 064B 0000  written by 0599 064F 0658 0666 ...; read by 0328 0463 046A 0477 ...
OPLEFT   DATA    X'0000'          ; 064C 0000  written by 0115 0464 0554 07E3 ...; read by 0466 04FE 0676 068C ...
INPAR    DATA    X'0000'          ; 064D 0000  what the innermost ( is: a function's, an array's or neither  --  written by 0109 04FB 059B; read by 0598 0661 0667 06A0
UNARYMIN LDW     NEGATE           ; 064E 8543
PUSHOP   STW     OPNOW            ; 064F 764B
         JMP     PUSHNEXT         ; 0650 159C
PUSHBIN  JSX     PUSH             ; 0651 27D3
         CLB     X'C'             ; 0652 070C
         SNE                      ; 0653 0870
         JMP     OPERAND          ; 0654 1555
         LDW     CHAR             ; 0655 8205
         JMP     OPNDPAR          ; 0656 155C
ISEQUAL  LDW     EQUALS           ; 0657 8545
         STW     OPNOW            ; 0658 764B
         JMP     PUSHNEXT         ; 0659 159C
EXPRDONE LDW     ASSIGN           ; 065A 8226  = has been seen and no store made
         SAZ                      ; 065B 0800
         JMP     ERRTR            ; 065C 123F  not run
         LDW     RIGHT            ; 065D 845D
         LDX     EXPRHOME         ; 065E 954F
         JSX     *0               ; 065F 2800
ISCOMMA  LDX     COMMAOP          ; 0660 9540  between arguments or subscripts; anywhere else it ends the expression
         LDW     INPAR            ; 0661 864D
         ORI     INCALL           ; 0662 C346
         SAZ                      ; 0663 0800
         JMP     COMPNEXT         ; 0664 1673
ISEND    LDW     ATEND            ; 0665 853E
         STW     OPNOW            ; 0666 764B  a function's ( or an array's still open is MR; a plain one finds no routine in REDUCE, and is OP (seen)
         LDW     INPAR            ; 0667 864D
         SAZ                      ; 0668 0800
         JMP     ERRMR            ; 0669 1229
         JMP     REDUCE           ; 066A 1680
ISTIMES  LDX     CARDPTR          ; 066B 97B8  or **
         LDB     *0               ; 066C 5800
         CLB     X'AA'            ; 066D 07AA
         LDX     TIMES            ; 066E 953C
         SEQ                      ; 066F 0860
         JMP     COMPNEXT         ; 0670 1673
         JSX     NEXTCHAR         ; 0671 27AA
ISPOWER  LDX     POWER            ; 0672 9546
COMPNEXT STX     OPNOW            ; 0673 664B
         JSX     NEXTCHAR         ; 0674 27AA
COMPARE  LDW     OPNOW            ; 0675 864B  the operator's priority against the one waiting
         CMB     OPLEFT+1         ; 0676 4499
         SLE                      ; 0677 0890
         JMP     PUSHBIN          ; 0678 1651
         SNE                      ; 0679 0870  a comma waits behind a comma
         CLB     X'C'             ; 067A 070C
         SNE                      ; 067B 0870
         JMP     PUSHBIN          ; 067C 1651  not run
         CLB     1                ; 067D 0701
         SNE                      ; 067E 0870
         JMP     ISCLOSE          ; 067F 1695
REDUCE   LDX     RIGHT            ; 0680 945D
         LDW     *0               ; 0681 8800
         STW     RIGHTTYP         ; 0682 7213
         LDX     LEFT             ; 0683 945B
         LDW     *0               ; 0684 8800
         STW     LEFTTYP          ; 0685 7214
         ORE     RIGHTTYP         ; 0686 D213
         AND     REALBIT          ; 0687 E1FE
         STW     MIXED            ; 0688 7204
         LDW     RIGHTTYP         ; 0689 8213
         AND     REALBIT          ; 068A E1FE
         STW     RESTYPE          ; 068B 7216
         LDW     OPLEFT           ; 068C 864C
         CLB     2                ; 068D 0702
         SNE                      ; 068E 0870
         JMP     EXPRDONE         ; 068F 165A
         SRL     8                ; 0690 0A08
         CAX                      ; 0691 0130
         SLM                      ; 0692 0040  to its routine
         LDX     *X'547'          ; 0693 9D47
         JSX     *0               ; 0694 2800
; A ) with a ( waiting drops the pair. With none it ends the expression, which is how an IF's is found, and why
; X=Y) is no error (seen).
ISCLOSE  LDW     OPLEFT           ; 0695 864C
         CLB     6                ; 0696 0706
         SEQ                      ; 0697 0860
         JMP     CLOSEIT          ; 0698 169D
         LDW     RIGHT            ; 0699 845D
         STW     LEFT             ; 069A 745B
         JSX     POP              ; 069B 27E6
         JMP     OPERATOR         ; 069C 1625
CLOSEIT  CLB     X'C'             ; 069D 070C
         SLE                      ; 069E 0890
         JMP     REDUCE           ; 069F 1680
         LDW     INPAR            ; 06A0 864D
         SAZ                      ; 06A1 0800
         JMP     CLOSESUB         ; 06A2 16A4
         JMP     EXPRDONE         ; 06A3 165A
CLOSESUB SRL     8                ; 06A4 0A08
         CLB     X'A'             ; 06A5 070A
         SNE                      ; 06A6 0870
         JMP     SUBSEND          ; 06A7 14FE
         JMP     FUNCEND          ; 06A8 14C6
NUMRET   DATA    X'0000'          ; 06A9 0000  written by 06AA 06DA 06EA; read by 06C5
TIMESTEN STX     NUMRET           ; 06AA 66A9  NAME, a fraction of three words, times ten and the digit in RESULT added  --  called by 0610 0715
         SRLD    1                ; 06AB 0A21
         ADD     NUMBER           ; 06AC A221
         SRLD    2                ; 06AD 0A22
         ADD     NUMBER           ; 06AE A221
         SRLD    12               ; 06AF 0A2C
         SLL     1                ; 06B0 0A11
         SRLD    1                ; 06B1 0A21
         STX     NUMBER           ; 06B2 6221
         SRLD    1                ; 06B3 0A21
         ADD     D0220            ; 06B4 A220
         SRLD    2                ; 06B5 0A22
         ADD     D0220            ; 06B6 A220
         SRLD    12               ; 06B7 0A2C
         SLL     1                ; 06B8 0A11
         SRLD    1                ; 06B9 0A21
         STX     D0220            ; 06BA 6220
         SRLD    1                ; 06BB 0A21
         ADD     D021F            ; 06BC A21F
         SRLD    2                ; 06BD 0A22
         ADD     D021F            ; 06BE A21F
         SRLD    12               ; 06BF 0A2C
TIMESFIT SLL     1                ; 06C0 0A11
         SRLD    1                ; 06C1 0A21
         STX     D021F            ; 06C2 621F
         SAZ                      ; 06C3 0800
         JMP     TIMESOVR         ; 06C4 16C7
NUMBACK  LDX     NUMRET           ; 06C5 96A9
         JSX     *0               ; 06C6 2800
TIMESOVR STW     CARRY            ; 06C7 7206  over 45 bits: a place right, and one in the exponent
         LDW     NAME             ; 06C8 821E
         ADD     ONE              ; 06C9 A1F5
         STW     NAME             ; 06CA 721E
         LDW     NUMBER           ; 06CB 8221
         SLL     1                ; 06CC 0A11
         LDX     D0220            ; 06CD 9220
         SRCD    1                ; 06CE 0A61
         SRL     1                ; 06CF 0A01
         STW     NUMBER           ; 06D0 7221
         SRCD    14               ; 06D1 0A6E
         LDX     D021F            ; 06D2 921F
         SRCD    1                ; 06D3 0A61
         SRL     1                ; 06D4 0A01
         STW     D0220            ; 06D5 7220
         SLLD    2                ; 06D6 0A32
         LDW     CARRY            ; 06D7 8206
         SRLD    1                ; 06D8 0A21
         JMP     TIMESFIT         ; 06D9 16C0
OVERTEN  STX     NUMRET           ; 06DA 66A9  over ten  --  called by 0615
         CLR                      ; 06DB 0100
         SML     2                ; 06DC 0082
         STW     REMAIN           ; 06DD 710D
         LDW     D021F            ; 06DE 821F
         JSX     DIVTEN           ; 06DF 26E8
         STW     D021F            ; 06E0 721F
         LDW     D0220            ; 06E1 8220
         JSX     DIVTEN           ; 06E2 26E8
         STW     D0220            ; 06E3 7220
         LDW     NUMBER           ; 06E4 8221
         JSX     DIVTEN           ; 06E5 26E8
         STW     NUMBER           ; 06E6 7221
         JMP     NUMBACK          ; 06E7 16C5
DIVTEN   SML     2                ; 06E8 0082  called by 06DF 06E2 06E5
         JMP     DIVIDE           ; 06E9 10E2
SHIFTUP  STX     NUMRET           ; 06EA 66A9  up till the first bit is a one  --  called by 05F2 0614
         LDW     D021F            ; 06EB 821F
         ORI     D0220            ; 06EC C220
         ORI     NUMBER           ; 06ED C221
         SAZ                      ; 06EE 0800
         JMP     SHIFTMOR         ; 06EF 16F3
         SUB     REALEXP          ; 06F0 B1FB  0.0
         STW     NAME             ; 06F1 721E
         JMP     NUMBACK          ; 06F2 16C5
SHIFTMOR LDW     D021F            ; 06F3 821F
SHIFTONE SLA     1                ; 06F4 0911
         SNO                      ; 06F5 08A0
         JMP     NUMBACK          ; 06F6 16C5
         LDW     NAME             ; 06F7 821E
         SUB     ONE              ; 06F8 B1F5
         STW     NAME             ; 06F9 721E
         LDX     NUMBER           ; 06FA 9221
         SLLD    2                ; 06FB 0A32
         SLL     1                ; 06FC 0A11
         SRLD    1                ; 06FD 0A21
         STX     NUMBER           ; 06FE 6221
         SRLD    1                ; 06FF 0A21
         LDW     D0220            ; 0700 8220
         SRLD    14               ; 0701 0A2E
         SLL     1                ; 0702 0A11
         SRLD    1                ; 0703 0A21
         STX     D0220            ; 0704 6220
         SRLD    1                ; 0705 0A21
         LDW     D021F            ; 0706 821F
         SLLD    1                ; 0707 0A31
         STW     D021F            ; 0708 721F
         JMP     SHIFTONE         ; 0709 16F4
DIGITS   CLR                      ; 070A 0100  clear NAME and read digits into it  --  called by 03F9 0406 05BD
         STW     NAME             ; 070B 721E
         STW     D021F            ; 070C 721F
         STW     D0220            ; 070D 7220
         STW     NUMBER           ; 070E 7221
         STW     WORK2            ; 070F 721C
MOREDIGS STX     DIGRET           ; 0710 621A  called by 05D9
DIGNEXT  JSX     ISDIGIT          ; 0711 271B
J0712    JMP     DIGADD           ; 0712 1715
DIGEND   LDX     DIGRET           ; 0713 921A
         JSX     *0               ; 0714 2800
DIGADD   JSX     TIMESTEN         ; 0715 26AA
         LDW     WORK2            ; 0716 821C
         ADD     ONE              ; 0717 A1F5
         STW     WORK2            ; 0718 721C
         JSX     NEXTCHAR         ; 0719 27AA
         JMP     DIGNEXT          ; 071A 1711
ISDIGIT  LDW     CHAR             ; 071B 8205  back to the call with a digit, its value in RESULT; past it with something else  --  called by 0110 01A5 0560 05E8 0711 0751
         CLB     X'AF'            ; 071C 07AF
         SGR                      ; 071D 0880
         JMP     *1               ; 071E 1801
         CLB     X'B9'            ; 071F 07B9
         SLE                      ; 0720 0890
         JMP     *1               ; 0721 1801
         AND     FIFTEEN          ; 0722 E1F9
         STW     RESULT           ; 0723 7459
         JMP     *0               ; 0724 1800
TEMPRET  DATA    X'0000'          ; 0725 0000  written by 0726; read by 0738
; TEMP: a temporary, 30AE and a number. They are used over again: a statement counts its own from 1. A DO's have to
; last as long as it does and are counted apart, but also from 1, so the two have the same entries: in
; DO 10 I=1,K*2 the limit is lost to the first temporary the statements inside use (seen, a loop of 4 run 15 times).
TEMP     STX     TEMPRET          ; 0726 6725  called by 0450 0488 04EB
         LDW     INDO             ; 0727 82A5
         SAZ                      ; 0728 0800
         JMP     TEMPDO           ; 0729 1745
         LDW     TEMPS            ; 072A 8215
         ADD     ONE              ; 072B A1F5
         STW     TEMPS            ; 072C 7215
TEMPFIND STW     D021F            ; 072D 721F
         LDW     TEMPTYPE         ; 072E 8749
         STW     NAME             ; 072F 721E
         JSX     FINDNUM          ; 0730 214B
         JMP     TEMPNEW          ; 0731 173A
         STW     TEMPAT           ; 0732 7742
TEMPINT  LDX     TEMPAT           ; 0733 9742  an integer until the operation says
         SLLD    1                ; 0734 0A31
         LLB     X'30'            ; 0735 0630
         STB     *0               ; 0736 3800
         LDW     TEMPAT           ; 0737 8742
         LDX     TEMPRET          ; 0738 9725
         JSX     *0               ; 0739 2800
TEMPNEW  LDX     SYMEND           ; 073A 9209
         STX     TEMPAT           ; 073B 6742
         LDW     NAME             ; 073C 821E
         STW     *0               ; 073D 7800
         LDW     D021F            ; 073E 821F
         STW     *1               ; 073F 7801
         STW     *2               ; 0740 7802
         IXS     3                ; 0741 0403
TEMPAT   DATA    X'0000'          ; 0742 0000  written by 0732 073B; read by 0733 0737
         STX     SYMEND           ; 0743 6209
         JMP     TEMPINT          ; 0744 1733
TEMPDO   LDW     DOTEMPS          ; 0745 82A6
         ADD     ONE              ; 0746 A1F5
         STW     DOTEMPS          ; 0747 72A6
         JMP     TEMPFIND         ; 0748 172D
TEMPTYPE DATA    X'30AE'          ; 0749 30AE  STB X'AE'; read by 072E
LABREF   STX     PUTRET           ; 074A 6778  read a label and put out its entry's address  --  called by 0256 0275 0277 0279 0372 03A0
         JSX     GETLAB           ; 074B 274E
         JMP     PUTCODE          ; 074C 177A
LABRET   DATA    X'0000'          ; 074D 0000  written by 074E; read by 075C
GETLAB   STX     LABRET           ; 074E 674D  read a label: its entry in A, made if it is new  --  called by 027F 074B
         CLR                      ; 074F 0100
         STW     WORK2            ; 0750 721C
GETLDIG  JSX     ISDIGIT          ; 0751 271B
J0752    JMP     GETLADD          ; 0752 176A
J0753    LDW     WORK2            ; 0753 821C
         SAZ                      ; 0754 0800
         JMP     GETLFIND         ; 0755 1757
         JMP     BADLABEL         ; 0756 1120
GETLFIND STW     D021F            ; 0757 721F
         LDW     LABTYPE          ; 0758 8124
         STW     NAME             ; 0759 721E
         JSX     FINDNUM          ; 075A 214B
         JMP     GETLNEW          ; 075B 175E
GETLBACK LDX     LABRET           ; 075C 974D
         JSX     *0               ; 075D 2800
GETLNEW  LDX     SYMEND           ; 075E 9209
         LDW     LABTYPE          ; 075F 8124
         STW     *0               ; 0760 7800
         LDW     WORK2            ; 0761 821C
         STW     *1               ; 0762 7801
         LDW     MINUS0           ; 0763 8767
         STW     *2               ; 0764 7802
         CXA                      ; 0765 0140
         IXS     3                ; 0766 0403
MINUS0   DATA    X'8000'          ; 0767 8000  8000: not defined  --  LDW 0; read by 009A 00C1 01DF 02D5 ...
         STX     SYMEND           ; 0768 6209
         JMP     GETLBACK         ; 0769 175C
GETLADD  LDW     WORK2            ; 076A 821C
         SLL     3                ; 076B 0A13
         ADD     WORK2            ; 076C A21C
         ADD     WORK2            ; 076D A21C
         ADD     RESULT           ; 076E A459
         SAP                      ; 076F 0810
         JMP     BADLABEL         ; 0770 1120
         STW     WORK2            ; 0771 721C
         JSX     NEXTCHAR         ; 0772 27AA
         JMP     GETLDIG          ; 0773 1751
EMIT     LDW     *0               ; 0774 8800  put out the word behind the call  --  called by 0135 0248 024E 0271 027B 028E 0290 02AB 02B9 02BB 02C4 02D7 0305 031A 036B 0386 039C 039E 0456 0502 050D 07F7 094B 094E
         IXS     1                ; 0775 0401
STACKTOP DATA    X'0800'          ; 0776 0800  written by 0100 07DB 07F5; read by 07D4 07EF
         JMP     PUTWORD          ; 0777 1779
PUTRET   DATA    X'0000'          ; 0778 0000  written by 074A 0779 0794; read by 078F
PUTWORD  STX     PUTRET           ; 0779 6778  put out A  --  called by 013E 0254 0299 02C7 02CA 02E6 030C 031D 0327 034A 034B 0355 0364 0380 0394 0396 0493 04CD 04CE 04CF 04E8 0507 0509
PUTCODE  LDX     FULL             ; 077A 978D  nothing more once there was no room, and nothing under PREP
         DXS     0                ; 077B 0500
         LDX     PREPMODE         ; 077C 920A
         IXS     0                ; 077D 0400
         JMP     PUTBACK          ; 077E 178E
         LDX     CODE             ; 077F 9208
         STW     *0               ; 0780 7800
         CMW     STOPOP           ; 0781 F7F8  STOP goes in all the same
         CXA                      ; 0782 0140
         SUB     ONE              ; 0783 B1F5
         STW     CODE             ; 0784 7208
         SUB     SYMEND           ; 0785 B209  15 words are kept between code and symbols
PUTROOM  SUB     FIFTEEN          ; 0786 B1F9
         SEQ                      ; 0787 0860
         SAM                      ; 0788 0820
         JMP     PUTBACK          ; 0789 178E
         STW     FULL             ; 078A 778D  error SZ comes once
         JSX     ERROR            ; 078B 2241
         DATA    X'D3DA'          ; 078C D3DA  argument 1 of 078B; 'SZ'
FULL     DATA    X'0000'          ; 078D 0000  written by 0095 078A; read by 077A
PUTBACK  LDW     CODE             ; 078E 8208
         LDX     PUTRET           ; 078F 9778
         JSX     *0               ; 0790 2800
EMITOPND LDW     *0               ; 0791 8800  put out the operand behind the call  --  called by 0292 0294 0296 0381 0458 045A 045C
         IXS     1                ; 0792 0401
CONTIN   DATA    X'0000'          ; 0793 0000  positive: C, continuation cards  --  written by 009D 00BB; read by 00F6 07C0
PUTOPND  STX     PUTRET           ; 0794 6778  put out the operand in A, by the kind of its entry  --  called by 0266 0274 032D 036F 0495 0497 04D6 0505 0510 0953
         CAX                      ; 0795 0130
         SAZ                      ; 0796 0800
         LDW     *0               ; 0797 8800  an integer constant: past its first word
         CMW     INTTYPE          ; 0798 F5D3
         SNE                      ; 0799 0870
         JMP     PUTCON           ; 079A 17A0
         AND     ADDRBIT          ; 079B E1FD  reached through an address?
         SAZ                      ; 079C 0800
         JMP     PUTADDR          ; 079D 17A3
         CXA                      ; 079E 0140
         JMP     PUTCODE          ; 079F 177A
PUTCON   CXA                      ; 07A0 0140
         ADD     ONE              ; 07A1 A1F5
         JMP     PUTCODE          ; 07A2 177A
PUTADDR  LDW     *0               ; 07A3 8800  the top bit, and a subscripted element's temporary or where the parameter's or COMMON's address is
         CLB     X'AE'            ; 07A4 07AE
         CXA                      ; 07A5 0140
         ORI     MINUS0           ; 07A6 C767
         SEQ                      ; 07A7 0860
         LDW     *3               ; 07A8 8803
         JMP     PUTCODE          ; 07A9 177A
NEXTCHAR STX     STACKRET         ; 07AA 67D2  the next character that is no blank, into A and CHAR  --  called by 010F 018C 01BE 024B 024C 0255 0261 0276 0278 02DD 0317 03F8 059D 05AA 05AB 05BA 05D8 05DE 05E7 0623 0671 0674 0719 0772
         LDW     CARDPTR          ; 07AB 87B8
         STW     CHARAT           ; 07AC 71C1
NEXTLOOK JSX     ANYCHAR          ; 07AD 27B3
         CLB     X'A0'            ; 07AE 07A0
         SNE                      ; 07AF 0870
         JMP     NEXTLOOK         ; 07B0 17AD
         JMP     STACKBAC         ; 07B1 17E4
ANYRET   DATA    X'0000'          ; 07B2 0000  written by 07B3; read by 07BE
ANYCHAR  STX     ANYRET           ; 07B3 67B2  the next character  --  called by 019D 034F 0356 07AD
         LDX     CARDPTR          ; 07B4 97B8
ANYREAD  CLR                      ; 07B5 0100
         LDB     *0               ; 07B6 5800
         IXS     1                ; 07B7 0401
CARDPTR  DATA    X'0000'          ; 07B8 0000  the byte address of the next character  --  written by 07B9 0984; read by 00F3 0187 059F 066B ...
         STX     CARDPTR          ; 07B9 67B8
         STW     CHAR             ; 07BA 7205
         CLB     X'20'            ; 07BB 0720
         SNE                      ; 07BC 0870
         JMP     CARDEND          ; 07BD 17C0
ANYBACK  LDX     ANYRET           ; 07BE 97B2
         JSX     *0               ; 07BF 2800
CARDEND  LDX     CONTIN           ; 07C0 9793  at the end of the card
         IXS     0                ; 07C1 0400
         JMP     ANYBACK          ; 07C2 17BE
         LDW     PREPMODE         ; 07C3 820A  with C, look at the next one: PREP keeps this one first
         SML     2                ; 07C4 0082
         SAP                      ; 07C5 0810
         JSX     X'02A8'          ; 07C6 22A8  lands at 0AA8 = KEEPCARD under the selection in force
         SML     2                ; 07C7 0082
         JSX     READCARD         ; 07C8 215A
         LDX     CARDPTR          ; 07C9 97B8
         LDB     *5               ; 07CA 5805  column 6
         CLB     X'A0'            ; 07CB 07A0
         LDW     ENDCHAR          ; 07CC 87D0
         SNE                      ; 07CD 0870
         JMP     ANYBACK          ; 07CE 17BE
         IXS     6                ; 07CF 0406  go on from column 7
ENDCHAR  DATA    X'0020'          ; 07D0 0020  read by 07CC
         JMP     ANYREAD          ; 07D1 17B5
STACKRET DATA    X'0000'          ; 07D2 0000  written by 07AA 07D3 07E6; read by 07E4
PUSH     STX     STACKRET         ; 07D3 67D2  called by 059C 0651
         LDX     STACKTOP         ; 07D4 9776
         LDW     LEFT2            ; 07D5 8219
         STW     *0               ; 07D6 7800
         LDW     OPLEFT2          ; 07D7 87DA
         STW     *1               ; 07D8 7801
         IXS     2                ; 07D9 0402
OPLEFT2  DATA    X'0000'          ; 07DA 0000  written by 0482 07DF 07F4; read by 044C 07D7 07ED
         STX     STACKTOP         ; 07DB 6776
         LDW     LEFT             ; 07DC 845B
         STW     LEFT2            ; 07DD 7219
         LDW     OPLEFT           ; 07DE 864C
         STW     OPLEFT2          ; 07DF 77DA
         LDW     RIGHT            ; 07E0 845D
         STW     LEFT             ; 07E1 745B
         LDW     OPNOW            ; 07E2 864B
         STW     OPLEFT           ; 07E3 764C
STACKBAC LDX     STACKRET         ; 07E4 97D2
         JSX     *0               ; 07E5 2800
POP      STX     STACKRET         ; 07E6 67D2  called by 032E 0465 0486 04DA 0508 0511 069B
         LDW     LEFT             ; 07E7 845B
         STW     RIGHT            ; 07E8 745D
         LDW     OPLEFT           ; 07E9 864C
         STW     OPNOW            ; 07EA 764B
         LDW     LEFT2            ; 07EB 8219
         STW     LEFT             ; 07EC 745B
         LDW     OPLEFT2          ; 07ED 87DA
         STW     OPLEFT           ; 07EE 764C
         LDX     STACKTOP         ; 07EF 9776
         DXS     2                ; 07F0 0502
         LDW     *0               ; 07F1 8800
         STW     LEFT2            ; 07F2 7219
         LDW     *1               ; 07F3 8801
         STW     OPLEFT2          ; 07F4 77DA
         STX     STACKTOP         ; 07F5 6776
         JMP     STACKBAC         ; 07F6 17E4
DOEND    JSX     EMIT             ; 07F7 2774  put out a STOP, whatever the program ends in
STOPOP   DATA    X'0828'          ; 07F8 0828  argument 1 of 07F7; read by 0781
         SML     2                ; 07F9 0082  list END's card
         JSX     LISTCARD         ; 07FA 2177
         LDW     DOBASE           ; 07FB 8223
         CMW     DOTOP            ; 07FC F2A7
         LDX     TABLE            ; 07FD 9207
         SML     2                ; 07FE 0082
         JMP     ENDPASS          ; 07FF 110F  are all the DOs closed?
; Work space: the operands and operators pushed by PUSH go up from here, two words each, and the open DOs, two
; words each, down from 0846 (DOTOP). Neither is checked against the other.
         DATA    X'0000'          ; 0800 0000  STACK:
         DATA    X'0000'          ; 0801 0000
         DATA    X'0000'          ; 0802 0000
         DATA    X'0000'          ; 0803 0000
         DATA    X'0000'          ; 0804 0000
         DATA    X'0000'          ; 0805 0000
         DATA    X'0000'          ; 0806 0000
         DATA    X'0000'          ; 0807 0000
         DATA    X'0000'          ; 0808 0000
         DATA    X'0000'          ; 0809 0000
         DATA    X'0000'          ; 080A 0000
         DATA    X'0000'          ; 080B 0000
         DATA    X'0000'          ; 080C 0000
         DATA    X'0000'          ; 080D 0000
         DATA    X'0000'          ; 080E 0000
         DATA    X'0000'          ; 080F 0000
         DATA    X'0000'          ; 0810 0000
         DATA    X'0000'          ; 0811 0000
         DATA    X'0000'          ; 0812 0000
         DATA    X'0000'          ; 0813 0000
         DATA    X'0000'          ; 0814 0000
         DATA    X'0000'          ; 0815 0000
         DATA    X'0000'          ; 0816 0000
         DATA    X'0000'          ; 0817 0000
         DATA    X'0000'          ; 0818 0000
         DATA    X'0000'          ; 0819 0000
         DATA    X'0000'          ; 081A 0000
         DATA    X'0000'          ; 081B 0000
         DATA    X'0000'          ; 081C 0000
         DATA    X'0000'          ; 081D 0000
         DATA    X'0000'          ; 081E 0000
         DATA    X'0000'          ; 081F 0000
         DATA    X'0000'          ; 0820 0000
         DATA    X'0000'          ; 0821 0000
         DATA    X'0000'          ; 0822 0000
         DATA    X'0000'          ; 0823 0000
         DATA    X'0000'          ; 0824 0000
         DATA    X'0000'          ; 0825 0000
         DATA    X'0000'          ; 0826 0000
         DATA    X'0000'          ; 0827 0000
         DATA    X'0000'          ; 0828 0000
         DATA    X'0000'          ; 0829 0000
         DATA    X'0000'          ; 082A 0000
         DATA    X'0000'          ; 082B 0000
         DATA    X'0000'          ; 082C 0000
         DATA    X'0000'          ; 082D 0000
         DATA    X'0000'          ; 082E 0000
         DATA    X'0000'          ; 082F 0000
         DATA    X'0000'          ; 0830 0000
         DATA    X'0000'          ; 0831 0000
         DATA    X'0000'          ; 0832 0000
         DATA    X'0000'          ; 0833 0000
         DATA    X'0000'          ; 0834 0000
         DATA    X'0000'          ; 0835 0000
         DATA    X'0000'          ; 0836 0000
         DATA    X'0000'          ; 0837 0000
         DATA    X'0000'          ; 0838 0000
         DATA    X'0000'          ; 0839 0000
         DATA    X'0000'          ; 083A 0000
         DATA    X'0000'          ; 083B 0000
         DATA    X'0000'          ; 083C 0000
         DATA    X'0000'          ; 083D 0000
         DATA    X'0000'          ; 083E 0000
         DATA    X'0000'          ; 083F 0000
         DATA    X'0000'          ; 0840 0000
         DATA    X'0000'          ; 0841 0000
         DATA    X'0000'          ; 0842 0000
         DATA    X'0000'          ; 0843 0000
         DATA    X'0000'          ; 0844 0000
         DATA    X'0000'          ; 0845 0000
; The functions, as symbols: type and first character, four characters more, and the operation in the library.
; IAND IOR IEOR NOT ABS IABS SIGN ISIGN EXP ALOG SIN COS SQRT ATAN ISWCH FLOAT IFIX.
         DATA    X'43C9'          ; 0846 43C9  FUNCS: CMB X'3C9'
         DATA    X'C1CE'          ; 0847 C1CE  'AN'
         DATA    X'C4A0'          ; 0848 C4A0  'D '
         DATA    X'0818'          ; 0849 0818
         DATA    X'43C9'          ; 084A 43C9  CMB X'3C9'
         DATA    X'CFD2'          ; 084B CFD2  'OR'
         DATA    X'A0A0'          ; 084C A0A0  '  '
         DATA    X'081C'          ; 084D 081C
         DATA    X'43C9'          ; 084E 43C9  CMB X'3C9'
         DATA    X'C5CF'          ; 084F C5CF  'EO'
         DATA    X'D2A0'          ; 0850 D2A0  'R '
         DATA    X'081A'          ; 0851 081A
         DATA    X'43CE'          ; 0852 43CE  CMB X'3CE'
         DATA    X'CFD4'          ; 0853 CFD4  'OT'
         DATA    X'A0A0'          ; 0854 A0A0  '  '
         DATA    X'0816'          ; 0855 0816
         DATA    X'4BC1'          ; 0856 4BC1  CMB *X'3C1'
         DATA    X'C2D3'          ; 0857 C2D3  'BS'
         DATA    X'A0A0'          ; 0858 A0A0  '  '
         DATA    X'0820'          ; 0859 0820
         DATA    X'43C9'          ; 085A 43C9  CMB X'3C9'
         DATA    X'C1C2'          ; 085B C1C2  'AB'
         DATA    X'D3A0'          ; 085C D3A0  'S '
         DATA    X'081E'          ; 085D 081E
         DATA    X'4BD3'          ; 085E 4BD3  CMB *X'3D3'
         DATA    X'C9C7'          ; 085F C9C7  'IG'
         DATA    X'CEA0'          ; 0860 CEA0  'N '
         DATA    X'0826'          ; 0861 0826
         DATA    X'43C9'          ; 0862 43C9  CMB X'3C9'
         DATA    X'D3C9'          ; 0863 D3C9  'SI'
         DATA    X'C7CE'          ; 0864 C7CE  'GN'
         DATA    X'0824'          ; 0865 0824
         DATA    X'4BC5'          ; 0866 4BC5  CMB *X'3C5'
         DATA    X'D8D0'          ; 0867 D8D0  'XP'
         DATA    X'A0A0'          ; 0868 A0A0  '  '
         DATA    X'0095'          ; 0869 0095
         DATA    X'4BC1'          ; 086A 4BC1  CMB *X'3C1'
         DATA    X'CCCF'          ; 086B CCCF  'LO'
         DATA    X'C7A0'          ; 086C C7A0  'G '
         DATA    X'0097'          ; 086D 0097
         DATA    X'4BD3'          ; 086E 4BD3  CMB *X'3D3'
         DATA    X'C9CE'          ; 086F C9CE  'IN'
         DATA    X'A0A0'          ; 0870 A0A0  '  '
         DATA    X'008F'          ; 0871 008F
         DATA    X'4BC3'          ; 0872 4BC3  CMB *X'3C3'
         DATA    X'CFD3'          ; 0873 CFD3  'OS'
         DATA    X'A0A0'          ; 0874 A0A0  '  '
         DATA    X'0091'          ; 0875 0091
         DATA    X'4BD3'          ; 0876 4BD3  CMB *X'3D3'
         DATA    X'D1D2'          ; 0877 D1D2  'QR'
         DATA    X'D4A0'          ; 0878 D4A0  'T '
         DATA    X'008D'          ; 0879 008D
         DATA    X'4BC1'          ; 087A 4BC1  CMB *X'3C1'
         DATA    X'D4C1'          ; 087B D4C1  'TA'
         DATA    X'CEA0'          ; 087C CEA0  'N '
         DATA    X'0093'          ; 087D 0093
         DATA    X'43C9'          ; 087E 43C9  CMB X'3C9'
         DATA    X'D3D7'          ; 087F D3D7  'SW'
         DATA    X'C3C8'          ; 0880 C3C8  'CH'
         DATA    X'082C'          ; 0881 082C
         DATA    X'4BC6'          ; 0882 4BC6  CMB *X'3C6'
         DATA    X'CCCF'          ; 0883 CCCF  'LO'
         DATA    X'C1D4'          ; 0884 C1D4  'AT'
         DATA    X'0812'          ; 0885 0812
         DATA    X'43C9'          ; 0886 43C9  CMB X'3C9'
         DATA    X'C6C9'          ; 0887 C6C9  'FI'
         DATA    X'D8A0'          ; 0888 D8A0  'X '
         DATA    X'080E'          ; 0889 080E
         DATA    X'8474'          ; 088A 8474  a search for a name passes over the statements, to 0CFE  --  LDW X'474'
; The statements: the last word is the routine's address. COMMON DIMENSION LOCAT FORMAT END RETURN GO GOTO IF
; CONTINUE CALL DO PAUSE REWIND BACKSPACE ENDFILE READ WRITE PRINT SUBROUTINE STOP. Five characters of a
; name are all there are. There is no FUNCTION (seen: it is taken for a name).
         DATA    X'41C3'          ; 088B 41C3  STNAMES: CMB X'1C3'
         DATA    X'CFCD'          ; 088C CFCD  'OM'
         DATA    X'CDCF'          ; 088D CDCF  'MO'
         DATA    X'03BC'          ; 088E 03BC
         DATA    X'41C4'          ; 088F 41C4  CMB X'1C4'
         DATA    X'C9CD'          ; 0890 C9CD  'IM'
         DATA    X'C5CE'          ; 0891 C5CE  'EN'
         DATA    X'03D0'          ; 0892 03D0
         DATA    X'41CC'          ; 0893 41CC  CMB X'1CC'
         DATA    X'CFC3'          ; 0894 CFC3  'OC'
         DATA    X'C1D4'          ; 0895 C1D4  'AT'
         DATA    X'03A2'          ; 0896 03A2
         DATA    X'41C6'          ; 0897 41C6  CMB X'1C6'
         DATA    X'CFD2'          ; 0898 CFD2  'OR'
         DATA    X'CDC1'          ; 0899 CDC1  'MA'
         DATA    X'0349'          ; 089A 0349
         DATA    X'41C5'          ; 089B 41C5  CMB X'1C5'
         DATA    X'CEC4'          ; 089C CEC4  'ND'
         DATA    X'A0A0'          ; 089D A0A0  '  '
         DATA    X'FFFF'          ; 089E FFFF  CMW *X'7FF'
         DATA    X'41D2'          ; 089F 41D2  CMB X'1D2'
         DATA    X'C5D4'          ; 08A0 C5D4  'ET'
         DATA    X'D5D2'          ; 08A1 D5D2  'UR'
         DATA    X'0304'          ; 08A2 0304
         DATA    X'41C7'          ; 08A3 41C7  CMB X'1C7'
         DATA    X'CFA0'          ; 08A4 CFA0  'O '
         DATA    X'A0A0'          ; 08A5 A0A0  '  '
         DATA    X'024B'          ; 08A6 024B
         DATA    X'41C7'          ; 08A7 41C7  CMB X'1C7'
         DATA    X'CFD4'          ; 08A8 CFD4  'OT'
         DATA    X'CFA0'          ; 08A9 CFA0  'O '
         DATA    X'0243'          ; 08AA 0243
         DATA    X'41C9'          ; 08AB 41C9  CMB X'1C9'
         DATA    X'C6A0'          ; 08AC C6A0  'F '
         DATA    X'A0A0'          ; 08AD A0A0  '  '
         DATA    X'0268'          ; 08AE 0268
         DATA    X'41C3'          ; 08AF 41C3  CMB X'1C3'
         DATA    X'CFCE'          ; 08B0 CFCE  'ON'
         DATA    X'D4C9'          ; 08B1 D4C9  'TI'
         DATA    X'012C'          ; 08B2 012C
         DATA    X'41C3'          ; 08B3 41C3  CMB X'1C3'
         DATA    X'C1CC'          ; 08B4 C1CC  'AL'
         DATA    X'CCA0'          ; 08B5 CCA0  'L '
         DATA    X'030E'          ; 08B6 030E
         DATA    X'41C4'          ; 08B7 41C4  CMB X'1C4'
         DATA    X'CFA0'          ; 08B8 CFA0  'O '
         DATA    X'A0A0'          ; 08B9 A0A0  '  '
         DATA    X'027E'          ; 08BA 027E
         DATA    X'41D0'          ; 08BB 41D0  CMB X'1D0'
         DATA    X'C1D5'          ; 08BC C1D5  'AU'
         DATA    X'D3C5'          ; 08BD D3C5  'SE'
         DATA    X'02AA'          ; 08BE 02AA
         DATA    X'41D2'          ; 08BF 41D2  CMB X'1D2'
         DATA    X'C5D7'          ; 08C0 C5D7  'EW'
         DATA    X'C9CE'          ; 08C1 C9CE  'IN'
         DATA    X'0942'          ; 08C2 0942
         DATA    X'41C2'          ; 08C3 41C2  CMB X'1C2'
         DATA    X'C1C3'          ; 08C4 C1C3  'AC'
         DATA    X'CBD3'          ; 08C5 CBD3  'KS'
         DATA    X'0944'          ; 08C6 0944
         DATA    X'41C5'          ; 08C7 41C5  CMB X'1C5'
         DATA    X'CEC4'          ; 08C8 CEC4  'ND'
         DATA    X'C6C9'          ; 08C9 C6C9  'FI'
         DATA    X'0946'          ; 08CA 0946
         DATA    X'41D2'          ; 08CB 41D2  CMB X'1D2'
         DATA    X'C5C1'          ; 08CC C5C1  'EA'
         DATA    X'C4A0'          ; 08CD C4A0  'D '
         DATA    X'0366'          ; 08CE 0366
         DATA    X'41D7'          ; 08CF 41D7  CMB X'1D7'
         DATA    X'D2C9'          ; 08D0 D2C9  'RI'
         DATA    X'D4C5'          ; 08D1 D4C5  'TE'
         DATA    X'0368'          ; 08D2 0368
         DATA    X'41D0'          ; 08D3 41D0  CMB X'1D0'
         DATA    X'D2C9'          ; 08D4 D2C9  'RI'
         DATA    X'CED4'          ; 08D5 CED4  'NT'
         DATA    X'039B'          ; 08D6 039B
         DATA    X'41D3'          ; 08D7 41D3  CMB X'1D3'
         DATA    X'D5C2'          ; 08D8 D5C2  'UB'
         DATA    X'D2CF'          ; 08D9 D2CF  'RO'
         DATA    X'02C7'          ; 08DA 02C7
         DATA    X'41D3'          ; 08DB 41D3  CMB X'1D3'
         DATA    X'D4CF'          ; 08DC D4CF  'TO'
         DATA    X'D0A0'          ; 08DD D0A0  'P '
         DATA    X'02C4'          ; 08DE 02C4
         DATA    X'0000'          ; 08DF 0000
         DATA    X'0000'          ; 08E0 0000
DIVRET   DATA    X'0000'          ; 08E1 0000  written by 08E2; read by 0908
DIVIDE   STX     DIVRET           ; 08E2 60E1  15 bits by ten, five quotient bits at a time; REMAIN brings in the word above's remainder and has this one's
         CAX                      ; 08E3 0130
         SLLD    1                ; 08E4 0A31
         LDW     DIVCOUNT         ; 08E5 810A
         STW     DIVLEFT          ; 08E6 710B
         LDW     REMAIN           ; 08E7 810D
         JMP     DIVFIVE          ; 08E8 10EB
DIVLOOP  STX     DIVLEFT          ; 08E9 610B
         LDX     REMAIN           ; 08EA 910D
DIVFIVE  SLCD    1                ; 08EB 0A71
         SUB     DIVISOR          ; 08EC B10C
         SAM                      ; 08ED 0820
         ADD     DIVISOR          ; 08EE A10C
         SLCD    1                ; 08EF 0A71
         SUB     DIVISOR          ; 08F0 B10C
         SAM                      ; 08F1 0820
         ADD     DIVISOR          ; 08F2 A10C
         SLCD    1                ; 08F3 0A71
         SUB     DIVISOR          ; 08F4 B10C
         SAM                      ; 08F5 0820
         ADD     DIVISOR          ; 08F6 A10C
         SLCD    1                ; 08F7 0A71
         SUB     DIVISOR          ; 08F8 B10C
         SAM                      ; 08F9 0820
         ADD     DIVISOR          ; 08FA A10C
         SLCD    1                ; 08FB 0A71
         SUB     DIVISOR          ; 08FC B10C
         SAM                      ; 08FD 0820
         ADD     DIVISOR          ; 08FE A10C
         STX     REMAIN           ; 08FF 610D
         LDX     DIVLEFT          ; 0900 910B
         DXS     1                ; 0901 0501
         JMP     DIVLOOP          ; 0902 10E9
         LDX     REMAIN           ; 0903 910D
         SLCD    1                ; 0904 0A71
         SRL     1                ; 0905 0A01
         STW     REMAIN           ; 0906 710D
         CXA                      ; 0907 0140
         LDX     DIVRET           ; 0908 90E1
         JSX     *0               ; 0909 2800
DIVCOUNT DATA    X'0002'          ; 090A 0002  and a plain 2  --  read by 08E5 0972 0A2A 0A2D ...
DIVLEFT  DATA    X'0000'          ; 090B 0000  written by 08E6 08E9; read by 0900
DIVISOR  DATA    X'800A'          ; 090C 800A  ten, at the top of the bits left  --  LDW X'A'; read by 08EC 08EE 08F0 08F2 ...
REMAIN   DATA    X'0000'          ; 090D 0000  in PUNCH, the end of the block  --  written by 06DD 08FF 0906 0B4F; read by 08E7 08EA 0903 0B69
KEEPBITS DATA    X'00F8'          ; 090E 00F8  read by 0928
; ENDPASS: DN if a DO is open; then every symbol is looked at. A label with no address is error LA, and labels,
; variables and arrays lose the first character of their names, and with it their flags, so that the next program
; does not find them; constants, functions and subroutines keep theirs and are shared.
ENDPASS  CLR                      ; 090F 0100
         STW     LISTOWED         ; 0910 719F
         CXA                      ; 0911 0140  the one open is not closed
         SNE                      ; 0912 0870
         JMP     ENDLOOK          ; 0913 111E
         STW     SYMWAS           ; 0914 7334
         LDW     DNCODE           ; 0915 811C
         STW     LINE             ; 0916 71A3
         LLB     1                ; 0917 0601
         STB     LINELEN+1        ; 0918 3345
         JSX     PRINT            ; 0919 2193
         LDW     SYMWAS           ; 091A 8334
         JMP     ENDLOOK          ; 091B 111E
DNCODE   DATA    X'C4CE'          ; 091C C4CE  'DN'; read by 0915
ENDNEXT  ADD     SYMWAS           ; 091D A334
ENDLOOK  STW     SYMWAS           ; 091E 7334
         CAX                      ; 091F 0130
         LDW     *0               ; 0920 8800
         SAP                      ; 0921 0810
         JMP     ENDNEXT          ; 0922 111D
         CLB     2                ; 0923 0702  a label?
         SNE                      ; 0924 0870
         JMP     ENDLABEL         ; 0925 1137
ENDBLANK SRC     8                ; 0926 0A48
         SAO                      ; 0927 0830  not a constant or a function
         AND     KEEPBITS         ; 0928 E10E
         SLC     8                ; 0929 0A58
         STW     *0               ; 092A 7800
         SRL     12               ; 092B 0A0C
         SAZ                      ; 092C 0800
         JMP     ENDNEXT          ; 092D 111D
         SML     1                ; 092E 0081  the end of the table
         JSX     ISPREP           ; 092F 2519
J0930    JMP     ENDPREP          ; 0930 1134
ENDERRS  JSX     PRERRS           ; 0931 2339
ENDBACK  SML     0                ; 0932 0080
         JSX     COMMAND          ; 0933 2089
ENDPREP  JSX     KEEPCARD         ; 0934 22A8
         JSX     PUNCARDS         ; 0935 22E0
J0936    JMP     ENDBACK          ; 0936 1132
ENDLABEL LDW     *2               ; 0937 8802  its number, if it was never defined
         SAM                      ; 0938 0820
         JMP     ENDCLEAR         ; 0939 113E
         LDW     LACODE           ; 093A 8141
         STW     LINE             ; 093B 71A3
         LDW     *1               ; 093C 8801
         JSX     PRERR            ; 093D 21D9
ENDCLEAR LDX     SYMWAS           ; 093E 9334
         LDW     *0               ; 093F 8800
         JMP     ENDBLANK         ; 0940 1126
LACODE   DATA    X'CCC1'          ; 0941 CCC1  'LA'; read by 093A
; REWIND, BACKSPACE and ENDFILE differ in the address of PTIOS's routine, which the library goes to when the
; program is run. On paper tape none does what its name says, or comes back (see runs.py).
         LDW     PTREWIND         ; 0942 8156  DOREWIND:
         JMP     TAPEPUT          ; 0943 1147
         LDW     PTBACKSP         ; 0944 8157  DOBACKSP:
         JMP     TAPEPUT          ; 0945 1147
         LDW     PTENDFIL         ; 0946 8158  DOENDFIL:
TAPEPUT  STW     TAPEOP           ; 0947 714F
         SML     0                ; 0948 0080
         JSX     FIRSTEX          ; 0949 21C3
J094A    SML     1                ; 094A 0081
         JSX     EMIT             ; 094B 2774
         DATA    X'0848'          ; 094C 0848  argument 1 of 094B
         SML     1                ; 094D 0081
         JSX     EMIT             ; 094E 2774
TAPEOP   DATA    X'8000'          ; 094F 8000  argument 1 of 094E; LDW 0; written by 0947
         SML     1                ; 0950 0081
         JSX     INTONE           ; 0951 2528
         SML     1                ; 0952 0081
         JSX     PUTOPND          ; 0953 2794
         SML     0                ; 0954 0080
         JMP     STDODONE         ; 0955 112C
PTREWIND DATA    X'004E'          ; 0956 004E  read by 0942
PTBACKSP DATA    X'0048'          ; 0957 0048  read by 0944
PTENDFIL DATA    X'0050'          ; 0958 0050  read by 0946
READRET  DATA    X'0000'          ; 0959 0000  written by 095A 09EC; read by 098C
READCARD STX     READRET          ; 095A 6159  list the card before if it was not, then read one that is no comment  --  called by 00FE 07C8
READHOLD SS3                      ; 095B 08F0  SENSE 3 up holds it
         JMP     READHOLD         ; 095C 115B  not run
         LDW     LISTOWED         ; 095D 819F
         SAZ                      ; 095E 0800
         JSX     LISTCARD         ; 095F 2177  so with L a card is listed when the next is wanted, or END is done
         LDW     ONEHI            ; 0960 82A6
         STW     LISTOWED         ; 0961 719F
         JSX     DOIO             ; 0962 219D
         DATA    X'89D1'          ; 0963 89D1  argument 1 of 0962; LDW *X'1D1'
READCNT  LDW     CARDNUM          ; 0964 8210
         ADD     ONEHI            ; 0965 A2A6
         STW     CARDNUM          ; 0966 7210
READWAIT LDW     SRCFILE          ; 0967 81D1
         SAP                      ; 0968 0810
         JMP     READWAIT         ; 0969 1167  not run
         LDX     SRCEND           ; 096A 91D5  mark its end
         DXS     1                ; 096B 0501
         LLB     X'20'            ; 096C 0620
         STB     *1               ; 096D 3801
         CXA                      ; 096E 0140
         SUB     CARDBYTE         ; 096F B1C8  an empty one does not count
         SAP                      ; 0970 0810
         JMP     READHOLD         ; 0971 115B  not run
         ADD     DIVCOUNT         ; 0972 A10A
         SRL     1                ; 0973 0A01
         STW     LINELEN          ; 0974 71A2  its length, for the listing
         JMP     READDONE         ; 0975 1182
LISTRET  DATA    X'0000'          ; 0976 0000  written by 0977; read by 0980
LISTCARD STX     LISTRET          ; 0977 6176  called by 07FA 095F 0A16
         SML     0                ; 0978 0080
         LDW     NOLIST           ; 0979 8224  no listing asked for, or PREP, where the card was typed
         SAP                      ; 097A 0810
         JMP     LISTBACK         ; 097B 1180
         SML     1                ; 097C 0081
         JSX     ISPREP           ; 097D 2519
         JMP     LISTBACK         ; 097E 1180  not run
LISTIT   JSX     PRINT            ; 097F 2193
LISTBACK LDX     LISTRET          ; 0980 9176
         JSX     *0               ; 0981 2800
READDONE LDX     CARDBYTE         ; 0982 91C8
         SML     1                ; 0983 0081
         STX     CARDPTR          ; 0984 67B8
         LDB     *0               ; 0985 5800
         CLB     X'C3'            ; 0986 07C3
         SNE                      ; 0987 0870  C or * in column 1
         JMP     COMMENT          ; 0988 118E
         CLB     X'AA'            ; 0989 07AA
         SNE                      ; 098A 0870
         JMP     COMMENT          ; 098B 118E
READBACK LDX     READRET          ; 098C 9159
         JSX     *0               ; 098D 2800
COMMENT  SML     1                ; 098E 0081  PREP keeps it
         JSX     ISPREP           ; 098F 2519
J0990    JSX     KEEPCARD         ; 0990 22A8
J0991    JMP     READHOLD         ; 0991 115B
PRRET    DATA    X'0000'          ; 0992 0000  written by 0995 09D9; read by 099B
PRINT    SS0                      ; 0993 08C0  the line at LINE on unit 3; not with SENSE 0 up  --  called by 0919 097F
         JMP     *0               ; 0994 1800
         STX     PRRET            ; 0995 6192  PRSAVE:
PRSTART  JSX     DOIO             ; 0996 219D
         DATA    X'89C9'          ; 0997 89C9  argument 1 of 0996; LDW *X'1C9'
PRWAIT   LDW     LISTFILE         ; 0998 81C9
         SAP                      ; 0999 0810
         JMP     PRWAIT           ; 099A 1198  not run
PRBACK   LDX     PRRET            ; 099B 9192
         JSX     *0               ; 099C 2800
DOIO     SML     0                ; 099D 0080  to PTIOS, the return address in the index as it was  --  read by 09ED; called by 0962 0996 0A3C 0AF5 0B6B 0B70
         JMP     A0044            ; 099E 1044
LISTOWED DATA    X'0000'          ; 099F 0000  not 0: a card is read and not listed  --  written by 0910 0961 0A18; read by 095D
LOWDIGIT DATA    X'000F'          ; 09A0 000F  read by 0AA1
DIGZONE  DATA    X'00B0'          ; 09A1 00B0  read by 0AA2
LINELEN  DATA    X'0000'          ; 09A2 0000  words in the line  --  written by 0918 0974 09E8; read by 0AB2 0AB7
LINE     DATA    X'0000'          ; 09A3 0000  the card, or an error to print: its code, then the number  --  written by 0916 093B 0B43
LINENUM1 DATA    X'0000'          ; 09A4 0000  written by 09E4 09E6
LINENUM2 DATA    X'0000'          ; 09A5 0000  written by 09E0 09E2
LINENUM3 DATA    X'0000'          ; 09A6 0000  written by 09DC 09DE
         DATA    X'0000'          ; 09A7 0000
         DATA    X'0000'          ; 09A8 0000
         DATA    X'0000'          ; 09A9 0000
         DATA    X'0000'          ; 09AA 0000
         DATA    X'0000'          ; 09AB 0000
         DATA    X'0000'          ; 09AC 0000
         DATA    X'0000'          ; 09AD 0000
         DATA    X'0000'          ; 09AE 0000
         DATA    X'0000'          ; 09AF 0000
         DATA    X'0000'          ; 09B0 0000
         DATA    X'0000'          ; 09B1 0000
         DATA    X'0000'          ; 09B2 0000
         DATA    X'0000'          ; 09B3 0000
         DATA    X'0000'          ; 09B4 0000
         DATA    X'0000'          ; 09B5 0000
         DATA    X'0000'          ; 09B6 0000
         DATA    X'0000'          ; 09B7 0000
         DATA    X'0000'          ; 09B8 0000
         DATA    X'0000'          ; 09B9 0000
         DATA    X'0000'          ; 09BA 0000
         DATA    X'0000'          ; 09BB 0000
         DATA    X'0000'          ; 09BC 0000
         DATA    X'0000'          ; 09BD 0000
         DATA    X'0000'          ; 09BE 0000
         DATA    X'0000'          ; 09BF 0000
         DATA    X'0000'          ; 09C0 0000
         DATA    X'0000'          ; 09C1 0000
         DATA    X'0000'          ; 09C2 0000
         DATA    X'0000'          ; 09C3 0000
         DATA    X'0000'          ; 09C4 0000
         DATA    X'0000'          ; 09C5 0000
         DATA    X'0000'          ; 09C6 0000
         DATA    X'FFFF'          ; 09C7 FFFF  the end mark of a card of 72 characters  --  CMW *X'7FF'
CARDBYTE DATA    X'1346'          ; 09C8 1346  LINE's byte address  --  JMP X'346'; read by 096F 0982 0A28
; The file tables, PTIOS's X'44' being called with one's address: where the words are, with the top bit set while
; the transfer goes on, the address of their count, the unit and the function, and where a read ended.
LISTFILE DATA    X'09A3'          ; 09C9 09A3  unit 3  --  read by 0998
         DATA    X'09A2'          ; 09CA 09A2
         DATA    X'003E'          ; 09CB 003E
         DATA    X'0000'          ; 09CC 0000
         DATA    X'0000'          ; 09CD 0000
         DATA    X'0000'          ; 09CE 0000
         DATA    X'0000'          ; 09CF 0000
         DATA    X'0000'          ; 09D0 0000
SRCFILE  DATA    X'09A3'          ; 09D1 09A3  the source  --  read by 0967
         DATA    X'01FA'          ; 09D2 01FA
SRCUNIT  DATA    X'0029'          ; 09D3 0029  unit 2 for G, unit 7 for PREP  --  written by 0099 00C6
         DATA    X'0000'          ; 09D4 0000
SRCEND   DATA    X'0000'          ; 09D5 0000  read by 096A
         DATA    X'0000'          ; 09D6 0000
         DATA    X'0000'          ; 09D7 0000
         DATA    X'0000'          ; 09D8 0000
PRERR    STX     PRRET            ; 09D9 6192  print the code at LINE and the number in A  --  called by 093D 0B48
         STW     NUMLEFT          ; 09DA 72A5
         JSX     NEXTDIG          ; 09DB 228A
J09DC    STB     LINENUM3+1       ; 09DC 334D
         JSX     NEXTDIG          ; 09DD 228A
J09DE    STB     LINENUM3         ; 09DE 334C
         JSX     NEXTDIG          ; 09DF 228A
J09E0    STB     LINENUM2+1       ; 09E0 334B
         JSX     NEXTDIG          ; 09E1 228A
J09E2    STB     LINENUM2         ; 09E2 334A
         JSX     NEXTDIG          ; 09E3 228A
J09E4    STB     LINENUM1+1       ; 09E4 3349
         LLB     X'A0'            ; 09E5 06A0
         STB     LINENUM1         ; 09E6 3348
         LLB     4                ; 09E7 0604
         STB     LINELEN+1        ; 09E8 3345
         SS0                      ; 09E9 08C0  with SENSE 0 up nothing is said
         JMP     PRBACK           ; 09EA 119B  not run
         JMP     PRSTART          ; 09EB 1196
PUNBLANK STX     READRET          ; 09EC 6159  128 blank frames, straight to the teletype
         LDX     DOIO             ; 09ED 919D
J09EE    CLR                      ; 09EE 0100
         DOT     14,14            ; 09EF 03EE
PUNWAIT  DIN     14,0             ; 09F0 02E0
         SLL     7                ; 09F1 0A17
         SAM                      ; 09F2 0820
         JMP     PUNWAIT          ; 09F3 11F0  not run
         DXS     1                ; 09F4 0501
         JMP     J09EE            ; 09F5 11EE
         DOT     14,0             ; 09F6 03E0
         JMP     READBACK         ; 09F7 118C
; REPORT: with no listing, a code and its card's number are kept, ten at the most (seen), for END to print. With L, or
; under PREP, the error is printed at once: the code, dots, and an arrow under the last character read. Either way
; the statement's symbols are dropped and it goes on to the next card.
REPORT   LDW     *0               ; 09F8 8800
         STW     ERRCODE          ; 09F9 7246
         SML     0                ; 09FA 0080
         LDW     NOLIST           ; 09FB 8224
         SAM                      ; 09FC 0820
         JMP     REPNOW           ; 09FD 1211
         SML     0                ; 09FE 0080
         LDW     PREPMODE         ; 09FF 820A
         SAP                      ; 0A00 0810
         JMP     REPNOW           ; 0A01 1211
         LDW     ERREND           ; 0A02 820C  is there room for it?
         CMW     ERRFULL          ; 0A03 F263
         SLS                      ; 0A04 0840
         JMP     GIVEUP           ; 0A05 120E
         CAX                      ; 0A06 0130
         LDW     CARDNUM          ; 0A07 8210
         STW     *0               ; 0A08 7800
         LDW     ERRCODE          ; 0A09 8246
         STW     *1               ; 0A0A 7801
         IXS     2                ; 0A0B 0402
ERREND   DATA    X'0A4F'          ; 0A0C 0A4F  written by 0091 0A0D; read by 0A02 0B3C
         STX     ERREND           ; 0A0D 620C
GIVEUP   SML     0                ; 0A0E 0080
         JSX     DROPSTMT         ; 0A0F 2144
CARDNUM  DATA    X'0000'          ; 0A10 0000  cards read  --  written by 0094 0966; read by 0964 0A07
; An error found at the card's end goes on to STMT without reading a card. That is right with C, which has read
; the next one. Without it the rest of the buffer is taken for a statement, and gives a second error (seen).
REPNOW   SML     0                ; 0A11 0080
         LDW     CHAR             ; 0A12 8205
         CLB     X'20'            ; 0A13 0720
         SNE                      ; 0A14 0870
         JMP     REPATEND         ; 0A15 121B
         JSX     LISTCARD         ; 0A16 2177
         CLR                      ; 0A17 0100
         STW     LISTOWED         ; 0A18 719F
         JSX     ARROW            ; 0A19 2223
         JMP     GIVEUP           ; 0A1A 120E
REPATEND JSX     ARROW            ; 0A1B 2223
         SML     0                ; 0A1C 0080
         LDW     SYMSTMT          ; 0A1D 8203
         SML     0                ; 0A1E 0080
         STW     SYMEND           ; 0A1F 7209
         SML     0                ; 0A20 0080
         JMP     STMT             ; 0A21 10FF
ARROWRET DATA    X'0000'          ; 0A22 0000  written by 0A23; read by 0A41
ARROW    STX     ARROWRET         ; 0A23 6222  called by 0A19 0A1B
         LDW     ERRCODE          ; 0A24 8246
         STW     ARRLINE          ; 0A25 7264
         SML     0                ; 0A26 0080
         LDW     CHARAT           ; 0A27 81C1
         SUB     CARDBYTE         ; 0A28 B1C8
         STW     ARRCOL           ; 0A29 7245
         ADD     DIVCOUNT         ; 0A2A A10A
         SRL     1                ; 0A2B 0A01
         STW     ARRLEN           ; 0A2C 7289
         SUB     DIVCOUNT         ; 0A2D B10A
         CAX                      ; 0A2E 0130
         LDW     DOTS             ; 0A2F 8244  dots as far as the character
         SLM                      ; 0A30 0040
ARRDOTS  STW     *X'265'          ; 0A31 7A65
         DXS     1                ; 0A32 0501
         JMP     ARRDOTS          ; 0A33 1231
         SGM                      ; 0A34 0050
         LDW     ARRCOL           ; 0A35 8245  then the arrow, and a blank to make the word up
         ADD     ARRBYTE          ; 0A36 A243
         CAX                      ; 0A37 0130
         LLB     X'DE'            ; 0A38 06DE
         STB     *0               ; 0A39 3800
         LLB     X'A0'            ; 0A3A 06A0
         STB     *1               ; 0A3B 3801
         JSX     DOIO             ; 0A3C 219D
         DATA    X'8A47'          ; 0A3D 8A47  argument 1 of 0A3C; LDW *X'247'
ARRWAIT  LDW     ARRFILE          ; 0A3E 8247
         SAP                      ; 0A3F 0810
         JMP     ARRWAIT          ; 0A40 123E  not run
         LDX     ARROWRET         ; 0A41 9222
         JSX     *0               ; 0A42 2800
ARRBYTE  DATA    X'14C8'          ; 0A43 14C8  ARRLINE's byte address  --  JMP X'4C8'; read by 0A36
DOTS     DATA    X'AEAE'          ; 0A44 AEAE  '..'; read by 0A2F
ARRCOL   DATA    X'0000'          ; 0A45 0000  written by 0A29; read by 0A35
ERRCODE  DATA    X'0000'          ; 0A46 0000  in PRERRS, the next one to print  --  written by 09F9 0B3A 0B47; read by 0A09 0A24 0B3B
ARRFILE  DATA    X'0A64'          ; 0A47 0A64  unit 3  --  read by 0A3E
         DATA    X'0A89'          ; 0A48 0A89
         DATA    X'003E'          ; 0A49 003E
         DATA    X'0000'          ; 0A4A 0000
         DATA    X'0000'          ; 0A4B 0000
         DATA    X'0000'          ; 0A4C 0000
         DATA    X'0000'          ; 0A4D 0000
         DATA    X'0000'          ; 0A4E 0000
         DATA    X'0000'          ; 0A4F 0000  ten errors: the card's number and the code  --  ERRTAB:
         DATA    X'0000'          ; 0A50 0000
         DATA    X'0000'          ; 0A51 0000
         DATA    X'0000'          ; 0A52 0000
         DATA    X'0000'          ; 0A53 0000
         DATA    X'0000'          ; 0A54 0000
         DATA    X'0000'          ; 0A55 0000
         DATA    X'0000'          ; 0A56 0000
         DATA    X'0000'          ; 0A57 0000
         DATA    X'0000'          ; 0A58 0000
         DATA    X'0000'          ; 0A59 0000
         DATA    X'0000'          ; 0A5A 0000
         DATA    X'0000'          ; 0A5B 0000
         DATA    X'0000'          ; 0A5C 0000
         DATA    X'0000'          ; 0A5D 0000
         DATA    X'0000'          ; 0A5E 0000
         DATA    X'0000'          ; 0A5F 0000
         DATA    X'0000'          ; 0A60 0000
         DATA    X'0000'          ; 0A61 0000
         DATA    X'0000'          ; 0A62 0000
ERRFULL  DATA    X'0A63'          ; 0A63 0A63  read by 0A03
ARRLINE  DATA    X'0000'          ; 0A64 0000  the code, and the dots  --  written by 0A25
         DATA    X'0000'          ; 0A65 0000
         DATA    X'0000'          ; 0A66 0000
         DATA    X'0000'          ; 0A67 0000
         DATA    X'0000'          ; 0A68 0000
         DATA    X'0000'          ; 0A69 0000
         DATA    X'0000'          ; 0A6A 0000
         DATA    X'0000'          ; 0A6B 0000
         DATA    X'0000'          ; 0A6C 0000
         DATA    X'0000'          ; 0A6D 0000
         DATA    X'0000'          ; 0A6E 0000
         DATA    X'0000'          ; 0A6F 0000
         DATA    X'0000'          ; 0A70 0000
         DATA    X'0000'          ; 0A71 0000
         DATA    X'0000'          ; 0A72 0000
         DATA    X'0000'          ; 0A73 0000
         DATA    X'0000'          ; 0A74 0000
         DATA    X'0000'          ; 0A75 0000
         DATA    X'0000'          ; 0A76 0000
         DATA    X'0000'          ; 0A77 0000
         DATA    X'0000'          ; 0A78 0000
         DATA    X'0000'          ; 0A79 0000
         DATA    X'0000'          ; 0A7A 0000
         DATA    X'0000'          ; 0A7B 0000
         DATA    X'0000'          ; 0A7C 0000
         DATA    X'0000'          ; 0A7D 0000
         DATA    X'0000'          ; 0A7E 0000
         DATA    X'0000'          ; 0A7F 0000
         DATA    X'0000'          ; 0A80 0000
         DATA    X'0000'          ; 0A81 0000
         DATA    X'0000'          ; 0A82 0000
         DATA    X'0000'          ; 0A83 0000
         DATA    X'0000'          ; 0A84 0000
         DATA    X'0000'          ; 0A85 0000
         DATA    X'0000'          ; 0A86 0000
         DATA    X'0000'          ; 0A87 0000
         DATA    X'0000'          ; 0A88 0000
ARRLEN   DATA    X'0000'          ; 0A89 0000  written by 0A2C
NEXTDIG  LDW     NUMLEFT          ; 0A8A 82A5  the last digit of NUMLEFT, or a blank if there is no more; NUMLEFT over ten  --  called by 09DB 09DD 09DF 09E1 09E3
         STW     NUMWAS           ; 0A8B 72A4
         SAZ                      ; 0A8C 0800
         JMP     DIGDIV           ; 0A8D 1290
         LLB     X'A0'            ; 0A8E 06A0
         JMP     *0               ; 0A8F 1800
DIGDIV   SLA     1                ; 0A90 0911  a tenth, by shifts
         ADD     NUMWAS           ; 0A91 A2A4
         STW     NUMLEFT          ; 0A92 72A5
         SRA     4                ; 0A93 0904
         ADD     NUMLEFT          ; 0A94 A2A5
         SRA     4                ; 0A95 0904
         ADD     NUMLEFT          ; 0A96 A2A5
         SRA     4                ; 0A97 0904
         ADD     NUMLEFT          ; 0A98 A2A5
         ADD     ONEHI            ; 0A99 A2A6
         SRA     5                ; 0A9A 0905
         STW     NUMLEFT          ; 0A9B 72A5
         SLL     3                ; 0A9C 0A13
         ADD     NUMLEFT          ; 0A9D A2A5
         ADD     NUMLEFT          ; 0A9E A2A5
         CMP                      ; 0A9F 0110
         ADD     NUMWAS           ; 0AA0 A2A4
         AND     LOWDIGIT         ; 0AA1 E1A0
         ORI     DIGZONE          ; 0AA2 C1A1
         JMP     *0               ; 0AA3 1800
NUMWAS   DATA    X'0000'          ; 0AA4 0000  written by 0A8B; read by 0A91 0AA0
NUMLEFT  DATA    X'0000'          ; 0AA5 0000  written by 09DA 0A92 0A9B; read by 0A8A 0A94 0A96 0A98 ...
ONEHI    DATA    X'0001'          ; 0AA6 0001  read by 0960 0965 0A99 0AB5 ...
KEEPRET  DATA    X'0000'          ; 0AA7 0000  written by 0AA8; read by 0AD1
; KEEPCARD: PREP puts each card it accepts where the code would go, downward from the top: its length, then its
; words. When fewer than 100 words are left above the symbols, the cards so far are punched (seen).
KEEPCARD STX     KEEPRET          ; 0AA8 62A7  called by 00FC 07C6 0934 0990
         SML     0                ; 0AA9 0080
         LDW     CODE             ; 0AAA 8208
         STW     KEEPAT           ; 0AAB 72D3
         SML     0                ; 0AAC 0080
         SUB     SYMEND           ; 0AAD B209
         SUB     KEEPROOM         ; 0AAE B2D4
         SAP                      ; 0AAF 0810
         JSX     PUNCARDS         ; 0AB0 22E0
KEEPIT   LDX     KEEPAT           ; 0AB1 92D3
         LDW     LINELEN          ; 0AB2 81A2
         STW     *0               ; 0AB3 7800
         CXA                      ; 0AB4 0140
         SUB     ONEHI            ; 0AB5 B2A6
         STW     KEEPTO           ; 0AB6 72D5
         SUB     LINELEN          ; 0AB7 B1A2
         SML     0                ; 0AB8 0080
         STW     CODE             ; 0AB9 7208
         STW     D0AC4            ; 0ABA 72C4
         LDW     LINEADDR         ; 0ABB 82D6
         STW     D0AC0            ; 0ABC 72C0
KEEPWORD LDX     D0AC0            ; 0ABD 92C0
         LDW     *0               ; 0ABE 8800
         IXS     1                ; 0ABF 0401
D0AC0    DATA    X'0000'          ; 0AC0 0000  written by 0ABC 0AC1; read by 0ABD
         STX     D0AC0            ; 0AC1 62C0
         LDX     D0AC4            ; 0AC2 92C4
         IXS     1                ; 0AC3 0401
D0AC4    DATA    X'0000'          ; 0AC4 0000  written by 0ABA 0AC5; read by 0AC2
         STX     D0AC4            ; 0AC5 62C4
         STW     *0               ; 0AC6 7800
         CXA                      ; 0AC7 0140
         CMW     KEEPTO           ; 0AC8 F2D5
         SEQ                      ; 0AC9 0860
         JMP     KEEPWORD         ; 0ACA 12BD
         LDW     *0               ; 0ACB 8800
         CLB     X'20'            ; 0ACC 0720  the card's end mark becomes a blank
         SLLD    1                ; 0ACD 0A31
         LLB     X'A0'            ; 0ACE 06A0
         SNE                      ; 0ACF 0870
         STB     *1               ; 0AD0 3801
         LDX     KEEPRET          ; 0AD1 92A7
         JSX     *0               ; 0AD2 2800
KEEPAT   DATA    X'0000'          ; 0AD3 0000  written by 0AAB 0AE5 0B06; read by 0AB1 0AEB
KEEPROOM DATA    X'0064'          ; 0AD4 0064  read by 0AAE
KEEPTO   DATA    X'0000'          ; 0AD5 0000  written by 0AB6; read by 0AC8
LINEADDR DATA    X'09A3'          ; 0AD6 09A3  read by 0ABB
CMDFILE  DATA    X'020F'          ; 0AD7 020F  unit 1, two words  --  written by 008B
         DATA    X'01F6'          ; 0AD8 01F6
         DATA    X'001B'          ; 0AD9 001B
         DATA    X'0000'          ; 0ADA 0000
         DATA    X'0000'          ; 0ADB 0000
         DATA    X'0000'          ; 0ADC 0000
         DATA    X'0000'          ; 0ADD 0000
         DATA    X'0000'          ; 0ADE 0000
PUNRET   DATA    X'0000'          ; 0ADF 0000  written by 0AE0; read by 0AEC
PUNCARDS STX     PUNRET           ; 0AE0 62DF  pause, punch the cards kept on unit 5, and pause again; the store is empty  --  called by 0935 0AB0
         SML     0                ; 0AE1 0080
         LDW     CODETOP          ; 0AE2 8222
         SML     0                ; 0AE3 0080
         LDX     CODE             ; 0AE4 9208
         STX     KEEPAT           ; 0AE5 62D3
         SML     0                ; 0AE6 0080
         STW     CODE             ; 0AE7 7208
         STW     PUNAT            ; 0AE8 7303
         JSX     OPPAUSE          ; 0AE9 2307
PUNNEXT  LDW     PUNAT            ; 0AEA 8303
         CMW     KEEPAT           ; 0AEB F2D3
         LDX     PUNRET           ; 0AEC 92DF
         SGR                      ; 0AED 0880
         JMP     PUNDONE          ; 0AEE 1304
         CAX                      ; 0AEF 0130
         STW     D0AFC            ; 0AF0 72FC
         SUB     *0               ; 0AF1 B800
         STW     PUNFILE          ; 0AF2 72FB
         SUB     ONEHI            ; 0AF3 B2A6
         STW     PUNAT            ; 0AF4 7303
         JSX     DOIO             ; 0AF5 219D
         DATA    X'8AFB'          ; 0AF6 8AFB  argument 1 of 0AF5; '\n{'
PUNHOLD  LDW     PUNFILE          ; 0AF7 82FB
         SAP                      ; 0AF8 0810
         JMP     PUNHOLD          ; 0AF9 12F7  not run
         JMP     PUNNEXT          ; 0AFA 12EA
PUNFILE  DATA    X'0000'          ; 0AFB 0000  unit 5  --  written by 0AF2; read by 0AF7
D0AFC    DATA    X'0000'          ; 0AFC 0000  written by 0AF0
         DATA    X'005E'          ; 0AFD 005E
         DATA    X'0000'          ; 0AFE 0000
         DATA    X'0000'          ; 0AFF 0000
         DATA    X'0000'          ; 0B00 0000
         DATA    X'0000'          ; 0B01 0000
         DATA    X'0000'          ; 0B02 0000
PUNAT    DATA    X'0000'          ; 0B03 0000  written by 0AE8 0AF4; read by 0AEA
PUNDONE  SML     0                ; 0B04 0080
         LDW     CODE             ; 0B05 8208
         STW     KEEPAT           ; 0B06 72D3
OPPAUSE  SS3                      ; 0B07 08F0  the operator's pause: SENSE 3 up, then down  --  called by 0AE9
         JMP     PAUSEDN          ; 0B08 130A
         JMP     OPPAUSE          ; 0B09 1307  not run
PAUSEDN  SS3                      ; 0B0A 08F0
         JMP     PAUSEDN          ; 0B0B 130A  not run
         JMP     *0               ; 0B0C 1800
; COMMONS: the storage for COMMON, a block behind the symbols, and each name's address in it in the order of the
; statement. The block stays where the first program compiled has it, and the next program's COMMON is laid over it
; from the beginning whatever the names (seen, S and P in FORMS and SET).
COMMONS  IXS     0                ; 0B0D 0400  a subroutine does not set where the program starts
         STW     MAINPROG         ; 0B0E 74FD
         LDW     COMLIST          ; 0B0F 8338
         SAP                      ; 0B10 0810
         JMP     COMDONE          ; 0B11 1332
         LDW     COMSTART         ; 0B12 8335  is there a block yet?
         SML     0                ; 0B13 0080
         LDX     SYMEND           ; 0B14 9209
         STX     SYMWAS           ; 0B15 6334
         SAZ                      ; 0B16 0800
         CAX                      ; 0B17 0130
         STX     COMSTART         ; 0B18 6335
         STX     COMAT            ; 0B19 6336
COMNAME  LDX     COMLIST          ; 0B1A 9338
         LDW     *3               ; 0B1B 8803
         STW     COMLIST          ; 0B1C 7338
         SML     0                ; 0B1D 0080
         STX     SYMBOL           ; 0B1E 620D
         LDW     COMAT            ; 0B1F 8336
         STW     *3               ; 0B20 7803
         SML     1                ; 0B21 0081
         JSX     SIZE             ; 0B22 2413
         ADD     COMAT            ; 0B23 A336
         STW     COMAT            ; 0B24 7336
         LDW     COMLIST          ; 0B25 8338
         SAZ                      ; 0B26 0800
         JMP     COMNAME          ; 0B27 131A
         LDW     COMAT            ; 0B28 8336  past the symbols? then they go on behind the block
         SUB     SYMWAS           ; 0B29 B334
         SAP                      ; 0B2A 0810
         JMP     COMDONE          ; 0B2B 1332
         ORI     SKIPBIT          ; 0B2C C337
         LDX     SYMWAS           ; 0B2D 9334
         STW     *0               ; 0B2E 7800
         LDW     COMAT            ; 0B2F 8336
         SML     0                ; 0B30 0080
         STW     SYMEND           ; 0B31 7209
COMDONE  SML     0                ; 0B32 0080
         JSX     ARRAYS           ; 0B33 21CD
SYMWAS   DATA    X'0000'          ; 0B34 0000  and ENDPASS's place in the table  --  argument 1 of 0B33; written by 0914 091E 0B15; read by 091A 091D 093E 0B29 ...
COMSTART DATA    X'0000'          ; 0B35 0000  argument 2 of 0B33; written by 0082 0B18; read by 0B12
COMAT    DATA    X'0000'          ; 0B36 0000  argument 3 of 0B33; written by 0B19 0B24; read by 0B1F 0B23 0B28 0B2F
SKIPBIT  DATA    X'8000'          ; 0B37 8000  argument 4 of 0B33; LDW 0; read by 0B2C
COMLIST  DATA    X'0000'          ; 0B38 0000  the first name on the list; 8000, no COMMON; 0, done  --  argument 5 of 0B33; written by 009F 0B1C; read by 03BD 0B0F 0B1A 0B25
PRERRS   LDW     ERRSTART         ; 0B39 8346  at END: the errors kept  --  called by 0931
         STW     ERRCODE          ; 0B3A 7246
PRERNEXT LDW     ERRCODE          ; 0B3B 8246
         CMW     ERREND           ; 0B3C F20C
         SEQ                      ; 0B3D 0860
         JMP     PRERONE          ; 0B3E 1341
         SML     0                ; 0B3F 0080
         JMP     COMMAND          ; 0B40 1089
PRERONE  CAX                      ; 0B41 0130
         LDW     *1               ; 0B42 8801
         STW     LINE             ; 0B43 71A3
         LDW     *0               ; 0B44 8800
         IXS     2                ; 0B45 0402
ERRSTART DATA    X'0A4F'          ; 0B46 0A4F  read by 008F 0B39
         STX     ERRCODE          ; 0B47 6246
         JSX     PRERR            ; 0B48 21D9
         JMP     PRERNEXT         ; 0B49 133B
PUNBRET  DATA    X'0000'          ; 0B4A 0000  written by 0B4B; read by 0B75
; PUNCH, first word, last word: a block of core on unit 5 as PTIOS's loader reads one, two records: the address,
; then the words and behind them their checksum, which is put in core in the word after the last.
PUNCH    STX     PUNBRET          ; 0B4B 634A  called by 00CC 00D5
         LDW     *0               ; 0B4C 8800
         STW     WORDFILE         ; 0B4D 737F
         LDW     *1               ; 0B4E 8801
         STW     REMAIN           ; 0B4F 710D
         SUB     *0               ; 0B50 B800
         ADD     ONEHI            ; 0B51 A2A6
         STW     WORDCNT          ; 0B52 7387
         SLL     1                ; 0B53 0A11
         SUB     DIVCOUNT         ; 0B54 B10A
         STW     BYTECNT          ; 0B55 7389
         CLR                      ; 0B56 0100
         STW     SUM              ; 0B57 738A
         LDX     *0               ; 0B58 9800
         SLLD    1                ; 0B59 0A31
SUMBYTE  CLR                      ; 0B5A 0100  add the bytes up
         LDB     *0               ; 0B5B 5800
         ADD     SUM              ; 0B5C A38A
         STW     SUM              ; 0B5D 738A
         IXS     1                ; 0B5E 0401
         SLL     0                ; 0B5F 0A10  not run
         LDW     BYTECNT          ; 0B60 8389
         SUB     ONEHI            ; 0B61 B2A6
         STW     BYTECNT          ; 0B62 7389
         SAZ                      ; 0B63 0800
         JMP     SUMBYTE          ; 0B64 135A
         LDW     SUM              ; 0B65 838A  and fold the sum into eight bits
         SRL     8                ; 0B66 0A08
         ADD     SUM              ; 0B67 A38A
         AND     LOWBYTE          ; 0B68 E38B
         LDX     REMAIN           ; 0B69 910D
         STW     *0               ; 0B6A 7800
         JSX     DOIO             ; 0B6B 219D
         DATA    X'8B77'          ; 0B6C 8B77  argument 1 of 0B6B; LDW *X'377'
ADDRWAIT LDW     ADDRFILE         ; 0B6D 8377
         SAP                      ; 0B6E 0810
         JMP     ADDRWAIT         ; 0B6F 136D  not run
         JSX     DOIO             ; 0B70 219D
         DATA    X'8B7F'          ; 0B71 8B7F  argument 1 of 0B70; LDW *X'37F'
WORDWAIT LDW     WORDFILE         ; 0B72 837F
         SAP                      ; 0B73 0810
         JMP     WORDWAIT         ; 0B74 1372  not run
         LDX     PUNBRET          ; 0B75 934A
         JSX     *2               ; 0B76 2802
ADDRFILE DATA    X'0B7F'          ; 0B77 0B7F  read by 0B6D
         DATA    X'81F5'          ; 0B78 81F5  LDW X'1F5'
         DATA    X'005E'          ; 0B79 005E
         DATA    X'0000'          ; 0B7A 0000
         DATA    X'0000'          ; 0B7B 0000
         DATA    X'0000'          ; 0B7C 0000
         DATA    X'0000'          ; 0B7D 0000
         DATA    X'0000'          ; 0B7E 0000
WORDFILE DATA    X'0000'          ; 0B7F 0000  written by 0B4D; read by 0B72
         DATA    X'8B87'          ; 0B80 8B87  LDW *X'387'
         DATA    X'005E'          ; 0B81 005E
         DATA    X'0000'          ; 0B82 0000
         DATA    X'0000'          ; 0B83 0000
         DATA    X'0000'          ; 0B84 0000
         DATA    X'0000'          ; 0B85 0000
         DATA    X'0000'          ; 0B86 0000
WORDCNT  DATA    X'0000'          ; 0B87 0000  written by 0B52
         DATA    X'0B87'          ; 0B88 0B87
BYTECNT  DATA    X'0000'          ; 0B89 0000  written by 0B55 0B62; read by 0B60
SUM      DATA    X'0000'          ; 0B8A 0000  written by 0B57 0B5D; read by 0B5C 0B65 0B67
LOWBYTE  DATA    X'00FF'          ; 0B8B 00FF  read by 0B68
         DATA    X'0000'          ; 0B8C 0000
         DATA    X'0000'          ; 0B8D 0000
         DATA    X'0000'          ; 0B8E 0000
         DATA    X'0000'          ; 0B8F 0000
         DATA    X'0000'          ; 0B90 0000
         DATA    X'0000'          ; 0B91 0000
         DATA    X'0000'          ; 0B92 0000
         DATA    X'0000'          ; 0B93 0000
         DATA    X'0000'          ; 0B94 0000
         DATA    X'0000'          ; 0B95 0000
         DATA    X'0000'          ; 0B96 0000
         DATA    X'0000'          ; 0B97 0000
         DATA    X'0000'          ; 0B98 0000
         DATA    X'0000'          ; 0B99 0000
         DATA    X'0000'          ; 0B9A 0000
         DATA    X'0000'          ; 0B9B 0000
         DATA    X'0000'          ; 0B9C 0000
         DATA    X'0000'          ; 0B9D 0000
         DATA    X'0000'          ; 0B9E 0000
         DATA    X'0000'          ; 0B9F 0000
         DATA    X'0000'          ; 0BA0 0000
         DATA    X'0000'          ; 0BA1 0000
         DATA    X'0000'          ; 0BA2 0000
         DATA    X'0000'          ; 0BA3 0000
         DATA    X'0000'          ; 0BA4 0000
         DATA    X'0000'          ; 0BA5 0000
         DATA    X'0000'          ; 0BA6 0000
         DATA    X'0000'          ; 0BA7 0000
         DATA    X'0000'          ; 0BA8 0000
         DATA    X'0000'          ; 0BA9 0000
         DATA    X'0000'          ; 0BAA 0000
         DATA    X'0000'          ; 0BAB 0000
         DATA    X'0000'          ; 0BAC 0000
         DATA    X'0000'          ; 0BAD 0000
         DATA    X'0000'          ; 0BAE 0000
         DATA    X'0000'          ; 0BAF 0000
         DATA    X'0000'          ; 0BB0 0000
         DATA    X'0000'          ; 0BB1 0000
         DATA    X'0000'          ; 0BB2 0000
         DATA    X'0000'          ; 0BB3 0000
         DATA    X'0000'          ; 0BB4 0000
         DATA    X'0000'          ; 0BB5 0000
         DATA    X'0000'          ; 0BB6 0000
         DATA    X'0000'          ; 0BB7 0000
         DATA    X'0000'          ; 0BB8 0000
         DATA    X'0000'          ; 0BB9 0000
         DATA    X'0000'          ; 0BBA 0000
         DATA    X'0000'          ; 0BBB 0000
         DATA    X'0000'          ; 0BBC 0000
         DATA    X'0000'          ; 0BBD 0000
         DATA    X'0000'          ; 0BBE 0000
         DATA    X'0000'          ; 0BBF 0000
         DATA    X'0000'          ; 0BC0 0000
         DATA    X'0000'          ; 0BC1 0000
         DATA    X'0000'          ; 0BC2 0000
         DATA    X'0000'          ; 0BC3 0000
         DATA    X'0000'          ; 0BC4 0000
         DATA    X'0000'          ; 0BC5 0000
         DATA    X'0000'          ; 0BC6 0000
         DATA    X'0000'          ; 0BC7 0000
         DATA    X'0000'          ; 0BC8 0000
         DATA    X'0000'          ; 0BC9 0000
         DATA    X'0000'          ; 0BCA 0000
         DATA    X'0000'          ; 0BCB 0000
         DATA    X'0000'          ; 0BCC 0000
         DATA    X'0000'          ; 0BCD 0000
         DATA    X'0000'          ; 0BCE 0000
         DATA    X'0000'          ; 0BCF 0000
         DATA    X'0000'          ; 0BD0 0000
         DATA    X'0000'          ; 0BD1 0000
         DATA    X'0000'          ; 0BD2 0000
         DATA    X'0000'          ; 0BD3 0000
         DATA    X'0000'          ; 0BD4 0000
         DATA    X'0000'          ; 0BD5 0000
         DATA    X'0000'          ; 0BD6 0000
         DATA    X'0000'          ; 0BD7 0000
         DATA    X'0000'          ; 0BD8 0000
         DATA    X'0000'          ; 0BD9 0000
         DATA    X'0000'          ; 0BDA 0000
         DATA    X'0000'          ; 0BDB 0000
         DATA    X'0000'          ; 0BDC 0000
         DATA    X'0000'          ; 0BDD 0000
         DATA    X'0000'          ; 0BDE 0000
         DATA    X'0000'          ; 0BDF 0000
         DATA    X'0000'          ; 0BE0 0000
         DATA    X'0000'          ; 0BE1 0000
         DATA    X'0000'          ; 0BE2 0000
         DATA    X'0000'          ; 0BE3 0000
         DATA    X'0000'          ; 0BE4 0000
         DATA    X'0000'          ; 0BE5 0000
         DATA    X'0000'          ; 0BE6 0000
         DATA    X'0000'          ; 0BE7 0000
         DATA    X'0000'          ; 0BE8 0000
         DATA    X'0000'          ; 0BE9 0000
         DATA    X'0000'          ; 0BEA 0000
         DATA    X'0000'          ; 0BEB 0000
         DATA    X'0000'          ; 0BEC 0000
         DATA    X'0000'          ; 0BED 0000
         DATA    X'0000'          ; 0BEE 0000
         DATA    X'0000'          ; 0BEF 0000
         DATA    X'0000'          ; 0BF0 0000
         DATA    X'0000'          ; 0BF1 0000
         DATA    X'0000'          ; 0BF2 0000
         DATA    X'0000'          ; 0BF3 0000
         DATA    X'0000'          ; 0BF4 0000
         DATA    X'0000'          ; 0BF5 0000
         DATA    X'0000'          ; 0BF6 0000
         DATA    X'0000'          ; 0BF7 0000
         DATA    X'0000'          ; 0BF8 0000
         DATA    X'0000'          ; 0BF9 0000
         DATA    X'0000'          ; 0BFA 0000
         DATA    X'0000'          ; 0BFB 0000
         DATA    X'0000'          ; 0BFC 0000
         DATA    X'0000'          ; 0BFD 0000
         DATA    X'0000'          ; 0BFE 0000
         DATA    X'0000'          ; 0BFF 0000
         DATA    X'0000'          ; 0C00 0000
         DATA    X'0000'          ; 0C01 0000
         DATA    X'0000'          ; 0C02 0000
         DATA    X'0000'          ; 0C03 0000
         DATA    X'0000'          ; 0C04 0000
         DATA    X'0000'          ; 0C05 0000
         DATA    X'0000'          ; 0C06 0000
         DATA    X'0000'          ; 0C07 0000
         DATA    X'0000'          ; 0C08 0000
         DATA    X'0000'          ; 0C09 0000
         DATA    X'0000'          ; 0C0A 0000
         DATA    X'0000'          ; 0C0B 0000
         DATA    X'0000'          ; 0C0C 0000
         DATA    X'0000'          ; 0C0D 0000
         DATA    X'0000'          ; 0C0E 0000
         DATA    X'0000'          ; 0C0F 0000
         DATA    X'0000'          ; 0C10 0000
         DATA    X'0000'          ; 0C11 0000
         DATA    X'0000'          ; 0C12 0000
         DATA    X'0000'          ; 0C13 0000
         DATA    X'0000'          ; 0C14 0000
         DATA    X'0000'          ; 0C15 0000
         DATA    X'0000'          ; 0C16 0000
         DATA    X'0000'          ; 0C17 0000
         DATA    X'0000'          ; 0C18 0000
         DATA    X'0000'          ; 0C19 0000
         DATA    X'0000'          ; 0C1A 0000
         DATA    X'0000'          ; 0C1B 0000
         DATA    X'0000'          ; 0C1C 0000
         DATA    X'0000'          ; 0C1D 0000
         DATA    X'0000'          ; 0C1E 0000
         DATA    X'0000'          ; 0C1F 0000
         DATA    X'0000'          ; 0C20 0000
         DATA    X'0000'          ; 0C21 0000
         DATA    X'0000'          ; 0C22 0000
         DATA    X'0000'          ; 0C23 0000
         DATA    X'0000'          ; 0C24 0000
         DATA    X'0000'          ; 0C25 0000
         DATA    X'0000'          ; 0C26 0000
         DATA    X'0000'          ; 0C27 0000
         DATA    X'0000'          ; 0C28 0000
         DATA    X'0000'          ; 0C29 0000
         DATA    X'0000'          ; 0C2A 0000
         DATA    X'0000'          ; 0C2B 0000
         DATA    X'0000'          ; 0C2C 0000
         DATA    X'0000'          ; 0C2D 0000
         DATA    X'0000'          ; 0C2E 0000
         DATA    X'0000'          ; 0C2F 0000
         DATA    X'0000'          ; 0C30 0000
         DATA    X'0000'          ; 0C31 0000
         DATA    X'0000'          ; 0C32 0000
         DATA    X'0000'          ; 0C33 0000
         DATA    X'0000'          ; 0C34 0000
         DATA    X'0000'          ; 0C35 0000
         DATA    X'0000'          ; 0C36 0000
         DATA    X'0000'          ; 0C37 0000
         DATA    X'0000'          ; 0C38 0000
         DATA    X'0000'          ; 0C39 0000
         DATA    X'0000'          ; 0C3A 0000
         DATA    X'0000'          ; 0C3B 0000
         DATA    X'0000'          ; 0C3C 0000
         DATA    X'0000'          ; 0C3D 0000
         DATA    X'0000'          ; 0C3E 0000
         DATA    X'0000'          ; 0C3F 0000
         DATA    X'0000'          ; 0C40 0000
         DATA    X'0000'          ; 0C41 0000
         DATA    X'0000'          ; 0C42 0000
         DATA    X'0000'          ; 0C43 0000
         DATA    X'0000'          ; 0C44 0000
         DATA    X'0000'          ; 0C45 0000
         DATA    X'0000'          ; 0C46 0000
         DATA    X'0000'          ; 0C47 0000
         DATA    X'0000'          ; 0C48 0000
         DATA    X'0000'          ; 0C49 0000
         DATA    X'0000'          ; 0C4A 0000
         DATA    X'0000'          ; 0C4B 0000
         DATA    X'0000'          ; 0C4C 0000
         DATA    X'0000'          ; 0C4D 0000
         DATA    X'0000'          ; 0C4E 0000
         DATA    X'0000'          ; 0C4F 0000
         DATA    X'0000'          ; 0C50 0000
         DATA    X'0000'          ; 0C51 0000
         DATA    X'0000'          ; 0C52 0000
         DATA    X'0000'          ; 0C53 0000
         DATA    X'0000'          ; 0C54 0000
         DATA    X'0000'          ; 0C55 0000
         DATA    X'0000'          ; 0C56 0000
         DATA    X'0000'          ; 0C57 0000
         DATA    X'0000'          ; 0C58 0000
         DATA    X'0000'          ; 0C59 0000
         DATA    X'0000'          ; 0C5A 0000
         DATA    X'0000'          ; 0C5B 0000
         DATA    X'0000'          ; 0C5C 0000
         DATA    X'0000'          ; 0C5D 0000
         DATA    X'0000'          ; 0C5E 0000
         DATA    X'0000'          ; 0C5F 0000
         DATA    X'0000'          ; 0C60 0000
         DATA    X'0000'          ; 0C61 0000
         DATA    X'0000'          ; 0C62 0000
         DATA    X'0000'          ; 0C63 0000
         DATA    X'0000'          ; 0C64 0000
         DATA    X'0000'          ; 0C65 0000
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
         DATA    X'0000'          ; 0CA7 0000
         DATA    X'0000'          ; 0CA8 0000
         DATA    X'0000'          ; 0CA9 0000
         DATA    X'0000'          ; 0CAA 0000
         DATA    X'0000'          ; 0CAB 0000
         DATA    X'0000'          ; 0CAC 0000
         DATA    X'0000'          ; 0CAD 0000
         DATA    X'0000'          ; 0CAE 0000
         DATA    X'0000'          ; 0CAF 0000
         DATA    X'0000'          ; 0CB0 0000
         DATA    X'0000'          ; 0CB1 0000
         DATA    X'0000'          ; 0CB2 0000
         DATA    X'0000'          ; 0CB3 0000
         DATA    X'0000'          ; 0CB4 0000
         DATA    X'0000'          ; 0CB5 0000
         DATA    X'0000'          ; 0CB6 0000
         DATA    X'0000'          ; 0CB7 0000
         DATA    X'0000'          ; 0CB8 0000
         DATA    X'0000'          ; 0CB9 0000
         DATA    X'0000'          ; 0CBA 0000
         DATA    X'0000'          ; 0CBB 0000
         DATA    X'0000'          ; 0CBC 0000
         DATA    X'0000'          ; 0CBD 0000
         DATA    X'0000'          ; 0CBE 0000
         DATA    X'0000'          ; 0CBF 0000
         DATA    X'0000'          ; 0CC0 0000
         DATA    X'0000'          ; 0CC1 0000
         DATA    X'0000'          ; 0CC2 0000
         DATA    X'0000'          ; 0CC3 0000
         DATA    X'0000'          ; 0CC4 0000
         DATA    X'0000'          ; 0CC5 0000
         DATA    X'0000'          ; 0CC6 0000
         DATA    X'0000'          ; 0CC7 0000
         DATA    X'0000'          ; 0CC8 0000
         DATA    X'0000'          ; 0CC9 0000
         DATA    X'0000'          ; 0CCA 0000
         DATA    X'0000'          ; 0CCB 0000
         DATA    X'0000'          ; 0CCC 0000
         DATA    X'0000'          ; 0CCD 0000
         DATA    X'0000'          ; 0CCE 0000
         DATA    X'0000'          ; 0CCF 0000
         DATA    X'0000'          ; 0CD0 0000
         DATA    X'0000'          ; 0CD1 0000
         DATA    X'0000'          ; 0CD2 0000
         DATA    X'0000'          ; 0CD3 0000
         DATA    X'0000'          ; 0CD4 0000
         DATA    X'0000'          ; 0CD5 0000
         DATA    X'0000'          ; 0CD6 0000
         DATA    X'0000'          ; 0CD7 0000
         DATA    X'0000'          ; 0CD8 0000
         DATA    X'0000'          ; 0CD9 0000
         DATA    X'0000'          ; 0CDA 0000
         DATA    X'0000'          ; 0CDB 0000
         DATA    X'0000'          ; 0CDC 0000
         DATA    X'0000'          ; 0CDD 0000
         DATA    X'0000'          ; 0CDE 0000
         DATA    X'0000'          ; 0CDF 0000
         DATA    X'0000'          ; 0CE0 0000
         DATA    X'0000'          ; 0CE1 0000
         DATA    X'0000'          ; 0CE2 0000
         DATA    X'0000'          ; 0CE3 0000
         DATA    X'0000'          ; 0CE4 0000
         DATA    X'0000'          ; 0CE5 0000
         DATA    X'0000'          ; 0CE6 0000
         DATA    X'0000'          ; 0CE7 0000
         DATA    X'0000'          ; 0CE8 0000
         DATA    X'0000'          ; 0CE9 0000
         DATA    X'0000'          ; 0CEA 0000
         DATA    X'0000'          ; 0CEB 0000
         DATA    X'0000'          ; 0CEC 0000
         DATA    X'0000'          ; 0CED 0000
         DATA    X'0000'          ; 0CEE 0000
         DATA    X'0000'          ; 0CEF 0000
         DATA    X'0000'          ; 0CF0 0000
         DATA    X'0000'          ; 0CF1 0000
         DATA    X'0000'          ; 0CF2 0000
         DATA    X'0000'          ; 0CF3 0000
         DATA    X'0000'          ; 0CF4 0000
         DATA    X'0000'          ; 0CF5 0000
         DATA    X'0000'          ; 0CF6 0000
         DATA    X'0000'          ; 0CF7 0000
         DATA    X'0000'          ; 0CF8 0000
         DATA    X'0000'          ; 0CF9 0000
         DATA    X'0000'          ; 0CFA 0000
         DATA    X'0000'          ; 0CFB 0000
         DATA    X'0000'          ; 0CFC 0000
; What is compiled starts here and goes up, and B punches it from here. It is past the library's last word, 0CF6,
; so loading the library leaves it alone.
MAINPROG DATA    X'0000'          ; 0CFD 0000  where the main program's code starts  --  written by 0B0E
         DATA    X'2101'          ; 0CFE 2101  the integer 1, for a DO without a step  --  CONST1: JSX X'101'
         DATA    X'0001'          ; 0CFF 0001
         DATA    X'2101'          ; 0D00 2101  the integer 3, PRINT's unit  --  CONST3: JSX X'101'
         DATA    X'0003'          ; 0D01 0003
         DATA    X'0000'          ; 0D02 0000  the program's own symbols  --  FREE:
         DATA    X'0000'          ; 0D03 0000
         DATA    X'00E7'          ; 0D04 00E7
         END
