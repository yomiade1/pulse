//! Redaction of obvious secrets in command lines (S3). Applied by default to every command line the engine
//! hands to integrations; the desktop can turn it off in Settings. It is a safety net for common patterns,
//! not a guarantee: anything that does not look like a secret is passed through.

use regex::Regex;
use std::sync::OnceLock;

pub const MARK: &str = "[redacted]";

struct Rules {
    flag_with_value: Regex,
    assignment: Regex,
    url_credentials: Regex,
    bearer: Regex,
    known_tokens: Regex,
}

fn rules() -> &'static Rules {
    static RULES: OnceLock<Rules> = OnceLock::new();
    RULES.get_or_init(|| {
        const SECRET: &str = r"(?:pass(?:word|wd)?|pwd|secret|token|api[-_]?key|access[-_]?key|private[-_]?key|client[-_]?secret|auth(?:orization)?|credentials?|session[-_]?key|connection[-_]?string|sas)";
        Rules {
            // --password=x, --api-key x, /token:x, -p:x style options whose name contains a secret word.
            flag_with_value: Regex::new(&format!(r#"(?i)((?:^|\s)(?:--?|/)[A-Za-z0-9_.-]*{SECRET}[A-Za-z0-9_.-]*)(=|:|\s+)("[^"]*"|'[^']*'|[^\s"']+)"#)).expect("flag rule"),
            // NAME=value environment-style assignments, for example GITHUB_TOKEN=... or DB_PASSWORD=...
            assignment: Regex::new(&format!(r#"(?i)((?:^|[\s;"'])[A-Za-z0-9_.-]*{SECRET}[A-Za-z0-9_.-]*)=("[^"]*"|'[^']*'|[^\s"';]+)"#)).expect("assignment rule"),
            // scheme://user:password@host
            url_credentials: Regex::new(r"(?i)([a-z][a-z0-9+.-]*://[^/\s:@]+:)([^@\s/]+)(@)").expect("url rule"),
            bearer: Regex::new(r"(?i)\b(bearer|basic)\s+([A-Za-z0-9._~+/=-]{8,})").expect("bearer rule"),
            // Well-known token shapes.
            known_tokens: Regex::new(r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|glpat-[A-Za-z0-9_-]{20,}|xox[abposr]-[A-Za-z0-9-]{10,}|sk-[A-Za-z0-9_-]{20,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{35}|eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,})").expect("token rule"),
        }
    })
}

/// Returns the redacted text and the number of values replaced.
pub fn command_line(text: &str) -> (String, usize) {
    let r = rules();
    let mut count = 0usize;
    let mut out = r
        .flag_with_value
        .replace_all(text, |c: &regex::Captures<'_>| {
            count += 1;
            format!("{}{}{MARK}", &c[1], &c[2])
        })
        .into_owned();
    out = r
        .assignment
        .replace_all(&out, |c: &regex::Captures<'_>| {
            if &c[2] == MARK {
                return c[0].to_owned();
            }
            count += 1;
            format!("{}={MARK}", &c[1])
        })
        .into_owned();
    out = r
        .url_credentials
        .replace_all(&out, |c: &regex::Captures<'_>| {
            count += 1;
            format!("{}{MARK}{}", &c[1], &c[3])
        })
        .into_owned();
    out = r
        .bearer
        .replace_all(&out, |c: &regex::Captures<'_>| {
            if &c[2] == MARK {
                return c[0].to_owned();
            }
            count += 1;
            format!("{} {MARK}", &c[1])
        })
        .into_owned();
    out = r
        .known_tokens
        .replace_all(&out, |_: &regex::Captures<'_>| {
            count += 1;
            MARK.to_owned()
        })
        .into_owned();
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(text: &str) -> String {
        command_line(text).0
    }

    #[test]
    fn flags_with_secret_names() {
        assert_eq!(
            r("app --password=hunter2 --port 80"),
            "app --password=[redacted] --port 80"
        );
        assert_eq!(r("app --api-key abc123 -v"), "app --api-key [redacted] -v");
        assert_eq!(r(r#"app --token "a b c""#), "app --token [redacted]");
        assert_eq!(
            r("tool.exe /ClientSecret:xyz"),
            "tool.exe /ClientSecret:[redacted]"
        );
    }

    #[test]
    fn assignments_urls_and_tokens() {
        assert_eq!(
            r("env GITHUB_TOKEN=abc node x.js"),
            "env GITHUB_TOKEN=[redacted] node x.js"
        );
        assert_eq!(
            r("psql postgres://bob:s3cret@db:5432/app"),
            "psql postgres://bob:[redacted]@db:5432/app"
        );
        assert_eq!(
            r("curl -H Authorization: Bearer abcdefghijkl"),
            "curl -H Authorization: Bearer [redacted]"
        );
        assert_eq!(
            r("git push https://x ghp_abcdefghijklmnopqrstuvwxyz0123"),
            "git push https://x [redacted]"
        );
        assert_eq!(r("aws AKIAABCDEFGHIJKLMNOP"), "aws [redacted]");
    }

    #[test]
    fn ordinary_arguments_are_untouched() {
        let plain =
            r#""C:\Program Files\nodejs\node.exe" server.js --port 3000 --tokenizer=fast-no"#;
        // "tokenizer" contains "token": flag names are matched by substring on purpose (fail toward redaction).
        assert_eq!(
            r(r#"node server.js --port 3000 C:\code\app"#),
            r#"node server.js --port 3000 C:\code\app"#
        );
        assert_eq!(command_line(plain).1, 1);
    }

    #[test]
    fn counts_replacements() {
        assert_eq!(command_line("a --password=x --secret y").1, 2);
        assert_eq!(command_line("nothing here").1, 0);
    }
}
