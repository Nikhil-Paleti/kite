-- kite only reads slate now. A read-write token can read too, so keep the
-- write token as slate.token where that was empty; then drop the settings
-- for sending ideas to slate.
INSERT INTO settings (key, value, updated_at)
SELECT 'slate.token', value, updated_at FROM settings
 WHERE key = 'slate.write_token' AND value NOT IN ('""', 'null')
ON CONFLICT (key) DO NOTHING;
DELETE FROM settings WHERE key IN ('slate.write_token', 'slate.ideas_space');
