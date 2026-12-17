-- Settings: everything you tune lives here, not in code or flags. One row
-- per setting you changed; a setting with no row has its default.
CREATE TABLE settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,   -- JSON
    updated_at INTEGER NOT NULL -- ms since the epoch
) STRICT;
