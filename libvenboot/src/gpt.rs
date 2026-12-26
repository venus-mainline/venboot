use std::io::{self, Read, Seek, SeekFrom, Write};

const SIGNATURE: &[u8] = b"EFI PART";
const HEADER_CRC: usize = 16;
const MIN_HEADER_SIZE: usize = 92;
const BACKUP_LBA: usize = 32;
const ENTRIES_LBA: usize = 72;
const ENTRY_COUNT: usize = 80;
const ENTRY_SIZE: usize = 84;
const ENTRIES_CRC: usize = 88;
const ATTRIBUTES: usize = 48;
const NAME: std::ops::Range<usize> = 56..128;
const MAX_ENTRIES_LEN: usize = 1 << 20;

#[derive(Clone, Copy, PartialEq)]
pub struct Entry {
    pub type_guid: [u8; 16],
    pub attributes: u64,
}

#[derive(Clone, PartialEq)]
pub struct Gpt {
    block_size: u64,
    primary: Table,
    backup: Table,
}

#[derive(Clone, PartialEq)]
struct Table {
    lba: u64,
    header: Vec<u8>,
    entries: Vec<u8>,
}

impl Gpt {
    pub fn read(disk: &mut (impl Read + Seek), block_size: u64) -> io::Result<Self> {
        let primary = Table::read(disk, block_size, 1)?;
        let backup = Table::read(disk, block_size, le64(&primary.header, BACKUP_LBA))?;
        Ok(Self {
            block_size,
            primary,
            backup,
        })
    }

    pub fn partitions(&self) -> impl Iterator<Item = String> {
        self.primary
            .entries
            .chunks_exact(self.primary.entry_size())
            .map(name)
            .filter(|name| !name.is_empty())
    }

    pub fn entry(&self, partition: &str) -> io::Result<Entry> {
        let offset = self.primary.find(partition)?;
        let entries = &self.primary.entries;
        Ok(Entry {
            type_guid: entries[offset..offset + 16].try_into().unwrap(),
            attributes: le64(entries, offset + ATTRIBUTES),
        })
    }

    pub fn set_entry(&mut self, partition: &str, entry: Entry) -> io::Result<()> {
        for table in [&mut self.primary, &mut self.backup] {
            let offset = table.find(partition)?;
            table.entries[offset..offset + 16].copy_from_slice(&entry.type_guid);
            table.entries[offset + ATTRIBUTES..offset + ATTRIBUTES + 8]
                .copy_from_slice(&entry.attributes.to_le_bytes());
            table.update_checksums();
        }
        Ok(())
    }

    /// The backup goes first, so an interrupted write always leaves one valid table.
    pub fn write(
        &self,
        disk: &mut (impl Write + Seek),
        mut sync: impl FnMut(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        for table in [&self.backup, &self.primary] {
            table.write(disk, self.block_size)?;
            sync(disk)?;
        }
        Ok(())
    }
}

impl Table {
    fn read(disk: &mut (impl Read + Seek), block_size: u64, lba: u64) -> io::Result<Self> {
        let mut header = vec![0; block_size as usize];
        read_at(disk, offset(lba, block_size)?, &mut header)?;

        let header_size = le32(&header, 12) as usize;
        if !header.starts_with(SIGNATURE)
            || !(MIN_HEADER_SIZE..=header.len()).contains(&header_size)
            || header_crc(&header) != le32(&header, HEADER_CRC)
        {
            return Err(invalid(format!("invalid GPT header at LBA {lba}")));
        }

        let entry_size = le32(&header, ENTRY_SIZE) as usize;
        let len = (le32(&header, ENTRY_COUNT) as usize).saturating_mul(entry_size);
        if entry_size < NAME.end || len > MAX_ENTRIES_LEN {
            return Err(invalid(format!("unsupported GPT layout at LBA {lba}")));
        }

        let mut entries = vec![0; len];
        read_at(
            disk,
            offset(le64(&header, ENTRIES_LBA), block_size)?,
            &mut entries,
        )?;
        if crc32(&entries) != le32(&header, ENTRIES_CRC) {
            return Err(invalid(format!(
                "corrupted GPT entries for header at LBA {lba}"
            )));
        }

        Ok(Self {
            lba,
            header,
            entries,
        })
    }

    fn entry_size(&self) -> usize {
        le32(&self.header, ENTRY_SIZE) as usize
    }

    fn find(&self, partition: &str) -> io::Result<usize> {
        let entry_size = self.entry_size();
        self.entries
            .chunks_exact(entry_size)
            .position(|entry| name(entry) == partition)
            .map(|index| index * entry_size)
            .ok_or_else(|| invalid(format!("partition {partition} not found in GPT")))
    }

    fn update_checksums(&mut self) {
        let entries_crc = crc32(&self.entries);
        self.header[ENTRIES_CRC..ENTRIES_CRC + 4].copy_from_slice(&entries_crc.to_le_bytes());
        let header_crc = header_crc(&self.header);
        self.header[HEADER_CRC..HEADER_CRC + 4].copy_from_slice(&header_crc.to_le_bytes());
    }

    fn write(&self, disk: &mut (impl Write + Seek), block_size: u64) -> io::Result<()> {
        let entries_lba = le64(&self.header, ENTRIES_LBA);
        disk.seek(SeekFrom::Start(offset(entries_lba, block_size)?))?;
        disk.write_all(&self.entries)?;
        disk.seek(SeekFrom::Start(offset(self.lba, block_size)?))?;
        disk.write_all(&self.header)
    }
}

fn name(entry: &[u8]) -> String {
    let units = entry[NAME]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&unit| unit != 0);
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn header_crc(header: &[u8]) -> u32 {
    let size = le32(header, 12) as usize;
    let mut copy = header[..size].to_vec();
    copy[HEADER_CRC..HEADER_CRC + 4].fill(0);
    crc32(&copy)
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

fn read_at(disk: &mut (impl Read + Seek), offset: u64, buf: &mut [u8]) -> io::Result<()> {
    disk.seek(SeekFrom::Start(offset))?;
    disk.read_exact(buf)
}

fn offset(lba: u64, block_size: u64) -> io::Result<u64> {
    lba.checked_mul(block_size)
        .ok_or_else(|| invalid(format!("LBA {lba} out of range")))
}

fn le32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn le64(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap())
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }
}
