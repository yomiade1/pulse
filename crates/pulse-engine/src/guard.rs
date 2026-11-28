//! The process-action guard (docs/KILL-GUARD.md). `evaluate` and `precheck` are pure and give the same
//! verdicts, reasons and order as 0.2.1; `observe` (Windows) gathers the facts. Integrations can only assess:
//! no IPC, CLI or MCP operation executes an action.

use crate::model::{ActionAssessment, ActionResult, ProcessRow};

pub const REVIEW_REASON: &str = "Unsaved work and impact on child processes are unknown. Human confirmation is required; force can lose data.";
pub const ANCESTRY_UNVERIFIED: &str = "Requesting ancestry cannot be verified";
pub const ANCESTRY_UNINSPECTABLE: &str = "Requesting ancestry cannot be inspected";

/// Facts about the live process. `None` means "could not be determined" and fails closed.
#[derive(Clone, Debug, PartialEq)]
pub struct GuardFacts {
    pub pid: i32,
    pub start_ticks: i64,
    pub self_pid: i32,
    pub critical: Option<bool>,
    pub executable_path: Option<String>,
    pub executable_access_denied: bool,
    pub same_user: bool,
    pub hosts_service: Option<bool>,
    pub in_requesting_ancestry: bool,
    pub ancestry_problem: Option<String>,
    pub has_main_window: bool,
    pub windows_directory: String,
}

/// Case-insensitive (ordinal ignore-case) prefix test.
fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    let mut t = text.chars();
    for p in prefix.chars() {
        match t.next() {
            Some(c) if c == p || c.to_uppercase().eq(p.to_uppercase()) => {}
            _ => return false,
        }
    }
    true
}

/// The guard rules. Every failed rule adds its reason; any reason blocks. Unknown facts block.
pub fn evaluate(row: &ProcessRow, f: &GuardFacts) -> ActionAssessment {
    let mut reasons: Vec<String> = Vec::new();
    if f.start_ticks != row.created {
        reasons.push("PID now identifies a different process instance".into());
    }
    if f.pid == f.self_pid || f.pid <= 4 {
        reasons.push("The monitor and system processes are protected".into());
    }
    match f.critical {
        None => reasons.push("Critical-process status is unknown".into()),
        Some(true) => reasons.push("Windows critical process".into()),
        Some(false) => {}
    }
    if f.executable_access_denied {
        reasons.push("Executable access denied".into());
    } else {
        match &f.executable_path {
            None => reasons.push("Executable identity unavailable".into()),
            Some(path) => {
                let dir = format!("{}\\", f.windows_directory.trim_end_matches('\\'));
                if starts_with_ignore_case(path, &dir) {
                    reasons.push("Windows system executables are protected".into());
                }
            }
        }
    }
    if !f.same_user {
        reasons.push("Other-user or unresolved process owner".into());
    }
    match f.hosts_service {
        None => {
            reasons.push("Cannot establish whether this process hosts a Windows service".into())
        }
        Some(true) => reasons.push("Windows service process; manage it through Services".into()),
        Some(false) => {}
    }
    if f.in_requesting_ancestry {
        reasons.push("The monitor's requesting process ancestry is protected".into());
    }
    if let Some(problem) = &f.ancestry_problem {
        reasons.push(problem.clone());
    }
    let blocked = !reasons.is_empty();
    if !blocked {
        reasons.push(REVIEW_REASON.into());
    }
    ActionAssessment {
        pid: row.pid,
        created: row.created,
        verdict: if blocked { "blocked" } else { "human_review" }.into(),
        reasons,
        graceful_available: !blocked && f.has_main_window,
        force_available: !blocked,
    }
}

/// The verdict when the process has exited or cannot be opened at all.
pub fn uninspectable(row: &ProcessRow, message: &str) -> ActionAssessment {
    ActionAssessment {
        pid: row.pid,
        created: row.created,
        verdict: "blocked".into(),
        reasons: vec![format!("Process exited or cannot be inspected: {message}")],
        graceful_available: false,
        force_available: false,
    }
}

