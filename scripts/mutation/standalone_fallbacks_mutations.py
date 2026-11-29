"""Mutants of the scheduler's fallbacks for programs linked without it
(chimi-runtime-standalone; CHI-305 step 6).

Run: scripts/mutation/mutate.py scripts/mutation/standalone_fallbacks_mutations.py
Each mutant must turn the language suite red.
"""

CRATE = "compiler/chimi"

STANDALONE = "../../runtime/chimi-runtime-standalone/src/lib.rs"


def m(name, old, new):
    return dict(name=name, file=STANDALONE, edits=[(old, new)], targets=["language"], filter="")


MUTATIONS = [
    m("a program without the scheduler sees a pending cancel",
      "    extern \"C\" fn chimi_fiber_scope_cancel_pending() -> u32 {\n        0\n",
      "    extern \"C\" fn chimi_fiber_scope_cancel_pending() -> u32 {\n        1\n"),
    m("a cancel without the scheduler would end only a scope",
      "    extern \"C\" fn chimi_fiber_cancel_is_terminal() -> u32 {\n        1\n",
      "    extern \"C\" fn chimi_fiber_cancel_is_terminal() -> u32 {\n        0\n"),
    m("a program without the scheduler sees scope polls",
      "    extern \"C\" fn chimi_fiber_scope_polls() -> u32 {\n        0\n",
      "    extern \"C\" fn chimi_fiber_scope_polls() -> u32 {\n        1\n"),
]
