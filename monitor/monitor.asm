; ---------------------------------------------------------------------
; The Phext, Inc. ROM -- Ultima Bux Monitor, built from scratch.
;
; A minimal clean-room monitor for one Bux machine (6502, 64K RAM).
; It draws its own text into the machine's 280x192 framebuffer with
; its own 6x7 font (40x24 cells), reads the keyboard latch, and
; offers examine / deposit / run / help / cls. No borrowed firmware:
; every byte of this ROM is ours.
;
; Memory map (per machine):
;   $0000-$00FF  zero page (monitor variables)
;   $0100-$01FF  stack
;   $0200-$D3FF  framebuffer: 280x192, one byte per pixel, 0=dark
;   $D400-$D7BF  text shadow buffer (40x24 cells)
;   $D800-$D83F  line input buffer
;   $D880-$DFEF  free RAM for user programs
;   $DFF0        keyboard register: bit 7 set = key waiting,
;                low 7 bits = ASCII; monitor stores 0 to clear
;   $DFF8-$DFFA  SSD sector byte address (24-bit, 512-aligned)
;   $DFFB        SSD command: 1 = read sector, 2 = write the
;                buffer; host clears to 0 when the transfer
;                completes (a sector takes 512 cycles)
;   $DC00-$DDFF  SSD sector buffer (from the free area)
;   $DFE0-$DFE2  floppy sector byte address (24-bit, 512-aligned)
;   $DFE3        floppy command: 1 = read sector, 2 = write the
;                buffer; host clears to 0 when the transfer
;                completes (25,000 B/s at any clock)
;   $D900-$DAFF  floppy sector buffer (from the free area)
;   $DFFC        Aperture link receive register (KBD-style:
;                bit 7 set = byte waiting; one byte per
;                2,048 cycles — 128 B/s at the founding clock)
;   $DFFD        Aperture transmit data byte
;   $DFFE        Aperture transmit control: store 1 to send
;                the data byte; host clears when queued
;   $E000-$FFF9  this ROM (loaded as the boot image)
;   $FFFA-$FFFF  NMI / RESET / IRQ vectors
;
; Copyright (c) 2026 Phext, Inc. MIT license.
; ---------------------------------------------------------------------

KBD     = $DFF0
FB      = $0200
SHADOW  = $D400
LINEBUF = $D800

PTR     = $10
PTR2    = $12
CURROW  = $14
CURCOL  = $15
CHAR    = $16
TMP     = $17
VAL     = $18
CNT     = $1A
LINELEN = $1B
FPTR    = $1C
GPTR    = $1E
SHPTR   = $20
ROWV    = $22
COLV    = $23
TMPX    = $24
M16     = $26
MT      = $28
TMP2    = $2A
OFF     = $2C
PV      = $2E
TPTR    = $30
EXCNT   = $32
DGC     = $33
LPV     = $34

        .org $E000

; ---------------------------------------------------------------- boot
RESET:  LDX #$FF
        TXS
        CLD
        LDA #$00
        STA KBD           ; no phantom keys: the register must
                          ; read "no key waiting" before the
                          ; first poll, whatever byte the host
                          ; RAM powered up with (EE 1868)
        JSR CLEAR
        LDA #$00
        STA CURROW
        STA CURCOL
        LDA #<BANNER
        STA PTR
        LDA #>BANNER
        STA PTR+1
        JSR PRINTSTR
MAIN:   LDA #$3E
        JSR PUTCHAR
        LDA #$20
        JSR PUTCHAR
        JSR READLINE
        JSR EXEC
        JMP MAIN

IRQ:    RTI

; ---------------------------------------------------------------- screen clear
CLEAR:  LDA #$00
        STA PTR
        LDA #$02
        STA PTR+1
        LDY #$00
        LDX #$D2
        LDA #$00
CL_1:   STA (PTR),Y
        INY
        BNE CL_1
        INC PTR+1
        DEX
        BNE CL_1
        LDA #$00
        STA PTR
        LDA #$D4
        STA PTR+1
        LDY #$00
        LDX #$04
        LDA #$00
CL_2:   STA (PTR),Y
        INY
        BNE CL_2
        INC PTR+1
        DEX
        BNE CL_2
        RTS

; ---------------------------------------------------------------- print string at PTR (NUL-terminated), $0D = newline
PRINTSTR:
        LDY #$00
PS_1:   LDA (PTR),Y
        BEQ PS_D
        STY TMP2
        JSR PUTCHAR
        LDY TMP2
        INY
        BNE PS_1
        INC PTR+1
        JMP PS_1
PS_D:   RTS

