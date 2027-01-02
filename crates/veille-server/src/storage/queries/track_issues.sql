-- Files the entries ?1 (excluded) to ?2 (included) of the attached "day" under the issues they report.
-- ?3: the present, which a clock ahead must not exceed. ?4: the day of this file.
-- "$": the number of the last issue, if it is gone. Null otherwise: SQLite then chooses the next one.
WITH waiting AS (
    -- Not many issues wait. Named, their index answers alone, instead of a row of "issue" for each error.
    SELECT type, entry_kind, entry_key, query_key, class, location, after_deployment
    FROM issue INDEXED BY issue_waiting WHERE after_deployment IS NOT NULL
), dated AS (
    SELECT symptom.*, min(start_us, ?3) AS at,
        -- Resolved at the next deployment, an issue waits for a version met since. An unknown one may be new.
        coalesce(deployment.id > after_deployment, true) AS counts
    FROM day.symptom LEFT JOIN waiting USING (type, entry_kind, entry_key, query_key, class, location)
        LEFT JOIN day.source ON after_deployment IS NOT NULL AND source.id = symptom.source
        LEFT JOIN deployment ON deployment.release = source.release
    WHERE symptom.id > ?1 AND symptom.id <= ?2
), grouped AS (
    SELECT type, entry_kind, entry_key, query_key, class, location, min(at) AS first_us, max(at) AS last_us,
        count(*) AS hits, last_five(at) FILTER (WHERE counts) AS latest,
        arg_max(trace_id, iif(flags & 1, at, NULL)) AS trace_id, max(iif(flags & 1, at, 0)) AS trace_us,
        arg_max(id, at) AS last,
        json_group_array(DISTINCT user) FILTER (WHERE user <> 0) AS users,
        arg_max(source, -at) AS first_source
    FROM dated GROUP BY type, entry_kind, entry_key, query_key, class, location
), last_entry AS MATERIALIZED (
    SELECT g.*, row_number() OVER () AS position, e.trace_id AS last_trace, e.entry_id, e.key, e.source, e.failure,
        e.status, e.duration_us, e.repeat_max, e.repeat_location,
        -- A failed outgoing request only explains a failure without an exception, even logged, or an exception
        -- of the HTTP client. Anywhere else, an ordinary 404 would pass for the cause.
        type <= 2 AND (class = '' OR class GLOB 'Illuminate\Http\Client\*' OR (class GLOB 'Log::*' AND status >= 500))
            AS has_request
    FROM grouped AS g JOIN day.entry AS e ON e.id = g.last
), request AS MATERIALIZED (
    -- Once for each entry, whatever the number of its issues.
    SELECT last_trace, entry_id, (
        -- A package sends a thousand details with an entry at most.
        SELECT worst_request(block) FROM (
            SELECT block FROM day.detail WHERE trace_id = last_trace AND detail.entry_id = wanted.entry_id LIMIT 1000
        )
    ) AS request
    FROM (SELECT DISTINCT last_trace, entry_id FROM last_entry WHERE has_request) AS wanted
), described AS (
    SELECT last_entry.*, iif(has_request, request, NULL) AS request
    FROM last_entry LEFT JOIN request USING (last_trace, entry_id)
)
INSERT INTO issue (id, type, entry_kind, entry_key, query_key, class, location, first_us, last_us, hits, latest,
    trace_id, trace_us, trace_day, users, first_release, last_release, label, query, message, stack,
    status, duration_us, repeats, query_location, cause_host, cause_status)
SELECT position + $, type, entry_kind, entry_key, query_key, d.class, d.location, first_us, last_us, hits, latest,
    trace_id, trace_us, ?4, (SELECT json_group_array(value) FROM (SELECT value FROM json_each(users) LIMIT 101)),
    (SELECT release FROM day.source WHERE id = first_source),
    (SELECT release FROM day.source WHERE id = d.source),
    coalesce((SELECT text FROM day.label WHERE label.key = d.key), ''),
    coalesce((SELECT text FROM day.label WHERE label.key = d.query_key), ''),
    coalesce(message, ''), coalesce(stack, ''),
    status, duration_us, repeat_max,
    coalesce((SELECT text FROM day.label WHERE label.key = d.repeat_location AND type = 4), ''),
    coalesce((SELECT text FROM day.label WHERE label.key = request ->> 1), ''), coalesce(request ->> 0, 0)
FROM described AS d LEFT JOIN day.failure AS f ON f.id = d.failure
WHERE true
ON CONFLICT DO UPDATE SET
    first_us = min(first_us, excluded.first_us), last_us = max(last_us, excluded.last_us),
    hits = hits + excluded.hits,
    latest = (
        SELECT last_five(value) FROM (
            SELECT value FROM json_each(latest) UNION ALL SELECT value FROM json_each(excluded.latest)
        )
    ),
    -- One more than the shown count at most, to know that it is exceeded.
    users = (
        SELECT json_group_array(value) FROM (
            SELECT value FROM json_each(users) UNION SELECT value FROM json_each(excluded.users) LIMIT 101
        )
    ),
    first_release = iif(excluded.first_us < first_us, excluded.first_release, first_release),
    last_release = iif(excluded.last_us >= last_us, excluded.last_release, last_release),
    trace_id = iif(excluded.trace_us >= trace_us, excluded.trace_id, trace_id),
    trace_day = iif(excluded.trace_us >= trace_us, excluded.trace_day, trace_day),
    trace_us = max(trace_us, excluded.trace_us),
    label = iif(excluded.last_us >= last_us, excluded.label, label),
    query = iif(excluded.query <> '', excluded.query, query),
    message = iif(excluded.last_us >= last_us, excluded.message, message),
    stack = iif(excluded.last_us >= last_us, excluded.stack, stack),
    status = iif(excluded.last_us >= last_us, excluded.status, status),
    duration_us = iif(excluded.last_us >= last_us, excluded.duration_us, duration_us),
    repeats = iif(excluded.last_us >= last_us, excluded.repeats, repeats),
    query_location = iif(excluded.last_us >= last_us, excluded.query_location, query_location),
    cause_host = iif(excluded.last_us >= last_us, excluded.cause_host, cause_host),
    cause_status = iif(excluded.last_us >= last_us, excluded.cause_status, cause_status)
