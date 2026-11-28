"""Mutants of counting task handles (CHI-264 parts 2 and 3), in chimi-runtime
counted_handles.rs since CHI-305 step 5 phase 8.

Run: scripts/mutation/mutate.py scripts/mutation/task_handle_mutations.py
Each mutant must turn the task-release tests red.
Results: scripts/mutation/task_handle_results.txt.
"""

CRATE = "compiler/chimi"

RUNTIME = "../../runtime/chimi-runtime/src/counted_handles.rs"


def handle(name, edits):
    return dict(name=name, file=RUNTIME, edits=edits, targets=["task_release"], filter="")


MUTATIONS = [
    handle("task handles are not counted", [(
        "            ValueKind::TASK => (*value).payload.task | TASK_HANDLE_KEY,\n",
        "")]),
    handle("a copied task handle is not retained", [(
        "    if key != 0 {\n        count_key(key);",
        "    if key != 0 && key & TASK_HANDLE_KEY == 0 {\n        count_key(key);")]),
    handle("a freed allocation keeps its task handle counted", [(
        "    if key != 0 {\n        uncount_key(key);",
        "    if key != 0 && key & TASK_HANDLE_KEY == 0 {\n        uncount_key(key);")]),
    dict(name="a dead task handle in a loop pass is not dropped",
         file="../../runtime/chimi-runtime/src/heap/young.rs",
         edits=[("                if handles && (*header).kind == AllocationKind::VALUE {\n",
                 "                if handles && (*header).kind == AllocationKind::VALUE\n"
                 "                    && (*header.add(1).cast::<crate::heap::layout::Value>()).kind\n"
                 "                        != crate::heap::layout::ValueKind::TASK\n"
                 "                {\n")],
         targets=["task_release"], filter=""),
    dict(name="an unrun child's captures are never released",
         file="../../runtime/chimi-runtime/src/run.rs",
         edits=[("        release_task_context: chimi_runtime_release_task_context_v1 as *const c_void,\n",
                 "        release_task_context: ptr::null(),\n")],
         targets=["cli"], filter="native_cancelling_a_child_before_it_runs_frees_its_captures"),
    dict(name="the scheduler ignores a task release", file="../../runtime/chimi-fiber/src/scheduler.rs",
         edits=[("                    let _ = self.release_task(TaskId(id));",
                 "                    let _ = id;")],
         targets=["task_release"], filter=""),
    dict(name="the memory report omits the task peak", file="../../runtime/chimi-runtime/src/reports.rs",
         edits=[("        out.unsigned(chimi_scheduler_peak_task_records() as u64);",
                 "        out.unsigned(0);")],
         targets=["task_release"], filter=""),
]
