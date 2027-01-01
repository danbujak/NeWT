-- 0024: the total cost of a holding (spec 047), in its security's currency.

ALTER TABLE entry_holdings ADD COLUMN cost TEXT;
