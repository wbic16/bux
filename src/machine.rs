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

    /// Pages (256-byte) this CPU wrote since the last
    /// call, as a 512-bit map over the recorded state.
    /// The default claims every page — always safe; a
    /// core that tracks its writes (the clean-room 6502
    /// does) lets the recorder diff only what changed.
    fn take_dirty_pages(&mut self) -> [u64; 8] {
        [u64::MAX; 8]
    }

    /// Enable/disable the I/O tap: while enabled, the
    /// core records every access it makes to the $C0xx
    /// page as (address, is_write) for the host to drain
    /// with take_io_events. Observation only — execution
    /// is identical either way. Default: unsupported.
    fn set_io_tap(&mut self, _on: bool) {}

    /// Drain the I/O tap's recorded accesses.
    fn take_io_events(&mut self) -> Vec<(u16, bool)> {
        Vec::new()
    }
    /// CPU name for status reports.
    fn name(&self) -> &'static str;
    /// Serialize the CPU's full execution state (registers,
    /// program counter, internal latches) for the state
    /// store. A core that cannot snapshot returns an empty
    /// vec; restoring an empty snapshot is a no-op.
    fn snapshot_state(&self) -> Vec<u8> {
        Vec::new()
    }
    /// Restore a state produced by `snapshot_state`.
    fn restore_state(&mut self, _state: &[u8]) {}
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
    fn snapshot_state(&self) -> Vec<u8> {
        self.pc.to_le_bytes().to_vec()
    }
    fn restore_state(&mut self, state: &[u8]) {
        if state.len() == 2 {
            self.pc = u16::from_le_bytes([state[0], state[1]]);
        }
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
    /// The Disk II drive (real-image line).
    pub disk2: crate::disk2::Disk2,
    /// Host-side frame for the compat profile: the
    /// Apple text page is rendered here, NOT into guest
    /// RAM — the Bux framebuffer span ($0200-$D400) is
    /// ordinary RAM to Apple software (the boot sector
    /// loads at $0800, inside it).
    pub compat_fb: Vec<u8>,
    /// Apple-compat profile: while true, the $C0xx
    /// page is live hardware (Disk II latch + tap,
    /// keyboard at $C000, text page rendered).
    pub compat: bool,
    /// The S1977 SSD (8 MB @ 256 KB/s); persists across
    /// reboots, like any disk.
    pub ssd: crate::ssd::Ssd,
    ssd_xfer: Option<crate::ssd::Xfer>,
    flp_xfer: Option<crate::floppy::FXfer>,
    /// Aperture link queues (see crate::net): bytes that
    /// arrived from the wire, bytes armed and crossing,
    /// bytes that have fully crossed to the far end.
    net_inbox: std::collections::VecDeque<u8>,
    net_txq: std::collections::VecDeque<u8>,
    net_outbox: std::collections::VecDeque<u8>,
    net_next_rx: u64,
    net_next_tx: u64,
    net_rx_rem: u64,
    net_tx_rem: u64,
    /// Pages the host side wrote (device syncs, loads),
    /// same map as the Cpu's dirty pages.
    dirty_host: [u64; 8],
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
        // Addressable RAM is a NOP sled; the aux store
        // above it starts blank. The core's u16 addresses
        // can only ever reach the first 64 KB — the aux
        // half is the copier's, by construction.
        let mut ram = vec![0xEA; RAM_PER_MACHINE + crate::AUX_PER_MACHINE];
        ram[RAM_PER_MACHINE..].fill(0);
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
            disk2: crate::disk2::Disk2::new(),
            compat_fb: vec![0; SCREEN_W * SCREEN_H],
            compat: false,
            ssd: crate::ssd::Ssd::blank(),
            ssd_xfer: None,
            flp_xfer: None,
            net_inbox: std::collections::VecDeque::new(),
            net_txq: std::collections::VecDeque::new(),
            net_outbox: std::collections::VecDeque::new(),
            net_next_rx: 0,
            net_next_tx: 0,
            net_rx_rem: 0,
            net_tx_rem: 0,
            dirty_host: [0; 8],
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
        self.mark_dirty_range(start, bytes.len());
        self.ram[start..start + bytes.len()].copy_from_slice(bytes);
    }

    /// Install our own clean-room 6502 core (MIT), reset
    /// against this machine's RAM (vector at $FFFC).
    pub fn install_cpu6502(&mut self) {
        let mut cpu = crate::cpu6502::Cpu6502::new();
        cpu.reset(&self.ram);
        self.cpu = Box::new(cpu);
    }

    /// A machine with the full aux store fitted (the
    /// S1981 configuration), whatever the current model
    /// year's geometry is. The addressable half carries
    /// over; the aux half starts blank.
    pub fn with_aux(id: usize) -> Self {
        let mut m = Self::new(id);
        let mut ram = vec![0xEA; RAM_PER_MACHINE + crate::aux::AUX_BYTES];
        ram[..m.ram.len()].copy_from_slice(&m.ram);
        ram[RAM_PER_MACHINE..].fill(0);
        m.ram = ram;
        m.dirty_host = [u64::MAX; 8];
        m
    }

    /// Pages written since the last call, across the CPU
    /// and the host side, as a 512-bit map over the
    /// recorded state. The device pages ($DC00-$DFFF:
    /// SSD buffer, text shadow tail, device registers)
    /// are host-serviced every slice and always claimed.
    pub fn take_dirty_pages(&mut self) -> [u64; 8] {
        let mut d = self.cpu.take_dirty_pages();
        for i in 0..8 {
            d[i] |= self.dirty_host[i];
        }
        self.dirty_host = [0; 8];
        for page in [220usize, 221, 223] {
            d[page / 64] |= 1u64 << (page % 64);
        }
        d
    }

    fn mark_dirty(&mut self, addr: usize) {
        let page = addr / 256;
        if page < 512 {
            self.dirty_host[page / 64] |= 1u64 << (page % 64);
        }
    }

    fn mark_dirty_range(&mut self, start: usize, len: usize) {
        if len == 0 {
            return;
        }
        let first = start / 256;
        let last = (start + len - 1) / 256;
        for page in first..=last {
            self.mark_dirty(page * 256);
        }
    }

    /// Cold-reboot with a boot image: fresh NOP-sled RAM with
    /// a dark framebuffer, the image loaded at `load_addr`,
    /// the clean-room 6502 installed and reset against it
    /// (its reset vector comes from the image's top). This is
    /// how the Phext, Inc. ROM boots, and how a user-imported
    /// ROM replaces it.
    pub fn reboot_with(&mut self, image: &[u8], load_addr: u16) {
        // The aux store persists across reboot, like the
        // SSD image; only the addressable half resets.
        // The machine keeps its own fitted size, whatever
        // the current model year's geometry is.
        let aux = self.ram[RAM_PER_MACHINE..].to_vec();
        let total = self.ram.len();
        self.ram = vec![0xEA; total];
        self.ram[RAM_PER_MACHINE..].copy_from_slice(&aux);
        for px in &mut self.ram[FB_ADDR..FB_ADDR + SCREEN_W * SCREEN_H] {
            *px = 0;
        }
        zero_workspace(&mut self.ram);
        self.load(load_addr, image);
        self.compat = false;
        self.disk2.motor_on = false;
        self.install_cpu6502();
        self.cycles = 0;
        self.key_queue.clear();
        // A reboot cancels any in-flight SSD transfer (the
        // command register was just zeroed with the
        // workspace); the drive image itself persists.
        self.ssd_xfer = None;
        self.flp_xfer = None;
        // The link resets with the machine: queues drain,
        // spacing timers restart.
        self.net_inbox.clear();
        self.net_txq.clear();
        self.net_outbox.clear();
        self.net_next_rx = 0;
        self.net_next_tx = 0;
        self.net_rx_rem = 0;
        self.net_tx_rem = 0;
        self.dirty_host = [u64::MAX; 8];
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
            let slice = if self.compat {
                remaining.min(4)
            } else {
                remaining.min(256)
            };
            self.ssd_sync(slice);
            self.flp_sync(slice);
            self.net_sync();
            self.aux_sync();
            let kbd = if self.compat { 0xC000 } else { KBD_ADDR };
            if self.ram[kbd] & 0x80 == 0 {
                if let Some(b) = self.key_queue.pop_front() {
                    self.ram[kbd] = b | 0x80;
                }
            }
            let consumed = self.cpu.run(&mut self.ram, slice);
            if consumed == 0 {
                break;
            }
            self.cycles += consumed;
            if self.compat {
                self.compat_sync();
            }
            remaining -= consumed.min(remaining);
        }
        if self.compat {
            self.render_text_page();
        }
    }

    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// The CPU's serialized execution state, for the
    /// state store.
    pub fn cpu_snapshot(&self) -> Vec<u8> {
        self.cpu.snapshot_state()
    }

    /// Restore a machine state wholesale — RAM bytes, CPU
    /// state, and the cycle count. This is the neverlost
    /// jump: the machine resumes from exactly this state.
    pub fn restore_state(&mut self, ram: &[u8], cpu_state: &[u8], cycles: u64) {
        self.ram[..ram.len()].copy_from_slice(ram);
        self.dirty_host = [u64::MAX; 8];
        self.cpu.restore_state(cpu_state);
        self.cycles = cycles;
    }

    /// A byte arrives from the wire (the host/lab side of
    /// the Aperture link). It becomes visible to the
    /// machine at the link rate, via NET_RX.
    pub fn net_input(&mut self, byte: u8) {
        self.net_inbox.push_back(byte);
    }

    /// Collect a byte that has fully crossed the link to
    /// the far end, if one has.
    pub fn take_output(&mut self) -> Option<u8> {
        self.net_outbox.pop_front()
    }

    /// Aperture link sync, run between execution slices:
    /// collect an armed transmit, drain the crossing queue
    /// at one byte per 2,048 cycles, and deposit the next
    /// arrived byte into NET_RX at the same rate.
    fn net_sync(&mut self) {
        use crate::net::*;
        if self.ram[NET_TX_CTRL] != 0 {
            let b = self.ram[NET_TX_DATA];
            self.net_txq.push_back(b);
            self.ram[NET_TX_CTRL] = 0;
        }
        if self.cycles >= self.net_next_tx {
            if let Some(b) = self.net_txq.pop_front() {
                self.net_outbox.push_back(b);
                self.net_next_tx = self.cycles + net_spacing(&mut self.net_tx_rem);
            }
        }
        if self.ram[NET_RX_ADDR] & 0x80 == 0 && self.cycles >= self.net_next_rx {
            if let Some(b) = self.net_inbox.pop_front() {
                self.ram[NET_RX_ADDR] = b | 0x80;
                self.net_next_rx = self.cycles + net_spacing(&mut self.net_rx_rem);
            }
        }
    }

    /// Advance the SSD by up to `cycle_budget` bytes (the
    /// device moves one byte per machine cycle — 256 KB/s
    /// at the founding clock). Starts a transfer when the
    /// command register holds READ/WRITE and none is in
    /// flight; clears the register when the sector lands.
    /// Auxiliary memory copier sync (S1981): a command
    /// byte at AUX_CMD_ADDR moves a block between main
    /// RAM and the aux store at host speed. Any command
    /// byte is consumed; 1 and 2 act, others are no-ops.
    /// Lengths clamp at the edges of the two spaces.
    fn aux_sync(&mut self) {
        use crate::aux::*;
        let cmd = self.ram[AUX_CMD_ADDR];
        if cmd == 0 {
            return;
        }
        self.ram[AUX_CMD_ADDR] = 0;
        if cmd != AUX_CMD_TO_AUX && cmd != AUX_CMD_TO_MAIN {
            return;
        }
        let src = (self.ram[AUX_SRC_LO] as usize) | (self.ram[AUX_SRC_HI] as usize) << 8;
        let dst = (self.ram[AUX_DST_LO] as usize) | (self.ram[AUX_DST_HI] as usize) << 8;
        let len = (self.ram[AUX_LEN_LO] as usize) | (self.ram[AUX_LEN_HI] as usize) << 8;
        let n = len
            .min(RAM_PER_MACHINE - src.min(RAM_PER_MACHINE))
            .min(RAM_PER_MACHINE - dst.min(RAM_PER_MACHINE));
        if n == 0 {
            return;
        }
        if cmd == AUX_CMD_TO_AUX {
            self.mark_dirty_range(RAM_PER_MACHINE + dst, n);
        } else {
            self.mark_dirty_range(dst, n);
        }
        let (main, aux) = self.ram.split_at_mut(RAM_PER_MACHINE);
        if cmd == AUX_CMD_TO_AUX {
            aux[dst..dst + n].copy_from_slice(&main[src..src + n]);
        } else {
            main[dst..dst + n].copy_from_slice(&aux[src..src + n]);
        }
    }

    /// Insert a floppy image into the drive. The image
    /// must be 1..=1,228,800 bytes (the era-authentic
    /// container); shorter images are zero-padded to the
    /// full 1.2 MB, as a partially-written disk reads.
    /// Returns false, changing nothing, on rejection.
    pub fn insert_disk(&mut self, image: &[u8]) -> bool {
        if image.is_empty() || image.len() > crate::floppy::FLOPPY_BYTES {
            return false;
        }
        let mut img = vec![0u8; crate::floppy::FLOPPY_BYTES];
        img[..image.len()].copy_from_slice(image);
        self.drive.image = img;
        self.flp_xfer = None;
        true
    }

    /// Boot from the inserted disk, per the Bux disk-boot
    /// standard (see crate::floppy): sector 0 is copied to
    /// $0800, the reset vector is pointed at $0800, and
    /// the machine cold-resets into it. The boot image
    /// stays resident above; the drive image persists.
    /// Returns false, changing nothing, when the inserted
    /// image is blank (all zeros — nothing to boot).
    /// Hot-plug an SSD image: the bytes land in the
    /// machine's SSD (zero-padded to the full 10 MB),
    /// replacing whatever was there. The machine keeps
    /// running; the SSD persists across reboots, as a
    /// disk does. Rejects empty images and anything over
    /// the drive's capacity.
    pub fn insert_ssd(&mut self, image: &[u8]) -> bool {
        if image.is_empty() || image.len() > crate::ssd::SSD_BYTES {
            return false;
        }
        let mut img = vec![0u8; crate::ssd::SSD_BYTES];
        img[..image.len()].copy_from_slice(image);
        self.ssd.image = img;
        self.ssd_xfer = None;
        true
    }

    /// Boot from the SSD: the Bux disk-boot standard,
    /// sourced from the SSD — sector 0 to $0800, reset
    /// vector redirected, cold reset. Refuses a blank
    /// SSD. The floppy and the Disk II image stay
    /// inserted; only the boot source changes.
    pub fn boot_ssd(&mut self) -> bool {
        use crate::floppy::{BOOT_ADDR, SECTOR};
        if self.ssd.image.iter().all(|&b| b == 0) {
            return false;
        }
        zero_workspace(&mut self.ram);
        let sector: Vec<u8> = self.ssd.image[..SECTOR].to_vec();
        self.load(BOOT_ADDR as u16, &sector);
        self.ram[0xFFFC] = (BOOT_ADDR & 0xFF) as u8;
        self.ram[0xFFFD] = (BOOT_ADDR >> 8) as u8;
        self.compat = false;
        self.disk2.motor_on = false;
        self.install_cpu6502();
        self.cycles = 0;
        self.key_queue.clear();
        self.ssd_xfer = None;
        self.flp_xfer = None;
        self.net_inbox.clear();
        self.net_txq.clear();
        self.net_outbox.clear();
        self.net_next_rx = 0;
        self.net_next_tx = 0;
        self.net_rx_rem = 0;
        self.net_tx_rem = 0;
        self.dirty_host = [u64::MAX; 8];
        true
    }

    pub fn boot_disk(&mut self) -> bool {
        use crate::floppy::{BOOT_ADDR, SECTOR};
        if self.drive.image.iter().all(|&b| b == 0) {
            return false;
        }
        zero_workspace(&mut self.ram);
        let sector: Vec<u8> = self.drive.image[..SECTOR].to_vec();
        self.load(BOOT_ADDR as u16, &sector);
        self.ram[0xFFFC] = (BOOT_ADDR & 0xFF) as u8;
        self.ram[0xFFFD] = (BOOT_ADDR >> 8) as u8;
        self.compat = false;
        self.disk2.motor_on = false;
        self.install_cpu6502();
        self.cycles = 0;
        self.key_queue.clear();
        self.ssd_xfer = None;
        self.flp_xfer = None;
        self.net_inbox.clear();
        self.net_txq.clear();
        self.net_outbox.clear();
        self.net_next_rx = 0;
        self.net_next_tx = 0;
        self.net_rx_rem = 0;
        self.net_tx_rem = 0;
        self.dirty_host = [u64::MAX; 8];
        true
    }

    /// Insert a real-format disk image (.dsk, exactly
    /// 143,360 bytes) into the Disk II drive.
    pub fn insert_disk2(&mut self, image: &[u8]) -> bool {
        self.disk2.insert(image)
    }

    /// Boot a real-format image the way the hardware
    /// would: the card firmware goes in at $C600, the
    /// reset vector points at it, the compat profile
    /// turns the $C0xx page into live hardware, and the
    /// firmware does the rest — motor, recalibration,
    /// sector 0 to $0800, jump. Returns false (changing
    /// nothing) for a wrong-sized image.
    pub fn boot_real(&mut self, image: &[u8]) -> bool {
        if !self.disk2.insert(image) {
            return false;
        }
        zero_workspace(&mut self.ram);
        for b in &mut self.ram[0x0400..0x0800] {
            *b = 0xA0;
        }
        self.ram[0xC600..0xC600 + 512]
            .copy_from_slice(crate::disk2::DISK2_BOOT_IMAGE);
        self.ram[0xFFFC] = 0x00;
        self.ram[0xFFFD] = 0xC6;
        self.compat = true;
        self.install_cpu6502();
        self.cpu.set_io_tap(true);
        self.cycles = 0;
        self.key_queue.clear();
        self.ssd_xfer = None;
        self.flp_xfer = None;
        self.dirty_host = [u64::MAX; 8];
        self.compat_sync();
        true
    }

    /// Per-slice compat housekeeping: drain the I/O
    /// tap into the drive (stepper, motor) and the
    /// keyboard strobe, then refresh the $C0EC read
    /// latch for the next slice.
    fn compat_sync(&mut self) {
        let events = self.cpu.take_io_events();
        for (addr, _write) in events {
            match addr {
                0xC0E0..=0xC0EF => self.disk2.io(addr, _write, self.cycles),
                0xC010 => {
                    self.ram[0xC000] &= 0x7F;
                }
                _ => {}
            }
        }
        self.ram[0xC0EC] = self.disk2.byte_at(self.cycles);
    }

    /// Render the Apple text page ($0400-$07FF, with
    /// its interleaved line layout) into the
    /// framebuffer using the monitor's own font: 40
    /// columns of 7x8 cells map exactly onto the
    /// 280x192 screen. Called per frame by the host
    /// while the compat profile is active.
    pub fn render_text_page(&mut self) {
        if !self.compat {
            return;
        }
        let w = SCREEN_W;
        for b in &mut self.compat_fb[..w * SCREEN_H] {
            *b = 0;
        }
        for row in 0..24 {
            let line = 0x0400 + (row & 7) * 128 + (row >> 3) * 40;
            for col in 0..40 {
                let ch = self.ram[line + col];
                let mut g = (ch & 0x7F) as usize;
                if g < 0x20 {
                    g += 0x40;
                }
                if !(0x20..=0x5F).contains(&g) {
                    continue;
                }
                let glyph = crate::textfont::FONT[g - 0x20];
                for y in 0..7 {
                    let bits = glyph[y];
                    if bits == 0 {
                        continue;
                    }
                    let py = row * 8 + y;
                    for x in 0..6 {
                        if (bits >> (5 - x)) & 1 == 1 {
                            self.compat_fb[py * w + col * 7 + x] = 0xFF;
                        }
                    }
                }
            }
        }
    }

    fn flp_sync(&mut self, cycle_budget: u64) {
        use crate::floppy::*;
        if self.flp_xfer.is_none() {
            let cmd = self.ram[FLP_CMD_ADDR];
            if cmd == FLP_CMD_READ || cmd == FLP_CMD_WRITE {
                let addr = (self.ram[FLP_ADDR_LO] as usize)
                    | (self.ram[FLP_ADDR_MID] as usize) << 8
                    | (self.ram[FLP_ADDR_HI] as usize) << 16;
                self.flp_xfer = Some(FXfer {
                    addr: addr & !(SECTOR - 1),
                    write: cmd == FLP_CMD_WRITE,
                    moved: 0,
                    frac: 0,
                });
            }
        }
        if let Some(mut x) = self.flp_xfer.take() {
            let room = FLOPPY_BYTES.saturating_sub(x.addr + x.moved);
            let credit = cycle_budget * FLP_BYTES_PER_SEC + x.frac;
            let adv = credit / crate::CPU_HZ;
            x.frac = credit % crate::CPU_HZ;
            let n = (adv as usize).min(SECTOR - x.moved).min(room);
            if n > 0 {
                if x.write {
                    self.drive.image[x.addr + x.moved..x.addr + x.moved + n]
                        .copy_from_slice(&self.ram[FLP_BUF + x.moved..FLP_BUF + x.moved + n]);
                } else {
                    self.ram[FLP_BUF + x.moved..FLP_BUF + x.moved + n]
                        .copy_from_slice(&self.drive.image[x.addr + x.moved..x.addr + x.moved + n]);
                }
                x.moved += n;
            }
            if x.moved >= SECTOR || x.addr + x.moved >= FLOPPY_BYTES {
                self.ram[FLP_CMD_ADDR] = 0;
            } else {
                self.flp_xfer = Some(x);
            }
        }
    }

    fn ssd_sync(&mut self, cycle_budget: u64) {
        use crate::ssd::*;
        if self.ssd_xfer.is_none() {
            let cmd = self.ram[SSD_CMD_ADDR];
            if cmd == SSD_CMD_READ || cmd == SSD_CMD_WRITE {
                let addr = (self.ram[SSD_ADDR_LO] as usize)
                    | (self.ram[SSD_ADDR_MID] as usize) << 8
                    | (self.ram[SSD_ADDR_HI] as usize) << 16;
                self.ssd_xfer = Some(Xfer {
                    addr: addr & !(SECTOR - 1),
                    write: cmd == SSD_CMD_WRITE,
                    moved: 0,
                    frac: 0,
                });
            }
        }
        if let Some(mut x) = self.ssd_xfer.take() {
            let room = SSD_BYTES.saturating_sub(x.addr + x.moved);
            let credit = cycle_budget * SSD_BYTES_PER_SEC + x.frac;
            let adv = credit / crate::CPU_HZ;
            x.frac = credit % crate::CPU_HZ;
            let n = (adv as usize).min(SECTOR - x.moved).min(room);
            if n > 0 {
                if x.write {
                    self.ssd.image[x.addr + x.moved..x.addr + x.moved + n]
                        .copy_from_slice(&self.ram[SSD_BUF + x.moved..SSD_BUF + x.moved + n]);
                } else {
                    self.ram[SSD_BUF + x.moved..SSD_BUF + x.moved + n]
                        .copy_from_slice(&self.ssd.image[x.addr + x.moved..x.addr + x.moved + n]);
                }
                x.moved += n;
            }
            if x.moved >= SECTOR || x.addr + x.moved >= SSD_BYTES {
                self.ram[SSD_CMD_ADDR] = 0;
            } else {
                self.ssd_xfer = Some(x);
            }
        }
    }

    /// The framebuffer: a window into RAM at FB_ADDR. What
    /// the machine's software draws is what the host blits.
    pub fn screen(&self) -> &[u8] {
        if self.compat {
            &self.compat_fb
        } else {
            &self.ram[FB_ADDR..FB_ADDR + SCREEN_W * SCREEN_H]
        }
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
    // The Aperture link contract, transmit side: three
    // bytes armed back-to-back cross one per 2,048 cycles,
    // in order — never faster, however the host chunks runs.
    #[test]
    fn net_tx_crosses_at_link_rate() {
        use crate::net::*;
        let mut m = Machine::new(0);
        for &b in b"ABC" {
            m.ram[NET_TX_DATA] = b;
            m.ram[NET_TX_CTRL] = 1;
            m.run_cycles(256);
            assert_eq!(m.ram[NET_TX_CTRL], 0, "host collects the armed byte");
        }
        assert_eq!(m.take_output(), Some(b'A'), "first byte crosses at once");
        assert_eq!(m.take_output(), None, "second byte still on the wire");
        m.run_cycles(6666);
        assert_eq!(m.take_output(), Some(b'B'));
        assert_eq!(m.take_output(), None);
        m.run_cycles(6667);
        assert_eq!(m.take_output(), Some(b'C'));
        assert_eq!(m.take_output(), None);
    }

    // Receive side: arrived bytes surface in NET_RX one
    // per ~6,667 cycles (150 B/s at the S1982 clock),
    // strobe set, in order.
    #[test]
    fn net_rx_arrives_at_link_rate() {
        use crate::net::*;
        let mut m = Machine::new(0);
        m.net_input(b'x');
        m.net_input(b'y');
        m.run_cycles(256);
        assert_eq!(m.ram[NET_RX_ADDR], b'x' | 0x80, "first byte deposited");
        m.ram[NET_RX_ADDR] = 0; // software clears the strobe
        m.run_cycles(4096);
        assert_eq!(m.ram[NET_RX_ADDR], 0, "second byte cannot arrive early");
        m.run_cycles(4096);
        assert_eq!(m.ram[NET_RX_ADDR], b'y' | 0x80, "second byte at rate");
    }

    #[test]
    fn ssd_capacity_is_10mb() {
        assert_eq!(crate::ssd::SSD_BYTES, 10_485_760);
        assert_eq!(crate::ssd::Ssd::blank().image.len(), 10_485_760);
    }

    // The S1977 SSD contract: a 512-byte sector round-trips
    // through the buffer, and the rate is real — at 1 byte
    // per cycle the command register is still busy after
    // 256 cycles and clears at 512.
    #[test]
    fn ssd_sector_roundtrip_at_rate() {
        use crate::ssd::*;
        let mut m = Machine::new(0);
        for i in 0..SECTOR {
            m.ram[SSD_BUF + i] = (i % 251) as u8;
        }
        m.ram[SSD_ADDR_LO] = 0;
        m.ram[SSD_ADDR_MID] = 0;
        m.ram[SSD_ADDR_HI] = 0;
        m.ram[SSD_CMD_ADDR] = SSD_CMD_WRITE;
        m.run_cycles(512);
        assert_ne!(
            m.ram[SSD_CMD_ADDR], 0,
            "a sector cannot land in 512 cycles at 614,400 B/s on a 1 MHz clock"
        );
        m.run_cycles(512);
        assert_eq!(m.ram[SSD_CMD_ADDR], 0, "write completes by 1,024 cycles (833 exact)");
        assert_eq!(m.ssd.image[0], 0);
        assert_eq!(m.ssd.image[250], 250);
        assert_eq!(m.ssd.image[251], 0);
        for i in 0..SECTOR {
            m.ram[SSD_BUF + i] = 0;
        }
        m.ram[SSD_CMD_ADDR] = SSD_CMD_READ;
        m.run_cycles(1024);
        assert_eq!(m.ram[SSD_CMD_ADDR], 0, "read completes by 1,024 cycles (833 exact)");
        for i in 0..SECTOR {
            assert_eq!(m.ram[SSD_BUF + i], (i % 251) as u8, "byte {i}");
        }
    }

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
        assert_eq!(Machine::new(1).ram().len(), 64 * 1024 + crate::AUX_PER_MACHINE);
    }
}

