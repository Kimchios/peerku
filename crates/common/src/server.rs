//! The gRPC server skeleton shared by identity, keys, conversations and messaging.

use std::convert::Infallible;

use tonic::{body::Body, server::NamedService, transport::Server};
use tower::Service;

use crate::{Settings, tls};

/// Serves one gRPC service plus the standard health service, with mTLS when
/// certificates are configured, until SIGINT or SIGTERM.
pub async fn serve_grpc<S>(settings: &Settings, service: S) -> anyhow::Result<()>
where
    S: Service<http::Request<Body>, Response = http::Response<Body>, Error = Infallible>
        + NamedService
        + Clone
        + Send
        + Sync
        + 'static,
    S::Future: Send + 'static,
{
    let (reporter, health) = tonic_health::server::health_reporter();
    reporter.set_serving::<S>().await;

    let mut builder = Server::builder();
    match &settings.tls {
        Some(paths) => {
            builder = builder.tls_config(tls::server_tls(paths)?)?;
            tracing::info!("internal mTLS enabled");
        }
        None => {
            tracing::warn!("PEERKU_TLS_* not set: serving gRPC in PLAINTEXT (development only)")
        }
    }

    tracing::info!(addr = %settings.grpc_addr, service = settings.service, "gRPC server listening");
    builder
        .add_service(health)
        .add_service(service)
        .serve_with_shutdown(settings.grpc_addr, shutdown_signal())
        .await?;
    tracing::info!("gRPC server stopped");
    Ok(())
}

pub async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut term = signal(SignalKind::terminate()).expect("install SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
}
