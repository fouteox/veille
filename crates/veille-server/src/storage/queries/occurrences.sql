-- The last occurrences of an issue. Its message can change from one to the next.
SELECT json_object(
    'occurred_at', strftime('%FT%TZ', start_us / 1000000, 'unixepoch'), 'kind', kind_name(kind),
    'label', coalesce((SELECT text FROM label WHERE label.key = occurrence.key LIMIT 1), ''),
    'message', message, 'status', status, 'flags', flags, 'duration_us', duration_us, 'repeats', repeat_max,
    'attempt', attempt, 'waited_us', waited_us, 'queue', queue, 'server', server, 'release', release,
    'trace_id', iif(flags & 1, format('%u', trace_id), NULL))
FROM occurrence ORDER BY start_us DESC LIMIT 20