#[cfg(test)]
mod floppy_tests {
    use super::*;
    use crate::floppy::*;
    use crate::floppy::FLOPPY_BYTES;

    #[test]
    fn floppy_sector_roundtrip_at_rate() {
        let mut m = Machine::new(0);
        // Distinctive bytes in the buffer, address 512
        // (sector 1), write, then read back elsewhere.
        for i in 0..SECTOR {
            m.ram[FLP_BUF + i] = (i as u8) ^ 0x5A;
        }
        m.ram[FLP_ADDR_LO] = 0x00;
        m.ram[FLP_ADDR_MID] = 0x02;
        m.ram[FLP_ADDR_HI] = 0x00;
        m.ram[FLP_CMD_ADDR] = FLP_CMD_WRITE;
        m.run_cycles(30_000);
        assert_eq!(m.ram[FLP_CMD_ADDR], 0, "write completes at the device rate");
        assert_eq!(m.drive.image[512 + 7], 7u8 ^ 0x5A);
        for i in 0..SECTOR {
            m.ram[FLP_BUF + i] = 0;
        }
        m.ram[FLP_CMD_ADDR] = FLP_CMD_READ;
        m.run_cycles(30_000);
        assert_eq!(m.ram[FLP_CMD_ADDR], 0, "read completes at the device rate");
        assert_eq!(m.ram[FLP_BUF + 7], 7u8 ^ 0x5A);
        assert_eq!(m.ram[FLP_BUF + 511], (511u16 as u8) ^ 0x5A);
    }

