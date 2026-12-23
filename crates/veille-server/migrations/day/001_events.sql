-- One day of reception, complete on its own: deleting a day is deleting its file.
-- The durable file has the same tables, empty except the labels of its hours.
-- Unsigned 64-bit integers are stored as they are, so the upper half is negative.
CREATE TABLE label (key INTEGER PRIMARY KEY, text TEXT NOT NULL);

-- An error repeated without any change writes its stack once. "location": file and function of the
-- application, which gathers the same error whatever its message.
CREATE TABLE failure (
    id INTEGER PRIMARY KEY, class TEXT NOT NULL, location TEXT NOT NULL,
    message TEXT NOT NULL, stack TEXT NOT NULL
);

-- Where the entries come from: queue of a job, server and release of the application.
-- Few rows, so that each entry only keeps a small number.
CREATE TABLE source (
    id INTEGER PRIMARY KEY, queue TEXT NOT NULL, server TEXT NOT NULL, release TEXT NOT NULL,
    UNIQUE (queue, server, release)
);

CREATE TABLE entry (
    id INTEGER PRIMARY KEY, trace_id INTEGER NOT NULL, entry_id INTEGER NOT NULL,
    start_us INTEGER NOT NULL, kind INTEGER NOT NULL, key INTEGER NOT NULL,
    status INTEGER NOT NULL, duration_us INTEGER NOT NULL,
    flags INTEGER NOT NULL, query_count INTEGER NOT NULL, query_us INTEGER NOT NULL,
    repeat_max INTEGER NOT NULL, repeat_key INTEGER NOT NULL,
    -- The line of the application that repeats this query, among the labels. Zero when unknown.
    repeat_location INTEGER NOT NULL, http_count INTEGER NOT NULL,
    http_us INTEGER NOT NULL, attempt INTEGER NOT NULL, waited_us INTEGER NOT NULL,
    user INTEGER NOT NULL, source INTEGER NOT NULL, failure INTEGER
);
CREATE INDEX entry_trace ON entry (trace_id);
-- An error after the response, flag 128, made nobody wait.
CREATE INDEX entry_slow ON entry (start_us) WHERE kind = 1 AND duration_us > 1000000 AND flags & 128 = 0;
-- The runs of a job, a command or a task. An HTTP request adds nothing to it.
CREATE INDEX entry_run ON entry (kind, key, start_us) WHERE kind <> 1;
CREATE INDEX entry_repeat ON entry (start_us) WHERE repeat_max >= 5;
CREATE INDEX entry_failure ON entry (start_us) WHERE failure IS NOT NULL OR status >= 500;

-- A list and its chart read the same view, which repeats the condition of its index.
CREATE VIEW slow_request AS
    SELECT * FROM entry WHERE kind = 1 AND duration_us > 1000000 AND flags & 128 = 0;
CREATE VIEW repeated_query AS SELECT * FROM entry WHERE repeat_max >= 5;
CREATE VIEW exception AS
    SELECT start_us, trace_id, user, class, location, message, stack
    FROM entry JOIN failure ON failure.id = entry.failure WHERE entry.failure IS NOT NULL;

-- The entries that report an issue, with the six columns that identify it in "issue". The tracking of the
-- issues and the page of one of them both read this view.
CREATE VIEW symptom AS
    -- An exception is the same everywhere. A failed job stays apart: two jobs stopped by the same timeout
    -- are two issues.
    SELECT 2 - anywhere AS type, iif(anywhere, 0, kind) AS entry_kind, iif(anywhere, 0, key) AS entry_key,
        0 AS query_key, coalesce(class, '') AS class, coalesce(location, '') AS location,
        failed.id, start_us, trace_id, kind, key, status, duration_us, flags, repeat_max, attempt, waited_us,
        user, source, failure
    FROM (
        SELECT *, failure IS NOT NULL AND (kind = 1 OR status < 500) AS anywhere FROM entry
        WHERE (failure IS NOT NULL OR status >= 500)
            -- A task only knows that its command failed. The command tells why in the same trace.
            AND NOT (kind = 6 AND failure IS NULL AND EXISTS (
                SELECT 1 FROM entry AS command WHERE command.trace_id = entry.trace_id
                    AND command.kind = 3 AND command.flags & 128 AND command.status >= 500
            ))
    ) AS failed LEFT JOIN failure AS f ON f.id = failed.failure
    UNION ALL
    SELECT 3, kind, key, 0, '', '',
        id, start_us, trace_id, kind, key, status, duration_us, flags, repeat_max, attempt, waited_us,
        user, source, failure
    FROM slow_request
    UNION ALL
    SELECT 4, kind, key, repeat_key, '', '',
        id, start_us, trace_id, kind, key, status, duration_us, flags, repeat_max, attempt, waited_us,
        user, source, failure
    FROM repeated_query;

-- The details of an entry in a single block: only the screen of a trace reads them.
CREATE TABLE detail (
    id INTEGER PRIMARY KEY, trace_id INTEGER NOT NULL, entry_id INTEGER NOT NULL, block BLOB NOT NULL
);
CREATE INDEX detail_trace ON detail (trace_id);

-- Kind 0 counts every event, and kind 7 the jobs of a queue. Kinds 400 to 499 count, for each route, the
-- responses with this status, in "calls" only. "est_": corrected by the sample rate of the traces.
-- "durations": a DDSketch with 1 % of error.
CREATE TABLE minute (
    kind INTEGER, start INTEGER, key INTEGER, calls INTEGER NOT NULL, errors INTEGER NOT NULL,
    est_calls REAL NOT NULL, est_errors REAL NOT NULL, est_us REAL NOT NULL,
    trace_id INTEGER NOT NULL, durations BLOB NOT NULL, PRIMARY KEY (kind, start, key)
) WITHOUT ROWID;

-- The runs of the scheduler of Laravel, with the name and the next date of each task, in JSON.
-- In the durable file, only the last examined run.
CREATE TABLE schedule (id INTEGER PRIMARY KEY, start_us INTEGER NOT NULL, tasks TEXT NOT NULL);

-- Last batch stored for each relay, in the same transaction as its events.
CREATE TABLE sender (id INTEGER PRIMARY KEY, sequence INTEGER NOT NULL);

CREATE TABLE loss (
    sender INTEGER, sequence INTEGER, reason TEXT, events INTEGER NOT NULL, at INTEGER NOT NULL,
    PRIMARY KEY (sender, sequence, reason)
) WITHOUT ROWID;
