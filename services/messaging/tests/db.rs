use std::collections::BTreeSet;

use messaging::{MIGRATOR, Service, purge_expired};
use proto::{
    common::v1::{DeviceEnvelope, EnvelopeType},
    messaging::v1::{messaging_service_server::MessagingService, *},
};
use sqlx::PgPool;
use tonic::{Code, Request};

const CONV: &str = "00000000-0000-4000-8000-0000000000c0";
const SENDER: &str = "00000000-0000-4000-8000-00000000000a";
const SENDER_DEV: &str = "00000000-0000-4000-8000-0000000000aa";
const PEER: &str = "00000000-0000-4000-8000-00000000000b";
const PEER_DEV: &str = "00000000-0000-4000-8000-0000000000bb";
const PEER_DEV2: &str = "00000000-0000-4000-8000-0000000000bc";

async fn setup() -> Option<(Service, PgPool)> {
    let pool = common::testdb::fresh(&MIGRATOR).await?;
    Some((Service::new(pool.clone()), pool))
}

macro_rules! db {
    () => {
        match setup().await {
            Some(v) => v,
            None => return,
        }
    };
}

fn envelope(device: &str) -> DeviceEnvelope {
    DeviceEnvelope {
        recipient_user_id: PEER.into(),
        recipient_device_id: device.into(),
        r#type: EnvelopeType::Message as i32,
        ciphertext: vec![7; 48],
        sealed_sender: Vec::new(),
    }
}

fn submit(client_message_id: &str, devices: &[&str]) -> Request<SubmitMessageRequest> {
    Request::new(SubmitMessageRequest {
        sender_user_id: SENDER.into(),
        sender_device_id: SENDER_DEV.into(),
        conversation_id: CONV.into(),
        client_message_id: client_message_id.into(),
        envelopes: devices.iter().map(|d| envelope(d)).collect(),
    })
}

fn cmid(i: u32) -> String {
    format!("00000000-0000-4000-9000-{i:012}")
}

#[tokio::test]
async fn concurrent_submits_get_gap_free_sequence_numbers() {
    let (svc, _) = db!();
    let tasks: Vec<_> = (0..50)
        .map(|i| {
            let svc = svc.clone();
            tokio::spawn(async move {
                svc.submit_message(submit(&cmid(i), &[PEER_DEV]))
                    .await
                    .unwrap()
                    .into_inner()
            })
        })
        .collect();
    let mut seqs = BTreeSet::new();
    for t in tasks {
        seqs.insert(t.await.unwrap().server_seq);
    }
    assert_eq!(seqs, (1..=50).collect());
}

#[tokio::test]
async fn retries_are_idempotent_and_fan_out_per_device() {
    let (svc, pool) = db!();
    let first = svc
        .submit_message(submit(&cmid(1), &[PEER_DEV, PEER_DEV2]))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(first.deliveries.len(), 2);
    assert!(
        first
            .deliveries
            .iter()
            .all(|d| d.message_id == first.message_id && d.sender_user_id == SENDER)
    );
    let again = svc
        .submit_message(submit(&cmid(1), &[PEER_DEV, PEER_DEV2]))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(again.message_id, first.message_id);
    assert_eq!(again.server_seq, first.server_seq);
    let rows: (i64,) = sqlx::query_as("SELECT count(*) FROM mailbox")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows.0, 2);
    let next = svc
        .submit_message(submit(&cmid(2), &[PEER_DEV]))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        next.server_seq,
        first.server_seq + 1,
        "a retry never burns a sequence number"
    );
}

