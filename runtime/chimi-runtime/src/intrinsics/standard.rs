//! The program's symbol and constructor tables, which the compiler emits as
//! C data, and the standard values built from them: `Option`, and the
//! controls every intrinsic returns, the shared Void, False and True, and
//! the lookups other modules make in those tables: a process name's label,
//! a constructor's ordinal and a node's source location.

use core::ffi::{CStr, c_char};
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering::Relaxed};

use crate::heap::allocator::current_carrier;
use crate::heap::layout::{
    AllocationArea, AllocationKind, Constructor, Control, ControlKind, Core, Field, Node, Origin, StandardConstructor,
    Symbol, Value, ValueKind,
};
use crate::heap::values::{allocate_kind, new_control, new_value};

unsafe extern "C" {
    static CHIMI_STRINGS: [*const c_char; 0];
    static CHIMI_IDS: [u32; 0];
    static CHIMI_SYMBOLS: [Symbol; 0];
    static CHIMI_SYMBOL_COUNT: u32;
    static CHIMI_CONSTRUCTORS: [Constructor; 0];
    static CHIMI_NODES: [Node; 0];
    static CHIMI_ORIGINS: [Origin; 0];
    /// The area static values live in (runtime.c).
    static mut chimi_runtime_static_area: AllocationArea;
}

/// The shared Void (0), False (1) and True (2) made so far, in the static
/// area. Startup makes all three before any carrier runs
/// (`chimi_runtime_decode_constants_v1`), and nothing changes them after.
#[unsafe(no_mangle)]
pub static chimi_runtime_shared_values: [AtomicPtr<Value>; 3] =
    [AtomicPtr::new(ptr::null_mut()), AtomicPtr::new(ptr::null_mut()), AtomicPtr::new(ptr::null_mut())];

/// The shared Void (0), False (1) or True (2), made in the static area on
/// first use.
///
/// # Safety
/// `index` is below 3. Runs on the main thread before any carrier thread
/// starts, or after startup has made all three.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimi_runtime_shared_value_v1(index: u32) -> *mut Value {
    let slot = &chimi_runtime_shared_values[index as usize];
    let made = slot.load(Relaxed);
    if !made.is_null() {
        return made;
    }
    // SAFETY: the caller's contract: no other thread allocates meanwhile,
    // so pointing this carrier's target at the static area and back is
    // seen by nothing else.
    unsafe {
        let here = current_carrier();
        let previous = (*here).fiber.target;
        (*here).fiber.target = &raw mut chimi_runtime_static_area;
        let value = new_value(if index == 0 { ValueKind::VOID } else { ValueKind::BOOLEAN });
        if index == 2 {
            (*value).payload.boolean = true;
        }
        (*here).fiber.target = previous;
        slot.store(value, Relaxed);
        value
    }
}

/// The label of the process name `name`, a symbol number counted from 1,
/// for an address's `<address name>`; null when `name` is 0 or names no
/// process name.
pub fn process_name_label(name: u64) -> *const c_char {
    // SAFETY: the program defines its symbol count.
    let count = unsafe { CHIMI_SYMBOL_COUNT };
    if name == 0 || name > u64::from(count) {
        return ptr::null();
    }
    // SAFETY: `name - 1` is below the count, and a symbol's name is a string id.
    unsafe {
        let named = symbol((name - 1) as u32);
        if named.kind != Core::SYMBOL_PROCESS_NAME {
            return ptr::null();
        }
        string(named.name)
    }
}

/// The ordinal, within its type, of the constructor the program's symbol
/// `index` names.
///
/// # Safety
/// `index` is a constructor symbol of the program.
pub unsafe fn constructor_ordinal(index: u32) -> u32 {
    // SAFETY: the caller's contract; a constructor symbol names a constructor.
    unsafe { (*(&raw const CHIMI_CONSTRUCTORS).cast::<Constructor>().add(symbol(index).constructor as usize)).ordinal }
}

/// The source location of node `node`, as a C string, for a rendered cause.
///
/// # Safety
/// `node` is a node of the program.
pub unsafe fn node_location(node: i64) -> *const c_char {
    // SAFETY: the caller's contract; a node's origin is an origin, whose
    // location is a string id.
    unsafe {
        let shape = &*(&raw const CHIMI_NODES).cast::<Node>().add(node as usize);
        string((*(&raw const CHIMI_ORIGINS).cast::<Origin>().add(shape.origin as usize)).location)
    }
}

/// The program's string `id`.
///
/// # Safety
/// `id` is a string id of the program.
pub(crate) unsafe fn string(id: u32) -> *const c_char {
    // SAFETY: the caller's contract; the table holds every string id.
    unsafe { *(&raw const CHIMI_STRINGS).cast::<*const c_char>().add(id as usize) }
}

/// The program's symbol `index`.
///
/// # Safety
/// `index` is below `CHIMI_SYMBOL_COUNT`.
pub(crate) unsafe fn symbol(index: u32) -> &'static Symbol {
    // SAFETY: the caller's contract.
    unsafe { &*(&raw const CHIMI_SYMBOLS).cast::<Symbol>().add(index as usize) }
}

/// The name of the program's symbol `index`.
///
/// # Safety
/// `index` is a symbol of the program.
pub unsafe fn symbol_name(index: u32) -> *const c_char {
    // SAFETY: the caller's contract; a symbol's name is a string id.
    unsafe { string(symbol(index).name) }
}

