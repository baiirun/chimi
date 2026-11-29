"""Mutants of the clock tidy (CHI-221): the named `clock` need on both sides,
the `std/clock` list derived from each function's module, and one
`Clock.sleep` path for a bound provider and the execution clock.

Run: scripts/mutation/mutate.py scripts/mutation/clock_tidy_mutations.py
Judged by tests/clock.rs.
Results: scripts/mutation/clock_tidy_results.txt.
"""

CRATE = "compiler/chimi"

CLOCKS = "../../runtime/chimi-runtime/src/intrinsics/clocks.rs"
EVAL = "../../runtime/chimi-runtime/src/eval.rs"
STANDARD = "src/standard.rs"


def m(name, file, old, new):
    return dict(name=name, file=file, edits=[(old, new)], targets=["clock"], filter="")


MUTATIONS = [
    m("Clock.sleep always uses the execution clock", CLOCKS,
      "        let bound = !(*(*call.environment).requirements.add(CHIMI_CLOCK_REQUIREMENT_SLOT as usize)).is_null();",
      "        let bound = false;"),
    m("Clock.sleep reads a bound provider's now but parks on the execution clock", CLOCKS,
      "        if bound {\n            clock_method(call, c\"sleep_until\", &mut [instant(until)])",
      "        if false {\n            clock_method(call, c\"sleep_until\", &mut [instant(until)])"),
    m("Clock.sleep parks until now", CLOCKS,
      "        let Some(until) = now.checked_add(nanoseconds) else {",
      "        let Some(until) = now.checked_add(0) else {"),
    m("Clock.sleep wraps past the Instant range", CLOCKS,
      "        let Some(until) = now.checked_add(nanoseconds) else {",
      "        let Some(until) = Some(now.wrapping_add(nanoseconds)) else {"),
    m("the runtime's clock need has another name", EVAL,
      "const CLOCK_NEED: &[u8] = b\"clock\";",
      "const CLOCK_NEED: &[u8] = b\"clocks\";"),
    m("the compiler's clock need has another name", STANDARD,
      "pub(crate) const CLOCK_NEED: &str = \"clock\";",
      "pub(crate) const CLOCK_NEED: &str = \"clocks\";"),
    m("Clock.sleep counts as a native-only clock operation", STANDARD,
      "        (matches!(self.module(), Some(StandardModule::Clock)) && !matches!(self, Self::ClockSleep))",
      "        matches!(self.module(), Some(StandardModule::Clock))"),
    m("the std/clock functions are not native-only", STANDARD,
      "        (matches!(self.module(), Some(StandardModule::Clock)) && !matches!(self, Self::ClockSleep))\n            || ",
      "        "),
    m("Task.deadline is not native-only", STANDARD,
      "            || matches!(self, Self::TaskTimeout | Self::TaskDeadline)",
      "            || matches!(self, Self::TaskTimeout)"),
]
