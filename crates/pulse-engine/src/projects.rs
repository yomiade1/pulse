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
    read_command_line: impl FnMut(&ProcessRow) -> Option<String>,
) -> ProjectInventory {
    read_with(
        roots,
        processes,
        &Options {
            arguments: inspect_arguments,
            working_directories: false,
        },
        read_command_line,
        |_| None,
        &[],
    )
}

/// What project matching may read (both opt-in, in the command-line permission tier).
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub arguments: bool,
    pub working_directories: bool,
}

/// How many working directories one pass may read.
pub const MAX_WORKING_DIRECTORIES: usize = 512;

/// Reads processes into projects. In order, a process belongs to the deepest configured root that contains:
/// 1. its current working directory (opt-in; read from the process),
/// 2. its executable,
/// 3. an absolute path in a developer tool's command line (opt-in),
/// 4. otherwise, the project of its verified parent (`links`, creation-time checked), so a dev server started
///    from a terminal in the project folder belongs to it.
pub fn read_with(
    roots: &[String],
    processes: &[ProcessRow],
    options: &Options,
    mut read_command_line: impl FnMut(&ProcessRow) -> Option<String>,
    mut read_working_directory: impl FnMut(&ProcessRow) -> Option<String>,
    links: &[crate::tree::TreeLink],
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
    let deepest = |path: &str| {
        by_depth
            .iter()
            .copied()
            .find(|&i| under(path, &normalized[i]))
    };
    let mut found: Vec<Option<(usize, &'static str)>> = vec![None; processes.len()];
    let mut inspected = 0;
    let mut directories = 0;
    for (n, p) in processes.iter().enumerate() {
        if normalized.is_empty() {
            break;
        }
        if options.working_directories && directories < MAX_WORKING_DIRECTORIES && p.pid > 4 {
            directories += 1;
            if let Some(i) = read_working_directory(p).and_then(|d| {
                deepest(&d).or_else(|| {
                    by_depth
                        .iter()
                        .copied()
                        .find(|&i| eq_ignore_case(&d, &normalized[i]))
                })
            }) {
                found[n] = Some((i, "Working folder under configured root (opt-in)"));
                continue;
            }
        }
        if let Some(i) = p.path.as_deref().and_then(deepest) {
            found[n] = Some((i, "Executable path under configured root"));
            continue;
        }
        if options.arguments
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
                if let Some(i) = by_depth
                    .iter()
                    .copied()
                    .find(|&i| paths.iter().any(|path| under(path, &normalized[i])))
                {
                    found[n] = Some((
                        i,
                        "Absolute developer command-line argument under configured root (opt-in)",
                    ));
                }
            }
        }
    }
    // Inherit from verified parents, repeatedly so grandchildren follow (bounded by the tree depth).
    if !links.is_empty() {
        let index: std::collections::HashMap<(i32, i64), usize> = processes
            .iter()
            .enumerate()
            .map(|(n, p)| ((p.pid, p.created), n))
            .collect();
        let parent_of: Vec<Option<usize>> = processes
            .iter()
            .map(|p| {
                links
                    .iter()
                    .find(|l| l.pid == p.pid && l.created == p.created.to_string())
                    .and_then(|l| {
                        let created: i64 = l.parent_created.as_deref()?.parse().ok()?;
                        index.get(&(l.parent_pid?, created)).copied()
                    })
            })
            .collect();
        for _ in 0..16 {
            let mut changed = false;
            for n in 0..processes.len() {
                if found[n].is_none()
                    && let Some(parent) = parent_of[n]
                    && let Some((i, _)) = found[parent]
                {
                    found[n] = Some((i, "Started by a process in this project"));
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    let mut members: Vec<Vec<ProjectProcess>> = vec![Vec::new(); normalized.len()];
    let mut unassociated = 0;
    for (p, f) in processes.iter().zip(found) {
        match f {
            None => unassociated += 1,
            Some((i, evidence)) => members[i].push(ProjectProcess {
                pid: p.pid,
                created: p.created,
                name: p.name.clone(),
                cpu: p.cpu,
                private_bytes: p.private_bytes,
                evidence: evidence.into(),
            }),
        }
    }
    let mut sources = vec!["Executable paths"];
    if options.working_directories {
        sources.insert(0, "working folders (up to 512 processes)");
    }
    if options.arguments {
        sources.push("up to 256 developer-process command lines");
    }
    if !links.is_empty() {
        sources.push("parent processes");
    }
    let mut first = sources.join(", ");
    if let Some(c) = first.get(0..1) {
        first = c.to_uppercase() + &first[1..];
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
            "{first}{}. Nested roots use the deepest matching root; project files are not crawled.",
            if sources.len() == 1 { " only" } else { "" }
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

    #[test]
    fn working_folder_comes_first_and_children_inherit() {
        let mut shell = samples::process(10, Some(r"C:\Program Files\PowerShell\7\pwsh.exe"));
        shell.created = 100;
        let mut node = samples::process(20, Some(r"C:\Program Files\nodejs\node.exe"));
        node.created = 200;
        let mut esbuild = samples::process(30, Some(r"C:\tools\esbuild.exe"));
        esbuild.created = 300;
        let mut unrelated = samples::process(40, Some(r"C:\tools\other.exe"));
        unrelated.created = 50;
        let procs = vec![shell, node, esbuild, unrelated];
        let parents = std::collections::HashMap::from([(20, 10), (30, 20), (40, 10)]);
        let links = crate::tree::links(&procs, &parents);
        let mut reads = 0;
        let inv = read_with(
            &[r"C:\code\web".to_owned()],
            &procs,
            &Options {
                arguments: false,
                working_directories: true,
            },
            |_| panic!("command lines not read"),
            |p| {
                reads += 1;
                (p.pid == 10).then(|| r"C:\code\web\src".to_owned())
            },
            &links,
        );
        assert_eq!(reads, 4);
        let members = &inv.projects[0].processes;
        let evidence = |pid| {
            members
                .iter()
                .find(|m| m.pid == pid)
                .map(|m| m.evidence.clone())
        };
        assert_eq!(
            evidence(10).unwrap(),
            "Working folder under configured root (opt-in)"
        );
        assert_eq!(
            evidence(20).unwrap(),
            "Started by a process in this project"
        );
        assert_eq!(
            evidence(30).unwrap(),
            "Started by a process in this project",
            "grandchildren follow"
        );
        assert_eq!(
            evidence(40),
            None,
            "a 'child' older than its parent is a reused PID"
        );
        assert_eq!(inv.unassociated, 1);
        assert!(inv.coverage.starts_with("Working folders"));
    }

    #[test]
    fn working_folders_are_not_read_unless_opted_in() {
        let procs = vec![samples::process(10, Some(r"C:\x\a.exe"))];
        let inv = read_with(
            &[r"C:\code".to_owned()],
            &procs,
            &Options::default(),
            |_| panic!("no command lines"),
            |_| panic!("no working folders"),
            &[],
        );
        assert_eq!(inv.unassociated, 1);
        assert!(inv.coverage.starts_with("Executable paths only"));
    }
}
