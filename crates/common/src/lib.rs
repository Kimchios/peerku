//! Plumbing shared by every Peerku Rust service.
//!
//! Business logic never lives here: this crate only wires configuration,
//! telemetry, mutual TLS, database pools and the gRPC server skeleton.

pub mod convert;
pub mod db;
pub mod health;
pub mod limits;
pub mod server;
pub mod settings;
pub mod status;
pub mod telemetry;
#[cfg(feature = "testing")]
pub mod testdb;
pub mod tls;

pub use settings::Settings;
