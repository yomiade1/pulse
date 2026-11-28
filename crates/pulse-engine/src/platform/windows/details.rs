//! On-demand inspection of one process instance: CPU time, memory, handles, threads, architecture, parent,
//! file version and signature (embedded Authenticode, then the system catalogs, B19). Unknown values are
//! `None`; the parent row never carries invented zeros (B20).

use super::{Owned, process, wide};
use crate::model::{ProcessDetail, ProcessRow};
use crate::text;
use windows::Wdk::System::Threading::{
    NtQueryInformationProcess, ProcessBasicInformation, ProcessCommandLineInformation,
};
use windows::Win32::Foundation::{GENERIC_READ, HANDLE, HWND, UNICODE_STRING};
use windows::Win32::Security::Cryptography::Catalog::{
    CATALOG_INFO, CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
    CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
    CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext,
};
use windows::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_NAME_STR_REVERSE_FLAG, CERT_STRING_TYPE, CERT_X500_NAME_STR, CertNameToStrW,
    X509_ASN_ENCODING,
};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE,
    WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
    WinVerifyTrust,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFileVersionInfoSizeW, GetFileVersionInfoW, OPEN_EXISTING, VerQueryValueW,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::SystemInformation::{IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_UNKNOWN};
use windows::Win32::System::Threading::{
    GetProcessHandleCount, IsWow64Process2, PROCESS_BASIC_INFORMATION,
};
use windows::core::{PCWSTR, w};

const TRUST_E_NOSIGNATURE: i32 = 0x800B0100u32 as i32;
const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B0003u32 as i32;

/// Parent PID from the kernel's basic process information.
pub(crate) fn parent_pid(h: &Owned) -> Option<u32> {
    let mut info = PROCESS_BASIC_INFORMATION::default();
    let mut returned = 0u32;
    // SAFETY: the buffer is a correctly sized local.
    let status = unsafe {
        NtQueryInformationProcess(
            h.0,
            ProcessBasicInformation,
            &mut info as *mut _ as *mut _,
            std::mem::size_of::<PROCESS_BASIC_INFORMATION>() as u32,
            &mut returned,
        )
    };
    status
        .is_ok()
        .then(|| u32::try_from(info.InheritedFromUniqueProcessId).ok())
        .flatten()
}

/// Thread count and image name (without extension) of every process, from one Toolhelp snapshot.
fn process_table() -> std::collections::HashMap<u32, (u32, String)> {
    let mut table = std::collections::HashMap::new();
    // SAFETY: the snapshot handle is owned and closed; the entry size is set before use.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return table;
        };
        let snapshot = Owned(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snapshot.0, &mut entry).is_ok();
        while ok && table.len() < 65536 {
            table.insert(
                entry.th32ProcessID,
                (
                    entry.cntThreads,
                    process::stem(&super::from_wide(&entry.szExeFile)),
                ),
            );
            ok = Process32NextW(snapshot.0, &mut entry).is_ok();
        }
    }
    table
}

/// Reads the command line of an exact instance; `None` if it exited, was reused or access is denied.
pub fn read_command_line(row: &ProcessRow) -> Option<String> {
    let h = process::open_limited(row.pid as u32).ok()?;
    if process::times(&h)?.0 != row.created {
        return None;
    }
    let mut size = 0u32;
    // SAFETY: a zero-length query returns the required size.
    let _ = unsafe {
        NtQueryInformationProcess(
            h.0,
            ProcessCommandLineInformation,
            std::ptr::null_mut(),
            0,
            &mut size,
        )
    };
    if size == 0 || size > 128 * 1024 {
        return None;
    }
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: the buffer holds `size` bytes, 8-byte aligned.
    let status = unsafe {
        NtQueryInformationProcess(
            h.0,
            ProcessCommandLineInformation,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    };
    if status.is_err() {
        return None;
    }
    // SAFETY: the kernel wrote a UNICODE_STRING header whose buffer points inside our allocation; checked below.
    unsafe {
        let s = &*(buffer.as_ptr() as *const UNICODE_STRING);
        let start = buffer.as_ptr() as usize;
        let pointer = s.Buffer.0 as usize;
        let bytes = s.Length as usize;
        if !bytes.is_multiple_of(2) || pointer < start || pointer + bytes > start + size as usize {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(
            s.Buffer.0,
            bytes / 2,
        )))
    }
}

