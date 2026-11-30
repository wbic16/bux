//! Bux v0.1 front-end (headless): boot the KVM Frankenstein —
//! four machines, each with the real beebjit 6502 installed —
//! run one second of machine time, prove each core executed
//! (the 1..=255 known-answer sum in its RAM), and write a QC
//! still of the phosphor CRT to bux-frame.pgm.

use bux::beebjit_cpu::SUM_PROG;
use bux::{Bux, CPU_HZ, MACHINES};

fn main() {
    let mut bux = Bux::boot();
    println!("Bux v0.1 — the basic 4x machine");
    println!(
        "boot: {} machines, {} Hz each, cascading clocks (phase 0, 1/4, 1/2, 3/4)",
        MACHINES, CPU_HZ
    );

    // Plant the boot program + reset vector, then install the
    // real 6502 in each machine.
    for m in &mut bux.machines {
        m.load(0x0600, SUM_PROG);
        m.load(0xFFFC, &[0x00, 0x06]);
        m.install_beebjit();
        println!(
            "  machine {}: cpu={} drive={} ({} bytes)",
            m.id,
            m.cpu_name(),
            m.drive.label,
            m.drive.image.len()
        );
    }

    bux.run(1.0);
    println!("ran 1.0s of machine time:");
    for m in &bux.machines {
        let sum = (m.ram()[0x11] as u16) << 8 | m.ram()[0x10] as u16;
        println!(
            "  machine {}: {} cycles, sum(1..=255)=${:04X} {}",
            m.id,
            m.cycles(),
            sum,
            if sum == 0x7F80 { "(correct)" } else { "(WRONG)" }
        );
    }
    println!("  total: {} cycles", bux.total_cycles());

    // One keystroke through the KVM (focus = machine 0).
    bux.key(b'A');
    println!("  KVM focus: machine {}", bux.mux.focus());

    // The frame selector: write and read back a frame.
    bux.frames.select("1.1.1/1.1.1/1.1.1");
    bux.frames.write("Bux Online");
    println!(
        "  frame {}: {:?}",
        bux.frames.selected(),
        bux.frames.read()
    );

    let (w, h) = bux.composite_size();
    bux.present();
    match bux.crt.write_pgm("bux-frame.pgm") {
        Ok(()) => println!("  CRT still: bux-frame.pgm ({}x{}, phosphor)", w, h),
        Err(e) => println!("  CRT still failed: {e}"),
    }
}
