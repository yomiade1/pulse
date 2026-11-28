//! Opt-in local Codex/Claude session metadata. Only the id and working folder are read from the start of
//! each log; activity state stays unknown. Results are cached by path, size and modification time, so an
//! unchanged log is never read again (B17).

use crate::model::{AgentInventory, AgentSession};
use crate::text;
use crate::time::Timestamp;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const MAX_DIRECTORIES: usize = 2000;
const MAX_FILES: usize = 10_000;
const MAX_DEPTH: usize = 4;
const EXAMINED: usize = 32;
const PREFIX_BYTES: u64 = 128 * 1024;
const PREFIX_LINES: usize = 64;

pub const STATE: &str = "unknown (log metadata does not prove active work)";

fn string_field<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(|v| v.as_str())
}

/// Parses one log line. `None` unless it is a supported metadata record with a non-empty id.
pub fn metadata(
    provider: &str,
    line: &str,
    source: &str,
    modified: Timestamp,
) -> Option<AgentSession> {
    if line.trim().is_empty() {
        return None;
    }
    let root: serde_json::Value = serde_json::from_str(line).ok()?;
    if !root.is_object() {
        return None;
    }
    let (id, cwd, schema) = match provider {
        "Codex" => {
            if string_field(&root, "type") != Some("session_meta") {
                return None;
            }
            let payload = root.get("payload").filter(|p| p.is_object())?;
            (
                string_field(payload, "id"),
                string_field(payload, "cwd"),
                "Codex session_meta payload; metadata only",
            )
        }
        "Claude" => (
            string_field(&root, "sessionId"),
            string_field(&root, "cwd"),
            "Claude JSONL sessionId/cwd metadata only",
        ),
        _ => return None,
    };
    let id = id.filter(|i| !i.is_empty())?;
    Some(AgentSession {
        provider: provider.into(),
        id: text::field(id),
        project: cwd.map(text::path),
        source: text::path(source),
        modified,
        state: STATE.into(),
        schema: schema.into(),
    })
}

#[derive(Clone)]
struct Cached {
    length: u64,
    modified: SystemTime,
    session: Option<AgentSession>,
}