/// Checks that need no live process: human confirmation is mandatory and force needs the exact typed name
/// (ordinal, case-sensitive, no trimming).
pub fn precheck(
    row: &ProcessRow,
    force: bool,
    human_confirmed: bool,
    confirmation_name: Option<&str>,
) -> Option<ActionResult> {
    if !human_confirmed {
        return Some(ActionResult::new(
            "refused",
            "Human confirmation is required; noninteractive bypass is not supported",
        ));
    }
    if force && confirmation_name != Some(row.name.as_str()) {
        return Some(ActionResult::new(
            "refused",
            "Type the exact process name to confirm force termination",
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SELF: i32 = 5000;
    const WINDOWS: &str = r"C:\Windows";

    fn target() -> ProcessRow {
        ProcessRow {
            pid: 4242,
            created: 638_000_000_000_000_123,
            name: "editor".into(),
            path: Some(r"C:\Users\me\AppData\Local\Editor\editor.exe".into()),
            cpu: Some(1.0),
            working_set: Some(1),
            private_bytes: Some(1),
            threads: Some(1),
            status: "available".into(),
            read_bytes: None,
            write_bytes: None,
            io_rate: None,
        }
    }

    fn allowed() -> GuardFacts {
        let t = target();
        GuardFacts {
            pid: t.pid,
            start_ticks: t.created,
            self_pid: SELF,
            critical: Some(false),
            executable_path: t.path,
            executable_access_denied: false,
            same_user: true,
            hosts_service: Some(false),
            in_requesting_ancestry: false,
            ancestry_problem: None,
            has_main_window: true,
            windows_directory: WINDOWS.into(),
        }
    }

    fn blocked(facts: GuardFacts, reason: &str, row: Option<ProcessRow>) {
        let a = evaluate(&row.unwrap_or_else(target), &facts);
        assert_eq!(a.verdict, "blocked", "{reason}");
        assert_eq!(a.reasons.join(" | "), reason);
        assert!(
            !a.graceful_available && !a.force_available,
            "no action offered when blocked"
        );
    }

    #[test]
    fn ordinary_same_user_app_needs_human_review() {
        let a = evaluate(&target(), &allowed());
        assert_eq!(a.verdict, "human_review");
        assert!(a.graceful_available && a.force_available);
        assert_eq!(a.reasons.len(), 1);
        assert!(a.reasons[0].contains("Human confirmation is required"));
        assert_eq!(a.created, target().created);
    }

    #[test]
    fn windowless_app_offers_force_only() {
        let a = evaluate(
            &target(),
            &GuardFacts {
                has_main_window: false,
                ..allowed()
            },
        );
        assert!(a.verdict == "human_review" && !a.graceful_available && a.force_available);
    }

    #[test]
    fn self_is_protected() {
        blocked(
            GuardFacts {
                pid: SELF,
                ..allowed()
            },
            "The monitor and system processes are protected",
            Some(ProcessRow {
                pid: SELF,
                ..target()
            }),
        );
    }

    #[test]
    fn system_pids_up_to_four() {
        for pid in [0, 4] {
            blocked(
                GuardFacts { pid, ..allowed() },
                "The monitor and system processes are protected",
                Some(ProcessRow { pid, ..target() }),
            );
        }
        assert_eq!(
            evaluate(
                &ProcessRow { pid: 5, ..target() },
                &GuardFacts {
                    pid: 5,
                    ..allowed()
                }
            )
            .verdict,
            "human_review",
            "PID 5 is not special"
        );
    }

    #[test]
    fn critical_process() {
        blocked(
            GuardFacts {
                critical: Some(true),
                ..allowed()
            },
            "Windows critical process",
            None,
        );
        blocked(
            GuardFacts {
                critical: None,
                ..allowed()
            },
            "Critical-process status is unknown",
            None,
        );
    }

    #[test]
    fn windows_directory_executable() {
        blocked(
            GuardFacts {
                executable_path: Some(r"C:\Windows\System32\notepad.exe".into()),
                ..allowed()
            },
            "Windows system executables are protected",
            None,
        );
        blocked(
            GuardFacts {
                executable_path: Some(r"c:\windows\explorer.exe".into()),
                ..allowed()
            },
            "Windows system executables are protected",
            None,
        );
        blocked(
            GuardFacts {
                executable_path: Some(r"C:\Windows\x.exe".into()),
                windows_directory: r"C:\Windows\".into(),
                ..allowed()
            },
            "Windows system executables are protected",
            None,
        );
        assert_eq!(
            evaluate(
                &target(),
                &GuardFacts {
                    executable_path: Some(r"C:\WindowsApps\x.exe".into()),
                    ..allowed()
                }
            )
            .verdict,
            "human_review",
            "prefix match is by directory"
        );
    }

    #[test]
    fn unknown_or_denied_executable() {
        blocked(
            GuardFacts {
                executable_path: None,
                ..allowed()
            },
            "Executable identity unavailable",
            None,
        );
        blocked(
            GuardFacts {
                executable_path: None,
                executable_access_denied: true,
                ..allowed()
            },
            "Executable access denied",
            None,
        );
    }

    #[test]
    fn other_user() {
        blocked(
            GuardFacts {
                same_user: false,
                ..allowed()
            },
            "Other-user or unresolved process owner",
            None,
        );
    }

    #[test]
    fn service_host() {
        blocked(
            GuardFacts {
                hosts_service: Some(true),
                ..allowed()
            },
            "Windows service process; manage it through Services",
            None,
        );
        blocked(
            GuardFacts {
                hosts_service: None,
                ..allowed()
            },
            "Cannot establish whether this process hosts a Windows service",
            None,
        );
    }

    #[test]
    fn requesting_ancestry() {
        blocked(
            GuardFacts {
                in_requesting_ancestry: true,
                ..allowed()
            },
            "The monitor's requesting process ancestry is protected",
            None,
        );
        blocked(
            GuardFacts {
                ancestry_problem: Some(ANCESTRY_UNVERIFIED.into()),
                ..allowed()
            },
            ANCESTRY_UNVERIFIED,
            None,
        );
        blocked(
            GuardFacts {
                ancestry_problem: Some(ANCESTRY_UNINSPECTABLE.into()),
                ..allowed()
            },
            ANCESTRY_UNINSPECTABLE,
            None,
        );
    }

    #[test]
    fn pid_reuse() {
        blocked(
            GuardFacts {
                start_ticks: target().created + 1,
                ..allowed()
            },
            "PID now identifies a different process instance",
            None,
        );
    }

    #[test]
    fn every_failed_rule_is_reported_in_order() {
        let facts = GuardFacts {
            pid: 4,
            start_ticks: 1,
            self_pid: SELF,
            critical: None,
            executable_path: None,
            executable_access_denied: true,
            same_user: false,
            hosts_service: None,
            in_requesting_ancestry: true,
            ancestry_problem: Some(ANCESTRY_UNVERIFIED.into()),
            has_main_window: true,
            windows_directory: WINDOWS.into(),
        };
        let a = evaluate(&ProcessRow { pid: 4, ..target() }, &facts);
        assert_eq!(
            a.reasons.join("|"),
            "PID now identifies a different process instance|The monitor and system processes are protected|Critical-process status is unknown|Executable access denied|Other-user or unresolved process owner|Cannot establish whether this process hosts a Windows service|The monitor's requesting process ancestry is protected|Requesting ancestry cannot be verified"
        );
    }

    #[test]
    fn human_confirmation_is_mandatory() {
        assert_eq!(
            precheck(&target(), false, false, None).unwrap().status,
            "refused"
        );
        assert_eq!(
            precheck(&target(), true, false, Some("editor"))
                .unwrap()
                .status,
            "refused"
        );
        assert_eq!(precheck(&target(), false, true, None), None);
    }

    #[test]
    fn force_requires_the_exact_typed_name() {
        assert_eq!(precheck(&target(), true, true, Some("editor")), None);
        for typed in [
            None,
            Some(""),
            Some("Editor"),
            Some("editor "),
            Some("edit"),
        ] {
            assert_eq!(
                precheck(&target(), true, true, typed).unwrap().message,
                "Type the exact process name to confirm force termination",
                "{typed:?}"
            );
        }
    }

    #[test]
    fn uninspectable_blocks_with_one_reason() {
        let a = uninspectable(&target(), "Access is denied.");
        assert_eq!(a.verdict, "blocked");
        assert_eq!(
            a.reasons,
            vec!["Process exited or cannot be inspected: Access is denied.".to_owned()]
        );
        assert!(!a.force_available && !a.graceful_available);
    }
}
