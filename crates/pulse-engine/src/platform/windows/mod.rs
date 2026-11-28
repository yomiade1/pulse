//! Win32 implementations of the platform functions.

mod audio;
mod bluetooth;
mod collector;
mod details;
mod docker;
mod firewall;
mod guard;
mod pdh;
mod ports;
mod process;
mod registry;
mod system;
mod wake;

pub use audio::{audio_sessions, set_audio};
pub use bluetooth::bluetooth_devices;
pub use details::{inspect, read_command_line, read_working_directory};
pub use docker::read_containers;
pub use firewall::read_firewall;
pub use guard::{assess, execute};
pub use ports::read_ports;
pub use process::parent_pids;
pub use registry::read_policy_value;
pub use wake::wake_report;

use crate::engine::Sampler;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, PSID, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::PWSTR;

pub fn new_sampler() -> Result<Box<dyn Sampler>, String> {
    Ok(Box::new(collector::Collector::new(true)))
}

/// An owned kernel handle, closed on drop.
pub(crate) struct Owned(pub HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: the handle was returned by a successful open call and is closed exactly once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn from_wide(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Reads a NUL-terminated UTF-16 string.
///
/// # Safety
/// `p` must be null or point to a NUL-terminated UTF-16 string.
pub(crate) unsafe fn pwstr(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: guaranteed by the caller.
    unsafe { p.to_string().ok() }
}

/// The message of a Win32 error, without the trailing line break.
pub(crate) fn message(e: &windows::core::Error) -> String {
    let text = e.message();
    let text = text.trim_end();
    if text.is_empty() {
        format!("Windows error 0x{:08x}", e.code().0)
    } else {
        text.to_owned()
    }
}

/// String form of a SID.
///
/// # Safety
/// `sid` must point to a valid SID.
pub(crate) unsafe fn sid_string(sid: PSID) -> Option<String> {
    let mut text = PWSTR::null();
    // SAFETY: sid is valid per the caller; the returned buffer is freed with LocalFree.
    unsafe {
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let value = pwstr(text);
        let _ = LocalFree(Some(HLOCAL(text.0 as _)));
        value
    }
}

/// SID of the token owner of `process` as a string.
pub(crate) fn token_user_sid(process: HANDLE) -> Option<String> {
    // SAFETY: standard token query; buffers are sized from the first call and bounded.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let token = Owned(token);
        let mut size = 0u32;
        let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut size);
        if size == 0 || size > 65536 {
            return None;
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut size,
        )
        .ok()?;
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        sid_string(user.User.Sid)
    }
}

/// Default owner SID of this process's token: the user SID, or `S-1-5-32-544` (Administrators) in an elevated
/// process. Objects the process creates (such as the Pulse pipe) are owned by it.
pub fn current_owner_sid() -> Option<String> {
    use windows::Win32::Security::{TOKEN_OWNER, TokenOwner};
    // SAFETY: standard token query; buffers are sized from the first call and bounded.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let token = Owned(token);
        let mut size = 0u32;
        let _ = GetTokenInformation(token.0, TokenOwner, None, 0, &mut size);
        if size == 0 || size > 65536 {
            return None;
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        GetTokenInformation(
            token.0,
            TokenOwner,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut size,
        )
        .ok()?;
        let owner = &*(buffer.as_ptr() as *const TOKEN_OWNER);
        sid_string(owner.Owner)
    }
}

/// True when a kernel object is owned by the current user, either directly or through this token's default
/// owner (the check .NET `PipeOptions.CurrentUserOnly` makes).
pub fn owned_by_current_user(handle: HANDLE) -> bool {
    match handle_owner_sid(handle) {
        Some(owner) => {
            Some(&owner) == current_user_sid().as_ref()
                || Some(&owner) == current_owner_sid().as_ref()
        }
        None => false,
    }
}

/// The current user's SID, for example `S-1-5-21-...`.
pub fn current_user_sid() -> Option<String> {
    // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing.
    token_user_sid(unsafe { GetCurrentProcess() })
}

/// Owner SID of a kernel object handle (for example a named pipe), as a string.
pub fn handle_owner_sid(handle: HANDLE) -> Option<String> {
    use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: out-pointers reference locals; the descriptor is freed with LocalFree and `owner` points into it.
    unsafe {
        if GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        )
        .is_err()
        {
            return None;
        }
        let sid = if owner.is_invalid() {
            None
        } else {
            sid_string(owner)
        };
        let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        sid
    }
}

/// Holds the per-user single-instance mutex shared with the 0.2.1 desktop.
pub struct InstanceLock(#[allow(dead_code)] Owned);

// SAFETY: the mutex handle is only closed on drop.
unsafe impl Send for InstanceLock {}

/// Takes `Local\PulseWindows-<SID>`. `None` when another Pulse host or desktop already holds it.
pub fn acquire_instance_lock() -> Option<InstanceLock> {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    let name = wide(&format!(r"Local\PulseWindows-{}", current_user_sid()?));
    // SAFETY: name is NUL-terminated; the handle is owned.
    unsafe {
        let handle = CreateMutexW(None, true, windows::core::PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(InstanceLock(Owned(handle)))
    }
}
