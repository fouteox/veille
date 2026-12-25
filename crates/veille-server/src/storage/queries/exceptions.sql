-- The same error keeps its class and the function of the application where it starts. Its message and the
-- rest of its stack can change each time: the last ones are shown. With a single max(), SQLite takes the
-- other columns from the row of this maximum.
-- The stacks of the shown rows only: sorting those of a million errors takes longer than the limit of a read.
WITH shown AS (
    SELECT class, location, message, trace_id, max(start_us) AS last, count(*) AS hits,
        count(DISTINCT nullif(user, 0)) AS users, count(DISTINCT message) AS distinct_messages
    -- The rest of the location is the route of an exhausted memory, whose issues are apart.
    FROM exception GROUP BY class, substr(location, 1, instr(location || char(10), char(10)) - 1)
    ORDER BY hits DESC, last DESC LIMIT 100
)
SELECT json_object(
    'exception_class', class, 'message', message,
    'stack', (
        SELECT stack FROM exception WHERE start_us = shown.last AND class = shown.class
            AND location = shown.location AND message = shown.message LIMIT 1
    ),
    'hits', hits, 'users', users, 'distinct_messages', distinct_messages,
    'last_seen', strftime('%FT%TZ', last / 1000000, 'unixepoch'),
    'trace_id', nullif(format('%u', trace_id), '0'),
    'issue', issue.id)
FROM shown LEFT JOIN (
    -- A job that fails has an issue of its own: that of the last occurrence, as the trace.
    -- The index tells the shown ones: ten thousand issues are not read, with their stacks, for a hundred rows.
    SELECT id, class, location, max(last_us) FROM main.issue
    WHERE type <= 2 AND (class, location) IN (SELECT class, location FROM shown) GROUP BY class, location
) AS issue USING (class, location)
ORDER BY hits DESC, last DESC