/// Scans session logs, reusing the parse of any file whose size and modification time are unchanged.
#[derive(Default)]
pub struct AgentScanner {
    cache: HashMap<PathBuf, Cached>,
    /// Number of file reads performed (for tests and diagnostics).
    pub reads: u64,
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn read_prefix(path: &Path) -> std::io::Result<String> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(PREFIX_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl AgentScanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads the default locations under the user's profile.
    pub fn read(&mut self) -> AgentInventory {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_default();
        self.read_from(&home)
    }

    pub fn read_from(&mut self, home: &Path) -> AgentInventory {
        let mut rows = Vec::new();
        let mut issues = Vec::new();
        let mut seen_files = HashSet::new();
        for (provider, root) in [
            ("Codex", home.join(".codex").join("sessions")),
            ("Claude", home.join(".claude").join("projects")),
        ] {
            if !root.is_dir() {
                continue;
            }
            let mut files: Vec<(PathBuf, std::fs::Metadata)> = Vec::new();
            let mut queue = VecDeque::from([(root.clone(), 0usize)]);
            let mut visited = 0usize;
            while let Some((dir, depth)) = queue.pop_front() {
                if visited >= MAX_DIRECTORIES || files.len() >= MAX_FILES {
                    queue.push_front((dir, depth));
                    break;
                }
                visited += 1;
                let entries = match std::fs::read_dir(&dir) {
                    Ok(e) => e,
                    Err(e) => {
                        issues.push(format!("{provider}: {e}"));
                        continue;
                    }
                };
                let mut subdirs = Vec::new();
                for entry in entries.flatten() {
                    let Ok(meta) = entry
                        .metadata()
                        .or_else(|_| std::fs::symlink_metadata(entry.path()))
                    else {
                        continue;
                    };
                    if is_link(&meta) {
                        continue;
                    }
                    let path = entry.path();
                    if meta.is_dir() {
                        subdirs.push(path);
                    } else if meta.is_file()
                        && path
                            .extension()
                            .is_some_and(|x| x.eq_ignore_ascii_case("jsonl"))
                        && files.len() < MAX_FILES
                    {
                        files.push((path, meta));
                    }
                }
                if depth < MAX_DEPTH {
                    for sub in subdirs {
                        if queue.len() >= MAX_DIRECTORIES {
                            break;
                        }
                        queue.push_back((sub, depth + 1));
                    }
                }
            }
            if !queue.is_empty() && (visited >= MAX_DIRECTORIES || files.len() >= MAX_FILES) {
                issues.push(format!(
                    "{provider}: scan truncated by directory/file bound"
                ));
            }
            if files.len() > EXAMINED {
                issues.push(format!(
                    "{provider}: only newest {EXAMINED} of {} candidate logs examined",
                    files.len()
                ));
            }
            files.sort_by_key(|(_, m)| {
                std::cmp::Reverse(m.modified().unwrap_or(SystemTime::UNIX_EPOCH))
            });
            for (path, meta) in files.into_iter().take(EXAMINED) {
                seen_files.insert(path.clone());
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let length = meta.len();
                let cached = self
                    .cache
                    .get(&path)
                    .filter(|c| c.length == length && c.modified == modified)
                    .cloned();
                let session = match cached {
                    Some(c) => c.session,
                    None => {
                        self.reads += 1;
                        let source = path.to_string_lossy().into_owned();
                        let stamp = Timestamp::from_datetime(
                            chrono::DateTime::<chrono::Utc>::from(modified),
                        );
                        match read_prefix(&path) {
                            Ok(text) => {
                                let session = text
                                    .split('\n')
                                    .take(PREFIX_LINES)
                                    .find_map(|line| metadata(provider, line, &source, stamp));
                                self.cache.insert(
                                    path.clone(),
                                    Cached {
                                        length,
                                        modified,
                                        session: session.clone(),
                                    },
                                );
                                session
                            }
                            Err(e) => {
                                issues.push(format!("{}: {e}", text::path(&source)));
                                continue;
                            }
                        }
                    }
                };
                match session {
                    Some(s) => rows.push(s),
                    None => issues.push(format!("{}: no supported session metadata in the examined prefix; schema/coverage unknown", text::path(&path.to_string_lossy()))),
                }
            }
        }
        // Forget files that are no longer among the examined set so the cache stays bounded.
        self.cache.retain(|p, _| seen_files.contains(p));
        let mut unique = HashSet::new();
        rows.retain(|r: &AgentSession| unique.insert((r.provider.clone(), r.id.clone())));
        AgentInventory {
            at: Timestamp::now(),
            sessions: rows,
            issues,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_metadata_has_provenance_and_unknown_state() {
        let at = Timestamp::now();
        let valid = metadata(
            "Codex",
            r#"{"type":"session_meta","payload":{"id":"fixture","cwd":"C:\\demo"}}"#,
            "fixture.jsonl",
            at,
        )
        .unwrap();
        assert_eq!(valid.id, "fixture");
        assert_eq!(valid.source, "fixture.jsonl");
        assert_eq!(valid.project.as_deref(), Some(r"C:\demo"));
        assert!(valid.state.starts_with("unknown"));
    }

    #[test]
    fn malformed_or_unknown_schemas_are_rejected() {
        let at = Timestamp::now();
        for line in [
            "[]",
            "{",
            r#"{"type":42}"#,
            r#"{"type":"session_meta","payload":[]}"#,
            r#"{"type":"session_meta","payload":{"id":42}}"#,
            r#"{"type":"session_meta","payload":{"id":""}}"#,
        ] {
            assert!(metadata("Codex", line, "fixture", at).is_none(), "{line}");
        }
        assert!(metadata("Claude", r#"{"sessionId":"s1","cwd":"/x"}"#, "f", at).is_some());
        assert!(metadata("Other", r#"{"sessionId":"s1"}"#, "f", at).is_none());
    }

    #[test]
    fn untrusted_fields_are_cleaned() {
        let s = metadata(
            "Claude",
            "{\"sessionId\":\"a\\u001b[2Jb\",\"cwd\":\"C:\\\\x\\u202ey\"}",
            "f",
            Timestamp::now(),
        )
        .unwrap();
        assert_eq!(s.id, "a[2Jb");
        assert_eq!(s.project.as_deref(), Some(r"C:\xy"));
    }

    #[test]
    fn unchanged_logs_are_not_read_again() {
        let home = crate::settings::temp_root("agents");
        let dir = home.join(".claude").join("projects").join("demo");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.jsonl"),
            "{\"sessionId\":\"one\",\"cwd\":\"C:\\\\a\"}\n",
        )
        .unwrap();
        std::fs::write(dir.join("b.jsonl"), "not json\n").unwrap();
        let mut scanner = AgentScanner::new();
        let first = scanner.read_from(&home);
        assert_eq!(first.sessions.len(), 1);
        assert_eq!(first.issues.len(), 1, "unrecognised log reported");
        assert_eq!(scanner.reads, 2);
        let second = scanner.read_from(&home);
        assert_eq!(second.sessions, first.sessions);
        assert_eq!(second.issues.len(), 1);
        assert_eq!(scanner.reads, 2, "cache hit for both files");
        std::fs::write(
            dir.join("a.jsonl"),
            "{\"sessionId\":\"two\",\"cwd\":\"C:\\\\a\"}\n{}\n",
        )
        .unwrap();
        let third = scanner.read_from(&home);
        assert_eq!(scanner.reads, 3, "changed file read again");
        assert_eq!(third.sessions[0].id, "two");
        let _ = std::fs::remove_dir_all(home);
    }
}
