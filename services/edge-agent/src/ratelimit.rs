//! Per account request limits, token buckets kept in memory on each edge-agent. Two nodes means a
//! client can get up to twice a limit by reconnecting to the other one; the limits are sized for that.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use tonic::Status;

/// What is limited and how: a burst, then a steady rate per minute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Send,
    FetchKeys,
    UploadKeys,
    OpenChat,
    ListChats,
    DeleteAccount,
}

impl Kind {
    fn rule(self) -> (f64, f64) {
        match self {
            Kind::Send => (30.0, 120.0),
            Kind::FetchKeys => (10.0, 30.0),
            Kind::UploadKeys => (5.0, 10.0),
            Kind::OpenChat => (10.0, 30.0),
            Kind::ListChats => (10.0, 30.0),
            Kind::DeleteAccount => (3.0, 3.0),
        }
    }
}

const MAX_KEYS: usize = 200_000;

pub struct Limiter {
    buckets: Mutex<HashMap<(String, Kind), (f64, Instant)>>,
}

impl Limiter {
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Takes one token for `user` and `kind`, or says to slow down.
    pub fn check(&self, user: &str, kind: Kind) -> Result<(), Status> {
        self.check_at(user, kind, Instant::now())
    }

    fn check_at(&self, user: &str, kind: Kind, now: Instant) -> Result<(), Status> {
        let (burst, per_minute) = kind.rule();
        let mut buckets = self.buckets.lock().expect("limiter lock");
        if buckets.len() >= MAX_KEYS {
            // a full bucket a few minutes old is the same as no bucket: drop those first
            buckets.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(300));
            if buckets.len() >= MAX_KEYS {
                return Err(Status::resource_exhausted(
                    "the server is busy, try again in a minute",
                ));
            }
        }
        let (tokens, at) = buckets
            .entry((user.to_owned(), kind))
            .or_insert((burst, now));
        let refill = now.duration_since(*at).as_secs_f64() * per_minute / 60.0;
        *tokens = (*tokens + refill).min(burst);
        *at = now;
        if *tokens < 1.0 {
            return Err(Status::resource_exhausted(
                "too many requests, slow down for a moment",
            ));
        }
        *tokens -= 1.0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_then_steady_rate() {
        let l = Limiter::new();
        let t0 = Instant::now();
        for _ in 0..10 {
            l.check_at("u", Kind::FetchKeys, t0).unwrap();
        }
        assert!(l.check_at("u", Kind::FetchKeys, t0).is_err());
        // 30 a minute is one every 2 seconds
        assert!(
            l.check_at("u", Kind::FetchKeys, t0 + Duration::from_millis(1900))
                .is_err()
        );
        l.check_at("u", Kind::FetchKeys, t0 + Duration::from_millis(4100))
            .unwrap();
    }

    #[test]
    fn accounts_and_kinds_are_separate() {
        let l = Limiter::new();
        let t0 = Instant::now();
        for _ in 0..3 {
            l.check_at("a", Kind::DeleteAccount, t0).unwrap();
        }
        assert!(l.check_at("a", Kind::DeleteAccount, t0).is_err());
        l.check_at("b", Kind::DeleteAccount, t0).unwrap();
        l.check_at("a", Kind::Send, t0).unwrap();
    }

    #[test]
    fn concurrent_callers_never_exceed_the_burst() {
        let l = std::sync::Arc::new(Limiter::new());
        let t0 = Instant::now();
        let ok: usize = (0..8)
            .map(|_| {
                let l = l.clone();
                std::thread::spawn(move || {
                    (0..20)
                        .filter(|_| l.check_at("u", Kind::Send, t0).is_ok())
                        .count()
                })
            })
            .map(|h| h.join().unwrap())
            .sum();
        assert_eq!(ok, 30);
    }
}