; ---------------------------------------------------------------- putchar: A = char ($0D = newline). Preserves X.
PUTCHAR:
        CMP #$0D
        BNE PU_1
        JMP NEWLINE
PU_1:   STA CHAR
        JSR CELLPUT
        INC CURCOL
        LDA CURCOL
        CMP #40
        BNE PU_D
        JSR NEWLINE
PU_D:   RTS

; ---------------------------------------------------------------- store CHAR into shadow cell at cursor + draw it
CELLPUT:
        JSR SHOFF
        LDA CHAR
        LDY #$00
        STA (SHPTR),Y
        JSR DRAWGLYPH
        RTS

; ---------------------------------------------------------------- OFF = CURROW*40 + CURCOL ; SHPTR = $D400 + OFF
SHOFF:  LDA CURROW
        STA M16
        LDA #$00
        STA M16+1
        JSR SHL_M
        JSR SHL_M
        JSR SHL_M
        LDA M16
        STA MT
        LDA M16+1
        STA MT+1
        JSR SHL_M
        JSR SHL_M
        JSR ADD_MT
        LDA M16
        CLC
        ADC CURCOL
        STA OFF
        LDA M16+1
        ADC #$00
        STA OFF+1
        LDA OFF
        STA SHPTR
        LDA OFF+1
        ADC #$D4
        STA SHPTR+1
        RTS

; ---------------------------------------------------------------- 16-bit helpers on M16 / MT
SHL_M:  ASL M16
        ROL M16+1
        RTS

SHL_MT: ASL MT
        ROL MT+1
        RTS

ADD_MT: LDA M16
        CLC
        ADC MT
        STA M16
        LDA M16+1
        ADC MT+1
        STA M16+1
        RTS

; ---------------------------------------------------------------- draw glyph for CHAR at (CURROW, CURCOL)
DRAWGLYPH:
        LDA CHAR
        CMP #$20
        BCC DG_Q
        CMP #$60
        BCC DG_OK
DG_Q:   LDA #$3F
DG_OK:  STA DGC
        LDA CURROW
        STA MT
        LDA #$00
        STA MT+1
        LDA MT
        STA M16
        LDA MT+1
        STA M16+1
        LDA #11
        STA LPV
DG_S1:  JSR SHL_M
        DEC LPV
        BNE DG_S1
        LDA #7
        STA LPV
DG_S2:  JSR SHL_MT
        DEC LPV
        BNE DG_S2
        JSR ADD_MT
        LDA CURROW
        STA MT
        LDA #$00
        STA MT+1
        LDA #6
        STA LPV
DG_S3:  JSR SHL_MT
        DEC LPV
        BNE DG_S3
        JSR ADD_MT
        LDA CURCOL
        STA MT
        LDA #$00
        STA MT+1
        JSR SHL_MT
        JSR SHL_MT
        JSR SHL_MT
        SEC
        LDA MT
        SBC CURCOL
        STA MT
        LDA MT+1
        SBC #$00
        STA MT+1
        JSR ADD_MT
        LDA M16
        STA FPTR
        LDA M16+1
        STA FPTR+1
        LDA FPTR
        CLC
        ADC #$00
        STA FPTR
        LDA FPTR+1
        ADC #$02
        STA FPTR+1
        LDA DGC
        SEC
        SBC #$20
        STA MT
        LDA #$00
        STA MT+1
        JSR SHL_MT
        JSR SHL_MT
        JSR SHL_MT
        LDA #<FONT
        CLC
        ADC MT
        STA GPTR
        LDA #>FONT
        ADC MT+1
        STA GPTR+1
        LDA #$00
        STA ROWV
DG_ROW: LDY ROWV
        LDA (GPTR),Y
        STA TMP
        LDY #$00
DG_BIT: ASL TMP
        LDA #$00
        BCC DG_SET
        LDA #$FF
DG_SET: STA (FPTR),Y
        INY
        CPY #$06
        BNE DG_BIT
        LDA FPTR
        CLC
        ADC #$18
        STA FPTR
        LDA FPTR+1
        ADC #$01
        STA FPTR+1
        INC ROWV
        LDA ROWV
        CMP #$08
        BNE DG_ROW
        RTS

; ---------------------------------------------------------------- newline (+ scroll at row 24)
NEWLINE:
        LDA #$00
        STA CURCOL
        INC CURROW
        LDA CURROW
        CMP #24
        BNE NL_D
        JSR SCROLL
NL_D:   RTS

; ---------------------------------------------------------------- scroll: shadow up one row, re-render all
SCROLL: LDA #$28
        STA PTR
        LDA #$D4
        STA PTR+1
        LDA #$00
        STA PTR2
        LDA #$D4
        STA PTR2+1
        LDA #$98
        STA M16
        LDA #$03
        STA M16+1
