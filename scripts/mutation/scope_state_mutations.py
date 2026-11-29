"""Mutants of a scope entry's single state value (CHI-221): armed, draining,
fired, delivered, with the deadline timer held only while not yet fired.

Run: scripts/mutation/mutate.py scripts/mutation/scope_state_mutations.py
Judged by the programs of tests/testing.rs (Test.capture_defect drains its
scope), tests/resources.rs, tests/clock.rs, tests/wait.rs and the std-tests,
which reach the scheduler's scopes through the native runtime
(the scheduler's own unit tests drive few scope paths).
Results: scripts/mutation/scope_state_results.txt.
"""

CRATE = "compiler/chimi"

P = "../../runtime/chimi-fiber/src/scheduler/scope.rs"


def m(name, old, new):
    return dict(name=name, file=P, edits=[(old, new)], targets=["testing", "resources", "clock", "wait", "std_modules"], filter="")


MUTATIONS = [
    m("a delivered scope no longer counts as fired",
      "        matches!(self, Self::Fired | Self::Delivered)",
      "        matches!(self, Self::Fired)"),
    m("leaving a draining scope does not wait for its children",
      "        !matches!(self, Self::Armed { .. })",
      "        matches!(self, Self::Fired | Self::Delivered)"),
    m("cancelling a scope's children leaves it armed",
      "            record.scopes[index].state = ScopeState::Draining { timer };",
      "            record.scopes[index].state = ScopeState::Armed { timer };"),
    # Removed as unreachable: "a draining scope loses its deadline timer" and
    # "a fired timer stays armed". Only Test.capture_defect drains a scope,
    # and its scope has no deadline, so a draining entry never holds a timer;
    # a timer left on an entry after it fired is one the scheduler already
    # removed, so cancelling or polling it again finds nothing.
    m("an entered scope arms no timer",
      "        record.scopes.last_mut().expect(\"pushed entry\").state = ScopeState::Armed { timer: Some(timer) };",
      "        let _ = timer;"),
    # Removed as unreachable from a program: "a delivered cancellation does
    # not stop a second one". After a cancellation is delivered the task runs
    # no program code outside a masked release before it leaves the scope (a
    # cancellation cannot be caught), so no later cancellation point sees the
    # delivered entry's slice.
    m("leaving a delivered scope says nothing was delivered",
      "            delivered: entry.state == ScopeState::Delivered,",
      "            delivered: false,"),
    # Removed as unreachable from a program: "a bare park is not withdrawable".
    # Compiled programs always park on a request (chimi-runtime only calls
    # chimi_fiber_request); only the fiber crate's own tests and the
    # hand-written process-lab kernel_faults.c park bare.
]
