"""Mutants of the runtime output schema's name (CHI-212): every writer says
`chimi.runtime.v2` and every reader refuses another name.

Run: scripts/mutation/mutate.py scripts/mutation/runtime_schema_mutations.py
Results: scripts/mutation/runtime_schema_results.txt.
"""

CRATE = "compiler/chimi"

RUNTIME = "../../runtime/chimi-runtime/src"


def mutant(name, file, edits, targets, filter=""):
    return dict(name=name, file=file, edits=edits, targets=targets, filter=filter)


MUTATIONS = [
    mutant("the native outcome says v1", f"{RUNTIME}/outcome.rs", [(
        'out.bytes(b"{\\"schema\\":\\"chimi.runtime.v2\\",");',
        'out.bytes(b"{\\"schema\\":\\"chimi.runtime.v1\\",");')], ["std_modules"], "standard_"),
    mutant("native telemetry says v1", f"{RUNTIME}/telemetry.rs", [(
        'self.bytes(b"{\\"schema\\":\\"chimi.runtime.v2\\",\\"event\\":");',
        'self.bytes(b"{\\"schema\\":\\"chimi.runtime.v1\\",\\"event\\":");')], ["trace_show"]),
    mutant("the interpreter's success outcome says v1", "src/execution.rs", [(
        '"{\\"schema\\":\\"chimi.runtime.v2\\",\\"outcome\\":\\"success\\",\\"value\\":",',
        '"{\\"schema\\":\\"chimi.runtime.v1\\",\\"outcome\\":\\"success\\",\\"value\\":",')], ["std_modules"], "standard_"),
    mutant("trace readers accept v1", "src/trace_view.rs", [(
        'pub(crate) const SCHEMA: &str = "chimi.runtime.v2";',
        'pub(crate) const SCHEMA: &str = "chimi.runtime.v1";')], ["trace_show", "trace_export"]),
    mutant("the process lab expects v1", "src/process_lab/transcript.rs", [(
        'const SCHEMA: &str = "chimi.runtime.v2";',
        'const SCHEMA: &str = "chimi.runtime.v1";')], ["lib"], "transcript"),
]
