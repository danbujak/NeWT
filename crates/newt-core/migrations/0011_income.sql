-- 0011: yearly income (spec 036). Amounts and rates are exact decimal text.
-- A line's amount is signed: money in is positive. A year's figures are CAD.

CREATE TABLE income_categories (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    type       TEXT NOT NULL
        CHECK (type IN ('income', 'deductions', 'saving', 'spending', 'rental')),
    counts_as  TEXT NOT NULL
        CHECK (counts_as IN ('salary', 'interest', 'capital_gains', 'rent',
                             'rental_cost', 'rental_tax', 'none')),
    direction  TEXT NOT NULL CHECK (direction IN ('in', 'out')),
    sort_order INTEGER NOT NULL,
    deleted_at TEXT
) STRICT;

CREATE TABLE income_lines (
    id          TEXT PRIMARY KEY NOT NULL,
    year        INTEGER NOT NULL,
    date        TEXT NOT NULL,
    category_id TEXT NOT NULL REFERENCES income_categories (id),
    amount      TEXT NOT NULL,
    currency    TEXT NOT NULL CHECK (currency IN ('CAD', 'USD')),
    rate        TEXT,
    source      TEXT,
    note        TEXT,
    -- A total for the whole year, rather than a payment on its date.
    whole_year  INTEGER NOT NULL DEFAULT 0 CHECK (whole_year IN (0, 1)),
    deleted_at  TEXT
) STRICT;

CREATE INDEX income_lines_year ON income_lines (year);

CREATE TABLE income_years (
    id             TEXT PRIMARY KEY NOT NULL,
    year           INTEGER NOT NULL,
    usd_rate       TEXT,
    salary         TEXT,
    gross_rent     TEXT,
    interest       TEXT,
    gross          TEXT,
    net_salary     TEXT,
    net_rental     TEXT,
    net_interest   TEXT,
    net            TEXT,
    total_tax      TEXT,
    take_home      TEXT,
    capital_gains  TEXT,
    at_close       TEXT,
    savings_growth TEXT,
    deleted_at     TEXT
) STRICT;

CREATE UNIQUE INDEX income_years_year ON income_years (year) WHERE deleted_at IS NULL;

-- A year's average USD to CAD rate, worked out from the Bank of Canada's daily
-- rates up to `through`. A typed rate on the year overrides it.
CREATE TABLE income_rates (
    id         TEXT PRIMARY KEY NOT NULL,
    year       INTEGER NOT NULL,
    rate       TEXT NOT NULL,
    through    TEXT NOT NULL,
    fetched_on TEXT NOT NULL,
    deleted_at TEXT
) STRICT;

CREATE UNIQUE INDEX income_rates_year ON income_rates (year) WHERE deleted_at IS NULL;
