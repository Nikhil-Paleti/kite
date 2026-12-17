-- Interests get a rank you set by dragging them into order: 1 matters
-- most. Scoring and the Today digest weigh items by it. Every interest
-- starts in the order kite already showed them. `position` was slate's
-- order and goes.
ALTER TABLE interests ADD COLUMN rank INTEGER NOT NULL DEFAULT 0;

UPDATE interests SET rank = (
    SELECT o.r FROM (
        SELECT id, row_number() OVER (
            ORDER BY gone, position = '', position, name COLLATE NOCASE
        ) AS r
        FROM interests
    ) o
    WHERE o.id = interests.id
);

ALTER TABLE interests DROP COLUMN position;
