//! A/B slot control for Qualcomm devices with GPT slot attributes and a UFS boot LUN.
//!
//! Everything except [`Slot::current`] and [`boot_lun`] needs root.

mod device;
mod ffi;
mod gpt;
mod slot;
mod switch;
mod ufs;

pub use device::{attributes, mark_successful, set_active};
pub use slot::{Attributes, Slot};
pub use ufs::boot_lun_from_sysfs as boot_lun;
