//! Per-device mailboxes of ciphertext. `main.rs` serves it; the database tests in `tests/` call it directly.

use std::collections::HashSet;

use common::{
    convert::{parse_uuid, timestamp},
    db::PgPool,
    limits::Limits,
    status::internal,
};
use proto::{
    common::v1::{Envelope, EnvelopeType},
    messaging::v1::{messaging_service_server::MessagingService, *},
};
use sqlx::{Row, postgres::PgRow};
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

const COLUMNS: &str = "message_id, client_message_id, conversation_id, server_seq, created_at,
    recipient_device_id, envelope_type, ciphertext, sender_user_id, sender_device_id, sealed_sender";

fn to_envelope(row: &PgRow) -> Envelope {
    let uuid = |col: &str| row.get::<Uuid, _>(col).to_string();
    let opt_uuid = |col: &str| {
        row.get::<Option<Uuid>, _>(col)
            .map(|u| u.to_string())
            .unwrap_or_default()
    };
    let seq: i64 = row.get("server_seq");
    let kind: i16 = row.get("envelope_type");
    Envelope {
        message_id: uuid("message_id"),
        client_message_id: uuid("client_message_id"),
        conversation_id: uuid("conversation_id"),
        server_seq: seq as u64,
        server_time: Some(timestamp(row.get("created_at"))),
        recipient_device_id: uuid("recipient_device_id"),
        r#type: i32::from(kind),
        ciphertext: row.get("ciphertext"),
        sender_user_id: opt_uuid("sender_user_id"),
        sender_device_id: opt_uuid("sender_device_id"),
        sealed_sender: row
            .get::<Option<Vec<u8>>, _>("sealed_sender")
            .unwrap_or_default(),
    }
}

