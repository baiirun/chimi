"""Mutants of R4 step 3 PR 5d-4: the C runner's `--carriers=<n>`.

Run: scripts/mutation/mutate.py --timeout 600 scripts/mutation/carrier_flag_mutations.py
Results: scripts/mutation/carrier_flag_results.txt.
Each mutant runs tests/carriers.rs.
"""

CRATE = "compiler/chimi"

C = "runtime/native/runtime.c"
RUN = "../../runtime/chimi-runtime/src/run.rs"
STARTUP = "../../runtime/chimi-runtime/src/startup.rs"
MAIN = "../../runtime/chimi-runtime/src/program_main.rs"
CARRIERS = "../../runtime/chimi-runtime/src/carriers.rs"


def m(name, old, new):
    return dict(name=name, file=C, edits=[(old, new)], targets=["carriers"], filter="")


MUTATIONS = [
    dict(m("the count never reaches the scheduler",
           "        carriers: settings.carriers,",
           "        carriers: 1,"), file=RUN),
    dict(m("carrier threads are not bound",
           "        carrier_enter: chimi_runtime_enter_carrier_thread_v1 as *const c_void,",
           "        carrier_enter: ptr::null(),"), file=RUN),
    dict(m("a carrier thread binds carrier 0",
           "    unsafe { chimi_runtime_carrier_bind_v1(chimi_runtime_carrier_at(index as usize)) };\n",
           "    unsafe { chimi_runtime_carrier_bind_v1(chimi_runtime_carrier_at(0)) };\n"), file=CARRIERS),
    dict(m("the carriers are never created",
           "        chimi_runtime_carriers_create_v1(runtime.carriers as usize, simulation);\n",
           ""), file=MAIN),
    dict(m("several carriers run under virtual time",
           "            if runtime.carriers > 1 && runtime.virtual_clock {",
           "            if runtime.carriers > 1 && runtime.virtual_clock && false {"), file=STARTUP),
    dict(m("0 carriers is accepted",
           "if count == 0 || !rest.is_empty() || count > u64::from(CARRIERS_MAX) {",
           "if !rest.is_empty() || count > u64::from(CARRIERS_MAX) {"), file=STARTUP),
    dict(m("the upper bound is off by one",
           "if count == 0 || !rest.is_empty() || count > u64::from(CARRIERS_MAX) {",
           "if count == 0 || !rest.is_empty() || count >= u64::from(CARRIERS_MAX) {"), file=STARTUP),
    dict(m("no upper bound",
           "if count == 0 || !rest.is_empty() || count > u64::from(CARRIERS_MAX) {",
           "if count == 0 || !rest.is_empty() {"), file=STARTUP),
    dict(m("trailing text is accepted",
           "if count == 0 || !rest.is_empty() || count > u64::from(CARRIERS_MAX) {",
           "if count == 0 || count > u64::from(CARRIERS_MAX) {"), file=STARTUP),
    dict(m("a leading sign or space is accepted",
           "let (count, rest) = if value.to_bytes().first().is_some_and(u8::is_ascii_digit) {",
           "let (count, rest) = if true {"), file=STARTUP),
    # The review's crash: a stop forcing a body that never ran, from another
    # carrier, resumed it there while its record named its old home.
    dict(name="a fiber that never ran keeps its old home",
         file="../../runtime/chimi-fiber/src/scheduler.rs",
         edits=[("        if !record.ran {\n            record.carrier = self.current;\n        }\n", "")],
         targets=["carriers"], filter="a_stop_that_forces"),
]
