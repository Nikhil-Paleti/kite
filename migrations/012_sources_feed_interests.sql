-- A source feeds a set of interests: every interest that's on (the
-- default, which takes in interests you add later), or the ones you pick.
-- A source that was tied to one interest now feeds just that one.
ALTER TABLE sources ADD COLUMN all_interests INTEGER NOT NULL DEFAULT 1;

CREATE TABLE source_interests (
    source_id   INTEGER NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    interest_id TEXT NOT NULL REFERENCES interests (id),
    PRIMARY KEY (source_id, interest_id)
) STRICT;

INSERT INTO source_interests (source_id, interest_id)
    SELECT id, interest_id FROM sources WHERE interest_id IS NOT NULL;
UPDATE sources SET all_interests = 0 WHERE interest_id IS NOT NULL;

-- Searches take their own words now, one search per line. Each starts
-- with the watch terms it searched for (an interest's name when it had
-- none), so it keeps finding what it found before.
UPDATE sources SET config = json_set(config, '$.queries', json((
    SELECT json_group_array(DISTINCT t) FROM (
        SELECT w.term AS t FROM watch_terms w JOIN interests n ON n.id = w.interest_id
        WHERE n.gone = 0
          AND (n.id = sources.interest_id OR (sources.interest_id IS NULL AND n.enabled = 1))
        UNION ALL
        SELECT n.name FROM interests n
        WHERE n.gone = 0
          AND NOT EXISTS (SELECT 1 FROM watch_terms w WHERE w.interest_id = n.id)
          AND (n.id = sources.interest_id OR (sources.interest_id IS NULL AND n.enabled = 1))
    ))))
WHERE kind IN ('hn_search', 'youtube_search');

-- The old column stays (SQLite can't drop a column a key refers to) but
-- nothing reads it.
UPDATE sources SET interest_id = NULL;
