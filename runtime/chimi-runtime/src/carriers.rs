//! The carriers' records (CHI-305 step 5, phase 8;
//! docs/architecture/parallel-scheduler.md, "Runtime state by owner").
//!
//! Carrier 0 belongs to the main thread and runs every fiber until more
//! carriers are created. The others are allocated once, by
//! [`chimi_runtime_carriers_create_v1`], before any carrier thread starts,
//! and live until exit. Which carrier the calling thread runs is a
//! thread-local that `runtime.c` keeps, since stable Rust has no
//! `#[thread_local]` without `std`. The allocator reads it from the thread
//! pointer (`heap/allocator.rs`).

use core::mem::{MaybeUninit, size_of};
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU8, AtomicUsize, Ordering::Relaxed};

use crate::heap::allocator::seed_process_footprint;
use crate::heap::layout::{Carrier, RuntimeHeap};
use crate::process_end::chimi_runtime_exhausted_memory;

unsafe extern "C" {
    static mut chimi_runtime_main_heap: RuntimeHeap;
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
