"""Mutants of the default carrier count: one carrier per core the process
may run on when `--carriers` is not given (parallel-scheduler.md, step 3
item 6, decided 2026-11-23).

Run: scripts/mutation/mutate.py --timeout 300 scripts/mutation/default_carriers_mutations.py
Results: scripts/mutation/default_carriers_results.txt.
"""

CRATE = "compiler/chimi"

C = "runtime/native/runtime.c"
PROCESS_END = "../../runtime/chimi-runtime/src/process_end.rs"


def m(name, old, new, file=PROCESS_END):
    return dict(name=name, file=file, edits=[(old, new)], targets=["carriers"], filter="")


MUTATIONS = [
    m("a given count is replaced by the default",
      "  if (!options.carriers_given) runtime.carriers = chimi_runtime_default_carriers_v1(runtime.virtual_clock, simulation);",
      "  runtime.carriers = chimi_runtime_default_carriers_v1(runtime.virtual_clock, simulation);", C),
    m("the virtual clock takes a carrier per core",
      "    if simulation || !crate::scheduler::requires_scheduler() || virtual_clock {",
      "    if simulation || !crate::scheduler::requires_scheduler() || (virtual_clock && false) {"),
    m("the default stays one carrier",
      "    if cores <= 1 {",
      "    if cores >= 1 {"),
    m("the default counts one core too few",
      "    cores.min(i64::from(CARRIERS_MAX)) as u32",
      "    cores.min(i64::from(CARRIERS_MAX)) as u32 - 1"),
]
