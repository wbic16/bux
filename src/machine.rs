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

/// Framebuffer base address in RAM: 280x192, one byte per
/// pixel (0 = dark, 255 = lit), row-major — the Apple II
/// arrangement, where the display is a region of the
/// machine's own memory that its software draws into.
/// Occupies $0200-$D3FF.
pub const FB_ADDR: usize = 0x0200;

/// Keyboard register in RAM, $DFF0: the host side of the
/// machine (see `run_cycles`) deposits a key byte here with
/// bit 7 set when the host latch holds a key and the
/// register is clear; machine software reads the byte and
/// stores 0 to clear the strobe. Apple II-style, our map.
pub const KBD_ADDR: usize = 0xDFF0;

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

/// Zero the regions machine software treats as workspace:
/// zero page + stack ($0000-$01FF) and the monitor's data
/// area ($D400-$DFFF: text shadow, line buffer, free RAM,
/// keyboard register). The framebuffer ($0200-$D3FF) and
/// program/ROM space are the caller's concern.
fn zero_workspace(ram: &mut [u8]) {
    for b in &mut ram[0x0000..0x0200] {
        *b = 0;
    }
    for b in &mut ram[0xD400..0xE000] {
        *b = 0;
    }
}

pub struct Machine {
    pub id: usize,
    ram: Vec<u8>,
    cpu: Box<dyn Cpu>,
    pub drive: Drive,
    cycles: u64,
    key_queue: std::collections::VecDeque<u8>,
    /// Joystick axes for this machine's player, -1.0..=1.0.
    pub joystick: (f32, f32),
    pub button: bool,
    /// Speaker line state (the mux samples this).
    pub speaker: bool,
}

impl Machine {
    pub fn new(id: usize) -> Self {
        let mut ram = vec![0xEA; RAM_PER_MACHINE]; // NOP sled
        // The framebuffer lives in RAM (see FB_ADDR): start it
        // dark, with a lit pixel in each corner, so a fresh box
        // renders a visible, checkable frame.
        for px in &mut ram[FB_ADDR..FB_ADDR + SCREEN_W * SCREEN_H] {
            *px = 0;
        }
        ram[FB_ADDR] = 255;
        ram[FB_ADDR + SCREEN_W - 1] = 255;
        ram[FB_ADDR + SCREEN_W * (SCREEN_H - 1)] = 255;
        ram[FB_ADDR + SCREEN_W * SCREEN_H - 1] = 255;
        // The monitor's workspace powers up clean — above all
        // the keyboard register at $DFF0, which must read "no
        // key waiting" (bit 7 clear) at boot. (EE 1868: the
        // 0xEA sled fill left 0xEA there, and the monitor read
        // it as a phantom 'J' keypress.)
        zero_workspace(&mut ram);
        Machine {
            id,
            ram,
            cpu: Box::new(NopCpu { pc: 0 }),
            drive: Drive::blank(&format!("BUX{}", id)),
            cycles: 0,
            key_queue: std::collections::VecDeque::new(),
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

    /// Cold-reboot with a boot image: fresh NOP-sled RAM with
    /// a dark framebuffer, the image loaded at `load_addr`,
    /// the clean-room 6502 installed and reset against it
    /// (its reset vector comes from the image's top). This is
    /// how the Phext, Inc. ROM boots, and how a user-imported
    /// ROM replaces it.
    pub fn reboot_with(&mut self, image: &[u8], load_addr: u16) {
        self.ram = vec![0xEA; RAM_PER_MACHINE];
        for px in &mut self.ram[FB_ADDR..FB_ADDR + SCREEN_W * SCREEN_H] {
            *px = 0;
        }
        zero_workspace(&mut self.ram);
        self.load(load_addr, image);
        self.install_cpu6502();
        self.cycles = 0;
        self.key_queue.clear();
    }

    pub fn cpu_name(&self) -> &'static str {
        self.cpu.name()
    }

    pub fn run_cycles(&mut self, cycles: u64) {
        // Keyboard register sync, interleaved with execution
        // the way hardware behaves: whenever the register's
        // strobe is clear and the host key queue holds a key,
        // deposit the oldest key (bit 7 set) where the
        // machine's software polls. The deposit is re-checked
        // between short execution slices, so it never depends
        // on the host's call granularity — a burst typed in
        // one host frame still arrives key by key (EE 1868).
        let mut remaining = cycles;
        while remaining > 0 {
            if self.ram[KBD_ADDR] & 0x80 == 0 {
                if let Some(b) = self.key_queue.pop_front() {
                    self.ram[KBD_ADDR] = b | 0x80;
                }
            }
            let slice = remaining.min(256);
            let consumed = self.cpu.run(&mut self.ram, slice);
            if consumed == 0 {
                break;
            }
            self.cycles += consumed;
            remaining -= consumed.min(remaining);
        }
    }

    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// The framebuffer: a window into RAM at FB_ADDR. What
    /// the machine's software draws is what the host blits.
    pub fn screen(&self) -> &[u8] {
        &self.ram[FB_ADDR..FB_ADDR + SCREEN_W * SCREEN_H]
    }

    pub fn key_input(&mut self, byte: u8) {
        self.key_queue.push_back(byte);
    }

    pub fn take_key(&mut self) -> Option<u8> {
        self.key_queue.pop_front()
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
