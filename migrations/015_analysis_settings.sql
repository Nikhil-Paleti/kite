-- Scoring is now analysis: the API settings keep their values under new
-- names, and "items per request" is the batch size.
UPDATE settings SET key = 'analysis.' || substr(key, length('scoring.') + 1)
    WHERE key IN ('scoring.endpoint_url', 'scoring.endpoint_key', 'scoring.model',
                  'scoring.every_minutes', 'scoring.daily_items', 'scoring.feedback_examples');
UPDATE settings SET key = 'analysis.batch_size' WHERE key = 'scoring.items_per_request';
