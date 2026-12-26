; SYM I/PREP, the one-pass assembler, DN 390470 (7/10/70)
;
; Written by tools/dis703.py. A line marked "not run" is an
; instruction only by being reached from one that ran.

         ORG     X'05B0'
; The names are ours; Raytheon's are not known. What is said of the program was read from its code,
; and "(seen)" marks what a run was seen to do.
;
; How it goes. DIRECT asks for a directive. SA and S (a blank) come to NEXTCARD, once round for each card:
; READCARD reads it, LABFIELD takes its label, and OPFIELD looks its operation up in OPTABLE and goes to the
; routine for its class, or to EXTCALL if it is not there. Those routines read the operand with EXPR, build the
; word in VALUE, and leave it to PUTWORD, which lists it and stores it. There is one pass, and nothing is
; punched before END: the object collects in core from X'16' up while the symbol table grows down from X'5AF'.
; A name used before it is defined holds a chain through the words that want it, which RESOLVE fills when the
; name turns up. DOEND prints the names still undefined, then LIST prints the program and PUNCHOUT punches it.
; PREP assembles the same way for the sake of the errors, and keeps the cards and not the words.
;
; What is where. 05B0 the listing, 0608 PREP's store and punch, 06D9 the driver for the teletype, reader and
; punch, 0785 devices, the operator's pause and the bootstrap; from 0800, the other 2K page, 0829 the ways into
; the first one, 0835 directives, 085D cards, 08A4 scanning, 0926 operations, 098F symbols, 09BA expressions,
; 0A99 on the operations' routines, with 0ACD forward references, 0B98 names on the tape, 0C56 the location and
; errors among them, 0D65 END and the object tape, 0EB4 printing in hexadecimal, 0F07 the operations' table.
;
; A routine called by JSX keeps its return address in a cell of its own, in front of it, and goes back through
; it by JSX *0: JMP would do. One that answers yes or no comes back to the word behind the call for one and
; to the word after that for the other. IXS skips when the index comes out positive, and often the word it
; skips is used for a cell.
;
; LIST: pause 1, then the program from core, a line to a word: its address, the word, and the label, if one
; has that address (seen). SENSE 0 up stops it, or keeps it from starting (seen).
LIST     JSX     PAUSE            ; 05B0 27B7  pause 1: the assembly is done, the listing next  --  called by 0D84
         DATA    X'8001'          ; 05B1 8001  argument 1 of 05B0; LDW 1
         LDW     D06CE            ; 05B2 86CE  absolute: a word at a time from X'16'
         STB     LISTSTEP+1       ; 05B3 33A3
         LLB     X'16'            ; 05B4 0616
         STW     LISTPTR          ; 05B5 75D2
         SML     2                ; 05B6 0082
         LDW     ABSOLUTE         ; 05B7 8024
         SAZ                      ; 05B8 0800
         JMP     J05C0            ; 05B9 15C0
         LLB     3                ; 05BA 0603  relocatable: past the SIZE pair, and each word has its loader code in front
         SML     3                ; 05BB 0083
         ADD     SIZEAT           ; 05BC A5AC
         STW     LISTPTR          ; 05BD 75D2
         LLB     2                ; 05BE 0602
         STB     LISTSTEP+1       ; 05BF 33A3
J05C0    SML     3                ; 05C0 0083  LOC counts the listing's lines, and is put back after
         LDW     LOC              ; 05C1 846D
         STW     LASTLOC          ; 05C2 7604
         SML     3                ; 05C3 0083
         LDW     ORIGIN           ; 05C4 85AA
LISTNEXT SML     3                ; 05C5 0083
         STW     LOC              ; 05C6 746D
         CMW     LASTLOC          ; 05C7 F604
         SEQ                      ; 05C8 0860
         JMP     LISTWORD         ; 05C9 15D3
LISTDONE LDW     LASTLOC          ; 05CA 8604  pause 2: ready the punch
         SML     3                ; 05CB 0083
         STW     LOC              ; 05CC 746D
         JSX     PAUSE            ; 05CD 27B7
         DATA    X'8002'          ; 05CE 8002  argument 1 of 05CD; LDW 2
         SML     3                ; 05CF 0083
         JMP     PUNCHOUT         ; 05D0 1585
LISTSTEP DATA    X'0000'          ; 05D1 0000  core words to a listed word: 1, or 2 in a relocatable program  --  written by 05B3 05BF; read by 05FE
LISTPTR  DATA    X'0000'          ; 05D2 0000  the next word in core  --  written by 05B5 05BD 05FF; read by 05D3 05FD
LISTWORD LDX     LISTPTR          ; 05D3 95D2
         LDW     *0               ; 05D4 8800
         SML     2                ; 05D5 0082
         STW     VALUE            ; 05D6 701F
         SS0                      ; 05D7 08C0  SENSE 0 up: no more listing
         JMP     LISTDONE         ; 05D8 15CA
         SML     3                ; 05D9 0083
         JSX     HEXVALUE         ; 05DA 26CA
         SML     3                ; 05DB 0083
         JSX     HEXLOC           ; 05DC 26B4
         JSX     PRINT            ; 05DD 26D9
         DATA    X'0EC0'          ; 05DE 0EC0  argument 1 of 05DD
         DATA    X'800E'          ; 05DF 800E  argument 2 of 05DD; LDW X'E'
J05E0    SML     2                ; 05E0 0082
         LDW     SYMTOP           ; 05E1 8026
         SML     2                ; 05E2 0082
         STW     SYMNOW           ; 05E3 73E0
LISTSYM  SML     2                ; 05E4 0082  is there a label here? every symbol is looked at
         JSX     NEXTSYM          ; 05E5 23D5
         JMP     LISTLF           ; 05E6 15FA
         CAX                      ; 05E7 0130
         LDW     *3               ; 05E8 8803
         SML     3                ; 05E9 0083
         CMW     LOC              ; 05EA F46D
         SEQ                      ; 05EB 0860
         JMP     LISTSYM          ; 05EC 15E4
         LDW     *2               ; 05ED 8802
         SML     2                ; 05EE 0082
         AND     FLABEL           ; 05EF E014
         SAZ                      ; 05F0 0800
         JMP     LISTLAB          ; 05F1 15F3
         JMP     LISTSYM          ; 05F2 15E4
LISTLAB  LDW     *0               ; 05F3 8800
         STW     LISTNAM1         ; 05F4 7606
         LDW     *1               ; 05F5 8801
         STW     LISTNAM2         ; 05F6 7607
         JSX     PRINT            ; 05F7 26D9
         DATA    X'0605'          ; 05F8 0605  argument 1 of 05F7
         DATA    X'8006'          ; 05F9 8006  argument 2 of 05F7; LDW 6
LISTLF   JSX     PRINT            ; 05FA 26D9
         DATA    X'0EC7'          ; 05FB 0EC7  argument 1 of 05FA
         DATA    X'8001'          ; 05FC 8001  argument 2 of 05FA; LDW 1
J05FD    LDW     LISTPTR          ; 05FD 85D2
         ADD     LISTSTEP         ; 05FE A5D1
         STW     LISTPTR          ; 05FF 75D2
         SML     3                ; 0600 0083
         LDW     LOC              ; 0601 846D
         ADD     D06CE            ; 0602 A6CE
         JMP     LISTNEXT         ; 0603 15C5
LASTLOC  DATA    X'0000'          ; 0604 0000  LOC as the assembly left it  --  written by 05C2; read by 05C7 05CA
         DATA    X'A0A0'          ; 0605 A0A0  two blanks and the label, for PRINT  --  '  '
LISTNAM1 DATA    X'0000'          ; 0606 0000  written by 05F4
LISTNAM2 DATA    X'0000'          ; 0607 0000  written by 05F6
; PREPCARD: keep the card just assembled, for PREP. Each goes behind the last from X'16' up, its length in
; words in front. A card with an error never comes here, so it is not on the tape (seen). When there is no room
; above the symbol table, the cards so far are punched first (seen).
PREPCARD LDW     D061F            ; 0608 861F  the words read: 61 less what was left of the 60 characters, halved
         SUB     CARDLEFT         ; 0609 B620
         SRL     1                ; 060A 0A01
         STW     CARDLEFT         ; 060B 7620
         ADD     PREPPTR          ; 060C A619
         SML     2                ; 060D 0082
         SUB     SYMFREE          ; 060E B003
         SAM                      ; 060F 0820
         JMP     PREPPUN          ; 0610 1625
PREPKEEP LDW     CARDLEFT         ; 0611 8620
         SML     3                ; 0612 0083
         STW     CARDHEAD         ; 0613 75EB
         ADD     D06CE            ; 0614 A6CE
         STW     PREPTO           ; 0615 7617
         JSX     MOVE             ; 0616 26AB
PREPTO   DATA    X'0000'          ; 0617 0000  argument 1 of 0616; written by 0615; read by 061B
         DATA    X'0DEB'          ; 0618 0DEB  argument 2 of 0616
PREPPTR  DATA    X'8000'          ; 0619 8000  where the next card goes  --  argument 3 of 0616; LDW 0; written by 061C 0663 087C; read by 060C 061A 0659
         LDW     PREPPTR          ; 061A 8619
         ADD     PREPTO           ; 061B A617
         STW     PREPPTR          ; 061C 7619
         SML     2                ; 061D 0082
         JMP     CARD             ; 061E 1060
D061F    DATA    X'003D'          ; 061F 003D  61  --  read by 0608
CARDLEFT DATA    X'0000'          ; 0620 0000  the characters of the card that were not typed; then its length in words  --  written by 060B 0DE5; read by 0609 0611
D0621    DATA    X'001E'          ; 0621 001E  30, the END card's length in characters  --  read by 0671
BLANKS2  DATA    X'A0A0'          ; 0622 A0A0  '  '; read by 062E 06B0
PREPBEG  DATA    X'0000'          ; 0623 0000  where the first card went  --  written by 087E; read by 0631 0662
; PREPEND: END under PREP. Pause 2, then the source tape (seen): 120 blank frames, and for each card a carriage
; return, three blank frames, the number of the card before in three places, a blank, a line feed and the card.
; SYM I and the editor read from a line feed to a carriage return, so the number is for the eye. The END card
; goes last, 30 characters of it, then a return, a BELL and pause 3.
PREPEND  STX     ATEND            ; 0624 66A6
PREPPUN  JSX     PAUSE            ; 0625 27B7  pause 2: ready the punch
         DATA    X'8002'          ; 0626 8002  argument 1 of 0625; LDW 2
         LDW     LEADDONE         ; 0627 86A7  the leader is punched once, whatever number of batches follow
         SAZ                      ; 0628 0800
         JMP     PREPOUT          ; 0629 1631
         STX     LEADDONE         ; 062A 66A7
         STW     CARDNUM          ; 062B 76A4
         SML     3                ; 062C 0083
         JSX     LEADER           ; 062D 25AF
         LDW     BLANKS2          ; 062E 8622  no number behind the return in front of the first card
         STW     PREPDIG2         ; 062F 7684
         STB     PREPDIG1+1       ; 0630 3507
PREPOUT  LDW     PREPBEG          ; 0631 8623
         STW     PREPFROM         ; 0632 7641
         CAX                      ; 0633 0130
PREPNEXT LDW     *0               ; 0634 8800  the card's length, then its words, into PREPREC
         STW     PREPLEN          ; 0635 7640
         SLA     1                ; 0636 0911
         ADD     D06A8            ; 0637 A6A8  eight frames more: the blanks, the number and the line feed
         STW     PREPCNT          ; 0638 7645
         JSX     PUNCH            ; 0639 274B
         DATA    X'07E6'          ; 063A 07E6  argument 1 of 0639
         DATA    X'8001'          ; 063B 8001  argument 2 of 0639; LDW 1
J063C    LDW     PREPFROM         ; 063C 8641
         ADD     D06CE            ; 063D A6CE
         STW     PREPFROM         ; 063E 7641  past the length
         JSX     MOVE             ; 063F 26AB
PREPLEN  DATA    X'0000'          ; 0640 0000  argument 1 of 063F; written by 0635; read by 0655
PREPFROM DATA    X'0000'          ; 0641 0000  argument 2 of 063F; written by 0632 063E 0657; read by 063C 0656
         DATA    X'8686'          ; 0642 8686  argument 3 of 063F; LDW X'686'
PREPPUT  JSX     PUNCH            ; 0643 274B
         DATA    X'0682'          ; 0644 0682  argument 1 of 0643
PREPCNT  DATA    X'8000'          ; 0645 8000  argument 2 of 0643; LDW 0; written by 0638 0672
PREPNUM  LDW     CARDNUM          ; 0646 86A4  count it, and put the number in PREPREC for the next
         ADD     D06CE            ; 0647 A6CE
         STW     CARDNUM          ; 0648 76A4
         JSX     DIGIT            ; 0649 26AD
UNITS    DATA    X'0000'          ; 064A 0000  argument 1 of 0649; read by 0653
J064B    JSX     DIGIT            ; 064B 26AD
TENS     DATA    X'0000'          ; 064C 0000  argument 1 of 064B; read by 0651
J064D    JSX     DIGIT            ; 064D 26AD
HUNDREDS DATA    X'0000'          ; 064E 0000  argument 1 of 064D; read by 064F
J064F    LDB     HUNDREDS+1       ; 064F 549D
         STB     PREPDIG1+1       ; 0650 3507
         LDB     TENS+1           ; 0651 5499
         STB     PREPDIG2         ; 0652 3508
         LDB     UNITS+1          ; 0653 5495
         STB     PREPDIG2+1       ; 0654 3509
         LDW     PREPLEN          ; 0655 8640  on to the next card
         ADD     PREPFROM         ; 0656 A641
         STW     PREPFROM         ; 0657 7641
         CAX                      ; 0658 0130
         SUB     PREPPTR          ; 0659 B619
         SAP                      ; 065A 0810
         JMP     PREPNEXT         ; 065B 1634
         LDW     ATEND            ; 065C 86A6  a full store, or END?
         SAZ                      ; 065D 0800
         JMP     PREPTAIL         ; 065E 1665
         JSX     PAUSE            ; 065F 27B7  pause 3, the batch punched; the store starts over with the card that did not fit
         DATA    X'8003'          ; 0660 8003  argument 1 of 065F; LDW 3
         DOT     12,3             ; 0661 03C3
         LDW     PREPBEG          ; 0662 8623
         STW     PREPPTR          ; 0663 7619
         JMP     PREPKEEP         ; 0664 1611
PREPTAIL JSX     PUNCH            ; 0665 274B
         DATA    X'07E6'          ; 0666 07E6  argument 1 of 0665
         DATA    X'8001'          ; 0667 8001  argument 2 of 0665; LDW 1
PREPLAST LDW     ENDTIMES         ; 0668 86A5  -2 to -1 on the first time round: punch END; to 0 on the second: done
         ADD     D06CE            ; 0669 A6CE
         STW     ENDTIMES         ; 066A 76A5
         SAM                      ; 066B 0820
         JMP     PREPBELL         ; 066C 1674
         JSX     MOVE             ; 066D 26AB
         DATA    X'001E'          ; 066E 001E  argument 1 of 066D
         DATA    X'0DEC'          ; 066F 0DEC  argument 2 of 066D
         DATA    X'8686'          ; 0670 8686  argument 3 of 066D; LDW X'686'
         LDW     D0621            ; 0671 8621
         STW     PREPCNT          ; 0672 7645
         JMP     PREPPUT          ; 0673 1643
PREPBELL JSX     PUNCH            ; 0674 274B
         DATA    X'06AA'          ; 0675 06AA  argument 1 of 0674
         DATA    X'8002'          ; 0676 8002  argument 2 of 0674; LDW 2
J0677    SML     3                ; 0677 0083  pause 3, and to DIRECT
         JSX     LEADER           ; 0678 25AF
         JSX     PAUSE            ; 0679 27B7
         DATA    X'8003'          ; 067A 8003  argument 1 of 0679; LDW 3
         DOT     12,3             ; 067B 03C3
         CLR                      ; 067C 0100
         STW     ATEND            ; 067D 76A6
         LDW     D06A9            ; 067E 86A9
         STW     ENDTIMES         ; 067F 76A5
         SML     2                ; 0680 0082
         JMP     DIRECT           ; 0681 1035
         DATA    X'0000'          ; 0682 0000  a card as it is punched: three blanks, three digits, a blank, a line feed and the text  --  PREPREC:
PREPDIG1 DATA    X'0000'          ; 0683 0000  written by 0630 0650
PREPDIG2 DATA    X'0000'          ; 0684 0000  written by 062F 0652 0654
         DATA    X'A08A'          ; 0685 A08A  ' \n'
         DATA    X'0000'          ; 0686 0000  the text, 30 words
         DATA    X'0000'          ; 0687 0000
         DATA    X'0000'          ; 0688 0000
         DATA    X'0000'          ; 0689 0000
         DATA    X'0000'          ; 068A 0000
         DATA    X'0000'          ; 068B 0000
         DATA    X'0000'          ; 068C 0000
         DATA    X'0000'          ; 068D 0000
         DATA    X'0000'          ; 068E 0000
         DATA    X'0000'          ; 068F 0000
         DATA    X'0000'          ; 0690 0000
         DATA    X'0000'          ; 0691 0000
         DATA    X'0000'          ; 0692 0000
         DATA    X'0000'          ; 0693 0000
         DATA    X'0000'          ; 0694 0000
         DATA    X'0000'          ; 0695 0000
         DATA    X'0000'          ; 0696 0000
         DATA    X'0000'          ; 0697 0000
         DATA    X'0000'          ; 0698 0000
         DATA    X'0000'          ; 0699 0000
         DATA    X'0000'          ; 069A 0000
         DATA    X'0000'          ; 069B 0000
         DATA    X'0000'          ; 069C 0000
         DATA    X'0000'          ; 069D 0000
         DATA    X'0000'          ; 069E 0000
         DATA    X'0000'          ; 069F 0000
         DATA    X'0000'          ; 06A0 0000
         DATA    X'0000'          ; 06A1 0000
         DATA    X'0000'          ; 06A2 0000
         DATA    X'0000'          ; 06A3 0000
CARDNUM  DATA    X'0000'          ; 06A4 0000  how many cards have been punched  --  written by 062B 0648; read by 0646
ENDTIMES DATA    X'FFFE'          ; 06A5 FFFE  CMW *X'7FE'; written by 066A 067F; read by 0668
ATEND    DATA    X'0000'          ; 06A6 0000  nonzero once PREP has met END  --  written by 0624 067D; read by 065C
LEADDONE DATA    X'0000'          ; 06A7 0000  nonzero once PREP has punched its leader  --  written by 062A 086A; read by 0627
D06A8    DATA    X'0008'          ; 06A8 0008  read by 0637
D06A9    DATA    X'FFFE'          ; 06A9 FFFE  CMW *X'7FE'; read by 067E
         DATA    X'0087'          ; 06AA 0087  a BELL, the end of the file
MOVE     SML     3                ; 06AB 0083  MOVE n,from,to: n words. The work is at MOVEIT, in the other page  --  called by 0616 063F 066D 07EB
         JMP     MOVEIT           ; 06AC 16E9
; DIGIT: the low decimal digit of A as a character, into the word behind the call; A comes back a tenth of what
; it was. Nothing at all gives blanks, so a number has no zeros in front.
DIGIT    STW     DIVIDEND         ; 06AD 77D7  called by 0649 064B 064D
         SAZ                      ; 06AE 0800
         JMP     J06B2            ; 06AF 16B2
         LDW     BLANKS2          ; 06B0 8622
         JMP     DIGITOUT         ; 06B1 16C2
J06B2    SRA     1                ; 06B2 0901  a tenth: 1.5, 1.594 and so on of A, over 16
         ADD     DIVIDEND         ; 06B3 A7D7
         STW     QUOTIENT         ; 06B4 77D6
         SRA     4                ; 06B5 0904
         ADD     QUOTIENT         ; 06B6 A7D6
         SRA     4                ; 06B7 0904
         ADD     QUOTIENT         ; 06B8 A7D6
         ADD     D06CE            ; 06B9 A6CE
         SRA     4                ; 06BA 0904
         STW     QUOTIENT         ; 06BB 77D6
         SLL     3                ; 06BC 0A13  ten times that, taken from A, is the digit
         ADD     QUOTIENT         ; 06BD A7D6
         ADD     QUOTIENT         ; 06BE A7D6
         CMP                      ; 06BF 0110
         ADD     DIVIDEND         ; 06C0 A7D7
         ORI     D06C5            ; 06C1 C6C5
DIGITOUT STW     *0               ; 06C2 7800  into the word behind the call
         LDW     QUOTIENT         ; 06C3 87D6
         JMP     *1               ; 06C4 1801
D06C5    DATA    X'A0B0'          ; 06C5 A0B0  a blank and a zero  --  ' 0'; read by 06C1
INRECORD DATA    X'0000'          ; 06C6 0000  nonzero from a record's line feed on  --  written by 0719 075B 07B0; read by 071B
BUFBYTE  DATA    X'0000'          ; 06C7 0000  the buffer's byte address  --  written by 075E; read by 06E7 070C
D06C8    DATA    X'00F0'          ; 06C8 00F0  the device's half of a device code  --  read by 0777
D06C9    DATA    X'0004'          ; 06C9 0004  four words to a level, from word 0  --  read by 0783
D06CA    DATA    X'0204'          ; 06CA 0204  DIN: with a device code, function 5, read  --  read by 070A
D06CB    DATA    X'0300'          ; 06CB 0300  DOT 0,0  --  read by 06E4 0707 0778
D06CC    DATA    X'0020'          ; 06CC 0020  ENB 0  --  read by 0751
D06CD    DATA    X'0010'          ; 06CD 0010  INR 0  --  read by 0743
D06CE    DATA    X'0001'          ; 06CE 0001  read by 05B2 0602 0614 063D ...
LEVEL    DATA    X'0000'          ; 06CF 0000  the device's interrupt level: 0 for all of them  --  written by 0774; read by 06E1 0704 0741 077D
IOLEFT   DATA    X'0000'          ; 06D0 0000  the characters still to go, and what a read gives back in A  --  written by 06F5 072C 0758 07AC; read by 06EE 06F3 0710 072A ...
INCHAR   DATA    X'0000'          ; 06D1 0000  written by 0715; read by 071F
D06D2    DATA    X'000F'          ; 06D2 000F  read by 0742
; The devices, as the device and function that start them; the C directives change the two in use.
SRCDEV   DATA    X'00E9'          ; 06D3 00E9  the source: E9 the teletype's reader, EB its keyboard, D1 the high speed reader  --  written by 079D; read by 0748 0AE4
KEYDEV   DATA    X'00EB'          ; 06D4 00EB  read by 06FD
TTYDEV   DATA    X'00EE'          ; 06D5 00EE  read by 06DA
OBJDEV   DATA    X'00EE'          ; 06D6 00EE  the object: EE the teletype, C6 the high speed punch  --  written by 07A3; read by 074C
DEVICE   DATA    X'0000'          ; 06D7 0000  the one now at work  --  written by 06DB 06FE 0749 074D; read by 06E3 0706 0709 0776
IORETURN DATA    X'0000'          ; 06D8 0000  the call's arguments  --  written by 06D9 06FC 0747 074B ...; read by 06EF 0711 0755 076D
; The driver. PRINT, READKEYS, READSRC and PUNCH each take a buffer's word address and a count of characters,
; start the first transfer and wait on a JMP to itself. The interrupt routine does the rest, a character at a
; time, and ends the wait by changing the address it was to go back to. An input record is what is between a line
; feed and a carriage return or the count's running out: whatever is in front of the line feed is dropped.
; The IXS in OUTINT and ININT skip a cell that holds the routine's address for the level's words.
PRINT    STX     IORETURN         ; 06D9 66D8  PRINT buffer,count on the teletype  --  called by 05DD 05F7 05FA 07E2
         LDW     TTYDEV           ; 06DA 86D5
         STW     DEVICE           ; 06DB 76D7
