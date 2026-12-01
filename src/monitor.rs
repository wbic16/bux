//! The Phext, Inc. ROM — our clean-room monitor, the shipped
//! firmware every Bux machine boots by default.
//!
//! Written from scratch for Bux (6502 assembly in
//! `monitor/monitor.asm`, assembled by `tools/build_monitor.py`;
//! the assembled image is committed at `assets/monitor.bin` and
//! embedded here). It draws its own text into the machine's
//! framebuffer with its own font, reads the keyboard register,
//! and offers examine / deposit / run / help / cls.
//!
//! Memory map and command summary: see `monitor/monitor.asm`
//! and the project README. No borrowed firmware: every byte of
//! this ROM is ours.
//!
//! Copyright (c) 2026 Phext, Inc.

/// Address the ROM image is loaded at. The image spans
/// $E000-$FFFF and carries the reset vector at its top.
pub const MONITOR_LOAD_ADDR: u16 = 0xE000;

/// The assembled Phext, Inc. ROM (8 KB).
pub const MONITOR_IMAGE: &[u8] = include_bytes!("../assets/monitor.bin");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::Machine;

    #[test]
    fn rom_image_is_8k_with_reset_vector_home() {
        assert_eq!(MONITOR_IMAGE.len(), 8192);
        // Vectors live at $FFFA-$FFFF = the last 6 image bytes:
        // NMI, RESET, IRQ. RESET must point at $E000 (image base).
        let n = MONITOR_IMAGE.len();
        let reset = MONITOR_IMAGE[n - 4] as u16 | (MONITOR_IMAGE[n - 3] as u16) << 8;
        assert_eq!(reset, MONITOR_LOAD_ADDR);
    }

    #[test]
    fn phext_rom_boots_and_draws_its_banner() {
        let mut m = Machine::new(0);
        m.load(MONITOR_LOAD_ADDR, MONITOR_IMAGE);
        m.install_cpu6502();
        // Boot cost is dominated by the framebuffer clear
        // (~600K cycles); three machine-seconds is comfortable.
        m.run_cycles(3 * crate::CPU_HZ);
        let fb = m.screen();
        let lit = fb.iter().filter(|&&p| p > 0).count();
        assert!(
            lit > 400,
            "banner should light hundreds of pixels, got {lit}"
        );
        assert!(
            lit < 4000,
            "only the banner should be lit on a cleared screen, got {lit}"
        );
        // The text shadow's first row holds the banner's first line.
        let shadow = &m.ram()[0xD400..0xD400 + 40];
        assert_eq!(&shadow[..15], b"PHEXT, INC. ROM");
    }

    #[test]
    fn phext_rom_echoes_typed_keys() {
        let mut m = Machine::new(0);
        m.load(MONITOR_LOAD_ADDR, MONITOR_IMAGE);
        m.install_cpu6502();
        m.run_cycles(3 * crate::CPU_HZ);
        m.key_input(b'A');
        m.run_cycles(crate::CPU_HZ / 10);
        let shadow = &m.ram()[0xD400..0xD400 + 24 * 40];
        assert!(
            shadow.iter().any(|&b| b == b'A'),
            "typed A should be echoed into the text shadow"
        );
    }

    // Regression (EE 1868, Will 2026-12-01): RAM powers up as
    // a 0xEA NOP sled, and 0xEA at the keyboard register
    // $DFF0 has bit 7 set — the monitor read it as a phantom
    // 'J' keypress, so every machine booted with J already
    // typed and HELP ran as "JHELP" -> "?". Pixel counts
    // could not see it; this test reads the text shadow.
    // The boot line must be exactly empty.
    #[test]
    fn boot_line_is_empty_no_phantom_key() {
        let mut m = Machine::new(0);
        m.load(MONITOR_LOAD_ADDR, MONITOR_IMAGE);
        m.install_cpu6502();
        m.run_cycles(15 * crate::CPU_HZ);
        let ram = m.ram();
        assert_eq!(
            ram[crate::machine::KBD_ADDR], 0,
            "keyboard register must idle clear"
        );
        let shadow = &ram[0xD400..0xD400 + 24 * 40];
        let row = |r: usize| &shadow[r * 40..r * 40 + 40];
        assert_eq!(&row(5)[..6], b"READY.");
        assert_eq!(&row(6)[..2], b"> ");
        assert_eq!(row(6)[2], 0, "phantom byte echoed at the boot prompt");
        assert_eq!(ram[0x1B], 0, "LINELEN must be 0 at the boot prompt");
    }

    // Regression (EE 1868, second half): keys sent in a
    // burst — all of them before the machine runs again —
    // must all arrive, in order. The old 1-deep latch
    // overwrote them (H, E, L lost; only P survived).
    #[test]
    fn burst_keys_are_never_lost() {
        let mut m = Machine::new(0);
        m.load(MONITOR_LOAD_ADDR, MONITOR_IMAGE);
        m.install_cpu6502();
        m.run_cycles(15 * crate::CPU_HZ);
        for &b in b"HELP\r" {
            m.key_input(b);
        }
        m.run_cycles(2 * crate::CPU_HZ);
        let shadow = &m.ram()[0xD400..0xD400 + 24 * 40];
        let text: String = shadow
            .iter()
            .map(|&b| {
                if (0x20..0x7F).contains(&b) {
                    b as char
                } else {
                    '\n'
                }
            })
            .collect();
        assert!(
            text.contains("HELP - THIS TEXT"),
            "HELP must answer with its text, got:\n{text}"
        );
        assert!(
            !text.contains("JHELP"),
            "the line must not be polluted, got:\n{text}"
        );
    }
}
