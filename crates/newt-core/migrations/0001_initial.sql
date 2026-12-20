-- 0001: every table from spec 001 (data model).
--
-- Conventions: IDs are UUIDv7 text; money, rates and ownership are exact
-- decimal strings (never REAL); dates are YYYY-MM-DD; timestamps are UTC
-- RFC 3339. Rows are soft deleted with deleted_at, so every unique rule
-- applies to live rows only (a partial index WHERE deleted_at IS NULL).
-- Never edit this file once it has shipped: add a new numbered migration.

CREATE TABLE account_types (
    id                TEXT PRIMARY KEY NOT NULL,
    name              TEXT NOT NULL,
    category          TEXT NOT NULL CHECK (category IN ('asset', 'liability')),
    default_part_kind TEXT NOT NULL CHECK (default_part_kind IN ('cash', 'invested', 'other')),
    sort_order        INTEGER NOT NULL DEFAULT 0,
    deleted_at        TEXT
) STRICT;
CREATE UNIQUE INDEX account_types_live_name ON account_types (name) WHERE deleted_at IS NULL;

CREATE TABLE tax_treatments (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    tax_class  TEXT NOT NULL CHECK (tax_class IN ('tax_free', 'tax_deferred', 'taxable')),
    sort_order INTEGER NOT NULL DEFAULT 0,
    deleted_at TEXT
) STRICT;
CREATE UNIQUE INDEX tax_treatments_live_name ON tax_treatments (name) WHERE deleted_at IS NULL;

CREATE TABLE account_groups (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    notes      TEXT,
    deleted_at TEXT
) STRICT;

CREATE TABLE accounts (
    id                TEXT PRIMARY KEY NOT NULL,
    name              TEXT NOT NULL,
    institution       TEXT,
    type_id           TEXT NOT NULL REFERENCES account_types (id),
    tax_treatment_id  TEXT REFERENCES tax_treatments (id),
    group_id          TEXT REFERENCES account_groups (id),
    currency          TEXT NOT NULL,
    default_ownership TEXT NOT NULL DEFAULT '1',
    credit_limit      TEXT,
    number_hint       TEXT,
    opened_on         TEXT,
    closed_on         TEXT,
    notes             TEXT,
    sort_order        INTEGER NOT NULL DEFAULT 0,
    deleted_at        TEXT
) STRICT;
CREATE INDEX accounts_type ON accounts (type_id);
CREATE INDEX accounts_group ON accounts (group_id);

CREATE TABLE checkins (
    id         TEXT PRIMARY KEY NOT NULL,
    date       TEXT NOT NULL,
    notes      TEXT,
    deleted_at TEXT
) STRICT;
CREATE INDEX checkins_date ON checkins (date);

CREATE TABLE entries (
    id         TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL REFERENCES accounts (id),
    date       TEXT NOT NULL,
    checkin_id TEXT REFERENCES checkins (id),
    ownership  TEXT NOT NULL,
    book_value TEXT,
    notes      TEXT,
    deleted_at TEXT
) STRICT;
CREATE UNIQUE INDEX entries_live_account_date ON entries (account_id, date) WHERE deleted_at IS NULL;
CREATE INDEX entries_checkin ON entries (checkin_id);

CREATE TABLE entry_parts (
    id         TEXT PRIMARY KEY NOT NULL,
    entry_id   TEXT NOT NULL REFERENCES entries (id),
    kind       TEXT NOT NULL CHECK (kind IN ('cash', 'invested', 'other')),
    currency   TEXT NOT NULL,
    amount     TEXT NOT NULL,
    deleted_at TEXT
) STRICT;
CREATE UNIQUE INDEX entry_parts_live_kind_currency ON entry_parts (entry_id, kind, currency) WHERE deleted_at IS NULL;

CREATE TABLE fx_rates (
    id            TEXT PRIMARY KEY NOT NULL,
    date          TEXT NOT NULL,
    from_currency TEXT NOT NULL,
    to_currency   TEXT NOT NULL,
    rate          TEXT NOT NULL,
    source        TEXT NOT NULL CHECK (source IN ('manual', 'import', 'bank_of_canada')),
    deleted_at    TEXT
) STRICT;
CREATE UNIQUE INDEX fx_rates_live_date_pair ON fx_rates (date, from_currency, to_currency) WHERE deleted_at IS NULL;

CREATE TABLE annotations (
    id         TEXT PRIMARY KEY NOT NULL,
    date       TEXT NOT NULL,
    account_id TEXT REFERENCES accounts (id),
    text       TEXT NOT NULL,
    deleted_at TEXT
) STRICT;

CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE local_settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE changes (
    id         TEXT PRIMARY KEY NOT NULL,
    at         TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    table_name TEXT NOT NULL,
    row_id     TEXT NOT NULL,
    op         TEXT NOT NULL CHECK (op IN ('insert', 'update', 'delete')),
    old_values TEXT,
    new_values TEXT NOT NULL
) STRICT;
CREATE INDEX changes_row ON changes (table_name, row_id);
CREATE INDEX changes_at ON changes (at);

-- The change log is append-only.
CREATE TRIGGER changes_no_update BEFORE UPDATE ON changes
BEGIN
    SELECT RAISE(ABORT, 'the change log is append-only');
END;
CREATE TRIGGER changes_no_delete BEFORE DELETE ON changes
BEGIN
    SELECT RAISE(ABORT, 'the change log is append-only');
END;
