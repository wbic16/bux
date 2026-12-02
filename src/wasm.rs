//! WASM exports for the Ultima workstation page (the web host
//! in wbic16/time-computer). Hand-rolled glue: no wasm-bindgen,
//! no frameworks — the page fetches this module, calls
//! `ultima_boot`, then per animation frame calls
//! `ultima_run_frame` and blits each machine's framebuffer out
//! of linear memory.
//!
//! Boot images: every machine boots the Phext, Inc. ROM by
//! default. A user may import their own ROM for a machine
//! (stage its bytes, then commit): the image replaces that
//! machine's boot image, top-aligned so its last byte lands at
//! $FFFF (its reset vector is read from its top, as with any
//! ROM dump), and the machine cold-reboots into it.
//!
//! Copyright (c) 2026 Phext, Inc.

use std::cell::RefCell;

use crate::machine::{SCREEN_H, SCREEN_W};
use crate::monitor::{MONITOR_IMAGE, MONITOR_LOAD_ADDR};
use crate::Bux;

struct BootImage {
    bytes: Vec<u8>,
    load_addr: u16,
}

fn default_boot() -> BootImage {
    BootImage {
        bytes: MONITOR_IMAGE.to_vec(),
        load_addr: MONITOR_LOAD_ADDR,
    }
}

thread_local! {
    static BOX: RefCell<Option<Bux>> = RefCell::new(None);
    static BOOTS: RefCell<Vec<BootImage>> = RefCell::new(Vec::new());
    static STAGE: RefCell<Vec<u8>> = RefCell::new(Vec::new());
    static DSTAGE: RefCell<Vec<u8>> = RefCell::new(Vec::new());
}

fn reboot_machine(idx: usize) {
    BOOTS.with(|boots| {
        let boots = boots.borrow();
        if let Some(boot) = boots.get(idx) {
            let bytes = boot.bytes.clone();
            let load_addr = boot.load_addr;
            BOX.with(|b| {
                if let Some(bux) = b.borrow_mut().as_mut() {
                    if idx < bux.machines.len() {
                        bux.machines[idx].reboot_with(&bytes, load_addr);
                    }
                }
            });
        }
    });
}

/// Boot the whole box: four machines, each running the
/// Phext, Inc. ROM.
#[no_mangle]
pub extern "C" fn ultima_boot() {
    BOX.with(|b| *b.borrow_mut() = Some(Bux::boot_monitor()));
    BOOTS.with(|b| {
        *b.borrow_mut() = (0..crate::MACHINES).map(|_| default_boot()).collect()
    });
}

/// Cold-reboot every machine with its current boot image.
#[no_mangle]
pub extern "C" fn ultima_reset_all() {
    for idx in 0..crate::MACHINES {
        reboot_machine(idx);
    }
}

/// Advance the whole box by one 60 fps frame of machine time.
#[no_mangle]
pub extern "C" fn ultima_run_frame() {
    BOX.with(|b| {
        if let Some(bux) = b.borrow_mut().as_mut() {
            bux.run(1.0 / 60.0);
        }
    });
}

/// Pointer to machine `idx`'s framebuffer in linear memory
/// (280x192 bytes, one byte per pixel, 0 = dark, 255 = lit).
#[no_mangle]
pub extern "C" fn ultima_fb_ptr(idx: usize) -> *const u8 {
    BOX.with(|b| {
        let b = b.borrow();
        match b.as_ref() {
            Some(bux) if idx < bux.machines.len() => bux.machines[idx].screen().as_ptr(),
            _ => std::ptr::null(),
        }
    })
}

/// Framebuffer length in bytes (same for every machine).
#[no_mangle]
pub extern "C" fn ultima_fb_len() -> usize {
    SCREEN_W * SCREEN_H
}

/// Pointer to machine `idx`'s text shadow in linear memory
/// (40x24 = 960 bytes, one ASCII byte per cell): the
/// machine's screen as text, for hosts that read.
#[no_mangle]
pub extern "C" fn ultima_shadow_ptr(idx: usize) -> *const u8 {
    BOX.with(|b| {
        let b = b.borrow();
        match b.as_ref() {
            Some(bux) if idx < bux.machines.len() => {
                bux.machines[idx].ram()[0xD400..].as_ptr()
            }
            _ => std::ptr::null(),
        }
    })
}

/// Text shadow length in bytes (40 columns x 24 rows).
#[no_mangle]
pub extern "C" fn ultima_shadow_len() -> usize {
    40 * 24
}

/// Send one key byte to the KVM-focused machine.
#[no_mangle]
pub extern "C" fn ultima_key(byte: u8) {
    BOX.with(|b| {
        if let Some(bux) = b.borrow_mut().as_mut() {
            bux.key(byte);
        }
    });
}

/// Focus the keyboard (KVM) on machine `idx`.
#[no_mangle]
pub extern "C" fn ultima_set_focus(idx: usize) {
    BOX.with(|b| {
        if let Some(bux) = b.borrow_mut().as_mut() {
            bux.mux.set_focus(idx);
        }
    });
}

/// Total cycles machine `idx` has executed since its last
/// (re)boot — a liveness signal for the page's status line.
#[no_mangle]
pub extern "C" fn ultima_cycles(idx: usize) -> u64 {
    BOX.with(|b| {
        let b = b.borrow();
        match b.as_ref() {
            Some(bux) if idx < bux.machines.len() => bux.machines[idx].cycles(),
            _ => 0,
        }
    })
}

