SELECT json_object(
    'reason', reason, 'events', CAST(total(events) AS INTEGER),
    'last_seen', strftime('%FT%TZ', max(at), 'unixepoch'))
FROM loss GROUP BY reason ORDER BY total(events) DESC
