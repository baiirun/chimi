//! The C view of [`super::allocator`]: the white-box C test harnesses
//! (`runtime_harness.h`) call these, while the runtime itself calls
//! [`super::allocator`] directly.

use super::allocator;
use super::layout::Carrier;

/// [`allocator::allocate`].
///
/// # Safety
/// As for `allocate`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_allocate_v1(count: usize, size: usize) -> *mut u8 {
    // SAFETY: the caller's contract.
    unsafe { allocator::allocate(count, size) }
}

/// [`allocator::footprint_add`].
///
/// # Safety
/// `here` is the running carrier.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_footprint_add_v1(here: *mut Carrier, bytes: usize) {
    // SAFETY: the caller's contract.
    unsafe { allocator::footprint_add(here, bytes) }
}

/// [`allocator::footprint_sub`].
///
/// # Safety
/// `here` is the running carrier.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_footprint_sub_v1(here: *mut Carrier, bytes: usize) {
    // SAFETY: the caller's contract.
    unsafe { allocator::footprint_sub(here, bytes) }
}

/// [`allocator::fragment_footprint_add`].
///
/// # Safety
/// `here` is the running carrier.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_fragment_footprint_add_v1(here: *mut Carrier, bytes: usize) {
    // SAFETY: the caller's contract.
    unsafe { allocator::fragment_footprint_add(here, bytes) }
}

/// [`allocator::fragment_footprint_sub`].
///
/// # Safety
/// `here` is the running carrier.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_fragment_footprint_sub_v1(here: *mut Carrier, bytes: usize) {
    // SAFETY: the caller's contract.
    unsafe { allocator::fragment_footprint_sub(here, bytes) }
}