fn machine(value: IMAGE_FILE_MACHINE) -> String {
    match value.0 {
        0x8664 => "x64".into(),
        0x14c => "x86".into(),
        0xaa64 => "ARM64".into(),
        v => format!("0x{v:x}"),
    }
}

fn architecture(h: &Owned) -> Option<String> {
    let (mut process_machine, mut native) =
        (IMAGE_FILE_MACHINE::default(), IMAGE_FILE_MACHINE::default());
    // SAFETY: out-pointers reference locals.
    unsafe { IsWow64Process2(h.0, &mut process_machine, Some(&mut native)).ok()? };
    Some(if process_machine == IMAGE_FILE_MACHINE_UNKNOWN {
        format!("{} (native)", machine(native))
    } else {
        format!("{} (emulated)", machine(process_machine))
    })
}

/// The `FileVersion` string from the version resource, as .NET `FileVersionInfo.FileVersion`.
fn file_version(path: &str) -> Option<String> {
    let wpath = wide(path);
    // SAFETY: buffers are sized from GetFileVersionInfoSizeW; VerQueryValueW returns pointers into `data`.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(wpath.as_ptr()), None);
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(wpath.as_ptr()), None, size, data.as_mut_ptr().cast()).ok()?;
        let mut candidates = Vec::new();
        let mut pointer = std::ptr::null_mut();
        let mut length = 0u32;
        if VerQueryValueW(
            data.as_ptr().cast(),
            w!("\\VarFileInfo\\Translation"),
            &mut pointer,
            &mut length,
        )
        .as_bool()
            && length >= 4
        {
            let pairs = std::slice::from_raw_parts(pointer as *const u16, (length / 2) as usize);
            for pair in pairs.chunks_exact(2) {
                candidates.push(format!("{:04x}{:04x}", pair[0], pair[1]));
            }
        }
        candidates.extend(["040904b0", "040904e4", "04090000"].map(String::from));
        for c in candidates {
            let key = wide(&format!("\\StringFileInfo\\{c}\\FileVersion"));
            if VerQueryValueW(
                data.as_ptr().cast(),
                PCWSTR(key.as_ptr()),
                &mut pointer,
                &mut length,
            )
            .as_bool()
                && length > 0
            {
                let text = super::from_wide(std::slice::from_raw_parts(
                    pointer as *const u16,
                    length as usize,
                ));
                return Some(text::field(&text));
            }
        }
        None
    }
}

/// Subject of the first signer's certificate from a WinVerifyTrust state.
///
/// # Safety
/// `state` must be a live WinVerifyTrust state handle.
unsafe fn publisher(state: HANDLE) -> Option<String> {
    // SAFETY: helper functions return null or pointers into provider data owned by `state`.
    unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
        if signer.is_null() {
            return None;
        }
        let certificate = WTHelperGetProvCertFromChain(signer, 0);
        if certificate.is_null() || (*certificate).pCert.is_null() {
            return None;
        }
        let context: &CERT_CONTEXT = &*(*certificate).pCert;
        if context.pCertInfo.is_null() {
            return None;
        }
        let name = &(*context.pCertInfo).Subject;
        let kind = CERT_STRING_TYPE(CERT_X500_NAME_STR.0 | CERT_NAME_STR_REVERSE_FLAG);
        let size = CertNameToStrW(X509_ASN_ENCODING, name, kind, None);
        if size <= 1 || size > 16384 {
            return None;
        }
        let mut buffer = vec![0u16; size as usize];
        CertNameToStrW(X509_ASN_ENCODING, name, kind, Some(&mut buffer));
        Some(text::field(&super::from_wide(&buffer)))
    }
}

