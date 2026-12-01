//! Auxiliary memory — the S1981 memory product.
//!
//! Each machine gains a second 64 KB store alongside
//! its addressable 64 KB (512 KB across the quad, per
//! MODELS.md). A 6502 cannot address it, so it is
//! reached the era's way: a block copier in the device
//! page. Software names a source, a destination, and a
//! length, and issues a command; the host moves the
//! block between main RAM and the aux store, the way
//! DMA block-move hardware did — and the way this box's
//! other devices already behave.
//!
//! The aux store is machine state in full: it persists
//! across reboots (like the SSD image), and neverlost
//! records it — a machine's recorded state is its whole
//! 128 KB, main and aux together, and a jump restores
//! both.
//!
//! Registers (device page):
//!   $DFF1/$DFF2  source offset, low/high
//!   $DFF3/$DFF4  destination offset, low/high
//!   $DFF5/$DFF6  length, low/high
//!   $DFF7        command: 1 = main -> aux, 2 = aux ->
//!                main; the host clears it to 0 when the
//!                move completes. Any command byte is
//!                consumed; other values are no-ops.
//! Offsets are within each 64 KB space; lengths clamp
//! at the spaces' edges.
//!
//! Copyright (c) 2026 Phext, Inc. MIT license.

/// Aux store size per machine: another 64 KB.
pub const AUX_BYTES: usize = 65_536;

pub const AUX_SRC_LO: usize = 0xDFF1;
pub const AUX_SRC_HI: usize = 0xDFF2;
pub const AUX_DST_LO: usize = 0xDFF3;
pub const AUX_DST_HI: usize = 0xDFF4;
pub const AUX_LEN_LO: usize = 0xDFF5;
pub const AUX_LEN_HI: usize = 0xDFF6;
pub const AUX_CMD_ADDR: usize = 0xDFF7;

pub const AUX_CMD_TO_AUX: u8 = 1;
pub const AUX_CMD_TO_MAIN: u8 = 2;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::Machine;
    use crate::RAM_PER_MACHINE;

    fn set(m: &mut Machine, addr: usize, bytes: &[u8]) {
        m.load(addr as u16, bytes);
    }

    fn move_block(m: &mut Machine, cmd: u8, src: u16, dst: u16, len: u16) {
        set(m, AUX_SRC_LO, &src.to_le_bytes());
        set(m, AUX_DST_LO, &dst.to_le_bytes());
        set(m, AUX_LEN_LO, &len.to_le_bytes());
        set(m, AUX_CMD_ADDR, &[cmd]);
        m.run_cycles(300);
        assert_eq!(m.ram()[AUX_CMD_ADDR], 0, "command consumed");
    }

    #[test]
    fn aux_roundtrip_via_copier() {
        let mut m = Machine::with_aux(0);
        let pattern: Vec<u8> = (0..256).map(|i| (i % 251) as u8).collect();
        m.load(0x4000, &pattern);
        move_block(&mut m, AUX_CMD_TO_AUX, 0x4000, 0x1000, 256);
        let aux = &m.ram()[RAM_PER_MACHINE..];
        assert_eq!(&aux[0x1000..0x1100], &pattern[..], "block landed in aux");
        // Main changes underneath; the aux copy is its own.
        m.load(0x4000, &[0u8; 256]);
        move_block(&mut m, AUX_CMD_TO_MAIN, 0x1000, 0x5000, 256);
        assert_eq!(&m.ram()[0x5000..0x5100], &pattern[..], "and back again");
    }

    #[test]
    fn aux_length_clamps_at_edges() {
        let mut m = Machine::with_aux(0);
        let pattern = [0xABu8; 256];
        m.load(0xFF00, &pattern);
        // Asking for 64 KB from $FF00 must move only the
        // 256 bytes that exist — no panic, no wrap.
        move_block(&mut m, AUX_CMD_TO_AUX, 0xFF00, 0x0000, 0xFFFF);
        let aux = &m.ram()[RAM_PER_MACHINE..];
        assert_eq!(&aux[0..256], &pattern[..]);
        assert_eq!(aux[256], 0, "nothing past the clamp");
    }

    #[test]
    fn aux_persists_across_reboot() {
        let mut m = Machine::with_aux(0);
        m.reboot_with(crate::monitor::MONITOR_IMAGE, 0xE000);
        let pattern = [0x5Au8; 64];
        m.load(0x4000, &pattern);
        move_block(&mut m, AUX_CMD_TO_AUX, 0x4000, 0x2000, 64);
        m.reboot_with(crate::monitor::MONITOR_IMAGE, 0xE000);
        let aux = &m.ram()[RAM_PER_MACHINE..];
        assert_eq!(&aux[0x2000..0x2040], &pattern[..], "aux survives reboot");
    }
}
