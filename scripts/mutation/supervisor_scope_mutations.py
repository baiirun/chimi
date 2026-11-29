"""Mutants of stopping the root supervisors a timed-out scope started
(CHI-237): the scheduler records the scope a root was started in, stops it
when the task leaves that scope after it fired, waits for it before the
exit returns, and moves it down when the scope is left normally.

Run: scripts/mutation/mutate.py scripts/mutation/supervisor_scope_mutations.py
Judged by the compiled programs in tests/resources.rs. Results:
scripts/mutation/supervisor_scope_results.txt.

Left out as equivalent: matching roots of any owner rather than the task's
own. Scope ids are unique across the scheduler, so a scope names one task.
"""

CRATE = "compiler/chimi"

FIBER = "../../runtime/chimi-fiber/src"
SCOPE = f"{FIBER}/scheduler/scope.rs"
PROCESS = f"{FIBER}/scheduler/process.rs"


def resources(name, file, edits):
    return dict(name=name, file=file, edits=edits, targets=["resources"])


MUTATIONS = [
    resources("a root records no start scope", PROCESS, [(
        "        record.started_in_scope = started_in_scope;",
        "        record.started_in_scope = None;")]),
    resources("a root records the outermost scope", PROCESS, [(
        "                .and_then(|record| record.scopes.last().map(|entry| entry.id))",
        "                .and_then(|record| record.scopes.first().map(|entry| entry.id))")]),
    resources("scope exit does not wait for its roots", SCOPE, [(
        "            if !self.scope_roots(task, &leaving).is_empty() {\n                return ScopeExit::Pending;\n",
        "            if false {\n                return ScopeExit::Pending;\n")]),
    resources("scope exit does not stop its roots", SCOPE, [(
        "            let roots = self.scope_roots(task, &leaving);\n            self.stop_roots(roots);\n",
        "            let _roots = self.scope_roots(task, &leaving);\n")]),
    resources("scope exit stops its roots before its children drain", SCOPE, [(
        "            if !self.scope_children(task, &leaving).is_empty() {\n                return ScopeExit::Pending;\n            }\n            let roots = self.scope_roots(task, &leaving);\n            self.stop_roots(roots);\n",
        "            let roots = self.scope_roots(task, &leaving);\n            self.stop_roots(roots);\n            if !self.scope_children(task, &leaving).is_empty() {\n                return ScopeExit::Pending;\n            }\n")]),
    resources("a retired root does not wake the scope exit", PROCESS, [(
        "            self.finish_draining(owner);\n            self.wake_scope_exit(owner);\n        }\n        self.resume_blocked",
        "            self.finish_draining(owner);\n        }\n        self.resume_blocked")]),
    resources("leaving a scope does not move its roots down", SCOPE, [(
        "        self.move_scope_roots(task, &leaving, below);",
        "        let _ = below;")]),
]
