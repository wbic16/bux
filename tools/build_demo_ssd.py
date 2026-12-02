#!/usr/bin/env python3
"""Build assets/demo-ssd.img: the Bux demo SSD image.

Sector 0 is monitor/ssdboot.asm assembled by the
project's own two-pass assembler; sector 1 carries one
line of text the boot sector reads through the SSD
registers; the rest of the image is zeros. The file is
1.2 MB (the demo floppy's size, for symmetry); the SSD
itself holds 10 MB and insert_ssd zero-pads on load.
Deterministic.

Usage: build_demo_ssd.py
Run from the bux repo root.

Copyright (c) 2026 Phext, Inc. MIT license.
"""

import subprocess
import sys

SECTOR = 512
IMG_BYTES = 1_228_800
LINE1 = b"SECTOR 1 READ VIA SSD REGISTERS"

subprocess.run(
    [sys.executable, "tools/build_monitor.py", "monitor/ssdboot.asm", "/tmp/bux-ssdboot.bin"],
    check=True,
)
boot = open("/tmp/bux-ssdboot.bin", "rb").read()
if len(boot) > SECTOR:
    sys.exit(f"boot sector overflow: {len(boot)} bytes > {SECTOR}")
img = bytearray(IMG_BYTES)
img[0 : len(boot)] = boot
img[SECTOR : SECTOR + len(LINE1)] = LINE1
with open("assets/demo-ssd.img", "wb") as f:
    f.write(img)
print(f"assets/demo-ssd.img: {IMG_BYTES} bytes, boot sector {len(boot)} bytes")
