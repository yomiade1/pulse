//! The Playwright suite replays `ui/tests/fixtures/recording.json`. These tests keep that recording honest:
//! every engine record in it must validate against the contract schemas (`tests/contracts`) and parse into the
//! engine's own types, and the app-only records must have exactly the fields the bridge sends.

use crate::bridge::{Bootstrap, HealthReport, SeriesPoint};
use crate::startup::StartupState;
use pulse_conformance::schema::{Schemas, find_root};
use pulse_engine::engine::HistoryReport;
use pulse_engine::*;
use serde_json::Value;
use std::collections::BTreeSet;

fn recording() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/ui/tests/fixtures/recording.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("recording.json"))
        .expect("valid JSON")
}

fn schemas() -> Schemas {
    Schemas::new(find_root())
}

fn valid(s: &Schemas, v: &Value, op: &str) {
    let errors = s.validate(v, &format!("operations/{op}.json"), "/data");
    assert!(errors.is_empty(), "{op}: {errors:#?}");
}

fn keys(v: &Value) -> BTreeSet<String> {
    v.as_object().expect("object").keys().cloned().collect()
}

#[test]
fn ui_recording_matches_the_contracts() {
    let r = recording();
    let s = schemas();
    let snapshots = r["snapshots"].as_array().unwrap();
    assert!(snapshots.len() >= 10);
    for snap in snapshots {
        valid(&s, snap, "snapshot");
        serde_json::from_value::<Snapshot>(snap.clone()).expect("engine Snapshot");
    }
    let b = &r["bootstrap"];
    valid(&s, &b["snapshot"], "snapshot");
    // The `ports` operation adds paging counts to the inventory the engine (and the bridge) holds.
    let mut paged = b["ports"].clone();
    paged["total"] = paged["Rows"].as_array().unwrap().len().into();
    paged["omitted"] = 0.into();
    valid(&s, &paged, "ports");
    serde_json::from_value::<PortInventory>(b["ports"].clone()).unwrap();
    valid(&s, &b["projects"], "projects");
    serde_json::from_value::<ProjectInventory>(b["projects"].clone()).unwrap();
    valid(&s, &r["containers"], "containers");
    serde_json::from_value::<ContainerInventory>(r["containers"].clone()).unwrap();
    valid(&s, &r["agents"], "agents");
    serde_json::from_value::<AgentInventory>(r["agents"].clone()).unwrap();
    for h in r["history"].as_object().unwrap().values() {
        valid(&s, h, "history");
    }
    serde_json::from_value::<Settings>(b["settings"].clone()).unwrap();
    serde_json::from_value::<Vec<AudioSession>>(r["audio"].clone()).unwrap();
    serde_json::from_value::<Vec<BluetoothDevice>>(r["bluetooth"].clone()).unwrap();
    serde_json::from_value::<WakeReport>(r["wake"].clone()).unwrap();
    // Settings carry exactly the engine's fields.
    assert_eq!(
        keys(&b["settings"]),
        keys(&serde_json::to_value(Settings::default()).unwrap())
    );
}

#[test]
fn ui_recording_uses_the_bridge_field_names() {
    let r = recording();
    let snap = samples::default_snapshot();
    let point = SeriesPoint::from_snapshot(&snap);
    let bootstrap = Bootstrap {
        version: VERSION,
        protocol: PROTOCOL,
        blocked: None,
        settings: None,
        snapshot: None,
        series: vec![point.clone()],
        ports: None,
        projects: None,
        containers: None,
        agents: None,
        health: None,
        insights: vec![],
        notices: vec![],
        startup: StartupState {
            enabled: false,
            other_program: None,
        },
        close_hint_shown: false,
        view: None,
        confirm_style: "typed",
        policy: crate::bridge::PolicyView::default(),
        update: crate::updates::UpdateStatus::default(),
        notifications: false,
    };
    let b = serde_json::to_value(&bootstrap).unwrap();
    assert_eq!(keys(&r["bootstrap"]), keys(&b));
    assert_eq!(keys(&r["bootstrap"]["policy"]), keys(&b["policy"]));
    assert_eq!(keys(&r["bootstrap"]["update"]), keys(&b["update"]));
    assert_eq!(
        keys(&r["bootstrap"]["series"][0]),
        keys(&serde_json::to_value(&point).unwrap())
    );
    assert_eq!(keys(&r["bootstrap"]["startup"]), keys(&b["startup"]));
    let health = HealthReport {
        version: VERSION,
        protocol: PROTOCOL,
        health: None,
        notices: vec![],
        snapshot_issues: vec![],
        port_issues: vec![],
        processes: 0,
        processes_without_memory: 0,
        processes_without_cpu: 0,
        sampled_at: None,
        interval: None,
        data_dir: String::new(),
        error_log: String::new(),
        integrations: false,
        pipe: None,
    };
    assert_eq!(
        keys(&r["health"]),
        keys(&serde_json::to_value(&health).unwrap())
    );
    let report = HistoryReport {
        hours: 24,
        bucket_minutes: 1,
        system: vec![],
        apps: vec![],
        coverage: String::new(),
    };
    assert_eq!(
        keys(&r["history"]["24"]),
        keys(&serde_json::to_value(&report).unwrap())
    );
}

#[test]
fn range_history_records_use_the_names_the_page_reads() {
    let r = pulse_engine::engine::RangeReport {
        from: 0,
        to: 1,
        bucket_minutes: 1,
        system: vec![],
        apps: vec![],
        coverage: String::new(),
    };
    let names: Vec<String> = keys(&serde_json::to_value(&r).unwrap())
        .into_iter()
        .collect();
    assert_eq!(
        names,
        ["apps", "bucketMinutes", "coverage", "from", "system", "to"]
    );
    let p = pulse_engine::history::AppHourPoint {
        at: 0,
        cpu: None,
        private_bytes: None,
        observed_seconds: 0.0,
    };
    let names: Vec<String> = keys(&serde_json::to_value(&p).unwrap())
        .into_iter()
        .collect();
    assert_eq!(names, ["at", "cpu", "observedSeconds", "privateBytes"]);
}
