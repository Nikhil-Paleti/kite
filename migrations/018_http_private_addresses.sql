-- Reaching private addresses is now one setting for everything kite
-- fetches (feeds, sources, shared links), not only shared links.
UPDATE settings SET key = 'http.private_addresses'
    WHERE key = 'share.private_addresses';
