//! Administrative policy (Group Policy or registry). Policy is read from `HKLM\Software\Policies\Pulse` and
//! `HKCU\Software\Policies\Pulse`; a machine value wins over a user value. Policy wins over `settings.json`:
//! the engine keeps the person's saved settings untouched and applies policy on top, so lifting a policy restores
//! what they chose. The ADMX/ADML templates are in `packaging/policy`.
//!
//! | Value (DWORD unless noted)  | Effect when set |
//! |---|---|
//! | `DisableIntegrations` = 1      | Integrations (local pipe, CLI, MCP) forced off |
//! | `DisableCommandLineAccess` = 1 | Detailed process access, project matching by arguments and by working directory forced off; command-line redaction forced on |
//! | `DisableUpdates` = 1           | Update checks and installs off |
//! | `UpdateChannel` (REG_SZ)       | `stable` or `beta`: channel pinned |
//! | `DisableAgentSessions` = 1     | AI agent session provider forced off |
//! | `DisableContainers` = 1        | Docker provider forced off |

use crate::settings::Settings;
use serde::Serialize;

pub const MACHINE_KEY: &str = r"HKLM\Software\Policies\Pulse";
pub const USER_KEY: &str = r"HKCU\Software\Policies\Pulse";
pub const POLICY_SUBKEY: &str = r"Software\Policies\Pulse";

/// Where a policy value came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Machine,
    User,
}

/// A raw policy value as read from the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Dword(u32),
    Text(String),
}

/// Effective policy. `None` means not configured.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub disable_integrations: Option<Scope>,
    pub disable_command_line_access: Option<Scope>,
    pub disable_updates: Option<Scope>,
    /// Pinned channel (`stable` or `beta`) and where it came from.
    pub update_channel: Option<(String, Scope)>,
    pub disable_agent_sessions: Option<Scope>,
    pub disable_containers: Option<Scope>,
    /// Values that were present but not understood (wrong type or unknown channel), for About & health.
    pub ignored: Vec<String>,
}

pub const NAMES: [&str; 6] = [
    "DisableIntegrations",
    "DisableCommandLineAccess",
    "DisableUpdates",
    "UpdateChannel",
    "DisableAgentSessions",
    "DisableContainers",
];

impl Policy {
    /// Builds the policy from a lookup of `(scope, value name)`. Machine values are consulted first.
    pub fn from_lookup(lookup: &dyn Fn(Scope, &str) -> Option<Value>) -> Policy {
        let mut p = Policy::default();
        let flag = |name: &str, ignored: &mut Vec<String>| -> Option<Scope> {
            for scope in [Scope::Machine, Scope::User] {
                match lookup(scope, name) {
                    None => continue,
                    Some(Value::Dword(1)) => return Some(scope),
                    // 0 explicitly means "not enforced" at this scope; a machine 0 still lets a user value apply
                    // only if the machine value is absent, so stop here.
                    Some(Value::Dword(0)) => return None,
                    Some(other) => {
                        ignored.push(format!("{} {name} = {other:?}", scope_key(scope)));
                        return None;
                    }
                }
            }
            None
        };
        let mut ignored = Vec::new();
        p.disable_integrations = flag("DisableIntegrations", &mut ignored);
        p.disable_command_line_access = flag("DisableCommandLineAccess", &mut ignored);
        p.disable_updates = flag("DisableUpdates", &mut ignored);
        p.disable_agent_sessions = flag("DisableAgentSessions", &mut ignored);
        p.disable_containers = flag("DisableContainers", &mut ignored);
        for scope in [Scope::Machine, Scope::User] {
            match lookup(scope, "UpdateChannel") {
                None => continue,
                Some(Value::Text(t)) => {
                    let t = t.trim().to_ascii_lowercase();
                    if t == "stable" || t == "beta" {
                        p.update_channel = Some((t, scope));
                    } else {
                        ignored.push(format!("{} UpdateChannel = {t:?}", scope_key(scope)));
                    }
                }
                Some(other) => {
                    ignored.push(format!("{} UpdateChannel = {other:?}", scope_key(scope)))
                }
            }
            break;
        }
        p.ignored = ignored;
        p
    }

    pub fn is_empty(&self) -> bool {
        *self == Policy::default()
    }

    /// The settings in force: `user` with every policy applied.
    pub fn apply(&self, user: &Settings) -> Settings {
        let mut s = user.clone();
        if self.disable_integrations.is_some() {
            s.integrations = false;
        }
        if self.disable_command_line_access.is_some() {
            s.detailed_process_access = false;
            s.project_arguments = false;
            s.project_working_directories = false;
            s.redact_command_lines = true;
        }
        if self.disable_updates.is_some() {
            s.updates_enabled = false;
        }
        if let Some((channel, _)) = &self.update_channel {
            s.update_channel = channel.clone();
        }
        if self.disable_agent_sessions.is_some() {
            s.agent_logs_enabled = false;
        }
        if self.disable_containers.is_some() {
            s.docker_enabled = false;
        }
        s
    }

