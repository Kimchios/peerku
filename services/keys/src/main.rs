use common::{Settings, db, server, telemetry};
use proto::keys::v1::keys_service_server::KeysServiceServer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::from_env("keys", 50052, 9102)?;
    common::health::exit_if_requested(common::health::Probe::Tcp(settings.grpc_addr));
    let _telemetry = telemetry::init(&settings)?;

    let pool = db::connect(settings.require_database_url()?).await?;
    keys::MIGRATOR.run(&pool).await?;
    tracing::info!("migrations applied");

    server::serve_grpc(&settings, KeysServiceServer::new(keys::Service::new(pool))).await
}
