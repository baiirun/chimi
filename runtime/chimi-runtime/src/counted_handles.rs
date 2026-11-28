//! Which values count as references to a channel, a task or a native handle,
//! and where each count is kept (CHI-305 step 5, phase 8;
//! docs/architecture/supervised-process-runtime.md, "Channel release").
//!
//! Each live Sender, Receiver, Completion or Task value counts as one
//! reference to its channel or task, and each live native handle value
//! (a socket, listener, TLS session, exec child or pipe) as one reference to
//! its handle, in whichever heap or fragment it is allocated, so a copy in
//! transit (a message, a task's captures or result) counts while the
//! scheduler holds it. The intrinsics make these values, the fragment copy is
//! the only thing that copies them, and the allocator's release the only
//! thing that frees them; those call [`chimi_runtime_retain_counted_value`]
//! and [`chimi_runtime_release_counted_value`].
//!
//! Channel and task keys are counted by the scheduler
//! (`chimi_fiber_handle_retain`): the channel id, or the task id with
//! [`TASK_HANDLE_KEY`] set. At zero no value can name the channel or task
//! again, and the scheduler releases it itself at its next chance on the
//! dropping thread, so a count may reach zero anywhere, inside a collection
//! or a scheduler release hook included. A raw task id held without a value
//! (a select's hidden timer, a combinator's children) is safe because no
//! collection runs inside one intrinsic, so the value it came from is still
//! live.
//!
//! Native handles are counted in [`crate::handle_counts_abi`], under
//! [`NATIVE_HANDLE_KEY`] with their slot and generation, so a handle that no
//! value names any more is closed then, whichever end freed its last copy: a
//! forced or discarded process, a task cancelled before it ran, or a
//! collection. An explicit close leaves the count alone, and the later zero
//! finds a newer generation and does nothing. One table serves every carrier
//! (parallel-scheduler.md, "Handle counts"): a handle copied on one carrier
//! can be freed on another, so only the total is meaningful. Keys are never 0.

use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::handle_counts_abi::{chimi_handle_counts_drop_v1, chimi_handle_counts_reset_v1, chimi_handle_counts_retain_v1};
use crate::heap::layout::{Value, ValueKind};
use crate::intrinsics::binding_calls::chimi_runtime_native_handle_unreferenced_v1;
use crate::process_end::chimi_runtime_exhausted_memory;

unsafe extern "C" {
    /// The scheduler's counts of channel and task keys; safe from any thread.
    safe fn chimi_fiber_handle_retain(key: u64);
    safe fn chimi_fiber_handle_drop(key: u64);
}

/// The bit a native handle's key sets; a channel or task key never does.
pub const NATIVE_HANDLE_KEY: u64 = 1 << 62;

/// The bit a task's key sets (`chimi_fiber.h`'s `CHIMI_TASK_HANDLE_KEY`).
pub const TASK_HANDLE_KEY: u64 = 1 << 63;

/// Set at an execution's first retain of any counted handle, and kept until
/// the next execution starts. It is one flag for both tables, so the freers'
/// shortcut costs one load: every freed allocation pays it. A freer's own
/// value was retained before it, so that retain's store is visible there.
pub static HANDLES_COUNTED: AtomicBool = AtomicBool::new(false);

/// The key `slot` and `generation` of a native handle count under.
pub fn native_handle_key(slot: u32, generation: u32) -> u64 {
    NATIVE_HANDLE_KEY | u64::from(slot) << 32 | u64::from(generation)
}

/// The table key a counted value holds, or 0 for a value that is not
/// counted.
///
/// # Safety
/// `value` is a live value.
unsafe fn counted_key(value: *const Value) -> u64 {
    // SAFETY: the caller's contract; each payload read matches its kind.
    unsafe {
        match (*value).kind {
            ValueKind::CHANNEL_SENDER | ValueKind::CHANNEL_RECEIVER | ValueKind::CHANNEL_COMPLETION => {
                (*value).payload.capability.channel
            }
            ValueKind::TASK => (*value).payload.task | TASK_HANDLE_KEY,
            ValueKind::NATIVE_HANDLE => {
                let handle = (*value).payload.handle;
                native_handle_key(handle.slot, handle.generation)
            }
            _ => 0,
        }
    }
}

fn is_native_key(key: u64) -> bool {
    key & (TASK_HANDLE_KEY | NATIVE_HANDLE_KEY) == NATIVE_HANDLE_KEY
}

/// Counts one more live value naming `key`.
fn count_key(key: u64) {
    // A load first, so retains after the first do not write the shared line.
    if !HANDLES_COUNTED.load(Relaxed) {
        HANDLES_COUNTED.store(true, Relaxed);
    }
    if !is_native_key(key) {
        chimi_fiber_handle_retain(key);
    } else if !chimi_handle_counts_retain_v1(key) {
        chimi_runtime_exhausted_memory();
    }
}

/// Counts one live value naming `key` fewer. A native handle no value names
/// any more closes at once; the scheduler releases a channel or task itself.
/// No other thread can retain the same key meanwhile: once its count is zero,
/// no value names the key.
fn uncount_key(key: u64) {
    if !is_native_key(key) {
        chimi_fiber_handle_drop(key);
    } else if chimi_handle_counts_drop_v1(key) {
        chimi_runtime_native_handle_unreferenced_v1(key);
    }
}

/// Adds the count a copied or new value holds when it is a counted handle.
///
/// # Safety
/// `value` is a live value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_runtime_retain_counted_value(value: *const Value) {
    // SAFETY: the caller's contract.
    let key = unsafe { counted_key(value) };
    if key != 0 {
        count_key(key);
    }
}

/// Drops the count a freed value holds when it is a counted handle; the
/// allocator's release calls it once handles are live.
///
/// # Safety
/// `value` is a live value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_runtime_release_counted_value(value: *const Value) {
    // SAFETY: the caller's contract.
    let key = unsafe { counted_key(value) };
    if key != 0 {
        uncount_key(key);
    }
}

/// Forgets every native handle count before an execution starts. Each
/// execution starts a new scheduler, whose channel and task ids start over
/// and which clears its own counts. Runs before the scheduler starts, so no
/// fiber holds a handle on any carrier.
#[unsafe(no_mangle)]
pub extern "C" fn chimi_runtime_reset_counted_handles_v1() {
    chimi_handle_counts_reset_v1();
    HANDLES_COUNTED.store(false, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_tell_native_handles_from_channels_and_tasks() {
        let key = native_handle_key(7, 3);
        assert_eq!(key, NATIVE_HANDLE_KEY | 7 << 32 | 3);
        assert!(is_native_key(key));
        assert!(!is_native_key(9));
        assert!(!is_native_key(9 | TASK_HANDLE_KEY));
        assert!(!is_native_key(NATIVE_HANDLE_KEY | TASK_HANDLE_KEY));
    }
}
