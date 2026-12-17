-- Interests you add in kite, beside those from slate, and a switch on each:
-- kite fetches, scores and makes ideas only for the ones switched on. slate
-- never changes the switch; a new slate interest starts on when it's active.
ALTER TABLE interests ADD COLUMN origin TEXT NOT NULL DEFAULT 'slate'; -- slate or kite
ALTER TABLE interests ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1;
UPDATE interests SET enabled = (state = 'active');
