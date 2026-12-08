use std::collections::HashSet;

use conversations::{MIGRATOR, Service};
use proto::conversations::v1::{conversations_service_server::ConversationsService, *};
use tonic::{Code, Request};

const A: &str = "00000000-0000-4000-8000-00000000000a";
const B: &str = "00000000-0000-4000-8000-00000000000b";
const C: &str = "00000000-0000-4000-8000-00000000000c";

async fn setup() -> Option<Service> {
    Some(Service::new(common::testdb::fresh(&MIGRATOR).await?))
}

macro_rules! db {
    () => {
        match setup().await {
            Some(v) => v,
            None => return,
        }
    };
}

fn direct(user: &str, peer: &str) -> Request<GetOrCreateDirectRequest> {
    Request::new(GetOrCreateDirectRequest {
        user_id: user.into(),
        peer_user_id: peer.into(),
    })
}

#[tokio::test]
async fn concurrent_opens_from_both_sides_make_one_conversation() {
    let svc = db!();
    let tasks: Vec<_> = (0..20)
        .map(|i| {
            let svc = svc.clone();
            let (u, p) = if i % 2 == 0 { (A, B) } else { (B, A) };
            tokio::spawn(async move {
                svc.get_or_create_direct(direct(u, p))
                    .await
                    .unwrap()
                    .into_inner()
            })
        })
        .collect();
    let mut ids = HashSet::new();
    for t in tasks {
        let c = t.await.unwrap().conversation.unwrap();
        assert_eq!(c.kind, ConversationKind::Direct as i32);
        assert_eq!(
            c.member_user_ids.iter().collect::<HashSet<_>>(),
            [A, B]
                .iter()
                .map(|s| s.to_string())
                .collect::<HashSet<_>>()
                .iter()
                .collect()
        );
        ids.insert(c.conversation_id);
    }
    assert_eq!(ids.len(), 1);
}

#[tokio::test]
async fn membership_queries_and_leave_all() {
    let svc = db!();
    let ab = svc
        .get_or_create_direct(direct(A, B))
        .await
        .unwrap()
        .into_inner()
        .conversation
        .unwrap()
        .conversation_id;
    let ac = svc
        .get_or_create_direct(direct(A, C))
        .await
        .unwrap()
        .into_inner()
        .conversation
        .unwrap()
        .conversation_id;

    let mine = svc
        .list_conversations(Request::new(ListConversationsRequest { user_id: A.into() }))
        .await
        .unwrap()
        .into_inner()
        .conversations;
    assert_eq!(mine.len(), 2);
    let bs = svc
        .list_conversations(Request::new(ListConversationsRequest { user_id: B.into() }))
        .await
        .unwrap()
        .into_inner()
        .conversations;
    assert_eq!(bs.len(), 1, "B never sees A's conversation with C");

    let is = |c: &str, u: &str| {
        svc.is_member(Request::new(IsMemberRequest {
            conversation_id: c.into(),
            user_id: u.into(),
        }))
    };
    assert!(is(&ab, B).await.unwrap().into_inner().is_member);
    assert!(!is(&ab, C).await.unwrap().into_inner().is_member);
    assert!(!is(&ac, B).await.unwrap().into_inner().is_member);

    svc.leave_all(Request::new(LeaveAllRequest { user_id: A.into() }))
        .await
        .unwrap();
    assert!(!is(&ab, A).await.unwrap().into_inner().is_member);
    let members = svc
        .list_members(Request::new(ListMembersRequest {
            conversation_id: ab,
        }))
        .await
        .unwrap()
        .into_inner()
        .user_ids;
    assert_eq!(members, vec![B.to_string()]);
}

#[tokio::test]
async fn invalid_requests_are_rejected() {
    let svc = db!();
    assert_eq!(
        svc.get_or_create_direct(direct(A, A))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    assert_eq!(
        svc.get_or_create_direct(direct(A, "nope"))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    let missing = svc
        .get_conversation(Request::new(GetConversationRequest {
            conversation_id: C.into(),
        }))
        .await
        .unwrap_err();
    assert_eq!(missing.code(), Code::NotFound);
    let group = svc
        .create_group(Request::new(CreateGroupRequest {
            creator_user_id: A.into(),
            member_user_ids: vec![B.into()],
        }))
        .await
        .unwrap_err();
    assert_eq!(group.code(), Code::Unimplemented);
}
