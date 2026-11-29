//! Windows notifications for alerts. Windows shows a toast only for an app identity (AppUserModelID) that a
//! Start menu shortcut carries; both installers create that shortcut with the identity below. A build run
//! without an installer has no shortcut, so the caller falls back to the in-app toast.

use std::path::PathBuf;
use std::sync::Mutex;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    ToastActivatedEventArgs, ToastNotification, ToastNotificationManager,
};
use windows::core::{HSTRING, IInspectable, Interface};

/// The app identity the installers put on the Start menu shortcut (`identifier` in `tauri.conf.json`).
pub const APP_ID: &str = "app.pulse.windows";

/// Start menu folders where an installer puts the shortcut.
fn shortcut_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for base in ["APPDATA", "ProgramData"] {
        if let Some(b) = std::env::var_os(base) {
            let p = PathBuf::from(b).join(r"Microsoft\Windows\Start Menu\Programs");
            out.push(p.join("Pulse.lnk"));
            out.push(p.join(r"Pulse\Pulse.lnk"));
        }
    }
    out
}

/// Windows can show notifications for Pulse (an installer registered the identity).
pub fn identity_registered() -> bool {
    shortcut_candidates().iter().any(|p| p.is_file())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Toasts stay referenced until Windows reports activation or dismissal; a bounded list keeps the newest.
static LIVE: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

/// Shows a toast with an **Open** button. `on_open` runs (on a Windows thread) when the toast or the button is
/// clicked, with the view to open.
pub fn show(
    title: &str,
    message: &str,
    view: &str,
    on_open: impl Fn(String) + Send + Sync + 'static,
) -> Result<(), String> {
    let xml = format!(
        r#"<toast launch="{v}" activationType="foreground"><visual><binding template="ToastGeneric"><text>{t}</text><text>{m}</text></binding></visual><actions><action content="Open" arguments="{v}" activationType="foreground"/></actions></toast>"#,
        v = escape(view),
        t = escape(title),
        m = escape(message)
    );
    let run = || -> windows::core::Result<()> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        let fallback = view.to_owned();
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            move |_, args| {
                let chosen = args
                    .as_ref()
                    .and_then(|a| a.cast::<ToastActivatedEventArgs>().ok())
                    .and_then(|a| a.Arguments().ok())
                    .map(|a| a.to_string())
                    .filter(|a| !a.is_empty())
                    .unwrap_or_else(|| fallback.clone());
                on_open(chosen);
                Ok(())
            },
        ))?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?;
        notifier.Show(&toast)?;
        let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        live.push(toast);
        let n = live.len();
        if n > 20 {
            live.drain(..n - 20);
        }
        Ok(())
    };
    run().map_err(|e| e.message())
}
