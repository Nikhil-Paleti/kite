-- What a source remembers between pulls so it asks only for what changed:
-- a feed's ETag and Last-Modified, when each search last ran. JSON, kept
-- by kite; changing how a source is read clears it.
ALTER TABLE sources ADD COLUMN cursor TEXT NOT NULL DEFAULT '{}';
