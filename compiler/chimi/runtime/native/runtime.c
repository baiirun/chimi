/* The C part of the native runtime (CHI-305). The runtime is Rust
   (runtime/chimi-runtime); what stays here needs C for a reason written
   beside it:
   - what only this C compile can tell: whether it is an AddressSanitizer
     build (the fiber stack size, the small-block cache, the heap check) and
     the test builds' -D flags (carrier simulation, young-chunk poisoning);
   - the thread-locals: which carrier a thread runs, and the heap check's
     per-thread records, since stable Rust has no `#[thread_local]` without
     `std`;
   - the weak fallbacks that a program's data or the fiber archive replace;
   - `chimi_rt_main`, the entry the generated code calls.
   The C harnesses include runtime_harness.h, which includes this file and
   adds the heap and value types and wrappers they use.

   glibc hides strdup and clock_gettime under -std=c11; macOS exposes them by
   default, and a POSIX feature macro there would hide others. The harnesses
   use them, so the macro comes before any system header. */
#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#endif
#include "runtime.h"
#include "chimi_fiber.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

/* The stack of every scheduler fiber: the root task, child tasks, and incarnations.
   AddressSanitizer's redzones make frames several times larger, so a sanitized
   test build (CHIMI_TEST_RUNTIME_SANITIZE) gives each fiber four times as much,
   and a program reaches the same call depths as in an ordinary build. */
#if defined(__SANITIZE_ADDRESS__)
#define CHIMI_FIBER_STACK_BYTES (4u * 1024u * 1024u)
#elif defined(__has_feature)
#if __has_feature(address_sanitizer)
#define CHIMI_FIBER_STACK_BYTES (4u * 1024u * 1024u)
#endif
#endif
#ifndef CHIMI_FIBER_STACK_BYTES
#define CHIMI_FIBER_STACK_BYTES (1024u * 1024u)
#endif

// Ordinary binaries keep the native runtime but intentionally omit the fiber
// archive. Concurrency builds force-load the archive, whose strong definition
// replaces this unreachable fallback. A white-box harness that includes this
// file and answers requests itself defines CHIMI_HARNESS_FIBER_REQUEST.
#ifndef CHIMI_HARNESS_FIBER_REQUEST
__attribute__((weak)) ChimiFiberCommand chimi_fiber_request(
  void *request, const ChimiRootFrame *roots) {
  (void)request;
  (void)roots;
  abort();
}
#endif

/* The rest of the scheduler's half for a program without it is Rust's
   (chimi-runtime-standalone, the archive such a program links instead of the
   fiber archive). */
/* Program data from a build defines the trace's module list; C fixtures that
   write their own program data need not. */
__attribute__((weak)) const char *CHIMI_TRACE_MODULES = "";
/* Likewise its process kernel table, which names the kernel only in a
   process program (runtime.h). */
__attribute__((weak)) const ChimiProcessKernelTable CHIMI_PROCESS_KERNEL_TABLE = {0};

/* Reports exhausted memory and exits 70 (process_end.rs). */
_Noreturn void chimi_runtime_exhausted_memory(void);

/* The types this file only points at; runtime_harness.h defines them. */
typedef struct Carrier Carrier;
typedef struct AllocationScope AllocationScope;
typedef struct ChimiValue ChimiValue;

/* Freed blocks of up to 256 bytes are kept on per-size free lists and reused
   (chimi-runtime heap/small_blocks.rs). Sanitizer builds skip the cache so that
   a use after free is still reported; only the C compile knows it is one. */
#if defined(__SANITIZE_ADDRESS__)
#define CHIMI_SMALL_BLOCK_CACHE 0
#elif defined(__has_feature)
#if __has_feature(address_sanitizer)
#define CHIMI_SMALL_BLOCK_CACHE 0
#endif
#endif
#ifndef CHIMI_SMALL_BLOCK_CACHE
#define CHIMI_SMALL_BLOCK_CACHE 1
#endif

/* A growable stack of pointers: the heap check's records here, and the
   collector's mark and copy stacks (heap/layout.rs, so neither recurses). */
typedef struct { void **items; size_t length; size_t capacity; } PointerStack;

/* CHIMI_HEAP_VERIFY is a checking build, on by default under AddressSanitizer
   (where the small-block cache is off) and off with -DCHIMI_HEAP_VERIFY=0:
   after every pass the Rust oracle (chimi-runtime heap/verify.rs) reads the
   region again through the layout mirrors and ends the program if the pass
   left the young generation non-empty, miscounted the survivors or the
   promotions, kept garbage in a full pass, or freed something still
   reachable. What a pass frees is recorded by address, so the check never
   reads a freed block. */
