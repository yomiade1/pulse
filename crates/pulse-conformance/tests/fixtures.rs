//! The Rust host's answers, operation table and MCP server checked against `tests/contracts`, without a pipe.
//! The same fixtures are replayed against a live `pulse-host` on Windows by the `pulse-contracts` binary.

use pulse_conformance::Suite;
use pulse_engine::guard::{GuardFacts, evaluate};
use pulse_engine::model::*;
use pulse_engine::{Engine, EngineOptions, Sampler, Settings, SettingsStore, samples};
use pulse_ipc::answer::{Endpoints, Failure, answer, request_line};
use pulse_ipc::host::EngineEndpoints;
use pulse_ipc::{Arguments, mcp, spec};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn temp_root() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pulse-conformance-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn uuid_like() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

struct NoSampler;
impl Sampler for NoSampler {
    fn sample(&mut self) -> Result<Snapshot, String> {
        Err("not sampling".into())
    }
}

fn engine(root: &std::path::Path) -> Arc<Engine> {
    Arc::new(Engine::new(EngineOptions {
        root: root.to_path_buf(),
        sampler: Box::new(|| Ok(Box::new(NoSampler) as Box<dyn Sampler>)),
        history_flush: Duration::ZERO,
        providers: false,
        policy: Box::new(pulse_engine::policy::Policy::default),
    }))
}

/// A fresh host (inventories not collected, optional providers off) with a synthetic snapshot.
struct Fixture {
    snapshot: Option<Arc<Snapshot>>,
    enabled: bool,
    detailed: bool,
    host: EngineEndpoints,
}

impl Fixture {
    fn new(
        snapshot: Option<Snapshot>,
        enabled: bool,
        detailed: bool,
        root: &std::path::Path,
    ) -> Self {
        Self {
            snapshot: snapshot.map(Arc::new),
            enabled,
            detailed,
            host: EngineEndpoints {
                engine: engine(root),
            },
        }
    }
}

fn allowed_facts(row: &ProcessRow) -> GuardFacts {
    GuardFacts {
        pid: row.pid,
        start_ticks: row.created,
        self_pid: 1,
        critical: Some(false),
        executable_path: Some(r"C:\x.exe".into()),
        executable_access_denied: false,
        same_user: true,
        hosts_service: Some(false),
        in_requesting_ancestry: false,
        ancestry_problem: None,
        has_main_window: true,
        windows_directory: r"C:\Windows".into(),
    }
}

fn detail(row: &ProcessRow, parent: Option<ProcessRow>) -> ProcessDetail {
    ProcessDetail {
        process: row.clone(),
        lifecycle: "Live at inspection".into(),
        command_line: None,
        version: Some("1.0".into()),
        architecture: "x64 (native)".into(),
        parent,
        signature: "Valid".into(),
        publisher: Some("CN=Publisher".into()),
        user_ticks: Some(10),
        kernel_ticks: Some(20),
        peak_working_set: Some(30),
        handles: Some(40),
        issues: vec![],
    }
}

impl Endpoints for Fixture {
    fn current(&self) -> Option<Arc<Snapshot>> {
        self.snapshot.clone()
    }
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn detailed_access(&self) -> bool {
        self.detailed
    }
    fn inspect(&self, row: &ProcessRow, _arguments: bool) -> ProcessDetail {
        detail(row, None)
    }
    fn assess(&self, row: &ProcessRow) -> ActionAssessment {
        evaluate(row, &allowed_facts(row))
    }
    fn extra(&self, operation: &str, args: &Arguments) -> Result<Option<Value>, Failure> {
        self.host.extra(operation, args)
    }
}

fn valid(errors: Vec<String>, what: &str) {
    assert!(errors.is_empty(), "{what}: {}", errors.join("; "));
}

fn reply(
    op: &str,
    arguments: Option<Value>,
    snapshot: Option<Snapshot>,
    root: &std::path::Path,
) -> Vec<String> {
    let suite = Suite::open();
    let fixture = Fixture::new(
        Some(snapshot.unwrap_or_else(samples::default_snapshot)),
        true,
        false,
        root,
    );
    let r = answer(&request_line(op, arguments.as_ref()), &fixture);
    let value = serde_json::to_value(&r).unwrap();
    let mut errors = suite.check_reply(&value);
    if r.error.is_some() {
        errors.push(format!("unexpected error {:?}", r.error));
    }
    errors
}

fn run_mcp(line: &str, query: mcp::Query<'_>) -> Option<String> {
    let mut input = std::io::Cursor::new(format!("{line}\n"));
    let mut output = Vec::new();
    mcp::run(&mut input, &mut output, query).unwrap();
    let text = String::from_utf8(output).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    assert!(lines.len() <= 1, "one reply per request");
    lines.first().map(|l| l.to_string())
}

