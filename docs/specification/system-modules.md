# System Modules

## Status

This is the normative contract for the Phase 6c system modules of the
[language completion plan](../plans/language-completion-plan.md) (CHI-209):
the modules a command-line tool or a service uses to reach its operating
system. It covers runner-provided capabilities, `std/path`, `std/env`,
`std/fs`, and `std/signal` (CHI-246 to CHI-249), `std/exec` (CHI-250) and
`std/terminal` (CHI-251), and `std/cli` (CHI-252).

The words MUST, MUST NOT, SHOULD, SHOULD NOT, and MAY are normative. The
modules follow the [standard library conventions](standard-library-conventions.md)
and the [host capability rules](host-capabilities-and-execution-properties.md).
Targets are macOS and Linux, so paths follow POSIX.

## Goals

- A function that reaches the operating system says so in its signature, with
  a `needs` entry, and a test replaces that access with a fake through `using`,
  as it already does for `clock`.
- Each module's capability is a small interface written in Chimi, so a fake
  is a record of a few functions and the rest of the module is ordinary Chimi
  over them.
- No ambient authority: no public function hands out the host's provider, so
  the only code that reads the real environment is code whose needs reach
  `main`.

## Runner-provided capabilities

A standard module MAY declare an interface that the runner closes on `main`.
Each one has a **fixed need name**, listed with it in the registry
(`operations.rs` `RUNNER_PROVIDERS`):

