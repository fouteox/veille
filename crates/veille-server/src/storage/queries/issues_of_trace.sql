-- The issues that the entries of the trace ?1 report in the file of a day, the error of each entry first.
SELECT symptom.id, json_object('id', issue.id, 'type', issue_type(type))
FROM symptom JOIN durable.issue USING (type, entry_kind, entry_key, query_key, class, location)
WHERE symptom.trace_id = ?1 AND raised_us > 0 ORDER BY type
