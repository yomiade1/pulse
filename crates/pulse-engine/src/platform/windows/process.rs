//! Per-process queries shared by the collector, port inventory, inspector and guard.

use super::Owned;
use crate::time::filetime_to_ticks;
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, FILETIME};
use windows::Win32::System::ProcessStatus::{
    EnumProcesses, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    GetProcessIoCounters, GetProcessTimes, IO_COUNTERS, OpenProcess, PROCESS_ACCESS_RIGHTS,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

pub fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> windows::core::Result<Owned> {
    // SAFETY: OpenProcess has no memory preconditions; the handle is owned and closed by `Owned`.
    unsafe { OpenProcess(rights, false, pid).map(Owned) }
}

pub fn open_limited(pid: u32) -> windows::core::Result<Owned> {
    open(pid, PROCESS_QUERY_LIMITED_INFORMATION)
}

fn ft(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

/// Creation time (contract ticks), kernel and user time (100 ns units).
pub fn times(h: &Owned) -> Option<(i64, u64, u64)> {
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: all out-pointers reference locals.
    unsafe { GetProcessTimes(h.0, &mut created, &mut exited, &mut kernel, &mut user).ok()? };
    Some((filetime_to_ticks(ft(created)), ft(kernel), ft(user)))
}

/// Creation ticks of a live process, or the error that prevented reading them.
pub fn start_ticks(pid: u32) -> windows::core::Result<i64> {
    let h = open_limited(pid)?;
    times(&h)
        .map(|t| t.0)
        .ok_or_else(windows::core::Error::from_win32)
}

/// Full Win32 image path, retrying once with the maximum path length.
pub fn image_path(h: &Owned) -> Option<String> {
    for capacity in [1024usize, 32768] {
        let mut buffer = vec![0u16; capacity];
        let mut size = capacity as u32;
        // SAFETY: buffer has `size` elements.
        match unsafe {
            QueryFullProcessImageNameW(
                h.0,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut size,
            )
        } {
            Ok(()) => return Some(String::from_utf16_lossy(&buffer[..size as usize])),
            Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => continue,
            Err(_) => return None,
        }
    }
    None
}

/// Working set, private commit and peak working set in bytes.
pub fn memory(h: &Owned) -> Option<(i64, i64, i64)> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: the EX structure extends PROCESS_MEMORY_COUNTERS and cb states its size.
    unsafe {
        GetProcessMemoryInfo(
            h.0,
            &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        )
        .ok()?
    };
    Some((
        counters.WorkingSetSize as i64,
        counters.PrivateUsage as i64,
        counters.PeakWorkingSetSize as i64,
    ))
}

/// Cumulative read and write bytes.
pub fn io(h: &Owned) -> Option<(u64, u64)> {
    let mut counters = IO_COUNTERS::default();
    // SAFETY: out-pointer references a local.
    unsafe { GetProcessIoCounters(h.0, &mut counters).ok()? };
    Some((counters.ReadTransferCount, counters.WriteTransferCount))
}

/// Process IDs, growing the buffer up to 65536 entries.
pub fn pids(issues: &mut Vec<String>) -> windows::core::Result<Vec<u32>> {
    let mut capacity = 4096usize;
    loop {
        let mut ids = vec![0u32; capacity];
        let mut bytes = 0u32;
        // SAFETY: ids has `capacity` elements and the byte size is passed.
        unsafe { EnumProcesses(ids.as_mut_ptr(), (capacity * 4) as u32, &mut bytes)? };
        let count = bytes as usize / 4;
        if count < capacity {
            ids.truncate(count);
            return Ok(ids);
        }
        if capacity >= 65536 {
            issues.push(
                "Process inventory reached the 65536-entry resource bound; coverage is partial"
                    .into(),
            );
            return Ok(ids);
        }
        capacity *= 2;
    }
}

/// File name without extension, as .NET `Path.GetFileNameWithoutExtension`.
pub fn stem(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    match file.rfind('.') {
        Some(i) if i > 0 => file[..i].to_owned(),
        Some(_) => String::new(),
        None => file.to_owned(),
    }
}

/// Every process's recorded parent PID, from one Toolhelp snapshot.
pub fn parent_pids() -> std::collections::HashMap<i32, i32> {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut out = std::collections::HashMap::new();
    // SAFETY: the snapshot handle is owned and closed; the entry is sized as the API requires.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let _owned = super::Owned(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        while more {
            out.insert(entry.th32ProcessID as i32, entry.th32ParentProcessID as i32);
            more = Process32NextW(snap, &mut entry).is_ok();
        }
    }
    out
}
