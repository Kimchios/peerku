#!/usr/bin/env bash
# Production certificates, run on the server as peerku by deploy/setup/user.sh (idempotent).
#
#   ~/apps/peerku/tls/gateway-ca.key          signs the public gateway certificate, never mounted
#   ~/apps/peerku/tls/gateway/ca.crt          the gateway CA, built into the client (clients/peerku/ca/production.crt)
#   ~/apps/peerku/tls/gateway/tls.{crt,key}   the gateway's TLS 1.3 certificate (SAN: the public address)
#   ~/apps/peerku/tls/internal-ca.key         signs the internal mTLS certificates, never mounted
#   ~/apps/peerku/tls/internal/ca.crt         trust anchor for every internal gRPC hop
#   ~/apps/peerku/tls/internal/<name>/tls.*   one leaf per service and for the edge-agents
#
# Two CAs on purpose: the one in every client can't vouch for an internal service, and the reverse.
# Pass --renew to reissue the leaves from the existing CAs (rotation, CONF.md Operations).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
. "$here/../../scripts/certs.sh"
tls="$HOME/apps/peerku/tls"
public_ip="${PEERKU_PUBLIC_IP:?set PEERKU_PUBLIC_IP}"
umask 077
mkdir -p "$tls/gateway" "$tls/internal"

if [ ! -f "$tls/gateway-ca.key" ]; then
  make_ca "$tls/gateway/ca.crt" "$tls/gateway-ca.key" "Peerku Gateway CA" 3650
fi
if [ ! -f "$tls/internal-ca.key" ]; then
  make_ca "$tls/internal/ca.crt" "$tls/internal-ca.key" "Peerku Internal CA" 3650
fi

if [ ! -f "$tls/gateway/tls.crt" ] || [ "${1:-}" = --renew ]; then
  issue "$tls/gateway" "$tls/gateway/ca.crt" "$tls/gateway-ca.key" gateway 825 "IP:$public_ip" DNS:atlas DNS:droplet
  for svc in identity keys conversations messaging edge-agent; do
    sans=("DNS:$svc")
    [ "$svc" = edge-agent ] && sans+=(DNS:edge-atlas DNS:edge-droplet)
    issue "$tls/internal/$svc" "$tls/internal/ca.crt" "$tls/internal-ca.key" "$svc" 825 "${sans[@]}"
  done
fi
# The app containers run with UserNS=keep-id, so their uid is peerku's and keys can stay 600.
chmod 600 "$tls"/gateway/tls.key "$tls"/internal/*/tls.key
chmod 644 "$tls"/gateway/*.crt "$tls"/internal/ca.crt "$tls"/internal/*/tls.crt
echo "certificates ready in $tls"
