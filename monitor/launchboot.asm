; BUX LAUNCH DISK - boot sector (sector 0, loaded at $0800)
; Loads the launch program (sectors 1-3) to $E000 through
; the floppy registers ($DFE0-$DFE3, buffer $D900) and
; jumps to it. $E000 is the monitor ROM's home, but a
; disk boot never returns there - the RAM is free, and
; it sits outside the framebuffer, so the program's
; own bytes never paint on the screen it draws.
;
; Copyright (c) 2026 Phext, Inc. MIT license.

        .org $0800
START:  CLD
        LDX #$FF
        TXS
        LDA #$00
        STA $E0         ; sector counter 0..2
        STA $E2         ; DST low
        STA $E6         ; SRC low
        LDA #$E0
        STA $E3         ; DST = $E000
        LDA #$D9
        STA $E7         ; SRC = $D900 (floppy buffer)
        LDA #$02
        STA $E4         ; floppy MID: sector 1 -> 2, then 4, 6
SEC:    LDA #$00
        STA $DFE0
        LDA $E4
        STA $DFE1
        LDA #$00
        STA $DFE2
        LDA #$01
        STA $DFE3
POLL:   LDA $DFE3
        BNE POLL
        LDX #$02        ; two pages per sector
PAGE:   LDY #$00
CPY:    LDA ($E6),Y
        STA ($E2),Y
        INY
        BNE CPY
        INC $E7
        INC $E3
        DEX
        BNE PAGE
        LDA #$D9        ; buffer pointer back to $D900
        STA $E7
        INC $E4
        INC $E4
        INC $E0
        LDA $E0
        CMP #$03
        BNE SEC
        JMP $E000