#[tonic::async_trait]
impl MessagingService for Service {
    async fn submit_message(
        &self,
        request: Request<SubmitMessageRequest>,
    ) -> Result<Response<SubmitMessageResponse>, Status> {
        let r = request.into_inner();
        let limits = Limits::get();
        let sender_user = parse_uuid("sender_user_id", &r.sender_user_id)?;
        let sender_device = parse_uuid("sender_device_id", &r.sender_device_id)?;
        let conversation = parse_uuid("conversation_id", &r.conversation_id)?;
        let client_message_id = parse_uuid("client_message_id", &r.client_message_id)?;

        if r.envelopes.is_empty() || r.envelopes.len() > limits.messages.max_envelopes_per_message {
            return Err(Status::invalid_argument("wrong number of envelopes"));
        }
        let mut targets = HashSet::new();
        let mut parsed = Vec::with_capacity(r.envelopes.len());
        for env in &r.envelopes {
            let device = parse_uuid("recipient_device_id", &env.recipient_device_id)?;
            if !targets.insert(device) {
                return Err(Status::invalid_argument("duplicate recipient device"));
            }
            if env.ciphertext.is_empty() {
                return Err(Status::invalid_argument("empty ciphertext"));
            }
            if env.ciphertext.len() > limits.messages.max_envelope_bytes {
                return Err(Status::out_of_range(
                    "ciphertext exceeds the envelope limit",
                ));
            }
            let kind = EnvelopeType::try_from(env.r#type).unwrap_or(EnvelopeType::Unspecified);
            if !matches!(kind, EnvelopeType::PrekeyMessage | EnvelopeType::Message) {
                return Err(Status::invalid_argument("unsupported envelope type"));
            }
            if !env.sealed_sender.is_empty() {
                return Err(Status::invalid_argument(
                    "sealed sender is not supported yet",
                ));
            }
            parsed.push((device, kind as i16, &env.ciphertext));
        }

        // Retry of a message we already stored: return it again instead of duplicating.
        let prior = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM mailbox
             WHERE sender_device_id = $1 AND conversation_id = $2 AND client_message_id = $3"
        )))
        .bind(sender_device)
        .bind(conversation)
        .bind(client_message_id)
        .fetch_all(&self.pool)
        .await
        .map_err(internal)?;
        if let Some(first) = prior.first() {
            let first = to_envelope(first);
            return Ok(Response::new(SubmitMessageResponse {
                message_id: first.message_id,
                server_seq: first.server_seq,
                server_time: first.server_time,
                deliveries: prior.iter().map(to_envelope).collect(),
            }));
        }

        let message_id = Uuid::now_v7();
        let mut tx = self.pool.begin().await.map_err(internal)?;
        let seq: i64 = sqlx::query(
            "INSERT INTO conversation_seq (conversation_id, last_seq) VALUES ($1, 1)
             ON CONFLICT (conversation_id) DO UPDATE SET last_seq = conversation_seq.last_seq + 1
             RETURNING last_seq",
        )
        .bind(conversation)
        .fetch_one(&mut *tx)
        .await
        .map_err(internal)?
        .get("last_seq");

        let mut deliveries = Vec::with_capacity(parsed.len());
        for (device, kind, ciphertext) in parsed {
            let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO mailbox (message_id, recipient_device_id, conversation_id, server_seq,
                     client_message_id, sender_user_id, sender_device_id, envelope_type, ciphertext)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                 RETURNING {COLUMNS}"
            )))
            .bind(message_id)
            .bind(device)
            .bind(conversation)
            .bind(seq)
            .bind(client_message_id)
            .bind(sender_user)
            .bind(sender_device)
            .bind(kind)
            .bind(ciphertext)
            .fetch_one(&mut *tx)
            .await
            .map_err(internal)?;
            deliveries.push(to_envelope(&row));
        }
        tx.commit().await.map_err(internal)?;

        Ok(Response::new(SubmitMessageResponse {
            message_id: message_id.to_string(),
            server_seq: seq as u64,
            server_time: deliveries[0].server_time,
            deliveries,
        }))
    }

    async fn fetch_pending(
        &self,
        request: Request<FetchPendingRequest>,
    ) -> Result<Response<FetchPendingResponse>, Status> {
        let r = request.into_inner();
        let device = parse_uuid("device_id", &r.device_id)?;
        let after = if r.after_message_id.is_empty() {
            Uuid::nil()
        } else {
            parse_uuid("after_message_id", &r.after_message_id)?
        };
        let page = match r.limit {
            0 => Limits::get().mailbox.fetch_page_size,
            n => n.min(500),
        } as i64;

        // message_id is a UUIDv7, so ordering by it is chronological. It also
        // keeps the cursor valid when earlier rows were acked and deleted.
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM mailbox
             WHERE recipient_device_id = $1 AND message_id > $2
             ORDER BY message_id LIMIT $3"
        )))
        .bind(device)
        .bind(after)
        .bind(page + 1)
        .fetch_all(&self.pool)
        .await
        .map_err(internal)?;
        let has_more = rows.len() as i64 > page;
        let envelopes = rows.iter().take(page as usize).map(to_envelope).collect();
        Ok(Response::new(FetchPendingResponse {
            envelopes,
            has_more,
        }))
    }

    async fn purge_device(
        &self,
        request: Request<PurgeDeviceRequest>,
    ) -> Result<Response<PurgeDeviceResponse>, Status> {
        let device = parse_uuid("device_id", &request.into_inner().device_id)?;
        let done = sqlx::query("DELETE FROM mailbox WHERE recipient_device_id = $1")
            .bind(device)
            .execute(&self.pool)
            .await
            .map_err(internal)?;
        Ok(Response::new(PurgeDeviceResponse {
            deleted: done.rows_affected() as u32,
        }))
    }

    async fn ack(&self, request: Request<AckRequest>) -> Result<Response<AckResponse>, Status> {
        let r = request.into_inner();
        let device = parse_uuid("device_id", &r.device_id)?;
        let ids = r
            .message_ids
            .iter()
            .map(|id| parse_uuid("message_id", id))
            .collect::<Result<Vec<_>, _>>()?;
        let done = sqlx::query(
            "DELETE FROM mailbox WHERE recipient_device_id = $1 AND message_id = ANY($2)",
        )
        .bind(device)
        .bind(&ids)
        .execute(&self.pool)
        .await
        .map_err(internal)?;
        Ok(Response::new(AckResponse {
            deleted: done.rows_affected() as u32,
        }))
    }
}

/// Deletes mailbox rows whose 30-day TTL has passed. Returns how many went.
pub async fn purge_expired(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM mailbox WHERE expires_at < now()")
        .execute(pool)
        .await?;
    Ok(done.rows_affected())
}