    #[test]
    fn insert_disk_enforces_the_container_limit() {
        let mut m = Machine::new(0);
        assert!(!m.insert_disk(&[]));
        assert!(!m.insert_disk(&vec![1u8; FLOPPY_BYTES + 1]));
        assert!(m.insert_disk(&vec![1u8; 512]));
        assert_eq!(m.drive.image.len(), FLOPPY_BYTES);
        assert_eq!(m.drive.image[0], 1);
        assert_eq!(m.drive.image[512], 0, "short images zero-pad");
    }

    #[test]
    fn boot_disk_runs_sector_zero() {
        let mut m = Machine::new(0);
        // LDA #$42; STA $D400; JMP $0805 (spin). The text
        // shadow's first cell becomes 'B' — sector 0 ran.
        let mut img = vec![0u8; FLOPPY_BYTES];
        img[..8].copy_from_slice(&[0xA9, 0x42, 0x8D, 0x00, 0xD4, 0x4C, 0x05, 0x08]);
        assert!(m.insert_disk(&img));
        assert!(m.boot_disk());
        m.run_cycles(10_000);
        assert_eq!(m.ram[0xD400], 0x42, "the boot sector executed");
    }

    #[test]
    fn the_demo_disk_boots_and_reads_sector_one() {
        // The shipped demo asset, end to end on the real
        // core: sector 0 banners the shadow, then reads
        // sector 1 through the floppy registers into
        // shadow row 1.
        let img = std::fs::read("assets/demo-disk.img").expect("demo disk asset");
        let mut m = Machine::new(0);
        assert!(m.insert_disk(&img));
        assert!(m.boot_disk());
        m.run_cycles(200_000);
        let row = |r: usize| -> String {
            m.ram[0xD400 + r * 40..0xD400 + r * 40 + 40]
                .iter()
                .map(|&b| if b == 0 { ' ' } else { b as char })
                .collect::<String>()
                .trim_end()
                .to_string()
        };

        assert_eq!(row(0), "BUX DISK BOOT - SECTOR 0 RUNNING");
        assert_eq!(row(1), "SECTOR 1 READ VIA FLOPPY REGISTERS");
    }

