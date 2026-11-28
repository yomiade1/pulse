//! Command-line parsing. Options come from the operation table; unknown options are rejected and both
//! `--name value` and `--name=value` are accepted (B16).

use pulse_ipc::spec::{ArgType, OperationSpec};
use serde_json::{Map, Value};

pub const GLOBAL: [&str; 3] = ["watch", "csv", "json"];

#[derive(Debug, Default, PartialEq)]
pub struct Invocation {
    pub arguments: Map<String, Value>,
    pub watch: bool,
    pub csv: bool,
    /// `--json`: the reply line exactly as the host sent it, also on a terminal.
    pub json: bool,
}

fn valid_options(spec: &OperationSpec) -> String {
    spec.arguments
        .iter()
        .map(|a| a.name)
        .chain(GLOBAL)
        .map(|n| format!("--{n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parses the arguments after the command name.
pub fn parse(spec: &OperationSpec, args: &[String]) -> Result<Invocation, String> {
    let mut out = Invocation::default();
    let mut seen = std::collections::HashSet::new();
    let mut i = 0;
    while i < args.len() {
        let token = &args[i];
        i += 1;
        let Some(body) = token.strip_prefix("--") else {
            return Err(format!(
                "Unexpected argument '{token}'. Options start with --; run 'pulse help'."
            ));
        };
        let (name, inline) = match body.split_once('=') {
            Some((n, v)) => (n, Some(v.to_owned())),
            None => (body, None),
        };
        if !seen.insert(name.to_owned()) {
            return Err(format!("Option --{name} given more than once"));
        }
        if GLOBAL.contains(&name) {
            if inline.is_some() {
                return Err(format!("--{name} does not take a value"));
            }
            match name {
                "watch" => out.watch = true,
                "csv" => out.csv = true,
                "json" => out.json = true,
                _ => {}
            }
            continue;
        }
        let Some(arg) = spec.arguments.iter().find(|a| a.name == name) else {
            return Err(format!(
                "Unknown option '--{name}' for {}. Valid options: {}",
                spec.name,
                valid_options(spec)
            ));
        };
        if arg.kind == ArgType::Boolean {
            let value = match inline.as_deref() {
                None | Some("true") => true,
                Some("false") => false,
                Some(other) => {
                    return Err(format!("--{name} must be true or false, got '{other}'"));
                }
            };
            if value {
                out.arguments.insert(name.to_owned(), Value::Bool(true));
            }
            continue;
        }
        let text = match inline {
            Some(v) => v,
            None => match args.get(i) {
                Some(next) if !next.starts_with("--") => {
                    i += 1;
                    next.clone()
                }
                _ => {
                    return Err(format!(
                        "Missing value for --{name} (use --{name}=VALUE for a value that starts with --)"
                    ));
                }
            },
        };
        let value = match arg.kind {
            ArgType::Integer => Value::from(
                text.trim()
                    .parse::<i64>()
                    .map_err(|_| format!("--{name} expects an integer, got '{text}'"))?,
            ),
            _ if name == "created" => {
                if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(format!("--created expects decimal UTC ticks, got '{text}'"));
                }
                Value::String(
                    text.parse::<i64>()
                        .map_err(|_| format!("--created is out of range: '{text}'"))?
                        .to_string(),
                )
            }
            _ => Value::String(text),
        };
        out.arguments.insert(name.to_owned(), value);
    }
    for required in spec.arguments.iter().filter(|a| a.required) {
        if !out.arguments.contains_key(required.name) {
            return Err(format!("{} requires --{}", spec.name, required.name));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_ipc::spec::find;

    fn p(op: &str, args: &[&str]) -> Result<Invocation, String> {
        parse(
            find(op).unwrap(),
            &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )
    }

    #[test]
    fn accepts_both_value_forms() {
        let a = p("top", &["--limit", "5", "--filter=--odd"]).unwrap();
        assert_eq!(a.arguments["limit"], 5);
        assert_eq!(a.arguments["filter"], "--odd");
        assert_eq!(
            p("top", &["--limit=7", "--csv", "--watch"]).unwrap(),
            Invocation {
                arguments: [("limit".to_owned(), Value::from(7))].into_iter().collect(),
                watch: true,
                csv: true,
                json: false
            }
        );
        assert!(p("top", &["--json"]).unwrap().json);
    }

    #[test]
    fn rejects_unknown_and_malformed_options() {
        assert!(
            p("top", &["--limt", "5"])
                .unwrap_err()
                .contains("Unknown option '--limt' for top")
        );
        assert!(
            p("top", &["--limit"])
                .unwrap_err()
                .contains("Missing value")
        );
        assert!(
            p("top", &["--filter", "--x"])
                .unwrap_err()
                .contains("--filter=VALUE")
        );
        assert!(
            p("top", &["--limit", "five"])
                .unwrap_err()
                .contains("expects an integer")
        );
        assert!(
            p("top", &["stray"])
                .unwrap_err()
                .contains("Unexpected argument")
        );
        assert!(
            p("top", &["--limit=1", "--limit=2"])
                .unwrap_err()
                .contains("more than once")
        );
        assert!(p("status", &["--csv=yes"]).is_err());
        assert!(
            p("process", &["--pid", "1"])
                .unwrap_err()
                .contains("requires --created")
        );
        assert!(p("process", &["--pid", "1", "--created", "-5"]).is_err());
    }

    #[test]
    fn identity_and_flags() {
        let a = p(
            "process",
            &["--pid", "4", "--created=638000000000000001", "--arguments"],
        )
        .unwrap();
        assert_eq!(a.arguments["created"], "638000000000000001");
        assert_eq!(a.arguments["arguments"], true);
        assert!(
            !p(
                "process",
                &["--pid", "4", "--created=1", "--arguments=false"]
            )
            .unwrap()
            .arguments
            .contains_key("arguments")
        );
    }
}
