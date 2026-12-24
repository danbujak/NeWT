-- 0013: retirement sources are made of asset classes (spec 037).
--
-- The bucket columns are kept. Where buckets were placed in sources, a flag
-- asks Rust to carry that over to the classes through the logged write path
-- when the database is opened (retirement_carry.rs).

ALTER TABLE asset_classes ADD COLUMN source_id TEXT REFERENCES retirement_sources (id);

INSERT OR REPLACE INTO local_settings (key, value)
    SELECT 'carry_bucket_sources', '1'
    WHERE EXISTS (SELECT 1 FROM goal_buckets WHERE source_id IS NOT NULL AND deleted_at IS NULL);
