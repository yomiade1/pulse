//! Associates processes with explicitly configured project roots by executable path and, when the user opts
//! in, by absolute paths in developer-tool command lines. Project files are never crawled.

use crate::model::{ProcessRow, ProjectInventory, ProjectProcess, ProjectRow};
use crate::time::Timestamp;

const DEVELOPER_TOOLS: [&str; 9] = [
    "node", "python", "python3", "dotnet", "java", "ruby", "php", "bun", "deno",
];
const MAX_COMMAND_LINES: usize = 256;

/// Splits a command line with the rules of `CommandLineToArgvW` (backslashes before quotes, doubled quotes).
pub fn split_arguments(command: &str) -> Vec<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut args = Vec::new();
    let mut i = 0;
    // The program name: quoted or up to whitespace; backslashes are literal.
    while i < chars.len() && chars[i].is_whitespace() && chars[i] != '\n' {
        i += 1;
    }
    if i >= chars.len() {
        return args;
    }
    let mut program = String::new();
    if chars[i] == '"' {
        i += 1;
        while i < chars.len() && chars[i] != '"' {
            program.push(chars[i]);
            i += 1;
        }
        i += 1;
    } else {
        while i < chars.len() && chars[i] != ' ' && chars[i] != '\t' {
            program.push(chars[i]);
            i += 1;
        }
    }
    args.push(program);
    loop {
        while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let mut arg = String::new();
        let mut quoted = false;
        while i < chars.len() {
            let c = chars[i];
            if !quoted && (c == ' ' || c == '\t') {
                break;
            }
            if c == '\\' {
                let mut n = 0;
                while i < chars.len() && chars[i] == '\\' {
                    n += 1;
                    i += 1;
                }
                if i < chars.len() && chars[i] == '"' {
                    arg.extend(std::iter::repeat_n('\\', n / 2));
                    if n % 2 == 1 {
                        arg.push('"');
                        i += 1;
                    }
                } else {
                    arg.extend(std::iter::repeat_n('\\', n));
                }
                continue;
            }
            if c == '"' {
                if quoted && i + 1 < chars.len() && chars[i + 1] == '"' {
                    arg.push('"');
                    i += 2;
                    continue;
                }
                quoted = !quoted;
                i += 1;
                continue;
            }
            arg.push(c);
            i += 1;
        }
        args.push(arg);
    }
    args
}

/// True for a fully qualified Windows path: `C:\...` or `\\server\share...`.
pub fn fully_qualified(path: &str) -> bool {
    let b = path.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || ((path.starts_with(r"\\") || path.starts_with("//")) && path.len() > 2)
}