/// Runs WinVerifyTrust with `data` and closes its state. Returns the result code and the signer subject.
///
/// # Safety
/// `data` must describe a valid file or catalog member whose pointers live for the call.
unsafe fn verify(data: &mut WINTRUST_DATA) -> (i32, Option<String>) {
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: guaranteed by the caller; the state is closed with a second call.
    unsafe {
        let result = WinVerifyTrust(HWND(-1isize as _), &mut action, data as *mut _ as *mut _);
        let who = if data.hWVTStateData.is_invalid() || data.hWVTStateData.0.is_null() {
            None
        } else {
            publisher(data.hWVTStateData)
        };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND(-1isize as _), &mut action, data as *mut _ as *mut _);
        (result, who)
    }
}

fn trust_data(
    choice: windows::Win32::Security::WinTrust::WINTRUST_DATA_UNION_CHOICE,
    union: WINTRUST_DATA_0,
) -> WINTRUST_DATA {
    WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: choice,
        Anonymous: union,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    }
}

/// Verifies `path` against the system catalogs (Windows components are catalog-signed, not embedded-signed).
fn verify_catalog(path: &str) -> Option<(i32, Option<String>)> {
    let wpath = wide(path);
    // SAFETY: handles and contexts are released on every path; pointers passed to WinVerifyTrust outlive the call.
    unsafe {
        let file = CreateFileW(
            PCWSTR(wpath.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?;
        let file = Owned(file);
        for algorithm in [w!("SHA256"), w!("SHA1")] {
            let mut admin = 0isize;
            if CryptCATAdminAcquireContext2(&mut admin, None, algorithm, None, None).is_err() {
                continue;
            }
            let mut size = 0u32;
            let _ = CryptCATAdminCalcHashFromFileHandle2(admin, file.0, &mut size, None, None);
            let mut hash = vec![0u8; size.clamp(1, 1024) as usize];
            let hashed = size > 0
                && size <= 1024
                && CryptCATAdminCalcHashFromFileHandle2(
                    admin,
                    file.0,
                    &mut size,
                    Some(hash.as_mut_ptr()),
                    None,
                )
                .is_ok();
            let catalog = if hashed {
                CryptCATAdminEnumCatalogFromHash(admin, &hash[..size as usize], None, None)
            } else {
                0
            };
            if catalog == 0 {
                let _ = CryptCATAdminReleaseContext(admin, 0);
                continue;
            }
            let mut info = CATALOG_INFO {
                cbStruct: std::mem::size_of::<CATALOG_INFO>() as u32,
                ..Default::default()
            };
            let mut outcome = None;
            if CryptCATCatalogInfoFromContext(catalog, &mut info, 0).is_ok() {
                let tag = wide(
                    &hash[..size as usize]
                        .iter()
                        .map(|b| format!("{b:02X}"))
                        .collect::<String>(),
                );
                let mut member = WINTRUST_CATALOG_INFO {
                    cbStruct: std::mem::size_of::<WINTRUST_CATALOG_INFO>() as u32,
                    pcwszCatalogFilePath: PCWSTR(info.wszCatalogFile.as_ptr()),
                    pcwszMemberTag: PCWSTR(tag.as_ptr()),
                    pcwszMemberFilePath: PCWSTR(wpath.as_ptr()),
                    hMemberFile: file.0,
                    pbCalculatedFileHash: hash.as_mut_ptr(),
                    cbCalculatedFileHash: size,
                    hCatAdmin: admin,
                    ..Default::default()
                };
                let mut data = trust_data(
                    WTD_CHOICE_CATALOG,
                    WINTRUST_DATA_0 {
                        pCatalog: &mut member,
                    },
                );
                outcome = Some(verify(&mut data));
            }
            let _ = CryptCATAdminReleaseCatalogContext(admin, catalog, 0);
            let _ = CryptCATAdminReleaseContext(admin, 0);
            if outcome.is_some() {
                return outcome;
            }
        }
        None
    }
}

/// Signature status text and publisher.
pub(crate) fn signature(path: &str) -> (String, Option<String>) {
    let wpath = wide(path);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wpath.as_ptr()),
        ..Default::default()
    };
    let mut data = trust_data(WTD_CHOICE_FILE, WINTRUST_DATA_0 { pFile: &mut file });
    // SAFETY: `file` and `wpath` outlive the call.
    let (result, who) = unsafe { verify(&mut data) };
    if result == 0 {
        return (
            "On-disk Authenticode trusted (offline; revocation not checked)".into(),
            who,
        );
    }
    if (result == TRUST_E_NOSIGNATURE || result == TRUST_E_SUBJECT_FORM_UNKNOWN)
        && let Some((catalog, signer)) = verify_catalog(path)
    {
        if catalog == 0 {
            return (
                "On-disk catalog signature trusted (offline; revocation not checked)".into(),
                signer,
            );
        }
        return (
            format!(
                "On-disk catalog signature not verified: 0x{:08x}",
                catalog as u32
            ),
            signer,
        );
    }
    (
        format!(
            "On-disk signature not verified: 0x{:08x} (unsigned or offline trust failure)",
            result as u32
        ),
        who,
    )
}

