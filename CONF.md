# CONF.md - Peerku's production architecture and configuration

Binding. Everything that runs Peerku in production and how it is wired, checked against the live server on 2026-11-26. Secrets are never written here: env files are listed by key name only. Paths starting `deploy/`, `infra/` and the like are from the repo root; paths starting `~/` are on the server, in the `peerku` user's home. Git and CI are in `GIT.md`.

## The picture

```
peerku clients (TLS 1.3, length-prefixed protobuf)
     |
     v  51.77.41.94:7443, open to everyone, new connections rate limited per address (nftables)
server 51.77.41.94 (Ubuntu 26.04, shared: Keroku runs as ubuntu, hypaware as hypaware)
 user peerku, rootless podman:
 |-- peerku-haproxy   host network, :7443, TCP passthrough, no logs
 |      |-> 127.0.0.1:7451 --.   health: 127.0.0.1:7461/healthz
 |      '-> 127.0.0.1:7452 --+   health: 127.0.0.1:7462/healthz
 '-- network "peerku" (podman bridge, names resolve like in Compose)
       |-- peerku-gateway-atlas    Erlang, gateway@atlas  <-- Erlang distribution -->  peerku-gateway-droplet
       |      | Unix socket (volume peerku-edge-atlas)                                     | (peerku-edge-droplet)
       |-- peerku-edge-atlas       Rust                                                peerku-edge-droplet
       |      '-- mTLS gRPC --> peerku-identity :50051, peerku-keys :50052,
       |                        peerku-conversations :50053, peerku-messaging :50054
       |-- peerku-postgres         PostgreSQL 17, one schema and one role per service
       |-- peerku-prometheus       127.0.0.1:9390 on the host
       '-- peerku-grafana          127.0.0.1:3300 on the host
GitHub Actions --ssh (forced command)--> ~/apps/deploy/deploy.sh (builds from the commit's source)
```

## Server

| | |
| --- | --- |
| Address | `51.77.41.94`, ssh alias `server` on the owner's Mac. Shared with Keroku (user `ubuntu`) and hypaware; their facts are in Keroku's `web/CONF.md` |
| Users | `peerku` (uid 1002) runs every Peerku container and owns its secrets; no sudo, no password, lingering, subordinate ids 231072 to 296607. The owner logs in as it with `ssh -l peerku server` (key only). Anything needing root goes through `ssh -l ops server` (passwordless sudo) |
| Firewall | `/etc/nftables.conf`, input policy drop. Peerku's lines: TCP 7443 open to everyone, more than 30 new connections a minute from one address dropped (sets `peerku_rate4`, `peerku_rate6`, entries expire after a minute; the only place a client address is held, in kernel memory). Added by `deploy/setup/server.sh`; a backup of the file before that is `/etc/nftables.conf.bak-<time>` |
| Ports Peerku holds | public 7443 (HAProxy); host loopback 7451, 7452 (gateways), 7461, 7462 (gateway health), 9390 (Prometheus), 3300 (Grafana). Keroku holds 443, 3021, 3022, 5432 and hypaware 3030: never take those |
| One time setup | `just server-root` (root part, `deploy/setup/server.sh`), then `just server-setup` (the peerku part, `deploy/setup/user.sh`) |

### `~` on the server (user peerku)

