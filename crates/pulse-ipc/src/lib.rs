//! Pulse pipe protocol v2.
//!
//! [`spec`] is the operation table (the single source for argument validation, CLI flags and MCP tool
//! schemas), [`answer`] computes replies, [`pipe`] is the named-pipe transport and [`mcp`] the stdio MCP
//! server. [`host::EngineEndpoints`] connects an in-process [`pulse_engine::Engine`] to the protocol.

pub mod answer;
pub mod args;
pub mod host;
pub mod mcp;
pub mod pipe;
pub mod spec;

pub use answer::{Endpoints, Failure, Reply, answer};
pub use args::Arguments;
