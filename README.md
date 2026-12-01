# Bux

An Apple II-class emulator environment that will store machine
state across all forks and time. The journal (phext 0x02
succession / 0x03 forks) lands after the machine stands —
this release is the machine, productized.

## S1977 — the Founding Quad (release 1.0)

The first model year of the 1977a line: four machines
slapped into one box with low-tech interconnects, plus the
founding timeline's two decisive devices — the SSD
breakthrough and the Aperture Shift link.

- **CPU**: quad-core, 256 KHz per core (262,144 Hz — powers
  of two throughout the founding box; 2^20 cycles/sec across
  the quad), on **cascading clocks** — all slightly out of
  phase (fixed quarter-period offsets, so replay stays
  deterministic). The core in the slot (`src/machine.rs`,
  trait `Cpu`) is **our own clean-room NMOS 6502**
  (`src/cpu6502.rs`, MIT, Copyright (c) Phext, Inc.), written
  from published behavioral facts only — the MCS6500 family
  documentation and the standard public opcode matrix — and
  proven against the public acceptance suites: Klaus
  Dormann's 6502 functional test (success trap at $3469
  after 96,241,367 cycles; test binary sha256
  fa12bfc761e6f9057e4cc01a665a7b800ff01ae91f598af1e39a1201d01953fd)
  and Tom Harte's SingleStepTests (51,200 per-instruction
  cases, all passing, documented and undocumented alike),
  differentially checked against a reference core run as an
  oracle before that core was retired from the tree. That
  proof ran at the core's landing (EE 1711); the core in
  this release is byte-identical to the proven one
  (src/cpu6502.rs sha256
  3b906b84987790f29d07c65e9851f45eb0774fc04395c3f7da2712241e726e29).
  The NOP-sled placeholder remains as the pre-install boot
  default.
- **RAM**: 256 KB total, 64 KB per machine (private, not
  shared).
- **Display**: 560x384 — four multiplexed 280x192 screens
  in a 2x2 grid on the founding 20" orange OLED panel
  (in 1977a the orange is phosphor emission in a flat
  panel; the decay is the display's physics, modeled in
  `src/crt.rs`).
- **Storage**: an **8 MB SSD per machine at 256 KB/s**
  (`src/ssd.rs`) — sector device at $DFF8-$DFFB with its
  buffer at $DC00, the transfer rate modeled in cycles
  (one byte per cycle; a 512-byte sector takes exactly
  512 cycles) — plus one 1.2 MB floppy drive per CPU
  (1,228,800 bytes) as the era's removable media.
- **Network**: the **Aperture Shift link** (`src/net.rs`)
  — 128 bytes/sec from 1977, modeled as one byte per
  2,048 cycles in both directions. Receive register
  $DFFC (keyboard-style strobe), transmit $DFFD/$DFFE;
  the far end of the wire is the host, which wires
  machines to each other.
- **Input**: one keyboard with automatic KVM switching,
  delivered through a queue so no keystroke is ever lost
  (EE 1868); four joysticks, one per player.
- **Audio**: multiplexed — the focused machine's speaker
  wins unless another machine is sounding.
- **Frame selector**: libphext-rs on the simulator side,
  exposed to the machine as a special universal frame
  selector. Frames are addressed by phext coordinate
  (`src/frame_selector.rs`).

Boot: four copies of the **Phext, Inc. ROM** — our
clean-room monitor, the shipped firmware of the Bux line
(`monitor/monitor.asm`) — one per machine, under the
multiplexer. Users may import their own ROMs per machine
(converted to phexts on import); the Phext, Inc. ROM is
the shipped default.

## Prices (in-sim economy, Exo Bucks)

- Single base machine: 1,250
- SSD upgrade: 5,000
- Quad machine (this box): 5,000
- Quad + SSD: 10,000
- Single + SSD: 6,250

## Build

```
cargo build
cargo test
cargo run        # boots the box headless, writes bux-frame.pgm
```

The test suite (21 tests) covers the clock cascade, the
multiplexer, the clean-room core, the monitor's boot and
echo at text level, both devices at their rated speeds,
and the EE 1868 phantom-key regressions (empty boot
line; burst keys never lost). The workstation that
renders this machine lives in wbic16/time-computer.

Copyright (c) Phext, Inc.
