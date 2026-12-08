use common::{Settings, db, server, telemetry};
use proto::conversations::v1::conversations_service_server::ConversationsServiceServer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::from_env("conversations", 50053, 9103)?;
    common::health::exit_if_requested(common::health::Probe::Tcp(settings.grpc_addr));
    let _telemetry = telemetry::init(&settings)?;

    let pool = db::connect(settings.require_database_url()?).await?;
    conversations::MIGRATOR.run(&pool).await?;
    tracing::info!("migrations applied");

    server::serve_grpc(
        &settings,
        ConversationsServiceServer::new(conversations::Service::new(pool)),
    )
    .await
}
