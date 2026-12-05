//! The Disk II line: the hardware a real Apple II disk
//! image expects — a 5.25" drive behind the slot-6
//! controller, speaking raw GCR nibbles. Built clean-room
//! from the published format documentation (the 6-and-2
//! GCR encoding, address/data field structure, and sector
//! skew as documented in Beneath Apple DOS and the
//! WOZ-era literature). No Apple firmware is involved:
//! the card's boot ROM is ours (monitor/disk2boot.asm).
//!
//! The image format: a .dsk/.do file is 143,360 bytes —
//! 35 tracks x 16 sectors x 256 bytes, sectors stored in
//! DOS logical order. The emulator turns each track into
//! a nibble stream (self-sync bytes, address fields with
//! the odd/even encoding, data fields with the XOR chain)
//! and the guest reads that stream through $C0EC exactly
//! as it would on hardware: one byte every 32 cycles at
//! the S1982 clock (300 RPM, 4 us bit cells, 8 bits per
//! byte — the period is CPU_HZ / 31,250 generally).
//!
//! Device surface (slot 6, $C0E0-$C0EF), all switches
//! access-triggered and observed through the CPU's I/O
//! tap (see cpu6502::Cpu::set_io_tap):
//!   $C0E0-$C0E7  stepper phases (even = off, odd = on)
//!   $C0E8/$C0E9  motor off / on
//!   $C0EA/$C0EB  drive 1 / drive 2 select (drive 1 only)
//!   $C0EC        read data register (host-latched stream)
//!   $C0ED-$C0EF  Q6/Q7 mode switches (writes unsupported
//!                in v1: the drive is read-only)
//!
//! Copyright (c) 2026 Phext, Inc. MIT license.

/// Bytes in a 35-track, 16-sector .dsk image.
pub const DSK_BYTES: usize = 143_360;
/// Tracks per disk.
pub const TRACKS: usize = 35;
/// Sectors per track.
pub const SECTORS: usize = 16;
/// Nibbles in one track's stream (gaps included).
pub const TRACK_NIBBLES: usize = 6_650;

/// DOS 3.3 skew: physical slot -> logical sector.
pub const DOS_SKEW: [usize; 16] = [0, 7, 14, 6, 13, 5, 12, 4, 11, 3, 10, 2, 9, 1, 8, 15];

/// The 6-and-2 GCR write table: 6-bit value -> nibble.
pub const GCR_ENC: [u8; 64] = [
    0x96, 0x97, 0x9A, 0x9B, 0x9D, 0x9E, 0x9F, 0xA6, 0xA7, 0xAB, 0xAC, 0xAD, 0xAE, 0xAF, 0xB2, 0xB3,
    0xB4, 0xB5, 0xB6, 0xB7, 0xB9, 0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xCB, 0xCD, 0xCE, 0xCF, 0xD3,
    0xD6, 0xD7, 0xD9, 0xDA, 0xDB, 0xDC, 0xDD, 0xDE, 0xDF, 0xE5, 0xE6, 0xE7, 0xE9, 0xEA, 0xEB, 0xEC,
    0xED, 0xEE, 0xEF, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF9, 0xFA, 0xFB, 0xFC, 0xFD, 0xFE, 0xFF,
];

/// Decode one nibble to its 6-bit value (None if invalid).
pub fn gcr_dec(n: u8) -> Option<u8> {
    GCR_ENC.iter().position(|&b| b == n).map(|i| i as u8)
}

fn enc_pair(out: &mut Vec<u8>, v: u8) {
    out.push(((v >> 1) & 0x55) | 0xAA);
    out.push((v & 0x55) | 0xAA);
}

fn swap2(v: u8) -> u8 {
    ((v & 1) << 1) | ((v >> 1) & 1)
}

/// The 342 payload values for one sector: 86 aux values
/// carrying the (bit-swapped) low two bits of every byte,
/// then the 256 high-six-bit values.
fn payload_values(data: &[u8; 256]) -> [u8; 342] {
    let mut u = [0u8; 342];
    for j in 0..86 {
        let mut a = 0u8;
        for k in 0..3 {
            let i = j + k * 86;
            if i < 256 {
                a |= swap2(data[i] & 3) << (2 * k);
            }
        }
        u[j] = a;
    }
    for i in 0..256 {
        u[86 + i] = data[i] >> 2;
    }
    u
}

/// Encode one sector's data field payload (342 nibbles,
/// XOR-chained) plus its checksum nibble.
fn encode_data(data: &[u8; 256], out: &mut Vec<u8>) {
    let u = payload_values(data);
    let mut prev = 0u8;
    for &v in u.iter() {
        out.push(GCR_ENC[(v ^ prev) as usize]);
        prev = v;
    }
    out.push(GCR_ENC[prev as usize]);
}

