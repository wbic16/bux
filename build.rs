//! Build the beebjit 6502 core (vendored in csrc/beebjit, GPLv3 —
//! see csrc/beebjit/UPSTREAM.md) plus the bux6502 shim into a
//! static library, using the system C compiler directly.
//! No build-dependency crates: the exocortical dep audit rule
//! admits no unaudited crate, and std::process::Command is enough.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let bj = root.join("csrc/beebjit");

    let c_files: Vec<PathBuf> = [
        // The shim.
        "csrc/bux6502.c",
        // Core + drivers.
        "csrc/beebjit/cpu_driver.c",
        "csrc/beebjit/defs_6502.c",
        "csrc/beebjit/emit_6502.c",
        "csrc/beebjit/interp.c",
        "csrc/beebjit/inturbo.c",
        "csrc/beebjit/jit.c",
        "csrc/beebjit/jit_compiler.c",
        "csrc/beebjit/jit_metadata.c",
        "csrc/beebjit/jit_opcode.c",
        "csrc/beebjit/jit_optimizer.c",
        "csrc/beebjit/log.c",
        "csrc/beebjit/state_6502.c",
        "csrc/beebjit/timing.c",
        "csrc/beebjit/util.c",
        "csrc/beebjit/util_container.c",
        "csrc/beebjit/util_string.c",
        "csrc/beebjit/util_compress.c",
        "csrc/beebjit/miniz.c",
        // OS layer: os.c #includes the POSIX platform files
        // itself, exactly as upstream's build does.
        "csrc/beebjit/os.c",
        // Asm backends (C halves; the x64 .c/.S parts are
        // #included by these, as upstream).
        "csrc/beebjit/asm/asm_abi.c",
        "csrc/beebjit/asm/asm_common.c",
        "csrc/beebjit/asm/asm_inturbo.c",
        "csrc/beebjit/asm/asm_jit.c",
        "csrc/beebjit/asm/asm_tables.c",
        "csrc/beebjit/asm/asm_util.c",
    ]
    .iter()
    .map(|p| root.join(p))
    .collect();

    let s_files: Vec<PathBuf> = [
        "csrc/beebjit/asm/asm_common.S",
        "csrc/beebjit/asm/asm_inturbo.S",
        "csrc/beebjit/asm/asm_jit.S",
    ]
    .iter()
    .map(|p| root.join(p))
    .collect();

    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let mut objects = Vec::new();
    for (i, src) in c_files.iter().chain(s_files.iter()).enumerate() {
        let obj = out.join(format!("bj{i}.o"));
        let status = Command::new(&cc)
            .args([
                "-O2",
                "-w",
                "-std=gnu11",
                "-D_GNU_SOURCE",
                "-DBEEBJIT_HEADLESS",
                "-DNDEBUG",
                "-fPIC",
                "-Wa,--noexecstack",
                "-I",
            ])
            .arg(&root.join("csrc"))
            .arg("-I")
            .arg(&bj)
            .arg("-I")
            .arg(bj.join("asm"))
            .arg("-c")
            .arg(src)
            .arg("-o")
            .arg(&obj)
            .status()
            .expect("failed to run the C compiler");
        assert!(status.success(), "C compile failed for {src:?}");
        objects.push(obj);
        println!("cargo:rerun-if-changed={}", src.display());
    }

    let lib = out.join("libbux6502.a");
    let status = Command::new("ar")
        .arg("rcs")
        .arg(&lib)
        .args(&objects)
        .status()
        .expect("failed to run ar");
    assert!(status.success(), "ar failed");

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=bux6502");
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=m");
    println!("cargo:rustc-link-lib=dl");
}