#[test]
fn every_operation_has_a_fixture() {
    let mut names: Vec<String> = spec::operations()
        .iter()
        .map(|o| o.name.to_owned())
        .collect();
    names.sort();
    assert_eq!(names, Suite::open().fixture_operations());
}

#[test]
fn fixture_metadata_matches_the_operation_table() {
    let suite = Suite::open();
    for o in spec::operations() {
        let mut fixture = suite.schemas.load(&format!("operations/{}.json", o.name));
        fixture.as_object_mut().unwrap().remove("data");
        assert_eq!(
            spec::fixture_metadata(o),
            fixture,
            "{}: title, description, mcp flag or arguments differ from the fixture",
            o.name
        );
    }
}

#[test]
fn generated_fixture_files_are_up_to_date() {
    let stale =
        pulse_conformance::fixtures::drift(&pulse_conformance::schema::find_root()).unwrap();
    assert!(
        stale.is_empty(),
        "regenerate with `cargo run -p pulse-conformance --bin pulse-fixtures -- --write` and record the change in tests/contracts/README.md: {stale:?}"
    );
}

#[test]
fn tools_list_matches_the_fixture() {
    assert_eq!(
        mcp::tools_list(),
        Suite::open().schemas.load("mcp/tools-list.json")
    );
}

#[test]
fn mcp_cases_without_a_host() {
    let suite = Suite::open();
    let never: mcp::Query<'_> = &|_, _| panic!("no host needed");
    for c in suite.mcp_cases("none") {
        valid(
            suite.check_mcp(&c, run_mcp(&c.line, never).as_deref()),
            &c.name,
        );
    }
}

#[test]
fn mcp_cases_with_the_host_absent() {
    let suite = Suite::open();
    let absent: mcp::Query<'_> = &|_, _| Err("The operation has timed out.".into());
    for c in suite.mcp_cases("absent") {
        valid(
            suite.check_mcp(&c, run_mcp(&c.line, absent).as_deref()),
            &c.name,
        );
    }
}

#[test]
fn mcp_cases_with_an_in_process_host() {
    let suite = Suite::open();
    let root = temp_root();
    let fixture = Fixture::new(Some(samples::default_snapshot()), true, false, &root);
    let query =
        |op: &str, args: Option<&Value>| Ok(answer(&request_line(op, args), &fixture).to_line());
    for c in suite.mcp_cases("running") {
        valid(
            suite.check_mcp(&c, run_mcp(&c.line, &query).as_deref()),
            &c.name,
        );
    }
}

#[test]
fn mcp_line_limit_and_notifications() {
    let long = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"x\":\"{}\"}}",
        "a".repeat(70000)
    );
    let reply: Value =
        serde_json::from_str(&run_mcp(&long, &|_, _| unreachable!()).unwrap()).unwrap();
    assert_eq!(reply["error"]["code"], -32700);
}

#[test]
fn validator_rejects_shape_changes() {
    let suite = Suite::open();
    let row = serde_json::to_value(&samples::default_snapshot().apps[0]).unwrap();
    valid(
        suite
            .schemas
            .validate(&row, "defs.schema.json", "/$defs/AppRow"),
        "baseline",
    );
    let mut extra = row.clone();
    extra["New"] = json!(1);
    assert!(
        suite
            .schemas
            .validate(&extra, "defs.schema.json", "/$defs/AppRow")
            .iter()
            .any(|e| e.contains("unexpected property 'New'"))
    );
    let mut missing = row.clone();
    missing.as_object_mut().unwrap().remove("CpuPartial");
    assert!(
        suite
            .schemas
            .validate(&missing, "defs.schema.json", "/$defs/AppRow")
            .iter()
            .any(|e| e.contains("missing required 'CpuPartial'"))
    );
    let mut retyped = row;
    retyped["Processes"] = json!("3");
    assert!(
        !suite
            .schemas
            .validate(&retyped, "defs.schema.json", "/$defs/AppRow")
            .is_empty()
    );
    let mut process = serde_json::to_value(samples::process(1, None)).unwrap();
    process["Created"] = json!(638000000000000001i64);
    assert!(
        !suite
            .schemas
            .validate(&process, "defs.schema.json", "/$defs/ProcessRow")
            .is_empty(),
        "numeric 64-bit ticks rejected"
    );
}

