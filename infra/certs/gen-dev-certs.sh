#!/usr/bin/env bash
# A throwaway CA and per-component certificates for the LOCAL stack only.
#
#   infra/certs/out/ca.crt                 trust anchor for every hop
#   infra/certs/out/<name>/tls.{crt,key}   one leaf per component
#
# Internal gRPC uses these for mutual TLS; the gateway uses its leaf as the public TLS 1.3
# certificate. Production has its own CAs (deploy/certs/gen-prod-certs.sh, CONF.md).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
. "$here/../../scripts/certs.sh"
out="$here/out"
days=825

if [[ -f "$out/ca.crt" && "${1:-}" != "--force" ]]; then
  echo "certs already exist in $out (use --force to regenerate)"
  exit 0
fi
rm -rf "$out"
mkdir -p "$out"
make_ca "$out/ca.crt" "$out/ca.key" "Peerku Dev CA" "$days"
for svc in identity keys conversations messaging; do
  issue "$out/$svc" "$out/ca.crt" "$out/ca.key" "$svc" "$days" "DNS:$svc" DNS:localhost IP:127.0.0.1
done
issue "$out/edge-agent" "$out/ca.crt" "$out/ca.key" edge-agent "$days" DNS:edge-agent DNS:edge-atlas DNS:edge-droplet DNS:localhost
issue "$out/gateway" "$out/ca.crt" "$out/ca.key" gateway "$days" DNS:gateway.peerku.local DNS:atlas DNS:droplet DNS:localhost IP:127.0.0.1
# dev only: the containers run as uid 10001 and must read the keys
chmod 644 "$out"/*/tls.key
echo "generated development certificates in $out"
