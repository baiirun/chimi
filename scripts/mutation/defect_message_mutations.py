"""Mutants of keeping U+0000 in a defect message (CHI-194): the runtime
stores each U+0000 of a message as C0 80 so the C string does not end early,
reads it back where the message becomes Text or JSON, and the interpreter
no longer cuts the message at the first U+0000.

Run: scripts/mutation/mutate.py scripts/mutation/defect_message_mutations.py
Judged by the tests whose names hold "nul_bytes" in tests/language.rs and
tests/testing.rs. Results: scripts/mutation/defect_message_results.txt.
"""

CRATE = "compiler/chimi"

RUNTIME = "../../runtime/chimi-runtime/src"
MESSAGE = f"{RUNTIME}/defect_message.rs"


def nul(name, file, edits):
    return dict(name=name, file=file, edits=edits, targets=["language", "testing"], filter="nul_bytes")


MUTATIONS = [
    nul("a stored message ends at its first U+0000", MESSAGE, [(
        "    if !message.contains(&0) {\n        return Cow::Borrowed(message);",
        "    if true {\n        return Cow::Borrowed(&message[..message.iter().position(|&byte| byte == 0).unwrap_or(message.len())]);")]),
    nul("a U+0000 is stored as itself", MESSAGE, [(
        "            stored.extend_from_slice(&NUL_FORM);",
        "            stored.push(0);")]),
    nul("a stored U+0000 is never read back", MESSAGE, [(
        "    if !stored.windows(2).any(|pair| pair == NUL_FORM) {",
        "    if true {")]),
    nul("an assertion message ends at its first U+0000", f"{RUNTIME}/intrinsics/assertions.rs", [(
        "        let stored = crate::defect_message::stored_form(bytes_of(text));\n        defect_with(copy_bytes(stored.as_ptr().cast(), stored.len()), node)",
        "        let bytes = bytes_of(text);\n        let length = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());\n        defect_with(copy_bytes(bytes.as_ptr().cast(), length), node)")]),
    nul("JSON writes the stored form", f"{RUNTIME}/telemetry.rs", [(
        "        self.json(&unsafe { crate::defect_message::bytes(text) });",
        "        self.json(unsafe { core::ffi::CStr::from_ptr(text) }.to_bytes());")]),
    nul("a captured message keeps the stored form", f"{RUNTIME}/intrinsics/scopes.rs", [(
        "            let message = crate::defect_message::bytes((*control).message);",
        "            let message = core::ffi::CStr::from_ptr((*control).message).to_bytes();")]),
    nul("a defect cause keeps the stored form", f"{RUNTIME}/intrinsics/causes.rs", [(
        "                let message = crate::defect_message::bytes((*control).message);",
        "                let message = CStr::from_ptr((*control).message).to_bytes();")]),
    nul("the interpreter cuts a captured message", "src/execution/core_operations.rs", [(
        "                Control::Success(RuntimeValue::Text(message))\n            }\n            Control::Success(value) => not_a_defect",
        "                Control::Success(RuntimeValue::Text(message.split('\\0').next().unwrap_or_default().to_owned()))\n            }\n            Control::Success(value) => not_a_defect")]),
]
