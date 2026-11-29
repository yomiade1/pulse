//! Upgrade from the 0.2.1 PowerShell install. That version copied itself to
//! `%LOCALAPPDATA%\Programs\PulseWindows` (with `pulse-install.json`, `AppId` = `PulseWindows`), created the Start
//! menu shortcut `Pulse Windows.lnk`, and, when sign-in start was on, set the Run value `PulseWindows` to its
//! `Pulse.Desktop.exe`.
//!
//! The first time an installed 1.0 app starts for a user, it:
//! - points the Run value at itself (only when it pointed into the old copy, so the person's choice is kept),
//! - removes the old Start menu shortcut,
//! - removes the old program folder (only with the 0.2.1 marker and when no program from it is running).
//!
//! The data root (`%LOCALAPPDATA%\PulseWindows`: settings, history, logs) is never touched; the 1.0 engine reads
//! it in place. Planning is pure and unit-tested; [`run`] performs the plan on Windows.

use std::path::{Path, PathBuf};

pub const OLD_DIR: &str = r"Programs\PulseWindows";
pub const OLD_SHORTCUT: &str = "Pulse Windows.lnk";

/// What was found on this machine for this user.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// The old program folder, when it exists and carries the 0.2.1 marker.
    pub old_dir: Option<PathBuf>,
    /// A program from the old folder is running.
    pub old_running: bool,
    pub run_value: Option<String>,
    /// The old Start menu shortcut, when it exists.
    pub old_shortcut: Option<PathBuf>,
    /// This executable.
    pub exe: PathBuf,
    /// This executable was installed (not run from a build folder).
    pub installed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    SetRunValue(String),
    RemoveShortcut(PathBuf),
    RemoveOldDir(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Why the old folder was left in place, if it was.
    pub kept: Option<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.kept.is_none()
    }
}

/// Whether `value` (a Run command) starts a program inside `dir`.
pub fn run_value_points_into(value: &str, dir: &Path) -> bool {
    let program = match value.trim().strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(""),
        None => value.trim().split(' ').next().unwrap_or(""),
    };
    let dir = dir.display().to_string();
    let dir = dir.trim_end_matches('\\');
    program.len() > dir.len()
        && program[..dir.len()].eq_ignore_ascii_case(dir)
        && program.as_bytes()[dir.len()] == b'\\'
}

pub fn plan(f: &Facts) -> Plan {
    let mut p = Plan::default();
    if !f.installed {
        // A development build must not rewrite the sign-in entry to point at a build folder.
        return p;
    }
    let Some(dir) = &f.old_dir else {
        if let Some(s) = &f.old_shortcut {
            p.steps.push(Step::RemoveShortcut(s.clone()));
        }
        return p;
    };
    if let Some(v) = &f.run_value
        && run_value_points_into(v, dir)
    {
        p.steps
            .push(Step::SetRunValue(crate::startup::command(&f.exe)));
    }
    if let Some(s) = &f.old_shortcut {
        p.steps.push(Step::RemoveShortcut(s.clone()));
    }
    if f.old_running {
        p.kept = Some(format!(
            "The old Pulse 0.2.1 is still running from {}; quit it and Pulse will remove that folder next time it starts.",
            dir.display()
        ));
    } else {
        p.steps.push(Step::RemoveOldDir(dir.clone()));
    }
    p
}

/// Whether `dir` holds the 0.2.1 install marker.
pub fn has_marker(dir: &Path) -> bool {
    std::fs::read(dir.join("pulse-install.json"))
        .ok()
        .and_then(|b| {
            let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b).to_vec();
            serde_json::from_slice::<serde_json::Value>(&b).ok()
        })
        .and_then(|v| {
            v.get("AppId")
                .and_then(|a| a.as_str())
                .map(|a| a == "PulseWindows")
        })
        .unwrap_or(false)
}

/// Whether this executable runs from an installed location: next to the uninstaller the per-user installer
/// creates, or in the folder the per-machine MSI recorded (`HKLM\Software\Pulse\InstallDir`).
pub fn is_installed(exe: &Path, msi_dir: Option<&str>) -> bool {
    let Some(dir) = exe.parent() else {
        return false;
    };
    dir.join("uninstall.exe").is_file()
        || msi_dir.is_some_and(|m| {
            m.trim_end_matches('\\')
                .eq_ignore_ascii_case(dir.display().to_string().trim_end_matches('\\'))
        })
}

