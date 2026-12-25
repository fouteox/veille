-- The same error keeps its class and the function of the application where it starts. Its message and the
-- rest of its stack can change each time: the last ones are shown. With a single max(), SQLite takes the
-- other columns from the row of this maximum.
-- The stacks of the shown rows only: sorting those of a million errors takes longer than the limit of a read.
SELECT json_object(
    'exception_class', class, 'message', message,
    'stack', (
        SELECT stack FROM exception WHERE start_us = shown.last AND class = shown.class
            AND location = shown.location AND message = shown.message LIMIT 1
    ),
    'hits', hits, 'users', users, 'distinct_messages', distinct_messages,
    'last_seen', strftime('%FT%TZ', last / 1000000, 'unixepoch'),
    'trace_id', nullif(format('%u', trace_id), '0'))
FROM (
    SELECT class, location, message, trace_id, max(start_us) AS last, count(*) AS hits,
        count(DISTINCT nullif(user, 0)) AS users, count(DISTINCT message) AS distinct_messages
    -- The rest of the location is the route of an exhausted memory, whose issues are apart.
    FROM exception GROUP BY class, substr(location, 1, instr(location || char(10), char(10)) - 1)
    ORDER BY hits DESC, last DESC LIMIT 100
) AS shown
ORDER BY hits DESC, last DESC