OUTPUT   JSX     SETLEVEL         ; 06DC 2763
J06DD    JSX     LEVELADR         ; 06DD 277C
         CAX                      ; 06DE 0130  the level's service address: OUTINT
         LDW     D06F2            ; 06DF 86F2
         STW     *1               ; 06E0 7801
         LDW     LEVEL            ; 06E1 86CF
         JSX     IOSTART          ; 06E2 2750
         LDW     DEVICE           ; 06E3 86D7  the transfer, DOT device, built in both places
         ORI     D06CB            ; 06E4 C6CB
         STW     D06EC            ; 06E5 76EC
         STW     D06FA            ; 06E6 76FA
         LDX     BUFBYTE          ; 06E7 96C7
         CLB     X'C6'            ; 06E8 07C6  the high speed punch wants its motor on
         SNE                      ; 06E9 0870
         DOT     12,2             ; 06EA 03C2
         LDB     *0               ; 06EB 5800
D06EC    DOT     0,0              ; 06EC 0300  written by 06E5
OUTWAIT  JMP     OUTWAIT          ; 06ED 16ED
         LDW     IOLEFT           ; 06EE 86D0  back past the arguments
         LDX     IORETURN         ; 06EF 96D8
         JMP     *2               ; 06F0 1802
         IXS     1                ; 06F1 0401  one character has gone  --  OUTINT:
D06F2    DATA    X'06F1'          ; 06F2 06F1  the print routine's linkage constant, which the IXS in front skips: only a runaway print, its index gone negative, runs it (seen in the range and expression sessions)  --  read by 06DF
         LDW     IOLEFT           ; 06F3 86D0
         SUB     D06CE            ; 06F4 B6CE
         STW     IOLEFT           ; 06F5 76D0
         SAZ                      ; 06F6 0800
         JMP     OUTMORE          ; 06F7 16F9
         JMP     IODONE           ; 06F8 1733
OUTMORE  LDB     *0               ; 06F9 5800
D06FA    DOT     0,0              ; 06FA 0300  written by 06E6
         JMP     IOEXIT           ; 06FB 1741
READKEYS STX     IORETURN         ; 06FC 66D8  READKEYS buffer,count from the keyboard
         LDW     KEYDEV           ; 06FD 86D4
         STW     DEVICE           ; 06FE 76D7
INPUT    JSX     SETLEVEL         ; 06FF 2763
J0700    JSX     LEVELADR         ; 0700 277C
         CAX                      ; 0701 0130
         LDW     D0731            ; 0702 8731
         STW     *1               ; 0703 7801
         LDW     LEVEL            ; 0704 86CF
         JSX     IOSTART          ; 0705 2750
         LDW     DEVICE           ; 0706 86D7
         ORI     D06CB            ; 0707 C6CB
         STW     D070D            ; 0708 770D
         LDW     DEVICE           ; 0709 86D7
         ORI     D06CA            ; 070A C6CA
         STW     ININT            ; 070B 7713
         LDX     BUFBYTE          ; 070C 96C7
D070D    DOT     0,0              ; 070D 0300  written by 0708
         UNM                      ; 070E 00B0
INWAIT   JMP     INWAIT           ; 070F 170F  an interrupt that leaves the wait on goes back to the UNM in front
         LDW     IOLEFT           ; 0710 86D0  back past the arguments
         LDX     IORETURN         ; 0711 96D8
         JMP     *2               ; 0712 1802
ININT    DIN     0,0              ; 0713 0200  a character has come  --  written by 070B
         MSK                      ; 0714 00A0
         STW     INCHAR           ; 0715 76D1
         CLB     X'8A'            ; 0716 078A  a line feed opens the record
         SEQ                      ; 0717 0860
         JMP     INOPEN           ; 0718 171B
         STW     INRECORD         ; 0719 76C6
         JMP     INAGAIN          ; 071A 173A
INOPEN   LDW     INRECORD         ; 071B 86C6
         SAZ                      ; 071C 0800
         JMP     INSTORE          ; 071D 171F
         JMP     INAGAIN          ; 071E 173A
INSTORE  LDW     INCHAR           ; 071F 86D1  a return ends it; RUBOUT and the left arrow (seen); else it is stored
         CLB     X'8D'            ; 0720 078D
         SNE                      ; 0721 0870
         JMP     IODONE           ; 0722 1733
         CLB     X'FF'            ; 0723 07FF
         SNE                      ; 0724 0870
         JMP     RUBOUT           ; 0725 17A7
         CLB     X'DF'            ; 0726 07DF
         SNE                      ; 0727 0870
         JMP     LINEDEL          ; 0728 17AF
         STB     *0               ; 0729 3800
         LDW     IOLEFT           ; 072A 86D0
         SUB     D06CE            ; 072B B6CE
         STW     IOLEFT           ; 072C 76D0
         SAZ                      ; 072D 0800
         JMP     INMORE           ; 072E 1730
         JMP     IODONE           ; 072F 1733
INMORE   IXS     1                ; 0730 0401
D0731    DATA    X'0713'          ; 0731 0713  ININT  --  read by 0702
         JMP     INAGAIN          ; 0732 173A
; IODONE: disconnect, and send the wait on past its JMP.
IODONE   DOT     0,0              ; 0733 0300  DOT device,0, put here by SETSTOP  --  written by 0779
         JSX     LEVELADR         ; 0734 277C
         CAX                      ; 0735 0130
         LDW     *0               ; 0736 8800
         ADD     D06CE            ; 0737 A6CE
         STW     *0               ; 0738 7800
         JMP     IOEXIT           ; 0739 1741
INAGAIN  STX     INSAVE           ; 073A 6746  back to the wait, by way of its UNM
         JSX     LEVELADR         ; 073B 277C
         CAX                      ; 073C 0130
         LDW     *0               ; 073D 8800
         SUB     D06CE            ; 073E B6CE
         STW     *0               ; 073F 7800
         LDX     INSAVE           ; 0740 9746
IOEXIT   LDW     LEVEL            ; 0741 86CF  reset the level, which leaves the interrupt
         AND     D06D2            ; 0742 E6D2
         ORI     D06CD            ; 0743 C6CD
         STW     D0745            ; 0744 7745
D0745    INR     0                ; 0745 0010  written by 0744
INSAVE   DATA    X'0000'          ; 0746 0000  written by 073A; read by 0740
READSRC  STX     IORETURN         ; 0747 66D8  READSRC buffer,count from the source device
         LDW     SRCDEV           ; 0748 86D3
         STW     DEVICE           ; 0749 76D7
         JMP     INPUT            ; 074A 16FF
PUNCH    STX     IORETURN         ; 074B 66D8  PUNCH buffer,count to the object device  --  called by 0639 0643 0665 0674
         LDW     OBJDEV           ; 074C 86D6
         STW     DEVICE           ; 074D 76D7
         JMP     OUTPUT           ; 074E 16DC
STARTRET DATA    X'0000'          ; 074F 0000  written by 0750; read by 0760
; IOSTART: enable the level in A and take the arguments: IOLEFT and IOCOUNT, INRECORD off, the buffer's byte
; address, and IODONE's disconnect.
IOSTART  STX     STARTRET         ; 0750 674F  called by 06E2 0705
         ORI     D06CC            ; 0751 C6CC
         STW     D0754            ; 0752 7754
         UNM                      ; 0753 00B0
D0754    ENB     0                ; 0754 0020  written by 0752
         LDX     IORETURN         ; 0755 96D8
         LDW     *1               ; 0756 8801
         AND     D07D5            ; 0757 E7D5
         STW     IOLEFT           ; 0758 76D0
         STW     IOCOUNT          ; 0759 7762
         CLR                      ; 075A 0100
         STW     INRECORD         ; 075B 76C6
         LDW     *0               ; 075C 8800
         SLL     1                ; 075D 0A11
         STW     BUFBYTE          ; 075E 76C7
         JSX     SETSTOP          ; 075F 2776
J0760    LDX     STARTRET         ; 0760 974F
         JSX     *0               ; 0761 2800
IOCOUNT  DATA    X'0000'          ; 0762 0000  the count asked for  --  written by 0759; read by 07A9
; SETLEVEL: LEVEL from the device code in A. Teletype, reader and punch are all on level 0; the three LLBs are
; where an installation with others would change it. A device of no kind goes straight back to the caller.
SETLEVEL SRL     4                ; 0763 0A04  called by 06DC 06FF
         CLB     X'E'             ; 0764 070E
         SNE                      ; 0765 0870
         JMP     LEVELE           ; 0766 176F
         CLB     X'D'             ; 0767 070D
         SNE                      ; 0768 0870
         JMP     LEVELD           ; 0769 1771
         CLB     X'C'             ; 076A 070C
         SNE                      ; 076B 0870
         JMP     LEVELC           ; 076C 1773
         LDX     IORETURN         ; 076D 96D8  not run
         JMP     *2               ; 076E 1802  not run
LEVELE   LLB     0                ; 076F 0600  the teletype's level
         JMP     LEVELSET         ; 0770 1774
LEVELD   LLB     0                ; 0771 0600  the reader's
         JMP     LEVELSET         ; 0772 1774
LEVELC   LLB     0                ; 0773 0600  the punch's
LEVELSET STW     LEVEL            ; 0774 76CF
         JMP     *0               ; 0775 1800
SETSTOP  LDW     DEVICE           ; 0776 86D7  build DOT device,0 at IODONE  --  called by 075F
         AND     D06C8            ; 0777 E6C8
         ORI     D06CB            ; 0778 C6CB
         STW     IODONE           ; 0779 7733
         JMP     *0               ; 077A 1800
LEVELRET DATA    X'0000'          ; 077B 0000  written by 077C; read by 0781
LEVELADR STX     LEVELRET         ; 077C 677B  A becomes four times LEVEL, where that level's words are  --  called by 06DD 0700 0734 073B
         LDX     LEVEL            ; 077D 96CF
         CLR                      ; 077E 0100
LEVELADD DXS     1                ; 077F 0501
         JMP     LEVELBY4         ; 0780 1783  not run
         LDX     LEVELRET         ; 0781 977B
         JSX     *0               ; 0782 2800
LEVELBY4 ADD     D06C9            ; 0783 A6C9  not run
         JMP     LEVELADD         ; 0784 177F  not run
; DOC: the C directives, by their second letter (seen, all five). Any other does nothing.
DOC      LLB     0                ; 0785 0600
         SLC     8                ; 0786 0A58
         CLB     X'D4'            ; 0787 07D4  CT: source from the teletype's reader
         SNE                      ; 0788 0870
         JMP     SRCTTY           ; 0789 17A5
         CLB     X'D0'            ; 078A 07D0  CP: object to the teletype, whose punch the operator turns on
         SNE                      ; 078B 0870
         JMP     OBJTTY           ; 078C 17A1
         CLB     X'CB'            ; 078D 07CB  CK: source from the keyboard
         SNE                      ; 078E 0870
         JMP     SRCKEYS          ; 078F 179F
         CLB     X'C8'            ; 0790 07C8  CH: source from the high speed reader
         SNE                      ; 0791 0870
         JMP     SRCHIGH          ; 0792 1798
         CLB     X'CA'            ; 0793 07CA  CJ: object to the high speed punch
         SNE                      ; 0794 0870
         JMP     OBJHIGH          ; 0795 179A
RESTART  SML     2                ; 0796 0082
         JMP     DIRECT           ; 0797 1035
SRCHIGH  LLB     X'D1'            ; 0798 06D1
         JMP     SETSRC           ; 0799 179C
OBJHIGH  LLB     X'C6'            ; 079A 06C6
         JMP     SETOBJ           ; 079B 17A2
SETSRC   SML     1                ; 079C 0081
         STW     SRCDEV           ; 079D 76D3
         JMP     RESTART          ; 079E 1796
SRCKEYS  LLB     X'EB'            ; 079F 06EB
         JMP     SETSRC           ; 07A0 179C
OBJTTY   LLB     X'EE'            ; 07A1 06EE
SETOBJ   SML     1                ; 07A2 0081
         STW     OBJDEV           ; 07A3 76D6
         JMP     RESTART          ; 07A4 1796
SRCTTY   LLB     X'E9'            ; 07A5 06E9
         JMP     SETSRC           ; 07A6 179C
RUBOUT   LDW     IOLEFT           ; 07A7 86D0  take back a character, if there is one
         ADD     D06CE            ; 07A8 A6CE
         CMW     IOCOUNT          ; 07A9 F762
         SLE                      ; 07AA 0890
         JMP     INAGAIN          ; 07AB 173A
         STW     IOLEFT           ; 07AC 76D0
         DXS     1                ; 07AD 0501
         JMP     INAGAIN          ; 07AE 173A
LINEDEL  CLR                      ; 07AF 0100  the left arrow: end the read, but go back into READCARD, which clears the card and reads another
         STW     INRECORD         ; 07B0 76C6
         LDW     D07B5            ; 07B1 87B5
         STW     IORETURN         ; 07B2 76D8
         UNM                      ; 07B3 00B0
         JMP     IODONE           ; 07B4 1733
D07B5    DATA    X'0DCB'          ; 07B5 0DCB  one word in front of READCARD, which the return address is counted from  --  read by 07B1
PAUSERET DATA    X'0000'          ; 07B6 0000  written by 07B7; read by 07CF
; PAUSE code: roll the code round the accumulator's lamps until SENSE 3 goes up, wait for it to come down, and
; go on (seen). 1 the source is read and the listing next, 2 the punch is wanted, 3 the punching is done,
; FFF an error.
PAUSE    STX     PAUSERET         ; 07B7 67B6  called by 05B0 05CD 0625 065F 0679 07DD 0DA1
         LDW     *0               ; 07B8 8800
ROLL     LDX     LAMPS            ; 07B9 97D4  four bits a turn, LAMPS going round with it
         SLL     4                ; 07BA 0A14
         SRCD    4                ; 07BB 0A64
         STW     QUOTIENT         ; 07BC 77D6
         LDW     LAMPS            ; 07BD 87D4
         SLC     4                ; 07BE 0A54
         STW     LAMPS            ; 07BF 77D4
         LDW     QUOTIENT         ; 07C0 87D6
         LDX     D07D5            ; 07C1 97D5
ROLLWAIT DXS     1                ; 07C2 0501
         JMP     ROLLWAIT         ; 07C3 17C2
         SS3                      ; 07C4 08F0
         JMP     SWITCHUP         ; 07C5 17D1
         SAZ                      ; 07C6 0800  not run
         JMP     ROLL             ; 07C7 17B9  not run
ROLLDONE LDW     LAMPS            ; 07C8 87D4  not run
         SAZ                      ; 07C9 0800  not run
         JMP     DEBOUNCE         ; 07CA 17CC  not run
         JMP     ROLLDONE         ; 07CB 17C8  not run
DEBOUNCE LDX     D07D5            ; 07CC 97D5
J07CD    DXS     1                ; 07CD 0501
         JMP     J07CD            ; 07CE 17CD
         LDX     PAUSERET         ; 07CF 97B6
         JSX     *1               ; 07D0 2801
SWITCHUP SS3                      ; 07D1 08F0  SENSE 3 is up: wait for it to come down
         JMP     SWITCHUP         ; 07D2 17D1  not run
         JMP     DEBOUNCE         ; 07D3 17CC
LAMPS    DATA    X'F0F0'          ; 07D4 F0F0  what is left in the lamps from one turn to the next  --  'pp'; written by 07BF; read by 07B9 07BD 07C8
D07D5    DATA    X'7FFF'          ; 07D5 7FFF  STW *X'7FF'; read by 0757 07C1 07CC
QUOTIENT DATA    X'0000'          ; 07D6 0000  DIGIT's tenth, and PAUSE's code  --  written by 06B4 06BB 07BC; read by 06B6 06B8 06BD 06BE ...
DIVIDEND DATA    X'0000'          ; 07D7 0000  written by 06AD; read by 06B3 06C0
; FATAL: an error in a source that is not typed (seen). Pause FFF, then the error's letter and the first of the
; card, and back to DIRECT: the assembly is lost.
FATAL    SML     3                ; 07D8 0083  the letter, in the word in front of the card
         LDW     ERRCHAR          ; 07D9 846C
         SRC     8                ; 07DA 0A48
         SML     3                ; 07DB 0083
         STW     CARDHEAD         ; 07DC 75EB
         JSX     PAUSE            ; 07DD 27B7
         DATA    X'8FFF'          ; 07DE 8FFF  argument 1 of 07DD; LDW *X'7FF'
         LDB     CR               ; 07DF 57CC  a carriage return behind 28 characters of the card
         SML     3                ; 07E0 0083
         STB     CARDCUT          ; 07E1 33F4
         JSX     PRINT            ; 07E2 26D9
         DATA    X'0DEB'          ; 07E3 0DEB  argument 1 of 07E2
         DATA    X'801F'          ; 07E4 801F  argument 2 of 07E2; LDW X'1F'
         JMP     RESTART          ; 07E5 1796  not run
CR       DATA    X'8D00'          ; 07E6 8D00  a carriage return, punched alone too  --  LDW *X'500'; read by 07DF
; BOOTHIGH, BOOT: XH and X. Copy the bootstrap at 07F2 to word 0 and stop (seen); nothing is punched. X leaves it
; as it is, for the teletype's reader until an XH has changed it for the high speed one.
BOOTHIGH LDW     D07F0            ; 07E7 87F0
         STW     BOOTDOT          ; 07E8 77F4
         LDW     D07F1            ; 07E9 87F1
         STW     BOOTDIN          ; 07EA 77F6
BOOT     JSX     MOVE             ; 07EB 26AB
         DATA    X'000B'          ; 07EC 000B  argument 1 of 07EB
         DATA    X'07F2'          ; 07ED 07F2  argument 2 of 07EB
         DATA    X'8000'          ; 07EE 8000  argument 3 of 07EB; LDW 0
         HLT                      ; 07EF 0000  the halt  --  not run
D07F0    DATA    X'03D9'          ; 07F0 03D9  DOT 13,9 and DIN 13,13, for the high speed reader  --  read by 07E7
D07F1    DATA    X'02DD'          ; 07F1 02DD  read by 07E9
; The bootstrap's eleven words, which run at 0. Words 0 and 1 are also level 0's: the address it is to go back
; to and the service address, 4.
         DATA    X'0020'          ; 07F2 0020  0: ENB 0
         DATA    X'8004'          ; 07F3 8004  1: LDW 4  --  LDW 4
BOOTDOT  DATA    X'03E9'          ; 07F4 03E9  2: DOT 14,9, start the reader  --  written by 07E8
         DATA    X'1003'          ; 07F5 1003  3: JMP 3, wait  --  JMP 3
BOOTDIN  DATA    X'02ED'          ; 07F6 02ED  4: DIN 14,13, a frame  --  written by 07EA
         DATA    X'0800'          ; 07F7 0800  5: SAZ
         DATA    X'0401'          ; 07F8 0401  6: IXS 1
         DATA    X'0010'          ; 07F9 0010  7: INR 0
         DATA    X'0638'          ; 07FA 0638  8: LLB X'38'
         DATA    X'300A'          ; 07FB 300A  9: STB X'A', the byte that is the left half of word 5  --  STB X'A'
         DATA    X'0010'          ; 07FC 0010  A: INR 0
         DATA    X'0000'          ; 07FD 0000
         DATA    X'0000'          ; 07FE 0000
         DATA    X'0000'          ; 07FF 0000
; Where SYM I starts: the tape's last record is 8800.
         SML     2                ; 0800 0082
         JMP     DIRECT           ; 0801 1035
SYMBASE  DATA    X'05B0'          ; 0802 05B0  the end of the symbol table's room: SYM I's own first word  --  read by 0874
SYMFREE  DATA    X'0000'          ; 0803 0000  the next free entry; the table grows down  --  written by 0877 09B1; read by 060E 0990 09A3 09B5 ...
; Small numbers, most used for more than one thing. X'C0', X'80', X'90', X'A0' and X'B0' are the 1968 loader's
; codes for the kinds of word: absolute, an 11-bit address, 15 bits, a byte address in 16 and one in 11.
K00C0    DATA    X'00C0'          ; 0804 00C0  read by 0973 0AB0 0ADA 0B4B ...
K0002    DATA    X'0002'          ; 0805 0002  read by 09A0 0BA2 0E43 0E5C ...
K0005    DATA    X'0005'          ; 0806 0005  read by 0B99
K0001    DATA    X'0001'          ; 0807 0001  read by 08B4 094C 0956 0B08 ...
K0080    DATA    X'0080'          ; 0808 0080  also the L of a shift, and the SMB in an external call  --  read by 0959 0970 0ADC 0B3C ...
K00B0    DATA    X'00B0'          ; 0809 00B0  also the character 0  --  read by 0CD2 0EE6
K0090    DATA    X'0090'          ; 080A 0090  read by 0AAA 0B61 0B66
K00A0    DATA    X'00A0'          ; 080B 00A0  also the R of a shift  --  read by 0AAD 0CFB
K0006    DATA    X'0006'          ; 080C 0006  the loader code END  --  read by 09B6 0D93
K0004    DATA    X'0004'          ; 080D 0004  read by 0876 08B6 0992 09B0 ...
K0003    DATA    X'0003'          ; 080E 0003  the loader code for a page selection; see SMBCODE  --  read by 0D62
K0007    DATA    X'0007'          ; 080F 0007  read by 09E1 0EE5
KSIZEB   DATA    X'000B'          ; 0810 000B  read by 0CD4
SIZECODE DATA    X'0000'          ; 0811 0000  which SIZE code the tape gets: A a word page, B a byte page, once the program refers to a byte  --  written by 0881 0CD7; read by 0D8A
KSIZEW   DATA    X'000A'          ; 0812 000A  read by 0880
ORGLOW   DATA    X'0000'          ; 0813 0000  ORIG's address in its page  --  written by 086C 0C35; read by 0B44
FLABEL   DATA    X'0200'          ; 0814 0200  defined as a label, not by EQU  --  read by 05EF 0A2F 0B22 0B9C
K0000    DATA    X'0000'          ; 0815 0000  read by 0B1E 0BE3
K8000    DATA    X'8000'          ; 0816 8000  LDW 0; read by 0B64 0CB8 0D6C 0EEB ...
         DATA    X'0180'          ; 0817 0180  nothing refers to it
