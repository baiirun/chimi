//! The program's start, from the C `main` to the run (CHI-305 step 5,
//! phase 8): the execution id, the runner's settings, the carriers, the
//! report files, the entry function and the stop signals, in that order.
//! runtime.c's `chimi_rt_main` calls [`chimi_runtime_main_v1`].

use core::ffi::c_char;
use core::mem::{size_of, zeroed};
use core::ptr;

use crate::carriers::{chimi_runtime_carrier_bind_v1, chimi_runtime_carrier_first, chimi_runtime_carriers_create_v1};
use crate::constants::chimi_runtime_decode_constants_v1;
use crate::heap::allocator::start_profile;
use crate::heap::layout::{Function, ProfileRow, ProgramHooks, Runtime, RunnerOptions};
use crate::intrinsics::console_io::chimi_runtime_console_drain_v1;
use crate::intrinsics::process_kernel::links_kernel;
use crate::intrinsics::signals::chimi_runtime_install_stop_signals_v1;
use crate::process_end::{
    chimi_runtime_default_carriers_v1, chimi_runtime_exhausted_memory, chimi_runtime_exit_v1,
    chimi_runtime_guard_host_stack_v1,
};
use crate::run::chimi_runtime_run_program_v1;
use crate::scheduler;
use crate::startup::{
    NodeFn, chimi_runtime_check_report_paths_v1, chimi_runtime_open_reports_v1, chimi_runtime_parse_runner_v1,
    chimi_runtime_program_entry_v1,
};
use crate::telemetry::unsigned_spelling;

unsafe extern "C" {
    static CHIMI_COMPUTATION: *const c_char;
    static CHIMI_NODE_COUNT: u32;
    static CHIMI_NODE_FUNCTIONS: [NodeFn; 0];
}

/// The exit status of a run the runtime itself cannot carry out
/// (EX_SOFTWARE).
const SOFTWARE: i32 = 70;

/// The longest execution id: "execution-", three numbers of at most 20
/// digits and a sign, two dashes and the terminator.
const EXECUTION_ID_BYTES: usize = 96;

/// Writes `value` in decimal at `output[at..]` and gives the end.
fn put_signed(output: &mut [u8; EXECUTION_ID_BYTES], mut at: usize, value: i64) -> usize {
    if value < 0 {
        output[at] = b'-';
        at += 1;
    }
    let mut digits = [0; 20];
    let digits = unsigned_spelling(value.unsigned_abs(), &mut digits);
    output[at..at + digits.len()].copy_from_slice(digits);
    at + digits.len()
}

/// "execution-<pid>-<seconds>-<nanoseconds>" from the wall clock, as a C
/// string in `output`: unique enough to tell one run's telemetry from
/// another's.
fn execution_id(output: &mut [u8; EXECUTION_ID_BYTES]) -> *const c_char {
    // SAFETY: zero is a valid timespec, and `now` is writable.
    let mut now: libc::timespec = unsafe { zeroed() };
    // SAFETY: as above; getpid has no preconditions.
    let pid = unsafe {
        libc::clock_gettime(libc::CLOCK_REALTIME, &mut now);
        libc::getpid()
    };
    let prefix = b"execution-";
    output[..prefix.len()].copy_from_slice(prefix);
    let mut at = put_signed(output, prefix.len(), i64::from(pid));
    output[at] = b'-';
    at = put_signed(output, at + 1, now.tv_sec as i64);
    output[at] = b'-';
    at = put_signed(output, at + 1, now.tv_nsec as i64);
    output[at] = 0;
    output.as_ptr().cast()
}

/// Starts the program and gives its exit status: reads the runner's
/// arguments, sizes the carriers, opens the report files, finds the entry
/// function (the selected test's, or the one whose body is `entry`),
/// installs the stop signals for a single run, and runs it
/// ([`chimi_runtime_run_program_v1`]). A refusal along the way returns its
/// status before anything runs.
///
/// # Safety
/// Called once, from `chimi_rt_main` on the main thread, before anything
/// else of the runtime's runs. `argv` holds `argc` C
/// strings, `stdout` and `stderr` are the C streams, and `hooks` is as
/// [`chimi_runtime_run_program_v1`] asks.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn chimi_runtime_main_v1(
    entry: NodeFn,
    argc: i32,
    argv: *const *const c_char,
    simulation: bool,
    hooks: *const ProgramHooks,
    stdout: *mut libc::FILE,
    stderr: *mut libc::FILE,
) -> i32 {
    // SAFETY: the caller's contract; `runtime` and `id` outlive the run,
    // which ends before this returns, and the process exits after it.
    unsafe {
        chimi_runtime_carrier_bind_v1(&raw mut chimi_runtime_carrier_first);
        // The simulation's second carrier exists from the start; otherwise
        // the carriers are sized once the runner's arguments are read.
        if simulation {
            chimi_runtime_carriers_create_v1(2, true);
        }
        // A fatal runtime error exits from wherever it is; queued console
        // lines still go out. A second stop signal
        // (chimi_runtime_end_by_signal_v1) skips this and drops them.
        libc::atexit(chimi_runtime_console_drain_v1);
        let mut id = [0; EXECUTION_ID_BYTES];
        let mut runtime: Runtime = zeroed();
        runtime.execution_id = execution_id(&mut id);
        runtime.computation = CHIMI_COMPUTATION;
        runtime.silent = true;
        runtime.max_line_bytes = 1024 * 1024;
        runtime.log_level = 1;
        runtime.next_span = 2.into();
        runtime.carriers = 1;
        let mut options: RunnerOptions = zeroed();
        options.test_index = -1;
        chimi_runtime_decode_constants_v1();
        if !scheduler::requires_scheduler() {
            chimi_runtime_guard_host_stack_v1();
        }
        let refused = chimi_runtime_parse_runner_v1(&mut runtime, argc, argv, simulation, &mut options);
        if refused != 0 {
            return refused;
        }
        if !options.carriers_given {
            runtime.carriers = chimi_runtime_default_carriers_v1(runtime.virtual_clock, simulation);
        }
        // Before the program runs anything, so carriers 1 and up start zeroed.
        chimi_runtime_carriers_create_v1(runtime.carriers as usize, simulation);
        let refused = chimi_runtime_check_report_paths_v1(&runtime, &options);
        if refused != 0 {
            return refused;
        }
        if !options.profile_path.is_null() {
            let rows = libc::calloc(CHIMI_NODE_COUNT.max(1) as usize, size_of::<ProfileRow>());
            if rows.is_null() {
                chimi_runtime_exhausted_memory();
            }
            start_profile(rows.cast());
        }
        let refused = chimi_runtime_open_reports_v1(&mut runtime, &options);
        if refused != 0 {
            return refused;
        }
        let mut function: *const Function = ptr::null();
        let refused = chimi_runtime_program_entry_v1(&mut runtime, entry, &options, argc, &mut function);
        if refused != 0 {
            return refused;
        }
        let entry = *(&raw const CHIMI_NODE_FUNCTIONS).cast::<NodeFn>().add((*function).body as usize);
        // Under --benchmark-repeats the run installs no stop signals.
        if options.benchmark_repeats == 0 && !chimi_runtime_install_stop_signals_v1(&mut runtime) {
            let message = c"Chimi runtime could not create its signal pipe\n";
            libc::fputs(message.as_ptr(), stderr);
            chimi_runtime_exit_v1(SOFTWARE);
        }
        chimi_runtime_run_program_v1(
            &mut runtime,
            entry,
            function,
            &options,
            argc,
            argv,
            links_kernel(),
            hooks,
            stdout,
            stderr,
        )
    }
}
