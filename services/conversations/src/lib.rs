//! Conversation membership. `main.rs` serves it; the database tests in `tests/` call it directly.

use common::{
    convert::{parse_uuid, timestamp},
    db::PgPool,
    status::{internal, not_implemented},
};
use proto::conversations::v1::{conversations_service_server::ConversationsService, *};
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

const SELECT_CONVERSATIONS: &str = "
    SELECT c.conversation_id, c.kind, c.created_at,
           array_agg(m.user_id ORDER BY m.joined_at, m.user_id) FILTER (WHERE m.left_at IS NULL) AS members
    FROM conversations c JOIN members m USING (conversation_id)";

fn to_conversation(row: &sqlx::postgres::PgRow) -> Conversation {
    let id: Uuid = row.get("conversation_id");
    let kind: String = row.get("kind");
    let members: Option<Vec<Uuid>> = row.get("members");
    Conversation {
        conversation_id: id.to_string(),
        kind: if kind == "group" {
            ConversationKind::Group as i32
        } else {
            ConversationKind::Direct as i32
        },
        created_at: Some(timestamp(row.get("created_at"))),
        member_user_ids: members
            .unwrap_or_default()
            .iter()
            .map(Uuid::to_string)
            .collect(),
    }
}

impl Service {
    async fn load(&self, id: Uuid) -> Result<Conversation, Status> {
        let sql = format!(
            "{SELECT_CONVERSATIONS} WHERE c.conversation_id = $1 GROUP BY c.conversation_id"
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(internal)?
            .ok_or_else(|| Status::not_found("no such conversation"))?;
        Ok(to_conversation(&row))
    }
}

#[tonic::async_trait]
impl ConversationsService for Service {
    async fn get_or_create_direct(
        &self,
        request: Request<GetOrCreateDirectRequest>,
    ) -> Result<Response<GetOrCreateDirectResponse>, Status> {
        let r = request.into_inner();
        let (a, b) = (
            parse_uuid("user_id", &r.user_id)?,
            parse_uuid("peer_user_id", &r.peer_user_id)?,
        );
        if a == b {
            return Err(Status::invalid_argument(
                "cannot start a conversation with yourself",
            ));
        }
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };

        let mut tx = self.pool.begin().await.map_err(internal)?;
        // Serialise concurrent creators of the same pair.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("{lo}:{hi}"))
            .execute(&mut *tx)
            .await
            .map_err(internal)?;
        let existing = sqlx::query(
            "SELECT conversation_id FROM direct_pairs WHERE user_lo = $1 AND user_hi = $2",
        )
        .bind(lo)
        .bind(hi)
        .fetch_optional(&mut *tx)
        .await
        .map_err(internal)?;
        let id: Uuid = match existing {
            Some(row) => row.get("conversation_id"),
            None => {
                let id: Uuid = sqlx::query(
                    "INSERT INTO conversations (kind, created_by) VALUES ('direct', $1) RETURNING conversation_id",
                )
                .bind(a)
                .fetch_one(&mut *tx)
                .await
                .map_err(internal)?
                .get("conversation_id");
                for user in [a, b] {
                    sqlx::query("INSERT INTO members (conversation_id, user_id) VALUES ($1, $2)")
                        .bind(id)
                        .bind(user)
                        .execute(&mut *tx)
                        .await
                        .map_err(internal)?;
                }
                sqlx::query("INSERT INTO direct_pairs (user_lo, user_hi, conversation_id) VALUES ($1, $2, $3)")
                    .bind(lo)
                    .bind(hi)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(internal)?;
                id
            }
        };
        tx.commit().await.map_err(internal)?;
        Ok(Response::new(GetOrCreateDirectResponse {
            conversation: Some(self.load(id).await?),
        }))
    }

    async fn get_conversation(
        &self,
        request: Request<GetConversationRequest>,
    ) -> Result<Response<GetConversationResponse>, Status> {
        let id = parse_uuid("conversation_id", &request.into_inner().conversation_id)?;
        Ok(Response::new(GetConversationResponse {
            conversation: Some(self.load(id).await?),
        }))
    }

    async fn list_conversations(
        &self,
        request: Request<ListConversationsRequest>,
    ) -> Result<Response<ListConversationsResponse>, Status> {
        let user = parse_uuid("user_id", &request.into_inner().user_id)?;
        let sql = format!(
            "{SELECT_CONVERSATIONS}
             WHERE c.conversation_id IN (SELECT conversation_id FROM members WHERE user_id = $1 AND left_at IS NULL)
             GROUP BY c.conversation_id ORDER BY c.created_at"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(user)
            .fetch_all(&self.pool)
            .await
            .map_err(internal)?;
        Ok(Response::new(ListConversationsResponse {
            conversations: rows.iter().map(to_conversation).collect(),
        }))
    }

    async fn list_members(
        &self,
        request: Request<ListMembersRequest>,
    ) -> Result<Response<ListMembersResponse>, Status> {
        let id = parse_uuid("conversation_id", &request.into_inner().conversation_id)?;
        let rows = sqlx::query(
            "SELECT user_id FROM members WHERE conversation_id = $1 AND left_at IS NULL",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(internal)?;
        let user_ids = rows
            .iter()
            .map(|r| r.get::<Uuid, _>("user_id").to_string())
            .collect();
        Ok(Response::new(ListMembersResponse { user_ids }))
    }

    async fn is_member(
        &self,
        request: Request<IsMemberRequest>,
    ) -> Result<Response<IsMemberResponse>, Status> {
        let r = request.into_inner();
        let (c, u) = (
            parse_uuid("conversation_id", &r.conversation_id)?,
            parse_uuid("user_id", &r.user_id)?,
        );
        let found = sqlx::query(
            "SELECT 1 FROM members WHERE conversation_id = $1 AND user_id = $2 AND left_at IS NULL",
        )
        .bind(c)
        .bind(u)
        .fetch_optional(&self.pool)
        .await
        .map_err(internal)?;
        Ok(Response::new(IsMemberResponse {
            is_member: found.is_some(),
        }))
    }

    async fn leave_all(
        &self,
        request: Request<LeaveAllRequest>,
    ) -> Result<Response<LeaveAllResponse>, Status> {
        let user = parse_uuid("user_id", &request.into_inner().user_id)?;
        sqlx::query("UPDATE members SET left_at = now() WHERE user_id = $1 AND left_at IS NULL")
            .bind(user)
            .execute(&self.pool)
            .await
            .map_err(internal)?;
        Ok(Response::new(LeaveAllResponse {}))
    }

    // ---- reserved for groups -------------------------------------------------

    async fn create_group(
        &self,
        _: Request<CreateGroupRequest>,
    ) -> Result<Response<CreateGroupResponse>, Status> {
        Err(not_implemented("conversations.CreateGroup"))
    }

    async fn add_member(
        &self,
        _: Request<AddMemberRequest>,
    ) -> Result<Response<AddMemberResponse>, Status> {
        Err(not_implemented("conversations.AddMember"))
    }

    async fn remove_member(
        &self,
        _: Request<RemoveMemberRequest>,
    ) -> Result<Response<RemoveMemberResponse>, Status> {
        Err(not_implemented("conversations.RemoveMember"))
    }
}