SYMAT    DATA    X'0000'          ; 0818 0000  the flags word of the symbol an expression named last  --  written by 09F1; read by 0960 0AD6
; What is known of a value, a bit each: in FLAGS for an expression, and in a symbol's third word.
FBYTE    DATA    X'0040'          ; 0819 0040  a byte address, the operand having begun with a slash  --  read by 0A37 0A42 0A59
FABS     DATA    X'0002'          ; 081A 0002  absolute  --  read by 0A2E 0A31 0A7D 0B21
FREL     DATA    X'0001'          ; 081B 0001  relocatable  --  read by 0A2C 0A74 0B1F
FUNDEF   DATA    X'0004'          ; 081C 0004  a name not yet defined, its value the head of its chain  --  read by 09AB 0B2A 0B87 0BA4 ...
FNTRY    DATA    X'0100'          ; 081D 0100  a name in an NTRY  --  read by 0B85 0B9B
OPERATE  DATA    X'0000'          ; 081E 0000  EXPADD or EXPSUB  --  written by 0A54; read by 0A5D
VALUE    DATA    X'0000'          ; 081F 0000  an expression's value, and the word to be put out  --  written by 05D6 0962 0967 09BC ...; read by 0964 09E4 0A06 0A0A ...
VALUE1   DATA    X'0000'          ; 0820 0000  the value to the left of a + or -; also HEX2's  --  written by 0A56 0EDC; read by 0A78 0A89 0EDF
FLAGS    DATA    X'0000'          ; 0821 0000  written by 09F5 0A33 0A3C 0A43 ...; read by 08EC 08F7 09F4 0A32 ...
FLAGS1   DATA    X'0000'          ; 0822 0000  the flags to the left; also HEX2's  --  written by 0A58 0ED8; read by 0A8F 0EDD
LCODE    DATA    X'0000'          ; 0823 0000  the loader code of the word in VALUE  --  written by 0974 0AB1 0ADD 0B9A ...; read by 0AF0 0BB5
ABSOLUTE DATA    X'0000'          ; 0824 0000  nonzero for SA  --  written by 0842 0873; read by 05B7 0A2B 0AFE 0B1D ...
SKIPPING DATA    X'0000'          ; 0825 0000  how many conditions deep the cards are being passed over  --  written by 0872 0953 0C04; read by 0943 0952 0C02
SYMTOP   DATA    X'0000'          ; 0826 0000  the table's end; the first entry is the four words below  --  written by 0875; read by 05E1 0993 0BAE 0D71
D0827    DATA    X'0000'          ; 0827 0000  cleared, and never used  --  written by 0871
PREP     DATA    X'0000'          ; 0828 0000  nonzero for P  --  written by 084D 0870; read by 085D 0AEC 0B33 0D6E ...
; Ways into the first page: a JSX reaches only its own page, and these take the call across, the return address
; still in the index.
XPRINT   SML     1                ; 0829 0081  called by 0835 083B 0AF6 0C66 0D7F 0DDE
         JMP     PRINT            ; 082A 16D9
XREADKEY SML     1                ; 082B 0081  called by 0838
         JMP     READKEYS         ; 082C 16FC
XREADSRC SML     1                ; 082D 0081  called by 0DE1
         JMP     READSRC          ; 082E 1747
XPUNCH   SML     1                ; 082F 0081  called by 0D9B 0DA4 0DB2 0DBC 0DC3 0E10 0E5E 0E8C 0E91 0E94
         JMP     PUNCH            ; 0830 174B
XPREPEND SML     1                ; 0831 0081
         JMP     PREPEND          ; 0832 1624
XPREPCRD SML     1                ; 0833 0081  called by 085F
         JMP     PREPCARD         ; 0834 1608
; DIRECT: print ??, read the two characters of a directive, and do it (all seen but D). A in the second place
; makes the assembly absolute. A letter that is none of these asks again.
DIRECT   JSX     XPRINT           ; 0835 2029
         DATA    X'0863'          ; 0836 0863  argument 1 of 0835
         DATA    X'8004'          ; 0837 8004  argument 2 of 0835; LDW 4
J0838    JSX     XREADKEY         ; 0838 202B
         DATA    X'0865'          ; 0839 0865  argument 1 of 0838
         DATA    X'8002'          ; 083A 8002  argument 2 of 0838; LDW 2
J083B    JSX     XPRINT           ; 083B 2029
         DATA    X'0E1C'          ; 083C 0E1C  argument 1 of 083B
         DATA    X'8002'          ; 083D 8002  argument 2 of 083B; LDW 2
J083E    JSX     RESET            ; 083E 2067  everything is cleared, whatever the directive
         LDW     DIRTEXT          ; 083F 8065
         CLB     X'C1'            ; 0840 07C1
         SNE                      ; 0841 0870
         STW     ABSOLUTE         ; 0842 7024
         SLC     8                ; 0843 0A58
         CLB     X'D8'            ; 0844 07D8  X: the bootstrap
         SNE                      ; 0845 0870
         JMP     DOX              ; 0846 1057
         CLB     X'D3'            ; 0847 07D3  S: assemble
         SNE                      ; 0848 0870
         JMP     NEXTCARD         ; 0849 105D
         CLB     X'D0'            ; 084A 07D0  P: PREP
         SEQ                      ; 084B 0860
         JMP     NOTPREP          ; 084C 104F
         STW     PREP             ; 084D 7028
         JMP     CARD             ; 084E 1060
NOTPREP  CLB     X'C4'            ; 084F 07C4  D: ask again
         SNE                      ; 0850 0870
         JMP     DIRECT           ; 0851 1035  not run
         CLB     X'C3'            ; 0852 07C3  C: a device
         SEQ                      ; 0853 0860
         JMP     DIRECT           ; 0854 1035  not run
         SML     1                ; 0855 0081
         JMP     DOC              ; 0856 1785
DOX      SLC     8                ; 0857 0A58  XH, or X and anything
         CLB     X'C8'            ; 0858 07C8
         SML     1                ; 0859 0081
         SEQ                      ; 085A 0860
         JMP     X'0FEB'          ; 085B 17EB  lands at 07EB = BOOT under the selection in force
         JMP     X'0FE7'          ; 085C 17E7  page from the run; lands at 07E7 = BOOTHIGH under the selection in force
; NEXTCARD: the card is done with; the next. An error goes to CARD instead, so that PREP does not keep the card
; and the location does not move.
NEXTCARD LDW     PREP             ; 085D 8028
         SAZ                      ; 085E 0800
         JSX     XPREPCRD         ; 085F 2033
CARD     JSX     READCARD         ; 0860 25CC
         JSX     LABFIELD         ; 0861 2085
         JMP     OPFIELD          ; 0862 1126
         DATA    X'8ABF'          ; 0863 8ABF  a line feed, ?? and a return  --  '\n?'
         DATA    X'BF8D'          ; 0864 BF8D  '?\r'
DIRTEXT  DATA    X'0000'          ; 0865 0000  the directive; PUTSMB saves a value here  --  written by 0D55; read by 083F 0D5B
RESETRET DATA    X'0000'          ; 0866 0000  written by 0867; read by 0882
; RESET: clear the cells of an assembly and empty the symbol table and the object. The devices stay as they are.
RESET    STX     RESETRET         ; 0867 6066  called by 083E
         CLR                      ; 0868 0100
         SML     1                ; 0869 0081
         STW     LEADDONE         ; 086A 76A7
         STW     ORIGIN           ; 086B 75AA
         STW     ORGLOW           ; 086C 7013
         STW     LOC              ; 086D 746D
         STW     OBJCOUNT         ; 086E 7649
         STW     ENDADDR          ; 086F 75AD
         STW     PREP             ; 0870 7028
         STW     D0827            ; 0871 7027
         STW     SKIPPING         ; 0872 7025
         STW     ABSOLUTE         ; 0873 7024
         LDW     SYMBASE          ; 0874 8002
         STW     SYMTOP           ; 0875 7026
         SUB     K0004            ; 0876 B00D
         STW     SYMFREE          ; 0877 7003
         LDW     OBJBEGIN         ; 0878 8648
         STW     OBJPTR           ; 0879 7647
         SRL     1                ; 087A 0A01
         SML     1                ; 087B 0081
         STW     PREPPTR          ; 087C 7619
         SML     1                ; 087D 0081
         STW     PREPBEG          ; 087E 7623
         STW     OBJBASE          ; 087F 736B
         LDW     KSIZEW           ; 0880 8012
         STW     SIZECODE         ; 0881 7011
         LDX     RESETRET         ; 0882 9066
         JSX     *0               ; 0883 2800
LABRET   DATA    X'0000'          ; 0884 0000  written by 0885; read by 089C
; LABFIELD: a card with * or ' in column 1 is a comment, and goes back to NEXTCARD. A name there is kept in
; LABEL1 and LABEL2, and defined by the operation's routine, by DEFLABEL.
LABFIELD STX     LABRET           ; 0885 6084  called by 0861
         CLR                      ; 0886 0100
         STW     LABELED          ; 0887 70A0
         JSX     NEXTCHAR         ; 0888 20D3
         LDW     CHAR             ; 0889 809E
         CLB     X'AA'            ; 088A 07AA
         SNE                      ; 088B 0870
         JMP     NEXTCARD         ; 088C 105D
         CLB     X'A7'            ; 088D 07A7
         SNE                      ; 088E 0870
         JMP     NEXTCARD         ; 088F 105D
         JSX     ISBLANK          ; 0890 2120
J0891    JMP     LABDONE          ; 0891 1098
LABNAME  JSX     GETNAME          ; 0892 20A4
         LDW     NAME1            ; 0893 80CF
         STW     LABEL1           ; 0894 70A1
         LDW     NAME2            ; 0895 80D0
         STW     LABEL2           ; 0896 70A2
         STX     LABELED          ; 0897 60A0
LABDONE  JSX     BLANKS           ; 0898 20E2
         CLB     X'FF'            ; 0899 07FF  nothing else on the card
         SNE                      ; 089A 0870
         JMP     CARDDONE         ; 089B 1479  not run
         LDX     LABRET           ; 089C 9084
         JSX     *0               ; 089D 2800
CHAR     DATA    X'0000'          ; 089E 0000  the character being looked at  --  written by 08DA 09E3 0A05 0E0F ...; read by 0889 08B1 08C7 08FD ...
CHARNEXT DATA    X'0000'          ; 089F 0000  and the one behind it  --  written by 08D8; read by 09D0 0CE6
LABELED  DATA    X'0000'          ; 08A0 0000  nonzero if the card has a label  --  written by 0887 0897; read by 0B0E 0C37
LABEL1   DATA    X'0000'          ; 08A1 0000  written by 0894; read by 0C50
LABEL2   DATA    X'0000'          ; 08A2 0000  written by 0896; read by 0C52
NAMERET  DATA    X'0000'          ; 08A3 0000  written by 08A4; read by 08BE
; GETNAME: a name from CHAR on into NAME1 and NAME2, blanks behind it: a letter, then letters, digits and
; points. All of it is read and four characters kept (seen: LONGNAME and LONG are one name).
GETNAME  STX     NAMERET          ; 08A4 60A3  called by 0892 0928 09EE 0B74 0B89
         CLR                      ; 08A5 0100
         STW     NAMELEN          ; 08A6 7105
         JSX     ISLETTER         ; 08A7 20FC
J08A8    JMP     NAMEINIT         ; 08A8 10AB
ERRL     LLB     X'CC'            ; 08A9 06CC  L: no letter where a name should be, or LIBR not in front of everything
         JMP     ERROR            ; 08AA 1463
NAMEINIT LDW     BLANKS1          ; 08AB 86C4
         STW     NAME1            ; 08AC 70CF
         STW     NAME2            ; 08AD 70D0
NAMEKEEP LDW     NAMELEN          ; 08AE 8105
         ADD     D08D1            ; 08AF A0D1
         CAX                      ; 08B0 0130
         LDW     CHAR             ; 08B1 809E
         STB     *0               ; 08B2 3800
         LDW     NAMELEN          ; 08B3 8105
         ADD     K0001            ; 08B4 A007
         STW     NAMELEN          ; 08B5 7105
         CMW     K0004            ; 08B6 F00D
         SLS                      ; 08B7 0840
         JMP     NAMEREST         ; 08B8 10BC
         JSX     NAMECHAR         ; 08B9 20C1
         JMP     NAMEKEEP         ; 08BA 10AE
         JMP     NAMEDONE         ; 08BB 10BE
NAMEREST JSX     NAMECHAR         ; 08BC 20C1
         JMP     NAMEREST         ; 08BD 10BC
NAMEDONE LDX     NAMERET          ; 08BE 90A3
         JSX     *0               ; 08BF 2800
NAMCHRET DATA    X'0000'          ; 08C0 0000  written by 08C1; read by 08CB 08CD
NAMECHAR STX     NAMCHRET         ; 08C1 60C0  the next character; back to the word behind the call if a name can go on with it, else one past  --  called by 08B9 08BC
         JSX     NEXTCHAR         ; 08C2 20D3
         JSX     ISLETTER         ; 08C3 20FC
J08C4    JMP     NAMESTOP         ; 08C4 10CD
J08C5    JSX     ISDIGIT          ; 08C5 2108
J08C6    JMP     NAMESTOP         ; 08C6 10CD
J08C7    LDW     CHAR             ; 08C7 809E
         CLB     X'AE'            ; 08C8 07AE
         SNE                      ; 08C9 0870
         JMP     NAMESTOP         ; 08CA 10CD  not run
         LDX     NAMCHRET         ; 08CB 90C0
         JSX     *1               ; 08CC 2801
NAMESTOP LDX     NAMCHRET         ; 08CD 90C0
         JSX     *0               ; 08CE 2800
NAME1    DATA    X'0000'          ; 08CF 0000  written by 08AC 0C51; read by 0893 092D 0998 09A7 ...
NAME2    DATA    X'0000'          ; 08D0 0000  written by 08AD 0C53; read by 0895 0936 099C 09A9 ...
D08D1    DATA    X'119E'          ; 08D1 119E  NAME1's byte address  --  JMP X'19E'; read by 08AF
CHARRET  DATA    X'0000'          ; 08D2 0000  written by 08D3; read by 08DF
NEXTCHAR STX     CHARRET          ; 08D3 60D2  step CHAR and CHARNEXT along; A is kept  --  called by 0888 08C2 08E7 0958 09D4 09D5 09DC 09EB 0A14 0A16 0A19 0A22 0A24 0A41 0A5B 0A61 0AA0 0AC4 0B83 0B94 0BF9 0CB0 0CCA 0CFD 0D30 0E64
         STW     SAVEA            ; 08D4 70DC
         LDX     CHARPTR          ; 08D5 95CA
         CLR                      ; 08D6 0100
         LDB     *1               ; 08D7 5801
         STW     CHARNEXT         ; 08D8 709F
         LDB     *0               ; 08D9 5800
         STW     CHAR             ; 08DA 709E
         IXS     1                ; 08DB 0401
SAVEA    DATA    X'0000'          ; 08DC 0000  A, for the routines from here to ISBLANK; the IXS skips it  --  written by 08D4 08FC 0908 0911 ...; read by 08DE 0906
         STX     CHARPTR          ; 08DD 65CA
         LDW     SAVEA            ; 08DE 80DC
         LDX     CHARRET          ; 08DF 90D2
         JSX     *0               ; 08E0 2800
BLANKRET DATA    X'0000'          ; 08E1 0000  written by 08E2; read by 08E5
BLANKS   STX     BLANKRET         ; 08E2 60E1  to the next character that is not a blank. Past the card it stops at the FF in CHAINEND  --  called by 0898 0929 095C 0CCB 0CFE
BLANKNXT JSX     ISBLANK          ; 08E3 2120
J08E4    JMP     BLANKGO          ; 08E4 10E7
J08E5    LDX     BLANKRET         ; 08E5 90E1
         JSX     *0               ; 08E6 2800
BLANKGO  JSX     NEXTCHAR         ; 08E7 20D3
         JMP     BLANKNXT         ; 08E8 10E3
; IFANY mask, IFNONE mask: test FLAGS. IFANY passes over the word behind the mask if any of the flags is set,
; IFNONE if none is. A is kept.
IFANY    STW     IFSAVEA          ; 08E9 70F2  called by 095D 09F7 0ACE 0C0F 0C2C 0C3E 0C81 0C95 0CD5
         LDW     *0               ; 08EA 8800
         AND     K7FFF            ; 08EB E0F3
         AND     FLAGS            ; 08EC E021
         SAZ                      ; 08ED 0800
         IXS     1                ; 08EE 0401
         SGM                      ; 08EF 0050
         LDW     IFSAVEA          ; 08F0 80F2
         JMP     *1               ; 08F1 1801
IFSAVEA  DATA    X'0000'          ; 08F2 0000  written by 08E9 08F4; read by 08F0 08FA
K7FFF    DATA    X'7FFF'          ; 08F3 7FFF  STW *X'7FF'; read by 08EB 08F6 0D56
IFNONE   STW     IFSAVEA          ; 08F4 70F2  called by 0971 09FA 0A26 0A68 0AA7 0AAB 0AAE 0AD1 0C8A 0C92 0D3A 0D45 0D48 0D4B
         LDW     *0               ; 08F5 8800
         AND     K7FFF            ; 08F6 E0F3
         AND     FLAGS            ; 08F7 E021
         SAZ                      ; 08F8 0800
         DXS     1                ; 08F9 0501
         LDW     IFSAVEA          ; 08FA 80F2
         JMP     *2               ; 08FB 1802
; ISLETTER, ISDIGIT, ISHEX, ISBLANK: what is CHAR? Back to the word behind the call for yes, one past it for no.
ISLETTER STW     SAVEA            ; 08FC 70DC  called by 08A7 08C3 09C1
         LDW     CHAR             ; 08FD 809E
         CLB     X'C0'            ; 08FE 07C0
         SGR                      ; 08FF 0880
         JMP     ISNO             ; 0900 1104
         CLB     X'DA'            ; 0901 07DA
         SGR                      ; 0902 0880
         JMP     ISYES            ; 0903 1106
ISNO     IXS     1                ; 0904 0401
NAMELEN  DATA    X'0000'          ; 0905 0000  the characters in the name so far; the IXS skips it  --  written by 08A6 08B5; read by 08AE 08B3
ISYES    LDW     SAVEA            ; 0906 80DC
         JMP     *0               ; 0907 1800
ISDIGIT  STW     SAVEA            ; 0908 70DC  called by 08C5 09C3 0A00 0D09
         LDW     CHAR             ; 0909 809E
         CLB     X'AF'            ; 090A 07AF
         SGR                      ; 090B 0880
         JMP     ISNO             ; 090C 1104
         CLB     X'B9'            ; 090D 07B9
         SLE                      ; 090E 0890
         JMP     ISNO             ; 090F 1104
         JMP     ISYES            ; 0910 1106
ISHEX    STW     SAVEA            ; 0911 70DC  called by 09D6
         LDW     CHAR             ; 0912 809E
         CLB     X'AF'            ; 0913 07AF
         SGR                      ; 0914 0880
         JMP     ISNO             ; 0915 1104
         CLB     X'C6'            ; 0916 07C6
         SLE                      ; 0917 0890
         JMP     ISNO             ; 0918 1104  not run
         CLB     X'B9'            ; 0919 07B9
         SGR                      ; 091A 0880
         JMP     ISYES            ; 091B 1106
         CLB     X'C0'            ; 091C 07C0
         SGR                      ; 091D 0880
         JMP     ISNO             ; 091E 1104  not run
         JMP     ISYES            ; 091F 1106
ISBLANK  STW     SAVEA            ; 0920 70DC  called by 0890 08E3
         LDW     CHAR             ; 0921 809E
         CLB     X'A0'            ; 0922 07A0
         SNE                      ; 0923 0870
         JMP     ISYES            ; 0924 1106
         JMP     ISNO             ; 0925 1104
; OPFIELD: find the operation in OPTABLE. An entry's third word is the instruction with the class, 1 to A, in its
; low four bits; or those are zero and the bits above them are the class, B to 16. CLASSES has a routine for each.
OPFIELD  LDW     CHARPTR          ; 0926 85CA
         STW     OPSTART          ; 0927 7176
         JSX     GETNAME          ; 0928 20A4
         JSX     BLANKS           ; 0929 20E2
         LDX     D0931            ; 092A 9131
OPNEXT   LDW     *0               ; 092B 8800
         STW     ENDADDR          ; 092C 75AD
         CMW     NAME1            ; 092D F0CF
         SNE                      ; 092E 0870
         JMP     OPSECOND         ; 092F 1135
OPSTEP   IXS     3                ; 0930 0403
D0931    DATA    X'0F07'          ; 0931 0F07  OPTABLE; the IXS skips it  --  read by 092A
         SAZ                      ; 0932 0800  A zero word ends the table
         JMP     OPNEXT           ; 0933 112B
         JMP     EXTCALL          ; 0934 1155
OPSECOND LDW     *1               ; 0935 8801  the name's other half
         CMW     NAME2            ; 0936 F0D0
         SEQ                      ; 0937 0860
         JMP     OPSTEP           ; 0938 1130
         LDW     *2               ; 0939 8802  the class, wherever it is, into the index
         SRLD    4                ; 093A 0A24
         STW     TEMP             ; 093B 71FF
         SLL     4                ; 093C 0A14
         STW     OPWORD           ; 093D 7149
         CLR                      ; 093E 0100
         SLLD    4                ; 093F 0A34
         LDX     TEMP             ; 0940 91FF
         SAZ                      ; 0941 0800
         CAX                      ; 0942 0130
         LDW     SKIPPING         ; 0943 8025  under a condition that failed? A name not in the table has not been asked this: EXTCALL assembles it (seen)
         SAZ                      ; 0944 0800
         JMP     SKIPCARD         ; 0945 114A
         SLM                      ; 0946 0040  local, for this one reference: the index is added to an address in SYM I's own page
         LDX     *X'177'          ; 0947 9977
         JSX     *0               ; 0948 2800
OPWORD   DATA    X'0000'          ; 0949 0000  the instruction  --  written by 093D 095A 0AC3 0CC9 ...; read by 0C72 0C9F 0CC7 0CE3 ...
SKIPCARD CXA                      ; 094A 0140  only TRUE and FALS, one deeper, and ENDC, one back, count. END does not end anything here (seen)
         CLB     X'14'            ; 094B 0714
         LDW     K0001            ; 094C 8007
         SLE                      ; 094D 0890
         JMP     SKIPDEEP         ; 094E 1152
         CMP                      ; 094F 0110
         SEQ                      ; 0950 0860
         JMP     NEXTCARD         ; 0951 105D
SKIPDEEP ADD     SKIPPING         ; 0952 A025
         STW     SKIPPING         ; 0953 7025
         JMP     NEXTCARD         ; 0954 105D
; EXTCALL: an operation that is not in the table is a name to be called (seen): an SMB for its page, a JSX, and
; the operands behind that as addresses, X'8000' on the last. The name can be one the program defines, by label
; or EQU (seen).
EXTCALL  LDW     OPSTART          ; 0955 8176  back to the front of the name, to read it as an expression
         SUB     K0001            ; 0956 B007
         STW     CHARPTR          ; 0957 75CA
         JSX     NEXTCHAR         ; 0958 20D3
         LDW     K0080            ; 0959 8008  SMB
         STW     OPWORD           ; 095A 7149
         JSX     PUTSMB           ; 095B 2542
         JSX     BLANKS           ; 095C 20E2
         JSX     IFANY            ; 095D 20E9
         DATA    X'8004'          ; 095E 8004  argument 1 of 095D; LDW 4
