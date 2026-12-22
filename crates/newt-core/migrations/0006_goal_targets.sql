-- 0006: goal targets (spec 029). A year's own figures, and each bucket's
-- target and stored actual for a year. Amounts are CAD, exact decimal text.
-- The rent columns and `actual` are written by later screens and by import.

CREATE TABLE goal_years (
    id               TEXT PRIMARY KEY NOT NULL,
    year             INTEGER NOT NULL,
    net_worth_target TEXT,
    rent_target      TEXT,
    rent_actual      TEXT,
    deleted_at       TEXT
) STRICT;
CREATE UNIQUE INDEX goal_years_live_year ON goal_years (year) WHERE deleted_at IS NULL;

CREATE TABLE goal_amounts (
    id         TEXT PRIMARY KEY NOT NULL,
    year       INTEGER NOT NULL,
    bucket_id  TEXT NOT NULL REFERENCES goal_buckets (id),
    target     TEXT,
    actual     TEXT,
    deleted_at TEXT
) STRICT;
CREATE UNIQUE INDEX goal_amounts_live ON goal_amounts (year, bucket_id) WHERE deleted_at IS NULL;
