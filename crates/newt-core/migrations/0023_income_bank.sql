-- 0023: what the owner types about one income section's bank balances (spec 036,
-- "Change in bank balance"). NULL means not typed: the change is then worked
-- out from the accounts, and no refund is taken off it.

ALTER TABLE income_sections ADD COLUMN bank_change TEXT;
ALTER TABLE income_sections ADD COLUMN bank_change_currency TEXT;
ALTER TABLE income_sections ADD COLUMN refund_received TEXT;
ALTER TABLE income_sections ADD COLUMN refund_currency TEXT;
