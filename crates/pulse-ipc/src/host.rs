//! [`Endpoints`] backed by a running [`Engine`]: the host-provided operations of 0.2.1 `MonitorHost.Query`.

use crate::answer::{self, Endpoints, Failure};
use crate::args::Arguments;
use pulse_engine::Engine;
use pulse_engine::model::{ActionAssessment, ProcessDetail, ProcessRow, Snapshot};
use serde_json::{Value, json};
use std::sync::Arc;

pub struct EngineEndpoints {
    pub engine: Arc<Engine>,
}

fn value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

fn warming() -> Value {
    json!({ "status": "warming up" })
}

impl Endpoints for EngineEndpoints {
    fn current(&self) -> Option<Arc<Snapshot>> {
        self.engine.current()
    }

    fn enabled(&self) -> bool {
        self.engine.settings().integrations
    }

    fn detailed_access(&self) -> bool {
        self.engine.settings().detailed_process_access
    }

    fn health(&self) -> Option<String> {
        self.engine.health()
    }

    fn inspect(&self, row: &ProcessRow, arguments: bool) -> ProcessDetail {
        self.engine.inspect(row, arguments, "ipc")
    }

    fn assess(&self, row: &ProcessRow) -> ActionAssessment {
        self.engine.assess(row)
    }

    fn extra(&self, operation: &str, args: &Arguments) -> Result<Option<Value>, Failure> {
        let settings = self.engine.settings();
        Ok(Some(match operation {
            "ports" => self
                .engine
                .ports()
                .map(|p| answer::ports(&p, args))
                .unwrap_or_else(warming),
            "containers" => {
                if settings.docker_enabled {
                    self.engine
                        .containers()
                        .map(|c| value(&*c))
                        .unwrap_or_else(|| json!({ "status": "connecting" }))
                } else {
                    json!({ "status": "disabled", "message": "Enable Docker Desktop discovery in desktop Settings" })
                }
            }
            "projects" => self
                .engine
                .projects()
                .map(|p| value(&*p))
                .unwrap_or_else(warming),
            "agents" => {
                if settings.agent_logs_enabled {
                    self.engine
                        .agents()
                        .map(|a| value(&*a))
                        .unwrap_or_else(warming)
                } else {
                    json!({ "status": "disabled", "message": "Enable opt-in local session metadata reading in desktop Settings" })
                }
            }
            "awake" => value(&self.engine.wake_report()),
            "history" => value(
                &self
                    .engine
                    .history(args.integer("hours").unwrap_or(24) as i32)
                    .map_err(|e| Failure::Source(e.message))?,
            ),
            "insights" => value(&self.engine.insights()),
            _ => return Ok(None),
        }))
    }

    fn recovered(&self) {
        self.engine.report_recovered("ipc");
    }

    fn report(&self, context: &str, message: &str) {
        pulse_engine::resilience::error_log::note(&format!("{context}: {message}"));
        self.engine
            .report_failure("ipc", format!("{context}: {message}"));
    }
}
