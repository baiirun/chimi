"""Mutants of freeing an abandoned fiber's heap (CHI-284): the run hands the
scheduler the hook, the hook frees the heap the carrier names (never the main
heap), and the teardown closes every open region, freeing its young chunks,
young list, survivors and adopted fragments, before the heap itself.

Run: scripts/mutation/mutate.py scripts/mutation/abandoned_heap_mutations.py
Judged by tests/bindings.rs an_abandoned_forced_body_closes_the_handles_its_values_name
(a forced body's connection, and one accepted in an open loop pass, close)
and the native heap fixture of tests/cli.rs (every allocation of a heap
abandoned with open regions is freed, under AddressSanitizer).
Results: scripts/mutation/abandoned_heap_results.txt.
"""

CRATE = "compiler/chimi"

RUNTIME = "../../runtime/chimi-runtime/src"
RUN = f"{RUNTIME}/run.rs"
ENTRY = f"{RUNTIME}/intrinsics/task_entry.rs"
FRAGMENT = f"{RUNTIME}/heap/fragment.rs"
ABI = "../../runtime/chimi-fiber/src/scheduler/process_abi.rs"


def e2e(name, file, old, new):
    return dict(name=name, file=file, edits=[(old, new)], targets=["bindings"],
                filter="an_abandoned_forced_body")


def heap(name, file, old, new):
    return dict(name=name, file=file, edits=[(old, new)], targets=["cli"],
                filter="native_per_owner_heaps")


MUTATIONS = [
    e2e("the run gives the scheduler no hook", RUN,
        "        release_abandoned_heap: chimi_runtime_release_abandoned_heap_v1 as *const c_void,",
        "        release_abandoned_heap: ptr::null(),"),
    e2e("the scheduler drops the host's hook", ABI,
        "        release_abandoned_heap: config.release_abandoned_heap,\n",
        "        release_abandoned_heap: None,\n"),
    e2e("the hook frees nothing", ENTRY,
        "        if heap.is_null() || heap == &raw mut chimi_runtime_main_heap {\n            return;",
        "        if true {\n            return;"),
    e2e("a region's young chunks are kept", FRAGMENT,
        "            young::reset_chunks(here, scope, false);\n            area_release_all(here, &raw mut (*scope).young);",
        "            area_release_all(here, &raw mut (*scope).young);"),
    heap("a region's chunk counts are not flushed", FRAGMENT,
         "            young::flush_counts(here, scope);\n            young::reset_chunks(here, scope, false);",
         "            young::reset_chunks(here, scope, false);"),
    heap("a region's young list is kept", FRAGMENT,
         "            area_release_all(here, &raw mut (*scope).young);\n            area_release_all(here, &raw mut (*scope).survivors);",
         "            area_release_all(here, &raw mut (*scope).survivors);"),
    heap("a region's survivors are kept", FRAGMENT,
         "            area_release_all(here, &raw mut (*scope).survivors);\n            while !(*scope).adopted.is_null() {",
         "            while !(*scope).adopted.is_null() {"),
    heap("a region's adopted fragments are kept", FRAGMENT,
         "                area_release_all(here, area);\n                area_free(here, area);\n            }\n            scope = (*scope).parent;",
         "            }\n            scope = (*scope).parent;"),
    heap("only the innermost region is closed", FRAGMENT,
         "            scope = (*scope).parent;\n        }\n        (*heap).innermost = ptr::null_mut();",
         "            scope = ptr::null_mut();\n        }\n        (*heap).innermost = ptr::null_mut();"),
    heap("the heap itself is kept", FRAGMENT,
         "        (*heap).innermost = ptr::null_mut();\n        heap_destroy(here, heap);",
         "        (*heap).innermost = ptr::null_mut();"),
]
