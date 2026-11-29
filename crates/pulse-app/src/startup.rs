//! Sign-in launch. The entry is the 0.2.1 one (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value
//! `PulseWindows`), now pointing at this app with `--background` so it starts in the notification area.

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "PulseWindows";

/// The command stored in the Run value.
pub fn command(exe: &std::path::Path) -> String {
    format!("\"{}\" --background", exe.display())
}

/// What the current Run value means for this executable.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupState {
    pub enabled: bool,
    /// The value starts a different program (for example the 0.2.1 desktop); turning the option on replaces it.
    pub other_program: Option<String>,
}

pub fn interpret(value: Option<&str>, exe: &std::path::Path) -> StartupState {
    let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return StartupState {
            enabled: false,
            other_program: None,
        };
    };
    let program = if let Some(rest) = v.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        v.split(' ').next().unwrap_or("")
    };
    let ours = program.eq_ignore_ascii_case(&exe.display().to_string());
    StartupState {
        enabled: ours,
        other_program: (!ours).then(|| program.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn command_and_interpretation() {
        let exe = Path::new(r"C:\Users\a\AppData\Local\Programs\Pulse\pulse-app.exe");
        let c = command(exe);
        assert_eq!(
            c,
            "\"C:\\Users\\a\\AppData\\Local\\Programs\\Pulse\\pulse-app.exe\" --background"
        );
        assert_eq!(
            interpret(Some(&c), exe),
            StartupState {
                enabled: true,
                other_program: None
            }
        );
        let lower = c.to_lowercase();
        assert!(interpret(Some(&lower), exe).enabled);
        let old = interpret(Some(r#""C:\Pulse\Pulse.Desktop.exe" --tray"#), exe);
        assert!(!old.enabled);
        assert_eq!(
            old.other_program.as_deref(),
            Some(r"C:\Pulse\Pulse.Desktop.exe")
        );
        assert!(!interpret(None, exe).enabled);
        assert!(!interpret(Some("  "), exe).enabled);
    }
}
