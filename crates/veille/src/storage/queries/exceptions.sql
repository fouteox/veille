-- The same error keeps its class and the function of the application where it starts. Its message and the
-- rest of its stack can change each time: the last ones are shown. With a single max(), SQLite takes the
-- other columns from the row of this maximum.
SELECT json_object(
    'exception_class', class, 'message', message, 'stack', stack, 'hits', count(*),
    'users', count(DISTINCT nullif(user, 0)), 'distinct_messages', count(DISTINCT message),
    'last_seen', strftime('%FT%TZ', max(start_us) / 1000000, 'unixepoch'),
    'trace_id', nullif(format('%u', trace_id), '0'))
FROM exception
GROUP BY class, location ORDER BY count(*) DESC, max(start_us) DESC LIMIT 100
