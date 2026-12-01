//! The Aperture Shift link: network I/O at 128 bytes/sec
//! from 1977 (replay adjustment #1). At the founding clock
//! of 262,144 Hz, 128 B/s is exactly one byte per 2,048
//! cycles — the link is slow on purpose, and the rate is
//! modeled in machine cycles on both directions.
//!
//! Interface (memory-mapped, beside the keyboard and SSD
//! registers in the monitor's map):
//!   $DFFC  NET_RX — receive register, keyboard-style: the
//!          host deposits the next arrived byte here with
//!          bit 7 set, at most one per 2,048 cycles;
//!          software reads it and stores 0 to clear.
//!   $DFFD  NET_TX_DATA — the byte to send (plain RAM).
//!   $DFFE  NET_TX_CTRL — store 1 to send the byte in
//!          NET_TX_DATA; the host takes it into the link
//!          queue and clears this to 0. Queued bytes cross
//!          the link one per 2,048 cycles.
//!
//! The far end of the wire is the host: `net_input` is a
//! byte arriving from the world, `take_output` collects a
//! byte that has fully crossed. The lab layer wires
//! machines to each other (or to the exocortical link) by
//! moving bytes between one machine's output and another's
//! input — the device itself is just the pipe and its rate.
//!
//! Copyright (c) 2026 Phext, Inc. MIT license.

/// Register addresses in the machine's RAM map.
pub const NET_RX_ADDR: usize = 0xDFFC;
pub const NET_TX_DATA: usize = 0xDFFD;
pub const NET_TX_CTRL: usize = 0xDFFE;

/// The link rate: 262,144 cycles/sec ÷ 128 bytes/sec.
/// Aperture link rate, bytes per second — 150 B/s from
/// S1982 (128 B/s from the founding through S1981;
/// MODELS.md).
pub const NET_BYTES_PER_SEC: u64 = 150;

/// Cycles until the next byte may cross, with the
/// fractional remainder carried in `rem`, so the rate
/// is exact at any clock. At the S1982 clock:
/// 1,000,000 / 150 = 6,666.67 — spacings run
/// 6,666, 6,667, 6,667, 6,666, ...
pub fn net_spacing(rem: &mut u64) -> u64 {
    let base = crate::CPU_HZ / NET_BYTES_PER_SEC;
    *rem += crate::CPU_HZ % NET_BYTES_PER_SEC;
    if *rem >= NET_BYTES_PER_SEC {
        *rem -= NET_BYTES_PER_SEC;
        base + 1
    } else {
        base
    }
}
