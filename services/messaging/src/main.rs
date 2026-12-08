use common::{Settings, db, server, telemetry};
use proto::messaging::v1::messaging_service_server::MessagingServiceServer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::from_env("messaging", 50054, 9104)?;
    common::health::exit_if_requested(common::health::Probe::Tcp(settings.grpc_addr));
    let _telemetry = telemetry::init(&settings)?;

    let pool = db::connect(settings.require_database_url()?).await?;
    messaging::MIGRATOR.run(&pool).await?;
    tracing::info!("migrations applied");

    tokio::spawn(purge_expired(pool.clone()));

    server::serve_grpc(
        &settings,
        MessagingServiceServer::new(messaging::Service::new(pool)),
    )
    .await
}

/// Runs the TTL purge hourly.
async fn purge_expired(pool: common::db::PgPool) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
    loop {
        tick.tick().await;
        match messaging::purge_expired(&pool).await {
            Ok(n) => tracing::info!(deleted = n, "purged expired messages"),
            Err(err) => tracing::error!(error = %err, "mailbox purge failed"),
        }
    }
}
