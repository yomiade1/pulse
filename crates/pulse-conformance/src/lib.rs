//! Conformance tooling for Pulse hosts: a validator for the contract fixtures, the fixture suite, the
//! generator for the fixture parts that mirror the operation table, and the helpers shared by the live
//! contract replay (`pulse-contracts`). Test tooling only; nothing here ships.

pub mod fixtures;
pub mod schema;
pub mod suite;

pub use suite::Suite;