#[test]
fn error_cases_replay() {
    let suite = Suite::open();
    let s = samples::default_snapshot();
    let me = s.processes[0].clone();
    let root = temp_root();
    for c in suite.ipc_cases(me.pid, me.created) {
        let fixture = Fixture::new(
            c.snapshot.then(|| s.clone()),
            c.integrations,
            c.detailed_access,
            &root,
        );
        let r = answer(&c.request, &fixture);
        valid(suite.check_case(&c, &r.to_line()), &c.name);
    }
}

#[test]
fn core_operations_match_their_fixtures() {
    let root = temp_root();
    for op in [
        "status",
        "snapshot",
        "top",
        "processes",
        "battery",
        "version",
        "insights",
    ] {
        valid(reply(op, None, None, &root), op);
    }
    valid(
        reply("top", Some(json!({"limit": 1})), None, &root),
        "top with limit",
    );
    let mut bare = samples::snapshot(None, 2.0, Some(12.5), Some(vec![]), Some(vec![]), false);
    bare.gpu = None;
    bare.disk_read = None;
    bare.disk_write = None;
    bare.core_cpu = None;
    bare.volumes.clear();
    valid(
        reply("status", None, Some(bare.clone()), &root),
        "status with optional metrics absent",
    );
    valid(
        reply("snapshot", None, Some(bare), &root),
        "snapshot with optional metrics absent",
    );
    let mut hot = samples::snapshot(None, 2.0, Some(99.0), None, None, false);
    hot.disk_free = samples::metric(Some(1.0), "bytes");
    let messages =
        pulse_engine::thresholds::ThresholdMonitor::new().describe(Some(&hot), &Default::default());
    assert_eq!(messages.len(), 2);
    valid(
        Suite::open().check_data("insights", &json!(messages)),
        "insights with messages",
    );
}

#[test]
fn snapshot_additions_validate() {
    let mut s = samples::default_snapshot();
    s.adapters.push(Adapter {
        name: "Ethernet".into(),
        description: "NIC".into(),
        kind: "physical".into(),
        included: true,
        download: Some(1.0),
        upload: None,
    });
    s.adapters.push(Adapter {
        name: "vEthernet (WSL)".into(),
        description: "Hyper-V".into(),
        kind: "virtual".into(),
        included: false,
        download: None,
        upload: None,
    });
    valid(
        Suite::open().check_data("snapshot", &serde_json::to_value(&s).unwrap()),
        "volumes and adapters",
    );
    let mut old = serde_json::to_value(&s).unwrap();
    old.as_object_mut().unwrap().remove("Volumes");
    old.as_object_mut().unwrap().remove("Adapters");
    valid(
        Suite::open().check_data("snapshot", &old),
        "a 0.2.1 snapshot without the additions stays valid",
    );
}

#[test]
fn host_provided_operations_match_their_fixtures_before_data() {
    let root = temp_root();
    for op in [
        "ports",
        "projects",
        "agents",
        "containers",
        "history",
        "awake",
    ] {
        valid(reply(op, None, None, &root), op);
    }
}

