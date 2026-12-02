; ---------------------------------------------------------------------
; Bux Disk II card firmware — clean-room boot ROM for the
; slot-6 controller, at $C600. Written from the published
; Disk II format documentation; no Apple code.
;
; Entry points:
;   $C600  BOOT     — build the decode table, motor on,
;                     recalibrate to track 0, read sector 0
;                     to $0800, jump to it.
;   $C610  READSECT — A = sector, Y = destination page.
;                     Reads the sector from the CURRENT
;                     track into that page. Carry clear =
;                     success, carry set = failed (caller
;                     retries). Clobbers $E0-$EF and the
;                     raw-nibble buffer at $0C00; needs
;                     BOOT to have built the decode table
;                     at $0E00.
;
; Reads use the data register's ready semantics: $C0EC
; presents a stream byte with bit 7 set only in the last
; cycles of its 32-cycle period, so a BPL poll loop
; consumes exactly one byte per read — the same contract
; RWTS-style code is written against.
;
; Copyright (c) 2026 Phext, Inc. MIT license.
; ---------------------------------------------------------------------

SECTOR  = $E0
DESTHI  = $E1
TMP     = $E3
TMP2    = $E4
ACC     = $E5
AUXV    = $E6
FIELD   = $E8

        .org $C600
        JMP BOOTMAIN
; READB lives in the pad before $C610: poll the data
; register until a byte is ready, return it in A.
READB:  LDA $C0EC
        BPL READB
        RTS
        .byte 0,0,0,0,0,0,0

; --- READSECT ($C610) ---------------------------------------------
READSECT:
        STA SECTOR
        STY DESTHI
        ; Patch the destination page into both stores.
        LDA DESTHI
        STA DST+2
        STA DST2+2
RSYNC:  ; Find D5 AA 96.
RS1:    JSR READB
        CMP #$D5
        BNE RS1
        JSR READB
        CMP #$AA
        BNE RSYNC
        JSR READB
        CMP #$96
        BNE RSYNC
        ; Read the 8 address-field bytes.
        LDX #$00
RF1:    JSR READB
        STA FIELD,X
        INX
        CPX #$08
        BNE RF1
        ; Decode the four pairs into the sparse slots
        ; FIELD+8 (volume), +10 (track), +12 (sector),
        ; +14 (checksum); verify sector + XOR checksum.
        LDX #$00
FD1:    JSR DEC1
        STA FIELD+8,X
        INX
        INX
        CPX #$08
        BNE FD1
        LDA FIELD+12
        CMP SECTOR
        BEQ SECOK
        JMP RSYNC
SECOK:
        LDA FIELD+8
        EOR FIELD+10
        EOR FIELD+12
        CMP FIELD+14
        BEQ CHKOK
        JMP RSYNC
CHKOK:
        ; Find the data prologue D5 AA AD.
RD0:    JSR READB
        CMP #$D5
        BNE RD0
        JSR READB
        CMP #$AA
        BNE RD0
        JSR READB
        CMP #$AD
        BNE RD0
        ; 343 nibbles into $0C00 (256) and $0D00 (87).
        LDY #$00
RN1:    JSR READB
        STA $0C00,Y
        INY
        BNE RN1
        LDY #$00
RN2:    JSR READB
        STA $0D00,Y
        INY
        CPY #$57
        BNE RN2
        ; Pass A: decode the XOR chain in place.
        LDA #$00
        STA ACC
        LDY #$00
RA1:    LDA $0C00,Y
        TAX
        LDA $0E00,X
        CMP #$FF
        BNE RA1OK
        JMP BAD
RA1OK:  EOR ACC
        STA $0C00,Y
        STA ACC
        ; While passing the aux values (the first 86),
        ; spread their three bit-pairs into LB at $0900:
        ; LB[j], LB[j+86], LB[j+172] (the last only for
        ; j < 84).
        CPY #$56
        BCS RA1C
        STA AUXV
        AND #$03
        JSR SWAP2
        STA $0900,Y
        LDA AUXV
        LSR A
        LSR A
        AND #$03
        JSR SWAP2
        STA $0956,Y
        CPY #$54
        BCS RA1C
        LDA AUXV
        LSR A
        LSR A
        LSR A
        LSR A
        AND #$03
        JSR SWAP2
        STA $09AC,Y