    /// Settings fields (in their `settings.json` names) that policy fixes, with the scope that fixes them.
    pub fn locked_fields(&self) -> Vec<(&'static str, Scope)> {
        let mut out = Vec::new();
        if let Some(s) = self.disable_integrations {
            out.push(("Integrations", s));
        }
        if let Some(s) = self.disable_command_line_access {
            for f in [
                "DetailedProcessAccess",
                "ProjectArguments",
                "ProjectWorkingDirectories",
                "RedactCommandLines",
            ] {
                out.push((f, s));
            }
        }
        if let Some(s) = self.disable_updates {
            out.push(("UpdatesEnabled", s));
        }
        if let Some((_, s)) = &self.update_channel {
            out.push(("UpdateChannel", *s));
        }
        if let Some(s) = self.disable_agent_sessions {
            out.push(("AgentLogsEnabled", s));
        }
        if let Some(s) = self.disable_containers {
            out.push(("DockerEnabled", s));
        }
        out
    }

    pub fn locks(&self, field: &str) -> bool {
        self.locked_fields().iter().any(|(f, _)| *f == field)
    }
}

fn scope_key(scope: Scope) -> &'static str {
    match scope {
        Scope::Machine => MACHINE_KEY,
        Scope::User => USER_KEY,
    }
}

/// Reads the policy from the registry (Windows) or reports none.
pub fn read() -> Policy {
    Policy::from_lookup(&crate::platform::read_policy_value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup(values: &[(Scope, &str, Value)]) -> impl Fn(Scope, &str) -> Option<Value> {
        let map: HashMap<(Scope, String), Value> = values
            .iter()
            .map(|(s, n, v)| ((*s, n.to_string()), v.clone()))
            .collect();
        move |s, n| map.get(&(s, n.to_string())).cloned()
    }

    #[test]
    fn nothing_configured_changes_nothing() {
        let p = Policy::from_lookup(&lookup(&[]));
        assert!(p.is_empty());
        let s = Settings {
            integrations: true,
            ..Settings::default()
        };
        assert_eq!(p.apply(&s), s);
        assert!(p.locked_fields().is_empty());
    }

    #[test]
    fn machine_wins_over_user() {
        let p = Policy::from_lookup(&lookup(&[
            (Scope::User, "DisableIntegrations", Value::Dword(1)),
            (Scope::Machine, "DisableIntegrations", Value::Dword(0)),
            (Scope::User, "DisableContainers", Value::Dword(1)),
            (Scope::Machine, "UpdateChannel", Value::Text("Beta".into())),
            (Scope::User, "UpdateChannel", Value::Text("stable".into())),
        ]));
        assert_eq!(p.disable_integrations, None, "machine 0 is not overridden");
        assert_eq!(p.disable_containers, Some(Scope::User));
        assert_eq!(p.update_channel, Some(("beta".into(), Scope::Machine)));
    }

    #[test]
    fn every_lock_forces_its_settings() {
        let p = Policy::from_lookup(&lookup(&[
            (Scope::Machine, "DisableIntegrations", Value::Dword(1)),
            (Scope::Machine, "DisableCommandLineAccess", Value::Dword(1)),
            (Scope::User, "DisableUpdates", Value::Dword(1)),
            (Scope::User, "UpdateChannel", Value::Text("stable".into())),
            (Scope::Machine, "DisableAgentSessions", Value::Dword(1)),
            (Scope::Machine, "DisableContainers", Value::Dword(1)),
        ]));
        let user = Settings {
            integrations: true,
            detailed_process_access: true,
            project_arguments: true,
            project_working_directories: true,
            redact_command_lines: false,
            updates_enabled: true,
            update_channel: "beta".into(),
            agent_logs_enabled: true,
            docker_enabled: true,
            ..Settings::default()
        };
        let s = p.apply(&user);
        assert!(!s.integrations && !s.detailed_process_access && !s.project_arguments);
        assert!(!s.project_working_directories && s.redact_command_lines);
        assert!(!s.updates_enabled && s.update_channel == "stable");
        assert!(!s.agent_logs_enabled && !s.docker_enabled);
        assert!(p.locks("Integrations") && p.locks("UpdateChannel") && !p.locks("Theme"));
        assert_eq!(p.locked_fields().len(), 9);
    }

    #[test]
    fn wrong_types_and_unknown_channels_are_ignored_and_reported() {
        let p = Policy::from_lookup(&lookup(&[
            (
                Scope::Machine,
                "DisableIntegrations",
                Value::Text("1".into()),
            ),
            (Scope::User, "DisableUpdates", Value::Dword(7)),
            (Scope::User, "UpdateChannel", Value::Text("nightly".into())),
        ]));
        assert_eq!(p.disable_integrations, None);
        assert_eq!(p.disable_updates, None);
        assert_eq!(p.update_channel, None);
        assert_eq!(p.ignored.len(), 3);
        assert!(!p.is_empty(), "ignored values are still shown in health");
    }

    #[test]
    fn admx_template_defines_every_value() {
        let admx = include_str!("../../../packaging/policy/Pulse.admx");
        let adml = include_str!("../../../packaging/policy/en-US/Pulse.adml");
        for name in NAMES {
            assert!(
                admx.contains(&format!("valueName=\"{name}\"")),
                "{name} missing from ADMX"
            );
            assert!(
                adml.contains(&format!("<string id=\"{name}\">")),
                "{name} missing from ADML"
            );
        }
        assert!(admx.contains(r#"key="Software\Policies\Pulse""#));
    }
}