J095F    JMP     EXTKNOWN         ; 095F 1170
J0960    LDX     SYMAT            ; 0960 9018  not defined: the JSX goes on the same chain as the SMB
         LDW     *1               ; 0961 8801
         STW     VALUE            ; 0962 701F
         JSX     FORWARD          ; 0963 22CD
EXTJSX   LDW     VALUE            ; 0964 801F
         AND     K07FF            ; 0965 E4BC
         ORI     KJSX             ; 0966 C177
         STW     VALUE            ; 0967 701F
         JSX     HEXLOC           ; 0968 26B4
         JSX     PUTWORD          ; 0969 22EA
         JSX     ADVANCE          ; 096A 2456
         LDW     CHAR             ; 096B 809E  any operands?
         CLB     X'FF'            ; 096C 07FF
         SNE                      ; 096D 0870
         JMP     CARDDONE         ; 096E 1479
         JMP     ARGS             ; 096F 14B1
EXTKNOWN LDW     K0080            ; 0970 8008  defined, with the loader code its value asks for
         JSX     IFNONE           ; 0971 20F4
         DATA    X'8002'          ; 0972 8002  argument 1 of 0971; LDW 2
         LDW     K00C0            ; 0973 8004  not run
J0974    STW     LCODE            ; 0974 7023
         JMP     EXTJSX           ; 0975 1164
OPSTART  DATA    X'0000'          ; 0976 0000  where the operation began on the card  --  written by 0927; read by 0955
KJSX     DATA    X'2000'          ; 0977 2000  JSX 0; read by 0966
; CLASSES: the routine for each class, 1 to 16, X'177' being where class 0 would be.
         DATA    X'0C87'          ; 0978 0C87  1: a word reference -- DOWORD  --  CLASSES:
         DATA    X'0CCE'          ; 0979 0CCE  2: a byte reference -- DOBYTREF
         DATA    X'0CDC'          ; 097A 0CDC  3: a number of four bits -- DOFOUR
         DATA    X'0CE6'          ; 097B 0CE6  4: a shift -- DOSHIFT
         DATA    X'0D07'          ; 097C 0D07  5: HLT -- DOHLT
         DATA    X'0D0C'          ; 097D 0D0C  6: no operand -- DOPLAIN
         DATA    X'0D0F'          ; 097E 0D0F  7: eight bits -- DOEIGHT
         DATA    X'0D21'          ; 097F 0D21  8: DIN and DOT -- DODIO
         DATA    X'0D32'          ; 0980 0D32  9: MPY and DIV -- DOMPY
         DATA    X'0D3F'          ; 0981 0D3F  A: SMB -- DOSMB
         DATA    X'0C37'          ; 0982 0C37  B: EQU -- DOEQU
         DATA    X'0A99'          ; 0983 0A99  C: DATA and D -- DODATA
         DATA    X'0C0E'          ; 0984 0C0E  D: RES -- DORES
         DATA    X'0C24'          ; 0985 0C24  E: ORIG -- DOORIG
         DATA    X'0B85'          ; 0986 0B85  F: NTRY -- DONTRY
         DATA    X'0B87'          ; 0987 0B87  10: LOAD -- DOLOAD
         DATA    X'0B70'          ; 0988 0B70  11: LIBR -- DOLIBR
         DATA    X'0D65'          ; 0989 0D65  12: END -- DOEND
         DATA    X'0AC0'          ; 098A 0AC0  13: BYTE -- DOBYTE
         DATA    X'085D'          ; 098B 085D  14: ENDC -- NEXTCARD
         DATA    X'0BE1'          ; 098C 0BE1  15: TRUE -- DOTRUE
         DATA    X'0BE3'          ; 098D 0BE3  16: FALS -- DOFALS
LOOKRET  DATA    X'0000'          ; 098E 0000  written by 098F; read by 09A1 09B7
; LOOKUP: the symbol in NAME1 and NAME2, made if it is not there. A comes back with the address of its flags word;
; the return is behind the call for an old one, one past for a new. An entry is four words: the name in two, the
; flags, and the value, or for a name not yet defined the location of the last word to want it, FFFF at first.
LOOKUP   STX     LOOKRET          ; 098F 618E  called by 09EF 0B16 0B8A 0C44
         LDX     SYMFREE          ; 0990 9003
LOOKNEXT CXA                      ; 0991 0140
         ADD     K0004            ; 0992 A00D
         CMW     SYMTOP           ; 0993 F026
         SNE                      ; 0994 0870
         JMP     LOOKNEW          ; 0995 11A3
         CAX                      ; 0996 0130
         LDW     *0               ; 0997 8800
         CMW     NAME1            ; 0998 F0CF
         SEQ                      ; 0999 0860
         JMP     LOOKNEXT         ; 099A 1191
         LDW     *1               ; 099B 8801
         CMW     NAME2            ; 099C F0D0
         SEQ                      ; 099D 0860
         JMP     LOOKNEXT         ; 099E 1191
         CXA                      ; 099F 0140
         ADD     K0002            ; 09A0 A005
         LDX     LOOKRET          ; 09A1 918E
         JSX     *0               ; 09A2 2800
LOOKNEW  LDX     SYMFREE          ; 09A3 9003
         LDW     INEQU            ; 09A4 8486  EQU's operand has to be defined already
         SAZ                      ; 09A5 0800
         JMP     ERRE             ; 09A6 143A
         LDW     NAME1            ; 09A7 80CF
         STW     *0               ; 09A8 7800
         LDW     NAME2            ; 09A9 80D0
         STW     *1               ; 09AA 7801
         LDW     FUNDEF           ; 09AB 801C
         STW     *2               ; 09AC 7802
         LDW     CHAINEND         ; 09AD 860A
         STW     *3               ; 09AE 7803
         CXA                      ; 09AF 0140
         SUB     K0004            ; 09B0 B00D
         STW     SYMFREE          ; 09B1 7003
         CMW     OBJPTR           ; 09B2 F647  once the object is about 690 words, or 345 relocatable, though twice that would go in (seen)
         SGR                      ; 09B3 0880
         JSX     ERRV             ; 09B4 22CA
         LDW     SYMFREE          ; 09B5 8003
         ADD     K0006            ; 09B6 A00C
         LDX     LOOKRET          ; 09B7 918E
         JSX     *1               ; 09B8 2801
TERMRET  DATA    X'0000'          ; 09B9 0000  written by 09BA; read by 0A34
; TERM: one term of an expression into VALUE, its kind or-ed into FLAGS. A name; a decimal number; X'...'; one or
; two characters in quotes; $ for the location; or nothing, in front of a comma, for zero.
TERM     STX     TERMRET          ; 09BA 61B9  called by 0A48 0A5C 0A62
         CLR                      ; 09BB 0100
         STW     VALUE            ; 09BC 701F
         LDW     CHAR             ; 09BD 809E
         CLB     X'D8'            ; 09BE 07D8
         SNE                      ; 09BF 0870
         JMP     TERMX            ; 09C0 11D0
         JSX     ISLETTER         ; 09C1 20FC
J09C2    JMP     TERMNAME         ; 09C2 11EE
J09C3    JSX     ISDIGIT          ; 09C3 2108
J09C4    JMP     TERMNUM          ; 09C4 1200
J09C5    CLB     X'A7'            ; 09C5 07A7
         SNE                      ; 09C6 0870
         JMP     TERMCHAR         ; 09C7 1216
         CLB     X'A4'            ; 09C8 07A4
         SNE                      ; 09C9 0870
         JMP     TERMLOC          ; 09CA 1224
         CLB     X'AC'            ; 09CB 07AC
         SNE                      ; 09CC 0870
         JMP     TERMABS          ; 09CD 1231
ERRP     LLB     X'D0'            ; 09CE 06D0  P: an expression that cannot be made out, or not of the kind wanted here  --  called by 0A73
         JMP     ERROR            ; 09CF 1463
TERMX    LDW     CHARNEXT         ; 09D0 809F
         CLB     X'A7'            ; 09D1 07A7
         SEQ                      ; 09D2 0860
         JMP     TERMNAME         ; 09D3 11EE  not run
         JSX     NEXTCHAR         ; 09D4 20D3
         JSX     NEXTCHAR         ; 09D5 20D3
HEXNEXT  JSX     ISHEX            ; 09D6 2111
J09D7    JMP     HEXADD           ; 09D7 11DE
QUOTE    LDW     CHAR             ; 09D8 809E  the quote at the end
         CLB     X'A7'            ; 09D9 07A7
         SEQ                      ; 09DA 0860
         JMP     ERRP             ; 09DB 11CE  not run
         JSX     NEXTCHAR         ; 09DC 20D3
         JMP     TERMABS          ; 09DD 1231
HEXADD   LDW     CHAR             ; 09DE 809E
         CLB     X'B9'            ; 09DF 07B9
         SLE                      ; 09E0 0890
         SUB     K0007            ; 09E1 B00F
         AND     K000F            ; 09E2 E1ED
         STW     CHAR             ; 09E3 709E
         LDW     VALUE            ; 09E4 801F
         SLA     3                ; 09E5 0913
         SNO                      ; 09E6 08A0  a fifth hexadecimal digit
         JMP     ERRP             ; 09E7 11CE
         SLL     1                ; 09E8 0A11
         ADD     CHAR             ; 09E9 A09E
         STW     VALUE            ; 09EA 701F
         JSX     NEXTCHAR         ; 09EB 20D3
         JMP     HEXNEXT          ; 09EC 11D6
K000F    DATA    X'000F'          ; 09ED 000F  read by 09E2 0A04 0D28 0EE2
TERMNAME JSX     GETNAME          ; 09EE 20A4
         JSX     LOOKUP           ; 09EF 218F
         SLL     0                ; 09F0 0A10  nothing: LOOKUP comes back here for an old name, and past it for a new
         STW     SYMAT            ; 09F1 7018
         CAX                      ; 09F2 0130
         LDW     *0               ; 09F3 8800
         ORI     FLAGS            ; 09F4 C021
         STW     FLAGS            ; 09F5 7021
         LDW     *1               ; 09F6 8801
         JSX     IFANY            ; 09F7 20E9  a label's value
         DATA    X'8200'          ; 09F8 8200  argument 1 of 09F7; LDW X'200'
J09F9    JMP     TERMVAL          ; 09F9 11FD
J09FA    JSX     IFNONE           ; 09FA 20F4  doubled for a byte address. EQU's is taken as it is
         DATA    X'8040'          ; 09FB 8040  argument 1 of 09FA; LDW X'40'
J09FC    SLL     1                ; 09FC 0A11
TERMVAL  STW     VALUE            ; 09FD 701F
         JMP     TERMEND          ; 09FE 1234
TEMP     DATA    X'0000'          ; 09FF 0000  OPFIELD's class, and RESOLVE's loader code  --  written by 093B 0B3D 0B4C 0B62 ...; read by 0940 0B55
TERMNUM  JSX     ISDIGIT          ; 0A00 2108
J0A01    JMP     NUMADD           ; 0A01 1203
J0A02    JMP     TERMABS          ; 0A02 1231
NUMADD   LDW     CHAR             ; 0A03 809E  ten times what there is and the digit; past 32767 is M (seen)
         AND     K000F            ; 0A04 E1ED
         STW     CHAR             ; 0A05 709E
         LDW     VALUE            ; 0A06 801F
         SLA     3                ; 0A07 0913
         SNO                      ; 0A08 08A0
         JSX     ERRM             ; 0A09 22C6  not run
         ADD     VALUE            ; 0A0A A01F
         SNO                      ; 0A0B 08A0
         JSX     ERRM             ; 0A0C 22C6
         ADD     VALUE            ; 0A0D A01F
         SNO                      ; 0A0E 08A0
         JSX     ERRM             ; 0A0F 22C6  not run
         ADD     CHAR             ; 0A10 A09E
         SNO                      ; 0A11 08A0
         JSX     ERRM             ; 0A12 22C6  not run
         STW     VALUE            ; 0A13 701F
         JSX     NEXTCHAR         ; 0A14 20D3
         JMP     TERMNUM          ; 0A15 1200
TERMCHAR JSX     NEXTCHAR         ; 0A16 20D3  one character is on the right with a zero in front
         LDW     CHAR             ; 0A17 809E
         STW     VALUE            ; 0A18 701F
         JSX     NEXTCHAR         ; 0A19 20D3
         LDW     CHAR             ; 0A1A 809E
         CLB     X'A7'            ; 0A1B 07A7
         SNE                      ; 0A1C 0870
         JMP     QUOTE            ; 0A1D 11D8
         LDW     VALUE            ; 0A1E 801F
         SLL     8                ; 0A1F 0A18
         ORI     CHAR             ; 0A20 C09E
         STW     VALUE            ; 0A21 701F
         JSX     NEXTCHAR         ; 0A22 20D3
         JMP     QUOTE            ; 0A23 11D8
TERMLOC  JSX     NEXTCHAR         ; 0A24 20D3
         LDW     LOC              ; 0A25 846D
         JSX     IFNONE           ; 0A26 20F4
         DATA    X'8040'          ; 0A27 8040  argument 1 of 0A26; LDW X'40'
J0A28    SLL     1                ; 0A28 0A11
LOCVAL   STW     VALUE            ; 0A29 701F
         CLR                      ; 0A2A 0100
         CMW     ABSOLUTE         ; 0A2B F024
         LDW     FREL             ; 0A2C 801B
         SEQ                      ; 0A2D 0860
         LDW     FABS             ; 0A2E 801A
         ORI     FLABEL           ; 0A2F C014
         JMP     TERMKIND         ; 0A30 1232
TERMABS  LDW     FABS             ; 0A31 801A
TERMKIND ORI     FLAGS            ; 0A32 C021
         STW     FLAGS            ; 0A33 7021
TERMEND  LDX     TERMRET          ; 0A34 91B9
         JSX     *0               ; 0A35 2800
; EXPR, EXPRBYTE: an expression into VALUE and FLAGS: terms with + and - between, a slash in front for a byte
; address. EXPRBYTE is for the byte instructions, which need no slash.
EXPRBYTE STX     EXPRRET          ; 0A36 6239  called by 0CD1
         LDW     FBYTE            ; 0A37 8019
         JMP     EXPRSET          ; 0A38 123C
EXPRRET  DATA    X'0000'          ; 0A39 0000  written by 0A36 0A3A; read by 0A52
EXPR     STX     EXPRRET          ; 0A3A 6239  called by 0A9A 0AA1 0BE5 0BFA 0C0E 0C2B 0C3D 0C88 0CB1 0CDC 0D0A 0D17 0D21 0D37 0D44 0D6A
         CLR                      ; 0A3B 0100
EXPRSET  STW     FLAGS            ; 0A3C 7021
         LDW     CHAR             ; 0A3D 809E
         CLB     X'AF'            ; 0A3E 07AF
         SEQ                      ; 0A3F 0860
         JMP     EXPRSIGN         ; 0A40 1244
         JSX     NEXTCHAR         ; 0A41 20D3
         LDW     FBYTE            ; 0A42 8019
         STW     FLAGS            ; 0A43 7021
EXPRSIGN LDW     CHAR             ; 0A44 809E
         CLB     X'AD'            ; 0A45 07AD
         SNE                      ; 0A46 0870
         JMP     EXPRNEG          ; 0A47 1261
         JSX     TERM             ; 0A48 21BA
EXPRNEXT LDW     CHAR             ; 0A49 809E  a + or a - goes on; anything else is the end of it
         LDX     D0A5F            ; 0A4A 925F
         CLB     X'AB'            ; 0A4B 07AB
         SNE                      ; 0A4C 0870
         JMP     EXPROP           ; 0A4D 1254
         LDX     D0A60            ; 0A4E 9260
         CLB     X'AD'            ; 0A4F 07AD
         SNE                      ; 0A50 0870
         JMP     EXPROP           ; 0A51 1254
         LDX     EXPRRET          ; 0A52 9239
         JSX     *0               ; 0A53 2800
EXPROP   STX     OPERATE          ; 0A54 601E  put the left side by, read the right, and go to add or subtract
         LDW     VALUE            ; 0A55 801F
         STW     VALUE1           ; 0A56 7020
         LDW     FLAGS            ; 0A57 8021
         STW     FLAGS1           ; 0A58 7022
         AND     FBYTE            ; 0A59 E019
         STW     FLAGS            ; 0A5A 7021
         JSX     NEXTCHAR         ; 0A5B 20D3
         JSX     TERM             ; 0A5C 21BA
         LDX     OPERATE          ; 0A5D 901E
         JMP     *0               ; 0A5E 1800
D0A5F    DATA    X'0A6C'          ; 0A5F 0A6C  EXPADD  --  read by 0A4A
D0A60    DATA    X'0A7F'          ; 0A60 0A7F  EXPSUB  --  read by 0A4E
EXPRNEG  JSX     NEXTCHAR         ; 0A61 20D3  a minus in front: the term must be absolute, unless it comes out zero or positive
         JSX     TERM             ; 0A62 21BA
         LDW     VALUE            ; 0A63 801F
         CMP                      ; 0A64 0110
         STW     VALUE            ; 0A65 701F
         SAM                      ; 0A66 0820
         JMP     EXPRNEXT         ; 0A67 1249  not run
         JSX     IFNONE           ; 0A68 20F4
         DATA    X'8002'          ; 0A69 8002  argument 1 of 0A68; LDW 2
J0A6A    JMP     EXPRNEXT         ; 0A6A 1249
         JMP     ERRP             ; 0A6B 11CE  not run
; EXPADD, EXPSUB: relocatable and absolute may be added, and absolute taken from relocatable, or relocatable from
; relocatable, which gives an absolute. An undefined name can only stand alone. The new kind is or-ed over the
; old, not put in its place, so that B-A+C, all labels, comes out absolute (seen), and 100-B relocatable (seen).
EXPADD   JSX     SUMFLAGS         ; 0A6C 228E
J0A6D    CLB     3                ; 0A6D 0703
         SNE                      ; 0A6E 0870
         JMP     EXPREL           ; 0A6F 1274
         CLB     4                ; 0A70 0704
         SNE                      ; 0A71 0870
         JMP     EXPABS           ; 0A72 127D
EXPBAD   JSX     ERRP             ; 0A73 21CE
EXPREL   LDW     FREL             ; 0A74 801B
EXPSUM   ORI     FLAGS            ; 0A75 C021
         STW     FLAGS            ; 0A76 7021
         LDW     VALUE            ; 0A77 801F
         ADD     VALUE1           ; 0A78 A020
         SNO                      ; 0A79 08A0
         JSX     ERRM             ; 0A7A 22C6  not run
         STW     VALUE            ; 0A7B 701F
         JMP     EXPRNEXT         ; 0A7C 1249
EXPABS   LDW     FABS             ; 0A7D 801A
         JMP     EXPSUM           ; 0A7E 1275
EXPSUB   LDW     VALUE            ; 0A7F 801F
         CMP                      ; 0A80 0110
         STW     VALUE            ; 0A81 701F
         JSX     SUMFLAGS         ; 0A82 228E
J0A83    CLB     4                ; 0A83 0704
         SNE                      ; 0A84 0870
         JMP     EXPABS           ; 0A85 127D
         CLB     2                ; 0A86 0702
         SNE                      ; 0A87 0870
         JMP     EXPABS           ; 0A88 127D
         LDW     VALUE1           ; 0A89 8020  relocatable and absolute, either way round: taken for relocatable unless it is negative
         ADD     VALUE            ; 0A8A A01F
         SAM                      ; 0A8B 0820
         JMP     EXPREL           ; 0A8C 1274
         JMP     EXPBAD           ; 0A8D 1273  not run
SUMFLAGS LDW     FLAGS            ; 0A8E 8021  both sides' flags added: 2 relocatable twice, 3 one of each, 4 absolute twice; anything else is an error  --  called by 0A6C 0A82
         ADD     FLAGS1           ; 0A8F A022
         AND     K001F            ; 0A90 E298
         CLB     4                ; 0A91 0704
         SLE                      ; 0A92 0890
         JMP     EXPBAD           ; 0A93 1273
         CLB     1                ; 0A94 0701
         SLE                      ; 0A95 0890
         JMP     *0               ; 0A96 1800
         JMP     EXPBAD           ; 0A97 1273  not run
K001F    DATA    X'001F'          ; 0A98 001F  read by 0A90
; DODATA: DATA and D. An expression to a word, commas between.
         JSX     DEFLABEL         ; 0A99 230D  DODATA:
         JSX     EXPR             ; 0A9A 223A
DATANEXT JSX     DATAWORD         ; 0A9B 22A5
         LDW     CHAR             ; 0A9C 809E
         CLB     X'AC'            ; 0A9D 07AC
         SEQ                      ; 0A9E 0860
         JMP     CARDDONE         ; 0A9F 1479
         JSX     NEXTCHAR         ; 0AA0 20D3
         JSX     EXPR             ; 0AA1 223A
         JMP     DATANEXT         ; 0AA2 129B
LASTARG  DATA    X'0000'          ; 0AA3 0000  X'8000' while the last operand of a call is put out  --  written by 0C7A 0CB9 0D39; read by 0AB3 0ABA
DATARET  DATA    X'0000'          ; 0AA4 0000  written by 0AA5; read by 0AB7
; DATAWORD: put out a word of 15 bits, for DATA and a call's operands. A name not yet defined goes on its chain as
; 3000, or 3800 for a call's last: a store-byte word, which nothing else on a chain can be.
DATAWORD STX     DATARET          ; 0AA5 62A4  called by 0A9B 0CB6 0CBA 0D3D
         JSX     HEXLOC           ; 0AA6 26B4
         JSX     IFNONE           ; 0AA7 20F4
         DATA    X'8004'          ; 0AA8 8004  argument 1 of 0AA7; LDW 4
J0AA9    JMP     DATAFWD          ; 0AA9 12B9
J0AAA    LDW     K0090            ; 0AAA 800A
         JSX     IFNONE           ; 0AAB 20F4
         DATA    X'8040'          ; 0AAC 8040  argument 1 of 0AAB; LDW X'40'
J0AAD    LDW     K00A0            ; 0AAD 800B
DATAKIND JSX     IFNONE           ; 0AAE 20F4
         DATA    X'8002'          ; 0AAF 8002  argument 1 of 0AAE; LDW 2
J0AB0    LDW     K00C0            ; 0AB0 8004
DATACODE STW     LCODE            ; 0AB1 7023
         LDW     VALUE            ; 0AB2 801F
         ORI     LASTARG          ; 0AB3 C2A3
DATAPUT  STW     VALUE            ; 0AB4 701F
         JSX     PUTWORD          ; 0AB5 22EA
         JSX     ADVANCE          ; 0AB6 2456
         LDX     DATARET          ; 0AB7 92A4
         JSX     *0               ; 0AB8 2800
