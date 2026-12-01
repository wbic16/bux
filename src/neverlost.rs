//! neverlost v0 — the Bux state store: every recorded
//! state of a machine, across all forks and time.
//!
//! The succession (phext 0x02) is a delta journal over
//! checkpoints: a fork begins at a genesis state, and each
//! step slice appends the net byte changes the slice made
//! (address, old value, new value — the same self-
//! verifying shape the state-stream spike replayed
//! byte-exact in Zed). The journal is exact at slice
//! boundaries; the slice (1,024 cycles) is the quantum of
//! recorded time. A CPU snapshot (20 bytes for the 6502)
//! is kept per slice, so any recorded index reconstructs
//! a matched RAM + CPU pair.
//!
//! Forks (phext 0x03): `fork_at` branches a new fork from
//! any recorded index of an existing one. States are
//! addressed (fork, index) throughout.
//!
//! Distinct states are stored once: checkpoints and fork
//! geneses are interned in a content-keyed store, and
//! interning compares bytes — a hash collision can waste
//! a lookup, never corrupt a state.
//!
//! Traversal is a jump, not a play: `load_into` restores
//! RAM, CPU state, and the cycle count into a machine,
//! which then executes identically to the original from
//! that index (proven by test, not asserted by analogy).
//!
//! The stream this produces is the delta stream of the
//! MODELS.md accounting: events are 20 bytes on the wire.
//! Measured on the hub (EE 1874, S1977 clock): one machine-second from
//! cold boot journals 97 events = 1,940 bytes = 0.01
//! B/cycle, and recording (execution included) takes
//! ~0.95 ms of wall per machine-second — the recorder
//! runs ~276x faster than the machine it watches. The
//! boot second is quiet in net terms because a delta
//! journal prices change, and this machine boots into
//! pre-zeroed memory (the framebuffer clear writes zeros
//! over zeros). The founding machine's 5 B/cycle figure
//! in MODELS.md remains the worst-case ceiling — a
//! workload storing changing values on every cycle —
//! not a typical load.
//!
//! Copyright (c) 2026 Phext, Inc. MIT license.

use std::collections::HashMap;
use std::rc::Rc;

use crate::delta::{encode_journal, SnapshotLog};
use crate::machine::Machine;

/// The quantum of recorded time: one journal slice.
pub const SLICE_CYCLES: u64 = 1_024;

/// Intern a full checkpoint every this many slices.
pub const CHECKPOINT_EVERY: u64 = 64;

/// Wire size of one journal event (index, cycle, addr,
/// old, new) in the stream accounting. The address is
/// u32 since S1981 widened a machine's state past
/// 64 KB (main + aux), so the plain form is 22 bytes.
pub const EVENT_WIRE_BYTES: usize = 22;

/// One recorded byte change: the net effect of one slice
/// on one address, stamped with the slice index and the
/// machine cycle at the slice's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub index: u64,
    pub cycle: u64,
    pub addr: u32,
    pub old: u8,
    pub new: u8,
}

