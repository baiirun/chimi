"""Mutants of the std/cli environment defaults, --color handle, foreign-handle
check and shell completion (CHI-313). Earlier mutants are in cli_mutations.py
and cli_followup_mutations.py.

Run: scripts/mutation/mutate.py scripts/mutation/cli_env_completion_mutations.py
"""

CRATE = "compiler/chimi"
CARGO_TEST_ARGS = ["--release"]

MODULE = "std/cli.chimi"
TERMINAL = "std/terminal.chimi"


def parsing(name, edits, file=MODULE):
    return dict(name=name, file=file, edits=edits, targets=["std_modules"],
                filter="standard_tests_pass_on_both_backends")


def completing(name, edits, test="the_bash_completion_offers_the_words_each_command_takes"):
    return dict(name=name, file=MODULE, edits=edits, targets=["std_cli"], filter=test)


QUOTING = "a_completion_script_keeps_every_name_and_help_text_literal"


MUTATIONS = [
    parsing("a variable wins over the command line", [
        ("    let found = case Text.is_empty(each.spec.env) or given {",
         "    let found = case Text.is_empty(each.spec.env) {")]),
    parsing("an empty variable is a value", [
        ("      Some(value) -> case Text.is_empty(value) {\n        True -> state",
         "      Some(value) -> case False {\n        True -> state")]),
    parsing("no option reads its variable", [
        ("  let (values, from_environment) = fall_back(command, placed, environment)",
         "  let (values, from_environment) = (placed, [])")]),
    parsing("yes is not a flag's on", [
        ('    "yes" -> "true"\n', "")]),
    parsing("off is a flag's on", [
        ('    "off" -> "false"\n', '    "off" -> "true"\n')]),
    parsing("a refused variable value names the option", [
        ("        (CliError.InvalidValue(_, value, expected), True) -> Failure(Stop.Wrong(CliError.InvalidEnvironment(each.spec.env, value, expected)))\n", "")]),
    parsing("usage hides the variable", [
        ('      False -> "${each.spec.help} [env: ${each.spec.env}]"', "      False -> each.spec.help")]),
    parsing("env accepts a positional", [
        ('    (False, _) -> Debug.crash("Cli.env: ${display(handle.spec)} is not an option")\n', ""),
        ("  case (is_option(handle.spec), Text.is_empty(variable)", "  case (True, Text.is_empty(variable)")]),
    parsing("--color is Always when not given", [
        ("        None -> ColorChoice.Auto\n      }", "        None -> ColorChoice.Always\n      }")]),
    parsing("--color never reads as auto", [
        ('    "never" -> Some(ColorChoice.Never)', '    "never" -> Some(ColorChoice.Auto)')]),
    parsing("Never still asks the terminal", [
        ("    ColorChoice.Never -> False", "    ColorChoice.Never -> uses_color(stream)")], file=TERMINAL),
    parsing("Auto is always color", [
        ("    ColorChoice.Auto -> uses_color(stream)", "    ColorChoice.Auto -> True")], file=TERMINAL),
    parsing("get takes another command's handle of the same name", [
        ("  case List.any(parsed.specs, fn(spec) { same(spec, handle.spec) }) {",
         "  case True or List.any(parsed.specs, fn(spec) { same(spec, handle.spec) }) {")]),
    completing("bash does not follow subcommands", [
        ('      "      ${Text.join(nested, "|")}) path=\\"$path \\${COMP_WORDS[i]}\\" ;;",',
         '      "      ${Text.join(nested, "|")}) ;;",')]),
    completing("bash completes no options", [
        ("  List.append(List.append(subs, options), builtin)\n}\n\n// `text`",
         "  List.append(subs, builtin)\n}\n\n// `text`")]),
    completing("bash forgets --version", [
        ('    Some(_) -> ["--help", "-h", "--version"]', '    Some(_) -> ["--help", "-h"]')]),
    completing("a quote is not escaped", [
        ("  \"'${Text.replace(text, \"'\", \"'\\\\''\")}'\"", "  \"'${text}'\"")], QUOTING),
    completing("zsh does not load bashcompinit", [
        ('\\nautoload -U +X bashcompinit && bashcompinit\\n', "\\n")]),
    completing("fish has no --no- form", [
        ('        Kind.Switch -> [main, "complete -c ${program}${condition} -l ${fish_quoted("no-${arg.spec.name}")} -d ${fish_quoted(arg.spec.help)}"]\n', "")]),
    completing("fish options take no value", [
        ('        False -> " -r"', '        False -> ""')]),
    completing("fish leaves a backslash unescaped", [
        ('Text.replace(Text.replace(text, "\\\\", "\\\\\\\\"), "\'", "\\\\\'")', 'Text.replace(text, "\'", "\\\\\'")')], QUOTING),
    completing("bash hands its words to compgen", [
        ('    "  for word in \\"\\${words[@]}\\"; do",\n    "    [[ \\"$word\\" == \\"$cur\\"* ]] && COMPREPLY+=(\\"$word\\")",\n    "  done",\n',
         '    "  COMPREPLY=($(compgen -W \\"\\${words[*]}\\" -- \\"$cur\\"))",\n')], QUOTING),
    parsing("get refuses the handle Cli.env wrapped", [
        ("  and (left.name, left.short, left.help, left.value) == (right.name, right.short, right.help, right.value)",
         "  and (left.name, left.short, left.help, left.value, left.env) == (right.name, right.short, right.help, right.value, right.env)")]),
]
