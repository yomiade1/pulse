//! Small Win32 helpers for the app: the sign-in Run value and the folder picker.

use crate::startup::{RUN_KEY, VALUE_NAME};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE,
    REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteKeyValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, PCWSTR};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The current Run value, if any.
pub fn read_run_value() -> Option<String> {
    read_string(HKEY_CURRENT_USER, RUN_KEY, VALUE_NAME)
}

/// The folder the per-machine MSI installed into, recorded by its `InstallDir` value.
pub fn msi_install_dir() -> Option<String> {
    read_string(HKEY_LOCAL_MACHINE, r"Software\Pulse", "InstallDir")
}

/// A program whose executable lies under `dir` is running.
pub fn process_running_under(dir: &std::path::Path) -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    let prefix = format!("{}\\", dir.display().to_string().trim_end_matches('\\')).to_lowercase();
    // SAFETY: the snapshot and process handles are closed; buffers outlive the calls.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        while more && !found {
            if let Ok(h) = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                entry.th32ProcessID,
            ) {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(
                    h,
                    PROCESS_NAME_WIN32,
                    windows::core::PWSTR(buf.as_mut_ptr()),
                    &mut len,
                )
                .is_ok()
                {
                    let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
                    found = path.starts_with(&prefix);
                }
                let _ = windows::Win32::Foundation::CloseHandle(h);
            }
            more = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
        found
    }
}

/// A string value, if present.
pub fn read_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let key = wide(key);
    let name = wide(name);
    let mut size: u32 = 0;
    // SAFETY: valid NUL-terminated strings; first call asks for the size only.
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            root,
            PCWSTR(key.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let r = RegGetValueW(
            hkey,
            None,
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        );
        if r.is_err() || size < 2 {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        let mut bytes = (buf.len() * 2) as u32;
        let r = RegGetValueW(
            hkey,
            None,
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        );
        let _ = RegCloseKey(hkey);
        if r.is_err() {
            return None;
        }
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

/// Writes or removes the Run value.
pub fn write_run_value(command: Option<&str>) -> Result<(), String> {
    let key = wide(RUN_KEY);
    let name = wide(VALUE_NAME);
    // SAFETY: valid NUL-terminated strings and buffers that outlive the calls.
    unsafe {
        match command {
            Some(c) => {
                let mut hkey = HKEY::default();
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key.as_ptr()),
                    None,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut hkey,
                    None,
                )
                .ok()
                .map_err(|e| e.message())?;
                let data = wide(c);
                let bytes = std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 2);
                let r = RegSetValueExW(hkey, PCWSTR(name.as_ptr()), None, REG_SZ, Some(bytes));
                let _ = RegCloseKey(hkey);
                r.ok().map_err(|e| e.message())
            }
            None => {
                let r = RegDeleteKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key.as_ptr()),
                    PCWSTR(name.as_ptr()),
                );
                if r.is_ok() || r == ERROR_FILE_NOT_FOUND {
                    Ok(())
                } else {
                    Err(r.to_hresult().message())
                }
            }
        }
    }
}

/// Shows the Windows folder picker owned by `owner`. Must run on a thread that may enter a single-threaded
/// apartment (not the UI thread, which is already initialised by the webview).
pub fn pick_folder(owner: Option<isize>, title: &str) -> Result<Option<String>, String> {
    // SAFETY: COM is initialised and uninitialised on this thread; every interface is released on drop.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let result = (|| -> windows::core::Result<Option<String>> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog
                .SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            let hwnd = owner.map(|h| HWND(h as *mut _));
            if dialog.Show(hwnd).is_err() {
                // Cancelled (or failed to show): nothing chosen.
                return Ok(None);
            }
            let item = dialog.GetResult()?;
            let path = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let text = path.to_string().unwrap_or_default();
            CoTaskMemFree(Some(path.0 as *const _));
            Ok(Some(text))
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result.map_err(|e| e.message())
    }
}

/// Opens an http(s) address with the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Only web addresses can be opened.".into());
    }
    let (verb, target) = (wide("open"), wide(url));
    // SAFETY: NUL-terminated strings that outlive the call.
    let r = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute reports success with a value greater than 32.
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err("Windows could not open the browser.".into())
    }
}