    #[test]
    fn the_launch_disk_draws_the_door() {
        // The shipped launch asset, end to end: the
        // loader stages the program at $E000 and the
        // program draws the Bux Computers door into
        // the framebuffer with the monitor's glyphs,
        // mirroring each line into the text shadow.
        let img = std::fs::read("assets/launch-disk.img").expect("launch disk asset");
        let mut m = Machine::new(0);
        assert!(m.insert_disk(&img));
        assert!(m.boot_disk());
        m.run_cycles(6_000_000);
        let row = |r: usize| -> String {
            m.ram[0xD400 + r * 40..0xD400 + r * 40 + 40]
                .iter()
                .map(|&b| if b == 0 { ' ' } else { b as char })
                .collect::<String>()
                .trim_end()
                .to_string()
        };
        assert_eq!(row(0), "BUX COMPUTERS");
        assert_eq!(row(2), "TIME MACHINES OF 1977A");
        assert_eq!(row(5), "S1979  THE CLOCK PRODUCT");
        assert_eq!(row(16), "PRESS ENTER TO ENTER THE LAB");
        let lit = m.screen().iter().filter(|&&b| b > 0).count();
        assert!(lit > 4000, "door text drawn: {lit} lit pixels");
    }

    #[test]
    fn boot_disk_refuses_a_blank_image() {
        let mut m = Machine::new(0);
        assert!(!m.boot_disk(), "a blank disk has nothing to boot");
    }

