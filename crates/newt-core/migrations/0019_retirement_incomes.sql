-- 0019: pensions and other retirement income (spec 043). Amounts are a year,
-- before tax, as exact decimal text marked like other typed figures (spec 032).

CREATE TABLE retirement_incomes (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    amount     TEXT NOT NULL,
    start_age  INTEGER NOT NULL,
    end_age    INTEGER,
    indexed    INTEGER NOT NULL,
    deleted_at TEXT
) STRICT;
