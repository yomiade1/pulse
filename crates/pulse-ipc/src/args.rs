//! Validated arguments for one operation. `Arguments::parse` is the only place request arguments are interpreted.

use crate::spec::{ArgType, ArgumentSpec, OperationSpec};
use serde_json::Value;

/// A request that fails validation (`invalid_request`).
#[derive(Debug, Clone, PartialEq)]
pub struct Invalid(pub String);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Arguments {
    values: serde_json::Map<String, Value>,
}

fn check(arg: &ArgumentSpec, v: &Value) -> Result<(), Invalid> {
    match arg.kind {
        ArgType::Integer => {
            let n = v.as_i64();
            let ok = n.is_some_and(|n| {
                n >= arg.minimum.unwrap_or(i64::MIN) && n <= arg.maximum.unwrap_or(i64::MAX)
            });
            if !ok {
                let mut m = format!("'{}' must be an integer", arg.name);
                if let Some(min) = arg.minimum {
                    m.push_str(&format!(" from {min}"));
                }
                if let Some(max) = arg.maximum {
                    m.push_str(&format!(" to {max}"));
                }
                return Err(Invalid(m));
            }
        }
        ArgType::String => {
            let ok = v.as_str().is_some_and(|s| {
                s.encode_utf16().count() <= arg.max_length.unwrap_or(usize::MAX)
                    && arg.pattern.is_none_or(|p| pattern(p).is_match(s))
            });
            if !ok {
                let mut m = format!("'{}' must be a string", arg.name);
                if let Some(length) = arg.max_length {
                    m.push_str(&format!(" of at most {length} characters"));
                }
                if let Some(p) = arg.pattern {
                    m.push_str(&format!(" matching {p}"));
                }
                return Err(Invalid(m));
            }
        }
        ArgType::Boolean => {
            if !v.is_boolean() {
                return Err(Invalid(format!("'{}' must be a boolean", arg.name)));
            }
        }
    }
    Ok(())
}

fn pattern(p: &str) -> regex::Regex {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, regex::Regex>>,
    > = std::sync::OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    cache
        .entry(p.to_owned())
        .or_insert_with(|| regex::Regex::new(p).expect("valid argument pattern"))
        .clone()
}

impl Arguments {
    pub fn parse(raw: Option<&Value>, spec: &OperationSpec) -> Result<Self, Invalid> {
        let object = match raw {
            None | Some(Value::Null) => None,
            Some(Value::Object(o)) => Some(o),
            Some(_) => return Err(Invalid("Arguments must be a JSON object".into())),
        };
        if let Some(o) = object {
            for (name, value) in o {
                let Some(arg) = spec.arguments.iter().find(|a| a.name == name) else {
                    return Err(Invalid(if spec.arguments.is_empty() {
                        format!("{} accepts no arguments", spec.name)
                    } else {
                        format!(
                            "{} does not accept '{name}'; expected {}",
                            spec.name,
                            spec.arguments
                                .iter()
                                .map(|a| a.name)
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    }));
                };
                check(arg, value)?;
            }
        }
        for required in spec.arguments.iter().filter(|a| a.required) {
            if !object.is_some_and(|o| o.contains_key(required.name)) {
                return Err(Invalid(format!(
                    "{} requires '{}'",
                    spec.name, required.name
                )));
            }
        }
        Ok(Self {
            values: object.cloned().unwrap_or_default(),
        })
    }

    pub fn integer(&self, name: &str) -> Option<i64> {
        self.values.get(name).and_then(Value::as_i64)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.values.get(name).and_then(Value::as_str)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.values.get(name).and_then(Value::as_bool) == Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::find;

    fn parse(json: &str, op: &str) -> Result<Arguments, Invalid> {
        Arguments::parse(
            Some(&serde_json::from_str(json).unwrap()),
            find(op).unwrap(),
        )
    }

    #[test]
    fn valid_arguments_are_read() {
        let a = parse(r#"{"limit":3,"filter":"x"}"#, "top").unwrap();
        assert_eq!(a.integer("limit"), Some(3));
        assert_eq!(a.text("filter"), Some("x"));
        assert_eq!(
            Arguments::parse(None, find("top").unwrap())
                .unwrap()
                .integer("limit"),
            None
        );
        assert!(
            parse(r#"{"pid":1,"created":"5","arguments":true}"#, "process")
                .unwrap()
                .flag("arguments")
        );
    }

    #[test]
    fn invalid_arguments_are_rejected() {
        for (json, op) in [
            (r#"{"created":"5"}"#, "process"),
            (r#"{"pid":1,"created":5}"#, "process"),
            (r#"{"pid":1,"created":"-5"}"#, "process"),
            (r#"{"pid":1,"created":"12345678901234567890"}"#, "process"),
            (r#"{"limit":0}"#, "top"),
            (r#"{"limit":1001}"#, "top"),
            (r#"{"limit":1.5}"#, "top"),
            (r#"{"limit":1.0}"#, "top"),
            (r#"{"bad":true}"#, "top"),
            (r#"{"x":1}"#, "status"),
            ("[]", "top"),
            (r#"{"pid":1,"created":"5","arguments":1}"#, "process"),
        ] {
            assert!(parse(json, op).is_err(), "{json}");
        }
        assert!(parse(&format!(r#"{{"filter":"{}"}}"#, "x".repeat(261)), "top").is_err());
        assert!(parse(&format!(r#"{{"filter":"{}"}}"#, "x".repeat(260)), "top").is_ok());
    }

    #[test]
    fn messages_match_0_2_1() {
        assert_eq!(
            parse(r#"{"limt":5}"#, "top").unwrap_err().0,
            "top does not accept 'limt'; expected limit, filter"
        );
        assert_eq!(
            parse(r#"{"x":1}"#, "status").unwrap_err().0,
            "status accepts no arguments"
        );
        assert_eq!(
            parse(r#"{"limit":0}"#, "top").unwrap_err().0,
            "'limit' must be an integer from 1 to 1000"
        );
        assert_eq!(
            parse(r#"{"created":"5"}"#, "process").unwrap_err().0,
            "process requires 'pid'"
        );
        assert_eq!(
            parse("[1]", "top").unwrap_err().0,
            "Arguments must be a JSON object"
        );
    }
}
