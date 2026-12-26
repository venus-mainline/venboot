//! Access to the UFS bBootLunEn attribute, which selects the XBL that boots.

use std::ffi::{c_int, c_ulong};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;

const SG_IO: c_ulong = 0x2285;
const BSG_SUB_PROTOCOL_SCSI_TRANSPORT: u32 = 2;
const QUERY_REQUEST: u8 = 0x16;
const QUERY_RESPONSE: u8 = 0x36;
const STANDARD_READ: u8 = 0x01;
const STANDARD_WRITE: u8 = 0x81;
const READ_ATTRIBUTE: u8 = 0x03;
const WRITE_ATTRIBUTE: u8 = 0x04;
const BOOT_LUN_EN: u8 = 0x00;

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

/// `struct sg_io_v4` from linux/bsg.h.
#[repr(C)]
#[derive(Default)]
struct SgIo {
    guard: i32,
    protocol: u32,
    subprotocol: u32,
    request_len: u32,
    request: u64,
    request_tag: u64,
    request_attr: u32,
    request_priority: u32,
    request_extra: u32,
    max_response_len: u32,
    response: u64,
    dout_iovec_count: u32,
    dout_xfer_len: u32,
    din_iovec_count: u32,
    din_xfer_len: u32,
    dout_xferp: u64,
    din_xferp: u64,
    timeout: u32,
    flags: u32,
    usr_ptr: u64,
    spare_in: u32,
    driver_status: u32,
    transport_status: u32,
    device_status: u32,
    retry_delay: u32,
    info: u32,
    duration: u32,
    response_len: u32,
    din_resid: i32,
    dout_resid: i32,
    generated_tag: u64,
    spare_out: u32,
    padding: u32,
}

const _: () = assert!(size_of::<SgIo>() == 160);

/// `struct utp_upiu_req` carrying a query, from scsi/scsi_bsg_ufs.h.
#[repr(C)]
#[derive(Default)]
struct Upiu {
    transaction_code: u8,
    flags: u8,
    lun: u8,
    task_tag: u8,
    command_set: u8,
    query_function: u8,
    response: u8,
    status: u8,
    ehs_length: u8,
    device_information: u8,
    data_segment_length: [u8; 2],
    opcode: u8,
    idn: u8,
    index: u8,
    selector: u8,
    reserved_osf: [u8; 2],
    length: [u8; 2],
    value: [u8; 4],
    reserved: [u8; 8],
}

#[repr(C)]
#[derive(Default)]
struct Request {
    msgcode: u32,
    upiu: Upiu,
}

#[repr(C)]
#[derive(Default)]
struct Reply {
    result: i32,
    payload_len: u32,
    upiu: Upiu,
}

const _: () = assert!(size_of::<Request>() == 36 && size_of::<Reply>() == 40);

pub struct BootLun(File);

impl BootLun {
    pub fn open() -> io::Result<Self> {
        for entry in fs::read_dir("/dev/bsg")? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with("ufs-bsg") {
                let device = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(entry.path())?;
                return Ok(Self(device));
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no UFS BSG device in /dev/bsg",
        ))
    }

    pub fn read(&self) -> io::Result<u32> {
        self.query(STANDARD_READ, READ_ATTRIBUTE, 0)
    }

    pub fn write(&self, value: u32) -> io::Result<()> {
        self.query(STANDARD_WRITE, WRITE_ATTRIBUTE, value)?;
        match self.read()? {
            current if current == value => Ok(()),
            current => Err(io::Error::other(format!(
                "boot LUN is {current} after writing {value}"
            ))),
        }
    }

    fn query(&self, function: u8, opcode: u8, value: u32) -> io::Result<u32> {
        let request = Request {
            msgcode: QUERY_REQUEST.into(),
            upiu: Upiu {
                transaction_code: QUERY_REQUEST,
                query_function: function,
                opcode,
                idn: BOOT_LUN_EN,
                value: value.to_be_bytes(),
                ..Default::default()
            },
        };
        let mut reply = Reply::default();
        let mut io = SgIo {
            guard: i32::from(b'Q'),
            subprotocol: BSG_SUB_PROTOCOL_SCSI_TRANSPORT,
            request_len: size_of::<Request>() as u32,
            request: &raw const request as u64,
            max_response_len: size_of::<Reply>() as u32,
            response: &raw mut reply as u64,
            ..Default::default()
        };

        // SAFETY: `io` points at `request` and `reply`, which outlive the call
        // and are as large as the lengths given next to them.
        if unsafe { ioctl(self.0.as_raw_fd(), SG_IO, &raw mut io) } < 0 {
            return Err(io::Error::last_os_error());
        }

        let transport_ok = io.driver_status == 0
            && io.transport_status == 0
            && io.device_status == 0
            && reply.result == 0;
        if !transport_ok
            || reply.upiu.transaction_code != QUERY_RESPONSE
            || reply.upiu.response != 0
        {
            return Err(io::Error::other(format!(
                "UFS query failed (result {}, response {:#04x})",
                reply.result, reply.upiu.response
            )));
        }
        Ok(u32::from_be_bytes(reply.upiu.value))
    }
}

pub fn boot_lun_from_sysfs() -> Option<u32> {
    fs::read_dir("/sys/bus/platform/devices")
        .ok()?
        .flatten()
        .find_map(|entry| {
            let path = entry.path().join("attributes/boot_lun_enabled");
            let value = fs::read_to_string(path).ok()?;
            u32::from_str_radix(value.trim().strip_prefix("0x")?, 16).ok()
        })
}
