# Bux

An Apple II-class emulator environment that stores machine
state across all forks and time: neverlost (the delta
journal, phext 0x02 succession / 0x03 forks) and Delta
Scroll (its compressor) are in this tree, with the
state-store benchmark as `examples/neverlost_bench.rs`.

## S1982 — the Deliverable (release 1.0)

The 1982 model is the generation change (G2) and the
journey's named deliverable: time travel, shipped. Eight
cores at 1 MHz, a bigger drive, a faster link — and
**neverlost 1.0**, the state store grown up: the core
reports the pages it writes, so the recorder diffs only
what changed (interactive recording overhead fell from
356% to 63%), and `verify()` audits any fork end to end —
the journal alone must rebuild what the checkpoints claim.

Per MODELS.md the generation rebalances: 512 KB across
**eight** machines at 64 KB addressable each — the aux
store is traded for cores this year and returns in S1984
when the line steps to 1 MB. The copier device stands in
the tree; on this geometry its registers are inert.

- **CPU**: eight cores, **1 MHz per core** (1,000,000 Hz;
  8,000,000 cycles/sec aggregate), on **cascading
  clocks** — fixed eighth-period phase offsets, so replay
  stays deterministic. The core in the slot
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
  3b906b84987790f29d07c65e9851f45eb0774fc04395c3f7da2712241e726e29)
  — its only change since is recorder plumbing (a
  dirty-page map), no behavioral change.
- **RAM**: 512 KB total, 64 KB addressable per machine.
- **Display**: 1120x384 — eight multiplexed 280x192
  screens in a 4x2 grid on the 20" orange OLED panel (in
  1977a the orange is phosphor emission in a flat panel;
  the decay is the display's physics, `src/crt.rs`).
- **Storage**: a **10 MB SSD per machine at 0.6 MB/s**
  (`src/ssd.rs`) — sector device at $DFF8-$DFFB, buffer
  at $DC00, rate exact at this clock by fractional byte
  credit (833 cycles per sector) — plus one 1.2 MB
  floppy drive per CPU (1,228,800 bytes).
- **Network**: the **Aperture Shift link** (`src/net.rs`)
  steps to **150 bytes/sec**, exact by remainder-carried
  spacing (6,666.67 cycles per byte on average). Receive
  $DFFC, transmit $DFFD/$DFFE.
- **State store — neverlost 1.0**: delta journal over
  dirty pages, Delta Scroll compression, forks, the
  jump, and the audit. Measured on this model by the
  benchmark: journal 0.008–1.226 B/cycle by workload,
  any recorded state reachable in microseconds, an idle
  machine-hour of archive ≈ 12 MB at this clock.
- **Input**: one keyboard with automatic KVM switching,
  delivered through a queue so no keystroke is ever lost
  (EE 1868); eight joysticks, one per player.
- **Audio**: multiplexed — the focused machine's speaker
  wins unless another machine is sounding.
- **Frame selector**: libphext-rs on the simulator side
  (`src/frame_selector.rs`).

Boot: eight copies of the **Phext, Inc. ROM** — our
clean-room monitor, the shipped firmware of the Bux line
(`monitor/monitor.asm`), its banner stating this model's
memory and clock — one per machine, under the
multiplexer. Users may import their own ROMs per machine
(converted to phexts on import); the Phext, Inc. ROM is
the shipped default.

Lineage: S1977, the Founding Quad, at tag `s1977-1.0`;
S1979, the Clock Product, at `s1979-1.0`; S1981, the
Memory Product, at `s1981-1.0`. Specs and measured
stream figures per year are recorded in the Reboot
programme's MODELS.md.

## Prices (in-sim economy, Exo Bucks)

The list is linear — a box is its machines at 1,250
each, the SSD fit adds 5,000 per box:

- Single base machine: 1,250
- SSD upgrade (per box): 5,000
- Quad machine: 5,000 · Quad + SSD: 10,000
- Single + SSD: 6,250
- **Oct machine (this box): 10,000 · Oct + SSD: 15,000**

## Build

```
cargo build
cargo test
cargo run        # boots the box headless, writes bux-frame.pgm
```

