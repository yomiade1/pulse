//! Generates the parts of `tests/contracts` that mirror the Rust operation table (`pulse_ipc::spec`): the
//! metadata of each `operations/<name>.json` and the whole of `mcp/tools-list.json`. The `data` schema of an
//! operation fixture is written by hand and carried over unchanged.

use pulse_ipc::{mcp, spec};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A generated fixture file: where it goes and its exact contents.
pub struct Generated {
    pub path: PathBuf,
    pub contents: String,
}

/// Two-space indented JSON with a final newline, the format of every checked-in fixture.
pub fn format(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).expect("JSON values serialize");
    text.push('\n');
    text
}

/// Every generated file under `root` (`tests/contracts`), reading the hand-written `data` schemas from it.
pub fn generate(root: &Path) -> Result<Vec<Generated>, String> {
    let mut files = Vec::new();
    for o in spec::operations() {
        let path = root.join("operations").join(format!("{}.json", o.name));
        let data = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Value>(&text)
                .map_err(|e| format!("{}: {e}", path.display()))?
                .get("data")
                .cloned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let mut fixture = spec::fixture_metadata(o);
        fixture
            .as_object_mut()
            .expect("metadata is an object")
            .insert(
                "data".into(),
                data.unwrap_or_else(|| json!({ "$comment": "TODO: describe the Data shape" })),
            );
        files.push(Generated {
            path,
            contents: format(&fixture),
        });
    }
    files.push(Generated {
        path: root.join("mcp").join("tools-list.json"),
        contents: format(&mcp::tools_list()),
    });
    Ok(files)
}

/// Files whose contents differ from what [`generate`] produces (missing files included). Line endings are
/// compared as LF, so a Windows checkout with CRLF endings is not reported as drift.
pub fn drift(root: &Path) -> Result<Vec<PathBuf>, String> {
    Ok(generate(root)?
        .into_iter()
        .filter(|g| {
            std::fs::read_to_string(&g.path)
                .map(|text| text.replace("\r\n", "\n"))
                .ok()
                .as_deref()
                != Some(g.contents.as_str())
        })
        .map(|g| g.path)
        .collect())
}
