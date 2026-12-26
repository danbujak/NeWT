-- 0017: the share of net worth in each asset class over past date ranges
-- (spec 040).

CREATE TABLE past_mix (
    id             TEXT PRIMARY KEY NOT NULL,
    from_date      TEXT NOT NULL,
    to_date        TEXT NOT NULL,
    asset_class_id TEXT NOT NULL REFERENCES asset_classes (id),
    share          TEXT NOT NULL,
    deleted_at     TEXT
) STRICT;
CREATE UNIQUE INDEX past_mix_live ON past_mix (from_date, asset_class_id) WHERE deleted_at IS NULL;
