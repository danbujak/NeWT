-- 0013: a property's assessed value (spec 038), by date. It is kept apart
-- from the account's entries and never counts in net worth.

CREATE TABLE assessments (
    id         TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL REFERENCES accounts (id),
    date       TEXT NOT NULL,
    value      TEXT NOT NULL,
    currency   TEXT NOT NULL,
    deleted_at TEXT
) STRICT;
CREATE UNIQUE INDEX assessments_live_account_date
    ON assessments (account_id, date) WHERE deleted_at IS NULL;