#ifndef CHIMI_HEAP_VERIFY
#define CHIMI_HEAP_VERIFY (!CHIMI_SMALL_BLOCK_CACHE)
#endif
#if CHIMI_HEAP_VERIFY
static _Thread_local PointerStack heap_verify_freed, heap_verify_chunks;
static void pointer_stack_push(PointerStack *stack, void *pointer);
#endif

/* CHIMI_POISON_YOUNG_CHUNKS is a checking build: every pass boundary frees its
   chunks after filling them with a pattern, so a pointer kept across the boundary
   reads garbage, or fails as a use after free under AddressSanitizer. */
#ifdef CHIMI_POISON_YOUNG_CHUNKS
const bool chimi_runtime_poison_young_chunks = true;
#else
const bool chimi_runtime_poison_young_chunks = false;
#endif
const bool chimi_runtime_heap_verify = CHIMI_HEAP_VERIFY;
void chimi_runtime_heap_verify_chunk(const unsigned char *data, const unsigned char *used);
void chimi_runtime_heap_verify_chunk(const unsigned char *data, const unsigned char *used) {
#if CHIMI_HEAP_VERIFY
  pointer_stack_push(&heap_verify_chunks, (void *)data);
  pointer_stack_push(&heap_verify_chunks, (void *)used);
#else
  (void)data;
  (void)used;
#endif
}

#if CHIMI_HEAP_VERIFY
static void pointer_stack_push(PointerStack *stack, void *pointer) {
  if (stack->length == stack->capacity) {
    size_t capacity = stack->capacity ? stack->capacity * 2 : 256;
    void **items = realloc(stack->items, capacity * sizeof(*items));
    if (!items) chimi_runtime_exhausted_memory();
    stack->items = items;
    stack->capacity = capacity;
  }
  stack->items[stack->length++] = pointer;
}
#endif

#if CHIMI_HEAP_VERIFY
uint32_t chimi_heap_verify_v1(const AllocationScope *scope, const ChimiValue *value,
                              const ChimiControl *control, uint64_t epoch, bool full,
                              size_t promoted, void *const *freed, size_t freed_count,
                              void *const *chunks, size_t chunk_bounds);
const char *chimi_heap_verify_message_v1(uint32_t code);
#endif
/* The collector's oracle after a pass, in a checking build (CHIMI_HEAP_VERIFY);
   the collector calls these only then. */
void chimi_runtime_heap_verify_freed(void *payload);
void chimi_runtime_heap_verify_freed(void *payload) {
#if CHIMI_HEAP_VERIFY
  pointer_stack_push(&heap_verify_freed, payload);
#else
  (void)payload;
#endif
}
void chimi_runtime_heap_verify_pass(const AllocationScope *scope, const ChimiValue *value,
                                    const ChimiControl *control, uint64_t epoch, bool full, size_t promoted);
void chimi_runtime_heap_verify_pass(const AllocationScope *scope, const ChimiValue *value,
                                    const ChimiControl *control, uint64_t epoch, bool full, size_t promoted) {
#if CHIMI_HEAP_VERIFY
  uint32_t code = chimi_heap_verify_v1(scope, value, control, epoch, full, promoted, heap_verify_freed.items,
                                       heap_verify_freed.length, heap_verify_chunks.items,
                                       heap_verify_chunks.length);
  heap_verify_freed.length = 0;
  heap_verify_chunks.length = 0;
  if (code == 0) return;
  fprintf(stderr, "Chimi runtime heap check failed: %s\n", chimi_heap_verify_message_v1(code));
  abort();
#else
  (void)scope, (void)value, (void)control, (void)epoch, (void)full, (void)promoted;
#endif
}

/* The carriers' records are Rust's (chimi-runtime carriers.rs); which one a
   thread runs is the thread-local below. */
extern Carrier chimi_runtime_carrier_first;
#define carrier_first chimi_runtime_carrier_first

#ifdef CHIMI_CARRIER_SIMULATION
/* A test build (parallel-scheduler.md, "Runtime state by owner"): every fiber
   resumes on the other of two carriers from the one it parked on, each with its
   own scratch, caches, and counters, the way a fiber migrates
   once N carriers run. It finds a pointer into a carrier kept across a park and
   a field filed as carrier state that must follow the fiber. Since an
   allocation is often freed on the other carrier, it also exercises the
   counters' signed deltas. The move is Rust's (chimi-runtime carriers.rs,
   migrate); the program start makes the second carrier before anything
   allocates. */
