-- 0008: retirement levels and sources (spec 031). Rates are fractions and
-- amounts are CAD, both exact decimal text.

CREATE TABLE retirement_levels (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    income     TEXT NOT NULL,
    monthly    TEXT,
    deleted_at TEXT
) STRICT;

CREATE TABLE retirement_sources (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    note       TEXT,
    kind       TEXT NOT NULL CHECK (kind IN ('investment', 'real_estate', 'residence')),
    total_rate TEXT NOT NULL,
    cash_rate  TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    deleted_at TEXT
) STRICT;

ALTER TABLE goal_buckets ADD COLUMN source_id TEXT REFERENCES retirement_sources (id);
ALTER TABLE accounts ADD COLUMN is_home INTEGER NOT NULL DEFAULT 0;
