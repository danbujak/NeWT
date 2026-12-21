-- 0003: holdings, asset classes and target allocations (specs 017 and 018).
--
-- Structure only. The starting asset classes, the type defaults and the
-- currency securities need UUIDv7 IDs and change-log rows, so Rust writes them
-- through the normal write path when the database is opened (seed.rs).

CREATE TABLE asset_classes (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    parent_id  TEXT REFERENCES asset_classes (id),
    sort_order INTEGER NOT NULL DEFAULT 0,
    deleted_at TEXT
) STRICT;
CREATE UNIQUE INDEX asset_classes_live_name ON asset_classes (lower(name)) WHERE deleted_at IS NULL;
CREATE INDEX asset_classes_parent ON asset_classes (parent_id);

CREATE TABLE securities (
    id             TEXT PRIMARY KEY NOT NULL,
    kind           TEXT NOT NULL CHECK (kind IN ('currency', 'cash_like', 'invested')),
    symbol         TEXT,
    exchange       TEXT,
    name           TEXT NOT NULL,
    currency       TEXT NOT NULL,
    asset_class_id TEXT NOT NULL REFERENCES asset_classes (id),
    notes          TEXT,
    deleted_at     TEXT
) STRICT;
CREATE UNIQUE INDEX securities_live_symbol ON securities (lower(symbol), coalesce(exchange, ''))
    WHERE deleted_at IS NULL AND symbol IS NOT NULL;
CREATE UNIQUE INDEX securities_live_currency ON securities (currency)
    WHERE deleted_at IS NULL AND kind = 'currency';
CREATE INDEX securities_class ON securities (asset_class_id);

CREATE TABLE entry_holdings (
    id          TEXT PRIMARY KEY NOT NULL,
    entry_id    TEXT NOT NULL REFERENCES entries (id),
    security_id TEXT NOT NULL REFERENCES securities (id),
    value       TEXT NOT NULL,
    quantity    TEXT,
    deleted_at  TEXT
) STRICT;
CREATE UNIQUE INDEX entry_holdings_live_security ON entry_holdings (entry_id, security_id)
    WHERE deleted_at IS NULL;
CREATE INDEX entry_holdings_entry ON entry_holdings (entry_id);
CREATE INDEX entry_holdings_security ON entry_holdings (security_id);

CREATE TABLE allocation_targets (
    id           TEXT PRIMARY KEY NOT NULL,
    effective_on TEXT NOT NULL,
    notes        TEXT,
    deleted_at   TEXT
) STRICT;
CREATE UNIQUE INDEX allocation_targets_live_date ON allocation_targets (effective_on)
    WHERE deleted_at IS NULL;

CREATE TABLE allocation_target_lines (
    id             TEXT PRIMARY KEY NOT NULL,
    target_id      TEXT NOT NULL REFERENCES allocation_targets (id),
    asset_class_id TEXT NOT NULL REFERENCES asset_classes (id),
    share          TEXT NOT NULL,
    deleted_at     TEXT
) STRICT;
CREATE UNIQUE INDEX allocation_target_lines_live_class ON allocation_target_lines (target_id, asset_class_id)
    WHERE deleted_at IS NULL;

ALTER TABLE account_types ADD COLUMN default_asset_class_id TEXT REFERENCES asset_classes (id);
ALTER TABLE accounts ADD COLUMN asset_class_id TEXT REFERENCES asset_classes (id);
ALTER TABLE accounts ADD COLUMN classify_by_holdings INTEGER NOT NULL DEFAULT 1
    CHECK (classify_by_holdings IN (0, 1));
