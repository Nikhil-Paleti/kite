-- How kite's own background jobs (endpoint scoring, ideas) last went.
CREATE TABLE jobs (
    name    TEXT PRIMARY KEY,
    last_at INTEGER NOT NULL,
    ok      INTEGER NOT NULL,
    message TEXT NOT NULL DEFAULT ''
) STRICT;
