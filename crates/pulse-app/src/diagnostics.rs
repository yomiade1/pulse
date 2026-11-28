//! The support bundle from About & health: one zip in Downloads with what helps diagnose a problem and nothing
//! that identifies the person's work.
//!
//! Included: `about.json` (versions, OS, health, policy, sample counts), `error.log` and `error.log.1`,
//! `action-audit.jsonl` (process actions taken from the desktop), `settings.json` with project folders replaced
//! by their count, `desktop.json` without window positions.
//!
//! Left out: history, command-line access logs, process names and command lines, project folder paths.

use std::path::Path;

/// Settings with project folder paths replaced by their count.
pub fn sanitize_settings(raw: &[u8]) -> Vec<u8> {
    let raw = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw);
    let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(raw) else {
        return b"\"settings.json could not be read as JSON; not included\"".to_vec();
    };
    if let Some(o) = v.as_object_mut() {
        if let Some(roots) = o.get("ProjectRoots").cloned() {
            let n = roots.as_array().map_or(0, |a| a.len());
            o.insert(
                "ProjectRoots".into(),
                serde_json::Value::String(format!("[{n} folder(s) omitted]")),
            );
        }
        if let Some(apps) = o
            .get_mut("AlertRules")
            .and_then(|r| r.get_mut("Apps"))
            .and_then(|a| a.as_array_mut())
        {
            for a in apps.iter_mut().filter_map(|a| a.as_object_mut()) {
                a.insert("Name".into(), "[omitted]".into());
            }
        }
    }
    serde_json::to_vec_pretty(&v).unwrap_or_default()
}

/// `desktop.json` without window positions or monitor names.
pub fn sanitize_desktop(raw: &[u8]) -> Vec<u8> {
    let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    if let Some(o) = v.as_object_mut() {
        o.remove("Placements");
        o.remove("LastMonitor");
    }
    serde_json::to_vec_pretty(&v).unwrap_or_default()
}

/// The entries of the bundle, read from the data root. Missing files are skipped.
pub fn entries(root: &Path, about: &serde_json::Value) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![(
        "about.json".to_owned(),
        serde_json::to_vec_pretty(about).unwrap_or_default(),
    )];
    for name in [
        "error.log",
        "error.log.1",
        "action-audit.jsonl",
        "action-audit.jsonl.1",
    ] {
        if let Ok(b) = std::fs::read(root.join(name)) {
            out.push((name.to_owned(), b));
        }
    }
    if let Ok(b) = std::fs::read(root.join("settings.json")) {
        out.push(("settings.json".into(), sanitize_settings(&b)));
    }
    if let Ok(b) = std::fs::read(root.join("desktop.json")) {
        out.push(("desktop.json".into(), sanitize_desktop(&b)));
    }
    out
}

// ---- a small store-only zip writer (no compression; logs are capped at 2 MiB in total) ----

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A zip archive with the entries stored uncompressed. Names must be ASCII without directories.
pub fn zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = out.len() as u32;
        let n = name.as_bytes();
        let size = data.len() as u32;
        // Local file header.
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0x21u16.to_le_bytes()); // date 1980-01-01
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(n.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(n);
        out.extend_from_slice(data);
        // Central directory record.
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // made by
        central.extend_from_slice(&20u16.to_le_bytes()); // needed
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x21u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(n.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0u8; 12]); // extra, comment, disk, internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(n);
    }
    let start = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    let count = entries.len() as u16;
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

pub fn file_name(now: pulse_engine::time::Timestamp) -> String {
    format!("pulse-diagnostics-{}.zip", now.compact_stamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_reference_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn settings_lose_project_paths_and_app_names() {
        let s = sanitize_settings(
            br#"{"Integrations":true,"ProjectRoots":["C:\\work\\secret-client"],"AlertRules":{"Apps":[{"Name":"client.exe","CpuPercent":50}]}}"#,
        );
        let text = String::from_utf8(s).unwrap();
        assert!(!text.contains("secret-client") && !text.contains("client.exe"));
        assert!(text.contains("1 folder(s) omitted") && text.contains("\"Integrations\": true"));
        assert!(
            String::from_utf8(sanitize_settings(b"{nope"))
                .unwrap()
                .contains("not included")
        );
        let d =
            sanitize_desktop(br#"{"CloseHintShown":true,"LastMonitor":"DELL","Placements":{}}"#);
        let d = String::from_utf8(d).unwrap();
        assert!(d.contains("CloseHintShown") && !d.contains("DELL"));
    }

    #[test]
    fn zip_layout_is_readable() {
        let z = zip(&[
            ("a.txt".into(), b"hello".to_vec()),
            ("b.json".into(), b"{}".to_vec()),
        ]);
        assert_eq!(&z[..4], b"PK\x03\x04");
        let end = z.len() - 22;
        assert_eq!(&z[end..end + 4], b"PK\x05\x06");
        assert_eq!(u16::from_le_bytes([z[end + 10], z[end + 11]]), 2);
        let cd = u32::from_le_bytes(z[end + 16..end + 20].try_into().unwrap()) as usize;
        assert_eq!(&z[cd..cd + 4], b"PK\x01\x02");
        // The first entry's data follows its 30-byte header and name.
        assert_eq!(&z[35..40], b"hello");
    }

    #[test]
    fn entries_skip_missing_files_and_never_include_history() {
        let dir = std::env::temp_dir().join(format!("pulse-diag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("error.log"), "boom").unwrap();
        std::fs::write(dir.join("history.db"), "data").unwrap();
        std::fs::write(dir.join("command-line-access.jsonl"), "x").unwrap();
        let e = entries(&dir, &serde_json::json!({"version":"1"}));
        let names: Vec<&str> = e.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["about.json", "error.log"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
