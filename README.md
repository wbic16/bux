# Bux

An Apple II-class emulator environment that stores machine
state across all forks and time: neverlost (the delta
journal, phext 0x02 succession / 0x03 forks) and Delta
Scroll (its compressor) are in this tree, with the
state-store benchmark as `examples/neverlost_bench.rs`.

## S1979 — the Clock Product (release 1.0)

The second model year of the 1977a line is a clock
product: same box, same devices, one change — the cores
run at 500 KHz. Everything the clock touches was
re-derived, and the rates that belong to the devices
(the SSD's transfer rate, the link's byte rate) are held
exact at the new clock by fractional accounting, not
rounded.

- **CPU**: quad-core, **500 KHz per core** (500,000 Hz;
  2,000,000 cycles/sec across the quad), on **cascading
  clocks** — fixed quarter-period phase offsets, so
  replay stays deterministic. The core in the slot
  (`src/machine.rs`, trait `Cpu`) is **our own clean-room
  NMOS 6502** (`src/cpu6502.rs`, MIT, Copyright (c)
  Phext, Inc.), written from published behavioral facts
  only and proven against the public acceptance suites:
  Klaus Dormann's 6502 functional test (success trap at
  $3469 after 96,241,367 cycles; test binary sha256
  fa12bfc761e6f9057e4cc01a665a7b800ff01ae91f598af1e39a1201d01953fd)
  and Tom Harte's SingleStepTests (51,200 per-instruction
  cases, all passing). That proof ran at the core's
  landing (EE 1711); the core in this release is
  byte-identical to the proven one (src/cpu6502.rs sha256
  3b906b84987790f29d07c65e9851f45eb0774fc04395c3f7da2712241e726e29).
- **RAM**: 256 KB total, 64 KB per machine (private, not
  shared). The memory product is next year's (S1981).
- **Display**: 560x384 — four multiplexed 280x192 screens
  in a 2x2 grid on the 20" orange OLED panel (in 1977a
  the orange is phosphor emission in a flat panel; the
  decay is the display's physics, modeled in `src/crt.rs`).
- **Storage**: an **8 MB SSD per machine at 256 KB/s**
  (`src/ssd.rs`) — sector device at $DFF8-$DFFB, buffer
  at $DC00. The rate belongs to the drive, not the
  clock: at 500 KHz a 512-byte sector takes 977 cycles,
  kept exact by a fractional byte-credit accumulator —
  plus one 1.2 MB floppy drive per CPU (1,228,800 bytes)
  as the era's removable media.
- **Network**: the **Aperture Shift link** (`src/net.rs`)
  — **128 bytes/sec**, held exact at the new clock by
  remainder-carried spacing (3,906.25 cycles per byte on
  average). Receive register $DFFC (keyboard-style
  strobe), transmit $DFFD/$DFFE; the host wires machines
  to each other.
- **State store**: neverlost + Delta Scroll, measured on
  this clock by the benchmark — journal 0.028–1.115
  B/cycle by workload class, any recorded state
  reachable in microseconds, an idle machine-hour of
  archive in single-digit megabytes.
- **Input**: one keyboard with automatic KVM switching,
  delivered through a queue so no keystroke is ever lost
  (EE 1868); four joysticks, one per player.
- **Audio**: multiplexed — the focused machine's speaker
  wins unless another machine is sounding.
- **Frame selector**: libphext-rs on the simulator side,
  exposed to the machine as a special universal frame
  selector (`src/frame_selector.rs`).

Boot: four copies of the **Phext, Inc. ROM** — our
clean-room monitor, the shipped firmware of the Bux line
(`monitor/monitor.asm`), its banner stating this model's
clock — one per machine, under the multiplexer. Users
may import their own ROMs per machine (converted to
phexts on import); the Phext, Inc. ROM is the shipped
default.

Lineage: S1977, the Founding Quad (262,144 Hz), stands
at tag `s1977-1.0`. The founding spec and its measured
stream figures are recorded there and in the Reboot
programme's MODELS.md.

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

The test suite (26 tests) covers the clock cascade, the
multiplexer, the clean-room core, the monitor's boot and
echo at text level, both devices at their rated speeds
(re-derived for this clock), the state store's
byte-exact reconstruction and execution-true jumps, and
the EE 1868 phantom-key regressions. The workstation
that renders this machine lives in wbic16/time-computer.

Copyright (c) Phext, Inc.
