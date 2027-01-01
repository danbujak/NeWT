-- 0021: a row of the income editor can be kept before its amount is known
-- (spec 036). Its amount is stored as 0 and nothing adds it up.

ALTER TABLE income_lines
    ADD COLUMN blank INTEGER NOT NULL DEFAULT 0 CHECK (blank IN (0, 1));