DATAFWD  JSX     FORWARD          ; 0AB9 22CD
         LDW     LASTARG          ; 0ABA 82A3
         SRL     4                ; 0ABB 0A04
         ORI     K3000            ; 0ABC C2BF
         ORI     VALUE            ; 0ABD C01F
         JMP     DATAPUT          ; 0ABE 12B4
K3000    DATA    X'3000'          ; 0ABF 3000  STB 0; read by 0ABC
         JSX     EIGHTBIT         ; 0AC0 2516  BYTE a,b: one word. The comma is not looked at, and more than two are dropped (seen)  --  DOBYTE:
         LDW     VALUE            ; 0AC1 801F
         SLL     8                ; 0AC2 0A18
         STW     OPWORD           ; 0AC3 7149
         JSX     NEXTCHAR         ; 0AC4 20D3
         JMP     DOEIGHT          ; 0AC5 150F
ERRM     LLB     X'CD'            ; 0AC6 06CD  M: a number too big  --  called by 0A09 0A0C 0A0F 0A12 0A7A 0CE1 0D1E 0D26
         JMP     ERROR            ; 0AC7 1463
ERRB     LLB     X'C2'            ; 0AC8 06C2  B: a byte address where a word's is wanted  --  called by 0C8C
         JMP     ERROR            ; 0AC9 1463
ERRV     LLB     X'D6'            ; 0ACA 06D6  V: no room, or an address in another 2K page  --  called by 09B4 0C9C 0E3A
         JMP     ERROR            ; 0ACB 1463
FWDRET   DATA    X'0000'          ; 0ACC 0000  written by 0ACD; read by 0AE0
; FORWARD: if VALUE is a name not yet defined, make this word the head of its chain. VALUE becomes the old head
; in eleven bits, all ones at the chain's end; the listing gets a *. A byte reference cannot wait: P.
FORWARD  STX     FWDRET           ; 0ACD 62CC  called by 0963 0AB9 0C91 0D4E
         JSX     IFANY            ; 0ACE 20E9
         DATA    X'8004'          ; 0ACF 8004  argument 1 of 0ACE; LDW 4
J0AD0    JMP     FWDDONE          ; 0AD0 12E0
J0AD1    JSX     IFNONE           ; 0AD1 20F4
         DATA    X'8040'          ; 0AD2 8040  argument 1 of 0AD1; LDW X'40'
J0AD3    JMP     ERRP             ; 0AD3 11CE
FWDLINK  LDW     D0AE2            ; 0AD4 82E2
         STW     LINESTAR         ; 0AD5 76C1
         LDX     SYMAT            ; 0AD6 9018
         LDW     LOC              ; 0AD7 846D
         STW     *1               ; 0AD8 7801
         LDW     VALUE            ; 0AD9 801F
         LDX     K00C0            ; 0ADA 9004
         SAM                      ; 0ADB 0820  the old head: X'80', to be relocated, or X'C0' if there was none
         LDX     K0080            ; 0ADC 9008
         STX     LCODE            ; 0ADD 6023
         AND     K07FF            ; 0ADE E4BC
         STW     VALUE            ; 0ADF 701F
FWDDONE  LDX     FWDRET           ; 0AE0 92CC
         JSX     *0               ; 0AE1 2800
D0AE2    DATA    X'AAA0'          ; 0AE2 AAA0  * and a blank  --  '* '; read by 0AD4
ATKEYS   SML     1                ; 0AE3 0081  does the source come from the keyboard? One past the call for yes  --  called by 0AF4 0C64 0DDA
         LDW     SRCDEV           ; 0AE4 86D3
         CLB     X'EB'            ; 0AE5 07EB
         SEQ                      ; 0AE6 0860
         JMP     *0               ; 0AE7 1800
         JMP     *1               ; 0AE8 1801
PUTRET   DATA    X'0000'          ; 0AE9 0000  written by 0AEA; read by 0AFB
; PUTWORD: the word in VALUE at LOC, with its loader code LCODE: store it and, if the source is typed and SENSE 0
; down, print it. Under PREP neither.
PUTWORD  STX     PUTRET           ; 0AEA 62E9  called by 0969 0AB5 0C75 0CA2 0D50
         JSX     HEXVALUE         ; 0AEB 26CA
         LDW     PREP             ; 0AEC 8028
         SAZ                      ; 0AED 0800
         JMP     PUTDONE          ; 0AEE 12FB
         JSX     FIRST            ; 0AEF 22FD
PUTSTORE LDW     LCODE            ; 0AF0 8023
         JSX     PUTCODE          ; 0AF1 2625
         SS0                      ; 0AF2 08C0
         JMP     PUTSTAR          ; 0AF3 12F9
         JSX     ATKEYS           ; 0AF4 22E3
J0AF5    JMP     PUTSTAR          ; 0AF5 12F9
J0AF6    JSX     XPRINT           ; 0AF6 2029
         DATA    X'0EC0'          ; 0AF7 0EC0  argument 1 of 0AF6
         DATA    X'800F'          ; 0AF8 800F  argument 2 of 0AF6; LDW X'F'
PUTSTAR  LDW     BLANKS1          ; 0AF9 86C4
         STW     LINESTAR         ; 0AFA 76C1
PUTDONE  LDX     PUTRET           ; 0AFB 92E9
         JSX     *0               ; 0AFC 2800
; FIRST: at location 0 of a relocatable program, leave a pair in the object for the SIZE code, whose number is
; known only at END. RES 0 as the first card leaves two, and only the second is filled in: a bad tape (seen).
FIRST    LDW     LOC              ; 0AFD 846D  called by 0AEF 0C17
         ADD     ABSOLUTE         ; 0AFE A024
         SAZ                      ; 0AFF 0800
         JMP     *0               ; 0B00 1800
         STX     SAVE             ; 0B01 640D
         LDW     OBJPTR           ; 0B02 8647
         SRL     1                ; 0B03 0A01
         STW     SIZEAT           ; 0B04 75AC
         JSX     PUTCODE          ; 0B05 2625
         LDW     OBJPTR           ; 0B06 8647
         SRL     1                ; 0B07 0A01
         ADD     K0001            ; 0B08 A007
         STW     OBJBASE          ; 0B09 736B
         LDX     SAVE             ; 0B0A 940D
         JMP     *0               ; 0B0B 1800
DEFRET   DATA    X'0000'          ; 0B0C 0000  written by 0B0D 0C4D; read by 0B11
; DEFLABEL: the card's label, if it has one, is LOC. A new name is entered; one waited for is resolved; any
; other, even one that is only in an NTRY, is a duplicate (seen), so NTRY goes behind the label it names.
DEFLABEL STX     DEFRET           ; 0B0D 630C  called by 0A99 0C18 0CA3 0D0C 0D32 0D43
         LDW     LABELED          ; 0B0E 80A0
         SAZ                      ; 0B0F 0800
         JMP     DEFNAME          ; 0B10 1313
DEFDONE  LDX     DEFRET           ; 0B11 930C
         JSX     *0               ; 0B12 2800
DEFNAME  JSX     GETLABEL         ; 0B13 2450
J0B14    LDW     LOC              ; 0B14 846D
         STW     VALUE            ; 0B15 701F
         JSX     LOOKUP           ; 0B16 218F
         JMP     RESOLVE          ; 0B17 1328
         JSX     SETSYM           ; 0B18 231B
         JMP     DEFDONE          ; 0B19 1311
SETRET   DATA    X'0000'          ; 0B1A 0000  written by 0B1B; read by 0B26
SETSYM   STX     SETRET           ; 0B1B 631A  VALUE into the symbol whose flags word A has: a label, of the assembly's kind  --  called by 0B18 0B30
         CAX                      ; 0B1C 0130
         LDW     ABSOLUTE         ; 0B1D 8024
         CMW     K0000            ; 0B1E F015
         LDW     FREL             ; 0B1F 801B
         SEQ                      ; 0B20 0860
         LDW     FABS             ; 0B21 801A
         ORI     FLABEL           ; 0B22 C014
         STW     *0               ; 0B23 7800
         LDW     VALUE            ; 0B24 801F
         STW     *1               ; 0B25 7801
         LDX     SETRET           ; 0B26 931A
         JSX     *0               ; 0B27 2800
; RESOLVE: a name that has been waited for. Give it its value, and put that in each word on its chain by the
; word's kind: no operation code, an SMB for the value's page; 3000, all fifteen bits; 3800, those and X'8000';
; any other, the low eleven bits. EQU comes here too, with a value that then counts as a label's, so that a
; constant used in front of its EQU in a relocatable program is relocated by the loader (seen).
RESOLVE  CAX                      ; 0B28 0130
         LDW     *0               ; 0B29 8800
         ORE     FUNDEF           ; 0B2A D01C
         SAZ                      ; 0B2B 0800
         JMP     ERRD             ; 0B2C 136E
         LDW     *1               ; 0B2D 8801
         STW     LINK             ; 0B2E 736A
         CXA                      ; 0B2F 0140
         JSX     SETSYM           ; 0B30 231B
         AND     K07FF            ; 0B31 E4BC
         STW     LOWVALUE         ; 0B32 736D
         LDW     PREP             ; 0B33 8028
         SAZ                      ; 0B34 0800
         JMP     DEFDONE          ; 0B35 1311
FILLNEXT LDW     LINK             ; 0B36 836A
         AND     K07FF            ; 0B37 E4BC
         CMW     K07FF            ; 0B38 F4BC  the end of the chain
         SNE                      ; 0B39 0870
         JMP     DEFDONE          ; 0B3A 1311
         CAX                      ; 0B3B 0130
         LDW     K0080            ; 0B3C 8008
         STW     TEMP             ; 0B3D 71FF
         LDW     ABSOLUTE         ; 0B3E 8024
         SAZ                      ; 0B3F 0800
         JMP     FILLWORD         ; 0B40 1342
         SLLD    1                ; 0B41 0A31  in a relocatable object a pair to a word
FILLWORD CXA                      ; 0B42 0140
         ADD     OBJBASE          ; 0B43 A36B
         SUB     ORGLOW           ; 0B44 B013
         CAX                      ; 0B45 0130
         LDW     *0               ; 0B46 8800  the next on the chain, before this is written over
         STW     LINK             ; 0B47 736A
         SRL     11               ; 0B48 0A0B
         SAZ                      ; 0B49 0800
         JMP     FILLKIND         ; 0B4A 1358
         LDW     K00C0            ; 0B4B 8004  a page selection, absolute: in a relocatable program that is the page counted from its own start
         STW     TEMP             ; 0B4C 71FF
         LDW     VALUE            ; 0B4D 801F
         SRL     10               ; 0B4E 0A0A
         ORI     D0B6C            ; 0B4F C36C
FILLPUT  STW     *0               ; 0B50 7800  and the loader code in front, if there is one
         LDW     ABSOLUTE         ; 0B51 8024
         SAZ                      ; 0B52 0800
         JMP     FILLNEXT         ; 0B53 1336
         DXS     1                ; 0B54 0501
         LDW     TEMP             ; 0B55 81FF
         STW     *0               ; 0B56 7800
         JMP     FILLNEXT         ; 0B57 1336
FILLKIND CLB     6                ; 0B58 0706
         SNE                      ; 0B59 0870
         JMP     FILLDATA         ; 0B5A 1366
         CLB     7                ; 0B5B 0707
         SNE                      ; 0B5C 0870
         JMP     FILLLAST         ; 0B5D 1361
         SRC     5                ; 0B5E 0A45
         ORI     LOWVALUE         ; 0B5F C36D
         JMP     FILLPUT          ; 0B60 1350
FILLLAST LDW     K0090            ; 0B61 800A
         STW     TEMP             ; 0B62 71FF
         LDW     VALUE            ; 0B63 801F
         ORI     K8000            ; 0B64 C016
         JMP     FILLPUT          ; 0B65 1350
FILLDATA LDW     K0090            ; 0B66 800A
         STW     TEMP             ; 0B67 71FF
         LDW     VALUE            ; 0B68 801F
         JMP     FILLPUT          ; 0B69 1350
LINK     DATA    X'0000'          ; 0B6A 0000  written by 0B2E 0B47; read by 0B36
OBJBASE  DATA    X'002C'          ; 0B6B 002C  where location 0, or ORIG's page, is in the object  --  written by 087F 0B09; read by 0B43
D0B6C    DATA    X'0080'          ; 0B6C 0080  SML 0  --  read by 0B4F
LOWVALUE DATA    X'0000'          ; 0B6D 0000  the value's low eleven bits  --  written by 0B32; read by 0B5F
ERRD     LLB     X'C4'            ; 0B6E 06C4  D: a name defined twice
         JMP     ERROR            ; 0B6F 1463
; DOLIBR: LIBR, the names a library module goes by, code 1 and the name in eight characters. Only in front of
; everything, and not for SA (seen in the forms session).
         LDW     ABSOLUTE         ; 0B70 8024  DOLIBR:
         ORI     LOC              ; 0B71 C46D
         SAZ                      ; 0B72 0800
         JMP     ERRL             ; 0B73 10A9
LIBRNEXT JSX     GETNAME          ; 0B74 20A4
         LDW     NAME1            ; 0B75 80CF
         STW     VALUE            ; 0B76 701F
         LDW     K0001            ; 0B77 8007
         JSX     PUTCODE          ; 0B78 2625
         LDW     NAME2            ; 0B79 80D0
         JSX     PUTOBJ           ; 0B7A 2631
         LDW     BLANKS1          ; 0B7B 86C4
         JSX     PUTOBJ           ; 0B7C 2631
         LDW     BLANKS1          ; 0B7D 86C4
         JSX     PUTOBJ           ; 0B7E 2631
         LDW     CHAR             ; 0B7F 809E
         CLB     X'AC'            ; 0B80 07AC
         SEQ                      ; 0B81 0860
         JMP     CARDDONE         ; 0B82 1479
         JSX     NEXTCHAR         ; 0B83 20D3
         JMP     LIBRNEXT         ; 0B84 1374
         LDW     FNTRY            ; 0B85 801D  NTRY: mark each name  --  DONTRY:
         JMP     MARKSET          ; 0B86 1388
         LDW     FUNDEF           ; 0B87 801C  LOAD: the flag a name not defined has anyway, so this only enters it, and the tape names it as wanted  --  DOLOAD:
MARKSET  STW     WANTED           ; 0B88 7396
MARKNEXT JSX     GETNAME          ; 0B89 20A4
         JSX     LOOKUP           ; 0B8A 218F
         SLL     0                ; 0B8B 0A10  nothing: LOOKUP comes back here for an old name, and past it for a new
         CAX                      ; 0B8C 0130
         LDW     *0               ; 0B8D 8800
         ORI     WANTED           ; 0B8E C396
         STW     *0               ; 0B8F 7800
         LDW     CHAR             ; 0B90 809E
         CLB     X'AC'            ; 0B91 07AC
         SEQ                      ; 0B92 0860
         JMP     CARDDONE         ; 0B93 1479
         JSX     NEXTCHAR         ; 0B94 20D3
         JMP     MARKNEXT         ; 0B95 1389
WANTED   DATA    X'0000'          ; 0B96 0000  the flags NTRY or LOAD sets, or that NEXTWITH looks for  --  written by 0B88 0BAA 0D74; read by 0B8E 0BCC 0BCD
NTRYRET  DATA    X'0000'          ; 0B97 0000  written by 0B98; read by 0B9E
PUTNTRY  STX     NTRYRET          ; 0B98 6397  the names in NTRYs that are labels, code 5  --  called by 0D8F
         LDW     K0005            ; 0B99 8006
         STW     LCODE            ; 0B9A 7023
         LDW     FNTRY            ; 0B9B 801D
         ORI     FLABEL           ; 0B9C C014
         JSX     PUTNAMES         ; 0B9D 23A9
         LDX     NTRYRET          ; 0B9E 9397
         JSX     *0               ; 0B9F 2800
EXTNRET  DATA    X'0000'          ; 0BA0 0000  written by 0BA1; read by 0BA6
PUTEXTN  STX     EXTNRET          ; 0BA1 63A0  the names not defined, code 2  --  called by 0D90
         LDW     K0002            ; 0BA2 8005
         STW     LCODE            ; 0BA3 7023
         LDW     FUNDEF           ; 0BA4 801C
         JSX     PUTNAMES         ; 0BA5 23A9
         LDX     EXTNRET          ; 0BA6 93A0
         JSX     *0               ; 0BA7 2800
NAMESRET DATA    X'0000'          ; 0BA8 0000  written by 0BA9; read by 0BC3
PUTNAMES STX     NAMESRET         ; 0BA9 63A8  for each: the code in LCODE, the name in eight characters, and its value or its chain's head  --  called by 0B9D 0BA5
         STW     WANTED           ; 0BAA 7396
         LDW     ABSOLUTE         ; 0BAB 8024
         SAZ                      ; 0BAC 0800
         JMP     NAMESEND         ; 0BAD 13C3  not run
         LDW     SYMTOP           ; 0BAE 8026
         STW     SYMNOW           ; 0BAF 73E0
PUTNAME  JSX     NEXTWITH         ; 0BB0 23C7
         JMP     NAMESEND         ; 0BB1 13C3
         LDX     SYMNOW           ; 0BB2 93E0
         LDW     *0               ; 0BB3 8800
         STW     VALUE            ; 0BB4 701F
         LDW     LCODE            ; 0BB5 8023
         JSX     PUTCODE          ; 0BB6 2625
         LDX     SYMNOW           ; 0BB7 93E0
         LDW     *1               ; 0BB8 8801
         JSX     PUTOBJ           ; 0BB9 2631
         LDW     BLANKS1          ; 0BBA 86C4
         JSX     PUTOBJ           ; 0BBB 2631
         LDW     BLANKS1          ; 0BBC 86C4
         JSX     PUTOBJ           ; 0BBD 2631
         LDX     SYMNOW           ; 0BBE 93E0
         LDW     *3               ; 0BBF 8803
         STW     VALUE            ; 0BC0 701F
         JSX     PUTOBJ           ; 0BC1 2631
         JMP     PUTNAME          ; 0BC2 13B0
NAMESEND LDX     NAMESRET         ; 0BC3 93A8
         JSX     *0               ; 0BC4 2800
         DATA    X'0000'          ; 0BC5 0000  nothing refers to it
WITHRET  DATA    X'0000'          ; 0BC6 0000  written by 0BC7; read by 0BD0 0BD2
NEXTWITH STX     WITHRET          ; 0BC7 63C6  the next symbol with all the flags in WANTED; behind the call if there are no more, else one past  --  called by 0BB0 0D75
WITHNEXT JSX     NEXTSYM          ; 0BC8 23D5
         JMP     WITHNONE         ; 0BC9 13D2
         CAX                      ; 0BCA 0130
         LDW     *2               ; 0BCB 8802
         AND     WANTED           ; 0BCC E396
         ORE     WANTED           ; 0BCD D396
         SAZ                      ; 0BCE 0800
         JMP     WITHNEXT         ; 0BCF 13C8
         LDX     WITHRET          ; 0BD0 93C6
         JSX     *1               ; 0BD1 2801
WITHNONE LDX     WITHRET          ; 0BD2 93C6
         JSX     *0               ; 0BD3 2800
SYMRET   DATA    X'0000'          ; 0BD4 0000  written by 0BD5; read by 0BDC 0BDE
NEXTSYM  STX     SYMRET           ; 0BD5 63D4  the next symbol, its address in A and SYMNOW; behind the call if there are no more, else one past  --  called by 05E5 0BC8
         LDW     SYMNOW           ; 0BD6 83E0
         SUB     K0004            ; 0BD7 B00D
         STW     SYMNOW           ; 0BD8 73E0
         CMW     SYMFREE          ; 0BD9 F003
         SNE                      ; 0BDA 0870
         JMP     SYMNONE          ; 0BDB 13DE
         LDX     SYMRET           ; 0BDC 93D4
         JSX     *1               ; 0BDD 2801
SYMNONE  LDX     SYMRET           ; 0BDE 93D4
         JSX     *0               ; 0BDF 2800
SYMNOW   DATA    X'0000'          ; 0BE0 0000  written by 05E3 0BAF 0BD8 0D72; read by 0BB2 0BB7 0BBE 0BD6 ...
; DOTRUE, DOFALS: two expressions with =, < or > between. TRUE goes on assembling if that holds and FALS if it does
; not (seen, all three); else the cards up to the ENDC are passed over. The skip for the test is put in the code.
         LDX     K0001            ; 0BE1 9007  DOTRUE:
         JMP     CONDSET          ; 0BE2 13E4
         LDX     K0000            ; 0BE3 9015  DOFALS:
CONDSET  STX     ISTRUE           ; 0BE4 640C
         JSX     EXPR             ; 0BE5 223A
         LDW     CHAR             ; 0BE6 809E
         LDX     D0C09            ; 0BE7 9409
         CLB     X'BD'            ; 0BE8 07BD
         SNE                      ; 0BE9 0870
         JMP     CONDTEST         ; 0BEA 13F5
         LDX     D0C0A            ; 0BEB 940A
         CLB     X'BC'            ; 0BEC 07BC
         SNE                      ; 0BED 0870
         JMP     CONDTEST         ; 0BEE 13F5
         LDX     D0C0B            ; 0BEF 940B
         CLB     X'BE'            ; 0BF0 07BE
         SNE                      ; 0BF1 0870
         JMP     CONDTEST         ; 0BF2 13F5
         LLB     X'C3'            ; 0BF3 06C3  C: none of the three
         JMP     ERROR            ; 0BF4 1463
CONDTEST STX     TRUETEST         ; 0BF5 6406
         STX     FALSTEST         ; 0BF6 6400
         LDW     VALUE            ; 0BF7 801F
         STW     SAVE             ; 0BF8 740D
         JSX     NEXTCHAR         ; 0BF9 20D3
         JSX     EXPR             ; 0BFA 223A
         LDW     SAVE             ; 0BFB 840D
         CMW     VALUE            ; 0BFC F01F
         LDW     ISTRUE           ; 0BFD 840C
         SAZ                      ; 0BFE 0800
         JMP     TRUETEST         ; 0BFF 1406
FALSTEST DATA    X'0000'          ; 0C00 0000  SEQ, SLS or SGR  --  run: an instruction stored here; written by 0BF6
         DATA    X'105D'          ; 0C01 105D  JMP X'5D'
CONDSKIP LDW     SKIPPING         ; 0C02 8025  ran with EXR 02, 03
         ADD     K0001            ; 0C03 A007
         STW     SKIPPING         ; 0C04 7025
         JMP     NEXTCARD         ; 0C05 105D
TRUETEST DATA    X'0000'          ; 0C06 0000  SEQ, SLS or SGR  --  run: an instruction stored here; written by 0BF5
         JMP     CONDSKIP         ; 0C07 1402
         JMP     NEXTCARD         ; 0C08 105D
D0C09    DATA    X'0860'          ; 0C09 0860  SEQ  --  read by 0BE7
D0C0A    DATA    X'0840'          ; 0C0A 0840  SLS  --  read by 0BEB
D0C0B    DATA    X'0880'          ; 0C0B 0880  SGR  --  read by 0BEF
ISTRUE   DATA    X'0000'          ; 0C0C 0000  1 for TRUE, 0 for FALS  --  written by 0BE4; read by 0BFD
SAVE     DATA    X'0000'          ; 0C0D 0000  CONDTEST's left side, and FIRST's return  --  written by 0B01 0BF8; read by 0B0A 0BFB
; DORES: RES n, n absolute and not negative. The words are zeros in the object, and are not listed as they go in.
         JSX     EXPR             ; 0C0E 223A  DORES:
         JSX     IFANY            ; 0C0F 20E9
         DATA    X'8002'          ; 0C10 8002  argument 1 of 0C0F; LDW 2
         JMP     ERRP             ; 0C11 11CE  not run
