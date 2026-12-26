//! C interface, declared in include/venboot.h.

use std::cell::RefCell;
use std::ffi::{CString, c_char, c_int};
use std::io;
use std::ptr;

use crate::{Slot, attributes, boot_lun, mark_successful, set_active};

#[repr(C)]
pub struct SlotInfo {
    active: bool,
    successful: bool,
    unbootable: bool,
    priority: u8,
    retries: u8,
}

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::default();
}

fn report(result: io::Result<c_int>) -> c_int {
    result.unwrap_or_else(|error| {
        let message = CString::new(error.to_string()).unwrap_or_default();
        LAST_ERROR.set(message);
        -1
    })
}

fn slot_from(value: c_int) -> io::Result<Slot> {
    usize::try_from(value)
        .ok()
        .and_then(|index| Slot::ALL.get(index).copied())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid slot"))
}

#[unsafe(no_mangle)]
pub extern "C" fn venboot_current_slot() -> c_int {
    report(Slot::current().map(|slot| slot as c_int))
}

#[unsafe(no_mangle)]
pub extern "C" fn venboot_boot_lun() -> c_int {
    report(
        boot_lun()
            .and_then(|lun| c_int::try_from(lun).ok())
            .ok_or_else(|| io::Error::other("boot LUN not available in sysfs")),
    )
}

/// # Safety
///
/// `info` must be null or point to writable memory for a `venboot_slot_info`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn venboot_slot_info(slot: c_int, info: *mut SlotInfo) -> c_int {
    report(slot_from(slot).and_then(|slot| {
        if info.is_null() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "info is null"));
        }
        let attributes = attributes(slot)?;
        let value = SlotInfo {
            active: attributes.active(),
            successful: attributes.successful(),
            unbootable: attributes.unbootable(),
            priority: attributes.priority() as u8,
            retries: attributes.retries() as u8,
        };
        // SAFETY: checked for null above, the rest is the caller's contract.
        unsafe { ptr::write(info, value) };
        Ok(0)
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn venboot_mark_successful(slot: c_int) -> c_int {
    report(slot_from(slot).and_then(mark_successful).map(|()| 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn venboot_set_active(slot: c_int) -> c_int {
    report(slot_from(slot).and_then(set_active).map(|()| 0))
}

/// Message of the last failed call on this thread, valid until the next failure.
#[unsafe(no_mangle)]
pub extern "C" fn venboot_last_error() -> *const c_char {
    LAST_ERROR.with_borrow(|message| message.as_ptr())
}
