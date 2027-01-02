-- The details of the last occurrence of the issue ?1, in the file of the day "day" that holds its trace.
SELECT trace_id, entry_id, block FROM day.detail WHERE (trace_id, entry_id) = (
    SELECT symptom.trace_id, entry.entry_id FROM main.issue
    JOIN day.symptom USING (type, entry_kind, entry_key, query_key, class, location)
    JOIN day.entry ON entry.id = symptom.id
    -- Not the column of the join: SQLite would read the errors of the whole day before it compares them.
    WHERE issue.id = ?1 AND symptom.trace_id = (SELECT trace_id FROM main.issue WHERE id = ?1)
    ORDER BY symptom.start_us DESC LIMIT 1
    -- An entry that lies about its identity can have many more. The lines come with the first ones.
) ORDER BY id LIMIT 1000