| Interface | Need name | Provider |
| --- | --- | --- |
| `std/env.Environment` | `environment` | `std/env.host` |
| `std/fs.Files` | `files` | `std/fs.host` |
| `std/signal.Signals` | `signals` | `std/signal.host` |
| `std/net.Network` | `network` | `std/net.system` ([network modules](network-modules.md#stdnet)) |
| `std/exec.Commands` | `commands` | `std/exec.system` |
| `std/terminal.Terminal` | `terminal` | `std/terminal.host` |
| `std/log.Log` | `log` | `std/log.host` ([observability modules](observability.md#stdlog)) |
| `std/metrics.Metrics` | `metrics` | `std/metrics.host` ([observability modules](observability.md#stdmetrics)) |

Rules:

- A need on `main` of such an interface under its fixed name MUST be closed by
  the runner. Under any other name it is an ordinary need, so `main` fails with
  `E5002` unless it supplies it with `using`. One name per authority keeps every
  function that reads it on the same row entry, as `clock: Clock` does.
- The runner closes the need by evaluating the module's private provider
  function once, before `main`'s body runs, and binding the result as if
  `main` were called `using { <need>: <provider>() }`. A `using` inside `main`
  that supplies the same need takes precedence for the code it encloses.
- The provider function and the host operations it is built from MUST be
  private (`N3106` for host operations), so no code can take the capability
  without declaring the need.
- The test provider plan does not close these needs: a test that reaches one
  without supplying it with `using` is rejected with `T4400`, so a test never
  reads the machine by accident.
- A constant cannot reach one: its initializer would need a provider
  (`T4322`), and constant evaluation also rejects a host operation by name.
- A host operation checks cancellation before it enters the operating system,
  as the host capability rules require.

The older capabilities `Console` and `FileSystem` keep their rules (any need
name, built into the compiler) until `std/io` is rewritten over these
modules.

## std/path

```text
pub native type Path

pub fn from(text: Text) -> Path
pub fn to_text(path: Path) -> Text
pub fn join(path: Path, part: Text) -> Path
pub fn is_absolute(path: Path) -> Bool
pub fn parts(path: Path) -> List<Text>
pub fn name(path: Path) -> Option<Text>
pub fn stem(path: Path) -> Option<Text>
pub fn extension(path: Path) -> Option<Text>
pub fn parent(path: Path) -> Option<Path>
pub fn replace_extension(path: Path, extension: Text) -> Path
pub fn normalize(path: Path) -> Path
```

- `Path` MUST be the one path type of the standard library. `std/io`'s `Path`
  (returned by `IO.path`) is the same type: when `std/path` is loaded,
  `import std/io.{Path}` names `std/path.Path`. At run time a `Path` is its
  text on both backends; equality and order are the text's.
- Every function works on the text alone and MUST NOT consult the file system.
- `join` MUST append `part`, without its leading `/`s, with exactly one `/`
  between the two, even when `part` starts with `/`; an empty `part` leaves the
  path as it is, and an empty path gives `part` without its leading `/`s. Joining never replaces the base path, unlike Rust's
  `Path::join` and Python's `/`: a name read from input stays inside the
  directory it was joined to, and `..` is removed only by `normalize`. This is
  Go's `filepath.Join` and Node's `path.join` without their cleaning.
- `parts` lists the components, with `"/"` first for an absolute path, and
  leaves out empty components and `.`.
- `name` is the last component, ignoring a trailing `/`; it is `None` when
  there is none or it is `..`.
- `extension` is the text after the last `.` of `name`; it is `None` when there
  is no `.`, nothing follows it, or the only `.` starts the name (`.bashrc`).
  `stem` is `name` without `.` and the extension.
- `parent` removes the last component: `/` for `/etc`, `.` for a single
  relative name, and `None` for `/`, `.`, and the empty path.
- `normalize` is Go's `filepath.Clean`: repeated `/` and `.` are removed, `..`
  removes the name before it, a leading `..` of a relative path stays, one
  directly under `/` is dropped, and the empty path is `.`. Because it reads
  only the text, it can disagree with the operating system across a symbolic
  link.

## std/env

```text
pub interface Environment {
  variables: fn() -> List<(Text, Text)>
  current_directory: fn() -> Option<Path>
}
pub enum EnvError { NoCurrentDirectory }

pub fn get(name: Text) -> Option<Text>          needs { environment: Environment }
pub fn all() -> Map<Text, Text>                 needs { environment: Environment }
pub fn current_directory() -> Path              needs { environment: Environment }
                                                // fails with EnvError
```

- The runner's provider lists the process environment in the order the
  operating system keeps it (`environ`) and leaves out a variable whose name
  or value is not UTF-8. Its `current_directory` is `None` when the working
  directory was removed, cannot be read, or is not UTF-8.
- `get` MUST return the first value of `name`, and `all` MUST keep the first
  value of a name the operating system holds twice, as C's `getenv` reads it.
  Names are case-sensitive; an empty value is `Some("")`.
- There is no function that sets or removes a variable: the environment is
  shared by the whole process, Chimi has no mutation, and a child process gets
  its own variables from `std/exec`.
- Program arguments stay `main`'s `List<Text>` parameter. Ending with a chosen
  exit status is `main` returning or failing with a `std/cli.Exit`
  ([std/cli](#stdcli)), not a function of this module: an immediate exit
  would skip `Resource.scoped` releases and the supervisor drain.

## std/fs

```text
pub interface Files {
  open: fn(Path) -> Reader<FsError> errors FsError
  create: fn(Path, WriteMode) -> Writer<FsError> errors FsError
  metadata: fn(Path) -> Metadata errors FsError
  list: fn(Path) -> List<Text> errors FsError
  create_directory: fn(Path) -> Void errors FsError
  remove: fn(Path) -> Void errors FsError
  rename: fn(Path, Path) -> Void errors FsError
}
pub enum WriteMode { Replace, Append, New }
pub enum Kind { File, Directory, Special }
pub struct Metadata                      // read with kind, size, modified
pub enum FsError {
  NotFound(path), PermissionDenied(path), AlreadyExists(path),
  NotADirectory(path), IsADirectory(path), NotEmpty(path), Closed(path),
  Other(path, message),
}

// needs { files: Files }, failing with FsError
pub fn read(path) -> Bytes            pub fn write(path, bytes) -> Void
pub fn read_text(path) -> Text        pub fn write_text(path, text) -> Void
pub fn open(path) -> Reader<FsError>  pub fn append(path, bytes) -> Void
pub fn metadata(path) -> Metadata     pub fn create(path, mode) -> Writer<FsError>
pub fn list(path) -> List<Text>       pub fn create_directory(path) -> Void
pub fn remove(path) -> Void           pub fn create_directories(path) -> Void
pub fn rename(from, to) -> Void

pub fn kind(metadata) -> Kind         pub fn metadata_of(kind, size, modified) -> Metadata
pub fn size(metadata) -> Int          pub fn modified(metadata) -> Timestamp

// test-only (T4401 from main)
pub fn temporary_directory(use: fn(Path) -> T) -> T
pub fn files_within(root: Path) -> <a Files record>
```

- Every failure MUST name the path the operating system refused. The runner's
  provider maps `errno` to the variants on both backends (`ENOENT`, `EACCES`
  or `EPERM`, `EEXIST`, `ENOTDIR`, `EISDIR`, `ENOTEMPTY`); anything else is
  `Other` with the system's message. A path holding U+0000 names no file and
  is `Other(path, "path contains a NUL byte")`.
- `open` and `create` give streams ([byte streams](byte-streams.md)) built with
  `Stream.reader` and `Stream.writer`, so `Stream.copy`, `Stream.read_all`, and
  `Resource.scoped(fn() { Fs.open(path) }, Stream.stop, use)` work on files. A
  read gives chunks of at most 64 KiB. Opening a directory fails with
  `IsADirectory`. A read after `Stream.stop` or a write after `Stream.close`
  fails with `Closed`, never reaching another file: a handle carries a
  generation that closing advances.
- A file that is not a regular file (a pipe, a terminal, a socket) is read and
  written without blocking other tasks on the native backend: the descriptor is
  made non-blocking and a read or write that would block waits with
  `CHIMI_REQUEST_IO_WAIT`. Opening a named pipe still blocks until its other
  end opens, as `open(2)` does.
- `read` and `write` hold the whole file in memory and have no size limit,
  since they are for local files the program chose; `Stream.read_all` with a
  limit is the bounded read. `write` empties the file and writes it in place:
  it is not atomic.
- `create` with `Replace` empties or creates the file, `Append` writes after its
  end, and `New` fails with `AlreadyExists` rather than touch an existing file.
- `metadata` follows symbolic links, so `Kind` has no link variant; `Special`
  is a device, socket, or named pipe. `modified` is a `Timestamp`, so on the
  interpreter, which has no clock, `Fs.modified` defects; `kind` and `size`
  work on both.
- `list` returns the entry names without `.` and `..`, in ascending byte order,
  and fails with `Other` when a name is not UTF-8.
- `remove` removes a file, a symbolic link, or an empty directory (`NotEmpty`
  otherwise); there is no public recursive remove. `rename` replaces a file at
  `to`.
- `create_directories` creates the missing directories from `path` upward and
  stops at the first that exists, so it never touches a directory above them
  (as Rust's `create_dir_all` does). A file in the way fails with
  `AlreadyExists`, or `NotADirectory` when it is above the leaf.
- `temporary_directory(use)` creates a new directory under `$TMPDIR` (else
  `/tmp`), with its symbolic links resolved, runs `use` with it, and removes it
  and everything in it however `use` ends, through `Resource.scoped`. Removal
  does not follow symbolic links out of it.
- `files_within(root)` is the real provider confined to the absolute `root`:
  it refuses, with `PermissionDenied`, a relative path and any path whose
  normalized text is not `root` or under it. A test supplies it with
  `using { files: Fs.files_within(directory) }`. It checks text, so a
  symbolic link inside `root` that points out of it is followed.

## std/signal

```text
pub enum Signal { Hangup, User1, User2 }   // SIGHUP, SIGUSR1, SIGUSR2
pub interface Signals {
  next: fn(List<Signal>) -> Signal
}

// needs { signals: Signals }
pub fn next(wanted: List<Signal>) -> Signal
```

- `next(wanted)` MUST return a pending signal from `wanted` at once, the first
  in `wanted`'s order when several are pending, and otherwise wait, letting
  other tasks run, until one arrives. It defects when `wanted` is empty. It is a
  cancellation point, so it races a timeout or a channel inside `Wait.first`
  through `Wait.task`.
- Each signal is pending at most once: repeats that arrive before a waiter
  takes it coalesce, as the operating system's do. A signal that arrives while
  no task waits for it MUST be kept until one asks for it, and it is never
  dropped by a waiter that is cancelled before it takes it.
- One signal MUST wake one waiter, the one that has waited longest among those
  that want it. Several tasks that must all hear a signal are served by one
  task that waits and a broadcast channel.
- The runner's provider installs the handlers for all three signals when it
  is built, before `main`'s body runs, and never removes them. A program whose
  `main` does not need `signals` keeps the operating system's default actions,
  so SIGHUP ends it. A program that needs `signals` catches all three, even
  those it never waits for, so SIGUSR1 sent to a program that only waits for
  SIGHUP is kept, not fatal.
- SIGINT and SIGTERM are not `Signal` variants: the first one drains and stops
  every program (application lifecycle, G22), and a later one ends it at once.
  A SIGHUP never changes that.
- On the native backend the handler sets one bit per signal and wakes the
  scheduler through the stop signals' pipe; a task waits with
  `CHIMI_REQUEST_SIGNAL_WAIT`. That wait is not a host operation in flight, so
  it never holds virtual time. Under the real clock a program whose tasks all
  wait for signals waits for one instead of reporting a deadlock; under the
  virtual clock, with no injected signal to come, it is a deadlock that names
  `Signal.next`.
- The runner's `--signal=` option takes `HUP`, `USR1`, and `USR2` under the
  virtual clock, as many times as needed (at most 64). Each is latched at its
  instant with a `clock_signal_received` event carrying the signal number; one
  due after `main` ends is never latched and never moves time.
- The interpreter installs no handlers: `next` with the runner's provider
  defects there, saying it requires the native runtime. A test supplies a fake
  `{ next: fn(wanted) { ... } }` with `using`, on both backends.

## std/exec

```text
pub interface Commands {
  start: fn(Command) -> Child errors ExecError
}
pub struct Command { ... }                 // built with the functions below
pub enum Stdio { Inherit, Null, Pipe }
pub struct Child { ... }                   // wait, terminate, kill, release, streams
pub enum Status { Exited(code: Int), Signaled(signal: Int) }
pub enum ExecError {
  NotFound(program: Text), PermissionDenied(program: Text),
  InvalidDirectory(path: Path), Closed(program: Text),
  BrokenPipe(program: Text), Failed(program: Text, message: Text),
}

pub fn command(program: Text, arguments: List<Text>) -> Command
pub fn variable(command: Command, name: Text, value: Text) -> Command
pub fn environment(command: Command, variables: Map<Text, Text>) -> Command
pub fn directory(command: Command, path: Path) -> Command
pub fn stdin(command: Command, stdio: Stdio) -> Command   // and stdout, stderr
pub fn stop_within(command: Command, duration: Duration) -> Command  // 5 s
pub fn program(command: Command) -> Text
pub fn arguments(command: Command) -> List<Text>

// needs { commands: Commands }
pub fn start(command: Command, use: fn(Child) -> T) -> T
pub fn run(command: Command) -> Status
pub fn capture(command: Command) -> { status: Status, output: Bytes, error_output: Bytes }

pub fn input(child: Child) -> Writer<ExecError>           // stdin set to Pipe
pub fn output(child: Child) -> Reader<ExecError>          // stdout set to Pipe
pub fn error_output(child: Child) -> Reader<ExecError>    // stderr set to Pipe

pub fn wait(child: Child) -> Status
pub fn terminate(child: Child) -> Void
pub fn kill(child: Child) -> Void
pub fn succeeded(status: Status) -> Bool
pub fn child(wait, terminate, kill, release) -> Child  // for fakes
pub fn piped(child, input: Writer<StreamError>, output: Reader<StreamError>,
             error_output: Reader<StreamError>) -> Child  // a fake's streams
pub fn host_for_tests() -> Commands                      // test-only
```

- A `Command` is a value; building one MUST start nothing. `command` inherits
  the parent's environment, working directory and standard streams.
  `variable` sets one variable over what the command inherits, and a later
  value for a name wins; `environment` replaces the inherited environment
  with exactly its map. A variable name that is empty or holds `=`, or any
  text holding U+0000, is a defect when the command starts.
- There is no shell. The arguments MUST reach the program exactly as given. A
  program name without a `/` is looked up on the parent's `PATH` (on
  `/usr/bin:/bin` when it is unset or empty), before the child is created, so
  `NotFound` and `PermissionDenied` are reported by the start itself; a
  directory on `PATH` named like the program is passed over. A name with a
  `/` is found from the parent's working directory, even when `directory`
  gives the child another. A working directory that does not exist, is not a
  directory or cannot be entered is `InvalidDirectory`, also reported by the
  start. A file the kernel cannot run (no `#!` line, wrong format) is
  `Failed`, and `Failed` carries only the operating system's words.
- `start(command, use)` is the only way to hold a `Child`: when `use` returns,
  fails or is cancelled, the child's pipes MUST be closed first, so a child
  that exits at its input's end needs no signal, and a child still running
  MUST then get SIGTERM, then the command's `stop_within` time (5 seconds
  unless set) to exit, then SIGKILL, and MUST be reaped, so no child and no
  zombie outlives the `start` that made it. A child that writes to a pipe
  after that gets SIGPIPE or `EPIPE`. Other tasks run while it is stopped.
  `stop_within` of zero sends SIGKILL at once, and a negative one is a
  defect where it is set. The time is real time, read from the operating
  system's monotonic clock about every 10 ms, so it runs out under the
  virtual clock too. The stop happens in the release, which a cancellation
  does not cut short, so a `Task.timeout` around `start` can take up to
  `stop_within` longer than its own time. When the program ends normally or
  by a defect, any child still held, even outside a `start`, is killed with
  SIGKILL and reaped. A stop signal cancels `main` like any task, so a
  `start` in `main` still stops its child gracefully. A program killed by
  SIGKILL, or by a second stop signal (which ends it at once), runs no
  release, and its children outlive it. A
  `Child` used after that answers `Closed` from `wait`. The child's own
  children are not stopped: a program that leaves its children running when
  it dies leaves them to outlive the `start`. The child stays in the
  parent's process group, as in Rust, Go and Python, so a terminal's Ctrl-C
  and job control reach it as they would from a shell; a separate group
  (which would let `start` stop grandchildren) is left until a program needs
  it.
- A stream set to `Stdio.Pipe` MUST be connected to the parent by a pipe,
  read with `output` or `error_output` and written with `input`, as
  std/stream readers and writers. Asking for a stream that was not piped is
  a defect naming it. A reader ends once every holder of the pipe's other
  end (the child, and any program it passed it to) has closed it; stopping a
  reader closes the parent's end, so the child's next write fails (SIGPIPE,
  which it starts with at its default action). A write to a child that
  stopped reading MUST fail with `BrokenPipe` and MUST NOT raise SIGPIPE in
  the parent; a write after `input` was closed, or a read after a reader was
  stopped, fails with `Closed`. The parent's ends of a child's pipes never
  reach another child, and `start` closes them when it ends.
- `capture` pipes stdout and stderr, sets stdin to `Null`, reads both side
  by side (so neither pipe fills while the other is read), and returns the
  status and both byte buffers, unbounded. A nonzero exit is in `status`. It
  waits for the end of both streams, so a grandchild that keeps them open
  delays it.
- `wait` MUST NOT close a piped `input`, since another task may still be
  writing it; a program closes the input itself when done, and a child that
  reads to the end of its input exits only then.
- `wait` MUST let other tasks run while the child runs, and MUST return the
  same `Status` when asked again. It is a cancellation point. A nonzero exit
  is a `Status`, never an `ExecError`. `terminate` sends SIGTERM and `kill`
  SIGKILL; both do nothing once the child has been waited for, so a signal
  never reaches a reused process number.
- The child starts with an empty signal mask and the actions `exec` leaves.
  A signal the runtime handles is back at its default action in the child:
  SIGINT and SIGTERM always, and SIGHUP, SIGUSR1 and SIGUSR2 when the program
  needs `signals`, even if the program itself inherited one as ignored (as
  Go's `os/exec` does for signals a program has asked for). Any other signal
  the program inherited as ignored stays ignored, so a program without
  `signals` run under `nohup` passes SIGHUP's on. The child stays in the parent's process group,
  and no file the runtime opens for itself (the telemetry, outcome, profile
  and memory reports) stays open in it.
- On the native backend `std/exec` is a binding package
  (`runtime/chimi-runtime/src/binding/exec.rs`, in Rust). It spawns with `posix_spawn` and waits
  with `chimi_binding_wait_child` (binding ABI 2), which issues
  `CHIMI_REQUEST_CHILD_WAIT`: the scheduler only looks at the child (`waitid`
  with `WNOWAIT`) and the binding reaps it. The runner's SIGCHLD handler,
  installed before the first spawn, wakes an idle scheduler through the stop
  signals' pipe. A task waiting for a child is a host operation in flight, so
  it holds virtual time.
- The interpreter cannot call C bindings: the runner's provider and
  `host_for_tests` defect there (`E5204`). A test supplies a fake with
  `using`, built with `Exec.child`, on both backends; `program` and
  `arguments` let a fake check what it was asked to run.

## std/terminal

```text
pub enum Standard { Input, Output, Error }
pub interface Terminal {
  is_terminal: fn(Standard) -> Bool
  size: fn(Standard) -> Option<{ columns: Int, rows: Int }>
}
pub enum Color { Black, Red, Green, Yellow, Blue, Magenta, Cyan, White, BrightBlack, … BrightWhite }
pub enum Style { Bold, Dim, Italic, Underline, Inverse, Strikethrough, Foreground(color: Color), Background(color: Color) }

pub fn is_terminal(stream: Standard) -> Bool needs { terminal: Terminal }
pub fn size(stream: Standard) -> Option<{ columns: Int, rows: Int }> needs { terminal: Terminal }
pub fn uses_color(stream: Standard) -> Bool needs { terminal: Terminal, environment: Environment }
pub enum ColorChoice { Auto, Always, Never }
pub fn uses_color_when(stream: Standard, choice: ColorChoice) -> Bool needs { terminal: Terminal, environment: Environment }
pub fn style(text: Text, styles: List<Style>) -> Text
pub fn strip(text: Text) -> Text
```

- `is_terminal` MUST answer whether the stream's descriptor is a terminal
  (`isatty`), asked afresh each call.
- `size` MUST return the terminal's columns and rows (`TIOCGWINSZ`), and
  `None` when the stream is not a terminal or the terminal reports zero for
  either. It MUST NOT read `COLUMNS` or `LINES` or invent a default.
- `uses_color` MUST be true only when the stream is a terminal, `NO_COLOR`
  is unset or empty (no-color.org), and `TERM` is not `dumb`. It reads the
  environment through `environment`, so a test fixes both with fakes.
- `style` MUST write one SGR sequence (`ESC [ codes m`) with each style's
  code in the order given, the text, and one sequence of each style's own
  closing code (39, 49, 22, 23, 24, 27, 29), each once, never `ESC [ 0 m`,
  so it closes only what it opened: an outer style of another attribute
  (bold around underlined text) stays on, while an inner style of the same
  attribute (a color inside a color, or dim inside bold, which share 22)
  ends the outer one. Empty `styles` or
  empty text MUST return the text unchanged. Colors are the 8 named ones
  (30 to 37, 40 to 47) and their bright forms (90 to 97, 100 to 107).
- `strip` MUST remove every control sequence: `ESC [`, parameter and
  intermediate bytes (0x20 to 0x3F), and a final byte (0x40 to 0x7E). An
  `ESC [` not followed by a complete sequence, and an `ESC` without `[`, are
  kept.
- Styling is pure, with no needs. A program decides once with `uses_color`
  and styles with an empty list when it should not.
- On the native backend the provider is a binding package
  (`runtime/chimi-runtime/src/binding/terminal.rs`, in Rust) of two calls that never wait. The
  interpreter cannot call it (`E5204`); a test supplies a fake record with
  `using` on both backends, and the pure functions run on both.
- Not in this module: 256 and RGB colors, `FORCE_COLOR`, visible width,
  cursor and screen control, raw mode, line editing, and resize events.

## std/cli

```text
pub struct Handle<T>
pub struct Arg
pub struct Command
pub struct Parsed
pub enum Exit { Code(code: Int), Help(text: Text), Usage(error: CliError, message: Text) }
pub enum CliError {
  UnknownOption(option: Text), MissingValue(option: Text),
  UnexpectedValue(option: Text, value: Text),
  InvalidValue(name: Text, value: Text, expected: Text),
  MissingArgument(name: Text), UnexpectedArgument(value: Text),
  MissingCommand, UnknownCommand(name: Text),
  InvalidEnvironment(variable: Text, value: Text, expected: Text)
}
pub enum Shell { Bash, Zsh, Fish }

pub const text   // { name: "text", read: fn(Text) -> Option<Text> }
pub const int    // { name: "int", read: fn(Text) -> Option<Int> }
pub const path   // { name: "path", read: fn(Text) -> Option<Path> }

pub fn flag(long: Text, short: Text, help: Text) -> Handle<Bool>
pub fn switch(long: Text, short: Text, help: Text, default: Bool) -> Handle<Bool>
pub fn option<T>(long: Text, short: Text, help: Text, parser: { name: Text, read: fn(Text) -> Option<T> }) -> Handle<Option<T>>
pub fn repeated<T>(long: Text, short: Text, help: Text, parser: …) -> Handle<List<T>>
pub fn argument<T>(name: Text, help: Text, parser: …) -> Handle<T>
pub fn rest<T>(name: Text, help: Text, parser: …) -> Handle<List<T>>
pub fn subcommand(command: Command) -> Handle<Option<Parsed>>
pub fn env<T>(handle: Handle<T>, variable: Text) -> Handle<T>
pub fn color() -> Handle<ColorChoice>   // std/terminal.ColorChoice
pub fn arg<T>(handle: Handle<T>) -> Arg
pub fn command(name: Text, summary: Text, args: List<Arg>) -> Command
pub fn version(command: Command, version: Text) -> Command
pub fn parse(command: Command, arguments: List<Text>) -> Parsed  // fails with Exit
pub fn parse_with_environment(command: Command, arguments: List<Text>, environment: Map<Text, Text>) -> Parsed
pub fn get<T>(parsed: Parsed, handle: Handle<T>) -> T
pub fn usage(command: Command) -> Text
pub fn completion(command: Command, shell: Shell) -> Text
```

A program declares each flag, option and positional argument as a typed
handle, usually as a top-level `const`, lists them in a `command`, parses
`main`'s arguments, and reads each value with its handle, so a value's type
comes from its declaration and no name is looked up by text.

<!-- chimi: fragment -->
```chimi
const verbose = Cli.flag("verbose", "v", "Print each step")
const count = Cli.option("count", "n", "How many times", Cli.int)
const name = Cli.argument("name", "Who to greet", Cli.text)
const greet = Cli.command("greet", "Greet someone", [Cli.arg(verbose), Cli.arg(count), Cli.arg(name)])

pub fn main(arguments: List<Text>) -> Exit needs { console: Console } {
  let parsed = Cli.parse(greet, arguments)
  console.write_line("hello ${Cli.get(parsed, name)}")
  Exit.Code(0)
}
```

A command may instead hold subcommands, each a handle made from its own
`command`. After parsing, the chosen one's `get` is `Some(sub)`, read with
that subcommand's handles, and every other one's is `None`:

<!-- chimi: fragment -->
```chimi
const all = Cli.flag("all", "a", "Include hidden items")
const list = Cli.subcommand(Cli.command("list", "List the items", [Cli.arg(all)]))
const item = Cli.argument("item", "What to add", Cli.text)
const add = Cli.subcommand(Cli.command("add", "Add an item", [Cli.arg(item)]))
const tool = Cli.command("tool", "Keep a list", [Cli.arg(list), Cli.arg(add)])

pub fn main(arguments: List<Text>) -> Exit needs { console: Console } {
  let parsed = Cli.parse(tool, arguments)
  case (Cli.get(parsed, list), Cli.get(parsed, add)) {
    (Some(sub), _) -> console.write_line("listing, all: ${Cli.get(sub, all)}")
    (_, Some(sub)) -> console.write_line("adding ${Cli.get(sub, item)}")
    _ -> console.write_line("parse always chooses one")
  }
  Exit.Code(0)
}
```

Parsing follows getopt and the GNU long-option conventions:

- `parse` MUST accept `--long value`, `--long=value`, `-s value`, `-svalue`,
  and clusters of short flags that may end in one short option (`-vm3`). A
  repeated option MUST keep its last value. A flag MUST refuse a value
  (`--verbose=yes`, `UnexpectedValue`).
- A word after `--` MUST be a positional, and so MUST `-`, and a word whose
  second character is a digit or `.` (`-5`), since a short name is a letter.
  An option that takes a value MUST take the next word as it is, even when it
  starts with `-`.
- A `switch` MUST accept `--long` and `-s` as `True` and `--no-long` as
  `False`, keep the last one given, and be its `default` when neither is.
  Neither form takes a value. A `flag` has no `--no-` form.
- A `repeated` option MUST collect every value, each through its parser, in
  the order given, and be an empty list when not given.
- Positionals MUST fill the declared `argument`s in order, then a `rest`,
  which takes every remaining one. A positional past them is
  `UnexpectedArgument`; a missing `argument` is `MissingArgument`.
- In a command with subcommands, the first positional word, including one
  right after `--`, MUST name a subcommand (`UnknownCommand` otherwise, and
  `MissingCommand` when there is none). Every word after it MUST be parsed by
  that subcommand as its own command line, so options before the name are
  the parent's and options after it the subcommand's. The subcommand's help,
  usage errors and synopsis MUST name it after its parent, as `tool add`.
- A value its parser refuses MUST be `InvalidValue`, naming `--long` for an
  option and `<name>` for a positional, with the parser's name as `expected`.
- `--help` or `-h` anywhere before `--`, or `h` among a cluster's leading
  flags (`-vh`, but not `-mh`, where `h` is the value of `-m`), MUST fail
  with `Exit.Help(usage)`. `--version` MUST fail with
  `Exit.Help("name version")` when the command has a version; otherwise it
  is an ordinary option, which the command may declare. Both MUST win over
  an error in an earlier word. A word an option takes as its value is not
  help (`--max --help` is an `InvalidValue`). A subcommand's name ends the
  words the parent searches for help, so `tool add --help` is `add`'s help
  and `tool --bogus add --help` is the parent's usage error. Every error in
  the parent's words, including a value its parser refuses, MUST win over
  the subcommand's help and errors.
- Any other wrong arguments MUST fail with `Exit.Usage(error, message)`,
  where `message` is `name: what was wrong`, the synopsis, and a line
  pointing at `--help`.
- `command` MUST defect when two args share a long name or short letter, one
  declares `help` or `h`, a positional follows a `rest`, or it holds both
  positionals and subcommands; a switch's `--no-long` counts as one of its
  names. `version` MUST
  defect when the command declares `--version`. `flag` and `option` MUST
  defect on a long name that is empty, starts with `-` or holds `=`, or a
  short name that is not empty or one ASCII letter. `get` MUST defect on a
  handle whose name the parsed command does not declare, and on a handle
  that is not the one the command declares by that name (another command's
  `--verbose`); handles are told apart by name and kind, so an option and a
  positional may share a name, and the handle `env` wrapped reads the same
  option as the wrapped one.
- `usage` lists the summary, the synopsis, the positionals or the
  subcommands with their summaries, and the options with `--help` and
  `--version` last, in two aligned columns. A switch shows as
  `--[no-]long` and a repeated option's value as `<value>...`. A command with
  subcommands has the synopsis `name [options] <command> [<args>...]`.
  An option declared with `env` shows `[env: NAME]` after its help.

### Environment defaults, color and completion

- `env(handle, variable)` MUST return `handle` reading `variable` when the
  command line does not give it, and MUST defect on a positional or a
  subcommand, or a variable name that is empty or holds `=`. The command
  line MUST win. An empty variable MUST count as unset. A flag or switch
  MUST read `1`, `true`, `yes` and `on` as given and `0`, `false`, `no` and
  `off` as not; an option MUST read the value with its parser, and a
  repeated option MUST take it as its one value. A value either refuses
  MUST be `InvalidEnvironment` naming the variable. A subcommand's options
  read the same environment.
- The environment comes only from `parse_with_environment`, which `main`
  calls with `Env.all()`; `parse` passes an empty map, so parsing has no
  needs and a test passes a literal map.
- `color()` is `--color <when>`: `auto`, `always` or `never`, `Auto` when
  not given, the last one winning, anything else an `InvalidValue` expecting
  `auto, always or never`. `std/terminal.uses_color_when(stream, choice)`
  MUST be true for `Always`, false for `Never`, and `uses_color(stream)` for
  `Auto`.
- `completion(command, shell)` MUST return a script that completes the
  command's subcommands, at any depth, and each one's options, including
  `--help`, `-h`, `--version` and a switch's `--no-` form. Bash's defines
  `_name_complete` and registers it with `complete -o default`, so option
  values and positionals complete as file names; Zsh's is `#compdef name`
  and Bash's script through `bashcompinit`; Fish's is `complete` lines with
  each option's help. Every name and help text MUST reach the shell as
  literal text: single-quoted in Bash, single-quoted with `\` and `'`
  escaped in Fish (twice where Fish expands or runs the value), and Bash's
  words are matched against the typed prefix by the script rather than
  handed to `compgen -W`, which would expand them. A program prints it,
  usually from a `completion` subcommand.

### Ending a program with Exit

`main` MAY return `Exit`, or fail with one, as `parse` does. The runner MUST
apply it after `main` has ended, which is after `main`'s releases and the
supervisor drain, and after the outcome record:

- `Code(n)` exits `n`, which MUST be 0 to 255; outside that the runner
  writes a message to standard error and exits 70, the defect status.
- `Help(text)` writes `text` and a newline to standard output and exits 0.
- `Usage(_, message)` writes `message` and a newline to standard error and
  exits 2, the status getopt-based tools use for bad usage.
- A failed write of either exits 74.

The outcome record is unchanged: an `Exit` failure is still an
`expected_failure` there. A defect or cancellation is not an `Exit` and keeps
its own status. The runner recognizes the type by the compiler's marker on
`std/cli`'s `Exit` constructors (runtime ABI 55), not by name, so a user type
named `Exit` is an ordinary value. `chimi run` applies it the same way, after
its event lines.

- Not in this module: abbreviated long options, completing an option's
  values from its parser, and PowerShell completion.

## Decisions

- **Interfaces in source, fixed need names, private providers.** The advisor
  review and the existing `clock` and `Random` rules agree: one name per
  authority, a fake per interface, no ambient provider.
- **The smallest interface.** `Environment` has two members; `get` and `all`
  are Chimi over `variables`, so a fake is two functions and both backends
  share one implementation of lookup.
- **One `Path` type,** moved to `std/path`, rather than a second type beside
  `std/io`'s or plain `Text`: the conventions already treat a path as a
  nominal boundary.
- **A `Files` interface of seven members.** Whole-file reads and writes,
  `create_directories`, and the error mapping are Chimi over them, so a fake is
  seven functions and both backends share the rest. The host core is a small
  set of private natives returning status tuples; new modules do not extend
  the runtime's older `HOST_*` table.
- **Real files in tests are confined, not ambient.** The test plan never
  closes `files`; `temporary_directory` and `files_within` are test-only, so a
  test reaches real files only inside a directory it owns.
- **`next(wanted)` over a subscription value.** A one-function interface keeps
  a fake to one closure, and `Wait.task` already composes a waiting call with
  timeouts and channels, so `std/signal` adds no receiver type.
- **Latch, one waiter per signal.** One pending bit per signal matches what the
  kernel can promise (it coalesces too), and handing each signal to one waiter
  keeps a signal that lands while the loop is busy reloading. Broadcasting to
  every current waiter would drop it.
- **Handlers from the provider, default actions otherwise.** Installing them
  when the need is closed means no startup window where SIGHUP still kills a
  program that asked for it, and a program that did not ask keeps the
  behavior `nohup` and process managers expect. Whether an unwatched SIGHUP
  should drain like SIGTERM is left open; the familiar default stands.
- **`std/exec` as a binding with a scheduler wait.** Starting a child is a
  posix_spawn call and its pipes are descriptors, which the binding API
  already serves; the one new primitive is the child-exit wait, which only
  looks at the child, so a waiter cancelled between its wake and its retry
  loses no exit status. Scoped-only children follow `Resource.scoped`, and
  the names avoid `with_` as the conventions ask.
- **One `style` over a list, not a function per color.** It is Node's
  `util.styleText` shape; per-color functions would be about forty twins of
  it. `uses_color` takes `environment` as a second need instead of the
  provider reading `NO_COLOR` itself, so the signature shows the environment
  read and the environment fake controls it.
- **Typed handles for `std/cli`** (Byron's choice). A handle carries its
  value's type, so `Cli.get(parsed, count)` is an `Option<Int>` with no
  lookup by name and no cast, as clap's derive and Swift's ArgumentParser
  give, without macros. The usage and help errors are an `Exit` value that
  `main` ends with, rather than an `exit()` call, so releases and the drain
  still run first.
- **A subcommand is a handle too,** so it keeps the one rule (declare a
  handle, read it with `get`) and a misspelled subcommand is a compile error.
  Dispatch on the chosen name as text was rejected as stringly typed. A
  subcommand parses its own words, as git and cargo do, rather than sharing
  the parent's options, so each has its own help and errors. `repeated` and
  `switch` are new functions beside `option` and `flag`, not parser tricks or
  a `--no-` form on every flag, so the type and usage show what was declared.
- **`join` appends.** Replacing on an absolute part is a known source of
  path-traversal bugs, and Chimi prefers the rule a reader can predict.

## Conformance

| Rule | Evidence |
| --- | --- |
| Lexical path functions, including their edge cases, on both backends | `std-tests/path/lexical.chimi` |
| `std/io`'s `Path` is `std/path`'s | `std-tests/path/lexical.chimi` imports both |
| The runner closes `environment` on `main` on both backends | `std-tests/env/runner_provider.chimi`; `tests/host_modules.rs` `the_runner_provides_the_environment_to_main` |
| Values, missing and empty variables, case, and the working directory | `tests/host_modules.rs` `the_runner_provides_the_environment_to_main` |
| A test supplies a fake; the first value wins; `NoCurrentDirectory`; `T4400` without one | `tests/host_modules.rs` `a_test_supplies_the_environment_as_a_fake` |
| Only the fixed need name is closed | `tests/host_modules.rs` `only_the_environment_need_name_is_closed_by_the_runner` |
| The runner closes `files` on `main` on both backends | `std-tests/fs/runner_provider.chimi`; `tests/host_modules.rs` `the_runner_provides_the_file_system_to_main` |
| Reading, writing, appending, streaming past one chunk, listing, renaming, and each error variant on both backends | `tests/host_modules.rs` `the_runner_provides_the_file_system_to_main` |
| Metadata follows links; `create_directories` accepts existing directories and stops at a file | `tests/host_modules.rs` `metadata_reads_kind_size_and_modification_time` (native) |
| A waiter wakes; signals coalesce; the first listed pending signal wins; a cancelled `next` in a `Wait.first` race takes nothing; an unwanted signal stays latched | `tests/std_signal.rs` `signals_wake_waiters_coalesce_and_wait_their_turn` |
| One signal wakes the oldest waiter | `tests/std_signal.rs` `each_signal_wakes_the_oldest_waiter` |
| SIGTERM still drains after a SIGHUP (the second stop signal's rule is unchanged, `tests/signals.rs`) | `tests/std_signal.rs` `a_hangup_reloads_and_a_later_terminate_still_drains`, `stop_signals_keep_their_meaning_after_a_hangup` |
| A waiter with nothing to come is a deadlock under the virtual clock; injected signals after `main` change nothing; `--signal=` rules; empty `wanted` defects | `tests/std_signal.rs` `a_waiter_with_no_signal_coming_is_a_deadlock`, `a_signal_due_after_main_ends_changes_nothing`, `the_signal_option_takes_the_three_signals_under_the_virtual_clock_only` (also the 64 cap), `waiting_for_no_signal_defects` and, for the interpreter, `the_interpreter_needs_the_native_runtime_to_wait` |
| Real SIGHUPs reload a waiting service; the handlers cover all three signals from the first line; without `signals` SIGHUP ends the program | `tests/std_signal.rs` `a_service_reloads_on_each_hangup`, `a_program_that_needs_signals_survives_them_from_its_first_line`, `a_program_without_signals_is_ended_by_a_hangup` |
| The interpreter defects on a wait; a fake on both backends; `T4400` without one | `tests/std_signal.rs` `the_interpreter_needs_the_native_runtime_to_wait`, `a_test_supplies_signals_as_a_fake` |
| `temporary_directory` is removed after the test; `files_within` refuses paths outside it and relative ones; a fake; `T4400` without one; `T4401` from `main` | `tests/host_modules.rs` `a_test_uses_real_files_in_a_temporary_directory_or_a_fake` |
| Option forms, clusters, the last repeat, `--`, dash words, positionals and rest, every `CliError`, help and version anywhere, the usage layout, and each declaration defect, on both backends | `std-tests/cli/` (one test per file) |
| Subcommands: the chosen one is `Some`, nesting, parent and subcommand options, `--` before the name, missing and unknown ones, errors and help named after the parent, the parent's errors first, an option's value that looks like a name or help, the usage layout, and the defects | `std-tests/cli/subcommand_*.chimi` |
| Switches (`--no-`, last wins, default, no value, usage) and repeated options (order, empty, each parsed, usage) | `std-tests/cli/switch_*.chimi`, `repeated_{order,empty,parsed,usage}.chimi` |
| `Help` to standard output with 0, `Usage` to standard error with 2, `Code(n)`, a code outside 0 to 255 as 70, after `main`'s releases, natively and with `chimi run` | `tests/std_cli.rs` |
| A status for an exit code or a signal; arguments pass unchanged; a second `wait` answers the same | `tests/std_exec.rs` `a_child_reports_how_it_ended` |
| `NotFound`, `PermissionDenied` and `InvalidDirectory` before the child starts; `PATH` lookup; variables and a replaced environment; a working directory; `Stdio.Null`; a relative program with another working directory; `Failed` for a file the kernel cannot run | `tests/std_exec.rs` `a_command_that_cannot_start_fails_with_its_reason` |
| A directory on `PATH` named like the program is passed over | `tests/std_exec.rs` `a_directory_on_path_is_not_the_program` |
| Other tasks run while one waits for a child, and the exit wakes the wait without waiting for a recheck; two tasks waiting for one child both get its status | `tests/std_exec.rs` `a_child_wait_lets_other_tasks_run_and_ends_at_the_exit`, `a_child_is_stopped_and_never_outlives_its_start` |
| `kill` and `terminate`; a child left running, or whose wait was cancelled, is killed and reaped when its `start` ends; `Closed` after release | `tests/std_exec.rs` `a_child_is_stopped_and_never_outlives_its_start` |
| A child wait holds virtual time | `tests/std_exec.rs` `a_child_wait_holds_virtual_time`; the scheduler side in `runtime/chimi-fiber/src/scheduler/child_tests.rs` |
| A child keeps SIGHUP ignored when the parent inherited it ignored | `tests/std_exec.rs` `a_child_keeps_the_signals_its_parent_ignores` |
| `capture` returns both streams and the status; more than a pipe holds on both at once; no input | `tests/std_exec.rs` `capture_collects_both_streams_and_the_status` |
| A round trip through `cat`; `wait` leaves the input to a writer task; a cancelled read; `BrokenPipe` without SIGPIPE; `Closed` after close; a stopped output ends the child with SIGPIPE; a sibling does not hold a child's pipe | `tests/std_exec.rs` `pipes_carry_a_childs_input_and_output` |
| A child left running gets SIGTERM and exits; one that ignores it is killed after `stop_within`; zero kills at once; a piped input is closed before SIGTERM; a cancelled start stops its child gently; other tasks run meanwhile; a negative `stop_within` is a defect | `tests/std_exec.rs` `a_child_left_running_gets_sigterm_then_sigkill` |
| A stop signal during a stop in `main` ends the program by the signal (not a scheduler defect) once the stop finishes, and the child is gone | `tests/std_exec.rs` `a_stop_signal_during_a_stop_ends_the_program_by_it` |
| A defect in `use` stops and reaps its child; a child held outside any `start` is killed and reaped at the program's end | `tests/std_exec.rs` `no_child_outlives_the_program` |
| A released child leaves no descriptor open (Linux) | `tests/std_exec.rs` `a_released_child_leaves_no_descriptor_open` |
| A fake's piped streams through `capture`; a fake round trip with a writer task; a fake read after a stop is `Closed`; a fake input whose reader stopped is `BrokenPipe` (a fake also gives `BrokenPipe` for a write after close); an unpiped stream is a defect (native: std/stream needs the bounded channel runtime) | `tests/std_exec.rs` `a_fake_child_pipes_streams` |
| A fake on both backends; the runner closes `commands` on `main`; `T4401` from `main`; `T4400` without one; the interpreter defects | `tests/std_exec.rs` `a_fake_stands_in_for_real_programs_on_both_backends`, `main_gets_real_programs_by_declaring_the_need_and_nothing_else_does`, `the_interpreter_cannot_start_real_programs` |
| `style` writes each style's codes, one close per shared code, nothing for empty input, and an outer style of another attribute survives an inner close; `strip` removes sequences next to multibyte text and in a row and keeps the rest, on both backends | `tests/std_terminal.rs` `styles_write_their_codes_and_strip_removes_them` |
| `uses_color`: a terminal, `NO_COLOR` set or empty, `TERM=dumb`, the stream asked; queries reach a fake; on both backends | `tests/std_terminal.rs` `color_follows_the_terminal_and_no_color` |
| The runner's provider: pipes are not terminals and have no size; a pseudo-terminal of 100 by 30 is one with its size, zero columns or rows give `None`, and a stream redirected elsewhere is not | `tests/std_terminal.rs` `piped_streams_are_not_terminals`, `a_pseudo_terminal_is_one_and_has_its_size` |
| A test that does not supply `terminal` fails with `T4400`; the interpreter cannot reach the host terminal (`E5204`) | `tests/std_terminal.rs` `a_test_must_supply_the_terminal`, `the_interpreter_cannot_ask_the_host_terminal` |
