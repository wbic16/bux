//! The real 6502: beebjit's interpreter core (Chris Evans,
//! GPLv3), fetched from wbic16/beebjit and vendored under
//! csrc/beebjit, driven through the bux6502 C shim.
//!
//! The core executes directly against the machine's 64 KB RAM:
//! the pointer is captured at install time. INVARIANT: after
//! `BeebjitCpu::new`, the machine's RAM Vec must never reallocate
//! (it is fixed at 64 KB and only written through slices), so the
//! captured pointer stays valid for the core's lifetime.

use crate::machine::Cpu;
use std::ffi::c_void;

extern "C" {
    fn bux6502_create(ram: *mut u8) -> *mut c_void;
    fn bux6502_destroy(cpu: *mut c_void);
    fn bux6502_reset(cpu: *mut c_void);
    fn bux6502_run(cpu: *mut c_void, cycles: u64) -> u64;
    fn bux6502_pc(cpu: *mut c_void) -> u16;
}

pub struct BeebjitCpu {
    ptr: *mut c_void,
}

// Each core owns its state outright and shares nothing with the
// other three; the box drives one machine at a time.
unsafe impl Send for BeebjitCpu {}

impl BeebjitCpu {
    /// Create the core over `ram` and reset it (PC from the
    /// vector at $FFFC/$FFFD — plant program + vector first).
    pub fn new(ram: *mut u8) -> Self {
        let ptr = unsafe { bux6502_create(ram) };
        assert!(!ptr.is_null(), "bux6502_create failed");
        unsafe { bux6502_reset(ptr) };
        BeebjitCpu { ptr }
    }

    pub fn pc(&self) -> u16 {
        unsafe { bux6502_pc(self.ptr) }
    }
}

impl Cpu for BeebjitCpu {
    fn run(&mut self, _ram: &mut [u8], cycles: u64) -> u64 {
        // The core holds the RAM pointer from creation; the
        // slice passed here is that same buffer (see invariant).
        unsafe { bux6502_run(self.ptr, cycles) }
    }
    fn name(&self) -> &'static str {
        "beebjit 6502 (interp)"
    }
}

impl Drop for BeebjitCpu {
    fn drop(&mut self) {
        unsafe { bux6502_destroy(self.ptr) };
    }
}

/// The known-answer boot program: sum 1..=255 into the 16-bit
/// accumulator at $10/$11, then spin. 255*256/2 = 32640 =
/// 0x7F80, so $10 must end 0x80 and $11 0x7F. ADC with carry,
/// zero-page, DEX/BNE — the core really executing.
pub const SUM_PROG: &[u8] = &[
        0xA9, 0x00, // LDA #$00
        0x85, 0x10, // STA $10
        0x85, 0x11, // STA $11
        0xA2, 0xFF, // LDX #$FF
        0x8A, //       TXA
        0x18, //       CLC
        0x65, 0x10, // ADC $10
        0x85, 0x10, // STA $10
        0xA9, 0x00, // LDA #$00
        0x65, 0x11, // ADC $11
        0x85, 0x11, // STA $11
        0xCA, //       DEX
        0xD0, 0xF1, // BNE $0608
    0x4C, 0x17, 0x06, // JMP $0617 (spin)
];

#[cfg(test)]
mod tests {
    use super::SUM_PROG;
    use crate::machine::Machine;

    #[test]
    fn real_6502_sums_1_to_255() {
        let mut m = Machine::new(0);
        m.load(0x0600, SUM_PROG);
        m.load(0xFFFC, &[0x00, 0x06]); // reset vector -> $0600
        m.install_beebjit();
        m.run_cycles(250_000);
        assert_eq!(m.ram()[0x10], 0x80, "sum low byte");
        assert_eq!(m.ram()[0x11], 0x7F, "sum high byte");
        // A second of spinning in the JMP loop changes nothing.
        m.run_cycles(250_000);
        assert_eq!(m.ram()[0x10], 0x80);
        assert_eq!(m.ram()[0x11], 0x7F);
    }
}
