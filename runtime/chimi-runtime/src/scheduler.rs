//! The running fiber's requests to the scheduler (chimi-fiber). A request
//! restores the fiber's heap and allocation target when it resumes, and may
//! resume on another carrier, so code must read the carrier again after
//! each request.

use core::ffi::c_void;
use core::ptr;

use crate::carriers::migrate;
use crate::heap::allocator::current_carrier;
use crate::heap::layout::{ProcessRequest, Scheduler, SchedulerRequest};

unsafe extern "C" {
    /// Whether the program starts the scheduler (program data).
    static CHIMI_REQUIRES_SCHEDULER: u32;
    /// Parks the running fiber with `request` until the scheduler answers
    /// it, and returns the fiber's command (chimi-fiber; a program without
    /// the scheduler links a weak C definition that aborts). A request is a
    /// `SchedulerRequest` or a `ProcessRequest`, whose `kind` and `status`
    /// share their offsets.
    fn chimi_fiber_request(request: *mut c_void, roots: *const c_void) -> u32;
    /// Whether the running task's cancellation ends it, rather than a
    /// scope inside it; chimi-runtime-standalone defines a stand-in
    /// returning 1 for a program linked without the scheduler.
    fn chimi_fiber_cancel_is_terminal() -> u32;
    /// Why the running fiber's latest resume cancelled it, and the word of
    /// the child whose cancellation it continues (chimi_fiber.h); the
    /// stand-in returns 0.
    fn chimi_fiber_cancel_reason(inherited: *mut i64) -> u32;
}

/// Whether the program starts the scheduler; without it, a request has no
/// one to answer it.
#[inline(always)]
pub fn requires_scheduler() -> bool {
    // SAFETY: program data, constant for the run.
    unsafe { CHIMI_REQUIRES_SCHEDULER != 0 }
}

/// Every scheduler request goes through here. A fiber resumes only by
/// returning from its request, so restoring the caller's heap and
/// allocation target here switches both on every resume: another fiber
/// that ran meanwhile may have changed them, or overflowed its stack while
/// a copy had the target set, leaving it pointing into an area that
/// fiber's end destroyed. Each fiber entry starts with no target. The
/// fiber may resume on another carrier, so the carrier is read again after
/// the park. The scheduler applies the channel and task releases this
/// thread queued before it serves `request` (`chimi_fiber_handle_drop`).
///
/// # Safety
/// Runs on a fiber of a program that starts the scheduler; `request` is a
/// `SchedulerRequest` or a `ProcessRequest`.
#[inline(never)]
unsafe fn serve(request: *mut c_void) -> u32 {
    let parked = current_carrier();
    // SAFETY: the caller's contract; `parked` is the running carrier, and
    // the one the fiber resumes on is read afresh.
    unsafe {
        let fiber = ptr::read(&raw const (*parked).fiber);
        let command = chimi_fiber_request(request, ptr::null());
        migrate(parked);
        ptr::write(&raw mut (*current_carrier()).fiber, fiber);
        command
    }
}

/// Serves `request` on the running fiber; true when the fiber resumed to
/// be cancelled.
///
/// # Safety
/// Runs on a fiber of a program that starts the scheduler.
pub unsafe fn request(request: &mut SchedulerRequest) -> bool {
    // SAFETY: the caller's contract.
    unsafe { serve((request as *mut SchedulerRequest).cast()) == Scheduler::FIBER_CANCEL }
}

/// Serves a process or supervisor `request` on the running fiber; true
/// when the fiber resumed to be cancelled.
///
/// # Safety
/// Runs on a fiber of a program linked with the process kernel.
pub unsafe fn process_request(request: &mut ProcessRequest) -> bool {
    // SAFETY: the caller's contract.
    unsafe { serve((request as *mut ProcessRequest).cast()) == Scheduler::FIBER_CANCEL }
}

/// Why the running fiber's latest resume cancelled it: the scheduler's
/// reason code (0 for none) and the result word of the child whose
/// cancellation it continues (0 for none).
pub fn cancel_reason() -> (u32, i64) {
    let mut inherited = 0;
    // SAFETY: reads the running fiber's resume state into a local.
    let reason = unsafe { chimi_fiber_cancel_reason(&mut inherited) };
    (reason, inherited)
}

/// Whether the running task's cancellation is its own end.
pub fn cancel_is_terminal() -> bool {
    // SAFETY: reads the running fiber's state.
    unsafe { chimi_fiber_cancel_is_terminal() != 0 }
}
