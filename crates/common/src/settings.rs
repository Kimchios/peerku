//! Environment-driven configuration. Every variable is prefixed `PEERKU_`
//! except the standard OpenTelemetry ones.

use std::net::SocketAddr;

use anyhow::Context;

#[derive(Debug, Clone)]
pub struct TlsPaths {
    pub cert: String,
    pub key: String,
    pub ca: String,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub service: &'static str,
    /// Codename of the host this process runs on (e.g. "atlas"), if any.
    pub node_codename: Option<String>,
    pub grpc_addr: SocketAddr,
    pub metrics_addr: SocketAddr,
    pub database_url: Option<String>,
    pub tls: Option<TlsPaths>,
    pub otlp_endpoint: Option<String>,
    pub log_json: bool,
}

impl Settings {
    /// `default_grpc_port` and `default_metrics_port` are the per-service
    /// defaults documented in docs/architecture/services.md.
    pub fn from_env(
        service: &'static str,
        default_grpc_port: u16,
        default_metrics_port: u16,
    ) -> anyhow::Result<Self> {
        let grpc_addr = addr("PEERKU_GRPC_ADDR", format!("0.0.0.0:{default_grpc_port}"))?;
        let metrics_addr = addr(
            "PEERKU_METRICS_ADDR",
            format!("0.0.0.0:{default_metrics_port}"),
        )?;

        let tls = match (
            env("PEERKU_TLS_CERT"),
            env("PEERKU_TLS_KEY"),
            env("PEERKU_TLS_CA"),
        ) {
            (Some(cert), Some(key), Some(ca)) => Some(TlsPaths { cert, key, ca }),
            (None, None, None) => None,
            _ => anyhow::bail!(
                "PEERKU_TLS_CERT, PEERKU_TLS_KEY and PEERKU_TLS_CA must be set together"
            ),
        };

        Ok(Self {
            service,
            node_codename: env("NODE_CODENAME"),
            grpc_addr,
            metrics_addr,
            database_url: env("PEERKU_DATABASE_URL"),
            tls,
            otlp_endpoint: env("OTEL_EXPORTER_OTLP_ENDPOINT"),
            log_json: env("PEERKU_LOG_FORMAT").is_none_or(|v| v != "pretty"),
        })
    }

    pub fn require_database_url(&self) -> anyhow::Result<&str> {
        self.database_url
            .as_deref()
            .context("PEERKU_DATABASE_URL is required for this service")
    }
}

pub fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

fn addr(key: &str, default: String) -> anyhow::Result<SocketAddr> {
    env(key)
        .unwrap_or(default)
        .parse()
        .with_context(|| format!("{key} is not a valid host:port"))
}
