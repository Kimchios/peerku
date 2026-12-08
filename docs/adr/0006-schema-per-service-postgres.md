# 0006. One Postgres instance, one schema and one role per service

Status: accepted

## Context

Services should own their data and not reach into each other's tables, but running four databases locally is heavy.

## Decision

A single database with schemas `identity`, `keys`, `conversations`, `messaging`. Each service connects as its own role (`<name>_svc`) whose `search_path` is its schema; no cross-schema foreign keys or grants. Each service runs its own sqlx migrations.

## Consequences

- Isolation is enforced by Postgres, not by convention.
- Splitting a schema into its own database later is a connection-string change.
- Referential integrity across services is application-level (validated through gRPC).