| Path | Holds |
| --- | --- |
| `~/apps/peerku/env/postgres.env` | `POSTGRES_USER`, `POSTGRES_PASSWORD`, `POSTGRES_DB`, and `PEERKU_IDENTITY_DB_PASSWORD`, `PEERKU_KEYS_DB_PASSWORD`, `PEERKU_CONVERSATIONS_DB_PASSWORD`, `PEERKU_MESSAGING_DB_PASSWORD` for the role init script. Made once by `user.sh` |
| `~/apps/peerku/env/<service>.env` | `PEERKU_DATABASE_URL` for that service's role, derived from `postgres.env` on every `user.sh` run |
| `~/apps/peerku/env/cookie.env` | `PEERKU_COOKIE`, the Erlang distribution cookie |
| `~/apps/peerku/env/grafana.env` | `GF_SECURITY_ADMIN_PASSWORD` |
| `~/apps/peerku/tls/` | the two CAs and every certificate (Certificates below) |
| `~/apps/peerku/postgres/` | `pg_hba.conf` (from `deploy/postgres/`) and `initdb/00-roles.sh` (from `infra/postgres/init/`) |
| `~/apps/peerku/haproxy/haproxy.cfg` | from `deploy/haproxy/` |
| `~/apps/peerku/observability/` | a copy of `infra/observability/` (Prometheus config, Grafana provisioning and dashboard) |
| `~/apps/deploy/deploy.sh` | the only thing CI's key can run, mode 500, from `deploy/deploy.sh` |
| `~/apps/deploy/live` | `<sha> <commit time>` of what runs; deploy.sh reads it to refuse older commits |
| `~/apps/backup/backup.sh`, `alert.sh` | from `deploy/backup/` |
| `~/apps/backup/r2.env`, `alert.env` | not present yet (Known gaps): rclone's R2 and crypt remotes, and `ALERT_WEBHOOK_URL` |
| `~/backup/db/` | nightly dumps, `peerku-<UTC time>.dump`, 14 days |
| `~/build/` | deploy.sh's scratch space for the source it builds; emptied after each deploy |
| `~/.config/containers/systemd/` | the quadlets, from `deploy/quadlet/` |
| `~/.config/systemd/user/` | `peerkuBackup.timer`, `peerkuBackup.service`, `peerkuAlert@.service`, from `deploy/backup/` |

Env files are podman env files: no quotes, no `export`, mode 600. All of them are made by `user.sh` and never overwritten by it.

## Edge

* HAProxy (`peerku-haproxy`, `haproxy:3.2-alpine` pinned by digest, host network) listens on `:7443` in TCP mode and passes TLS straight through: TLS 1.3 terminates in the gateway (ADR 0003). It balances by least connections over the two nodes and checks each node's `/healthz` every 2 seconds, which answers 503 while the node has no edge-agent, so a node that is restarting or broken gets no new clients. It writes no logs, so client addresses are never recorded. Timeouts: connect 5s, idle 5 minutes (the client pings every 30s).
* There is no Cloudflare in front: Cloudflare's proxy only carries HTTP. There is no domain yet; clients connect to the address (`TODO.md`).

## Podman

Rootless podman 5.7 under `peerku`. Every unit is a quadlet in `~/.config/containers/systemd/`; the source of truth is `deploy/quadlet/`, installed by `just server-setup`. Units start at boot through `default.target`. Logs go to journald: `journalctl --user -u <unit>` as peerku.

