use std::collections::HashSet;

use keys::{MIGRATOR, Service};
use proto::{
    common::v1::{OneTimePrekey, SignedPrekey},
    keys::v1::{keys_service_server::KeysService, *},
};
use sqlx::PgPool;
use tonic::{Code, Request};

const DEVICE: &str = "00000000-0000-4000-8000-0000000000d1";
const USER: &str = "00000000-0000-4000-8000-0000000000a1";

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

fn signed(id: u32) -> SignedPrekey {
    SignedPrekey {
        key_id: id,
        public_key: vec![id as u8; 32],
        signature: vec![1; 64],
    }
}

fn upload(spk: u32, otps: std::ops::Range<u32>) -> UploadPrekeysRequest {
    UploadPrekeysRequest {
        user_id: USER.into(),
        device_id: DEVICE.into(),
        signed_prekey: Some(signed(spk)),
        one_time_prekeys: otps
            .map(|i| OneTimePrekey {
                key_id: i,
                public_key: vec![9; 32],
            })
            .collect(),
    }
}

fn fetch_req() -> FetchPrekeyBundlesRequest {
    FetchPrekeyBundlesRequest {
        target_user_id: USER.into(),
        requester_user_id: "00000000-0000-4000-8000-0000000000b2".into(),
        devices: vec![DeviceIdentity {
            device_id: DEVICE.into(),
            registration_id: 5,
            identity_key: vec![3; 32],
        }],
    }
}

#[tokio::test]
async fn upload_then_fetch_consumes_one_key_per_bundle() {
    let (svc, _) = db!();
    let r = svc
        .upload_prekeys(Request::new(upload(1, 1..4)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(r.one_time_prekeys_remaining, 3);

    let b = svc
        .fetch_prekey_bundles(Request::new(fetch_req()))
        .await
        .unwrap()
        .into_inner()
        .bundles;
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].identity_key, vec![3; 32]);
    assert_eq!(b[0].registration_id, 5);
    assert_eq!(b[0].signed_prekey.as_ref().unwrap().key_id, 1);
    assert!(b[0].one_time_prekey.is_some());

    let left = svc
        .count_one_time_prekeys(Request::new(CountOneTimePrekeysRequest {
            device_id: DEVICE.into(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(left.remaining, 2);
}

#[tokio::test]
async fn concurrent_fetches_never_hand_out_a_key_twice() {
    let (svc, _) = db!();
    svc.upload_prekeys(Request::new(upload(1, 0..10)))
        .await
        .unwrap();
    let tasks: Vec<_> = (0..30)
        .map(|_| {
            let svc = svc.clone();
            tokio::spawn(async move {
                svc.fetch_prekey_bundles(Request::new(fetch_req()))
                    .await
                    .unwrap()
                    .into_inner()
            })
        })
        .collect();
    let mut handed = Vec::new();
    for t in tasks {
        let bundles = t.await.unwrap().bundles;
        assert_eq!(
            bundles.len(),
            1,
            "a device without one-time keys still gets a bundle"
        );
        if let Some(k) = &bundles[0].one_time_prekey {
            handed.push(k.key_id);
        }
    }
    assert_eq!(handed.len(), 10);
    assert_eq!(handed.iter().collect::<HashSet<_>>().len(), 10);
}

#[tokio::test]
async fn one_active_signed_prekey() {
    let (svc, pool) = db!();
    svc.upload_prekeys(Request::new(upload(1, 0..0)))
        .await
        .unwrap();
    svc.upload_prekeys(Request::new(upload(2, 0..0)))
        .await
        .unwrap();
    let active: Vec<(i32,)> = sqlx::query_as("SELECT key_id FROM signed_prekeys WHERE active")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(active, vec![(2,)]);
    svc.upload_prekeys(Request::new(upload(1, 0..0)))
        .await
        .unwrap();
    let active: Vec<(i32,)> = sqlx::query_as("SELECT key_id FROM signed_prekeys WHERE active")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(active, vec![(1,)]);
}

#[tokio::test]
async fn bad_uploads_are_rejected() {
    let (svc, _) = db!();
    let too_many = upload(1, 0..101);
    assert_eq!(
        svc.upload_prekeys(Request::new(too_many))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );

    let mut short = upload(1, 0..1);
    short.one_time_prekeys[0].public_key.pop();
    assert_eq!(
        svc.upload_prekeys(Request::new(short))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );

    let mut no_sig = upload(1, 0..1);
    no_sig.signed_prekey.as_mut().unwrap().signature.clear();
    assert_eq!(
        svc.upload_prekeys(Request::new(no_sig))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );

    let mut missing = upload(1, 0..1);
    missing.signed_prekey = None;
    assert_eq!(
        svc.upload_prekeys(Request::new(missing))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );

    let mut bad_device = upload(1, 0..1);
    bad_device.device_id = "not-a-uuid".into();
    assert_eq!(
        svc.upload_prekeys(Request::new(bad_device))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
}

#[tokio::test]
async fn devices_without_keys_are_skipped_and_deletion_clears_keys() {
    let (svc, _) = db!();
    assert!(
        svc.fetch_prekey_bundles(Request::new(fetch_req()))
            .await
            .unwrap()
            .into_inner()
            .bundles
            .is_empty()
    );
    svc.upload_prekeys(Request::new(upload(1, 0..5)))
        .await
        .unwrap();
    svc.delete_device_keys(Request::new(DeleteDeviceKeysRequest {
        device_id: DEVICE.into(),
    }))
    .await
    .unwrap();
    assert!(
        svc.fetch_prekey_bundles(Request::new(fetch_req()))
            .await
            .unwrap()
            .into_inner()
            .bundles
            .is_empty()
    );
}
