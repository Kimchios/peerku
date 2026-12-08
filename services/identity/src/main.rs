use common::{Settings, db, server, telemetry};
use proto::identity::v1::identity_service_server::IdentityServiceServer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::from_env("identity", 50051, 9101)?;
    common::health::exit_if_requested(common::health::Probe::Tcp(settings.grpc_addr));
    let _telemetry = telemetry::init(&settings)?;

    let pool = db::connect(settings.require_database_url()?).await?;
    identity::MIGRATOR.run(&pool).await?;
    tracing::info!("migrations applied");

    server::serve_grpc(
        &settings,
        IdentityServiceServer::new(identity::Service::new(pool)),
    )
    .await
}
