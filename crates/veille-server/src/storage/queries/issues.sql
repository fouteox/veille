-- The issues in a state, or a single one: "$". Errors first, then slow requests and N+1.
-- ?1: the oldest kept day. The trace of an older file no longer exists.
-- ?2: with its stack, which weighs more than all the rest. Only the page of an issue shows it.
SELECT json_object(
    'id', id, 'type', issue_type(type),
    'state', CASE state WHEN 0 THEN 'todo' WHEN 2 THEN 'ignored'
        ELSE iif(after_deployment = (SELECT max(id) FROM deployment), 'next_deployment', 'resolved') END,
    'newest_release', coalesce((SELECT release FROM deployment ORDER BY id DESC LIMIT 1), ''),
    'reopened', json(iif(state <> choice, 'true', 'false')),
    'entry_kind', kind_name(entry_kind), 'label', label, 'exception_class', class, 'message', message,
    'stack', iif(?2, stack, ''), 'query', query, 'query_location', query_location, 'hits', hits,
    'users', json_array_length(users),
    'first_seen', strftime('%FT%TZ', first_us / 1000000, 'unixepoch'),
    'last_seen', strftime('%FT%TZ', last_us / 1000000, 'unixepoch'),
    'first_release', first_release, 'last_release', last_release,
    'status', status, 'duration_us', duration_us, 'repeats', repeats,
    -- What the occurrence exceeded, in the same unit: µs of a slow request, executions of a query.
    'limit', CASE type WHEN 3 THEN 1000000 WHEN 4 THEN 5 ELSE 0 END,
    'cause_host', cause_host, 'cause_status', cause_status,
    'trace_id', nullif(format('%u', iif(trace_day >= ?1, trace_id, 0)), '0'),
    'scheduled_at', strftime('%FT%TZ', scheduled_at, 'unixepoch'),
    'next_run_at', strftime('%FT%TZ', next_run_at, 'unixepoch'))
FROM (
    -- Only the numbers are sorted. With the texts, SQLite would first write those of every issue to the disk, which
    -- may be full. The limit removes nothing: without one, SQLite may ignore this order.
    SELECT id AS shown FROM issue WHERE raised_us > 0 AND $ ORDER BY type IN (3, 4), raised_us DESC, id LIMIT -1
) CROSS JOIN issue ON issue.id = shown
