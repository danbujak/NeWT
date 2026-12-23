-- 0010: series worked out from a starting amount, a yearly saving and a growth
-- rate (spec 033). All five are NULL for a series typed point by point.
-- Amounts are exact decimal text, `USD n` when typed in USD; rates are
-- fractions.

ALTER TABLE series ADD COLUMN start_date TEXT;
ALTER TABLE series ADD COLUMN start_amount TEXT;
ALTER TABLE series ADD COLUMN saving TEXT;
ALTER TABLE series ADD COLUMN growth TEXT;
ALTER TABLE series ADD COLUMN saving_raise TEXT;