/// Decode a data field (342 nibbles + checksum nibble)
/// back to 256 bytes. None on any format error.
pub fn decode_data(field: &[u8]) -> Option<[u8; 256]> {
    if field.len() != 343 {
        return None;
    }
    let mut u = [0u8; 342];
    let mut prev = 0u8;
    for i in 0..342 {
        let w = gcr_dec(field[i])?;
        u[i] = w ^ prev;
        prev = u[i];
    }
    if gcr_dec(field[342])? != prev {
        return None;
    }
    let mut data = [0u8; 256];
    for i in 0..256 {
        let j = i % 86;
        let k = i / 86;
        let low = swap2((u[j] >> (2 * k)) & 3);
        data[i] = (u[86 + i] << 2) | low;
    }
    Some(data)
}

/// Build one track's full nibble stream from the image.
fn build_track(image: &[u8], track: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(TRACK_NIBBLES);
    for slot in 0..SECTORS {
        let logical = DOS_SKEW[slot];
        let base = (track * SECTORS + logical) * 256;
        let mut sector = [0u8; 256];
        sector.copy_from_slice(&image[base..base + 256]);
        // Gap 1: self-sync bytes.
        out.extend(std::iter::repeat(0xFF).take(12));
        // Address field.
        out.extend_from_slice(&[0xD5, 0xAA, 0x96]);
        enc_pair(&mut out, 254); // volume
        enc_pair(&mut out, track as u8);
        enc_pair(&mut out, logical as u8);
        enc_pair(&mut out, 254 ^ track as u8 ^ logical as u8);
        out.extend_from_slice(&[0xDE, 0xAA, 0xEB]);
        // Gap 2.
        out.extend(std::iter::repeat(0xFF).take(6));
        // Data field.
        out.extend_from_slice(&[0xD5, 0xAA, 0xAD]);
        encode_data(&sector, &mut out);
        out.extend_from_slice(&[0xDE, 0xAA, 0xEB]);
        // Gap 3.
        out.extend(std::iter::repeat(0xFF).take(20));
    }
    while out.len() < TRACK_NIBBLES {
        out.push(0xFF);
    }
    out.truncate(TRACK_NIBBLES);
    out
}

/// The drive: an inserted image, its per-track nibble
/// streams, the head position, and the motor state.
pub struct Disk2 {
    /// Per-track nibble streams (built at insert).
    pub tracks: Vec<Vec<u8>>,
    /// Head position in half-tracks (0..70).
    pub half_track: i32,
    /// Stepper coil states.
    pub phases: [bool; 4],
    /// Motor switch state.
    pub motor_on: bool,
    /// Cycle at which the current stream position began,
    /// and the stream index at that cycle — together they
    /// make the read latch a pure function of the clock.
    pub base_cycle: u64,
    pub base_index: u64,
    /// Absolute stream index of the last byte the guest
    /// actually consumed (read at $C0EC while ready). The
    /// stream holds at the first unconsumed byte once it
    /// is ready — a buffered data register: a guest
    /// slower than the drive's byte rate sees the byte
    /// wait instead of streaming past unread. At the
    /// native 1 MHz pacing, RWTS-style code consumes
    /// inside every byte's window and the hold never
    /// engages.
    pub consumed: i64,
}

impl Disk2 {
    pub fn new() -> Self {
        Disk2 {
            tracks: Vec::new(),
            half_track: 0,
            phases: [false; 4],
            motor_on: false,
            base_cycle: 0,
            base_index: 0,
            consumed: -1,
        }
    }

    /// Insert a .dsk image (exactly 143,360 bytes).
    /// Builds every track's nibble stream. The head
    /// starts at track 0; the motor starts off.
    pub fn insert(&mut self, image: &[u8]) -> bool {
        if image.len() != DSK_BYTES {
            return false;
        }
        self.tracks = (0..TRACKS).map(|t| build_track(image, t)).collect();
        self.half_track = 0;
        self.phases = [false; 4];
        self.motor_on = false;
        self.base_cycle = 0;
        self.base_index = 0;
        self.consumed = -1;
        true
    }

    pub fn inserted(&self) -> bool {
        !self.tracks.is_empty()
    }

    /// Cycles per stream byte at the current CPU clock.
    pub fn byte_period() -> u64 {
        (crate::CPU_HZ / 31_250).max(1)
    }

    /// The first cycle at which absolute stream byte
    /// `k` reads ready (bit 7 set): the last 8 cycles
    /// of its window, or its whole window when the
    /// period is shorter than 8 cycles.
    fn ready_cycle(&self, k: u64) -> u64 {
        let p = Self::byte_period();
        self.base_cycle + (k - self.base_index + 1) * p - p.min(8)
    }

