//! Gathers the guard facts for a live process (`Observe` in 0.2.1) and executes confirmed actions.
//!
//! The access pattern follows 0.2.1 so verdicts match: the target is opened with full access (as .NET
//! `Process.Handle` does), and a process that cannot be opened that way is blocked as uninspectable.

use super::details::parent_pid;
use super::{Owned, process, system};
use crate::guard::{
    ANCESTRY_UNINSPECTABLE, ANCESTRY_UNVERIFIED, GuardFacts, evaluate, uninspectable,
};
use crate::model::{ActionAssessment, ActionResult, ProcessRow};
use crate::settings::SettingsStore;
use crate::time::Timestamp;
use std::collections::HashSet;
use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, HWND, LPARAM, WPARAM};
use windows::Win32::System::ProcessStatus::GetModuleFileNameExW;
use windows::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    SC_ENUM_PROCESS_INFO, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_STATE_ALL, SERVICE_WIN32,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, IsProcessCritical, PROCESS_ALL_ACCESS, TerminateProcess,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    WM_CLOSE,
};
use windows::core::{BOOL, PCWSTR};

/// The "not running" message .NET gives for a PID that does not exist.
fn not_running(pid: i32) -> String {
    format!("Process with an Id of {pid} is not running.")
}

/// Opens the target like `Process.GetProcessById(pid).Handle`.
fn open_full(pid: i32) -> Result<Owned, String> {
    if let Err(e) = process::open_limited(pid as u32)
        && e.code() == ERROR_INVALID_PARAMETER.to_hresult()
    {
        return Err(not_running(pid));
    }
    process::open(pid as u32, PROCESS_ALL_ACCESS).map_err(|e| {
        if e.code() == ERROR_INVALID_PARAMETER.to_hresult() {
            not_running(pid)
        } else {
            super::message(&e)
        }
    })
}

fn service_pids() -> Result<HashSet<u32>, ()> {
    // SAFETY: the manager handle is closed on every path; the buffer is sized from the first call and bounded.
    unsafe {
        let manager = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE)
            .map_err(|_| ())?;
        let result = (|| {
            let (mut needed, mut count, mut resume) = (0u32, 0u32, 0u32);
            let _ = EnumServicesStatusExW(
                manager,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                None,
                &mut needed,
                &mut count,
                Some(&mut resume),
                PCWSTR::null(),
            );
            if needed == 0 || needed > 4 * 1024 * 1024 {
                return Err(());
            }
            let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
            let bytes =
                std::slice::from_raw_parts_mut(buffer.as_mut_ptr() as *mut u8, needed as usize);
            resume = 0;
            EnumServicesStatusExW(
                manager,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                Some(bytes),
                &mut needed,
                &mut count,
                Some(&mut resume),
                PCWSTR::null(),
            )
            .map_err(|_| ())?;
            let entry = std::mem::size_of::<ENUM_SERVICE_STATUS_PROCESSW>();
            if resume != 0 || count as usize > buffer.len() * 8 / entry {
                return Err(());
            }
            let items = std::slice::from_raw_parts(
                buffer.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                count as usize,
            );
            Ok(items
                .iter()
                .map(|s| s.ServiceStatusProcess.dwProcessId)
                .collect())
        })();
        let _ = CloseServiceHandle(manager);
        result
    }
}

struct WindowSearch {
    pid: u32,
    found: Option<HWND>,
}

unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the address of the WindowSearch owned by `main_window` for the duration of EnumWindows.
    unsafe {
        let search = &mut *(lparam.0 as *mut WindowSearch);
        let mut owner_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut owner_pid));
        let unowned = GetWindow(hwnd, GW_OWNER)
            .map(|h| h.0.is_null())
            .unwrap_or(true);
        if owner_pid == search.pid && unowned && IsWindowVisible(hwnd).as_bool() {
            search.found = Some(hwnd);
            return false.into();
        }
        true.into()
    }
}

/// The process's main window: a visible top-level window without an owner (as .NET `MainWindowHandle`).
fn main_window(pid: u32) -> Option<HWND> {
    let mut search = WindowSearch { pid, found: None };
    // SAFETY: the callback only dereferences `search`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut _ as isize)) };
    search.found
}

