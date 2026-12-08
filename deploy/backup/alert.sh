#!/usr/bin/env bash
# Posts one line to the ops Discord webhook when a unit fails. Run by peerkuAlert@<unit>.service
# through OnFailure=. The webhook url is the only key in ~/apps/backup/alert.env (ALERT_WEBHOOK_URL,
# mode 600).
set -euo pipefail
env="$HOME/apps/backup/alert.env"
unit="${1:-}"
[[ $unit =~ ^[A-Za-z0-9@._-]+$ ]] || { echo "alert: bad unit name" >&2; exit 2; }
[ -f "$env" ] || { echo "alert: $env is missing, $unit failed with nobody told" >&2; exit 1; }
url="$(grep -m1 '^ALERT_WEBHOOK_URL=' "$env" | cut -d= -f2-)"
pattern='^https://(discord\.com|discordapp\.com)/api/webhooks/[0-9]+/[A-Za-z0-9_-]+$'
[[ $url =~ $pattern ]] || { echo "alert: ALERT_WEBHOOK_URL is not a Discord webhook" >&2; exit 1; }
body="{\"content\":\"Peerku: $unit failed on $(hostname -s) at $(date -u +%H:%M) UTC. Read it with journalctl --user -u $unit as peerku.\",\"allowed_mentions\":{\"parse\":[]}}"
curl -fsS --max-time 10 -H 'Content-Type: application/json' --data-binary "$body" "$url" >/dev/null
echo "alert: told the webhook that $unit failed"
