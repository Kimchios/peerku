//! `service healthcheck`: the container health check. Exits 0 when the process answers on its
//! port (the gRPC services) or socket (the edge-agent), 1 otherwise. Never returns when asked.

use std::{net::SocketAddr, path::Path, time::Duration};

pub enum Probe<'a> {
    Tcp(SocketAddr),
    Unix(&'a Path),
}

pub fn exit_if_requested(probe: Probe<'_>) {
    if std::env::args().nth(1).as_deref() != Some("healthcheck") {
        return;
    }
    let ok = match probe {
        Probe::Tcp(addr) => {
            let local = SocketAddr::from(([127, 0, 0, 1], addr.port()));
            std::net::TcpStream::connect_timeout(&local, Duration::from_secs(2)).is_ok()
        }
        Probe::Unix(path) => std::os::unix::net::UnixStream::connect(path).is_ok(),
    };
    std::process::exit(if ok { 0 } else { 1 });
}
