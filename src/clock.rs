//! Cascading clocks: eight 1 MHz clocks, all slightly out of
//! phase with each other — the way real machines in one box
//! would actually run. The phase offsets are fixed constants of
//! the design (an eighth period apart), so the interleave is
//! deterministic and checkpoint + replay stays exact.

use crate::{CPU_HZ, MACHINES};

/// Phase offset of machine `idx`, in cycles:
/// idx/MACHINES of a period.
pub fn phase_offset(idx: usize) -> f64 {
    (idx % MACHINES) as f64 / MACHINES as f64
}

/// The cascading scheduler. Given the machines' current cycle
/// counts, it produces the deterministic order in which cycle
/// quanta fall due over a span of machine time.
pub struct Scheduler {
    /// Global machine-time elapsed, in cycles of one clock.
    elapsed: f64,
}

impl Scheduler {
    pub fn new() -> Self {
        Scheduler { elapsed: 0.0 }
    }

    /// Advance global time by `seconds`. Returns one
    /// (machine, cycles) entry per machine: how many whole
    /// cycles each machine executes in this span, accounting
    /// for its phase. The sub-cycle remainder is carried in
    /// `elapsed`, so no phase drift accumulates.
    pub fn due_events(&mut self, machines: &[crate::machine::Machine], seconds: f64) -> Vec<(usize, u64)> {
        let span = seconds * CPU_HZ as f64;
        let start = self.elapsed;
        self.elapsed += span;
        machines
            .iter()
            .enumerate()
            .map(|(idx, m)| {
                let phase = phase_offset(idx);
                // Cycles due = cycles whose phase-shifted instant
                // falls inside (start, elapsed].
                let before = (start - phase).max(0.0).floor() as u64;
                let after = (self.elapsed - phase).max(0.0).floor() as u64;
                let _ = m;
                (idx, after.saturating_sub(before))
            })
            .collect()
    }

    pub fn elapsed_cycles(&self) -> f64 {
        self.elapsed
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::Machine;

    #[test]
    fn phases_are_quarter_period_apart() {
        assert_eq!(phase_offset(0), 0.0);
        assert_eq!(phase_offset(1), 0.125);
        assert_eq!(phase_offset(2), 0.25);
        assert_eq!(phase_offset(3), 0.375);
    }

    #[test]
    fn one_second_gives_each_machine_a_full_clock() {
        let machines: Vec<Machine> = (0..MACHINES).map(Machine::new).collect();
        let mut sched = Scheduler::new();
        let events = sched.due_events(&machines, 1.0);
        // Phase shifts move cycle instants by <1 cycle; over a
        // whole second each machine is due its full 262,144
        // cycles (the last machine's final cycle lands a quarter
        // period past the boundary and is carried, not lost —
        // within one cycle either way).
        for (_, due) in &events {
            assert!((*due as i64 - CPU_HZ as i64).abs() <= 1, "due={due}");
        }
        let events2 = sched.due_events(&machines, 1.0);
        let total: u64 = events.iter().chain(events2.iter()).map(|(_, d)| d).sum();
        assert!((total as i64 - 2 * MACHINES as i64 * CPU_HZ as i64).abs() <= MACHINES as i64);
    }
}
