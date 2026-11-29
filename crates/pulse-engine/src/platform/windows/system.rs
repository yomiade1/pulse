//! Machine-wide readings: CPU times, memory, power, volumes and network adapters.

use crate::network::AdapterReading;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, FILETIME, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    GetIfEntry2, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{
    GetSystemDirectoryW, GetWindowsDirectoryW, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{GetActiveProcessorCount, GetSystemTimes};
use windows::core::PCWSTR;

const ALL_PROCESSOR_GROUPS: u16 = 0xFFFF;
const DRIVE_FIXED: u32 = 3;

pub fn logical_processors() -> i32 {
    // SAFETY: no preconditions.
    let n = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    if n > 0 {
        n as i32
    } else {
        std::thread::available_parallelism()
            .map(|n| n.get() as i32)
            .unwrap_or(1)
    }
}

fn ft(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

/// Idle, kernel (including idle) and user time.
pub fn system_times() -> Option<(u64, u64, u64)> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: out-pointers reference locals.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    Some((ft(idle), ft(kernel), ft(user)))
}

/// Total and available physical memory.
pub fn memory() -> Option<(u64, u64)> {
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: dwLength is set.
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some((m.ullTotalPhys, m.ullAvailPhys))
}

pub struct Power {
    pub ac: u8,
    pub flag: u8,
    pub percent: u8,
}

pub fn power() -> Option<Power> {
    let mut p = SYSTEM_POWER_STATUS::default();
    // SAFETY: out-pointer references a local.
    unsafe { GetSystemPowerStatus(&mut p).ok()? };
    Some(Power {
        ac: p.ACLineStatus,
        flag: p.BatteryFlag,
        percent: p.BatteryLifePercent,
    })
}

fn directory(get: unsafe fn(Option<&mut [u16]>) -> u32) -> Option<String> {
    let mut buffer = vec![0u16; 32768];
    // SAFETY: buffer is writable for its length.
    let n = unsafe { get(Some(&mut buffer)) } as usize;
    (n > 0 && n < buffer.len()).then(|| String::from_utf16_lossy(&buffer[..n]))
}

pub fn system_directory() -> Option<String> {
    directory(GetSystemDirectoryW)
}

pub fn windows_directory() -> Option<String> {
    directory(GetWindowsDirectoryW)
}

pub struct VolumeReading {
    pub root: String,
    pub label: Option<String>,
    pub file_system: Option<String>,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub error: Option<String>,
}

/// Every fixed volume with a drive letter.
pub fn fixed_volumes() -> Vec<VolumeReading> {
    let mut buffer = vec![0u16; 1024];
    // SAFETY: buffer is writable for its length.
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buffer)) } as usize;
    if n == 0 || n > buffer.len() {
        return Vec::new();
    }
    buffer[..n]
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .filter_map(|root| {
            let root_text = String::from_utf16_lossy(root);
            let wide = super::wide(&root_text);
            // SAFETY: wide is NUL-terminated.
            if unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } != DRIVE_FIXED {
                return None;
            }
            let (mut free, mut total) = (0u64, 0u64);
            // SAFETY: out-pointers reference locals.
            let space = unsafe {
                GetDiskFreeSpaceExW(
                    PCWSTR(wide.as_ptr()),
                    Some(&mut free),
                    Some(&mut total),
                    None,
                )
            };
            let mut label = vec![0u16; 261];
            let mut fs = vec![0u16; 261];
            // SAFETY: buffers are writable for their lengths.
            let info = unsafe {
                GetVolumeInformationW(
                    PCWSTR(wide.as_ptr()),
                    Some(&mut label),
                    None,
                    None,
                    None,
                    Some(&mut fs),
                )
            };
            Some(VolumeReading {
                root: root_text,
                label: info
                    .is_ok()
                    .then(|| super::from_wide(&label))
                    .filter(|l| !l.is_empty()),
                file_system: info
                    .is_ok()
                    .then(|| super::from_wide(&fs))
                    .filter(|l| !l.is_empty()),
                free: space.is_ok().then_some(free),
                total: space.is_ok().then_some(total),
                error: space.err().map(|e| super::message(&e)),
            })
        })
        .collect()
}

/// Adapters that are up, with cumulative byte counters.
pub fn adapters() -> Result<Vec<AdapterReading>, String> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    let mut buffer: Vec<u64>;
    let mut attempts = 0;
    loop {
        buffer = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: buffer has at least `size` bytes and is 8-byte aligned.
        let code = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                flags,
                None,
                Some(buffer.as_mut_ptr().cast()),
                &mut size,
            )
        };
        if code == NO_ERROR.0 {
            break;
        }
        attempts += 1;
        if code != ERROR_BUFFER_OVERFLOW.0 || attempts >= 3 || size > 8 * 1024 * 1024 {
            return Err(format!(
                "GetAdaptersAddresses failed with Windows error {code}"
            ));
        }
    }
    let mut readings = Vec::new();
    let mut node = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !node.is_null() && readings.len() < 1024 {
        // SAFETY: the list was written by GetAdaptersAddresses into `buffer`, which is still alive.
        let a = unsafe { &*node };
        node = a.Next;
        if a.OperStatus != IfOperStatusUp {
            continue;
        }
        let mut row = MIB_IF_ROW2 {
            InterfaceLuid: a.Luid,
            ..Default::default()
        };
        // SAFETY: row.InterfaceLuid identifies the interface; the call fills the rest.
        if unsafe { GetIfEntry2(&mut row) } != NO_ERROR {
            continue;
        }
        // SAFETY: the adapter strings point into `buffer`.
        let (id, name, description) = unsafe {
            (
                a.AdapterName.to_string().unwrap_or_default(),
                super::pwstr(a.FriendlyName).unwrap_or_default(),
                super::pwstr(a.Description).unwrap_or_default(),
            )
        };
        readings.push(AdapterReading {
            id,
            name,
            description,
            if_type: a.IfType,
            hardware: Some(row.InterfaceAndOperStatusFlags._bitfield & 1 == 1),
            rx: row.InOctets,
            tx: row.OutOctets,
        });
    }
    Ok(readings)
}