SC_C1:  LDY #$00
        LDA (PTR),Y
        STA (PTR2),Y
        INC PTR
        BNE SC_N1
        INC PTR+1
SC_N1:  INC PTR2
        BNE SC_N2
        INC PTR2+1
SC_N2:  LDA M16
        BNE SC_N3
        DEC M16+1
SC_N3:  DEC M16
        LDA M16
        ORA M16+1
        BNE SC_C1
        LDA #$98
        STA PTR
        LDA #$D7
        STA PTR+1
        LDA #$00
        LDY #39
SC_C2:  STA (PTR),Y
        DEY
        BPL SC_C2
        LDA #$00
        STA ROWV
SC_R1:  LDA ROWV
        STA CURROW
        LDA #$00
        STA COLV
SC_R2:  LDA COLV
        STA CURCOL
        JSR SHOFF
        LDY #$00
        LDA (SHPTR),Y
        STA CHAR
        JSR DRAWGLYPH
        INC COLV
        LDA COLV
        CMP #40
        BNE SC_R2
        INC ROWV
        LDA ROWV
        CMP #24
        BNE SC_R1
        LDA #23
        STA CURROW
        LDA #$00
        STA CURCOL
        RTS

; ---------------------------------------------------------------- read a line into $D800 (echo, backspace, uppercase fold)
READLINE:
        LDA #$00
        STA LINELEN
RL_P:   LDA KBD
        BPL RL_P
        AND #$7F
        STA CHAR
        LDA #$00
        STA KBD
        LDA CHAR
        JSR FOLD
        STA CHAR
        CMP #$0D
        BEQ RL_D
        CMP #$08
        BEQ RL_BS
        CMP #$7F
        BEQ RL_BS
        CMP #$20
        BCC RL_P
        LDX LINELEN
        CPX #63
        BCS RL_P
        STA LINEBUF,X
        INC LINELEN
        JSR PUTCHAR
        JMP RL_P
RL_BS:  LDA LINELEN
        BEQ RL_P
        LDA CURCOL
        BEQ RL_P
        DEC LINELEN
        DEC CURCOL
        LDA #$20
        STA CHAR
        JSR CELLPUT
        JMP RL_P
RL_D:   LDX LINELEN
        LDA #$00
        STA LINEBUF,X
        LDA #$0D
        JSR PUTCHAR
        RTS

; ---------------------------------------------------------------- line helpers
SKIPSP: LDA LINEBUF,X
        CMP #$20
        BNE SK_D
        INX
        JMP SKIPSP
SK_D:   RTS

FOLD:   CMP #$61
        BCC FO_D
        CMP #$7B
        BCS FO_D
        AND #$DF
FO_D:   RTS

; MATCH: PTR -> keyword; X = line index. Carry set = match (X past keyword).
MATCH:  LDY #$00
MA_1:   LDA (PTR),Y
        BEQ MA_OK
        STA TMP
        LDA LINEBUF,X
        JSR FOLD
        CMP TMP
        BNE MA_NO
        INX
        INY
        JMP MA_1
MA_OK:  SEC
        RTS
MA_NO:  CLC
        RTS

; DELIM: carry set if LINEBUF,X is NUL or space.
DELIM:  LDA LINEBUF,X
        BEQ DE_Y
        CMP #$20
        BEQ DE_Y
        CLC
        RTS
DE_Y:   SEC
        RTS

; PARSEHEX: digits at LINEBUF,X -> PV (16-bit), CNT digits used, X advanced.
PARSEHEX:
        LDA #$00
        STA PV
        STA PV+1
        STA CNT
PH_1:   LDA LINEBUF,X
        JSR FOLD
        CMP #$30
        BCC PH_D
        CMP #$3A
        BCC PH_N
        CMP #$41
        BCC PH_D
        CMP #$47
        BCS PH_D
        SEC
        SBC #$37
        JMP PH_A
PH_N:   SEC
        SBC #$30
PH_A:   STA TMP
        ASL PV
        ROL PV+1
        ASL PV
        ROL PV+1
        ASL PV
        ROL PV+1
        ASL PV
        ROL PV+1
        LDA PV
        CLC
        ADC TMP
        STA PV
        LDA PV+1
        ADC #$00
        STA PV+1
        INC CNT
        INX
        LDA CNT
        CMP #$04
        BCC PH_1
PH_D:   RTS

; ---------------------------------------------------------------- hex printing
HEXDIG: CMP #$0A
        BCC HD_N
        ADC #$06
HD_N:   ADC #$30
        JMP PUTCHAR

