#include "bux6502.h"

#include "bbc_options.h"
#include "cpu_driver.h"
#include "memory_access.h"
#include "state_6502.h"
#include "timing.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct bux6502 {
  struct timing_struct* p_timing;
  struct state_6502* p_state;
  struct cpu_driver* p_driver;
  struct memory_access mem;
  struct bbc_options options;
  uint32_t stop_timer_id;
};

/* Flat RAM: every address is RAM, no access ever needs a
 * callback. The interpreter then reads and writes the machine's
 * 64 KB directly through p_mem_read / p_mem_write. */
static int
bux_is_always_ram(void* p, uint16_t addr) {
  (void) p;
  (void) addr;
  return 1;
}

static uint16_t
bux_needs_callback_from(void* p) {
  (void) p;
  return 0xFFFF;
}

static int
bux_needs_callback(void* p, uint16_t addr) {
  (void) p;
  (void) addr;
  return 0;
}

/* The stop-cycles pattern, lifted from bbc.c's
 * bbc_stop_cycles_timer_callback: when the budget expires, exit
 * the cpu_driver's enter() loop. */
static void
bux_stop_cycles_callback(void* p) {
  struct bux6502* cpu = (struct bux6502*) p;
  (void) timing_stop_timer(cpu->p_timing, cpu->stop_timer_id);
  cpu->p_driver->p_funcs->apply_flags(cpu->p_driver, k_cpu_flag_exited, 0);
  cpu->p_driver->p_funcs->set_exit_value(cpu->p_driver, 0xFFFFFFFE);
}

struct bux6502*
bux6502_create(uint8_t* ram) {
  struct bux6502* cpu = (struct bux6502*) calloc(1, sizeof(struct bux6502));
  if (cpu == NULL) {
    return NULL;
  }

  cpu->p_timing = timing_create(1);
  cpu->p_state = state_6502_create(cpu->p_timing, ram);

  memset(&cpu->mem, 0, sizeof(cpu->mem));
  cpu->mem.p_mem_read = ram;
  cpu->mem.p_mem_write = ram;
  cpu->mem.p_callback_obj = NULL;
  cpu->mem.memory_is_always_ram = bux_is_always_ram;
  cpu->mem.memory_read_needs_callback_from = bux_needs_callback_from;
  cpu->mem.memory_write_needs_callback_from = bux_needs_callback_from;
  cpu->mem.memory_read_needs_callback = bux_needs_callback;
  cpu->mem.memory_write_needs_callback = bux_needs_callback;

  memset(&cpu->options, 0, sizeof(cpu->options));
  cpu->options.accurate = 1;

  cpu->p_driver = cpu_driver_alloc(k_cpu_mode_interp,
                                   0 /* is_65c12 */,
                                   cpu->p_state,
                                   &cpu->mem,
                                   cpu->p_timing,
                                   &cpu->options);
  cpu_driver_init(cpu->p_driver);

  cpu->stop_timer_id = timing_register_timer(cpu->p_timing,
                                             "bux_stop_cycles",
                                             bux_stop_cycles_callback,
                                             cpu);
  return cpu;
}

void
bux6502_destroy(struct bux6502* cpu) {
  if (cpu == NULL) {
    return;
  }
  cpu->p_driver->p_funcs->destroy(cpu->p_driver);
  state_6502_destroy(cpu->p_state);
  timing_destroy(cpu->p_timing);
  free(cpu);
}

void
bux6502_reset(struct bux6502* cpu) {
  state_6502_reset(cpu->p_state);
}

uint64_t
bux6502_run(struct bux6502* cpu, uint64_t cycles) {
  uint64_t before = state_6502_get_cycles(cpu->p_state);
  cpu->p_driver->p_funcs->apply_flags(cpu->p_driver, 0, k_cpu_flag_exited);
  (void) timing_start_timer_with_value(cpu->p_timing,
                                       cpu->stop_timer_id,
                                       (int64_t) cycles);
  cpu->p_driver->p_funcs->enter(cpu->p_driver);
  return state_6502_get_cycles(cpu->p_state) - before;
}

void
bux6502_regs(struct bux6502* cpu,
             uint8_t* a, uint8_t* x, uint8_t* y,
             uint8_t* s, uint8_t* flags, uint16_t* pc) {
  state_6502_get_registers(cpu->p_state, a, x, y, s, flags, pc);
}

uint16_t
bux6502_pc(struct bux6502* cpu) {
  return state_6502_get_pc(cpu->p_state);
}

/* ------------------------------------------------------------------ */
/* Seam providers.
 *
 * Bux does not vendor beebjit's BBC machine (bbc.c, video, disc,
 * via, keyboard, render) nor its interactive debugger (debug.c,
 * wired to that machine). Four small surfaces of the core still
 * name them; they are provided here, each with the semantics
 * that are TRUE for this embed:
 *
 * - No debugger is attached, ever: the debug subsystem is
 *   inactive and its interrupt flag never fires. (interp /
 *   inturbo / jit consult these at driver init.)
 * - No BBC keyboard exists: the terminal layer's key injection
 *   calls are no-ops. Bux has its own KVM.
 * - The test_expect_* helpers are beebjit's own, copied
 *   semantically from its test.c (the vendored timing / jit /
 *   expression sources #include their upstream self-tests,
 *   which call them): compare, and exit(1) on mismatch.
 */

struct debug_struct;
struct keyboard_struct;
struct bbc_struct;

/* jit.c #includes upstream's test-jit.c, whose jit_test() pulls
 * these two getters off a bbc_struct. There is no bbc_struct in
 * Bux and jit_test is never called here; the getters exist only
 * so the vendored file links, and return NULL accordingly. */
struct cpu_driver*
bbc_get_cpu_driver(struct bbc_struct* p_bbc) {
  (void) p_bbc;
  return NULL;
}

struct timing_struct*
bbc_get_timing(struct bbc_struct* p_bbc) {
  (void) p_bbc;
  return NULL;
}

static volatile int bux_debug_interrupt_never = 0;

int
debug_subsystem_active(void* p) {
  (void) p;
  return 0;
}

volatile int*
debug_get_interrupt(struct debug_struct* p_debug) {
  (void) p_debug;
  return &bux_debug_interrupt_never;
}

void
keyboard_system_key_pressed(struct keyboard_struct* p_keyboard, uint8_t key) {
  (void) p_keyboard;
  (void) key;
}

void
keyboard_system_key_released(struct keyboard_struct* p_keyboard, uint8_t key) {
  (void) p_keyboard;
  (void) key;
}

void
test_expect_u32(uint32_t expectation, uint32_t actual) {
  if (actual != expectation) {
    (void) fprintf(stderr, "FAIL: %u, expected %u\n", actual, expectation);
    exit(1);
  }
}

void
test_expect_eq(uint32_t v1, uint32_t v2) {
  if (v1 != v2) {
    (void) fprintf(stderr, "FAIL: should be equal %u %u\n", v1, v2);
    exit(1);
  }
}

void
test_expect_neq(uint32_t v1, uint32_t v2) {
  if (v1 == v2) {
    (void) fprintf(stderr, "FAIL: should not be equal %u %u\n", v1, v2);
    exit(1);
  }
}

void
test_expect_binary(uint8_t* p_expect, uint8_t* p_actual, size_t len) {
  if (memcmp(p_expect, p_actual, len) != 0) {
    (void) fprintf(stderr, "FAIL: binary expectation\n");
    exit(1);
  }
}
