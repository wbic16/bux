; BUX DEMO SSD - boot sector (sector 0, loaded at $0800)
; The SSD twin of the demo disk: proves the hot-plug SSD
; boot path end to end. Paints a bright block on the
; framebuffer, writes its banner to the text shadow,
; then reads sector 1 through the SSD registers
; ($DFF8-$DFFB, buffer $DC00) and copies its first line
; into shadow row 1. The SSD moves at 614,400 B/s in
; this model year — the floppy manages 25,000.
;
; Copyright (c) 2026 Phext, Inc. MIT license.

        .org $0800
START:  CLD
        LDX #$FF
        TXS
        ; Bright block: fill framebuffer $0200-$09FF,
        ; skipping page $08 — the boot sector itself
        ; lives there.
        LDA #$FF
        LDX #$00
FILL:   STA $0200,X
        STA $0300,X
        STA $0400,X
        STA $0500,X
        STA $0600,X
        STA $0700,X
        STA $0900,X
        INX
        BNE FILL
        ; Banner into the text shadow, row 0.
        LDX #$00
MSG:    LDA TEXT,X
        BEQ RD
        STA $D400,X
        INX
        BNE MSG
        ; Read sector 1 (byte address 512) via the SSD
        ; registers; poll the command for 0.
RD:     LDA #$00
        STA $DFF8
        LDA #$02
        STA $DFF9
        LDA #$00
        STA $DFFA
        LDA #$01
        STA $DFFB
POLL:   LDA $DFFB
        BNE POLL
        ; Copy the sector's first 40 bytes to row 1.
        LDX #$00
CPY:    LDA $DC00,X
        STA $D428,X
        INX
        CPX #$28
        BNE CPY
HALT:   JMP HALT
TEXT:   .text "BUX SSD BOOT - SECTOR 0 RUNNING"
        .byte 0
