//! The Bux 6502: our own clean-room NMOS 6502 core, in Rust,
//! under MIT. Copyright (c) Phext, Inc.
//!
//! Written from published behavioral facts only — the MCS6500
//! family documentation and the standard public opcode matrix
//! (opcodes, addressing modes, cycle counts, flag effects) —
//! and proven against the public acceptance suites: Klaus
//! Dormann's 6502 functional test and Tom Harte's
//! SingleStepTests per-instruction vectors, differentially
//! checked against a reference core run as an oracle.
//!
//! Silicon-shaped, by design: the complete architectural state
//! is plain data in one struct — a, x, y, s, p, pc, a cycle
//! counter, interrupt line state, a halt latch. No globals, no
//! host calls, no allocation in `step`; the same byte stream
//! always produces the same state stream, on any host, which
//! is what a later hardware implementation will need.

use crate::machine::Cpu;

// Status register bits.
pub const FLAG_N: u8 = 0x80;
pub const FLAG_V: u8 = 0x40;
pub const FLAG_U: u8 = 0x20;
pub const FLAG_B: u8 = 0x10;
pub const FLAG_D: u8 = 0x08;
pub const FLAG_I: u8 = 0x04;
pub const FLAG_Z: u8 = 0x02;
pub const FLAG_C: u8 = 0x01;

/// The architectural register state, as plain data.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Registers {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
}

/// The core. All state is here; two cores never share anything.
pub struct Cpu6502 {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
    /// Total cycles executed since creation (monotonic).
    pub cycles: u64,
    /// Pages written since the last take_dirty_pages
    /// (recorder plumbing; not part of the snapshot).
    dirty: [u64; 8],
    /// I/O tap: when enabled, every access to the
    /// $C0xx page is recorded for the host (see the
    /// Cpu trait). Off by default; observation only.
    io_tap: bool,
    io_events: Vec<(u16, bool)>,
    /// Level-sensitive IRQ input: true = asserted (line low).
    pub irq_line: bool,
    /// NMI input level: true = asserted. NMI is edge-triggered;
    /// the falling edge is latched internally.
    pub nmi_line: bool,
    nmi_prev: bool,
    nmi_pending: bool,
    /// KIL jam latch: the core is frozen until reset.
    pub halted: bool,
}

impl Default for Cpu6502 {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu6502 {
    /// Power-on state. Call `reset` with the memory map before
    /// executing; reset loads PC from the vector at $FFFC.
    pub fn new() -> Self {
        Cpu6502 {
            a: 0,
            x: 0,
            y: 0,
            s: 0xFD,
            p: FLAG_U | FLAG_I,
            pc: 0,
            cycles: 0,
            dirty: [0; 8],
            io_tap: false,
            io_events: Vec::new(),
            irq_line: false,
            nmi_line: false,
            nmi_prev: false,
            nmi_pending: false,
            halted: false,
        }
    }

    /// The register state, readably — total visibility is a
    /// design requirement, not a debug extra.
    pub fn registers(&self) -> Registers {
        Registers {
            a: self.a,
            x: self.x,
            y: self.y,
            s: self.s,
            p: self.p,
            pc: self.pc,
        }
    }

    /// Load a register state wholesale (test harnesses, state
    /// restore). The status byte is stored verbatim, B bit and
    /// all: instructions modify only the flag bits they own,
    /// and the stack pull paths (PLP/RTI) are where B and U get
    /// normalized — which is what the acceptance suites' data
    /// shows the silicon-equivalent behavior to be.
    pub fn set_registers(&mut self, r: &Registers) {
        self.a = r.a;
        self.x = r.x;
        self.y = r.y;
        self.s = r.s;
        self.p = r.p;
        self.pc = r.pc;
    }

    pub fn set_irq(&mut self, asserted: bool) {
        self.irq_line = asserted;
    }

    pub fn set_nmi(&mut self, asserted: bool) {
        self.nmi_line = asserted;
    }

    /// Reset: stack pointer drops by three, interrupts are
    /// masked, PC loads from $FFFC/$FFFD, the jam latch clears.
    /// Seven cycles, as on the silicon.
    pub fn reset(&mut self, ram: &[u8]) {
        self.s = self.s.wrapping_sub(3);
        self.p |= FLAG_I;
        self.pc = read16(ram, 0xFFFC);
        self.halted = false;
        self.nmi_pending = false;
        self.cycles = self.cycles.wrapping_add(7);
    }

    // -- flag helpers -------------------------------------------------

    fn flag(&self, f: u8) -> bool {
        self.p & f != 0
    }

    fn set_flag(&mut self, f: u8, on: bool) {
        if on {
            self.p |= f;
        } else {
            self.p &= !f;
        }
    }

    fn set_nz(&mut self, v: u8) {
        self.set_flag(FLAG_N, v & 0x80 != 0);
        self.set_flag(FLAG_Z, v == 0);
    }

    // -- bus helpers --------------------------------------------------

