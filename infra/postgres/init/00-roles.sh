#!/usr/bin/env bash
# Creates one schema and one login role per service. Each role can only touch
# its own schema, and its search_path points there, so `sqlx migrate` creates
# its bookkeeping table (_sqlx_migrations) inside that schema too.
#
# Passwords come from the environment (see infra/compose/.env.example).
# Runs once, on first initialisation of the data volume.
set -euo pipefail

psql_admin() {
  psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" "$@"
}

# Nobody gets implicit access.
psql_admin -c "REVOKE ALL ON DATABASE \"$POSTGRES_DB\" FROM PUBLIC;"
psql_admin -c "REVOKE CREATE ON SCHEMA public FROM PUBLIC;"

for svc in identity keys conversations messaging; do
  var="PEERKU_$(echo "$svc" | tr '[:lower:]' '[:upper:]')_DB_PASSWORD"
  password="${!var:?$var is not set}"
  psql_admin <<SQL
CREATE ROLE ${svc}_svc LOGIN PASSWORD '${password}';
CREATE SCHEMA ${svc} AUTHORIZATION ${svc}_svc;
ALTER ROLE ${svc}_svc SET search_path = ${svc};
GRANT CONNECT ON DATABASE "$POSTGRES_DB" TO ${svc}_svc;
SQL
done