| Unit | Container | Image | Notes |
| --- | --- | --- | --- |
| `peerkuPostgres` | `peerku-postgres` | `postgres:17-alpine`, pinned | volume `peerku-pgdata`, 1 GB, `shared_buffers` 256MB, `max_connections` 100, settings and `hba_file` on its command line, no host port |
| `peerkuIdentity`, `peerkuKeys`, `peerkuConversations`, `peerkuMessaging` | `peerku-identity` and so on | `localhost/peerku-<name>:live` | built by deploy.sh; read only, all capabilities dropped, 256 MB each, `UserNS=keep-id` (uid 10001 inside is peerku outside), mTLS from `~/apps/peerku/tls/internal`, health check `service healthcheck` (the gRPC port answers), `Notify=healthy` |
| `peerkuEdgeAtlas`, `peerkuEdgeDroplet` | `peerku-edge-atlas`, `-droplet` | `localhost/peerku-edge-agent:live` | the same hardening; the socket in volume `peerku-edge-<node>` |
| `peerkuGatewayAtlas`, `peerkuGatewayDroplet` | `peerku-gateway-atlas`, `-droplet` | `localhost/peerku-gateway:live` | hostnames `atlas`, `droplet`, Erlang nodes `gateway@atlas`, `gateway@droplet`, 512 MB, publish 127.0.0.1:7451/7461 and 7452/7462, health check `gateway ping` |
| `peerkuHaproxy` | `peerku-haproxy` | `haproxy:3.2-alpine`, pinned | host network, read only, 128 MB |
| `peerkuPrometheus` | `peerku-prometheus` | `prom/prometheus:v3.8.0`, pinned | scrapes every node and service by name, 15 days of data, 127.0.0.1:9390 |
| `peerkuGrafana` | `peerku-grafana` | `grafana/grafana:12.3.0`, pinned | dashboard "Peerku overview", 127.0.0.1:3300, admin password in `grafana.env` |
| `peerkuBackup.timer`, `.service` | | | nightly at 03:45 UTC (after Keroku's 03:15), see Backups |
| `peerkuAlert@.service` | | | posts a failed unit's name to the ops webhook (needs `alert.env`) |

Images built by deploy.sh are tagged `localhost/peerku-<app>:<sha>`, `:live` (what runs) and `:previous` (what ran before the last deploy). Quadlets say `Pull=never`.

## Deploy script (`deploy/deploy.sh`, installed at `~/apps/deploy/deploy.sh`)

1. Prints its own sha256 and takes `<sha> <commit unix time> <sha256 of the repo's deploy.sh>` from `SSH_ORIGINAL_COMMAND`, validated strictly. When the third field differs from its own hash it exits 3 before building anything.
2. One deploy at a time (`flock`, waits up to 30 minutes).
3. Refuses (exit 4) a commit older than `~/apps/deploy/live`.
4. Unpacks the tar.gz from stdin (at most 200 MB) into `~/build/src-*`, checks it is the repo, and builds the five Rust images (one compile, `--target` per service) and the gateway image with podman, at low priority (`nice`, `--cpu-shares 512`) because Keroku shares the CPUs. A deploy takes about 4 minutes, most of it the Rust release build; the cargo cache keeps later ones shorter.
5. If every container already runs these images, stops. Otherwise retags `:live` and restarts the units in order: the four services, then edge-agent and gateway on atlas, then on droplet. Each must pass its health check. HAProxy keeps clients on the node that is up. Clients connected to a restarting node reconnect on their own.
6. On any failure: the unit's state (never its log) to stderr, every `:live` back to its previous image, every unit restarted, exit 1.
7. Writes `~/apps/deploy/live`, tags the replaced images `:previous`, prunes images beyond the 5 newest per app that are older than 14 days.

## Postgres

* PostgreSQL 17, one database `peerku`, schemas `identity`, `keys`, `conversations`, `messaging`. Roles: `peerku_admin` (owner of the database, from `postgres.env`), and `identity_svc`, `keys_svc`, `conversations_svc`, `messaging_svc`, each owning only its schema with its `search_path` set to it (`infra/postgres/init/00-roles.sh`, run once when the volume is new).
* Every connection needs a password (`deploy/postgres/pg_hba.conf`, scram-sha-256 on the socket and on TCP). The services connect over the `peerku` network to `postgres:5432`. There is no host port.
* Each service runs its own migrations at start, as its own role.
* The messaging service deletes expired mailbox rows hourly (30 days).

## Certificates

Made once by `deploy/certs/gen-prod-certs.sh` (through `user.sh`), EC P-256, CAs for 10 years, leaves for 825 days.

| | Files | Used by |
| --- | --- | --- |
| Gateway CA | `tls/gateway-ca.key` (never mounted), `tls/gateway/ca.crt` | signs the public gateway certificate. Its certificate is built into every client (`clients/peerku/ca/production.crt`) |
| Gateway certificate | `tls/gateway/tls.{crt,key}`, SAN `IP:51.77.41.94`, `atlas`, `droplet` | both gateway nodes |
| Internal CA | `tls/internal-ca.key` (never mounted), `tls/internal/ca.crt` | trust anchor for mTLS between edge-agents and services |
| Internal leaves | `tls/internal/<identity, keys, conversations, messaging, edge-agent>/tls.{crt,key}` | each service and both edge-agents |

Keys are mode 600 and owned by peerku; the containers read them through `UserNS=keep-id`. The two CAs are separate so the one in every client can't vouch for an internal service.

## Observability

| Signal | Where |
| --- | --- |
| Logs | journald, per unit (`journalctl --user -u peerkuGatewayAtlas`) |
| Metrics | Prometheus at 127.0.0.1:9390 on the server (`ssh -L 9390:127.0.0.1:9390 -l peerku server`) |
| Dashboard | Grafana at 127.0.0.1:3300 (`ssh -L 3300:127.0.0.1:3300 -l peerku server`), user `admin`, password in `~/apps/peerku/env/grafana.env` |
| Traces | not exported in production (`OTEL_TRACES_EXPORTER=none`, no `OTEL_EXPORTER_OTLP_ENDPOINT`) |

Gateway metrics: `peerku_gateway_connections` (gauge), `peerku_gateway_frames_total` (`direction`, `type`), `peerku_gateway_pushes_total` (`route`: local or remote), `peerku_gateway_edge_request_seconds` (histogram). Never a client address, username or content in a label or log line.

## Backups

Nightly at 03:45 UTC (`peerkuBackup.timer`): `pg_dump` inside `peerku-postgres` into `~/backup/db` (mode 600), checked with `pg_restore --list`, kept 14 days. Then, when `~/apps/backup/r2.env` exists and defines an `r2c` crypt remote, an encrypted copy to R2 and removal of copies older than 30 days. Without `r2.env` the run exits 1 after the local dump, so a missing offsite copy is never silent (Known gaps). A failed run starts `peerkuAlert@peerkuBackup.service.service`.

## External services

None. No registry (the server builds its own images), no DNS provider, no CDN, no email, no analytics.

## Operations

| Task | How |
| --- | --- |
| Log in | `ssh -l peerku server`; root tasks `ssh -l ops server`, then `sudo` |
| Status | `just prod-ps`, or `podman ps` and `systemctl --user status <unit>` as peerku |
| Logs | `journalctl --user -u peerkuGatewayAtlas -f` (or any unit) |
| Restart | `systemctl --user restart <unit>`; gateways one node at a time |
| Deploy by hand | `just deploy` (the working tree, see `GIT.md`) |
| Check production | `just e2e-prod`: two throwaway accounts message each other, then delete themselves |
| Change a quadlet, config or deploy.sh | edit it in `deploy/` or `infra/observability/`, run `just server-setup`, restart the affected unit (`deploy.sh` needs no restart) |
| Change an env key | edit the file under `~/apps/peerku/env/` (no quotes), restart the units that read it |
| Roll back | as peerku, for each app: `podman tag localhost/peerku-<app>:previous localhost/peerku-<app>:live`, restart the units in deploy order, then write the old `<sha> <time>` to `~/apps/deploy/live` and revert on GitHub |
| Renew certificates | `ssh -l peerku server`, from a fresh copy of the repo: `PEERKU_RENEW_CERTS=1 bash deploy/setup/user.sh`, then restart every app unit. The CAs stay, so clients keep working |
| Bump a pinned image | `podman pull <image>:<tag>`, read the digest with `podman image inspect --format '{{.Digest}}'`, put `<tag>@<digest>` in the quadlet (and `backup.sh` for Postgres) in a pull request, then `just server-setup` and restart the unit |
| SQL | `podman exec -it peerku-postgres sh -c 'PGPASSWORD="$POSTGRES_PASSWORD" psql -U peerku_admin -d peerku'` |
| Backup now | `systemctl --user start peerkuBackup`, then `journalctl --user -u peerkuBackup` |
| Restore a dump | test first: `podman exec peerku-postgres sh -c 'PGPASSWORD="$POSTGRES_PASSWORD" createdb -U peerku_admin restoretest'`, then `podman exec -i peerku-postgres sh -c 'PGPASSWORD="$POSTGRES_PASSWORD" pg_restore -U peerku_admin -d restoretest --exit-on-error' < ~/backup/db/<file>`, compare row counts, drop it. For real: stop every app unit, drop and recreate `peerku`, restore into it, start the units in deploy order |
| Set up alerts | write `ALERT_WEBHOOK_URL=<Discord webhook>` to `~/apps/backup/alert.env` (mode 600), test with `systemctl --user start peerkuAlert@test.service` |
| Add a gateway node | add a pair of quadlets like atlas's with a new codename from `config/codenames.toml`, new loopback ports, a `server` line in `haproxy.cfg`, the node in `infra/observability/prometheus.yml` and the gateway certificate's SAN, then `just server-setup` and a deploy |

## Known gaps (as of 2026-11-26)

* **No offsite backup.** `~/apps/backup/r2.env` doesn't exist, so dumps live only on this server and the backup unit fails every night by design until it does (`TODO.md`).
* **Nobody is told when something fails.** `~/apps/backup/alert.env` doesn't exist (`TODO.md`).
* **No domain.** Clients connect to the raw address and the gateway certificate's SAN is that address. Moving to a domain means a new gateway certificate and a new client build (`TODO.md`).
* **Nothing deploys from GitHub yet.** The `production` environment, its secrets and the ruleset are not set up (`GIT.md`, `TODO.md`); production is deployed with `just deploy`.
* **Erlang distribution between the two gateway containers is plaintext** on the `peerku` network, which only Peerku's containers join.
