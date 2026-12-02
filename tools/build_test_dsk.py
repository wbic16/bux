#!/usr/bin/env python3
"""Build tools/test-dsk/test-dos.dsk: a synthetic
real-format disk image (143,360 raw bytes, DOS order)
whose sector 0 is monitor/guestboot.asm assembled and
whose sector 1 carries a 20-byte payload line. This is
the DOS-mechanism fixture: our own code, in the real
format, driving the emulated hardware the standard
way. It is not Apple's software.

Usage: build_test_dsk.py — run from the bux repo root.

Copyright (c) 2026 Phext, Inc. MIT license.
"""

import subprocess
import sys

DSK_BYTES = 143_360
PAYLOAD = b"SECTOR ONE VIA RWTS!"

subprocess.run(
    [sys.executable, "tools/build_monitor.py", "monitor/guestboot.asm", "/tmp/guestboot.bin"],
    check=True,
)
guest = open("/tmp/guestboot.bin", "rb").read()
if len(guest) > 256:
    sys.exit(f"guest boot sector overflow: {len(guest)} bytes > 256")
img = bytearray(DSK_BYTES)
img[0 : len(guest)] = guest
img[256 : 256 + len(PAYLOAD)] = PAYLOAD
with open("tools/test-dsk/test-dos.dsk", "wb") as f:
    f.write(img)
print(f"tools/test-dsk/test-dos.dsk: {DSK_BYTES} bytes, guest sector {len(guest)} bytes")
