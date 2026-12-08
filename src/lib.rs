//! Bux v0.1 — the basic 4x machine.
//!
//! Four Apple II-class machines slapped into one box with low-tech
//! interconnects: quad 6502-class CPUs at 256 KHz (262,144 Hz) on cascading
//! clocks (all slightly out of phase), eight 280x192 screens
//! multiplexed into one 1120x384 phosphor CRT, one keyboard with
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
pub mod floppy;
pub mod disk2;
pub mod textfont;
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
pub const MACHINES: usize = 8;
/// Addressable RAM per machine: 64 KB (the 6502's whole
/// world).
pub const RAM_PER_MACHINE: usize = 64 * 1024;

/// Aux store fitted per machine in the current model
/// year. S1981 fitted 64 KB (512 KB across four
/// machines); the S1982 Deliverable trades the aux
/// store for four more cores — 512 KB across eight
/// machines at 64 KB each — and it returns in S1984
/// when the line steps to 1 MB. The copier device
/// (crate::aux) stands regardless; an unfitted
/// machine's registers are inert.
pub const AUX_PER_MACHINE: usize = 0;
/// CPU clock per machine, Hz. The current model year
/// (S1982, the Deliverable) runs 1 MHz across eight
/// cores. S1979 ran 500 KHz (tag s1979-1.0); the
/// founding S1977 ran 262,144 Hz (tag s1977-1.0).
pub const CPU_HZ: u64 = 1_000_000;

/// The box: eight machines, one scheduler, one multiplexer,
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
    /// cascading scheduler interleaves the eight out-of-phase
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

    /// Composite geometry: 1120x384, eight 280x192 screens in a 4x2 grid.
    pub fn composite_size(&self) -> (usize, usize) {
        (SCREEN_W, SCREEN_H)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The box boots its full machine count and every
    /// machine's framebuffer is addressable: distinct
    /// memory, full 280x192, and cycles advancing on
    /// every core. This is the shape the node-resident
    /// box server (src/bin/boxserver.rs) relies on,
    /// whatever count the current model year builds.
    #[test]
    fn box_boots_and_every_framebuffer_is_addressable() {
        let mut bux = Bux::boot_monitor();
        assert_eq!(bux.machines.len(), MACHINES);
        bux.run(0.05);
        let mut ptrs = Vec::new();
        for m in &bux.machines {
            let fb = m.screen();
            assert_eq!(fb.len(), crate::machine::SCREEN_W * crate::machine::SCREEN_H);
            assert!(m.cycles() > 0, "machine {} did not execute", m.id);
            ptrs.push(fb.as_ptr() as usize);
        }
        ptrs.sort_unstable();
        ptrs.dedup();
        assert_eq!(ptrs.len(), MACHINES, "framebuffers alias each other");
    }
}
