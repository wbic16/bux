#!/bin/bash
# Build the bux box server (src/bin/boxserver.rs) in its
# two lab variants, following the same patched-copy
# pattern as the time-computer model builds
# (tools/build_models.py): the 6502 core is
# byte-identical; the variant lives in the consts.
#
#   boxserver-upgraded  the tree's own configuration
#                       (S1982: 8 machines @ 1 MHz)
#   boxserver-quad      the S1979 quad (4 machines
#                       @ 500 KHz, 8 MB SSD, 128 B/s net)
#
# Outputs land in boxdist/ (not committed).
#
# Copyright (c) 2026 Phext, Inc. MIT license.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
mkdir -p boxdist

cargo build --release --bin boxserver
cp target/release/boxserver boxdist/boxserver-upgraded
echo "built boxdist/boxserver-upgraded (8 machines, 1000000 Hz)"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/quad"
cp -r src monitor assets tools Cargo.toml Cargo.lock "$WORK/quad/"
cd "$WORK/quad"
python3 - <<'PYEOF'
import pathlib

def patch(path, pairs):
    s = pathlib.Path(path).read_text()
    for old, new in pairs:
        if old == new:
            continue
        assert s.count(old) == 1, f"anchor {old[:50]!r} x{s.count(old)} in {path}"
        s = s.replace(old, new)
    pathlib.Path(path).write_text(s)

patch("src/lib.rs", [
    ("pub const MACHINES: usize = 8;", "pub const MACHINES: usize = 4;"),
    ("pub const CPU_HZ: u64 = 1_000_000;", "pub const CPU_HZ: u64 = 500_000;"),
])
patch("src/ssd.rs", [
    ("pub const SSD_BYTES: usize = 10_485_760;", "pub const SSD_BYTES: usize = 8_388_608;"),
    ("pub const SSD_BYTES_PER_SEC: u64 = 614_400;", "pub const SSD_BYTES_PER_SEC: u64 = 262_144;"),
])
patch("src/net.rs", [
    ("pub const NET_BYTES_PER_SEC: u64 = 150;", "pub const NET_BYTES_PER_SEC: u64 = 128;"),
])
patch("monitor/monitor.asm", [
    ('.text "64K RAM - 1000000 HZ\\r"', '.text "64K RAM - 500000 HZ\\r"'),
])
print("quad variant patched (S1979 configuration)")
PYEOF
python3 tools/build_monitor.py monitor/monitor.asm assets/monitor.bin
cargo build --release --bin boxserver
cp target/release/boxserver "$ROOT/boxdist/boxserver-quad"
echo "built boxdist/boxserver-quad (4 machines, 500000 Hz)"
