SELECT json_object(
    'label', coalesce((SELECT text FROM label WHERE label.key = slow_request.key), ''), 'status', status,
    'duration_us', duration_us, 'occurred_at', strftime('%FT%TZ', start_us / 1000000, 'unixepoch'),
    'trace_id', format('%u', trace_id))
FROM slow_request ORDER BY duration_us DESC, trace_id LIMIT 100
