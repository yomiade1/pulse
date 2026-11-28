//! State that belongs to the desktop app rather than the engine: window placement per monitor and whether the
//! close-to-tray explanation was shown (U8). Kept in `desktop.json` next to `settings.json` so the shared
//! settings file stays in the 0.2.1 format. A damaged file is ignored (the defaults are harmless).

use crate::placement::Placement;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct DesktopState {
    pub close_hint_shown: bool,
    pub last_monitor: Option<String>,
    pub placements: BTreeMap<String, Placement>,
    /// Unix milliseconds of the last completed update check.
    pub last_update_check: Option<i64>,
}

pub fn path(root: &Path) -> PathBuf {
    root.join("desktop.json")
}

pub fn load(root: &Path) -> DesktopState {
    std::fs::read(path(root))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Writes through a temporary file so a crash never leaves half a file.
pub fn save(root: &Path, state: &DesktopState) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    let tmp = root.join("desktop.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(state)?)?;
    std::fs::rename(tmp, path(root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::Rect;

    #[test]
    fn round_trip_and_damage() {
        let dir = std::env::temp_dir().join(format!("pulse-app-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir), DesktopState::default());
        let mut s = DesktopState {
            close_hint_shown: true,
            last_monitor: Some("A@1x1".into()),
            ..Default::default()
        };
        s.placements.insert(
            "A@1x1".into(),
            Placement {
                rect: Some(Rect {
                    x: 1,
                    y: 2,
                    width: 3,
                    height: 4,
                }),
                maximized: false,
            },
        );
        save(&dir, &s).unwrap();
        assert_eq!(load(&dir), s);
        std::fs::write(path(&dir), b"{not json").unwrap();
        assert_eq!(load(&dir), DesktopState::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
