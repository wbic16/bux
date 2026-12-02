; BUX DEMO DISK - boot sector (sector 0, loaded at $0800)
; Proves the Boot Disk path end to end: paints a bright
; block on the framebuffer, writes its banner to the
; text shadow, then reads sector 1 through the floppy
; registers ($DFE0-$DFE3, buffer $DE00) and copies its
; first line into shadow row 1.
;
; Copyright (c) 2026 Phext, Inc. MIT license.

        .org $0800
START:  CLD
        LDX #$FF
        TXS
        ; Bright block: fill framebuffer $0200-$09FF,
        ; skipping page $08 — the boot sector itself
        ; lives there (the framebuffer is $0200-$D3FF,
        ; and $0800 is inside it; boot code shares the
        ; page with pixels and must not paint itself).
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
        ; Read sector 1 (byte address 512) via the
        ; floppy registers; poll the command for 0.
RD:     LDA #$00
        STA $DFE0
        LDA #$02
        STA $DFE1
        LDA #$00
        STA $DFE2
        LDA #$01
        STA $DFE3
POLL:   LDA $DFE3
        BNE POLL
        ; Copy the sector's first 40 bytes to row 1.
        LDX #$00
CPY:    LDA $DE00,X
        STA $D428,X
        INX
        CPX #$28
        BNE CPY
HALT:   JMP HALT
TEXT:   .text "BUX DISK BOOT - SECTOR 0 RUNNING"
        .byte 0
