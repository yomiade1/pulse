//! Operating-system access. Every function here has a Windows implementation (in `windows/`) and a portable
//! fallback that reports the capability as unavailable, so the rest of the engine builds and is tested anywhere.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod fallback {
    use crate::engine::Sampler;
    use crate::model::*;
    use crate::settings::SettingsStore;
    use crate::time::Timestamp;

    const UNSUPPORTED: &str = "This collector is only available on Windows";

    pub fn new_sampler() -> Result<Box<dyn Sampler>, String> {
        Err(UNSUPPORTED.into())
    }

    pub fn read_ports(_processes: &[ProcessRow]) -> Result<PortInventory, String> {
        Err(UNSUPPORTED.into())
    }

    pub async fn read_containers() -> ContainerInventory {
        ContainerInventory {
            at: Timestamp::now(),
            rows: vec![],
            status: format!("Unavailable: {UNSUPPORTED}"),
            total: None,
            omitted: None,
        }
    }

    pub fn inspect(row: &ProcessRow, _arguments: bool) -> ProcessDetail {
        ProcessDetail {
            process: row.clone(),
            lifecycle: "Exited or inaccessible".into(),
            command_line: None,
            version: None,
            architecture: "Unavailable".into(),
            parent: None,
            signature: "Unavailable".into(),
            publisher: None,
            user_ticks: None,
            kernel_ticks: None,
            peak_working_set: None,
            handles: None,
            issues: vec![UNSUPPORTED.into()],
        }
    }

    pub fn read_command_line(_row: &ProcessRow) -> Option<String> {
        None
    }

    pub fn read_working_directory(_row: &ProcessRow) -> Option<String> {
        None
    }

    pub fn assess(row: &ProcessRow) -> ActionAssessment {
        crate::guard::uninspectable(row, UNSUPPORTED)
    }

    pub fn execute(_row: &ProcessRow, _force: bool, _store: &SettingsStore) -> ActionResult {
        ActionResult::new("failed", UNSUPPORTED)
    }

    pub fn wake_report() -> WakeReport {
        WakeReport {
            at: Timestamp::now(),
            status: "unavailable".into(),
            exit_code: None,
            output: UNSUPPORTED.into(),
        }
    }

    pub fn audio_sessions() -> Result<Vec<AudioSession>, String> {
        Err(UNSUPPORTED.into())
    }

    pub fn set_audio(_id: &str, _level: f32, _mute: bool) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }

    pub fn bluetooth_devices() -> Result<Vec<BluetoothDevice>, String> {
        Err(UNSUPPORTED.into())
    }

    pub fn read_policy_value(
        _scope: crate::policy::Scope,
        _name: &str,
    ) -> Option<crate::policy::Value> {
        None
    }

    pub fn parent_pids() -> std::collections::HashMap<i32, i32> {
        std::collections::HashMap::new()
    }

    pub fn read_firewall() -> Result<crate::firewall::Facts, String> {
        Err(UNSUPPORTED.into())
    }

    pub fn current_user_sid() -> Option<String> {
        None
    }

    pub struct InstanceLock;

    /// Without per-user kernel objects there is nothing to exclude; always succeeds.
    pub fn acquire_instance_lock() -> Option<InstanceLock> {
        Some(InstanceLock)
    }
}

#[cfg(not(windows))]
pub use fallback::*;
