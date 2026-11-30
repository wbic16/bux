# Bux

An Apple II-class emulator environment that will store machine
state across all forks and time. v0.1 is the machine only:
**the basic 4x machine**. The journal (phext 0x02 succession /
0x03 forks) lands after the machine stands.

## v0.1 — the basic 4x machine

Four machines slapped into one box with low-tech interconnects:

- **CPU**: quad-core, 256 KHz per core (262,144 Hz — powers of
  two throughout the founding box; 2^20 cycles/sec across the
  quad), on **cascading clocks** — all slightly out of phase
  (fixed quarter-period offsets, so replay stays deterministic).
  The core in the slot (`src/machine.rs`, trait `Cpu`) is **our
  own clean-room NMOS 6502** (`src/cpu6502.rs`, MIT, Copyright
  (c) Phext, Inc.), written from published behavioral facts only
  — the MCS6500 family documentation and the standard public
  opcode matrix — and proven against the public acceptance
  suites: Klaus Dormann's 6502 functional test (success trap at
  $3469) and Tom Harte's SingleStepTests (51,200 per-instruction
  cases, all passing, documented and undocumented alike),
  differentially checked against a reference core run as an
  oracle before that core was retired from the tree. The
  NOP-sled placeholder remains as the pre-install boot default.
- **RAM**: 256 KB total, 64 KB per machine (private, not shared).
- **Display**: 560x384 — four multiplexed 280x192 screens in a
  2x2 grid, rendered as a high-res CRT with phosphor persistence.
- **Storage**: one 1.2 MB floppy drive per CPU (1,228,800 bytes).
  The 1977a SSD (8 MB, 256 KB/sec) is a timeline upgrade, not
  part of the base box.
- **Input**: one keyboard with automatic KVM switching; four
  joysticks, one per player.
- **Audio**: multiplexed — the focused machine's speaker wins
  unless another machine is sounding.
- **Frame selector**: libphext-rs on the simulator side, exposed
  to the machine as a special universal frame selector. Frames
  are addressed by phext coordinate (`src/frame_selector.rs`).

Boot: four copies of the Apple II OS, one per machine, under
the multiplexer.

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

Copyright (c) Phext, Inc.