    fn fetch(&mut self, ram: &[u8]) -> u8 {
        let v = ram[self.pc as usize];
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn fetch16(&mut self, ram: &[u8]) -> u16 {
        let lo = self.fetch(ram) as u16;
        let hi = self.fetch(ram) as u16;
        (hi << 8) | lo
    }

    fn push(&mut self, ram: &mut [u8], v: u8) {
        self.mark(0x0100 + self.s as u16);
        ram[0x0100 + self.s as usize] = v;
        self.s = self.s.wrapping_sub(1);
    }

    fn pull(&mut self, ram: &[u8]) -> u8 {
        self.s = self.s.wrapping_add(1);
        ram[0x0100 + self.s as usize]
    }

    // -- addressing modes ---------------------------------------------
    // Each returns the effective address; indexed modes also
    // report whether a page boundary was crossed, which the
    // cycle accounting needs.

    fn addr_zp(&mut self, ram: &[u8]) -> u16 {
        self.fetch(ram) as u16
    }

    fn addr_zpx(&mut self, ram: &[u8]) -> u16 {
        (self.fetch(ram).wrapping_add(self.x)) as u16
    }

    fn addr_zpy(&mut self, ram: &[u8]) -> u16 {
        (self.fetch(ram).wrapping_add(self.y)) as u16
    }

    fn addr_abs(&mut self, ram: &[u8]) -> u16 {
        self.fetch16(ram)
    }

    fn addr_abx(&mut self, ram: &[u8]) -> (u16, bool) {
        let base = self.fetch16(ram);
        let addr = base.wrapping_add(self.x as u16);
        (addr, crossed(base, addr))
    }

    fn addr_aby(&mut self, ram: &[u8]) -> (u16, bool) {
        let base = self.fetch16(ram);
        let addr = base.wrapping_add(self.y as u16);
        (addr, crossed(base, addr))
    }

    fn addr_izx(&mut self, ram: &[u8]) -> u16 {
        let zp = self.fetch(ram).wrapping_add(self.x);
        read16_zp(ram, zp)
    }

    fn addr_izy(&mut self, ram: &[u8]) -> (u16, bool) {
        let zp = self.fetch(ram);
        let base = read16_zp(ram, zp);
        let addr = base.wrapping_add(self.y as u16);
        (addr, crossed(base, addr))
    }

    /// JMP (indirect), with the NMOS page-boundary bug: when the
    /// pointer sits at $xxFF, the high byte wraps within the page.
    fn addr_ind(&mut self, ram: &[u8]) -> u16 {
        let ptr = self.fetch16(ram);
        let lo = ram[ptr as usize] as u16;
        let hi_addr = (ptr & 0xFF00) | ((ptr + 1) & 0x00FF);
        let hi = ram[hi_addr as usize] as u16;
        (hi << 8) | lo
    }

    fn addr_of(&mut self, ram: &[u8], mode: Mode) -> (u16, bool) {
        match mode {
            Mode::Zp => (self.addr_zp(ram), false),
            Mode::Zpx => (self.addr_zpx(ram), false),
            Mode::Zpy => (self.addr_zpy(ram), false),
            Mode::Abs => (self.addr_abs(ram), false),
            Mode::Abx => self.addr_abx(ram),
            Mode::Aby => self.addr_aby(ram),
            Mode::Izx => (self.addr_izx(ram), false),
            Mode::Izy => self.addr_izy(ram),
            Mode::Ind => (self.addr_ind(ram), false),
            _ => unreachable!("not an address mode"),
        }
    }

    /// Read an operand value for a read-type instruction.
    fn read_op(&mut self, ram: &[u8], mode: Mode) -> (u8, bool) {
        match mode {
            Mode::Imm => (self.fetch(ram), false),
            _ => {
                let (addr, crossed) = self.addr_of(ram, mode);
                if self.io_tap && (addr & 0xFF00) == 0xC000 {
                    self.io_events.push((addr, false));
                }
                (ram[addr as usize], crossed)
            }
        }
    }

    // -- arithmetic ---------------------------------------------------

    /// ADC, binary and NMOS decimal. In decimal mode the NMOS
    /// part takes N, V and Z from the binary intermediate (the
    /// well-known NMOS quirk), C from the BCD result.
    fn op_adc(&mut self, m: u8) {
        let a = self.a;
        let c = if self.flag(FLAG_C) { 1u16 } else { 0u16 };
        if self.flag(FLAG_D) {
            let bin = a as u16 + m as u16 + c;
            self.set_flag(FLAG_Z, (bin & 0xFF) == 0);
            let mut lo = (a & 0x0F) as u16 + (m & 0x0F) as u16 + c;
            if lo > 9 {
                lo += 6;
            }
            let mut hi = (a >> 4) as u16 + (m >> 4) as u16 + if lo > 0x0F { 1 } else { 0 };
            // N and V come from the intermediate: the result
            // after the low-nibble adjust, before the high-
            // nibble adjust (the NMOS behavior the suites show).
            let inter = (((hi << 4) | (lo & 0x0F)) & 0xFF) as u8;
            self.set_flag(FLAG_N, inter & 0x80 != 0);
            self.set_flag(FLAG_V, (a ^ inter) & (m ^ inter) & 0x80 != 0);
            if hi > 9 {
                hi += 6;
            }
            self.set_flag(FLAG_C, hi > 0x0F);
            self.a = ((hi << 4) & 0xF0) as u8 | (lo & 0x0F) as u8;
        } else {
            let r = a as u16 + m as u16 + c;
            self.set_flag(FLAG_C, r > 0xFF);
            self.set_flag(FLAG_V, (a ^ (r as u8)) & (m ^ (r as u8)) & 0x80 != 0);
            self.a = r as u8;
            self.set_nz(self.a);
        }
    }

    /// SBC: ADC of the ones' complement, with the NMOS decimal
    /// path (flags again from the binary intermediate).
    fn op_sbc(&mut self, m: u8) {
        let a = self.a;
        let borrow = if self.flag(FLAG_C) { 0i16 } else { 1i16 };
        if self.flag(FLAG_D) {
            let bin = a as i16 - m as i16 - borrow;
            self.set_flag(FLAG_Z, (bin & 0xFF) == 0);
            self.set_flag(FLAG_N, bin & 0x80 != 0);
            self.set_flag(
                FLAG_V,
                (a ^ m) & (a ^ (bin as u8)) & 0x80 != 0,
            );
            self.set_flag(FLAG_C, bin >= 0);
            let mut lo = (a & 0x0F) as i16 - (m & 0x0F) as i16 - borrow;
            let mut hi = (a >> 4) as i16 - (m >> 4) as i16 - if lo < 0 { 1 } else { 0 };
            if lo < 0 {
                lo -= 6;
            }
            if hi < 0 {
                hi -= 6;
            }
            self.a = (((hi << 4) & 0xF0) | (lo & 0x0F)) as u8;
        } else {
            let r = a as u16 + (m ^ 0xFF) as u16 + (borrow ^ 1) as u16;
            self.set_flag(FLAG_C, r > 0xFF);
            self.set_flag(FLAG_V, (a ^ (r as u8)) & ((m ^ 0xFF) ^ (r as u8)) & 0x80 != 0);
            self.a = r as u8;
            self.set_nz(self.a);
        }
    }

    fn op_cmp(&mut self, reg: u8, m: u8) {
        let r = reg.wrapping_sub(m);
        self.set_flag(FLAG_C, reg >= m);
        self.set_nz(r);
    }

    // Shift/rotate primitives; each returns the new value and
    // sets C/N/Z from it.
    fn asl_val(&mut self, v: u8) -> u8 {
        self.set_flag(FLAG_C, v & 0x80 != 0);
        let r = v << 1;
        self.set_nz(r);
        r
    }
    fn lsr_val(&mut self, v: u8) -> u8 {
        self.set_flag(FLAG_C, v & 0x01 != 0);
        let r = v >> 1;
        self.set_nz(r);
        r
    }
    fn rol_val(&mut self, v: u8) -> u8 {
        let c = if self.flag(FLAG_C) { 1u8 } else { 0u8 };
        self.set_flag(FLAG_C, v & 0x80 != 0);
        let r = (v << 1) | c;
        self.set_nz(r);
        r
    }
    fn ror_val(&mut self, v: u8) -> u8 {
        let c = if self.flag(FLAG_C) { 0x80u8 } else { 0u8 };
        self.set_flag(FLAG_C, v & 0x01 != 0);
        let r = (v >> 1) | c;
        self.set_nz(r);
        r
    }

    /// Interrupt sequence (IRQ/NMI share it; only the vector
    /// and the trigger differ). Seven cycles.
    fn interrupt(&mut self, ram: &mut [u8], vector: u16) {
        let pc = self.pc;
        self.push(ram, (pc >> 8) as u8);
        self.push(ram, (pc & 0xFF) as u8);
        let pushed = (self.p & !FLAG_B) | FLAG_U;
        self.push(ram, pushed);
        self.set_flag(FLAG_I, true);
        self.pc = read16(ram, vector);
    }
}

fn read16(ram: &[u8], addr: u16) -> u16 {
    let lo = ram[addr as usize] as u16;
    let hi = ram[addr.wrapping_add(1) as usize] as u16;
    (hi << 8) | lo
}

/// Zero-page pointer fetch: the high byte wraps in page zero.
fn read16_zp(ram: &[u8], zp: u8) -> u16 {
    let lo = ram[zp as usize] as u16;
    let hi = ram[zp.wrapping_add(1) as usize] as u16;
    (hi << 8) | lo
}

fn crossed(base: u16, addr: u16) -> bool {
    base & 0xFF00 != addr & 0xFF00
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Imp,
    Acc,
    Imm,
    Zp,
    Zpx,
    Zpy,
    Abs,
    Abx,
    Aby,
    Izx,
    Izy,
    Ind,
    Rel,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Instr {
    Adc, Sbc, And, Ora, Eor, Cmp, Cpx, Cpy, Bit,
    Lda, Ldx, Ldy, Sta, Stx, Sty,
    Asl, Rol, Lsr, Ror, Inc, Dec,
    Jmp, Jsr, Rts, Rti, Brk,
    Pha, Php, Pla, Plp,
    Bpl, Bmi, Bvc, Bvs, Bcc, Bcs, Bne, Beq,
    Tax, Tay, Txa, Tya, Tsx, Txs,
    Inx, Iny, Dex, Dey,
    Clc, Sec, Cli, Sei, Clv, Cld, Sed,
    Nop,
    // Undocumented (NMOS), per the public record of the silicon.
    Slo, Rla, Sre, Rra, Sax, Lax, Dcp, Isc,
    Anc, Alr, Arr, Xaa, Axs, Lxa, Ahx, Tas, Shy, Shx, Las,
    Kil,
}

use Instr::*;
use Mode::*;

/// The opcode matrix: (instruction, mode, base cycles, whether
/// a page cross adds a cycle). Stores and read-modify-write
/// instructions carry their final cycle counts and never take
/// the cross bonus; reads do. Transcribed from the standard
/// public matrix.
#[allow(clippy::match_single_binding)]
fn decode(op: u8) -> (Instr, Mode, u8, bool) {
    match op {
        // 0x00 row
        0x00 => (Brk, Imp, 7, false),
        0x01 => (Ora, Izx, 6, false),
        0x02 => (Kil, Imp, 3, false),
        0x03 => (Slo, Izx, 8, false),
        0x04 => (Nop, Zp, 3, false),
        0x05 => (Ora, Zp, 3, false),
        0x06 => (Asl, Zp, 5, false),
        0x07 => (Slo, Zp, 5, false),
        0x08 => (Php, Imp, 3, false),
        0x09 => (Ora, Imm, 2, false),
        0x0A => (Asl, Acc, 2, false),
        0x0B => (Anc, Imm, 2, false),
        0x0C => (Nop, Abs, 4, false),
        0x0D => (Ora, Abs, 4, false),
        0x0E => (Asl, Abs, 6, false),
        0x0F => (Slo, Abs, 6, false),
        // 0x10 row
        0x10 => (Bpl, Rel, 2, false),
        0x11 => (Ora, Izy, 5, true),
        0x12 => (Kil, Imp, 3, false),
        0x13 => (Slo, Izy, 8, false),
        0x14 => (Nop, Zpx, 4, false),
        0x15 => (Ora, Zpx, 4, false),
        0x16 => (Asl, Zpx, 6, false),
        0x17 => (Slo, Zpx, 6, false),
        0x18 => (Clc, Imp, 2, false),
        0x19 => (Ora, Aby, 4, true),
        0x1A => (Nop, Imp, 2, false),
        0x1B => (Slo, Aby, 7, false),
        0x1C => (Nop, Abx, 4, true),
        0x1D => (Ora, Abx, 4, true),
        0x1E => (Asl, Abx, 7, false),
        0x1F => (Slo, Abx, 7, false),
        // 0x20 row
        0x20 => (Jsr, Abs, 6, false),
        0x21 => (And, Izx, 6, false),
        0x22 => (Kil, Imp, 3, false),
        0x23 => (Rla, Izx, 8, false),
        0x24 => (Bit, Zp, 3, false),
        0x25 => (And, Zp, 3, false),
        0x26 => (Rol, Zp, 5, false),
        0x27 => (Rla, Zp, 5, false),
        0x28 => (Plp, Imp, 4, false),
        0x29 => (And, Imm, 2, false),
        0x2A => (Rol, Acc, 2, false),
        0x2B => (Anc, Imm, 2, false),
        0x2C => (Bit, Abs, 4, false),
        0x2D => (And, Abs, 4, false),
        0x2E => (Rol, Abs, 6, false),
        0x2F => (Rla, Abs, 6, false),
        // 0x30 row
        0x30 => (Bmi, Rel, 2, false),
        0x31 => (And, Izy, 5, true),
        0x32 => (Kil, Imp, 3, false),
        0x33 => (Rla, Izy, 8, false),
        0x34 => (Nop, Zpx, 4, false),
        0x35 => (And, Zpx, 4, false),
        0x36 => (Rol, Zpx, 6, false),
        0x37 => (Rla, Zpx, 6, false),
        0x38 => (Sec, Imp, 2, false),
        0x39 => (And, Aby, 4, true),
        0x3A => (Nop, Imp, 2, false),
        0x3B => (Rla, Aby, 7, false),
        0x3C => (Nop, Abx, 4, true),
        0x3D => (And, Abx, 4, true),
        0x3E => (Rol, Abx, 7, false),
        0x3F => (Rla, Abx, 7, false),
        // 0x40 row
        0x40 => (Rti, Imp, 6, false),
        0x41 => (Eor, Izx, 6, false),
        0x42 => (Kil, Imp, 3, false),
        0x43 => (Sre, Izx, 8, false),
        0x44 => (Nop, Zp, 3, false),
        0x45 => (Eor, Zp, 3, false),
        0x46 => (Lsr, Zp, 5, false),
        0x47 => (Sre, Zp, 5, false),
        0x48 => (Pha, Imp, 3, false),
        0x49 => (Eor, Imm, 2, false),
        0x4A => (Lsr, Acc, 2, false),
        0x4B => (Alr, Imm, 2, false),
        0x4C => (Jmp, Abs, 3, false),
        0x4D => (Eor, Abs, 4, false),
        0x4E => (Lsr, Abs, 6, false),
        0x4F => (Sre, Abs, 6, false),
        // 0x50 row
        0x50 => (Bvc, Rel, 2, false),
        0x51 => (Eor, Izy, 5, true),
        0x52 => (Kil, Imp, 3, false),
        0x53 => (Sre, Izy, 8, false),
        0x54 => (Nop, Zpx, 4, false),
        0x55 => (Eor, Zpx, 4, false),
        0x56 => (Lsr, Zpx, 6, false),
        0x57 => (Sre, Zpx, 6, false),
        0x58 => (Cli, Imp, 2, false),
        0x59 => (Eor, Aby, 4, true),
        0x5A => (Nop, Imp, 2, false),
        0x5B => (Sre, Aby, 7, false),
        0x5C => (Nop, Abx, 4, true),
        0x5D => (Eor, Abx, 4, true),
        0x5E => (Lsr, Abx, 7, false),
        0x5F => (Sre, Abx, 7, false),
        // 0x60 row
        0x60 => (Rts, Imp, 6, false),
        0x61 => (Adc, Izx, 6, false),
        0x62 => (Kil, Imp, 3, false),
        0x63 => (Rra, Izx, 8, false),
        0x64 => (Nop, Zp, 3, false),
        0x65 => (Adc, Zp, 3, false),
        0x66 => (Ror, Zp, 5, false),
        0x67 => (Rra, Zp, 5, false),
        0x68 => (Pla, Imp, 4, false),
        0x69 => (Adc, Imm, 2, false),
        0x6A => (Ror, Acc, 2, false),
        0x6B => (Arr, Imm, 2, false),
        0x6C => (Jmp, Ind, 5, false),
        0x6D => (Adc, Abs, 4, false),
        0x6E => (Ror, Abs, 6, false),
        0x6F => (Rra, Abs, 6, false),
        // 0x70 row
        0x70 => (Bvs, Rel, 2, false),
        0x71 => (Adc, Izy, 5, true),
        0x72 => (Kil, Imp, 3, false),
        0x73 => (Rra, Izy, 8, false),
        0x74 => (Nop, Zpx, 4, false),
        0x75 => (Adc, Zpx, 4, false),
        0x76 => (Ror, Zpx, 6, false),
        0x77 => (Rra, Zpx, 6, false),
        0x78 => (Sei, Imp, 2, false),
        0x79 => (Adc, Aby, 4, true),
        0x7A => (Nop, Imp, 2, false),
        0x7B => (Rra, Aby, 7, false),
        0x7C => (Nop, Abx, 4, true),
        0x7D => (Adc, Abx, 4, true),
        0x7E => (Ror, Abx, 7, false),
        0x7F => (Rra, Abx, 7, false),
        // 0x80 row
        0x80 => (Nop, Imm, 2, false),
        0x81 => (Sta, Izx, 6, false),
        0x82 => (Nop, Imm, 2, false),
        0x83 => (Sax, Izx, 6, false),
        0x84 => (Sty, Zp, 3, false),
        0x85 => (Sta, Zp, 3, false),
        0x86 => (Stx, Zp, 3, false),
        0x87 => (Sax, Zp, 3, false),
        0x88 => (Dey, Imp, 2, false),
        0x89 => (Nop, Imm, 2, false),
        0x8A => (Txa, Imp, 2, false),
        0x8B => (Xaa, Imm, 2, false),
        0x8C => (Sty, Abs, 4, false),
        0x8D => (Sta, Abs, 4, false),
        0x8E => (Stx, Abs, 4, false),
        0x8F => (Sax, Abs, 4, false),
        // 0x90 row
        0x90 => (Bcc, Rel, 2, false),
        0x91 => (Sta, Izy, 6, false),
        0x92 => (Kil, Imp, 3, false),
        0x93 => (Ahx, Izy, 6, false),
        0x94 => (Sty, Zpx, 4, false),
        0x95 => (Sta, Zpx, 4, false),
        0x96 => (Stx, Zpy, 4, false),
        0x97 => (Sax, Zpy, 4, false),
        0x98 => (Tya, Imp, 2, false),
        0x99 => (Sta, Aby, 5, false),
        0x9A => (Txs, Imp, 2, false),
        0x9B => (Tas, Aby, 5, false),
        0x9C => (Shy, Abx, 5, false),
        0x9D => (Sta, Abx, 5, false),
        0x9E => (Shx, Aby, 5, false),
        0x9F => (Ahx, Aby, 5, false),
        // 0xA0 row
        0xA0 => (Ldy, Imm, 2, false),
        0xA1 => (Lda, Izx, 6, false),
        0xA2 => (Ldx, Imm, 2, false),
        0xA3 => (Lax, Izx, 6, false),
        0xA4 => (Ldy, Zp, 3, false),
        0xA5 => (Lda, Zp, 3, false),
        0xA6 => (Ldx, Zp, 3, false),
        0xA7 => (Lax, Zp, 3, false),
        0xA8 => (Tay, Imp, 2, false),
        0xA9 => (Lda, Imm, 2, false),
        0xAA => (Tax, Imp, 2, false),
        0xAB => (Lxa, Imm, 2, false),
        0xAC => (Ldy, Abs, 4, false),
        0xAD => (Lda, Abs, 4, false),
        0xAE => (Ldx, Abs, 4, false),
        0xAF => (Lax, Abs, 4, false),
        // 0xB0 row
        0xB0 => (Bcs, Rel, 2, false),
        0xB1 => (Lda, Izy, 5, true),
        0xB2 => (Kil, Imp, 3, false),
        0xB3 => (Lax, Izy, 5, true),
        0xB4 => (Ldy, Zpx, 4, false),
        0xB5 => (Lda, Zpx, 4, false),
        0xB6 => (Ldx, Zpy, 4, false),
        0xB7 => (Lax, Zpy, 4, false),
        0xB8 => (Clv, Imp, 2, false),
        0xB9 => (Lda, Aby, 4, true),
        0xBA => (Tsx, Imp, 2, false),
        0xBB => (Las, Aby, 4, true),
        0xBC => (Ldy, Abx, 4, true),
        0xBD => (Lda, Abx, 4, true),
        0xBE => (Ldx, Aby, 4, true),
        0xBF => (Lax, Aby, 4, true),
        // 0xC0 row
        0xC0 => (Cpy, Imm, 2, false),
        0xC1 => (Cmp, Izx, 6, false),
        0xC2 => (Nop, Imm, 2, false),
        0xC3 => (Dcp, Izx, 8, false),
        0xC4 => (Cpy, Zp, 3, false),
        0xC5 => (Cmp, Zp, 3, false),
        0xC6 => (Dec, Zp, 5, false),
        0xC7 => (Dcp, Zp, 5, false),
        0xC8 => (Iny, Imp, 2, false),
        0xC9 => (Cmp, Imm, 2, false),
        0xCA => (Dex, Imp, 2, false),
        0xCB => (Axs, Imm, 2, false),
        0xCC => (Cpy, Abs, 4, false),
        0xCD => (Cmp, Abs, 4, false),
        0xCE => (Dec, Abs, 6, false),
        0xCF => (Dcp, Abs, 6, false),
        // 0xD0 row
        0xD0 => (Bne, Rel, 2, false),
        0xD1 => (Cmp, Izy, 5, true),
        0xD2 => (Kil, Imp, 3, false),
        0xD3 => (Dcp, Izy, 8, false),
        0xD4 => (Nop, Zpx, 4, false),
        0xD5 => (Cmp, Zpx, 4, false),
        0xD6 => (Dec, Zpx, 6, false),
        0xD7 => (Dcp, Zpx, 6, false),
        0xD8 => (Cld, Imp, 2, false),
        0xD9 => (Cmp, Aby, 4, true),
        0xDA => (Nop, Imp, 2, false),
        0xDB => (Dcp, Aby, 7, false),
        0xDC => (Nop, Abx, 4, true),
        0xDD => (Cmp, Abx, 4, true),
        0xDE => (Dec, Abx, 7, false),
        0xDF => (Dcp, Abx, 7, false),
        // 0xE0 row
        0xE0 => (Cpx, Imm, 2, false),
        0xE1 => (Sbc, Izx, 6, false),
        0xE2 => (Nop, Imm, 2, false),
        0xE3 => (Isc, Izx, 8, false),
        0xE4 => (Cpx, Zp, 3, false),
        0xE5 => (Sbc, Zp, 3, false),
        0xE6 => (Inc, Zp, 5, false),
        0xE7 => (Isc, Zp, 5, false),
        0xE8 => (Inx, Imp, 2, false),
        0xE9 => (Sbc, Imm, 2, false),
        0xEA => (Nop, Imp, 2, false),
        0xEB => (Sbc, Imm, 2, false),
        0xEC => (Cpx, Abs, 4, false),
        0xED => (Sbc, Abs, 4, false),
        0xEE => (Inc, Abs, 6, false),
        0xEF => (Isc, Abs, 6, false),
        // 0xF0 row
        0xF0 => (Beq, Rel, 2, false),
        0xF1 => (Sbc, Izy, 5, true),
        0xF2 => (Kil, Imp, 3, false),
        0xF3 => (Isc, Izy, 8, false),
        0xF4 => (Nop, Zpx, 4, false),
        0xF5 => (Sbc, Zpx, 4, false),
        0xF6 => (Inc, Zpx, 6, false),
        0xF7 => (Isc, Zpx, 6, false),
        0xF8 => (Sed, Imp, 2, false),
        0xF9 => (Sbc, Aby, 4, true),
        0xFA => (Nop, Imp, 2, false),
        0xFB => (Isc, Aby, 7, false),
        0xFC => (Nop, Abx, 4, true),
        0xFD => (Sbc, Abx, 4, true),
        0xFE => (Inc, Abx, 7, false),
        0xFF => (Isc, Abx, 7, false),
        _ => unreachable!(),
    }
}

impl Cpu6502 {
    /// Execute exactly one instruction (or service one
    /// interrupt) and return the cycles it consumed.
    pub fn step(&mut self, ram: &mut [u8]) -> u32 {
        if self.halted {
            return 0;
        }
        // NMI is edge-triggered: latch the falling edge.
        if self.nmi_line && !self.nmi_prev {
            self.nmi_pending = true;
        }
        self.nmi_prev = self.nmi_line;
        if self.nmi_pending {
            self.nmi_pending = false;
            self.interrupt(ram, 0xFFFA);
            self.cycles = self.cycles.wrapping_add(7);
            return 7;
        }
        if self.irq_line && !self.flag(FLAG_I) {
            self.interrupt(ram, 0xFFFE);
            self.cycles = self.cycles.wrapping_add(7);
            return 7;
        }

        let op = self.fetch(ram);
        let (instr, mode, base_cycles, cross_adds) = decode(op);
        let mut cycles = base_cycles as u32;

        match instr {
            // -- branches ------------------------------------
            Bpl | Bmi | Bvc | Bvs | Bcc | Bcs | Bne | Beq => {
                let taken = match instr {
                    Bpl => !self.flag(FLAG_N),
                    Bmi => self.flag(FLAG_N),
                    Bvc => !self.flag(FLAG_V),
                    Bvs => self.flag(FLAG_V),
                    Bcc => !self.flag(FLAG_C),
                    Bcs => self.flag(FLAG_C),
                    Bne => !self.flag(FLAG_Z),
                    _ => self.flag(FLAG_Z),
                };
                let offset = self.fetch(ram) as i8;
                if taken {
                    cycles += 1;
                    let target = (self.pc as i32 + offset as i32) as u16;
                    if crossed(self.pc, target) {
                        cycles += 1;
                    }
                    self.pc = target;
                }
            }
            // -- control flow --------------------------------
            Jmp => {
                let (addr, _) = self.addr_of(ram, mode);
                self.pc = addr;
            }
            Jsr => {
                let target = self.fetch16(ram);
                let ret = self.pc.wrapping_sub(1);
                self.push(ram, (ret >> 8) as u8);
                self.push(ram, (ret & 0xFF) as u8);
                self.pc = target;
            }
            Rts => {
                let lo = self.pull(ram) as u16;
                let hi = self.pull(ram) as u16;
                self.pc = ((hi << 8) | lo).wrapping_add(1);
            }
            Rti => {
                let v = self.pull(ram);
                self.p = (v | FLAG_U) & !FLAG_B;
                let lo = self.pull(ram) as u16;
                let hi = self.pull(ram) as u16;
                self.pc = (hi << 8) | lo;
            }
            Brk => {
                self.pc = self.pc.wrapping_add(1); // padding byte
                let pc = self.pc;
                self.push(ram, (pc >> 8) as u8);
                self.push(ram, (pc & 0xFF) as u8);
                let pushed = self.p | FLAG_B | FLAG_U;
                self.push(ram, pushed);
                self.set_flag(FLAG_I, true);
                self.pc = read16(ram, 0xFFFE);
            }
            // -- stack ---------------------------------------
            Pha => {
                let a = self.a;
                self.push(ram, a);
            }
            Php => {
                let v = self.p | FLAG_B | FLAG_U;
                self.push(ram, v);
            }
            Pla => {
                self.a = self.pull(ram);
                self.set_nz(self.a);
            }
            Plp => {
                let v = self.pull(ram);
                self.p = (v | FLAG_U) & !FLAG_B;
            }
            // -- loads / ALU reads ---------------------------
            Lda | Ldx | Ldy | And | Ora | Eor | Adc | Sbc | Cmp | Cpx | Cpy | Bit | Lax
            | Las | Nop => {
                let (v, cr) = if instr == Nop && mode == Imp {
                    (0, false) // implied NOP: no operand at all
                } else {
                    self.read_op(ram, mode)
                };
                if cr && cross_adds {
                    cycles += 1;
                }
                match instr {
                    Lda => {
                        self.a = v;
                        self.set_nz(v);
                    }
                    Ldx => {
                        self.x = v;
                        self.set_nz(v);
                    }
                    Ldy => {
                        self.y = v;
                        self.set_nz(v);
                    }
                    And => {
                        self.a &= v;
                        self.set_nz(self.a);
                    }
                    Ora => {
                        self.a |= v;
                        self.set_nz(self.a);
                    }
                    Eor => {
                        self.a ^= v;
                        self.set_nz(self.a);
                    }
                    Adc => self.op_adc(v),
                    Sbc => self.op_sbc(v),
                    Cmp => {
                        let a = self.a;
                        self.op_cmp(a, v);
                    }
                    Cpx => {
                        let x = self.x;
                        self.op_cmp(x, v);
                    }
                    Cpy => {
                        let y = self.y;
                        self.op_cmp(y, v);
                    }
                    Bit => {
                        self.set_flag(FLAG_Z, self.a & v == 0);
                        self.set_flag(FLAG_N, v & 0x80 != 0);
                        self.set_flag(FLAG_V, v & 0x40 != 0);
                    }
                    Lax => {
                        self.a = v;
                        self.x = v;
                        self.set_nz(v);
                    }
                    Las => {
                        let r = v & self.s;
                        self.a = r;
                        self.x = r;
                        self.s = r;
                        self.set_nz(r);
                    }
                    _ => {} // Nop: operand consumed, nothing else
                }
            }
            // -- immediate-only undocumented -----------------
            Anc => {
                let (v, _) = self.read_op(ram, mode);
                self.a &= v;
                self.set_nz(self.a);
                let n = self.flag(FLAG_N);
                self.set_flag(FLAG_C, n);
            }
            Alr => {
                let (v, _) = self.read_op(ram, mode);
                self.a &= v;
                self.a = self.lsr_val(self.a);
            }
            Arr => {
                let (v, _) = self.read_op(ram, mode);
                let t = self.a & v;
                if self.flag(FLAG_D) {
                    // Decimal-mode ARR, per the public record of
                    // the silicon (and confirmed against the
                    // suite data): rotate right in binary, then
                    // each nibble whose source digit was >= 5
                    // takes a +6 correction, carries dropped.
                    // N and V come from the uncorrected rotate;
                    // C is set when the high source digit >= 5.
                    let cin = if self.flag(FLAG_C) { 1u8 } else { 0u8 };
                    let r_bin = (t >> 1) | (cin << 7);
                    let ah = t >> 4;
                    let al = t & 0x0F;
                    let mut rh = r_bin >> 4;
                    let mut rl = r_bin & 0x0F;
                    if ah >= 5 {
                        rh = (rh + 6) & 0x0F;
                    }
                    if al >= 5 {
                        rl = (rl + 6) & 0x0F;
                    }
                    self.a = (rh << 4) | rl;
                    self.set_flag(FLAG_N, r_bin & 0x80 != 0);
                    self.set_flag(FLAG_Z, r_bin == 0);
                    self.set_flag(FLAG_C, ah >= 5);
                    let vflag = (r_bin & 0x40 != 0) != (r_bin & 0x20 != 0);
                    self.set_flag(FLAG_V, vflag);
                } else {
                    self.a = self.ror_val(t);
                    let r = self.a;
                    self.set_flag(FLAG_C, r & 0x40 != 0);
                    let vflag = (r & 0x40 != 0) != (r & 0x20 != 0);
                    self.set_flag(FLAG_V, vflag);
                }
            }
            Axs => {
                let (v, _) = self.read_op(ram, mode);
                let t = self.a & self.x;
                let r = t.wrapping_sub(v);
                self.set_flag(FLAG_C, t >= v);
                self.x = r;
                self.set_nz(r);
            }
            Xaa => {
                let (v, _) = self.read_op(ram, mode);
                self.a = (self.a | 0xEE) & self.x & v;
                self.set_nz(self.a);
            }
            Lxa => {
                let (v, _) = self.read_op(ram, mode);
                let r = (self.a | 0xEE) & v;
                self.a = r;
                self.x = r;
                self.set_nz(r);
            }
            // -- stores --------------------------------------
            Sta | Stx | Sty | Sax => {
                let (addr, _) = self.addr_of(ram, mode);
                let v = match instr {
                    Sta => self.a,
                    Stx => self.x,
                    Sty => self.y,
                    _ => self.a & self.x, // Sax
                };
                self.mark(addr);
                ram[addr as usize] = v;
            }
            // -- the unstable stores (AHX/SHX/SHY/TAS) -------
            Ahx | Shx | Shy | Tas => {
                // Base and index come apart for these: when the
                // index carries into the high byte, the store
                // lands at an address whose high byte is the
                // stored value itself (documented NMOS behavior).
                let (base, idx) = match (instr, mode) {
                    (Ahx, Izy) => {
                        let zp = self.fetch(ram);
                        (read16_zp(ram, zp), self.y)
                    }
                    (Ahx, Aby) | (Tas, Aby) => (self.fetch16(ram), self.y),
                    (Shx, Aby) => (self.fetch16(ram), self.y),
                    (Shy, Abx) => (self.fetch16(ram), self.x),
                    _ => unreachable!(),
                };
                let h = (base >> 8) as u8;
                let val = match instr {
                    Ahx => self.a & self.x & h.wrapping_add(1),
                    Shx => self.x & h.wrapping_add(1),
                    Shy => self.y & h.wrapping_add(1),
                    _ => {
                        // Tas: S takes A&X, memory takes A&X&(H+1)
                        self.s = self.a & self.x;
                        self.a & self.x & h.wrapping_add(1)
                    }
                };
                let lo = (base & 0xFF).wrapping_add(idx as u16);
                let addr = if lo > 0xFF {
                    ((val as u16) << 8) | (lo & 0xFF)
                } else {
                    base.wrapping_add(idx as u16)
                };
                self.mark(addr);
                ram[addr as usize] = val;
            }
            // -- read-modify-write ---------------------------
            Asl | Rol | Lsr | Ror | Inc | Dec | Slo | Rla | Sre | Rra | Dcp | Isc => {
                if mode == Acc {
                    let v = self.a;
                    self.a = match instr {
                        Asl => self.asl_val(v),
                        Rol => self.rol_val(v),
                        Lsr => self.lsr_val(v),
                        _ => self.ror_val(v),
                    };
                } else {
                    let (addr, _) = self.addr_of(ram, mode);
                    let v = ram[addr as usize];
                    let r = match instr {
                        Asl | Slo => self.asl_val(v),
                        Rol | Rla => self.rol_val(v),
                        Lsr | Sre => self.lsr_val(v),
                        Ror | Rra => self.ror_val(v),
                        Inc | Isc => {
                            let r = v.wrapping_add(1);
                            self.set_nz(r);
                            r
                        }
                        _ => {
                            // Dec | Dcp
                            let r = v.wrapping_sub(1);
                            self.set_nz(r);
                            r
                        }
                    };
                    self.mark(addr);
                    ram[addr as usize] = r;
                    match instr {
                        Slo => {
                            self.a |= r;
                            self.set_nz(self.a);
                        }
                        Rla => {
                            self.a &= r;
                            self.set_nz(self.a);
                        }
                        Sre => {
                            self.a ^= r;
                            self.set_nz(self.a);
                        }
                        Rra => self.op_adc(r),
                        Dcp => {
                            let a = self.a;
                            self.op_cmp(a, r);
                        }
                        Isc => self.op_sbc(r),
                        _ => {}
                    }
                }
            }
            // -- register transfers and increments -----------
            Tax => {
                self.x = self.a;
                self.set_nz(self.x);
            }
            Tay => {
                self.y = self.a;
                self.set_nz(self.y);
            }
            Txa => {
                self.a = self.x;
                self.set_nz(self.a);
            }
            Tya => {
                self.a = self.y;
                self.set_nz(self.a);
            }
            Tsx => {
                self.x = self.s;
                self.set_nz(self.x);
            }
            Txs => {
                self.s = self.x;
            }
            Inx => {
                self.x = self.x.wrapping_add(1);
                self.set_nz(self.x);
            }
            Iny => {
                self.y = self.y.wrapping_add(1);
                self.set_nz(self.y);
            }
            Dex => {
                self.x = self.x.wrapping_sub(1);
                self.set_nz(self.x);
            }
            Dey => {
                self.y = self.y.wrapping_sub(1);
                self.set_nz(self.y);
            }
            // -- flag operations -----------------------------
            Clc => self.set_flag(FLAG_C, false),
            Sec => self.set_flag(FLAG_C, true),
            Cli => self.set_flag(FLAG_I, false),
            Sei => self.set_flag(FLAG_I, true),
            Clv => self.set_flag(FLAG_V, false),
            Cld => self.set_flag(FLAG_D, false),
            Sed => self.set_flag(FLAG_D, true),
            // -- jam -----------------------------------------
            Kil => {
                // The silicon jams re-fetching the same byte:
                // PC stays on the KIL opcode, three cycles, and
                // nothing moves until reset (suite-verified).
                self.pc = self.pc.wrapping_sub(1);
                self.halted = true;
            }
            _ => unreachable!("decode produced an unhandled instruction"),
        }

        self.cycles = self.cycles.wrapping_add(cycles as u64);
        cycles
    }
}

impl Cpu6502 {
    /// Note a write for the recorder's dirty-page map.
    fn mark(&mut self, addr: u16) {
        let page = (addr >> 8) as usize;
        self.dirty[page / 64] |= 1u64 << (page % 64);
        if self.io_tap && (addr & 0xFF00) == 0xC000 {
            self.io_events.push((addr, true));
        }
    }
}

impl Cpu for Cpu6502 {
    fn set_io_tap(&mut self, on: bool) {
        self.io_tap = on;
    }

    fn take_io_events(&mut self) -> Vec<(u16, bool)> {
        std::mem::take(&mut self.io_events)
    }

    /// Execute whole instructions until the cycle budget is
    /// consumed; returns the cycles actually executed (whole
    /// instructions only, so a small overshoot is normal).
    fn run(&mut self, ram: &mut [u8], cycles: u64) -> u64 {
        let mut spent: u64 = 0;
        while spent < cycles && !self.halted {
            spent += self.step(ram) as u64;
        }
        spent
    }

    fn take_dirty_pages(&mut self) -> [u64; 8] {
        let d = self.dirty;
        self.dirty = [0; 8];
        d
    }

    fn snapshot_state(&self) -> Vec<u8> {
        // 20 bytes: a x y s p, pc (LE), cycles (LE), then
        // irq_line, nmi_line, nmi_prev, nmi_pending, halted
        // as 0/1 bytes. Every field that shapes the next
        // instruction is here — a restore resumes exactly.
        let mut v = Vec::with_capacity(20);
        v.extend_from_slice(&[self.a, self.x, self.y, self.s, self.p]);
        v.extend_from_slice(&self.pc.to_le_bytes());
        v.extend_from_slice(&self.cycles.to_le_bytes());
        v.extend_from_slice(&[
            self.irq_line as u8,
            self.nmi_line as u8,
            self.nmi_prev as u8,
            self.nmi_pending as u8,
            self.halted as u8,
        ]);
        v
    }

    fn restore_state(&mut self, state: &[u8]) {
        if state.len() != 20 {
            return;
        }
        self.a = state[0];
        self.x = state[1];
        self.y = state[2];
        self.s = state[3];
        self.p = state[4];
        self.pc = u16::from_le_bytes([state[5], state[6]]);
        self.cycles = u64::from_le_bytes(state[7..15].try_into().unwrap());
        self.irq_line = state[15] != 0;
        self.nmi_line = state[16] != 0;
        self.nmi_prev = state[17] != 0;
        self.nmi_pending = state[18] != 0;
        self.halted = state[19] != 0;
    }

    fn name(&self) -> &'static str {
        "bux 6502 (clean-room, MIT)"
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
    fn clean_room_6502_sums_1_to_255() {
        let mut m = Machine::new(0);
        m.load(0x0600, SUM_PROG);
        m.load(0xFFFC, &[0x00, 0x06]); // reset vector -> $0600
        m.install_cpu6502();
        // One second at the founding clock: 256 KHz = 262,144.
        m.run_cycles(262_144);
        assert_eq!(m.ram()[0x10], 0x80, "sum low byte");
        assert_eq!(m.ram()[0x11], 0x7F, "sum high byte");
        // A second of spinning in the JMP loop changes nothing.
        m.run_cycles(262_144);
        assert_eq!(m.ram()[0x10], 0x80);
        assert_eq!(m.ram()[0x11], 0x7F);
    }
}