/// Normalises a fully qualified path: forward slashes to backslashes, `.` and `..` segments resolved,
/// duplicate separators removed. Trailing separators are kept off except for a drive root.
pub fn full_path(path: &str) -> Option<String> {
    if !fully_qualified(path) {
        return None;
    }
    let p = path.replace('/', "\\");
    let (prefix, rest) = if let Some(unc) = p.strip_prefix(r"\\") {
        let parts: Vec<&str> = unc.splitn(3, '\\').collect();
        if parts.len() < 2 || parts[0].is_empty() || parts[1].is_empty() {
            return None;
        }
        (
            format!(r"\\{}\{}", parts[0], parts[1]),
            parts.get(2).copied().unwrap_or("").to_owned(),
        )
    } else {
        (p[..2].to_owned(), p[3..].to_owned())
    };
    let mut segments: Vec<&str> = Vec::new();
    for s in rest.split('\\') {
        match s {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    let joined = segments.join("\\");
    Some(if joined.is_empty() {
        format!("{prefix}\\")
    } else {
        format!("{prefix}\\{joined}")
    })
}

fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

fn under(path: &str, root: &str) -> bool {
    let Some(full) = full_path(path) else {
        return false;
    };
    if eq_ignore_case(&full, root) {
        return true;
    }
    let prefix = format!("{}\\", root.trim_end_matches('\\'));
    full.len() >= prefix.len()
        && full.is_char_boundary(prefix.len())
        && eq_ignore_case(&full[..prefix.len()], &prefix)
}

/// Associates processes with roots. `read_command_line` is called only when `inspect_arguments` is on, for at
/// most 256 developer-tool processes per pass; it returns `None` when the line is unavailable.
pub fn read(
    roots: &[String],
    processes: &[ProcessRow],
    inspect_arguments: bool,
    mut read_command_line: impl FnMut(&ProcessRow) -> Option<String>,
) -> ProjectInventory {
    let mut normalized: Vec<String> = Vec::new();
    for r in roots {
        if let Some(full) = full_path(r)
            && !normalized.iter().any(|n| eq_ignore_case(n, &full))
        {
            normalized.push(full);
        }
    }
    // Deepest root wins for nested roots; ties keep configuration order.
    let mut by_depth: Vec<usize> = (0..normalized.len()).collect();
    by_depth.sort_by_key(|&i| std::cmp::Reverse(normalized[i].chars().count()));
    let mut members: Vec<Vec<ProjectProcess>> = vec![Vec::new(); normalized.len()];
    let mut unassociated = 0;
    let mut inspected = 0;
    for p in processes {
        let mut root = p.path.as_deref().and_then(|path| {
            by_depth
                .iter()
                .copied()
                .find(|&i| under(path, &normalized[i]))
        });
        let mut evidence = "Executable path under configured root";
        if root.is_none()
            && inspect_arguments
            && inspected < MAX_COMMAND_LINES
            && DEVELOPER_TOOLS.iter().any(|t| eq_ignore_case(t, &p.name))
        {
            inspected += 1;
            if let Some(command) = read_command_line(p) {
                let paths: Vec<String> = split_arguments(&command)
                    .into_iter()
                    .map(|a| {
                        if a.starts_with("--") && a.contains('=') {
                            a[a.find('=').unwrap_or(0) + 1..].to_owned()
                        } else {
                            a
                        }
                    })
                    .filter(|a| fully_qualified(a))
                    .collect();
                root = by_depth
                    .iter()
                    .copied()
                    .find(|&i| paths.iter().any(|path| under(path, &normalized[i])));
                evidence =
                    "Absolute developer command-line argument under configured root (opt-in)";
            }
        }
        match root {
            None => unassociated += 1,
            Some(i) => members[i].push(ProjectProcess {
                pid: p.pid,
                created: p.created,
                name: p.name.clone(),
                cpu: p.cpu,
                private_bytes: p.private_bytes,
                evidence: evidence.into(),
            }),
        }
    }
    ProjectInventory {
        at: Timestamp::now(),
        projects: normalized
            .into_iter()
            .zip(members)
            .map(|(root, processes)| ProjectRow { root, processes })
            .collect(),
        unassociated,
        coverage: format!(
            "Executable paths{}; relative arguments/CWD/ancestry remain unresolved. Nested roots use the deepest matching root; project files are not crawled.",
            if inspect_arguments {
                " and up to 256 developer-process command lines"
            } else {
                " only"
            }
        ),
    }
}

/// True for the developer tools whose command lines may be inspected.
pub fn developer_tool(name: &str) -> bool {
    DEVELOPER_TOOLS.iter().any(|t| eq_ignore_case(t, name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    #[test]
    fn splits_like_command_line_to_argv() {
        assert_eq!(
            split_arguments(r#""C:\Program Files\node.exe" "C:\a b\x.js" --x=1"#),
            vec![r"C:\Program Files\node.exe", r"C:\a b\x.js", "--x=1"]
        );
        assert_eq!(
            split_arguments(r#"p a\\\"b "c""d" e\\"#),
            vec!["p", r#"a\"b"#, r#"c"d"#, r"e\\"]
        );
        assert_eq!(
            split_arguments(r#"C:\x\p.exe "a\\" b"#),
            vec![r"C:\x\p.exe", r"a\", "b"]
        );
        assert!(split_arguments("   ").is_empty());
    }

    #[test]
    fn normalises_paths() {
        assert_eq!(
            full_path(r"C:\code\.\app\..\web").as_deref(),
            Some(r"C:\code\web")
        );
        assert_eq!(full_path("C:/code//x/").as_deref(), Some(r"C:\code\x"));
        assert_eq!(full_path(r"C:\").as_deref(), Some(r"C:\"));
        assert_eq!(
            full_path(r"\\srv\share\a").as_deref(),
            Some(r"\\srv\share\a")
        );
        assert_eq!(full_path(r"code\x"), None);
    }

    #[test]
    fn associates_by_executable_path_with_the_deepest_root() {
        let roots = vec![
            r"C:\code".to_owned(),
            r"c:\code\web".to_owned(),
            "relative".to_owned(),
            r"C:\CODE".to_owned(),
        ];
        let procs = vec![
            samples::process(1, Some(r"C:\code\web\node_modules\x.exe")),
            samples::process(2, Some(r"C:\code\tool.exe")),
            samples::process(3, Some(r"C:\codex\x.exe")),
            samples::process(4, None),
        ];
        let inv = read(&roots, &procs, false, |_| panic!("arguments not inspected"));
        assert_eq!(
            inv.projects.len(),
            2,
            "relative and duplicate roots dropped"
        );
        assert_eq!(inv.projects[0].root, r"C:\code");
        assert_eq!(
            inv.projects[0]
                .processes
                .iter()
                .map(|p| p.pid)
                .collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(
            inv.projects[1]
                .processes
                .iter()
                .map(|p| p.pid)
                .collect::<Vec<_>>(),
            vec![1]
        );
        assert_eq!(inv.unassociated, 2, "sibling prefix is not under the root");
        assert!(inv.coverage.starts_with("Executable paths only"));
    }

    #[test]
    fn associates_developer_tools_by_argument_when_opted_in() {
        let mut node = samples::process(7, Some(r"C:\Program Files\nodejs\node.exe"));
        node.name = "node".into();
        let inv = read(&[r"C:\code".to_owned()], &[node], true, |_| {
            Some(
                r#""C:\Program Files\nodejs\node.exe" --config=C:\code\cfg.js server.js"#
                    .to_owned(),
            )
        });
        assert_eq!(inv.projects[0].processes.len(), 1);
        assert!(inv.projects[0].processes[0].evidence.contains("opt-in"));
    }
}