    #[test]
    fn insert_ssd_limits_and_padding() {
        use crate::ssd::SSD_BYTES;
        let mut m = Machine::new(0);
        assert!(!m.insert_ssd(&[]));
        assert!(!m.insert_ssd(&vec![1u8; SSD_BYTES + 1]));
        assert!(m.insert_ssd(&vec![1u8; 512]));
        assert_eq!(m.ssd.image.len(), SSD_BYTES);
        assert_eq!(m.ssd.image[0], 1);
        assert_eq!(m.ssd.image[512], 0, "short images zero-pad");
    }

    #[test]
    fn rom_banner_states_the_model_year() {
        // The shipped ROM asset must be the assembled
        // current source: at the S1982 landing the
        // rebuilt monitor.bin never got committed, and
        // every box since booted a banner claiming the
        // S1981 spec (128K / 500000 Hz) while running
        // 1 MHz / 64K. No gate read the banner line.
        let bin = std::fs::read("assets/monitor.bin").expect("monitor asset");
        let want = format!(
            "{}K RAM - {} HZ",
            crate::RAM_PER_MACHINE / 1024,
            crate::CPU_HZ
        );
        assert!(
            bin.windows(want.len()).any(|w| w == want.as_bytes()),
            "assets/monitor.bin does not carry the banner {:?} — rebuild it from monitor/monitor.asm",
            want
        );
    }

    #[test]
    fn boot_ssd_refuses_a_blank_image() {
        let mut m = Machine::new(0);
        assert!(!m.boot_ssd(), "a blank SSD has nothing to boot");
    }

    #[test]
    fn the_demo_ssd_boots_and_reads_sector_one() {
        // The shipped demo SSD asset, end to end: sector
        // 0 banners the shadow, then reads sector 1
        // through the SSD registers into shadow row 1.
        let img = std::fs::read("assets/demo-ssd.img").expect("demo ssd asset");
        let mut m = Machine::new(0);
        assert!(m.insert_ssd(&img));
        assert!(m.boot_ssd());
        m.run_cycles(200_000);
        let row = |r: usize| -> String {
            m.ram[0xD400 + r * 40..0xD400 + r * 40 + 40]
                .iter()
                .map(|&b| if b == 0 { ' ' } else { b as char })
                .collect::<String>()
                .trim_end()
                .to_string()
        };
        assert_eq!(row(0), "BUX SSD BOOT - SECTOR 0 RUNNING");
        assert_eq!(row(1), "SECTOR 1 READ VIA SSD REGISTERS");
    }
}
