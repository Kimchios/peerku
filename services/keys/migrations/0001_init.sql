-- keys schema: public prekey material only. No cross-schema foreign keys:
-- user_id / device_id are validated through the identity service.

CREATE TABLE signed_prekeys (
    device_id   uuid NOT NULL,
    key_id      integer NOT NULL,
    public_key  bytea NOT NULL CHECK (octet_length(public_key) BETWEEN 32 AND 33),
    signature   bytea NOT NULL CHECK (octet_length(signature) = 64),
    created_at  timestamptz NOT NULL DEFAULT now(),
    active      boolean NOT NULL DEFAULT true,
    PRIMARY KEY (device_id, key_id)
);
-- At most one active signed prekey per device.
CREATE UNIQUE INDEX signed_prekeys_one_active_idx ON signed_prekeys (device_id) WHERE active;

CREATE TABLE one_time_prekeys (
    device_id   uuid NOT NULL,
    key_id      integer NOT NULL,
    public_key  bytea NOT NULL CHECK (octet_length(public_key) BETWEEN 32 AND 33),
    created_at  timestamptz NOT NULL DEFAULT now(),
    consumed_at timestamptz,
    PRIMARY KEY (device_id, key_id)
);
-- Fast "give me one unused key" lookups (SELECT ... FOR UPDATE SKIP LOCKED).
CREATE INDEX one_time_prekeys_unused_idx ON one_time_prekeys (device_id) WHERE consumed_at IS NULL;
