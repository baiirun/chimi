"""Mutants of the fatal exits in Rust (CHI-305 step 5, phase 8, sixteenth PR).

Run: scripts/mutation/mutate.py scripts/mutation/process_end_mutations.py
Results: scripts/mutation/process_end_results.txt.
The host stack guard's and the default carrier count's mutants are in
carrier_tls and default_carriers, retargeted to process_end.rs.
"""

CRATE = "compiler/chimi"

PROCESS_END = "../../runtime/chimi-runtime/src/process_end.rs"


def m(name, old, new):
    return dict(name=name, file=PROCESS_END, edits=[(old, new)], targets=["cli"],
                filter="native_exhausted_memory_ends_the_program_with_70")


MUTATIONS = [
    m("a fatal error exits 1",
      "    chimi_runtime_exit_v1(70)\n}",
      "    chimi_runtime_exit_v1(1)\n}"),
    m("a fatal line has no newline",
      "    unsafe { libc::write(2, line.as_ptr().cast(), length + 1) };",
      "    unsafe { libc::write(2, line.as_ptr().cast(), length) };"),
]
