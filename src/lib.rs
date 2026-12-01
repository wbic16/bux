//! Bux v0.1 — the basic 4x machine.
//!
//! Four Apple II-class machines slapped into one box with low-tech
//! interconnects: quad 6502-class CPUs at 256 KHz (262,144 Hz) on cascading
//! clocks (all slightly out of phase), four 280x192 screens
//! multiplexed into one 560x384 phosphor CRT, one keyboard with
//! automatic KVM switching, four joysticks, one 1.2 MB floppy
//! drive per CPU, multiplexed audio, and a universal frame
//! selector backed by libphext on the simulator side.
//!
//! The CPU core is a slot: `machine::Cpu` is the trait, and
//! the core shipped in the slot is our own clean-room NMOS
//! 6502 (`cpu6502`, MIT) — silicon-shaped, fully deterministic,
//! proven against the public acceptance suites.

pub mod clock;
pub mod cpu6502;
pub mod crt;
pub mod frame_selector;
pub mod machine;
pub mod monitor;
pub mod mux;
pub mod net;
pub mod aux;
pub mod delta;
pub mod neverlost;
pub mod ssd;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use clock::Scheduler;
use crt::{Crt, SCREEN_H, SCREEN_W};
use frame_selector::FrameSelector;
use machine::Machine;
use mux::Multiplexer;

/// Machines per box. The quad in quad-core.
pub const MACHINES: usize = 4;
/// Addressable RAM per machine: 64 KB (the 6502's whole
/// world). The S1981 memory product adds an equal aux
/// store per machine (crate::aux), reached through the
/// block copier: 128 KB per machine, 512 KB per box.
pub const RAM_PER_MACHINE: usize = 64 * 1024;
/// CPU clock per machine, Hz. The current model year
/// (S1979, the clock product) runs 500 KHz. The founding
/// S1977 ran 262,144 Hz (2^18, powers of two throughout)
/// and remains at tag s1977-1.0.
pub const CPU_HZ: u64 = 500_000;

/// The box: four machines, one scheduler, one multiplexer,
/// one CRT, one frame selector.
pub struct Bux {
    pub machines: Vec<Machine>,
    pub scheduler: Scheduler,
    pub mux: Multiplexer,
    pub crt: Crt,
    pub frames: FrameSelector,
}

impl Bux {
    /// Boot the box: four machines, four OS slots, multiplexer up.
    pub fn boot() -> Self {
        let machines = (0..MACHINES).map(Machine::new).collect();
        Bux {
            machines,
            scheduler: Scheduler::new(),
            mux: Multiplexer::new(),
            crt: Crt::new(),
            frames: FrameSelector::new(),
        }
    }

    /// Boot the box with the Phext, Inc. ROM — our clean-room
    /// monitor, the shipped firmware — installed in every
    /// machine: the image loaded at $E000, the clean-room
    /// 6502 reset against its vector. This is the default
    /// boot for the Ultima workstation.
    pub fn boot_monitor() -> Self {
        let mut bux = Bux::boot();
        for m in &mut bux.machines {
            m.load(monitor::MONITOR_LOAD_ADDR, monitor::MONITOR_IMAGE);
            m.install_cpu6502();
        }
        bux
    }

    /// Run the whole box for `seconds` of machine time. The
    /// cascading scheduler interleaves the four out-of-phase
    /// clocks deterministically.
    pub fn run(&mut self, seconds: f64) {
        let events = self.scheduler.due_events(&self.machines, seconds);
        for (machine_idx, cycles) in events {
            self.machines[machine_idx].run_cycles(cycles);
        }
    }

    /// Compose the four screens and present one CRT frame
    /// (phosphor excitation + decay applied).
    pub fn present(&mut self) -> &[u8] {
        let screens: Vec<&[u8]> = self.machines.iter().map(|m| m.screen()).collect();
        let composite = self.mux.compose(&screens);
        self.crt.present(&composite)
    }

    /// Route a key to the machine the KVM currently focuses.
    pub fn key(&mut self, byte: u8) {
        let focus = self.mux.focus();
        self.machines[focus].key_input(byte);
    }

    /// Total cycles executed across all four machines.
    pub fn total_cycles(&self) -> u64 {
        self.machines.iter().map(|m| m.cycles()).sum()
    }

    /// Composite geometry: 560x384, four 280x192 screens in a 2x2 grid.
    pub fn composite_size(&self) -> (usize, usize) {
        (SCREEN_W, SCREEN_H)
    }
}
