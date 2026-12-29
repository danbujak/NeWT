-- 0020: the plan (spec 044): steps to tick off and things not to buy for a
-- while. The amount of a step is what the owner typed ("US$5,000",
-- "40 shares", "All"); nothing is worked out from it.

CREATE TABLE plan_steps (
    id         TEXT PRIMARY KEY NOT NULL,
    due_on     TEXT,
    or_later   INTEGER NOT NULL,
    account_id TEXT REFERENCES accounts(id),
    what       TEXT NOT NULL,
    amount     TEXT NOT NULL,
    done_on    TEXT,
    deleted_at TEXT
) STRICT;

CREATE TABLE plan_holds (
    id         TEXT PRIMARY KEY NOT NULL,
    what       TEXT NOT NULL,
    until      TEXT NOT NULL,
    account_id TEXT REFERENCES accounts(id),
    reason     TEXT NOT NULL,
    deleted_at TEXT
) STRICT;
