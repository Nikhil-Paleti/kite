-- Calls made to APIs with a daily allowance, per day (UTC), so kite
-- stays under the cap you set.
CREATE TABLE api_calls (
    api   TEXT NOT NULL,
    day   TEXT NOT NULL,
    calls INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (api, day)
) STRICT;
