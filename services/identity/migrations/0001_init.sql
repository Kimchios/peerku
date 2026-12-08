-- identity schema: accounts, devices, auth challenges, sessions.
-- Runs as role identity_svc (search_path = identity).

CREATE TABLE users (
    user_id     uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    username    text NOT NULL UNIQUE
                CHECK (username ~ '^[a-z0-9_]{3,32}$'),
    created_at  timestamptz NOT NULL DEFAULT now(),
    disabled_at timestamptz
);

CREATE TABLE devices (
    device_id       uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id         uuid NOT NULL REFERENCES users (user_id) ON DELETE CASCADE,
    name            text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 64),
    registration_id integer NOT NULL CHECK (registration_id BETWEEN 1 AND 16380),
    identity_key    bytea NOT NULL CHECK (octet_length(identity_key) BETWEEN 32 AND 33),
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_seen_at    timestamptz,
    revoked_at      timestamptz
);
CREATE INDEX devices_user_idx ON devices (user_id) WHERE revoked_at IS NULL;

-- Short-lived nonces for challenge-response login. Single use.
CREATE TABLE auth_challenges (
    challenge_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    device_id    uuid NOT NULL REFERENCES devices (device_id) ON DELETE CASCADE,
    nonce        bytea NOT NULL CHECK (octet_length(nonce) = 32),
    created_at   timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL,
    consumed_at  timestamptz
);
CREATE INDEX auth_challenges_expiry_idx ON auth_challenges (expires_at);

-- Opaque session tokens. Only a SHA-256 hash of the token is stored.
CREATE TABLE sessions (
    session_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    device_id  uuid NOT NULL REFERENCES devices (device_id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz
);
CREATE INDEX sessions_device_idx ON sessions (device_id);
CREATE INDEX sessions_expiry_idx ON sessions (expires_at);
