//! The C view of [`super::young`]: the white-box C test harnesses
//! (`runtime_harness.h`) call these, while the runtime itself calls
//! [`super::young`] directly.

use super::layout::{AllocationScope, Carrier};
use super::young;

/// [`young::flush_counts`].
///
/// # Safety
/// As for `flush_counts`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_young_flush_counts_v1(here: *mut Carrier, scope: *mut AllocationScope) {
    // SAFETY: the caller's contract.
    unsafe { young::flush_counts(here, scope) }
}

/// [`young::scope_begin`].
///
/// # Safety
/// As for `scope_begin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_scope_begin_v1(here: *mut Carrier, scope: *mut AllocationScope) {
    // SAFETY: the caller's contract.
    unsafe { young::scope_begin(here, scope) }
}
