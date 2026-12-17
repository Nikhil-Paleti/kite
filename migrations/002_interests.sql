-- Your interests, as slate last said. kite only reads them; slate is where
-- you change them. An interest slate no longer lists stays here with
-- `gone` set, so what kite found for it isn't orphaned.
CREATE TABLE interests (
    id        TEXT PRIMARY KEY, -- slate's id
    name      TEXT NOT NULL,
    why       TEXT NOT NULL DEFAULT '',
    notes     TEXT NOT NULL DEFAULT '',
    state     TEXT NOT NULL,    -- active, someday or archived
    spaces    TEXT NOT NULL DEFAULT '[]', -- JSON: space keys, like ["WRK"]
    position  TEXT NOT NULL DEFAULT '',
    gone      INTEGER NOT NULL DEFAULT 0,
    synced_at INTEGER NOT NULL  -- ms since the epoch
) STRICT;

-- The last time kite read slate, and how it went. One row.
CREATE TABLE slate_sync (
    id      INTEGER PRIMARY KEY CHECK (id = 1),
    at      INTEGER NOT NULL,
    ok      INTEGER NOT NULL,
    message TEXT NOT NULL
) STRICT;
