-- 0018: who each account goes to (spec 042), in the order typed.

CREATE TABLE beneficiaries (
    id           TEXT PRIMARY KEY NOT NULL,
    account_id   TEXT NOT NULL REFERENCES accounts (id),
    position     INTEGER NOT NULL,
    name         TEXT NOT NULL,
    relationship TEXT NOT NULL,
    percent      TEXT NOT NULL,
    deleted_at   TEXT
) STRICT;
CREATE INDEX beneficiaries_live_account
    ON beneficiaries (account_id, position) WHERE deleted_at IS NULL;
