//! How the runtime ends the process for a fatal error, and two facts about
//! the host it reads once at startup: how far the main thread's stack may
//! grow, and how many carriers to run by default (CHI-305 step 5, phase 8).

use core::ffi::CStr;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::heap::allocator::current_carrier;
use crate::heap::layout::CARRIERS_MAX;

/// Set by the first fatal exit.
static EXITING: AtomicBool = AtomicBool::new(false);

/// Ends the process with `code`, from any carrier thread. `exit` is not safe
/// to call twice at once, so only the first caller runs it (and its atexit
/// drain of queued console lines); a carrier that fails at the same time ends
/// the process at once with the same code, since it may hold a lock the
/// drain needs.
#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_exit_v1(code: i32) -> ! {
    if EXITING.swap(true, Ordering::AcqRel) {
        // SAFETY: no precondition.
        unsafe { libc::_exit(code) }
    }
    // SAFETY: no precondition.
    unsafe { libc::exit(code) }
}

/// Writes `message` and a newline to stderr and ends the process with 70
/// (EX_SOFTWARE).
fn fatal(message: &CStr) -> ! {
    let bytes = message.to_bytes();
    let mut line = [0u8; 64];
    let length = bytes.len().min(line.len() - 1);
    line[..length].copy_from_slice(&bytes[..length]);
    line[length] = b'\n';
    // SAFETY: the buffer holds `length + 1` bytes.
    unsafe { libc::write(2, line.as_ptr().cast(), length + 1) };
    chimi_runtime_exit_v1(70)
}

/// The end for exhausted memory, from the C runtime, the Rust runtime's
/// allocations and the archives' global allocators.
#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_exhausted_memory() -> ! {
    fatal(c"Chimi runtime exhausted memory")
}

#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_list_length_overflow() -> ! {
    fatal(c"Chimi runtime list length overflow")
}

#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_allocation_overflow() -> ! {
    fatal(c"Chimi runtime allocation overflow")
}

#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_heap_destroyed_open() -> ! {
    fatal(c"Chimi runtime destroyed a heap with an open region")
}

#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_allocation_graph_inconsistent() -> ! {
    fatal(c"Chimi runtime allocation graph is inconsistent")
}

#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_mark_epochs_exhausted() -> ! {
    fatal(c"Chimi runtime allocation mark epoch exhausted")
}

#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_json_tape_defect_v1() -> ! {
    fatal(c"Chimi runtime: malformed JSON tape")
}

/// What the host stack check leaves free below the limit: enough for the
/// runtime frames between two calls and for reporting the defect.
const STACK_HEADROOM_BYTES: usize = 256 * 1024;

/// How deep an unlimited stack may grow (glibc then reports the end of the
/// previous mapping), so the program defects before memory runs out.
const STACK_UNLIMITED_BYTES: usize = 1 << 30;

/// The lowest address of the calling thread's stack, or 0 when it is unknown.
#[cfg(target_os = "linux")]
fn host_stack_bottom() -> usize {
    // SAFETY: `attributes` is initialised by pthread_getattr_np before it is
    // read, and destroyed once.
    unsafe {
        let mut attributes = core::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
        if libc::pthread_getattr_np(libc::pthread_self(), attributes.as_mut_ptr()) != 0 {
            return 0;
        }
        let mut bottom = core::ptr::null_mut();
        let mut size = 0;
        let status = libc::pthread_attr_getstack(attributes.as_ptr(), &mut bottom, &mut size);
        libc::pthread_attr_destroy(attributes.as_mut_ptr());
        if status == 0 { bottom as usize } else { 0 }
    }
}

#[cfg(target_os = "macos")]
fn host_stack_bottom() -> usize {
    // SAFETY: no precondition.
    unsafe {
        let this = libc::pthread_self();
        let top = libc::pthread_get_stackaddr_np(this) as usize;
        let size = libc::pthread_get_stacksize_np(this);
        if size < top { top - size } else { 0 }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn host_stack_bottom() -> usize {
    0
}

/// A program without tasks runs main on the host thread, which has no
/// overflow guard of its own: past its stack the program would die with
/// SIGSEGV. Instead each call checks the stack against the running carrier's
/// `host_stack_limit`, which this sets, and defects while
/// STACK_HEADROOM_BYTES remain. Finding the bottom reads /proc/self/maps on
/// Linux, so it runs once per thread, not per benchmark repeat. A limit of
/// zero disables the check: on a fiber the guard page catches overflow, and
/// on a host whose stack bounds are unknown nothing better is available.
///
/// # Safety
/// The calling thread is bound to its carrier.
#[unsafe(no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn chimi_runtime_guard_host_stack_v1() {
    let bottom = host_stack_bottom();
    let marker = 0u8;
    let here = core::hint::black_box(&raw const marker) as usize;
    if bottom == 0 || here <= bottom || here - bottom <= 2 * STACK_HEADROOM_BYTES {
        return;
    }
    let limit = if here - bottom > STACK_UNLIMITED_BYTES {
        here - STACK_UNLIMITED_BYTES
    } else {
        bottom + STACK_HEADROOM_BYTES
    };
    // SAFETY: the caller's contract.
    unsafe { (*current_carrier()).host_stack_limit = limit };
}

/// The carrier count when `--carriers` is not given: one per core this
/// process may run on, at most CARRIERS_MAX. One when the program needs no
/// scheduler, under the virtual clock (time moves only when every carrier is
/// idle), and in the carrier simulation build, whose carriers share one
/// thread. On Linux the cores are those of the process's affinity mask, so
/// `taskset` and container CPU sets are respected.
#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_default_carriers_v1(virtual_clock: bool, simulation: bool) -> u32 {
    if simulation || !crate::scheduler::requires_scheduler() || virtual_clock {
        return 1;
    }
    // SAFETY: no precondition.
    let cores: i64 = affinity_cores().unwrap_or_else(|| unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) });
    if cores <= 1 {
        return 1;
    }
    cores.min(i64::from(CARRIERS_MAX)) as u32
}

/// The cores in the process's affinity mask, when the host reports them.
#[cfg(target_os = "linux")]
fn affinity_cores() -> Option<i64> {
    // SAFETY: `allowed` is a zeroed cpu_set_t of the size passed.
    unsafe {
        let mut allowed: libc::cpu_set_t = core::mem::zeroed();
        if libc::sched_getaffinity(0, size_of::<libc::cpu_set_t>(), &mut allowed) != 0 {
            return None;
        }
        let cores = i64::from(libc::CPU_COUNT(&allowed));
        (cores > 0).then_some(cores)
    }
}

#[cfg(not(target_os = "linux"))]
fn affinity_cores() -> Option<i64> {
    None
}
