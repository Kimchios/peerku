//! edge-agent: one runs next to every Erlang gateway node.
//!
//! ```text
//! gateway (Erlang) --UDS, length-prefixed protobuf--> edge-agent --mTLS gRPC--> services
//! ```

mod backends;
mod dispatch;
mod ratelimit;
mod uds;

use common::{Settings, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // The edge-agent has no gRPC listener of its own; only the metrics port is used.
    let settings = Settings::from_env("edge-agent", 0, 9105)?;
    let socket = common::settings::env("PEERKU_EDGE_SOCKET")
        .unwrap_or_else(|| "/run/peerku/edge.sock".to_owned());
    common::health::exit_if_requested(common::health::Probe::Unix(std::path::Path::new(&socket)));
    let _telemetry = telemetry::init(&settings)?;

    let backends = backends::Backends::connect_lazy(&settings)?;
    let dispatcher = dispatch::Dispatcher::new(backends);
    uds::serve(&socket, dispatcher).await
}
