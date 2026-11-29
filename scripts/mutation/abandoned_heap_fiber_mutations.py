"""Mutants of the scheduler's abandoned-fiber hook (CHI-284): each fiber it
abandons, a forced body or a cancellation unwind that parked again, has its
heap freed by the host exactly once, right after that park.

Run: scripts/mutation/mutate.py scripts/mutation/abandoned_heap_fiber_mutations.py
Judged by the scheduler's unit tests; the ones that abandon a fiber are
a_start_issued_in_a_cancellation_unwind_still_releases_its_context,
a_forced_body_abandoned_at_a_start_still_releases_its_context and
forcing_the_processes_left_ends_them_at_home_as_one_carrier_does.
Results: scripts/mutation/abandoned_heap_fiber_results.txt.
"""

CRATE = "runtime/chimi-fiber"

SCHEDULER = "src/scheduler.rs"
PROCESS = "src/scheduler/process.rs"


def m(name, file, old, new, filter):
    return dict(name=name, file=file, edits=[(old, new)], targets=["lib"], filter=filter)


FORGET = 'std::mem::forget(self.tasks.get_mut(&task).expect("abandoned task").fiber.take());'

MUTATIONS = [
    m("an abandoned fiber's heap is never freed", SCHEDULER,
      "            unsafe { release(context) };\n        }\n        let record = self.tasks.get_mut(&task).expect(\"abandoned task\");",
      "        }\n        let record = self.tasks.get_mut(&task).expect(\"abandoned task\");",
      ""),
    m("an abandoned fiber's heap is freed twice", SCHEDULER,
      "            unsafe { release(context) };\n        }\n        let record = self.tasks.get_mut(&task).expect(\"abandoned task\");",
      "            unsafe { release(context) };\n            unsafe { release(context) };\n        }\n        let record = self.tasks.get_mut(&task).expect(\"abandoned task\");",
      ""),
    m("an unwind that parks again keeps its heap", SCHEDULER,
      "        if cleanup_parked {\n            self.abandon_parked_fiber(task);\n        }",
      "        if cleanup_parked {\n            " + FORGET + "\n        }",
      ""),
    m("a forced body that parks again keeps its heap", PROCESS,
      "        self.abandon_parked_fiber(task);\n        let record = self.tasks.get_mut(&task).expect(\"forced incarnation\");",
      "        " + FORGET + "\n        let record = self.tasks.get_mut(&task).expect(\"forced incarnation\");",
      ""),
]