PRINTHEX8:
        PHA
        LSR A
        LSR A
        LSR A
        LSR A
        JSR HEXDIG
        PLA
        AND #$0F
        JSR HEXDIG
        RTS

; ---------------------------------------------------------------- command execution
EXEC:   LDX #$00
        JSR SKIPSP
        LDA LINEBUF,X
        BNE EX_1
        RTS
EX_1:   STX TMPX
        LDA #<KW_HELP
        STA PTR
        LDA #>KW_HELP
        STA PTR+1
        JSR MATCH
        BCC EX_2
        JSR DELIM
        BCC EX_2
        JMP DO_HELP
EX_2:   LDX TMPX
        LDA #<KW_CLS
        STA PTR
        LDA #>KW_CLS
        STA PTR+1
        JSR MATCH
        BCC EX_3
        JSR DELIM
        BCC EX_3
        JMP DO_CLS
EX_3:   LDX TMPX
        LDA #<KW_RUN
        STA PTR
        LDA #>KW_RUN
        STA PTR+1
        JSR MATCH
        BCC EX_HEX
        JSR DELIM
        BCC EX_HEX
        JMP DO_RUN
EX_HEX: LDX TMPX
        JSR PARSEHEX
        LDA CNT
        BNE EX_H1
        JMP EX_ERR
EX_H1:  JSR SKIPSP
        LDA LINEBUF,X
        BEQ EX_J1
        CMP #$3A
        BEQ EX_J2
        JMP EX_ERR
EX_J1:  JMP DO_EXAMINE
EX_J2:  JMP DO_DEPOSIT
EX_ERR: LDA #$3F
        JSR PUTCHAR
        LDA #$0D
        JSR PUTCHAR
        RTS

DO_HELP:
        LDA #<HELPSTR
        STA PTR
        LDA #>HELPSTR
        STA PTR+1
        JSR PRINTSTR
        RTS

DO_CLS: JSR CLEAR
        LDA #$00
        STA CURROW
        STA CURCOL
        RTS

DO_RUN: JSR SKIPSP
        JSR PARSEHEX
        LDA CNT
        BNE DR_1
        JMP EX_ERR
DR_1:   LDA PV
        STA PTR
        LDA PV+1
        STA PTR+1
        JMP (PTR)

DO_EXAMINE:
        LDA PV+1
        JSR PRINTHEX8
        LDA PV
        JSR PRINTHEX8
        LDA #$3A
        JSR PUTCHAR
        LDA #$20
        JSR PUTCHAR
        LDA PV
        STA PTR
        LDA PV+1
        STA PTR+1
        LDA #16
        STA EXCNT
DX_1:   LDY #$00
        LDA (PTR),Y
        JSR PRINTHEX8
        LDA #$20
        JSR PUTCHAR
        INC PTR
        BNE DX_2
        INC PTR+1
DX_2:   DEC EXCNT
        BNE DX_1
        LDA #$0D
        JSR PUTCHAR
        RTS

DO_DEPOSIT:
        INX
        LDA PV
        STA TPTR
        LDA PV+1
        STA TPTR+1
DP_1:   JSR SKIPSP
        LDA LINEBUF,X
        BEQ DP_D
        JSR PARSEHEX
        LDA CNT
        BNE DP_2
        JMP EX_ERR
DP_2:   LDA PV
        LDY #$00
        STA (TPTR),Y
        INC TPTR
        BNE DP_1
        INC TPTR+1
        JMP DP_1
DP_D:   RTS

; ---------------------------------------------------------------- strings
BANNER: .text "PHEXT, INC. ROM\r"
        .text "ULTIMA BUX MONITOR V0.1\r"
        .text "(C) 2026 PHEXT, INC.\r"
        .text "64K RAM - 1000000 HZ\r"
        .text "\r"
        .text "READY.\r"
        .byte 0

HELPSTR:
        .text "COMMANDS:\r"
        .text "HELP - THIS TEXT\r"
        .text "CLS - CLEAR SCREEN\r"
        .text "RUN XXXX - JUMP TO ADDRESS\r"
        .text "XXXX - EXAMINE 16 BYTES\r"
        .text "XXXX: BB BB - DEPOSIT BYTES\r"
        .text "HEX ADDRESSES, 1-4 DIGITS.\r"
        .byte 0

KW_HELP:
        .text "HELP"
        .byte 0
KW_CLS:
        .text "CLS"
        .byte 0
KW_RUN:
        .text "RUN"
        .byte 0

; ---------------------------------------------------------------- font: glyphs for $20-$5F, 8 bytes each
FONT:   .font

; ---------------------------------------------------------------- vectors
        .org $FFFA
        .word IRQ
        .word RESET
        .word IRQ
