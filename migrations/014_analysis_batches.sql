-- Analysis: each item is analyzed once for every interest it's filed under
-- (an item_interests row with no score is waiting). An analyzer, kite's
-- own run through an API or an agent over MCP, takes a batch of waiting
-- items; while the batch holds them nobody else gets them, and when it
-- runs out (analysis.lease_minutes) they go back to the queue.
CREATE TABLE batches (
    id       INTEGER PRIMARY KEY,
    taken_by TEXT NOT NULL,
    taken_at INTEGER NOT NULL,
    -- When its items go back to the queue, in ms since the epoch.
    until    INTEGER NOT NULL
) STRICT;

ALTER TABLE items ADD COLUMN batch_id INTEGER REFERENCES batches (id) ON DELETE SET NULL;

-- Items already in kite: filed under what their source feeds now, and
-- analyzed afresh, newest first, by whichever analyzer you set up.
INSERT OR IGNORE INTO item_interests (item_id, interest_id)
    SELECT i.id, n.id
    FROM items i
    JOIN sources s ON s.id = i.source_id
    JOIN interests n ON n.gone = 0 AND n.enabled = 1
    WHERE s.all_interests = 1
       OR EXISTS (SELECT 1 FROM source_interests x
                  WHERE x.source_id = s.id AND x.interest_id = n.id);
UPDATE item_interests
    SET score = NULL, summary = NULL, why = NULL, scored_by = NULL, scored_at = NULL;
