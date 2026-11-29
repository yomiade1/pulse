//! Windows power requests (`powercfg /requests`). Windows reports them only to administrators; Pulse never
//! requests elevation, so a standard host reports `requires_elevation` without spawning anything.

use crate::model::WakeReport;
use crate::time::Timestamp;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Security::{
    CheckTokenMembership, CreateWellKnownSid, PSID, WinBuiltinAdministratorsSid,
};
use windows::core::BOOL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const OUTPUT_LIMIT: usize = 65536;

/// True when the current token has the Administrators group enabled (an elevated process).
pub fn elevated() -> bool {
    let mut sid = [0u8; 68];
    let mut size = sid.len() as u32;
    let psid = PSID(sid.as_mut_ptr().cast());
    let mut member = BOOL(0);
    // SAFETY: the SID buffer is large enough for any well-known SID (SECURITY_MAX_SID_SIZE).
    unsafe {
        CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(psid), &mut size).is_ok()
            && CheckTokenMembership(None, psid, &mut member).is_ok()
            && member.as_bool()
    }
}

fn bounded(
    mut stream: impl Read + Send + 'static,
) -> std::thread::JoinHandle<Result<String, String>> {
    std::thread::spawn(move || {
        let mut data = Vec::new();
        let mut buffer = [0u8; 2048];
        loop {
            let n = stream.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                return Ok(String::from_utf8_lossy(&data).into_owned());
            }
            if data.len() + n > OUTPUT_LIMIT {
                return Err("Diagnostic output exceeds 64 KiB limit".into());
            }
            data.extend_from_slice(&buffer[..n]);
        }
    })
}

pub fn wake_report() -> WakeReport {
    if !elevated() {
        return WakeReport {
            at: Timestamp::now(),
            status: "requires_elevation".into(),
            exit_code: None,
            output: "Windows only reports power requests to administrators. Run 'powercfg /requests' from an elevated terminal. Pulse does not request elevation.".into(),
        };
    }
    let unavailable = |message: String| WakeReport {
        at: Timestamp::now(),
        status: "unavailable".into(),
        exit_code: None,
        output: message,
    };
    let Some(dir) = super::system::system_directory() else {
        return unavailable("System directory unavailable".into());
    };
    let mut child = match Command::new(format!(r"{dir}\powercfg.exe"))
        .arg("/requests")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return unavailable(e.to_string()),
    };
    let stdout = child.stdout.take().map(bounded);
    let stderr = child.stderr.take().map(bounded);
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            Ok(None) => break Err("The operation was canceled.".to_owned()),
            Err(e) => break Err(e.to_string()),
        }
    };
    let status = match status {
        Ok(s) => s,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return unavailable(e);
        }
    };
    let collect = |h: Option<std::thread::JoinHandle<Result<String, String>>>| {
        h.map(|h| h.join().unwrap_or_else(|_| Err("reader failed".into())))
            .unwrap_or(Ok(String::new()))
    };
    match (collect(stdout), collect(stderr)) {
        (Ok(out), Ok(err)) => {
            let code = status.code();
            WakeReport {
                at: Timestamp::now(),
                status: if code == Some(0) {
                    "available".into()
                } else {
                    "unavailable (may require administrator inspection)".into()
                },
                exit_code: code,
                output: crate::text::clean(
                    &format!("{out}\n{err}").replace("\r\n", "\n"),
                    OUTPUT_LIMIT,
                )
                .replace('\u{0}', ""),
            }
        }
        (Err(e), _) | (_, Err(e)) => unavailable(e),
    }
}
