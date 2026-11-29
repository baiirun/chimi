"""Mutants of R4 step 3 PR 5a-1: the C runtime's shared state under several
carrier threads.

Run: scripts/mutation/mutate.py scripts/mutation/carrier_threads_mutations.py
Each mutant must turn the_runtime_state_holds_across_carrier_threads in
runtime_state.rs red: a lock or atomic removed fails under ThreadSanitizer, the
rest fail one of the fixture's checks.
Results: scripts/mutation/carrier_threads_results.txt.
"""

CRATE = "compiler/chimi"

# The core node evaluators, `invoke` and the node frame are Rust since
# CHI-305 step 5, phase 7.
EVAL = "../../runtime/chimi-runtime/src/eval.rs"

R = "runtime/native/runtime.c"
HARNESS = "runtime/native/runtime_harness.h"


FRAGMENT = "../../runtime/chimi-runtime/src/heap/fragment.rs"
TEST_LOG = "../../runtime/chimi-runtime/src/intrinsics/test_log.rs"
TELEMETRY = "../../runtime/chimi-runtime/src/telemetry.rs"
TASK_ENTRY = "../../runtime/chimi-runtime/src/intrinsics/task_entry.rs"
CARRIERS = "../../runtime/chimi-runtime/src/carriers.rs"


def m(name, edits, file=R):
    return dict(name=name, file=file, edits=edits, targets=["runtime_state"],
                filter="the_runtime_state_holds_across_carrier_threads")


MUTATIONS = [
    m("the random stream has no lock", [
        ("static uint64_t random_next(void) {\n  pthread_mutex_lock(&random_lock);\n",
         "static uint64_t random_next(void) {\n"),
        ("  state[3] = rotate_left(state[3], 45);\n  pthread_mutex_unlock(&random_lock);\n",
         "  state[3] = rotate_left(state[3], 45);\n")]),
    m("the test logs have no lock", [(
        "    LOGS.with(|logs| unsafe { locked(logs, intrinsic, arguments, call_node) })",
        "    let logs = LOGS.with(|logs| logs as *mut Logs);\n"
        "    unsafe { locked(&mut *logs, intrinsic, arguments, call_node) }")], file=TEST_LOG),
    m("events are written without the trace lock", [(
        "    TRACE_LOCK.with(|()| body())",
        "    body()")], file=TELEMETRY),
    m("span ids come from a plain counter", [(
        "static uint64_t begin_node(ChimiRuntime *runtime, uint32_t node, uint64_t parent, const char *operation) {\n"
        "  if (runtime->silent) return parent;\n"
        "  uint64_t span = atomic_fetch_add_explicit(&runtime->next_span, 1, memory_order_relaxed);",
        "static uint64_t begin_node(ChimiRuntime *runtime, uint32_t node, uint64_t parent, const char *operation) {\n"
        "  if (runtime->silent) return parent;\n"
        "  uint64_t span = (*(uint64_t *)&runtime->next_span)++;")]),
    m("profile counts are plain adds", [(
        "            AtomicU64::from_ptr(ptr::addr_of_mut!((*row).evaluations)).fetch_add(1, Relaxed);",
        "            (*row).evaluations += 1;")], EVAL),
    # Heap owners are taken in Rust since CHI-305 step 5 phase 3.
    m("heap owners come from a plain counter", [(
        "        (*heap).owner = NEXT_HEAP_OWNER.fetch_add(1, Relaxed);",
        "        (*heap).owner = NEXT_HEAP_OWNER.load(Relaxed);\n"
        "        NEXT_HEAP_OWNER.store((*heap).owner + 1, Relaxed);")], FRAGMENT),
    m("the sum skips carrier 0", [(
        "  HeapTotals sum = {0};\n  for (size_t index = 0; index < carrier_count; ++index) {",
        "  HeapTotals sum = {0};\n  for (size_t index = 1; index < carrier_count; ++index) {")], HARNESS),
    m("a carrier thread does not bind its carrier", [(
        "    unsafe { chimi_runtime_carrier_bind_v1(chimi_runtime_carrier_at(index as usize)) };\n",
        "    let _ = index;\n")], file=CARRIERS),
    m("a task on an unbound thread runs", [(
        "    if !bound {",
        "    if false {")], file=TASK_ENTRY),
    m("carriers_create leaves the count at one", [(
        "    chimi_runtime_carrier_count.store(count, Relaxed);\n", "")], file=CARRIERS),
    m("carrier 1 aliases carrier 0", [(
        "    unsafe { OTHERS.load(Relaxed).add(index - 1) }",
        "    unsafe { OTHERS.load(Relaxed).add(index - 1) };\n    &raw mut chimi_runtime_carrier_first")], file=CARRIERS),
]
