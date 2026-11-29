"""Mutants of cancellation causes (CHI-226): a cancellation names its reason,
keeps the frames it picks up across the tasks it passes through, and a
timeout that converts one keeps its context as a link.

Run: scripts/mutation/mutate.py scripts/mutation/cancellation_cause_mutations.py
Judged by the cancellation tests of tests/clock.rs, which build native
programs against the mutated runtime and scheduler.
Results: scripts/mutation/cancellation_cause_results.txt.
"""

CRATE = "compiler/chimi"

EVAL = "../../runtime/chimi-runtime/src/eval.rs"
CAUSES = "../../runtime/chimi-runtime/src/intrinsics/causes.rs"
CHANNELS = "../../runtime/chimi-runtime/src/intrinsics/channels.rs"
CLOCKS = "../../runtime/chimi-runtime/src/intrinsics/clocks.rs"
ENTRY = "../../runtime/chimi-runtime/src/intrinsics/task_entry.rs"
OUTCOME = "../../runtime/chimi-runtime/src/outcome.rs"
SCHEDULER = "../../runtime/chimi-fiber/src/scheduler.rs"
SCOPE = "../../runtime/chimi-fiber/src/scheduler/scope.rs"
ROOT = "../../runtime/chimi-fiber/src/scheduler/process_abi.rs"


def m(name, file, old, new):
    return dict(name=name, file=file, edits=[(old, new)], targets=["clock"], filter="cancellation")


MUTATIONS = [
    m("a resumed cancellation ignores the child it continues", EVAL,
      "        if inherited != 0 {\n            return cancelled_from(inherited);",
      "        if inherited != 0 && false {\n            return cancelled_from(inherited);"),
    m("a resumed cancellation names no reason", EVAL,
      "        if reason != 0 {\n            (*control).cause = cancellation_cause(reason);",
      "        if reason != 0 && false {\n            (*control).cause = cancellation_cause(reason);"),
    m("a child's cancellation word is ignored", EVAL,
      "        if word != 0 {\n            let control = task_reply(word);",
      "        if word != 0 && false {\n            let control = task_reply(word);"),
    m("Task.result of a cancelled child starts a fresh cancellation", CHANNELS,
      "Scheduler::RESPONSE_CANCELLED => return cancelled_from(request.value),",
      "Scheduler::RESPONSE_CANCELLED => return cancelled(),"),
    m("a child's cancellation is never copied out", ENTRY,
      "        if (*control).kind == ControlKind::CANCEL && (*control).cause.is_null() {",
      "        if (*control).kind == ControlKind::CANCEL {"),
    m("the cancellation handed to a parent loses its frames", CAUSES,
      "        set(copy, Slot::DROPPED_SUPPRESSED, int(0));",
      "        set(copy, Slot::DROPPED_SUPPRESSED, int(0));\n        set(copy, Slot::FRAMES, list_of(ptr::null(), 0));"),
    m("a timed-out failure never links its cancellation", CAUSES,
      "        if cancellation.is_null() || !cause_has_detail(cancellation) {",
      "        if true {"),
    m("a timed-out failure links a cancellation without context", CAUSES,
      "        if cancellation.is_null() || !cause_has_detail(cancellation) {",
      "        if cancellation.is_null() {"),
    m("the linked cancellation keeps the scheduler's summary", CAUSES,
      "        set(renamed, Slot::PAYLOAD, text_value(summary.data().cast(), summary.len()));",
      "        let _ = summary.len();"),
    m("the timeout drops the link it built", CLOCKS,
      "return if cause.is_null() { failed } else { control_with_cause(failed, cause) };",
      "return failed;"),
    m("the outcome record keeps the runner's reason", OUTCOME,
      "out.json(text_bytes(&*cancellation_reason(control_cause(control))));",
      "out.json(b\"requested before the next semantic operation\");"),
    m("a waiting parent inherits no child cancellation", SCHEDULER,
      "                        inherited: self.cancellation_word(task),",
      "                        inherited: 0,"),
    m("a cancelled fiber's word is not kept", SCHEDULER,
      "state if state == ChimiFiberState::Cancelled as u32 && event.value != 0 => {",
      "state if state == ChimiFiberState::Cancelled as u32 && false => {"),
    m("a task result reply carries no cancellation word", SCHEDULER,
      "            request.value = cancellation;",
      "            request.value = 0;"),
    m("Task.cancel is recorded as the owner unwinding", SCHEDULER,
      "        self.cancel_task_for(task, reason);\n        Ok(())",
      "        self.cancel_task_for(task, CancelReason::OwnerUnwound);\n        Ok(())"),
    m("a resume never tells the fiber why", SCOPE,
      "    RESUME_CANCEL.with(|cell| cell.set(context.cancel));",
      "    RESUME_CANCEL.with(|cell| cell.set(CancelInfo::default()));"),
    m("the root's cancellation word is not handed out", ROOT,
      "            value: cancellation,",
      "            value: 0,"),
]
