-- Ideas: what a scorer made of a week's items under one interest, kept
-- until you send one to slate as a task or set it aside.
CREATE TABLE ideas (
    id           INTEGER PRIMARY KEY,
    interest_id  TEXT NOT NULL REFERENCES interests (id),
    title        TEXT NOT NULL,
    body         TEXT NOT NULL DEFAULT '',
    -- The items it draws on, as a JSON list of ids.
    items        TEXT NOT NULL DEFAULT '[]',
    made_by      TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    -- The slate task it became, like PER-31.
    task         TEXT,
    sent_at      INTEGER,
    dismissed_at INTEGER
) STRICT;
CREATE INDEX ideas_by_interest ON ideas (interest_id, id);
