"""Mutants of R4 step 1: the runtime's per-thread state in one Carrier (CHI-267).

Run: scripts/mutation/mutate.py scripts/mutation/carrier_state_mutations.py
Each mutant must turn the named tests red.
Results: scripts/mutation/carrier_state_results.txt.
"""

CRATE = "compiler/chimi"

R = "runtime/native/runtime.c"
# The scheduler request moved to Rust in CHI-305 step 6.
SCHEDULER = "../../runtime/chimi-runtime/src/scheduler.rs"


def m(name, edits, targets, filter="", file=R):
    return dict(name=name, file=file, edits=edits, targets=targets, filter=filter)


RESTORE = "        ptr::write(&raw mut (*current_carrier()).fiber, fiber);\n"

MUTATIONS = [
    m("a resumed fiber keeps the heap another fiber left current",
      [(RESTORE, "        let _ = fiber;\n")],
      ["task_release", "task_combinators"], file=SCHEDULER),
    m("a resumed fiber gets its heap back but not its allocation target",
      [(RESTORE, "        (*current_carrier()).fiber.heap = fiber.heap;\n")],
      ["task_release", "task_combinators", "cli"], file=SCHEDULER),
    m("the carrier starts with no current heap",
      [("static Carrier carrier_states[CARRIER_COUNT] = {{.fiber = {.heap = &main_heap}}};",
        "static Carrier carrier_states[CARRIER_COUNT];")],
      ["language"], "booleans_stay_booleans"),
    m("a new file-scope counter is added outside the carrier",
      [("void chimi_runtime_set_current_carrier(Carrier *chosen) { carrier_this_thread = chosen; }\n",
        "static unsigned carrier_binds;\n"
        "void chimi_runtime_set_current_carrier(Carrier *chosen) { if (++carrier_binds == 0) abort(); carrier_this_thread = chosen; }\n")],
      ["runtime_state"]),
    m("a function-local static is added outside the carrier",
      [("void chimi_runtime_set_current_carrier(Carrier *chosen) { carrier_this_thread = chosen; }\n",
        "void chimi_runtime_set_current_carrier(Carrier *chosen) {\n"
        "  static unsigned binds;\n  if (++binds == 0) abort();\n  carrier_this_thread = chosen;\n}\n")],
      ["runtime_state"]),
]
