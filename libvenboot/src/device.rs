use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::PathBuf;

use crate::gpt::Gpt;
use crate::slot::{Attributes, Slot};
use crate::switch;
use crate::ufs::BootLun;

pub fn attributes(slot: Slot) -> io::Result<Attributes> {
    let partition = slot.partition("boot");
    let gpt = Disk::containing(&partition)?.open(false)?.gpt;
    Ok(Attributes(gpt.entry(&partition)?.attributes))
}

pub fn mark_successful(slot: Slot) -> io::Result<()> {
    let partition = slot.partition("boot");
    let mut disk = Disk::containing(&partition)?.open(true)?;
    let mut gpt = disk.gpt.clone();

    let mut entry = gpt.entry(&partition)?;
    let attributes = Attributes(entry.attributes);
    if attributes.successful() {
        return Ok(());
    }
    entry.attributes = attributes.with_successful().0;
    gpt.set_entry(&partition, entry)?;
    disk.write(&gpt)
}

/// Everything is checked before the first write, and a failure restores the old state.
pub fn set_active(target: Slot) -> io::Result<()> {
    let boot = Disk::containing(&target.partition("boot"))?;
    let inactive = switch::inactive_type(&boot.open(false)?.gpt)?;
    let mut changes = Vec::new();
    for disk in Disk::with_slots()? {
        let is_boot_disk = disk.device == boot.device;
        let disk = disk.open(true)?;
        let mut gpt = disk.gpt.clone();
        switch::activate(&mut gpt, target, inactive)?;
        if is_boot_disk {
            switch::check(&gpt, target)?;
        }
        if gpt != disk.gpt {
            changes.push((disk, gpt));
        }
    }

    let boot_lun = BootLun::open()?;
    let old_lun = boot_lun.read()?;

    let result = changes
        .iter_mut()
        .try_for_each(|(disk, gpt)| disk.write(gpt))
        .and_then(|()| boot_lun.write(target.boot_lun()));

    let Err(error) = result else {
        return Ok(());
    };
    let mut restored = boot_lun.write(old_lun).is_ok();
    for (disk, _) in &mut changes {
        let original = disk.gpt.clone();
        restored &= disk.write(&original).is_ok();
    }
    let outcome = if restored {
        "previous state restored"
    } else {
        "RESTORE FAILED, check the slots before rebooting"
    };
    Err(io::Error::other(format!("{error}; {outcome}")))
}

struct Disk {
    device: PathBuf,
    block_size: u64,
}

struct OpenDisk {
    file: File,
    gpt: Gpt,
}

impl Disk {
    fn containing(partition: &str) -> io::Result<Self> {
        Self::partitions()?
            .into_iter()
            .find_map(|(name, disk)| (name == partition).then_some(disk))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("partition {partition} not found"),
                )
            })
    }

    /// Disks holding at least one A/B partition.
    fn with_slots() -> io::Result<Vec<Self>> {
        let mut disks: Vec<Self> = Self::partitions()?
            .into_iter()
            .filter(|(name, _)| name.ends_with("_a") || name.ends_with("_b"))
            .map(|(_, disk)| disk)
            .collect();
        disks.sort_by(|a, b| a.device.cmp(&b.device));
        disks.dedup_by(|a, b| a.device == b.device);
        Ok(disks)
    }

    fn partitions() -> io::Result<Vec<(String, Self)>> {
        let mut partitions = Vec::new();
        for entry in fs::read_dir("/sys/class/block")? {
            let path = entry?.path();
            let uevent = fs::read_to_string(path.join("uevent"))?;
            let Some(name) = uevent
                .lines()
                .find_map(|line| line.strip_prefix("PARTNAME="))
            else {
                continue;
            };

            let sysfs = path.canonicalize()?;
            let disk = sysfs
                .parent()
                .ok_or_else(|| io::Error::other("partition without a parent disk"))?;
            let device = disk
                .file_name()
                .ok_or_else(|| io::Error::other("disk without a name"))?;
            let block_size = fs::read_to_string(disk.join("queue/logical_block_size"))?
                .trim()
                .parse()
                .map_err(io::Error::other)?;

            let disk = Self {
                device: PathBuf::from("/dev").join(device),
                block_size,
            };
            partitions.push((name.to_owned(), disk));
        }
        Ok(partitions)
    }

    fn open(&self, writable: bool) -> io::Result<OpenDisk> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(writable)
            .open(&self.device)?;
        let gpt = Gpt::read(&mut file, self.block_size)?;
        Ok(OpenDisk { file, gpt })
    }
}

impl OpenDisk {
    fn write(&mut self, gpt: &Gpt) -> io::Result<()> {
        let sync_handle = self.file.try_clone()?;
        gpt.write(&mut self.file, |_| sync_handle.sync_all())
    }
}
