# Bux

An Apple II-class emulator environment that stores machine
state across all forks and time: neverlost (the delta
journal, phext 0x02 succession / 0x03 forks) and Delta
Scroll (its compressor) are in this tree, with the
state-store benchmark as `examples/neverlost_bench.rs`.

## S1981 — the Memory Product (release 1.0)

The third model year is a memory product: the box doubles
to **512 KB** — 128 KB per machine. A 6502 addresses
64 KB, so the new memory arrives the era's way: an
**auxiliary store** of 64 KB per machine, reached through
a **block copier** in the device page (`src/aux.rs`).
Software names source, destination, and length; the host
moves the block, the way DMA block-move hardware did. The
aux store persists across reboots, and it is recorded
state in full: neverlost's record of a machine is its
whole 128 KB, and a jump restores both halves.

- **CPU**: quad-core, 500 KHz per core (500,000 Hz;
  2,000,000 cycles/sec across the quad), on **cascading
  clocks** — fixed quarter-period phase offsets, so
  replay stays deterministic. The core in the slot
  (`src/machine.rs`, trait `Cpu`) is **our own clean-room
  NMOS 6502** (`src/cpu6502.rs`, MIT, Copyright (c)
  Phext, Inc.), proven against the public acceptance
  suites: Klaus Dormann's 6502 functional test (success
  trap at $3469 after 96,241,367 cycles; test binary
  sha256 fa12bfc761e6f9057e4cc01a665a7b800ff01ae91f598af1e39a1201d01953fd)
  and Tom Harte's SingleStepTests (51,200 cases, all
  passing). That proof ran at the core's landing
  (EE 1711); the core here is byte-identical to the
  proven one (src/cpu6502.rs sha256
  3b906b84987790f29d07c65e9851f45eb0774fc04395c3f7da2712241e726e29).
- **RAM**: **512 KB total** — per machine, 64 KB
  addressable plus the 64 KB aux store. Copier registers
  at $DFF1-$DFF7 (source, destination, length, command);
  lengths clamp at the spaces' edges. The widening is
  carried honestly through the state store: journal
  events address the full 128 KB (u32 addresses), and
  the slice diff covers every page.
- **Display**: 560x384 — four multiplexed 280x192 screens
  in a 2x2 grid on the 20" orange OLED panel (in 1977a
  the orange is phosphor emission in a flat panel; the
  decay is the display's physics, modeled in `src/crt.rs`).
- **Storage**: an **8 MB SSD per machine at 256 KB/s**
  (`src/ssd.rs`) — sector device at $DFF8-$DFFB, buffer
  at $DC00, rate kept exact at this clock by fractional
  byte credit (977 cycles per sector) — plus one 1.2 MB
  floppy drive per CPU (1,228,800 bytes).
- **Network**: the **Aperture Shift link** (`src/net.rs`)
  — **128 bytes/sec**, exact by remainder-carried spacing
  (3,906.25 cycles per byte on average). Receive $DFFC,
  transmit $DFFD/$DFFE.
- **State store**: neverlost + Delta Scroll, measured by
  the benchmark on each model year — journal costs are
  per-cycle and clock-invariant; storage per machine-hour
  is in single-digit megabytes idle.
- **Input**: one keyboard with automatic KVM switching,
  delivered through a queue so no keystroke is ever lost
  (EE 1868); four joysticks, one per player.
- **Audio**: multiplexed — the focused machine's speaker
  wins unless another machine is sounding.
- **Frame selector**: libphext-rs on the simulator side
  (`src/frame_selector.rs`).

Boot: four copies of the **Phext, Inc. ROM** — our
clean-room monitor, the shipped firmware of the Bux line
(`monitor/monitor.asm`), its banner stating this model's
memory and clock — one per machine, under the
multiplexer. Users may import their own ROMs per machine
(converted to phexts on import); the Phext, Inc. ROM is
the shipped default.

Lineage: S1977, the Founding Quad, stands at tag
`s1977-1.0`; S1979, the Clock Product, at `s1979-1.0`.
Specs and measured stream figures per year are recorded
in the Reboot programme's MODELS.md.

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

The test suite covers the clock cascade, the
multiplexer, the clean-room core, the monitor's boot and
echo at text level, all three devices at their rated
behavior (SSD, Aperture link, aux copier), the state
store's byte-exact reconstruction and execution-true
jumps — now over 128 KB states — and the EE 1868
phantom-key regressions. The workstation that renders
this machine lives in wbic16/time-computer.

Copyright (c) Phext, Inc.
