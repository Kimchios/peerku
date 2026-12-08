//! Database tests run against `TEST_DATABASE_URL` (CI's Postgres service, or `just test-db`), each
//! test in a fresh schema of its own, so tests never see each other's rows. Without the variable
//! the tests skip, which is how a plain `cargo test` on a laptop behaves.

use sqlx::{AssertSqlSafe, Executor, PgPool, migrate::Migrator, postgres::PgPoolOptions};

pub async fn fresh(migrator: &Migrator) -> Option<PgPool> {
    let url = match std::env::var("TEST_DATABASE_URL") {
        Ok(url) if !url.is_empty() => url,
        _ => {
            eprintln!("TEST_DATABASE_URL is not set, skipping a database test");
            return None;
        }
    };
    let schema = format!("t_{}", uuid::Uuid::new_v4().simple());
    let admin = PgPool::connect(&url)
        .await
        .expect("connect to TEST_DATABASE_URL");
    admin
        .execute(AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .await
        .expect("create test schema");
    admin.close().await;

    let pool = PgPoolOptions::new()
        .max_connections(32)
        .after_connect(move |conn, _| {
            let set = format!("SET search_path = {schema}");
            Box::pin(async move {
                conn.execute(AssertSqlSafe(set)).await?;
                Ok(())
            })
        })
        .connect(&url)
        .await
        .expect("connect test pool");
    migrator.run(&pool).await.expect("run migrations");
    Some(pool)
}