J0C12    LDW     VALUE            ; 0C12 801F
         SAP                      ; 0C13 0810
         JMP     ERRP             ; 0C14 11CE
         STW     ENDADDR          ; 0C15 75AD
         STW     STEP             ; 0C16 7462
         JSX     FIRST            ; 0C17 22FD
J0C18    JSX     DEFLABEL         ; 0C18 230D
         JSX     ADVANCE          ; 0C19 2456
         CLR                      ; 0C1A 0100
         STW     VALUE            ; 0C1B 701F
RESNEXT  LDX     ENDADDR          ; 0C1C 95AD
         DXS     1                ; 0C1D 0501
         JMP     RESWORD          ; 0C1E 1420
         JMP     CARDDONE         ; 0C1F 1479
RESWORD  STX     ENDADDR          ; 0C20 65AD
         LDW     K00C0            ; 0C21 8004
         JSX     PUTCODE          ; 0C22 2625
         JMP     RESNEXT          ; 0C23 141C
; DOORIG: ORIG, in an absolute program with nothing in it yet. Anywhere else the card is a call of an external
; named ORIG (seen).
         LDW     LOC              ; 0C24 846D  DOORIG:
         SAZ                      ; 0C25 0800
         JMP     EXTCALL          ; 0C26 1155
         LDW     ABSOLUTE         ; 0C27 8024
         SAZ                      ; 0C28 0800
         JMP     ORIGSET          ; 0C29 142B
         JMP     EXTCALL          ; 0C2A 1155
ORIGSET  JSX     EXPR             ; 0C2B 223A
         JSX     IFANY            ; 0C2C 20E9
         DATA    X'8002'          ; 0C2D 8002  argument 1 of 0C2C; LDW 2
         JMP     ERRP             ; 0C2E 11CE  not run
J0C2F    LDW     VALUE            ; 0C2F 801F
         SAP                      ; 0C30 0810
         JMP     ERRP             ; 0C31 11CE  not run
         STW     ORIGIN           ; 0C32 75AA
         STW     LOC              ; 0C33 746D
         AND     K07FF            ; 0C34 E4BC
         STW     ORGLOW           ; 0C35 7013
         JMP     CARDDONE         ; 0C36 1479
; DOEQU: EQU, which must have a label, and an operand all of whose names are defined; its kind goes with it.
         LDW     LABELED          ; 0C37 80A0  DOEQU:
         SAZ                      ; 0C38 0800
         JMP     EQUSET           ; 0C39 143C
ERRE     LLB     X'C5'            ; 0C3A 06C5  E: EQU without a label, or of something not defined
         JMP     ERROR            ; 0C3B 1463
EQUSET   STX     INEQU            ; 0C3C 6486
         JSX     EXPR             ; 0C3D 223A
         JSX     IFANY            ; 0C3E 20E9
         DATA    X'8003'          ; 0C3F 8003  argument 1 of 0C3E; LDW 3
         JMP     ERRP             ; 0C40 11CE  not run
J0C41    JSX     GETLABEL         ; 0C41 2450
EQUNAME  CLR                      ; 0C42 0100
         STW     INEQU            ; 0C43 7486
         JSX     LOOKUP           ; 0C44 218F
         JMP     EQUOLD           ; 0C45 144C
         CAX                      ; 0C46 0130
         LDW     FLAGS            ; 0C47 8021
         STW     *0               ; 0C48 7800
         LDW     VALUE            ; 0C49 801F
         STW     *1               ; 0C4A 7801
         JMP     CARDDONE         ; 0C4B 1479
EQUOLD   LDX     D0C4F            ; 0C4C 944F  the name is known already: RESOLVE, to come back to CARDDONE
         STX     DEFRET           ; 0C4D 630C
         JMP     RESOLVE          ; 0C4E 1328
D0C4F    DATA    X'0C79'          ; 0C4F 0C79  CARDDONE  --  read by 0C4C
GETLABEL LDW     LABEL1           ; 0C50 80A1  the card's label into NAME1 and NAME2  --  called by 0B13 0C41
         STW     NAME1            ; 0C51 70CF
         LDW     LABEL2           ; 0C52 80A2
         STW     NAME2            ; 0C53 70D0
         JMP     *0               ; 0C54 1800
ADVRET   DATA    X'0000'          ; 0C55 0000  written by 0C56; read by 0C60
ADVANCE  STX     ADVRET           ; 0C56 6455  move LOC on by STEP. A program is held to the 2K page it starts in (seen)  --  called by 096A 0AB6 0C19 0C76 0CA4 0D51
         LDW     LOC              ; 0C57 846D
         ADD     STEP             ; 0C58 A462
         STW     LOC              ; 0C59 746D
         ORE     ORIGIN           ; 0C5A D5AA
         SRL     11               ; 0C5B 0A0B
         SAZ                      ; 0C5C 0800
         JMP     ERRV             ; 0C5D 12CA
         LDW     K0001            ; 0C5E 8007
         STW     STEP             ; 0C5F 7462
         LDX     ADVRET           ; 0C60 9455
         JSX     *0               ; 0C61 2800
STEP     DATA    X'0001'          ; 0C62 0001  the words to go on by: 1, but for RES  --  written by 0C16 0C5F; read by 0C58
; ERROR: its letter is in A. With a typed source it is printed and the card forgotten; type it again. Else FATAL.
ERROR    STB     ERRCHAR+1        ; 0C63 30D9
         JSX     ATKEYS           ; 0C64 22E3
J0C65    JMP     ERRSTOP          ; 0C65 146A
J0C66    JSX     XPRINT           ; 0C66 2029
         DATA    X'0C6C'          ; 0C67 0C6C  argument 1 of 0C66
         DATA    X'8002'          ; 0C68 8002  argument 2 of 0C66; LDW 2
J0C69    JMP     CARD             ; 0C69 1060
ERRSTOP  SML     1                ; 0C6A 0081
         JMP     FATAL            ; 0C6B 17D8
ERRCHAR  DATA    X'0000'          ; 0C6C 0000  written by 0C63; read by 07D9
LOC      DATA    X'0000'          ; 0C6D 0000  the location counter  --  written by 05C6 05CC 086D 0C33 ...; read by 05C1 05EA 0601 0A25 ...
OPRET    DATA    X'0000'          ; 0C6E 0000  written by 0C6F; read by 0C77
PUTOP    STX     OPRET            ; 0C6F 646E  put out OPWORD, absolute, and move LOC on  --  called by 0D0D 0D36 0D5A
         LDW     K00C0            ; 0C70 8004
         STW     LCODE            ; 0C71 7023
         LDW     OPWORD           ; 0C72 8149
         STW     VALUE            ; 0C73 701F
         JSX     HEXLOC           ; 0C74 26B4
         JSX     PUTWORD          ; 0C75 22EA
         JSX     ADVANCE          ; 0C76 2456
         LDX     OPRET            ; 0C77 946E
         JSX     *0               ; 0C78 2800
CARDDONE CLR                      ; 0C79 0100  no label on the next printed line, and no last operand
         STW     LASTARG          ; 0C7A 72A3
         LDW     BLANKS1          ; 0C7B 86C4
         STW     LINELOC          ; 0C7C 76C2
         STW     LINELOC2         ; 0C7D 76C3
         JMP     NEXTCARD         ; 0C7E 105D
ABSRET   DATA    X'0000'          ; 0C7F 0000  written by 0C80; read by 0C84
NEEDABS  STX     ABSRET           ; 0C80 647F  P unless the expression is absolute  --  called by 0CDD 0D18 0D22
         JSX     IFANY            ; 0C81 20E9
         DATA    X'8002'          ; 0C82 8002  argument 1 of 0C81; LDW 2
         JMP     ERRP             ; 0C83 11CE  not run
J0C84    LDX     ABSRET           ; 0C84 947F
         JSX     *0               ; 0C85 2800
INEQU    DATA    X'0000'          ; 0C86 0000  nonzero while EQU's operand is read  --  written by 0C3C 0C43; read by 09A4
; DOWORD: a word reference. A * in front of the operand or behind the operation is the index. A label's page is held
; against LOC's; an absolute address is taken as it is.
         JSX     STAR             ; 0C87 24C2  DOWORD:
         JSX     EXPR             ; 0C88 223A
         STX     REFKIND          ; 0C89 64DB
         JSX     IFNONE           ; 0C8A 20F4
         DATA    X'8040'          ; 0C8B 8040  argument 1 of 0C8A; LDW X'40'
J0C8C    JSX     ERRB             ; 0C8C 22C8
J0C8D    LDW     K0080            ; 0C8D 8008
         STW     LCODE            ; 0C8E 7023
         LDW     LOC              ; 0C8F 846D
REFER    STW     HERE             ; 0C90 74BD  DOBYTREF comes in here with LOC doubled
         JSX     FORWARD          ; 0C91 22CD
         JSX     IFNONE           ; 0C92 20F4
         DATA    X'8004'          ; 0C93 8004  argument 1 of 0C92; LDW 4
J0C94    JMP     REFERPUT         ; 0C94 149D
J0C95    JSX     IFANY            ; 0C95 20E9
         DATA    X'8201'          ; 0C96 8201  argument 1 of 0C95; LDW X'201'
J0C97    JMP     REFERABS         ; 0C97 14BE
J0C98    LDW     VALUE            ; 0C98 801F
         ORE     HERE             ; 0C99 D4BD
         SRL     11               ; 0C9A 0A0B
D0C9B    SAZ                      ; 0C9B 0800  read by 0CC8
         JSX     ERRV             ; 0C9C 22CA
REFERPUT LDW     VALUE            ; 0C9D 801F
         AND     K07FF            ; 0C9E E4BC
         ORI     OPWORD           ; 0C9F C149
         STW     VALUE            ; 0CA0 701F
         JSX     HEXLOC           ; 0CA1 26B4
         JSX     PUTWORD          ; 0CA2 22EA
         JSX     DEFLABEL         ; 0CA3 230D
         JSX     ADVANCE          ; 0CA4 2456
         LDW     REFKIND          ; 0CA5 84DB  not negative for either kind, so this turns nothing away
         SAP                      ; 0CA6 0810
         JMP     CARDDONE         ; 0CA7 1479  not run
         LDW     ENDADDR          ; 0CA8 85AD  ENDADDR still has the operation's first two letters: JS is JSX, the only one with operands to follow
         CLB     X'D3'            ; 0CA9 07D3
         SEQ                      ; 0CAA 0860
         JMP     CARDDONE         ; 0CAB 1479
         LDW     CHAR             ; 0CAC 809E
         CLB     X'AC'            ; 0CAD 07AC
         SEQ                      ; 0CAE 0860
         JMP     CARDDONE         ; 0CAF 1479
ARGNEXT  JSX     NEXTCHAR         ; 0CB0 20D3
; ARGS: the operands of a call, an address to a word, the last with X'8000' (seen).
ARGS     JSX     EXPR             ; 0CB1 223A
         LDW     CHAR             ; 0CB2 809E
         CLB     X'AC'            ; 0CB3 07AC
         SEQ                      ; 0CB4 0860
         JMP     ARGLAST          ; 0CB5 14B8
         JSX     DATAWORD         ; 0CB6 22A5
         JMP     ARGNEXT          ; 0CB7 14B0
ARGLAST  LDW     K8000            ; 0CB8 8016
         STW     LASTARG          ; 0CB9 72A3
         JSX     DATAWORD         ; 0CBA 22A5
         JMP     CARDDONE         ; 0CBB 1479
K07FF    DATA    X'07FF'          ; 0CBC 07FF  read by 0965 0ADE 0B31 0B37 ...
HERE     DATA    X'0000'          ; 0CBD 0000  LOC, or its byte address  --  written by 0C90; read by 0C99
REFERABS LDW     K00C0            ; 0CBE 8004
         STW     LCODE            ; 0CBF 7023
         JMP     REFERPUT         ; 0CC0 149D
STARRET  DATA    X'0000'          ; 0CC1 0000  written by 0CC2; read by 0CCC
STAR     STX     STARRET          ; 0CC2 64C1  a * here: the index bit in OPWORD  --  called by 0C87 0CD0
         LDW     CHAR             ; 0CC3 809E
         CLB     X'AA'            ; 0CC4 07AA
         SEQ                      ; 0CC5 0860
         JMP     STARDONE         ; 0CC6 14CC
         LDW     OPWORD           ; 0CC7 8149
         ORI     D0C9B            ; 0CC8 C49B
         STW     OPWORD           ; 0CC9 7149
         JSX     NEXTCHAR         ; 0CCA 20D3
         JSX     BLANKS           ; 0CCB 20E2
STARDONE LDX     STARRET          ; 0CCC 94C1
         JSX     *0               ; 0CCD 2800
         CLR                      ; 0CCE 0100  a byte reference: LDB, STB, CMB. One to a label makes the program's SIZE a byte page  --  DOBYTREF:
         STW     REFKIND          ; 0CCF 74DB
         JSX     STAR             ; 0CD0 24C2
         JSX     EXPRBYTE         ; 0CD1 2236
         LDW     K00B0            ; 0CD2 8009
         STW     LCODE            ; 0CD3 7023
         LDW     KSIZEB           ; 0CD4 8010
         JSX     IFANY            ; 0CD5 20E9
         DATA    X'8002'          ; 0CD6 8002  argument 1 of 0CD5; LDW 2
J0CD7    STW     SIZECODE         ; 0CD7 7011
BYTELOC  LDW     LOC              ; 0CD8 846D
         SLL     1                ; 0CD9 0A11
         JMP     REFER            ; 0CDA 1490
REFKIND  DATA    X'0000'          ; 0CDB 0000  written by 0C89 0CCF; read by 0CA5
DOFOUR   JSX     EXPR             ; 0CDC 223A  four bits: SML, SMU, INR, ENB, DSB, a shift's count and DOT's function
         JSX     NEEDABS          ; 0CDD 2480
PUTFOUR  LDW     VALUE            ; 0CDE 801F
         SRL     4                ; 0CDF 0A04
         SAZ                      ; 0CE0 0800
         JSX     ERRM             ; 0CE1 22C6
         LDW     VALUE            ; 0CE2 801F
         ORI     OPWORD           ; 0CE3 C149
         STW     OPWORD           ; 0CE4 7149
         JMP     DOPLAIN          ; 0CE5 150C
; DOSHIFT: a letter alone in front of the count is part of the operation: D for the double shifts, and for those
; with a left and right half L or R (seen, all three).
         LDW     CHARNEXT         ; 0CE6 809F  DOSHIFT:
         CLB     X'A0'            ; 0CE7 07A0
         SEQ                      ; 0CE8 0860
         JMP     DOFOUR           ; 0CE9 14DC
         LDW     CHAR             ; 0CEA 809E
         CLB     X'C4'            ; 0CEB 07C4
         SNE                      ; 0CEC 0870
         JMP     SHIFTD           ; 0CED 1500
         LDW     OPWORD           ; 0CEE 8149
         SRL     8                ; 0CEF 0A08
         CLB     X'A'             ; 0CF0 070A
         SEQ                      ; 0CF1 0860
         JMP     DOFOUR           ; 0CF2 14DC
         LDW     CHAR             ; 0CF3 809E
         CLB     X'CC'            ; 0CF4 07CC
         SNE                      ; 0CF5 0870
         JMP     SHIFTL           ; 0CF6 1503
         CLB     X'D2'            ; 0CF7 07D2
         SEQ                      ; 0CF8 0860
         JMP     DOFOUR           ; 0CF9 14DC
         LDW     OPWORD           ; 0CFA 8149
         ORI     K00A0            ; 0CFB C00B
SHIFTSET STW     OPWORD           ; 0CFC 7149
         JSX     NEXTCHAR         ; 0CFD 20D3
         JSX     BLANKS           ; 0CFE 20E2
         JMP     DOFOUR           ; 0CFF 14DC
SHIFTD   LDW     OPWORD           ; 0D00 8149
         ORI     D0D06            ; 0D01 C506
         JMP     SHIFTSET         ; 0D02 14FC
SHIFTL   LDW     OPWORD           ; 0D03 8149
         ORI     K0080            ; 0D04 C008
         JMP     SHIFTSET         ; 0D05 14FC
D0D06    DATA    X'0020'          ; 0D06 0020  read by 0D01
         CLR                      ; 0D07 0100  HLT, with a number or without  --  DOHLT:
         STW     VALUE            ; 0D08 701F
         JSX     ISDIGIT          ; 0D09 2108
J0D0A    JSX     EXPR             ; 0D0A 223A
HLTPUT   JMP     PUTFOUR          ; 0D0B 14DE
DOPLAIN  JSX     DEFLABEL         ; 0D0C 230D  the instructions with no operand
         JSX     PUTOP            ; 0D0D 246F
         JMP     CARDDONE         ; 0D0E 1479
DOEIGHT  JSX     EIGHTBIT         ; 0D0F 2516  IXS, DXS, LLB, CLB, and the second half of BYTE
         LDW     VALUE            ; 0D10 801F
         AND     K00FF            ; 0D11 E515
         ORI     OPWORD           ; 0D12 C149
         STW     OPWORD           ; 0D13 7149
         JMP     DOPLAIN          ; 0D14 150C
K00FF    DATA    X'00FF'          ; 0D15 00FF  read by 0D11
EIGHTBIT STX     ENDADDR          ; 0D16 65AD  an absolute number from -255 to 255  --  called by 0AC0 0D0F
         JSX     EXPR             ; 0D17 223A
         JSX     NEEDABS          ; 0D18 2480
         LDW     VALUE            ; 0D19 801F
         SAP                      ; 0D1A 0810
         CMP                      ; 0D1B 0110
         LLB     0                ; 0D1C 0600
         SAZ                      ; 0D1D 0800
         JSX     ERRM             ; 0D1E 22C6
         LDX     ENDADDR          ; 0D1F 95AD
         JSX     *0               ; 0D20 2800
         JSX     EXPR             ; 0D21 223A  DIN and DOT: device, function  --  DODIO:
         JSX     NEEDABS          ; 0D22 2480
         LDW     VALUE            ; 0D23 801F
         SRL     4                ; 0D24 0A04
         SAZ                      ; 0D25 0800
         JSX     ERRM             ; 0D26 22C6
         LDW     VALUE            ; 0D27 801F
         AND     K000F            ; 0D28 E1ED
         SLL     4                ; 0D29 0A14
         ORI     OPWORD           ; 0D2A C149
         STW     OPWORD           ; 0D2B 7149
         LDW     CHAR             ; 0D2C 809E
         CLB     X'AC'            ; 0D2D 07AC
         SEQ                      ; 0D2E 0860
         JMP     ERRP             ; 0D2F 11CE
         JSX     NEXTCHAR         ; 0D30 20D3
         JMP     DOFOUR           ; 0D31 14DC
; DOMPY: MPY and DIV, two words (seen): 0B0F or 0C0F, and the operand's address in 15 bits. It takes no index.
         JSX     DEFLABEL         ; 0D32 230D  DOMPY:
         LDW     OPWORD           ; 0D33 8149
         LLB     X'F'             ; 0D34 060F
         STW     OPWORD           ; 0D35 7149
         JSX     PUTOP            ; 0D36 246F
         JSX     EXPR             ; 0D37 223A
         CLR                      ; 0D38 0100
         STW     LASTARG          ; 0D39 72A3
         JSX     IFNONE           ; 0D3A 20F4
         DATA    X'8040'          ; 0D3B 8040  argument 1 of 0D3A; LDW X'40'
J0D3C    JMP     ERRB             ; 0D3C 12C8
J0D3D    JSX     DATAWORD         ; 0D3D 22A5
         JMP     CARDDONE         ; 0D3E 1479
         JSX     PUTSMB           ; 0D3F 2542  DOSMB:
         JMP     CARDDONE         ; 0D40 1479
SMBRET   DATA    X'0000'          ; 0D41 0000  written by 0D42; read by 0D52
; PUTSMB: a page selection for the address in the operand, for SMB and EXTCALL. The page in a relocatable program is
; counted from the program's own start, and marked absolute (seen): wrong once it is loaded past the first 1K.
PUTSMB   STX     SMBRET           ; 0D42 6541  called by 095B 0D3F
         JSX     DEFLABEL         ; 0D43 230D
         JSX     EXPR             ; 0D44 223A
         JSX     IFNONE           ; 0D45 20F4
         DATA    X'8040'          ; 0D46 8040  argument 1 of 0D45; LDW X'40'
J0D47    JMP     ERRB             ; 0D47 12C8
SMBKIND  JSX     IFNONE           ; 0D48 20F4
         DATA    X'8002'          ; 0D49 8002  argument 1 of 0D48; LDW 2
J0D4A    JMP     SMBPAGE          ; 0D4A 1554
SMBREL   JSX     IFNONE           ; 0D4B 20F4
         DATA    X'8001'          ; 0D4C 8001  argument 1 of 0D4B; LDW 1
J0D4D    JMP     SMBCODE          ; 0D4D 155E
J0D4E    JSX     FORWARD          ; 0D4E 22CD
         JSX     HEXLOC           ; 0D4F 26B4
SMBPUT   JSX     PUTWORD          ; 0D50 22EA
         JSX     ADVANCE          ; 0D51 2456
SMBDONE  LDX     SMBRET           ; 0D52 9541
         JSX     *0               ; 0D53 2800
SMBPAGE  LDW     VALUE            ; 0D54 801F
         STW     DIRTEXT          ; 0D55 7065
         AND     K7FFF            ; 0D56 E0F3
         SRL     10               ; 0D57 0A0A
         ORI     OPWORD           ; 0D58 C149
         STW     OPWORD           ; 0D59 7149
         JSX     PUTOP            ; 0D5A 246F
         LDW     DIRTEXT          ; 0D5B 8065
         STW     VALUE            ; 0D5C 701F
         JMP     SMBDONE          ; 0D5D 1552
; SMBCODE: a relocatable name. The loader's code 3 is for this, a page the loader works out, but the test sends it
; there only in an absolute program, which has no relocatable names; so SMBASK is never come to.
SMBCODE  LDW     ABSOLUTE         ; 0D5E 8024
         SAZ                      ; 0D5F 0800
         JMP     SMBASK           ; 0D60 1562  not run
         JMP     SMBPAGE          ; 0D61 1554
SMBASK   LDW     K0003            ; 0D62 800E  not run
         STW     LCODE            ; 0D63 7023  not run
         JMP     SMBPUT           ; 0D64 1550  not run
