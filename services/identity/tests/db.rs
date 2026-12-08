use ed25519_dalek::{Signer, SigningKey};
use identity::{MIGRATOR, Service};
use proto::identity::v1::{identity_service_server::IdentityService, *};
use rand_core::OsRng;
use sqlx::PgPool;
use tonic::{Code, Request};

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

fn register_req(key: &SigningKey, name: &str) -> RegisterAccountRequest {
    let proof = key.sign(&[b"peerku-register-v1\0".as_slice(), name.as_bytes()].concat());
    RegisterAccountRequest {
        username: name.into(),
        device_name: "laptop".into(),
        registration_id: 7,
        identity_key: key.verifying_key().to_bytes().to_vec(),
        proof_of_possession: proof.to_bytes().to_vec(),
    }
}

fn auth_sig(key: &SigningKey, challenge_id: &str, nonce: &[u8]) -> Vec<u8> {
    let msg = [
        b"peerku-auth-v1\0".as_slice(),
        challenge_id.as_bytes(),
        b"\0",
        nonce,
    ]
    .concat();
    key.sign(&msg).to_bytes().to_vec()
}

async fn register(svc: &Service, name: &str) -> (SigningKey, RegisterAccountResponse) {
    let key = SigningKey::generate(&mut OsRng);
    let out = svc
        .register_account(Request::new(register_req(&key, name)))
        .await
        .unwrap()
        .into_inner();
    (key, out)
}

async fn login(svc: &Service, key: &SigningKey, name: &str, device: &str) -> FinishAuthResponse {
    let c = svc
        .begin_auth(Request::new(BeginAuthRequest {
            username: name.into(),
            device_id: device.into(),
        }))
        .await
        .unwrap()
        .into_inner();
    let signature = auth_sig(key, &c.challenge_id, &c.nonce);
    svc.finish_auth(Request::new(FinishAuthRequest {
        challenge_id: c.challenge_id,
        signature,
    }))
    .await
    .unwrap()
    .into_inner()
}

