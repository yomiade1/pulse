//! Port exposure: whether Windows Firewall lets the network reach a listening port. The inbound rules and the
//! profile state are read without elevation (`platform::read_firewall`); this module decides, per port, from
//! those facts:
//!
//! - bound to loopback: `local` (the firewall does not matter);
//! - the firewall is off for every active profile: `off`;
//! - an enabled inbound **block** rule matches: `blocked` (block rules win in Windows Firewall);
//! - an enabled inbound **allow** rule matches: `allowed`;
//! - otherwise the profile's default inbound action decides: `blocked by default` (Windows' default) or
//!   `allowed by default`.
//!
//! A rule matches when it applies to an active profile, its protocol is the port's (or any), its local ports
//! include the port (or are any), and its program is the owning executable (or any). Rules that name a service
//! or a packaged app, interface types, remote address restrictions and edge traversal are not evaluated; the
//! verdict says which rule decided so a person can check it in Windows Defender Firewall.

use crate::model::{FirewallState, PortRow};
use serde::Serialize;

/// Profile bits as Windows reports them (`NET_FW_PROFILE2_*`).
pub const DOMAIN: i32 = 1;
pub const PRIVATE: i32 = 2;
pub const PUBLIC: i32 = 4;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rule {
    pub name: String,
    pub enabled: bool,
    pub inbound: bool,
    pub allow: bool,
    /// Executable path; `None` means any program.
    pub application: Option<String>,
    /// 6 TCP, 17 UDP, 256 any (others never match a port).
    pub protocol: i32,
    /// `*`, or a comma-separated list of ports and ranges; keywords (RPC, Teredo, …) never match.
    pub local_ports: String,
    pub profiles: i32,
    /// The rule names a service or a package and so applies to fewer processes than it seems.
    pub scoped: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Facts {
    /// Active profiles (bit set of DOMAIN/PRIVATE/PUBLIC).
    pub current_profiles: i32,
    /// Profiles where the firewall is on.
    pub enabled_profiles: i32,
    /// Profiles whose default inbound action is block.
    pub default_block_profiles: i32,
    pub rules: Vec<Rule>,
}

fn port_listed(list: &str, port: i32) -> bool {
    let list = list.trim();
    if list.is_empty() || list == "*" {
        return true;
    }
    list.split(',').any(|part| {
        let part = part.trim();
        match part.split_once('-') {
            Some((a, b)) => match (a.trim().parse::<i32>(), b.trim().parse::<i32>()) {
                (Ok(a), Ok(b)) => (a..=b).contains(&port),
                _ => false,
            },
            None => part.parse::<i32>() == Ok(port),
        }
    })
}

fn matches(rule: &Rule, protocol: i32, port: i32, path: Option<&str>, profiles: i32) -> bool {
    rule.enabled
        && rule.inbound
        && !rule.scoped
        && rule.profiles & profiles != 0
        && (rule.protocol == 256 || rule.protocol == protocol)
        && port_listed(&rule.local_ports, port)
        && match (&rule.application, path) {
            (None, _) => true,
            (Some(a), Some(p)) => a.eq_ignore_ascii_case(p),
            (Some(_), None) => false,
        }
}

/// The verdict for one port row whose owner runs `path`.
pub fn evaluate(row: &PortRow, path: Option<&str>, f: &Facts) -> FirewallState {
    if row.binding == "loopback" {
        return FirewallState::new("local", None);
    }
    let protocol = if row.protocol.starts_with("TCP") {
        6
    } else {
        17
    };
    let active = f.current_profiles & f.enabled_profiles;
    if f.current_profiles == 0 {
        return FirewallState::new("unknown", None);
    }
    if active == 0 {
        return FirewallState::new("off", None);
    }
    let hits = || {
        f.rules
            .iter()
            .filter(move |r| matches(r, protocol, row.port, path, active))
    };
    if let Some(r) = hits().find(|r| !r.allow) {
        return FirewallState::new("blocked", Some(r.name.clone()));
    }
    if let Some(r) = hits().find(|r| r.allow) {
        return FirewallState::new("allowed", Some(r.name.clone()));
    }
    if active & f.default_block_profiles == active {
        FirewallState::new("blocked by default", None)
    } else {
        FirewallState::new("allowed by default", None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(protocol: &str, port: i32, binding: &str) -> PortRow {
        PortRow {
            protocol: protocol.into(),
            address: "0.0.0.0".into(),
            port,
            pid: 10,
            created: Some(1),
            process: Some("node.exe".into()),
            binding: binding.into(),
            identity_status: "verified".into(),
            firewall: None,
        }
    }

    fn rule(name: &str, allow: bool, app: Option<&str>, protocol: i32, ports: &str) -> Rule {
        Rule {
            name: name.into(),
            enabled: true,
            inbound: true,
            allow,
            application: app.map(Into::into),
            protocol,
            local_ports: ports.into(),
            profiles: PRIVATE | PUBLIC,
            scoped: false,
        }
    }

    fn facts(rules: Vec<Rule>) -> Facts {
        Facts {
            current_profiles: PRIVATE,
            enabled_profiles: DOMAIN | PRIVATE | PUBLIC,
            default_block_profiles: DOMAIN | PRIVATE | PUBLIC,
            rules,
        }
    }

    const NODE: &str = r"C:\Program Files\nodejs\node.exe";

    #[test]
    fn loopback_is_local_whatever_the_rules() {
        let f = facts(vec![rule("x", true, None, 256, "*")]);
        assert_eq!(
            evaluate(&row("TCP listen", 3000, "loopback"), Some(NODE), &f).state,
            "local"
        );
    }

    #[test]
    fn allow_rule_for_the_program_and_port() {
        let f = facts(vec![
            rule(
                "Node.js",
                true,
                Some(r"c:\program files\nodejs\NODE.exe"),
                6,
                "*",
            ),
            rule("Other", true, Some(r"C:\other.exe"), 6, "*"),
        ]);
        let v = evaluate(&row("TCP listen", 3000, "wildcard"), Some(NODE), &f);
        assert_eq!(
            (v.state.as_str(), v.rule.as_deref()),
            ("allowed", Some("Node.js"))
        );
        // Wrong protocol: the TCP rule does not cover UDP.
        assert_eq!(
            evaluate(&row("UDP bind", 3000, "wildcard"), Some(NODE), &f).state,
            "blocked by default"
        );
    }

    #[test]
    fn block_rules_win_and_port_lists_and_ranges_match() {
        let f = facts(vec![
            rule("Allow dev", true, None, 6, "3000-3010, 8080"),
            rule("Block 3005", false, None, 256, "3005"),
        ]);
        assert_eq!(
            evaluate(&row("TCP listen", 3001, "wildcard"), Some(NODE), &f).state,
            "allowed"
        );
        assert_eq!(
            evaluate(&row("TCP listen", 8080, "interface"), None, &f).state,
            "allowed"
        );
        let v = evaluate(&row("TCP listen", 3005, "wildcard"), Some(NODE), &f);
        assert_eq!(
            (v.state.as_str(), v.rule.as_deref()),
            ("blocked", Some("Block 3005"))
        );
        assert_eq!(
            evaluate(&row("TCP listen", 3011, "wildcard"), Some(NODE), &f).state,
            "blocked by default"
        );
        assert!(!port_listed("RPC", 135) && port_listed("*", 1) && port_listed("", 1));
    }

    #[test]
    fn profiles_disabled_rules_and_scoped_rules() {
        let mut domain_only = rule("Domain", true, None, 6, "*");
        domain_only.profiles = DOMAIN;
        let mut disabled = rule("Off", true, None, 6, "*");
        disabled.enabled = false;
        let mut service = rule("Svc", true, None, 6, "*");
        service.scoped = true;
        let f = facts(vec![domain_only, disabled, service]);
        assert_eq!(
            evaluate(&row("TCP listen", 80, "wildcard"), None, &f).state,
            "blocked by default"
        );
        let mut off = facts(vec![]);
        off.enabled_profiles = DOMAIN;
        assert_eq!(
            evaluate(&row("TCP listen", 80, "wildcard"), None, &off).state,
            "off"
        );
        let mut open = facts(vec![]);
        open.default_block_profiles = 0;
        assert_eq!(
            evaluate(&row("TCP listen", 80, "wildcard"), None, &open).state,
            "allowed by default"
        );
        assert_eq!(
            evaluate(&row("TCP listen", 80, "wildcard"), None, &Facts::default()).state,
            "unknown"
        );
        // A program-specific rule never matches when the owner's path is unknown.
        let f = facts(vec![rule("Node", true, Some(NODE), 6, "*")]);
        assert_eq!(
            evaluate(&row("TCP listen", 80, "wildcard"), None, &f).state,
            "blocked by default"
        );
    }
}
