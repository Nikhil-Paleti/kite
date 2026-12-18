-- "Scoring mode" only decided who makes ideas once analysis took over
-- scoring, so it becomes ideas.by with plainer values.
UPDATE settings SET key = 'ideas.by',
    value = CASE value WHEN '"endpoint"' THEN '"api"' WHEN '"mcp"' THEN '"agent"' ELSE value END
    WHERE key = 'scoring.mode';