RA1C:   INY
        BNE RA1
        LDY #$00
RA2:    LDA $0D00,Y
        TAX
        LDA $0E00,X
        CMP #$FF
        BNE RA2OK
        JMP BAD
RA2OK:  EOR ACC
        STA $0D00,Y
        STA ACC
        INY
        CPY #$57
        BNE RA2
        ; Checksum: the sender stored the final chain
        ; value u[341] as the 343rd nibble, so running
        ; the chain over all 343 nibbles must yield 0
        ; in the last slot ($0D56). Anything else is a
        ; bad read.
        LDA $0D56
        BEQ SUMOK
        JMP BAD
SUMOK:
        ; Pass B: bytes 0-169 from $0C56, LB $0900
        ; (LB was spread during Pass A).
        LDY #$00
RP1:    LDA $0C56,Y
        ASL A
        ASL A
        STA TMP
        LDA $0900,Y
        ORA TMP
DST:    STA $0800,Y
        INY
        CPY #$AA
        BNE RP1
        ; Bytes 170-255 from $0D00, LB $09AA.
        LDY #$00
RP2:    LDA $0D00,Y
        ASL A
        ASL A
        STA TMP
        LDA $09AA,Y
        ORA TMP
DST2:   STA $08AA,Y
        INY
        CPY #$56
        BNE RP2
        CLC
        RTS
BAD:    SEC
        RTS

; DEC1: decode the field pair at FIELD+X -> A.
DEC1:   LDA FIELD,X
        AND #$55
        ASL A
        STA TMP
        LDA FIELD+1,X
        AND #$55
        ORA TMP
        RTS

; SWAP2: swap the two bits of the value in A (0-3).
SWAP2:  STA TMP2
        AND #$01
        ASL A
        STA TMP
        LDA TMP2
        LSR A
        AND #$01
        ORA TMP
        RTS

; --- BOOTMAIN -------------------------------------------------------
BOOTMAIN:
        CLD
        LDX #$FF
        TXS
        ; Build the RAM decode table at $0E00: fill $FF,
        ; then place each valid nibble's value.
        LDA #$FF
        LDX #$00
BT1:    STA $0E00,X
        INX
        BNE BT1
        LDX #$00
BT2:    LDA GCRTAB,X
        TAY
        TXA
        STA $0E00,Y
        INX
        CPX #$40
        BNE BT2
        ; Motor on (a write; the host watches the tap).
        STA $C0E9
        ; Recalibrate: walk the coils downward through
        ; a zero-page pointer — 24 full $C0E7-$C0E0
        ; sweeps step the head outward to track 0 from
        ; anywhere (the host clamps at 0).
        LDA #$E0
        STA AUXV
        LDA #$C0
        STA AUXV+1
        LDX #$18
BR1:    LDY #$07
BR2:    LDA #$00
        STA (AUXV),Y
        DEY
        BPL BR2
        DEX
        BNE BR1
        ; Read sector 0 to $0800 and jump to it.
BB1:    LDA #$00
        LDY #$08
        JSR READSECT
        BCS BB1
        JMP $0800

; The 64 valid 6-and-2 nibbles, in value order.
GCRTAB: .byte $96,$97,$9A,$9B,$9D,$9E,$9F,$A6,$A7,$AB,$AC,$AD,$AE,$AF,$B2,$B3
        .byte $B4,$B5,$B6,$B7,$B9,$BA,$BB,$BC,$BD,$BE,$BF,$CB,$CD,$CE,$CF,$D3
        .byte $D6,$D7,$D9,$DA,$DB,$DC,$DD,$DE,$DF,$E5,$E6,$E7,$E9,$EA,$EB,$EC
        .byte $ED,$EE,$EF,$F2,$F3,$F4,$F5,$F6,$F7,$F9,$FA,$FB,$FC,$FD,$FE,$FF
