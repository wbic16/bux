//! Bux v0.1 front-end (headless): boot the box, run one second
//! of machine time, print the status report, and write a QC
//! still of the phosphor CRT to bux-frame.pgm.

use bux::{Bux, CPU_HZ, MACHINES};

fn main() {
    let mut bux = Bux::boot();
    println!("Bux v0.1 — the basic 4x machine");
    println!(
        "boot: {} machines, {} Hz each, cascading clocks (phase 0, 1/4, 1/2, 3/4)",
        MACHINES, CPU_HZ
    );
    for m in &bux.machines {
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
        println!("  machine {}: {} cycles", m.id, m.cycles());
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
