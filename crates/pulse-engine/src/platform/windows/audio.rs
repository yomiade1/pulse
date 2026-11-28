//! Per-app audio sessions on the default render device (Core Audio).

use crate::model::AudioSession;
use windows::Win32::Media::Audio::{
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::core::{GUID, Interface, PWSTR};

/// Takes ownership of a COM-allocated string.
///
/// # Safety
/// `p` must be null or a string allocated with `CoTaskMemAlloc`.
unsafe fn take(p: PWSTR) -> String {
    // SAFETY: guaranteed by the caller; freed exactly once.
    unsafe {
        let text = super::pwstr(p).unwrap_or_default();
        if !p.is_null() {
            CoTaskMemFree(Some(p.0 as _));
        }
        text
    }
}

fn visit(
    mut action: impl FnMut(&IAudioSessionControl2, &ISimpleAudioVolume) -> windows::core::Result<bool>,
) -> windows::core::Result<()> {
    // SAFETY: COM calls on interfaces obtained from the enumerator; references are released on drop.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let endpoint = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = endpoint.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        let count = sessions.GetCount()?.clamp(0, 1024);
        for i in 0..count {
            let control = sessions.GetSession(i)?;
            let control2: IAudioSessionControl2 = control.cast()?;
            let volume: ISimpleAudioVolume = control.cast()?;
            if !action(&control2, &volume)? {
                break;
            }
        }
        Ok(())
    }
}

pub fn audio_sessions() -> Result<Vec<AudioSession>, String> {
    let mut rows = Vec::new();
    visit(|control, volume| {
        // SAFETY: COM calls on live interfaces; returned strings are freed by `take`.
        unsafe {
            let id = take(control.GetSessionInstanceIdentifier()?);
            let pid = control.GetProcessId().unwrap_or(0);
            let mut name = take(control.GetDisplayName()?);
            if name.is_empty() {
                name = super::process::open_limited(pid)
                    .ok()
                    .and_then(|h| super::process::image_path(&h))
                    .map(|p| super::process::stem(&p))
                    .unwrap_or_else(|| {
                        if pid == 0 {
                            "System sounds".into()
                        } else {
                            format!("Process {pid}")
                        }
                    });
            }
            rows.push(AudioSession {
                id: crate::text::field(&id),
                pid,
                name: crate::text::name(&name),
                volume: volume.GetMasterVolume()?,
                muted: volume.GetMute()?.as_bool(),
            });
        }
        Ok(true)
    })
    .map_err(|e| super::message(&e))?;
    Ok(rows)
}

pub fn set_audio(instance_id: &str, level: f32, mute: bool) -> Result<(), String> {
    let mut found = false;
    visit(|control, volume| {
        // SAFETY: COM calls on live interfaces.
        unsafe {
            if take(control.GetSessionInstanceIdentifier()?) != instance_id {
                return Ok(true);
            }
            let context = GUID::zeroed();
            volume.SetMasterVolume(level.clamp(0.0, 1.0), &context)?;
            volume.SetMute(mute, &context)?;
        }
        found = true;
        Ok(false)
    })
    .map_err(|e| super::message(&e))?;
    if found {
        Ok(())
    } else {
        Err("Audio session exited; refresh before retrying".into())
    }
}