#[tokio::test]
async fn pending_pages_survive_acks_and_acks_are_per_device() {
    let (svc, _) = db!();
    for i in 0..5 {
        svc.submit_message(submit(&cmid(i), &[PEER_DEV]))
            .await
            .unwrap();
    }
    let page = |after: String| {
        svc.fetch_pending(Request::new(FetchPendingRequest {
            device_id: PEER_DEV.into(),
            after_message_id: after,
            limit: 2,
        }))
    };
    let p1 = page(String::new()).await.unwrap().into_inner();
    assert_eq!(p1.envelopes.len(), 2);
    assert!(p1.has_more);
    let ids: Vec<_> = p1.envelopes.iter().map(|e| e.message_id.clone()).collect();

    // another device can't ack someone else's mail
    let stolen = svc
        .ack(Request::new(AckRequest {
            device_id: SENDER_DEV.into(),
            message_ids: ids.clone(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(stolen.deleted, 0);

    // acking the page deletes the cursor row; paging on from it still works
    let acked = svc
        .ack(Request::new(AckRequest {
            device_id: PEER_DEV.into(),
            message_ids: ids.clone(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(acked.deleted, 2);
    let p2 = page(ids[1].clone()).await.unwrap().into_inner();
    assert_eq!(p2.envelopes.len(), 2);
    let p3 = page(p2.envelopes[1].message_id.clone())
        .await
        .unwrap()
        .into_inner();
    assert_eq!(p3.envelopes.len(), 1);
    assert!(!p3.has_more);
    let seqs: Vec<u64> = p2
        .envelopes
        .iter()
        .chain(&p3.envelopes)
        .map(|e| e.server_seq)
        .collect();
    assert_eq!(seqs, vec![3, 4, 5]);
}

#[tokio::test]
async fn invalid_submissions_are_rejected() {
    let (svc, _) = db!();
    let mut big = submit(&cmid(1), &[PEER_DEV]);
    big.get_mut().envelopes[0].ciphertext = vec![0; 65537];
    assert_eq!(
        svc.submit_message(big).await.unwrap_err().code(),
        Code::OutOfRange
    );

    let mut sealed = submit(&cmid(1), &[PEER_DEV]);
    sealed.get_mut().envelopes[0].sealed_sender = vec![1];
    assert_eq!(
        svc.submit_message(sealed).await.unwrap_err().code(),
        Code::InvalidArgument
    );

    let mut kind = submit(&cmid(1), &[PEER_DEV]);
    kind.get_mut().envelopes[0].r#type = EnvelopeType::SealedSender as i32;
    assert_eq!(
        svc.submit_message(kind).await.unwrap_err().code(),
        Code::InvalidArgument
    );

    let dup = submit(&cmid(1), &[PEER_DEV, PEER_DEV]);
    assert_eq!(
        svc.submit_message(dup).await.unwrap_err().code(),
        Code::InvalidArgument
    );

    let none = submit(&cmid(1), &[]);
    assert_eq!(
        svc.submit_message(none).await.unwrap_err().code(),
        Code::InvalidArgument
    );

    let mut empty = submit(&cmid(1), &[PEER_DEV]);
    empty.get_mut().envelopes[0].ciphertext.clear();
    assert_eq!(
        svc.submit_message(empty).await.unwrap_err().code(),
        Code::InvalidArgument
    );

    let bad_id = submit("not-a-uuid", &[PEER_DEV]);
    assert_eq!(
        svc.submit_message(bad_id).await.unwrap_err().code(),
        Code::InvalidArgument
    );
}

#[tokio::test]
async fn expiry_and_device_purge() {
    let (svc, pool) = db!();
    svc.submit_message(submit(&cmid(1), &[PEER_DEV, PEER_DEV2]))
        .await
        .unwrap();
    assert_eq!(purge_expired(&pool).await.unwrap(), 0);
    sqlx::query("UPDATE mailbox SET expires_at = now() - interval '1 second' WHERE recipient_device_id = $1::uuid")
        .bind(PEER_DEV)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(purge_expired(&pool).await.unwrap(), 1);
    let purged = svc
        .purge_device(Request::new(PurgeDeviceRequest {
            device_id: PEER_DEV2.into(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(purged.deleted, 1);
}
