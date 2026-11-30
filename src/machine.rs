//! One Bux machine: a 6502-class CPU slot, 64 KB RAM, a 280x192
//! screen, one 1.2 MB floppy drive, a joystick, a keyboard latch.
//! Four of these in a box make the quad.

use crate::RAM_PER_MACHINE;

/// Screen geometry of one machine: Apple II hi-res, 280x192.
/// One byte per pixel, intensity 0..=255 (monochrome tube).
pub const SCREEN_W: usize = 280;
pub const SCREEN_H: usize = 192;

/// Floppy capacity: the classic 1.2 MB format —
/// 80 cylinders x 2 heads x 15 sectors x 512 bytes.
pub const FLOPPY_BYTES: usize = 80 * 2 * 15 * 512;

/// The CPU slot. Will's exocortical 6502 emulator implements
/// this trait when it moves into bux; everything else in the
/// environment is built against the slot, not the core.
pub trait Cpu {
    /// Execute up to `cycles` cycles against `ram`; return the
    /// cycles actually consumed.
    fn run(&mut self, ram: &mut [u8], cycles: u64) -> u64;
    /// CPU name for status reports.
    fn name(&self) -> &'static str;
}

/// PLACEHOLDER core: a NOP sled. RAM is filled with 0xEA (NOP)
/// at boot, so this core walks memory doing nothing at 1 cycle
/// per byte — it exists so the environment boots, ticks, and
/// renders end-to-end before the real 6502 lands. It emulates
/// nothing and claims to emulate nothing.
pub struct NopCpu {
    pub pc: u16,
}

impl Cpu for NopCpu {
    fn run(&mut self, ram: &mut [u8], cycles: u64) -> u64 {
        for _ in 0..cycles {
            let op = ram[self.pc as usize];
            if op == 0xEA {
                self.pc = self.pc.wrapping_add(1);
            } else {
                // Unknown opcode: halt this slice, count the cycle.
                self.pc = self.pc.wrapping_add(1);
            }
        }
        cycles
    }
    fn name(&self) -> &'static str {
        "nop-sled placeholder (6502 lands here)"
    }
}

/// One floppy drive and its inserted disk image (in-memory;
/// file backing is a front-end concern).
pub struct Drive {
    pub image: Vec<u8>,
    pub label: String,
}

impl Drive {
    pub fn blank(label: &str) -> Self {
        Drive {
            image: vec![0; FLOPPY_BYTES],
            label: label.to_string(),
        }
    }
}

pub struct Machine {
    pub id: usize,
    ram: Vec<u8>,
    cpu: Box<dyn Cpu>,
    screen: Vec<u8>,
    pub drive: Drive,
    cycles: u64,
    key_latch: Option<u8>,
    /// Joystick axes for this machine's player, -1.0..=1.0.
    pub joystick: (f32, f32),
    pub button: bool,
    /// Speaker line state (the mux samples this).
    pub speaker: bool,
}

impl Machine {
    pub fn new(id: usize) -> Self {
        let mut ram = vec![0xEA; RAM_PER_MACHINE]; // NOP sled
        // A lit pixel in each corner of the boot screen, so a
        // fresh box renders a visible, checkable frame.
        let mut screen = vec![0u8; SCREEN_W * SCREEN_H];
        screen[0] = 255;
        screen[SCREEN_W - 1] = 255;
        screen[SCREEN_W * (SCREEN_H - 1)] = 255;
        screen[SCREEN_W * SCREEN_H - 1] = 255;
        let _ = &mut ram;
        Machine {
            id,
            ram,
            cpu: Box::new(NopCpu { pc: 0 }),
            screen,
            drive: Drive::blank(&format!("BUX{}", id)),
            cycles: 0,
            key_latch: None,
            joystick: (0.0, 0.0),
            button: false,
            speaker: false,
        }
    }

    /// Swap in a real CPU core (the 6502 lands here).
    pub fn install_cpu(&mut self, cpu: Box<dyn Cpu>) {
        self.cpu = cpu;
    }

    /// Load bytes into RAM at `addr`. Load program + reset
    /// vector before installing a real core: the vector at
    /// $FFFC/$FFFD is read when the core resets at install.
    pub fn load(&mut self, addr: u16, bytes: &[u8]) {
        let start = addr as usize;
        self.ram[start..start + bytes.len()].copy_from_slice(bytes);
    }

    /// Install our own clean-room 6502 core (MIT), reset
    /// against this machine's RAM (vector at $FFFC).
    pub fn install_cpu6502(&mut self) {
        let mut cpu = crate::cpu6502::Cpu6502::new();
        cpu.reset(&self.ram);
        self.cpu = Box::new(cpu);
    }

    pub fn cpu_name(&self) -> &'static str {
        self.cpu.name()
    }

    pub fn run_cycles(&mut self, cycles: u64) {
        let consumed = self.cpu.run(&mut self.ram, cycles);
        self.cycles += consumed;
    }

    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    pub fn screen(&self) -> &[u8] {
        &self.screen
    }

    pub fn screen_mut(&mut self) -> &mut [u8] {
        &mut self.screen
    }

    pub fn key_input(&mut self, byte: u8) {
        self.key_latch = Some(byte);
    }

    pub fn take_key(&mut self) -> Option<u8> {
        self.key_latch.take()
    }

    pub fn ram(&self) -> &[u8] {
        &self.ram
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floppy_is_1_2_mb() {
        assert_eq!(FLOPPY_BYTES, 1_228_800);
        assert_eq!(Drive::blank("X").image.len(), 1_228_800);
    }

    #[test]
    fn machine_ticks_and_counts() {
        let mut m = Machine::new(0);
        m.run_cycles(262_144);
        assert_eq!(m.cycles(), 262_144);
    }

    #[test]
    fn ram_is_64k() {
        assert_eq!(Machine::new(1).ram().len(), 64 * 1024);
    }
}
