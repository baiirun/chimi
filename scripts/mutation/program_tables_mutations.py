"""Mutants of the shared values and the program-table lookups (CHI-305 step 5,
phase 8, twenty-first PR).

Run: scripts/mutation/mutate.py scripts/mutation/program_tables_mutations.py
Each mutant must turn the language suite red, except the cause-location one,
which a rendered root cause in task_combinators catches.
"""

CRATE = "compiler/chimi"

STANDARD = "../../runtime/chimi-runtime/src/intrinsics/standard.rs"


def m(name, old, new, targets=("language",), test_filter=""):
    return dict(name=name, file=STANDARD, edits=[(old, new)], targets=list(targets), filter=test_filter)


MUTATIONS = [
    m("the shared True is false",
      "        if index == 2 {\n            (*value).payload.boolean = true;\n        }\n",
      ""),
    m("a process name's label is off by one",
      "        let named = symbol((name - 1) as u32);",
      "        let named = symbol(name as u32);"),
    m("every constructor has ordinal 0",
      "    unsafe { (*(&raw const CHIMI_CONSTRUCTORS).cast::<Constructor>().add(symbol(index).constructor as usize)).ordinal }",
      "    unsafe { (*(&raw const CHIMI_CONSTRUCTORS).cast::<Constructor>().add(symbol(index).constructor as usize)).ordinal * 0 }"),
    m("every node has the first node's location",
      "        let shape = &*(&raw const CHIMI_NODES).cast::<Node>().add(node as usize);",
      "        let shape = &*(&raw const CHIMI_NODES).cast::<Node>().add(0 * node as usize);",
      ("task_combinators",), "a_root_task_all_failure_reports_its_sibling_causes"),
]