/// A fork's identity: its position in the store's table.
pub type ForkId = usize;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Content-keyed store of full states (checkpoints and
/// geneses), each distinct byte string held once.
#[derive(Default)]
struct StateStore {
    by_hash: HashMap<u64, Vec<Rc<[u8]>>>,
}

impl StateStore {
    fn intern(&mut self, bytes: &[u8]) -> Rc<[u8]> {
        let slot = self.by_hash.entry(fnv1a(bytes)).or_default();
        for s in slot.iter() {
            if &**s == bytes {
                return s.clone();
            }
        }
        let rc: Rc<[u8]> = Rc::from(bytes);
        slot.push(rc.clone());
        rc
    }

    fn distinct(&self) -> usize {
        self.by_hash.values().map(|v| v.len()).sum()
    }

    fn bytes(&self) -> usize {
        self.by_hash
            .values()
            .flat_map(|v| v.iter())
            .map(|s| s.len())
            .sum()
    }
}

struct ForkRec {
    genesis: Rc<[u8]>,
    /// CPU snapshots per slice index (0 = genesis),
    /// held in Delta Scroll's delta-encoded log.
    cpus: SnapshotLog,
    /// Machine cycle per slice index (0 = genesis).
    slice_cycles: Vec<u64>,
    /// The CPU's own cycle counter minus the machine
    /// counter, captured at genesis. The two advance in
    /// lockstep after core install (the offset is the
    /// reset cost), so any slice's CPU counter is
    /// slice_cycles[i] + this. A core reinstall mid-fork
    /// would change it — a reboot begins a new fork.
    cpu_cycle_offset: i64,
    journal: Vec<Event>,
    /// (slice index, interned RAM) acceleration points.
    checkpoints: Vec<(u64, Rc<[u8]>)>,
    /// The last recorded RAM, for diffing the next slice.
    shadow: Vec<u8>,
    head_index: u64,
}

/// The store: all forks, all states, one machine's
/// recorded life (v0 records one machine per store
/// instance; the lab runs one store per machine).
pub struct Neverlost {
    store: StateStore,
    forks: Vec<ForkRec>,
}

impl Default for Neverlost {
    fn default() -> Self {
        Self::new()
    }
}

impl Neverlost {
    pub fn new() -> Self {
        Neverlost {
            store: StateStore::default(),
            forks: Vec::new(),
        }
    }

    /// Begin recording a machine: its current RAM and CPU
    /// state become the genesis (index 0) of a new fork.
    /// The machine should have its real core installed
    /// (a boot_monitor machine), so the CPU snapshots are
    /// meaningful.
    pub fn begin(&mut self, m: &Machine) -> ForkId {
        let genesis = self.store.intern(m.ram());
        let snap = m.cpu_snapshot();
        let cpu_cycles = if snap.len() == 20 {
            u64::from_le_bytes(snap[7..15].try_into().unwrap())
        } else {
            m.cycles()
        };
        self.forks.push(ForkRec {
            genesis,
            cpu_cycle_offset: cpu_cycles as i64 - m.cycles() as i64,
            cpus: SnapshotLog::new(&snap),
            slice_cycles: vec![m.cycles()],
            journal: Vec::new(),
            checkpoints: Vec::new(),
            shadow: m.ram().to_vec(),
            head_index: 0,
        });
        self.forks.len() - 1
    }

    /// Run the machine forward, journaling every slice's
    /// net byte changes onto the fork.
    pub fn step(&mut self, m: &mut Machine, f: ForkId, cycles: u64) {
        let mut remaining = cycles;
        while remaining > 0 {
            let slice = remaining.min(SLICE_CYCLES);
            m.run_cycles(slice);
            let mut checkpoint_due = false;
            {
                let fork = &mut self.forks[f];
                fork.head_index += 1;
                let idx = fork.head_index;
                let cyc = m.cycles();
                let dirty = m.take_dirty_pages();
                let ram = m.ram();
                for page in 0..fork.shadow.len() / 256 {
                    if dirty[page / 64] >> (page % 64) & 1 == 0 {
                        continue;
                    }
                    let start = page * 256;
                    if fork.shadow[start..start + 256] != ram[start..start + 256] {
                        for i in start..start + 256 {
                            if fork.shadow[i] != ram[i] {
                                fork.journal.push(Event {
                                    index: idx,
                                    cycle: cyc,
                                    addr: i as u32,
                                    old: fork.shadow[i],
                                    new: ram[i],
                                });
                                fork.shadow[i] = ram[i];
                            }
                        }
                    }
                }
                fork.cpus.push(&m.cpu_snapshot());
                fork.slice_cycles.push(cyc);
                checkpoint_due = idx % CHECKPOINT_EVERY == 0;
            }
            if checkpoint_due {
                let rc = self.store.intern(m.ram());
                let fork = &mut self.forks[f];
                fork.checkpoints.push((fork.head_index, rc));
            }
            remaining -= slice;
        }
    }

    /// Branch a new fork from a recorded index of an
    /// existing one (0x03). The branch's genesis is the
    /// reconstructed state there — interned, so a state
    /// the store already holds is not stored twice.
    pub fn fork_at(&mut self, f: ForkId, index: u64) -> ForkId {
        let (ram, cpu) = self.state_at(f, index);
        let base_cycle = self.forks[f].slice_cycles[index as usize];
        let offset = self.forks[f].cpu_cycle_offset;
        let genesis = self.store.intern(&ram);
        self.forks.push(ForkRec {
            genesis,
            cpu_cycle_offset: offset,
            cpus: SnapshotLog::new(&cpu),
            slice_cycles: vec![base_cycle],
            journal: Vec::new(),
            checkpoints: Vec::new(),
            shadow: ram,
            head_index: 0,
        });
        self.forks.len() - 1
    }

    /// Reconstruct the matched (RAM, CPU snapshot) pair at
    /// a recorded index: nearest checkpoint at or before
    /// it, then the journal forward.
    pub fn state_at(&self, f: ForkId, index: u64) -> (Vec<u8>, Vec<u8>) {
        let fork = &self.forks[f];
        assert!(index <= fork.head_index, "state_at beyond the head");
        let mut ram = fork.genesis.to_vec();
        let mut from = 0u64;
        for (ci, cram) in &fork.checkpoints {
            if *ci <= index && *ci >= from {
                ram = cram.to_vec();
                from = *ci;
            }
        }
        for e in &fork.journal {
            if e.index > from && e.index <= index {
                ram[e.addr as usize] = e.new;
            }
        }
        let cpu_cycle = (fork.slice_cycles[index as usize] as i64 + fork.cpu_cycle_offset) as u64;
        (ram, fork.cpus.get(index, cpu_cycle))
    }

    /// Audit a fork end to end (neverlost 1.0): replay
    /// its journal from genesis into a scratch state,
    /// checking every event's `old` against the replay
    /// as it goes, and confirm that each checkpoint
    /// index — and the head — matches the state the
    /// store holds. The journal alone must rebuild what
    /// the checkpoints claim.
    pub fn verify(&self, f: ForkId) -> bool {
        let fork = &self.forks[f];
        let mut scratch: Vec<u8> = fork.genesis.to_vec();
        let mut ev = 0usize;
        let mut targets: Vec<(u64, Option<&[u8]>)> = fork
            .checkpoints
            .iter()
            .map(|(i, s)| (*i, Some(&s[..])))
            .collect();
        targets.push((fork.head_index, None));
        for (index, state) in &targets {
            while ev < fork.journal.len() && fork.journal[ev].index <= *index {
                let e = &fork.journal[ev];
                if scratch[e.addr as usize] != e.old {
                    return false;
                }
                scratch[e.addr as usize] = e.new;
                ev += 1;
            }
            match state {
                Some(s) => {
                    if scratch.as_slice() != *s {
                        return false;
                    }
                }
                None => {
                    let (ram, _) = self.state_at(f, *index);
                    if scratch != ram {
                        return false;
                    }
                }
            }
        }
        ev == fork.journal.len()
    }

    /// The jump: restore a recorded index into a machine —
    /// RAM, CPU state, and cycle count — so it resumes
    /// execution from exactly there.
    pub fn load_into(&self, m: &mut Machine, f: ForkId, index: u64) {
        let (ram, cpu) = self.state_at(f, index);
        let cyc = self.forks[f].slice_cycles[index as usize];
        m.install_cpu6502();
        m.restore_state(&ram, &cpu, cyc);
    }

    /// The fork's current head slice index.
    pub fn head_index(&self, f: ForkId) -> u64 {
        self.forks[f].head_index
    }

    /// Journal size, in events and in wire bytes.
    pub fn journal_events(&self, f: ForkId) -> usize {
        self.forks[f].journal.len()
    }

    pub fn journal_bytes(&self, f: ForkId) -> usize {
        self.forks[f].journal.len() * EVENT_WIRE_BYTES
    }

    /// How many distinct full states the store holds.
    pub fn distinct_states(&self) -> usize {
        self.store.distinct()
    }

    /// Their total size in bytes (each is one machine's
    /// full recorded state — 128 KB since S1981: main
    /// RAM plus the aux store).
    pub fn stored_bytes(&self) -> usize {
        self.store.bytes()
    }

    /// Bytes the fork's CPU snapshots occupy in Delta
    /// Scroll's encoded log.
    pub fn snapshot_bytes(&self, f: ForkId) -> usize {
        self.forks[f].cpus.bytes()
    }

    /// The fork's journal in Delta Scroll's encoded form.
    pub fn journal_encoded(&self, f: ForkId) -> Vec<u8> {
        encode_journal(&self.forks[f].journal)
    }

    /// Its size in bytes (vs journal_bytes, the plain
    /// wire form).
    pub fn journal_encoded_bytes(&self, f: ForkId) -> usize {
        self.journal_encoded(f).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bux;

    // Record a booting monitor machine through a HELP
    // interaction: reconstruction must be byte-exact at
    // the head and at a mid index, and resuming from mid
    // in a fresh machine must execute identically to the
    // original — same RAM, same CPU, same journal.
    #[test]
    fn record_reconstruct_and_resume() {
        let mut bux = Bux::boot_monitor();
        let mut nl = Neverlost::new();
        let f = nl.begin(&bux.machines[0]);
        nl.step(&mut bux.machines[0], f, 200_000);
        for &b in b"HELP\r" {
            bux.machines[0].key_input(b);
        }
        nl.step(&mut bux.machines[0], f, 200_000);
        let mid = nl.head_index(f);
        let mid_ram = bux.machines[0].ram().to_vec();
        let mid_events = nl.journal_events(f);

        // Resume from mid in a fresh machine on its own fork.
        let mut m2 = Machine::new(9);
        nl.load_into(&mut m2, f, mid);
        assert_eq!(m2.ram(), &mid_ram[..], "the jump lands byte-exact");
        let g = nl.begin(&m2);

        // Identical inputs to both from here.
        for &b in b"0600\r" {
            bux.machines[0].key_input(b);
            m2.key_input(b);
        }
        nl.step(&mut bux.machines[0], f, 100_000);
        nl.step(&mut m2, g, 100_000);

        assert_eq!(m2.ram(), bux.machines[0].ram(), "resumed execution matches");
        assert_eq!(m2.cpu_snapshot(), bux.machines[0].cpu_snapshot());
        let seg: Vec<(u32, u8, u8)> = nl.forks[f].journal[mid_events..]
            .iter()
            .map(|e| (e.addr, e.old, e.new))
            .collect();
        let gseg: Vec<(u32, u8, u8)> = nl.forks[g]
            .journal
            .iter()
            .map(|e| (e.addr, e.old, e.new))
            .collect();
        assert_eq!(seg, gseg, "the resumed fork journals identically");
        assert!(!seg.is_empty(), "the examine command wrote output");

        // And the full history still reconstructs exactly.
        let head = nl.head_index(f);
        assert_eq!(nl.state_at(f, head).0, bux.machines[0].ram());
        assert_eq!(nl.state_at(f, mid).0, mid_ram);
    }

    // Forking from a checkpoint index reuses the stored
    // state (stored once); forking from a non-checkpoint
    // index materializes exactly one new state.
    #[test]
    fn fork_shares_states_once() {
        let mut bux = Bux::boot_monitor();
        let mut nl = Neverlost::new();
        let f = nl.begin(&bux.machines[0]);
        nl.step(&mut bux.machines[0], f, 100_000);
        let head = nl.head_index(f);
        assert!(head > CHECKPOINT_EVERY, "a checkpoint exists by now");
        let before = nl.distinct_states();
        let g = nl.fork_at(f, CHECKPOINT_EVERY);
        assert_eq!(nl.distinct_states(), before, "checkpoint state stored once");
        assert_eq!(nl.state_at(g, 0).0, nl.state_at(f, CHECKPOINT_EVERY).0);
        let _h = nl.fork_at(f, head);
        assert_eq!(
            nl.distinct_states(),
            before + 1,
            "a reconstructed head state is one new state"
        );
        let _g2 = nl.fork_at(f, head);
        assert_eq!(
            nl.distinct_states(),
            before + 1,
            "and forking it again stores nothing new"
        );
    }

    // The S1981 aux store is part of the recorded
    // state: a copier move mid-run journals,
    // reconstructs, and restores like any other byte.
    #[test]
    fn aux_store_is_recorded_state() {
        use crate::aux::*;
        let mut m = Machine::with_aux(0);
        m.reboot_with(crate::monitor::MONITOR_IMAGE, 0xE000);
        let mut nl = Neverlost::new();
        let f = nl.begin(&m);
        nl.step(&mut m, f, 50_000);
        let pattern: Vec<u8> = (0..64).map(|i| (i * 3 % 251) as u8).collect();
        m.load(0x4000, &pattern);
        m.load(AUX_SRC_LO as u16, &0x4000u16.to_le_bytes());
        m.load(AUX_DST_LO as u16, &0x1000u16.to_le_bytes());
        m.load(AUX_LEN_LO as u16, &64u16.to_le_bytes());
        m.load(AUX_CMD_ADDR as u16, &[AUX_CMD_TO_AUX]);
        nl.step(&mut m, f, 50_000);
        let head = nl.head_index(f);
        let (ram, _) = nl.state_at(f, head);
        assert_eq!(ram, m.ram(), "reconstruction covers aux");
        assert_eq!(
            &ram[crate::RAM_PER_MACHINE + 0x1000..crate::RAM_PER_MACHINE + 0x1040],
            &pattern[..],
            "the copier's block is in the record"
        );
        let mut m2 = Machine::with_aux(9);
        nl.load_into(&mut m2, f, head);
        assert_eq!(m2.ram(), m.ram(), "the jump restores aux too");
    }

    // Host writes between steps (a load) are journaled
    // too — the dirty map covers them, not just the
    // core's writes.
    #[test]
    fn host_writes_are_journaled() {
        let mut bux = Bux::boot_monitor();
        let mut nl = Neverlost::new();
        let f = nl.begin(&bux.machines[0]);
        nl.step(&mut bux.machines[0], f, 30_000);
        bux.machines[0].load(0x4000, &[0xDE, 0xAD, 0xBE, 0xEF]);
        nl.step(&mut bux.machines[0], f, 30_000);
        let head = nl.head_index(f);
        let (ram, _) = nl.state_at(f, head);
        assert_eq!(&ram[0x4000..0x4004], &[0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(ram, bux.machines[0].ram());
    }

    // verify(): an honest journal passes; a tampered
    // one fails.
    #[test]
    fn verify_audits_the_journal() {
        let mut bux = Bux::boot_monitor();
        let mut nl = Neverlost::new();
        let f = nl.begin(&bux.machines[0]);
        nl.step(&mut bux.machines[0], f, 300_000);
        assert!(nl.verify(f), "the recorded journal must audit clean");
        assert!(!nl.forks[f].journal.is_empty());
        nl.forks[f].journal[0].new ^= 0xFF;
        assert!(!nl.verify(f), "a tampered event must fail the audit");
    }

    // One machine-second from cold boot, measured: the
    // journal must stay far under the founding machine's
    // 5 B/cycle worst-case ceiling (a delta journal
    // prices change; a boot into pre-zeroed memory
    // changes little, however much it writes).
    #[test]
    fn bench_one_machine_second() {
        let mut bux = Bux::boot_monitor();
        let mut nl = Neverlost::new();
        let f = nl.begin(&bux.machines[0]);
        let t = std::time::Instant::now();
        nl.step(&mut bux.machines[0], f, crate::CPU_HZ);
        let wall = t.elapsed();
        let bytes = nl.journal_bytes(f);
        eprintln!(
            "neverlost bench: one machine-second, {} slices, {} events, {} journal bytes ({:.2} B/cycle), recorded in {:?}",
            nl.head_index(f),
            nl.journal_events(f),
            bytes,
            bytes as f64 / crate::CPU_HZ as f64,
            wall
        );
        assert!(
            bytes as f64 / crate::CPU_HZ as f64 <= 5.0,
            "boot-second stream stays under the founding ceiling"
        );
        assert_eq!(nl.state_at(f, nl.head_index(f)).0, bux.machines[0].ram());
    }
}
