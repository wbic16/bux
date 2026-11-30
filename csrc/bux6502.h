/* bux6502: the seam between Bux (Rust) and the beebjit 6502 core.
 *
 * The core is Chris Evans' beebjit 6502 (GPLv3), fetched from
 * wbic16/beebjit — see csrc/beebjit/UPSTREAM.md. This shim drives
 * it the way beebjit's own bbc.c does: a timing_struct, a
 * state_6502 over the machine's flat 64 KB RAM, a memory_access
 * that is always RAM, the interpreter cpu_driver, and a
 * stop-cycles timer whose callback applies k_cpu_flag_exited.
 */
#ifndef BUX6502_H
#define BUX6502_H

#include <stdint.h>

struct bux6502;

/* Create a core executing against `ram` (64 KB, caller-owned;
 * must outlive the core). Does not reset; call bux6502_reset. */
struct bux6502* bux6502_create(uint8_t* ram);
void bux6502_destroy(struct bux6502* cpu);

/* Reset: PC is loaded from the vector at $FFFC/$FFFD in RAM. */
void bux6502_reset(struct bux6502* cpu);

/* Run for up to `cycles` cycles; returns cycles executed. */
uint64_t bux6502_run(struct bux6502* cpu, uint64_t cycles);

/* Current registers. */
void bux6502_regs(struct bux6502* cpu,
                  uint8_t* a, uint8_t* x, uint8_t* y,
                  uint8_t* s, uint8_t* flags, uint16_t* pc);
uint16_t bux6502_pc(struct bux6502* cpu);

#endif /* BUX6502_H */
