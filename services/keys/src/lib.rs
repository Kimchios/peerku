//! The prekey directory. `main.rs` serves it; the database tests in `tests/` call it directly.

use common::{convert::parse_uuid, db::PgPool, limits::Limits, status::internal};
use proto::{
    common::v1::{OneTimePrekey, PrekeyBundle, SignedPrekey},
    keys::v1::{keys_service_server::KeysService, *},
};
use sqlx::Row;
use tonic::{Request, Response, Status};
use uuid::Uuid;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
pub struct Service {
    pool: PgPool,
}

impl Service {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn remaining(&self, device_id: Uuid) -> Result<u32, Status> {
        let n: i64 = sqlx::query(
            "SELECT count(*) AS n FROM one_time_prekeys WHERE device_id = $1 AND consumed_at IS NULL",
        )
        .bind(device_id)
        .fetch_one(&self.pool)
        .await
        .map_err(internal)?
        .get("n");
        Ok(n as u32)
    }
}

fn check_key(name: &str, key: &[u8]) -> Result<(), Status> {
    if key.len() == 32 {
        Ok(())
    } else {
        Err(Status::invalid_argument(format!("{name} must be 32 bytes")))
    }
}

#[tonic::async_trait]
impl KeysService for Service {
    async fn upload_prekeys(
        &self,
        request: Request<UploadPrekeysRequest>,
    ) -> Result<Response<UploadPrekeysResponse>, Status> {
        let r = request.into_inner();
        let device_id = parse_uuid("device_id", &r.device_id)?;
        let limits = Limits::get();
        let signed = r
            .signed_prekey
            .ok_or_else(|| Status::invalid_argument("signed_prekey is required"))?;
        check_key("signed prekey", &signed.public_key)?;
        if signed.signature.len() != 64 {
            return Err(Status::invalid_argument(
                "signed prekey signature must be 64 bytes",
            ));
        }
        let cap = limits.keys.one_time_prekeys_per_device as usize;
        if r.one_time_prekeys.len() > cap {
            return Err(Status::invalid_argument(format!(
                "at most {cap} one-time prekeys per upload"
            )));
        }
        for k in &r.one_time_prekeys {
            check_key("one-time prekey", &k.public_key)?;
        }

        let mut tx = self.pool.begin().await.map_err(internal)?;
        sqlx::query(
            "UPDATE signed_prekeys SET active = false WHERE device_id = $1 AND key_id <> $2",
        )
        .bind(device_id)
        .bind(signed.key_id as i32)
        .execute(&mut *tx)
        .await
        .map_err(internal)?;
        sqlx::query(
            "INSERT INTO signed_prekeys (device_id, key_id, public_key, signature, active)
             VALUES ($1, $2, $3, $4, true)
             ON CONFLICT (device_id, key_id)
             DO UPDATE SET public_key = EXCLUDED.public_key, signature = EXCLUDED.signature, active = true",
        )
        .bind(device_id)
        .bind(signed.key_id as i32)
        .bind(&signed.public_key)
        .bind(&signed.signature)
        .execute(&mut *tx)
        .await
        .map_err(internal)?;
        for k in &r.one_time_prekeys {
            sqlx::query(
                "INSERT INTO one_time_prekeys (device_id, key_id, public_key)
                 VALUES ($1, $2, $3) ON CONFLICT (device_id, key_id) DO NOTHING",
            )
            .bind(device_id)
            .bind(k.key_id as i32)
            .bind(&k.public_key)
            .execute(&mut *tx)
            .await
            .map_err(internal)?;
        }
        tx.commit().await.map_err(internal)?;

        Ok(Response::new(UploadPrekeysResponse {
            one_time_prekeys_remaining: self.remaining(device_id).await?,
        }))
    }

    async fn fetch_prekey_bundles(
        &self,
        request: Request<FetchPrekeyBundlesRequest>,
    ) -> Result<Response<FetchPrekeyBundlesResponse>, Status> {
        let r = request.into_inner();
        let mut bundles = Vec::new();
        for device in r.devices {
            let device_id = parse_uuid("device_id", &device.device_id)?;
            let Some(signed) = sqlx::query(
                "SELECT key_id, public_key, signature FROM signed_prekeys
                 WHERE device_id = $1 AND active",
            )
            .bind(device_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(internal)?
            else {
                continue; // device has not uploaded keys yet: cannot be contacted
            };
            let signed_id: i32 = signed.get("key_id");

            // Atomically claim one unused one-time prekey; concurrent callers skip it.
            let one_time = sqlx::query(
                "UPDATE one_time_prekeys SET consumed_at = now()
                 WHERE (device_id, key_id) = (
                     SELECT device_id, key_id FROM one_time_prekeys
                     WHERE device_id = $1 AND consumed_at IS NULL
                     ORDER BY key_id LIMIT 1 FOR UPDATE SKIP LOCKED)
                 RETURNING key_id, public_key",
            )
            .bind(device_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(internal)?
            .map(|row| {
                let id: i32 = row.get("key_id");
                OneTimePrekey {
                    key_id: id as u32,
                    public_key: row.get("public_key"),
                }
            });

            bundles.push(PrekeyBundle {
                user_id: r.target_user_id.clone(),
                device_id: device.device_id,
                registration_id: device.registration_id,
                identity_key: device.identity_key,
                signed_prekey: Some(SignedPrekey {
                    key_id: signed_id as u32,
                    public_key: signed.get("public_key"),
                    signature: signed.get("signature"),
                }),
                one_time_prekey: one_time,
            });
        }
        Ok(Response::new(FetchPrekeyBundlesResponse { bundles }))
    }

    async fn count_one_time_prekeys(
        &self,
        request: Request<CountOneTimePrekeysRequest>,
    ) -> Result<Response<CountOneTimePrekeysResponse>, Status> {
        let device_id = parse_uuid("device_id", &request.into_inner().device_id)?;
        Ok(Response::new(CountOneTimePrekeysResponse {
            remaining: self.remaining(device_id).await?,
        }))
    }

    async fn delete_device_keys(
        &self,
        request: Request<DeleteDeviceKeysRequest>,
    ) -> Result<Response<DeleteDeviceKeysResponse>, Status> {
        let device_id = parse_uuid("device_id", &request.into_inner().device_id)?;
        sqlx::query("DELETE FROM signed_prekeys WHERE device_id = $1")
            .bind(device_id)
            .execute(&self.pool)
            .await
            .map_err(internal)?;
        sqlx::query("DELETE FROM one_time_prekeys WHERE device_id = $1")
            .bind(device_id)
            .execute(&self.pool)
            .await
            .map_err(internal)?;
        Ok(Response::new(DeleteDeviceKeysResponse {}))
    }
}