/// Collects the facts, applies the plan and returns a message for the person, if anything changed.
#[cfg(windows)]
pub fn run(exe: &Path) -> Option<String> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let dir = local.join(OLD_DIR);
    let old_dir = (dir.is_dir() && has_marker(&dir)).then(|| dir.clone());
    let shortcut = appdata.map(|a| {
        a.join(r"Microsoft\Windows\Start Menu\Programs")
            .join(OLD_SHORTCUT)
    });
    let facts = Facts {
        old_running: old_dir
            .as_ref()
            .is_some_and(|d| crate::registry::process_running_under(d)),
        old_dir,
        run_value: crate::registry::read_run_value(),
        old_shortcut: shortcut.filter(|s| s.is_file()),
        exe: exe.to_path_buf(),
        installed: is_installed(exe, crate::registry::msi_install_dir().as_deref()),
    };
    let plan = plan(&facts);
    if plan.is_empty() {
        return None;
    }
    let mut done = Vec::new();
    let mut problems = Vec::new();
    for step in &plan.steps {
        match step {
            Step::SetRunValue(c) => match crate::registry::write_run_value(Some(c)) {
                Ok(()) => done.push("sign-in start now opens this version"),
                Err(e) => problems.push(format!("the sign-in entry could not be updated ({e})")),
            },
            Step::RemoveShortcut(s) => match std::fs::remove_file(s) {
                Ok(()) => done.push("the old Start menu shortcut was removed"),
                Err(e) => problems.push(format!("the old shortcut could not be removed ({e})")),
            },
            Step::RemoveOldDir(d) => match std::fs::remove_dir_all(d) {
                Ok(()) => done.push("the old program folder was removed"),
                Err(e) => problems.push(format!(
                    "the old program folder {} could not be removed ({e})",
                    d.display()
                )),
            },
        }
    }
    let mut text = String::new();
    if !done.is_empty() {
        text.push_str("Pulse 0.2.1 was replaced: ");
        text.push_str(&done.join(", "));
        text.push_str(". Your settings and history were kept.");
    }
    if !problems.is_empty() {
        text.push_str(&format!(" Not done: {}.", problems.join("; ")));
    }
    if let Some(k) = plan.kept {
        text.push(' ');
        text.push_str(&k);
    }
    let text = text.trim().to_owned();
    pulse_engine::resilience::error_log::note(&format!("Upgrade from 0.2.1: {text}"));
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            old_dir: Some(PathBuf::from(
                r"C:\Users\a\AppData\Local\Programs\PulseWindows",
            )),
            old_running: false,
            run_value: Some(
                r#""C:\Users\a\AppData\Local\Programs\PulseWindows\Pulse.Desktop.exe" --tray"#
                    .into(),
            ),
            old_shortcut: Some(PathBuf::from(r"C:\Start\Pulse Windows.lnk")),
            exe: PathBuf::from(r"C:\Users\a\AppData\Local\Pulse\pulse-app.exe"),
            installed: true,
        }
    }

    #[test]
    fn full_upgrade_rewrites_run_value_and_removes_old_copy() {
        let p = plan(&facts());
        assert_eq!(
            p.steps,
            vec![
                Step::SetRunValue(
                    r#""C:\Users\a\AppData\Local\Pulse\pulse-app.exe" --background"#.into()
                ),
                Step::RemoveShortcut(PathBuf::from(r"C:\Start\Pulse Windows.lnk")),
                Step::RemoveOldDir(PathBuf::from(
                    r"C:\Users\a\AppData\Local\Programs\PulseWindows"
                )),
            ]
        );
        assert!(p.kept.is_none());
    }

    #[test]
    fn sign_in_choice_is_kept_when_it_was_off_or_elsewhere() {
        let mut f = facts();
        f.run_value = None;
        assert!(
            !plan(&f)
                .steps
                .iter()
                .any(|s| matches!(s, Step::SetRunValue(_)))
        );
        f.run_value = Some(r"C:\Other\tool.exe".into());
        assert!(
            !plan(&f)
                .steps
                .iter()
                .any(|s| matches!(s, Step::SetRunValue(_)))
        );
        // A sibling folder that only shares the prefix is not inside the old folder.
        f.run_value = Some(r#""C:\Users\a\AppData\Local\Programs\PulseWindows2\x.exe""#.into());
        assert!(
            !plan(&f)
                .steps
                .iter()
                .any(|s| matches!(s, Step::SetRunValue(_)))
        );
    }

    #[test]
    fn running_old_copy_is_kept_and_explained() {
        let mut f = facts();
        f.old_running = true;
        let p = plan(&f);
        assert!(!p.steps.iter().any(|s| matches!(s, Step::RemoveOldDir(_))));
        assert!(p.kept.unwrap().contains("still running"));
    }

    #[test]
    fn development_builds_change_nothing_and_clean_machines_need_nothing() {
        let mut f = facts();
        f.installed = false;
        assert!(plan(&f).is_empty());
        let clean = Facts {
            exe: PathBuf::from(r"C:\P\pulse-app.exe"),
            installed: true,
            ..Facts::default()
        };
        assert!(plan(&clean).is_empty());
    }

    #[test]
    fn marker_and_install_detection() {
        let dir = std::env::temp_dir().join(format!("pulse-legacy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!has_marker(&dir));
        std::fs::write(
            dir.join("pulse-install.json"),
            b"\xEF\xBB\xBF{\"AppId\":\"PulseWindows\",\"Version\":\"0.2.1\"}",
        )
        .unwrap();
        assert!(has_marker(&dir));
        std::fs::write(dir.join("pulse-install.json"), br#"{"AppId":"Other"}"#).unwrap();
        assert!(!has_marker(&dir));
        let exe = dir.join("pulse-app.exe");
        assert!(!is_installed(&exe, None));
        assert!(is_installed(&exe, Some(&format!("{}\\", dir.display()))));
        std::fs::write(dir.join("uninstall.exe"), b"").unwrap();
        assert!(is_installed(&exe, None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
