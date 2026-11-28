//! Reads `tests/contracts` and checks replies, error cases and MCP cases (a port of `ContractSuite`).

use crate::schema::Schemas;
use serde_json::Value;

pub struct Suite {
    pub schemas: Schemas,
}

#[derive(Debug, Clone)]
pub struct IpcCase {
    pub name: String,
    pub integrations: bool,
    pub snapshot: bool,
    pub detailed_access: bool,
    pub in_process_only: bool,
    pub request: String,
    pub expect: String,
    pub message_contains: Option<String>,
}

#[derive(Debug, Clone)]
pub struct McpCase {
    pub name: String,
    pub host: String,
    pub line: String,
    pub expect: Value,
}

impl Suite {
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self {
        Self {
            schemas: Schemas::new(root),
        }
    }

    pub fn open() -> Self {
        Self::new(crate::schema::find_root())
    }

    pub fn fixture_operations(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.schemas.root().join("operations"))
            .expect("operations directory")
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .map(|e| {
                self.schemas
                    .load(&format!("operations/{}", e.file_name().to_string_lossy()))["operation"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        names.sort();
        names
    }

    pub fn check_data(&self, operation: &str, data: &Value) -> Vec<String> {
        self.schemas
            .validate(data, &format!("operations/{operation}.json"), "/data")
    }

    pub fn check_reply(&self, reply: &Value) -> Vec<String> {
        let mut errors = self.schemas.validate(reply, "envelope.schema.json", "");
        if errors.is_empty() && reply["Error"].is_null() {
            errors.extend(self.check_data(
                reply["Operation"].as_str().unwrap_or_default(),
                &reply["Data"],
            ));
        }
        errors
    }

    pub fn ipc_cases(&self, self_pid: i32, self_created: i64) -> Vec<IpcCase> {
        let errors = self.schemas.load("errors.json");
        errors["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .map(|c| {
                let state = &c["state"];
                let flag = |name: &str, fallback: bool| {
                    state.get(name).and_then(Value::as_bool).unwrap_or(fallback)
                };
                IpcCase {
                    name: c["name"].as_str().unwrap_or_default().into(),
                    integrations: flag("integrations", true),
                    snapshot: flag("snapshot", true),
                    detailed_access: flag("detailedAccess", false),
                    in_process_only: c.get("transport").is_some(),
                    request: c["request"]
                        .as_str()
                        .unwrap_or_default()
                        .replace("{selfPid}", &self_pid.to_string())
                        .replace("{selfCreated}", &self_created.to_string()),
                    expect: c["expect"].as_str().unwrap_or_default().into(),
                    message_contains: c
                        .get("messageContains")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                }
            })
            .collect()
    }

    pub fn check_case(&self, c: &IpcCase, reply_line: &str) -> Vec<String> {
        let reply: Value = match serde_json::from_str(reply_line) {
            Ok(v) => v,
            Err(e) => return vec![format!("reply is not JSON: {e}")],
        };
        let mut errors = self.check_reply(&reply);
        let error = &reply["Error"];
        let actual = error.get("Code").and_then(Value::as_str).unwrap_or("ok");
        if actual != c.expect {
            errors.push(format!(
                "expected {}, got {actual}: {}",
                c.expect,
                &reply_line[..reply_line.len().min(300)]
            ));
        }
        if let Some(text) = &c.message_contains
            && !error
                .get("Message")
                .and_then(Value::as_str)
                .is_some_and(|m| m.contains(text.as_str()))
        {
            errors.push(format!("error message does not contain '{text}'"));
        }
        errors
    }

    pub fn mcp_cases(&self, host: &str) -> Vec<McpCase> {
        let cases = self.schemas.load("mcp/cases.json");
        cases["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .filter(|c| c["host"] == host)
            .map(|c| McpCase {
                name: c["name"].as_str().unwrap_or_default().into(),
                host: host.into(),
                line: c
                    .get("raw")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| c["request"].to_string()),
                expect: c["expect"].clone(),
            })
            .collect()
    }

    /// `reply` is the server's output line for the case, or `None` when it wrote nothing.
    pub fn check_mcp(&self, c: &McpCase, reply: Option<&str>) -> Vec<String> {
        let x = &c.expect;
        if x.get("noReply").is_some() {
            return reply
                .map(|r| vec![format!("expected no reply, got {r}")])
                .unwrap_or_default();
        }
        let Some(reply) = reply else {
            return vec!["expected a reply, got none".into()];
        };
        let r: Value = match serde_json::from_str(reply) {
            Ok(v) => v,
            Err(e) => return vec![format!("reply is not JSON: {e}")],
        };
        let mut errors = Vec::new();
        if r["jsonrpc"] != "2.0" {
            errors.push("jsonrpc is not 2.0".into());
        }
        let request: Option<Value> = serde_json::from_str(&c.line).ok();
        if let Some(id) = request.as_ref().and_then(|q| q.get("id"))
            && x.get("id").is_none()
            && &r["id"] != id
        {
            errors.push(format!("id {} does not echo {id}", r["id"]));
        }
        if let Some(code) = x.get("error") {
            if r.get("error").and_then(|e| e.get("code")) != Some(code) {
                errors.push(format!("expected error {code}, got {reply}"));
            }
            if let Some(expected_id) = x.get("id")
                && &r["id"] != expected_id
            {
                errors.push(format!("unexpected id {}", r["id"]));
            }
            return errors;
        }
        let Some(result) = r.get("result") else {
            return vec![format!("expected a result, got {reply}")];
        };
        if let Some(file) = x.get("resultFile").and_then(Value::as_str)
            && result != &self.schemas.load(&format!("mcp/{file}"))
        {
            errors.push(format!("result differs from mcp/{file}"));
        }
        if let Some(expected) = x.get("result").and_then(Value::as_object) {
            for (dotted, value) in expected {
                let mut node = Some(result);
                for part in dotted.split('.') {
                    node = node.and_then(|n| n.get(part));
                }
                let ok = match (node, value) {
                    (Some(n), Value::Object(_)) => n.is_object(),
                    (Some(n), v) => n == v,
                    (None, _) => false,
                };
                if !ok {
                    errors.push(format!(
                        "result.{dotted} is {}, expected {value}",
                        node.map(|n| n.to_string())
                            .unwrap_or_else(|| "missing".into())
                    ));
                }
            }
        }
        if let Some(is_error) = x.get("isError") {
            if &result["isError"] != is_error {
                errors.push(format!("isError is not {is_error}: {reply}"));
            }
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            if let Some(prefix) = x.get("textStartsWith").and_then(Value::as_str)
                && !text.starts_with(prefix)
            {
                errors.push(format!("text does not start with '{prefix}': {text}"));
            }
            if let Some(op) = x.get("textIsDataOf").and_then(Value::as_str) {
                match serde_json::from_str::<Value>(text) {
                    Ok(data) => errors.extend(self.check_data(op, &data)),
                    Err(e) => errors.push(format!("text is not JSON: {e}")),
                }
            }
        }
        errors
    }
}