fn unavailable(row: &ProcessRow, lifecycle: &str, issues: Vec<String>) -> ProcessDetail {
    ProcessDetail {
        process: row.clone(),
        lifecycle: lifecycle.into(),
        command_line: None,
        version: None,
        architecture: "Unavailable".into(),
        parent: None,
        signature: "Unavailable".into(),
        publisher: None,
        user_ticks: None,
        kernel_ticks: None,
        peak_working_set: None,
        handles: None,
        issues,
    }
}

pub fn inspect(row: &ProcessRow, arguments: bool) -> ProcessDetail {
    let h = match process::open_limited(row.pid as u32) {
        Ok(h) => h,
        Err(e) => return unavailable(row, "Exited or inaccessible", vec![super::message(&e)]),
    };
    let Some((created, kernel, user)) = process::times(&h) else {
        return unavailable(
            row,
            "Exited or inaccessible",
            vec!["Process times unavailable".into()],
        );
    };
    if created != row.created {
        return unavailable(row, "Exited or PID reused", vec![]);
    }
    let mut issues = Vec::new();
    let table = process_table();
    let mut current = row.clone();
    current.threads = table.get(&(row.pid as u32)).map(|t| t.0 as i32);
    let peak = process::memory(&h).map(|m| m.2);
    let mut handles = 0u32;
    // SAFETY: out-pointer references a local.
    let handles = unsafe { GetProcessHandleCount(h.0, &mut handles) }
        .ok()
        .map(|_| handles as i32);
    let architecture = architecture(&h).unwrap_or_else(|| "Unavailable".into());
    let mut parent = None;
    if let Some(parent_pid) = parent_pid(&h).filter(|p| *p != 0) {
        match process::start_ticks(parent_pid) {
            Ok(parent_created) if parent_created <= row.created => {
                let name = table
                    .get(&parent_pid)
                    .map(|t| text::name(&t.1))
                    .unwrap_or_else(|| format!("PID {parent_pid}"));
                parent = Some(ProcessRow {
                    pid: parent_pid as i32,
                    created: parent_created,
                    name,
                    path: None,
                    cpu: None,
                    working_set: None,
                    private_bytes: None,
                    threads: None,
                    status:
                        "Parent PID and creation ordering verified; historical ancestry not proven"
                            .into(),
                    read_bytes: None,
                    write_bytes: None,
                    io_rate: None,
                });
            }
            Ok(_) => {}
            Err(_) => issues.push("Parent no longer accessible".into()),
        }
    }
    let command_line = if arguments {
        let line = read_command_line(row);
        if line.is_none() {
            issues.push("Command line unavailable / access denied".into());
        }
        line
    } else {
        None
    };
    let (mut version, mut signature_text, mut publisher) = (None, "Unavailable".to_owned(), None);
    if let Some(path) = &row.path {
        version = file_version(path);
        (signature_text, publisher) = signature(path);
    }
    ProcessDetail {
        process: current,
        lifecycle: "Live at inspection".into(),
        command_line,
        version,
        architecture,
        parent,
        signature: signature_text,
        publisher,
        user_ticks: Some(user as i64),
        kernel_ticks: Some(kernel as i64),
        peak_working_set: peak,
        handles,
        issues,
    }
}

