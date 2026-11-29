//! Pulse desktop app. The engine runs in this process; a Tauri 2 window shows it, a tray icon and flyout keep it
//! reachable while the window is closed, and the pipe server for the CLI and MCP runs only while integrations
//! are enabled.
//!
//! Everything that does not need a window (placement maths, settings validation, the flyout toggle, the
//! sample series, history CSV, the sign-in command) is portable and tested on any OS. The Tauri wiring lives in
//! [`app`] and is compiled only on Windows.

#![cfg_attr(windows, windows_subsystem = "windows")]
// Without the Windows wiring most of the portable code is only exercised by tests.
#![cfg_attr(not(windows), allow(dead_code))]

mod bridge;
mod desktop_state;
mod diagnostics;
mod flyout;
mod legacy;
mod placement;
mod startup;
mod updates;

#[cfg(test)]
mod recording_tests;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
mod toast;

/// Command-line options understood by the app (and forwarded to a running instance by a second launch).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launch {
    /// Start in the notification area without opening the window (used by the sign-in entry).
    pub background: bool,
    /// Ask a running instance to quit (used by the smoke test and scripts).
    pub quit: bool,
    /// Open the window on this view.
    pub view: Option<String>,
}

impl Launch {
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Launch {
        let mut launch = Launch::default();
        for a in args {
            match a.as_str() {
                "--background" => launch.background = true,
                "--quit" => launch.quit = true,
                other => {
                    if let Some(v) = other.strip_prefix("--view=") {
                        launch.view = Some(v.to_owned());
                    }
                }
            }
        }
        launch
    }
}

#[cfg(windows)]
fn main() {
    app::run(Launch::parse(std::env::args().skip(1)));
}

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "pulse-app {} is the Windows desktop app; on this platform use pulse-host and the pulse CLI.",
        pulse_engine::VERSION
    );
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::Launch;

    #[test]
    fn launch_options() {
        let l = Launch::parse([
            "--background".to_string(),
            "--view=ports".into(),
            "x".into(),
        ]);
        assert!(l.background && !l.quit);
        assert_eq!(l.view.as_deref(), Some("ports"));
        assert!(Launch::parse(["--quit".to_string()]).quit);
        assert_eq!(Launch::parse(Vec::<String>::new()), Launch::default());
    }
}
