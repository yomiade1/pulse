//! Validates JSON against the fixtures in `tests/contracts`. Implements only the JSON Schema 2020-12 keywords
//! listed in `tests/contracts/README.md`; any other keyword is an error, so every host's validator reads the
//! fixtures the same way (a port of `tests/Shared/Contracts.cs`).

use regex::Regex;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const KEYWORDS: [&str; 18] = [
    "$schema",
    "$id",
    "$defs",
    "$ref",
    "$comment",
    "title",
    "description",
    "type",
    "enum",
    "const",
    "pattern",
    "minimum",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "oneOf",
    "anyOf",
];

pub struct Schemas {
    root: PathBuf,
    files: RefCell<HashMap<String, Value>>,
}

/// Finds `tests/contracts` above the current directory or the executable.
pub fn find_root() -> PathBuf {
    let starts = [
        std::env::current_dir().ok(),
        std::env::current_exe().ok(),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
    ];
    for start in starts.into_iter().flatten() {
        for dir in start.ancestors() {
            let candidate = dir.join("tests").join("contracts");
            if candidate.join("envelope.schema.json").exists() {
                return candidate;
            }
        }
    }
    panic!("tests/contracts not found");
}

fn normalize(path: &str) -> String {
    let unified = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for p in unified.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn describe(v: &Value) -> String {
    match v {
        Value::String(_) => "string".into(),
        Value::Number(n) => format!("number {n}"),
        Value::Bool(_) => "boolean".into(),
        Value::Null => "null".into(),
        Value::Array(_) => "array".into(),
        Value::Object(_) => "object".into(),
    }
}

fn is(v: &Value, t: &str) -> bool {
    match t {
        "null" => v.is_null(),
        "boolean" => v.is_boolean(),
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
        "object" => v.is_object(),
        "array" => v.is_array(),
        other => panic!("unknown type {other}"),
    }
}

impl Schemas {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            files: RefCell::new(HashMap::new()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn load(&self, relative: &str) -> Value {
        let relative = normalize(relative);
        if let Some(v) = self.files.borrow().get(&relative) {
            return v.clone();
        }
        let text = std::fs::read_to_string(self.root.join(&relative))
            .unwrap_or_else(|e| panic!("{relative}: {e}"));
        let value: Value =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{relative}: {e}"));
        self.files.borrow_mut().insert(relative, value.clone());
        value
    }

    fn resolve(&self, file: &str, pointer: &str) -> Value {
        let mut node = self.load(file);
        for part in pointer.split('/').filter(|p| !p.is_empty()) {
            let key = part.replace("~1", "/").replace("~0", "~");
            node = node
                .get(&key)
                .cloned()
                .unwrap_or_else(|| panic!("{file}: no {pointer}"));
        }
        node
    }

    /// Every violation as `path: message`; empty means valid.
    pub fn validate(&self, value: &Value, file: &str, pointer: &str) -> Vec<String> {
        let schema = self.resolve(file, pointer);
        let mut errors = Vec::new();
        self.check(value, &schema, file, "$", &mut errors);
        errors
    }

    fn check(&self, v: &Value, s: &Value, file: &str, path: &str, errors: &mut Vec<String>) {
        if s == &Value::Bool(true) {
            return;
        }
        let Some(schema) = s.as_object() else {
            panic!("{file}: schema at {path} must be an object")
        };
        for keyword in schema.keys() {
            assert!(
                KEYWORDS.contains(&keyword.as_str()),
                "{file}: unsupported keyword '{keyword}' at {path}"
            );
        }
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let (target_file, pointer) = match reference.split_once('#') {
                Some(("", p)) => (file.to_owned(), p.to_owned()),
                Some((f, p)) => (
                    normalize(&format!(
                        "{}/{f}",
                        Path::new(file)
                            .parent()
                            .map(|d| d.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    )),
                    p.to_owned(),
                ),
                None => (
                    normalize(&format!(
                        "{}/{reference}",
                        Path::new(file)
                            .parent()
                            .map(|d| d.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    )),
                    String::new(),
                ),
            };
            let target = self.resolve(&target_file, &pointer);
            self.check(v, &target, &target_file, path, errors);
        }
        if let Some(t) = schema.get("type") {
            let allowed: Vec<&str> = match t {
                Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
                Value::String(s) => vec![s.as_str()],
                _ => vec![],
            };
            if !allowed.iter().any(|a| is(v, a)) {
                errors.push(format!(
                    "{path}: expected {}, got {}",
                    allowed.join(" or "),
                    describe(v)
                ));
                return;
            }
        }
        if let Some(c) = schema.get("const")
            && v != c
        {
            errors.push(format!("{path}: expected {c}, got {}", describe(v)));
        }
        if let Some(options) = schema.get("enum").and_then(Value::as_array)
            && !options.contains(v)
        {
            errors.push(format!(
                "{path}: {} is not one of {}",
                describe(v),
                Value::Array(options.clone())
            ));
        }
        if let (Some(p), Some(text)) = (schema.get("pattern").and_then(Value::as_str), v.as_str())
            && !Regex::new(p).expect("pattern").is_match(text)
        {
            errors.push(format!("{path}: \"{text}\" does not match {p}"));
        }
        if let (Some(min), Some(n)) = (schema.get("minimum").and_then(Value::as_f64), v.as_f64())
            && n < min
        {
            errors.push(format!("{path}: {n} is below {min}"));
        }
        if let Some(object) = v.as_object() {
            let properties = schema.get("properties").and_then(Value::as_object);
            if let Some(required) = schema.get("required").and_then(Value::as_array) {
                for name in required.iter().filter_map(Value::as_str) {
                    if !object.contains_key(name) {
                        errors.push(format!("{path}: missing required '{name}'"));
                    }
                }
            }
            for (name, member) in object {
                if let Some(member_schema) = properties.and_then(|p| p.get(name)) {
                    self.check(
                        member,
                        member_schema,
                        file,
                        &format!("{path}.{name}"),
                        errors,
                    );
                } else if let Some(extra) = schema.get("additionalProperties") {
                    if extra == &Value::Bool(false) {
                        errors.push(format!("{path}: unexpected property '{name}'"));
                    } else {
                        self.check(member, extra, file, &format!("{path}.{name}"), errors);
                    }
                }
            }
        }
        if let (Some(items), Some(array)) = (schema.get("items"), v.as_array()) {
            for (i, item) in array.iter().enumerate() {
                self.check(item, items, file, &format!("{path}[{i}]"), errors);
            }
        }
        for (keyword, exactly_one) in [("oneOf", true), ("anyOf", false)] {
            let Some(branches) = schema.get(keyword).and_then(Value::as_array) else {
                continue;
            };
            let results: Vec<Vec<String>> = branches
                .iter()
                .map(|b| {
                    let mut e = Vec::new();
                    self.check(v, b, file, path, &mut e);
                    e
                })
                .collect();
            let matches = results.iter().filter(|r| r.is_empty()).count();
            if matches == 0 {
                let closest = results
                    .iter()
                    .min_by_key(|r| r.len())
                    .map(|r| r.join("; "))
                    .unwrap_or_default();
                errors.push(format!(
                    "{path}: matches no {keyword} branch; closest: {closest}"
                ));
            } else if exactly_one && matches > 1 {
                errors.push(format!("{path}: matches {matches} oneOf branches"));
            }
        }
    }
}
