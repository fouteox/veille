-- The double minus takes the highest of the two middle values when their number is even.
SELECT json_object(
    'label', coalesce((SELECT text FROM label WHERE label.key = entry_key), ''), 'kind', kind_name(kind),
    'query', (SELECT text FROM label WHERE label.key = repeat_key),
    -- The line of the application that repeats it, in the last entry.
    'query_location', coalesce((SELECT text FROM label WHERE label.key = repeat_location), ''),
    'entries', entries, 'median', median, 'max', most, 'total', total,
    'trace_id', nullif(format('%u', trace_id), '0'),
    'issue', (
        SELECT id FROM main.issue WHERE type = 4 AND entry_kind = repeated.kind AND issue.entry_key = repeated.entry_key
            AND query_key = repeat_key AND raised_us > 0
    ))
FROM (
    SELECT key AS entry_key, kind, repeat_key, count(*) AS entries,
        CAST(-percentile_disc(-repeat_max, 0.5) AS INTEGER) AS median, max(repeat_max) AS most,
        sum(repeat_max) AS total, arg_max(repeat_location, start_us) AS repeat_location,
        arg_max(trace_id, iif(flags & 1, repeat_max, NULL)) AS trace_id
    FROM repeated_query GROUP BY kind, key, repeat_key
) AS repeated
ORDER BY total DESC, 1 LIMIT 100