fn observe(row: &ProcessRow, target: &Owned) -> Result<GuardFacts, String> {
    let pid = row.pid;
    let start_ticks = process::times(target)
        .map(|t| t.0)
        .ok_or_else(|| "Process start time unavailable".to_owned())?;
    let mut critical = BOOL(0);
    // SAFETY: out-pointer references a local.
    let critical = unsafe { IsProcessCritical(target.0, &mut critical) }
        .ok()
        .map(|_| critical.as_bool());
    let mut buffer = vec![0u16; 32768];
    // SAFETY: buffer is writable for its length.
    let n = unsafe { GetModuleFileNameExW(Some(target.0), None, &mut buffer) } as usize;
    let (executable_path, executable_access_denied) = if n > 0 && n < buffer.len() {
        (Some(String::from_utf16_lossy(&buffer[..n])), false)
    } else {
        (None, true)
    };
    let hosts_service = service_pids().ok().map(|pids| pids.contains(&(pid as u32)));

    // SAFETY: no preconditions.
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut in_requesting_ancestry = false;
    let mut ancestry_problem = None;
    let mut current = self_pid;
    let mut child_created = i64::MAX;
    let mut seen = HashSet::new();
    while current > 0 && seen.insert(current) {
        let handle = match process::open_limited(current) {
            Ok(h) => h,
            // An exited ancestor cannot be a live action target.
            Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => break,
            Err(_) => {
                ancestry_problem = Some(ANCESTRY_UNINSPECTABLE.to_owned());
                break;
            }
        };
        let Some((created, _, _)) = process::times(&handle) else {
            ancestry_problem = Some(ANCESTRY_UNINSPECTABLE.to_owned());
            break;
        };
        if created > child_created {
            break;
        }
        if current as i32 == pid && created == row.created {
            in_requesting_ancestry = true;
        }
        child_created = created;
        match parent_pid(&handle) {
            Some(parent) => current = parent,
            None => {
                ancestry_problem = Some(ANCESTRY_UNVERIFIED.to_owned());
                break;
            }
        }
    }

    Ok(GuardFacts {
        pid,
        start_ticks,
        self_pid: self_pid as i32,
        critical,
        executable_path,
        executable_access_denied,
        same_user: super::token_user_sid(target.0)
            .is_some_and(|sid| Some(sid) == super::current_user_sid()),
        hosts_service,
        in_requesting_ancestry,
        ancestry_problem,
        has_main_window: main_window(pid as u32).is_some(),
        windows_directory: system::windows_directory().unwrap_or_else(|| r"C:\Windows".into()),
    })
}

pub fn assess(row: &ProcessRow) -> ActionAssessment {
    match open_full(row.pid) {
        Ok(target) => match observe(row, &target) {
            Ok(facts) => evaluate(row, &facts),
            Err(message) => uninspectable(row, &message),
        },
        Err(message) => uninspectable(row, &message),
    }
}

fn audit(store: &SettingsStore, value: serde_json::Value) -> std::io::Result<()> {
    crate::resilience::append_rotated(
        &store.root().join("action-audit.jsonl"),
        &format!("{value}\n"),
        1024 * 1024,
    )
}

/// Re-assesses the live instance, audits the attempt and acts on the verified instance only (never its descendants).
pub fn execute(row: &ProcessRow, force: bool, store: &SettingsStore) -> ActionResult {
    let target = match open_full(row.pid) {
        Ok(t) => t,
        Err(message) => return ActionResult::new("failed", message),
    };
    let assessment = match observe(row, &target) {
        Ok(facts) => evaluate(row, &facts),
        Err(message) => uninspectable(row, &message),
    };
    let request = if force { "force" } else { "graceful" };
    if let Err(e) = audit(
        store,
        serde_json::json!({ "at": Timestamp::now(), "request": request, "Pid": row.pid, "Created": row.created, "assessment": assessment }),
    ) {
        return ActionResult::new("failed", e.to_string());
    }
    if assessment.verdict == "blocked" {
        return ActionResult::new("refused", assessment.reasons.join("; "));
    }
    let result = if force {
        // SAFETY: the handle has terminate access and identifies the verified instance.
        match unsafe { TerminateProcess(target.0, u32::MAX) } {
            Ok(()) => ActionResult::new(
                "requested",
                "Termination requested for the verified process instance only; descendants were not terminated.",
            ),
            Err(e) => return ActionResult::new("failed", super::message(&e)),
        }
    } else {
        // SAFETY: posting WM_CLOSE to a window has no memory preconditions.
        match main_window(row.pid as u32)
            .map(|w| unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) })
        {
            Some(Ok(())) => ActionResult::new(
                "requested",
                "Window close requested. The app may prompt to save or refuse to close.",
            ),
            _ => ActionResult::new("no_window", "No closeable main window was found."),
        }
    };
    if let Err(e) = audit(
        store,
        serde_json::json!({ "at": Timestamp::now(), "Pid": row.pid, "Created": row.created, "result": result }),
    ) {
        return ActionResult::new(
            "action_requested_audit_failed",
            format!("{} Audit result failed: {e}", result.message),
        );
    }
    result
}