; DOEND: END, with or without a start address. A name for it that is not defined is not seen to be missing: the tape
; gets FFFF (seen). Then each undefined name is printed, with where its chain starts (seen), the program is
; listed, and it is punched.
         STW     ENDADDR          ; 0D65 75AD  A is zero, SKIPPING having just been looked at  --  DOEND:
         LDW     CHAR             ; 0D66 809E
         CLB     X'FF'            ; 0D67 07FF
         SNE                      ; 0D68 0870
         JMP     ENDNAMES         ; 0D69 156E
         JSX     EXPR             ; 0D6A 223A
         LDW     VALUE            ; 0D6B 801F
         ORI     K8000            ; 0D6C C016
         STW     ENDADDR          ; 0D6D 75AD
ENDNAMES LDW     PREP             ; 0D6E 8028
         SAZ                      ; 0D6F 0800
         JMP     XPREPEND         ; 0D70 1031
         LDW     SYMTOP           ; 0D71 8026
         STW     SYMNOW           ; 0D72 73E0
         LDW     FUNDEF           ; 0D73 801C
         STW     WANTED           ; 0D74 7396
ENDNEXT  JSX     NEXTWITH         ; 0D75 23C7
         JMP     ENDLIST          ; 0D76 1583
         LDX     SYMNOW           ; 0D77 93E0
         LDW     *0               ; 0D78 8800
         STW     LINELOC          ; 0D79 76C2
         LDW     *1               ; 0D7A 8801
         STW     LINELOC2         ; 0D7B 76C3
         LDW     *3               ; 0D7C 8803
         STW     VALUE            ; 0D7D 701F
         JSX     HEXVALUE         ; 0D7E 26CA
         JSX     XPRINT           ; 0D7F 2029
         DATA    X'0EC0'          ; 0D80 0EC0  argument 1 of 0D7F
         DATA    X'8010'          ; 0D81 8010  argument 2 of 0D7F; LDW X'10'
J0D82    JMP     ENDNEXT          ; 0D82 1575
ENDLIST  SML     1                ; 0D83 0081
         JSX     LIST             ; 0D84 25B0
; PUNCHOUT, relocatable (seen): 120 blank frames, the program in records of 92 bytes with its SIZE filled in, then
; in records of their own the NTRYs, the EXTNs and END, a BELL, and 120 blank frames. Pause 3, and to DIRECT.
PUNCHOUT JSX     LEADER           ; 0D85 25AF
         LDW     ABSOLUTE         ; 0D86 8024
         SAZ                      ; 0D87 0800
         JMP     PUNABS           ; 0D88 15A4
         LDX     SIZEAT           ; 0D89 95AC
         LDW     SIZECODE         ; 0D8A 8011
         STW     *0               ; 0D8B 7800
         LDW     LOC              ; 0D8C 846D
         STW     *1               ; 0D8D 7801
         JSX     PUTRECS          ; 0D8E 264C
         JSX     PUTNTRY          ; 0D8F 2398
         JSX     PUTEXTN          ; 0D90 23A1
         LDW     ENDADDR          ; 0D91 85AD
         STW     VALUE            ; 0D92 701F
         LDW     K0006            ; 0D93 800C
         JSX     PUTCODE          ; 0D94 2625
         SLL     0                ; 0D95 0A10  nothing, twice
         SLL     0                ; 0D96 0A10
PUNREST  JSX     PUTRECS          ; 0D97 264C
         LDW     ABSOLUTE         ; 0D98 8024
         SAZ                      ; 0D99 0800
         JMP     PUNSTART         ; 0D9A 15BC
PUNBELL  JSX     XPUNCH           ; 0D9B 202F
         DATA    X'06AA'          ; 0D9C 06AA  argument 1 of 0D9B
         DATA    X'8002'          ; 0D9D 8002  argument 2 of 0D9B; LDW 2
PUNTAIL  JSX     LEADER           ; 0D9E 25AF
         DOT     12,3             ; 0D9F 03C3
         SML     1                ; 0DA0 0081
         JSX     PAUSE            ; 0DA1 27B7
         DATA    X'8003'          ; 0DA2 8003  argument 1 of 0DA1; LDW 3
         JMP     DIRECT           ; 0DA3 1035
; PUNABS, absolute (seen): a record of two bytes with the origin, the whole program in one record, a BELL, and a
; record with the start address; or if END had none, a second BELL.
PUNABS   JSX     XPUNCH           ; 0DA4 202F
         DATA    X'0DA8'          ; 0DA5 0DA8  argument 1 of 0DA4
         DATA    X'800A'          ; 0DA6 800A  argument 2 of 0DA4; LDW X'A'
J0DA7    JMP     PUNREST          ; 0DA7 1597
         DATA    X'008A'          ; 0DA8 008A  a blank frame, line feed, the count 2, ORIGIN and a return: a record as it is punched
         DATA    X'0002'          ; 0DA9 0002
ORIGIN   DATA    X'0000'          ; 0DAA 0000  and at the end the start address  --  written by 086B 0C32 0DC2; read by 05C4 0C5A
         DATA    X'8D00'          ; 0DAB 8D00  LDW *X'500'
SIZEAT   DATA    X'0000'          ; 0DAC 0000  the pair in the object the SIZE code goes in  --  written by 0B04; read by 05BC 0D89
; ENDADDR: END's address, or zero. Until END it is a cell for whoever wants one: the operation's first two letters,
; RES's count, EIGHTBIT's return.
ENDADDR  DATA    X'0000'          ; 0DAD 0000  written by 086F 092C 0C15 0C20 ...; read by 0C1C 0CA8 0D1F 0D91 ...
LEADRET  DATA    X'0000'          ; 0DAE 0000  written by 0DAF; read by 0DB9
LEADER   STX     LEADRET          ; 0DAF 65AE  120 blank frames  --  called by 062D 0678 0D85 0D9E
         LLB     X'78'            ; 0DB0 0678
LEADNEXT STB     LEADLEFT+1       ; 0DB1 3377
         JSX     XPUNCH           ; 0DB2 202F
         DATA    X'0815'          ; 0DB3 0815  argument 1 of 0DB2
         DATA    X'8001'          ; 0DB4 8001  argument 2 of 0DB2; LDW 1
J0DB5    LDW     LEADLEFT         ; 0DB5 85BB
         SUB     K0001            ; 0DB6 B007
         SAZ                      ; 0DB7 0800
         JMP     LEADNEXT         ; 0DB8 15B1
         LDX     LEADRET          ; 0DB9 95AE
         JSX     *0               ; 0DBA 2800
LEADLEFT DATA    X'0000'          ; 0DBB 0000  written by 0DB1; read by 0DB5
PUNSTART JSX     XPUNCH           ; 0DBC 202F
         DATA    X'06AA'          ; 0DBD 06AA  argument 1 of 0DBC
         DATA    X'8002'          ; 0DBE 8002  argument 2 of 0DBC; LDW 2
J0DBF    LDW     ENDADDR          ; 0DBF 85AD
         SAM                      ; 0DC0 0820
         JMP     PUNBELL          ; 0DC1 159B
         STW     ORIGIN           ; 0DC2 75AA
         JSX     XPUNCH           ; 0DC3 202F
         DATA    X'0DA8'          ; 0DC4 0DA8  argument 1 of 0DC3
         DATA    X'8008'          ; 0DC5 8008  argument 2 of 0DC3; LDW 8
J0DC6    JMP     PUNTAIL          ; 0DC6 159E
D0DC7    DATA    X'0DEC'          ; 0DC7 0DEC  CARDBUF  --  read by 0DCD 0DE6
D0DC8    DATA    X'001D'          ; 0DC8 001D  29, for the thirty words  --  read by 0DD0
CLEARLFT DATA    X'0000'          ; 0DC9 0000  written by 0DD1; read by 0DD7
CHARPTR  DATA    X'0000'          ; 0DCA 0000  the byte address CHAR is read from  --  written by 08DD 0957 0DE8 0E54 ...; read by 08D5 0926 0E9E
CARDRET  DATA    X'0000'          ; 0DCB 0000  written by 0DCC; read by 0DE9
; READCARD: clear the card to blanks and read up to 60 characters. At the keyboard, first print a return and 15
; blanks, to move the carriage over from what was printed last.
READCARD STX     CARDRET          ; 0DCC 65CB  called by 0860
J0DCD    LDW     D0DC7            ; 0DCD 85C7
         STW     CLEARPTR         ; 0DCE 75D5
         LDW     BLANKS1          ; 0DCF 86C4
         LDX     D0DC8            ; 0DD0 95C8
CLEARNXT STX     CLEARLFT         ; 0DD1 65C9
         LDX     CLEARPTR         ; 0DD2 95D5
         STW     *0               ; 0DD3 7800
         IXS     1                ; 0DD4 0401
CLEARPTR DATA    X'0000'          ; 0DD5 0000  the IXS skips it  --  written by 0DCE 0DD6; read by 0DD2
         STX     CLEARPTR         ; 0DD6 65D5
         LDX     CLEARLFT         ; 0DD7 95C9
         DXS     1                ; 0DD8 0501
         JMP     CLEARNXT         ; 0DD9 15D1
         JSX     ATKEYS           ; 0DDA 22E3
J0DDB    JMP     READIN           ; 0DDB 15E1
J0DDC    LLB     X'8D'            ; 0DDC 068D
         STB     CARDBUF          ; 0DDD 33D8
         JSX     XPRINT           ; 0DDE 2029
         DATA    X'0DEC'          ; 0DDF 0DEC  argument 1 of 0DDE
         DATA    X'8010'          ; 0DE0 8010  argument 2 of 0DDE; LDW X'10'
READIN   JSX     XREADSRC         ; 0DE1 202D
         DATA    X'0DEC'          ; 0DE2 0DEC  argument 1 of 0DE1
         DATA    X'803C'          ; 0DE3 803C  argument 2 of 0DE1; LDW X'3C'
J0DE4    SML     1                ; 0DE4 0081
         STW     CARDLEFT         ; 0DE5 7620
         LDW     D0DC7            ; 0DE6 85C7
         SLA     1                ; 0DE7 0911
         STW     CHARPTR          ; 0DE8 75CA
         LDX     CARDRET          ; 0DE9 95CB
         JSX     *0               ; 0DEA 2800
CARDHEAD DATA    X'0000'          ; 0DEB 0000  the card's length for PREPCARD, and the letter for FATAL  --  written by 0613 07DC
CARDBUF  DATA    X'0000'          ; 0DEC 0000  the card, 60 characters  --  written by 0DDD
         DATA    X'0000'          ; 0DED 0000
         DATA    X'0000'          ; 0DEE 0000
         DATA    X'0000'          ; 0DEF 0000
         DATA    X'0000'          ; 0DF0 0000
         DATA    X'0000'          ; 0DF1 0000
         DATA    X'0000'          ; 0DF2 0000
         DATA    X'0000'          ; 0DF3 0000
         DATA    X'0000'          ; 0DF4 0000
         DATA    X'0000'          ; 0DF5 0000
         DATA    X'0000'          ; 0DF6 0000
         DATA    X'0000'          ; 0DF7 0000
         DATA    X'0000'          ; 0DF8 0000
         DATA    X'0000'          ; 0DF9 0000
CARDCUT  DATA    X'0000'          ; 0DFA 0000  where FATAL puts a return  --  written by 07E1
         DATA    X'0000'          ; 0DFB 0000
         DATA    X'0000'          ; 0DFC 0000
         DATA    X'0000'          ; 0DFD 0000
         DATA    X'0000'          ; 0DFE 0000
         DATA    X'0000'          ; 0DFF 0000
         DATA    X'0000'          ; 0E00 0000
         DATA    X'0000'          ; 0E01 0000
         DATA    X'0000'          ; 0E02 0000
         DATA    X'0000'          ; 0E03 0000
         DATA    X'0000'          ; 0E04 0000
         DATA    X'0000'          ; 0E05 0000
         DATA    X'0000'          ; 0E06 0000
         DATA    X'0000'          ; 0E07 0000
         DATA    X'0000'          ; 0E08 0000
         DATA    X'0000'          ; 0E09 0000
CHAINEND DATA    X'FFFF'          ; 0E0A FFFF  the end of a chain, and behind the card the FF that BLANKS stops at  --  CMW *X'7FF'; read by 09AD
BYTERET  DATA    X'0000'          ; 0E0B 0000  written by 0E0C; read by 0E13
PUNBYTE  STX     BYTERET          ; 0E0C 660B  punch the low byte of CHAR  --  called by 0E19 0E21 0E63 0E65 0E70 0E7D 0E81 0E82 0E83
         LDW     CHAR             ; 0E0D 809E
         SLC     8                ; 0E0E 0A58
         STW     CHAR             ; 0E0F 709E
         JSX     XPUNCH           ; 0E10 202F
         DATA    X'089E'          ; 0E11 089E  argument 1 of 0E10
         DATA    X'8001'          ; 0E12 8001  argument 2 of 0E10; LDW 1
J0E13    LDX     BYTERET          ; 0E13 960B
         JSX     *0               ; 0E14 2800
LFRET    DATA    X'0000'          ; 0E15 0000  written by 0E16; read by 0E1A
PUNLF    STX     LFRET            ; 0E16 6615  called by 0E57 0E86
         LDW     D0E1C            ; 0E17 861C
         STW     CHAR             ; 0E18 709E
         JSX     PUNBYTE          ; 0E19 260C
         LDX     LFRET            ; 0E1A 9615
         JSX     *0               ; 0E1B 2800
D0E1C    DATA    X'008A'          ; 0E1C 008A  a line feed  --  read by 0E17
CRRET    DATA    X'0000'          ; 0E1D 0000  written by 0E1E; read by 0E22
PUNCR    STX     CRRET            ; 0E1E 661D  called by 0E71 0E7E
         LDW     LINE             ; 0E1F 86C0
         STW     CHAR             ; 0E20 709E
         JSX     PUNBYTE          ; 0E21 260C
         LDX     CRRET            ; 0E22 961D
         JSX     *0               ; 0E23 2800
CODERET  DATA    X'0000'          ; 0E24 0000  written by 0E25; read by 0E2E
PUTCODE  STX     CODERET          ; 0E25 6624  the loader code in A, if relocatable, and VALUE into the object  --  called by 0AF1 0B05 0B78 0BB6 0C22 0D94
         CAX                      ; 0E26 0130
         LDW     ABSOLUTE         ; 0E27 8024
         SAZ                      ; 0E28 0800
         JMP     PUTVALUE         ; 0E29 162C
         CXA                      ; 0E2A 0140
         JSX     PUTOBJ           ; 0E2B 2631
PUTVALUE LDW     VALUE            ; 0E2C 801F
         JSX     PUTOBJ           ; 0E2D 2631
         LDX     CODERET          ; 0E2E 9624
         JSX     *0               ; 0E2F 2800
OBJRET   DATA    X'0000'          ; 0E30 0000  written by 0E31; read by 0E45
PUTOBJ   STX     OBJRET           ; 0E31 6630  the word in A into the object, unless it is PREP. No room between it and the symbols is V (seen)  --  called by 0B7A 0B7C 0B7E 0BB9 0BBB 0BBD 0BC1 0E2B 0E2D
         CAX                      ; 0E32 0130
         LDW     PREP             ; 0E33 8028
         SAZ                      ; 0E34 0800
         JMP     OBJDONE          ; 0E35 1645
         LDW     OBJPTR           ; 0E36 8647
         SRL     1                ; 0E37 0A01
         CMW     SYMFREE          ; 0E38 F003
         SLS                      ; 0E39 0840
         JSX     ERRV             ; 0E3A 22CA
         SLCD    8                ; 0E3B 0A78
         SLCD    8                ; 0E3C 0A78
         STW     *0               ; 0E3D 7800
         CXA                      ; 0E3E 0140
         ADD     K0001            ; 0E3F A007
         SLL     1                ; 0E40 0A11
         STW     OBJPTR           ; 0E41 7647
         LDW     OBJCOUNT         ; 0E42 8649
         ADD     K0002            ; 0E43 A005
         STW     OBJCOUNT         ; 0E44 7649
OBJDONE  LDX     OBJRET           ; 0E45 9630
         JSX     *0               ; 0E46 2800
OBJPTR   DATA    X'002C'          ; 0E47 002C  the byte address the next word goes to  --  written by 0879 0E41 0E75; read by 09B2 0B02 0B06 0E36 ...
OBJBEGIN DATA    X'002C'          ; 0E48 002C  X'16', as a byte address  --  read by 0878 0E53 0E74
OBJCOUNT DATA    X'0000'          ; 0E49 0000  the bytes in the object not yet punched  --  written by 086E 0E44 0E6B 0E73; read by 0E42 0E59 0E5B 0E69 ...
K005C    DATA    X'005C'          ; 0E4A 005C  92, a full record  --  read by 0E58 0E79
RECRET   DATA    X'0000'          ; 0E4B 0000  written by 0E4C; read by 0E76
; PUTRECS: punch what is in the object, and empty it. A record is a line feed, a count of two bytes, a zero, the
; bytes, their checksum and a return (seen); the count is of the bytes, the zero and the checksum. A relocatable one
; has up to 92 bytes, and the last what is left; three blank frames go between.
PUTRECS  STX     RECRET           ; 0E4C 664B  called by 0D8E 0D97
         LDW     PREP             ; 0E4D 8028
         SAZ                      ; 0E4E 0800
         JMP     RECDONE          ; 0E4F 1676  not run
         LDW     ABSOLUTE         ; 0E50 8024
         SAZ                      ; 0E51 0800
         JMP     RECABS           ; 0E52 1686
         LDW     OBJBEGIN         ; 0E53 8648
         STW     CHARPTR          ; 0E54 75CA
RECNEXT  CLR                      ; 0E55 0100
         STW     RECCOUNT         ; 0E56 7685
         JSX     PUNLF            ; 0E57 2616
         LDW     K005C            ; 0E58 864A
         CMW     OBJCOUNT         ; 0E59 F649
         SLS                      ; 0E5A 0840
         LDW     OBJCOUNT         ; 0E5B 8649
         ADD     K0002            ; 0E5C A005
         STW     CHAR             ; 0E5D 709E
         JSX     XPUNCH           ; 0E5E 202F
         DATA    X'089E'          ; 0E5F 089E  argument 1 of 0E5E
         DATA    X'8002'          ; 0E60 8002  argument 2 of 0E5E; LDW 2
J0E61    LLB     0                ; 0E61 0600
         STW     CHAR             ; 0E62 709E
         JSX     PUNBYTE          ; 0E63 260C
RECBYTE  JSX     NEXTCHAR         ; 0E64 20D3
         JSX     PUNBYTE          ; 0E65 260C
         LDW     RECCOUNT         ; 0E66 8685
         ADD     K0001            ; 0E67 A007
         STW     RECCOUNT         ; 0E68 7685
         LDW     OBJCOUNT         ; 0E69 8649
         SUB     K0001            ; 0E6A B007
         STW     OBJCOUNT         ; 0E6B 7649
         SAZ                      ; 0E6C 0800
         JMP     RECMORE          ; 0E6D 1678
         LDW     RECCOUNT         ; 0E6E 8685
RECEND   JSX     CHECKSUM         ; 0E6F 269A
         JSX     PUNBYTE          ; 0E70 260C
         JSX     PUNCR            ; 0E71 261E
         CLR                      ; 0E72 0100
         STW     OBJCOUNT         ; 0E73 7649
         LDW     OBJBEGIN         ; 0E74 8648
         STW     OBJPTR           ; 0E75 7647
RECDONE  LDX     RECRET           ; 0E76 964B
         JSX     *0               ; 0E77 2800
RECMORE  LDW     RECCOUNT         ; 0E78 8685
         CMW     K005C            ; 0E79 F64A
         SEQ                      ; 0E7A 0860
         JMP     RECBYTE          ; 0E7B 1664
         JSX     CHECKSUM         ; 0E7C 269A
         JSX     PUNBYTE          ; 0E7D 260C
         JSX     PUNCR            ; 0E7E 261E
         CLR                      ; 0E7F 0100
         STW     CHAR             ; 0E80 709E
         JSX     PUNBYTE          ; 0E81 260C
         JSX     PUNBYTE          ; 0E82 260C
         JSX     PUNBYTE          ; 0E83 260C
         JMP     RECNEXT          ; 0E84 1655
RECCOUNT DATA    X'0000'          ; 0E85 0000  written by 0E56 0E68; read by 0E66 0E6E 0E78
RECABS   JSX     PUNLF            ; 0E86 2616  all of it in one record, the zero behind the bytes
         LDW     OBJCOUNT         ; 0E87 8649
         ADD     K0002            ; 0E88 A005
         STW     CHAR             ; 0E89 709E
         LDW     OBJPTR           ; 0E8A 8647
         STW     CHARPTR          ; 0E8B 75CA
         JSX     XPUNCH           ; 0E8C 202F
         DATA    X'089E'          ; 0E8D 089E  argument 1 of 0E8C
         DATA    X'8002'          ; 0E8E 8002  argument 2 of 0E8C; LDW 2
J0E8F    LDW     OBJCOUNT         ; 0E8F 8649
         STW     RECABSN          ; 0E90 7693
         JSX     XPUNCH           ; 0E91 202F
         DATA    X'0016'          ; 0E92 0016  argument 1 of 0E91
RECABSN  DATA    X'8000'          ; 0E93 8000  argument 2 of 0E91; LDW 0; written by 0E90
J0E94    JSX     XPUNCH           ; 0E94 202F
         DATA    X'0815'          ; 0E95 0815  argument 1 of 0E94
         DATA    X'8001'          ; 0E96 8001  argument 2 of 0E94; LDW 1
J0E97    LDW     OBJCOUNT         ; 0E97 8649
         JMP     RECEND           ; 0E98 166F
SUMRET   DATA    X'0000'          ; 0E99 0000  written by 0E9A; read by 0EB0
CHECKSUM STX     SUMRET           ; 0E9A 6699  of the A bytes in front of CHARPTR: their sum with its high byte added in; PUNBYTE takes the low byte  --  called by 0E6F 0E7C
         STW     SUMLEFT          ; 0E9B 76B2
         CLR                      ; 0E9C 0100
         STW     SUM              ; 0E9D 76A6
         LDW     CHARPTR          ; 0E9E 85CA
         SUB     SUMLEFT          ; 0E9F B6B2
         CAX                      ; 0EA0 0130
SUMNEXT  CLR                      ; 0EA1 0100
         LDB     *0               ; 0EA2 5800
         ADD     SUM              ; 0EA3 A6A6
         STW     SUM              ; 0EA4 76A6
         IXS     1                ; 0EA5 0401
SUM      DATA    X'0000'          ; 0EA6 0000  the running sum, which the IXS in front skips: an empty object runs the loop until the index turns and then runs the sum (seen in the range and expression sessions)  --  written by 0E9D 0EA4; read by 0EA3 0EAC 0EAE
         LDW     SUMLEFT          ; 0EA7 86B2
         SUB     K0001            ; 0EA8 B007
         STW     SUMLEFT          ; 0EA9 76B2
         SAZ                      ; 0EAA 0800
         JMP     SUMNEXT          ; 0EAB 16A1
         LDW     SUM              ; 0EAC 86A6
         SRL     8                ; 0EAD 0A08
         ADD     SUM              ; 0EAE A6A6
         STW     CHAR             ; 0EAF 709E
         LDX     SUMRET           ; 0EB0 9699
         JSX     *0               ; 0EB1 2800
