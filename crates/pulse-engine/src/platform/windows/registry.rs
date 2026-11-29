//! Registry reads for administrative policy.

use super::wide;
use crate::policy::{POLICY_SUBKEY, Scope, Value};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::core::PCWSTR;

/// One value under `Software\Policies\Pulse` in the machine or user hive, or `None` when absent.
pub fn read_policy_value(scope: Scope, name: &str) -> Option<Value> {
    let root: HKEY = match scope {
        Scope::Machine => HKEY_LOCAL_MACHINE,
        Scope::User => HKEY_CURRENT_USER,
    };
    let key = wide(POLICY_SUBKEY);
    let value = wide(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut size: u32 = 0;
    // SAFETY: NUL-terminated strings; the first call only asks for the type and size.
    unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD | RRF_RT_REG_SZ,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    if kind == REG_DWORD {
        let mut v: u32 = 0;
        let mut n = 4u32;
        // SAFETY: a 4-byte buffer for a DWORD.
        unsafe {
            RegGetValueW(
                root,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut v as *mut u32).cast()),
                Some(&mut n),
            )
            .ok()
            .ok()?;
        }
        return Some(Value::Dword(v));
    }
    if kind == REG_SZ || kind == REG_EXPAND_SZ {
        let mut buf = vec![0u16; (size as usize / 2 + 1).min(4096)];
        let mut n = (buf.len() * 2) as u32;
        // SAFETY: the buffer is `n` bytes long.
        unsafe {
            RegGetValueW(
                root,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut n),
            )
            .ok()
            .ok()?;
        }
        return Some(Value::Text(super::from_wide(&buf)));
    }
    None
}