    /// The absolute stream index live at `cycle`,
    /// before wrapping into the track. Buffered: the
    /// index never advances past the first unconsumed
    /// byte once that byte is ready.
    fn abs_index_at(&self, cycle: u64) -> u64 {
        if !self.motor_on || self.tracks.is_empty() {
            return self.base_index;
        }
        let raw = self.base_index
            + cycle.saturating_sub(self.base_cycle) / Self::byte_period();
        let next = (self.consumed + 1).max(self.base_index as i64) as u64;
        if raw > next && cycle >= self.ready_cycle(next) {
            next
        } else {
            raw
        }
    }

    /// The stream index live at `cycle`.
    pub fn index_at(&self, cycle: u64) -> usize {
        (self.abs_index_at(cycle) % TRACK_NIBBLES as u64) as usize
    }

    /// The byte the read register presents at `cycle`.
    /// Ready semantics, as on the hardware's data
    /// separator: a stream byte reads with bit 7 set
    /// only in the last 8 cycles of its period; before
    /// that it reads with bit 7 clear. A BPL poll loop
    /// therefore consumes exactly one byte per read —
    /// the contract RWTS-style code is written against.
    pub fn byte_at(&self, cycle: u64) -> u8 {
        if !self.motor_on || self.tracks.is_empty() {
            return 0;
        }
        let track = (self.half_track.clamp(0, 70) / 2) as usize;
        let k = self.abs_index_at(cycle);
        let byte = self.tracks[track][(k % TRACK_NIBBLES as u64) as usize];
        let next = (self.consumed + 1).max(self.base_index as i64) as u64;
        if k == next && cycle >= self.ready_cycle(k) {
            // Held in the data register, ready, until
            // the guest consumes it.
            return byte;
        }
        let elapsed = cycle.saturating_sub(self.base_cycle);
        let phase = elapsed % Self::byte_period();
        if phase + 8 >= Self::byte_period() {
            byte
        } else {
            byte & 0x7F
        }
    }

    /// Apply one I/O tap event (an access to $C0E0-$C0EF)
    /// at the given cycle. Track changes re-base the
    /// stream on the new track, preserving phase.
    pub fn io(&mut self, addr: u16, write: bool, cycle: u64) {
        let off = (addr & 0x0F) as usize;
        match off {
            0x0..=0x7 => {
                let phase = off / 2;
                let on = off % 2 == 1;
                if on && !self.phases[phase] {
                    let p = (self.half_track.rem_euclid(4)) as usize;
                    if phase == (p + 1) % 4 {
                        self.step(1, cycle);
                    } else if phase == (p + 3) % 4 {
                        self.step(-1, cycle);
                    }
                }
                self.phases[phase] = on;
            }
            0x8 => self.set_motor(false, cycle),
            0x9 => self.set_motor(true, cycle),
            0xC => {
                // A read of the data register that
                // observes a ready byte consumes it;
                // the stream may then advance past it.
                if !write && self.byte_at(cycle) & 0x80 != 0 {
                    self.consumed = self.abs_index_at(cycle) as i64;
                }
            }
            _ => {}
        }
    }

    fn step(&mut self, dir: i32, cycle: u64) {
        let idx = self.index_at(cycle) as u64;
        self.half_track = (self.half_track + dir).clamp(0, 70);
        self.base_cycle = cycle;
        self.base_index = idx;
        self.consumed = idx as i64 - 1;
    }

