//! Delta Scroll — the compressor: distinct-state dedup
//! and delta encoding over neverlost's journal and
//! snapshot streams.
//!
//! Two encodings live here:
//!
//! 1. The journal codec. A journal event is 22 bytes in
//!    its plain wire form (index, cycle, addr, old, new —
//!    the address widened to u32 in S1981, when a
//!    machine's recorded state grew past 64 KB).
//!    Encoded, the index and cycle travel as varint
//!    deltas from the previous event (both are monotonic;
//!    a slice's events share one stamp, so the deltas are
//!    usually 0 or 1), followed by the address as a
//!    varint and the old/new pair verbatim — the
//!    self-verifying `old` is kept; the saving comes
//!    from the stamps, not from dropping the
//!    cross-check. Typical: ~8 bytes per event against
//!    the 22-byte plain form, lossless.
//!
//! 2. The snapshot log. The benchmark found CPU
//!    snapshots are the storage whale (20 B/slice =
//!    18.4 MB of a 19.4 MB idle machine-hour). The log
//!    stores a snapshot as a 12-byte payload — the
//!    20-byte snapshot minus its cycle counter, which
//!    the fork's slice_cycles already records and the
//!    reader reinserts (as slice_cycles + the fork's
//!    constant CPU-cycle offset — the reset cost; the
//!    two counters advance in lockstep after install) —
//!    delta-encoded against the
//!    previous slice under a 12-bit change mask, with a
//!    full payload frame every 64 slices so any index
//!    decodes in at most 63 steps. A machine polling at
//!    a prompt changes only its program counter between
//!    slices: ~4 bytes/slice, a ~5x reduction.
//!
//! Copyright (c) 2026 Phext, Inc. MIT license.

use crate::neverlost::Event;

// ------------------------------------------------------------------
// varints (unsigned LEB128)

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn get_varint(bytes: &[u8], cur: &mut usize) -> u64 {
    let mut v: u64 = 0;
    let mut shift = 0;
    loop {
        let b = bytes[*cur];
        *cur += 1;
        v |= ((b & 0x7F) as u64) << shift;
        if b & 0x80 == 0 {
            return v;
        }
        shift += 7;
    }
}

// ------------------------------------------------------------------
// the journal codec

/// Encode a journal into its Delta Scroll form.
pub fn encode_journal(events: &[Event]) -> Vec<u8> {
    let mut out = Vec::with_capacity(events.len() * 7);
    let (mut pi, mut pc) = (0u64, 0u64);
    for e in events {
        put_varint(&mut out, e.index - pi);
        put_varint(&mut out, e.cycle - pc);
        put_varint(&mut out, e.addr as u64);
        out.push(e.old);
        out.push(e.new);
        pi = e.index;
        pc = e.cycle;
    }
    out
}

/// Decode a Delta Scroll journal back to events.
pub fn decode_journal(bytes: &[u8]) -> Vec<Event> {
    let mut out = Vec::new();
    let (mut pi, mut pc) = (0u64, 0u64);
    let mut cur = 0;
    while cur < bytes.len() {
        pi += get_varint(bytes, &mut cur);
        pc += get_varint(bytes, &mut cur);
        let addr = get_varint(bytes, &mut cur) as u32;
        let old = bytes[cur];
        let new = bytes[cur + 1];
        cur += 2;
        out.push(Event {
            index: pi,
            cycle: pc,
            addr,
            old,
            new,
        });
    }
    out
}

// ------------------------------------------------------------------
// the snapshot log

/// Payload bytes kept per snapshot: the 20-byte CPU
/// snapshot without bytes 7..15 (the cycle counter,
/// which the fork's slice_cycles already holds).
const PAYLOAD: usize = 12;

/// A full payload frame is stored every this many
/// slices, bounding decode distance.
const FRAME_EVERY: u64 = 64;

fn payload_of(snap: &[u8]) -> [u8; PAYLOAD] {
    let mut p = [0u8; PAYLOAD];
    p[..7].copy_from_slice(&snap[..7]);
    p[7..].copy_from_slice(&snap[15..20]);
    p
}

fn expand(payload: &[u8; PAYLOAD], cycle: u64) -> Vec<u8> {
    let mut v = Vec::with_capacity(20);
    v.extend_from_slice(&payload[..7]);
    v.extend_from_slice(&cycle.to_le_bytes());
    v.extend_from_slice(&payload[7..]);
    v
}