/// Reserve the ROM staging buffer for `len` bytes and return
/// its pointer; the page writes the imported file's bytes
/// there, then calls `ultima_rom_commit`.
#[no_mangle]
pub extern "C" fn ultima_rom_stage_ptr(len: usize) -> *mut u8 {
    STAGE.with(|s| {
        let mut s = s.borrow_mut();
        s.clear();
        s.resize(len, 0);
        s.as_mut_ptr()
    })
}

/// Make the staged bytes machine `idx`'s boot image and
/// cold-reboot it. The image is top-aligned: its last byte
/// lands at $FFFF, so the reset vector comes from the image's
/// own top. Images over 64 KB are rejected.
#[no_mangle]
pub extern "C" fn ultima_rom_commit(idx: usize) {
    let bytes = STAGE.with(|s| s.borrow().clone());
    if bytes.is_empty() || bytes.len() > 0x1_0000 || idx >= crate::MACHINES {
        return;
    }
    let load_addr = (0x1_0000 - bytes.len()) as u16;
    BOOTS.with(|b| {
        let mut b = b.borrow_mut();
        if idx < b.len() {
            b[idx] = BootImage { bytes, load_addr };
        }
    });
    reboot_machine(idx);
}

/// Restore machine `idx`'s boot image to the Phext, Inc. ROM
/// and cold-reboot it.
#[no_mangle]
pub extern "C" fn ultima_rom_restore(idx: usize) {
    BOOTS.with(|b| {
        let mut b = b.borrow_mut();
        if idx < b.len() {
            b[idx] = default_boot();
        }
    });
    reboot_machine(idx);
}

/// Reserve the disk staging buffer for `len` bytes and
/// return its pointer; the page writes the picked disk
/// image's bytes there, then calls `ultima_disk_commit`.
#[no_mangle]
pub extern "C" fn ultima_disk_stage_ptr(len: usize) -> *mut u8 {
    DSTAGE.with(|s| {
        let mut s = s.borrow_mut();
        s.clear();
        s.resize(len, 0);
        s.as_mut_ptr()
    })
}

/// Insert the staged bytes as machine `idx`'s floppy
/// image. Returns 0 on success, 1 when the image is
/// empty or over the 1.2 MB container limit.
#[no_mangle]
pub extern "C" fn ultima_disk_commit(idx: usize) -> u32 {
    let bytes = DSTAGE.with(|s| s.borrow().clone());
    let mut ok = 1;
    BOX.with(|b| {
        if let Some(bux) = b.borrow_mut().as_mut() {
            if idx < bux.machines.len() && bux.machines[idx].insert_disk(&bytes) {
                ok = 0;
            }
        }
    });
    ok
}

/// Boot machine `idx` from its inserted disk (the Bux
/// disk-boot standard: sector 0 to $0800, reset vector
/// redirected, cold reset). Returns 0 on success, 1
/// when the inserted image is blank.
#[no_mangle]
pub extern "C" fn ultima_boot_disk(idx: usize) -> u32 {
    let mut ok = 1;
    BOX.with(|b| {
        if let Some(bux) = b.borrow_mut().as_mut() {
            if idx < bux.machines.len() && bux.machines[idx].boot_disk() {
                ok = 0;
            }
        }
    });
    ok
}

/// Boot machine `idx` from the staged bytes as a REAL
/// Disk II image (exactly 143,360 bytes): the machine
/// enters the Apple-compat profile and boots through
/// the emulated slot-6 controller and the clean-room
/// $C600 card firmware. Returns 0 on success, 1 when
/// the staged image is not a .dsk-sized image.
#[no_mangle]
pub extern "C" fn ultima_boot_real(idx: usize) -> u32 {
    let bytes = DSTAGE.with(|s| s.borrow().clone());
    let mut ok = 1;
    BOX.with(|b| {
        if let Some(bux) = b.borrow_mut().as_mut() {
            if idx < bux.machines.len() && bux.machines[idx].boot_real(&bytes) {
                ok = 0;
            }
        }
    });
    ok
}

/// Hot-plug the staged bytes into machine `idx`'s SSD.
/// The machine keeps running; the SSD persists across
/// reboots. Returns 0 on success, 1 when the image is
/// empty or over the 10 MB drive capacity.
#[no_mangle]
pub extern "C" fn ultima_ssd_commit(idx: usize) -> u32 {
    let bytes = DSTAGE.with(|s| s.borrow().clone());
    let mut ok = 1;
    BOX.with(|b| {
        if let Some(bux) = b.borrow_mut().as_mut() {
            if idx < bux.machines.len() && bux.machines[idx].insert_ssd(&bytes) {
                ok = 0;
            }
        }
    });
    ok
}

/// Boot machine `idx` from its SSD (the Bux disk-boot
/// standard, sourced from the SSD: sector 0 to $0800,
/// reset vector redirected, cold reset). Returns 0 on
/// success, 1 when the SSD is blank.
#[no_mangle]
pub extern "C" fn ultima_ssd_boot(idx: usize) -> u32 {
    let mut ok = 1;
    BOX.with(|b| {
        if let Some(bux) = b.borrow_mut().as_mut() {
            if idx < bux.machines.len() && bux.machines[idx].boot_ssd() {
                ok = 0;
            }
        }
    });
    ok
}
