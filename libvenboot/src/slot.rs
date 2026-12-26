use std::fmt;
use std::fs;
use std::io;
use std::str::FromStr;

#[derive(Clone, Copy, PartialEq)]
pub enum Slot {
    A,
    B,
}

impl Slot {
    pub const ALL: [Slot; 2] = [Slot::A, Slot::B];

    pub fn current() -> io::Result<Self> {
        let cmdline = fs::read_to_string("/proc/cmdline")?;
        cmdline
            .split_whitespace()
            .find_map(|arg| arg.strip_prefix("androidboot.slot_suffix=_"))
            .and_then(|suffix| suffix.parse().ok())
            .ok_or_else(|| io::Error::other("no slot suffix in /proc/cmdline"))
    }

    pub(crate) fn other(self) -> Self {
        match self {
            Slot::A => Slot::B,
            Slot::B => Slot::A,
        }
    }

    pub(crate) fn partition(self, name: &str) -> String {
        format!("{name}_{self}")
    }

    /// Value of the UFS bBootLunEn attribute that boots this slot.
    pub(crate) fn boot_lun(self) -> u32 {
        match self {
            Slot::A => 1,
            Slot::B => 2,
        }
    }
}

impl FromStr for Slot {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, ()> {
        match value {
            "a" => Ok(Slot::A),
            "b" => Ok(Slot::B),
            _ => Err(()),
        }
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(match self {
            Slot::A => "a",
            Slot::B => "b",
        })
    }
}

/// GPT attributes of a partition; bits 48..56 are the A/B flags used by ABL.
#[derive(Clone, Copy)]
pub struct Attributes(pub(crate) u64);

impl Attributes {
    const PRIORITY: u64 = 0b11 << 48;
    const ACTIVE: u64 = 1 << 50;
    const RETRIES: u64 = 0b111 << 51;
    const SUCCESSFUL: u64 = 1 << 54;
    const UNBOOTABLE: u64 = 1 << 55;

    pub fn priority(self) -> u64 {
        (self.0 & Self::PRIORITY) >> 48
    }

    pub fn active(self) -> bool {
        self.0 & Self::ACTIVE != 0
    }

    pub fn retries(self) -> u64 {
        (self.0 & Self::RETRIES) >> 51
    }

    pub fn successful(self) -> bool {
        self.0 & Self::SUCCESSFUL != 0
    }

    pub fn unbootable(self) -> bool {
        self.0 & Self::UNBOOTABLE != 0
    }

    pub(crate) fn with_active(self, active: bool) -> Self {
        Self(self.0 & !Self::ACTIVE | if active { Self::ACTIVE } else { 0 })
    }

    pub(crate) fn with_successful(self) -> Self {
        Self(self.0 | Self::SUCCESSFUL)
    }

    /// Boot partition of the slot being activated: full priority and retries.
    pub(crate) fn activated(self) -> Self {
        let flags = Self::PRIORITY | Self::ACTIVE | Self::RETRIES;
        Self(self.0 & !(Self::SUCCESSFUL | Self::UNBOOTABLE) | flags)
    }

    /// Boot partition of the slot being left: lower priority, history is kept.
    pub(crate) fn deactivated(self) -> Self {
        Self(self.0 & !(Self::PRIORITY | Self::ACTIVE) | 2 << 48)
    }
}
