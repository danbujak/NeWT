-- 0012: a deduction can be left out of total tax, such as insurance
-- (spec 036). Lines' `rate` column is no longer read: every line of a year
-- converts at the year's rate.

ALTER TABLE income_categories
    ADD COLUMN not_tax INTEGER NOT NULL DEFAULT 0 CHECK (not_tax IN (0, 1));
