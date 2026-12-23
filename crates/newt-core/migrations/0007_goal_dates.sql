-- 0007: goal sets have a date instead of a year (spec 029). A year's figures
-- become those of 31 December of that year; IDs and amounts are unchanged.
-- Today's net rental income gets its own setting, taken from this year's.

DROP INDEX goal_years_live_year;
ALTER TABLE goal_years ADD COLUMN date TEXT NOT NULL DEFAULT '';
UPDATE goal_years SET date = printf('%04d-12-31', year);
ALTER TABLE goal_years DROP COLUMN year;
CREATE UNIQUE INDEX goal_years_live_date ON goal_years (date) WHERE deleted_at IS NULL;

DROP INDEX goal_amounts_live;
ALTER TABLE goal_amounts ADD COLUMN date TEXT NOT NULL DEFAULT '';
UPDATE goal_amounts SET date = printf('%04d-12-31', year);
ALTER TABLE goal_amounts DROP COLUMN year;
CREATE UNIQUE INDEX goal_amounts_live ON goal_amounts (date, bucket_id) WHERE deleted_at IS NULL;

INSERT INTO settings (key, value)
SELECT 'goals_rent_now', rent_actual FROM goal_years
WHERE deleted_at IS NULL AND rent_actual IS NOT NULL
  AND date = strftime('%Y', 'now', 'localtime') || '-12-31';