#define CARRIER_SIMULATION true
#else
#define CARRIER_SIMULATION false
#endif

/* The carrier the calling thread runs. It stays C because stable Rust has no `#[thread_local]` without `std`, and
   the allocator reads it on every allocation, so it must be a plain
   initial-exec variable, not a call (docs/decisions.md, 2026-11-29). It can
   move to Rust once `#[thread_local]` is stable in `no_std`. Binding a thread
   to a carrier and the simulation's moves are Rust (carriers.rs), through
   chimi_runtime_set_current_carrier.

   A parked fiber may resume on another thread (parallel-scheduler.md, step 4
   PR 4b), and a compiler may keep a thread-local's address, or the thread
   pointer it comes from, from before a call that parks. So `carrier` reads the
   thread pointer afresh at every use: on Linux with one volatile instruction
   plus the variable's offset from it, which is the same on every thread for an
   initial-exec variable; elsewhere through a call the compiler cannot merge or
   move. Leaf code that never parks reads it once (`Carrier *const here =
   carrier;`), since a read now costs more than a plain load. The Rust
   allocator reads it the same way (heap/allocator.rs, running_carrier). */
#if defined(__APPLE__)
#define CARRIER_TLS_MODEL
#else
#define CARRIER_TLS_MODEL __attribute__((tls_model("initial-exec")))
#endif
/* Every thread starts on carrier 0, which is what the main thread and the C
   test fixtures that include this file use. */
static _Thread_local Carrier *carrier_this_thread CARRIER_TLS_MODEL = &carrier_first;
#if defined(__linux__) && (defined(__x86_64__) || defined(__aarch64__))
/* Set before main, on the main thread, and read on every thread. */
#define carrier_tls_offset chimi_runtime_carrier_tls_offset
intptr_t carrier_tls_offset;
static inline char *carrier_thread_pointer(void) {
  char *pointer;
#if defined(__x86_64__)
  __asm__ volatile("movq %%fs:0, %0" : "=r"(pointer));
#else
  __asm__ volatile("mrs %0, tpidr_el0" : "=r"(pointer));
#endif
  return pointer;
}
__attribute__((constructor)) static void carrier_tls_offset_init(void) {
  carrier_tls_offset = (char *)&carrier_this_thread - carrier_thread_pointer();
}
static inline Carrier *carrier_current(void) {
  return *(Carrier **)(carrier_thread_pointer() + carrier_tls_offset);
}
#else
__attribute__((noinline)) static Carrier *carrier_current(void) {
  return *(Carrier *volatile const *)&carrier_this_thread;
}
#endif
#define carrier (carrier_current())

void chimi_runtime_set_current_carrier(Carrier *chosen);
void chimi_runtime_set_current_carrier(Carrier *chosen) { carrier_this_thread = chosen; }

/* What the Rust allocator needs from here. */
const bool chimi_runtime_small_block_cache = CHIMI_SMALL_BLOCK_CACHE;
/* The running carrier, for the Rust allocator where it cannot read the
   thread-local itself (other platforms, and the simulation). */
Carrier *chimi_runtime_current_carrier(void);
Carrier *chimi_runtime_current_carrier(void) { return carrier; }

/* What the run takes from this file (chimi-runtime run.rs): the fiber stack
   size, which is larger under AddressSanitizer. */
typedef struct {
  size_t stack_bytes;
} ChimiProgramHooks;

/* Starts the program and gives its exit status: the runner's arguments, the
   carriers, the report files, the entry function, the stop signals and the
   run (program_main.rs). */
int32_t chimi_runtime_main_v1(ChimiNodeFn entry, int32_t argc, const char **argv, bool simulation,
                              const ChimiProgramHooks *hooks, FILE *out, FILE *err);

static const ChimiProgramHooks program_hooks = {
  /* Every task and incarnation gets a guarded stack. Pages are touched on
     use, so a parked fiber's resident cost follows its deepest call. */
  .stack_bytes = CHIMI_FIBER_STACK_BYTES,
};

int32_t chimi_rt_main(ChimiNodeFn entry, int32_t argc, const char **argv) {
  return chimi_runtime_main_v1(entry, argc, argv, CARRIER_SIMULATION, &program_hooks, stdout, stderr);
}
