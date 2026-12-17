-- Watch terms: the words kite looks for on your behalf, per interest. They
-- live in kite, not slate: they're about finding things, not about you.
CREATE TABLE watch_terms (
    interest_id TEXT NOT NULL REFERENCES interests (id),
    term        TEXT NOT NULL,
    position    INTEGER NOT NULL,
    PRIMARY KEY (interest_id, term)
) STRICT;