struct Segment {
    payload: [u8; PAYLOAD],
    deltas: Vec<u8>,
}

/// An append-only log of CPU snapshots, delta-encoded.
pub struct SnapshotLog {
    segments: Vec<Segment>,
    last: [u8; PAYLOAD],
    count: u64,
}

impl SnapshotLog {
    pub fn new(first: &[u8]) -> Self {
        let p = payload_of(first);
        SnapshotLog {
            segments: vec![Segment {
                payload: p,
                deltas: Vec::new(),
            }],
            last: p,
            count: 1,
        }
    }

    pub fn push(&mut self, snap: &[u8]) {
        let p = payload_of(snap);
        if self.count % FRAME_EVERY == 0 {
            self.segments.push(Segment {
                payload: p,
                deltas: Vec::new(),
            });
        } else {
            let mut mask: u16 = 0;
            let mut body = Vec::new();
            for i in 0..PAYLOAD {
                if p[i] != self.last[i] {
                    mask |= 1 << i;
                    body.push(p[i]);
                }
            }
            let seg = self.segments.last_mut().unwrap();
            seg.deltas.extend_from_slice(&mask.to_le_bytes());
            seg.deltas.extend_from_slice(&body);
        }
        self.last = p;
        self.count += 1;
    }

    /// Reconstruct the snapshot at `index`, reinserting
    /// `cycle` (from the fork's slice_cycles) as bytes
    /// 7..15.
    pub fn get(&self, index: u64, cycle: u64) -> Vec<u8> {
        let seg = &self.segments[(index / FRAME_EVERY) as usize];
        let mut cur = seg.payload;
        let mut cursor = 0usize;
        for _ in 0..(index % FRAME_EVERY) {
            let mask = u16::from_le_bytes([seg.deltas[cursor], seg.deltas[cursor + 1]]);
            cursor += 2;
            for i in 0..PAYLOAD {
                if mask >> i & 1 == 1 {
                    cur[i] = seg.deltas[cursor];
                    cursor += 1;
                }
            }
        }
        expand(&cur, cycle)
    }

    /// Total stored bytes (payloads + delta streams).
    pub fn bytes(&self) -> usize {
        self.segments.iter().map(|s| PAYLOAD + s.deltas.len()).sum()
    }

    pub fn count(&self) -> u64 {
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(index: u64, cycle: u64, addr: u32, old: u8, new: u8) -> Event {
        Event {
            index,
            cycle,
            addr,
            old,
            new,
        }
    }

    #[test]
    fn journal_codec_roundtrips() {
        let events = vec![
            ev(1, 1024, 0x0200, 0, 255),
            ev(1, 1024, 0x0201, 0, 255),
            ev(2, 2055, 0xD400, 0, b'H'),
            ev(64, 65536, 0x0010, 0x7F, 0x80),
            ev(65, 66560, 0x0011, 0x80, 0x00),
        ];
        let enc = encode_journal(&events);
        assert_eq!(decode_journal(&enc), events);
        assert!(
            enc.len() < events.len() * 22,
            "encoded {} vs plain {}",
            enc.len(),
            events.len() * 22
        );
    }

    #[test]
    fn snapshot_log_roundtrips_and_shrinks() {
        // A poll-loop-like stream: pc cycles through a
        // small range, registers mostly still, flags
        // still — 200 slices.
        let mut log = SnapshotLog::new(&snap(0x1000, 0));
        for i in 1..200u64 {
            let pc = (0x1000 + (i % 4) * 2) as u16;
            log.push(&snap(pc, i * 1024));
        }
        for i in 0..200u64 {
            let pc = (0x1000 + (i % 4) * 2) as u16;
            assert_eq!(log.get(i, i * 1024), snap(pc, i * 1024), "slice {i}");
        }
        assert_eq!(log.count(), 200);
        assert!(
            log.bytes() < 200 * 6,
            "stable stream should average under 6 B/slice, got {}",
            log.bytes()
        );
    }

    fn snap(pc: u16, cycles: u64) -> Vec<u8> {
        let mut v = vec![0x41, 0x00, 0x00, 0xFF, 0x24];
        v.extend_from_slice(&pc.to_le_bytes());
        v.extend_from_slice(&cycles.to_le_bytes());
        v.extend_from_slice(&[0, 0, 0, 0, 0]);
        v
    }
}
