; Guest boot sector for the Disk II mechanism test —
; sector 0 of tools/test-dsk/test-dos.dsk. Loaded at
; $0800 by the card firmware, it banners the text page,
; asks the firmware ($C610) for sector 1, and prints
; that sector's first 20 bytes on text row 2. If the
; nibble layer, the GCR decode, or the timing were
; wrong, the second line would not arrive.
;
; Copyright (c) 2026 Phext, Inc. MIT license.

        .org $0800
        CLD
        LDX #$00
P1:     LDA MSG,X
        BEQ D1
        ORA #$80
        STA $0400,X
        INX
        BNE P1
D1:     LDA #$01
        LDY #$0B
        JSR $C610
        BCS D1
        LDX #$00
P2:     LDA $0B00,X
        ORA #$80
        STA $0500,X
        INX
        CPX #$14
        BNE P2
SPIN:   JMP SPIN
MSG:    .text "BUX DISK II BOOT OK"
        .byte 0
