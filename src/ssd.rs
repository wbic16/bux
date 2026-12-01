//! The S1977 SSD: 8 MB of solid-state storage at 256 KB/s —
//! the founding timeline's decisive device (replay
//! adjustment #5: the SSD breakthrough at the beginning of
//! the PC industry, no HDD era). One SSD per machine,
//! sector-addressed, with the transfer rate modeled in
//! machine cycles: at the founding clock of 262,144 Hz,
//! 256 KB/s is exactly one byte per cycle, so a 512-byte
//! sector takes exactly 512 cycles to move.
//!
//! Interface (memory-mapped, in the monitor's map):
//!   $DFF8-$DFFA  sector byte address, 24-bit, 512-aligned
//!   $DFFB        command: 1 = read sector into the buffer,
//!                2 = write the buffer to the sector; the
//!                host clears it to 0 when the transfer
//!                completes — software polls for 0
//!   $DC00-$DDFF  the 512-byte sector buffer (plain RAM,
//!                carved from the monitor's free area)
//!
//! The host moves the bytes between `run_cycles` slices
//! (see Machine::ssd_sync), at most one byte per machine
//! cycle — the rate is a property of the device, not of
//! how the host chunks its calls.
//!
//! Copyright (c) 2026 Phext, Inc. MIT license.

/// Total capacity: 8 MiB, the founding drive.
pub const SSD_BYTES: usize = 8_388_608;

/// The drive's transfer rate, bytes per second:
/// 256 KiB/s from the founding breakthrough, held
/// across the S1979 clock product — the faster
/// clock spends more cycles per byte, it does
/// not make the drive faster.
pub const SSD_BYTES_PER_SEC: u64 = 262_144;

/// One sector, the transfer unit.
pub const SECTOR: usize = 512;

/// Register addresses in the machine's RAM map.
pub const SSD_ADDR_LO: usize = 0xDFF8;
pub const SSD_ADDR_MID: usize = 0xDFF9;
pub const SSD_ADDR_HI: usize = 0xDFFA;
pub const SSD_CMD_ADDR: usize = 0xDFFB;

/// Command values for SSD_CMD_ADDR.
pub const SSD_CMD_READ: u8 = 1;
pub const SSD_CMD_WRITE: u8 = 2;

/// The sector buffer: 512 bytes of ordinary RAM at $DC00.
pub const SSD_BUF: usize = 0xDC00;

/// The drive itself: a byte image, nothing more. It
/// persists across machine reboots (a disk is a disk).
pub struct Ssd {
    pub image: Vec<u8>,
}

impl Ssd {
    pub fn blank() -> Self {
        Ssd {
            image: vec![0; SSD_BYTES],
        }
    }
}

/// An in-flight sector transfer, advanced by the host
/// between execution slices at the device rate.
pub struct Xfer {
    /// Byte address in the image, 512-aligned.
    pub addr: usize,
    /// true = buffer -> image (write), false = read.
    pub write: bool,
    /// Bytes moved so far.
    pub moved: usize,
    /// Fractional byte credit: progress accrues at
    /// SSD_BYTES_PER_SEC against the machine clock and
    /// is spent one byte at a time, so the rate is
    /// exact at any clock.
    pub frac: u64,
}
