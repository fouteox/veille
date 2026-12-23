-- The runs of a job, a command or a scheduled task. "$": the requested order.
SELECT json_object(
    'started_at', strftime('%FT%TZ', start_us / 1000000, 'unixepoch'), 'kind', kind_name(kind),
    'status', status, 'flags', flags, 'duration_us', duration_us, 'attempt', attempt, 'waited_us', waited_us,
    'queue', queue, 'server', server, 'release', release, 'query_count', query_count, 'query_us', query_us,
    'trace_id', iif(flags & 1, format('%u', trace_id), NULL))
FROM run ORDER BY $ DESC LIMIT 100
