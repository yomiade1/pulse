//! Pulse monitoring engine.
//!
//! The engine owns sampling, history, settings, optional providers and the process-action guard. It runs on
//! its own threads and is used in two ways: embedded in-process (the desktop app subscribes to [`Event`]s and
//! calls the typed API on [`Engine`]), or behind the pipe protocol by `pulse-host`.
//!
//! Pure logic (accounting, thresholds, history, settings, guard rules, text hygiene) builds and is tested on
//! every platform. Collectors and other Win32 code live in [`platform`] and are compiled only on Windows.

pub mod accounting;
pub mod agents;
pub mod containers;
pub mod csv;
pub mod engine;
pub mod firewall;
pub mod guard;
pub mod history;
pub mod model;
pub mod network;
pub mod platform;
pub mod policy;
pub mod projects;
pub mod redact;
pub mod resilience;
pub mod samples;
pub mod settings;
pub mod text;
pub mod thresholds;
pub mod time;
pub mod tree;

pub use engine::{Engine, EngineOptions, Event, Sampler};
pub use model::*;
pub use settings::{Settings, SettingsStore};

/// Product version (the workspace version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Pipe protocol version.
pub const PROTOCOL: i32 = 2;
