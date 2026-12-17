-- kite keeps its own interests now and doesn't read slate. The interests
-- it read from slate stay, as kite's own, with their why; slate's notes,
-- where there were any, join the why so nothing you wrote is lost. What
-- only slate used goes: each interest's slate state, spaces and origin,
-- the sync record and the slate settings.
UPDATE interests
   SET why = CASE WHEN trim(why) = '' THEN trim(notes)
                  ELSE trim(why) || char(10) || char(10) || trim(notes) END
 WHERE trim(notes) != '';
ALTER TABLE interests DROP COLUMN notes;
ALTER TABLE interests DROP COLUMN state;
ALTER TABLE interests DROP COLUMN spaces;
ALTER TABLE interests DROP COLUMN origin;
ALTER TABLE interests DROP COLUMN synced_at;
DROP TABLE slate_sync;
DELETE FROM settings WHERE key LIKE 'slate.%';
