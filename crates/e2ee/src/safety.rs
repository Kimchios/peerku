//! Safety numbers, after Signal's numeric fingerprints: each side hashes its identity keys and
//! stable id 5200 times with SHA-512 and keeps 30 digits; the two halves are sorted so both people
//! see the same 60 digits.

use sha2::{Digest, Sha512};

const ITERATIONS: usize = 5200;
const VERSION: [u8; 2] = [0, 0];

fn half(keys: &[[u8; 32]], stable_id: &str) -> String {
    let mut sorted = keys.to_vec();
    sorted.sort_unstable();
    let joined: Vec<u8> = sorted.concat();
    let mut hash = Sha512::new()
        .chain_update(VERSION)
        .chain_update(&joined)
        .chain_update(stable_id.as_bytes())
        .finalize();
    for _ in 0..ITERATIONS {
        hash = Sha512::new()
            .chain_update(hash)
            .chain_update(&joined)
            .finalize();
    }
    hash[..30]
        .chunks(5)
        .map(|c| {
            let n = c.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
            format!("{:05}", n % 100_000)
        })
        .collect()
}

/// 60 digits that only match when both people hold each other's real identity keys. `ours` and
/// `theirs` are every identity key of each account (one per device); ids are the usernames.
pub fn safety_number(
    ours: &[[u8; 32]],
    our_id: &str,
    theirs: &[[u8; 32]],
    their_id: &str,
) -> String {
    let (a, b) = (half(ours, our_id), half(theirs, their_id));
    if a <= b { a + &b } else { b + &a }
}

#[cfg(test)]
mod tests {
    use super::safety_number;

    #[test]
    fn both_sides_see_the_same_digits() {
        let (a, b) = ([1u8; 32], [2u8; 32]);
        let n = safety_number(&[a], "alice", &[b], "bob");
        assert_eq!(n.len(), 60);
        assert!(n.bytes().all(|c| c.is_ascii_digit()));
        assert_eq!(n, safety_number(&[b], "bob", &[a], "alice"));
    }

    #[test]
    fn any_change_changes_the_number() {
        let base = safety_number(&[[1; 32]], "alice", &[[2; 32]], "bob");
        assert_ne!(
            base,
            safety_number(&[[1; 32]], "alice", &[[3; 32]], "bob"),
            "new key"
        );
        assert_ne!(
            base,
            safety_number(&[[1; 32]], "alice", &[[2; 32]], "bobby"),
            "other name"
        );
        assert_ne!(
            base,
            safety_number(&[[1; 32]], "alice", &[[2; 32], [4; 32]], "bob"),
            "added device"
        );
        assert_eq!(
            safety_number(&[[1; 32]], "alice", &[[2; 32], [4; 32]], "bob"),
            safety_number(&[[1; 32]], "alice", &[[4; 32], [2; 32]], "bob"),
            "device order does not matter"
        );
    }
}
