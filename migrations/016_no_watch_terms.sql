-- Items reach interests only through the sources that feed them, and the
-- analyzer decides how well each fits, so watch terms and the words an
-- item matched go.
DROP TABLE watch_terms;
ALTER TABLE item_interests DROP COLUMN matched;
-- Nor does a source drop what mentions no watch term.
UPDATE sources SET config = json_remove(config, '$.only_matching');
