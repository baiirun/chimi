"""Mutants of the runtime's side of the handle counts (CHI-308 step 1): the
split between the scheduler's channel and task counts and the native handle
table. They lived in runtime.c until CHI-305 step 5 phase 8 moved them to
chimi-runtime counted_handles.rs.

Run: scripts/mutation/mutate.py scripts/mutation/handle_count_c_mutations.py
"""

CRATE = "compiler/chimi"

R = "../../runtime/chimi-runtime/src/counted_handles.rs"

MUTATIONS = [
    dict(name="a channel or task value is not counted", file=R, edits=[(
        "        chimi_fiber_handle_retain(key);\n",
        "",
    )], targets=["task_release"], filter=""),
    dict(name="a freed channel or task value is not uncounted", file=R, edits=[(
        "        chimi_fiber_handle_drop(key);\n",
        "",
    )], targets=["task_release"], filter=""),
    dict(name="a retain does not tell the freers to look", file=R, edits=[(
        "        HANDLES_COUNTED.store(true, Relaxed);\n",
        "",
    )], targets=["task_release"], filter=""),
    dict(name="a native handle no value names stays open", file=R, edits=[(
        "        chimi_runtime_native_handle_unreferenced_v1(key);\n",
        "",
    )], targets=["net", "std_exec"], filter=""),
    dict(name="channel endpoints are not counted", file=R, edits=[(
        "            ValueKind::CHANNEL_SENDER | ValueKind::CHANNEL_RECEIVER | ValueKind::CHANNEL_COMPLETION => {\n"
        "                (*value).payload.capability.channel\n"
        "            }\n",
        "",
    )], targets=["cli"], filter="native_dropping_a_channel_frees_its_queued_messages"),
    dict(name="a new execution keeps the last one's native handle counts", file=R, edits=[(
        "    chimi_handle_counts_reset_v1();\n",
        "",
    )], targets=["runtime_state"], filter="the_handle_table_counts_across_threads"),
]
