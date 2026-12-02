#!/usr/bin/env python3
"""Build assets/demo-disk.img: the Bux demo floppy.

Sector 0 is monitor/boot.asm assembled by the project's
own two-pass assembler; sector 1 carries one line of
text the boot sector reads through the floppy registers;
the rest of the 1.2 MB image is zeros. Deterministic.

Usage: build_demo_disk.py
Run from the bux repo root.

Copyright (c) 2026 Phext, Inc. MIT license.
"""

import subprocess
import sys

SECTOR = 512
FLOPPY_BYTES = 1_228_800
LINE1 = b"SECTOR 1 READ VIA FLOPPY REGISTERS"

subprocess.run(
    [sys.executable, "tools/build_monitor.py", "monitor/boot.asm", "/tmp/bux-boot.bin"],
    check=True,
)
boot = open("/tmp/bux-boot.bin", "rb").read()
if len(boot) > SECTOR:
    sys.exit(f"boot sector overflow: {len(boot)} bytes > {SECTOR}")
img = bytearray(FLOPPY_BYTES)
img[0 : len(boot)] = boot
img[SECTOR : SECTOR + len(LINE1)] = LINE1
with open("assets/demo-disk.img", "wb") as f:
    f.write(img)
print(f"assets/demo-disk.img: {FLOPPY_BYTES} bytes, boot sector {len(boot)} bytes")
