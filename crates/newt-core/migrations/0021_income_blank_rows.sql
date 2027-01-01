-- 0021: a row of the income editor can be kept before its amount is known
-- (spec 036). Its amount is stored as 0 and nothing adds it up. A line also
-- covers a range of days, from `from_date` to `date`; without one it is a
-- whole year from 1 January, else the one day.

ALTER TABLE income_lines
    ADD COLUMN blank INTEGER NOT NULL DEFAULT 0 CHECK (blank IN (0, 1));
ALTER TABLE income_lines ADD COLUMN from_date TEXT;
