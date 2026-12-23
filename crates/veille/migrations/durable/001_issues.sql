-- What outlives the files of the days. Same columns as "minute".
CREATE TABLE hour (
    kind INTEGER, start INTEGER, key INTEGER, calls INTEGER NOT NULL, errors INTEGER NOT NULL,
    est_calls REAL NOT NULL, est_errors REAL NOT NULL, est_us REAL NOT NULL,
    trace_id INTEGER NOT NULL, durations BLOB NOT NULL, PRIMARY KEY (kind, start, key)
) WITHOUT ROWID;

-- "type": 1 exception, 2 failed entry, 3 slow request, 4 N+1, 5 missed task. The six columns of UNIQUE
-- identify an issue, zero or empty without object. A missed task has its name as "location".
CREATE TABLE issue (
    id INTEGER PRIMARY KEY, type INTEGER NOT NULL, entry_kind INTEGER NOT NULL,
    entry_key INTEGER NOT NULL, query_key INTEGER NOT NULL, class TEXT NOT NULL, location TEXT NOT NULL,
    first_us INTEGER NOT NULL, last_us INTEGER NOT NULL, hits INTEGER NOT NULL,
    -- The last five occurrences, in JSON. A single slow request is not an issue: it takes five in a day,
    -- since the last choice. "fifth" is the oldest of the five.
    latest TEXT NOT NULL,
    fifth INTEGER GENERATED ALWAYS AS (coalesce(json_extract(latest, '$[4]'), 0)),
    frequent INTEGER GENERATED ALWAYS AS (fifth > max(choice_us, last_us - 86400000000)),
    -- Last occurrence that makes it an issue, zero when none was enough.
    raised_us INTEGER NOT NULL DEFAULT 0,
    -- The choice made on the screen: 0 to do, 1 resolved, 2 ignored.
    choice INTEGER NOT NULL DEFAULT 0, choice_us INTEGER NOT NULL DEFAULT 0,
    -- False until an alert tells it, then false again once resolved.
    announced INTEGER NOT NULL DEFAULT 0,
    -- A resolved issue that comes back is to do again, without anyone writing it.
    state INTEGER GENERATED ALWAYS AS (iif(choice = 1 AND raised_us > choice_us, 0, choice)),
    -- The fingerprints of the affected users, in JSON, 101 at most. Beyond 100, only that is known.
    users TEXT NOT NULL,
    -- The release at the first and at the last occurrence, empty when unknown.
    first_release TEXT NOT NULL, last_release TEXT NOT NULL,
    -- The last kept trace, its start, and the day of reception whose file holds it.
    trace_id INTEGER NOT NULL, trace_us INTEGER NOT NULL, trace_day INTEGER NOT NULL,
    -- What the last occurrence showed. "repeats": the executions of its most repeated query.
    label TEXT NOT NULL, query TEXT NOT NULL, message TEXT NOT NULL, stack TEXT NOT NULL,
    status INTEGER NOT NULL DEFAULT 0, duration_us INTEGER NOT NULL DEFAULT 0, repeats INTEGER NOT NULL DEFAULT 0,
    -- The line of the application that repeats this query, empty when unknown.
    query_location TEXT NOT NULL DEFAULT '',
    -- The host whose request failed during a failure, and its status. Empty and zero when none explains it.
    cause_host TEXT NOT NULL DEFAULT '', cause_status INTEGER NOT NULL DEFAULT 0,
    -- When a missed task was due, and when it runs next. In seconds, null for any other issue.
    scheduled_at INTEGER, next_run_at INTEGER,
    UNIQUE (type, entry_kind, entry_key, query_key, class, location)
);

-- Last entry and last run of the scheduler examined in the file of each day.
CREATE TABLE tracked (day INTEGER PRIMARY KEY, entry INTEGER NOT NULL, schedule INTEGER NOT NULL);

-- The alerts in progress, one row each, and under "issues" the last message about issues.
CREATE TABLE ongoing_alert (name TEXT PRIMARY KEY, since INTEGER NOT NULL) WITHOUT ROWID;

-- The messages to send, one for each channel, written together with what they tell.
CREATE TABLE alert_message (
    id INTEGER PRIMARY KEY AUTOINCREMENT, channel TEXT NOT NULL, created_at INTEGER NOT NULL,
    subject TEXT NOT NULL, body TEXT NOT NULL
);
