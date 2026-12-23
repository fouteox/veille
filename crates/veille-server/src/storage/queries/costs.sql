-- The queries, or the hosts of the outgoing requests, that took the most time. "$": the requested kind.
-- The sums first, then the percentiles of the shown rows only: merging every sketch costs much more than
-- reading two columns.
WITH ranked AS (
    SELECT key, sum(est_calls) AS hits, sum(est_errors) AS failures, sum(est_us) AS total_us,
        sum(sum(est_us)) OVER () AS overall_us
    FROM recent WHERE kind IN ($)
    GROUP BY key HAVING hits > 0 ORDER BY total_us DESC, key LIMIT 100
)
SELECT json_object(
    'key', format('%u', key), 'label', (SELECT text FROM label WHERE label.key = recent.key),
    'hits', CAST(round(hits) AS INTEGER), 'failures', CAST(round(failures) AS INTEGER),
    'total_us', total_us, 'overall_us', overall_us, 'mean_us', total_us / hits,
    'p95_us', CAST(round(sketch_percentile(durations, 0.95)) AS INTEGER),
    'trace_id', nullif(format('%u', arg_max(trace_id, iif(trace_id, start, NULL))), '0'))
FROM recent JOIN ranked USING (key) WHERE kind IN ($)
GROUP BY key ORDER BY total_us DESC, key