/// Reads the current working directory of an exact instance from its process parameters (64-bit PEB layout);
/// `None` if it exited, was reused, access is denied or the layout is not the expected one. Never written or kept.
#[cfg(target_pointer_width = "64")]
pub fn read_working_directory(row: &ProcessRow) -> Option<String> {
    use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows::Win32::System::Threading::{PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ};
    // PEB.ProcessParameters and RTL_USER_PROCESS_PARAMETERS.CurrentDirectory.DosPath on 64-bit Windows.
    const PEB_PARAMETERS: usize = 0x20;
    const PARAMETERS_CURRENT_DIRECTORY: usize = 0x38;
    let h = process::open(
        row.pid as u32,
        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
    )
    .ok()?;
    if process::times(&h)?.0 != row.created {
        return None;
    }
    let mut info = PROCESS_BASIC_INFORMATION::default();
    let mut len = 0u32;
    // SAFETY: the out buffer is a correctly sized PROCESS_BASIC_INFORMATION.
    unsafe {
        NtQueryInformationProcess(
            h.0,
            ProcessBasicInformation,
            (&mut info as *mut PROCESS_BASIC_INFORMATION).cast(),
            std::mem::size_of::<PROCESS_BASIC_INFORMATION>() as u32,
            &mut len,
        )
        .ok()
        .ok()?;
    }
    let read = |address: usize, out: &mut [u8]| -> Option<()> {
        let mut done = 0usize;
        // SAFETY: reads into a local buffer of the given size; the remote address is only dereferenced by the kernel.
        unsafe {
            ReadProcessMemory(
                h.0,
                address as *const _,
                out.as_mut_ptr().cast(),
                out.len(),
                Some(&mut done),
            )
            .ok()?;
        }
        (done == out.len()).then_some(())
    };
    let peb = info.PebBaseAddress as usize;
    if peb == 0 {
        return None;
    }
    let mut word = [0u8; 8];
    read(peb + PEB_PARAMETERS, &mut word)?;
    let parameters = usize::from_le_bytes(word);
    if parameters == 0 {
        return None;
    }
    // UNICODE_STRING: Length (u16), MaximumLength (u16), padding (u32), Buffer (u64).
    let mut header = [0u8; 16];
    read(parameters + PARAMETERS_CURRENT_DIRECTORY, &mut header)?;
    let length = u16::from_le_bytes([header[0], header[1]]) as usize;
    let buffer = usize::from_le_bytes(header[8..16].try_into().ok()?);
    if length == 0 || !length.is_multiple_of(2) || length > 64 * 1024 || buffer == 0 {
        return None;
    }
    let mut bytes = vec![0u8; length];
    read(buffer, &mut bytes)?;
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let path = String::from_utf16(&units).ok()?;
    // A drive-letter or UNC directory, as Windows stores it (with a trailing backslash).
    (path.len() >= 3 && (path.as_bytes()[1] == b':' || path.starts_with(r"\\")))
        .then(|| path.trim_end_matches('\\').to_owned())
}

#[cfg(not(target_pointer_width = "64"))]
pub fn read_working_directory(_row: &ProcessRow) -> Option<String> {
    None
}
