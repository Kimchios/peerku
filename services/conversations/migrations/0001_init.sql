-- conversations schema: membership only. Message content never touches this service.

CREATE TABLE conversations (
    conversation_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind            text NOT NULL CHECK (kind IN ('direct', 'group')),
    created_by      uuid,
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE members (
    conversation_id uuid NOT NULL REFERENCES conversations (conversation_id) ON DELETE CASCADE,
    user_id         uuid NOT NULL,
    role            text NOT NULL DEFAULT 'member' CHECK (role IN ('member', 'admin')),
    joined_at       timestamptz NOT NULL DEFAULT now(),
    left_at         timestamptz,
    PRIMARY KEY (conversation_id, user_id)
);
CREATE INDEX members_user_idx ON members (user_id) WHERE left_at IS NULL;

-- Guarantees exactly one direct conversation per pair of users.
-- (user_lo, user_hi) is the pair in sorted order.
CREATE TABLE direct_pairs (
    user_lo         uuid NOT NULL,
    user_hi         uuid NOT NULL,
    conversation_id uuid NOT NULL UNIQUE REFERENCES conversations (conversation_id) ON DELETE CASCADE,
    PRIMARY KEY (user_lo, user_hi),
    CHECK (user_lo < user_hi)
);
