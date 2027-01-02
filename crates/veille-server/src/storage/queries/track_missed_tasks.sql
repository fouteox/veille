-- The tasks of the last known run of the scheduler, in main.schedule, whose time had passed at the run ?1 of
-- the attached "day". ?2: the start of Veille, or the end of a full disk, before which it may have missed a run.
-- ?3: the present, which a clock ahead must not exceed.
-- A task missing from the new run was removed. A task that runs again within the hour is not worth an issue.
-- The others make one, named after them. It is raised when the scheduler comes back: after a long stop, the
-- missed time would be too old for an alert.
-- "$": as in track_issues.sql.
WITH coming AS (
    SELECT value ->> 0 AS task, min(value ->> 1) AS due, min(min(start_us, ?3)) / 60000000 * 60 AS now
    FROM day.schedule AS run, json_each(tasks) WHERE run.id = ?1 GROUP BY 1
), missed AS (
    SELECT value ->> 0 AS task, min(value ->> 1) AS first, max(value ->> 1) AS last, count(*) AS hits
    FROM main.schedule, json_each(tasks) JOIN coming ON coming.task = value ->> 0
    WHERE value ->> 1 < now AND value ->> 1 > ?2 AND due - now > 3600 GROUP BY 1
)
INSERT INTO issue (id, type, entry_kind, entry_key, query_key, class, location, first_us, last_us, raised_us, hits,
    latest, trace_id, trace_us, trace_day, users, first_release, last_release, label, query, message, stack,
    scheduled_at, next_run_at)
SELECT row_number() OVER () + $, 5, 6, 0, 0, '', task, first * 1000000, last * 1000000, now * 1000000, hits,
    '[]', 0, 0, 0, '[]', '', '', task, '', '', '', last, due
FROM missed JOIN coming USING (task)
WHERE true
ON CONFLICT DO UPDATE SET last_us = excluded.last_us, raised_us = excluded.raised_us,
    hits = hits + excluded.hits, scheduled_at = excluded.scheduled_at, next_run_at = excluded.next_run_at
