//! The carriers' records (CHI-305 step 5, phase 8;
//! docs/architecture/parallel-scheduler.md, "Runtime state by owner").
//!
//! Carrier 0 belongs to the main thread and runs every fiber until more
//! carriers are created. The others are allocated once, by
//! [`chimi_runtime_carriers_create_v1`], before any carrier thread starts,
//! and live until exit. Which carrier the calling thread runs is a
//! thread-local that `runtime.c` keeps, since stable Rust has no
//! `#[thread_local]` without `std`. The allocator reads it from the thread
//! pointer (`heap/allocator.rs`); binding a thread to a carrier, and the
//! simulation's move to the other carrier after a park, are here.

use core::mem::{MaybeUninit, size_of};
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU8, AtomicUsize, Ordering::Relaxed};

use crate::heap::allocator::{chimi_runtime_main_heap, current_carrier, seed_process_footprint};
use crate::heap::layout::Carrier;
use crate::process_end::{chimi_runtime_exhausted_memory, chimi_runtime_guard_host_stack_v1};
use crate::scheduler::requires_scheduler;

unsafe extern "C" {
    /// Makes `chosen` the calling thread's carrier, in `runtime.c`'s
    /// thread-local.
    fn chimi_runtime_set_current_carrier(chosen: *mut Carrier);
}

/// How the carriers run ([`chimi_runtime_carrier_mode`]): one carrier runs
/// every fiber, so its own counts are the process's.
pub const ONE_CARRIER: u8 = 0;
/// Several carrier threads: each folds its footprint into the process's.
pub const CARRIER_THREADS: u8 = 1;
/// The carrier simulation test build, whose two carriers share one thread.
pub const SIMULATION: u8 = 2;

/// Carrier 0, with the main heap as its fiber's heap.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static mut chimi_runtime_carrier_first: Carrier = {
    // SAFETY: every field of a carrier is an integer, a boolean or a raw
    // pointer, so all zero bytes is a valid record.
    let mut first: Carrier = unsafe { MaybeUninit::zeroed().assume_init() };
    first.fiber.heap = &raw mut chimi_runtime_main_heap;
    first
};

/// Carriers 1 and up, or null while carrier 0 is the only one.
static OTHERS: AtomicPtr<Carrier> = AtomicPtr::new(ptr::null_mut());

/// The number of carriers. Written once, on the main thread before any
/// carrier thread starts, which orders the write before every read on those
/// threads, so a relaxed read (a plain load) is enough.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static chimi_runtime_carrier_count: AtomicUsize = AtomicUsize::new(1);

/// How the carriers run: [`ONE_CARRIER`], [`CARRIER_THREADS`] or
/// [`SIMULATION`]; set with the count.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static chimi_runtime_carrier_mode: AtomicU8 = AtomicU8::new(ONE_CARRIER);

/// Carrier `index`, below [`chimi_runtime_carrier_count`].
#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_carrier_at(index: usize) -> *mut Carrier {
    if index == 0 {
        return &raw mut chimi_runtime_carrier_first;
    }
    // SAFETY: the caller's index is below the count, so `OTHERS` holds at
    // least `index` records.
    unsafe { OTHERS.load(Relaxed).add(index - 1) }
}

/// Sizes the carriers at `count`, at least 1; under the carrier
/// `simulation` at two whatever `count` is, sharing the calling thread.
/// Called once, on the main thread, before any carrier thread starts and
/// before anything runs on carrier 1 or later, so those carriers start
/// zeroed. A second call changes nothing.
#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_carriers_create_v1(count: usize, simulation: bool) {
    let count = if simulation { 2 } else { count };
    if count <= 1 || !OTHERS.load(Relaxed).is_null() {
        return;
    }
    // SAFETY: calloc has no precondition.
    let others = unsafe { libc::calloc(count - 1, size_of::<Carrier>()) }.cast::<Carrier>();
    if others.is_null() {
        chimi_runtime_exhausted_memory();
    }
    for index in 0..count - 1 {
        // SAFETY: `others` holds `count - 1` zeroed records.
        unsafe { (*others.add(index)).fiber.heap = &raw mut chimi_runtime_main_heap };
    }
    OTHERS.store(others, Relaxed);
    chimi_runtime_carrier_count.store(count, Relaxed);
    if simulation {
        // The two carriers share one thread, so the process's counts are
        // their sum and nothing is folded.
        chimi_runtime_carrier_mode.store(SIMULATION, Relaxed);
        return;
    }
    chimi_runtime_carrier_mode.store(CARRIER_THREADS, Relaxed);
    // SAFETY: carrier 0 is the only one that has run.
    unsafe { seed_process_footprint(&raw mut chimi_runtime_carrier_first) };
}

/// Makes `chosen` the calling thread's carrier. A carrier thread binds
/// once, through [`chimi_runtime_enter_carrier_thread_v1`], before it runs
/// anything that allocates; the main thread binds carrier 0 at startup.
///
/// # Safety
/// `chosen` is a carrier from [`chimi_runtime_carrier_at`] that no other
/// thread runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_runtime_carrier_bind_v1(chosen: *mut Carrier) {
    // SAFETY: the caller's contract; pthread_self has no precondition.
    unsafe {
        // `pthread_t` is an integer on Linux and a pointer on Apple.
        (*chosen).thread = libc::pthread_self() as usize;
        (*chosen).bound = true;
        chimi_runtime_set_current_carrier(chosen);
    }
}

/// Gives the calling thread carrier `index`, which
/// [`chimi_runtime_carriers_create_v1`] made, and then the stack check the
/// main thread has, so a carrier thread does both before its first fiber.
/// The scheduler calls it as its carrier-enter hook; `context` is unused.
///
/// # Safety
/// Called once on a new carrier thread, with `index` below the count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_runtime_enter_carrier_thread_v1(_context: *mut core::ffi::c_void, index: u32) {
    // SAFETY: the caller's contract.
    unsafe { chimi_runtime_carrier_bind_v1(chimi_runtime_carrier_at(index as usize)) };
    if !requires_scheduler() {
        // SAFETY: the thread is bound to its carrier.
        unsafe { chimi_runtime_guard_host_stack_v1() };
    }
}

/// After a park: in the carrier simulation, continues on the carrier other
/// than `parked`, the way a fiber moves once several carriers run; with
/// real carriers the scheduler already resumed the fiber on the thread of
/// the carrier it runs, so nothing changes.
///
/// # Safety
/// `parked` is the carrier the fiber parked on.
pub(crate) unsafe fn migrate(parked: *mut Carrier) {
    if chimi_runtime_carrier_mode.load(Relaxed) != SIMULATION {
        return;
    }
    let from = current_carrier();
    let to = chimi_runtime_carrier_at(usize::from(ptr::eq(parked, &raw mut chimi_runtime_carrier_first)));
    if to != from {
        // SAFETY: both are simulated carriers, which share one thread and
        // so its stack.
        unsafe {
            (*to).host_stack_limit = (*from).host_stack_limit;
            (*to).thread = (*from).thread;
            (*to).bound = (*from).bound;
        }
    }
    // SAFETY: the simulation runs both carriers on this thread.
    unsafe { chimi_runtime_set_current_carrier(to) };
}