    fn set_motor(&mut self, on: bool, cycle: u64) {
        if on == self.motor_on {
            return;
        }
        if on {
            self.base_cycle = cycle;
            // base_index unchanged: the platter resumes
            // from where the stream left off.
            self.consumed = self.base_index as i64 - 1;
        } else {
            self.base_index = self.index_at(cycle) as u64;
            self.consumed = self.base_index as i64 - 1;
        }
        self.motor_on = on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_reader_never_loses_a_byte() {
        // A guest that polls the data register rarely
        // still receives every byte in order: the
        // stream holds each ready byte until it is
        // consumed. Without the hold, a reader slower
        // than the byte rate loses bytes irrecoverably.
        let mut d = Disk2::new();
        assert!(d.insert(&vec![0u8; DSK_BYTES]));
        d.io(0xC0E9, true, 0); // motor on
        let p = Disk2::byte_period();
        // Byte 0 becomes ready late in its window.
        let t0 = 10 * p;
        assert_eq!(d.index_at(t0), 0);
        assert_eq!(d.byte_at(t0) & 0x80, 0x80);
        // Long past many windows, byte 0 is still the
        // live byte — held, not streamed past.
        let t1 = 10_000 * p;
        assert_eq!(d.index_at(t1), 0);
        assert_eq!(d.byte_at(t1), d.byte_at(t0));
        // A poll that finds no ready byte consumes
        // nothing (covered implicitly: every poll
        // before readiness above was not a read), and
        // a ready read consumes exactly that byte.
        d.io(0xC0EC, false, t1);
        assert_eq!(d.index_at(t1), 1);
        assert_eq!(d.byte_at(t1) & 0x80, 0x80);
        d.io(0xC0EC, false, t1);
        assert_eq!(d.index_at(t1), 2);
        // Writes to the register are not consumption.
        d.io(0xC0EC, true, t1);
        assert_eq!(d.index_at(t1), 2);
    }

    #[test]
    fn data_field_roundtrips() {
        let mut data = [0u8; 256];
        for i in 0..256 {
            data[i] = (i as u8).wrapping_mul(37).wrapping_add(11);
        }
        let mut field = Vec::new();
        encode_data(&data, &mut field);
        assert_eq!(field.len(), 343);
        assert_eq!(decode_data(&field), Some(data));
        // And the degenerate cases.
        for fill in [0x00u8, 0xFF, 0xA5] {
            let d = [fill; 256];
            let mut f = Vec::new();
            encode_data(&d, &mut f);
            assert_eq!(decode_data(&f), Some(d));
        }
    }

    #[test]
    fn zero_sector_field_is_all_first_nibble() {
        // All-zero data: every payload value is 0, the XOR
        // chain stays 0, so every nibble is GCR_ENC[0].
        let mut f = Vec::new();
        encode_data(&[0u8; 256], &mut f);
        assert!(f.iter().all(|&n| n == 0x96));
    }

    #[test]
    fn track_stream_carries_every_sector() {
        let mut image = vec![0u8; DSK_BYTES];
        // Mark logical sector 5 of track 2 with a pattern.
        let base = (2 * SECTORS + 5) * 256;
        for i in 0..256 {
            image[base + i] = 0xC3;
        }
        let stream = build_track(&image, 2);
        assert_eq!(stream.len(), TRACK_NIBBLES);
        // Find the address field for sector 5 and decode
        // the data field that follows it.
        let mut found = false;
        let mut i = 0;
        while i + 360 < stream.len() {
            if stream[i] == 0xD5 && stream[i + 1] == 0xAA && stream[i + 2] == 0x96 {
                let dec = |a: u8, b: u8| ((a & 0x55) << 1) | (b & 0x55);
                let trk = dec(stream[i + 5], stream[i + 6]);
                let sec = dec(stream[i + 7], stream[i + 8]);
                if trk == 2 && sec == 5 {
                    // Skip epilogue + gap to the data prologue.
                    let mut j = i + 14;
                    while !(stream[j] == 0xD5 && stream[j + 1] == 0xAA && stream[j + 2] == 0xAD) {
                        j += 1;
                    }
                    let data = decode_data(&stream[j + 3..j + 3 + 343]).expect("data field");
                    assert!(data.iter().all(|&b| b == 0xC3));
                    found = true;
                    break;
                }
            }
            i += 1;
        }
        assert!(found, "sector 5 of track 2 present in the stream");
    }
}

/// The card firmware: our clean-room 512-byte boot ROM
/// (monitor/disk2boot.asm), presented at $C600.
pub const DISK2_BOOT_IMAGE: &[u8] = include_bytes!("../assets/disk2boot.bin");

#[cfg(test)]
mod compat_tests {
    use super::*;
    use crate::machine::Machine;

    fn text_row(m: &Machine, row: usize) -> String {
        let base = 0x0400 + (row & 7) * 128 + (row >> 3) * 40;
        (0..40).map(|i| (m.ram()[base + i] & 0x7F) as char).collect()
    }

    #[test]
    fn real_image_boots_and_reads_sector_one() {
        let img = include_bytes!("../tools/test-dsk/test-dos.dsk");
        let mut m = Machine::new(0);
        assert!(m.boot_real(img));
        m.run_cycles(4_000_000);
        let row0 = text_row(&m, 0);
        assert!(
            row0.starts_with("BUX DISK II BOOT OK"),
            "text row 0: {row0:?}"
        );
        let row2 = text_row(&m, 2);
        assert!(
            row2.starts_with("SECTOR ONE VIA RWTS!"),
            "text row 2: {row2:?}"
        );
    }

    #[test]
    fn stepper_walks_and_recalibrates() {
        let img = include_bytes!("../tools/test-dsk/test-dos.dsk");
        let mut d = Disk2::new();
        assert!(d.insert(img));
        // Step in two half-tracks: coil 1 on, coil 2 on.
        d.io(0xC0E3, true, 0);
        assert_eq!(d.half_track, 1);
        d.io(0xC0E5, true, 0);
        assert_eq!(d.half_track, 2);
        // The firmware's recal: descending sweeps of
        // $C0E7..$C0E0 home the head to track 0.
        for _ in 0..24 {
            for a in (0xC0E0..=0xC0E7).rev() {
                d.io(a, true, 0);
            }
        }
        assert_eq!(d.half_track, 0);
    }
}
