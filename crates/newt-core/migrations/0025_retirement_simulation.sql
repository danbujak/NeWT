-- 0025: retirement plans, their saved results, and how each asset class's
-- money behaves in the simulation (spec 048). Amounts and rates are exact
-- decimal text, amounts marked like other typed figures (spec 032); rates are
-- fractions.
--
-- The starting classes' behaviours are written by Rust through the logged
-- write path when the database is opened (retirement_plans.rs).

CREATE TABLE retirement_plans (
    id            TEXT PRIMARY KEY NOT NULL,
    name          TEXT NOT NULL,
    retire_age    INTEGER,
    last_age      INTEGER NOT NULL,
    must_spending TEXT,
    nice_spending TEXT NOT NULL,
    saving        TEXT,
    tax_rate      TEXT NOT NULL,
    cut_on        INTEGER NOT NULL CHECK (cut_on IN (0, 1)),
    cut_by        TEXT NOT NULL,
    cut_below     TEXT NOT NULL,
    invested_as   TEXT NOT NULL CHECK (invested_as IN ('today', 'targets')),
    lower_returns TEXT NOT NULL,
    sort_order    INTEGER NOT NULL,
    deleted_at    TEXT
) STRICT;

CREATE TABLE retirement_runs (
    id                  TEXT PRIMARY KEY NOT NULL,
    plan_id             TEXT NOT NULL REFERENCES retirement_plans (id),
    plan_name           TEXT NOT NULL,
    date                TEXT NOT NULL,
    savings             TEXT NOT NULL,
    chance              TEXT NOT NULL,
    chance_without_cuts TEXT NOT NULL,
    deleted_at          TEXT
) STRICT;

ALTER TABLE asset_classes ADD COLUMN behaves_like TEXT;

INSERT OR REPLACE INTO local_settings (key, value)
    SELECT 'set_behaves_like', '1' WHERE EXISTS (SELECT 1 FROM asset_classes);
