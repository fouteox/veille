-- The routes, or the jobs, commands and scheduled tasks, or the queues, whose duration is a wait.
-- "IN ($)": the requested kinds. A task can have the name of the job it starts: the kind tells them apart.
-- "ORDER BY $": what matters most, which the limit keeps.
-- "client_errors": the 4xx responses of a route, which are not failures.
WITH client_error AS (
    SELECT key, sum(calls) AS responses, json_group_object(status, calls) AS by_status FROM (
        SELECT key, kind AS status, sum(calls) AS calls FROM recent WHERE kind BETWEEN 400 AND 499 GROUP BY key, kind
    ) GROUP BY key
)
SELECT json_object(
    'kind', kind_name(kind), 'key', format('%u', recent.key),
    'label', coalesce((SELECT text FROM label WHERE label.key = recent.key), ''),
    'hits', sum(calls), 'failures', sum(errors),
    'client_errors', coalesce(responses, 0), 'client_errors_by_status', json(coalesce(by_status, '{}')),
    'mean_us', sum(est_us) / sum(est_calls),
    'p95_us', CAST(round(sketch_percentile(durations, 0.95)) AS INTEGER),
    -- The most recent kept trace.
    'trace_id', nullif(format('%u', arg_max(trace_id, iif(trace_id, start, NULL))), '0'))
FROM recent LEFT JOIN client_error ON kind = 1 AND client_error.key = recent.key WHERE kind IN ($)
GROUP BY kind, recent.key ORDER BY $ DESC, 1 LIMIT 5000
