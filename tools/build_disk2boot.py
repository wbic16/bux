#!/usr/bin/env python3
"""Build assets/disk2boot.bin: the Bux Disk II card
firmware (monitor/disk2boot.asm), assembled by the
project's own two-pass assembler, padded to the
512-byte card ROM.

Usage: build_disk2boot.py — run from the bux repo root.

Copyright (c) 2026 Phext, Inc. MIT license.
"""

import subprocess
import sys

subprocess.run(
    [sys.executable, "tools/build_monitor.py", "monitor/disk2boot.asm", "/tmp/disk2boot.bin"],
    check=True,
)
rom = open("/tmp/disk2boot.bin", "rb").read()
if len(rom) > 512:
    sys.exit(f"card ROM overflow: {len(rom)} bytes > 512")
with open("assets/disk2boot.bin", "wb") as f:
    f.write(rom + bytes(512 - len(rom)))
print(f"assets/disk2boot.bin: 512 bytes (firmware {len(rom)})")
