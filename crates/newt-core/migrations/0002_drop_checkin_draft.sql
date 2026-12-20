-- Update all no longer keeps a draft (spec 010): rows are saved as they are
-- confirmed. Delete any draft left by the first version. local_settings is
-- never logged.
DELETE FROM local_settings WHERE key = 'checkin_draft';
