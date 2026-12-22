-- 0004: general securities, the holdings that stand for "one balance" (spec 027).
--
-- SQLite can't drop NOT NULL or widen a CHECK in place, so `securities` is
-- rebuilt. `entry_holdings` refers to it, so foreign keys are checked when the
-- transaction commits, not while the old table is gone.
--
-- `entry_parts` stays: an older database keeps its balances there until NeWT
-- converts them when it is opened (convert.rs).

PRAGMA defer_foreign_keys = ON;

CREATE TABLE securities_old AS SELECT * FROM securities;
DROP TABLE securities;
CREATE TABLE securities (
    id             TEXT PRIMARY KEY NOT NULL,
    kind           TEXT NOT NULL CHECK (kind IN ('currency', 'cash_like', 'invested', 'other')),
    symbol         TEXT,
    exchange       TEXT,
    name           TEXT NOT NULL,
    currency       TEXT NOT NULL,
    asset_class_id TEXT REFERENCES asset_classes (id),
    notes          TEXT,
    deleted_at     TEXT,
    general        INTEGER NOT NULL DEFAULT 0 CHECK (general IN (0, 1)),
    CHECK (general = 1 OR (asset_class_id IS NOT NULL AND kind != 'other'))
) STRICT;
-- Putting the same IDs back under the same name satisfies the deferred check.
INSERT INTO securities
    (id, kind, symbol, exchange, name, currency, asset_class_id, notes, deleted_at)
    SELECT id, kind, symbol, exchange, name, currency, asset_class_id, notes, deleted_at
    FROM securities_old;
DROP TABLE securities_old;

CREATE UNIQUE INDEX securities_live_symbol ON securities (lower(symbol), coalesce(exchange, ''))
    WHERE deleted_at IS NULL AND symbol IS NOT NULL;
CREATE UNIQUE INDEX securities_live_currency ON securities (currency)
    WHERE deleted_at IS NULL AND kind = 'currency';
CREATE UNIQUE INDEX securities_live_general ON securities (kind, currency)
    WHERE deleted_at IS NULL AND general = 1;
CREATE INDEX securities_class ON securities (asset_class_id);
