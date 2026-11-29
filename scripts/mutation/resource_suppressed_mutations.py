"""Mutants of keeping Resource.scoped's losing outcome as a suppressed cause
(CHI-236), on both backends: the losing outcome is attached to the winner's
cause with its reason, and a losing success attaches nothing.

Run: scripts/mutation/mutate.py scripts/mutation/resource_suppressed_mutations.py
Judged by the std-tests/resource programs on both backends, and the
outranking order of a cancelled use by tests/resources.rs.
Results: scripts/mutation/resource_suppressed_results.txt.
"""

CRATE = "compiler/chimi"

SCOPES = "../../runtime/chimi-runtime/src/intrinsics/scopes.rs"
CAUSES = "../../runtime/chimi-runtime/src/intrinsics/causes.rs"
INTERPRETER = "src/execution/resource_operations.rs"


def resource(name, file, edits):
    return dict(name=name, file=file, edits=edits, targets=["std_modules"], filter="standard_")


def native(name, edits):
    return dict(name=name, file=SCOPES, edits=edits, targets=["resources"],
                filter="a_timed_out_use_outranks_a_failing_release")


MUTATIONS = [
    resource("native scoped keeps no losing outcome", SCOPES, [(
        "        if (*loser).kind == ControlKind::SUCCESS {\n            return winner;",
        "        if true {\n            return winner;")]),
    resource("native scoped marks a replaced use as cleanup", SCOPES, [(
        "(released, used, REASON_DISPLACED)",
        "(released, used, REASON_CLEANUP)")]),
    resource("native scoped marks a losing release as displaced", SCOPES, [(
        "(used, released, REASON_CLEANUP)",
        "(used, released, REASON_DISPLACED)")]),
    resource("native scoped keeps a losing success", SCOPES, [(
        "        if (*loser).kind == ControlKind::SUCCESS {\n            return winner;\n        }\n",
        "")]),
    resource("native suppressed cause keeps no reason", CAUSES, [(
        "        set(marked, Slot::REASON, int(reason));",
        "        let _ = reason;")]),
    resource("interpreter scoped keeps no losing outcome", INTERPRETER, [(
        "        (Some(cause), Some(lost)) => {",
        "        (Some(cause), Some(lost)) if false => {")]),
    resource("interpreter scoped marks a replaced use as cleanup", INTERPRETER, [(
        "        (released, used, Suppression::Displaced)",
        "        (released, used, Suppression::Cleanup)")]),
    resource("interpreter scoped marks a losing release as displaced", INTERPRETER, [(
        "        (used, released, Suppression::Cleanup)",
        "        (used, released, Suppression::Displaced)")]),
    resource("native scoped lets a failing release outrank a use defect", SCOPES, [(
        "        let use_wins = (*used).kind == ControlKind::DEFECT\n            || (",
        "        let use_wins = (")]),
    resource("native scoped lets a use outrank a release defect", SCOPES, [(
        "            || ((*released).kind != ControlKind::DEFECT\n                && (",
        "            || ((")]),
    native("native scoped lets a failing release outrank a cancelled use", [(
        "                && ((*used).kind == ControlKind::CANCEL\n                    || !matches!",
        "                && (!matches!")]),
    # Removed as unreachable from a program today: "native scoped leaves a
    # winning failure unlocated". A winning failure without a location needs a
    # release that is itself a public native std function of type fn(H) -> Void
    # that fails, and none exists; a release written in Chimi is located where
    # it raises. The stamp stays so both backends treat winner and loser alike.
    resource("native scoped leaves a losing failure unlocated", SCOPES, [(
        "control_cause(located(loser))",
        "control_cause(loser)")]),
    resource("native suppressed cause swaps the winner and the loser", SCOPES, [(
        "cause_with_suppressed(control_cause(winner), control_cause(located(loser)), reason)",
        "cause_with_suppressed(control_cause(located(loser)), control_cause(winner), reason)")]),
    resource("interpreter scoped lets a failing release outrank a use defect", INTERPRETER, [(
        "        (Control::Defect { .. }, _) => true,\n",
        "")]),
    resource("interpreter scoped lets a use outrank a release defect", INTERPRETER, [(
        "        (_, Control::Defect { .. }) => false,\n",
        "")]),
    # Removed as unreachable from a program today: "interpreter scoped lets a
    # failing release outrank a cancelled use". The interpreter has no
    # Task.timeout or Task.cancel, and its only cancellation (a test-only
    # cancellation_requested flag) cancels the release too. The native mutant
    # above is judged by tests/resources.rs.
    resource("interpreter scoped leaves failures unlocated", INTERPRETER, [(
        "        Control::Failure(value, trail) if trail.cause.is_none() && trail.origin.is_none() => {",
        "        Control::Failure(value, trail) if false && trail.cause.is_none() && trail.origin.is_none() => {")]),
]
