//! Accounts, devices and challenge-response login. `main.rs` serves it; the database tests in `tests/` call it directly.

use common::{
    convert::{is_unique_violation, parse_uuid, timestamp},
    db::PgPool,
    limits::Limits,
    status::{internal, not_implemented},
};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use proto::identity::v1::{identity_service_server::IdentityService, *};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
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
}

/// What a client signs to prove it owns the identity key at registration.
fn register_message(username: &str) -> Vec<u8> {
    [b"peerku-register-v1\0".as_slice(), username.as_bytes()].concat()
}

/// What a client signs to log in: domain tag, challenge id, nonce.
fn auth_message(challenge_id: &str, nonce: &[u8]) -> Vec<u8> {
    [
        b"peerku-auth-v1\0".as_slice(),
        challenge_id.as_bytes(),
        b"\0",
        nonce,
    ]
    .concat()
}

fn verify(identity_key: &[u8], message: &[u8], signature: &[u8]) -> Result<(), Status> {
    let key: [u8; 32] = identity_key
        .try_into()
        .map_err(|_| Status::invalid_argument("identity key must be 32 bytes"))?;
    let key = VerifyingKey::from_bytes(&key)
        .map_err(|_| Status::invalid_argument("identity key is not a valid Ed25519 key"))?;
    let sig = Signature::from_slice(signature)
        .map_err(|_| Status::invalid_argument("signature must be 64 bytes"))?;
    key.verify(message, &sig)
        .map_err(|_| Status::unauthenticated("signature verification failed"))
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn new_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

#[tonic::async_trait]
impl IdentityService for Service {
    async fn register_account(
        &self,
        request: Request<RegisterAccountRequest>,
    ) -> Result<Response<RegisterAccountResponse>, Status> {
        let r = request.into_inner();
        let limits = Limits::get();
        if !limits.is_valid_username(&r.username) {
            return Err(Status::invalid_argument(format!(
                "username must be {}-{} characters of a-z, 0-9 or _",
                limits.usernames.min_length, limits.usernames.max_length
            )));
        }
        if !(1..=16380).contains(&r.registration_id) {
            return Err(Status::invalid_argument("registration_id out of range"));
        }
        let name = r.device_name.trim();
        let name = if name.is_empty() { "device" } else { name };
        if name.chars().count() > 64 {
            return Err(Status::invalid_argument("device_name is too long"));
        }
        verify(
            &r.identity_key,
            &register_message(&r.username),
            &r.proof_of_possession,
        )?;

        let mut tx = self.pool.begin().await.map_err(internal)?;
        let user_id: Uuid =
            match sqlx::query("INSERT INTO users (username) VALUES ($1) RETURNING user_id")
                .bind(&r.username)
                .fetch_one(&mut *tx)
                .await
            {
                Ok(row) => row.get("user_id"),
                Err(e) if is_unique_violation(&e) => {
                    return Err(Status::already_exists("that username is taken"));
                }
                Err(e) => return Err(internal(e)),
            };
        let device_id: Uuid = sqlx::query(
            "INSERT INTO devices (user_id, name, registration_id, identity_key)
             VALUES ($1, $2, $3, $4) RETURNING device_id",
        )
        .bind(user_id)
        .bind(name)
        .bind(r.registration_id as i32)
        .bind(&r.identity_key)
        .fetch_one(&mut *tx)
        .await
        .map_err(internal)?
        .get("device_id");
        tx.commit().await.map_err(internal)?;

        tracing::info!(%user_id, %device_id, "account registered");
        Ok(Response::new(RegisterAccountResponse {
            user_id: user_id.to_string(),
            device_id: device_id.to_string(),
        }))
    }

    async fn begin_auth(
        &self,
        request: Request<BeginAuthRequest>,
    ) -> Result<Response<BeginAuthResponse>, Status> {
        let r = request.into_inner();
        let device_id = parse_uuid("device_id", &r.device_id)?;
        let known = sqlx::query(
            "SELECT 1 FROM devices d JOIN users u USING (user_id)
             WHERE u.username = $1 AND d.device_id = $2
               AND d.revoked_at IS NULL AND u.disabled_at IS NULL",
        )
        .bind(&r.username)
        .bind(device_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(internal)?;
        if known.is_none() {
            return Err(Status::unauthenticated("unknown user or device"));
        }

        let mut nonce = [0u8; 32];
        OsRng.fill_bytes(&mut nonce);
        let ttl = Limits::get().sessions.auth_challenge_ttl_seconds as i32;
        let row = sqlx::query(
            "INSERT INTO auth_challenges (device_id, nonce, expires_at)
             VALUES ($1, $2, now() + ($3 * interval '1 second'))
             RETURNING challenge_id, expires_at",
        )
        .bind(device_id)
        .bind(nonce.as_slice())
        .bind(ttl)
        .fetch_one(&self.pool)
        .await
        .map_err(internal)?;
        let challenge_id: Uuid = row.get("challenge_id");
        Ok(Response::new(BeginAuthResponse {
            challenge_id: challenge_id.to_string(),
            nonce: nonce.to_vec(),
            expires_at: Some(timestamp(row.get("expires_at"))),
        }))
    }

    async fn finish_auth(
        &self,
        request: Request<FinishAuthRequest>,
    ) -> Result<Response<FinishAuthResponse>, Status> {
        let r = request.into_inner();
        let challenge_id = parse_uuid("challenge_id", &r.challenge_id)?;

        // Single use: whoever flips consumed_at wins, even if the signature is wrong.
        let challenge = sqlx::query(
            "UPDATE auth_challenges SET consumed_at = now()
             WHERE challenge_id = $1 AND consumed_at IS NULL AND expires_at > now()
             RETURNING device_id, nonce",
        )
        .bind(challenge_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(internal)?
        .ok_or_else(|| Status::unauthenticated("challenge expired or already used"))?;
        let device_id: Uuid = challenge.get("device_id");
        let nonce: Vec<u8> = challenge.get("nonce");

        let device = sqlx::query(
            "SELECT user_id, identity_key FROM devices WHERE device_id = $1 AND revoked_at IS NULL",
        )
        .bind(device_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(internal)?
        .ok_or_else(|| Status::unauthenticated("device revoked"))?;
        let user_id: Uuid = device.get("user_id");
        let identity_key: Vec<u8> = device.get("identity_key");

        verify(
            &identity_key,
            &auth_message(&r.challenge_id, &nonce),
            &r.signature,
        )?;

        let token = new_token();
        let ttl = Limits::get().sessions.ttl_hours as i32;
        let expires_at = sqlx::query(
            "INSERT INTO sessions (token_hash, device_id, expires_at)
             VALUES ($1, $2, now() + ($3 * interval '1 hour')) RETURNING expires_at",
        )
        .bind(token_hash(&token))
        .bind(device_id)
        .bind(ttl)
        .fetch_one(&self.pool)
        .await
        .map_err(internal)?
        .get("expires_at");
        sqlx::query("UPDATE devices SET last_seen_at = now() WHERE device_id = $1")
            .bind(device_id)
            .execute(&self.pool)
            .await
            .map_err(internal)?;

        Ok(Response::new(FinishAuthResponse {
            user_id: user_id.to_string(),
            device_id: device_id.to_string(),
            session_token: token,
            expires_at: Some(timestamp(expires_at)),
        }))
    }

    async fn resume_session(
        &self,
        request: Request<ResumeSessionRequest>,
    ) -> Result<Response<ResumeSessionResponse>, Status> {
        let r = request.into_inner();
        let device_id = parse_uuid("device_id", &r.device_id)?;
        let row = sqlx::query(
            "SELECT d.user_id, s.expires_at FROM sessions s JOIN devices d USING (device_id)
             WHERE s.token_hash = $1 AND s.device_id = $2 AND s.revoked_at IS NULL
               AND s.expires_at > now() AND d.revoked_at IS NULL",
        )
        .bind(token_hash(&r.session_token))
        .bind(device_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(internal)?
        .ok_or_else(|| Status::unauthenticated("session expired or revoked"))?;
        let user_id: Uuid = row.get("user_id");
        sqlx::query("UPDATE devices SET last_seen_at = now() WHERE device_id = $1")
            .bind(device_id)
            .execute(&self.pool)
            .await
            .map_err(internal)?;
        Ok(Response::new(ResumeSessionResponse {
            user_id: user_id.to_string(),
            device_id: device_id.to_string(),
            expires_at: Some(timestamp(row.get("expires_at"))),
        }))
    }

    async fn validate_session(
        &self,
        request: Request<ValidateSessionRequest>,
    ) -> Result<Response<ValidateSessionResponse>, Status> {
        let r = request.into_inner();
        let row = sqlx::query(
            "SELECT d.user_id, s.device_id FROM sessions s JOIN devices d USING (device_id)
             WHERE s.token_hash = $1 AND s.revoked_at IS NULL
               AND s.expires_at > now() AND d.revoked_at IS NULL",
        )
        .bind(token_hash(&r.session_token))
        .fetch_optional(&self.pool)
        .await
        .map_err(internal)?
        .ok_or_else(|| Status::unauthenticated("session expired or revoked"))?;
        let (user_id, device_id): (Uuid, Uuid) = (row.get("user_id"), row.get("device_id"));
        Ok(Response::new(ValidateSessionResponse {
            user_id: user_id.to_string(),
            device_id: device_id.to_string(),
        }))
    }

    async fn revoke_session(
        &self,
        request: Request<RevokeSessionRequest>,
    ) -> Result<Response<RevokeSessionResponse>, Status> {
        let r = request.into_inner();
        sqlx::query("UPDATE sessions SET revoked_at = now() WHERE token_hash = $1")
            .bind(token_hash(&r.session_token))
            .execute(&self.pool)
            .await
            .map_err(internal)?;
        Ok(Response::new(RevokeSessionResponse {}))
    }

    async fn lookup_user(
        &self,
        request: Request<LookupUserRequest>,
    ) -> Result<Response<LookupUserResponse>, Status> {
        let r = request.into_inner();
        let row = if r.username.is_empty() {
            let user_id = parse_uuid("user_id", &r.user_id)?;
            sqlx::query(
                "SELECT user_id, username FROM users WHERE user_id = $1 AND disabled_at IS NULL",
            )
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await
        } else {
            sqlx::query(
                "SELECT user_id, username FROM users WHERE username = $1 AND disabled_at IS NULL",
            )
            .bind(&r.username)
            .fetch_optional(&self.pool)
            .await
        }
        .map_err(internal)?
        .ok_or_else(|| Status::not_found("no such user"))?;
        let user_id: Uuid = row.get("user_id");
        Ok(Response::new(LookupUserResponse {
            user_id: user_id.to_string(),
            username: row.get("username"),
        }))
    }

    async fn list_devices(
        &self,
        request: Request<ListDevicesRequest>,
    ) -> Result<Response<ListDevicesResponse>, Status> {
        let user_id = parse_uuid("user_id", &request.into_inner().user_id)?;
        let rows = sqlx::query(
            "SELECT device_id, user_id, name, registration_id, identity_key, created_at, last_seen_at
             FROM devices WHERE user_id = $1 AND revoked_at IS NULL ORDER BY created_at",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(internal)?;
        let devices = rows
            .into_iter()
            .map(|row| {
                let (device_id, user_id): (Uuid, Uuid) = (row.get("device_id"), row.get("user_id"));
                let registration_id: i32 = row.get("registration_id");
                let created: chrono::DateTime<chrono::Utc> = row.get("created_at");
                let seen: Option<chrono::DateTime<chrono::Utc>> = row.get("last_seen_at");
                Device {
                    device_id: device_id.to_string(),
                    user_id: user_id.to_string(),
                    name: row.get("name"),
                    registration_id: registration_id as u32,
                    identity_key: row.get("identity_key"),
                    created_at: Some(timestamp(created)),
                    last_seen_at: seen.map(timestamp),
                }
            })
            .collect();
        Ok(Response::new(ListDevicesResponse { devices }))
    }

    async fn add_device(
        &self,
        _: Request<AddDeviceRequest>,
    ) -> Result<Response<AddDeviceResponse>, Status> {
        Err(not_implemented("identity.AddDevice"))
    }

    async fn delete_account(
        &self,
        request: Request<DeleteAccountRequest>,
    ) -> Result<Response<DeleteAccountResponse>, Status> {
        let user_id = parse_uuid("user_id", &request.into_inner().user_id)?;
        // devices, sessions and challenges go with it (ON DELETE CASCADE)
        let done = sqlx::query("DELETE FROM users WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await
            .map_err(internal)?;
        if done.rows_affected() == 0 {
            return Err(Status::not_found("no such user"));
        }
        tracing::info!(%user_id, "account deleted");
        Ok(Response::new(DeleteAccountResponse {}))
    }

    async fn remove_device(
        &self,
        request: Request<RemoveDeviceRequest>,
    ) -> Result<Response<RemoveDeviceResponse>, Status> {
        let r = request.into_inner();
        let (user_id, device_id) = (
            parse_uuid("user_id", &r.user_id)?,
            parse_uuid("device_id", &r.device_id)?,
        );
        let done = sqlx::query(
            "UPDATE devices SET revoked_at = now()
             WHERE device_id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(device_id)
        .bind(user_id)
        .execute(&self.pool)
        .await
        .map_err(internal)?;
        if done.rows_affected() == 0 {
            return Err(Status::not_found("no such device"));
        }
        sqlx::query(
            "UPDATE sessions SET revoked_at = now() WHERE device_id = $1 AND revoked_at IS NULL",
        )
        .bind(device_id)
        .execute(&self.pool)
        .await
        .map_err(internal)?;
        Ok(Response::new(RemoveDeviceResponse {}))
    }
}
