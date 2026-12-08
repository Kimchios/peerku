# Peerku server tasks. Run `just` to list them.
set shell := ["bash", "-euo", "pipefail", "-c"]

compose_dir := "infra/compose"
# `docker compose` (plugin) if configured, otherwise the standalone binary.
compose := `docker compose version >/dev/null 2>&1 && echo "docker compose" || echo "docker-compose"`

default:
    @just --list --unsorted

# ---- setup ---------------------------------------------------------------

# Check that every tool the repo needs is installed.
doctor:
    #!/usr/bin/env bash
    ok=1
    for t in cargo protoc buf erl rebar3 just docker; do
      if command -v $t >/dev/null; then printf "  ok       %s\n" $t; else printf "  MISSING  %s\n" $t; ok=0; fi
    done
    [ $ok = 1 ] || { echo "see docs/runbook/local-setup.md"; exit 1; }

# ---- protobuf ---------------------------------------------------------------

proto-lint:
    cd proto && buf lint

proto-format:
    cd proto && buf format -w

# Fail if the protos break wire compatibility with main.
proto-breaking:
    cd proto && buf breaking --against '../.git#branch=main,subdir=proto'

# ---- build / test --------------------------------------------------------------

build: build-rust build-gateway

build-rust:
    cargo build --workspace

build-gateway:
    cd services/gateway && rebar3 compile

test: test-rust test-gateway

test-rust:
    cargo test --workspace

# The database tests against a throwaway Postgres container (CI uses its own Postgres service).
test-db:
    #!/usr/bin/env bash
    set -euo pipefail
    name=peerku-testdb
    docker rm -f $name >/dev/null 2>&1 || true
    docker run -d --rm --name $name -e POSTGRES_PASSWORD=test -p 127.0.0.1:55432:5432 postgres:17 >/dev/null
    trap 'docker rm -f '$name' >/dev/null' EXIT
    until docker exec $name pg_isready -U postgres >/dev/null 2>&1; do sleep 0.5; done
    TEST_DATABASE_URL=postgres://postgres:test@127.0.0.1:55432/postgres cargo test --workspace

test-gateway:
    cd services/gateway && rebar3 eunit

fmt:
    cargo fmt --all
    cd proto && buf format -w

lint: proto-lint
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cd services/gateway && rebar3 xref

# Everything CI runs.
ci: lint test build

# ---- local stack ---------------------------------------------------------------------

# Generate throwaway development certificates (idempotent).
certs:
    infra/certs/gen-dev-certs.sh

# Create .env from the example if missing.
env:
    @test -f {{compose_dir}}/.env || cp {{compose_dir}}/.env.example {{compose_dir}}/.env

# Build and start Postgres, 4 services and 2 gateway nodes (atlas, droplet).
up: certs env
    cd {{compose_dir}} && {{compose}} up -d --build

# Same, plus Prometheus (:9090), Grafana (:3000) and an OpenTelemetry Collector.
up-obs: certs env
    cd {{compose_dir}} && OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4317 OTEL_TRACES_EXPORTER=otlp {{compose}} --profile observability up -d --build

down:
    cd {{compose_dir}} && {{compose}} --profile observability down

# Remove containers AND the database volume.
nuke:
    cd {{compose_dir}} && {{compose}} --profile observability down -v

ps:
    cd {{compose_dir}} && {{compose}} ps

logs *service:
    cd {{compose_dir}} && {{compose}} logs -f --tail=100 {{service}}

# Open psql as the admin role (dev only).
psql:
    cd {{compose_dir}} && {{compose}} exec postgres psql -U peerku_admin -d peerku

# Validate the Compose file without starting anything.
compose-config: env
    cd {{compose_dir}} && {{compose}} config --quiet && echo "compose config ok"

# Print the codename pool.
codenames:
    @cat config/codenames.toml

# ---- client ----------------------------------------------------------------------

# Open the chat UI against the local stack. `just chat alice`, `just chat bob`, ...
chat profile="default" server="localhost:7443":
    cargo run -q -p peerku -- --profile {{profile}} --server {{server}} --ca infra/certs/out/ca.crt

# Two throwaway accounts message each other both ways, then delete themselves.
e2e:
    scripts/e2e.sh

# The same against production.
e2e-prod:
    scripts/e2e.sh 51.77.41.94:7443 production

# Build an optimised client binary at target/release/peerku.
build-client:
    cargo build --release -p peerku

# ---- production (CONF.md) ----------------------------------------------------------------

# One time root setup on the server: the peerku user, its ssh key, the firewall rule.
server-root:
    ssh -l ops server "sudo PEERKU_OWNER_KEY='$(cat ~/.ssh/ovh_ed25519.pub)' bash -s" < deploy/setup/server.sh

# Install config, quadlets, units and deploy.sh for the peerku user (idempotent; makes secrets and certs once).
# CI's deploy key (~/.ssh/peerku_deploy.pub, when present) is added with its forced command.
server-setup:
    #!/usr/bin/env bash
    set -euo pipefail
    key="$(cat ~/.ssh/peerku_deploy.pub 2>/dev/null || true)"
    git ls-files -co --exclude-standard -z | tar --no-mac-metadata --no-xattrs --null -T - -czf - |
      ssh -l peerku server "rm -rf ~/setup && mkdir -p ~/setup && tar -xzf - -C ~/setup && PEERKU_DEPLOY_KEY='$key' bash ~/setup/deploy/setup/user.sh; code=\$?; rm -rf ~/setup; exit \$code"

# Deploy this working tree to production (CI deploys merged commits the same way).
deploy:
    #!/usr/bin/env bash
    set -euo pipefail
    sha="$(git rev-parse HEAD)"
    at="$(date +%s)"
    script="$(shasum -a 256 deploy/deploy.sh | cut -d' ' -f1)"
    git ls-files -co --exclude-standard -z | tar --no-mac-metadata --no-xattrs --null -T - -czf - |
      ssh -l peerku server "SSH_ORIGINAL_COMMAND='$sha $at $script' ~/apps/deploy/deploy.sh"

# Status of every Peerku unit on the server.
prod-ps:
    ssh -l peerku server 'XDG_RUNTIME_DIR=/run/user/$(id -u) podman ps --format "{{{{.Names}}  {{{{.Status}}"'
