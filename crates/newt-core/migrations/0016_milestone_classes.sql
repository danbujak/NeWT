-- 0016: what a passed milestone recorded by asset class (spec 037).

CREATE TABLE goal_classes (
    id             TEXT PRIMARY KEY NOT NULL,
    date           TEXT NOT NULL,
    asset_class_id TEXT NOT NULL REFERENCES asset_classes (id),
    target         TEXT,
    actual         TEXT,
    estimated      INTEGER NOT NULL DEFAULT 0,
    deleted_at     TEXT
) STRICT;
CREATE UNIQUE INDEX goal_classes_live ON goal_classes (date, asset_class_id) WHERE deleted_at IS NULL;
