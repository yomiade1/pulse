//! Updates from GitHub Releases through the Tauri updater. The installers and `latest.json` are attached to each
//! release by `.github/workflows/release.yml`; the updater verifies every download against the public key in
//! `tauri.conf.json` (`plugins.updater.pubkey`) before running it.
//!
//! - **Stable** reads `releases/latest/download/latest.json`: GitHub's "latest" release is the newest published
//!   release that is not marked as a pre-release.
//! - **Beta** asks the GitHub API for recent releases and uses the newest published one, pre-releases included.
//!
//! Checks run once a day while updates are on (and on request); installing always needs a click. Policy can turn
//! updates off or pin the channel. A build without a public key reports that updates are not configured.

use serde::Serialize;

pub const REPOSITORY: &str = "yomiade1/pulse";
pub const CHECK_EVERY_SECONDS: i64 = 24 * 3600;

pub fn stable_endpoint() -> String {
    format!("https://github.com/{REPOSITORY}/releases/latest/download/latest.json")
}

pub fn releases_api() -> String {
    format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=20")
}

/// What the page shows about updates.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    /// `off`, `unconfigured`, `idle`, `checking`, `current`, `available`, `installing`, `error`.
    pub state: String,
    pub channel: String,
    pub current_version: String,
    pub available_version: Option<String>,
    pub notes: Option<String>,
    /// Unix milliseconds of the last completed check.
    pub checked_at: Option<i64>,
    pub message: Option<String>,
    /// Policy turned updates off or pinned the channel.
    pub managed: bool,
}

/// A parsed version: numeric core plus optional pre-release identifiers (`1.0.0-rc.1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let t = text.trim().trim_start_matches('v');
        let t = t.split('+').next()?;
        let (core, pre) = match t.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_owned).collect()),
            None => (t, Vec::new()),
        };
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        let v = [parts.next()??, parts.next()??, parts.next()??];
        if parts.next().is_some() {
            return None;
        }
        Some(Version { core: v, pre })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    /// Semantic-version precedence: a release is newer than its pre-releases; numeric identifiers compare
    /// numerically and sort before text ones.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        match self.core.cmp(&other.core) {
            Equal => {}
            o => return o,
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => return Equal,
            (true, false) => return Greater,
            (false, true) => return Less,
            _ => {}
        }
        for (a, b) in self.pre.iter().zip(&other.pre) {
            let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                (Ok(x), Ok(y)) => x.cmp(&y),
                (Ok(_), Err(_)) => Less,
                (Err(_), Ok(_)) => Greater,
                _ => a.cmp(b),
            };
            if o != Equal {
                return o;
            }
        }
        self.pre.len().cmp(&other.pre.len())
    }
}

/// From the GitHub releases list, the `latest.json` of the newest published release (pre-releases included).
pub fn beta_endpoint(releases: &serde_json::Value) -> Option<String> {
    releases
        .as_array()?
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(true))
        .filter_map(|r| {
            let version = Version::parse(r["tag_name"].as_str()?)?;
            let url = r["assets"]
                .as_array()?
                .iter()
                .find(|a| a["name"] == "latest.json")?["browser_download_url"]
                .as_str()?
                .to_owned();
            url.starts_with("https://github.com/")
                .then_some((version, url))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, url)| url)
}

/// Whether a scheduled check is due.
pub fn due(last: Option<i64>, now: i64) -> bool {
    last.is_none_or(|l| now - l >= CHECK_EVERY_SECONDS * 1000 || now < l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn version_precedence() {
        let v = |t| Version::parse(t).unwrap();
        assert!(v("1.0.0") > v("1.0.0-rc.2"));
        assert!(v("1.0.0-rc.10") > v("1.0.0-rc.2"));
        assert!(v("v1.0.1-beta.1") > v("1.0.0"));
        assert!(v("1.0.0-rc.1") > v("0.2.1"));
        assert!(v("1.0.0-alpha") < v("1.0.0-alpha.1"));
        assert!(v("1.0.0-1") < v("1.0.0-alpha"));
        assert_eq!(v("1.2.3+build"), v("1.2.3"));
        assert!(Version::parse("1.2").is_none() && Version::parse("x").is_none());
        assert!(Version::parse(pulse_engine::VERSION).is_some());
    }

    #[test]
    fn beta_uses_the_newest_published_release_with_a_manifest() {
        let asset = |tag: &str| json!([{"name":"latest.json","browser_download_url":format!("https://github.com/yomiade1/pulse/releases/download/{tag}/latest.json")}]);
        let list = json!([
            {"tag_name":"v1.1.0-rc.1","draft":true,"assets":asset("v1.1.0-rc.1")},
            {"tag_name":"v1.0.0","draft":false,"assets":asset("v1.0.0")},
            {"tag_name":"v1.0.1-beta.2","draft":false,"assets":asset("v1.0.1-beta.2")},
            {"tag_name":"v1.0.2","draft":false,"assets":[]},
            {"tag_name":"v9.0.0","draft":false,"assets":[{"name":"latest.json","browser_download_url":"https://evil.example/latest.json"}]},
            {"tag_name":"not-a-version","draft":false,"assets":asset("x")}
        ]);
        assert_eq!(
            beta_endpoint(&list).as_deref(),
            Some("https://github.com/yomiade1/pulse/releases/download/v1.0.1-beta.2/latest.json")
        );
        assert_eq!(beta_endpoint(&json!([])), None);
        assert_eq!(beta_endpoint(&json!({"message":"rate limited"})), None);
    }

    #[test]
    fn checks_are_daily() {
        let day = CHECK_EVERY_SECONDS * 1000;
        assert!(due(None, 5));
        assert!(!due(Some(1000), 1000 + day - 1));
        assert!(due(Some(1000), 1000 + day));
        assert!(
            due(Some(1000 + day), 1000),
            "a clock moved backwards checks again"
        );
        assert!(stable_endpoint().ends_with("/releases/latest/download/latest.json"));
    }
}