/// The standard constructor id of the program's symbol `index`, as
/// `ChimiSymbol.standard_constructor` holds it.
///
/// # Safety
/// `index` is a symbol of the program.
pub unsafe fn standard_constructor_of(index: u32) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { symbol(index) }.standard_constructor
}

/// The symbol of the standard constructor `standard`, if the program has one.
fn standard_constructor_symbol(standard: u32) -> Option<u32> {
    // SAFETY: the program defines its symbol count.
    let count = unsafe { CHIMI_SYMBOL_COUNT };
    // SAFETY: each index is below the count.
    (0..count).find(|&index| unsafe { symbol(index) }.standard_constructor == standard)
}

/// A value of the standard constructor `standard` holding `values`, or
/// null when the program has no such constructor or it takes another
/// number of fields.
///
/// # Safety
/// Runs on a fiber that may allocate; `values` holds `values.len()` live values.
pub unsafe fn standard_value(standard: u32, values: &[*mut Value]) -> *mut Value {
    let Some(index) = standard_constructor_symbol(standard) else { return ptr::null_mut() };
    // SAFETY: the program's tables are consistent: a constructor symbol names
    // a constructor, whose names and field names are string ids.
    unsafe {
        let shape = &*(&raw const CHIMI_CONSTRUCTORS).cast::<Constructor>().add(symbol(index).constructor as usize);
        if shape.fields_length as usize != values.len() {
            return ptr::null_mut();
        }
        let value = new_value(ValueKind::CONSTRUCTED);
        let constructed = &mut (*value).payload.constructed;
        constructed.constructor = index;
        constructed.type_name = string(shape.type_name);
        constructed.variant_name = if shape.variant_name == u32::MAX { ptr::null() } else { string(shape.variant_name) };
        constructed.length = values.len() as u32;
        let fields = allocate_kind::<Field>(values.len(), AllocationKind::FIELDS);
        constructed.fields = fields;
        let ids = (&raw const CHIMI_IDS).cast::<u32>();
        for (field, &item) in values.iter().enumerate() {
            *fields.add(field) = Field { name: string(*ids.add(shape.fields_offset as usize + field)), value: item };
        }
        value
    }
}

/// The shared value `index`: read where startup left it, so a condition
/// costs no call into C.
///
/// # Safety
/// Runs on a fiber.
#[inline(always)]
unsafe fn shared_value(index: u32) -> *mut Value {
    // SAFETY: the caller's contract.
    unsafe {
        let value = chimi_runtime_shared_values[index as usize].load(Relaxed);
        if value.is_null() { chimi_runtime_shared_value_v1(index) } else { value }
    }
}

/// The shared Void.
///
/// # Safety
/// Runs on a fiber.
pub unsafe fn void_value() -> *mut Value {
    // SAFETY: the caller's contract.
    unsafe { shared_value(0) }
}

/// The shared True or False.
///
/// # Safety
/// Runs on a fiber.
pub unsafe fn boolean_value(raw: bool) -> *mut Value {
    // SAFETY: the caller's contract.
    unsafe { shared_value(if raw { 2 } else { 1 }) }
}

/// A successful control holding `value`.
///
/// # Safety
/// Runs on a fiber that may allocate.
pub unsafe fn success(value: *mut Value) -> *mut Control {
    // SAFETY: the caller's contract.
    unsafe { new_control(ControlKind::SUCCESS, value, ptr::null(), -1) }
}

/// A failed control holding `value`.
///
/// # Safety
/// Runs on a fiber that may allocate.
pub unsafe fn failure(value: *mut Value) -> *mut Control {
    // SAFETY: the caller's contract.
    unsafe { new_control(ControlKind::FAILURE, value, ptr::null(), -1) }
}

/// A defect at `node` with a static message.
///
/// # Safety
/// Runs on a fiber that may allocate.
pub unsafe fn defect(message: &'static CStr, node: i64) -> *mut Control {
    // SAFETY: the caller's contract; the message outlives the run.
    unsafe { new_control(ControlKind::DEFECT, ptr::null_mut(), message.as_ptr(), node) }
}

/// A defect at `node` with a message that lives until the program ends.
///
/// # Safety
/// Runs on a fiber that may allocate; `message` is a lasting C string.
pub unsafe fn defect_with(message: *const c_char, node: i64) -> *mut Control {
    // SAFETY: the caller's contract.
    unsafe { new_control(ControlKind::DEFECT, ptr::null_mut(), message, node) }
}

/// The defect of a standard function the compiler verified but whose
/// arguments the runtime does not accept.
///
/// # Safety
/// Runs on a fiber that may allocate.
pub unsafe fn shape_defect(call_node: u32) -> *mut Control {
    // SAFETY: the caller's contract.
    unsafe { defect(c"verified standard function has invalid runtime arguments", i64::from(call_node)) }
}

/// Success with `Some(found)`, or `None` for null.
///
/// # Safety
/// Runs on a fiber that may allocate; `found` is null or live.
pub unsafe fn option_value(found: *mut Value) -> *mut Control {
    // SAFETY: the caller's contract.
    unsafe {
        if found.is_null() {
            return success(standard_value(StandardConstructor::OPTION_NONE, &[]));
        }
        success(standard_value(StandardConstructor::OPTION_SOME, &[found]))
    }
}
