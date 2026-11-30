# Upstream: beebjit 6502 core

The C sources in this directory (and `asm/`) are the 6502 core
of **beebjit**, by Chris Evans <scarybeasts@gmail.com>, fetched
2026-11-30 from Will's fork **wbic16/beebjit** (head df3bb35,
"Created a quick script to make it easier to find the
benchmarks out of the box") — the full 6502 environment held in
the Exocortex.

- License: **GNU GPL v3** (see the upstream COPYING in
  wbic16/beebjit). Bux links this core; the combined work is
  distributed under GPLv3 terms.
- What Bux uses: the interpreter cpu_driver and its support
  (state_6502, timing, asm tables/ABI, util, POSIX os layer).
  The BBC machine around the core (video, sound, disc, tape,
  VIA, teletext, UI) is NOT vendored — Bux machines are their
  own environment; only the CPU is beebjit's.
- What Bux changed: nothing in the vendored files. Bux's own
  shim lives one level up (csrc/bux6502.c) and drives the core
  through its public seams (cpu_driver, state_6502, timing,
  memory_access), the same pattern as beebjit's own bbc.c.