The test suite (32 tests) covers the clock cascade at
eighth-period phases, the 4x2 multiplexer, the
clean-room core, the monitor's boot and echo at text
level, all devices at their rated behavior, the state
store's byte-exact reconstruction, execution-true
jumps, dirty-page journaling of host writes, the
verify() audit (including its tamper-negative), and
the EE 1868 phantom-key regressions. The workstation
that renders this machine lives in wbic16/time-computer.

Copyright (c) Phext, Inc.

## Boot Disk

Every machine boots from disk as well as from its ROM
image. The floppy drive takes a 1.2 MB image (the
era-authentic container — shorter images zero-pad,
longer ones are rejected) and exposes it to software
through registers mirroring the SSD's:

- $DFE0-$DFE2: sector byte address (24-bit, 512-aligned)
- $DFE3: command — 1 = read sector into the buffer,
  2 = write the buffer; the host clears it to 0 when
  the transfer completes (25,000 B/s at any clock)
- $D900-$DAFF: the 512-byte sector buffer

The Bux disk-boot standard: sector 0 is the boot
sector. Booting copies it to $0800, points the reset
vector at $0800, and cold-resets — the boot sector
runs with the boot ROM still resident above it and
pulls the rest of the disk through the registers.
`assets/demo-disk.img` is a bootable demo (assemble
its source, monitor/boot.asm, with
tools/build_demo_disk.py): it paints the framebuffer,
banners the text shadow, and reads sector 1 through
the registers to prove the path.
`assets/launch-disk.img` is the Bux Computers launch
disk (tools/build_launch_disk.py; loader
monitor/launchboot.asm): its program loads to $E000,
clears the framebuffer, and draws the launch text
with the monitor's own glyphs, one line at a time -
the front door of the Ultima lab.

## Real Disk Images (Disk II)

A machine can also boot a **real** Apple II disk image
— a `.dsk` file of exactly 143,360 bytes (35 tracks ×
16 sectors × 256 bytes, DOS logical order). Booting one
enters the machine's Apple-compat profile: the image
becomes a nibble stream behind an emulated slot-6 Disk
II controller, and the machine boots through a
clean-room card firmware at $C600 (ours —
`monitor/disk2boot.asm`, no Apple code) exactly the way
period software expects:

- $C0E0-$C0E7: stepper phases (the head moves in
  half-tracks, recalibration clamps at track 0)
- $C0E8/$C0E9: motor off / on
- $C0EC: the read register — a stream byte presents
  with bit 7 set only in the last cycles of its
  32-cycle period at 1 MHz, so a BPL poll loop consumes
  exactly one byte per read (the RWTS contract)
- The stream itself: self-sync gaps, address fields
  (D5 AA 96, odd/even-encoded volume/track/sector/
  checksum), data fields (D5 AA AD, 6-and-2 GCR,
  XOR-chained), DOS 3.3 sector skew

The card firmware's BOOT entry builds a GCR decode
table in RAM, recalibrates, and reads sector 0 to $0800
through the stream; its READSECT entry ($C610: A =
sector, Y = destination page) is the same call the
period boot code makes. The Apple text page ($0400) is
the display in this profile — the host renders it
host-side (the Bux framebuffer span is ordinary RAM to
Apple software; the boot sector itself lives in it).

`tools/build_test_dsk.py` builds the proof image
`tools/test-dsk/test-dos.dsk`: our own guest boot
sector, in the real format, driving the emulated
hardware the standard way — it banners the text page
and pulls sector 1 in through READSECT. The native
suite carries the end-to-end test
(`real_image_boots_and_reads_sector_one`). The drive
is read-only in this version; writes are later work.

## Hot-Plug SSD

The SSD is a boot device too. `insert_ssd` hot-plugs
an image into the drive (the machine keeps running;
the SSD persists across reboots), and `boot_ssd` runs
the Bux disk-boot standard sourced from the SSD:
sector 0 to $0800, reset vector redirected, cold
reset — with follow-up sectors pulled through the SSD
registers at this model year's 614,400 B/s instead of
the floppy's 25,000 B/s. `assets/demo-ssd.img`
(monitor/ssdboot.asm, built by
tools/build_demo_ssd.py) is the proof image: it
banners the text shadow and reads sector 1 through
the SSD registers. In the Ultima workstation
(wbic16/time-computer) every machine renders both
drives — a Disk II floppy slot and an SSD caddy — and
the software library on the left drags onto either.
