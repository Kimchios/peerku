#!/usr/bin/env bash
# Setup for the peerku user on the server, run from a copy of the repo (`just server-setup` sends one
# and runs this). Idempotent: secrets and certificates are made once and never overwritten; config
# files, quadlets, units and deploy.sh are reinstalled from the repo every run, so this is also how a
# changed quadlet or deploy.sh reaches the server (CONF.md, Operations).
set -euo pipefail
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
apps="$HOME/apps/peerku"
umask 077
mkdir -p "$apps"/{env,postgres/initdb,haproxy,observability} "$HOME/apps/deploy" "$HOME/apps/backup" \
  "$HOME/backup/db" "$HOME/build" "$HOME/.config/containers/systemd" "$HOME/.config/systemd/user"

# ---- secrets, made once ------------------------------------------------------------------
rand() { openssl rand -hex 24; }
if [ ! -f "$apps/env/postgres.env" ]; then
  {
    echo "POSTGRES_USER=peerku_admin"
    echo "POSTGRES_DB=peerku"
    echo "POSTGRES_PASSWORD=$(rand)"
    for svc in IDENTITY KEYS CONVERSATIONS MESSAGING; do echo "PEERKU_${svc}_DB_PASSWORD=$(rand)"; done
  } >"$apps/env/postgres.env"
fi
for svc in identity keys conversations messaging; do
  var="PEERKU_$(echo "$svc" | tr '[:lower:]' '[:upper:]')_DB_PASSWORD"
  pass="$(grep "^$var=" "$apps/env/postgres.env" | cut -d= -f2)"
  echo "PEERKU_DATABASE_URL=postgres://${svc}_svc:$pass@postgres:5432/peerku" >"$apps/env/$svc.env"
done
[ -f "$apps/env/cookie.env" ] || echo "PEERKU_COOKIE=$(rand)" >"$apps/env/cookie.env"
[ -f "$apps/env/grafana.env" ] || echo "GF_SECURITY_ADMIN_PASSWORD=$(rand)" >"$apps/env/grafana.env"

# ---- certificates, made once (--renew reissues the leaves) -----------------------------------
PEERKU_PUBLIC_IP="${PEERKU_PUBLIC_IP:-51.77.41.94}" "$repo/deploy/certs/gen-prod-certs.sh" ${PEERKU_RENEW_CERTS:+--renew}

# ---- config, from the repo every run ----------------------------------------------------------
# Postgres and HAProxy run as subordinate uids, so what they mount must be world readable; env/ and
# tls/ stay private (the app containers are peerku through UserNS=keep-id).
umask 022
chmod 711 "$apps"
chmod 755 "$apps/postgres" "$apps/postgres/initdb" "$apps/haproxy"
install -m 644 "$repo/deploy/postgres/pg_hba.conf" "$apps/postgres/pg_hba.conf"
install -m 755 "$repo/infra/postgres/init/00-roles.sh" "$apps/postgres/initdb/00-roles.sh"
install -m 644 "$repo/deploy/haproxy/haproxy.cfg" "$apps/haproxy/haproxy.cfg"
rm -rf "$apps/observability"
cp -r "$repo/infra/observability" "$apps/observability"
install -m 644 "$repo"/deploy/quadlet/* "$HOME/.config/containers/systemd/"
install -m 644 "$repo"/deploy/backup/peerku*.service "$repo"/deploy/backup/peerku*.timer "$HOME/.config/systemd/user/"
install -m 700 "$repo/deploy/backup/backup.sh" "$repo/deploy/backup/alert.sh" "$HOME/apps/backup/"
install -m 500 "$repo/deploy/deploy.sh" "$HOME/apps/deploy/deploy.sh"

# CI's deploy key may only run deploy.sh: no shell, no forwarding
if [ -n "${PEERKU_DEPLOY_KEY:-}" ]; then
  line="restrict,command=\"$HOME/apps/deploy/deploy.sh\" $PEERKU_DEPLOY_KEY"
  grep -qF "$PEERKU_DEPLOY_KEY" "$HOME/.ssh/authorized_keys" || printf '%s\n' "$line" >>"$HOME/.ssh/authorized_keys"
fi

systemctl --user daemon-reload
# the parts that need no built image start now; deploy.sh starts the rest
systemctl --user start peerkuPostgres.service peerkuHaproxy.service peerkuPrometheus.service peerkuGrafana.service
systemctl --user enable --now peerkuBackup.timer
echo "user: peerku is set up in $apps"
