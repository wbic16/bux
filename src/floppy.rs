//! The floppy line: the founding 1.2 MB drive, present
//! since Bux v0.1 as an inserted image with no software
//! interface. The S1982 deliverable's Boot Disk path
//! gives it one, mirroring the SSD's proven shape: a
//! 512-byte sector buffer in RAM, a 24-bit byte address,
//! and a command register the host clears on completion.
//!
//! Interface (memory-mapped, in the monitor's map):
//!   $DFE0-$DFE2  sector byte address, 24-bit, 512-aligned
//!   $DFE3        command: 1 = read sector into the buffer,
//!                2 = write the buffer to the sector; the
//!                host clears it to 0 when the transfer
//!                completes — software polls for 0
//!   $D900-$DAFF  the 512-byte sector buffer (plain RAM,
//!                carved from the monitor's free area,
//!                like the SSD's buffer at $DC00)
//!
//! Transfer rate: 25,000 bytes/sec, modeled exactly at
//! any clock with the same fractional-credit accounting
//! as the SSD — a sector crosses in about 20 ms of
//! machine time, fast for a floppy, honest for the era
//! this timeline is building.
//!
//! Boot protocol (the Bux disk-boot standard): sector 0
//! is the boot sector. Booting a disk copies sector 0 to
//! $0800, points the reset vector at $0800, and resets —
//! the boot sector runs with the machine's boot ROM
//! still resident above it and pulls the rest of the
//! disk through the registers above.
//!
//! Copyright (c) 2026 Phext, Inc. MIT license.

/// Total capacity of one floppy image: 1.2 MB.
pub const FLOPPY_BYTES: usize = 1_228_800;

/// The drive's transfer rate, bytes per second.
pub const FLP_BYTES_PER_SEC: u64 = 25_000;

/// One sector, the transfer unit (shared with the SSD line).
pub const SECTOR: usize = 512;

/// Where the boot sector lands, and where the reset
/// vector points on a disk boot.
pub const BOOT_ADDR: usize = 0x0800;

/// Register addresses in the machine's RAM map.
pub const FLP_ADDR_LO: usize = 0xDFE0;
pub const FLP_ADDR_MID: usize = 0xDFE1;
pub const FLP_ADDR_HI: usize = 0xDFE2;
pub const FLP_CMD_ADDR: usize = 0xDFE3;

/// Command values for FLP_CMD_ADDR.
pub const FLP_CMD_READ: u8 = 1;
pub const FLP_CMD_WRITE: u8 = 2;

/// The sector buffer: 512 bytes of ordinary RAM at
/// $D900, inside the monitor map's free area
/// ($D880-$DFEF) and clear of the register row.
pub const FLP_BUF: usize = 0xD900;

/// An in-flight sector transfer, advanced by the host
/// between execution slices at the device rate.
pub struct FXfer {
    /// Byte address in the image, 512-aligned.
    pub addr: usize,
    /// true = buffer -> image (write), false = read.
    pub write: bool,
    /// Bytes moved so far.
    pub moved: usize,
    /// Fractional byte credit (see ssd::Xfer::frac).
    pub frac: u64,
}
