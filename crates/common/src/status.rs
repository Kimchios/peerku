//! Helpers for returning consistent gRPC errors from handlers.

use tonic::Status;

/// Returned by every RPC that is declared in the proto but not built yet.
pub fn not_implemented(rpc: &str) -> Status {
    Status::unimplemented(format!("{rpc} is not implemented yet"))
}

/// Maps a database error to a gRPC status without leaking SQL details.
pub fn internal(err: impl std::fmt::Display) -> Status {
    tracing::error!(error = %err, "internal error");
    Status::internal("internal error")
}
