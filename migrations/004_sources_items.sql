-- Where kite looks for new things, and what it found.

-- A source is one place kite reads on a schedule: a feed, Hacker News, a
-- search. `config` is JSON whose shape depends on `kind`. A source tied to
-- an interest files everything it finds under that interest.
CREATE TABLE sources (
    id            INTEGER PRIMARY KEY,
    kind          TEXT NOT NULL,
    name          TEXT NOT NULL,
    config        TEXT NOT NULL DEFAULT '{}',
    interest_id   TEXT REFERENCES interests (id),
    every_minutes INTEGER NOT NULL,
    enabled       INTEGER NOT NULL DEFAULT 1,
    -- When to read it next, in ms since the epoch; 0 means now.
    next_at       INTEGER NOT NULL DEFAULT 0,
    -- Failures in a row, for backing off.
    fails         INTEGER NOT NULL DEFAULT 0,
    last_at       INTEGER,
    last_ok       INTEGER,
    last_message  TEXT NOT NULL DEFAULT '',
    created_at    INTEGER NOT NULL
) STRICT;

-- One thing kite found, once, however many sources found it. `url` is the
-- canonical address used to spot repeats; `link` is the address to open.
CREATE TABLE items (
    id           INTEGER PRIMARY KEY,
    url          TEXT NOT NULL UNIQUE,
    link         TEXT NOT NULL,
    title        TEXT NOT NULL,
    text         TEXT NOT NULL DEFAULT '',
    author       TEXT NOT NULL DEFAULT '',
    thumbnail    TEXT NOT NULL DEFAULT '',
    -- The kind of source that found it first: rss, hn_front, hn_search, ...
    kind         TEXT NOT NULL,
    points       INTEGER,
    comments_url TEXT NOT NULL DEFAULT '',
    source_id    INTEGER REFERENCES sources (id) ON DELETE SET NULL,
    published_at INTEGER,
    found_at     INTEGER NOT NULL,
    read_at      INTEGER,
    saved_at     INTEGER,
    hidden_at    INTEGER,
    -- Your thumbs: 1 up, -1 down, 0 none.
    feedback     INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE INDEX items_by_found ON items (found_at);

-- Which interests an item belongs to, and (once scored) how well it fits.
CREATE TABLE item_interests (
    item_id     INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    interest_id TEXT NOT NULL REFERENCES interests (id),
    -- The watch terms it matched, as a JSON list.
    matched     TEXT NOT NULL DEFAULT '[]',
    score       REAL,
    summary     TEXT,
    why         TEXT,
    scored_by   TEXT,
    scored_at   INTEGER,
    PRIMARY KEY (item_id, interest_id)
) STRICT;

CREATE INDEX item_interests_by_interest ON item_interests (interest_id, item_id);
