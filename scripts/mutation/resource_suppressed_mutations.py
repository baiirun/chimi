"""Mutants of keeping Resource.scoped's losing outcome as a suppressed cause
(CHI-236), on both backends: the losing outcome is attached to the winner's
cause with its reason, and a losing success attaches nothing.

Run: scripts/mutation/mutate.py scripts/mutation/resource_suppressed_mutations.py
Judged by the std-tests/resource programs on both backends.
Results: scripts/mutation/resource_suppressed_results.txt.
"""

CRATE = "compiler/chimi"

SCOPES = "../../runtime/chimi-runtime/src/intrinsics/scopes.rs"
CAUSES = "../../runtime/chimi-runtime/src/intrinsics/causes.rs"
INTERPRETER = "src/execution/resource_operations.rs"


def resource(name, file, edits):
    return dict(name=name, file=file, edits=edits, targets=["std_modules"], filter="standard_")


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
]