#[test]
fn host_provided_operations_match_their_fixtures_with_data() {
    let suite = Suite::open();
    let s = samples::default_snapshot();
    let at = samples::at();
    let ports = PortInventory {
        at,
        rows: vec![
            PortRow {
                protocol: "TCP listen".into(),
                address: "127.0.0.1".into(),
                port: 8080,
                pid: 100,
                created: Some(s.processes[0].created),
                process: Some("app".into()),
                binding: "loopback".into(),
                identity_status: "matched across query window".into(),
                firewall: None,
            },
            PortRow {
                protocol: "UDP bind".into(),
                address: "::".into(),
                port: 53,
                pid: 4,
                created: None,
                process: None,
                binding: "wildcard".into(),
                identity_status: "unresolved".into(),
                firewall: None,
            },
        ],
        issues: vec!["fixture".into()],
    };
    let args = Arguments::parse(None, spec::find("ports").unwrap()).unwrap();
    valid(
        suite.check_data("ports", &pulse_ipc::answer::ports(&ports, &args)),
        "ports",
    );
    let projects = ProjectInventory {
        at,
        projects: vec![ProjectRow {
            root: r"C:\code".into(),
            processes: vec![ProjectProcess {
                pid: 1,
                created: 638000000000000001,
                name: "node".into(),
                cpu: Some(2.5),
                private_bytes: None,
                evidence: "Executable path under configured root".into(),
            }],
        }],
        unassociated: 3,
        coverage: "coverage".into(),
    };
    valid(
        suite.check_data("projects", &serde_json::to_value(&projects).unwrap()),
        "projects",
    );
    let agents = AgentInventory {
        at,
        sessions: vec![AgentSession {
            provider: "Codex".into(),
            id: "id".into(),
            project: None,
            source: "file.jsonl".into(),
            modified: at,
            state: "unknown".into(),
            schema: "session_meta".into(),
        }],
        issues: vec![],
    };
    valid(
        suite.check_data("agents", &serde_json::to_value(&agents).unwrap()),
        "agents",
    );
    let containers = ContainerInventory {
        at,
        rows: vec![ContainerRow {
            id: "abc".into(),
            name: "web".into(),
            image: "nginx".into(),
            state: "running".into(),
            status: "Up 2 hours".into(),
            ports: "[]".into(),
            compose_project: Some("web-app".into()),
            compose_service: Some("web".into()),
            cpu: Some(1.5),
            memory: Some(64 << 20),
            memory_limit: None,
        }],
        status: "available".into(),
        total: Some(1),
        omitted: Some(0),
    };
    valid(
        suite.check_data("containers", &serde_json::to_value(&containers).unwrap()),
        "containers",
    );
    valid(
        suite.check_data("containers", &json!({"status": "connecting"})),
        "containers connecting",
    );
    valid(
        suite.check_data(
            "awake",
            &serde_json::to_value(WakeReport {
                at,
                status: "requires_elevation".into(),
                exit_code: None,
                output: "text".into(),
            })
            .unwrap(),
        ),
        "awake",
    );
    // The parent row carries nulls, never invented zeros.
    let parent = ProcessRow {
        path: None,
        cpu: None,
        working_set: None,
        private_bytes: None,
        threads: None,
        read_bytes: None,
        write_bytes: None,
        io_rate: None,
        status: "Parent PID and creation ordering verified; historical ancestry not proven".into(),
        ..s.processes[1].clone()
    };
    valid(
        suite.check_data(
            "process",
            &serde_json::to_value(detail(&s.processes[0], Some(parent))).unwrap(),
        ),
        "process",
    );
    let mut unknowns = detail(&s.processes[2], None);
    unknowns.command_line = Some("cmd [redacted]".into());
    unknowns.user_ticks = None;
    unknowns.issues = vec!["issue".into()];
    valid(
        suite.check_data("process", &serde_json::to_value(unknowns).unwrap()),
        "process with unknowns",
    );
    valid(
        suite.check_data(
            "can-quit",
            &serde_json::to_value(evaluate(&s.processes[0], &allowed_facts(&s.processes[0])))
                .unwrap(),
        ),
        "can-quit",
    );

    let root = temp_root();
    let path = root.join("history.db");
    {
        let (mut writer, _) =
            pulse_engine::history::History::open_writer(&path, Duration::ZERO).unwrap();
        let now = pulse_engine::time::Timestamp::now();
        writer
            .append(
                &samples::snapshot(
                    Some(now.add_seconds(-4.0)),
                    2.0,
                    Some(12.5),
                    None,
                    None,
                    false,
                ),
                7,
            )
            .unwrap();
        writer
            .append(
                &samples::snapshot(Some(now), 2.0, None, None, None, false),
                7,
            )
            .unwrap();
    }
    valid(
        reply("history", Some(json!({"hours": 1})), None, &root),
        "history with rows",
    );
    let report = pulse_engine::engine::read_history(&path, 1).unwrap();
    assert!(!report.system.is_empty() && !report.apps.is_empty());
}

#[test]
fn settings_toggle_the_disabled_placeholders() {
    let root = temp_root();
    SettingsStore::new(&root)
        .save(&Settings {
            docker_enabled: true,
            agent_logs_enabled: true,
            ..Settings::default()
        })
        .unwrap();
    let suite = Suite::open();
    let fixture = Fixture::new(Some(samples::default_snapshot()), true, false, &root);
    for (op, status) in [("containers", "connecting"), ("agents", "warming up")] {
        let r = answer(&request_line(op, None), &fixture);
        assert_eq!(r.data.as_ref().unwrap()["status"], status);
        valid(suite.check_reply(&serde_json::to_value(&r).unwrap()), op);
    }
}

#[test]
fn fixtures_use_only_the_supported_keywords() {
    let suite = Suite::open();
    let empty = json!({});
    for name in suite.fixture_operations() {
        suite
            .schemas
            .validate(&empty, &format!("operations/{name}.json"), "/data");
    }
    for name in [
        "Metric",
        "ProcessRow",
        "AppRow",
        "Page",
        "WarmingUp",
        "Disabled",
    ] {
        suite
            .schemas
            .validate(&empty, "defs.schema.json", &format!("/$defs/{name}"));
    }
}
