#!/usr/bin/env bash
# End to end check with two throwaway accounts: register, message both ways (offline delivery
# first, then a reply), then delete both accounts so nothing is left on the server.
#   scripts/e2e.sh                                       the local stack
#   scripts/e2e.sh <host:port> production                  production, with the CA built into the client
set -euo pipefail
server="${1:-localhost:7443}"
ca="${2:-infra/certs/out/ca.crt}"
cd "$(dirname "$0")/.."
cargo build -q -p peerku
home="$(mktemp -d)"
trap 'rm -rf "$home"' EXIT
p() {
  local profile="$1"; shift
  if [ "$ca" = production ]; then
    target/debug/peerku --home "$home" --server "$server" -p "$profile" "$@"
  else
    target/debug/peerku --home "$home" --server "$server" --ca "$ca" -p "$profile" "$@"
  fi
}
a="e2e_a_$(openssl rand -hex 6)"
b="e2e_b_$(openssl rand -hex 6)"
cleanup() {
  p a delete-account --confirm "$a" >/dev/null 2>&1 || true
  p b delete-account --confirm "$b" >/dev/null 2>&1 || true
  rm -rf "$home"
}
trap cleanup EXIT

p a register "$a"
p b register "$b"
p a say "$b" "hello $b, sent while you were away"
p b listen --seconds 3 | tee "$home/b.out"
grep -qx "$a: hello $b, sent while you were away" "$home/b.out"
p b say "$a" "got it"
p a listen --seconds 3 | tee "$home/a.out"
grep -qx "$b: got it" "$home/a.out"
p a delete-account --confirm "$a"
p b delete-account --confirm "$b"
if p a whoami | grep -q "^$a"; then echo "e2e: the profile survived deletion" >&2; exit 1; fi
trap 'rm -rf "$home"' EXIT
echo "e2e: ok against $server"
