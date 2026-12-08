//! Mutual TLS for internal gRPC. Every hop presents a certificate signed by
//! the Peerku CA and verifies its peer against the same CA.

use anyhow::Context;
use tonic::transport::{Certificate, ClientTlsConfig, Identity, ServerTlsConfig};

use crate::settings::TlsPaths;

pub fn server_tls(paths: &TlsPaths) -> anyhow::Result<ServerTlsConfig> {
    let identity = Identity::from_pem(read(&paths.cert)?, read(&paths.key)?);
    Ok(ServerTlsConfig::new()
        .identity(identity)
        .client_ca_root(Certificate::from_pem(read(&paths.ca)?)))
}

/// `server_name` must match a SAN on the target's certificate.
pub fn client_tls(paths: &TlsPaths, server_name: &str) -> anyhow::Result<ClientTlsConfig> {
    let identity = Identity::from_pem(read(&paths.cert)?, read(&paths.key)?);
    Ok(ClientTlsConfig::new()
        .domain_name(server_name)
        .ca_certificate(Certificate::from_pem(read(&paths.ca)?))
        .identity(identity))
}

fn read(path: &str) -> anyhow::Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("cannot read {path}"))
}
