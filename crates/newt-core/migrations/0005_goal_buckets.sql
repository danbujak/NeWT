-- 0005: goal buckets (spec 029). A bucket is a group the owner sets a target
-- for. A security, or an account (for everything else in it), is in one bucket
-- or none. `income` is how the bucket counts toward retirement income; nothing
-- reads it yet.

CREATE TABLE goal_buckets (
    id          TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    group_name  TEXT NOT NULL DEFAULT '',
    description TEXT,
    income      TEXT NOT NULL DEFAULT 'none' CHECK (income IN ('none', 'income', 'withdrawal')),
    sort_order  INTEGER NOT NULL DEFAULT 0,
    deleted_at  TEXT
) STRICT;
CREATE UNIQUE INDEX goal_buckets_live_name ON goal_buckets (lower(name)) WHERE deleted_at IS NULL;

ALTER TABLE securities ADD COLUMN bucket_id TEXT REFERENCES goal_buckets (id);
ALTER TABLE accounts ADD COLUMN bucket_id TEXT REFERENCES goal_buckets (id);
