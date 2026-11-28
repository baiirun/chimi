"""Mutants of native handle counting: a socket, listener, TLS session or exec
handle that no value names is closed, whichever way its holder ended
(Byron's "Close at any end", 2026-11-17).

Run: scripts/mutation/mutate.py scripts/mutation/native_handle_count_mutations.py
Each mutant must turn `net.rs` `a_socket_no_value_names_is_closed_at_any_end`
red.
Results: scripts/mutation/native_handle_count_results.txt.
"""

CRATE = "compiler/chimi"

R = "../../runtime/chimi-runtime/src/counted_handles.rs"
CALLS = "../../runtime/chimi-runtime/src/intrinsics/binding_calls.rs"
HANDLES = "../../runtime/chimi-runtime/src/handles.rs"


def m(name, edits, file=R):
    return dict(name=name, file=file, edits=edits, targets=["net"],
                filter="a_socket_no_value_names_is_closed_at_any_end")


MUTATIONS = [
    m("a new handle is not counted", [(
        "        chimi_runtime_retain_counted_value(value);\n        value\n", "        value\n")], file=CALLS),
    m("a value never names its handle's key", [(
        "            ValueKind::NATIVE_HANDLE => {\n"
        "                let handle = (*value).payload.handle;\n"
        "                native_handle_key(handle.slot, handle.generation)\n"
        "            }\n", "")]),
    m("an unreferenced handle is not closed", [(
        "    unsafe { close(slot, key as u32, ptr::null(), ptr::null()) };",
        "    let _ = slot;")], file=CALLS),
    m("an unreferenced key ignores the generation", [(
        "            Some(Slot::Open(live)) if live.generation == generation => Some(live),",
        "            Some(Slot::Open(live)) => Some(live),")], file=HANDLES),
    m("a native key is counted like a channel", [(
        "fn uncount_key(key: u64) {\n    if !is_native_key(key) {",
        "fn uncount_key(key: u64) {\n    if true {")]),
]
