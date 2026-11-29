"""Mutants of the scheduler's cancellation reasons (CHI-226): the first
reason stands, only a cancelled resume reports one, and a released
cancellation word is no longer inherited.

Run: scripts/mutation/mutate.py scripts/mutation/cancellation_reason_fiber_mutations.py
Judged by the scheduler unit test
a_cancellation_keeps_its_first_reason_and_drops_a_released_word.
Results: scripts/mutation/cancellation_reason_fiber_results.txt.
"""

CRATE = "runtime/chimi-fiber"

SCHEDULER = "src/scheduler.rs"
SCOPE = "src/scheduler/scope.rs"


def m(name, file, old, new):
    return dict(name=name, file=file, edits=[(old, new)], targets=["lib"],
                filter="a_cancellation_keeps_its_first_reason")


MUTATIONS = [
    m("a later reason overwrites the first", SCOPE,
      "            && record.cancel.reason.is_none()\n", ""),
    m("a resume that does not cancel reports a reason", SCOPE,
      "        if command != ChimiFiberCommand::Cancel {\n            return CancelInfo::default();",
      "        if false {\n            return CancelInfo::default();"),
    m("Task.cancel forgets its reason", SCOPE,
      "                reason: Some(reason),\n                inherited: 0,\n            },\n        );\n        self.cancel_task(task, TaskOutcome::Cancelled);",
      "                reason: None,\n                inherited: 0,\n            },\n        );\n        self.cancel_task(task, TaskOutcome::Cancelled);"),
    m("a released word stays inherited", SCHEDULER,
      "                        if record.cancel.inherited == word {",
      "                        if false {"),
]