SUMLEFT  DATA    X'0000'          ; 0EB2 0000  written by 0E9B 0EA9; read by 0E9F 0EA7
HEXLRET  DATA    X'0000'          ; 0EB3 0000  written by 0EB4; read by 0EBE
HEXLOC   STX     HEXLRET          ; 0EB4 66B3  LOC into the print line  --  called by 05DC 0968 0AA6 0C74 0CA1 0D4F
         LDW     LOC              ; 0EB5 846D
         SLC     8                ; 0EB6 0A58
         JSX     HEX2             ; 0EB7 26D7
         LDX     D0EC8            ; 0EB8 96C8
         STW     *0               ; 0EB9 7800
         LDW     LOC              ; 0EBA 846D
         JSX     HEX2             ; 0EBB 26D7
         LDX     D0EC8            ; 0EBC 96C8
         STW     *1               ; 0EBD 7801
         LDX     HEXLRET          ; 0EBE 96B3
         JSX     *0               ; 0EBF 2800
LINE     DATA    X'008D'          ; 0EC0 008D  the print line: a return, a * or blanks, LOC, blanks, VALUE and a line feed  --  read by 0E1F
LINESTAR DATA    X'A0A0'          ; 0EC1 A0A0  '  '; written by 0AD5 0AFA
LINELOC  DATA    X'0000'          ; 0EC2 0000  or in DOEND a name  --  written by 0C7C 0D79
LINELOC2 DATA    X'0000'          ; 0EC3 0000  written by 0C7D 0D7B
BLANKS1  DATA    X'A0A0'          ; 0EC4 A0A0  '  '; read by 08AB 0AF9 0B7B 0B7D ...
         DATA    X'0000'          ; 0EC5 0000  LINEVAL:
         DATA    X'0000'          ; 0EC6 0000
         DATA    X'8A00'          ; 0EC7 8A00  LINELF: LDW *X'200'
D0EC8    DATA    X'0EC2'          ; 0EC8 0EC2  LINELOC  --  read by 0EB8 0EBC 0ECE 0ED2
HEXVRET  DATA    X'0000'          ; 0EC9 0000  written by 0ECA; read by 0ED4
HEXVALUE STX     HEXVRET          ; 0ECA 66C9  VALUE into the print line  --  called by 05DA 0AEB 0D7E
         LDW     VALUE            ; 0ECB 801F
         SLC     8                ; 0ECC 0A58
         JSX     HEX2             ; 0ECD 26D7
         LDX     D0EC8            ; 0ECE 96C8
         STW     *3               ; 0ECF 7803
         LDW     VALUE            ; 0ED0 801F
         JSX     HEX2             ; 0ED1 26D7
         LDX     D0EC8            ; 0ED2 96C8
         STW     *4               ; 0ED3 7804
         LDX     HEXVRET          ; 0ED4 96C9
         JSX     *0               ; 0ED5 2800
HEX2RET  DATA    X'0000'          ; 0ED6 0000  written by 0ED7; read by 0EE0
HEX2     STX     HEX2RET          ; 0ED7 66D6  A's low byte as two characters  --  called by 0EB7 0EBB 0ECD 0ED1
         STW     FLAGS1           ; 0ED8 7022
         SRL     4                ; 0ED9 0A04
         JSX     HEX1             ; 0EDA 26E2
J0EDB    SLL     8                ; 0EDB 0A18
         STW     VALUE1           ; 0EDC 7020
         LDW     FLAGS1           ; 0EDD 8022
         JSX     HEX1             ; 0EDE 26E2
HEXLOW   ORI     VALUE1           ; 0EDF C020
         LDX     HEX2RET          ; 0EE0 96D6
         JSX     *0               ; 0EE1 2800
HEX1     AND     K000F            ; 0EE2 E1ED  A's low four bits as one character  --  called by 0EDA 0EDE
         CLB     9                ; 0EE3 0709
         SLE                      ; 0EE4 0890
         ADD     K0007            ; 0EE5 A00F
         ADD     K00B0            ; 0EE6 A009
         JMP     *0               ; 0EE7 1800
MOVERET  DATA    X'0000'          ; 0EE8 0000  written by 0EE9; read by 0F02
MOVEIT   STX     MOVERET          ; 0EE9 66E8  MOVE's work; the count is not negative
         LDW     *1               ; 0EEA 8801
         ORI     K8000            ; 0EEB C016
         STW     MOVEFROM         ; 0EEC 7706
         LDW     *2               ; 0EED 8802
         ORI     K8000            ; 0EEE C016
         STW     MOVETO           ; 0EEF 7705
         LDW     *0               ; 0EF0 8800
         SAP                      ; 0EF1 0810
         JMP     MOVEDONE         ; 0EF2 1702  not run
         CAX                      ; 0EF3 0130
MOVENEXT DXS     1                ; 0EF4 0501
         JMP     MOVEWORD         ; 0EF5 16F7
         JMP     MOVEDONE         ; 0EF6 1702
MOVEWORD STX     MOVELEFT         ; 0EF7 6704
         LDX     MOVEFROM         ; 0EF8 9706
         LDW     *0               ; 0EF9 8800
         IXS     1                ; 0EFA 0401
         STX     MOVEFROM         ; 0EFB 6706
         LDX     MOVETO           ; 0EFC 9705
         STW     *0               ; 0EFD 7800
         IXS     1                ; 0EFE 0401
         STX     MOVETO           ; 0EFF 6705
         LDX     MOVELEFT         ; 0F00 9704
         JMP     MOVENEXT         ; 0F01 16F4
MOVEDONE LDX     MOVERET          ; 0F02 96E8
         JSX     *3               ; 0F03 2803
MOVELEFT DATA    X'0000'          ; 0F04 0000  written by 0EF7; read by 0F00
MOVETO   DATA    X'0000'          ; 0F05 0000  written by 0EEF 0EFF; read by 0EFC
MOVEFROM DATA    X'0000'          ; 0F06 0000  written by 0EEC 0EFB; read by 0EF8
; OPTABLE: three words to an operation, four characters and the word OPFIELD takes apart. NOP is SRL 0 here; the
; 1968 listings have SRA 0.
         DATA    X'CACD'          ; 0F07 CACD  OPTABLE: 'JM'
         DATA    X'D0A0'          ; 0F08 D0A0  'P '
         DATA    X'1001'          ; 0F09 1001  JMP: class 1  --  JMP 1
         DATA    X'CAD3'          ; 0F0A CAD3  'JS'
         DATA    X'D8A0'          ; 0F0B D8A0  'X '
         DATA    X'2001'          ; 0F0C 2001  JSX: class 1  --  JSX 1
         DATA    X'D3D4'          ; 0F0D D3D4  'ST'
         DATA    X'D8A0'          ; 0F0E D8A0  'X '
         DATA    X'6001'          ; 0F0F 6001  STX: class 1  --  STX 1
         DATA    X'D3D4'          ; 0F10 D3D4  'ST'
         DATA    X'D7A0'          ; 0F11 D7A0  'W '
         DATA    X'7001'          ; 0F12 7001  STW: class 1  --  STW 1
         DATA    X'CCC4'          ; 0F13 CCC4  'LD'
         DATA    X'D7A0'          ; 0F14 D7A0  'W '
         DATA    X'8001'          ; 0F15 8001  LDW: class 1  --  LDW 1
         DATA    X'CCC4'          ; 0F16 CCC4  'LD'
         DATA    X'D8A0'          ; 0F17 D8A0  'X '
         DATA    X'9001'          ; 0F18 9001  LDX: class 1  --  LDX 1
         DATA    X'C1C4'          ; 0F19 C1C4  'AD'
         DATA    X'C4A0'          ; 0F1A C4A0  'D '
         DATA    X'A001'          ; 0F1B A001  ADD: class 1  --  ADD 1
         DATA    X'D3D5'          ; 0F1C D3D5  'SU'
         DATA    X'C2A0'          ; 0F1D C2A0  'B '
         DATA    X'B001'          ; 0F1E B001  SUB: class 1  --  SUB 1
         DATA    X'CFD2'          ; 0F1F CFD2  'OR'
         DATA    X'C9A0'          ; 0F20 C9A0  'I '
         DATA    X'C001'          ; 0F21 C001  ORI: class 1  --  ORI 1
         DATA    X'CFD2'          ; 0F22 CFD2  'OR'
         DATA    X'C5A0'          ; 0F23 C5A0  'E '
         DATA    X'D001'          ; 0F24 D001  ORE: class 1  --  ORE 1
         DATA    X'C1CE'          ; 0F25 C1CE  'AN'
         DATA    X'C4A0'          ; 0F26 C4A0  'D '
         DATA    X'E001'          ; 0F27 E001  AND: class 1  --  AND 1
         DATA    X'C3CD'          ; 0F28 C3CD  'CM'
         DATA    X'D7A0'          ; 0F29 D7A0  'W '
         DATA    X'F001'          ; 0F2A F001  CMW: class 1  --  CMW 1
         DATA    X'D3D4'          ; 0F2B D3D4  'ST'
         DATA    X'C2A0'          ; 0F2C C2A0  'B '
         DATA    X'3002'          ; 0F2D 3002  STB: class 2  --  STB 2
         DATA    X'C3CD'          ; 0F2E C3CD  'CM'
         DATA    X'C2A0'          ; 0F2F C2A0  'B '
         DATA    X'4002'          ; 0F30 4002  CMB: class 2  --  CMB 2
         DATA    X'CCC4'          ; 0F31 CCC4  'LD'
         DATA    X'C2A0'          ; 0F32 C2A0  'B '
         DATA    X'5002'          ; 0F33 5002  LDB: class 2  --  LDB 2
         DATA    X'D3CD'          ; 0F34 D3CD  'SM'
         DATA    X'CCA0'          ; 0F35 CCA0  'L '
         DATA    X'0083'          ; 0F36 0083  SML: class 3
         DATA    X'D3CD'          ; 0F37 D3CD  'SM'
         DATA    X'D5A0'          ; 0F38 D5A0  'U '
         DATA    X'0093'          ; 0F39 0093  SMU: class 3
         DATA    X'C9CE'          ; 0F3A C9CE  'IN'
         DATA    X'D2A0'          ; 0F3B D2A0  'R '
         DATA    X'0013'          ; 0F3C 0013  INR: class 3
         DATA    X'C5CE'          ; 0F3D C5CE  'EN'
         DATA    X'C2A0'          ; 0F3E C2A0  'B '
         DATA    X'0023'          ; 0F3F 0023  ENB: class 3
         DATA    X'C4D3'          ; 0F40 C4D3  'DS'
         DATA    X'C2A0'          ; 0F41 C2A0  'B '
         DATA    X'0033'          ; 0F42 0033  DSB: class 3
         DATA    X'D3D2'          ; 0F43 D3D2  'SR'
         DATA    X'C1A0'          ; 0F44 C1A0  'A '
         DATA    X'0904'          ; 0F45 0904  SRA: class 4
         DATA    X'D3CC'          ; 0F46 D3CC  'SL'
         DATA    X'C1A0'          ; 0F47 C1A0  'A '
         DATA    X'0914'          ; 0F48 0914  SLA: class 4
         DATA    X'D3D2'          ; 0F49 D3D2  'SR'
         DATA    X'CCA0'          ; 0F4A CCA0  'L '
         DATA    X'0A04'          ; 0F4B 0A04  SRL: class 4
         DATA    X'D3CC'          ; 0F4C D3CC  'SL'
         DATA    X'CCA0'          ; 0F4D CCA0  'L '
         DATA    X'0A14'          ; 0F4E 0A14  SLL: class 4
         DATA    X'D3D2'          ; 0F4F D3D2  'SR'
         DATA    X'C3A0'          ; 0F50 C3A0  'C '
         DATA    X'0A44'          ; 0F51 0A44  SRC: class 4
         DATA    X'D3CC'          ; 0F52 D3CC  'SL'
         DATA    X'C3A0'          ; 0F53 C3A0  'C '
         DATA    X'0A54'          ; 0F54 0A54  SLC: class 4
         DATA    X'C8CC'          ; 0F55 C8CC  'HL'
         DATA    X'D4A0'          ; 0F56 D4A0  'T '
         DATA    X'0005'          ; 0F57 0005  HLT: class 5
         DATA    X'D3CC'          ; 0F58 D3CC  'SL'
         DATA    X'CDA0'          ; 0F59 CDA0  'M '
         DATA    X'0046'          ; 0F5A 0046  SLM: class 6, as are the rest to NOP
         DATA    X'D3C7'          ; 0F5B D3C7  'SG'
         DATA    X'CDA0'          ; 0F5C CDA0  'M '
         DATA    X'0056'          ; 0F5D 0056
         DATA    X'D3C1'          ; 0F5E D3C1  'SA'
         DATA    X'DAA0'          ; 0F5F DAA0  'Z '
         DATA    X'0806'          ; 0F60 0806
         DATA    X'D3C1'          ; 0F61 D3C1  'SA'
         DATA    X'D0A0'          ; 0F62 D0A0  'P '
         DATA    X'0816'          ; 0F63 0816
         DATA    X'D3C1'          ; 0F64 D3C1  'SA'
         DATA    X'CDA0'          ; 0F65 CDA0  'M '
         DATA    X'0826'          ; 0F66 0826
         DATA    X'D3D8'          ; 0F67 D3D8  'SX'
         DATA    X'D0A0'          ; 0F68 D0A0  'P '
         DATA    X'0406'          ; 0F69 0406
         DATA    X'D3D8'          ; 0F6A D3D8  'SX'
         DATA    X'CDA0'          ; 0F6B CDA0  'M '
         DATA    X'0506'          ; 0F6C 0506
         DATA    X'D3C1'          ; 0F6D D3C1  'SA'
         DATA    X'CFA0'          ; 0F6E CFA0  'O '
         DATA    X'0836'          ; 0F6F 0836
         DATA    X'D3D3'          ; 0F70 D3D3  'SS'
         DATA    X'C5A0'          ; 0F71 C5A0  'E '
         DATA    X'08B6'          ; 0F72 08B6
         DATA    X'D3D3'          ; 0F73 D3D3  'SS'
         DATA    X'B0A0'          ; 0F74 B0A0  '0 '
         DATA    X'08C6'          ; 0F75 08C6
         DATA    X'D3D3'          ; 0F76 D3D3  'SS'
         DATA    X'B1A0'          ; 0F77 B1A0  '1 '
         DATA    X'08D6'          ; 0F78 08D6
         DATA    X'D3D3'          ; 0F79 D3D3  'SS'
         DATA    X'B2A0'          ; 0F7A B2A0  '2 '
         DATA    X'08E6'          ; 0F7B 08E6
         DATA    X'D3D3'          ; 0F7C D3D3  'SS'
         DATA    X'B3A0'          ; 0F7D B3A0  '3 '
         DATA    X'08F6'          ; 0F7E 08F6
         DATA    X'D3D8'          ; 0F7F D3D8  'SX'
         DATA    X'C5A0'          ; 0F80 C5A0  'E '
         DATA    X'0856'          ; 0F81 0856
         DATA    X'D3CE'          ; 0F82 D3CE  'SN'
         DATA    X'CFA0'          ; 0F83 CFA0  'O '
         DATA    X'08A6'          ; 0F84 08A6
         DATA    X'D3CC'          ; 0F85 D3CC  'SL'
         DATA    X'D3A0'          ; 0F86 D3A0  'S '
         DATA    X'0846'          ; 0F87 0846
         DATA    X'D3C5'          ; 0F88 D3C5  'SE'
         DATA    X'D1A0'          ; 0F89 D1A0  'Q '
         DATA    X'0866'          ; 0F8A 0866
         DATA    X'D3CE'          ; 0F8B D3CE  'SN'
         DATA    X'C5A0'          ; 0F8C C5A0  'E '
         DATA    X'0876'          ; 0F8D 0876
         DATA    X'D3C7'          ; 0F8E D3C7  'SG'
         DATA    X'D2A0'          ; 0F8F D2A0  'R '
         DATA    X'0886'          ; 0F90 0886
         DATA    X'D3CC'          ; 0F91 D3CC  'SL'
         DATA    X'C5A0'          ; 0F92 C5A0  'E '
         DATA    X'0896'          ; 0F93 0896
         DATA    X'C3C5'          ; 0F94 C3C5  'CE'
         DATA    X'D8A0'          ; 0F95 D8A0  'X '
         DATA    X'0066'          ; 0F96 0066
         DATA    X'C3D8'          ; 0F97 C3D8  'CX'
         DATA    X'C5A0'          ; 0F98 C5A0  'E '
         DATA    X'0076'          ; 0F99 0076
         DATA    X'CDD3'          ; 0F9A CDD3  'MS'
         DATA    X'CBA0'          ; 0F9B CBA0  'K '
         DATA    X'00A6'          ; 0F9C 00A6
         DATA    X'D5CE'          ; 0F9D D5CE  'UN'
         DATA    X'CDA0'          ; 0F9E CDA0  'M '
         DATA    X'00B6'          ; 0F9F 00B6
         DATA    X'C3CC'          ; 0FA0 C3CC  'CL'
         DATA    X'D2A0'          ; 0FA1 D2A0  'R '
         DATA    X'0106'          ; 0FA2 0106
         DATA    X'C3CD'          ; 0FA3 C3CD  'CM'
         DATA    X'D0A0'          ; 0FA4 D0A0  'P '
         DATA    X'0116'          ; 0FA5 0116
         DATA    X'C9CE'          ; 0FA6 C9CE  'IN'
         DATA    X'D6A0'          ; 0FA7 D6A0  'V '
         DATA    X'0126'          ; 0FA8 0126
         DATA    X'C3C1'          ; 0FA9 C3C1  'CA'
         DATA    X'D8A0'          ; 0FAA D8A0  'X '
         DATA    X'0136'          ; 0FAB 0136
         DATA    X'C3D8'          ; 0FAC C3D8  'CX'
         DATA    X'C1A0'          ; 0FAD C1A0  'A '
         DATA    X'0146'          ; 0FAE 0146
         DATA    X'CECF'          ; 0FAF CECF  'NO'
         DATA    X'D0A0'          ; 0FB0 D0A0  'P '
         DATA    X'0A06'          ; 0FB1 0A06
         DATA    X'C9D8'          ; 0FB2 C9D8  'IX'
         DATA    X'D3A0'          ; 0FB3 D3A0  'S '
         DATA    X'0407'          ; 0FB4 0407  IXS: class 7
         DATA    X'C4D8'          ; 0FB5 C4D8  'DX'
         DATA    X'D3A0'          ; 0FB6 D3A0  'S '
         DATA    X'0507'          ; 0FB7 0507  DXS: class 7
         DATA    X'CCCC'          ; 0FB8 CCCC  'LL'
         DATA    X'C2A0'          ; 0FB9 C2A0  'B '
         DATA    X'0607'          ; 0FBA 0607  LLB: class 7
         DATA    X'C3CC'          ; 0FBB C3CC  'CL'
         DATA    X'C2A0'          ; 0FBC C2A0  'B '
         DATA    X'0707'          ; 0FBD 0707  CLB: class 7
         DATA    X'C4C9'          ; 0FBE C4C9  'DI'
         DATA    X'CEA0'          ; 0FBF CEA0  'N '
         DATA    X'0208'          ; 0FC0 0208  DIN: class 8
         DATA    X'C4CF'          ; 0FC1 C4CF  'DO'
         DATA    X'D4A0'          ; 0FC2 D4A0  'T '
         DATA    X'0308'          ; 0FC3 0308  DOT: class 8
         DATA    X'CDD0'          ; 0FC4 CDD0  'MP'
         DATA    X'D9A0'          ; 0FC5 D9A0  'Y '
         DATA    X'0B09'          ; 0FC6 0B09  MPY: class 9
         DATA    X'C4C9'          ; 0FC7 C4C9  'DI'
         DATA    X'D6A0'          ; 0FC8 D6A0  'V '
         DATA    X'0C09'          ; 0FC9 0C09  DIV: class 9
         DATA    X'D3CD'          ; 0FCA D3CD  'SM'
         DATA    X'C2A0'          ; 0FCB C2A0  'B '
         DATA    X'008A'          ; 0FCC 008A  SMB: class A, the instruction being SML
         DATA    X'C5D1'          ; 0FCD C5D1  'EQ'
         DATA    X'D5A0'          ; 0FCE D5A0  'U '
         DATA    X'00B0'          ; 0FCF 00B0  EQU: class B
         DATA    X'C4C1'          ; 0FD0 C4C1  'DA'
         DATA    X'D4C1'          ; 0FD1 D4C1  'TA'
         DATA    X'00C0'          ; 0FD2 00C0  DATA: class C
         DATA    X'C4A0'          ; 0FD3 C4A0  'D '
         DATA    X'A0A0'          ; 0FD4 A0A0  '  '
         DATA    X'00C0'          ; 0FD5 00C0  D: class C
         DATA    X'D2C5'          ; 0FD6 D2C5  'RE'
         DATA    X'D3A0'          ; 0FD7 D3A0  'S '
         DATA    X'00D0'          ; 0FD8 00D0  RES: class D
         DATA    X'CFD2'          ; 0FD9 CFD2  'OR'
         DATA    X'C9C7'          ; 0FDA C9C7  'IG'
         DATA    X'00E0'          ; 0FDB 00E0  ORIG: class E
         DATA    X'CED4'          ; 0FDC CED4  'NT'
         DATA    X'D2D9'          ; 0FDD D2D9  'RY'
         DATA    X'00F0'          ; 0FDE 00F0  NTRY: class F
         DATA    X'CCCF'          ; 0FDF CCCF  'LO'
         DATA    X'C1C4'          ; 0FE0 C1C4  'AD'
         DATA    X'0100'          ; 0FE1 0100  LOAD: class 10
         DATA    X'CCC9'          ; 0FE2 CCC9  'LI'
         DATA    X'C2D2'          ; 0FE3 C2D2  'BR'
         DATA    X'0110'          ; 0FE4 0110  LIBR: class 11
         DATA    X'C5CE'          ; 0FE5 C5CE  'EN'
         DATA    X'C4A0'          ; 0FE6 C4A0  'D '
         DATA    X'0120'          ; 0FE7 0120  END: class 12
         DATA    X'C2D9'          ; 0FE8 C2D9  'BY'
         DATA    X'D4C5'          ; 0FE9 D4C5  'TE'
         DATA    X'0130'          ; 0FEA 0130  BYTE: class 13
         DATA    X'C5CE'          ; 0FEB C5CE  'EN'
         DATA    X'C4C3'          ; 0FEC C4C3  'DC'
         DATA    X'0140'          ; 0FED 0140  ENDC: class 14
         DATA    X'D4D2'          ; 0FEE D4D2  'TR'
         DATA    X'D5C5'          ; 0FEF D5C5  'UE'
         DATA    X'0150'          ; 0FF0 0150  TRUE: class 15
         DATA    X'C6C1'          ; 0FF1 C6C1  'FA'
         DATA    X'CCD3'          ; 0FF2 CCD3  'LS'
         DATA    X'0160'          ; 0FF3 0160  FALS: class 16
         DATA    X'0000'          ; 0FF4 0000  the end of the table
         DATA    X'0029'          ; 0FF5 0029  not SYM I's: the tape's check word, its bytes' sum folded once
         END