#[tokio::test]
async fn register_login_resume_and_revoke() {
    let (svc, _) = db!();
    let (key, acct) = register(&svc, "alice").await;
    let session = login(&svc, &key, "alice", &acct.device_id).await;
    assert_eq!(session.user_id, acct.user_id);
    assert_eq!(session.session_token.len(), 64);

    let resumed = svc
        .resume_session(Request::new(ResumeSessionRequest {
            session_token: session.session_token.clone(),
            device_id: acct.device_id.clone(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(resumed.user_id, acct.user_id);

    // a token only works for the device it was issued to
    let other = svc
        .resume_session(Request::new(ResumeSessionRequest {
            session_token: session.session_token.clone(),
            device_id: uuid_string(),
        }))
        .await
        .unwrap_err();
    assert_eq!(other.code(), Code::Unauthenticated);

    svc.revoke_session(Request::new(RevokeSessionRequest {
        session_token: session.session_token.clone(),
    }))
    .await
    .unwrap();
    let gone = svc
        .validate_session(Request::new(ValidateSessionRequest {
            session_token: session.session_token,
        }))
        .await
        .unwrap_err();
    assert_eq!(gone.code(), Code::Unauthenticated);
}

fn uuid_string() -> String {
    "00000000-0000-4000-8000-000000000001".into()
}

#[tokio::test]
async fn challenges_are_single_use_and_signatures_checked() {
    let (svc, _) = db!();
    let (key, acct) = register(&svc, "bob").await;
    let c = svc
        .begin_auth(Request::new(BeginAuthRequest {
            username: "bob".into(),
            device_id: acct.device_id.clone(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(c.nonce.len(), 32);

    // a wrong signature fails and burns the challenge
    let impostor = SigningKey::generate(&mut OsRng);
    let bad = svc
        .finish_auth(Request::new(FinishAuthRequest {
            challenge_id: c.challenge_id.clone(),
            signature: auth_sig(&impostor, &c.challenge_id, &c.nonce),
        }))
        .await
        .unwrap_err();
    assert_eq!(bad.code(), Code::Unauthenticated);
    let replay = svc
        .finish_auth(Request::new(FinishAuthRequest {
            challenge_id: c.challenge_id.clone(),
            signature: auth_sig(&key, &c.challenge_id, &c.nonce),
        }))
        .await
        .unwrap_err();
    assert_eq!(replay.code(), Code::Unauthenticated);

    // a good login works once, then the same challenge is spent
    let c = svc
        .begin_auth(Request::new(BeginAuthRequest {
            username: "bob".into(),
            device_id: acct.device_id.clone(),
        }))
        .await
        .unwrap()
        .into_inner();
    let sig = auth_sig(&key, &c.challenge_id, &c.nonce);
    svc.finish_auth(Request::new(FinishAuthRequest {
        challenge_id: c.challenge_id.clone(),
        signature: sig.clone(),
    }))
    .await
    .unwrap();
    let again = svc
        .finish_auth(Request::new(FinishAuthRequest {
            challenge_id: c.challenge_id,
            signature: sig,
        }))
        .await
        .unwrap_err();
    assert_eq!(again.code(), Code::Unauthenticated);
}

#[tokio::test]
async fn expired_challenge_is_refused() {
    let (svc, pool) = db!();
    let (key, acct) = register(&svc, "carol").await;
    let c = svc
        .begin_auth(Request::new(BeginAuthRequest {
            username: "carol".into(),
            device_id: acct.device_id,
        }))
        .await
        .unwrap()
        .into_inner();
    sqlx::query("UPDATE auth_challenges SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    let err = svc
        .finish_auth(Request::new(FinishAuthRequest {
            challenge_id: c.challenge_id.clone(),
            signature: auth_sig(&key, &c.challenge_id, &c.nonce),
        }))
        .await
        .unwrap_err();
    assert_eq!(err.code(), Code::Unauthenticated);
}

#[tokio::test]
async fn bad_registrations_are_rejected() {
    let (svc, _) = db!();
    let key = SigningKey::generate(&mut OsRng);
    for name in [
        "ab",
        "Alice",
        "has space",
        "x".repeat(33).as_str(),
        "emoji_\u{1F600}",
    ] {
        let err = svc
            .register_account(Request::new(register_req(&key, name)))
            .await
            .unwrap_err();
        assert_eq!(err.code(), Code::InvalidArgument, "{name}");
    }
    let mut short_key = register_req(&key, "dave");
    short_key.identity_key.pop();
    assert_eq!(
        svc.register_account(Request::new(short_key))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );

    let mut wrong_proof = register_req(&key, "dave");
    wrong_proof.proof_of_possession = register_req(&key, "eve").proof_of_possession;
    assert_eq!(
        svc.register_account(Request::new(wrong_proof))
            .await
            .unwrap_err()
            .code(),
        Code::Unauthenticated
    );

    let mut bad_id = register_req(&key, "dave");
    bad_id.registration_id = 0;
    assert_eq!(
        svc.register_account(Request::new(bad_id))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );

    let unknown = svc
        .begin_auth(Request::new(BeginAuthRequest {
            username: "nobody".into(),
            device_id: uuid_string(),
        }))
        .await
        .unwrap_err();
    assert_eq!(unknown.code(), Code::Unauthenticated);
}

#[tokio::test]
async fn concurrent_registrations_of_one_name_yield_one_account() {
    let (svc, pool) = db!();
    let tasks: Vec<_> = (0..16)
        .map(|_| {
            let svc = svc.clone();
            tokio::spawn(async move {
                let key = SigningKey::generate(&mut OsRng);
                svc.register_account(Request::new(register_req(&key, "popular")))
                    .await
            })
        })
        .collect();
    let mut ok = 0;
    for t in tasks {
        match t.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) => assert_eq!(e.code(), Code::AlreadyExists),
        }
    }
    assert_eq!(ok, 1);
    let (users, devices): (i64, i64) =
        sqlx::query_as("SELECT (SELECT count(*) FROM users), (SELECT count(*) FROM devices)")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (users, devices),
        (1, 1),
        "a losing registration leaves no orphan device"
    );
}

#[tokio::test]
async fn lookup_devices_and_delete_account() {
    let (svc, _) = db!();
    let (key, acct) = register(&svc, "frank").await;
    let by_name = svc
        .lookup_user(Request::new(LookupUserRequest {
            username: "frank".into(),
            user_id: String::new(),
        }))
        .await
        .unwrap()
        .into_inner();
    let by_id = svc
        .lookup_user(Request::new(LookupUserRequest {
            username: String::new(),
            user_id: acct.user_id.clone(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(by_name.user_id, acct.user_id);
    assert_eq!(by_id.username, "frank");

    let devices = svc
        .list_devices(Request::new(ListDevicesRequest {
            user_id: acct.user_id.clone(),
        }))
        .await
        .unwrap()
        .into_inner()
        .devices;
    assert_eq!(devices.len(), 1);
    assert_eq!(
        devices[0].identity_key,
        key.verifying_key().to_bytes().to_vec()
    );

    svc.delete_account(Request::new(DeleteAccountRequest {
        user_id: acct.user_id.clone(),
    }))
    .await
    .unwrap();
    let gone = svc
        .lookup_user(Request::new(LookupUserRequest {
            username: "frank".into(),
            user_id: String::new(),
        }))
        .await
        .unwrap_err();
    assert_eq!(gone.code(), Code::NotFound);
    let twice = svc
        .delete_account(Request::new(DeleteAccountRequest {
            user_id: acct.user_id,
        }))
        .await
        .unwrap_err();
    assert_eq!(twice.code(), Code::NotFound);
    // the name is free again; contacts see a new identity key and a changed safety number
    register(&svc, "frank").await;
}
