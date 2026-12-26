use std::io;

use crate::gpt::{Entry, Gpt};
use crate::slot::{Attributes, Slot};

pub type TypeGuid = [u8; 16];

/// The type GUID that marks partitions of the unused slot, taken from the boot pair.
///
/// Only the boot partitions can be trusted to tell which slot is in use: ABL finds
/// the partitions of slot b by searching for "_b" anywhere in the name, so it also
/// marks `vendor_boot_a` as active.
pub fn inactive_type(boot_gpt: &Gpt) -> io::Result<TypeGuid> {
    let a = boot_gpt.entry("boot_a")?;
    let b = boot_gpt.entry("boot_b")?;
    match (
        Attributes(a.attributes).active(),
        Attributes(b.attributes).active(),
    ) {
        (true, false) => Ok(b.type_guid),
        (false, true) => Ok(a.type_guid),
        _ => Err(io::Error::other(
            "expected exactly one active partition in boot_a/boot_b",
        )),
    }
}

/// Makes `target` the active slot in one GPT, the same way `fastboot set_active` does.
/// Pairs split across disks (xbl) are left alone, the boot LUN selects between them.
pub fn activate(gpt: &mut Gpt, target: Slot, inactive: TypeGuid) -> io::Result<()> {
    let partitions: Vec<String> = gpt.partitions().collect();
    let pairs = partitions
        .iter()
        .filter_map(|partition| partition.strip_suffix("_a"))
        .filter(|name| partitions.contains(&Slot::B.partition(name)));

    for name in pairs {
        activate_pair(gpt, name, target, inactive)?;
    }
    Ok(())
}

fn activate_pair(gpt: &mut Gpt, name: &str, target: Slot, inactive: TypeGuid) -> io::Result<()> {
    let new_name = target.partition(name);
    let old_name = target.other().partition(name);
    let mut new = gpt.entry(&new_name)?;
    let mut old = gpt.entry(&old_name)?;

    if new.type_guid == inactive {
        std::mem::swap(&mut new.type_guid, &mut old.type_guid);
    }

    let update = |entry: &mut Entry, change: fn(Attributes) -> Attributes| {
        entry.attributes = change(Attributes(entry.attributes)).0;
    };
    if name == "boot" {
        update(&mut new, Attributes::activated);
        update(&mut old, Attributes::deactivated);
    } else {
        update(&mut new, |attributes| attributes.with_active(true));
        update(&mut old, |attributes| attributes.with_active(false));
    }

    gpt.set_entry(&new_name, new)?;
    gpt.set_entry(&old_name, old)
}

/// ABL refuses a slot whose boot and abl partitions share a type GUID.
pub fn check(gpt: &Gpt, target: Slot) -> io::Result<()> {
    let boot = gpt.entry(&target.partition("boot"))?;
    let abl = gpt.entry(&target.partition("abl"))?;
    if boot.type_guid == abl.type_guid {
        return Err(io::Error::other(format!(
            "slot {target} would have invalid type GUIDs, ABL would reject it"
        )));
    }
    Ok(())
}
